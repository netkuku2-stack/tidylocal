import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertCircle,
  ArrowUpRight,
  CheckCircle2,
  Copy,
  Database,
  Download,
  File,
  FileArchive,
  FileCode2,
  FileSpreadsheet,
  FileText,
  FolderOpen,
  Image as ImageIcon,
  Loader2,
  RefreshCw,
  ScanText,
  Search,
  Sparkles,
  Square,
  X,
} from "lucide-react";
import { Badge } from "@/components/ui/Badge";
import type { BadgeTone } from "@/components/ui/Badge";
import { Button } from "@/components/ui/Button";
import { formatBytes, formatDateTime } from "@/lib/format";
import {
  cancelOperation,
  indexFolder,
  installOllamaModel,
  onModelPullProgress,
  onOcrProgress,
  openIndexedFile,
  pickDirectory,
  remainingOcrCount,
  revealPath,
  runRemainingOcr,
  searchFiles,
} from "@/lib/tauri";
import {
  effectiveEmbeddingModel,
  effectiveVisionModel,
  classifyOllamaModel,
} from "@/store/appStoreLogic";
import { useApp } from "@/store/AppStore";
import type {
  IndexReport,
  SearchCategoryFilter,
  SearchResponse,
  SearchResultItem,
} from "@/types";

const SEMANTIC_NOTICE =
  "Keyword search active · install nomic-embed-text for semantic search";

const FILTERS: { id: SearchCategoryFilter; label: string }[] = [
  { id: "all", label: "All" },
  { id: "pdf", label: "PDFs" },
  { id: "document", label: "Docs" },
  { id: "sheet", label: "Sheets" },
  { id: "image", label: "Photos" },
];

const CATEGORY_LABELS: Record<string, string> = {
  pdf: "PDF",
  document: "Document",
  sheet: "Spreadsheet",
  image: "Photo",
  archive: "Archive",
  code: "Code",
  other: "File",
};

const CATEGORY_TONES: Record<string, string> = {
  pdf: "border-bad/25 bg-bad-dim text-bad",
  document: "border-brand/25 bg-brand-dim text-brand-2",
  sheet: "border-good/25 bg-good-dim text-good",
  image: "border-warn/25 bg-warn-dim text-warn",
  archive: "border-line bg-surface-3 text-ink-2",
  code: "border-line bg-surface-3 text-ink-2",
  other: "border-line bg-surface-3 text-ink-3",
};

function messageOf(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}

function categoryLabel(category: string): string {
  return CATEGORY_LABELS[category] ?? "File";
}

function folderOf(path: string): string {
  const index = Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/"));
  return index > 0 ? path.slice(0, index) : path;
}

function matchedByLabel(matchedBy: SearchResultItem["matchedBy"]): string {
  if (matchedBy === "hybrid") return "Keyword + semantic";
  if (matchedBy === "semantic") return "Semantic";
  return "Keyword";
}

function matchedByTone(matchedBy: SearchResultItem["matchedBy"]): BadgeTone {
  if (matchedBy === "hybrid") return "brand";
  if (matchedBy === "semantic") return "good";
  return "neutral";
}

function FileTypeIcon({ category, size = 16 }: { category: string; size?: number }) {
  switch (category) {
    case "pdf":
      return <FileText size={size} />;
    case "sheet":
      return <FileSpreadsheet size={size} />;
    case "image":
      return <ImageIcon size={size} />;
    case "code":
      return <FileCode2 size={size} />;
    case "archive":
      return <FileArchive size={size} />;
    default:
      return <File size={size} />;
  }
}

