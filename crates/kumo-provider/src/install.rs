//! Whitelisted installation of the CLI runtimes that ACP providers shell out to,
//! plus the credential guidance the SDK-backed providers need.
//!
//! `kumod` runs as a long-lived service, so a missing runtime is a normal state
//! rather than a bug: the catalog reports it as unavailable and the UI offers to
//! install it. Installation is deliberately a closed set — the request body only
//! selects a rail id, and every command string comes from this module, never from
//! the caller.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex as StdMutex, OnceLock};
use std::time::{Duration, Instant};

use kumo_proto::{
    ProviderInstallAction, ProviderInstallKind, ProviderInstallResponse, ProviderSetupStep,
};

use super::auth_probe::cli_version;
use super::login::setup_step_after_install;
use tokio::process::Command;

use super::resolve_cli_binary;

/// Bounded well under the 180 s `/api` request deadline so the caller gets a
/// real JSON error instead of a severed connection.
pub const INSTALL_TIMEOUT: Duration = Duration::from_secs(150);

/// How much trailing stdout/stderr is echoed back to the UI.
const OUTPUT_TAIL_LIMIT: usize = 4_000;

/// How the daemon obtains a provider's runtime dependency.
#[derive(Debug, Clone)]
pub enum InstallRecipe {
    /// `npm install -g --prefix <prefix> <package>`, where the prefix is the Node
    /// installation that owns the `npm` binary (already on the daemon's PATH).
    Npm { package: &'static str },
    /// The vendor's own installer script, downloaded and run with `bash`. The
    /// binary is placed in the given directory.
    OfficialScript {
        url: &'static str,
        /// Directory the vendor installer may override with its `--dir` flag.
        dir_flag: &'static str,
    },
}

/// A known installation path for a provider's missing runtime dependency.
#[derive(Debug, Clone)]
pub struct InstallSpec {
    pub rail_id: &'static str,
    pub kind: ProviderInstallKind,
    /// Binary that must resolve for the provider to become available.
    pub binary: &'static str,
    /// Command shown verbatim in the UI, whether or not the daemon runs it.
    pub command_display: String,
    /// Human-readable self-update command for an installed CLI (e.g.
    /// `opencode upgrade`, which auto-detects the install method). `None`
    /// means an update reruns the install recipe instead (official-script
    /// rails) and the install command doubles as the update display.
    pub upgrade_command: Option<String>,
    /// Recipe the daemon runs itself; `None` means manual-only.
    pub recipe: Option<InstallRecipe>,
}

impl InstallSpec {
    pub fn detect(&self) -> Option<PathBuf> {
        resolve_cli_binary(self.binary)
    }

