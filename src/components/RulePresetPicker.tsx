import type { LucideIcon } from "lucide-react";
import { Camera, Check, Code2, GraduationCap, Layers3, Wallet } from "lucide-react";
import { RULE_PRESETS, activePresetId } from "@/data/rulePresets";
import { useApp } from "@/store/AppStore";

const PRESET_ICONS: Record<string, LucideIcon> = {
  student: GraduationCap,
  developer: Code2,
  finance: Wallet,
  media: Camera,
};

/** Shared by the Settings page and the Organize empty state. */
export function RulePresetPicker({ compact = false }: { compact?: boolean }) {
  const { settings, applyRulePreset } = useApp();
  const activeId = activePresetId(settings.customRules);

  return (
    <div>
      <div className="mb-3 flex items-center gap-2">
        <Layers3 size={14} className="text-brand-2" />
        <p className="text-[12px] font-medium text-ink">One-click rule presets</p>
        {!compact && (
          <span className="text-[10.5px] text-ink-3">— replace your rules with a community pack</span>
        )}
      </div>

      <div className="grid gap-2 sm:grid-cols-2">
        {RULE_PRESETS.map((preset) => {
          const Icon = PRESET_ICONS[preset.id] ?? Layers3;
          const active = activeId === preset.id;
          return (
            <button
              key={preset.id}
              type="button"
              onClick={() => applyRulePreset(preset)}
              title={preset.rules.map((rule) => rule.hint).join(" · ")}
              className={`group flex items-start gap-3 rounded-xl border p-3 text-left transition-all duration-200 ${
                active
                  ? "border-brand/50 bg-brand-dim/50"
                  : "border-line bg-surface-2/60 hover:border-brand/35 hover:bg-surface-3"
              }`}
            >
              <span
                className={`grid h-8 w-8 shrink-0 place-items-center rounded-lg border ${
                  active
                    ? "border-brand/40 bg-brand/20 text-brand-2"
                    : "border-line bg-surface-3 text-ink-2 group-hover:text-brand-2"
                }`}
              >
                <Icon size={15} />
              </span>
              <span className="min-w-0 flex-1">
                <span className="flex items-center gap-1.5">
                  <span className="truncate text-[12px] font-medium text-ink">{preset.name}</span>
                  {active && <Check size={12} className="shrink-0 text-brand-2" />}
                </span>
                <span className="mt-1 block text-[10.5px] leading-[1.5] text-ink-3">
                  {preset.description}
                </span>
                <span className="mt-1.5 block font-mono text-[9.5px] text-ink-3/80">
                  {preset.rules.length} rules
                </span>
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
}
