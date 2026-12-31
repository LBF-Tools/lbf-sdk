// SPDX-License-Identifier: MIT
//! Windows services: list, start/stop/restart, startup type (shared by LBF Admin and LBF Apps).

use windows::Win32::System::Services::*;
use windows::core::PCWSTR;

#[derive(Debug, Clone)]
pub struct Svc {
    pub name: String,
    pub display: String,
    /// SERVICE_STOPPED 1 … SERVICE_RUNNING 4 …
    pub state: u32,
    pub pid: u32,
    /// 0 boot, 1 system, 2 automatic, 3 manual, 4 disabled.
    pub start: u32,
    pub binary: String,
}

struct Sc(SC_HANDLE);
impl Drop for Sc {
    fn drop(&mut self) {
        // SAFETY: our handle.
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

fn manager(access: u32) -> Result<Sc, String> {
    // SAFETY: plain open of the local SCM.
    unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), access) }.map(Sc).map_err(|e| e.message())
}

pub fn list() -> Result<Vec<Svc>, String> {
    let scm = manager(SC_MANAGER_ENUMERATE_SERVICE)?;
    let mut out = Vec::new();
    // SAFETY: two-call enumeration into a byte buffer of ENUM_SERVICE_STATUS_PROCESSW records.
    unsafe {
        let (mut needed, mut count, mut resume) = (0u32, 0u32, 0u32);
        let _ = EnumServicesStatusExW(
            scm.0,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            None,
            &mut needed,
            &mut count,
            Some(&mut resume),
            PCWSTR::null(),
        );
        let mut buf = vec![0u8; needed as usize + 4096];
        resume = 0;
        EnumServicesStatusExW(
            scm.0,
            SC_ENUM_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            Some(&mut buf),
            &mut needed,
            &mut count,
            Some(&mut resume),
            PCWSTR::null(),
        )
        .map_err(|e| e.message())?;
        let items = std::slice::from_raw_parts(buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW, count as usize);
        for it in items {
            let name = it.lpServiceName.to_string().unwrap_or_default();
            let (start, binary) = config(scm.0, &name).unwrap_or((3, String::new()));
            out.push(Svc {
                display: it.lpDisplayName.to_string().unwrap_or_default(),
                state: it.ServiceStatusProcess.dwCurrentState.0,
                pid: it.ServiceStatusProcess.dwProcessId,
                start,
                binary,
                name,
            });
        }
    }
    out.sort_by_key(|s| s.display.to_lowercase());
    Ok(out)
}

fn config(scm: SC_HANDLE, name: &str) -> Option<(u32, String)> {
    let w = crate::wide(name);
    // SAFETY: query into a sized buffer; handle closed by Sc.
    unsafe {
        let h = Sc(OpenServiceW(scm, PCWSTR(w.as_ptr()), SERVICE_QUERY_CONFIG).ok()?);
        let mut needed = 0u32;
        let _ = QueryServiceConfigW(h.0, None, 0, &mut needed);
        let mut buf = vec![0u8; needed as usize];
        QueryServiceConfigW(h.0, Some(buf.as_mut_ptr() as *mut _), needed, &mut needed).ok()?;
        let c = &*(buf.as_ptr() as *const QUERY_SERVICE_CONFIGW);
        Some((c.dwStartType.0, c.lpBinaryPathName.to_string().unwrap_or_default()))
    }
}

#[derive(Clone, Copy)]
pub enum Action {
    Start,
    Stop,
    Restart,
}

