//! `calculator-app`: the GTK application. Normally started by the
//! `calculator` launcher, which hands over to an already running instance
//! without loading GTK at all.

use std::path::PathBuf;
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gio, glib};

use calculator::{APP_ID, T0_ENV, cli, engine, lifecycle, motion, session, store};

mod ui;

fn main() -> glib::ExitCode {
    // Count from the launcher's start when it passed one.
    let started = std::env::var(T0_ENV)
        .ok()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or_else(glib::monotonic_time);
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{}", cli::HELP);
        return glib::ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "--eval") {
        return glib::ExitCode::from(cli::eval(&args));
    }

    // The software renderer starts faster and uses about half the memory of
    // the GL renderer for a small window (docs/PERFORMANCE.md). Respect a
    // renderer the user chose. This runs before GTK or any thread exists.
    if std::env::var_os("GSK_RENDERER").is_none() {
        unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    }

    let measure = args.iter().any(|a| a == "--measure");
    let screenshot: Option<PathBuf> = args.iter().position(|a| a == "--screenshot").map(|i| {
        args.get(i + 1).filter(|a| !a.starts_with("--")).map_or_else(|| PathBuf::from("docs/review"), PathBuf::from)
    });

    // Measuring and screenshots run their own throwaway instance; everything
    // else goes to the running one if there is one.
    let mut flags = gio::ApplicationFlags::HANDLES_COMMAND_LINE;
    if measure || screenshot.is_some() {
        flags |= gio::ApplicationFlags::NON_UNIQUE;
    }
    let app = gtk::Application::builder().application_id(APP_ID).flags(flags).build();

    // Runs only in the process that owns the window.
    app.connect_startup(|_| ui::load_css());

    let shell: Rc<std::cell::OnceCell<Rc<ui::app::Shell>>> = Rc::default();
    let persist = !measure && screenshot.is_none();
    let get = {
        let shell = shell.clone();
        move |app: &gtk::Application| shell.get_or_init(|| ui::app::Shell::new(app, persist)).clone()
    };

    let g = get.clone();
    app.connect_command_line(move |app, cmd| {
        let shell = g(app);
        if let Some(dir) = screenshot.clone() {
            let ui = shell.present();
            ui::screenshot::run(ui, dir, ui::screenshot::default_steps());
            return glib::ExitCode::SUCCESS;
        }
        shell.command_line(cmd, measure.then_some(started))
    });
    // A launch forwarded by the `calculator` launcher, or D-Bus activation.
    app.connect_activate(move |app| {
        get(app).present();
    });

    let argv: Vec<String> = std::env::args().collect();
    app.run_with_args(&argv)
}
