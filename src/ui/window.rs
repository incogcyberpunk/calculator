//! The calculator window: header, tape, input, result and keypad, and the
//! wiring between them and the [`Session`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gtk::prelude::*;
use gtk::{gdk, glib};

use super::keypad::{self, Action, Key};
use super::result_view::{Kind, ResultView};
use crate::engine::{Angle, Value};
use crate::session::{Commit, Entry, Session, Show};
use crate::store::history;
use crate::store::settings::{self, Settings, State};

/// What the window starts from: the session (history loaded) and the
/// settings and remembered state it was built with.
pub struct Loaded {
    pub session: Session,
    pub settings: Settings,
    pub state: State,
}

pub struct Ui {
    pub window: gtk::ApplicationWindow,
    pub session: RefCell<Session>,
    pub text: gtk::Text,
    pub result: ResultView,
    pub tape: gtk::ListBox,
    pub tape_scroll: gtk::ScrolledWindow,
    pub angle: gtk::Button,
    pub menu: gtk::MenuButton,
    pub toast: gtk::Label,
    pub settings: RefCell<Settings>,
    /// The state as last written, to skip writing it when nothing changed.
    saved_state: RefCell<State>,
    /// GTK's animation setting as the desktop had it before reduce motion.
    desktop_animations: bool,
    pub keys: RefCell<Vec<Key>>,
    pub second: Rc<Cell<bool>>,
    /// Set while the program itself edits the text, so the insert handler
    /// passes text through untouched.
    raw_edit: Cell<bool>,
    /// Cleared for insertions that must not continue from the last result.
    allow_continue: Cell<bool>,
    /// While set, real keyboard and pointer input is ignored. Screenshot runs
    /// drive the window themselves and must not pick up stray keys from
    /// whatever you were typing when the window appeared.
    pub locked: Cell<bool>,
    toast_timer: RefCell<Option<glib::SourceId>>,
    /// Whether history and settings are read from and written to disk.
    persist: bool,
    save_timer: RefCell<Option<glib::SourceId>>,
    /// A failed save is reported once, not on every calculation.
    save_failed: Cell<bool>,
    /// This Ui, for timers started from `&self` methods.
    me: RefCell<std::rc::Weak<Ui>>,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl Ui {
    pub fn new(app: &gtk::Application, loaded: Loaded, persist: bool) -> Rc<Ui> {
        let Loaded { session, settings, state } = loaded;
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Calculator")
            .default_width(440)
            .default_height(620)
            .resizable(false)
            .build();
        window.add_css_class("calculator");

        // ---- header ----
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        header.add_css_class("header");
        let modes = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        modes.add_css_class("modes");
        let sci = gtk::ToggleButton::with_label("Scientific");
        let prog = gtk::ToggleButton::with_label("Programmer");
        prog.set_group(Some(&sci));
        sci.set_active(true);
        prog.set_sensitive(false);
        prog.set_tooltip_text(Some("Programmer mode  Ctrl+M"));
        for b in [&sci, &prog] {
            b.set_focus_on_click(false);
            modes.append(b);
        }
        header.append(&modes);
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        header.append(&spacer);
        let angle = gtk::Button::new();
        angle.add_css_class("pill");
        angle.set_focus_on_click(false);
        header.append(&angle);
        let menu = gtk::MenuButton::new();
        menu.set_icon_name("open-menu-symbolic");
        menu.add_css_class("flat-icon");
        menu.set_tooltip_text(Some("Settings  Ctrl+,"));
        menu.set_focus_on_click(false);
        menu.update_property(&[gtk::accessible::Property::Label("Settings")]);
        header.append(&menu);
        header.append(&gtk::WindowControls::new(gtk::PackType::End));
        let handle = gtk::WindowHandle::new();
        handle.set_child(Some(&header));
        window.set_titlebar(Some(&handle));

        // ---- display ----
        let tape = gtk::ListBox::new();
        tape.add_css_class("tape");
        tape.set_selection_mode(gtk::SelectionMode::None);
        tape.set_valign(gtk::Align::End);
        let tape_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            // Scrolls with the wheel or touchpad; a scrollbar on a ledger is noise.
            .vscrollbar_policy(gtk::PolicyType::External)
            .vexpand(true)
            .child(&tape)
            .build();
        tape_scroll.add_css_class("tape-scroll");
        // Rows scrolling up fade out under the header instead of being cut.
        let fade = gtk::Box::new(gtk::Orientation::Vertical, 0);
        fade.add_css_class("tape-fade");
        fade.set_valign(gtk::Align::Start);
        fade.set_can_target(false);
        let tape_overlay = gtk::Overlay::new();
        tape_overlay.set_child(Some(&tape_scroll));
        tape_overlay.add_overlay(&fade);

        let text = gtk::Text::new();
        text.add_css_class("input");
        text.set_alignment(1.0);
        text.set_hexpand(true);
        text.update_property(&[gtk::accessible::Property::Label("Expression")]);

        let result = ResultView::default();
        result.set(Kind::Idle, "0");

        let display = gtk::Box::new(gtk::Orientation::Vertical, 0);
        display.add_css_class("display");
        display.set_vexpand(true);
        display.append(&tape_overlay);
        display.append(&text);
        display.append(&result);

        let toast = gtk::Label::new(None);
        toast.add_css_class("toast");
        toast.set_halign(gtk::Align::Center);
        toast.set_valign(gtk::Align::Start);
        toast.set_can_target(false);
        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&display));
        overlay.add_overlay(&toast);

