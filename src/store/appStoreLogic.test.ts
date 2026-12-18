import { describe, expect, it } from "vitest";

import { DEFAULT_SETTINGS } from "@/data/mockData";
import type { AppSettings, FileAnalysisItem, Suggestion, UndoResult } from "@/types";
import {
  autoFillModelSlots,
  classifyOllamaModels,
  effectiveEmbeddingModel,
  effectiveVisionModel,
  actionableIds,
  addImportedRules,
  addRuleToSettings,
  applyNotice,
  applyOutcomeSummary,
  clearedWorkspace,
  duplicateItems,
  idsOf,
  importedRulesNotice,
  itemsFromSuggestions,
  mergeSettingsPatch,
  ollamaStatusFromSnapshot,
  patchFile,
  removeRuleFromSettings,
  selectionAfterFilePatch,
  toggleRuleInSettings,
  toggleSelection,
  undoNotice,
  watchEventsAfter,
} from "./appStoreLogic";

const ROOT = "C:/Users/Avery/Downloads/Messy_Downloads";

function suggestion(overrides: Partial<Suggestion> = {}): Suggestion {
  return {
    id: "f1",
    originalName: "invoice.pdf",
    originalPath: `${ROOT}/invoice.pdf`,
    suggestedName: "Invoice.pdf",
    targetFolder: "Documents/Invoices",
    category: "pdf",
    confidence: 88,
    reason: "invoice",
    sizeBytes: 100,
    modifiedAt: "2026-03-15T10:00:00Z",
    duplicateGroup: null,
    duplicateOf: null,
    similarGroup: null,
    similarOf: null,
    similarKind: null,
    contentPreview: null,
    exifDate: null,
    exifCamera: null,
    ...overrides,
  };
}

function item(overrides: Partial<FileAnalysisItem> = {}): FileAnalysisItem {
  return {
    ...suggestion(),
    status: "pending",
    applyMessage: null,
    ...overrides,
  };
}

function undoResult(overrides: Partial<UndoResult> = {}): UndoResult {
  return {
    batchId: "batch-1",
    filesRestored: 2,
    foldersRemoved: 1,
    conflicts: 0,
    failed: 0,
    alreadyRestored: 0,
    status: "rolled-back",
    outcomes: [],
    ...overrides,
  };
}

const RULE = {
  name: "Invoices",
  match: "*.pdf",
  destination: "Documents/Invoices",
  enabled: true,
};

describe("scan → preview → apply → undo", () => {
  it("builds preview rows and only selects rows that will really change", () => {
    const items = itemsFromSuggestions([
      suggestion(),
      suggestion({
        id: "f2",
        originalName: "already.pdf",
        originalPath: `${ROOT}/Documents/Invoices/already.pdf`,
        suggestedName: "already.pdf",
        targetFolder: "Documents/Invoices",
      }),
      suggestion({
        id: "f3",
        duplicateOf: `${ROOT}/invoice.pdf`,
        suggestedName: "invoice (copy).pdf",
      }),
    ]);

    expect(items).toHaveLength(3);
    expect(items[0].status).toBe("pending");
    expect(items[0].applyMessage).toBeNull();
    expect(actionableIds(items, ROOT)).toEqual(["f1", "f3"]);
  });

  it("uses backend outcomes for applied, unchanged and failed rows", () => {
    const files = [item(), item({ id: "f2", originalPath: `${ROOT}/f2.pdf` })];
    const summary = applyOutcomeSummary(files, idsOf(files), [
      {
        originalPath: files[0].originalPath,
        newPath: null,
        status: "applied",
        message: null,
      },
      {
        originalPath: files[1].originalPath,
        newPath: null,
        status: "skipped",
        message: "Unsafe destination",
      },
    ]);

    expect(summary.files[0].status).toBe("applied");
    expect(summary.files[1]).toMatchObject({
      status: "failed",
      applyMessage: "Unsafe destination",
    });
    expect([...summary.selectedIds]).toEqual(["f2"]);
    expect(summary).toMatchObject({ applied: 1, unchanged: 0, notApplied: 1 });
    expect(applyNotice(summary)).toEqual({
      message: "1 file organized · 1 needs attention. Undo is available in History.",
      tone: "success",
    });
  });

  it("reports no-change batches without claiming a move happened", () => {
    const files = [item()];
    const summary = applyOutcomeSummary(files, idsOf(files), [
      {
        originalPath: files[0].originalPath,
        newPath: files[0].originalPath,
        status: "unchanged",
        message: "Same folder and name — nothing to change",
      },
    ]);

    expect(summary.files[0]).toMatchObject({
      status: "unchanged",
      applyMessage: "Same folder and name — nothing to change",
    });
    expect(summary.selectedIds.size).toBe(0);
    expect(applyNotice(summary).message).toContain("every selected row is already in place");
  });

  it("describes undo results including conflicts and failures", () => {
    expect(undoNotice(undoResult())).toBe(
      "Restored 2 files and removed 1 empty folders.",
    );
    expect(
      undoNotice(undoResult({ conflicts: 1, failed: 2 })),
    ).toContain("1 file left in place because the original path is occupied");
  });
});

