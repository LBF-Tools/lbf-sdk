// SPDX-License-Identifier: MIT
//! Calendar conversions through Julian Day Numbers (JDN):
//!
//! * **Gregorian** — proleptic.
//! * **Jalali / Solar Hijri** (Iran's official calendar) — the Borkowski algorithm as
//!   used by jalaali-js (MIT); the same as the astronomical calendar up to 1502 AP; a few later years start a day off.
//! * **Islamic (tabular, civil epoch)** — arithmetic approximation. Official Hijri dates
//!   (Iran, Umm al-Qura, moon sighting) can differ by a day or two.
//!
//! Plus English and Persian month/weekday names.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Calendar {
    Gregorian,
    Jalali,
    Islamic,
}

/// A date in some calendar (month and day are 1-based).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Date {
    pub year: i64,
    pub month: u32,
    pub day: u32,
}

impl Date {
    pub const fn new(year: i64, month: u32, day: u32) -> Date {
        Date { year, month, day }
    }
}

// ---- Gregorian (jalaali-js integer formulas) -------------------------------------

/// Gregorian date → JDN.
pub fn gregorian_to_jdn(d: Date) -> i64 {
    let (gy, gm, gd) = (d.year, d.month as i64, d.day as i64);
    let x = ((gy + (gm - 8) / 6 + 100100) * 1461) / 4 + (153 * ((gm + 9) % 12) + 2) / 5 + gd - 34840408;
    x - ((gy + 100100 + (gm - 8) / 6) / 100 * 3) / 4 + 752
}

/// JDN → Gregorian date.
pub fn jdn_to_gregorian(jdn: i64) -> Date {
    let mut j = 4 * jdn + 139361631;
    j += (4 * jdn + 183187720) / 146097 * 3 / 4 * 4 - 3908;
    let i = (j % 1461) / 4 * 5 + 308;
    let gd = (i % 153) / 5 + 1;
    let gm = (i / 153) % 12 + 1;
    let gy = j / 1461 - 100100 + (8 - gm) / 6;
    Date::new(gy, gm as u32, gd as u32)
}

pub fn is_gregorian_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

// ---- Jalali ------------------------------------------------------------------------

const BREAKS: [i64; 20] = [-61, 9, 38, 199, 426, 686, 756, 818, 1111, 1181, 1210, 1635, 2060, 2097, 2192, 2262, 2324, 2394, 2456, 3178];

struct JalCal {
    /// Years since the last leap year (0 = leap).
    leap: i64,
    gy: i64,
    /// Day of March on which Farvardin 1 falls.
    march: i64,
}

fn jal_cal(jy: i64) -> JalCal {
    let gy = jy + 621;
    let mut leap_j = -14;
    let mut jp = BREAKS[0];
    let mut jump = 0;
    for &jm in &BREAKS[1..] {
        jump = jm - jp;
        if jy < jm {
            break;
        }
        leap_j += jump / 33 * 8 + (jump % 33) / 4;
        jp = jm;
    }
    let mut n = jy - jp;
    leap_j += n / 33 * 8 + ((n % 33) + 3) / 4;
    if jump % 33 == 4 && jump - n == 4 {
        leap_j += 1;
    }
    let leap_g = gy / 4 - ((gy / 100 + 1) * 3) / 4 - 150;
    let march = 20 + leap_j - leap_g;
    if jump - n < 6 {
        n = n - jump + (jump + 4) / 33 * 33;
    }
    let mut leap = (((n + 1) % 33) - 1) % 4;
    if leap == -1 {
        leap = 4;
    }
    JalCal { leap, gy, march }
}

/// True for Jalali leap years (Esfand has 30 days).
pub fn is_jalali_leap(jy: i64) -> bool {
    jal_cal(jy).leap == 0
}

pub fn jalali_to_jdn(d: Date) -> i64 {
    let r = jal_cal(d.year);
    let (jm, jd) = (d.month as i64, d.day as i64);
    gregorian_to_jdn(Date::new(r.gy, 3, r.march as u32)) + (jm - 1) * 31 - jm / 7 * (jm - 7) + jd - 1
}

pub fn jdn_to_jalali(jdn: i64) -> Date {
    let gy = jdn_to_gregorian(jdn).year;
    let mut jy = gy - 621;
    let r = jal_cal(jy);
    let first = gregorian_to_jdn(Date::new(gy, 3, r.march as u32));
    let mut k = jdn - first;
    if k >= 0 {
        if k <= 185 {
            return Date::new(jy, (1 + k / 31) as u32, (k % 31 + 1) as u32);
        }
        k -= 186;
    } else {
        jy -= 1;
        k += 179;
        if r.leap == 1 {
            k += 1;
        }
    }
    Date::new(jy, (7 + k / 30) as u32, (k % 30 + 1) as u32)
}

