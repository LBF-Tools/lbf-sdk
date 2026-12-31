// SPDX-License-Identifier: MIT
//! Top-level windows driven by a [`Handler`] trait object.
//!
//! Re-entrancy: while a handler method runs, messages sent synchronously to
//! the same window (e.g. `WM_SIZE` from `SetWindowPos`, `EN_CHANGE` from
//! `SetWindowText`) are not delivered to the handler again; they fall back to
//! default processing. Handlers call `layout` explicitly when needed.
//! Posted messages (results of worker threads), arguments of a second instance and `WM_CLOSE` that arrive while a
//! handler shows a dialog or menu are kept and delivered as soon as it returns.

use crate::font::{self, FontKind};
use crate::layout::{Rect, scale};
use crate::post::UiHandle;
use crate::theme::{self, CtlKind};
use lbf_win::wide;
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{FillRect, HDC, InvalidateRect, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::NMHDR;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

/// Static description of a top-level window.
#[derive(Debug, Clone)]
pub struct WindowSpec {
    /// Window class name; also used to find the primary instance.
    pub class: String,
    pub title: String,
    /// Initial client size in logical (96-DPI) pixels.
    pub width: i32,
    pub height: i32,
    /// Minimum window size in logical pixels.
    pub min_width: i32,
    pub min_height: i32,
    pub accept_files: bool,
    /// Quit the message loop when this window is destroyed.
    pub main: bool,
    /// Borderless, resizable, topmost tool window (no taskbar button) — for tray popups.
    pub popup: bool,
}

impl Default for WindowSpec {
    fn default() -> Self {
        WindowSpec {
            class: "LBF.Window".into(),
            title: String::new(),
            width: 720,
            height: 480,
            min_width: 360,
            min_height: 240,
            accept_files: false,
            main: true,
            popup: false,
        }
    }
}

/// A lightweight copyable reference to a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Win {
    pub hwnd: HWND,
}

impl Win {
    pub fn dpi(&self) -> u32 {
        // SAFETY: no preconditions.
        let d = unsafe { GetDpiForWindow(self.hwnd) };
        if d == 0 { 96 } else { d }
    }
    /// Scales a logical length to this window's DPI.
    pub fn s(&self, v: i32) -> i32 {
        scale(v, self.dpi())
    }
    /// Undoes the mirroring of right-to-left languages: for windows that show pictures or the screen itself. Call it before
    /// the window is shown.
    pub fn keep_ltr(&self) {
        // SAFETY: style change on our own window.
        unsafe {
            let ex = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32 & !WS_EX_LAYOUTRTL.0;
            SetWindowLongW(self.hwnd, GWL_EXSTYLE, ex as i32);
        }
    }
    pub fn client_rect(&self) -> Rect {
        let mut r = RECT::default();
        // SAFETY: valid out-pointer.
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut r);
        }
        Rect::new(0, 0, r.right - r.left, r.bottom - r.top)
    }
    pub fn set_title(&self, t: &str) {
        let w = wide(t);
        // SAFETY: string lives across the call.
        unsafe {
            let _ = SetWindowTextW(self.hwnd, PCWSTR(w.as_ptr()));
        }
    }
    pub fn close(&self) {
        // SAFETY: posting a message has no preconditions.
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    pub fn handle(&self) -> UiHandle {
        UiHandle::new(self.hwnd)
    }
    pub fn set_timer(&self, id: usize, ms: u32) {
        // SAFETY: timer on our own window.
        unsafe {
            SetTimer(Some(self.hwnd), id, ms, None);
        }
    }
    pub fn kill_timer(&self, id: usize) {
        // SAFETY: timer on our own window.
        unsafe {
            let _ = KillTimer(Some(self.hwnd), id);
        }
    }
    pub fn invalidate(&self) {
        // SAFETY: full repaint request.
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, true);
        }
    }
    /// Brings the window to the foreground (restoring it if minimised).
    pub fn activate(&self) {
        if no_activate() {
            return;
        }
        // SAFETY: plain window-state calls.
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
    }
    /// Re-applies the UI font to all child controls (after DPI changes).
    pub fn refont_children(&self) {
        let dpi = self.dpi();
        for c in children(self.hwnd) {
            let kind = crate::controls::stored_font(c).unwrap_or(FontKind::Normal);
            // SAFETY: WM_SETFONT with a cached font handle.
            unsafe {
                SendMessageW(c, WM_SETFONT, Some(WPARAM(font::get(dpi, kind).0 as usize)), Some(LPARAM(1)));
            }
        }
    }
    /// Re-applies the theme to this window and all children.
    pub fn retheme(&self) {
        theme::apply_window(self.hwnd);
        for c in children(self.hwnd) {
            let kind = crate::controls::kind_of(c);
            theme::apply_control(c, kind);
            if kind == CtlKind::ListView {
                crate::listview::ListView(c).apply_theme();
            }
        }
        // SAFETY: repaint the whole tree including the frame.
        unsafe {
            let _ = RedrawWindow(Some(self.hwnd), None, None, RDW_ERASE | RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN);
        }
    }
}

