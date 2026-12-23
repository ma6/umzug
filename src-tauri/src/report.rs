//! The report of a run: what became of each file, why, and what to do.
//! Built from the run journal (`runs/<id>/`), never from rclone directly,
//! so it can be built again at any time. Two forms:
//!
//! - **Markdown** (`bericht.md`) for people: the numbers, then every file
//!   but those already there: problems first, each with what to do, then
//!   what was skipped and what was copied.
//! - **CSV** (`bericht.csv`) with every file, for a spreadsheet: UTF-8 with
//!   BOM, comma (RFC 4180), dates in ISO 8601 (UTC).
//!
//! No secrets: account names only, and every text passes the redactor once
//! more. The texts are here, in German and English like the menu, so the
//! report can be written without a window.

use crate::accounts::Accounts;
use crate::copy::{Failure, Outcome};
pub use crate::menu::Lang;
use crate::preview::{nfc, Group, Job, Preview};
use crate::rclone::Redactor;
use crate::run::{RunPlan, Runs, Side, State};
use crate::verify::{Level, Verdict, Verified};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const MARKDOWN: &str = "bericht.md";
pub const CSV: &str = "bericht.csv";

/// A short-lived rclone account for the run's folder, so the report can go
/// to the destination with `copyfile` like any file. Only read.
const REPORT_REMOTE: &str = "umzug_report";

/// What became of a file. The keys are fixed: they are the CSV's `status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// Could not be copied.
    Failed,
    /// In the destination, but not the same, says the check.
    Differs,
    /// Not in the destination, says the check.
    Missing,
    /// Not copied, as chosen in the preview.
    Skipped,
    /// Copied, but not checked (the check did not run to the end).
    Unchecked,
    /// Copied and checked.
    Copied,
    /// In the destination already before this run.
    Existing,
}

impl Status {
    /// Problems first, then what was skipped, then the rest.
    pub const ALL: [Status; 7] = [Status::Failed, Status::Differs, Status::Missing, Status::Skipped, Status::Unchecked, Status::Copied, Status::Existing];

    pub fn key(self) -> &'static str {
        match self {
            Status::Failed => "failed",
            Status::Differs => "differs",
            Status::Missing => "missing",
            Status::Skipped => "skipped",
            Status::Unchecked => "unchecked",
            Status::Copied => "copied",
            Status::Existing => "existing",
        }
    }

    pub fn is_problem(self) -> bool {
        matches!(self, Status::Failed | Status::Differs | Status::Missing)
    }
}

/// One file (or skipped folder) in the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub source: String,
    pub dest: String,
    pub size: u64,
    /// Seconds since 1970 in the source; 0 if unknown.
    pub mtime: i64,
    pub status: Status,
    /// Why, in plain words; empty when there is nothing to say.
    pub reason: String,
    /// What to do; empty when nothing is to do.
    pub advice: String,
    /// How it was checked: `size` or a checksum kind.
    pub method: String,
    /// rclone's own error text (redacted), for someone helping; only in
    /// the CSV.
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub from: String,
    pub to: String,
    pub started: Option<u64>,
    pub finished: Option<u64>,
    pub level: Level,
    /// The checksum kind used, if any.
    pub hash: Option<String>,
    /// Whether the check ran to the end.
    pub checked: bool,
    /// Files not listed one by one because the check did not run (their
    /// names are known only to the check).
    pub unlisted: u64,
    pub lines: Vec<Line>,
}

impl Report {
    pub fn count(&self, status: Status) -> u64 {
        let listed = self.lines.iter().filter(|l| l.status == status).count() as u64;
        if status == Status::Unchecked { listed + self.unlisted } else { listed }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ReportError {
    /// No confirmed run with this id.
    MissingRun,
    /// A file could not be written.
    Failed,
    /// Saving would replace a CSV the person did not agree to replace.
    CsvExists,
}

impl std::fmt::Display for ReportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "report: {self:?}")
    }
}

impl std::error::Error for ReportError {}

