use gtk4::gdk;
use gtk4::gdk_pixbuf::prelude::PixbufLoaderExt;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::config::Config;

const MAX_THEME_FILE_BYTES: u64 = 256 * 1024;
const MAX_IMAGE_FILE_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeSource {
    User,
    System,
    BuiltIn,
    Local,
}

#[derive(Debug, Clone)]
pub struct ThemeEntry {
    pub name: String,
    pub source: ThemeSource,
    #[allow(dead_code)]
    pub path: PathBuf,
}

/// Visual palette and external asset paths loaded at runtime.
/// No stylesheet or icon markup is hardcoded in Rust: themes live as plain files
/// under `~/.config/hyprgreet/`, `/etc/hyprgreet/`, or `/usr/share/hyprgreet/themes/<name>/`.
#[derive(Debug, Clone)]
pub struct Theme {
    pub name: String,
    pub font_family: String,
    pub bg: String,
    pub surface: String,
    pub elevated: String,
    pub fg: String,
    pub fg_muted: String,
    pub primary: String,
    pub red: String,
    pub yellow: String,
    pub green: String,
    pub blue: String,
    pub search_dirs: Vec<PathBuf>,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            name: "default".into(),
            font_family: "JetBrainsMono Nerd Font".into(),
            bg: "#1e1f22".into(),
            surface: "#282c34".into(),
            elevated: "#26282b".into(),
            fg: "#d1d5db".into(),
            fg_muted: "#8b92a5".into(),
            primary: "#457d58".into(),
            red: "#d97377".into(),
            yellow: "#d9ad6c".into(),
            green: "#528b66".into(),
            blue: "#6c9ce6".into(),
            search_dirs: Vec::new(),
        }
    }
}

impl Theme {
    /// Loads theme palette & external asset directories using an already-loaded `Config`.
    /// In greeter mode (`restricted = true`), only administrator-controlled paths are searched
    /// for raw CSS/SVG files (never relative CWD paths).
    pub fn load_for_mode_with_config(restricted: bool, config: &Config) -> Self {
        let mut theme = Self::default();
        let explicit_theme = config.effective_theme();
        if let Some(ref name) = explicit_theme {
            theme.name = name.clone();
        }
        let dirs = resolve_theme_dirs(restricted, explicit_theme.as_deref());

        for dir in dirs.iter().rev() {
            if let Some(content) =
                read_regular_capped(&dir.join("theme.toml"), MAX_THEME_FILE_BYTES)
            {
                theme.apply_toml(&content);
            }
        }
        theme.search_dirs = dirs;

        let has_user_theme_toml = !restricted
            && user_config_dir()
                .map(|d| d.join("theme.toml").is_file())
                .unwrap_or(false);
        // Respect explicit theme selection (`HYPRGREET_THEME` or `config.toml` `theme = ...`).
        // Fall back to `wayle` palette only when no explicit theme or custom `theme.toml` is set.
        if !has_user_theme_toml && explicit_theme.is_none() {
            for p in wayle_palette_paths(restricted) {
                if let Some(content) = read_regular_capped(&p, MAX_THEME_FILE_BYTES) {
                    theme.apply_toml(&content);
                    break;
                }
            }
        }

        theme
    }

    #[allow(dead_code)]
    pub fn load_for_mode(restricted: bool) -> Self {
        let cfg = Config::load_for_mode(restricted);
        Self::load_for_mode_with_config(restricted, &cfg)
    }

    #[allow(dead_code)]
    pub fn load() -> Self {
        Self::load_for_mode(false)
    }

    /// Loads external `style.css` + injects sanitized `@define-color` variables, font rule,
    /// and declarative `config.toml` overrides (`dim_opacity`, `avatar_size`).
    /// Returns the registered `CssProvider` so preview hot-reload can cleanly replace it.
    pub fn apply_to_display(&self, config: &Config) -> Option<gtk4::CssProvider> {
        let display = gdk::Display::default()?;

        let css_body = self
            .find_file("style.css")
            .and_then(|p| read_regular_capped(&p, MAX_THEME_FILE_BYTES))
            .unwrap_or_default();

        let mut dynamic_overrides = String::new();
        if let Some(dim) = config.background.dim_opacity {
            let top = (dim * 0.78).clamp(0.0, 1.0);
            let mid = dim.clamp(0.0, 1.0);
            let bot = (dim * 1.16).clamp(0.0, 1.0);
            dynamic_overrides.push_str(&format!(
                "\n.bg-scrim {{ background: linear-gradient(180deg, alpha(@hg_bg, {top:.3}) 0%, alpha(@hg_bg, {mid:.3}) 55%, alpha(@hg_bg, {bot:.3}) 100%); }}\n"
            ));
        }
        let sz = config.layout.avatar_size;
        if sz != 112 {
            dynamic_overrides.push_str(&format!(
                "\n.avatar-clip {{ min-width: {sz}px; min-height: {sz}px; }}\n"
            ));
        }

        let font = sanitize_css_string(&self.font_family);
        let full_css = format!(
            "@define-color hg_bg {bg};\n\
             @define-color hg_surface {surface};\n\
             @define-color hg_elevated {elevated};\n\
             @define-color hg_fg {fg};\n\
             @define-color hg_fg_muted {fg_muted};\n\
             @define-color hg_primary {primary};\n\
             @define-color hg_red {red};\n\
             @define-color hg_yellow {yellow};\n\
             @define-color hg_green {green};\n\
             @define-color hg_blue {blue};\n\
             window.hyprgreet-root, window.hyprgreet-splash, popover.session-popover, .inline-menu, .session-item, .bar-pill > button {{ font-family: \"{font}\", monospace; }}\n\
             {css_body}\n\
             {dynamic_overrides}",
            bg = sanitize_color(&self.bg, "#1e1f22"),
            surface = sanitize_color(&self.surface, "#282c34"),
            elevated = sanitize_color(&self.elevated, "#26282b"),
            fg = sanitize_color(&self.fg, "#d1d5db"),
            fg_muted = sanitize_color(&self.fg_muted, "#8b92a5"),
            primary = sanitize_color(&self.primary, "#457d58"),
            red = sanitize_color(&self.red, "#d97377"),
            yellow = sanitize_color(&self.yellow, "#d9ad6c"),
            green = sanitize_color(&self.green, "#528b66"),
            blue = sanitize_color(&self.blue, "#6c9ce6"),
            font = font,
        );

        let provider = gtk4::CssProvider::new();
        provider.load_from_string(&full_css);
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        Some(provider)
    }

