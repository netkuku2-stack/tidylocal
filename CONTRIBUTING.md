# Contributing to TidyLocal

Thanks for helping make local-first file organization better. This document covers the setup and the conventions that keep the Rust/TypeScript boundary reliable.

## Development setup

```bash
git clone https://github.com/tidylocal/tidylocal.git
cd tidylocal
npm install
npm run tauri:dev
```

Prerequisites:

- Node.js 20+
- Rust stable 1.94 or newer (required by the global-shortcut plugin)
- Windows: WebView2 Runtime and Visual Studio C++ Build Tools
- Linux: `libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `patchelf`

For UI-only work, `npm run dev` runs the React app in a browser with sample data. Real file operations require `npm run tauri:dev`.

## Before you open a PR

```bash
npm run typecheck
npm run build
cargo check --manifest-path src-tauri/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
```

If you cannot run the Rust toolchain locally, say so in the PR and describe the static checks you performed.

## Conventions

- **IPC contracts:** Rust serde structs use `#[serde(rename_all = "camelCase")]`. TypeScript wrappers in `src/lib/tauri.ts` must use the same field names. Tauri v2 maps camelCase JS argument keys to snake_case Rust parameters — do not pass snake_case keys from JS.
- **Heavy commands:** any command doing disk I/O, SQLite work or HTTP must be declared `#[tauri::command(async)]` so it does not block the main thread.
- **New settings:** add the field to both `AppSettings` (TypeScript) and `AppSettingsSnapshot` (Rust), including a default in `mockData.ts` and `impl Default`. `load_settings` fills missing keys from defaults, so old databases remain compatible.
- **File moves:** always go through the collision-safe helpers in `commands/files.rs` and record a batch so undo works. Never overwrite an existing file.
- **Watch mode:** new-file events must pass through the 2-second debounce and skip partial-download extensions. Emit `tidylocal://watch-event` so the UI stays in sync.
- **Styling:** use the design tokens in `src/index.css` (`surface-*`, `ink-*`, `line*`, `brand`, `good`, `warn`, `bad`). Keep the macOS/Raycast-inspired dark theme.

## Adding a rule keyword

Edit `KEYWORDS` in `src-tauri/src/rules.rs`. Add a test case that checks both the generated filename and destination folder.

## Reporting bugs

Include your OS, app version, analysis mode, and the exact steps to reproduce. For undo issues, attach the batch id from History & Undo — never attach actual file contents.

## Security

Do not report security issues in public issues. Contact the maintainers privately with a description and reproduction steps.

## Code of conduct

Be respectful and constructive. Assume good intent, and keep discussions focused on the project.

## License

By contributing you agree that your contributions are licensed under the [MIT License](LICENSE).
