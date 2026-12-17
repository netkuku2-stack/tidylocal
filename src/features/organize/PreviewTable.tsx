import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import {
  Check,
  Copy,
  Eye,
  Folder,
  FolderOpen,
  Pencil,
  ScanSearch,
  Sparkles,
  X,
} from "lucide-react";
import { Badge, type BadgeTone } from "@/components/ui/Badge";
import { CATEGORY_LABEL, confidenceTone, formatBytes, formatDate } from "@/lib/format";
import { isNoChangeRow } from "@/lib/organize";
import { revealPath } from "@/lib/tauri";
import { useApp } from "@/store/AppStore";
import type { FileAnalysisItem } from "@/types";

const GRID =
  "grid grid-cols-[40px_minmax(170px,1.05fr)_minmax(170px,1.05fr)_minmax(150px,0.9fr)_minmax(230px,1.35fr)] gap-3";

type EditField = "name" | "folder";

function formatExifDate(raw: string): string {
  const match = raw.match(/^(\d{4}):(\d{2}):(\d{2})[ T](\d{2}):(\d{2})(?::(\d{2}))?/);
  if (!match) return raw;
  const [, year, month, day, hour, minute, second] = match;
  return `${year}-${month}-${day} ${hour}:${minute}${second ? `:${second}` : ""}`;
}

