import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { MOCK_FILES, MOCK_HISTORY } from "@/data/mockData";
import { BUILD_VERSION } from "@/lib/version";
import type {
  AppSettings,
  ApplyChange,
  ApplyOutcome,
  ApplyResult,
  ClearHistoryResult,
  CloudKeyStatus,
  CustomRule,
  FileMeta,
  HistoryRecord,
  IndexReport,
  ModelPullProgress,
  OllamaSnapshot,
  Recipe,
  RulePackImport,
  ScanOptions,
  ScanProgressEvent,
  SearchOptions,
  SearchResponse,
  SearchResultItem,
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
    similarHash: null,
    similarKind: null,
    similarGroup: file.similarGroup ?? null,
    similarOf: file.similarOf ?? null,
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
    similarGroup: file.similarGroup ?? null,
    similarOf: file.similarOf ?? null,
    similarKind: null,
    contentPreview: file.contentPreview ?? null,
    exifDate: file.exifDate ?? null,
    exifCamera: file.exifCamera ?? null,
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
    const outcomes: ApplyOutcome[] = [];
    const movedEntries: HistoryRecord["entries"] = [];
    changes.forEach((change, index) => {
      const originalName =
        change.originalPath.split(/[\\/]/).pop() ?? change.suggestedName;
      const folder = change.targetFolder.trim().replace(/\\/g, "/").replace(/^\/+|\/+$/g, "");
      if (folder === "" && change.suggestedName === originalName) {
        outcomes.push({
          originalPath: change.originalPath,
          newPath: change.originalPath,
          status: "unchanged",
          message: "Same folder and name — nothing to change",
        });
        return;
      }
      const newPath = folder
        ? `${folder}/${change.suggestedName}`
        : change.suggestedName;
      outcomes.push({
        originalPath: change.originalPath,
        newPath,
        status: "applied",
        message: null,
      });
      movedEntries.push({
        id: `mock-entry-${mockEntrySequence}-${index}`,
        originalName,
        originalPath: change.originalPath,
        newPath,
        suggestedName: change.suggestedName,
        targetFolder: change.targetFolder,
        movedAt: now,
      });
    });
    if (movedEntries.length > 0) {
      const sourceFolder =
        changes[0]?.originalPath.replace(/[\\/][^\\/]+$/, "") ?? "sample/Downloads";
      previewHistory().unshift({
        id: batchId,
        createdAt: now,
        sourceFolder,
        model,
        filesChanged: movedEntries.length,
        status: "applied",
        entries: movedEntries,
      });
    }
    const appliedCount = movedEntries.length;
    return {
      batchId,
      filesChanged: appliedCount,
      skipped: 0,
      status: appliedCount === 0 ? "unchanged" : "applied",
      outcomes,
    };
  }
  return invoke<ApplyResult>("apply_changes", {
    root,
    batchId,
    changes,
    model,
  });
}

/** Abort an in-flight scan/analyze operation (AtomicBool token in Rust). */
export async function cancelOperation(): Promise<void> {
  if (!isTauri()) return;
  await invoke("cancel_operation");
}

/** Delete every SQLite history batch and move row. Never touches files on disk. */
export async function clearHistory(): Promise<ClearHistoryResult> {
  if (!isTauri()) {
    const records = previewHistory();
    const batchesCleared = records.length;
    const movesCleared = records.reduce((sum, batch) => sum + batch.entries.length, 0);
    records.splice(0, records.length);
    return { batchesCleared, movesCleared };
  }
  return invoke<ClearHistoryResult>("clear_history");
}

/** Write custom rules as a portable JSON rule pack (validated in Rust). */
export async function exportRulePack(path: string, rules: CustomRule[]): Promise<string> {
  if (!isTauri()) return path;
  return invoke<string>("export_rule_pack", { path, rules });
}

/** Read and validate a community rule-pack JSON file in Rust. */
export async function importRulePack(path: string): Promise<RulePackImport> {
  if (!isTauri()) {
    throw new Error("Importing rule packs requires the desktop app");
  }
  return invoke<RulePackImport>("import_rule_pack", { path });
}

/** List built-in and user-saved rule recipes from the local app data folder. */
export async function listRecipes(): Promise<Recipe[]> {
  if (!isTauri()) return [];
  return invoke<Recipe[]>("list_recipes");
}

/** Save the current rules as a named recipe (lowercase name, 1-64 chars). */
export async function saveRecipe(
  name: string,
  description: string,
  rules: CustomRule[],
): Promise<Recipe> {
  if (!isTauri()) {
    throw new Error("Saving recipes requires the desktop app");
  }
  return invoke<Recipe>("save_recipe", { name, description, rules });
}

/** Remove a user-saved recipe. Built-in recipes cannot be deleted. */
export async function deleteRecipe(name: string): Promise<void> {
  if (!isTauri()) {
    throw new Error("Deleting recipes requires the desktop app");
  }
  return invoke<void>("delete_recipe", { name });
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
    return { os, arch: "browser", appVersion: BUILD_VERSION };
  }
  return invoke<SystemInfo>("get_system_info");
}

// ---------------------------------------------------------------------------
// v0.2.0 — Local index & hybrid search
// ---------------------------------------------------------------------------

function mockSearchCategory(option: string, extension: string): string {
  if (["xls", "xlsx", "ods", "csv"].includes(extension)) return "sheet";
  return option;
}