/// Texts of the report in one language.
struct Texts {
    title: &'static str,
    from: &'static str,
    to: &'static str,
    time: &'static str,
    check: &'static str,
    unknown_place: &'static str,
    levels: [&'static str; 3],
    not_checked: &'static str,
    status: [&'static str; 7],
    status_hint: [&'static str; 7],
    csv_note: &'static str,
    no_secrets: &'static str,
    // Reasons and what to do.
    groups: [(&'static str, &'static str); 10],
    /// Why a file could not be copied and what to do, by `Kind`.
    failures: [(&'static str, &'static str); 7],
    differs: &'static str,
    missing: &'static str,
    unchecked: &'static str,
}

fn texts(lang: Lang) -> Texts {
    match lang {
        Lang::De => Texts {
            title: "Umzug-Bericht",
            from: "Von",
            to: "Nach",
            time: "Zeitraum",
            check: "Prüfung",
            unknown_place: "ein Speicherort, der nicht mehr verbunden ist",
            levels: ["Schnell (Größe und Datum)", "Gründlich (Größe und Prüfsumme)", "Byte für Byte"],
            not_checked: "Die Prüfung lief nicht bis zum Ende.",
            status: ["Nicht kopiert", "Im Ziel anders", "Fehlt im Ziel", "Übersprungen", "Nicht geprüft", "Kopiert und geprüft", "War schon da"],
            status_hint: [
                "Diese Dateien konnten nicht kopiert werden.",
                "Diese Dateien sind im Ziel, aber nicht gleich.",
                "Diese Dateien fehlen im Ziel.",
                "Diese Dateien und Ordner hat Umzug nicht kopiert. Bei jeder steht, warum.",
                "Diese Dateien sind kopiert, aber nicht geprüft.",
                "",
                "",
            ],
            csv_note: "Alle Dateien, auch die, die schon da waren, stehen als Tabelle in der CSV-Datei mit demselben Namen.",
            no_secrets: "Der Bericht enthält die Namen deiner Dateien, aber keine Passwörter.",
            groups: [
                ("Im Ziel gibt es schon eine andere Datei mit diesem Namen.", "Sie ist geblieben, wie in der Vorschau gewählt. Willst du sie ersetzen, starte den Umzug noch einmal und wähle „Überschreiben“."),
                ("Der Name enthält Zeichen, die das Ziel nicht erlaubt.", "Benenne die Datei in der Quelle um, oder wähle in der Vorschau „Ähnliche Zeichen verwenden“."),
                ("Der Name ist im Ziel nicht erlaubt.", "Benenne die Datei in der Quelle um, oder wähle in der Vorschau einen anderen Namen."),
                ("Der Name ist für das Ziel zu lang.", "Kürze den Namen in der Quelle und starte den Umzug noch einmal."),
                ("Das ist eine Verknüpfung auf deinem Mac.", "Kopiere bei Bedarf das Original."),
                ("Das ist dein persönlicher Tresor in OneDrive. Umzug kann ihn nicht lesen.", "Öffne den Tresor auf onedrive.com, lade die Dateien darin herunter und lege sie selbst in dein Ziel."),
                ("Diesen Ordner hat jemand mit dir geteilt, aber OneDrive gibt ihn an Umzug nicht heraus.", "Öffne den Ordner auf onedrive.com, lade die Dateien herunter und lege sie selbst in dein Ziel."),
                ("Diesen Ordner konnte Umzug nicht lesen.", "Prüfe, ob du den Ordner in der Quelle öffnen kannst, und starte den Umzug dann noch einmal."),
                ("Das ist ein OneNote-Notizbuch. OneDrive gibt es nicht als Datei heraus.", "Öffne das Notizbuch in OneNote und exportiere es, oder lass es in OneDrive."),
                ("Diesen Ordner hat jemand mit dir geteilt. Du hast in der Vorschau gewählt, ihn wegzulassen.", "Willst du ihn doch kopieren, starte den Umzug noch einmal und wähle „Mitkopieren“."),
            ],
            failures: [
                ("Die Datei ist größer, als dein Anbieter erlaubt.", "Teile sie auf oder lege sie anders ab."),
                ("Im Ziel ist kein Platz mehr.", "Schaffe Platz und starte den Umzug dann noch einmal."),
                ("Die Datei war im Ziel gerade gesperrt.", "Starte den Umzug noch einmal. Umzug versucht dann nur diese Datei."),
                ("Der Anbieter hat den Zugriff verweigert.", "Verbinde den Speicherort neu und starte den Umzug dann noch einmal."),
                ("Umzug konnte den Anbieter nicht erreichen.", "Prüfe dein Internet und starte den Umzug dann noch einmal."),
                ("Die Verbindung brach beim Übertragen kurz ab.", "Starte den Umzug noch einmal. Umzug versucht dann nur diese Datei."),
                ("Umzug weiß nicht genau, woran es lag.", "Starte den Umzug noch einmal. Umzug versucht dann nur diese Datei."),
            ],
            differs: "Starte den Umzug noch einmal und wähle in der Vorschau „Überschreiben“, damit Umzug sie neu kopiert.",
            missing: "Starte den Umzug noch einmal. Umzug kopiert dann, was fehlt.",
            unchecked: "Starte den Umzug noch einmal, dann prüft Umzug diese Dateien.",
        },
        Lang::En => Texts {
            title: "Umzug report",
            from: "From",
            to: "To",
            time: "Time",
            check: "Check",
            unknown_place: "a location that is no longer connected",
            levels: ["Quick (size and date)", "Thorough (size and checksum)", "Byte for byte"],
            not_checked: "The check did not run to the end.",
            status: ["Not copied", "Different in the destination", "Missing in the destination", "Skipped", "Not checked", "Copied and checked", "Already there"],
            status_hint: [
                "These files could not be copied.",
                "These files are in the destination, but not the same.",
                "These files are missing in the destination.",
                "Umzug did not copy these files and folders. Each says why.",
                "These files are copied, but not checked.",
                "",
                "",
            ],
            csv_note: "All files, also those that were already there, are in the CSV file with the same name, as a table.",
            no_secrets: "The report contains the names of your files, but no passwords.",
            groups: [
                ("The destination has a different file with this name.", "It was kept, as chosen in the preview. To replace it, start the move again and choose “Overwrite”."),
                ("The name contains characters the destination does not allow.", "Rename the file in the source, or choose “Use similar characters” in the preview."),
                ("The name is not allowed in the destination.", "Rename the file in the source, or choose another name in the preview."),
                ("The name is too long for the destination.", "Shorten the name in the source and start the move again."),
                ("This is a link on your Mac.", "Copy the original if you need it."),
                ("This is your Personal Vault in OneDrive. Umzug cannot read it.", "Open the vault on onedrive.com, download the files in it and put them into your destination yourself."),
                ("Someone shared this folder with you, but OneDrive does not hand it out to Umzug.", "Open the folder on onedrive.com, download the files and put them into your destination yourself."),
                ("Umzug could not read this folder.", "Check that you can open the folder in the source, then start the move again."),
                ("This is a OneNote notebook. OneDrive does not hand it out as a file.", "Open the notebook in OneNote and export it, or leave it in OneDrive."),
                ("Someone shared this folder with you. You chose to leave it out in the preview.", "To copy it after all, start the move again and choose “Copy as well”."),
            ],
            failures: [
                ("The file is larger than your provider allows.", "Split it or store it another way."),
                ("The destination has no space left.", "Make space, then start the move again."),
                ("The file was locked in the destination.", "Start the move again. Umzug then tries only this file."),
                ("The provider refused access.", "Connect the location again, then start the move again."),
                ("Umzug could not reach the provider.", "Check your internet, then start the move again."),
                ("The connection dropped briefly during the transfer.", "Start the move again. Umzug then tries only this file."),
                ("Umzug does not know exactly what went wrong.", "Start the move again. Umzug then tries only this file."),
            ],
            differs: "Start the move again and choose “Overwrite” in the preview, so Umzug copies it anew.",
            missing: "Start the move again. Umzug then copies what is missing.",
            unchecked: "Start the move again, then Umzug checks these files.",
        },
    }
}

fn group_index(group: Group) -> usize {
    match group {
        Group::Existing => 0,
        Group::Forbidden => 1,
        Group::Reserved => 2,
        Group::TooLong => 3,
        Group::Symlink => 4,
        Group::Vault => 5,
        Group::SharedUnreadable => 6,
        Group::Unreadable => 7,
        Group::OneNote => 8,
        Group::Shortcut => 9,
    }
}

/// Kinds of failure, in the order of `Texts::failures`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    TooLarge,
    Full,
    Locked,
    Denied,
    Offline,
    /// The connection broke off mid-transfer (the internet itself worked).
    Dropped,
    Unknown,
}

/// The kind of failure, from rclone's reason.
pub fn kind(reason: &str) -> Kind {
    let text = reason.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| text.contains(w));
    if has(&["413", "too large", "entity too large", "maximum upload", "file size"]) {
        Kind::TooLarge
    } else if has(&["507", "insufficient storage", "quota", "no space"]) {
        Kind::Full
    } else if has(&["423", "locked"]) {
        Kind::Locked
    } else if has(&["401", "403", "unauthorized", "forbidden", "invalid_grant"]) {
        Kind::Denied
    } else if has(&["goaway", "connection reset", "broken pipe", "eof", "stream error", "connection closed"]) {
        Kind::Dropped
    } else if crate::run::reach(reason) == crate::run::Reach::Unreachable {
        Kind::Offline
    } else {
        Kind::Unknown
    }
}

/// Why a file could not be copied, in plain words, from rclone's reason.
pub fn cause(lang: Lang, reason: &str) -> &'static str {
    texts(lang).failures[kind(reason) as usize].0
}

