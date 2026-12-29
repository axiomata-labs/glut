//! Snapshots of the work folder and undo (Glut 2, D, G11 — after Opencode's snapshots): before the first step of a run
//! that may change files, and before every later such step, the folder is recorded in a shadow git store; `glut undo`
//! puts it back as it was before the run, or before one step.
//!
//! * **Outside the folder**: the store is `<root>/<hash of the folder>` (the harness's `~/.glut/snapshots`, mode 0700),
//!   used with `--git-dir` and `--work-tree` — nothing is written into the folder, its own `.git` is never touched, and
//!   its `.gitignore` decides what is recorded, plus `target/`, `node_modules/`, nested repositories and every file
//!   over [`MAX_FILE_BYTES`]. A folder of more than [`MAX_FILES`] files, the home folder or `/` get no snapshots.
//! * **Isolated from the owner's git setup**: a cleared environment, no global or system config (so no filters, hooks,
//!   fsmonitor or signing), no attributes or excludes file of the owner's, and a time limit on every git call.
//! * **One chain per run** (`refs/glut/<run>`, built with `write-tree`/`commit-tree`, its own index file): runs on the
//!   same folder share neither an index nor a history, and when a run's record is older than [`KEEP`] (G11) its ref
//!   goes and `gc` frees what only it held. One lock per store serialises snapshots, restores and sweeps.
//! * **Undo restores the recorded files and removes the ones the run added** — the owner's own changes to them during
//!   the run included; what is left out is never touched, but for what a command of the run was about to delete or
//!   write over in `auto`: that is set aside first ([`aside`]) and comes back too.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::junctions;
use crate::paths::{Real as _, is_top};

pub(crate) mod aside;

/// How long a run's record and its snapshots are kept (G11).
pub const KEEP: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// At most one garbage collection of a store a day.
const GC_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// Folders never recorded whatever the `.gitignore` says: build output and installed packages, large and rebuilt.
const ALWAYS_LEFT_OUT: &str = "target/\nnode_modules/\n.git/\n";
/// The same folders by their names.
const PASSED: [&str; 3] = ["target", "node_modules", ".git"];
/// A file larger than this is left out of the snapshots (an attachment, a build artifact): undo does not touch it.
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// A folder with more files than this to record gets no snapshots: recording it would cost more than a step.
pub const MAX_FILES: usize = 20_000;
/// How long one git call may take before the snapshot is given up.
const GIT_LIMIT: Duration = Duration::from_secs(60);

/// One step a run recorded: the turn and the commit of the folder just before it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub turn: u32,
    pub commit: String,
}

/// A run's record: its steps, oldest first; the first is the folder before the run changed anything.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub run: String,
    pub steps: Vec<Step>,
    /// The folders beside the working one the run recorded too (T60c), each in a store of its own under the same run:
    /// an undo puts them back with the working folder. Only in the working folder's record.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beside: Vec<PathBuf>,
}

/// The snapshots of one work folder for one run.
#[derive(Debug)]
pub struct Snapshots {
    git_dir: PathBuf,
    work_tree: PathBuf,
    record: Record,
}

/// What a run's last snapshots hold, for the gate (`auto`): whether a file deleted or overwritten now could be put
/// back.
#[derive(Debug, Clone, Default)]
pub(crate) struct Cover {
    stores: Vec<Store>,
    /// [`Self::only_looked_at`].
    only_looked_at: bool,
}

/// One folder of a [`Cover`]: its shadow store and the run's index in it, as the last snapshot left it.
#[derive(Debug, Clone)]
pub(crate) struct Store {
    git_dir: PathBuf,
    work_tree: PathBuf,
    index: PathBuf,
    run: String,
    /// The step the snapshot was taken before.
    step: u32,
    /// [`Cover::only_looked_at`].
    only_looked_at: bool,
}

/// Something in a recorded folder the last snapshot does not hold as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unrecorded {
    /// Its full path; a folder nothing of which is recorded stands for all it holds.
    pub path: PathBuf,
    /// The project's own `.gitignore` leaves it out.
    pub ignored: bool,
}

impl Cover {
    /// The snapshots of these folders together.
    pub(crate) fn of<'a>(snapshots: impl IntoIterator<Item = &'a Snapshots>) -> Self {
        let stores = snapshots
            .into_iter()
            .map(|taken| Store {
                git_dir: taken.git_dir.clone(),
                work_tree: taken.work_tree.clone(),
                index: taken.index(),
                run: taken.record.run.clone(),
                step: taken.record.steps.last().map_or(0, |step| step.turn),
                only_looked_at: false,
            })
            .collect();
        Cover {
            stores,
            only_looked_at: false,
        }
    }

    /// The same for one the step at hand is not (#135, a subagent beside the turn): what the snapshots hold can be
    /// brought back all the same, but nothing is set aside — the step lets go of that once its own command ended —,
    /// so what needs it counts as lost.
    pub(crate) fn only_looked_at(mut self) -> Self {
        self.only_looked_at = true;
        for store in &mut self.stores {
            store.only_looked_at = true;
        }
        self
    }

    /// Whether the run keeps no snapshots at all — not merely none for whoever asks.
    pub(crate) fn is_none(&self) -> bool {
        self.stores.is_empty() && !self.only_looked_at
    }

    /// The recorded folder `path` (resolved) lies in or is.
    pub(crate) fn store_for(&self, path: &Path) -> Option<&Store> {
        self.stores
            .iter()
            .filter(|store| path.starts_with(&store.work_tree))
            .max_by_key(|store| store.work_tree.components().count())
    }

    /// Lets go of what was set aside for the step at hand and nothing touched: called once its command ended.
    pub(crate) fn let_go_untouched(&self) {
        for store in &self.stores {
            if aside::holds(&store.git_dir, &store.run, store.step)
                && let Ok(_locked) = lock(&store.git_dir)
            {
                aside::let_go_untouched(&store.place(), &store.work_tree);
            }
        }
    }

    /// Every recorded folder.
    pub(crate) fn stores(&self) -> &[Store] {
        &self.stores
    }
}

impl Store {
    pub(crate) fn work_tree(&self) -> &Path {
        &self.work_tree
    }

    fn place(&self) -> aside::Place<'_> {
        aside::Place {
            git_dir: &self.git_dir,
            run: &self.run,
            step: self.step,
        }
    }

    /// Sets `paths` (in this folder, as stored) aside for an undo of the step at hand ([`aside`]); what could not be,
    /// with why. `made_again`: what below them a tool makes again, by its path in the folder.
    pub(crate) fn set_aside(
        &self,
        paths: &std::collections::BTreeSet<PathBuf>,
        made_again: aside::MadeAgain,
        reach: aside::Reach,
    ) -> Vec<(PathBuf, aside::Why)> {
        let Some(first) = paths.first() else {
            return Vec::new();
        };
        if self.only_looked_at {
            return vec![(first.clone(), aside::Why::Unreadable)];
        }
        let Ok(_locked) = lock(&self.git_dir) else {
            return vec![(first.clone(), aside::Why::Unreadable)];
        };
        aside::keep(&self.place(), &self.work_tree, paths, made_again, reach)
    }

    /// Whether the snapshot has the file `path` (as stored, in this folder).
    pub(crate) fn holds(&self, path: &Path) -> bool {
        let Ok(below) = path.strip_prefix(&self.work_tree) else {
            return false;
        };
        let named = format!(":(top,literal){}", crate::paths::text(below));
        let args = ["ls-files", "-z", "--cached", "--", &named];
        git_with_index(&self.git_dir, &self.work_tree, &self.index, &args)
            .is_ok_and(|listed| listed.split('\0').any(|file| Path::new(file) == below))
    }

    /// What lies in this folder and is not in the snapshot, or was changed since.
    ///
    /// # Errors
    ///
    /// Git failing: then nothing is known to be recorded.
    pub(crate) fn unrecorded(&self) -> Result<Vec<Unrecorded>, String> {
        let ask = |options: &[&str]| {
            let mut args = vec!["ls-files", "-z"];
            args.extend(options);
            git_with_index(&self.git_dir, &self.work_tree, &self.index, &args)
        };
        let list = |options: &[&str]| -> Result<Vec<PathBuf>, String> {
            Ok(ask(options)?
                .split('\0')
                .filter(|path| !path.is_empty())
                .map(|path| self.work_tree.join(path.trim_end_matches('/')))
                .collect())
        };
        // Without the store's own exclude list: what a snapshot leaves out by size or by name is not recorded either.
        let others = ["--others", "--directory", "--no-empty-directory"];
        let mut ignoring = others.to_vec();
        ignoring.extend(["--ignored", "--exclude-per-directory=.gitignore"]);
        let ignored = list(&ignoring)?;
        let mut out: Vec<Unrecorded> = list(&others)?
            .into_iter()
            .map(|path| Unrecorded {
                ignored: ignored.iter().any(|holds| path.starts_with(holds)),
                path,
            })
            .collect();
        out.extend(
            list(&["--modified"])?
                .into_iter()
                .filter(|path| std::fs::symlink_metadata(path).is_ok())
                .map(|path| Unrecorded {
                    path,
                    ignored: false,
                }),
        );
        // A nested repository the exclude list could not name is recorded as a bare link: nothing of it is held.
        out.extend(ask(&["--stage"])?.split('\0').filter_map(|entry| {
            let (about, path) = entry.split_once('\t')?;
            about.starts_with("160000 ").then(|| Unrecorded {
                path: self.work_tree.join(path),
                ignored: false,
            })
        }));
        Ok(out)
    }
}

/// The store of `work_tree` under `root`.
pub fn store_of(root: &Path, work_tree: &Path) -> PathBuf {
    let digest = Sha256::digest(work_tree.to_string_lossy().as_bytes());
    let name: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    root.join(name)
}

/// A run id as a ref and file name: letters, digits, `-` and `_` only.
fn checked_run(run: &str) -> Result<&str, String> {
    let ok = !run.is_empty()
        && run.len() <= 100
        && run
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    ok.then_some(run)
        .ok_or_else(|| format!("{run:?} is no run id"))
}

/// A commit id from a record: hex only, so nothing in a record is read as an option.
fn checked_commit(commit: &str) -> Result<&str, String> {
    let ok = matches!(commit.len(), 40 | 64) && commit.chars().all(|c| c.is_ascii_hexdigit());
    ok.then_some(commit)
        .ok_or_else(|| format!("{commit:?} is no commit id"))
}

