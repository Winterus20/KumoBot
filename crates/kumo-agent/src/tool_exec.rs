//! Dispatch of a single tool call (`execute_single_tool`).

use super::support::{resolve_tool_timeout, split_result};
use super::tools;
use super::{AgentLoop, AgentResult, TurnContext};
use kumo_bots::format_roster_update;
use kumo_proto::{
    is_computer_surface_server, mcp_server_id_from_tool_name, mcp_tool_segment_from_tool_name,
    ApprovalKind, BotRole, HookDecision, HookPoint, ToolCallDto,
};
use kumo_provider::{ToolCallOutcome, ToolImageBlock};
use serde_json::json;

impl AgentLoop {
    /// Dispatches one tool call with no turn goal attached.
    ///
    /// Test-only: the production turn loop always has the request at hand and
    /// calls [`Self::execute_single_tool_with_goal`], while the policy/agent
    /// test harnesses have no turn text to offer. Keeping that shape here
    /// means the goal-carrying signature stays the single production entry.
    #[cfg(test)]
    pub(crate) async fn execute_single_tool(
        &self,
        ctx: &TurnContext,
        tc: &ToolCallDto,
    ) -> AgentResult<ToolCallOutcome> {
        self.execute_single_tool_with_goal(ctx, tc, None).await
    }

