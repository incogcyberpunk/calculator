//! Numbers for scientific mode: exact decimal where it fits, f64 where not.
//!
//! `+ − × ÷ mod %` and integer powers stay in [`Decimal`] (28 significant
//! digits), so `0.1 + 0.2 − 0.3` is exactly 0. Functions such as `sin` compute
//! in f64, and their results are tidied back to decimal when the f64 value is
//! within rounding error of a short decimal (`sin 30°` is 0.5, not
//! 0.49999999999999994). Results beyond decimal range, past about 7.9×10²⁸ or
//! below 10⁻¹², stay f64.

use rust_decimal::prelude::*;

use super::{CalcError, CalcResult};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Num {
    Dec(Decimal),
    Float(f64),
}

/// Decimal results smaller than this are computed in f64 instead, because a
/// decimal with only 28 places keeps too few significant digits down there.
const SMALL: Decimal = Decimal::from_parts(1, 0, 0, false, 12);

/// Significant digits a tidied f64 is rounded to.
const FLOAT_DIGITS: usize = 15;

/// A tidied f64 with this many significant digits or fewer is taken to be an
/// exact decimal that rounding error obscured.
const SHORT: usize = 12;

impl Num {
    pub fn zero() -> Num {
        Num::Dec(Decimal::ZERO)
    }

    pub fn from_int(n: i64) -> Num {
        Num::Dec(Decimal::from(n))
    }

    /// Parse a scientific literal such as `12`, `0.5` or `2.5E-3`.
    pub fn parse_literal(s: &str) -> CalcResult<Num> {
        let dec = if s.contains('E') {
            Decimal::from_scientific(s).ok()
        } else {
            Decimal::from_str_exact(s).ok()
        };
        match dec {
            Some(d) if d.is_zero() || d.abs() >= SMALL => Ok(Num::Dec(d)),
            _ => Num::from_f64(s.parse().map_err(|_| CalcError::Invalid)?),
        }
    }

    pub fn to_f64(self) -> f64 {
        match self {
            Num::Dec(d) => d.to_f64().unwrap_or(f64::NAN),
            Num::Float(f) => f,
        }
    }

    pub fn is_zero(self) -> bool {
        match self {
            Num::Dec(d) => d.is_zero(),
            Num::Float(f) => f == 0.0,
        }
    }

    pub fn is_negative(self) -> bool {
        match self {
            Num::Dec(d) => d.is_sign_negative() && !d.is_zero(),
            Num::Float(f) => f < 0.0,
        }
    }

    /// The value as an integer, if it is one.
    pub fn as_integer(self) -> Option<i128> {
        match self {
            Num::Dec(d) if d.is_integer() => d.to_i128(),
            Num::Float(f) if f.fract() == 0.0 && f.abs() < 1.7e38 => Some(f as i128),
            _ => None,
        }
    }

    /// Wrap an f64 result: NaN is a domain error, infinity is too large, and a
    /// value within rounding error of a short decimal becomes that decimal.
    pub fn from_f64(x: f64) -> CalcResult<Num> {
        if x.is_nan() {
            return Err(CalcError::Domain);
        }
        if x.is_infinite() {
            return Err(CalcError::TooLarge);
        }
        Ok(tidy(x))
    }

    pub fn neg(self) -> Num {
        match self {
            Num::Dec(d) => Num::Dec(-d),
            Num::Float(f) => Num::Float(-f),
        }
    }

    pub fn abs(self) -> Num {
        match self {
            Num::Dec(d) => Num::Dec(d.abs()),
            Num::Float(f) => Num::Float(f.abs()),
        }
    }

    pub fn add(self, o: Num) -> CalcResult<Num> {
        if let (Num::Dec(a), Num::Dec(b)) = (self, o)
            && let Some(r) = a.checked_add(b)
        {
            return Ok(Num::Dec(r));
        }
        Num::from_f64(self.to_f64() + o.to_f64())
    }

    pub fn sub(self, o: Num) -> CalcResult<Num> {
        self.add(o.neg())
    }

    pub fn mul(self, o: Num) -> CalcResult<Num> {
        if let (Num::Dec(a), Num::Dec(b)) = (self, o)
            && let Some(r) = exact(a.checked_mul(b), a, b)
        {
            return Ok(Num::Dec(r));
        }
        Num::from_f64(self.to_f64() * o.to_f64())
    }

    pub fn div(self, o: Num) -> CalcResult<Num> {
        if o.is_zero() {
            return Err(CalcError::DivideByZero);
        }
        if let (Num::Dec(a), Num::Dec(b)) = (self, o)
            && let Some(r) = exact(a.checked_div(b), a, b)
        {
            return Ok(Num::Dec(r));
        }
        Num::from_f64(self.to_f64() / o.to_f64())
    }

