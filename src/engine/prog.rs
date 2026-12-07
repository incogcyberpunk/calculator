//! Programmer-mode evaluation: integers of a fixed word size.
//!
//! Every value is a bit pattern masked to the word size. Arithmetic reads it as
//! signed (two's complement) or unsigned, computes in i128, and wraps the
//! result back into the word, the way C integer types do.

use rust_decimal::prelude::*;

use super::parser::{BinOp, Const, Expr, Func};
use super::{CalcError, CalcResult, Ctx, Num, Value, Word};

pub fn mask(bits: u32) -> u64 {
    if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 }
}

/// The bit pattern read as a number, honouring signedness.
pub fn signed_value(v: u64, w: Word) -> i128 {
    let v = v & mask(w.bits);
    if w.signed && (v >> (w.bits - 1)) & 1 == 1 {
        v as i128 - (1i128 << w.bits)
    } else {
        v as i128
    }
}

/// Wrap any integer into the word, two's complement.
pub fn wrap(i: i128, w: Word) -> u64 {
    (i as u64) & mask(w.bits)
}

/// A real number truncated toward zero into the word: 3.7 becomes 3, −3.7
/// becomes −3. Returns whether anything was cut off.
pub fn from_real(n: Num, w: Word) -> (u64, bool) {
    match n {
        Num::Dec(d) => {
            let t = d.trunc();
            let cut = t != d;
            match t.to_i128() {
                Some(i) => (wrap(i, w), cut),
                None => (0, true),
            }
        }
        Num::Float(f) => {
            let t = f.trunc();
            if t.is_finite() && t.abs() < 1.7e38 {
                (wrap(t as i128, w), t != f)
            } else {
                (0, true)
            }
        }
    }
}

pub fn eval_top(expr: &Expr, ctx: &Ctx) -> CalcResult<u64> {
    eval(expr, ctx).map(|i| wrap(i, ctx.word))
}

/// Evaluates to the signed reading of the wrapped result at every step.
fn eval(expr: &Expr, ctx: &Ctx) -> CalcResult<i128> {
    let w = ctx.word;
    let norm = |i: i128| signed_value(wrap(i, w), w);
    Ok(match expr {
        Expr::Lit(digits, radix) => {
            let v = u128::from_str_radix(digits, *radix).map_err(|_| CalcError::TooLarge)?;
            if v > mask(w.bits) as u128 {
                return Err(CalcError::TooLarge);
            }
            signed_value(v as u64, w)
        }
        Expr::Const(Const::Ans) => previous(ctx.ans.as_ref(), w),
        Expr::Const(Const::Carry) => previous(ctx.carry.as_ref().map(|(_, v)| v), w),
        Expr::Const(Const::Pi) => return Err(CalcError::Unknown("π".into())),
        Expr::Const(Const::E) => return Err(CalcError::Unknown("e".into())),
        Expr::Neg(e) => norm(eval(e, ctx)?.wrapping_neg()),
        Expr::Not(e) => signed_value(!wrap(eval(e, ctx)?, w) & mask(w.bits), w),
        Expr::Percent(_) => return Err(CalcError::Invalid),
        Expr::Fact(e) => {
            let n = eval(e, ctx)?;
            if n < 0 {
                return Err(CalcError::Domain);
            }
            let mut acc: u128 = 1;
            for k in 2..=n as u128 {
                acc = acc.checked_mul(k).filter(|a| *a <= mask(w.bits) as u128).ok_or(CalcError::TooLarge)?;
            }
            norm(acc as i128)
        }
        Expr::Func(Func::Abs, e) => norm(eval(e, ctx)?.abs()),
        Expr::Func(..) => return Err(CalcError::Invalid),
        Expr::Bin(op, a, b) => {
            let x = eval(a, ctx)?;
            let y = eval(b, ctx)?;
            let (ux, uy) = (wrap(x, w), wrap(y, w));
            match op {
                BinOp::Add => norm(x.wrapping_add(y)),
                BinOp::Sub => norm(x.wrapping_sub(y)),
                BinOp::Mul => norm(x.wrapping_mul(y)),
                BinOp::Div => {
                    if y == 0 {
                        return Err(CalcError::DivideByZero);
                    }
                    norm(x / y)
                }
                BinOp::Mod => {
                    if y == 0 {
                        return Err(CalcError::DivideByZero);
                    }
                    norm(x % y)
                }
                BinOp::Pow => {
                    if y < 0 {
                        return Err(CalcError::Domain);
                    }
                    let mut acc: i128 = 1;
                    let mut base = x;
                    let mut e = y as u128;
                    while e > 0 {
                        if e & 1 == 1 {
                            acc = norm(acc.wrapping_mul(base));
                        }
                        base = norm(base.wrapping_mul(base));
                        e >>= 1;
                    }
                    acc
                }
                BinOp::And => signed_value(ux & uy, w),
                BinOp::Or => signed_value(ux | uy, w),
                BinOp::Xor => signed_value(ux ^ uy, w),
                BinOp::Shl | BinOp::Shr => {
                    if y < 0 {
                        return Err(CalcError::Domain);
                    }
                    let n = y.min(128) as u32;
                    if *op == BinOp::Shl {
                        if n >= w.bits { 0 } else { signed_value(ux << n, w) }
                    } else if w.signed {
                        // Arithmetic shift keeps the sign.
                        x >> n.min(127)
                    } else if n >= w.bits {
                        0
                    } else {
                        (ux >> n) as i128
                    }
                }
            }
        }
    })
}

fn previous(v: Option<&Value>, w: Word) -> i128 {
    match v {
        Some(Value::Int(bits)) => signed_value(*bits, w),
        Some(Value::Real(n)) => signed_value(from_real(*n, w).0, w),
        None => 0,
    }
}