    pub fn remove_css_provider(provider: &gtk4::CssProvider) {
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_remove_provider_for_display(&display, provider);
        }
    }

    pub fn load_icon_pixbuf(
        &self,
        rel_path: &str,
        color: &str,
        px: i32,
    ) -> Option<gtk4::gdk_pixbuf::Pixbuf> {
        let svg_path = self.find_file(rel_path)?;
        let raw = read_regular_capped(&svg_path, MAX_THEME_FILE_BYTES)?;
        let tinted = raw.replace("currentColor", sanitize_color(color, "#6c9ce6"));

        let loader = gtk4::gdk_pixbuf::PixbufLoader::with_mime_type("image/svg+xml").ok()?;
        loader.set_size(px, px);
        loader.write(tinted.as_bytes()).ok()?;
        loader.close().ok()?;
        loader.pixbuf()
    }

    pub fn find_file(&self, rel_path: &str) -> Option<PathBuf> {
        self.search_dirs
            .iter()
            .map(|d| d.join(rel_path))
            .find(|p| is_bounded_regular_file(p, MAX_THEME_FILE_BYTES))
    }

    /// Returns paths monitored for live hot-reload in `--preview` mode.
    pub fn watched_files(&self) -> Vec<PathBuf> {
        let mut out = crate::config::config_search_paths(false);
        for dir in &self.search_dirs {
            out.push(dir.join("theme.toml"));
            out.push(dir.join("style.css"));
            out.push(dir.join("icons/fingerprint.svg"));
            out.push(dir.join("icons/check.svg"));
        }
        out
    }

    fn apply_toml(&mut self, content: &str) {
        let mut section = String::new();
        for raw in content.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim().to_string();
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let val = v.trim().trim_matches('"').trim_matches('\'');
            if val.is_empty() {
                continue;
            }
            match (section.as_str(), k.trim()) {
                ("general", "font-sans") | ("theme", "font") => self.font_family = val.into(),
                ("styling.palette", "bg") | ("palette", "bg") => self.bg = val.into(),
                ("styling.palette", "surface") | ("palette", "surface") => {
                    self.surface = val.into()
                }
                ("styling.palette", "elevated") | ("palette", "elevated") => {
                    self.elevated = val.into()
                }
                ("styling.palette", "fg") | ("palette", "fg") => self.fg = val.into(),
                ("styling.palette", "fg-muted") | ("palette", "fg-muted") => {
                    self.fg_muted = val.into()
                }
                ("styling.palette", "primary") | ("palette", "primary") => {
                    self.primary = val.into()
                }
                ("styling.palette", "red") | ("palette", "red") => self.red = val.into(),
                ("styling.palette", "yellow") | ("palette", "yellow") => self.yellow = val.into(),
                ("styling.palette", "green") | ("palette", "green") => self.green = val.into(),
                ("styling.palette", "blue") | ("palette", "blue") => self.blue = val.into(),
                _ => {}
            }
        }
    }
}

pub fn discover_themes() -> Vec<ThemeEntry> {
    let mut roots: Vec<(ThemeSource, PathBuf)> = Vec::new();
    if let Some(cfg) = user_config_dir() {
        roots.push((ThemeSource::User, cfg.join("themes")));
    }
    roots.push((ThemeSource::System, PathBuf::from("/etc/hyprgreet/themes")));
    roots.push((
        ThemeSource::BuiltIn,
        PathBuf::from("/usr/share/hyprgreet/themes"),
    ));
    roots.push((ThemeSource::Local, PathBuf::from("themes")));

    let mut found: BTreeMap<String, ThemeEntry> = BTreeMap::new();
    for (source, root) in roots {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(String::from) else {
                continue;
            };
            if !is_safe_theme_name(&name) {
                continue;
            }
            if !path.join("theme.toml").is_file() && !path.join("style.css").is_file() {
                continue;
            }
            found
                .entry(name.clone())
                .or_insert(ThemeEntry { name, source, path });
        }
    }
    found.into_values().collect()
}

