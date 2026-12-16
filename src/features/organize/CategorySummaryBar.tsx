import {
  CheckSquare,
  Copy,
  File,
  FileArchive,
  FileCode2,
  FileImage,
  FileText,
  HardDrive,
  PencilLine,
  type LucideIcon,
} from "lucide-react";
import { Badge } from "@/components/ui/Badge";
import { formatBytes, CATEGORY_LABEL } from "@/lib/format";
import { isNoChangeRow } from "@/lib/organize";
import { useApp } from "@/store/AppStore";
import type { FileCategory } from "@/types";

const CATEGORY_META: Record<
  FileCategory,
  { icon: LucideIcon; color: string; background: string }
> = {
  pdf: { icon: FileText, color: "text-bad", background: "bg-bad-dim" },
  image: { icon: FileImage, color: "text-good", background: "bg-good-dim" },
  document: {
    icon: FileText,
    color: "text-[#62A8F5]",
    background: "bg-[#17283D]",
  },
  archive: { icon: FileArchive, color: "text-warn", background: "bg-warn-dim" },
  code: { icon: FileCode2, color: "text-brand-2", background: "bg-brand-dim" },
  other: { icon: File, color: "text-ink-2", background: "bg-surface-2" },
};

const CATEGORIES = Object.keys(CATEGORY_META) as FileCategory[];

export function CategorySummaryBar() {
  const { files, selectedIds, settings, selectedFolder } = useApp();

  const counts = CATEGORIES.reduce<Record<FileCategory, number>>(
    (accumulator, category) => {
      accumulator[category] = files.filter((file) => file.category === category).length;
      return accumulator;
    },
    { pdf: 0, image: 0, document: 0, archive: 0, code: 0, other: 0 },
  );

  const totalSize = files.reduce((sum, file) => sum + file.sizeBytes, 0);
  const selectedFiles = files.filter((file) => selectedIds.has(file.id));
  const selectedSize = selectedFiles.reduce((sum, file) => sum + file.sizeBytes, 0);
  const reclaimable = files
    .filter((file) => file.duplicateOf)
    .reduce((sum, file) => sum + file.sizeBytes, 0);
  const noChangeCount = files.filter((file) =>
    isNoChangeRow(file, selectedFolder),
  ).length;

  return (
    <div className="flex flex-col gap-3">
      <div className="tl-card flex flex-wrap items-center justify-between gap-x-4 gap-y-2 px-4 py-2.5">
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 text-[12px] text-ink-2">
          <span className="flex items-center gap-1.5">
            <HardDrive size={13} className="shrink-0 text-ink-3" />
            <span className="font-semibold text-ink tabular-nums">
              {files.length} file{files.length === 1 ? "" : "s"}
            </span>
            <span className="text-ink-3">•</span>
            <span className="tabular-nums">{formatBytes(totalSize)}</span>
          </span>

          <span className="flex items-center gap-1.5 text-ink-3">
            <CheckSquare size={12} className="shrink-0" />
            <span className="tabular-nums">
              {selectedFiles.length} selected
              {selectedFiles.length > 0 ? ` • ${formatBytes(selectedSize)}` : ""}
            </span>
          </span>

          {reclaimable > 0 && (
            <span className="flex items-center gap-1.5 rounded-md border border-warn/25 bg-warn-dim/50 px-2 py-0.5 text-[10.5px] font-medium text-warn">
              <Copy size={11} className="shrink-0" />
              Reclaimable duplicates: <span className="tabular-nums">{formatBytes(reclaimable)}</span>
            </span>
          )}

          {noChangeCount > 0 && (
            <span
              className="text-[10.5px] text-ink-3"
              title="Rows that are already at their destination are unchecked by default"
            >
              {noChangeCount} already in place
            </span>
          )}

          {settings.renameInPlace && (
            <Badge tone="neutral" icon={<PencilLine size={10} />} title="Files stay in their current folder; only names change">
              Rename in place
            </Badge>
          )}
        </div>
      </div>

      <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-6">
        {CATEGORIES.map((category) => {
          const meta = CATEGORY_META[category];
          const Icon = meta.icon;
          return (
            <div
              key={category}
              className="tl-card flex items-center gap-3 px-3.5 py-3 transition-colors duration-200 hover:bg-surface-2"
            >
              <div
                className={`grid h-9 w-9 shrink-0 place-items-center rounded-lg ${meta.background} ${meta.color}`}
              >
                <Icon size={17} strokeWidth={1.9} />
              </div>
              <div className="min-w-0">
                <p className="text-[18px] font-semibold leading-5 text-ink tabular-nums">
                  {counts[category]}
                </p>
                <p className="truncate text-[11px] text-ink-3">
                  {CATEGORY_LABEL[category]}
                </p>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
