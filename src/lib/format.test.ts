import { describe, expect, it } from "vitest";
import { NNBSP, formatFileSize, formatNumber, formatPercent } from "./format";

describe("format", () => {
  it("uses locale separators", () => {
    expect(formatNumber(1234.56, "de")).toBe("1.234,6");
    expect(formatNumber(1234.56, "en")).toBe("1,234.6");
  });

  it("formats a ratio as percent with a narrow no-break space", () => {
    expect(formatPercent(0.42, "de")).toBe(`42${NNBSP}%`);
    expect(formatPercent(0.195, "en")).toBe(`20${NNBSP}%`);
  });

  it("formats file sizes with decimal units", () => {
    expect(formatFileSize(512, "de")).toBe(`512${NNBSP}B`);
    expect(formatFileSize(1_620_000_000, "de")).toBe(`1,6${NNBSP}GB`);
    expect(formatFileSize(1_620_000_000, "en")).toBe(`1.6${NNBSP}GB`);
  });
});
