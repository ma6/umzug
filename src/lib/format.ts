// Locale-aware formatting for everything the UI shows. Never format numbers,
// dates or sizes by hand (Dessau writing rule): separators and order differ.

import type { Locale } from "./i18n/index.svelte";

/** Narrow no-break space between a number and its unit. Deliberate, keep it. */
export const NNBSP = " ";

const intlTag: Record<Locale, string> = { de: "de-DE", en: "en-GB" };

export function formatNumber(value: number, locale: Locale, maxFractionDigits = 1): string {
  return new Intl.NumberFormat(intlTag[locale], { maximumFractionDigits: maxFractionDigits }).format(value);
}

/** Takes a ratio (0.42), not a percentage. */
export function formatPercent(ratio: number, locale: Locale): string {
  const n = new Intl.NumberFormat(intlTag[locale], { maximumFractionDigits: 0 }).format(ratio * 100);
  return `${n}${NNBSP}%`;
}

const SIZE_UNITS = ["B", "KB", "MB", "GB", "TB"] as const;

/** Decimal units (1 KB = 1000 B), as Finder shows them. */
export function formatFileSize(bytes: number, locale: Locale): string {
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < SIZE_UNITS.length - 1) {
    value /= 1000;
    unit++;
  }
  return `${formatNumber(value, locale, unit === 0 ? 0 : 1)}${NNBSP}${SIZE_UNITS[unit]}`;
}
