/**
 * Pure state transitions for the app store.
 *
 * `AppStore.tsx` owns React state and IPC effects; this module owns the
 * decisions those effects apply. Keeping the transitions pure makes the
 * scan → preview → apply → undo pipeline testable without a renderer.
 */

import { isNoChangeRow } from "@/lib/organize";
import type {
  AppSettings,
  ApplyOutcome,
  CustomRule,
  FileAnalysisItem,
  HistoryBatch,
  HistoryRecord,
  OllamaSnapshot,
  OllamaStatus,
  Suggestion,
  UndoResult,
  WatchEvent,
} from "@/types";

export interface Notice {
  message: string;
  tone: "success" | "info";
}

export interface ClearedWorkspace {
  files: FileAnalysisItem[];
  selectedIds: Set<string>;
  scanStatus: "idle";
  scanProgress: 0;
  scanStage: "";
}

export interface ApplySummary {
  files: FileAnalysisItem[];
  selectedIds: Set<string>;
  applied: number;
  unchanged: number;
  notApplied: number;
}

export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function historyBatchFromRecord(record: HistoryRecord): HistoryBatch {
  return {
    id: record.id,
    createdAt: record.createdAt,
    sourceFolder: record.sourceFolder,
    filesChanged: record.filesChanged,
    model: record.model,
    status: record.status,
    entries: record.entries.map((entry) => ({
      id: entry.id,
      originalName: entry.originalName,
      originalPath: entry.originalPath,
      suggestedName: entry.suggestedName,
      targetFolder: entry.targetFolder,
      category: "other",
      confidence: 100,
      reason: `Applied at ${entry.movedAt}`,
      status: "applied",
      sizeBytes: 0,
      modifiedAt: entry.movedAt,
      duplicateGroup: null,
      duplicateOf: null,
      similarGroup: null,
      similarOf: null,
      similarKind: null,
    })),
  };
}

/** Manual engine changes are remembered so auto-promotion never overrides them. */
export function mergeSettingsPatch(
  settings: AppSettings,
  patch: Partial<AppSettings>,
): AppSettings {
  return {
    ...settings,
    ...patch,
    ...("analysisMode" in patch ? { analysisModeExplicit: true } : {}),
  };
}

export function toggleSelection(
  selectedIds: ReadonlySet<string>,
  id: string,
): Set<string> {
  const next = new Set(selectedIds);
  if (next.has(id)) next.delete(id);
  else next.add(id);
  return next;
}

export function idsOf(items: readonly FileAnalysisItem[]): Set<string> {
  return new Set(items.map((item) => item.id));
}

export function duplicateItems(files: readonly FileAnalysisItem[]): FileAnalysisItem[] {
  return files.filter((file) => file.duplicateOf !== null);
}

export function patchFile(
  file: FileAnalysisItem,
  patch: Partial<Pick<FileAnalysisItem, "suggestedName" | "targetFolder">>,
): FileAnalysisItem {
  const next = { ...file, ...patch };
  if (patch.suggestedName !== undefined) {
    next.suggestedName = patch.suggestedName.trim() || file.suggestedName;
  }
  if (patch.targetFolder !== undefined) {
    next.targetFolder = patch.targetFolder.trim();
  }
  return next;
}

/** Inline edits keep "No change" rows out of the actionable selection. */
export function selectionAfterFilePatch(
  files: readonly FileAnalysisItem[],
  selectedIds: ReadonlySet<string>,
  id: string,
  patch: Partial<Pick<FileAnalysisItem, "suggestedName" | "targetFolder">>,
  root: string | null,
): Set<string> {
  const current = files.find((file) => file.id === id);
  if (!current) return new Set(selectedIds);
  const updated = patchFile(current, patch);
  const wasNoChange = isNoChangeRow(current, root);
  const nowNoChange = isNoChangeRow(updated, root);
  if (nowNoChange) {
    if (!selectedIds.has(id)) return new Set(selectedIds);
    const next = new Set(selectedIds);
    next.delete(id);
    return next;
  }
  if (wasNoChange && !selectedIds.has(id) && current.status === "pending") {
    return new Set([...selectedIds, id]);
  }
  return new Set(selectedIds);
}

