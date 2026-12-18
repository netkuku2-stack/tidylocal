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
import {
  addImportedRules as addRulesToSettings,
  addRuleToSettings,
  actionableIds,
  autoFillModelSlots,
  effectiveTextModel,
  effectiveVisionModel,
  applyNotice,
  applyOutcomeSummary,
  clearedWorkspace,
  duplicateItems,
  errorMessage,
  historyBatchFromRecord,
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
} from "@/store/appStoreLogic";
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
  /** Persists immediately instead of waiting for the debounced write-back. */
  updateSettingsNow: (patch: Partial<AppSettings>) => void;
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
  similarCount: number;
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
      setHistory(records.map(historyBatchFromRecord));
    } catch (error) {
      console.error("TidyLocal: could not load history", error);
    }
  }, []);

  const refreshOllama = useCallback(async () => {
    try {
      const snapshot: OllamaSnapshot = await checkOllamaStatus(settings.ollamaEndpoint);
      setOllama((previous) =>
        ollamaStatusFromSnapshot(previous, snapshot, settings.ollamaEndpoint),
      );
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

  // Zero-config routing: every empty slot adopts the first installed model
  // with the right capability. Explicit user choices are never overwritten.
  useEffect(() => {
    if (!ollama.connected || ollama.availableModels.length === 0) return;
    setSettings((previous) => autoFillModelSlots(previous, ollama.availableModels));
  }, [ollama.connected, ollama.availableModels]);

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
    const textModels = ollama.textModels?.length ? ollama.textModels : ollama.availableModels;
    const model = textModels.includes(settings.defaultModel)
      ? settings.defaultModel
      : (textModels[0] ?? ollama.availableModels[0]);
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
    setSettings((previous) => mergeSettingsPatch(previous, patch));
  }, []);

  const updateSettingsNow = useCallback((patch: Partial<AppSettings>) => {
    setSettings((previous) => {
      const next = mergeSettingsPatch(previous, patch);
      void saveSettings(next);
      return next;
    });
  }, []);

  const addRule = useCallback(
    (rule: Omit<CustomRule, "id">) => {
      setSettings((previous) => addRuleToSettings(previous, rule, `rule-${Date.now()}`));
      notify("Rule added to your local configuration.");
    },
    [notify],
  );

  const toggleRule = useCallback((id: string) => {
    setSettings((previous) => toggleRuleInSettings(previous, id));
  }, []);

  const removeRule = useCallback((id: string) => {
    setSettings((previous) => removeRuleFromSettings(previous, id));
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
    setSettings((previous) => ({
      ...previous,
      defaultModel: model,
      textModel: model,
    }));
  }, []);

  const toggleFile = useCallback((id: string) => {
    setSelectedIds((previous) => toggleSelection(previous, id));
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
      setFiles((previous) =>
        previous.map((file) => (file.id === id ? patchFile(file, patch) : file)),
      );
      setSelectedIds((previous) =>
        selectionAfterFilePatch(files, previous, id, patch, selectedFolder),
      );
    },
    [files, selectedFolder],
  );

  const duplicateCount = files.filter((file) => file.duplicateOf).length;
  const similarCount = files.filter((file) => file.similarOf).length;

  const trashDuplicates = useCallback(async () => {
    const copies = duplicateItems(files);
    if (copies.length === 0) return;
    const paths = copies.map((file) => file.originalPath);
    const ids = idsOf(copies);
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
        model:
          settings.analysisMode === "cloud"
            ? settings.cloudModel
            : effectiveTextModel(settings, ollama.activeModel),
        ollamaEndpoint: settings.ollamaEndpoint,
        cloudEndpoint: settings.cloudEndpoint,
        cloudModel: settings.cloudModel,
        customRules: settings.customRules,
        renameInPlace: settings.renameInPlace,
        ocrEnabled: settings.ocrEnabled,
        ocrModel: effectiveVisionModel(settings),
      });

      const items = itemsFromSuggestions(suggestions);

      // No-op rows (file already at its destination) start unchecked so Apply
      // only touches files that will really change.
      const actionable = actionableIds(items, target ?? null);
      const noChangeCount = items.length - actionable.length;

      setFiles(items);
      setSelectedIds(new Set(actionable));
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
        const cleared = clearedWorkspace();
        setFiles(cleared.files);
        setSelectedIds(cleared.selectedIds);
        setScanStatus(cleared.scanStatus);
        setScanProgress(cleared.scanProgress);
        setScanStage(cleared.scanStage);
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
      const cleared = clearedWorkspace();
      setFiles(cleared.files);
      setSelectedIds(cleared.selectedIds);
      setScanStatus(cleared.scanStatus);
      setScanProgress(cleared.scanProgress);
      setScanStage(cleared.scanStage);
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
    const cleared = clearedWorkspace();
    setFiles(cleared.files);
    setSelectedIds(cleared.selectedIds);
    setScanStatus(cleared.scanStatus);
    setScanProgress(cleared.scanProgress);
    setScanStage(cleared.scanStage);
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

      const summary = applyOutcomeSummary(files, selectedIds, result.outcomes ?? []);
      setFiles(summary.files);
      setSelectedIds(summary.selectedIds);

      await refreshHistory();
      const notice = applyNotice(summary);
      notify(notice.message, notice.tone);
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
        notify(undoNotice(result), "info");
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
      setSettings((previous) => addRulesToSettings(previous, rules));
      const notice = importedRulesNotice(rules.length, skipped);
      notify(notice.message, notice.tone);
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
        setWatchEvents((previous) => watchEventsAfter(previous, event));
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
      updateSettingsNow,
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
      similarCount,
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
      updateSettings,
      updateSettingsNow,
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
      similarCount,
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