impl Snapshots {
    /// The store for `work_tree` under `root`, made on first use, for the run `run`.
    ///
    /// # Errors
    ///
    /// Why there are no snapshots: a folder that is the home or the root, git missing, the store not writable.
    pub fn open(root: &Path, work_tree: &Path, run: &str) -> Result<Self, String> {
        let run = checked_run(run)?.to_owned();
        let work_tree = work_tree
            .real()
            .map_err(|err| format!("cannot use {}: {err}", work_tree.display()))?;
        let home = crate::ambient::home().and_then(|home| home.opened().ok());
        if is_top(&work_tree) || home.is_some_and(|home| home.starts_with(&work_tree)) {
            return Err("no snapshots of the home folder or a folder above it".into());
        }
        if root.opened().is_ok_and(|root| root.starts_with(&work_tree)) {
            return Err("no snapshots of a folder that holds the snapshot store".into());
        }
        if is_cache(&work_tree) {
            return Err(
                "no snapshots of build output or a cache (CACHEDIR.TAG, target/, node_modules/)"
                    .into(),
            );
        }
        let git_dir = store_of(root, &work_tree);
        if !git_dir.join("HEAD").exists() || !mark_in_use(&git_dir) {
            make_private_dir(root)?;
            make_private_dir(&git_dir)?;
            init(&git_dir)?;
            std::fs::create_dir_all(git_dir.join("info")).map_err(|err| err.to_string())?;
            std::fs::write(
                git_dir.join("folder"),
                work_tree.to_string_lossy().as_bytes(),
            )
            .map_err(|err| err.to_string())?;
        }
        Ok(Self {
            git_dir,
            work_tree,
            record: Record {
                run,
                steps: Vec::new(),
                beside: Vec::new(),
            },
        })
    }

    /// The folder recorded, resolved.
    pub fn work_tree(&self) -> &Path {
        &self.work_tree
    }

    /// Names `folders` as the ones beside this one the run records too (T60c), from the next step on.
    pub fn set_beside(&mut self, folders: Vec<PathBuf>) {
        self.record.beside = folders;
    }

    /// Records the folder before `turn`'s first change; once per turn. Returns the commit when one was made.
    ///
    /// # Errors
    ///
    /// A git failure or time-out, a folder grown too large, or a record that cannot be written.
    pub fn take(&mut self, turn: u32) -> Result<Option<String>, String> {
        if self
            .record
            .steps
            .last()
            .is_some_and(|step| step.turn == turn)
        {
            return Ok(None);
        }
        let _locked = lock(&self.git_dir)?;
        let index = self.index();
        forget_repositories(&self.git_dir, &self.work_tree, &index)?;
        let ways = junctions_in(&self.work_tree)?;
        let left_out = self.write_exclude(&ways)?;
        let git = |args: &[&str]| git_with_index(&self.git_dir, &self.work_tree, &index, args);
        add_all(&self.git_dir, &self.work_tree, &index, &ways, &[])?;
        let tree = git(&["write-tree"])?.trim().to_owned();
        let message = format!("{} before step {turn}", self.record.run);
        let mut args = vec!["commit-tree", tree.as_str(), "-m", message.as_str()];
        let parent = self.record.steps.last().map(|step| step.commit.clone());
        if let Some(parent) = &parent {
            args.extend(["-p", parent.as_str()]);
        }
        let commit = git(&args)?.trim().to_owned();
        checked_commit(&commit)?;
        git(&["update-ref", &self.reference(), &commit])?;
        self.record.steps.push(Step {
            turn,
            commit: commit.clone(),
        });
        if left_out != ALWAYS_LEFT_OUT {
            let list = aside::left_out(&self.git_dir, &self.record.run, turn);
            // An undo that misses it takes such a file for one the run added.
            make_private_dir(&aside::of_run(&self.git_dir, &self.record.run))?;
            std::fs::write(&list, left_out).map_err(|err| err.to_string())?;
        }
        self.write_record()?;
        Ok(Some(commit))
    }

    /// The store's exclude list: the always-left-out folders, the junctions `ways` (what git would record of one lies
    /// elsewhere), nested repositories (git would record them as a bare link, so undo could not put them back — they are left out,
    /// and undo does not touch them) and the files over [`MAX_FILE_BYTES`] among what git would record now; refuses a
    /// folder with more than [`MAX_FILES`] of them.
    fn write_exclude(&self, ways: &[String]) -> Result<String, String> {
        let index = self.index();
        let list = self.git_dir.join("info").join("exclude");
        // Listed without what the last step left out: held against its own list, a large file or a nested repository
        // would be missing from the next one, and recorded every second step.
        let mut exclude = String::from(ALWAYS_LEFT_OUT);
        exclude.push_str(&lines_of(ways));
        std::fs::write(&list, &exclude).map_err(|err| err.to_string())?;
        // What an undo of this step could not tell git makes none.
        spared(ways)?;
        // Told on its line too, a `.gitignore` says nothing else of them.
        let without = excluding("-x", ways.iter().map(|way| only(way)))?;
        let mut args = vec![
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ];
        args.extend(without.iter().map(String::as_str));
        let listed = git_with_index(&self.git_dir, &self.work_tree, &index, &args)?;
        // One entry per file — except a nested repository, which git lists as its folder (`dir/`).
        let entries: Vec<&str> = listed.split('\0').filter(|f| !f.is_empty()).collect();
        if entries.len() > MAX_FILES {
            return Err(format!(
                "the folder has more than {MAX_FILES} files to record"
            ));
        }
        for entry in entries {
            let path = self.work_tree.join(entry);
            let nested_repo = entry.ends_with('/') && path.join(".git").look().is_some();
            let large = std::fs::symlink_metadata(&path)
                .is_ok_and(|meta| meta.is_file() && meta.len() > MAX_FILE_BYTES);
            // A name with a line break cannot be written into the list; it is recorded instead.
            if (nested_repo || large) && !entry.contains('\n') {
                exclude.push_str(&only(entry));
                exclude.push('\n');
            }
        }
        std::fs::write(list, &exclude).map_err(|err| err.to_string())?;
        Ok(exclude)
    }

    /// Sets aside what lies in the folder now of everything a command took before: with this record an undo that puts
    /// those back can itself be undone. Best effort: an undo writes nothing over that is kept nowhere.
    fn keep_present(&self) {
        if !self.git_dir.join("aside").is_dir() {
            return;
        }
        if let Ok(_locked) = lock(&self.git_dir)
            && let Ok(held) = in_index(&self.git_dir, &self.work_tree, &self.index())
        {
            aside::keep_present(&self.git_dir, &self.work_tree, &self.record.run, &held);
        }
    }

    fn index(&self) -> PathBuf {
        self.git_dir.join(format!("index-{}", self.record.run))
    }

    fn reference(&self) -> String {
        format!("refs/glut/{}", self.record.run)
    }

    fn write_record(&self) -> Result<(), String> {
        let runs = self.git_dir.join("runs");
        std::fs::create_dir_all(&runs).map_err(|err| err.to_string())?;
        let json = serde_json::to_string_pretty(&self.record).map_err(|err| err.to_string())?;
        std::fs::write(runs.join(format!("{}.json", self.record.run)), json)
            .map_err(|err| err.to_string())
    }
}

/// The run an undo without a named run puts back: the newest of `runs` (as [`runs`] lists them) but a rewind's
/// branch run, which kept the folder as it stayed — putting it back would change nothing.
pub fn newest_to_undo(runs: &[Record]) -> Option<&Record> {
    runs.iter()
        .find(|record| !record.run.starts_with(BRANCH_RUN))
}

/// The runs recorded for `work_tree`, newest first.
pub fn runs(root: &Path, work_tree: &Path) -> Vec<Record> {
    let Ok(work_tree) = work_tree.real() else {
        return Vec::new();
    };
    let dir = store_of(root, &work_tree).join("runs");
    let mut found: Vec<(SystemTime, Record)> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let modified = entry.metadata().ok()?.modified().ok()?;
            let text = std::fs::read_to_string(entry.path()).ok()?;
            Some((modified, serde_json::from_str(&text).ok()?))
        })
        .collect();
    found.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    found.into_iter().map(|(_, record)| record).collect()
}

/// Puts `work_tree` back as it was before `run` (or before its step `step`): the recorded files as they were, the
/// files added since removed. Returns the commit restored.
///
/// # Errors
///
/// No such run or step, a malformed record, or a git failure.
pub fn restore(
    root: &Path,
    work_tree: &Path,
    run: &str,
    step: Option<u32>,
) -> Result<String, String> {
    restored(root, work_tree, run, step).map(|(commit, _)| commit)
}

/// [`restore`], with what a command had been about to take ([`aside`]) and could not be put back.
fn restored(
    root: &Path,
    work_tree: &Path,
    run: &str,
    step: Option<u32>,
) -> Result<(String, Vec<String>), String> {
    let run = checked_run(run)?;
    let work_tree = work_tree
        .real()
        .map_err(|err| format!("cannot use {}: {err}", work_tree.display()))?;
    let record = runs(root, &work_tree)
        .into_iter()
        .find(|record| record.run == run)
        .ok_or_else(|| format!("no snapshots of a run {run:?} for {}", work_tree.display()))?;
    let target = match step {
        None => record.steps.first(),
        Some(turn) => record.steps.iter().find(|s| s.turn == turn),
    }
    .ok_or_else(|| {
        format!(
            "run {run} has no snapshot before step {}",
            step.unwrap_or(0)
        )
    })?;
    let commit = checked_commit(&target.commit)?;
    let git_dir = store_of(root, &work_tree);
    let _locked = lock(&git_dir)?;
    let index = git_dir.join(format!("index-{run}"));
    let git = |args: &[&str]| git_with_index(&git_dir, &work_tree, &index, args);
    // The index becomes the snapshot; the folder follows it, and what the index does not know (added since) goes —
    // what was left out stays, it was never recorded.
    git(&["read-tree", &format!("{commit}^{{tree}}")])?;
    if cfg!(windows) {
        // As git does with a symbolic link in the place of a folder it holds files of: it goes, the folder is made anew.
        let held = git(&["ls-files", "-z", "--cached"])?;
        let ways = junctions::on_the_way(&work_tree, held.split('\0'));
        junctions::remove(&work_tree, &ways)?;
    }
    git(&["checkout-index", "--all", "--force"])?;
    // What was there and left out then is not the run's, however small it is by now.
    let turn = step.unwrap_or(target.turn);
    let list = aside::left_out(&git_dir, run, turn);
    let spared = spare_junctions(&work_tree, &list)?;
    let left_out = format!("core.excludesFile={}", list.display());
    let mut args = vec!["-c", &left_out, "clean", "--force", "-d", "--quiet"];
    args.extend(spared.iter().map(String::as_str));
    git(&args)?;
    let held = in_index(&git_dir, &work_tree, &index)?;
    let missed = aside::put_back(&git_dir, run, step, &work_tree, &held);
    let said = missed
        .iter()
        .map(|below| crate::paths::text(&work_tree.join(below)))
        .collect();
    Ok((commit.to_owned(), said))
}

/// Takes away the junctions in `work_tree` that were not there before the step whose list of what it left out is
/// `list`, and says what keeps `git clean` out of the others: it would empty what they lead to. Told on its line, since
/// a `.gitignore`, which a command writes, says more than any list.
fn spare_junctions(work_tree: &Path, list: &Path) -> Result<Vec<String>, String> {
    if !cfg!(windows) {
        return Ok(Vec::new());
    }
    let list = std::fs::read_to_string(list).unwrap_or_default();
    let before: std::collections::HashSet<&str> = list.lines().collect();
    // Whatever a command filled the folder with since, none is missed.
    let there = junctions::below(work_tree, &PASSED, usize::MAX)?;
    let (own, added): (Vec<String>, Vec<String>) = there
        .into_iter()
        .partition(|way| before.contains(only(way).as_str()));
    junctions::remove(work_tree, &added)?;
    spared(&own)
}

