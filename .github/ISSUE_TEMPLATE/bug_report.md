---
name: Bug report
about: Report something that is broken or behaves unexpectedly
title: "[Bug] "
labels: bug
assignees: ""
---

## Summary

A clear, one-sentence description of the problem.

## Steps to reproduce

1. Open TidyLocal and go to ______
2. Select folder / run ______
3. Observe ______

## Expected behavior

What you expected to happen.

## Actual behavior

What happened instead. Include any error message shown in the app or toast.

## Environment

- TidyLocal version / commit:
- OS and version (e.g. Windows 11 23H2, macOS 14.4, Ubuntu 24.04):
- Analysis tier used: Rules / Local AI / Cloud
- Ollama version and model (if Local AI):
- Rust toolchain version (if building from source):

## Diagnostics

- [ ] I checked the Undo history — no files were lost
- [ ] I tried a different analysis tier
- [ ] I reproduced this with a fresh folder containing a single test file

If a file move went wrong, paste the relevant line from the app data log or the
batch ID from **History & Undo** (never paste private file contents).

## Additional context

Screenshots, short screen recordings, or a minimal sample filename that triggers
the bug are very helpful. Please remove personal data before attaching anything.
