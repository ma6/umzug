// The steps of a move, in order. The sidebar shows them; the main area
// shows the current one. Later steps open only through the earlier ones.
// While a move copies, the steps before it stay shut: what goes where is
// fixed until the move is paused.

import { copying } from "./copy.svelte";

export const STEPS = ["places", "choose", "preview", "copy", "report"] as const;
export type Step = (typeof STEPS)[number];

class Wizard {
  step = $state<Step>("places");

  go(step: Step): void {
    this.step = step;
  }

  /** While a move copies, the steps before copying are shut. */
  get locked(): boolean {
    return copying.status === "copying";
  }

  /** Steps before the current one can be revisited from the sidebar. */
  reachable(step: Step): boolean {
    if (this.locked && STEPS.indexOf(step) < STEPS.indexOf("copy")) return false;
    return STEPS.indexOf(step) <= STEPS.indexOf(this.step);
  }
}

export const wizard = new Wizard();