    /// Floored modulo: the result takes the divisor's sign, so `−7 mod 3` is 2.
    pub fn modulo(self, o: Num) -> CalcResult<Num> {
        if o.is_zero() {
            return Err(CalcError::DivideByZero);
        }
        let r = match (self, o) {
            (Num::Dec(a), Num::Dec(b)) => match a.checked_rem(b) {
                Some(r) => Num::Dec(r),
                None => Num::from_f64(self.to_f64() % o.to_f64())?,
            },
            _ => Num::from_f64(self.to_f64() % o.to_f64())?,
        };
        if !r.is_zero() && r.is_negative() != o.is_negative() {
            r.add(o)
        } else {
            Ok(r)
        }
    }

    pub fn pow(self, o: Num) -> CalcResult<Num> {
        if self.is_zero() && o.is_negative() {
            return Err(CalcError::DivideByZero);
        }
        if let (Num::Dec(base), Some(n)) = (self, o.as_integer())
            && n.unsigned_abs() <= 4096
            && let Some(r) = int_pow(base, n.unsigned_abs())
        {
            if n >= 0 {
                return Ok(Num::Dec(r));
            }
            if let Some(inv) = exact(Decimal::ONE.checked_div(r), Decimal::ONE, r) {
                return Ok(Num::Dec(inv));
            }
        }
        let (b, e) = (self.to_f64(), o.to_f64());
        if b < 0.0 && e.fract() != 0.0 {
            return Err(CalcError::Domain);
        }
        Num::from_f64(b.powf(e))
    }

    pub fn percent(self) -> CalcResult<Num> {
        self.div(Num::from_int(100))
    }

    pub fn factorial(self) -> CalcResult<Num> {
        let n = self.as_integer().ok_or(CalcError::Domain)?;
        if n < 0 {
            return Err(CalcError::Domain);
        }
        if n > 170 {
            return Err(CalcError::TooLarge);
        }
        let mut acc = Decimal::ONE;
        for k in 2..=n {
            match acc.checked_mul(Decimal::from(k as i64)) {
                Some(v) => acc = v,
                None => {
                    let mut f = acc.to_f64().unwrap_or(f64::NAN);
                    for j in k..=n {
                        f *= j as f64;
                    }
                    return Num::from_f64(f);
                }
            }
        }
        Ok(Num::Dec(acc))
    }

    /// The final rounding applied to a whole expression's result. A decimal
    /// whose last few of 28 digits are division error (`1/3×3` is
    /// 0.999…9) is rounded to the short number it should be. Anything else
    /// keeps every digit, so continuing from `1/3` stays exact.
    pub fn finish(self) -> Num {
        match self {
            Num::Dec(d) => {
                let r = d.round_sf(25).unwrap_or(d).normalize();
                let digits = r.mantissa().unsigned_abs().to_string().trim_end_matches('0').len();
                Num::Dec(if digits <= 20 { r } else { d.normalize() })
            }
            Num::Float(f) => tidy(f),
        }
    }
}

/// Reject a decimal product or quotient that underflowed to zero or lost its
/// digits to the 28 decimal places limit.
fn exact(r: Option<Decimal>, a: Decimal, b: Decimal) -> Option<Decimal> {
    let r = r?;
    if r.is_zero() {
        return (a.is_zero() || b.is_zero()).then_some(r);
    }
    (r.abs() >= SMALL).then_some(r)
}

fn int_pow(base: Decimal, mut n: u128) -> Option<Decimal> {
    let mut acc = Decimal::ONE;
    let mut sq = base;
    while n > 0 {
        if n & 1 == 1 {
            acc = exact(acc.checked_mul(sq), acc, sq)?;
        }
        n >>= 1;
        if n > 0 {
            sq = exact(sq.checked_mul(sq), sq, sq)?;
        }
    }
    Some(acc)
}

/// Round an f64 to 15 significant digits; if that leaves a short decimal, use
/// it exactly. Otherwise keep the f64.
fn tidy(x: f64) -> Num {
    if x == 0.0 {
        return Num::zero();
    }
    let rounded = format!("{:.*e}", FLOAT_DIGITS - 1, x);
    let (mantissa, _) = rounded.split_once('e').unwrap_or((&rounded, "0"));
    let digits = mantissa
        .trim_start_matches('-')
        .replace('.', "")
        .trim_end_matches('0')
        .len();
    if digits <= SHORT
        && let Ok(d) = Decimal::from_scientific(&rounded)
        && (d.abs() >= SMALL)
    {
        return Num::Dec(d.normalize());
    }
    Num::Float(x)
}
