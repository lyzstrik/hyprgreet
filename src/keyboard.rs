use serde::Deserialize;
use std::fs;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyboardLayout {
    pub index: usize,
    pub code: String,
    pub short_label: String,
    pub full_label: String,
}

#[derive(Debug, Deserialize)]
struct HyprDevices {
    #[serde(default)]
    keyboards: Vec<HyprKeyboard>,
}

#[derive(Debug, Deserialize)]
struct HyprKeyboard {
    #[serde(default)]
    main: bool,
    #[serde(default)]
    layout: String,
    #[serde(default)]
    active_layout_index: usize,
}

pub fn discover_layouts() -> (Vec<KeyboardLayout>, usize) {
    if let Some((codes, active)) = query_hyprland_layouts() {
        let layouts = build_layouts(&codes);
        if !layouts.is_empty() {
            let idx = active.min(layouts.len() - 1);
            return (layouts, idx);
        }
    }

    if let Ok(env_layout) = std::env::var("XKB_DEFAULT_LAYOUT") {
        let codes = parse_layout_csv(&env_layout);
        if !codes.is_empty() {
            return (build_layouts(&codes), 0);
        }
    }

    if let Ok(cached) = fs::read_to_string("/var/cache/hyprgreet/kb-layouts") {
        let codes = parse_layout_csv(&cached);
        if !codes.is_empty() {
            return (build_layouts(&codes), 0);
        }
    }

    if let Ok(vconsole) = fs::read_to_string("/etc/vconsole.conf") {
        for line in vconsole.lines() {
            if let Some(val) = line.trim().strip_prefix("KEYMAP=") {
                let code = val.trim().trim_matches('"').split('-').next().unwrap_or("");
                let codes = parse_layout_csv(code);
                if !codes.is_empty() {
                    return (build_layouts(&codes), 0);
                }
            }
        }
    }

    (build_layouts(&["us".to_string()]), 0)
}

pub fn current_active_index() -> Option<usize> {
    query_hyprland_layouts().map(|(_, active)| active)
}

pub fn switch_layout(index: usize) {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return;
    }
    let _ = Command::new("hyprctl")
        .args(["switchxkblayout", "all", &index.to_string()])
        .output();
}

fn query_hyprland_layouts() -> Option<(Vec<String>, usize)> {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return None;
    }
    let out = Command::new("hyprctl").args(["devices", "-j"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let parsed: HyprDevices = serde_json::from_slice(&out.stdout).ok()?;
    let kb = parsed
        .keyboards
        .iter()
        .find(|k| k.main && !k.layout.trim().is_empty())
        .or_else(|| parsed.keyboards.iter().find(|k| !k.layout.trim().is_empty()))?;
    let codes = parse_layout_csv(&kb.layout);
    if codes.is_empty() {
        None
    } else {
        Some((codes, kb.active_layout_index))
    }
}

fn parse_layout_csv(raw: &str) -> Vec<String> {
    raw.trim()
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

fn build_layouts(codes: &[String]) -> Vec<KeyboardLayout> {
    codes
        .iter()
        .enumerate()
        .map(|(index, code)| {
            let (short_label, full_label) = friendly_names(code);
            KeyboardLayout {
                index,
                code: code.clone(),
                short_label,
                full_label,
            }
        })
        .collect()
}

fn friendly_names(code: &str) -> (String, String) {
    match code {
        "us" => ("QWERTY".into(), "QWERTY (US)".into()),
        "fr" => ("AZERTY".into(), "AZERTY (FR)".into()),
        "be" => ("AZERTY".into(), "AZERTY (BE)".into()),
        "gb" | "uk" => ("QWERTY".into(), "QWERTY (UK)".into()),
        "de" => ("QWERTZ".into(), "QWERTZ (DE)".into()),
        "ch" => ("QWERTZ".into(), "QWERTZ (CH)".into()),
        "es" => ("QWERTY".into(), "QWERTY (ES)".into()),
        "it" => ("QWERTY".into(), "QWERTY (IT)".into()),
        "pt" => ("QWERTY".into(), "QWERTY (PT)".into()),
        "ca" => ("QWERTY".into(), "QWERTY (CA)".into()),
        other => {
            let up = other.to_uppercase();
            (up.clone(), up)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_us_and_fr_layouts() {
        let codes = parse_layout_csv("us,fr");
        let layouts = build_layouts(&codes);
        assert_eq!(layouts.len(), 2);
        assert_eq!(layouts[0].short_label, "QWERTY");
        assert_eq!(layouts[0].full_label, "QWERTY (US)");
        assert_eq!(layouts[1].short_label, "AZERTY");
        assert_eq!(layouts[1].full_label, "AZERTY (FR)");
    }
}
