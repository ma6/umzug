// A move that stopped before its end (pause, crash, restart, the Mac
// asleep): Rust keeps where it stands (run.rs, state.json) and says so at
// start; this side offers to go on. "Later" hides the offer until the next
// start.

import { invoke } from "@tauri-apps/api/core";
import { places, type Place } from "./accounts.svelte";
import { choice, type RunPlan, type Side } from "./choose.svelte";
import { t } from "./i18n/index.svelte";
import { wizard } from "./wizard.svelte";

export type Stage = "confirmed" | "copying" | "verifying" | "paused" | "done";
export type Unfinished = { plan: RunPlan; stage: Stage; copiedBytes: number; totalBytes: number };

/** A side as people know it: the place's name, and the folder if any. */
export function sideName(side: Side, list: readonly Place[]): string {
  const place = list.find((p) => p.id === side.account);
  const name = place?.label ?? t("resume.unknownPlace");
  return side.folder ? `${name} › ${side.folder.split("/").join(" › ")}` : name;
}

class Resume {
  unfinished = $state<Unfinished | null>(null);
  hidden = $state(false);

  /** Asks Rust once at start; nothing to offer while a run copies. */
  async check(): Promise<void> {
    const copying = await invoke<unknown>("copy_status").catch(() => null);
    if (copying) return;
    this.unfinished = await invoke<Unfinished | null>("run_unfinished").catch(() => null);
  }

  get offered(): Unfinished | null {
    return this.hidden ? null : this.unfinished;
  }

  /** Opens the copy step, which goes on with the run. */
  goOn(): void {
    if (!this.unfinished) return;
    choice.plan = this.unfinished.plan;
    this.hidden = true;
    wizard.go("copy");
  }

  later(): void {
    this.hidden = true;
  }

  text(item: Unfinished): string {
    const from = sideName(item.plan.source, places.list);
    const to = sideName(item.plan.dest, places.list);
    return t(item.stage === "paused" ? "resume.paused" : "resume.interrupted", { from, to });
  }
}

export const resume = new Resume();
