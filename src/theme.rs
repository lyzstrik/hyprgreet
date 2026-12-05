use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Theme {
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
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            font_family: "JetBrainsMono Nerd Font".to_string(),
            bg: "#1e1f22".to_string(),
            surface: "#282c34".to_string(),
            elevated: "#26282b".to_string(),
            fg: "#d1d5db".to_string(),
            fg_muted: "#8b92a5".to_string(),
            primary: "#457d58".to_string(),
            red: "#d97377".to_string(),
            yellow: "#d9ad6c".to_string(),
            green: "#528b66".to_string(),
            blue: "#6c9ce6".to_string(),
        }
    }
}

impl Theme {
    pub fn load() -> Self {
        let mut theme = Self::default();
        let candidates = theme_paths();
        for path in candidates {
            if let Ok(content) = fs::read_to_string(&path) {
                theme.apply_wayle_toml(&content);
                break;
            }
        }
        theme
    }

    fn apply_wayle_toml(&mut self, content: &str) {
        let mut section = String::new();
        for raw_line in content.lines() {
            let line = raw_line.trim();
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
            let key = k.trim();
            let val = v.trim().trim_matches('"').trim_matches('\'');
            if val.is_empty() {
                continue;
            }
            match (section.as_str(), key) {
                ("general", "font-sans") => self.font_family = val.to_string(),
                ("styling.palette", "bg") => self.bg = val.to_string(),
                ("styling.palette", "surface") => self.surface = val.to_string(),
                ("styling.palette", "elevated") => self.elevated = val.to_string(),
                ("styling.palette", "fg") => self.fg = val.to_string(),
                ("styling.palette", "fg-muted") => self.fg_muted = val.to_string(),
                ("styling.palette", "primary") => self.primary = val.to_string(),
                ("styling.palette", "red") => self.red = val.to_string(),
                ("styling.palette", "yellow") => self.yellow = val.to_string(),
                ("styling.palette", "green") => self.green = val.to_string(),
                ("styling.palette", "blue") => self.blue = val.to_string(),
                _ => {}
            }
        }
    }

