// SPDX-License-Identifier: MIT
//! Per-tool configuration and data folders.
//!
//! * Installed mode: `%APPDATA%\LBF\<tool>` (settings) and `%LOCALAPPDATA%\LBF\<tool>` (data).
//! * Portable mode: a file named `portable` next to the exe moves both into `.\data\`.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub portable: bool,
    /// Roaming settings folder for this tool.
    pub config_dir: PathBuf,
    /// Local data folder (caches, databases, crash reports).
    pub data_dir: PathBuf,
    /// Shared preferences file for all tools (`common.toml`).
    pub common_file: PathBuf,
}

impl AppPaths {
    pub fn new(tool_id: &str) -> AppPaths {
        let exe_dir = lbf_win::process::exe_dir();
        Self::resolve(tool_id, &exe_dir, exe_dir.join("portable").exists())
    }

    fn resolve(tool_id: &str, exe_dir: &Path, portable: bool) -> AppPaths {
        if portable {
            let base = exe_dir.join("data");
            return AppPaths {
                portable,
                config_dir: base.join("config").join(tool_id),
                data_dir: base.join("local").join(tool_id),
                common_file: base.join("config").join("common.toml"),
            };
        }
        let env_dir = |k: &str, fallback: &str| std::env::var_os(k).map(PathBuf::from).unwrap_or_else(|| exe_dir.join(fallback));
        let roaming = env_dir("APPDATA", "data").join("LBF");
        let local = env_dir("LOCALAPPDATA", "data").join("LBF");
        AppPaths { portable, config_dir: roaming.join(tool_id), data_dir: local.join(tool_id), common_file: roaming.join("common.toml") }
    }

    pub fn settings_file(&self) -> PathBuf {
        self.config_dir.join("settings.toml")
    }

    pub fn crash_dir(&self) -> PathBuf {
        self.data_dir.join("crashes")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_layout() {
        let p = AppPaths::resolve("hash", Path::new(r"C:\Tools\LBF"), true);
        assert_eq!(p.settings_file(), PathBuf::from(r"C:\Tools\LBF\data\config\hash\settings.toml"));
        assert_eq!(p.common_file, PathBuf::from(r"C:\Tools\LBF\data\config\common.toml"));
    }
}
