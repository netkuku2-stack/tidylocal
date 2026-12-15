"""Compose TidyLocal's 2-minute 1080p launch video from the real UI recording.

Inputs (produced by `scripts/record_demo_video.py`):
    .video-frames/raw/walkthrough.webm    real Playwright recording (1920x1080)
    .video-frames/timeline.json           scene boundaries on the recording clock
    .video-frames/about-card.png         2x element capture of the About card

Pipeline:
    1. Retime the six walkthrough scenes into exact 5s-grid slots (0:05-1:45).
    2. Synthesize an original ambient synth / lo-fi music bed (numpy, no samples).
    3. Frame-by-frame motion graphics with Pillow:
         - 0:00-0:05  Hook: chaotic Downloads window morphing into folders + headline
         - 0:05-1:45  Real UI + chapter lower-thirds + animated MCP terminal card
         - 1:45-2:00  Outro: About card, GitHub repo, MIT CTA
         - global progress bar, fades, encode with H.264 + AAC (faststart)
Output:
    assets/tidylocal-demo-2min.mp4  (1920x1080, 30 fps, H.264 + AAC, 120 s)

Usage:
    python scripts/build_demo_video.py            # full build
    python scripts/build_demo_video.py --frames-only   # skip retime if master exists
Requires: Pillow, numpy, imageio-ffmpeg (bundled ffmpeg binary).
"""

from __future__ import annotations

import json
import math
import os
import re
import subprocess
import sys
import time
import wave
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def _bootstrap_site_packages() -> None:
    """numpy / imageio-ffmpeg may live in the Store Python user site-packages."""
    try:
        import numpy  # noqa: F401
        import imageio_ffmpeg  # noqa: F401
        return
    except ImportError:
        pass
    base = Path(os.environ.get("LOCALAPPDATA", ""))
    for candidate in base.glob(
        "Packages/PythonSoftwareFoundation.Python.3.13_*/LocalCache/local-packages/Python313/site-packages"
    ):
        if (candidate / "numpy").exists():
            sys.path.insert(0, str(candidate))
            return


_bootstrap_site_packages()

import imageio_ffmpeg  # noqa: E402
import numpy as np  # noqa: E402
from PIL import Image, ImageDraw, ImageFilter, ImageFont  # noqa: E402

FRAMES_DIR = ROOT / ".video-frames"
RAW_VIDEO = FRAMES_DIR / "raw" / "walkthrough.webm"
TIMELINE = FRAMES_DIR / "timeline.json"
ABOUT_CARD = FRAMES_DIR / "about-card.png"
MUSIC = FRAMES_DIR / "music.wav"
MASTER_RAW = FRAMES_DIR / "master_raw.mp4"
OUT = ROOT / "assets" / "tidylocal-demo-2min.mp4"

W, H, FPS = 1920, 1080, 30
DURATION = 120.0
HOOK_END = 5.0
OUTRO_START = 105.0
SLOTS = [
    ("onboarding", 5.0, 15.0),
    ("organize", 20.0, 25.0),
    ("tree", 45.0, 15.0),
    ("apply", 60.0, 15.0),
    ("watch", 75.0, 15.0),
    ("engine", 90.0, 15.0),
]

# --------------------------------------------------------------------------- #
# Palette, fonts, small helpers
# --------------------------------------------------------------------------- #
BG = (15, 17, 23)
SURFACE = (24, 27, 36)
SURFACE2 = (30, 34, 46)
SURFACE3 = (37, 42, 57)
LINE = (44, 49, 64)
BRAND = (124, 107, 245)
BRAND2 = (154, 140, 255)
GOOD = (61, 214, 140)
WARN = (245, 183, 89)
BAD = (240, 100, 90)
INK = (242, 244, 248)
INK2 = (195, 200, 212)
INK3 = (139, 147, 167)
BLACK = Image.new("RGB", (W, H), (0, 0, 0))

_FONT_DIR = Path(os.environ.get("WINDIR", "C:/Windows")) / "Fonts"
_FONT_FILES = {
    "ui": ["segoeui.ttf", "DejaVuSans.ttf"],
    "sb": ["seguisb.ttf", "DejaVuSans-Bold.ttf"],
    "b": ["segoeuib.ttf", "DejaVuSans-Bold.ttf"],
    "blk": ["seguibl.ttf", "segoeuib.ttf", "DejaVuSans-Bold.ttf"],
    "mono": ["consola.ttf", "DejaVuSansMono.ttf"],
    "monob": ["consolab.ttf", "DejaVuSansMono-Bold.ttf"],
}
_FONT_CACHE: dict[tuple[str, int], ImageFont.FreeTypeFont] = {}


def font(kind: str, size: int) -> ImageFont.FreeTypeFont:
    key = (kind, size)
    if key not in _FONT_CACHE:
        for name in _FONT_FILES[kind]:
            path = _FONT_DIR / name
            if path.exists():
                _FONT_CACHE[key] = ImageFont.truetype(str(path), size)
                break
        else:
            raise RuntimeError(f"No font found for {kind}")
    return _FONT_CACHE[key]


def rgba(color: tuple[int, int, int], alpha: int = 255) -> tuple[int, int, int, int]:
    return color[0], color[1], color[2], int(alpha)


def clamp(value: float, low: float = 0.0, high: float = 1.0) -> float:
    return max(low, min(high, value))


def lerp(a: float, b: float, p: float) -> float:
    return a + (b - a) * p


def ease_in_out(p: float) -> float:
    p = clamp(p)
    return 4 * p * p * p if p < 0.5 else 1 - pow(-2 * p + 2, 3) / 2


def ease_out(p: float) -> float:
    p = clamp(p)
    return 1 - (1 - p) ** 3


def smoothstep(edge0: float, edge1: float, x: float) -> float:
    if edge1 == edge0:
        return 1.0 if x >= edge1 else 0.0
    p = clamp((x - edge0) / (edge1 - edge0))
    return p * p * (3 - 2 * p)


def measure(text: str, fnt: ImageFont.FreeTypeFont, tracking: float = 0.0) -> float:
    if not tracking:
        return fnt.getlength(text)
    return sum(fnt.getlength(ch) for ch in text) + tracking * max(0, len(text) - 1)


def draw_text(
    draw: ImageDraw.ImageDraw,
    x: float,
    y: float,
    text: str,
    fnt: ImageFont.FreeTypeFont,
    fill: tuple,
    anchor: str = "la",
    tracking: float = 0.0,
) -> float:
    """Draw text; optional manual letter-spacing. Returns the advance width."""
    if tracking:
        cursor = x
        for ch in text:
            draw.text((cursor, y), ch, font=fnt, fill=fill, anchor=anchor)
            cursor += fnt.getlength(ch) + tracking
        return cursor - x
    draw.text((x, y), text, font=fnt, fill=fill, anchor=anchor)
    return fnt.getlength(text)


def text_sprite(
    text: str,
    fnt: ImageFont.FreeTypeFont,
    fill: tuple = INK,
    tracking: float = 0.0,
    pad_x: int = 0,
    pad_y: int = 0,
    shadow: int = 0,
) -> Image.Image:
    """Tight RGBA sprite; text vertically centred on the middle anchor."""
    width = int(math.ceil(measure(text, fnt, tracking))) + pad_x * 2 + 4
    height = fnt.size + pad_y * 2 + 6
    img = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    cy = height / 2
    if shadow:
        draw_text(d, pad_x + 1, cy + shadow, text, fnt, (0, 0, 0, 150), anchor="lm", tracking=tracking)
    draw_text(d, pad_x, cy, text, fnt, fill, anchor="lm", tracking=tracking)
    return img


def gradient_text(text: str, fnt: ImageFont.FreeTypeFont, c1: tuple, c2: tuple, pad: int = 4) -> Image.Image:
    """Horizontal gradient text, anchored on the vertical middle."""
    ascent, descent = fnt.getmetrics()
    width = int(math.ceil(measure(text, fnt))) + pad * 2 + 4
    height = ascent + descent + pad * 2
    mask = Image.new("L", (width, height), 0)
    md = ImageDraw.Draw(mask)
    md.text((pad, pad + ascent), text, font=fnt, fill=255, anchor="ls")
    xs = np.linspace(0.0, 1.0, width, dtype=np.float32)[None, :]
    grad = np.zeros((height, width, 3), np.uint8)
    for channel in range(3):
        grad[..., channel] = np.broadcast_to((c1[channel] + (c2[channel] - c1[channel]) * xs), (height, width)).astype(np.uint8)
    arr = np.dstack([grad, np.array(mask)])
    return Image.fromarray(arr, "RGBA")


