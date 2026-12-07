//! Text to tokens. Accepts both typed ASCII (`*`, `/`, `-`, `sqrt`) and the
//! symbols the keypad inserts (`×`, `÷`, `−`, `√`, `²`).

use super::{CalcError, CalcResult, Dialect};

#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    /// A literal: its digits (no grouping) and radix. Scientific literals may
    /// carry a `.` and an `E±n` exponent.
    Num(String, u32),
    /// A function, constant or word operator, lowercased.
    Ident(String),
    Plus,
    Minus,
    Mul,
    Div,
    Pow,
    /// A superscript exponent such as `²` or `⁻¹`, already in ASCII digits.
    Sup(String),
    Percent,
    Bang,
    LParen,
    RParen,
    Sqrt,
    Cbrt,
    And,
    Or,
    Xor,
    Not,
    Shl,
    Shr,
    /// The previous result, when the text still starts with exactly the digits
    /// that were inserted for it. Keeps full precision behind a rounded display.
    Carry,
}

fn superscript(c: char) -> Option<char> {
    Some(match c {
        '⁰' => '0',
        '¹' => '1',
        '²' => '2',
        '³' => '3',
        '⁴' => '4',
        '⁵' => '5',
        '⁶' => '6',
        '⁷' => '7',
        '⁸' => '8',
        '⁹' => '9',
        '⁻' => '-',
        _ => return None,
    })
}

pub fn lex(text: &str, dialect: Dialect, carry: Option<&str>) -> CalcResult<Vec<Tok>> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let radix = match dialect {
        Dialect::Scientific => 10,
        Dialect::Programmer(b) => b.radix(),
    };
    let programmer = matches!(dialect, Dialect::Programmer(_));

    if let Some(prefix) = carry.filter(|p| !p.is_empty() && text.starts_with(*p)) {
        let n = prefix.chars().count();
        // Only if the number ends there: typing more digits makes it a new number.
        let continues = chars
            .get(n)
            .is_some_and(|c| c.is_digit(radix) || *c == '.' || (!programmer && matches!(c, 'e' | 'E')));
        if !continues {
            out.push(Tok::Carry);
            i = n;
        }
    }

    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }

        // Programmer literals with an explicit base: 0x1F, 0b101, 0o17. In hex
        // `0b` would be the digits zero and eleven, so only `0x` counts there.
        if programmer && c == '0' && i + 1 < chars.len() {
            let r = match chars[i + 1] {
                'x' | 'X' => Some(16),
                'b' | 'B' if radix != 16 => Some(2),
                'o' | 'O' => Some(8),
                _ => None,
            };
            if let Some(r) = r {
                let start = i + 2;
                let mut j = start;
                while j < chars.len() && (chars[j].is_digit(r) || chars[j] == '_') {
                    j += 1;
                }
                let digits: String = chars[start..j].iter().filter(|c| **c != '_').collect();
                if digits.is_empty() {
                    return Err(CalcError::Invalid);
                }
                out.push(Tok::Num(digits, r));
                i = j;
                continue;
            }
        }

        let starts_number = if programmer {
            c.is_digit(radix) && !(radix == 16 && c.is_ascii_alphabetic() && word_follows(&chars, i))
        } else {
            c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit()))
        };
        if starts_number {
            let (tok, next) = if programmer {
                lex_int(&chars, i, radix)
            } else {
                lex_decimal(&chars, i)?
            };
            out.push(tok);
            i = next;
            continue;
        }

        if let Some(d) = superscript(c) {
            let mut s = String::from(d);
            let mut j = i + 1;
            while let Some(d) = chars.get(j).and_then(|c| superscript(*c)) {
                s.push(d);
                j += 1;
            }
            if s == "-" || s[1..].contains('-') {
                return Err(CalcError::Invalid);
            }
            out.push(Tok::Sup(s));
            i = j;
            continue;
        }

        if c.is_alphabetic() || c == 'π' {
            if c == 'π' {
                out.push(Tok::Ident("pi".into()));
                i += 1;
                continue;
            }
            let mut j = i;
            while j < chars.len() && chars[j].is_ascii_alphabetic() {
                j += 1;
            }
            if j == i {
                return Err(CalcError::Invalid);
            }
            let word: String = chars[i..j].iter().collect::<String>().to_lowercase();
            out.push(match (programmer, word.as_str()) {
                (true, "and") => Tok::And,
                (true, "or") => Tok::Or,
                (true, "xor") => Tok::Xor,
                (true, "not") => Tok::Not,
                (true, "shl") => Tok::Shl,
                (true, "shr") => Tok::Shr,
                (_, "sqrt") => Tok::Sqrt,
                (_, "cbrt") => Tok::Cbrt,
                _ => Tok::Ident(word),
            });
            i = j;
            continue;
        }

        let two: String = chars[i..chars.len().min(i + 2)].iter().collect();
        if two == "<<" {
            out.push(Tok::Shl);
            i += 2;
            continue;
        }
        if two == ">>" {
            out.push(Tok::Shr);
            i += 2;
            continue;
        }
        if two == "**" {
            out.push(Tok::Pow);
            i += 2;
            continue;
        }

        out.push(match c {
            '+' => Tok::Plus,
            '-' | '−' | '–' => Tok::Minus,
            '*' | '×' | '·' | '⋅' => Tok::Mul,
            '/' | '÷' | '∕' => Tok::Div,
            '^' if programmer => Tok::Xor,
            '^' => Tok::Pow,
            '%' => Tok::Percent,
            '!' => Tok::Bang,
            '(' => Tok::LParen,
            ')' => Tok::RParen,
            '√' => Tok::Sqrt,
            '∛' => Tok::Cbrt,
            '&' => Tok::And,
            '|' => Tok::Or,
            '~' | '¬' => Tok::Not,
            _ => return Err(CalcError::Invalid),
        });
        i += 1;
    }
    Ok(out)
}

