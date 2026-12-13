mod auth;
mod cli;
mod config;
mod doctor;
mod platform;
mod security;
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

#[derive(Debug, Clone, PartialEq, Eq)]
enum RunKind {
    Ui(AppMode),
    Splash { demo: bool },
    Doctor,
    CliInit(Vec<String>),
    CliTheme(Vec<String>),
}

fn parse_mode() -> Result<RunKind, ExitCode> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("--greeter") => Ok(RunKind::Ui(AppMode::Greeter)),
        Some("--lock") => Ok(RunKind::Ui(AppMode::Lock)),
        Some("--preview") => Ok(RunKind::Ui(AppMode::Preview)),
        Some("--splash") => Ok(RunKind::Splash { demo: false }),
        Some("--splash-preview") => Ok(RunKind::Splash { demo: true }),
        Some("doctor" | "check") => Ok(RunKind::Doctor),
        Some("init") => Ok(RunKind::CliInit(args[1..].to_vec())),
        Some("theme") => Ok(RunKind::CliTheme(args[1..].to_vec())),
        Some("-V") | Some("--version") => {
            println!("hyprgreet {}", env!("CARGO_PKG_VERSION"));
            Err(ExitCode::SUCCESS)
        }
        Some("-h") | Some("--help") => {
            println!(
                "hyprgreet {} — unified GTK4 Wayland greeter & lockscreen\n\n\
                 USAGE:\n  \
                 hyprgreet --greeter            Run as a greetd Wayland greeter\n  \
                 hyprgreet --lock               Lock active Wayland session (ext-session-lock-v1)\n  \
                 hyprgreet --splash             Post-login welcome overlay until desktop is ready\n  \
                 hyprgreet --splash-preview     Preview the post-login welcome transition\n  \
                 hyprgreet --preview            Open non-locking UI preview with live hot-reload\n\n\
                 COMMANDS:\n  \
                 hyprgreet doctor               Check configuration and services (alias: check)\n  \
                 hyprgreet init [--force]       Create starter ~/.config/hyprgreet/config.toml\n  \
                 hyprgreet theme list           List installed themes\n  \
                 hyprgreet theme set <name>     Switch active theme in config.toml\n  \
                 hyprgreet theme new <name>     Scaffold a new custom theme in ~/.config/hyprgreet/themes/\n\n\
                 OPTIONS:\n  \
                 -h, --help                     Show this help\n  \
                 -V, --version                  Print version\n\n\
                 CONFIG & THEMING:\n  \
                 Edit ~/.config/hyprgreet/config.toml or set HYPRGREET_THEME=<name>",
                env!("CARGO_PKG_VERSION")
            );
            Err(ExitCode::SUCCESS)
        }
        Some(other) => {
            eprintln!("hyprgreet: unknown option or command '{other}' (try --help)");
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

    match kind {
        RunKind::CliInit(args) => return cli::run_init(&args),
        RunKind::CliTheme(args) => return cli::run_theme(&args),
        RunKind::Doctor => return doctor::run(),
        RunKind::Ui(mode) => {
            security::harden_process();
            if mode == AppMode::Greeter {
                security::apply_greeter_landlock();
            }
        }
        RunKind::Splash { .. } => {}
    }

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
        RunKind::Doctor | RunKind::CliInit(_) | RunKind::CliTheme(_) => unreachable!(),
    };

    let app = gtk4::Application::builder()
        .application_id(app_id)
        .flags(ApplicationFlags::NON_UNIQUE)
        .build();

    let lock_authenticated = Rc::new(Cell::new(false));
    let auth_for_cb = Rc::clone(&lock_authenticated);

    let kind_for_cb = kind.clone();
    app.connect_activate(move |app| match &kind_for_cb {
        RunKind::Splash { demo } => splash::build_splash_ui(app, *demo),
        RunKind::Ui(mode) => {
            let mode = *mode;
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
        RunKind::Doctor | RunKind::CliInit(_) | RunKind::CliTheme(_) => unreachable!(),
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
