// SPDX-License-Identifier: MIT
//! LBF Tools calculator core (shared by LBF Calc and LBF Find's launcher).
//!
//! * exact decimal arithmetic (`rust_decimal`, 28 significant digits) — `0.1 + 0.2 = 0.3` —
//!   falling back to `f64` only when a result leaves that range;
//! * `+ - * / ^ % mod !`, parentheses, functions and constants, programmer mode
//!   (`0xff`, `0b1010`, `0o17`, `& | xor ~ << >>`, `in hex/bin/oct/dec`);
//! * units and conversions: `5 km in mi`, `100 f to c`, `1.5 GB in MiB`, `2 h + 30 min in min`;
//! * calendar date maths: `1403/10/01 + 45 days`, `2026-12-22 - 2026-01-01`, `today to jalali`,
//!   `1405/10/01 to gregorian`;
//! * Persian/Arabic digits and separators in input (`۱۲٫۵ × ۲`), optional Persian digits in output.

mod units;

use lbf_calendar::{self as cal, Calendar, Date};
use rust_decimal::prelude::*;
use rust_decimal::{Decimal, MathematicalOps};
pub use units::{Dim, UNITS, Unit};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Number {
    D(Decimal),
    F(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Num(Number),
    Qty(Number, &'static Unit),
    Date(i64, Calendar),
    /// Already-formatted output (e.g. base conversions).
    Text(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum CalcError {
    Syntax(String),
    UnknownName(String),
    Units(String),
    Domain(String),
    DivByZero,
}

/// Every message the calculator gives, with a key for translations. A message may be followed by ": " and what it is
/// about, e.g. "not a number: 1.2.3".
const MESSAGES: &[(&str, &str)] = &[
    (UNFINISHED, "calc-unfinished"),
    ("unexpected", "calc-unexpected"),
    ("not a number", "calc-not-a-number"),
    ("no such date", "calc-no-such-date"),
    ("unknown name", "calc-unknown-name"),
    ("these units do not go together", "calc-units-mismatch"),
    ("a number and a quantity cannot be added", "calc-units-number"),
    ("powers of quantities are not supported", "calc-units-power"),
    ("a number is missing", "calc-number-missing"),
    ("a whole number is needed", "calc-whole-number"),
    ("a date is needed", "calc-date-needed"),
    ("not possible with a date or quantity", "calc-not-possible"),
    ("the square root of a negative number is not real", "calc-negative-root"),
    ("logarithms need a positive number", "calc-logarithm"),
    ("factorials go from 0 to 170", "calc-factorial"),
    ("not defined here", "calc-undefined"),
    ("the result is too large", "calc-too-large"),
    ("dates go from year 1 to 9999", "calc-date-range"),
    ("division by zero", "calc-division-by-zero"),
];
const UNFINISHED: &str = "unfinished";

impl CalcError {
    /// A stable key for translating the message, and what it is about (may be empty).
    pub fn key(&self) -> (&'static str, String) {
        let text = self.to_string();
        let (head, about) = text.split_once(": ").unwrap_or((&text, ""));
        (MESSAGES.iter().find(|(m, _)| *m == head).map_or("calc-error", |(_, k)| k), about.to_string())
    }

    /// The input is only not finished yet (nothing to complain about while someone types).
    pub fn is_unfinished(&self) -> bool {
        matches!(self, CalcError::Syntax(s) if s == UNFINISHED)
    }
}

impl std::fmt::Display for CalcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CalcError::UnknownName(s) => write!(f, "unknown name: {s}"),
            CalcError::Syntax(s) | CalcError::Units(s) | CalcError::Domain(s) => write!(f, "{s}"),
            CalcError::DivByZero => write!(f, "division by zero"),
        }
    }
}

fn too_large() -> CalcError {
    CalcError::Domain("the result is too large".into())
}

type R<T> = Result<T, CalcError>;

// ---- numbers ----------------------------------------------------------------

impl Number {
    pub fn to_f64(self) -> f64 {
        match self {
            Number::D(d) => d.to_f64().unwrap_or(f64::NAN),
            Number::F(f) => f,
        }
    }
    fn from_f64(f: f64) -> Number {
        // Keep exactness when the float is a "nice" decimal.
        match Decimal::from_f64(f) {
            Some(d) if f == 0.0 || (1e-4..1e27).contains(&f.abs()) => Number::D(d.round_dp(20).normalize()),
            // Rounding to 20 decimals would eat the digits of small numbers.
            Some(d) if (1e-12..1e-4).contains(&f.abs()) => Number::D(d.normalize()),
            _ => Number::F(f),
        }
    }
    /// The whole number this is, if it is one.
    pub fn to_int(self) -> Option<i128> {
        self.as_int().ok()
    }
    fn is_zero(self) -> bool {
        match self {
            Number::D(d) => d.is_zero(),
            Number::F(f) => f == 0.0,
        }
    }
    fn bin(self, o: Number, d: fn(Decimal, Decimal) -> Option<Decimal>, f: fn(f64, f64) -> f64) -> Number {
        match (self, o) {
            (Number::D(a), Number::D(b)) => d(a, b).map(Number::D).unwrap_or_else(|| Number::F(f(a.to_f64().unwrap_or(0.0), b.to_f64().unwrap_or(0.0)))),
            _ => Number::F(f(self.to_f64(), o.to_f64())),
        }
    }
    pub fn plus(self, o: Number) -> Number {
        self.bin(o, |a, b| a.checked_add(b), |a, b| a + b)
    }
    pub fn minus(self, o: Number) -> Number {
        self.bin(o, |a, b| a.checked_sub(b), |a, b| a - b)
    }
    pub fn times(self, o: Number) -> Number {
        self.bin(o, |a, b| a.checked_mul(b), |a, b| a * b)
    }
    pub fn divide(self, o: Number) -> R<Number> {
        if o.is_zero() {
            return Err(CalcError::DivByZero);
        }
        Ok(self.bin(o, |a, b| a.checked_div(b), |a, b| a / b))
    }
    fn modulo(self, o: Number) -> R<Number> {
        if o.is_zero() {
            return Err(CalcError::DivByZero);
        }
        Ok(self.bin(o, |a, b| a.checked_rem(b), |a, b| a % b))
    }
    fn power_of(self, o: Number) -> Number {
        if let (Number::D(a), Number::D(b)) = (self, o)
            && b.fract().is_zero()
            && b.abs() <= Decimal::from(64)
            && let Some(r) = a.checked_powi(b.to_i64().unwrap_or(0))
        {
            return Number::D(r.normalize());
        }
        Number::from_f64(self.to_f64().powf(o.to_f64()))
    }
    fn negate(self) -> Number {
        match self {
            Number::D(d) => Number::D(-d),
            Number::F(f) => Number::F(-f),
        }
    }
    fn as_int(self) -> R<i128> {
        match self {
            Number::D(d) if d.fract().is_zero() => d.to_i128().ok_or_else(too_large),
            Number::F(f) if f.fract() == 0.0 && f.abs() < 1.7e38 => Ok(f as i128),
            Number::F(f) if f.fract() == 0.0 => Err(too_large()),
            _ => Err(CalcError::Domain("a whole number is needed".into())),
        }
    }
    fn int(i: i128) -> Number {
        Decimal::from_i128(i).map(Number::D).unwrap_or(Number::F(i as f64))
    }
}

// ---- lexer --------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(Number),
    Date(i64, Calendar),
    Ident(String),
    Op(&'static str),
    LParen,
    RParen,
    Comma,
}

impl Tok {
    /// As typed, for messages.
    fn text(&self) -> String {
        match self {
            Tok::Num(n) => format_number(*n, Format::default()),
            Tok::Date(j, c) => format_value(&Value::Date(*j, *c), Format::default()).split(' ').next().unwrap_or_default().to_string(),
            Tok::Ident(s) => s.clone(),
            Tok::Op(o) => o.to_string(),
            Tok::LParen => "(".into(),
            Tok::RParen => ")".into(),
            Tok::Comma => ",".into(),
        }
    }
}

/// Normalizes Persian/Arabic digits and separators and typographic operators.
pub fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| *c != '٬' && *c != '\u{200C}' && *c != '\u{200E}' && *c != '\u{200F}')
        .map(|c| match c {
            '۰'..='۹' => char::from(b'0' + (c as u32 - '۰' as u32) as u8),
            '٠'..='٩' => char::from(b'0' + (c as u32 - '٠' as u32) as u8),
            '٫' => '.',
            '×' | '∙' | '·' => '*',
            '÷' => '/',
            '−' | '–' => '-',
            '٪' => '%',
            'ي' => 'ی',
            'ك' => 'ک',
            c => c,
        })
        .collect()
}

