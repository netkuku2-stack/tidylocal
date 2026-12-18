import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { MOCK_FILES, MOCK_HISTORY } from "@/data/mockData";
import type { ApplyChange } from "@/types";

// Replace only `invoke`; keep the real `isTauri` semantics (reads globalThis.isTauri).
vi.mock("@tauri-apps/api/core", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@tauri-apps/api/core")>();
  return { ...actual, invoke: vi.fn() };
});

import { invoke } from "@tauri-apps/api/core";

/**
 * The IPC boundary is exercised in two modes:
 * - Browser preview (`isTauri() === false`, the default in Node): the mock
 *   fallback logic that powers `npm run dev` runs for real and is asserted.
 * - Native (globalThis.isTauri stubbed true): command names and camelCase
 *   argument mapping are asserted against the mocked invoke.
 */

async function loadFreshTauri() {
  vi.resetModules();
  return import("@/lib/tauri");
}

function change(overrides: Partial<ApplyChange> = {}): ApplyChange {
  return {
    originalPath: "C:\\Users\\Avery\\Downloads\\Messy_Downloads\\invoice.pdf",
    suggestedName: "Invoice.pdf",
    targetFolder: "Documents\\Invoices",
    ...overrides,
  };
}

describe("browser fallback mode", () => {
  beforeEach(() => {
    vi.unstubAllGlobals();
    vi.mocked(invoke).mockClear();
  });

  it("reports that no native runtime is available", async () => {
    const tauri = await loadFreshTauri();
    expect(tauri.nativeAvailable()).toBe(false);
  });

  it("never opens a folder picker in the browser", async () => {
    const tauri = await loadFreshTauri();
    await expect(tauri.pickDirectory()).resolves.toBeNull();
  });

  it("refuses malformed or unsafe URLs before touching the OS opener", async () => {
    const tauri = await loadFreshTauri();
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    const windowOpen = vi.fn();
    vi.stubGlobal("window", { open: windowOpen });

    await tauri.openExternal("not a url");
    await tauri.openExternal("ftp://example.com/file");
    expect(windowOpen).not.toHaveBeenCalled();

    await tauri.openExternal("https://tidylocal.app/docs");
    expect(windowOpen).toHaveBeenCalledWith(
      "https://tidylocal.app/docs",
      "_blank",
      "noopener,noreferrer",
    );
    expect(consoleError).toHaveBeenCalledTimes(2);
    consoleError.mockRestore();
  });

  it("runs the scan/analyze pipeline on sample data", async () => {
    const tauri = await loadFreshTauri();
    const files = await tauri.scanDirectory("C:\\sample", {
      recursive: false,
      extractContent: true,
      includeThumbnails: false,
    });
    expect(files).toHaveLength(MOCK_FILES.length);
    expect(files[0]).toMatchObject({ name: "scan_0042.pdf", extension: "pdf" });

    const suggestions = await tauri.analyzeFiles(files, {
      mode: "rules",
      model: "llama3.2",
      ollamaEndpoint: "http://127.0.0.1:11434",
      cloudEndpoint: "https://api.openai.com/v1",
      cloudModel: "gpt-4o-mini",
      customRules: [],
      renameInPlace: false,
    });
    expect(suggestions).toHaveLength(MOCK_FILES.length);
    expect(suggestions[0]).toMatchObject({ originalName: "scan_0042.pdf", category: "pdf" });
  });

  it("applies changes, records preview history and skips no-change rows", async () => {
    const tauri = await loadFreshTauri();
    const noop = change({
      originalPath: "C:\\root\\same.pdf",
      suggestedName: "same.pdf",
      targetFolder: "",
    });
    const move = change({
      originalPath: "C:\\root\\invoice.pdf",
      suggestedName: "Invoice.pdf",
      targetFolder: "Documents/Invoices",
    });

    const result = await tauri.applyChanges("C:\\root", "batch-x", [noop, move], "rules");
    expect(result.batchId).toBe("batch-x");
    expect(result.status).toBe("applied");
    expect(result.outcomes).toHaveLength(2);
    expect(result.outcomes[0]).toMatchObject({
      status: "unchanged",
      message: "Same folder and name — nothing to change",
    });
    expect(result.outcomes[1]).toMatchObject({ status: "applied" });

    const history = await tauri.getHistory();
    expect(history[0]).toMatchObject({ id: "batch-x", filesChanged: 1, status: "applied" });
  });

  it("round-trips undo through the preview history", async () => {
    const tauri = await loadFreshTauri();
    await tauri.applyChanges("C:\\root", "batch-y", [change()], "rules");
    expect(await tauri.getHistory()).toHaveLength(MOCK_HISTORY.length + 1);

    const undone = await tauri.undoBatch("batch-y");
    expect(undone).toMatchObject({
      batchId: "batch-y",
      filesRestored: 1,
      status: "rolled-back",
    });
    expect(undone.outcomes[0]).toMatchObject({ status: "restored" });

    // Undoing again is a no-op with the already-rolled-back result.
    const repeat = await tauri.undoBatch("batch-y");
    expect(repeat.filesRestored).toBe(0);
    expect(await tauri.getHistory()).toHaveLength(MOCK_HISTORY.length + 1);
  });

  it("reports unknown batches as rolled back", async () => {
    const tauri = await loadFreshTauri();
    const result = await tauri.undoBatch("missing-batch");
    expect(result).toMatchObject({ batchId: "missing-batch", filesRestored: 0 });
  });

  it("clears every preview history batch and move row", async () => {
    const tauri = await loadFreshTauri();
    const cleared = await tauri.clearHistory();
    expect(cleared.batchesCleared).toBe(MOCK_HISTORY.length);
    const moves = MOCK_HISTORY.reduce((sum, batch) => sum + batch.entries.length, 0);
    expect(cleared.movesCleared).toBe(moves);
    await expect(tauri.getHistory()).resolves.toHaveLength(0);
  });

  it("mirrors watch status locally", async () => {
    const tauri = await loadFreshTauri();
    expect(await tauri.getWatchStatus()).toEqual({ running: false, folders: [] });

    const started = await tauri.startWatching({
      watchedFolders: [{ path: "C:\\watch", enabled: true }],
    } as Parameters<typeof tauri.startWatching>[0]);
    expect(started.running).toBe(true);

    expect(await tauri.getWatchStatus()).toMatchObject({ running: true });
    expect(await tauri.stopWatching()).toEqual({ running: false, folders: [] });
    expect(await tauri.getWatchStatus()).toEqual({ running: false, folders: [] });
  });

  it("masks cloud keys without ever returning the raw value", async () => {
    const tauri = await loadFreshTauri();
    const saved = await tauri.saveCloudApiKey("sk-secret-9999");
    expect(saved).toEqual({ hasCloudApiKey: true, cloudApiKeyMasked: "••••••••9999" });
    expect(JSON.stringify(saved)).not.toContain("sk-secret");

    expect(await tauri.clearCloudApiKey()).toEqual({
      hasCloudApiKey: false,
      cloudApiKeyMasked: null,
    });
  });

  it("refuses rule-pack imports that need the desktop app", async () => {
    const tauri = await loadFreshTauri();
    await expect(tauri.importRulePack("packs/x.json")).rejects.toThrow("desktop app");
  });

  it("returns no recipes outside the desktop app and requires IPC to mutate them", async () => {
    const tauri = await loadFreshTauri();
    await expect(tauri.listRecipes()).resolves.toEqual([]);
    await expect(tauri.saveRecipe("mine", "test", [])).rejects.toThrow("desktop app");
    await expect(tauri.deleteRecipe("mine")).rejects.toThrow("desktop app");
  });

  it("returns no database path outside the desktop app", async () => {
    const tauri = await loadFreshTauri();
    await expect(tauri.getDatabasePath()).resolves.toBeNull();
  });

  it("resolves system info without IPC", async () => {
    const tauri = await loadFreshTauri();
    const info = await tauri.getSystemInfo();
    expect(info.arch).toBe("browser");
    expect(typeof info.appVersion).toBe("string");
    expect(info.appVersion.length).toBeGreaterThan(0);
  });

  it("runs keyword search over the sample index", async () => {
    const tauri = await loadFreshTauri();
    const response = await tauri.searchFiles({ query: "invoice receipt" });
    expect(response.results.length).toBeGreaterThanOrEqual(2);
    expect(response.totalIndexed).toBe(MOCK_FILES.length);
    expect(response.semanticAvailable).toBe(false);
    expect(response.notice).toContain("Browser preview");
    expect(response.results.every((result) => result.matchedBy === "keyword")).toBe(true);
    expect(response.results.every((result) => result.snippet.includes("[["))).toBe(true);
  });

  it("filters search by category and honours the result limit", async () => {
    const tauri = await loadFreshTauri();
    const images = await tauri.searchFiles({ query: "IMG", filter: "image" });
    expect(images.results.length).toBeGreaterThan(0);
    expect(images.results.every((result) => result.category === "image")).toBe(true);

    const limited = await tauri.searchFiles({ query: "content", limit: 2 });
    expect(limited.results).toHaveLength(2);
  });

  it("returns no results and no notice for blank queries", async () => {
    const tauri = await loadFreshTauri();
    const response = await tauri.searchFiles({ query: "   " });
    expect(response.results).toHaveLength(0);
    expect(response.notice).toBeNull();
  });

  it("classifies spreadsheets as sheets regardless of the requested filter", async () => {
    const tauri = await loadFreshTauri();
    const response = await tauri.searchFiles({ query: "expenses", filter: "sheet" });
    const csv = response.results.find((result) => result.extension === "csv");
    expect(csv).toBeDefined();
    expect(csv?.category).toBe("sheet");
  });

  it("reports the sample index report without IPC", async () => {
    const tauri = await loadFreshTauri();
    const report = await tauri.indexFolder("C:\\sample");
    expect(report).toMatchObject({
      root: "C:\\sample",
      indexed: MOCK_FILES.length,
      totalFiles: MOCK_FILES.length,
      embeddingError: null,
    });
  });

  it("no-ops progress and history subscriptions", async () => {
    const tauri = await loadFreshTauri();
    const off = await tauri.onScanProgress(vi.fn());
    const offWatch = await tauri.onWatchEvent(vi.fn());
    const offHistory = await tauri.onHistoryUpdated(vi.fn());
    expect(off).toBeTypeOf("function");
    expect(offWatch).toBeTypeOf("function");
    expect(offHistory).toBeTypeOf("function");
    expect(() => {
      off();
      offWatch();
      offHistory();
    }).not.toThrow();
  });

  it("keeps duplicate cleanup and exports as preview no-ops", async () => {
    const tauri = await loadFreshTauri();
    await expect(tauri.moveDuplicatesToTrash("C:\\root", ["a", "b"])).resolves.toEqual({
      moved: 2,
      skipped: 0,
    });
    await expect(tauri.exportRulePack("C:\\out.json", [])).resolves.toBe("C:\\out.json");
    await expect(tauri.cancelOperation()).resolves.toBeUndefined();
  });
});

