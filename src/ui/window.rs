//! The calculator window: header, tape, input, result and keypad, and the
//! wiring between them and the [`Session`].

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gtk::prelude::*;
use gtk::{gdk, glib};

use super::history::HistoryList;
use super::keypad::{self, Action, Key};
use super::programmer::Panel;
use super::result_view::{Kind, ResultView};
use crate::engine::{Angle, Base, Value, Word};
use crate::lifecycle::Surface;
use crate::session::{Commit, Entry, Mode, Session, Show};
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
    /// An ordinary window, or the layer-shell popup.
    pub surface: Surface,
    pub session: RefCell<Session>,
    pub text: gtk::Text,
    pub result: ResultView,
    pub tape: gtk::ListBox,
    /// Moves the whole tape up as a new row arrives.
    tape_shift: super::anim::Shift,
    tape_anim: RefCell<super::anim::Handle>,
    pub tape_scroll: gtk::ScrolledWindow,
    pub angle: gtk::Button,
    pub menu: gtk::MenuButton,
    /// Opens the history popover.
    history_button: gtk::MenuButton,
    history_popover: RefCell<Option<Rc<HistoryList>>>,
    /// The history panel beside the calculator, in wide windows.
    side: gtk::Revealer,
    side_list: RefCell<Option<Rc<HistoryList>>>,
    /// The window is wide enough for the side panel.
    wide: Cell<bool>,
    /// Ctrl+H hid the side panel; it stays hidden until Ctrl+H again.
    side_hidden: Cell<bool>,
    sci_button: gtk::ToggleButton,
    prog_button: gtk::ToggleButton,
    /// Programmer word size and signedness, as a pill like `i64`.
    pub word_button: gtk::MenuButton,
    /// Programmer mode: show the value as bits instead of in four bases.
    pub bits_button: gtk::ToggleButton,
    /// The two function blocks; the programmer one is built on first use.
    fn_stack: gtk::Stack,
    prog_keys: RefCell<Vec<Key>>,
    panel: RefCell<Option<Panel>>,
    panel_revealer: gtk::Revealer,
    /// Set while the program moves toggles itself, so their handlers stay quiet.
    syncing: Cell<bool>,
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

