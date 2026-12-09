use super::*;
use super::parser::BinOp;

fn ctx() -> Ctx {
    Ctx::default()
}

/// Evaluate in scientific degree mode and format for display.
fn ev(s: &str) -> String {
    ev_with(s, &ctx())
}

fn ev_with(s: &str, ctx: &Ctx) -> String {
    match evaluate(s, Dialect::Scientific, ctx) {
        Ok(Value::Real(n)) => format::display(n),
        Ok(v) => panic!("unexpected {v:?}"),
        Err(e) => format!("error: {e:?}"),
    }
}

fn rad() -> Ctx {
    Ctx { angle: Angle::Rad, ..Ctx::default() }
}

// ---- exact decimal arithmetic ----

#[test]
fn decimal_is_exact() {
    assert_eq!(ev("0.1+0.2"), "0.3");
    assert_eq!(ev("0.1+0.2-0.3"), "0");
    assert_eq!(ev("1/3*3"), "1");
    assert_eq!(ev("2/3*3"), "2");
    assert_eq!(ev("1.1*1.1"), "1.21");
    assert_eq!(ev("0.3-0.1"), "0.2");
    assert_eq!(ev("1/3"), "0.3333333333333333");
}

#[test]
fn precedence() {
    assert_eq!(ev("-2^2"), "−4");
    assert_eq!(ev("(-2)^2"), "4");
    assert_eq!(ev("2^3^2"), "512");
    assert_eq!(ev("2+3×4"), "14");
    assert_eq!(ev("10-4-3"), "3");
    assert_eq!(ev("100/10/5"), "2");
    assert_eq!(ev("2^-1"), "0.5");
    assert_eq!(ev("2×-3"), "−6");
    assert_eq!(ev("--3"), "3");
}

#[test]
fn implicit_multiplication() {
    assert_eq!(ev("2(3+4)"), "14");
    assert_eq!(ev("(2)(3)"), "6");
    assert_eq!(ev("2π"), ev("2×π"));
    // Binds tighter than division: 1/2π is 1/(2π).
    assert_eq!(ev("1/2π"), ev("1/(2×π)"));
    assert_eq!(ev("1/2π"), "0.1591549430918953");
    assert_eq!(ev("2sin(30)"), "1");
    assert_eq!(ev("3e"), ev("3×e"));
    assert_eq!(ev("2 3"), "error: Invalid");
}

#[test]
fn percent_follows_gnome() {
    assert_eq!(ev("50+10%"), "55");
    assert_eq!(ev("50-10%"), "45");
    assert_eq!(ev("50×10%"), "5");
    assert_eq!(ev("50÷10%"), "500");
    assert_eq!(ev("10%"), "0.1");
}

#[test]
fn errors() {
    assert_eq!(ev("1/0"), "error: DivideByZero");
    assert_eq!(ev("2+"), "error: Incomplete");
    assert_eq!(ev("sin"), "error: Incomplete");
    assert_eq!(ev("("), "error: Incomplete");
    assert_eq!(ev(""), "error: Empty");
    assert_eq!(ev("   "), "error: Empty");
    assert_eq!(ev("2)"), "error: Invalid");
    assert_eq!(ev("×3"), "error: Invalid");
    assert_eq!(ev("3..4"), "error: Invalid");
    assert_eq!(ev("foo(2)"), "error: Unknown(\"foo\")");
    assert_eq!(ev("0^-1"), "error: DivideByZero");
    assert_eq!(ev("(-8)^0.5"), "error: Domain");
    assert_eq!(ev("10^400"), "error: TooLarge");
}

#[test]
fn missing_close_parens_are_supplied() {
    assert_eq!(ev("sin(30"), "0.5");
    assert_eq!(ev("2×(3+4"), "14");
    assert_eq!(ev("((1+2)×3"), "9");
}

#[test]
fn beyond_decimal_range_uses_f64() {
    assert_eq!(ev("10^30"), "1×10³⁰");
    assert_eq!(ev("10^30/10^28"), "100");
    assert_eq!(ev("2^100"), "1.26765060022823×10³⁰");
    assert_eq!(ev("1E-30"), "1×10⁻³⁰");
    assert_eq!(ev("0.1^20"), "1×10⁻²⁰");
    assert_eq!(ev("1E-15×1E-15"), "1×10⁻³⁰");
}

