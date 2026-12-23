import { describe, expect, it } from "vitest";
import { fileName, reportErrorText, savedText } from "./report.svelte";

describe("fileName", () => {
  it("names the report by the local date", () => {
    expect(fileName(new Date(2026, 11, 3))).toMatch(/ 2026-12-03\.md$/);
  });
});

describe("savedText", () => {
  it("names the folder and both files", () => {
    const text = savedText({ markdown: "/Users/x/Documents/Umzug-Bericht 2026-12-23.md", csv: "/Users/x/Documents/Umzug-Bericht 2026-12-23.csv" });
    expect(text).toContain("Documents");
    expect(text).toContain("Umzug-Bericht 2026-12-23.md");
    expect(text).toContain(".csv");
  });
});

describe("reportErrorText", () => {
  it("never shows a raw message", () => {
    expect(reportErrorText("disk on fire")).toBe(reportErrorText("failed"));
    expect(reportErrorText("missingRun")).not.toBe(reportErrorText("failed"));
  });
});