/// Waits up to ten seconds; an error when the service is in another state then.
fn wait_for(h: SC_HANDLE, state: u32) -> Result<(), String> {
    for _ in 0..100 {
        let mut st = SERVICE_STATUS::default();
        // SAFETY: plain query.
        unsafe { QueryServiceStatus(h, &mut st) }.map_err(|e| e.message())?;
        if st.dwCurrentState.0 == state {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    // "The service did not respond to the start or control request in a timely fashion", in the language of Windows.
    Err(windows::core::Error::from(windows::Win32::Foundation::ERROR_SERVICE_REQUEST_TIMEOUT.to_hresult()).message())
}

/// Starts/stops a service and waits (up to ~10 s) for it to settle. Needs administrator rights.
pub fn control(name: &str, a: Action) -> Result<(), String> {
    let scm = manager(SC_MANAGER_CONNECT)?;
    let w = crate::wide(name);
    // SAFETY: service handle wrapped; status buffer local.
    unsafe {
        let h = Sc(OpenServiceW(scm.0, PCWSTR(w.as_ptr()), SERVICE_START | SERVICE_STOP | SERVICE_QUERY_STATUS).map_err(|e| e.message())?);
        if matches!(a, Action::Stop | Action::Restart) {
            let mut st = SERVICE_STATUS::default();
            match ControlService(h.0, SERVICE_CONTROL_STOP, &mut st) {
                // Restarting a service that is stopped starts it.
                Err(e) if matches!(a, Action::Restart) && e.code() == windows::Win32::Foundation::ERROR_SERVICE_NOT_ACTIVE.to_hresult() => {}
                r => {
                    r.map_err(|e| e.message())?;
                    wait_for(h.0, SERVICE_STOPPED.0)?;
                }
            }
        }
        if matches!(a, Action::Start | Action::Restart) {
            StartServiceW(h.0, None).map_err(|e| e.message())?;
            wait_for(h.0, SERVICE_RUNNING.0)?;
        }
    }
    Ok(())
}

pub fn set_start(name: &str, start: u32) -> Result<(), String> {
    let scm = manager(SC_MANAGER_CONNECT)?;
    let w = crate::wide(name);
    // SAFETY: service handle wrapped; unchanged fields passed as "no change".
    unsafe {
        let h = Sc(OpenServiceW(scm.0, PCWSTR(w.as_ptr()), SERVICE_CHANGE_CONFIG).map_err(|e| e.message())?);
        ChangeServiceConfigW(
            h.0,
            ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
            SERVICE_START_TYPE(start),
            SERVICE_ERROR(SERVICE_NO_CHANGE),
            PCWSTR::null(),
            PCWSTR::null(),
            None,
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
        )
        .map_err(|e| e.message())
    }
}

/// The program a service's command line runs (`"C:\x y\a.exe" -k` or `C:\a.exe -k` → the .exe path).
pub fn program_of(binary: &str) -> Option<std::path::PathBuf> {
    let b = binary.trim();
    let p = if let Some(rest) = b.strip_prefix('"') {
        rest.split('"').next()?.to_string()
    } else {
        let lower = b.to_lowercase();
        match lower.find(".exe") {
            Some(i) => b[..i + 4].to_string(),
            None => b.split_whitespace().next()?.to_string(),
        }
    };
    // `\SystemRoot\…` and `system32\…` forms used by some services.
    let sysroot = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let p = if let Some(r) = p.strip_prefix(r"\SystemRoot\") {
        format!(r"{sysroot}\{r}")
    } else if p.to_lowercase().starts_with(r"system32\") {
        format!(r"{sysroot}\{p}")
    } else {
        p
    };
    Some(std::path::PathBuf::from(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_and_parses() {
        let s = list().unwrap();
        assert!(s.iter().any(|x| x.name.eq_ignore_ascii_case("EventLog") && x.state == 4));
        assert_eq!(program_of(r#""C:\Program Files\A B\svc.exe" -run"#).unwrap(), std::path::PathBuf::from(r"C:\Program Files\A B\svc.exe"));
        assert_eq!(program_of(r"C:\Windows\system32\svchost.exe -k netsvcs -p").unwrap(), std::path::PathBuf::from(r"C:\Windows\system32\svchost.exe"));
        assert!(program_of(r"\SystemRoot\System32\drivers\x.sys").unwrap().to_string_lossy().ends_with(r"\System32\drivers\x.sys"));
    }
}
