//! The big result line. Draws its own text with Pango so it can shrink long
//! numbers to fit and move single digits.
//!
//! Its motion, all short and all skipped when animations are off:
//! - typing: the preview cross-fades to its new value,
//! - Enter: the dim preview lands as the result, brightening and settling
//!   from 94% to full size on a spring,
//! - `=` again: digits that changed roll up like an odometer, right to left,
//! - an error: the message shakes once, side to side.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use gtk::glib;
use gtk::pango;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, graphene};

use super::anim;
use crate::motion::{self, Spring};

/// What the line is showing; each maps to a CSS class for its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Idle,
    Preview,
    Result,
    Error,
}

impl Kind {
    fn class(self) -> &'static str {
        match self {
            Kind::Idle => "idle",
            Kind::Preview => "preview",
            Kind::Result => "result",
            Kind::Error => "error",
        }
    }
}

/// The smallest size, as a fraction of the CSS font size, before ellipsizing.
const MIN_SCALE: f64 = 0.55;

const FADE: Duration = Duration::from_millis(140);
const SHAKE: Duration = Duration::from_millis(380);
const SHAKE_PX: f64 = 7.0;
const ROLL_DIGIT: f64 = 0.26;
const ROLL_STAGGER: f64 = 0.018;
const ROLL_MAX_STAGGERED: usize = 12;
const LAND_FROM: f64 = 0.94;

#[derive(Clone, Debug)]
enum Anim {
    Fade { old: String, old_color: gdk::RGBA },
    Land { from: gdk::RGBA, secs: f64 },
    Roll { old: String, secs: f64 },
    Shake,
}

/// A laid-out line: the layout and where it sits in the widget.
struct Placed {
    layout: pango::Layout,
    x: f64,
    y: f64,
    /// Shrunk to fit and ellipsized: individual characters cannot move.
    clipped: bool,
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct ResultView {
        pub text: RefCell<String>,
        pub kind: Cell<Kind>,
        pub(super) anim: RefCell<Option<Anim>>,
        pub progress: Cell<f64>,
        pub handle: RefCell<anim::Handle>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ResultView {
        const NAME: &'static str = "CalcResultView";
        type Type = super::ResultView;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("result");
            klass.set_accessible_role(gtk::AccessibleRole::Status);
        }
    }

    impl ObjectImpl for ResultView {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().add_css_class(Kind::Idle.class());
            self.obj().set_overflow(gtk::Overflow::Hidden);
        }
    }

    impl WidgetImpl for ResultView {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            if orientation == gtk::Orientation::Horizontal {
                // Never ask for width: the text shrinks to whatever it gets.
                return (0, 0, -1, -1);
            }
            // Always as tall as the full-size font, so errors and long numbers
            // never make the layout jump.
            let layout = self.obj().create_pango_layout(Some("0"));
            let (_, h) = layout.pixel_size();
            (h, h, -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let text = self.text.borrow();
            let color = widget.color();
            let p = self.progress.get();
            let anim = self.anim.borrow();
            match &*anim {
                None => draw(snapshot, &place(&widget, &text), &color, 0.0, 0.0),
                Some(Anim::Fade { old, old_color }) => {
                    let e = motion::ease_out_cubic(p);
                    if !old.is_empty() {
                        draw(snapshot, &place(&widget, old), &alpha(old_color, 1.0 - e), 0.0, 0.0);
                    }
                    draw(snapshot, &place(&widget, &text), &alpha(&color, e), 0.0, 3.0 * (1.0 - e));
                }
                Some(Anim::Land { from, secs }) => {
                    let s = Spring::LANDING.at(p * secs);
                    let scale = motion::mix(LAND_FROM, 1.0, s) as f32;
                    let c = mix_color(from, &color, motion::ease_out_cubic((p * 2.5).min(1.0)));
                    let placed = place(&widget, &text);
                    let (w, h) = placed.layout.pixel_size();
                    // Grow from the bottom-right corner, where the number is anchored.
                    let ax = (placed.x + w as f64) as f32;
                    let ay = (placed.y + h as f64) as f32;
                    snapshot.save();
                    snapshot.translate(&graphene::Point::new(ax, ay));
                    snapshot.scale(scale, scale);
                    snapshot.translate(&graphene::Point::new(-ax, -ay));
                    draw(snapshot, &placed, &c, 0.0, 0.0);
                    snapshot.restore();
                }
                Some(Anim::Roll { old, secs }) => roll(&widget, snapshot, old, &text, &color, p * secs),
                Some(Anim::Shake) => {
                    draw(snapshot, &place(&widget, &text), &color, motion::shake(p) * SHAKE_PX, 0.0)
                }
            }
        }
    }
}

