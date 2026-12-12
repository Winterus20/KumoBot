use anyhow::Result;
use kumo_proto::{CreateBotRequest, ProviderConfig};

use crate::client::KumoHttpClient;
use crate::BotsCmd;

pub(crate) async fn handle_bots(
    client: &KumoHttpClient,
    as_json: bool,
    action: BotsCmd,
) -> Result<()> {
    match action {
        BotsCmd::List => {
            let bots = client.list_bots().await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&bots)?);
                return Ok(());
            }
            if bots.is_empty() {
                println!("No bots configured.");
                return Ok(());
            }
            for b in bots {
                let primary_tag = if b.is_primary { " [PRIMARY]" } else { "" };
                println!(
                    "{}{} | {} | {:?} | {:?}:{}",
                    b.id, primary_tag, b.name, b.role, b.provider, b.model
                );
            }
        }
        BotsCmd::Create {
            name,
            role,
            provider,
            model,
            base_url,
            acp_preset,
            wire_protocol,
            working_dir,
            system_prompt,
            primary,
            max_delegation_depth,
        } => {
            let provider_config =
                if acp_preset.is_some() || wire_protocol.is_some() || working_dir.is_some() {
                    Some(ProviderConfig {
                        wire_protocol: wire_protocol.map(Into::into),
                        acp_preset: acp_preset.map(Into::into),
                        working_dir,
                        ..Default::default()
                    })
                } else {
                    None
                };
            let req = CreateBotRequest {
                computer: None,
                name,
                role: Some(role.into()),
                provider: provider.into(),
                model,
                base_url,
                provider_config,
                system_prompt,
                is_primary: Some(primary),
                enabled_plugins: None,
                max_delegation_depth: Some(max_delegation_depth),
                appearance: None,
            };
            let created = client.create_bot(&req).await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&created)?);
            } else {
                println!("created bot {} ({})", created.id, created.name);
            }
        }
        BotsCmd::Primary { id } => {
            let updated = client.set_primary_bot(&id).await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&updated)?);
            } else {
                println!("primary bot set to {} ({})", updated.id, updated.name);
            }
        }
    }
    Ok(())
}
