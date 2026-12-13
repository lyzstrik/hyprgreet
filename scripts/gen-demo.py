#!/usr/bin/env python3
"""Reproducibly generates assets/demo.mp4, assets/demo.gif, and docs/og-image.png
using resvg + ffmpeg (1280x720 @ 30fps, 15s)."""

from __future__ import annotations

import concurrent.futures
import math
import os
import re
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PREVIEW_SVG = ROOT / "assets" / "preview.svg"
OUT_MP4 = ROOT / "assets" / "demo.mp4"
OUT_GIF = ROOT / "assets" / "demo.gif"
OUT_OG = ROOT / "docs" / "og-image.png"

W, H = 1280, 720
FPS = 30
TOTAL_FRAMES = 450  # 15.0s

THEMES = [
    {
        "name": "default",
        "label": "Default",
        "bg": "#1e1f22",
        "surface": "#282c34",
        "elevated": "#26282b",
        "fg": "#d1d5db",
        "muted": "#8b92a5",
        "primary": "#457d58",
        "blue": "#6c9ce6",
        "green": "#528b66",
        "red": "#d97377",
        "yellow": "#d9ad6c",
    },
    {
        "name": "catppuccin-mocha",
        "label": "Catppuccin Mocha",
        "bg": "#1e1e2e",
        "surface": "#313244",
        "elevated": "#45475a",
        "fg": "#cdd6f4",
        "muted": "#a6adc8",
        "primary": "#cba6f7",
        "blue": "#89b4fa",
        "green": "#a6e3a1",
        "red": "#f38ba8",
        "yellow": "#f9e2af",
    },
    {
        "name": "rose-pine",
        "label": "Rosé Pine",
        "bg": "#191724",
        "surface": "#1f1d2e",
        "elevated": "#26233a",
        "fg": "#e0def4",
        "muted": "#908caa",
        "primary": "#c4a7e7",
        "blue": "#c4a7e7",
        "green": "#9ccfd8",
        "red": "#eb6f92",
        "yellow": "#f6c177",
    },
    {
        "name": "gruvbox",
        "label": "Gruvbox Dark",
        "bg": "#282828",
        "surface": "#3c3836",
        "elevated": "#504945",
        "fg": "#ebdbb2",
        "muted": "#a89984",
        "primary": "#98971a",
        "blue": "#83a598",
        "green": "#b8bb26",
        "red": "#fb4934",
        "yellow": "#fabd2f",
    },
    {
        "name": "tokyo-night",
        "label": "Tokyo Night",
        "bg": "#1a1b26",
        "surface": "#24283b",
        "elevated": "#292e42",
        "fg": "#c0caf5",
        "muted": "#7aa2f7",
        "primary": "#bb9af7",
        "blue": "#7aa2f7",
        "green": "#9ece6a",
        "red": "#f7768e",
        "yellow": "#e0af68",
    },
    {
        "name": "nord",
        "label": "Nord",
        "bg": "#2e3440",
        "surface": "#3b4252",
        "elevated": "#434c5e",
        "fg": "#eceff4",
        "muted": "#d8dee9",
        "primary": "#88c0d0",
        "blue": "#88c0d0",
        "green": "#a3be8c",
        "red": "#bf616a",
        "yellow": "#ebcb8b",
    },
]

THEME_MAP = {t["name"]: t for t in THEMES}


def extract_avatar_data_uri() -> str:
    text = PREVIEW_SVG.read_text(encoding="utf-8")
    m = re.search(r'href="(data:image/[^"]+)"', text)
    if not m:
        raise RuntimeError("Could not locate embedded avatar data URI in assets/preview.svg")
    return m.group(1)


def hex_to_rgb(c: str) -> tuple[int, int, int]:
    c = c.lstrip("#")
    return int(c[0:2], 16), int(c[2:4], 16), int(c[4:6], 16)


def lerp_hex(a: str, b: str, t: float) -> str:
    t = max(0.0, min(1.0, t))
    ra, ga, ba = hex_to_rgb(a)
    rb, gb, bb = hex_to_rgb(b)
    return "#{:02x}{:02x}{:02x}".format(
        round(ra + (rb - ra) * t),
        round(ga + (gb - ga) * t),
        round(ba + (bb - ba) * t),
    )


def lerp_theme(a: dict[str, str], b: dict[str, str], t: float) -> dict[str, str]:
    out = dict(b if t >= 0.5 else a)
    for k in ("bg", "surface", "elevated", "fg", "muted", "primary", "blue", "green", "red", "yellow"):
        out[k] = lerp_hex(a[k], b[k], t)
    return out


def ease_out_cubic(t: float) -> float:
    t = max(0.0, min(1.0, t))
    return 1.0 - (1.0 - t) ** 3


def ease_in_out(t: float) -> float:
    t = max(0.0, min(1.0, t))
    return t * t * (3.0 - 2.0 * t)


