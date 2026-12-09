//! `--screenshot DIR`: drive the window through named states and save each
//! one as a PNG, for design review without clicking through by hand.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{glib, graphene};

use super::keypad::Action;
use super::window::Ui;

/// A step changes the UI; then the window is captured under `name`.
pub type Step = (&'static str, Box<dyn Fn(&Ui)>);

fn typed(ui: &Ui, s: &str) {
    ui.insert(s);
}

pub fn default_steps() -> Vec<Step> {
    vec![
        ("01-empty", Box::new(|_| {})),
        ("02-typing", Box::new(|ui| typed(ui, "12*(3+4"))),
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
            }),
        ),
        ("04-continue", Box::new(|ui| typed(ui, "-28"))),
        (
            "05-error",
            Box::new(|ui| {
                ui.action(Action::Clear);
                typed(ui, "1/0");
                ui.commit();
            }),
        ),
        (
            "06-long",
            Box::new(|ui| {
                ui.action(Action::Clear);
                typed(ui, "123456789*987654321*1000");
            }),
        ),
        (
            "07-huge",
            Box::new(|ui| {
                ui.action(Action::Clear);
                typed(ui, "2^200");
                ui.commit();
            }),
        ),
        ("08-second", Box::new(|ui| ui.action(Action::Second))),
        (
            "09-focus",
            Box::new(|ui| {
                ui.action(Action::Second);
                ui.keys.borrow()[10].button.grab_focus();
                ui.window.set_focus_visible(true);
            }),
        ),
    ]
}

/// Paint the window into a PNG.
pub fn capture(window: &gtk::ApplicationWindow, path: &std::path::Path) -> Result<(), String> {
    let w = window.width();
    let h = window.height();
    let paintable = gtk::WidgetPaintable::new(Some(window));
    let snapshot = gtk::Snapshot::new();
    paintable.snapshot(&snapshot, w as f64, h as f64);
    let node = snapshot.to_node().ok_or("nothing drawn")?;
    let renderer = window.renderer().ok_or("no renderer")?;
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
    step(&ui);
    let name = *name;
    // Long enough for layout and any transition to finish.
    glib::timeout_add_local_once(Duration::from_millis(450), move || {
        let path = dir.join(format!("{name}.png"));
        match capture(&ui.window, &path) {
            Ok(()) => println!("{}", path.display()),
            Err(e) => eprintln!("calculator: {name}: {e}"),
        }
        next(ui, dir, steps, i + 1);
    });
}
