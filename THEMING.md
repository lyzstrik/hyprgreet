# Configuration & Theming

`hyprgreet` is configured through a plain TOML file (`~/.config/hyprgreet/config.toml`) and runtime-loaded GTK4 themes (`theme.toml`, `style.css`, `icons/*.svg`). You never need to edit CSS or recompile just to change theme, clock, layout, background, or authentication behavior.

## Quick Start (CLI & Live Hot-Reload)

```sh
hyprgreet init                  # create ~/.config/hyprgreet/config.toml
hyprgreet theme list            # list built-in and custom themes
hyprgreet theme set tokyo-night # switch active theme
hyprgreet theme new my-theme    # scaffold a custom theme in ~/.config/hyprgreet/themes/my-theme/
hyprgreet --preview             # open preview window with automatic live hot-reload
```

In `--preview` mode, editing `config.toml`, `theme.toml`, `style.css`, or `icons/*.svg` updates the window live — no restart needed.

## Built-in Themes (6 Presets)

| Theme | Description | Activate |
| --- | --- | --- |
| `default` | Slate dark palette with cool blue accents and soft rounded surfaces | `hyprgreet theme set default` |
| `catppuccin-mocha` | Official Catppuccin Mocha palette with Mauve accents and pillowy rounded corners | `hyprgreet theme set catppuccin-mocha` |
| `rose-pine` | Official Rosé Pine Main palette with Iris & Foam accents and airy typography | `hyprgreet theme set rose-pine` |
| `gruvbox` | Official Gruvbox Dark Medium palette with warm amber/aqua accents and crisp corners | `hyprgreet theme set gruvbox` |
| `tokyo-night` | Official Tokyo Night palette with midnight indigo surfaces and neon blue/violet accents | `hyprgreet theme set tokyo-night` |
| `nord` | Official Nord Polar Night & Frost palette with calm arctic minimalism | `hyprgreet theme set nord` |

You can also override the theme temporarily for a single command:

```sh
HYPRGREET_THEME=nord hyprgreet --preview
```

Theme names may only contain ASCII letters, digits, hyphens (`-`), and underscores (`_`). Invalid names are ignored.

## `config.toml` Reference

`hyprgreet` loads `/etc/hyprgreet/config.toml`, then `~/.config/hyprgreet/config.toml` (in `greetd` greeter mode, `/var/cache/hyprgreet/config.toml` published by `hyprgreet-sync`).

```toml
theme = "default"

[clock]
enabled = true
format = "%H:%M"
date_format = "%A, %d %B"

[layout]
position = "center" # center | left | right
avatar_size = 112   # 48..220 px
show_avatar = true
show_power = true
show_keyboard = true
show_session = true
show_battery = true # auto-hidden on desktops without a battery

[background]
path = ""           # optional explicit image path (otherwise auto-detected)
blur_sigma = 7      # blur radius used by hyprgreet-sync (0 = sharp)
dim_opacity = 0.72  # 0.0 (bright) .. 1.0 (solid theme bg)

[auth]
fingerprint_first = true
max_fp_tries = 3    # 1..10

[splash]
ready_layers = []   # optional custom layer-shell namespaces (auto-detects common bars/wallpapers when empty)
```

## Syncing Wallpaper, Config & Avatar (`hyprgreet-sync`)

`hyprgreet-sync` works completely standalone (no `wayle` required). It atomically publishes your `config.toml`, `theme.toml`, avatar (`~/.face`), blurred wallpaper, and Hyprland keyboard layouts into `/var/cache/hyprgreet/` so the `greetd` login screen matches your desktop:

```sh
hyprgreet-sync [avatar_path] [wallpaper_path]
```

Wallpaper auto-detection order:
1. Explicit CLI argument (`wallpaper_path`)
2. `[background] path` in `~/.config/hyprgreet/config.toml`
3. `wayle` (if installed)
4. `awww` / `swww`
5. `hyprpaper` (active output via `hyprctl` or `~/.config/hypr/hyprpaper.conf`)
6. First image in `~/.config/hypr/wallpaper/`

Blur radius reads `[background] blur_sigma` from `config.toml` (set `blur_sigma = 0` for an unblurred wallpaper).

