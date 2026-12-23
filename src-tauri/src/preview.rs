//! The preview: before anything is copied, Umzug lists both sides and says
//! how much there is, whether it fits, and what cannot be copied as it is.
//! Each kind of problem gets a choice with a safe default; nothing starts
//! before the person confirms.
//!
//! Names the destination does not allow are not left to rclone (it does
//! not rename for Nextcloud, the file just fails): Umzug renames them
//! itself, exactly as the preview showed, and copies those files one by
//! one with `copyfile`. The bulk copy leaves them out with exclude rules.
//!
//! Only reads, on both sides.

use crate::accounts::{Accounts, Kind};
use crate::rclone::Rclone;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::Duration;

/// Normalises a name to NFC: Nextcloud keeps names composed, a Mac may
/// give them decomposed. Every comparison of names goes through here.
pub fn nfc(text: &str) -> String {
    icu_normalizer::ComposingNormalizerBorrowed::new_nfc().normalize(text).into_owned()
}

/// What is wrong with a name in the destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Problem {
    /// A character the destination refuses, or a space or dot at the end.
    Forbidden,
    /// A name the destination reserves (`CON`, `aux.txt`, `.htaccess`,
    /// `.part`).
    Reserved,
    /// Longer than the destination allows.
    TooLong,
}

/// How a name problem is solved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Fix {
    /// Look-alike characters, as rclone uses for OneDrive (`:` → `：`).
    Replace,
    /// `_` for each refused character; `_` after a reserved name.
    Underscore,
    Skip,
}

/// The names a destination allows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    characters: Vec<char>,
    names: Vec<String>,
    basenames: Vec<String>,
    extensions: Vec<String>,
    max_name_bytes: usize,
}

impl Rules {
    /// A folder on the Mac: any name up to 255 bytes.
    pub fn local() -> Rules {
        Rules { characters: Vec::new(), names: Vec::new(), basenames: Vec::new(), extensions: Vec::new(), max_name_bytes: 255 }
    }

    /// A Nextcloud, from what it says about itself (Nextcloud 30 and
    /// newer). Older ones say nothing; they refuse `\`, `.htaccess` and
    /// `.part` files. Names over 250 bytes fail on every Nextcloud.
    pub fn nextcloud(forbidden: &crate::nextcloud::Forbidden) -> Rules {
        let lower = |v: &[String]| v.iter().map(|s| s.to_lowercase()).collect::<Vec<_>>();
        let mut rules = Rules {
            characters: forbidden.characters.iter().flat_map(|s| s.chars()).filter(|c| *c != '/').collect(),
            names: lower(&forbidden.names),
            basenames: lower(&forbidden.basenames),
            extensions: lower(&forbidden.extensions),
            max_name_bytes: 250,
        };
        if rules.characters.is_empty() && rules.names.is_empty() && rules.extensions.is_empty() {
            rules.characters = vec!['\\'];
            rules.names = vec![".htaccess".into()];
            rules.extensions = vec![".part".into(), ".filepart".into()];
        }
        rules.characters.sort_unstable();
        rules.characters.dedup();
        rules
    }

    fn refuses(&self, c: char) -> bool {
        c.is_control() || self.characters.contains(&c)
    }

    /// Endings that are single characters (a space, a dot) can be
    /// replaced; longer ones (`.part`) make the name reserved.
    fn trailing(&self) -> impl Iterator<Item = char> + '_ {
        self.extensions.iter().filter_map(|e| {
            let mut chars = e.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Some(c),
                _ => None,
            }
        })
    }

    fn reserved(&self, name: &str) -> bool {
        let lower = name.to_lowercase();
        let base = lower.split('.').next().unwrap_or_default();
        self.names.contains(&lower)
            || (!base.is_empty() && self.basenames.iter().any(|b| b == base))
            || self.extensions.iter().filter(|e| e.chars().count() > 1).any(|e| lower.ends_with(e.as_str()))
    }

    /// What is wrong with `name`, if anything; the worst first.
    pub fn check(&self, name: &str) -> Option<Problem> {
        if name.len() > self.max_name_bytes {
            Some(Problem::TooLong)
        } else if name.chars().any(|c| self.refuses(c)) || self.trailing().any(|t| name.ends_with(t)) {
            Some(Problem::Forbidden)
        } else if self.reserved(name) {
            Some(Problem::Reserved)
        } else {
            None
        }
    }

    /// `name` made acceptable with `fix`, or `None` if it cannot be (too
    /// long, or still refused afterwards).
    pub fn rename(&self, name: &str, fix: Fix) -> Option<String> {
        if fix == Fix::Skip || name.len() > self.max_name_bytes {
            return None;
        }
        let mut out: String = name.chars().map(|c| if self.refuses(c) { substitute(c, fix) } else { c }).collect();
        let trailing: Vec<char> = self.trailing().collect();
        // Replace endings from the back until none is left.
        let mut tail = String::new();
        while let Some(last) = out.chars().last().filter(|c| trailing.contains(c)) {
            out.pop();
            tail.insert(0, substitute_end(last, fix));
        }
        out.push_str(&tail);
        if self.reserved(&out) {
            let lower = out.to_lowercase();
            let base_len = lower.split('.').next().unwrap_or_default().len();
            if !self.names.contains(&lower) && base_len > 0 && self.basenames.iter().any(|b| lower[..base_len] == **b) {
                out.insert(base_len, '_');
            } else {
                out.push('_');
            }
        }
        (self.check(&out).is_none()).then_some(out)
    }
}

