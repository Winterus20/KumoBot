use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_notification::NotificationExt;

const CONFIG_FILE_NAME: &str = "daemon-config.json";
const DEFAULT_LOCAL_URL: &str = "http://127.0.0.1:8787";
const DEFAULT_REMOTE_URL: &str = "https://kumo.example.ts.net";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DaemonMode {
    Local,
    Remote,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonConfig {
    pub mode: DaemonMode,
    pub local_url: String,
    pub remote_url: String,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            mode: DaemonMode::Local,
            local_url: DEFAULT_LOCAL_URL.to_string(),
            remote_url: DEFAULT_REMOTE_URL.to_string(),
        }
    }
}

struct ConfigState(Mutex<DaemonConfig>);

fn config_file_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|err| format!("failed to resolve app config dir: {err}"))?;
    Ok(dir.join(CONFIG_FILE_NAME))
}

fn load_config_from_disk(app: &AppHandle) -> DaemonConfig {
    let Ok(path) = config_file_path(app) else {
        return DaemonConfig::default();
    };
    match fs::read_to_string(&path) {
        Ok(contents) => serde_json::from_str::<DaemonConfig>(&contents).unwrap_or_default(),
        Err(_) => DaemonConfig::default(),
    }
}

fn save_config_to_disk(app: &AppHandle, config: &DaemonConfig) -> Result<(), String> {
    let path = config_file_path(app)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create config directory: {err}"))?;
    }
    let json = serde_json::to_string_pretty(config)
        .map_err(|err| format!("failed to serialize daemon config: {err}"))?;
    fs::write(&path, json).map_err(|err| format!("failed to write daemon config: {err}"))?;
    Ok(())
}

fn normalize_url(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

fn sync_config_to_webview(app: &AppHandle, config: &DaemonConfig, only_if_unset: bool) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };

    let active_profile_id = match config.mode {
        DaemonMode::Local => "local",
        DaemonMode::Remote => "remote-vps",
    };

    let ui_settings = serde_json::json!({
        "activeProfileId": active_profile_id,
        "profiles": [
            {
                "id": "local",
                "label": "Local Daemon",
                "baseUrl": config.local_url,
                "kind": "local"
            },
            {
                "id": "remote-vps",
                "label": "Remote VPS",
                "baseUrl": config.remote_url,
                "kind": "remote"
            }
        ]
    });

    let serialized = ui_settings.to_string();
    let script = if only_if_unset {
        format!(
            "(function(){{ if(!localStorage.getItem('kumo_ui_connection_v1')){{ localStorage.setItem('kumo_ui_connection_v1', {serialized:?}); window.location.reload(); }} }})();"
        )
    } else {
        format!(
            "(function(){{ localStorage.setItem('kumo_ui_connection_v1', {serialized:?}); window.location.reload(); }})();"
        )
    };
    let _ = window.eval(&script);
}

fn toggle_main_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    match window.is_visible() {
        Ok(true) => {
            let _ = window.hide();
        }
        _ => {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
}

#[tauri::command]
fn get_daemon_config(state: State<'_, ConfigState>) -> Result<DaemonConfig, String> {
    state
        .0
        .lock()
        .map(|guard| guard.clone())
        .map_err(|_| "daemon config state lock poisoned".to_string())
}

#[tauri::command]
fn set_daemon_config(
    app: AppHandle,
    state: State<'_, ConfigState>,
    config: DaemonConfig,
) -> Result<DaemonConfig, String> {
    let normalized = DaemonConfig {
        mode: config.mode,
        local_url: normalize_url(&config.local_url, DEFAULT_LOCAL_URL),
        remote_url: normalize_url(&config.remote_url, DEFAULT_REMOTE_URL),
    };
    save_config_to_disk(&app, &normalized)?;
    {
        let mut guard = state
            .0
            .lock()
            .map_err(|_| "daemon config state lock poisoned".to_string())?;
        *guard = normalized.clone();
    }
    sync_config_to_webview(&app, &normalized, false);
    Ok(normalized)
}

#[tauri::command]
fn send_desktop_notification(app: AppHandle, title: String, body: String) -> Result<(), String> {
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|err| format!("failed to show desktop notification: {err}"))
}

fn switch_mode_from_tray(app: &AppHandle, mode: DaemonMode) {
    let updated = {
        let state = app.state::<ConfigState>();
        let Ok(mut guard) = state.0.lock() else {
            return;
        };
        guard.mode = mode;
        guard.clone()
    };
    let _ = save_config_to_disk(app, &updated);
    sync_config_to_webview(app, &updated, false);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![
            get_daemon_config,
            set_daemon_config,
            send_desktop_notification
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let config = load_config_from_disk(&handle);
            app.manage(ConfigState(Mutex::new(config.clone())));

            let toggle_item =
                MenuItem::with_id(app, "toggle_window", "Show / Hide", true, None::<&str>)?;
            let sep1 = PredefinedMenuItem::separator(app)?;
            let local_item = MenuItem::with_id(
                app,
                "mode_local",
                "Use Local kumod (127.0.0.1:8787)",
                true,
                None::<&str>,
            )?;
            let remote_item = MenuItem::with_id(
                app,
                "mode_remote",
                "Use Remote VPS",
                true,
                None::<&str>,
            )?;
            let sep2 = PredefinedMenuItem::separator(app)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;

            let menu = Menu::with_items(
                app,
                &[
                    &toggle_item,
                    &sep1,
                    &local_item,
                    &remote_item,
                    &sep2,
                    &quit_item,
                ],
            )?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("KumoBot")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "toggle_window" => toggle_main_window(app),
                    "mode_local" => switch_mode_from_tray(app, DaemonMode::Local),
                    "mode_remote" => switch_mode_from_tray(app, DaemonMode::Remote),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            tray_builder.build(app)?;

            sync_config_to_webview(&handle, &config, true);

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running KumoBot desktop application");
}
