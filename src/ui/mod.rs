//! Everything GTK.

pub mod anim;
pub mod app;
pub mod history;
pub mod keypad;
#[cfg(feature = "popup")]
pub mod layer;
pub mod programmer;
pub mod result_view;
pub mod screenshot;
pub mod settings;
pub mod window;

use gtk::prelude::*;
use gtk::{gdk, glib};

/// Load the stylesheet and ask the default theme for its dark variant, which
/// covers the widgets the stylesheet leaves alone (popovers, tooltips).
pub fn load_css() {
    let display = gdk::Display::default().expect("no display");
    let settings = gtk::Settings::for_display(&display);
    // GTK 4 fades the text caret in and out on the frame clock, repainting the
    // window 60 times a second for 10 seconds after every key press. A solid
    // caret costs nothing while you are not typing.
    settings.set_gtk_cursor_blink(false);
    // GTK 4.20 replaced prefer-dark-theme with an interface colour scheme.
    if settings.find_property("gtk-interface-color-scheme").is_some()
        && let Some(class) = glib::Type::from_name("GtkInterfaceColorScheme").and_then(glib::EnumClass::with_type)
        && let Some(dark) = class.to_value_by_nick("dark")
    {
        settings.set_property_from_value("gtk-interface-color-scheme", &dark);
    } else {
        settings.set_gtk_application_prefer_dark_theme(true);
    }
    let provider = gtk::CssProvider::new();
    provider.load_from_string(include_str!("../style.css"));
    gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
}
