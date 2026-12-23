//! A run: what is copied from where to where. The plan is chosen in the
//! interface (source and destination, each an account and a folder in it),
//! checked here and kept in `runs/<id>/plan.json` in the app data folder,
//! the start of the run journal. No secrets in it, only account IDs and
//! folder paths.

use crate::accounts::{Account, Accounts, Kind};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// One side of a run: an account and a folder in it (relative, `/`
/// between parts; empty for the account's top level).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Side {
    pub account: String,
    #[serde(default)]
    pub folder: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunPlan {
    pub id: String,
    /// Seconds since 1970.
    pub created: u64,
    pub source: Side,
    pub dest: Side,
}

/// Why a plan cannot run. The interface turns each into a text that says
/// what to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PlanProblem {
    /// An account of the plan is gone.
    MissingAccount,
    /// A folder name with `..`, a leading `/` or the like.
    BadFolder,
    /// Source and destination are the same folder.
    Same,
    /// The destination is inside the source: the copy would copy itself.
    DestInsideSource,
    /// The source is inside the destination.
    SourceInsideDest,
}

impl std::fmt::Display for PlanProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "run plan: {self:?}")
    }
}

impl std::error::Error for PlanProblem {}

/// The parts of a folder inside an account; refuses anything but plain
/// names.
fn parts(folder: &str) -> Result<Vec<String>, PlanProblem> {
    let mut out = Vec::new();
    for component in Path::new(folder).components() {
        match component {
            Component::Normal(name) => out.push(name.to_str().ok_or(PlanProblem::BadFolder)?.to_owned()),
            Component::CurDir => {}
            _ => return Err(PlanProblem::BadFolder),
        }
    }
    Ok(out)
}

/// Where a side's files really are: the storage (one Nextcloud account,
/// one OneDrive, or this Mac's disk) and the path in it. Two sides overlap
/// only if the storage is the same.
fn location(account: &Account, folder: &str) -> Result<(String, Vec<String>), PlanProblem> {
    let mut path = Vec::new();
    let storage = match account.kind {
        Kind::Local => {
            let root = account.params.get("path").ok_or(PlanProblem::MissingAccount)?;
            // Links resolved, so two names for one folder are the same.
            let root = std::fs::canonicalize(root).unwrap_or_else(|_| PathBuf::from(root));
            for component in root.components() {
                if let Component::Normal(name) = component {
                    path.push(name.to_string_lossy().into_owned());
                }
            }
            "local".to_owned()
        }
        Kind::Nextcloud => format!("nextcloud {}", account.params.get("url").map(String::as_str).unwrap_or(&account.id)),
        Kind::OneDrive => format!("onedrive {}", account.params.get("drive_id").map(String::as_str).unwrap_or(&account.id)),
    };
    path.extend(parts(folder)?);
    Ok((storage, path))
}

/// Checks that the plan can run: both accounts exist, the folders are
/// plain, and neither side contains the other.
pub fn check(accounts: &Accounts, source: &Side, dest: &Side) -> Result<(), PlanProblem> {
    let src = accounts.get(&source.account).ok_or(PlanProblem::MissingAccount)?;
    let dst = accounts.get(&dest.account).ok_or(PlanProblem::MissingAccount)?;
    let (src_storage, src_path) = location(&src, &source.folder)?;
    let (dst_storage, dst_path) = location(&dst, &dest.folder)?;
    if src_storage != dst_storage {
        return Ok(());
    }
    if src_path == dst_path {
        Err(PlanProblem::Same)
    } else if dst_path.starts_with(&src_path) {
        Err(PlanProblem::DestInsideSource)
    } else if src_path.starts_with(&dst_path) {
        Err(PlanProblem::SourceInsideDest)
    } else {
        Ok(())
    }
}

/// Why a folder could not be listed, as a key for the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reach {
    /// The folder is not there (any more).
    NotFound,
    /// The provider refused: the sign-in has expired or was revoked.
    Denied,
    /// No connection to the provider.
    Unreachable,
    Failed,
}

/// Sorts an rclone error by what the person can do about it. Reads the
/// (redacted) text only.
pub fn reach(error: &str) -> Reach {
    let text = error.to_ascii_lowercase();
    if text.contains("directory not found") || text.contains("not found") || text.contains("no such file") {
        Reach::NotFound
    } else if text.contains("401") || text.contains("403") || text.contains("unauthorized") || text.contains("invalid_grant") || text.contains("token expired") {
        Reach::Denied
    } else if text.contains("no such host")
        || text.contains("connection refused")
        || text.contains("timeout")
        || text.contains("network is unreachable")
        || text.contains("dial tcp")
    {
        Reach::Unreachable
    } else {
        Reach::Failed
    }
}

