// SPDX-License-Identifier: MIT
//! DLL lifetime accounting and panic containment for in-proc COM servers.

use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{E_UNEXPECTED, S_FALSE, S_OK};
use windows_core::HRESULT;

static REFS: AtomicIsize = AtomicIsize::new(0);

/// Increments the module reference count (objects, locks, worker threads).
pub fn add_ref() {
    REFS.fetch_add(1, Ordering::SeqCst);
}

/// Decrements the module reference count.
pub fn release() {
    REFS.fetch_sub(1, Ordering::SeqCst);
}

/// RAII module reference — hold one in every live object and worker thread.
pub struct ModuleRef(());
impl ModuleRef {
    pub fn new() -> ModuleRef {
        add_ref();
        ModuleRef(())
    }
}
impl Default for ModuleRef {
    fn default() -> Self {
        Self::new()
    }
}
impl Drop for ModuleRef {
    fn drop(&mut self) {
        release();
    }
}

/// Result for `DllCanUnloadNow`.
pub fn can_unload() -> HRESULT {
    if REFS.load(Ordering::SeqCst) <= 0 { S_OK } else { S_FALSE }
}

/// Runs `f`, converting panics into `E_UNEXPECTED`. Wrap every exported/COM entry point.
/// Requires the DLL to be built with `panic = "unwind"` (profile `release-shellext`).
pub fn guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(fallback)
}

/// Like [`guard`] for functions returning `windows_core::Result`.
pub fn guard_result<T>(f: impl FnOnce() -> windows_core::Result<T>) -> windows_core::Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err(E_UNEXPECTED.into()))
}
