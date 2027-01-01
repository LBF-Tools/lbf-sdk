// SPDX-License-Identifier: MIT
//! Encryption with the Windows account of the user (DPAPI), for private data in files.
//!
//! It helps when somebody gets hold of the files: another account of the PC, a backup, a lost drive. It does not help against
//! programs that run as the user. Only the same account on the same PC can read the data again, so files that travel
//! (portable copies) must not use it.
//!
//! DPAPI itself manages about 20 MB a second (a system service does the work), so it only protects a random key, new for
//! every call; the data is encrypted with AES-256-GCM. Sealed: length of the protected key (u32), the key, tag, data.

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::*;
use windows::core::PCWSTR;

const KEY: usize = 32;
const TAG: usize = 16;

#[derive(Debug)]
pub enum OpenError {
    /// Damaged, or encrypted by another account, PC or purpose. Trying again does not help.
    NotOurs,
    /// Windows could not do it now.
    Failed(windows::core::Error),
}

fn blob(b: &[u8]) -> windows::core::Result<CRYPT_INTEGER_BLOB> {
    let len = u32::try_from(b.len()).map_err(|_| windows::core::Error::from(windows::Win32::Foundation::E_INVALIDARG))?;
    Ok(CRYPT_INTEGER_BLOB { cbData: len, pbData: b.as_ptr() as *mut u8 })
}

/// Copies what Windows allocated, and wipes and frees the original.
///
/// # Safety
/// `o` was filled by `CryptProtectData` or `CryptUnprotectData`.
unsafe fn take(o: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    if o.pbData.is_null() {
        return Vec::new();
    }
    // SAFETY: a buffer of this length that is ours now.
    unsafe {
        let s = std::slice::from_raw_parts_mut(o.pbData, o.cbData as usize);
        let v = s.to_vec();
        s.fill(0);
        LocalFree(Some(HLOCAL(o.pbData as *mut _)));
        v
    }
}

fn protect(purpose: &str, data: &[u8]) -> windows::core::Result<Vec<u8>> {
    let (d, p) = (blob(data)?, blob(purpose.as_bytes())?);
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: the inputs are only read and outlive the call; the output is taken over.
    unsafe {
        CryptProtectData(&d, PCWSTR::null(), Some(&p), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)?;
        Ok(take(out))
    }
}

fn unprotect(purpose: &str, sealed: &[u8]) -> Result<Vec<u8>, OpenError> {
    let (d, p) = (blob(sealed).map_err(|_| OpenError::NotOurs)?, blob(purpose.as_bytes()).map_err(OpenError::Failed)?);
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: as above.
    unsafe {
        match CryptUnprotectData(&d, None, Some(&p), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) {
            Ok(()) => Ok(take(out)),
            // ERROR_INVALID_DATA, ERROR_INVALID_PARAMETER (not such data at all), NTE_BAD_DATA, NTE_BAD_KEY_STATE (no key for it).
            Err(e) if matches!(e.code().0 as u32, 0x8007_000D | 0x8007_0057 | 0x8009_0005 | 0x8009_000B) => Err(OpenError::NotOurs),
            Err(e) => Err(OpenError::Failed(e)),
        }
    }
}

/// A key inside Windows; destroyed when dropped.
struct Aes(BCRYPT_KEY_HANDLE);

impl Aes {
    fn new(key: &[u8]) -> windows::core::Result<Aes> {
        let mut h = BCRYPT_KEY_HANDLE::default();
        // SAFETY: the key is copied by the call.
        unsafe { BCryptGenerateSymmetricKey(BCRYPT_AES_GCM_ALG_HANDLE, &mut h, None, key, 0) }.ok()?;
        Ok(Aes(h))
    }

