<div align="center">

# hyprgreet

Minimal GTK4 Wayland greeter (`greetd`) and lockscreen (`ext-session-lock-v1`) in Rust — fingerprint-first, themeable, zero-flash boot.

[![CI](https://github.com/lyzstrik/hyprgreet/actions/workflows/ci.yml/badge.svg)](https://github.com/lyzstrik/hyprgreet/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/lyzstrik/hyprgreet?color=528b66)](https://github.com/lyzstrik/hyprgreet/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-528b66)](LICENSE)

<img src="assets/demo.gif" alt="hyprgreet demo" width="760">

</div>

## Install

```sh
sudo pacman -S rust gtk4 gtk4-layer-shell pam pkgconf greetd
git clone https://github.com/lyzstrik/hyprgreet.git && cd hyprgreet
cargo build --release && sudo ./install.sh
hyprgreet init && hyprgreet-sync
```

Arch AUR: [`packaging/aur/PKGBUILD`](packaging/aur/PKGBUILD) · Plymouth LUKS splash: `sudo ./scripts/setup-plymouth.sh` · Uninstall: `sudo ./uninstall.sh`

## Themes & Config

Built-in presets: `default`, `catppuccin-mocha`, `rose-pine`, `gruvbox`, `tokyo-night`, `nord`.

```sh
hyprgreet theme set tokyo-night   # switch theme in ~/.config/hyprgreet/config.toml
hyprgreet theme new my-theme      # scaffold a custom theme
hyprgreet --preview               # live preview with automatic hot-reload
```

---

[Website](https://lyzstrik.github.io/hyprgreet/) • [`THEMING.md`](THEMING.md) • [`CHANGELOG.md`](CHANGELOG.md) • [`SECURITY.md`](SECURITY.md) • [`CONTRIBUTING.md`](CONTRIBUTING.md) • MIT [`LICENSE`](LICENSE)
