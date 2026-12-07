use std::time::Instant;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

mod engine;

const APP_ID: &str = "dev.incog.calculator";

fn main() -> glib::ExitCode {
    let started = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Command-line evaluation never touches GTK, so it is instant.
    if let Some(i) = args.iter().position(|a| a == "--eval") {
        return cli_eval(&args, i);
    }

    // The software renderer starts faster and uses about half the memory of
    // the GL renderer for a small window (measured in nepali-patro). Respect a
    // renderer the user chose. This runs before GTK or any thread exists.
    if std::env::var_os("GSK_RENDERER").is_none() {
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }

    let measure = args.iter().any(|a| a == "--measure");

    let flags = if measure {
        gio::ApplicationFlags::NON_UNIQUE
    } else {
        gio::ApplicationFlags::empty()
    };
    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(flags)
        .build();

    app.connect_startup(move |_| {
        if measure {
            eprintln!("startup {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
        }
        load_css();
        if measure {
            eprintln!("css {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
        }
    });
    app.connect_activate(move |app| {
        if measure {
            eprintln!("activate {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
        }
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Calculator")
            .default_width(440)
            .default_height(620)
            .resizable(false)
            .build();
        if measure {
            report_first_frame(&window, started);
        }
        window.present();
    });

    app.run_with_args::<&str>(&[])
}

fn load_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(include_str!("style.css"));
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().expect("no display"),
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

/// Print the time from the start of `main` to the first painted frame, then quit.
fn report_first_frame(window: &gtk::ApplicationWindow, started: Instant) {
    window.connect_realize(move |w| {
        let clock = w.frame_clock().expect("realized window has a frame clock");
        let app = w.application();
        clock.connect_after_paint(move |_| {
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            println!("first frame {ms:.1} ms, rss {} MB", rss_mb());
            if let Some(app) = &app {
                app.quit();
            }
        });
    });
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
