# TidyLocal

<p align="center">
  <img src="assets/github-banner.png" alt="TidyLocal — Ultra-Lightweight, 100% Local-First AI File Organizer • Built with Rust & Tauri v2" width="100%">
</p>

<p align="center">
  <strong>Your files. Your machine. Your rules.</strong> A 100% private, local-first AI desktop utility that scans messy folders, understands what is inside your files, and organizes them into clean names and folders — with a safe dry-run preview and one-click undo.
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-yellow.svg" alt="License: MIT"></a>
  <a href="https://v2.tauri.app"><img src="https://img.shields.io/badge/Tauri-v2-24C8DB?logo=tauri&logoColor=white" alt="Tauri v2"></a>
  <img src="https://img.shields.io/badge/Rust-1.94%2B-000000?logo=rust&logoColor=white" alt="Rust">
  <img src="https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=white" alt="React 19">
  <img src="https://img.shields.io/badge/TypeScript-5.9-3178C6?logo=typescript&logoColor=white" alt="TypeScript 5.9">
  <img src="https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey" alt="Platforms">
  <img src="https://img.shields.io/badge/Releases-tags%20v*%20workflow-blue" alt="Release workflow">
  <a href="CONTRIBUTING.md"><img src="https://img.shields.io/badge/PRs-welcome-7C6BF5.svg" alt="PRs welcome"></a>
</p>

<p align="center">
  <sub>Status: <strong>v0.2.2</strong> · self-defending release gate, single-source version &amp; verifiable downloads · <a href="RELEASE_GUIDE.md">launch kit &amp; demo script</a></sub>
</p>

---

## Install

