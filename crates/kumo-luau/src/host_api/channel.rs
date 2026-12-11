use super::*;
use kumo_proto::approval::ApprovalDecision;
use mlua::Table;

use crate::bridge::LuauChannelMessage;

pub(super) fn install_channel_api(
    lua: &Lua,
    kumo: &Table,
    manifest: Arc<PluginManifest>,
    bridge: Arc<dyn LuauHostBridge>,
    cpu: CpuDeadline,
) -> crate::Result<()> {
    let channel = lua.create_table()?;

    // kumo.channel.emit_message(msg)
    {
        let manifest = Arc::clone(&manifest);
        let bridge = Arc::clone(&bridge);
        let cpu = cpu.clone();
        channel.set(
            "emit_message",
            lua.create_async_function(move |lua, msg_tbl: Table| {
                let manifest = Arc::clone(&manifest);
                let bridge = Arc::clone(&bridge);
                let cpu = cpu.clone();
                async move {
                    let channel_name = msg_tbl
                        .get::<Option<String>>("channel")?
                        .unwrap_or_else(|| manifest.plugin.id.clone());
                    let external_user_id: String =
                        msg_tbl.get("external_user_id").map_err(|_| {
                            mlua::Error::RuntimeError(
                                "kumo.channel.emit_message requires 'external_user_id'".into(),
                            )
                        })?;
                    let content: String = msg_tbl.get("content").map_err(|_| {
                        mlua::Error::RuntimeError(
                            "kumo.channel.emit_message requires 'content'".into(),
                        )
                    })?;
                    let external_chat_id = msg_tbl.get::<Option<String>>("external_chat_id")?;
                    let bot_id = msg_tbl.get::<Option<String>>("bot_id")?;
                    let metadata = match msg_tbl.get::<Value>("metadata")? {
                        Value::Nil => serde_json::json!({}),
                        other => lua_value_to_json(&lua, other)?,
                    };

                    let msg = LuauChannelMessage {
                        channel: channel_name,
                        external_user_id,
                        external_chat_id,
                        bot_id,
                        content,
                        metadata,
                    };

                    await_host_bridge(&cpu, bridge.emit_channel_message(&manifest.plugin.id, msg))
                        .await
                        .map_err(mlua::Error::external)?;
                    Ok(())
                }
            })?,
        )?;
    }

    // kumo.channel.submit_approval(approval_id, decision, opts?)
    {
        let manifest = Arc::clone(&manifest);
        let bridge = Arc::clone(&bridge);
        channel.set(
            "submit_approval",
            lua.create_async_function(
                move |_lua, (approval_id, decision_str, opts): (String, String, Option<Table>)| {
                    let manifest = Arc::clone(&manifest);
                    let bridge = Arc::clone(&bridge);
                    let cpu = cpu.clone();
                    async move {
                        if approval_id.trim().is_empty() {
                            return Err(mlua::Error::RuntimeError(
                                "kumo.channel.submit_approval requires non-empty 'approval_id'"
                                    .into(),
                            ));
                        }
                        let decision = match decision_str.trim().to_ascii_lowercase().as_str() {
                            "approve" | "approved" => ApprovalDecision::Approve,
                            "deny" | "denied" => ApprovalDecision::Deny,
                            other => {
                                return Err(mlua::Error::RuntimeError(format!(
                                    "invalid approval decision '{other}'; expected 'approve' or 'deny'"
                                )));
                            }
                        };

                        let (decided_by, reason) = if let Some(opts) = opts {
                            (
                                opts.get::<Option<String>>("decided_by")?,
                                opts.get::<Option<String>>("reason")?,
                            )
                        } else {
                            (None, None)
                        };

                        await_host_bridge(
                            &cpu,
                            bridge.submit_approval(
                                &manifest.plugin.id,
                                &approval_id,
                                decision,
                                decided_by,
                                reason,
                            ),
                        )
                        .await
                        .map_err(mlua::Error::external)?;
                        Ok(())
                    }
                },
            )?,
        )?;
    }

    channel.set_readonly(true);
    kumo.set("channel", channel)?;
    Ok(())
}
