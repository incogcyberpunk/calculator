//! The calculator's state, with no GTK: what is typed, what the display
//! shows, the history, and the rules for editing and committing.
//!
//! The UI owns the text widget, so the input text and cursor are passed in and
//! the new text and cursor are handed back. Positions are in characters.

use crate::engine::parser::{self, BinOp, Const, Expr};
use crate::engine::{self, Angle, Base, CalcError, Ctx, Dialect, Value, Word, format, prog};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Scientific,
    Programmer,
}

impl Mode {
    pub fn key(self) -> &'static str {
        match self {
            Mode::Scientific => "sci",
            Mode::Programmer => "prog",
        }
    }

    pub fn from_key(s: &str) -> Option<Mode> {
        match s {
            "sci" => Some(Mode::Scientific),
            "prog" => Some(Mode::Programmer),
            _ => None,
        }
    }
}

/// One line of the tape.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Unix seconds.
    pub time: i64,
    pub mode: Mode,
    /// The input base in programmer mode; decimal in scientific mode.
    pub base: Base,
    /// The expression as committed, parentheses closed.
    pub expr: String,
    /// The result for reading.
    pub display: String,
    /// The result for inserting back into the input.
    pub raw: String,
}

/// What the big line under the input shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Show {
    /// Nothing typed yet: a dim 0.
    Idle,
    /// What the input evaluates to so far, dimmed.
    Preview(Value),
    /// The committed result.
    Result(Value),
    Error(CalcError),
}

/// How a value fared moving into programmer mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fit {
    Exact,
    /// The fraction was cut off.
    Truncated,
    /// The integer did not fit the word and wrapped around.
    Wrapped,
}

/// What happened on Enter.
#[derive(Clone, Debug, PartialEq)]
pub enum Commit {
    /// A new history entry; the input is now empty.
    Done,
    /// `=` again on an empty input repeated the last operation.
    Repeated,
    Failed(CalcError),
    /// Nothing to evaluate.
    Nothing,
}

/// The last operation, kept so `=` can repeat it.
#[derive(Clone, Debug)]
struct Repeat {
    op: BinOp,
    rhs: Expr,
    rhs_text: String,
}

pub struct Session {
    pub input: String,
    pub show: Show,
    pub history: Vec<Entry>,
    pub history_limit: usize,
    pub mode: Mode,
    pub base: Base,
    pub ctx: Ctx,
    /// True right after a commit, until the next edit.
    fresh: bool,
    repeat: Option<Repeat>,
    /// While walking history with Up/Down: the index shown and the draft
    /// that was being typed before.
    recall: Option<(usize, String)>,
    /// Set when the history changed and should be saved.
    pub history_dirty: bool,
}

impl Default for Session {
    fn default() -> Self {
        Session {
            input: String::new(),
            show: Show::Idle,
            history: Vec::new(),
            history_limit: 200,
            mode: Mode::Scientific,
            base: Base::Dec,
            ctx: Ctx::default(),
            fresh: false,
            repeat: None,
            recall: None,
            history_dirty: false,
        }
    }
}

/// Characters that continue from a previous result when typed first.
fn continues_result(s: &str) -> bool {
    let s = s.trim_start();
    s.starts_with([
        '+', '−', '-', '×', '*', '÷', '/', '^', '%', '!', '²', '³', '⁻', '&', '|', '<', '>',
    ]) || s.starts_with("mod")
        || s.starts_with("and")
        || s.starts_with("or")
        || s.starts_with("xor")
}

/// Map typed ASCII to the symbols the display uses, drop line breaks and a
/// trailing `=`, and drop spaces used as digit grouping (`1 234`).
pub fn clean_insert(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, &c) in chars.iter().enumerate() {
        match c {
            '*' => out.push('×'),
            '/' => out.push('÷'),
            '-' => out.push('−'),
            '\n' | '\r' | '=' => {}
            '\t' => out.push(' '),
            c if c.is_whitespace() && chars.len() > 1 => {
                let between_digits = i > 0
                    && chars[i - 1].is_ascii_digit()
                    && chars.get(i + 1).is_some_and(|n| n.is_ascii_digit());
                if !between_digits {
                    out.push(' ');
                }
            }
            c => out.push(c),
        }
    }
    out
}

fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// Byte offset of a character position.
fn byte_at(s: &str, pos: usize) -> usize {
    s.char_indices().nth(pos).map_or(s.len(), |(i, _)| i)
}

