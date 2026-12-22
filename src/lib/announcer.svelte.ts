// Screen-reader announcements for status changes (loading, progress, results).
// A spinner alone tells a screen reader nothing; every status gets a sentence.
// Rendered by the live region in +layout.svelte.

let message = $state("");
let timer: ReturnType<typeof setTimeout> | undefined;

export const announcer = {
  get message() {
    return message;
  },
};

/** Debounced so rapid progress updates do not flood the screen reader. */
export function announce(text: string, delayMs = 250): void {
  clearTimeout(timer);
  timer = setTimeout(() => {
    message = text;
  }, delayMs);
}
