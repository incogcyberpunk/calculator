//! Values to text.
//!
//! [`display`] is for reading: thousands grouped, a true minus sign, and
//! `×10ⁿ` for very large or small numbers. [`raw`] is for putting a value back
//! into the input: no grouping, ASCII minus, `E` exponent, so the lexer reads
//! it as a single number.

use super::{Base, Num, Word, prog};

/// Significant digits shown for exact decimals and for f64 values.
const DEC_DIGITS: u32 = 16;
const FLOAT_DIGITS: usize = 15;

/// Plain notation for exponents in this range, scientific outside it.
const MAX_EXP: i32 = 15;
const MIN_EXP: i32 = -9;

/// A number as sign, significant digits and exponent: −1.25 is
/// `(true, "125", 0)`, 0.003 is `(false, "3", -3)`.
#[derive(Debug, PartialEq)]
struct Parts {
    neg: bool,
    digits: String,
    exp: i32,
}

fn parts(n: Num) -> Parts {
    let (neg, mut digits, exp) = match n {
        Num::Dec(d) => {
            if d.is_zero() {
                return Parts { neg: false, digits: "0".into(), exp: 0 };
            }
            let d = d.round_sf(DEC_DIGITS).unwrap_or(d).normalize();
            let digits = d.mantissa().unsigned_abs().to_string();
            let exp = digits.len() as i32 - 1 - d.scale() as i32;
            (d.is_sign_negative(), digits, exp)
        }
        Num::Float(f) => {
            if f == 0.0 {
                return Parts { neg: false, digits: "0".into(), exp: 0 };
            }
            let s = format!("{:.*e}", FLOAT_DIGITS - 1, f.abs());
            let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
            (f < 0.0, m.replace('.', ""), e.parse().unwrap_or(0))
        }
    };
    while digits.len() > 1 && digits.ends_with('0') {
        digits.pop();
    }
    Parts { neg, digits, exp }
}

/// The value for reading, like `1,234.5`, `−0.25` or `6.022×10²³`.
pub fn display(n: Num) -> String {
    let p = parts(n);
    let sign = if p.neg { "−" } else { "" };
    if p.exp > MAX_EXP || p.exp < MIN_EXP {
        format!("{sign}{}×10{}", mantissa(&p.digits), superscript(p.exp))
    } else {
        let (int, frac) = fixed(&p);
        let int = group(&int, 3, ',');
        if frac.is_empty() { format!("{sign}{int}") } else { format!("{sign}{int}.{frac}") }
    }
}

/// The value for the input line, like `1234.5`, `-0.25` or `6.022E23`.
pub fn raw(n: Num) -> String {
    let p = parts(n);
    let sign = if p.neg { "-" } else { "" };
    if p.exp > MAX_EXP || p.exp < MIN_EXP {
        format!("{sign}{}E{}", mantissa(&p.digits), p.exp)
    } else {
        let (int, frac) = fixed(&p);
        if frac.is_empty() { format!("{sign}{int}") } else { format!("{sign}{int}.{frac}") }
    }
}

fn mantissa(digits: &str) -> String {
    if digits.len() == 1 { digits.into() } else { format!("{}.{}", &digits[..1], &digits[1..]) }
}

fn fixed(p: &Parts) -> (String, String) {
    if p.exp >= 0 {
        let int_len = p.exp as usize + 1;
        if p.digits.len() <= int_len {
            (format!("{}{}", p.digits, "0".repeat(int_len - p.digits.len())), String::new())
        } else {
            (p.digits[..int_len].into(), p.digits[int_len..].into())
        }
    } else {
        ("0".into(), format!("{}{}", "0".repeat((-p.exp - 1) as usize), p.digits))
    }
}

/// Insert `sep` every `size` digits from the right.
pub fn group(digits: &str, size: usize, sep: char) -> String {
    let n = digits.chars().count();
    let mut out = String::with_capacity(n + n / size);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (n - i) % size == 0 {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

pub fn superscript(n: i32) -> String {
    n.to_string()
        .chars()
        .map(|c| match c {
            '-' => '⁻',
            '0' => '⁰',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            '4' => '⁴',
            '5' => '⁵',
            '6' => '⁶',
            '7' => '⁷',
            '8' => '⁸',
            '9' => '⁹',
            c => c,
        })
        .collect()
}

/// A programmer-mode value in one base. Decimal follows signedness; the other
/// bases show the bit pattern. `grouped` adds separators: commas in decimal,
/// a space every 4 digits in hex and binary, every 3 in octal.
pub fn int(bits: u64, base: Base, word: Word, grouped: bool) -> String {
    let bits = bits & prog::mask(word.bits);
    match base {
        Base::Dec => {
            let v = prog::signed_value(bits, word);
            let digits = v.unsigned_abs().to_string();
            let body = if grouped { group(&digits, 3, ',') } else { digits };
            if v < 0 { format!("{}{body}", if grouped { "−" } else { "-" }) } else { body }
        }
        Base::Hex => {
            let s = format!("{bits:X}");
            if grouped { group(&s, 4, ' ') } else { s }
        }
        Base::Oct => {
            let s = format!("{bits:o}");
            if grouped { group(&s, 3, ' ') } else { s }
        }
        Base::Bin => {
            let s = format!("{bits:b}");
            if grouped { group(&s, 4, ' ') } else { s }
        }
    }
}
