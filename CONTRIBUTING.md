# Contributing

Contributions, bug fixes, packaging improvements, and community themes are welcome.

## Development Workflow

### Prerequisites

Install Rust (`cargo`, `rustfmt`, `clippy`) and the native libraries linked by `build.rs`:

- **Arch Linux**: `sudo pacman -S rust gtk4 gtk4-layer-shell dbus pam pkgconf`
- **Fedora**: `sudo dnf install rust cargo gtk4-devel gtk4-layer-shell-devel dbus-devel pam-devel pkgconf-pkg-config`

### Build, Lint & Test

```sh
cargo fmt -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

### Visual Preview (Safe, Non-Locking)

Test UI and CSS changes safely inside your running desktop session without locking the screen:

```sh
cargo run -- --preview          # Preview greeter/lockscreen UI
cargo run -- --splash-preview   # Preview post-login welcome curtain
```

### Shell & Asset Validation

```sh
sh -n scripts/boot-lock scripts/check-password-only scripts/hyprgreet-launcher scripts/initial-hyprland scripts/session-wrapper
bash -n install.sh scripts/hyprgreet-sync scripts/setup-plymouth.sh
shellcheck -S error install.sh scripts/hyprgreet-sync scripts/setup-plymouth.sh scripts/boot-lock scripts/check-password-only scripts/hyprgreet-launcher scripts/initial-hyprland scripts/session-wrapper
```

## Creating a Custom Theme

Themes live as self-contained directories under `themes/<name>/` (or locally in `~/.config/hyprgreet/themes/<name>/`):

```text
themes/<name>/
├── theme.toml          # Palette tokens ([styling.palette]) and font ([general])
├── style.css           # GTK4 stylesheet using @hg_* palette variables
└── icons/
    ├── fingerprint.svg # Optional custom fingerprint icon
    └── check.svg       # Optional custom success checkmark icon
```

1. Copy [`themes/default/`](themes/default/) to `themes/<name>/` (or `~/.config/hyprgreet/themes/<name>/`).
2. Edit `theme.toml` and `style.css` using the injected palette variables (`@hg_bg`, `@hg_surface`, `@hg_elevated`, `@hg_fg`, `@hg_fg_muted`, `@hg_primary`, `@hg_blue`, `@hg_green`, `@hg_red`, `@hg_yellow`).
3. Preview your theme with `HYPRGREET_THEME=<name> cargo run -- --preview`.
4. Ensure all SVG icons are valid XML and contain no embedded personal data or scripts.
5. Submit a PR adding `themes/<name>/` or open a **Theme Submission** issue with a preview screenshot.

## Submitting a Pull Request

- Keep commits focused and verify CI passes (`Build, Lint & Test` and `Scripts & Assets Lint`).
- Never hardcode personal usernames, hostnames, or local paths in code, themes, or scripts.