    /// Dispatches one tool call, carrying the turn's goal text (`goal`).
    ///
    /// `goal` reaches exactly one consumer — the shadow measurement arm of the
    /// computer gate (`computer_gate::execute_computer_tool_call`) — and never
    /// becomes a tool argument, an approval field or a persisted message. It
    /// is `None` whenever the turn loop had no request text to hand down or
    /// the measurement flag is off.
    pub(crate) async fn execute_single_tool_with_goal(
        &self,
        ctx: &TurnContext,
        tc: &ToolCallDto,
        goal: Option<&str>,
    ) -> AgentResult<ToolCallOutcome> {
        // on_before_tool hook
        let before_payload = serde_json::json!({
            "bot_id": ctx.bot_id,
            "bot_id": ctx.bot.id,
            "tool_name": tc.name,
            "arguments": tc.arguments,
        });
        let mut effective_args = tc.arguments.clone();
        match self
            .inner
            .plugin_manager
            .invoke_hook_pipeline(HookPoint::OnBeforeTool, before_payload, |_p| async {
                Ok(HookDecision::Continue)
            })
            .await?
        {
            HookDecision::Continue => {}
            HookDecision::Block { reason } => {
                return Ok(ToolCallOutcome::plain(
                    format!("Blocked by on_before_tool hook: {reason}"),
                    true,
                ));
            }
            HookDecision::Modify { payload } => {
                if let Some(args) = payload.get("arguments") {
                    effective_args = args.clone();
                }
            }
        }

        // Validate after hooks, so a plugin's rewritten arguments are checked too, and
        // return the failure as a tool result the model can correct from — a malformed
        // call must not become a confusing "missing argument" deep inside the executor.
        let plugin_schema = if tools::builtin_tool_schema(&tc.name).is_none() {
            self.inner
                .plugin_manager
                .list_plugin_tools()
                .await
                .into_iter()
                .find(|t| t.name == tc.name)
                .map(|t| t.parameters)
        } else {
            None
        };
        let schema = tools::builtin_tool_schema(&tc.name).or(plugin_schema);
        if let Some(schema) = schema {
            if let Err(reason) = tools::validate_tool_args_for(&tc.name, &schema, &effective_args) {
                return Ok(ToolCallOutcome::plain(reason, true));
            }
        }

        // The model may extend a call's deadline when it knows the work is slow (a build, a
        // test suite, a large search). Resolved once here so every arm honours the same
        // request; clamped to `max_tool_timeout` so one call cannot outlive the process.
        let shell_default = self.inner.config.shell_timeout;
        let tool_deadline = resolve_tool_timeout(
            &effective_args,
            if tc.name == "shell_exec" {
                shell_default
            } else {
                self.inner.config.tool_timeout
            },
            self.inner.config.max_tool_timeout,
        );

        // Ephemeral images admitted by the computer gate (Faz D §4.2);
        // every other arm leaves this empty and the text path is exact.
        let mut tool_images: Vec<ToolImageBlock> = Vec::new();
        // `true` when this call's text came back from an external-provider
        // dispatch arm that may serve a computer surface (`computer-` driver
        // calls and the generic MCP arm, which also carries `browser-`
        // clones). The envelope itself is applied after the on_after_tool
        // hook, and `untrusted::wrap_surface_result` decides per tool name
        // whether the result really is a surface result — general-purpose
        // MCP output passes through byte-identical.
        let mut surface_dispatch = false;
        let (mut output, mut is_error) = match tc.name.as_str() {
            "fs_grep" => {
                let root = self.inner.workspace_root.clone();
                let args = effective_args.clone();
                let out = tools::with_tool_timeout("fs_grep", tool_deadline, async move {
                    tokio::task::spawn_blocking(move || tools::exec_fs_grep(&root, &args))
                        .await
                        .map_err(|join| format!("fs_grep task failed: {join}"))?
                })
                .await;
                split_result(out)
            }
            "fs_glob" => {
                let root = self.inner.workspace_root.clone();
                let args = effective_args.clone();
                let out = tools::with_tool_timeout("fs_glob", tool_deadline, async move {
                    tokio::task::spawn_blocking(move || tools::exec_fs_glob(&root, &args))
                        .await
                        .map_err(|join| format!("fs_glob task failed: {join}"))?
                })
                .await;
                split_result(out)
            }
            "fs_read" => {
                let root = self.inner.workspace_root.clone();
                let args = effective_args.clone();
                let out = tools::with_tool_timeout("fs_read", tool_deadline, async move {
                    tools::exec_fs_read_capped(&root, &args, tools::DEFAULT_TOOL_OUTPUT_MAX_BYTES)
                        .await
                })
                .await;
                split_result(out)
            }
            "fs_write" => {
                let path_preview = effective_args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .unwrap_or("<unknown>");
                match self
                    .require_file_write_approval(
                        ctx,
                        "fs_write",
                        "Write file",
                        path_preview,
                        &effective_args,
                    )
                    .await?
                {
                    Ok(()) => {
                        let root = self.inner.workspace_root.clone();
                        let args = effective_args.clone();
                        let out = tools::with_tool_timeout("fs_write", tool_deadline, async move {
                            tools::exec_fs_write(&root, &args).await
                        })
                        .await;
                        split_result(out)
                    }
                    Err(denial) => (denial, true),
                }
            }
            "fs_edit" => {
                let path_preview = effective_args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .unwrap_or("<unknown>");
                match self
                    .require_file_write_approval(
                        ctx,
                        "fs_edit",
                        "Edit file",
                        path_preview,
                        &effective_args,
                    )
                    .await?
                {
                    Ok(()) => {
                        let root = self.inner.workspace_root.clone();
                        let args = effective_args.clone();
                        match tokio::task::spawn_blocking(move || tools::exec_fs_edit(&root, &args))
                            .await
                        {
                            Ok(Ok(out)) => (out, false),
                            Ok(Err(e)) => (e, true),
                            Err(join) => (format!("fs_edit task failed: {join}"), true),
                        }
                    }
                    Err(denial) => (denial, true),
                }
            }
            "shell_exec" => {
                let cmd_preview = effective_args
                    .get("command")
                    .and_then(|v| v.as_str())
                    .unwrap_or("<unknown>");
                // Sert-sınıf shell gate, mode-scoped: Açık runs without a
                // prompt and writes the durable audit row, HerŞeyiSor and
                // Otomatik keep asking (see `policy::require_shell_exec_approval`).
                match self
                    .require_shell_exec_approval(
                        ctx,
                        format!("Run shell command: {cmd_preview}"),
                        effective_args.clone(),
                    )
                    .await?
                {
                    Ok(()) => split_result(
                        self.run_shell_exec(ctx, &effective_args, tool_deadline)
                            .await,
                    ),
                    Err(denial) => (denial, true),
                }
            }
            "shell_job" => {
                let job_id = effective_args
                    .get("job_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("<unknown>");
                let action = effective_args
                    .get("action")
                    .and_then(|v| v.as_str())
                    .unwrap_or("status");
                // `shell_job` never starts a command, but `action: "kill"`
                // ends a running process: it is the same sert-sınıf shell
                // class, so it is gated exactly like `shell_exec` — Açık runs
                // it and writes the durable audit row, HerŞeyiSor/Otomatik
                // ask (see `policy::require_shell_job_audit`).
                match self
                    .require_shell_job_audit(
                        ctx,
                        format!("Background shell job '{job_id}' (action: {action})"),
                        effective_args.clone(),
                    )
                    .await?
                {
                    Ok(()) => split_result(
                        self.run_shell_job(ctx, &effective_args, tool_deadline)
                            .await,
                    ),
                    Err(denial) => (denial, true),
                }
            }
            "recall_history" => {
                let memory = self.inner.memory.clone();
                let bot_id = ctx.bot_id.clone();
                let args = effective_args.clone();
                let out = tools::with_tool_timeout(
                    "recall_history",
                    self.inner.config.tool_timeout,
                    async move {
                        let out = tools::exec_recall_history(&memory, &bot_id, &args).await?;
                        Ok(tools::cap_tool_output(
                            out,
                            tools::DEFAULT_TOOL_OUTPUT_MAX_BYTES,
                        ))
                    },
                )
                .await;
                split_result(out)
            }
            "create_luau_plugin" => {
                let plugins = self.inner.plugin_manager.clone();
                let args = effective_args.clone();
                let out = tools::with_tool_timeout(
                    "create_luau_plugin",
                    self.inner.config.tool_timeout,
                    async move { tools::exec_create_luau_plugin(&plugins, &args).await },
                )
                .await;
                split_result(out)
            }
            "bot_list" => {
                if ctx.bot.role != BotRole::Primary {
                    ("bot_list is restricted to Primary bots".to_string(), true)
                } else {
                    match self.inner.bot_manager.list_bots().await {
                        Ok(bots) => (serde_json::to_string_pretty(&bots)?, false),
                        Err(e) => (e.to_string(), true),
                    }
                }
            }
            "bot_delegate" => {
                if ctx.bot.role != BotRole::Primary && ctx.delegation_depth == 0 {
                    (
                        "bot_delegate is restricted to Primary bots".to_string(),
                        true,
                    )
                } else {
                    let this = self.clone();
                    let ctx_owned = ctx.clone();
                    let args = effective_args.clone();
                    // A delegated turn runs its own loop, so it needs the same bound as any
                    // other tool rather than being able to stall the parent indefinitely.
                    let out = tools::with_tool_timeout(
                        "bot_delegate",
                        self.inner.config.tool_timeout,
                        async move { this.exec_bot_delegate(&ctx_owned, &args).await },
                    )
                    .await;
                    split_result(out)
                }
            }
            "bot_stop" => {
                if ctx.bot.role != BotRole::Primary {
                    ("bot_stop is restricted to Primary bots".to_string(), true)
                } else {
                    let target_bot = effective_args
                        .get("bot_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let stopped = self.cancel_turn(target_bot);
                    (
                        json!({ "bot_id": target_bot, "cancelled": stopped }).to_string(),
                        false,
                    )
                }
            }
            "bot_set_primary" => {
                if ctx.bot.role != BotRole::Primary {
                    (
                        "bot_set_primary is restricted to Primary bots".to_string(),
                        true,
                    )
                } else {
                    let needle = effective_args
                        .get("bot_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    match self.inner.bot_manager.find_bot_by_id_or_name(needle).await {
                        Ok(Some(target)) => {
                            match self.inner.bot_manager.set_primary(&target.id).await {
                                Ok(promoted) => {
                                    if let Ok(roster) = self.inner.bot_manager.list_bots().await {
                                        self.push_system_update(
                                            &ctx.bot_id,
                                            format_roster_update(&roster),
                                        );
                                    }
                                    (serde_json::to_string_pretty(&promoted)?, false)
                                }
                                Err(e) => (e.to_string(), true),
                            }
                        }
                        Ok(None) => (format!("bot '{needle}' not found"), true),
                        Err(e) => (e.to_string(), true),
                    }
                }
            }
            "switch_model" => split_result(self.exec_switch_model(ctx, &effective_args).await),
            other if super::goal_step::is_goal_step_tool(other) => {
                // `computer_goal_step` is announced by the `computer-`
                // surface and executed *here*, in the agent loop: the
                // middleware/relay refuses to forward it to the driver. The
                // surface verdicts still run first (an unexposed mode, a
                // missing allowlist entry or a forbidden name refuses before
                // anything else), then this layer's own gate — so the call
                // itself is audited like any other surface action — and only
                // then the run. Every click it fires comes back through this
                // same dispatch as its own `click`, paying the approval gate,
                // the sert-sınıf baseline, the audit row, the fresh-read rule
                // and its single post-read.
                if let Some(denial) =
                    super::mcp_surface::computer_surface_denial(&ctx.bot.computer, other)
                {
                    (denial, true)
                } else {
                    match self
                        .require_computer_action_approval(ctx, other, effective_args.clone())
                        .await?
                    {
                        Ok(()) => split_result(
                            // Boxed on purpose: this dispatch arm calls back
                            // into `execute_single_tool_with_goal` for every
                            // read and click of the run, so an unboxed future
                            // would be infinitely sized. The recursion never
                            // runs (the run's own calls are `list_windows`,
                            // `get_window_state` and `click`), but the edge
                            // has to be finite.
                            Box::pin(self.exec_computer_goal_step(ctx, &effective_args)).await?,
                        ),
                        Err(denial) => (denial, true),
                    }
                }
            }
            other => {
                // Check dynamic Luau plugin tools first, then ExternalToolProvider (MCP).
                let plugin_tools = self.inner.plugin_manager.list_plugin_tools().await;
                let is_plugin_tool = plugin_tools.iter().any(|t| t.name == other);
                if let Some(rejection) = plugin_mcp_impersonation(other, is_plugin_tool) {
                    // m3: plugin tools outrank MCP tools in the registry, so a
                    // plugin could shadow a real `mcp__` tool with the same
                    // name. Reject it here, in the plugin branch only, before
                    // any plugin dispatch; real MCP calls keep flowing to the
                    // external provider below.
                    (rejection, true)
                } else if is_plugin_tool {
                    let plugins = self.inner.plugin_manager.clone();
                    let name = other.to_string();
                    let args = effective_args.clone();
                    let out = tools::with_tool_timeout(
                        other,
                        self.inner.config.tool_timeout,
                        async move {
                            let val = plugins
                                .invoke_plugin_tool(&name, args)
                                .await
                                .map_err(|e| format!("plugin tool '{name}' error: {e}"))?;
                            let text = serde_json::to_string_pretty(&val).map_err(|e| {
                                format!("plugin tool '{name}' returned unserializable value: {e}")
                            })?;
                            Ok(tools::cap_tool_output(
                                text,
                                tools::DEFAULT_TOOL_OUTPUT_MAX_BYTES,
                            ))
                        },
                    )
                    .await;
                    split_result(out)
                } else if let Some(denial) =
                    super::mcp_surface::computer_surface_denial(&ctx.bot.computer, other)
                {
                    // Computer-surface MCP gate: reject here, before the
                    // external provider is ever consulted.
                    (denial, true)
                } else {
                    // Pre-approval driver refusals, at this dispatch
                    // surface and before any HerŞeyiSor/Otomatik prompt:
                    // a computer-driver call in Browser/Off mode (§7) or
                    // with unwired control (§4.2) is refused here, so
                    // the user is never prompted for a call that
                    // cannot run. Advertise parity is untouched — the
                    // surface/advertise verdicts above still decide
                    // visibility exactly as before (an unwired tool
                    // stays advertised and fails closed here).
                    let driver_call = super::computer_gate::computer_driver_call(other);
                    let driver_control = if driver_call.is_some() {
                        self.computer_control()
                    } else {
                        None
                    };
                    let preflight_denial = driver_call.as_ref().and_then(|(_, raw_tool)| {
                        super::computer_gate::computer_driver_preflight_denial(
                            ctx.bot.computer.mode,
                            raw_tool,
                            driver_control.is_some(),
                        )
                    });
                    // Plan-only flight (dry-run), checked on the same
                    // pre-approval surface: a mutating driver call in a
                    // dry-run bot returns here, so the user is never asked
                    // to approve an action that will not run. Reads fall
                    // through untouched (the plan needs the observation).
                    // This refusal is deliberately outside the approval and
                    // audit paths: nothing ran, so there is no action to
                    // record; the transcript carries the refusal and the
                    // model's plan.
                    let flight_denial = driver_call.as_ref().and_then(|(_, raw_tool)| {
                        super::computer_gate::computer_flight_denial(
                            ctx.bot.computer.flight.as_ref(),
                            raw_tool,
                        )
                    });
                    if let Some(denial) = flight_denial.or(preflight_denial) {
                        (denial, true)
                    } else {
                        // Computer-action approval, after the forbidden/
                        // allowlist gate above (and the preflight refusals
                        // just above) and before the provider is ever
                        // consulted: a forbidden tool never reaches an
                        // approval prompt, a denied computer action never
                        // reaches the provider, and general-purpose
                        // servers pass through untouched (the gate helper
                        // decides by server surface and level).
                        match self
                            .require_computer_action_approval(ctx, other, effective_args.clone())
                            .await?
                        {
                            Ok(()) => {
                                let ext = self
                                    .inner
                                    .external_tools
                                    .read()
                                    .ok()
                                    .and_then(|g| g.clone());
                                if let Some(provider) = ext {
                                    if let Some((server_id, raw_tool)) = driver_call {
                                        // Computer-driver surface (Faz C):
                                        // park + epoch + taze-okuma +
                                        // güvenli form + post-state all
                                        // live in the gate. Order at this
                                        // surface: forbidden/allowlist ->
                                        // mode/wired/dry-run preflight ->
                                        // approval -> park. The unwired
                                        // arm stays as a fail-closed
                                        // backstop (§4.2) even though
                                        // preflight ran first, and the
                                        // plan-only (dry-run) refusal is
                                        // re-checked in the gate for the
                                        // same reason.
                                        //
                                        // The model's own `risk` claim is
                                        // KumoBot's gate argument, not a
                                        // driver argument: the gate above,
                                        // the approval card and the audit
                                        // row all read it from the original
                                        // arguments, and the driver receives
                                        // the stripped copy so a strict input
                                        // schema cannot reject an unknown
                                        // field.
                                        let driver_args =
                                            super::computer_gate::driver_dispatch_args(
                                                &effective_args,
                                            );
                                        match driver_control {
                                            None => (
                                                super::computer_gate::CONTROL_UNWIRED_REFUSAL
                                                    .to_string(),
                                                true,
                                            ),
                                            Some(control) => {
                                                // Faz D §4.4/O-D5 visual policy:
                                                // bot opt-in (default off) AND
                                                // a confirmed vision capability,
                                                // both resolved from the turn's
                                                // bot snapshot.
                                                if let Err(err) = self
                                                    .notify_computer_activity(
                                                        &ctx.bot_id,
                                                        ctx.bot.computer.mode,
                                                    )
                                                    .await
                                                {
                                                    (
                                                        format!(
                                                            "computer session activation failed: {err}"
                                                        ),
                                                        true,
                                                    )
                                                } else {
                                                    let outcome =
                                                        super::computer_gate::execute_computer_tool_call(
                                                            provider.as_ref(),
                                                            control.as_ref(),
                                                            &ctx.cancel,
                                                            &ctx.bot_id,
                                                            &tc.id,
                                                            &server_id,
                                                            &raw_tool,
                                                            other,
                                                            driver_args,
                                                            ctx.bot.computer.mode,
                                                            // Plan-only flight (dry-run):
                                                            // a mutation that somehow
                                                            // cleared the pre-approval
                                                            // refusal still never
                                                            // reaches the driver.
                                                            ctx.bot.computer.flight,
                                                            super::computer_gate::VisualPolicy {
                                                                enabled: ctx
                                                                    .bot
                                                                    .computer
                                                                    .visual_input,
                                                                supports_vision:
                                                                    super::computer_gate::resolve_supports_vision(
                                                                        &ctx.bot.model,
                                                                    ),
                                                            },
                                                            self.inner.config.tool_timeout,
                                                            // Turn goal, for the shadow
                                                            // measurement arm only: the
                                                            // gate never acts on it.
                                                            goal,
                                                        )
                                                        .await;
                                                    tool_images = outcome.images;
                                                    // Driver text is always a
                                                    // surface result (`other`
                                                    // is a `computer-` name
                                                    // here), including the
                                                    // gate's own refusals: the
                                                    // gate returns one text
                                                    // channel, so this layer
                                                    // marks the whole arm rather
                                                    // than guess which lines the
                                                    // driver authored (over-
                                                    // marking is the safe
                                                    // direction).
                                                    surface_dispatch = true;
                                                    (outcome.text, outcome.is_error)
                                                }
                                            }
                                        }
                                    } else {
                                        let name = other.to_string();
                                        // `risk` is KumoBot's gate argument,
                                        // never an MCP argument — and every
                                        // computer-surface tool schema now
                                        // declares it, the `browser-` clones
                                        // included. The `computer-` driver has
                                        // its own arm above; this one strips the
                                        // same top-level field from the other
                                        // surface calls (`browser-`) with the
                                        // same single rule, so no surface call
                                        // ships a field the server would only
                                        // have to ignore. Only the dispatch copy
                                        // is stripped and only at the top level:
                                        // the card and the audit row already
                                        // read the original, and a
                                        // general-purpose MCP server (no KumoBot
                                        // surface) is not ours to rewrite.
                                        let args = if mcp_server_id_from_tool_name(other)
                                            .is_some_and(is_computer_surface_server)
                                        {
                                            super::computer_gate::driver_dispatch_args(
                                                &effective_args,
                                            )
                                        } else {
                                            effective_args.clone()
                                        };
                                        let out = tools::with_tool_timeout(
                                            other,
                                            self.inner.config.tool_timeout,
                                            async move {
                                                let text = provider
                                                    .call_tool(&name, args)
                                                    .await
                                                    .map_err(|e| {
                                                        format!("external tool '{name}' error: {e}")
                                                    })?;
                                                Ok(tools::cap_tool_output(
                                                    text,
                                                    tools::DEFAULT_TOOL_OUTPUT_MAX_BYTES,
                                                ))
                                            },
                                        )
                                        .await;
                                        // A `browser-` read that carried an element
                                        // tree is what the browser gate later resolves
                                        // a click's `ref` from, and a page-changing
                                        // call is what invalidates it. A `browser-`
                                        // call is not a `computer-` dispatch, so this
                                        // arm is the only writer of that slot (`browser_
                                        // snapshot` fills it, navigation empties it,
                                        // everything else leaves it alone). A failed
                                        // call proves nothing and never touches it.
                                        if let Some(server_id) = mcp_server_id_from_tool_name(other)
                                        {
                                            if let Some(raw_tool) =
                                                mcp_tool_segment_from_tool_name(other)
                                            {
                                                if let Some(control) = self.computer_control() {
                                                    super::browser_elements::note_browser_result(
                                                        control.as_ref(),
                                                        &ctx.bot_id,
                                                        server_id,
                                                        raw_tool,
                                                        out.as_deref().ok(),
                                                    );
                                                }
                                            }
                                        }
                                        // A `browser-` surface call lands
                                        // here (the `computer-` driver has
                                        // its own arm above); general MCP
                                        // servers are decided inside the
                                        // marking layer, not here.
                                        surface_dispatch = true;
                                        split_result(out)
                                    }
                                } else {
                                    (format!("unknown tool '{other}'"), true)
                                }
                            }
                            Err(denial) => (denial, true),
                        }
                    }
                }
            }
        };

        // on_after_tool hook
        let after_payload = serde_json::json!({
            "bot_id": ctx.bot_id,
            "bot_id": ctx.bot.id,
            "tool_name": tc.name,
            "output": output,
            "is_error": is_error,
        });
        if let Ok(HookDecision::Modify { payload }) = self
            .inner
            .plugin_manager
            .invoke_hook_pipeline(HookPoint::OnAfterTool, after_payload, |_p| async {
                Ok(HookDecision::Continue)
            })
            .await
        {
            if let Some(new_out) = payload.get("output").and_then(|v| v.as_str()) {
                output = new_out.to_string();
            }
            if let Some(err_flag) = payload.get("is_error").and_then(|v| v.as_bool()) {
                is_error = err_flag;
            }
        }

        // Provenance marking, and deliberately the *last* writer before the
        // model: a plugin's `on_after_tool` rewrite cannot drop the envelope
        // off a surface result, because the envelope is applied after it.
        // Only text is marked — `tool_images` is a separate channel and never
        // enters the block. Non-surface output is returned byte-identical.
        if surface_dispatch {
            output = super::untrusted::wrap_surface_result(&tc.name, &output);
        }

        Ok(ToolCallOutcome {
            text: output,
            is_error,
            images: tool_images,
        })
    }

    /// Approval gate for `fs_edit`/`fs_write`.
    ///
    /// The model sets `allow_test_weakening`/`allow_protected_write` itself, and
    /// both flags switch off a guard the human owns: the test-weakening gate and
    /// the operator-managed `.kumo/` write protection. A durable "allow always"
    /// grant for a path is a permission to write that file, not a permission to
    /// turn those guards off, so a flagged call goes through
    /// [`Self::require_tool_approval_without_grant`] and every flagged call
    /// reaches the human. The flag is named in the summary, so the card shows
    /// the override the human is actually approving rather than a plain write.
    ///
    /// A flag-free call keeps the historical behaviour exactly: a stored grant
    /// skips the prompt.
    async fn require_file_write_approval(
        &self,
        ctx: &TurnContext,
        tool_name: &str,
        verb: &str,
        path: &str,
        args: &serde_json::Value,
    ) -> AgentResult<Result<(), String>> {
        let overrides = write_gate_overrides(args);
        let summary = if overrides.is_empty() {
            format!("{verb} '{path}'")
        } else {
            format!(
                "{verb} '{path}' — the model is asking to override: {}",
                overrides.join(", ")
            )
        };
        if overrides.is_empty() {
            self.require_tool_approval(ctx, tool_name, ApprovalKind::FsWrite, summary, args.clone())
                .await
        } else {
            self.require_tool_approval_without_grant(
                ctx,
                tool_name,
                ApprovalKind::FsWrite,
                summary,
                args.clone(),
            )
            .await
        }
    }
}

/// Gate-override flags set on a file-write call, spelled exactly as the tool
/// schemas spell them so the approval card matches what the model sent.
///
/// Only an explicit JSON `true` counts: schema validation runs before dispatch
/// and rejects any other type, and this check is fail-closed on its own —
/// absent, `null` or non-boolean values override nothing.
fn write_gate_overrides(args: &serde_json::Value) -> Vec<&'static str> {
    ["allow_test_weakening", "allow_protected_write"]
        .into_iter()
        .filter(|flag: &&str| args.get(*flag).and_then(|v| v.as_bool()) == Some(true))
        .collect()
}

/// m3 (plugin impersonation): `Some(rejection)` when a **plugin** tool claims
/// the MCP namespace (`mcp__`).
///
/// Registry precedence is Builtin > Management > Plugin > Mcp
/// (`tools::registry::ToolSource`), so a plugin tool named like an MCP tool
/// (`mcp__browser-x__navigate`) would win the advertised name and receive
/// calls meant for the MCP server. The gate lives in the plugin dispatch
/// branch only: a genuinely MCP-shaped call that is not a plugin tool (or a
/// plugin tool outside the `mcp__` namespace) is untouched.
fn plugin_mcp_impersonation(tool_name: &str, is_plugin_tool: bool) -> Option<String> {
    if !is_plugin_tool || !tool_name.starts_with(super::mcp_surface::MCP_TOOL_PREFIX) {
        return None;
    }
    Some(format!(
        "mcp-shaped plugin tool name rejected: plugin tool '{tool_name}' may not use the '{}' namespace",
        super::mcp_surface::MCP_TOOL_PREFIX
    ))
}

#[cfg(test)]
mod tests {
    use super::plugin_mcp_impersonation;

    #[test]
    fn plugin_tools_may_not_claim_the_mcp_namespace() {
        let rejection = plugin_mcp_impersonation("mcp__browser-ccddeeff__browser_navigate", true)
            .expect("mcp-shaped plugin tool must be rejected");
        assert!(
            rejection.contains("mcp-shaped plugin tool name rejected"),
            "honest rejection: {rejection}"
        );
        assert!(rejection.contains("browser-ccddeeff"), "{rejection}");
        assert!(!rejection.contains('\n'), "one line: {rejection}");

        // The gate is plugin-only: a real MCP-shaped call is not touched here
        // and keeps flowing to the external provider in the dispatch arm.
        assert!(
            plugin_mcp_impersonation("mcp__browser-ccddeeff__browser_navigate", false).is_none()
        );
        // Plugin tools outside the MCP namespace are untouched.
        assert!(plugin_mcp_impersonation("read_notes", true).is_none());
        assert!(plugin_mcp_impersonation("fs_read", true).is_none());
    }
}
