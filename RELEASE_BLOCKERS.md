# Release blockers and maintainer-only actions

This file records what the P0 code cycle could not complete locally and the
exact actions the maintainer must take. No tags were created or moved, nothing
was pushed, no release was published and no signing was attempted.

## Source-of-truth decisions

- **Version**: `package.json` is the single source. Run `npm run version:sync`
  after changing it; `npm run version:check` (also in CI) fails on drift.
  `src-tauri/tauri.conf.json` keeps `"version": null` so it inherits Cargo.
- **Provenance (P0.6)**: use the **maintainer's personal GitHub account**
  (`netkuku2-stack`) for both tag creation and release publication. Do not create
  tags with one identity and edit releases with another. The release workflow
  uses `GITHUB_TOKEN` only to attach assets to a draft; the maintainer publishes
  from the same account that signed the tag. Sign tags locally with that
  account's GPG key (`git tag -s`) so provenance is verifiable. Repository
  settings were not changed.

## P0.3 — v0.2.0 is flagged Pre-release

Code cannot edit a GitHub release. With `gh` authenticated as `netkuku2-stack`:

```bash
gh release edit v0.2.0 --repo netkuku2-stack/tidylocal --prerelease=false
gh release edit v0.2.0 --repo netkuku2-stack/tidylocal --notes-file <(awk \
  -v h='## [0.2.0]' 'index($0,h)==1{f=1;next} f&&/^## \[/{exit} f{print}' CHANGELOG.md)
```

Do not delete or retag v0.2.0. The notes above are the real `CHANGELOG.md`
section for 0.2.0.

## P0.4 — unsigned installers

Handled in code: README Install section states the build is unsigned, shows the
**More info → Run anyway** step and checksum verification, and links
`SHA256SUMS.txt`. The workflow has a documented, disabled SignPath Foundation
step. Signing needs a certificate/enrolment and was not attempted.

## P0.5 — stale README media

Not done: regenerating screenshots and relocating the ~17 MB
`assets/tidylocal-demo-2min.mp4` requires a hosted asset location (Release asset
or GitHub Pages) that only the maintainer can create. Current screenshots show
an older UI and the README still links the in-repo video. To fix:

1. Choose a host: attach `tidylocal-demo-2min.mp4` to the v0.2.2 release, or
   publish it to the repository's GitHub Pages site.
2. Regenerate the images with `node scripts/capture_screenshots.mjs` against a
   current `npm run build && npm run preview` (Chrome/Edge required), ensuring
   the Search & Ask page is captured.
3. Update the `<img>`/`href` URLs in `README.md` to the hosted video and the
   refreshed screenshots, then remove the large MP4 from the repository.
4. Regenerate `assets/demo.gif` with `python3 scripts/build_demo_gif.py` if the
   walkthrough changed.

## `latest.json` gate

The verify job requires `latest.json`, but `tauri-action` only emits it when the
Tauri updater is configured with signing keys. To satisfy the gate without
weakening it, the maintainer must configure the updater plugin and provide
`TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PUBLIC_KEY` secrets, then enable
`bundle.createUpdaterArtifacts` in `tauri.conf.json`. Until then the release
gate will fail loudly and name `latest.json` instead of publishing an incomplete
release. An alternative accepted by the spec is to drop `latest.json` from the
expected set; that change was deliberately not made because the spec lists it as
required.

## P0.1 / P0.2 — completed in code

- `.github/workflows/release.yml`: timeouts on all legs, publish only from the
  verify job, exact asset assertion with named missing assets.
- `.github/workflows/ci.yml`: `npm run version:check` step.
- `scripts/sync-version.mjs`, `package.json`, `src-tauri/Cargo.toml`,
  `src-tauri/tauri.conf.json`, `src-tauri/src/lib.rs`, `vite.config.ts`,
  `src/lib/version.ts`, `src/lib/useAppVersion.ts`, `src/lib/tauri.ts`,
  `src/components/Sidebar.tsx`, `src/components/AboutCard.tsx`,
  `src/vite-env.d.ts`.