#[test]
fn unicode_and_ascii_operators() {
    assert_eq!(ev("6×7"), "42");
    assert_eq!(ev("6*7"), "42");
    assert_eq!(ev("8÷2"), "4");
    assert_eq!(ev("8/2"), "4");
    assert_eq!(ev("8−2"), "6");
    assert_eq!(ev("2**3"), "8");
    assert_eq!(ev("3²"), "9");
    assert_eq!(ev("2³"), "8");
    assert_eq!(ev("2⁻¹"), "0.5");
    assert_eq!(ev("10⁻³"), "0.001");
    assert_eq!(ev("-3²"), "−9");
    assert_eq!(ev("1,234+1"), "1,235");
    assert_eq!(ev(".5+.25"), "0.75");
    assert_eq!(ev("2.5E3"), "2,500");
    assert_eq!(ev("2.5e-3"), "0.0025");
}

#[test]
fn modulo_is_floored() {
    assert_eq!(ev("7 mod 3"), "1");
    assert_eq!(ev("-7 mod 3"), "2");
    assert_eq!(ev("7 mod -3"), "−2");
    assert_eq!(ev("5.5 mod 2"), "1.5");
    assert_eq!(ev("1 mod 0"), "error: DivideByZero");
}

// ---- functions, constants, angles ----

#[test]
fn trig_in_degrees() {
    assert_eq!(ev("sin(30)"), "0.5");
    assert_eq!(ev("cos(90)"), "0");
    assert_eq!(ev("tan(45)"), "1");
    assert_eq!(ev("sin(180)"), "0");
    assert_eq!(ev("cos(60)"), "0.5");
    assert_eq!(ev("sin(3600030)"), "0.5");
    assert_eq!(ev("asin(0.5)"), "30");
    assert_eq!(ev("acos(0)"), "90");
    assert_eq!(ev("atan(1)"), "45");
    assert_eq!(ev("sin(30)+cos(60)-1"), "0");
}

#[test]
fn trig_in_radians() {
    let r = rad();
    assert_eq!(ev_with("sin(π)", &r), "0");
    assert_eq!(ev_with("cos(π)", &r), "−1");
    assert_eq!(ev_with("sin(π/6)", &r), "0.5");
    assert_eq!(ev_with("sin(1E-20)", &r), "1×10⁻²⁰");
    // f64 all the way, so 15 digits rather than the 16 of exact π.
    assert_eq!(ev_with("atan(1)×4", &r), "3.14159265358979");
}

#[test]
fn domain_errors() {
    assert_eq!(ev("tan(90)"), "error: Domain");
    assert_eq!(ev("tan(270)"), "error: Domain");
    assert_eq!(ev("tan(-90)"), "error: Domain");
    assert_eq!(ev("asin(2)"), "error: Domain");
    assert_eq!(ev("ln(0)"), "error: Domain");
    assert_eq!(ev("ln(-1)"), "error: Domain");
    assert_eq!(ev("log(0)"), "error: Domain");
    assert_eq!(ev("√(-4)"), "error: Domain");
    assert_eq!(ev("acosh(0.5)"), "error: Domain");
    assert_eq!(ev("atanh(1)"), "error: Domain");
}

#[test]
fn factorial() {
    assert_eq!(ev("5!"), "120");
    assert_eq!(ev("0!"), "1");
    // 27! = 10888869450418352160768000000, exact in decimal.
    let n = match evaluate("27!", Dialect::Scientific, &ctx()) {
        Ok(Value::Real(Num::Dec(d))) => d.to_string(),
        other => panic!("{other:?}"),
    };
    assert_eq!(n, "10888869450418352160768000000");
    assert_eq!(ev("28!"), "3.04888344611714×10²⁹");
    assert_eq!(ev("170!"), "7.25741561530799×10³⁰⁶");
    assert_eq!(ev("171!"), "error: TooLarge");
    assert_eq!(ev("2.5!"), "error: Domain");
    assert_eq!(ev("(-1)!"), "error: Domain");
    assert_eq!(ev("-3!"), "−6");
}

#[test]
fn constants_and_roots() {
    assert_eq!(ev("π"), "3.141592653589793");
    assert_eq!(ev("e"), "2.718281828459045");
    assert_eq!(ev("2π"), "6.283185307179586");
    assert_eq!(ev("√2"), "1.4142135623731");
    assert_eq!(ev("√2×√2"), "2");
    assert_eq!(ev("√4"), "2");
    assert_eq!(ev("√2π"), ev("√2×π"));
    assert_eq!(ev("√(2π)"), "2.506628274631");
    assert_eq!(ev("∛27"), "3");
    assert_eq!(ev("∛(-8)"), "−2");
    assert_eq!(ev("sqrt(9)"), "3");
    assert_eq!(ev("ln(e)"), "1");
    assert_eq!(ev("log(1000)"), "3");
    assert_eq!(ev("exp(0)"), "1");
    assert_eq!(ev("abs(-2.5)"), "2.5");
    assert_eq!(ev("4^0.5"), "2");
}

