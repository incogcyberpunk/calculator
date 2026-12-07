//! The calculator's math, with no GTK in sight.
//!
//! `evaluate` turns text into a [`Value`]: the lexer splits it into tokens, the
//! Pratt parser builds an [`Expr`], and the scientific or programmer evaluator
//! computes it. The formatter turns values back into text for display.

pub mod format;
pub mod lexer;
pub mod num;
pub mod parser;
pub mod prog;
pub mod sci;

#[cfg(test)]
mod tests;

pub use num::Num;
pub use parser::{BinOp, Expr};

/// Degrees or radians, for trigonometric functions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Angle {
    Deg,
    Rad,
}

/// Number base in programmer mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base {
    Bin,
    Oct,
    Dec,
    Hex,
}

impl Base {
    pub fn radix(self) -> u32 {
        match self {
            Base::Bin => 2,
            Base::Oct => 8,
            Base::Dec => 10,
            Base::Hex => 16,
        }
    }
}

/// Integer width and signedness in programmer mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word {
    pub bits: u32,
    pub signed: bool,
}

impl Default for Word {
    fn default() -> Self {
        Word { bits: 64, signed: true }
    }
}

/// How text is read: decimal math, or integers in a base with C-style operators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    Scientific,
    Programmer(Base),
}

/// A computed result.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// Scientific mode: exact decimal, or f64 when out of decimal range.
    Real(Num),
    /// Programmer mode: the raw bit pattern, interpreted through a [`Word`].
    Int(u64),
}

/// Everything evaluation depends on besides the text.
#[derive(Clone, Debug)]
pub struct Ctx {
    pub angle: Angle,
    pub ans: Option<Value>,
    pub word: Word,
    /// The text inserted for the previous result and its exact value. When the
    /// input still starts with that text, the exact value is used, so `1/3`,
    /// shown and continued as `0.3333333333333333`, times 3 is still 1.
    pub carry: Option<(String, Value)>,
}

impl Default for Ctx {
    fn default() -> Self {
        Ctx { angle: Angle::Deg, ans: None, word: Word::default(), carry: None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalcError {
    /// Nothing to evaluate.
    Empty,
    /// The text stops where an operand is still needed, like `2+` or `sin`.
    Incomplete,
    /// Text that cannot be read, like `2)` or `3..4`.
    Invalid,
    /// A name that is not a function or constant.
    Unknown(String),
    DivideByZero,
    /// Outside a function's domain: `ln(0)`, `asin(2)`, `tan(90°)`, `2.5!`.
    Domain,
    TooLarge,
}

impl CalcError {
    pub fn message(&self) -> String {
        match self {
            CalcError::Empty => String::new(),
            CalcError::Incomplete => "Incomplete expression".into(),
            CalcError::Invalid => "Invalid expression".into(),
            CalcError::Unknown(name) => format!("Unknown name “{name}”"),
            CalcError::DivideByZero => "Can't divide by zero".into(),
            CalcError::Domain => "Not defined for this input".into(),
            CalcError::TooLarge => "Number too large".into(),
        }
    }

    /// Errors that only mean "still typing" and should not be shown in red.
    pub fn is_unfinished(&self) -> bool {
        matches!(self, CalcError::Empty | CalcError::Incomplete)
    }
}

pub type CalcResult<T> = Result<T, CalcError>;

/// Parse and evaluate `text` in the given dialect.
pub fn evaluate(text: &str, dialect: Dialect, ctx: &Ctx) -> CalcResult<Value> {
    let expr = parse(text, dialect, ctx)?;
    eval_expr(&expr, dialect, ctx)
}

pub fn eval_expr(expr: &Expr, dialect: Dialect, ctx: &Ctx) -> CalcResult<Value> {
    match dialect {
        Dialect::Scientific => sci::eval_top(expr, ctx).map(Value::Real),
        Dialect::Programmer(_) => prog::eval_top(expr, ctx).map(Value::Int),
    }
}

pub fn parse(text: &str, dialect: Dialect, ctx: &Ctx) -> CalcResult<Expr> {
    let carry = ctx.carry.as_ref().map(|(s, _)| s.as_str());
    let tokens = lexer::lex(text, dialect, carry)?;
    parser::parse(&tokens)
}