/** Renders `[[highlighted]]` markers from FTS5 snippets as real <mark> nodes. */
function HighlightedSnippet({ text }: { text: string }) {
  const segments = useMemo(() => {
    const parts: { text: string; highlight: boolean }[] = [];
    let cursor = 0;
    while (cursor < text.length) {
      const start = text.indexOf("[[", cursor);
      if (start < 0) {
        parts.push({ text: text.slice(cursor), highlight: false });
        break;
      }
      if (start > cursor) {
        parts.push({ text: text.slice(cursor, start), highlight: false });
      }
      const end = text.indexOf("]]", start + 2);
      if (end < 0) {
        parts.push({ text: text.slice(start), highlight: false });
        break;
      }
      parts.push({ text: text.slice(start + 2, end), highlight: true });
      cursor = end + 2;
    }
    return parts;
  }, [text]);

  return (
    <>
      {segments.map((part, index) =>
        part.highlight ? (
          <mark
            key={index}
            className="rounded-[3px] bg-brand/30 px-0.5 font-medium text-ink"
          >
            {part.text}
          </mark>
        ) : (
          <span key={index}>{part.text}</span>
        ),
      )}
    </>
  );
}

export function SearchPage() {
  const {
    searchQuery,
    setSearchQuery,
    ollama,
    settings,
    isNative,
    refreshOllama,
    notify,
  } = useApp();
  const [filter, setFilter] = useState<SearchCategoryFilter>("all");
  const [response, setResponse] = useState<SearchResponse | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [refreshKey, setRefreshKey] = useState(0);
  const [indexing, setIndexing] = useState(false);
  const [indexReport, setIndexReport] = useState<IndexReport | null>(null);
  const [indexError, setIndexError] = useState<string | null>(null);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [installing, setInstalling] = useState(false);
  const [installProgress, setInstallProgress] = useState<string | null>(null);
  const [ocrProgress, setOcrProgress] = useState<{ completed: number; total: number } | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  // Embedding is a dedicated capability slot. Chat/vision tags are never used
  // here, so a 501 cannot happen merely because Ollama is running.
  const embeddingModel = useMemo(() => {
    const model = effectiveEmbeddingModel(settings, ollama.availableModels);
    if (!model || !classifyOllamaModel(model).embedding) return null;
    return model;
  }, [settings.embeddingModel, ollama.availableModels]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void onModelPullProgress((progress) => {
      if (progress.model === "nomic-embed-text" && progress.status) {
        setInstallProgress(progress.status);
      }
    }).then((stop) => {
      unlisten = stop;
    });
    return () => unlisten?.();
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void onOcrProgress((event) => {
      if (event.stage === "ocr") {
        setOcrProgress({ completed: event.completed, total: event.total });
      }
    }).then((stop) => {
      unlisten = stop;
    });
    return () => unlisten?.();
  }, []);

  useEffect(() => {
    let cancelled = false;
    const delay = searchQuery.trim() ? 180 : 0;
    const timer = window.setTimeout(() => {
      setLoading(true);
      setError(null);
      void searchFiles({
        query: searchQuery,
        filter,
        limit: 30,
        embedModel: embeddingModel,
        ollamaEndpoint: settings.ollamaEndpoint,
      })
        .then((result) => {
          if (cancelled) return;
          setResponse(result);
          setSelectedId((previous) => {
            if (previous != null && result.results.some((item) => item.id === previous)) {
              return previous;
            }
            return result.results[0]?.id ?? null;
          });
        })
        .catch((searchError: unknown) => {
          if (cancelled) return;
          setError(messageOf(searchError));
        })
        .finally(() => {
          if (!cancelled) setLoading(false);
        });
    }, delay);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [searchQuery, filter, embeddingModel, settings.ollamaEndpoint, refreshKey]);

  const handleIndexFolder = useCallback(async () => {
    setIndexError(null);
    setIndexReport(null);
    setActionError(null);

    let folder: string | null = null;
    if (isNative) {
      folder = await pickDirectory();
      if (!folder) return;
    } else {
      folder = "Sample Downloads (browser preview)";
    }

    setIndexing(true);
    setOcrProgress(null);
    try {
      const report = await indexFolder(folder, {
        recursive: true,
        embedModel: embeddingModel,
        ollamaEndpoint: settings.ollamaEndpoint,
        ocrEnabled: settings.ocrEnabled,
        ocrModel: effectiveVisionModel(settings),
      });
      setIndexReport(report);
      setRefreshKey((key) => key + 1);
    } catch (indexFailure) {
      setIndexError(messageOf(indexFailure));
    } finally {
      setIndexing(false);
      setOcrProgress(null);
    }
  }, [embeddingModel, isNative, settings]);

  const handleInstallEmbedding = useCallback(async () => {
    setInstalling(true);
    setInstallProgress("Starting download…");
    try {
      await installOllamaModel(settings.ollamaEndpoint, "nomic-embed-text");
      await refreshOllama();
      setRefreshKey((key) => key + 1);
      notify("nomic-embed-text installed — semantic search is ready.");
    } catch (error) {
      setInstallProgress(messageOf(error));
    } finally {
      setInstalling(false);
    }
  }, [settings.ollamaEndpoint, refreshOllama, notify]);

  const handleCopyPull = useCallback(() => {
    void navigator.clipboard
      .writeText("ollama pull nomic-embed-text")
      .then(() => notify("Copied: ollama pull nomic-embed-text", "info"))
      .catch(() => notify("Clipboard unavailable — run ollama pull nomic-embed-text", "info"));
  }, [notify]);

  const handleStopOcr = useCallback(async () => {
    await cancelOperation();
    setOcrProgress(null);
    notify("Stopping OCR — completed pages stay in the index.", "info");
  }, [notify]);

  const handleRunRemainingOcr = useCallback(async () => {
    if (!indexReport) return;
    setActionError(null);
    setOcrProgress(null);
    setIndexing(true);
    try {
      const report = await runRemainingOcr(
        indexReport.root,
        effectiveVisionModel(settings),
        settings.ollamaEndpoint,
      );
      setIndexReport(report);
      setRefreshKey((key) => key + 1);
    } catch (error) {
      setActionError(messageOf(error));
    } finally {
      setIndexing(false);
      setOcrProgress(null);
    }
  }, [indexReport, settings]);

  useEffect(() => {
    if (!indexReport || indexReport.ocrRemaining != null) return;
    void remainingOcrCount(indexReport.root)
      .then((count) =>
        setIndexReport((previous) =>
          previous ? { ...previous, ocrRemaining: count } : previous,
        ),
      )
      .catch(() => undefined);
  }, [indexReport]);

  const handleOpen = useCallback(async (item: SearchResultItem) => {
    setActionError(null);
    try {
      await openIndexedFile(item.path);
    } catch (openError) {
      setActionError(messageOf(openError));
    }
  }, []);

  const handleReveal = useCallback(async (item: SearchResultItem) => {
    setActionError(null);
    await revealPath(item.path);
  }, []);

  const results = response?.results ?? [];
  const selected = results.find((item) => item.id === selectedId) ?? results[0] ?? null;
  const totalIndexed = response?.totalIndexed ?? 0;
  const hasQuery = searchQuery.trim().length > 0;
  const semanticReady = ollama.connected && embeddingModel != null;
  const semanticFallback =
    !embeddingModel || response?.notice === SEMANTIC_NOTICE || response?.notice?.includes("501");
  const semanticDot = hasQuery
    ? response?.semanticAvailable
      ? "bg-good"
      : "bg-ink-3"
    : semanticReady
      ? "bg-good"
      : "bg-ink-3";
  const semanticLabel = hasQuery
    ? response?.semanticAvailable
      ? `Semantic active · ${response.embeddingModel ?? embeddingModel ?? "embeddings"}`
      : SEMANTIC_NOTICE
    : semanticReady
      ? `Semantic ready · ${embeddingModel}`
      : SEMANTIC_NOTICE;

  return (
    <div className="tl-scroll flex-1 overflow-y-auto px-7 py-6">
      <div className="mx-auto flex max-w-[1100px] flex-col gap-4">
        <section className="tl-card p-4">
          <div className="flex flex-col gap-3">
            <div className="flex items-center gap-2.5 rounded-xl border border-line bg-surface-2 px-3.5 transition-colors focus-within:border-brand/60">
              <Search size={17} className="shrink-0 text-ink-3" />
              <input
                ref={inputRef}
                value={searchQuery}
                onChange={(event) => setSearchQuery(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Escape") {
                    event.preventDefault();
                    if (searchQuery) setSearchQuery("");
                    else inputRef.current?.blur();
                  }
                }}
                autoFocus
                spellCheck={false}
                placeholder="Search file names and document contents…"
                aria-label="Search indexed files"
                className="h-11 min-w-0 flex-1 bg-transparent text-[14px] text-ink outline-none placeholder:text-ink-3"
              />
              {loading && (
                <Loader2
                  size={15}
                  className="shrink-0 animate-spin text-ink-3"
                  aria-label="Searching"
                />
              )}
              {searchQuery && (
                <button
                  type="button"
                  onClick={() => {
                    setSearchQuery("");
                    inputRef.current?.focus();
                  }}
                  aria-label="Clear search"
                  className="grid h-6 w-6 shrink-0 place-items-center rounded-md text-ink-3 transition-colors hover:bg-surface-3 hover:text-ink"
                >
                  <X size={14} />
                </button>
              )}
            </div>

            <div className="flex flex-wrap items-center justify-between gap-3">
              <div
                role="group"
                aria-label="Filter results by file type"
                className="flex flex-wrap items-center gap-1.5"
              >
                {FILTERS.map((option) => {
                  const active = filter === option.id;
                  return (
                    <button
                      key={option.id}
                      type="button"
                      aria-pressed={active}
                      onClick={() => setFilter(option.id)}
                      className={`rounded-lg border px-2.5 py-1 text-[11.5px] font-medium transition-colors ${
                        active
                          ? "border-brand/40 bg-brand-dim text-brand-2"
                          : "border-line bg-surface-2 text-ink-3 hover:bg-surface-3 hover:text-ink-2"
                      }`}
                    >
                      {option.label}
                    </button>
                  );
                })}
              </div>

              <div className="flex flex-wrap items-center gap-2">
                {indexing && ocrProgress && (
                  <span className="text-[11px] font-medium text-brand-2">
                    OCR {ocrProgress.completed} / {ocrProgress.total}
                  </span>
                )}
                <Button
                  size="sm"
                  variant="secondary"
                  loading={indexing}
                  onClick={() => void handleIndexFolder()}
                  icon={<Database size={13} />}
                >
                  {indexing
                    ? ocrProgress
                      ? "Running OCR…"
                      : "Indexing folder…"
                    : "Index folder"}
                </Button>
                {indexing && ocrProgress && (
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => void handleStopOcr()}
                    icon={<Square size={12} />}
                  >
                    Stop OCR
                  </Button>
                )}
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-x-4 gap-y-1 border-t border-line-soft pt-2.5 text-[10.5px] text-ink-3">
              <span className="inline-flex items-center gap-1.5">
                <Database size={11} />
                {totalIndexed.toLocaleString()} indexed file
                {totalIndexed === 1 ? "" : "s"}
              </span>
              <span className="inline-flex items-center gap-1.5">
                <span className={`h-1.5 w-1.5 rounded-full ${semanticDot}`} />
                {semanticLabel}
              </span>
              {response && hasQuery && !loading && !error && (
                <span>
                  {response.results.length} result{response.results.length === 1 ? "" : "s"} in{" "}
                  {response.tookMs} ms
                </span>
              )}
              <span className="ml-auto hidden items-center gap-1.5 sm:inline-flex">
                <kbd className="rounded border border-line bg-surface-2 px-1 font-mono text-[9.5px]">
                  Ctrl K
                </kbd>
                search from anywhere
              </span>
            </div>
          </div>
        </section>

        {indexReport && (
          <div className="tl-enter flex items-start gap-2.5 rounded-xl border border-good/25 bg-good-dim/50 px-3.5 py-2.5 text-[11.5px] text-ink-2">
            <CheckCircle2 size={14} className="mt-0.5 shrink-0 text-good" />
            <div className="min-w-0 flex-1">
              <p className="truncate font-medium text-ink">
                Indexed {indexReport.root}
              </p>
              <p className="mt-0.5 text-[11px] text-ink-3">
                {indexReport.indexed} new · {indexReport.updated} updated ·{" "}
                {indexReport.unchanged} unchanged · {indexReport.removed} removed ·{" "}
                {indexReport.tookMs} ms
                {indexReport.embedded > 0
                  ? ` · ${indexReport.embedded} embedding${indexReport.embedded === 1 ? "" : "s"}`
                  : ""}
                {(indexReport.ocrProcessed ?? 0) > 0
                  ? ` · ${indexReport.ocrProcessed} OCR pages read`
                  : ""}
              </p>
              {indexReport.embeddingError && (
                <p className="mt-1 break-words text-[11px] text-warn">
                  Keyword index ready; embeddings skipped: {indexReport.embeddingError}
                </p>
              )}
            </div>
            <button
              type="button"
              onClick={() => setIndexReport(null)}
              aria-label="Dismiss indexing summary"
              className="grid h-6 w-6 shrink-0 place-items-center rounded-md text-ink-3 transition-colors hover:bg-surface-3 hover:text-ink"
            >
              <X size={13} />
            </button>
          </div>
        )}

        {indexReport && (indexReport.ocrRemaining ?? 0) > 0 && (
          <div className="tl-enter flex flex-wrap items-center gap-2.5 rounded-xl border border-warn/25 bg-warn-dim/40 px-3.5 py-2.5 text-[11.5px] text-ink-2">
            <ScanText size={14} className="shrink-0 text-warn" />
            <p className="min-w-0 flex-1">
              {indexReport.ocrRemaining} more page
              {indexReport.ocrRemaining === 1 ? "" : "s"} queued for OCR
            </p>
            <Button
              size="sm"
              variant="secondary"
              disabled={!effectiveVisionModel(settings).trim() || indexing}
              onClick={() => void handleRunRemainingOcr()}
              icon={<ScanText size={12} />}
            >
              Run OCR on remaining
            </Button>
          </div>
        )}

        {indexError && (
          <div className="flex items-start gap-2.5 rounded-xl border border-bad/25 bg-bad-dim/50 px-3.5 py-2.5 text-[11.5px] text-ink-2">
            <AlertCircle size={14} className="mt-0.5 shrink-0 text-bad" />
            <p className="min-w-0 flex-1 break-words">Could not index folder: {indexError}</p>
            <button
              type="button"
              onClick={() => setIndexError(null)}
              aria-label="Dismiss indexing error"
              className="grid h-6 w-6 shrink-0 place-items-center rounded-md text-ink-3 transition-colors hover:bg-surface-3 hover:text-ink"
            >
              <X size={13} />
            </button>
          </div>
        )}

        {actionError && (
          <div className="flex items-start gap-2.5 rounded-xl border border-bad/25 bg-bad-dim/50 px-3.5 py-2.5 text-[11.5px] text-ink-2">
            <AlertCircle size={14} className="mt-0.5 shrink-0 text-bad" />
            <p className="min-w-0 flex-1 break-words">{actionError}</p>
            <button
              type="button"
              onClick={() => setActionError(null)}
              aria-label="Dismiss file action error"
              className="grid h-6 w-6 shrink-0 place-items-center rounded-md text-ink-3 transition-colors hover:bg-surface-3 hover:text-ink"
            >
              <X size={13} />
            </button>
          </div>
        )}

        {semanticFallback && !error && (
          <div className="tl-enter flex flex-wrap items-center gap-2.5 rounded-xl border border-line bg-surface-2/60 px-3.5 py-2.5 text-[11.5px] text-ink-2">
            <Sparkles size={14} className="mt-0.5 shrink-0 text-ink-3" />
            <p className="min-w-0 flex-1 break-words text-[11px] leading-[1.55] text-ink-3">
              {SEMANTIC_NOTICE}
              {installProgress ? ` ${installProgress}` : ""}
            </p>
            <Button
              size="sm"
              variant="secondary"
              loading={installing}
              disabled={!isNative}
              onClick={() => void handleInstallEmbedding()}
              icon={<Download size={12} />}
            >
              Install nomic-embed-text
            </Button>
            <Button
              size="sm"
              variant="secondary"
              onClick={handleCopyPull}
              icon={<Copy size={12} />}
            >
              Copy command
            </Button>
          </div>
        )}

        {response?.notice && hasQuery && !semanticFallback && !error && (
          <div className="flex items-start gap-2.5 rounded-xl border border-line bg-surface-2/60 px-3.5 py-2.5 text-[11.5px] text-ink-2">
            <Sparkles size={14} className="mt-0.5 shrink-0 text-ink-3" />
            <p className="min-w-0 flex-1 break-words text-[11px] leading-[1.55] text-ink-3">
              {response.notice}
            </p>
          </div>
        )}

        <div aria-live="polite" className="sr-only">
          {loading
            ? "Searching indexed files"
            : hasQuery && response
              ? `${response.results.length} results for ${response.query}`
              : ""}
        </div>

        {error ? (
          <section className="tl-card flex flex-col items-center px-6 py-10 text-center">
            <div className="grid h-11 w-11 place-items-center rounded-xl border border-bad/25 bg-bad-dim text-bad">
              <AlertCircle size={19} />
            </div>
            <h2 className="mt-3 text-[13.5px] font-semibold text-ink">Search failed</h2>
            <p className="mt-1 max-w-[440px] break-words text-[11px] leading-[1.6] text-ink-3">
              {error}
            </p>
            <Button
              className="mt-4"
              size="sm"
              variant="secondary"
              icon={<RefreshCw size={13} />}
              onClick={() => setRefreshKey((key) => key + 1)}
            >
              Retry
            </Button>
          </section>
        ) : loading && !response ? (
          <div className="flex flex-col gap-2.5" aria-hidden="true">
            {[0, 1, 2].map((index) => (
              <div key={index} className="tl-card p-4">
                <div className="flex items-start gap-3">
                  <div className="h-9 w-9 animate-pulse rounded-lg bg-surface-3" />
                  <div className="flex-1 space-y-2">
                    <div className="h-3 w-1/3 animate-pulse rounded bg-surface-3" />
                    <div className="h-2.5 w-1/4 animate-pulse rounded bg-surface-2" />
                    <div className="h-2.5 w-3/4 animate-pulse rounded bg-surface-2" />
                  </div>
                </div>
              </div>
            ))}
          </div>
        ) : hasQuery && results.length > 0 ? (
          <div className="grid items-start gap-4 xl:grid-cols-[minmax(0,1fr)_320px]">
            <div
              className={`flex flex-col gap-2.5 transition-opacity ${
                loading ? "opacity-60" : "opacity-100"
              }`}
              role="region"
              aria-label="Search results"
            >
              {results.map((item) => {
                const active = selected?.id === item.id;
                const tone = CATEGORY_TONES[item.category] ?? CATEGORY_TONES.other;
                return (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => setSelectedId(item.id)}
                    aria-pressed={active}
                    className={`tl-card w-full p-3.5 text-left transition-colors ${
                      active
                        ? "border-brand/50 bg-brand-dim/30"
                        : "hover:border-line hover:bg-surface-2/50"
                    }`}
                  >
                    <div className="flex items-start gap-3">
                      <span
                        className={`mt-0.5 grid h-9 w-9 shrink-0 place-items-center rounded-lg border ${tone}`}
                      >
                        <FileTypeIcon category={item.category} />
                      </span>
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="max-w-full truncate text-[12.5px] font-medium text-ink">
                            {item.name}
                          </span>
                          <Badge tone={matchedByTone(item.matchedBy)}>
                            {matchedByLabel(item.matchedBy)}
                          </Badge>
                          {item.fromOcr && (
                            <Badge tone="neutral" icon={<ScanText size={11} />} title="Text transcribed by local OCR">
                              OCR
                            </Badge>
                          )}
                        </div>
                        <p className="mt-0.5 truncate font-mono text-[10px] text-ink-3">
                          {folderOf(item.path)}
                        </p>
                        <p className="mt-1.5 line-clamp-2 text-[11.5px] leading-[1.55] text-ink-2">
                          <HighlightedSnippet text={item.snippet} />
                        </p>
                        <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1 text-[10px] text-ink-3">
                          <span>{categoryLabel(item.category)}</span>
                          <span>{formatBytes(item.size)}</span>
                          <span>{formatDateTime(item.modifiedAt)}</span>
                          {item.semanticScore != null && (
                            <span className="text-good/80">
                              semantic {item.semanticScore.toFixed(2)}
                            </span>
                          )}
                        </div>
                      </div>
                    </div>
                  </button>
                );
              })}
            </div>

            {selected && (
              <aside className="tl-card p-4 xl:sticky xl:top-0" aria-label="File details">
                <div className="flex items-start gap-3">
                  <span
                    className={`grid h-10 w-10 shrink-0 place-items-center rounded-lg border ${
                      CATEGORY_TONES[selected.category] ?? CATEGORY_TONES.other
                    }`}
                  >
                    <FileTypeIcon category={selected.category} size={18} />
                  </span>
                  <div className="min-w-0">
                    <h2 className="break-words text-[13px] font-semibold leading-snug text-ink">
                      {selected.name}
                    </h2>
                    <p className="mt-0.5 text-[10.5px] text-ink-3">
                      {categoryLabel(selected.category)} · {formatBytes(selected.size)}
                    </p>
                  </div>
                </div>

                <div className="mt-3 flex flex-wrap gap-2">
                  <Button
                    size="sm"
                    variant="primary"
                    icon={<ArrowUpRight size={13} />}
                    onClick={() => void handleOpen(selected)}
                  >
                    Open file
                  </Button>
                  <Button
                    size="sm"
                    variant="secondary"
                    icon={<FolderOpen size={13} />}
                    onClick={() => void handleReveal(selected)}
                  >
                    Reveal in folder
                  </Button>
                </div>

                <div className="mt-4 space-y-3 border-t border-line-soft pt-3 text-[11px]">
                  <div>
                    <p className="text-[10px] font-semibold uppercase tracking-[0.1em] text-ink-3">
                      Full path
                    </p>
                    <p className="mt-1 break-all font-mono text-[10.5px] leading-[1.55] text-ink-2">
                      {selected.path}
                    </p>
                  </div>
                  <div className="grid grid-cols-2 gap-3">
                    <div>
                      <p className="text-[10px] font-semibold uppercase tracking-[0.1em] text-ink-3">
                        Modified
                      </p>
                      <p className="mt-1 text-ink-2">{formatDateTime(selected.modifiedAt)}</p>
                    </div>
                    <div>
                      <p className="text-[10px] font-semibold uppercase tracking-[0.1em] text-ink-3">
                        Matched by
                      </p>
                      <p className="mt-1 text-ink-2">{matchedByLabel(selected.matchedBy)}</p>
                    </div>
                  </div>

                  <div className="grid grid-cols-3 gap-2 rounded-lg border border-line-soft bg-surface-2/50 p-2.5 text-center">
                    <div>
                      <p className="font-mono text-[11px] text-ink">
                        {selected.keywordScore != null
                          ? selected.keywordScore.toFixed(2)
                          : "—"}
                      </p>
                      <p className="mt-0.5 text-[9.5px] uppercase tracking-[0.08em] text-ink-3">
                        BM25
                      </p>
                    </div>
                    <div>
                      <p className="font-mono text-[11px] text-ink">
                        {selected.semanticScore != null
                          ? selected.semanticScore.toFixed(2)
                          : "—"}
                      </p>
                      <p className="mt-0.5 text-[9.5px] uppercase tracking-[0.08em] text-ink-3">
                        Cosine
                      </p>
                    </div>
                    <div>
                      <p className="font-mono text-[11px] text-ink">
                        {selected.score.toFixed(4)}
                      </p>
                      <p className="mt-0.5 text-[9.5px] uppercase tracking-[0.08em] text-ink-3">
                        RRF
                      </p>
                    </div>
                  </div>

                  <div>
                    <p className="text-[10px] font-semibold uppercase tracking-[0.1em] text-ink-3">
                      Extracted text preview
                    </p>
                    <p className="tl-scroll mt-1 max-h-[150px] overflow-y-auto whitespace-pre-wrap break-words rounded-lg border border-line-soft bg-surface-2/50 p-2.5 text-[11px] leading-[1.6] text-ink-2">
                      {selected.textPreview ||
                        "No text could be extracted from this file — it is searchable by file name and path."}
                    </p>
                  </div>
                </div>
              </aside>
            )}
          </div>
        ) : hasQuery ? (
          <section className="tl-card flex flex-col items-center px-6 py-12 text-center">
            <div className="grid h-12 w-12 place-items-center rounded-xl border border-line bg-surface-2 text-ink-3">
              <Search size={21} />
            </div>
            <h2 className="mt-4 break-words text-[14px] font-semibold text-ink">
              No matches for “{searchQuery.trim()}”
            </h2>
            <p className="mt-1.5 max-w-[440px] text-[11.5px] leading-[1.6] text-ink-3">
              Try a shorter or different keyword, switch the type filter, or index another
              folder. PDFs, DOCX, XLSX, ODS and plain-text files are searched by their
              extracted contents.
            </p>
            <div className="mt-4 flex flex-wrap justify-center gap-2">
              {filter !== "all" && (
                <Button size="sm" variant="secondary" onClick={() => setFilter("all")}>
                  Clear “{FILTERS.find((option) => option.id === filter)?.label}” filter
                </Button>
              )}
              <Button
                size="sm"
                variant="secondary"
                onClick={() => {
                  setSearchQuery("");
                  inputRef.current?.focus();
                }}
              >
                Clear search
              </Button>
            </div>
          </section>
        ) : totalIndexed === 0 ? (
          <section className="tl-card flex flex-col items-center px-6 py-12 text-center">
            <div className="grid h-12 w-12 place-items-center rounded-xl border border-line bg-surface-2 text-ink-3">
              <Database size={22} />
            </div>
            <h2 className="mt-4 text-[14px] font-semibold text-ink">
              Your local search index is empty
            </h2>
            <p className="mt-1.5 max-w-[460px] text-[11.5px] leading-[1.6] text-ink-3">
              Index a folder to search file names and extracted contents across PDFs, Word
              documents, spreadsheets (XLSX/ODS), plain text and more. File metadata, text
              and optional embeddings stay in the local SQLite database on this machine.
            </p>
            <Button
              className="mt-4"
              variant="primary"
              loading={indexing}
              onClick={() => void handleIndexFolder()}
              icon={<Database size={14} />}
            >
              {indexing ? "Indexing folder…" : "Index a folder"}
            </Button>
          </section>
        ) : (
          <section className="tl-card px-6 py-10">
            <div className="mx-auto flex max-w-[600px] flex-col items-center text-center">
              <div className="grid h-12 w-12 place-items-center rounded-xl border border-line bg-surface-2 text-brand-2">
                <Sparkles size={21} />
              </div>
              <h2 className="mt-4 text-[14px] font-semibold text-ink">
                Search {totalIndexed.toLocaleString()} indexed file
                {totalIndexed === 1 ? "" : "s"}
              </h2>
              <p className="mt-1.5 text-[11.5px] leading-[1.6] text-ink-3">
                Start typing to search file names and extracted text. Results combine BM25
                keyword ranking with local semantic similarity when Ollama embeddings are
                available.
              </p>
              <div className="mt-5 grid w-full gap-2 text-left sm:grid-cols-2">
                {[
                  {
                    title: "Keyword + semantic fusion",
                    detail:
                      "FTS5 BM25 and cosine similarity are merged with Reciprocal Rank Fusion.",
                  },
                  {
                    title: "Local-only index",
                    detail:
                      "Metadata, extracted text and vectors live in your local SQLite database.",
                  },
                  {
                    title: "Type filters",
                    detail: "Narrow results to PDFs, documents, spreadsheets or photos.",
                  },
                  {
                    title: "Open & reveal",
                    detail:
                      "Open a result or jump to it in Explorer/Finder from the detail panel.",
                  },
                ].map((tip) => (
                  <div
                    key={tip.title}
                    className="rounded-lg border border-line-soft bg-surface-2/50 p-3"
                  >
                    <p className="text-[11.5px] font-medium text-ink-2">{tip.title}</p>
                    <p className="mt-0.5 text-[10.5px] leading-[1.55] text-ink-3">
                      {tip.detail}
                    </p>
                  </div>
                ))}
              </div>
            </div>
          </section>
        )}
      </div>
    </div>
  );
}