def xml_escape(s: str) -> str:
    return s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def render_plymouth_scene(local_t: float) -> str:
    """0.0..3.0s: LUKS passphrase prompt -> unlock -> 12-segment pixel-art progress bar."""
    bg = "#1e1f22"
    surface = "#282c34"
    fg = "#d1d5db"
    muted = "#8b92a5"
    blue = "#6c9ce6"
    green = "#528b66"

    cx, cy = W / 2, H / 2
    unlocked = local_t >= 1.55
    dots = min(8, int(max(0.0, (local_t - 0.25) / 0.14))) if not unlocked else 8
    fade_out = max(0.0, (local_t - 2.65) / 0.35)
    stage_opacity = 1.0 - ease_in_out(fade_out)

    # Padlock icon (vector matching plymouth/hyprgreet)
    if unlocked:
        lock_svg = f"""
        <g transform="translate({cx - 32:.1f}, {cy - 118:.1f})">
          <rect x="14" y="28" width="36" height="26" rx="7" fill="{surface}" stroke="{green}" stroke-width="2.5"/>
          <path d="M42 28 V18 A10 10 0 0 0 22 18" fill="none" stroke="{green}" stroke-width="2.5" stroke-linecap="round"/>
          <path d="M25.5 41.2 L30.2 45.8 L39.2 36.8" fill="none" stroke="{green}" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/>
        </g>"""
    else:
        lock_svg = f"""
        <g transform="translate({cx - 32:.1f}, {cy - 118:.1f})">
          <rect x="14" y="28" width="36" height="26" rx="7" fill="{surface}" stroke="{blue}" stroke-width="2.5"/>
          <path d="M22 28 V20 A10 10 0 0 1 42 20 V28" fill="none" stroke="{blue}" stroke-width="2.5" stroke-linecap="round"/>
          <circle cx="32" cy="40" r="3" fill="{fg}"/>
          <rect x="30.8" y="42" width="2.4" height="6" rx="1.2" fill="{fg}"/>
        </g>"""

    # Either password box (0..1.55s) or crisp 12-segment pixel-art bar (1.55..3.0s)
    if not unlocked:
        dot_els = []
        start_x = cx - ((dots - 1) * 16) / 2 if dots > 0 else cx
        for i in range(dots):
            dot_els.append(f'<circle cx="{start_x + i * 16:.1f}" cy="{cy + 14:.1f}" r="4.5" fill="{blue}"/>')
        mid_svg = f"""
        <text x="{cx:.1f}" y="{cy - 26:.1f}" class="ui" fill="{fg}" font-size="18" font-weight="600" text-anchor="middle">Unlock encrypted disk</text>
        <rect x="{cx - 170:.1f}" y="{cy - 8:.1f}" width="340" height="44" rx="11" fill="{surface}" stroke="{blue}" stroke-opacity="0.55" stroke-width="1.6"/>
        {''.join(dot_els)}
        <text x="{cx:.1f}" y="{cy + 66:.1f}" class="ui" fill="{muted}" font-size="13" text-anchor="middle">Enter LUKS passphrase  ·  US</text>
        """
    else:
        bar_t = (local_t - 1.55) / 1.15
        done = bar_t >= 0.82
        lit_head = int((local_t - 1.55) * 18) % 15
        segs = []
        bx = cx - 101
        by = cy + 4
        for i in range(12):
            sx = bx + 6 + i * 16
            sy = by + 6
            if done:
                main_c, hi_c = green, "#76b88d"
            elif i == lit_head or i + 1 == lit_head:
                main_c, hi_c = blue, "#9cc0f6"
            elif i + 2 == lit_head:
                main_c, hi_c = "#46689e", blue
            else:
                main_c, hi_c = "#22262e", "#22262e"
            segs.append(
                f'<rect x="{sx:.1f}" y="{sy:.1f}" width="14" height="10" fill="{main_c}"/>'
                f'<rect x="{sx:.1f}" y="{sy:.1f}" width="14" height="2" fill="{hi_c}"/>'
            )
        status_txt = "Disk unlocked — starting Hyprland" if done else "Unlocking root volume..."
        status_col = green if done else muted
        mid_svg = f"""
        <text x="{cx:.1f}" y="{cy - 24:.1f}" class="ui" fill="{fg}" font-size="18" font-weight="600" text-anchor="middle">{status_txt}</text>
        <rect x="{bx:.1f}" y="{by:.1f}" width="202" height="22" rx="2" fill="{surface}" stroke="#485262" stroke-width="2"/>
        {''.join(segs)}
        <text x="{cx:.1f}" y="{cy + 56:.1f}" class="ui" fill="{status_col}" font-size="13" text-anchor="middle">Plymouth LUKS Theme  ·  Zero TTY flash</text>
        """

    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}">
  <defs>
    <style>.ui {{ font-family: "JetBrainsMono Nerd Font", "DejaVu Sans Mono", monospace; }}</style>
  </defs>
  <rect width="{W}" height="{H}" fill="{bg}"/>
  <g opacity="{stage_opacity:.3f}">
    {lock_svg}
    {mid_svg}
  </g>
  <g transform="translate(28, 24)" opacity="{stage_opacity * 0.85:.3f}">
    <rect width="152" height="28" rx="14" fill="{surface}" stroke="#ffffff" stroke-opacity="0.1"/>
    <circle cx="16" cy="14" r="4" fill="{green if unlocked else blue}"/>
    <text x="28" y="18.5" class="ui" fill="{muted}" font-size="11.5" font-weight="600">PLYMOUTH LUKS</text>
  </g>
