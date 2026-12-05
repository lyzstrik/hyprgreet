#!/usr/bin/env bash
# Safely installs and enables Plymouth with the custom hyprgreet LUKS theme
# on Arch Linux (mkinitcpio + systemd-boot + Secure Boot/sbctl aware).
set -euo pipefail

if [ "$EUID" -ne 0 ]; then
    exec sudo "$0" "$@"
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
THEME_SRC="$SCRIPT_DIR/plymouth/hyprgreet"

if ! command -v plymouth-set-default-theme >/dev/null 2>&1; then
    echo "[*] Installing plymouth..."
    pacman -S --needed --noconfirm plymouth
fi

echo "[*] Installing hyprgreet Plymouth theme..."
install -d /usr/share/plymouth/themes/hyprgreet
install -Dm644 "$THEME_SRC/hyprgreet.plymouth" /usr/share/plymouth/themes/hyprgreet/hyprgreet.plymouth
install -Dm644 "$THEME_SRC/hyprgreet.script"   /usr/share/plymouth/themes/hyprgreet/hyprgreet.script
install -Dm644 "$THEME_SRC/lock.png"           /usr/share/plymouth/themes/hyprgreet/lock.png
install -Dm644 "$THEME_SRC/box.png"            /usr/share/plymouth/themes/hyprgreet/box.png
install -Dm644 "$THEME_SRC/dot.png"            /usr/share/plymouth/themes/hyprgreet/dot.png

# Back up /etc/mkinitcpio.conf once
if [ ! -f /etc/mkinitcpio.conf.hyprgreet.bak ]; then
    cp -a /etc/mkinitcpio.conf /etc/mkinitcpio.conf.hyprgreet.bak
fi

# Insert 'plymouth' before 'encrypt' (or 'sd-encrypt') in HOOKS if not already present
if ! grep -Eq '^HOOKS=.*plymouth' /etc/mkinitcpio.conf; then
    python3 - <<'PY'
from pathlib import Path
import re

p = Path("/etc/mkinitcpio.conf")
text = p.read_text(encoding="utf-8")

def patch_hooks(m):
    line = m.group(0)
    if "plymouth" in line:
        return line
    if "sd-encrypt" in line:
        return line.replace("sd-encrypt", "plymouth sd-encrypt", 1)
    if "encrypt" in line:
        return line.replace("encrypt", "plymouth encrypt", 1)
    return line.replace("filesystems", "plymouth filesystems", 1)

new_text = re.sub(r'^HOOKS=\(.*?\)$', patch_hooks, text, count=1, flags=re.M)
assert new_text != text, "Could not locate HOOKS=(...) in /etc/mkinitcpio.conf"
p.write_text(new_text, encoding="utf-8")
PY
    echo "[✓] Added plymouth hook to /etc/mkinitcpio.conf"
fi

# Configure silent boot params on primary systemd-boot entries (never touch fallback entries!)
if [ -d /boot/loader/entries ]; then
    for entry in /boot/loader/entries/*.conf; do
        [ -f "$entry" ] || continue
        case "$(basename "$entry")" in
            *fallback*) continue ;;
        esac
        if [ ! -f "${entry}.hyprgreet.bak" ]; then
            cp -a "$entry" "${entry}.hyprgreet.bak"
        fi
        python3 - "$entry" <<'PY'
import sys
from pathlib import Path

p = Path(sys.argv[1])
lines = p.read_text(encoding="utf-8").splitlines()
wanted = ["quiet", "splash", "loglevel=3", "rd.udev.log_level=3", "vt.global_cursor_default=0"]
out = []
changed = False
for line in lines:
    if line.startswith("options "):
        tokens = line.split()
        for w in wanted:
            if w not in tokens:
                tokens.append(w)
                changed = True
        out.append(" ".join(tokens))
    else:
        out.append(line)
if changed:
    p.write_text("\n".join(out) + "\n", encoding="utf-8")
    print(f"[✓] Updated boot entry: {p.name}")
else:
    print(f"[=] Boot entry already silent: {p.name}")
PY
    done
fi

echo "[*] Setting Plymouth theme and rebuilding initramfs..."
plymouth-set-default-theme -R hyprgreet

# Secure Boot verification / signing via sbctl if installed
if command -v sbctl >/dev/null 2>&1; then
    echo "[*] Checking Secure Boot signatures (sbctl)..."
    sbctl sign-all || true
    sbctl verify || true
fi

echo "[✓] Plymouth LUKS theme active and initramfs rebuilt."
