// SPDX-License-Identifier: MIT
//! `lbf-bench` — developer tool for LBF repositories.
//!
//! ```text
//! lbf-bench run --exe target\release\lbfhash.exe [--runs 10] [--idle 5] [--budgets budgets.toml] [--env K=V]... [-- args]
//! lbf-bench screenshot --exe <exe> --out shot.png [--wait-ms 800] [--env K=V]... [-- args]
//! lbf-bench capture --title "<substring>" --out shot.png
//! lbf-bench icon --out app.ico --text "#" [--bg 0067C0] [--fg FFFFFF] [--font "Segoe UI Semibold"]
//! lbf-bench notices --manifest Cargo.toml --target <triple> --package <name>... --title <text> --out <file>
//! ```

#![allow(clippy::zombie_processes)] // child processes are killed/closed explicitly; the OS reaps them

mod capture;
mod icon;
mod notices;
mod png;

use serde::Deserialize;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::{GetProcessHandleCount, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE};

#[derive(Debug, Default)]
struct Opts {
    cmd: String,
    exe: Option<PathBuf>,
    out: Option<PathBuf>,
    title: Option<String>,
    runs: usize,
    idle: u64,
    wait_ms: u64,
    budgets: Option<PathBuf>,
    tolerance: f64,
    env: Vec<(String, String)>,
    args: Vec<String>,
    text: String,
    bg: String,
    fg: String,
    font: String,
}

fn parse() -> Opts {
    let mut o = Opts {
        runs: 10,
        idle: 5,
        wait_ms: 800,
        tolerance: 0.0,
        text: "#".into(),
        bg: "0067C0".into(),
        fg: "FFFFFF".into(),
        font: "Segoe UI Semibold".into(),
        ..Default::default()
    };
    let mut it = std::env::args().skip(1);
    o.cmd = it.next().unwrap_or_default();
    while let Some(a) = it.next() {
        let mut val = || it.next().unwrap_or_default();
        match a.as_str() {
            "--exe" => o.exe = Some(val().into()),
            "--out" => o.out = Some(val().into()),
            "--title" => o.title = Some(val()),
            "--runs" => o.runs = val().parse().unwrap_or(10),
            "--idle" => o.idle = val().parse().unwrap_or(5),
            "--wait-ms" => o.wait_ms = val().parse().unwrap_or(800),
            "--budgets" => o.budgets = Some(val().into()),
            "--tolerance" => o.tolerance = val().parse().unwrap_or(0.0),
            "--text" => o.text = val(),
            "--bg" => o.bg = val(),
            "--fg" => o.fg = val(),
            "--font" => o.font = val(),
            "--env" => {
                let kv = val();
                if let Some((k, v)) = kv.split_once('=') {
                    o.env.push((k.into(), v.into()));
                }
            }
            "--" => {
                o.args.extend(it.by_ref());
                break;
            }
            _ => o.args.push(a),
        }
    }
    o
}

fn spawn(o: &Opts) -> Child {
    let exe = o.exe.as_ref().expect("--exe is required");
    let mut c = Command::new(exe);
    c.args(&o.args);
    // Never take focus from the person using the machine.
    c.env("LBF_NO_ACTIVATE", "1");
    for (k, v) in &o.env {
        c.env(k, v);
    }
    c.spawn().unwrap_or_else(|e| panic!("cannot start {}: {e}", exe.display()))
}

/// Finds a visible top-level window owned by `pid`.
pub(crate) fn find_window(pid: u32) -> Option<HWND> {
    struct S {
        pid: u32,
        found: Option<HWND>,
    }
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> windows::core::BOOL {
        // SAFETY: l points to S for the enumeration.
        unsafe {
            let s = &mut *(l.0 as *mut S);
            let mut p = 0u32;
            GetWindowThreadProcessId(h, Some(&mut p));
            if p == s.pid && IsWindowVisible(h).as_bool() {
                s.found = Some(h);
                return false.into();
            }
        }
        true.into()
    }
    let mut s = S { pid, found: None };
    // SAFETY: callback only touches `s`.
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut s as *mut _ as isize));
    }
    s.found
}

struct Sample {
    start_ms: f64,
    private_mb: f64,
    working_mb: f64,
    handles: u32,
}

fn measure_once(o: &Opts) -> Option<Sample> {
    let t0 = Instant::now();
    let mut child = spawn(o);
    let pid = child.id();
    let hwnd = loop {
        if let Some(h) = find_window(pid) {
            break h;
        }
        if t0.elapsed() > Duration::from_secs(15) {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(Duration::from_micros(500));
    };
    let start_ms = t0.elapsed().as_secs_f64() * 1000.0;
    std::thread::sleep(Duration::from_secs(o.idle));
    let mut s = Sample { start_ms, private_mb: 0.0, working_mb: 0.0, handles: 0 };
    // SAFETY: query-only handle, closed below.
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, false, pid) {
            let mut c = PROCESS_MEMORY_COUNTERS_EX { cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
            if GetProcessMemoryInfo(h, &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS, c.cb).is_ok() {
                s.private_mb = c.PrivateUsage as f64 / 1048576.0;
                s.working_mb = c.WorkingSetSize as f64 / 1048576.0;
            }
            let _ = GetProcessHandleCount(h, &mut s.handles);
            let _ = CloseHandle(h);
        }
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            return Some(s);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    Some(s)
}

#[derive(Debug, Deserialize, Default)]
struct Budgets {
    startup: Option<StartupBudget>,
}
#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct StartupBudget {
    /// Arguments to measure with (unless some are given on the command line).
    args: Vec<String>,
    cold_start_ms: Option<f64>,
    idle_private_mb: Option<f64>,
    exe_size_mb: Option<f64>,
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    v[v.len() / 2]
}

