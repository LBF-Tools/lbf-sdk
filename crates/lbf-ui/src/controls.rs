// SPDX-License-Identifier: MIT
//! Child controls as plain HWND wrappers.

use crate::font::{self, FontKind};
use crate::layout::Rect;
use crate::theme::{self, CtlKind, TextColor};
use crate::window::Win;
use lbf_win::{from_wide, wide};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{GetDC, GetTextExtentPoint32W, HFONT, HGDIOBJ, InvalidateRect, ReleaseDC, SelectObject};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

const BS_CHECKBOX_TYPES: [u32; 6] = [2, 3, 4, 5, 6, 9]; // CHECKBOX, AUTOCHECKBOX, RADIO, 3STATE, AUTO3STATE, AUTORADIO
const EM_SETCUEBANNER: u32 = 0x1501;
const PBM_SETRANGE32: u32 = 0x0406;
const PBM_SETPOS: u32 = 0x0402;
const PBM_SETMARQUEE: u32 = 0x040A;
const PBS_MARQUEE: u32 = 0x08;
const PROP_FONT: &str = "LBF.font";
const PROP_COLOR: &str = "LBF.color";

/// Options for edit controls.
#[derive(Debug, Clone, Copy, Default)]
pub struct EditOpts {
    pub multiline: bool,
    pub readonly: bool,
    pub mono: bool,
}

/// A child control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ctl(pub HWND);

fn set_prop(h: HWND, name: &str, v: usize) {
    let n = wide(name);
    // SAFETY: property on our own control; values are small integers, not pointers.
    unsafe {
        let _ = SetPropW(h, PCWSTR(n.as_ptr()), Some(HANDLE(v as *mut _)));
    }
}
fn get_prop(h: HWND, name: &str) -> usize {
    let n = wide(name);
    // SAFETY: read-only property lookup.
    unsafe { GetPropW(h, PCWSTR(n.as_ptr())).0 as usize }
}

/// Font kind stored on a control (if not the default).
pub fn stored_font(h: HWND) -> Option<FontKind> {
    match get_prop(h, PROP_FONT) {
        2 => Some(FontKind::Bold),
        3 => Some(FontKind::Heading),
        4 => Some(FontKind::Mono),
        _ => None,
    }
}

/// Custom text color stored on a control.
pub fn stored_color(h: HWND) -> Option<TextColor> {
    match get_prop(h, PROP_COLOR) {
        0 => None,
        v => Some(TextColor::from_u8((v - 1) as u8)),
    }
}

/// Classifies a control by window class and style.
pub fn kind_of(h: HWND) -> CtlKind {
    let mut buf = [0u16; 64];
    // SAFETY: valid buffer.
    let n = unsafe { GetClassNameW(h, &mut buf) } as usize;
    let class = String::from_utf16_lossy(&buf[..n]).to_ascii_lowercase();
    // SAFETY: style read.
    let style = unsafe { GetWindowLongW(h, GWL_STYLE) } as u32;
    match class.as_str() {
        "button" if BS_CHECKBOX_TYPES.contains(&(style & 0xF)) => CtlKind::Check,
        "button" => CtlKind::Button,
        "edit" => CtlKind::Edit,
        "static" => CtlKind::Static,
        "syslistview32" => CtlKind::ListView,
        "msctls_progress32" => CtlKind::Progress,
        "combobox" => CtlKind::Combo,
        _ => CtlKind::Other,
    }
}

pub(crate) fn create(parent: Win, class: &str, text: &str, style: u32, ex: u32, id: u16) -> Ctl {
    let c = wide(class);
    let t = wide(text);
    // SAFETY: standard child-window creation; strings outlive the call.
    let hwnd = unsafe {
        let hinst = GetModuleHandleW(None).ok().map(|h| h.into());
        CreateWindowExW(
            WINDOW_EX_STYLE(ex),
            PCWSTR(c.as_ptr()),
            PCWSTR(t.as_ptr()),
            WINDOW_STYLE(style) | WS_CHILD | WS_VISIBLE,
            0,
            0,
            10,
            10,
            Some(parent.hwnd),
            Some(HMENU(id as usize as *mut _)),
            hinst,
            None,
        )
        .unwrap_or_default()
    };
    let ctl = Ctl(hwnd);
    ctl.apply_font(parent.dpi(), FontKind::Normal);
    theme::apply_control(hwnd, kind_of(hwnd));
    ctl
}

impl Ctl {
    /// A push button.
    /// Any Win32 control class (e.g. "SCROLLBAR") with explicit styles.
    pub fn raw(parent: Win, class: &str, text: &str, style: u32, ex: u32, id: u16) -> Ctl {
        create(parent, class, text, style, ex, id)
    }