</svg>"""


def render_hyprgreet_screen(
    theme: dict[str, str],
    avatar_uri: str,
    *,
    stage_opacity: float = 1.0,
    stage_dy: float = 0.0,
    thumb_pos: float = 0.0,  # 0.0 = Fingerprint, 1.0 = Password
    pw_dots: int = 0,
    status_text: str = "Touch the sensor",
    status_state: str = "scanning",  # scanning | idle | success | error
    pulse_phase: float = 0.0,
    verified: bool = False,
    splash_blend: float = 0.0,
    splash_tick: int = 0,
    top_badge: str | None = None,
    stage_x_offset: float = 0.0,
    preview_hint: bool = False,
) -> str:
    bg = theme["bg"]
    surface = theme["surface"]
    elevated = theme["elevated"]
    fg = theme["fg"]
    muted = theme["muted"]
    primary = theme["primary"]
    blue = theme["blue"]
    green = theme["green"]
    red = theme["red"]

    cx = W / 2 + stage_x_offset

    if status_state == "success":
        ring_col, status_col = green, green
    elif status_state == "error":
        ring_col, status_col = red, red
    else:
        ring_col, status_col = blue, muted

    pulse = 0.5 + 0.5 * math.sin(pulse_phase)
    fp_ring_r = 35.0 + 7.0 * pulse
    fp_ring_op = (0.28 * (1.0 - pulse)) if status_state == "scanning" else 0.0

    # Auth widget (crossfade between Fingerprint and Password)
    fp_op = 1.0 - thumb_pos
    pw_op = thumb_pos

    if verified:
        fp_glyph = f"""
        <g transform="translate({cx - 15:.1f}, 423) scale(1.25)" fill="none" stroke="{green}" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
          <path d="M5 13l4 4L19 7"/>
        </g>"""
    else:
        fp_glyph = f"""
        <g transform="translate({cx - 15:.1f}, 423) scale(1.25)" fill="none" stroke="{ring_col}" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">
          <path d="M12 10a2 2 0 0 0-2 2c0 1.02-.1 2.51-.26 4"/>
          <path d="M14 13.12c0 2.38 0 6.38-1 8.88"/>
          <path d="M17.29 21.02c.12-.6.43-2.3.5-3.02"/>
          <path d="M2 12a10 10 0 0 1 18-6"/>
          <path d="M2 16h.01"/>
          <path d="M21.8 16c.2-2 .131-5.354 0-6"/>
          <path d="M5 19.5C5.5 18 6 15 6 12a6 6 0 0 1 .34-2"/>
          <path d="M8.65 22c.21-.66.45-1.32.57-2"/>
          <path d="M9 6.8a6 6 0 0 1 9 5.2v2"/>
        </g>"""

    pw_dots_svg = []
    for i in range(pw_dots):
        pw_dots_svg.append(
            f'<circle cx="{cx - 122 + i * 14:.1f}" cy="438" r="3.6" fill="{fg}"/>'
        )
    pw_placeholder = (
        f'<text x="{cx - 124:.1f}" y="443" class="ui" fill="{muted}" font-size="14" opacity="0.65">Password</text>'
        if pw_dots == 0
        else ""
    )

    thumb_x = 4.0 + 134.0 * thumb_pos
    fp_btn_col = lerp_hex(fg, muted, thumb_pos)
    pw_btn_col = lerp_hex(muted, fg, thumb_pos)

    # Optional top-right badge (theme showcase)
    badge_svg = ""
    if top_badge:
        swatches = [blue, primary, green, theme["yellow"], red]
        sw_els = "".join(
            f'<circle cx="{18 + i * 13}" cy="16" r="4" fill="{c}"/>'
            for i, c in enumerate(swatches)
        )
        badge_w = max(210, 102 + len(top_badge) * 8)
        badge_svg = f"""
        <g transform="translate({W - badge_w - 28}, 24)">
          <rect width="{badge_w}" height="32" rx="16" fill="{surface}" fill-opacity="0.88" stroke="{blue}" stroke-opacity="0.35"/>
          {sw_els}
          <text x="86" y="20.5" class="ui" fill="{fg}" font-size="12" font-weight="600">{xml_escape(top_badge)}</text>
        </g>"""

    # Optional splash curtain overlay
    splash_svg = ""
    if splash_blend > 0.01:
        sp_op = ease_in_out(splash_blend)
        segs = []
        bx = cx - 96
        by = 436
        done = splash_tick >= 13
        for i in range(12):
            sx = bx + 6 + i * 15
            sy = by + 6
            if done:
                col = green
            elif i == (splash_tick % 14) or i + 1 == (splash_tick % 14):
                col = blue
            elif i + 2 == (splash_tick % 14):
                col = primary
            else:
                col = bg
            segs.append(f'<rect x="{sx:.1f}" y="{sy:.1f}" width="12" height="8" rx="1.5" fill="{col}"/>')
        splash_svg = f"""
        <g opacity="{sp_op:.3f}">
          <rect width="{W}" height="{H}" fill="{bg}" fill-opacity="0.92"/>
          <circle cx="{cx:.1f}" cy="312" r="62" fill="none" stroke="{green if done else blue}" stroke-opacity="0.22" stroke-width="8"/>
          <circle cx="{cx:.1f}" cy="312" r="58" fill="{surface}" stroke="{green if done else blue}" stroke-width="2.5"/>
          <image href="{avatar_uri}" x="{cx - 54:.1f}" y="258" width="108" height="108" clip-path="url(#splashAvatarClip)" preserveAspectRatio="xMidYMid slice"/>
          <text x="{cx:.1f}" y="408" class="ui" fill="{fg}" font-size="21" font-weight="600" text-anchor="middle">Welcome, lyzstrik</text>
          <rect x="{bx:.1f}" y="{by:.1f}" width="192" height="20" rx="3" fill="{surface}" stroke="#ffffff" stroke-opacity="0.14" stroke-width="1.5"/>
          {''.join(segs)}
        </g>"""

    center_hint = (
        f'<text x="{W / 2:.1f}" y="684" class="ui" fill="{muted}" font-size="12" text-anchor="middle">Preview (live reload):  F1 open  ·  F2 error  ·  F3 success</text>'
        if preview_hint
        else ""
    )

    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}" width="{W}" height="{H}">
  <defs>
    <clipPath id="avatarClip"><circle cx="{cx:.1f}" cy="290" r="54"/></clipPath>
    <clipPath id="splashAvatarClip"><circle cx="{cx:.1f}" cy="312" r="54"/></clipPath>
    <radialGradient id="ambL" cx="20%" cy="24%" r="55%">
      <stop offset="0%" stop-color="{blue}" stop-opacity="0.22"/>
      <stop offset="55%" stop-color="{surface}" stop-opacity="0.06"/>
      <stop offset="100%" stop-color="{bg}" stop-opacity="0"/>
    </radialGradient>
    <radialGradient id="ambR" cx="82%" cy="76%" r="54%">
      <stop offset="0%" stop-color="{primary}" stop-opacity="0.18"/>
      <stop offset="55%" stop-color="{elevated}" stop-opacity="0.06"/>
      <stop offset="100%" stop-color="{bg}" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="scrim" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0%" stop-color="{bg}" stop-opacity="0.45"/>
      <stop offset="55%" stop-color="{bg}" stop-opacity="0.68"/>
      <stop offset="100%" stop-color="{bg}" stop-opacity="0.86"/>
    </linearGradient>
    <style>.ui {{ font-family: "JetBrainsMono Nerd Font", "DejaVu Sans Mono", monospace; }}</style>
  </defs>

  <rect width="{W}" height="{H}" fill="{bg}"/>
  <rect width="{W}" height="{H}" fill="url(#ambL)"/>
  <rect width="{W}" height="{H}" fill="url(#ambR)"/>
  <rect width="{W}" height="{H}" fill="url(#scrim)"/>

  <g opacity="{stage_opacity:.3f}" transform="translate(0, {stage_dy:.2f})">
    <!-- Clock -->
    <text x="{cx:.1f}" y="156" class="ui" fill="{fg}" font-size="86" font-weight="700" letter-spacing="-2" text-anchor="middle">09:42</text>
    <text x="{cx:.1f}" y="190" class="ui" fill="{muted}" font-size="18" text-anchor="middle">Sunday, 13 December</text>

    <!-- Avatar -->
    <circle cx="{cx:.1f}" cy="290" r="64" fill="none" stroke="{ring_col}" stroke-opacity="0.18" stroke-width="8"/>
    <circle cx="{cx:.1f}" cy="290" r="58" fill="{surface}" stroke="{ring_col}" stroke-opacity="0.88" stroke-width="2.2"/>
    <image href="{avatar_uri}" x="{cx - 54:.1f}" y="236" width="108" height="108" clip-path="url(#avatarClip)" preserveAspectRatio="xMidYMid slice"/>
    <text x="{cx:.1f}" y="382" class="ui" fill="{fg}" font-size="19" font-weight="600" text-anchor="middle">lyzstrik</text>

    <!-- Fingerprint badge -->
    <g opacity="{fp_op:.3f}">
      <circle cx="{cx:.1f}" cy="438" r="{fp_ring_r:.1f}" fill="none" stroke="{ring_col}" stroke-opacity="{fp_ring_op:.3f}" stroke-width="4"/>
      <circle cx="{cx:.1f}" cy="438" r="29" fill="{surface}" fill-opacity="0.85" stroke="{ring_col}" stroke-opacity="0.72" stroke-width="1.5"/>
      {fp_glyph}
    </g>

    <!-- Password row -->
    <g opacity="{pw_op:.3f}">
      <rect x="{cx - 144:.1f}" y="416" width="288" height="44" rx="12" fill="{surface}" fill-opacity="0.92" stroke="{blue}" stroke-opacity="0.55" stroke-width="1.4"/>
      {pw_placeholder}
      {''.join(pw_dots_svg)}
      <rect x="{cx + 106:.1f}" y="422" width="32" height="32" rx="8" fill="{blue}" fill-opacity="0.22" stroke="{blue}" stroke-opacity="0.45"/>
      <text x="{cx + 122:.1f}" y="443" class="ui" fill="{fg}" font-size="15" text-anchor="middle">→</text>
    </g>

    <!-- Status -->
    <text x="{cx:.1f}" y="494" class="ui" fill="{status_col}" font-size="13.5" text-anchor="middle">{xml_escape(status_text)}</text>

    <!-- Method switcher -->
    <g transform="translate({cx - 138:.1f}, 516)">
      <rect width="276" height="42" rx="21" fill="{surface}" fill-opacity="0.74" stroke="#ffffff" stroke-opacity="0.1"/>
      <rect x="{thumb_x:.1f}" y="4" width="134" height="34" rx="17" fill="{blue}" fill-opacity="0.24" stroke="{blue}" stroke-opacity="0.5"/>
      <text x="71" y="25.5" class="ui" fill="{fp_btn_col}" font-size="12.5" font-weight="600" text-anchor="middle">Fingerprint</text>
      <text x="206" y="25.5" class="ui" fill="{pw_btn_col}" font-size="12.5" font-weight="600" text-anchor="middle">Password</text>
    </g>
  </g>

  <!-- Bottom bar -->
  <g opacity="{stage_opacity:.3f}">
    <g transform="translate(28, 662)">
      <rect width="184" height="36" rx="10" fill="{surface}" fill-opacity="0.78" stroke="#ffffff" stroke-opacity="0.09"/>
      <circle cx="18" cy="18" r="4" fill="{blue}"/>
      <text x="32" y="22.5" class="ui" fill="{fg}" font-size="13" font-weight="500">Hyprland (uwsm)</text>
    </g>
    <g transform="translate(220, 662)">
      <rect width="62" height="36" rx="10" fill="{surface}" fill-opacity="0.78" stroke="#ffffff" stroke-opacity="0.09"/>
      <text x="31" y="22.5" class="ui" fill="{fg}" font-size="13" font-weight="500" text-anchor="middle">US</text>
    </g>
    {center_hint}
    <g transform="translate({W - 224}, 662)">
      <rect width="90" height="36" rx="10" fill="{surface}" fill-opacity="0.78" stroke="#ffffff" stroke-opacity="0.09"/>
      <text x="45" y="22.5" class="ui" fill="{fg}" font-size="13" font-weight="500" text-anchor="middle">Reboot</text>
    </g>
    <g transform="translate({W - 126}, 662)">
      <rect width="98" height="36" rx="10" fill="{surface}" fill-opacity="0.78" stroke="#ffffff" stroke-opacity="0.09"/>
      <text x="49" y="22.5" class="ui" fill="{fg}" font-size="13" font-weight="500" text-anchor="middle">Power off</text>
    </g>
  </g>

  {badge_svg}
  {splash_svg}
</svg>"""


