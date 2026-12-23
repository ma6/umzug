// Choosing what goes where: a source (location and folder) and a
// destination. Rust lists folders (only reading) and checks and keeps the
// plan (run.rs); this side holds the choice while it is made.

import { invoke } from "@tauri-apps/api/core";
import { announce } from "./announcer.svelte";
import { places, type Place } from "./accounts.svelte";
import { t } from "./i18n/index.svelte";

export type Side = { account: string; folder: string };
export type RunPlan = { id: string; created: number; source: Side; dest: Side };

const PLAN_ERRORS = ["missingAccount", "badFolder", "same", "destInsideSource", "sourceInsideDest", "unavailable"] as const;
const REACH_ERRORS = ["notFound", "denied", "unreachable", "unavailable"] as const;

export function planErrorText(error: unknown): string {
  const key = PLAN_ERRORS.find((k) => k === error) ?? "failed";
  return t(`choose.error.${key}`);
}

export function reachErrorText(error: unknown): string {
  const key = REACH_ERRORS.find((k) => k === error) ?? "failed";
  return t(`picker.error.${key}`);
}

/** `base`, or `base 2`, `base 3` … whichever is not taken (case ignored). */
export function freeName(base: string, taken: readonly string[]): string {
  const lower = new Set(taken.map((name) => name.toLowerCase()));
  if (!lower.has(base.toLowerCase())) return base;
  for (let n = 2; ; n++) {
    const name = `${base} ${n}`;
    if (!lower.has(name.toLowerCase())) return name;
  }
}

/** The short name of a location for the new folder: "OneDrive", or the
 * folder's own name for a folder on the Mac. */
export function shortName(place: Place): string {
  if (place.kind === "local" && place.path) return place.path.split("/").filter(Boolean).pop() ?? place.label;
  return t(`places.kind.${place.kind}`);
}

/** Folder path → its parts; "" is the top level. */
export function folderParts(folder: string): string[] {
  return folder.split("/").filter(Boolean);
}

/** Browsing the folders of one location. */
export class FolderBrowser {
  parts = $state<string[]>([]);
  entries = $state<string[]>([]);
  loading = $state(false);
  error = $state<string | null>(null);
  private ticket = 0;

  constructor(
    readonly account: string,
    start = "",
  ) {
    this.parts = folderParts(start);
  }

  get folder(): string {
    return this.parts.join("/");
  }

  async load(): Promise<void> {
    const ticket = ++this.ticket;
    this.loading = true;
    this.error = null;
    try {
      const entries = await invoke<string[]>("folders_list", { account: this.account, folder: this.folder });
      if (ticket !== this.ticket) return;
      this.entries = entries;
    } catch (error) {
      if (ticket !== this.ticket) return;
      this.entries = [];
      this.error = reachErrorText(error);
      announce(this.error);
    } finally {
      if (ticket === this.ticket) this.loading = false;
    }
  }

  open(name: string): Promise<void> {
    this.parts = [...this.parts, name];
    return this.load();
  }

  /** Back to the level with `count` parts (0 = top level). */
  goTo(count: number): Promise<void> {
    this.parts = this.parts.slice(0, count);
    return this.load();
  }
}

/** Where in the destination: a new folder, its top level, or a folder
 * the person picks. */
export type DestKind = "new" | "top" | "own";

/** The destination folder for a kind of choice; "" is the top level. */
export function destFolder(kind: DestKind, newName: string, own: string): string {
  if (kind === "new") return newName;
  if (kind === "top") return "";
  return own;
}

class Choice {
  source = $state<Side>({ account: "", folder: "" });
  destAccount = $state("");
  /** A new folder at the top of the destination is the default. */
  destKind = $state<DestKind>("new");
  newName = $state("");
  destFolder = $state("");
  error = $state<string | null>(null);
  busy = $state(false);
  plan = $state<RunPlan | null>(null);

  get dest(): Side {
    return { account: this.destAccount, folder: destFolder(this.destKind, this.newName, this.destFolder) };
  }

  /** Fills in a sensible start: the last plan, or OneDrive → Nextcloud. */
  async prepare(): Promise<void> {
    this.error = null;
    const list = places.list;
    const known = (id: string) => list.some((p) => p.id === id);
    const latest = await invoke<RunPlan | null>("run_latest").catch(() => null);
    if (latest && known(latest.source.account) && known(latest.dest.account)) {
      this.source = { ...latest.source };
      this.destAccount = latest.dest.account;
      this.destFolder = latest.dest.folder;
      this.destKind = latest.dest.folder ? "own" : "top";
      this.newName = latest.dest.folder;
      return;
    }
    if (!known(this.source.account)) {
      const first = list.find((p) => p.kind === "onedrive") ?? list[0];
      this.source = { account: first?.id ?? "", folder: "" };
    }
    if (!known(this.destAccount) || this.destAccount === this.source.account) {
      const other = list.find((p) => p.kind === "webdav-nextcloud" && p.id !== this.source.account) ?? list.find((p) => p.id !== this.source.account);
      this.destAccount = other?.id ?? "";
    }
    await this.suggestName();
  }

  /** A new folder name in the destination that is not taken yet. */
  async suggestName(): Promise<void> {
    const source = places.list.find((p) => p.id === this.source.account);
    if (!source || !this.destAccount) return;
    const base = t("choose.newName", { name: shortName(source) });
    const taken = await invoke<string[]>("folders_list", { account: this.destAccount, folder: "" }).catch(() => []);
    this.newName = freeName(base, taken);
    this.destKind = "new";
  }

  async save(): Promise<RunPlan | null> {
    this.busy = true;
    this.error = null;
    try {
      this.plan = await invoke<RunPlan>("run_create", { source: this.source, dest: this.dest });
      announce(t("choose.saved"));
      return this.plan;
    } catch (error) {
      this.error = planErrorText(error);
      announce(this.error);
      return null;
    } finally {
      this.busy = false;
    }
  }
}

export const choice = new Choice();
