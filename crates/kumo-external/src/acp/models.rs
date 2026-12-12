use std::collections::BTreeMap;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use kumo_proto::{AcpPreset, ProviderConfig, ProviderModelInfo};
use serde_json::{json, Value};

use crate::{ExternalError, ExternalResult};

use super::command::{
    apply_allowlisted_env, build_acp_command, build_os_command, normalize_absolute_cwd,
};
use super::session::SessionNewParams;
use super::transport::{AcpClient, ACP_HANDSHAKE_TIMEOUT};

/// Probe live models advertised by an ACP preset (`initialize` -> `session/new` -> terminate).
/// For `AcpPreset::OpenCode`, falls back to `opencode models` if `session/new` omits models.
pub async fn probe_acp_models(
    preset: AcpPreset,
    cfg: Option<&ProviderConfig>,
    cwd: &Path,
    env: &BTreeMap<String, String>,
) -> ExternalResult<Vec<ProviderModelInfo>> {
    Ok(probe_acp_models_with_efforts(preset, cfg, cwd, env, None).await?.0)
}

/// Probe real supported effort levels for a specific ACP model (`session/new` -> `session/set_config_option`).
pub async fn probe_acp_model_efforts(
    preset: AcpPreset,
    cfg: Option<&ProviderConfig>,
    cwd: &Path,
    env: &BTreeMap<String, String>,
    model_id: &str,
) -> ExternalResult<ProviderModelInfo> {
    let (_, probed) =
        probe_acp_models_with_efforts(preset, cfg, cwd, env, Some(model_id)).await?;
    // The core always builds an entry when a model was named.
    Ok(probed.expect("effort probe builds a model entry"))
}

/// Single-spawn probe: one ACP client answers both the model list and,
/// when `effort_model` is named, that model's effort levels.
///
/// `session/new` already returns the full model list (with efforts only
/// for the session's current model), and `session/set_config_option`
/// on the same client/session returns the probed model's effort
/// options — so the list and effort probes never need separate
/// processes. Returns the list plus the probed model entry when one
/// was requested. For `AcpPreset::OpenCode` list-only probes fall back
/// to `opencode models` when `session/new` omits models.
pub async fn probe_acp_models_with_efforts(
    preset: AcpPreset,
    cfg: Option<&ProviderConfig>,
    cwd: &Path,
    env: &BTreeMap<String, String>,
    effort_model: Option<&str>,
) -> ExternalResult<(Vec<ProviderModelInfo>, Option<ProviderModelInfo>)> {
    let abs_cwd = normalize_absolute_cwd(cwd);
    let (binary, args) = build_acp_command(preset, cfg)?;
    let spawn_name = match effort_model {
        Some(_) => format!("probe-effort-{preset:?}"),
        None => format!("probe-{preset:?}"),
    };
    // The spawn receives `env` (vault injections + isolated-profile
    // redirects from the manager) as the sanctioned overlay on the
    // allowlisted child environment, and the session cwd itself as the
    // reverse fs/terminal confinement root — a probe must see exactly
    // the profile the turn path would see, confined to exactly the
    // directory the session claims.
    let client = AcpClient::spawn(
        spawn_name,
        &binary,
        &args,
        Some(&abs_cwd),
        env,
        None,
        None,
        abs_cwd.clone(),
    )
    .await?;

    let _init = client.initialize().await?;
    let session = client
        .session_new(&SessionNewParams::new(abs_cwd.clone()))
        .await?;

    let probed = match effort_model {
        Some(model_id) => {
            let model_trimmed = model_id.trim();
            let cfg_id = session.model_config_id.as_deref().unwrap_or("model");

            let mut supported_efforts = Vec::new();
            let mut default_effort = None;

            match client
                .set_config_option(&session.session_id, cfg_id, model_trimmed)
                .await
            {
                Ok(res) => {
                    if let Some(configs) = res.get("configOptions").and_then(|v| v.as_array()) {
                        let (_eid, efforts, def) =
                            extract_effort_options_from_configs(configs);
                        supported_efforts = efforts;
                        default_effort = def;
                    }
                }
                Err(cfg_err) => {
                    if let Err(model_err) = client
                        .request(
                            "session/set_model",
                            json!({
                                "sessionId": session.session_id,
                                "modelId": model_trimmed,
                            }),
                            ACP_HANDSHAKE_TIMEOUT,
                        )
                        .await
                    {
                        // Both selection paths rejected the explicitly probed
                        // model: fail the probe instead of attributing the
                        // session-default model's efforts to this model.
                        client.terminate().await;
                        return Err(ExternalError::ProcessFailed {
                            code: None,
                            message: format!(
                                "ACP probe: agent rejected model '{model_trimmed}' (session/set_config_option: {cfg_err}; session/set_model: {model_err})"
                            ),
                        });
                    }
                }
            }

            let base_match = session.models.iter().find(|m| m.id == model_trimmed);
            if supported_efforts.is_empty() {
                if let Some(matched) = base_match {
                    if !matched.supported_efforts.is_empty() {
                        supported_efforts = matched.supported_efforts.clone();
                        if default_effort.is_none() {
                            default_effort = matched.default_effort.clone();
                        }
                    }
                }
            }

            let is_free = base_match
                .map(|m| m.is_free)
                .unwrap_or_else(|| is_free_model_id(model_trimmed));

            let supports_reasoning = !supported_efforts.is_empty();
            Some(ProviderModelInfo {
                id: model_trimmed.to_string(),
                display_name: base_match.and_then(|m| m.display_name.clone()),
                is_free,
                context_window: None,
                supported_efforts,
                default_effort,
                supports_reasoning,
                ..Default::default()
            })
        }
        None => None,
    };

    client.terminate().await;

    let mut models = session.models;
    if models.is_empty() && effort_model.is_none() && preset == AcpPreset::OpenCode {
        if let Ok(cli_models) = probe_opencode_cli_models(&binary, &abs_cwd, env).await {
            if !cli_models.is_empty() {
                models = cli_models;
            }
        }
    }

    Ok((models, probed))
}