/// What to do about a file that could not be copied, from rclone's reason.
pub fn advice(lang: Lang, reason: &str) -> &'static str {
    texts(lang).failures[kind(reason) as usize].1
}

fn side_name(accounts: &Accounts, side: &Side, t: &Texts) -> String {
    let name = accounts.get(&side.account).map(|a| a.label).unwrap_or_else(|| t.unknown_place.to_owned());
    if side.folder.is_empty() { name } else { format!("{name} › {}", side.folder.split('/').collect::<Vec<_>>().join(" › ")) }
}

/// Builds the report of run `id` from its journal.
pub fn build(runs: &Runs, accounts: &Accounts, redactor: &Redactor, id: &str, lang: Lang) -> Result<Report, ReportError> {
    let plan: RunPlan = runs.plan(id).map_err(|_| ReportError::MissingRun)?;
    let job: Job = runs.read(id, "job.json").map_err(|_| ReportError::MissingRun)?;
    let preview: Option<Preview> = runs.read(id, "preview.json").ok();
    let failures: Vec<Failure> = runs.read::<Outcome>(id, crate::run::COPIED).map(|o| o.failures).unwrap_or_default();
    let verified: Option<Verified> = runs.read(id, crate::run::VERIFIED).ok();
    let state: Option<State> = runs.state(id);
    let level = runs.read::<crate::preview::Decisions>(id, "decisions.json").map(|d| d.verify).unwrap_or_default();
    let t = texts(lang);
    let done: HashSet<String> = preview.iter().flat_map(|p| p.done.iter()).map(|p| nfc(p)).collect();
    let redact = |text: &str| redactor.apply(text);

    let mut lines = Vec::new();
    let mut unlisted = 0;
    match &verified {
        Some(verified) => {
            for file in &verified.files {
                let detail = redact(file.reason.as_deref().unwrap_or_default());
                let (status, reason, advice) = match file.verdict {
                    Verdict::Same if done.contains(&nfc(&file.source)) => (Status::Existing, "", ""),
                    Verdict::Same => (Status::Copied, "", ""),
                    Verdict::Skipped => {
                        let (why, what) = t.groups[group_index(file.group.unwrap_or(Group::Existing))];
                        (Status::Skipped, why, what)
                    }
                    Verdict::Failed => (Status::Failed, cause(lang, &detail), advice(lang, &detail)),
                    Verdict::Differs if detail.is_empty() => (Status::Differs, "", t.differs),
                    Verdict::Differs => (Status::Differs, cause(lang, &detail), t.differs),
                    Verdict::Missing => (Status::Missing, "", t.missing),
                };
                lines.push(Line {
                    source: file.source.clone(),
                    dest: file.dest.clone(),
                    size: file.size,
                    mtime: file.mtime,
                    status,
                    reason: reason.to_owned(),
                    advice: advice.to_owned(),
                    method: file.method.clone().unwrap_or_default(),
                    detail,
                });
            }
            // Folders that could not be listed have no files in the check.
            for (path, group) in job.skipped.iter().filter(|(_, g)| g.is_unreadable()) {
                let (why, what) = t.groups[group_index(*group)];
                lines.push(Line {
                    source: path.clone(),
                    dest: path.clone(),
                    size: 0,
                    mtime: 0,
                    status: Status::Skipped,
                    reason: why.to_owned(),
                    advice: what.to_owned(),
                    method: String::new(),
                    detail: String::new(),
                });
            }
        }
        None => {
            // Without the check only some names are known: what was done
            // already, skipped or failed. The rest is counted.
            let line = |source: &str, size: u64, status: Status, reason: &str, advice: &str, detail: String| Line {
                source: source.to_owned(),
                dest: job.renamed.iter().find(|(from, _)| from == source).map(|(_, to)| to.clone()).unwrap_or_else(|| source.to_owned()),
                size,
                mtime: 0,
                status,
                reason: reason.to_owned(),
                advice: advice.to_owned(),
                method: String::new(),
                detail,
            };
            for (path, group) in &job.skipped {
                let (why, what) = t.groups[group_index(*group)];
                let size = preview.as_ref().and_then(|p| p.affected.iter().find(|a| a.path == *path)).map(|a| a.size).unwrap_or_default();
                lines.push(line(path, size, Status::Skipped, why, what, String::new()));
            }
            for failure in &failures {
                let detail = redact(&failure.reason);
                lines.push(line(&failure.path, 0, Status::Failed, cause(lang, &detail), advice(lang, &detail), detail));
            }
            for path in preview.iter().flat_map(|p| p.done.iter()) {
                lines.push(line(path, 0, Status::Existing, "", "", String::new()));
            }
            let total = preview.as_ref().map(|p| p.files).unwrap_or_default();
            let named = lines.iter().filter(|l| l.status != Status::Skipped).count() as u64;
            let skipped_files: u64 = preview
                .as_ref()
                .map(|p| p.affected.iter().filter(|a| job.skipped.iter().any(|(s, _)| a.path == *s || a.path.starts_with(&format!("{s}/")))).count() as u64)
                .unwrap_or_default();
            unlisted = total.saturating_sub(named + skipped_files);
        }
    }
    lines.sort_by(|a, b| (a.status, &a.source).cmp(&(b.status, &b.source)));

    Ok(Report {
        from: side_name(accounts, &plan.source, &t),
        to: side_name(accounts, &plan.dest, &t),
        started: state.as_ref().map(|s| s.started),
        finished: state.as_ref().and_then(|s| s.finished),
        level,
        hash: verified.as_ref().and_then(|v| v.summary.hash.clone()),
        checked: verified.is_some(),
        unlisted,
        lines,
    })
}

