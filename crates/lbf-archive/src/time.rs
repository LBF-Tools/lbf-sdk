// SPDX-License-Identifier: MIT
//! File times. Zip, cab and old lzh archives hold local time without a zone; Windows keeps UTC.

use std::time::{Duration, SystemTime};

/// 1601-01-01 to 1970-01-01 in 100 ns steps.
const UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;

#[repr(C)]
#[derive(Default)]
struct SysTime {
    year: u16,
    month: u16,
    weekday: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    millis: u16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn FileTimeToSystemTime(ticks: *const u64, out: *mut SysTime) -> i32;
    fn SystemTimeToFileTime(st: *const SysTime, ticks: *mut u64) -> i32;
    fn SystemTimeToTzSpecificLocalTime(zone: *const u8, utc: *const SysTime, local: *mut SysTime) -> i32;
    fn TzSpecificLocalTimeToSystemTime(zone: *const u8, local: *const SysTime, utc: *mut SysTime) -> i32;
}

/// Year, month, day, hour, minute, second.
pub type Local = (u16, u8, u8, u8, u8, u8);

pub fn from_ticks(ticks: u64) -> Option<SystemTime> {
    let t = ticks.checked_sub(UNIX_EPOCH_TICKS)?;
    SystemTime::UNIX_EPOCH.checked_add(Duration::new(t / 10_000_000, (t % 10_000_000) as u32 * 100))
}

pub fn from_unix(secs: u64) -> Option<SystemTime> {
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(secs))
}

/// The time shown on a clock here, at the summer time rules of that date.
pub fn from_local((year, month, day, hour, minute, second): Local) -> Option<SystemTime> {
    let local =
        SysTime { year, month: month.into(), day: day.into(), hour: hour.into(), minute: minute.into(), second: second.min(59).into(), ..Default::default() };
    let (mut utc, mut ticks) = (SysTime::default(), 0u64);
    // SAFETY: SYSTEMTIME and FILETIME layouts (FILETIME is read as one aligned 64-bit number); no zone = the current one.
    let ok = unsafe { TzSpecificLocalTimeToSystemTime(std::ptr::null(), &local, &mut utc) != 0 && SystemTimeToFileTime(&utc, &mut ticks) != 0 };
    if ok { from_ticks(ticks) } else { None }
}

pub fn to_local(t: SystemTime) -> Option<Local> {
    let d = t.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    let ticks = UNIX_EPOCH_TICKS + d.as_secs().checked_mul(10_000_000)?;
    let (mut utc, mut l) = (SysTime::default(), SysTime::default());
    // SAFETY: as above.
    let ok = unsafe { FileTimeToSystemTime(&ticks, &mut utc) != 0 && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut l) != 0 };
    ok.then_some((l.year, l.month as u8, l.day as u8, l.hour as u8, l.minute as u8, l.second as u8))
}
