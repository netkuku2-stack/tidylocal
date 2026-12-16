# TidyLocal v0.2.0 — Release & Launch Guide

Everything needed to verify, record, publish and promote TidyLocal v0.2.0.

<p align="center">
  <img src="assets/github-banner.png" alt="TidyLocal banner" width="80%">
</p>

---

## 1. Pre-flight checklist

| Item | Command / file | Status |
| --- | --- | --- |
| Frontend typecheck | `npm run typecheck` | ✅ verified locally (v0.2.0) |
| Production build | `npm run build` (JS ≈ 105 KB gzip, dist ≈ 678 KB) | ✅ verified locally |
| Rust unit tests | `cargo test --manifest-path src-tauri/Cargo.toml --all-targets` | ✅ 76 passed, 0 failed, 0 warnings |
| Rust release binary | `npm run tauri:build -- --bundles none` (or `--no-bundle`) | ✅ `tidylocal.exe` v0.2.0 built (20 MB, <22 MB target) |
| GitHub banner | `assets/github-banner.png` + `.svg` + `assets/social-preview.png` (1280×640) | ✅ generated |
| Screenshots | `assets/screenshot-{organize,tree,watch,history,settings,about,onboarding,command-palette}.png` | ✅ captured from the real UI |
| Demo loop | `assets/demo.gif` (960×600, ~13 s, 1.8 MB) | ✅ captured from the browser preview |
| Demo sandbox | `scripts/create_demo_folder.py` → `demo-sandbox/Messy_Downloads/` (16 files) | ✅ verified |
| Release workflow | `.github/workflows/release.yml` (Windows `.exe/.msi`, macOS `.dmg`, Linux `.AppImage/.deb`) | ✅ in repo |
| Community files | `LICENSE`, `CONTRIBUTING.md`, `.github/ISSUE_TEMPLATE/*`, `PULL_REQUEST_TEMPLATE.md` | ✅ in repo |

> **Before you publish:** the current screenshots and GIF were captured from the
> **browser preview** (sample data). The Watch Mode capture honestly shows the
> preview disclaimer. For the strongest launch, rebuild the packaged app on
> Windows (`npm run tauri:dev`), re-shoot Watch Mode / History with real files,
> and record the 90-second video below. Everything is scriptable — see §5–§6.

---

## 2. Demo sandbox (`demo-sandbox/Messy_Downloads/`)

```bash
python3 scripts/create_demo_folder.py      # reset and regenerate (16 files, ~117 KB)
```

| # | File | Tests |
| --- | --- | --- |
| 1 | `scan_0042.pdf` | Invoice keyword + `2026-03` date → `Finance/2026/` |
| 2 | `receipt_2026-02-18.pdf` | Receipt keyword + date → receipts folder |
| 3 | `report.pdf` / `report (1).pdf` | Byte-identical SHA-256 duplicate pair → **Move Duplicates to Trash** |
| 4 | `contract_draft_final_v2.docx` | Real OOXML text extraction → Contract category |
| 5 | `resume_final_v3.docx` | DOCX text extraction → Resume category |
| 6 | `IMG_20260315_1420.jpg` | EXIF `DateTimeOriginal` + `Canon EOS R6` → `Photos/2026/2026-03/` (zero AI) |
| 7 | `IMG_20260402_0912.jpg` | EXIF `DateTimeOriginal` + `iPhone 15 Pro` → `Photos/2026/2026-04/` |
| 8 | `screenshot_2026-05-11_at_10.42.15.png` | Screenshot name pattern + date |
| 9 | `expenses_2026.csv` | Plain-text CSV preview → `Finance/Expenses` |
| 10 | `notes_meeting.txt` | Meeting notes keyword → Notes |
| 11 | `lecture_notes_week3.md` | Markdown preview → Student/lecture rules |
| 12 | `config_backup.json` | Developer config → Code/config |
| 13 | `project-backup.zip` | Archive category |
| 14 | `setup_installer.exe` | Installer/archive category (harmless placeholder, **not** an executable) |
| 15 | `ubuntu-24.04.iso.crdownload` | Watch Mode ignores `.crdownload` until download completes |
| 16 | `contract_draft_final_v2.docx` + others | Total = 16 files; reset before every take |

**Reset before every take** so the scan count is always 16:

```bash
python3 scripts/create_demo_folder.py
```

---

## 3. The 90-second demo — hook and second-by-second script

**Target length:** 1:30. **Tone:** confident, fast, zero fluff. **Golden rule:** show the mess, show the magic, show the undo.

