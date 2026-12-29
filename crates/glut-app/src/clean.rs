//! Glut cleans its own `~/.glut` (T82, `glut clean`, `/clean`): the snapshots, journals and `lean.jsonl` by the
//! library's passes, the sessions — with their event logs and long results — and the images and documents no kept
//! session holds by this one; the exports, the Linux sandbox's quarantine and the plugins are only counted, they are
//! the owner's files. The owner's terms are in `~/.glut/clean.json` ([`glut::clean::Keep`]); a pass runs on its own
//! once a day as Glut starts, in the background. Axiomata never touches `~/.glut`: it calls `glut clean --json` and
//! shows what it says.

use std::collections::{BTreeMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Utc};
use glut::clean::{Keep, Tally};
use serde::{Deserialize, Serialize};

use crate::held::{self, By, Held};
use crate::marks::Marks;
use crate::store::{Session, is_id};

/// The version of [`Report`]'s shape, for a reader of `--json` (Axiomata's Storage settings).
pub const VERSION: u32 = 1;
/// How often a pass runs on its own.
pub const EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// An image or a document younger than this stays though no kept session names it: one pasted into a draft or a session
/// not yet saved, in this window or another.
const FILE_GRACE: Duration = Duration::from_secs(24 * 60 * 60);
/// The file whose time says when the last pass ended, in `~/.glut`.
const MARKER: &str = "cleaned";
/// The lock one pass at a time holds, in `~/.glut`: two windows starting together sweep once.
const LOCK: &str = "clean.lock";
/// The kinds a report lists, in its order: the fixed words of `--json`.
pub const ITEMS: [&str; 16] = [
    "snapshots",
    "journals",
    "sessions",
    "results",
    "images",
    "documents",
    "exports",
    "lean",
    "quarantine",
    "arena",
    "version",
    "plugins",
    "worktrees",
    "messages",
    "spending",
    "other",
];
/// Where Glut's worktrees lie, in `~/.glut`.
const TREES: &str = "worktrees";
/// A bench task's start repository left behind (a window closed mid-task) goes after this long.
const BENCH_GRACE: Duration = Duration::from_secs(24 * 60 * 60);
/// A subagent's copy left behind goes after this long: the owner may still look for its work there.
const COPY_GRACE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// What one pass found and did, as `glut clean --json` writes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub version: u32,
    pub dry_run: bool,
    /// All of `~/.glut` as the pass found it.
    pub total_bytes: u64,
    /// What went — or would go, in a dry run.
    pub freeable_bytes: u64,
    /// When the pass before this one ended.
    pub last_run: Option<DateTime<Utc>>,
    /// One line for each of [`ITEMS`].
    pub items: Vec<Tally>,
}

/// One pass over `~/.glut` below `home`, by the terms `keep`; `dry` only counts.
pub fn clean(home: &Path, keep: &Keep, dry: bool) -> Report {
    let glut_dir = home.join(glut::providers::DIR);
    let last_run = last_run(home);
    let total_bytes = glut::clean::size_of(&glut_dir);
    let snapshots = glut::snapshot::clean(
        &glut_dir.join("snapshots"),
        glut::clean::span(keep.snapshots),
        dry,
    );
    let journals = glut::journal::clean(
        &glut_dir.join("runs"),
        glut::clean::span(keep.journals),
        dry,
    );
    let (sessions, gone) = sessions(home, keep, dry);
    let results = results(home, keep, &gone, dry);
    let shown = Shown::by_sessions(home, &gone);
    let images = images(home, shown.as_ref(), dry);
    let documents = documents(home, shown.as_ref(), dry);
    let mut exports = Tally::new("exports", None);
    exports.bytes = glut::clean::size_of(&crate::export::dir(home));
    exports.count = glut::clean::entries_in(&crate::export::dir(home));
    let lean = glut::lean::clean(
        &glut_dir.join(glut::lean::FILE),
        glut::clean::span(keep.lean),
        dry,
    );
    // What the Linux sandbox moved out of a project (T59): only counted — the owner looks and decides.
    let held = glut_dir.join("quarantine");
    let mut quarantine = Tally::new("quarantine", None);
    quarantine.bytes = glut::clean::size_of(&held);
    quarantine.count = glut::clean::entries_in(&held);
    let arena = arena(home, dry, SystemTime::now());
    // #158/#159: what version's news were seen and which is newest — a few bytes, never removed.
    let kept = glut_dir.join(crate::version::FILE);
    let mut version = Tally::new("version", None);
    version.bytes = std::fs::metadata(&kept).map_or(0, |meta| meta.len());
    version.count = u64::from(kept.is_file());
    // The owner's plugins and their storage: only counted — they go by `glut plugin remove`, never by age.
    let installed = glut_dir.join(glut::plugins::FOLDER);
    let mut plugins = Tally::new("plugins", None);
    plugins.bytes = glut::clean::size_of(&installed);
    plugins.count = glut::clean::entries_in(&installed);
    let mut items = vec![
        snapshots,
        journals,
        sessions,
        results,
        images,
        documents,
        exports,
        lean,
        quarantine,
        arena,
        version,
        plugins,
        worktrees(home, dry, SystemTime::now()),
        messages(home, dry, SystemTime::now()),
        glut::spending::clean(home, dry),
    ];
    let mut other = Tally::new("other", None);
    other.bytes = total_bytes.saturating_sub(items.iter().map(|item| item.bytes).sum());
    items.push(other);
    if !dry {
        mark_done(home);
    }
    Report {
        version: VERSION,
        dry_run: dry,
        total_bytes,
        freeable_bytes: items.iter().map(|item| item.freeable_bytes).sum(),
        last_run,
        items,
    }
}

