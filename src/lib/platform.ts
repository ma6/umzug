// Platform detection and behaviour that differs between operating systems.
// Styling differences live in src/lib/styles/platform/*.css; this module only
// holds what CSS cannot express.

import { isTauri } from "@tauri-apps/api/core";
import { platform as osPlatform } from "@tauri-apps/plugin-os";
import type { Locale } from "./i18n/index.svelte";

export type Platform = "macos" | "windows" | "linux" | "other";

export function detectPlatform(): Platform {
  if (isTauri()) {
    try {
      const p = osPlatform();
      if (p === "macos" || p === "windows" || p === "linux") return p;
      return "other";
    } catch {
      // fall through to the user agent
    }
  }
  const ua = typeof navigator === "undefined" ? "" : navigator.userAgent;
  if (/Mac/.test(ua)) return "macos";
  if (/Windows/.test(ua)) return "windows";
  if (/Linux/.test(ua)) return "linux";
  return "other";
}

/** Label of the primary modifier key, e.g. for shortcut hints. */
export function modifierKey(p: Platform, locale: Locale): string {
  if (p === "macos") return "⌘";
  return locale === "de" ? "Strg" : "Ctrl";
}

/**
 * macOS and GNOME put the primary dialog action last (right),
 * Windows puts it first (left).
 */
export function primaryActionLast(p: Platform): boolean {
  return p !== "windows";
}
