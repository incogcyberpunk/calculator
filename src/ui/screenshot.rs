//! `--screenshot DIR`: drive the window through named states and save each
//! one as a PNG, for design review without clicking through by hand.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{glib, graphene};

use super::keypad::Action;
use super::window::Ui;
use crate::engine::{Base, Word};
use crate::session::Mode;

/// A step changes the UI and returns what to capture under `name`: a widget
/// with its own surface, such as a popover, or `None` for the window.
pub type Step = (&'static str, Box<dyn Fn(&Ui) -> Option<gtk::Widget>>);

/// How long a step waits before its capture: long enough for every
/// animation to finish, except in the `mid-` steps, which catch one in flight.
const SETTLE_MS: u64 = 450;

fn delay(name: &str) -> u64 {
    // `20-mid-roll@110` captures 110 ms after the step.
    name.split_once('@').and_then(|(_, ms)| ms.parse().ok()).unwrap_or(SETTLE_MS)
}

fn typed(ui: &Ui, s: &str) {
    ui.insert(s);
}

/// The first descendant of `w` with CSS class `class`.
fn find(w: &gtk::Widget, class: &str) -> Option<gtk::Widget> {
    if w.has_css_class(class) {
        return Some(w.clone());
    }
    let mut child = w.first_child();
    while let Some(c) = child {
        if let Some(found) = find(&c, class) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

fn popover(ui: &Ui) -> Option<gtk::Widget> {
    ui.menu.popover().map(|p| p.upcast())
}

pub fn default_steps() -> Vec<Step> {
    vec![
        ("01-empty", Box::new(|_| None)),
        (
            "02-typing",
            Box::new(|ui| {
                typed(ui, "12*(3+4");
                None
            }),
        ),
        (
            "03-result",
            Box::new(|ui| {
                ui.commit();
                for e in ["36/4", "2^10", "sin(30)", "1/3", "0.1+0.2"] {
                    typed(ui, e);
                    ui.commit();
                }
                typed(ui, "128*1.075");
                ui.commit();
                None
            }),
        ),
        (
            "04-continue",
            Box::new(|ui| {
                typed(ui, "-28");
                None
            }),
        ),
        (
            "05-error",
            Box::new(|ui| {
                ui.action(Action::Clear);
                typed(ui, "1/0");
                ui.commit();
                None
            }),
        ),
        (
            "06-long",
            Box::new(|ui| {
                ui.action(Action::Clear);
                typed(ui, "123456789*987654321*1000");
                None
            }),
        ),
        (
            "07-huge",
            Box::new(|ui| {
                ui.action(Action::Clear);
                typed(ui, "2^200");
                ui.commit();
                None
            }),
        ),
        (
            "08-second",
            Box::new(|ui| {
                ui.action(Action::Second);
                None
            }),
        ),
        (
            "09-focus",
            Box::new(|ui| {
                ui.action(Action::Second);
                ui.keys.borrow()[10].button.grab_focus();
                ui.window.set_focus_visible(true);
                None
            }),
        ),
        (
            "10-settings",
            Box::new(|ui| {
                ui.window.set_focus_visible(false);
                ui.menu.popup();
                popover(ui)
            }),
        ),
        (
            "11-clear-confirm",
            Box::new(|ui| {
                if let Some(b) = popover(ui).and_then(|p| find(&p, "danger")).and_downcast::<gtk::Button>() {
                    b.emit_clicked();
                }
                popover(ui)
            }),
        ),
        (
            "12-cleared",
            Box::new(|ui| {
                if let Some(b) = popover(ui).and_then(|p| find(&p, "danger")).and_downcast::<gtk::Button>() {
                    b.emit_clicked();
                }
                ui.menu.popdown();
                None
            }),
        ),
        (
            "13-prog-hex",
            Box::new(|ui| {
                ui.action(Action::Clear);
                ui.set_mode(Mode::Programmer);
                ui.set_base(Base::Hex);
                typed(ui, "FF");
                None
            }),
        ),
        (
            "14-prog-result",
            Box::new(|ui| {
                ui.action(Action::Insert(" AND "));
                typed(ui, "3C");
                ui.commit();
                typed(ui, "DEAD");
                ui.action(Action::Insert("<<"));
                typed(ui, "10");
                ui.commit();
                None
            }),
        ),
        (
            "15-prog-bits",
            Box::new(|ui| {
                ui.bits_button.set_active(true);
                None
            }),
        ),
        (
            "16-prog-bin-8bit",
            Box::new(|ui| {
                ui.bits_button.set_active(false);
                ui.set_word(Word { bits: 8, signed: true });
                ui.set_base(Base::Bin);
                typed(ui, "1010");
                None
            }),
        ),
        (
            "17-word",
            Box::new(|ui| {
                ui.word_button.popup();
                ui.word_button.popover().map(|p| p.upcast())
            }),
        ),
        (
            "18-back-to-sci",
            Box::new(|ui| {
                ui.word_button.popdown();
                ui.set_word(Word::default());
                ui.set_base(Base::Dec);
                ui.action(Action::Clear);
                typed(ui, "7");
                ui.set_mode(Mode::Scientific);
                None
            }),
        ),
        (
            "19-mid-land@70",
            Box::new(|ui| {
                ui.action(Action::Clear);
                typed(ui, "128*1.075");
                ui.commit();
                None
            }),
        ),
        (
            "20-mid-roll@120",
            Box::new(|ui| {
                ui.commit();
                None
            }),
        ),
        (
            "21-mid-shake@60",
            Box::new(|ui| {
                typed(ui, "√(−4)");
                ui.commit();
                None
            }),
        ),
    ]
}

/// Paint a widget with its own surface (a window or popover) into a PNG.
pub fn capture(widget: &gtk::Widget, path: &std::path::Path) -> Result<(), String> {
    let w = widget.width();
    let h = widget.height();
    if w == 0 || h == 0 {
        return Err("not shown".into());
    }
    let paintable = gtk::WidgetPaintable::new(Some(widget));
    let snapshot = gtk::Snapshot::new();
    paintable.snapshot(&snapshot, w as f64, h as f64);
    let node = snapshot.to_node().ok_or("nothing drawn")?;
    let renderer = widget.native().and_then(|n| n.renderer()).ok_or("no renderer")?;
    let texture = renderer.render_texture(&node, Some(&graphene::Rect::new(0.0, 0.0, w as f32, h as f32)));
    texture.save_to_png(path).map_err(|e| e.to_string())
}

/// Run `steps` one after another, letting each settle before capturing.
pub fn run(ui: Rc<Ui>, dir: PathBuf, steps: Vec<Step>) {
    ui.locked.set(true);
    if let Some(child) = ui.window.child() {
        child.set_can_target(false);
    }
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("calculator: cannot create {}: {e}", dir.display());
        ui.window.application().inspect(|a| a.quit());
        return;
    }
    let steps = Rc::new(steps);
    next(ui, dir, steps, 0);
}

fn next(ui: Rc<Ui>, dir: PathBuf, steps: Rc<Vec<Step>>, i: usize) {
    let Some((name, step)) = steps.get(i) else {
        // After a pause longer than any animation, none should still be
        // running; one that is would keep the CPU busy for good.
        glib::timeout_add_local_once(Duration::from_millis(600), move || {
            match super::anim::running() {
                0 => println!("animations: all finished"),
                n => eprintln!("calculator: {n} animations still running after the last step"),
            }
            ui.window.application().inspect(|a| a.quit());
        });
        return;
    };
    let target = step(&ui).unwrap_or_else(|| ui.window.clone().upcast());
    let wait = delay(name);
    let name = name.split('@').next().unwrap_or(name).to_string();
    glib::timeout_add_local_once(Duration::from_millis(wait), move || {
        let path = dir.join(format!("{name}.png"));
        match capture(&target, &path) {
            Ok(()) => println!("{}", path.display()),
            Err(e) => eprintln!("calculator: {name}: {e}"),
        }
        next(ui, dir, steps, i + 1);
    });
}
