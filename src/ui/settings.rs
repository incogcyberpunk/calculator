//! The settings popover behind the menu button. Built the first time it opens,
//! so it costs nothing at startup.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::glib;
use gtk::prelude::*;

use super::window::Ui;
use crate::engine::Angle;
use crate::store::settings::LIMIT_MAX;

fn row(title: &str, caption: Option<&str>, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    let t = gtk::Label::new(Some(title));
    t.set_xalign(0.0);
    t.add_css_class("title");
    text.append(&t);
    if let Some(c) = caption {
        let c = gtk::Label::new(Some(c));
        c.set_xalign(0.0);
        c.set_wrap(true);
        c.set_max_width_chars(26);
        c.add_css_class("caption");
        text.append(&c);
    }
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    row.add_css_class("setting");
    row.append(&text);
    // Centre a wrapper, not the control: a spin button given its own valign
    // makes GTK warn about its icons' baselines.
    let holder = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    holder.set_valign(gtk::Align::Center);
    holder.append(control);
    row.append(&holder);
    row
}

pub fn build(ui: &Rc<Ui>) -> gtk::Popover {
    let settings = ui.settings.borrow().clone();
    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    list.add_css_class("settings");

    // ---- reduce motion ----
    let motion = gtk::Switch::new();
    motion.set_active(settings.reduce_motion);
    motion.update_property(&[gtk::accessible::Property::Label("Reduce motion")]);
    // The switch's on/off icons are not part of this design, and in GTK 4.24
    // they log baseline warnings each time the popover is measured.
    let mut child = motion.first_child();
    while let Some(c) = child {
        if c.is::<gtk::Image>() {
            c.set_visible(false);
        }
        child = c.next_sibling();
    }
    let weak = Rc::downgrade(ui);
    motion.connect_active_notify(move |s| {
        if let Some(ui) = weak.upgrade() {
            ui.update_settings(|st| st.reduce_motion = s.is_active());
        }
    });
    list.append(&row("Reduce motion", Some("Show changes at once, without animation"), &motion));

    // ---- angle unit at start ----
    let seg = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    seg.add_css_class("segmented");
    let deg = gtk::ToggleButton::with_label("DEG");
    let rad = gtk::ToggleButton::with_label("RAD");
    rad.set_group(Some(&deg));
    if settings.angle == Angle::Rad { rad.set_active(true) } else { deg.set_active(true) }
    deg.set_tooltip_text(Some("Degrees"));
    rad.set_tooltip_text(Some("Radians"));
    seg.append(&deg);
    seg.append(&rad);
    let weak = Rc::downgrade(ui);
    deg.connect_toggled(move |b| {
        if let Some(ui) = weak.upgrade() {
            let a = if b.is_active() { Angle::Deg } else { Angle::Rad };
            ui.update_settings(|st| st.angle = a);
        }
    });
    list.append(&row("Angles at start", Some("The DEG button switches for this session only"), &seg));

    // ---- history limit ----
    let stepper = Stepper::new(settings.history_limit);
    let weak = Rc::downgrade(ui);
    stepper.on_change(move |n| {
        if let Some(ui) = weak.upgrade() {
            ui.update_settings(|st| st.history_limit = n);
        }
    });
    list.append(&row("Calculations to keep", None, &stepper.root));

    // ---- clear history, with a second click to confirm ----
    let clear = gtk::Button::new();
    clear.add_css_class("danger");
    let armed = Rc::new(Cell::new(false));
    let disarm_timer: Rc<RefCell<Option<glib::SourceId>>> = Rc::default();
    let reset = {
        let clear = clear.clone();
        let armed = armed.clone();
        let ui = Rc::downgrade(ui);
        let timer = disarm_timer.clone();
        move || {
            armed.set(false);
            if let Some(id) = timer.take() {
                id.remove();
            }
            clear.remove_css_class("armed");
            let n = ui.upgrade().map_or(0, |u| u.session.borrow().history.len());
            clear.set_label("Clear history");
            clear.set_sensitive(n > 0);
            clear.set_tooltip_text(if n > 0 { None } else { Some("The tape is empty") });
        }
    };
    reset();
    {
        let reset = reset.clone();
        let weak = Rc::downgrade(ui);
        clear.connect_clicked(move |b| {
            let Some(ui) = weak.upgrade() else { return };
            if armed.get() {
                let n = ui.clear_history();
                reset();
                ui.show_toast(&format!("Cleared {n} {}", if n == 1 { "calculation" } else { "calculations" }));
                return;
            }
            let n = ui.session.borrow().history.len();
            armed.set(true);
            b.add_css_class("armed");
            b.set_label(&format!("Clear {n} {}?", if n == 1 { "calculation" } else { "calculations" }));
            // Disarm on its own if the second click never comes.
            let r = reset.clone();
            let id = glib::timeout_add_local_once(Duration::from_secs(4), r);
            disarm_timer.replace(Some(id));
        });
    }
    let clear_row = gtk::Box::new(gtk::Orientation::Vertical, 0);
    clear_row.add_css_class("setting");
    clear_row.append(&clear);
    list.append(&clear_row);

    let popover = gtk::Popover::new();
    popover.add_css_class("settings-popover");
    popover.set_child(Some(&list));
    let reset_on_open = reset.clone();
    popover.connect_show(move |_| reset_on_open());
    popover.connect_closed(move |_| reset());
    popover
}

