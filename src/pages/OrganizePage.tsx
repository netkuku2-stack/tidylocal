import { useState } from "react";
import {
  Copy,
  FolderCheck,
  FolderTree,
  List,
  ShieldCheck,
  Sparkles,
  Square,
  Trash2,
  X,
} from "lucide-react";
import { RulePresetPicker } from "@/components/RulePresetPicker";
import { Badge } from "@/components/ui/Badge";
import { Button } from "@/components/ui/Button";
import { CategorySummaryBar } from "@/features/organize/CategorySummaryBar";
import { DropZone } from "@/features/organize/DropZone";
import { FolderTreeView } from "@/features/organize/FolderTreeView";
import { PreviewTable } from "@/features/organize/PreviewTable";
import { ScanProgress } from "@/features/organize/ScanProgress";
import { useApp } from "@/store/AppStore";

function StepLabel({ step, children }: { step: string; children: string }) {
  return (
    <div className="mb-2.5 flex items-center gap-2">
      <span className="rounded border border-line bg-surface-2 px-1.5 py-0.5 font-mono text-[10px] text-ink-3">
        {step}
      </span>
      <span className="text-[11px] font-semibold uppercase tracking-[0.1em] text-ink-3">
        {children}
      </span>
    </div>
  );
}

export function OrganizePage() {
  const {
    scanStatus,
    startScan,
    cancelOperation,
    clearWorkspace,
    applyChanges,
    files,
    selectedCount,
    selectedFolder,
    settings,
    isNative,
    duplicateCount,
    similarCount,
    trashDuplicates,
  } = useApp();

  const [previewView, setPreviewView] = useState<"table" | "tree">("table");
  const scanning = scanStatus === "scanning";
  const canApply = selectedCount > 0 && !scanning;

  return (
    <div className="tl-scroll flex-1 overflow-y-auto px-7 py-6">
      <div className="mx-auto flex max-w-[1400px] flex-col gap-6">
        <section>
          <StepLabel step="01">Target folder</StepLabel>
          <DropZone />
          {!selectedFolder && !scanning && (
            <p className="mt-2 text-[11px] text-ink-3">
              {isNative
                ? "Select a real folder to scan. Hidden and system files are skipped automatically."
                : "Browser preview — scanning uses sample data. Launch with Tauri for real file operations."}
            </p>
          )}
        </section>

        {files.length === 0 && !scanning && (
          <section className="tl-enter rounded-xl border border-line bg-surface/60 p-4">
            <RulePresetPicker compact />
            <p className="mt-3 text-[10.5px] leading-[1.55] text-ink-3">
              Presets load instantly and work with the Rules engine — no Ollama or cloud key needed.
              Fine-tune them later in Settings.
            </p>
          </section>
        )}

        {files.length > 0 && (
          <section className="tl-enter">
            <StepLabel step="02">Detected files</StepLabel>
            <CategorySummaryBar />
          </section>
        )}

        {similarCount > 0 && (
          <section className="tl-enter flex items-center gap-2.5 rounded-xl border border-brand/30 bg-brand-dim/40 px-4 py-3">
            <div className="flex items-center gap-2.5">
              <div>
                <p className="text-[12.5px] font-medium text-ink">
                  {similarCount} near-duplicate file{similarCount === 1 ? "" : "s"} found
                </p>
                <p className="mt-0.5 text-[10.5px] text-ink-3">
                  Detected with perceptual hashing (images) and SimHash (text). Nothing is moved
                  automatically — review the Similar badges and select explicitly.
                </p>
              </div>
            </div>
          </section>
        )}

        {duplicateCount > 0 && (
          <section className="tl-enter flex flex-wrap items-center justify-between gap-3 rounded-xl border border-warn/30 bg-warn-dim/40 px-4 py-3">
            <div className="flex items-center gap-2.5">
              <Copy size={16} className="shrink-0 text-warn" />
              <div>
                <p className="text-[12.5px] font-medium text-ink">
                  {duplicateCount} exact duplicate{duplicateCount === 1 ? "" : "s"} found
                </p>
                <p className="mt-0.5 text-[10.5px] text-ink-3">
                  Verified with SHA-256. The original is kept; copies go to the OS Trash.
                </p>
              </div>
            </div>
            <Button
              size="sm"
              variant="secondary"
              onClick={() => void trashDuplicates()}
              icon={<Trash2 size={13} />}
            >
              Move Duplicates to Trash
            </Button>
          </section>
        )}

        <section>
          <StepLabel step="03">Dry-run preview</StepLabel>
          <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
            <div>
              <div className="flex items-center gap-2">
                <h2 className="text-[14px] font-semibold text-ink">
                  Suggested changes
                </h2>
                {files.length > 0 && <Badge>{files.length} files</Badge>}
                <Badge tone="brand">
                  {settings.analysisMode === "rules"
                    ? "Rules engine"
                    : settings.analysisMode === "cloud"
                      ? "Cloud API"
                      : "Local AI"}
                </Badge>
              </div>
              <p className="mt-0.5 text-[11.5px] text-ink-3">
                Review every change. Nothing moves until you click Apply.
              </p>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <div
                role="group"
                aria-label="Preview view"
                className="flex items-center rounded-lg border border-line bg-surface-2 p-0.5"
              >
                <button
                  type="button"
                  onClick={() => setPreviewView("table")}
                  aria-pressed={previewView === "table"}
                  className={`flex items-center gap-1.5 rounded-md px-2.5 py-1.5 text-[11px] font-medium transition-colors ${
                    previewView === "table"
                      ? "bg-surface-3 text-ink"
                      : "text-ink-3 hover:text-ink-2"
                  }`}
                >
                  <List size={12} />
                  Table View
                </button>
                <button
                  type="button"
                  onClick={() => setPreviewView("tree")}
                  aria-pressed={previewView === "tree"}
                  className={`flex items-center gap-1.5 rounded-md px-2.5 py-1.5 text-[11px] font-medium transition-colors ${
                    previewView === "tree"
                      ? "bg-surface-3 text-ink"
                      : "text-ink-3 hover:text-ink-2"
                  }`}
                >
                  <FolderTree size={12} />
                  Folder Tree View
                </button>
              </div>
              {scanning ? (
                <Button
                  variant="danger"
                  onClick={() => void cancelOperation()}
                  icon={<Square size={12} strokeWidth={3} />}
                >
                  Cancel scan
                </Button>
              ) : (
                <>
                  <Button
                    variant="secondary"
                    onClick={() => void startScan()}
                    icon={<Sparkles size={15} />}
                  >
                    Scan &amp; Analyze with AI
                  </Button>
                  {files.length > 0 && (
                    <Button
                      variant="ghost"
                      onClick={clearWorkspace}
                      icon={<X size={14} />}
                      title="Clear the workspace and return to the drop zone"
                    >
                      Clear
                    </Button>
                  )}
                </>
              )}
              <Button
                variant="primary"
                onClick={applyChanges}
                disabled={!canApply}
                icon={<FolderCheck size={15} />}
                title={
                  selectedCount === 0
                    ? "Select at least one row that will change"
                    : "Move and rename the selected files"
                }
              >
                Apply Changes
                {selectedCount > 0 ? ` (${selectedCount})` : ""}
              </Button>
            </div>
          </div>

          {scanning && (
            <div className="mb-3">
              <ScanProgress />
            </div>
          )}

          {previewView === "table" ? <PreviewTable /> : <FolderTreeView />}
        </section>

        <div className="flex items-center gap-1.5 pb-2 text-[10.5px] text-ink-3">
          <ShieldCheck size={12} className="text-good" />
          Preview mode is on. Every applied batch gets a one-click undo entry in
          History &amp; Undo.
        </div>
      </div>
    </div>
  );
}
