// SPDX-License-Identifier: MIT
//! Default-app onboarding (plan §9.3): register an app's *capabilities* per user so Windows lists it under
//! Settings → Default apps and in "Open with", then send the user to that page to choose. Windows blocks silent
//! default changes (the UserChoice hash, UCPD.sys), and LBF tools would not do them anyway.
//!
//! Written under HKCU only, all of it removed again by [`unregister`]:
//! * `Software\Classes\<ProgID>`: type name, icon, `open` command.
//! * `Software\Classes\Applications\<exe>`: friendly name, supported types, `open` command.
//! * `Software\<key>\Capabilities` (+ `FileAssociations`) and its entry in `Software\RegisteredApplications`.
//! * `Software\Classes\<.ext>\OpenWithProgids\<ProgID>`.

use lbf_win::registry::{HKEY_CURRENT_USER, RegKey, View, delete_tree, read_string};
use std::path::Path;
use windows::Win32::System::Registry::{KEY_READ, KEY_WRITE};

/// The real per-user registry root. Tests pass a scratch key instead.
pub const SOFTWARE: &str = "Software";

/// What an app registers.
#[derive(Debug, Clone, Copy)]
pub struct App<'a> {
    /// Name shown in Settings and used for `registeredAppUser`, e.g. "LBF Pad".
    pub name: &'a str,
    /// Key under `Software` for the capabilities, e.g. `LBF Tools\LBF Pad`.
    pub key: &'a str,
    pub description: &'a str,
    pub exe: &'a Path,
    /// One ProgID for every extension, e.g. `LBF.Pad.Text`.
    pub progid: &'a str,
    /// Shown as the file type, e.g. "Text document".
    pub type_name: &'a str,
    /// With the dot: ".txt".
    pub extensions: &'a [&'a str],
}

/// A further file type with its own ProgID and name (e.g. comic books next to images).
#[derive(Debug, Clone, Copy)]
pub struct FileType<'a> {
    pub progid: &'a str,
    pub type_name: &'a str,
    /// With the dot: ".cbz".
    pub extensions: &'a [&'a str],
}

fn command_for(exe: &Path) -> String {
    format!("\"{}\" \"%1\"", exe.display())
}

