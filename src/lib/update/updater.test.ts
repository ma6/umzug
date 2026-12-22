import { describe, expect, it, vi } from "vitest";
import type { DownloadEvent } from "@tauri-apps/plugin-updater";
import { failureMessage, Updater, type UpdateHandle, type UpdaterDeps } from "./updater.svelte";
import { t } from "../i18n/index.svelte";

function handle(version = "0.4.0", fail?: Error): UpdateHandle & { installed: boolean } {
  return {
    version,
    installed: false,
    async download(onEvent: (event: DownloadEvent) => void) {
      onEvent({ event: "Started", data: { contentLength: 100 } });
      onEvent({ event: "Progress", data: { chunkLength: 40 } });
      onEvent({ event: "Progress", data: { chunkLength: 60 } });
      onEvent({ event: "Finished" });
    },
    async install() {
      if (fail) throw fail;
      this.installed = true;
    },
    close: async () => {},
  };
}

function setup(overrides: Partial<UpdaterDeps> = {}) {
  const deps: UpdaterDeps = {
    check: vi.fn(async () => null),
    relaunch: vi.fn(async () => {}),
    confirm: vi.fn(async () => true),
    ...overrides,
  };
  return { deps, updater: new Updater(deps) };
}

describe("Updater.check", () => {
  it("stays quiet when nothing is newer at launch", async () => {
    const { updater } = setup();
    await updater.check(true);
    expect(updater.phase).toEqual({ name: "idle" });
  });

  it("says so when nothing is newer by hand", async () => {
    const { updater } = setup();
    await updater.check(false);
    expect(updater.phase).toEqual({ name: "current" });
  });

  it("offers a newer version", async () => {
    const { updater } = setup({ check: async () => handle("0.4.0") });
    await updater.check(true);
    expect(updater.phase).toEqual({ name: "available", version: "0.4.0" });
    expect(updater.version).toBe("0.4.0");
  });

  it("shows nothing when offline at launch", async () => {
    const { updater } = setup({ check: async () => Promise.reject(new Error("error sending request")) });
    await updater.check(true);
    expect(updater.phase).toEqual({ name: "idle" });
  });

  it("reports a failed check by hand", async () => {
    const { updater } = setup({ check: async () => Promise.reject(new Error("error sending request")) });
    await updater.check(false);
    expect(updater.phase).toEqual({ name: "failed", version: null, message: t("update.error.check") });
  });
});

describe("Updater.install", () => {
  it("downloads, installs and restarts", async () => {
    const update = handle();
    const { updater, deps } = setup({ check: async () => update });
    const order: string[] = [];
    updater.beforeRestart = async () => void order.push("flush");
    deps.relaunch = vi.fn(async () => void order.push("relaunch"));
    await updater.check(true);
    await updater.install();
    expect(update.installed).toBe(true);
    expect(updater.phase).toEqual({ name: "ready", version: "0.4.0" });
    expect(order).toEqual(["flush", "relaunch"]);
    expect(deps.confirm).not.toHaveBeenCalled();
  });

  it("asks first while work runs, and waits on Later", async () => {
    const update = handle();
    const { updater, deps } = setup({ check: async () => update, confirm: vi.fn(async () => false) });
    updater.busy = () => "running";
    await updater.check(true);
    await updater.install();
    expect(deps.confirm).toHaveBeenCalledWith("running");
    expect(update.installed).toBe(false);
    expect(updater.phase.name).toBe("available");
  });

  it("restarts anyway when confirmed", async () => {
    const update = handle();
    const { updater, deps } = setup({ check: async () => update });
    updater.busy = () => "unsaved";
    await updater.check(true);
    await updater.install();
    expect(deps.confirm).toHaveBeenCalledWith("unsaved");
    expect(deps.relaunch).toHaveBeenCalled();
  });

  it("keeps the version and explains a failure", async () => {
    const update = handle("0.4.0", new Error("Read-only file system (os error 30)"));
    const { updater, deps } = setup({ check: async () => update });
    await updater.check(true);
    await updater.install();
    expect(updater.phase).toEqual({ name: "failed", version: "0.4.0", message: t("update.error.readOnly") });
    expect(deps.relaunch).not.toHaveBeenCalled();
  });
});

describe("failureMessage", () => {
  it("names the cause where it is known", () => {
    expect(failureMessage(new Error("Permission denied (os error 13)"))).toBe(t("update.error.permission"));
    expect(failureMessage("signature verification failed")).toBe(t("update.error.signature"));
    expect(failureMessage(new Error("connection reset"))).toBe(t("update.error.other"));
  });
});

describe("Updater.installRequested", () => {
  it("looks for the update first when the main window does not know it", async () => {
    const update = handle("0.5.4");
    const check = vi.fn(async () => update);
    const { updater, deps } = setup({ check });
    await updater.installRequested();
    expect(check).toHaveBeenCalledTimes(1);
    expect(update.installed).toBe(true);
    expect(deps.relaunch).toHaveBeenCalled();
  });

  it("uses a known update and still asks about running work", async () => {
    const update = handle("0.5.4");
    const check = vi.fn(async () => update);
    const { updater, deps } = setup({ check, confirm: vi.fn(async () => false) });
    await updater.check(true);
    updater.busy = () => "running";
    await updater.installRequested();
    expect(check).toHaveBeenCalledTimes(1);
    expect(deps.confirm).toHaveBeenCalledWith("running");
    expect(update.installed).toBe(false);
  });

  it("does nothing when there is no update", async () => {
    const { updater, deps } = setup();
    await updater.installRequested();
    expect(deps.relaunch).not.toHaveBeenCalled();
    expect(updater.phase).toEqual({ name: "idle" });
  });
});