    pub fn button(parent: Win, id: u16, text: &str) -> Ctl {
        create(parent, "BUTTON", text, WS_TABSTOP.0 /*BS_PUSHBUTTON*/, 0, id)
    }
    /// The default push button (Enter).
    pub fn default_button(parent: Win, id: u16, text: &str) -> Ctl {
        create(parent, "BUTTON", text, WS_TABSTOP.0 | 1 /*BS_DEFPUSHBUTTON*/, 0, id)
    }
    /// An auto check box.
    pub fn checkbox(parent: Win, id: u16, text: &str, checked: bool) -> Ctl {
        let c = create(parent, "BUTTON", text, WS_TABSTOP.0 | 3 /*BS_AUTOCHECKBOX*/, 0, id);
        c.set_checked(checked);
        c
    }
    /// An auto radio button; `first` starts a new group.
    pub fn radio(parent: Win, id: u16, text: &str, first: bool, checked: bool) -> Ctl {
        let group = if first { WS_GROUP.0 | WS_TABSTOP.0 } else { 0 };
        let c = create(parent, "BUTTON", text, group | 9 /*BS_AUTORADIOBUTTON*/, 0, id);
        c.set_checked(checked);
        c
    }
    /// A static text label (no mnemonic prefix processing, ellipsis at the end).
    pub fn label(parent: Win, id: u16, text: &str) -> Ctl {
        create(parent, "STATIC", text, 0x80 /*SS_NOPREFIX*/ | 0x4000 /*SS_ENDELLIPSIS*/ | 0x200 /*SS_CENTERIMAGE*/, 0, id)
    }
    /// A single- or multi-line edit control.
    pub fn edit(parent: Win, id: u16, text: &str, o: EditOpts) -> Ctl {
        let mut style = WS_TABSTOP.0 | WS_BORDER.0;
        if o.multiline {
            style |= 0x4 /*ES_MULTILINE*/ | 0x40 /*ES_AUTOVSCROLL*/ | WS_VSCROLL.0 | 0x1000 /*ES_WANTRETURN*/;
        } else {
            style |= 0x80 /*ES_AUTOHSCROLL*/;
        }
        if o.readonly {
            style |= 0x800 /*ES_READONLY*/;
        }
        let c = create(parent, "EDIT", text, style, 0, id);
        if o.mono {
            c.set_font_kind(parent.dpi(), FontKind::Mono);
        }
        c
    }
    /// A progress bar (0..=1000).
    pub fn progress(parent: Win, id: u16) -> Ctl {
        let c = create(parent, "msctls_progress32", "", 0, 0, id);
        // SAFETY: progress range message.
        unsafe { SendMessageW(c.0, PBM_SETRANGE32, Some(WPARAM(0)), Some(LPARAM(1000))) };
        c
    }

