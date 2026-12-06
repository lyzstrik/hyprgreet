# Theming hyprgreet

`hyprgreet` loads all visual assets — color palette, GTK4 stylesheet, and SVG icons — at runtime from plain files. No theme CSS or SVG markup is hardcoded into the binary.

## Built-in Themes

| Theme | Description | Preview |
| --- | --- | --- |
| `default` | Slate dark palette with cool blue accents and soft rounded surfaces | `HYPRGREET_THEME=default hyprgreet --preview` |
| `catppuccin-mocha` | Official Catppuccin Mocha palette with Mauve accents and pillowy rounded corners | `HYPRGREET_THEME=catppuccin-mocha hyprgreet --preview` |
| `rose-pine` | Official Rosé Pine Main palette with Iris & Foam accents and airy typography | `HYPRGREET_THEME=rose-pine hyprgreet --preview` |
| `gruvbox` | Official Gruvbox Dark Medium palette with warm amber/aqua accents and crisp corners | `HYPRGREET_THEME=gruvbox hyprgreet --preview` |

To preview any theme live without locking your session or touching `greetd`:

```bash
HYPRGREET_THEME=catppuccin-mocha hyprgreet --preview
```

Theme names may only contain ASCII letters, digits, hyphens (`-`), and underscores (`_`). Invalid names are ignored.

## Folder Layout

A theme directory has the following structure:

```text
<theme-name>/
├── theme.toml          # Font family and 10-color palette (wayle-compatible TOML)
├── style.css           # GTK4 CSS stylesheet using @hg_* color variables
└── icons/
    ├── fingerprint.svg # Fingerprint sensor glyph (tinted via currentColor)
    └── check.svg       # Verification success glyph (tinted via currentColor)
```

- Every file must be a regular file of at most **256 KiB**.
- Any file omitted from a higher-priority theme directory falls back cleanly to lower-priority directories (for example, you can override only `theme.toml` or only `style.css` without copying `icons/`).
- Icons using `stroke="currentColor"` (or `fill="currentColor"`) are automatically tinted at runtime using the active palette (`blue` for idle/scanning, `green` for success, `red` for error).

### `theme.toml` Format

Both `[styling.palette]` (used by `wayle`) and `[palette]` sections are accepted, as are `[general] font-sans` and `[theme] font`:

```toml
[general]
font-sans = "JetBrainsMono Nerd Font"

[styling.palette]
bg = "#1e1e2e"
surface = "#313244"
elevated = "#45475a"
fg = "#cdd6f4"
fg-muted = "#a6adc8"
primary = "#cba6f7"
red = "#f38ba8"
yellow = "#f9e2af"
green = "#a6e3a1"
blue = "#89b4fa"
```

Colors must be `#RRGGBB` or `#RRGGBBAA` hex values; invalid values fall back to the built-in defaults.

## Resolution Order

`hyprgreet` builds an ordered list of search directories. For `style.css` and `icons/*.svg`, the **first** matching file wins. For `theme.toml`, files are layered from **lowest to highest** priority so partial overrides merge cleanly.

### Lock & Preview Mode (unrestricted)

When `HYPRGREET_THEME=<name>` is set:

1. `$XDG_CONFIG_HOME/hyprgreet/themes/<name>` (defaults to `~/.config/hyprgreet/themes/<name>`)
2. `/etc/hyprgreet/themes/<name>`
3. `/usr/share/hyprgreet/themes/<name>`
4. `./themes/<name>` (relative to current working directory)
5. `$XDG_CONFIG_HOME/hyprgreet` (defaults to `~/.config/hyprgreet`)
6. `/etc/hyprgreet`
7. `/usr/share/hyprgreet/themes/default`
8. `./themes/default`

When `HYPRGREET_THEME` is unset, steps 1–4 are skipped.

### Greeter Mode (restricted)

In `greetd` greeter mode, only administrator-controlled paths are searched (user home and relative CWD paths are never read for CSS/SVG):

1. `/etc/hyprgreet/themes/<name>` *(only if `HYPRGREET_THEME` is set)*
2. `/usr/share/hyprgreet/themes/<name>` *(only if `HYPRGREET_THEME` is set)*
3. `/etc/hyprgreet`
4. `/usr/share/hyprgreet/themes/default`

To set a system-wide greeter theme, install or copy the theme under `/etc/hyprgreet/` (or set `HYPRGREET_THEME=<name>` in the greeter launcher environment).

## Palette Variables & `wayle` Sync

`hyprgreet` injects the active `theme.toml` palette into GTK4 as `@define-color` variables before loading `style.css`:

| CSS Variable | `theme.toml` Key | Role |
| --- | --- | --- |
| `@hg_bg` | `bg` | Root window background and wallpaper scrim base |
| `@hg_surface` | `surface` | Inputs, pills, badges, menus, and popovers |
| `@hg_elevated` | `elevated` | Elevated borders, subtle buttons, and hover surfaces |
| `@hg_fg` | `fg` | Primary text (clock, username, input text, labels) |
| `@hg_fg_muted` | `fg-muted` | Secondary text (date, hints, inactive switcher labels) |
| `@hg_primary` | `primary` | Brand/theme accent highlight |
| `@hg_blue` | `blue` | Active focus, default fingerprint icon tint, splash progress |
| `@hg_green` | `green` | Authentication success states and check icon tint |
| `@hg_red` | `red` | Authentication errors and armed power-action warning |
| `@hg_yellow` | `yellow` | Warning status messages and secondary highlights |