def with_alpha(sprite: Image.Image, factor: float) -> Image.Image:
    if factor >= 0.995:
        return sprite
    out = sprite.copy()
    alpha = out.getchannel("A").point(lambda v: int(v * factor + 0.5))
    out.putalpha(alpha)
    return out


def paste_center(canvas: Image.Image, sprite: Image.Image, cx: float, cy: float, alpha: float = 1.0, y_off: int = 0) -> None:
    s = with_alpha(sprite, alpha) if alpha < 0.995 else sprite
    canvas.paste(s, (int(round(cx - s.width / 2)), int(round(cy - s.height / 2)) + y_off), s)


def rounded_with_shadow(
    w: int,
    h: int,
    radius: int,
    fill: tuple,
    border: tuple | None = None,
    border_w: int = 1,
    shadow_alpha: int = 160,
    shadow_offset: int = 10,
    blur: int = 18,
    pad: int = 44,
) -> tuple[Image.Image, int]:
    canvas = Image.new("RGBA", (w + pad * 2, h + pad * 2), (0, 0, 0, 0))
    if shadow_alpha > 0:
        shadow = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
        ds = ImageDraw.Draw(shadow)
        ds.rounded_rectangle((pad, pad + shadow_offset, pad + w, pad + h + shadow_offset), radius + 2, fill=(0, 0, 0, shadow_alpha))
        shadow = shadow.filter(ImageFilter.GaussianBlur(blur))
        canvas = Image.alpha_composite(canvas, shadow)
    body = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    db = ImageDraw.Draw(body)
    db.rounded_rectangle((0, 0, w - 1, h - 1), radius, fill=fill, outline=border, width=border_w if border else 0)
    canvas.alpha_composite(body, (pad, pad))
    return canvas, pad


def make_background(glows: list[tuple[float, float, float, tuple, float]], dots: bool = True, dot_step: int = 42) -> Image.Image:
    """Dark radial-glow backdrop with a faint dot grid."""
    yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
    base = np.zeros((H, W, 3), np.float32)
    base[:] = BG
    for cx, cy, radius, color, strength in glows:
        dist = np.sqrt((xx - cx) ** 2 + (yy - cy) ** 2) / radius
        falloff = np.clip(1.0 - dist, 0.0, 1.0) ** 2 * strength
        for channel in range(3):
            base[..., channel] += (color[channel] - base[..., channel]) * falloff
    img = Image.fromarray(np.clip(base, 0, 255).astype(np.uint8), "RGB").convert("RGBA")
    if dots:
        overlay = Image.new("RGBA", (W, H), (0, 0, 0, 0))
        od = ImageDraw.Draw(overlay)
        for gy in range(24, H, dot_step):
            for gx in range(24, W, dot_step):
                od.ellipse((gx - 1, gy - 1, gx + 1, gy + 1), fill=(255, 255, 255, 14))
        img = Image.alpha_composite(img, overlay)
    return img.convert("RGB")


def draw_sparkle(draw: ImageDraw.ImageDraw, cx: float, cy: float, radius: float, fill: tuple) -> None:
    """Four-point sparkle used by the TidyLocal mark."""
    inner = radius * 0.30
    points = []
    for index in range(8):
        angle = -math.pi / 2 + index * math.pi / 4
        r = radius if index % 2 == 0 else inner
        points.append((cx + math.cos(angle) * r, cy + math.sin(angle) * r))
    draw.polygon(points, fill=fill)


def logo_mark(size: int) -> Image.Image:
    """Brand app icon: purple diagonal gradient tile with a white sparkle."""
    arr = np.zeros((size, size, 4), np.uint8)
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32)
    p = np.clip((xx + yy) / (2 * size - 2), 0, 1)
    c1, c2 = (132, 116, 250), (79, 70, 229)
    for channel in range(3):
        arr[..., channel] = (c1[channel] + (c2[channel] - c1[channel]) * p).astype(np.uint8)
    arr[..., 3] = 255
    tile = Image.fromarray(arr, "RGBA")
    mask = Image.new("L", (size, size), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, size - 1, size - 1), int(size * 0.27), fill=255)
    tile.putalpha(mask)
    draw = ImageDraw.Draw(tile)
    draw_sparkle(draw, size * 0.47, size * 0.46, size * 0.30, (255, 255, 255, 255))
    draw_sparkle(draw, size * 0.74, size * 0.72, size * 0.11, (255, 255, 255, 220))
    # soft top highlight
    hl = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    hd = ImageDraw.Draw(hl)
    hd.rounded_rectangle((size * 0.08, size * 0.06, size * 0.92, size * 0.52), int(size * 0.22), fill=(255, 255, 255, 26))
    hl = hl.filter(ImageFilter.GaussianBlur(size * 0.05))
    hl.putalpha(Image.composite(hl.getchannel("A"), Image.new("L", (size, size), 0), mask))
    tile = Image.alpha_composite(tile, hl)
    return tile


# --------------------------------------------------------------------------- #
# 1. Retime the raw walkthrough into the exact 100 s middle section
# --------------------------------------------------------------------------- #
def ffmpeg() -> str:
    return imageio_ffmpeg.get_ffmpeg_exe()


def run(cmd: list[str], capture: bool = True) -> subprocess.CompletedProcess:
    result = subprocess.run(cmd, capture_output=capture, text=True)
    if result.returncode != 0:
        sys.stderr.write((result.stderr or "")[-3000:])
        raise RuntimeError(f"Command failed ({result.returncode}): {' '.join(cmd[:6])} ...")
    return result


def probe_video(path: Path) -> tuple[float, float]:
    result = subprocess.run([ffmpeg(), "-hide_banner", "-i", str(path)], capture_output=True, text=True)
    info = result.stderr
    duration_match = re.search(r"Duration: (\d+):(\d+):([\d.]+)", info)
    fps_match = re.search(r"([\d.]+) fps", info)
    duration = 0.0
    if duration_match:
        h, m, s = duration_match.groups()
        duration = int(h) * 3600 + int(m) * 60 + float(s)
    fps = float(fps_match.group(1)) if fps_match else 25.0
    return duration, fps


def detect_cursor_frame(video: Path, fps: float) -> float:
    """Find the first frame where the injected white cursor appears (timeline zero)."""
    cmd = [
        ffmpeg(), "-v", "error", "-ss", "0", "-t", "8", "-i", str(video),
        "-vf", "crop=64:64:1838:1012,format=rgb24", "-f", "rawvideo", "-",
    ]
    process = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    frame_bytes = 64 * 64 * 3
    assert process.stdout is not None
    index = 0
    found = None
    while True:
        chunk = process.stdout.read(frame_bytes)
        if len(chunk) < frame_bytes:
            break
        pixels = np.frombuffer(chunk, np.uint8).reshape(64, 64, 3)
        whites = int(((pixels > 232).all(axis=2)).sum())
        if whites >= 4:
            found = index
            break
        index += 1
    process.kill()
    if found is None:
        raise RuntimeError("Could not find the cursor frame — was the recording made with cursor injection?")
    return found / fps + 0.02


def build_master_raw(timeline: dict) -> None:
    raw_duration, raw_fps = probe_video(RAW_VIDEO)
    v0 = detect_cursor_frame(RAW_VIDEO, raw_fps)
    print(f"raw: {raw_duration:.2f}s @ {raw_fps:g} fps, timeline zero at {v0:.3f}s")
    scenes = {scene["name"]: scene for scene in timeline["scenes"]}

    cmd = [ffmpeg(), "-y", "-v", "error"]
    filters = []
    labels = []
    for index, (name, _start, target) in enumerate(SLOTS):
        scene = scenes[name]
        raw_in = v0 + scene["start"]
        raw_len = scene["end"] - scene["start"]
        speed = raw_len / target
        cmd += ["-ss", f"{raw_in:.3f}", "-t", f"{raw_len:.3f}", "-i", str(RAW_VIDEO)]
        filters.append(
            f"[{index}:v]setpts=(PTS-STARTPTS)/{speed:.6f},fps=30,"
            f"scale=1920:1080:flags=lanczos,format=yuv420p,"
            f"tpad=stop_mode=clone:stop_duration=0.4,trim=duration={target},setpts=PTS-STARTPTS[v{index}]"
        )
        labels.append(f"[v{index}]")
        print(f"  {name:<11} raw {raw_in:7.2f}-{raw_in + raw_len:7.2f}  live {raw_len:5.2f}s -> {target:4.1f}s (speed {speed:.3f})")
    filters.append(f"{''.join(labels)}concat=n={len(SLOTS)}:v=1:a=0[outv]")
    cmd += [
        "-filter_complex", ";".join(filters), "-map", "[outv]",
        "-c:v", "libx264", "-preset", "fast", "-crf", "15", "-pix_fmt", "yuv420p",
        "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv",
        "-r", "30", "-g", "60", "-movflags", "+faststart", "-an", str(MASTER_RAW),
    ]
    run(cmd)
    duration, _ = probe_video(MASTER_RAW)
    print(f"master raw retimed: {MASTER_RAW.name} ({duration:.2f}s, {MASTER_RAW.stat().st_size / 1e6:.1f} MB)")