Download the installer for your platform from the [latest release](https://github.com/netkuku2-stack/tidylocal/releases/latest):

| Platform | Asset | Notes |
| --- | --- | --- |
| Windows (x64) | `TidyLocal_<version>_x64-setup.exe` (NSIS) | Unsigned — see the SmartScreen note below |
| Windows (x64) | `TidyLocal_<version>_x64_en-US.msi` (WiX) | Unsigned — see the SmartScreen note below |
| macOS (Apple Silicon) | `TidyLocal_<version>_aarch64.dmg` | Unsigned and not notarised |
| Linux (amd64) | `TidyLocal_<version>_amd64.AppImage` or `TidyLocal_<version>_amd64.deb` | No signature |

> **These builds are unsigned.** No code-signing certificate or Apple notarisation is used. On Windows, SmartScreen will show *"Windows protected your PC"*. Click **More info**, then **Run anyway** — only after you have verified the checksum below. On macOS, right-click the app and choose **Open** the first time, or clear the quarantine attribute with `xattr -d com.apple.quarantine /Applications/TidyLocal.app`.

**Verify your download before running it.** Every release publishes a `SHA256SUMS.txt` listing the SHA-256 hash of each asset. The file is generated and checked by the release workflow before the release is published.

Windows (PowerShell):

```powershell
Get-FileHash .\TidyLocal_0.2.2_x64-setup.exe -Algorithm SHA256
# Compare the Hash value with the matching line in SHA256SUMS.txt from the release.
```

macOS / Linux:

```bash
shasum -a 256 TidyLocal_0.2.2_aarch64.dmg   # macOS
sha256sum TidyLocal_0.2.2_amd64.AppImage    # Linux
# Or, with SHA256SUMS.txt beside the downloaded files:
shasum -a 256 --check SHA256SUMS.txt
```

The workflow refuses to publish a release unless the exact expected asset set is present. A documented, disabled signing step using [SignPath Foundation](https://signpath.org/) (free for OSI-licensed projects such as this MIT project) is in `.github/workflows/release.yml` for a future cycle; enabling it requires project enrolment and maintainer-provided secrets. See [RELEASE_BLOCKERS.md](RELEASE_BLOCKERS.md) for the remaining release blockers and the exact maintainer commands.

---

## ▶️ Watch the 2-minute launch demo

<p align="center">
  <a href="assets/tidylocal-demo-2min.mp4" title="Play the TidyLocal 2-minute launch demo (1080p, with sound)">
    <img src="assets/tidylocal-demo-2min-poster.jpg" alt="TidyLocal 2-minute launch demo — click to play the 1080p video" width="92%">
  </a>
</p>

<p align="center">
  <a href="assets/tidylocal-demo-2min.mp4"><strong>▶ Play <code>assets/tidylocal-demo-2min.mp4</code></strong></a>
  &nbsp;·&nbsp; 1080p / 30 fps / 2:00 / with ambient soundtrack
</p>

A complete, scripted walkthrough of the real app (recorded from the UI, then composited with motion-graphics overlays and an original lo-fi bed):

| Time | Chapter | What you see |
| --- | --- | --- |
| 0:00 – 0:05 | **Hook** | A chaotic 42-item Downloads folder snaps into clean, EXIF-dated folders — *"Stop wasting hours sorting messy folders. Meet TidyLocal."* |
| 0:05 – 0:20 | **Onboarding & privacy** | First-run tour and health check: **100% Local-First · Zero Cloud Uploads · <21 MB Rust binary**. |
| 0:20 – 0:45 | **Organize workspace** | Scan `Messy_Downloads` → review AI-renamed PDFs/DOCX, duplicate flags and zero-AI EXIF sorting into `Photos/2026/2026-03/`. |
| 0:45 – 1:00 | **Folder tree & duplicates** | Toggle **Folder Tree View** for the exact "after" structure, then send byte-identical copies to the Trash. |
| 1:00 – 1:15 | **Apply & one-click undo** | Apply the batch, then roll it back from History in a single click. |
| 1:15 – 1:30 | **Watch Mode & command palette** | Live automation feed plus `Ctrl+K` / `Cmd+K` keyboard control. |
| 1:30 – 1:45 | **3-tier engine & MCP server** | Rules, Ollama or Cloud API — plus `tidylocal --mcp` exposing two tools over stdio. |
| 1:45 – 2:00 | **Outro & CTA** | Free & open-source (MIT) · star on GitHub · Windows, macOS & Linux. |

> The video is generated entirely from source: `scripts/record_demo_video.py` drives the real UI in Chrome via Playwright, `scripts/build_demo_video.py` retimes the footage, renders every overlay/panel/chart card and synthesises the soundtrack, and FFmpeg encodes the final H.264/AAC MP4.

---

## 🎬 90-Second Demo & Workflow

<p align="center">
  <img src="assets/demo.gif" alt="TidyLocal walkthrough: onboarding, health check, live UI, dry-run table, folder tree, Watch Mode and History" width="88%">
</p>

> The loop above is captured from the real UI in the browser preview. The
> full packaged-app recording shot list and the 1:30 narration script live in
> **[RELEASE_GUIDE.md](RELEASE_GUIDE.md)**.

**The workflow, in five steps:**

1. **Drop a folder** — pick Downloads, Desktop, or any messy directory. TidyLocal reads metadata, previews, EXIF and hashes for duplicates locally.
2. **Scan & Analyze** — Tier 1 rules (optionally Local AI or Cloud) propose a clean name, target folder, confidence and reason for every file.
3. **Review the dry-run** — check the table, or flip to **Folder Tree View** to see the exact "after" structure before anything moves.
4. **Apply Changes** — collision-safe moves create folders and record every path in local SQLite history. Copies can go to the OS Recycle Bin in one click.
5. **Undo anything** — one click in History & Undo restores exact original paths and removes folders the batch created.

### Screenshots

| Organize — dry-run preview | Organize — folder tree view |
| --- | --- |
| ![Organize workspace with detected file badges and dry-run preview table](assets/screenshot-organize.png) | ![Folder tree preview showing the resulting folder structure](assets/screenshot-tree.png) |

| Watch Mode — live automation | History & Undo — reversible batches |
| --- | --- |
| ![Watch mode page with folder controls and live activity feed](assets/screenshot-watch.png) | ![History page with applied batches and one-click undo](assets/screenshot-history.png) |

<p align="center">
  <img src="assets/screenshot-command-palette.png" alt="Raycast-style command palette opened with Ctrl+K" width="88%">
</p>

<p align="center">
  <sub>Command palette (Ctrl+K / Cmd+K) · <a href="assets/screenshot-onboarding.png">onboarding</a> · <a href="assets/screenshot-settings.png">settings</a> · <a href="assets/screenshot-about.png">about</a></sub>
</p>

### Try the demo sandbox

Generate a realistic 17-file messy Downloads folder (invoices, EXIF photos, DOCX, a byte-identical duplicate and a partial `.crdownload`) and run the same flow yourself:

```bash
python3 scripts/create_demo_folder.py    # writes demo-sandbox/Messy_Downloads/
```

`demo-sandbox/` is git-ignored and can be reset at any time before recording.

---

## Why TidyLocal

Cloud file organizers upload your documents. TidyLocal does not need the cloud at all. Scanning, text extraction, hashing, SQLite history, watching and file moves all happen in Rust on your computer. AI is optional and runs through a locally installed Ollama server. Nothing is uploaded unless you explicitly enable Cloud mode.

## Features

- **Native folder scanning** — recursive or top-level, metadata, ~1,500-character text previews from TXT/MD/CSV/JSON/PDF/DOCX, and JPEG thumbnails for vision models. Hidden and system files are skipped.
- **Dry-run preview** — review every suggested name, destination folder, confidence and reason before anything moves.
- **One-click undo** — every applied batch is recorded in `tidylocal_history.db`; undo restores exact original paths and removes folders created by that batch.
- **3-Tier Hybrid Engine** — choose deterministic rules, local Ollama, or an optional OpenAI-compatible endpoint.
- **Watch Mode** — a background `notify` watcher with a 2-second debounce ignores `.part` / `.crdownload` / `.tmp` files until downloads finish, then analyzes and moves new files automatically. Every auto-move is undoable.
- **System tray + global shortcut** — close to tray, tray menu (Open / Toggle Watch / Quit), and `Alt+Shift+T` to focus or hide the window from anywhere.
- **Duplicate detection** — partial-then-full SHA-256 hashing flags byte-identical files in the preview; copies can be moved to the OS Recycle Bin with one click.
- **Persistent settings** — engine tier, model, cloud credentials, custom rules, watched folders and tray preference are saved in SQLite and restored on launch.
- **Command palette** — press `Ctrl+K` / `Cmd+K` (or the top-bar search button) to select a folder, scan, apply, undo, toggle Watch mode, switch tiers and navigate — all from the keyboard.
- **Rule presets** — one-click community packs for students, developers, freelancers and creators, available in Settings and on the Organize empty state.
- **First-run health check** — a dismissible two-step welcome explains the three tiers, pings Ollama, and can test-scan your Downloads folder immediately.
- **Zero-AI EXIF photo sorting** — `kamadak-exif` reads `DateTimeOriginal` and camera model from JPEG, TIFF and WebP files, sorting into `Photos/YYYY/YYYY-MM/` with no model and no network.
- **Folder tree preview** — switch the dry-run preview between a table and a collapsible "after" folder tree that shows the exact resulting structure.
- **MCP server mode** — `tidylocal --mcp` exposes `scan_and_preview_folder` and `organize_folder` over stdio for Claude Desktop, Cursor and local agents. Moves require explicit confirmation and stay inside the named folder.
- **Offline UI** — Inter font is bundled; there are no CDN assets.
- **Search & Ask (v0.2.0)** — a dedicated Search workspace with instant search-as-you-type, type filters (All, PDFs, Docs, Sheets, Photos), highlighted snippets, file details, and one-click Open file / Reveal in folder. `Ctrl+K` (or any typed text in the command palette) jumps straight into a search.
- **Hybrid local search engine (v0.2.0)** — SQLite FTS5 BM25 keyword search over file names, paths and extracted text fused via Reciprocal Rank Fusion with local semantic vector search (Ollama `/api/embeddings`, cosine similarity in Rust over `embedding_blob` vectors). If Ollama is offline or no embedding model is installed, results degrade cleanly to FTS5 keyword search with a visible notice.
- **Incremental document indexer (v0.2.0)** — `indexed_files` + `files_fts` live in the existing `tidylocal_history.db`. Unchanged files are skipped using SHA-256 plus `modified_at` (fast mtime+size check first), deleted files are pruned, and extracted text is capped at 8 KB per file. Spreadsheet text extraction reads `xl/sharedStrings.xml` + the first worksheet from XLSX and `content.xml` from ODS using the existing `zip` crate — no new native dependencies.
- **Document intelligence extraction (v0.2.0)** — search indexing covers TXT, MD, CSV, JSON, code files, PDF (lopdf), DOCX/ODT, XLSX and ODS.
- **Concrete folders & honest apply outcomes (v0.2.1)** — Tier 1 rules and AI analysis always assign a concrete folder (`Documents`, `Images`, `Code`, `Archives`, `Media`, `Installers`, `Others`) unless you opt into **Rename in place**. No-op rows show **Same folder** / **No change**, start unchecked, and never get renamed to `name_1.ext`. Per-file results from the Rust backend mark a row **Applied** only when that exact file moved or was renamed.
- **Cancel & Clear workspace (v0.2.1)** — a Rust `AtomicBool` cancellation token lets you stop a scan or analysis mid-flight; **Clear** resets the Organize workspace back to the drop zone.
- **Scalable History & undo (v0.2.1)** — search by filename/folder/batch ID, filter pills (All, Applied, Rolled back, Watch auto-moves), paginated **Load more**, and a guarded **Clear history logs** action that deletes only SQLite history rows and never touches files on disk. Consecutive Watch Mode auto-moves from one folder within five minutes collapse into a single **Watch session** batch.
- **Inline editing, Quick Peek & stats (v0.2.1)** — click any suggested name or target folder to edit it before applying; reveal a file in Explorer/Finder or open a lightweight **Quick Peek** popover with extracted text and EXIF metadata; the Organize summary bar shows selected file size and reclaimable duplicate space.
- **Messy-suffix cleanup (v0.2.1)** — deterministic cleanup strips accidental trailing `1 1 1` / `_1_1` / `111111` spam from suggested names while keeping real dates like `2026-11-11`.
- **Community rule packs (v0.2.1)** — export your custom rules as a portable `.json` rule pack and import packs from others with schema validation (unsafe destinations and empty patterns are rejected).
- **Local OCR for scans and photos** — opt-in transcription of JPEG/PNG/WebP/TIFF/BMP images and raster PDF pages through a vision model on your own Ollama endpoint. Transcribed text feeds AI naming, Tier 1 keyword rules and the Search index.

## The 3-Tier Hybrid Engine

| Tier | Mode         | How it works                                                                                                                                                                                                             | Requirements                                                |
| ---- | ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------- |
| 1    | **Rules**    | Extension classification, keyword detection (`Invoice`, `Receipt`, `Resume`, `Contract`, `Screenshot`, `Report`…), EXIF photo dates/cameras, date extraction and filename cleanup. User rules always win.                                          | Any PC, no network                                          |
| 2    | **Local AI** | Extracted text + custom natural-language rules are sent to `http://localhost:11434/api/generate` with strict JSON output. Vision models get a resized thumbnail per image. Rule results are merged as a safety baseline. | Ollama + a local model (`llama3.2`, `mistral`, `moondream`) |
| 3    | **Cloud**    | OpenAI-compatible `/chat/completions` request using the endpoint, model and key from Settings.                                                                                                                           | Opt-in API key only                                         |

Rules mode is the default, so a fresh install is useful even before Ollama is configured. If an AI request fails or returns malformed JSON, the deterministic suggestions are kept.

## Quick start

Prerequisites: Node.js 20+, Rust 1.94+ (the global-shortcut plugin's minimum; latest stable recommended), and on Windows: WebView2 Runtime plus Visual Studio C++ Build Tools.

```bash
git clone https://github.com/netkuku2-stack/tidylocal.git
cd tidylocal
npm install
npm run tauri:dev
```

Browser-only UI preview (no native file operations):

```bash
npm run dev        # http://localhost:1420
npm run typecheck
npm run build
```

Build a release locally:

```bash
npm run tauri:build                  # NSIS / DMG / AppImage + deb
npm run tauri:build -- --no-bundle    # portable binary only (no installer)
```

The portable Windows binary is written to `src-tauri/target/release/tidylocal.exe`.

## MCP server mode (Claude Desktop, Cursor, local agents)

Run the same binary with `--mcp` to expose a standard JSON-RPC MCP server over newline-delimited stdio. No window opens and no extra runtime is installed.

```bash
src-tauri/target/release/tidylocal.exe --mcp
```

Add it to `claude_desktop_config.json` (adjust the absolute path for your machine):

```json
{
  "mcpServers": {
    "tidylocal": {
      "command": "C:\\Tools\\tidylocal.exe",
      "args": ["--mcp"]
    }
  }
}
```

Two tools are exposed:

| Tool | Purpose | Safety |
| --- | --- | --- |
| `scan_and_preview_folder` | Scan a folder and return dry-run suggestions with names, target folders, confidence and reasons. | Read-only; never moves files. |
| `organize_folder` | Apply chosen suggestions and record the batch in SQLite. | Requires `confirm: true`; every source path must be inside the folder you named. Undo from the desktop app's History page. |

Example agent call:

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "tools/call",
  "params": {
    "name": "scan_and_preview_folder",
    "arguments": { "path": "C:/Users/me/Downloads", "mode": "rules", "recursive": false }
  }
}
```

Cursor uses the same `mcpServers` shape in its MCP settings. The server writes protocol messages only to stdout; diagnostics go to stderr.

## Headless JSON CLI and project rules

For scripts, run the same executable with `--json` to get one dry-run report on stdout and exit. Nothing is moved and no window opens.

```bash
tidylocal.exe --json "C:/Users/me/Downloads"
tidylocal.exe --json "C:/Users/me/Downloads" --recursive --recipe finance --out report.json
tidylocal.exe --json --list-recipes
```

| Flag | Meaning |
| --- | --- |
| `-r`, `--recursive` | Include subfolders. |
| `--no-content` | Skip text extraction (faster, keyword-only reasons). |
| `--mode rules\|ollama\|cloud` | Analysis engine; `rules` is the offline default. |
| `--recipe <name>` | Start from a named rule recipe. |
| `--rules <path>` | Overlay an additional `.toml` rules file. |
| `--out <path>` | Write JSON to a file instead of stdout. |

Every report contains `version`, `root`, `mode`, `ruleSources`, the effective `rules`, `count` and `suggestions`. Paths always use forward slashes so scripts behave the same on Windows and Unix. Diagnostics go to stderr; exit code is `0` on success, `1` for argument errors and `2` for runtime errors.

### Project rules (`.tidylocal/rules.toml`)

A folder can carry rules that travel with the project. The file is read-only at scan time; it cannot execute code or move files by itself, and every destination must be a relative path inside the scanned folder.

```toml
# <scanned folder>/.tidylocal/rules.toml
extends = ["finance"]

[[rule]]
id = "client-a"
name = "Client A deliverables"
match = "*client-a*"
destination = "Clients/Client A"
enabled = true
```

Rules from `extends` recipes are applied first, then this file's rules override them by `id`. The GUI scans use the same resolver through the recipe picker; the CLI reports the exact sources it used in `ruleSources`.

### Recipes

Four built-in recipes (`student`, `developer`, `finance`, `media`) are compiled into the binary, so installation cannot lose them. Save your own with **Settings → Custom rules → Recipes → Save current rules**; they are stored as TOML under the app data directory (`%APPDATA%/io.github.netkuku2.tidylocal/recipes` on Windows) and can be shared or version-controlled. A user recipe with the same name overrides the built-in one. Both the GUI and `--recipe` / `--list-recipes` see the same set.

## OCR for scanned files

Plain-text extraction can't read a photographed receipt or a scanned PDF. TidyLocal can fill that gap with a vision model that already runs on your machine:

1. In **Settings → OCR for scanned files**, turn on local OCR and enter an installed Ollama vision model (for example `moondream` or `llava`). The endpoint is the same **Ollama connection** field; plain HTTP is only allowed on loopback.
2. When scanning, files with no extracted text are downscaled locally and sent to `/api/generate` one at a time. The transcription becomes the file's content preview, so both deterministic rules and Local AI can name and file the scan.
3. When indexing the Search workspace, files with an empty text field are transcribed in the background (up to 20 per run; later runs continue the queue). The text lands in SQLite FTS5, the chunk table and semantic backfill, so scanned documents become keyword-searchable.

OCR is off by default, never sends data to a cloud provider, and never blocks an operation: an offline Ollama server, missing model or undecodable page is reported in the index report (`ocrError`) or traced to stderr while the normal keyword workflow continues. Only the first embedded raster image from each of the first three PDF pages is considered, and images are capped before decoding. Benchmark numbers below exclude OCR because they depend on a local model.

Ollama models are classified into three independent slots — text (`llama3.2`, `qwen2.5vl:3b`), vision (`qwen2.5vl:3b`, `moondream`, `llava`) and embedding (`nomic-embed-text`, `bge`, `mxbai`). Empty slots adopt the first compatible installed model automatically; explicit picks are never overwritten. Rename & Organize falls back to deterministic Rules when no text model is installed, OCR skips silently without a vision model, and semantic search never sends text to a non-embedding model: HTTP 501 becomes a single calm notice with an in-app `ollama pull nomic-embed-text` action. The Search page shows OCR page counts, remaining-page actions, live `OCR X / Y` progress and a Stop OCR control; search-result rows whose text came from OCR carry a subtle badge. The top-bar Ollama pill opens a setup helper with copyable pull commands.

Two ignored integration tests let you verify OCR against your own files and local model. From `src-tauri`, after `ollama pull qwen2.5vl:3b`:

```bash
TIDYLOCAL_OCR_MODEL=qwen2.5vl:3b \
TIDYLOCAL_OCR_FILES='path/to/scan.jpg;path/to/screenshot.png;path/to/raster.pdf' \
TIDYLOCAL_OCR_EXPECT='expected phrase' \
cargo test --lib real_files_transcribe -- --ignored --nocapture

TIDYLOCAL_OCR_MODEL=qwen2.5vl:3b \
TIDYLOCAL_OCR_FILES='path/to/scan.jpg;path/to/raster.pdf' \
TIDYLOCAL_OCR_EXPECT='expected phrase' \
cargo test --lib real_files_become_searchable -- --ignored --nocapture
```

The first prints each transcription and checks the expected phrase; the second indexes copies of the files, runs the OCR backfill and asserts that the phrase is findable through FTS5. Set `TIDYLOCAL_OCR_THUMBNAILS_ONLY=1` on the first command to check image/PDF decoding without a model. `TIDYLOCAL_OCR_ENDPOINT` overrides the default `http://127.0.0.1:11434`.

## Performance

Measured on Windows x64 (release profile, local SSD, Ollama offline so results are deterministic). Reproduce the index/search table with `npm run benchmark` — it generates a temporary 5,000-file corpus, indexes it twice and runs 200 keyword searches, then prints the table. No network or local model is needed.

| Metric | Result | Conditions |
| --- | ---: | --- |
| Cold index throughput | ~5,000–5,500 files/s | 5,000 local `.txt` files, 4-pass parallel indexer |
| Cold index latency | ~0.9–1.0 s | same run, wall clock |
| Incremental re-index | ~200–220 ms | 5,000 unchanged files, fingerprint-only |
| Keyword search p50 | 27–28 ms | 200 queries, 20 results, FTS5 BM25 |
| Keyword search p95 | 37 ms | 200 queries, 20 results, FTS5 BM25 |
| Index database | 31.9 MB | SQLite file after indexing |

Startup and size budgets, measured from the release build (5 consecutive clean launches):

| Budget | Measured | Target |
| --- | --- | --- |
| Cold start to window/tray ready | 294–512 ms (median 341 ms) | < 1.5 s |
| Idle host RSS | 26–27 MB | < 120 MB |
| Installer (MSI / NSIS) | 6.24 / 3.98 MiB | < 12 MB |

The WebView2 helper processes add roughly 243–257 MB of *shared* working set (123–130 MB private) across the process tree; that runtime is system-wide and not attributable to TidyLocal alone. `RUST_LOG=info` emits `startup:` trace lines with elapsed milliseconds for the two startup phases.

Semantic search, sqlite-vec ANN and LLM reranking are excluded from the table because they depend on a running Ollama instance; they degrade gracefully to keyword results when it is unavailable.

## Release pipeline

Pushing a version tag (for example `git tag v0.2.2 && git push origin v0.2.2`) runs `.github/workflows/release.yml`:

1. A **test gate** verifies the tag matches the single-source version, then runs typecheck, frontend build and all Rust tests.
2. Three **build legs** (Windows, macOS, Linux) each have a hard timeout and attach their assets to a **draft** release only — no leg can publish.
3. A single **verify job** asserts the exact expected asset set (`.exe`, `.msi`, `.dmg`, `.AppImage`, `.deb`, `SHA256SUMS.txt` and `latest.json`), naming every missing asset, and only then publishes the draft as a normal (non-prerelease) release with notes extracted from `CHANGELOG.md`.

Expected assets:

- Windows: `.exe` (NSIS) and `.msi` (WiX)
- macOS: `.dmg`
- Linux: `.AppImage` and `.deb`
- Checksums: `SHA256SUMS.txt`
- Updater manifest: `latest.json` (requires updater signing keys — see [RELEASE_BLOCKERS.md](RELEASE_BLOCKERS.md))

`latest.json` is only emitted by `tauri-action` when the Tauri updater is configured. Until updater signing keys are configured, the verify gate will fail loudly naming `latest.json` rather than publishing an incomplete release. Builds are unsigned; see the [Install](#install) section for verification and SmartScreen guidance.

## Project structure

```
tidylocal/
├─ assets/                   # banner, screenshots, demo.gif and the 2-minute launch video
├─ demo-sandbox/             # generated messy folder (git-ignored)
├─ scripts/                  # icon, banner, demo folder, screenshot, GIF & demo-video pipelines
├─ src/
│  ├─ components/            # Sidebar, TopBar, AboutCard, palette, onboarding
│  ├─ features/organize/     # DropZone, badges, progress, table + folder tree
│  ├─ pages/                 # Organize, Search & Ask, Watch, History, Settings
│  ├─ store/AppStore.tsx     # React context: scan/apply/undo/watch/persistence
│  ├─ lib/tauri.ts           # typed IPC boundary with browser fallbacks
│  ├─ types/                 # shared domain contracts
│  ├─ data/                  # browser-preview sample data + rule presets
│  └─ index.css              # Tailwind v4 theme tokens and motion
└─ src-tauri/src/
   ├─ lib.rs                 # commands, plugins, tray, shortcut, setup
   ├─ models.rs              # camelCase serde IPC structs
   ├─ db.rs                  # SQLite history, moves and settings tables (+ index schema hook)
   ├─ extract.rs             # text / PDF / DOCX / XLSX / ODS / EXIF / thumbnail extraction
   ├─ ocr.rs                 # opt-in local vision OCR (images + raster PDF pages)
   ├─ indexer/               # incremental indexer, FTS5 BM25, sqlite-vec ANN, chunks, OCR backfill, RRF search
   ├─ cli.rs                 # headless --json scanner and rule resolution
   ├─ recipes.rs             # built-in + user rule recipes (TOML)
   ├─ project_rules.rs       # .tidylocal/rules.toml parser and safe overlay
   ├─ recipes/               # built-in recipe TOML files embedded into the binary
   ├─ rules.rs               # Tier 1 analysis (keywords, EXIF photos, dates)
   ├─ util.rs                # filename sanitising, collision-safe paths, tests
   ├─ mcp.rs                 # --mcp JSON-RPC tool server over stdio
   ├─ watch.rs               # debounced notify watcher
   ├─ tray.rs                # tray menu, close-to-tray, shortcut handling
   └─ commands/              # scan, analyze, ollama, files, settings, search, system, watch
```

### Reproducible assets

All marketing assets are generated from source, not hand-edited:

```bash
python3 scripts/generate_banner.py       # assets/github-banner.png + .svg + social-preview.png
python3 scripts/create_demo_folder.py    # demo-sandbox/Messy_Downloads/ (17 files)
node scripts/capture_screenshots.mjs     # real UI captures (needs `npm run preview` + Chrome/Edge)
python3 scripts/build_demo_gif.py        # assets/demo.gif from captured walkthrough frames
# 2-minute launch video (Playwright + Pillow + FFmpeg + numpy; needs Chrome, npm run preview running)
python3 scripts/record_demo_video.py     # .video-frames/raw/walkthrough.webm + timeline.json
python3 scripts/build_demo_video.py      # assets/tidylocal-demo-2min.mp4 (1080p, 120 s, with audio)
```

## Privacy & Security

- **v0.1.1 hardening:** cloud API keys live only in the OS keychain (never SQLite or the UI), every move is confined to the approved folder through canonical path containment (traversal, symlinks and cross-volume escapes rejected), and batches are journaled ahead in SQLite WAL mode (`pending` → `applied`) so a crash mid-move is reconciled safely on startup.
- **v0.2.0 hybrid search:** the index is strictly local. Files are only indexed when you choose a folder on the Search & Ask page; metadata, up to 8 KB of extracted text per file and optional embedding vectors are stored in the local SQLite file. Query and document embeddings are requested only from your configured Ollama endpoint, never from a cloud service. Opening a file from search results is restricted on the backend to exact paths present in `indexed_files`, and FTS5 queries are built from alphanumeric prefix tokens only, so arbitrary search text cannot inject FTS syntax.
- **Optional OCR (unreleased):** when you enable it, a downscaled JPEG of a scanned image or raster PDF page is posted only to the Ollama endpoint you configured (plain HTTP is limited to loopback). Model output is treated as untrusted text, capped at 8 KB and never executed.
- File contents never leave the machine in Rules or Local AI mode.
- The SQLite database lives in the OS app-data directory and stores history, settings and the opt-in local search index (paths, metadata, capped extracted text and embeddings for indexed folders). Nothing in it is uploaded.
- Cloud API keys are stored in your OS keychain (Windows Credential Manager, macOS Keychain or Linux Secret Service), never in SQLite, and are never returned to the UI.
- Every move is confined to the folder you explicitly approved: absolute destinations, `..` traversal, drive/UNC prefixes, symlinks and extension-changing names are rejected; AI output is validated against a strict allowlist and treated as untrusted input.
- Moves are journalled as `pending` in SQLite before any file is touched, with crash reconciliation on startup.
- Cloud mode is disabled until you enter an endpoint and key yourself.
- Trashed duplicates remain recoverable from the operating system's Recycle Bin.
- MCP tools never move files without `confirm: true`, and reject paths outside the folder they were given.

## Launch kit

- **[2-Minute Launch Video](assets/tidylocal-demo-2min.mp4)** — 1080p narrated-by-overlay product demo ready for Reddit, LinkedIn, YouTube and Product Hunt (poster: `assets/tidylocal-demo-2min-poster.jpg`).
- **[RELEASE_GUIDE.md](RELEASE_GUIDE.md)** — second-by-second 90-second demo script, recording setup, GIF conversion, git/GitHub release steps and launch copy.
- **MCP setup** — see [MCP server mode](#mcp-server-mode-claude-desktop-cursor-local-agents) above.
- **Demo data** — `python3 scripts/create_demo_folder.py` builds `demo-sandbox/Messy_Downloads/`.

## Credits

Created &amp; maintained by **Ermiyas Chane** ([@netkuku2-stack](https://github.com/netkuku2-stack)).

- [Project GitHub](https://github.com/netkuku2-stack/tidylocal)
- [Creator GitHub](https://github.com/netkuku2-stack)
- [LinkedIn](https://linkedin.com/in/ermiyaschane08)
- [Email](mailto:ermiyaschane@outlook.com)

## Roadmap

- [x] OS keychain (Windows Credential Manager / macOS Keychain / Linux Secret Service) for cloud API keys
- [x] Local SQLite FTS5 index, XLSX/ODS text extraction and hybrid semantic vector search (v0.2.0)
- [ ] Universal macOS builds and code signing in CI
- [x] Rule import/export, headless `--json` CLI, project `rules.toml` and reusable recipes
- [x] OCR for scanned PDFs/images via a local Ollama vision model
- [ ] Personal knowledge graph (future phase)
- [x] Unit tests for Rust analysis, collision handling, EXIF paths, path containment, undo conflicts, DB journaling, MCP tools, FTS5 indexing/search, XLSX extraction, cosine similarity and RRF ranking

## Contributing

Contributions are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) for setup, conventions and the PR checklist.

## License

[MIT](LICENSE) © 2026 Ermiyas Chane <ermiyaschane@outlook.com>.
