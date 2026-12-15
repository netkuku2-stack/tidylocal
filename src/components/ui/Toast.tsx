import { CheckCircle2, Info, X } from "lucide-react";
import { useApp } from "@/store/AppStore";

export function Toast() {
  const { toast, dismissToast } = useApp();
  if (!toast) return null;

  const isSuccess = toast.tone === "success";

  return (
    <div className="pointer-events-none absolute bottom-6 left-1/2 z-50 -translate-x-1/2">
      <div
        key={toast.id}
        role="status"
        className="tl-pop pointer-events-auto flex max-w-[520px] items-center gap-3 rounded-xl border border-line bg-surface-2/95 px-4 py-3 shadow-[0_18px_50px_-12px_rgba(0,0,0,0.8)] backdrop-blur"
      >
        {isSuccess ? (
          <CheckCircle2 size={17} className="shrink-0 text-good" />
        ) : (
          <Info size={17} className="shrink-0 text-brand-2" />
        )}
        <p className="text-[13px] text-ink">{toast.message}</p>
        <button
          type="button"
          aria-label="Dismiss notification"
          onClick={dismissToast}
          className="ml-2 rounded-md p-1 text-ink-3 transition-colors hover:bg-surface-3 hover:text-ink"
        >
          <X size={14} />
        </button>
      </div>
    </div>
  );
}