/// What keeps `git clean` out of the junctions `ways`, and of the folders no snapshot holds: there may be some too.
fn spared(ways: &[String]) -> Result<Vec<String>, String> {
    let passed = ALWAYS_LEFT_OUT.lines().map(str::to_owned);
    excluding("-e", passed.chain(ways.iter().map(|way| only(way))))
}

/// Takes away the junctions made in `folder` since the newest step recorded of it, where there are more than git can be
/// told of: an undo takes them away as well, but could not even keep what is there now (security audit 2026-12-26).
fn make_way(root: &Path, folder: &Path) -> Result<(), String> {
    if !cfg!(windows) {
        return Ok(());
    }
    let Ok(folder) = folder.real() else {
        return Ok(());
    };
    let ways = junctions::below(&folder, &PASSED, usize::MAX)?;
    if junctions::specs(&ways).is_ok() && spared(&ways).is_ok() {
        return Ok(());
    }
    let newest = runs(root, &folder)
        .into_iter()
        .find_map(|record| Some((record.steps.last()?.turn, record.run)));
    if let Some((turn, run)) = newest {
        let list = aside::left_out(&store_of(root, &folder), &run, turn);
        spare_junctions(&folder, &list)?;
    }
    Ok(())
}

/// `lines` of an exclude list as the options `option` of a call of git.
fn excluding(option: &str, lines: impl Iterator<Item = String>) -> Result<Vec<String>, String> {
    junctions::on_a_line(lines.flat_map(|line| [option.to_owned(), line]).collect())
}

/// The line of an exclude list that names `path` of the folder and nothing else.
fn only(path: &str) -> String {
    let mut line = String::from("/");
    for c in path.chars() {
        if matches!(c, '*' | '?' | '[' | '\\' | '!' | '#' | ' ') {
            line.push('\\');
        }
        line.push(c);
    }
    line
}

/// The files a run's index holds, by their paths in the folder.
fn in_index(
    git_dir: &Path,
    work_tree: &Path,
    index: &Path,
) -> Result<std::collections::HashSet<PathBuf>, String> {
    let listed = git_with_index(git_dir, work_tree, index, &["ls-files", "-z", "--cached"])?;
    let files = listed.split('\0').filter(|file| !file.is_empty());
    Ok(files.map(PathBuf::from).collect())
}

/// Records the folder as it is now in a run of its own, before an undo puts it back (`before-undo-…`): what the
/// owner had since is not lost, `glut undo --run <it>` brings it back. Returns that run.
///
/// `beside`: the folders beside the working one the undo puts back too (T60c, [`beside_of`]), kept aside with it —
/// one that cannot be is left out, never in the way of the undo.
///
/// # Errors
///
/// Why no snapshot of the working folder could be taken.
pub fn keep_now(root: &Path, work_tree: &Path, beside: &[PathBuf]) -> Result<String, String> {
    let run = format!(
        "before-undo-{}",
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |since| since.as_millis())
    );
    make_way(root, work_tree)?;
    for folder in beside {
        // One that cannot be kept is left out.
        let _ = make_way(root, folder);
    }
    keep_as(root, work_tree, beside, &run)
}

/// The prefix of a run [`keep_as`] records for a rewind's cut-off branch whose files stayed (G1): the folder as the
/// branch left it, which an undo without a named run passes over — putting it back would change nothing.
pub const BRANCH_RUN: &str = "branch-";

/// [`keep_now`] under the name `run`, chosen by the caller (a rewind's branch names its run before it is taken).
///
/// # Errors
///
/// A name that is no run id, or why no snapshot of the working folder could be taken.
pub fn keep_as(
    root: &Path,
    work_tree: &Path,
    beside: &[PathBuf],
    run: &str,
) -> Result<String, String> {
    let run = checked_run(run)?.to_owned();
    let mut kept = Vec::new();
    for folder in beside {
        let taken = Snapshots::open(root, folder, &run).and_then(|mut snaps| {
            snaps.take(0)?;
            snaps.keep_present();
            Ok(snaps)
        });
        if let Ok(snaps) = taken {
            kept.push(snaps.work_tree().to_path_buf());
        }
    }
    let mut snaps = Snapshots::open(root, work_tree, &run)?;
    snaps.set_beside(kept);
    snaps.take(0)?;
    snaps.keep_present();
    Ok(run)
}

/// The files `run` holds of `work_tree` as it was before its first step, by their paths in it: what lies there beside
/// them was left out, and no undo brings it back.
///
/// # Errors
///
/// No such run, or a git failure.
pub fn recorded(
    root: &Path,
    work_tree: &Path,
    run: &str,
) -> Result<std::collections::HashSet<String>, String> {
    let run = checked_run(run)?;
    let work_tree = work_tree
        .real()
        .map_err(|err| format!("cannot use {}: {err}", work_tree.display()))?;
    let record = runs(root, &work_tree)
        .into_iter()
        .find(|record| record.run == run)
        .ok_or_else(|| format!("no snapshots of a run {run:?}"))?;
    let first = record.steps.first().ok_or("a run without a step")?;
    let commit = checked_commit(&first.commit)?;
    let listed = git(
        &store_of(root, &work_tree),
        &work_tree,
        &["ls-tree", "-r", "-z", "--name-only", "--full-tree", commit],
    )?;
    let files = listed.split('\0').filter(|file| !file.is_empty());
    Ok(files.map(str::to_owned).collect())
}

/// The folders beside `work_tree` that `run` recorded too (T60c); none for a run without.
pub fn beside_of(root: &Path, work_tree: &Path, run: &str) -> Vec<PathBuf> {
    runs(root, work_tree)
        .into_iter()
        .find(|record| record.run == run)
        .map(|record| record.beside)
        .unwrap_or_default()
}

/// The steps of `run` that changed no recorded file: the folder before each is the folder before the next step, in
/// the working folder and in every folder beside it the run recorded. A step is recorded before a change is tried,
/// so one refused (plan mode, the gate, a failed edit) or a command that wrote nothing leaves a step that changed
/// nothing. A run's last step is judged against the folder before the next run's first step, the newest run's
/// against the folder as it is now (recorded: blocking work, as [`diff`]); a change the owner made between two runs
/// counts as the earlier run's. Where a folder cannot be read — one beside that is gone, a record swept —, every step
/// counts as changed: the list then shows too much, never too little.
pub fn unchanged_steps(root: &Path, work_tree: &Path, run: &str) -> Vec<u32> {
    let Some((_, mut idle)) = idle_steps(root, work_tree, run) else {
        return Vec::new();
    };
    for folder in beside_of(root, work_tree, run) {
        let Some((taken, idle_there)) = idle_steps(root, &folder, run) else {
            return Vec::new();
        };
        // A folder whose first snapshot came later changed nothing before it.
        idle.retain(|turn| idle_there.contains(turn) || !taken.contains(turn));
    }
    idle
}

/// The turns of `run`'s steps in `folder`'s store, and those whose folder before them is the one after them: before
/// the next step, and for the last one before the next run's first step — or, for the newest run, the folder now.
fn idle_steps(root: &Path, folder: &Path, run: &str) -> Option<(Vec<u32>, Vec<u32>)> {
    let folder = folder.real().ok()?;
    // Newest first: the run before this one in the list is the one recorded after it.
    let all = runs(root, &folder);
    let at = all.iter().position(|record| record.run == run)?;
    let record = &all[at];
    let turns: Vec<u32> = record.steps.iter().map(|step| step.turn).collect();
    let git_dir = store_of(root, &folder);
    let after = match at.checked_sub(1).and_then(|newer| all[newer].steps.first()) {
        Some(next) => format!("{}^{{tree}}", checked_commit(&next.commit).ok()?),
        None => {
            let _locked = lock(&git_dir).ok()?;
            tree_now(&git_dir, &folder, run).ok()?
        }
    };
    let mut trees: Vec<String> = record
        .steps
        .iter()
        .map(|step| checked_commit(&step.commit).map(|commit| format!("{commit}^{{tree}}")))
        .collect::<Result<_, _>>()
        .ok()?;
    trees.push(after);
    let mut args = vec!["rev-parse"];
    args.extend(trees.iter().map(String::as_str));
    let answer = git(&git_dir, &folder, &args).ok()?;
    let trees: Vec<&str> = answer.lines().collect();
    if trees.len() != turns.len() + 1 {
        return None;
    }
    let idle = turns
        .iter()
        .zip(trees.windows(2))
        .filter(|(turn, pair)| pair[0] == pair[1] && !aside::holds(&git_dir, run, **turn))
        .map(|(turn, _)| *turn)
        .collect();
    Some((turns, idle))
}

/// [`restore`] of `work_tree` and of every folder beside it the run recorded (T60c): each put back as it was before
/// the step — a folder whose first snapshot came later, as before that one (nothing in it changed before). Returns
/// the working folder's commit and each folder beside it that could not be put back, with why: the working folder
/// is back all the same.
///
/// # Errors
///
/// The working folder's [`restore`] failing.
pub fn restore_all(
    root: &Path,
    work_tree: &Path,
    run: &str,
    step: Option<u32>,
) -> Result<(String, Vec<String>), String> {
    let (commit, mut failed) = restored(root, work_tree, run, step)?;
    for folder in beside_of(root, work_tree, run) {
        if !folder.is_dir() {
            failed.push(format!("{}: the folder is gone", folder.display()));
            continue;
        }
        let later = runs(root, &folder)
            .into_iter()
            .find(|record| record.run == run)
            .and_then(|record| {
                record
                    .steps
                    .iter()
                    .find(|taken| step.is_none_or(|step| taken.turn >= step))
                    .map(|taken| taken.turn)
            });
        let Some(turn) = later else {
            continue;
        };
        match restored(root, &folder, run, Some(turn)) {
            Ok((_, missed)) => failed.extend(missed),
            Err(reason) => failed.push(format!("{}: {reason}", folder.display())),
        }
    }
    Ok((commit, failed))
}

/// The most of a step's change [`diff`] gives: a large change is cut, and says so.
pub const MAX_DIFF_BYTES: usize = 256 * 1024;

/// What step `step` of `run` changed in `work_tree`: from the folder before it to the folder before the next step —
/// or, for the run's last step, to the folder as it is now. A unified diff of the recorded files, cut at
/// [`MAX_DIFF_BYTES`]; empty when nothing recorded changed.
///
/// # Errors
///
/// No such run or step, a malformed record, or a git failure.
pub fn diff(root: &Path, work_tree: &Path, run: &str, step: u32) -> Result<String, String> {
    changed(root, work_tree, run, Some(step), true)
}

/// What changed in `work_tree` since before step `step` of `run` — since before the run without one — to the folder
/// as it is now: the change of a turn and of everything after it (the review, TUI T17). A unified diff as [`diff`]'s.
///
/// # Errors
///
/// No such run or step, a malformed record, or a git failure.
pub fn diff_to_now(
    root: &Path,
    work_tree: &Path,
    run: &str,
    step: Option<u32>,
) -> Result<String, String> {
    changed(root, work_tree, run, step, false)
}