/// A look-alike for a refused character, or `_`.
fn substitute(c: char, fix: Fix) -> char {
    match fix {
        Fix::Replace if c.is_ascii_control() => char::from_u32(0x2400 + c as u32).unwrap_or('_'),
        // Fullwidth forms (U+FF01–FF5E) of printable ASCII, as rclone's
        // encoder uses them.
        Fix::Replace if ('!'..='~').contains(&c) => char::from_u32(c as u32 + 0xFEE0).unwrap_or('_'),
        _ => '_',
    }
}

fn substitute_end(c: char, fix: Fix) -> char {
    match (fix, c) {
        (Fix::Replace, ' ') => '␠',
        (Fix::Replace, '.') => '．',
        (Fix::Replace, c) => substitute(c, fix),
        _ => '_',
    }
}

/// One file of a listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    pub path: String,
    pub size: u64,
    /// Seconds since 1970, rounded down.
    pub mtime: i64,
}

/// The files and folders below an fs, by path relative to it.
#[derive(Debug, Clone, Default)]
pub struct Listing {
    pub files: Vec<File>,
    pub dirs: Vec<String>,
    /// Folders at the top that could not be listed, with why: the OneDrive
    /// vault, a shared folder OneDrive cannot hand out, a folder without
    /// access. Their content is unknown; the copy leaves them out.
    pub unreadable: Vec<(String, Group)>,
    /// OneNote notebooks (OneDrive): shown as files, but they cannot be
    /// read, so they are not in `files`.
    pub notebooks: Vec<File>,
    /// Folders at the top that someone shared and the person added to
    /// "My files" (OneDrive): their entries name another drive.
    pub shortcuts: Vec<String>,
}

/// For a OneDrive source: the drive's own ID, to tell shared folders from
/// the person's own.
#[derive(Debug, Clone, Copy)]
pub struct OneDrive<'a> {
    pub drive_id: &'a str,
}

/// Lists `fs` in jobs, so a large drive does not run into the call's time
/// limit: the top level first, then each folder in it on its own. rclone
/// lists on past a folder it cannot read, but then fails the whole job;
/// listing folder by folder keeps the rest. In OneDrive the vault and
/// shared folders are always at the top of the drive. A folder that does
/// not exist yet is an empty listing.
pub fn list(rclone: &Rclone, fs: &str, onedrive: Option<OneDrive>) -> Result<Listing, crate::rclone::RcError> {
    rclone.take_errors();
    let metadata = onedrive.is_some();
    let Some(top) = list_job(rclone, fs, "", false, metadata)? else { return Ok(Listing::default()) };
    let mut listing = parse_listing(&top);
    if let Some(od) = onedrive {
        listing.shortcuts = listing_shortcuts(&top, od.drive_id);
    }
    for dir in listing.dirs.clone() {
        match list_job(rclone, fs, &dir, true, metadata) {
            Ok(Some(below)) => {
                let below = parse_listing(&below);
                listing.files.extend(below.files);
                listing.dirs.extend(below.dirs);
                listing.notebooks.extend(below.notebooks);
            }
            // Gone since the top was listed.
            Ok(None) => {}
            Err(crate::rclone::RcError::Job(text)) => listing.unreadable.push((dir, unreadable_kind(&text))),
            Err(e) => return Err(e),
        }
    }
    // A folder on the Mac without access is listed as empty, with an error
    // line: it counts as unreadable too.
    for dir in rclone.take_errors().iter().filter_map(|line| unopened_dir(line)) {
        if !dir.is_empty() && !listing.unreadable.iter().any(|(d, _)| *d == dir) {
            listing.files.retain(|f| !f.path.starts_with(&format!("{dir}/")));
            listing.unreadable.push((dir, Group::Unreadable));
        }
    }
    listing.unreadable.sort();
    Ok(listing)
}

/// The folder in rclone's "failed to open directory" error line.
fn unopened_dir(line: &str) -> Option<String> {
    let rest = line.split_once(": failed to open directory \"")?.1;
    Some(rest.split_once('"')?.0.to_owned())
}

/// One `operations/list` job below `remote`; `None` if it does not exist.
fn list_job(rclone: &Rclone, fs: &str, remote: &str, recurse: bool, metadata: bool) -> Result<Option<Value>, crate::rclone::RcError> {
    let opt = json!({ "recurse": recurse, "noMimeType": true, "metadata": metadata });
    let job = rclone.call_async("operations/list", json!({ "fs": fs, "remote": remote, "opt": opt }))?;
    match rclone.wait_job(job, Duration::from_millis(250)) {
        Ok(status) => Ok(Some(status["output"]["list"].clone())),
        Err(crate::rclone::RcError::Job(text)) if text.contains("directory not found") => Ok(None),
        Err(e) => Err(e),
    }
}

/// Why a folder could not be listed, from rclone's error.
fn unreadable_kind(error: &str) -> Group {
    if error.contains("invalidResourceId") {
        Group::Vault
    } else if error.contains("drive id appears to be malformed") {
        Group::SharedUnreadable
    } else {
        Group::Unreadable
    }
}

fn parse_listing(list: &Value) -> Listing {
    let mut listing = Listing::default();
    for item in list.as_array().into_iter().flatten() {
        let Some(path) = item["Path"].as_str() else { continue };
        if item["IsDir"].as_bool() == Some(true) {
            listing.dirs.push(path.to_owned());
        } else {
            let mtime = item["ModTime"].as_str().and_then(epoch_seconds).unwrap_or_default();
            let file = File { path: path.to_owned(), size: item["Size"].as_u64().unwrap_or_default(), mtime };
            if item["Metadata"]["package-type"].as_str() == Some("oneNote") {
                listing.notebooks.push(file);
            } else {
                listing.files.push(file);
            }
        }
    }
    listing
}

