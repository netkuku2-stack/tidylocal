import type { CustomRule } from "@/types";

/**
 * Community rule packs. Each pattern is deliberately compatible with the
 * Tier-1 matcher in Rust (substring match, `*` wildcard) so presets work even
 * when Ollama is offline and no cloud key is configured.
 */
export interface PresetRuleSeed {
  name: string;
  match: string;
  destination: string;
  hint: string;
}

export interface RulePreset {
  id: string;
  name: string;
  description: string;
  rules: PresetRuleSeed[];
}

export const RULE_PRESETS: RulePreset[] = [
  {
    id: "student",
    name: "Student & Research",
    description: "Papers, syllabi, lecture notes and assignments",
    rules: [
      {
        name: "Research papers",
        match: "*paper*.pdf",
        destination: "Study/Papers",
        hint: "Journal articles and preprints",
      },
      {
        name: "Syllabi",
        match: "*syllabus*",
        destination: "Study/Syllabi",
        hint: "Course outlines by semester",
      },
      {
        name: "Lecture notes",
        match: "*lecture*",
        destination: "Study/Lecture Notes",
        hint: "Slides and transcribed notes",
      },
      {
        name: "Assignments",
        match: "*assignment*",
        destination: "Study/Assignments",
        hint: "Homework, labs and submissions",
      },
    ],
  },
  {
    id: "developer",
    name: "Developer & Tech",
    description: "Configs, scripts, design assets and documentation",
    rules: [
      {
        name: "Config files",
        match: "*config*",
        destination: "Dev/Configs",
        hint: "Environment and tool configuration",
      },
      {
        name: "Python scripts",
        match: "*.py",
        destination: "Dev/Scripts",
        hint: "Standalone scripts and snippets",
      },
      {
        name: "Design assets",
        match: "*figma*",
        destination: "Dev/Design Assets",
        hint: "Exports from design tools",
      },
      {
        name: "Documentation",
        match: "*.md",
        destination: "Dev/Documentation",
        hint: "READMEs, specs and notes",
      },
    ],
  },
  {
    id: "finance",
    name: "Finance & Freelance",
    description: "Invoices, tax docs, receipts and contracts by year",
    rules: [
      {
        name: "Invoices",
        match: "*invoice*",
        destination: "Finance/Invoices",
        hint: "Date-prefixed for easy monthly sorting",
      },
      {
        name: "Tax documents",
        match: "*tax*",
        destination: "Finance/Tax Documents",
        hint: "Returns, statements and assessments",
      },
      {
        name: "Receipts",
        match: "*receipt*",
        destination: "Finance/Receipts",
        hint: "Expenses and reimbursements",
      },
      {
        name: "Contracts",
        match: "*contract*",
        destination: "Finance/Contracts",
        hint: "Date-prefixed so agreements sort by year",
      },
    ],
  },
  {
    id: "media",
    name: "Media & Creators",
    description: "Screenshots, raw photos and audio/video assets",
    rules: [
      {
        name: "Screenshots",
        match: "screenshot*",
        destination: "Media/Screenshots",
        hint: "Desktop and phone captures",
      },
      {
        name: "Raw photos",
        match: "*.dng",
        destination: "Media/Raw Photos",
        hint: "Camera originals, kept untouched",
      },
      {
        name: "Audio assets",
        match: "*.wav",
        destination: "Media/Audio",
        hint: "Recordings, stems and sound effects",
      },
      {
        name: "Video assets",
        match: "*.mp4",
        destination: "Media/Video",
        hint: "Clips and exported renders",
      },
    ],
  },
];

/** Convert a pack into editable CustomRule rows with stable, prefixed IDs. */
export function presetToRules(preset: RulePreset): CustomRule[] {
  return preset.rules.map((rule, index) => ({
    id: `preset-${preset.id}-${index + 1}`,
    name: rule.name,
    enabled: true,
    match: rule.match,
    destination: rule.destination,
  }));
}

/** Detect which pack is currently loaded (all of its rule IDs must be present). */
export function activePresetId(rules: CustomRule[]): string | null {
  const ids = new Set(rules.map((rule) => rule.id));
  return (
    RULE_PRESETS.find((preset) =>
      presetToRules(preset).every((rule) => ids.has(rule.id)),
    )?.id ?? null
  );
}
