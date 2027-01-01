// SPDX-License-Identifier: MIT
//! Thin, safe helpers over the Windows API shared by all LBF tools.
//!
//! Everything here is deliberately small: wide strings, registry access,
//! OS version detection, COM apartment guards, elevation, clipboard text,
//! console attachment for GUI-subsystem executables and UI-language lookup.

pub mod clipboard;
pub mod com;
pub mod console;
pub mod credentials;
pub mod fileinfo;
pub mod input;
pub mod locale;
pub mod os;
pub mod process;
pub mod protect;
pub mod registry;
pub mod services;
pub mod wide;

pub use wide::{from_wide, from_wide_ptr, wide};
pub use windows;
pub use windows::core::{Error, HRESULT, Result};
