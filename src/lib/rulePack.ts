import type { CustomRule, RulePackImport } from "@/types";

/** Browser-preview fallback for community rule packs (the desktop build validates in Rust). */

const MAX_PACK_BYTES = 512 * 1024;

function validDestination(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed || trimmed.length > 240) return null;
  if (/[<>:"|?*\u0000-\u001f]/.test(trimmed)) return null;
  if (trimmed.startsWith("/") || trimmed.startsWith("\\")) return null;
  const normalized = trimmed.replace(/\\/g, "/");
  if (normalized.includes("//")) return null;
  const parts = normalized.split("/").map((part) => part.trim());
  if (parts.some((part) => !part || part === "." || part === ".." || part.length > 64)) {
    return null;
  }
  return parts.join("/");
}

export function parseRulePackText(raw: string): RulePackImport {
  if (raw.length > MAX_PACK_BYTES) {
    throw new Error("Rule pack is larger than 512 KB");
  }
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    throw new Error("Rule pack is not valid JSON");
  }
  const items = Array.isArray(value)
    ? value
    : value &&
        typeof value === "object" &&
        Array.isArray((value as { rules?: unknown }).rules)
      ? ((value as { rules: unknown[] }).rules)
      : null;
  if (!items) {
    throw new Error('Rule pack must be a JSON array or an object with a "rules" array');
  }

  const rules: CustomRule[] = [];
  let skipped = 0;
  items.forEach((item) => {
    if (!item || typeof item !== "object") {
      skipped += 1;
      return;
    }
    const record = item as Record<string, unknown>;
    const patternSource =
      record.match ?? record.matchPattern ?? record.pattern;
    const destinationSource = record.destination ?? record.targetFolder;
    const pattern = typeof patternSource === "string" ? patternSource.trim() : "";
    const destination =
      typeof destinationSource === "string" ? validDestination(destinationSource) : null;
    if (!pattern || !destination) {
      skipped += 1;
      return;
    }
    const name =
      typeof record.name === "string" && record.name.trim()
        ? record.name.trim().slice(0, 60)
        : `Rule ${rules.length + 1}`;
    rules.push({
      id: `import-${Date.now()}-${rules.length}-${Math.random().toString(36).slice(2, 8)}`,
      name,
      enabled: typeof record.enabled === "boolean" ? record.enabled : true,
      match: pattern.slice(0, 120),
      destination,
    });
  });
  if (rules.length === 0) {
    throw new Error("No valid rules found in this pack");
  }
  return { rules, skipped };
}