/// Folders in a top-level listing whose ID (`<drive>#<item>`) names
/// another drive than `own`: shared folders added to "My files".
fn listing_shortcuts(list: &Value, own: &str) -> Vec<String> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["IsDir"].as_bool() == Some(true))
        .filter(|item| item["ID"].as_str().and_then(|id| id.split_once('#')).is_some_and(|(drive, _)| !drive.eq_ignore_ascii_case(own)))
        .filter_map(|item| item["Path"].as_str().map(str::to_owned))
        .collect()
}

/// Seconds since 1970 of an RFC 3339 time as rclone writes it.
pub fn epoch_seconds(text: &str) -> Option<i64> {
    let (date, rest) = text.split_once('T')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let (clock, offset) = match rest.find(['Z', '+', '-']) {
        Some(at) => {
            let (clock, zone) = rest.split_at(at);
            let offset = if zone == "Z" {
                0
            } else {
                let sign = if zone.starts_with('-') { -1 } else { 1 };
                let (h, min) = zone[1..].split_once(':')?;
                sign * (h.parse::<i64>().ok()? * 3600 + min.parse::<i64>().ok()? * 60)
            };
            (clock, offset)
        }
        None => (rest, 0),
    };
    let mut c = clock.split('.').next()?.split(':').map(|p| p.parse::<i64>().ok());
    let (h, min, s) = (c.next()??, c.next()??, c.next()??);
    let yy = if m <= 2 { y - 1 } else { y };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + (153 * mp + 2) / 5 + day - 1;
    Some((era * 146_097 + doe - 719_468) * 86_400 + h * 3600 + min * 60 + s - offset)
}

/// Symbolic links below a folder on the Mac: rclone does not follow them.
pub fn symlinks(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            if kind.is_symlink() {
                if let Ok(rel) = path.strip_prefix(root) {
                    found.push(rel.to_string_lossy().into_owned());
                }
            } else if kind.is_dir() {
                stack.push(path);
            }
        }
    }
    found.sort();
    found
}

/// Kinds of problems the person decides about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Group {
    /// The file is in the destination already, but different.
    Existing,
    Forbidden,
    Reserved,
    TooLong,
    /// A link on the Mac; not copied.
    Symlink,
    /// The OneDrive vault: locked, rclone cannot list it.
    Vault,
    /// A folder someone shared, added to "My files", that OneDrive does
    /// not hand out.
    SharedUnreadable,
    /// Any other folder that could not be listed.
    Unreadable,
    /// A OneNote notebook: OneDrive does not hand it out as a file.
    OneNote,
    /// A folder someone shared, added to "My files": copied unless the
    /// person leaves it out.
    Shortcut,
}

impl Group {
    /// Whole folders of unknown content, left out of copy and check.
    pub fn is_unreadable(self) -> bool {
        matches!(self, Group::Vault | Group::SharedUnreadable | Group::Unreadable)
    }
}

/// One affected file or folder, as the preview shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Path in the source, relative to the chosen folder.
    pub path: String,
    /// The name it gets with look-alike characters, and with `_`.
    pub replaced: Option<String>,
    pub underscored: Option<String>,
    /// Files affected (more than one for a folder).
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupSummary {
    pub group: Group,
    pub files: u64,
    pub bytes: u64,
    /// All items; the interface shows the first ones.
    pub items: Vec<Item>,
}

/// What the preview found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub files: u64,
    pub bytes: u64,
    /// In the destination already, same size and time: done.
    pub done_files: u64,
    pub done_bytes: u64,
    /// Files without any problem that will be copied.
    pub new_files: u64,
    pub new_bytes: u64,
    /// Free space in the destination, if it says.
    pub free: Option<u64>,
    pub groups: Vec<GroupSummary>,
    /// Every source file with a name problem or a different copy in the
    /// destination: what becomes of it under each choice.
    pub affected: Vec<Affected>,
    /// Source paths of the files that are done already (for the report).
    #[serde(default)]
    pub done: Vec<String>,
    /// The source is a OneDrive: the preview says what OneDrive keeps back.
    #[serde(default)]
    pub onedrive: bool,
}

/// A file that needs a decision, and its destination path for each fix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Affected {
    pub path: String,
    pub size: u64,
    /// The name problems along its path, by component index.
    pub problems: Vec<(usize, Problem)>,
    /// Destination path (relative to the destination folder) with each
    /// fix applied to every problem; `None` if not possible.
    pub replaced: Option<String>,
    pub underscored: Option<String>,
    /// The destination has a different file at the path it would get
    /// (unrenamed, or under the default fix).
    pub exists: bool,
}

/// Same file within rclone's one-second window.
fn same(a: &File, b: &File) -> bool {
    a.size == b.size && (a.mtime - b.mtime).abs() <= 1
}

