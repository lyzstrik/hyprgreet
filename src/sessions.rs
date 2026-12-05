use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionEntry {
    pub id: String,
    pub name: String,
    pub exec: String,
    pub is_wayland: bool,
}

impl SessionEntry {
    pub fn raw_command_args(&self) -> Vec<String> {
        let tokens = shell_split(&self.exec);
        tokens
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
        let mut env = Vec::new();
        if self.is_wayland {
            env.push("XDG_SESSION_TYPE=wayland".to_string());
        } else {
            env.push("XDG_SESSION_TYPE=x11".to_string());
        }
        env
    }
}

pub fn discover_sessions() -> Vec<SessionEntry> {
    let mut sessions = Vec::new();
    scan_dir(Path::new("/usr/share/wayland-sessions"), true, &mut sessions);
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

    // Deduplicate by id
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
            id: "hyprland-uwsm.desktop".to_string(),
            name: "Hyprland (uwsm)".to_string(),
            exec: "uwsm start -- hyprland.desktop".to_string(),
            is_wayland: true,
        });
    }

    sessions
}

fn scan_dir(dir: &Path, is_wayland: bool, out: &mut Vec<SessionEntry>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
            continue;
        }
        if let Some(session) = parse_desktop(&path, is_wayland) {
            out.push(session);
        }
    }
}

fn parse_desktop(path: &Path, is_wayland: bool) -> Option<SessionEntry> {
    let content = fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    let mut name = None;
    let mut exec = None;
    let mut try_exec = None;
    let mut hidden = false;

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

    if hidden {
        return None;
    }
    if let Some(bin) = try_exec {
        if !binary_exists(&bin) {
            return None;
        }
    }

    let id = path.file_name()?.to_string_lossy().to_string();
    Some(SessionEntry {
        id,
        name: name?,
        exec: exec?,
        is_wayland,
    })
}

fn binary_exists(bin: &str) -> bool {
    let p = Path::new(bin);
    if p.is_absolute() {
        return p.is_file();
    }
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in path_var.split(':') {
            if Path::new(dir).join(bin).is_file() {
                return true;
            }
        }
    }
    false
}

pub fn load_last_session_id() -> Option<String> {
    fs::read_to_string("/var/cache/hyprgreet/last-session")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn save_last_session_id(id: &str) {
    let path = PathBuf::from("/var/cache/hyprgreet/last-session");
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
        let name = parts[0];
        let Ok(uid) = parts[2].parse::<u32>() else {
            continue;
        };
        let shell = parts[6];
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

pub fn current_username() -> String {
    std::env::var("USER")
        .ok()
        .filter(|u| !u.is_empty() && u != "greeter")
        .unwrap_or_else(|| "lyzi".to_string())
}

fn shell_split(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\\' if !in_single => {
                if let Some(next) = chars.next() {
                    cur.push(next);
                }
            }
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            c if c.is_whitespace() && !in_single && !in_double => {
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