/// Local date and time as `2026-12-23 10:58`, for people.
fn local_time(seconds: u64) -> String {
    #[cfg(unix)]
    {
        let t = seconds as libc::time_t;
        // SAFETY: localtime_r only writes into the struct it is given.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        if !unsafe { libc::localtime_r(&t, &mut tm) }.is_null() {
            return format!("{:04}-{:02}-{:02} {:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min);
        }
    }
    let iso = iso_time(seconds as i64);
    format!("{} {} UTC", &iso[..10], &iso[11..16])
}

/// ISO 8601 in UTC, `2020-09-13T12:26:40Z`; empty for 0 (unknown).
pub fn iso_time(seconds: i64) -> String {
    if seconds == 0 {
        return String::new();
    }
    let days = seconds.div_euclid(86_400);
    let secs = seconds.rem_euclid(86_400);
    // Days to civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", secs / 3600, secs % 3600 / 60, secs % 60)
}

/// A path for Markdown: in backticks, long enough to hold any backtick in
/// the name.
fn code(path: &str) -> String {
    let mut fence = "`".to_owned();
    while path.contains(&fence) {
        fence.push('`');
    }
    let pad = if path.starts_with('`') || path.ends_with('`') { " " } else { "" };
    format!("{fence}{pad}{path}{pad}{fence}")
}

