//! Shared IPC data contracts. Every public field is camelCase in JSON so the
//! TypeScript wrappers in `src/lib/tauri.ts` can use them without translation.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileMeta {
    pub id: String,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub extension: String,
    /// RFC 3339 timestamp.
    pub modified_at: String,
    /// pdf | image | document | archive | code | other
    pub category_hint: String,
    pub content_preview: Option<String>,
    pub thumbnail_base64: Option<String>,
    /// SHA-256 shared by byte-identical files in the same scan.
    pub duplicate_group: Option<String>,
    /// Path of the kept original when this file is a duplicate copy.
    pub duplicate_of: Option<String>,
    /// Near-duplicate fingerprint: 16-hex dHash (images) or SimHash (text).
    pub similar_hash: Option<String>,
    /// Which hasher produced `similar_hash`: "image" or "text".
    pub similar_kind: Option<String>,
    /// Cluster id when visually/textually similar files exist in the scan.
    pub similar_group: Option<String>,
    /// Representative of the similar cluster (shortest path); non-null only
    /// on the non-representative members.
    pub similar_of: Option<String>,
    /// Raw EXIF DateTimeOriginal (`YYYY:MM:DD HH:MM:SS`) when present.
    pub exif_date: Option<String>,
    /// EXIF camera make/model when present.
    pub exif_camera: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanOptions {
    pub recursive: Option<bool>,
    pub extract_content: Option<bool>,
    pub include_thumbnails: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisRule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    #[serde(rename = "match")]
    pub match_pattern: String,
    pub destination: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisOptions {
    /// rules | ollama | cloud
    pub mode: String,
    pub model: String,
    pub ollama_endpoint: String,
    pub cloud_endpoint: String,
    pub cloud_model: String,
    pub custom_rules: Vec<AnalysisRule>,
    /// Explicit user choice: keep every file in its current folder and only
    /// apply the suggested name. When false every suggestion gets a concrete
    /// category folder.
    #[serde(default)]
    pub rename_in_place: bool,
    /// Opt-in OCR of scanned images/PDFs through a local Ollama vision model.
    #[serde(default)]
    pub ocr_enabled: bool,
    #[serde(default)]
    pub ocr_model: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub id: String,
    pub original_name: String,
    pub original_path: String,
    pub suggested_name: String,
    pub target_folder: String,
    pub category: String,
    pub confidence: u8,
    pub reason: String,
    pub size_bytes: u64,
    pub modified_at: String,
    pub duplicate_group: Option<String>,
    pub duplicate_of: Option<String>,
    /// Near-duplicate cluster id ("image" dHash / "text" SimHash).
    pub similar_group: Option<String>,
    /// Representative path of the similar cluster.
    pub similar_of: Option<String>,
    /// "image" | "text" — hasher used for the near-duplicate cluster.
    pub similar_kind: Option<String>,
    /// Extracted text preview used by the lightweight Peek popover.
    pub content_preview: Option<String>,
    pub exif_date: Option<String>,
    pub exif_camera: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyChange {
    pub original_path: String,
    pub suggested_name: String,
    pub target_folder: String,
}

/// Per-file result reported by `apply_changes`. The UI marks a row as Applied
/// only when that exact file was actually moved or renamed on disk.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyOutcome {
    pub original_path: String,
    pub new_path: Option<String>,
    /// applied | unchanged | skipped | failed
    pub status: String,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResult {
    pub batch_id: String,
    pub files_changed: usize,
    pub skipped: usize,
    /// `applied` when every selected file moved, `partial` otherwise.
    pub status: String,
    pub outcomes: Vec<ApplyOutcome>,
}

/// Validated rules imported from a community rule-pack JSON file.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RulePackImport {
    pub rules: Vec<AnalysisRule>,
    /// Entries rejected by validation (bad pattern or unsafe destination).
    pub skipped: usize,
}

/// Result of clearing the local undo journal. Files on disk are never touched.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClearHistoryResult {
    pub batches_cleared: usize,
    pub moves_cleared: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoOutcome {
    pub original_path: String,
    pub new_path: String,
    /// restored | already-restored | conflict | missing | failed
    pub status: String,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoResult {
    pub batch_id: String,
    pub files_restored: usize,
    pub folders_removed: usize,
    /// Entries left in place because the original path is occupied.
    pub conflicts: usize,
    /// Entries that could not be restored (missing source / move error).
    pub failed: usize,
    /// Entries that were already back at their original location.
    pub already_restored: usize,
    /// `rolled-back`, `partial`, or the unchanged batch status.
    pub status: String,
    pub outcomes: Vec<UndoOutcome>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudKeyStatus {
    pub has_cloud_api_key: bool,
    pub cloud_api_key_masked: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub original_name: String,
    pub original_path: String,
    pub new_path: String,
    pub suggested_name: String,
    pub target_folder: String,
    pub moved_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRecord {
    pub id: String,
    pub created_at: String,
    pub source_folder: String,
    pub model: String,
    pub files_changed: i64,
    pub status: String,
    pub entries: Vec<HistoryEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OllamaSnapshot {
    pub connected: bool,
    /// All installed tags, unchanged from the original IPC contract.
    pub models: Vec<String>,
    pub latency_ms: Option<u64>,
    pub error: Option<String>,
    /// Capability buckets derived from the same tag list. Additive fields:
    /// older frontends simply ignore them.
    #[serde(default)]
    pub vision_models: Vec<String>,
    #[serde(default)]
    pub embedding_models: Vec<String>,
    #[serde(default)]
    pub text_models: Vec<String>,
}

/// Streaming update emitted while `ollama pull` is running.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPullProgress {
    pub model: String,
    pub status: String,
    pub completed: Option<u64>,
    pub total: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgressEvent {
    pub progress: u32,
    pub stage: String,
}

/// Per-file progress for long-running file operations (apply / undo / trash).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileProgressEvent {
    pub completed: usize,
    pub total: usize,
    pub stage: String,
}

/// One folder the background watcher should observe.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchedFolder {
    pub id: String,
    pub path: String,
    pub enabled: bool,
}

/// Mirrors the TypeScript `AppSettings` interface exactly. Stored as one JSON
/// row in the SQLite `settings` table so every setting survives a restart.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettingsSnapshot {
    pub ollama_endpoint: String,
    pub default_model: String,
    pub analysis_mode: String,
    /// True once the user explicitly picked an engine, so automatic
    /// promotion to Local AI never overrides a deliberate Rules/Cloud choice.
    #[serde(default)]
    pub analysis_mode_explicit: bool,
    pub cloud_endpoint: String,
    pub cloud_model: String,
    pub recursive_scan: bool,
    pub dry_run_by_default: bool,
    pub auto_start_watch: bool,
    pub theme: String,
    pub custom_rules: Vec<AnalysisRule>,
    pub watched_folders: Vec<WatchedFolder>,
    pub minimize_to_tray: bool,
    pub watch_auto_apply: bool,
    /// The first-run welcome modal is shown until this is true.
    pub has_completed_onboarding: bool,
    /// When true, analysis keeps files in their current folder and only
    /// renames them ("Rename in place"). Default is false: concrete folders.
    #[serde(default)]
    pub rename_in_place: bool,
    /// Whether an API key is stored in the OS keychain (never the key itself).
    #[serde(default)]
    pub has_cloud_api_key: bool,
    /// Masked preview such as `••••••••abcd`, derived at load time.
    #[serde(default)]
    pub cloud_api_key_masked: Option<String>,
    /// Opt-in OCR for scanned documents (images and raster PDFs).
    #[serde(default)]
    pub ocr_enabled: bool,
    /// Ollama vision model used by OCR, e.g. `moondream` or `llava`.
    /// Kept for backward compatibility; `vision_model` takes precedence.
    #[serde(default)]
    pub ocr_model: String,
    /// Chat/completion model for Rename & Organize.
    #[serde(default)]
    pub text_model: String,
    /// Vision model for local OCR.
    #[serde(default)]
    pub vision_model: String,
    /// Dedicated embedding model for semantic search.
    #[serde(default)]
    pub embedding_model: String,
}

impl Default for AppSettingsSnapshot {
    fn default() -> Self {
        Self {
            ollama_endpoint: "http://127.0.0.1:11434".into(),
            default_model: "llama3.2".into(),
            analysis_mode: "rules".into(),
            analysis_mode_explicit: false,
            cloud_endpoint: "https://api.openai.com/v1".into(),
            cloud_model: "gpt-4o-mini".into(),
            recursive_scan: false,
            dry_run_by_default: true,
            auto_start_watch: false,
            theme: "dark".into(),
            custom_rules: Vec::new(),
            watched_folders: Vec::new(),
            minimize_to_tray: true,
            watch_auto_apply: true,
            has_completed_onboarding: false,
            rename_in_place: false,
            has_cloud_api_key: false,
            cloud_api_key_masked: None,
            ocr_enabled: false,
            ocr_model: String::new(),
            text_model: "llama3.2".into(),
            vision_model: String::new(),
            embedding_model: String::new(),
        }
    }
}

impl AppSettingsSnapshot {
    /// Model actually used by analysis (cloud mode has its own model field).
    pub fn effective_model(&self) -> String {
        if self.analysis_mode == "cloud" {
            self.cloud_model.clone()
        } else {
            if self.text_model.trim().is_empty() {
                self.default_model.clone()
            } else {
                self.text_model.clone()
            }
        }
    }

    /// Vision slot: the dedicated field wins, then the legacy OCR field.
    pub fn effective_vision_model(&self) -> String {
        if self.vision_model.trim().is_empty() {
            self.ocr_model.clone()
        } else {
            self.vision_model.clone()
        }
    }

    /// Embedding slot is independent — chat models are never used here.
    #[cfg(test)]
    pub fn effective_embedding_model(&self) -> String {
        self.embedding_model.clone()
    }

    pub fn analysis_options(&self) -> AnalysisOptions {
        AnalysisOptions {
            mode: self.analysis_mode.clone(),
            model: self.effective_model(),
            ollama_endpoint: self.ollama_endpoint.clone(),
            cloud_endpoint: self.cloud_endpoint.clone(),
            cloud_model: self.cloud_model.clone(),
            custom_rules: self.custom_rules.clone(),
            rename_in_place: self.rename_in_place,
            ocr_enabled: self.ocr_enabled,
            ocr_model: self.effective_vision_model(),
        }
    }
}

/// Emitted on `tidylocal://watch-event` for the live activity feed.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchEvent {
    pub id: String,
    /// detected | moved | suggested | skipped | error | started | stopped
    pub kind: String,
    pub folder: String,
    pub file: String,
    pub message: String,
    pub batch_id: Option<String>,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchStatus {
    pub running: bool,
    pub folders: Vec<WatchedFolder>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashResult {
    pub moved: usize,
    pub skipped: usize,
}

/// One hit returned by the hybrid search engine. `snippet` marks matched
/// tokens with `[[` / `]]` so the UI can highlight them without rendering HTML.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResultItem {
    pub id: i64,
    pub path: String,
    pub name: String,
    /// pdf | image | document | sheet | archive | code | other
    pub category: String,
    pub extension: String,
    pub size: u64,
    pub modified_at: String,
    pub snippet: String,
    pub text_preview: String,
    /// Reciprocal-rank-fusion score across keyword and semantic lists.
    pub score: f64,
    pub keyword_score: Option<f64>,
    pub semantic_score: Option<f32>,
    /// keyword | semantic | hybrid
    pub matched_by: String,
    /// True when this file's text came from local OCR rather than extraction.
    #[serde(default)]
    pub from_ocr: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResponse {
    pub query: String,
    pub results: Vec<SearchResultItem>,
    pub total_indexed: usize,
    pub keyword_matches: usize,
    pub semantic_matches: usize,
    /// True when a query embedding was produced and semantic ranking ran.
    pub semantic_available: bool,
    /// True when a local LLM rerank reordered the fused results.
    pub reranked: bool,
    pub embedding_model: Option<String>,
    pub took_ms: u64,
    /// Graceful-degradation explanation shown when semantic search is skipped.
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexReport {
    pub root: String,
    /// New files added to the index.
    pub indexed: usize,
    /// Existing files whose content changed and were re-extracted.
    pub updated: usize,
    /// Files skipped because modified_at + size or SHA-256 matched.
    pub unchanged: usize,
    /// Rows removed because the file no longer exists under the root.
    pub removed: usize,
    /// Embeddings generated during this run.
    pub embedded: usize,
    /// Chunk-level embeddings generated during this run.
    pub chunk_embedded: usize,
    pub embedding_error: Option<String>,
    /// Scanned files transcribed through the local vision model this run.
    #[serde(default)]
    pub ocr_processed: usize,
    /// Non-fatal OCR failure; keyword indexing is still complete.
    #[serde(default)]
    pub ocr_error: Option<String>,
    /// Scanned files still waiting for OCR under `root` after this run.
    #[serde(default)]
    pub ocr_remaining: usize,
    /// Files currently indexed under `root`.
    pub total_files: usize,
    /// Files in the whole local index.
    pub total_indexed: i64,
    pub took_ms: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_settings_without_model_slots_still_deserialize() {
        let mut value = serde_json::to_value(AppSettingsSnapshot::default()).unwrap();
        if let Some(map) = value.as_object_mut() {
            map.remove("textModel");
            map.remove("visionModel");
            map.remove("embeddingModel");
        }
        let restored: AppSettingsSnapshot = serde_json::from_value(value).unwrap();
        assert_eq!(restored.default_model, "llama3.2");
        assert!(restored.text_model.is_empty());
        assert!(restored.vision_model.is_empty());
        assert!(restored.embedding_model.is_empty());
        assert_eq!(restored.effective_model(), "llama3.2");
    }

    #[test]
    fn explicit_slots_win_and_legacy_ocr_model_remains_a_vision_fallback() {
        let mut settings = AppSettingsSnapshot {
            default_model: "llama3.2".into(),
            text_model: "mistral".into(),
            ocr_model: "moondream".into(),
            vision_model: "qwen2.5vl:3b".into(),
            embedding_model: "nomic-embed-text".into(),
            ..Default::default()
        };
        assert_eq!(settings.effective_model(), "mistral");
        assert_eq!(settings.effective_vision_model(), "qwen2.5vl:3b");
        assert_eq!(settings.effective_embedding_model(), "nomic-embed-text");

        settings.vision_model.clear();
        settings.text_model.clear();
        assert_eq!(settings.effective_vision_model(), "moondream");
        assert_eq!(settings.effective_model(), "llama3.2");
    }
}
