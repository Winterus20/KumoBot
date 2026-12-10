use anyhow::Result;

use crate::client::KumoHttpClient;
use crate::PluginsCmd;

pub(crate) async fn handle_plugins(
    client: &KumoHttpClient,
    as_json: bool,
    action: PluginsCmd,
) -> Result<()> {
    match action {
        PluginsCmd::List => {
            let items = client.list_plugins().await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&items)?);
                return Ok(());
            }
            if items.is_empty() {
                println!("No plugins discovered.");
                return Ok(());
            }
            for p in items {
                println!(
                    "{} v{} | {:?} | tools={} panels={}",
                    p.id,
                    p.version,
                    p.status,
                    p.registered_tools.len(),
                    p.registered_panels.len()
                );
                if let Some(err) = p.error_message {
                    println!("  error: {err}");
                }
            }
        }
        PluginsCmd::Reload { id } => {
            let plugin = client.reload_plugin(&id).await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&plugin)?);
            } else {
                println!("reloaded {} -> {:?}", plugin.id, plugin.status);
            }
        }
        PluginsCmd::Approve { id } => {
            let plugin = client.approve_plugin(&id).await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&plugin)?);
            } else {
                println!("approved {} -> {:?}", plugin.id, plugin.status);
            }
        }
        PluginsCmd::Logs { plugin_id } => {
            let logs = client.list_plugin_logs(plugin_id.as_deref()).await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&logs)?);
            } else {
                for entry in logs {
                    println!(
                        "[{}] {} [{}]: {}",
                        entry.created_at, entry.plugin_id, entry.level, entry.message
                    );
                }
            }
        }
    }
    Ok(())
}
