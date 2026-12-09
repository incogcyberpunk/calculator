//! The process around the window: one instance, closing hides, launching
//! again shows, and a hidden window left alone for ten minutes ends the
//! process. See [`crate::lifecycle`] for the rules.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use gtk::prelude::*;
use gtk::{gio, glib};

use super::window::{Loaded, Ui};
use crate::lifecycle::{self, Decision, Lifecycle, Request, Surface, Timer};
use crate::session::Session;
use crate::store::history;
use crate::store::settings::{self, Settings, State};

/// SIGTERM, SIGINT and SIGHUP delivered on the main loop, through GLib's
/// `g_unix_signal_add_full`, which the Rust bindings do not wrap.
mod signals {
    use std::cell::RefCell;
    use std::os::raw::{c_int, c_uint};

    use gtk::glib::ffi::{GDestroyNotify, GSourceFunc, gboolean, gpointer};

    unsafe extern "C" {
        fn g_unix_signal_add_full(
            priority: c_int,
            signum: c_int,
            handler: GSourceFunc,
            user_data: gpointer,
            notify: GDestroyNotify,
        ) -> c_uint;
    }

    const SIGHUP: c_int = 1;
    const SIGINT: c_int = 2;
    const SIGTERM: c_int = 15;

    thread_local! {
        static HANDLER: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
    }

    unsafe extern "C" fn dispatch(_: gpointer) -> gboolean {
        HANDLER.with_borrow(|h| {
            if let Some(h) = h {
                h();
            }
        });
        1 // keep the source; quitting ends the loop anyway
    }

    /// Run `f` on the main loop when the process is asked to terminate.
    pub fn on_terminate(f: impl Fn() + 'static) {
        HANDLER.with_borrow_mut(|h| *h = Some(Box::new(f)));
        for sig in [SIGTERM, SIGINT, SIGHUP] {
            // SAFETY: `dispatch` matches GSourceFunc and ignores its data.
            unsafe { g_unix_signal_add_full(0, sig, Some(dispatch), std::ptr::null_mut(), None) };
        }
    }
}

pub struct Shell {
    app: gtk::Application,
    ui: RefCell<Option<Rc<Ui>>>,
    life: RefCell<Lifecycle>,
    timer: RefCell<Option<glib::SourceId>>,
    /// False for screenshot and measurement runs, which must not read or
    /// write your history and settings.
    persist: bool,
}

fn now_secs() -> u64 {
    (glib::monotonic_time() / 1_000_000) as u64
}

impl Shell {
    pub fn new(app: &gtk::Application, persist: bool) -> Rc<Shell> {
        let shell = Rc::new(Shell {
            app: app.clone(),
            ui: RefCell::new(None),
            life: RefCell::new(Lifecycle::new(lifecycle::idle_from_env())),
            timer: RefCell::new(None),
            persist,
        });

        // Logging out or `kill` sends SIGTERM; save before going.
        let weak = Rc::downgrade(&shell);
        signals::on_terminate(move || {
            if let Some(s) = weak.upgrade() {
                s.quit();
            }
        });

        // Ctrl+Q really quits; closing the window only hides it.
        let quit = gio::SimpleAction::new("quit", None);
        let weak = Rc::downgrade(&shell);
        quit.connect_activate(move |_, _| {
            if let Some(s) = weak.upgrade() {
                s.quit();
            }
        });
        app.add_action(&quit);
        // `calculator --popup` activates this over D-Bus without loading GTK.
        let popup = gio::SimpleAction::new("popup", None);
        let weak = Rc::downgrade(&shell);
        popup.connect_activate(move |_, _| {
            if let Some(s) = weak.upgrade() {
                s.open(Request::Popup);
            }
        });
        app.add_action(&popup);
        app.set_accels_for_action("app.quit", &["<Control>q"]);
        app.set_accels_for_action("window.close", &["<Control>w"]);
        shell
    }

    pub fn ui(&self) -> Option<Rc<Ui>> {
        self.ui.borrow().clone()
    }

    /// The window, built on first use.
    fn ensure_ui(self: &Rc<Self>) -> Rc<Ui> {
        match self.ui() {
            Some(ui) => ui,
            None => self.build(self.load_session(), Surface::Window),
        }
    }