fn cmd_run(o: &Opts) -> i32 {
    let exe = o.exe.clone().expect("--exe is required");
    let budget = o.budgets.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| toml::from_str::<Budgets>(&s).ok()).and_then(|b| b.startup);
    let mut own = clone_opts(o);
    if let Some(b) = budget.as_ref().filter(|_| o.args.is_empty()) {
        own.args.clone_from(&b.args);
    }
    let measured = &own;
    let size_mb = std::fs::metadata(&exe).map(|m| m.len() as f64 / 1048576.0).unwrap_or(0.0);
    // Warm-up run (fills the file cache; "cold start" here means a fresh process).
    let _ = measure_once(&Opts { idle: 0, ..clone_opts(measured) });
    let samples: Vec<Sample> = (0..o.runs).filter_map(|_| measure_once(measured)).collect();
    if samples.is_empty() {
        eprintln!("no window appeared");
        return 2;
    }
    let mut starts: Vec<f64> = samples.iter().map(|s| s.start_ms).collect();
    let mut privs: Vec<f64> = samples.iter().map(|s| s.private_mb).collect();
    let mut wss: Vec<f64> = samples.iter().map(|s| s.working_mb).collect();
    let (min, max) = (starts.iter().cloned().fold(f64::MAX, f64::min), starts.iter().cloned().fold(0.0, f64::max));
    let start = median(&mut starts);
    let private = median(&mut privs);
    let ws = median(&mut wss);
    println!("exe               {}", exe.display());
    println!("runs              {}", samples.len());
    println!("start→window ms   median {start:.1}  (min {min:.1}, max {max:.1})");
    println!("idle private MB   {private:.2}");
    println!("idle working MB   {ws:.2}");
    println!("handles           {}", samples[0].handles);
    println!("exe size MB       {size_mb:.2}");
    let Some(sb) = budget else { return 0 };
    // Times vary a lot on hosted machines; memory and size hardly do.
    let (time_tol, tol) = (1.0 + o.tolerance / 100.0, 1.0 + o.tolerance.min(10.0) / 100.0);
    let mut failed = false;
    let mut check = |name: &str, actual: f64, budget: Option<f64>, tol: f64| {
        if let Some(limit) = budget {
            let ok = actual <= limit * tol;
            println!("budget {name:<16} {actual:>8.2} / {limit:<8.2} {}", if ok { "OK" } else { "OVER" });
            failed |= !ok;
        }
    };
    check("cold_start_ms", start, sb.cold_start_ms, time_tol);
    check("idle_private_mb", private, sb.idle_private_mb, tol);
    check("exe_size_mb", size_mb, sb.exe_size_mb, tol);
    i32::from(failed)
}

fn clone_opts(o: &Opts) -> Opts {
    Opts { cmd: o.cmd.clone(), exe: o.exe.clone(), runs: o.runs, idle: o.idle, env: o.env.clone(), args: o.args.clone(), ..Default::default() }
}

fn cmd_screenshot(o: &Opts) -> i32 {
    let mut child = spawn(o);
    let t0 = Instant::now();
    let hwnd = loop {
        if let Some(h) = find_window(child.id()) {
            break h;
        }
        if t0.elapsed() > Duration::from_secs(15) {
            let _ = child.kill();
            eprintln!("no window");
            return 2;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    std::thread::sleep(Duration::from_millis(o.wait_ms));
    let out = o.out.clone().unwrap_or_else(|| "shot.png".into());
    let r = capture::save_window_png(hwnd, &out);
    // SAFETY: posting WM_CLOSE to the window we started.
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    std::thread::sleep(Duration::from_millis(500));
    let _ = child.kill();
    match r {
        Ok((w, h)) => {
            println!("saved {} ({w}x{h})", out.display());
            0
        }
        Err(e) => {
            eprintln!("capture failed: {e}");
            1
        }
    }
}

fn main() {
    // Physical pixels everywhere (window rects, captures).
    // SAFETY: process-wide setting with no preconditions.
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "notices") {
        std::process::exit(notices::cmd_notices(&args[1..]));
    }
    let o = parse();
    let code = match o.cmd.as_str() {
        "run" => cmd_run(&o),
        "screenshot" => cmd_screenshot(&o),
        "capture" => capture::cmd_capture(o.title.as_deref().unwrap_or(""), &o.out.clone().unwrap_or_else(|| "shot.png".into())),
        "props" => cmd_props(&o),
        "icon" => icon::cmd_icon(&o.out.clone().unwrap_or_else(|| "app.ico".into()), &o.text, &o.bg, &o.fg, &o.font),
        _ => {
            eprintln!("usage: lbf-bench run|screenshot|capture|icon|notices ... (see source header)");
            2
        }
    };
    std::process::exit(code);
}

/// Opens the shell Properties dialog of `--exe <file>` on tab `--title <page>` and captures it.
fn cmd_props(o: &Opts) -> i32 {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::UI::Shell::{SHOP_FILEPATH, SHObjectProperties};
    let file = o.exe.clone().expect("--exe <file> is required");
    let page = o.title.clone().unwrap_or_default();
    let (f, p) = (lbf_win::wide(&file.display().to_string()), lbf_win::wide(&page));
    // SAFETY: COM initialised; strings outlive the call; the dialog runs on its own thread.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if !SHObjectProperties(None, SHOP_FILEPATH, windows::core::PCWSTR(f.as_ptr()), windows::core::PCWSTR(p.as_ptr())).as_bool() {
            eprintln!("SHObjectProperties failed");
            return 2;
        }
    }
    std::thread::sleep(Duration::from_millis(o.wait_ms));
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let out = o.out.clone().unwrap_or_else(|| "props.png".into());
    capture::cmd_capture(&name, &out)
}