def render_cli_hotreload_scene(local_t: float, avatar_uri: str) -> str:
    """11.5..15.0s (local_t 0..3.5s): Split terminal running `hyprgreet theme set` + live `--preview`."""
    # Timeline inside Act 4 (3.5s):
    # 0.0..1.1s: typing `$ hyprgreet theme set tokyo-night`, switches at 1.05s
    # 1.1..2.3s: typing `$ hyprgreet theme set nord`, switches at 2.20s
    # 2.3..3.5s: holds clean Nord preview with live-reload indicator
    cmd1 = "hyprgreet theme set tokyo-night"
    cmd2 = "hyprgreet theme set nord"

    if local_t < 1.0:
        active_theme = THEME_MAP["default"]
        status = "Preview — touch the sensor"
        typed1 = cmd1[: int((local_t / 0.85) * len(cmd1))]
        out1 = ""
        typed2 = ""
        out2 = ""
    elif local_t < 1.25:
        blend = ease_in_out((local_t - 1.0) / 0.25)
        active_theme = lerp_theme(THEME_MAP["default"], THEME_MAP["tokyo-night"], blend)
        status = "Live reload: tokyo-night"
        typed1 = cmd1
        out1 = "Active theme set to 'tokyo-night'"
        typed2 = ""
        out2 = ""
    elif local_t < 2.2:
        active_theme = THEME_MAP["tokyo-night"]
        status = "Live reload: tokyo-night"
        typed1 = cmd1
        out1 = "Active theme set to 'tokyo-night'"
        typed2 = cmd2[: int(((local_t - 1.35) / 0.72) * len(cmd2))] if local_t >= 1.35 else ""
        out2 = ""
    elif local_t < 2.45:
        blend = ease_in_out((local_t - 2.2) / 0.25)
        active_theme = lerp_theme(THEME_MAP["tokyo-night"], THEME_MAP["nord"], blend)
        status = "Live reload: nord"
        typed1 = cmd1
        out1 = "Active theme set to 'tokyo-night'"
        typed2 = cmd2
        out2 = "Active theme set to 'nord'"
    else:
        active_theme = THEME_MAP["nord"]
        status = "Live reload: nord"
        typed1 = cmd1
        out1 = "Active theme set to 'tokyo-night'"
        typed2 = cmd2
        out2 = "Active theme set to 'nord'"

    # Render base live preview shifted right to make room for terminal window on the left
    base_svg = render_hyprgreet_screen(
        active_theme,
        avatar_uri,
        status_text=status,
        status_state="scanning",
        pulse_phase=local_t * 4.0,
        top_badge=f"config.toml · {active_theme['name']}",
        stage_x_offset=230.0,
        preview_hint=True,
    )

    # Inject a crisp floating terminal card on the left showing CLI commands
    term_bg = "#14161c"
    term_border = active_theme["blue"]
    fg = "#e5e9f0"
    muted = "#8b92a5"
    green = active_theme["green"]
    cursor_vis = 1.0 if int(local_t * 3) % 2 == 0 else 0.15

    lines = [
        f'<text x="24" y="74" class="ui" fill="{muted}" font-size="13">$ hyprgreet --preview &amp;</text>',
        f'<text x="24" y="102" class="ui" fill="{green}" font-size="13">$</text>'
        f'<text x="40" y="102" class="ui" fill="{fg}" font-size="13">{xml_escape(typed1)}</text>',
    ]
    if out1:
        lines.append(
            f'<text x="24" y="124" class="ui" fill="{active_theme["blue"]}" font-size="12.5">{xml_escape(out1)}</text>'
        )
    if typed2 or local_t >= 1.35:
        lines.append(
            f'<text x="24" y="160" class="ui" fill="{green}" font-size="13">$</text>'
            f'<text x="40" y="160" class="ui" fill="{fg}" font-size="13">{xml_escape(typed2)}</text>'
        )
    if out2:
        lines.append(
            f'<text x="24" y="182" class="ui" fill="{active_theme["blue"]}" font-size="12.5">{xml_escape(out2)}</text>'
        )
        lines.append(
            f'<text x="24" y="218" class="ui" fill="{muted}" font-size="12.5"># ~/.config/hyprgreet/config.toml</text>'
            f'<text x="24" y="240" class="ui" fill="{fg}" font-size="12.5">theme = &quot;{active_theme["name"]}&quot;</text>'
            f'<text x="24" y="262" class="ui" fill="{fg}" font-size="12.5">[layout] position = &quot;center&quot;</text>'
            f'<text x="24" y="284" class="ui" fill="{fg}" font-size="12.5">[auth]   fingerprint_first = true</text>'
        )

    term_overlay = f"""
  <g transform="translate(44, 152)">
    <rect width="470" height="360" rx="14" fill="{term_bg}" fill-opacity="0.94" stroke="{term_border}" stroke-opacity="0.45" stroke-width="1.5"/>
    <rect width="470" height="36" rx="14" fill="#1d2029"/>
    <rect y="22" width="470" height="14" fill="#1d2029"/>
    <circle cx="22" cy="18" r="5" fill="#f7768e"/>
    <circle cx="40" cy="18" r="5" fill="#e0af68"/>
    <circle cx="58" cy="18" r="5" fill="#9ece6a"/>
    <text x="235" y="22" class="ui" fill="{muted}" font-size="12" text-anchor="middle">hyprgreet CLI — live hot-reload</text>
    {''.join(lines)}
    <rect x="24" y="316" width="9" height="16" rx="2" fill="{active_theme['blue']}" opacity="{cursor_vis:.2f}"/>
  </g>
</svg>"""
    return base_svg.replace("</svg>", term_overlay)


