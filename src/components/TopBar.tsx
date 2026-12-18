import { useEffect, useRef, useState } from "react";
import {
  Check,
  ChevronDown,
  Cloud,
  Copy,
  Cpu,
  Database,
  ExternalLink,
  ScanText,
  Search,
  ShieldCheck,
  Wifi,
  WifiOff,
  Zap,
} from "lucide-react";
import { useApp } from "@/store/AppStore";
import type { AnalysisMode, PageId } from "@/types";

const ANALYSIS_MODES: {
  id: AnalysisMode;
  label: string;
  icon: typeof Zap;
}[] = [
  { id: "rules", label: "Rules", icon: Zap },
  { id: "ollama", label: "Local AI", icon: Cpu },
  { id: "cloud", label: "Cloud", icon: Cloud },
];

const PAGE_META: Record<PageId, { title: string; subtitle: string }> = {
  organize: { title: "Organize", subtitle: "Scan, preview and tidy a folder" },
  search: {
    title: "Search & Ask",
    subtitle: "Hybrid keyword + semantic search across indexed files",
  },
  watch: { title: "Watch Mode", subtitle: "Let TidyLocal watch folders for you" },
  history: { title: "History & Undo", subtitle: "Every change is reversible" },
  settings: { title: "Settings", subtitle: "Models, endpoints and custom rules" },
};

