"""Generate the TidyLocal GitHub social banner.

Outputs:
  assets/github-banner.png   1280x640 (rendered at 2x with Pillow, then downscaled)
  assets/github-banner.svg   self-contained vector source with embedded icon

Run with: python3 scripts/generate_banner.py
Requires Pillow. Uses Segoe UI when available, falling back to Pillow's default.
"""

from __future__ import annotations

import base64
import io
import math
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "assets"
ASSETS.mkdir(parents=True, exist_ok=True)
ICON_PATH = ROOT / "src-tauri" / "icons" / "512x512.png"

W, H = 1280, 640
SS = 2  # supersample factor for crisp anti-aliasing
S = SS

# Palette
BG = (15, 17, 23, 255)  # #0F1117
SURFACE = (24, 27, 36, 255)  # #181B24
VIOLET = (124, 107, 245, 255)  # #7C6BF5
LILAC = (162, 150, 255, 255)  # #A296FF
INK = (237, 238, 246, 255)  # #EDEEF6
INK_2 = (169, 176, 199, 255)  # #A9B0C7
INK_3 = (110, 118, 145, 255)  # #6E7691
LINE = (45, 51, 67, 255)  # #2D3343

FONT_DIR = Path("C:/Windows/Fonts")


def load_font(names: list[str], size: int) -> ImageFont.FreeTypeFont:
    for name in names:
        path = FONT_DIR / name
        if path.exists():
            return ImageFont.truetype(str(path), size * S)
    # DejaVu fallback shipped with Pillow on some platforms
    fallback = Path("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf")
    if fallback.exists():
        return ImageFont.truetype(str(fallback), size * S)
    return ImageFont.load_default()


def font_bold(size: int) -> ImageFont.FreeTypeFont:
    return load_font(["segoeuib.ttf", "segoeuisl.ttf", "segoeui.ttf"], size)


def font_semibold(size: int) -> ImageFont.FreeTypeFont:
    return load_font(["seguisb.ttf", "segoeuib.ttf", "segoeui.ttf"], size)


def font_regular(size: int) -> ImageFont.FreeTypeFont:
    return load_font(["segoeui.ttf", "segoeuisl.ttf"], size)


def font_mono(size: int) -> ImageFont.FreeTypeFont:
    return load_font(["CascadiaMono.ttf", "consolab.ttf", "consola.ttf"], size)


def px(value: float) -> int:
    return int(round(value * S))


def box(x0: float, y0: float, x1: float, y1: float) -> tuple[int, int, int, int]:
    return (px(x0), px(y0), px(x1), px(y1))


def text_w(draw: ImageDraw.ImageDraw, text: str, font: ImageFont.FreeTypeFont) -> float:
    return draw.textlength(text, font=font) / S


def draw_text(
    draw: ImageDraw.ImageDraw,
    xy: tuple[float, float],
    text: str,
    font: ImageFont.FreeTypeFont,
    fill: tuple[int, ...],
    anchor: str = "la",
) -> None:
    draw.text((px(xy[0]), px(xy[1])), text, font=font, fill=fill, anchor=anchor)


def paint(canvas: Image.Image, fn) -> None:
    """Alpha-composite semi-transparent shapes drawn by `fn` onto `canvas`.

    Drawing RGBA fills directly onto an RGBA canvas replaces pixels instead of
    blending them, which makes translucent pills look opaque. An isolated layer
    with `alpha_composite` keeps the intended soft-glass look.
    """
    layer_img = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    fn(ImageDraw.Draw(layer_img))
    canvas.alpha_composite(layer_img)


def star(draw: ImageDraw.ImageDraw, cx: float, cy: float, outer: float, inner: float, fill, points: int = 4) -> None:
    coords = []
    for index in range(points * 2):
        angle = -math.pi / 2 + index * math.pi / points
        radius = outer if index % 2 == 0 else inner
        coords.append((px(cx + radius * math.cos(angle)), px(cy + radius * math.sin(angle))))
    draw.polygon(coords, fill=fill)


