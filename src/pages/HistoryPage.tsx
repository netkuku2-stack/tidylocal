import { useEffect, useMemo, useState } from "react";
import { createPortal } from "react-dom";
import {
  CheckCircle2,
  ChevronDown,
  Clock3,
  Folder,
  History,
  RotateCcw,
  Search,
  Sparkles,
  Trash2,
  Undo2,
  X,
  Zap,
} from "lucide-react";
import { Badge } from "@/components/ui/Badge";
import { Button } from "@/components/ui/Button";
import { formatDateTime } from "@/lib/format";
import { useApp } from "@/store/AppStore";
import type { HistoryBatch } from "@/types";

type HistoryFilter = "all" | "applied" | "rolled-back" | "watch";

const PAGE_SIZE = 20;

function isWatchBatch(batch: HistoryBatch): boolean {
  return batch.id.startsWith("watch-");
}

function isAppliedStatus(batch: HistoryBatch): boolean {
  return batch.status === "applied" || batch.status === "partial";
}

export function HistoryPage() {
  const { history, undoBatch, clearHistory } = useApp();
  const [expanded, setExpanded] = useState<string | null>(history[0]?.id ?? null);
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<HistoryFilter>("all");
  const [visibleCount, setVisibleCount] = useState(PAGE_SIZE);
  const [confirmClear, setConfirmClear] = useState(false);
  const [clearing, setClearing] = useState(false);

  useEffect(() => {
    setVisibleCount(PAGE_SIZE);
  }, [query, filter]);

  const totalFiles = history.reduce((sum, batch) => sum + batch.filesChanged, 0);
  const rolledBack = history.filter((batch) => batch.status === "rolled-back").length;

  const counts = useMemo(
    () => ({
      all: history.length,
      applied: history.filter(isAppliedStatus).length,
      rolledBack: history.filter((batch) => batch.status === "rolled-back").length,
      watch: history.filter((batch) => isWatchBatch(batch) && isAppliedStatus(batch)).length,
    }),
    [history],
  );

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return history.filter((batch) => {
      const matchesFilter =
        filter === "all"
          ? true
          : filter === "applied"
            ? isAppliedStatus(batch)
            : filter === "rolled-back"
              ? batch.status === "rolled-back"
              : isWatchBatch(batch) && isAppliedStatus(batch);
      if (!matchesFilter) return false;
      if (!needle) return true;
      if (
        batch.id.toLowerCase().includes(needle) ||
        batch.sourceFolder.toLowerCase().includes(needle) ||
        batch.model.toLowerCase().includes(needle)
      ) {
        return true;
      }
      return batch.entries.some(
        (entry) =>
          entry.originalName.toLowerCase().includes(needle) ||
          entry.originalPath.toLowerCase().includes(needle) ||
          entry.suggestedName.toLowerCase().includes(needle) ||
          entry.targetFolder.toLowerCase().includes(needle),
      );
    });
  }, [history, filter, query]);

  const visible = filtered.slice(0, visibleCount);
  const remaining = filtered.length - visible.length;

  const handleClear = async () => {
    setClearing(true);
    try {
      await clearHistory();
      setConfirmClear(false);
      setExpanded(null);
    } finally {
      setClearing(false);
    }
  };

  const filterPills: { id: HistoryFilter; label: string; count: number }[] = [
    { id: "all", label: "All", count: counts.all },
    { id: "applied", label: "Applied", count: counts.applied },
    { id: "rolled-back", label: "Rolled back", count: counts.rolledBack },
    { id: "watch", label: "Watch auto-moves", count: counts.watch },
  ];

  return (
    <div className="tl-scroll flex-1 overflow-y-auto px-7 py-6">
      <div className="mx-auto flex max-w-[1100px] flex-col gap-5">
        <div className="grid gap-3 sm:grid-cols-3">
          {[
            { icon: History, label: "Batches", value: history.length, tone: "text-brand-2 bg-brand-dim" },
            { icon: Sparkles, label: "Files organized", value: totalFiles, tone: "text-good bg-good-dim" },
            { icon: Undo2, label: "Rolled back", value: rolledBack, tone: "text-warn bg-warn-dim" },
          ].map((stat) => {
            const Icon = stat.icon;
            return (
              <div key={stat.label} className="tl-card flex items-center gap-3 px-4 py-3.5">
                <div className={`grid h-9 w-9 place-items-center rounded-lg ${stat.tone}`}>
                  <Icon size={17} strokeWidth={1.9} />
                </div>
                <div>
                  <p className="text-[18px] font-semibold leading-5 text-ink tabular-nums">
                    {stat.value}
                  </p>
                  <p className="text-[11px] text-ink-3">{stat.label}</p>
                </div>
              </div>
            );
          })}
        </div>

        <section>
          <div className="mb-3 flex flex-wrap items-end justify-between gap-3">
            <div>
              <h2 className="text-[13px] font-semibold text-ink">Recent batches</h2>
              <p className="mt-0.5 text-[11px] text-ink-3">
                Each batch is fully reversible from this screen.
              </p>
            </div>
            <Button
              size="sm"
              variant="danger"
              onClick={() => setConfirmClear(true)}
              disabled={history.length === 0}
              icon={<Trash2 size={13} />}
              title={
                history.length === 0
                  ? "History is already empty"
                  : "Delete history records from SQLite without touching files on disk"
              }
            >
              Clear history logs
            </Button>
          </div>

          {history.length > 0 && (
            <div className="mb-4 flex flex-wrap items-center gap-2.5">
              <div className="relative min-w-[220px] flex-1 sm:max-w-[320px]">
                <Search
                  size={13}
                  className="pointer-events-none absolute left-3 top-1/2 -translate-y-1/2 text-ink-3"
                />
                <input
                  value={query}
                  onChange={(event) => setQuery(event.target.value)}
                  placeholder="Search filename, folder, or batch ID…"
                  spellCheck={false}
                  aria-label="Search history"
                  className="tl-control h-9 w-full pl-8 pr-8 text-[12px] text-ink outline-none placeholder:text-ink-3"
                />
                {query && (
                  <button
                    type="button"
                    aria-label="Clear search"
                    onClick={() => setQuery("")}
                    className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-1 text-ink-3 transition-colors hover:bg-surface-3 hover:text-ink"
                  >
                    <X size={12} />
                  </button>
                )}
              </div>

              <div
                role="group"
                aria-label="Filter history by status"
                className="flex flex-wrap items-center gap-0.5 rounded-lg border border-line bg-surface-2 p-0.5"
              >
                {filterPills.map((pill) => {
                  const active = filter === pill.id;
                  return (
                    <button
                      key={pill.id}
                      type="button"
                      onClick={() => setFilter(pill.id)}
                      aria-pressed={active}
                      className={`flex items-center gap-1.5 rounded-md px-2.5 py-1.5 text-[11px] font-medium transition-colors ${
                        active
                          ? "bg-surface-3 text-ink"
                          : "text-ink-3 hover:text-ink-2"
                      }`}
                    >
                      {pill.label}
                      <span className="tabular-nums opacity-60">{pill.count}</span>
                    </button>
                  );
                })}
              </div>
            </div>
          )}

          <div className="flex flex-col gap-3">
            {history.length === 0 && (
              <div className="tl-card flex flex-col items-center justify-center gap-2 px-6 py-14 text-center">
                <History size={20} className="text-ink-3" />
                <p className="text-[12.5px] font-medium text-ink-2">No history yet</p>
                <p className="text-[11px] text-ink-3">
                  Applied batches appear here with one-click undo.
                </p>
              </div>
            )}

            {history.length > 0 && filtered.length === 0 && (
              <div className="tl-card flex flex-col items-center justify-center gap-2.5 px-6 py-12 text-center">
                <Search size={20} className="text-ink-3" />
                <p className="text-[12.5px] font-medium text-ink-2">
                  No batches match your filters
                </p>
                <p className="text-[11px] text-ink-3">
                  Try a different filename, folder, or status filter.
                </p>
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => {
                    setQuery("");
                    setFilter("all");
                  }}
                >
                  Reset filters
                </Button>
              </div>
            )}

            {visible.map((batch) => {
              const isExpanded = expanded === batch.id;
              const isRolledBack = batch.status === "rolled-back";
              const canUndo = batch.status === "applied" || batch.status === "partial";
              const watch = isWatchBatch(batch);
              const statusLabel =
                batch.status === "rolled-back"
                  ? "Rolled back"
                  : batch.status === "partial"
                    ? "Partially applied"
                    : batch.status === "pending"
                      ? "Pending recovery"
                      : batch.status === "failed"
                        ? "Failed"
                        : "Applied";
              const hiddenEntries = Math.max(batch.entries.length - 8, 0);
              return (
                <div key={batch.id} className="tl-card overflow-hidden">
                  <button
                    type="button"
                    onClick={() => setExpanded(isExpanded ? null : batch.id)}
                    className="flex w-full items-center justify-between gap-4 px-4 py-4 text-left transition-colors hover:bg-surface-2/40"
                  >
                    <div className="flex min-w-0 items-center gap-3.5">
                      <div
                        className={`grid h-9 w-9 shrink-0 place-items-center rounded-lg ${
                          isRolledBack
                            ? "bg-warn-dim text-warn"
                            : watch
                              ? "bg-brand-dim text-brand-2"
                              : "bg-good-dim text-good"
                        }`}
                      >
                        {isRolledBack ? (
                          <Undo2 size={16} />
                        ) : watch ? (
                          <Zap size={16} />
                        ) : (
                          <CheckCircle2 size={16} />
                        )}
                      </div>
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="font-mono text-[12px] font-medium text-ink">
                            {batch.id}
                          </span>
                          <Badge tone={isRolledBack || !canUndo ? "warn" : "good"}>
                            {statusLabel}
                          </Badge>
                          {watch && (
                            <Badge tone="brand" icon={<Zap size={9} />} title="Grouped Watch Mode auto-moves from one folder within a 5-minute window">
                              Watch session
                            </Badge>
                          )}
                        </div>
                        <p className="mt-1 flex items-center gap-1.5 truncate font-mono text-[10.5px] text-ink-3">
                          <Folder size={11} className="shrink-0" />
                          {batch.sourceFolder}
                        </p>
                      </div>
                    </div>

                    <div className="flex shrink-0 items-center gap-5">
                      <div className="hidden text-right sm:block">
                        <p className="text-[12px] font-semibold text-ink tabular-nums">
                          {batch.filesChanged} file{batch.filesChanged === 1 ? "" : "s"}
                        </p>
                        <p className="mt-0.5 flex items-center justify-end gap-1 text-[10px] text-ink-3">
                          <Clock3 size={10} />
                          {formatDateTime(batch.createdAt)}
                        </p>
                      </div>
                      <ChevronDown
                        size={15}
                        className={`text-ink-3 transition-transform duration-200 ${
                          isExpanded ? "rotate-180" : ""
                        }`}
                      />
                    </div>
                  </button>

                  {isExpanded && (
                    <div className="tl-enter border-t border-line-soft px-4 py-4">
                      <div className="mb-3 flex items-center justify-between gap-3">
                        <p className="text-[11px] font-semibold uppercase tracking-[0.08em] text-ink-3">
                          {batch.filesChanged} change{batch.filesChanged === 1 ? "" : "s"} · {batch.model}
                        </p>
                        <Button
                          size="sm"
                          variant={canUndo ? "danger" : "secondary"}
                          disabled={!canUndo}
                          onClick={() => void undoBatch(batch.id)}
                          icon={<RotateCcw size={13} />}
                        >
                          {isRolledBack
                            ? "Already rolled back"
                            : canUndo
                              ? "Undo this batch"
                              : "Not undoable"}
                        </Button>
                      </div>

                      <div className="overflow-hidden rounded-lg border border-line-soft">
                        {batch.entries.slice(0, 8).map((entry) => (
                          <div
                            key={entry.id}
                            className="flex flex-wrap items-center gap-x-3 gap-y-1 border-b border-line-soft bg-surface-2/40 px-3 py-2 last:border-b-0"
                          >
                            <span className="text-[11.5px] text-ink-3 line-through decoration-ink-3/50">
                              {entry.originalName}
                            </span>
                            <span className="text-[11px] text-ink-3">→</span>
                            <span className="text-[11.5px] text-ink">{entry.suggestedName}</span>
                            <span className="ml-auto font-mono text-[10px] text-ink-3">
                              {entry.targetFolder || "Same folder"}
                            </span>
                          </div>
                        ))}
                        {hiddenEntries > 0 && (
                          <p className="border-t border-line-soft bg-surface-2/30 px-3 py-2 text-[10.5px] text-ink-3">
                            … and {hiddenEntries} more file{hiddenEntries === 1 ? "" : "s"} in this session
                          </p>
                        )}
                      </div>
                    </div>
                  )}
                </div>
              );
            })}
          </div>

          {filtered.length > PAGE_SIZE && (
            <div className="mt-4 flex flex-col items-center gap-1.5">
              {remaining > 0 ? (
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => setVisibleCount((count) => count + PAGE_SIZE)}
                >
                  Load more ({remaining} remaining)
                </Button>
              ) : (
                <p className="text-[10.5px] text-ink-3">
                  All {filtered.length} batches shown
                </p>
              )}
              <p className="text-[10px] text-ink-3">
                Showing {visible.length} of {filtered.length} matching batches
              </p>
            </div>
          )}
        </section>
      </div>

      {confirmClear &&
        createPortal(
          <div className="fixed inset-0 z-50 flex items-center justify-center p-5">
            <div
              className="absolute inset-0 bg-black/50 backdrop-blur-[2px]"
              onClick={() => !clearing && setConfirmClear(false)}
              aria-hidden="true"
            />
            <div
              role="dialog"
              aria-modal="true"
              aria-label="Clear history logs"
              className="tl-card tl-enter relative z-10 w-full max-w-[440px] p-5 shadow-2xl"
            >
              <div className="flex items-start gap-3">
                <div className="grid h-9 w-9 shrink-0 place-items-center rounded-lg bg-bad-dim text-bad">
                  <Trash2 size={16} />
                </div>
                <div>
                  <h3 className="text-[14px] font-semibold text-ink">Clear history logs?</h3>
                  <p className="mt-1.5 text-[11.5px] leading-[1.6] text-ink-3">
                    This deletes all <span className="font-medium text-ink-2">{history.length} batch record{history.length === 1 ? "" : "s"}</span>{" "}
                    and their undo journal from the local SQLite database.{" "}
                    <span className="font-medium text-good">
                      Files on disk are never touched.
                    </span>{" "}
                    Once cleared, earlier batches can no longer be undone from TidyLocal.
                  </p>
                </div>
              </div>
              <div className="mt-4 flex justify-end gap-2">
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => setConfirmClear(false)}
                  disabled={clearing}
                >
                  Cancel
                </Button>
                <Button
                  size="sm"
                  variant="danger"
                  onClick={() => void handleClear()}
                  loading={clearing}
                  icon={!clearing ? <Trash2 size={13} /> : undefined}
                >
                  {clearing ? "Clearing…" : "Clear history logs"}
                </Button>
              </div>
            </div>
          </div>,
          document.body,
        )}
    </div>
  );
}
