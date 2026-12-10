use std::io::{self, Write};

use anyhow::{bail, Context, Result};
use kumo_proto::SetVaultKeyRequest;

use crate::client::KumoHttpClient;
use crate::VaultCmd;

pub(crate) async fn handle_vault(
    client: &KumoHttpClient,
    as_json: bool,
    action: VaultCmd,
) -> Result<()> {
    match action {
        VaultCmd::List => {
            let keys = client.list_vault_keys().await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&keys)?);
                return Ok(());
            }
            if keys.is_empty() {
                println!("Vault is empty.");
                return Ok(());
            }
            for k in keys {
                println!(
                    "{} | {} | provider={}",
                    k.key_name,
                    k.masked_preview,
                    k.provider_hint.as_deref().unwrap_or("-")
                );
            }
        }
        VaultCmd::Set {
            key_name,
            secret_value,
            provider,
        } => {
            let secret_value = match secret_value {
                Some(v) => v,
                None => {
                    eprint!("Enter secret value for '{key_name}': ");
                    io::stderr().flush()?;
                    let mut buf = String::new();
                    io::stdin()
                        .read_line(&mut buf)
                        .context("failed to read secret value from stdin")?;
                    let trimmed = buf.trim_end_matches(&['\r', '\n'][..]).to_string();
                    if trimmed.is_empty() {
                        bail!("secret value cannot be empty");
                    }
                    trimmed
                }
            };
            let entry = client
                .set_vault_key(&SetVaultKeyRequest {
                    key_name,
                    secret_value,
                    provider_hint: provider,
                })
                .await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&entry)?);
            } else {
                println!("stored {} ({})", entry.key_name, entry.masked_preview);
            }
        }
        VaultCmd::Delete { key_name } => {
            let res = client.delete_vault_key(&key_name).await?;
            if as_json {
                println!("{}", serde_json::to_string_pretty(&res)?);
            } else {
                println!("{} deleted={}", res.key_name, res.deleted);
            }
        }
    }
    Ok(())
}