def draw_icon(size: int, rounded_corner: int | None = None) -> Image.Image:
    """Return the app icon at the requested pixel size with an optional squircle mask."""
    icon = Image.open(ICON_PATH).convert("RGBA")
    # The source PNG already has transparent corners outside its rounded tile.
    icon = icon.resize((size, size), Image.Resampling.LANCZOS)
    if rounded_corner is None:
        return icon
    mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, size - 1, size - 1), radius=rounded_corner, fill=255)
    icon.putalpha(mask)
    return icon


def build_background() -> Image.Image:
    base = Image.new("RGBA", (W * S, H * S), BG)

    # Soft violet glows — the signature #7C6BF5 light.
    glow = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0))
    gd = ImageDraw.Draw(glow)
    gd.ellipse(box(-160, -220, 620, 460), fill=(124, 107, 245, 78))
    gd.ellipse(box(880, 330, 1500, 800), fill=(124, 107, 245, 44))
    gd.ellipse(box(760, -180, 1180, 240), fill=(76, 62, 190, 40))
    glow = glow.filter(ImageFilter.GaussianBlur(px(120)))
    base = Image.alpha_composite(base, glow)

    # Subtle dot grid
    dots = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0))
    dd = ImageDraw.Draw(dots)
    for gy in range(24, H, 32):
        for gx in range(24, W, 32):
            dd.ellipse(box(gx - 0.9, gy - 0.9, gx + 0.9, gy + 0.9), fill=(255, 255, 255, 14))
    base = Image.alpha_composite(base, dots)

    # Inner frame
    frame = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0))
    fd = ImageDraw.Draw(frame)
    fd.rounded_rectangle(box(20, 20, W - 20, H - 20), radius=px(26), outline=(45, 51, 67, 190), width=px(1.6))
    base = Image.alpha_composite(base, frame)
    return base


def draw_brand(draw: ImageDraw.ImageDraw, canvas: Image.Image) -> None:
    icon_px = px(58)
    icon = draw_icon(icon_px)
    canvas.alpha_composite(icon, (px(64), px(54)))

    f_brand = font_bold(32)
    draw_text(draw, (138, 70), "TidyLocal", f_brand, INK, "lm")

    # Version pill
    f_pill = font_mono(13)
    pill_text = "v0.1.0"
    tw = text_w(draw, pill_text, f_pill)
    x0 = 138 + text_w(draw, "TidyLocal", f_brand) + 16
    paint(
        canvas,
        lambda d: d.rounded_rectangle(
            box(x0, 57, x0 + tw + 24, 85),
            radius=px(14),
            fill=(124, 107, 245, 38),
            outline=(124, 107, 245, 150),
            width=px(1.2),
        ),
    )
    draw_text(draw, (x0 + 12, 71), pill_text, f_pill, LILAC, "lm")


def draw_headline(draw: ImageDraw.ImageDraw) -> None:
    f_head = font_bold(76)
    draw_text(draw, (62, 168), "Tidy your files.", f_head, INK)
    # Second line: "100% offline." with violet accent on "offline."
    line2 = "100% offline."
    draw_text(draw, (62, 254), line2, f_head, INK)
    x_off = 62 + text_w(draw, "100% ", f_head)
    draw_text(draw, (x_off, 254), "offline.", f_head, LILAC)

    # Accent underline ticks
    draw.rounded_rectangle(box(64, 360, 128, 365), radius=px(2.5), fill=VIOLET)

    f_tag = font_regular(23)
    draw_text(draw, (64, 392), "Ultra-Lightweight, 100% Local-First AI File Organizer", f_tag, INK_2)
    draw_text(draw, (64, 426), "\u2022 Built with Rust & Tauri v2", f_tag, INK_2)


