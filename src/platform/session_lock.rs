use gtk4::gdk;
use gtk4::glib;
use gtk4::glib::object::{ObjectExt, ObjectType};
use gtk4::glib::translate::{from_glib_full, ToGlibPtr};
use std::os::raw::c_int;

#[repr(C)]
struct GtkSessionLockInstanceRaw {
    _opaque: [u8; 0],
}

extern "C" {
    fn gtk_session_lock_is_supported() -> c_int;
    fn gtk_session_lock_instance_new() -> *mut GtkSessionLockInstanceRaw;
    fn gtk_session_lock_instance_lock(instance: *mut GtkSessionLockInstanceRaw) -> c_int;
    fn gtk_session_lock_instance_unlock(instance: *mut GtkSessionLockInstanceRaw);
    fn gtk_session_lock_instance_assign_window_to_monitor(
        instance: *mut GtkSessionLockInstanceRaw,
        window: *mut gtk4::ffi::GtkWindow,
        monitor: *mut gtk4::gdk::ffi::GdkMonitor,
    );
}

/// Safe wrapper over `libgtk4-layer-shell`'s `ext-session-lock-v1` C API.
#[derive(Clone)]
pub struct SessionLock {
    obj: glib::Object,
}

impl SessionLock {
    pub fn is_supported() -> bool {
        // SAFETY: Stateless Wayland protocol capability query; requires GTK main thread.
        unsafe { gtk_session_lock_is_supported() != 0 }
    }

    pub fn new() -> Self {
        // SAFETY: Returns a newly allocated owned GObject (refcount = 1).
        // `from_glib_full` adopts that reference so Drop unrefs it automatically.
        let obj: glib::Object = unsafe {
            let ptr = gtk_session_lock_instance_new();
            assert!(
                !ptr.is_null(),
                "gtk_session_lock_instance_new returned null"
            );
            from_glib_full(ptr as *mut glib::gobject_ffi::GObject)
        };
        Self { obj }
    }

    pub fn connect_monitor<F: Fn(gdk::Monitor) + 'static>(&self, f: F) {
        self.obj.connect_local("monitor", false, move |values| {
            let monitor: gdk::Monitor = values[1]
                .get()
                .expect("monitor signal arg 1 must be GdkMonitor");
            f(monitor);
            None
        });
    }

    pub fn connect_failed<F: Fn() + 'static>(&self, f: F) {
        self.obj.connect_local("failed", false, move |_| {
            f();
            None
        });
    }

    pub fn connect_unlocked<F: Fn() + 'static>(&self, f: F) {
        self.obj.connect_local("unlocked", false, move |_| {
            f();
            None
        });
    }

    pub fn lock(&self) -> bool {
        // SAFETY: `self.obj` is a valid live `GtkSessionLockInstance` GObject on the GTK thread.
        unsafe {
            let ptr = self.obj.as_ptr() as *mut GtkSessionLockInstanceRaw;
            gtk_session_lock_instance_lock(ptr) != 0
        }
    }

    pub fn unlock(&self) {
        // SAFETY: `self.obj` is a valid live `GtkSessionLockInstance` GObject on the GTK thread.
        unsafe {
            let ptr = self.obj.as_ptr() as *mut GtkSessionLockInstanceRaw;
            gtk_session_lock_instance_unlock(ptr);
        }
    }

    pub fn assign_window_to_monitor(&self, window: &gtk4::Window, monitor: &gdk::Monitor) {
        // SAFETY: All three GObject pointers are borrowed valid references for the call duration;
        // `gtk4-layer-shell` takes its own references internally.
        unsafe {
            let inst_ptr = self.obj.as_ptr() as *mut GtkSessionLockInstanceRaw;
            let win_ptr: *mut gtk4::ffi::GtkWindow = window.to_glib_none().0;
            let mon_ptr: *mut gtk4::gdk::ffi::GdkMonitor = monitor.to_glib_none().0;
            gtk_session_lock_instance_assign_window_to_monitor(inst_ptr, win_ptr, mon_ptr);
        }
    }
}