#[test]
fn function_argument_binding() {
    // With parentheses the function takes exactly the group.
    assert_eq!(ev("sin(30)^2"), "0.25");
    assert_eq!(ev("sin(30)×2"), "1");
    // Without, it takes the next term, powers included.
    assert_eq!(ev("√4^2"), ev("√16"));
    assert_eq!(ev("sin 30 + 1"), "1.5");
    assert_eq!(ev("sin30"), "0.5");
}

#[test]
fn ans_and_carry() {
    let mut c = ctx();
    c.ans = Some(Value::Real(Num::from_int(42)));
    assert_eq!(ev_with("ans+1", &c), "43");
    assert_eq!(ev_with("2ans", &c), "84");

    // 1/3 is shown and continued as 0.3333333333333333, but the exact value
    // stays behind it.
    let third = match evaluate("1/3", Dialect::Scientific, &ctx()) {
        Ok(v) => v,
        Err(e) => panic!("{e:?}"),
    };
    let shown = match &third {
        Value::Real(n) => format::raw(*n),
        _ => unreachable!(),
    };
    assert_eq!(shown, "0.3333333333333333");
    c.carry = Some((shown.clone(), third));
    assert_eq!(ev_with(&format!("{shown}×3"), &c), "1");
    // Typing more digits makes it a different number.
    assert_eq!(ev_with(&format!("{shown}5×3"), &c), "1");
    assert_eq!(ev_with(&format!("{shown}5"), &c), "0.3333333333333334");
}

#[test]
fn last_operation_for_repeat() {
    let e = parse("2+3", Dialect::Scientific, &ctx()).unwrap();
    let (op, rhs) = parser::last_operation(&e).unwrap();
    assert_eq!(op, BinOp::Add);
    assert_eq!(eval_expr(&rhs, Dialect::Scientific, &ctx()), Ok(Value::Real(Num::from_int(3))));
    assert!(parser::last_operation(&parse("5", Dialect::Scientific, &ctx()).unwrap()).is_none());
}

// ---- formatting ----

#[test]
fn display_format() {
    use rust_decimal::Decimal;
    let d = |s: &str| format::display(Num::Dec(s.parse::<Decimal>().unwrap()));
    assert_eq!(d("0"), "0");
    assert_eq!(d("1234567"), "1,234,567");
    assert_eq!(d("-1234.5"), "−1,234.5");
    assert_eq!(d("1000"), "1,000");
    assert_eq!(d("0.001"), "0.001");
    assert_eq!(d("0.000000001"), "0.000000001");
    assert_eq!(d("0.0000000001"), "1×10⁻¹⁰");
    assert_eq!(d("1.50"), "1.5");
    assert_eq!(d("9999999999999999"), "9,999,999,999,999,999");
    assert_eq!(d("12345678901234567"), "1.234567890123457×10¹⁶");
    assert_eq!(d("0.12345678901234567"), "0.1234567890123457");
    assert_eq!(format::display(Num::Float(6.02214076e23)), "6.02214076×10²³");
    assert_eq!(format::display(Num::Float(-1.5e-12)), "−1.5×10⁻¹²");
    assert_eq!(format::display(Num::Float(0.1 + 0.2)), "0.3");
}

#[test]
fn raw_format_round_trips() {
    for s in ["0", "1234567", "-1234.5", "0.001", "1E-30", "6.02214076E23", "-2.5E-12", "1/7", "2^100"] {
        let v = match evaluate(s, Dialect::Scientific, &ctx()) {
            Ok(Value::Real(n)) => n,
            other => panic!("{s}: {other:?}"),
        };
        let r = format::raw(v);
        assert!(!r.contains(',') && !r.contains('−') && !r.contains('×'), "{r}");
        let back = match evaluate(&r, Dialect::Scientific, &ctx()) {
            Ok(Value::Real(n)) => n,
            other => panic!("{r}: {other:?}"),
        };
        assert_eq!(format::display(back), format::display(v), "{s} -> {r}");
    }
}

// ---- programmer mode ----

fn pv(s: &str, base: Base, word: Word) -> Result<u64, CalcError> {
    let c = Ctx { word, ..Ctx::default() };
    match evaluate(s, Dialect::Programmer(base), &c) {
        Ok(Value::Int(v)) => Ok(v),
        Ok(v) => panic!("{v:?}"),
        Err(e) => Err(e),
    }
}