/// Names that `⌫` deletes whole along with their `(`.
const FUNCTIONS: &[&str] = &[
    "asinh", "acosh", "atanh", "sinh", "cosh", "tanh", "asin", "acos", "atan", "sqrt", "cbrt",
    "sin", "cos", "tan", "exp", "abs", "log", "ln",
];

/// Word operators the keypad inserts with spaces; `⌫` deletes each whole.
const WORDS: &[&str] = &[" AND ", " XOR ", " OR ", " mod ", "NOT ", "ans"];

impl Session {
    pub fn dialect(&self) -> Dialect {
        match self.mode {
            Mode::Scientific => Dialect::Scientific,
            Mode::Programmer => Dialect::Programmer(self.base),
        }
    }

    pub fn is_fresh(&self) -> bool {
        self.fresh
    }

    /// Format a value the way this session displays it.
    pub fn display(&self, v: &Value) -> String {
        match v {
            Value::Real(n) => format::display(*n),
            Value::Int(bits) => format::int(*bits, self.base, self.ctx.word, true),
        }
    }

    /// Format a value for putting back into the input.
    pub fn raw(&self, v: &Value) -> String {
        match v {
            Value::Real(n) => format::raw(*n),
            Value::Int(bits) => format::int(*bits, self.base, self.ctx.word, false),
        }
    }

    /// The value behind the big line, if there is one.
    pub fn current_value(&self) -> Option<&Value> {
        match &self.show {
            Show::Preview(v) | Show::Result(v) => Some(v),
            _ => None,
        }
    }

    /// The input text changed. Recompute the preview.
    pub fn set_input(&mut self, text: &str) {
        if text == self.input {
            return;
        }
        self.input = text.to_string();
        if text.is_empty() && self.fresh {
            // The UI clearing the line after a commit: keep the result up.
            return;
        }
        self.fresh = false;
        self.recall = None;
        if text.trim().is_empty() {
            self.ctx.carry = None;
            self.show = Show::Idle;
            return;
        }
        self.show = match engine::evaluate(text, self.dialect(), &self.ctx) {
            Ok(v) => Show::Preview(v),
            // Errors wait for Enter; while typing, the line just stays quiet.
            Err(_) => Show::Idle,
        };
    }

    /// Text about to be inserted, typed or from a key. Right after a result,
    /// an operator continues from it: `+ 2` becomes `84+2`.
    pub fn prepare_insert(&mut self, current: &str, inserted: &str) -> String {
        let cleaned = clean_insert(inserted);
        if self.fresh && current.is_empty() && continues_result(&cleaned) {
            if let Show::Result(v) = &self.show {
                let text = self.insert_text(v);
                self.ctx.carry = Some((text.clone(), v.clone()));
                return format!("{text}{cleaned}");
            }
        }
        cleaned
    }

    /// `⌫`: delete the selection, or the character before the cursor. A
    /// function's `(` takes its name with it, so `sin(` goes in one press.
    pub fn backspace(text: &str, cursor: usize, selection: Option<(usize, usize)>) -> (String, usize) {
        if let Some((a, b)) = selection.filter(|(a, b)| a != b) {
            let (a, b) = (a.min(b), a.max(b));
            let mut s = text.to_string();
            s.replace_range(byte_at(text, a)..byte_at(text, b), "");
            return (s, a);
        }
        if cursor == 0 {
            return (text.to_string(), 0);
        }
        let before: String = text.chars().take(cursor).collect();
        let mut start = cursor - 1;
        if before.ends_with('(') {
            let head = &before[..before.len() - 1];
            if let Some(f) = FUNCTIONS.iter().find(|f| head.ends_with(*f)) {
                start = cursor - 1 - char_len(f);
            }
        } else if let Some(w) = WORDS.iter().find(|w| before.ends_with(*w)) {
            start = cursor - char_len(w);
        }
        let mut s = text.to_string();
        s.replace_range(byte_at(text, start)..byte_at(text, cursor), "");
        (s, start)
    }

