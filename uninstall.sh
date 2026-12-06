#!/usr/bin/env bash
set -euo pipefail

if [ "$EUID" -ne 0 ]; then
    exec sudo "$0" "$@"
fi

remove_path() {
    local target="$1"
    if [ -e "$target" ] || [ -L "$target" ]; then
        rm -rf -- "$target"
        echo "Removed $target"
    else
        echo "Not present, skipping: $target"
    fi
}

restore_backup() {
    local bak="$1"
    local dest="$2"
    if [ -L "$bak" ]; then
        echo "Warning: $bak is a symlink; refusing to restore $dest" >&2
        return 0
    fi
    if [ -f "$bak" ] && [ ! -L "$bak" ]; then
        local dest_dir tmp
        dest_dir="$(dirname "$dest")"
        install -d -m 0755 -o root -g root "$dest_dir"
        tmp="$(mktemp "${dest}.restore.XXXXXX")"
        install -m 0644 -o root -g root "$bak" "$tmp"
        mv -f "$tmp" "$dest"
        rm -f "$bak"
        echo "Restored $dest from $bak (root:root, 0644)"
    else
        echo "No backup found at $bak — leaving $dest unchanged"
    fi
}

echo "Uninstalling hyprgreet..."

# Restore original greetd / PAM configs BEFORE removing helper scripts so greetd is never left
# pointing at deleted binaries or PAM exec helpers.
restore_backup /etc/pam.d/greetd.hyprgreet.bak /etc/pam.d/greetd
restore_backup /etc/greetd/config.toml.hyprgreet.bak /etc/greetd/config.toml

STILL_REFERENCED=0
for cfg in /etc/greetd/config.toml /etc/pam.d/greetd; do
    if [ -f "$cfg" ] && grep -q "/usr/lib/hyprgreet" "$cfg"; then
        echo "Error: $cfg still references /usr/lib/hyprgreet (no .hyprgreet.bak was found)." >&2
        STILL_REFERENCED=1
    fi
done

if [ "$STILL_REFERENCED" -ne 0 ]; then
    echo "Refusing to delete /usr/lib/hyprgreet or /usr/local/bin/hyprgreet to avoid breaking login." >&2
    echo "Update /etc/greetd/config.toml and /etc/pam.d/greetd first, then re-run uninstall.sh." >&2
    exit 1
fi

remove_path /usr/local/bin/hyprgreet
remove_path /usr/local/bin/hyprgreet-sync
remove_path /usr/lib/hyprgreet
remove_path /usr/share/hyprgreet
remove_path /etc/tmpfiles.d/hyprgreet.conf
remove_path /etc/pam.d/hyprgreet-lock
remove_path /usr/share/plymouth/themes/hyprgreet
remove_path /run/hyprgreet
remove_path /var/lib/hyprgreet
remove_path /var/cache/hyprgreet

echo "hyprgreet uninstalled successfully."