/// Where sessions, helpers and subagents have files of their own: only counted, for they may hold work nobody took over.
/// A session's goes with it, or by the owner's word; a subagent's copy goes with its conversation, and one that a Glut
/// left behind as it ended all at once — nobody can take from it any more — after [`COPY_GRACE`].
fn worktrees(home: &Path, dry: bool, now: SystemTime) -> Tally {
    let trees = home.join(glut::providers::DIR).join(TREES);
    let mut tally = Tally::new("worktrees", None);
    tally.bytes = glut::clean::size_of(&trees);
    tally.count = glut::clean::entries_in(&trees);
    for left in crate::worktree::unheld(home, COPY_GRACE, now) {
        let bytes = left.bytes();
        // What could not go is not said to have gone.
        if dry || left.remove().is_ok() {
            tally.freeable_bytes += bytes;
            tally.freeable_count += 1;
        }
    }
    tally
}

/// The arena (T61): `~/.glut/arena` counted (its results and task sets are kept), and a bench task's start repository
/// or check folder a closed window left removed after [`BENCH_GRACE`] — only a folder directly in
/// [`crate::bench::starts_dir`] or [`crate::bench::checks_dir`], never through a link.
fn arena(home: &Path, dry: bool, now: SystemTime) -> Tally {
    let mut tally = Tally::new("arena", None);
    tally.bytes = glut::clean::size_of(&home.join(glut::providers::DIR).join("arena"));
    for folder in [
        crate::bench::starts_dir(home),
        crate::bench::checks_dir(home),
    ] {
        if !std::fs::symlink_metadata(&folder).is_ok_and(|meta| meta.is_dir()) {
            continue;
        }
        tally.count += glut::clean::entries_in(&folder);
        for entry in std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
        {
            let path = entry.path();
            let plain = entry.file_type().is_ok_and(|kind| kind.is_dir());
            if !plain || age(&path, now) < BENCH_GRACE {
                continue;
            }
            tally.freeable_bytes += glut::clean::size_of(&path);
            tally.freeable_count += 1;
            if !dry {
                let _ = std::fs::remove_dir_all(&path);
            }
        }
    }
    tally
}

/// The messages written in the owner's editor (`~/.glut/tmp`): one is gone once its editor ended, and what a Glut left
/// behind goes after a week ([`crate::editing::old`]).
fn messages(home: &Path, dry: bool, now: SystemTime) -> Tally {
    let dir = crate::editing::dir(home);
    let mut tally = Tally::new("messages", None);
    tally.bytes = glut::clean::size_of(&dir);
    tally.count = glut::clean::entries_in(&dir);
    for path in crate::editing::old(&dir, now) {
        // A link is a file of its own here: what it names is not counted, and not removed.
        tally.freeable_bytes += std::fs::symlink_metadata(&path).map_or(0, |meta| meta.len());
        tally.freeable_count += 1;
        if !dry {
            let _ = std::fs::remove_file(&path);
        }
    }
    tally
}

/// When the last pass ended, if one did.
pub fn last_run(home: &Path) -> Option<DateTime<Utc>> {
    let path = home.join(glut::providers::DIR).join(MARKER);
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .map(DateTime::<Utc>::from)
}

fn mark_done(home: &Path) {
    let dir = home.join(glut::providers::DIR);
    let _ = glut::providers::make_private_dir(&dir)
        .and_then(|()| std::fs::write(dir.join(MARKER), b""));
}

/// The age of a file or folder by its last change; none when it cannot be read.
fn age(path: &Path, now: SystemTime) -> Duration {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .map(|modified| now.duration_since(modified).unwrap_or_default())
        .unwrap_or_default()
}

/// The sessions older than their term go with their event logs — none the owner pinned (glut-gui S5), none whose own
/// worktree is still there; the ids of those gone, or that would go.
fn sessions(home: &Path, keep: &Keep, dry: bool) -> (Tally, HashSet<String>) {
    let mut tally = Tally::new("sessions", Some(keep.sessions));
    if !dry {
        held::sweep(home);
    }
    // The names and pins, and the locks of the open ones, count with the sessions they are of.
    tally.bytes = held::size(home) + Marks::size(home);
    let dir = Session::dir(home);
    let now = SystemTime::now();
    // A session's files by its id: its file and its event log; the newer of them says when it was last worked in.
    let mut groups: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let id = name
            .strip_suffix(crate::log::SUFFIX)
            .or_else(|| name.strip_suffix(".json"));
        if let Some(id) = id.filter(|id| is_id(id)) {
            groups.entry(id.to_owned()).or_default().push(entry.path());
        }
    }
    let term = glut::clean::span(keep.sessions);
    // Marks that cannot be read may name any session: then none goes.
    let marks = Marks::read(home);
    let mut gone = HashSet::new();
    for (id, files) in groups {
        let size: u64 = files.iter().map(|file| glut::clean::size_of(file)).sum();
        tally.bytes += size;
        tally.count += 1;
        let newest = files
            .iter()
            .map(|file| age(file, now))
            .min()
            .unwrap_or_default();
        if newest <= term || marks.as_ref().map_or(true, |marks| marks.is_pinned(&id)) {
            continue;
        }
        // One with files of its own stays as long as those do: nobody else would find the work in them.
        if in_worktree(home, &dir.join(format!("{id}.json"))) {
            continue;
        }
        // One that is open stays, though it was not saved for long.
        let _held = if dry {
            if held::holder(home, &id).is_some() {
                continue;
            }
            None
        } else {
            match Held::take(home, &id, By::Terminal) {
                Ok(held) => held,
                Err(_) => continue,
            }
        };
        // Every file is tried; one another hand removed meanwhile counts as gone.
        let left = !dry
            && files
                .iter()
                .map(std::fs::remove_file)
                .filter(|removed| {
                    removed
                        .as_ref()
                        .is_err_and(|err| err.kind() != std::io::ErrorKind::NotFound)
                })
                .count()
                > 0;
        if left {
            continue;
        }
        tally.freeable_bytes += size;
        tally.freeable_count += 1;
        gone.insert(id);
    }
    if !dry {
        // Best effort: a mark of a session gone does nothing.
        let _ = Marks::forget(home, &gone.iter().collect::<Vec<_>>());
    }
    (tally, gone)
}

