use std::ffi::CStr;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_DESKTOP_BYTES: u64 = 64 * 1024;
const LAST_SESSION_PATH: &str = "/var/lib/hyprgreet/last-session";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionEntry {
    pub id: String,
    pub name: String,
    pub exec: String,
    pub is_wayland: bool,
}

impl SessionEntry {
    pub fn raw_command_args(&self) -> Vec<String> {
        shell_split(&self.exec)
            .into_iter()
            .filter(|t| !matches!(t.as_str(), "%f" | "%F" | "%u" | "%U" | "%i" | "%c" | "%k"))
            .collect()
    }

    pub fn command_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        let wrapper = Path::new("/usr/lib/hyprgreet/session-wrapper");
        if wrapper.is_file() {
            args.push(wrapper.to_string_lossy().into_owned());
        }
        args.extend(self.raw_command_args());
        args
    }

    pub fn session_env(&self) -> Vec<String> {
        vec![if self.is_wayland {
            "XDG_SESSION_TYPE=wayland".into()
        } else {
            "XDG_SESSION_TYPE=x11".into()
        }]
    }
}

pub fn discover_sessions() -> Vec<SessionEntry> {
    let mut sessions = Vec::new();
    scan_dir(
        Path::new("/usr/share/wayland-sessions"),
        true,
        &mut sessions,
    );
    scan_dir(
        Path::new("/usr/local/share/wayland-sessions"),
        true,
        &mut sessions,
    );
    scan_dir(Path::new("/usr/share/xsessions"), false, &mut sessions);

    sessions.sort_by(|a, b| {
        let prio = |s: &SessionEntry| -> u8 {
            if s.id == "hyprland-uwsm.desktop" {
                0
            } else if s.name.to_lowercase().contains("hyprland") {
                1
            } else if s.is_wayland {
                2
            } else {
                3
            }
        };
        prio(a).cmp(&prio(b)).then_with(|| a.name.cmp(&b.name))
    });

    let mut seen = Vec::new();
    sessions.retain(|s| {
        if seen.contains(&s.id) {
            false
        } else {
            seen.push(s.id.clone());
            true
        }
    });

    if sessions.is_empty() {
        sessions.push(SessionEntry {
            id: "hyprland-uwsm.desktop".into(),
            name: "Hyprland (uwsm)".into(),
            exec: "uwsm start -- hyprland.desktop".into(),
            is_wayland: true,
        });
    }
    sessions
}

pub fn load_last_session_id() -> Option<String> {
    read_regular_capped(Path::new(LAST_SESSION_PATH), 256)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn save_last_session_id(id: &str) {
    let path = PathBuf::from(LAST_SESSION_PATH);
    if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return;
    }
    let _ = fs::write(path, format!("{id}\n"));
}

pub fn discover_users() -> Vec<String> {
    let Ok(content) = fs::read_to_string("/etc/passwd") else {
        return vec![current_username()];
    };
    let mut users = Vec::new();
    for line in content.lines() {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() < 7 {
            continue;
        }
        let Ok(uid) = parts[2].parse::<u32>() else {
            continue;
        };
        let (name, shell) = (parts[0], parts[6]);
        if (1000..60000).contains(&uid)
            && !shell.ends_with("nologin")
            && !shell.ends_with("false")
            && name != "greeter"
        {
            users.push(name.to_string());
        }
    }
    if users.is_empty() {
        users.push(current_username());
    }
    users
}

/// Resolves the authenticated session username from the process real UID (`getuid`/`getpwuid_r`),
/// never trusting spoofable environment variables like `$USER`.
pub fn current_username() -> String {
    if let Some(name) = username_from_uid() {
        if !name.is_empty() && name != "greeter" {
            return name;
        }
    }
    std::env::var("USER")
        .ok()
        .filter(|u| !u.is_empty() && u != "greeter")
        .unwrap_or_else(|| "user".into())
}

fn username_from_uid() -> Option<String> {
    // SAFETY: `getuid()` is always safe; `getpwuid_r` writes into our stack-allocated
    // `passwd` struct and `buf` without mutating global static state.
    unsafe {
        let uid = libc::getuid();
        let mut pwd: libc::passwd = std::mem::zeroed();
        let mut buf = [0u8; 4096];
        let mut result: *mut libc::passwd = std::ptr::null_mut();
        let rc = libc::getpwuid_r(
            uid,
            &mut pwd,
            buf.as_mut_ptr() as *mut libc::c_char,
            buf.len(),
            &mut result,
        );
        if rc == 0 && !result.is_null() && !pwd.pw_name.is_null() {
            return Some(CStr::from_ptr(pwd.pw_name).to_string_lossy().into_owned());
        }
    }
    None
}

fn scan_dir(dir: &Path, is_wayland: bool, out: &mut Vec<SessionEntry>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("desktop") {
            if let Some(s) = parse_desktop(&path, is_wayland) {
                out.push(s);
            }
        }
    }
}

fn parse_desktop(path: &Path, is_wayland: bool) -> Option<SessionEntry> {
    let content = read_regular_capped(path, MAX_DESKTOP_BYTES)?;
    let (mut in_entry, mut hidden) = (false, false);
    let (mut name, mut exec, mut try_exec) = (None, None, None);

    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "Name" if name.is_none() => name = Some(v.trim().to_string()),
            "Exec" => exec = Some(v.trim().to_string()),
            "TryExec" => try_exec = Some(v.trim().to_string()),
            "Hidden" | "NoDisplay" if v.trim().eq_ignore_ascii_case("true") => hidden = true,
            _ => {}
        }
    }

    if hidden || try_exec.as_deref().is_some_and(|b| !binary_exists(b)) {
        return None;
    }
    Some(SessionEntry {
        id: path.file_name()?.to_string_lossy().into_owned(),
        name: name?,
        exec: exec?,
        is_wayland,
    })
}

fn read_regular_capped(path: &Path, max_bytes: u64) -> Option<String> {
    let file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.file_type().is_file() || meta.len() > max_bytes {
        return None;
    }
    let mut s = String::new();
    file.take(max_bytes).read_to_string(&mut s).ok()?;
    Some(s)
}

fn binary_exists(bin: &str) -> bool {
    let p = Path::new(bin);
    if p.is_absolute() {
        return p.is_file();
    }
    std::env::var("PATH")
        .ok()
        .is_some_and(|pv| pv.split(':').any(|d| Path::new(d).join(bin).is_file()))
}

fn shell_split(input: &str) -> Vec<String> {
    let (mut out, mut cur) = (Vec::new(), String::new());
    let (mut single, mut double) = (false, false);
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\\' if !single => {
                if let Some(n) = chars.next() {
                    cur.push(n);
                }
            }
            '\'' if !double => single = !single,
            '"' if !single => double = !double,
            c if c.is_whitespace() && !single && !double => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_exec_args() {
        let s = SessionEntry {
            id: "hyprland-uwsm.desktop".into(),
            name: "Hyprland (uwsm-managed)".into(),
            exec: "uwsm start -- hyprland.desktop %u".into(),
            is_wayland: true,
        };
        assert_eq!(
            s.raw_command_args(),
            vec!["uwsm", "start", "--", "hyprland.desktop"]
        );
    }
}
