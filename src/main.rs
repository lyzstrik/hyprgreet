mod fprint;
mod greetd;
mod keyboard;
mod pam;
mod session_lock;
mod sessions;
mod theme;
mod ui;

use gtk4::gio::ApplicationFlags;
use gtk4::prelude::*;
use std::process::ExitCode;

use session_lock::SessionLock;
use ui::{build_app_ui, AppMode};

fn parse_mode() -> Result<AppMode, ExitCode> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("--greeter") => Ok(AppMode::Greeter),
        Some("--lock") => Ok(AppMode::Lock),
        Some("--preview") => Ok(AppMode::Preview),
        Some("-h") | Some("--help") => {
            println!(
                "hyprgreet — unified GTK4 Wayland greeter & lockscreen\n\n\
                 USAGE:\n  hyprgreet --greeter    Run as a greetd Wayland greeter\n  \
                 hyprgreet --lock       Lock active Wayland session (ext-session-lock-v1)\n  \
                 hyprgreet --preview    Open non-locking UI preview window"
            );
            Err(ExitCode::SUCCESS)
        }
        Some(other) => {
            eprintln!("hyprgreet: unknown option '{other}' (try --help)");
            Err(ExitCode::FAILURE)
        }
        None => {
            if std::env::var_os("GREETD_SOCK").is_some() {
                Ok(AppMode::Greeter)
            } else {
                Ok(AppMode::Lock)
            }
        }
    }
}

fn main() -> ExitCode {
    // Enable system locale for strftime date formatting
    unsafe {
        let empty = std::ffi::CString::new("").unwrap();
        libc::setlocale(libc::LC_TIME, empty.as_ptr());
    }

    let mode = match parse_mode() {
        Ok(m) => m,
        Err(code) => return code,
    };

    let app_id = match mode {
        AppMode::Greeter => "dev.lyzstrik.hyprgreet.greeter",
        AppMode::Lock => "dev.lyzstrik.hyprgreet.lock",
        AppMode::Preview => "dev.lyzstrik.hyprgreet.preview",
    };

    let app = gtk4::Application::builder()
        .application_id(app_id)
        .flags(ApplicationFlags::NON_UNIQUE)
        .build();

    app.connect_activate(move |app| {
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
        build_app_ui(app, mode, lock_opt);
    });

    let code = app.run_with_args::<&str>(&[]);
    greetd::clear_password_only_flag();
    if code == gtk4::glib::ExitCode::SUCCESS {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
