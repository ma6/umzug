//! Checking each copied file against its source, after the copy. Only
//! reads: listings, `operations/hashsum` and `operations/fsinfo`.
//!
//! - **Quick:** size and date, from the listings of both sides.
//! - **Thorough:** size and a checksum. If both sides know the same kind of
//!   checksum, it comes from the listings. Otherwise the side that does not
//!   know it is read and the checksum computed (OneDrive → Nextcloud: the
//!   destination is read and its QuickXorHash compared with OneDrive's).
//! - **Byte for byte:** both sides are read and compared by checksum.
//!
//! Files the person chose to skip, and files the copy could not copy, are
//! named as such and not checked.
//!
//! Each checksum read is added to `runs/<id>/results.jsonl` at once, so a
//! check that was stopped (pause, crash, restart) reads only what is left.

use crate::accounts::{Accounts, Kind};
use crate::copy::{Failure, Outcome, Phase, Progress};
use crate::preview::{glob_escape, nfc, Decisions, File, Group, Job};
use crate::rclone::{RcError, Rclone};
use crate::run::{RunPlan, Runs};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How thoroughly the copy is checked; the person chooses in the preview.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Quick,
    #[default]
    Thorough,
    Bytes,
}

/// What the check found for one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    /// In the destination and the same.
    Same,
    /// In the destination, but different.
    Differs,
    /// Not in the destination.
    Missing,
    /// Not copied, as chosen in the preview (reason in `group`).
    Skipped,
    /// The copy failed (reason in `reason`).
    Failed,
}

/// One file of the source and what became of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Checked {
    /// Path in the source folder.
    pub source: String,
    /// Path in the destination folder (differs when renamed).
    pub dest: String,
    pub size: u64,
    /// Modification time in the source, seconds since 1970 (0 if unknown).
    #[serde(default)]
    pub mtime: i64,
    pub verdict: Verdict,
    /// How it was checked: `"size"` or a checksum kind such as `"sha1"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<Group>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Counts per verdict.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub level: Level,
    /// The checksum kind used, if any.
    pub hash: Option<String>,
    pub same: u64,
    pub differs: u64,
    pub missing: u64,
    pub skipped: u64,
    pub failed: u64,
    /// Same by size only, because no checksum could be had.
    pub size_only: u64,
}

/// The result, kept in `runs/<id>/verified.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verified {
    pub summary: Summary,
    pub files: Vec<Checked>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum VerifyError {
    MissingJob,
    Account,
    /// A side could not be read.
    Unreachable,
    /// rclone ended in the middle (crash); the check goes on after it is
    /// started again.
    Interrupted,
    Failed,
}

impl std::fmt::Display for VerifyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "verify: {self:?}")
    }
}

impl std::error::Error for VerifyError {}

/// A listed file with its checksum, if the listing had one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub file: File,
    pub hash: Option<String>,
}

/// Which checksum to use and which sides must be read to get it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashPlan {
    pub kind: String,
    /// The side does not keep this kind: read every file.
    pub read_source: bool,
    pub read_dest: bool,
}

/// Preferred checksum kinds, strongest first among the common ones.
const PREFERRED: [&str; 5] = ["sha1", "md5", "quickxor", "sha256", "crc32"];

fn first(kinds: &[String]) -> Option<String> {
    PREFERRED.iter().find(|p| kinds.iter().any(|k| k == *p)).map(|p| (*p).to_owned()).or_else(|| kinds.first().cloned())
}

/// Picks the checksum for a level. A folder on the Mac "knows" every kind:
/// computing it there means reading the local file, which costs no
/// internet.
pub fn hash_plan(level: Level, source: (Kind, &[String]), dest: (Kind, &[String])) -> Option<HashPlan> {
    match level {
        Level::Quick => None,
        Level::Bytes => Some(HashPlan { kind: "md5".into(), read_source: true, read_dest: true }),
        Level::Thorough => {
            let common: Vec<String> = source.1.iter().filter(|k| dest.1.contains(k)).cloned().collect();
            if let Some(kind) = first(&common) {
                return Some(HashPlan { kind, read_source: false, read_dest: false });
            }
            if source.0 == Kind::Local {
                let kind = first(dest.1)?;
                return Some(HashPlan { kind, read_source: false, read_dest: false });
            }
            // The destination is read: that is the copy being checked.
            let kind = first(source.1).or_else(|| first(dest.1))?;
            let read_source = !source.1.contains(&kind);
            Some(HashPlan { read_dest: !dest.1.contains(&kind), read_source, kind })
        }
    }
}