### Automatic `wayle` Sync (`hyprgreet-sync`)

If `~/.config/hyprgreet/theme.toml` does not exist, `hyprgreet` automatically reads `wayle`'s palette:

- **Lock / preview mode:** checks `~/.config/wayle/config.toml`, then `/var/cache/hyprgreet/theme.toml`.
- **Greeter mode:** reads `/var/cache/hyprgreet/theme.toml` (written with `0644` permissions so the `greeter` user can read it).

Run `hyprgreet-sync` from your user session whenever you change your wallpaper, avatar (`~/.face`), keyboard layouts, or `wayle` theme:

```bash
hyprgreet-sync [avatar_path] [wallpaper_path]
```

This atomically publishes `theme.toml`, `avatar.png`, `wallpaper-blur.png`, and `kb-layouts` into `/var/cache/hyprgreet/` so the login screen stays in sync with your desktop.

> **Tip:** To prevent `wayle` from overriding a custom `HYPRGREET_THEME` palette in lock/preview mode, place a `theme.toml` in `~/.config/hyprgreet/` (or remove `/var/cache/hyprgreet/theme.toml` if unused).

## GTK4 CSS Selector Reference

Use `alpha(@hg_*, <0.0–1.0>)` for translucent fills and borders. Keep `.method-thumb` (`min-width: 132px`, `.pos-right` `translateX(134px)`) and `.method-btn` (`min-width: 134px`) widths aligned so the sliding switcher pill lines up cleanly.

### Windows, Backdrop & Stage

| Selector | Element / State |
| --- | --- |
| `window.hyprgreet-root` | Main lock/greeter window root |
| `.bg-scrim` | Gradient overlay drawn over the blurred wallpaper |
| `.center-stage` | Main vertical authentication column (entry animation start) |
| `.center-stage.stage-visible` | Visible state after fade/slide-in |
| `.center-stage.stage-leaving` | Exit fade/slide-up state on unlock |
| `.shake` | Horizontal shake animation applied on authentication failure |

### Clock, Avatar & User

| Selector | Element / State |
| --- | --- |
| `.clock-time` | Large time readout (e.g. `14:32`) |
| `.clock-date` | Date subtitle below the clock |
| `.avatar-ring` | Outer circular frame around the user avatar |
| `.avatar-ring.state-success` | Avatar ring highlight on successful auth |
| `.avatar-ring.state-error` | Avatar ring highlight on failed auth |
| `.avatar-clip` | Circular clipping container (`112×112`) for the avatar image |
| `.avatar-fallback` | Initials badge shown when no avatar image is available |
| `.username-label` | Static username label (lock mode / single user) |
| `.user-pill`, `.user-pill:hover` | Interactive user selector button (multi-user greeter mode) |

### Authentication Controls & Status

| Selector | Element / State |
| --- | --- |
| `.fp-badge` | Circular container around the fingerprint / check icon (`56×56`) |
| `.fp-badge.state-scanning` | Active fingerprint polling state (runs `fp-breathe` keyframes) |
| `.fp-badge.state-success` | Fingerprint verified state |
| `.fp-badge.state-error` | Fingerprint mismatch / error state |
| `.pw-row`, `.pw-row:focus-within` | Rounded container wrapping the password entry and submit button |
| `.pw-row.state-error` | Error border state for invalid password |
| `.pw-entry`, `.pw-entry > text` | Password `GtkPasswordEntry` text input |
| `.pw-entry.pw-revealed > text` | Password entry when visibility toggle is active |
| `.pw-entry > image` | Built-in reveal/hide eye icon inside the password entry |
| `.pw-submit`, `.pw-submit:hover` | Submit arrow button inside `.pw-row` |
| `.status-label` | Feedback line below the auth input |
| `.status-label.state-success` / `.state-error` / `.state-warn` | Semantic status message colors |
| `.method-switcher` | Pill track for toggling Fingerprint vs Password auth |
| `.method-thumb`, `.method-thumb.pos-right` | Animated sliding active indicator inside `.method-switcher` |
| `.method-btn`, `.method-btn.active` | Individual Fingerprint / Password toggle buttons |

### Bottom Bar & Popover Menus

| Selector | Element / State |
| --- | --- |
| `.bottom-bar` | Bottom action bar container |
| `.bar-pill`, `.bar-pill:hover` | Session picker, keyboard layout, and power action buttons |
| `.bar-pill.danger-armed` | Second-click confirmation state for Reboot / Power Off |
| `.bar-muted` | Subtle helper/hint text in the bottom bar |
| `popover.session-popover > contents`, `.inline-menu` | Dropdown menu surface for sessions and users |
| `.session-item`, `.session-item:hover`, `.session-item.selected` | Individual entries inside session/user menus |

### Post-Login Splash Screen

| Selector | Element / State |
| --- | --- |
| `window.hyprgreet-splash` | Fullscreen post-authentication splash overlay |
| `.splash-curtain`, `.splash-curtain.splash-fading` | Splash content wrapper and fade-out state |
| `.splash-fallback-bg` | Solid fallback background if no wallpaper is present |
| `.splash-title` | Welcome heading displayed on the splash screen |
| `.splash-bar-frame` | Outer frame of the segmented progress bar |
| `.splash-seg` | Individual inactive segment in the progress bar |
| `.splash-seg.seg-hi` / `.seg-mid` / `.seg-ok` | Active bright, trailing mid, and completed segment states |
