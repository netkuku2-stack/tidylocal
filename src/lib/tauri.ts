import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { MOCK_FILES, MOCK_HISTORY } from "@/data/mockData";
import type {
  AppSettings,
  ApplyChange,
  ApplyResult,
  CloudKeyStatus,
  FileMeta,
  HistoryRecord,
  OllamaSnapshot,
  ScanOptions,
  ScanProgressEvent,
  Suggestion,
  SystemInfo,
  TrashResult,
  UndoResult,
  AnalysisOptions,
  WatchEvent,
  WatchStatus,
} from "@/types";

/**
 * Typed boundary between React and the Rust backend.
 *
 * In the packaged app every call goes over Tauri IPC. In a plain browser the
 * functions return Step 1 sample data so `npm run dev` still works.
 * NOTE: Tauri v2 expects camelCase argument keys and maps them to snake_case
 * Rust parameters automatically.
 */

/** Browser-preview state so apply/undo and watch status stay coherent in `npm run dev`. */
let mockHistoryStore: HistoryRecord[] | null = null;
let mockEntrySequence = 0;
let mockWatching = false;

function previewHistory(): HistoryRecord[] {
  if (!mockHistoryStore) mockHistoryStore = mockHistoryRecords();
  return mockHistoryStore;
}

export function nativeAvailable(): boolean {
  return isTauri();
}

export async function pickDirectory(): Promise<string | null> {
  if (!isTauri()) return null;
  try {
    const selection = await open({
      directory: true,
      multiple: false,
      title: "Select a folder to organize",
    });
    return typeof selection === "string" ? selection : null;
  } catch (error) {
    console.error("TidyLocal: folder picker failed", error);
    return null;
  }
}

export async function openExternal(url: string): Promise<void> {
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    console.error("TidyLocal: refused to open malformed URL");
    return;
  }
  // Only web and mail links are ever handed to the OS opener.
  if (!["http:", "https:", "mailto:"].includes(parsed.protocol)) {
    console.error("TidyLocal: refused to open unsupported URL scheme", parsed.protocol);
    return;
  }
  if (!isTauri()) {
    window.open(url, "_blank", "noopener,noreferrer");
    return;
  }
  try {
    await openUrl(url);
  } catch (error) {
    console.error("TidyLocal: could not open link", error);
  }
}

export async function revealPath(path: string): Promise<void> {
  if (!isTauri()) return;
  try {
    await revealItemInDir(path);
  } catch (error) {
    console.error("TidyLocal: could not reveal path", error);
  }
}

function extensionOf(name: string): string {
  return name.includes(".") ? (name.split(".").pop() ?? "").toLowerCase() : "";
}

function mockFileMeta(): FileMeta[] {
  return MOCK_FILES.map((file) => ({
    id: file.id,
    name: file.originalName,
    path: file.originalPath,
    size: file.sizeBytes,
    extension: extensionOf(file.originalName),
    modifiedAt: file.modifiedAt,
    categoryHint: file.category,
    contentPreview: file.reason,
    thumbnailBase64: null,
    duplicateGroup: file.duplicateGroup ?? null,
    duplicateOf: file.duplicateOf ?? null,
    exifDate: null,
    exifCamera: null,
  }));
}

function mockSuggestions(): Suggestion[] {
  return MOCK_FILES.map((file) => ({
    id: file.id,
    originalName: file.originalName,
    originalPath: file.originalPath,
    suggestedName: file.suggestedName,
    targetFolder: file.targetFolder,
    category: file.category,
    confidence: file.confidence,
    reason: file.reason,
    sizeBytes: file.sizeBytes,
    modifiedAt: file.modifiedAt,
    duplicateGroup: file.duplicateGroup ?? null,
    duplicateOf: file.duplicateOf ?? null,
  }));
}

export async function scanDirectory(
  path: string,
  options: ScanOptions,
): Promise<FileMeta[]> {
  if (!isTauri()) return mockFileMeta();
  return invoke<FileMeta[]>("scan_directory", { path, options });
}

export async function analyzeFiles(
  files: FileMeta[],
  options: AnalysisOptions,
): Promise<Suggestion[]> {
  if (!isTauri()) return mockSuggestions();
  return invoke<Suggestion[]>("analyze_files", { files, options });
}

export async function checkOllamaStatus(endpoint: string): Promise<OllamaSnapshot> {
  if (!isTauri()) {
    return {
      connected: true,
      models: ["llama3.2", "mistral", "moondream"],
      latencyMs: 42,
      error: null,
    };
  }
  return invoke<OllamaSnapshot>("check_ollama_status", { endpoint });
}

export async function applyChanges(
  root: string,
  batchId: string,
  changes: ApplyChange[],
  model: string,
): Promise<ApplyResult> {
  if (!isTauri()) {
    const now = new Date().toISOString();
    mockEntrySequence += 1;
    const entries = changes.map((change, index) => ({
      id: `mock-entry-${mockEntrySequence}-${index}`,
      originalName: change.originalPath.split(/[\\/]/).pop() ?? change.suggestedName,
      originalPath: change.originalPath,
      newPath: `${change.targetFolder}/${change.suggestedName}`,
      suggestedName: change.suggestedName,
      targetFolder: change.targetFolder,
      movedAt: now,
    }));
    const sourceFolder =
      changes[0]?.originalPath.replace(/[\\/][^\\/]+$/, "") ?? "sample/Downloads";
    previewHistory().unshift({
      id: batchId,
      createdAt: now,
      sourceFolder,
      model,
      filesChanged: entries.length,
      status: "applied",
      entries,
    });
    return { batchId, filesChanged: changes.length, skipped: 0, status: "applied" };
  }
  return invoke<ApplyResult>("apply_changes", {
    root,
    batchId,
    changes,
    model,
  });
}