### The 5-second hook (0:00–0:05)

**Visual:** full-screen Explorer on `Messy_Downloads` — 16 chaotic files, name column ugly (`scan_0042.pdf`, `report (1).pdf`, `IMG_20260315_1420.jpg`, `setup_installer.exe`), then a hard cut to the TidyLocal Organize page with the violet glow.

**On-screen text (large, bold, 2 lines max):**

> **Your Downloads folder, fixed in 60 seconds.**
> **100% offline. Nothing leaves your PC.**

**Voiceover (pick one):**

- *"This messy folder has 16 files and zero organization. I'm going to fix it in under a minute — with AI that runs entirely on this machine."*
- *(Alt, punchier)* "No cloud. No upload. No subscription. Just a Rust app that cleans your Downloads folder in one click — and can undo everything."

> Do **not** spend the hook on the logo or a title card. Start on the mess, then cut to the app.

### Second-by-second timeline

| Time | Visual / Action | Voiceover / caption |
| --- | --- | --- |
| **0:00–0:05** | Explorer on `Messy_Downloads`, scroll once, highlight `report (1).pdf`. Hard cut to TidyLocal Organize. | Hook (above). Caption: **"16 files → 0 effort"** |
| **0:05–0:12** | App already open (or launched via tray / `Alt+Shift+T`). Click the search/palette button or press `Ctrl+K` briefly, press `Esc`. | "This is TidyLocal — a tiny, local-first desktop app built with Rust and Tauri." |
| **0:12–0:20** | Click **Choose Folder** → pick `demo-sandbox/Messy_Downloads`. Six category badges animate in: PDFs 3, Images 3, Documents 2, Archives 2, Code 1, Others 5. | "Drop in any folder. It reads every file locally — PDF text, DOCX, even EXIF photo metadata." |
| **0:20–0:28** | Click **Scan & Analyze with AI**. Progress bar sweeps. Tier badge reads **Rules engine** (0 AI). Table fills. | "Tier one is pure deterministic rules — no model needed, runs on any PC. It's instant." |
| **0:28–0:40** | Hover `scan_0042.pdf` row: suggested `2026-03 Invoice - Acme Cloud.pdf` → `Finance/2026/` · 96%. Zoom/call-out the confidence pill. | "Invoices get dated, renamed and filed by year — the content is read from the PDF itself, not just the filename." |
| **0:40–0:48** | Scroll to `IMG_20260315_1420.jpg`: `2026-03-15 IMG 1420 - Canon EOS R6.jpg` → `Photos/2026/2026-03/`. | "Photos are sorted by EXIF date and camera model into Year/Month folders — zero AI overhead." |
| **0:48–0:55** | Show `report (1).pdf` with red **Duplicate** badge (SHA-256 matched). Click **Move Duplicates to Trash** (1 file) — button updates. | "Byte-identical duplicates are caught with SHA-256. One click sends copies to the Recycle Bin — recoverable, never deleted." |
| **0:55–1:04** | Click **Folder Tree View** toggle. Collapsible tree expands: `Finance/2026/`, `Photos/2026/2026-03/`, `Photos/2026/2026-04/`, `Documents/…`, `Code/…`. Collapse one folder. | "Before anything moves, flip to Folder Tree View to see the exact after-state. This is a dry run — nothing touches disk yet." |
| **1:04–1:10** | Back to **Table View**. Open `Ctrl+K` palette: show actions — *Apply suggested changes*, *Switch tier: Local AI*, *Undo last batch*. Press `Esc`. | "Power users live in the command palette — scan, apply, undo, switch AI tiers, all from the keyboard." |
| **1:10–1:16** | Show **Settings → Analysis engine** for 2 seconds (Rules selected, Local AI card with `llama3.2`), then back to Organize. | "Prefer an LLM? Flip to Local AI with Ollama — llama3.2, mistral, or moondream for vision. Or plug in any OpenAI-compatible endpoint. You choose." |
| **1:16–1:22** | Click **Apply Changes (15)**. Toast: "15 files organized. Undo is available in History." Cut to Explorer showing the cleaned `Messy_Downloads` tree. | "Apply. Clean names, real folders, collisions handled safely." |
| **1:22–1:26** | Open **History & Undo** → latest batch expanded → click **Undo this batch**. Toast: restored. Cut to Explorer: original names are back. | "And the best part — one click undoes the entire batch. Exact original paths, every time." |
| **1:26–1:30** | Outro card over the banner: logo, tagline, GitHub URL, MIT badge. Optional picture-in-picture of Watch Mode. | "TidyLocal is free, open source, MIT-licensed. Link in the description — bring your own Ollama, or just use Rules mode. Star it on GitHub." |

