mod approvals;
mod bots;
mod computer;
mod error;
mod health;
mod mcp;
mod messages;
mod plugins;
mod providers;
mod rewind;
mod telemetry;
mod tool_policies;
mod vault;

#[cfg(test)]
mod tests;

pub use approvals::{decide_approval, list_approvals};
pub use bots::{
    cancel_bot, clear_bot, create_bot, delete_archived_bot, delete_archived_messages, delete_bot,
    list_archived_bots, list_bot_memories, list_bots, set_primary_bot, sweep_browser_clones,
    sweep_computer_clones, update_bot, update_memory_pin, BrowserCloneSweep, CancelBotResponse,
    ComputerCloneSweep,
};
pub(crate) use bots::{clone_lock_for, resolve_data_home};
pub use computer::{
    computer_takeover, decide_overlay_approval, get_computer_frame, get_computer_session,
    get_overlay_state, list_computer_audit, list_computer_audit_trail, set_computer_target,
    start_computer_session, stop_computer_session,
};
pub use error::ApiError;
pub use health::{api_not_found, get_health, list_events};
pub use mcp::{list_mcp_servers, upsert_mcp_server};
pub use messages::{
    cleanup_unbound_uploads, list_messages, search_messages, send_message, upload_attachment,
};
pub use plugins::{
    approve_plugin, dispatch_ui_action, list_plugin_logs, list_plugins, list_ui_panels,
    reload_plugin,
};
pub use providers::{
    get_model_prefs, install_provider, list_provider_models, list_providers,
    provider_install_status, provider_login, provider_logout, put_model_prefs, test_provider,
};
pub use rewind::{rewind_messages, rewind_preview};
pub use telemetry::{get_telemetry, refresh_telemetry};
pub use tool_policies::{delete_tool_policy, list_tool_policies};
pub use vault::{delete_vault_key, list_vault_keys, set_vault_key, DeleteVaultKeyResponse};

#[cfg(test)]
pub use approvals::ApprovalsQuery;
#[cfg(test)]
pub use health::EventsQuery;
#[cfg(test)]
pub use messages::ListMessagesQuery;
#[cfg(test)]
pub use plugins::PluginLogsQuery;