/// The values − and + step through. A value from the settings file between
/// two of them steps to the neighbour on that side.
const LADDER: [usize; 9] = [0, 25, 50, 100, 200, 300, 500, 750, 1000];

fn step(n: usize, up: bool) -> usize {
    if up {
        LADDER.iter().copied().find(|&v| v > n).unwrap_or(LIMIT_MAX)
    } else {
        LADDER.iter().rev().copied().find(|&v| v < n).unwrap_or(0)
    }
}

/// `−  200  +`, stepping through [`LADDER`]: from 200, two presses reach
/// 500, where a spin button stepping by 10 needs thirty. Any other value
/// still works from the settings file.
struct Stepper {
    root: gtk::Box,
    value: Rc<Cell<usize>>,
    label: gtk::Label,
    down: gtk::Button,
    up: gtk::Button,
}

impl Stepper {
    fn new(n: usize) -> Stepper {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.add_css_class("stepper");
        let down = gtk::Button::with_label("−");
        let up = gtk::Button::with_label("+");
        down.update_property(&[gtk::accessible::Property::Label("Keep fewer")]);
        up.update_property(&[gtk::accessible::Property::Label("Keep more")]);
        let label = gtk::Label::new(None);
        label.add_css_class("value");
        label.set_width_chars(4);
        root.append(&down);
        root.append(&label);
        root.append(&up);
        let s = Stepper { root, value: Rc::new(Cell::new(n)), label, down, up };
        s.show();
        s
    }

    fn show(&self) {
        show(&self.value, &self.label, &self.down, &self.up);
    }

    fn on_change(&self, f: impl Fn(usize) + 'static) {
        let f = Rc::new(f);
        for (button, up) in [(&self.down, false), (&self.up, true)] {
            let (value, label, down_b, up_b, f) =
                (self.value.clone(), self.label.clone(), self.down.clone(), self.up.clone(), f.clone());
            button.connect_clicked(move |_| {
                value.set(step(value.get(), up));
                show(&value, &label, &down_b, &up_b);
                f(value.get());
            });
        }
    }
}

fn show(value: &Cell<usize>, label: &gtk::Label, down: &gtk::Button, up: &gtk::Button) {
    let n = value.get();
    label.set_label(&n.to_string());
    down.set_sensitive(n > 0);
    up.set_sensitive(n < LIMIT_MAX);
    label.update_property(&[gtk::accessible::Property::Label(&format!("Keep {n} calculations"))]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ladder_steps() {
        assert_eq!(step(200, true), 300);
        assert_eq!(step(200, false), 100);
        assert_eq!(step(150, true), 200);
        assert_eq!(step(150, false), 100);
        assert_eq!(step(0, false), 0);
        assert_eq!(step(1000, true), 1000);
        assert_eq!(step(999, true), 1000);
    }
}
