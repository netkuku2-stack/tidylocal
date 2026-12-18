# Changelog

All notable changes to TidyLocal are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
Semantic Versioning.

## [Unreleased]

### Added

- Headless `--json` CLI: one-shot folder scan with a stable JSON report, rule-source tracing and `--out` / `--list-recipes` options. No window, no file moves, diagnostics on stderr.
- Project rules in `.tidylocal/rules.toml` with `extends` support, id-based overlay and strict relative-destination validation.
- Reusable rule recipes: four built-ins compiled into the binary, plus user recipes stored as TOML in the app data directory and managed from Settings.
- Reproducible `npm run benchmark` table, startup tracing, sqlite-vec ANN search, chunked retrieval with reranking, near-duplicate detection and a parallel indexer.
- Opt-in OCR for scanned images and raster PDFs through a local Ollama vision model. Transcriptions feed organize previews and the Search index, with a bounded per-run backfill and graceful offline fallback.
- Capability-based three-slot Ollama routing (text, vision, embedding) with zero-config auto-selection, in-app model installation with live progress, and OCR progress / stop / remaining-page controls.

### Changed

- Blocking file/database work moved off the async runtime; long operations emit progress events.
- SQLite schema migrated through `user_version` 4; release builds use fat LTO and symbol stripping.

### Fixed

- Windows startup deadlock in upstream WebView2 completion waits (patched local `webview2-com` / `wry` forks).
- Global shortcut conflicts no longer prevent startup.
- OCR of JPEG-backed raster PDF pages: DCTDecode streams now use their raw bytes instead of lopdf's decompression backend.
- Added opt-in real-file OCR and index-backfill integration tests, verified with a local `qwen2.5vl:3b` vision model.
- Embedding HTTP 501 and missing-model failures now degrade to keyword search with one friendly notice instead of raw transport errors.

## [0.2.2] - 2026-12-17

### Changed

- Release pipeline is self-defending: a hard timeout on every job, a single verify
  job that asserts the exact expected asset set (`.exe`, `.msi`, `.dmg`,
  `.AppImage`, `.deb`, `SHA256SUMS.txt`, `latest.json`) and names any missing
  asset, and publication performed only by that verify job. A stalled runner can
  no longer produce a half-populated public release.
- Version is single-sourced from `package.json`. `scripts/sync-version.mjs` mirrors
  it into `Cargo.toml` and keeps `tauri.conf.json` at `null` (inherited), and CI
  runs `npm run version:check` so the manifests cannot drift again. The window
  title, sidebar footer and About card all derive from `get_system_info`.

### Added

- `SHA256SUMS.txt` is generated from every installer by the verify job and
  published with the release; the README Install section explains how to verify
  a download and how to pass the Windows SmartScreen warning on unsigned builds.
- A documented, disabled SignPath Foundation signing step in the release workflow.

## [0.2.1] - 2026-12-16

### Added

- Concrete default target folders for every Tier 1 suggestion (`Documents`,
  `Images`, `Code`, `Archives`, `Media`, `Installers`, `Others`) unless the new
  **Rename in place** setting is explicitly enabled.
- Per-file apply outcomes (`applied`, `unchanged`, `skipped`, `failed`) returned
  by `apply_changes`; `Applied` badges now reflect what the backend really did.
- Cancellation token and `cancel_operation` command for mid-flight scans and
  analysis, plus **Cancel** and **Clear workspace** controls.
- History search, status filters, pagination, watch-session grouping and a
  **Clear history logs** action that only deletes SQLite journal rows.
- `strip_messy_suffix` cleanup for trailing `1 1 1`, `_1_1`, `111111` filename
  spam.
- Inline editing, Reveal in Folder, Quick Peek, workspace size statistics, and
  rule-pack import/export with validation.

### Fixed

- No-op rows are no longer renamed to `name_1.ext`; they are reported as
  `unchanged` and start unchecked.
- Watch Mode no longer creates thousands of one-file history batches.

## [0.2.0] - 2026-12-16

### Added

- Search & Ask workspace with FTS5 keyword search, local semantic search and
  reciprocal-rank fusion.
- Incremental document indexing for TXT/MD/CSV/JSON/code, PDF, DOCX/ODT, XLSX
  and ODS, with an 8 KB extracted-text cap.
- Ollama and OpenAI-compatible analysis modes, custom rules and command palette.

### Fixed

- Hardened hybrid index pipeline and realistic Ollama availability reporting.

## [0.1.1] - 2026-12-16

### Fixed

- Watch Mode rename loop: files renamed `1 1 1` repeatedly when a tracked
  folder overlapped the organized output folder.
- Path traversal, collision and rollback hardening in the apply/undo pipeline.

## [0.1.0] - 2026-12-16

### Added

- First public release: local-first file organization with Rust/Tauri desktop
  shell, React preview table, SQLite-backed undo/history and Watch Mode.
