# Changelog

All notable changes to this project are documented here.

## [v0.1.0] - 2026-12-05

### Added
- **Unified GTK4 Wayland Greeter & Lockscreen (`hyprgreet`)**: Single Rust binary supporting `--greeter` (`greetd`), `--lock` (`ext-session-lock-v1` via `gtk4-layer-shell`), `--splash` / `--splash-preview` (seamless post-login curtain), and `--preview` (non-locking visual testing).
- **Fingerprint-first authentication**: Starts `fprintd` verification immediately with instant switch to password on any printable keypress or segmented switcher click (`Fingerprint` / `Password`), without waiting for PAM timeouts.
- **External CSS & Palette Theming**: Themeable via `themes/<name>/` (`theme.toml`, `style.css`, `icons/*.svg`), `~/.config/hyprgreet/`, `HYPRGREET_THEME`, and automatic `wayle` palette/avatar/wallpaper sync (`hyprgreet-sync`).
- **Multi-session, User & Keyboard Controls**: Auto-discovers `/usr/share/wayland-sessions` and `/usr/share/xsessions` (remembering last session), keyboard layout indicator, and armed reboot/poweroff pills.
- **Matching Plymouth LUKS Theme**: Minimalist `#1e1f22` / `#6c9ce6` graphical LUKS passphrase prompt and animated progress bar (`plymouth/hyprgreet/` + `scripts/setup-plymouth.sh`) for a zero-TTY-flash boot-to-desktop flow.
- **System & PAM Integration**: Ready-to-install PAM stacks (`pam/greetd`, `pam/hyprgreet-lock`), `greetd` configuration (`system/`), and one-command installer (`install.sh`).