fn lex(src: &str) -> R<Vec<Tok>> {
    let s: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && s.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            // Base prefixes.
            if c == '0' && matches!(s.get(i + 1), Some('x' | 'X' | 'b' | 'B' | 'o' | 'O')) && s.get(i + 2).is_some_and(|d| d.is_ascii_hexdigit()) {
                let radix = match s[i + 1].to_ascii_lowercase() {
                    'x' => 16,
                    'b' => 2,
                    _ => 8,
                };
                let mut j = i + 2;
                while j < s.len() && (s[j].is_digit(radix) || s[j] == '_') {
                    j += 1;
                }
                let digits: String = s[i + 2..j].iter().filter(|c| **c != '_').collect();
                let v = i128::from_str_radix(&digits, radix).map_err(|_| too_large())?;
                out.push(Tok::Num(Number::int(v)));
                i = j;
                continue;
            }
            // Dates: yyyy/mm/dd or yyyy-mm-dd.
            let mut j = i;
            while j < s.len() && s[j].is_ascii_digit() {
                j += 1;
            }
            if j - i == 4 && matches!(s.get(j), Some('/' | '-')) {
                let sep = s[j];
                let rest: String = s[j..].iter().take(7).collect();
                let parts: Vec<&str> = rest.split(sep).skip(1).collect();
                if parts.len() >= 2 {
                    let m: String = parts[0].chars().take_while(|c| c.is_ascii_digit()).collect();
                    let d: String = parts[1].chars().take_while(|c| c.is_ascii_digit()).collect();
                    if !m.is_empty() && !d.is_empty() && m.len() <= 2 && d.len() <= 2 {
                        let y: i64 = s[i..j].iter().collect::<String>().parse().unwrap_or(0);
                        let (m, d): (u32, u32) = (m.parse().unwrap_or(0), d.parse().unwrap_or(0));
                        let calendar = if y < 1600 { Calendar::Jalali } else { Calendar::Gregorian };
                        if (1..=12).contains(&m) && (1..=31).contains(&d) && d <= cal::month_len(calendar, y, m) {
                            out.push(Tok::Date(cal::to_jdn(calendar, Date::new(y, m, d)), calendar));
                            i = j
                                + 1
                                + m.to_string().len().max(parts[0].len().min(2))
                                + 1
                                + d.to_string().len().max(parts[1].chars().take_while(|c| c.is_ascii_digit()).count());
                            continue;
                        }
                        // Written like a date (2026-02-30, 2026/13/01): better say so than quietly subtract or divide.
                        if parts[0].len() == 2 && parts[1].chars().take_while(|c| c.is_ascii_digit()).count() == 2 {
                            let typed: String = s[i..j + 6].iter().collect();
                            return Err(CalcError::Syntax(format!("no such date: {typed}")));
                        }
                    }
                }
            }
            // Plain decimal number (commas as thousands separators when followed by 3 digits).
            let mut j = i;
            let mut text = String::new();
            while j < s.len() {
                let ch = s[j];
                if ch.is_ascii_digit() || ch == '.' {
                    text.push(ch);
                } else if ch == '_'
                    || (ch == ','
                        && s.get(j + 1..j + 4).is_some_and(|d| d.iter().all(|c| c.is_ascii_digit()))
                        && !s.get(j + 4).is_some_and(|c| c.is_ascii_digit()))
                {
                    // digit grouping and thousands separators are ignored
                } else if (ch == 'e' || ch == 'E')
                    && s.get(j + 1).is_some_and(|d| d.is_ascii_digit() || ((*d == '-' || *d == '+') && s.get(j + 2).is_some_and(|x| x.is_ascii_digit())))
                {
                    text.push('e');
                    j += 1;
                    text.push(s[j]);
                } else {
                    break;
                }
                j += 1;
            }
            let bad = || CalcError::Syntax(format!("not a number: {text}"));
            let n = if text.contains('e') {
                let f = text.parse::<f64>().map_err(|_| bad())?;
                Decimal::from_scientific(&text)
                    .ok()
                    .filter(|_| (1e-12..1e27).contains(&f.abs()))
                    .map(|d| Number::D(d.normalize()))
                    .unwrap_or(Number::from_f64(f))
            } else {
                match Decimal::from_str(&text) {
                    Ok(d) => Number::D(d),
                    // More digits than a decimal holds.
                    Err(_) => Number::F(text.parse::<f64>().map_err(|_| bad())?),
                }
            };
            out.push(Tok::Num(n));
            i = j;
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == '°' || c == 'µ' {
            let mut j = i;
            while j < s.len()
                && (s[j].is_alphanumeric()
                    || s[j] == '_'
                    || s[j] == '°'
                    || s[j] == 'µ'
                    || s[j] == '²'
                    || s[j] == '³'
                    || (s[j] == '/'
                        && s.get(j + 1).is_some_and(|c| matches!(c, 's' | 'h'))
                        && matches!(s[i..j].iter().collect::<String>().as_str(), "m" | "km")))
            {
                j += 1;
            }
            out.push(Tok::Ident(s[i..j].iter().collect()));
            i = j;
            continue;
        }
        let two: String = s[i..(i + 2).min(s.len())].iter().collect();
        let op: Option<&'static str> = match two.as_str() {
            "<<" => Some("<<"),
            ">>" => Some(">>"),
            "**" => Some("^"),
            _ => None,
        };
        if let Some(op) = op {
            out.push(Tok::Op(op));
            i += 2;
            continue;
        }
        let t = match c {
            '+' => Tok::Op("+"),
            '-' => Tok::Op("-"),
            '*' => Tok::Op("*"),
            '/' => Tok::Op("/"),
            '^' => Tok::Op("^"),
            '%' => Tok::Op("%"),
            '!' => Tok::Op("!"),
            '&' => Tok::Op("&"),
            '|' => Tok::Op("|"),
            '~' => Tok::Op("~"),
            '(' => Tok::LParen,
            ')' => Tok::RParen,
            ',' | ';' => Tok::Comma,
            _ => return Err(CalcError::Syntax(format!("unexpected: {c}"))),
        };
        out.push(t);
        i += 1;
    }
    Ok(out)
}