def render_frame_svg(frame_idx: int, avatar_uri: str) -> str:
    t = frame_idx / FPS

    # Act 1: 0.0..3.0s — Plymouth LUKS pixel-art
    if t < 3.0:
        return render_plymouth_scene(t)

    # Act 2: 3.0..7.5s — hyprgreet fingerprint -> password switch -> verify -> splash
    if t < 7.5:
        lt = t - 3.0  # 0..4.5s
        ent = ease_out_cubic(min(1.0, lt / 0.45))
        dy = (1.0 - ent) * 18.0
        theme = THEME_MAP["default"]

        if lt < 1.15:
            # Fingerprint-first scanning
            return render_hyprgreet_screen(
                theme,
                avatar_uri,
                stage_opacity=ent,
                stage_dy=dy,
                thumb_pos=0.0,
                status_text="Touch the sensor — or start typing",
                status_state="scanning",
                pulse_phase=lt * 4.5,
                top_badge="Fingerprint-first",
            )
        if lt < 2.65:
            # Instant switch to password + typing
            sw = ease_in_out(min(1.0, (lt - 1.15) / 0.28))
            dots = min(8, int(max(0.0, (lt - 1.42) / 0.12)))
            return render_hyprgreet_screen(
                theme,
                avatar_uri,
                thumb_pos=sw,
                pw_dots=dots,
                status_text="Enter your password",
                status_state="idle",
                top_badge="Instant password switch",
            )
        if lt < 3.35:
            # Switch/verify green check
            sw_back = 1.0 - ease_in_out(min(1.0, (lt - 2.65) / 0.22))
            return render_hyprgreet_screen(
                theme,
                avatar_uri,
                thumb_pos=sw_back,
                verified=True,
                status_text="Verified — starting session",
                status_state="success",
                top_badge="Unlocked",
            )
        # 3.35..4.5s: brief post-login splash overlay
        sp_t = lt - 3.35
        sp_blend = min(1.0, sp_t / 0.22) if sp_t < 0.92 else max(0.0, (1.15 - sp_t) / 0.23)
        return render_hyprgreet_screen(
            theme,
            avatar_uri,
            verified=True,
            status_text="Verified",
            status_state="success",
            splash_blend=sp_blend,
            splash_tick=int(sp_t * 18),
        )

    # Act 3: 7.5..11.5s — 6-theme tour
    if t < 11.5:
        lt = t - 7.5  # 0..4.0s
        seg = 4.0 / len(THEMES)
        idx = min(len(THEMES) - 1, int(lt / seg))
        next_idx = min(len(THEMES) - 1, idx + 1)
        frac = (lt - idx * seg) / seg
        if frac > 0.72 and next_idx != idx:
            blend = ease_in_out((frac - 0.72) / 0.28)
            theme = lerp_theme(THEMES[idx], THEMES[next_idx], blend)
            badge = THEMES[next_idx]["label"] if blend >= 0.5 else THEMES[idx]["label"]
        else:
            theme = THEMES[idx]
            badge = theme["label"]
        return render_hyprgreet_screen(
            theme,
            avatar_uri,
            status_text=f"Theme: {theme['name']}",
            status_state="scanning",
            pulse_phase=lt * 4.0,
            top_badge=badge,
        )

    # Act 4: 11.5..15.0s — CLI + live hot-reload
    return render_cli_hotreload_scene(t - 11.5, avatar_uri)


