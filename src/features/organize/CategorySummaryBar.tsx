import {
  File,
  FileArchive,
  FileCode2,
  FileImage,
  FileText,
  type LucideIcon,
} from "lucide-react";
import { CATEGORY_LABEL } from "@/lib/format";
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
  const { files } = useApp();

  const counts = CATEGORIES.reduce<Record<FileCategory, number>>(
    (accumulator, category) => {
      accumulator[category] = files.filter((file) => file.category === category).length;
      return accumulator;
    },
    { pdf: 0, image: 0, document: 0, archive: 0, code: 0, other: 0 },
  );

  return (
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
  );
}
