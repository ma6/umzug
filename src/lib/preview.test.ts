import { describe, expect, it } from "vitest";
import { DEFAULT_DECISIONS, newName, previewErrorText, type Item } from "./preview.svelte";

const item: Item = { path: "Verboten/a:b.txt", replaced: "a：b.txt", underscored: "a_b.txt", files: 1, bytes: 3 };

describe("newName", () => {
  it("follows the choice of the group", () => {
    expect(newName(item, "forbidden", DEFAULT_DECISIONS)).toBe("a：b.txt");
    expect(newName(item, "forbidden", { ...DEFAULT_DECISIONS, forbidden: "underscore" })).toBe("a_b.txt");
    expect(newName(item, "forbidden", { ...DEFAULT_DECISIONS, forbidden: "skip" })).toBeNull();
    expect(newName(item, "reserved", DEFAULT_DECISIONS)).toBe("a_b.txt");
    expect(newName(item, "tooLong", DEFAULT_DECISIONS)).toBeNull();
  });
});

describe("previewErrorText", () => {
  it("names the side and never shows a raw message", () => {
    expect(previewErrorText("source.denied")).not.toBe(previewErrorText("dest.denied"));
    expect(previewErrorText("source.whatever")).toBe(previewErrorText("source.failed"));
    expect(previewErrorText("couldn't list: 500")).toBe(previewErrorText("failed"));
  });
});
