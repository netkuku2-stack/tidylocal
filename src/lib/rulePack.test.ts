import { describe, expect, it } from "vitest";

import { parseRulePackText } from "./rulePack";

const VALID_PACK = JSON.stringify({
  tidylocalRulePack: 1,
  rules: [
    { name: "Invoices", match: "*.pdf", destination: "Documents/Invoices", enabled: true },
    { matchPattern: "*.docx", targetFolder: "Documents\\Contracts" },
    { pattern: "*.jpg", destination: "Photos" },
  ],
});

describe("parseRulePackText", () => {
  it("parses a pack with all accepted key aliases", () => {
    const result = parseRulePackText(VALID_PACK);
    expect(result.skipped).toBe(0);
    expect(result.rules).toHaveLength(3);
    expect(result.rules[0]).toMatchObject({
      name: "Invoices",
      match: "*.pdf",
      destination: "Documents/Invoices",
      enabled: true,
    });
    expect(result.rules[1]).toMatchObject({
      match: "*.docx",
      destination: "Documents/Contracts",
    });
    expect(result.rules[2]).toMatchObject({ match: "*.jpg", destination: "Photos" });
  });

  it("defaults enabled to true and generates a fallback name", () => {
    const result = parseRulePackText(JSON.stringify([{ match: "*", destination: "Other" }]));
    expect(result.rules[0].enabled).toBe(true);
    expect(result.rules[0].name).toBe("Rule 1");
    expect(result.rules[0].id).toMatch(/^import-\d+-0-/);
  });

  it("counts invalid entries as skipped without failing the rest", () => {
    const result = parseRulePackText(
      JSON.stringify([
        null,
        "not an object",
        { destination: "No pattern" },
        { match: "*.pdf" },
        { match: "*.pdf", destination: "OK" },
      ]),
    );
    expect(result.rules).toHaveLength(1);
    expect(result.skipped).toBe(4);
  });

  it("accepts a bare JSON array of rules", () => {
    const result = parseRulePackText(JSON.stringify([{ match: "*.png", destination: "Pictures" }]));
    expect(result.rules).toHaveLength(1);
  });

  it("rejects oversized packs", () => {
    const huge = `["${"x".repeat(512 * 1024)}"]`;
    expect(() => parseRulePackText(huge)).toThrow("larger than 512 KB");
  });

  it("rejects malformed JSON", () => {
    expect(() => parseRulePackText("{not json")).toThrow("not valid JSON");
  });

  it("rejects payloads without a rules array", () => {
    expect(() => parseRulePackText(JSON.stringify({ rules: "no" }))).toThrow(
      /JSON array or an object with a "rules" array/,
    );
    expect(() => parseRulePackText(JSON.stringify({ nested: { rules: [] } }))).toThrow(
      /JSON array or an object with a "rules" array/,
    );
  });

  it("rejects packs with no valid rules", () => {
    expect(() => parseRulePackText(JSON.stringify([{ match: "", destination: "x" }]))).toThrow(
      "No valid rules found",
    );
  });

  describe("destination validation", () => {
    // A destination the validator rejects leaves zero rules, and the parser
    // then refuses the whole pack rather than returning an empty result.
    const pack = (destination: string) =>
      parseRulePackText(JSON.stringify([{ match: "*", destination }]));
    const rejects = (destination: string) =>
      expect(() => pack(destination)).toThrow("No valid rules found in this pack");

    it("accepts plain relative folders and normalizes backslashes", () => {
      expect(pack("Documents/Invoices").rules[0].destination).toBe("Documents/Invoices");
      expect(pack("Photos\\2026").rules[0].destination).toBe("Photos/2026");
      expect(pack("  Documents  ").rules[0].destination).toBe("Documents");
    });

    it("rejects absolute and traversal destinations", () => {
      rejects("/absolute");
      rejects("\\absolute");
      rejects("docs/../secret");
      rejects(".");
      rejects("a//b");
    });

    it("rejects empty, oversized and forbidden-character destinations", () => {
      rejects("");
      rejects("   ");
      rejects("x".repeat(241));
      rejects("a/b".replace("b", "y".repeat(65)));
      rejects("doc:name");
      rejects("doc<name");
      rejects("doc|name");
    });
  });
});
