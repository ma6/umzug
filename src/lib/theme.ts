// Light and dark. The CSS reads `data-theme` on <html>; the native
// window theme is set as well, so the title bar and the vibrancy match.

import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { ColourScheme } from "./settings.svelte";

export type ResolvedTheme = "light" | "dark";

export function resolveTheme(scheme: ColourScheme, systemDark: boolean): ResolvedTheme {
  if (scheme === "system") return systemDark ? "dark" : "light";
  return scheme;
}

function paint(theme: ResolvedTheme) {
  const root = document.documentElement;
  if (root.dataset.theme === theme) return;
  // Without this, colour transitions (buttons) run during the switch, and in
  // a window in the background they stay half-way for seconds.
  root.dataset.themeSwitching = "";
  root.dataset.theme = theme;
  root.style.colorScheme = theme;
  void getComputedStyle(root).color; // apply the new colours without transitions
  setTimeout(() => delete root.dataset.themeSwitching, 0);
}

/**
 * Applies the colour scheme to this window and, for "system", keeps
 * following the operating system. Returns a stop function.
 */
export function applyColourScheme(scheme: ColourScheme): () => void {
  const query = window.matchMedia("(prefers-color-scheme: dark)");
  const onChange = () => paint(resolveTheme("system", query.matches));
  let stopped = false;

  const start = async () => {
    // null = follow the system. Must run before reading the media query,
    // because a forced window theme also changes prefers-color-scheme.
    if (isTauri()) await getCurrentWindow().setTheme(scheme === "system" ? null : scheme).catch(() => {});
    if (stopped) return;
    paint(resolveTheme(scheme, query.matches));
    if (scheme === "system") query.addEventListener("change", onChange);
  };
  void start();

  return () => {
    stopped = true;
    query.removeEventListener("change", onChange);
  };
}