describe("native IPC mapping", () => {
  beforeEach(() => {
    vi.mocked(invoke).mockReset();
    vi.stubGlobal("isTauri", true);
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("maps scan and analyze to typed commands", async () => {
    const tauri = await loadFreshTauri();
    vi.mocked(invoke).mockResolvedValueOnce([]).mockResolvedValueOnce([]);

    const fullScan = { recursive: true, extractContent: true, includeThumbnails: false };
    await tauri.scanDirectory("C:\\data", fullScan);
    expect(invoke).toHaveBeenNthCalledWith(1, "scan_directory", {
      path: "C:\\data",
      options: fullScan,
    });

    const analysis = {
      mode: "rules" as const,
      model: "m",
      ollamaEndpoint: "http://o",
      cloudEndpoint: "https://c",
      cloudModel: "cm",
      customRules: [],
      renameInPlace: false,
    };
    await tauri.analyzeFiles([], analysis);
    expect(invoke).toHaveBeenNthCalledWith(2, "analyze_files", {
      files: [],
      options: analysis,
    });
  });

  it("maps apply and undo to typed commands", async () => {
    const tauri = await loadFreshTauri();
    vi.mocked(invoke)
      .mockResolvedValueOnce({ batchId: "b1", filesChanged: 0, skipped: 0, status: "unchanged", outcomes: [] })
      .mockResolvedValueOnce({
        batchId: "b1",
        filesRestored: 0,
        foldersRemoved: 0,
        conflicts: 0,
        failed: 0,
        alreadyRestored: 0,
        status: "rolled-back",
        outcomes: [],
      });

    await tauri.applyChanges("C:\\root", "b1", [change()], "rules");
    expect(invoke).toHaveBeenNthCalledWith(1, "apply_changes", {
      root: "C:\\root",
      batchId: "b1",
      changes: [change()],
      model: "rules",
    });

    await tauri.undoBatch("b1");
    expect(invoke).toHaveBeenNthCalledWith(2, "undo_batch", { batchId: "b1" });
  });

  it("fills search defaults and forwards the index command", async () => {
    const tauri = await loadFreshTauri();
    vi.mocked(invoke)
      .mockResolvedValueOnce({
        query: "q",
        results: [],
        totalIndexed: 0,
        keywordMatches: 0,
        semanticMatches: 0,
        semanticAvailable: false,
        embeddingModel: null,
        tookMs: 0,
        notice: null,
      })
      .mockResolvedValueOnce({
        root: "C:\\data",
        indexed: 0,
        updated: 0,
        unchanged: 0,
        removed: 0,
        embedded: 0,
        embeddingError: null,
        totalFiles: 0,
        totalIndexed: 0,
        tookMs: 0,
      });

    await tauri.searchFiles({ query: "  q  ", filter: "image", embedModel: "m", ollamaEndpoint: "http://o" });
    expect(invoke).toHaveBeenNthCalledWith(1, "search_files", {
      query: "  q  ",
      filter: "image",
      limit: 20,
      embedModel: "m",
      ollamaEndpoint: "http://o",
    });

    await tauri.indexFolder("C:\\data", { recursive: false, embedModel: "m", ollamaEndpoint: "http://o" });
    expect(invoke).toHaveBeenNthCalledWith(2, "index_folder", {
      root: "C:\\data",
      recursive: false,
      embedModel: "m",
      ollamaEndpoint: "http://o",
      ocrEnabled: false,
      ocrModel: null,
    });
  });

  it("swallows settings persistence failures instead of crashing the UI", async () => {
    const tauri = await loadFreshTauri();
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});

    vi.mocked(invoke).mockRejectedValueOnce(new Error("db locked"));
    await expect(tauri.saveSettings({} as Parameters<typeof tauri.saveSettings>[0])).resolves.toBeUndefined();

    vi.mocked(invoke).mockRejectedValueOnce(new Error("db locked"));
    await expect(tauri.loadSettings()).resolves.toBeNull();

    expect(consoleError).toHaveBeenCalledTimes(2);
    consoleError.mockRestore();
  });
});
