"""Assemble assets/demo.gif from captured walkthrough frames.

Input frames are produced by `node scripts/capture_screenshots.mjs` in
`.demo-frames/`. Each slide holds for a couple of seconds and slides are joined
with short cross-fades so the loop feels like a product tour rather than a
slideshow.

Run with: python3 scripts/build_demo_gif.py
Requires Pillow.
"""

from __future__ import annotations

from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
FRAMES = ROOT / ".demo-frames"
OUT = ROOT / "assets" / "demo.gif"

WIDTH, HEIGHT = 960, 600
SLIDES = [
    ("01-onboarding.jpg", 1900),
    ("02-health-check.jpg", 2000),
    ("03-organize-table.jpg", 2300),
    ("04-folder-tree.jpg", 2100),
    ("05-watch-mode.jpg", 1900),
    ("06-history.jpg", 2100),
]
FADE_STEPS = 2
FADE_MS = 80


def load_frame(name: str) -> Image.Image:
    image = Image.open(FRAMES / name).convert("RGB")
    if image.size != (WIDTH, HEIGHT):
        image = image.resize((WIDTH, HEIGHT), Image.Resampling.LANCZOS)
    return image


def quantize(image: Image.Image) -> Image.Image:
    return image.convert("P", palette=Image.Palette.ADAPTIVE, colors=96)


def main() -> None:
    missing = [name for name, _ in SLIDES if not (FRAMES / name).exists()]
    if missing:
        raise SystemExit(
            "Missing frames: "
            + ", ".join(missing)
            + ". Run `node scripts/capture_screenshots.mjs` first."
        )

    slides = [load_frame(name) for name, _ in SLIDES]
    out_frames: list[Image.Image] = []
    durations: list[int] = []

    for index, image in enumerate(slides):
        out_frames.append(quantize(image))
        durations.append(SLIDES[index][1])

        if index < len(slides) - 1:
            following = slides[index + 1]
            for step in range(1, FADE_STEPS + 1):
                blended = Image.blend(image, following, step / (FADE_STEPS + 1))
                out_frames.append(quantize(blended))
                durations.append(FADE_MS)

    out_frames[0].save(
        OUT,
        format="GIF",
        save_all=True,
        append_images=out_frames[1:],
        duration=durations,
        loop=0,
        optimize=True,
        disposal=2,
    )
    size_kb = OUT.stat().st_size / 1024
    print(f"Wrote {OUT.relative_to(ROOT)} — {len(out_frames)} frames, {sum(durations) / 1000:.1f}s loop, {size_kb:.0f} KB")


if __name__ == "__main__":
    main()