/// Whether the session kept in `file` works in a worktree of Glut's that is still there.
fn in_worktree(home: &Path, file: &Path) -> bool {
    #[derive(Deserialize)]
    struct Works {
        cwd: PathBuf,
    }
    std::fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Works>(&bytes).ok())
        .is_some_and(|works| {
            // The folder of it the session worked in may be gone while the worktree stands.
            let mut above = works.cwd.ancestors();
            above.any(|folder| folder.is_dir() && crate::worktree::is_ours(home, folder))
        })
}

/// The long results of a session gone go with it; those of no session after their own term.
fn results(home: &Path, keep: &Keep, gone: &HashSet<String>, dry: bool) -> Tally {
    let mut tally = Tally::new("results", Some(keep.results));
    let dir = crate::store::results_dir(home, "unnamed")
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    let sessions = Session::dir(home);
    let now = SystemTime::now();
    let term = glut::clean::span(keep.results);
    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let id = entry.file_name().to_string_lossy().into_owned();
        let size = glut::clean::size_of(&path);
        tally.bytes += size;
        tally.count += 1;
        let orphan = !sessions.join(format!("{id}.json")).exists() && age(&path, now) > term;
        if !gone.contains(&id) && !orphan {
            continue;
        }
        let removed = dry
            || match entry.file_type() {
                Ok(kind) if kind.is_dir() => std::fs::remove_dir_all(&path),
                _ => std::fs::remove_file(&path),
            }
            .is_ok();
        if removed {
            tally.freeable_bytes += size;
            tally.freeable_count += 1;
        }
    }
    tally
}

/// The names of the files the sessions that stay show or read. A name says which one it is, for it is the hash of what
/// the file holds: a session's path to it may be spelt another way, and is never a path to remove.
struct Shown {
    images: HashSet<OsString>,
    documents: HashSet<OsString>,
}

impl Shown {
    /// Those of every session but the ones that are `gone`; none where a session cannot be read: it may hold any.
    fn by_sessions(home: &Path, gone: &HashSet<String>) -> Option<Self> {
        let readable = match std::fs::read_dir(Session::dir(home)) {
            Ok(entries) => entries
                .flatten()
                .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
                .count(),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => 0,
            Err(_) => return None,
        };
        let mut read = 0;
        let mut shown = Self {
            images: HashSet::new(),
            documents: HashSet::new(),
        };
        let name = |path: &PathBuf| path.file_name().map(OsString::from);
        Session::each(home, |session| {
            read += 1;
            if !gone.contains(&session.id) {
                let images = session.images().filter_map(|image| name(&image.path));
                shown.images.extend(images);
                let given = session.documents.iter();
                shown
                    .documents
                    .extend(given.filter_map(|given| name(&given.path)));
            }
        });
        (read == readable).then_some(shown)
    }
}

/// The images Glut keeps (T45) that nothing shows any more: no session that stays, and no unfinished run's journal.
fn images(home: &Path, shown: Option<&Shown>, dry: bool) -> Tally {
    let journals = shown.and_then(|_| journal_texts(home));
    let stays = shown.zip(journals).map(|(shown, journals)| {
        move |name: &OsStr| {
            shown.images.contains(name)
                || journals
                    .iter()
                    .any(|text| text.contains(&*name.to_string_lossy()))
        }
    });
    let is_ours = |file: &Path| glut::images::kept_media(file).is_some();
    unshown("images", &glut::images::dir(home), is_ours, stays, dry)
}

/// The documents the owner gave sessions, once no session that stays has them.
fn documents(home: &Path, shown: Option<&Shown>, dry: bool) -> Tally {
    let stays = shown.map(|shown| |name: &OsStr| shown.documents.contains(name));
    let dir = glut::documents::dir(home);
    unshown("documents", &dir, glut::documents::is_copy, stays, dry)
}

