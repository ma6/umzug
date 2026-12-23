// The report of a move: Rust builds it from the run journal (report.rs);
// this side shows it and saves it where the person chooses, as Markdown
// and CSV with the same name.

import { invoke } from "@tauri-apps/api/core";
import { documentDir, join } from "@tauri-apps/api/path";
import { ask, save } from "@tauri-apps/plugin-dialog";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { announce } from "./announcer.svelte";
import { i18n, t } from "./i18n/index.svelte";
import type { Level } from "./preview.svelte";

export type Status = "failed" | "differs" | "missing" | "skipped" | "unchecked" | "copied" | "existing";
export type Line = {
  source: string;
  dest: string;
  size: number;
  mtime: number;
  status: Status;
  reason: string;
  advice: string;
  method: string;
  detail: string;
};
export type Group = { status: Status; count: number; items: Line[] };
export type ReportView = {
  from: string;
  to: string;
  started: number | null;
  finished: number | null;
  level: Level;
  hash: string | null;
  checked: boolean;
  groups: Group[];
};
type Saved = { markdown: string; csv: string };

export const PROBLEMS: Status[] = ["failed", "differs", "missing"];

/** "Umzug-Bericht 2026-12-23.md", by the local date. */
export function fileName(when: Date): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${t("report.fileName")} ${when.getFullYear()}-${pad(when.getMonth() + 1)}-${pad(when.getDate())}.md`;
}

/** The folder and file name of a saved path, as people read it. */
export function savedText(saved: Saved): string {
  const parts = saved.markdown.split("/");
  const name = parts.pop() ?? saved.markdown;
  const folder = parts.pop() ?? "";
  return t("report.saved", { folder, name, csv: (saved.csv.split("/").pop() ?? "").replace(/^.*\./, ".") });
}

const ERRORS = ["missingRun", "unavailable"] as const;

export function reportErrorText(error: unknown): string {
  return t(`report.error.${ERRORS.find((k) => k === error) ?? "failed"}`);
}

class Report {
  run = $state<string | null>(null);
  view = $state<ReportView | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);
  saved = $state<Saved | null>(null);

  async load(run: string): Promise<void> {
    this.run = run;
    this.loading = true;
    this.error = null;
    this.saved = null;
    try {
      this.view = await invoke<ReportView>("report_view", { run, lang: i18n.locale });
    } catch (error) {
      this.view = null;
      this.error = reportErrorText(error);
      announce(this.error);
    } finally {
      this.loading = false;
    }
  }

  async save(): Promise<void> {
    if (!this.run) return;
    this.error = null;
    const path = await save({
      title: t("report.saveTitle"),
      defaultPath: await join(await documentDir(), fileName(new Date())),
      filters: [{ name: t("report.filter"), extensions: ["md"] }],
    });
    if (!path) return;
    const store = (replace: boolean) => invoke<Saved>("report_save", { run: this.run, path, replace, lang: i18n.locale });
    try {
      this.saved = await store(false);
    } catch (error) {
      if (error === "csvExists") {
        const csv = path.replace(/\.md$/i, "") + ".csv";
        const replace = await ask(t("report.csvExists", { name: csv.split("/").pop() ?? csv }), {
          title: t("report.saveTitle"),
          kind: "warning",
          okLabel: t("report.replace"),
          cancelLabel: t("report.cancel"),
        });
        if (!replace) return;
        try {
          this.saved = await store(true);
        } catch (again) {
          this.error = reportErrorText(again);
        }
      } else {
        this.error = reportErrorText(error);
      }
    }
    announce(this.saved ? savedText(this.saved) : (this.error ?? ""));
  }

  /** Opens the share menu of macOS below `button`. */
  async share(button: HTMLElement): Promise<void> {
    if (!this.run) return;
    this.error = null;
    const r = button.getBoundingClientRect();
    try {
      await invoke("report_share", { run: this.run, lang: i18n.locale, anchor: { x: r.x, y: r.y, width: r.width, height: r.height } });
    } catch (error) {
      this.error = reportErrorText(error);
      announce(this.error);
    }
  }

  async reveal(): Promise<void> {
    if (this.saved) await revealItemInDir(this.saved.markdown);
  }
}

export const report = new Report();
