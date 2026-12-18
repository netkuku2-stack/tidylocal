#!/usr/bin/env bash
# Reproducible TidyLocal performance harness.
#
# Generates a local 5,000-file corpus, indexes it, re-indexes it unchanged and
# runs 200 keyword searches, then prints a Markdown table. No network access
# and no Ollama instance are required.
set -euo pipefail

cd "$(dirname "$0")/../src-tauri"
cargo test --release --lib indexer::bench::benchmark -- --ignored --nocapture
