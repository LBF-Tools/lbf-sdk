// SPDX-License-Identifier: MIT
//! Light/dark theming for Win32 windows and common controls.
//!
//! Documented: `DWMWA_USE_IMMERSIVE_DARK_MODE` (title bar), `SetWindowTheme`
//! with the `DarkMode_*` visual-style classes Explorer uses.
//! Undocumented (feature-detected, Windows 10 1809+): uxtheme ordinals
//! 135 `SetPreferredAppMode`, 133 `AllowDarkModeForWindow`, 136 `FlushMenuThemes`,
//! 104 `RefreshImmersiveColorPolicyState`. If they are missing, menus and
//! scrollbars simply stay light.

use lbf_core::ThemePref;
use lbf_win::os::OsVersion;
use lbf_win::{registry, wide};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use windows::Win32::Foundation::{COLORREF, FreeLibrary, HMODULE, HWND, LPARAM, LRESULT};
use windows::Win32::Graphics::Dwm::{DWMWINDOWATTRIBUTE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    COLOR_WINDOW, COLOR_WINDOWTEXT, CreateSolidBrush, DeleteObject, GetSysColor, HBRUSH, HDC, HGDIOBJ, SetBkColor, SetTextColor,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::UI::Controls::SetWindowTheme;
use windows::core::{PCSTR, PCWSTR, w};

static DARK: AtomicBool = AtomicBool::new(false);
static PREF: AtomicU8 = AtomicU8::new(0);

/// Semantic text colors for status labels and list cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum TextColor {
    Normal = 0,
    Ok = 1,
    Bad = 2,
    Muted = 3,
    Accent = 4,
}

impl TextColor {
    pub fn from_u8(v: u8) -> TextColor {
        match v {
            1 => TextColor::Ok,
            2 => TextColor::Bad,
            3 => TextColor::Muted,
            4 => TextColor::Accent,
            _ => TextColor::Normal,
        }
    }
}

/// The current palette.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: COLORREF,
    pub fg: COLORREF,
    pub ctl_bg: COLORREF,
    pub ok: COLORREF,
    pub bad: COLORREF,
    pub muted: COLORREF,
    pub accent: COLORREF,
}

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

pub fn palette() -> Palette {
    if is_dark() {
        Palette {
            bg: rgb(32, 32, 32),
            fg: rgb(255, 255, 255),
            ctl_bg: rgb(45, 45, 45),
            ok: rgb(108, 203, 95),
            bad: rgb(255, 153, 164),
            muted: rgb(170, 170, 170),
            accent: rgb(96, 205, 255),
        }
    } else {
        // SAFETY: GetSysColor has no preconditions.
        let (bg, fg) = unsafe { (COLORREF(GetSysColor(COLOR_WINDOW)), COLORREF(GetSysColor(COLOR_WINDOWTEXT))) };
        Palette { bg, fg, ctl_bg: bg, ok: rgb(16, 124, 16), bad: rgb(196, 43, 28), muted: rgb(96, 96, 96), accent: rgb(0, 95, 184) }
    }
}

pub fn color(c: TextColor) -> COLORREF {
    let p = palette();
    match c {
        TextColor::Normal => p.fg,
        TextColor::Ok => p.ok,
        TextColor::Bad => p.bad,
        TextColor::Muted => p.muted,
        TextColor::Accent => p.accent,
    }
}

struct Brushes {
    dark: bool,
    bg: HBRUSH,
    ctl: HBRUSH,
}

thread_local! {
    static BRUSHES: RefCell<Option<Brushes>> = const { RefCell::new(None) };
}

fn brushes<R>(f: impl FnOnce(&Brushes) -> R) -> R {
    BRUSHES.with(|b| {
        let mut b = b.borrow_mut();
        let dark = is_dark();
        if b.as_ref().is_none_or(|x| x.dark != dark) {
            if let Some(old) = b.take() {
                // SAFETY: brushes were created by us and are no longer selected anywhere.
                unsafe {
                    let _ = DeleteObject(HGDIOBJ(old.bg.0));
                    let _ = DeleteObject(HGDIOBJ(old.ctl.0));
                }
            }
            let p = palette();
            // SAFETY: plain brush creation.
            *b = Some(unsafe { Brushes { dark, bg: CreateSolidBrush(p.bg), ctl: CreateSolidBrush(p.ctl_bg) } });
        }
        f(b.as_ref().expect("initialised above"))
    })
}

/// Window background brush.
pub fn bg_brush() -> HBRUSH {
    brushes(|b| b.bg)
}

