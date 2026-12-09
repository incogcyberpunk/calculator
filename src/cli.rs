//! Command-line help and `--eval`, shared by the launcher and the app.

use crate::engine::{self, Angle, Ctx, Dialect, Value, format};

pub const HELP: &str = "\
Usage: calculator [OPTION]

  (no option)             open the calculator, or bring back the running one
  --popup                 open it as a popup under the bar; again to close it
  --eval EXPR             print the value of EXPR and exit
  --angle deg|rad         angle unit for --eval (default deg)
  --help                  show this help

For development:
  --measure               time a cold start to the first frame, then exit
  --measure-reopen        time reopening the running instance
  --screenshot [DIR]      save PNGs of the main states (default docs/review)
";

/// `--eval EXPR [--angle deg|rad]`: print the result, or the error on stderr.
/// Returns the exit status: 0 for a result, 1 for an error, 2 for bad usage.
pub fn eval(args: &[String]) -> u8 {
    let at = args.iter().position(|a| a == "--eval").unwrap_or(0);
    let Some(expr) = args.get(at + 1) else {
        eprintln!("calculator: --eval needs an expression");
        return 2;
    };
    let mut ctx = Ctx::default();
    if let Some(i) = args.iter().position(|a| a == "--angle") {
        ctx.angle = match args.get(i + 1).map(String::as_str) {
            Some("deg") => Angle::Deg,
            Some("rad") => Angle::Rad,
            _ => {
                eprintln!("calculator: --angle takes deg or rad");
                return 2;
            }
        };
    }
    match engine::evaluate(expr, Dialect::Scientific, &ctx) {
        Ok(Value::Real(n)) => {
            println!("{}", format::display(n));
            0
        }
        Ok(Value::Int(v)) => {
            println!("{v}");
            0
        }
        Err(e) => {
            let msg = e.message();
            eprintln!("calculator: {}", if msg.is_empty() { "nothing to evaluate".into() } else { msg });
            1
        }
    }
}
