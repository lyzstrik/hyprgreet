#!/usr/bin/env python3
"""Generates smooth vector LUKS assets + 16-frame horizontal pixel-art throbber for Plymouth two-step."""

import shutil
import struct
import subprocess
import tempfile
import zlib
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "plymouth" / "hyprgreet"
SPINNER_DIR = Path("/usr/share/plymouth/themes/spinner")

TRANSPARENT = (0, 0, 0, 0)
SURFACE = (40, 44, 52, 255)      # #282c34
BORDER_DIM = (72, 82, 98, 255)
SEG_DIM = (34, 38, 46, 255)
BLUE = (108, 156, 230, 255)      # #6c9ce6
BLUE_HI = (156, 192, 246, 255)
BLUE_MID = (70, 104, 158, 255)


def write_png(path: Path, width: int, height: int, pixels: list[list[tuple[int, int, int, int]]]) -> None:
    raw = bytearray()
    for y in range(height):
        raw.append(0)
        for x in range(width):
            raw.extend(pixels[y][x])

    def chunk(tag: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b"")
    path.write_bytes(png)


def render_svg(svg: str, w: int, h: int, out_path: Path) -> None:
    with tempfile.NamedTemporaryFile("w", suffix=".svg", delete=False) as tmp:
        tmp.write(svg)
        tmp_path = Path(tmp.name)
    try:
        subprocess.run(["rsvg-convert", "-w", str(w), "-h", str(h), str(tmp_path), "-o", str(out_path)], check=True)
    finally:
        tmp_path.unlink(missing_ok=True)


def make_throbber_frames() -> None:
    # 16 frames of a sleek horizontal 12-segment pixel-art loading bar (202x22)
    w, h = 202, 22
    seg_count = 12
    total_frames = 15

    for frame in range(total_frames):
        px = [[TRANSPARENT for _ in range(w)] for _ in range(h)]
        # Pixel-art stepped border frame
        for y in range(h):
            for x in range(w):
                if (x < 2 and y < 2) or (x < 2 and y >= h - 2) or (x >= w - 2 and y < 2) or (x >= w - 2 and y >= h - 2):
                    continue
                if x < 2 or x >= w - 2 or y < 2 or y >= h - 2 or (x in (2, 3, w - 4, w - 3) and y in (2, 3, h - 4, h - 3)):
                    px[y][x] = BORDER_DIM
                else:
                    px[y][x] = SURFACE

        # 12 pixel segments (14x10 each, 2px gap, left->right smooth wave)
        pos = frame
        for i in range(seg_count):
            if i == pos or i == pos - 1:
                main_col, hi_col = BLUE, BLUE_HI
            elif i == pos - 2:
                main_col, hi_col = BLUE_MID, BLUE
            else:
                main_col, hi_col = SEG_DIM, SEG_DIM

            sx = 6 + i * 16
            sy = 6
            for dy in range(10):
                col = hi_col if dy < 2 else main_col
                for dx in range(14):
                    px[sy + dy][sx + dx] = col

        write_png(OUT / f"throbber-{frame + 1:04d}.png", w, h, px)


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    for f in OUT.glob("*.png"):
        f.unlink()
    (OUT / "hyprgreet.script").unlink(missing_ok=True)

    # Smooth vector lock icon (38x38 matches two-step dialog proportions)
    render_svg(
        """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40" width="40" height="40">
          <rect x="8" y="18" width="24" height="17" rx="4.5" fill="#282c34" stroke="#6c9ce6" stroke-width="2.2"/>
          <path d="M13.5 18 V12.5 A6.5 6.5 0 0 1 26.5 12.5 V18" fill="none" stroke="#6c9ce6" stroke-width="2.2" stroke-linecap="round"/>
          <circle cx="20" cy="25.5" r="2" fill="#d1d5db"/>
          <rect x="19.1" y="27" width="1.8" height="4" rx="0.9" fill="#d1d5db"/>
        </svg>""",
        40, 40, OUT / "lock.png",
    )

    # Smooth rounded password input box
    render_svg(
        """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 40" width="320" height="40">
          <rect x="1" y="1" width="318" height="38" rx="10" fill="#282c34" stroke="#6c9ce6" stroke-opacity="0.55" stroke-width="1.5"/>
        </svg>""",
        320, 40, OUT / "entry.png",
    )

    # Smooth round blue bullet
    render_svg(
        """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="10" height="10">
          <circle cx="5" cy="5" r="4" fill="#6c9ce6"/>
        </svg>""",
        10, 10, OUT / "bullet.png",
    )

    # Clean keyboard icon next to live US/FR keymap indicator
    render_svg(
        """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 36 36" width="36" height="36">
          <rect x="4" y="10" width="28" height="16" rx="3.5" fill="#282c34" stroke="#8b92a5" stroke-width="1.8"/>
          <rect x="8" y="14" width="3" height="2.5" rx="0.6" fill="#8b92a5"/>
          <rect x="13" y="14" width="3" height="2.5" rx="0.6" fill="#8b92a5"/>
          <rect x="18" y="14" width="3" height="2.5" rx="0.6" fill="#8b92a5"/>
          <rect x="23" y="14" width="5" height="2.5" rx="0.6" fill="#8b92a5"/>
          <rect x="8" y="19" width="4" height="2.5" rx="0.6" fill="#8b92a5"/>
          <rect x="14" y="19" width="8" height="2.5" rx="0.6" fill="#8b92a5"/>
          <rect x="24" y="19" width="4" height="2.5" rx="0.6" fill="#8b92a5"/>
        </svg>""",
        36, 36, OUT / "keyboard.png",
    )

    # Clean amber Caps Lock icon
    render_svg(
        """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 36 36" width="36" height="36">
          <rect x="4" y="4" width="28" height="28" rx="6" fill="#282c34" stroke="#d9ad6c" stroke-width="1.8"/>
          <path d="M18 10 L25 18 H21 V22 H15 V18 H11 Z" fill="#d9ad6c"/>
          <rect x="15" y="24.5" width="6" height="2.2" rx="1" fill="#d9ad6c"/>
        </svg>""",
        36, 36, OUT / "capslock.png",
    )

    # Copy official Plymouth keymap-render.png atlas so live US / FR badges work natively!
    keymap_src = SPINNER_DIR / "keymap-render.png"
    if keymap_src.is_file():
        shutil.copy2(keymap_src, OUT / "keymap-render.png")

    # Generate 15-frame horizontal pixel-art loading bar throbber
    make_throbber_frames()
    print("Generated Plymouth two-step theme assets in", OUT)


if __name__ == "__main__":
    main()
