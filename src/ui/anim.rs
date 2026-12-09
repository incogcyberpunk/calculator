//! Animations on the frame clock. Each one is a tick callback that removes
//! itself when done, so nothing runs while the window is still: the count in
//! [`running`] goes back to zero after every animation.
//!
//! When animations are off (GTK's `gtk-enable-animations`, which reduce
//! motion also turns off), the final frame is drawn at once.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{glib, graphene, gsk};

thread_local! {
    static RUNNING: Cell<usize> = const { Cell::new(0) };
}

/// Animations in progress right now.
pub fn running() -> usize {
    RUNNING.get()
}

pub fn enabled() -> bool {
    gtk::Settings::default().is_none_or(|s| s.is_gtk_enable_animations())
}

fn trace() -> bool {
    std::env::var_os("CALCULATOR_TRACE").is_some()
}

/// A running animation. Dropping the handle does not stop it; `cancel` does.
#[derive(Clone, Default)]
pub struct Handle(Rc<RefCell<Option<gtk::TickCallbackId>>>);

impl Handle {
    pub fn cancel(&self) {
        if let Some(id) = self.0.take() {
            id.remove();
            RUNNING.set(RUNNING.get() - 1);
        }
    }

    pub fn is_running(&self) -> bool {
        self.0.borrow().is_some()
    }
}

/// Call `frame(progress)` on every frame of `widget` for `duration`, ending
/// with `frame(1.0)`. With animations off, only `frame(1.0)` runs.
pub fn run(widget: &impl IsA<gtk::Widget>, duration: Duration, name: &'static str, frame: impl Fn(f64) + 'static) -> Handle {
    let handle = Handle::default();
    if !enabled() || !widget.is_mapped() {
        frame(1.0);
        return handle;
    }
    let dur = duration.as_micros() as i64;
    let start = Cell::new(0i64);
    let last = Cell::new(0i64);
    let worst = Cell::new(0i64);
    let frames = Cell::new(0u32);
    let gaps: RefCell<Vec<i64>> = RefCell::default();
    let h = handle.clone();
    let id = widget.add_tick_callback(move |_, clock| {
        let now = clock.frame_time();
        if start.get() == 0 {
            start.set(now);
        } else {
            worst.set(worst.get().max(now - last.get()));
            gaps.borrow_mut().push((now - last.get()) / 1000);
        }
        last.set(now);
        frames.set(frames.get() + 1);
        let p = crate::motion::progress(start.get(), dur, now);
        frame(p);
        if p < 1.0 {
            return glib::ControlFlow::Continue;
        }
        // Done: forget the id so cancel() does nothing, and count it out.
        if h.0.take().is_some() {
            RUNNING.set(RUNNING.get() - 1);
        }
        if trace() {
            eprintln!(
                "anim {name}: {} frames in {} ms, longest gap {:.1} ms, {} still running, gaps {:?}",
                frames.get(),
                dur / 1000,
                worst.get() as f64 / 1000.0,
                RUNNING.get(),
                gaps.borrow()
            );
        }
        glib::ControlFlow::Break
    });
    RUNNING.set(RUNNING.get() + 1);
    handle.0.replace(Some(id));
    handle
}

// ---- Shift: draws its child moved vertically, without a new layout ----

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Shift {
        pub offset: Cell<f64>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Shift {
        const NAME: &'static str = "CalcShift";
        type Type = super::Shift;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Shift {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Shift {
        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            match self.obj().first_child() {
                Some(c) => c.measure(orientation, for_size),
                None => (0, 0, -1, -1),
            }
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            if let Some(c) = self.obj().first_child() {
                let t = gsk::Transform::new().translate(&graphene::Point::new(0.0, self.offset.get() as f32));
                c.allocate(width, height, baseline, Some(t));
            }
        }

        fn request_mode(&self) -> gtk::SizeRequestMode {
            self.obj().first_child().map_or(gtk::SizeRequestMode::ConstantSize, |c| c.request_mode())
        }
    }
}

glib::wrapper! {
    /// Holds one child and moves it by `offset` pixels downwards. Changing the
    /// offset re-allocates only this widget, so it is cheap enough per frame,
    /// and clicks still land on what you see.
    pub struct Shift(ObjectSubclass<imp::Shift>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Shift {
    pub fn new(child: &impl IsA<gtk::Widget>) -> Shift {
        let s: Shift = glib::Object::new();
        child.set_parent(&s);
        s
    }

    pub fn set_offset(&self, y: f64) {
        if self.imp().offset.replace(y) != y {
            self.queue_allocate();
        }
    }
}