export function itemsFromSuggestions(suggestions: readonly Suggestion[]): FileAnalysisItem[] {
  return suggestions.map((suggestion) => ({
    id: suggestion.id,
    originalName: suggestion.originalName,
    originalPath: suggestion.originalPath,
    suggestedName: suggestion.suggestedName,
    targetFolder: suggestion.targetFolder,
    category: suggestion.category,
    confidence: suggestion.confidence,
    reason: suggestion.reason,
    status: "pending",
    sizeBytes: suggestion.sizeBytes,
    modifiedAt: suggestion.modifiedAt,
    duplicateGroup: suggestion.duplicateGroup ?? null,
    duplicateOf: suggestion.duplicateOf ?? null,
    similarGroup: suggestion.similarGroup ?? null,
    similarOf: suggestion.similarOf ?? null,
    similarKind: suggestion.similarKind ?? null,
    contentPreview: suggestion.contentPreview ?? null,
    exifDate: suggestion.exifDate ?? null,
    exifCamera: suggestion.exifCamera ?? null,
    applyMessage: null,
  }));
}

/** Every preview row except rows already at their destination starts checked. */
export function actionableIds(
  items: readonly FileAnalysisItem[],
  root: string | null,
): string[] {
  return items.filter((item) => !isNoChangeRow(item, root)).map((item) => item.id);
}

export function clearedWorkspace(): ClearedWorkspace {
  return {
    files: [],
    selectedIds: new Set(),
    scanStatus: "idle",
    scanProgress: 0,
    scanStage: "",
  };
}

/** Merge backend per-file outcomes back into preview rows and retry selection. */
export function applyOutcomeSummary(
  files: readonly FileAnalysisItem[],
  selectedIds: ReadonlySet<string>,
  outcomes: readonly ApplyOutcome[],
): ApplySummary {
  const outcomeByPath = new Map(outcomes.map((outcome) => [outcome.originalPath, outcome]));
  const nextFiles = files.map((file) => {
    if (!selectedIds.has(file.id)) return file;
    const outcome = outcomeByPath.get(file.originalPath);
    if (!outcome) return file;
    if (outcome.status === "applied") {
      return { ...file, status: "applied" as const, applyMessage: null };
    }
    if (outcome.status === "unchanged") {
      return {
        ...file,
        status: "unchanged" as const,
        applyMessage: outcome.message ?? "Already in place",
      };
    }
    return {
      ...file,
      status: "failed" as const,
      applyMessage: outcome.message ?? "Could not be applied",
    };
  });

  const retryIds = new Set(
    [...selectedIds].filter((id) => {
      const file = files.find((item) => item.id === id);
      const outcome = file ? outcomeByPath.get(file.originalPath) : undefined;
      return outcome?.status === "failed" || outcome?.status === "skipped";
    }),
  );

  return {
    files: nextFiles,
    selectedIds: retryIds,
    applied: outcomes.filter((outcome) => outcome.status === "applied").length,
    unchanged: outcomes.filter((outcome) => outcome.status === "unchanged").length,
    notApplied: outcomes.filter(
      (outcome) => outcome.status === "failed" || outcome.status === "skipped",
    ).length,
  };
}

export function applyNotice(summary: ApplySummary): Notice {
  const { applied, unchanged, notApplied } = summary;
  if (applied === 0 && unchanged > 0 && notApplied === 0) {
    return {
      message: "No files changed — every selected row is already in place.",
      tone: "info",
    };
  }
  if (applied === 0) {
    return {
      message: `No files were changed${
        notApplied > 0
          ? ` — ${notApplied} row${notApplied === 1 ? "" : "s"} could not be applied`
          : ""
      }.`,
      tone: "info",
    };
  }
  const parts = [`${applied} file${applied === 1 ? "" : "s"} organized`];
  if (unchanged > 0) parts.push(`${unchanged} already in place`);
  if (notApplied > 0) {
    parts.push(`${notApplied} need${notApplied === 1 ? "s" : ""} attention`);
  }
  return {
    message: `${parts.join(" · ")}. Undo is available in History.`,
    tone: "success",
  };
}

export function undoNotice(result: UndoResult): string {
  const conflicts =
    result.conflicts > 0
      ? ` ${result.conflicts} file${result.conflicts === 1 ? "" : "s"} left in place because the original path is occupied.`
      : "";
  const failed =
    result.failed > 0
      ? ` ${result.failed} file${result.failed === 1 ? "" : "s"} could not be restored.`
      : "";
  return `Restored ${result.filesRestored} files and removed ${result.foldersRemoved} empty folders.${conflicts}${failed}`;
}

export function ollamaStatusFromSnapshot(
  previous: OllamaStatus,
  snapshot: OllamaSnapshot,
  endpoint: string,
): OllamaStatus {
  return {
    ...previous,
    connected: snapshot.connected,
    availableModels: snapshot.connected ? snapshot.models : [],
    activeModel: snapshot.models.includes(previous.activeModel)
      ? previous.activeModel
      : (snapshot.textModels?.[0] ?? snapshot.models[0] ?? previous.activeModel),
    latencyMs: snapshot.latencyMs ?? undefined,
    error: snapshot.error ?? undefined,
    visionModels: snapshot.visionModels ?? [],
    embeddingModels: snapshot.embeddingModels ?? [],
    textModels: snapshot.textModels ?? [],
    endpoint,
  };
}