glib::wrapper! {
    pub struct ResultView(ObjectSubclass<imp::ResultView>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for ResultView {
    fn default() -> Self {
        glib::Object::new()
    }
}

fn alpha(c: &gdk::RGBA, a: f64) -> gdk::RGBA {
    gdk::RGBA::new(c.red(), c.green(), c.blue(), c.alpha() * a as f32)
}

fn mix_color(a: &gdk::RGBA, b: &gdk::RGBA, t: f64) -> gdk::RGBA {
    let m = |x: f32, y: f32| motion::mix(x as f64, y as f64, t) as f32;
    gdk::RGBA::new(m(a.red(), b.red()), m(a.green(), b.green()), m(a.blue(), b.blue()), m(a.alpha(), b.alpha()))
}

/// Lay out `text` right-aligned on the bottom edge, shrinking it to fit.
fn place(widget: &ResultView, text: &str) -> Placed {
    let width = widget.width() as f64;
    let height = widget.height() as f64;
    let layout = widget.create_pango_layout(Some(text));
    let mut clipped = false;
    let (w, _) = layout.pixel_size();
    if w as f64 > width && w > 0 {
        // Shrink with a scale attribute: the CSS font is set in absolute
        // units, which a font description resize ignores.
        let scale = (width / w as f64).max(MIN_SCALE);
        let attrs = layout.attributes().unwrap_or_default();
        attrs.insert(pango::AttrFloat::new_scale(scale));
        layout.set_attributes(Some(&attrs));
        if (w as f64) * scale > width {
            layout.set_width((width * pango::SCALE as f64) as i32);
            layout.set_ellipsize(pango::EllipsizeMode::Middle);
            clipped = true;
        }
    }
    let (w, h) = layout.pixel_size();
    Placed { layout, x: (width - w as f64).max(0.0), y: (height - h as f64).max(0.0), clipped }
}

fn draw(snapshot: &gtk::Snapshot, placed: &Placed, color: &gdk::RGBA, dx: f64, dy: f64) {
    snapshot.save();
    snapshot.translate(&graphene::Point::new((placed.x + dx) as f32, (placed.y + dy) as f32));
    snapshot.append_layout(&placed.layout, color);
    snapshot.restore();
}

/// Each character of a placed line with its x position, rightmost first.
fn glyphs(placed: &Placed, text: &str) -> Vec<(char, f64)> {
    let mut out: Vec<(char, f64)> = text
        .char_indices()
        .map(|(i, c)| {
            let r = placed.layout.index_to_pos(i as i32);
            (c, placed.x + r.x() as f64 / pango::SCALE as f64)
        })
        .collect();
    out.reverse();
    out
}

/// One character drawn alone with the line's font and size.
fn draw_char(widget: &ResultView, snapshot: &gtk::Snapshot, line: &Placed, c: char, x: f64, dy: f64, color: &gdk::RGBA) {
    let layout = widget.create_pango_layout(Some(c.encode_utf8(&mut [0; 4])));
    if let Some(attrs) = line.layout.attributes() {
        layout.set_attributes(Some(&attrs));
    }
    snapshot.save();
    snapshot.translate(&graphene::Point::new(x as f32, (line.y + dy) as f32));
    snapshot.append_layout(&layout, color);
    snapshot.restore();
}

/// The odometer: characters that differ, matched from the right, roll up
/// with a small delay per position; the rest stay put.
fn roll(widget: &ResultView, snapshot: &gtk::Snapshot, old: &str, new: &str, color: &gdk::RGBA, t: f64) {
    let a = place(widget, old);
    let b = place(widget, new);
    if a.clipped || b.clipped {
        let e = motion::ease_out_cubic(t / ROLL_DIGIT);
        draw(snapshot, &a, &alpha(color, 1.0 - e), 0.0, 0.0);
        draw(snapshot, &b, &alpha(color, e), 0.0, 0.0);
        return;
    }
    let (_, h) = b.layout.pixel_size();
    let h = h as f64 * 0.8;
    let old_g = glyphs(&a, old);
    let new_g = glyphs(&b, new);
    for k in 0..old_g.len().max(new_g.len()) {
        let o = old_g.get(k);
        let n = new_g.get(k);
        let same = matches!((o, n), (Some((oc, ox)), Some((nc, nx))) if oc == nc && (ox - nx).abs() < 0.5);
        if same {
            let (c, x) = n.copied().unwrap();
            draw_char(widget, snapshot, &b, c, x, 0.0, color);
            continue;
        }
        let delay = k.min(ROLL_MAX_STAGGERED) as f64 * ROLL_STAGGER;
        let e = motion::ease_out_cubic(((t - delay) / ROLL_DIGIT).clamp(0.0, 1.0));
        if let Some(&(c, x)) = o {
            draw_char(widget, snapshot, &a, c, x, -h * e, &alpha(color, 1.0 - e));
        }
        if let Some(&(c, x)) = n {
            draw_char(widget, snapshot, &b, c, x, h * (1.0 - e), &alpha(color, e));
        }
    }
}

impl ResultView {
    pub fn set(&self, kind: Kind, text: &str) {
        let imp = self.imp();
        let old_kind = imp.kind.replace(kind);
        let old_text = imp.text.replace(text.to_string());
        if old_kind == kind && old_text == text {
            return;
        }
        let old_color = self.color();
        if old_kind != kind {
            self.remove_css_class(old_kind.class());
            self.add_css_class(kind.class());
        }
        if old_text != text {
            self.update_property(&[gtk::accessible::Property::Label(text)]);
        }

        let chosen = match (old_kind, kind) {
            (_, Kind::Error) => Some((Anim::Shake, SHAKE)),
            (Kind::Preview | Kind::Idle, Kind::Result) if old_text == text => {
                let secs = Spring::LANDING.settle_time(0.005);
                Some((Anim::Land { from: old_color, secs }, Duration::from_secs_f64(secs)))
            }
            (Kind::Result, Kind::Result) => {
                let positions = old_text.chars().count().max(text.chars().count()).min(ROLL_MAX_STAGGERED);
                let secs = ROLL_DIGIT + ROLL_STAGGER * positions as f64;
                Some((Anim::Roll { old: old_text, secs }, Duration::from_secs_f64(secs)))
            }
            _ => Some((Anim::Fade { old: old_text, old_color }, FADE)),
        };
        self.animate(chosen);
    }

    fn animate(&self, chosen: Option<(Anim, Duration)>) {
        let imp = self.imp();
        imp.handle.borrow().cancel();
        imp.anim.replace(None);
        imp.progress.set(1.0);
        if let Some((a, duration)) = chosen.filter(|_| anim::enabled() && self.is_mapped()) {
            imp.anim.replace(Some(a));
            imp.progress.set(0.0);
            let weak = self.downgrade();
            let name = match imp.anim.borrow().as_ref() {
                Some(Anim::Fade { .. }) => "result fade",
                Some(Anim::Land { .. }) => "result land",
                Some(Anim::Roll { .. }) => "result roll",
                _ => "result shake",
            };
            let h = anim::run(self, duration, name, move |p| {
                let Some(w) = weak.upgrade() else { return };
                w.imp().progress.set(p);
                if p >= 1.0 {
                    w.imp().anim.replace(None);
                }
                w.queue_draw();
            });
            imp.handle.replace(h);
        }
        self.queue_draw();
    }

    pub fn text(&self) -> String {
        self.imp().text.borrow().clone()
    }

    pub fn kind(&self) -> Kind {
        self.imp().kind.get()
    }
}
