// The preview of a run: Rust lists both sides and analyses them
// (preview.rs); this side shows it and holds the choices until the
// person confirms. Nothing is copied from here.

import { invoke } from "@tauri-apps/api/core";
import { announce } from "./announcer.svelte";
import { t } from "./i18n/index.svelte";

export type Group = "existing" | "forbidden" | "reserved" | "tooLong" | "symlink" | "vault" | "sharedUnreadable" | "unreadable" | "oneNote" | "shortcut";

/** Groups of whole folders (unreadable ones, shared ones): counted by folder. */
export const FOLDER_GROUPS: Group[] = ["vault", "sharedUnreadable", "unreadable", "shortcut"];

/** What a group's title counts: folders for folder groups, files otherwise. */
export function groupCount(summary: GroupSummary): number {
  return FOLDER_GROUPS.includes(summary.group) ? summary.items.length : summary.files;
}
export type Fix = "replace" | "underscore" | "skip";

export type Item = { path: string; replaced: string | null; underscored: string | null; files: number; bytes: number };
export type GroupSummary = { group: Group; files: number; bytes: number; items: Item[] };
export type PreviewView = {
  files: number;
  bytes: number;
  doneFiles: number;
  doneBytes: number;
  newFiles: number;
  newBytes: number;
  free: number | null;
  groups: GroupSummary[];
  /** The source is a OneDrive: the preview says what OneDrive keeps back. */
  onedrive: boolean;
};
export type Level = "quick" | "thorough" | "bytes";
export type Decisions = { overwrite: boolean; forbidden: Fix; reserved: Fix; verify: Level; shortcuts: boolean };
export type JobView = { bytes: number; renamed: number; skipped: number; fits: boolean };

export const DEFAULT_DECISIONS: Decisions = { overwrite: false, forbidden: "replace", reserved: "underscore", verify: "thorough", shortcuts: true };
/** Recommended first. */
export const LEVELS: Level[] = ["thorough", "quick", "bytes"];

const REACH = ["notFound", "denied", "unreachable", "unavailable"] as const;

export function previewErrorText(error: unknown): string {
  const text = String(error);
  const [side, reach] = text.split(".");
  if ((side === "source" || side === "dest") && reach !== undefined) {
    const key = REACH.find((k) => k === reach) ?? "failed";
    return t(`preview.error.${side}.${key}`);
  }
  if (text === "missingRun" || text === "unavailable") return t(`preview.error.${text}`);
  return t("preview.error.failed");
}

/** The new name an item gets under the current choice, if any. */
export function newName(item: Item, group: Group, decisions: Decisions): string | null {
  if (group === "forbidden") {
    if (decisions.forbidden === "skip") return null;
    return decisions.forbidden === "replace" ? item.replaced : item.underscored;
  }
  if (group === "reserved") return decisions.reserved === "skip" ? null : item.underscored;
  return null;
}

class PreviewState {
  run = $state<string | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);
  view = $state<PreviewView | null>(null);
  decisions = $state<Decisions>({ ...DEFAULT_DECISIONS });
  job = $state<JobView | null>(null);
  busy = $state(false);

  async build(run: string): Promise<void> {
    this.run = run;
    this.loading = true;
    this.error = null;
    this.view = null;
    this.job = null;
    this.decisions = { ...DEFAULT_DECISIONS };
    announce(t("preview.loading"));
    try {
      this.view = await invoke<PreviewView>("preview_build", { run });
      await this.decide();
    } catch (error) {
      this.error = previewErrorText(error);
      announce(this.error);
    } finally {
      this.loading = false;
    }
  }

  /** Recomputes what the choices mean (bytes, fits). */
  async decide(): Promise<void> {
    if (!this.run) return;
    try {
      this.job = await invoke<JobView>("preview_decide", { run: this.run, decisions: this.decisions });
    } catch (error) {
      this.error = previewErrorText(error);
    }
  }

  async confirm(): Promise<boolean> {
    if (!this.run) return false;
    this.busy = true;
    try {
      await invoke("preview_confirm", { run: this.run, decisions: this.decisions });
      announce(t("preview.confirmed"));
      return true;
    } catch (error) {
      this.error = previewErrorText(error);
      announce(this.error);
      return false;
    } finally {
      this.busy = false;
    }
  }
}

export const preview = new PreviewState();
