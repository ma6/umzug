// Copying a confirmed run: Rust does the work (copy.rs) and sends progress
// as events; this side shows it and offers pause and go on. A window that
// opens again asks Rust which run copies.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { announce } from "./announcer.svelte";
import { i18n, t } from "./i18n/index.svelte";

export type Phase = "copying" | "renaming" | "waiting" | "paused" | "done" | "verifying";
export type Progress = {
  phase: Phase;
  bytes: number;
  totalBytes: number;
  files: number;
  totalFiles: number;
  speed: number;
  eta: number | null;
  failed: number;
  slow: boolean;
  retryIn: number | null;
};
export type Failure = { path: string; reason: string };
export type Summary = {
  level: "quick" | "thorough" | "bytes";
  hash: string | null;
  same: number;
  differs: number;
  missing: number;
  skipped: number;
  failed: number;
  sizeOnly: number;
};
type CopyEnd = {
  run: string;
  paused: boolean;
  failures: Failure[];
  verified: Summary | null;
  error: string | null;
  reportInDest: string | null;
  reportInDestFailed: boolean;
};
type CopyStatus = { run: string; progress: Progress | null };

const ERRORS = ["busy", "account", "missingJob", "unavailable", "interrupted"] as const;
const VERIFY_ERRORS = ["account", "unreachable"] as const;

export function copyErrorText(error: unknown): string {
  const text = String(error);
  if (text.startsWith("verify.")) {
    const key = text.slice("verify.".length);
    return t(`copy.verifyError.${VERIFY_ERRORS.find((k) => k === key) ?? "failed"}`);
  }
  return t(`copy.error.${ERRORS.find((k) => k === text) ?? "failed"}`);
}

/** Files the check found not as they should be. */
export function problems(summary: Summary): number {
  return summary.differs + summary.missing;
}

/** Share of the work done, 0 to 1; by bytes, by files when there are none. */
export function share(progress: Progress): number {
  if (progress.phase === "done") return 1;
  if (progress.totalBytes > 0) return Math.min(1, progress.bytes / progress.totalBytes);
  if (progress.totalFiles > 0) return Math.min(1, progress.files / progress.totalFiles);
  return 0;
}

/**
 * What the page shows once a run has ended. Done: the last copy figures,
 * full. Paused or failed: the last copy figures, but nothing of a check
 * that no longer runs.
 */
export function endProgress(last: Progress | null, lastCopy: Progress | null, end: { paused: boolean; error: string | null }): Progress | null {
  if (end.error || end.paused) return last?.phase === "verifying" ? lastCopy : last;
  return lastCopy ? { ...lastCopy, phase: "done", speed: 0, eta: null, slow: false, retryIn: null } : null;
}

/** The time left in words, rounded so it does not jump about. */
export function timeLeft(seconds: number): string {
  if (seconds < 60) return t("time.lessMinute");
  const minutes = Math.round(seconds / 60);
  if (minutes < 120) return t("time.minutes", { count: minutes });
  return t("time.hours", { count: Math.round(minutes / 60) });
}

/** One sentence on what the check found. */
export function verifiedText(summary: Summary): string {
  const bad = problems(summary);
  if (bad > 0) return t("copy.verified.problems", { count: bad });
  return t(`copy.verified.${summary.level}`, { count: summary.same });
}

class CopyState {
  run = $state<string | null>(null);
  /** `copying` while Rust works, until the end event. */
  status = $state<"idle" | "copying" | "paused" | "done">("idle");
  progress = $state<Progress | null>(null);
  failures = $state<Failure[]>([]);
  verified = $state<Summary | null>(null);
  /** The report's name in the destination folder, or false if it could not be put there. */
  reportInDest = $state<string | false | null>(null);
  error = $state<string | null>(null);
  #listening = false;
  /** The last progress of the copy itself, not of the check. */
  #lastCopy: Progress | null = null;

  #show(progress: Progress | null): void {
    this.progress = progress;
    if (progress && progress.phase !== "verifying") this.#lastCopy = progress;
  }

  /** Listens to Rust and picks up a run that copies already. */
  async attach(): Promise<void> {
    if (!this.#listening) {
      this.#listening = true;
      await listen<Progress>("copy://progress", (event) => this.#show(event.payload));
      await listen<CopyEnd>("copy://end", (event) => this.#end(event.payload));
    }
    const status = await invoke<CopyStatus | null>("copy_status");
    if (status) {
      this.run = status.run;
      this.status = "copying";
      this.#show(status.progress);
    }
  }

  async start(run: string): Promise<void> {
    if (this.run !== run) {
      this.progress = null;
      this.#lastCopy = null;
      this.failures = [];
    }
    this.verified = null;
    this.reportInDest = null;
    this.run = run;
    this.error = null;
    try {
      await this.attach();
      await invoke("copy_start", { run, lang: i18n.locale });
      this.status = "copying";
      announce(t("copy.started"));
    } catch (error) {
      this.error = copyErrorText(error);
      announce(this.error);
    }
  }

  async pause(): Promise<void> {
    await invoke("copy_pause");
  }

  /** Pauses and waits until the run has stopped, at most `ms`. */
  async pauseAndWait(ms = 5000): Promise<void> {
    if (this.status !== "copying") return;
    await this.pause();
    const until = Date.now() + ms;
    while (this.status === "copying" && Date.now() < until) {
      await new Promise((done) => setTimeout(done, 100));
    }
  }

  #end(end: CopyEnd): void {
    if (end.run !== this.run) return;
    this.failures = end.failures;
    this.verified = end.verified;
    this.reportInDest = end.reportInDest ?? (end.reportInDestFailed ? false : null);
    this.progress = endProgress(this.progress, this.#lastCopy, end);
    if (end.error) {
      this.status = "idle";
      this.error = copyErrorText(end.error);
      announce(this.error);
    } else if (end.paused) {
      this.status = "paused";
      announce(t("copy.paused"));
    } else {
      this.status = "done";
      announce(end.failures.length > 0 ? t("copy.doneFailed", { count: end.failures.length }) : t("copy.done"));
      if (end.verified) announce(verifiedText(end.verified));
    }
  }
}

export const copying = new CopyState();
