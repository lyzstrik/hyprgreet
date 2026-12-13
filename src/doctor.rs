use crate::{config, theme};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Status {
    Pass,
    Warn,
    Fail,
}
use Status::*;

fn greetd_permissions(uid: u32, mode: u32) -> Status {
    if uid == 0 && mode & 0o002 == 0 {
        Pass
    } else {
        Fail
    }
}

fn cache_status(path: &Path) -> (Status, String) {
    match fs::symlink_metadata(path) {
        Ok(m) if !m.is_dir() => (Fail, "expected a directory, no symlinks".into()),
        Ok(m) => {
            let mode = m.mode() & 0o7777;
            let status = if mode & 0o022 != 0 {
                Fail
            } else if mode & 0o755 != 0o755 {
                Warn
            } else {
                Pass
            };
            (status, format!("{mode:04o} (recommended 0755)"))
        }
        Err(e) => (Warn, e.to_string()),
    }
}

fn reader_count() -> zbus::Result<usize> {
    let bus = zbus::blocking::connection::Builder::system()?
        .method_timeout(Duration::from_secs(3))
        .build()?;
    let reply = bus.call_method(
        Some("net.reactivated.Fprint"),
        "/net/reactivated/Fprint/Manager",
        Some("net.reactivated.Fprint.Manager"),
        "GetDevices",
        &(),
    )?;
    let devices: Vec<zbus::zvariant::OwnedObjectPath> = reply.body().deserialize()?;
    Ok(devices.len())
}

pub fn run() -> ExitCode {
    let mut failed = false;
    let mut report = |status: Status, label: &str, detail: &str| {
        failed |= status == Fail;
        let tag = match status {
            Pass => "PASS",
            Warn => "WARN",
            Fail => "FAIL",
        };
        println!("{tag}  {label:<28}  {detail}");
    };

    let mut found = false;
    for path in config::config_search_paths(false) {
        if path.exists() {
            found = true;
            let readable = path.is_file()
                && fs::metadata(&path).is_ok_and(|m| m.len() <= 128 * 1024)
                && fs::read_to_string(&path).is_ok();
            report(
                if readable { Pass } else { Fail },
                "config.toml",
                &path.display().to_string(),
            );
        }
    }
    if !found {
        report(Warn, "config.toml", "using defaults");
    }
    let name = crate::cli::active_theme();
    match theme::find_theme_dir(&name) {
        Some(dir) => report(Pass, "Theme", &dir.display().to_string()),
        None => report(Fail, "Theme", &format!("{name} not found")),
    }

    for path in ["/etc/pam.d/hyprgreet-lock", "/etc/pam.d/greetd"] {
        if Path::new(path).is_file() {
            report(Pass, path, "present");
        } else {
            report(Fail, path, "missing");
        }
    }
    let greetd = "/etc/greetd/config.toml";
    match fs::metadata(greetd) {
        Ok(m) if m.is_file() => report(
            greetd_permissions(m.uid(), m.mode()),
            greetd,
            &format!(
                "uid {} mode {:04o} (requires root, no world writes)",
                m.uid(),
                m.mode() & 0o7777
            ),
        ),
        Ok(_) => report(Fail, greetd, "expected regular file"),
        Err(e) => report(Fail, greetd, &e.to_string()),
    }
    let cache = "/var/cache/hyprgreet";
    let (status, detail) = cache_status(Path::new(cache));
    report(status, cache, &detail);

    match reader_count() {
        Ok(0) => report(Warn, "fprintd", "no fingerprint reader"),
        Ok(n) => report(Pass, "fprintd", &format!("{n} reader(s)")),
        Err(e) => report(Warn, "fprintd", &e.to_string()),
    }
    match theme::user_config_dir()
        .and_then(|dir| dir.parent().map(|p| p.join("hypr/hypridle.conf")))
    {
        Some(path) => report(
            if path.is_file() { Pass } else { Warn },
            "hypridle",
            &path.display().to_string(),
        ),
        None => report(Warn, "hypridle", "cannot locate config directory"),
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn greetd_requires_root_and_no_world_writes() {
        assert_eq!(greetd_permissions(0, 0o644), Pass);
        assert_eq!(greetd_permissions(1000, 0o644), Fail);
        assert_eq!(greetd_permissions(0, 0o666), Fail);
    }

    #[test]
    fn cache_rejects_directory_symlinks() {
        assert_eq!(cache_status(Path::new("/proc/self")).0, Fail);
    }
}
