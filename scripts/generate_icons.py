"""Generate the TidyLocal icon set from a single vector-like source.

Run with: python3 scripts/generate_icons.py
Requires Pillow. The PNG/ICO/ICNS outputs are committed so no build-time
dependency on Python exists for end users.
"""

from pathlib import Path
import math

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "src-tauri" / "icons"
OUT.mkdir(parents=True, exist_ok=True)

S = 1024  # supersample canvas


def star(draw, cx, cy, outer, inner, fill, points=4):
    coords = []
    for index in range(points * 2):
        angle = -math.pi / 2 + index * math.pi / points
        radius = outer if index % 2 == 0 else inner
        coords.append((cx + radius * math.cos(angle), cy + radius * math.sin(angle)))
    draw.polygon(coords, fill=fill)


def build_base():
    image = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)

    # Rounded dark tile
    draw.rounded_rectangle((0, 0, S - 1, S - 1), radius=225, fill=(24, 27, 36, 255))
    draw.rounded_rectangle(
        (18, 18, S - 19, S - 19), radius=210, outline=(45, 51, 67, 255), width=7
    )

    violet = (124, 107, 245, 255)
    lilac = (162, 150, 255, 255)

    # Folder tab and body
    draw.rounded_rectangle((205, 300, 465, 385), radius=28, fill=violet)
    draw.rounded_rectangle((175, 355, 855, 735), radius=54, fill=violet)
    draw.rounded_rectangle((175, 355, 855, 435), radius=54, fill=lilac)
    draw.rectangle((175, 420, 855, 440), fill=lilac)

    # Sparkles — the "AI tidy" cue
    star(draw, 735, 250, 112, 26, (237, 238, 246, 255))
    star(draw, 835, 445, 48, 11, lilac)
    star(draw, 640, 175, 34, 8, lilac)

    return image.resize((512, 512), Image.Resampling.LANCZOS)


base = build_base()
base.save(OUT / "512x512.png")
base.resize((32, 32), Image.Resampling.LANCZOS).save(OUT / "32x32.png")
base.resize((128, 128), Image.Resampling.LANCZOS).save(OUT / "128x128.png")
base.resize((256, 256), Image.Resampling.LANCZOS).save(OUT / "128x128@2x.png")

base.resize((256, 256), Image.Resampling.LANCZOS).save(
    OUT / "icon.ico",
    format="ICO",
    sizes=[(16, 16), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
)
base.save(OUT / "icon.icns", format="ICNS", sizes=[16, 32, 64, 128, 256, 512])

print(f"Generated icons in {OUT}")