/// Whether `path` is `prefix` or below it.
fn under(path: &str, prefix: &str) -> bool {
    path == prefix || path.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('/'))
}

/// A pair still to be compared by checksum after reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub index: usize,
    pub source: String,
    pub dest: String,
    pub size: u64,
    /// Dates of both sides, so a checksum kept from an earlier attempt is
    /// used only for the same file.
    pub source_mtime: i64,
    pub dest_mtime: i64,
}

/// Compares the listings. Returns every source file with its verdict so
/// far and the pairs whose checksums must still be read: their verdict is
/// `Same` by size until [`settle`] decides.
pub fn compare(source: &[Entry], dest: &[Entry], job: &Job, failures: &[Failure], level: Level, plan: Option<&HashPlan>) -> (Vec<Checked>, Vec<Pending>) {
    let dest: HashMap<String, &Entry> = dest.iter().map(|e| (nfc(&e.file.path), e)).collect();
    let renamed: HashMap<String, &str> = job.renamed.iter().map(|(from, to)| (nfc(from), to.as_str())).collect();
    let mut checked = Vec::with_capacity(source.len());
    let mut pending = Vec::new();
    let mut sorted: Vec<&Entry> = source.iter().collect();
    sorted.sort_by(|a, b| a.file.path.cmp(&b.file.path));
    for entry in sorted {
        let path = &entry.file.path;
        let mut item = Checked {
            source: path.clone(),
            dest: renamed.get(&nfc(path)).map(|to| (*to).to_owned()).unwrap_or_else(|| path.clone()),
            size: entry.file.size,
            mtime: entry.file.mtime,
            verdict: Verdict::Same,
            method: None,
            group: None,
            reason: None,
        };
        if let Some((_, group)) = job.skipped.iter().find(|(p, _)| under(path, p)) {
            item.verdict = Verdict::Skipped;
            item.group = Some(*group);
            checked.push(item);
            continue;
        }
        let failure = failures.iter().find(|f| nfc(&f.path) == nfc(path));
        let Some(there) = dest.get(&nfc(&item.dest)) else {
            item.verdict = if failure.is_some() { Verdict::Failed } else { Verdict::Missing };
            item.reason = failure.map(|f| f.reason.clone());
            checked.push(item);
            continue;
        };
        item.method = Some("size".into());
        let dated = entry.file.mtime != 0 && there.file.mtime != 0;
        if there.file.size != entry.file.size || (level == Level::Quick && dated && (there.file.mtime - entry.file.mtime).abs() > 1) {
            item.verdict = Verdict::Differs;
            item.reason = failure.map(|f| f.reason.clone());
            checked.push(item);
            continue;
        }
        if let Some(plan) = plan {
            match (&entry.hash, &there.hash) {
                (Some(a), Some(b)) if !plan.read_source && !plan.read_dest => {
                    item.method = Some(plan.kind.clone());
                    if !a.eq_ignore_ascii_case(b) {
                        item.verdict = Verdict::Differs;
                    }
                }
                _ => pending.push(Pending {
                    index: checked.len(),
                    source: path.clone(),
                    dest: item.dest.clone(),
                    size: entry.file.size,
                    source_mtime: entry.file.mtime,
                    dest_mtime: there.file.mtime,
                }),
            }
        }
        checked.push(item);
    }
    (checked, pending)
}

/// Decides the pending pairs from the checksums read (by path; a missing
/// one leaves the file `Same` by size).
pub fn settle(checked: &mut [Checked], pending: &[Pending], kind: &str, source: &HashMap<String, String>, dest: &HashMap<String, String>) {
    for p in pending {
        let (Some(a), Some(b)) = (source.get(&nfc(&p.source)), dest.get(&nfc(&p.dest))) else { continue };
        let item = &mut checked[p.index];
        item.method = Some(kind.to_owned());
        item.verdict = if a.eq_ignore_ascii_case(b) { Verdict::Same } else { Verdict::Differs };
    }
}

