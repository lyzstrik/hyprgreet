#!/usr/bin/env bash
set -euo pipefail

if [ "$EUID" -ne 0 ]; then
    exec sudo "$0" "$@"
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET_USER="${SUDO_USER:-lyzi}"
BIN="$SCRIPT_DIR/target/release/hyprgreet"

if [ ! -x "$BIN" ]; then
    echo "Release binary not found at $BIN — run 'cargo build --release' first." >&2
    exit 1
fi

install -Dm755 "$BIN" /usr/local/bin/hyprgreet
install -Dm755 "$SCRIPT_DIR/scripts/hyprgreet-sync" /usr/local/bin/hyprgreet-sync
install -Dm755 "$SCRIPT_DIR/scripts/hyprgreet-launcher" /usr/lib/hyprgreet/hyprgreet-launcher
install -Dm755 "$SCRIPT_DIR/scripts/check-password-only" /usr/lib/hyprgreet/check-password-only
install -Dm644 "$SCRIPT_DIR/system/greetd-hyprland.lua" /usr/lib/hyprgreet/greetd-hyprland.lua

# Runtime and shared theme/wallpaper/avatar cache
install -Dm644 "$SCRIPT_DIR/system/tmpfiles-hyprgreet.conf" /etc/tmpfiles.d/hyprgreet.conf
systemd-tmpfiles --create /etc/tmpfiles.d/hyprgreet.conf

install -d -m 0775 -o "$TARGET_USER" -g greeter /var/cache/hyprgreet
touch /var/cache/hyprgreet/last-session
chown greeter:greeter /var/cache/hyprgreet/last-session
chmod 0664 /var/cache/hyprgreet/last-session

# PAM configs (preserve one-time backup of /etc/pam.d/greetd)
install -Dm644 "$SCRIPT_DIR/pam/hyprgreet-lock" /etc/pam.d/hyprgreet-lock
if [ -f /etc/pam.d/greetd ] && [ ! -f /etc/pam.d/greetd.hyprgreet.bak ]; then
    cp -a /etc/pam.d/greetd /etc/pam.d/greetd.hyprgreet.bak
fi
install -Dm644 "$SCRIPT_DIR/pam/greetd" /etc/pam.d/greetd

# greetd config (preserve one-time backup)
if [ -f /etc/greetd/config.toml ] && [ ! -f /etc/greetd/config.toml.hyprgreet.bak ]; then
    cp -a /etc/greetd/config.toml /etc/greetd/config.toml.hyprgreet.bak
fi
install -Dm644 "$SCRIPT_DIR/system/greetd-config.toml" /etc/greetd/config.toml
chown -R greeter:greeter /etc/greetd 2>/dev/null || true

# Plymouth theme (if plymouth directory exists or after installing plymouth)
if [ -d /usr/share/plymouth/themes ]; then
    install -d /usr/share/plymouth/themes/hyprgreet
    install -Dm644 "$SCRIPT_DIR/plymouth/hyprgreet/hyprgreet.plymouth" /usr/share/plymouth/themes/hyprgreet/hyprgreet.plymouth
    install -Dm644 "$SCRIPT_DIR/plymouth/hyprgreet/hyprgreet.script" /usr/share/plymouth/themes/hyprgreet/hyprgreet.script
    install -Dm644 "$SCRIPT_DIR/plymouth/hyprgreet/lock.png" /usr/share/plymouth/themes/hyprgreet/lock.png
    install -Dm644 "$SCRIPT_DIR/plymouth/hyprgreet/box.png" /usr/share/plymouth/themes/hyprgreet/box.png
    install -Dm644 "$SCRIPT_DIR/plymouth/hyprgreet/dot.png" /usr/share/plymouth/themes/hyprgreet/dot.png
fi

echo "hyprgreet installed successfully."
