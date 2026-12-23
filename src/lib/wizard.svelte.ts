// The steps of a move, in order. The sidebar shows them; the main area
// shows the current one. Later steps open only through the earlier ones.

export const STEPS = ["places", "choose", "preview", "copy", "report"] as const;
export type Step = (typeof STEPS)[number];

class Wizard {
  step = $state<Step>("places");

  go(step: Step): void {
    this.step = step;
  }

  /** Steps before the current one can be revisited from the sidebar. */
  reachable(step: Step): boolean {
    return STEPS.indexOf(step) <= STEPS.indexOf(this.step);
  }
}

export const wizard = new Wizard();