def render_og_svg(avatar_uri: str) -> str:
    """1200x630 crisp OpenGraph card for docs/og-image.png."""
    t = THEME_MAP["tokyo-night"]
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1200 630" width="1200" height="630">
  <defs>
    <clipPath id="ogAvatar"><circle cx="885" cy="286" r="45"/></clipPath>
    <radialGradient id="ogAmb1" cx="18%" cy="22%" r="60%">
      <stop offset="0%" stop-color="#7aa2f7" stop-opacity="0.22"/>
      <stop offset="100%" stop-color="#1a1b26" stop-opacity="0"/>
    </radialGradient>
    <radialGradient id="ogAmb2" cx="85%" cy="78%" r="55%">
      <stop offset="0%" stop-color="#bb9af7" stop-opacity="0.20"/>
      <stop offset="100%" stop-color="#1a1b26" stop-opacity="0"/>
    </radialGradient>
    <style>.ui {{ font-family: "JetBrainsMono Nerd Font", "DejaVu Sans Mono", monospace; }}</style>
  </defs>
  <rect width="1200" height="630" fill="{t['bg']}"/>
  <rect width="1200" height="630" fill="url(#ogAmb1)"/>
  <rect width="1200" height="630" fill="url(#ogAmb2)"/>

  <!-- Left brand copy -->
  <g transform="translate(76, 148)">
    <rect width="132" height="30" rx="15" fill="{t['surface']}" stroke="{t['blue']}" stroke-opacity="0.45"/>
    <text x="66" y="20" class="ui" fill="{t['blue']}" font-size="13" font-weight="600" text-anchor="middle">v0.2 · RUST</text>
    <text x="0" y="106" class="ui" fill="{t['fg']}" font-size="68" font-weight="700" letter-spacing="-2">hyprgreet</text>
    <text x="0" y="156" class="ui" fill="#9aa5ce" font-size="22">Minimal GTK4 Wayland greeter</text>
    <text x="0" y="188" class="ui" fill="#9aa5ce" font-size="22">&amp; lockscreen for Hyprland.</text>

    <g transform="translate(0, 232)">
      <text x="0" y="0" class="ui" fill="{t['green']}" font-size="15">✓ Fingerprint-first + instant password</text>
      <text x="0" y="32" class="ui" fill="{t['green']}" font-size="15">✓ Pure-Rust zbus &amp; ext-session-lock-v1</text>
      <text x="0" y="64" class="ui" fill="{t['green']}" font-size="15">✓ config.toml, 6 themes &amp; live hot-reload</text>
      <text x="0" y="96" class="ui" fill="{t['green']}" font-size="15">✓ Matching Plymouth LUKS boot splash</text>
    </g>
  </g>

  <!-- Right mini preview card -->
  <g transform="translate(650, 74)">
    <rect width="470" height="482" rx="20" fill="#161822" stroke="{t['blue']}" stroke-opacity="0.35" stroke-width="1.5"/>
    <text x="235" y="112" class="ui" fill="{t['fg']}" font-size="56" font-weight="700" text-anchor="middle">09:42</text>
    <text x="235" y="138" class="ui" fill="#9aa5ce" font-size="13" text-anchor="middle">Sunday, 13 December</text>
    <circle cx="235" cy="212" r="54" fill="none" stroke="{t['blue']}" stroke-opacity="0.18" stroke-width="6"/>
    <circle cx="235" cy="212" r="49" fill="{t['surface']}" stroke="{t['blue']}" stroke-width="2"/>
  </g>
  <image href="{avatar_uri}" x="840" y="241" width="90" height="90" clip-path="url(#ogAvatar)" preserveAspectRatio="xMidYMid slice"/>
  <text x="885" y="362" class="ui" fill="{t['fg']}" font-size="16" font-weight="600" text-anchor="middle">lyzstrik</text>
  <circle cx="885" cy="408" r="24" fill="{t['surface']}" stroke="{t['blue']}" stroke-opacity="0.7" stroke-width="1.5"/>
  <g transform="translate(873, 396) scale(1.0)" fill="none" stroke="{t['blue']}" stroke-width="1.8" stroke-linecap="round">
    <path d="M12 10a2 2 0 0 0-2 2c0 1.02-.1 2.51-.26 4"/>
    <path d="M14 13.12c0 2.38 0 6.38-1 8.88"/>
    <path d="M2 12a10 10 0 0 1 18-6"/>
    <path d="M5 19.5C5.5 18 6 15 6 12a6 6 0 0 1 .34-2"/>
    <path d="M9 6.8a6 6 0 0 1 9 5.2v2"/>
  </g>
  <g transform="translate(769, 452)">
    <rect width="232" height="36" rx="18" fill="{t['surface']}" stroke="#ffffff" stroke-opacity="0.1"/>
    <rect x="4" y="4" width="112" height="28" rx="14" fill="{t['blue']}" fill-opacity="0.24" stroke="{t['blue']}" stroke-opacity="0.5"/>
    <text x="60" y="22.5" class="ui" fill="{t['fg']}" font-size="11.5" font-weight="600" text-anchor="middle">Fingerprint</text>
    <text x="174" y="22.5" class="ui" fill="#9aa5ce" font-size="11.5" text-anchor="middle">Password</text>
  </g>
  <!-- 6 theme dots at bottom of card -->
  <g transform="translate(822, 518)">
    <circle cx="0" cy="0" r="6" fill="#6c9ce6"/>
    <circle cx="25" cy="0" r="6" fill="#cba6f7"/>
    <circle cx="50" cy="0" r="6" fill="#eb6f92"/>
    <circle cx="75" cy="0" r="6" fill="#fabd2f"/>
    <circle cx="100" cy="0" r="6" fill="#7aa2f7"/>
    <circle cx="125" cy="0" r="6" fill="#88c0d0"/>
  </g>
