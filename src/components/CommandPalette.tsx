import { useEffect, useMemo, useRef, useState } from "react";
import type { LucideIcon } from "lucide-react";
import {
  Cloud,
  CornerDownLeft,
  Cpu,
  FolderCheck,
  FolderOpen,
  History,
  Radar,
  RotateCcw,
  ScanSearch,
  Search,
  Settings2,
  Sparkles,
  Trash2,
  Zap,
} from "lucide-react";
import { useApp } from "@/store/AppStore";
import type { AnalysisMode, PageId } from "@/types";

interface CommandAction {
  id: string;
  label: string;
  subtitle: string;
  group: string;
  icon: LucideIcon;
  keywords: string;
  shortcut?: string;
  disabled?: boolean;
  run: () => void;
}

const GROUP_ORDER = ["Search", "Quick actions", "Analysis tier", "Navigate"];

/** Exact substring wins; otherwise fall back to an ordered-subsequence match. */
function fuzzyScore(query: string, text: string): number {
  const needle = query.trim().toLowerCase();
  if (!needle) return 0;
  const haystack = text.toLowerCase();
  const exact = haystack.indexOf(needle);
  if (exact >= 0) return 200 - exact;

  let cursor = 0;
  for (const character of needle) {
    const found = haystack.indexOf(character, cursor);
    if (found < 0) return -1;
    cursor = found + 1;
  }
  return 10;
}

interface CommandPaletteProps {
  open: boolean;
  onClose: () => void;
}

