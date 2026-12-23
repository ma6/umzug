import { describe, expect, it } from "vitest";
import { copyErrorText, endProgress, share, timeLeft, verifiedText, type Progress, type Summary } from "./copy.svelte";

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
    expect(copyErrorText("verify.unreachable")).not.toBe(copyErrorText("unreachable"));
    expect(copyErrorText("verify.whatever")).toBe(copyErrorText("verify.failed"));
    expect(copyErrorText("interrupted")).not.toBe(copyErrorText("failed"));
  });
});

describe("verifiedText", () => {
  const summary: Summary = { level: "thorough", hash: "sha1", same: 3, differs: 0, missing: 0, skipped: 1, failed: 0, sizeOnly: 0 };
  it("names the level, or the problems first", () => {
    expect(verifiedText(summary)).not.toBe(verifiedText({ ...summary, level: "quick" }));
    expect(verifiedText({ ...summary, differs: 1 })).toBe(verifiedText({ ...summary, missing: 1, level: "bytes" }));
  });
});

describe("endProgress", () => {
  const copied: Progress = { ...progress, phase: "done", bytes: 100, files: 4 };
  const check: Progress = { ...progress, phase: "verifying", bytes: 0, totalBytes: 0, files: 0, totalFiles: 0 };
  const ok = { paused: false, error: null };

  it("shows the copy figures in full once the run is done, not the check", () => {
    const end = endProgress(check, copied, ok);
    expect(end?.phase).toBe("done");
    expect(end?.files).toBe(4);
    expect(share(end!)).toBe(1);
    expect(end?.eta).toBeNull();
  });

  it("shows nothing old when the run ends without a copy figure", () => {
    expect(endProgress(check, null, ok)).toBeNull();
  });

  it("drops a check that no longer runs after a pause or an error", () => {
    expect(endProgress(check, copied, { paused: true, error: null })).toBe(copied);
    expect(endProgress(check, null, { paused: false, error: "failed" })).toBeNull();
    expect(endProgress(progress, progress, { paused: true, error: null })).toBe(progress);
  });
});
