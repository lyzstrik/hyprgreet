<div align="center">

# hyprgreet

Minimal GTK4 Wayland greeter (`greetd`) and lockscreen (`ext-session-lock-v1`) in Rust — fingerprint-first, themeable, zero-flash LUKS boot.

[![CI](https://github.com/lyzstrik/hyprgreet/actions/workflows/ci.yml/badge.svg)](https://github.com/lyzstrik/hyprgreet/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/lyzstrik/hyprgreet?color=528b66)](https://github.com/lyzstrik/hyprgreet/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-528b66)](LICENSE)

<img src="assets/demo.gif" alt="hyprgreet demo" width="760">

</div>

## Overview

- **Single Rust binary** across `--greeter` (`greetd`), `--lock` (`ext-session-lock-v1` with multi-monitor hotplug & single-instance guard), `--splash`, and `--preview`.
- **Fingerprint-first auth** via pure-Rust `zbus` (`fprintd`): any keypress cancels scan immediately and switches to password with zero timeout wait, plus live `pam_faillock` countdowns, `CAPS LOCK` warning, and FIDO2/YubiKey (`pam_u2f`) support.
- **Hardened by default**: `PR_SET_DUMPABLE=0`, volatile RAM secret wiping, best-effort Linux Landlock confinement in `--greeter`, and `hyprgreet doctor` diagnostics.
- **No CSS editing required**: configure theme, clock, layout (`center`/`left`/`right`), battery pill, wallpaper dim, and auth via `~/.config/hyprgreet/config.toml` with live hot-reload in `--preview`.

## LUKS Boot & Shutdown (Plymouth)

`plymouth/hyprgreet/` bundles a matching dark LUKS theme (`#1e1f22` / `#6c9ce6`) for a zero-TTY-flash boot and clean shutdown:

| Phase | Behavior |
| --- | --- |
| **Boot (unlock)** | Graphical padlock + passphrase box (`US`/`FR` live keymap) → green unlock + pixel-art bar → hands off straight to `greetd [initial_session]` + `hyprgreet --lock` / `--splash` with no TTY flash. |
| **Shutdown / Reboot (lock)** | Switches cleanly to a closed padlock (`Locking disk...`) and pixel-art bar until poweroff/reboot. |

```sh
sudo ./scripts/setup-plymouth.sh
```

## Install

```sh
# Arch Linux — prebuilt pacman package (SLSA-attested, no AUR needed)
sudo pacman -U https://github.com/lyzstrik/hyprgreet/releases/download/v0.3.0/hyprgreet-bin-0.3.0-1-x86_64.pkg.tar.zst

# Or build from source
sudo pacman -S rust gtk4 gtk4-layer-shell pam pkgconf greetd
git clone https://github.com/lyzstrik/hyprgreet.git && cd hyprgreet
cargo build --release && sudo ./install.sh
hyprgreet init && hyprgreet-sync && hyprgreet doctor
```

- **Nix flake:** `nix profile install github:lyzstrik/hyprgreet` ([`flake.nix`](flake.nix))
- **PKGBUILDs:** [`packaging/aur/PKGBUILD`](packaging/aur/PKGBUILD) · [`packaging/aur-bin/PKGBUILD`](packaging/aur-bin/PKGBUILD)
- **Sleep / idle lock:** copy [`system/hypridle.conf`](system/hypridle.conf) to `~/.config/hypr/hypridle.conf`
- **Uninstall:** `sudo ./uninstall.sh`

## Usage & Themes

Built-in themes: `default`, `catppuccin-mocha`, `rose-pine`, `gruvbox`, `tokyo-night`, `nord`.

```sh
hyprgreet init                    # create ~/.config/hyprgreet/config.toml
hyprgreet theme list              # list available themes
hyprgreet theme set tokyo-night   # switch active theme
hyprgreet theme new my-theme      # scaffold a custom theme
hyprgreet --preview               # live preview with automatic hot-reload
hyprgreet doctor                  # verify PAM, greetd, cache & fprintd setup
```

Full `config.toml` schema, CSS selectors, and standalone wallpaper sync (`hyprpaper`, `awww`, `swww`, `wayle`): [`THEMING.md`](THEMING.md).  
PAM stacks and optional YubiKey / FIDO2 (`pam_u2f`) setup: [`pam/README.md`](pam/README.md).

---

[Website](https://lyzstrik.github.io/hyprgreet/) • [`THEMING.md`](THEMING.md) • [`CHANGELOG.md`](CHANGELOG.md) • [`SECURITY.md`](SECURITY.md) • [`CONTRIBUTING.md`](CONTRIBUTING.md) • MIT [`LICENSE`](LICENSE)
