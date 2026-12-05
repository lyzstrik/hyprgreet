#!/usr/bin/env python3
"""Generates smooth SVG-rendered LUKS padlock/box sprites + a crisp horizontal pixel-art loading bar."""

import struct
import subprocess
import tempfile
import zlib
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "plymouth" / "hyprgreet"

TRANSPARENT = (0, 0, 0, 0)
SURFACE = (40, 44, 52, 255)      # #282c34
BORDER_DIM = (72, 82, 98, 255)
SEG_DIM = (34, 38, 46, 255)
BLUE = (108, 156, 230, 255)      # #6c9ce6
BLUE_HI = (156, 192, 246, 255)
BLUE_MID = (70, 104, 158, 255)
GREEN = (82, 139, 102, 255)      # #528b66
GREEN_HI = (118, 184, 141, 255)
GREEN_MID = (58, 100, 73, 255)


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


def make_pixel_bar_frame() -> None:
    # 202x22 crisp pixel-art bar frame (stepped 2px pixel corners, 12 segments inside)
    # 12 segments * 16px - 2px = 190px inner + 12px margins = 202px wide, 22px tall
    w, h = 202, 22
    px = [[TRANSPARENT for _ in range(w)] for _ in range(h)]
    for y in range(h):
        for x in range(w):
            # 2px stepped pixel corners
            if (x < 2 and y < 2) or (x < 2 and y >= h - 2) or (x >= w - 2 and y < 2) or (x >= w - 2 and y >= h - 2):
                continue
            if x < 2 or x >= w - 2 or y < 2 or y >= h - 2 or (x in (2, 3, w - 4, w - 3) and y in (2, 3, h - 4, h - 3)):
                px[y][x] = BORDER_DIM
            else:
                px[y][x] = SURFACE
    write_png(OUT / "bar-frame.png", w, h, px)


def make_pixel_segment(path: Path, main_col: tuple[int, int, int, int], hi_col: tuple[int, int, int, int]) -> None:
    # 14x10 crisp chunky pixel segment with 2px top highlight strip
    w, h = 14, 10
    px = [[main_col for _ in range(w)] for _ in range(h)]
    for y in range(2):
        for x in range(w):
            px[y][x] = hi_col
    write_png(path, w, h, px)


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    for f in OUT.glob("*.png"):
        f.unlink()

    # 1. Smooth minimal vector padlocks (same style as original preview!)
    render_svg(
        """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">
          <rect x="14" y="28" width="36" height="26" rx="7" fill="#282c34" stroke="#6c9ce6" stroke-width="2.5"/>
          <path d="M22 28 V20 A10 10 0 0 1 42 20 V28" fill="none" stroke="#6c9ce6" stroke-width="2.5" stroke-linecap="round"/>
          <circle cx="32" cy="40" r="3" fill="#d1d5db"/>
          <rect x="30.8" y="42" width="2.4" height="6" rx="1.2" fill="#d1d5db"/>
        </svg>""",
        64, 64, OUT / "lock-idle.png",
    )

    render_svg(
        """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">
          <rect x="14" y="28" width="36" height="26" rx="7" fill="#282c34" stroke="#d97377" stroke-width="2.5"/>
          <path d="M22 28 V20 A10 10 0 0 1 42 20 V28" fill="none" stroke="#d97377" stroke-width="2.5" stroke-linecap="round"/>
          <rect x="30.6" y="34.5" width="2.8" height="8.5" rx="1.4" fill="#d97377"/>
          <circle cx="32" cy="47.2" r="1.7" fill="#d97377"/>
        </svg>""",
        64, 64, OUT / "lock-err.png",
    )

    render_svg(
        """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64">
          <rect x="14" y="28" width="36" height="26" rx="7" fill="#282c34" stroke="#528b66" stroke-width="2.5"/>
          <path d="M42 28 V18 A10 10 0 0 0 22 18" fill="none" stroke="#528b66" stroke-width="2.5" stroke-linecap="round"/>
          <path d="M25.5 41.2 L30.2 45.8 L39.2 36.8" fill="none" stroke="#528b66" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/>
        </svg>""",
        64, 64, OUT / "lock-ok.png",
    )

    # 2. Smooth rounded input boxes & round bullet (exact original clean style)
    render_svg(
        """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 44" width="320" height="44">
          <rect x="1" y="1" width="318" height="42" rx="11" fill="#282c34" stroke="#6c9ce6" stroke-opacity="0.5" stroke-width="1.5"/>
        </svg>""",
        320, 44, OUT / "box-idle.png",
    )

    render_svg(
        """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 44" width="320" height="44">
          <rect x="1" y="1" width="318" height="42" rx="11" fill="#282c34" stroke="#d97377" stroke-opacity="0.85" stroke-width="1.8"/>
        </svg>""",
        320, 44, OUT / "box-err.png",
    )

    render_svg(
        """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="10" height="10">
          <circle cx="5" cy="5" r="4" fill="#6c9ce6"/>
        </svg>""",
        10, 10, OUT / "dot.png",
    )

    # 3. Simple horizontal pixel-art loading bar sprites
    make_pixel_bar_frame()
    make_pixel_segment(OUT / "seg-blue.png", BLUE, BLUE_HI)
    make_pixel_segment(OUT / "seg-blue-mid.png", BLUE_MID, BLUE)
    make_pixel_segment(OUT / "seg-green.png", GREEN, GREEN_HI)
    make_pixel_segment(OUT / "seg-green-mid.png", GREEN_MID, GREEN)
    make_pixel_segment(OUT / "seg-dim.png", SEG_DIM, SEG_DIM)

    print("Generated smooth LUKS + pixel-art bar assets in", OUT)


if __name__ == "__main__":
    main()
