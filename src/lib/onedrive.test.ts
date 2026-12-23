import { describe, expect, it } from "vitest";
import { onedrive, oneDriveErrorText } from "./onedrive.svelte";

describe("oneDriveErrorText", () => {
  it("has a text for every error Rust sends", () => {
    const keys = ["busy", "unavailable", "unreachable", "certificate", "business", "denied", "expired"];
    const texts = keys.map(oneDriveErrorText);
    expect(new Set(texts).size).toBe(keys.length);
    for (const text of texts) expect(text).not.toBe(oneDriveErrorText("failed"));
  });

  it("never shows a raw message", () => {
    expect(oneDriveErrorText("AADSTS50020: user account does not exist")).toBe(oneDriveErrorText("failed"));
  });
});

describe("connecting OneDrive", () => {
  it("explains first and opens no browser until asked; cancel goes back", () => {
    onedrive.begin();
    expect(onedrive.phase.name).toBe("intro");
    onedrive.cancel();
    expect(onedrive.phase.name).toBe("idle");
  });
});
