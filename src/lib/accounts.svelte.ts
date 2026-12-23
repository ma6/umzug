// Places: the accounts and folders on the Mac that Umzug copies between.
// The list lives in Rust (accounts.json and the keychain); this module only
// shows it, adds folders through the system dialog and removes entries.
// Removing never touches the folder or its files.

import { invoke, isTauri } from "@tauri-apps/api/core";
import { homeDir } from "@tauri-apps/api/path";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { announce } from "./announcer.svelte";
import { t } from "./i18n/index.svelte";

export type PlaceKind = "local" | "onedrive" | "webdav-nextcloud";

export type Place = {
  id: string;
  kind: PlaceKind;
  label: string;
  /** The folder, for a folder on the Mac. */
  path: string | null;
  /** False if the folder is gone (moved, renamed, drive not attached). */
  available: boolean;
  /** The server, for a cloud account. */
  host: string | null;
  /** A known provider whose limits cannot be changed. */
  provider: "hetzner" | "magenta" | null;
};

/** Error keys Rust sends; anything else counts as "failed". */
const ERRORS = ["missing", "notAFolder", "notAllowed", "unavailable", "failed"] as const;

export function errorText(error: unknown): string {
  const key = ERRORS.find((k) => k === error) ?? "failed";
  return t(`places.error.${key}`);
}

/** A path as people know it: the home folder as "~". */
export function displayPath(path: string, home: string | null): string {
  if (!home) return path;
  const base = home.replace(/\/+$/, "");
  if (path === base) return "~";
  return path.startsWith(`${base}/`) ? `~${path.slice(base.length)}` : path;
}

class Places {
  list = $state<Place[]>([]);
  loaded = $state(false);
  /** The text of the last problem, shown until the next action. */
  error = $state<string | null>(null);
  home = $state<string | null>(null);

  async load(): Promise<void> {
    if (!isTauri()) return;
    try {
      this.home ??= await homeDir().catch(() => null);
      this.list = await invoke<Place[]>("accounts_list");
    } catch (error) {
      this.error = errorText(error);
    } finally {
      this.loaded = true;
    }
  }

  async addFolder(): Promise<void> {
    this.error = null;
    const path = await open({ directory: true, multiple: false, title: t("places.chooseFolder") });
    if (typeof path !== "string") return;
    try {
      const place = await invoke<Place>("account_add_folder", { path });
      const known = this.list.some((p) => p.id === place.id);
      await this.load();
      announce(t(known ? "places.already" : "places.added", { label: place.label }));
    } catch (error) {
      this.error = errorText(error);
      announce(this.error);
    }
  }

  async remove(place: Place): Promise<void> {
    this.error = null;
    const message = place.kind === "local" ? "places.removeConfirm.message" : "places.removeConfirm.messageAccount";
    const confirmed = await ask(t(message), {
      title: t("places.removeConfirm.title", { label: place.label }),
      kind: "info",
      okLabel: t("places.removeConfirm.ok"),
      cancelLabel: t("places.removeConfirm.cancel"),
    });
    if (!confirmed) return;
    try {
      await invoke("account_remove", { id: place.id });
      await this.load();
      announce(t("places.removed", { label: place.label }));
    } catch (error) {
      this.error = errorText(error);
      announce(this.error);
    }
  }
}

export const places = new Places();
