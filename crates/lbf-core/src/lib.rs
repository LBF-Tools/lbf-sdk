// SPDX-License-Identifier: MIT
//! Core services for LBF tools: per-tool paths (with portable mode), TOML
//! settings with atomic saves, single-instance + argument forwarding, and a
//! crash handler that never uploads anything.

pub mod broadcast;
pub mod crash;
pub mod paths;
pub mod settings;
pub mod single_instance;

pub use paths::AppPaths;
pub use settings::{CommonSettings, ThemePref};

/// Static description of a tool, passed to the shared services.
#[derive(Debug, Clone, Copy)]
pub struct ToolInfo {
    /// Short id used for folders, mutexes and window classes (`hash`).
    pub id: &'static str,
    /// Display name (`LBF Hash`).
    pub name: &'static str,
    /// Version string (`env!("CARGO_PKG_VERSION")`).
    pub version: &'static str,
}