// ---- Islamic (tabular civil) -------------------------------------------------------

const ISLAMIC_EPOCH: i64 = 1948440; // 16 July 622 (Julian), civil epoch

pub fn islamic_to_jdn(d: Date) -> i64 {
    let (y, m, day) = (d.year, d.month as i64, d.day as i64);
    day + (59 * (m - 1) + 1) / 2 + (y - 1) * 354 + (3 + 11 * y).div_euclid(30) + ISLAMIC_EPOCH - 1
}

pub fn jdn_to_islamic(jdn: i64) -> Date {
    let y = (30 * (jdn - ISLAMIC_EPOCH) + 10646).div_euclid(10631);
    // Months alternate 30/29 days (last month 30 in leap years).
    let mut m = 1;
    while m < 12 && jdn >= islamic_to_jdn(Date::new(y, m + 1, 1)) {
        m += 1;
    }
    let day = jdn - islamic_to_jdn(Date::new(y, m, 1)) + 1;
    Date::new(y, m, day as u32)
}

// ---- generic -------------------------------------------------------------------------

pub fn to_jdn(cal: Calendar, d: Date) -> i64 {
    match cal {
        Calendar::Gregorian => gregorian_to_jdn(d),
        Calendar::Jalali => jalali_to_jdn(d),
        Calendar::Islamic => islamic_to_jdn(d),
    }
}

pub fn from_jdn(cal: Calendar, jdn: i64) -> Date {
    match cal {
        Calendar::Gregorian => jdn_to_gregorian(jdn),
        Calendar::Jalali => jdn_to_jalali(jdn),
        Calendar::Islamic => jdn_to_islamic(jdn),
    }
}

/// Converts between calendars.
pub fn convert(from: Calendar, d: Date, to: Calendar) -> Date {
    from_jdn(to, to_jdn(from, d))
}

/// Number of days in a month.
pub fn month_len(cal: Calendar, year: i64, month: u32) -> u32 {
    let next = if month == 12 { Date::new(year + 1, 1, 1) } else { Date::new(year, month + 1, 1) };
    (to_jdn(cal, next) - to_jdn(cal, Date::new(year, month, 1))) as u32
}

/// Weekday of a JDN: 0 = Sunday … 6 = Saturday.
pub fn weekday(jdn: i64) -> u32 {
    (jdn + 1).rem_euclid(7) as u32
}

/// JDN of today's date in local time.
pub fn today_jdn() -> i64 {
    let (y, m, d) = local_today();
    gregorian_to_jdn(Date::new(y, m, d))
}

fn local_today() -> (i64, u32, u32) {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        dow: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        ms: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(st: *mut SystemTime);
    }
    let mut st = SystemTime::default();
    // SAFETY: GetLocalTime fills a SYSTEMTIME-compatible struct.
    unsafe { GetLocalTime(&mut st) };
    (st.year as i64, st.month as u32, st.day as u32)
}

// ---- names --------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Fa,
}

const JALALI_EN: [&str; 12] = ["Farvardin", "Ordibehesht", "Khordad", "Tir", "Mordad", "Shahrivar", "Mehr", "Aban", "Azar", "Dey", "Bahman", "Esfand"];
const JALALI_FA: [&str; 12] = ["فروردین", "اردیبهشت", "خرداد", "تیر", "مرداد", "شهریور", "مهر", "آبان", "آذر", "دی", "بهمن", "اسفند"];
const GREG_EN: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const GREG_FA: [&str; 12] = ["ژانویه", "فوریه", "مارس", "آوریل", "مه", "ژوئن", "ژوئیه", "اوت", "سپتامبر", "اکتبر", "نوامبر", "دسامبر"];
const ISLAMIC_EN: [&str; 12] =
    ["Muharram", "Safar", "Rabi' I", "Rabi' II", "Jumada I", "Jumada II", "Rajab", "Sha'ban", "Ramadan", "Shawwal", "Dhu al-Qa'dah", "Dhu al-Hijjah"];
const ISLAMIC_FA: [&str; 12] = ["محرم", "صفر", "ربیع‌الاول", "ربیع‌الثانی", "جمادی‌الاول", "جمادی‌الثانی", "رجب", "شعبان", "رمضان", "شوال", "ذی‌القعده", "ذی‌الحجه"];
const WEEK_EN: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const WEEK_FA: [&str; 7] = ["یکشنبه", "دوشنبه", "سه‌شنبه", "چهارشنبه", "پنجشنبه", "جمعه", "شنبه"];
const WEEK_SHORT_EN: [&str; 7] = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];
const WEEK_SHORT_FA: [&str; 7] = ["ی", "د", "س", "چ", "پ", "ج", "ش"];

