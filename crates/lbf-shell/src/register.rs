// SPDX-License-Identifier: MIT
//! Per-user (HKCU) shell registration. Everything written here can be removed
//! again with the matching `unregister_*` call; tools expose this as
//! "Install/Remove Explorer integration".

use lbf_win::registry::{HKEY_CURRENT_USER, RegKey, delete_tree};
use std::path::Path;
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use windows_core::GUID;

fn clsid_str(clsid: &GUID) -> String {
    format!("{{{clsid:?}}}")
}

/// Registers an in-proc COM server for the current user.
pub fn register_inproc_server(clsid: &GUID, dll: &Path, name: &str) -> windows_core::Result<()> {
    let c = clsid_str(clsid);
    let k = RegKey::create(HKEY_CURRENT_USER, &format!(r"Software\Classes\CLSID\{c}"))?;
    k.set_string("", name)?;
    let s = RegKey::create(HKEY_CURRENT_USER, &format!(r"Software\Classes\CLSID\{c}\InprocServer32"))?;
    s.set_string("", &dll.display().to_string())?;
    s.set_string("ThreadingModel", "Apartment")?;
    // Listed as approved (only enforced under some policies, harmless otherwise).
    let a = RegKey::create(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Shell Extensions\Approved")?;
    a.set_string(&c, name)?;
    Ok(())
}

pub fn unregister_inproc_server(clsid: &GUID) -> windows_core::Result<()> {
    let c = clsid_str(clsid);
    delete_tree(HKEY_CURRENT_USER, &format!(r"Software\Classes\CLSID\{c}"))?;
    if let Ok(Some(a)) = RegKey::open_with(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Shell Extensions\Approved",
        windows::Win32::System::Registry::KEY_SET_VALUE,
        lbf_win::registry::View::Default,
    ) {
        let _ = a.delete_value(&c);
    }
    Ok(())
}

/// Adds a property-sheet handler for `progid` (`*` = all files, `Directory`, `.iso`, ...).
pub fn register_property_sheet(progid: &str, handler_name: &str, clsid: &GUID) -> windows_core::Result<()> {
    let k = RegKey::create(HKEY_CURRENT_USER, &format!(r"Software\Classes\{progid}\shellex\PropertySheetHandlers\{handler_name}"))?;
    k.set_string("", &clsid_str(clsid))
}

pub fn unregister_property_sheet(progid: &str, handler_name: &str) -> windows_core::Result<()> {
    delete_tree(HKEY_CURRENT_USER, &format!(r"Software\Classes\{progid}\shellex\PropertySheetHandlers\{handler_name}"))
}

/// A static context-menu verb.
pub struct Verb<'a> {
    /// Key under `shell` (e.g. `LBF.Hash`).
    pub key: &'a str,
    /// Menu text.
    pub label: &'a str,
    /// Full command line, e.g. `"C:\...\lbfhash.exe" "%1"`.
    pub command: &'a str,
    /// Icon resource (`C:\...\lbfhash.exe,0`).
    pub icon: Option<&'a str>,
    /// `Player` passes all selected items to one invocation where supported.
    pub multi_select_player: bool,
    /// Only show with Shift+right-click.
    pub extended: bool,
}

/// Registers a verb under `HKCU\Software\Classes\<progid>\shell\<key>`.
pub fn register_verb(progid: &str, v: &Verb) -> windows_core::Result<()> {
    let base = format!(r"Software\Classes\{progid}\shell\{}", v.key);
    let k = RegKey::create(HKEY_CURRENT_USER, &base)?;
    k.set_string("", v.label)?;
    k.set_string("MUIVerb", v.label)?;
    if let Some(i) = v.icon {
        k.set_string("Icon", i)?;
    }
    if v.multi_select_player {
        k.set_string("MultiSelectModel", "Player")?;
    }
    if v.extended {
        k.set_string("Extended", "")?;
    }
    RegKey::create(HKEY_CURRENT_USER, &format!(r"{base}\command"))?.set_string("", v.command)
}

pub fn unregister_verb(progid: &str, key: &str) -> windows_core::Result<()> {
    delete_tree(HKEY_CURRENT_USER, &format!(r"Software\Classes\{progid}\shell\{key}"))
}

/// Tells Explorer that associations changed (refreshes menus and icons).
pub fn notify_assoc_changed() {
    // SAFETY: documented broadcast with null items.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}
