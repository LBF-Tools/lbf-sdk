// SPDX-License-Identifier: MIT
//! TOML settings with forgiving loads and atomic saves.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::Path;

/// Loads `path`, falling back to `T::default()` when missing or unreadable.
/// Unknown keys are ignored and missing keys take defaults (use `#[serde(default)]`).
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read_to_string(path).ok().and_then(|s| toml::from_str(&s).ok()).unwrap_or_default()
}

/// Saves atomically: write a temp file next to the target, then rename over it.
pub fn save<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    let text = toml::to_string_pretty(value).map_err(std::io::Error::other)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
}

/// Preferences shared by all LBF tools (`common.toml`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CommonSettings {
    /// UI language tag (`en`, `fa`); `None` follows Windows.
    pub language: Option<String>,
    pub theme: ThemePref,
}

/// Name of the message broadcast (via `RegisterWindowMessageW`) after `common.toml` changes.
pub const SETTINGS_CHANGED_MESSAGE: &str = "LBF.CommonSettingsChanged";

/// Location of `common.toml` for the running executable (honours portable mode).
pub fn common_file() -> std::path::PathBuf {
    crate::AppPaths::new("_").common_file
}

/// Saves shared settings and notifies every running LBF tool.
pub fn save_common_and_notify(s: &CommonSettings) -> std::io::Result<()> {
    save(&common_file(), s)?;
    crate::broadcast::settings_changed();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip_and_defaults() {
        let dir = std::env::temp_dir().join(format!("lbf-core-test-{}", std::process::id()));
        let f = dir.join("common.toml");
        let s = CommonSettings { language: Some("fa".into()), theme: ThemePref::Dark };
        save(&f, &s).unwrap();
        assert_eq!(load::<CommonSettings>(&f), s);
        std::fs::write(&f, "theme = \"light\"\nunknown = 1\n").unwrap();
        assert_eq!(load::<CommonSettings>(&f), CommonSettings { language: None, theme: ThemePref::Light });
        assert_eq!(load::<CommonSettings>(&dir.join("missing.toml")), CommonSettings::default());
        let _ = std::fs::remove_dir_all(dir);
    }
}
