import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { ReactNode } from "react";
import { DEFAULT_SETTINGS, MOCK_OLLAMA, MOCK_WATCH_EVENTS } from "@/data/mockData";
import { presetToRules } from "@/data/rulePresets";
import type { RulePreset } from "@/data/rulePresets";
import { isNoChangeRow } from "@/lib/organize";
import {
  analyzeFiles,
  applyChanges as invokeApplyChanges,
  cancelOperation as invokeCancelOperation,
  checkOllamaStatus,
  clearCloudApiKey as invokeClearCloudApiKey,
  clearHistory as invokeClearHistory,
  getHistory,
  getWatchStatus,
  loadSettings,
  moveDuplicatesToTrash,
  nativeAvailable,
  onHistoryUpdated,
  onScanProgress,
  onWatchEvent,
  pickDirectory,
  saveCloudApiKey as invokeSaveCloudApiKey,
  saveSettings,
  scanDirectory,
  startWatching as invokeStartWatching,
  stopWatching as invokeStopWatching,
  undoBatch as invokeUndoBatch,
} from "@/lib/tauri";
import type {
  AppSettings,
  CustomRule,
  FileAnalysisItem,
  HistoryBatch,
  HistoryRecord,
  OllamaSnapshot,
  OllamaStatus,
  PageId,
  ScanStatus,
  WatchEvent,
  WatchStatus,
} from "@/types";

interface Toast {
  id: number;
  message: string;
  tone: "success" | "info";
}

interface AppStoreValue {
  activePage: PageId;
  setActivePage: (page: PageId) => void;

  settings: AppSettings;
  settingsReady: boolean;
  updateSettings: (patch: Partial<AppSettings>) => void;
  addRule: (rule: Omit<CustomRule, "id">) => void;
  toggleRule: (id: string) => void;
  removeRule: (id: string) => void;
  applyRulePreset: (preset: RulePreset) => void;

  ollama: OllamaStatus;
  isNative: boolean;
  setActiveModel: (model: string) => void;
  refreshOllama: () => Promise<void>;

  selectedFolder: string | null;
  setSelectedFolder: (folder: string | null) => void;
  pickFolder: () => Promise<string | null>;

  /** Shared Search workspace query so Ctrl+K can jump straight into a search. */
  searchQuery: string;
  setSearchQuery: (query: string) => void;

  files: FileAnalysisItem[];
  duplicateCount: number;
  selectedIds: Set<string>;
  selectedCount: number;
  allSelected: boolean;
  toggleFile: (id: string) => void;
  toggleAll: () => void;
  /** Inline edits from the preview table (suggested name / target folder). */
  updateFile: (
    id: string,
    patch: Partial<Pick<FileAnalysisItem, "suggestedName" | "targetFolder">>,
  ) => void;
  trashDuplicates: () => Promise<void>;

  scanStatus: ScanStatus;
  scanProgress: number;
  scanStage: string;
  /** Optional folder override lets the onboarding test-scan run immediately. */
  startScan: (folderOverride?: string) => Promise<void>;
  /** Abort an in-flight scan/analyze via the Rust cancellation token. */
  cancelOperation: () => Promise<void>;
  /** Reset the workspace back to the drop zone. */
  clearWorkspace: () => void;

  applyChanges: () => Promise<void>;
  history: HistoryBatch[];
  refreshHistory: () => Promise<void>;
  undoBatch: (id: string) => Promise<void>;
  /** Delete SQLite history rows only — never touches files on disk. */
  clearHistory: () => Promise<void>;
  addImportedRules: (rules: CustomRule[], skipped: number) => void;

  watching: boolean;
  watchStatus: WatchStatus;
  watchEvents: WatchEvent[];
  setWatching: (enabled: boolean) => Promise<void>;
  addWatchedFolder: (path: string) => Promise<void>;
  removeWatchedFolder: (id: string) => void;
  toggleWatchedFolder: (id: string) => void;

  saveCloudApiKey: (key: string) => Promise<void>;
  clearCloudApiKey: () => Promise<void>;

