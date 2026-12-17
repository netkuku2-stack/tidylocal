import {
  History,
  Info,
  LayoutGrid,
  LockKeyhole,
  Radar,
  Search,
  Settings2,
  Sparkles,
} from "lucide-react";
import type { LucideIcon } from "lucide-react";
import { useAppVersion } from "@/lib/useAppVersion";
import { useApp } from "@/store/AppStore";
import type { PageId } from "@/types";

const NAV_ITEMS: { id: PageId; label: string; icon: LucideIcon }[] = [
  { id: "organize", label: "Organize", icon: LayoutGrid },
  { id: "search", label: "Search & Ask", icon: Search },
  { id: "watch", label: "Watch Mode", icon: Radar },
  { id: "history", label: "History & Undo", icon: History },
  { id: "settings", label: "Settings", icon: Settings2 },
];

export function Sidebar() {
  const appVersion = useAppVersion();
  const { activePage, setActivePage } = useApp();

  const openAbout = () => {
    setActivePage("settings");
    window.setTimeout(() => {
      document
        .getElementById("about-tidylocal")
        ?.scrollIntoView({ behavior: "smooth", block: "center" });
    }, 80);
  };

  return (
    <aside className="flex h-full w-[240px] shrink-0 flex-col border-r border-line-soft bg-[#141720]/80">
      <div className="flex h-16 items-center gap-2.5 px-5">
        <div className="grid h-8 w-8 place-items-center rounded-[10px] bg-gradient-to-br from-brand to-[#4f46e5] shadow-[0_6px_18px_-6px_rgba(124,107,245,0.95)]">
          <Sparkles size={17} className="text-white" strokeWidth={2.2} />
        </div>
        <div>
          <p className="text-[14px] font-semibold tracking-[-0.02em] text-ink">
            TidyLocal
          </p>
          <p className="text-[9px] font-semibold uppercase tracking-[0.16em] text-ink-3">
            Local AI Organizer
          </p>
        </div>
      </div>

      <div className="tl-divider mx-4" />

      <nav className="tl-scroll flex-1 overflow-y-auto px-3 py-5">
        <p className="px-3 pb-2 text-[10px] font-semibold uppercase tracking-[0.14em] text-ink-3">
          Workspace
        </p>
        <div className="space-y-1">
          {NAV_ITEMS.map((item) => {
            const active = activePage === item.id;
            const Icon = item.icon;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => setActivePage(item.id)}
                aria-current={active ? "page" : undefined}
                className={`relative flex w-full items-center gap-3 rounded-[9px] px-3 py-2.5 text-left text-[13px] font-medium transition-all duration-200 ${
                  active
                    ? "bg-brand-dim text-brand-2"
                    : "text-ink-2 hover:bg-surface-2 hover:text-ink"
                }`}
              >
                {active && (
                  <span className="absolute left-0 top-1/2 h-5 w-[2px] -translate-y-1/2 rounded-full bg-brand-2" />
                )}
                <Icon size={16} strokeWidth={active ? 2.2 : 1.8} />
                {item.label}
              </button>
            );
          })}
        </div>
      </nav>

      <div className="px-4 pb-4">
        <div className="rounded-xl border border-line bg-surface/70 p-3.5">
          <div className="flex items-center gap-2">
            <LockKeyhole size={14} className="text-good" />
            <p className="text-[12px] font-semibold text-ink">Private by design</p>
          </div>
          <p className="mt-1.5 text-[11px] leading-[1.55] text-ink-3">
            Your files never leave this device. Analysis runs locally with Ollama.
          </p>
        </div>
        <div className="mt-4 flex items-center justify-between px-1 text-[10px] text-ink-3">
          <button
            type="button"
            onClick={openAbout}
            title="About TidyLocal and creator attribution"
            className="inline-flex items-center gap-1.5 rounded px-1 py-0.5 transition-colors hover:text-ink-2"
          >
            <Info size={11} />
            v{appVersion} · About
          </button>
          <span>Open source</span>
        </div>
      </div>
    </aside>
  );
}