/// Compares the two listings under the destination's rules.
pub fn analyse(source: &Listing, dest: &Listing, rules: &Rules, links: &[String], free: Option<u64>) -> Preview {
    let existing: HashMap<String, &File> = dest.files.iter().map(|f| (nfc(&f.path), f)).collect();
    let mut preview = Preview {
        files: 0,
        bytes: 0,
        done_files: 0,
        done_bytes: 0,
        new_files: 0,
        new_bytes: 0,
        free,
        groups: Vec::new(),
        affected: Vec::new(),
        done: Vec::new(),
        onedrive: false,
    };
    // Items by (group, path of the problematic component).
    let mut items: BTreeMap<(Group, String), Item> = BTreeMap::new();
    let mut add = |group: Group, path: String, replaced: Option<String>, underscored: Option<String>, size: u64| {
        let item = items.entry((group, path.clone())).or_insert(Item { path, replaced, underscored, files: 0, bytes: 0 });
        item.files += 1;
        item.bytes += size;
    };

    for file in &source.files {
        preview.files += 1;
        preview.bytes += file.size;
        let parts: Vec<&str> = file.path.split('/').collect();
        let problems: Vec<(usize, Problem)> = parts.iter().enumerate().filter_map(|(i, p)| rules.check(p).map(|k| (i, k))).collect();
        let with = |fix: Fix| -> Option<String> {
            let mut out = Vec::with_capacity(parts.len());
            for (i, part) in parts.iter().enumerate() {
                if problems.iter().any(|(at, _)| *at == i) {
                    out.push(rules.rename(part, fix)?);
                } else {
                    out.push((*part).to_owned());
                }
            }
            Some(out.join("/"))
        };
        if problems.is_empty() {
            match existing.get(&nfc(&file.path)) {
                Some(there) if same(file, there) => {
                    preview.done_files += 1;
                    preview.done_bytes += file.size;
                    preview.done.push(file.path.clone());
                }
                Some(_) => {
                    add(Group::Existing, file.path.clone(), None, None, file.size);
                    preview.affected.push(Affected {
                        path: file.path.clone(),
                        size: file.size,
                        problems,
                        replaced: Some(file.path.clone()),
                        underscored: Some(file.path.clone()),
                        exists: true,
                    });
                }
                None => {
                    preview.new_files += 1;
                    preview.new_bytes += file.size;
                    if let Some(dir) = source.shortcuts.iter().find(|d| file.path.starts_with(&format!("{d}/"))) {
                        add(Group::Shortcut, dir.clone(), None, None, file.size);
                    }
                }
            }
            continue;
        }
        let replaced = with(Fix::Replace);
        let underscored = with(Fix::Underscore);
        // Done if an earlier run copied it under either name; the default
        // fix's name first.
        let default = if problems.iter().any(|(_, k)| *k == Problem::Forbidden) { [&replaced, &underscored] } else { [&underscored, &replaced] };
        let found: Vec<&File> = default.iter().filter_map(|p| p.as_ref()).filter_map(|p| existing.get(&nfc(p)).copied()).collect();
        if found.iter().any(|there| same(file, there)) {
            preview.done_files += 1;
            preview.done_bytes += file.size;
            preview.done.push(file.path.clone());
            continue;
        }
        let there = found.first();
        for (at, problem) in &problems {
            let component = parts[..=*at].join("/");
            let group = match problem {
                Problem::Forbidden => Group::Forbidden,
                Problem::Reserved => Group::Reserved,
                Problem::TooLong => Group::TooLong,
            };
            add(group, component, rules.rename(parts[*at], Fix::Replace), rules.rename(parts[*at], Fix::Underscore), file.size);
        }
        preview.affected.push(Affected {
            path: file.path.clone(),
            size: file.size,
            problems,
            replaced,
            underscored,
            exists: there.is_some(),
        });
    }
    for link in links {
        add(Group::Symlink, link.clone(), None, None, 0);
    }
    for notebook in &source.notebooks {
        add(Group::OneNote, notebook.path.clone(), None, None, notebook.size);
    }
    for (dir, group) in &source.unreadable {
        items.entry((*group, dir.clone())).or_insert(Item { path: dir.clone(), replaced: None, underscored: None, files: 0, bytes: 0 });
    }
    for dir in &source.shortcuts {
        items.entry((Group::Shortcut, dir.clone())).or_insert(Item { path: dir.clone(), replaced: None, underscored: None, files: 0, bytes: 0 });
    }

    let mut groups: BTreeMap<Group, GroupSummary> = BTreeMap::new();
    for ((group, _), item) in items {
        let summary = groups.entry(group).or_insert(GroupSummary { group, files: 0, bytes: 0, items: Vec::new() });
        summary.files += item.files;
        summary.bytes += item.bytes;
        summary.items.push(item);
    }
    // A file with two problems counts once per group, but once in total.
    preview.groups = groups.into_values().collect();
    preview
}

/// The person's choice for each group. Absent groups take the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Decisions {
    /// True: replace files that differ in the destination. Default false.
    #[serde(default)]
    pub overwrite: bool,
    /// Default [`Fix::Replace`].
    #[serde(default = "default_forbidden")]
    pub forbidden: Fix,
    /// Default [`Fix::Underscore`]; `Replace` is treated as `Underscore`.
    #[serde(default = "default_reserved")]
    pub reserved: Fix,
    /// How thoroughly the copy is checked afterwards.
    #[serde(default)]
    pub verify: crate::verify::Level,
    /// True: copy shared folders added to "My files". Default true.
    #[serde(default = "yes")]
    pub shortcuts: bool,
}

fn yes() -> bool {
    true
}

fn default_forbidden() -> Fix {
    Fix::Replace
}

fn default_reserved() -> Fix {
    Fix::Underscore
}

impl Default for Decisions {
    fn default() -> Decisions {
        Decisions { overwrite: false, forbidden: Fix::Replace, reserved: Fix::Underscore, verify: crate::verify::Level::Thorough, shortcuts: true }
    }
}

/// What the copy does, derived from the preview and the decisions: the
/// bulk copy leaves `exclude` out, then each of `renamed` is copied on its
/// own. `skipped` goes into the report with its reason.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub overwrite: bool,
    /// rclone filter rules, relative to the source folder.
    pub exclude: Vec<String>,
    /// Filter rules for folders that could not be listed: left out of the
    /// copy and of the check, which would fail on them like the preview.
    #[serde(default)]
    pub leave_out: Vec<String>,
    /// (source path, destination path) for files copied one by one.
    pub renamed: Vec<(String, String)>,
    pub skipped: Vec<(String, Group)>,
    /// Bytes the copy will add to the destination.
    pub bytes: u64,
    /// Files the copy will add to the destination.
    #[serde(default)]
    pub files: u64,
}

