import { describe, expect, it } from "vitest";
import { destFolder, folderParts, freeName, planErrorText, reachErrorText } from "./choose.svelte";

describe("destFolder", () => {
  it("gives the folder for each kind of choice", () => {
    expect(destFolder("new", "Aus OneDrive", "Fotos")).toBe("Aus OneDrive");
    expect(destFolder("top", "Aus OneDrive", "Fotos")).toBe("");
    expect(destFolder("own", "Aus OneDrive", "Fotos")).toBe("Fotos");
  });
});

describe("freeName", () => {
  it("keeps a free name and numbers a taken one", () => {
    expect(freeName("Aus OneDrive", ["Fotos"])).toBe("Aus OneDrive");
    expect(freeName("Aus OneDrive", ["aus onedrive"])).toBe("Aus OneDrive 2");
    expect(freeName("Aus OneDrive", ["Aus OneDrive", "Aus OneDrive 2"])).toBe("Aus OneDrive 3");
  });
});

describe("folderParts", () => {
  it("splits a folder path and drops empty parts", () => {
    expect(folderParts("")).toEqual([]);
    expect(folderParts("Fotos/2019/")).toEqual(["Fotos", "2019"]);
  });
});

describe("error texts", () => {
  it("has a text for every problem Rust sends and none for raw messages", () => {
    const plan = ["missingAccount", "badFolder", "same", "destInsideSource", "sourceInsideDest"].map(planErrorText);
    expect(new Set(plan).size).toBe(5);
    expect(planErrorText("Io error")).toBe(planErrorText("failed"));
    const reach = ["notFound", "denied", "unreachable"].map(reachErrorText);
    expect(new Set(reach).size).toBe(3);
    expect(reachErrorText("dial tcp")).toBe(reachErrorText("failed"));
  });
});