**End-card text:**

> **TidyLocal v0.2.0** — Ultra-Lightweight, 100% Local-First AI File Organizer &amp; Hybrid Search
> Built with Rust & Tauri v2 · MIT · `github.com/tidylocal/tidylocal`
> *Windows · macOS · Linux — Rules mode works offline on any PC; Local AI via Ollama.*

### Optional B-roll shots (if you have seconds to spare)

- **Watch Mode:** enable Watch Mode on `Messy_Downloads`, drag `IMG_20260402_0912.jpg` into the folder, show the `tidylocal://watch-event` row appear and the file move into `Photos/2026/2026-04/`.
- **MCP server:** terminal running `tidylocal.exe --mcp` or Claude Desktop calling `scan_and_preview_folder`.
- **Duplicate trash:** before/after Recycle Bin.

---

## 4. Recording setup

1. **Reset the sandbox:** `python3 scripts/create_demo_folder.py`
2. **Clean desktop:** hide desktop icons (`Right-click desktop → View → Show desktop icons` off), close Slack/Discord, enable **Focus Assist / Do Not Disturb**, silence phone.
3. **Resolution:** 1920×1080 monitor, app window at **1440×900** (or 1440×980) positioned centred; browser preview holds sample data, so for real files use the **packaged Tauri app** (`npm run tauri:dev` or the release exe).
4. **Recorder:** OBS Studio 30+, Display or Window Capture, **1080p60**, MP4 (H.264, CQ 18–20, NVENC or x264). Record mic separately if possible.
5. **Cursor:** enable a mouse-click highlight (OBS "Cursor highlight" plugin or Windows PowerToys Mouse Utilities / Pointer focus) so viewers can follow clicks.
6. **Font sizes:** app text is dense at 1080p; zoom the app window slightly or keep it at 1440×900 on a 1080p canvas so the table is readable in 720p playback.
7. **Warm-up take:** do one silent rehearsal, confirm Onboarding is already completed (so no welcome modal surprises) and Ollama status is green (or red works too — Rules mode is the hero).
8. **Rehearse the hook:** record 3 separate takes of the 5-second hook and pick the sharpest.

---

## 5. Editing & converting a highlight clip to `assets/demo.gif`

Trim a tight 7–9 second highlight (table → apply → tree is the most visually dense) from the MP4:

```bash
# 2-pass palette in one filter graph; 960px wide, 12 fps, loops forever
ffmpeg -ss 00:00:26 -t 00:00:08 -i tidylocal-demo-90s.mp4 \
  -vf "fps=12,scale=960:-1:flags=lanczos,split[s0][s1];[s0]palettegen=max_colors=128:stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle" \
  -loop 0 assets/demo.gif
```

- Keep the file **under ~4 MB** (GitHub renders large GIFs slowly inside READMEs).
- Replace the current `assets/demo.gif` (browser-preview walkthrough) with the real-screen clip when ready; it is embedded at the top of `README.md`.
- Rebuild the generated walkthrough loop at any time with `node scripts/capture_screenshots.mjs && python3 scripts/build_demo_gif.py`.

### Replacing screenshots

- Manual: capture at **1440×980** (or 2× retina), PNG, dark theme, save over `assets/screenshot-*.png`.
- Automated (browser preview): with `npm run preview -- --port 4173 --strictPort` running, execute `node scripts/capture_screenshots.mjs` — it drives headless Chrome/Edge and rewrites all screenshots plus `.demo-frames/`.
- For launch-grade captures, run the script against the packaged app manually, or retake Watch Mode with real watched folders so the empty-state disclaimer is replaced by live data.

### Social preview on GitHub

Open **Repository → Settings → General → Social preview** and upload `assets/social-preview.png` (1280×640). Add repository topics:
`tauri`, `rust`, `rustdesktop`, `file-organizer`, `local-first`, `privacy`, `ollama`, `ai`, `desktop-app`, `react`, `typescript`, `mcp`.

---

## 6. Git, GitHub and the first release

From `D:/tadylocal` (Git 2.40+; set your Git identity first if you have never committed):

