#!/usr/bin/env node
/**
 * Single-source version synchroniser for TidyLocal.
 *
 * `package.json` is the one place to change the version. This script mirrors it
 * into src-tauri/Cargo.toml and keeps src-tauri/tauri.conf.json at `null` so the
 * Tauri config inherits the Cargo package version (no second literal to drift).
 *
 * Usage:
 *   node scripts/sync-version.mjs          # write synced values
 *   node scripts/sync-version.mjs --check  # fail if anything has drifted (CI)
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const PKG_PATH = path.join(ROOT, "package.json");
const CARGO_PATH = path.join(ROOT, "src-tauri", "Cargo.toml");
const TAURI_CONF_PATH = path.join(ROOT, "src-tauri", "tauri.conf.json");

const checkOnly = process.argv.includes("--check");
const version = JSON.parse(fs.readFileSync(PKG_PATH, "utf8")).version;
if (typeof version !== "string" || !/^\d+\.\d+\.\d+/.test(version)) {
  console.error(`Invalid version in package.json: ${version}`);
  process.exit(1);
}

const problems = [];

// Cargo.toml: update the [package] version only (first `version = "..."` line).
const cargoBefore = fs.readFileSync(CARGO_PATH, "utf8");
const cargoAfter = cargoBefore.replace(
  /^version\s*=\s*"[^"]+"/m,
  `version = "${version}"`,
);
if (cargoAfter === cargoBefore) {
  if (!cargoBefore.includes(`version = "${version}"`)) {
    problems.push("src-tauri/Cargo.toml: could not update [package] version");
  }
} else if (!checkOnly) {
  fs.writeFileSync(CARGO_PATH, cargoAfter, "utf8");
}
if (!cargoAfter.includes(`version = "${version}"`)) {
  problems.push(`src-tauri/Cargo.toml version does not match ${version}`);
}

// tauri.conf.json: a null version means "inherit from Cargo.toml".
const confBefore = fs.readFileSync(TAURI_CONF_PATH, "utf8");
const conf = JSON.parse(confBefore);
if (conf.version !== null) {
  problems.push(
    `src-tauri/tauri.conf.json: version must be null (inherited), found ${JSON.stringify(conf.version)}`,
  );
  if (!checkOnly) {
    conf.version = null;
    fs.writeFileSync(TAURI_CONF_PATH, `${JSON.stringify(conf, null, 2)}\n`, "utf8");
  }
}

if (problems.length > 0) {
  for (const problem of problems) console.error(problem);
  process.exit(1);
}

console.log(`TidyLocal version source: package.json = ${version} (Cargo + Tauri config synced)`);