/// In hex, `a`–`f` are digits, but `and` or `abs` are words. A letter starts a
/// word when its run of letters and digits contains a non-hex letter.
fn word_follows(chars: &[char], i: usize) -> bool {
    chars[i..]
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric())
        .any(|c| !c.is_ascii_hexdigit())
}

fn lex_int(chars: &[char], start: usize, radix: u32) -> (Tok, usize) {
    let mut j = start;
    let mut digits = String::new();
    while j < chars.len() {
        let c = chars[j];
        if c.is_digit(radix) {
            digits.push(c.to_ascii_lowercase());
        } else if c == '_' || c == ',' || c == '\u{2009}' {
            // grouping inside a literal
        } else {
            break;
        }
        j += 1;
    }
    (Tok::Num(digits, radix), j)
}

/// A decimal literal: `12`, `1,234.5`, `.5`, `2.5E-3`. Commas are accepted as
/// thousands separators only between digits.
fn lex_decimal(chars: &[char], start: usize) -> CalcResult<(Tok, usize)> {
    let mut j = start;
    let mut s = String::new();
    let mut seen_dot = false;
    while j < chars.len() {
        let c = chars[j];
        if c.is_ascii_digit() {
            s.push(c);
        } else if c == '.' {
            if seen_dot {
                return Err(CalcError::Invalid);
            }
            seen_dot = true;
            s.push('.');
        } else if c == ',' && !seen_dot && chars.get(j + 1).is_some_and(|d| d.is_ascii_digit()) {
            // thousands separator
        } else {
            break;
        }
        j += 1;
    }
    // Exponent: E5, e-3, E+2, only when digits follow.
    if j < chars.len() && (chars[j] == 'e' || chars[j] == 'E') {
        let mut k = j + 1;
        let mut exp = String::new();
        if k < chars.len() && matches!(chars[k], '+' | '-' | '−') {
            if chars[k] != '+' {
                exp.push('-');
            }
            k += 1;
        }
        let digits_start = k;
        while k < chars.len() && chars[k].is_ascii_digit() {
            exp.push(chars[k]);
            k += 1;
        }
        if k > digits_start {
            s.push('E');
            s.push_str(&exp);
            j = k;
        }
    }
    if s == "." {
        return Err(CalcError::Invalid);
    }
    Ok((Tok::Num(s, 10), j))
}