/// The files of `dir`, counted as `kind`. One goes that Glut keeps there itself (`is_ours`), that is older than
/// [`FILE_GRACE`] — a session not saved yet may have it — and that does not have to stay; without a word on what
/// `stays`, none does.
fn unshown(
    kind: &'static str,
    dir: &Path,
    is_ours: impl Fn(&Path) -> bool,
    stays: Option<impl Fn(&OsStr) -> bool>,
    dry: bool,
) -> Tally {
    let mut tally = Tally::new(kind, None);
    let now = SystemTime::now();
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    for entry in entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file())) {
        let file = entry.path();
        let size = glut::clean::size_of(&file);
        tally.bytes += size;
        tally.count += 1;
        let goes = stays
            .as_ref()
            .is_some_and(|stays| !stays(&entry.file_name()))
            && is_ours(&file)
            && age(&file, now) > FILE_GRACE;
        if goes && (dry || std::fs::remove_file(&file).is_ok()) {
            tally.freeable_bytes += size;
            tally.freeable_count += 1;
        }
    }
    tally
}

/// The unfinished runs' journals as text (`glut run --image` holds its images there until `glut resume`); none when
/// the folder cannot be read.
fn journal_texts(home: &Path) -> Option<Vec<String>> {
    let dir = home.join(glut::providers::DIR).join("runs");
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    };
    Some(
        entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
            .filter_map(|entry| std::fs::read(entry.path()).ok())
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .collect(),
    )
}

/// What a pass in the background ended with, for the screen to say.
#[derive(Debug)]
pub enum Done {
    /// The daily pass: said only when it freed something.
    Auto(Report),
    /// `/clean now`: said whole.
    Asked(Report),
    /// `/clean`: the dry run, said whole.
    Listed(Report),
    /// `/clean` or `/clean now` that could not run.
    Failed(String),
}

/// The passes ended and not told yet.
static DONE: Mutex<Vec<Done>> = Mutex::new(Vec::new());
/// Wakes the screen when a pass ended.
static READY: OnceLock<tokio::sync::Notify> = OnceLock::new();

/// What the screen waits on to take [`take_done`].
pub fn ready() -> &'static tokio::sync::Notify {
    READY.get_or_init(tokio::sync::Notify::new)
}

/// Whether the last pass ended less than [`EVERY`] ago.
fn ran_lately(home: &Path) -> bool {
    last_run(home).is_some_and(|last| {
        Utc::now()
            .signed_duration_since(last)
            .to_std()
            .is_ok_and(|since| since < EVERY)
    })
}

/// A pass in the background, if the last one ended more than [`EVERY`] ago and no other runs: its report waits in
/// [`take_done`]. `told` is called with it too (`glut run` says it on stderr). A file of terms that does not read
/// stops it: Glut never removes by terms it cannot read. The handle lets a short process wait for it.
pub fn auto(
    home: &Path,
    told: impl FnOnce(&Report) + Send + 'static,
) -> Option<std::thread::JoinHandle<()>> {
    if ran_lately(home) {
        return None;
    }
    let keep = Keep::load(home).ok()?;
    let home = home.to_path_buf();
    Some(std::thread::spawn(move || {
        // Another window may have ended its pass while this one waited for the lock.
        let pass = locked(&home, || {
            (!ran_lately(&home)).then(|| clean(&home, &keep, false))
        });
        if let Ok(Some(report)) = pass {
            told(&report);
            remember(Done::Auto(report));
        }
    }))
}

/// A pass the owner asked for, waited for.
///
/// # Errors
///
/// Another pass is under way, or its lock cannot be made.
pub fn pass(home: &Path, keep: &Keep) -> Result<Report, String> {
    locked(home, || clean(home, keep, false))
}

/// A pass the owner asked for (`/clean now`), in the background.
pub fn now(home: &Path, keep: Keep) {
    let home = home.to_path_buf();
    std::thread::spawn(move || {
        remember(match pass(&home, &keep) {
            Ok(report) => Done::Asked(report),
            Err(reason) => Done::Failed(reason),
        });
    });
}

/// The dry run of `/clean`, in the background: it walks every store and reads every session.
pub fn list(home: &Path, keep: Keep) {
    let home = home.to_path_buf();
    std::thread::spawn(move || remember(Done::Listed(clean(&home, &keep, true))));
}

fn remember(done: Done) {
    if let Ok(mut list) = DONE.lock() {
        list.push(done);
    }
    ready().notify_one();
}

/// `pass` under the lock of `~/.glut`.
///
/// # Errors
///
/// [`clean_busy`](crate::texts) when another pass holds it, or why the lock cannot be made.
fn locked<T>(home: &Path, pass: impl FnOnce() -> T) -> Result<T, String> {
    let dir = home.join(glut::providers::DIR);
    glut::providers::make_private_dir(&dir).map_err(|err| format!("{}: {err}", dir.display()))?;
    let path = dir.join(LOCK);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|err| format!("{}: {err}", path.display()))?;
    match glut::lock::take(&file) {
        Ok(()) => Ok(pass()),
        Err(std::fs::TryLockError::WouldBlock) => Err(tr!(clean_busy).to_owned()),
        Err(std::fs::TryLockError::Error(err)) => Err(format!("{}: {err}", path.display())),
    }
}

/// The passes ended since the last look.
pub fn take_done() -> Vec<Done> {
    DONE.lock()
        .map(|mut done| std::mem::take(&mut *done))
        .unwrap_or_default()
}