def draw_chips(canvas: Image.Image, draw: ImageDraw.ImageDraw) -> None:
    chips = ["Rules \u00b7 Local AI \u00b7 Cloud", "Dry-run preview", "1-click Undo", "EXIF photo sort"]
    f_chip = font_semibold(15)
    x = 64.0
    y = 520.0
    for index, label in enumerate(chips):
        tw = text_w(draw, label, f_chip)
        w = tw + 30
        fill = (124, 107, 245, 46) if index == 0 else (24, 27, 36, 235)
        outline = (124, 107, 245, 170) if index == 0 else (45, 51, 67, 255)
        color = LILAC if index == 0 else INK_2
        paint(
            canvas,
            lambda d, x=x, w=w, fill=fill, outline=outline: d.rounded_rectangle(
                box(x, y, x + w, y + 36), radius=px(18), fill=fill, outline=outline, width=px(1.2)
            ),
        )
        draw_text(draw, (x + w / 2, y + 18), label, f_chip, color, "mm")
        x += w + 10


def draw_preview_card(canvas: Image.Image, draw: ImageDraw.ImageDraw) -> None:
    x0, y0, x1, y1 = 788, 136, 1216, 512
    radius = 22

    # Card shadow / violet glow
    shadow = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0))
    sd = ImageDraw.Draw(shadow)
    sd.rounded_rectangle(box(x0 - 6, y0 + 14, x1 + 6, y1 + 26), radius=px(radius + 8), fill=(0, 0, 0, 150))
    sd.rounded_rectangle(box(x0 - 2, y0 - 2, x1 + 2, y1 + 2), radius=px(radius + 4), fill=(124, 107, 245, 70))
    shadow = shadow.filter(ImageFilter.GaussianBlur(px(30)))
    canvas.alpha_composite(shadow)

    card = Image.new("RGBA", (W * S, H * S), (0, 0, 0, 0))
    cd = ImageDraw.Draw(card)
    cd.rounded_rectangle(box(x0, y0, x1, y1), radius=px(radius), fill=(22, 25, 34, 250), outline=(52, 59, 79, 255), width=px(1.5))
    canvas.alpha_composite(card)
    paint(
        canvas,
        lambda d: d.line([(px(x0 + 18), px(y0 + 1.2)), (px(x1 - 18), px(y0 + 1.2))], fill=(255, 255, 255, 26), width=px(1.2)),
    )

    draw = ImageDraw.Draw(canvas)

    # Header: traffic-light dots + title
    for index, color in enumerate([(255, 95, 86, 255), (255, 189, 46, 255), (39, 201, 63, 255)]):
        cx = x0 + 24 + index * 16
        draw.ellipse(box(cx - 4.5, y0 + 22 - 4.5, cx + 4.5, y0 + 22 + 4.5), fill=color)
    draw_text(draw, (x0 + 80, y0 + 22), "Organize \u00b7 Dry-run preview", font_semibold(14), INK_2, "lm")

    # Tier badge on the right of the header
    badge = "Rules \u00b7 0 AI"
    f_badge = font_mono(11.5)
    bw = text_w(draw, badge, f_badge) + 20
    paint(
        canvas,
        lambda d: d.rounded_rectangle(
            box(x1 - 20 - bw, y0 + 10, x1 - 20, y0 + 34),
            radius=px(12),
            fill=(52, 199, 128, 30),
            outline=(52, 199, 128, 130),
            width=px(1),
        ),
    )
    draw_text(draw, (x1 - 20 - bw / 2, y0 + 21.5), badge, f_badge, (116, 226, 168, 255), "mm")

    paint(canvas, lambda d: d.line([(px(x0), px(y0 + 48)), (px(x1), px(y0 + 48))], fill=(45, 51, 67, 235), width=px(1)))

    rows = [
        {
            "old": "scan_0042.pdf",
            "new": "2026-03 Invoice - Acme Cloud.pdf",
            "folder": "Finance/2026",
            "conf": "96%",
            "tone": (116, 226, 168, 255),
            "icon": "pdf",
        },
        {
            "old": "IMG_20260315_1420.jpg",
            "new": "2026-03-15 IMG 1420 - Canon EOS R6.jpg",
            "folder": "Photos/2026/2026-03",
            "conf": "94%",
            "tone": (116, 226, 168, 255),
            "icon": "img",
        },
        {
            "old": "report (1).pdf",
            "new": "Duplicate of report.pdf",
            "folder": "Move to Trash",
            "conf": "dup",
            "tone": (255, 138, 128, 255),
            "icon": "dup",
        },
    ]

    f_old = font_mono(12)
    f_new = font_semibold(14.5)
    f_meta = font_semibold(11.5)

    row_top = y0 + 62
    row_h = 98
    for index, row in enumerate(rows):
        top = row_top + index * row_h
        # Row hover surface for the middle one
        if index == 1:
            paint(
                canvas,
                lambda d, top=top: d.rounded_rectangle(
                    box(x0 + 12, top - 6, x1 - 12, top + row_h - 16), radius=px(12), fill=(124, 107, 245, 24)
                ),
            )

        # Source file icon tile
        tx0, ty0 = x0 + 22, top + 2
        tile = (34, 38, 52, 255)
        accent = (124, 107, 245, 255) if row["icon"] != "dup" else (255, 138, 128, 255)
        draw.rounded_rectangle(box(tx0, ty0, tx0 + 34, ty0 + 34), radius=px(9), fill=tile, outline=(58, 65, 87, 255), width=px(1))
        if row["icon"] == "pdf":
            draw_text(draw, (tx0 + 17, ty0 + 17), "PDF", font_mono(8.5), accent, "mm")
        elif row["icon"] == "img":
            draw.rounded_rectangle(box(tx0 + 8, ty0 + 9, tx0 + 26, ty0 + 25), radius=px(3), outline=accent, width=px(1.4))
            draw.ellipse(box(tx0 + 12, ty0 + 13, tx0 + 16, ty0 + 17), fill=accent)
        else:
            draw_text(draw, (tx0 + 17, ty0 + 17), "DUP", font_mono(8.5), accent, "mm")

        text_x = tx0 + 46
        draw_text(draw, (text_x, top + 2), row["old"], f_old, INK_3)
        draw_text(draw, (text_x, top + 20), row["new"], f_new, INK)

        # Folder pill
        fw = text_w(draw, row["folder"], f_meta) + 26
        pill_fill = (124, 107, 245, 38) if row["icon"] != "dup" else (255, 138, 128, 36)
        pill_line = (124, 107, 245, 130) if row["icon"] != "dup" else (255, 138, 128, 130)
        paint(
            canvas,
            lambda d, top=top, text_x=text_x, fw=fw, pill_fill=pill_fill, pill_line=pill_line: d.rounded_rectangle(
                box(text_x, top + 46, text_x + fw, top + 68), radius=px(11), fill=pill_fill, outline=pill_line, width=px(1)
            ),
        )
        draw_text(draw, (text_x + 13, top + 57), row["folder"], f_meta, LILAC if row["icon"] != "dup" else (255, 165, 158, 255), "lm")

        # Confidence tab on the right
        conf = row["conf"]
        cw = 44 if conf != "dup" else 42
        cx0 = x1 - 22 - cw
        paint(
            canvas,
            lambda d, top=top, cx0=cx0, cw=cw, row=row: d.rounded_rectangle(
                box(cx0, top + 4, cx0 + cw, top + 28),
                radius=px(12),
                fill=(row["tone"][0], row["tone"][1], row["tone"][2], 30),
                outline=(row["tone"][0], row["tone"][1], row["tone"][2], 130),
                width=px(1),
            ),
        )
        draw_text(draw, (cx0 + cw / 2, top + 15.5), conf, font_mono(10.5), row["tone"], "mm")

        if index < len(rows) - 1:
            paint(
                canvas,
                lambda d, top=top: d.line(
                    [(px(x0 + 22), px(top + row_h - 12)), (px(x1 - 22), px(top + row_h - 12))],
                    fill=(45, 51, 67, 170),
                    width=px(1),
                ),
            )

    # Footer of the card
    footer_y = y1 - 26
    draw.rounded_rectangle(box(x0 + 22, footer_y - 12, x0 + 30, footer_y + 2), radius=px(2), fill=VIOLET)
    draw_text(draw, (x0 + 38, footer_y - 5), "Nothing moves until you click Apply", font_regular(12), INK_3, "lm")