/// The tree of `work_tree` as it is now, recorded into a throwaway index, so a file made since counts as a snapshot
/// would count it (the store's exclude list as the snapshots left it), and the run's own index stays as it was. The
/// caller holds the store's lock.
fn tree_now(git_dir: &Path, work_tree: &Path, run: &str) -> Result<String, String> {
    let scratch = git_dir.join(format!("index-diff-{run}-{}", std::process::id()));
    let index = git_dir.join(format!("index-{run}"));
    if std::fs::copy(&index, &scratch).is_ok() {
        // Git trusts an entry whose size and mtime match unless the file is as new as the index itself ("racy git"):
        // a copy dated now would hide a same-size edit made in the snapshot's second, so the copy keeps the
        // index's own time. Unset, git reads every file again — slower, never wrong.
        let _ = std::fs::metadata(&index)
            .and_then(|meta| meta.modified())
            .and_then(|time| {
                std::fs::File::options()
                    .write(true)
                    .open(&scratch)?
                    .set_modified(time)
            });
    }
    let left_out = scratch.with_extension("left-out");
    let written = || {
        forget_repositories(git_dir, work_tree, &scratch)?;
        // One made since the last snapshot is not in the store's own list.
        let ways = junctions_in(work_tree)?;
        std::fs::write(&left_out, lines_of(&ways)).map_err(|err| err.to_string())?;
        let left_out = format!("core.excludesFile={}", left_out.display());
        add_all(git_dir, work_tree, &scratch, &ways, &["-c", &left_out])?;
        git_with_index(git_dir, work_tree, &scratch, &["write-tree"])
    };
    let tree = written();
    for file in [&scratch, &left_out] {
        let _ = std::fs::remove_file(file);
    }
    let tree = tree?.trim().to_owned();
    Ok(checked_commit(&tree)?.to_owned())
}

/// The junctions in `work_tree`, but for those in the folders no snapshot holds.
fn junctions_in(work_tree: &Path) -> Result<Vec<String>, String> {
    junctions::below(work_tree, &PASSED, crate::sandbox::scan::MAX_ENTRIES)
}

/// The lines of an exclude list that name the junctions `ways`.
fn lines_of(ways: &[String]) -> String {
    ways.iter().map(|way| only(way) + "\n").collect()
}

/// Records the folder in `index`, but for what lies behind the junctions `ways`; `with` stands before git's `add`.
fn add_all(
    git_dir: &Path,
    work_tree: &Path,
    index: &Path,
    ways: &[String],
    with: &[&str],
) -> Result<(), String> {
    let ignores = [with, &junctions::IGNORED].concat();
    let ignores = git_command(git_dir, work_tree, Some(index), &ignores);
    let out = junctions::kept_out(ways, ignores, GIT_LIMIT)?;
    if !ways.is_empty() {
        // Recorded of a folder that stood there, and ignored by now: git would look at each through the junction.
        forget_what_lies_elsewhere(git_dir, work_tree, index)?;
    }
    let mut args = [with, &["add", "--all"]].concat();
    if !out.is_empty() {
        args.extend(["--", "."]);
        args.extend(out.iter().map(String::as_str));
    }
    git_with_index(git_dir, work_tree, index, &args)?;
    forget_what_lies_elsewhere(git_dir, work_tree, index)
}

/// Takes out of `index` what lies behind a junction: recorded of a folder before a command put one in its place, or of
/// one in a folder no snapshot holds where a `.gitignore` says otherwise.
fn forget_what_lies_elsewhere(
    git_dir: &Path,
    work_tree: &Path,
    index: &Path,
) -> Result<(), String> {
    if !cfg!(windows) {
        return Ok(());
    }
    let listed = git_with_index(git_dir, work_tree, index, &["ls-files", "-z", "--cached"])?;
    for way in junctions::on_the_way(work_tree, listed.split('\0')) {
        let way = format!(":(top,literal){way}");
        let forget = ["rm", "-r", "--cached", "--force", "--quiet", "--", &way];
        git_with_index(git_dir, work_tree, index, &forget)?;
    }
    Ok(())
}

/// Takes every repository out of `index`: where it names one, `git add` starts `git status` in it, which runs what that
/// one's own `config` names, outside the sandbox — and a command may have put it there between the look at the folder
/// and the step's record, or under a name the exclude list cannot hold (security audit 2026-12-25). One named anew runs
/// nothing.
fn forget_repositories(git_dir: &Path, work_tree: &Path, index: &Path) -> Result<(), String> {
    let listed = git_with_index(git_dir, work_tree, index, &["ls-files", "--stage", "-z"])?;
    for path in named_repositories(&listed) {
        if path.contains(char::REPLACEMENT_CHARACTER) {
            // Its name is no text, so none that git would find again: the index is begun anew, which is slower and
            // never wrong.
            return std::fs::remove_file(index).map_err(|err| err.to_string());
        }
        let forget = ["update-index", "--force-remove", "--", path];
        git_with_index(git_dir, work_tree, index, &forget)?;
    }
    Ok(())
}

/// The record of `run`, with `work_tree` as its store knows it.
fn record_of(root: &Path, work_tree: &Path, run: &str) -> Result<(PathBuf, Record), String> {
    let work_tree = work_tree
        .real()
        .map_err(|err| format!("cannot use {}: {err}", work_tree.display()))?;
    let record = runs(root, &work_tree)
        .into_iter()
        .find(|record| record.run == run)
        .ok_or_else(|| format!("no snapshots of a run {run:?} for {}", work_tree.display()))?;
    Ok((work_tree, record))
}

/// What the file at `path` holds, as one name: the same name, the same bytes. `None`: it cannot be read.
pub fn holds(path: &Path) -> Option<String> {
    use std::io::Read as _;
    let mut file = std::fs::File::open(path).ok()?;
    let mut hash = Sha256::new();
    let mut part = [0; 16 * 1024];
    loop {
        match file.read(&mut part).ok()? {
            0 => return Some(format!("{:x}", hash.finalize())),
            read => hash.update(&part[..read]),
        }
    }
}

/// How a folder differs from what it was before a run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Since {
    /// What it holds now, as one name: the same name, the same files.
    pub tree: String,
    /// The files that were there and are changed or gone, by their paths in the folder, and those that are new.
    pub changed: Vec<String>,
    pub added: Vec<String>,
}

/// How `work_tree` stands now against what it was before `run`.
///
/// # Errors
///
/// No such run, a malformed record, or a git failure.
pub fn since(root: &Path, work_tree: &Path, run: &str) -> Result<Since, String> {
    let run = checked_run(run)?;
    let (work_tree, record) = record_of(root, work_tree, run)?;
    let first = record.steps.first().ok_or("a run without a step")?;
    let from = checked_commit(&first.commit)?;
    let git_dir = store_of(root, &work_tree);
    let _locked = lock(&git_dir)?;
    let tree = tree_now(&git_dir, &work_tree, run)?;
    let named = |filter: &str| {
        let args = [
            "diff",
            "--no-ext-diff",
            "--no-renames",
            "--name-only",
            "-z",
            filter,
            from,
            tree.as_str(),
            "--",
        ];
        let listed = git(&git_dir, &work_tree, &args)?;
        let files = listed.split('\0').filter(|path| !path.is_empty());
        Ok::<_, String>(files.map(str::to_owned).collect())
    };
    Ok(Since {
        changed: named("--diff-filter=a")?,
        added: named("--diff-filter=A")?,
        tree,
    })
}

/// The change from before `run` to `tree`, as [`since`] named it: what stood there then, whatever a command has done to
/// the folder meanwhile. `None`: too large to be told whole.
///
/// # Errors
///
/// No such run, a malformed record or name, or a git failure.
pub fn diff_to(
    root: &Path,
    work_tree: &Path,
    run: &str,
    tree: &str,
) -> Result<Option<String>, String> {
    let run = checked_run(run)?;
    let (work_tree, record) = record_of(root, work_tree, run)?;
    let first = record.steps.first().ok_or("a run without a step")?;
    let (from, to) = (checked_commit(&first.commit)?, checked_commit(tree)?);
    let git_dir = store_of(root, &work_tree);
    let _locked = lock(&git_dir)?;
    let text = between(&git_dir, &work_tree, from, to)?;
    Ok((text.len() <= MAX_DIFF_BYTES).then_some(text))
}

/// The change from `from` to `to`, two names in the store.
fn between(git_dir: &Path, work_tree: &Path, from: &str, to: &str) -> Result<String, String> {
    let args = [
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-renames",
        from,
        to,
        "--",
    ];
    git(git_dir, work_tree, &args)
}

/// The change from before step `step` (the run's first without one) to the next step's snapshot when `to_next` and
/// there is one, else to the folder now.
fn changed(
    root: &Path,
    work_tree: &Path,
    run: &str,
    step: Option<u32>,
    to_next: bool,
) -> Result<String, String> {
    let run = checked_run(run)?;
    let (work_tree, record) = record_of(root, work_tree, run)?;
    let at = match step {
        Some(step) => record
            .steps
            .iter()
            .position(|s| s.turn == step)
            .ok_or_else(|| format!("run {run} has no snapshot before step {step}"))?,
        None if record.steps.is_empty() => return Err(format!("run {run} has no snapshot")),
        None => 0,
    };
    let from = checked_commit(&record.steps[at].commit)?.to_owned();
    let to = match record.steps.get(at + 1).filter(|_| to_next) {
        Some(next) => Some(checked_commit(&next.commit)?.to_owned()),
        None => None,
    };
    let git_dir = store_of(root, &work_tree);
    let _locked = lock(&git_dir)?;
    let to = match to {
        Some(to) => to,
        None => tree_now(&git_dir, &work_tree, run)?,
    };
    let mut text = between(&git_dir, &work_tree, &from, &to)?;
    if text.len() > MAX_DIFF_BYTES {
        let mut cut = MAX_DIFF_BYTES;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        let left = text.len() - cut;
        text.truncate(cut);
        text.push_str(&format!("\n… {left} more bytes of the change left out\n"));
    }
    Ok(text)
}

/// Removes the records older than the owner's term (`~/.glut/clean.json` beside `root`, [`KEEP`] without one) from
/// every store under `root`, and a store none of whose runs is left; each store at most once a day, as a run starts.
/// Best effort: a store that cannot be swept is left as it is.
pub fn sweep(root: &Path) {
    let days = match root
        .parent()
        .filter(|dir| dir.is_absolute())
        .map(crate::clean::Keep::load_in)
    {
        Some(Ok(keep)) => crate::clean::span(keep.snapshots),
        // Terms the owner wrote that cannot be read: nothing is removed by others.
        Some(Err(_)) => return,
        None => KEEP,
    };
    sweep_stores(root, days, false, true);
}

/// `glut clean`'s pass over the stores under `root` (T82): every store, swept or not today, its records older than
/// `keep` gone — and the whole store when none is left, its folder there or not (a folder renamed for a while finds
/// its snapshots until then). `dry` only counts: what a store kept goes is known only once git collected it, so a
/// dry run counts the whole stores alone.
pub fn clean(root: &Path, keep: Duration, dry: bool) -> crate::clean::Tally {
    let mut tally = sweep_stores(root, keep, dry, false);
    tally.keep = Some(crate::clean::term(
        u32::try_from(keep.as_secs() / (24 * 60 * 60)).unwrap_or(u32::MAX),
    ));
    tally
}

