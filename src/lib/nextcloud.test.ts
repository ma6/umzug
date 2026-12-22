import { describe, expect, it } from "vitest";
import { connectErrorText } from "./nextcloud.svelte";

describe("connectErrorText", () => {
  it("has a text for every error Rust sends", () => {
    const keys = ["invalid", "insecure", "notFound", "unreachable", "certificate", "notNextcloud", "maintenance", "expired", "denied"];
    const texts = keys.map(connectErrorText);
    expect(new Set(texts).size).toBe(keys.length);
    for (const text of texts) expect(text).not.toBe(connectErrorText("failed"));
  });

  it("never shows a raw message", () => {
    expect(connectErrorText("error sending request for url (https://x)")).toBe(connectErrorText("failed"));
  });
});
