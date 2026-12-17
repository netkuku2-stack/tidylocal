import { useEffect, useState } from "react";
import {
  Check,
  CheckCircle2,
  Copy,
  ExternalLink,
  Github,
  Linkedin,
  Mail,
  Sparkles,
} from "lucide-react";
import { Button } from "@/components/ui/Button";
import { getSystemInfo, openExternal } from "@/lib/tauri";
import { useAppVersion } from "@/lib/useAppVersion";
import { useApp } from "@/store/AppStore";
import type { SystemInfo } from "@/types";

const TIER_LABELS: Record<string, string> = {
  rules: "Rules (zero AI)",
  ollama: "Local AI (Ollama)",
  cloud: "Cloud API",
};

const LINKS = [
  {
    label: "Project on GitHub",
    url: "https://github.com/tidylocal/tidylocal",
    icon: Github,
  },
  {
    label: "Creator GitHub",
    url: "https://github.com/netkuku2-stack",
    icon: Github,
  },
  {
    label: "LinkedIn",
    url: "https://linkedin.com/in/ermiyaschane08",
    icon: Linkedin,
  },
  {
    label: "Email",
    url: "mailto:ermiyaschane@outlook.com",
    icon: Mail,
  },
];

async function copyText(text: string): Promise<void> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return;
    }
  } catch {
    // Fall through to the legacy path in webviews without clipboard permission.
  }
  const area = document.createElement("textarea");
  area.value = text;
  area.style.position = "fixed";
  area.style.opacity = "0";
  document.body.appendChild(area);
  area.select();
  try {
    document.execCommand("copy");
  } finally {
    area.remove();
  }
}

export function AboutCard() {
  const appVersion = useAppVersion();
  const { settings, ollama } = useApp();
  const [systemInfo, setSystemInfo] = useState<SystemInfo | null>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    void getSystemInfo().then(setSystemInfo);
  }, []);

  const ollamaStatus = ollama.connected
    ? `Connected (${ollama.availableModels.length} model${ollama.availableModels.length === 1 ? "" : "s"}${ollama.latencyMs ? `, ${ollama.latencyMs}ms` : ""})`
    : `Offline${ollama.error ? ` — ${ollama.error}` : ""}`;

  const summary = [
    `TidyLocal v${appVersion}`,
    `OS: ${systemInfo ? `${systemInfo.os} (${systemInfo.arch})` : "detecting…"}`,
    `Active Tier: ${TIER_LABELS[settings.analysisMode] ?? settings.analysisMode}`,
    `Ollama: ${ollamaStatus}`,
    "Created & Maintained by Ermiyas Chane (@netkuku2-stack)",
  ].join("\n");

  const handleCopy = async () => {
    await copyText(summary);
    setCopied(true);
    window.setTimeout(() => setCopied(false), 2000);
  };

  return (
    <section id="about-tidylocal" className="tl-card relative overflow-hidden p-5">
      <div className="pointer-events-none absolute -right-16 -top-16 h-44 w-44 rounded-full bg-brand/10 blur-3xl" />
      <div className="relative flex flex-wrap items-start gap-4">
        <div className="grid h-11 w-11 shrink-0 place-items-center rounded-xl bg-gradient-to-br from-brand to-[#4f46e5] shadow-[0_8px_24px_-10px_rgba(124,107,245,0.95)]">
          <Sparkles size={20} className="text-white" strokeWidth={2.1} />
        </div>
        <div className="min-w-[220px] flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-[15px] font-semibold tracking-[-0.01em] text-ink">
              About TidyLocal
            </h2>
            <span className="rounded-full border border-brand/30 bg-brand-dim/60 px-2 py-0.5 font-mono text-[10px] text-brand-2">
              v{appVersion}
            </span>
            <span className="inline-flex items-center gap-1 text-[10.5px] text-good">
              <CheckCircle2 size={11} />
              Open source · MIT
            </span>
          </div>
          <p className="mt-1.5 text-[12px] text-ink-2">
            Created &amp; Maintained by Ermiyas Chane (@netkuku2-stack)
          </p>
          <p className="mt-1 text-[11px] leading-[1.6] text-ink-3">
            Private by design: scanning, hashing, EXIF sorting and undo history
            all stay on this machine. Cloud analysis is strictly opt-in.
          </p>

          <div className="mt-4 flex flex-wrap gap-2">
            {LINKS.map((link) => {
              const Icon = link.icon;
              return (
                <button
                  key={link.url}
                  type="button"
                  onClick={() => void openExternal(link.url)}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-line bg-surface-2 px-2.5 py-1.5 text-[11px] text-ink-2 transition-colors hover:border-brand/40 hover:bg-surface-3 hover:text-ink"
                >
                  <Icon size={12} />
                  {link.label}
                  <ExternalLink size={9} className="text-ink-3" />
                </button>
              );
            })}
          </div>
        </div>

        <Button
          size="sm"
          variant="secondary"
          onClick={() => void handleCopy()}
          icon={copied ? <Check size={13} className="text-good" /> : <Copy size={13} />}
        >
          {copied ? "Copied" : "Copy System Info"}
        </Button>
      </div>

      <div className="relative mt-4 flex flex-wrap gap-x-5 gap-y-1 border-t border-line-soft pt-3 font-mono text-[10px] text-ink-3">
        <span>OS: {systemInfo?.os ?? "…"} / {systemInfo?.arch ?? "…"}</span>
        <span>Tier: {settings.analysisMode}</span>
        <span>Ollama: {ollama.connected ? "online" : "offline"}</span>
        <span>© 2026 Ermiyas Chane</span>
      </div>
    </section>
  );
}
