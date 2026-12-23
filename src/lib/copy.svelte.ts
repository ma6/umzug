// Copying a confirmed run: Rust does the work (copy.rs) and sends progress
// as events; this side shows it and offers pause and go on. A window that
// opens again asks Rust which run copies.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { announce } from "./announcer.svelte";
import { t } from "./i18n/index.svelte";

export type Phase = "copying" | "renaming" | "waiting" | "paused" | "done";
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
type CopyEnd = { run: string; paused: boolean; failures: Failure[]; error: string | null };
type CopyStatus = { run: string; progress: Progress | null };

const ERRORS = ["busy", "account", "missingJob", "unavailable"] as const;

export function copyErrorText(error: unknown): string {
  const text = String(error);
  return t(`copy.error.${ERRORS.find((k) => k === text) ?? "failed"}`);
}

/** Share of the work done, 0 to 1; by bytes, by files when there are none. */
export function share(progress: Progress): number {
  if (progress.phase === "done") return 1;
  if (progress.totalBytes > 0) return Math.min(1, progress.bytes / progress.totalBytes);
  if (progress.totalFiles > 0) return Math.min(1, progress.files / progress.totalFiles);
  return 0;
}

/** The time left in words, rounded so it does not jump about. */
export function timeLeft(seconds: number): string {
  if (seconds < 60) return t("time.lessMinute");
  const minutes = Math.round(seconds / 60);
  if (minutes < 120) return t("time.minutes", { count: minutes });
  return t("time.hours", { count: Math.round(minutes / 60) });
}

class CopyState {
  run = $state<string | null>(null);
  /** `copying` while Rust works, until the end event. */
  status = $state<"idle" | "copying" | "paused" | "done">("idle");
  progress = $state<Progress | null>(null);
  failures = $state<Failure[]>([]);
  error = $state<string | null>(null);
  #listening = false;

  /** Listens to Rust and picks up a run that copies already. */
  async attach(): Promise<void> {
    if (!this.#listening) {
      this.#listening = true;
      await listen<Progress>("copy://progress", (event) => {
        this.progress = event.payload;
      });
      await listen<CopyEnd>("copy://end", (event) => this.#end(event.payload));
    }
    const status = await invoke<CopyStatus | null>("copy_status");
    if (status) {
      this.run = status.run;
      this.status = "copying";
      this.progress = status.progress;
    }
  }

  async start(run: string): Promise<void> {
    if (this.run !== run) {
      this.progress = null;
      this.failures = [];
    }
    this.run = run;
    this.error = null;
    try {
      await this.attach();
      await invoke("copy_start", { run });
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

  #end(end: CopyEnd): void {
    if (end.run !== this.run) return;
    this.failures = end.failures;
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
    }
  }
}

export const copying = new CopyState();