    /// Encrypts (and fills `tag`) or decrypts (and checks it). Each key is used for one text only, so the nonce can be constant.
    fn run(&self, encrypt: bool, data: &[u8], tag: &mut [u8; TAG], out: &mut [u8]) -> windows::core::Result<()> {
        let mut nonce = [0u8; 12];
        let info = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
            cbSize: std::mem::size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
            dwInfoVersion: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
            pbNonce: nonce.as_mut_ptr(),
            cbNonce: nonce.len() as u32,
            pbTag: tag.as_mut_ptr(),
            cbTag: TAG as u32,
            ..Default::default()
        };
        let info: *const std::ffi::c_void = (&raw const info).cast();
        let mut n = 0;
        // SAFETY: the structure points to locals that outlive the call; `out` is as long as `data`.
        unsafe {
            if encrypt {
                BCryptEncrypt(self.0, Some(data), Some(info), None, Some(out), &mut n, BCRYPT_FLAGS(0)).ok()
            } else {
                BCryptDecrypt(self.0, Some(data), Some(info), None, Some(out), &mut n, BCRYPT_FLAGS(0)).ok()
            }
        }
    }
}

impl Drop for Aes {
    fn drop(&mut self) {
        // SAFETY: our own handle.
        unsafe {
            let _ = BCryptDestroyKey(self.0);
        }
    }
}

/// Encrypts `data`. Only `open` with the same `purpose` ("LBF Clip history") reads it again.
pub fn seal(purpose: &str, data: &[u8]) -> windows::core::Result<Vec<u8>> {
    let mut key = [0u8; KEY];
    // SAFETY: fills our own buffer.
    unsafe { BCryptGenRandom(None, &mut key, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.ok()?;
    let (protected, aes) = (protect(purpose, &key), Aes::new(&key));
    key.fill(0);
    let (protected, aes) = (protected?, aes?);
    let head = 4 + protected.len() + TAG;
    let mut out = vec![0u8; head + data.len()];
    let mut tag = [0u8; TAG];
    aes.run(true, data, &mut tag, &mut out[head..])?;
    out[..4].copy_from_slice(&(protected.len() as u32).to_le_bytes());
    out[4..4 + protected.len()].copy_from_slice(&protected);
    out[head - TAG..head].copy_from_slice(&tag);
    Ok(out)
}

/// Decrypts what `seal` made. Changed data is noticed.
pub fn open(purpose: &str, sealed: &[u8]) -> Result<Vec<u8>, OpenError> {
    let (len, rest) = sealed.split_first_chunk::<4>().ok_or(OpenError::NotOurs)?;
    let (protected, rest) = rest.split_at_checked(u32::from_le_bytes(*len) as usize).ok_or(OpenError::NotOurs)?;
    let (tag, data) = rest.split_first_chunk::<TAG>().ok_or(OpenError::NotOurs)?;
    let mut key = unprotect(purpose, protected)?;
    let aes = if key.len() == KEY { Aes::new(&key).map_err(OpenError::Failed) } else { Err(OpenError::NotOurs) };
    key.fill(0);
    let mut out = vec![0u8; data.len()];
    // The only thing that can go wrong is a tag that does not fit the data.
    aes?.run(false, data, &mut tag.clone(), &mut out).map_err(|_| OpenError::NotOurs)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_data_is_unreadable_and_comes_back() {
        let text = "a private text, گذرواژه".as_bytes();
        let s = seal("test", text).unwrap();
        assert!(!s.windows(7).any(|w| w == b"private"));
        assert_eq!(open("test", &s).unwrap(), text);
        assert_eq!(open("test", &seal("test", b"").unwrap()).unwrap(), b"");
        // For something else, changed, cut off, or nothing of the kind.
        assert_ne!(s, seal("test", text).unwrap(), "a new key each time");
        assert!(matches!(open("other", &s), Err(OpenError::NotOurs)));
        for at in [0, 30, s.len() / 2, s.len() - 1] {
            let mut x = s.clone();
            x[at] ^= 1;
            assert!(matches!(open("test", &x), Err(OpenError::NotOurs)), "byte {at}");
        }
        for x in [&s[..s.len() - 5], b"", b"LBFC plain text that was never encrypted"] {
            assert!(matches!(open("test", x), Err(OpenError::NotOurs)), "{} bytes", x.len());
        }
    }

    #[test]
    fn large_data() {
        let b: Vec<u8> = (0..20_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        let t = std::time::Instant::now();
        let s = seal("test", &b).unwrap();
        let sealed = t.elapsed();
        assert!(open("test", &s).unwrap() == b);
        println!("20 MB: sealed in {sealed:?}, opened in {:?}", t.elapsed() - sealed);
    }
}
