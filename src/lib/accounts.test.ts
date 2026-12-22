import { describe, expect, it } from "vitest";
import { displayPath, errorText } from "./accounts.svelte";

describe("displayPath", () => {
  it("shows the home folder as ~", () => {
    expect(displayPath("/Users/soeren/Bilder/Fotos 2019", "/Users/soeren")).toBe("~/Bilder/Fotos 2019");
    expect(displayPath("/Users/soeren", "/Users/soeren/")).toBe("~");
  });

  it("leaves other paths alone", () => {
    expect(displayPath("/Volumes/Backup/Fotos", "/Users/soeren")).toBe("/Volumes/Backup/Fotos");
    expect(displayPath("/Users/soerenk/Fotos", "/Users/soeren")).toBe("/Users/soerenk/Fotos");
    expect(displayPath("/Users/soeren/Fotos", null)).toBe("/Users/soeren/Fotos");
  });
});

describe("errorText", () => {
  it("turns unknown errors into the general text", () => {
    expect(errorText("notAllowed")).not.toBe(errorText("failed"));
    expect(errorText("Some raw rclone message")).toBe(errorText("failed"));
    expect(errorText(new Error("x"))).toBe(errorText("failed"));
  });
});
