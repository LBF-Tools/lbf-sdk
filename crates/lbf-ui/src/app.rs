// SPDX-License-Identifier: MIT
//! Process-level UI initialisation and the message loop.

use crate::theme;
use lbf_core::ThemePref;
use std::cell::RefCell;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Controls::{
    ICC_BAR_CLASSES, ICC_LISTVIEW_CLASSES, ICC_PROGRESS_CLASS, ICC_STANDARD_CLASSES, ICC_TAB_CLASSES, ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX,
    InitCommonControlsEx,
};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;
use windows::Win32::UI::WindowsAndMessaging::{
    ACCEL, ACCEL_VIRT_FLAGS, CreateAcceleratorTableW, DispatchMessageW, FALT, FCONTROL, FSHIFT, FVIRTKEY, GA_ROOT, GetAncestor, GetMessageW, HACCEL,
    IsDialogMessageW, MSG, PostQuitMessage, SetProcessDefaultLayout, TranslateAcceleratorW, TranslateMessage,
};

/// A keyboard accelerator: Ctrl/Shift + virtual key → command id.
#[derive(Debug, Clone, Copy)]
pub struct Accel {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: u16,
    pub cmd: u16,
}

thread_local! {
    static ACCELS: RefCell<Option<(HACCEL, HWND)>> = const { RefCell::new(None) };
}

/// Initialises the UI layer: DPI awareness, common controls, theme and RTL layout.
/// Call after `lbf_i18n::init` so the layout direction is known.
pub fn init(theme_pref: ThemePref) {
    // SAFETY: process-wide initialisation calls without memory-safety preconditions.
    unsafe {
        // The manifest already requests PMv2; this is a fallback for unmanifested test runs.
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES | ICC_PROGRESS_CLASS | ICC_BAR_CLASSES | ICC_STANDARD_CLASSES | ICC_TAB_CLASSES | ICC_WIN95_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);
        if lbf_i18n::is_rtl() {
            // Mirrors every window created from now on (LAYOUT_RTL = 1).
            let _ = SetProcessDefaultLayout(1);
        }
    }
    theme::init(theme_pref);
}

/// Installs accelerators for `hwnd` (the main window).
pub fn set_accelerators(hwnd: HWND, accels: &[Accel]) {
    let table: Vec<ACCEL> = accels
        .iter()
        .map(|a| {
            let mut f = FVIRTKEY;
            if a.ctrl {
                f |= FCONTROL;
            }
            if a.shift {
                f |= FSHIFT;
            }
            if a.alt {
                f |= FALT;
            }
            ACCEL { fVirt: ACCEL_VIRT_FLAGS(f.0), key: VIRTUAL_KEY(a.key).0, cmd: a.cmd }
        })
        .collect();
    // SAFETY: table is a valid slice for the duration of the call.
    if let Ok(h) = unsafe { CreateAcceleratorTableW(&table) } {
        ACCELS.with(|c| *c.borrow_mut() = Some((h, hwnd)));
    }
}

/// Runs the message loop until [`quit`] / `PostQuitMessage`.
pub fn run() -> i32 {
    let mut msg = MSG::default();
    // SAFETY: standard message loop over a valid MSG.
    unsafe {
        loop {
            let r = GetMessageW(&mut msg, None, 0, 0);
            if r.0 == 0 || r.0 == -1 {
                break;
            }
            let accel = ACCELS.with(|c| *c.borrow());
            if let Some((h, target)) = accel
                && TranslateAcceleratorW(target, h, &msg) != 0
            {
                continue;
            }
            // Tab/Shift+Tab/arrow navigation between controls for any top-level window.
            let root = GetAncestor(msg.hwnd, GA_ROOT);
            if !root.is_invalid() && IsDialogMessageW(root, &msg).as_bool() {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    msg.wParam.0 as i32
}

/// Ends the message loop.
pub fn quit(code: i32) {
    // SAFETY: no preconditions.
    unsafe { PostQuitMessage(code) };
}
