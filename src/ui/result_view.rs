//! The big result line. Draws its own text with Pango so the size can shrink
//! to fit and, later, individual digits can move.

use std::cell::{Cell, RefCell};

use gtk::glib;
use gtk::pango;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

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

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct ResultView {
        pub text: RefCell<String>,
        pub kind: Cell<Kind>,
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
            let base = layout.context().font_description().map_or(16.0, |f| f.size() as f64 / pango::SCALE as f64);
            let (_, h) = layout.pixel_size();
            let h = h.max(base.ceil() as i32);
            (h, h, -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let text = self.text.borrow();
            if text.is_empty() {
                return;
            }
            let width = widget.width() as f64;
            let height = widget.height() as f64;
            let layout = widget.create_pango_layout(Some(&text));

            let (w, _) = layout.pixel_size();
            if w as f64 > width {
                // Shrink with a scale attribute: the CSS font is set in
                // absolute units, which a font description resize ignores.
                let scale = (width / w as f64).max(MIN_SCALE);
                let attrs = layout.attributes().unwrap_or_default();
                attrs.insert(pango::AttrFloat::new_scale(scale));
                layout.set_attributes(Some(&attrs));
                if (w as f64) * scale > width {
                    layout.set_width((width * pango::SCALE as f64) as i32);
                    layout.set_ellipsize(pango::EllipsizeMode::Middle);
                }
            }
            let (w, h) = layout.pixel_size();
            let x = (width - w as f64).max(0.0);
            // Sit on the bottom edge, so a shrunken number shares its baseline area.
            let y = (height - h as f64).max(0.0);
            snapshot.save();
            snapshot.translate(&gtk::graphene::Point::new(x as f32, y as f32));
            snapshot.append_layout(&layout, &widget.color());
            snapshot.restore();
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

impl ResultView {
    pub fn set(&self, kind: Kind, text: &str) {
        let imp = self.imp();
        let old = imp.kind.replace(kind);
        if old != kind {
            self.remove_css_class(old.class());
            self.add_css_class(kind.class());
        }
        if *imp.text.borrow() != text {
            imp.text.replace(text.to_string());
            self.update_property(&[gtk::accessible::Property::Label(text)]);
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
