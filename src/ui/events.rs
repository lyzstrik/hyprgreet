use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use crate::auth::fprint::FprintEvent;
use crate::auth::greetd::GreetdEvent;

use super::state::{AppMode, AuthMethod, FpIconTone, LockMsg, SharedUi};

pub fn attach_key_controller(window: &gtk4::Window, ui: Rc<SharedUi>) {
    let ctrl = gtk4::EventControllerKey::new();
    ctrl.set_propagation_phase(gtk4::PropagationPhase::Capture);

    ctrl.connect_key_pressed(move |_, keyval, _, state| {
        if ui.mode == AppMode::Preview && handle_preview_shortcut(&ui, keyval) {
            return glib::Propagation::Stop;
        }

        if keyval == gdk::Key::Escape {
            if ui.method.get() == AuthMethod::Password && ui.fp_available.get() {
                ui.switch_to_fingerprint();
                return glib::Propagation::Stop;
            }
            return glib::Propagation::Proceed;
        }

        if (keyval == gdk::Key::BackSpace || keyval == gdk::Key::Delete)
            && ui.method.get() == AuthMethod::Password
            && ui.pw_entry.text().is_empty()
        {
            return glib::Propagation::Stop;
        }

        if ui.method.get() == AuthMethod::Fingerprint {
            let has_mod = state.intersects(
                gdk::ModifierType::CONTROL_MASK
                    | gdk::ModifierType::ALT_MASK
                    | gdk::ModifierType::SUPER_MASK,
            );
            if !has_mod {
                if keyval == gdk::Key::Return || keyval == gdk::Key::KP_Enter {
                    ui.switch_to_password(None);
                    return glib::Propagation::Stop;
                }
                if let Some(ch) = keyval.to_unicode() {
                    if !ch.is_control() {
                        ui.switch_to_password(Some(ch));
                        return glib::Propagation::Stop;
                    }
                }
            }
        }
        glib::Propagation::Proceed
    });

    window.add_controller(ctrl);
}

fn handle_preview_shortcut(ui: &Rc<SharedUi>, keyval: gdk::Key) -> bool {
    if keyval == gdk::Key::F1 {
        ui.play_entrance();
        return true;
    }
    if keyval == gdk::Key::F2 {
        ui.set_fp_icon(false, FpIconTone::Red);
        ui.set_status("Incorrect — try again", "error");
        ui.trigger_shake();
        return true;
    }
    if keyval == gdk::Key::F3 {
        ui.set_fp_icon(true, FpIconTone::Green);
        ui.set_status("Verified", "success");
        let ui_back = Rc::clone(ui);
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
        return true;
    }
    false
}