fn exe_name(exe: &Path) -> String {
    exe.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Opens an existing key for writing (never creates one).
fn writable(path: &str) -> windows::core::Result<Option<RegKey>> {
    RegKey::open_with(HKEY_CURRENT_USER, path, KEY_READ | KEY_WRITE, View::Default)
}

fn set(path: &str, name: &str, value: &str) -> windows::core::Result<()> {
    RegKey::create(HKEY_CURRENT_USER, path)?.set_string(name, value)
}

/// The app's main file type followed by the further ones.
fn types_of<'a>(app: &App<'a>, more: &[FileType<'a>]) -> Vec<FileType<'a>> {
    let mut v = vec![FileType { progid: app.progid, type_name: app.type_name, extensions: app.extensions }];
    v.extend_from_slice(more);
    v
}

/// Registers `app` (idempotent; also refreshes the command if the exe moved).
pub fn register(software: &str, app: &App) -> windows::core::Result<()> {
    register_with(software, app, &[])
}

/// [`register`] with further file types.
pub fn register_with(software: &str, app: &App, more: &[FileType]) -> windows::core::Result<()> {
    let classes = format!(r"{software}\Classes");
    let cmd = command_for(app.exe);
    let icon = format!("\"{}\",0", app.exe.display());
    let all = types_of(app, more);
    for t in &all {
        let pid = format!(r"{classes}\{}", t.progid);
        set(&pid, "", t.type_name)?;
        set(&pid, "FriendlyTypeName", t.type_name)?;
        set(&format!(r"{pid}\DefaultIcon"), "", &icon)?;
        set(&format!(r"{pid}\shell\open\command"), "", &cmd)?;
    }

    let appkey = format!(r"{classes}\Applications\{}", exe_name(app.exe));
    set(&appkey, "FriendlyAppName", app.name)?;
    set(&format!(r"{appkey}\shell\open\command"), "", &cmd)?;
    let types = RegKey::create(HKEY_CURRENT_USER, &format!(r"{appkey}\SupportedTypes"))?;
    for ext in all.iter().flat_map(|t| t.extensions) {
        types.set_string(ext, "")?;
    }

    let caps_rel = format!(r"{software}\{}\Capabilities", app.key);
    set(&caps_rel, "ApplicationName", app.name)?;
    set(&caps_rel, "ApplicationDescription", app.description)?;
    set(&caps_rel, "ApplicationIcon", &icon)?;
    let fa = RegKey::create(HKEY_CURRENT_USER, &format!(r"{caps_rel}\FileAssociations"))?;
    for t in &all {
        for ext in t.extensions {
            fa.set_string(ext, t.progid)?;
            set(&format!(r"{classes}\{ext}\OpenWithProgids"), t.progid, "")?;
        }
    }
    set(&format!(r"{software}\RegisteredApplications"), app.name, &caps_rel)?;
    crate::register::notify_assoc_changed();
    Ok(())
}

/// True when `app` is registered and its command points at `app.exe`.
pub fn is_registered(software: &str, app: &App) -> bool {
    is_registered_with(software, app, &[])
}

/// [`is_registered`], further file types included (false after an update that added one).
pub fn is_registered_with(software: &str, app: &App, more: &[FileType]) -> bool {
    let cmd = command_for(app.exe);
    read_string(HKEY_CURRENT_USER, &format!(r"{software}\RegisteredApplications"), app.name).is_some()
        && types_of(app, more)
            .iter()
            .all(|t| read_string(HKEY_CURRENT_USER, &format!(r"{software}\Classes\{}\shell\open\command", t.progid), "").as_deref() == Some(cmd.as_str()))
}

/// If the app was registered from another folder (moved, updated), points the registration at this copy.
pub fn follow_exe(software: &str, app: &App) {
    follow_exe_with(software, app, &[]);
}

/// [`follow_exe`] that also adds file types a newer version brought.
pub fn follow_exe_with(software: &str, app: &App, more: &[FileType]) {
    if read_string(HKEY_CURRENT_USER, &format!(r"{software}\RegisteredApplications"), app.name).is_some() && !is_registered_with(software, app, more) {
        let _ = register_with(software, app, more);
    }
}

/// Removes everything [`register`] wrote. Associations other apps made are untouched.
pub fn unregister(software: &str, app: &App) -> windows::core::Result<()> {
    unregister_with(software, app, &[])
}

/// [`unregister`] for what [`register_with`] wrote.
pub fn unregister_with(software: &str, app: &App, more: &[FileType]) -> windows::core::Result<()> {
    let classes = format!(r"{software}\Classes");
    let all = types_of(app, more);
    if let Ok(Some(k)) = writable(&format!(r"{software}\RegisteredApplications")) {
        let _ = k.delete_value(app.name);
    }
    for t in &all {
        for ext in t.extensions {
            if let Ok(Some(k)) = writable(&format!(r"{classes}\{ext}\OpenWithProgids")) {
                let _ = k.delete_value(t.progid);
            }
        }
    }
    let _ = delete_tree(HKEY_CURRENT_USER, &format!(r"{software}\{}", app.key));
    let _ = delete_tree(HKEY_CURRENT_USER, &format!(r"{classes}\Applications\{}", exe_name(app.exe)));
    for t in &all {
        let _ = delete_tree(HKEY_CURRENT_USER, &format!(r"{classes}\{}", t.progid));
    }
    crate::register::notify_assoc_changed();
    Ok(())
}

/// The ProgID the user chose for `ext` in Windows (read only), e.g. "LBF.Pad.Text".
pub fn current_choice(ext: &str) -> Option<String> {
    read_string(HKEY_CURRENT_USER, &format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{ext}\UserChoice"), "ProgId")
}

/// Settings → Default apps, opened on the app's own page where Windows supports it (Windows 11).
pub fn settings_uri(name: &str) -> String {
    let mut q = String::new();
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            q.push(b as char);
        } else {
            q.push_str(&format!("%{b:02X}"));
        }
    }
    format!("ms-settings:defaultapps?registeredAppUser={q}")
}

/// Opens [`settings_uri`]; Windows 10 shows the general Default apps page for the same link.
pub fn open_settings(name: &str) -> windows::core::Result<()> {
    lbf_win::process::open_with_shell(&settings_uri(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_and_remove_in_a_scratch_key() {
        // Never the real Software key in tests.
        let root = format!(r"Software\LBF Tools\Test\Defaults-{}", std::process::id());
        let exe = Path::new(r"C:\Tools\lbfpad.exe");
        let app = App {
            name: "LBF Pad",
            key: r"LBF Tools\LBF Pad",
            description: "Light text editor",
            exe,
            progid: "LBF.Pad.Text",
            type_name: "Text document",
            extensions: &[".txt", ".log"],
        };
        assert!(!is_registered(&root, &app));
        register(&root, &app).unwrap();
        assert!(is_registered(&root, &app));
        let r = |p: &str, n: &str| read_string(HKEY_CURRENT_USER, &format!(r"{root}\{p}"), n);
        assert_eq!(r("RegisteredApplications", "LBF Pad").unwrap(), format!(r"{root}\LBF Tools\LBF Pad\Capabilities"));
        assert_eq!(r(r"LBF Tools\LBF Pad\Capabilities\FileAssociations", ".log").as_deref(), Some("LBF.Pad.Text"));
        assert_eq!(r(r"Classes\LBF.Pad.Text\shell\open\command", "").as_deref(), Some(r#""C:\Tools\lbfpad.exe" "%1""#));
        assert_eq!(r(r"Classes\.txt\OpenWithProgids", "LBF.Pad.Text").as_deref(), Some(""));
        assert_eq!(r(r"Classes\Applications\lbfpad.exe\SupportedTypes", ".txt").as_deref(), Some(""));
        // Another app's Open-with entry survives removal.
        set(&format!(r"{root}\Classes\.txt\OpenWithProgids"), "Other.Editor", "").unwrap();
        // A moved exe is followed.
        let moved = App { exe: Path::new(r"D:\New\lbfpad.exe"), ..app };
        assert!(!is_registered(&root, &moved));
        follow_exe(&root, &moved);
        assert!(is_registered(&root, &moved));
        unregister(&root, &moved).unwrap();
        assert!(!is_registered(&root, &moved));
        assert!(r(r"Classes\LBF.Pad.Text\shell\open\command", "").is_none());
        assert!(r("RegisteredApplications", "LBF Pad").is_none());
        assert!(r(r"Classes\.txt\OpenWithProgids", "LBF.Pad.Text").is_none());
        assert_eq!(r(r"Classes\.txt\OpenWithProgids", "Other.Editor").as_deref(), Some(""));
        let _ = delete_tree(HKEY_CURRENT_USER, &root);
    }

    #[test]
    fn further_file_types() {
        let root = format!(r"Software\LBF Tools\Test\Types-{}", std::process::id());
        let app = App {
            name: "LBF View",
            key: r"LBF Tools\LBF View",
            description: "Viewer",
            exe: Path::new(r"C:\Tools\lbfview.exe"),
            progid: "LBF.View.Image",
            type_name: "Image",
            extensions: &[".png"],
        };
        let more = [FileType { progid: "LBF.View.Comic", type_name: "Comic book", extensions: &[".cbz"] }];
        let r = |p: &str, n: &str| read_string(HKEY_CURRENT_USER, &format!(r"{root}\{p}"), n);
        // Registered by an older version without the second type: the update adds it.
        register(&root, &app).unwrap();
        assert!(is_registered(&root, &app) && !is_registered_with(&root, &app, &more));
        follow_exe_with(&root, &app, &more);
        assert!(is_registered_with(&root, &app, &more));
        assert_eq!(r(r"Classes\LBF.View.Comic", "").as_deref(), Some("Comic book"));
        let fa = r"LBF Tools\LBF View\Capabilities\FileAssociations";
        assert_eq!((r(fa, ".png").unwrap(), r(fa, ".cbz").unwrap()), ("LBF.View.Image".into(), "LBF.View.Comic".into()));
        unregister_with(&root, &app, &more).unwrap();
        assert!(r(r"Classes\LBF.View.Comic", "").is_none() && r(r"Classes\.cbz\OpenWithProgids", "LBF.View.Comic").is_none());
        let _ = delete_tree(HKEY_CURRENT_USER, &root);
    }

    #[test]
    fn settings_link() {
        assert_eq!(settings_uri("LBF Pad"), "ms-settings:defaultapps?registeredAppUser=LBF%20Pad");
    }
}