fn sweep_stores(root: &Path, keep: Duration, dry: bool, daily: bool) -> crate::clean::Tally {
    let now = SystemTime::now();
    let age = |path: &Path| {
        std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .map(|modified| now.duration_since(modified).unwrap_or_default())
            .unwrap_or_default()
    };
    let mut tally = crate::clean::Tally::new("snapshots", None);
    for store in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let git_dir = store.path();
        if !store.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let marker = git_dir.join("swept");
        if daily && marker.exists() && age(&marker) <= GC_EVERY {
            continue;
        }
        // A run's own sweep needs no sizes: walking every store at each run's first snapshot would cost seconds.
        let size = if daily {
            0
        } else {
            crate::clean::size_of(&git_dir)
        };
        tally.bytes += size;
        tally.count += 1;
        // A wet pass decides under the store's lock: a run opening it touches `folder` under the same lock.
        let _locked = if dry {
            None
        } else {
            match lock(&git_dir) {
                Ok(locked) => Some(locked),
                Err(_) => continue,
            }
        };
        let folder = std::fs::read_to_string(git_dir.join("folder")).ok();
        let records: Vec<PathBuf> = match std::fs::read_dir(git_dir.join("runs")) {
            Ok(entries) => entries.flatten().map(|record| record.path()).collect(),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            // Runs that cannot be listed may be young: the store stays.
            Err(_) => continue,
        };
        let expired: Vec<&PathBuf> = records.iter().filter(|record| age(record) > keep).collect();
        // Every run expired, and no run opened the store within the term (it touches `folder`); a store an open
        // left without its `folder` counts from its own last change.
        let made = match &folder {
            Some(_) => git_dir.join("folder"),
            None => git_dir.clone(),
        };
        let spent = expired.len() == records.len() && age(&made) > keep;
        if spent {
            // Under the lock no snapshot is being taken; a run that opens the store after this makes it anew.
            if dry || std::fs::remove_dir_all(&git_dir).is_ok() {
                tally.freeable_bytes += size;
                tally.freeable_count += 1;
            }
            continue;
        }
        let Some(folder) = folder else {
            continue;
        };
        if dry {
            continue;
        }
        let folder = Path::new(&folder);
        for record in &expired {
            let run = record
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_owned);
            if let Some(run) = run.filter(|run| checked_run(run).is_ok()) {
                let _ = git(
                    &git_dir,
                    folder,
                    &["update-ref", "-d", &format!("refs/glut/{run}")],
                );
                let _ = std::fs::remove_file(git_dir.join(format!("index-{run}")));
                let _ = std::fs::remove_dir_all(aside::of_run(&git_dir, &run));
            }
            let _ = std::fs::remove_file(record);
        }
        aside::sweep(&git_dir, keep);
        // Objects only an expired run's ref held are unreachable now; the lock keeps a running snapshot out.
        let _ = git(&git_dir, folder, &["gc", "--quiet", "--prune=now"]);
        let _ = std::fs::write(&marker, b"");
        if !daily {
            tally.freeable_bytes += size.saturating_sub(crate::clean::size_of(&git_dir));
        }
    }
    tally
}

/// Marks a store as in use as a run opens it (T82): under its lock its `folder` file is touched, so a sweep that
/// decides under the same lock sees it young and keeps the store. False when the store went meanwhile.
fn mark_in_use(git_dir: &Path) -> bool {
    let Ok(_locked) = lock(git_dir) else {
        return false;
    };
    git_dir.join("HEAD").exists()
        && File::options()
            .write(true)
            .open(git_dir.join("folder"))
            .and_then(|file| file.set_modified(SystemTime::now()))
            .is_ok()
}

/// Whether `folder` is build output or a cache, or lies in one (T82): a folder marked by a `CACHEDIR.TAG` (Cargo's
/// `target/`, many tools' caches), one below `node_modules/`, or below the `target/` of a Cargo project. Its files
/// are rebuilt, not written — once Glut ran in `target/release` and its store held 321 MB of builds.
fn is_cache(folder: &Path) -> bool {
    folder.ancestors().any(|dir| {
        is_tagged_cache(dir)
            || dir.file_name().is_some_and(|name| name == "node_modules")
            || (dir.file_name().is_some_and(|name| name == "target")
                && dir
                    .parent()
                    .is_some_and(|parent| parent.join("Cargo.toml").is_file()))
    })
}

/// The start every `CACHEDIR.TAG` has (the Cache Directory Tagging Specification): an empty file of that name is no
/// tag — a project shipping one, or a model writing one, would otherwise switch its undo off.
const CACHEDIR_SIGNATURE: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";

/// Whether `dir` holds a `CACHEDIR.TAG` that starts with its signature.
fn tagged(dir: &Path) -> bool {
    use std::io::Read as _;
    let mut start = [0u8; CACHEDIR_SIGNATURE.len()];
    crate::providers::open_no_follow(&dir.join("CACHEDIR.TAG"))
        .and_then(|mut file| file.read_exact(&mut start))
        .is_ok_and(|()| start == CACHEDIR_SIGNATURE)
}

/// Whether `dir` is a cache by its tag, not a project that ships one.
pub(crate) fn is_tagged_cache(dir: &Path) -> bool {
    tagged(dir) && !is_project(dir)
}

/// Whether `dir` is a project's own folder, whose tag never counts: build output carries none of these.
fn is_project(dir: &Path) -> bool {
    [
        ".git",
        "Cargo.toml",
        "package.json",
        "pyproject.toml",
        "go.mod",
    ]
    .iter()
    .any(|marker| dir.join(marker).look().is_some())
}

/// A folder only the owner can enter: the snapshots hold the folder's files, untracked secrets included.
fn make_private_dir(dir: &Path) -> Result<(), String> {
    crate::own::make_dir_closed(dir).map_err(|err| format!("cannot make {}: {err}", dir.display()))
}

/// The store's lock, held while a snapshot, a restore or a sweep works on it.
fn lock(git_dir: &Path) -> Result<File, String> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(git_dir.join("lock"))
        .map_err(|err| format!("cannot lock the snapshot store: {err}"))?;
    crate::lock::wait_for(&file).map_err(|err| format!("cannot lock the snapshot store: {err}"))?;
    Ok(file)
}

/// Makes the shadow store: a bare repository, used with a work tree only after (`git init` takes no `--work-tree`).
fn init(git_dir: &Path) -> Result<(), String> {
    let mut command = isolated(git_dir);
    command.args(["init", "--quiet", "--bare"]).arg(git_dir);
    run_limited(command, "init").map(drop)
}

/// Git for work in `folder`, never one a command put there, with a cleared environment — where programs and the user's
/// folders are, and nothing that points it at the owner's config.
fn isolated(folder: &Path) -> Command {
    let mut command = crate::programs::own("git", folder);
    crate::ambient::clear(&mut command);
    command.env("PATH", crate::programs::path(folder));
    command
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", crate::own::nowhere())
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn git(git_dir: &Path, work_tree: &Path, args: &[&str]) -> Result<String, String> {
    run_limited(
        git_command(git_dir, work_tree, None, args),
        args.first().unwrap_or(&""),
    )
}

/// The repositories the index of the one `folder` lies in names inside `folder`, by their paths from there: git looks
/// into each of them that is there. Reading an index looks into none. Empty where `folder` lies in no repository, or in
/// one without files.
///
/// # Errors
///
/// Git's own words: there is none, or the index cannot be read.
pub(crate) fn repositories_named_in(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let listed = match run_limited_bytes(
        beside_the_store(folder, &["ls-files", "--stage", "-z"]),
        "ls-files",
    ) {
        Err(err) if NO_INDEX.iter().any(|said| err.contains(said)) => return Ok(Vec::new()),
        listed => listed?,
    };
    // `160000 <id> <stage>`, a tab, the path.
    let entries = listed.split(|byte| *byte == 0);
    entries
        .filter(|entry| entry.starts_with(b"160000 "))
        .filter_map(|entry| {
            let tab = entry.iter().position(|byte| *byte == b'\t')?;
            let named = crate::own::path_of(entry[tab + 1..].to_vec());
            Some(named.ok_or_else(|| "it names a repository by no readable path".to_owned()))
        })
        .collect()
}

/// Takes the repository at `path` (as [`repositories_named_in`] gives it) out of the index again, looking into none.
///
/// # Errors
///
/// Git's own words: another git at work holds the index, say, and went on holding it.
pub(crate) fn unname_repository(folder: &Path, path: &Path) -> Result<(), String> {
    let mut tries = 5;
    loop {
        let mut command = beside_the_store(folder, &["update-index", "--force-remove", "--"]);
        command.arg(path);
        tries -= 1;
        match run_limited_bytes(command, "update-index") {
            Ok(_) => return Ok(()),
            Err(err) if tries == 0 => return Err(err),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// What git says where no index is: nothing for it to look into either.
const NO_INDEX: [&str; 2] = ["not a git repository", "must be run in a work tree"];

/// Git on the owner's own repository around `folder`, without the owner's config and with nothing of the repository's
/// started: so whose the folder is matters nothing here, as it need not to the owner's git (`safe.directory`).
fn beside_the_store(folder: &Path, args: &[&str]) -> Command {
    let nowhere = crate::own::nowhere();
    let mut command = isolated(folder);
    command
        .arg("-C")
        .arg(folder)
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            &format!("core.hooksPath={nowhere}"),
            "-c",
            "safe.directory=*",
        ])
        .args(args);
    command
}

/// The paths of the repositories among what `git ls-files --stage -z` said.
fn named_repositories(listed: &str) -> impl Iterator<Item = &str> {
    listed.split('\0').filter_map(|entry| {
        let (mode, rest) = entry.split_once(' ')?;
        let (_, path) = rest.split_once('\t')?;
        (mode == "160000").then_some(path)
    })
}

fn git_with_index(
    git_dir: &Path,
    work_tree: &Path,
    index: &Path,
    args: &[&str],
) -> Result<String, String> {
    run_limited(
        git_command(git_dir, work_tree, Some(index), args),
        args.first().unwrap_or(&""),
    )
}

/// Git on the shadow store, cut off from the owner's own setup; with `index`, the run's own index file.
fn git_command(git_dir: &Path, work_tree: &Path, index: Option<&Path>, args: &[&str]) -> Command {
    let nowhere = crate::own::nowhere();
    let mut command = isolated(work_tree);
    // From its top: standing in a folder below, where Glut may have been started, git lists and restores only that.
    if work_tree.is_dir() {
        command.arg("-C").arg(work_tree);
    }
    command
        .arg("--git-dir")
        .arg(git_dir)
        .arg("--work-tree")
        .arg(work_tree)
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            &format!("core.hooksPath={nowhere}"),
            "-c",
            &format!("core.attributesFile={nowhere}"),
            "-c",
            &format!("core.excludesFile={nowhere}"),
            "-c",
            "commit.gpgsign=false",
            "-c",
            "user.name=glut",
            "-c",
            "user.email=glut@localhost",
            "-c",
            "core.autocrlf=false",
            // A diff names a file as it is, not in C quotes: the review (TUI T17) finds it by that name.
            "-c",
            "core.quotePath=false",
        ])
        .args(args);
    if let Some(index) = index {
        command.env("GIT_INDEX_FILE", index);
    }
    command
}

