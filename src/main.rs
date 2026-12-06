mod auth;
mod platform;
mod splash;
mod theme;
mod ui;

use gtk4::gio::ApplicationFlags;
use gtk4::prelude::*;
use std::cell::Cell;
use std::process::ExitCode;
use std::rc::Rc;

use platform::session_lock::{InstanceLock, InstanceLockStatus, SessionLock};
use ui::build_app_ui;
use ui::state::AppMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunKind {
    Ui(AppMode),
    Splash { demo: bool },
}

fn parse_mode() -> Result<RunKind, ExitCode> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("--greeter") => Ok(RunKind::Ui(AppMode::Greeter)),
        Some("--lock") => Ok(RunKind::Ui(AppMode::Lock)),
        Some("--preview") => Ok(RunKind::Ui(AppMode::Preview)),
        Some("--splash") => Ok(RunKind::Splash { demo: false }),
        Some("--splash-preview") => Ok(RunKind::Splash { demo: true }),
        Some("-h") | Some("--help") => {
            println!(
                "hyprgreet — unified GTK4 Wayland greeter & lockscreen\n\n\
                 USAGE:\n  hyprgreet --greeter         Run as a greetd Wayland greeter\n  \
                 hyprgreet --lock            Lock active Wayland session (ext-session-lock-v1)\n  \
                 hyprgreet --splash          Post-login welcome overlay until desktop is ready\n  \
                 hyprgreet --splash-preview  Preview the post-login welcome transition\n  \
                 hyprgreet --preview         Open non-locking UI preview window\n\n\
                 THEMING:\n  Place style.css, theme.toml, and icons/*.svg in ~/.config/hyprgreet/\n  \
                 or set HYPRGREET_THEME=<name> for ~/.config/hyprgreet/themes/<name>/"
            );
            Err(ExitCode::SUCCESS)
        }
        Some(other) => {
            eprintln!("hyprgreet: unknown option '{other}' (try --help)");
            Err(ExitCode::FAILURE)
        }
        None => {
            if std::env::var_os("GREETD_SOCK").is_some() {
                Ok(RunKind::Ui(AppMode::Greeter))
            } else {
                Ok(RunKind::Ui(AppMode::Lock))
            }
        }
    }
}

fn main() -> ExitCode {
    let kind = match parse_mode() {
        Ok(k) => k,
        Err(code) => return code,
    };

    // Keep an advisory flock for the full lifetime of `--lock` so `hypridle` + keybinds never race.
    let _instance_lock = if kind == RunKind::Ui(AppMode::Lock) {
        match InstanceLock::try_acquire() {
            InstanceLockStatus::Acquired(guard) => Some(guard),
            InstanceLockStatus::AlreadyRunning => return ExitCode::SUCCESS,
        }
    } else {
        None
    };

    let app_id = match kind {
        RunKind::Ui(AppMode::Greeter) => "dev.lyzstrik.hyprgreet.greeter",
        RunKind::Ui(AppMode::Lock) => "dev.lyzstrik.hyprgreet.lock",
        RunKind::Ui(AppMode::Preview) => "dev.lyzstrik.hyprgreet.preview",
        RunKind::Splash { .. } => "dev.lyzstrik.hyprgreet.splash",
    };

    let app = gtk4::Application::builder()
        .application_id(app_id)
        .flags(ApplicationFlags::NON_UNIQUE)
        .build();

    let lock_authenticated = Rc::new(Cell::new(false));
    let auth_for_cb = Rc::clone(&lock_authenticated);

    app.connect_activate(move |app| match kind {
        RunKind::Splash { demo } => splash::build_splash_ui(app, demo),
        RunKind::Ui(mode) => {
            let lock_opt = if mode == AppMode::Lock {
                if !SessionLock::is_supported() {
                    eprintln!("hyprgreet: compositor does not support ext-session-lock-v1");
                    app.quit();
                    return;
                }
                Some(SessionLock::new())
            } else {
                None
            };
            build_app_ui(app, mode, lock_opt, Rc::clone(&auth_for_cb));
        }
    });

    let code = app.run_with_args::<&str>(&[]);
    if kind == RunKind::Ui(AppMode::Greeter) {
        auth::greetd::clear_password_only_flag();
    }
    if kind == RunKind::Ui(AppMode::Lock) && !lock_authenticated.get() {
        return ExitCode::FAILURE;
    }
    if code == gtk4::glib::ExitCode::SUCCESS {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