    pub fn to_css(&self) -> String {
        let (bg_r, bg_g, bg_b) = parse_hex(&self.bg).unwrap_or((30, 31, 34));
        let (surf_r, surf_g, surf_b) = parse_hex(&self.surface).unwrap_or((40, 44, 52));
        let (blue_r, blue_g, blue_b) = parse_hex(&self.blue).unwrap_or((108, 156, 230));
        let (green_r, green_g, green_b) = parse_hex(&self.primary).unwrap_or((69, 125, 88));
        let (red_r, red_g, red_b) = parse_hex(&self.red).unwrap_or((217, 115, 119));
        let font = &self.font_family;

        format!(
            r#"
window.hyprgreet-root {{
    background-color: {bg};
    color: {fg};
    font-family: "{font}", "JetBrainsMono Nerd Font", monospace;
}}

window.hyprgreet-splash {{
    background-color: transparent;
    color: {fg};
    font-family: "{font}", "JetBrainsMono Nerd Font", monospace;
}}

.splash-curtain {{
    opacity: 1;
    transition: opacity 360ms cubic-bezier(0.22, 1, 0.36, 1);
}}

.splash-curtain.splash-fading {{
    opacity: 0;
}}

.splash-fallback-bg {{
    background-color: {bg};
}}

.splash-title {{
    font-size: 20px;
    font-weight: 600;
    color: {fg};
    margin-top: 18px;
    margin-bottom: 18px;
    letter-spacing: 0.2px;
}}

.splash-bar-frame {{
    background-color: rgba({surf_r}, {surf_g}, {surf_b}, 0.9);
    border: 1.5px solid rgba(255, 255, 255, 0.14);
    border-radius: 3px;
    padding: 4px;
}}

.splash-seg {{
    background-color: rgba({bg_r}, {bg_g}, {bg_b}, 0.72);
    border-radius: 1px;
    transition: background-color 80ms linear;
}}

.splash-seg.seg-hi {{
    background-color: {blue};
}}

.splash-seg.seg-mid {{
    background-color: rgba({blue_r}, {blue_g}, {blue_b}, 0.55);
}}

.splash-seg.seg-ok {{
    background-color: {green};
}}

.bg-scrim {{
    background: linear-gradient(
        180deg,
        rgba({bg_r}, {bg_g}, {bg_b}, 0.56) 0%,
        rgba({bg_r}, {bg_g}, {bg_b}, 0.72) 55%,
        rgba({bg_r}, {bg_g}, {bg_b}, 0.84) 100%
    );
}}

@keyframes fp-breathe {{
    0% {{
        border-color: rgba({blue_r}, {blue_g}, {blue_b}, 0.28);
        box-shadow: 0 0 0 0 rgba({blue_r}, {blue_g}, {blue_b}, 0.20);
    }}
    50% {{
        border-color: rgba({blue_r}, {blue_g}, {blue_b}, 0.72);
        box-shadow: 0 0 0 8px rgba({blue_r}, {blue_g}, {blue_b}, 0.0);
    }}
    100% {{
        border-color: rgba({blue_r}, {blue_g}, {blue_b}, 0.28);
        box-shadow: 0 0 0 0 rgba({blue_r}, {blue_g}, {blue_b}, 0.0);
    }}
}}

@keyframes shake-x {{
    0%   {{ transform: translateX(0px); }}
    20%  {{ transform: translateX(-7px); }}
    40%  {{ transform: translateX(7px); }}
    60%  {{ transform: translateX(-5px); }}
    80%  {{ transform: translateX(4px); }}
    100% {{ transform: translateX(0px); }}
}}

.center-stage {{
    opacity: 0;
    transform: translateY(12px);
    transition: opacity 240ms cubic-bezier(0.22, 1, 0.36, 1),
                transform 240ms cubic-bezier(0.22, 1, 0.36, 1);
}}

.center-stage.stage-visible {{
    opacity: 1;
    transform: translateY(0px);
}}

.center-stage.stage-leaving {{
    opacity: 0;
    transform: translateY(-6px);
    transition: opacity 160ms ease-in, transform 160ms ease-in;
}}

.shake {{
    animation: shake-x 260ms ease-in-out;
}}

.clock-time {{
    font-size: 92px;
    font-weight: 700;
    letter-spacing: -2px;
    color: {fg};
    text-shadow: 0 4px 28px rgba(0, 0, 0, 0.45);
}}

.clock-date {{
    font-size: 18px;
    font-weight: 400;
    color: {fg_muted};
    letter-spacing: 0.4px;
    margin-bottom: 24px;
}}

.avatar-ring {{
    border-radius: 9999px;
    padding: 3px;
    border: 2px solid rgba({blue_r}, {blue_g}, {blue_b}, 0.85);
    background-color: rgba({surf_r}, {surf_g}, {surf_b}, 0.85);
    box-shadow: 0 0 0 5px rgba({blue_r}, {blue_g}, {blue_b}, 0.14), 0 10px 30px rgba(0, 0, 0, 0.42);
    transition: border-color 180ms ease, box-shadow 180ms ease;
}}

.avatar-ring.state-scanning {{
    border-color: rgba({blue_r}, {blue_g}, {blue_b}, 0.85);
    box-shadow: 0 0 0 5px rgba({blue_r}, {blue_g}, {blue_b}, 0.14), 0 10px 30px rgba(0, 0, 0, 0.42);
}}

.avatar-ring.state-success {{
    border-color: {green};
    box-shadow: 0 0 0 6px rgba({green_r}, {green_g}, {green_b}, 0.24), 0 10px 30px rgba(0, 0, 0, 0.42);
}}

.avatar-ring.state-error {{
    border-color: {red};
    box-shadow: 0 0 0 6px rgba({red_r}, {red_g}, {red_b}, 0.22), 0 10px 30px rgba(0, 0, 0, 0.42);
}}

.avatar-clip {{
    border-radius: 9999px;
    min-width: 112px;
    min-height: 112px;
}}

.avatar-fallback {{
    font-size: 40px;
    font-weight: 700;
    color: {fg};
    background-color: {surface};
    border-radius: 9999px;
}}

.username-label {{
    font-size: 18px;
    font-weight: 600;
    color: {fg};
    margin-top: 14px;
    margin-bottom: 18px;
}}

.user-pill {{
    background: transparent;
    border: 1px solid transparent;
    border-radius: 9999px;
    padding: 4px 16px;
    margin-top: 12px;
    margin-bottom: 16px;
    color: {fg};
    font-size: 18px;
    font-weight: 600;
    outline: none;
}}

.user-pill:hover {{
    background-color: rgba({surf_r}, {surf_g}, {surf_b}, 0.55);
    border-color: rgba(255, 255, 255, 0.12);
}}

.fp-badge {{
    min-width: 56px;
    min-height: 56px;
    border-radius: 9999px;
    background-color: rgba({surf_r}, {surf_g}, {surf_b}, 0.78);
    border: 1px solid rgba({blue_r}, {blue_g}, {blue_b}, 0.35);
    color: {blue};
    transition: all 180ms ease;
}}

.fp-badge.state-scanning {{
    animation: fp-breathe 2.2s ease-in-out infinite;
}}

.fp-badge.state-success {{
    border-color: {green};
    color: {green};
    background-color: rgba({green_r}, {green_g}, {green_b}, 0.18);
}}

.fp-badge.state-error {{
    border-color: {red};
    color: {red};
    background-color: rgba({red_r}, {red_g}, {red_b}, 0.18);
}}

.pw-row {{
    background-color: rgba({surf_r}, {surf_g}, {surf_b}, 0.82);
    border: 1px solid rgba(255, 255, 255, 0.12);
    border-radius: 12px;
    padding: 4px 6px 4px 12px;
    min-width: 280px;
    min-height: 44px;
    transition: border-color 150ms ease, background-color 150ms ease;
}}

.pw-row:focus-within {{
    background-color: rgba({surf_r}, {surf_g}, {surf_b}, 0.94);
    border-color: rgba(255, 255, 255, 0.28);
}}

.pw-row.state-error {{
    border-color: {red};
}}

.pw-entry,
.pw-entry:focus,
.pw-entry:focus-within,
.pw-entry > text,
.pw-entry > text:focus {{
    background: transparent;
    background-color: transparent;
    border: none;
    box-shadow: none;
    outline: none;
    outline-width: 0;
    outline-color: transparent;
    color: {fg};
    font-size: 14.5px;
    caret-color: {fg};
}}

.pw-entry > text,
.pw-entry > text:focus {{
    letter-spacing: 3px;
}}

.pw-entry.pw-revealed > text,
.pw-entry.pw-revealed > text:focus,
.pw-entry > text > placeholder {{
    letter-spacing: 0px;
}}

.pw-entry > image {{
    color: {fg_muted};
    opacity: 0.75;
}}

.pw-entry > image:hover {{
    color: {fg};
    opacity: 1;
}}

button,
button:focus,
button:focus-visible,
menubutton > button:focus,
menubutton > button:focus-visible {{
    outline: none;
    outline-width: 0;
}}

.pw-submit {{
    min-width: 32px;
    min-height: 32px;
    border-radius: 8px;
    background-color: rgba(255, 255, 255, 0.08);
    border: 1px solid rgba(255, 255, 255, 0.1);
    color: {fg};
    font-size: 14px;
    padding: 0;
}}

.pw-submit:hover {{
    background-color: rgba(255, 255, 255, 0.15);
    border-color: rgba(255, 255, 255, 0.2);
}}

.status-label {{
    font-size: 13px;
    color: {fg_muted};
    min-height: 20px;
    margin-top: 10px;
}}

.status-label.state-success {{
    color: {green};
}}

.status-label.state-error {{
    color: {red};
}}

.status-label.state-warn {{
    color: {yellow};
}}

.method-switcher {{
    background-color: rgba({surf_r}, {surf_g}, {surf_b}, 0.68);
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 9999px;
    padding: 4px;
    margin-top: 18px;
}}

.method-thumb {{
    min-width: 132px;
    min-height: 32px;
    padding: 0;
    margin: 0;
    border-radius: 9999px;
    background-color: rgba({blue_r}, {blue_g}, {blue_b}, 0.22);
    border: 1px solid rgba({blue_r}, {blue_g}, {blue_b}, 0.45);
    transform: translateX(0px);
    transition: transform 220ms cubic-bezier(0.22, 1, 0.36, 1);
}}

.method-thumb.pos-right {{
    transform: translateX(134px);
}}

.method-btn {{
    min-width: 134px;
    min-height: 34px;
    background: transparent;
    background-image: none;
    border: none;
    border-radius: 9999px;
    padding: 0;
    margin: 0;
    color: {fg_muted};
    font-size: 12.5px;
    font-weight: 500;
    box-shadow: none;
    transition: color 180ms ease;
}}

.method-btn:hover {{
    color: {fg};
}}

.method-btn.active {{
    color: {fg};
    font-weight: 600;
}}

.bottom-bar {{
    padding: 20px 28px;
}}

.bar-pill {{
    background-color: rgba({surf_r}, {surf_g}, {surf_b}, 0.72);
    border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 10px;
    padding: 7px 14px;
    color: {fg};
    font-size: 13px;
    font-weight: 500;
    transition: background-color 140ms ease, border-color 140ms ease;
}}

.bar-pill:hover {{
    background-color: rgba({surf_r}, {surf_g}, {surf_b}, 0.92);
    border-color: rgba({blue_r}, {blue_g}, {blue_b}, 0.4);
}}

.bar-pill.danger-armed {{
    border-color: {red};
    color: {red};
    background-color: rgba({red_r}, {red_g}, {red_b}, 0.16);
}}

.bar-muted {{
    color: {fg_muted};
    font-size: 12px;
}}

popover.background.session-popover,
popover.session-popover {{
    font-family: "{font}", "JetBrainsMono Nerd Font", monospace;
    color: {fg};
    background: transparent;
}}

popover.background.session-popover > contents,
popover.session-popover > contents,
.inline-menu {{
    background-color: rgba({surf_r}, {surf_g}, {surf_b}, 0.96);
    background-image: none;
    border: 1px solid rgba(255, 255, 255, 0.12);
    border-radius: 12px;
    padding: 6px;
    box-shadow: 0 14px 34px rgba(0, 0, 0, 0.5);
    color: {fg};
    font-family: "{font}", "JetBrainsMono Nerd Font", monospace;
}}

.session-item {{
    background: transparent;
    background-image: none;
    border: 1px solid transparent;
    border-radius: 8px;
    padding: 7px 14px;
    color: {fg};
    font-family: "{font}", "JetBrainsMono Nerd Font", monospace;
    font-size: 13px;
    font-weight: 500;
    box-shadow: none;
    outline: none;
}}

.session-item:hover {{
    background-color: rgba({blue_r}, {blue_g}, {blue_b}, 0.16);
    border-color: rgba({blue_r}, {blue_g}, {blue_b}, 0.25);
    color: {fg};
}}

.session-item.selected {{
    background-color: rgba({blue_r}, {blue_g}, {blue_b}, 0.2);
    border-color: rgba({blue_r}, {blue_g}, {blue_b}, 0.42);
    color: {blue};
    font-weight: 600;
}}

.bar-pill > button,
menubutton.bar-pill > button {{
    background: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    padding: 0;
    color: {fg};
    font-family: "{font}", "JetBrainsMono Nerd Font", monospace;
    font-size: 13px;
    font-weight: 500;
}}
"#,
            bg = self.bg,
            fg = self.fg,
            fg_muted = self.fg_muted,
            surface = self.surface,
            blue = self.blue,
            green = self.green,
            red = self.red,
            yellow = self.yellow,
            font = font,
            bg_r = bg_r,
            bg_g = bg_g,
            bg_b = bg_b,
            surf_r = surf_r,
            surf_g = surf_g,
            surf_b = surf_b,
            blue_r = blue_r,
            blue_g = blue_g,
            blue_b = blue_b,
            green_r = green_r,
            green_g = green_g,
            green_b = green_b,
            red_r = red_r,
            red_g = red_g,
            red_b = red_b,
        )
    }
}

