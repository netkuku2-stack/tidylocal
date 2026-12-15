import type { ReactNode } from "react";

export type BadgeTone = "neutral" | "brand" | "good" | "warn" | "bad";

const tones: Record<BadgeTone, string> = {
  neutral: "bg-surface-2 text-ink-2 border-line",
  brand: "bg-brand-dim text-brand-2 border-brand/25",
  good: "bg-good-dim text-good border-good/25",
  warn: "bg-warn-dim text-warn border-warn/25",
  bad: "bg-bad-dim text-bad border-bad/25",
};

interface BadgeProps {
  tone?: BadgeTone;
  icon?: ReactNode;
  children: ReactNode;
  className?: string;
  title?: string;
}

export function Badge({
  tone = "neutral",
  icon,
  children,
  className = "",
  title,
}: BadgeProps) {
  return (
    <span
      title={title}
      className={`inline-flex items-center gap-1.5 rounded-md border px-2 py-0.5 text-[11px] font-medium leading-5 ${tones[tone]} ${className}`}
    >
      {icon}
      {children}
    </span>
  );
}
