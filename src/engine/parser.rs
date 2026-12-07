//! Tokens to an expression tree, by Pratt parsing.
//!
//! Binding power, loosest first:
//!
//! | bp | operators |
//! |---|---|
//! | 4–11 | `|`, xor, `&`, `<<` `>>` (programmer mode, C order) |
//! | 12 | `+` `−` |
//! | 20 | `×` `÷` `mod` |
//! | 25 | implicit multiplication: `2π`, `2(3)`, so `1/2π` is `1/(2π)` |
//! | 30 | prefix `−`, `+`, `~` (so `−2^2` is `−4`) |
//! | 39 | a function's argument without parentheses: `√2π` is `√2·π` |
//! | 40 | `^` and superscripts, right associative (`2^3^2` is 512) |
//! | 50 | postfix `!` and `%` |
//!
//! A function followed by `(` takes exactly that group, so `sin(30)^2` is
//! `(sin 30)²`. Closing parentheses missing at the end are supplied, so
//! `sin(30` already evaluates while you type.

use super::lexer::Tok;
use super::{CalcError, CalcResult};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    And,
    Or,
    Xor,
    Shl,
    Shr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Const {
    Pi,
    E,
    Ans,
    /// The previous result carried into this expression; see [`super::Ctx::carry`].
    Carry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Func {
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
    Asinh,
    Acosh,
    Atanh,
    Ln,
    Log,
    Exp,
    Abs,
    Sqrt,
    Cbrt,
}

impl Func {
    fn from_name(name: &str) -> Option<Func> {
        Some(match name {
            "sin" => Func::Sin,
            "cos" => Func::Cos,
            "tan" => Func::Tan,
            "asin" | "arcsin" => Func::Asin,
            "acos" | "arccos" => Func::Acos,
            "atan" | "arctan" => Func::Atan,
            "sinh" => Func::Sinh,
            "cosh" => Func::Cosh,
            "tanh" => Func::Tanh,
            "asinh" => Func::Asinh,
            "acosh" => Func::Acosh,
            "atanh" => Func::Atanh,
            "ln" => Func::Ln,
            "log" | "lg" => Func::Log,
            "exp" => Func::Exp,
            "abs" => Func::Abs,
            "sqrt" => Func::Sqrt,
            "cbrt" => Func::Cbrt,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    /// Literal digits and their radix, as lexed.
    Lit(String, u32),
    Const(Const),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    Percent(Box<Expr>),
    Fact(Box<Expr>),
    Func(Func, Box<Expr>),
}

const PREFIX_BP: u8 = 30;
const ARG_BP: u8 = 39;
const POW_BP: u8 = 40;
const POSTFIX_BP: u8 = 50;
const IMPLICIT: (u8, u8) = (25, 26);

pub fn parse(tokens: &[Tok]) -> CalcResult<Expr> {
    if tokens.is_empty() {
        return Err(CalcError::Empty);
    }
    let mut p = Parser { t: tokens, pos: 0 };
    let e = p.expr(0)?;
    if p.pos < tokens.len() {
        return Err(CalcError::Invalid);
    }
    Ok(e)
}

struct Parser<'a> {
    t: &'a [Tok],
    pos: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.pos)
    }

    fn next(&mut self) -> Option<&Tok> {
        let t = self.t.get(self.pos);
        self.pos += 1;
        t
    }

    fn expr(&mut self, min: u8) -> CalcResult<Expr> {
        let mut lhs = self.prefix()?;
        loop {
            let Some(tok) = self.peek() else { break };
            match tok {
                Tok::Bang | Tok::Percent => {
                    if POSTFIX_BP < min {
                        break;
                    }
                    let tok = self.next().cloned();
                    lhs = match tok {
                        Some(Tok::Bang) => Expr::Fact(Box::new(lhs)),
                        _ => Expr::Percent(Box::new(lhs)),
                    };
                    continue;
                }
                Tok::Sup(s) => {
                    if POW_BP < min {
                        break;
                    }
                    let s = s.clone();
                    self.pos += 1;
                    let exp = match s.strip_prefix('-') {
                        Some(d) => Expr::Neg(Box::new(Expr::Lit(d.into(), 10))),
                        None => Expr::Lit(s, 10),
                    };
                    lhs = Expr::Bin(BinOp::Pow, Box::new(lhs), Box::new(exp));
                    continue;
                }
                _ => {}
            }

            let (op, lbp, rbp, implicit) = match tok {
                Tok::Or => (BinOp::Or, 4, 5, false),
                Tok::Xor => (BinOp::Xor, 6, 7, false),
                Tok::And => (BinOp::And, 8, 9, false),
                Tok::Shl => (BinOp::Shl, 10, 11, false),
                Tok::Shr => (BinOp::Shr, 10, 11, false),
                Tok::Plus => (BinOp::Add, 12, 13, false),
                Tok::Minus => (BinOp::Sub, 12, 13, false),
                Tok::Mul => (BinOp::Mul, 20, 21, false),
                Tok::Div => (BinOp::Div, 20, 21, false),
                Tok::Ident(n) if n == "mod" => (BinOp::Mod, 20, 21, false),
                Tok::Pow => (BinOp::Pow, POW_BP + 1, POW_BP, false),
                Tok::Num(..) => {
                    // `2 3` is two numbers, not a product.
                    if matches!(self.t.get(self.pos - 1), Some(Tok::Num(..))) {
                        return Err(CalcError::Invalid);
                    }
                    (BinOp::Mul, IMPLICIT.0, IMPLICIT.1, true)
                }
                Tok::Ident(_) | Tok::LParen | Tok::Sqrt | Tok::Cbrt => {
                    (BinOp::Mul, IMPLICIT.0, IMPLICIT.1, true)
                }
                Tok::RParen => break,
                _ => return Err(CalcError::Invalid),
            };
            if lbp < min {
                break;
            }
            if !implicit {
                self.pos += 1;
            }
            let rhs = self.expr(rbp)?;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn prefix(&mut self) -> CalcResult<Expr> {
        let tok = self.next().cloned().ok_or(CalcError::Incomplete)?;
        Ok(match tok {
            Tok::Num(s, r) => Expr::Lit(s, r),
            Tok::Carry => Expr::Const(Const::Carry),
            Tok::Minus => Expr::Neg(Box::new(self.expr(PREFIX_BP)?)),
            Tok::Plus => self.expr(PREFIX_BP)?,
            Tok::Not => Expr::Not(Box::new(self.expr(PREFIX_BP)?)),
            Tok::LParen => self.group()?,
            Tok::Sqrt => Expr::Func(Func::Sqrt, Box::new(self.arg()?)),
            Tok::Cbrt => Expr::Func(Func::Cbrt, Box::new(self.arg()?)),
            Tok::Ident(name) => match name.as_str() {
                "pi" => Expr::Const(Const::Pi),
                "e" => Expr::Const(Const::E),
                "ans" => Expr::Const(Const::Ans),
                "mod" => return Err(CalcError::Invalid),
                f => match Func::from_name(f) {
                    Some(func) => Expr::Func(func, Box::new(self.arg()?)),
                    None => return Err(CalcError::Unknown(name)),
                },
            },
            _ => return Err(CalcError::Invalid),
        })
    }

    /// After `(`: the inner expression, then `)` or the end of input.
    fn group(&mut self) -> CalcResult<Expr> {
        let e = self.expr(0)?;
        match self.peek() {
            Some(Tok::RParen) => self.pos += 1,
            None => {}
            Some(_) => return Err(CalcError::Invalid),
        }
        Ok(e)
    }

    fn arg(&mut self) -> CalcResult<Expr> {
        if matches!(self.peek(), Some(Tok::LParen)) {
            self.pos += 1;
            self.group()
        } else {
            self.expr(ARG_BP)
        }
    }
}

/// The last top-level operation, for repeating it with `=`: in `2+3` that is
/// `+ 3`. Implicit products and anything else return `None`.
pub fn last_operation(expr: &Expr) -> Option<(BinOp, Expr)> {
    match expr {
        Expr::Bin(op, _, rhs) => Some((*op, (**rhs).clone())),
        _ => None,
    }
}
