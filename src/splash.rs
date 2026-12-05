use gtk4::gdk;
use gtk4::glib;
use gtk4::glib::translate::ToGlibPtr;
use gtk4::prelude::*;
use std::cell::Cell;
use std::ffi::CString;
use std::os::raw::{c_char, c_int};
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::sessions::current_username;
use crate::theme::{find_avatar, find_wallpaper, Theme};
use crate::ui::load_css;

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

fn configure_overlay_layer(window: &gtk4::Window, monitor: Option<&gdk::Monitor>) {
    let ns = CString::new("hyprgreet-splash").unwrap();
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

pub fn build_splash_ui(app: &gtk4::Application, demo: bool) {
    let theme = Theme::load();
    load_css(&theme);

    let monitors: Vec<gdk::Monitor> = gdk::Display::default()
        .map(|d| {
            let list = d.monitors();
            (0..list.n_items())
                .filter_map(|i| list.item(i)?.downcast::<gdk::Monitor>().ok())
                .collect()
        })
        .unwrap_or_default();

    let curtains: Rc<Vec<gtk4::Overlay>> = if monitors.is_empty() {
        let (win, curtain, bar_segs, avatar_ring) = build_primary_splash(app, None);
        win.present();
        start_splash_lifecycle(app.clone(), vec![curtain], bar_segs, avatar_ring, demo);
        return;
    } else {
        let mut all_curtains = Vec::new();
        let (first_win, first_curtain, bar_segs, avatar_ring) =
            build_primary_splash(app, Some(&monitors[0]));
        first_win.present();
        all_curtains.push(first_curtain);

        for mon in monitors.iter().skip(1) {
            let (win, curtain) = build_secondary_splash(app, mon);
            win.present();
            all_curtains.push(curtain);
        }

        start_splash_lifecycle(app.clone(), all_curtains, bar_segs, avatar_ring, demo);
        Rc::new(Vec::new())
    };
    let _ = curtains;
}

fn make_splash_bg() -> gtk4::Overlay {
    let overlay = gtk4::Overlay::new();
    overlay.add_css_class("splash-curtain");
    overlay.set_hexpand(true);
    overlay.set_vexpand(true);

    if let Some(wall) = find_wallpaper() {
        let pic = gtk4::Picture::for_filename(&wall);
        pic.set_content_fit(gtk4::ContentFit::Cover);
        pic.set_can_shrink(true);
        pic.set_hexpand(true);
        pic.set_vexpand(true);
        overlay.set_child(Some(&pic));
    } else {
        let filler = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        filler.add_css_class("splash-fallback-bg");
        filler.set_hexpand(true);
        filler.set_vexpand(true);
        overlay.set_child(Some(&filler));
    }

    let scrim = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    scrim.add_css_class("bg-scrim");
    scrim.set_hexpand(true);
    scrim.set_vexpand(true);
    overlay.add_overlay(&scrim);

    overlay
}

fn build_primary_splash(
    app: &gtk4::Application,
    monitor: Option<&gdk::Monitor>,
) -> (gtk4::Window, gtk4::Overlay, Vec<gtk4::Box>, gtk4::Box) {
    let win = gtk4::Window::builder()
        .application(app)
        .decorated(false)
        .build();
    win.add_css_class("hyprgreet-splash");
    configure_overlay_layer(&win, monitor);

    let curtain = make_splash_bg();

    let center = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    center.set_halign(gtk4::Align::Center);
    center.set_valign(gtk4::Align::Center);

    let user = current_username();

    // Circular avatar matching hyprgreet login/lock
    let avatar_ring = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    avatar_ring.add_css_class("avatar-ring");
    avatar_ring.set_halign(gtk4::Align::Center);

    let avatar_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    avatar_box.add_css_class("avatar-clip");
    avatar_box.set_overflow(gtk4::Overflow::Hidden);
    avatar_box.set_size_request(112, 112);
    avatar_box.set_hexpand(false);
    avatar_box.set_vexpand(false);
    avatar_box.set_halign(gtk4::Align::Center);
    avatar_box.set_valign(gtk4::Align::Center);

    if let Some(path) = find_avatar(&user) {
        if let Ok(raw_pb) = gtk4::gdk_pixbuf::Pixbuf::from_file(&path) {
            let w = raw_pb.width();
            let h = raw_pb.height();
            let side = w.min(h);
            let square = raw_pb.new_subpixbuf((w - side) / 2, (h - side) / 2, side, side);
            let scaled = square
                .scale_simple(224, 224, gtk4::gdk_pixbuf::InterpType::Bilinear)
                .unwrap_or(square);

            let area = gtk4::DrawingArea::new();
            area.set_content_width(112);
            area.set_content_height(112);
            area.set_draw_func(move |_, cr, width, height| {
                let wf = width as f64;
                let hf = height as f64;
                cr.arc(
                    wf / 2.0,
                    hf / 2.0,
                    wf.min(hf) / 2.0,
                    0.0,
                    std::f64::consts::TAU,
                );
                cr.clip();
                cr.scale(wf / scaled.width() as f64, hf / scaled.height() as f64);
                cr.set_source_pixbuf(&scaled, 0.0, 0.0);
                let _ = cr.paint();
            });
            avatar_box.append(&area);
        }
    }

    avatar_ring.append(&avatar_box);
    center.append(&avatar_ring);

    let welcome = gtk4::Label::new(Some(&format!("Welcome, {user}")));
    welcome.add_css_class("splash-title");
    welcome.set_halign(gtk4::Align::Center);
    center.append(&welcome);

    // Horizontal 12-segment pixel-art loading bar (matching LUKS Plymouth bar)
    let bar_frame = gtk4::Box::new(gtk4::Orientation::Horizontal, 3);
    bar_frame.add_css_class("splash-bar-frame");
    bar_frame.set_halign(gtk4::Align::Center);

    let mut segs = Vec::with_capacity(12);
    for _ in 0..12 {
        let seg = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        seg.add_css_class("splash-seg");
        seg.set_size_request(12, 8);
        bar_frame.append(&seg);
        segs.push(seg);
    }
    center.append(&bar_frame);

    curtain.add_overlay(&center);
    win.set_child(Some(&curtain));
    (win, curtain, segs, avatar_ring)
}

fn build_secondary_splash(
    app: &gtk4::Application,
    monitor: &gdk::Monitor,
) -> (gtk4::Window, gtk4::Overlay) {
    let win = gtk4::Window::builder()
        .application(app)
        .decorated(false)
        .build();
    win.add_css_class("hyprgreet-splash");
    configure_overlay_layer(&win, Some(monitor));

    let curtain = make_splash_bg();
    win.set_child(Some(&curtain));
    (win, curtain)
}

fn start_splash_lifecycle(
    app: gtk4::Application,
    curtains: Vec<gtk4::Overlay>,
    segs: Vec<gtk4::Box>,
    avatar_ring: gtk4::Box,
    demo: bool,
) {
    let started = Instant::now();
    let min_dwell = Duration::from_millis(if demo { 1300 } else { 650 });
    let max_wait = Duration::from_millis(if demo { 1500 } else { 3200 });
    let tick = Rc::new(Cell::new(0usize));
    let finishing = Rc::new(Cell::new(false));

    let segs_rc = Rc::new(segs);
    let curtains_rc = Rc::new(curtains);

    // Animate horizontal pixel-art wave every 65 ms
    let tick_anim = Rc::clone(&tick);
    let segs_anim = Rc::clone(&segs_rc);
    let fin_anim = Rc::clone(&finishing);
    glib::timeout_add_local(Duration::from_millis(65), move || {
        if fin_anim.get() {
            return glib::ControlFlow::Break;
        }
        let n = segs_anim.len();
        let pos = tick_anim.get() % (n + 3);
        tick_anim.set(tick_anim.get() + 1);
        for (i, seg) in segs_anim.iter().enumerate() {
            seg.remove_css_class("seg-hi");
            seg.remove_css_class("seg-mid");
            if i == pos || i + 1 == pos {
                seg.add_css_class("seg-hi");
            } else if i + 2 == pos {
                seg.add_css_class("seg-mid");
            }
        }
        glib::ControlFlow::Continue
    });

    // Poll desktop readiness every 90 ms (wayle-bar + awww-daemon)
    glib::timeout_add_local(Duration::from_millis(90), move || {
        if finishing.get() {
            return glib::ControlFlow::Break;
        }
        let elapsed = started.elapsed();
        let ready = if demo {
            elapsed >= min_dwell
        } else {
            elapsed >= max_wait || (elapsed >= min_dwell && desktop_is_ready())
        };

        if !ready {
            return glib::ControlFlow::Continue;
        }

        finishing.set(true);
        // Brief crisp green completion pulse on pixel bar + avatar ring
        avatar_ring.add_css_class("state-success");
        for seg in segs_rc.iter() {
            seg.remove_css_class("seg-hi");
            seg.remove_css_class("seg-mid");
            seg.add_css_class("seg-ok");
        }

        let curtains_fade = Rc::clone(&curtains_rc);
        let app_quit = app.clone();
        glib::timeout_add_local_once(Duration::from_millis(160), move || {
            for c in curtains_fade.iter() {
                c.add_css_class("splash-fading");
            }
            glib::timeout_add_local_once(Duration::from_millis(380), move || {
                app_quit.quit();
            });
        });

        glib::ControlFlow::Break
    });
}

fn desktop_is_ready() -> bool {
    let Ok(out) = Command::new("hyprctl").args(["layers", "-j"]).output() else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let has_bar = text.contains("wayle-bar");
    let has_wall = text.contains("awww-daemon") || text.contains("swww-daemon");
    has_bar && has_wall
}
