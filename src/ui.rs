use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use std::cell::{Cell, RefCell};
use std::process::Command;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::fprint::{self, FprintEvent};
use crate::greetd::{GreetdClient, GreetdEvent};
use crate::keyboard::{self, KeyboardLayout};
use crate::pam;
use crate::session_lock::SessionLock;
use crate::sessions::{
    current_username, discover_sessions, discover_users, load_last_session_id, SessionEntry,
};
use crate::theme::{find_avatar, find_wallpaper, Theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    Greeter,
    Lock,
    Preview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuthMethod {
    Fingerprint,
    Password,
}

enum LockMsg {
    Fprint(FprintEvent),
    PamOk,
    PamErr,
}

struct SharedUi {
    mode: AppMode,
    users: Vec<String>,
    user_idx: Cell<usize>,
    sessions: Vec<SessionEntry>,
    session_idx: Cell<usize>,
    method: Cell<AuthMethod>,
    auth_busy: Cell<bool>,
    fp_available: Cell<bool>,

    center_stage: gtk4::Box,
    avatar_ring: gtk4::Box,
    avatar_container: gtk4::Box,
    fp_badge: gtk4::Box,
    fp_icon_area: gtk4::DrawingArea,
    fp_icon_pb: Rc<RefCell<Option<gtk4::gdk_pixbuf::Pixbuf>>>,
    pw_row: gtk4::Box,
    pw_entry: gtk4::PasswordEntry,
    auth_stack: gtk4::Stack,
    status_label: gtk4::Label,
    method_thumb: gtk4::Box,
    btn_fp: gtk4::Button,
    btn_pw: gtk4::Button,
    theme: Theme,

    greetd: Option<GreetdClient>,
    fp_cancel: RefCell<Option<Arc<AtomicBool>>>,
    lock_tx: Option<mpsc::Sender<LockMsg>>,
    on_unlock: RefCell<Option<Box<dyn Fn()>>>,
}

impl SharedUi {
    fn current_user(&self) -> String {
        self.users
            .get(self.user_idx.get())
            .cloned()
            .unwrap_or_else(current_username)
    }

    fn current_session(&self) -> SessionEntry {
        self.sessions
            .get(self.session_idx.get())
            .cloned()
            .unwrap_or_else(|| SessionEntry {
                id: "hyprland-uwsm.desktop".into(),
                name: "Hyprland (uwsm)".into(),
                exec: "uwsm start -- hyprland.desktop".into(),
                is_wayland: true,
            })
    }

    fn set_visual_state(&self, state: &str) {
        for cls in ["state-scanning", "state-success", "state-error", "state-warn"] {
            self.avatar_ring.remove_css_class(cls);
            self.fp_badge.remove_css_class(cls);
            self.pw_row.remove_css_class(cls);
            self.status_label.remove_css_class(cls);
        }
        if !state.is_empty() {
            let cls = format!("state-{state}");
            self.avatar_ring.add_css_class(&cls);
            self.fp_badge.add_css_class(&cls);
            if state == "error" {
                self.pw_row.add_css_class(&cls);
            }
            self.status_label.add_css_class(&cls);
        }
    }

    fn set_status(&self, text: &str, state: &str) {
        self.status_label.set_text(text);
        self.set_visual_state(state);
    }

    fn trigger_shake(&self) {
        let target: gtk4::Widget = if self.method.get() == AuthMethod::Password {
            self.pw_row.clone().upcast()
        } else {
            self.fp_badge.clone().upcast()
        };
        target.remove_css_class("shake");
        let t_add = target.clone();
        glib::idle_add_local_once(move || {
            t_add.add_css_class("shake");
            let t_rm = t_add.clone();
            glib::timeout_add_local_once(Duration::from_millis(280), move || {
                t_rm.remove_css_class("shake");
            });
        });
    }

    fn play_entrance(&self) {
        self.center_stage.remove_css_class("stage-leaving");
        self.center_stage.remove_css_class("stage-visible");
        let stage = self.center_stage.clone();
        glib::timeout_add_local_once(Duration::from_millis(20), move || {
            stage.add_css_class("stage-visible");
        });
    }

    fn play_exit_then<F: Fn() + 'static>(&self, after: F) {
        self.center_stage.remove_css_class("stage-visible");
        self.center_stage.add_css_class("stage-leaving");
        glib::timeout_add_local_once(Duration::from_millis(165), move || {
            after();
        });
    }

    fn cancel_lock_fprint(&self) {
        if let Some(flag) = self.fp_cancel.borrow_mut().take() {
            flag.store(true, Ordering::Relaxed);
        }
    }

    fn refresh_avatar(&self) {
        while let Some(child) = self.avatar_container.first_child() {
            self.avatar_container.remove(&child);
        }
        let user = self.current_user();
        if let Some(path) = find_avatar(&user) {
            if let Ok(raw_pb) = gtk4::gdk_pixbuf::Pixbuf::from_file(&path) {
                let w = raw_pb.width();
                let h = raw_pb.height();
                let side = w.min(h);
                let crop_x = (w - side) / 2;
                let crop_y = (h - side) / 2;
                let square = raw_pb.new_subpixbuf(crop_x, crop_y, side, side);
                let scaled = square
                    .scale_simple(224, 224, gtk4::gdk_pixbuf::InterpType::Bilinear)
                    .unwrap_or(square);

                let area = gtk4::DrawingArea::new();
                area.set_content_width(112);
                area.set_content_height(112);
                area.set_hexpand(false);
                area.set_vexpand(false);
                area.set_halign(gtk4::Align::Center);
                area.set_valign(gtk4::Align::Center);
                area.set_draw_func(move |_, cr, width, height| {
                    let wf = width as f64;
                    let hf = height as f64;
                    cr.arc(wf / 2.0, hf / 2.0, wf.min(hf) / 2.0, 0.0, std::f64::consts::TAU);
                    cr.clip();
                    cr.scale(wf / scaled.width() as f64, hf / scaled.height() as f64);
                    cr.set_source_pixbuf(&scaled, 0.0, 0.0);
                    let _ = cr.paint();
                });
                self.avatar_container.append(&area);
                return;
            }
        }
        let initial = user
            .chars()
            .next()
            .unwrap_or('?')
            .to_uppercase()
            .to_string();
        let fallback = gtk4::Label::new(Some(&initial));
        fallback.add_css_class("avatar-fallback");
        fallback.set_size_request(112, 112);
        self.avatar_container.append(&fallback);
    }

    fn set_fp_icon_svg(&self, ok: bool, color: &str) {
        let svg = if ok { check_svg(color) } else { fingerprint_svg(color) };
        *self.fp_icon_pb.borrow_mut() = render_svg_pixbuf(&svg, 112);
        self.fp_icon_area.queue_draw();
    }

    fn switch_to_fingerprint(self: &Rc<Self>) {
        if !self.fp_available.get() {
            self.switch_to_password(None);
            return;
        }
        self.method.set(AuthMethod::Fingerprint);
        self.auth_busy.set(false);
        self.pw_entry.set_text("");
        self.auth_stack.set_visible_child_name("fingerprint");
        self.method_thumb.remove_css_class("pos-right");
        self.btn_fp.add_css_class("active");
        self.btn_pw.remove_css_class("active");
        self.set_fp_icon_svg(false, &self.theme.blue);
        self.set_status("Touch the sensor", "scanning");

        match self.mode {
            AppMode::Greeter => {
                if let Some(ref client) = self.greetd {
                    client.start_fingerprint(&self.current_user());
                }
            }
            AppMode::Lock => {
                self.start_lock_fprint();
            }
            AppMode::Preview => {}
        }
    }

    fn switch_to_password(self: &Rc<Self>, seed_char: Option<char>) {
        let was_pw = self.method.get() == AuthMethod::Password;
        self.method.set(AuthMethod::Password);
        self.auth_busy.set(false);
        self.auth_stack.set_visible_child_name("password");
        self.method_thumb.add_css_class("pos-right");
        self.btn_pw.add_css_class("active");
        self.btn_fp.remove_css_class("active");

        if !was_pw {
            self.cancel_lock_fprint();
            self.set_status("Enter your password", "");
            if self.mode == AppMode::Greeter {
                if let Some(ref client) = self.greetd {
                    client.start_password(&self.current_user());
                }
            }
        }

        if let Some(ch) = seed_char {
            let mut cur = self.pw_entry.text().to_string();
            cur.push(ch);
            self.pw_entry.set_text(&cur);
            self.pw_entry.grab_focus();
            self.pw_entry.set_position(-1);
        } else {
            self.pw_entry.grab_focus();
        }
    }

    fn start_lock_fprint(&self) {
        self.cancel_lock_fprint();
        let Some(ref tx) = self.lock_tx else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        *self.fp_cancel.borrow_mut() = Some(Arc::clone(&cancel));
        let user = self.current_user();
        let tx_clone = tx.clone();

        thread::spawn(move || {
            let (fp_tx, fp_rx) = mpsc::channel();
            let user_for_fp = user.clone();
            let cancel_for_fp = Arc::clone(&cancel);
            let fp_thread = thread::spawn(move || {
                fprint::run_verify_loop(user_for_fp, cancel_for_fp, fp_tx);
            });
            while let Ok(ev) = fp_rx.recv() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                if tx_clone.send(LockMsg::Fprint(ev)).is_err() {
                    break;
                }
            }
            let _ = fp_thread.join();
        });
    }

    fn submit_password(self: &Rc<Self>) {
        if self.auth_busy.get() {
            return;
        }
        let pw = self.pw_entry.text().to_string();
        if pw.is_empty() {
            self.set_status("Password cannot be empty", "warn");
            return;
        }
        self.auth_busy.set(true);
        self.pw_entry.set_sensitive(false);
        self.set_status("Verifying…", "scanning");

        match self.mode {
            AppMode::Greeter => {
                if let Some(ref client) = self.greetd {
                    client.submit_password(pw);
                }
            }
            AppMode::Lock => {
                let user = self.current_user();
                if let Some(ref tx) = self.lock_tx {
                    let tx_clone = tx.clone();
                    thread::spawn(move || match pam::verify_password(&user, &pw) {
                        Ok(()) => {
                            let _ = tx_clone.send(LockMsg::PamOk);
                        }
                        Err(_) => {
                            let _ = tx_clone.send(LockMsg::PamErr);
                        }
                    });
                }
            }
            AppMode::Preview => {
                let ui = Rc::clone(self);
                glib::timeout_add_local_once(Duration::from_millis(350), move || {
                    ui.pw_entry.set_sensitive(true);
                    ui.pw_entry.set_text("");
                    ui.auth_busy.set(false);
                    ui.set_status("Preview mode — password accepted", "success");
                });
            }
        }
    }

    fn trigger_unlock(&self) {
        self.cancel_lock_fprint();
        if let Some(cb) = self.on_unlock.borrow().as_ref() {
            cb();
        }
    }
}

