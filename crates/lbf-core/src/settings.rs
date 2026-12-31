// SPDX-License-Identifier: MIT
//! TOML settings with forgiving loads and atomic saves.

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::Path;

/// Files that exist but could not be read. `save` leaves them alone until a `load` has worked.
fn unread() -> std::sync::MutexGuard<'static, Vec<std::path::PathBuf>> {
    static UNREAD: std::sync::Mutex<Vec<std::path::PathBuf>> = std::sync::Mutex::new(Vec::new());
    UNREAD.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads a file, also when a backup or sync program holds it for a moment.
fn read(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut tries = 0;
    loop {
        match std::fs::read(path) {
            Err(e) if tries < 10 && matches!(e.raw_os_error(), Some(32 | 33)) => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            r => return r,
        }
    }
}

/// Loads `path`, falling back to `T::default()` when missing or unreadable.
/// Unknown keys are ignored and missing keys take defaults (use `#[serde(default)]`).
/// A damaged file is kept as `<name>.toml.broken`, because the next save replaces it.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    let bytes = match read(path) {
        Ok(b) => b,
        Err(e) => {
            // It exists but cannot be read now: the defaults of today must not replace it later.
            if e.kind() != std::io::ErrorKind::NotFound {
                unread().push(path.to_path_buf());
            }
            return T::default();
        }
    };
    unread().retain(|p| p != path);
    match std::str::from_utf8(&bytes).ok().and_then(|s| toml::from_str(s).ok()) {
        Some(v) => v,
        None => {
            let _ = std::fs::write(path.with_extension("toml.broken"), &bytes);
            T::default()
        }
    }
}

/// Saves atomically: write a temp file next to the target, then rename over it.
pub fn save<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if unread().iter().any(|p| p == path) {
        return Err(std::io::Error::other(format!("{}: could not be read, so it is not replaced", path.display())));
    }
    let text = toml::to_string_pretty(value).map_err(std::io::Error::other)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("toml.tmp");
    let mut f = std::fs::File::create(&tmp)?;
    std::io::Write::write_all(&mut f, text.as_bytes())?;
    // On the drive before it replaces the old file: a power cut leaves one or the other, never an empty one.
    f.sync_all()?;
    drop(f);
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
        assert!(!dir.join("common.toml.broken").exists());
        std::fs::write(&f, "theme = \"li").unwrap();
        assert_eq!(load::<CommonSettings>(&f), CommonSettings::default());
        assert_eq!(std::fs::read(dir.join("common.toml.broken")).unwrap(), b"theme = \"li");
        // In use: defaults for now, and the file stays as it is.
        use std::os::windows::fs::OpenOptionsExt;
        save(&f, &s).unwrap();
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&f).unwrap();
        assert_eq!(load::<CommonSettings>(&f), CommonSettings::default());
        drop(lock);
        assert!(save(&f, &CommonSettings::default()).is_err());
        assert_eq!(load::<CommonSettings>(&f), s);
        save(&f, &CommonSettings::default()).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