    /// `±`: negate the number at or before the cursor, or remove its minus.
    pub fn toggle_sign(&mut self, text: &str, cursor: usize) -> (String, usize) {
        if text.is_empty() {
            if let (true, Show::Result(v)) = (self.fresh, &self.show) {
                let t = self.insert_text(v);
                let s = match t.strip_prefix('−') {
                    Some(pos) => pos.to_string(),
                    None => format!("−{t}"),
                };
                return (s.clone(), char_len(&s));
            }
            return ("−".into(), 1);
        }
        let chars: Vec<char> = text.chars().collect();
        let digit = |c: char| {
            c.is_ascii_digit() || c == '.' || c == ',' || (self.mode == Mode::Programmer && c.is_ascii_hexdigit())
        };
        // Find the number touching the cursor: walk left, then right.
        let mut start = cursor.min(chars.len());
        while start > 0 && digit(chars[start - 1]) {
            start -= 1;
        }
        let at_number = start < chars.len() && (digit(chars[start]) || chars[start] == 'π' || chars[start] == 'e');
        if !at_number && start == cursor {
            // No number here: insert a minus at the cursor.
            let mut s = text.to_string();
            s.insert(byte_at(text, cursor), '−');
            return (s, cursor + 1);
        }
        let is_unary = |i: usize| {
            matches!(chars.get(i), Some('−' | '-'))
                && (i == 0 || matches!(chars[i - 1], '(' | '+' | '−' | '-' | '×' | '÷' | '^' | '*' | '/' | ' '))
        };
        let mut s = text.to_string();
        if start > 0 && is_unary(start - 1) {
            s.replace_range(byte_at(text, start - 1)..byte_at(text, start), "");
            (s, cursor.saturating_sub(1))
        } else {
            s.insert(byte_at(text, start), '−');
            (s, cursor + 1)
        }
    }

    /// `C`: clear the line. The big line follows the input, so a result shown
    /// after Enter goes too.
    pub fn clear(&mut self) {
        self.input.clear();
        self.show = Show::Idle;
        self.fresh = false;
        self.recall = None;
        self.ctx.carry = None;
    }

    /// Enter or `=`.
    pub fn commit(&mut self, now: i64) -> Commit {
        if self.input.trim().is_empty() {
            return if self.fresh && self.repeat.is_some() { self.repeat_last(now) } else { Commit::Nothing };
        }
        let dialect = self.dialect();
        let parsed = engine::parse(&self.input, dialect, &self.ctx);
        let result = parsed.clone().and_then(|e| engine::eval_expr(&e, dialect, &self.ctx));
        match result {
            Ok(v) => {
                self.repeat = parsed.ok().as_ref().and_then(parser::last_operation).map(|(op, rhs)| {
                    let rhs_text = self.operand_text(&rhs);
                    Repeat { op, rhs, rhs_text }
                });
                let expr = close_parens(&clean_insert(&self.input));
                self.finish(now, expr, v);
                Commit::Done
            }
            Err(CalcError::Empty) => Commit::Nothing,
            Err(e) => {
                self.show = Show::Error(e.clone());
                Commit::Failed(e)
            }
        }
    }

    fn repeat_last(&mut self, now: i64) -> Commit {
        let (Some(rep), Show::Result(prev)) = (self.repeat.clone(), self.show.clone()) else {
            return Commit::Nothing;
        };
        let mut ctx = self.ctx.clone();
        ctx.ans = Some(prev.clone());
        let expr = Expr::Bin(rep.op, Box::new(Expr::Const(Const::Ans)), Box::new(rep.rhs.clone()));
        match engine::eval_expr(&expr, self.dialect(), &ctx) {
            Ok(v) => {
                let text = format!("{}{}{}", self.raw(&prev).replace('-', "−"), op_symbol(rep.op), rep.rhs_text);
                self.finish(now, text, v);
                Commit::Repeated
            }
            Err(e) => {
                self.show = Show::Error(e.clone());
                Commit::Failed(e)
            }
        }
    }

    fn finish(&mut self, now: i64, expr: String, v: Value) {
        let entry = Entry {
            time: now,
            mode: self.mode,
            base: if self.mode == Mode::Programmer { self.base } else { Base::Dec },
            expr,
            display: self.display(&v),
            raw: self.raw(&v),
        };
        self.push_history(entry);
        self.ctx.ans = Some(v.clone());
        self.ctx.carry = None;
        self.show = Show::Result(v);
        self.input.clear();
        self.fresh = true;
        self.recall = None;
    }

    /// How the right-hand side of a repeated operation is written.
    fn operand_text(&self, rhs: &Expr) -> String {
        match rhs {
            Expr::Lit(s, 10) => s.clone(),
            Expr::Percent(p) => match engine::eval_expr(p, self.dialect(), &self.ctx) {
                Ok(v) => format!("{}%", self.raw(&v)),
                Err(_) => "?%".into(),
            },
            other => match engine::eval_expr(other, self.dialect(), &self.ctx) {
                Ok(v) => self.raw(&v).replace('-', "−"),
                Err(_) => "?".into(),
            },
        }
    }

