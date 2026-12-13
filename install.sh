#!/usr/bin/env bash
set -euo pipefail

if [ "$EUID" -ne 0 ]; then
    exec sudo "$0" "$@"
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TARGET_USER="${SUDO_USER:-}"
BIN="$SCRIPT_DIR/target/release/hyprgreet"
if [ ! -f "$BIN" ] && [ -f "$SCRIPT_DIR/hyprgreet" ]; then
    BIN="$SCRIPT_DIR/hyprgreet"
fi

if [ ! -f "$BIN" ] || [ -L "$BIN" ] || [ ! -x "$BIN" ]; then
    echo "Release binary not found at $BIN — run 'cargo build --release' first." >&2
    exit 1
fi

if [ -z "$TARGET_USER" ] || ! [[ "$TARGET_USER" =~ ^[a-z_][a-z0-9_-]*$ ]] || ! id -u "$TARGET_USER" >/dev/null 2>&1; then
    echo "Invalid or missing TARGET_USER ('$TARGET_USER'); run via sudo from your user account." >&2
    exit 1
fi

install -Dm755 -o root -g root "$BIN" /usr/local/bin/hyprgreet
install -Dm755 -o root -g root "$SCRIPT_DIR/scripts/hyprgreet-sync" /usr/local/bin/hyprgreet-sync
install -Dm755 -o root -g root "$SCRIPT_DIR/scripts/hyprgreet-launcher" /usr/lib/hyprgreet/hyprgreet-launcher
install -Dm755 -o root -g root "$SCRIPT_DIR/scripts/session-wrapper" /usr/lib/hyprgreet/session-wrapper
install -Dm755 -o root -g root "$SCRIPT_DIR/scripts/boot-lock" /usr/lib/hyprgreet/boot-lock
install -Dm755 -o root -g root "$SCRIPT_DIR/scripts/initial-hyprland" /usr/lib/hyprgreet/initial-hyprland
install -Dm755 -o root -g root "$SCRIPT_DIR/scripts/check-password-only" /usr/lib/hyprgreet/check-password-only
install -Dm644 -o root -g root "$SCRIPT_DIR/system/greetd-hyprland.lua" /usr/lib/hyprgreet/greetd-hyprland.lua

# External theme assets (all themes/* presets; configure via `hyprgreet init` / `hyprgreet theme set <name>`)
install -d -m 0755 -o root -g root /usr/share/hyprgreet/themes
for theme_dir in "$SCRIPT_DIR"/themes/*/; do
    [ -d "$theme_dir" ] || continue
    theme_name="$(basename "$theme_dir")"
    install -d -m 0755 -o root -g root "/usr/share/hyprgreet/themes/$theme_name"
    while IFS= read -r -d '' rel; do
        src="$theme_dir$rel"
        dst="/usr/share/hyprgreet/themes/$theme_name/$rel"
        if [ -d "$src" ]; then
            install -d -m 0755 -o root -g root "$dst"
        elif [ -f "$src" ] && [ ! -L "$src" ]; then
            install -Dm644 -o root -g root "$src" "$dst"
        fi
    done < <(cd "$theme_dir" && find . -mindepth 1 -printf '%P\0')
done

# Runtime directory (/run/hyprgreet) and greeter-only state directory (/var/lib/hyprgreet)
install -Dm644 -o root -g root "$SCRIPT_DIR/system/tmpfiles-hyprgreet.conf" /etc/tmpfiles.d/hyprgreet.conf
systemd-tmpfiles --create /etc/tmpfiles.d/hyprgreet.conf
install -d -m 0750 -o greeter -g greeter /var/lib/hyprgreet

# Read-only synced theme/wallpaper/avatar cache (owned by target user, readable by greeter).
# Root never modifies files inside this directory to prevent symlink redirection.
install -d -m 0755 -o "$TARGET_USER" -g greeter /var/cache/hyprgreet

# PAM configs (root-owned, preserve one-time backup of /etc/pam.d/greetd)
install -Dm644 -o root -g root "$SCRIPT_DIR/pam/hyprgreet-lock" /etc/pam.d/hyprgreet-lock
if [ -f /etc/pam.d/greetd ] && [ ! -f /etc/pam.d/greetd.hyprgreet.bak ]; then
    install -m 0644 -o root -g root /etc/pam.d/greetd /etc/pam.d/greetd.hyprgreet.bak
fi
install -Dm644 -o root -g root "$SCRIPT_DIR/pam/greetd" /etc/pam.d/greetd

# greetd config MUST stay root:root (never writable by unprivileged greeter account!)
install -d -m 0755 -o root -g root /etc/greetd
chown root:root /etc/greetd
if [ -f /etc/greetd/config.toml ] && [ ! -f /etc/greetd/config.toml.hyprgreet.bak ]; then
    install -m 0644 -o root -g root /etc/greetd/config.toml /etc/greetd/config.toml.hyprgreet.bak
fi

TMP_GREETD=$(mktemp /etc/greetd/.config.toml.XXXXXX)
cat <<EOF > "$TMP_GREETD"
[terminal]
vt = 1

[default_session]
command = "/usr/lib/hyprgreet/hyprgreet-launcher"
user = "greeter"

[initial_session]
command = "/usr/lib/hyprgreet/initial-hyprland"
user = "${TARGET_USER}"
EOF
chown root:root "$TMP_GREETD"
chmod 0644 "$TMP_GREETD"
mv -f "$TMP_GREETD" /etc/greetd/config.toml

# Plymouth theme (if plymouth is installed)
if [ -d /usr/share/plymouth/themes ]; then
    rm -rf /usr/share/plymouth/themes/hyprgreet
    install -d -m 0755 -o root -g root /usr/share/plymouth/themes/hyprgreet
    for f in "$SCRIPT_DIR"/plymouth/hyprgreet/*; do
        install -Dm644 -o root -g root "$f" "/usr/share/plymouth/themes/hyprgreet/$(basename "$f")"
    done
fi

echo "hyprgreet installed successfully."
echo "Run 'hyprgreet init' to create ~/.config/hyprgreet/config.toml and 'hyprgreet-sync' to sync your theme & wallpaper."