pub fn summarise(level: Level, plan: Option<&HashPlan>, files: &[Checked]) -> Summary {
    let mut summary = Summary { level, hash: plan.map(|p| p.kind.clone()), ..Summary::default() };
    for file in files {
        match file.verdict {
            Verdict::Same => {
                summary.same += 1;
                if plan.is_some() && file.method.as_deref() == Some("size") {
                    summary.size_only += 1;
                }
            }
            Verdict::Differs => summary.differs += 1,
            Verdict::Missing => summary.missing += 1,
            Verdict::Skipped => summary.skipped += 1,
            Verdict::Failed => summary.failed += 1,
        }
    }
    summary
}

/// Lists a side recursively, with checksums of `kind` if given.
/// Lists `fs`, without the folders the preview could not list (`leave_out`
/// rules): rclone would fail the whole listing on them.
fn list(rclone: &Rclone, fs: &str, kind: Option<&str>, leave_out: &[String]) -> Result<Vec<Entry>, RcError> {
    let mut opt = json!({ "recurse": true, "noMimeType": true });
    if let Some(kind) = kind {
        opt["showHash"] = json!(true);
        opt["hashTypes"] = json!([kind]);
    }
    let mut params = json!({ "fs": fs, "remote": "", "opt": opt });
    if !leave_out.is_empty() {
        params["_filter"] = json!({ "FilterRule": leave_out });
    }
    let job = rclone.call_async("operations/list", params)?;
    let status = match rclone.wait_job(job, Duration::from_millis(250)) {
        Ok(status) => status,
        Err(RcError::Job(text)) if text.contains("directory not found") => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut entries = Vec::new();
    for item in status["output"]["list"].as_array().into_iter().flatten() {
        if item["IsDir"].as_bool() == Some(true) {
            continue;
        }
        let Some(path) = item["Path"].as_str() else { continue };
        let mtime = item["ModTime"].as_str().and_then(crate::preview::epoch_seconds).unwrap_or_default();
        let hash = kind
            .and_then(|k| item["Hashes"][k].as_str())
            .filter(|h| !h.is_empty())
            .map(str::to_owned);
        entries.push(Entry { file: File { path: path.to_owned(), size: item["Size"].as_u64().unwrap_or_default(), mtime }, hash });
    }
    Ok(entries)
}

/// Which side of a run a checksum was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Which {
    Source,
    Dest,
}

/// One checksum read, as a line of `results.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Read {
    pub side: Which,
    pub path: String,
    pub size: u64,
    pub mtime: i64,
    pub kind: String,
    pub hash: String,
}

type ReadKey = (Which, String, u64, i64, String);

/// The checksums read so far. Each one is written as soon as it is read;
/// a line cut off by a crash is ignored.
#[derive(Debug, Default)]
pub struct Checkpoint {
    file: Option<std::path::PathBuf>,
    known: HashMap<ReadKey, String>,
}

impl Checkpoint {
    /// Reads the file; a missing file is an empty checkpoint.
    pub fn load(file: std::path::PathBuf) -> Checkpoint {
        let mut known = HashMap::new();
        if let Ok(text) = std::fs::read_to_string(&file) {
            for read in text.lines().filter_map(|line| serde_json::from_str::<Read>(line).ok()) {
                known.insert((read.side, nfc(&read.path), read.size, read.mtime, read.kind), read.hash);
            }
        }
        Checkpoint { file: Some(file), known }
    }

    pub fn get(&self, side: Which, path: &str, size: u64, mtime: i64, kind: &str) -> Option<&String> {
        self.known.get(&(side, nfc(path), size, mtime, kind.to_owned()))
    }

    /// Keeps checksums just read, in memory and in the file.
    pub fn add(&mut self, reads: Vec<Read>) {
        if reads.is_empty() {
            return;
        }
        if let Some(file) = &self.file {
            use std::io::Write;
            let mut text = String::new();
            for read in &reads {
                text.push_str(&serde_json::to_string(read).expect("read serialises"));
                text.push('\n');
            }
            // A line cut off before (crash) must not swallow the next one.
            let fresh_line = std::fs::read(file).map(|b| b.last().is_none_or(|c| *c == b'\n')).unwrap_or(true);
            let written = std::fs::OpenOptions::new().create(true).append(true).open(file).and_then(|mut f| {
                if !fresh_line {
                    f.write_all(b"\n")?;
                }
                f.write_all(text.as_bytes())
            });
            if let Err(e) = written {
                eprintln!("results: {e}");
            }
        }
        for read in reads {
            self.known.insert((read.side, nfc(&read.path), read.size, read.mtime, read.kind), read.hash);
        }
    }
}