/// The folders directly in `folder` of an account, by name. Only reads.
pub fn folders(rclone: &crate::rclone::Rclone, accounts: &Accounts, account: &str, folder: &str) -> Result<Vec<String>, Reach> {
    let parts = parts(folder).map_err(|_| Reach::Failed)?;
    accounts.ensure_active(rclone, account).map_err(|e| reach(&e.to_string()))?;
    let fs = accounts.fs(account, "").map_err(|_| Reach::Failed)?;
    let answer = rclone
        .call("operations/list", serde_json::json!({ "fs": fs, "remote": parts.join("/"), "opt": { "dirsOnly": true } }))
        .map_err(|e| reach(&e.to_string()))?;
    let mut names: Vec<String> = answer["list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["Name"].as_str().map(str::to_owned))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    Ok(names)
}

/// Folders of runs, in the app data folder.
pub struct Runs {
    dir: PathBuf,
}

#[derive(Debug)]
pub enum RunError {
    Plan(PlanProblem),
    Io(std::io::Error),
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunError::Plan(p) => write!(f, "{p}"),
            RunError::Io(e) => write!(f, "run journal: {e}"),
        }
    }
}

impl std::error::Error for RunError {}

impl Runs {
    pub fn new(dir: PathBuf) -> Runs {
        Runs { dir }
    }

    /// Checks and keeps a new plan.
    pub fn create(&self, accounts: &Accounts, source: Side, dest: Side) -> Result<RunPlan, RunError> {
        check(accounts, &source, &dest).map_err(RunError::Plan)?;
        let source = Side { folder: parts(&source.folder).map_err(RunError::Plan)?.join("/"), ..source };
        let dest = Side { folder: parts(&dest.folder).map_err(RunError::Plan)?.join("/"), ..dest };
        let created = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default();
        let plan = RunPlan { id: new_id(created), created, source, dest };
        write_atomic(&self.dir.join(&plan.id).join("plan.json"), &serde_json::to_vec_pretty(&plan).expect("plan serialises"))
            .map_err(RunError::Io)?;
        Ok(plan)
    }

    /// The newest plan, if any.
    pub fn latest(&self) -> Option<RunPlan> {
        let entries = std::fs::read_dir(&self.dir).ok()?;
        let mut plans: Vec<RunPlan> = entries
            .filter_map(Result::ok)
            .filter_map(|e| std::fs::read(e.path().join("plan.json")).ok())
            .filter_map(|bytes| serde_json::from_slice(&bytes).ok())
            .collect();
        plans.sort_by(|a, b| (a.created, &a.id).cmp(&(b.created, &b.id)));
        plans.pop()
    }

    /// A run's folder. Refuses IDs that are not Umzug's own.
    pub fn dir(&self, id: &str) -> PathBuf {
        self.dir.join(id)
    }

    /// A file of a run. Refuses IDs that are not Umzug's own.
    pub fn file(&self, id: &str, name: &str) -> std::io::Result<PathBuf> {
        let ok = id.starts_with("run-") && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if !ok {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a run"));
        }
        Ok(self.dir.join(id).join(name))
    }

    /// A run's plan.
    pub fn plan(&self, id: &str) -> std::io::Result<RunPlan> {
        self.read(id, "plan.json")
    }

    /// Reads a JSON file of a run (`preview.json`, `decisions.json` …).
    pub fn read<T: serde::de::DeserializeOwned>(&self, id: &str, name: &str) -> std::io::Result<T> {
        let bytes = std::fs::read(self.file(id, name)?)?;
        serde_json::from_slice(&bytes).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }

    /// Writes a JSON file of a run atomically.
    pub fn write<T: Serialize>(&self, id: &str, name: &str, value: &T) -> std::io::Result<()> {
        write_atomic(&self.file(id, name)?, &serde_json::to_vec(value).expect("run file serialises"))
    }