    pub fn push_history(&mut self, entry: Entry) {
        self.history.push(entry);
        self.trim_history();
        self.history_dirty = true;
    }

    /// Replace the history, as loaded from disk.
    pub fn set_history(&mut self, entries: Vec<Entry>) {
        self.history = entries;
        self.trim_history();
        self.recall = None;
    }

    /// Forget every entry. Returns how many there were.
    pub fn clear_history(&mut self) -> usize {
        let n = self.history.len();
        self.history.clear();
        self.recall = None;
        self.history_dirty = true;
        n
    }

    pub fn set_history_limit(&mut self, limit: usize) {
        self.history_limit = limit;
        let before = self.history.len();
        self.trim_history();
        if self.history.len() != before {
            self.history_dirty = true;
        }
    }

    pub fn trim_history(&mut self) {
        if self.history.len() > self.history_limit {
            let extra = self.history.len() - self.history_limit;
            self.history.drain(..extra);
        }
    }

    /// Up (`older = true`) or Down through past expressions. Returns the text
    /// to put in the input, or `None` when there is nowhere to go.
    pub fn recall(&mut self, older: bool, current: &str) -> Option<String> {
        if self.history.is_empty() {
            return None;
        }
        let last = self.history.len() - 1;
        let next = match (&self.recall, older) {
            (None, true) => Some(last),
            (None, false) => return None,
            (Some((i, _)), true) => Some(i.saturating_sub(1)),
            (Some((i, _)), false) if *i < last => Some(i + 1),
            (Some(_), false) => None,
        };
        match next {
            Some(i) => {
                let draft = match self.recall.take() {
                    Some((_, d)) => d,
                    None => current.to_string(),
                };
                let text = self.history[i].expr.clone();
                self.set_input(&text);
                self.recall = Some((i, draft));
                Some(text)
            }
            None => {
                // Past the newest: back to what was being typed.
                let (_, draft) = self.recall.take()?;
                self.set_input(&draft);
                Some(draft)
            }
        }
    }

    pub fn set_angle(&mut self, angle: Angle) {
        self.ctx.angle = angle;
        self.reevaluate();
    }

    pub fn set_word(&mut self, word: Word) {
        self.ctx.word = word;
        if let Some(Value::Int(v)) = &mut self.ctx.ans {
            *v &= prog::mask(word.bits);
        }
        self.reevaluate();
    }

    /// Switch between scientific and programmer mode. The value on screen
    /// comes along as the new result, so an operator continues from it; a
    /// half-typed expression does not survive the change of rules. Returns a
    /// notice when the value had to change to fit.
    pub fn set_mode(&mut self, mode: Mode) -> Option<String> {
        if mode == self.mode {
            return None;
        }
        let value = self.current_value().cloned();
        self.mode = mode;
        self.repeat = None;
        self.recall = None;
        self.ctx.carry = None;
        self.input.clear();
        self.ctx.ans = self.ctx.ans.take().map(|v| self.convert(v).0);
        match value {
            Some(v) => {
                let before = self.display(&v);
                let (v, fit) = self.convert(v);
                let notice = match fit {
                    Fit::Exact => None,
                    Fit::Truncated => Some(format!("Fraction dropped: {before} → {}", self.display(&v))),
                    Fit::Wrapped => Some(format!("Wrapped to {} bits: {}", self.ctx.word.bits, self.display(&v))),
                };
                self.show = Show::Result(v);
                self.fresh = true;
                notice
            }
            None => {
                self.show = Show::Idle;
                self.fresh = false;
                None
            }
        }
    }

    /// A value carried into the current mode, and whether it had to change.
    fn convert(&self, v: Value) -> (Value, Fit) {
        let w = self.ctx.word;
        match (self.mode, v) {
            (Mode::Programmer, Value::Real(n)) => {
                let (bits, _) = prog::from_real(n, w);
                let x = n.to_f64();
                let fit = match n.as_integer() {
                    Some(i) if i == prog::signed_value(bits, w) => Fit::Exact,
                    Some(_) => Fit::Wrapped,
                    None if x.is_finite() && x.abs() < 1.7e38 => Fit::Truncated,
                    None => Fit::Wrapped,
                };
                (Value::Int(bits), fit)
            }
            (Mode::Scientific, Value::Int(bits)) => {
                let i = prog::signed_value(bits, w);
                (Value::Real(crate::engine::Num::Dec(rust_decimal::Decimal::from_i128_with_scale(i, 0))), Fit::Exact)
            }
            (_, v) => (v, Fit::Exact),
        }
    }