# --------------------------------------------------------------------------- #
# 2. Music bed: original ambient synth / lo-fi loop synthesized with numpy
# --------------------------------------------------------------------------- #
def synth_music(path: Path, duration: float = DURATION) -> None:
    sr = 44100
    total = int(duration * sr)
    rng = np.random.default_rng(117)
    beat = 60.0 / 80.0  # 80 BPM
    bar = beat * 4
    bars = int(round(duration / bar))

    def midi_freq(note: float) -> float:
        return 440.0 * 2 ** ((note - 69) / 12)

    # Each chord: (bass root midi, pad voicing, bell arpeggio voicing)
    chords = [
        (45, [57, 60, 64, 67, 71], [69, 72, 76, 79, 83]),  # Am9
        (41, [53, 57, 60, 64, 67], [65, 69, 72, 76, 79]),  # Fmaj9
        (36, [60, 64, 67, 71, 74], [72, 76, 79, 83, 86]),  # Cmaj9
        (43, [55, 59, 62, 64, 69], [67, 71, 74, 76, 81]),  # G6/9
    ]

    def add(buffer: np.ndarray, start: float, wave: np.ndarray) -> None:
        i0 = max(0, int(round(start * sr)))
        i1 = min(len(buffer), i0 + len(wave))
        if i1 > i0:
            buffer[i0:i1] += wave[: i1 - i0]

    pad_l = np.zeros(total + sr)
    pad_r = np.zeros(total + sr)
    bass = np.zeros(total + sr)
    arp = np.zeros(total + sr)
    perc_l = np.zeros(total + sr)
    perc_r = np.zeros(total + sr)
    fx_l = np.zeros(total + sr)
    fx_r = np.zeros(total + sr)

    def pad_voice(freq: float, dur: float, detune: float, phase: float) -> np.ndarray:
        n = int(dur * sr)
        t = np.arange(n, dtype=np.float32) / sr
        f = freq * 2 ** (detune / 1200)
        vib = 0.20 * np.sin(2 * np.pi * 0.16 * t + phase)
        ph = 2 * np.pi * f * t + phase + vib
        wave = np.sin(ph) + 0.24 * np.sin(2 * ph + 0.4) + 0.07 * np.sin(3 * ph + 1.1)
        attack = np.clip(t / 1.2, 0, 1) ** 2
        release = np.clip((dur - t) / 1.6, 0, 1) ** 1.5
        return (wave * attack * release).astype(np.float32)

    def pluck(freq: float, decay: float = 4.4, dur: float = 1.5) -> np.ndarray:
        n = int(dur * sr)
        t = np.arange(n, dtype=np.float32) / sr
        env = np.clip(t / 0.006, 0, 1) * np.exp(-t * decay) * np.clip((dur - t) / 0.25, 0, 1)
        wave = (
            np.sin(2 * np.pi * freq * t)
            + 0.30 * np.exp(-t * 9) * np.sin(4 * np.pi * freq * t)
            + 0.09 * np.exp(-t * 14) * np.sin(6 * np.pi * freq * t)
        )
        return (wave * env).astype(np.float32)

    def bass_note(freq: float, dur: float) -> np.ndarray:
        n = int(dur * sr)
        t = np.arange(n, dtype=np.float32) / sr
        env = np.clip(t / 0.03, 0, 1) * np.exp(-t * 0.5) * np.clip((dur - t) / 0.3, 0, 1)
        return ((np.sin(2 * np.pi * freq * t) + 0.18 * np.sin(4 * np.pi * freq * t)) * env).astype(np.float32)

    def kick(amp: float, f0: float = 104.0, f1: float = 43.0) -> np.ndarray:
        n = int(0.55 * sr)
        t = np.arange(n, dtype=np.float32) / sr
        freq = f1 + (f0 - f1) * np.exp(-t * 28)
        phase = 2 * np.pi * np.cumsum(freq) / sr
        return (np.sin(phase) * np.exp(-t * 13.5) * np.clip(t / 0.004, 0, 1) * amp).astype(np.float32)

    def tick(amp: float, decay: float = 60.0, dur: float = 0.085) -> np.ndarray:
        n = int(dur * sr)
        noise = rng.standard_normal(n).astype(np.float32)
        noise = np.concatenate([[0.0], np.diff(noise)]).astype(np.float32)
        t = np.arange(n, dtype=np.float32) / sr
        return noise * np.exp(-t * decay) * amp

    arp_pattern = [0, 2, 3, 1, 4, 2, 3, 1]
    arp_velocity = [0.95, 0.52, 0.72, 0.48, 0.88, 0.50, 0.66, 0.44]

    for bar_index in range(bars + 1):
        start = bar_index * bar
        if start >= duration + 0.5:
            break
        root, pad_notes, arp_notes = chords[bar_index % 4]

        for note in pad_notes:
            freq = midi_freq(note)
            voice_a = pad_voice(freq, bar + 1.7, -3.2, rng.uniform(0, 6.28))
            voice_b = pad_voice(freq, bar + 1.7, 3.2, rng.uniform(0, 6.28))
            add(pad_l, start, 0.050 * voice_a + 0.020 * voice_b)
            add(pad_r, start, 0.020 * voice_a + 0.050 * voice_b)

        # bass: sustained root plus a soft push on beat 3
        add(bass, start, 0.150 * bass_note(midi_freq(root), 1.7))
        add(bass, start + beat * 2, 0.090 * bass_note(midi_freq(root), 1.35))

        # percussion: soft lo-fi kick + shaker ticks
        add(perc_l, start, 0.150 * kick(1.0))
        add(perc_r, start, 0.150 * kick(1.0))
        add(perc_l, start + beat * 2, 0.085 * kick(1.0))
        add(perc_r, start + beat * 2, 0.085 * kick(1.0))
        for eighth in range(8):
            when = start + eighth * beat * 0.5
            amp = 0.020 if eighth % 2 else 0.012
            if bar_index % 8 == 7 and eighth in (5, 7):
                continue
            grain = tick(amp * rng.uniform(0.8, 1.15))
            if eighth % 2:
                add(perc_l, when, 0.55 * grain)
                add(perc_r, when, 0.85 * grain)
            else:
                add(perc_l, when, 0.85 * grain)
                add(perc_r, when, 0.55 * grain)

        # bell-ish arpeggio in eighth notes (rests every fourth bar)
        for eighth in range(8):
            if bar_index % 4 == 3 and eighth in (6, 7):
                continue
            note = arp_notes[arp_pattern[eighth]]
            when = start + eighth * beat * 0.5 + float(rng.uniform(-0.006, 0.006))
            amp = 0.066 * arp_velocity[eighth] * float(rng.uniform(0.88, 1.05))
            add(arp, max(0.0, when), amp * pluck(midi_freq(note + 12)))

    # stereo ping-pong echoes for the arpeggio
    def echo(buffer: np.ndarray, seconds: float, gain: float) -> np.ndarray:
        shift = int(seconds * sr)
        out = np.zeros_like(buffer)
        out[shift:] = buffer[:-shift] * gain
        return out

    arp_l = arp + echo(arp, beat * 0.5, 0.34) + echo(arp, beat * 1.5, 0.16) + echo(arp, beat * 2.5, 0.07)
    arp_r = arp + echo(arp, beat * 0.75, 0.34) + echo(arp, beat * 1.75, 0.16) + echo(arp, beat * 2.75, 0.07)

    # transition FX: gentle riser + low impact at the section cuts and hook headline
    def riser(end_time: float, length: float = 0.9, amp: float = 0.028) -> None:
        n = int(length * sr)
        t = np.arange(n, dtype=np.float32) / sr
        noise = rng.standard_normal(n).astype(np.float32)
        noise = np.concatenate([[0.0], np.diff(noise)]).astype(np.float32)
        env = (t / length) ** 2.4
        sweep_f = 180 + 520 * (t / length) ** 2
        sweep = np.sin(2 * np.pi * np.cumsum(sweep_f) / sr) * 0.35
        wave = ((noise * 0.7 + sweep) * env * amp).astype(np.float32)
        add(fx_l, end_time - length, wave)
        add(fx_r, end_time - length, wave * 0.9)

    def impact(at: float, amp: float = 0.15) -> None:
        n = int(1.1 * sr)
        t = np.arange(n, dtype=np.float32) / sr
        low = np.sin(2 * np.pi * 52 * t + 0.8 * np.sin(2 * np.pi * 2 * t)) * np.exp(-t * 5.5)
        burst = rng.standard_normal(n).astype(np.float32)
        burst = np.concatenate([[0.0], np.diff(burst)]).astype(np.float32) * np.exp(-t * 18) * 0.25
        wave = ((low + burst) * np.clip(t / 0.008, 0, 1) * amp).astype(np.float32)
        add(fx_l, at, wave)
        add(fx_r, at, wave)

    for cut in (5.0, 105.0):
        riser(cut, 0.95, 0.030)
        impact(cut, 0.14)
    impact(2.35, 0.11)

    # -------- mix, master, fades
    mix_l = pad_l * 1.0 + arp_l * 1.0 + bass * 0.95 + perc_l + fx_l
    mix_r = pad_r * 1.0 + arp_r * 1.0 + bass * 0.95 + perc_r + fx_r
    mix_l = mix_l[:total]
    mix_r = mix_r[:total]

    # Remove DC and apply a gentle high-pass (one-pole) on the master.
    for channel in (mix_l, mix_r):
        channel -= channel.mean()
    stereo = np.stack([mix_l, mix_r], axis=1)

    fade_in = np.clip(np.arange(total, dtype=np.float32) / (1.4 * sr), 0, 1) ** 1.5
    out_len = int(3.2 * sr)
    fade_out = np.ones(total, dtype=np.float32)
    fade_out[-out_len:] = np.cos(np.linspace(0, np.pi / 2, out_len)) ** 1.6
    stereo *= (fade_in * fade_out)[:, None]

    rms = float(np.sqrt(np.mean(stereo ** 2)))
    target_rms = 0.072
    stereo *= target_rms / max(rms, 1e-9)
    # soft limiter for occasional peaks
    stereo = np.tanh(stereo * 1.15) / 1.15
    peak = float(np.max(np.abs(stereo)))
    print(f"music: rms {target_rms:.3f} ({20 * math.log10(target_rms):.1f} dBFS), peak {peak:.3f}, {duration:.0f}s")

    pcm = (np.clip(stereo, -1, 1) * 32767.0).astype("<i2")
    with wave.open(str(path), "wb") as handle:
        handle.setnchannels(2)
        handle.setsampwidth(2)
        handle.setframerate(sr)
        handle.writeframes(pcm.tobytes())