    pub fn is_installed(&self) -> bool {
        self.detect().is_some()
    }
}

/// The install contract for one catalog rail, or `None` when the provider has no
/// CLI dependency (API-key providers and the compiled-in
/// Copilot SDK all need nothing installed).
pub fn install_spec(rail_id: &str) -> Option<InstallSpec> {
    match rail_id {
        // `@opencode/cli` is the v2 npm package whose `opencode` binary
        // exposes both `opencode acp` and `opencode models`, which is what
        // the ACP adapter drives. (The v1 `opencode-ai` package is stale.)
        "acp_opencode" => Some(InstallSpec {
            rail_id: "acp_opencode",
            kind: ProviderInstallKind::Automatic,
            binary: "opencode",
            command_display: "npm install -g @opencode/cli".to_string(),
            upgrade_command: Some("opencode upgrade".to_string()),
            recipe: Some(InstallRecipe::Npm {
                package: "@opencode/cli",
            }),
        }),
        // Google ships an official installer that verifies the release checksum
        // before writing the binary. It targets `~/.local/bin` by default, which
        // `resolve_cli_binary` already searches even when the daemon's PATH does
        // not carry it.
        "acp_antigravity" => Some(InstallSpec {
            rail_id: "acp_antigravity",
            kind: ProviderInstallKind::Automatic,
            binary: "agy",
            command_display: "curl -fsSL https://antigravity.google/cli/install.sh | bash"
                .to_string(),
            // No separate upgrade command: updating Antigravity reruns the
            // official installer, which replaces the binary in place.
            upgrade_command: None,
            recipe: Some(InstallRecipe::OfficialScript {
                url: "https://antigravity.google/cli/install.sh",
                dir_flag: "--dir",
            }),
        }),
        _ => None,
    }
}

/// Install a provider's CLI dependency and report whether it became usable.
///
/// Install keeps the original behaviour (no-op when the binary already
/// resolves). Update runs the CLI's own self-update command when the spec
/// declares one (opencode upgrade), otherwise it reruns the install recipe
/// (npm rails reinstall package@latest; official-script rails rerun the
/// vendor installer). An update against a missing binary falls through to
/// the plain install path, so the endpoint is safe to call in either state.
pub async fn install_cli(
    spec: &InstallSpec,
    action: ProviderInstallAction,
) -> ProviderInstallResponse {
    let is_update = action == ProviderInstallAction::Update;
    let existing = spec.detect();
    let use_upgrade = is_update && existing.is_some() && spec.upgrade_command.is_some();
    let before_version = if existing.is_some() {
        cli_version(spec.binary)
    } else {
        None
    };
    if !is_update {
        if let Some(existing) = &existing {
            return ProviderInstallResponse {
                ok: true,
                installed: true,
                command: Some(spec.command_display.clone()),
                output: None,
                detail: Some(format!("Already installed at {}", existing.display())),
                error: None,
                next_step: setup_step_after_install(spec.rail_id),
            };
        }
    }

    let recipe = spec.recipe.clone();
    if !use_upgrade && recipe.is_none() {
        return ProviderInstallResponse {
            ok: false,
            installed: existing.is_some(),
            command: Some(
                spec.upgrade_command
                    .clone()
                    .unwrap_or_else(|| spec.command_display.clone()),
            ),
            output: None,
            detail: None,
            error: Some(
                "This provider has no unattended installer; install it manually and reload."
                    .to_string(),
            ),
            next_step: if is_update && existing.is_some() {
                setup_step_after_install(spec.rail_id)
            } else {
                ProviderSetupStep::InstallCli
            },
        };
    }

    let outcome = if use_upgrade {
        match &existing {
            Some(binary) => run_binary_upgrade(binary).await,
            None => Err(RunFailure {
                command: None,
                message: "Cannot update a CLI that is not installed.".to_string(),
            }),
        }
    } else {
        match recipe {
            Some(InstallRecipe::Npm { package }) => {
                let effective_package = if is_update {
                    format!("{package}@latest")
                } else {
                    package.to_string()
                };
                install_via_npm(&effective_package)
                    .await
                    .map(|(command, output)| (command, output, true))
            }
            Some(InstallRecipe::OfficialScript { url, dir_flag }) => {
                install_via_official_script(url, dir_flag)
                    .await
                    .map(|(command, output)| (command, output, true))
            }
            None => Err(RunFailure {
                command: spec.upgrade_command.clone(),
                message: "This provider has no unattended update path.".to_string(),
            }),
        }
    };

    let (command_display, combined_output, exited_ok) = match outcome {
        Ok(pair) => pair,
        Err(RunFailure { command, message }) => {
            let still_installed = spec.is_installed();
            return ProviderInstallResponse {
                ok: false,
                installed: still_installed,
                command: Some(command.unwrap_or(spec.command_display.clone())),
                output: None,
                detail: None,
                error: Some(message),
                next_step: if is_update && still_installed {
                    setup_step_after_install(spec.rail_id)
                } else {
                    ProviderSetupStep::InstallCli
                },
            };
        }
    };

    let tail = tail_chars(combined_output.trim(), OUTPUT_TAIL_LIMIT);

    // The exit code is not authoritative for installs: installers exit
    // non-zero on benign warnings, and a stale shell hash can hide a
    // successful install. Success is defined by the binary resolving. For
    // a self-upgrade the exit code counts again -- or the version moving --
    // because the binary resolved before the attempt too.
    let detected = spec.detect();
    let installed = detected.is_some();
    let after_version = if installed {
        cli_version(spec.binary)
    } else {
        None
    };
    let version_increased = matches!(
        (&before_version, &after_version),
        (Some(before), Some(after)) if version_is_newer(before, after)
    );
    let ok = if use_upgrade {
        installed && (exited_ok || version_increased)
    } else {
        installed
    };

    ProviderInstallResponse {
        ok,
        installed,
        command: Some(command_display),
        output: if tail.is_empty() { None } else { Some(tail) },
        detail: detected.as_ref().map(|path| {
            let version_note = after_version
                .as_ref()
                .map(|version| format!(" (version {version})"))
                .unwrap_or_default();
            let verb = if is_update { "Updated" } else { "Installed" };
            format!("{verb} at {}{}", path.display(), version_note)
        }),
        error: if ok {
            None
        } else if is_update {
            Some(format!(
                "The update finished but `{}` did not reach a confirmed updated state. Check the installer output.",
                spec.binary
            ))
        } else {
            Some(format!(
                "The installer finished but `{}` is still not resolvable. Check the installer output.",
                spec.binary
            ))
        },
        next_step: if ok || (is_update && installed) {
            setup_step_after_install(spec.rail_id)
        } else {
            ProviderSetupStep::InstallCli
        },
    }
}

/// A failure that happened before any installer process produced output.
struct RunFailure {
    command: Option<String>,
    message: String,
}

fn join_output(output: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// Run a CLI self-upgrade ([binary, upgrade]) and report whether it exited
/// successfully. The binary auto-detects its own install method, so no
/// package-manager knowledge is needed here.
async fn run_binary_upgrade(binary: &Path) -> Result<(String, String, bool), RunFailure> {
    let command_display = format!("{} upgrade", binary.display());
    let mut cmd = Command::new(binary);
    cmd.arg("upgrade")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    match tokio::time::timeout(INSTALL_TIMEOUT, cmd.output()).await {
        Err(_) => Err(RunFailure {
            command: Some(command_display),
            message: format!("Update timed out after {}s.", INSTALL_TIMEOUT.as_secs()),
        }),
        Ok(Err(err)) => Err(RunFailure {
            command: Some(command_display),
            message: format!("Failed to run the upgrade: {err}"),
        }),
        Ok(Ok(output)) => Ok((
            command_display,
            join_output(&output),
            output.status.success(),
        )),
    }
}

/// How long a resolved latest-version answer is trusted before re-checking.
const LATEST_VERSION_CACHE_TTL: Duration = Duration::from_secs(60 * 60);

static LATEST_VERSION_CACHE: OnceLock<StdMutex<HashMap<String, (Instant, String)>>> =
    OnceLock::new();

fn latest_version_cache() -> &'static StdMutex<HashMap<String, (Instant, String)>> {
    LATEST_VERSION_CACHE.get_or_init(|| StdMutex::new(HashMap::new()))
}

/// Newest upstream CLI version for a rail, when one can be determined
/// cheaply. Results are cached for one hour so listing the catalog does
/// not hit the network on every request; failures are not cached.
pub async fn latest_cli_version(rail_id: &str) -> Option<String> {
    let rail_id = rail_id.trim();
    if let Ok(cache) = latest_version_cache().lock() {
        if let Some((checked_at, version)) = cache.get(rail_id) {
            if checked_at.elapsed() < LATEST_VERSION_CACHE_TTL {
                return Some(version.clone());
            }
        }
    }

    let latest = match rail_id {
        "acp_opencode" => fetch_opencode_latest_version().await,
        // Antigravity has no reliable machine-readable latest-version
        // source (the installer script carries no queryable version
        // manifest), so the catalog leaves latest_cli_version as None and
        // update_available stays false. The update action still works by
        // rerunning the official installer.
        _ => None,
    };

    if let Some(version) = &latest {
        if let Ok(mut cache) = latest_version_cache().lock() {
            cache.insert(rail_id.to_string(), (Instant::now(), version.clone()));
        }
    }
    latest
}

/// Latest OpenCode release from the GitHub releases API (tag_name like
/// v2.4.6), with a short 3s timeout so a slow network cannot stall the
/// catalog listing.
async fn fetch_opencode_latest_version() -> Option<String> {
    let url = "https://api.github.com/repos/anomalyco/opencode/releases/latest";
    let response = super::shared_client()
        .get(url)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let value: serde_json::Value = response.json().await.ok()?;
    parse_latest_cli_tag(value.get("tag_name")?.as_str()?)
}

/// Parse a release tag (v2.4.6 or 2.4.6) into a bare dotted-numeric
/// version, rejecting anything else so a surprise tag shape can never
/// poison the comparison.
pub fn parse_latest_cli_tag(tag: &str) -> Option<String> {
    let trimmed = tag.trim();
    let candidate = if (trimmed.starts_with('v') || trimmed.starts_with('V'))
        && trimmed.len() > 1
        && trimmed[1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
    {
        &trimmed[1..]
    } else {
        trimmed
    };
    let mut parts = candidate.split('.');
    if parts.clone().count() >= 2
        && parts.all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
    {
        Some(candidate.to_string())
    } else {
        None
    }
}

/// Numeric dotted-version comparison: latest is newer than installed when
/// its tuple (missing components count as 0, non-numeric suffixes after
/// the leading digits of a component are ignored) sorts strictly after.
pub fn version_is_newer(installed: &str, latest: &str) -> bool {
    let installed_parts = version_tuple(installed);
    let latest_parts = version_tuple(latest);
    let len = installed_parts.len().max(latest_parts.len());
    for index in 0..len {
        let installed_component = installed_parts.get(index).copied().unwrap_or(0);
        let latest_component = latest_parts.get(index).copied().unwrap_or(0);
        if latest_component != installed_component {
            return latest_component > installed_component;
        }
    }
    false
}

fn version_tuple(version: &str) -> Vec<u64> {
    let trimmed = version.trim();
    let candidate = if (trimmed.starts_with('v') || trimmed.starts_with('V'))
        && trimmed.len() > 1
        && trimmed[1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
    {
        &trimmed[1..]
    } else {
        trimmed
    };
    candidate
        .split('.')
        .map(|part| {
            let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u64>().unwrap_or(0)
        })
        .collect()
}

async fn install_via_npm(package: &str) -> Result<(String, String), RunFailure> {
    let Some(npm) = resolve_cli_binary("npm") else {
        return Err(RunFailure {
            command: None,
            message: "npm was not found on the daemon's PATH, so the install cannot run here."
                .to_string(),
        });
    };

    let Some(prefix) = npm_install_prefix(&npm) else {
        return Err(RunFailure {
            command: None,
            message: format!("Could not derive an install prefix from {}", npm.display()),
        });
    };

    let command_display = format!(
        "{} install -g --prefix {} {}",
        npm.display(),
        prefix.display(),
        package
    );

    let mut cmd = Command::new(&npm);
    cmd.arg("install")
        .arg("-g")
        .arg("--prefix")
        .arg(&prefix)
        .arg("--no-audit")
        .arg("--no-fund")
        .arg("--loglevel=error")
        .arg(package)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    match tokio::time::timeout(INSTALL_TIMEOUT, cmd.output()).await {
        Err(_) => Err(RunFailure {
            command: Some(command_display),
            message: format!("Install timed out after {}s.", INSTALL_TIMEOUT.as_secs()),
        }),
        Ok(Err(err)) => Err(RunFailure {
            command: Some(command_display),
            message: format!("Failed to run npm: {err}"),
        }),
        Ok(Ok(output)) => Ok((command_display, join_output(&output))),
    }
}

async fn install_via_official_script(
    url: &'static str,
    dir_flag: &'static str,
) -> Result<(String, String), RunFailure> {
    let Some(bash) = resolve_cli_binary("bash") else {
        return Err(RunFailure {
            command: None,
            message: "bash was not found, so the vendor installer cannot run.".to_string(),
        });
    };
    let target_dir = user_local_bin();
    let command_display = format!("bash <{url}> {dir_flag} {}", target_dir.display());

    // Fetch the vendor script ourselves rather than piping it through a shell, so
    // the exact bytes that will run are written to a file we control and the
    // command line stays argv-only (no shell parsing of remote text).
    let script = match super::shared_client()
        .get(url)
        .timeout(Duration::from_secs(60))
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => match resp.text().await {
            Ok(text) => text,
            Err(err) => {
                return Err(RunFailure {
                    command: Some(command_display),
                    message: format!("Failed reading the installer script: {err}"),
                });
            }
        },
        Ok(resp) => {
            return Err(RunFailure {
                command: Some(command_display),
                message: format!("Installer download failed with HTTP {}", resp.status()),
            });
        }
        Err(err) => {
            return Err(RunFailure {
                command: Some(command_display),
                message: format!("Installer download failed: {err}"),
            });
        }
    };

    if let Err(err) = std::fs::create_dir_all(&target_dir) {
        return Err(RunFailure {
            command: Some(command_display),
            message: format!("Could not create {}: {err}", target_dir.display()),
        });
    }

    let script_path =
        std::env::temp_dir().join(format!("kumo-vendor-install-{}.sh", std::process::id()));
    if let Err(err) = std::fs::write(&script_path, script) {
        return Err(RunFailure {
            command: Some(command_display),
            message: format!("Could not stage the installer script: {err}"),
        });
    }

    let mut cmd = Command::new(&bash);
    cmd.arg(&script_path)
        .arg(dir_flag)
        .arg(&target_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let result = tokio::time::timeout(INSTALL_TIMEOUT, cmd.output()).await;
    // The script is single-use staging, never a cache.
    let _ = std::fs::remove_file(&script_path);

    match result {
        Err(_) => Err(RunFailure {
            command: Some(command_display),
            message: format!("Installer timed out after {}s.", INSTALL_TIMEOUT.as_secs()),
        }),
        Ok(Err(err)) => Err(RunFailure {
            command: Some(command_display),
            message: format!("Failed to run the installer: {err}"),
        }),
        Ok(Ok(output)) => Ok((command_display, join_output(&output))),
    }
}

/// `~/.local/bin`, falling back to the temp directory when there is no `HOME`.
fn user_local_bin() -> PathBuf {
    match std::env::var_os("HOME") {
        Some(home) => PathBuf::from(home).join(".local").join("bin"),
        None => std::env::temp_dir().join("kumo-local-bin"),
    }
}

/// Directory that receives globally installed binaries for the Node install that
/// owns `npm` — i.e. the parent of the `npm` executable, which is already on the
/// daemon's `PATH`.
fn npm_install_prefix(npm: &Path) -> Option<PathBuf> {
    let bin_dir = npm.parent()?;
    let name = bin_dir.file_name()?.to_str()?;
    if !name.eq_ignore_ascii_case("bin") {
        return None;
    }
    bin_dir.parent().map(Path::to_path_buf)
}

/// Keep the last `limit` characters, staying on a UTF-8 boundary.
fn tail_chars(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_string();
    }
    text.chars().skip(count - limit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_cli_backed_rails_have_install_specs() {
        assert!(install_spec("acp_opencode").is_some());
        assert!(install_spec("acp_antigravity").is_some());
        // API-key providers and the compiled-in Copilot SDK install nothing. The
        // Copilot SDK links its runtime into the binary, so a "install the CLI"
        // action would be meaningless there; it needs credentials instead.
        for rail in [
            "token_harbor",
            "open_ai_compat",
            "anthropic",
            "copilot_sdk",
            "unknown_rail",
        ] {
            assert!(install_spec(rail).is_none(), "{rail} should have no spec");
        }
    }

    #[test]
    fn both_cli_rails_are_automatic_now() {
        let opencode = install_spec("acp_opencode").unwrap();
        assert_eq!(opencode.kind, ProviderInstallKind::Automatic);
        assert!(matches!(
            opencode.recipe,
            Some(InstallRecipe::Npm {
                package: "@opencode/cli"
            })
        ));
        assert_eq!(opencode.command_display, "npm install -g @opencode/cli");
        assert_eq!(
            opencode.upgrade_command.as_deref(),
            Some("opencode upgrade")
        );
        assert_eq!(opencode.binary, "opencode");

        let agy = install_spec("acp_antigravity").unwrap();
        assert_eq!(agy.kind, ProviderInstallKind::Automatic);
        assert!(matches!(
            agy.recipe,
            Some(InstallRecipe::OfficialScript { .. })
        ));
        assert_eq!(agy.binary, "agy");
        // Antigravity updates by rerunning its installer script.
        assert_eq!(agy.upgrade_command, None);
    }

    #[test]
    fn version_is_newer_compares_numeric_components() {
        assert!(version_is_newer("2.4.5", "2.4.6"));
        assert!(!version_is_newer("2.4.6", "2.4.6"));
        assert!(!version_is_newer("2.4.6", "2.4.5"));
        assert!(version_is_newer("2.9.9", "2.10.0"));
        assert!(!version_is_newer("2.10.0", "2.9.9"));
        // Missing components count as zero; suffixes are ignored.
        assert!(version_is_newer("2.4", "2.4.1"));
        assert!(!version_is_newer("2.4.5-beta", "2.4.5"));
        assert!(version_is_newer("v2.4.5", "2.4.6"));
    }

    #[test]
    fn parse_latest_cli_tag_strips_v_and_validates() {
        assert_eq!(parse_latest_cli_tag("v2.4.6").as_deref(), Some("2.4.6"));
        assert_eq!(parse_latest_cli_tag("2.4.6").as_deref(), Some("2.4.6"));
        assert_eq!(parse_latest_cli_tag("  v1.0.0  ").as_deref(), Some("1.0.0"));
        assert_eq!(parse_latest_cli_tag("latest"), None);
        assert_eq!(parse_latest_cli_tag("v2"), None);
        assert_eq!(parse_latest_cli_tag("v2.4.x"), None);
        assert_eq!(parse_latest_cli_tag(""), None);
    }

    #[test]
    fn install_prefix_is_the_parent_of_a_bin_directory() {
        let prefix =
            npm_install_prefix(Path::new("/home/user/.nvm/versions/node/v22.23.4/bin/npm"));
        assert_eq!(
            prefix.as_deref(),
            Some(Path::new("/home/user/.nvm/versions/node/v22.23.4"))
        );

        // Anything that does not look like `<prefix>/bin/npm` is refused rather
        // than guessed, so a stray binary cannot redirect a global install.
        assert!(npm_install_prefix(Path::new("/usr/local/weird/npm")).is_none());
    }

    #[test]
    fn tail_chars_respects_utf8_boundaries() {
        assert_eq!(tail_chars("kısa", 100), "kısa");
        assert_eq!(tail_chars("ğüşiöç", 3), "iöç");
        assert_eq!(tail_chars("", 10), "");
    }
}
