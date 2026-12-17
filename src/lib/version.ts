/**
 * Build-time version from package.json, injected by Vite.
 *
 * The authoritative runtime value is `systemInfo.appVersion` from Rust
 * (`CARGO_PKG_VERSION`). This constant is only the browser-preview fallback
 * used before the Tauri command resolves.
 */
export const BUILD_VERSION = __APP_VERSION__;
