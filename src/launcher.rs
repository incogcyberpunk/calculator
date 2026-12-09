//! `calculator`: the command you run.
//!
//! Loading GTK costs about 27 ms before `main` even starts, which a second
//! launch would spend only to send one D-Bus message to the running window.
//! This binary links GIO alone. When the calculator is already running it asks
//! that process to show its window and exits; otherwise it replaces itself
//! with `calculator-app`, which lives in the same directory.

use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};

use calculator::{APP_ID, APP_PATH, T0_ENV, cli};
use glib::prelude::*;

/// `CALCULATOR_TRACE=1` prints where a launch spends its time.
const TRACE_ENV: &str = "CALCULATOR_TRACE";

fn main() -> ExitCode {
    let t0 = glib::monotonic_time();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let trace = std::env::var_os(TRACE_ENV).is_some();

    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{}", cli::HELP);
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--eval") {
        return ExitCode::from(cli::eval(&args));
    }
    // The two launches a bar or keybind makes go straight to the running
    // instance; anything else, or no instance, goes to the app.
    let handoff = match args.as_slice() {
        [] => Some(None),
        [p] if p == "--popup" => Some(Some("popup")),
        _ => None,
    };
    if let Some(action) = handoff {
        let r = activate_running(action, trace, t0);
        if trace {
            eprintln!("activate {:?} after {:.1} ms", r.as_ref().map(|_| ()), ms_since(t0));
        }
        if r.is_ok() {
            return ExitCode::SUCCESS;
        }
    }

    let app = match std::env::current_exe() {
        Ok(exe) => exe.with_file_name("calculator-app"),
        Err(e) => {
            eprintln!("calculator: cannot find my own path: {e}");
            return ExitCode::FAILURE;
        }
    };
    let err = Command::new(&app).args(&args).env(T0_ENV, t0.to_string()).exec();
    eprintln!("calculator: cannot start {}: {err}", app.display());
    ExitCode::FAILURE
}

fn ms_since(t0: i64) -> f64 {
    (glib::monotonic_time() - t0) as f64 / 1000.0
}

/// Ask a running instance to show its window, or with `action` to run that
/// application action (`popup` toggles the popup). Fails when none is running.
fn activate_running(action: Option<&str>, trace: bool, t0: i64) -> Result<(), glib::Error> {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)?;
    if trace {
        eprintln!("bus connected after {:.1} ms", ms_since(t0));
    }
    // Pass on the launcher's activation token, so the compositor lets the
    // window take focus as it would for a newly started program.
    let platform = glib::VariantDict::new(None);
    if let Ok(token) = std::env::var("XDG_ACTIVATION_TOKEN") {
        platform.insert("activation-token", token);
    }
    if let Ok(id) = std::env::var("DESKTOP_STARTUP_ID") {
        platform.insert("desktop-startup-id", id);
    }
    let (method, args) = match action {
        None => ("Activate", glib::Variant::tuple_from_iter([platform.end()])),
        Some(name) => (
            "ActivateAction",
            glib::Variant::tuple_from_iter([
                name.to_variant(),
                glib::Variant::array_from_iter_with_type(glib::VariantTy::VARIANT, Vec::<glib::Variant>::new()),
                platform.end(),
            ]),
        ),
    };
    bus.call_sync(
        Some(APP_ID),
        APP_PATH,
        "org.freedesktop.Application",
        method,
        Some(&args),
        None,
        // Never let the bus try to start a service for this name.
        gio::DBusCallFlags::NO_AUTO_START,
        2000,
        gio::Cancellable::NONE,
    )?;
    Ok(())
}
