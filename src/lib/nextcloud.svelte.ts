// Connecting a Nextcloud: address → (warning for http at home) → sign in
// in the browser → account in the list. Rust does the work (nextcloud.rs,
// lib.rs) and ends a login with a `nextcloud://login` event; the app
// password never reaches this side.

import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { announce } from "./announcer.svelte";
import { places, type Place } from "./accounts.svelte";
import { t } from "./i18n/index.svelte";

export type Address = { base: string; host: string; encrypted: boolean };

export type ConnectPhase =
  | { name: "idle" }
  | { name: "address"; error: string | null; busy: boolean }
  | { name: "insecure"; address: Address }
  | { name: "browser"; address: Address };

type LoginEnd = { state: "done"; place: Place } | { state: "failed"; error: string };

const ERRORS = [
  "invalid",
  "insecure",
  "notFound",
  "unreachable",
  "certificate",
  "notNextcloud",
  "maintenance",
  "expired",
  "denied",
  "failed",
] as const;

export function connectErrorText(error: unknown): string {
  const key = ERRORS.find((k) => k === error) ?? "failed";
  return t(`nextcloud.error.${key}`);
}

class Connect {
  phase = $state<ConnectPhase>({ name: "idle" });
  address = $state("");

  /** Listens for the end of logins; call once from the main window. */
  listen(): () => void {
    if (!isTauri()) return () => {};
    const stop = listen<LoginEnd>("nextcloud://login", ({ payload }) => void this.ended(payload));
    return () => void stop.then((f) => f());
  }

  open(): void {
    this.phase = { name: "address", error: null, busy: false };
  }

  async check(): Promise<void> {
    this.phase = { name: "address", error: null, busy: true };
    announce(t("nextcloud.checking"));
    try {
      const address = await invoke<Address>("nextcloud_check", { address: this.address });
      if (address.encrypted) await this.signIn(address);
      else this.phase = { name: "insecure", address };
    } catch (error) {
      this.fail(error);
    }
  }

  /** After the warning for http at home. */
  async signIn(address: Address): Promise<void> {
    try {
      await invoke("nextcloud_login_start", { address: address.base });
      this.phase = { name: "browser", address };
      announce(t("nextcloud.browser.waiting"));
    } catch (error) {
      this.fail(error);
    }
  }

  reopen(): void {
    invoke("nextcloud_login_reopen").catch((error) => this.fail(error));
  }

  cancel(): void {
    if (this.phase.name === "browser") void invoke("nextcloud_login_cancel");
    this.phase = { name: "idle" };
  }

  private async ended(end: LoginEnd): Promise<void> {
    if (this.phase.name !== "browser") return;
    if (end.state === "failed") {
      this.fail(end.error);
      return;
    }
    this.phase = { name: "idle" };
    this.address = "";
    await places.load();
    announce(t("nextcloud.done", { label: end.place.label }));
  }

  private fail(error: unknown): void {
    const text = connectErrorText(error);
    this.phase = { name: "address", error: text, busy: false };
    announce(text);
  }
}

export const connect = new Connect();
