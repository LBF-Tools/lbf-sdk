// SPDX-License-Identifier: MIT
//! Message boxes and the modern file dialogs (IFileOpenDialog / IFileSaveDialog).

use lbf_win::wide;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog, IFileDialog,
    IFileOpenDialog, IFileSaveDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING, MB_OK, MB_RIGHT, MB_RTLREADING, MB_YESNO, MESSAGEBOX_STYLE, MessageBoxW,
};
use windows::core::PCWSTR;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Info,
    Warning,
    Error,
    Question,
}

fn mb(owner: Option<HWND>, text: &str, title: &str, style: MESSAGEBOX_STYLE) -> i32 {
    let (t, c) = (wide(text), wide(title));
    let mut s = style;
    if lbf_i18n::is_rtl() {
        s |= MB_RTLREADING | MB_RIGHT;
    }
    // SAFETY: strings live across the call.
    unsafe { MessageBoxW(owner, PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), s).0 }
}

fn icon_style(i: Icon) -> MESSAGEBOX_STYLE {
    match i {
        Icon::Info => MB_ICONINFORMATION,
        Icon::Warning => MB_ICONWARNING,
        Icon::Error => MB_ICONERROR,
        Icon::Question => MB_ICONQUESTION,
    }
}

/// Shows an OK message box.
pub fn message(owner: Option<HWND>, text: &str, title: &str, icon: Icon) {
    mb(owner, text, title, MB_OK | icon_style(icon));
}

/// Asks a yes/no question.
pub fn ask_yes_no(owner: Option<HWND>, text: &str, title: &str) -> bool {
    mb(owner, text, title, MB_YESNO | MB_ICONQUESTION) == IDYES.0
}

/// A file-type filter: `("Text files", "*.txt;*.log")`.
pub type Filter<'a> = (&'a str, &'a str);

fn item_path(item: &IShellItem) -> Option<PathBuf> {
    // SAFETY: GetDisplayName returns a CoTaskMem string we free.
    unsafe {
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = lbf_win::from_wide_ptr(p.0);
        CoTaskMemFree(Some(p.0 as *const _));
        Some(PathBuf::from(s))
    }
}

fn specs(filters: &[Filter]) -> (Vec<Vec<u16>>, Vec<COMDLG_FILTERSPEC>) {
    let bufs: Vec<Vec<u16>> = filters.iter().flat_map(|(n, s)| [wide(n), wide(s)]).collect();
    let specs = bufs.chunks(2).map(|p| COMDLG_FILTERSPEC { pszName: PCWSTR(p[0].as_ptr()), pszSpec: PCWSTR(p[1].as_ptr()) }).collect();
    (bufs, specs)
}

/// Opens one or more existing files. Empty on cancel.
pub fn open_files(owner: Option<HWND>, title: &str, filters: &[Filter], multi: bool) -> Vec<PathBuf> {
    let t = wide(title);
    let (_keep, sp) = specs(filters);
    // SAFETY: COM calls on a freshly created dialog; COM is initialised on UI threads.
    unsafe {
        let Ok(d) = CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) else {
            return vec![];
        };
        let mut opts = d.GetOptions().unwrap_or_default() | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST;
        if multi {
            opts |= FOS_ALLOWMULTISELECT;
        }
        let _ = d.SetOptions(opts);
        let _ = d.SetTitle(PCWSTR(t.as_ptr()));
        if !sp.is_empty() {
            let _ = d.SetFileTypes(&sp);
        }
        if d.Show(owner).is_err() {
            return vec![];
        }
        let Ok(items) = d.GetResults() else {
            return vec![];
        };
        let n = items.GetCount().unwrap_or(0);
        (0..n).filter_map(|i| items.GetItemAt(i).ok()).filter_map(|it| item_path(&it)).collect()
    }
}

/// Lets a file dialog start in `folder`.
fn start_in(d: &IFileDialog, folder: Option<&Path>) {
    let Some(p) = folder.map(|f| wide(&f.display().to_string())) else { return };
    // SAFETY: COM calls with a valid path; a folder that does not exist is ignored.
    unsafe {
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(p.as_ptr()), None) {
            let _ = d.SetFolder(&item);
        }
    }
}

/// Picks a folder.
pub fn pick_folder(owner: Option<HWND>, title: &str) -> Option<PathBuf> {
    pick_folder_in(owner, title, None)
}

/// Picks a folder, starting in `folder`.
pub fn pick_folder_in(owner: Option<HWND>, title: &str, folder: Option<&Path>) -> Option<PathBuf> {
    let t = wide(title);
    // SAFETY: as above.
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = d.SetOptions(d.GetOptions().unwrap_or_default() | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM);
        start_in(&d, folder);
        let _ = d.SetTitle(PCWSTR(t.as_ptr()));
        d.Show(owner).ok()?;
        item_path(&d.GetResult().ok()?)
    }
}

/// Asks for a file name to save to.
pub fn save_file(owner: Option<HWND>, title: &str, default_name: &str, filters: &[Filter], default_ext: &str) -> Option<PathBuf> {
    save_file_in(owner, title, None, default_name, filters, default_ext)
}

/// Asks for a file name to save to, starting in `folder`.
pub fn save_file_in(owner: Option<HWND>, title: &str, folder: Option<&Path>, default_name: &str, filters: &[Filter], default_ext: &str) -> Option<PathBuf> {
    let (t, n, e) = (wide(title), wide(default_name), wide(default_ext));
    let (_keep, sp) = specs(filters);
    // SAFETY: as above.
    unsafe {
        let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = d.SetOptions(d.GetOptions().unwrap_or_default() | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT);
        start_in(&d, folder);
        let _ = d.SetTitle(PCWSTR(t.as_ptr()));
        let _ = d.SetFileName(PCWSTR(n.as_ptr()));
        if !default_ext.is_empty() {
            let _ = d.SetDefaultExtension(PCWSTR(e.as_ptr()));
        }
        if !sp.is_empty() {
            let _ = d.SetFileTypes(&sp);
        }
        d.Show(owner).ok()?;
        item_path(&d.GetResult().ok()?)
    }
}
