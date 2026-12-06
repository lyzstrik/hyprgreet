# Security Policy

## Authentication & Privilege Boundary

- **Greeter mode (`--greeter`)**: Runs unprivileged as the `greeter` user inside an isolated Wayland session and delegates all credential verification and session startup to `greetd` over `GREETD_SOCK`. PAM authentication uses `/etc/pam.d/greetd`.
- **Lockscreen mode (`--lock`)**: Locks all outputs via the Wayland `ext-session-lock-v1` protocol (`gtk4-layer-shell` / `gtk4-session-lock`). Password verification runs against `/etc/pam.d/hyprgreet-lock` (password-only stack), while fingerprint verification runs directly against `fprintd` over the system D-Bus so switching between fingerprint and password is instant without blocking PAM.
- **No secret persistence**: Passwords are never logged, written to disk, or cached. The shared `/var/cache/hyprgreet` directory stores only non-sensitive visual assets (theme palette, blurred wallpaper, user avatar, and last selected session).
- **Theme & CSS isolation**: External themes (`themes/<name>/style.css`, `theme.toml`, `icons/*.svg`) are loaded as static GTK4 CSS/assets only — no arbitrary code execution.
- **PAM fallback**: Keep password authentication enabled after `pam_fprintd.so` (`max-tries=3 timeout=10`) so sensor faults or timeouts always fall back cleanly to password login.

## Reporting a Vulnerability

Please report security issues (such as lockscreen bypasses, `ext-session-lock-v1` surface leaks, PAM handling flaws, or privilege escalation in helper/install scripts) privately via [GitHub Security Advisories](https://github.com/lyzstrik/hyprgreet/security/advisories/new) or by contacting the maintainer (`lyzstrik <c.jeammot@gmail.com>`).
