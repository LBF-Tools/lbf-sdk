use super::*;

fn ev(s: &str) -> String {
    match evaluate(s) {
        Ok(v) => format_value(&v, Format::default()),
        Err(e) => format!("ERR {e}"),
    }
}

#[test]
fn arithmetic_is_exact() {
    assert_eq!(ev("0.1 + 0.2"), "0.3");
    assert_eq!(ev("1/3*3"), "1");
    assert_eq!(ev("2 + 3 * 4"), "14");
    assert_eq!(ev("(2 + 3) * 4"), "20");
    assert_eq!(ev("2^10"), "1024");
    assert_eq!(ev("2^3^2"), "512");
    assert_eq!(ev("-2^2"), "-4");
    assert_eq!(ev("10 mod 3"), "1");
    assert_eq!(ev("5!"), "120");
    assert_eq!(ev("15% of 200"), "30");
    assert_eq!(ev("2pi"), ev("2*pi"));
    assert_eq!(ev("sqrt(16)"), "4");
    assert_eq!(ev("1/0"), "ERR division by zero");
    assert_eq!(ev("1,234,567 + 1"), "1234568");
    assert_eq!(ev("max(3, 9, 4)"), "9");
    assert_eq!(ev("round(2.567, 2)"), "2.57");
}

#[test]
fn big_numbers_fall_back_to_float() {
    assert!(ev("30!").contains("×10^32"));
    assert!(ev("2^200").contains("×10^60"));
}

#[test]
fn persian_input_and_output() {
    assert_eq!(ev("۱۲٫۵ × ۲"), "25");
    let v = evaluate("1234567.5").unwrap();
    assert_eq!(format_value(&v, Format { persian_digits: true, group_thousands: true, persian_names: true }), "۱٬۲۳۴٬۵۶۷٫۵");
}

#[test]
fn programmer() {
    assert_eq!(ev("0xff"), "255");
    assert_eq!(ev("255 in hex"), "0xFF");
    assert_eq!(ev("0b1010 | 0b0101"), "15");
    assert_eq!(ev("1 << 10"), "1024");
    assert_eq!(ev("0xF0 & 0x3C in bin"), "0b11_0000");
    assert_eq!(ev("6 xor 3"), "5");
}

#[test]
fn units() {
    assert_eq!(ev("5 km in mi"), "3.1068559612 mi");
    assert_eq!(ev("100 f to c"), "37.7777777778 °C");
    assert_eq!(ev("0 c in f"), "32 °F");
    assert_eq!(ev("1.5 GB in MiB"), "1430.5114746094 MiB");
    assert_eq!(ev("2 h + 30 min in min"), "150 min");
    assert_eq!(ev("1 inch in cm"), "2.54 cm");
    assert_eq!(ev("10 km / 30 min in km/h"), "20 km/h");
    assert_eq!(ev("۵ کیلومتر به متر"), "5000 m");
    assert!(ev("5 kg in km").starts_with("ERR"));
}

#[test]
fn dates() {
    assert_eq!(ev("1403/10/01 + 45 days"), "1403/11/16 (Tuesday, 16 Bahman 1403)");
    assert_eq!(ev("2026-12-22 - 2026-01-01"), "355 d");
    assert_eq!(ev("1405/10/01 to gregorian"), "2026-12-22 (Tuesday, 22 December 2026)");
    assert_eq!(ev("2026-12-22 to jalali"), "1405/10/01 (Tuesday, 1 Dey 1405)");
    assert_eq!(ev("1403/12/30 + 1 month"), "1404/01/30 (Saturday, 30 Farvardin 1404)");
    assert_eq!(ev("days between 2026-01-01 and 2026-12-22"), "355 d");
}
