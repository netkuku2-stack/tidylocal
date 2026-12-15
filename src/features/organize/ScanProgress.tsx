import { Cpu, ScanSearch } from "lucide-react";
import { useApp } from "@/store/AppStore";

export function ScanProgress() {
  const { scanProgress, scanStage, settings, ollama, isNative } = useApp();

  const engine =
    settings.analysisMode === "cloud"
      ? settings.cloudModel
      : settings.analysisMode === "rules"
        ? "rule engine"
        : ollama.activeModel;

  return (
    <div className="tl-card tl-enter p-5">
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-2.5">
          <div className="grid h-8 w-8 place-items-center rounded-lg bg-brand-dim text-brand-2">
            <ScanSearch size={16} />
          </div>
          <div>
            <p className="text-[13px] font-semibold text-ink">Analyzing with {engine}</p>
            <p className="text-[11px] text-ink-3">{scanStage || "Preparing…"}</p>
          </div>
        </div>
        <span className="text-[16px] font-semibold tabular-nums text-brand-2">
          {scanProgress}%
        </span>
      </div>

      <div className="tl-shimmer mt-4 h-1.5 w-full overflow-hidden rounded-full bg-surface-3">
        <div
          className="h-full rounded-full bg-gradient-to-r from-brand to-brand-2 transition-[width] duration-150 ease-linear"
          style={{ width: `${scanProgress}%` }}
        />
      </div>

      <div className="mt-3 flex items-center gap-1.5 text-[10px] text-ink-3">
        <Cpu size={11} />
        {isNative
          ? "Rust backend · extraction and history stay on this device"
          : "Browser preview · sample data, no file operations"}
      </div>
    </div>
  );
}
