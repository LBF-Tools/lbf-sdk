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

#[test]
fn everyday_expectations() {
    // Percent after + and − is a share of what stands before it.
    assert_eq!(ev("100 + 10%"), "110");
    assert_eq!(ev("250 - 20%"), "200");
    assert_eq!(ev("80 kg + 5%"), "84 kg");
    assert_eq!(ev("100 + 10% + 10%"), "121");
    assert_eq!(ev("10% + 5%"), "0.15");
    assert_eq!(ev("200 * 10%"), "20");
    assert_eq!(ev("100 + 10% * 5"), "100.5");
    assert_eq!(ev("5 + 15% of 80"), "17");
    assert_eq!((ev("round(2.5)"), ev("round(-2.5)"), ev("round(1.005, 2)")), ("3".into(), "-3".into(), "1.01".into()));
    // Open brackets close at the end.
    assert_eq!(ev("sqrt(16"), "4");
    assert_eq!(ev("2*(3+(4"), "14");
    assert_eq!(ev("1 nm in km"), "0.000000000001 km");
    assert_eq!(ev("1e-7 * 1e-7 * 1e14"), "1");
    assert_eq!(ev("1.23456789e-10 * 1e10"), "1.23456789");
    // Going on with a rounded result.
    let Ok(Value::Num(third)) = evaluate("1/3") else { panic!() };
    assert_eq!(ev(&format!("{}*3", all_digits(third))), "1");
}

#[test]
fn says_what_is_wrong() {
    for (input, message) in [
        ("5 +", "unfinished"),
        ("", "unfinished"),
        ("5 km in", "unfinished"),
        ("days between 2026-01-01", "unfinished"),
        ("2 )", "unexpected: )"),
        ("()", "unexpected: )"),
        ("5 $", "unexpected: $"),
        ("1.2.3", "not a number: 1.2.3"),
        ("2026-02-30", "no such date: 2026-02-30"),
        ("2026/13/01 + 1 day", "no such date: 2026/13/01"),
        ("foo + 1", "unknown name: foo"),
        ("5 kg in km", "these units do not go together: kg → km"),
        ("5 kg * 2 km", "these units do not go together"),
        ("5 + 2 km", "a number and a quantity cannot be added"),
        ("(2 km)^2", "powers of quantities are not supported"),
        ("sqrt()", "a number is missing"),
        ("1.5 & 1", "a whole number is needed"),
        ("5 to jalali", "a date is needed"),
        ("-2026-01-01", "not possible with a date or quantity"),
        ("sqrt(-1)", "the square root of a negative number is not real"),
        ("ln(0)", "logarithms need a positive number"),
        ("171!", "factorials go from 0 to 170"),
        ("tan(90 deg)", "not defined here"),
        ("asin(2)", "not defined here"),
        ("2^99999", "the result is too large"),
        ("1 << 4294967296", "the result is too large"),
        ("5 << 126", "the result is too large"),
        ("1 << -1", "the result is too large"),
        ("lcm(79228162514264337593543950335, 79228162514264337593543950334)", "the result is too large"),
        ("2026-01-01 + 99999999999 days", "dates go from year 1 to 9999"),
        ("1403/12/30 - 0xFFFFFFFFFFFFFFFF days", "dates go from year 1 to 9999"),
        ("2026-01-01 + 0xFFFFFFFFFFFFFFFF years", "dates go from year 1 to 9999"),
        ("5/0", "division by zero"),
    ] {
        let e = evaluate(input).expect_err(input);
        assert_eq!(e.to_string(), message, "{input}");
        assert_ne!(e.key().0, "calc-error", "{input}: every message has a key");
        assert_eq!(e.is_unfinished(), message == "unfinished");
    }
    assert_eq!(evaluate("foo").unwrap_err().key(), ("calc-unknown-name", "foo".into()));
}

#[test]
fn deep_nesting_is_refused_not_fatal() {
    for s in ["(".repeat(20_000), "-".repeat(20_000) + "1", "2^".repeat(20_000) + "1", "sqrt(".repeat(5_000)] {
        assert!(evaluate(&s).is_err());
    }
    assert_eq!(ev(&("(".repeat(60) + "7" + &")".repeat(60))), "7");
}