fn children(hwnd: HWND) -> Vec<HWND> {
    let mut v: Vec<HWND> = Vec::new();
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> windows::core::BOOL {
        // SAFETY: l points to the Vec owned by `children` for the duration of enumeration.
        unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
        true.into()
    }
    // SAFETY: callback only touches the vector passed by pointer.
    unsafe {
        let _ = EnumChildWindows(Some(hwnd), Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

/// Behaviour of a top-level window. All methods have defaults.
#[allow(unused_variables)]
pub trait Handler: 'static {
    fn on_create(&mut self, w: Win) {}
    /// Position controls inside `client` (physical pixels).
    fn layout(&mut self, w: Win, client: Rect) {}
    fn on_command(&mut self, w: Win, id: u16, code: u16) {}
    fn on_notify(&mut self, w: Win, nm: &NMHDR, lparam: LPARAM) -> Option<LRESULT> {
        None
    }
    fn on_drop_files(&mut self, w: Win, files: Vec<PathBuf>) {}
    /// Arguments forwarded from a second instance.
    fn on_forwarded_args(&mut self, w: Win, args: Vec<String>) {}
    /// `msg >= WM_APP` (see [`crate::WM_TOOL`]).
    fn on_app(&mut self, w: Win, msg: u32, wparam: WPARAM, lparam: LPARAM) {}
    fn on_timer(&mut self, w: Win, id: usize) {}
    /// A slider ([`crate::Ctl::slider`]) moved; `pos` is its new position.
    fn on_slider(&mut self, w: Win, id: u16, pos: u32) {}
    /// A hotkey registered with [`crate::hotkey::register`] was pressed.
    fn on_hotkey(&mut self, w: Win, id: i32) {}
    fn on_theme_changed(&mut self, w: Win) {}
    fn on_activate(&mut self, w: Win, active: bool) {}
    /// Return false to keep the window open.
    fn on_close(&mut self, w: Win) -> bool {
        true
    }
    fn on_destroy(&mut self, w: Win) {}
    /// Raw escape hatch, called before default handling.
    fn on_message(&mut self, w: Win, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        None
    }
}

struct State {
    handler: RefCell<Box<dyn Handler>>,
    spec: WindowSpec,
    late: RefCell<Vec<Late>>,
}

/// Something that arrived while the handler was busy.
enum Late {
    Message(u32, WPARAM, LPARAM),
    Args(Vec<String>),
}

thread_local! {
    static REGISTERED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

fn register_class(class: &str) -> windows::core::Result<()> {
    if REGISTERED.with(|r| r.borrow().contains(class)) {
        return Ok(());
    }
    let name = wide(class);
    // SAFETY: class registration with a static wndproc and a leaked class-name buffer.
    unsafe {
        let hinst = GetModuleHandleW(None)?;
        let icon = LoadIconW(Some(hinst.into()), PCWSTR(std::ptr::dangling::<u16>())).or_else(|_| LoadIconW(None, IDI_APPLICATION)).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hIcon: icon,
            hIconSm: icon,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(name.as_ptr()),
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        std::mem::forget(name);
    }
    REGISTERED.with(|r| r.borrow_mut().insert(class.to_string()));
    Ok(())
}

/// Creates and shows a top-level window.
pub fn create(spec: WindowSpec, handler: Box<dyn Handler>) -> windows::core::Result<Win> {
    register_class(&spec.class)?;
    let class = wide(&spec.class);
    let title = wide(&spec.title);
    // SAFETY: GetDpiForSystem has no preconditions.
    let dpi = unsafe { GetDpiForSystem() };
    let mut r = RECT { left: 0, top: 0, right: scale(spec.width, dpi), bottom: scale(spec.height, dpi) };
    let (style, mut ex) = if spec.popup {
        (WS_POPUP | WS_THICKFRAME | WS_CLIPCHILDREN, WS_EX_CONTROLPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST)
    } else {
        (WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, WS_EX_CONTROLPARENT)
    };
    if spec.accept_files {
        ex |= WS_EX_ACCEPTFILES;
    }
    // SAFETY: valid RECT; AdjustWindowRectExForDpi accounts for the frame at this DPI.
    unsafe {
        let _ = windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi(&mut r, style, false, ex, dpi);
    }
    let accept = spec.accept_files;
    let state = Box::new(State { handler: RefCell::new(handler), spec, late: RefCell::default() });
    let raw = Box::into_raw(state);
    // SAFETY: `raw` is reclaimed in WM_NCDESTROY (or below on failure).
    let hwnd = unsafe {
        let hinst = GetModuleHandleW(None)?;
        match CreateWindowExW(
            ex,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            r.right - r.left,
            r.bottom - r.top,
            None,
            None,
            Some(hinst.into()),
            Some(raw as *const _),
        ) {
            Ok(h) => h,
            Err(e) => {
                if GetWindowLongPtrW(HWND::default(), GWLP_USERDATA) == 0 {
                    // Creation failed before WM_NCCREATE stored the pointer.
                }
                return Err(e);
            }
        }
    };
    if accept {
        // SAFETY: valid window.
        unsafe { DragAcceptFiles(hwnd, true) };
    }
    Ok(Win { hwnd })
}

/// Shows a created window.
/// `LBF_NO_ACTIVATE` (set by lbf-bench and tests): windows appear without taking focus, so
/// automated runs never steal keystrokes from whoever is using the machine.
pub fn no_activate() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var_os("LBF_NO_ACTIVATE").is_some())
}

pub fn show(w: Win) {
    // SAFETY: valid window.
    unsafe {
        let _ = ShowWindow(w.hwnd, if no_activate() { SW_SHOWNOACTIVATE } else { SW_SHOWNORMAL });
        let _ = windows::Win32::Graphics::Gdi::UpdateWindow(w.hwnd);
    }
}

fn state<'a>(hwnd: HWND) -> Option<&'a State> {
    // SAFETY: GWLP_USERDATA holds our Box<State> pointer between WM_NCCREATE and WM_NCDESTROY.
    unsafe {
        let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State;
        p.as_ref()
    }
}

fn call<R>(st: &State, f: impl FnOnce(&mut dyn Handler) -> R) -> Option<R> {
    st.handler.try_borrow_mut().ok().map(|mut h| f(h.as_mut()))
}

fn do_layout(st: &State, w: Win) {
    let r = w.client_rect();
    call(st, |h| h.layout(w, r));
}

/// Delivers what arrived while the handler was busy.
fn deliver_late(hwnd: HWND) {
    // The window may be gone by now.
    let Some(st) = state(hwnd) else { return };
    if st.late.borrow().is_empty() || st.handler.try_borrow_mut().is_err() {
        return;
    }
    for l in st.late.take() {
        match l {
            // SAFETY: the message goes back to the queue it came from, with the same payload.
            Late::Message(m, wp, lp) => unsafe {
                let _ = PostMessageW(Some(hwnd), m, wp, lp);
            },
            Late::Args(a) => {
                call(st, |h| h.on_forwarded_args(Win { hwnd }, a));
            }
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: called by the system with a valid message.
    let r = unsafe { handle(hwnd, msg, wparam, lparam) };
    deliver_late(hwnd);
    r
}

unsafe fn handle(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: all raw pointer accesses below follow the documented message contracts.
    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let Some(st) = state(hwnd) else {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        };
        let w = Win { hwnd };
        if msg == WM_NCDESTROY {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let main = st.spec.main;
            // A handler that destroys its own window is still running: its memory has to stay (this small leak is the
            // price; `on_destroy` was not called either, so better use `Win::close`).
            if st.handler.try_borrow_mut().is_ok() {
                drop(Box::from_raw(st as *const State as *mut State));
            }
            if main {
                PostQuitMessage(0);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        match call(st, |h| h.on_message(w, msg, wparam, lparam)) {
            Some(Some(r)) => return r,
            // News that arrive while a menu or dialog is open: monitors, sleep, sign-in, clipboard. (0x8013 carries a pointer.)
            None if matches!(msg, WM_DISPLAYCHANGE | WM_WTSSESSION_CHANGE | WM_CLIPBOARDUPDATE) || (msg == WM_POWERBROADCAST && wparam.0 != 0x8013) => {
                st.late.borrow_mut().push(Late::Message(msg, wparam, lparam));
            }
            _ => {}
        }
        // Shared settings changed (e.g. by LBF Hub): follow the new theme live.
        if msg == lbf_core::broadcast::settings_changed_message() {
            let common: lbf_core::CommonSettings = lbf_core::settings::load(&lbf_core::settings::common_file());
            let was_dark = theme::is_dark();
            theme::init(common.theme);
            if theme::is_dark() != was_dark {
                w.retheme();
                call(st, |h| h.on_theme_changed(w));
            }
            return LRESULT(0);
        }
        match msg {
            WM_CREATE => {
                theme::apply_window(hwnd);
                call(st, |h| h.on_create(w));
                do_layout(st, w);
                LRESULT(0)
            }
            WM_SIZE => {
                do_layout(st, w);
                LRESULT(0)
            }
            WM_GETMINMAXINFO => {
                let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
                mmi.ptMinTrackSize.x = w.s(st.spec.min_width);
                mmi.ptMinTrackSize.y = w.s(st.spec.min_height);
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let r = &*(lparam.0 as *const RECT);
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                w.refont_children();
                do_layout(st, w);
                LRESULT(0)
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                let code = ((wparam.0 >> 16) & 0xFFFF) as u16;
                call(st, |h| h.on_command(w, id, code));
                LRESULT(0)
            }
            WM_NOTIFY => {
                let nm = &*(lparam.0 as *const NMHDR);
                match call(st, |h| h.on_notify(w, nm, lparam)) {
                    Some(Some(r)) => r,
                    _ => DefWindowProcW(hwnd, msg, wparam, lparam),
                }
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN | WM_CTLCOLORLISTBOX => {
                theme::on_ctlcolor(msg, HDC(wparam.0 as *mut _), HWND(lparam.0 as *mut _)).unwrap_or_else(|| DefWindowProcW(hwnd, msg, wparam, lparam))
            }
            WM_ERASEBKGND => {
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                FillRect(HDC(wparam.0 as *mut _), &rc, theme::bg_brush());
                LRESULT(1)
            }
            WM_DROPFILES => {
                let hdrop = HDROP(wparam.0 as *mut _);
                let n = DragQueryFileW(hdrop, u32::MAX, None);
                let mut files = Vec::with_capacity(n as usize);
                for i in 0..n {
                    let len = DragQueryFileW(hdrop, i, None);
                    let mut buf = vec![0u16; len as usize + 1];
                    DragQueryFileW(hdrop, i, Some(&mut buf));
                    files.push(PathBuf::from(lbf_win::from_wide(&buf)));
                }
                DragFinish(hdrop);
                call(st, |h| h.on_drop_files(w, files));
                LRESULT(0)
            }
            WM_COPYDATA => match lbf_core::single_instance::decode_copydata(lparam) {
                Some(args) => {
                    if let Ok(mut h) = st.handler.try_borrow_mut() {
                        h.on_forwarded_args(w, args);
                    } else {
                        st.late.borrow_mut().push(Late::Args(args));
                    }
                    LRESULT(1)
                }
                None => LRESULT(0),
            },
            WM_SETTINGCHANGE => {
                if theme::is_color_set_change(lparam) && theme::refresh() {
                    w.retheme();
                    call(st, |h| h.on_theme_changed(w));
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_ACTIVATE => {
                let active = (wparam.0 & 0xFFFF) != 0;
                call(st, |h| h.on_activate(w, active));
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_HSCROLL | WM_VSCROLL if lparam.0 != 0 => {
                let ctl = crate::controls::Ctl(HWND(lparam.0 as *mut _));
                let (id, pos) = (ctl.id(), ctl.slider_pos());
                call(st, |h| h.on_slider(w, id, pos));
                LRESULT(0)
            }
            WM_HOTKEY => {
                call(st, |h| h.on_hotkey(w, wparam.0 as i32));
                LRESULT(0)
            }
            WM_TIMER => {
                call(st, |h| h.on_timer(w, wparam.0));
                LRESULT(0)
            }
            WM_CLOSE => {
                match call(st, |h| h.on_close(w)) {
                    Some(true) => {
                        let _ = DestroyWindow(hwnd);
                    }
                    Some(false) => {}
                    None => st.late.borrow_mut().push(Late::Message(msg, wparam, lparam)),
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                call(st, |h| h.on_destroy(w));
                LRESULT(0)
            }
            m if m >= WM_APP && crate::tray::is_echo(m, lparam.0) => LRESULT(0),
            m if m >= WM_APP => {
                if call(st, |h| h.on_app(w, m, wparam, lparam)).is_none() {
                    st.late.borrow_mut().push(Late::Message(msg, wparam, lparam));
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Window placement for persisting size/position between runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Placement {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub maximized: bool,
}

impl Win {
    pub fn placement(&self) -> Placement {
        let mut p = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        // SAFETY: valid out-struct.
        unsafe {
            let _ = GetWindowPlacement(self.hwnd, &mut p);
        }
        let r = p.rcNormalPosition;
        Placement { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top, maximized: p.showCmd == SW_SHOWMAXIMIZED.0 as u32 }
    }
    /// Restores a saved placement (ignored if it would be off-screen-sized).
    pub fn restore_placement(&self, pl: Placement) {
        if pl.w < 100 || pl.h < 100 {
            return;
        }
        let p = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            showCmd: if pl.maximized { SW_SHOWMAXIMIZED.0 as u32 } else { SW_SHOWNORMAL.0 as u32 },
            rcNormalPosition: RECT { left: pl.x, top: pl.y, right: pl.x + pl.w, bottom: pl.y + pl.h },
            ..Default::default()
        };
        // SAFETY: valid struct; Windows clamps to the work area.
        unsafe {
            let _ = SetWindowPlacement(self.hwnd, &p);
        }
    }
}

impl Win {
    pub fn is_visible(&self) -> bool {
        // SAFETY: plain query.
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
    }
    /// Shows (and activates) or hides the window.
    pub fn set_visible(&self, on: bool) {
        // SAFETY: plain state change.
        unsafe {
            let _ = ShowWindow(self.hwnd, if on { SW_SHOW } else { SW_HIDE });
        }
    }
    /// Moves/resizes the window (physical pixels, screen coordinates).
    pub fn set_bounds(&self, r: Rect) {
        // SAFETY: plain move.
        unsafe {
            let _ = SetWindowPos(self.hwnd, None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    /// Requests rounded corners on Windows 11 (ignored elsewhere).
    pub fn round_corners(&self) {
        let pref: i32 = 2; // DWMWCP_ROUND
        // SAFETY: 4-byte attribute value.
        unsafe {
            let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                self.hwnd,
                windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(33),
                &pref as *const i32 as *const _,
                4,
            );
        }
    }
}

/// Work area (screen minus taskbar) of the monitor containing the point.
pub fn work_area_at(x: i32, y: i32) -> Rect {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
    // SAFETY: valid out-struct.
    unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut mi);
        let r = mi.rcWork;
        Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
    }
}

/// Current mouse position (screen coordinates).
pub fn cursor_pos() -> (i32, i32) {
    let mut p = windows::Win32::Foundation::POINT::default();
    // SAFETY: valid out-pointer.
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// Loads the executable's icon (resource id 1) at the small or large system size.
pub fn app_icon(small: bool, dpi: u32) -> HICON {
    use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
    // SAFETY: resource lookup in our own module; falls back to the stock icon.
    unsafe {
        let (mx, my) = if small { (SM_CXSMICON, SM_CYSMICON) } else { (SM_CXICON, SM_CYICON) };
        let (cx, cy) = (GetSystemMetricsForDpi(mx, dpi), GetSystemMetricsForDpi(my, dpi));
        let hinst = GetModuleHandleW(None).ok().map(|h| h.into());
        LoadImageW(hinst, PCWSTR(std::ptr::dangling::<u16>()), IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .unwrap_or_else(|_| LoadIconW(None, IDI_APPLICATION).unwrap_or_default())
    }
}

/// Full bounds of the monitor containing the point (for full-screen windows).
pub fn monitor_rect_at(x: i32, y: i32) -> Rect {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
    // SAFETY: valid out-struct.
    unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut mi);
        let r = mi.rcMonitor;
        Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;

    const RESULT: u32 = crate::WM_TOOL + 1;

    fn pump() {
        let mut m = MSG::default();
        // SAFETY: a plain message loop on this thread.
        unsafe {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
        }
    }

    struct Busy(Rc<RefCell<Vec<String>>>);
    impl Handler for Busy {
        /// Like a dialog: runs its own message loop, in which a worker finishes, a second instance reports and the
        /// window is closed.
        fn on_command(&mut self, w: Win, _id: u16, _code: u16) {
            w.handle().post(RESULT, "scan".to_string());
            let args = lbf_core::single_instance::encode_args(&["a".into(), "file".into()]);
            let cds = COPYDATASTRUCT { dwData: lbf_core::single_instance::COPYDATA_ARGS, cbData: args.len() as u32 * 2, lpData: args.as_ptr() as *mut _ };
            // SAFETY: the data outlives the call.
            unsafe { SendMessageW(w.hwnd, WM_COPYDATA, None, Some(LPARAM(&cds as *const _ as isize))) };
            w.close();
            pump();
            self.0.borrow_mut().push("dialog closed".into());
        }
        fn on_app(&mut self, _w: Win, _msg: u32, _wparam: WPARAM, lparam: LPARAM) {
            // SAFETY: posted above with a String.
            self.0.borrow_mut().push(unsafe { crate::post::take::<String>(lparam) });
        }
        fn on_forwarded_args(&mut self, _w: Win, args: Vec<String>) {
            self.0.borrow_mut().push(args.join(" "));
        }
        fn on_close(&mut self, _w: Win) -> bool {
            self.0.borrow_mut().push("close".into());
            true
        }
    }

    #[test]
    fn nothing_is_lost_while_a_dialog_is_open() {
        let log = Rc::new(RefCell::new(vec![]));
        let spec = WindowSpec { class: "LBF.Test.Busy".into(), ..Default::default() };
        let w = create(spec, Box::new(Busy(Rc::clone(&log)))).unwrap();
        // SAFETY: our own window.
        unsafe { SendMessageW(w.hwnd, WM_COMMAND, Some(WPARAM(7)), None) };
        pump();
        assert_eq!(*log.borrow(), ["dialog closed", "a file", "scan", "close"]);
    }
}