fn size_text(bytes: u64, lang: Lang) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    let text = if unit == 0 { format!("{bytes}") } else { format!("{value:.1}") };
    let text = if lang == Lang::De { text.replace('.', ",") } else { text };
    format!("{text} {}", UNITS[unit])
}

pub fn markdown(report: &Report, lang: Lang) -> String {
    let t = texts(lang);
    let mut out = format!("# {}\n\n", t.title);
    out.push_str(&format!("- **{}:** {}\n", t.from, report.from));
    out.push_str(&format!("- **{}:** {}\n", t.to, report.to));
    if let Some(started) = report.started {
        let end = report.finished.map(local_time).unwrap_or_default();
        out.push_str(&format!("- **{}:** {} – {}\n", t.time, local_time(started), end));
    }
    let level = t.levels[match report.level {
        Level::Quick => 0,
        Level::Thorough => 1,
        Level::Bytes => 2,
    }];
    let hash = report.hash.as_deref().map(|h| format!(" ({h})")).unwrap_or_default();
    out.push_str(&format!("- **{}:** {level}{hash}\n", t.check));
    if !report.checked {
        out.push_str(&format!("\n{}\n", t.not_checked));
    }
    out.push('\n');
    for (i, status) in Status::ALL.iter().enumerate() {
        let n = report.count(*status);
        if n > 0 {
            out.push_str(&format!("- {}: {n}\n", t.status[i]));
        }
    }
    for (i, status) in Status::ALL.iter().enumerate() {
        // Files that were there already are only counted (CSV has them).
        if *status == Status::Existing {
            continue;
        }
        let lines: Vec<&Line> = report.lines.iter().filter(|l| l.status == *status).collect();
        if lines.is_empty() {
            continue;
        }
        out.push_str(&format!("\n## {} ({})\n\n", t.status[i], lines.len()));
        if !t.status_hint[i].is_empty() {
            out.push_str(&format!("{}\n\n", t.status_hint[i]));
        }
        for line in &lines {
            out.push_str(&format!("- {}", code(&line.source)));
            if line.dest != line.source {
                out.push_str(&format!(" → {}", code(&line.dest)));
            }
            if line.size > 0 {
                out.push_str(&format!(", {}", size_text(line.size, lang)));
            }
            if !line.reason.is_empty() {
                out.push_str(&format!("  \n  {}", line.reason.replace('\n', " ")));
            }
            if !line.advice.is_empty() {
                out.push_str(&format!("  \n  **→** {}", line.advice));
            }
            out.push('\n');
        }
    }
    if report.unlisted > 0 {
        out.push_str(&format!("\n{}\n", t.unchecked));
    }
    out.push_str(&format!("\n---\n\n{} {}\n", t.csv_note, t.no_secrets));
    out
}

