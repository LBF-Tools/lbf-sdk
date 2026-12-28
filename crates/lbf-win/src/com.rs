// SPDX-License-Identifier: MIT
//! COM apartment initialisation guard.

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

/// Initialises COM on the current thread and uninitialises it on drop.
pub struct ComGuard {
    owned: bool,
}

impl ComGuard {
    /// Single-threaded apartment, required for UI threads, shell dialogs and OLE drag-drop.
    pub fn sta() -> ComGuard {
        // SAFETY: plain COM initialisation; balanced in Drop when it succeeded.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        ComGuard { owned: hr.is_ok() }
    }

    /// Multi-threaded apartment, for worker threads.
    pub fn mta() -> ComGuard {
        // SAFETY: plain COM initialisation; balanced in Drop when it succeeded.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        ComGuard { owned: hr.is_ok() }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: balances the successful CoInitializeEx above.
            unsafe { CoUninitialize() };
        }
    }
}
