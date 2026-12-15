import { useRef, useState } from "react";
import type { ChangeEvent, DragEvent, InputHTMLAttributes } from "react";
import { Check, FolderCheck, FolderOpen, LockKeyhole, X } from "lucide-react";
import { pickDirectory } from "@/lib/tauri";
import { useApp } from "@/store/AppStore";

// `webkitdirectory` is not in React's HTML attribute typings.
const directoryInputProps = {
  webkitdirectory: "",
  directory: "",
} as unknown as InputHTMLAttributes<HTMLInputElement>;

export function DropZone() {
  const { selectedFolder, setSelectedFolder } = useApp();
  const [dragging, setDragging] = useState(false);
  const inputRef = useRef<HTMLInputElement>(null);

  const handleBrowse = async () => {
    // Tauri's native dialog in the packaged app; plain <input> in browser dev.
    const picked = await pickDirectory();
    if (picked) setSelectedFolder(picked);
    else inputRef.current?.click();
  };

  const handleInputChange = (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    if (!file) return;
    const relativePath = file.webkitRelativePath || file.name;
    setSelectedFolder(relativePath.split("/")[0] || relativePath);
  };

  const handleDrop = (event: DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    setDragging(false);
    const file = event.dataTransfer.files?.[0];
    if (!file) return;
    // Step 2 will replace this with Tauri's native drag-drop path payload.
    const dropped = (file as File & { path?: string }).path ?? file.name;
    setSelectedFolder(dropped);
  };

  return (
    <div
      onDragEnter={(event) => {
        event.preventDefault();
        setDragging(true);
      }}
      onDragOver={(event) => {
        event.preventDefault();
        setDragging(true);
      }}
      onDragLeave={(event) => {
        event.preventDefault();
        if (!event.currentTarget.contains(event.relatedTarget as Node)) {
          setDragging(false);
        }
      }}
      onDrop={handleDrop}
      className={`group relative flex min-h-[184px] flex-col items-center justify-center overflow-hidden rounded-2xl border border-dashed px-6 py-7 text-center transition-all duration-300 ${
        dragging
          ? "border-brand bg-brand-dim/50 scale-[1.005]"
          : selectedFolder
            ? "border-good/30 bg-good-dim/10"
            : "border-line bg-surface/50 hover:border-brand/45 hover:bg-surface"
      }`}
    >
      {/* Ambient glow */}
      <div
        className={`pointer-events-none absolute -top-24 left-1/2 h-48 w-[420px] -translate-x-1/2 rounded-full blur-[70px] transition-opacity duration-300 ${
          dragging || selectedFolder ? "bg-brand/20 opacity-100" : "bg-brand/10 opacity-0 group-hover:opacity-100"
        }`}
      />

      <input
        ref={inputRef}
        type="file"
        className="hidden"
        onChange={handleInputChange}
        {...directoryInputProps}
      />

      {selectedFolder ? (
        <div className="tl-enter relative flex flex-col items-center gap-3">
          <div className="grid h-11 w-11 place-items-center rounded-xl border border-good/25 bg-good-dim text-good">
            <FolderCheck size={21} strokeWidth={1.9} />
          </div>
          <div>
            <p className="text-[14px] font-semibold text-ink">Folder selected</p>
            <div className="mt-1.5 inline-flex max-w-[620px] items-center gap-2 rounded-lg border border-line bg-surface-2 px-3 py-1.5">
              <FolderOpen size={13} className="shrink-0 text-ink-3" />
              <span className="truncate font-mono text-[11px] text-ink-2">
                {selectedFolder}
              </span>
              <button
                type="button"
                aria-label="Clear selected folder"
                onClick={() => setSelectedFolder(null)}
                className="ml-1 rounded p-0.5 text-ink-3 transition-colors hover:bg-surface-3 hover:text-ink"
              >
                <X size={12} />
              </button>
            </div>
          </div>
          <button
            type="button"
            onClick={handleBrowse}
            className="text-[12px] font-medium text-brand-2 transition-colors hover:text-brand"
          >
            Choose a different folder
          </button>
        </div>
      ) : (
        <div className="relative flex flex-col items-center gap-3">
          <div
            className={`grid h-11 w-11 place-items-center rounded-xl border transition-colors ${
              dragging
                ? "border-brand/40 bg-brand-dim text-brand-2"
                : "border-line bg-surface-2 text-ink-2 group-hover:text-brand-2"
            }`}
          >
            <FolderOpen size={21} strokeWidth={1.9} />
          </div>
          <div>
            <p className="text-[14px] font-semibold text-ink">
              {dragging ? "Release to select this folder" : "Drop a folder here"}
            </p>
            <p className="mt-1 text-[12px] text-ink-3">
              or{" "}
              <button
                type="button"
                onClick={handleBrowse}
                className="font-medium text-brand-2 underline decoration-brand/40 underline-offset-4 transition-colors hover:text-brand"
              >
                browse your computer
              </button>
            </p>
          </div>
          <div className="mt-1 flex items-center gap-1.5 rounded-full border border-line bg-surface-2/70 px-2.5 py-1 text-[10px] text-ink-3">
            <LockKeyhole size={11} className="text-good" />
            Local only — nothing is uploaded
            <Check size={11} className="text-good" />
          </div>
        </div>
      )}
    </div>
  );
}