async fn probe_opencode_cli_models(
    binary: &Path,
    cwd: &Path,
    env: &BTreeMap<String, String>,
) -> ExternalResult<Vec<ProviderModelInfo>> {
    let args = vec!["models".to_string()];
    let mut cmd = build_os_command(binary, &args);
    // Same cleared, allowlisted environment as the ACP spawn itself:
    // this fallback binary is still an ACP child of the daemon.
    apply_allowlisted_env(&mut cmd, env);
    cmd.current_dir(cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let output = tokio::time::timeout(Duration::from_secs(12), cmd.output())
        .await
        .map_err(|_| ExternalError::ProcessFailed {
            code: None,
            message: "opencode models timed out".to_string(),
        })?
        .map_err(|e| ExternalError::ProcessFailed {
            code: None,
            message: format!("failed running opencode models: {e}"),
        })?;

    if !output.status.success() {
        return Ok(Vec::new());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut out = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.contains(' ') {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        let is_free =
            lower.contains(":free") || lower.contains("-free") || lower.starts_with("opencode/");
        out.push(ProviderModelInfo {
            id: trimmed.to_string(),
            display_name: None,
            is_free,
            context_window: None,
            supported_efforts: Vec::new(),
            default_effort: None,
            ..Default::default()
        });
    }
    Ok(out)
}

const KNOWN_EFFORT_ORDER: &[&str] = &[
    "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];

fn sort_efforts_canonical(efforts: &mut Vec<String>) {
    efforts.sort_by(|a, b| {
        let ia = KNOWN_EFFORT_ORDER
            .iter()
            .position(|k| k.eq_ignore_ascii_case(a))
            .unwrap_or(usize::MAX);
        let ib = KNOWN_EFFORT_ORDER
            .iter()
            .position(|k| k.eq_ignore_ascii_case(b))
            .unwrap_or(usize::MAX);
        ia.cmp(&ib).then_with(|| a.cmp(b))
    });
    efforts.dedup();
}

fn is_free_model_id(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    lower.contains(":free") || lower.contains("-free") || lower.starts_with("opencode/")
}

fn extract_effort_options_from_configs(
    configs: &[Value],
) -> (Option<String>, Vec<String>, Option<String>) {
    for cfg in configs {
        let cid = cfg.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let category = cfg.get("category").and_then(|v| v.as_str()).unwrap_or("");
        if (category == "thought_level" || cid.contains("effort") || cid.contains("reasoning"))
            && !cid.is_empty()
        {
            let mut efforts = Vec::new();
            if let Some(opts) = cfg.get("options").and_then(|v| v.as_array()) {
                for opt in opts {
                    if let Some(val) = opt
                        .get("value")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                    {
                        efforts.push(val.to_string());
                    }
                }
            }
            sort_efforts_canonical(&mut efforts);
            let default_effort = cfg
                .get("currentValue")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                .map(str::to_string);
            return (Some(cid.to_string()), efforts, default_effort);
        }
    }
    (None, Vec::new(), None)
}

pub(super) fn extract_models_from_session_new(
    res: &Value,
) -> (Vec<ProviderModelInfo>, Option<String>, Option<String>) {
    let mut avail_models = Vec::new();
    let mut cfg_models = Vec::new();
    let mut model_config_id = None;
    let mut current_model_id: Option<String> = None;
    let mut effort_config_id = None;
    let mut session_efforts = Vec::new();
    let mut session_default_effort = None;

    let raw_models = res
        .get("availableModels")
        .and_then(|v| v.as_array())
        .or_else(|| {
            res.get("models")
                .and_then(|m| m.get("availableModels"))
                .and_then(|v| v.as_array())
        });

    if let Some(arr) = raw_models {
        for item in arr {
            let Some(id) = item
                .get("modelId")
                .or_else(|| item.get("id"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let display_name = item
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            avail_models.push(ProviderModelInfo {
                id: id.to_string(),
                display_name,
                is_free: is_free_model_id(id),
                context_window: None,
                supported_efforts: Vec::new(),
                default_effort: None,
                ..Default::default()
            });
        }
    }

    if let Some(configs) = res.get("configOptions").and_then(|v| v.as_array()) {
        let (eff_id, eff_list, def_eff) = extract_effort_options_from_configs(configs);
        effort_config_id = eff_id;
        session_efforts = eff_list;
        session_default_effort = def_eff;

        for cfg in configs {
            let cid = cfg.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let category = cfg.get("category").and_then(|v| v.as_str()).unwrap_or("");
            if category == "model" || cid == "model" {
                if !cid.is_empty() {
                    model_config_id = Some(cid.to_string());
                }
                if current_model_id.is_none() {
                    current_model_id = cfg
                        .get("currentValue")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                }
                if let Some(opts) = cfg.get("options").and_then(|v| v.as_array()) {
                    for opt in opts {
                        let Some(val) = opt
                            .get("value")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        else {
                            continue;
                        };
                        let display_name =
                            opt.get("name").and_then(|v| v.as_str()).map(str::to_string);
                        cfg_models.push(ProviderModelInfo {
                            id: val.to_string(),
                            display_name,
                            is_free: is_free_model_id(val),
                            context_window: None,
                            supported_efforts: Vec::new(),
                            default_effort: None,
                            ..Default::default()
                        });
                    }
                }
            }
        }
    }

    let models = if !cfg_models.is_empty() && !avail_models.is_empty() {
        // Collapse `agy`-style `{base_id}-{effort}` entries in `availableModels` onto clean base models.
        let mut consumed_avail = vec![false; avail_models.len()];
        for base in &mut cfg_models {
            let mut matched_efforts = Vec::new();
            for (idx, av) in avail_models.iter().enumerate() {
                if av.id == base.id {
                    consumed_avail[idx] = true;
                    continue;
                }
                if let Some(suffix) = av.id.strip_prefix(&format!("{}-", base.id)) {
                    let suffix_lc = suffix.to_ascii_lowercase();
                    if KNOWN_EFFORT_ORDER.contains(&suffix_lc.as_str()) {
                        consumed_avail[idx] = true;
                        matched_efforts.push(suffix_lc);
                    }
                }
            }
            sort_efforts_canonical(&mut matched_efforts);
            base.supported_efforts = matched_efforts;
            if Some(base.id.as_str()) == current_model_id.as_deref()
                && !base.supported_efforts.is_empty()
            {
                base.default_effort = session_default_effort.clone();
            }
        }
        for (idx, av) in avail_models.into_iter().enumerate() {
            if !consumed_avail[idx] && !cfg_models.iter().any(|b| b.id == av.id) {
                cfg_models.push(av);
            }
        }
        cfg_models
    } else if !cfg_models.is_empty() {
        if let Some(cur) = current_model_id.as_deref() {
            if let Some(entry) = cfg_models.iter_mut().find(|m| m.id == cur) {
                entry.supported_efforts = session_efforts;
                entry.default_effort = session_default_effort;
            }
        }
        cfg_models
    } else {
        if let Some(cur) = current_model_id.as_deref() {
            if let Some(entry) = avail_models.iter_mut().find(|m| m.id == cur) {
                entry.supported_efforts = session_efforts;
                entry.default_effort = session_default_effort;
            }
        }
        avail_models
    };

    (models, model_config_id, effort_config_id)
}
