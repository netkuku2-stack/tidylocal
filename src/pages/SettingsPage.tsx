import { useEffect, useMemo, useRef, useState } from "react";
import type { ChangeEvent } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  Activity,
  Check,
  Cloud,
  Cpu,
  Database,
  Download,
  Plus,
  RotateCcw,
  ScanText,
  Server,
  ShieldCheck,
  SlidersHorizontal,
  Trash2,
  Upload,
  Zap,
} from "lucide-react";
import { AboutCard } from "@/components/AboutCard";
import { RecipePicker } from "@/components/RecipePicker";
import { RulePresetPicker } from "@/components/RulePresetPicker";
import { Badge } from "@/components/ui/Badge";
import { Button } from "@/components/ui/Button";
import { Toggle } from "@/components/ui/Toggle";
import { parseRulePackText } from "@/lib/rulePack";
import { exportRulePack, getDatabasePath, importRulePack } from "@/lib/tauri";
import { classifyOllamaModels, effectiveVisionModel } from "@/store/appStoreLogic";
import { useApp } from "@/store/AppStore";
import type { AnalysisMode } from "@/types";

const CUSTOM_MODEL = "__custom__";

function ModelSlotSelect({
  label,
  hint,
  value,
  options,
  onChange,
}: {
  label: string;
  hint: string;
  value: string;
  options: string[];
  onChange: (model: string) => void;
}) {
  const isCustom = value.trim() !== "" && !options.includes(value);
  const [custom, setCustom] = useState(isCustom ? value : "");
  const selected = isCustom ? CUSTOM_MODEL : value;
  return (
    <label className="block">
      <span className="mb-1.5 block text-[11px] font-medium text-ink-2">{label}</span>
      <select
        value={selected}
        onChange={(event) => {
          const next = event.target.value;
          if (next === CUSTOM_MODEL) {
            onChange(custom.trim());
          } else {
            setCustom("");
            onChange(next);
          }
        }}
        className="tl-control h-10 w-full px-2.5 text-[12px] text-ink outline-none"
      >
        <option value="">Automatic (first compatible installed model)</option>
        {options.map((model) => (
          <option key={model} value={model}>
            {model}
          </option>
        ))}
        <option value={CUSTOM_MODEL}>Custom model tag…</option>
      </select>
      {selected === CUSTOM_MODEL && (
        <input
          value={custom}
          onChange={(event) => {
            setCustom(event.target.value);
            onChange(event.target.value.trim());
          }}
          spellCheck={false}
          placeholder="your-model:tag"
          className="tl-control mt-2 h-9 w-full px-3 font-mono text-[12px] text-ink outline-none placeholder:text-ink-3"
        />
      )}
      <span className="mt-1.5 block text-[10.5px] leading-[1.5] text-ink-3">{hint}</span>
    </label>
  );
}

const MODEL_DESCRIPTIONS: Record<string, string> = {
  "llama3.2": "Best overall reasoning for file context",
  mistral: "Fast, lightweight naming and classification",
  moondream: "Vision model for screenshots and photos",
};

const MODES: { id: AnalysisMode; label: string; description: string }[] = [
  { id: "rules", label: "Rules", description: "No AI, instant. Works on any PC." },
  { id: "ollama", label: "Local AI", description: "Ollama runs fully on this machine." },
  { id: "cloud", label: "Cloud", description: "OpenAI-compatible API for weak hardware." },
];

const MODE_ICONS: Record<AnalysisMode, typeof Zap> = {
  rules: Zap,
  ollama: Cpu,
  cloud: Cloud,
};