// ---- parser / evaluator -------------------------------------------------------------

struct P {
    t: Vec<Tok>,
    i: usize,
    /// How deep the current expression is nested.
    depth: usize,
    /// Tokens (from, to) of the last plain percentage, like the `10%` in `200 + 10%`.
    percent: (usize, usize),
}

/// Brackets, signs and powers nested deeper than this are refused (each level needs stack).
const MAX_DEPTH: usize = 64;

const KEYWORDS: &[&str] = &["in", "to", "as", "into", "به", "mod", "xor", "of"];

fn today() -> i64 {
    cal::today_jdn()
}

fn constant(name: &str) -> Option<Number> {
    match name.to_lowercase().as_str() {
        "pi" | "π" => Some(Number::D(Decimal::PI)),
        "e" => Some(Number::D(Decimal::E)),
        "tau" => Some(Number::D(Decimal::TWO_PI)),
        _ => None,
    }
}

/// Converts a quantity to another unit of the same dimension (exactly when possible).
pub fn convert(n: Number, from: &'static Unit, to: &'static Unit) -> R<Number> {
    if from.dim != to.dim {
        return Err(CalcError::Units(format!("these units do not go together: {} → {}", from.symbol, to.symbol)));
    }
    if from.offset == 0.0 && to.offset == 0.0 && !from.exact.is_empty() && !to.exact.is_empty() {
        let (a, b) = (Decimal::from_str(from.exact).unwrap_or(Decimal::ONE), Decimal::from_str(to.exact).unwrap_or(Decimal::ONE));
        return n.times(Number::D(a)).divide(Number::D(b));
    }
    let base = (n.to_f64() + from.offset) * from.factor;
    Ok(Number::from_f64(base / to.factor - to.offset))
}

