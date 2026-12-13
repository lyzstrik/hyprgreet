use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::theme::{is_safe_theme_name, user_config_dir};

const MAX_CONFIG_FILE_BYTES: u64 = 128 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutPosition {
    Center,
    Left,
    Right,
}

impl LayoutPosition {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "center" => Some(Self::Center),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClockConfig {
    pub enabled: bool,
    pub format: String,
    pub date_format: String,
}

impl Default for ClockConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            format: "%H:%M".into(),
            date_format: "%A, %d %B".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LayoutConfig {
    pub position: LayoutPosition,
    pub avatar_size: i32,
    pub show_avatar: bool,
    pub show_power: bool,
    pub show_keyboard: bool,
    pub show_session: bool,
    pub show_battery: bool,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            position: LayoutPosition::Center,
            avatar_size: 112,
            show_avatar: true,
            show_power: true,
            show_keyboard: true,
            show_session: true,
            show_battery: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundConfig {
    pub path: Option<PathBuf>,
    pub blur_sigma: u32,
    pub dim_opacity: Option<f64>,
}

impl Default for BackgroundConfig {
    fn default() -> Self {
        Self {
            path: None,
            blur_sigma: 7,
            dim_opacity: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AuthConfig {
    pub fingerprint_first: bool,
    pub max_fp_tries: u8,
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            fingerprint_first: true,
            max_fp_tries: 3,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SplashConfig {
    /// Layer-shell namespaces the splash waits for before fading out.
    #[allow(dead_code)] // consumed by the splash readiness wait in src/splash.rs
    pub ready_layers: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    pub theme: Option<String>,
    pub clock: ClockConfig,
    pub layout: LayoutConfig,
    pub background: BackgroundConfig,
    pub auth: AuthConfig,
    pub splash: SplashConfig,
}

impl Config {
    /// Loads `config.toml` layered from system -> user (or synced cache in restricted greeter mode).
    pub fn load_for_mode(restricted: bool) -> Self {
        let mut cfg = Self::default();
        for path in config_search_paths(restricted) {
            if let Some(content) = read_regular_capped(&path, MAX_CONFIG_FILE_BYTES) {
                cfg.apply_toml(&content, restricted);
            }
        }
        cfg
    }

    pub fn load() -> Self {
        Self::load_for_mode(false)
    }

    /// Returns the effective theme name: `HYPRGREET_THEME` env var overrides `config.toml`.
    pub fn effective_theme(&self) -> Option<String> {
        if let Ok(env_val) = std::env::var("HYPRGREET_THEME") {
            let trimmed = env_val.trim();
            if is_safe_theme_name(trimmed) {
                return Some(trimmed.to_string());
            }
        }
        self.theme.clone().filter(|t| is_safe_theme_name(t))
    }

    pub fn apply_toml(&mut self, content: &str, restricted: bool) {
        let mut section = String::new();
        for raw in content.lines() {
            let line = strip_toml_comment(raw).trim().to_string();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim().to_string();
                continue;
            }
            let Some((raw_k, raw_v)) = line.split_once('=') else {
                continue;
            };
            let key = raw_k.trim();
            let val = raw_v.trim();
            if val.is_empty() {
                continue;
            }

            match (section.as_str(), key) {
                ("", "theme") => {
                    let s = parse_toml_string(val);
                    if is_safe_theme_name(&s) {
                        self.theme = Some(s);
                    }
                }
                ("clock", "enabled") => {
                    if let Some(b) = parse_bool(val) {
                        self.clock.enabled = b;
                    }
                }
                ("clock", "format") => {
                    let s = parse_toml_string(val);
                    if !s.is_empty() && s.len() <= 64 {
                        self.clock.format = s;
                    }
                }
                ("clock", "date_format") => {
                    let s = parse_toml_string(val);
                    if !s.is_empty() && s.len() <= 64 {
                        self.clock.date_format = s;
                    }
                }
                ("layout", "position") => {
                    if let Some(pos) = LayoutPosition::from_str(&parse_toml_string(val)) {
                        self.layout.position = pos;
                    }
                }
                ("layout", "avatar_size") => {
                    if let Ok(n) = val.parse::<i32>() {
                        self.layout.avatar_size = n.clamp(48, 220);
                    }
                }
                ("layout", "show_avatar") => {
                    if let Some(b) = parse_bool(val) {
                        self.layout.show_avatar = b;
                    }
                }
                ("layout", "show_power") => {
                    if let Some(b) = parse_bool(val) {
                        self.layout.show_power = b;
                    }
                }
                ("layout", "show_keyboard") => {
                    if let Some(b) = parse_bool(val) {
                        self.layout.show_keyboard = b;
                    }
                }
                ("layout", "show_session") => {
                    if let Some(b) = parse_bool(val) {
                        self.layout.show_session = b;
                    }
                }
                ("layout", "show_battery") => {
                    if let Some(b) = parse_bool(val) {
                        self.layout.show_battery = b;
                    }
                }
                ("splash", "ready_layers") => {
                    if let Some(layers) = parse_toml_string_array(val) {
                        self.splash.ready_layers = layers
                            .into_iter()
                            .filter(|l| !l.is_empty() && l.len() <= 64)
                            .take(16)
                            .collect();
                    }
                }
                ("background", "path") => {
                    let s = parse_toml_string(val);
                    if s.is_empty() {
                        self.background.path = None;
                    } else if !restricted {
                        self.background.path = Some(expand_tilde(&s));
                    }
                }
                ("background", "blur_sigma") => {
                    if let Ok(n) = val.parse::<u32>() {
                        self.background.blur_sigma = n.min(64);
                    }
                }
                ("background", "dim_opacity") => {
                    if let Ok(f) = val.parse::<f64>() {
                        if f.is_finite() {
                            self.background.dim_opacity = Some(f.clamp(0.0, 1.0));
                        }
                    }
                }
                ("auth", "fingerprint_first") => {
                    if let Some(b) = parse_bool(val) {
                        self.auth.fingerprint_first = b;
                    }
                }
                ("auth", "max_fp_tries") => {
                    if let Ok(n) = val.parse::<u8>() {
                        self.auth.max_fp_tries = n.clamp(1, 10);
                    }
                }
                _ => {}
            }
        }
    }
}

pub fn config_search_paths(restricted: bool) -> Vec<PathBuf> {
    let mut paths = vec![PathBuf::from("/etc/hyprgreet/config.toml")];
    if restricted {
        paths.push(PathBuf::from("/var/cache/hyprgreet/config.toml"));
    } else if let Some(cfg_dir) = user_config_dir() {
        paths.push(cfg_dir.join("config.toml"));
    }
    paths
}

pub fn user_config_file() -> Option<PathBuf> {
    user_config_dir().map(|d| d.join("config.toml"))
}

pub fn default_config_template(theme: &str) -> String {
    format!(
        r#"# hyprgreet configuration — edit freely without touching CSS or recompiling.
# Live reload is active automatically in `hyprgreet --preview`.
# Run `hyprgreet-sync` after changing background/theme to update the greetd login screen.

theme = "{theme}"

[clock]
enabled = true
format = "%H:%M"
date_format = "%A, %d %B"

[layout]
position = "center" # center | left | right
avatar_size = 112
show_avatar = true
show_power = true
show_keyboard = true
show_session = true
show_battery = true # laptops only; hidden automatically without a battery

[background]
path = ""           # optional explicit wallpaper path (otherwise auto-detected)
blur_sigma = 7      # blur radius used by hyprgreet-sync (0 = sharp)
dim_opacity = 0.72  # 0.0 (bright) .. 1.0 (solid theme bg)

[auth]
fingerprint_first = true
max_fp_tries = 3

[splash]
ready_layers = []   # e.g. ["waybar", "hyprpaper"]: layer namespaces to wait for
"#
    )
}

/// Updates or inserts `theme = "<name>"` at the top level of a `config.toml` string
/// while preserving all user comments and other sections verbatim.
pub fn upsert_theme_in_toml(existing: &str, theme_name: &str) -> String {
    let mut out = Vec::new();
    let mut in_root = true;
    let mut replaced = false;

    for line in existing.lines() {
        let stripped = strip_toml_comment(line).trim().to_string();
        if stripped.starts_with('[') && stripped.ends_with(']') {
            if in_root && !replaced {
                out.push(format!("theme = \"{theme_name}\""));
                out.push(String::new());
                replaced = true;
            }
            in_root = false;
            out.push(line.to_string());
            continue;
        }
        if in_root {
            if let Some((k, _)) = stripped.split_once('=') {
                if k.trim() == "theme" && !replaced {
                    out.push(format!("theme = \"{theme_name}\""));
                    replaced = true;
                    continue;
                }
            }
        }
        out.push(line.to_string());
    }

    if !replaced {
        if !out.is_empty() && !out.last().is_some_and(|l| l.is_empty()) {
            out.push(String::new());
        }
        out.push(format!("theme = \"{theme_name}\""));
    }

    let mut joined = out.join("\n");
    if !joined.ends_with('\n') {
        joined.push('\n');
    }
    joined
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => escaped = true,
            '"' if !in_single => in_double = !in_double,
            '\'' if !in_double => in_single = !in_single,
            '#' if !in_single && !in_double => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn parse_toml_string(val: &str) -> String {
    let v = val.trim();
    if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
        v[1..v.len() - 1]
            .replace("\\\"", "\"")
            .replace("\\\\", "\\")
    } else if v.len() >= 2 && v.starts_with('\'') && v.ends_with('\'') {
        v[1..v.len() - 1].to_string()
    } else {
        v.to_string()
    }
}

/// Parses a single-line TOML array of strings: `["a", 'b',]`. Returns `None` if malformed.
// shortcut: no multi-line arrays or escape sequences, upgrade if layer names ever need them.
fn parse_toml_string_array(val: &str) -> Option<Vec<String>> {
    let mut rest = val
        .trim()
        .strip_prefix('[')?
        .strip_suffix(']')?
        .trim_start();
    let mut out = Vec::new();
    while let Some(quote) = rest.chars().next() {
        if quote != '"' && quote != '\'' {
            return None;
        }
        let end = rest[1..].find(quote)? + 1;
        out.push(rest[1..end].to_string());
        rest = rest[end + 1..].trim_start();
        if let Some(after_comma) = rest.strip_prefix(',') {
            rest = after_comma.trim_start();
        } else if !rest.is_empty() {
            return None;
        }
    }
    Some(out)
}

fn parse_bool(val: &str) -> Option<bool> {
    match val.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn expand_tilde(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            if !home.is_empty() {
                return PathBuf::from(home).join(rest);
            }
        }
    }
    PathBuf::from(path)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_config_with_comments_and_clamps_bounds() {
        let raw = r##"
theme = "tokyo-night" # inline comment

[clock]
enabled = false
format = "%I:%M %p"
date_format = "%a %d %b"

[layout]
position = "left" # center | left | right
avatar_size = 999
show_avatar = false
show_power = false
show_keyboard = true
show_session = false
show_battery = false

[background]
path = "/usr/share/backgrounds/wall.png"
blur_sigma = 12
dim_opacity = 0.45

[auth]
fingerprint_first = false
max_fp_tries = 5

[splash]
ready_layers = ["waybar", 'hyprpaper', ] # trailing comma ok
"##;
        let mut cfg = Config::default();
        cfg.apply_toml(raw, false);

        assert_eq!(cfg.theme.as_deref(), Some("tokyo-night"));
        assert!(!cfg.clock.enabled);
        assert_eq!(cfg.clock.format, "%I:%M %p");
        assert_eq!(cfg.clock.date_format, "%a %d %b");
        assert_eq!(cfg.layout.position, LayoutPosition::Left);
        assert_eq!(cfg.layout.avatar_size, 220);
        assert!(!cfg.layout.show_avatar);
        assert!(!cfg.layout.show_power);
        assert!(cfg.layout.show_keyboard);
        assert!(!cfg.layout.show_session);
        assert_eq!(
            cfg.background.path,
            Some(PathBuf::from("/usr/share/backgrounds/wall.png"))
        );
        assert_eq!(cfg.background.blur_sigma, 12);
        assert_eq!(cfg.background.dim_opacity, Some(0.45));
        assert!(!cfg.auth.fingerprint_first);
        assert_eq!(cfg.auth.max_fp_tries, 5);
        assert!(!cfg.layout.show_battery);
        assert_eq!(cfg.splash.ready_layers, vec!["waybar", "hyprpaper"]);
    }

    #[test]
    fn new_fields_default_and_template_round_trip() {
        let cfg = Config::default();
        assert!(cfg.layout.show_battery);
        assert!(cfg.splash.ready_layers.is_empty());

        let mut parsed = Config::default();
        parsed.apply_toml(&default_config_template("nord"), false);
        assert!(parsed.layout.show_battery);
        assert!(parsed.splash.ready_layers.is_empty());
    }

    #[test]
    fn parses_toml_string_arrays() {
        assert_eq!(parse_toml_string_array("[]"), Some(vec![]));
        assert_eq!(
            parse_toml_string_array(r#"[ "a,b" , 'c' ]"#),
            Some(vec!["a,b".to_string(), "c".to_string()])
        );
        assert_eq!(parse_toml_string_array("[waybar]"), None);
        assert_eq!(parse_toml_string_array(r#"["a" "b"]"#), None);
        assert_eq!(parse_toml_string_array(r#"["unterminated]"#), None);
        assert_eq!(parse_toml_string_array("["), None);

        let mut cfg = Config::default();
        cfg.apply_toml("[splash]\nready_layers = [\"waybar\"]\n", false);
        cfg.apply_toml("[splash]\nready_layers = [oops]\n", false);
        assert_eq!(cfg.splash.ready_layers, vec!["waybar"]);
    }

    #[test]
    fn restricted_mode_ignores_background_path_and_bad_theme() {
        let raw = r#"
theme = "../etc/passwd"
[background]
path = "/home/user/secret.png"
"#;
        let mut cfg = Config::default();
        cfg.apply_toml(raw, true);
        assert_eq!(cfg.theme, None);
        assert_eq!(cfg.background.path, None);
    }

    #[test]
    fn upsert_theme_preserves_sections_and_comments() {
        let initial = "# Header comment\ntheme = \"default\"\n\n[clock]\nenabled = true\n";
        let updated = upsert_theme_in_toml(initial, "nord");
        assert!(updated.contains("# Header comment"));
        assert!(updated.contains("theme = \"nord\""));
        assert!(!updated.contains("theme = \"default\""));
        assert!(updated.contains("[clock]\nenabled = true"));

        let no_theme = "[layout]\nposition = \"right\"\n";
        let inserted = upsert_theme_in_toml(no_theme, "gruvbox");
        assert!(inserted.starts_with("theme = \"gruvbox\"\n"));
        assert!(inserted.contains("[layout]\nposition = \"right\""));
    }
}
