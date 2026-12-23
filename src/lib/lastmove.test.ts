import { describe, expect, it } from "vitest";
import type { Place } from "./accounts.svelte";
import { lastMoveText, sideName, type LastMove } from "./lastmove.svelte";

const list: Place[] = [
  { id: "a", kind: "onedrive", label: "OneDrive", path: null, available: true, host: null, provider: null },
  { id: "b", kind: "webdav-nextcloud", label: "Nextcloud", path: null, available: true, host: "cloud.example", provider: null },
];

describe("sideName", () => {
  it("names the place and the folder in it", () => {
    expect(sideName({ account: "a", folder: "" }, list)).toBe("OneDrive");
    expect(sideName({ account: "b", folder: "Aus OneDrive/Fotos" }, list)).toBe("Nextcloud › Aus OneDrive › Fotos");
  });

  it("says so when a place is gone, without its ID", () => {
    expect(sideName({ account: "umzug_weg", folder: "" }, list)).not.toContain("umzug_weg");
  });
});

describe("lastMoveText", () => {
  const plan = { id: "r1", created: 0, source: { account: "a", folder: "" }, dest: { account: "b", folder: "Aus OneDrive" } };
  const item = (stage: LastMove["stage"]): LastMove => ({ plan, stage, copiedBytes: 0, totalBytes: 0, problems: 0 });

  it("says where the move stands", () => {
    const done = lastMoveText(item("done"), list);
    const paused = lastMoveText(item("paused"), list);
    const cut = lastMoveText(item("copying"), list);
    expect(new Set([done, paused, cut]).size).toBe(3);
    for (const text of [done, paused, cut]) expect(text).toContain("Nextcloud › Aus OneDrive");
  });
});
