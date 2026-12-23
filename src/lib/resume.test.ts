import { describe, expect, it } from "vitest";
import type { Place } from "./accounts.svelte";
import { sideName } from "./resume.svelte";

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