fn date_range() -> CalcError {
    CalcError::Domain("dates go from year 1 to 9999".into())
}

fn add_months(jdn: i64, c: Calendar, months: i128) -> R<Value> {
    let d = cal::from_jdn(c, jdn);
    let total = months.checked_add(d.year as i128 * 12 + (d.month as i128 - 1)).ok_or_else(date_range)?;
    if !(12..120_000).contains(&total) {
        return Err(date_range());
    }
    let (y, m) = ((total / 12) as i64, (total % 12 + 1) as u32);
    let day = d.day.min(cal::month_len(c, y, m));
    Ok(Value::Date(cal::to_jdn(c, Date::new(y, m, day)), c))
}

fn add_days(jdn: i64, c: Calendar, days: i128) -> R<Value> {
    if days.abs() > 4_000_000 {
        return Err(date_range());
    }
    let j = jdn + days as i64;
    if (1..=9999).contains(&cal::from_jdn(c, j).year) { Ok(Value::Date(j, c)) } else { Err(date_range()) }
}

/// The end of the input closes open brackets: `sqrt(2` works, as on most calculators.
fn close(p: &mut P) -> R<()> {
    match p.next() {
        Some(Tok::RParen) | None => Ok(()),
        Some(t) => Err(CalcError::Syntax(format!("unexpected: {}", t.text()))),
    }
}

