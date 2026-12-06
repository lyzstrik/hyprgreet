<div align="center">

# hyprgreet

**Unified minimal GTK4 Wayland greeter (`greetd`) and lockscreen (`ext-session-lock-v1`) in Rust**
with fingerprint-first authentication (`fprintd`), external CSS theming, `wayle` palette sync, and a matching Plymouth LUKS boot splash.

[![CI](https://github.com/lyzstrik/hyprgreet/actions/workflows/ci.yml/badge.svg)](https://github.com/lyzstrik/hyprgreet/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-green)](LICENSE)
[![Stack](https://img.shields.io/badge/Rust-GTK4-orange)](Cargo.toml)
[![Protocol](https://img.shields.io/badge/Wayland-ext--session--lock--v1-blue)](https://wayland.app/protocols/ext-session-lock-v1)

[Highlights](#highlights) • [Architecture](#architecture) • [Custom Theming](#custom-theming) • [Quick Install](#quick-install) • [Project Layout](#project-layout)

</div>

---

<p align="center">
  <img src="assets/preview.svg" alt="hyprgreet minimal GTK4 Wayland greeter and lockscreen preview" width="760">
</p>

---

## Highlights

- **Single Binary for Login, Lock & Splash** — Identical layout, clock, circular avatar, blurred wallpaper, and palette across `--greeter`, `--lock`, and `--splash`.
- **Fingerprint-First with Instant Password Switch** — Starts `fprintd` verification immediately on open; pressing any printable key or clicking **Password** cancels biometric capture instantly with zero PAM timeout wait.
- **Native Wayland Session Lock** — Uses `ext-session-lock-v1` via `gtk4-layer-shell` so every output stays locked cleanly until authenticated.
- **External GTK4 CSS & Palette Theming** — Customize styles, colors, fonts, and SVG icons via `themes/<name>/` or `~/.config/hyprgreet/`, plus automatic `wayle` sync via `hyprgreet-sync`.
- **Multi-Session & Keyboard Controls** — Auto-discovers `/usr/share/wayland-sessions` and `/usr/share/xsessions` (defaulting to `Hyprland (uwsm-managed)` and remembering your last session), with a keyboard layout badge and double-click-armed power controls.
- **Zero-Flash Boot to Desktop** — Optional matching `#1e1f22` / `#6c9ce6` Plymouth LUKS passphrase theme (`plymouth/hyprgreet/`) pairs with `--splash` for a seamless graphical handoff.

---

## Architecture

One Rust binary handles every phase of the boot and session lifecycle:

| Mode | Trigger | Role |
|---|---|---|
| `hyprgreet --greeter` | `greetd` (`GREETD_SOCK` set) | Unprivileged Wayland greeter authenticating via `/etc/pam.d/greetd` (`pam_exec` bypasses `pam_fprintd.so` on instant password switch). |
| `hyprgreet --lock` | Idle daemon / keybind (`Super+L`) | Locks all outputs with `ext-session-lock-v1`; verifies fingerprints directly over `fprintd` D-Bus and passwords via `/etc/pam.d/hyprgreet-lock`. |
| `hyprgreet --splash` | Post-login session startup | Brief full-screen welcome curtain that fades out smoothly once the desktop is ready (`--splash-preview` for testing). |
| `hyprgreet --preview` | Manual CLI | Non-locking window inside your active session for safe UI and theme development. |
| **Plymouth LUKS** | Initramfs boot (`plymouth/hyprgreet/`) | Matching minimal dark LUKS passphrase prompt and segmented progress bar before `greetd` starts. |

---

## Custom Theming

Themes are self-contained folders loaded at runtime (no rebuild required):

```text
themes/<name>/
├── theme.toml          # Font ([general]) and color tokens ([styling.palette])
├── style.css           # GTK4 CSS referencing @hg_* palette variables
└── icons/
    ├── fingerprint.svg # Fingerprint badge vector icon
    └── check.svg       # Authentication success vector icon
```

### Palette Variables

`theme.toml` (or your synced `wayle` palette) injects GTK4 color variables directly into `style.css`:

`@hg_bg` • `@hg_surface` • `@hg_elevated` • `@hg_fg` • `@hg_fg_muted` • `@hg_primary` • `@hg_blue` • `@hg_green` • `@hg_red` • `@hg_yellow`

### Override & Preview

1. Copy [`themes/default/`](themes/default/) to `~/.config/hyprgreet/` (default user override) or `~/.config/hyprgreet/themes/<name>/`.
2. Edit `theme.toml`, `style.css`, or `icons/*.svg`.
3. Preview safely without locking your session:

```sh
HYPRGREET_THEME=<name> hyprgreet --preview
```

### Automatic `wayle` Sync

Run `hyprgreet-sync` (or trigger it from your wallpaper/theme hook) to mirror `~/.config/wayle/config.toml`, `~/.face`, and a pre-blurred wallpaper into `/var/cache/hyprgreet/` so both `--greeter` and `--lock` stay in sync with your desktop.

---

## Quick Install

### Prerequisites

Install Rust (`cargo`), `gtk4`, `gtk4-layer-shell`, `dbus`, `pam`, and `greetd` (plus `fprintd` for fingerprint support):

```sh
# Arch Linux
sudo pacman -S rust gtk4 gtk4-layer-shell dbus pam pkgconf greetd
```

### Build & Install

```sh
git clone https://github.com/lyzstrik/hyprgreet.git
cd hyprgreet
cargo build --release
sudo ./install.sh
hyprgreet-sync
```

`install.sh` installs `hyprgreet` and `hyprgreet-sync` into `/usr/local/bin/`, helper scripts into `/usr/lib/hyprgreet/`, PAM configs into `/etc/pam.d/` (preserving one-time `.hyprgreet.bak` backups), and `greetd` config into `/etc/greetd/config.toml`.

### Optional: Matching Plymouth LUKS Theme

```sh
sudo ./scripts/setup-plymouth.sh
```

### Test Without Locking

```sh
hyprgreet --preview
hyprgreet --splash-preview
```

---

## Project Layout

| Path | Purpose |
|---|---|
| [`src/`](src/) | Rust GTK4 UI, `greetd` IPC, `ext-session-lock-v1`, `fprintd` D-Bus, PAM auth, theme loader, and splash overlay |
| [`themes/default/`](themes/default/) | Default external GTK4 theme (`theme.toml`, `style.css`, `icons/*.svg`) |
| [`scripts/`](scripts/) | `hyprgreet-sync`, greeter/session launchers, PAM password-only helper, and Plymouth setup/asset generator |
| [`plymouth/hyprgreet/`](plymouth/hyprgreet/) | Matching dark minimal Plymouth LUKS boot splash theme |
| [`pam/`](pam/) | PAM stacks for `greetd` (fingerprint + instant password switch) and `hyprgreet-lock` (password-only) |
| [`system/`](system/) | `greetd` config, compositor launcher config, and `systemd-tmpfiles` rule for `/var/cache/hyprgreet` |
| [`install.sh`](install.sh) | Root installer with automatic one-time backups of existing `/etc/pam.d/greetd` and `/etc/greetd/config.toml` |
| [`llms.txt`](llms.txt) | Concise machine-readable project index for AI search and coding agents |

---

## Credits

- [GTK4](https://gtk.org/) and [gtk4-rs](https://gtk-rs.org/)
- [gtk4-layer-shell](https://github.com/wmww/gtk4-layer-shell) (`ext-session-lock-v1`)
- [greetd](https://sr.ht/~kennylevinsen/greetd/) and [Hyprland](https://hyprland.org/)
- [fprintd](https://fprint.freedesktop.org/)

## License

MIT — see [`LICENSE`](LICENSE).
