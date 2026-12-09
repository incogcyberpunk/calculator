//! The seven gtk4-layer-shell calls the popup needs, bound directly.
//!
//! The `gtk4-layer-shell` crate would pull in six more crates for these, so
//! they are declared here from `gtk4-layer-shell.h` instead. Linking the
//! library from the binary itself also puts it ahead of libwayland-client in
//! load order, which the library requires.

use std::ffi::CString;
use std::os::raw::{c_char, c_int};

use gtk::glib::translate::ToGlibPtr;
use gtk::prelude::*;

type Window = *mut gtk::ffi::GtkWindow;

#[link(name = "gtk4-layer-shell")]
unsafe extern "C" {
    fn gtk_layer_is_supported() -> gtk::glib::ffi::gboolean;
    fn gtk_layer_init_for_window(window: Window);
    fn gtk_layer_set_namespace(window: Window, name_space: *const c_char);
    fn gtk_layer_set_layer(window: Window, layer: c_int);
    fn gtk_layer_set_anchor(window: Window, edge: c_int, anchor_to_edge: gtk::glib::ffi::gboolean);
    fn gtk_layer_set_margin(window: Window, edge: c_int, margin_size: c_int);
    fn gtk_layer_set_keyboard_mode(window: Window, mode: c_int);
}

// GtkLayerShellLayer, GtkLayerShellEdge and GtkLayerShellKeyboardMode values.
const LAYER_TOP: c_int = 2;
const EDGE_RIGHT: c_int = 1;
const EDGE_TOP: c_int = 2;
const KEYBOARD_ON_DEMAND: c_int = 2;

/// Does the compositor implement wlr-layer-shell? Only call on Wayland.
pub fn is_supported() -> bool {
    // SAFETY: takes no arguments; GTK is initialized by the time we ask.
    unsafe { gtk_layer_is_supported() != 0 }
}

/// Make `window` a layer surface in the top-right corner, under the bar. Must
/// run before the window is realized.
pub fn make_popup(window: &impl IsA<gtk::Window>, margin: i32) {
    let w: Window = window.upcast_ref::<gtk::Window>().to_glib_none().0;
    let ns = CString::new("calculator").expect("no NUL in a literal");
    // SAFETY: `w` is a live, unrealized GtkWindow for the whole block, and
    // the namespace string outlives the call that copies it.
    unsafe {
        gtk_layer_init_for_window(w);
        gtk_layer_set_namespace(w, ns.as_ptr());
        gtk_layer_set_layer(w, LAYER_TOP);
        gtk_layer_set_anchor(w, EDGE_TOP, 1);
        gtk_layer_set_anchor(w, EDGE_RIGHT, 1);
        gtk_layer_set_margin(w, EDGE_TOP, margin);
        gtk_layer_set_margin(w, EDGE_RIGHT, margin);
        // Focus when shown or clicked, and let go when you click elsewhere.
        gtk_layer_set_keyboard_mode(w, KEYBOARD_ON_DEMAND);
    }
}