impl P {
    fn new(t: Vec<Tok>) -> P {
        P { t, i: 0, depth: 0, percent: (usize::MAX, 0) }
    }
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.t.get(self.i).cloned();
        self.i += 1;
        t
    }
    fn is_op(&self, op: &str) -> bool {
        matches!(self.peek(), Some(Tok::Op(o)) if *o == op) || matches!(self.peek(), Some(Tok::Ident(s)) if s.eq_ignore_ascii_case(op))
    }
    fn at_keyword(&self) -> bool {
        matches!(self.peek(), Some(Tok::Ident(s)) if KEYWORDS.contains(&s.to_lowercase().as_str()) && !matches!(s.to_lowercase().as_str(), "mod" | "xor" | "of"))
    }

    // Precedence (low → high): | , xor , & , << >> , + - , * / mod , unary , ^ , postfix
    fn expr(&mut self) -> R<Value> {
        self.bit_or()
    }
    fn bit_or(&mut self) -> R<Value> {
        let mut l = self.bit_xor()?;
        while self.is_op("|") {
            self.i += 1;
            let r = self.bit_xor()?;
            l = int_op(&l, &r, |a, b| Ok(a | b))?;
        }
        Ok(l)
    }
    fn bit_xor(&mut self) -> R<Value> {
        let mut l = self.bit_and()?;
        while self.is_op("xor") {
            self.i += 1;
            let r = self.bit_and()?;
            l = int_op(&l, &r, |a, b| Ok(a ^ b))?;
        }
        Ok(l)
    }
    fn bit_and(&mut self) -> R<Value> {
        let mut l = self.shift()?;
        while self.is_op("&") {
            self.i += 1;
            let r = self.shift()?;
            l = int_op(&l, &r, |a, b| Ok(a & b))?;
        }
        Ok(l)
    }
    fn shift(&mut self) -> R<Value> {
        let mut l = self.plus()?;
        loop {
            if self.is_op("<<") {
                self.i += 1;
                let r = self.plus()?;
                l = int_op(&l, &r, |a, b| {
                    let n = u32::try_from(b).ok().filter(|n| *n < 127).ok_or_else(too_large)?;
                    let v = a << n;
                    if v >> n == a { Ok(v) } else { Err(too_large()) }
                })?;
            } else if self.is_op(">>") {
                self.i += 1;
                let r = self.plus()?;
                l = int_op(&l, &r, |a, b| u32::try_from(b).ok().filter(|n| *n < 127).map(|n| a >> n).ok_or_else(too_large))?;
            } else {
                return Ok(l);
            }
        }
    }
    fn plus(&mut self) -> R<Value> {
        let from = self.i;
        let mut l = self.times()?;
        let mut l_percent = self.percent == (from, self.i);
        loop {
            let plus = self.is_op("+");
            if !plus && !self.is_op("-") {
                return Ok(l);
            }
            self.i += 1;
            let from = self.i;
            let mut r = self.times()?;
            // "200 + 10%" adds ten percent of the 200 (but 10% + 5% is 15%).
            if self.percent == (from, self.i) && !l_percent && matches!(l, Value::Num(_) | Value::Qty(..)) {
                r = mul_values(l.clone(), r, "*")?;
            }
            l = add_values(l, r, plus)?;
            l_percent = false;
        }
    }
    fn times(&mut self) -> R<Value> {
        let mut l = self.unary()?;
        loop {
            let (op, explicit) = if self.is_op("*") {
                ("*", true)
            } else if self.is_op("/") {
                ("/", true)
            } else if self.is_op("mod") {
                ("mod", true)
            } else if matches!(self.peek(), Some(Tok::LParen | Tok::Num(_)))
                || matches!(self.peek(), Some(Tok::Ident(s)) if constant(s).is_some() || is_function(s))
            {
                ("*", false) // implicit multiplication: 2pi, 3(4+5)
            } else {
                return Ok(l);
            };
            if explicit {
                self.i += 1;
            }
            let r = self.unary()?;
            l = mul_values(l, r, op)?;
        }
    }
    fn unary(&mut self) -> R<Value> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(too_large());
        }
        let v = self.unary_inner();
        self.depth -= 1;
        v
    }
    fn unary_inner(&mut self) -> R<Value> {
        if self.is_op("-") {
            self.i += 1;
            return match self.unary()? {
                Value::Num(n) => Ok(Value::Num(n.negate())),
                Value::Qty(n, u) => Ok(Value::Qty(n.negate(), u)),
                _ => Err(CalcError::Domain("not possible with a date or quantity".into())),
            };
        }
        if self.is_op("+") {
            self.i += 1;
            return self.unary();
        }
        if self.is_op("~") {
            self.i += 1;
            let v = self.unary()?;
            return int_op(&v, &Value::Num(Number::int(0)), |a, _| Ok(!a));
        }
        self.power()
    }
    fn power(&mut self) -> R<Value> {
        let base = self.postfix()?;
        if self.is_op("^") {
            self.i += 1;
            let e = self.unary()?; // right-associative
            return match (base, e) {
                (Value::Num(a), Value::Num(b)) => Ok(Value::Num(a.power_of(b))),
                _ => Err(CalcError::Units("powers of quantities are not supported".into())),
            };
        }
        Ok(base)
    }
    fn postfix(&mut self) -> R<Value> {
        let from = self.i;
        let mut v = self.primary()?;
        loop {
            if self.is_op("!") {
                self.i += 1;
                let Value::Num(n) = v else { return Err(CalcError::Domain("not possible with a date or quantity".into())) };
                let k = n.as_int()?;
                if !(0..=170).contains(&k) {
                    return Err(CalcError::Domain("factorials go from 0 to 170".into()));
                }
                let mut acc = Number::D(Decimal::ONE);
                for i in 2..=k {
                    acc = acc.times(Number::int(i));
                }
                v = Value::Num(acc);
            } else if self.is_op("%") {
                self.i += 1;
                // "x% of y"
                let pct = match v {
                    Value::Num(n) => n.divide(Number::D(Decimal::from(100)))?,
                    _ => return Err(CalcError::Domain("not possible with a date or quantity".into())),
                };
                if self.is_op("of") {
                    self.i += 1;
                    let rest = self.unary()?;
                    return mul_values(Value::Num(pct), rest, "*");
                }
                v = Value::Num(pct);
                self.percent = (from, self.i);
            } else {
                return Ok(v);
            }
        }
    }
    fn primary(&mut self) -> R<Value> {
        let t = self.next().ok_or_else(|| CalcError::Syntax(UNFINISHED.into()))?;
        let v = match t {
            Tok::Num(n) => Value::Num(n),
            Tok::Date(j, c) => return Ok(Value::Date(j, c)),
            Tok::LParen => {
                let v = self.expr()?;
                close(self)?;
                v
            }
            Tok::Ident(name) => {
                let lower = name.to_lowercase();
                if matches!(lower.as_str(), "today" | "now" | "امروز") {
                    return Ok(Value::Date(today(), Calendar::Gregorian));
                }
                if matches!(lower.as_str(), "tomorrow" | "فردا") {
                    return Ok(Value::Date(today() + 1, Calendar::Gregorian));
                }
                if matches!(lower.as_str(), "yesterday" | "دیروز") {
                    return Ok(Value::Date(today() - 1, Calendar::Gregorian));
                }
                if is_function(&lower) && matches!(self.peek(), Some(Tok::LParen)) {
                    self.i += 1;
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Tok::RParen)) {
                        loop {
                            args.push(self.expr()?);
                            if matches!(self.peek(), Some(Tok::Comma)) {
                                self.i += 1;
                            } else {
                                break;
                            }
                        }
                    }
                    close(self)?;
                    call(&lower, &args)?
                } else if let Some(c) = constant(&name) {
                    Value::Num(c)
                } else if let Some(u) = units::find(&name) {
                    Value::Qty(Number::D(Decimal::ONE), u)
                } else {
                    return Err(CalcError::UnknownName(name));
                }
            }
            t => return Err(CalcError::Syntax(format!("unexpected: {}", t.text()))),
        };
        // A number followed by a unit: "5 km", "3.5 kg".
        if let Value::Num(n) = v
            && let Some(Tok::Ident(name)) = self.peek()
        {
            let call_follows = matches!(self.t.get(self.i + 1), Some(Tok::LParen));
            if !KEYWORDS.contains(&name.to_lowercase().as_str())
                && constant(name).is_none()
                && !(is_function(name) && call_follows)
                && let Some(u) = units::find(name)
            {
                self.i += 1;
                return Ok(Value::Qty(n, u));
            }
        }
        Ok(v)
    }
}

fn is_function(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "sqrt"
            | "cbrt"
            | "abs"
            | "round"
            | "floor"
            | "ceil"
            | "trunc"
            | "sin"
            | "cos"
            | "tan"
            | "asin"
            | "acos"
            | "atan"
            | "sinh"
            | "cosh"
            | "tanh"
            | "ln"
            | "log"
            | "log2"
            | "exp"
            | "min"
            | "max"
            | "avg"
            | "sum"
            | "gcd"
            | "lcm"
    )
}

fn num_arg(args: &[Value], i: usize) -> R<Number> {
    match args.get(i) {
        Some(Value::Num(n)) => Ok(*n),
        Some(Value::Qty(n, u)) if u.dim == Dim::Angle => convert(*n, u, units::find("rad").expect("rad")),
        Some(_) => Err(CalcError::Domain("not possible with a date or quantity".into())),
        None => Err(CalcError::Syntax("a number is missing".into())),
    }
}