pub fn month_name(cal: Calendar, month: u32, lang: Lang) -> &'static str {
    let i = (month.clamp(1, 12) - 1) as usize;
    match (cal, lang) {
        (Calendar::Jalali, Lang::En) => JALALI_EN[i],
        (Calendar::Jalali, Lang::Fa) => JALALI_FA[i],
        (Calendar::Gregorian, Lang::En) => GREG_EN[i],
        (Calendar::Gregorian, Lang::Fa) => GREG_FA[i],
        (Calendar::Islamic, Lang::En) => ISLAMIC_EN[i],
        (Calendar::Islamic, Lang::Fa) => ISLAMIC_FA[i],
    }
}

/// Weekday name; `wd` 0 = Sunday.
pub fn weekday_name(wd: u32, lang: Lang, short: bool) -> &'static str {
    let i = (wd % 7) as usize;
    match (lang, short) {
        (Lang::En, false) => WEEK_EN[i],
        (Lang::Fa, false) => WEEK_FA[i],
        (Lang::En, true) => WEEK_SHORT_EN[i],
        (Lang::Fa, true) => WEEK_SHORT_FA[i],
    }
}

/// Conventional first weekday (0 = Sunday): Saturday for Jalali/Islamic, Monday for Gregorian (ISO).
pub fn first_weekday(cal: Calendar) -> u32 {
    match cal {
        Calendar::Gregorian => 1,
        _ => 6,
    }
}

/// Fixed official holidays of Iran in the Jalali calendar (month, day); 30 Esfand exists in leap years only. Lunar
/// (Hijri) holidays depend on moon sighting and are not included here.
pub const IRAN_FIXED_HOLIDAYS: &[(u32, u32)] = &[(1, 1), (1, 2), (1, 3), (1, 4), (1, 12), (1, 13), (3, 14), (3, 15), (11, 22), (12, 29), (12, 30)];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_jalali_dates() {
        // Nowruz dates (official).
        assert_eq!(convert(Calendar::Gregorian, Date::new(2024, 3, 20), Calendar::Jalali), Date::new(1403, 1, 1));
        assert_eq!(convert(Calendar::Gregorian, Date::new(2025, 3, 21), Calendar::Jalali), Date::new(1404, 1, 1));
        assert_eq!(convert(Calendar::Gregorian, Date::new(2026, 3, 21), Calendar::Jalali), Date::new(1405, 1, 1));
        // Yalda night and 1 Dey.
        assert_eq!(convert(Calendar::Gregorian, Date::new(2026, 12, 22), Calendar::Jalali), Date::new(1405, 10, 1));
        // 22 Bahman 1357 = 11 Feb 1979.
        assert_eq!(convert(Calendar::Jalali, Date::new(1357, 11, 22), Calendar::Gregorian), Date::new(1979, 2, 11));
        assert!(is_jalali_leap(1403));
        assert!(!is_jalali_leap(1404));
        assert_eq!(month_len(Calendar::Jalali, 1403, 12), 30);
        assert_eq!(month_len(Calendar::Jalali, 1404, 12), 29);
        assert_eq!(month_len(Calendar::Jalali, 1404, 1), 31);
        assert_eq!(month_len(Calendar::Jalali, 1404, 7), 30);
    }

    #[test]
    fn gregorian_roundtrip_and_weekday() {
        for jdn in 2_400_000..2_500_000i64 {
            assert_eq!(gregorian_to_jdn(jdn_to_gregorian(jdn)), jdn);
        }
        // 22 Dec 2026 is a Tuesday.
        assert_eq!(weekday(gregorian_to_jdn(Date::new(2026, 12, 22))), 2);
        assert_eq!(month_len(Calendar::Gregorian, 2024, 2), 29);
    }

    #[test]
    fn jalali_and_islamic_roundtrip() {
        for jdn in 2_440_000..2_480_000i64 {
            assert_eq!(jalali_to_jdn(jdn_to_jalali(jdn)), jdn, "jalali {jdn}");
            assert_eq!(islamic_to_jdn(jdn_to_islamic(jdn)), jdn, "islamic {jdn}");
        }
    }

    #[test]
    fn islamic_epoch_and_month_lengths() {
        assert_eq!(jdn_to_islamic(ISLAMIC_EPOCH), Date::new(1, 1, 1));
        let y = 1448;
        let total: u32 = (1..=12).map(|m| month_len(Calendar::Islamic, y, m)).sum();
        assert!(total == 354 || total == 355);
        // Tabular date for 22 Dec 2026 falls in Rajab 1448.
        let d = convert(Calendar::Gregorian, Date::new(2026, 12, 22), Calendar::Islamic);
        assert_eq!((d.year, d.month), (1448, 7));
    }

    #[test]
    fn names() {
        assert_eq!(month_name(Calendar::Jalali, 10, Lang::Fa), "دی");
        assert_eq!(weekday_name(6, Lang::Fa, false), "شنبه");
    }
}
