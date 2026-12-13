use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use std::cell::{Cell, RefCell};
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use crate::config::{ClockConfig, Config, LayoutPosition};
use crate::platform::keyboard::{self, KeyboardLayout};
use crate::theme::{find_avatar, find_wallpaper_with_config, Theme};

use super::state::{AppMode, SharedUi};

pub fn make_background_overlay_with_config(config: &Config) -> (gtk4::Overlay, gtk4::Box) {
    let overlay = gtk4::Overlay::new();
    overlay.set_hexpand(true);
    overlay.set_vexpand(true);

    let bg_holder = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    bg_holder.set_hexpand(true);
    bg_holder.set_vexpand(true);
    set_background_child(&bg_holder, config);
    overlay.set_child(Some(&bg_holder));

    let scrim = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    scrim.add_css_class("bg-scrim");
    scrim.set_hexpand(true);
    scrim.set_vexpand(true);
    overlay.add_overlay(&scrim);
    (overlay, bg_holder)
}

pub fn set_background_child(bg_holder: &gtk4::Box, config: &Config) {
    while let Some(child) = bg_holder.first_child() {
        bg_holder.remove(&child);
    }
    if let Some(wall) = find_wallpaper_with_config(config) {
        let pic = gtk4::Picture::for_filename(&wall);
        pic.set_content_fit(gtk4::ContentFit::Cover);
        pic.set_can_shrink(true);
        pic.set_hexpand(true);
        pic.set_vexpand(true);
        bg_holder.append(&pic);
    }
}

pub fn apply_stage_position(center: &gtk4::Box, position: LayoutPosition) {
    match position {
        LayoutPosition::Center => {
            center.set_halign(gtk4::Align::Center);
            center.set_margin_start(0);
            center.set_margin_end(0);
        }
        LayoutPosition::Left => {
            center.set_halign(gtk4::Align::Start);
            center.set_margin_start(96);
            center.set_margin_end(0);
        }
        LayoutPosition::Right => {
            center.set_halign(gtk4::Align::End);
            center.set_margin_start(0);
            center.set_margin_end(96);
        }
    }
}

pub fn build_avatar_frame(size_px: i32) -> (gtk4::Box, gtk4::Box) {
    let ring = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    ring.add_css_class("avatar-ring");
    ring.set_halign(gtk4::Align::Center);

    let container = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    container.add_css_class("avatar-clip");
    container.set_overflow(gtk4::Overflow::Hidden);
    container.set_size_request(size_px, size_px);
    container.set_hexpand(false);
    container.set_vexpand(false);
    container.set_halign(gtk4::Align::Center);
    container.set_valign(gtk4::Align::Center);

    ring.append(&container);
    (ring, container)
}