fn call(name: &str, args: &[Value]) -> R<Value> {
    let x = || num_arg(args, 0);
    // NaN and infinity are turned into messages at the end of `evaluate`.
    let f = |g: fn(f64) -> f64| -> R<Value> { Ok(Value::Num(Number::from_f64(g(x()?.to_f64())))) };
    let dec = |n: Number| match n {
        Number::D(d) => Some(d),
        _ => None,
    };
    Ok(Value::Num(match name {
        "sqrt" => {
            let v = x()?;
            if v.to_f64() < 0.0 {
                return Err(CalcError::Domain("the square root of a negative number is not real".into()));
            }
            dec(v).and_then(|d| d.sqrt()).map(|d| Number::D(d.normalize())).unwrap_or(Number::from_f64(v.to_f64().sqrt()))
        }
        "cbrt" => return f(f64::cbrt),
        "abs" => match x()? {
            Number::D(d) => Number::D(d.abs()),
            Number::F(v) => Number::F(v.abs()),
        },
        "round" | "floor" | "ceil" | "trunc" => {
            let dp = args.get(1).map(|_| num_arg(args, 1)).transpose()?.map(|n| n.to_f64() as u32).unwrap_or(0);
            match x()? {
                Number::D(d) => Number::D(match name {
                    "round" => d.round_dp_with_strategy(dp, RoundingStrategy::MidpointAwayFromZero),
                    "floor" => d.floor(),
                    "ceil" => d.ceil(),
                    _ => d.trunc(),
                }),
                Number::F(v) => Number::F(match name {
                    "round" => v.round(),
                    "floor" => v.floor(),
                    "ceil" => v.ceil(),
                    _ => v.trunc(),
                }),
            }
        }
        "sin" => return f(f64::sin),
        "cos" => return f(f64::cos),
        // The floating-point cosine of 90° is not quite zero; the tangent would be a huge meaningless number.
        "tan" => return f(|v| if v.cos().abs() < 1e-15 { f64::NAN } else { v.tan() }),
        "asin" => return f(f64::asin),
        "acos" => return f(f64::acos),
        "atan" => return f(f64::atan),
        "sinh" => return f(f64::sinh),
        "cosh" => return f(f64::cosh),
        "tanh" => return f(f64::tanh),
        "exp" => return f(f64::exp),
        "ln" | "log" | "log2" => {
            let v = x()?.to_f64();
            if v <= 0.0 {
                return Err(CalcError::Domain("logarithms need a positive number".into()));
            }
            Number::from_f64(match name {
                "ln" => v.ln(),
                "log" => v.log10(),
                _ => v.log2(),
            })
        }
        "min" | "max" | "sum" | "avg" => {
            let ns: Vec<Number> = (0..args.len()).map(|i| num_arg(args, i)).collect::<R<_>>()?;
            if ns.is_empty() {
                return Err(CalcError::Syntax("a number is missing".into()));
            }
            match name {
                "min" => *ns.iter().min_by(|a, b| a.to_f64().total_cmp(&b.to_f64())).expect("non-empty"),
                "max" => *ns.iter().max_by(|a, b| a.to_f64().total_cmp(&b.to_f64())).expect("non-empty"),
                _ => {
                    let s = ns.iter().fold(Number::D(Decimal::ZERO), |a, b| a.plus(*b));
                    if name == "sum" { s } else { s.divide(Number::int(ns.len() as i128))? }
                }
            }
        }
        "gcd" | "lcm" => {
            let (a, b) = (num_arg(args, 0)?.as_int()?.abs(), num_arg(args, 1)?.as_int()?.abs());
            let g = {
                let (mut a, mut b) = (a, b);
                while b != 0 {
                    (a, b) = (b, a % b);
                }
                a
            };
            Number::int(if name == "gcd" {
                g
            } else if g == 0 {
                0
            } else {
                (a / g).checked_mul(b).ok_or_else(too_large)?
            })
        }
        _ => return Err(CalcError::UnknownName(name.into())),
    }))
}

fn int_op(l: &Value, r: &Value, f: impl Fn(i128, i128) -> R<i128>) -> R<Value> {
    match (l, r) {
        (Value::Num(a), Value::Num(b)) => Ok(Value::Num(Number::int(f(a.as_int()?, b.as_int()?)?))),
        _ => Err(CalcError::Domain("a whole number is needed".into())),
    }
}

fn add_values(l: Value, r: Value, plus: bool) -> R<Value> {
    let op = |a: Number, b: Number| if plus { a.plus(b) } else { a.minus(b) };
    Ok(match (l, r) {
        (Value::Num(a), Value::Num(b)) => Value::Num(op(a, b)),
        (Value::Qty(a, ua), Value::Qty(b, ub)) => Value::Qty(op(a, convert(b, ub, ua)?), ua),
        (Value::Date(j, c), Value::Qty(n, u)) if u.dim == Dim::Time => {
            // Far outside the range of dates, but safe to multiply.
            let limit = |v: i128| v.clamp(-1 << 40, 1 << 40) * if plus { 1 } else { -1 };
            match u.symbol {
                "month" => add_months(j, c, limit(n.as_int()?))?,
                "yr" => add_months(j, c, 12 * limit(n.as_int()?))?,
                _ => add_days(j, c, limit(convert(n, u, units::find("d").expect("day"))?.to_f64().floor() as i128))?,
            }
        }
        (Value::Date(j, c), Value::Num(n)) => add_days(j, c, n.as_int()?.clamp(-1 << 40, 1 << 40) * if plus { 1 } else { -1 })?,
        (Value::Date(a, _), Value::Date(b, _)) if !plus => Value::Qty(Number::int((a - b) as i128), units::find("d").expect("day")),
        (Value::Num(_), Value::Qty(..)) | (Value::Qty(..), Value::Num(_)) => return Err(CalcError::Units("a number and a quantity cannot be added".into())),
        _ => return Err(CalcError::Domain("not possible with a date or quantity".into())),
    })
}