/// Bytes as a person reads them: `523 MB`, `1.5 MB`, `48 KB`.
pub fn shown(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1000.0;
    let mut unit = 0;
    while value >= 1000.0 && unit + 1 < UNITS.len() {
        value /= 1000.0;
        unit += 1;
    }
    if value < 10.0 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

/// What a pass freed, said once it ended on its own; none when nothing went.
pub fn freed(report: &Report) -> Option<String> {
    (report.freeable_bytes > 0).then(|| tr!(clean_auto, freeable = shown(report.freeable_bytes)))
}

/// How many sessions went, or would go.
pub fn sessions_gone(report: &Report) -> u64 {
    let sessions = report.items.iter().find(|item| item.name == "sessions");
    sessions.map_or(0, |item| item.freeable_count)
}

/// The report for a person: a line for each kind with something in it, and the sum.
pub fn lines(report: &Report) -> Vec<String> {
    let mut lines = Vec::new();
    for item in report
        .items
        .iter()
        .filter(|item| item.bytes > 0 || item.count > 0)
    {
        let name = crate::texts::t()
            .clean_names
            .get(
                ITEMS
                    .iter()
                    .position(|known| *known == item.name)
                    .unwrap_or(ITEMS.len()),
            )
            .copied()
            .unwrap_or(&item.name);
        let mut line = tr!(clean_item, name = name, bytes = shown(item.bytes));
        if item.freeable_bytes > 0 || item.freeable_count > 0 {
            line.push_str(&if report.dry_run {
                tr!(clean_item_would_go, bytes = shown(item.freeable_bytes))
            } else {
                tr!(clean_item_went, bytes = shown(item.freeable_bytes))
            });
            // A session is small and gone for good: its bytes alone would hide that.
            if item.name == "sessions" {
                line.push_str(&tr!(clean_item_count, n = item.freeable_count));
            }
        }
        if let Some(keep) = &item.keep {
            line.push_str(&tr!(clean_item_kept, keep = keep));
        }
        lines.push(line);
    }
    lines.push(if report.dry_run {
        tr!(
            clean_total_dry,
            total = shown(report.total_bytes),
            freeable = shown(report.freeable_bytes)
        )
    } else {
        tr!(
            clean_total_done,
            total = shown(report.total_bytes),
            freeable = shown(report.freeable_bytes)
        )
    });
    // After a pass, the one before it would only mislead.
    if report.dry_run {
        lines.push(match report.last_run {
            Some(when) => tr!(
                clean_last,
                when = when.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M")
            ),
            None => tr!(clean_never).to_owned(),
        });
    }
    lines
}

/// `glut clean`'s commands beside the pass itself.
#[derive(clap::Subcommand)]
pub enum Command {
    /// The terms Glut keeps its data for, or one of them set: snapshots, journals, sessions, results or lean, in days
    /// (30d).
    Keep {
        /// snapshots, journals, sessions, results or lean.
        kind: Option<String>,
        /// Days, as 30d.
        #[arg(requires = "kind")]
        term: Option<String>,
    },
}

/// `glut clean`: the pass (`dry`: only counted), as lines or as JSON, or a `keep` command.
pub fn headless(command: Option<Command>, dry: bool, json: bool) -> std::process::ExitCode {
    let fail = |reason: &str| {
        eprintln!("glut clean: {reason}");
        std::process::ExitCode::from(1)
    };
    let home = match glut::permissions::settings::home_dir() {
        Ok(home) => home,
        Err(err) => return fail(&err.to_string()),
    };
    if let Some(Command::Keep { kind, term }) = command {
        return match keep_command(&home, kind.as_deref(), term.as_deref()) {
            Ok(said) => {
                println!("{said}");
                std::process::ExitCode::SUCCESS
            }
            Err(reason) => fail(&reason),
        };
    }
    let keep = match Keep::load(&home) {
        Ok(keep) => keep,
        Err(err) => return fail(&err.to_string()),
    };
    let report = if dry {
        clean(&home, &keep, true)
    } else {
        match pass(&home, &keep) {
            Ok(report) => report,
            Err(reason) => return fail(&reason),
        }
    };
    if json {
        match serde_json::to_string_pretty(&report) {
            Ok(text) => println!("{text}"),
            Err(err) => return fail(&err.to_string()),
        }
    } else {
        for line in lines(&report) {
            println!("{line}");
        }
    }
    std::process::ExitCode::SUCCESS
}

/// `keep` without words: every term; with a kind and a term: that one set and kept. A file of terms that does not
/// read is set anew from the defaults and this term — so the owner mends it by a command, never by hand.
///
/// # Errors
///
/// A message when the words are not a kind and a term, the file cannot be read for the list, or cannot be written.
pub fn keep_command(home: &Path, kind: Option<&str>, term: Option<&str>) -> Result<String, String> {
    let loaded = Keep::load(home).map_err(|err| err.to_string());
    match (kind, term) {
        (None, _) => {
            let keep = loaded?;
            Ok(glut::clean::KINDS
                .iter()
                .map(|kind| {
                    format!(
                        "{kind} {}",
                        glut::clean::term(keep.days(kind).unwrap_or_default())
                    )
                })
                .collect::<Vec<_>>()
                .join(" · "))
        }
        (Some(kind), Some(term)) => {
            let mut keep = loaded.clone().unwrap_or_default();
            if !glut::clean::KINDS.contains(&kind) {
                let kinds = glut::clean::KINDS.join(", ");
                return Err(tr!(
                    clean_no_kind,
                    kind = crate::text::clean(kind),
                    kinds = kinds
                ));
            }
            if glut::clean::parse_days(term).is_err() {
                let most = glut::clean::MOST_DAYS;
                return Err(tr!(
                    clean_no_term,
                    term = crate::text::clean(term),
                    most = most
                ));
            }
            keep.set(kind, term)?;
            keep.save(home).map_err(|err| err.to_string())?;
            let said = tr!(clean_keep_set, kind = kind, keep = term);
            Ok(match loaded {
                Ok(_) => said,
                Err(broken) => format!("{broken}\n{said}"),
            })
        }
        (Some(_), None) => Err(tr!(clean_usage).to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bench_start_left_behind_goes_after_a_day_and_a_link_never() {
        let home = home("arena");
        let bench = crate::bench::starts_dir(&home);
        let elsewhere = home.join("elsewhere");
        for folder in [
            &bench.join("old"),
            &bench.join("young"),
            &elsewhere.join("work"),
        ] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::fs::write(bench.join("old/f"), "x").unwrap();
        glut::own::link(&elsewhere, bench.join("linked")).unwrap();
        // The folder itself a link: what it leads to is never the bench's.
        let checks = crate::bench::checks_dir(&home);
        glut::own::link(&elsewhere, &checks).unwrap();
        let later = SystemTime::now() + BENCH_GRACE + Duration::from_secs(60);
        glut::own::set_modified(bench.join("young"), later).unwrap();
        let dry = arena(&home, true, later);
        assert_eq!(dry.freeable_count, 1);
        assert!(bench.join("old").exists(), "a dry run removes nothing");
        arena(&home, false, later);
        assert!(!bench.join("old").exists());
        assert!(bench.join("young").exists() && elsewhere.join("work").exists());
        // No command writes there: nothing of the arena's lies in a folder one could swap for a link.
        assert!(bench.starts_with(home.join(".glut")) && checks.starts_with(home.join(".glut")));
        let _ = std::fs::remove_dir_all(&home);
    }

    /// A copy a Glut left behind as it ended all at once goes after a week; one that a Glut holds never does, nor what
    /// only looks like one.
    #[test]
    fn a_subagents_copy_left_behind_goes_after_a_week_and_one_in_use_never() {
        use crate::own_copy::Copy;
        let (home, repo) = crate::worktree::testing::repo("clean-copies");
        std::fs::create_dir_all(&home).unwrap();
        let made = |branch: &str| Copy::make(&home, &repo, branch).unwrap().copy.tree;
        let (left, held, helpers) = (
            made("glut/subagent-1"),
            made("glut/subagent-1"),
            made("glut/docs"),
        );
        assert_ne!(left.place, held.place, "each gets a place of its own");
        drop(crate::worktree::hold(&left).expect("locked"));
        let _held = crate::worktree::hold(&held).expect("locked");
        let now = SystemTime::now();
        assert_eq!(worktrees(&home, false, now).freeable_count, 0, "too young");
        let later = now + COPY_GRACE + Duration::from_secs(60);
        let dry = worktrees(&home, true, later);
        assert!(dry.freeable_count == 1 && dry.freeable_bytes > 0);
        assert!(left.place.exists(), "a dry run removes nothing");
        assert_eq!(worktrees(&home, false, later).freeable_count, 1);
        assert!(!left.place.exists());
        assert!(held.place.exists() && helpers.place.exists());
        assert_eq!(worktrees(&home, false, later).freeable_count, 0);
        let _ = std::fs::remove_dir_all(home.parent().unwrap());
    }

    fn home(label: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("glut-clean-{label}-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".glut")).unwrap();
        home
    }

    fn aged(path: &Path, days: u64) {
        let past = SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60);
        glut::own::set_modified(path, past).unwrap();
    }

    fn session_with_image(home: &Path, image: &Path) -> Session {
        let mut session = Session::new(Path::new("/w"), "p", "m");
        let mut message = glut::Message::user("look");
        message.images.push(glut::images::Image {
            number: 1,
            path: image.to_path_buf(),
            media: "image/png".into(),
            width: 1,
            height: 1,
            bytes: 4,
        });
        session.conversation.push(message);
        session.save(home).unwrap();
        session
    }

    #[test]
    fn an_old_session_goes_with_its_log_results_and_the_images_only_it_held() {
        let home = home("sessions");
        let images = glut::images::dir(&home);
        std::fs::create_dir_all(&images).unwrap();
        let (only_old, shared) = (
            images.join(format!("{}.png", "a".repeat(64))),
            images.join(format!("{}.png", "b".repeat(64))),
        );
        for image in [&only_old, &shared] {
            std::fs::write(image, b"\x89PNG").unwrap();
            aged(image, 3);
        }
        let old = session_with_image(&home, &only_old);
        let young = session_with_image(&home, &shared);
        let mut also = Session::load(&home, &old.id).unwrap();
        let second = glut::images::Image {
            path: shared.clone(),
            ..also.conversation[0].images[0].clone()
        };
        also.conversation[0].images.push(second);
        also.save(&home).unwrap();
        let log = Session::dir(&home).join(format!("{}{}", old.id, crate::log::SUFFIX));
        std::fs::write(&log, "{}\n").unwrap();
        let results = crate::store::results_dir(&home, &old.id);
        std::fs::create_dir_all(&results).unwrap();
        std::fs::write(results.join("r1.txt"), "long").unwrap();
        let session_file = Session::dir(&home).join(format!("{}.json", old.id));
        aged(&session_file, 100);
        aged(&log, 100);

        // Pinned by the owner it stays, however old; so does every session while the marks cannot be read.
        let marks = home.join(".glut/session-marks.json");
        let freeable = || clean(&home, &Keep::default(), true).items[2].freeable_count;
        Marks::pin(&home, &old.id, true).unwrap();
        assert_eq!(freeable(), 0);
        std::fs::write(&marks, "odd").unwrap();
        assert_eq!(freeable(), 0);
        std::fs::remove_file(&marks).unwrap();
        // Nor does one that is open, though it was not saved for long.
        let open = Held::take(&home, &old.id, By::Window).unwrap();
        assert_eq!(freeable(), 0);
        clean(&home, &Keep::default(), false);
        assert!(session_file.exists());
        drop(open);

        let counted = clean(&home, &Keep::default(), true);
        let item = |report: &Report, name: &str| {
            report
                .items
                .iter()
                .find(|item| item.name == name)
                .unwrap()
                .clone()
        };
        assert_eq!(item(&counted, "sessions").freeable_count, 1);
        assert_eq!(item(&counted, "results").freeable_count, 1);
        assert_eq!(
            item(&counted, "images").freeable_count,
            1,
            "the shared one stays"
        );
        assert!(
            session_file.exists() && results.exists() && only_old.exists(),
            "a dry run removes nothing"
        );
        assert_eq!(counted.items.len(), ITEMS.len());
        for lang in glut::lang::Lang::ALL {
            assert_eq!(
                crate::texts::of(lang).clean_names.len(),
                ITEMS.len(),
                "{}: a name for every kind, in order",
                lang.code()
            );
        }

        let done = clean(&home, &Keep::default(), false);
        assert!(done.freeable_bytes > 0);
        assert!(!session_file.exists() && !log.exists() && !results.exists() && !only_old.exists());
        assert!(shared.exists());
        assert!(Session::load(&home, &young.id).is_ok());
        assert!(last_run(&home).is_some());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_document_goes_with_the_last_session_it_was_given_to() {
        let home = home("documents");
        let given = |name: &str, holds: &str| {
            let given = glut::documents::keep(&home, holds.as_bytes(), name).unwrap();
            aged(&given.path, 3);
            given
        };
        let (only, shared, loose) = (
            given("a.pdf", "a"),
            given("b.pdf", "b"),
            given("c.pdf", "c"),
        );
        let foreign = glut::documents::dir(&home).join("notes.pdf");
        std::fs::write(&foreign, "x").unwrap();
        aged(&foreign, 3);
        let session = |documents: &[&glut::documents::Given]| {
            let mut session = Session::new(Path::new("/w"), "p", "m");
            session.conversation.push(glut::Message::user("read it"));
            session.documents = documents.iter().map(|&given| given.clone()).collect();
            session.save(&home).unwrap();
            session
        };
        let (one, other) = (session(&[&only, &shared]), session(&[&shared]));
        assert_eq!(
            Session::load(&home, &one.id).unwrap().documents,
            [only.clone(), shared.clone()]
        );
        // A fork reads what its session was given, and so does a copy.
        assert_eq!(one.copy().documents, one.documents);

        let documents = |dry| {
            let report = clean(&home, &Keep::default(), dry);
            let item = report.items.iter().find(|item| item.name == "documents");
            let item = item.unwrap();
            (item.count, item.freeable_count)
        };
        assert_eq!(documents(true), (4, 1));
        // One given a moment ago may belong to a session that is not kept yet.
        aged(&loose.path, 0);
        assert_eq!(documents(false), (4, 0));
        aged(&loose.path, 3);
        // A session that cannot be read may have any of them.
        let broken = Session::dir(&home).join("20260101-000000000-1.json");
        std::fs::write(&broken, "{").unwrap();
        assert_eq!(documents(false), (4, 0));
        std::fs::remove_file(&broken).unwrap();
        assert_eq!(documents(false), (4, 1));
        assert!(!loose.path.exists());

        // A session deleted takes along what no other has, nor the screen.
        Session::delete(&home, &one.id, std::slice::from_ref(&only.path)).unwrap();
        assert!(only.path.exists() && shared.path.exists());
        Session::delete(&home, &other.id, &[]).unwrap();
        assert!(!shared.path.exists() && foreign.exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn an_old_session_stays_as_long_as_the_worktree_it_works_in() {
        let home = home("in-a-worktree");
        let tree = home.join(".glut/worktrees/repo-fix");
        let sub = tree.join("crates/one");
        std::fs::create_dir_all(&sub).unwrap();
        // One worked in a folder of it that is gone.
        let gone = tree.join("crates/gone");
        let old = [&tree, &sub, &gone].map(|cwd| {
            let mut session = Session::new(cwd, "p", "m");
            session.conversation.push(glut::Message::user("fix it"));
            session.save(&home).unwrap();
            let file = Session::dir(&home).join(format!("{}.json", session.id));
            aged(&file, 100);
            file
        });
        clean(&home, &Keep::default(), false);
        assert!(old.iter().all(|file| file.exists()));
        std::fs::remove_dir_all(&tree).unwrap();
        clean(&home, &Keep::default(), false);
        assert!(!old.iter().any(|file| file.exists()));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn results_of_no_session_go_after_their_term_and_exports_are_only_counted() {
        let home = home("results");
        let stray = crate::store::results_dir(&home, "20260101-000000000-1");
        std::fs::create_dir_all(&stray).unwrap();
        std::fs::write(stray.join("r.txt"), "x").unwrap();
        let fresh = crate::store::results_dir(&home, "20260101-000000000-2");
        std::fs::create_dir_all(&fresh).unwrap();
        aged(&stray, 40);
        let exports = crate::export::dir(&home);
        std::fs::create_dir_all(&exports).unwrap();
        std::fs::write(exports.join("old.md"), "kept").unwrap();
        aged(&exports.join("old.md"), 400);
        let done = clean(&home, &Keep::default(), false);
        assert!(!stray.exists() && fresh.exists());
        assert!(exports.join("old.md").exists());
        let exported = done
            .items
            .iter()
            .find(|item| item.name == "exports")
            .unwrap();
        assert_eq!(
            (
                exported.count,
                exported.freeable_count,
                exported.keep.clone()
            ),
            (1, 0, None)
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_json_names_its_fields_for_a_reader_outside() {
        let report = Report {
            version: VERSION,
            dry_run: true,
            total_bytes: 3,
            freeable_bytes: 1,
            last_run: None,
            items: vec![Tally::new("snapshots", Some(7))],
        };
        let json = serde_json::to_value(&report).unwrap();
        for field in [
            "version",
            "dryRun",
            "totalBytes",
            "freeableBytes",
            "lastRun",
            "items",
        ] {
            assert!(json.get(field).is_some(), "{field}");
        }
        let item = &json["items"][0];
        for field in [
            "name",
            "bytes",
            "freeableBytes",
            "count",
            "freeableCount",
            "keep",
        ] {
            assert!(item.get(field).is_some(), "{field}");
        }
    }

    #[test]
    fn a_term_is_set_by_its_kind_and_kept() {
        let home = home("keep");
        let said = keep_command(&home, Some("sessions"), Some("30d")).unwrap();
        assert!(said.contains("30d"), "{said}");
        assert_eq!(Keep::load(&home).unwrap().sessions, 30);
        assert!(keep_command(&home, Some("images"), Some("30d")).is_err());
        assert!(keep_command(&home, Some("sessions"), Some("30")).is_err());
        let listed = keep_command(&home, None, None).unwrap();
        assert!(
            listed.contains("sessions 30d") && listed.contains("snapshots 7d"),
            "{listed}"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn an_image_an_unfinished_runs_journal_names_stays() {
        let home = home("journal-image");
        let images = glut::images::dir(&home);
        std::fs::create_dir_all(&images).unwrap();
        let name = format!("{}.png", "c".repeat(64));
        std::fs::write(images.join(&name), b"\x89PNG").unwrap();
        aged(&images.join(&name), 3);
        let runs = home.join(".glut/runs");
        std::fs::create_dir_all(&runs).unwrap();
        std::fs::write(
            runs.join("run-1.jsonl"),
            format!("{{\"path\":\"/elsewhere/{name}\"}}\n"),
        )
        .unwrap();
        let counted = clean(&home, &Keep::default(), true);
        let item = counted
            .items
            .iter()
            .find(|item| item.name == "images")
            .unwrap();
        assert_eq!(
            item.freeable_count, 0,
            "held by its name, wherever the path says it is"
        );
        std::fs::remove_file(runs.join("run-1.jsonl")).unwrap();
        clean(&home, &Keep::default(), false);
        assert!(!images.join(&name).exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_plugins_are_counted_and_never_removed_however_old() {
        let home = home("plugins");
        let storage = home.join(".glut/plugins/test/storage");
        std::fs::create_dir_all(&storage).unwrap();
        std::fs::write(storage.join("kept"), b"twelve bytes").unwrap();
        aged(&storage.join("kept"), 400);
        clean(&home, &Keep::default(), false);
        let counted = clean(&home, &Keep::default(), true);
        let item = counted
            .items
            .iter()
            .find(|item| item.name == "plugins")
            .unwrap();
        assert!(item.bytes >= 12 && item.count >= 1, "{item:?}");
        assert_eq!(item.freeable_bytes, 0);
        assert!(storage.join("kept").is_file());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_broken_file_of_terms_stops_the_pass_and_keep_mends_it() {
        let home = home("broken");
        std::fs::write(Keep::path(&home), r#"{"sessions": 0}"#).unwrap();
        assert!(
            auto(&home, |_| {}).is_none(),
            "no pass by terms that do not read"
        );
        assert!(keep_command(&home, None, None).is_err());
        let said = keep_command(&home, Some("sessions"), Some("30d")).unwrap();
        assert!(said.contains("30d"), "{said}");
        assert_eq!(Keep::load(&home).unwrap().sessions, 30);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn bytes_read_as_a_person_says_them() {
        assert_eq!(shown(512), "512 B");
        assert_eq!(shown(48_000), "48 KB");
        assert_eq!(shown(1_500_000), "1.5 MB");
        assert_eq!(shown(523_000_000), "523 MB");
    }
}
