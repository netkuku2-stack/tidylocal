/**
 * Shared domain model. Rust serde emits camelCase, so every IPC type below maps
 * one-to-one to a struct in `src-tauri/src/models.rs`.
 */

export type PageId = "organize" | "search" | "watch" | "history" | "settings";

export type FileCategory = "pdf" | "image" | "document" | "archive" | "code" | "other";

export type SuggestionStatus =
  | "pending"
  | "approved"
  | "skipped"
  | "applied"
  | "unchanged"
  | "failed";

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
  /** Near-duplicate cluster id (dHash/SimHash); null when unique. */
  similarGroup?: string | null;
  /** Representative path of the similar cluster; review before trashing. */
  similarOf?: string | null;
  /** "image" (dHash) or "text" (SimHash). */
  similarKind?: string | null;
  /** Extracted text snippet shown by the lightweight Peek popover. */
  contentPreview?: string | null;
  /** EXIF capture date (raw `YYYY:MM:DD HH:MM:SS`) when present. */
  exifDate?: string | null;
  /** EXIF camera make/model when present. */
  exifCamera?: string | null;
  /** Last apply outcome returned by the backend for this row. */
  applyMessage?: string | null;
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
  /** Near-duplicate fingerprint (16-hex dHash or SimHash). */
  similarHash: string | null;
  /** "image" (dHash) or "text" (SimHash); null when no fingerprint. */
  similarKind: string | null;
  /** Near-duplicate cluster id; null when unique. */
  similarGroup: string | null;
  /** Representative path of the similar cluster. */
  similarOf: string | null;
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
  /** Keep every file in its current folder and only apply suggested names. */
  renameInPlace?: boolean;
  /** Opt-in local OCR for scanned images/PDFs with no extracted text. */
  ocrEnabled?: boolean;
  ocrModel?: string;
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
  /** Near-duplicate cluster id (dHash/SimHash); null when unique. */
  similarGroup: string | null;
  /** Representative path of the similar cluster. */
  similarOf: string | null;
  /** "image" (dHash) or "text" (SimHash). */
  similarKind: string | null;
  contentPreview: string | null;
  exifDate: string | null;
  exifCamera: string | null;
}

export interface ApplyChange {
  originalPath: string;
  suggestedName: string;
  targetFolder: string;
}

/** Per-file result from `apply_changes`. Only `applied` really moved on disk. */
export interface ApplyOutcome {
  originalPath: string;
  newPath: string | null;
  status: "applied" | "unchanged" | "skipped" | "failed";
  message: string | null;
}

export interface ApplyResult {
  batchId: string;
  filesChanged: number;
  skipped: number;
  status: string;
  outcomes: ApplyOutcome[];
}

/** Validated community rule pack returned by `import_rule_pack`. */
export interface RulePackImport {
  rules: CustomRule[];
  skipped: number;
}

/** Result of deleting the local SQLite history journal. Files are untouched. */
export interface ClearHistoryResult {
  batchesCleared: number;
  movesCleared: number;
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
  /** Capability buckets from the backend snapshot. */
  visionModels?: string[];
  embeddingModels?: string[];
  textModels?: string[];
}

export interface OllamaSnapshot {
  connected: boolean;
  models: string[];
  latencyMs?: number | null;
  error?: string | null;
  /** Capability buckets derived from the same installed tag list. */
  visionModels?: string[];
  embeddingModels?: string[];
  textModels?: string[];
}

export interface ModelPullProgress {
  model: string;
  status: string;
  completed?: number | null;
  total?: number | null;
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

/** Named, reusable Tier 1 rule set (built-in or saved by the user). */
export interface Recipe {
  name: string;
  description: string;
  rules: CustomRule[];
  builtIn: boolean;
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
  /** Explicit user choice: rename in place instead of moving into folders. */
  renameInPlace: boolean;
  /** Opt-in OCR of scanned images/PDFs via a local Ollama vision model. */
  ocrEnabled: boolean;
  /** Legacy vision field, still honoured when visionModel is empty. */
  ocrModel: string;
  /** Chat/completion slot for Rename & Organize. */
  textModel?: string;
  /** Vision slot for local OCR. */
  visionModel?: string;
  /** Dedicated embedding slot for semantic search. */
  embeddingModel?: string;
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

// ---------------------------------------------------------------------------
// v0.2.0 — Hybrid local search & document intelligence
// ---------------------------------------------------------------------------

export type SearchCategoryFilter = "all" | "pdf" | "document" | "sheet" | "image";

/** One hit from the Rust hybrid search engine (`search_files`). */
export interface SearchResultItem {
  id: number;
  path: string;
  name: string;
  /** pdf | image | document | sheet | archive | code | other */
  category: string;
  extension: string;
  size: number;
  modifiedAt: string;
  /** Text snippet with matched tokens wrapped in `[[` / `]]`. */
  snippet: string;
  textPreview: string;
  /** Reciprocal-rank-fusion score across keyword + semantic lists. */
  score: number;
  keywordScore: number | null;
  semanticScore: number | null;
  matchedBy: "keyword" | "semantic" | "hybrid";
  /** True when the file's text was produced by local OCR. */
  fromOcr?: boolean;
}

export interface SearchResponse {
  query: string;
  results: SearchResultItem[];
  totalIndexed: number;
  keywordMatches: number;
  semanticMatches: number;
  /** True when a query embedding was produced and semantic ranking ran. */
  semanticAvailable: boolean;
  embeddingModel: string | null;
  tookMs: number;
  /** Graceful fallback explanation when semantic search was skipped. */
  notice: string | null;
}

export interface SearchOptions {
  query: string;
  filter?: SearchCategoryFilter;
  limit?: number;
  embedModel?: string | null;
  ollamaEndpoint?: string;
}

export interface IndexReport {
  root: string;
  indexed: number;
  updated: number;
  unchanged: number;
  removed: number;
  embedded: number;
  embeddingError: string | null;
  /** Pages transcribed by the optional local OCR backfill this run. */
  ocrProcessed?: number;
  ocrError?: string | null;
  /** Scanned files still queued for OCR under this index root. */
  ocrRemaining?: number;
  totalFiles: number;
  totalIndexed: number;
  tookMs: number;
}