export function PreviewTable() {
  const { files, selectedIds, toggleFile, allSelected, toggleAll, updateFile, selectedFolder } =
    useApp();
  const [editing, setEditing] = useState<{ id: string; field: EditField } | null>(null);
  const [draft, setDraft] = useState("");
  const [peekId, setPeekId] = useState<string | null>(null);

  const peekFile = peekId ? files.find((file) => file.id === peekId) ?? null : null;

  useEffect(() => {
    if (!peekId) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setPeekId(null);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [peekId]);

  const beginEdit = (file: FileAnalysisItem, field: EditField) => {
    if (file.status === "applied") return;
    setEditing({ id: file.id, field });
    setDraft(field === "name" ? file.suggestedName : file.targetFolder);
  };

  const commitEdit = () => {
    if (!editing) return;
    if (editing.field === "name") {
      updateFile(editing.id, { suggestedName: draft });
    } else {
      updateFile(editing.id, { targetFolder: draft });
    }
    setEditing(null);
  };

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
                const noChange =
                  isNoChangeRow(file, selectedFolder) || file.status === "unchanged";
                const folderEmpty = file.targetFolder.trim() === "";
                const canEdit = file.status !== "applied";
                const editingName = editing?.id === file.id && editing.field === "name";
                const editingFolder = editing?.id === file.id && editing.field === "folder";
                return (
                  <div
                    key={file.id}
                    className={`${GRID} group items-center border-b border-line-soft px-4 py-3 transition-colors last:border-b-0 hover:bg-surface-2/40 ${
                      checked ? "bg-brand/[0.03]" : ""
                    }`}
                  >
                    <div>
                      <input
                        type="checkbox"
                        checked={checked}
                        onChange={() => toggleFile(file.id)}
                        aria-label={`Select ${file.originalName}`}
                        title={
                          noChange
                            ? "No change — this file is already at its destination"
                            : `Select ${file.originalName}`
                        }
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
                        {!file.duplicateOf && file.similarOf && (
                          <Badge
                            tone="brand"
                            icon={<ScanSearch size={9} />}
                            title={`${file.similarKind === "image" ? "Visually" : "Textually"} similar to ${file.similarOf}`}
                          >
                            Similar
                          </Badge>
                        )}
                      </div>
                    </div>

                    <div className="min-w-0">
                      {editingName ? (
                        <input
                          autoFocus
                          value={draft}
                          onChange={(event) => setDraft(event.target.value)}
                          onBlur={commitEdit}
                          onKeyDown={(event) => {
                            if (event.key === "Enter") {
                              event.preventDefault();
                              commitEdit();
                            } else if (event.key === "Escape") {
                              event.preventDefault();
                              setEditing(null);
                            }
                          }}
                          aria-label={`Suggested name for ${file.originalName}`}
                          spellCheck={false}
                          className="tl-control h-7 w-full px-2 text-[12px] font-medium text-ink outline-none"
                        />
                      ) : (
                        <button
                          type="button"
                          disabled={!canEdit}
                          onClick={() => beginEdit(file, "name")}
                          title={canEdit ? "Click to edit the suggested name" : "Applied rows are locked"}
                          className="group/edit -mx-1.5 flex min-w-0 max-w-full items-center gap-1.5 rounded-md px-1.5 py-1 text-left transition-colors hover:bg-surface-2 disabled:cursor-default disabled:hover:bg-transparent"
                        >
                          <Sparkles size={12} className="shrink-0 text-brand-2" />
                          <span
                            className={`truncate text-[12.5px] font-medium ${
                              noChange ? "text-ink-3" : "text-ink-2"
                            }`}
                          >
                            {file.suggestedName}
                          </span>
                          {canEdit && (
                            <Pencil
                              size={10}
                              className="shrink-0 text-ink-3 opacity-0 transition-opacity group-hover/edit:opacity-100"
                            />
                          )}
                        </button>
                      )}
                    </div>

                    <div className="min-w-0">
                      {editingFolder ? (
                        <input
                          autoFocus
                          value={draft}
                          onChange={(event) => setDraft(event.target.value)}
                          onBlur={commitEdit}
                          onKeyDown={(event) => {
                            if (event.key === "Enter") {
                              event.preventDefault();
                              commitEdit();
                            } else if (event.key === "Escape") {
                              event.preventDefault();
                              setEditing(null);
                            }
                          }}
                          placeholder="Empty = same folder"
                          aria-label={`Target folder for ${file.originalName}`}
                          spellCheck={false}
                          className="tl-control h-7 w-full px-2 font-mono text-[11px] text-ink outline-none placeholder:text-ink-3"
                        />
                      ) : (
                        <button
                          type="button"
                          disabled={!canEdit}
                          onClick={() => beginEdit(file, "folder")}
                          title={
                            canEdit
                              ? folderEmpty
                                ? "Stays in its current folder — click to enter a folder"
                                : "Click to edit the target folder"
                              : "Applied rows are locked"
                          }
                          className="group/edit -mx-1 flex max-w-full items-center gap-1.5 rounded-md px-1 py-0.5 text-left transition-colors hover:bg-surface-2 disabled:cursor-default disabled:hover:bg-transparent"
                        >
                          {folderEmpty ? (
                            <Badge tone="neutral" icon={<Folder size={10} />}>
                              Same folder
                            </Badge>
                          ) : (
                            <span className="inline-flex min-w-0 max-w-full items-center gap-1.5 rounded-md border border-line bg-surface-2 px-2 py-1 text-[11px] text-ink-2">
                              <Folder size={11} className="shrink-0 text-ink-3" />
                              <span className="truncate">{file.targetFolder}</span>
                            </span>
                          )}
                          {canEdit && (
                            <Pencil
                              size={10}
                              className="shrink-0 text-ink-3 opacity-0 transition-opacity group-hover/edit:opacity-100"
                            />
                          )}
                        </button>
                      )}
                    </div>

                    <div className="min-w-0">
                      <div className="flex items-start justify-between gap-2">
                        <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                          <Badge tone={tone}>{file.confidence}%</Badge>
                          {file.status === "applied" ? (
                            <Badge tone="brand">
                              <Check size={10} />
                              Applied
                            </Badge>
                          ) : file.status === "failed" ? (
                            <Badge
                              tone="bad"
                              title={file.applyMessage ?? "The backend could not apply this row"}
                            >
                              Failed
                            </Badge>
                          ) : noChange ? (
                            <Badge
                              tone="neutral"
                              title="Folder and filename already match this file"
                            >
                              No change
                            </Badge>
                          ) : null}
                        </div>

                        <div className="flex shrink-0 items-center gap-0.5 opacity-70 transition-opacity group-hover:opacity-100">
                          <button
                            type="button"
                            title="Quick peek — preview extracted text and metadata"
                            aria-label={`Quick peek ${file.originalName}`}
                            onClick={() => setPeekId(peekId === file.id ? null : file.id)}
                            className="rounded-md p-1 text-ink-3 transition-colors hover:bg-surface-3 hover:text-ink"
                          >
                            <Eye size={13} />
                          </button>
                          <button
                            type="button"
                            title="Reveal in folder"
                            aria-label={`Reveal ${file.originalName} in folder`}
                            onClick={() => void revealPath(file.originalPath)}
                            className="rounded-md p-1 text-ink-3 transition-colors hover:bg-surface-3 hover:text-ink"
                          >
                            <FolderOpen size={13} />
                          </button>
                        </div>
                      </div>
                      <p
                        title={file.applyMessage ?? file.reason}
                        className="mt-1 truncate text-[10.5px] text-ink-3"
                      >
                        {file.status === "failed" && file.applyMessage
                          ? file.applyMessage
                          : file.reason}
                      </p>
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>

      {peekFile &&
        createPortal(
          <div className="fixed inset-0 z-40 flex items-end justify-end p-5">
            <div
              className="absolute inset-0 bg-black/40 backdrop-blur-[1px]"
              onClick={() => setPeekId(null)}
              aria-hidden="true"
            />
            <aside
              role="dialog"
              aria-label={`Quick peek: ${peekFile.originalName}`}
              className="tl-card tl-enter relative z-10 flex max-h-[76vh] w-[420px] max-w-[calc(100vw-2.5rem)] flex-col overflow-hidden shadow-2xl"
            >
              <div className="flex items-start gap-3 border-b border-line px-4 py-3.5">
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <Badge tone="neutral">{CATEGORY_LABEL[peekFile.category]}</Badge>
                    <span className="truncate text-[12.5px] font-semibold text-ink">
                      {peekFile.originalName}
                    </span>
                  </div>
                  <p className="mt-1.5 break-all font-mono text-[10px] leading-[1.5] text-ink-3">
                    {peekFile.originalPath}
                  </p>
                </div>
                <button
                  type="button"
                  aria-label="Close quick peek"
                  onClick={() => setPeekId(null)}
                  className="rounded-md p-1 text-ink-3 transition-colors hover:bg-surface-3 hover:text-ink"
                >
                  <X size={14} />
                </button>
              </div>

              <div className="tl-scroll flex-1 overflow-y-auto px-4 py-3.5">
                <div className="grid grid-cols-2 gap-x-3 gap-y-2 text-[11px]">
                  <div>
                    <p className="text-[10px] uppercase tracking-[0.08em] text-ink-3">Size</p>
                    <p className="mt-0.5 text-ink-2">{formatBytes(peekFile.sizeBytes)}</p>
                  </div>
                  <div>
                    <p className="text-[10px] uppercase tracking-[0.08em] text-ink-3">Modified</p>
                    <p className="mt-0.5 text-ink-2">{formatDate(peekFile.modifiedAt)}</p>
                  </div>
                  <div>
                    <p className="text-[10px] uppercase tracking-[0.08em] text-ink-3">Confidence</p>
                    <p className="mt-0.5 text-ink-2">{peekFile.confidence}%</p>
                  </div>
                  <div>
                    <p className="text-[10px] uppercase tracking-[0.08em] text-ink-3">Destination</p>
                    <p className="mt-0.5 truncate text-ink-2" title={`${peekFile.targetFolder || "Same folder"} / ${peekFile.suggestedName}`}>
                      {peekFile.targetFolder || "Same folder"} / {peekFile.suggestedName}
                    </p>
                  </div>
                </div>

                {peekFile.duplicateOf && (
                  <div className="mt-3 rounded-lg border border-warn/25 bg-warn-dim/40 px-3 py-2 text-[10.5px] text-warn">
                    <span className="font-medium">Duplicate copy</span> of{" "}
                    <span className="break-all font-mono">{peekFile.duplicateOf}</span>
                  </div>
                )}

                <div className="mt-3.5">
                  <p className="text-[10px] font-semibold uppercase tracking-[0.08em] text-ink-3">
                    Why this suggestion
                  </p>
                  <p className="mt-1 text-[11.5px] leading-[1.55] text-ink-2">
                    {peekFile.reason || "No explanation available."}
                  </p>
                </div>

                {(peekFile.exifCamera || peekFile.exifDate) && (
                  <div className="mt-3.5">
                    <p className="text-[10px] font-semibold uppercase tracking-[0.08em] text-ink-3">
                      EXIF metadata
                    </p>
                    <div className="mt-1.5 grid gap-1 rounded-lg border border-line bg-surface-2/50 px-3 py-2 text-[11px]">
                      {peekFile.exifCamera && (
                        <div className="flex justify-between gap-3">
                          <span className="text-ink-3">Camera</span>
                          <span className="truncate text-ink-2">{peekFile.exifCamera}</span>
                        </div>
                      )}
                      {peekFile.exifDate && (
                        <div className="flex justify-between gap-3">
                          <span className="text-ink-3">Captured</span>
                          <span className="text-ink-2">{formatExifDate(peekFile.exifDate)}</span>
                        </div>
                      )}
                    </div>
                  </div>
                )}

                <div className="mt-3.5">
                  <p className="text-[10px] font-semibold uppercase tracking-[0.08em] text-ink-3">
                    Extracted content
                  </p>
                  {peekFile.contentPreview?.trim() ? (
                    <pre className="tl-scroll mt-1.5 max-h-44 overflow-y-auto whitespace-pre-wrap break-words rounded-lg border border-line bg-surface-2/50 px-3 py-2 font-mono text-[10.5px] leading-[1.6] text-ink-2">
                      {peekFile.contentPreview.trim().slice(0, 1600)}
                    </pre>
                  ) : (
                    <p className="mt-1.5 rounded-lg border border-dashed border-line px-3 py-2.5 text-[11px] text-ink-3">
                      No text preview was extracted for this file type.
                    </p>
                  )}
                </div>
              </div>

              <div className="flex items-center justify-between gap-2 border-t border-line px-4 py-3">
                <button
                  type="button"
                  onClick={() => void revealPath(peekFile.originalPath)}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface-2 px-2.5 py-1.5 text-[11px] font-medium text-ink-2 transition-colors hover:bg-surface-3 hover:text-ink"
                >
                  <FolderOpen size={12} />
                  Reveal in folder
                </button>
                <button
                  type="button"
                  onClick={() => setPeekId(null)}
                  className="rounded-lg px-2.5 py-1.5 text-[11px] font-medium text-ink-3 transition-colors hover:bg-surface-2 hover:text-ink"
                >
                  Close
                </button>
              </div>
            </aside>
          </div>,
          document.body,
        )}
    </div>
  );
}