def draw_footer(draw: ImageDraw.ImageDraw) -> None:
    draw_text(draw, (64, 596), "github.com/tidylocal/tidylocal", font_mono(13.5), INK_3, "lm")
    draw_text(draw, (1216, 596), "MIT License  \u00b7  \u00a9 2026 Ermiyas Chane", font_regular(13.5), INK_3, "rm")


def build_banner_png() -> Path:
    canvas = build_background()
    # Temporary draw handle; components that composite layers re-create the draw object.
    draw = ImageDraw.Draw(canvas)
    draw_brand(draw, canvas)
    draw_headline(draw)
    draw_chips(canvas, draw)
    draw_preview_card(canvas, draw)
    draw_footer(ImageDraw.Draw(canvas))

    final = canvas.resize((W, H), Image.Resampling.LANCZOS).convert("RGB")
    out = ASSETS / "github-banner.png"
    final.save(out, format="PNG", optimize=True)
    return out


def build_banner_svg() -> Path:
    """Self-contained SVG source mirroring the PNG composition (1280x640)."""
    icon_b64 = base64.b64encode(ICON_PATH.read_bytes()).decode("ascii")
    icon_uri = f"data:image/png;base64,{icon_b64}"

    rows_svg = []
    rows = [
        ("scan_0042.pdf", "2026-03 Invoice - Acme Cloud.pdf", "Finance/2026", "96%", "pdf"),
        ("IMG_20260315_1420.jpg", "2026-03-15 IMG 1420 - Canon EOS R6.jpg", "Photos/2026/2026-03", "94%", "img"),
        ("report (1).pdf", "Duplicate of report.pdf", "Move to Trash", "dup", "dup"),
    ]
    for index, (old, new, folder, conf, kind) in enumerate(rows):
        top = 198 + index * 98
        accent = "#FF8A80" if kind == "dup" else "#7C6BF5"
        tag = {"pdf": "PDF", "img": "IMG", "dup": "DUP"}[kind]
        tone = "#FF8A80" if kind == "dup" else "#74E2A8"
        pill_fill = "rgba(255,138,128,0.12)" if kind == "dup" else "rgba(124,107,245,0.14)"
        pill_line = "rgba(255,138,128,0.48)" if kind == "dup" else "rgba(124,107,245,0.48)"
        conf_fill = "rgba(255,138,128,0.10)" if kind == "dup" else "rgba(116,226,168,0.10)"
        conf_line = "rgba(255,138,128,0.45)" if kind == "dup" else "rgba(116,226,168,0.45)"
        highlight = (
            f'<rect x="800" y="{top - 6}" width="404" height="82" rx="12" fill="rgba(124,107,245,0.08)"/>'
            if index == 1
            else ""
        )
        divider = (
            f'<line x1="810" y1="{top + 86}" x2="1194" y2="{top + 86}" stroke="rgba(45,51,67,0.6)" stroke-width="1"/>'
            if index < 2
            else ""
        )
        rows_svg.append(
            f'''{highlight}
      <rect x="810" y="{top + 2}" width="34" height="34" rx="9" fill="#222636" stroke="#3A4157"/>
      <text x="827" y="{top + 23}" text-anchor="middle" font-family="'Cascadia Mono', Consolas, monospace" font-size="8.5" fill="{accent}">{tag}</text>
      <text x="856" y="{top + 12}" font-family="Consolas, monospace" font-size="12" fill="#6E7691">{old}</text>
      <text x="856" y="{top + 32}" font-family="Inter, 'Segoe UI', sans-serif" font-weight="600" font-size="14.5" fill="#EDEEF6">{new}</text>
      <rect x="856" y="{top + 46}" width="{len(folder) * 6.4 + 26:.0f}" height="22" rx="11" fill="{pill_fill}" stroke="{pill_line}"/>
      <text x="869" y="{top + 61}" font-family="Inter, 'Segoe UI', sans-serif" font-weight="600" font-size="11.5" fill="{'#FFA59E' if kind == 'dup' else '#A296FF'}">{folder}</text>
      <rect x="1150" y="{top + 4}" width="44" height="24" rx="12" fill="{conf_fill}" stroke="{conf_line}"/>
      <text x="1172" y="{top + 20}" text-anchor="middle" font-family="Consolas, monospace" font-size="10.5" fill="{tone}">{conf}</text>
      {divider}'''
        )

    chips = ["Rules · Local AI · Cloud", "Dry-run preview", "1-click Undo", "EXIF photo sort"]
    chips_svg = []
    x = 64
    for index, label in enumerate(chips):
        w = len(label) * 7.6 + 30
        fill = "rgba(124,107,245,0.18)" if index == 0 else "rgba(24,27,36,0.92)"
        line = "rgba(124,107,245,0.66)" if index == 0 else "#2D3343"
        color = "#A296FF" if index == 0 else "#A9B0C7"
        chips_svg.append(
            f'<rect x="{x}" y="520" width="{w:.0f}" height="36" rx="18" fill="{fill}" stroke="{line}"/>'
            f'<text x="{x + w / 2:.0f}" y="543" text-anchor="middle" font-family="Inter, \'Segoe UI\', sans-serif" font-weight="600" font-size="15" fill="{color}">{label}</text>'
        )
        x += w + 10

    svg = f'''<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="640" viewBox="0 0 1280 640" role="img" aria-labelledby="title desc">
  <title id="title">TidyLocal — GitHub social preview</title>
  <desc id="desc">Ultra-Lightweight, 100% Local-First AI File Organizer. Built with Rust &amp; Tauri v2.</desc>
  <defs>
    <radialGradient id="glowA" cx="0.16" cy="0.12" r="0.6">
      <stop offset="0" stop-color="#7C6BF5" stop-opacity="0.55"/>
      <stop offset="1" stop-color="#7C6BF5" stop-opacity="0"/>
    </radialGradient>
    <radialGradient id="glowB" cx="0.93" cy="0.92" r="0.55">
      <stop offset="0" stop-color="#7C6BF5" stop-opacity="0.34"/>
      <stop offset="1" stop-color="#7C6BF5" stop-opacity="0"/>
    </radialGradient>
    <radialGradient id="glowC" cx="0.78" cy="0.1" r="0.4">
      <stop offset="0" stop-color="#4C3EBE" stop-opacity="0.35"/>
      <stop offset="1" stop-color="#4C3EBE" stop-opacity="0"/>
    </radialGradient>
    <pattern id="dots" width="32" height="32" patternUnits="userSpaceOnUse">
      <circle cx="2" cy="2" r="0.9" fill="#FFFFFF" fill-opacity="0.055"/>
    </pattern>
    <filter id="cardShadow" x="-30%" y="-30%" width="160%" height="170%">
      <feDropShadow dx="0" dy="18" stdDeviation="22" flood-color="#000000" flood-opacity="0.6"/>
      <feDropShadow dx="0" dy="0" stdDeviation="12" flood-color="#7C6BF5" flood-opacity="0.35"/>
    </filter>
    <linearGradient id="frame" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#3A4157" stop-opacity="0.8"/>
      <stop offset="1" stop-color="#232838" stop-opacity="0.8"/>
    </linearGradient>
  </defs>

  <rect width="1280" height="640" fill="#0F1117"/>
  <rect width="1280" height="640" fill="url(#glowA)"/>
  <rect width="1280" height="640" fill="url(#glowB)"/>
  <rect width="1280" height="640" fill="url(#glowC)"/>
  <rect width="1280" height="640" fill="url(#dots)"/>
  <rect x="20" y="20" width="1240" height="600" rx="26" fill="none" stroke="url(#frame)" stroke-width="1.6"/>

  <!-- Brand -->
  <image href="{icon_uri}" x="64" y="54" width="58" height="58" rx="14"/>
  <text x="138" y="82" font-family="Inter, 'Segoe UI', sans-serif" font-weight="700" font-size="32" fill="#EDEEF6">TidyLocal</text>
  <rect x="298" y="57" width="76" height="28" rx="14" fill="rgba(124,107,245,0.15)" stroke="rgba(124,107,245,0.6)"/>
  <text x="336" y="76" text-anchor="middle" font-family="Consolas, monospace" font-size="13" fill="#A296FF">v0.1.0</text>

  <!-- Headline + tagline -->
  <text x="62" y="240" font-family="Inter, 'Segoe UI', sans-serif" font-weight="700" font-size="76" letter-spacing="-1.5" fill="#EDEEF6">Tidy your files.</text>
  <text x="62" y="326" font-family="Inter, 'Segoe UI', sans-serif" font-weight="700" font-size="76" letter-spacing="-1.5" fill="#EDEEF6">100% <tspan fill="#A296FF">offline.</tspan></text>
  <rect x="64" y="360" width="64" height="5" rx="2.5" fill="#7C6BF5"/>
  <text x="64" y="392" font-family="Inter, 'Segoe UI', sans-serif" font-size="23" fill="#A9B0C7">Ultra-Lightweight, 100% Local-First AI File Organizer</text>
  <text x="64" y="426" font-family="Inter, 'Segoe UI', sans-serif" font-size="23" fill="#A9B0C7">• Built with Rust &amp; Tauri v2</text>

  <!-- Chips -->
  {chr(10).join("  " + chip for chip in chips_svg)}

  <!-- Preview card -->
  <g filter="url(#cardShadow)">
    <rect x="788" y="136" width="428" height="376" rx="22" fill="#161922" stroke="#343B4F" stroke-width="1.5"/>
  </g>
  <line x1="806" y1="137" x2="1198" y2="137" stroke="rgba(255,255,255,0.1)"/>
  <circle cx="812" cy="158" r="4.5" fill="#FF5F56"/>
  <circle cx="828" cy="158" r="4.5" fill="#FFBD2E"/>
  <circle cx="844" cy="158" r="4.5" fill="#27C93F"/>
  <text x="868" y="163" font-family="Inter, 'Segoe UI', sans-serif" font-weight="600" font-size="14" fill="#A9B0C7">Organize · Dry-run preview</text>
  <rect x="1128" y="146" width="68" height="24" rx="12" fill="rgba(52,199,128,0.11)" stroke="rgba(52,199,128,0.47)"/>
  <text x="1162" y="162" text-anchor="middle" font-family="Consolas, monospace" font-size="11.5" fill="#74E2A8">Rules · 0 AI</text>
  <line x1="788" y1="184" x2="1216" y2="184" stroke="#2D3343"/>

  {chr(10).join("  " + row for row in rows_svg)}

  <rect x="810" y="474" width="8" height="14" rx="2" fill="#7C6BF5"/>
  <text x="826" y="485" font-family="Inter, 'Segoe UI', sans-serif" font-size="12" fill="#6E7691">Nothing moves until you click Apply</text>

  <!-- Footer -->
  <text x="64" y="601" font-family="Consolas, monospace" font-size="13.5" fill="#6E7691">github.com/tidylocal/tidylocal</text>
  <text x="1216" y="601" text-anchor="end" font-family="Inter, 'Segoe UI', sans-serif" font-size="13.5" fill="#6E7691">MIT License · © 2026 Ermiyas Chane</text>
</svg>
'''
    out = ASSETS / "github-banner.svg"
    out.write_text(svg, encoding="utf-8")
    return out


if __name__ == "__main__":
    png_path = build_banner_png()
    svg_path = build_banner_svg()
    for path in (png_path, svg_path):
        print(f"Wrote {path.relative_to(ROOT)} ({path.stat().st_size / 1024:.1f} KB)")

    # Also write a 1280x640 social preview alias GitHub can use directly.
    preview = Image.open(png_path).convert("RGB")
    social = ASSETS / "social-preview.png"
    preview.save(social, format="PNG", optimize=True)
    print(f"Wrote {social.relative_to(ROOT)} ({social.stat().st_size / 1024:.1f} KB)")