    fn build(self: &Rc<Self>, loaded: Loaded, surface: Surface) -> Rc<Ui> {
        let ui = Ui::new(&self.app, loaded, self.persist, surface);
        let weak = Rc::downgrade(self);
        ui.window.connect_close_request(move |w| {
            w.set_visible(false);
            if let Some(s) = weak.upgrade() {
                s.on_hidden();
            }
            glib::Propagation::Stop
        });
        self.ui.replace(Some(ui.clone()));
        ui
    }

    fn load_session(&self) -> Loaded {
        let mut settings = Settings::default();
        let mut state = State::default();
        if self.persist {
            if let Some(path) = settings::settings_path() {
                match Settings::load(&path) {
                    Ok(s) => settings = s,
                    Err(e) => eprintln!("calculator: cannot read {}: {e}; using default settings", path.display()),
                }
            }
            if let Some(path) = settings::state_path() {
                match State::load(&path) {
                    Ok(s) => state = s,
                    Err(e) => eprintln!("calculator: cannot read {}: {e}", path.display()),
                }
            }
        }
        let mut session = Session::default();
        session.history_limit = settings.history_limit;
        session.ctx.angle = settings.angle;
        session.mode = state.mode;
        session.base = state.base;
        session.ctx.word = state.word;
        if self.persist
            && let Some(path) = history::path()
        {
            match history::load(&path, session.history_limit) {
                Ok(entries) => session.set_history(entries),
                Err(e) => eprintln!("calculator: cannot read {}: {e}; starting with an empty history", path.display()),
            }
        }
        Loaded { session, settings, state }
    }

    /// Show the ordinary window, building it on first use.
    pub fn present(self: &Rc<Self>) -> Rc<Ui> {
        self.open(Request::Window);
        self.ensure_ui()
    }

    /// Handle a launch: show, hide or swap the surface as [`lifecycle::decide`] says.
    pub fn open(self: &Rc<Self>, request: Request) {
        let current = self.ui().map(|u| (u.surface, u.window.is_visible()));
        match lifecycle::decide(request, current, popup_supported()) {
            Decision::Hide => {
                if let Some(ui) = self.ui() {
                    ui.window.close();
                }
            }
            Decision::Show(surface) => {
                let ui = match self.ui() {
                    Some(ui) => ui,
                    None => self.build(self.load_session(), surface),
                };
                self.show(&ui);
            }
            Decision::Rebuild(surface) => {
                let Some(old) = self.ui.take() else { return };
                old.save();
                // The new window exists before the old one goes, so the
                // application never runs out of windows and quits.
                let ui = self.build(old.take_loaded(), surface);
                self.show(&ui);
                old.window.destroy();
            }
        }
    }

    fn show(self: &Rc<Self>, ui: &Rc<Ui>) {
        if std::env::var_os("CALCULATOR_FRAMES").is_some() && ui.window.frame_clock().is_none() {
            // Development aid: print how many frames were painted each second.
            ui.window.connect_realize(|w| {
                let Some(clock) = w.frame_clock() else { return };
                let count = Rc::new(Cell::new(0u32));
                let c = count.clone();
                clock.connect_after_paint(move |_| c.set(c.get() + 1));
                glib::timeout_add_seconds_local(1, move || {
                    let n = count.replace(0);
                    if n > 0 {
                        eprintln!("frames: {n}/s");
                    }
                    glib::ControlFlow::Continue
                });
            });
        }
        ui.window.present();
        let t = self.life.borrow_mut().shown();
        self.apply(t);
    }

    fn on_hidden(self: &Rc<Self>) {
        if let Some(ui) = self.ui() {
            ui.save();
        }
        let t = self.life.borrow_mut().hidden(now_secs());
        self.apply(t);
    }

    fn apply(self: &Rc<Self>, t: Timer) {
        if std::env::var_os("CALCULATOR_TRACE").is_some() {
            eprintln!("lifecycle {:?} -> {t:?} at {}", self.life.borrow().state, now_secs());
        }
        match t {
            Timer::Keep => {}
            Timer::Cancel => {
                if let Some(id) = self.timer.take() {
                    id.remove();
                }
            }
            Timer::Arm(after) => {
                if let Some(id) = self.timer.take() {
                    id.remove();
                }
                let weak = Rc::downgrade(self);
                let id = glib::timeout_add_seconds_local_once(after.as_secs() as u32, move || {
                    let Some(s) = weak.upgrade() else { return };
                    s.timer.take();
                    let fire = s.life.borrow_mut().timer_fired(now_secs());
                    if std::env::var_os("CALCULATOR_TRACE").is_some() {
                        eprintln!("idle timer fired at {}: quit {fire}", now_secs());
                    }
                    if fire {
                        s.quit();
                    }
                });
                self.timer.replace(Some(id));
            }
        }
    }

