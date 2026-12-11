//! Override-aware hook pipeline, `PluginManager`, and Cordis-style `PluginScope` lifecycle.

mod approval;
mod bridge;
mod error;
mod manager;
mod pipeline;
mod queries;
mod scope;

#[cfg(test)]
mod tests;

pub use bridge::CoreLuauHostBridge;
pub use error::{HookError, HookResult};
pub use manager::PluginManager;
pub use pipeline::permissions_expanded;
pub use scope::PluginScope;