export function SettingsPage() {
  const {
    settings,
    updateSettings,
    updateSettingsNow,
    addRule,
    toggleRule,
    removeRule,
    addImportedRules,
    notify,
    isNative,
    ollama,
    setActiveModel,
    refreshOllama,
    saveCloudApiKey,
    clearCloudApiKey,
  } = useApp();

  const [checking, setChecking] = useState(false);
  const [cloudKeyInput, setCloudKeyInput] = useState("");
  const [savingCloudKey, setSavingCloudKey] = useState(false);
  const [databasePath, setDatabasePath] = useState<string | null>(null);
  const [ruleName, setRuleName] = useState("");
  const [ruleMatch, setRuleMatch] = useState("");
  const [ruleDestination, setRuleDestination] = useState("");
  const [importing, setImporting] = useState(false);
  const [exporting, setExporting] = useState(false);
  const browserFileRef = useRef<HTMLInputElement>(null);

  const catalog = useMemo(
    () => classifyOllamaModels(ollama.availableModels),
    [ollama.availableModels],
  );
  const visionModel = effectiveVisionModel(settings);

  useEffect(() => {
    void getDatabasePath().then(setDatabasePath);
  }, []);

  const testConnection = async () => {
    setChecking(true);
    try {
      await refreshOllama();
    } finally {
      setChecking(false);
    }
  };

  const submitRule = () => {
    if (!ruleMatch.trim() || !ruleDestination.trim()) return;
    addRule({
      name: ruleName.trim() || "Untitled rule",
      enabled: true,
      match: ruleMatch.trim(),
      destination: ruleDestination.trim(),
    });
    setRuleName("");
    setRuleMatch("");
    setRuleDestination("");
  };

  const errorText = (error: unknown) =>
    error instanceof Error ? error.message : String(error);

  const handleExportRules = async () => {
    const rules = settings.customRules;
    if (rules.length === 0) {
      notify("No custom rules to export yet.", "info");
      return;
    }
    setExporting(true);
    try {
      if (isNative) {
        const target = await save({
          title: "Export TidyLocal rule pack",
          defaultPath: "tidylocal-rule-pack.json",
          filters: [{ name: "TidyLocal rule pack", extensions: ["json"] }],
        });
        if (!target) return;
        const savedPath = await exportRulePack(target, rules);
        notify(
          `Exported ${rules.length} rule${rules.length === 1 ? "" : "s"} to ${savedPath}.`,
        );
      } else {
        const blob = new Blob(
          [
            JSON.stringify(
              {
                tidylocalRulePack: 1,
                exportedAt: new Date().toISOString(),
                rules,
              },
              null,
              2,
            ),
          ],
          { type: "application/json" },
        );
        const url = URL.createObjectURL(blob);
        const link = document.createElement("a");
        link.href = url;
        link.download = "tidylocal-rule-pack.json";
        link.click();
        URL.revokeObjectURL(url);
        notify(
          `Exported ${rules.length} rule${rules.length === 1 ? "" : "s"} (browser preview download).`,
        );
      }
    } catch (error) {
      notify(`Could not export rule pack: ${errorText(error)}`, "info");
    } finally {
      setExporting(false);
    }
  };

  const handleImportRules = async () => {
    if (!isNative) {
      browserFileRef.current?.click();
      return;
    }
    try {
      const picked = await open({
        title: "Import TidyLocal rule pack",
        multiple: false,
        filters: [{ name: "TidyLocal rule pack", extensions: ["json"] }],
      });
      if (!picked || typeof picked !== "string") return;
      setImporting(true);
      const result = await importRulePack(picked);
      addImportedRules(result.rules, result.skipped);
    } catch (error) {
      notify(`Could not import rule pack: ${errorText(error)}`, "info");
    } finally {
      setImporting(false);
    }
  };

  const handleBrowserFile = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    setImporting(true);
    try {
      const result = parseRulePackText(await file.text());
      addImportedRules(result.rules, result.skipped);
    } catch (error) {
      notify(`Could not import rule pack: ${errorText(error)}`, "info");
    } finally {
      setImporting(false);
    }
  };

  return (
    <div className="tl-scroll flex-1 overflow-y-auto px-7 py-6">
      <div className="mx-auto flex max-w-[900px] flex-col gap-5">
        <section className="tl-card p-5">
          <div className="mb-4 flex items-center gap-3">
            <div className="grid h-9 w-9 place-items-center rounded-lg bg-brand-dim text-brand-2">
              <Server size={17} />
            </div>
            <div>
              <h2 className="text-[14px] font-semibold text-ink">Ollama connection</h2>
              <p className="mt-0.5 text-[11px] text-ink-3">
                TidyLocal talks to Ollama on your machine. No account, no cloud.
              </p>
            </div>
          </div>

          <label className="mb-1.5 block text-[11px] font-medium text-ink-2">
            Endpoint
          </label>
          <div className="flex flex-wrap gap-2">
            <input
              value={settings.ollamaEndpoint}
              onChange={(event) => updateSettings({ ollamaEndpoint: event.target.value })}
              spellCheck={false}
              className="tl-control h-10 min-w-[260px] flex-1 px-3 font-mono text-[12px] text-ink outline-none placeholder:text-ink-3"
              placeholder="http://127.0.0.1:11434"
            />
            <Button
              onClick={() => void testConnection()}
              loading={checking}
              icon={!checking ? <Activity size={14} /> : undefined}
            >
              Test connection
            </Button>
          </div>

          <div className="mt-3 flex flex-wrap items-center gap-2 text-[11px] text-ink-3">
            <span
              className={`h-1.5 w-1.5 rounded-full ${ollama.connected ? "bg-good" : "bg-bad"}`}
            />
            {ollama.connected
              ? `Connected · ${ollama.latencyMs ?? 0}ms · ${ollama.availableModels.length} models installed`
              : ollama.error ?? "Offline — start Ollama to enable AI analysis"}
          </div>
        </section>

        <section className="tl-card p-5">
          <div className="mb-4 flex items-center gap-3">
            <div className="grid h-9 w-9 place-items-center rounded-lg bg-brand-dim text-brand-2">
              <ScanText size={17} />
            </div>
            <div>
              <h2 className="text-[14px] font-semibold text-ink">OCR for scanned files</h2>
              <p className="mt-0.5 text-[11px] text-ink-3">
                Read text inside images and scanned PDFs with a local vision model.
              </p>
            </div>
          </div>

          <div className="flex items-center justify-between gap-4 py-3">
            <div>
              <p className="text-[12px] font-medium text-ink">Enable local OCR</p>
              <p className="mt-1 text-[11px] text-ink-3">
                Off by default. Page images go only to your Ollama endpoint.
              </p>
            </div>
            <Toggle
              checked={settings.ocrEnabled}
              onChange={(next) => {
                const selected = next && !visionModel.trim() ? (catalog.vision[0] ?? "") : visionModel;
                updateSettingsNow({
                  ocrEnabled: next,
                  visionModel: selected,
                  ocrModel: selected,
                });
              }}
              label="Toggle local OCR"
            />
          </div>

          {settings.ocrEnabled && (
            <div className="mt-2">
              <ModelSlotSelect
                label="Vision model"
                hint="Used when scanning and indexing the Search workspace. Up to 20 pages per run;
                  offline models never block the rest of the index."
                value={visionModel}
                options={catalog.vision}
                onChange={(model) =>
                  updateSettings({ visionModel: model, ocrModel: model })
                }
              />
              <p className="mt-2 text-[10.5px] leading-[1.5] text-ink-3">
                Recommended: 8GB+ RAM; on CPU-only laptops OCR runs slower — use Stop OCR anytime.
              </p>
            </div>
          )}
        </section>

        <section className="tl-card p-5">
          <div className="mb-4 flex items-center gap-3">
            <div className="grid h-9 w-9 place-items-center rounded-lg bg-good-dim text-good">
              <Zap size={17} />
            </div>
            <div>
              <h2 className="text-[14px] font-semibold text-ink">Analysis engine</h2>
              <p className="mt-0.5 text-[11px] text-ink-3">
                Pick how suggestions are generated.
              </p>
            </div>
          </div>

          <div className="grid gap-2.5 sm:grid-cols-3">
            {MODES.map((mode) => {
              const Icon = MODE_ICONS[mode.id];
              const active = settings.analysisMode === mode.id;
              return (
                <button
                  key={mode.id}
                  type="button"
                  onClick={() => updateSettings({ analysisMode: mode.id })}
                  className={`rounded-xl border p-3.5 text-left transition-all duration-200 ${
                    active
                      ? "border-brand/50 bg-brand-dim/60"
                      : "border-line bg-surface-2 hover:border-[#3b4154] hover:bg-surface-3"
                  }`}
                >
                  <div className="flex items-center justify-between">
                    <Icon size={16} className={active ? "text-brand-2" : "text-ink-3"} />
                    {active && (
                      <span className="grid h-4 w-4 place-items-center rounded-full bg-brand text-white">
                        <Check size={10} strokeWidth={3} />
                      </span>
                    )}
                  </div>
                  <p className="mt-2 text-[12px] font-medium text-ink">{mode.label}</p>
                  <p className="mt-1 text-[10.5px] leading-[1.5] text-ink-3">
                    {mode.description}
                  </p>
                </button>
              );
            })}
          </div>

          {settings.analysisMode === "cloud" && (
            <div className="tl-enter mt-4 grid gap-2 rounded-xl border border-line bg-surface-2/50 p-3.5 sm:grid-cols-2">
              <input
                value={settings.cloudEndpoint}
                onChange={(event) => updateSettings({ cloudEndpoint: event.target.value })}
                placeholder="https://api.openai.com/v1"
                className="tl-control h-9 px-3 font-mono text-[11px] outline-none placeholder:text-ink-3"
              />
              <input
                value={settings.cloudModel}
                onChange={(event) => updateSettings({ cloudModel: event.target.value })}
                placeholder="gpt-4o-mini"
                className="tl-control h-9 px-3 font-mono text-[11px] outline-none placeholder:text-ink-3"
              />
              <div className="flex flex-wrap items-center gap-2 sm:col-span-2">
                <input
                  type="password"
                  autoComplete="off"
                  value={cloudKeyInput}
                  onChange={(event) => setCloudKeyInput(event.target.value)}
                  placeholder={
                    settings.hasCloudApiKey
                      ? "Enter a new key to replace the saved one"
                      : "API key — saved in your OS keychain"
                  }
                  className="tl-control h-9 min-w-[220px] flex-1 px-3 font-mono text-[11px] outline-none placeholder:text-ink-3"
                />
                <Button
                  size="sm"
                  loading={savingCloudKey}
                  disabled={!cloudKeyInput.trim()}
                  onClick={() => {
                    const key = cloudKeyInput.trim();
                    if (!key) return;
                    setSavingCloudKey(true);
                    void saveCloudApiKey(key).finally(() => {
                      setCloudKeyInput("");
                      setSavingCloudKey(false);
                    });
                  }}
                >
                  Save key
                </Button>
                {settings.hasCloudApiKey && (
                  <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => void clearCloudApiKey()}
                  >
                    Remove key
                  </Button>
                )}
              </div>
              <p className="text-[10px] leading-[1.5] text-ink-3 sm:col-span-2">
                {settings.hasCloudApiKey
                  ? `Key stored in your OS keychain${settings.cloudApiKeyMasked ? ` (${settings.cloudApiKeyMasked})` : ""} — never written to SQLite or returned to the interface.`
                  : "No cloud key stored. Keys are kept in your OS keychain (Windows Credential Manager, macOS Keychain or Linux Secret Service), never in SQLite."}
                {" "}Cloud mode is opt-in only. File contents are sent to this endpoint when you scan — never in Rules or Local AI mode.
              </p>
            </div>
          )}
        </section>

        <section className="tl-card p-5">
          <div className="mb-4 flex items-center gap-3">
            <div className="grid h-9 w-9 place-items-center rounded-lg bg-warn-dim text-warn">
              <Cpu size={17} />
            </div>
            <div>
              <h2 className="text-[14px] font-semibold text-ink">Model routing</h2>
              <p className="mt-0.5 text-[11px] text-ink-3">
                Three independent slots, detected from Ollama. Empty slots choose automatically.
              </p>
            </div>
          </div>

          <div className="grid gap-3 sm:grid-cols-3">
            <ModelSlotSelect
              label="Text — Rename & Organize"
              hint={
                MODEL_DESCRIPTIONS[settings.textModel ?? settings.defaultModel] ??
                "Chat/completion model. Rules mode still works with no model installed."
              }
              value={settings.textModel ?? settings.defaultModel}
              options={catalog.text}
              onChange={(model) => {
                if (model.trim()) setActiveModel(model);
                else updateSettings({ textModel: "" });
              }}
            />
            <ModelSlotSelect
              label="Vision — local OCR"
              hint="Used only for scanned images and PDFs. Embedding-only models are hidden."
              value={visionModel}
              options={catalog.vision}
              onChange={(model) => updateSettings({ visionModel: model, ocrModel: model })}
            />
            <ModelSlotSelect
              label="Embedding — semantic search"
              hint="Dedicated embedding models only. Chat models are never used here."
              value={settings.embeddingModel ?? ""}
              options={catalog.embedding}
              onChange={(model) => updateSettings({ embeddingModel: model })}
            />
          </div>
        </section>

        <section className="tl-card p-5">
          <div className="mb-4 flex items-center gap-3">
            <div className="grid h-9 w-9 place-items-center rounded-lg bg-surface-2 text-ink-2">
              <SlidersHorizontal size={17} />
            </div>
            <div>
              <h2 className="text-[14px] font-semibold text-ink">Behavior</h2>
              <p className="mt-0.5 text-[11px] text-ink-3">
                Sensible defaults, all stored locally.
              </p>
            </div>
          </div>

          <div className="divide-y divide-line-soft">
            <div className="flex items-center justify-between gap-4 py-3 first:pt-0">
              <div>
                <p className="text-[12.5px] font-medium text-ink">Dry-run by default</p>
                <p className="mt-0.5 text-[11px] text-ink-3">
                  Always show a preview before any file is moved.
                </p>
              </div>
              <Toggle
                checked={settings.dryRunByDefault}
                onChange={(next) => updateSettings({ dryRunByDefault: next })}
                label="Toggle dry-run by default"
              />
            </div>
            <div className="flex items-center justify-between gap-4 py-3">
              <div>
                <p className="text-[12.5px] font-medium text-ink">Rename in place</p>
                <p className="mt-0.5 text-[11px] text-ink-3">
                  Keep every file in its current folder and only apply suggested names.
                  Off: every suggestion gets a concrete category folder.
                </p>
              </div>
              <Toggle
                checked={settings.renameInPlace}
                onChange={(next) => updateSettings({ renameInPlace: next })}
                label="Toggle rename in place"
              />
            </div>
            <div className="flex items-center justify-between gap-4 py-3">
              <div>
                <p className="text-[12.5px] font-medium text-ink">Recursive scanning</p>
                <p className="mt-0.5 text-[11px] text-ink-3">
                  Include subfolders; hidden and system files are always skipped.
                </p>
              </div>
              <Toggle
                checked={settings.recursiveScan}
                onChange={(next) => updateSettings({ recursiveScan: next })}
                label="Toggle recursive scanning"
              />
            </div>
            <div className="flex items-center justify-between gap-4 py-3">
              <div>
                <p className="text-[12.5px] font-medium text-ink">Start watcher on launch</p>
                <p className="mt-0.5 text-[11px] text-ink-3">
                  Resume watching your folders when TidyLocal opens.
                </p>
              </div>
              <Toggle
                checked={settings.autoStartWatch}
                onChange={(next) => updateSettings({ autoStartWatch: next })}
                label="Toggle watcher auto-start"
              />
            </div>
            <div className="flex items-center justify-between gap-4 py-3">
              <div>
                <p className="text-[12.5px] font-medium text-ink">Auto-apply watch moves</p>
                <p className="mt-0.5 text-[11px] text-ink-3">
                  Move new files immediately and log them for undo. Turn off to only collect
                  suggestions.
                </p>
              </div>
              <Toggle
                checked={settings.watchAutoApply}
                onChange={(next) => updateSettings({ watchAutoApply: next })}
                label="Toggle automatic watch moves"
              />
            </div>
            <div className="flex items-center justify-between gap-4 py-3">
              <div>
                <p className="text-[12.5px] font-medium text-ink">Minimize to tray on close</p>
                <p className="mt-0.5 text-[11px] text-ink-3">
                  Keep watching in the background; use the tray menu or Alt+Shift+T to return.
                </p>
              </div>
              <Toggle
                checked={settings.minimizeToTray}
                onChange={(next) => updateSettings({ minimizeToTray: next })}
                label="Toggle minimize to tray"
              />
            </div>
          </div>
          <p className="mt-3 text-[10.5px] text-ink-3">
            Saved with your settings: {settings.watchedFolders.length} watched folder
            {settings.watchedFolders.length === 1 ? "" : "s"}. Manage them in Watch Mode.
          </p>
        </section>

        <section className="tl-card p-5">
          <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-3">
              <div className="grid h-9 w-9 place-items-center rounded-lg bg-surface-2 text-ink-2">
                <ShieldCheck size={17} />
              </div>
              <div>
                <h2 className="text-[14px] font-semibold text-ink">Custom rules</h2>
                <p className="mt-0.5 text-[11px] text-ink-3">
                  Deterministic rules run before AI analysis.
                </p>
              </div>
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <Badge>{settings.customRules.length} rules</Badge>
              <Button
                size="sm"
                variant="secondary"
                onClick={() => void handleImportRules()}
                loading={importing}
                icon={!importing ? <Upload size={12} /> : undefined}
                title="Import a community rule pack (.json) with validation"
              >
                Import pack
              </Button>
              <Button
                size="sm"
                variant="secondary"
                onClick={() => void handleExportRules()}
                loading={exporting}
                disabled={settings.customRules.length === 0}
                icon={!exporting ? <Download size={12} /> : undefined}
                title={
                  settings.customRules.length === 0
                    ? "Add or import rules before exporting"
                    : "Export your custom rules as a portable .json rule pack"
                }
              >
                Export .json
              </Button>
              <input
                ref={browserFileRef}
                type="file"
                accept="application/json,.json"
                className="hidden"
                onChange={(event) => void handleBrowserFile(event)}
              />
            </div>
          </div>

          <div className="mb-5 rounded-xl border border-line bg-surface-2/40 p-3.5">
            <RulePresetPicker />
          </div>

          <div className="mb-5 rounded-xl border border-line bg-surface-2/40 p-3.5">
            <RecipePicker />
          </div>

          <div className="overflow-hidden rounded-xl border border-line-soft">
            {settings.customRules.map((rule) => (
              <div
                key={rule.id}
                className={`flex items-center gap-3 border-b border-line-soft px-3.5 py-3 last:border-b-0 ${
                  rule.enabled ? "" : "opacity-55"
                }`}
              >
                <Toggle
                  checked={rule.enabled}
                  onChange={() => toggleRule(rule.id)}
                  label={`Toggle rule ${rule.name}`}
                />
                <div className="min-w-0 flex-1">
                  <p className="text-[12px] font-medium text-ink">{rule.name}</p>
                  <p className="mt-0.5 truncate font-mono text-[10px] text-ink-3">
                    {rule.match} → {rule.destination}
                  </p>
                </div>
                <button
                  type="button"
                  aria-label={`Delete rule ${rule.name}`}
                  onClick={() => removeRule(rule.id)}
                  className="rounded-md p-1.5 text-ink-3 transition-colors hover:bg-bad-dim hover:text-bad"
                >
                  <Trash2 size={14} />
                </button>
              </div>
            ))}
          </div>

          <div className="mt-4 rounded-xl border border-line bg-surface-2/50 p-3.5">
            <div className="grid gap-2 sm:grid-cols-[1fr_1fr]">
              <input
                value={ruleMatch}
                onChange={(event) => setRuleMatch(event.target.value)}
                placeholder="Pattern — e.g. *invoice*.pdf"
                className="tl-control h-9 px-3 font-mono text-[11px] outline-none placeholder:text-ink-3"
              />
              <input
                value={ruleDestination}
                onChange={(event) => setRuleDestination(event.target.value)}
                placeholder="Destination — e.g. Documents/Invoices"
                className="tl-control h-9 px-3 font-mono text-[11px] outline-none placeholder:text-ink-3"
              />
              <input
                value={ruleName}
                onChange={(event) => setRuleName(event.target.value)}
                placeholder="Rule name (optional)"
                className="tl-control h-9 px-3 text-[11px] outline-none placeholder:text-ink-3 sm:col-span-2"
              />
            </div>
            <div className="mt-3 flex justify-end">
              <Button
                size="sm"
                onClick={submitRule}
                disabled={!ruleMatch.trim() || !ruleDestination.trim()}
                icon={<Plus size={13} />}
              >
                Add rule
              </Button>
            </div>
          </div>
        </section>

        <AboutCard />

        <div className="flex items-center gap-2 pb-3 text-[10.5px] text-ink-3">
          <Database size={11} />
          {databasePath
            ? `Undo history: ${databasePath}`
            : "Undo history is stored locally in the app data directory."}
          <RotateCcw size={11} className="ml-auto shrink-0" />
          Settings are saved automatically to this machine and restored on launch.
        </div>
      </div>
    </div>
  );
}
