// SPDX-License-Identifier: MIT
//! Versioned cross-tool protocols for LBF Tools, so separately released tools can work together safely.
//!
//! Each service listens on a local named pipe that only the same user (in the same session) can open. A connection
//! carries one JSON request line and one JSON reply line. Every message has a protocol version `v`; servers answer
//! requests from older clients, and clients treat a missing service (the tool is not running or not installed) as
//! "not available" — never as an error the user has to deal with.

pub mod find;

use serde::{Serialize, de::DeserializeOwned};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, OpenProcessToken};
use windows::core::{PCWSTR, PWSTR};

/// `\\.\pipe\LBF.<service>.<session>` — one per signed-in session.
pub fn pipe_name(service: &str) -> String {
    let mut session = 0u32;
    // SAFETY: plain query for our own process.
    unsafe {
        let _ = windows::Win32::System::RemoteDesktop::ProcessIdToSessionId(GetCurrentProcessId(), &mut session);
    }
    format!(r"\\.\pipe\LBF.{service}.{session}")
}

/// The current user's SID as a string ("S-1-5-21-…").
fn user_sid() -> Option<String> {
    // SAFETY: token query into a sized buffer; the SID string is freed with LocalFree.
    unsafe {
        let mut tok = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).ok()?;
        let mut need = 0u32;
        let _ = GetTokenInformation(tok, TokenUser, None, 0, &mut need);
        let mut buf = vec![0u8; need as usize];
        let r = GetTokenInformation(tok, TokenUser, Some(buf.as_mut_ptr() as *mut _), need, &mut need);
        let _ = CloseHandle(tok);
        r.ok()?;
        let tu = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s = PWSTR::null();
        ConvertSidToStringSidW(tu.User.Sid, &mut s).ok()?;
        let out = s.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(s.0 as *mut _)));
        out
    }
}

struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: our handle.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// A `Read + Write` view of a pipe handle (for BufReader and line I/O).
struct Pipe<'a>(&'a Owned);
impl std::io::Read for Pipe<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut n = 0u32;
        // SAFETY: reading into the caller's buffer.
        match unsafe { ReadFile(self.0.0, Some(buf), Some(&mut n), None) } {
            Ok(()) => Ok(n as usize),
            Err(e) if e.code() == ERROR_BROKEN_PIPE.to_hresult() || e.code() == ERROR_MORE_DATA.to_hresult() => Ok(n as usize),
            Err(e) => Err(std::io::Error::other(e.message())),
        }
    }
}
impl std::io::Write for Pipe<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut n = 0u32;
        // SAFETY: writing the caller's bytes.
        unsafe { WriteFile(self.0.0, Some(buf), Some(&mut n), None) }.map_err(|e| std::io::Error::other(e.message()))?;
        Ok(n as usize)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        // SAFETY: flushing our handle.
        unsafe { FlushFileBuffers(self.0.0) }.map_err(|e| std::io::Error::other(e.message()))
    }
}

/// Waits until something can be read. False: nothing came in time, or the other side is gone.
fn readable(p: &Owned, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    let mut pause = 1;
    loop {
        let mut n = 0u32;
        // SAFETY: plain query of our pipe handle.
        if unsafe { PeekNamedPipe(p.0, None, 0, None, Some(&mut n), None) }.is_err() {
            return false;
        }
        if n > 0 {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(pause));
        pause = (pause * 2).min(16);
    }
}

/// Longest wait for the request of a client that has connected: a silent one must not block the others.
const REQUEST_WAIT: Duration = Duration::from_secs(2);
/// Longest wait for an answer.
const REPLY_WAIT: Duration = Duration::from_secs(15);
/// Longest request; the rest of a longer one is not read.
const MAX_REQUEST: u64 = 16 * 1024 * 1024;

/// Serves requests on `pipe` until `stop` is set: `handle(request line) -> reply line`. Runs on the calling thread.
pub fn serve(pipe: &str, stop: &AtomicBool, handle: &dyn Fn(&str) -> String) -> Result<(), String> {
    let name = lbf_win::wide(pipe);
    // Only this user (and SYSTEM) may connect.
    let sid = user_sid().ok_or("no user SID")?;
    let sddl = lbf_win::wide(&format!("D:P(A;;GA;;;{sid})(A;;GA;;;SY)"));
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the descriptor lives for the whole loop; pipe handles are wrapped.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(PCWSTR(sddl.as_ptr()), SDDL_REVISION_1, &mut sd, None).map_err(|e| e.message())?;
        let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
        let mut first = true;
        while !stop.load(Ordering::Relaxed) {
            let open = PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { FILE_FLAGS_AND_ATTRIBUTES(0) };
            let h = CreateNamedPipeW(
                PCWSTR(name.as_ptr()),
                open,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                1 << 16,
                1 << 12,
                0,
                Some(&sa),
            );
            if h.is_invalid() {
                return Err(windows::core::Error::from_thread().message());
            }
            first = false;
            let p = Owned(h);
            let connected = ConnectNamedPipe(p.0, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED;
            if !connected || stop.load(Ordering::Relaxed) {
                continue;
            }
            let mut line = String::new();
            if readable(&p, REQUEST_WAIT) && BufReader::new(Pipe(&p).take(MAX_REQUEST)).read_line(&mut line).is_ok() && !line.trim().is_empty() {
                let mut reply = handle(line.trim());
                reply.push('\n');
                let mut w = Pipe(&p);
                let _ = w.write_all(reply.as_bytes()).and_then(|_| w.flush());
            }
            let _ = DisconnectNamedPipe(p.0);
        }
    }
    Ok(())
}