fn system_prefers_dark() -> bool {
    registry::read_dword(registry::HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme") == Some(0)
}

fn pref() -> ThemePref {
    match PREF.load(Ordering::Relaxed) {
        1 => ThemePref::Light,
        2 => ThemePref::Dark,
        _ => ThemePref::System,
    }
}

fn effective_dark() -> bool {
    if !OsVersion::get().supports_dark_mode() {
        return false;
    }
    match pref() {
        ThemePref::Light => false,
        ThemePref::Dark => true,
        ThemePref::System => system_prefers_dark(),
    }
}

/// True if the UI is currently dark.
pub fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

type FnSetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
type FnAllowDarkModeForWindow = unsafe extern "system" fn(HWND, u8) -> u8;
type FnVoid = unsafe extern "system" fn();

struct UxTheme(HMODULE);
impl UxTheme {
    fn load() -> Option<UxTheme> {
        // SAFETY: loading a system DLL from System32 only.
        unsafe { LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok().map(UxTheme) }
    }
    fn ordinal(&self, n: u16) -> Option<unsafe extern "system" fn() -> isize> {
        // SAFETY: lookup by ordinal (MAKEINTRESOURCEA).
        unsafe { GetProcAddress(self.0, PCSTR(n as usize as *const u8)) }
    }
}
impl Drop for UxTheme {
    fn drop(&mut self) {
        // SAFETY: balances LoadLibraryExW; uxtheme stays loaded by user32 anyway.
        unsafe {
            let _ = FreeLibrary(self.0);
        }
    }
}

fn set_app_mode(dark_allowed: i32) {
    if !OsVersion::get().supports_dark_mode() {
        return;
    }
    if let Some(ux) = UxTheme::load() {
        // SAFETY: ordinals checked for presence; signatures match the known uxtheme exports.
        unsafe {
            if let Some(f) = ux.ordinal(135) {
                let f: FnSetPreferredAppMode = std::mem::transmute(f);
                f(dark_allowed);
            }
            if let Some(f) = ux.ordinal(104) {
                let f: FnVoid = std::mem::transmute(f);
                f();
            }
            if let Some(f) = ux.ordinal(136) {
                let f: FnVoid = std::mem::transmute(f);
                f();
            }
        }
    }
}

/// Sets the preference and computes the effective theme.
pub fn init(p: ThemePref) {
    PREF.store(
        match p {
            ThemePref::System => 0,
            ThemePref::Light => 1,
            ThemePref::Dark => 2,
        },
        Ordering::Relaxed,
    );
    DARK.store(effective_dark(), Ordering::Relaxed);
    // AppMode: 1 = AllowDark (follow system), 2 = ForceDark, 3 = ForceLight.
    set_app_mode(match p {
        ThemePref::System => 1,
        ThemePref::Dark => 2,
        ThemePref::Light => 3,
    });
}

/// Re-reads the system setting; returns true if the effective theme changed.
pub fn refresh() -> bool {
    let d = effective_dark();
    let changed = d != DARK.swap(d, Ordering::Relaxed);
    if changed {
        set_app_mode(if pref() == ThemePref::System {
            1
        } else if d {
            2
        } else {
            3
        });
    }
    changed
}

/// Applies the theme to a top-level window (title bar, menus).
pub fn apply_window(hwnd: HWND) {
    let dark = is_dark();
    let os = OsVersion::get();
    if !os.supports_dark_mode() {
        return;
    }
    if let Some(ux) = UxTheme::load() {
        // SAFETY: ordinal 133 has signature (HWND, bool) -> bool.
        unsafe {
            if let Some(f) = ux.ordinal(133) {
                let f: FnAllowDarkModeForWindow = std::mem::transmute(f);
                f(hwnd, dark as u8);
            }
        }
    }
    let v: i32 = dark as i32;
    // SAFETY: 4-byte BOOL attribute.
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(os.dark_mode_attribute() as i32), &v as *const i32 as *const _, 4);
    }
}

/// Kinds of controls we theme differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CtlKind {
    Button,
    Check,
    Edit,
    Static,
    ListView,
    Progress,
    Combo,
    Other,
}

/// Applies the theme to one child control.
pub fn apply_control(hwnd: HWND, kind: CtlKind) {
    let dark = is_dark();
    let set = |app: Option<&str>| {
        let a = app.map(wide);
        // SAFETY: strings live across the call.
        unsafe {
            let _ = SetWindowTheme(hwnd, a.as_ref().map(|v| PCWSTR(v.as_ptr())).unwrap_or(PCWSTR::null()), PCWSTR::null());
        }
    };
    // SAFETY: plain query (ES_MULTILINE).
    let multiline = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowLongW(hwnd, windows::Win32::UI::WindowsAndMessaging::GWL_STYLE) } & 0x4 != 0;
    match kind {
        CtlKind::Button | CtlKind::ListView => set(Some(if dark { "DarkMode_Explorer" } else { "Explorer" })),
        // The style of text boxes has no dark scroll bars; boxes with several lines need them.
        CtlKind::Edit if dark && multiline => set(Some("DarkMode_Explorer")),
        CtlKind::Edit | CtlKind::Combo => set(if dark { Some("DarkMode_CFD") } else { None }),
        // Themed check boxes ignore text colors: in dark mode `check` paints the label itself.
        CtlKind::Check => {
            set(if dark { Some("DarkMode_Explorer") } else { None });
            crate::check::install(hwnd);
        }
        // The bar of the copy window of Explorer; without it the empty part is white.
        CtlKind::Progress => set(if dark { Some("DarkMode_CopyEngine") } else { None }),
        CtlKind::Static | CtlKind::Other => {}
    }
}

/// Handles `WM_CTLCOLOR*` for a window: returns the brush and sets colors.
pub fn on_ctlcolor(msg: u32, hdc: HDC, ctl: HWND) -> Option<LRESULT> {
    use windows::Win32::UI::WindowsAndMessaging::{WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC};
    let p = palette();
    let custom = crate::controls::stored_color(ctl);
    // SAFETY: hdc belongs to the control being painted.
    unsafe {
        match msg {
            WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                SetTextColor(hdc, p.fg);
                SetBkColor(hdc, p.ctl_bg);
                Some(LRESULT(brushes(|b| b.ctl).0 as isize))
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                SetTextColor(hdc, custom.map(color).unwrap_or(p.fg));
                SetBkColor(hdc, p.bg);
                Some(LRESULT(brushes(|b| b.bg).0 as isize))
            }
            _ => None,
        }
    }
}

/// Convenience for `LPARAM` string comparisons in `WM_SETTINGCHANGE`.
///
/// # Safety
/// `lparam` must be null or a valid NUL-terminated UTF-16 string.
pub unsafe fn is_color_set_change(lparam: LPARAM) -> bool {
    // SAFETY: guaranteed by caller.
    lparam.0 != 0 && unsafe { lbf_win::from_wide_ptr(lparam.0 as *const u16) } == "ImmersiveColorSet"
}