        // ---- keypad ----
        let grid = gtk::Grid::new();
        grid.add_css_class("keypad");
        grid.set_row_homogeneous(true);
        grid.set_column_homogeneous(true);
        grid.set_row_spacing(6);
        grid.set_column_spacing(6);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&overlay);
        root.append(&grid);
        window.set_child(Some(&root));

        let ui = Rc::new(Ui {
            window,
            session: RefCell::new(session),
            text,
            result,
            tape,
            tape_scroll,
            angle,
            menu,
            toast,
            settings: RefCell::new(settings),
            saved_state: RefCell::new(state),
            desktop_animations: gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations()),
            keys: RefCell::new(Vec::new()),
            second: Rc::new(Cell::new(false)),
            raw_edit: Cell::new(false),
            allow_continue: Cell::new(true),
            locked: Cell::new(false),
            toast_timer: RefCell::new(None),
            persist,
            save_timer: RefCell::new(None),
            save_failed: Cell::new(false),
            me: RefCell::new(std::rc::Weak::new()),
        });
        ui.me.replace(Rc::downgrade(&ui));

        let weak = Rc::downgrade(&ui);
        let on: keypad::OnAction = Rc::new(move |a| {
            if let Some(ui) = weak.upgrade() {
                ui.action(a);
            }
        });
        let mut keys = keypad::build(&grid, &keypad::SCI_FUNCTIONS, 3, 0, ui.second.clone(), on.clone());
        keys.extend(keypad::build(&grid, &keypad::NUMBERS, 4, 3, ui.second.clone(), on));
        // A quiet gutter between the function block and the number block.
        for k in keys.iter().filter(|k| k.def.class == "fn") {
            k.button.add_css_class("block-fn");
        }
        ui.keys.replace(keys);

        ui.connect();
        ui.apply_motion();
        ui.show_angle();
        ui.rebuild_tape();
        ui.refresh();
        ui
    }

    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.text.connect_changed(move |t| {
            if let Some(ui) = weak.upgrade() {
                ui.session.borrow_mut().set_input(&t.text());
                ui.refresh();
            }
        });

        let weak = Rc::downgrade(self);
        self.text.connect_insert_text(move |t, inserted, pos| {
            let Some(ui) = weak.upgrade() else { return };
            if ui.raw_edit.get() {
                return;
            }
            let current = t.text();
            let cleaned = if ui.allow_continue.get() {
                ui.session.borrow_mut().prepare_insert(&current, inserted)
            } else {
                crate::session::clean_insert(inserted)
            };
            if cleaned != inserted {
                t.stop_signal_emission_by_name("insert-text");
                ui.raw_edit.set(true);
                t.insert_text(&cleaned, pos);
                ui.raw_edit.set(false);
            }
        });

        let weak = Rc::downgrade(self);
        self.tape.connect_row_activated(move |_, row| {
            let Some(ui) = weak.upgrade() else { return };
            let raw = {
                let s = ui.session.borrow();
                s.history.get(row.index() as usize).map(|e| e.raw.clone())
            };
            if let Some(raw) = raw {
                ui.insert_value(&raw);
            }
        });

        let weak = Rc::downgrade(self);
        self.angle.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.toggle_angle();
            }
        });

        // The settings popover is built the first time it opens.
        let weak = Rc::downgrade(self);
        self.menu.set_create_popup_func(move |menu| {
            if menu.popover().is_none()
                && let Some(ui) = weak.upgrade()
            {
                menu.set_popover(Some(&super::settings::build(&ui)));
            }
        });
        // Give the keyboard back to the input when the popover closes.
        let weak = Rc::downgrade(self);
        self.menu.connect_active_notify(move |m| {
            if !m.is_active()
                && let Some(ui) = weak.upgrade()
            {
                ui.text.grab_focus_without_selecting();
            }
        });

        // The newest tape row stays in view as rows are added; see scroll_tape_to_end.
        let weak = Rc::downgrade(self);
        self.tape_scroll.connect_map(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.scroll_tape_to_end();
            }
        });

        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, keyval, _, state| {
            let Some(ui) = weak.upgrade() else { return glib::Propagation::Proceed };
            if ui.locked.get() {
                return glib::Propagation::Stop;
            }
            ui.key(keyval, state)
        });
        self.window.add_controller(keys);

        let weak = Rc::downgrade(self);
        self.window.connect_map(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.text.grab_focus();
            }
        });
    }

    fn key(&self, keyval: gdk::Key, state: gdk::ModifierType) -> glib::Propagation {
        use gdk::Key as K;
        // Keys belong to the settings popover while it is open.
        if self.menu.popover().is_some_and(|p| p.is_visible()) {
            return glib::Propagation::Proceed;
        }
        let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
        let alt = state.contains(gdk::ModifierType::ALT_MASK);
        let on_text = self.text.has_focus();
        let stop = glib::Propagation::Stop;
        match keyval {
            K::Return | K::KP_Enter | K::ISO_Enter | K::space if !on_text && self.focus_activates() => {
                glib::Propagation::Proceed
            }
            K::Return | K::KP_Enter | K::ISO_Enter | K::equal | K::KP_Equal if !ctrl && !alt => {
                self.commit();
                stop
            }
            K::Escape => {
                let busy = !self.text.text().is_empty() || !matches!(self.session.borrow().show, Show::Idle);
                if busy {
                    self.action(Action::Clear);
                } else {
                    self.window.close();
                }
                stop
            }
            K::Up | K::Down if !ctrl && !alt => {
                let current = self.text.text().to_string();
                let next = self.session.borrow_mut().recall(keyval == K::Up, &current);
                if let Some(t) = next {
                    self.set_text(&t, None);
                }
                stop
            }
            K::BackSpace if ctrl => {
                self.action(Action::Clear);
                stop
            }
            K::BackSpace if !alt => {
                self.action(Action::Backspace);
                stop
            }
            K::c | K::C if ctrl && !self.has_selection() => {
                self.copy_result();
                stop
            }
            K::d | K::D if ctrl => {
                self.toggle_angle();
                stop
            }
            K::comma if ctrl => {
                self.menu.popup();
                stop
            }
            _ if !on_text && !ctrl && !alt => {
                // Typing while a key has keyboard focus still types.
                match keyval.to_unicode().filter(|c| !c.is_control() && *c != ' ') {
                    Some(c) => {
                        self.text.grab_focus_without_selecting();
                        self.insert(&c.to_string());
                        stop
                    }
                    None => glib::Propagation::Proceed,
                }
            }
            _ => glib::Propagation::Proceed,
        }
    }

    /// Keyboard focus is on something Enter or Space should press: a key, a
    /// header control or a tape row.
    fn focus_activates(&self) -> bool {
        gtk::prelude::GtkWindowExt::focus(&self.window)
            .is_some_and(|w| w.is::<gtk::Button>() || w.is::<gtk::ListBoxRow>())
    }

    fn has_selection(&self) -> bool {
        self.text.selection_bounds().is_some_and(|(a, b)| a != b)
    }

    pub fn action(&self, a: Action) {
        match a {
            Action::Insert(s) => self.insert(s),
            Action::Backspace => {
                let text = self.text.text().to_string();
                let sel = self.text.selection_bounds().map(|(a, b)| (a as usize, b as usize));
                let cursor = self.text.position() as usize;
                let (t, c) = Session::backspace(&text, cursor, sel);
                self.set_text(&t, Some(c));
            }
            Action::Clear => {
                self.session.borrow_mut().clear();
                self.set_text("", None);
                self.refresh();
            }
            Action::Sign => {
                let text = self.text.text().to_string();
                let cursor = self.text.position() as usize;
                let (t, c) = self.session.borrow_mut().toggle_sign(&text, cursor);
                self.set_text(&t, Some(c));
            }
            Action::Equals => self.commit(),
            Action::Second => {
                let on = !self.second.get();
                self.second.set(on);
                for k in self.keys.borrow().iter() {
                    k.set_second(on);
                }
            }
        }
    }

    /// Insert at the cursor, replacing any selection, through the same
    /// cleaning as typed text.
    pub fn insert(&self, s: &str) {
        self.text.delete_selection();
        let mut pos = self.text.position();
        self.text.insert_text(s, &mut pos);
        self.text.set_position(pos);
    }

    /// Insert a value from the tape. A negative value next to a number is
    /// wrapped in parentheses so it multiplies rather than subtracts.
    fn insert_value(&self, raw: &str) {
        let text = self.text.text();
        let cursor = self.text.position() as usize;
        let prev = text.chars().nth(cursor.wrapping_sub(1));
        let wrap = raw.starts_with('-') && prev.is_some_and(|c| c.is_alphanumeric() || c == ')' || c == '.');
        let s = if wrap { format!("({raw})") } else { raw.to_string() };
        self.allow_continue.set(false);
        self.insert(&s);
        self.allow_continue.set(true);
    }

    /// Replace the whole text without cleaning; `cursor` defaults to the end.
    pub fn set_text(&self, s: &str, cursor: Option<usize>) {
        self.raw_edit.set(true);
        self.text.set_text(s);
        self.raw_edit.set(false);
        let end = s.chars().count();
        self.text.set_position(cursor.unwrap_or(end).min(end) as i32);
        // set_text with the same text emits nothing; keep the model in step.
        self.session.borrow_mut().set_input(s);
        self.refresh();
    }

    pub fn commit(&self) {
        let outcome = self.session.borrow_mut().commit(now());
        match outcome {
            Commit::Done | Commit::Repeated => {
                self.set_text("", None);
                let entry = self.session.borrow().history.last().cloned();
                if let Some(e) = entry {
                    self.append_tape(&e);
                    self.text.announce(&format!("equals {}", e.display), gtk::AccessibleAnnouncementPriority::Medium);
                }
                self.sync_tape_len();
                self.schedule_save();
            }
            Commit::Failed(e) => {
                self.refresh();
                self.text.announce(&e.message(), gtk::AccessibleAnnouncementPriority::High);
            }
            Commit::Nothing => {}
        }
    }

    pub fn refresh(&self) {
        let s = self.session.borrow();
        match &s.show {
            Show::Idle => self.result.set(Kind::Idle, "0"),
            Show::Preview(v) => self.result.set(Kind::Preview, &s.display(v)),
            Show::Result(v) => self.result.set(Kind::Result, &s.display(v)),
            Show::Error(e) => self.result.set(Kind::Error, &e.message()),
        }
    }

    fn tape_row(e: &Entry) -> gtk::ListBoxRow {
        let expr = gtk::Label::new(Some(&e.expr));
        expr.add_css_class("expr");
        expr.set_xalign(0.0);
        expr.set_hexpand(true);
        expr.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let value = gtk::Label::new(Some(&e.display));
        value.add_css_class("value");
        value.set_xalign(1.0);
        let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row_box.append(&expr);
        row_box.append(&value);
        let row = gtk::ListBoxRow::new();
        row.set_child(Some(&row_box));
        row.set_cursor_from_name(Some("pointer"));
        row.set_tooltip_text(Some("Insert this result"));
        row.update_property(&[gtk::accessible::Property::Label(&format!("{} equals {}", e.expr, e.display))]);
        row
    }

    fn append_tape(&self, e: &Entry) {
        self.tape.append(&Self::tape_row(e));
        self.scroll_tape_to_end();
    }

    /// Scroll to the newest row once the next frame has laid it out. Setting
    /// the value earlier is clamped against the old height and lost.
    pub fn scroll_tape_to_end(&self) {
        let Some(clock) = self.tape_scroll.frame_clock() else { return };
        let adj = self.tape_scroll.vadjustment();
        let handler: Rc<Cell<Option<glib::SignalHandlerId>>> = Rc::default();
        let h = handler.clone();
        let id = clock.connect_after_paint(move |clock| {
            adj.set_value(adj.upper() - adj.page_size());
            if let Some(id) = h.take() {
                clock.disconnect(id);
            }
        });
        handler.set(Some(id));
        self.tape_scroll.queue_allocate();
    }

    /// Drop rows the history limit already dropped from the model.
    fn sync_tape_len(&self) {
        let want = self.session.borrow().history.len() as i32;
        let mut have = 0;
        while self.tape.row_at_index(have).is_some() {
            have += 1;
        }
        for _ in want..have {
            if let Some(first) = self.tape.row_at_index(0) {
                self.tape.remove(&first);
            }
        }
    }

    pub fn rebuild_tape(&self) {
        self.tape.remove_all();
        {
            let s = self.session.borrow();
            for e in &s.history {
                self.tape.append(&Self::tape_row(e));
            }
        }
        self.scroll_tape_to_end();
    }

    pub fn toggle_angle(&self) {
        let next = match self.session.borrow().ctx.angle {
            Angle::Deg => Angle::Rad,
            Angle::Rad => Angle::Deg,
        };
        self.session.borrow_mut().set_angle(next);
        self.show_angle();
        self.refresh();
    }

    fn show_angle(&self) {
        let deg = self.session.borrow().ctx.angle == Angle::Deg;
        self.angle.set_label(if deg { "DEG" } else { "RAD" });
        self.angle.set_tooltip_text(Some(if deg { "Angles in degrees  Ctrl+D" } else { "Angles in radians  Ctrl+D" }));
        self.angle.update_property(&[gtk::accessible::Property::Label(if deg {
            "Angle unit: degrees"
        } else {
            "Angle unit: radians"
        })]);
    }

    /// Change settings from the popover: apply, then save.
    pub fn update_settings(&self, f: impl FnOnce(&mut Settings)) {
        let before = self.settings.borrow().clone();
        f(&mut self.settings.borrow_mut());
        let now = self.settings.borrow().clone();
        if now == before {
            return;
        }
        if now.reduce_motion != before.reduce_motion {
            self.apply_motion();
        }
        if now.history_limit != before.history_limit {
            self.session.borrow_mut().set_history_limit(now.history_limit);
            self.sync_tape_len();
            self.schedule_save();
        }
        // The start-up angle is only for the next start; this session keeps
        // whatever the DEG button says.
        if self.persist
            && let Some(path) = settings::settings_path()
            && let Err(e) = now.save(&path)
        {
            eprintln!("calculator: cannot save settings to {}: {e}", path.display());
        }
    }

    /// Reduce motion sets GTK's own animation switch for this process, so CSS
    /// transitions and our own animations stop together.
    fn apply_motion(&self) {
        let on = settings::animations_enabled(self.desktop_animations, self.settings.borrow().reduce_motion);
        if let Some(s) = gtk::Settings::default()
            && s.is_gtk_enable_animations() != on
        {
            s.set_gtk_enable_animations(on);
        }
    }

    pub fn clear_history(&self) -> usize {
        let n = self.session.borrow_mut().clear_history();
        self.tape.remove_all();
        self.save();
        n
    }

    fn copy_result(&self) {
        let raw = {
            let s = self.session.borrow();
            s.current_value().map(|v| match v {
                Value::Real(_) => s.raw(v),
                Value::Int(_) => s.raw(v),
            })
        };
        if let Some(raw) = raw {
            self.window.clipboard().set_text(&raw);
            self.show_toast(&format!("Copied {raw}"));
        }
    }

    pub fn show_toast(&self, msg: &str) {
        self.toast.set_label(msg);
        self.toast.add_css_class("shown");
        if let Some(id) = self.toast_timer.take() {
            id.remove();
        }
        let toast = self.toast.clone();
        let id = glib::timeout_add_local_once(std::time::Duration::from_millis(1400), move || {
            toast.remove_css_class("shown");
        });
        self.toast_timer.replace(Some(id));
    }
}