/// Wakes a server blocked in [`serve`] so it can see its stop flag.
pub fn wake(pipe: &str) {
    let name = lbf_win::wide(pipe);
    // SAFETY: a throw-away connection.
    unsafe {
        if let Ok(h) = CreateFileW(PCWSTR(name.as_ptr()), GENERIC_READ.0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) {
            let _ = CloseHandle(h);
        }
    }
}

/// Sends one request and reads the reply. `None` when the service is not running (answers within `wait`).
pub fn call<Q: Serialize, R: DeserializeOwned>(pipe: &str, req: &Q, wait: Duration) -> Option<R> {
    let name = lbf_win::wide(pipe);
    let deadline = Instant::now() + wait;
    // SAFETY: plain pipe client; the handle is wrapped.
    let h = unsafe {
        loop {
            match CreateFileW(PCWSTR(name.as_ptr()), (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)
            {
                Ok(h) => break Owned(h),
                // All instances busy: wait a little; not there at all: the tool is not running.
                Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() && Instant::now() < deadline => {
                    let _ = WaitNamedPipeW(PCWSTR(name.as_ptr()), 50);
                }
                Err(_) => return None,
            }
        }
    };
    let mut line = serde_json::to_string(req).ok()?;
    line.push('\n');
    let mut w = Pipe(&h);
    w.write_all(line.as_bytes()).ok()?;
    if !readable(&h, REPLY_WAIT) {
        return None;
    }
    let mut reply = String::new();
    BufReader::new(Pipe(&h)).read_line(&mut reply).ok()?;
    serde_json::from_str(reply.trim()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_absent_service() {
        let pipe = pipe_name(&format!("Test.{}", std::process::id()));
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let (p2, s2) = (pipe.clone(), std::sync::Arc::clone(&stop));
        let t = std::thread::spawn(move || serve(&p2, &s2, &|req| format!("{{\"echo\":{req}}}")));
        // The server needs a moment to create its pipe.
        let mut got: Option<serde_json::Value> = None;
        for _ in 0..50 {
            got = call(&pipe, &serde_json::json!({"v": 1, "hello": "سلام"}), Duration::from_millis(200));
            if got.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(got.unwrap()["echo"]["hello"], "سلام");
        stop.store(true, Ordering::Relaxed);
        wake(&pipe);
        t.join().unwrap().unwrap();
        // Nobody listening: None, quickly.
        let t0 = Instant::now();
        assert!(call::<_, serde_json::Value>(&pipe_name("Nobody.Home"), &1, Duration::from_millis(100)).is_none());
        assert!(t0.elapsed() < Duration::from_secs(1));
    }
}

#[cfg(test)]
mod wait_tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn a_silent_client_does_not_block_the_others() {
        let pipe = format!(r"\\.\pipe\LBF.Test.Silent.{}", std::process::id());
        let stop = Arc::new(AtomicBool::new(false));
        let (p2, s2) = (pipe.clone(), Arc::clone(&stop));
        let server = std::thread::spawn(move || serve(&p2, &s2, &|l| format!("\"{}\"", l.trim_matches('"').to_uppercase())));
        let ask = |wait: u64| call::<_, String>(&pipe, &"hi", Duration::from_secs(wait));
        let t = Instant::now();
        while ask(1).as_deref() != Some("HI") {
            assert!(t.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(20));
        }
        // Connects and says nothing.
        let name = lbf_win::wide(&pipe);
        // SAFETY: a plain client connection, wrapped.
        let silent = unsafe {
            loop {
                let h = CreateFileW(
                    PCWSTR(name.as_ptr()),
                    (GENERIC_READ | GENERIC_WRITE).0,
                    FILE_SHARE_NONE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAGS_AND_ATTRIBUTES(0),
                    None,
                );
                if let Ok(h) = h {
                    break Owned(h);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let t = Instant::now();
        while ask(5).as_deref() != Some("HI") {
            assert!(t.elapsed() < Duration::from_secs(8), "blocked");
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(silent);
        stop.store(true, Ordering::Relaxed);
        wake(&pipe);
        server.join().unwrap().unwrap();
    }
}
