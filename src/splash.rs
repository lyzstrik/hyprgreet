use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use std::cell::Cell;
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::config::Config;
use crate::platform::layer_shell::configure_fullscreen_overlay;
use crate::platform::sessions::current_username;
use crate::theme::Theme;
use crate::ui::widgets::{
    build_avatar_frame, build_avatar_widget, make_background_overlay_with_config,
};

pub fn build_splash_ui(app: &gtk4::Application, demo: bool) {
    let config = Config::load();
    let theme = Theme::load_for_mode_with_config(false, &config);
    let _provider = theme.apply_to_display(&config);

    let monitors: Vec<gdk::Monitor> = gdk::Display::default()
        .map(|d| {
            let list = d.monitors();
            (0..list.n_items())
                .filter_map(|i| list.item(i)?.downcast::<gdk::Monitor>().ok())
                .collect()
        })
        .unwrap_or_default();

    let mut curtains = Vec::new();
    let (win, curtain, segs, avatar_ring) = build_primary_splash(app, monitors.first(), &config);
    win.present();
    curtains.push(curtain);

    for mon in monitors.iter().skip(1) {
        let (sec, sec_curtain) = build_secondary_splash(app, mon, &config);
        sec.present();
        curtains.push(sec_curtain);
    }

    start_lifecycle(
        app.clone(),
        curtains,
        segs,
        avatar_ring,
        demo,
        config.splash.ready_layers,
    );
}

fn build_primary_splash(
    app: &gtk4::Application,
    monitor: Option<&gdk::Monitor>,
    config: &Config,
) -> (gtk4::Window, gtk4::Overlay, Vec<gtk4::Box>, gtk4::Box) {
    let win = gtk4::Window::builder()
        .application(app)
        .decorated(false)
        .build();
    win.add_css_class("hyprgreet-splash");
    configure_fullscreen_overlay(&win, "hyprgreet-splash", monitor);

    let (curtain, _bg_holder) = make_background_overlay_with_config(config);
    curtain.add_css_class("splash-curtain");

    let center = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    center.set_halign(gtk4::Align::Center);
    center.set_valign(gtk4::Align::Center);

    let user = current_username();
    let sz = config.layout.avatar_size;
    let (avatar_ring, avatar_box) = build_avatar_frame(sz);
    avatar_box.append(&build_avatar_widget(&user, sz));
    avatar_ring.set_visible(config.layout.show_avatar);
    center.append(&avatar_ring);

    let welcome = gtk4::Label::new(Some(&format!("Welcome, {user}")));
    welcome.add_css_class("splash-title");
    welcome.set_halign(gtk4::Align::Center);
    center.append(&welcome);

    let bar_frame = gtk4::Box::new(gtk4::Orientation::Horizontal, 3);
    bar_frame.add_css_class("splash-bar-frame");
    bar_frame.set_halign(gtk4::Align::Center);

    let segs: Vec<gtk4::Box> = (0..12)
        .map(|_| {
            let seg = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
            seg.add_css_class("splash-seg");
            seg.set_size_request(12, 8);
            bar_frame.append(&seg);
            seg
        })
        .collect();
    center.append(&bar_frame);

    curtain.add_overlay(&center);
    win.set_child(Some(&curtain));
    (win, curtain, segs, avatar_ring)
}

fn build_secondary_splash(
    app: &gtk4::Application,
    monitor: &gdk::Monitor,
    config: &Config,
) -> (gtk4::Window, gtk4::Overlay) {
    let win = gtk4::Window::builder()
        .application(app)
        .decorated(false)
        .build();
    win.add_css_class("hyprgreet-splash");
    configure_fullscreen_overlay(&win, "hyprgreet-splash", Some(monitor));

    let (curtain, _bg_holder) = make_background_overlay_with_config(config);
    curtain.add_css_class("splash-curtain");
    win.set_child(Some(&curtain));
    (win, curtain)
}

fn start_lifecycle(
    app: gtk4::Application,
    curtains: Vec<gtk4::Overlay>,
    segs: Vec<gtk4::Box>,
    avatar_ring: gtk4::Box,
    demo: bool,
    ready_layers: Vec<String>,
) {
    let started = Instant::now();
    let min_dwell = Duration::from_millis(if demo { 1300 } else { 650 });
    let max_wait = Duration::from_millis(if demo { 1500 } else { 3200 });
    let tick = Rc::new(Cell::new(0usize));
    let finishing = Rc::new(Cell::new(false));

    let segs_rc = Rc::new(segs);
    let curtains_rc = Rc::new(curtains);

    let (t_a, s_a, f_a) = (Rc::clone(&tick), Rc::clone(&segs_rc), Rc::clone(&finishing));
    glib::timeout_add_local(Duration::from_millis(65), move || {
        if f_a.get() {
            return glib::ControlFlow::Break;
        }
        let pos = t_a.get() % (s_a.len() + 3);
        t_a.set(t_a.get() + 1);
        for (i, seg) in s_a.iter().enumerate() {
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

    glib::timeout_add_local(Duration::from_millis(90), move || {
        if finishing.get() {
            return glib::ControlFlow::Break;
        }
        let elapsed = started.elapsed();
        let ready = if demo {
            elapsed >= min_dwell
        } else {
            elapsed >= max_wait || (elapsed >= min_dwell && desktop_is_ready(&ready_layers))
        };
        if !ready {
            return glib::ControlFlow::Continue;
        }

        finishing.set(true);
        avatar_ring.add_css_class("state-success");
        for seg in segs_rc.iter() {
            seg.remove_css_class("seg-hi");
            seg.remove_css_class("seg-mid");
            seg.add_css_class("seg-ok");
        }

        let (c_f, a_q) = (Rc::clone(&curtains_rc), app.clone());
        glib::timeout_add_local_once(Duration::from_millis(160), move || {
            for c in c_f.iter() {
                c.add_css_class("splash-fading");
            }
            glib::timeout_add_local_once(Duration::from_millis(380), move || a_q.quit());
        });
        glib::ControlFlow::Break
    });
}

fn desktop_is_ready(custom_layers: &[String]) -> bool {
    let Ok(out) = Command::new("hyprctl").args(["layers", "-j"]).output() else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    layers_indicate_ready(&text, custom_layers)
}

fn layers_indicate_ready(layers_json: &str, custom_layers: &[String]) -> bool {
    const DEFAULTS: &[&str] = &[
        "wayle-bar",
        "waybar",
        "quickshell",
        "ags",
        "hyprpanel",
        "eww",
        "ironbar",
        "ashell",
        "swaync",
        "awww-daemon",
        "swww-daemon",
        "hyprpaper",
        "mpvpaper",
        "wbg",
    ];
    // Match namespace fragments, including per-output suffixes.
    let matches = |name: &str| !name.is_empty() && layers_json.contains(name);
    if custom_layers.is_empty() {
        DEFAULTS.iter().any(|name| matches(name))
    } else {
        custom_layers.iter().any(|name| matches(name.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::layers_indicate_ready;

    #[test]
    fn bar_or_wallpaper_suffices_after_minimum_dwell() {
        for layer in [
            "waybar",
            "wayle-bar",
            "hyprpaper",
            "swww-daemon",
            "waybar hyprpaper",
        ] {
            assert!(layers_indicate_ready(layer, &[]));
        }
        assert!(!layers_indicate_ready("hyprgreet", &[]));
    }

    #[test]
    fn custom_layers_replace_defaults() {
        let custom = ["".into(), "panel-a".into(), "panel-b".into()];
        assert!(!layers_indicate_ready("waybar", &custom));
        assert!(layers_indicate_ready("panel-b", &custom));
    }
}