/// A checksum just read: path (NFC) and checksum.
type Found = (String, String);

/// A file to read: path, size, date.
type ToRead<'a> = (&'a str, u64, i64);

/// Names per hashsum call: rclone matches each file against every rule.
const CHUNK: usize = 400;

/// Reads the given files of one side and computes their checksums, folder
/// by folder. Returns path → checksum; stops early when `stop` is set.
struct Reader<'a> {
    rclone: &'a Rclone,
    accounts: &'a Accounts,
    stop: &'a AtomicBool,
    kind: &'a str,
    checkpoint: Checkpoint,
}

impl Reader<'_> {
    /// Reads the files of one side not yet in the checkpoint and returns
    /// path → checksum for all of them.
    fn hashes(&mut self, which: Which, side: &crate::run::Side, paths: &[ToRead], done: &mut dyn FnMut(u64, u64)) -> Result<HashMap<String, String>, VerifyError> {
        let mut hashes = HashMap::new();
        let mut need = Vec::new();
        for (path, size, mtime) in paths {
            match self.checkpoint.get(which, path, *size, *mtime, self.kind) {
                Some(hash) => {
                    hashes.insert(nfc(path), hash.clone());
                }
                None => need.push((*path, *size, *mtime)),
            }
        }
        let dates: HashMap<String, (u64, i64)> = need.iter().map(|(path, size, mtime)| (nfc(path), (*size, *mtime))).collect();
        let read = read_hashes(self.rclone, self.accounts, side, self.kind, &need, self.stop, &mut |found: &[Found], files, bytes| {
            let reads = found
                .iter()
                .filter_map(|(path, hash)| {
                    let (size, mtime) = dates.get(path)?;
                    Some(Read { side: which, path: path.clone(), size: *size, mtime: *mtime, kind: self.kind.to_owned(), hash: hash.clone() })
                })
                .collect();
            self.checkpoint.add(reads);
            done(files, bytes);
        })?;
        hashes.extend(read);
        Ok(hashes)
    }

    /// How many files and bytes are still to read.
    fn left(&self, which: Which, paths: &[ToRead]) -> (u64, u64) {
        paths
            .iter()
            .filter(|(path, size, mtime)| self.checkpoint.get(which, path, *size, *mtime, self.kind).is_none())
            .fold((0, 0), |(files, bytes), (_, size, _)| (files + 1, bytes + size))
    }
}

fn read_hashes(
    rclone: &Rclone,
    accounts: &Accounts,
    side: &crate::run::Side,
    kind: &str,
    paths: &[ToRead],
    stop: &AtomicBool,
    done: &mut dyn FnMut(&[Found], u64, u64),
) -> Result<HashMap<String, String>, VerifyError> {
    let mut by_dir: BTreeMap<&str, Vec<(&str, u64)>> = BTreeMap::new();
    for (path, size, _) in paths {
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        by_dir.entry(dir).or_default().push((name, *size));
    }
    let mut hashes = HashMap::new();
    for (dir, names) in by_dir {
        let sub = [side.folder.as_str(), dir].iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join("/");
        let fs = accounts.fs(&side.account, &sub).map_err(|_| VerifyError::Account)?;
        for chunk in names.chunks(CHUNK) {
            if stop.load(Ordering::Relaxed) {
                return Ok(hashes);
            }
            let rules: Vec<String> = chunk.iter().map(|(name, _)| format!("+ {}", glob_escape(name))).chain(["- **".to_owned()]).collect();
            let job = rclone
                .call_async("operations/hashsum", json!({ "fs": fs, "hashType": kind, "download": true, "_filter": { "FilterRule": rules } }))
                .map_err(|_| VerifyError::Failed)?;
            let status = rclone.wait_job(job, Duration::from_millis(250)).map_err(|e| match crate::run::reach(&e.to_string()) {
                crate::run::Reach::Unreachable => VerifyError::Unreachable,
                _ => VerifyError::Failed,
            })?;
            let mut found = Vec::new();
            for line in status["output"]["hashsum"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                if let Some((hash, name)) = line.split_once("  ") {
                    let path = if dir.is_empty() { name.to_owned() } else { format!("{dir}/{name}") };
                    if !hash.is_empty() && !hash.starts_with("ERROR") {
                        found.push((nfc(&path), hash.to_owned()));
                    }
                }
            }
            done(&found, chunk.len() as u64, chunk.iter().map(|(_, size)| size).sum());
            hashes.extend(found);
        }
    }
    Ok(hashes)
}

