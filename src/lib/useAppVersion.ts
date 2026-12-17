import { useEffect, useState } from "react";
import { getSystemInfo } from "@/lib/tauri";
import { BUILD_VERSION } from "@/lib/version";

/**
 * Reads the app version from the Rust `get_system_info` command, falling back
 * to the build-time package version until IPC resolves (or in browser preview).
 */
export function useAppVersion(): string {
  const [version, setVersion] = useState(BUILD_VERSION);

  useEffect(() => {
    let active = true;
    void getSystemInfo()
      .then((info) => {
        if (active && info.appVersion) setVersion(info.appVersion);
      })
      .catch(() => {
        // Keep the build-time fallback; version lookup must never break a page.
      });
    return () => {
      active = false;
    };
  }, []);

  return version;
}
