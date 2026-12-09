use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

use gtk::prelude::*;
use gtk::{gio, glib};

mod engine;
mod session;
mod ui;

const APP_ID: &str = "dev.incog.calculator";

thread_local! {
    /// The window and its state live as long as the process.
    static UI: RefCell<Option<Rc<ui::window::Ui>>> = const { RefCell::new(None) };
}

fn main() -> glib::ExitCode {
    let started = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Command-line evaluation never touches GTK, so it is instant.
    if let Some(i) = args.iter().position(|a| a == "--eval") {
        return cli_eval(&args, i);
    }

    // The software renderer starts faster and uses about half the memory of
    // the GL renderer for a small window (docs/PERFORMANCE.md). Respect a
    // renderer the user chose. This runs before GTK or any thread exists.
    if std::env::var_os("GSK_RENDERER").is_none() {
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }

    let measure = args.iter().any(|a| a == "--measure");
    let screenshot: Option<PathBuf> = args
        .iter()
        .position(|a| a == "--screenshot")
        .map(|i| args.get(i + 1).map_or_else(|| PathBuf::from("docs/review"), PathBuf::from));

    // Measuring and screenshots run their own throwaway instance.
    let flags = if measure || screenshot.is_some() {
        gio::ApplicationFlags::NON_UNIQUE
    } else {
        gio::ApplicationFlags::empty()
    };
    let app = gtk::Application::builder().application_id(APP_ID).flags(flags).build();

    let ms = move || started.elapsed().as_secs_f64() * 1000.0;
    app.connect_startup(move |_| {
        let t = ms();
        ui::load_css();
        if measure {
            eprintln!("startup at {t:.1} ms, css {:.1} ms", ms() - t);
        }
    });
    app.connect_activate(move |app| {
        if let Some(ui) = UI.with_borrow(|u| u.clone()) {
            ui.window.present();
            return;
        }
        let t = ms();
        let ui = ui::window::Ui::new(app, session::Session::default());
        if measure {
            eprintln!("widgets {:.1} ms", ms() - t);
            report_first_frame(&ui.window, started);
        }
        let t = ms();
        ui.window.present();
        if measure {
            eprintln!("present {:.1} ms", ms() - t);
        }
        if let Some(dir) = screenshot.clone() {
            ui::screenshot::run(ui.clone(), dir, ui::screenshot::default_steps());
        }
        UI.with_borrow_mut(|u| *u = Some(ui));
    });

    app.run_with_args::<&str>(&[])
}

/// Print the time from the start of `main` to the first painted frame, then quit.
fn report_first_frame(window: &gtk::ApplicationWindow, started: Instant) {
    let before = Rc::new(std::cell::Cell::new(0.0));
    let b = before.clone();
    window.connect_realize(move |w| {
        let clock = w.frame_clock().expect("realized window has a frame clock");
        let app = w.application();
        let b = b.clone();
        clock.connect_layout(move |_| {
            if b.get() == 0.0 {
                b.set(started.elapsed().as_secs_f64() * 1000.0);
            }
        });
        let b = before.clone();
        clock.connect_after_paint(move |_| {
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            eprintln!("first layout at {:.1} ms, paint {:.1} ms", b.get(), ms - b.get());
            println!("first frame {ms:.1} ms, rss {} MB, cpu {} ms", rss_mb(), cpu_ms());
            if let Some(app) = &app {
                app.quit();
            }
        });
    });
}

/// User plus system CPU time of all threads so far. Other programs competing
/// for the CPU barely move it, so it compares builds more reliably than wall time.
fn cpu_ms() -> String {
    let ticks = std::fs::read_to_string("/proc/self/stat").ok().and_then(|s| {
        // Fields after the parenthesised command name; utime and stime are 14 and 15.
        let rest = &s[s.rfind(')')? + 2..];
        let f: Vec<&str> = rest.split_whitespace().collect();
        Some(f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?)
    });
    // The kernel reports in clock ticks, 100 per second on Linux.
    ticks.map_or_else(|| "?".into(), |t| format!("{}", t * 10))
}

fn rss_mb() -> String {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|kb| kb.parse::<f64>().ok())
        })
        .map(|kb| format!("{:.1}", kb / 1024.0))
        .unwrap_or_else(|| "?".into())
}

/// `calculator --eval "EXPR" [--angle deg|rad]`: print the result, or the
/// error message on stderr with exit status 1.
fn cli_eval(args: &[String], at: usize) -> glib::ExitCode {
    use engine::{Angle, Ctx, Dialect, Value, format};

    let Some(expr) = args.get(at + 1) else {
        eprintln!("calculator: --eval needs an expression");
        return glib::ExitCode::from(2);
    };
    let mut ctx = Ctx::default();
    if let Some(i) = args.iter().position(|a| a == "--angle") {
        ctx.angle = match args.get(i + 1).map(String::as_str) {
            Some("deg") => Angle::Deg,
            Some("rad") => Angle::Rad,
            _ => {
                eprintln!("calculator: --angle takes deg or rad");
                return glib::ExitCode::from(2);
            }
        };
    }
    match engine::evaluate(expr, Dialect::Scientific, &ctx) {
        Ok(Value::Real(n)) => {
            println!("{}", format::display(n));
            glib::ExitCode::SUCCESS
        }
        Ok(Value::Int(v)) => {
            println!("{v}");
            glib::ExitCode::SUCCESS
        }
        Err(e) => {
            let msg = e.message();
            eprintln!("calculator: {}", if msg.is_empty() { "nothing to evaluate".into() } else { msg });
            glib::ExitCode::FAILURE
        }
    }
}
