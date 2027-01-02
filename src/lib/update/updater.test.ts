import { describe, expect, it, vi } from "vitest";
import type { DownloadEvent } from "@tauri-apps/plugin-updater";
import { failureMessage, Updater, type UpdateHandle, type UpdaterDeps } from "./updater.svelte";
import { t } from "../i18n/index.svelte";

function handle(version = "0.4.0", fail?: Error): UpdateHandle & { installed: boolean } {
  return {
    rid: 7,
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
    automatic: () => false,
    prepare: vi.fn(async () => true),
    discard: vi.fn(async () => {}),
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

describe("Updater with automatic updates", () => {
  const found = { automatic: () => true, check: async () => handle("0.4.0") };

  it("prepares a found update and leaves the restart alone", async () => {
    const { updater, deps } = setup(found);
    await updater.check(true);
    expect(deps.prepare).toHaveBeenCalledWith(7);
    expect(updater.phase).toEqual({ name: "prepared", version: "0.4.0" });
    expect(deps.relaunch).not.toHaveBeenCalled();
  });

  it("only offers it when switched off, or after a check by hand", async () => {
    const off = setup({ ...found, automatic: () => false });
    await off.updater.check(true);
    expect(off.deps.prepare).not.toHaveBeenCalled();
    const hand = setup(found);
    await hand.updater.check(false);
    expect(hand.deps.prepare).not.toHaveBeenCalled();
    expect(hand.updater.phase.name).toBe("available");
  });

  it("offers it when it can only be installed by hand or the download fails", async () => {
    for (const prepare of [async () => false, async () => Promise.reject(new Error("offline"))]) {
      const { updater } = setup({ ...found, prepare });
      await updater.check(true);
      expect(updater.phase).toEqual({ name: "available", version: "0.4.0" });
    }
  });

  it("restarts on request without downloading again, and asks first", async () => {
    const update = handle();
    const confirm = vi.fn(async () => false);
    const { updater, deps } = setup({ ...found, check: async () => update, confirm });
    updater.beforeRestart = vi.fn(async () => {});
    updater.busy = () => "unsaved";
    await updater.check(true);
    await updater.install();
    expect(deps.relaunch).not.toHaveBeenCalled();
    expect(updater.phase.name).toBe("prepared");
    confirm.mockResolvedValue(true);
    await updater.install();
    expect(updater.beforeRestart).toHaveBeenCalled();
    expect(deps.relaunch).toHaveBeenCalledTimes(1);
    expect(update.installed).toBe(false);
  });

  it("discards it when switched off, also during the download", async () => {
    let on = true;
    let finish = (_: boolean) => {};
    const prepare = () => new Promise<boolean>((resolve) => (finish = resolve));
    const { updater, deps } = setup({ ...found, automatic: () => on, prepare });
    const checking = updater.check(true);
    await vi.waitFor(() => expect(updater.phase.name).toBe("preparing"));
    on = false;
    await updater.automaticChanged();
    finish(true);
    await checking;
    expect(deps.discard).toHaveBeenCalled();
    expect(updater.phase).toEqual({ name: "available", version: "0.4.0" });
  });

  it("waits for the download when asked to install meanwhile", async () => {
    let finish = (_: boolean) => {};
    const prepare = () => new Promise<boolean>((resolve) => (finish = resolve));
    const { updater, deps } = setup({ ...found, prepare });
    void updater.check(true);
    await vi.waitFor(() => expect(updater.phase.name).toBe("preparing"));
    const installing = updater.installRequested();
    finish(true);
    await installing;
    expect(deps.relaunch).toHaveBeenCalledTimes(1);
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