fn mul_values(l: Value, r: Value, op: &str) -> R<Value> {
    let apply = |a: Number, b: Number| -> R<Number> {
        match op {
            "*" => Ok(a.times(b)),
            "/" => a.divide(b),
            _ => a.modulo(b),
        }
    };
    Ok(match (l, r) {
        (Value::Num(a), Value::Num(b)) => Value::Num(apply(a, b)?),
        (Value::Qty(a, u), Value::Num(b)) => Value::Qty(apply(a, b)?, u),
        (Value::Num(a), Value::Qty(b, u)) if op == "*" => Value::Qty(a.times(b), u),
        (Value::Qty(a, ua), Value::Qty(b, ub)) if op == "/" && ua.dim == ub.dim => Value::Num(a.divide(convert(b, ub, ua)?)?),
        // speed = length / time
        (Value::Qty(a, ua), Value::Qty(b, ub)) if op == "/" && ua.dim == Dim::Length && ub.dim == Dim::Time => {
            let m = convert(a, ua, units::find("m").expect("m"))?;
            let s = convert(b, ub, units::find("s").expect("s"))?;
            Value::Qty(m.divide(s)?, units::find("m/s").expect("m/s"))
        }
        (Value::Date(..), _) | (_, Value::Date(..)) => return Err(CalcError::Domain("not possible with a date or quantity".into())),
        _ => return Err(CalcError::Units("these units do not go together".into())),
    })
}

fn format_base(v: &Value, radix: u32) -> R<Value> {
    let Value::Num(n) = v else { return Err(CalcError::Domain("a whole number is needed".into())) };
    let i = n.as_int()?;
    let neg = i < 0;
    let u = i.unsigned_abs();
    let (prefix, digits) = match radix {
        16 => ("0x", format!("{u:X}")),
        2 => ("0b", format!("{u:b}")),
        8 => ("0o", format!("{u:o}")),
        _ => ("", u.to_string()),
    };
    // Group binary by 4 and hex by 4 for readability.
    let grouped = if matches!(radix, 2 | 16) && digits.len() > 4 {
        let chars: Vec<char> = digits.chars().collect();
        let first = chars.len() % 4;
        let mut s = String::new();
        for (k, c) in chars.iter().enumerate() {
            if k > 0 && (k + 4 - first).is_multiple_of(4) {
                s.push('_');
            }
            s.push(*c);
        }
        s
    } else {
        digits
    };
    Ok(Value::Text(format!("{}{prefix}{grouped}", if neg { "-" } else { "" })))
}

/// Evaluates one line of input.
pub fn evaluate(input: &str) -> Result<Value, CalcError> {
    let v = evaluate_line(input)?;
    match v {
        Value::Num(Number::F(f)) | Value::Qty(Number::F(f), _) if f.is_nan() => Err(CalcError::Domain("not defined here".into())),
        Value::Num(Number::F(f)) | Value::Qty(Number::F(f), _) if f.is_infinite() => Err(too_large()),
        v => Ok(v),
    }
}

fn evaluate_line(input: &str) -> Result<Value, CalcError> {
    let src = normalize(input.trim());
    let src = src.trim_end_matches('=').trim();
    if src.is_empty() {
        return Err(CalcError::Syntax(UNFINISHED.into()));
    }
    let toks = lex(src)?;
    // "days between A and B"
    if let (Some(Tok::Ident(a)), Some(Tok::Ident(b))) = (toks.first(), toks.get(1))
        && a.eq_ignore_ascii_case("days")
        && b.eq_ignore_ascii_case("between")
    {
        let and = toks.iter().position(|t| matches!(t, Tok::Ident(s) if s.eq_ignore_ascii_case("and"))).ok_or_else(|| CalcError::Syntax(UNFINISHED.into()))?;
        let mut p1 = P::new(toks[2..and].to_vec());
        let mut p2 = P::new(toks[and + 1..].to_vec());
        return match (p1.expr()?, p2.expr()?) {
            (Value::Date(x, _), Value::Date(y, _)) => Ok(Value::Qty(Number::int((y - x).abs() as i128), units::find("d").expect("day"))),
            _ => Err(CalcError::Syntax("a date is needed".into())),
        };
    }
    let mut p = P::new(toks);
    let v = p.expr()?;
    if p.at_keyword() {
        p.i += 1;
        let target = match p.next() {
            Some(Tok::Ident(s)) => s,
            Some(t) => return Err(CalcError::Syntax(format!("unexpected: {}", t.text()))),
            None => return Err(CalcError::Syntax(UNFINISHED.into())),
        };
        let lower = target.to_lowercase();
        if let Some(t) = p.peek() {
            return Err(CalcError::Syntax(format!("unexpected: {}", t.text())));
        }
        return match lower.as_str() {
            "hex" | "hexadecimal" => format_base(&v, 16),
            "bin" | "binary" => format_base(&v, 2),
            "oct" | "octal" => format_base(&v, 8),
            "dec" | "decimal" => format_base(&v, 10).map(|_| v.clone()).and_then(|v| match v {
                Value::Num(n) => Ok(Value::Num(n)),
                _ => Err(CalcError::Domain("a whole number is needed".into())),
            }),
            "jalali" | "persian" | "shamsi" | "solar" | "شمسی" => as_calendar(v, Calendar::Jalali),
            "gregorian" | "miladi" | "میلادی" => as_calendar(v, Calendar::Gregorian),
            "hijri" | "islamic" | "qamari" | "قمری" => as_calendar(v, Calendar::Islamic),
            _ => {
                let u = units::find(&target).ok_or(CalcError::UnknownName(target.clone()))?;
                match v {
                    Value::Qty(n, from) => Ok(Value::Qty(convert(n, from, u)?, u)),
                    Value::Num(n) => Ok(Value::Qty(n, u)),
                    _ => Err(CalcError::Domain("not possible with a date or quantity".into())),
                }
            }
        };
    }
    if let Some(t) = p.peek() {
        return Err(CalcError::Syntax(format!("unexpected: {}", t.text())));
    }
    Ok(v)
}

