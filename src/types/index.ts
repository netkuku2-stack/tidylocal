/**
 * Shared domain model. Rust serde emits camelCase, so every IPC type below maps
 * one-to-one to a struct in `src-tauri/src/models.rs`.
 */

export type PageId = "organize" | "watch" | "history" | "settings";

export type FileCategory = "pdf" | "image" | "document" | "archive" | "code" | "other";

export type SuggestionStatus = "pending" | "approved" | "skipped" | "applied";

export type AnalysisMode = "rules" | "ollama" | "cloud";

/** Row shown in the dry-run preview table. Returned by `analyze_files`. */
export interface FileAnalysisItem {
  id: string;
  originalName: string;
  originalPath: string;
  suggestedName: string;
  targetFolder: string;
  category: FileCategory;
  confidence: number;
  reason: string;
  status: SuggestionStatus;
  sizeBytes: number;
  modifiedAt: string;
  /** Shared SHA-256 when this file has a byte-identical twin in the scan. */
  duplicateGroup: string | null;
  /** Path of the kept original; non-null only on the disposable copies. */
  duplicateOf: string | null;
}

/** Raw metadata returned by `scan_directory`. */
export interface FileMeta {
  id: string;
  name: string;
  path: string;
  size: number;
  extension: string;
  modifiedAt: string;
  categoryHint: FileCategory;
  contentPreview: string | null;
  thumbnailBase64: string | null;
  duplicateGroup: string | null;
  duplicateOf: string | null;
  /** Raw EXIF DateTimeOriginal, e.g. `2026:03:15 10:22:31`. */
  exifDate: string | null;
  /** EXIF camera make/model, e.g. `Canon EOS R6`. */
  exifCamera: string | null;
}

export interface ScanOptions {
  recursive: boolean;
  extractContent: boolean;
  includeThumbnails: boolean;
}

export interface AnalysisOptions {
  mode: AnalysisMode;
  model: string;
  ollamaEndpoint: string;
  cloudEndpoint: string;
  cloudModel: string;
  customRules: CustomRule[];
}

export interface Suggestion {
  id: string;
  originalName: string;
  originalPath: string;
  suggestedName: string;
  targetFolder: string;
  category: FileCategory;
  confidence: number;
  reason: string;
  sizeBytes: number;
  modifiedAt: string;
  duplicateGroup: string | null;
  duplicateOf: string | null;
}

export interface ApplyChange {
  originalPath: string;
  suggestedName: string;
  targetFolder: string;
}

export interface ApplyResult {
  batchId: string;
  filesChanged: number;
  skipped: number;
  status: string;
}

export interface UndoOutcome {
  originalPath: string;
  newPath: string;
  /** restored | already-restored | conflict | missing | failed */
  status: string;
  message: string | null;
}

export interface UndoResult {
  batchId: string;
  filesRestored: number;
  foldersRemoved: number;
  conflicts: number;
  failed: number;
  alreadyRestored: number;
  status: string;
  outcomes: UndoOutcome[];
}

export interface CloudKeyStatus {
  hasCloudApiKey: boolean;
  cloudApiKeyMasked: string | null;
}

export type BatchStatus =
  | "pending"
  | "applied"
  | "partial"
  | "rolled-back"
  | "failed";

export interface CategorySummary {
  category: FileCategory;
  count: number;
}

export type OllamaModel = "llama3.2" | "mistral" | "moondream";

export interface OllamaStatus {
  connected: boolean;
  activeModel: string;
  availableModels: string[];
  endpoint: string;
  latencyMs?: number;
  error?: string;
}

export interface OllamaSnapshot {
  connected: boolean;
  models: string[];
  latencyMs?: number | null;
  error?: string | null;
}

export interface ScanProgressEvent {
  progress: number;
  stage: string;
}

/** UI-facing shape mapped from the SQLite history record. */
export interface HistoryBatch {
  id: string;
  createdAt: string;
  sourceFolder: string;
  filesChanged: number;
  model: string;
  status: BatchStatus;
  entries: FileAnalysisItem[];
}

export interface HistoryEntry {
  id: string;
  originalName: string;
  originalPath: string;
  newPath: string;
  suggestedName: string;
  targetFolder: string;
  movedAt: string;
}

export interface HistoryRecord {
  id: string;
  createdAt: string;
  sourceFolder: string;
  model: string;
  filesChanged: number;
  status: BatchStatus;
  entries: HistoryEntry[];
}

export interface CustomRule {
  id: string;
  name: string;
  enabled: boolean;
  match: string;
  destination: string;
}

export interface WatchedFolder {
  id: string;
  path: string;
  enabled: boolean;
}

export interface AppSettings {
  ollamaEndpoint: string;
  defaultModel: string;
  analysisMode: AnalysisMode;
  /** True once the user picked an engine manually (stops auto-promotion). */
  analysisModeExplicit: boolean;
  cloudEndpoint: string;
  cloudModel: string;
  /** Whether a key is stored in the OS keychain (the raw key never reaches the UI). */
  hasCloudApiKey: boolean;
  /** Masked preview such as "••••••••abcd", derived by the backend. */
  cloudApiKeyMasked: string | null;
  recursiveScan: boolean;
  dryRunByDefault: boolean;
  autoStartWatch: boolean;
  theme: "dark";
  customRules: CustomRule[];
  watchedFolders: WatchedFolder[];
  minimizeToTray: boolean;
  watchAutoApply: boolean;
  /** Drives the first-run welcome modal; persisted with all other settings. */
  hasCompletedOnboarding: boolean;
}

/** Live watcher event emitted from Rust on `tidylocal://watch-event`. */
export interface WatchEvent {
  id: string;
  kind: "detected" | "moved" | "suggested" | "skipped" | "error" | "started" | "stopped";
  folder: string;
  file: string;
  message: string;
  batchId: string | null;
  timestamp: string;
}

export interface WatchStatus {
  running: boolean;
  folders: WatchedFolder[];
}

export interface TrashResult {
  moved: number;
  skipped: number;
}

export interface SystemInfo {
  os: string;
  arch: string;
  appVersion: string;
}

export type ScanStatus = "idle" | "scanning" | "complete";
