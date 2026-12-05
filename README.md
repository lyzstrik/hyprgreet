# hyprgreet

Unified minimal GTK4 Wayland greeter (`greetd`) and lockscreen (`ext-session-lock-v1`) in Rust, with Windows-Hello-style fingerprint-first authentication, automatic `wayle` palette sync, and a matching Plymouth LUKS boot theme.

## Features

- **One app for Login & Lock**: `hyprgreet --greeter` (under `greetd` + `cage`) and `hyprgreet --lock` (via `gtk4-session-lock` / `ext-session-lock-v1`) share the exact same layout, circular profile avatar, blurred wallpaper, and theme palette.
- **Fingerprint-first with instant Password switch**: fingerprint verification starts immediately by default; pressing any printable key or clicking **Password** switches instantaneously without waiting for a 10-second PAM timeout.
- **Live `wayle` theme sync**: reads `~/.config/wayle/config.toml` (or `/var/cache/hyprgreet/theme.toml`) via `hyprgreet-sync`.
- **Multi-session selector**: discovers `/usr/share/wayland-sessions` & `/usr/share/xsessions` (defaulting to `Hyprland (uwsm-managed)` and remembering your last choice).
- **Matching Plymouth LUKS theme**: minimal dark `#1e1f22` / `#6c9ce6` graphical LUKS passphrase prompt with zero TTY flash.

## Build & Install

```sh
cargo build --release
sudo ./install.sh
hyprgreet-sync
```

## Modes

```sh
hyprgreet --greeter   # greetd greeter (default when GREETD_SOCK is set)
hyprgreet --lock      # Wayland session lockscreen
hyprgreet --preview   # Non-locking preview window for visual testing
```
