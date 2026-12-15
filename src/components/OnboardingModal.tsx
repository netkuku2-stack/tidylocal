import { useCallback, useEffect, useState } from "react";
import { downloadDir } from "@tauri-apps/api/path";
import {
  ArrowRight,
  Check,
  Cloud,
  Cpu,
  FolderSearch,
  ShieldCheck,
  Sparkles,
  X,
  Zap,
} from "lucide-react";
import { Button } from "@/components/ui/Button";
import { useApp } from "@/store/AppStore";

const TIERS = [
  {
    icon: Zap,
    name: "Rules",
    detail: "Instant categorization by filename and content keywords. Works on any PC, fully offline.",
  },
  {
    icon: Cpu,
    name: "Local AI",
    detail: "Ollama reads file contents on this machine and returns clean names and folders.",
  },
  {
    icon: Cloud,
    name: "Cloud",
    detail: "Optional OpenAI-compatible endpoint for weak hardware. Off unless you enable it.",
  },
];

export function OnboardingModal() {
  const {
    settings,
    settingsReady,
    updateSettings,
    refreshOllama,
    ollama,
    isNative,
    scanStatus,
    setSelectedFolder,
    setActivePage,
    startScan,
  } = useApp();

  const [step, setStep] = useState(0);
  const [checking, setChecking] = useState(false);
  const visible = settingsReady && !settings.hasCompletedOnboarding;

  const finish = useCallback(() => {
    updateSettings({ hasCompletedOnboarding: true });
  }, [updateSettings]);

  // Run a real Ollama health check as soon as the user reaches step 2.
  useEffect(() => {
    if (!visible || step !== 1) return;
    let active = true;
    setChecking(true);
    void refreshOllama().finally(() => {
      if (active) setChecking(false);
    });
    return () => {
      active = false;
    };
  }, [visible, step, refreshOllama]);

  useEffect(() => {
    if (!visible) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") finish();
    };
    document.addEventListener("keydown", handleKeyDown);
    return () => document.removeEventListener("keydown", handleKeyDown);
  }, [visible, finish]);

  const testScanDownloads = async () => {
    let folder: string;
    if (isNative) {
      try {
        folder = await downloadDir();
      } catch {
        folder = "";
      }
      if (!folder) return;
    } else {
      folder = "C:\\Users\\Avery\\Downloads\\Messy_Downloads";
    }
    setSelectedFolder(folder);
    setActivePage("organize");
    finish();
    await startScan(folder);
  };

  if (!visible) return null;

  return (
    <div className="fixed inset-0 z-[70] grid place-items-center bg-black/70 px-4 backdrop-blur-[4px]">
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Welcome to TidyLocal"
        className="tl-pop w-full max-w-[680px] overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_35px_100px_-25px_rgba(0,0,0,0.95)]"
      >
        <div className="flex items-center gap-3 border-b border-line-soft px-6 py-4">
          <div className="grid h-9 w-9 place-items-center rounded-xl bg-brand-dim text-brand-2">
            <Sparkles size={17} />
          </div>
          <div className="min-w-0 flex-1">
            <p className="text-[14px] font-semibold text-ink">Welcome to TidyLocal</p>
            <p className="text-[10.5px] text-ink-3">Your private, local-first file organizer</p>
          </div>
          <span className="font-mono text-[10px] text-ink-3">0{step + 1} / 02</span>
          <button
            type="button"
            aria-label="Skip onboarding"
            onClick={finish}
            className="rounded-md p-1.5 text-ink-3 transition-colors hover:bg-surface-3 hover:text-ink"
          >
            <X size={15} />
          </button>
        </div>

        {step === 0 ? (
          <div className="px-6 py-6">
            <div className="flex items-start gap-3 rounded-xl border border-good/20 bg-good-dim/30 px-4 py-3">
              <ShieldCheck size={17} className="mt-0.5 shrink-0 text-good" />
              <div>
                <p className="text-[12.5px] font-medium text-ink">
                  Your files never leave this machine by default.
                </p>
                <p className="mt-1 text-[11px] leading-[1.6] text-ink-2">
                  TidyLocal scans a folder, previews every suggested change, and only moves files
                  after you approve. Every batch is logged in a local SQLite database and can be
                  undone with one click.
                </p>
              </div>
            </div>

            <p className="mb-3 mt-6 text-[11px] font-semibold uppercase tracking-[0.12em] text-ink-3">
              Choose how suggestions are made
            </p>
            <div className="grid gap-2.5 sm:grid-cols-3">
              {TIERS.map((tier) => {
                const Icon = tier.icon;
                return (
                  <div
                    key={tier.name}
                    className="rounded-xl border border-line bg-surface-2/60 p-3.5"
                  >
                    <Icon size={16} className="text-brand-2" />
                    <p className="mt-2 text-[12.5px] font-medium text-ink">{tier.name}</p>
                    <p className="mt-1.5 text-[10.5px] leading-[1.55] text-ink-3">
                      {tier.detail}
                    </p>
                  </div>
                );
              })}
            </div>

            <div className="mt-6 flex items-center justify-between gap-3">
              <Button variant="ghost" onClick={finish}>
                Skip tour
              </Button>
              <Button variant="primary" onClick={() => setStep(1)} icon={<ArrowRight size={14} />}>
                Continue
              </Button>
            </div>
          </div>
        ) : (
          <div className="px-6 py-6">
            <p className="text-[13px] font-medium text-ink">Checking your local setup</p>
            <p className="mt-1 text-[11px] leading-[1.6] text-ink-3">
              Ollama is optional. Rules mode works without it — this check just tells us which
              models are available for Local AI.
            </p>

            <div className="mt-4 rounded-xl border border-line bg-surface-2/60 p-4">
              <div className="flex items-center justify-between gap-3">
                <div className="flex items-center gap-2.5">
                  <span
                    className={`h-2 w-2 rounded-full ${
                      ollama.connected ? "bg-good tl-breathe" : "bg-warn"
                    }`}
                  />
                  <span className="text-[12.5px] font-medium text-ink">
                    {checking
                      ? "Checking Ollama…"
                      : ollama.connected
                        ? "Ollama is running"
                        : "Ollama not detected"}
                  </span>
                </div>
                {!checking && (
                  <BadgeLike connected={ollama.connected} />
                )}
              </div>
              <p className="mt-2 truncate font-mono text-[10.5px] text-ink-3">
                {settings.ollamaEndpoint}
              </p>
              {ollama.connected && ollama.availableModels.length > 0 && (
                <div className="mt-3 flex flex-wrap gap-1.5">
                  {ollama.availableModels.map((model) => (
                    <span
                      key={model}
                      className="rounded-md border border-line bg-surface-3 px-2 py-0.5 font-mono text-[10px] text-ink-2"
                    >
                      {model}
                    </span>
                  ))}
                </div>
              )}
              {!ollama.connected && !checking && (
                <p className="mt-3 text-[10.5px] leading-[1.55] text-ink-3">
                  {ollama.error ?? "Install Ollama or keep using the instant Rules engine."}
                </p>
              )}
            </div>

            <div className="mt-5 flex flex-wrap items-center justify-between gap-3">
              <Button variant="ghost" onClick={() => setStep(0)}>
                Back
              </Button>
              <div className="flex items-center gap-2">
                <Button
                  variant="secondary"
                  onClick={finish}
                  icon={!checking ? <Check size={14} /> : undefined}
                >
                  Finish setup
                </Button>
                <Button
                  variant="primary"
                  onClick={() => void testScanDownloads()}
                  disabled={scanStatus === "scanning"}
                  loading={scanStatus === "scanning"}
                  icon={scanStatus !== "scanning" ? <FolderSearch size={14} /> : undefined}
                >
                  Test-scan Downloads
                </Button>
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

function BadgeLike({ connected }: { connected: boolean }) {
  return (
    <span
      className={`rounded-md border px-2 py-0.5 text-[10px] font-medium ${
        connected
          ? "border-good/25 bg-good-dim/50 text-good"
          : "border-warn/25 bg-warn-dim/50 text-warn"
      }`}
    >
      {connected ? "Ready" : "Optional"}
    </span>
  );
}