## Custom Theme Folder Layout

Run `hyprgreet theme new <name>` to scaffold a theme under `~/.config/hyprgreet/themes/<name>/`:

```text
<theme-name>/
├── theme.toml          # Font family and 10-color palette
├── style.css           # GTK4 CSS stylesheet using @hg_* color variables
└── icons/
    ├── fingerprint.svg # Fingerprint sensor glyph (tinted via currentColor)
    └── check.svg       # Verification success glyph (tinted via currentColor)
```

- Every file must be a regular file of at most **256 KiB**.
- Any file omitted from a higher-priority theme directory falls back cleanly to lower-priority directories (for example, you can override only `theme.toml` or only `style.css` without copying `icons/`).
- Icons using `stroke="currentColor"` (or `fill="currentColor"`) are automatically tinted at runtime using the active palette (`blue` for idle/scanning, `green` for success, `red` for error).

### `theme.toml` Format

Both `[styling.palette]` (wayle-compatible) and `[palette]` sections are accepted, as are `[general] font-sans` and `[theme] font`:

```toml
[general]
font-sans = "JetBrainsMono Nerd Font"

[styling.palette]
bg = "#1a1b26"
surface = "#24283b"
elevated = "#292e42"
fg = "#c0caf5"
fg-muted = "#7aa2f7"
primary = "#bb9af7"
red = "#f7768e"
yellow = "#e0af68"
green = "#9ece6a"
blue = "#7aa2f7"
```

Colors must be `#RRGGBB` or `#RRGGBBAA` hex values; invalid values fall back to the built-in defaults.

## Resolution Order

For `style.css` and `icons/*.svg`, the **first** matching file wins. For `theme.toml`, files are layered from **lowest to highest** priority so partial overrides merge cleanly.

Active theme name priority: `HYPRGREET_THEME` env var → `theme` in `config.toml` → `default`.

### Lock & Preview Mode (unrestricted)

1. `$XDG_CONFIG_HOME/hyprgreet/themes/<name>`
2. `/etc/hyprgreet/themes/<name>`
3. `/usr/share/hyprgreet/themes/<name>`
4. `./themes/<name>`
5. `$XDG_CONFIG_HOME/hyprgreet`
6. `/etc/hyprgreet`
7. `/usr/share/hyprgreet/themes/default`
8. `./themes/default`

### Greeter Mode (restricted)

In `greetd` greeter mode, only administrator-controlled paths are searched for CSS/SVG:

1. `/etc/hyprgreet/themes/<name>`
2. `/usr/share/hyprgreet/themes/<name>`
3. `/etc/hyprgreet`
4. `/usr/share/hyprgreet/themes/default`

## Palette CSS Variables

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
| `.avatar-ring` / `.state-success` / `.state-error` | Outer circular frame around the user avatar |
| `.avatar-clip` | Circular clipping container for the avatar image |
| `.avatar-fallback` | Initials badge shown when no avatar image is available |
| `.username-label` / `.user-pill` | Username label or multi-user selector button |

### Authentication Controls & Status

| Selector | Element / State |
| --- | --- |
| `.fp-badge` / `.state-scanning` / `.state-success` / `.state-error` | Circular container around the fingerprint / check icon (`56×56`) |
| `.pw-row` / `:focus-within` / `.state-error` | Rounded container wrapping the password entry and submit button |
| `.pw-entry` / `.pw-entry.pw-revealed` / `.pw-submit` | Password input, visibility state, and submit button |
| `.status-label` / `.state-success` / `.state-error` / `.state-warn` | Feedback line below the auth input |
| `.method-switcher` / `.method-thumb` / `.method-btn` | Sliding pill toggle between Fingerprint and Password |

### Bottom Bar, Popovers & Splash

| Selector | Element / State |
| --- | --- |
| `.bottom-bar` / `.bar-pill` / `.bar-pill.danger-armed` | Bottom action bar, pills, and armed power confirmation state |
| `popover.session-popover > contents` / `.inline-menu` / `.session-item` | Dropdown menus for sessions and keyboard layouts |
| `window.hyprgreet-splash` / `.splash-curtain` / `.splash-bar-frame` / `.splash-seg` | Post-login splash overlay and segmented progress bar |
