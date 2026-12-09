//! `--screenshot DIR`: drive the window through named states and save each
//! one as a PNG, for design review without clicking through by hand.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{glib, graphene};

use super::keypad::Action;
use super::window::Ui;

/// A step changes the UI and returns what to capture under `name`: a widget
/// with its own surface, such as a popover, or `None` for the window.
pub type Step = (&'static str, Box<dyn Fn(&Ui) -> Option<gtk::Widget>>);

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
        ui.window.application().inspect(|a| a.quit());
        return;
    };
    let target = step(&ui).unwrap_or_else(|| ui.window.clone().upcast());
    let name = *name;
    // Long enough for layout and any transition to finish.
    glib::timeout_add_local_once(Duration::from_millis(450), move || {
        let path = dir.join(format!("{name}.png"));
        match capture(&target, &path) {
            Ok(()) => println!("{}", path.display()),
            Err(e) => eprintln!("calculator: {name}: {e}"),
        }
        next(ui, dir, steps, i + 1);
    });
}