const I64: Word = Word { bits: 64, signed: true };
const U8: Word = Word { bits: 8, signed: false };
const I8: Word = Word { bits: 8, signed: true };

#[test]
fn programmer_bitwise() {
    assert_eq!(pv("0xFF & 0x0F", Base::Dec, I64), Ok(0x0F));
    assert_eq!(pv("FF & 0F", Base::Hex, I64), Ok(0x0F));
    assert_eq!(pv("ff and f", Base::Hex, I64), Ok(0x0F));
    assert_eq!(pv("0b1010 | 0b0101", Base::Dec, I64), Ok(0b1111));
    assert_eq!(pv("6 ^ 3", Base::Dec, I64), Ok(5));
    assert_eq!(pv("6 xor 3", Base::Dec, I64), Ok(5));
    assert_eq!(pv("1 << 4", Base::Dec, I64), Ok(16));
    assert_eq!(pv("256 >> 4", Base::Dec, I64), Ok(16));
    assert_eq!(pv("1 | 2 & 3", Base::Dec, I64), Ok(3));
    assert_eq!(pv("1 + 2 << 1", Base::Dec, I64), Ok(6));
}

#[test]
fn programmer_word_sizes() {
    assert_eq!(pv("~0", Base::Dec, U8), Ok(255));
    let v = pv("~0", Base::Dec, I8).unwrap();
    assert_eq!(prog::signed_value(v, I8), -1);
    assert_eq!(format::int(v, Base::Dec, I8, true), "−1");
    assert_eq!(format::int(v, Base::Hex, I8, true), "FF");
    let min = pv("1<<63", Base::Dec, I64).unwrap();
    assert_eq!(prog::signed_value(min, I64), i64::MIN as i128);
    assert_eq!(pv("255+1", Base::Dec, U8), Ok(0));
    assert_eq!(prog::signed_value(pv("127+1", Base::Dec, I8).unwrap(), I8), -128);
    assert_eq!(pv("256", Base::Dec, U8), Err(CalcError::TooLarge));
    assert_eq!(pv("FF", Base::Hex, I8).map(|v| prog::signed_value(v, I8)), Ok(-1));
    assert_eq!(pv("-1 >> 1", Base::Dec, I8).map(|v| prog::signed_value(v, I8)), Ok(-1));
    assert_eq!(pv("255 >> 1", Base::Dec, U8), Ok(127));
}

#[test]
fn programmer_division_and_errors() {
    assert_eq!(pv("7/2", Base::Dec, I64), Ok(3));
    assert_eq!(pv("-7/2", Base::Dec, I64).map(|v| prog::signed_value(v, I64)), Ok(-3));
    assert_eq!(pv("7 mod 3", Base::Dec, I64), Ok(1));
    assert_eq!(pv("5/0", Base::Dec, I64), Err(CalcError::DivideByZero));
    assert_eq!(pv("1.5", Base::Dec, I64), Err(CalcError::Invalid));
    assert_eq!(pv("12", Base::Bin, I64), Err(CalcError::Invalid));
    assert_eq!(pv("sin(1)", Base::Dec, I64), Err(CalcError::Invalid));
    assert_eq!(pv("5!", Base::Dec, I64), Ok(120));
    assert_eq!(pv("2³", Base::Dec, I64), Ok(8));
}

#[test]
fn programmer_truncates_reals() {
    use rust_decimal::Decimal;
    let n = Num::Dec("3.7".parse::<Decimal>().unwrap());
    assert_eq!(prog::from_real(n, I64), (3, true));
    let n = Num::Dec("-3.7".parse::<Decimal>().unwrap());
    assert_eq!(prog::signed_value(prog::from_real(n, I64).0, I64), -3);
    assert_eq!(prog::from_real(Num::from_int(5), I64), (5, false));
}

#[test]
fn programmer_formats() {
    let w = Word { bits: 16, signed: false };
    assert_eq!(format::int(0xFF, Base::Bin, w, true), "1111 1111");
    assert_eq!(format::int(0xFF, Base::Oct, w, true), "377");
    assert_eq!(format::int(0xBEEF, Base::Hex, w, true), "BEEF");
    assert_eq!(format::int(0x1BEEF, Base::Hex, Word { bits: 32, signed: false }, true), "1 BEEF");
    assert_eq!(format::int(1234567, Base::Dec, Word { bits: 32, signed: false }, true), "1,234,567");
}
