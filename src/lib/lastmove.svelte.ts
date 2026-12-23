// The last move, shown at start above the places. Rust keeps where each
// run stands (run.rs, state.json). A move that stopped before its end
// (pause, crash, restart, the Mac asleep) is offered to go on; a finished
// one leads to its report. "Later" and "New move" hide the card until the
// next start.

import { invoke } from "@tauri-apps/api/core";
import { places, type Place } from "./accounts.svelte";
import { choice, type RunPlan, type Side } from "./choose.svelte";
import { t } from "./i18n/index.svelte";
import { wizard } from "./wizard.svelte";

export type Stage = "confirmed" | "copying" | "verifying" | "paused" | "done";
export type LastMove = { plan: RunPlan; stage: Stage; copiedBytes: number; totalBytes: number; problems: number };

/** A side as people know it: the place's name, and the folder if any. */
export function sideName(side: Side, list: readonly Place[]): string {
  const place = list.find((p) => p.id === side.account);
  const name = place?.label ?? t("lastMove.unknownPlace");
  return side.folder ? `${name} › ${side.folder.split("/").join(" › ")}` : name;
}

/** The card's main sentence for where the move stands. */
export function lastMoveText(item: LastMove, list: readonly Place[]): string {
  const from = sideName(item.plan.source, list);
  const to = sideName(item.plan.dest, list);
  const key = item.stage === "done" ? "lastMove.done" : item.stage === "paused" ? "lastMove.paused" : "lastMove.interrupted";
  return t(key, { from, to });
}

class LastMoves {
  last = $state<LastMove | null>(null);
  hidden = $state(false);

  /** Asks Rust once at start; nothing to show while a run copies. */
  async check(): Promise<void> {
    const copying = await invoke<unknown>("copy_status").catch(() => null);
    if (copying) return;
    this.last = await invoke<LastMove | null>("run_last").catch(() => null);
  }

  get shown(): LastMove | null {
    return this.hidden ? null : this.last;
  }

  /** Opens the copy step, which goes on with the run. */
  goOn(): void {
    this.open("copy");
  }

  /** Opens the report of the finished run. */
  showReport(): void {
    this.open("report");
  }

  hide(): void {
    this.hidden = true;
  }

  text(item: LastMove): string {
    return lastMoveText(item, places.list);
  }

  private open(step: "copy" | "report"): void {
    if (!this.last) return;
    choice.plan = this.last.plan;
    this.hidden = true;
    wizard.go(step);
  }
}

export const lastMove = new LastMoves();
