// SPDX-License-Identifier: MIT
//! Operating-system version and feature detection.

use std::sync::OnceLock;
use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;

/// The real Windows version (not affected by compatibility shims).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OsVersion {
    pub major: u32,
    pub minor: u32,
    pub build: u32,
}

impl OsVersion {
    /// Returns the cached OS version.
    pub fn get() -> OsVersion {
        static V: OnceLock<OsVersion> = OnceLock::new();
        *V.get_or_init(|| {
            let mut info = OSVERSIONINFOW { dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
            // SAFETY: `info` is a properly sized, writable OSVERSIONINFOW.
            let _ = unsafe { RtlGetVersion(&mut info) };
            OsVersion { major: info.dwMajorVersion, minor: info.dwMinorVersion, build: info.dwBuildNumber }
        })
    }

    /// Windows 11 reports major version 10 with build >= 22000.
    pub fn is_windows_11(&self) -> bool {
        self.major > 10 || (self.major == 10 && self.build >= 22000)
    }

    /// Mica / system backdrop via `DWMWA_SYSTEMBACKDROP_TYPE` (Windows 11 22H2+).
    pub fn supports_system_backdrop(&self) -> bool {
        self.major == 10 && self.build >= 22621 || self.major > 10
    }

    /// `DWMWA_USE_IMMERSIVE_DARK_MODE` attribute id 20 (Windows 10 20H1+); older builds used 19.
    pub fn dark_mode_attribute(&self) -> u32 {
        if self.build >= 18985 { 20 } else { 19 }
    }

    /// Undocumented uxtheme dark-mode ordinals exist from Windows 10 1809 (17763).
    pub fn supports_dark_mode(&self) -> bool {
        self.major > 10 || (self.major == 10 && self.build >= 17763)
    }
}

impl std::fmt::Display for OsVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.build)
    }
}