export function TopBar({ onOpenPalette }: { onOpenPalette: () => void }) {
  const {
    activePage,
    ollama,
    setActiveModel,
    refreshOllama,
    isNative,
    settings,
    updateSettings,
    notify,
  } = useApp();
  const [modelMenuOpen, setModelMenuOpen] = useState(false);
  const [helperOpen, setHelperOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);
  const helperRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!modelMenuOpen && !helperOpen) return;
    const handlePointerDown = (event: MouseEvent) => {
      const target = event.target as Node;
      if (menuRef.current && !menuRef.current.contains(target)) setModelMenuOpen(false);
      if (helperRef.current && !helperRef.current.contains(target)) setHelperOpen(false);
    };
    document.addEventListener("mousedown", handlePointerDown);
    return () => document.removeEventListener("mousedown", handlePointerDown);
  }, [modelMenuOpen, helperOpen]);

  const copyPull = (model: string) => {
    void navigator.clipboard
      .writeText(`ollama pull ${model}`)
      .then(() => notify(`Copied: ollama pull ${model}`, "info"))
      .catch(() => notify(`Clipboard unavailable — run ollama pull ${model}`, "info"));
  };

  const meta = PAGE_META[activePage];
  const ollamaUsable = ollama.connected && ollama.availableModels.length > 0;

  return (
    <header className="flex h-16 shrink-0 items-center justify-between border-b border-line-soft px-7">
      <div className="tl-enter" key={activePage}>
        <div className="flex items-center gap-2 text-[10px] font-medium text-ink-3">
          <span>TidyLocal</span>
          <span className="text-ink-3/50">/</span>
          <span>{meta.title}</span>
        </div>
        <h1 className="mt-0.5 text-[15px] font-semibold tracking-[-0.02em] text-ink">
          {meta.title}
        </h1>
      </div>

      <div className="flex items-center gap-2.5">
        <button
          type="button"
          onClick={onOpenPalette}
          title="Open command palette (Ctrl+K / Cmd+K)"
          aria-label="Open command palette"
          className="tl-control flex h-9 items-center gap-2 px-2.5 text-[11.5px] text-ink-3 transition-colors hover:text-ink-2"
        >
          <Search size={14} />
          <span className="hidden sm:inline">Search commands</span>
          <kbd className="hidden rounded border border-line bg-surface-3 px-1 font-mono text-[10px] sm:inline">
            ⌘K
          </kbd>
        </button>

        <div
          role="group"
          aria-label="Analysis engine"
          className="flex items-center rounded-lg border border-line bg-surface-2 p-0.5"
        >
          {ANALYSIS_MODES.map((mode) => {
            const Icon = mode.icon;
            const active = settings.analysisMode === mode.id;
            const title =
              mode.id === "rules"
                ? "Rules engine — instant, no AI"
                : mode.id === "ollama"
                  ? ollama.connected
                    ? ollamaUsable
                      ? `Local AI via Ollama (${ollama.activeModel})`
                      : "Local AI — Ollama is running but has no models installed"
                    : "Local AI — Ollama is offline"
                  : "Cloud API — opt-in, uses your endpoint and key";
            return (
              <button
                key={mode.id}
                type="button"
                onClick={() => updateSettings({ analysisMode: mode.id })}
                aria-pressed={active}
                title={title}
                className={`flex items-center gap-1.5 rounded-md px-2 py-1.5 text-[11px] font-medium transition-colors ${
                  active
                    ? "bg-brand-dim text-brand-2"
                    : "text-ink-3 hover:bg-surface-3 hover:text-ink-2"
                }`}
              >
                <Icon size={12} />
                <span>{mode.label}</span>
                {mode.id === "ollama" && (
                  <span
                    className={`h-1.5 w-1.5 rounded-full ${
                      ollamaUsable ? "bg-good" : ollama.connected ? "bg-warn" : "bg-bad"
                    }`}
                  />
                )}
              </button>
            );
          })}
        </div>

        <div className="relative" ref={helperRef}>
          <button
            type="button"
            onClick={() => setHelperOpen((open) => !open)}
            aria-expanded={helperOpen}
            aria-haspopup="dialog"
            title="Open Ollama setup helper"
            className={`flex items-center gap-2 rounded-lg border px-2.5 py-1.5 transition-colors ${
              ollamaUsable
                ? "border-good/20 bg-good-dim/60 hover:bg-good-dim"
                : ollama.connected
                  ? "border-warn/20 bg-warn-dim/60 hover:bg-warn-dim"
                  : "border-bad/20 bg-bad-dim/60 hover:bg-bad-dim"
            }`}
          >
            {ollama.connected ? (
              <Wifi size={13} className={ollamaUsable ? "text-good" : "text-warn"} />
            ) : (
              <WifiOff size={13} className="text-bad" />
            )}
            <span
              className={`h-1.5 w-1.5 rounded-full ${
                ollamaUsable ? "bg-good tl-breathe" : ollama.connected ? "bg-warn" : "bg-bad"
              }`}
            />
            <span
              className={`text-[12px] font-medium ${
                ollamaUsable ? "text-good" : ollama.connected ? "text-warn" : "text-bad"
              }`}
            >
              {ollama.connected
                ? ollama.availableModels.length === 0
                  ? "Ollama · no models"
                  : "Ollama Connected"
                : "Ollama Offline"}
            </span>
            {ollamaUsable && ollama.latencyMs != null && (
              <span className="text-[10px] text-good/70">{ollama.latencyMs}ms</span>
            )}
          </button>

          {helperOpen && (
            <div
              role="dialog"
              aria-label="Ollama setup helper"
              className="tl-pop absolute right-0 top-11 z-40 w-[320px] rounded-xl border border-line bg-surface-2 p-3 shadow-[0_20px_50px_-14px_rgba(0,0,0,0.85)]"
            >
              <div className="flex items-start justify-between gap-2">
                <p className="text-[12px] font-semibold text-ink">Ollama setup</p>
                <button
                  type="button"
                  onClick={() => void refreshOllama()}
                  className="text-[10.5px] text-brand-2 hover:underline"
                >
                  Recheck
                </button>
              </div>
              <p className="mt-1.5 rounded-lg border border-line bg-surface-3/50 px-2.5 py-2 text-[10.5px] leading-[1.55] text-ink-3">
                <Zap size={11} className="mr-1 inline text-good" />
                Rules mode works completely offline — no model, no Ollama, no account.
              </p>
              <div className="mt-2.5 space-y-1.5 text-[11px] text-ink-2">
                <div className="flex items-center justify-between gap-2">
                  <span className="flex items-center gap-1.5">
                    <ScanText size={12} className="text-ink-3" /> Vision (OCR)
                  </span>
                  <span className={ollama.visionModels?.length ? "text-good" : "text-ink-3"}>
                    {ollama.visionModels?.length
                      ? ollama.visionModels[0]
                      : "not installed"}
                  </span>
                </div>
                <div className="flex items-center justify-between gap-2">
                  <span className="flex items-center gap-1.5">
                    <Database size={12} className="text-ink-3" /> Embedding (semantic)
                  </span>
                  <span className={ollama.embeddingModels?.length ? "text-good" : "text-ink-3"}>
                    {ollama.embeddingModels?.length
                      ? ollama.embeddingModels[0]
                      : "not installed"}
                  </span>
                </div>
              </div>
              <div className="mt-3 grid gap-1.5">
                <button
                  type="button"
                  onClick={() => copyPull("qwen2.5vl:3b")}
                  className="flex items-center justify-between rounded-lg border border-line bg-surface-3/40 px-2.5 py-2 text-left font-mono text-[10.5px] text-ink-2 hover:bg-surface-3"
                >
                  ollama pull qwen2.5vl:3b <Copy size={12} />
                </button>
                <button
                  type="button"
                  onClick={() => copyPull("nomic-embed-text")}
                  className="flex items-center justify-between rounded-lg border border-line bg-surface-3/40 px-2.5 py-2 text-left font-mono text-[10.5px] text-ink-2 hover:bg-surface-3"
                >
                  ollama pull nomic-embed-text <Copy size={12} />
                </button>
              </div>
              {!ollama.connected && (
                <a
                  href="https://ollama.com/download"
                  target="_blank"
                  rel="noreferrer"
                  className="mt-2.5 flex items-center gap-1.5 text-[10.5px] text-brand-2 hover:underline"
                >
                  Install Ollama <ExternalLink size={11} />
                </a>
              )}
            </div>
          )}
        </div>

        <div className="h-5 w-px bg-line" />

        <div className="relative" ref={menuRef}>
          <button
            type="button"
            onClick={() => setModelMenuOpen((open) => !open)}
            aria-expanded={modelMenuOpen}
            aria-haspopup="listbox"
            className="tl-control flex h-9 min-w-[148px] items-center justify-between gap-2 px-3 text-[12px] font-medium text-ink"
          >
            <span className="flex items-center gap-2">
              <span className="h-1.5 w-1.5 rounded-full bg-brand-2" />
              {ollama.activeModel}
            </span>
            <ChevronDown
              size={14}
              className={`text-ink-3 transition-transform duration-200 ${
                modelMenuOpen ? "rotate-180" : ""
              }`}
            />
          </button>

          {modelMenuOpen && (
            <div
              role="listbox"
              aria-label="Select Ollama model"
              className="tl-pop absolute right-0 top-11 z-40 w-[188px] rounded-xl border border-line bg-surface-2 p-1.5 shadow-[0_20px_50px_-14px_rgba(0,0,0,0.85)]"
            >
              <p className="px-2.5 pb-1.5 pt-1 text-[10px] font-semibold uppercase tracking-[0.12em] text-ink-3">
                Local models
              </p>
              {ollama.availableModels.map((model) => {
                const active = model === ollama.activeModel;
                return (
                  <button
                    key={model}
                    type="button"
                    role="option"
                    aria-selected={active}
                    onClick={() => {
                      setActiveModel(model);
                      setModelMenuOpen(false);
                    }}
                    className={`flex w-full items-center justify-between rounded-lg px-2.5 py-2 text-left text-[12px] transition-colors ${
                      active
                        ? "bg-brand-dim text-brand-2"
                        : "text-ink-2 hover:bg-surface-3 hover:text-ink"
                    }`}
                  >
                    {model}
                    {active && <Check size={14} />}
                  </button>
                );
              })}
            </div>
          )}
        </div>

        <div
          className="grid h-9 w-9 place-items-center rounded-lg border border-line bg-surface-2 text-good"
          title={
            isNative
              ? "Native mode — real files, local SQLite history"
              : "Browser preview — sample data, no file operations"
          }
        >
          <ShieldCheck size={16} />
        </div>
      </div>
    </header>
  );
}