  toast: Toast | null;
  dismissToast: () => void;
  notify: (message: string, tone?: Toast["tone"]) => void;
}

const AppStoreContext = createContext<AppStoreValue | null>(null);

function toHistoryBatch(record: HistoryRecord): HistoryBatch {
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
    })),
  };
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function AppStoreProvider({ children }: { children: ReactNode }) {
  const isNative = nativeAvailable();
  const [activePage, setActivePage] = useState<PageId>("organize");
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [settingsReady, setSettingsReady] = useState(false);
  // Native builds must not assume Ollama is reachable (or has models) before
  // the first real status check resolves. Browser preview keeps mock data.
  const [ollama, setOllama] = useState<OllamaStatus>(() =>
    isNative
      ? {
          connected: false,
          activeModel: DEFAULT_SETTINGS.defaultModel,
          availableModels: [],
          endpoint: DEFAULT_SETTINGS.ollamaEndpoint,
        }
      : MOCK_OLLAMA,
  );
  const [selectedFolder, setSelectedFolder] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState("");
  const [files, setFiles] = useState<FileAnalysisItem[]>([]);
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set());
  const [scanStatus, setScanStatus] = useState<ScanStatus>("idle");
  const [scanProgress, setScanProgress] = useState(0);
  const [scanStage, setScanStage] = useState("");
  const [history, setHistory] = useState<HistoryBatch[]>([]);
  const [watchStatus, setWatchStatus] = useState<WatchStatus>({
    running: false,
    folders: [],
  });
  const [watchEvents, setWatchEvents] = useState<WatchEvent[]>([]);
  const [toast, setToast] = useState<Toast | null>(null);

  const notify = useCallback((message: string, tone: Toast["tone"] = "success") => {
    setToast({ id: Date.now(), message, tone });
  }, []);

  useEffect(() => {
    if (!toast) return;
    const timeout = window.setTimeout(() => setToast(null), 4500);
    return () => window.clearTimeout(timeout);
  }, [toast]);

  // Hydrate settings from SQLite before any write-back can happen.
  useEffect(() => {
    let active = true;
    void (async () => {
      if (isNative) {
        try {
          const loaded = await loadSettings();
          if (active && loaded) {
            const merged = { ...DEFAULT_SETTINGS, ...loaded };
            setSettings(merged);
            setOllama((previous) => ({
              ...previous,
              activeModel: merged.defaultModel,
              endpoint: merged.ollamaEndpoint,
            }));
          }
        } catch (error) {
          console.error("TidyLocal: settings hydration failed", error);
        }
      } else {
        // Browser preview has no SQLite: remember onboarding in localStorage so
        // the welcome modal still behaves like a real first launch.
        try {
          const onboarded = window.localStorage.getItem("tidylocal.onboarded");
          if (active && onboarded === "true" && !settings.hasCompletedOnboarding) {
            setSettings((previous) => ({ ...previous, hasCompletedOnboarding: true }));
          }
        } catch {
          // Storage can be blocked in private browsing — ignore.
        }
      }
      if (active) setSettingsReady(true);
    })();
    return () => {
      active = false;
    };
  }, [isNative]);

  // Debounced write-back: every settings change is persisted locally.
  useEffect(() => {
    if (!settingsReady) return;
    if (!isNative) {
      try {
        window.localStorage.setItem(
          "tidylocal.onboarded",
          String(settings.hasCompletedOnboarding),
        );
      } catch {
        // Ignore blocked storage in browser preview.
      }
      return;
    }
    const timer = window.setTimeout(() => void saveSettings(settings), 350);
    return () => window.clearTimeout(timer);
  }, [settings, settingsReady, isNative]);

  const refreshHistory = useCallback(async () => {
    try {
      const records = await getHistory();
      setHistory(records.map(toHistoryBatch));
    } catch (error) {
      console.error("TidyLocal: could not load history", error);
    }
  }, []);

  const refreshOllama = useCallback(async () => {
    try {
      const snapshot: OllamaSnapshot = await checkOllamaStatus(settings.ollamaEndpoint);
      setOllama((previous) => ({
        ...previous,
        connected: snapshot.connected,
        // Always mirror what Ollama actually reports: never keep stale or
        // mock model names alive when the server has none installed.
        availableModels: snapshot.connected ? snapshot.models : [],
        activeModel: snapshot.models.includes(previous.activeModel)
          ? previous.activeModel
          : (snapshot.models[0] ?? previous.activeModel),
        latencyMs: snapshot.latencyMs ?? undefined,
        error: snapshot.error ?? undefined,
        endpoint: settings.ollamaEndpoint,
      }));
    } catch (error) {
      setOllama((previous) => ({
        ...previous,
        connected: false,
        availableModels: [],
        error: errorMessage(error),
      }));
    }
  }, [settings.ollamaEndpoint]);

  useEffect(() => {
    void refreshHistory();
    void refreshOllama();
  }, [refreshHistory, refreshOllama]);

  // New users with a working Ollama install should not be left wondering why
  // the app is still classifying by extension in Rules mode. Promote to Local
  // AI once, unless the user has explicitly chosen an engine already.
  const autoPromotedRef = useRef(false);
  useEffect(() => {
    if (!settingsReady || !isNative || !ollama.connected) return;
    if (ollama.availableModels.length === 0) return;
    if (settings.analysisModeExplicit || settings.analysisMode !== "rules") return;
    if (autoPromotedRef.current) return;
    autoPromotedRef.current = true;
    const model = ollama.availableModels.includes(settings.defaultModel)
      ? settings.defaultModel
      : ollama.availableModels[0];
    setOllama((previous) => ({ ...previous, activeModel: model }));
    setSettings((previous) => ({
      ...previous,
      analysisMode: "ollama",
      analysisModeExplicit: true,
      defaultModel: model,
    }));
    notify(
      `Ollama detected — switched to Local AI (${model}). Change tiers any time from the top bar.`,
      "info",
    );
  }, [
    settingsReady,
    isNative,
    ollama.connected,
    ollama.availableModels,
    settings.analysisMode,
    settings.analysisModeExplicit,
    settings.defaultModel,
    notify,
  ]);

  const updateSettings = useCallback((patch: Partial<AppSettings>) => {
    setSettings((previous) => ({
      ...previous,
      ...patch,
      // Any manual engine change is a deliberate choice; remember it so the
      // auto-promotion above never overrides it on a future launch.
      ...("analysisMode" in patch ? { analysisModeExplicit: true } : {}),
    }));
  }, []);

  const addRule = useCallback(
    (rule: Omit<CustomRule, "id">) => {
      setSettings((previous) => ({
        ...previous,
        customRules: [...previous.customRules, { ...rule, id: `rule-${Date.now()}` }],
      }));
      notify("Rule added to your local configuration.");
    },
    [notify],
  );

  const toggleRule = useCallback((id: string) => {
    setSettings((previous) => ({
      ...previous,
      customRules: previous.customRules.map((rule) =>
        rule.id === id ? { ...rule, enabled: !rule.enabled } : rule,
      ),
    }));
  }, []);

  const removeRule = useCallback((id: string) => {
    setSettings((previous) => ({
      ...previous,
      customRules: previous.customRules.filter((rule) => rule.id !== id),
    }));
  }, []);

  const applyRulePreset = useCallback(
    (preset: RulePreset) => {
      setSettings((previous) => ({
        ...previous,
        customRules: presetToRules(preset),
      }));
      notify(`${preset.name} preset loaded — ${preset.rules.length} rules ready.`);
    },
    [notify],
  );

  const pickFolder = useCallback(async () => {
    const picked = await pickDirectory();
    if (picked) {
      setSelectedFolder(picked);
      setActivePage("organize");
      return picked;
    }
    if (!isNative) {
      const sample = "C:\\Users\\Avery\\Downloads\\Messy_Downloads";
      setSelectedFolder(sample);
      setActivePage("organize");
      notify("Browser preview — using a sample folder.", "info");
      return sample;
    }
    return null;
  }, [isNative, notify]);

  const setActiveModel = useCallback((model: string) => {
    setOllama((previous) => ({ ...previous, activeModel: model }));
    setSettings((previous) => ({ ...previous, defaultModel: model }));
  }, []);

  const toggleFile = useCallback((id: string) => {
    setSelectedIds((previous) => {
      const next = new Set(previous);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }, []);

  const allSelected = files.length > 0 && selectedIds.size === files.length;

  const toggleAll = useCallback(() => {
    setSelectedIds(allSelected ? new Set() : new Set(files.map((file) => file.id)));
  }, [allSelected, files]);

  const updateFile = useCallback(
    (
      id: string,
      patch: Partial<Pick<FileAnalysisItem, "suggestedName" | "targetFolder">>,
    ) => {
      const applyPatch = (file: FileAnalysisItem): FileAnalysisItem => {
        const next = { ...file, ...patch };
        if (patch.suggestedName !== undefined) {
          next.suggestedName = patch.suggestedName.trim() || file.suggestedName;
        }
        if (patch.targetFolder !== undefined) {
          next.targetFolder = patch.targetFolder.trim();
        }
        return next;
      };
      setFiles((previous) =>
        previous.map((file) => (file.id === id ? applyPatch(file) : file)),
      );
      setSelectedIds((previous) => {
        const current = files.find((file) => file.id === id);
        if (!current) return previous;
        const updated = applyPatch(current);
        const wasNoChange = isNoChangeRow(current, selectedFolder);
        const nowNoChange = isNoChangeRow(updated, selectedFolder);
        if (nowNoChange) {
          if (!previous.has(id)) return previous;
          const next = new Set(previous);
          next.delete(id);
          return next;
        }
        if (wasNoChange && !previous.has(id) && current.status === "pending") {
          const next = new Set(previous);
          next.add(id);
          return next;
        }
        return previous;
      });
    },
    [files, selectedFolder],
  );

  const duplicateCount = files.filter((file) => file.duplicateOf).length;

  const trashDuplicates = useCallback(async () => {
    const copies = files.filter((file) => file.duplicateOf);
    if (copies.length === 0) return;
    const paths = copies.map((file) => file.originalPath);
    const ids = new Set(copies.map((file) => file.id));
    try {
      const result = await moveDuplicatesToTrash(selectedFolder ?? "", paths);
      setFiles((previous) => previous.filter((file) => !ids.has(file.id)));
      setSelectedIds((previous) => new Set([...previous].filter((id) => !ids.has(id))));
      notify(
        `${result.moved} duplicate${result.moved === 1 ? "" : "s"} moved to Trash${
          result.skipped > 0 ? `, ${result.skipped} skipped` : ""
        }.`,
      );
    } catch (error) {
      notify(`Could not move duplicates to Trash: ${errorMessage(error)}`, "info");
    }
  }, [files, selectedFolder, notify]);

  /** Real pipeline: native scan → Rust content extraction → tiered analysis. */
  const startScan = useCallback(async (folderOverride?: string) => {
    const target = folderOverride ?? selectedFolder;
    if (isNative && !target) {
      notify("Choose a folder before scanning.", "info");
      return;
    }

    setScanStatus("scanning");
    setScanProgress(4);
    setScanStage("Reading directory structure");
    setFiles([]);
    setSelectedIds(new Set());

    let unlisten: (() => void) | undefined;
    try {
      unlisten = await onScanProgress((event) => {
        setScanProgress(event.progress);
        setScanStage(event.stage);
      });

      const usesVision = /moon|llava|vision/i.test(ollama.activeModel);
      const scanned = await scanDirectory(target ?? "sample", {
        recursive: settings.recursiveScan,
        extractContent: true,
        includeThumbnails: usesVision && settings.analysisMode === "ollama",
      });

      setScanProgress(70);
      setScanStage(`Analyzing with ${settings.analysisMode} mode`);
      const suggestions = await analyzeFiles(scanned, {
        mode: settings.analysisMode,
        model: settings.analysisMode === "cloud" ? settings.cloudModel : ollama.activeModel,
        ollamaEndpoint: settings.ollamaEndpoint,
        cloudEndpoint: settings.cloudEndpoint,
        cloudModel: settings.cloudModel,
        customRules: settings.customRules,
        renameInPlace: settings.renameInPlace,
      });

      const items: FileAnalysisItem[] = suggestions.map((suggestion) => ({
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
        contentPreview: suggestion.contentPreview ?? null,
        exifDate: suggestion.exifDate ?? null,
        exifCamera: suggestion.exifCamera ?? null,
        applyMessage: null,
      }));

      // No-op rows (file already at its destination) start unchecked so Apply
      // only touches files that will really change.
      const actionable = items.filter(
        (item) => !isNoChangeRow(item, target ?? null),
      );
      const noChangeCount = items.length - actionable.length;

      setFiles(items);
      setSelectedIds(new Set(actionable.map((item) => item.id)));
      setScanProgress(100);
      setScanStage("Preview ready");
      setScanStatus("complete");
      notify(
        `${items.length} suggestions ready to review${
          noChangeCount > 0 ? ` · ${noChangeCount} already in place` : ""
        }${
          items.some((item) => item.duplicateOf)
            ? ` · ${items.filter((item) => item.duplicateOf).length} duplicate(s) found`
            : ""
        }.`,
      );
    } catch (error) {
      const message = errorMessage(error);
      if (/cancel/i.test(message)) {
        setScanStatus("idle");
        setScanProgress(0);
        setScanStage("");
        setFiles([]);
        setSelectedIds(new Set());
        notify("Scan cancelled. Choose a folder whenever you are ready.", "info");
      } else {
        setScanStatus("complete");
        setScanProgress(0);
        setScanStage("");
        notify(`Scan failed: ${message}`, "info");
      }
    } finally {
      unlisten?.();
    }
  }, [isNative, selectedFolder, settings, ollama.activeModel, notify]);

  const cancelOperation = useCallback(async () => {
    if (!isNative) {
      setScanStatus("idle");
      setScanProgress(0);
      setScanStage("");
      setFiles([]);
      setSelectedIds(new Set());
      notify("Scan cancelled.", "info");
      return;
    }
    setScanStage("Cancelling…");
    try {
      await invokeCancelOperation();
    } catch (error) {
      notify(`Could not cancel the operation: ${errorMessage(error)}`, "info");
    }
  }, [isNative, notify]);

  const clearWorkspace = useCallback(() => {
    setFiles([]);
    setSelectedIds(new Set());
    setScanStatus("idle");
    setScanProgress(0);
    setScanStage("");
    setSelectedFolder(null);
    notify("Workspace cleared — choose a folder to start again.", "info");
  }, [notify]);

  const applyChanges = useCallback(async () => {
    const chosen = files.filter((file) => selectedIds.has(file.id));
    if (chosen.length === 0) return;
    if (isNative && !selectedFolder) {
      notify("Choose the folder you scanned before applying changes.", "info");
      return;
    }

    const batchId = `batch-${Date.now()}`;
    const model =
      settings.analysisMode === "cloud" ? settings.cloudModel : ollama.activeModel;

    try {
      const result = await invokeApplyChanges(
        selectedFolder ?? "",
        batchId,
        chosen.map((file) => ({
          originalPath: file.originalPath,
          suggestedName: file.suggestedName,
          targetFolder: file.targetFolder,
        })),
        model,
      );

      const outcomes = result.outcomes ?? [];
      const outcomeByPath = new Map(outcomes.map((outcome) => [outcome.originalPath, outcome]));

      setFiles((previous) =>
        previous.map((file) => {
          if (!selectedIds.has(file.id)) return file;
          const outcome = outcomeByPath.get(file.originalPath);
          if (!outcome) return file;
          if (outcome.status === "applied") {
            return { ...file, status: "applied", applyMessage: null };
          }
          if (outcome.status === "unchanged") {
            return {
              ...file,
              status: "unchanged",
              applyMessage: outcome.message ?? "Already in place",
            };
          }
          return {
            ...file,
            status: "failed",
            applyMessage: outcome.message ?? "Could not be applied",
          };
        }),
      );

      // Only rows that failed or were skipped stay selected for a retry.
      const retryIds = new Set(
        [...selectedIds].filter((id) => {
          const file = files.find((item) => item.id === id);
          const outcome = file ? outcomeByPath.get(file.originalPath) : undefined;
          return outcome?.status === "failed" || outcome?.status === "skipped";
        }),
      );
      setSelectedIds(retryIds);

      const appliedCount = outcomes.filter((outcome) => outcome.status === "applied").length;
      const unchangedCount = outcomes.filter((outcome) => outcome.status === "unchanged").length;
      const notApplied = outcomes.filter(
        (outcome) => outcome.status === "failed" || outcome.status === "skipped",
      ).length;

      await refreshHistory();
      if (appliedCount === 0 && unchangedCount > 0 && notApplied === 0) {
        notify("No files changed — every selected row is already in place.", "info");
      } else if (appliedCount === 0) {
        notify(
          `No files were changed${notApplied > 0 ? ` — ${notApplied} row${notApplied === 1 ? "" : "s"} could not be applied` : ""}.`,
          "info",
        );
      } else {
        const parts = [
          `${appliedCount} file${appliedCount === 1 ? "" : "s"} organized`,
        ];
        if (unchangedCount > 0) parts.push(`${unchangedCount} already in place`);
        if (notApplied > 0) parts.push(`${notApplied} need${notApplied === 1 ? "s" : ""} attention`);
        notify(`${parts.join(" · ")}. Undo is available in History.`);
      }
    } catch (error) {
      const message = errorMessage(error);
      setFiles((previous) =>
        previous.map((file) =>
          selectedIds.has(file.id)
            ? { ...file, status: "failed", applyMessage: message }
            : file,
        ),
      );
      notify(`Apply failed: ${message}`, "info");
    }
  }, [files, selectedIds, selectedFolder, isNative, settings.analysisMode, settings.cloudModel, ollama.activeModel, refreshHistory, notify]);

  const undoBatch = useCallback(
    async (id: string) => {
      try {
        const result = await invokeUndoBatch(id);
        await refreshHistory();
        const conflicts =
          result.conflicts > 0
            ? ` ${result.conflicts} file${result.conflicts === 1 ? "" : "s"} left in place because the original path is occupied.`
            : "";
        const failed =
          result.failed > 0
            ? ` ${result.failed} file${result.failed === 1 ? "" : "s"} could not be restored.`
            : "";
        notify(
          `Restored ${result.filesRestored} files and removed ${result.foldersRemoved} empty folders.${conflicts}${failed}`,
          "info",
        );
      } catch (error) {
        notify(`Undo failed: ${errorMessage(error)}`, "info");
      }
    },
    [refreshHistory, notify],
  );

  const clearHistory = useCallback(async () => {
    try {
      const result = await invokeClearHistory();
      setHistory([]);
      await refreshHistory();
      notify(
        `History cleared — ${result.batchesCleared} batch${result.batchesCleared === 1 ? "" : "es"} and ${result.movesCleared} move record${result.movesCleared === 1 ? "" : "s"} removed. Files on disk were not touched.`,
        "info",
      );
    } catch (error) {
      notify(`Could not clear history: ${errorMessage(error)}`, "info");
    }
  }, [refreshHistory, notify]);

  const addImportedRules = useCallback(
    (rules: CustomRule[], skipped: number) => {
      if (rules.length === 0) return;
      setSettings((previous) => ({
        ...previous,
        customRules: [...previous.customRules, ...rules],
      }));
      notify(
        `${rules.length} rule${rules.length === 1 ? "" : "s"} imported${
          skipped > 0
            ? ` · ${skipped} invalid entr${skipped === 1 ? "y" : "ies"} skipped`
            : ""
        }.`,
        skipped > 0 ? "info" : "success",
      );
    },
    [notify],
  );

  const saveCloudApiKey = useCallback(
    async (key: string) => {
      try {
        const status = await invokeSaveCloudApiKey(key);
        setSettings((previous) => ({
          ...previous,
          hasCloudApiKey: status.hasCloudApiKey,
          cloudApiKeyMasked: status.cloudApiKeyMasked,
        }));
        notify("Cloud API key saved in your OS keychain.");
      } catch (error) {
        notify(`Could not save API key: ${errorMessage(error)}`, "info");
      }
    },
    [notify],
  );

  const clearCloudApiKey = useCallback(async () => {
    try {
      const status = await invokeClearCloudApiKey();
      setSettings((previous) => ({
        ...previous,
        hasCloudApiKey: status.hasCloudApiKey,
        cloudApiKeyMasked: status.cloudApiKeyMasked,
      }));
      notify("Cloud API key removed from your OS keychain.");
    } catch (error) {
      notify(`Could not remove API key: ${errorMessage(error)}`, "info");
    }
  }, [notify]);

  // ----- Watch mode -------------------------------------------------------

  const startWatching = useCallback(
    async (silent = false) => {
      try {
        const status = await invokeStartWatching(settings);
        setWatchStatus(status);
        if (!silent) notify("Watch mode is active.");
      } catch (error) {
        setWatchStatus((previous) => ({ ...previous, running: false }));
        if (!silent) notify(`Could not start watch mode: ${errorMessage(error)}`, "info");
      }
    },
    [settings, notify],
  );

  const stopWatching = useCallback(
    async (silent = false) => {
      try {
        const status = await invokeStopWatching();
        setWatchStatus(status);
        if (!silent) notify("Watch mode paused.");
      } catch (error) {
        if (!silent) notify(`Could not pause watch mode: ${errorMessage(error)}`, "info");
      }
    },
    [notify],
  );

  // Keep the latest callbacks without making the sync effect restart on every
  // settings keystroke or whenever watchStatus changes.
  const startWatchingRef = useRef(startWatching);
  const stopWatchingRef = useRef(stopWatching);
  startWatchingRef.current = startWatching;
  stopWatchingRef.current = stopWatching;

  useEffect(() => {
    if (!settingsReady || !isNative) return;
    const enabled = settings.autoStartWatch && settings.watchedFolders.some((f) => f.enabled);
    const timer = window.setTimeout(() => {
      if (enabled) void startWatchingRef.current(true);
      else void stopWatchingRef.current(true);
    }, 600);
    return () => window.clearTimeout(timer);
  }, [settings, settingsReady, isNative]);

  useEffect(() => {
    if (!settingsReady || !isNative) return;
    void getWatchStatus().then(setWatchStatus).catch(() => undefined);
  }, [settingsReady, isNative]);

  useEffect(() => {
    let active = true;
    let unlistenEvent: (() => void) | undefined;
    let unlistenHistory: (() => void) | undefined;
    void Promise.all([
      onWatchEvent((event) => {
        if (!active) return;
        setWatchEvents((previous) => [event, ...previous].slice(0, 40));
        if (event.kind === "moved") {
          void refreshHistory();
          notify(`${event.file} → ${event.message}`, "success");
        }
      }),
      onHistoryUpdated(() => {
        if (active) void refreshHistory();
      }),
    ]).then(([eventUnlisten, historyUnlisten]) => {
      unlistenEvent = eventUnlisten;
      unlistenHistory = historyUnlisten;
    });
    return () => {
      active = false;
      void unlistenEvent?.();
      void unlistenHistory?.();
    };
  }, [notify, refreshHistory]);

  // Browser preview has no Rust watcher: replay sample activity so Watch Mode
  // stays explorable in `npm run dev`. The packaged app emits real events.
  useEffect(() => {
    if (isNative || !settings.autoStartWatch) return;
    const timers = MOCK_WATCH_EVENTS.map((event, index) =>
      window.setTimeout(() => {
        setWatchEvents((previous) => [
          {
            ...event,
            id: `preview-event-${Date.now()}-${index}`,
            timestamp: new Date().toISOString(),
          },
          ...previous,
        ]);
      }, 1400 + index * 1600),
    );
    return () => timers.forEach((timer) => window.clearTimeout(timer));
  }, [isNative, settings.autoStartWatch]);

  const setWatching = useCallback(
    async (enabled: boolean) => {
      updateSettings({ autoStartWatch: enabled });
      // The sync effect above performs the actual IPC call after the debounce.
      // Apply immediately as well so the UI does not feel laggy.
      if (enabled) await startWatching();
      else await stopWatching();
    },
    [updateSettings, startWatching, stopWatching],
  );

  const addWatchedFolder = useCallback(
    async (path: string) => {
      if (settings.watchedFolders.some((folder) => folder.path === path)) {
        notify("That folder is already being watched.", "info");
        return;
      }
      updateSettings({
        watchedFolders: [
          ...settings.watchedFolders,
          { id: `w-${Date.now()}`, path, enabled: true },
        ],
      });
      notify("Folder added to your watch list.");
    },
    [settings.watchedFolders, updateSettings, notify],
  );

  const removeWatchedFolder = useCallback(
    (id: string) => {
      updateSettings({
        watchedFolders: settings.watchedFolders.filter((folder) => folder.id !== id),
      });
    },
    [settings.watchedFolders, updateSettings],
  );

  const toggleWatchedFolder = useCallback(
    (id: string) => {
      updateSettings({
        watchedFolders: settings.watchedFolders.map((folder) =>
          folder.id === id ? { ...folder, enabled: !folder.enabled } : folder,
        ),
      });
    },
    [settings.watchedFolders, updateSettings],
  );

  const value = useMemo<AppStoreValue>(
    () => ({
      activePage,
      setActivePage,
      settings,
      settingsReady,
      updateSettings,
      addRule,
      toggleRule,
      removeRule,
      applyRulePreset,
      ollama,
      isNative,
      setActiveModel,
      refreshOllama,
      selectedFolder,
      setSelectedFolder,
      pickFolder,
      searchQuery,
      setSearchQuery,
      files,
      duplicateCount,
      selectedIds,
      selectedCount: selectedIds.size,
      allSelected,
      toggleFile,
      toggleAll,
      updateFile,
      trashDuplicates,
      scanStatus,
      scanProgress,
      scanStage,
      startScan,
      cancelOperation,
      clearWorkspace,
      applyChanges,
      history,
      refreshHistory,
      undoBatch,
      clearHistory,
      addImportedRules,
      watching: settings.autoStartWatch,
      watchStatus,
      watchEvents,
      setWatching,
      addWatchedFolder,
      removeWatchedFolder,
      toggleWatchedFolder,
      saveCloudApiKey,
      clearCloudApiKey,
      toast,
      dismissToast: () => setToast(null),
      notify,
    }),
    [
      activePage,
      settings,
      settingsReady,
      applyRulePreset,
      ollama,
      isNative,
      setActiveModel,
      refreshOllama,
      selectedFolder,
      pickFolder,
      searchQuery,
      files,
      duplicateCount,
      selectedIds,
      allSelected,
      toggleFile,
      toggleAll,
      updateFile,
      trashDuplicates,
      scanStatus,
      scanProgress,
      scanStage,
      startScan,
      cancelOperation,
      clearWorkspace,
      applyChanges,
      history,
      refreshHistory,
      undoBatch,
      clearHistory,
      addImportedRules,
      watchStatus,
      watchEvents,
      setWatching,
      addWatchedFolder,
      removeWatchedFolder,
      toggleWatchedFolder,
      saveCloudApiKey,
      clearCloudApiKey,
      toast,
      notify,
    ],
  );

  return <AppStoreContext.Provider value={value}>{children}</AppStoreContext.Provider>;
}

export function useApp(): AppStoreValue {
  const context = useContext(AppStoreContext);
  if (!context) throw new Error("useApp must be used inside <AppStoreProvider>");
  return context;
}
