mod core;
mod defs;
mod filesystem;
mod jobs;
mod luau_plugin;
mod recall;
mod registry;
mod shell;
mod validation;
mod weaken;

#[cfg(test)]
mod tests;

pub use core::{cap_tool_output, with_tool_timeout, DEFAULT_TOOL_OUTPUT_MAX_BYTES};
pub use defs::{builtin_tool_defs, builtin_tool_defs_including_fs_edit, builtin_tool_schema};
pub use filesystem::{
    exec_fs_edit, exec_fs_glob, exec_fs_grep, exec_fs_read_capped, exec_fs_write,
    resolve_workspace_path,
};
pub use jobs::{
    current_boot_id, job_paths, kill_shell_job, new_job_id, probe_shell_job, proc_starttime,
    spawn_background_shell, JobProbe, JobProbeStatus,
};
pub use luau_plugin::exec_create_luau_plugin;
pub use recall::exec_recall_history;
pub use registry::{ToolRegistry, ToolSource};
pub use shell::{exec_shell_exec_capped, shell_output_to_json_capped};
pub use validation::{validate_tool_args, validate_tool_args_for};

#[cfg(test)]
pub use defs::fs_edit_tool_def;
#[cfg(test)]
pub use filesystem::exec_fs_read;
#[cfg(test)]
pub use jobs::pid_is_live;
#[cfg(test)]
pub use registry::is_valid_tool_name;
#[cfg(test)]
pub use shell::{is_sensitive_env_name, shell_output_to_json, ShellOutput};
// Only the unix shell tests call the fixed-budget wrapper and the marker
// helper; importing them under `#[cfg(test)]` alone would be an unused
// import on Windows.
#[cfg(all(test, unix))]
pub(crate) use shell::{exec_shell_exec, stream_truncation_marker};
