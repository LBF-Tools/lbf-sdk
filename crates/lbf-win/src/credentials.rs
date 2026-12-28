// SPDX-License-Identifier: MIT
//! Secrets (passwords, tokens) in the Windows Credential Manager, per user — never in config files.

use windows::Win32::Security::Credentials::*;
use windows::core::{PCWSTR, PWSTR};

/// Stores `secret` under `target` (e.g. "LBF Mail/alice@example.com"), replacing any previous value.
pub fn store(target: &str, user: &str, secret: &str) -> windows::core::Result<()> {
    let mut t = crate::wide(target);
    let mut u = crate::wide(user);
    let mut blob = secret.as_bytes().to_vec();
    let c = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(t.as_mut_ptr()),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: PWSTR(u.as_mut_ptr()),
        ..Default::default()
    };
    // SAFETY: all pointers point into locals that outlive the call.
    let r = unsafe { CredWriteW(&c, 0) };
    blob.fill(0);
    r
}

/// The secret stored under `target`, if any.
pub fn load(target: &str) -> Option<String> {
    let t = crate::wide(target);
    let mut p: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: CredReadW allocates the record; it is copied and freed with CredFree.
    unsafe {
        CredReadW(PCWSTR(t.as_ptr()), CRED_TYPE_GENERIC, None, &mut p).ok()?;
        let c = &*p;
        let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec();
        CredFree(p as *const _);
        String::from_utf8(bytes).ok()
    }
}

pub fn delete(target: &str) {
    let t = crate::wide(target);
    // SAFETY: plain call with a NUL-terminated name.
    unsafe {
        let _ = CredDeleteW(PCWSTR(t.as_ptr()), CRED_TYPE_GENERIC, None);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn round_trip() {
        let t = format!("LBF Tools test/{}", std::process::id());
        super::store(&t, "me", "s3crét ✓").unwrap();
        assert_eq!(super::load(&t).as_deref(), Some("s3crét ✓"));
        super::delete(&t);
        assert_eq!(super::load(&t), None);
    }
}