    /// Removes a file of a run; a file that is not there is fine.
    pub fn remove(&self, id: &str, name: &str) -> std::io::Result<()> {
        match std::fs::remove_file(self.file(id, name)?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// Where a run stands (`state.json`); a run without one has only been
    /// planned.
    pub fn state(&self, id: &str) -> Option<State> {
        self.read(id, STATE).ok()
    }

    /// Moves a run to `stage`, keeping what it has done so far.
    pub fn set_stage(&self, id: &str, stage: Stage) -> std::io::Result<State> {
        let now = now();
        let mut state = self.state(id).unwrap_or(State { stage, started: now, updated: now, finished: None, copied_bytes: 0, copied_files: 0 });
        if state.stage == Stage::Confirmed && stage != Stage::Confirmed {
            state.started = now;
        }
        state.stage = stage;
        state.updated = now;
        state.finished = (stage == Stage::Done).then_some(now);
        self.write(id, STATE, &state)?;
        Ok(state)
    }

    /// Keeps how much of the copy is done, for the progress after a
    /// restart.
    pub fn set_copied(&self, id: &str, bytes: u64, files: u64) -> std::io::Result<()> {
        let Some(mut state) = self.state(id) else { return Ok(()) };
        state.copied_bytes = bytes;
        state.copied_files = files;
        state.updated = now();
        self.write(id, STATE, &state)
    }

    /// Starts a confirmed run afresh: what an earlier attempt found no
    /// longer applies.
    pub fn confirm(&self, id: &str) -> std::io::Result<()> {
        for name in [COPIED, VERIFIED, RESULTS, STATE] {
            self.remove(id, name)?;
        }
        self.set_stage(id, Stage::Confirmed).map(|_| ())
    }

    /// The newest run that was started (not only planned or confirmed),
    /// with where it stands: for the start screen.
    pub fn last(&self) -> Option<(RunPlan, State)> {
        let entries = std::fs::read_dir(&self.dir).ok()?;
        let mut plans: Vec<RunPlan> = entries
            .filter_map(Result::ok)
            .filter_map(|e| std::fs::read(e.path().join("plan.json")).ok())
            .filter_map(|bytes| serde_json::from_slice(&bytes).ok())
            .collect();
        plans.sort_by(|a, b| (b.created, &b.id).cmp(&(a.created, &a.id)));
        plans.into_iter().find_map(|plan| {
            let state = self.state(&plan.id)?;
            (state.stage != Stage::Confirmed).then_some((plan, state))
        })
    }

    /// The newest run, if it was stopped before it was done: by a pause, a
    /// crash, a restart or the Mac going to sleep.
    pub fn unfinished(&self) -> Option<(RunPlan, State)> {
        let plan = self.latest()?;
        let state = self.state(&plan.id)?;
        matches!(state.stage, Stage::Copying | Stage::Verifying | Stage::Paused).then_some((plan, state))
    }
}

/// Files of the run journal.
pub const STATE: &str = "state.json";
pub const COPIED: &str = "copied.json";
pub const VERIFIED: &str = "verified.json";
/// Checksums read so far, one JSON line each (see [`crate::verify`]).
pub const RESULTS: &str = "results.jsonl";

/// Where a run is, kept in `state.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    /// The person confirmed the preview; nothing copied yet.
    Confirmed,
    Copying,
    Verifying,
    Paused,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub stage: Stage,
    /// Seconds since 1970: first start, last change, end.
    pub started: u64,
    pub updated: u64,
    pub finished: Option<u64>,
    /// Bytes and files copied in earlier attempts, so the progress goes on
    /// where it was.
    pub copied_bytes: u64,
    pub copied_files: u64,
}

/// Seconds since 1970.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default()
}

/// How a run ended for now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    /// Paused by the person; with the files that failed so far.
    Paused(Vec<crate::copy::Failure>),
    /// Copied and checked.
    Done { failures: Vec<crate::copy::Failure>, verified: crate::verify::Verified },
}

/// Why a run stopped before its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoError {
    Copy(crate::copy::CopyError),
    Verify(crate::verify::VerifyError),
    /// The journal could not be written.
    Journal,
}

impl GoError {
    /// rclone ended in the middle: start it again and go on.
    pub fn interrupted(&self) -> bool {
        matches!(self, GoError::Copy(crate::copy::CopyError::Interrupted) | GoError::Verify(crate::verify::VerifyError::Interrupted))
    }
}

/// How often the copied amount is written to `state.json`.
const STATE_EVERY: std::time::Duration = std::time::Duration::from_secs(1);