/// One CSV field: quoted when needed; a leading `=`, `+`, `-`, `@`, tab or
/// return gets a `'` so a spreadsheet does not run it as a formula.
fn field(value: &str) -> String {
    let value = if value.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{value}") } else { value.to_owned() };
    if value.contains([',', '"', '\n', '\r']) || value.starts_with(' ') || value.ends_with(' ') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

pub fn csv(report: &Report) -> String {
    let mut out = String::from("\u{feff}quelle,ziel,groesse_bytes,geaendert,status,grund,was_tun,geprueft_mit,fehlertext\r\n");
    for line in &report.lines {
        let fields = [
            field(&line.source),
            field(&line.dest),
            line.size.to_string(),
            iso_time(line.mtime),
            line.status.key().to_owned(),
            field(&line.reason),
            field(&line.advice),
            field(&line.method),
            field(&line.detail.replace(['\r', '\n'], " ")),
        ];
        out.push_str(&fields.join(","));
        out.push_str("\r\n");
    }
    out
}

/// Writes the report to `runs/<id>/` (both forms).
pub fn write(runs: &Runs, accounts: &Accounts, redactor: &Redactor, id: &str, lang: Lang) -> Result<Report, ReportError> {
    let report = build(runs, accounts, redactor, id, lang)?;
    let keep = |name: &str, text: String| -> Result<(), ReportError> {
        let path = runs.file(id, name).map_err(|_| ReportError::MissingRun)?;
        crate::run::write_atomic(&path, redactor.apply(&text).as_bytes()).map_err(|e| {
            eprintln!("report: {e}");
            ReportError::Failed
        })
    };
    keep(MARKDOWN, markdown(&report, lang))?;
    keep(CSV, csv(&report))?;
    Ok(report)
}

/// The report's name in the destination, by local time:
/// `Umzug-Bericht 2026-12-23 10-58`. No `:`, which not every provider
/// allows; the time keeps it apart from an earlier report there.
pub fn dest_name(seconds: u64) -> String {
    format!("Umzug-Bericht {}", local_time(seconds).replace(':', "-"))
}

/// Copies the report of run `id` (as written by [`write`]) into the
/// destination folder of the run as `<name>.md` and `<name>.csv`. Never
/// replaces a file there (`IgnoreExisting`). The source is not touched.
pub fn put_in_dest(rclone: &crate::rclone::Rclone, accounts: &Accounts, runs: &Runs, id: &str, name: &str) -> Result<(), ReportError> {
    use serde_json::json;
    let plan = runs.plan(id).map_err(|_| ReportError::MissingRun)?;
    let dir = runs.file(id, MARKDOWN).map_err(|_| ReportError::MissingRun)?.parent().map(Path::to_path_buf).ok_or(ReportError::MissingRun)?;
    let failed = |e: crate::rclone::RcError| {
        eprintln!("report in destination: {e}");
        ReportError::Failed
    };
    accounts.ensure_active(rclone, &plan.dest.account).map_err(|e| {
        eprintln!("report in destination: {e}");
        ReportError::Failed
    })?;
    let dst_fs = accounts.fs(&plan.dest.account, &plan.dest.folder).map_err(|_| ReportError::Failed)?;
    rclone
        .call("config/create", json!({ "name": REPORT_REMOTE, "type": "local", "parameters": {}, "opt": { "nonInteractive": true } }))
        .map_err(failed)?;
    rclone.mark_source(REPORT_REMOTE);
    let src_fs = format!("{REPORT_REMOTE}:{}", dir.display());
    let result = [(MARKDOWN, "md"), (CSV, "csv")].iter().try_for_each(|(file, ext)| {
        rclone
            .call(
                "operations/copyfile",
                json!({
                    "srcFs": src_fs,
                    "srcRemote": file,
                    "dstFs": dst_fs,
                    "dstRemote": format!("{name}.{ext}"),
                    "_config": { "IgnoreExisting": true },
                }),
            )
            .map(|_| ())
            .map_err(failed)
    });
    let _ = rclone.call("config/delete", json!({ "name": REPORT_REMOTE }));
    result
}

/// Saves the report where the person chose: `path` (Markdown) and the CSV
/// with the same name next to it. An existing CSV is replaced only with
/// `replace`. Returns both paths.
pub fn save(report: &Report, redactor: &Redactor, path: &Path, replace: bool, lang: Lang) -> Result<(PathBuf, PathBuf), ReportError> {
    let md = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("md")) { path.to_path_buf() } else { path.with_extension("md") };
    let csv_path = md.with_extension("csv");
    if csv_path.exists() && !replace {
        return Err(ReportError::CsvExists);
    }
    let failed = |e: std::io::Error| {
        eprintln!("report: {e}");
        ReportError::Failed
    };
    std::fs::write(&md, redactor.apply(&markdown(report, lang))).map_err(failed)?;
    std::fs::write(&csv_path, redactor.apply(&csv(report))).map_err(failed)?;
    Ok((md, csv_path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(source: &str, status: Status) -> Line {
        Line { source: source.into(), dest: source.into(), size: 3, mtime: 1_600_000_000, status, reason: String::new(), advice: String::new(), method: String::new(), detail: String::new() }
    }

    fn report(lines: Vec<Line>) -> Report {
        Report {
            from: "OneDrive".into(),
            to: "Nextcloud › Aus OneDrive".into(),
            started: Some(1_798_019_792),
            finished: Some(1_798_019_889),
            level: Level::Thorough,
            hash: Some("sha1".into()),
            checked: true,
            unlisted: 0,
            lines,
        }
    }

    #[test]
    fn says_what_to_do_for_each_failure() {
        assert_eq!(kind("Failed to copy: 413 Request Entity Too Large nginx"), Kind::TooLarge);
        assert_eq!(kind("Failed to copy: Insufficient Storage: 507"), Kind::Full);
        assert_eq!(kind("423 Locked"), Kind::Locked);
        assert_eq!(kind("401 Unauthorized"), Kind::Denied);
        assert_eq!(kind("dial tcp: lookup x: no such host"), Kind::Offline);
        assert_eq!(kind("something odd"), Kind::Unknown);
        // From the first real move (#40).
        let goaway = "Failed to copy: Put \"https://cloud.example.org/remote.php/dav/files/x/a.pdf\": http2: Transport: cannot retry err [http2: Transport received Server's graceful shutdown GOAWAY] after Request.Body was written; define Request.GetBody to avoid this error";
        assert_eq!(kind(goaway), Kind::Dropped);
        assert_eq!(kind("read tcp 1.2.3.4:443: connection reset by peer"), Kind::Dropped);
        assert_eq!(kind("write: broken pipe"), Kind::Dropped);
        assert_eq!(kind("unexpected EOF"), Kind::Dropped);
        assert_eq!(cause(Lang::De, goaway), "Die Verbindung brach beim Übertragen kurz ab.");
        assert_eq!(advice(Lang::De, goaway), "Starte den Umzug noch einmal. Umzug versucht dann nur diese Datei.");
        assert_eq!(cause(Lang::En, "413"), "The file is larger than your provider allows.");
        assert_ne!(advice(Lang::En, "413"), advice(Lang::De, "413"));
        for lang in [Lang::De, Lang::En] {
            for (why, what) in texts(lang).failures {
                assert!(!why.is_empty() && !what.is_empty());
                assert!(!what.contains(why), "advice does not repeat the cause: {what}");
            }
        }
    }

    #[test]
    fn writes_iso_dates_in_utc() {
        assert_eq!(iso_time(1_600_000_000), "2020-09-13T12:26:40Z");
        assert_eq!(iso_time(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(iso_time(-1), "1969-12-31T23:59:59Z");
        assert_eq!(iso_time(0), "", "unknown");
        assert_eq!(crate::preview::epoch_seconds(&iso_time(1_798_019_889)), Some(1_798_019_889));
    }

    #[test]
    fn writes_a_csv_a_spreadsheet_reads_safely() {
        let mut odd = line("Komma, \"Zitat\"\nneue Zeile.txt", Status::Failed);
        odd.reason = cause(Lang::De, "413").into();
        odd.advice = advice(Lang::De, "413").into();
        odd.detail = "413 Request\nEntity Too Large".into();
        let formula = line("=SUMME(A1).txt", Status::Copied);
        let minus = line("-rf.txt", Status::Copied);
        let text = csv(&report(vec![odd, formula, minus]));
        assert!(text.starts_with("\u{feff}quelle,ziel,groesse_bytes,geaendert,status,grund,was_tun,geprueft_mit,fehlertext\r\n"));
        assert!(text.contains("\"Komma, \"\"Zitat\"\"\nneue Zeile.txt\""));
        assert!(text.contains(",3,2020-09-13T12:26:40Z,failed,\"Die Datei ist größer, als dein Anbieter erlaubt.\",Teile sie auf oder lege sie anders ab.,,413 Request Entity Too Large\r\n"), "{text}");
        assert!(text.contains("'=SUMME(A1).txt,'=SUMME(A1).txt,"));
        assert!(text.contains("'-rf.txt"));
        assert_eq!(text.matches("\r\n").count(), 4);
    }

    #[test]
    fn lists_problems_first_then_every_copied_file() {
        let mut lines: Vec<Line> = (0..1005).map(|i| line(&format!("ok {i}"), Status::Copied)).collect();
        let mut bad = line("a`b.txt", Status::Failed);
        bad.reason = "413".into();
        bad.advice = "Teile sie auf.".into();
        lines.push(bad);
        lines.extend((0..3).map(|i| line(&format!("weg {i}"), Status::Skipped)));
        lines.push(line("alt", Status::Existing));
        let mut r = report(lines);
        r.lines.sort_by(|a, b| (a.status, &a.source).cmp(&(b.status, &b.source)));
        let text = markdown(&r, Lang::De);
        assert!(text.contains("- **Von:** OneDrive"));
        assert!(text.contains("Gründlich (Größe und Prüfsumme) (sha1)"));
        assert!(text.contains("- Kopiert und geprüft: 1005"));
        assert!(text.find("## Nicht kopiert").unwrap() < text.find("## Übersprungen").unwrap());
        assert!(text.contains("- ``a`b.txt``"), "a backtick in a name");
        assert!(text.contains("**→** Teile sie auf."));
        assert!(text.find("## Übersprungen").unwrap() < text.find("## Kopiert und geprüft (1005)").unwrap());
        assert!(text.contains("- `ok 1004`, 3 B\n"), "every copied file is listed");
        assert!(text.contains("- War schon da: 1") && !text.contains("`alt`"), "files already there are only counted");
        assert!(text.contains("keine Passwörter"));
    }

    /// A run in a temporary folder, with the journal files given.
    fn journal(name: &str, verified: Option<Verified>) -> (PathBuf, Report, Report) {
        use crate::secrets::MemoryStore;
        let dir = std::env::temp_dir().join(format!("umzug-report-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Quelle")).unwrap();
        std::fs::create_dir_all(dir.join("Ziel")).unwrap();
        let accounts = Accounts::load(dir.join("data/accounts.json"), std::sync::Arc::new(MemoryStore::default())).unwrap();
        let src = accounts.add_folder(&dir.join("Quelle")).unwrap();
        let dst = accounts.add_folder(&dir.join("Ziel")).unwrap();
        let runs = Runs::new(dir.join("data/runs"));
        let plan = runs.create(&accounts, Side { account: src.id, folder: String::new() }, Side { account: dst.id, folder: "Aus Quelle".into() }).unwrap();
        let job = Job { skipped: vec![("lang".into(), Group::TooLong)], renamed: vec![("a:b".into(), "a：b".into())], ..Job::default() };
        runs.write(&plan.id, "job.json", &job).unwrap();
        let preview = Preview {
            files: 6,
            bytes: 0,
            done_files: 1,
            done_bytes: 0,
            new_files: 4,
            new_bytes: 0,
            free: None,
            groups: Vec::new(),
            affected: Vec::new(),
            done: vec!["alt".into()],
            onedrive: false,
        };
        runs.write(&plan.id, "preview.json", &preview).unwrap();
        runs.confirm(&plan.id).unwrap();
        runs.write(&plan.id, crate::run::COPIED, &Outcome { paused: false, failures: vec![Failure { path: "gross".into(), reason: "413 token=geheimes-token-123".into() }] }).unwrap();
        runs.set_stage(&plan.id, crate::run::Stage::Done).unwrap();
        if let Some(v) = &verified {
            runs.write(&plan.id, crate::run::VERIFIED, v).unwrap();
        }
        let redactor = Redactor::default();
        redactor.add("geheimes-token-123");
        let de = build(&runs, &accounts, &redactor, &plan.id, Lang::De).unwrap();
        let written = write(&runs, &accounts, &redactor, &plan.id, Lang::En).unwrap();
        for name in [MARKDOWN, CSV] {
            let text = std::fs::read_to_string(runs.file(&plan.id, name).unwrap()).unwrap();
            assert!(!text.contains("geheimes-token-123"), "{name}");
        }
        (dir, de, written)
    }

    #[test]
    fn sorts_each_file_from_the_journal() {
        use crate::verify::{Checked, Summary};
        let checked = |source: &str, dest: &str, verdict: Verdict, group: Option<Group>, reason: Option<&str>| Checked {
            source: source.into(),
            dest: dest.into(),
            size: 3,
            mtime: 1_600_000_000,
            verdict,
            method: Some("sha1".into()),
            group,
            reason: reason.map(str::to_owned),
        };
        let files = vec![
            checked("neu", "neu", Verdict::Same, None, None),
            checked("alt", "alt", Verdict::Same, None, None),
            checked("a:b", "a：b", Verdict::Same, None, None),
            checked("lang/x", "lang/x", Verdict::Skipped, Some(Group::TooLong), None),
            checked("gross", "gross", Verdict::Failed, None, Some("413 token=geheimes-token-123")),
            checked("weg", "weg", Verdict::Missing, None, None),
        ];
        let verified = Verified { summary: Summary { hash: Some("sha1".into()), ..Summary::default() }, files };
        let (dir, de, en) = journal("sorted", Some(verified));
        let status = |p: &str| de.lines.iter().find(|l| l.source == p).unwrap().status;
        assert_eq!(status("neu"), Status::Copied);
        assert_eq!(status("alt"), Status::Existing);
        assert_eq!(status("a:b"), Status::Copied);
        assert_eq!(de.lines.iter().find(|l| l.source == "a:b").unwrap().dest, "a：b");
        assert_eq!(status("lang/x"), Status::Skipped);
        assert_eq!(status("weg"), Status::Missing);
        let failed = de.lines.iter().find(|l| l.source == "gross").unwrap();
        assert_eq!(failed.status, Status::Failed);
        assert_eq!(failed.reason, cause(Lang::De, "413"));
        assert_eq!(failed.advice, advice(Lang::De, "413"));
        assert!(failed.detail.starts_with("413 token=") && !failed.detail.contains("geheimes"), "{}", failed.detail);
        let md = markdown(&de, Lang::De);
        assert!(md.contains(cause(Lang::De, "413")) && !md.contains("413 token"), "only the plain words, not rclone's text");
        assert!(csv(&de).contains(",413 token="), "rclone's text is in the CSV for someone helping");
        assert_eq!(de.lines[0].status, Status::Failed, "problems first");
        assert!(de.to.ends_with("Ziel › Aus Quelle"), "{}", de.to);
        assert!(de.checked && de.finished.is_some());
        assert_eq!(en.lines.iter().find(|l| l.source == "gross").unwrap().advice, advice(Lang::En, "413"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn names_what_it_can_when_the_check_did_not_run() {
        let (dir, de, _) = journal("unchecked", None);
        assert!(!de.checked);
        assert_eq!(de.count(Status::Failed), 1);
        assert_eq!(de.count(Status::Skipped), 1);
        assert_eq!(de.count(Status::Existing), 1);
        assert_eq!(de.count(Status::Unchecked), 4, "6 files, 1 failed, 1 there; the skipped folder has no listed files here");
        assert!(markdown(&de, Lang::De).contains("Die Prüfung lief nicht bis zum Ende."));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn names_the_report_in_the_destination_by_local_time() {
        let name = dest_name(1_798_019_889);
        assert!(name.starts_with("Umzug-Bericht 2026-12-2"), "{name}");
        assert!(!name.contains(':'), "{name}");
        assert_eq!(name.len(), "Umzug-Bericht 2026-12-23 10-58".len(), "{name}");
    }

    #[test]
    fn shows_sizes_for_people() {
        assert_eq!(size_text(999, Lang::De), "999 B");
        assert_eq!(size_text(20_971_520, Lang::De), "21,0 MB");
        assert_eq!(size_text(20_971_520, Lang::En), "21.0 MB");
    }
}
