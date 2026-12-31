// SPDX-License-Identifier: MIT
//! The LBF UI layer: a deliberately small wrapper over Win32 common controls.
//!
//! Design (see ADR-001):
//! * Forms, lists and text use Common Controls v6 — accessible (UIA), IME- and
//!   RTL-capable for free.
//! * One `Handler` trait object per top-level window; controls are plain HWNDs
//!   wrapped in [`Ctl`] / [`ListView`].
//! * Per-Monitor-V2 DPI: fonts and layout are recomputed on `WM_DPICHANGED`.
//! * Dark mode follows the system (or the user's override) using the documented
//!   title-bar attribute plus the uxtheme ordinals used by Explorer/Notepad,
//!   isolated in [`theme`] with a light fallback.
//! * RTL UI languages mirror the whole process layout.

pub mod app;
mod check;
pub mod controls;
pub mod dialogs;
pub mod font;
pub mod hotkey;
pub mod icons;
pub mod layout;
pub mod listview;
pub mod picture;
pub mod post;
pub mod theme;
pub mod tray;
pub mod window;

pub use app::{Accel, init, quit, run};
pub use controls::{Ctl, EditOpts};
pub use layout::{Flow, Rect};
pub use listview::ListView;
pub use post::UiHandle;
pub use window::{Handler, Win, WindowSpec};

pub use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
pub use windows::Win32::UI::Controls::NMHDR;

/// First message id available to tools for their own `WM_APP` messages.
pub const WM_TOOL: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 0x200;