pub fn poll_greetd_events(ui: Rc<SharedUi>, rx: Receiver<GreetdEvent>, app: gtk4::Application) {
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
                GreetdEvent::Info(msg) => ui.set_status(&msg, info_state(&msg)),
                GreetdEvent::Error(err) => {
                    ui.auth_busy.set(false);
                    ui.pw_entry.set_sensitive(true);
                    ui.pw_entry.set_text("");
                    ui.set_status(&err, "error");
                    ui.trigger_shake();
                    if ui.method.get() == AuthMethod::Password {
                        if let Some(ref client) = ui.greetd {
                            client.start_password(&ui.current_user());
                        }
                        ui.pw_entry.grab_focus();
                    }
                }
                GreetdEvent::Authenticated => {
                    ui.set_fp_icon(true, FpIconTone::Green);
                    ui.set_status("Starting session...", "success");
                    let ui_c = Rc::clone(&ui);
                    glib::timeout_add_local_once(Duration::from_millis(130), move || {
                        let ui_launch = Rc::clone(&ui_c);
                        ui_c.play_exit_then(move || {
                            if let Some(ref client) = ui_launch.greetd {
                                client.launch_session(ui_launch.current_session());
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

/// Status state for a PAM info message: FIDO2/U2F touch prompts read as "scanning", not warnings.
fn info_state(msg: &str) -> &'static str {
    let lower = msg.to_lowercase();
    let is_security_key = ["touch the device", "security key", "u2f", "fido", "yubikey"]
        .iter()
        .any(|k| lower.contains(k));
    if !is_security_key && (lower.contains("match") || lower.contains("try")) {
        "warn"
    } else {
        "scanning"
    }
}

pub fn poll_lock_events(ui: Rc<SharedUi>, rx: Receiver<LockMsg>) {
    glib::timeout_add_local(Duration::from_millis(30), move || {
        while let Ok(msg) = rx.try_recv() {
            if ui.unlocked.get() {
                return glib::ControlFlow::Break;
            }
            match msg {
                LockMsg::Fprint { gen, event } => {
                    if gen != ui.attempt_gen.get() {
                        continue;
                    }
                    match event {
                        FprintEvent::Ready => {
                            if ui.method.get() == AuthMethod::Fingerprint {
                                ui.set_status("Touch the sensor", "scanning");
                            }
                        }
                        FprintEvent::Match => {
                            ui.set_fp_icon(true, FpIconTone::Green);
                            ui.set_status("Verified", "success");
                            let ui_u = Rc::clone(&ui);
                            glib::timeout_add_local_once(Duration::from_millis(130), move || {
                                let ui_done = Rc::clone(&ui_u);
                                ui_u.play_exit_then(move || ui_done.trigger_unlock());
                            });
                        }
                        FprintEvent::Retry(hint) => {
                            if ui.method.get() == AuthMethod::Fingerprint {
                                ui.set_status(&hint, "warn");
                                ui.trigger_shake();
                            }
                        }
                        FprintEvent::NoMatch { remaining } => {
                            ui.fp_remaining.set(remaining);
                            if ui.method.get() == AuthMethod::Fingerprint {
                                ui.set_fp_icon(false, FpIconTone::Red);
                                ui.trigger_shake();
                                if remaining > 0 {
                                    ui.set_status(
                                        &format!("Didn't match ({remaining} left)"),
                                        "error",
                                    );
                                } else {
                                    ui.btn_fp.set_sensitive(false);
                                    ui.set_status("Too many attempts — use password", "error");
                                    ui.switch_to_password(None);
                                }
                            }
                        }
                        FprintEvent::Unavailable => {
                            ui.fp_available.set(false);
                            ui.btn_fp.set_sensitive(false);
                            ui.set_status("Use your password", "");
                            ui.switch_to_password(None);
                        }
                    }
                }
                LockMsg::PamOk { gen } => {
                    if gen != ui.attempt_gen.get() {
                        continue;
                    }
                    ui.set_status("Unlocked", "success");
                    let ui_u = Rc::clone(&ui);
                    glib::timeout_add_local_once(Duration::from_millis(110), move || {
                        let ui_done = Rc::clone(&ui_u);
                        ui_u.play_exit_then(move || ui_done.trigger_unlock());
                    });
                }
                LockMsg::PamErr { gen, message } => {
                    if gen != ui.attempt_gen.get() {
                        continue;
                    }
                    ui.auth_busy.set(false);
                    ui.pw_entry.set_sensitive(true);
                    ui.pw_entry.set_text("");
                    ui.set_status(&message, "error");
                    ui.trigger_shake();
                    ui.pw_entry.grab_focus();
                }
            }
        }
        glib::ControlFlow::Continue
    });
}

#[cfg(test)]
mod tests {
    use super::info_state;

    #[test]
    fn security_key_prompts_scan_instead_of_warn() {
        assert_eq!(info_state("Please touch the device."), "scanning");
        assert_eq!(info_state("Touch your YubiKey (try again)"), "scanning");
        assert_eq!(info_state("Insert your U2F device"), "scanning");
        assert_eq!(info_state("FIDO2 key: retry"), "scanning");
        assert_eq!(info_state("Didn't match — try again"), "warn");
        assert_eq!(info_state("Touch the sensor"), "scanning");
    }
}