pub fn build_avatar_widget(username: &str, size_px: i32) -> gtk4::Widget {
    if let Some(path) = find_avatar(username) {
        if let Ok(raw_pb) = gtk4::gdk_pixbuf::Pixbuf::from_file(&path) {
            let side = raw_pb.width().min(raw_pb.height());
            let square = raw_pb.new_subpixbuf(
                (raw_pb.width() - side) / 2,
                (raw_pb.height() - side) / 2,
                side,
                side,
            );
            let target = size_px * 2;
            let scaled = square
                .scale_simple(target, target, gtk4::gdk_pixbuf::InterpType::Bilinear)
                .unwrap_or(square);

            let area = gtk4::DrawingArea::new();
            area.set_content_width(size_px);
            area.set_content_height(size_px);
            area.set_hexpand(false);
            area.set_vexpand(false);
            area.set_halign(gtk4::Align::Center);
            area.set_valign(gtk4::Align::Center);
            area.set_draw_func(move |_, cr, w, h| {
                let (wf, hf) = (w as f64, h as f64);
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
            return area.upcast();
        }
    }

    let initial = username
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    let fallback = gtk4::Label::new(Some(&initial));
    fallback.add_css_class("avatar-fallback");
    fallback.set_size_request(size_px, size_px);
    fallback.upcast()
}

pub fn build_user_header(
    parent: &gtk4::Box,
    username: &str,
    multi_user: bool,
) -> Option<gtk4::Button> {
    if multi_user {
        let btn = gtk4::Button::with_label(&format!("{username}  ▾"));
        btn.add_css_class("user-pill");
        btn.set_halign(gtk4::Align::Center);
        parent.append(&btn);
        Some(btn)
    } else {
        let lbl = gtk4::Label::new(Some(username));
        lbl.add_css_class("username-label");
        lbl.set_halign(gtk4::Align::Center);
        parent.append(&lbl);
        None
    }
}

pub struct AuthWidgets {
    pub stack: gtk4::Stack,
    pub fp_badge: gtk4::Box,
    pub fp_icon_area: gtk4::DrawingArea,
    pub fp_icon_pb: Rc<RefCell<Option<gtk4::gdk_pixbuf::Pixbuf>>>,
    pub pw_row: gtk4::Box,
    pub pw_entry: gtk4::PasswordEntry,
    pub pw_submit: gtk4::Button,
}

pub fn build_auth_stack(theme: &Theme) -> AuthWidgets {
    let stack = gtk4::Stack::new();
    stack.set_transition_type(gtk4::StackTransitionType::Crossfade);
    stack.set_transition_duration(150);
    stack.set_halign(gtk4::Align::Center);
    stack.set_vhomogeneous(true);

    // Fingerprint page
    let fp_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    fp_box.set_halign(gtk4::Align::Center);
    fp_box.set_valign(gtk4::Align::Center);

    let fp_badge = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    fp_badge.add_css_class("fp-badge");
    fp_badge.set_halign(gtk4::Align::Center);
    fp_badge.set_valign(gtk4::Align::Center);
    fp_badge.set_size_request(56, 56);

    let fp_icon_pb = Rc::new(RefCell::new(theme.load_icon_pixbuf(
        "icons/fingerprint.svg",
        &theme.blue,
        112,
    )));
    let fp_icon_area = gtk4::DrawingArea::new();
    fp_icon_area.set_content_width(28);
    fp_icon_area.set_content_height(28);
    fp_icon_area.set_halign(gtk4::Align::Center);
    fp_icon_area.set_valign(gtk4::Align::Center);
    fp_icon_area.set_hexpand(true);
    fp_icon_area.set_vexpand(true);

    let pb_draw = Rc::clone(&fp_icon_pb);
    fp_icon_area.set_draw_func(move |_, cr, w, h| {
        if let Some(ref pb) = *pb_draw.borrow() {
            let (wf, hf) = (w as f64, h as f64);
            let side = wf.min(hf);
            cr.translate((wf - side) / 2.0, (hf - side) / 2.0);
            cr.scale(side / pb.width() as f64, side / pb.height() as f64);
            cr.set_source_pixbuf(pb, 0.0, 0.0);
            let _ = cr.paint();
        }
    });
    fp_badge.append(&fp_icon_area);
    fp_box.append(&fp_badge);
    stack.add_named(&fp_box, Some("fingerprint"));

    // Password page
    let pw_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    pw_row.add_css_class("pw-row");
    pw_row.set_halign(gtk4::Align::Center);
    pw_row.set_valign(gtk4::Align::Center);

    let pw_entry = gtk4::PasswordEntry::new();
    pw_entry.add_css_class("pw-entry");
    pw_entry.set_show_peek_icon(true);
    pw_entry.set_placeholder_text(Some("Password"));
    pw_entry.set_hexpand(true);
    if let Some(inner_text) = pw_entry.first_child() {
        let entry_c = pw_entry.clone();
        inner_text.connect_notify_local(Some("visibility"), move |w, _| {
            if w.property::<bool>("visibility") {
                entry_c.add_css_class("pw-revealed");
            } else {
                entry_c.remove_css_class("pw-revealed");
            }
        });
    }

    let pw_submit = gtk4::Button::with_label("→");
    pw_submit.add_css_class("pw-submit");
    pw_submit.set_valign(gtk4::Align::Center);

    pw_row.append(&pw_entry);
    pw_row.append(&pw_submit);
    stack.add_named(&pw_row, Some("password"));

    AuthWidgets {
        stack,
        fp_badge,
        fp_icon_area,
        fp_icon_pb,
        pw_row,
        pw_entry,
        pw_submit,
    }
}

/// Subtle `CAPS LOCK` pill, revealed only while Caps Lock is on and the password page is shown.
pub fn build_caps_warning(auth_stack: &gtk4::Stack) -> gtk4::Revealer {
    let label = gtk4::Label::new(Some("󰘲  CAPS LOCK"));
    label.add_css_class("caps-warning");
    label.set_halign(gtk4::Align::Center);

    let revealer = gtk4::Revealer::new();
    revealer.set_transition_type(gtk4::RevealerTransitionType::SlideDown);
    revealer.set_transition_duration(140);
    revealer.set_child(Some(&label));

    // No keyboard device (e.g. headless preview): the pill simply never shows.
    let Some(keyboard) = gdk::Display::default()
        .and_then(|d| d.default_seat())
        .and_then(|s| s.keyboard())
    else {
        return revealer;
    };

    let update = {
        let (rev, stack, kbd) = (revealer.clone(), auth_stack.clone(), keyboard.clone());
        Rc::new(move || {
            let pw_visible = stack.visible_child_name().as_deref() == Some("password");
            rev.set_reveal_child(pw_visible && kbd.is_caps_locked());
        })
    };
    let on_caps = Rc::clone(&update);
    keyboard.connect_caps_lock_state_notify(move |_| on_caps());
    let on_page = Rc::clone(&update);
    auth_stack.connect_visible_child_name_notify(move |_| on_page());
    update();
    revealer
}

/// Non-interactive battery pill; content and visibility are driven by `SharedUi::refresh_battery`.
pub fn build_battery_pill() -> gtk4::Label {
    let pill = gtk4::Label::new(None);
    pill.add_css_class("bar-pill");
    pill.add_css_class("battery-pill");
    pill.set_valign(gtk4::Align::Center);
    pill.set_can_target(false);
    pill.set_visible(false);
    pill
}

pub fn build_method_switcher() -> (gtk4::Box, gtk4::Box, gtk4::Button, gtk4::Button) {
    let wrap = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    wrap.add_css_class("method-switcher");
    wrap.set_halign(gtk4::Align::Center);

    let overlay = gtk4::Overlay::new();
    let thumb = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    thumb.add_css_class("method-thumb");
    thumb.set_halign(gtk4::Align::Start);
    thumb.set_valign(gtk4::Align::Fill);
    thumb.set_can_target(false);

    let btn_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    btn_row.set_homogeneous(true);
    btn_row.set_size_request(268, 34);

    let btn_fp = gtk4::Button::with_label("󰈷  Fingerprint");
    btn_fp.add_css_class("method-btn");
    btn_fp.add_css_class("active");
    btn_fp.set_size_request(134, 34);

    let btn_pw = gtk4::Button::with_label("󰌋  Password");
    btn_pw.add_css_class("method-btn");
    btn_pw.set_size_request(134, 34);

    btn_row.append(&btn_fp);
    btn_row.append(&btn_pw);

    let track = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    track.set_size_request(268, 34);
    track.append(&thumb);

    overlay.set_child(Some(&track));
    overlay.add_overlay(&btn_row);
    wrap.append(&overlay);
    (wrap, thumb, btn_fp, btn_pw)
}

pub fn build_session_selector(ui: Rc<SharedUi>) -> gtk4::MenuButton {
    let label = gtk4::Label::new(Some(&format!("󰍹  {}", ui.current_session().name)));
    let popover = gtk4::Popover::new();
    popover.add_css_class("session-popover");
    popover.set_has_arrow(false);

    let list = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    let buttons: Rc<RefCell<Vec<gtk4::Button>>> = Rc::new(RefCell::new(Vec::new()));

    for (idx, session) in ui.sessions.iter().enumerate() {
        let btn = gtk4::Button::with_label(&session.name);
        btn.add_css_class("session-item");
        if idx == ui.session_idx.get() {
            btn.add_css_class("selected");
        }
        let (ui_c, lbl_c, pop_c, all_c, s_name) = (
            Rc::clone(&ui),
            label.clone(),
            popover.clone(),
            Rc::clone(&buttons),
            session.name.clone(),
        );
        btn.connect_clicked(move |_| {
            ui_c.session_idx.set(idx);
            lbl_c.set_text(&format!("󰍹  {s_name}"));
            for (i, b) in all_c.borrow().iter().enumerate() {
                if i == idx {
                    b.add_css_class("selected");
                } else {
                    b.remove_css_class("selected");
                }
            }
            pop_c.popdown();
        });
        buttons.borrow_mut().push(btn.clone());
        list.append(&btn);
    }

    popover.set_child(Some(&list));
    let menu_btn = gtk4::MenuButton::new();
    menu_btn.add_css_class("bar-pill");
    menu_btn.set_child(Some(&label));
    menu_btn.set_popover(Some(&popover));
    menu_btn.set_direction(gtk4::ArrowType::Up);
    menu_btn
}

pub fn build_keyboard_selector() -> Option<gtk4::Box> {
    let (layouts, initial_idx) = keyboard::discover_layouts();
    if layouts.is_empty() {
        return None;
    }

    let container = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    container.set_halign(gtk4::Align::Start);

    let revealer = gtk4::Revealer::new();
    revealer.set_transition_type(gtk4::RevealerTransitionType::SlideUp);
    revealer.set_transition_duration(140);
    revealer.set_reveal_child(false);

    let menu = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    menu.add_css_class("inline-menu");

    let cur: &KeyboardLayout = &layouts[initial_idx];
    let toggle = gtk4::Button::with_label(&format!("󰌌  {}", cur.short_label));
    toggle.add_css_class("bar-pill");
    toggle.set_halign(gtk4::Align::Start);

    let buttons: Rc<RefCell<Vec<gtk4::Button>>> = Rc::new(RefCell::new(Vec::new()));
    let active_idx = Rc::new(Cell::new(initial_idx));

    for layout in &layouts {
        let btn = gtk4::Button::with_label(&layout.full_label);
        btn.add_css_class("session-item");
        if layout.index == initial_idx {
            btn.add_css_class("selected");
        }
        let (idx, short, tog_c, rev_c, all_c, act_c) = (
            layout.index,
            layout.short_label.clone(),
            toggle.clone(),
            revealer.clone(),
            Rc::clone(&buttons),
            Rc::clone(&active_idx),
        );
        btn.connect_clicked(move |_| {
            keyboard::switch_layout(idx);
            act_c.set(idx);
            tog_c.set_label(&format!("󰌌  {short}"));
            for (i, b) in all_c.borrow().iter().enumerate() {
                if i == idx {
                    b.add_css_class("selected");
                } else {
                    b.remove_css_class("selected");
                }
            }
            rev_c.set_reveal_child(false);
        });
        buttons.borrow_mut().push(btn.clone());
        menu.append(&btn);
    }

    revealer.set_child(Some(&menu));
    let rev_t = revealer.clone();
    toggle.connect_clicked(move |_| rev_t.set_reveal_child(!rev_t.reveals_child()));

    if layouts.len() > 1 {
        let (lp, tp, bp, ap) = (layouts, toggle.clone(), buttons, active_idx);
        glib::timeout_add_local(Duration::from_millis(800), move || {
            if let Some(live) = keyboard::current_active_index() {
                if live < lp.len() && live != ap.get() {
                    ap.set(live);
                    tp.set_label(&format!("󰌌  {}", lp[live].short_label));
                    for (i, b) in bp.borrow().iter().enumerate() {
                        if i == live {
                            b.add_css_class("selected");
                        } else {
                            b.remove_css_class("selected");
                        }
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }

    container.append(&revealer);
    container.append(&toggle);
    Some(container)
}

pub fn build_power_controls(mode: AppMode) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    row.append(&confirmed_btn(
        "󰜉  Reboot",
        "Confirm reboot?",
        move || {
            if mode == AppMode::Greeter {
                let _ = Command::new("systemctl").arg("reboot").spawn();
            }
        },
    ));
    row.append(&confirmed_btn(
        "⏻  Power off",
        "Confirm power off?",
        move || {
            if mode == AppMode::Greeter {
                let _ = Command::new("systemctl").arg("poweroff").spawn();
            }
        },
    ));
    row
}

fn confirmed_btn<F: Fn() + 'static>(
    idle: &'static str,
    armed_txt: &'static str,
    action: F,
) -> gtk4::Button {
    let btn = gtk4::Button::with_label(idle);
    btn.add_css_class("bar-pill");
    let armed = Rc::new(Cell::new(false));
    let armed_c = Rc::clone(&armed);

    btn.connect_clicked(move |b| {
        if armed_c.get() {
            armed_c.set(false);
            b.remove_css_class("danger-armed");
            b.set_label(idle);
            action();
        } else {
            armed_c.set(true);
            b.add_css_class("danger-armed");
            b.set_label(armed_txt);
            let (b_r, a_r) = (b.clone(), Rc::clone(&armed_c));
            glib::timeout_add_local_once(Duration::from_secs(4), move || {
                if a_r.get() {
                    a_r.set(false);
                    b_r.remove_css_class("danger-armed");
                    b_r.set_label(idle);
                }
            });
        }
    });
    btn
}

/// Safe local clock using `glib::DateTime::now_local()` (zero `unsafe` libc calls).
pub fn make_clock_widgets_with_config(
    clock_cfg: Rc<RefCell<ClockConfig>>,
) -> (gtk4::Label, gtk4::Label) {
    let (init_time, init_date, enabled) = {
        let cfg = clock_cfg.borrow();
        (
            format_time(&cfg.format),
            format_date(&cfg.date_format),
            cfg.enabled,
        )
    };
    let time_lbl = gtk4::Label::new(Some(&init_time));
    time_lbl.add_css_class("clock-time");
    time_lbl.set_halign(gtk4::Align::Center);
    time_lbl.set_visible(enabled);

    let date_lbl = gtk4::Label::new(Some(&init_date));
    date_lbl.add_css_class("clock-date");
    date_lbl.set_halign(gtk4::Align::Center);
    date_lbl.set_visible(enabled);

    let (t_c, d_c) = (time_lbl.clone(), date_lbl.clone());
    glib::timeout_add_local(Duration::from_secs(1), move || {
        let cfg = clock_cfg.borrow();
        if cfg.enabled {
            t_c.set_text(&format_time(&cfg.format));
            d_c.set_text(&format_date(&cfg.date_format));
        }
        glib::ControlFlow::Continue
    });
    (time_lbl, date_lbl)
}

pub fn format_time(fmt: &str) -> String {
    glib::DateTime::now_local()
        .ok()
        .and_then(|dt| dt.format(fmt).ok())
        .map(|s| s.to_string())
        .unwrap_or_default()
}

pub fn format_date(fmt: &str) -> String {
    let raw = glib::DateTime::now_local()
        .ok()
        .and_then(|dt| dt.format(fmt).ok())
        .map(|s| s.to_string())
        .unwrap_or_default();
    let mut chars = raw.chars();
    match chars.next() {
        None => raw,
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
    }
}
