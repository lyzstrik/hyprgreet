#!/usr/bin/env python3
"""Generates crisp nearest-neighbor pixel-art PNG sprites for the hyprgreet Plymouth LUKS theme."""

import struct
import zlib
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "plymouth" / "hyprgreet"

TRANSPARENT = (0, 0, 0, 0)
SURFACE = (40, 44, 52, 255)      # #282c34
SURFACE_HI = (50, 56, 68, 255)   # subtle inner highlight
FG = (209, 213, 219, 255)        # #d1d5db
BLUE = (108, 156, 230, 255)      # #6c9ce6
BLUE_HI = (158, 193, 247, 255)   # pixel glint
BLUE_MID = (70, 104, 158, 255)
DIM = (46, 52, 64, 255)
RED = (217, 115, 119, 255)       # #d97377
RED_HI = (242, 155, 158, 255)
GREEN = (82, 139, 102, 255)      # #528b66
GREEN_HI = (122, 189, 145, 255)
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


def scale_grid(grid: list[str], palette: dict[str, tuple[int, int, int, int]], scale: int) -> tuple[int, int, list[list[tuple[int, int, int, int]]]]:
    h = len(grid) * scale
    w = len(grid[0]) * scale
    out = [[TRANSPARENT for _ in range(w)] for _ in range(h)]
    for gy, row in enumerate(grid):
        for gx, ch in enumerate(row):
            col = palette.get(ch, TRANSPARENT)
            for dy in range(scale):
                for dx in range(scale):
                    out[gy * scale + dy][gx * scale + dx] = col
    return w, h, out


# 16x16 pixel-art closed padlock (scaled 4x -> 64x64)
LOCK_CLOSED_GRID = [
    "................",
    ".....BBBBBB.....",
    "....BHHHHHHB....",
    "...BH......HB...",
    "...B........B...",
    "...B........B...",
    "...B........B...",
    "..BBBBBBBBBBBB..",
    ".BSSSSSSSSSSSSB.",
    ".BSHHHHHHHHHHSB.",
    ".BS....FF....SB.",
    ".BS....FF....SB.",
    ".BS.....F....SB.",
    ".BS..........SB.",
    "..BBBBBBBBBBBB..",
    "................",
]

# 16x16 pixel-art error padlock with '!' (scaled 4x -> 64x64)
LOCK_ERR_GRID = [
    "................",
    ".....RRRRRR.....",
    "....RHHHHHHR....",
    "...RH......HR...",
    "...R........R...",
    "...R........R...",
    "...R........R...",
    "..RRRRRRRRRRRR..",
    ".RSSSSSSSSSSSSR.",
    ".RS....FF....SR.",
    ".RS....FF....SR.",
    ".RS....FF....SR.",
    ".RS..........SR.",
    ".RS....FF....SR.",
    "..RRRRRRRRRRRR..",
    "................",
]

# 16x16 pixel-art OPEN padlock with checkmark (scaled 4x -> 64x64)
LOCK_OPEN_GRID = [
    ".....GGGGGG.....",
    "....GHHHHHHG....",
    "...GH......HG...",
    "...G........G...",
    "............G...",
    "............G...",
    "............G...",
    "..GGGGGGGGGGGG..",
    ".GSSSSSSSSSSSSG.",
    ".GS........H.SG.",
    ".GS.......HH.SG.",
    ".GS..H...HH..SG.",
    ".GS..HH.HH...SG.",
    ".GS...HHH....SG.",
    "..GGGGGGGGGGGG..",
    "................",
]


def make_chamfered_box(border_col: tuple[int, int, int, int], scale: int = 4) -> tuple[int, int, list[list[tuple[int, int, int, int]]]]:
    # 82x12 logical pixel grid -> 328x48 physical pixels (authentic pixel-art chamfered frame)
    gw, gh = 82, 12
    grid = []
    for y in range(gh):
        row = []
        for x in range(gw):
            # Outer transparent corners for 2-step pixel chamfer
            if (x == 0 and y in (0, 1, gh - 2, gh - 1)) or (x == gw - 1 and y in (0, 1, gh - 2, gh - 1)):
                row.append(".")
            elif (y == 0 and x in (0, 1, gw - 2, gw - 1)) or (y == gh - 1 and x in (0, 1, gw - 2, gw - 1)):
                row.append(".")
            elif x in (0, gw - 1) or y in (0, gh - 1) or (x in (1, gw - 2) and y in (1, gh - 2)):
                row.append("B")
            else:
                row.append("S")
        grid.append("".join(row))
    return scale_grid(grid, {"B": border_col, "S": SURFACE}, scale)


def make_px_node(main_col: tuple[int, int, int, int], glint_col: tuple[int, int, int, int]) -> tuple[int, int, list[list[tuple[int, int, int, int]]]]:
    # 3x3 pixel block scaled 3x -> 9x9 crisp pixel square with top-left pixel glint
    grid = [
        "HMM",
        "MMM",
        "MMM",
    ]
    return scale_grid(grid, {"M": main_col, "H": glint_col}, 3)


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    # Clean old non-pixel assets if present
    for old in ("lock.png", "box.png", "dot.png"):
        (OUT / old).unlink(missing_ok=True)

    w, h, px = scale_grid(LOCK_CLOSED_GRID, {"B": BLUE, "H": BLUE_HI, "S": SURFACE, "F": FG}, 4)
    write_png(OUT / "lock-idle.png", w, h, px)

    w, h, px = scale_grid(LOCK_ERR_GRID, {"R": RED, "H": RED_HI, "S": SURFACE, "F": RED_HI}, 4)
    write_png(OUT / "lock-err.png", w, h, px)

    w, h, px = scale_grid(LOCK_OPEN_GRID, {"G": GREEN, "H": GREEN_HI, "S": SURFACE}, 4)
    write_png(OUT / "lock-ok.png", w, h, px)

    w, h, px = make_chamfered_box(BLUE, 4)
    write_png(OUT / "box-idle.png", w, h, px)

    w, h, px = make_chamfered_box(RED, 4)
    write_png(OUT / "box-err.png", w, h, px)

    # Password bullet: 2x2 pixel grid scaled 4x -> 8x8 crisp pixel block
    w, h, px = scale_grid(["HB", "BB"], {"B": BLUE, "H": BLUE_HI}, 4)
    write_png(OUT / "px-dot.png", w, h, px)

    # Orbital pixel spinner nodes (9x9)
    for name, (mc, gc) in [
        ("node-hi.png", (BLUE, BLUE_HI)),
        ("node-mid.png", (BLUE_MID, BLUE)),
        ("node-dim.png", (DIM, SURFACE_HI)),
        ("node-ok.png", (GREEN, GREEN_HI)),
        ("node-ok-mid.png", (GREEN_MID, GREEN)),
    ]:
        w, h, px = make_px_node(mc, gc)
        write_png(OUT / name, w, h, px)

    print("Generated pixel-art Plymouth assets in", OUT)


if __name__ == "__main__":
    main()