/// Runs a confirmed run from where it stands: copies unless the copy is
/// done (`copied.json`), then checks. Keeps `state.json` up to date, so a
/// run stopped in any way can go on later.
pub fn go(
    rclone: &crate::rclone::Rclone,
    accounts: &Accounts,
    runs: &Runs,
    id: &str,
    stop: &std::sync::atomic::AtomicBool,
    options: &crate::copy::Options,
    report: &mut dyn FnMut(&crate::copy::Progress),
) -> Result<Ended, GoError> {
    use crate::copy::{self, Outcome, Phase};
    let journal = |e: std::io::Error| {
        eprintln!("run journal: {e}");
        GoError::Journal
    };
    let copied: Outcome = match runs.read(id, COPIED) {
        Ok(outcome) => outcome,
        Err(_) => {
            runs.set_stage(id, Stage::Copying).map_err(journal)?;
            let mut last: Option<std::time::Instant> = None;
            let outcome = copy::run(rclone, accounts, runs, id, stop, options, &mut |progress| {
                let copying = matches!(progress.phase, Phase::Copying | Phase::Renaming | Phase::Waiting | Phase::Paused | Phase::Done);
                let due = last.is_none_or(|at| at.elapsed() >= STATE_EVERY) || matches!(progress.phase, Phase::Paused | Phase::Done);
                if copying && due {
                    last = Some(std::time::Instant::now());
                    if let Err(e) = runs.set_copied(id, progress.done_bytes, progress.files) {
                        eprintln!("run journal: {e}");
                    }
                }
                report(progress);
            })
            .map_err(GoError::Copy)?;
            if outcome.paused {
                runs.set_stage(id, Stage::Paused).map_err(journal)?;
                return Ok(Ended::Paused(outcome.failures));
            }
            runs.write(id, COPIED, &outcome).map_err(journal)?;
            outcome
        }
    };
    runs.set_stage(id, Stage::Verifying).map_err(journal)?;
    match crate::verify::run(rclone, accounts, runs, id, stop, report).map_err(GoError::Verify)? {
        None => {
            runs.set_stage(id, Stage::Paused).map_err(journal)?;
            Ok(Ended::Paused(copied.failures))
        }
        Some(verified) => {
            runs.write(id, VERIFIED, &verified).map_err(journal)?;
            runs.remove(id, RESULTS).map_err(journal)?;
            runs.set_stage(id, Stage::Done).map_err(journal)?;
            Ok(Ended::Done { failures: copied.failures, verified })
        }
    }
}

/// `run-<time>-<counter>`: sorts by time, unique within one app.
fn new_id(created: u64) -> String {
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or_default();
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("run-{created}-{nanos:09}-{n}")
}

