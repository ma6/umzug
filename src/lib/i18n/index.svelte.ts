import de from "./de.json";
import en from "./en.json";

export type Locale = "de" | "en";
export const LOCALES: readonly Locale[] = ["de", "en"];

type Messages = { [key: string]: string | Messages };
const dictionaries: Record<Locale, Messages> = { de, en };

/** Maps any BCP 47 tag ("de-AT", "en-GB", "fr") to a supported UI locale. */
export function toLocale(tag: string | undefined | null): Locale {
  return tag && /^de\b/i.test(tag) ? "de" : "en";
}

let systemTag = $state<string | null>(readMirroredSystemTag());

function readMirroredSystemTag(): string | null {
  try {
    return localStorage.getItem("systemLocale");
  } catch {
    return null;
  }
}

/**
 * The OS language. Set from Rust at startup (see +layout.svelte), because the
 * webview's navigator.language follows the app bundle, not the system.
 */
export function setSystemLocaleTag(tag: string): void {
  systemTag = tag;
  try {
    localStorage.setItem("systemLocale", tag);
  } catch {
    // only affects the first paint of the next start
  }
}

/** The raw OS language tag, e.g. "fr-CA"; null before Rust reported it. */
export function systemLocaleTag(): string | null {
  return systemTag;
}

export function systemLocale(): Locale {
  return toLocale(systemTag ?? (typeof navigator === "undefined" ? undefined : navigator.language));
}

let current = $state<Locale>(systemLocale());

export const i18n = {
  get locale(): Locale {
    return current;
  },
  set locale(value: Locale) {
    current = value;
    if (typeof document !== "undefined") document.documentElement.lang = value;
  },
};

function lookup(messages: Messages, key: string): string | undefined {
  let node: string | Messages | undefined = messages;
  for (const part of key.split(".")) {
    if (typeof node !== "object" || node === null) return undefined;
    node = node[part];
  }
  return typeof node === "string" ? node : undefined;
}

/**
 * Translates `key` (dot path) in the current locale. `{name}` placeholders are
 * replaced from `vars`. With `count` 1, a sibling `<key>_one` wins if it
 * exists ("1 place", "1 Stelle"); German and English need no other forms.
 * Falls back to English, then to the key itself, so a missing text is
 * visible instead of silently empty.
 */
export function t(key: string, vars?: Record<string, string | number>, locale: Locale = current): string {
  const one = vars !== undefined && String(vars.count) === "1" ? `${key}_one` : null;
  const text =
    (one && (lookup(dictionaries[locale], one) ?? lookup(dictionaries.en, one))) ??
    lookup(dictionaries[locale], key) ??
    lookup(dictionaries.en, key) ??
    key;
  if (!vars) return text;
  return text.replace(/\{(\w+)\}/g, (match, name: string) =>
    name in vars ? String(vars[name]) : match,
  );
}

/** All leaf keys of a dictionary, for tests that keep de and en in sync. */
export function keysOf(messages: Messages, prefix = ""): string[] {
  return Object.entries(messages).flatMap(([k, v]) =>
    typeof v === "string" ? [prefix + k] : keysOf(v, `${prefix}${k}.`),
  );
}

export { dictionaries };