</svg>"""


def _render_one(args: tuple[int, str, str]) -> None:
    idx, svg_text, out_png = args
    svg_path = out_png[:-4] + ".svg"
    Path(svg_path).write_text(svg_text, encoding="utf-8")
    subprocess.run(["resvg", svg_path, out_png], check=True)
    Path(svg_path).unlink(missing_ok=True)


def main() -> None:
    avatar_uri = extract_avatar_data_uri()
    OUT_MP4.parent.mkdir(parents=True, exist_ok=True)
    OUT_OG.parent.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix="hyprgreet-demo-") as tmp:
        tmp_path = Path(tmp)
        jobs = [
            (i, render_frame_svg(i, avatar_uri), str(tmp_path / f"frame_{i:04d}.png"))
            for i in range(TOTAL_FRAMES)
        ]

        workers = min(os.cpu_count() or 4, 8)
        with concurrent.futures.ProcessPoolExecutor(max_workers=workers) as ex:
            list(ex.map(_render_one, jobs, chunksize=8))

        # Encode MP4 (H.264, universal web playback)
        subprocess.run(
            [
                "ffmpeg",
                "-y",
                "-framerate",
                str(FPS),
                "-i",
                str(tmp_path / "frame_%04d.png"),
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-crf",
                "21",
                "-preset",
                "slow",
                "-movflags",
                "+faststart",
                str(OUT_MP4),
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )

        # Encode optimized GIF (880px wide, 15fps, palettegen/paletteuse)
        palette = tmp_path / "palette.png"
        subprocess.run(
            [
                "ffmpeg",
                "-y",
                "-i",
                str(OUT_MP4),
                "-vf",
                "fps=15,scale=880:-1:flags=lanczos,palettegen=max_colors=128:stats_mode=diff",
                str(palette),
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        subprocess.run(
            [
                "ffmpeg",
                "-y",
                "-i",
                str(OUT_MP4),
                "-i",
                str(palette),
                "-lavfi",
                "fps=15,scale=880:-1:flags=lanczos[x];[x][1:v]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle",
                str(OUT_GIF),
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )

        # Render OpenGraph social card (1200x630)
        og_svg = tmp_path / "og.svg"
        og_svg.write_text(render_og_svg(avatar_uri), encoding="utf-8")
        subprocess.run(["resvg", str(og_svg), str(OUT_OG)], check=True)

    print(f"Generated {OUT_MP4} ({OUT_MP4.stat().st_size // 1024} KiB)")
    print(f"Generated {OUT_GIF} ({OUT_GIF.stat().st_size // 1024} KiB)")
    print(f"Generated {OUT_OG} ({OUT_OG.stat().st_size // 1024} KiB)")


if __name__ == "__main__":
    main()
