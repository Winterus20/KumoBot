//! History pruning, background shell jobs (exec/background/job/probe), and
//! background-job system updates.

use std::path::PathBuf;
use std::time::Duration;
use chrono::Utc;
use super::{AgentLoop, AgentResult, TurnContext};
use super::support::json_tool_result;
use super::tools;

impl AgentLoop {
    /// Deletes background-job rows and journal steps older than `retention`.
    ///
    /// Both tables are append-only by design, so a long-lived daemon would otherwise
    /// accumulate rows nobody reads. Running jobs are never pruned, and neither is a
    /// terminal job whose *end* is recent — a job that ran for months and finished
    /// yesterday is exactly the output an operator wants.
    pub async fn prune_history(&self, retention: Duration) -> AgentResult<(usize, usize)> {
        let cutoff = (Utc::now()
            - chrono::Duration::from_std(retention).unwrap_or_else(|_| chrono::Duration::days(7)))
        .to_rfc3339();
        let jobs = self.inner.db.prune_shell_jobs_before(&cutoff).await?;
        let steps = self.inner.db.prune_journal_before(&cutoff).await?;
        Ok((jobs, steps))
    }

    /// Reconciles background jobs left `running` by a previous process.    ///
    /// A job's fate is decided from evidence, never assumed: the exit sentinel is
    /// authoritative, and a live pid alone is not enough — the boot id and the process
    /// start time must both still match, or a recycled pid would make a dead job look
    /// alive forever.
    pub async fn reconcile_background_jobs(&self) -> AgentResult<(usize, usize)> {
        let jobs = self.inner.db.running_shell_jobs().await?;
        let current_boot = tools::current_boot_id();
        let mut finished = 0usize;
        let mut lost = 0usize;

        for job in jobs {
            let probe = tools::probe_shell_job(
                std::path::Path::new(&job.output_path),
                std::path::Path::new(&job.sentinel_path),
                job.pid,
                job.proc_starttime,
                0,
            );

            // A pid from a previous boot cannot identify the same process even if the
            // number is now in use, so the boot id gates the whole liveness check.
            let trust_pid = match (&job.boot_id, &current_boot) {
                (Some(recorded), Some(current)) => recorded == current,
                _ => true,
            };

            match probe.status {
                tools::JobProbeStatus::Exited(code) => {
                    let _ = self
                        .inner
                        .db
                        .finish_shell_job(
                            &job.job_id,
                            kumo_store::ShellJobStatus::Exited,
                            Some(code),
                        )
                        .await;
                    finished += 1;
                }
                tools::JobProbeStatus::Running if trust_pid => {
                    // Genuinely still alive across the restart: leave it running and let
                    // the turn-start notification pick it up.
                    tracing::info!(job_id = %job.job_id, "background job survived the restart");
                }
                _ => {
                    let _ = self
                        .inner
                        .db
                        .finish_shell_job(&job.job_id, kumo_store::ShellJobStatus::Lost, None)
                        .await;
                    lost += 1;
                }
            }
        }

        Ok((finished, lost))
    }

    /// Runs `shell_exec`, honouring the model's `on_timeout` choice.
    pub(crate) async fn run_shell_exec(
        &self,
        ctx: &TurnContext,
        args: &serde_json::Value,
        deadline: Duration,
    ) -> Result<String, String> {
        let on_timeout = args
            .get("on_timeout")
            .and_then(|v| v.as_str())
            .unwrap_or("cancel");

        if on_timeout == "background" {
            return self.run_shell_background(ctx, args, deadline).await;
        }

        let root = self.inner.workspace_root.clone();
        let owned = args.clone();
        let json = tools::with_tool_timeout(
            "shell_exec",
            // The executor enforces its own deadline and returns partial output; this
            // outer bound only catches a wedged supervisor.
            deadline + Duration::from_secs(15),
            async move {
                let out = tools::exec_shell_exec_capped(
                    &root,
                    &owned,
                    deadline,
                    tools::DEFAULT_TOOL_OUTPUT_MAX_BYTES,
                )
                .await?;
                Ok(tools::shell_output_to_json_capped(
                    &out,
                    tools::DEFAULT_TOOL_OUTPUT_MAX_BYTES,
                    Some(deadline),
                ))
            },
        )
        .await?;

        Ok(json)
    }

