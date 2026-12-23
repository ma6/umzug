// Quitting while a move copies: ask first, then pause cleanly, so the move
// can go on later (run.rs keeps where it stands). Rust holds back ⌘Q and
// sends app://quit-requested; the main window holds back its close button.

import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { copying } from "./copy.svelte";
import { t } from "./i18n/index.svelte";

let asking = false;

/** True when nothing copies, so the window may close as usual. */
export function mayQuit(): boolean {
  return copying.status !== "copying";
}

/** Asks; on yes pauses the move and quits Umzug. */
export async function askToQuit(): Promise<void> {
  if (asking) return;
  asking = true;
  try {
    const quit = await ask(t("quit.text"), {
      title: t("quit.title"),
      kind: "warning",
      okLabel: t("quit.ok"),
      cancelLabel: t("quit.cancel"),
    });
    if (!quit) return;
    await copying.pauseAndWait();
    await invoke("app_quit");
  } finally {
    asking = false;
  }
}