    /// Switch the programmer base. Digits already typed would mean something
    /// else in the new base, so the input becomes the current value written
    /// in it. Returns the new input text when it changed.
    pub fn set_base(&mut self, base: Base) -> Option<String> {
        if base == self.base {
            return None;
        }
        let value = self.current_value().cloned();
        self.base = base;
        self.ctx.carry = None;
        self.recall = None;
        if self.input.trim().is_empty() {
            return None;
        }
        match value {
            Some(v) => {
                self.input = self.insert_text(&v);
                self.show = Show::Preview(v);
            }
            None => {
                self.input.clear();
                self.show = Show::Idle;
            }
        }
        Some(self.input.clone())
    }

    /// The programmer value on screen, or 0.
    pub fn int_value(&self) -> u64 {
        match self.current_value() {
            Some(Value::Int(v)) => *v,
            _ => 0,
        }
    }

    /// Flip bit `i` of the value on screen. Returns the new input text.
    pub fn toggle_bit(&mut self, i: u32) -> Option<String> {
        if self.mode != Mode::Programmer || i >= self.ctx.word.bits {
            return None;
        }
        let v = Value::Int((self.int_value() ^ (1u64 << i)) & prog::mask(self.ctx.word.bits));
        let text = self.insert_text(&v);
        self.set_input(&text);
        Some(text)
    }

    /// A value as typed into the input: true minus sign, no grouping.
    pub fn insert_text(&self, v: &Value) -> String {
        self.raw(v).replace('-', "−")
    }

    /// The text to insert for a tape entry, converted when it was computed in
    /// another mode or base.
    pub fn insertable(&self, e: &Entry) -> Option<String> {
        let same = e.mode == self.mode && (self.mode == Mode::Scientific || e.base == self.base);
        if same {
            return Some(e.raw.replace('-', "−"));
        }
        let dialect = match e.mode {
            Mode::Scientific => Dialect::Scientific,
            Mode::Programmer => Dialect::Programmer(e.base),
        };
        let ctx = Ctx { word: self.ctx.word, ..Ctx::default() };
        let v = engine::evaluate(&e.raw, dialect, &ctx).ok()?;
        Some(self.insert_text(&self.convert(v).0))
    }

    /// Recompute the preview after a setting changed.
    pub fn reevaluate(&mut self) {
        if !self.input.trim().is_empty() {
            let text = std::mem::take(&mut self.input);
            self.set_input(&text);
        } else if let Show::Result(Value::Int(v)) = &mut self.show {
            *v &= prog::mask(self.ctx.word.bits);
        }
    }

    /// The input with missing closing parentheses supplied, for display.
    pub fn closing_hint(&self) -> usize {
        missing_parens(&self.input)
    }
}

pub fn op_symbol(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "−",
        BinOp::Mul => "×",
        BinOp::Div => "÷",
        BinOp::Mod => " mod ",
        BinOp::Pow => "^",
        BinOp::And => " AND ",
        BinOp::Or => " OR ",
        BinOp::Xor => " XOR ",
        BinOp::Shl => "<<",
        BinOp::Shr => ">>",
    }
}

fn missing_parens(s: &str) -> usize {
    let mut depth: isize = 0;
    for c in s.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
    }
    depth.max(0) as usize
}

