## What does this PR change?

A short summary of the change and the issue it closes (e.g. `Closes #123`).

## Type of change

- [ ] Bug fix
- [ ] New feature
- [ ] UI / UX polish
- [ ] Docs or community templates
- [ ] Build, CI or dependency update

## Checklist

- [ ] `npm install && npm run typecheck && npm run build` passes
- [ ] `cargo check --manifest-path src-tauri/Cargo.toml` passes
- [ ] `cargo test --manifest-path src-tauri/Cargo.toml` passes
- [ ] New IPC fields use camelCase on both sides (Rust `#[serde(rename_all = "camelCase")]` + TypeScript)
- [ ] Long Rust commands are marked `#[tauri::command(async)]`
- [ ] No file contents are uploaded in Rules or Local AI mode
- [ ] Screenshots attached for visible UI changes

## How was this tested?

Describe the folder shape or sample filenames used. If you tested a file move,
confirm that **History & Undo** restored the original files.

## Notes for reviewers

Anything risky, unresolved, or intentionally out of scope for this PR.