fn theme_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        paths.push(PathBuf::from(&home).join(".config/wayle/config.toml"));
    }
    paths.push(PathBuf::from("/var/cache/hyprgreet/theme.toml"));
    paths
}

pub fn find_avatar(username: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(PathBuf::from(&home).join(".face"));
        candidates.push(PathBuf::from(&home).join(".face.icon"));
    }
    candidates.push(PathBuf::from(format!(
        "/var/cache/hyprgreet/avatar-{username}.png"
    )));
    candidates.push(PathBuf::from("/var/cache/hyprgreet/avatar.png"));
    candidates.push(PathBuf::from(format!(
        "/var/lib/AccountsService/icons/{username}"
    )));

    candidates.into_iter().find(|p| is_readable_file(p))
}

pub fn find_wallpaper() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from("/var/cache/hyprgreet/wallpaper-blur.png"),
        PathBuf::from("/var/cache/hyprgreet/wallpaper.png"),
        PathBuf::from("/usr/share/backgrounds/login-bg.png"),
    ];
    candidates.into_iter().find(|p| is_readable_file(p))
}

fn is_readable_file(path: &Path) -> bool {
    path.is_file() && fs::File::open(path).is_ok()
}

fn parse_hex(s: &str) -> Option<(u8, u8, u8)> {
    let hex = s.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wayle_palette() {
        let sample = r##"
[general]
font-sans = "JetBrainsMono Nerd Font"

[styling.palette]
bg = "#111214"
blue = "#7aa2f7"
"##;
        let mut t = Theme::default();
        t.apply_wayle_toml(sample);
        assert_eq!(t.bg, "#111214");
        assert_eq!(t.blue, "#7aa2f7");
        assert_eq!(t.font_family, "JetBrainsMono Nerd Font");
    }
}
