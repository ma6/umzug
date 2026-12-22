import { describe, expect, it } from "vitest";
import { dictionaries, keysOf, t, toLocale } from "./index.svelte";

describe("i18n", () => {
  it("has the same keys in German and English", () => {
    expect(keysOf(dictionaries.de).sort()).toEqual(keysOf(dictionaries.en).sort());
  });

  it("has no empty texts", () => {
    for (const locale of ["de", "en"] as const) {
      for (const key of keysOf(dictionaries[locale])) {
        expect(t(key, undefined, locale).trim(), `${locale}:${key}`).not.toBe("");
      }
    }
  });

  it("never uses all caps or exclamation marks (Dessau writing rules)", () => {
    for (const locale of ["de", "en"] as const) {
      for (const key of keysOf(dictionaries[locale])) {
        const text = t(key, undefined, locale);
        expect(text, `${locale}:${key}`).not.toMatch(/!/);
        expect(text, `${locale}:${key}`).not.toMatch(/\b[A-ZÄÖÜ]{4,}\b/);
      }
    }
  });

  it("keeps the ellipsis with its word: narrow no-break space, never a plain one", () => {
    for (const locale of ["de", "en"] as const) {
      for (const key of keysOf(dictionaries[locale])) {
        expect(t(key, undefined, locale), `${locale}:${key}`).not.toMatch(/[ \u00a0]\u2026/);
      }
    }
  });

  it("writes the English ellipsis right after the word", () => {
    for (const key of keysOf(dictionaries.en)) {
      // Allowed after a colon, as a placeholder: “Name: …”.
      expect(t(key, undefined, "en"), `en:${key}`).not.toMatch(/[^:\s][\s\u202f]+\u2026/);
    }
  });

  it("maps language tags to supported locales", () => {
    expect(toLocale("de-AT")).toBe("de");
    expect(toLocale("en-GB")).toBe("en");
    expect(toLocale("fr")).toBe("en");
    expect(toLocale(undefined)).toBe("en");
  });

  it("interpolates placeholders and falls back to the key", () => {
    expect(t("about.version", { version: "1.2.3" }, "de")).toBe("Version 1.2.3");
    expect(t("does.not.exist", undefined, "de")).toBe("does.not.exist");
  });
});