/// Below this width the window has no room for the history side panel.
const SIDE_MIN_WIDTH: i32 = 760;

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl Ui {
    pub fn new(app: &gtk::Application, loaded: Loaded, persist: bool, surface: Surface) -> Rc<Ui> {
        let Loaded { session, settings, state } = loaded;
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Calculator")
            .default_width(440)
            .default_height(620)
            // Resizable: a fixed size (min = max) makes tiling WMs float the window.
            .resizable(true)
            .build();
        window.add_css_class("calculator");
        if surface == Surface::Popup {
            make_popup(&window);
        }

        // ---- header ----
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        header.add_css_class("header");
        let modes = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        modes.add_css_class("modes");
        let sci = gtk::ToggleButton::with_label("Scientific");
        let prog = gtk::ToggleButton::with_label("Programmer");
        prog.set_group(Some(&sci));
        sci.set_active(true);
        sci.set_tooltip_text(Some("Scientific mode  Ctrl+M"));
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
        let word_button = gtk::MenuButton::new();
        word_button.add_css_class("pill");
        word_button.set_focus_on_click(false);
        word_button.set_visible(false);
        header.append(&word_button);
        let bits_button = gtk::ToggleButton::with_label("Bits");
        bits_button.add_css_class("pill");
        bits_button.set_focus_on_click(false);
        bits_button.set_tooltip_text(Some("Show the bits  Ctrl+B"));
        bits_button.set_visible(false);
        header.append(&bits_button);
        let history_button = gtk::MenuButton::new();
        history_button.set_icon_name("document-open-recent-symbolic");
        history_button.add_css_class("flat-icon");
        history_button.set_tooltip_text(Some("History  Ctrl+H"));
        history_button.set_focus_on_click(false);
        history_button.update_property(&[gtk::accessible::Property::Label("History")]);
        header.append(&history_button);
        let menu = gtk::MenuButton::new();
        menu.set_icon_name("open-menu-symbolic");
        menu.add_css_class("flat-icon");
        menu.set_tooltip_text(Some("Settings  Ctrl+,"));
        menu.set_focus_on_click(false);
        menu.update_property(&[gtk::accessible::Property::Label("Settings")]);
        header.append(&menu);
        let handle = gtk::WindowHandle::new();
        handle.set_child(Some(&header));
        let popup = surface == Surface::Popup;
        if popup {
            // A layer surface is undecorated: GTK shows no titlebar and no
            // window controls, so the header goes in the content with its own
            // close button.
            let close = gtk::Button::from_icon_name("window-close-symbolic");
            close.add_css_class("close");
            close.set_focus_on_click(false);
            close.set_tooltip_text(Some("Close  Esc"));
            close.update_property(&[gtk::accessible::Property::Label("Close")]);
            close.set_action_name(Some("window.close"));
            header.append(&close);
        } else {
            header.append(&gtk::WindowControls::new(gtk::PackType::End));
            window.set_titlebar(Some(&handle));
        }

        // ---- display ----
        let tape = gtk::ListBox::new();
        tape.add_css_class("tape");
        tape.set_selection_mode(gtk::SelectionMode::None);
        let tape_shift = super::anim::Shift::new(&tape);
        tape_shift.set_valign(gtk::Align::End);
        let tape_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            // Scrolls with the wheel or touchpad; a scrollbar on a ledger is noise.
            .vscrollbar_policy(gtk::PolicyType::External)
            .vexpand(true)
            .child(&tape_shift)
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

        let panel_revealer = gtk::Revealer::new();
        panel_revealer.set_transition_type(gtk::RevealerTransitionType::SlideUp);
        panel_revealer.set_transition_duration(220);

        let display = gtk::Box::new(gtk::Orientation::Vertical, 0);
        display.add_css_class("display");
        display.set_vexpand(true);
        display.append(&tape_overlay);
        display.append(&panel_revealer);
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
        let fn_stack = gtk::Stack::new();
        fn_stack.set_transition_type(gtk::StackTransitionType::SlideLeftRight);
        fn_stack.set_transition_duration(220);
        grid.attach(&fn_stack, 0, 0, 3, 5);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        if popup {
            root.append(&handle);
        }
        root.append(&overlay);
        root.append(&grid);
        root.set_hexpand(true);
        let side = gtk::Revealer::new();
        side.set_transition_type(gtk::RevealerTransitionType::SlideLeft);
        side.set_transition_duration(220);
        side.add_css_class("history-side");
        let outer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        outer.append(&root);
        outer.append(&side);
        window.set_child(Some(&outer));

        let typed = session.input.clone();
        let ui = Rc::new(Ui {
            window,
            surface,
            session: RefCell::new(session),
            text,
            result,
            tape,
            tape_shift,
            tape_anim: RefCell::new(Default::default()),
            tape_scroll,
            angle,
            menu,
            history_button,
            history_popover: RefCell::new(None),
            side,
            side_list: RefCell::new(None),
            wide: Cell::new(false),
            side_hidden: Cell::new(false),
            sci_button: sci,
            prog_button: prog,
            word_button,
            bits_button,
            fn_stack,
            prog_keys: RefCell::new(Vec::new()),
            panel: RefCell::new(None),
            panel_revealer,
            syncing: Cell::new(false),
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
        let sci_grid = block_grid();
        let mut keys = keypad::build(&sci_grid, &keypad::SCI_FUNCTIONS, 3, 0, on.clone());
        ui.fn_stack.add_named(&sci_grid, Some("sci"));
        keys.extend(keypad::build(&grid, &keypad::NUMBERS, 4, 3, on));
        ui.keys.replace(keys);

        ui.connect();
        ui.apply_motion();
        ui.show_angle();
        ui.rebuild_tape();
        ui.apply_mode();
        // A rebuilt window carries on with what was typed.
        if !typed.is_empty() {
            ui.raw_edit.set(true);
            ui.text.set_text(&typed);
            ui.raw_edit.set(false);
            ui.text.set_position(-1);
        }
        ui
    }

    /// Hand the session, settings and state to a replacement window.
    pub fn take_loaded(&self) -> Loaded {
        Loaded {
            session: std::mem::take(&mut *self.session.borrow_mut()),
            settings: self.settings.borrow().clone(),
            state: self.saved_state.borrow().clone(),
        }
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
            if inserted.chars().count() == 1 {
                ui.flash_char(&crate::session::clean_insert(inserted));
            }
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
            let text = {
                let s = ui.session.borrow();
                // The tape shows the newest rows of the history, all or (after Ctrl+L) some.
                let first = s.history.len().saturating_sub(ui.tape_len());
                s.history.get(first + row.index() as usize).and_then(|e| s.insertable(e))
            };
            if let Some(text) = text {
                ui.insert_value(&text);
            }
        });

        let weak = Rc::downgrade(self);
        self.angle.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.toggle_angle();
            }
        });

        let weak = Rc::downgrade(self);
        self.prog_button.connect_toggled(move |b| {
            if let Some(ui) = weak.upgrade()
                && !ui.syncing.get()
            {
                ui.set_mode(if b.is_active() { Mode::Programmer } else { Mode::Scientific });
            }
        });
        let weak = Rc::downgrade(self);
        self.bits_button.connect_toggled(move |b| {
            if let Some(ui) = weak.upgrade()
                && let Some(panel) = &*ui.panel.borrow()
            {
                panel.show_bits(b.is_active());
            }
        });
        let weak = Rc::downgrade(self);
        self.word_button.set_create_popup_func(move |menu| {
            if menu.popover().is_none()
                && let Some(ui) = weak.upgrade()
            {
                menu.set_popover(Some(&ui.word_popover()));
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
        // The history popover is built the first time it opens, and refilled
        // with an empty search every time.
        let weak = Rc::downgrade(self);
        self.history_button.set_create_popup_func(move |button| {
            let Some(ui) = weak.upgrade() else { return };
            if button.popover().is_none() {
                let popover = gtk::Popover::new();
                popover.add_css_class("settings-popover");
                popover.add_css_class("history-popover");
                let pop = popover.downgrade();
                let list = HistoryList::new(&ui, move || {
                    if let Some(p) = pop.upgrade() {
                        p.popdown();
                    }
                });
                popover.set_child(Some(&list.root));
                ui.history_popover.replace(Some(list));
                button.set_popover(Some(&popover));
            }
            if let Some(list) = &*ui.history_popover.borrow() {
                list.search.set_text("");
                list.fill(&ui);
                list.search.grab_focus();
            }
        });
        let weak = Rc::downgrade(self);
        self.history_button.connect_active_notify(move |m| {
            if !m.is_active()
                && let Some(ui) = weak.upgrade()
            {
                ui.text.grab_focus_without_selecting();
            }
        });

        // The side panel follows the window's real width, which is the
        // surface's: a tiling WM resizes that and leaves default-width alone.
        let weak = Rc::downgrade(self);
        self.window.connect_realize(move |w| {
            let Some(surface) = w.surface() else { return };
            let weak = weak.clone();
            surface.connect_width_notify(move |surface| {
                if let Some(ui) = weak.upgrade() {
                    ui.wide.set(ui.surface == Surface::Window && surface.width() >= SIDE_MIN_WIDTH);
                    ui.update_side();
                }
            });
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
        if std::env::var_os("CALCULATOR_TRACE").is_some() {
            self.window.connect_is_active_notify(|w| eprintln!("window active: {}", w.is_active()));
        }
    }

    fn key(&self, keyval: gdk::Key, state: gdk::ModifierType) -> glib::Propagation {
        use gdk::Key as K;
        // Keys belong to a popover while one is open.
        let open = |m: &gtk::MenuButton| m.popover().is_some_and(|p| p.is_visible());
        if open(&self.menu) || open(&self.word_button) || open(&self.history_button) {
            return glib::Propagation::Proceed;
        }
        let ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
        // Keys belong to the side panel while it has focus; Escape leaves it.
        let in_side = gtk::prelude::GtkWindowExt::focus(&self.window).is_some_and(|w| w.is_ancestor(&self.side));
        if in_side && !(ctrl && matches!(keyval, gdk::Key::h | gdk::Key::H)) {
            if keyval == gdk::Key::Escape {
                self.text.grab_focus_without_selecting();
                return glib::Propagation::Stop;
            }
            return glib::Propagation::Proceed;
        }
        let alt = state.contains(gdk::ModifierType::ALT_MASK);
        let on_text = self.text.has_focus();
        let stop = glib::Propagation::Stop;
        match keyval {
            K::Return | K::KP_Enter | K::ISO_Enter | K::space if !on_text && self.focus_activates() => {
                glib::Propagation::Proceed
            }
            K::Return | K::KP_Enter | K::ISO_Enter | K::equal | K::KP_Equal if !ctrl && !alt => {
                self.flash(Action::Equals);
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
            // Like a terminal's Ctrl+L: an empty tape, the history kept for Up/Down.
            K::l | K::L if ctrl => {
                self.tape.remove_all();
                stop
            }
            K::h | K::H if ctrl => {
                if let Some(me) = self.me.borrow().upgrade() {
                    me.toggle_history();
                }
                stop
            }
            K::BackSpace if !alt => {
                self.flash(Action::Backspace);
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
            K::m | K::M if ctrl => {
                let next = match self.session.borrow().mode {
                    Mode::Scientific => Mode::Programmer,
                    Mode::Programmer => Mode::Scientific,
                };
                self.set_mode(next);
                stop
            }
            K::b | K::B if ctrl && self.is_programmer() => {
                self.bits_button.set_active(!self.bits_button.is_active());
                stop
            }
            K::h | K::H | K::d | K::D | K::o | K::O | K::b | K::B if alt && self.is_programmer() => {
                let base = match keyval.to_lower() {
                    K::h => Base::Hex,
                    K::d => Base::Dec,
                    K::o => Base::Oct,
                    _ => Base::Bin,
                };
                self.set_base(base);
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
    pub(super) fn insert_value(&self, raw: &str) {
        let text = self.text.text();
        let cursor = self.text.position() as usize;
        let prev = text.chars().nth(cursor.wrapping_sub(1));
        let wrap = raw.starts_with('−') && prev.is_some_and(|c| c.is_alphanumeric() || c == ')' || c == '.');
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
        let t0 = glib::monotonic_time();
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
                self.refresh_history();
                self.schedule_save();
            }
            Commit::Failed(e) => {
                self.refresh();
                self.text.announce(&e.message(), gtk::AccessibleAnnouncementPriority::High);
            }
            Commit::Nothing => {}
        }
        if std::env::var_os("CALCULATOR_TRACE").is_some() {
            eprintln!("commit handled in {:.1} ms", (glib::monotonic_time() - t0) as f64 / 1000.0);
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
        if s.mode == Mode::Programmer
            && let Some(panel) = &*self.panel.borrow()
        {
            panel.update(s.int_value(), s.base, s.ctx.word);
        }
    }

    pub(super) fn tape_row(e: &Entry) -> gtk::ListBoxRow {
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
        // Programmer results name their base, so `DEAD 0000` still reads
        // right after switching base or mode.
        if e.mode == Mode::Programmer {
            let tag = gtk::Label::new(Some(match e.base {
                Base::Hex => "HEX",
                Base::Dec => "DEC",
                Base::Oct => "OCT",
                Base::Bin => "BIN",
            }));
            tag.add_css_class("tag");
            row_box.append(&tag);
        }
        row_box.append(&value);
        let row = gtk::ListBoxRow::new();
        row.set_child(Some(&row_box));
        row.set_cursor_from_name(Some("pointer"));
        row.set_tooltip_text(Some("Insert this result"));
        row.update_property(&[gtk::accessible::Property::Label(&format!("{} equals {}", e.expr, e.display))]);
        row
    }

    /// Add a row at the bottom. The tape is drawn one row lower and glides
    /// up into place, so the expression appears to rise out of the input
    /// line into the tape, and older rows move up with it.
    fn append_tape(&self, e: &Entry) {
        let row = Self::tape_row(e);
        self.tape.append(&row);
        self.scroll_tape_to_end();
        let (_, h, _, _) = row.measure(gtk::Orientation::Vertical, self.tape.width().max(1));
        let shift = self.tape_shift.clone();
        self.tape_anim.borrow().cancel();
        shift.set_offset(h as f64);
        let h = h as f64;
        let handle = super::anim::run(&self.tape_shift, std::time::Duration::from_millis(260), "tape", move |p| {
            shift.set_offset(h * (1.0 - crate::motion::ease_out_expo(p)));
        });
        self.tape_anim.replace(handle);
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

    fn tape_len(&self) -> usize {
        let mut have = 0;
        while self.tape.row_at_index(have).is_some() {
            have += 1;
        }
        have as usize
    }

    /// Drop rows the history limit already dropped from the model.
    fn sync_tape_len(&self) {
        let want = self.session.borrow().history.len();
        for _ in want..self.tape_len() {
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
            self.refresh_history();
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

    /// Show the side panel when the window is wide and Ctrl+H has not hidden it.
    fn update_side(self: &Rc<Self>) {
        let show = self.wide.get() && !self.side_hidden.get();
        if show && self.side_list.borrow().is_none() {
            let list = HistoryList::new(self, || {});
            self.side.set_child(Some(&list.root));
            self.side_list.replace(Some(list));
        } else if show && !self.side.reveals_child() {
            self.refresh_history();
        }
        self.side.set_reveal_child(show);
    }

    /// Ctrl+H: in a wide window, show or hide the side panel; otherwise
    /// open the history popover.
    fn toggle_history(self: &Rc<Self>) {
        if self.wide.get() {
            self.side_hidden.set(!self.side_hidden.get());
            self.update_side();
        } else {
            self.history_button.popup();
        }
    }

    /// Bring whichever history lists are on screen up to date.
    fn refresh_history(&self) {
        if self.side.reveals_child()
            && let Some(list) = &*self.side_list.borrow()
        {
            list.fill(self);
        }
        if self.history_button.popover().is_some_and(|p| p.is_visible())
            && let Some(list) = &*self.history_popover.borrow()
        {
            list.fill(self);
        }
    }

    pub fn clear_history(&self) -> usize {
        let n = self.session.borrow_mut().clear_history();
        self.tape.remove_all();
        self.refresh_history();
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

/// A 3×5 grid for a function block, spaced like the keypad around it.
fn block_grid() -> gtk::Grid {
    let g = gtk::Grid::new();
    g.set_row_homogeneous(true);
    g.set_column_homogeneous(true);
    g.set_row_spacing(6);
    g.set_column_spacing(6);
    g
}

fn word_label(w: Word) -> String {
    format!("{}{}", if w.signed { 'i' } else { 'u' }, w.bits)
}

/// Programmer mode.
impl Ui {
    pub fn is_programmer(&self) -> bool {
        self.session.borrow().mode == Mode::Programmer
    }

    pub fn set_mode(&self, mode: Mode) {
        let notice = self.session.borrow_mut().set_mode(mode);
        self.set_text("", None);
        self.apply_mode();
        // The control that switched modes may now be hidden; typing goes on.
        self.text.grab_focus_without_selecting();
        if let Some(n) = notice {
            self.show_toast(&n);
        }
    }

    pub fn set_base(&self, base: Base) {
        let text = self.session.borrow_mut().set_base(base);
        if let Some(t) = text {
            self.set_text(&t, None);
        }
        self.apply_keys();
        self.refresh();
    }

    pub fn set_word(&self, word: Word) {
        self.session.borrow_mut().set_word(word);
        self.word_button.set_label(&word_label(word));
        self.refresh();
    }

    fn toggle_bit(&self, i: u32) {
        let text = self.session.borrow_mut().toggle_bit(i);
        if let Some(t) = text {
            self.set_text(&t, None);
        }
    }

    /// Build the programmer keys and panel the first time they are needed.
    fn ensure_programmer(&self) {
        if self.panel.borrow().is_some() {
            return;
        }
        let weak = self.me.borrow().clone();
        let on: keypad::OnAction = Rc::new(move |a| {
            if let Some(ui) = weak.upgrade() {
                ui.action(a);
            }
        });
        let grid = block_grid();
        let keys = keypad::build(&grid, &keypad::PROG_FUNCTIONS, 3, 0, on);
        self.fn_stack.add_named(&grid, Some("prog"));
        self.prog_keys.replace(keys);

        let (w1, w2) = (self.me.borrow().clone(), self.me.borrow().clone());
        let panel = Panel::new(
            Rc::new(move |b| {
                if let Some(ui) = w1.upgrade() {
                    ui.set_base(b);
                }
            }),
            Rc::new(move |i| {
                if let Some(ui) = w2.upgrade() {
                    ui.toggle_bit(i);
                }
            }),
        );
        panel.show_bits(self.bits_button.is_active());
        self.panel_revealer.set_child(Some(&panel.root));
        self.panel.replace(Some(panel));
    }

    /// Bring every part of the window in line with the current mode.
    fn apply_mode(&self) {
        let (mode, word) = {
            let s = self.session.borrow();
            (s.mode, s.ctx.word)
        };
        let prog = mode == Mode::Programmer;
        if prog {
            self.ensure_programmer();
            self.window.add_css_class("programmer");
        } else {
            self.window.remove_css_class("programmer");
        }
        self.syncing.set(true);
        self.prog_button.set_active(prog);
        self.sci_button.set_active(!prog);
        self.syncing.set(false);
        self.angle.set_visible(!prog);
        self.word_button.set_visible(prog);
        self.bits_button.set_visible(prog);
        self.word_button.set_label(&word_label(word));
        self.word_button.set_tooltip_text(Some("Word size and signedness"));
        self.fn_stack.set_visible_child_name(if prog { "prog" } else { "sci" });
        self.panel_revealer.set_reveal_child(prog);
        self.apply_keys();
        self.refresh();
    }

    /// Shared keys: their face in this mode and which digits the base allows.
    fn apply_keys(&self) {
        let (mode, base) = {
            let s = self.session.borrow();
            (s.mode, s.base)
        };
        for k in self.keys.borrow().iter().chain(self.prog_keys.borrow().iter()) {
            k.set_mode(mode, base);
        }
    }

    /// Word size and signedness, as two segmented rows.
    fn word_popover(&self) -> gtk::Popover {
        let word = self.session.borrow().ctx.word;
        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        list.add_css_class("settings");

        let sizes = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        sizes.add_css_class("segmented");
        let mut first: Option<gtk::ToggleButton> = None;
        for bits in [8u32, 16, 32, 64] {
            let b = gtk::ToggleButton::with_label(&bits.to_string());
            b.set_group(first.as_ref());
            b.set_active(bits == word.bits);
            b.update_property(&[gtk::accessible::Property::Label(&format!("{bits} bits"))]);
            let weak = self.me.borrow().clone();
            b.connect_toggled(move |b| {
                if b.is_active()
                    && let Some(ui) = weak.upgrade()
                {
                    let w = ui.session.borrow().ctx.word;
                    ui.set_word(Word { bits, ..w });
                }
            });
            sizes.append(&b);
            first.get_or_insert(b);
        }
        list.append(&setting_row("Word size", &sizes));

        let signs = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        signs.add_css_class("segmented");
        let signed = gtk::ToggleButton::with_label("Signed");
        let unsigned = gtk::ToggleButton::with_label("Unsigned");
        unsigned.set_group(Some(&signed));
        if word.signed { signed.set_active(true) } else { unsigned.set_active(true) }
        let weak = self.me.borrow().clone();
        signed.connect_toggled(move |b| {
            if let Some(ui) = weak.upgrade() {
                let w = ui.session.borrow().ctx.word;
                ui.set_word(Word { signed: b.is_active(), ..w });
            }
        });
        signs.append(&signed);
        signs.append(&unsigned);
        list.append(&setting_row("Numbers", &signs));

        let popover = gtk::Popover::new();
        popover.add_css_class("settings-popover");
        popover.set_child(Some(&list));
        let weak = self.me.borrow().clone();
        popover.connect_closed(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.text.grab_focus_without_selecting();
            }
        });
        popover
    }
}

fn setting_row(title: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let t = gtk::Label::new(Some(title));
    t.set_xalign(0.0);
    t.set_hexpand(true);
    t.add_css_class("title");
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    row.add_css_class("setting");
    row.append(&t);
    row.append(control);
    row
}

/// Typing on the keyboard presses the matching on-screen key for a moment,
/// so you see what went in and learn where things are.
impl Ui {
    fn flash_key(&self, button: &gtk::Button) {
        if !button.is_sensitive() || !button.is_drawable() {
            return;
        }
        button.add_css_class("flash");
        let b = button.clone();
        glib::timeout_add_local_once(std::time::Duration::from_millis(110), move || b.remove_css_class("flash"));
    }

    pub fn flash(&self, action: Action) {
        let keys = self.keys.borrow();
        if let Some(k) = keys.iter().find(|k| k.action() == action) {
            self.flash_key(&k.button);
        }
    }

    fn flash_char(&self, typed: &str) {
        let hex = self.is_programmer();
        let keys = self.keys.borrow();
        let prog = self.prog_keys.borrow();
        let hit = keys.iter().chain(prog.iter()).find(|k| match k.action() {
            Action::Insert(t) => t == typed || (hex && t.len() == 1 && t.eq_ignore_ascii_case(typed)),
            _ => false,
        });
        if let Some(k) = hit {
            self.flash_key(&k.button);
        }
    }
}

/// Turn the window into a layer-shell surface pinned to the top-right corner,
/// under the bar. It takes keyboard focus when shown or clicked and lets it go
/// when you click elsewhere, so it can stay open beside your work.
#[cfg(feature = "popup")]
fn make_popup(window: &gtk::ApplicationWindow) {
    super::layer::make_popup(window, 6);
    window.add_css_class("popup");
}

#[cfg(not(feature = "popup"))]
fn make_popup(_: &gtk::ApplicationWindow) {}