```bash
git config --global user.name "Ermiyas Chane"
git config --global user.email "ermiyaschane@outlook.com"

git init -b main
git add .
git status                       # confirm node_modules, target, dist, demo-sandbox are NOT staged
git commit -m "chore: release TidyLocal v0.2.0

- local-first AI file organizer (Rust + Tauri v2 + React 19 + TS 5.9)
- 3-tier engine: deterministic rules, Ollama local AI, optional cloud
- EXIF photo sorting, SHA-256 duplicate detection, dry-run + folder tree
- Watch Mode, system tray, global shortcut, command palette, rule presets
- SQLite history with exact-path undo, MCP stdio server (--mcp)
- security & reliability hardening: OS keychain credentials, canonical path
  containment, crash-safe SQLite WAL journaling, strict CSP, bounded extraction
- release assets, demo sandbox generator, CI + release workflows, 62 tests"
```

Create the empty GitHub repository (no README, no `.gitignore`, no license) at
`https://github.com/new` under the `tidylocal` org (or your personal account),
named `tidylocal`, then:

```bash
# canonical org repo used by the README and badges
git remote add origin https://github.com/tidylocal/tidylocal.git
# or, if you publish under your personal account instead:
# git remote add origin https://github.com/netkuku2-stack/tidylocal.git

git push -u origin main
```

Push the version tag — this triggers `.github/workflows/release.yml`:

```bash
git tag -a v0.2.0 -m "TidyLocal v0.2.0 — document intelligence & hybrid search"
git push origin v0.2.0
```

If you choose the personal-account remote, update the repo links in
`README.md`, `RELEASE_GUIDE.md` and the banner footer (`scripts/generate_banner.py`)
so everything points at one canonical repository.

### What happens after the tag

1. GitHub Actions runs three matrix jobs (`ubuntu-latest`, `windows-latest`, `macos-latest`).
2. `tauri-apps/tauri-action@v0` builds and creates a **draft release** with:
   - Windows: `tidylocal_0.1.1_x64-setup.exe` (NSIS) and `.msi` (WiX)
   - macOS: `.dmg` (Apple Silicon + Intel)
   - Linux: `.AppImage` and `.deb`
3. Open **Releases → draft**, paste the release notes (below), review assets, **Publish release**.
4. Confirm Actions has `contents: write` (already set in the workflow) and that the repo is public before the first tag.

### Suggested release notes

```markdown
## TidyLocal v0.2.0 — your files, your machine, your rules

The first public release of TidyLocal: a 100% private, local-first desktop
file organizer built with Rust and Tauri v2, now with local document
intelligence and hybrid search.

### Highlights
- 🧠 3-tier engine — deterministic Rules (no AI, any PC), Local AI via Ollama, optional OpenAI-compatible Cloud
- 🔍 Dry-run preview table + collapsible Folder Tree View (nothing moves until you click Apply)
- ↩️ One-click Undo from SQLite history — exact original paths restored, empty folders removed
- 📷 Zero-AI EXIF photo sorting into `Photos/YYYY/YYYY-MM/`
- 🧬 SHA-256 duplicate detection with "Move Duplicates to Trash"
- 👀 Watch Mode (2s debounce, ignores partial downloads) + system tray + `Alt+Shift+T`
- ⌘ Ctrl+K command palette, community rule presets, first-run health check
- 🔌 `--mcp` stdio server with `scan_and_preview_folder` and `organize_folder`
- 📴 Offline UI, bundled Inter font, no telemetry
- 🔐 **v0.1.1 security & reliability hardening** — cloud API keys stored in the OS keychain (Windows Credential Manager / macOS Keychain / Linux Secret Service), never SQLite or the UI; canonical path containment rejects traversal, absolute/UNC paths, symlinks and cross-volume escapes; move batches journaled as `pending` in SQLite WAL mode before any file is touched, with crash reconciliation and per-file undo outcomes
- 🛡️ Strict Tauri CSP, least-privilege capabilities (filesystem plugin removed, opener allowlisted to http/https/mailto), bounded file extraction and scan caps, SHA-pinned CI with a mandatory test gate before release builds
- 🔎 **v0.2.0 hybrid local search** — dedicated Search & Ask workspace with FTS5 BM25 keyword search, optional Ollama semantic embeddings fused through Reciprocal Rank Fusion, incremental indexing (SHA-256 + `modified_at` skip), XLSX/ODS text extraction, highlighted snippets, type filters, file details and indexed-only Open / Reveal actions
- ⌨️ `Ctrl+K` command palette now includes a pinned “Search files for …” action that opens Search & Ask with the typed query

### Downloads (unsigned builds)
Use the platform asset below. Windows may show SmartScreen ("More info → Run anyway");
macOS may require right-click → Open. Portable Windows exe: extract the NSIS installer
or run `npm run tauri:build -- --no-bundle` locally.

### Known limitations
- Cloud mode requires you to enter your own endpoint and API key
- Semantic search requires an Ollama embedding model (for example `nomic-embed-text` or another embed-capable model); FTS5 keyword search works fully offline without Ollama
- OCR for scanned PDFs/images and a persistent knowledge graph are not part of this release
- macOS builds are not notarized
- No auto-updater yet

**MIT License · © 2026 Ermiyas Chane**
```