fn as_calendar(v: Value, c: Calendar) -> R<Value> {
    match v {
        Value::Date(j, _) => Ok(Value::Date(j, c)),
        _ => Err(CalcError::Syntax("a date is needed".into())),
    }
}

// ---- formatting ---------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default)]
pub struct Format {
    pub persian_digits: bool,
    pub group_thousands: bool,
    pub persian_names: bool,
}

fn group(int: &str, sep: char) -> String {
    let (sign, digits) = int.strip_prefix('-').map(|d| ("-", d)).unwrap_or(("", int));
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(sep);
        }
        out.push(c);
    }
    format!("{sign}{out}")
}

pub fn format_number(n: Number, f: Format) -> String {
    let s = match n {
        Number::D(d) => {
            // 20 decimals for display: hides 28th-digit residue like 1/3*3 = 0.999…9.
            let d = d.round_dp(20).normalize();
            let s = d.to_string();
            if f.group_thousands {
                let (i, frac) = s.split_once('.').map(|(a, b)| (a.to_string(), Some(b.to_string()))).unwrap_or((s.clone(), None));
                let g = group(&i, if f.persian_digits { '٬' } else { ',' });
                match frac {
                    Some(fr) => format!("{g}.{fr}"),
                    None => g,
                }
            } else {
                s
            }
        }
        Number::F(v) => {
            if v.is_nan() {
                "NaN".into()
            } else if v.is_infinite() {
                if v > 0.0 { "∞".into() } else { "-∞".into() }
            } else if v.abs() >= 1e21 || (v != 0.0 && v.abs() < 1e-9) {
                format!("{v:.10e}").replace("e", "×10^").replace(".0000000000×", "×")
            } else {
                let s = format!("{v:.12}");
                s.trim_end_matches('0').trim_end_matches('.').to_string()
            }
        }
    };
    if f.persian_digits {
        s.chars()
            .map(|c| {
                if c.is_ascii_digit() {
                    char::from_u32('۰' as u32 + (c as u32 - '0' as u32)).unwrap_or(c)
                } else if c == '.' {
                    '٫'
                } else {
                    c
                }
            })
            .collect()
    } else {
        s
    }
}

/// A plain number with every digit it has (to go on calculating with it: 1/3 → ×3 gives 1 again).
pub fn all_digits(n: Number) -> String {
    match n {
        Number::D(d) => d.normalize().to_string(),
        Number::F(v) => format!("{v:e}"),
    }
}

pub fn format_value(v: &Value, f: Format) -> String {
    match v {
        Value::Num(n) => format_number(*n, f),
        Value::Qty(n, u) => format!("{} {}", format_number(Number::from_f64_round(*n), f), u.symbol),
        Value::Text(t) => t.clone(),
        Value::Date(j, c) => {
            let d = cal::from_jdn(*c, *j);
            let lang = if f.persian_names { cal::Lang::Fa } else { cal::Lang::En };
            let wd = cal::weekday_name(cal::weekday(*j), lang, false);
            let mn = cal::month_name(*c, d.month, lang);
            let digits = |s: String| {
                if f.persian_digits {
                    format_number(Number::D(Decimal::ZERO), f).replace('۰', "")
                        + &s.chars()
                            .map(|c| if c.is_ascii_digit() { char::from_u32('۰' as u32 + (c as u32 - '0' as u32)).unwrap_or(c) } else { c })
                            .collect::<String>()
                } else {
                    s
                }
            };
            let iso = match c {
                Calendar::Gregorian => format!("{}-{:02}-{:02}", d.year, d.month, d.day),
                _ => format!("{}/{:02}/{:02}", d.year, d.month, d.day),
            };
            let suffix = match (*c == Calendar::Islamic, f.persian_names) {
                (true, true) => " قمری",
                (true, false) => " AH",
                _ => "",
            };
            let comma = if f.persian_names { "،" } else { "," };
            format!("{} ({wd}{comma} {} {mn} {}){suffix}", digits(iso), digits(d.day.to_string()), digits(d.year.to_string()))
        }
    }
}

impl Number {
    /// Rounds unit-conversion noise (e.g. 0.30000000000000004) for display.
    fn from_f64_round(n: Number) -> Number {
        let small = n.to_f64().abs() < 0.01;
        match n {
            // Ten decimals would show 1 nm as 0 km.
            Number::D(d) if small => Number::D(d.round_sf(10).unwrap_or(d).normalize()),
            Number::D(d) => Number::D(d.round_dp(10).normalize()),
            Number::F(v) if small || v.abs() > 1e15 => Number::F(v),
            Number::F(v) => Number::from_f64((v * 1e10).round() / 1e10),
        }
    }
}

#[cfg(test)]
mod tests;