export function CommandPalette({ open, onClose }: CommandPaletteProps) {
  const {
    activePage,
    setActivePage,
    setSearchQuery,
    settings,
    updateSettings,
    ollama,
    pickFolder,
    selectedCount,
    duplicateCount,
    trashDuplicates,
    scanStatus,
    startScan,
    applyChanges,
    history,
    undoBatch,
    watching,
    setWatching,
  } = useApp();

  const [query, setQuery] = useState("");
  const [activeIndex, setActiveIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const itemRefs = useRef<(HTMLButtonElement | null)[]>([]);

  const actions = useMemo<CommandAction[]>(() => {
    const lastApplied = history.find((batch) => batch.status === "applied");
    const go = (page: PageId) => () => setActivePage(page);
    const setTier = (mode: AnalysisMode) => () => updateSettings({ analysisMode: mode });

    const tierMeta: { mode: AnalysisMode; label: string; subtitle: string; icon: LucideIcon }[] = [
      { mode: "rules", label: "Switch tier: Rules", subtitle: "Instant, offline, no AI", icon: Zap },
      { mode: "ollama", label: "Switch tier: Local AI", subtitle: `Ollama · ${ollama.activeModel}`, icon: Cpu },
      { mode: "cloud", label: "Switch tier: Cloud", subtitle: "OpenAI-compatible endpoint", icon: Cloud },
    ];

    return [
      {
        id: "search-files",
        label: query.trim()
          ? `Search files for “${query.trim()}”`
          : "Search indexed files",
        subtitle: "Open Search & Ask — keyword + semantic search",
        group: "Search",
        icon: Search,
        keywords: "find lookup full text semantic content index ask",
        run: () => {
          if (query.trim()) setSearchQuery(query.trim());
          setActivePage("search");
        },
      },
      {
        id: "pick-folder",
        label: "Select folder to organize",
        subtitle: "Open the native folder picker",
        group: "Quick actions",
        icon: FolderOpen,
        keywords: "choose browse directory scan target",
        run: () => void pickFolder(),
      },
      {
        id: "quick-scan",
        label: "Run quick scan",
        subtitle: "Scan the selected folder and analyze it",
        group: "Quick actions",
        icon: ScanSearch,
        keywords: "analyze detect files preview",
        disabled: scanStatus === "scanning",
        run: () => {
          setActivePage("organize");
          void startScan();
        },
      },
      {
        id: "apply",
        label: "Apply suggested changes",
        subtitle: selectedCount > 0 ? `${selectedCount} file(s) selected` : "No files selected yet",
        group: "Quick actions",
        icon: FolderCheck,
        keywords: "move organize confirm execute",
        disabled: selectedCount === 0 || scanStatus === "scanning",
        run: () => {
          setActivePage("organize");
          void applyChanges();
        },
      },
      {
        id: "undo",
        label: "Undo last batch",
        subtitle: lastApplied ? `Batch ${lastApplied.id}` : "No applied batches yet",
        group: "Quick actions",
        icon: RotateCcw,
        keywords: "restore rollback revert history",
        disabled: !lastApplied,
        run: () => {
          if (lastApplied) void undoBatch(lastApplied.id);
        },
      },
      {
        id: "toggle-watch",
        label: watching ? "Pause watch mode" : "Start watch mode",
        subtitle: `${settings.watchedFolders.length} watched folder(s)`,
        group: "Quick actions",
        icon: Radar,
        keywords: "watcher background auto monitor toggle",
        run: () => void setWatching(!watching),
      },
      {
        id: "trash-duplicates",
        label: "Move duplicates to Trash",
        subtitle:
          duplicateCount > 0 ? `${duplicateCount} verified duplicate(s)` : "No duplicates in preview",
        group: "Quick actions",
        icon: Trash2,
        keywords: "sha256 cleanup dedupe remove",
        disabled: duplicateCount === 0,
        run: () => void trashDuplicates(),
      },
      ...tierMeta.map((tier): CommandAction => ({
        id: `tier-${tier.mode}`,
        label: tier.label,
        subtitle: tier.subtitle,
        group: "Analysis tier",
        icon: tier.icon,
        keywords: `engine mode ${tier.mode} ${tier.label}`,
        disabled: settings.analysisMode === tier.mode,
        run: setTier(tier.mode),
      })),
      {
        id: "nav-organize",
        label: "Go to Organize",
        subtitle: activePage === "organize" ? "Current page" : "Main workspace",
        group: "Navigate",
        icon: Sparkles,
        keywords: "scan preview workspace",
        run: go("organize"),
      },
      {
        id: "nav-search",
        label: "Go to Search & Ask",
        subtitle:
          activePage === "search"
            ? "Current page"
            : "Hybrid search across indexed files",
        group: "Navigate",
        icon: Search,
        keywords: "find lookup semantic full text index",
        run: go("search"),
      },
      {
        id: "nav-watch",
        label: "Go to Watch Mode",
        subtitle: activePage === "watch" ? "Current page" : "Live folder activity",
        group: "Navigate",
        icon: Radar,
        keywords: "monitor folders events",
        run: go("watch"),
      },
      {
        id: "nav-history",
        label: "Go to History & Undo",
        subtitle: activePage === "history" ? "Current page" : `${history.length} batch(es) recorded`,
        group: "Navigate",
        icon: History,
        keywords: "rollback batches log",
        run: go("history"),
      },
      {
        id: "nav-settings",
        label: "Go to Settings",
        subtitle: activePage === "settings" ? "Current page" : "Models, rules and preferences",
        group: "Navigate",
        icon: Settings2,
        keywords: "presets configuration ollama cloud",
        run: go("settings"),
      },
    ];
  }, [
    activePage,
    setActivePage,
    setSearchQuery,
    query,
    settings.analysisMode,
    settings.watchedFolders.length,
    updateSettings,
    ollama.activeModel,
    pickFolder,
    selectedCount,
    duplicateCount,
    trashDuplicates,
    scanStatus,
    startScan,
    applyChanges,
    history,
    undoBatch,
    watching,
    setWatching,
  ]);

  const filtered = useMemo(() => {
    const scored = actions
      .map((action) => ({
        action,
        score: fuzzyScore(query, `${action.label} ${action.subtitle} ${action.keywords}`),
      }))
      // The "Search files for …" action stays available for any typed text.
      .filter((entry) => entry.score >= 0 || entry.action.id === "search-files");
    scored.sort((left, right) => {
      const groupDiff =
        GROUP_ORDER.indexOf(left.action.group) - GROUP_ORDER.indexOf(right.action.group);
      return groupDiff !== 0 ? groupDiff : right.score - left.score;
    });
    return scored.map((entry) => entry.action);
  }, [actions, query]);

  useEffect(() => {
    if (!open) return;
    setQuery("");
    setActiveIndex(0);
    const timer = window.setTimeout(() => inputRef.current?.focus(), 20);
    return () => window.clearTimeout(timer);
  }, [open]);

  useEffect(() => {
    if (!open) return;
    itemRefs.current[activeIndex]?.scrollIntoView({ block: "nearest" });
  }, [activeIndex, filtered, open]);

  useEffect(() => {
    if (!open) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
      } else if (event.key === "ArrowDown") {
        event.preventDefault();
        setActiveIndex((index) => (filtered.length ? (index + 1) % filtered.length : 0));
      } else if (event.key === "ArrowUp") {
        event.preventDefault();
        setActiveIndex((index) =>
          filtered.length ? (index - 1 + filtered.length) % filtered.length : 0,
        );
      } else if (event.key === "Enter") {
        event.preventDefault();
        const action = filtered[activeIndex];
        if (action && !action.disabled) {
          onClose();
          action.run();
        }
      }
    };
    document.addEventListener("keydown", handleKeyDown);
    return () => document.removeEventListener("keydown", handleKeyDown);
  }, [open, onClose, filtered, activeIndex]);

  if (!open) return null;

  let previousGroup = "";

  return (
    <div
      className="fixed inset-0 z-[60] flex items-start justify-center bg-black/65 px-4 pt-[12vh] backdrop-blur-[3px]"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Command palette"
        className="tl-pop w-full max-w-[620px] overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_30px_90px_-20px_rgba(0,0,0,0.9)]"
      >
        <div className="flex items-center gap-3 border-b border-line-soft px-4">
          <ScanSearch size={17} className="shrink-0 text-ink-3" />
          <input
            ref={inputRef}
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setActiveIndex(0);
            }}
            placeholder="Type a command or search…"
            aria-label="Search commands"
            className="h-14 min-w-0 flex-1 bg-transparent text-[14px] text-ink outline-none placeholder:text-ink-3"
          />
          <kbd className="rounded border border-line bg-surface-2 px-1.5 py-0.5 font-mono text-[10px] text-ink-3">
            ESC
          </kbd>
        </div>

        <div className="tl-scroll max-h-[360px] overflow-y-auto p-2">
          {filtered.length === 0 && (
            <div className="px-3 py-10 text-center">
              <p className="text-[12.5px] text-ink-2">No matching commands</p>
              <p className="mt-1 text-[11px] text-ink-3">Try “scan”, “undo” or “settings”.</p>
            </div>
          )}

          {filtered.map((action, index) => {
            const showGroup = action.group !== previousGroup;
            previousGroup = action.group;
            const Icon = action.icon;
            const active = index === activeIndex;
            return (
              <div key={action.id}>
                {showGroup && (
                  <p className="px-2.5 pb-1.5 pt-2.5 text-[10px] font-semibold uppercase tracking-[0.12em] text-ink-3">
                    {action.group}
                  </p>
                )}
                <button
                  ref={(node) => {
                    itemRefs.current[index] = node;
                  }}
                  type="button"
                  disabled={action.disabled}
                  onMouseEnter={() => setActiveIndex(index)}
                  onClick={() => {
                    onClose();
                    action.run();
                  }}
                  className={`flex w-full items-center gap-3 rounded-lg px-2.5 py-2.5 text-left transition-colors ${
                    action.disabled
                      ? "cursor-not-allowed opacity-40"
                      : active
                        ? "bg-brand-dim text-ink"
                        : "text-ink-2 hover:bg-surface-2"
                  }`}
                >
                  <span
                    className={`grid h-8 w-8 shrink-0 place-items-center rounded-lg border ${
                      active
                        ? "border-brand/40 bg-brand/20 text-brand-2"
                        : "border-line bg-surface-2 text-ink-3"
                    }`}
                  >
                    <Icon size={15} />
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-[12.5px] font-medium">
                      {action.label}
                    </span>
                    <span className="mt-0.5 block truncate text-[10.5px] text-ink-3">
                      {action.subtitle}
                    </span>
                  </span>
                  {action.shortcut && (
                    <kbd className="shrink-0 rounded border border-line bg-surface-2 px-1.5 py-0.5 font-mono text-[10px] text-ink-3">
                      {action.shortcut}
                    </kbd>
                  )}
                  {active && !action.disabled && (
                    <CornerDownLeft size={13} className="shrink-0 text-brand-2" />
                  )}
                </button>
              </div>
            );
          })}
        </div>

        <div className="flex items-center gap-4 border-t border-line-soft bg-surface-2/40 px-4 py-2.5 text-[10px] text-ink-3">
          <span>↑ ↓ navigate</span>
          <span>↵ run</span>
          <span>esc close</span>
          <span className="ml-auto">TidyLocal commands</span>
        </div>
      </div>
    </div>
  );
}