export async function undoBatch(batchId: string): Promise<UndoResult> {
  if (!isTauri()) {
    const batch = previewHistory().find((record) => record.id === batchId);
    if (!batch || batch.status === "rolled-back") {
      return {
        batchId,
        filesRestored: 0,
        foldersRemoved: 0,
        conflicts: 0,
        failed: 0,
        alreadyRestored: 0,
        status: "rolled-back",
        outcomes: [],
      };
    }
    batch.status = "rolled-back";
    const folders = new Set(batch.entries.map((entry) => entry.targetFolder));
    return {
      batchId,
      filesRestored: batch.entries.length,
      foldersRemoved: folders.size,
      conflicts: 0,
      failed: 0,
      alreadyRestored: 0,
      status: "rolled-back",
      outcomes: batch.entries.map((entry) => ({
        originalPath: entry.originalPath,
        newPath: entry.newPath,
        status: "restored",
        message: null,
      })),
    };
  }
  return invoke<UndoResult>("undo_batch", { batchId });
}

function mockHistoryRecords(): HistoryRecord[] {
  return MOCK_HISTORY.map((batch) => ({
    id: batch.id,
    createdAt: batch.createdAt,
    sourceFolder: batch.sourceFolder,
    model: batch.model,
    filesChanged: batch.filesChanged,
    status: batch.status,
    entries: batch.entries.map((entry) => ({
      id: entry.id,
      originalName: entry.originalName,
      originalPath: entry.originalPath,
      newPath: entry.targetFolder,
      suggestedName: entry.suggestedName,
      targetFolder: entry.targetFolder,
      movedAt: entry.modifiedAt,
    })),
  }));
}

export async function getHistory(): Promise<HistoryRecord[]> {
  if (!isTauri()) return previewHistory();
  return invoke<HistoryRecord[]>("get_history");
}

export async function getDatabasePath(): Promise<string | null> {
  if (!isTauri()) return null;
  return invoke<string>("get_database_path");
}

export async function onScanProgress(
  handler: (event: ScanProgressEvent) => void,
): Promise<() => void> {
  if (!isTauri()) return () => {};
  return listen<ScanProgressEvent>("tidylocal://scan-progress", (event) => {
    handler(event.payload);
  });
}

// ---------------------------------------------------------------------------
// Step 3: persistence, watch mode and duplicate cleanup
// ---------------------------------------------------------------------------

export async function loadSettings(): Promise<AppSettings | null> {
  if (!isTauri()) return null;
  try {
    return await invoke<AppSettings>("load_settings");
  } catch (error) {
    console.error("TidyLocal: could not load settings", error);
    return null;
  }
}

export async function saveSettings(settings: AppSettings): Promise<void> {
  if (!isTauri()) return;
  try {
    await invoke("save_settings", { settings });
  } catch (error) {
    console.error("TidyLocal: could not save settings", error);
  }
}

export async function startWatching(settings: AppSettings): Promise<WatchStatus> {
  if (!isTauri()) {
    mockWatching = true;
    return { running: true, folders: settings.watchedFolders };
  }
  return invoke<WatchStatus>("start_watch", { settings });
}

export async function stopWatching(): Promise<WatchStatus> {
  if (!isTauri()) {
    mockWatching = false;
    return { running: false, folders: [] };
  }
  return invoke<WatchStatus>("stop_watch");
}

export async function getWatchStatus(): Promise<WatchStatus> {
  if (!isTauri()) return { running: mockWatching, folders: [] };
  return invoke<WatchStatus>("get_watch_status");
}

export async function onWatchEvent(handler: (event: WatchEvent) => void): Promise<() => void> {
  if (!isTauri()) return () => {};
  return listen<WatchEvent>("tidylocal://watch-event", (event) => {
    handler(event.payload);
  });
}

export async function onHistoryUpdated(handler: () => void): Promise<() => void> {
  if (!isTauri()) return () => {};
  return listen("tidylocal://history-updated", handler);
}

export async function moveDuplicatesToTrash(
  root: string,
  paths: string[],
): Promise<TrashResult> {
  if (!isTauri()) return { moved: paths.length, skipped: 0 };
  return invoke<TrashResult>("move_duplicates_to_trash", { root, paths });
}

export async function saveCloudApiKey(key: string): Promise<CloudKeyStatus> {
  if (!isTauri()) {
    return {
      hasCloudApiKey: true,
      cloudApiKeyMasked: `••••••••${key.slice(-4)}`,
    };
  }
  return invoke<CloudKeyStatus>("save_cloud_api_key", { key });
}

export async function clearCloudApiKey(): Promise<CloudKeyStatus> {
  if (!isTauri()) return { hasCloudApiKey: false, cloudApiKeyMasked: null };
  return invoke<CloudKeyStatus>("clear_cloud_api_key");
}

export async function getSystemInfo(): Promise<SystemInfo> {
  if (!isTauri()) {
    const agent = navigator.userAgent;
    const os = /Windows/i.test(agent)
      ? "windows"
      : /Mac|iPhone|iPad/i.test(agent)
        ? "macos"
        : /Linux/i.test(agent)
          ? "linux"
          : "browser";
    return { os, arch: "browser", appVersion: "0.1.1" };
  }
  return invoke<SystemInfo>("get_system_info");
}
