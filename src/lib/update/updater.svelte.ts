// Updates: at launch the app asks GitHub for a newer version and shows
// a quiet notice in the sidebar. Installing downloads the signed archive,
// replaces the app and starts it again. The plugin checks the signature.

import { isTauri } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type DownloadEvent } from "@tauri-apps/plugin-updater";
import { announce } from "../announcer.svelte";
import { t } from "../i18n/index.svelte";

/** Sent to the main window when a check by hand in the settings found one. */
export const UPDATE_FOUND = "update://found";
/** Sent to the main window by "Install" in the settings. */
export const UPDATE_INSTALL = "update://install";

export type UpdatePhase =
  | { name: "idle" }
  | { name: "checking" }
  /** Only after a check by hand: nothing newer. */
  | { name: "current" }
  | { name: "available"; version: string }
  | { name: "downloading"; version: string; ratio: number | null }
  /** Installed; the app starts again. */
  | { name: "ready"; version: string }
  | { name: "failed"; version: string | null; message: string };

/** What the plugin's Update offers, as far as the app uses it. */
export interface UpdateHandle {
  version: string;
  download(onEvent: (event: DownloadEvent) => void): Promise<void>;
  install(): Promise<void>;
  close(): Promise<void>;
}

/** Work that a restart would interrupt or lose. */
export type Busy = "running" | "unsaved" | null;

export interface UpdaterDeps {
  check(): Promise<UpdateHandle | null>;
  relaunch(): Promise<void>;
  /** Asks before restarting; true means restart anyway. */
  confirm(busy: Exclude<Busy, null>): Promise<boolean>;
}

/** Why an update failed, as a sentence for the user. */
export function failureMessage(error: unknown): string {
  const text = String((error as { message?: string })?.message ?? error);
  if (/read-only file system/i.test(text)) return t("update.error.readOnly");
  if (/permission|not permitted|denied|cancel/i.test(text)) return t("update.error.permission");
  if (/signature/i.test(text)) return t("update.error.signature");
  return t("update.error.other");
}

export class Updater {
  phase = $state<UpdatePhase>({ name: "idle" });
  private update: UpdateHandle | null = null;

  /** What may not be lost by a restart; set by the main window. */
  busy: () => Busy = () => null;
  /** Writes pending edits before the restart; set by the main window. */
  beforeRestart: () => Promise<void> = async () => {};

  constructor(private deps: UpdaterDeps) {}

  get version(): string | null {
    const p = this.phase;
    return "version" in p ? p.version : null;
  }

  /**
   * Asks for a newer version. Quiet at launch: a failure there (offline,
   * GitHub unreachable) shows nothing. By hand it says what came out.
   */
  async check(quiet: boolean): Promise<void> {
    const p = this.phase.name;
    if (p === "checking" || p === "downloading" || p === "ready") return;
    // Already offered: a quiet check again (from the settings) changes nothing.
    if (quiet && (p === "available" || p === "failed") && this.update) return;
    this.phase = { name: "checking" };
    try {
      const update = await this.deps.check();
      await this.update?.close().catch(() => {});
      this.update = update;
      if (update) {
        this.phase = { name: "available", version: update.version };
        announce(t("update.available", { version: update.version }));
      } else {
        this.phase = quiet ? { name: "idle" } : { name: "current" };
      }
    } catch (error) {
      console.warn("update check failed", error);
      this.phase = quiet ? { name: "idle" } : { name: "failed", version: null, message: t("update.error.check") };
    }
  }

  /**
   * "Install" in the settings: the main window may not know the update
   * yet (no check at launch), so it looks first, then installs as usual.
   */
  async installRequested(): Promise<void> {
    if (!this.update) await this.check(true);
    await this.install();
  }

  /** Downloads, installs and restarts; asks first if work would be lost. */
  async install(): Promise<void> {
    const update = this.update;
    const p = this.phase;
    if (!update || (p.name !== "available" && p.name !== "failed")) return;
    const busy = this.busy();
    if (busy && !(await this.deps.confirm(busy))) return;
    const version = update.version;
    this.phase = { name: "downloading", version, ratio: null };
    announce(t("update.downloading", { version, percent: "" }).trim());
    try {
      await this.beforeRestart();
      let total = 0;
      let received = 0;
      await update.download((event) => {
        if (event.event === "Started") total = event.data.contentLength ?? 0;
        else if (event.event === "Progress") {
          received += event.data.chunkLength;
          if (total > 0) this.phase = { name: "downloading", version, ratio: Math.min(received / total, 1) };
        }
      });
      await update.install();
      this.phase = { name: "ready", version };
      announce(t("update.restarting"));
      await this.deps.relaunch();
    } catch (error) {
      console.warn("update failed", error);
      const message = failureMessage(error);
      this.phase = { name: "failed", version, message };
      announce(message);
    }
  }
}

const tauriDeps: UpdaterDeps = {
  check: () => (isTauri() ? check() : Promise.resolve(null)),
  relaunch,
  confirm: (busy) =>
    ask(t(busy === "running" ? "update.busy.running" : "update.busy.unsaved"), {
      title: t("update.busy.title"),
      kind: "warning",
      okLabel: t("update.busy.confirm"),
      cancelLabel: t("update.busy.cancel"),
    }),
};

export const updater = new Updater(tauriDeps);
