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

#[derive(Clone)]
pub struct SessionLock {
    obj: glib::Object,
}

impl SessionLock {
    pub fn is_supported() -> bool {
        unsafe { gtk_session_lock_is_supported() != 0 }
    }

    pub fn new() -> Self {
        let obj: glib::Object = unsafe {
            let ptr = gtk_session_lock_instance_new();
            assert!(!ptr.is_null(), "gtk_session_lock_instance_new returned null");
            from_glib_full(ptr as *mut glib::gobject_ffi::GObject)
        };
        Self { obj }
    }

    pub fn connect_monitor<F>(&self, f: F)
    where
        F: Fn(gdk::Monitor) + 'static,
    {
        self.obj.connect_local("monitor", false, move |values| {
            let monitor: gdk::Monitor = values[1]
                .get()
                .expect("monitor signal arg 1 should be GdkMonitor");
            f(monitor);
            None
        });
    }

    pub fn connect_failed<F>(&self, f: F)
    where
        F: Fn() + 'static,
    {
        self.obj.connect_local("failed", false, move |_| {
            f();
            None
        });
    }

    pub fn connect_unlocked<F>(&self, f: F)
    where
        F: Fn() + 'static,
    {
        self.obj.connect_local("unlocked", false, move |_| {
            f();
            None
        });
    }

    pub fn lock(&self) -> bool {
        unsafe {
            let ptr = self.obj.as_ptr() as *mut GtkSessionLockInstanceRaw;
            gtk_session_lock_instance_lock(ptr) != 0
        }
    }

    pub fn unlock(&self) {
        unsafe {
            let ptr = self.obj.as_ptr() as *mut GtkSessionLockInstanceRaw;
            gtk_session_lock_instance_unlock(ptr);
        }
    }

    pub fn assign_window_to_monitor(&self, window: &gtk4::Window, monitor: &gdk::Monitor) {
        unsafe {
            let inst_ptr = self.obj.as_ptr() as *mut GtkSessionLockInstanceRaw;
            let win_ptr: *mut gtk4::ffi::GtkWindow = window.to_glib_none().0;
            let mon_ptr: *mut gtk4::gdk::ffi::GdkMonitor = monitor.to_glib_none().0;
            gtk_session_lock_instance_assign_window_to_monitor(inst_ptr, win_ptr, mon_ptr);
        }
    }
}