    pub fn id(&self) -> u16 {
        // SAFETY: plain query.
        unsafe { GetDlgCtrlID(self.0) as u16 }
    }
    pub fn set_text(&self, s: &str) {
        let w = wide(s);
        // SAFETY: string lives across the call.
        unsafe {
            let _ = SetWindowTextW(self.0, PCWSTR(w.as_ptr()));
        }
    }
    pub fn text(&self) -> String {
        // SAFETY: buffer sized from GetWindowTextLengthW.
        unsafe {
            let n = GetWindowTextLengthW(self.0);
            let mut buf = vec![0u16; n as usize + 1];
            GetWindowTextW(self.0, &mut buf);
            from_wide(&buf)
        }
    }
    pub fn set_checked(&self, on: bool) {
        // SAFETY: BM_SETCHECK on a button.
        unsafe { SendMessageW(self.0, BM_SETCHECK, Some(WPARAM(on as usize)), None) };
    }
    pub fn checked(&self) -> bool {
        // SAFETY: BM_GETCHECK on a button.
        unsafe { SendMessageW(self.0, BM_GETCHECK, None, None).0 == 1 }
    }
    pub fn enable(&self, on: bool) {
        // SAFETY: plain state change.
        unsafe {
            let _ = EnableWindow(self.0, on);
        }
    }
    pub fn is_enabled(&self) -> bool {
        // SAFETY: plain query.
        unsafe { IsWindowEnabled(self.0).as_bool() }
    }
    pub fn show(&self, on: bool) {
        // SAFETY: plain state change.
        unsafe {
            let _ = ShowWindow(self.0, if on { SW_SHOW } else { SW_HIDE });
        }
    }
    /// Shown (and its parents too).
    pub fn visible(&self) -> bool {
        // SAFETY: plain query.
        unsafe { IsWindowVisible(self.0).as_bool() }
    }
    pub fn focus(&self) {
        // SAFETY: plain focus change.
        unsafe {
            let _ = SetFocus(Some(self.0));
        }
    }
    /// Forces left-to-right layout and reading order (math, paths, code) inside an RTL window.
    pub fn set_ltr(&self) {
        use windows::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GWL_STYLE, GetWindowLongW, SetWindowLongW, WS_EX_LAYOUTRTL, WS_EX_LEFTSCROLLBAR, WS_EX_RIGHT, WS_EX_RTLREADING,
        };
        // SAFETY: style changes on our own control.
        unsafe {
            let ex = GetWindowLongW(self.0, GWL_EXSTYLE) as u32 & !(WS_EX_LAYOUTRTL.0 | WS_EX_RTLREADING.0 | WS_EX_RIGHT.0 | WS_EX_LEFTSCROLLBAR.0);
            SetWindowLongW(self.0, GWL_EXSTYLE, ex as i32);
            let st = GetWindowLongW(self.0, GWL_STYLE) as u32 & !0x2; // ES_RIGHT / SS_RIGHT
            SetWindowLongW(self.0, GWL_STYLE, st as i32);
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(self.0), None, true);
        }
    }

    /// Right-to-left reading order (and right alignment with `right`) for a control inside a window that is not
    /// mirrored — e.g. a canvas window that keeps left-to-right layout but shows Persian labels.
    pub fn set_rtl_reading(&self, right: bool) {
        use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongW, SetWindowLongW, WS_EX_RIGHT, WS_EX_RTLREADING};
        // SAFETY: style changes on our own control.
        unsafe {
            let mut ex = GetWindowLongW(self.0, GWL_EXSTYLE) as u32 | WS_EX_RTLREADING.0;
            if right {
                ex |= WS_EX_RIGHT.0;
            }
            SetWindowLongW(self.0, GWL_EXSTYLE, ex as i32);
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(self.0), None, true);
        }
    }

    /// Selects all text of an edit control.
    pub fn select_all(&self) {
        // SAFETY: EM_SETSEL on our own control.
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::SendMessageW(self.0, 0x00B1 /* EM_SETSEL */, Some(WPARAM(0)), Some(LPARAM(-1)));
        }
    }
    pub fn set_rect(&self, r: Rect) {
        // SAFETY: plain move.
        unsafe {
            let _ = MoveWindow(self.0, r.x, r.y, r.w, r.h, true);
        }
    }
    /// Placeholder text for edit controls.
    pub fn set_cue(&self, s: &str) {
        let w = wide(s);
        // SAFETY: EM_SETCUEBANNER copies the string.
        unsafe { SendMessageW(self.0, EM_SETCUEBANNER, Some(WPARAM(1)), Some(LPARAM(w.as_ptr() as isize))) };
    }
    /// Progress position, 0..=1000.
    pub fn set_progress(&self, pos: u32) {
        // SAFETY: progress message.
        unsafe { SendMessageW(self.0, PBM_SETPOS, Some(WPARAM(pos.min(1000) as usize)), None) };
    }
    /// Switches a progress bar to/from marquee mode.
    pub fn set_marquee(&self, on: bool) {
        // SAFETY: style change and marquee message on our own control.
        unsafe {
            let style = GetWindowLongW(self.0, GWL_STYLE) as u32;
            let ns = if on { style | PBS_MARQUEE } else { style & !PBS_MARQUEE };
            SetWindowLongW(self.0, GWL_STYLE, ns as i32);
            SendMessageW(self.0, PBM_SETMARQUEE, Some(WPARAM(on as usize)), Some(LPARAM(30)));
        }
    }
    pub fn set_font_kind(&self, dpi: u32, kind: FontKind) {
        set_prop(self.0, PROP_FONT, kind as usize + 1);
        self.apply_font(dpi, kind);
    }
    fn apply_font(&self, dpi: u32, kind: FontKind) {
        // SAFETY: WM_SETFONT with a cached font.
        unsafe { SendMessageW(self.0, WM_SETFONT, Some(WPARAM(font::get(dpi, kind).0 as usize)), Some(LPARAM(1))) };
    }
    /// Semantic text color (labels, check boxes in the classic style).
    pub fn set_color(&self, c: Option<TextColor>) {
        set_prop(self.0, PROP_COLOR, c.map(|c| c as usize + 1).unwrap_or(0));
        // SAFETY: repaint request.
        unsafe {
            let _ = InvalidateRect(Some(self.0), None, true);
        }
    }
    /// Text width in pixels using the control's font.
    pub fn preferred_width(&self) -> i32 {
        let t = self.text();
        let w: Vec<u16> = t.encode_utf16().collect();
        // SAFETY: DC acquired and released; font selected and restored.
        unsafe {
            let dc = GetDC(Some(self.0));
            let f = HFONT(SendMessageW(self.0, WM_GETFONT, None, None).0 as *mut _);
            let old = SelectObject(dc, HGDIOBJ(f.0));
            let mut sz = SIZE::default();
            let _ = GetTextExtentPoint32W(dc, &w, &mut sz);
            SelectObject(dc, old);
            ReleaseDC(Some(self.0), dc);
            let extra = if kind_of(self.0) == CtlKind::Check { sz.cy + 8 } else { 0 };
            sz.cx + extra
        }
    }
}