pub fn load_css(theme: &Theme) {
    let provider = gtk4::CssProvider::new();
    provider.load_from_string(&theme.to_css());
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

pub fn build_app_ui(
    app: &gtk4::Application,
    mode: AppMode,
    lock_opt: Option<SessionLock>,
) {
    if let Some(settings) = gtk4::Settings::default() {
        settings.set_gtk_error_bell(false);
    }
    let theme = Theme::load();
    load_css(&theme);

    let (greetd_client, greetd_rx) = if mode == AppMode::Greeter {
        let (tx, rx) = mpsc::channel();
        (Some(GreetdClient::spawn(tx)), Some(rx))
    } else {
        (None, None)
    };

    let (lock_tx, lock_rx) = if mode == AppMode::Lock {
        let (tx, rx) = mpsc::channel();
        (Some(tx), Some(rx))
    } else {
        (None, None)
    };

    let users = if mode == AppMode::Lock {
        vec![current_username()]
    } else {
        discover_users()
    };

    let sessions = discover_sessions();
    let initial_session_idx = load_last_session_id()
        .and_then(|id| sessions.iter().position(|s| s.id == id))
        .unwrap_or(0);

    let primary_window = create_window(app, mode);
    let ui = build_primary_content(
        &primary_window,
        mode,
        theme,
        users,
        sessions,
        initial_session_idx,
        greetd_client,
        lock_tx,
    );

    if let Some(rx) = greetd_rx {
        poll_greetd_events(Rc::clone(&ui), rx, app.clone());
    }
    if let Some(rx) = lock_rx {
        poll_lock_events(Rc::clone(&ui), rx);
    }

    match mode {
        AppMode::Lock => {
            let lock = lock_opt.expect("SessionLock required in Lock mode");
            let lock_for_unlock = lock.clone();
            *ui.on_unlock.borrow_mut() = Some(Box::new(move || {
                lock_for_unlock.unlock();
            }));

            let app_unlocked = app.clone();
            let ui_unlocked = Rc::clone(&ui);
            lock.connect_unlocked(move || {
                ui_unlocked.cancel_lock_fprint();
                app_unlocked.quit();
            });

            let app_failed = app.clone();
            let ui_failed = Rc::clone(&ui);
            lock.connect_failed(move || {
                eprintln!("hyprgreet: failed to acquire Wayland session lock");
                ui_failed.cancel_lock_fprint();
                app_failed.quit();
            });

            let first_window_slot = Rc::new(RefCell::new(Some(primary_window)));
            let lock_for_mon = lock.clone();
            let app_for_mon = app.clone();
            lock.connect_monitor(move |monitor| {
                if let Some(win) = first_window_slot.borrow_mut().take() {
                    lock_for_mon.assign_window_to_monitor(&win, &monitor);
                } else {
                    let sec = build_secondary_window(&app_for_mon);
                    lock_for_mon.assign_window_to_monitor(&sec, &monitor);
                }
            });

            if !lock.lock() {
                eprintln!("hyprgreet: compositor refused session lock");
                app.quit();
                return;
            }
            ui.play_entrance();
            ui.switch_to_fingerprint();
        }
        AppMode::Greeter => {
            primary_window.fullscreen();
            primary_window.present();
            ui.play_entrance();
            ui.switch_to_fingerprint();
        }
        AppMode::Preview => {
            primary_window.set_default_size(1280, 760);
            primary_window.set_title(Some("hyprgreet — preview"));
            primary_window.present();
            ui.play_entrance();
            ui.switch_to_fingerprint();
        }
    }
}

fn create_window(app: &gtk4::Application, mode: AppMode) -> gtk4::Window {
    let win = gtk4::Window::builder()
        .application(app)
        .decorated(mode == AppMode::Preview)
        .build();
    win.add_css_class("hyprgreet-root");
    win
}

fn build_secondary_window(app: &gtk4::Application) -> gtk4::Window {
    let win = create_window(app, AppMode::Lock);
    let overlay = make_background_overlay();

    let center = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    center.set_halign(gtk4::Align::Center);
    center.set_valign(gtk4::Align::Center);

    let (clock_lbl, date_lbl) = make_clock_widgets();
    center.append(&clock_lbl);
    center.append(&date_lbl);

    overlay.add_overlay(&center);
    win.set_child(Some(&overlay));
    win
}

fn make_background_overlay() -> gtk4::Overlay {
    let overlay = gtk4::Overlay::new();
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

fn build_primary_content(
    window: &gtk4::Window,
    mode: AppMode,
    theme: Theme,
    users: Vec<String>,
    sessions: Vec<SessionEntry>,
    initial_session_idx: usize,
    greetd: Option<GreetdClient>,
    lock_tx: Option<mpsc::Sender<LockMsg>>,
) -> Rc<SharedUi> {
    let overlay = make_background_overlay();

    let root = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    root.set_hexpand(true);
    root.set_vexpand(true);

    // Top spacer
    let top_spacer = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    top_spacer.set_vexpand(true);
    root.append(&top_spacer);

    // Main center column (animated entrance/exit stage)
    let center = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    center.add_css_class("center-stage");
    center.set_halign(gtk4::Align::Center);
    center.set_valign(gtk4::Align::Center);

    let (clock_lbl, date_lbl) = make_clock_widgets();
    center.append(&clock_lbl);
    center.append(&date_lbl);

    // Circular Avatar
    let avatar_ring = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    avatar_ring.add_css_class("avatar-ring");
    avatar_ring.set_halign(gtk4::Align::Center);

    let avatar_container = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    avatar_container.add_css_class("avatar-clip");
    avatar_container.set_overflow(gtk4::Overflow::Hidden);
    avatar_container.set_size_request(112, 112);
    avatar_container.set_hexpand(false);
    avatar_container.set_vexpand(false);
    avatar_container.set_halign(gtk4::Align::Center);
    avatar_container.set_valign(gtk4::Align::Center);
    avatar_ring.append(&avatar_container);
    center.append(&avatar_ring);

    // Username display (interactive button if >1 user in greeter mode)
    let first_user = users.first().cloned().unwrap_or_else(current_username);
    let user_btn_opt = if users.len() > 1 && mode != AppMode::Lock {
        let btn = gtk4::Button::with_label(&format!("{first_user}  ▾"));
        btn.add_css_class("user-pill");
        btn.set_halign(gtk4::Align::Center);
        center.append(&btn);
        Some(btn)
    } else {
        let lbl = gtk4::Label::new(Some(&first_user));
        lbl.add_css_class("username-label");
        lbl.set_halign(gtk4::Align::Center);
        center.append(&lbl);
        None
    };

    // Auth stack: Fingerprint (default) vs Password with clean crossfade
    let auth_stack = gtk4::Stack::new();
    auth_stack.set_transition_type(gtk4::StackTransitionType::Crossfade);
    auth_stack.set_transition_duration(150);
    auth_stack.set_halign(gtk4::Align::Center);
    auth_stack.set_vhomogeneous(true);

    // Fingerprint page
    let fp_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    fp_box.set_halign(gtk4::Align::Center);
    fp_box.set_valign(gtk4::Align::Center);
    let fp_badge = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    fp_badge.add_css_class("fp-badge");
    fp_badge.set_halign(gtk4::Align::Center);
    fp_badge.set_valign(gtk4::Align::Center);
    fp_badge.set_size_request(56, 56);

    let fp_icon_pb: Rc<RefCell<Option<gtk4::gdk_pixbuf::Pixbuf>>> =
        Rc::new(RefCell::new(render_svg_pixbuf(&fingerprint_svg(&theme.blue), 112)));
    let fp_icon_area = gtk4::DrawingArea::new();
    fp_icon_area.set_content_width(28);
    fp_icon_area.set_content_height(28);
    fp_icon_area.set_halign(gtk4::Align::Center);
    fp_icon_area.set_valign(gtk4::Align::Center);
    fp_icon_area.set_hexpand(true);
    fp_icon_area.set_vexpand(true);
    let pb_draw = Rc::clone(&fp_icon_pb);
    fp_icon_area.set_draw_func(move |_, cr, width, height| {
        if let Some(ref pb) = *pb_draw.borrow() {
            let wf = width as f64;
            let hf = height as f64;
            let size = wf.min(hf);
            let ox = (wf - size) / 2.0;
            let oy = (hf - size) / 2.0;
            cr.translate(ox, oy);
            cr.scale(size / pb.width() as f64, size / pb.height() as f64);
            cr.set_source_pixbuf(pb, 0.0, 0.0);
            let _ = cr.paint();
        }
    });
    fp_badge.append(&fp_icon_area);
    fp_box.append(&fp_badge);
    auth_stack.add_named(&fp_box, Some("fingerprint"));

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
            let revealed: bool = w.property("visibility");
            if revealed {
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
    auth_stack.add_named(&pw_row, Some("password"));

    center.append(&auth_stack);

    // Status message
    let status_label = gtk4::Label::new(Some("Touch the sensor"));
    status_label.add_css_class("status-label");
    status_label.set_halign(gtk4::Align::Center);
    center.append(&status_label);

    // Segmented-control method switcher with sliding highlight pill
    let switcher_wrap = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    switcher_wrap.add_css_class("method-switcher");
    switcher_wrap.set_halign(gtk4::Align::Center);

    let switcher_overlay = gtk4::Overlay::new();

    let method_thumb = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    method_thumb.add_css_class("method-thumb");
    method_thumb.set_halign(gtk4::Align::Start);
    method_thumb.set_valign(gtk4::Align::Fill);
    method_thumb.set_can_target(false);

    let btn_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    btn_row.set_homogeneous(true);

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
    track.append(&method_thumb);
    btn_row.set_size_request(268, 34);

    switcher_overlay.set_child(Some(&track));
    switcher_overlay.add_overlay(&btn_row);
    switcher_wrap.append(&switcher_overlay);
    center.append(&switcher_wrap);

    root.append(&center);

    // Bottom spacer
    let bottom_spacer = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    bottom_spacer.set_vexpand(true);
    root.append(&bottom_spacer);

    // Bottom bar
    let bottom_bar = gtk4::CenterBox::new();
    bottom_bar.add_css_class("bottom-bar");
    bottom_bar.set_hexpand(true);

    let ui = Rc::new(SharedUi {
        mode,
        users,
        user_idx: Cell::new(0),
        sessions,
        session_idx: Cell::new(initial_session_idx),
        method: Cell::new(AuthMethod::Fingerprint),
        auth_busy: Cell::new(false),
        fp_available: Cell::new(true),
        center_stage: center.clone(),
        avatar_ring,
        avatar_container,
        fp_badge,
        fp_icon_area,
        fp_icon_pb,
        pw_row,
        pw_entry,
        auth_stack,
        status_label,
        method_thumb,
        btn_fp,
        btn_pw,
        theme,
        greetd,
        fp_cancel: RefCell::new(None),
        lock_tx,
        on_unlock: RefCell::new(None),
    });

    ui.refresh_avatar();

    // Bottom bar left: session selector (greeter/preview) + keyboard layout selector (all modes)
    let left_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    left_box.set_valign(gtk4::Align::End);
    if mode == AppMode::Preview {
        let demo_hint = gtk4::Label::new(Some("Preview:  F1 open  ·  F2 error shake  ·  F3 success fade"));
        demo_hint.add_css_class("bar-muted");
        demo_hint.set_valign(gtk4::Align::End);
        bottom_bar.set_center_widget(Some(&demo_hint));
    }

    if mode != AppMode::Lock {
        let session_btn = build_session_selector(Rc::clone(&ui));
        session_btn.set_valign(gtk4::Align::End);
        left_box.append(&session_btn);
    }
    if let Some(kb_widget) = build_keyboard_selector() {
        kb_widget.set_valign(gtk4::Align::End);
        left_box.append(&kb_widget);
    }
    bottom_bar.set_start_widget(Some(&left_box));

    if mode == AppMode::Preview {
        let demo_hint = gtk4::Label::new(Some("Preview:  F1 open  ·  F2 error shake  ·  F3 success fade"));
        demo_hint.add_css_class("bar-muted");
        demo_hint.set_valign(gtk4::Align::End);
        bottom_bar.set_center_widget(Some(&demo_hint));
    }

    let show_power = mode != AppMode::Lock || std::env::var_os("HYPRGREET_BOOT_LOCK").is_some();
    if show_power {
        let power_mode = if mode == AppMode::Preview {
            AppMode::Preview
        } else {
            AppMode::Greeter
        };
        let power_box = build_power_controls(power_mode);
        power_box.set_valign(gtk4::Align::End);
        bottom_bar.set_end_widget(Some(&power_box));
    }

    // Bottom bar as independent overlay layer so expanding menus never shift center content
    bottom_bar.set_valign(gtk4::Align::End);
    overlay.add_overlay(&root);
    overlay.add_overlay(&bottom_bar);
    window.set_child(Some(&overlay));

    // Wire user cycle button
    if let Some(user_btn) = user_btn_opt {
        let ui_u = Rc::clone(&ui);
        user_btn.connect_clicked(move |btn| {
            let next = (ui_u.user_idx.get() + 1) % ui_u.users.len();
            ui_u.user_idx.set(next);
            let name = ui_u.current_user();
            btn.set_label(&format!("{name}  ▾"));
            ui_u.refresh_avatar();
            ui_u.fp_available.set(true);
            ui_u.switch_to_fingerprint();
        });
    }

    // Wire method switcher buttons
    {
        let ui_fp = Rc::clone(&ui);
        ui.btn_fp.connect_clicked(move |_| {
            ui_fp.switch_to_fingerprint();
        });
    }
    {
        let ui_pw = Rc::clone(&ui);
        ui.btn_pw.connect_clicked(move |_| {
            ui_pw.switch_to_password(None);
        });
    }

    // Wire password submission
    {
        let ui_sub = Rc::clone(&ui);
        ui.pw_entry.connect_activate(move |_| {
            ui_sub.submit_password();
        });
    }
    {
        let ui_sub = Rc::clone(&ui);
        pw_submit.connect_clicked(move |_| {
            ui_sub.submit_password();
        });
    }

    // Global key controller: typing in fingerprint mode switches immediately to password!
    let key_ctrl = gtk4::EventControllerKey::new();
    key_ctrl.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let ui_key = Rc::clone(&ui);
    key_ctrl.connect_key_pressed(move |_, keyval, _, state| {
        if ui_key.mode == AppMode::Preview {
            if keyval == gdk::Key::F1 {
                ui_key.play_entrance();
                return glib::Propagation::Stop;
            }
            if keyval == gdk::Key::F2 {
                ui_key.set_fp_icon_svg(false, &ui_key.theme.red);
                ui_key.set_status("Incorrect — try again", "error");
                ui_key.trigger_shake();
                return glib::Propagation::Stop;
            }
            if keyval == gdk::Key::F3 {
                ui_key.set_fp_icon_svg(true, &ui_key.theme.green);
                ui_key.set_status("Verified", "success");
                let ui_back = Rc::clone(&ui_key);
                glib::timeout_add_local_once(Duration::from_millis(160), move || {
                    let ui_reopen = Rc::clone(&ui_back);
                    ui_back.play_exit_then(move || {
                        let ui_r = Rc::clone(&ui_reopen);
                        glib::timeout_add_local_once(Duration::from_millis(250), move || {
                            ui_r.play_entrance();
                            ui_r.switch_to_fingerprint();
                        });
                    });
                });
                return glib::Propagation::Stop;
            }
        }

        if keyval == gdk::Key::Escape {
            if ui_key.method.get() == AuthMethod::Password && ui_key.fp_available.get() {
                ui_key.switch_to_fingerprint();
                return glib::Propagation::Stop;
            }
            return glib::Propagation::Proceed;
        }

        if (keyval == gdk::Key::BackSpace || keyval == gdk::Key::Delete)
            && ui_key.method.get() == AuthMethod::Password
            && ui_key.pw_entry.text().is_empty()
        {
            return glib::Propagation::Stop;
        }

        if ui_key.method.get() == AuthMethod::Fingerprint {
            let has_mod = state.intersects(
                gdk::ModifierType::CONTROL_MASK
                    | gdk::ModifierType::ALT_MASK
                    | gdk::ModifierType::SUPER_MASK,
            );
            if !has_mod {
                if keyval == gdk::Key::Return || keyval == gdk::Key::KP_Enter {
                    ui_key.switch_to_password(None);
                    return glib::Propagation::Stop;
                }
                if let Some(ch) = keyval.to_unicode() {
                    if !ch.is_control() {
                        ui_key.switch_to_password(Some(ch));
                        return glib::Propagation::Stop;
                    }
                }
            }
        }
        glib::Propagation::Proceed
    });
    window.add_controller(key_ctrl);

    ui
}

fn build_session_selector(ui: Rc<SharedUi>) -> gtk4::MenuButton {
    let current = ui.current_session();
    let label = gtk4::Label::new(Some(&format!("󰍹  {}", current.name)));

    let popover = gtk4::Popover::new();
    popover.add_css_class("session-popover");
    popover.set_has_arrow(false);

    let list_box = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    let item_buttons: Rc<RefCell<Vec<gtk4::Button>>> = Rc::new(RefCell::new(Vec::new()));

    for (idx, session) in ui.sessions.iter().enumerate() {
        let btn = gtk4::Button::with_label(&session.name);
        btn.add_css_class("session-item");
        if idx == ui.session_idx.get() {
            btn.add_css_class("selected");
        }
        let ui_c = Rc::clone(&ui);
        let lbl_c = label.clone();
        let pop_c = popover.clone();
        let all_btns = Rc::clone(&item_buttons);
        let s_name = session.name.clone();
        btn.connect_clicked(move |_| {
            ui_c.session_idx.set(idx);
            lbl_c.set_text(&format!("󰍹  {s_name}"));
            for (i, b) in all_btns.borrow().iter().enumerate() {
                if i == idx {
                    b.add_css_class("selected");
                } else {
                    b.remove_css_class("selected");
                }
            }
            pop_c.popdown();
        });
        item_buttons.borrow_mut().push(btn.clone());
        list_box.append(&btn);
    }

    popover.set_child(Some(&list_box));

    let menu_btn = gtk4::MenuButton::new();
    menu_btn.add_css_class("bar-pill");
    menu_btn.set_child(Some(&label));
    menu_btn.set_popover(Some(&popover));
    menu_btn.set_direction(gtk4::ArrowType::Up);
    menu_btn
}

fn build_keyboard_selector() -> Option<gtk4::Box> {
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

    let menu_box = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    menu_box.add_css_class("inline-menu");

    let current: &KeyboardLayout = &layouts[initial_idx];
    let toggle_btn = gtk4::Button::with_label(&format!("󰌌  {}", current.short_label));
    toggle_btn.add_css_class("bar-pill");
    toggle_btn.set_halign(gtk4::Align::Start);

    let item_buttons: Rc<RefCell<Vec<gtk4::Button>>> = Rc::new(RefCell::new(Vec::new()));
    let active_idx = Rc::new(Cell::new(initial_idx));

    for layout in &layouts {
        let btn = gtk4::Button::with_label(&layout.full_label);
        btn.add_css_class("session-item");
        if layout.index == initial_idx {
            btn.add_css_class("selected");
        }
        let idx = layout.index;
        let short = layout.short_label.clone();
        let toggle_c = toggle_btn.clone();
        let rev_c = revealer.clone();
        let all_btns = Rc::clone(&item_buttons);
        let active_c = Rc::clone(&active_idx);

        btn.connect_clicked(move |_| {
            keyboard::switch_layout(idx);
            active_c.set(idx);
            toggle_c.set_label(&format!("󰌌  {short}"));
            for (i, b) in all_btns.borrow().iter().enumerate() {
                if i == idx {
                    b.add_css_class("selected");
                } else {
                    b.remove_css_class("selected");
                }
            }
            rev_c.set_reveal_child(false);
        });
        item_buttons.borrow_mut().push(btn.clone());
        menu_box.append(&btn);
    }

    revealer.set_child(Some(&menu_box));

    {
        let rev_t = revealer.clone();
        toggle_btn.connect_clicked(move |_| {
            rev_t.set_reveal_child(!rev_t.reveals_child());
        });
    }

    // Keep indicator in sync if user toggles layout via hardware shortcut (e.g. Alt+Shift)
    if layouts.len() > 1 {
        let layouts_poll = layouts.clone();
        let toggle_poll = toggle_btn.clone();
        let btns_poll = Rc::clone(&item_buttons);
        let active_poll = Rc::clone(&active_idx);
        glib::timeout_add_local(Duration::from_millis(800), move || {
            if let Some(live_idx) = keyboard::current_active_index() {
                if live_idx < layouts_poll.len() && live_idx != active_poll.get() {
                    active_poll.set(live_idx);
                    toggle_poll.set_label(&format!("󰌌  {}", layouts_poll[live_idx].short_label));
                    for (i, b) in btns_poll.borrow().iter().enumerate() {
                        if i == live_idx {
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
    container.append(&toggle_btn);
    Some(container)
}

fn build_power_controls(mode: AppMode) -> gtk4::Box {
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);

    let reboot_btn = make_confirmed_action_btn("󰜉  Reboot", "Confirm reboot?", move || {
        if mode == AppMode::Greeter {
            let _ = Command::new("systemctl").arg("reboot").spawn();
        }
    });

    let power_btn = make_confirmed_action_btn("⏻  Power off", "Confirm power off?", move || {
        if mode == AppMode::Greeter {
            let _ = Command::new("systemctl").arg("poweroff").spawn();
        }
    });

    row.append(&reboot_btn);
    row.append(&power_btn);
    row
}

fn make_confirmed_action_btn<F>(idle_label: &'static str, armed_label: &'static str, action: F) -> gtk4::Button
where
    F: Fn() + 'static,
{
    let btn = gtk4::Button::with_label(idle_label);
    btn.add_css_class("bar-pill");
    let armed = Rc::new(Cell::new(false));
    let armed_c = Rc::clone(&armed);

    btn.connect_clicked(move |b| {
        if armed_c.get() {
            armed_c.set(false);
            b.remove_css_class("danger-armed");
            b.set_label(idle_label);
            action();
        } else {
            armed_c.set(true);
            b.add_css_class("danger-armed");
            b.set_label(armed_label);
            let b_reset = b.clone();
            let a_reset = Rc::clone(&armed_c);
            glib::timeout_add_local_once(Duration::from_secs(4), move || {
                if a_reset.get() {
                    a_reset.set(false);
                    b_reset.remove_css_class("danger-armed");
                    b_reset.set_label(idle_label);
                }
            });
        }
    });
    btn
}

fn make_clock_widgets() -> (gtk4::Label, gtk4::Label) {
    let time_lbl = gtk4::Label::new(Some(&format_now("%H:%M")));
    time_lbl.add_css_class("clock-time");
    time_lbl.set_halign(gtk4::Align::Center);

    let date_lbl = gtk4::Label::new(Some(&format_date_now()));
    date_lbl.add_css_class("clock-date");
    date_lbl.set_halign(gtk4::Align::Center);

    let t_clone = time_lbl.clone();
    let d_clone = date_lbl.clone();
    glib::timeout_add_local(Duration::from_secs(1), move || {
        t_clone.set_text(&format_now("%H:%M"));
        d_clone.set_text(&format_date_now());
        glib::ControlFlow::Continue
    });

    (time_lbl, date_lbl)
}

fn format_now(fmt: &str) -> String {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        let c_fmt = std::ffi::CString::new(fmt).unwrap();
        let mut buf = [0u8; 128];
        let n = libc::strftime(
            buf.as_mut_ptr() as *mut libc::c_char,
            buf.len(),
            c_fmt.as_ptr(),
            &tm,
        );
        if n == 0 {
            return String::new();
        }
        String::from_utf8_lossy(&buf[..n]).into_owned()
    }
}

fn format_date_now() -> String {
    let raw = format_now("%A, %d %B");
    let mut chars = raw.chars();
    match chars.next() {
        None => raw,
        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
    }
}

fn poll_greetd_events(ui: Rc<SharedUi>, rx: Receiver<GreetdEvent>, app: gtk4::Application) {
    glib::timeout_add_local(Duration::from_millis(30), move || {
        while let Ok(ev) = rx.try_recv() {
            match ev {
                GreetdEvent::FingerprintReady(msg) => {
                    if ui.method.get() == AuthMethod::Fingerprint {
                        ui.set_status(&msg, "scanning");
                    }
                }
                GreetdEvent::NeedPassword(prompt) => {
                    ui.auth_busy.set(false);
                    ui.pw_entry.set_sensitive(true);
                    let was_fp = ui.method.get() == AuthMethod::Fingerprint;
                    ui.method.set(AuthMethod::Password);
                    ui.auth_stack.set_visible_child_name("password");
                    ui.method_thumb.add_css_class("pos-right");
                    ui.btn_pw.add_css_class("active");
                    ui.btn_fp.remove_css_class("active");
                    if was_fp {
                        ui.set_status("Use your password", "warn");
                    } else if !prompt.is_empty() && !prompt.eq_ignore_ascii_case("password:") {
                        ui.set_status(&prompt, "");
                    } else {
                        ui.set_status("Enter your password", "");
                    }
                    ui.pw_entry.grab_focus();
                }
                GreetdEvent::Info(msg) => {
                    let st = if msg.to_lowercase().contains("match") || msg.to_lowercase().contains("try") {
                        "warn"
                    } else {
                        "scanning"
                    };
                    ui.set_status(&msg, st);
                }
                GreetdEvent::Error(err) => {
                    ui.auth_busy.set(false);
                    ui.pw_entry.set_sensitive(true);
                    ui.pw_entry.set_text("");
                    ui.set_status(&err, "error");
                    ui.trigger_shake();
                    // Re-arm password session automatically so the user can retry right away
                    if ui.method.get() == AuthMethod::Password {
                        if let Some(ref client) = ui.greetd {
                            client.start_password(&ui.current_user());
                        }
                        ui.pw_entry.grab_focus();
                    }
                }
                GreetdEvent::Authenticated => {
                    ui.set_fp_icon_svg(true, &ui.theme.green);
                    ui.set_status("Starting session...", "success");
                    let ui_c = Rc::clone(&ui);
                    glib::timeout_add_local_once(Duration::from_millis(130), move || {
                        let ui_launch = Rc::clone(&ui_c);
                        ui_c.play_exit_then(move || {
                            let session = ui_launch.current_session();
                            if let Some(ref client) = ui_launch.greetd {
                                client.launch_session(session);
                            }
                        });
                    });
                }
                GreetdEvent::SessionStarted => {
                    app.quit();
                    return glib::ControlFlow::Break;
                }
            }
        }
        glib::ControlFlow::Continue
    });
}

fn poll_lock_events(ui: Rc<SharedUi>, rx: Receiver<LockMsg>) {
    glib::timeout_add_local(Duration::from_millis(30), move || {
        while let Ok(msg) = rx.try_recv() {
            match msg {
                LockMsg::Fprint(ev) => match ev {
                    FprintEvent::Ready => {
                        if ui.method.get() == AuthMethod::Fingerprint {
                            ui.set_status("Touch the sensor", "scanning");
                        }
                    }
                    FprintEvent::Match => {
                        ui.set_fp_icon_svg(true, &ui.theme.green);
                        ui.set_status("Verified", "success");
                        let ui_u = Rc::clone(&ui);
                        glib::timeout_add_local_once(Duration::from_millis(130), move || {
                            let ui_done = Rc::clone(&ui_u);
                            ui_u.play_exit_then(move || {
                                ui_done.trigger_unlock();
                            });
                        });
                    }
                    FprintEvent::Retry(hint) => {
                        if ui.method.get() == AuthMethod::Fingerprint {
                            ui.set_status(&hint, "warn");
                            ui.trigger_shake();
                        }
                    }
                    FprintEvent::NoMatch { remaining } => {
                        if ui.method.get() == AuthMethod::Fingerprint {
                            ui.set_fp_icon_svg(false, &ui.theme.red);
                            ui.trigger_shake();
                            if remaining > 0 {
                                ui.set_status(
                                    &format!("Didn't match ({remaining} left)"),
                                    "error",
                                );
                            } else {
                                ui.set_status("Too many attempts — use password", "error");
                                ui.switch_to_password(None);
                            }
                        }
                    }
                    FprintEvent::Unavailable(reason) => {
                        ui.fp_available.set(false);
                        ui.btn_fp.set_sensitive(false);
                        let _ = reason;
                        ui.set_status("Use your password", "");
                        ui.switch_to_password(None);
                    }
                },
                LockMsg::PamOk => {
                    ui.set_status("Unlocked", "success");
                    let ui_u = Rc::clone(&ui);
                    glib::timeout_add_local_once(Duration::from_millis(110), move || {
                        let ui_done = Rc::clone(&ui_u);
                        ui_u.play_exit_then(move || {
                            ui_done.trigger_unlock();
                        });
                    });
                }
                LockMsg::PamErr => {
                    ui.auth_busy.set(false);
                    ui.pw_entry.set_sensitive(true);
                    ui.pw_entry.set_text("");
                    ui.set_status("Incorrect password", "error");
                    ui.trigger_shake();
                    ui.pw_entry.grab_focus();
                }
            }
        }
        glib::ControlFlow::Continue
    });
}

fn render_svg_pixbuf(svg: &str, px: i32) -> Option<gtk4::gdk_pixbuf::Pixbuf> {
    let loader = gtk4::gdk_pixbuf::PixbufLoader::with_mime_type("image/svg+xml").ok()?;
    loader.set_size(px, px);
    loader.write(svg.as_bytes()).ok()?;
    loader.close().ok()?;
    loader.pixbuf()
}

fn fingerprint_svg(color: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="112" height="112" fill="none" stroke="{color}" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="M12 10a2 2 0 0 0-2 2c0 1.02-.1 2.51-.26 4"/><path d="M14 13.12c0 2.38 0 6.38-1 8.88"/><path d="M17.29 21.02c.12-.6.43-2.3.5-3.02"/><path d="M2 12a10 10 0 0 1 18-6"/><path d="M2 16h.01"/><path d="M21.8 16c.2-2 .131-5.354 0-6"/><path d="M5 19.5C5.5 18 6 15 6 12a6 6 0 0 1 .34-2"/><path d="M8.65 22c.21-.66.45-1.32.57-2"/><path d="M9 6.8a6 6 0 0 1 9 5.2v2"/></svg>"##
    )
}

fn check_svg(color: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="112" height="112" fill="none" stroke="{color}" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"##
    )
}