# --------------------------------------------------------------------------- #
# 3a. Chapter lower-thirds (0:05 - 1:45)
# --------------------------------------------------------------------------- #
CHAPTERS = [
    dict(
        id="onboarding", start=5.0, end=20.0, num="01", kicker="FIRST-RUN PRIVACY",
        title="100% Local-First • Zero Cloud Uploads • <21MB Rust Binary",
        sub="No account  ·  no telemetry  ·  every move stays on this machine",
    ),
    dict(
        id="organize", start=20.0, end=45.0, num="02", kicker="ORGANIZE WORKSPACE",
        title="AI-renamed PDFs/DOCX + Zero-AI EXIF camera photo sorting",
        sub="Zero-AI EXIF sort → Photos/2026/2026-03/  ·  EXIF DateTimeOriginal + camera model",
    ),
    dict(
        id="tree", start=45.0, end=60.0, num="03", kicker="FOLDER TREE & DEDUPE",
        title="Preview exact folder structure & clean duplicates safely",
        sub="Resulting tree before anything moves  ·  SHA-256 duplicates → OS Trash, original kept",
    ),
    dict(
        id="apply", start=60.0, end=75.0, num="04", kicker="APPLY & UNDO",
        title="Made a mistake? Roll back any batch in one click",
        sub="Every batch logged in local SQLite  ·  undo restores files and removes empty folders",
    ),
    dict(
        id="watch", start=75.0, end=90.0, num="05", kicker="WATCH MODE & COMMAND PALETTE",
        title="Auto-organizes new downloads in real time",
        sub="2s debounce ignores .part / .crdownload / .tmp  ·  Ctrl/Cmd+K runs any command",
    ),
    dict(
        id="engine", start=90.0, end=103.35, num="06", kicker="3-TIER ENGINE & MCP SERVER",
        title="Works on any PC — Rules, Ollama, or Cloud API",
        sub="tidylocal --mcp  ·  2 tools for Claude Desktop & Cursor  ·  dry-run by default",
    ),
]
PANEL_X_RIGHT = 1872
PANEL_BOTTOM = 990
PANEL_MAX_CONTENT = 880


def build_chapter_panel(ch: dict) -> dict:
    f_kick = font("sb", 14)
    f_sub = font("mono", 16)
    title_size = 28
    while measure(ch["title"], font("b", title_size)) > PANEL_MAX_CONTENT and title_size > 20:
        title_size -= 1
    f_title = font("b", title_size)

    kicker = f"{ch['num']} / 06   ·   {ch['kicker']}"
    kick_w = measure(kicker, f_kick, 2.1)
    title_w = measure(ch["title"], f_title)
    sub_w = measure(ch["sub"], f_sub)
    content_w = max(kick_w, title_w, sub_w)

    pad_l, pad_r, height = 40, 34, 108
    width = int(pad_l + content_w + pad_r)
    canvas, pad = rounded_with_shadow(
        width, height, 18, (12, 14, 22, 238), border=(124, 107, 245, 84), shadow_alpha=170, shadow_offset=8, blur=18, pad=44
    )
    d = ImageDraw.Draw(canvas)
    # accent bar
    d.rounded_rectangle((pad + 14, pad + 18, pad + 18, pad + height - 18), 2, fill=rgba(BRAND2, 255))
    # kicker / title / sub
    draw_text(d, pad + pad_l - 4, pad + 24, kicker, f_kick, rgba(BRAND2, 255), anchor="lm", tracking=2.1)
    draw_text(d, pad + pad_l - 5, pad + 56, ch["title"], f_title, rgba(INK, 255), anchor="lm")
    draw_text(d, pad + pad_l - 4, pad + 87, ch["sub"], f_sub, rgba((150, 158, 178)), anchor="lm")

    ch["sprite"] = canvas
    ch["pad"] = pad
    ch["paste_x"] = PANEL_X_RIGHT - width - pad
    ch["paste_y"] = PANEL_BOTTOM - height - pad
    ch["_cache"] = {}
    return ch


def draw_chapters(img: Image.Image, t: float) -> None:
    for ch in CHAPTERS:
        if not ch["start"] + 0.22 <= t <= ch["end"]:
            if ch["start"] <= t and ch["_cache"]:
                ch["_cache"].clear()
            continue
        in_p = clamp((t - (ch["start"] + 0.22)) / 0.5)
        out_p = clamp((ch["end"] - t) / 0.42)
        alpha = min(ease_out(in_p), ease_in_out(out_p))
        if alpha <= 0.004:
            continue
        y_off = int((1 - ease_out(in_p)) * 26)
        key = (round(alpha * 100), y_off)
        cached = ch["_cache"].get(key)
        if cached is None:
            sprite = with_alpha(ch["sprite"], alpha)
            cached = (sprite, ch["paste_x"], ch["paste_y"] + y_off)
            ch["_cache"][key] = cached
        img.paste(cached[0], (cached[1], cached[2]), cached[0])


# --------------------------------------------------------------------------- #
# 3b. MCP terminal card shown during the engine chapter (1:30 - 1:45)
# --------------------------------------------------------------------------- #
MCP_X, MCP_Y, MCP_W, MCP_H = 1512, 108, 366, 252
MCP_LINES = [
    # (start_local, prefix, body, tail, has_check)
    (0.70, "$ ", "tidylocal --mcp", "", False),
    (1.95, "> ", "initialize", "  tidylocal 0.1.0", True),
    (2.95, "> ", "tools/list", "  2 tools", True),
    (3.95, "> ", "scan_and_preview", "  17 → 13", False),
    (5.10, "> ", "organize_folder", "  confirm · 12 moved", True),
]
MCP_STATUS_AT = 6.60
MCP_VISIBLE = (0.45, 13.15)


