pub mod events;
pub mod state;
pub mod widgets;

use gtk4::gdk;
use gtk4::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc;

use crate::auth::greetd::GreetdClient;
use crate::platform::session_lock::SessionLock;
use crate::platform::sessions::{
    current_username, discover_sessions, discover_users, load_last_session_id,
};
use crate::theme::Theme;

use self::events::{attach_key_controller, poll_greetd_events, poll_lock_events};
use self::state::{AppMode, AuthMethod, LockMsg, SharedUi};
use self::widgets::{
    build_keyboard_selector, build_power_controls, build_session_selector, make_background_overlay,
    make_clock_widgets,
};

pub fn build_app_ui(
    app: &gtk4::Application,
    mode: AppMode,
    lock_opt: Option<SessionLock>,
    lock_authenticated: Rc<Cell<bool>>,
) {
    if let Some(settings) = gtk4::Settings::default() {
        settings.set_gtk_error_bell(false);
    }
    let theme = Theme::load_for_mode(mode == AppMode::Greeter);
    theme.apply_to_display();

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

    // Never touch session files or last-session cache before acquiring a session lock.
    let (sessions, initial_session_idx) = if mode == AppMode::Lock {
        (Vec::new(), 0)
    } else {
        let s = discover_sessions();
        let idx = load_last_session_id()
            .and_then(|id| s.iter().position(|e| e.id == id))
            .unwrap_or(0);
        (s, idx)
    };

    let window = create_window(app, mode);
    let (primary_overlay, ui) = build_primary_window(
        &window,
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

    present_for_mode(
        app,
        mode,
        window,
        primary_overlay,
        ui,
        lock_opt,
        lock_authenticated,
    );
}

struct LockMonitors {
    primary: Option<(gdk::Monitor, gtk4::Window)>,
    secondaries: Vec<(gdk::Monitor, gtk4::Window)>,
    primary_overlay: gtk4::Overlay,
    initial_window: Option<gtk4::Window>,
}

fn handle_monitor_invalidated(
    monitors: &Rc<RefCell<LockMonitors>>,
    dead: &gdk::Monitor,
    ui: &Rc<SharedUi>,
) {
    // Extract widget moves under borrow, then perform GTK calls AFTER releasing the RefCell borrow
    // so re-entrant GTK/Wayland signals can never trigger a double-borrow panic.
    let promotion: Option<(gtk4::Window, gtk4::Window, gtk4::Overlay)> = {
        let mut state = monitors.borrow_mut();
        state.secondaries.retain(|(m, _)| m != dead);

        let was_primary = state.primary.as_ref().is_some_and(|(m, _)| m == dead);
        if !was_primary {
            return;
        }

        let old_win = state.primary.take().map(|(_, w)| w);
        let overlay = state.primary_overlay.clone();
        if let Some((surv_mon, surv_win)) = state.secondaries.pop() {
            state.primary = Some((surv_mon, surv_win.clone()));
            old_win.map(|old| (old, surv_win, overlay))
        } else {
            drop(state);
            if let Some(old) = old_win {
                old.set_child(None::<&gtk4::Widget>);
            }
            return;
        }
    };

    if let Some((old_win, surv_win, overlay)) = promotion {
        old_win.set_child(None::<&gtk4::Widget>);
        surv_win.set_child(Some(&overlay));
        attach_key_controller(&surv_win, Rc::clone(ui));
        if ui.method.get() == AuthMethod::Password {
            ui.pw_entry.grab_focus();
        }
    }
}

fn present_for_mode(
    app: &gtk4::Application,
    mode: AppMode,
    window: gtk4::Window,
    primary_overlay: gtk4::Overlay,
    ui: Rc<SharedUi>,
    lock_opt: Option<SessionLock>,
    lock_authenticated: Rc<Cell<bool>>,
) {
    match mode {
        AppMode::Lock => {
            let lock = lock_opt.expect("SessionLock required in Lock mode");
            // Keep an explicit application hold for the session-lock lifetime so disconnecting
            // the last monitor (destroying the last GtkWindow) never causes GTK to exit while locked.
            let app_hold = Rc::new(RefCell::new(Some(app.hold())));

            let (lock_u, auth_u) = (lock.clone(), Rc::clone(&lock_authenticated));
            *ui.on_unlock.borrow_mut() = Some(Box::new(move || {
                auth_u.set(true);
                lock_u.unlock();
            }));

            let monitors = Rc::new(RefCell::new(LockMonitors {
                primary: None,
                secondaries: Vec::new(),
                primary_overlay,
                initial_window: Some(window),
            }));

            let (app_u, ui_u, mon_u, hold_u) = (
                app.clone(),
                Rc::clone(&ui),
                Rc::clone(&monitors),
                Rc::clone(&app_hold),
            );
            lock.connect_unlocked(move || {
                ui_u.cancel_lock_fprint();
                {
                    let mut st = mon_u.borrow_mut();
                    st.primary = None;
                    st.secondaries.clear();
                    st.initial_window = None;
                }
                hold_u.borrow_mut().take();
                app_u.quit();
            });

            let (app_f, ui_f, hold_f) = (app.clone(), Rc::clone(&ui), Rc::clone(&app_hold));
            lock.connect_failed(move || {
                eprintln!("hyprgreet: failed to acquire Wayland session lock");
                ui_f.cancel_lock_fprint();
                hold_f.borrow_mut().take();
                app_f.quit();
            });

            let (lock_m, app_m, ui_m, mon_m) = (
                lock.clone(),
                app.clone(),
                Rc::clone(&ui),
                Rc::clone(&monitors),
            );
            lock.connect_monitor(move |monitor| {
                if !monitor.is_valid() {
                    return;
                }
                let (mon_inv, ui_inv) = (Rc::clone(&mon_m), Rc::clone(&ui_m));
                monitor.connect_invalidate(move |dead| {
                    handle_monitor_invalidated(&mon_inv, dead, &ui_inv);
                });

                // Prepare and register the window under borrow, then release the RefCell borrow
                // BEFORE calling GTK/Wayland `assign_window_to_monitor` to avoid re-entrant borrows.
                let (win_to_assign, is_primary) = {
                    let mut st = mon_m.borrow_mut();
                    if st.primary.is_none() {
                        let win = if let Some(initial) = st.initial_window.take() {
                            initial
                        } else {
                            let fresh = create_window(&app_m, AppMode::Lock);
                            fresh.set_child(Some(&st.primary_overlay));
                            attach_key_controller(&fresh, Rc::clone(&ui_m));
                            fresh
                        };
                        st.primary = Some((monitor.clone(), win.clone()));
                        (win, true)
                    } else {
                        let sec = build_secondary_lock_window(&app_m);
                        st.secondaries.push((monitor.clone(), sec.clone()));
                        (sec, false)
                    }
                };

                lock_m.assign_window_to_monitor(&win_to_assign, &monitor);
                if is_primary && ui_m.method.get() == AuthMethod::Password {
                    ui_m.pw_entry.grab_focus();
                }
            });

            if !lock.lock() {
                eprintln!("hyprgreet: compositor refused session lock");
                app_hold.borrow_mut().take();
                app.quit();
                return;
            }
            ui.play_entrance();
            ui.switch_to_fingerprint();
        }
        AppMode::Greeter => {
            window.fullscreen();
            window.present();
            ui.play_entrance();
            ui.switch_to_fingerprint();
        }
        AppMode::Preview => {
            window.set_default_size(1280, 760);
            window.set_title(Some("hyprgreet — preview"));
            window.present();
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

fn build_secondary_lock_window(app: &gtk4::Application) -> gtk4::Window {
    let win = create_window(app, AppMode::Lock);
    let overlay = make_background_overlay();
    let center = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    center.set_halign(gtk4::Align::Center);
    center.set_valign(gtk4::Align::Center);

    let (clock, date) = make_clock_widgets();
    center.append(&clock);
    center.append(&date);
    overlay.add_overlay(&center);
    win.set_child(Some(&overlay));
    win
}

#[allow(clippy::too_many_arguments)]
fn build_primary_window(
    window: &gtk4::Window,
    mode: AppMode,
    theme: Theme,
    users: Vec<String>,
    sessions: Vec<crate::platform::sessions::SessionEntry>,
    initial_session_idx: usize,
    greetd: Option<GreetdClient>,
    lock_tx: Option<mpsc::Sender<LockMsg>>,
) -> (gtk4::Overlay, Rc<SharedUi>) {
    let overlay = make_background_overlay();
    let root = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    root.set_hexpand(true);
    root.set_vexpand(true);

    let top_spacer = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    top_spacer.set_vexpand(true);
    root.append(&top_spacer);

    let center = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    center.add_css_class("center-stage");
    center.set_halign(gtk4::Align::Center);
    center.set_valign(gtk4::Align::Center);

    let (clock_lbl, date_lbl) = make_clock_widgets();
    center.append(&clock_lbl);
    center.append(&date_lbl);

    let (avatar_ring, avatar_container) = widgets::build_avatar_frame();
    center.append(&avatar_ring);

    let first_user = users.first().cloned().unwrap_or_else(current_username);
    let user_btn_opt = widgets::build_user_header(
        &center,
        &first_user,
        users.len() > 1 && mode != AppMode::Lock,
    );

    let auth_widgets = widgets::build_auth_stack(&theme);
    center.append(&auth_widgets.stack);

    let status_label = gtk4::Label::new(Some("Touch the sensor"));
    status_label.add_css_class("status-label");
    status_label.set_halign(gtk4::Align::Center);
    center.append(&status_label);

    let (switcher, method_thumb, btn_fp, btn_pw) = widgets::build_method_switcher();
    center.append(&switcher);
    root.append(&center);

    let bottom_spacer = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    bottom_spacer.set_vexpand(true);
    root.append(&bottom_spacer);

    let ui = SharedUi::new(
        mode,
        theme,
        users,
        sessions,
        initial_session_idx,
        center,
        avatar_ring,
        avatar_container,
        auth_widgets.fp_badge,
        auth_widgets.fp_icon_area,
        auth_widgets.fp_icon_pb,
        auth_widgets.pw_row,
        auth_widgets.pw_entry,
        auth_widgets.stack,
        status_label,
        method_thumb,
        btn_fp,
        btn_pw,
        greetd,
        lock_tx,
    );
    ui.refresh_avatar();

    let bottom_bar = build_bottom_bar(mode, Rc::clone(&ui));
    bottom_bar.set_valign(gtk4::Align::End);
    overlay.add_overlay(&root);
    overlay.add_overlay(&bottom_bar);
    window.set_child(Some(&overlay));

    wire_interactions(window, Rc::clone(&ui), user_btn_opt, auth_widgets.pw_submit);
    (overlay, ui)
}

fn build_bottom_bar(mode: AppMode, ui: Rc<SharedUi>) -> gtk4::CenterBox {
    let bar = gtk4::CenterBox::new();
    bar.add_css_class("bottom-bar");
    bar.set_hexpand(true);

    let left = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    left.set_valign(gtk4::Align::End);
    if mode != AppMode::Lock {
        let session_btn = build_session_selector(Rc::clone(&ui));
        session_btn.set_valign(gtk4::Align::End);
        left.append(&session_btn);
    }
    if let Some(kb) = build_keyboard_selector() {
        kb.set_valign(gtk4::Align::End);
        left.append(&kb);
    }
    bar.set_start_widget(Some(&left));

    if mode == AppMode::Preview {
        let hint = gtk4::Label::new(Some(
            "Preview:  F1 open  ·  F2 error shake  ·  F3 success fade",
        ));
        hint.add_css_class("bar-muted");
        hint.set_valign(gtk4::Align::End);
        bar.set_center_widget(Some(&hint));
    }

    let show_power = mode != AppMode::Lock || std::env::var_os("HYPRGREET_BOOT_LOCK").is_some();
    if show_power {
        let power_mode = if mode == AppMode::Preview {
            AppMode::Preview
        } else {
            AppMode::Greeter
        };
        let power = build_power_controls(power_mode);
        power.set_valign(gtk4::Align::End);
        bar.set_end_widget(Some(&power));
    }
    bar
}

fn wire_interactions(
    window: &gtk4::Window,
    ui: Rc<SharedUi>,
    user_btn_opt: Option<gtk4::Button>,
    pw_submit: gtk4::Button,
) {
    if let Some(btn) = user_btn_opt {
        let ui_u = Rc::clone(&ui);
        btn.connect_clicked(move |b| {
            let next = (ui_u.user_idx.get() + 1) % ui_u.users.len();
            ui_u.user_idx.set(next);
            b.set_label(&format!("{}  ▾", ui_u.current_user()));
            ui_u.refresh_avatar();
            ui_u.fp_available.set(true);
            ui_u.switch_to_fingerprint();
        });
    }

    let ui_fp = Rc::clone(&ui);
    ui.btn_fp
        .connect_clicked(move |_| ui_fp.switch_to_fingerprint());

    let ui_pw = Rc::clone(&ui);
    ui.btn_pw
        .connect_clicked(move |_| ui_pw.switch_to_password(None));

    let ui_act = Rc::clone(&ui);
    ui.pw_entry
        .connect_activate(move |_| ui_act.submit_password());

    let ui_sub = Rc::clone(&ui);
    pw_submit.connect_clicked(move |_| ui_sub.submit_password());

    attach_key_controller(window, ui);
}