fn close_parens(s: &str) -> String {
    let n = missing_parens(s);
    format!("{}{}", s.trim(), ")".repeat(n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Num;

    fn typed(s: &mut Session, text: &str) {
        let current = s.input.clone();
        let ins = s.prepare_insert(&current, text);
        let next = format!("{current}{ins}");
        s.set_input(&next);
    }

    fn real(n: i64) -> Value {
        Value::Real(Num::from_int(n))
    }

    #[test]
    fn preview_updates_while_typing() {
        let mut s = Session::default();
        typed(&mut s, "12");
        assert_eq!(s.show, Show::Preview(real(12)));
        typed(&mut s, "*(3+4");
        assert_eq!(s.input, "12×(3+4");
        assert_eq!(s.show, Show::Preview(real(84)));
        typed(&mut s, "+");
        // Incomplete: quiet, not an error.
        assert_eq!(s.show, Show::Idle);
    }

    #[test]
    fn commit_and_repeat() {
        let mut s = Session::default();
        typed(&mut s, "2+3");
        assert_eq!(s.commit(1), Commit::Done);
        assert_eq!(s.show, Show::Result(real(5)));
        assert_eq!(s.input, "");
        assert_eq!(s.history.last().unwrap().expr, "2+3");
        assert_eq!(s.history.last().unwrap().display, "5");
        assert_eq!(s.commit(2), Commit::Repeated);
        assert_eq!(s.show, Show::Result(real(8)));
        assert_eq!(s.history.last().unwrap().expr, "5+3");
        assert_eq!(s.commit(3), Commit::Repeated);
        assert_eq!(s.show, Show::Result(real(11)));

        let mut s = Session::default();
        typed(&mut s, "12*(3+4)");
        s.commit(1);
        s.commit(2);
        assert_eq!(s.show, Show::Result(real(588)));
        assert_eq!(s.history.last().unwrap().expr, "84×7");
    }

    #[test]
    fn repeat_percent() {
        let mut s = Session::default();
        typed(&mut s, "50+10%");
        s.commit(1);
        assert_eq!(s.show, Show::Result(real(55)));
        s.commit(2);
        assert_eq!(s.history.last().unwrap().expr, "55+10%");
        assert_eq!(s.history.last().unwrap().display, "60.5");
    }

    #[test]
    fn nothing_to_repeat() {
        let mut s = Session::default();
        assert_eq!(s.commit(1), Commit::Nothing);
        typed(&mut s, "5");
        s.commit(1);
        assert_eq!(s.commit(2), Commit::Nothing);
    }

    #[test]
    fn operator_continues_from_result() {
        let mut s = Session::default();
        typed(&mut s, "1/3");
        s.commit(1);
        typed(&mut s, "*3");
        assert_eq!(s.input, "0.3333333333333333×3");
        // The exact third is carried behind the rounded digits.
        assert_eq!(s.show, Show::Preview(real(1)));
        s.commit(2);
        assert_eq!(s.history.last().unwrap().display, "1");
    }

    #[test]
    fn digit_after_result_starts_fresh() {
        let mut s = Session::default();
        typed(&mut s, "2+2");
        s.commit(1);
        typed(&mut s, "7");
        assert_eq!(s.input, "7");
        assert_eq!(s.show, Show::Preview(real(7)));
    }

    #[test]
    fn errors_show_on_enter_and_clear_on_edit() {
        let mut s = Session::default();
        typed(&mut s, "1/0");
        assert_eq!(s.show, Show::Idle);
        assert_eq!(s.commit(1), Commit::Failed(CalcError::DivideByZero));
        assert_eq!(s.show, Show::Error(CalcError::DivideByZero));
        assert_eq!(s.input, "1÷0");
        let (t, _) = Session::backspace(&s.input, 3, None);
        s.set_input(&t);
        assert_eq!(s.show, Show::Idle);
        typed(&mut s, "4");
        assert_eq!(s.show, Show::Preview(Value::Real(Num::Dec("0.25".parse().unwrap()))));
        assert_eq!(s.history.len(), 0);
    }

    #[test]
    fn incomplete_on_enter() {
        let mut s = Session::default();
        typed(&mut s, "2+");
        assert_eq!(s.commit(1), Commit::Failed(CalcError::Incomplete));
    }

    #[test]
    fn backspace_at_cursor() {
        assert_eq!(Session::backspace("123", 3, None), ("12".into(), 2));
        assert_eq!(Session::backspace("123", 1, None), ("23".into(), 0));
        assert_eq!(Session::backspace("123", 0, None), ("123".into(), 0));
        assert_eq!(Session::backspace("2×sin(", 6, None), ("2×".into(), 2));
        assert_eq!(Session::backspace("sin(3", 4, None), ("3".into(), 0));
        assert_eq!(Session::backspace("(3", 1, None), ("3".into(), 0));
        assert_eq!(Session::backspace("12345", 4, Some((1, 3))), ("145".into(), 1));
        assert_eq!(Session::backspace("√2×π", 4, None), ("√2×".into(), 3));
    }

    #[test]
    fn clear_line_then_result() {
        let mut s = Session::default();
        typed(&mut s, "4×4");
        s.commit(1);
        typed(&mut s, "9");
        s.clear();
        assert_eq!(s.input, "");
        assert_eq!(s.show, Show::Idle);
    }

    #[test]
    fn sign_toggle() {
        let mut s = Session::default();
        assert_eq!(s.toggle_sign("12", 2), ("−12".into(), 3));
        assert_eq!(s.toggle_sign("−12", 3), ("12".into(), 2));
        assert_eq!(s.toggle_sign("3+12", 4), ("3+−12".into(), 5));
        assert_eq!(s.toggle_sign("3+−12", 5), ("3+12".into(), 4));
        // A minus between numbers is subtraction, not a sign.
        assert_eq!(s.toggle_sign("3−12", 4), ("3−−12".into(), 5));
        assert_eq!(s.toggle_sign("", 0), ("−".into(), 1));
        assert_eq!(s.toggle_sign("2×(", 3), ("2×(−".into(), 4));
    }

    #[test]
    fn sign_toggle_after_result() {
        let mut s = Session::default();
        typed(&mut s, "2+3");
        s.commit(1);
        assert_eq!(s.toggle_sign("", 0), ("−5".into(), 2));
    }

    #[test]
    fn paste_cleanup() {
        assert_eq!(clean_insert("1 234 567*2"), "1234567×2");
        assert_eq!(clean_insert("12 / 4"), "12 ÷ 4");
        assert_eq!(clean_insert("3-1\n"), "3−1");
        assert_eq!(clean_insert("2+2="), "2+2");
        assert_eq!(clean_insert(" "), " ");
    }

    #[test]
    fn history_recall() {
        let mut s = Session::default();
        for e in ["1+1", "2+2", "3+3"] {
            typed(&mut s, e);
            s.commit(0);
        }
        typed(&mut s, "9");
        assert_eq!(s.recall(true, "9").as_deref(), Some("3+3"));
        assert_eq!(s.recall(true, "3+3").as_deref(), Some("2+2"));
        assert_eq!(s.recall(true, "2+2").as_deref(), Some("1+1"));
        assert_eq!(s.recall(true, "1+1").as_deref(), Some("1+1"));
        assert_eq!(s.recall(false, "1+1").as_deref(), Some("2+2"));
        assert_eq!(s.recall(false, "2+2").as_deref(), Some("3+3"));
        assert_eq!(s.recall(false, "3+3").as_deref(), Some("9"));
        assert_eq!(s.recall(false, "9"), None);
        assert_eq!(s.show, Show::Preview(real(9)));
    }

    #[test]
    fn history_limit_and_parens() {
        let mut s = Session { history_limit: 2, ..Session::default() };
        for e in ["1", "2", "sin(30"] {
            typed(&mut s, e);
            s.commit(0);
        }
        assert_eq!(s.history.len(), 2);
        assert_eq!(s.history[0].expr, "2");
        assert_eq!(s.history[1].expr, "sin(30)");
        assert!(s.history_dirty);
    }

    fn prog_session(base: Base) -> Session {
        let mut s = Session::default();
        s.set_mode(Mode::Programmer);
        s.set_base(base);
        s
    }

    #[test]
    fn switching_to_programmer_truncates_with_a_notice() {
        let mut s = Session::default();
        typed(&mut s, "3.7");
        s.commit(1);
        let notice = s.set_mode(Mode::Programmer);
        assert_eq!(notice.as_deref(), Some("Fraction dropped: 3.7 → 3"));
        assert_eq!(s.show, Show::Result(Value::Int(3)));
        assert!(s.is_fresh());
        // An operator continues from it in the new mode.
        typed(&mut s, "+1");
        assert_eq!(s.input, "3+1");
        assert_eq!(s.show, Show::Preview(Value::Int(4)));
    }

    #[test]
    fn switching_wraps_out_of_range_with_a_notice() {
        let mut s = Session::default();
        s.ctx.word = Word { bits: 8, signed: false };
        typed(&mut s, "300");
        let notice = s.set_mode(Mode::Programmer);
        assert_eq!(notice.as_deref(), Some("Wrapped to 8 bits: 44"));
        assert_eq!(s.show, Show::Result(Value::Int(44)));
    }

    #[test]
    fn exact_integers_switch_silently_both_ways() {
        let mut s = Session::default();
        typed(&mut s, "−42");
        assert_eq!(s.set_mode(Mode::Programmer), None);
        assert_eq!(s.show, Show::Result(Value::Int(-42i64 as u64)));
        assert_eq!(s.set_mode(Mode::Scientific), None);
        assert_eq!(s.show, Show::Result(real(-42)));
        // Nothing on screen: nothing to carry.
        let mut s = Session::default();
        assert_eq!(s.set_mode(Mode::Programmer), None);
        assert_eq!(s.show, Show::Idle);
    }

    #[test]
    fn half_typed_input_does_not_survive_a_mode_switch() {
        let mut s = Session::default();
        typed(&mut s, "sin(");
        s.set_mode(Mode::Programmer);
        assert_eq!(s.input, "");
        assert_eq!(s.show, Show::Idle);
    }

    #[test]
    fn hex_typing_and_base_change() {
        let mut s = prog_session(Base::Hex);
        typed(&mut s, "FF");
        assert_eq!(s.show, Show::Preview(Value::Int(255)));
        assert_eq!(s.set_base(Base::Dec).as_deref(), Some("255"));
        assert_eq!(s.show, Show::Preview(Value::Int(255)));
        assert_eq!(s.set_base(Base::Bin).as_deref(), Some("11111111"));
        assert_eq!(s.set_base(Base::Oct).as_deref(), Some("377"));
        // A result on screen just shows in the new base; no input to rewrite.
        s.commit(1);
        assert_eq!(s.set_base(Base::Hex), None);
        assert_eq!(s.display(&Value::Int(255)), "FF");
    }

    #[test]
    fn programmer_word_operators() {
        let mut s = prog_session(Base::Hex);
        typed(&mut s, "FF");
        typed(&mut s, " AND ");
        typed(&mut s, "0F");
        assert_eq!(s.show, Show::Preview(Value::Int(0x0F)));
        s.commit(1);
        assert_eq!(s.history.last().unwrap().expr, "FF AND 0F");
        assert_eq!(s.history.last().unwrap().base, Base::Hex);
        assert_eq!(s.history.last().unwrap().display, "F");
        assert_eq!(Session::backspace("FF AND ", 7, None), ("FF".into(), 2));
        assert_eq!(Session::backspace("NOT ", 4, None), ("".into(), 0));
        assert_eq!(Session::backspace("7 mod ", 6, None), ("7".into(), 1));
    }

    #[test]
    fn bit_toggling() {
        let mut s = prog_session(Base::Hex);
        assert_eq!(s.toggle_bit(4).as_deref(), Some("10"));
        assert_eq!(s.show, Show::Preview(Value::Int(16)));
        assert_eq!(s.toggle_bit(0).as_deref(), Some("11"));
        assert_eq!(s.toggle_bit(4).as_deref(), Some("1"));
        s.set_word(Word { bits: 8, signed: true });
        assert_eq!(s.toggle_bit(8), None);
        assert_eq!(s.toggle_bit(7).as_deref(), Some("81"));
        // Signed 8-bit: 0x81 is −127 in decimal.
        assert_eq!(s.set_base(Base::Dec).as_deref(), Some("−127"));
        // Not in scientific mode.
        let mut s = Session::default();
        assert_eq!(s.toggle_bit(0), None);
    }

    #[test]
    fn tape_entries_convert_between_modes() {
        let mut s = prog_session(Base::Hex);
        typed(&mut s, "FF");
        s.commit(1);
        let hex = s.history.last().unwrap().clone();
        assert_eq!(s.insertable(&hex).as_deref(), Some("FF"));
        s.set_base(Base::Dec);
        assert_eq!(s.insertable(&hex).as_deref(), Some("255"));
        s.set_mode(Mode::Scientific);
        assert_eq!(s.insertable(&hex).as_deref(), Some("255"));
        typed(&mut s, "1/4");
        s.commit(2);
        let quarter = s.history.last().unwrap().clone();
        assert_eq!(s.insertable(&quarter).as_deref(), Some("0.25"));
        s.set_mode(Mode::Programmer);
        assert_eq!(s.insertable(&quarter).as_deref(), Some("0"));
        typed(&mut s, "−5");
        s.commit(3);
        s.set_mode(Mode::Scientific);
        assert_eq!(s.insertable(s.history.last().unwrap()).as_deref(), Some("−5"));
    }

    #[test]
    fn angle_change_reevaluates() {
        let mut s = Session::default();
        typed(&mut s, "sin(π÷2)");
        assert_ne!(s.show, Show::Preview(real(1)));
        s.set_angle(Angle::Rad);
        assert_eq!(s.show, Show::Preview(real(1)));
    }
}