/// Escapes a path for an rclone filter rule: `*`, `?`, `[`, `]`, `{`, `}`
/// and `\` are glob characters. Anchored at the source folder.
pub fn glob_escape(path: &str) -> String {
    let mut out = String::with_capacity(path.len() + 1);
    out.push('/');
    for c in path.chars() {
        if matches!(c, '*' | '?' | '[' | ']' | '{' | '}' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Turns the preview and the decisions into the copy job.
pub fn job(preview: &Preview, decisions: &Decisions) -> Job {
    let mut job = Job { overwrite: decisions.overwrite, bytes: preview.new_bytes, files: preview.new_files, ..Job::default() };
    for summary in preview.groups.iter().filter(|g| g.group.is_unreadable()) {
        for item in &summary.items {
            job.leave_out.push(format!("- {}/**", glob_escape(&item.path)));
            job.skipped.push((item.path.clone(), summary.group));
        }
    }
    let items = |group: Group| preview.groups.iter().filter(move |g| g.group == group).flat_map(|g| g.items.iter());
    for notebook in items(Group::OneNote) {
        job.exclude.push(format!("- {}", glob_escape(&notebook.path)));
        job.skipped.push((notebook.path.clone(), Group::OneNote));
    }
    let mut left_out = Vec::new();
    if !decisions.shortcuts {
        for dir in items(Group::Shortcut) {
            job.exclude.push(format!("- {}/**", glob_escape(&dir.path)));
            job.skipped.push((dir.path.clone(), Group::Shortcut));
            job.bytes -= dir.bytes.min(job.bytes);
            job.files -= dir.files.min(job.files);
            left_out.push(format!("{}/", dir.path));
        }
    }
    for affected in preview.affected.iter().filter(|a| !left_out.iter().any(|d| a.path.starts_with(d))) {
        if affected.problems.is_empty() {
            // Only a different copy in the destination.
            if decisions.overwrite {
                job.bytes += affected.size;
                job.files += 1;
            } else {
                job.skipped.push((affected.path.clone(), Group::Existing));
            }
            continue;
        }
        job.exclude.push(format!("- {}", glob_escape(&affected.path)));
        let worst = affected.problems.iter().map(|(_, p)| *p).max().unwrap_or(Problem::Forbidden);
        let skip_reason = if worst == Problem::TooLong {
            Some(Group::TooLong)
        } else if affected.problems.iter().any(|(_, p)| *p == Problem::Forbidden) && decisions.forbidden == Fix::Skip {
            Some(Group::Forbidden)
        } else if affected.problems.iter().any(|(_, p)| *p == Problem::Reserved) && decisions.reserved == Fix::Skip {
            Some(Group::Reserved)
        } else {
            None
        };
        let target = match (skip_reason, decisions.forbidden) {
            (Some(_), _) => None,
            (None, Fix::Replace) if affected.problems.iter().any(|(_, p)| *p == Problem::Forbidden) => affected.replaced.clone(),
            (None, _) => affected.underscored.clone(),
        };
        match (skip_reason, target) {
            (Some(reason), _) => job.skipped.push((affected.path.clone(), reason)),
            (None, None) => job.skipped.push((affected.path.clone(), worst_group(worst))),
            (None, Some(_)) if affected.exists && !decisions.overwrite => job.skipped.push((affected.path.clone(), Group::Existing)),
            (None, Some(target)) => {
                job.bytes += affected.size;
                job.files += 1;
                job.renamed.push((affected.path.clone(), target));
            }
        }
    }
    job
}

fn worst_group(problem: Problem) -> Group {
    match problem {
        Problem::Forbidden => Group::Forbidden,
        Problem::Reserved => Group::Reserved,
        Problem::TooLong => Group::TooLong,
    }
}

/// Why the preview could not be made, as a key for the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewError {
    MissingRun,
    /// Reading one of the sides failed (see [`crate::run::Reach`]).
    Source(crate::run::Reach),
    Dest(crate::run::Reach),
    Failed,
}

/// Lists both sides of a plan and analyses them. The source account is
/// marked as a source first: from here on it is only read.
pub fn build(rclone: &Rclone, accounts: &Accounts, plan: &crate::run::RunPlan) -> Result<Preview, PreviewError> {
    use crate::run::reach;
    let source = accounts.get(&plan.source.account).ok_or(PreviewError::MissingRun)?;
    let dest = accounts.get(&plan.dest.account).ok_or(PreviewError::MissingRun)?;
    accounts.ensure_active(rclone, &source.id).map_err(|e| PreviewError::Source(reach(&e.to_string())))?;
    accounts.ensure_active(rclone, &dest.id).map_err(|e| PreviewError::Dest(reach(&e.to_string())))?;
    rclone.mark_source(&source.id);
    let src_fs = accounts.fs(&source.id, &plan.source.folder).map_err(|_| PreviewError::Failed)?;
    let dst_fs = accounts.fs(&dest.id, &plan.dest.folder).map_err(|_| PreviewError::Failed)?;
    let onedrive = (source.kind == Kind::OneDrive).then(|| OneDrive { drive_id: source.params.get("drive_id").map(String::as_str).unwrap_or_default() });
    let src_list = list(rclone, &src_fs, onedrive).map_err(|e| PreviewError::Source(reach(&e.to_string())))?;
    let dst_list = list(rclone, &dst_fs, None).map_err(|e| PreviewError::Dest(reach(&e.to_string())))?;
    // Without knowing what a destination folder holds, nothing is safe to
    // put there.
    if !dst_list.unreadable.is_empty() {
        return Err(PreviewError::Dest(crate::run::Reach::Failed));
    }

    let rules = match dest.kind {
        Kind::Local => Rules::local(),
        Kind::Nextcloud => {
            let credentials = accounts.nextcloud_credentials(&dest.id).map_err(|_| PreviewError::Failed)?;
            match crate::nextcloud::describe(&credentials) {
                Ok(info) => Rules::nextcloud(&info.forbidden),
                Err(crate::nextcloud::NcError::Denied) => return Err(PreviewError::Dest(crate::run::Reach::Denied)),
                Err(crate::nextcloud::NcError::Unreachable | crate::nextcloud::NcError::NotFound) => {
                    return Err(PreviewError::Dest(crate::run::Reach::Unreachable));
                }
                Err(_) => Rules::nextcloud(&Default::default()),
            }
        }
        // OneDrive as a destination comes with #23.
        Kind::OneDrive => return Err(PreviewError::Failed),
    };
    let links = match source.kind {
        Kind::Local => source.params.get("path").map(|root| symlinks(&Path::new(root).join(&plan.source.folder))).unwrap_or_default(),
        _ => Vec::new(),
    };
    let free = free_space(rclone, accounts, &dest.id);
    let mut preview = analyse(&src_list, &dst_list, &rules, &links, free);
    preview.onedrive = onedrive.is_some();
    Ok(preview)
}

/// Free bytes in the destination account, if it says.
fn free_space(rclone: &Rclone, accounts: &Accounts, id: &str) -> Option<u64> {
    let fs = accounts.fs(id, "").ok()?;
    let about = rclone.call("operations/about", json!({ "fs": fs })).ok()?;
    about["free"].as_u64()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// nc-a in the test environment: Windows-compatible names enforced.
    fn strict() -> Rules {
        let list = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect();
        Rules::nextcloud(&crate::nextcloud::Forbidden {
            characters: list(&["\\", "/", "<", ">", ":", "\"", "|", "?", "*", "\\", "/"]),
            names: list(&[".htaccess"]),
            basenames: list(&["con", "prn", "aux", "nul", "com1", "lpt1"]),
            extensions: list(&[" ", ".", ".filepart", ".part", ".part"]),
        })
    }

    /// nc-b: only what every Nextcloud refuses.
    fn lenient() -> Rules {
        let list = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect();
        Rules::nextcloud(&crate::nextcloud::Forbidden {
            characters: list(&["\\", "/"]),
            names: list(&[".htaccess"]),
            basenames: Vec::new(),
            extensions: list(&[".filepart", ".part"]),
        })
    }

    #[test]
    fn knows_what_the_test_nextcloud_refused() {
        // The 14 names nc-a refused in #4 (REFUSED in e2e_nextcloud.rs).
        let rules = strict();
        for name in ["\"Zitat\".txt", "<spitz>.txt", "Doppel:punkt.txt", "Frage?.txt", "Pipe|Strich.txt", "Stern*.txt", "back\\slash.txt", "Leerzeichen am Ende ", "Punkt am Ende."] {
            assert_eq!(rules.check(name), Some(Problem::Forbidden), "{name:?}");
        }
        for name in ["Teil.part", "CON", "aux.txt", ".htaccess", "AUX.TXT", "Datei.PART"] {
            assert_eq!(rules.check(name), Some(Problem::Reserved), "{name:?}");
        }
        assert_eq!(rules.check(&"a".repeat(251)), Some(Problem::TooLong));
        for fine in ["desktop.ini", "Grüße.txt", "auxiliary.txt", "Konto.txt", "conto.txt", ".versteckt", "Ende.", "日本語.txt", &"a".repeat(250)] {
            let expected = if fine == "Ende." { Some(Problem::Forbidden) } else { None };
            assert_eq!(rules.check(fine), expected, "{fine:?}");
        }
        // nc-b allows most of them.
        let rules = lenient();
        assert_eq!(rules.check("Doppel:punkt.txt"), None);
        assert_eq!(rules.check("CON"), None);
        assert_eq!(rules.check("back\\slash.txt"), Some(Problem::Forbidden));
        assert_eq!(rules.check("Teil.part"), Some(Problem::Reserved));
        assert_eq!(Rules::local().check("Doppel:punkt.txt"), None);
        assert_eq!(Rules::local().check(&"ä".repeat(128)), Some(Problem::TooLong));
    }

    #[test]
    fn renames_with_look_alikes_or_underscores() {
        let rules = strict();
        assert_eq!(rules.rename("Doppel:punkt.txt", Fix::Replace).as_deref(), Some("Doppel：punkt.txt"));
        assert_eq!(rules.rename("Doppel:punkt.txt", Fix::Underscore).as_deref(), Some("Doppel_punkt.txt"));
        assert_eq!(rules.rename("\"Zitat\".txt", Fix::Replace).as_deref(), Some("＂Zitat＂.txt"));
        assert_eq!(rules.rename("Frage?*.txt", Fix::Replace).as_deref(), Some("Frage？＊.txt"));
        assert_eq!(rules.rename("Leerzeichen am Ende ", Fix::Replace).as_deref(), Some("Leerzeichen am Ende␠"));
        assert_eq!(rules.rename("Punkt am Ende.", Fix::Underscore).as_deref(), Some("Punkt am Ende_"));
        assert_eq!(rules.rename("zwei. .", Fix::Replace).as_deref(), Some("zwei．␠．"));
        assert_eq!(rules.rename("Tab\there", Fix::Replace).as_deref(), Some("Tab␉here"));
        assert_eq!(rules.rename("CON", Fix::Underscore).as_deref(), Some("CON_"));
        assert_eq!(rules.rename("aux.txt", Fix::Underscore).as_deref(), Some("aux_.txt"));
        assert_eq!(rules.rename(".htaccess", Fix::Underscore).as_deref(), Some(".htaccess_"));
        assert_eq!(rules.rename("Teil.part", Fix::Underscore).as_deref(), Some("Teil.part_"));
        assert_eq!(rules.rename("con:x.txt", Fix::Replace).as_deref(), Some("con：x.txt"), "fixing the character fixes the name");
        assert_eq!(rules.rename("aux.txt", Fix::Skip), None);
        assert_eq!(rules.rename(&"a".repeat(251), Fix::Underscore), None);
        // Look-alikes take three bytes: a name near the limit may no longer fit.
        assert_eq!(rules.rename(&format!("{}:", "a".repeat(248)), Fix::Replace), None);
        assert_eq!(rules.rename(&format!("{}:", "a".repeat(248)), Fix::Underscore).map(|n| n.len()), Some(249));
    }

    #[test]
    fn compares_names_composed() {
        assert_eq!(nfc("Gru\u{308}n"), "Grün");
        assert_eq!(nfc("Grün"), "Grün");
    }

    fn file(path: &str, size: u64, mtime: i64) -> File {
        File { path: path.into(), size, mtime }
    }

    #[test]
    fn sorts_files_into_done_new_and_problems() {
        let source = Listing {
            files: vec![
                file("Gru\u{308}n.txt", 10, 1000),
                file("Brief.txt", 20, 2000),
                file("Neu.txt", 30, 3000),
                file("Anders.txt", 40, 4000),
                file("a:b/eins.txt", 5, 5000),
                file("a:b/aux.txt", 6, 6000),
                file("Teil.part", 7, 7000),
                file(&"x".repeat(251), 8, 8000),
            ],
            dirs: vec!["a:b".into()],
            unreadable: vec![("Persönlicher Tresor".into(), Group::Vault)],
            ..Listing::default()
        };
        let dest = Listing {
            files: vec![file("Grün.txt", 10, 1000), file("Brief.txt", 20, 2001), file("Anders.txt", 41, 4000), file("Teil.part_", 7, 7000)],
            ..Listing::default()
        };
        let preview = analyse(&source, &dest, &strict(), &["Verknüpfung".into()], Some(1_000));
        assert_eq!((preview.files, preview.bytes), (8, 126));
        assert_eq!((preview.done_files, preview.done_bytes), (3, 37), "NFC name, a second of difference, and the renamed .part");
        assert_eq!(preview.done.len(), 3);
        assert_eq!((preview.new_files, preview.new_bytes), (1, 30));
        let group = |g: Group| preview.groups.iter().find(|s| s.group == g).cloned();
        assert_eq!(group(Group::Existing).unwrap().items[0].path, "Anders.txt");
        let forbidden = group(Group::Forbidden).unwrap();
        assert_eq!(forbidden.items.len(), 1, "one folder");
        assert_eq!((forbidden.items[0].path.as_str(), forbidden.items[0].files), ("a:b", 2));
        assert_eq!(forbidden.items[0].replaced.as_deref(), Some("a：b"));
        let reserved = group(Group::Reserved).unwrap();
        assert_eq!(reserved.items.iter().map(|i| i.path.as_str()).collect::<Vec<_>>(), ["a:b/aux.txt"]);
        assert_eq!(group(Group::TooLong).unwrap().files, 1);
        assert_eq!(group(Group::Symlink).unwrap().items[0].path, "Verknüpfung");
        let vault = group(Group::Vault).unwrap();
        assert_eq!((vault.items[0].path.as_str(), vault.files), ("Persönlicher Tresor", 0), "content unknown");
        let left = job(&preview, &Decisions::default());
        assert_eq!(left.leave_out, ["- /Persönlicher Tresor/**"]);
        assert!(left.skipped.contains(&("Persönlicher Tresor".to_owned(), Group::Vault)));
        let aux = preview.affected.iter().find(|a| a.path == "a:b/aux.txt").unwrap();
        assert_eq!(aux.replaced.as_deref(), Some("a：b/aux_.txt"));
        assert_eq!(aux.underscored.as_deref(), Some("a_b/aux_.txt"));
    }

    #[test]
    fn turns_decisions_into_a_job() {
        let source = Listing {
            files: vec![file("Neu.txt", 30, 3000), file("Anders.txt", 40, 4000), file("a:b/aux.txt", 6, 6000), file("x?.txt", 2, 1), file(&"x".repeat(251), 8, 8000)],
            ..Listing::default()
        };
        let dest = Listing { files: vec![file("Anders.txt", 41, 4000)], ..Listing::default() };
        let preview = analyse(&source, &dest, &strict(), &[], None);

        let safe = job(&preview, &Decisions::default());
        assert!(!safe.overwrite);
        assert_eq!(safe.renamed, [("a:b/aux.txt".to_owned(), "a：b/aux_.txt".to_owned()), ("x?.txt".to_owned(), "x？.txt".to_owned())]);
        assert!(safe.skipped.contains(&("Anders.txt".to_owned(), Group::Existing)));
        assert!(safe.skipped.contains(&("x".repeat(251), Group::TooLong)));
        assert_eq!(safe.bytes, 30 + 6 + 2);
        assert!(safe.exclude.contains(&"- /x\\?.txt".to_owned()), "{:?}", safe.exclude);
        assert!(!safe.exclude.iter().any(|r| r.contains("Anders")), "IgnoreExisting covers it");

        let bold = job(&preview, &Decisions { overwrite: true, forbidden: Fix::Underscore, reserved: Fix::Skip, ..Decisions::default() });
        assert!(bold.overwrite);
        assert!(bold.skipped.contains(&("a:b/aux.txt".to_owned(), Group::Reserved)));
        assert_eq!(bold.renamed, [("x?.txt".to_owned(), "x_.txt".to_owned())]);
        assert_eq!(bold.bytes, 30 + 40 + 2);
    }

    #[test]
    fn finds_notebooks_and_shared_folders_in_onedrive_listings() {
        // As rclone 1.76 lists OneDrive Personal with metadata: IDs are
        // `<drive>#<item>`; a shared folder names the other drive.
        let top = json!([
            {"Path": "Dokumente", "IsDir": true, "ID": "abc123#ABC123!101"},
            {"Path": "Von Anna", "IsDir": true, "ID": "f00d42#F00D42!7"},
            {"Path": "Notizen", "IsDir": false, "Size": 0, "ModTime": "2024-01-01T00:00:00Z", "ID": "abc123#ABC123!9", "Metadata": {"package-type": "oneNote"}},
            {"Path": "a.txt", "IsDir": false, "Size": 3, "ModTime": "2024-01-01T00:00:00Z", "ID": "abc123#ABC123!10", "Metadata": {}}
        ]);
        assert_eq!(listing_shortcuts(&top, "ABC123"), ["Von Anna"]);
        let listing = parse_listing(&top);
        assert_eq!(listing.notebooks.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["Notizen"]);
        assert_eq!(listing.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["a.txt"]);
    }

    #[test]
    fn leaves_out_notebooks_and_on_request_shared_folders() {
        let source = Listing {
            files: vec![file("a.txt", 3, 1), file("Von Anna/b.txt", 5, 1), file("Von Anna/c:d.txt", 7, 1)],
            notebooks: vec![file("Notizen", 0, 1)],
            shortcuts: vec!["Von Anna".into()],
            ..Listing::default()
        };
        let preview = analyse(&source, &Listing::default(), &strict(), &[], None);
        assert_eq!(preview.files, 3, "notebooks are not files to copy");
        let group = |g: Group| preview.groups.iter().find(|s| s.group == g).cloned().unwrap();
        assert_eq!(group(Group::OneNote).items[0].path, "Notizen");
        let shared = group(Group::Shortcut);
        assert_eq!((shared.items[0].path.as_str(), shared.items[0].files, shared.items[0].bytes), ("Von Anna", 1, 5), "new files below it");

        let with = job(&preview, &Decisions::default());
        assert!(with.exclude.contains(&"- /Notizen".to_owned()));
        assert!(with.skipped.contains(&("Notizen".to_owned(), Group::OneNote)));
        assert_eq!((with.files, with.bytes), (3, 15));
        assert_eq!(with.renamed.len(), 1);

        let without = job(&preview, &Decisions { shortcuts: false, ..Decisions::default() });
        assert!(without.exclude.contains(&"- /Von Anna/**".to_owned()));
        assert!(without.skipped.contains(&("Von Anna".to_owned(), Group::Shortcut)));
        assert_eq!((without.files, without.bytes), (1, 3));
        assert!(without.renamed.is_empty(), "nothing below a folder left out");
    }

    #[test]
    fn knows_why_a_folder_could_not_be_listed() {
        // As rclone 1.76 reports them (docs/content/onedrive.md).
        assert_eq!(unreadable_kind("error listing: couldn't list files: invalidResourceId: ObjectHandle is Invalid"), Group::Vault);
        assert_eq!(
            unreadable_kind("couldn't list files: invalidRequest: The provided drive id appears to be malformed, or does not represent a valid drive."),
            Group::SharedUnreadable
        );
        assert_eq!(unreadable_kind("failed to read directory entry: open /x: permission denied"), Group::Unreadable);
        let line = r#"2026/12/23 12:00:00 ERROR : Gesperrt/Tief: failed to open directory "Gesperrt/Tief": open /x/Gesperrt/Tief: permission denied"#;
        assert_eq!(unopened_dir(line).as_deref(), Some("Gesperrt/Tief"));
        assert_eq!(unopened_dir("2026/12/23 12:00:00 ERROR : a.txt: Failed to copy: x"), None);
    }

    #[test]
    fn escapes_globs_in_filter_rules() {
        assert_eq!(glob_escape("a/b.txt"), "/a/b.txt");
        assert_eq!(glob_escape("Stern*?[x]{y}\\z"), "/Stern\\*\\?\\[x\\]\\{y\\}\\\\z");
    }

    #[test]
    fn reads_rclone_listings_and_times() {
        let list = json!([
            {"Path": "Ordner", "Name": "Ordner", "Size": -1, "ModTime": "2019-05-01T10:00:00Z", "IsDir": true},
            {"Path": "Ordner/a.txt", "Name": "a.txt", "Size": 12, "ModTime": "1975-01-01T00:00:00.5+01:00", "IsDir": false}
        ]);
        let listing = parse_listing(&list);
        assert_eq!(listing.dirs, ["Ordner"]);
        assert_eq!(listing.files, [file("Ordner/a.txt", 12, 157_766_400 - 3600)]);
        assert_eq!(epoch_seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(epoch_seconds("2024-02-29T00:00:00.123456789Z"), Some(1_709_164_800));
    }

    #[test]
    fn finds_links_on_the_mac() {
        let dir = std::env::temp_dir().join(format!("umzug-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        std::fs::write(dir.join("a/b/datei"), "x").unwrap();
        std::os::unix::fs::symlink(dir.join("a/b/datei"), dir.join("a/Verknüpfung")).unwrap();
        std::os::unix::fs::symlink(dir.join("a"), dir.join("Ordnerlink")).unwrap();
        assert_eq!(symlinks(&dir), ["Ordnerlink", "a/Verknüpfung"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