/// Forwards navigation keys from an edit box (e.g. a search field above a list)
/// to its parent as `msg` with `WPARAM` = virtual-key code and `LPARAM` = 1 if Ctrl
/// and 2 if Shift is held. Handled keys: Up, Down, PageUp, PageDown, Enter, Escape,
/// and Delete when the edit is empty; `Ctrl+<letter>` is forwarded too.
pub fn forward_nav_keys(edit: Ctl, msg: u32) {
    // SAFETY: subclass with a static proc; `msg` travels in the ref-data slot.
    unsafe {
        let _ = windows::Win32::UI::Shell::SetWindowSubclass(edit.0, Some(nav_subclass), 0x4C43, msg as usize);
    }
}

unsafe extern "system" fn nav_subclass(hwnd: HWND, umsg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, data: usize) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_SHIFT};
    // SAFETY: standard subclass contract; parent lookup and messaging only.
    unsafe {
        let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
        let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
        let mods = (ctrl as isize) | ((shift as isize) << 1);
        match umsg {
            WM_KEYDOWN => {
                let vk = wparam.0 as u32;
                let empty = GetWindowTextLengthW(hwnd) == 0;
                let forward = matches!(vk, 0x26 | 0x28 | 0x21 | 0x22 | 0x0D | 0x1B | 0x5D)
                    // Insert alone; Ctrl+Insert and Shift+Insert are the edit box's copy and paste.
                    || (vk == 0x2D && !ctrl && !shift)
                    || (vk == 0x79 && shift)
                    || (vk == 0x2E && empty)
                    || (ctrl && (0x41..=0x5A).contains(&vk) && !matches!(vk, 0x41 | 0x43 | 0x56 | 0x58 | 0x5A));
                if forward {
                    if let Ok(parent) = GetParent(hwnd) {
                        SendMessageW(parent, data as u32, Some(WPARAM(vk as usize)), Some(LPARAM(mods)));
                    }
                    return windows::Win32::Foundation::LRESULT(0);
                }
            }
            // Ask IsDialogMessage to hand us Enter/Escape instead of turning them into IDOK/IDCANCEL.
            WM_GETDLGCODE => {
                let r = windows::Win32::UI::Shell::DefSubclassProc(hwnd, umsg, wparam, lparam);
                if lparam.0 != 0 {
                    let m = &*(lparam.0 as *const MSG);
                    if m.message == WM_KEYDOWN && matches!(m.wParam.0, 0x0D | 0x1B) {
                        return windows::Win32::Foundation::LRESULT(r.0 | 0x0004 /*DLGC_WANTALLKEYS*/);
                    }
                }
                return r;
            }
            // Swallow the WM_CHAR for Enter/Escape so the edit doesn't beep.
            WM_CHAR if matches!(wparam.0, 0x0D | 0x1B) => return windows::Win32::Foundation::LRESULT(0),
            _ => {}
        }
        windows::Win32::UI::Shell::DefSubclassProc(hwnd, umsg, wparam, lparam)
    }
}

const TBM_GETPOS: u32 = 0x0400;
const TBM_SETPOS: u32 = 0x0405;
const TBM_SETRANGE: u32 = 0x0406;
const TBM_SETPAGESIZE: u32 = 0x0415;

impl Ctl {
    /// A horizontal slider (trackbar) with range `min..=max`.
    /// Moves arrive as [`crate::Handler::on_slider`].
    pub fn slider(parent: Win, id: u16, min: u16, max: u16) -> Ctl {
        // TBS_HORZ | TBS_NOTICKS | TBS_BOTH
        let c = create(parent, "msctls_trackbar32", "", WS_TABSTOP.0 | 0x0010 | 0x0008, 0, id);
        // SAFETY: trackbar messages on our own control.
        unsafe {
            SendMessageW(c.0, TBM_SETRANGE, Some(WPARAM(1)), Some(LPARAM(((max as isize) << 16) | min as isize)));
            SendMessageW(c.0, TBM_SETPAGESIZE, Some(WPARAM(0)), Some(LPARAM(10)));
        }
        c
    }
    pub fn set_slider(&self, pos: u32) {
        // SAFETY: trackbar message.
        unsafe { SendMessageW(self.0, TBM_SETPOS, Some(WPARAM(1)), Some(LPARAM(pos as isize))) };
    }
    pub fn slider_pos(&self) -> u32 {
        // SAFETY: trackbar message.
        unsafe { SendMessageW(self.0, TBM_GETPOS, None, None).0 as u32 }
    }
    /// Destroys the control (for dynamically created rows).
    pub fn destroy(&self) {
        // SAFETY: destroying our own child window.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}
