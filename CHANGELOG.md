# Changelog

All notable changes to this project are documented here.

## [v0.3.0] - 2026-12-14

### Added
- **Process & memory security hardening**: Calls `prctl(PR_SET_DUMPABLE, 0)` on startup, securely wipes password buffers in RAM (`write_volatile` + atomic fence) across PAM and `greetd`, and applies best-effort Linux **Landlock** filesystem confinement in `--greeter` mode.
- **System diagnostics (`hyprgreet doctor` / `check`)**: Verifies `config.toml`, active theme, PAM stacks, `/etc/greetd/config.toml` ownership/mode, `/var/cache/hyprgreet`, `fprintd` reachability, and `hypridle` config.
- **Laptop & lockscreen UX polish**: Live `CAPS LOCK` warning badge on password entry (`GdkDevice`), optional bottom-bar battery pill (`/sys/class/power_supply/BAT*`, `[layout] show_battery = true`, 30s refresh + hot-reload), FIDO2/YubiKey (`pam_u2f`) prompt feedback, and [`pam/README.md`](pam/README.md).
- **Wayle-independent splash readiness**: Auto-detects common Wayland bars & wallpaper daemons (`waybar`, `wayle-bar`, `quickshell`, `ags`, `hyprpanel`, `eww`, `hyprpaper`, `awww`, `swww`, etc.) and supports custom `[splash] ready_layers` in `config.toml`.
- **Prebuilt Arch `.pkg.tar.zst` releases, `aur-bin` & Nix flake**: Every GitHub Release now ships a native Arch Linux `.pkg.tar.zst` installable via `pacman -U` (no AUR account needed) with SLSA Build Provenance attestations, alongside `packaging/aur-bin/` and `flake.nix` (`packages`, `devShells`, `overlays`, `homeManagerModules`).
- **Supply-chain & GitHub security**: All GitHub Actions pinned to verified Node 24 40-char commit SHAs with least-privilege permissions, SLSA Build Provenance attestations, CodeQL (`actions` + `python`), OpenSSF Scorecard, `.github/CODEOWNERS`, and updated [`SECURITY.md`](SECURITY.md).

### Changed
- Upgraded `gtk4` dependency from `0.9` to `0.11`.

## [v0.2.0] - 2026-12-13

### Added
- **Declarative configuration (`~/.config/hyprgreet/config.toml`)**: Customize `theme`, `[clock]` (`enabled`, `format`, `date_format`), `[layout]` (`position = center|left|right`, `avatar_size`, visibility toggles `show_avatar`/`show_power`/`show_keyboard`/`show_session`), `[background]` (`path`, `blur_sigma`, `dim_opacity`), and `[auth]` (`fingerprint_first`, `max_fp_tries`) without editing CSS or recompiling.
- **CLI subcommands**: Added `hyprgreet init`, `hyprgreet theme list`, `hyprgreet theme set <name>`, `hyprgreet theme new <name>`, and `--version`.
- **Live hot-reload in `--preview` mode**: Automatically watches `config.toml`, `theme.toml`, `style.css`, and SVG icons and reloads the preview window live on save.
- **2 new built-in theme presets (6 total)**: Added `tokyo-night` and `nord` alongside `default`, `catppuccin-mocha`, `rose-pine`, and `gruvbox`, plus updated [`THEMING.md`](THEMING.md).
- **Standalone `hyprgreet-sync`**: Works with zero `wayle` dependency; syncs `config.toml`, palette, avatar, keyboard layouts, and blurred wallpaper auto-detected from `config.toml`, `wayle`, `awww`, `swww`, or `hyprpaper`.
- **Showcase demo & GitHub Pages site**: Added reproducible 15s demo (`assets/demo.mp4`, `assets/demo.gif` via `scripts/gen-demo.py`), streamlined `README.md`, and interactive GitHub Pages site (`docs/` + `.github/workflows/pages.yml` with live theme studio, `og-image.png`, JSON-LD, `sitemap.xml`, `robots.txt`, and `llms.txt`).

### Changed
- **CI & security hygiene**: Updated `serde_json` to `1.0.157` (`RUSTSEC-2026-0649` / `RUSTSEC-2026-0650`), split scheduled `cargo-audit` into `.github/workflows/audit.yml`, and added `.github/dependabot.yml` for weekly Cargo and GitHub Actions updates.

## [v0.1.0] - 2026-12-06

### Added
- **Unified GTK4 Wayland Greeter & Lockscreen (`hyprgreet`)**: Single Rust binary supporting `--greeter` (`greetd`), `--lock` (`ext-session-lock-v1` via `gtk4-layer-shell`), `--splash` / `--splash-preview` (seamless post-login curtain), and `--preview` (non-locking visual testing).
- **Fingerprint-first authentication (`zbus`)**: Pure-Rust `fprintd` client over D-Bus (zero D-Bus C FFI) with instant switch to password on any printable keypress or segmented switcher click (`Fingerprint` / `Password`), plus `pam_faillock` lockout countdown surfacing.
- **Multi-monitor hotplug & single-instance lock guard**: Dynamically attaches/detaches lock surfaces on output hotplug/unplug and prevents duplicate `hyprgreet --lock` instances.
- **External CSS & Palette Theming**: Themeable via `themes/<name>/` (`default`, `catppuccin-mocha`, `rose-pine`, `gruvbox`), `~/.config/hyprgreet/`, `HYPRGREET_THEME`, and `hyprgreet-sync`.
- **Multi-session, User & Keyboard Controls**: Auto-discovers `/usr/share/wayland-sessions` and `/usr/share/xsessions` (remembering last session), keyboard layout indicator, and armed reboot/poweroff pills.
- **Matching Plymouth LUKS Theme & Packaging**: Minimalist dark graphical LUKS passphrase prompt (`plymouth/hyprgreet/` + `scripts/setup-plymouth.sh`), `system/hypridle.conf`, PAM stacks, `install.sh`, `uninstall.sh`, Arch AUR `packaging/aur/PKGBUILD`, and GitHub Actions CI/Release workflows.