    /// Save everything and end the process.
    pub fn quit(&self) {
        if let Some(ui) = self.ui() {
            ui.save();
        }
        self.app.quit();
    }

    /// Handle a launch, local or forwarded from a second process. `measure`
    /// is the start time on the monotonic clock, in microseconds.
    pub fn command_line(self: &Rc<Self>, cmd: &gio::ApplicationCommandLine, measure: Option<i64>) -> glib::ExitCode {
        let args: Vec<String> = cmd.arguments().iter().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
        if args.iter().any(|a| a == "--measure-reopen") {
            return self.measure_reopen(cmd);
        }
        if let Some(started) = measure {
            // Hook the frame clock before the window is realized.
            let ui = self.ensure_ui();
            report_first_frame(&ui.window, started);
        }
        self.open(if args.iter().any(|a| a == "--popup") { Request::Popup } else { Request::Window });
        glib::ExitCode::SUCCESS
    }

    /// `calculator --measure-reopen` against a running instance: hide the
    /// window, show it again, and print on the caller's terminal how long the
    /// running process took from receiving the request to the first frame.
    fn measure_reopen(self: &Rc<Self>, cmd: &gio::ApplicationCommandLine) -> glib::ExitCode {
        let Some(ui) = self.ui().filter(|_| cmd.is_remote()) else {
            cmd.printerr_literal("calculator: not running; start it with `calculator` first\n");
            if !cmd.is_remote() {
                self.app.quit();
            }
            return glib::ExitCode::FAILURE;
        };
        if ui.window.is_visible() {
            ui.window.close();
        }
        let rss_hidden = rss_mb();
        let cmd = cmd.clone();
        let shell = self.clone();
        // Let the unmap reach the compositor before mapping again.
        glib::timeout_add_local_once(std::time::Duration::from_millis(50), move || {
            // A window that has been shown once stays realized while hidden,
            // so its frame clock is there before it maps again.
            let Some(clock) = ui.window.frame_clock() else {
                cmd.printerr_literal("calculator: window has no frame clock\n");
                return;
            };
            let started = Instant::now();
            let handler: Rc<Cell<Option<glib::SignalHandlerId>>> = Rc::default();
            let h = handler.clone();
            let id = clock.connect_after_paint(move |clock| {
                let ms = started.elapsed().as_secs_f64() * 1000.0;
                cmd.print_literal(&format!("reopen {ms:.1} ms, rss hidden {rss_hidden} MB, rss shown {} MB\n", rss_mb()));
                // Disconnecting drops this closure and with it the last
                // reference to the command line, which lets the caller exit.
                if let Some(id) = h.take() {
                    clock.disconnect(id);
                }
            });
            handler.set(Some(id));
            shell.present();
        });
        glib::ExitCode::SUCCESS
    }
}

/// Print the time from `started` (monotonic µs) to the first painted frame, then quit.
fn report_first_frame(window: &gtk::ApplicationWindow, started: i64) {
    window.connect_realize(move |w| {
        let clock = w.frame_clock().expect("realized window has a frame clock");
        let app = w.application();
        clock.connect_after_paint(move |_| {
            let ms = (glib::monotonic_time() - started) as f64 / 1000.0;
            println!("first frame {ms:.1} ms, rss {} MB, cpu {} ms", rss_mb(), cpu_ms());
            if let Some(app) = &app {
                app.quit();
            }
        });
    });
}

pub fn rss_mb() -> String {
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

/// Whether a layer-shell popup can be shown here: a Wayland compositor that
/// implements wlr-layer-shell. X11 and GNOME fall back to the window.
#[cfg(feature = "popup")]
fn popup_supported() -> bool {
    // Checked before is_supported(), which asserts on a non-Wayland display.
    let wayland = gtk::gdk::Display::default().is_some_and(|d| d.type_().name().starts_with("GdkWayland"));
    wayland && super::layer::is_supported()
}

#[cfg(not(feature = "popup"))]
fn popup_supported() -> bool {
    false
}