pub fn find_theme_dir(name: &str) -> Option<PathBuf> {
    if !is_safe_theme_name(name) {
        return None;
    }
    let mut candidates = Vec::new();
    if let Some(cfg) = user_config_dir() {
        candidates.push(cfg.join("themes").join(name));
    }
    candidates.push(PathBuf::from("/etc/hyprgreet/themes").join(name));
    candidates.push(PathBuf::from("/usr/share/hyprgreet/themes").join(name));
    candidates.push(PathBuf::from("themes").join(name));

    candidates
        .into_iter()
        .find(|d| d.is_dir() && (d.join("theme.toml").is_file() || d.join("style.css").is_file()))
}

pub fn find_avatar(username: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(PathBuf::from(&home).join(".face"));
        candidates.push(PathBuf::from(&home).join(".face.icon"));
    }
    if is_safe_theme_name(username) {
        candidates.push(PathBuf::from(format!(
            "/var/cache/hyprgreet/avatar-{username}.png"
        )));
        candidates.push(PathBuf::from(format!(
            "/var/lib/AccountsService/icons/{username}"
        )));
    }
    candidates.push(PathBuf::from("/var/cache/hyprgreet/avatar.png"));
    candidates
        .into_iter()
        .find(|p| is_bounded_regular_file(p, MAX_IMAGE_FILE_BYTES))
}

pub fn find_wallpaper_with_config(config: &Config) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(ref custom) = config.background.path {
        candidates.push(custom.clone());
    }
    candidates.push(PathBuf::from("/var/cache/hyprgreet/wallpaper-blur.png"));
    candidates.push(PathBuf::from("/var/cache/hyprgreet/wallpaper.png"));
    candidates.push(PathBuf::from("/usr/share/backgrounds/login-bg.png"));
    candidates
        .into_iter()
        .find(|p| is_bounded_regular_file(p, MAX_IMAGE_FILE_BYTES))
}

fn resolve_theme_dirs(restricted: bool, named: Option<&str>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let named = named.map(str::trim).filter(|s| is_safe_theme_name(s));

    if let Some(name) = named {
        if !restricted {
            if let Some(cfg) = user_config_dir() {
                dirs.push(cfg.join("themes").join(name));
            }
        }
        dirs.push(PathBuf::from("/etc/hyprgreet/themes").join(name));
        dirs.push(PathBuf::from("/usr/share/hyprgreet/themes").join(name));
        if !restricted {
            dirs.push(PathBuf::from("themes").join(name));
        }
    }

    if !restricted {
        if let Some(cfg) = user_config_dir() {
            dirs.push(cfg);
        }
    }
    dirs.push(PathBuf::from("/etc/hyprgreet"));
    dirs.push(PathBuf::from("/usr/share/hyprgreet/themes/default"));
    if !restricted {
        dirs.push(PathBuf::from("themes/default"));
    }
    dirs
}

pub fn user_config_dir() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return Some(PathBuf::from(xdg).join("hyprgreet"));
        }
    }
    std::env::var("HOME")
        .ok()
        .filter(|h| !h.is_empty())
        .map(|h| PathBuf::from(h).join(".config/hyprgreet"))
}

fn wayle_palette_paths(restricted: bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if !restricted {
        if let Ok(home) = std::env::var("HOME") {
            out.push(PathBuf::from(home).join(".config/wayle/config.toml"));
        }
    }
    out.push(PathBuf::from("/var/cache/hyprgreet/theme.toml"));
    out
}

pub fn is_safe_theme_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn sanitize_color<'a>(val: &'a str, fallback: &'a str) -> &'a str {
    let s = val.trim();
    if s.starts_with('#')
        && (s.len() == 7 || s.len() == 9)
        && s[1..].chars().all(|c| c.is_ascii_hexdigit())
    {
        s
    } else {
        fallback
    }
}

fn sanitize_css_string(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .collect()
}

fn is_bounded_regular_file(path: &Path, max_bytes: u64) -> bool {
    fs::metadata(path).is_ok_and(|m| m.file_type().is_file() && m.len() <= max_bytes)
        && File::open(path).is_ok()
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
    fn parses_palette_and_rejects_bad_theme_names() {
        let sample = r##"
[general]
font-sans = "JetBrainsMono Nerd Font"

[styling.palette]
bg = "#111214"
blue = "#7aa2f7"
"##;
        let mut t = Theme::default();
        t.apply_toml(sample);
        assert_eq!(t.bg, "#111214");
        assert_eq!(t.blue, "#7aa2f7");
        assert!(is_safe_theme_name("catppuccin-mocha"));
        assert!(!is_safe_theme_name("../etc"));
        assert_eq!(sanitize_color("#aabbcc", "#000000"), "#aabbcc");
        assert_eq!(
            sanitize_color("red; background: url(x)", "#000000"),
            "#000000"
        );
    }
}