---

## 7. Verification commands before tagging

```bash
npm ci                             # Node 20+; lockfile-exact install
npm run typecheck                  # tsc -b
npm run build                      # tsc -b && vite build
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
cargo check --manifest-path src-tauri/Cargo.toml
```

- v0.2.0 local results on 2026-12-16: `npm run typecheck` and `npm run build` pass (JS 353.80 kB / 104.74 kB gzip); `cargo test --manifest-path src-tauri/Cargo.toml --all-targets` reports **76 passed / 0 failed**, zero warnings; `npm run tauri:build -- --no-bundle` produced `src-tauri/target/release/tidylocal.exe` (20 MB, v0.2.0).
- v0.2.0 search and document-intelligence tests cover: incremental indexing with unchanged-file skipping (mtime+size fast path and SHA-256), deleted-file pruning, FTS5 BM25 keyword ranking with snippet markers and category filters, injection-safe FTS query building, XLSX (`xl/sharedStrings.xml` + sheet) and ODS (`content.xml`) extraction, 8 KB extracted-text cap, embedding encode/decode roundtrip, cosine similarity (parallel/opposite/orthogonal/invalid), Reciprocal Rank Fusion ordering and deterministic ties, semantic-only ranking from `embedding_blob`, keyword-only fallback, hybrid labelling, and indexed-path-only checks.
- v0.1.1 local results on 2026-12-16: `npm run typecheck` and `npm run build` pass; `cargo test --manifest-path src-tauri/Cargo.toml --all-targets` reports **62 passed / 0 failed**, zero warnings (33 → 62 tests with 29 new security/reliability tests); `npm run tauri:build -- --no-bundle` produced `src-tauri/target/release/tidylocal.exe` (≈19 MB, v0.1.1).
- v0.1.1 security & reliability hardening verified by tests: canonical path containment (`resolve_safe_target` rejects traversal, absolute/drive/UNC paths, symlinked destinations and sources), crash-safe SQLite WAL journaling (`pending` → `applied` / `partial`, startup reconciliation), cross-volume copy-verify-fsync-rename moves, per-file undo conflict outcomes, OS keychain credential storage (no secrets in SQLite or UI), strict AI output allowlist and custom-rule precedence, bounded extraction (8 KB plain text, 2 MB DOCX XML, 50 MB PDF/image cap) and 5,000-file scan cap, plus a `--mcp` schema that never requests a cloud API key.
- CI (`.github/workflows/ci.yml` + `release.yml`): SHA-pinned actions, `npm ci`, least-privilege per-job `permissions`, and a mandatory `typecheck` + `build` + `cargo test` gate before any release build.
- Earlier v0.1.0 release binary, smoke-tested over MCP (`tidylocal.exe --mcp`) against `demo-sandbox/Messy_Downloads`: `initialize`, `tools/list`, `scan_and_preview_folder` (16 suggestions) and `organize_folder` (refuses without `confirm`, then moved 11 files inside the scanned folder and recorded the batch in SQLite).
- **Bugs found by the real EXE and fixed:**
  1. `resolve_target` climbed two parent levels, moving files to a sibling folder outside the picked folder. It now resolves against the source file's own folder and strips `..` components.
  2. `find_date`'s ISO regex accepted single-digit alternatives first, truncating `2026-02-18` to `2026-02-01`. Two-digit day/month branches now come first.
  3. Keyword matching took the first hit in list order, so a contract's "invoice" clause beat its filename. All keywords are now scored (filename hit = 12, content hit = 1, capped at 4) and the best score wins; an `expense` keyword was added.
  4. EXIF `DateTimeOriginal` was looked up in `In::PRIMARY` (it lives in the Exif sub-IFD) and `display_value()` wrapped ASCII in quotes (`_Canon EOS R6_`). Fields are now searched across all IFDs and raw `Value::Ascii` bytes are decoded.
  5. Initial Rust compile errors fixed: closure parameter type annotation in `scan_directory`, `pub(crate)` visibility of `WatchState::running`, missing `tauri::Manager` import in `lib.rs`, a `mut` transaction handle in `db.rs`, and a temporary-borrow lifetime in `util.rs::path_within`.