/// Writes a file atomically: a temporary file next to it, then rename.
pub fn write_atomic(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::{MemoryStore, Secret, Secrets};
    use std::collections::BTreeMap;
    use std::sync::Arc;

    struct Fixture {
        dir: PathBuf,
        accounts: Accounts,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn fixture(name: &str) -> Fixture {
        let dir = std::env::temp_dir().join(format!("umzug-run-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("mac/Fotos/2019")).unwrap();
        std::fs::create_dir_all(dir.join("mac/Neu")).unwrap();
        let accounts = Accounts::load(dir.join("data/accounts.json"), Arc::new(MemoryStore::default())).unwrap();
        Fixture { dir, accounts }
    }

    fn nextcloud(accounts: &Accounts, user: &str) -> String {
        let params = BTreeMap::from([
            ("url".to_owned(), format!("https://cloud.example/remote.php/dav/files/{user}")),
            ("user".to_owned(), user.to_owned()),
        ]);
        let account = Account::new(Kind::Nextcloud, user, params);
        accounts.add(account.clone(), Secrets::from([("pass".to_owned(), Secret::new("x"))])).unwrap();
        account.id
    }

    fn side(account: &str, folder: &str) -> Side {
        Side { account: account.into(), folder: folder.into() }
    }

    #[test]
    fn refuses_a_folder_inside_itself() {
        let f = fixture("inside");
        let nc = nextcloud(&f.accounts, "soeren");
        assert_eq!(check(&f.accounts, &side(&nc, ""), &side(&nc, "")), Err(PlanProblem::Same));
        assert_eq!(check(&f.accounts, &side(&nc, "Fotos"), &side(&nc, "Fotos/Kopie")), Err(PlanProblem::DestInsideSource));
        assert_eq!(check(&f.accounts, &side(&nc, ""), &side(&nc, "Aus OneDrive")), Err(PlanProblem::DestInsideSource));
        assert_eq!(check(&f.accounts, &side(&nc, "Fotos/2019"), &side(&nc, "Fotos")), Err(PlanProblem::SourceInsideDest));
        assert_eq!(check(&f.accounts, &side(&nc, "Fotos"), &side(&nc, "Fotos 2")), Ok(()), "a name that only starts the same");
        assert_eq!(check(&f.accounts, &side(&nc, "Fotos"), &side(&nc, "Kopie")), Ok(()));
        let other = nextcloud(&f.accounts, "lucja");
        assert_eq!(check(&f.accounts, &side(&nc, ""), &side(&other, "")), Ok(()), "another account on the same server");
    }

    #[test]
    fn copies_to_the_top_level_of_another_place_only() {
        let f = fixture("top");
        let nc = nextcloud(&f.accounts, "soeren");
        let other = nextcloud(&f.accounts, "lucja");
        let mac = f.accounts.add_folder(&f.dir.join("mac")).unwrap();
        assert_eq!(check(&f.accounts, &side(&mac.id, ""), &side(&nc, "")), Ok(()), "everything 1:1 at the top");
        assert_eq!(check(&f.accounts, &side(&mac.id, "Fotos"), &side(&nc, "")), Ok(()));
        assert_eq!(check(&f.accounts, &side(&other, ""), &side(&nc, "")), Ok(()), "another account");
        assert_eq!(check(&f.accounts, &side(&nc, "Fotos"), &side(&nc, "")), Err(PlanProblem::SourceInsideDest));
        assert_eq!(check(&f.accounts, &side(&nc, ""), &side(&nc, "")), Err(PlanProblem::Same));
        let runs = Runs::new(f.dir.join("data/runs"));
        assert_eq!(runs.create(&f.accounts, side(&mac.id, ""), side(&nc, "")).unwrap().dest.folder, "");
    }

    #[test]
    fn compares_folders_on_the_mac_across_accounts() {
        let f = fixture("mac");
        let fotos = f.accounts.add_folder(&f.dir.join("mac/Fotos")).unwrap();
        let mac = f.accounts.add_folder(&f.dir.join("mac")).unwrap();
        let neu = f.accounts.add_folder(&f.dir.join("mac/Neu")).unwrap();
        assert_eq!(check(&f.accounts, &side(&mac.id, ""), &side(&fotos.id, "")), Err(PlanProblem::DestInsideSource));
        assert_eq!(check(&f.accounts, &side(&fotos.id, ""), &side(&mac.id, "Fotos/2019")), Err(PlanProblem::DestInsideSource));
        assert_eq!(check(&f.accounts, &side(&mac.id, "Fotos"), &side(&fotos.id, "")), Err(PlanProblem::Same));
        assert_eq!(check(&f.accounts, &side(&fotos.id, ""), &side(&neu.id, "")), Ok(()));
        // A link to a folder is the folder.
        std::os::unix::fs::symlink(f.dir.join("mac/Fotos"), f.dir.join("Verknüpfung")).unwrap();
        let link = Account::new(
            Kind::Local,
            "Verknüpfung",
            BTreeMap::from([("path".to_owned(), f.dir.join("Verknüpfung").display().to_string())]),
        );
        f.accounts.add(link.clone(), Secrets::new()).unwrap();
        assert_eq!(check(&f.accounts, &side(&link.id, ""), &side(&fotos.id, "")), Err(PlanProblem::Same));
    }

    #[test]
    fn refuses_odd_folders_and_missing_accounts() {
        let f = fixture("odd");
        let nc = nextcloud(&f.accounts, "soeren");
        let mac = f.accounts.add_folder(&f.dir.join("mac")).unwrap();
        for bad in ["../x", "/etc", "a/../../b"] {
            assert_eq!(check(&f.accounts, &side(&mac.id, ""), &side(&nc, bad)), Err(PlanProblem::BadFolder), "{bad}");
        }
        assert_eq!(check(&f.accounts, &side("umzug_fehlt", ""), &side(&nc, "")), Err(PlanProblem::MissingAccount));
    }

    #[test]
    fn sorts_listing_errors() {
        assert_eq!(reach("directory not found"), Reach::NotFound);
        assert_eq!(reach("couldn't list files: 401 Unauthorized"), Reach::Denied);
        assert_eq!(reach("Get \"https://x\": dial tcp: lookup x: no such host"), Reach::Unreachable);
        assert_eq!(reach("something else"), Reach::Failed);
    }

    #[test]
    fn keeps_the_plan_and_finds_the_newest() {
        let f = fixture("keep");
        let nc = nextcloud(&f.accounts, "soeren");
        let mac = f.accounts.add_folder(&f.dir.join("mac")).unwrap();
        let runs = Runs::new(f.dir.join("data/runs"));
        assert!(runs.latest().is_none());
        let first = runs.create(&f.accounts, side(&mac.id, "Fotos/"), side(&nc, "./Aus dem Mac")).unwrap();
        assert_eq!(first.source.folder, "Fotos");
        assert_eq!(first.dest.folder, "Aus dem Mac");
        let second = runs.create(&f.accounts, side(&mac.id, ""), side(&nc, "Mac")).unwrap();
        assert_ne!(first.id, second.id);
        assert_eq!(runs.latest(), Some(second.clone()));
        let saved: RunPlan = serde_json::from_slice(&std::fs::read(runs.dir(&second.id).join("plan.json")).unwrap()).unwrap();
        assert_eq!(saved, second);
        assert_eq!(runs.plan(&second.id).unwrap(), second);
        runs.write(&second.id, "decisions.json", &serde_json::json!({"overwrite": false})).unwrap();
        let back: serde_json::Value = runs.read(&second.id, "decisions.json").unwrap();
        assert_eq!(back["overwrite"], false);
        assert!(runs.plan("../../etc").is_err());
        assert!(runs.write("run-1/../x", "a.json", &1).is_err());
        assert!(matches!(runs.create(&f.accounts, side(&nc, ""), side(&nc, "x")), Err(RunError::Plan(PlanProblem::DestInsideSource))));
    }

    #[test]
    fn keeps_where_a_run_stands_and_offers_an_unfinished_one() {
        let f = fixture("state");
        let nc = nextcloud(&f.accounts, "soeren");
        let mac = f.accounts.add_folder(&f.dir.join("mac")).unwrap();
        let runs = Runs::new(f.dir.join("data/runs"));
        let plan = runs.create(&f.accounts, side(&mac.id, ""), side(&nc, "Mac")).unwrap();
        assert_eq!(runs.state(&plan.id), None);
        assert!(runs.unfinished().is_none(), "only planned");

        runs.confirm(&plan.id).unwrap();
        assert_eq!(runs.state(&plan.id).unwrap().stage, Stage::Confirmed);
        assert!(runs.unfinished().is_none(), "not started");

        runs.set_stage(&plan.id, Stage::Copying).unwrap();
        runs.set_copied(&plan.id, 4000, 2).unwrap();
        let (offered, state) = runs.unfinished().unwrap();
        assert_eq!(offered.id, plan.id);
        assert_eq!((state.stage, state.copied_bytes, state.copied_files, state.finished), (Stage::Copying, 4000, 2, None));
        for stage in [Stage::Verifying, Stage::Paused] {
            runs.set_stage(&plan.id, stage).unwrap();
            assert!(runs.unfinished().is_some(), "{stage:?}");
        }
        assert_eq!(runs.state(&plan.id).unwrap().copied_bytes, 4000, "kept across stages");

        runs.write(&plan.id, COPIED, &serde_json::json!({})).unwrap();
        std::fs::write(runs.file(&plan.id, RESULTS).unwrap(), "{}\n").unwrap();
        let done = runs.set_stage(&plan.id, Stage::Done).unwrap();
        assert!(done.finished.is_some());
        assert!(runs.unfinished().is_none(), "done");

        // Confirming again starts afresh.
        runs.confirm(&plan.id).unwrap();
        assert_eq!(runs.state(&plan.id).unwrap().copied_bytes, 0);
        assert!(!runs.file(&plan.id, COPIED).unwrap().exists());
        assert!(!runs.file(&plan.id, RESULTS).unwrap().exists());

        // Only the newest run is offered.
        runs.set_stage(&plan.id, Stage::Paused).unwrap();
        let newer = runs.create(&f.accounts, side(&mac.id, ""), side(&nc, "Mac 2")).unwrap();
        assert!(runs.unfinished().is_none(), "{} is newer", newer.id);

        // The start screen shows the newest run that was started.
        assert_eq!(runs.last().map(|(p, s)| (p.id, s.stage)), Some((plan.id.clone(), Stage::Paused)), "the newer one is only planned");
        runs.confirm(&newer.id).unwrap();
        assert_eq!(runs.last().unwrap().0.id, plan.id, "the newer one is only confirmed");
        runs.set_stage(&newer.id, Stage::Done).unwrap();
        assert_eq!(runs.last().map(|(p, s)| (p.id, s.stage)), Some((newer.id, Stage::Done)));
    }
}
