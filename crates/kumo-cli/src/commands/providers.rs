use anyhow::Result;
use kumo_proto::ProviderTestRequest;

use crate::ProvidersCmd;
use crate::client::KumoHttpClient;

pub(crate) async fn handle_providers(
    client: &KumoHttpClient,
    as_json: bool,
    action: ProvidersCmd,
) -> Result<()> {
    match action {
        ProvidersCmd::List => {
            let entries = client.list_providers().await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&entries)?);
                return Ok(());
            }
            for e in entries {
                let status = if e.available { "READY" } else { "UNAVAILABLE" };
                println!(
                    "{} | {} | [{}] | {}",
                    e.id,
                    e.label,
                    status,
                    e.status_detail.as_deref().unwrap_or("")
                );
            }
        }
        ProvidersCmd::Models {
            provider,
            acp_preset,
            base_url,
        } => {
            let models = client
                .list_provider_models(
                    provider.into(),
                    acp_preset.map(Into::into),
                    base_url.as_deref(),
                )
                .await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&models)?);
                return Ok(());
            }
            for m in models {
                let free = if m.is_free { " [FREE]" } else { "" };
                println!(
                    "{}{} | {}",
                    m.id,
                    free,
                    m.display_name.as_deref().unwrap_or("")
                );
            }
        }
        ProvidersCmd::Test {
            provider,
            acp_preset,
            base_url,
        } => {
            let resp = client
                .test_provider(&ProviderTestRequest {
                    provider: provider.into(),
                    acp_preset: acp_preset.map(Into::into),
                    base_url,
                    model: None,
                    provider_config: None,
                    bot_id: None,
                })
                .await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&resp)?);
            } else {
                println!(
                    "ok={} latency={}ms models={:?} detail={} error={}",
                    resp.ok,
                    resp.latency_ms,
                    resp.models_count,
                    resp.detail.as_deref().unwrap_or("-"),
                    resp.error.as_deref().unwrap_or("-"),
                );
            }
        }
    }
    Ok(())
}
