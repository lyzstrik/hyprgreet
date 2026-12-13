use gtk4::glib;
use gtk4::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::auth::fprint::{self, FprintEvent};
use crate::auth::greetd::GreetdClient;
use crate::auth::pam;
use crate::config::{ClockConfig, Config};
use crate::platform::battery::read_battery;
use crate::platform::sessions::{current_username, SessionEntry};
use crate::theme::Theme;

use super::widgets::{
    apply_stage_position, build_avatar_widget, format_date, format_time, set_background_child,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    Greeter,
    Lock,
    Preview,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthMethod {
    Fingerprint,
    Password,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FpIconTone {
    Blue,
    Green,
    Red,
}

pub enum LockMsg {
    Fprint { gen: u64, event: FprintEvent },
    PamOk { gen: u64 },
    PamErr { gen: u64, message: String },
}

pub struct SharedUi {
    pub mode: AppMode,
    pub theme: RefCell<Theme>,
    pub config: RefCell<Config>,
    pub clock_cfg: Rc<RefCell<ClockConfig>>,
    pub css_provider: RefCell<Option<gtk4::CssProvider>>,
    pub users: Vec<String>,
    pub user_idx: Cell<usize>,
    pub sessions: Vec<SessionEntry>,
    pub session_idx: Cell<usize>,
    pub method: Cell<AuthMethod>,
    pub auth_busy: Cell<bool>,
    pub fp_available: Cell<bool>,
    pub fp_remaining: Cell<u8>,
    pub attempt_gen: Cell<u64>,
    pub unlocked: Cell<bool>,
    pub fp_icon_verified: Cell<bool>,
    pub fp_icon_tone: Cell<FpIconTone>,

    pub bg_holder: gtk4::Box,
    pub center_stage: gtk4::Box,
    pub clock_lbl: gtk4::Label,
    pub date_lbl: gtk4::Label,
    pub avatar_ring: gtk4::Box,
    pub avatar_container: gtk4::Box,
    pub fp_badge: gtk4::Box,
    pub fp_icon_area: gtk4::DrawingArea,
    pub fp_icon_pb: Rc<RefCell<Option<gtk4::gdk_pixbuf::Pixbuf>>>,
    pub pw_row: gtk4::Box,
    pub pw_entry: gtk4::PasswordEntry,
    pub auth_stack: gtk4::Stack,
    pub status_label: gtk4::Label,
    pub method_thumb: gtk4::Box,
    pub btn_fp: gtk4::Button,
    pub btn_pw: gtk4::Button,
    pub session_widget: RefCell<Option<gtk4::Widget>>,
    pub kb_widget: RefCell<Option<gtk4::Widget>>,
    pub power_widget: RefCell<Option<gtk4::Widget>>,
    pub battery_widget: RefCell<Option<gtk4::Label>>,

    pub greetd: Option<GreetdClient>,
    pub fp_cancel: RefCell<Option<Arc<AtomicBool>>>,
    pub lock_tx: Option<Sender<LockMsg>>,
    pub on_unlock: RefCell<Option<Box<dyn Fn()>>>,
}

impl SharedUi {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        mode: AppMode,
        theme: Theme,
        config: Config,
        clock_cfg: Rc<RefCell<ClockConfig>>,
        css_provider: Option<gtk4::CssProvider>,
        users: Vec<String>,
        sessions: Vec<SessionEntry>,
        initial_session_idx: usize,
        bg_holder: gtk4::Box,
        center_stage: gtk4::Box,
        clock_lbl: gtk4::Label,
        date_lbl: gtk4::Label,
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
        greetd: Option<GreetdClient>,
        lock_tx: Option<Sender<LockMsg>>,
    ) -> Rc<Self> {
        let max_fp = config.auth.max_fp_tries;
        Rc::new(Self {
            mode,
            theme: RefCell::new(theme),
            config: RefCell::new(config),
            clock_cfg,
            css_provider: RefCell::new(css_provider),
            users,
            user_idx: Cell::new(0),
            sessions,
            session_idx: Cell::new(initial_session_idx),
            method: Cell::new(AuthMethod::Fingerprint),
            auth_busy: Cell::new(false),
            fp_available: Cell::new(true),
            fp_remaining: Cell::new(max_fp),
            attempt_gen: Cell::new(0),
            unlocked: Cell::new(false),
            fp_icon_verified: Cell::new(false),
            fp_icon_tone: Cell::new(FpIconTone::Blue),
            bg_holder,
            center_stage,
            clock_lbl,
            date_lbl,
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
            session_widget: RefCell::new(None),
            kb_widget: RefCell::new(None),
            power_widget: RefCell::new(None),
            battery_widget: RefCell::new(None),
            greetd,
            fp_cancel: RefCell::new(None),
            lock_tx,
            on_unlock: RefCell::new(None),
        })
    }

    pub fn current_user(&self) -> String {
        self.users
            .get(self.user_idx.get())
            .cloned()
            .unwrap_or_else(current_username)
    }

    pub fn current_session(&self) -> SessionEntry {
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

    pub fn set_status(&self, text: &str, state: &str) {
        self.status_label.set_text(text);
        for cls in [
            "state-scanning",
            "state-success",
            "state-error",
            "state-warn",
        ] {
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

    pub fn set_fp_icon(&self, verified: bool, tone: FpIconTone) {
        self.fp_icon_verified.set(verified);
        self.fp_icon_tone.set(tone);
        let icon = if verified {
            "icons/check.svg"
        } else {
            "icons/fingerprint.svg"
        };
        let pb = {
            let theme = self.theme.borrow();
            let color = match tone {
                FpIconTone::Blue => &theme.blue,
                FpIconTone::Green => &theme.green,
                FpIconTone::Red => &theme.red,
            };
            theme.load_icon_pixbuf(icon, color, 112)
        };
        *self.fp_icon_pb.borrow_mut() = pb;
        self.fp_icon_area.queue_draw();
    }

    pub fn reload_live(self: &Rc<Self>, new_cfg: Config, new_theme: Theme) {
        let new_provider = new_theme.apply_to_display(&new_cfg);
        if let Some(old) = self.css_provider.borrow_mut().replace_opt(new_provider) {
            Theme::remove_css_provider(&old);
        }

        let old_bg_path = self.config.borrow().background.path.clone();
        let old_avatar_size = self.config.borrow().layout.avatar_size;
        let theme_name = new_theme.name.clone();

        *self.clock_cfg.borrow_mut() = new_cfg.clock.clone();
        self.clock_lbl.set_visible(new_cfg.clock.enabled);
        self.date_lbl.set_visible(new_cfg.clock.enabled);
        if new_cfg.clock.enabled {
            self.clock_lbl.set_text(&format_time(&new_cfg.clock.format));
            self.date_lbl
                .set_text(&format_date(&new_cfg.clock.date_format));
        }

        apply_stage_position(&self.center_stage, new_cfg.layout.position);
        self.avatar_ring.set_visible(new_cfg.layout.show_avatar);
        if let Some(ref w) = *self.session_widget.borrow() {
            w.set_visible(new_cfg.layout.show_session);
        }
        if let Some(ref w) = *self.kb_widget.borrow() {
            w.set_visible(new_cfg.layout.show_keyboard);
        }
        if let Some(ref w) = *self.power_widget.borrow() {
            w.set_visible(new_cfg.layout.show_power);
        }

        let bg_changed = old_bg_path != new_cfg.background.path;
        let avatar_size_changed = old_avatar_size != new_cfg.layout.avatar_size;
        if bg_changed {
            set_background_child(&self.bg_holder, &new_cfg);
        }

        self.fp_remaining.set(new_cfg.auth.max_fp_tries);
        *self.config.borrow_mut() = new_cfg;
        *self.theme.borrow_mut() = new_theme;

        if avatar_size_changed {
            self.refresh_avatar();
        }
        self.refresh_battery();
        self.set_fp_icon(self.fp_icon_verified.get(), self.fp_icon_tone.get());
        self.set_status(&format!("Live reload: {theme_name}"), "scanning");
    }

    /// Re-reads sysfs; hides the pill when disabled in config or no battery exists.
    pub fn refresh_battery(&self) {
        let Some(ref pill) = *self.battery_widget.borrow() else {
            return;
        };
        let info = if self.config.borrow().layout.show_battery {
            read_battery()
        } else {
            None
        };
        if let Some(ref b) = info {
            pill.set_text(&b.label());
        }
        pill.set_visible(info.is_some());
    }

    pub fn trigger_shake(&self) {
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

    pub fn play_entrance(&self) {
        self.center_stage.remove_css_class("stage-leaving");
        self.center_stage.remove_css_class("stage-visible");
        let stage = self.center_stage.clone();
        glib::timeout_add_local_once(Duration::from_millis(20), move || {
            stage.add_css_class("stage-visible");
        });
    }

    pub fn play_exit_then<F: Fn() + 'static>(&self, after: F) {
        self.center_stage.remove_css_class("stage-visible");
        self.center_stage.add_css_class("stage-leaving");
        glib::timeout_add_local_once(Duration::from_millis(165), after);
    }

    pub fn cancel_lock_fprint(&self) {
        if let Some(flag) = self.fp_cancel.borrow_mut().take() {
            flag.store(true, Ordering::Relaxed);
        }
    }

    pub fn refresh_avatar(&self) {
        let size = self.config.borrow().layout.avatar_size;
        self.avatar_container.set_size_request(size, size);
        while let Some(child) = self.avatar_container.first_child() {
            self.avatar_container.remove(&child);
        }
        self.avatar_container
            .append(&build_avatar_widget(&self.current_user(), size));
    }

    pub fn switch_to_fingerprint(self: &Rc<Self>) {
        if !self.fp_available.get() || self.fp_remaining.get() == 0 || self.auth_busy.get() {
            if !self.auth_busy.get() {
                self.switch_to_password(None);
            }
            return;
        }
        self.method.set(AuthMethod::Fingerprint);
        self.pw_entry.set_text("");
        self.auth_stack.set_visible_child_name("fingerprint");
        self.method_thumb.remove_css_class("pos-right");
        self.btn_fp.add_css_class("active");
        self.btn_pw.remove_css_class("active");
        self.set_fp_icon(false, FpIconTone::Blue);
        self.set_status("Touch the sensor", "scanning");

        match self.mode {
            AppMode::Greeter => {
                if let Some(ref client) = self.greetd {
                    client.start_fingerprint(&self.current_user());
                }
            }
            AppMode::Lock => self.start_lock_fprint(),
            AppMode::Preview => {}
        }
    }

    pub fn switch_to_password(self: &Rc<Self>, seed_char: Option<char>) {
        let was_pw = self.method.get() == AuthMethod::Password;
        self.method.set(AuthMethod::Password);
        self.auth_stack.set_visible_child_name("password");
        self.method_thumb.add_css_class("pos-right");
        self.btn_pw.add_css_class("active");
        self.btn_fp.remove_css_class("active");

        if !was_pw {
            self.attempt_gen.set(self.attempt_gen.get().wrapping_add(1));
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
        let Some(ref tx) = self.lock_tx else { return };
        let gen = self.attempt_gen.get().wrapping_add(1);
        self.attempt_gen.set(gen);
        let remaining = self.fp_remaining.get();
        let cancel = Arc::new(AtomicBool::new(false));
        *self.fp_cancel.borrow_mut() = Some(Arc::clone(&cancel));
        let (user, tx_c) = (self.current_user(), tx.clone());

        thread::spawn(move || {
            let (fp_tx, fp_rx) = mpsc::channel();
            let (u2, c2) = (user.clone(), Arc::clone(&cancel));
            let worker = thread::spawn(move || fprint::run_verify_loop(u2, remaining, c2, fp_tx));
            while let Ok(event) = fp_rx.recv() {
                if cancel.load(Ordering::Relaxed)
                    || tx_c.send(LockMsg::Fprint { gen, event }).is_err()
                {
                    break;
                }
            }
            let _ = worker.join();
        });
    }

    pub fn submit_password(self: &Rc<Self>) {
        if self.auth_busy.get() || self.unlocked.get() {
            return;
        }
        let pw = self.pw_entry.text().to_string();
        if pw.is_empty() {
            self.set_status("Password cannot be empty", "warn");
            return;
        }
        // Clear widget immediately so secret doesn't sit in GTK buffer during PAM verification.
        self.pw_entry.set_text("");
        self.auth_busy.set(true);
        self.pw_entry.set_sensitive(false);
        self.set_status("Verifying...", "scanning");

        match self.mode {
            AppMode::Greeter => {
                if let Some(ref client) = self.greetd {
                    client.submit_password(pw);
                }
            }
            AppMode::Lock => {
                let gen = self.attempt_gen.get().wrapping_add(1);
                self.attempt_gen.set(gen);
                let user = self.current_user();
                if let Some(ref tx) = self.lock_tx {
                    let tx_c = tx.clone();
                    thread::spawn(move || {
                        let msg = match pam::verify_password(&user, pw) {
                            Ok(()) => LockMsg::PamOk { gen },
                            Err(pam::PamAuthError::LockedOut(notice)) => LockMsg::PamErr {
                                gen,
                                message: notice,
                            },
                            Err(pam::PamAuthError::InvalidCredentials) => LockMsg::PamErr {
                                gen,
                                message: "Incorrect password".into(),
                            },
                            Err(pam::PamAuthError::Other(_)) => LockMsg::PamErr {
                                gen,
                                message: "Incorrect password".into(),
                            },
                        };
                        let _ = tx_c.send(msg);
                    });
                }
            }
            AppMode::Preview => {
                let ui = Rc::clone(self);
                glib::timeout_add_local_once(Duration::from_millis(320), move || {
                    ui.pw_entry.set_sensitive(true);
                    ui.auth_busy.set(false);
                    ui.set_status("Preview mode — password accepted", "success");
                });
            }
        }
    }

    pub fn trigger_unlock(&self) {
        if self.unlocked.replace(true) {
            return;
        }
        self.cancel_lock_fprint();
        if let Some(cb) = self.on_unlock.borrow().as_ref() {
            cb();
        }
    }
}

trait OptionReplaceExt<T> {
    fn replace_opt(&mut self, next: Option<T>) -> Option<T>;
}

impl<T> OptionReplaceExt<T> for Option<T> {
    fn replace_opt(&mut self, next: Option<T>) -> Option<T> {
        std::mem::replace(self, next)
    }
}