def build_mcp_base() -> Image.Image:
    canvas, _pad = rounded_with_shadow(
        MCP_W, MCP_H, 16, (13, 15, 23, 240), border=(124, 107, 245, 96), shadow_alpha=170, shadow_offset=8, blur=16, pad=36
    )
    d = ImageDraw.Draw(canvas)
    for index, color in enumerate(((255, 95, 87), (254, 188, 46), (40, 200, 64))):
        d.ellipse((20 + index * 17, 17, 30 + index * 17, 27), fill=rgba(color, 255))
    draw_text(d, 80, 22, "tidylocal --mcp", font("monob", 13), rgba(INK2, 255), anchor="lm")
    tag = "stdio"
    tw = measure(tag, font("mono", 11))
    d.rounded_rectangle((MCP_W - 18 - tw - 14, 12, MCP_W - 18, 32), 6, fill=rgba(SURFACE3, 255), outline=rgba(LINE, 255))
    draw_text(d, MCP_W - 18 - tw - 7, 22, tag, font("mono", 11), rgba(INK3, 255), anchor="lm")
    d.line((16, 42, MCP_W - 16, 42), fill=rgba(LINE, 200), width=1)
    # status row at the bottom
    d.line((16, MCP_H - 40, MCP_W - 16, MCP_H - 40), fill=rgba(LINE, 150), width=1)
    return canvas, 36


MCP_BASE: tuple[Image.Image, int] | None = None


def draw_check(d: ImageDraw.ImageDraw, cx: float, cy: float, color: tuple, size: float = 5.0) -> None:
    d.line([(cx - size, cy), (cx - size * 0.25, cy + size * 0.75), (cx + size, cy - size * 0.8)], fill=color, width=2, joint="curve")


def draw_mcp(img: Image.Image, t: float) -> None:
    global MCP_BASE
    local = t - 90.0
    start, end = MCP_VISIBLE
    if not (start <= local <= end):
        return
    if MCP_BASE is None:
        MCP_BASE = build_mcp_base()
    base, pad = MCP_BASE
    alpha = min(ease_out(clamp((local - start) / 0.45)), ease_in_out(clamp((end - local) / 0.4)))
    if alpha <= 0.004:
        return
    y_off = int((1 - ease_out(clamp((local - start) / 0.45))) * 18)
    card = base.copy()
    d = ImageDraw.Draw(card)
    f = font("mono", 13)
    x0 = pad + 16
    y = pad + 60
    line_h = 27
    caret: tuple[float, float] | None = None
    for line_start, prefix, body, tail, has_check in MCP_LINES:
        typed = int(clamp((local - line_start) * 52.0, 0, 999) * 1) if local >= line_start else 0
        total_chars = len(prefix) + len(body) + len(tail)
        n = min(typed, total_chars)
        if n > 0:
            cursor_x = x0
            remaining = n
            for segment, color in (
                (prefix, BRAND2),
                (body, INK if local >= line_start + 0.1 else INK2),
                (tail, (170, 178, 198)),
            ):
                if remaining <= 0:
                    break
                part = segment[:remaining]
                cursor_x += draw_text(d, cursor_x, y, part, f, rgba(color, 255), anchor="lm")
                remaining -= len(part)
            if 0 < n < total_chars:
                caret = (cursor_x + 2, y)
            if n >= total_chars and has_check:
                check_x = x0 + measure(prefix + body + tail, f) + 14
                draw_check(d, check_x, y + 1, rgba(GOOD, 255), 4.6)
        y += line_h
    if caret:
        d.rectangle((caret[0], caret[1] - 8, caret[0] + 7, caret[1] + 8), fill=rgba(BRAND2, 230))
    # status line
    status_y = pad + MCP_H - 21
    if local >= MCP_STATUS_AT:
        pulse = 0.55 + 0.45 * math.sin((local - MCP_STATUS_AT) * 4.0)
        d.ellipse((x0, status_y - 4, x0 + 8, status_y + 4), fill=rgba(GOOD, int(140 + 110 * pulse)))
        draw_text(d, x0 + 16, status_y, "MCP server ready on stdio", font("mono", 12), rgba(INK2, 255), anchor="lm")
        right = "2 tools"
        draw_text(d, pad + MCP_W - 16 - measure(right, font("mono", 12)), status_y, right, font("mono", 12), rgba(INK3, 255), anchor="lm")
    else:
        draw_text(d, x0, status_y, "starting stdio server…", font("mono", 12), rgba(INK3, 255), anchor="lm")
    paste = with_alpha(card, alpha)
    img.paste(paste, (MCP_X - pad, MCP_Y - pad + y_off), paste)


# --------------------------------------------------------------------------- #
# 3c. Hook (0:00 - 0:05)
# --------------------------------------------------------------------------- #
WIN_X, WIN_Y, WIN_W, WIN_H = 280, 150, 1360, 680
TITLE_H = 54
KIND_STYLE = {
    "pdf": ((240, 100, 90), "PDF"),
    "img": ((61, 214, 140), "IMG"),
    "doc": ((91, 141, 239), "DOC"),
    "txt": ((150, 160, 180), "TXT"),
    "md": ((150, 160, 180), "MD"),
    "csv": ((61, 214, 140), "CSV"),
    "xls": ((61, 214, 140), "XLS"),
    "zip": ((245, 183, 89), "ZIP"),
    "exe": ((150, 156, 172), "EXE"),
    "dl": ((245, 183, 89), "DL"),
}
HEROES = [
    dict(orig="scan_0042.pdf", kind="pdf", col=0, row=0, new="2026-03-02 Invoice.pdf"),
    dict(orig="report (1).pdf", kind="pdf", col=0, row=1, new="2026-04-12 Report.pdf"),
    dict(orig="contract_draft_final_v2.docx", kind="doc", col=0, row=2, new="2026-02-27 Contract.docx"),
    dict(orig="resume_final_v3.docx", kind="doc", col=0, row=3, new="2026-12-15 Resume.docx"),
    dict(orig="receipt_2026-02-18.pdf", kind="pdf", col=0, row=4, new="2026-02-18 Receipt.pdf"),
    dict(orig="IMG_4821.jpg", kind="img", col=1, row=0, new="2026-03-21 IMG 4821 - Canon EOS R6.jpg"),
    dict(orig="IMG_20260315_1420.jpg", kind="img", col=1, row=1, new="2026-03-15 IMG 1420 - Canon EOS R6.jpg"),
    dict(orig="expenses_2026.csv", kind="csv", col=2, row=0, new="2026-01-08 Expense.csv"),
    dict(orig="screenshot (14).png", kind="img", col=3, row=0, new="2026-05-11 Screenshot.png"),
]
EXTRAS = [
    dict(orig="report.pdf", kind="pdf"),
    dict(orig="lecture_notes_week3.md", kind="md"),
    dict(orig="notes_meeting (2).txt", kind="txt"),
    dict(orig="setup_installer (1).exe", kind="exe"),
    dict(orig="ubuntu-24.04.iso.crdownload", kind="dl"),
    dict(orig="untitled.zip", kind="zip"),
    dict(orig="IMG_4821 (1).jpg", kind="img"),
    dict(orig="report_final_v2 (3).pdf", kind="pdf"),
    dict(orig="Q3 report old.xlsx", kind="xls"),
]
CARD_LAYOUT = [
    dict(x=40, y=28, w=420, h=566, title="Documents", note="5 files"),
    dict(x=470, y=28, w=420, h=566, title="Photos/2026/2026-03", note="2 files"),
    dict(x=900, y=28, w=380, h=268, title="Finance/Expenses", note="1 file"),
    dict(x=900, y=326, w=380, h=268, title="Pictures/Screenshots", note="1 file"),
]
CHIP_H = 44