impl Ui {
    /// Mode, base and word size, written only when they changed.
    fn save_state(&self) {
        let state = {
            let s = self.session.borrow();
            let mut st = self.saved_state.borrow().clone();
            st.mode = s.mode;
            st.base = s.base;
            st.word = s.ctx.word;
            st
        };
        if state == *self.saved_state.borrow() {
            return;
        }
        let Some(path) = settings::state_path() else { return };
        match state.save(&path) {
            Ok(()) => {
                self.saved_state.replace(state);
            }
            Err(e) => eprintln!("calculator: cannot save state to {}: {e}", path.display()),
        }
    }

    /// Save a moment after the last calculation, so a burst of them is one
    /// write and a crash loses at most that moment.
    fn schedule_save(&self) {
        if !self.persist || self.save_timer.borrow().is_some() {
            return;
        }
        let weak = self.me.borrow().clone();
        let id = glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || {
            if let Some(ui) = weak.upgrade() {
                ui.save_timer.take();
                ui.save();
            }
        });
        self.save_timer.replace(Some(id));
    }

    /// Write the history if it changed, and the remembered state. Called
    /// after calculations, when the window hides, and before the process exits.
    pub fn save(&self) {
        if let Some(id) = self.save_timer.take() {
            id.remove();
        }
        if !self.persist {
            return;
        }
        self.save_state();
        if !self.session.borrow().history_dirty {
            return;
        }
        let Some(path) = history::path() else { return };
        let result = history::save(&path, &self.session.borrow().history);
        match result {
            Ok(()) => {
                self.session.borrow_mut().history_dirty = false;
                self.save_failed.set(false);
            }
            Err(e) => {
                if !self.save_failed.replace(true) {
                    eprintln!("calculator: cannot save history to {}: {e}; keeping it in memory", path.display());
                }
            }
        }
    }
}