fn hash_kinds(rclone: &Rclone, fs: &str) -> Vec<String> {
    rclone
        .call("operations/fsinfo", json!({ "fs": fs }))
        .ok()
        .and_then(|info| info["Hashes"].as_array().cloned())
        .into_iter()
        .flatten()
        .filter_map(|h| h.as_str().map(str::to_owned))
        .collect()
}

/// Checks run `id` at the level chosen in the preview. Returns `None` when
/// paused by `stop`, [`VerifyError::Interrupted`] if rclone ended meanwhile.
pub fn run(
    rclone: &Rclone,
    accounts: &Accounts,
    runs: &Runs,
    id: &str,
    stop: &AtomicBool,
    report: &mut dyn FnMut(&Progress),
) -> Result<Option<Verified>, VerifyError> {
    let result = check(rclone, accounts, runs, id, stop, report);
    if rclone.alive() { result } else { Err(VerifyError::Interrupted) }
}

fn check(
    rclone: &Rclone,
    accounts: &Accounts,
    runs: &Runs,
    id: &str,
    stop: &AtomicBool,
    report: &mut dyn FnMut(&Progress),
) -> Result<Option<Verified>, VerifyError> {
    let plan: RunPlan = runs.plan(id).map_err(|_| VerifyError::MissingJob)?;
    let job: Job = runs.read(id, "job.json").map_err(|_| VerifyError::MissingJob)?;
    let level = runs.read::<Decisions>(id, "decisions.json").map(|d| d.verify).unwrap_or_default();
    let failures = runs.read::<Outcome>(id, "copied.json").map(|o| o.failures).unwrap_or_default();
    let source = accounts.get(&plan.source.account).ok_or(VerifyError::Account)?;
    let dest = accounts.get(&plan.dest.account).ok_or(VerifyError::Account)?;
    accounts.ensure_active(rclone, &source.id).map_err(|_| VerifyError::Account)?;
    accounts.ensure_active(rclone, &dest.id).map_err(|_| VerifyError::Account)?;
    rclone.mark_source(&source.id);
    let src_fs = accounts.fs(&source.id, &plan.source.folder).map_err(|_| VerifyError::Account)?;
    let dst_fs = accounts.fs(&dest.id, &plan.dest.folder).map_err(|_| VerifyError::Account)?;

    let mut progress = Progress {
        phase: Phase::Verifying,
        bytes: 0,
        done_bytes: 0,
        total_bytes: 0,
        files: 0,
        total_files: 0,
        speed: 0.0,
        eta: None,
        failed: 0,
        slow: false,
        retry_in: None,
    };
    report(&progress);

    let hashes = hash_plan(level, (source.kind, &hash_kinds(rclone, &src_fs)), (dest.kind, &hash_kinds(rclone, &dst_fs)));
    let listed_kind = |read: bool| hashes.as_ref().filter(|_| !read).map(|p| p.kind.as_str());
    let unreachable = |e: RcError| match crate::run::reach(&e.to_string()) {
        crate::run::Reach::Unreachable => VerifyError::Unreachable,
        _ => VerifyError::Failed,
    };
    let source_list = list(rclone, &src_fs, listed_kind(hashes.as_ref().is_some_and(|p| p.read_source)), &job.leave_out).map_err(unreachable)?;
    let dest_list = list(rclone, &dst_fs, listed_kind(hashes.as_ref().is_some_and(|p| p.read_dest)), &job.leave_out).map_err(unreachable)?;
    let (mut files, pending) = compare(&source_list, &dest_list, &job, &failures, level, hashes.as_ref());

    if let Some(hp) = &hashes {
        // Read only what a side does not know.
        let src_known: HashMap<String, String> = source_list.iter().filter_map(|e| Some((nfc(&e.file.path), e.hash.clone()?))).collect();
        let dst_known: HashMap<String, String> = dest_list.iter().filter_map(|e| Some((nfc(&e.file.path), e.hash.clone()?))).collect();
        let src_need: Vec<ToRead> = pending
            .iter()
            .filter(|p| hp.read_source || !src_known.contains_key(&nfc(&p.source)))
            .map(|p| (p.source.as_str(), p.size, p.source_mtime))
            .collect();
        let dst_need: Vec<ToRead> = pending
            .iter()
            .filter(|p| hp.read_dest || !dst_known.contains_key(&nfc(&p.dest)))
            .map(|p| (p.dest.as_str(), p.size, p.dest_mtime))
            .collect();
        let checkpoint = runs.file(id, crate::run::RESULTS).map(Checkpoint::load).unwrap_or_default();
        let mut reader = Reader { rclone, accounts, stop, kind: &hp.kind, checkpoint };
        let (src_files, src_bytes) = reader.left(Which::Source, &src_need);
        let (dst_files, dst_bytes) = reader.left(Which::Dest, &dst_need);
        progress.total_files = src_files + dst_files;
        progress.total_bytes = src_bytes + dst_bytes;
        report(&progress);
        let mut tell = |files: u64, bytes: u64| {
            progress.files += files;
            progress.bytes += bytes;
            report(&progress);
        };
        let mut src_hashes = if hp.read_source { HashMap::new() } else { src_known };
        src_hashes.extend(reader.hashes(Which::Source, &plan.source, &src_need, &mut tell)?);
        let mut dst_hashes = if hp.read_dest { HashMap::new() } else { dst_known };
        dst_hashes.extend(reader.hashes(Which::Dest, &plan.dest, &dst_need, &mut tell)?);
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        settle(&mut files, &pending, &hp.kind, &src_hashes, &dst_hashes);
    }

    let summary = summarise(level, hashes.as_ref(), &files);
    progress.failed = summary.differs + summary.missing + summary.failed;
    progress.files = progress.total_files;
    progress.bytes = progress.total_bytes;
    report(&progress);
    Ok(Some(Verified { summary, files }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, size: u64, mtime: i64, hash: Option<&str>) -> Entry {
        Entry { file: File { path: path.into(), size, mtime }, hash: hash.map(str::to_owned) }
    }

    fn kinds(list: &[&str]) -> Vec<String> {
        list.iter().map(|k| (*k).to_owned()).collect()
    }

    #[test]
    fn picks_the_checksum_each_direction_allows() {
        let od = kinds(&["quickxor", "sha256"]);
        let nc = kinds(&["md5", "sha1"]);
        let local = kinds(&["md5", "sha1", "whirlpool", "crc32", "sha256", "quickxor"]);
        // OneDrive → Nextcloud: read the destination, compare QuickXorHash.
        assert_eq!(
            hash_plan(Level::Thorough, (Kind::OneDrive, &od), (Kind::Nextcloud, &nc)),
            Some(HashPlan { kind: "quickxor".into(), read_source: false, read_dest: true })
        );
        // Nextcloud → Nextcloud and Mac → Nextcloud: a common one, nothing read.
        assert_eq!(hash_plan(Level::Thorough, (Kind::Nextcloud, &nc), (Kind::Nextcloud, &nc)).unwrap().kind, "sha1");
        assert_eq!(
            hash_plan(Level::Thorough, (Kind::Local, &local), (Kind::Nextcloud, &nc)),
            Some(HashPlan { kind: "sha1".into(), read_source: false, read_dest: false })
        );
        assert_eq!(hash_plan(Level::Quick, (Kind::Local, &local), (Kind::Nextcloud, &nc)), None);
        let bytes = hash_plan(Level::Bytes, (Kind::Nextcloud, &nc), (Kind::Nextcloud, &nc)).unwrap();
        assert!(bytes.read_source && bytes.read_dest);
    }

    #[test]
    fn names_what_became_of_each_file() {
        let job = Job {
            renamed: vec![("a:b.txt".into(), "a：b.txt".into())],
            skipped: vec![("lang".into(), Group::TooLong), ("alt.txt".into(), Group::Existing)],
            ..Job::default()
        };
        let failures = [Failure { path: "gross.bin".into(), reason: "413".into() }];
        let source = [
            entry("a:b.txt", 3, 100, None),
            entry("lang/x", 1, 100, None),
            entry("alt.txt", 4, 100, None),
            entry("gross.bin", 9, 100, None),
            entry("weg.txt", 2, 100, None),
            entry("anders.txt", 5, 100, None),
            entry("spaet.txt", 5, 100, None),
            entry("Mu\u{308}ller.txt", 6, 100, None),
        ];
        let dest = [
            entry("a：b.txt", 3, 100, None),
            entry("alt.txt", 7, 50, None),
            entry("anders.txt", 4, 100, None),
            entry("spaet.txt", 5, 200, None),
            entry("Müller.txt", 6, 100, None),
        ];
        let (files, pending) = compare(&source, &dest, &job, &failures, Level::Quick, None);
        let verdict = |p: &str| files.iter().find(|f| f.source == p).unwrap().verdict;
        assert_eq!(verdict("a:b.txt"), Verdict::Same);
        assert_eq!(files.iter().find(|f| f.source == "a:b.txt").unwrap().dest, "a：b.txt");
        assert_eq!(verdict("lang/x"), Verdict::Skipped);
        assert_eq!(verdict("alt.txt"), Verdict::Skipped);
        assert_eq!(verdict("gross.bin"), Verdict::Failed);
        assert_eq!(verdict("weg.txt"), Verdict::Missing);
        assert_eq!(verdict("anders.txt"), Verdict::Differs);
        assert_eq!(verdict("spaet.txt"), Verdict::Differs, "quick checks the date");
        assert_eq!(verdict("Mu\u{308}ller.txt"), Verdict::Same, "names compare in NFC");
        assert!(pending.is_empty());
    }

    #[test]
    fn keeps_checksums_read_and_ignores_a_line_cut_off() {
        let dir = std::env::temp_dir().join(format!("umzug-checkpoint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("results.jsonl");
        let read = |path: &str, hash: &str| Read { side: Which::Dest, path: path.into(), size: 3, mtime: 100, kind: "sha1".into(), hash: hash.into() };
        let mut checkpoint = Checkpoint::load(file.clone());
        checkpoint.add(vec![read("a", "aa"), read("Mu\u{308}ller", "bb")]);
        // A crash in the middle of a line.
        std::fs::OpenOptions::new().append(true).open(&file).and_then(|mut f| std::io::Write::write_all(&mut f, b"{\"side\":\"dest\",\"pa")).unwrap();
        let mut again = Checkpoint::load(file.clone());
        assert_eq!(again.get(Which::Dest, "a", 3, 100, "sha1").map(String::as_str), Some("aa"));
        assert_eq!(again.get(Which::Dest, "Müller", 3, 100, "sha1").map(String::as_str), Some("bb"), "names compare in NFC");
        assert_eq!(again.get(Which::Source, "a", 3, 100, "sha1"), None, "the other side");
        assert_eq!(again.get(Which::Dest, "a", 3, 101, "sha1"), None, "a changed file is read again");
        assert_eq!(again.get(Which::Dest, "a", 3, 100, "md5"), None);
        again.add(vec![read("c", "cc")]);
        let last = Checkpoint::load(file);
        assert_eq!(last.get(Which::Dest, "c", 3, 100, "sha1").map(String::as_str), Some("cc"), "written after the broken line");
        assert_eq!(last.known.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compares_checksums_from_listings_or_after_reading() {
        let job = Job::default();
        let both = HashPlan { kind: "sha1".into(), read_source: false, read_dest: false };
        let source = [entry("gleich", 3, 1, Some("AB")), entry("anders", 3, 1, Some("ab")), entry("ohne", 3, 1, Some("cd"))];
        let dest = [entry("gleich", 3, 2, Some("ab")), entry("anders", 3, 1, Some("ef")), entry("ohne", 3, 1, None)];
        let (mut files, pending) = compare(&source, &dest, &job, &[], Level::Thorough, Some(&both));
        let verdict = |files: &[Checked], p: &str| files.iter().find(|f| f.source == p).unwrap().verdict;
        assert_eq!(verdict(&files, "gleich"), Verdict::Same, "case and date do not matter");
        assert_eq!(verdict(&files, "anders"), Verdict::Differs);
        assert_eq!(pending.iter().map(|p| p.source.as_str()).collect::<Vec<_>>(), ["ohne"]);

        let read = HashMap::from([("ohne".to_owned(), "CD".to_owned())]);
        let src = HashMap::from([("ohne".to_owned(), "cd".to_owned())]);
        settle(&mut files, &pending, "sha1", &src, &read);
        assert_eq!(verdict(&files, "ohne"), Verdict::Same);
        assert_eq!(files.iter().find(|f| f.source == "ohne").unwrap().method.as_deref(), Some("sha1"));
        let summary = summarise(Level::Thorough, Some(&both), &files);
        assert_eq!((summary.same, summary.differs, summary.size_only), (2, 1, 0));
    }
}
