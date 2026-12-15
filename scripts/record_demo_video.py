"""Record the real TidyLocal UI walkthrough for the 2-minute launch video.

Drives the production web build (`npm run build && npm run preview`) with
Playwright's Chromium at 1920x1080, captures a continuous video of the genuine
React UI in browser-preview demo mode (sample dataset mirrors the Rust engine
output for `demo-sandbox/Messy_Downloads`), injects an animated cursor so
viewers can follow the pointer, and logs scene boundaries to
`.video-frames/timeline.json` for `scripts/build_demo_video.py`.

Scenes (raw, retimed to exact slots in the edit):
    onboarding   0:05-0:20   first-run privacy modal + Ollama health check
    organize     0:20-0:45   folder selected, scan, table walkthrough
    tree         0:45-1:00   Folder Tree View + duplicate to Trash
    apply        1:00-1:15   Apply Changes + one-click SQLite undo entry
    watch        1:15-1:30   Watch Mode live activity + Ctrl+K palette
    engine       1:30-1:45   Ollama check, Rules/Local AI/Cloud, About card

Usage:
    python scripts/record_demo_video.py
Requires: playwright (chromium installed), Pillow. The preview server must be
running on http://127.0.0.1:4173 (override with --url).
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import time
from pathlib import Path

from playwright.sync_api import Locator, Page, sync_playwright


def _chromium_executable() -> str | None:
    """Locate a Chromium-based browser: Playwright bundle first, then system Chrome/Edge."""
    base = Path(os.environ.get("LOCALAPPDATA", "")) / "ms-playwright"
    candidates = [
        *sorted(base.glob("chromium-*/chrome-win64/chrome.exe"), reverse=True),
        Path(os.environ.get("PROGRAMFILES", "C:/Program Files")) / "Google/Chrome/Application/chrome.exe",
        Path(os.environ.get("PROGRAMFILES(X86)", "C:/Program Files (x86)")) / "Google/Chrome/Application/chrome.exe",
        Path(os.environ.get("PROGRAMFILES(X86)", "C:/Program Files (x86)")) / "Microsoft/Edge/Application/msedge.exe",
        Path("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"),
        Path("/usr/bin/google-chrome"),
        Path("/usr/bin/chromium"),
    ]
    for candidate in candidates:
        if candidate.is_file():
            return str(candidate)
    return None

ROOT = Path(__file__).resolve().parents[1]
OUT_DIR = ROOT / ".video-frames"
RAW_DIR = OUT_DIR / "raw"
VIEWPORT = {"width": 1920, "height": 1080}
CURSOR_HOME = (1864, 1040)

CURSOR_JS = r"""
(() => {
  document.getElementById('__tl_overlay')?.remove();
  const root = document.createElement('div');
  root.id = '__tl_overlay';
  root.style.cssText = 'position:fixed;inset:0;width:0;height:0;z-index:2147483647;pointer-events:none;';
  root.innerHTML = `
    <div id="__tl_ring" style="position:fixed;left:0;top:0;width:46px;height:46px;margin:-23px 0 0 -23px;border-radius:999px;border:2px solid rgba(124,107,245,0.95);background:rgba(124,107,245,0.22);opacity:0;transform:scale(0.35);"></div>
    <svg id="__tl_arrow" width="28" height="28" viewBox="0 0 24 24" style="position:fixed;left:0;top:0;filter:drop-shadow(0 3px 4px rgba(0,0,0,0.55));transform-origin:4px 3px;overflow:visible;">
      <path d="M4 2.5 L4 19.2 L8.6 14.9 L11.6 21.4 L14.4 20.1 L11.5 13.8 L17.8 13.6 Z" fill="#ffffff" stroke="#0f1117" stroke-width="1.4" stroke-linejoin="round"/>
    </svg>`;
  document.documentElement.appendChild(root);
  const arrow = document.getElementById('__tl_arrow');
  const ring = document.getElementById('__tl_ring');
  let x = %CX%, y = %CY%;
  function place(px, py) {
    x = px; y = py;
    arrow.style.left = px + 'px';
    arrow.style.top = py + 'px';
  }
  place(x, y);
  // Animations are stepped from Python: headless tabs throttle rAF/timers, so
  // every call here is synchronous and cheap.
  window.__tlCursor = {
    set(px, py) { place(px, py); },
    arrowScale(scale) { arrow.style.transform = `scale(${scale})`; },
    ringStart(px, py) {
      ring.style.left = px + 'px';
      ring.style.top = py + 'px';
      ring.style.opacity = '0.95';
      ring.style.transform = 'scale(0.35)';
    },
    ringAt(scale, opacity) {
      ring.style.opacity = String(opacity);
      ring.style.transform = `scale(${scale})`;
    },
  };
})();
""".replace("%CX%", str(CURSOR_HOME[0])).replace("%CY%", str(CURSOR_HOME[1]))


def ease(t: float) -> float:
    return 4 * t * t * t if t < 0.5 else 1 - pow(-2 * t + 2, 3) / 2


class Recorder:
    """Scene clock: every action is scheduled against timeline zero (t0)."""

    def __init__(self) -> None:
        self.t0 = 0.0
        self.scenes: list[dict] = []
        self.events: list[dict] = []
        self._open: tuple[str, float] | None = None

    def start(self) -> None:
        self.t0 = time.monotonic()

    def rel(self) -> float:
        return time.monotonic() - self.t0

    def wait_until(self, at: float) -> None:
        delay = at - self.rel()
        if delay > 0:
            time.sleep(delay)

    def begin(self, name: str) -> float:
        start = self.rel()
        self._open = (name, start)
        print(f"  scene {name:<11} start {start:6.2f}s")
        return start

    def end(self) -> float:
        assert self._open is not None
        name, start = self._open
        end = self.rel()
        self.scenes.append({"name": name, "start": round(start, 3), "end": round(end, 3)})
        print(f"  scene {name:<11} end   {end:6.2f}s  (live {end - start:5.2f}s)")
        self._open = None
        return end

    def mark(self, name: str) -> None:
        self.events.append({"name": name, "t": round(self.rel(), 3)})


class Pointer:
    def __init__(self, page: Page) -> None:
        self.page = page
        self.x, self.y = CURSOR_HOME

    def _set(self, x: float, y: float) -> None:
        self.page.evaluate("([x, y]) => window.__tlCursor.set(x, y)", [x, y])
        self.x, self.y = x, y

    def move(self, x: float, y: float, duration: int = 520) -> None:
        x0, y0 = self.x, self.y
        steps = max(8, int(duration / 24))
        start = time.monotonic()
        for index in range(1, steps + 1):
            progress = index / steps
            eased = ease(progress)
            self._set(x0 + (x - x0) * eased, y0 + (y - y0) * eased)
            wait = start + duration / 1000 * progress - time.monotonic()
            if wait > 0:
                time.sleep(wait)
        self.page.mouse.move(x, y)

    def click(self, pause: float = 0.35) -> None:
        self.page.evaluate("([x, y]) => window.__tlCursor.ringStart(x, y)", [self.x, self.y])
        self.page.wait_for_timeout(40)
        self.page.mouse.click(self.x, self.y)
        start = time.monotonic()
        for index in range(1, 9):
            progress = index / 8
            self.page.evaluate(
                "([s, o]) => window.__tlCursor.ringAt(s, o)",
                [0.35 + 1.3 * progress, 0.95 * (1 - progress)],
            )
            self.page.evaluate(
                "([s]) => window.__tlCursor.arrowScale(s)",
                [0.82 + 0.18 * progress if progress < 0.6 else 1.0],
            )
            wait = start + 0.42 * progress - time.monotonic()
            if wait > 0:
                time.sleep(wait)
        self.page.evaluate("() => { window.__tlCursor.ringAt(1.65, 0); window.__tlCursor.arrowScale(1); }")
        if pause > 0:
            time.sleep(pause)


def center(locator: Locator) -> tuple[float, float]:
    box = locator.bounding_box()
    if box is None:
        raise RuntimeError("Element has no bounding box (not visible?)")
    return box["x"] + box["width"] / 2, box["y"] + box["height"] / 2


def move_to(rec: Recorder, pointer: Pointer, locator: Locator, at: float, duration: int = 520) -> None:
    """Schedule a glide so the pointer starts moving at `at` seconds (absolute)."""
    rec.wait_until(at)
    locator = locator.first
    locator.scroll_into_view_if_needed(timeout=5000)
    x, y = center(locator)
    pointer.move(x, y, duration)


def click_at(rec: Recorder, pointer: Pointer, locator: Locator, at: float, pause: float = 0.4) -> None:
    """Click an element at `at` seconds (absolute) without moving the pointer."""
    rec.wait_until(at)
    locator = locator.first
    locator.scroll_into_view_if_needed(timeout=5000)
    x, y = center(locator)
    if abs(x - pointer.x) > 3 or abs(y - pointer.y) > 3:
        # Element moved (layout shift) — glide over before clicking.
        pointer.move(x, y, 320)
    pointer.click(pause)


def scroll_main(rec: Recorder, page: Page, at: float, top: float, ms: int = 850) -> None:
    rec.wait_until(at)
    bounds = page.evaluate(
        """(target) => {
            const el = document.querySelector('main > .tl-scroll');
            if (!el) return null;
            return { from: el.scrollTop, to: Math.min(target, el.scrollHeight - el.clientHeight) };
        }""",
        top,
    )
    if not bounds:
        time.sleep(ms / 1000)
        return
    steps = max(10, int(ms / 24))
    start = time.monotonic()
    for index in range(1, steps + 1):
        progress = index / steps
        eased = ease(progress)
        page.evaluate(
            "(y) => { const el = document.querySelector('main > .tl-scroll'); if (el) el.scrollTop = y; }",
            bounds["from"] + (bounds["to"] - bounds["from"]) * eased,
        )
        wait = start + ms / 1000 * progress - time.monotonic()
        if wait > 0:
            time.sleep(wait)
    page.wait_for_timeout(70)


def main() -> None:
    parser = argparse.ArgumentParser(description="Record the TidyLocal walkthrough video")
    parser.add_argument("--url", default="http://127.0.0.1:4173/")
    args = parser.parse_args()

    if RAW_DIR.exists():
        shutil.rmtree(RAW_DIR)
    RAW_DIR.mkdir(parents=True, exist_ok=True)
    if os.environ.get("TL_DEBUG"):
        import faulthandler

        faulthandler.dump_traceback_later(25, repeat=True)

    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(
            headless=True,
            executable_path=_chromium_executable(),
            args=[
                "--force-color-profile=srgb",
                "--disable-lcd-text",
                "--hide-scrollbars",
                "--disable-background-timer-throttling",
                "--disable-renderer-backgrounding",
            ],
        )
        context = browser.new_context(
            viewport=VIEWPORT,
            device_scale_factor=1,
            record_video_dir=str(RAW_DIR),
            record_video_size=VIEWPORT,
            locale="en-US",
            color_scheme="dark",
            reduced_motion="no-preference",
        )
        page = context.new_page()
        page.goto(args.url, wait_until="domcontentloaded")
        page.wait_for_selector('[aria-label="Welcome to TidyLocal"]', timeout=20000)
        page.evaluate("document.fonts.ready.then(() => true)")
        page.wait_for_timeout(350)

        rec = Recorder()
        page.evaluate(CURSOR_JS)
        page.mouse.move(*CURSOR_HOME)
        rec.start()
        rec.begin("onboarding")
        pointer = Pointer(page)
        s = 0.0  # seconds on the timeline clock (rec.rel() is zero at t0)

        modal = page.locator('[role="dialog"][aria-label="Welcome to TidyLocal"]')
        rules_card = modal.locator("div.rounded-xl").filter(has_text="Rules").first
        local_card = modal.locator("div.rounded-xl").filter(has_text="Local AI").first
        cloud_card = modal.locator("div.rounded-xl").filter(has_text="Cloud").first
        continue_btn = modal.get_by_role("button", name="Continue")
        ollama_line = modal.get_by_text("Ollama is running")
        chip_llama = modal.get_by_text("llama3.2", exact=True).first
        chip_mistral = modal.get_by_text("mistral", exact=True).first
        test_scan_btn = modal.get_by_role("button", name="Test-scan Downloads")

        # ---- Scene 1: onboarding & privacy check (target 15s) --------------
        move_to(rec, pointer, rules_card, s + 0.1, 650)
        move_to(rec, pointer, local_card, s + 1.6, 600)
        move_to(rec, pointer, cloud_card, s + 3.6, 600)
        move_to(rec, pointer, continue_btn, s + 5.8, 620)
        click_at(rec, pointer, continue_btn, s + 7.2, pause=0.9)
        page.get_by_text("Ollama is running").wait_for(timeout=5000)
        rec.mark("health-check-ready")
        move_to(rec, pointer, ollama_line, s + 8.4, 620)
        move_to(rec, pointer, chip_llama, s + 10.6, 560)
        move_to(rec, pointer, chip_mistral, s + 12.0, 480)
        move_to(rec, pointer, test_scan_btn, s + 13.3, 620)
        rec.wait_until(s + 14.55)
        rec.end()
        click_at(rec, pointer, test_scan_btn, s + 14.55, pause=0.42)

        # ---- Scene 2: Organize workspace (target 25s) ----------------------
        s = rec.begin("organize")
        page.get_by_text("scan_0042.pdf", exact=True).first.wait_for(timeout=6000)
        main = page.locator("main")

        path_pill = main.locator("span.font-mono", has_text="Messy_Downloads").first
        scan_btn = main.get_by_role("button", name="Scan & Analyze with AI")
        move_to(rec, pointer, path_pill, s + 0.5, 640)
        move_to(rec, pointer, scan_btn, s + 2.7, 620)
        move_to(rec, pointer, main.get_by_text("2026-03-02 Invoice.pdf", exact=True), s + 4.7, 560)
        move_to(rec, pointer, main.get_by_text("2026-02-18 Receipt.pdf", exact=True), s + 6.1, 460)
        move_to(rec, pointer, main.get_by_text("2026-02-27 Contract.docx", exact=True), s + 7.3, 460)
        move_to(rec, pointer, main.get_by_text("report (1).pdf", exact=True), s + 8.6, 480)
        move_to(rec, pointer, main.get_by_text("2026-04-12 Report.pdf", exact=True), s + 10.3, 460)
        move_to(rec, pointer, main.get_by_text("2026-12-15 Resume.docx", exact=True), s + 11.5, 460)
        move_to(rec, pointer, main.get_by_text("2026-01-08 Expense.csv", exact=True), s + 12.7, 460)
        scroll_main(rec, page, s + 13.8, 99999, 850)
        move_to(
            rec,
            pointer,
            main.get_by_text("2026-03-15 IMG 20260315 1420 - Canon EOS R6.jpg", exact=True),
            s + 14.9,
            560,
        )
        rec.mark("exif-row")
        move_to(rec, pointer, main.locator("span", has_text="Photos\\2026\\2026-03").first, s + 16.4, 480)
        move_to(rec, pointer, main.get_by_text("2026-03-21 IMG 4821 - Canon EOS R6.jpg", exact=True), s + 17.7, 460)
        move_to(
            rec,
            pointer,
            main.get_by_text("2026-04-02 IMG 20260402 0912 - iPhone 15 Pro.jpg", exact=True),
            s + 19.0,
            480,
        )
        scroll_main(rec, page, s + 20.3, 0, 850)
        move_to(rec, pointer, scan_btn, s + 21.5, 560)
        click_at(rec, pointer, scan_btn, s + 22.6, pause=0.55)
        rec.mark("rescan")
        move_to(rec, pointer, page.locator("main").get_by_text("13 files", exact=True), s + 23.4, 520)
        rec.wait_until(s + 24.95)
        rec.end()

        # ---- Scene 3: Folder Tree View & duplicate Trash (target 15s) ------
        s = rec.begin("tree")
        trash_btn = main.get_by_role("button", name="Move Duplicates to Trash")
        tree_btn = main.get_by_role("button", name="Folder Tree View")
        table_btn = main.get_by_role("button", name="Table View")
        move_to(rec, pointer, trash_btn, s + 0.3, 640)
        move_to(rec, pointer, tree_btn, s + 2.5, 620)
        click_at(rec, pointer, tree_btn, s + 3.7, pause=0.55)
        rec.mark("tree-open")
        move_to(rec, pointer, main.locator("button", has_text="Documents").first, s + 4.5, 560)
        move_to(rec, pointer, main.locator("button", has_text="Invoices").first, s + 5.9, 460)
        move_to(rec, pointer, main.locator("button", has_text="Photos").first, s + 7.0, 460)
        move_to(rec, pointer, main.locator("button", has_text="2026-03").first, s + 8.0, 420)
        move_to(rec, pointer, table_btn, s + 9.2, 600)
        click_at(rec, pointer, table_btn, s + 10.2, pause=0.5)
        move_to(rec, pointer, trash_btn, s + 10.9, 560)
        click_at(rec, pointer, trash_btn, s + 12.1, pause=0.6)
        rec.mark("duplicate-trashed")
        rec.wait_until(s + 12.9)
        pointer.move(1660, 400, 620)
        rec.wait_until(s + 15.0)
        rec.end()

        # ---- Scene 4: Apply Changes & one-click undo (target 15s) ----------
        s = rec.begin("apply")
        apply_btn = main.get_by_role("button", name="Apply Changes")
        move_to(rec, pointer, apply_btn, s + 0.2, 640)
        click_at(rec, pointer, apply_btn, s + 1.7, pause=0.55)
        rec.mark("applied")
        scroll_main(rec, page, s + 2.4, 250, 720)
        move_to(rec, pointer, main.get_by_text("2026-03-02 Invoice.pdf", exact=True), s + 3.3, 460)
        move_to(rec, pointer, main.locator("span", has_text="Applied").first, s + 4.6, 460)
        watch_nav = page.locator("aside nav button", has_text="Watch Mode").first
        history_nav = page.locator("aside nav button", has_text="History & Undo").first
        move_to(rec, pointer, history_nav, s + 6.0, 720)
        click_at(rec, pointer, history_nav, s + 7.1, pause=0.6)
        rec.mark("history-open")
        undo_btn = main.get_by_role("button", name="Undo this batch").first
        move_to(rec, pointer, undo_btn, s + 7.9, 680)
        click_at(rec, pointer, undo_btn, s + 9.5, pause=0.65)
        rec.mark("undone")
        rolled = main.locator("span", has_text="Rolled back").first
        move_to(rec, pointer, rolled, s + 10.6, 520)
        rec.wait_until(s + 13.4)
        move_to(rec, pointer, watch_nav, s + 13.4, 660)
        rec.wait_until(s + 14.5)
        rec.end()

        # ---- Scene 5: Watch Mode & Command Palette (target 15s) ------------
        rec.wait_until(s + 14.55)
        click_at(rec, pointer, watch_nav, s + 14.55, pause=0.45)
        rec.begin("watch")
        s = rec.rel() - 0.45
        add_btn = main.get_by_role("button", name="Add folder")
        watch_toggle = main.get_by_role("switch", name="Toggle automatic watching")
        move_to(rec, pointer, add_btn, s + 0.9, 640)
        click_at(rec, pointer, add_btn, s + 2.0, pause=0.55)
        rec.mark("watched-folder-added")
        move_to(rec, pointer, watch_toggle, s + 2.8, 600)
        click_at(rec, pointer, watch_toggle, s + 4.1, pause=0.55)
        rec.mark("watch-active")
        scroll_main(rec, page, s + 5.1, 190, 720)
        move_to(rec, pointer, main.get_by_text("Live activity", exact=True), s + 6.1, 520)
        move_to(rec, pointer, main.get_by_text("New file settled in Messy_Downloads (2s debounce)", exact=True), s + 7.9, 480)
        rec.mark("watch-event-detected")
        move_to(rec, pointer, main.get_by_text("2026-06-02 Receipt.pdf → Documents/Receipts", exact=True), s + 9.0, 460)
        rec.mark("watch-event-moved")
        rec.wait_until(s + 10.4)
        page.keyboard.press("Control+k")
        page.wait_for_timeout(420)
        rec.mark("palette-open")
        page.keyboard.type("settings", delay=85)
        page.wait_for_timeout(450)
        palette = page.locator('[role="dialog"][aria-label="Command palette"]')
        move_to(rec, pointer, palette.locator("button", has_text="Go to Settings").first, s + 12.3, 520)
        rec.wait_until(s + 13.4)
        page.keyboard.press("Enter")
        rec.mark("navigated-settings")
        page.wait_for_timeout(350)
        rec.wait_until(s + 14.0)
        move_to(rec, pointer, main.get_by_text("Analysis engine", exact=True), s + 14.0, 620)
        rec.wait_until(s + 14.95)
        rec.end()

        # ---- Scene 6: Engine tiers, About card & MCP (target 15s) ----------
        s = rec.begin("engine")
        main.get_by_text("Ollama connection", exact=True).wait_for(timeout=5000)
        test_btn = main.get_by_role("button", name="Test connection")
        move_to(rec, pointer, test_btn, s + 0.4, 640)
        click_at(rec, pointer, test_btn, s + 1.6, pause=0.6)
        rec.mark("ollama-checked")
        rules_tier = main.get_by_role("button", name=re.compile(r"^Rules\b.*Works on any PC"))
        local_tier = main.get_by_role("button", name=re.compile(r"^Local AI\b.*runs fully on this machine"))
        cloud_tier = main.get_by_role("button", name=re.compile(r"^Cloud\b.*OpenAI-compatible"))
        move_to(rec, pointer, rules_tier, s + 2.5, 560)
        move_to(rec, pointer, local_tier, s + 3.6, 440)
        click_at(rec, pointer, local_tier, s + 4.35, pause=0.5)
        rec.mark("tier-local-ai")
        move_to(rec, pointer, cloud_tier, s + 5.0, 440)
        click_at(rec, pointer, cloud_tier, s + 5.9, pause=0.6)
        rec.mark("tier-cloud")
        move_to(rec, pointer, main.get_by_text("Cloud mode is opt-in only", exact=False).first, s + 7.0, 520)
        rec.wait_until(s + 8.5)
        scroll_main(rec, page, s + 8.5, 0, 520)
        move_to(rec, pointer, rules_tier, s + 9.2, 620)
        click_at(rec, pointer, rules_tier, s + 10.0, pause=0.5)
        rec.mark("tier-rules")
        scroll_main(rec, page, s + 10.7, 99999, 1300)
        about = main.get_by_text("About TidyLocal", exact=True)
        move_to(rec, pointer, about, s + 12.2, 640)
        copy_btn = main.get_by_role("button", name="Copy System Info")
        move_to(rec, pointer, copy_btn, s + 13.3, 520)
        click_at(rec, pointer, copy_btn, s + 14.1, pause=0.55)
        rec.mark("copied-system-info")
        move_to(rec, pointer, main.get_by_role("button", name="Project on GitHub"), s + 14.8, 460)
        rec.wait_until(s + 15.3)
        rec.end()

        raw_video = page.video
        context.close()
        saved = Path(raw_video.path())
        target = RAW_DIR / "walkthrough.webm"
        shutil.copyfile(saved, target)
        print(f"Saved raw walkthrough: {target} ({target.stat().st_size / 1024:.0f} KB)")

        # ---- High-DPI stills for the outro / README ------------------------
        stills = browser.new_context(
            viewport=VIEWPORT,
            device_scale_factor=2,
            locale="en-US",
            color_scheme="dark",
        )
        stills.add_init_script("window.localStorage.setItem('tidylocal.onboarded', 'true');")
        spage = stills.new_page()
        spage.goto(args.url, wait_until="domcontentloaded")
        spage.evaluate("document.fonts.ready.then(() => true)")
        spage.wait_for_selector("aside nav", timeout=15000)
        spage.locator("aside nav button", has_text="Settings").first.click()
        spage.wait_for_selector("#about-tidylocal", timeout=15000)
        spage.wait_for_timeout(400)
        spage.locator("#about-tidylocal").screenshot(path=str(OUT_DIR / "about-card.png"))
        stills.close()
        browser.close()

    timeline = {
        "recordedAt": time.strftime("%Y-%m-%dT%H:%M:%S"),
        "viewport": VIEWPORT,
        "raw": str(RAW_DIR / "walkthrough.webm"),
        "scenes": rec.scenes,
        "events": rec.events,
    }
    (OUT_DIR / "timeline.json").write_text(json.dumps(timeline, indent=2), encoding="utf-8")
    print("Wrote .video-frames/timeline.json")


if __name__ == "__main__":
    main()