describe("cancel and selection", () => {
  it("resets the workspace after cancellation", () => {
    const cleared = clearedWorkspace();
    expect(cleared).toEqual({
      files: [],
      selectedIds: new Set(),
      scanStatus: "idle",
      scanProgress: 0,
      scanStage: "",
    });
  });

  it("toggles one id without mutating the previous selection", () => {
    const original = new Set(["f1"]);
    const next = toggleSelection(original, "f2");
    expect([...next]).toEqual(["f1", "f2"]);
    expect([...original]).toEqual(["f1"]);
    expect([...toggleSelection(next, "f1")]).toEqual(["f2"]);
  });

  it("collects duplicate copies for Trash cleanup", () => {
    const files = [
      item(),
      item({ id: "f2", duplicateOf: `${ROOT}/invoice.pdf` }),
      item({ id: "f3", duplicateOf: `${ROOT}/invoice.pdf` }),
    ];
    const copies = duplicateItems(files);
    expect([...idsOf(copies)]).toEqual(["f2", "f3"]);
  });

  it("keeps inline-edited no-change rows unchecked", () => {
    const noChange = item({
      originalName: "invoice.pdf",
      suggestedName: "invoice.pdf",
      targetFolder: "",
    });
    const files = [noChange];
    expect(patchFile(noChange, { suggestedName: "   " }).suggestedName).toBe(
      "invoice.pdf",
    );

    const actionable = selectionAfterFilePatch(
      files,
      new Set(),
      "f1",
      { suggestedName: "Renamed.pdf" },
      ROOT,
    );
    expect([...actionable]).toEqual(["f1"]);

    const backToNoChange = selectionAfterFilePatch(
      files,
      actionable,
      "f1",
      { suggestedName: "invoice.pdf", targetFolder: "" },
      ROOT,
    );
    expect(backToNoChange.size).toBe(0);
  });
});

