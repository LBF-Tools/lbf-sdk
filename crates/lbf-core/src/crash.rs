// SPDX-License-Identifier: MIT
//! Local-only crash handling: a panic hook that writes a report to
//! `%LOCALAPPDATA%\LBF\<tool>\crashes\` and tells the user. Nothing is uploaded.

use crate::{AppPaths, ToolInfo};
use lbf_i18n::{Arg, tr_args};
use lbf_win::wide;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MB_RIGHT, MB_RTLREADING, MB_TOPMOST, MessageBoxW};
use windows::core::PCWSTR;

/// Installs the panic hook. Call early in `main`.
pub fn install(tool: ToolInfo, paths: &AppPaths) {
    let dir = paths.crash_dir();
    std::panic::set_hook(Box::new(move |info| {
        let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let report = format!(
            "{} {}\nwindows {}\nunix-time {}\n\n{}\n\nbacktrace:\n{}\n",
            tool.name,
            tool.version,
            lbf_win::os::OsVersion::get(),
            when,
            info,
            std::backtrace::Backtrace::force_capture()
        );
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join(format!("crash-{when}.txt"));
        let _ = std::fs::write(&file, &report);
        let title = tr_args("crash-title", &[("name", Arg::from(tool.name))]);
        let text = tr_args("crash-text", &[("name", Arg::from(tool.name)), ("path", Arg::from(file.display().to_string()))]);
        let (t, c) = (wide(&text), wide(&title));
        let mut style = MB_OK | MB_ICONERROR | MB_TOPMOST;
        if lbf_i18n::is_rtl() {
            style |= MB_RTLREADING | MB_RIGHT;
        }
        // SAFETY: strings live across the call.
        unsafe { MessageBoxW(None, PCWSTR(t.as_ptr()), PCWSTR(c.as_ptr()), style) };
    }));
}
