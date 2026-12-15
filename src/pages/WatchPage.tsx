import {
  ArrowRight,
  CheckCircle2,
  Clock3,
  FileCheck2,
  Folder,
  FolderPlus,
  Info,
  Radar,
  Trash2,
  TriangleAlert,
} from "lucide-react";
import { Badge, type BadgeTone } from "@/components/ui/Badge";
import { Button } from "@/components/ui/Button";
import { Toggle } from "@/components/ui/Toggle";
import { pickDirectory } from "@/lib/tauri";
import { useApp } from "@/store/AppStore";

function eventTone(kind: string): BadgeTone {
  if (kind === "moved") return "good";
  if (kind === "error" || kind === "skipped") return "bad";
  return "neutral";
}

function formatTime(timestamp: string): string {
  const date = new Date(timestamp);
  if (Number.isNaN(date.getTime())) return timestamp;
  return date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

export function WatchPage() {
  const {
    settings,
    watching,
    watchStatus,
    watchEvents,
    setWatching,
    addWatchedFolder,
    removeWatchedFolder,
    toggleWatchedFolder,
    isNative,
    ollama,
  } = useApp();

  const folders = settings.watchedFolders;
  const activeCount = folders.filter((folder) => folder.enabled).length;
  const running = watchStatus.running;

  const addFolder = async () => {
    const picked = await pickDirectory();
    if (picked) {
      await addWatchedFolder(picked);
      return;
    }
    // Browser preview: use the sample Downloads folder from demo mode.
    if (!isNative) {
      await addWatchedFolder("C:\\Users\\Avery\\Downloads\\Messy_Downloads");
    }
  };

  return (
    <div className="tl-scroll flex-1 overflow-y-auto px-7 py-6">
      <div className="mx-auto flex max-w-[1100px] flex-col gap-5">
        <section className="tl-card p-5">
          <div className="flex flex-wrap items-center justify-between gap-4">
            <div className="flex items-center gap-3.5">
              <div className="grid h-11 w-11 place-items-center rounded-xl bg-brand-dim text-brand-2">
                <Radar size={21} strokeWidth={1.9} />
              </div>
              <div>
                <div className="flex flex-wrap items-center gap-2">
                  <h2 className="text-[14px] font-semibold text-ink">Automatic watching</h2>
                  <Badge tone={running ? "good" : "neutral"}>
                    {running ? "Active" : watching ? "Starting…" : "Paused"}
                  </Badge>
                </div>
                <p className="mt-0.5 text-[11.5px] text-ink-3">
                  New files settle for 2 seconds, then are analyzed and moved with a
                  one-click undo entry.
                </p>
              </div>
            </div>
            <Toggle
              checked={watching}
              onChange={(next) => void setWatching(next)}
              label="Toggle automatic watching"
            />
          </div>
          {!isNative && (
            <p className="mt-3 text-[10.5px] text-ink-3">
              Browser preview only — real watching runs in the packaged Tauri app.
            </p>
          )}
        </section>

        <section>
          <div className="mb-2.5 flex items-center justify-between">
            <div>
              <h2 className="text-[13px] font-semibold text-ink">Watched folders</h2>
              <p className="mt-0.5 text-[11px] text-ink-3">
                {activeCount} of {folders.length} folders active
              </p>
            </div>
            <Button size="sm" onClick={() => void addFolder()} icon={<FolderPlus size={14} />}>
              Add folder
            </Button>
          </div>

          <div className="tl-card divide-y divide-line-soft overflow-hidden">
            {folders.length === 0 ? (
              <div className="flex flex-col items-center gap-2 px-4 py-10 text-center">
                <Folder size={20} className="text-ink-3" />
                <p className="text-[12px] text-ink-2">No folders yet</p>
                <p className="text-[10.5px] text-ink-3">
                  Add a folder to start watching it automatically.
                </p>
              </div>
            ) : (
              folders.map((folder) => (
                <div
                  key={folder.id}
                  className="flex items-center justify-between gap-4 px-4 py-3.5 transition-colors hover:bg-surface-2/40"
                >
                  <div className="flex min-w-0 items-center gap-3">
                    <div className="grid h-9 w-9 shrink-0 place-items-center rounded-lg border border-line bg-surface-2 text-ink-2">
                      <Folder size={16} />
                    </div>
                    <div className="min-w-0">
                      <p className="truncate font-mono text-[11.5px] text-ink">{folder.path}</p>
                      <p className="mt-0.5 flex items-center gap-1.5 text-[10.5px] text-ink-3">
                        <Clock3 size={10} />
                        {folder.enabled ? "Watching for new files" : "Paused for this folder"}
                      </p>
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center gap-2">
                    <Toggle
                      checked={folder.enabled}
                      onChange={() => toggleWatchedFolder(folder.id)}
                      label={`Toggle watching for ${folder.path}`}
                    />
                    <button
                      type="button"
                      aria-label={`Remove ${folder.path}`}
                      onClick={() => removeWatchedFolder(folder.id)}
                      className="rounded-md p-1.5 text-ink-3 transition-colors hover:bg-bad-dim hover:text-bad"
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                </div>
              ))
            )}
          </div>
        </section>

        <div className="grid gap-5 md:grid-cols-2">
          <section>
            <div className="mb-2.5 flex items-center justify-between">
              <h2 className="text-[13px] font-semibold text-ink">Live activity</h2>
              {watchEvents.length > 0 && <Badge>{watchEvents.length} events</Badge>}
            </div>
            <div className="tl-card divide-y divide-line-soft overflow-hidden">
              {watchEvents.length === 0 ? (
                <div className="flex flex-col items-center gap-2 px-4 py-10 text-center">
                  <CheckCircle2 size={20} className="text-ink-3" />
                  <p className="text-[12px] text-ink-2">All quiet</p>
                  <p className="text-[10.5px] text-ink-3">
                    Drop a file into a watched folder to see activity here.
                  </p>
                </div>
              ) : (
                watchEvents.map((event) => (
                  <div key={event.id} className="flex items-start gap-3 px-4 py-3">
                    {event.kind === "error" ? (
                      <TriangleAlert size={14} className="mt-0.5 shrink-0 text-bad" />
                    ) : event.kind === "moved" ? (
                      <ArrowRight size={14} className="mt-0.5 shrink-0 text-good" />
                    ) : (
                      <FileCheck2 size={14} className="mt-0.5 shrink-0 text-ink-3" />
                    )}
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2">
                        <p className="truncate text-[12px] text-ink-2">{event.message}</p>
                        <Badge tone={eventTone(event.kind)}>{event.kind}</Badge>
                      </div>
                      <p className="mt-0.5 truncate font-mono text-[10px] text-ink-3">
                        {event.file ? `${event.file} · ` : ""}
                        {formatTime(event.timestamp)}
                      </p>
                    </div>
                  </div>
                ))
              )}
            </div>
          </section>

          <section>
            <h2 className="mb-2.5 text-[13px] font-semibold text-ink">How it works</h2>
            <div className="tl-card p-4">
              <div className="space-y-3.5">
                {[
                  "TidyLocal watches only the folders you choose.",
                  "A 2-second debounce waits for downloads to finish (.part, .crdownload, .tmp are ignored).",
                  `New files are analyzed silently with ${
                    settings.analysisMode === "cloud" ? settings.cloudModel : ollama.activeModel
                  } (${settings.analysisMode}).`,
                  "Every auto-move is logged in History & Undo — nothing is permanent.",
                ].map((text, index) => (
                  <div key={text} className="flex gap-3">
                    <span className="grid h-5 w-5 shrink-0 place-items-center rounded-md bg-surface-2 font-mono text-[10px] text-brand-2">
                      {index + 1}
                    </span>
                    <p className="text-[12px] leading-[1.6] text-ink-2">{text}</p>
                  </div>
                ))}
              </div>
              <div className="mt-4 flex items-start gap-2 rounded-lg border border-line bg-surface-2/60 p-3">
                <Info size={13} className="mt-0.5 shrink-0 text-good" />
                <p className="text-[10.5px] leading-[1.6] text-ink-3">
                  Turn off “Auto-apply watch moves” in Settings to receive suggestions only.
                  Alt+Shift+T focuses TidyLocal from anywhere; closing the window hides it to
                  the tray when that preference is enabled.
                </p>
              </div>
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}