describe("settings transitions", () => {
  it("remembers a deliberate engine change", () => {
    const changed = mergeSettingsPatch(DEFAULT_SETTINGS, { analysisMode: "ollama" });
    expect(changed.analysisMode).toBe("ollama");
    expect(changed.analysisModeExplicit).toBe(true);
    expect(mergeSettingsPatch(DEFAULT_SETTINGS, { recursiveScan: true }).analysisModeExplicit).toBe(
      DEFAULT_SETTINGS.analysisModeExplicit,
    );
  });

  it("adds, toggles and removes custom rules immutably", () => {
    const withRule = addRuleToSettings(DEFAULT_SETTINGS, RULE, "rule-1");
    expect(withRule.customRules.at(-1)).toEqual({ ...RULE, id: "rule-1" });

    const toggled = toggleRuleInSettings(withRule, "rule-1");
    expect(toggled.customRules.at(-1)?.enabled).toBe(false);
    expect(withRule.customRules.at(-1)?.enabled).toBe(true);

    const removed = removeRuleFromSettings(toggled, "rule-1");
    expect(removed.customRules.some((entry) => entry.id === "rule-1")).toBe(false);
  });

  it("adds imported rules and reports skipped entries", () => {
    const imported = addImportedRules(DEFAULT_SETTINGS, [
      { ...RULE, id: "import-1" },
    ]);
    expect(imported.customRules).toHaveLength(DEFAULT_SETTINGS.customRules.length + 1);
    expect(importedRulesNotice(1, 2)).toEqual({
      message: "1 rule imported · 2 invalid entries skipped.",
      tone: "info",
    });
  });

  it("mirrors Ollama snapshots without keeping stale models", () => {
    const previous = {
      connected: false,
      activeModel: "llama3.2",
      availableModels: [],
      endpoint: "http://127.0.0.1:11434",
    };
    const next = ollamaStatusFromSnapshot(
      previous,
      { connected: true, models: ["mistral"], latencyMs: 12, error: null },
      "http://127.0.0.1:11434",
    );
    expect(next).toMatchObject({
      connected: true,
      availableModels: ["mistral"],
      activeModel: "mistral",
      latencyMs: 12,
    });

    const offline = ollamaStatusFromSnapshot(
      next,
      { connected: false, models: [], latencyMs: null, error: "offline" },
      "http://127.0.0.1:11434",
    );
    expect(offline).toMatchObject({
      connected: false,
      availableModels: [],
      error: "offline",
    });
  });

  it("caps watch event history at forty entries", () => {
    const events = Array.from({ length: 40 }, (_, index) => ({
      id: `e${index}`,
      kind: "moved" as const,
      file: "a.pdf",
      message: "moved",
      timestamp: "2026-03-15T10:00:00Z",
      folder: ROOT,
      batchId: null,
    }));
    const next = watchEventsAfter(events, {
      id: "new",
      kind: "moved",
      file: "b.pdf",
      message: "moved",
      timestamp: "2026-03-15T10:01:00Z",
      folder: ROOT,
      batchId: null,
    });
    expect(next).toHaveLength(40);
    expect(next[0].id).toBe("new");
    expect(next.at(-1)?.id).toBe("e38");
  });
});

describe("settings types", () => {
  it("accepts imported rules with the expected shape", () => {
    const settings: AppSettings = addImportedRules(DEFAULT_SETTINGS, [
      { ...RULE, id: "import-2" },
    ]);
    expect(settings.customRules.at(-1)?.destination).toBe("Documents/Invoices");
  });
});

describe("capability-based model slots", () => {
  it("classifies zero, one and three installed models", () => {
    expect(classifyOllamaModels([])).toEqual({
      models: [],
      vision: [],
      embedding: [],
      text: [],
    });
    const one = classifyOllamaModels(["qwen2.5vl:3b"]);
    expect(one.vision).toEqual(["qwen2.5vl:3b"]);
    expect(one.text).toEqual(["qwen2.5vl:3b"]);
    expect(one.embedding).toEqual([]);

    const three = classifyOllamaModels([
      "llama3.2",
      "qwen2.5vl:3b",
      "nomic-embed-text",
    ]);
    expect(three.text).toEqual(["llama3.2", "qwen2.5vl:3b"]);
    expect(three.vision).toEqual(["qwen2.5vl:3b"]);
    expect(three.embedding).toEqual(["nomic-embed-text"]);
  });

  it("auto-fills empty slots but preserves explicit selections", () => {
    const filled = autoFillModelSlots(DEFAULT_SETTINGS, [
      "llama3.2",
      "qwen2.5vl:3b",
      "nomic-embed-text",
    ]);
    expect(filled.textModel).toBe("llama3.2");
    expect(filled.visionModel).toBe("qwen2.5vl:3b");
    expect(filled.embeddingModel).toBe("nomic-embed-text");

    const explicit = autoFillModelSlots(
      { ...filled, textModel: "mistral", embeddingModel: "custom-embed" },
      ["llama3.2", "qwen2.5vl:3b", "nomic-embed-text"],
    );
    expect(explicit.textModel).toBe("mistral");
    expect(explicit.embeddingModel).toBe("custom-embed");
    expect(effectiveVisionModel({ ...explicit, visionModel: "", ocrModel: "moondream" })).toBe(
      "moondream",
    );
  });

  it("never uses a chat model as the embedding slot", () => {
    expect(
      effectiveEmbeddingModel(DEFAULT_SETTINGS, ["llama3.2", "qwen2.5vl:3b"]),
    ).toBe("");
    expect(
      effectiveEmbeddingModel(DEFAULT_SETTINGS, ["llama3.2", "nomic-embed-text"]),
    ).toBe("nomic-embed-text");
  });
});