    /// Starts a job that is allowed to outlive the call, waiting `deadline` before handing
    /// back a handle.
    ///
    /// Waiting first rather than returning immediately is deliberate: most commands finish
    /// quickly, and a handle costs the model an extra turn to redeem. Only work that
    /// genuinely outlives its deadline becomes a job.
    async fn run_shell_background(
        &self,
        ctx: &TurnContext,
        args: &serde_json::Value,
        deadline: Duration,
    ) -> Result<String, String> {
        let job_id = tools::new_job_id();
        let (output_path, sentinel_path) = tools::job_paths(&self.inner.workspace_root, &job_id);
        let spawned = tools::spawn_background_shell(
            &self.inner.workspace_root,
            args,
            &job_id,
            &output_path,
            &sentinel_path,
        )
        .await?;

        let boot_id = tools::current_boot_id();
        let starttime = spawned.pid.and_then(|p| tools::proc_starttime(p as i64));

        // Record before waiting, so a crash during the wait still leaves a job row.
        let record = kumo_store::ShellJobRecord {
            job_id: job_id.clone(),
            bot_id: Some(ctx.bot_id.clone()),
            turn_id: Some(ctx.turn_id.clone()),
            command: args
                .get("command")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            cwd: args
                .get("cwd")
                .and_then(|v| v.as_str())
                .unwrap_or(".")
                .to_string(),
            pid: spawned.pid.map(|p| p as i64),
            pgid: spawned.pgid,
            boot_id,
            proc_starttime: starttime,
            status: kumo_store::ShellJobStatus::Running,
            exit_code: None,
            output_path: output_path.display().to_string(),
            sentinel_path: sentinel_path.display().to_string(),
            started_at: Utc::now().to_rfc3339(),
            ended_at: None,
            last_seen_at: Some(Utc::now().to_rfc3339()),
        };
        if let Err(err) = self.inner.db.insert_shell_job(record).await {
            tracing::warn!(job_id = %job_id, error = %err, "failed to persist background job");
        }

        // Wait up to the deadline for the sentinel; a fast command never becomes a job the
        // model has to redeem.
        let wait_until = tokio::time::Instant::now() + deadline;
        loop {
            let probe = tools::probe_shell_job(
                &output_path,
                &sentinel_path,
                spawned.pid.map(|p| p as i64),
                starttime,
                tools::DEFAULT_TOOL_OUTPUT_MAX_BYTES,
            );
            match probe.status {
                tools::JobProbeStatus::Exited(code) => {
                    let _ = self
                        .inner
                        .db
                        .finish_shell_job(&job_id, kumo_store::ShellJobStatus::Exited, Some(code))
                        .await;
                    return json_tool_result(serde_json::json!({
                        "status": "finished",
                        "exit_code": code,
                        "job_id": job_id,
                        "background": true,
                        "timeout_applied_seconds": deadline.as_secs(),
                        "stdout": probe.tail,
                        "output_path": output_path.display().to_string(),
                        "output_bytes": probe.output_bytes,
                        "next": if code == 0 {
                            "Command finished. Read the output above; open output_path with fs_read if you need more than the tail."
                        } else {
                            "Command finished with a non-zero exit code. Read the error above before changing anything."
                        }
                    }));
                }
                tools::JobProbeStatus::Lost => {
                    let _ = self
                        .inner
                        .db
                        .finish_shell_job(&job_id, kumo_store::ShellJobStatus::Lost, None)
                        .await;
                    return json_tool_result(serde_json::json!({
                        "status": "lost",
                        "job_id": job_id,
                        "stdout": probe.tail,
                        "output_path": output_path.display().to_string(),
                        "next": "The command disappeared without reporting an exit code. Check output_path for what it managed to write before assuming anything about the outcome."
                    }));
                }
                tools::JobProbeStatus::Running => {}
            }

            if tokio::time::Instant::now() >= wait_until {
                let _ = self.inner.db.touch_shell_job(&job_id).await;
                return json_tool_result(serde_json::json!({
                    "status": "running",
                    "job_id": job_id,
                    "background": true,
                    "timeout_applied_seconds": deadline.as_secs(),
                    "stdout": probe.tail,
                    "output_path": output_path.display().to_string(),
                    "output_bytes": probe.output_bytes,
                    "last_output_age_seconds": probe.last_output_age.map(|d| d.as_secs()),
                    "next": format!(
                        "Still running after {}s, left it in the background. Continue with other work. Call shell_job(job_id=\"{job_id}\", action=\"status\", wait_seconds=60) when you need the result. Do not start a second copy of this command while it runs.",
                        deadline.as_secs()
                    )
                }));
            }

            if ctx.cancel.is_cancelled() {
                let _ =
                    tools::kill_shell_job(spawned.pid.unwrap_or(0) as i64, Duration::from_secs(2))
                        .await;
                let _ = self
                    .inner
                    .db
                    .finish_shell_job(&job_id, kumo_store::ShellJobStatus::Killed, None)
                    .await;
                return Err("turn cancelled while waiting for the background command".to_string());
            }

            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    }

    /// `shell_job`: report on or stop a background job.
    pub(crate) async fn run_shell_job(
        &self,
        _ctx: &TurnContext,
        args: &serde_json::Value,
        deadline: Duration,
    ) -> Result<String, String> {
        let job_id = args
            .get("job_id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "shell_job requires non-empty string 'job_id'".to_string())?;

        let Some(record) = self
            .inner
            .db
            .get_shell_job(job_id)
            .await
            .map_err(|e| format!("failed to look up job '{job_id}': {e}"))?
        else {
            let running = self.inner.db.running_shell_jobs().await.unwrap_or_default();
            let known: Vec<String> = running.into_iter().map(|j| j.job_id).collect();
            return Err(if known.is_empty() {
                format!("unknown job '{job_id}'; there are no background jobs running")
            } else {
                format!(
                    "unknown job '{job_id}'. Running background jobs: {}",
                    known.join(", ")
                )
            });
        };

        let action = args
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("status");
        let tail_bytes = args
            .get("tail_bytes")
            .and_then(|v| v.as_u64())
            .unwrap_or(8192)
            .clamp(0, 65536) as usize;
        let output_path = PathBuf::from(&record.output_path);
        let sentinel_path = PathBuf::from(&record.sentinel_path);

        if action == "kill" {
            if let Some(pid) = record.pid {
                tools::kill_shell_job(pid, Duration::from_secs(2)).await?;
            }
            let _ = self
                .inner
                .db
                .finish_shell_job(job_id, kumo_store::ShellJobStatus::Killed, None)
                .await;
            return json_tool_result(serde_json::json!({
                "status": "killed",
                "job_id": job_id,
                "command": record.command,
                "next": "The process group was stopped. A killed command may have left a partial file, a held lock, or a half-written build directory — check for that before re-running."
            }));
        }

        // `wait_seconds` is the anti-polling lever: one bounded block replaces a dozen
        // one-second status calls, each of which costs a full model turn.
        let wait = args
            .get("wait_seconds")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            .min(deadline.as_secs())
            .min(300);
        let wait_until = tokio::time::Instant::now() + Duration::from_secs(wait);
        let mut observed_bytes = 0u64;

        loop {
            let probe = tools::probe_shell_job(
                &output_path,
                &sentinel_path,
                record.pid,
                record.proc_starttime,
                tail_bytes,
            );
            let terminal = !matches!(probe.status, tools::JobProbeStatus::Running);
            let grew = probe.output_bytes > observed_bytes && observed_bytes > 0;

            if terminal || grew || tokio::time::Instant::now() >= wait_until {
                self.record_probe_outcome(&record, &probe).await;
                return json_tool_result(serde_json::json!({
                    "status": match probe.status {
                        tools::JobProbeStatus::Running => "running",
                        tools::JobProbeStatus::Exited(_) => "finished",
                        tools::JobProbeStatus::Lost => "lost",
                    },
                    "job_id": job_id,
                    "command": record.command,
                    "exit_code": match probe.status {
                        tools::JobProbeStatus::Exited(code) => Some(code),
                        _ => None,
                    },
                    "stdout": probe.tail,
                    "output_path": record.output_path,
                    "output_bytes": probe.output_bytes,
                    "last_output_age_seconds": probe.last_output_age.map(|d| d.as_secs()),
                    "next": match probe.status {
                        tools::JobProbeStatus::Running => "Still running. Do not start a second copy; call again with a larger wait_seconds when you need the result.".to_string(),
                        tools::JobProbeStatus::Exited(0) => "Finished successfully. Read output_path with fs_read if you need more than this tail.".to_string(),
                        tools::JobProbeStatus::Exited(_) => "Finished with a non-zero exit code. Read the error above before changing anything.".to_string(),
                        tools::JobProbeStatus::Lost => "The process is gone but never wrote an exit code. Check output_path for what it managed to write before assuming anything.".to_string(),
                    }
                }));
            }

            observed_bytes = probe.output_bytes;
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    async fn record_probe_outcome(
        &self,
        record: &kumo_store::ShellJobRecord,
        probe: &tools::JobProbe,
    ) {
        match probe.status {
            tools::JobProbeStatus::Exited(code) => {
                let _ = self
                    .inner
                    .db
                    .finish_shell_job(
                        &record.job_id,
                        kumo_store::ShellJobStatus::Exited,
                        Some(code),
                    )
                    .await;
            }
            tools::JobProbeStatus::Lost => {
                let _ = self
                    .inner
                    .db
                    .finish_shell_job(&record.job_id, kumo_store::ShellJobStatus::Lost, None)
                    .await;
            }
            tools::JobProbeStatus::Running => {
                let _ = self.inner.db.touch_shell_job(&record.job_id).await;
            }
        }
    }

    /// Builds `<system-update>` notices about this bot's background jobs.
    ///
    /// Push, not pull: a model that has to remember to poll will either forget the job or
    /// invent its result. One line at the start of every turn means the job's state is
    /// always in context without costing a tool call.
    pub(crate) async fn background_job_updates(&self, bot_id: &str) -> Vec<String> {
        let jobs = match self.inner.db.list_shell_jobs_for_bot(bot_id).await {
            Ok(jobs) => jobs,
            Err(err) => {
                tracing::warn!(error = %err, "failed to load background jobs for this bot");
                return Vec::new();
            }
        };

        let mut updates = Vec::new();
        for job in jobs {
            // Terminal jobs were already reported the turn they were observed; only
            // live and newly-lost jobs need attention.
            if job.status != kumo_store::ShellJobStatus::Running {
                continue;
            }
            let probe = tools::probe_shell_job(
                std::path::Path::new(&job.output_path),
                std::path::Path::new(&job.sentinel_path),
                job.pid,
                job.proc_starttime,
                2048,
            );
            let (state, advice) = match probe.status {
                tools::JobProbeStatus::Running => (
                    format!(
                        "still running ({} bytes of output, last write {}s ago)",
                        probe.output_bytes,
                        probe.last_output_age.map(|d| d.as_secs()).unwrap_or(0)
                    ),
                    format!(
                        "Call shell_job(job_id=\"{}\", action=\"status\", wait_seconds=60) when you need the result.",
                        job.job_id
                    ),
                ),
                tools::JobProbeStatus::Exited(code) => {
                    let _ = self
                        .inner
                        .db
                        .finish_shell_job(
                            &job.job_id,
                            kumo_store::ShellJobStatus::Exited,
                            Some(code),
                        )
                        .await;
                    (
                        format!("finished with exit code {code}"),
                        format!(
                            "Read the result with shell_job(job_id=\"{}\") or fs_read on {}.",
                            job.job_id, job.output_path
                        ),
                    )
                }
                tools::JobProbeStatus::Lost => {
                    let _ = self
                        .inner
                        .db
                        .finish_shell_job(&job.job_id, kumo_store::ShellJobStatus::Lost, None)
                        .await;
                    (
                        "stopped without reporting an exit code".to_string(),
                        format!(
                            "Do not assume it succeeded. Check {} for what it managed to write.",
                            job.output_path
                        ),
                    )
                }
            };
            updates.push(format!(
                "<system-update type=\"background_job\">job {} (`{}`): {state}. {advice}</system-update>",
                job.job_id, job.command
            ));
        }
        updates
    }
}