def chip_raw_sprite(label: str, kind: str) -> Image.Image:
    color, tag = KIND_STYLE[kind]
    f_label = font("mono", 15)
    f_tag = font("monob", 8)
    w = int(56 + math.ceil(measure(label, f_label)) + 10)
    img = Image.new("RGBA", (w, CHIP_H), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle((0, 0, w - 1, CHIP_H - 1), 11, fill=(31, 35, 47, 247), outline=(60, 66, 84, 255), width=1)
    d.rounded_rectangle((10, 10, 34, 34), 7, fill=rgba(color, 40), outline=rgba(color, 120), width=1)
    d.text((22, 22), tag, font=f_tag, fill=rgba(color, 255), anchor="mm")
    d.text((44, 22), label, font=f_label, fill=rgba(INK2, 255), anchor="lm")
    return img


def chip_new_sprite(label: str, kind: str, width: int) -> Image.Image:
    color, tag = KIND_STYLE[kind]
    f_label = font("mono", 14)
    f_tag = font("monob", 8)
    img = Image.new("RGBA", (width, CHIP_H), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle((0, 0, width - 1, CHIP_H - 1), 11, fill=(23, 27, 38, 250), outline=(50, 56, 74, 255), width=1)
    d.rounded_rectangle((10, 11, 32, 33), 7, fill=rgba(color, 38), outline=rgba(color, 110), width=1)
    d.text((21, 22), tag, font=f_tag, fill=rgba(color, 255), anchor="mm")
    d.text((42, 22), label, font=f_label, fill=rgba(INK, 255), anchor="lm")
    cx, cy = width - 21, CHIP_H / 2
    d.ellipse((cx - 8, cy - 8, cx + 8, cy + 8), fill=rgba(GOOD, 44), outline=rgba(GOOD, 255), width=1)
    draw_check(d, cx, cy + 0.5, rgba(GOOD, 255), 4.4)
    return img


def card_sprite(card: dict) -> Image.Image:
    w, h = card["w"], card["h"]
    img = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle((0, 0, w - 1, h - 1), 16, fill=(15, 18, 27, 244), outline=(45, 50, 66, 255), width=1)
    # folder glyph
    d.rounded_rectangle((18, 15, 35, 21), 2, fill=rgba(BRAND2, 235))
    d.rounded_rectangle((18, 19, 38, 33), 3, fill=rgba(BRAND2, 235))
    d.text((48, 24), card["title"], font=font("sb", 16), fill=rgba(INK, 255), anchor="lm")
    note_w = measure(card["note"], font("ui", 13))
    d.text((w - 18 - note_w, 24), card["note"], font=font("ui", 13), fill=rgba(INK3, 255), anchor="lm")
    d.line((14, 46, w - 14, 46), fill=rgba((255, 255, 255), 16), width=1)
    return img


def window_sprite() -> Image.Image:
    canvas, pad = rounded_with_shadow(
        WIN_W, WIN_H, 24, (18, 21, 31, 255), border=(50, 56, 73, 255), shadow_alpha=190, shadow_offset=16, blur=26, pad=60
    )
    d = ImageDraw.Draw(canvas)
    ox, oy = pad, pad
    for index, color in enumerate(((255, 95, 87), (254, 188, 46), (40, 200, 64))):
        d.ellipse((ox + 26 + index * 22, oy + 21, ox + 38 + index * 22, oy + 33), fill=rgba(color, 255))
    x = ox + 100
    x += draw_text(d, x, oy + 27, "Messy_Downloads", font("sb", 19), rgba(INK, 255), anchor="lm")
    draw_text(d, x + 2, oy + 28, " — 42 items, zero folders", font("ui", 17), rgba(INK3, 255), anchor="lm")
    d.line((ox, oy + TITLE_H, ox + WIN_W, oy + TITLE_H), fill=rgba(LINE, 255), width=1)
    return canvas, pad


def hook_sprites() -> dict:
    bg = make_background(
        [(420, 250, 980, (124, 107, 245), 0.30), (1500, 860, 820, (79, 70, 229), 0.22), (960, 540, 1200, (30, 34, 60), 0.25)],
        dots=True,
    )
    base = bg.copy()
    window, win_pad = window_sprite()
    base.paste(window, (WIN_X - win_pad, WIN_Y - win_pad), window)

    rng = np.random.default_rng(11)
    content_w, content_h = WIN_W, WIN_H - TITLE_H
    chips: list[dict] = []

    # Chaos positions for extras, then heroes on top.
    all_items = [("extra", item) for item in EXTRAS] + [("hero", item) for item in HEROES]
    for kind, item in all_items:
        sprite = chip_raw_sprite(item["orig"], item["kind"])
        if kind == "hero":
            card = CARD_LAYOUT[item["col"]]
            slot_w = card["w"] - 32
            slot_x = card["x"] + 16
            slot_y = card["y"] + 60 + item["row"] * 54
            new_sprite = chip_new_sprite(item["new"], item["kind"], slot_w)
            chaos_x = float(rng.uniform(30, content_w - sprite.width - 30))
            chaos_y = float(rng.uniform(26, content_h - CHIP_H - 20))
            chips.append(
                dict(
                    hero=True, sprite=sprite, new_sprite=new_sprite,
                    chaos=(chaos_x + sprite.width / 2, chaos_y + CHIP_H / 2),
                    slot=(slot_x + slot_w / 2, slot_y + CHIP_H / 2),
                    rot=float(rng.uniform(-16, 16)), col=item["col"],
                )
            )
        else:
            chaos_x = float(rng.uniform(30, content_w - sprite.width - 30))
            chaos_y = float(rng.uniform(26, content_h - CHIP_H - 20))
            col = int(rng.integers(0, 4))
            chips.append(
                dict(
                    hero=False, sprite=sprite, new_sprite=None,
                    chaos=(chaos_x + sprite.width / 2, chaos_y + CHIP_H / 2),
                    slot=(chaos_x + sprite.width / 2, chaos_y + CHIP_H / 2),
                    rot=float(rng.uniform(-20, 20)), col=col,
                )
            )

    cards = [card_sprite(card) for card in CARD_LAYOUT]

    # "Before / After" chips in the window title bar
    f_state = font("sb", 12)
    before_txt = "BEFORE  ·  0 FOLDERS"
    after_txt = "AFTER  ·  ORGANIZED"
    bw = int(measure(before_txt, f_state, 1.6) + 40)
    before = Image.new("RGBA", (bw, 28), (0, 0, 0, 0))
    db = ImageDraw.Draw(before)
    db.rounded_rectangle((0, 0, bw - 1, 27), 14, fill=rgba(WARN, 26), outline=rgba(WARN, 110), width=1)
    db.ellipse((14, 10, 22, 18), fill=rgba(WARN, 255))
    draw_text(db, 30, 14, before_txt, f_state, rgba(WARN, 255), anchor="lm", tracking=1.6)
    after = Image.new("RGBA", (bw, 28), (0, 0, 0, 0))
    da = ImageDraw.Draw(after)
    da.rounded_rectangle((0, 0, bw - 1, 27), 14, fill=rgba(GOOD, 26), outline=rgba(GOOD, 110), width=1)
    da.ellipse((14, 10, 22, 18), fill=rgba(GOOD, 255))
    draw_text(da, 30, 14, after_txt, f_state, rgba(GOOD, 255), anchor="lm", tracking=1.6)

    # Headline stack
    f_head1 = font("b", 60)
    while measure("Stop wasting hours sorting messy folders.", f_head1) > 1620 and f_head1.size > 40:
        f_head1 = font("b", f_head1.size - 1)
    head1 = text_sprite("Stop wasting hours sorting messy folders.", f_head1, rgba(INK, 255), shadow=3)

    f_head2 = font("blk", 104)
    while measure("Meet TidyLocal.", f_head2) > 1060 and f_head2.size > 64:
        f_head2 = font("blk", f_head2.size - 1)
    word2 = gradient_text("Meet TidyLocal.", f_head2, (232, 227, 255), (150, 134, 255))
    mark = logo_mark(94)
    lock_w = mark.width + 26 + word2.width
    lock = Image.new("RGBA", (lock_w, max(mark.height, word2.height) + 8), (0, 0, 0, 0))
    lock.alpha_composite(mark, (0, (lock.height - mark.height) // 2))
    lock.alpha_composite(word2, (mark.width + 26, (lock.height - word2.height) // 2))

    sub = text_sprite("100% local  ·  private by design  ·  free & open source", font("sb", 29), rgba((206, 211, 225)))

    return dict(
        base=base, cards=cards, chips=chips, before=before, after=after,
        head1=head1, lock=lock, sub=sub,
    )


def hook_frame(t: float, sp: dict) -> Image.Image:
    img = sp["base"].copy()
    # title bar state chip
    chip_x = WIN_X + WIN_W - 22 - sp["before"].width
    chip_y = WIN_Y + 13
    morph_raw = clamp((t - 1.18) / 0.96)
    morph = ease_in_out(morph_raw)
    state_p = smoothstep(0.45, 0.9, morph_raw)
    if state_p < 0.99:
        paste = with_alpha(sp["before"], 1 - state_p)
        img.paste(paste, (chip_x, chip_y), paste)
    if state_p > 0.01:
        paste = with_alpha(sp["after"], state_p)
        img.paste(paste, (chip_x, chip_y), paste)

    # folder cards slide in as chips land
    cards_alpha = smoothstep(0.34, 0.8, morph_raw)
    if cards_alpha > 0.01:
        card_off = int((1 - ease_out(smoothstep(0.34, 0.86, morph_raw))) * 18)
        for index, card in enumerate(CARD_LAYOUT):
            sprite = with_alpha(sp["cards"][index], cards_alpha)
            img.paste(sprite, (WIN_X + card["x"], WIN_Y + TITLE_H + card["y"] + card_off), sprite)

    # chips: extra chips first (bottom), heroes last (top)
    for index, chip in enumerate(sp["chips"]):
        if chip["hero"]:
            continue
        cx, cy = chip["chaos"]
        dx = 4.0 * math.sin(t * 8.6 + index * 1.9)
        dy = 3.6 * math.cos(t * 7.2 + index * 2.3)
        rot = chip["rot"] + 2.2 * math.sin(t * 5.1 + index)
        alpha = 1.0
        if morph_raw > 0:
            # drift toward their landing column and dissolve
            target_card = CARD_LAYOUT[chip["col"]]
            tx = target_card["x"] + target_card["w"] / 2
            ty = target_card["y"] + 150
            pull = ease_in_out(clamp(morph_raw * 1.5)) * 0.42
            cx, cy = lerp(cx, tx, pull), lerp(cy, ty, pull)
            alpha = 1 - smoothstep(0.04, 0.5, morph_raw)
        if alpha <= 0.02:
            continue
        sprite = chip["sprite"]
        if abs(rot) > 0.5:
            sprite = sprite.rotate(rot, resample=Image.Resampling.BICUBIC, expand=True)
        paste = with_alpha(sprite, alpha) if alpha < 0.995 else sprite
        img.paste(
            paste,
            (int(round(WIN_X + cx - sprite.width / 2)), int(round(WIN_Y + TITLE_H + cy - sprite.height / 2 + dy))),
            paste,
        )

    for index, chip in enumerate(sp["chips"]):
        if not chip["hero"]:
            continue
        hx, hy = chip["chaos"]
        jx = 4.0 * math.sin(t * 8.6 + index * 1.9) * (1 - morph)
        jy = 3.6 * math.cos(t * 7.2 + index * 2.3) * (1 - morph)
        cx = lerp(hx, chip["slot"][0], morph) + jx
        cy = lerp(hy, chip["slot"][1], morph) + jy - math.sin(math.pi * morph) * 48
        rot = chip["rot"] * (1 - ease_out(morph)) + 2.0 * math.sin(t * 5.1 + index) * (1 - morph)
        raw = chip["sprite"]
        if abs(rot) > 0.5:
            raw = raw.rotate(rot, resample=Image.Resampling.BICUBIC, expand=True)
        new_p = smoothstep(2.03, 2.36, t)
        if new_p < 0.995:
            paste = with_alpha(raw, 1 - new_p) if new_p > 0.005 else raw
            img.paste(paste, (int(round(WIN_X + cx - raw.width / 2)), int(round(WIN_Y + TITLE_H + cy - raw.height / 2))), paste)
        if new_p > 0.005:
            new_sprite = chip["new_sprite"]
            paste = with_alpha(new_sprite, new_p) if new_p < 0.995 else new_sprite
            img.paste(paste, (int(round(WIN_X + cx - new_sprite.width / 2)), int(round(WIN_Y + TITLE_H + cy - new_sprite.height / 2))), paste)

    # Dim behind the headline
    dim = 0.78 * smoothstep(2.30, 2.95, t)
    if dim > 0.004:
        img = Image.blend(img, BLACK, dim)

    # Headline stack
    if t >= 2.38:
        a1 = ease_out(clamp((t - 2.38) / 0.5))
        paste_center(img, sp["head1"], W / 2, 356, alpha=a1, y_off=int((1 - a1) * 26))
    if t >= 2.92:
        a2 = ease_out(clamp((t - 2.92) / 0.55))
        paste_center(img, sp["lock"], W / 2, 486, alpha=a2, y_off=int((1 - a2) * 30))
    if t >= 3.46:
        a3 = ease_out(clamp((t - 3.46) / 0.5))
        paste_center(img, sp["sub"], W / 2, 608, alpha=a3, y_off=int((1 - a3) * 18))
    return img


# --------------------------------------------------------------------------- #
# 3d. Outro (1:45 - 2:00)
# --------------------------------------------------------------------------- #
def build_outro_sprites() -> dict:
    bg = make_background(
        [(960, 260, 1000, (124, 107, 245), 0.26), (250, 900, 760, (79, 70, 229), 0.18), (1700, 820, 760, (124, 107, 245), 0.14)],
        dots=True,
    )
    mark = logo_mark(92)
    word = text_sprite("TidyLocal", font("b", 96), rgba(INK, 255))
    lock_w = mark.width + 26 + word.width
    lock = Image.new("RGBA", (lock_w, max(mark.height, word.height)), (0, 0, 0, 0))
    lock.alpha_composite(mark, (0, (lock.height - mark.height) // 2))
    lock.alpha_composite(word, (mark.width + 26, (lock.height - word.height) // 2))

    tagline = text_sprite("The 100% local AI file organizer — now open source.", font("ui", 31), rgba(INK2, 255))

    # About card framed with a glow
    about_raw = Image.open(ABOUT_CARD).convert("RGBA")
    target_w = 980
    target_h = int(round(about_raw.height * target_w / about_raw.width))
    about = about_raw.resize((target_w, target_h), Image.Resampling.LANCZOS)
    mask = Image.new("L", (target_w, target_h), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, target_w - 1, target_h - 1), 22, fill=255)
    about.putalpha(mask)
    border = Image.new("RGBA", (target_w, target_h), (0, 0, 0, 0))
    ImageDraw.Draw(border).rounded_rectangle((0, 0, target_w - 1, target_h - 1), 22, outline=rgba(BRAND2, 150), width=2)
    about = Image.alpha_composite(about, border)
    pad = 90
    glow = Image.new("RGBA", (target_w + pad * 2, target_h + pad * 2), (0, 0, 0, 0))
    gd = ImageDraw.Draw(glow)
    gd.rounded_rectangle((pad - 6, pad - 4, pad + target_w + 6, pad + target_h + 8), 34, fill=rgba(BRAND, 128))
    glow = glow.filter(ImageFilter.GaussianBlur(46))
    glow_base = glow

    # repo pill
    f_repo = font("mono", 28)
    repo_text = "github.com/netkuku2-stack/tidylocal"
    repo_w = int(measure(repo_text, f_repo) + 116)
    repo = Image.new("RGBA", (repo_w, 66), (0, 0, 0, 0))
    rd = ImageDraw.Draw(repo)
    rd.rounded_rectangle((0, 0, repo_w - 1, 65), 33, fill=(17, 20, 31, 232), outline=rgba(BRAND2, 150), width=2)
    draw_sparkle(rd, 38, 33, 13, rgba(BRAND2, 255))
    rd.text((66, 34), repo_text, font=f_repo, fill=rgba(INK, 255), anchor="lm")

    # CTA line
    f_cta = font("sb", 30)
    segments = [
        ("Free & Open-Source (MIT)", rgba(GOOD, 255)),
        ("   •   ", rgba(INK3, 255)),
        ("Star on GitHub", rgba(INK, 255)),
        ("   •   ", rgba(INK3, 255)),
        ("Download for Windows, macOS & Linux", rgba(INK, 255)),
    ]
    cta_w = int(sum(measure(text, f_cta) for text, _ in segments) + 8)
    cta = Image.new("RGBA", (cta_w, 46), (0, 0, 0, 0))
    cd = ImageDraw.Draw(cta)
    cursor = 0.0
    for text, color in segments:
        cursor += draw_text(cd, cursor, 23, text, f_cta, color, anchor="lm")

    credit = text_sprite("Created & maintained by Ermiyas Chane (@netkuku2-stack)", font("ui", 22), rgba(INK3, 255))
    meta = text_sprite("v0.1.0   ·   MIT License   ·   Windows · macOS · Linux", font("mono", 19), rgba(INK3, 255))

    divider = Image.new("RGBA", (980, 1), (255, 255, 255, 26))

    return dict(
        bg=bg, lock=lock, tagline=tagline, about=about, about_pad=pad, glow=glow_base,
        repo=repo, cta=cta, credit=credit, meta=meta, divider=divider,
        glow_cache={},
    )


def outro_frame(t: float, sp: dict) -> Image.Image:
    local = t - OUTRO_START
    img = sp["bg"].copy()

    def reveal(sprite: Image.Image, cx: float, cy: float, start: float, dur: float = 0.55, rise: int = 28) -> None:
        p = ease_out(clamp((local - start) / dur))
        if p <= 0.002:
            return
        paste_center(img, sprite, cx, cy, alpha=p, y_off=int((1 - p) * rise))

    # logo + wordmark
    reveal(sp["lock"], W / 2, 196, 0.42, 0.6, 30)
    reveal(sp["tagline"], W / 2, 288, 0.78, 0.55)

    # about card with breathing glow
    about_p = ease_out(clamp((local - 1.12) / 0.6))
    if about_p > 0.002:
        about = sp["about"]
        cy = 448 + int((1 - about_p) * 30)
        level = 0.62 + 0.16 * math.sin(local * 1.25)
        glow = sp["glow_cache"].get(round(level * 24))
        if glow is None:
            glow = with_alpha(sp["glow"], level)
            sp["glow_cache"][round(level * 24)] = glow
        img.paste(glow, (int(W / 2 - glow.width / 2), int(cy - glow.height / 2 + 6)), glow)
        paste_center(img, about, W / 2, cy, alpha=about_p)

    reveal(sp["repo"], W / 2, 640, 1.86, 0.5, 24)
    reveal(sp["cta"], W / 2, 724, 2.22, 0.5, 20)
    reveal(sp["divider"], W / 2, 788, 2.58, 0.5, 0)
    reveal(sp["credit"], W / 2, 824, 2.68, 0.5, 14)
    reveal(sp["meta"], W / 2, 874, 2.84, 0.5, 14)
    return img


# --------------------------------------------------------------------------- #
# 3e. Global progress bar + fades
# --------------------------------------------------------------------------- #
def make_progress() -> tuple[Image.Image, Image.Image, Image.Image]:
    track = Image.new("RGBA", (W, 8), (255, 255, 255, 16))
    td = ImageDraw.Draw(track)
    td.line((0, 0, W, 0), fill=(255, 255, 255, 26), width=1)
    xs = np.linspace(0.0, 1.0, W, dtype=np.float32)
    arr = np.zeros((8, W, 4), np.uint8)
    c1, c2 = BRAND, (190, 174, 255)
    for channel in range(3):
        arr[..., channel] = np.broadcast_to((c1[channel] + (c2[channel] - c1[channel]) * xs), (8, W)).astype(np.uint8)
    arr[..., 3] = 255
    fill = Image.fromarray(arr, "RGBA")
    ticks = Image.new("RGBA", (W, 8), (0, 0, 0, 0))
    tk = ImageDraw.Draw(ticks)
    for boundary in (5, 20, 45, 60, 75, 90, 105):
        x = int(W * boundary / DURATION)
        tk.rectangle((x - 1, 0, x, 7), fill=(8, 10, 15, 220))
    return track, fill, ticks


PROGRESS = make_progress()


def draw_progress(img: Image.Image, t: float) -> None:
    track, fill, ticks = PROGRESS
    width = int(round(W * clamp(t / DURATION)))
    img.paste(track, (0, H - 8), track)
    if width > 0:
        strip = fill.crop((0, 0, width, 8))
        img.paste(strip, (0, H - 8), strip)
    img.paste(ticks, (0, H - 8), ticks)


def fade_alpha(t: float) -> float:
    if t < 0.35:
        return 1 - ease_out(t / 0.35)
    if 4.68 <= t < 5.0:
        return ease_in_out((t - 4.68) / 0.32)
    if 5.0 <= t < 5.3:
        return 1 - ease_out((t - 5.0) / 0.3)
    if 104.68 <= t < 105.0:
        return ease_in_out((t - 104.68) / 0.32)
    if 105.0 <= t < 105.35:
        return 1 - ease_out((t - 105.0) / 0.35)
    if t >= 118.6:
        return ease_in_out((t - 118.6) / 1.4)
    return 0.0


# --------------------------------------------------------------------------- #
# 3f. Final streaming encode
# --------------------------------------------------------------------------- #
def build_video(hook: dict, outro: dict) -> None:
    total_frames = int(round(DURATION * FPS))
    raw_frames_needed = int(round((OUTRO_START - HOOK_END) * FPS))  # 3000
    print("encoding: 3600 frames -> H.264 1920x1080@30 + AAC")

    decode = subprocess.Popen(
        [ffmpeg(), "-v", "error", "-i", str(MASTER_RAW), "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
        stdout=subprocess.PIPE,
    )
    encode = subprocess.Popen(
        [
            ffmpeg(), "-y", "-v", "error", "-stats",
            "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{W}x{H}", "-r", str(FPS), "-i", "-",
            "-i", str(MUSIC),
            "-map", "0:v", "-map", "1:a",
            "-vf", "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
            "-c:v", "libx264", "-preset", "fast", "-crf", "18", "-profile:v", "high", "-level", "4.1",
            "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv",
            "-g", "60", "-movflags", "+faststart",
            "-c:a", "aac", "-b:a", "192k", "-ar", "44100", "-ac", "2", "-shortest",
            str(OUT),
        ],
        stdin=subprocess.PIPE,
        stderr=sys.stderr,
    )
    assert decode.stdout is not None and encode.stdin is not None
    frame_bytes = W * H * 3
    raw_index = 0
    last_raw: bytes | None = None
    started = time.time()

    def next_raw() -> bytes:
        nonlocal raw_index, last_raw
        if raw_index >= raw_frames_needed and last_raw is not None:
            return last_raw
        data = decode.stdout.read(frame_bytes)
        if len(data) < frame_bytes:
            if last_raw is None:
                raise RuntimeError("master_raw ended unexpectedly")
            return last_raw
        raw_index += 1
        last_raw = data
        return data

    try:
        for index in range(total_frames):
            t = index / FPS
            if t < HOOK_END:
                frame = hook_frame(t, hook)
            elif t < OUTRO_START:
                data = next_raw()
                frame = Image.frombytes("RGB", (W, H), data)
                draw_chapters(frame, t)
                draw_mcp(frame, t)
            else:
                frame = outro_frame(t, outro)
            draw_progress(frame, t)
            alpha = fade_alpha(t)
            if alpha > 0.004:
                frame = Image.blend(frame, BLACK, clamp(alpha))
            encode.stdin.write(frame.tobytes())
            if index % 300 == 0:
                print(f"  frame {index:4d}/{total_frames}  t={t:6.2f}s  elapsed {time.time() - started:5.1f}s", flush=True)
        encode.stdin.close()
        code = encode.wait()
        if code != 0:
            raise RuntimeError(f"ffmpeg encode failed with exit code {code}")
    finally:
        decode.kill()
        if encode.poll() is None:
            encode.kill()
    # sanity: make sure the raw reader consumed everything expected
    leftover = decode.stdout.read(frame_bytes)
    if raw_index < raw_frames_needed and leftover:
        print(f"warning: raw master had only {raw_index} frames (expected {raw_frames_needed})")
    duration, _ = probe_video(OUT)
    print(f"done: {OUT.relative_to(ROOT)}  {duration:.2f}s  {OUT.stat().st_size / 1e6:.1f} MB  in {time.time() - started:.0f}s")


def main() -> None:
    if not RAW_VIDEO.exists() or not TIMELINE.exists():
        raise SystemExit("Missing .video-frames recording. Run scripts/record_demo_video.py first.")
    timeline = json.loads(TIMELINE.read_text(encoding="utf-8"))

    print("1/4 retiming real UI scenes")
    if "--frames-only" in sys.argv and MASTER_RAW.exists():
        print("  reusing existing master_raw.mp4")
    else:
        build_master_raw(timeline)

    print("2/4 synthesizing ambient music bed")
    synth_music(MUSIC)

    print("3/4 building motion-graphics sprites")
    for chapter in CHAPTERS:
        build_chapter_panel(chapter)
    hook = hook_sprites()
    outro = build_outro_sprites()

    print("4/4 compositing + encoding")
    build_video(hook, outro)


if __name__ == "__main__":
    main()
