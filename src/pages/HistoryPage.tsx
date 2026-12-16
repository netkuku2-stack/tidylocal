import { useState } from "react";
import {
  CheckCircle2,
  ChevronDown,
  Clock3,
  Folder,
  History,
  RotateCcw,
  Sparkles,
  Undo2,
} from "lucide-react";
import { Badge } from "@/components/ui/Badge";
import { Button } from "@/components/ui/Button";
import { formatDateTime } from "@/lib/format";
import { useApp } from "@/store/AppStore";

export function HistoryPage() {
  const { history, undoBatch } = useApp();
  const [expanded, setExpanded] = useState<string | null>(history[0]?.id ?? null);

  const totalFiles = history.reduce((sum, batch) => sum + batch.filesChanged, 0);
  const rolledBack = history.filter((batch) => batch.status === "rolled-back").length;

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
          <div className="mb-2.5">
            <h2 className="text-[13px] font-semibold text-ink">Recent batches</h2>
            <p className="mt-0.5 text-[11px] text-ink-3">
              Each batch is fully reversible from this screen.
            </p>
          </div>

          <div className="flex flex-col gap-3">
            {history.map((batch) => {
              const isExpanded = expanded === batch.id;
              const isRolledBack = batch.status === "rolled-back";
              const canUndo = batch.status === "applied" || batch.status === "partial";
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
                          isRolledBack ? "bg-warn-dim text-warn" : "bg-good-dim text-good"
                        }`}
                      >
                        {isRolledBack ? <Undo2 size={16} /> : <CheckCircle2 size={16} />}
                      </div>
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="font-mono text-[12px] font-medium text-ink">
                            {batch.id}
                          </span>
                          <Badge tone={isRolledBack || !canUndo ? "warn" : "good"}>
                            {statusLabel}
                          </Badge>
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
                          {batch.filesChanged} files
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
                      <div className="mb-3 flex items-center justify-between">
                        <p className="text-[11px] font-semibold uppercase tracking-[0.08em] text-ink-3">
                          {batch.filesChanged} changes · {batch.model}
                        </p>
                        <Button
                          size="sm"
                          variant={canUndo ? "danger" : "secondary"}
                          disabled={!canUndo}
                          onClick={() => undoBatch(batch.id)}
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
                        {batch.entries.slice(0, 6).map((entry) => (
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
                              {entry.targetFolder}
                            </span>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </section>
      </div>
    </div>
  );
}
