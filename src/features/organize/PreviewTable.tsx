import { Check, Copy, Folder, ScanSearch, Sparkles } from "lucide-react";
import { Badge, type BadgeTone } from "@/components/ui/Badge";
import { confidenceTone, formatBytes, formatDate } from "@/lib/format";
import { useApp } from "@/store/AppStore";

const GRID =
  "grid grid-cols-[40px_minmax(170px,1.05fr)_minmax(170px,1.05fr)_minmax(150px,0.9fr)_minmax(230px,1.35fr)] gap-3";

export function PreviewTable() {
  const { files, selectedIds, toggleFile, allSelected, toggleAll } = useApp();

  return (
    <div className="tl-card overflow-hidden">
      <div className="tl-scroll overflow-x-auto">
        <div className="min-w-[880px]">
          <div
            className={`${GRID} items-center border-b border-line bg-surface-2/60 px-4 py-3 text-[10px] font-semibold uppercase tracking-[0.09em] text-ink-3`}
          >
            <div>
              <input
                type="checkbox"
                checked={allSelected}
                onChange={toggleAll}
                disabled={files.length === 0}
                aria-label="Select all suggestions"
                className="h-3.5 w-3.5 cursor-pointer accent-brand disabled:opacity-40"
              />
            </div>
            <div>Original name</div>
            <div>Suggested name</div>
            <div>Target folder</div>
            <div>Confidence / Reason</div>
          </div>

          {files.length === 0 ? (
            <div className="flex flex-col items-center justify-center gap-3 px-6 py-16 text-center">
              <div className="grid h-11 w-11 place-items-center rounded-xl border border-line bg-surface-2 text-ink-3">
                <ScanSearch size={20} strokeWidth={1.8} />
              </div>
              <div>
                <p className="text-[13px] font-medium text-ink-2">
                  No suggestions yet
                </p>
                <p className="mt-1 text-[12px] text-ink-3">
                  Choose a folder and run the AI scan to see a dry-run preview.
                </p>
              </div>
            </div>
          ) : (
            <div className="tl-enter">
              {files.map((file) => {
                const checked = selectedIds.has(file.id);
                const tone: BadgeTone = confidenceTone(file.confidence);
                return (
                  <div
                    key={file.id}
                    className={`${GRID} items-center border-b border-line-soft px-4 py-3 transition-colors last:border-b-0 hover:bg-surface-2/40 ${
                      checked ? "bg-brand/[0.03]" : ""
                    }`}
                  >
                    <div>
                      <input
                        type="checkbox"
                        checked={checked}
                        onChange={() => toggleFile(file.id)}
                        aria-label={`Select ${file.originalName}`}
                        className="h-3.5 w-3.5 cursor-pointer accent-brand"
                      />
                    </div>

                    <div className="min-w-0">
                      <p className="truncate text-[12.5px] font-medium text-ink">
                        {file.originalName}
                      </p>
                      <div className="mt-1 flex items-center gap-1.5">
                        <p className="truncate text-[10.5px] text-ink-3">
                          {formatBytes(file.sizeBytes)} · {formatDate(file.modifiedAt)}
                        </p>
                        {file.duplicateOf && (
                          <Badge
                            tone="warn"
                            icon={<Copy size={9} />}
                            title={`Byte-identical to ${file.duplicateOf}`}
                          >
                            Duplicate
                          </Badge>
                        )}
                      </div>
                    </div>

                    <div className="flex min-w-0 items-center gap-1.5">
                      <Sparkles size={12} className="shrink-0 text-brand-2" />
                      <p className="truncate text-[12.5px] font-medium text-ink-2">
                        {file.suggestedName}
                      </p>
                    </div>

                    <div className="min-w-0">
                      <span className="inline-flex max-w-full items-center gap-1.5 rounded-md border border-line bg-surface-2 px-2 py-1 text-[11px] text-ink-2">
                        <Folder size={11} className="shrink-0 text-ink-3" />
                        <span className="truncate">{file.targetFolder}</span>
                      </span>
                    </div>

                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <Badge tone={tone}>{file.confidence}%</Badge>
                        {file.status === "applied" && (
                          <Badge tone="brand">
                            <Check size={10} />
                            Applied
                          </Badge>
                        )}
                      </div>
                      <p
                        title={file.reason}
                        className="mt-1 truncate text-[10.5px] text-ink-3"
                      >
                        {file.reason}
                      </p>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
