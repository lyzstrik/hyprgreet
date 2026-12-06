use gtk4::gdk;
use gtk4::glib::translate::ToGlibPtr;
use std::ffi::CString;
use std::os::raw::{c_char, c_int};

const LAYER_OVERLAY: c_int = 3;
const EDGE_LEFT: c_int = 0;
const EDGE_RIGHT: c_int = 1;
const EDGE_TOP: c_int = 2;
const EDGE_BOTTOM: c_int = 3;
const KEYBOARD_NONE: c_int = 0;

extern "C" {
    fn gtk_layer_init_for_window(window: *mut gtk4::ffi::GtkWindow);
    fn gtk_layer_set_namespace(window: *mut gtk4::ffi::GtkWindow, name_space: *const c_char);
    fn gtk_layer_set_layer(window: *mut gtk4::ffi::GtkWindow, layer: c_int);
    fn gtk_layer_set_monitor(
        window: *mut gtk4::ffi::GtkWindow,
        monitor: *mut gtk4::gdk::ffi::GdkMonitor,
    );
    fn gtk_layer_set_anchor(window: *mut gtk4::ffi::GtkWindow, edge: c_int, anchor: c_int);
    fn gtk_layer_set_exclusive_zone(window: *mut gtk4::ffi::GtkWindow, zone: c_int);
    fn gtk_layer_set_keyboard_mode(window: *mut gtk4::ffi::GtkWindow, mode: c_int);
}

/// Configures an unrealized `GtkWindow` as a fullscreen, non-interactive `OVERLAY` layer-shell surface.
pub fn configure_fullscreen_overlay(
    window: &gtk4::Window,
    namespace: &str,
    monitor: Option<&gdk::Monitor>,
) {
    let ns = CString::new(namespace).expect("layer namespace must not contain NUL");
    // SAFETY: `window` is a valid unrealized GtkWindow on the GTK main thread; `ns` is a valid
    // NUL-terminated string copied internally by `gtk4-layer-shell`; `monitor` (if present) is
    // a live borrowed GdkMonitor.
    unsafe {
        let win_ptr: *mut gtk4::ffi::GtkWindow = window.to_glib_none().0;
        gtk_layer_init_for_window(win_ptr);
        gtk_layer_set_namespace(win_ptr, ns.as_ptr());
        gtk_layer_set_layer(win_ptr, LAYER_OVERLAY);
        gtk_layer_set_exclusive_zone(win_ptr, -1);
        gtk_layer_set_keyboard_mode(win_ptr, KEYBOARD_NONE);
        for edge in [EDGE_LEFT, EDGE_RIGHT, EDGE_TOP, EDGE_BOTTOM] {
            gtk_layer_set_anchor(win_ptr, edge, 1);
        }
        if let Some(mon) = monitor {
            let mon_ptr: *mut gtk4::gdk::ffi::GdkMonitor = mon.to_glib_none().0;
            gtk_layer_set_monitor(win_ptr, mon_ptr);
        }
    }
}
