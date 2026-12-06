<div align="center">

# hyprgreet

Minimal GTK4 Wayland greeter (`greetd`) and lockscreen (`ext-session-lock-v1`) in Rust.

[![CI](https://github.com/lyzstrik/hyprgreet/actions/workflows/ci.yml/badge.svg)](https://github.com/lyzstrik/hyprgreet/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-green)](LICENSE)
[![Rust + GTK4](https://img.shields.io/badge/Rust-GTK4-orange)](Cargo.toml)

<br>

<img src="assets/preview.svg" alt="hyprgreet preview" width="740">

</div>

## Features

- **Unified greeter, lock & splash** — single Rust binary with a consistent UI across `--greeter`, `--lock`, and `--splash`.
- **Fingerprint-first with instant password switch** — verifies immediately via `fprintd`; any keypress switches to password input with zero timeout wait.
- **Pure-Rust `zbus` & native Wayland lock** — zero D-Bus C FFI, `ext-session-lock-v1` across every output with live monitor hotplug recovery.
- **External CSS/TOML themes + `wayle` sync** — runtime-loaded palettes, fonts, and SVG icons, plus `hyprgreet-sync` for desktop parity.
- **Matching Plymouth LUKS splash & `hypridle` lock** — optional zero-flash boot theme and sleep/idle locking config.

## Install

```sh
sudo pacman -S rust gtk4 gtk4-layer-shell pam pkgconf greetd

git clone https://github.com/lyzstrik/hyprgreet.git
cd hyprgreet
cargo build --release
sudo ./install.sh
hyprgreet-sync
```

- **AUR:** [`packaging/aur/PKGBUILD`](packaging/aur/PKGBUILD)
- **Uninstall:** `sudo ./uninstall.sh` ([`uninstall.sh`](uninstall.sh))
- **Plymouth LUKS splash:** `sudo ./scripts/setup-plymouth.sh`
- **`hypridle` sleep lock:** copy [`system/hypridle.conf`](system/hypridle.conf) to `~/.config/hypr/hypridle.conf`

## Usage

| Command | Mode |
|---|---|
| `hyprgreet --greeter` | `greetd` login greeter (auto-selected when `GREETD_SOCK` is set) |
| `hyprgreet --lock` | Wayland session lockscreen via `ext-session-lock-v1` |
| `hyprgreet --splash` | Brief post-login transition curtain (`--splash-preview` to test) |
| `hyprgreet --preview` | Non-locking window inside your active session for UI/theme testing |

## Themes

Built-in themes: `default`, `catppuccin-mocha`, `rose-pine`, `gruvbox`.

```sh
HYPRGREET_THEME=catppuccin-mocha hyprgreet --preview
```

See [`THEMING.md`](THEMING.md) for palette tokens, custom overrides, and `wayle` sync.

---

[`THEMING.md`](THEMING.md) • [`SECURITY.md`](SECURITY.md) • [`CONTRIBUTING.md`](CONTRIBUTING.md) • [`CHANGELOG.md`](CHANGELOG.md) • MIT [`LICENSE`](LICENSE)
