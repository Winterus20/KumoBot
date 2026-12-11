mod core;
mod defs;
mod filesystem;
mod jobs;
mod luau_plugin;
mod recall;
mod registry;
mod shell;
mod validation;

#[cfg(test)]
mod tests;

pub use core::{
    cap_tool_output, with_tool_timeout, DEFAULT_SHELL_TIMEOUT_SECS, DEFAULT_TOOL_OUTPUT_MAX_BYTES,
};
pub use defs::{
    builtin_tool_defs, builtin_tool_defs_including_fs_edit, builtin_tool_schema, fs_edit_tool_def,
    fs_glob_tool_def, fs_grep_tool_def, switch_model_tool_def,
};
pub use filesystem::{
    exec_fs_edit, exec_fs_glob, exec_fs_grep, exec_fs_read, exec_fs_read_capped, exec_fs_write,
    resolve_workspace_path,
};
pub use jobs::{
    current_boot_id, job_paths, kill_shell_job, new_job_id, pid_is_live, probe_shell_job,
    proc_starttime, spawn_background_shell, JobProbe, JobProbeStatus, JobSpawn,
};
pub use luau_plugin::exec_create_luau_plugin;
pub use recall::exec_recall_history;
pub use registry::{is_valid_tool_name, ToolRegistry, ToolSource};
pub use shell::{
    exec_shell_exec, exec_shell_exec_capped, is_sensitive_env_name, sanitized_shell_env,
    shell_output_to_json, shell_output_to_json_capped, ShellOutput,
};
pub use validation::{validate_tool_args, validate_tool_args_for};
