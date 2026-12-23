// Connecting a personal OneDrive: sign in with Microsoft in the browser →
// account in the list. rclone runs the login with its own app registration
// (rclone/login.rs), Rust checks the drive (onedrive.rs) and ends a login
// with an `onedrive://login` event; the token never reaches this side.

import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { announce } from "./announcer.svelte";
import { places, type Place } from "./accounts.svelte";
import { i18n, t } from "./i18n/index.svelte";

export type OneDrivePhase = { name: "idle" } | { name: "intro" } | { name: "browser" } | { name: "failed"; error: string };

type LoginEnd = { state: "done"; place: Place } | { state: "failed"; error: string };

const ERRORS = ["busy", "unavailable", "unreachable", "certificate", "business", "denied", "expired", "failed"] as const;

export function oneDriveErrorText(error: unknown): string {
  const key = ERRORS.find((k) => k === error) ?? "failed";
  return t(`onedrive.error.${key}`);
}

class OneDriveConnect {
  phase = $state<OneDrivePhase>({ name: "idle" });

  /** Listens for the end of logins; call once from the main window. */
  listen(): () => void {
    if (!isTauri()) return () => {};
    const stop = listen<LoginEnd>("onedrive://login", ({ payload }) => void this.ended(payload));
    return () => void stop.then((f) => f());
  }

  /** Explains the sign-in first; the browser opens only with `start`. */
  begin(): void {
    this.phase = { name: "intro" };
    announce(t("onedrive.intro.title"));
  }

  async start(): Promise<void> {
    try {
      await invoke("onedrive_login_start", { lang: i18n.locale });
      this.phase = { name: "browser" };
      announce(t("onedrive.browser.waiting"));
    } catch (error) {
      this.fail(error);
    }
  }

  reopen(): void {
    invoke("onedrive_login_reopen").catch((error) => this.fail(error));
  }

  cancel(): void {
    if (this.phase.name === "browser") void invoke("onedrive_login_cancel");
    this.phase = { name: "idle" };
  }

  private async ended(end: LoginEnd): Promise<void> {
    if (this.phase.name !== "browser") return;
    if (end.state === "failed") {
      this.fail(end.error);
      return;
    }
    this.phase = { name: "idle" };
    await places.load();
    announce(t("onedrive.done", { label: end.place.label }));
  }

  private fail(error: unknown): void {
    const text = oneDriveErrorText(error);
    this.phase = { name: "failed", error: text };
    announce(text);
  }
}

export const onedrive = new OneDriveConnect();