/** Browser-preview search over the sample rows (keyword only, sample data). */
function mockSearch(options: SearchOptions): SearchResponse {
  const started = Date.now();
  const raw = options.query.trim();
  const tokens = raw
    .toLowerCase()
    .split(/[^\p{L}\p{N}]+/u)
    .filter(Boolean);
  const filter = options.filter ?? "all";
  const limit = options.limit ?? 20;
  const results: SearchResultItem[] = [];
  let keywordMatches = 0;

  if (tokens.length > 0) {
    MOCK_FILES.forEach((file, index) => {
      const extension = extensionOf(file.originalName);
      const category = mockSearchCategory(file.category, extension);
      if (filter !== "all" && category !== filter) return;
      const haystack = `${file.originalName} ${file.reason}`.toLowerCase();
      if (!tokens.some((token) => haystack.includes(token))) return;
      keywordMatches += 1;
      if (results.length >= limit) return;

      const source = file.reason;
      const lower = source.toLowerCase();
      let position = -1;
      let length = 0;
      for (const token of tokens) {
        const found = lower.indexOf(token);
        if (found >= 0 && (position < 0 || found < position)) {
          position = found;
          length = token.length;
        }
      }
      const snippet =
        position >= 0
          ? `${source.slice(0, position)}[[${source.slice(position, position + length)}]]${source.slice(position + length)}`
          : `[[${file.originalName}]]`;

      results.push({
        id: index + 1,
        path: file.originalPath,
        name: file.originalName,
        category,
        extension,
        size: file.sizeBytes,
        modifiedAt: file.modifiedAt,
        snippet,
        textPreview: file.reason,
        score: 1 / (60 + results.length + 1),
        keywordScore: 1,
        semanticScore: null,
        matchedBy: "keyword",
        fromOcr: false,
      });
    });
  }

  return {
    query: raw,
    results,
    totalIndexed: MOCK_FILES.length,
    keywordMatches,
    semanticMatches: 0,
    semanticAvailable: false,
    embeddingModel: null,
    tookMs: Date.now() - started,
    notice: raw
      ? "Browser preview — sample keyword results only. Run the desktop app to index and search real files."
      : null,
  };
}

export async function searchFiles(options: SearchOptions): Promise<SearchResponse> {
  if (!isTauri()) return mockSearch(options);
  return invoke<SearchResponse>("search_files", {
    query: options.query,
    filter: options.filter ?? "all",
    limit: options.limit ?? 20,
    embedModel: options.embedModel ?? null,
    ollamaEndpoint: options.ollamaEndpoint ?? null,
  });
}

export async function indexFolder(
  root: string,
  options?: {
    recursive?: boolean;
    embedModel?: string | null;
    ollamaEndpoint?: string;
    ocrEnabled?: boolean;
    ocrModel?: string;
  },
): Promise<IndexReport> {
  if (!isTauri()) {
    const started = Date.now();
    return {
      root,
      indexed: MOCK_FILES.length,
      updated: 0,
      unchanged: 0,
      removed: 0,
      embedded: 0,
      embeddingError: null,
      ocrProcessed: 0,
      ocrError: null,
      ocrRemaining: 0,
      totalFiles: MOCK_FILES.length,
      totalIndexed: MOCK_FILES.length,
      tookMs: Date.now() - started,
    };
  }
  return invoke<IndexReport>("index_folder", {
    root,
    recursive: options?.recursive ?? true,
    embedModel: options?.embedModel ?? null,
    ollamaEndpoint: options?.ollamaEndpoint ?? null,
    ocrEnabled: options?.ocrEnabled ?? false,
    ocrModel: options?.ocrModel ?? null,
  });
}

/** Opens an indexed file via the OS. The backend rejects unindexed paths. */
export async function openIndexedFile(path: string): Promise<void> {
  if (!isTauri()) return;
  await invoke("open_indexed_file", { path });
}

/** Installs a model through the user's own Ollama `/api/pull` endpoint. */
export async function installOllamaModel(
  endpoint: string,
  model: string,
): Promise<string> {
  if (!isTauri()) return `${model} installed (browser preview)`;
  return invoke<string>("install_ollama_model", { endpoint, model });
}

export async function onModelPullProgress(
  handler: (progress: ModelPullProgress) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) return () => {};
  return listen<ModelPullProgress>("tidylocal://model-pull-progress", (event) =>
    handler(event.payload),
  );
}

/** Counts indexed scans still waiting for a local vision pass. */
export async function remainingOcrCount(root: string): Promise<number> {
  if (!isTauri()) return 0;
  return invoke<number>("remaining_ocr_count", { root });
}

/** Runs one additional bounded OCR pass on an already-indexed folder. */
export async function runRemainingOcr(
  root: string,
  ocrModel: string,
  ollamaEndpoint?: string,
): Promise<IndexReport> {
  if (!isTauri()) {
    return {
      root,
      indexed: 0,
      updated: 0,
      unchanged: 0,
      removed: 0,
      embedded: 0,
      embeddingError: null,
      ocrProcessed: 0,
      ocrError: null,
      ocrRemaining: 0,
      totalFiles: MOCK_FILES.length,
      totalIndexed: MOCK_FILES.length,
      tookMs: 0,
    };
  }
  return invoke<IndexReport>("run_remaining_ocr", {
    root,
    ocrModel,
    ollamaEndpoint: ollamaEndpoint ?? null,
  });
}

export async function onOcrProgress(
  handler: (event: { completed: number; total: number; stage: string }) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) return () => {};
  return listen<{ completed: number; total: number; stage: string }>(
    "tidylocal://ocr-progress",
    (event) => handler(event.payload),
  );
}
