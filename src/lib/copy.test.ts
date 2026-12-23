import { describe, expect, it } from "vitest";
import { copyErrorText, share, timeLeft, type Progress } from "./copy.svelte";

const progress: Progress = {
  phase: "copying",
  bytes: 25,
  totalBytes: 100,
  files: 1,
  totalFiles: 4,
  speed: 10,
  eta: 8,
  failed: 0,
  slow: false,
  retryIn: null,
};

describe("share", () => {
  it("goes by bytes, by files without bytes, and is whole when done", () => {
    expect(share(progress)).toBe(0.25);
    expect(share({ ...progress, totalBytes: 0, bytes: 0 })).toBe(0.25);
    expect(share({ ...progress, bytes: 150 })).toBe(1);
    expect(share({ ...progress, phase: "done", bytes: 0 })).toBe(1);
    expect(share({ ...progress, totalBytes: 0, totalFiles: 0 })).toBe(0);
  });
});

describe("timeLeft", () => {
  it("rounds to words", () => {
    expect(timeLeft(30)).toBe(timeLeft(59));
    expect(timeLeft(90)).not.toBe(timeLeft(30));
    expect(timeLeft(3 * 3600)).not.toBe(timeLeft(90));
  });
});

describe("copyErrorText", () => {
  it("never shows a raw message", () => {
    expect(copyErrorText("busy")).not.toBe(copyErrorText("failed"));
    expect(copyErrorText("socket closed")).toBe(copyErrorText("failed"));
  });
});