/// [`run_limited_bytes`]'s answer as text: a file name that is no UTF-8 must not cost the rest of it.
fn run_limited(command: Command, what: &str) -> Result<String, String> {
    run_limited_bytes(command, what).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// Runs `command` within [`GIT_LIMIT`], its output read on threads so a large answer never blocks it.
fn run_limited_bytes(mut command: Command, what: &str) -> Result<Vec<u8>, String> {
    let mut child = command
        .spawn()
        .map_err(|err| format!("could not run git: {err}"))?;
    let read = |pipe: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            bytes
        })
    };
    let out = read(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
    );
    let err = read(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
    );
    let deadline = Instant::now() + GIT_LIMIT;
    // Most calls are done in a few milliseconds.
    let mut pause = Duration::from_millis(1);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(20));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "git {what} took longer than {} s",
                    GIT_LIMIT.as_secs()
                ));
            }
            Err(e) => return Err(format!("git {what}: {e}")),
        }
    };
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    let stderr = String::from_utf8_lossy(&stderr);
    if status.success() {
        Ok(stdout)
    } else {
        Err(format!("git {what} failed: {}", stderr.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(label: &str) -> PathBuf {
        // A count, not the clock: macOS's clock ticks in microseconds, and two tests started in one tick shared a
        // folder.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "glut-snap-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        crate::own::goes_with_the_test(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.real().unwrap()
    }

    #[test]
    fn a_steps_change_reads_as_a_diff_to_the_next_step_or_to_now() {
        let (root, folder) = (temp("root"), temp("folder"));
        std::fs::write(folder.join("a.txt"), "one\n").unwrap();
        let mut snaps = Snapshots::open(&root, &folder, "run1").unwrap();
        snaps.take(1).unwrap().unwrap();
        std::fs::write(folder.join("a.txt"), "two\n").unwrap();
        snaps.take(2).unwrap().unwrap();
        std::fs::write(folder.join("a.txt"), "three\n").unwrap();
        std::fs::write(folder.join("made-since.txt"), "new\n").unwrap();
        let first = diff(&root, &folder, "run1", 1).unwrap();
        assert!(first.contains("-one") && first.contains("+two"), "{first}");
        let last = diff(&root, &folder, "run1", 2).unwrap();
        assert!(last.contains("-two") && last.contains("+three"), "{last}");
        let whole = diff_to_now(&root, &folder, "run1", None).unwrap();
        assert!(
            whole.contains("-one") && whole.contains("+three") && !whole.contains("two"),
            "from before the run to now, the steps between left out: {whole}"
        );
        std::fs::write(folder.join("ä b.txt"), "x\n").unwrap();
        let named = diff_to_now(&root, &folder, "run1", Some(2)).unwrap();
        assert!(named.contains("+++ b/ä b.txt"), "a name as it is: {named}");
        std::fs::remove_file(folder.join("ä b.txt")).unwrap();
        assert!(
            last.contains("made-since.txt"),
            "a file made since is part of the change: {last}"
        );
        let kept = keep_now(&root, &folder, &[]).unwrap();
        restore(&root, &folder, "run1", None).unwrap();
        assert_eq!(
            std::fs::read_to_string(folder.join("a.txt")).unwrap(),
            "one\n"
        );
        restore(&root, &folder, &kept, None).unwrap();
        assert_eq!(
            std::fs::read_to_string(folder.join("a.txt")).unwrap(),
            "three\n",
            "what was there before the undo comes back"
        );
        assert!(diff(&root, &folder, "run1", 9).is_err());
        assert!(
            diff(&root, &folder, "--output=x", 1).is_err(),
            "no run id is an option"
        );
    }

    #[test]
    fn what_changed_since_a_run_is_named_and_a_folder_put_back_stands_as_before() {
        let (root, folder) = (temp("root"), temp("folder"));
        for (name, text) in [("a.txt", "one"), ("b.txt", "two"), ("c.txt", "three")] {
            std::fs::write(folder.join(name), text).unwrap();
        }
        let run = keep_as(&root, &folder, &[], "branch-goal-1").unwrap();
        let before = since(&root, &folder, &run).unwrap();
        assert!(before.changed.is_empty() && before.added.is_empty());
        std::fs::write(folder.join("a.txt"), "ONE").unwrap();
        std::fs::remove_file(folder.join("b.txt")).unwrap();
        std::fs::create_dir(folder.join("ä")).unwrap();
        std::fs::write(folder.join("ä/new.txt"), "x").unwrap();
        let now = since(&root, &folder, &run).unwrap();
        assert_eq!(now.changed, ["a.txt", "b.txt"]);
        assert_eq!(now.added, ["ä/new.txt"]);
        assert_ne!(now.tree, before.tree);
        std::fs::write(folder.join("a.txt"), "one").unwrap();
        // Put back since: what stood there then is still told.
        let diff = diff_to(&root, &folder, &run, &now.tree).unwrap().unwrap();
        assert!(diff.contains("-one") && diff.contains("+ONE"), "{diff}");
        let none = diff_to(&root, &folder, &run, &before.tree).unwrap();
        assert_eq!(none.as_deref(), Some(""));
        assert!(diff_to(&root, &folder, &run, "--output=x").is_err());
        std::fs::write(folder.join("b.txt"), "two").unwrap();
        std::fs::remove_dir_all(folder.join("ä")).unwrap();
        assert_eq!(since(&root, &folder, &run).unwrap(), before);
        assert!(since(&root, &folder, "branch-goal-2").is_err());
    }

    #[test]
    fn a_branch_run_keeps_its_name_and_an_undo_passes_over_it() {
        let (root, folder) = (temp("root"), temp("folder"));
        std::fs::write(folder.join("a.txt"), "one\n").unwrap();
        Snapshots::open(&root, &folder, "run1")
            .unwrap()
            .take(1)
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let branch = format!("{BRANCH_RUN}20261107-1");
        assert_eq!(keep_as(&root, &folder, &[], &branch).unwrap(), branch);
        let all = runs(&root, &folder);
        assert_eq!(all[0].run, branch, "the newest");
        assert_eq!(
            newest_to_undo(&all).map(|record| record.run.as_str()),
            Some("run1")
        );
        assert!(
            keep_as(&root, &folder, &[], "--output=x").is_err(),
            "no option for a name"
        );
    }

    #[test]
    fn an_edit_of_the_same_size_in_the_snapshots_own_second_is_still_seen() {
        let (root, folder) = (temp("root"), temp("folder"));
        std::fs::write(folder.join("a.txt"), "one\ntwo\n").unwrap();
        Snapshots::open(&root, &folder, "run1")
            .unwrap()
            .take(1)
            .unwrap();
        // Same size, and most likely the same second as the snapshot: only git's racy check tells it changed.
        std::fs::write(folder.join("a.txt"), "one\nTWO\n").unwrap();
        let now = diff_to_now(&root, &folder, "run1", None).unwrap();
        assert!(now.contains("+TWO"), "{now}");
    }

    #[test]
    fn a_step_that_changed_nothing_is_told_apart_the_last_by_the_folder_now() {
        let (root, folder) = (temp("root"), temp("folder"));
        std::fs::write(folder.join("a.txt"), "one\n").unwrap();
        let mut snaps = Snapshots::open(&root, &folder, "run1").unwrap();
        snaps.take(1).unwrap();
        // Step 1's change was refused: the folder before step 2 is the folder before step 1.
        snaps.take(2).unwrap();
        std::fs::write(folder.join("a.txt"), "two\n").unwrap();
        snaps.take(3).unwrap();
        assert_eq!(
            unchanged_steps(&root, &folder, "run1"),
            [1, 3],
            "the last step, a command that wrote nothing, changed nothing up to now"
        );
        std::fs::write(folder.join("a.txt"), "three\n").unwrap();
        assert_eq!(unchanged_steps(&root, &folder, "run1"), [1]);
        assert!(unchanged_steps(&root, &folder, "no-such-run").is_empty());

        // A later run: run1's last step is judged against the folder before it, not against what it changed.
        std::thread::sleep(std::time::Duration::from_millis(20));
        let mut later = Snapshots::open(&root, &folder, "run3").unwrap();
        later.take(1).unwrap();
        std::fs::write(folder.join("a.txt"), "four\n").unwrap();
        assert_eq!(unchanged_steps(&root, &folder, "run1"), [1]);
        assert!(unchanged_steps(&root, &folder, "run3").is_empty());
        std::fs::write(folder.join("a.txt"), "three\n").unwrap();
        assert_eq!(
            unchanged_steps(&root, &folder, "run3"),
            [1],
            "back as it was before run3: its step changed nothing"
        );
        assert_eq!(
            unchanged_steps(&root, &folder, "run1"),
            [1],
            "run1's last step still changed a.txt"
        );

        let beside = temp("beside");
        std::fs::write(beside.join("b.txt"), "one\n").unwrap();
        let mut there = Snapshots::open(&root, &folder, "run2").unwrap();
        let mut beside_snaps = Snapshots::open(&root, &beside, "run2").unwrap();
        there.set_beside(vec![beside.clone()]);
        for turn in [1, 2] {
            beside_snaps.take(turn).unwrap();
            there.take(turn).unwrap();
            std::fs::write(beside.join("b.txt"), format!("after {turn}\n")).unwrap();
        }
        assert!(
            unchanged_steps(&root, &folder, "run2").is_empty(),
            "step 1 changed the folder beside: it counts"
        );
    }

    #[test]
    fn undo_puts_the_folder_back_before_the_run_or_a_step_and_leaves_its_own_git_alone() {
        let (root, folder) = (temp("root"), temp("folder"));
        std::fs::write(folder.join("a.txt"), "one").unwrap();
        std::fs::write(folder.join(".gitignore"), "ignored.log\n").unwrap();
        std::fs::write(folder.join("ignored.log"), "keep").unwrap();
        std::fs::create_dir_all(folder.join("target")).unwrap();
        std::fs::write(folder.join("target/out"), "build").unwrap();
        std::fs::write(
            folder.join("big.bin"),
            vec![0u8; (MAX_FILE_BYTES + 1) as usize],
        )
        .unwrap();

        let mut snaps = Snapshots::open(&root, &folder, "run1").unwrap();
        assert!(snaps.take(1).unwrap().is_some());
        assert!(snaps.take(1).unwrap().is_none(), "once per turn");
        std::fs::write(folder.join("a.txt"), "two").unwrap();
        std::fs::write(folder.join("new.txt"), "added").unwrap();
        snaps.take(2).unwrap().unwrap();
        std::fs::write(folder.join("a.txt"), "three").unwrap();
        // Another run on the same folder keeps its own chain and index.
        let mut other = Snapshots::open(&root, &folder, "run2").unwrap();
        other.take(1).unwrap().unwrap();

        // Before step 2: a.txt "two", new.txt there.
        restore(&root, &folder, "run1", Some(2)).unwrap();
        assert_eq!(
            std::fs::read_to_string(folder.join("a.txt")).unwrap(),
            "two"
        );
        assert!(folder.join("new.txt").exists());
        // Before the run: a.txt "one", new.txt gone; what is left out — ignored, build output, a large file — stays.
        restore(&root, &folder, "run1", None).unwrap();
        assert_eq!(
            std::fs::read_to_string(folder.join("a.txt")).unwrap(),
            "one"
        );
        assert!(!folder.join("new.txt").exists());
        assert_eq!(
            std::fs::read_to_string(folder.join("ignored.log")).unwrap(),
            "keep"
        );
        assert_eq!(
            std::fs::read_to_string(folder.join("target/out")).unwrap(),
            "build"
        );
        assert!(folder.join("big.bin").exists());
        assert!(
            !folder.join(".git").exists(),
            "nothing is written into the folder"
        );

        assert_eq!(runs(&root, &folder).len(), 2);
        assert!(restore(&root, &folder, "nope", None).is_err());
        assert!(restore(&root, &folder, "run1", Some(9)).is_err());
        assert!(restore(&root, &folder, "../x", None).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(store_of(&root, &folder))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        sweep(&root);
        assert_eq!(
            runs(&root, &folder).len(),
            2,
            "fresh records outlive the sweep"
        );
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn deep_large_files_and_nested_repositories_are_left_out_on_the_first_snapshot() {
        let (root, folder) = (temp("root-deep"), temp("folder-deep"));
        std::fs::create_dir_all(folder.join("a/b")).unwrap();
        std::fs::write(
            folder.join("a/b/big"),
            vec![0u8; (MAX_FILE_BYTES + 1) as usize],
        )
        .unwrap();
        std::fs::write(folder.join("a/b/small.txt"), "s").unwrap();
        std::fs::create_dir_all(folder.join("n/sub")).unwrap();
        let init = Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(folder.join("n/sub"))
            .status()
            .unwrap();
        assert!(init.success());
        std::fs::write(folder.join("n/sub/inner.txt"), "inner").unwrap();

        let mut snaps = Snapshots::open(&root, &folder, "deep").unwrap();
        snaps.take(1).unwrap().unwrap();
        let store = store_of(&root, &folder);
        let exclude = std::fs::read_to_string(store.join("info/exclude")).unwrap();
        assert!(exclude.contains("/a/b/big\n"), "{exclude}");
        assert!(exclude.contains("/n/sub/\n"), "{exclude}");
        let index = store.join("index-deep");
        let recorded = git_with_index(&store, &folder, &index, &["ls-files"]).unwrap();
        assert!(
            recorded.contains("a/b/small.txt")
                && !recorded.contains("big")
                && !recorded.contains("inner")
        );
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Git fails over a pathspec that names what it ignores, and it ignores most junctions: the list says so.
    #[test]
    fn a_folder_kept_out_is_recorded_neither_ignored_nor_not() {
        let base = temp("kept-out");
        let (work, store) = (base.join("work"), base.join("store"));
        // Names git would read as patterns, as far as the system takes them.
        let pattern = if cfg!(windows) {
            "said [o]therwise"
        } else {
            "said *otherwise"
        };
        let ways = ["listed", pattern, "sub/unsaid"];
        for way in ways {
            std::fs::create_dir_all(work.join(way)).unwrap();
            std::fs::write(work.join(way).join("in.txt"), "in").unwrap();
        }
        std::fs::write(work.join("a.txt"), "a").unwrap();
        std::fs::write(work.join(".gitignore"), "!said*\n").unwrap();
        let snaps = Snapshots::open(&store, &work, "run").unwrap();
        let ways = ways.map(str::to_owned);
        let list = snaps.git_dir.join("info/exclude");
        for listed in [&ways[..2], &ways[..], &[]] {
            std::fs::write(&list, lines_of(listed)).unwrap();
            let index = snaps.index();
            let _ = std::fs::remove_file(&index);
            add_all(&snaps.git_dir, &work, &index, &ways, &[]).unwrap();
            let held = in_index(&snaps.git_dir, &work, &index).unwrap();
            let all = [".gitignore", "a.txt"].map(PathBuf::from);
            assert_eq!(held, all.into(), "{listed:?}");
        }
        // A command writes what git reads for its answer, and may make that long.
        #[cfg(unix)]
        {
            let mut git = Command::new("sleep");
            git.arg("20");
            let began = Instant::now();
            junctions::kept_out(&ways, git, Duration::from_millis(50)).unwrap_err();
            assert!(began.elapsed() < Duration::from_secs(10));
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    /// Anybody may put a junction in a folder's place on Windows, and git takes one for a folder: an undo through it
    /// would write where it leads, and a snapshot would keep what lies there.
    #[cfg(windows)]
    #[test]
    fn no_snapshot_goes_through_a_junction() {
        let base = temp("junction");
        let [work, outside, store] = ["work", "outside", "store"].map(|name| base.join(name));
        for folder in [work.join("src"), work.join("docs"), outside.clone()] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::fs::write(work.join("src/profile.ps1"), "planted").unwrap();
        std::fs::write(work.join("docs/a.txt"), "a").unwrap();
        std::fs::write(outside.join("secret.txt"), "the owner's").unwrap();
        let junction = |at: &str| junctions::make(&work.join(at), &outside);
        // One of the owner's own, of which nobody says anything.
        junction("plain");
        let mut snaps = Snapshots::open(&store, &work, "plain").unwrap();
        snaps.take(1).unwrap().unwrap();
        junction("added");
        std::fs::write(work.join("docs/a.txt"), "changed").unwrap();
        let change = diff(&store, &work, "plain", 1).unwrap();
        assert!(
            change.contains("changed") && !change.contains("the owner's"),
            "{change}"
        );
        snaps.take(2).unwrap().unwrap();
        keep_now(&store, &work, &[]).unwrap();
        restore_all(&store, &work, "plain", None).unwrap();
        assert_eq!(
            std::fs::read_to_string(work.join("docs/a.txt")).unwrap(),
            "a"
        );
        assert!(work.join("plain/secret.txt").exists() && !work.join("added").exists());
        std::fs::remove_dir(work.join("plain")).unwrap();

        let mut snaps = Snapshots::open(&store, &work, "run").unwrap();
        snaps.take(1).unwrap().unwrap();
        std::fs::remove_dir_all(work.join("src")).unwrap();
        junction("src");
        junction("way");
        // What git ignores here, it is told by a file a command writes.
        std::fs::write(work.join(".gitignore"), "!way\n!src\n").unwrap();
        let change = diff(&store, &work, "run", 1).unwrap();
        assert!(!change.contains("the owner's"), "{change}");
        let second = snaps.take(2);
        let own = store_of(&store, &work);
        let held = in_index(&own, &work, &own.join("index-run")).unwrap();
        println!("{second:?} {held:?}");
        let restored = restore_all(&store, &work, "run", None);
        let outside_now: Vec<_> = std::fs::read_dir(&outside)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        println!("{restored:?} {outside_now:?}");
        assert!(
            !held.iter().any(|path| path.ends_with("secret.txt")),
            "{held:?}"
        );
        assert_eq!(outside_now, ["secret.txt"]);
        assert_eq!(
            std::fs::read_to_string(outside.join("secret.txt")).unwrap(),
            "the owner's"
        );
        assert_eq!(
            std::fs::read_to_string(work.join("src/profile.ps1")).unwrap(),
            "planted"
        );
        assert!(!work.join("src/secret.txt").exists());
        assert!(!work.join("way").exists(), "what the run added goes");
        // Deep in a folder that goes whole, whatever the folder's own list says, and where nothing is recorded.
        for at in ["new/way", "node_modules/way"] {
            std::fs::create_dir_all(work.join(at).parent().unwrap()).unwrap();
            junction(at);
        }
        std::fs::write(work.join("new/.gitignore"), "!way\n").unwrap();
        std::fs::write(work.join(".gitignore"), "!node_modules\n").unwrap();
        keep_now(&store, &work, &[]).unwrap();
        restore_all(&store, &work, "run", None).unwrap();
        assert!(!work.join("new").exists());
        assert!(work.join("node_modules/way/secret.txt").exists());
        // One the owner has stays, and nothing behind it goes.
        junctions::make(&work.join("own"), &outside);
        std::fs::write(work.join(".gitignore"), "!own\n").unwrap();
        let mut snaps = Snapshots::open(&store, &work, "later").unwrap();
        snaps.take(1).unwrap().unwrap();
        std::fs::write(work.join("docs/a.txt"), "changed").unwrap();
        restore_all(&store, &work, "later", None).unwrap();
        assert_eq!(
            std::fs::read_to_string(work.join("docs/a.txt")).unwrap(),
            "a"
        );
        assert!(work.join("own/secret.txt").exists());
        // More than git can be told of, by a command that would have no undo: none is recorded, and the undo comes all
        // the same.
        std::fs::write(work.join("docs/a.txt"), "changed").unwrap();
        for at in 0..130 {
            junctions::make(&work.join(format!("{at}-{}", "x".repeat(200))), &outside);
        }
        for says in ["!*x*\n", ""] {
            std::fs::write(work.join(".gitignore"), says).unwrap();
            snaps.take(2).unwrap_err();
        }
        keep_now(&store, &work, &[]).unwrap();
        restore_all(&store, &work, "later", None).unwrap();
        assert_eq!(
            std::fs::read_to_string(work.join("docs/a.txt")).unwrap(),
            "a"
        );
        assert!(work.join("own/secret.txt").exists() && outside.join("secret.txt").exists());
        assert_eq!(
            junctions::below(&work, &PASSED, usize::MAX).unwrap(),
            ["own"]
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    /// Started below the folder it works in (`glut run --cwd ..`, the window from a terminal there), Glut's git sees
    /// all of it.
    #[test]
    fn git_works_on_the_whole_folder_wherever_glut_was_started() {
        let base = temp("started-below");
        let work = base.join("work");
        std::fs::create_dir_all(work.join("sub")).unwrap();
        for file in ["a.txt", "sub/b.txt"] {
            std::fs::write(work.join(file), "one").unwrap();
        }
        let store = base.join("store");
        Snapshots::open(&store, &work, "run")
            .unwrap()
            .take(1)
            .unwrap();
        let store = store_of(&store, &work);
        let index = store.join("index-run");
        std::fs::remove_file(work.join("a.txt")).unwrap();
        let below = |args: &[&str]| {
            let mut git = git_command(&store, &work, Some(&index), args);
            git.current_dir(work.join("sub"));
            run_limited(git, "git").unwrap()
        };
        assert_eq!(below(&["ls-files"]), "a.txt\nsub/b.txt\n");
        below(&["checkout-index", "--all", "--force"]);
        assert!(
            work.join("a.txt").exists(),
            "what lies above comes back too"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A name the exclude list cannot hold lets a repository into the index, and the next `git add` would run what its
    /// `config` names, outside the sandbox (security audit 2026-12-25).
    #[test]
    fn no_step_runs_what_a_repository_in_the_folder_names() {
        let base = temp("runs-nothing");
        let (work, mark) = (base.join("work"), base.join("ran"));
        #[cfg(target_os = "linux")]
        let names = {
            use std::os::unix::ffi::OsStrExt as _;
            let odd = std::ffi::OsStr::from_bytes(b"no\ntext\xff");
            [std::ffi::OsStr::new("line\nbreak"), odd]
        };
        // Neither takes a name that is no text, and Windows no line break in one.
        #[cfg(target_os = "macos")]
        let names = [std::ffi::OsStr::new("line\nbreak")];
        #[cfg(windows)]
        let names = [std::ffi::OsStr::new("a [b]")];
        for name in &names {
            let dir = work.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("f.txt"), "one").unwrap();
            let clean = format!("filter.x.clean=touch {}; cat", mark.display());
            let (key, value) = clean.split_once('=').unwrap();
            for args in [
                &["init", "-q"][..],
                &["add", "."],
                &[
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "commit",
                    "-qm",
                    "one",
                ],
                &["config", key, value],
            ] {
                let made = Command::new("git").args(args).current_dir(&dir).output();
                assert!(made.unwrap().status.success(), "{args:?}");
            }
            std::fs::write(dir.join(".gitattributes"), "* filter=x\n").unwrap();
            std::fs::write(dir.join("f.txt"), "two").unwrap();
        }
        let store = base.join("store");
        let mut snapshots = Snapshots::open(&store, &work, "run").unwrap();
        for turn in 1..=3 {
            std::fs::write(work.join("a.txt"), format!("step {turn}")).unwrap();
            let commit = snapshots.take(turn).unwrap().unwrap();
            let held = git(
                &store_of(&store, &work),
                &work,
                &["show", &format!("{commit}:a.txt")],
            );
            assert_eq!(held.unwrap().trim(), format!("step {turn}"));
            assert!(!mark.exists(), "step {turn} ran it");
        }
        let said = changed(&store, &work, "run", None, false).unwrap();
        assert!(said.contains("step 1") || said.is_empty(), "{said}");
        assert!(!mark.exists(), "the look at the changes ran it");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn what_is_left_out_stays_left_out_at_every_later_step() {
        let base = temp("left-out-again");
        let work = base.join("work");
        std::fs::create_dir_all(work.join("fresh")).unwrap();
        std::fs::write(work.join("a.txt"), "a").unwrap();
        std::fs::write(
            work.join("large.bin"),
            vec![0u8; MAX_FILE_BYTES as usize + 1],
        )
        .unwrap();
        // A repository without a commit cannot even be recorded as a link: a snapshot that tried would fail.
        let made = Command::new("git")
            .args(["init", "-q"])
            .arg(work.join("fresh"))
            .status()
            .unwrap();
        assert!(made.success());
        let mut snapshots = Snapshots::open(&base.join("store"), &work, "run").unwrap();
        for turn in 1..=3 {
            std::fs::write(work.join("a.txt"), format!("step {turn}")).unwrap();
            let commit = snapshots.take(turn).unwrap().unwrap();
            let held = git(
                &snapshots.git_dir,
                &snapshots.work_tree,
                &["ls-tree", "-r", "--name-only", &commit],
            )
            .unwrap();
            assert_eq!(held.trim(), "a.txt", "step {turn}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn an_expired_run_loses_its_ref_and_its_record() {
        let (root, folder) = (temp("root-exp"), temp("folder-exp"));
        std::fs::write(folder.join("a.txt"), "one").unwrap();
        let mut snaps = Snapshots::open(&root, &folder, "old").unwrap();
        snaps.take(1).unwrap().unwrap();
        let store = store_of(&root, &folder);
        let record = store.join("runs/old.json");
        let past = SystemTime::now() - KEEP - Duration::from_secs(60);
        File::options()
            .write(true)
            .open(&record)
            .unwrap()
            .set_modified(past)
            .unwrap();
        let mut fresh = Snapshots::open(&root, &folder, "new").unwrap();
        std::fs::write(folder.join("a.txt"), "two").unwrap();
        fresh.take(1).unwrap().unwrap();
        sweep(&root);
        let left = runs(&root, &folder);
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].run, "new");
        let refs = git(&store, &folder, &["show-ref"]).unwrap_or_default();
        assert!(
            refs.contains("refs/glut/new") && !refs.contains("refs/glut/old"),
            "{refs}"
        );
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_store_without_a_run_left_goes_whole_and_a_dry_run_only_counts_it() {
        let (root, folder) = (temp("root-spent"), temp("folder-spent"));
        std::fs::write(folder.join("a.txt"), "one").unwrap();
        let mut snaps = Snapshots::open(&root, &folder, "old").unwrap();
        snaps.take(1).unwrap().unwrap();
        let store = store_of(&root, &folder);
        let past = SystemTime::now() - KEEP - Duration::from_secs(60);
        let age_store = || {
            // The run's record is gone once a pass took it: what is there is aged.
            for file in ["runs/old.json", "folder"] {
                if let Ok(file) = File::options().write(true).open(store.join(file)) {
                    file.set_modified(past).unwrap();
                }
            }
        };
        age_store();
        let counted = clean(&root, KEEP, true);
        assert_eq!((counted.count, counted.freeable_count), (1, 1));
        assert!(counted.freeable_bytes > 0 && counted.freeable_bytes == counted.bytes);
        assert!(store.exists(), "a dry run removes nothing");
        assert_eq!(
            clean(&root, KEEP * 2, true).freeable_count,
            0,
            "a longer term keeps it"
        );
        Snapshots::open(&root, &folder, "again").unwrap();
        assert_eq!(
            clean(&root, KEEP, false).freeable_count,
            0,
            "a store a run just opened stays"
        );
        age_store();
        let done = clean(&root, KEEP, false);
        assert_eq!(done.freeable_count, 1);
        assert_eq!(done.keep.as_deref(), Some("7d"));
        assert!(!store.exists());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn build_output_and_caches_get_no_snapshots() {
        let (root, project) = (temp("root-cache"), temp("project-cache"));
        std::fs::write(project.join("Cargo.toml"), "[package]").unwrap();
        let release = project.join("target/release");
        std::fs::create_dir_all(&release).unwrap();
        assert!(Snapshots::open(&root, &release, "r").is_err());
        let tagged = project.join("cache/inner");
        std::fs::create_dir_all(&tagged).unwrap();
        std::fs::write(
            project.join("cache/CACHEDIR.TAG"),
            "Signature: 8a477f597d28d172789f06886806bc55",
        )
        .unwrap();
        assert!(Snapshots::open(&root, &tagged, "r").is_err());
        let packages = project.join("web/node_modules/x");
        std::fs::create_dir_all(&packages).unwrap();
        assert!(Snapshots::open(&root, &packages, "r").is_err());
        assert!(
            Snapshots::open(&root, &project, "r").is_ok(),
            "the project itself is recorded"
        );
        let signed = "Signature: 8a477f597d28d172789f06886806bc55";
        std::fs::write(project.join("CACHEDIR.TAG"), signed).unwrap();
        assert!(
            Snapshots::open(&root, &project, "r").is_ok(),
            "a project's own tag never counts"
        );
        std::fs::remove_file(project.join("CACHEDIR.TAG")).unwrap();
        let docs = project.join("docs");
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::write(docs.join("CACHEDIR.TAG"), "").unwrap();
        assert!(
            Snapshots::open(&root, &docs, "r").is_ok(),
            "a tag without its signature is none"
        );
        let plain = temp("plain-target").join("target");
        std::fs::create_dir_all(&plain).unwrap();
        assert!(
            Snapshots::open(&root, &plain, "r").is_ok(),
            "a folder named target outside Cargo is not output"
        );
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&project);
    }

    #[test]
    fn the_home_folder_root_and_bad_ids_get_no_snapshots() {
        let root = temp("root-home");
        assert!(Snapshots::open(&root, Path::new("/"), "r").is_err());
        if let Some(home) = crate::ambient::home() {
            assert!(Snapshots::open(&root, Path::new(&home), "r").is_err());
        }
        assert!(Snapshots::open(&root, &root, "bad id").is_err());
        assert!(checked_commit("--index-output=/tmp/x").is_err());
        assert!(checked_commit(&"a".repeat(40)).is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// T60c: the folders beside the working one go back with it — one whose first snapshot came after the step asked
    /// for as before that snapshot, one the run never changed after it not at all.
    #[test]
    fn undo_puts_the_folders_beside_back_with_the_working_one() {
        let (root, work, vault) = (temp("root"), temp("work"), temp("vault"));
        std::fs::write(work.join("a.txt"), "w0").unwrap();
        std::fs::write(vault.join("v.txt"), "v0").unwrap();
        let mut working = Snapshots::open(&root, &work, "run1").unwrap();
        working.take(1).unwrap();
        std::fs::write(work.join("a.txt"), "w1").unwrap();
        // The folder joins at step 2, as one added while the session runs.
        let mut beside = Snapshots::open(&root, &vault, "run1").unwrap();
        working.set_beside(vec![beside.work_tree().to_path_buf()]);
        working.take(2).unwrap();
        beside.take(2).unwrap();
        std::fs::write(work.join("a.txt"), "w2").unwrap();
        std::fs::write(vault.join("v.txt"), "v2").unwrap();
        std::fs::write(vault.join("made.txt"), "new").unwrap();
        assert_eq!(beside_of(&root, &work, "run1"), vec![vault.clone()]);

        let kept = keep_now(&root, &work, &beside_of(&root, &work, "run1")).unwrap();
        assert!(
            restore_all(&root, &work, "run1", Some(1))
                .unwrap()
                .1
                .is_empty()
        );
        let read = |path: PathBuf| std::fs::read_to_string(path).unwrap();
        assert_eq!(read(work.join("a.txt")), "w0");
        assert_eq!(
            read(vault.join("v.txt")),
            "v0",
            "as before its first snapshot"
        );
        assert!(!vault.join("made.txt").exists());

        assert!(restore_all(&root, &work, &kept, None).unwrap().1.is_empty());
        assert_eq!(read(work.join("a.txt")), "w2");
        assert_eq!(
            read(vault.join("v.txt")),
            "v2",
            "kept aside with the working folder"
        );
        assert_eq!(read(vault.join("made.txt")), "new");
        for dir in [root, work, vault] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// T60c: a folder beside the working one that is gone is never in the way of the undo: left out of what is kept
    /// aside, and named as not put back, the working folder back all the same.
    #[test]
    fn a_folder_beside_that_is_gone_does_not_stop_the_undo() {
        let (root, work, vault) = (temp("root"), temp("work"), temp("vault"));
        std::fs::write(work.join("a.txt"), "w0").unwrap();
        std::fs::write(vault.join("v.txt"), "v0").unwrap();
        let mut beside = Snapshots::open(&root, &vault, "run1").unwrap();
        beside.take(1).unwrap();
        let mut working = Snapshots::open(&root, &work, "run1").unwrap();
        working.set_beside(vec![vault.clone()]);
        working.take(1).unwrap();
        std::fs::write(work.join("a.txt"), "w1").unwrap();
        std::fs::remove_dir_all(&vault).unwrap();
        let kept = keep_now(&root, &work, &beside_of(&root, &work, "run1")).unwrap();
        assert!(
            beside_of(&root, &work, &kept).is_empty(),
            "nothing of it kept aside"
        );
        let (_, missed) = restore_all(&root, &work, "run1", None).unwrap();
        assert_eq!(std::fs::read_to_string(work.join("a.txt")).unwrap(), "w0");
        assert_eq!(missed.len(), 1, "{missed:?}");
        for dir in [root, work] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}