- `@tauri-apps/plugin-opener` v2 exports `revealItemInDir` (not `revealItem`); the IPC wrapper and `OllamaStatus` refresh were fixed for a clean `tsc -b`.
- The Tauri CLI flag for a portable binary is `--no-bundle` — `--bundles none` is rejected on Windows (`possible values: msi, nsis`).
- `npm` uses an override pinning `@babel/core` to `7.29.19` because `@babel/core@7.29.20` on the registry references an unpublished `@babel/helpers@^7.29.20`. Keep the `overrides` block in `package.json` until upstream settles.
- Rust requires **1.94+** (global-shortcut plugin MSRV). On first run, `cargo` fetches crates and compiles ~400 dependencies — expect several minutes.

---

## 8. Launch copy (ready to paste)

### Reddit

- **r/selfhosted** — *"I built a 100% local-first AI file organizer in Rust + Tauri — Rules mode works offline, Ollama optional, full undo"*
- **r/opensource** — *"TidyLocal v0.1.1 — MIT-licensed desktop file organizer that sorts Downloads by reading file contents, sorting EXIF photos, and undoing everything in one click"*
- **r/rust** — *"Show r/rust: local-first file organizer — 3-tier analysis (deterministic rules / Ollama / cloud), SQLite undo, notify watcher, MCP server mode"*
- **r/commandline / r/linux** — mention Linux `.AppImage`/`.deb` artifacts and the `--mcp` headless mode.

Body skeleton:

> I got tired of cloud file organizers that want my entire Downloads folder on their servers, so I built TidyLocal — a small Rust + Tauri v2 desktop app (Windows/macOS/Linux) that does everything on-device:
> - reads text from PDF/DOCX/TXT/MD/CSV/JSON and reads EXIF from photos
> - proposes clean names + folders with an explainable confidence score
> - dry-run table **and** folder tree preview before anything moves
> - byte-identical duplicate detection (SHA-256) → move copies to Trash
> - background Watch Mode with 2s debounce, tray icon, `Alt+Shift+T` shortcut
> - every batch stored in SQLite; **one-click Undo** restores exact original paths
> - Rules tier is 0-AI and works on any PC; optionally plug local Ollama (llama3.2/mistral/moondream) or any OpenAI-compatible endpoint
> - also ships an `--mcp` mode so Claude Desktop/Cursor can call `scan_and_preview_folder`
>
> It's MIT, no telemetry, no account. Demo GIF and screenshots in the repo. Feedback welcome — especially which rule presets you'd want next.

### Hacker News (Show HN)

**Title:** `Show HN: TidyLocal – local-first AI file organizer in Rust and Tauri` or `Show HN: I built an offline Desktop organizer that can undo every move`

First comment: what it does, why local-first, what's deliberately *not* done (no telemetry, no cloud by default), request for feedback on rule presets and Windows/macOS packaging.

### Short post / X / LinkedIn

> Your Downloads folder, fixed in 60 seconds — offline. 🗂
> TidyLocal v0.1.1: Rust + Tauri, EXIF photo sorting, SHA-256 duplicate finder, Watch Mode, one-click Undo, optional local Ollama. Free & MIT.
> ▶️ github.com/tidylocal/tidylocal

---

## 9. Common launch issues

| Symptom | Fix |
| --- | --- |
| Actions workflow starts but release is missing | Releases are created as **draft** — open Releases and publish. Ensure `permissions: contents: write` exists at workflow top level. |
| Windows installer unsigned / SmartScreen | Expected for v0.1.1. Add code-signing cert secrets and `bundle.windows.certificateThumbprint` later; users can "More info → Run anyway". |
| macOS app won't open | Right-click → Open, or `xattr -dr com.apple.quarantine /Applications/TidyLocal.app`; notarization is on the roadmap. |
| `npm install` fails on `@babel/helpers` | Keep the `overrides` block; run `npm install` again after clearing `node_modules/.package-lock.json` or use `npm ci` (lockfile committed). |
| `cargo` not found in a fresh terminal | `rustup` installs to `~/.cargo/bin`; add it to PATH or use the Rust installer, then reopen the shell. |
| Demo files already moved after a test | Re-run `python3 scripts/create_demo_folder.py` to reset the sandbox. |

---

*MIT License · © 2026 Ermiyas Chane <ermiyaschane@outlook.com>*