export function addRuleToSettings(
  settings: AppSettings,
  rule: Omit<CustomRule, "id">,
  id: string,
): AppSettings {
  return {
    ...settings,
    customRules: [...settings.customRules, { ...rule, id }],
  };
}

export function toggleRuleInSettings(settings: AppSettings, id: string): AppSettings {
  return {
    ...settings,
    customRules: settings.customRules.map((rule) =>
      rule.id === id ? { ...rule, enabled: !rule.enabled } : rule,
    ),
  };
}

export function removeRuleFromSettings(settings: AppSettings, id: string): AppSettings {
  return {
    ...settings,
    customRules: settings.customRules.filter((rule) => rule.id !== id),
  };
}

export function addImportedRules(
  settings: AppSettings,
  rules: readonly CustomRule[],
): AppSettings {
  return {
    ...settings,
    customRules: [...settings.customRules, ...rules],
  };
}

export function importedRulesNotice(rules: number, skipped: number): Notice {
  return {
    message: `${rules} rule${rules === 1 ? "" : "s"} imported${
      skipped > 0
        ? ` · ${skipped} invalid entr${skipped === 1 ? "y" : "ies"} skipped`
        : ""
    }.`,
    tone: skipped > 0 ? "info" : "success",
  };
}

export function watchEventsAfter(
  previous: readonly WatchEvent[],
  event: WatchEvent,
): WatchEvent[] {
  return [event, ...previous].slice(0, 40);
}

// ---------------------------------------------------------------------------
// Capability-based model slots. The frontend mirrors the backend classifier
// so dropdowns, banners and routing all agree without an extra IPC round trip.
// ---------------------------------------------------------------------------

export interface ModelCapabilities {
  embedding: boolean;
  vision: boolean;
  text: boolean;
}

const EMBED_TOKENS = [
  "embed",
  "nomic-embed",
  "bge",
  "mxbai",
  "snowflake-arctic",
  "minilm",
];
const VISION_TOKENS = ["vl", "vision", "llava", "moondream", "minicpm", "gemma3"];

export function classifyOllamaModel(name: string): ModelCapabilities {
  const lowered = name.toLowerCase();
  const embedding = EMBED_TOKENS.some((token) => lowered.includes(token));
  const vision = VISION_TOKENS.some((token) => lowered.includes(token));
  const text = !embedding || vision;
  return { embedding, vision, text };
}

export interface ClassifiedModels {
  models: string[];
  vision: string[];
  embedding: string[];
  text: string[];
}

export function classifyOllamaModels(models: readonly string[]): ClassifiedModels {
  const catalog: ClassifiedModels = { models: [], vision: [], embedding: [], text: [] };
  for (const model of models) {
    const capabilities = classifyOllamaModel(model);
    catalog.models.push(model);
    if (capabilities.vision) catalog.vision.push(model);
    if (capabilities.embedding) catalog.embedding.push(model);
    if (capabilities.text) catalog.text.push(model);
  }
  return catalog;
}

/** Explicit values win; empty slots take the first compatible installed tag. */
export function selectModel(preferred: string | undefined, candidates: readonly string[]): string {
  const chosen = preferred?.trim();
  if (chosen) return chosen;
  return candidates.find((name) => name.trim()) ?? "";
}

export function autoFillModelSlots(
  settings: AppSettings,
  installed: readonly string[],
): AppSettings {
  const catalog = classifyOllamaModels(installed);
  const textModel = selectModel(settings.textModel, catalog.text) || settings.defaultModel;
  const visionModel = selectModel(settings.visionModel || settings.ocrModel, catalog.vision);
  const embeddingModel = selectModel(settings.embeddingModel, catalog.embedding);
  if (
    textModel === (settings.textModel ?? "") &&
    visionModel === (settings.visionModel ?? "") &&
    embeddingModel === (settings.embeddingModel ?? "")
  ) {
    return settings;
  }
  return { ...settings, textModel, visionModel, embeddingModel };
}

export function effectiveVisionModel(settings: AppSettings): string {
  return settings.visionModel?.trim() ? settings.visionModel : settings.ocrModel;
}

export function effectiveTextModel(settings: AppSettings, activeModel?: string): string {
  if (settings.textModel?.trim()) return settings.textModel;
  return activeModel?.trim() || settings.defaultModel;
}

export function effectiveEmbeddingModel(
  settings: AppSettings,
  installed: readonly string[],
): string {
  const explicit = settings.embeddingModel?.trim();
  if (explicit) return explicit;
  return classifyOllamaModels(installed).embedding[0] ?? "";
}
