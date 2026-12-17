import { describe, expect, it } from "vitest";

import { CATEGORY_LABEL, confidenceTone, formatBytes, formatDate, formatDateTime, formatRelative } from "./format";

describe("formatBytes", () => {
  it("handles zero and negative sizes", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(-5)).toBe("0 B");
  });

  it("formats byte and kilobyte ranges", () => {
    expect(formatBytes(1)).toBe("1 B");
    expect(formatBytes(999)).toBe("999 B");
    expect(formatBytes(1024)).toBe("1 KB");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(1_049)).toBe("1 KB");
  });

  it("formats megabyte and gigabyte ranges", () => {
    expect(formatBytes(1_048_576)).toBe("1 MB");
    expect(formatBytes(1_234_567)).toBe("1.2 MB");
    expect(formatBytes(31_297)).toBe("30.6 KB");
    expect(formatBytes(3 * 1024 ** 3)).toBe("3 GB");
  });

  it("caps at terabytes instead of producing unknown units", () => {
    expect(formatBytes(1024 ** 5)).toBe("1024 TB");
  });
});

describe("date formatting", () => {
  // Midday UTC so the local calendar date equals the UTC date in any timezone.
  const iso = "2026-03-15T12:00:00Z";

  it("renders a human date", () => {
    expect(formatDate(iso)).toContain("Mar");
    expect(formatDate(iso)).toContain("2026");
  });

  it("renders a date with time", () => {
    expect(formatDateTime(iso)).toContain("Mar");
  });

  it("describes recent moments relatively", () => {
    const now = Date.now();
    expect(formatRelative(new Date(now - 5_000).toISOString())).toBe("just now");
    expect(formatRelative(new Date(now - 3 * 60_000).toISOString())).toBe("3m ago");
    expect(formatRelative(new Date(now - 5 * 3_600_000).toISOString())).toBe("5h ago");
    expect(formatRelative(new Date(now - 10 * 86_400_000).toISOString())).toBe("10d ago");
  });

  it("falls back to an absolute date past thirty days", () => {
    const old = formatRelative("2020-01-15T12:00:00Z");
    expect(old).toContain("2020");
  });
});

describe("confidenceTone", () => {
  it("maps confidence bands to badge tones", () => {
    expect(confidenceTone(94)).toBe("good");
    expect(confidenceTone(85)).toBe("good");
    expect(confidenceTone(80)).toBe("warn");
    expect(confidenceTone(70)).toBe("warn");
    expect(confidenceTone(69)).toBe("bad");
    expect(confidenceTone(10)).toBe("bad");
  });
});

describe("CATEGORY_LABEL", () => {
  it("provides plural labels for every category", () => {
    expect(CATEGORY_LABEL.pdf).toBe("PDFs");
    expect(CATEGORY_LABEL.image).toBe("Images");
    expect(CATEGORY_LABEL.document).toBe("Documents");
    expect(CATEGORY_LABEL.archive).toBe("Archives");
    expect(CATEGORY_LABEL.code).toBe("Code");
    expect(CATEGORY_LABEL.other).toBe("Others");
  });
});
