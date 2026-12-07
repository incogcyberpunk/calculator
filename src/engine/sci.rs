//! Scientific-mode evaluation.

use rust_decimal::prelude::*;

use super::num::Num;
use super::parser::{BinOp, Const, Expr, Func};
use super::{Angle, CalcError, CalcResult, Ctx, Value};

fn pi() -> Decimal {
    Decimal::from_i128_with_scale(31_415_926_535_897_932_384_626_433_833, 28)
}

fn e() -> Decimal {
    Decimal::from_i128_with_scale(27_182_818_284_590_452_353_602_874_714, 28)
}

pub fn eval_top(expr: &Expr, ctx: &Ctx) -> CalcResult<Num> {
    eval(expr, ctx).map(Num::finish)
}

pub fn eval(expr: &Expr, ctx: &Ctx) -> CalcResult<Num> {
    Ok(match expr {
        Expr::Lit(s, 10) => Num::parse_literal(s)?,
        Expr::Lit(..) => return Err(CalcError::Invalid),
        Expr::Const(Const::Pi) => Num::Dec(pi()),
        Expr::Const(Const::E) => Num::Dec(e()),
        Expr::Const(Const::Ans) => real(ctx.ans.as_ref(), ctx),
        Expr::Const(Const::Carry) => real(ctx.carry.as_ref().map(|(_, v)| v), ctx),
        Expr::Neg(e) => eval(e, ctx)?.neg(),
        Expr::Not(_) => return Err(CalcError::Invalid),
        Expr::Percent(e) => eval(e, ctx)?.percent()?,
        Expr::Fact(e) => eval(e, ctx)?.factorial()?,
        Expr::Func(f, e) => func(*f, eval(e, ctx)?, ctx.angle)?,
        Expr::Bin(op, a, b) => {
            let x = eval(a, ctx)?;
            // GNOME's percent rule: `a + b%` adds b percent of a.
            if let (BinOp::Add | BinOp::Sub, Expr::Percent(p)) = (op, &**b) {
                let share = x.mul(eval(p, ctx)?.percent()?)?;
                return if *op == BinOp::Add { x.add(share) } else { x.sub(share) };
            }
            let y = eval(b, ctx)?;
            match op {
                BinOp::Add => x.add(y)?,
                BinOp::Sub => x.sub(y)?,
                BinOp::Mul => x.mul(y)?,
                BinOp::Div => x.div(y)?,
                BinOp::Mod => x.modulo(y)?,
                BinOp::Pow => x.pow(y)?,
                _ => return Err(CalcError::Invalid),
            }
        }
    })
}

/// A previous result as a real number. Programmer results are read through
/// the current word size; nothing yet is 0.
fn real(v: Option<&Value>, ctx: &Ctx) -> Num {
    match v {
        Some(Value::Real(n)) => *n,
        Some(Value::Int(bits)) => {
            let i = super::prog::signed_value(*bits, ctx.word);
            Num::Dec(Decimal::from_i128_with_scale(i, 0))
        }
        None => Num::zero(),
    }
}

fn func(f: Func, x: Num, angle: Angle) -> CalcResult<Num> {
    let v = x.to_f64();
    let to_angle = |r: f64| match angle {
        Angle::Deg => r.to_degrees(),
        Angle::Rad => r,
    };
    let y = match f {
        Func::Sin | Func::Cos | Func::Tan => {
            let (rad, deg) = to_radians(x, angle);
            if f == Func::Tan && deg.is_some_and(|d| (d - 90.0) % 180.0 == 0.0) {
                return Err(CalcError::Domain);
            }
            let y = match f {
                Func::Sin => rad.sin(),
                Func::Cos => rad.cos(),
                _ => rad.tan(),
            };
            // sin 180° is 1.2e-16 in f64; it is 0.
            if y.abs() < 1e-15 && rad.abs() > 1e-3 { 0.0 } else { y }
        }
        Func::Asin | Func::Acos => {
            if !(-1.0..=1.0).contains(&v) {
                return Err(CalcError::Domain);
            }
            to_angle(if f == Func::Asin { v.asin() } else { v.acos() })
        }
        Func::Atan => to_angle(v.atan()),
        Func::Sinh => v.sinh(),
        Func::Cosh => v.cosh(),
        Func::Tanh => v.tanh(),
        Func::Asinh => v.asinh(),
        Func::Acosh => {
            if v < 1.0 {
                return Err(CalcError::Domain);
            }
            v.acosh()
        }
        Func::Atanh => {
            if v.abs() >= 1.0 {
                return Err(CalcError::Domain);
            }
            v.atanh()
        }
        Func::Ln | Func::Log => {
            if v <= 0.0 {
                return Err(CalcError::Domain);
            }
            if f == Func::Ln { v.ln() } else { v.log10() }
        }
        Func::Exp => v.exp(),
        Func::Abs => return Ok(x.abs()),
        Func::Sqrt => {
            if x.is_negative() {
                return Err(CalcError::Domain);
            }
            v.sqrt()
        }
        Func::Cbrt => v.cbrt(),
    };
    Num::from_f64(y)
}

/// The angle in radians, and in degree mode the reduced angle in degrees.
/// Degrees are reduced modulo 360 exactly before converting, so `sin(3600030)`
/// is as accurate as `sin(30)`.
fn to_radians(x: Num, angle: Angle) -> (f64, Option<f64>) {
    match angle {
        Angle::Rad => (x.to_f64(), None),
        Angle::Deg => {
            let reduced = match x {
                Num::Dec(d) => d.checked_rem(Decimal::from(360)).map(|r| r.to_f64().unwrap_or(f64::NAN)),
                Num::Float(_) => None,
            }
            .unwrap_or_else(|| x.to_f64() % 360.0);
            (reduced.to_radians(), Some(reduced))
        }
    }
}
