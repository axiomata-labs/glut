//! A pane's own worktree (T36a): made beside the repository for a second pane, and at its
//! end kept, taken over (merged into the branch the repository's folder was on) or discarded. Git runs only for what
//! the owner picked, never for the model — and as the owner, outside the sandbox, in a repository a model may have
//! worked in. So every call is pinned to the repository's own git folder (a `commondir` or `.git` file cannot point
//! it elsewhere), its hooks, file monitor, maintenance and network are off, and a repository whose own config could
//! make git run a program — a filter, a merge driver, a hook in config, `gpg.program`, an include — is refused before
//! git touches anything (security audit, 2026-10-24). A take-over never brings in what the sandbox keeps the model from
//! writing (`.envrc`, `.claude`, …): such a branch is the owner's to merge by hand.

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::fs::File;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use icu_normalizer::DecomposingNormalizerBorrowed;

use crate::projects;
use glut::paths::Real as _;

/// Where the worktrees live, below the home folder: out of the project and out of iCloud's `~/Documents`, whose
/// conflict copies ("<name> 2.ext") a build there would breed.
const DIR: &str = ".glut/worktrees";
/// The most cells of a file's name where the owner is told of it.
const NAME_CELLS: usize = 60;
/// The most words, and characters, of what the owner wrote that name its worktree's branch.
const BRANCH_WORDS: usize = 5;
const BRANCH_CHARS: usize = 40;
/// The most of git's error shown: its first lines say what was in the way.
const SAID_LINES: usize = 4;
/// How long a reading git call may take before it is ended: the screen waits for it.
const TIMEOUT: Duration = Duration::from_secs(30);
/// How long a changing one may take (a checkout, a merge that signs): ending it midway leaves a lock file.
const TIMEOUT_CHANGING: Duration = Duration::from_secs(120);
/// How long git is given to end on its own once asked to, before it is killed.
const GRACE: Duration = Duration::from_secs(3);
/// The most of git's output read: a status of a tree with countless new files is not read whole.
const MOST_OUTPUT: u64 = 1024 * 1024;
/// The most of a list of every file of a repository, which is read for a few of its lines alone.
const MOST_LISTED: u64 = 256 * 1024 * 1024;
/// The environment that would point git elsewhere than where Glut pins it, or bring config past the preflight.
const GIT_PLACES: [&str; 15] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_GLOBAL",
    "GIT_CONFIG_SYSTEM",
    "GIT_CONFIG_NOSYSTEM",
    "GIT_EXTERNAL_DIFF",
    "GIT_EXEC_PATH",
    "GIT_NAMESPACE",
    "GIT_REPLACE_REF_BASE",
];
/// The repository-config keys that run nothing, by section and name (`*` any subsection): anything else in the
/// repository's own config (or a worktree's) refuses the worktree — an allow list, since filters, drivers and hooks
/// come under names of the config's choosing.
const SAFE_KEYS: [&str; 42] = [
    "core.repositoryformatversion",
    "core.filemode",
    "core.bare",
    "core.logallrefupdates",
    "core.ignorecase",
    "core.precomposeunicode",
    "core.symlinks",
    "core.autocrlf",
    "core.eol",
    "core.safecrlf",
    "core.quotepath",
    "core.checkstat",
    "core.trustctime",
    "remote.*.url",
    "remote.*.pushurl",
    "remote.*.fetch",
    "remote.*.push",
    "remote.*.tagopt",
    "remote.*.prune",
    "remote.*.mirror",
    "branch.*.remote",
    "branch.*.merge",
    "branch.*.rebase",
    "branch.*.pushremote",
    "branch.*.description",
    "user.name",
    "user.email",
    "user.signingkey",
    "init.defaultbranch",
    "pull.rebase",
    "pull.ff",
    "push.default",
    "push.autosetupremote",
    "fetch.prune",
    "commit.gpgsign",
    "tag.gpgsign",
    "status.showuntrackedfiles",
    "extensions.objectformat",
    "extensions.worktreeconfig",
    "submodule.*.active",
    "submodule.*.url",
    "submodule.*.branch",
];
/// Beside what the sandbox keeps out ([`glut::sandbox::keeps_out`]), names a merged branch must not bring into the
/// owner's folder at any depth, in any case: git's own attributes, submodules and lfs settings (a filter or a source of
/// the branch's choosing), and other tools' settings that run things.
const MORE_NAMES: [&str; 10] = [
    ".gitattributes",
    ".gitmodules",
    ".lfsconfig",
    ".githooks",
    ".pre-commit-config.yaml",
    ".idea",
    ".cursor",
    ".gemini",
    ".codex",
    ".devcontainer",
];

/// A repository as Glut pins it: its main folder and its common git folder (`<top>/.git`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    pub top: PathBuf,
    pub common: PathBuf,
}

/// A pane's worktree: where it is, its branch, its own git folder, the repository it belongs to, and the branch that
/// repository's folder was on when it was made (where a take-over merges — `None` on a detached head).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    pub place: PathBuf,
    pub branch: String,
    pub git_dir: PathBuf,
    pub repo: Repo,
    pub into: Option<String>,
    /// An arena's clone of the repository ([`clone_for_arena`]), not a worktree of it: its git folder is its own.
    pub cloned: bool,
}

/// What the closing pane's worktree holds that the repository's branch does not.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Standing {
    /// Changed or new files not committed.
    pub uncommitted: usize,
    /// Commits on its branch the repository's branch has not.
    pub ahead: usize,
}

impl Standing {
    /// Whether discarding it loses work.
    pub fn loses_work(self) -> bool {
        self.uncommitted > 0 || self.ahead > 0
    }

    /// `3 commits, 2 uncommitted files` — or `nothing new`.
    pub fn said(self) -> String {
        let texts = crate::texts::t();
        let commits = |count: usize| texts.commits_count.of(count as u64);
        let files = |count: usize| texts.uncommitted_count.of(count as u64);
        match (self.ahead, self.uncommitted) {
            (0, 0) => tr!(nothing_new).to_owned(),
            (ahead, 0) => commits(ahead),
            (0, uncommitted) => files(uncommitted),
            (ahead, uncommitted) => tr!(
                two_counts,
                first = commits(ahead),
                second = files(uncommitted)
            ),
        }
    }
}

/// What a worktree holds, as the owner is asked about it before it goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub standing: Standing,
    /// What of it is nowhere else, and goes for good with the worktree.
    pub lost: Standing,
    /// Where it stands now, if not on the branch it is taken over from: another branch, or none.
    pub strayed: Option<String>,
    /// What git is told to ignore there — a folder by its name alone, no build's leavings: in no count, taken over by
    /// nothing, gone with the worktree.
    pub ignored: Vec<String>,
    /// Stands for its very commits and files: another mark, and something changed.
    pub mark: u64,
}

impl Look {
    /// Whether anything goes for good with the worktree.
    pub fn loses(&self) -> bool {
        self.lost.loses_work() || !self.ignored.is_empty()
    }
}

/// Why a worktree's work was not taken over. Nothing changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped {
    /// For the owner to read.
    pub says: String,
    /// The files both sides changed, where that was why.
    pub conflicts: Vec<String>,
}

impl From<String> for Stopped {
    fn from(says: String) -> Self {
        Self {
            says,
            conflicts: Vec::new(),
        }
    }
}

impl From<&str> for Stopped {
    fn from(says: &str) -> Self {
        says.to_owned().into()
    }
}

/// Which git folder a call works on: the repository's, or a worktree's own beside the common one.
struct Pin<'a> {
    work_tree: &'a Path,
    git_dir: &'a Path,
    common: &'a Path,
}

impl Repo {
    fn pin(&self) -> Pin<'_> {
        Pin {
            work_tree: &self.top,
            git_dir: &self.common,
            common: &self.common,
        }
    }
}

impl Tree {
    fn pin(&self) -> Pin<'_> {
        Pin {
            work_tree: &self.place,
            git_dir: &self.git_dir,
            common: if self.cloned {
                &self.git_dir
            } else {
                &self.repo.common
            },
        }
    }

    /// The pin for comparing two of its trees (T61): an arena clone's store as its own work tree, so no attribute the
    /// model wrote in its files (`* -diff`, which would show the owner no line of a change it still applies) bears
    /// on what Glut shows and takes.
    fn objects_pin(&self) -> Pin<'_> {
        if !self.cloned {
            return self.pin();
        }
        Pin {
            work_tree: &self.git_dir,
            git_dir: &self.git_dir,
            common: &self.git_dir,
        }
    }

    /// Whether its branch is the one Glut made with it: only that one goes with the worktree, never one of the owner's
    /// that was checked out there.
    pub fn has_own_branch(&self) -> bool {
        let name = place_name(&self.repo, &self.branch);
        let named = self.place.file_name().is_some_and(|place| place == &*name);
        named && made_on(&self.git_dir, &self.branch)
    }

    /// The private home of an arena's clone (T61): its temporary files and package caches, inside the copy's own git
    /// folder — beside its files, never among them — and gone with it.
    pub fn private_home(&self) -> PathBuf {
        self.place.join(".git").join(PRIVATE_HOME)
    }
}

/// The file in a worktree's git folder that says the branch it was made on; none in one an older Glut made.
const MADE_ON: &str = "glut-branch";

/// Whether the worktree of `git_dir`, whose folder is called after `branch`, was made on it: a folder's name has no
/// `/`, so `glut-fix` of the owner's is called as `glut/fix` is.
fn made_on(git_dir: &Path, branch: &str) -> bool {
    glut::repository::small(&git_dir.join(MADE_ON)).is_none_or(|made| made.trim() == branch)
}

/// Where in an arena clone's git folder its private home lies ([`Tree::private_home`]).
const PRIVATE_HOME: &str = "glut-home";

/// Git on the pinned folders, its hooks, file monitor, maintenance and network off, never asking, ended after
/// [`TIMEOUT`] (a changing call after [`TIMEOUT_CHANGING`]); its output, or its error's first lines.
fn git(pin: &Pin, args: &[&str]) -> Result<String, String> {
    let (command, limit) = pinned(pin, args);
    run(command, limit)
}

/// [`git`]'s output as git wrote it, untrimmed: a patch must keep its last line's end.
fn git_bytes(pin: &Pin, args: &[&str]) -> Result<Vec<u8>, String> {
    let (command, limit) = pinned(pin, args);
    run_bytes(command, limit, None)
}

/// [`git`] for an arena (T61), over a worktree a model wrote: no global or system config and no attributes file,
/// so a `.gitattributes` the model wrote names no filter or driver that exists; `input` on its standard input.
fn git_alone(pin: &Pin, args: &[&str], input: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    let (command, limit) = alone(pin, args);
    run_bytes(command, limit, input)
}

/// [`git_alone`] over the owner's own files, with the line ends theirs are checked out with ([`line_ends`]).
fn git_alone_there(repo: &Pin, args: &[&str], input: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    let ends = line_ends(repo);
    let (command, limit) = alone_with(repo, &ends, args);
    run_bytes(command, limit, input)
}

/// How `repo`'s files are checked out, as the settings `core.autocrlf` and `core.eol`, wherever the owner has them:
/// Git for Windows sets the first for the whole system. A copy with other line ends than the owner's folder differs
/// from it in every line, and nothing of it goes back in.
fn line_ends(repo: &Pin) -> Vec<String> {
    let known: [(&str, &[&str]); 2] = [
        ("core.autocrlf", &["true", "false", "input"]),
        ("core.eol", &["lf", "crlf", "native"]),
    ];
    known
        .into_iter()
        .filter_map(|(key, values)| {
            let value = git(repo, &["config", "--get", key]).ok()?.to_lowercase();
            values
                .contains(&value.as_str())
                .then(|| format!("{key}={value}"))
        })
        .collect()
}

/// [`git_alone`]'s command, and how long it may take.
fn alone(pin: &Pin, args: &[&str]) -> (Command, Duration) {
    alone_with(pin, &[], args)
}

/// [`alone`] with `settings` (`key=value`) of its own.
fn alone_with(pin: &Pin, settings: &[String], args: &[&str]) -> (Command, Duration) {
    let (mut command, limit) = pinned(pin, &[]);
    command
        .env("GIT_CONFIG_GLOBAL", glut::own::nowhere())
        .env("GIT_CONFIG_SYSTEM", glut::own::nowhere())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            &format!("core.attributesFile={}", glut::own::nowhere()),
        ])
        .args(settings.iter().flat_map(|set| ["-c", set.as_str()]))
        .args(args);
    let limit = match args.first() {
        Some(&("add" | "apply" | "checkout")) => TIMEOUT_CHANGING,
        _ => limit,
    };
    (command, limit)
}

/// [`git_alone`]'s output as text, trimmed.
fn git_alone_text(pin: &Pin, args: &[&str]) -> Result<String, String> {
    git_alone(pin, args, None).map(|out| String::from_utf8_lossy(&out).trim_end().to_owned())
}

/// Git's command on the pinned folders, and how long it may take.
fn pinned(pin: &Pin, args: &[&str]) -> (Command, Duration) {
    let mut command = glut::programs::own("git", pin.work_tree);
    command.current_dir(pin.work_tree);
    scrub(&mut command);
    command
        .env("GIT_DIR", pin.git_dir)
        .env("GIT_COMMON_DIR", pin.common)
        .env("GIT_WORK_TREE", pin.work_tree)
        .args([
            "-c",
            "gc.auto=0",
            "-c",
            "maintenance.auto=false",
            "-c",
            "protocol.allow=never",
        ])
        .args(args);
    let changing = matches!(
        args.first(),
        Some(&("worktree" | "merge" | "commit" | "branch" | "add" | "apply"))
    );
    (command, if changing { TIMEOUT_CHANGING } else { TIMEOUT })
}

/// A git call outside any repository's pins: finding one, from a folder.
fn git_in(dir: &Path, args: &[&str]) -> Result<String, String> {
    run(unpinned(dir, args), TIMEOUT)
}

/// [`git_in`]'s command.
fn unpinned(dir: &Path, args: &[&str]) -> Command {
    let mut command = glut::programs::own("git", dir);
    command.current_dir(dir);
    scrub(&mut command);
    command.args(args);
    command
}

/// Clears what in the environment would point git elsewhere or add config, and sets what every call of Glut's has:
/// hooks and the file monitor off, never asking on the terminal, no lazy fetch, no optional locks, and history as it
/// is (`refs/replace` is writable to a model).
fn scrub(command: &mut Command) {
    for name in GIT_PLACES {
        command.env_remove(name);
    }
    for (name, _) in std::env::vars_os() {
        let name = name.to_string_lossy();
        if name.starts_with("GIT_CONFIG_KEY_") || name.starts_with("GIT_CONFIG_VALUE_") {
            command.env_remove(name.as_ref());
        }
    }
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .args([
            "-c",
            &format!("core.hooksPath={}", glut::own::nowhere()),
            "-c",
            "core.fsmonitor=false",
            // Whatever the owner's config says: git goes into no submodule to move its files along.
            "-c",
            "submodule.recurse=false",
            // No folder is a repository because a command put a `HEAD` and a `config` into it.
            "-c",
            "safe.bareRepository=explicit",
        ]);
}

/// Runs `command` with its output bounded and its time limited: past `limit` git and what it started (a filter, gpg)
/// are asked to end, then killed — a lock file it leaves is named in the message.
fn run(command: Command, limit: Duration) -> Result<String, String> {
    // Its end alone: the first name of a list may begin with a blank.
    run_bytes(command, limit, None).map(|out| String::from_utf8_lossy(&out).trim_end().to_owned())
}

/// [`run`]'s output as it came.
fn run_bytes(command: Command, limit: Duration, input: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    run_up_to(command, limit, input, MOST_OUTPUT)
}

/// [`run_bytes`] with at most `most` bytes of output.
fn run_up_to(
    mut command: Command,
    limit: Duration,
    input: Option<Vec<u8>>,
    most: u64,
) -> Result<Vec<u8>, String> {
    // A group of its own: ending it ends what it started too.
    glut::group::lead(&mut command);
    let mut child = command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| tr!(git_cannot_run, reason = err))?;
    let group = glut::group::Group::of(Some(child.id()));
    let read = move |pipe: Option<Box<dyn std::io::Read + Send>>| {
        let (sent, got) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = (&mut pipe).take(most + 1).read_to_end(&mut bytes);
                // The rest is drained, not kept: git must not wait on a full pipe.
                let _ = std::io::copy(&mut pipe, &mut std::io::sink());
            }
            let _ = sent.send(bytes);
        });
        got
    };
    // What git reads on its standard input, written beside it: a patch larger than the pipe must not stall it.
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        std::thread::spawn(move || {
            use std::io::Write as _;
            let _ = stdin.write_all(&input);
        });
    }
    let out = read(child.stdout.take().map(|pipe| Box::new(pipe) as _));
    let err = read(child.stderr.take().map(|pipe| Box::new(pipe) as _));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < limit => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                end_group(&mut child, &group);
                return Err(tr!(git_too_long, secs = limit.as_secs()));
            }
        }
    };
    group.let_go();
    // A helper that kept the pipes open must not hold the screen: what came within the grace is what counts.
    let out = out.recv_timeout(GRACE).unwrap_or_default();
    let err = err.recv_timeout(GRACE).unwrap_or_default();
    if out.len() as u64 > most {
        return Err(tr!(git_too_much).to_owned());
    }
    if status.success() {
        return Ok(out);
    }
    let said = String::from_utf8_lossy(&err);
    let said: Vec<&str> = said
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(SAID_LINES)
        .collect();
    Err(crate::text::clean(&said.join(" · ")))
}

/// Asks git's process group to end, and kills it after [`GRACE`].
fn end_group(child: &mut std::process::Child, group: &glut::group::Group) {
    group.ask_to_end();
    let asked = Instant::now();
    while asked.elapsed() < GRACE {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    group.kill();
    let _ = child.kill();
    let _ = child.wait();
}

/// The repository holding `cwd`, pinned: `Ok(None)` outside one (or without git); an `Err` for one Glut does not make
/// worktrees of — its git folder is no plain `<top>/.git` folder.
pub fn repo_of(cwd: &Path) -> Result<Option<Repo>, String> {
    let Ok(common) = git_in(
        cwd,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    ) else {
        return Ok(None);
    };
    let common = PathBuf::from(common);
    let odd = || {
        tr!(
            no_plain_git,
            folder = crate::text::clean(&common.display().to_string())
        )
    };
    let kind = std::fs::symlink_metadata(&common).map_err(|_| odd())?;
    if !kind.is_dir()
        || common.file_name().is_none_or(|name| name != ".git")
        || common.join("commondir").symlink_metadata().is_ok()
    {
        return Err(odd());
    }
    let canonical = common.real().map_err(|_| odd())?;
    let top = canonical.parent().ok_or_else(odd)?.to_owned();
    // Only from the repository's own folder: from a worktree a take-over would merge into a folder no pane shows.
    let here = git_in(
        cwd,
        &["rev-parse", "--path-format=absolute", "--show-toplevel"],
    )
    .ok()
    .and_then(|path| PathBuf::from(path).real().ok());
    if here.as_deref() != Some(top.as_path()) {
        return Err(tr!(is_worktree).into());
    }
    let repo = Repo {
        top,
        common: canonical,
    };
    checked(&repo.pin())?;
    Ok(Some(repo))
}

/// Whether a repository-config key runs nothing.
fn safe_key(key: &str) -> bool {
    let key = key.to_lowercase();
    // A subsection may hold dots itself (`branch.v1.2.merge`): the section is the first part, the name the last.
    let (Some((section, rest)), Some((_, name))) = (key.split_once('.'), key.rsplit_once('.'))
    else {
        return false;
    };
    let subsection = rest.len() > name.len();
    SAFE_KEYS.iter().any(|safe| {
        let parts: Vec<&str> = safe.split('.').collect();
        match parts.as_slice() {
            [safe_section, safe_name] => {
                !subsection && *safe_section == section && *safe_name == name
            }
            [safe_section, "*", safe_name] => {
                subsection && *safe_section == section && *safe_name == name
            }
            _ => false,
        }
    })
}

/// The keys of the repository's own config (and a worktree's) that could make git run a program — none for a
/// repository Glut makes and merges worktrees in. Reading the config runs nothing.
fn unsafe_keys(pin: &Pin) -> Result<Vec<String>, String> {
    let listed = git(
        pin,
        &["config", "--show-scope", "--list", "-z", "--includes"],
    )?;
    let mut found: Vec<String> = Vec::new();
    let mut parts = listed.split('\0');
    while let (Some(scope), Some(entry)) = (parts.next(), parts.next()) {
        if !matches!(scope, "local" | "worktree") {
            continue;
        }
        let key = crate::text::clean(entry.split('\n').next().unwrap_or(entry));
        if !safe_key(&key) && !found.contains(&key) {
            found.push(key);
        }
    }
    Ok(found)
}

/// Refuses a repository whose own config could make git run a program.
fn checked(pin: &Pin) -> Result<(), String> {
    let found = unsafe_keys(pin)?;
    if found.is_empty() {
        return Ok(());
    }
    let shown: Vec<&str> = found.iter().take(3).map(String::as_str).collect();
    Err(format!(
        "this repository's own config has {} — git could run a program for it, so Glut makes and merges no \
         worktree here (/split here works in this folder)",
        shown.join(", ")
    ))
}

/// A branch name for a new pane's worktree no branch of `repo` has yet: `glut/pane-2`, `glut/pane-2-2`, …
pub fn proposed_branch(repo: &Repo, number: u8) -> String {
    free_branch(repo, &format!("glut/pane-{number}"))
}

/// The branch a worktree begins on that is made for what the owner wrote: named by its first words, in letters any git
/// and any disk takes — `glut/session` where it has none.
pub fn branch_for(words: &str) -> String {
    let name = crate::text::slug(words, BRANCH_WORDS, BRANCH_CHARS);
    let name = if name.is_empty() { "session" } else { &name };
    format!("glut/{name}")
}

/// `base`, or `base-2`, `base-3`, …: the first no branch of `repo` has, and no worktree or copy of Glut's in `home`
/// stands for.
pub fn free(home: &Path, repo: &Repo, base: &str) -> String {
    let taken = |name: &String| {
        let place = place_of(home, repo, name);
        place.exists() || store_of(&place).exists()
    };
    let first = free_branch(repo, base);
    if !taken(&first) {
        return first;
    }
    (2..)
        .map(|n| free_branch(repo, &format!("{base}-{n}")))
        .find(|name| !taken(name))
        .unwrap_or(first)
}

/// Where the worktree of `repo` on `branch` stands, below `home`.
fn place_of(home: &Path, repo: &Repo, branch: &str) -> PathBuf {
    home.join(DIR).join(place_name(repo, branch))
}

/// What the folder of the worktree of `repo` on `branch` is called.
fn place_name(repo: &Repo, branch: &str) -> String {
    let name = repo
        .top
        .file_name()
        .map_or("repo".into(), |name| name.to_string_lossy());
    format!("{name}-{}", branch.replace('/', "-"))
}

/// How many files in the folder of the repository `tree` is of hold what nobody committed: a new worktree has none of
/// it.
///
/// # Errors
///
/// Git could not say.
pub fn uncommitted_beside(tree: &Tree) -> Result<usize, String> {
    Ok(open_files(&tree.repo.pin())?.len())
}

/// How every call of Glut's that holds an index against its folder has git look at a submodule: whether another commit
/// stands there, never what changed in its files. For that git would start `git status` in it, and that one runs what
/// the submodule's own `config` names (a filter) — of a repository a command may have put there (security audit
/// 2026-12-25). `git add` has no such word: [`add_all`].
const NOT_INSIDE: &str = "--ignore-submodules=dirty";

/// The changed and new files there that nobody committed, by their paths. Whatever the owner's config hides from
/// `git status`: what it does not show must not get lost.
fn open_files(pin: &Pin) -> Result<Vec<String>, String> {
    let status = [
        "status",
        "--porcelain",
        "-z",
        "--untracked-files=all",
        NOT_INSIDE,
        "--no-renames",
    ];
    let said = git(pin, &status)?;
    let entries = said.split('\0').filter(|entry| !entry.is_empty());
    // Two letters for what became of it and a space stand before the path.
    Ok(entries
        .map(|entry| entry.get(3..).unwrap_or_default().to_owned())
        .collect())
}

/// Makes a worktree of the repository whose main folder is `project`, on a new branch named by `words`.
///
/// # Errors
///
/// `project` is no repository's main folder, or as [`add`].
pub fn begin(home: &Path, project: &Path, words: &str) -> Result<Tree, String> {
    let repo = repo_of(project)?.ok_or_else(|| tr!(no_git_here).to_owned())?;
    add(home, &repo, &free(home, &repo, &branch_for(words)))
}

/// Whether `folder` lies where Glut puts its worktrees, below `home` — a helper's copy stands there too.
pub fn is_ours(home: &Path, folder: &Path) -> bool {
    let root = home.join(DIR);
    folder.parent() == Some(&root) || root.real().is_ok_and(|root| folder.parent() == Some(&root))
}

/// `folder` as one a session of the owner's may work in, resolved: as [`glut::folders::check_working`] judges it. That
/// keeps a session out of all of `~/.glut`, where Glut's own worktrees lie: one of those is judged by the repository it
/// is of, by that repository's own record — any other folder there stays refused.
///
/// # Errors
///
/// Why the folder is refused, for the owner to read.
pub fn check_working(folder: &Path, home: &Path, deny_read: &[PathBuf]) -> Result<PathBuf, String> {
    let ours = folder
        .real()
        .ok()
        .filter(|real| is_ours(home, real))
        .map(|real| (projects::of(&real, home).project, real))
        .filter(|(project, real)| project != real);
    let Some((project, real)) = ours else {
        return glut::folders::check_working(folder, home, deny_read);
    };
    glut::folders::check_working(&project, home, deny_read)?;
    let hidden = deny_read
        .iter()
        .map(|place| place.real().unwrap_or_else(|_| place.clone()))
        .find(|place| real.starts_with(place) || place.starts_with(&real));
    match hidden {
        Some(place) => Err(format!(
            "{} reaches {}, which no command reads",
            folder.display(),
            place.display()
        )),
        None => Ok(real),
    }
}

/// The worktree of Glut's that `folder` is, of the repository whose main folder is `project`, found again. A take-over
/// merges into the branch the main folder is on now. Its branch is the one it was made on, also where another is
/// checked out there by now ([`Look::strayed`]) — or, where that one is gone, renamed by an agent, the one it is on.
///
/// # Errors
///
/// `folder` is none, the repository's config could run a program, or it is on no branch and its own is gone.
pub fn found(home: &Path, project: &Path, folder: &Path) -> Result<Tree, String> {
    let repo = repo_of(project)?.ok_or_else(|| tr!(no_git_here).to_owned())?;
    checked(&repo.pin())?;
    let folder = folder.real().map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => tr!(worktree_folder_missing, place = folder.display()),
        _ => format!("{}: {err}", folder.display()),
    })?;
    let git_dir = listed(&repo, &folder.join(".git"))?.filter(|_| is_ours(home, &folder));
    let git_dir = git_dir.ok_or_else(|| {
        tr!(
            no_worktree_of,
            place = folder.display(),
            repo = repo.top.display()
        )
    })?;
    let head = glut::repository::small(&git_dir.join("HEAD")).unwrap_or_default();
    let on = head.trim().strip_prefix("ref: refs/heads/");
    let own = |branch: &&str| {
        Some(OsStr::new(&place_name(&repo, branch))) == folder.file_name()
            && made_on(&git_dir, branch)
    };
    let branches = git(
        &repo.pin(),
        &["for-each-ref", "--format=%(refname)", "refs/heads/"],
    )?;
    let branches = branches
        .lines()
        .filter_map(|name| name.strip_prefix("refs/heads/"));
    let branch = on
        .filter(own)
        .or_else(|| branches.into_iter().find(own))
        .or(on)
        .ok_or_else(|| tr!(worktree_branch_gone).to_owned())?
        .to_owned();
    plain_branch(&repo, &branch)?;
    let into = git(&repo.pin(), &["symbolic-ref", "--quiet", "--short", "HEAD"]).ok();
    if let Some(into) = &into {
        plain_branch(&repo, into)?;
    }
    let tree = Tree {
        place: folder,
        branch,
        git_dir,
        repo,
        into,
        cloned: false,
    };
    // The worktree's own config is read too before git runs there.
    checked(&tree.pin())?;
    Ok(tree)
}

/// The git folder `repo` keeps for the worktree whose `.git` file is `dot_git`: by the repository's own record, not by
/// what that file says — an agent may write it.
fn listed(repo: &Repo, dot_git: &Path) -> Result<Option<PathBuf>, String> {
    let kept = repo.common.join("worktrees");
    let dirs = match std::fs::read_dir(&kept) {
        Ok(dirs) => dirs,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("{}: {err}", repo.common.display())),
    };
    Ok(dirs
        .flatten()
        .map(|entry| entry.path())
        .find(|dir| {
            glut::repository::small(&dir.join("gitdir")).is_some_and(|gitdir| {
                glut::paths::named_in(dir, gitdir.trim())
                    .is_some_and(|at| at.real().is_ok_and(|at| at == dot_git))
            })
        })
        .and_then(|dir| dir.real().ok())
        .filter(|dir| dir.starts_with(&kept)))
}

/// `base`, or `base-2`, `base-3`, …: the first no branch of `repo` has yet.
fn free_branch(repo: &Repo, base: &str) -> String {
    let taken = |name: &str| {
        git(
            &repo.pin(),
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("refs/heads/{name}"),
            ],
        )
        .is_ok()
    };
    if !taken(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|name| !taken(name))
        .unwrap_or_else(|| base.to_owned())
}

/// Whether `branch` is a name Glut makes a worktree on: plain ASCII (no character that turns or hides text), and one
/// git takes.
fn plain_branch(repo: &Repo, branch: &str) -> Result<(), String> {
    // A leading `-` would reach git as an option (`worktree add -b` passes it on without `--`).
    let plain = !branch.is_empty()
        && !branch.starts_with('-')
        && branch != "@"
        && branch.chars().all(|c| c.is_ascii_graphic());
    if !plain
        || git(
            &repo.pin(),
            &["check-ref-format", &format!("refs/heads/{branch}")],
        )
        .is_err()
    {
        return Err(tr!(bad_branch, branch = crate::text::clean(branch)));
    }
    Ok(())
}

/// Makes a worktree of `repo` on the new branch `branch`, from where `repo`'s folder is, below `home`.
///
/// # Errors
///
/// A message when the repository's config could run a program, the name is no branch name, or git refuses (the
/// branch exists, the place is taken).
pub fn add(home: &Path, repo: &Repo, branch: &str) -> Result<Tree, String> {
    checked(&repo.pin())?;
    plain_branch(repo, branch)?;
    let dir = home.join(DIR);
    let place = place_of(home, repo, branch);
    if place.exists() {
        return Err(tr!(there_already, place = place.display()));
    }
    own_dir(&dir)?;
    let into = git(&repo.pin(), &["symbolic-ref", "--quiet", "--short", "HEAD"]).ok();
    let place_text = place.to_string_lossy().into_owned();
    git(
        &repo.pin(),
        &["worktree", "add", "-b", branch, "--", &place_text],
    )?;
    // The worktree's own git folder, read from the `.git` file just written: nothing else has touched it yet.
    let git_dir = git_in(
        &place,
        &["rev-parse", "--path-format=absolute", "--git-dir"],
    )
    .ok()
    .and_then(|dir| PathBuf::from(dir).real().ok())
    .filter(|dir| dir.starts_with(repo.common.join("worktrees")));
    let Some(git_dir) = git_dir else {
        let _ = git(
            &repo.pin(),
            &["worktree", "remove", "--force", "--", &place_text],
        );
        let _ = git(&repo.pin(), &["branch", "-D", branch]);
        return Err(tr!(worktree_misplaced).into());
    };
    // Without it the folder's name says the branch, as it did before.
    let _ = std::fs::write(git_dir.join(MADE_ON), branch);
    Ok(Tree {
        // The owner's `~/.glut` may be a link of theirs: a session begins where it really lies.
        place: place.opened().unwrap_or(place),
        branch: branch.to_owned(),
        git_dir,
        repo: repo.clone(),
        into,
        cloned: false,
    })
}

/// An arena model's own repository (T61): a copy of `repo`'s current branch (over `file://`: only what it reaches, no
/// `origin`, no borrowed objects — the owner's repository stays hidden from the model) on `branch` from its `HEAD`,
/// with refs, index, stash and history of its own. Glut's own git over it never uses that git folder, which the model
/// writes: it works in a store of Glut's beside it (`<place>.store`, a bare repository in `~/.glut`, which no sandboxed
/// command reads), whose objects borrow the owner's and whose index follows the model's files — so what Glut snapshots,
/// shows and applies is hashed by Glut alone, never read through a link or an object the model planted.
///
/// # Errors
///
/// A message when the repository's config could run a program, a name is no branch name, the place is taken, or git
/// fails.
pub fn clone_for_arena(home: &Path, repo: &Repo, branch: &str) -> Result<Tree, String> {
    checked(&repo.pin())?;
    plain_branch(repo, branch)?;
    let name = repo
        .top
        .file_name()
        .map_or("repo".into(), |name| name.to_string_lossy());
    let dir = home.join(DIR);
    let place = dir.join(format!("{name}-{}", branch.replace('/', "-")));
    let store = store_of(&place);
    if place.exists() || store.exists() {
        return Err(tr!(there_already, place = place.display()));
    }
    own_dir(&dir)?;
    let into = git(&repo.pin(), &["symbolic-ref", "--quiet", "--short", "HEAD"]).ok();
    let head = git(&repo.pin(), &["rev-parse", "--verify", "HEAD^{commit}"])?;
    let outside = |args: &[&std::ffi::OsStr]| {
        let mut command = glut::programs::own("git", &repo.top);
        command.current_dir(&dir);
        scrub(&mut command);
        command
            .env("GIT_CONFIG_GLOBAL", glut::own::nowhere())
            .env("GIT_CONFIG_SYSTEM", glut::own::nowhere())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(args);
        run(command, TIMEOUT_CHANGING)
    };
    // Over `file://`, not a plain path: only what the branch reaches travels — no object no ref holds (a secret staged
    // and taken back, a dropped stash), no other branch, no borrowed object store.
    let mut source = std::ffi::OsString::from("file://");
    source.push(&repo.top);
    let made = (|| {
        outside(&[
            "-c".as_ref(),
            "protocol.file.allow=always".as_ref(),
            "clone".as_ref(),
            "--single-branch".as_ref(),
            "--no-tags".as_ref(),
            "--no-checkout".as_ref(),
            "--quiet".as_ref(),
            "--".as_ref(),
            source.as_os_str(),
            place.as_os_str(),
        ])?;
        outside(&[
            "init".as_ref(),
            "--bare".as_ref(),
            "--quiet".as_ref(),
            store.as_os_str(),
        ])?;
        let place = place.real().map_err(|err| err.to_string())?;
        let store = store.real().map_err(|err| err.to_string())?;
        let own = place.join(".git");
        let model = Pin {
            work_tree: &place,
            git_dir: &own,
            common: &own,
        };
        git_alone_text(&model, &["remote", "remove", "origin"])?;
        let ours = Pin {
            work_tree: &store,
            git_dir: &store,
            common: &store,
        };
        for set in line_ends(&repo.pin()) {
            let (key, value) = set.split_once('=').unwrap_or((set.as_str(), ""));
            for copy in [&model, &ours] {
                git_alone_text(copy, &["config", key, value])?;
            }
        }
        git_alone_text(&model, &["checkout", "--quiet", "-b", branch, &head])?;
        own_dir(&place.join(".git").join(PRIVATE_HOME))?;
        // Glut's store reads the owner's objects and starts from the files as checked out.
        std::fs::write(
            store.join("objects/info/alternates"),
            format!("{}\n", repo.common.join("objects").display()),
        )
        .map_err(|err| err.to_string())?;
        // What the owner's own exclude file keeps out of git, the copy and the store keep out too: a worktree shared
        // it, and a model's file the owner ignores must not come back in a take.
        let exclude = repo.common.join("info/exclude");
        if !glut::paths::leads_elsewhere(&exclude)
            && let Ok(exclude) = std::fs::read(exclude)
        {
            let _ = std::fs::write(own.join("info/exclude"), &exclude);
            let _ = std::fs::write(store.join("info/exclude"), exclude);
        }
        let tree = Tree {
            place,
            branch: branch.to_owned(),
            git_dir: store,
            repo: repo.clone(),
            into,
            cloned: true,
        };
        git_alone_text(&tree.pin(), &["read-tree", &head])?;
        git_alone_text(&tree.pin(), &["update-ref", CLONED_AT, &head])?;
        Ok(tree)
    })();
    if made.is_err() {
        let _ = remove_writable(&place);
        let _ = remove_writable(&store);
    }
    made
}

/// The commit a copy was made from, in Glut's store of it: which submodules are the project's own ([`add_all`]).
const CLONED_AT: &str = "refs/glut/cloned-at";

/// Where Glut keeps its store beside an arena's copy at `place` ([`clone_for_arena`]).
fn store_of(place: &Path) -> PathBuf {
    let mut name = place.file_name().unwrap_or_default().to_os_string();
    name.push(".store");
    place.with_file_name(name)
}

/// The file in a copy's store that says it is a subagent's (#135): locked for as long as a Glut keeps the copy.
const SUBAGENTS: &str = "glut-subagent";

/// Marks `tree`, a copy made for a subagent, as this program's until the file is dropped: one that nobody holds any
/// more was left behind by a Glut that ended all at once ([`unheld`]). `None` where no lock can be kept: then
/// nothing takes it for one.
pub fn hold(tree: &Tree) -> Option<File> {
    let file = crate::held::open(&store_of(&tree.place).join(SUBAGENTS), true)?;
    glut::lock::take(&file).ok()?;
    Some(file)
}

/// A copy of a subagent's that no Glut holds any more: nobody can take over what lies in it.
pub struct Unheld {
    place: PathBuf,
    /// Held meanwhile, for two passes over the same.
    _held: File,
}

impl Unheld {
    pub fn bytes(&self) -> u64 {
        glut::clean::size_of(&self.place) + glut::clean::size_of(&store_of(&self.place))
    }

    /// Removes it, and Glut's store of it.
    ///
    /// # Errors
    ///
    /// What could not be removed.
    pub fn remove(self) -> Result<(), String> {
        // The store last: it says what the folder is, should this end halfway.
        for folder in [self.place.clone(), store_of(&self.place)] {
            remove_writable(&folder).map_err(|err| format!("{}: {err}", folder.display()))?;
        }
        Ok(())
    }
}

/// The copies below `home` that subagents left behind ([`hold`]), those younger than `grace` left alone.
pub fn unheld(home: &Path, grace: Duration, now: SystemTime) -> Vec<Unheld> {
    let entries = std::fs::read_dir(home.join(DIR));
    let stores = entries.into_iter().flatten().flatten().filter(|entry| {
        // A link leads elsewhere: nothing there is Glut's.
        entry.file_type().is_ok_and(|kind| kind.is_dir())
    });
    stores
        .filter_map(|store| {
            let name = store.file_name().into_string().ok()?;
            let place = store.path().with_file_name(name.strip_suffix(".store")?);
            // A branch may be called so too, and its worktree hold a file of that name: only Glut's own store, a bare
            // one that borrows the repository's objects, says that the folder beside it may go.
            let has = |part: &str| std::fs::symlink_metadata(store.path().join(part)).is_ok();
            if has(".git") || !has("HEAD") || !has("objects/info/alternates") {
                return None;
            }
            let held = crate::held::open(&store.path().join(SUBAGENTS), false)?;
            let made = held.metadata().and_then(|meta| meta.modified()).ok()?;
            let old = now.duration_since(made).is_ok_and(|age| age >= grace);
            (old && glut::lock::take(&held).is_ok()).then_some(Unheld { place, _held: held })
        })
        .collect()
}

/// `dir` removed with everything in it, its folders made writable first where a tool left them read-only (Go's module
/// cache) — links never followed, so nothing outside it changes.
fn remove_writable(dir: &Path) -> std::io::Result<()> {
    if std::fs::remove_dir_all(dir).is_ok() || !dir.exists() {
        return Ok(());
    }
    // Nor does macOS remove what a command locked (`chflags uchg`), its owner's or not; links keep where they lead.
    #[cfg(target_os = "macos")]
    let _ = Command::new("/usr/bin/chflags")
        .args(["-R", "nouchg,nouappnd"])
        .arg(dir)
        .stdin(Stdio::null())
        .output();
    let mut left = vec![dir.to_path_buf()];
    while let Some(folder) = left.pop() {
        let meta = std::fs::symlink_metadata(&folder)?;
        if !meta.is_dir() {
            continue;
        }
        let _ = glut::own::make_dir_closed(&folder);
        for entry in std::fs::read_dir(&folder)?.flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                left.push(entry.path());
            }
        }
    }
    std::fs::remove_dir_all(dir)
}

/// A folder of the owner's alone, made with its parents where missing; one made before is closed to others too.
fn own_dir(dir: &Path) -> Result<(), String> {
    glut::own::make_dir_closed(dir).map_err(|err| format!("{}: {err}", dir.display()))
}

/// The worktree Glut made for `branch` of `repo` before (TUI9e, a layout kept for the next start), found again: its
/// place is where [`add`] puts it below `home` — never a path read from a file — and its own git folder the one the
/// repository lists for that place, not what the worktree's `.git` file (an agent's to write) says. `into` is the
/// branch a take-over merges into, as kept.
///
/// # Errors
///
/// A message when the repository's config could run a program, a name is no branch name, or the worktree is gone,
/// not the repository's, or on another branch.
pub fn reopen(
    home: &Path,
    repo: &Repo,
    branch: &str,
    into: Option<String>,
) -> Result<Tree, String> {
    checked(&repo.pin())?;
    plain_branch(repo, branch)?;
    if let Some(into) = &into {
        plain_branch(repo, into)?;
    }
    let place = place_of(home, repo, branch);
    let place = place
        .real()
        .map_err(|_| tr!(worktree_of_gone, branch = branch, place = place.display()))?;
    // Where Glut keeps worktrees, a link at the place not followed out of it.
    let root = home.join(DIR).real().map_err(|err| err.to_string())?;
    if !place.starts_with(&root) {
        return Err(tr!(not_glut_place, place = place.display()));
    }
    let Some(git_dir) = listed(repo, &place.join(".git"))? else {
        return Err(tr!(
            no_worktree_of,
            place = place.display(),
            repo = repo.top.display()
        ));
    };
    let tree = Tree {
        place,
        branch: branch.to_owned(),
        git_dir,
        repo: repo.clone(),
        into,
        cloned: false,
    };
    // The worktree's own config is read too before git runs there.
    checked(&tree.pin())?;
    let on = git(&tree.pin(), &["symbolic-ref", "--quiet", "--short", "HEAD"]).unwrap_or_default();
    if on != branch {
        return Err(tr!(worktree_other_branch, branch = branch));
    }
    Ok(tree)
}

/// What `tree` holds beside the branch its repository's folder is on.
///
/// # Errors
///
/// Git could not say — which a discard must read as work it would lose.
pub fn standing(tree: &Tree) -> Result<Standing, String> {
    let (files, ahead, beside) = held(tree)?;
    Ok(Standing {
        uncommitted: files.len(),
        ahead: ahead + beside,
    })
}

/// What nobody committed in `tree`, how many commits its branch has that the repository's branch has not, and how many
/// were made there beside its branch — on a detached head, or on another one checked out.
fn held(tree: &Tree) -> Result<(Vec<String>, usize, usize), String> {
    let there = tree.place.exists();
    let files = if there {
        checked(&tree.pin())?;
        let mut files = open_files(&tree.pin())?;
        // What changed in a submodule's files is not looked at: one that has any counts as work of somebody's.
        for path in submodules(&tree.pin(), &["ls-files", "--stage", "-z"])? {
            let path = String::from_utf8_lossy(&path.1).into_owned();
            let stands = std::fs::symlink_metadata(tree.place.join(&path).join(".git")).is_ok();
            if stands && !files.contains(&path) {
                files.push(path);
            }
        }
        files
    } else {
        Vec::new()
    };
    let count = |pin: &Pin, range: &str| -> Result<usize, String> {
        git(pin, &["rev-list", "--count", "--end-of-options", range])?
            .parse()
            .map_err(|_| tr!(git_no_number).to_owned())
    };
    let ahead = count(
        &tree.repo.pin(),
        &format!("HEAD..refs/heads/{}", tree.branch),
    )?;
    let beside = if there {
        count(&tree.pin(), &format!("refs/heads/{}..HEAD", tree.branch))?
    } else {
        0
    };
    Ok((files, ahead, beside))
}

/// The branch checked out in `tree`'s folder; none on a detached head.
fn checked_out(tree: &Tree) -> Option<String> {
    git(&tree.pin(), &["symbolic-ref", "--quiet", "--short", "HEAD"]).ok()
}

/// All the owner has to know of `tree` before it goes, or its work is taken over.
///
/// # Errors
///
/// Git could not say.
pub fn look(tree: &Tree) -> Result<Look, String> {
    let (files, ahead, beside) = held(tree)?;
    let on = checked_out(tree);
    let strayed = (on.as_ref() != Some(&tree.branch))
        .then(|| on.clone().unwrap_or_else(|| tr!(no_branch).to_owned()));
    // A branch that stays keeps its commits: the owner's own, or another one checked out there.
    let lost = Standing {
        uncommitted: files.len(),
        ahead: if tree.has_own_branch() { ahead } else { 0 }
            + if on.is_none() { beside } else { 0 },
    };
    let ignored = git(
        &tree.pin(),
        &[
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
            "--no-empty-directory",
            "-z",
        ],
    )?;
    let ignored: Vec<String> = ignored
        .split('\0')
        .filter(|path| !path.is_empty() && !path.to_lowercase().ends_with(".ds_store"))
        .filter(|path| !LEFT_BEHIND.iter().any(|(kind, _)| left_behind(kind, path)))
        .map(crate::text::clean)
        .collect();
    let mut mark = DefaultHasher::new();
    for (pin, name) in [
        (tree.pin(), "HEAD".to_owned()),
        (tree.repo.pin(), format!("refs/heads/{}", tree.branch)),
    ] {
        git(&pin, &["rev-parse", "--verify", "--end-of-options", &name])?.hash(&mut mark);
    }
    for path in &files {
        path.hash(&mut mark);
        // Written once more it is another file, though the count stays.
        if let Ok(kept) = std::fs::symlink_metadata(tree.place.join(path)) {
            (kept.len(), kept.modified().ok()).hash(&mut mark);
        }
    }
    (&on, &ignored).hash(&mut mark);
    Ok(Look {
        standing: Standing {
            uncommitted: files.len(),
            ahead: ahead + beside,
        },
        lost,
        strayed,
        ignored,
        mark: mark.finish(),
    })
}

/// Whether a path in a merge is one a model may not bring into the owner's folder: what the sandbox keeps a command
/// from making there, or one of [`MORE_NAMES`] — at any depth and in any case, as the owner's disk does not tell
/// `.Claude` from `.claude`.
fn protected(path: &str) -> bool {
    glut::sandbox::keeps_out(path)
        || path
            .split('/')
            .any(|part| MORE_NAMES.contains(&glut::sandbox::folded(part).as_str()))
}

/// The entries of one of git's `-z` lists of names.
fn names(list: &str) -> Vec<&str> {
    list.split('\0').filter(|path| !path.is_empty()).collect()
}

/// What a change leaves at a path: git's mode and the id of its content, `None` where nothing stands there any more.
struct Change {
    path: String,
    /// Nothing stood there before.
    new: bool,
    now: Option<(String, String)>,
}

/// What differs between the two sides git's `diff` is told of by `sides`.
fn differs(pin: &Pin, sides: &[&str]) -> Result<Vec<Change>, String> {
    let ask: Vec<&str> = RAW_DIFF.iter().chain(sides).copied().collect();
    changes_of(&git(pin, &ask)?)
}

/// Asks for what [`changes_of`] reads.
const RAW_DIFF: [&str; 5] = ["diff", "--raw", "-z", "--no-renames", "--no-abbrev"];

/// The changes git `said` of, asked by [`RAW_DIFF`].
fn changes_of(said: &str) -> Result<Vec<Change>, String> {
    // `:<mode> <mode> <id> <id> <letter>`, then its path.
    let entries = names(said);
    entries
        .chunks(2)
        .map(|entry| {
            let [what, path] = entry else {
                return Err(format!("git diff: {}", crate::text::clean(said)));
            };
            let parts: Vec<&str> = what.trim_start_matches(':').splitn(5, ' ').collect();
            let [before, mode, _, id, _] = parts[..] else {
                return Err(format!("git diff: {}", crate::text::clean(what)));
            };
            let none = |mode: &str| mode.bytes().all(|digit| digit == b'0');
            Ok(Change {
                path: (*path).to_owned(),
                new: none(before),
                now: (!none(mode)).then(|| (mode.to_owned(), id.to_owned())),
            })
        })
        .collect()
}

/// What of `changes` a model may not bring into the owner's folder, where `all` stands afterwards: a [`protected`]
/// name, a link that leads out of the folder or to such a name, and what makes a folder a repository.
fn kept_out(repo: &Repo, changes: &[Change], all: &[&str]) -> Result<Vec<String>, String> {
    let mut found: Vec<String> = changes
        .iter()
        .filter(|change| protected(&change.path))
        .map(|change| change.path.clone())
        .collect();
    let links: Vec<(&str, &str)> = changes
        .iter()
        .filter_map(|change| match &change.now {
            Some((mode, id)) if mode == LINK => Some((change.path.as_str(), id.as_str())),
            _ => None,
        })
        .collect();
    let leads = contents(&repo.pin(), links.iter().map(|(_, id)| *id))?;
    for ((path, _), to) in links.into_iter().zip(leads) {
        if leads_out(path, &String::from_utf8_lossy(&to)) {
            found.push(path.to_owned());
        }
    }
    let brought: Vec<&str> = changes
        .iter()
        .filter(|change| change.now.is_some())
        .map(|change| change.path.as_str())
        .collect();
    found.extend(made_repositories(&repo.top, &brought, all));
    Ok(found.iter().map(|path| crate::text::clean(path)).collect())
}

/// What git holds under `ids`, one after the other.
fn contents<'a>(pin: &Pin, ids: impl Iterator<Item = &'a str>) -> Result<Vec<Vec<u8>>, String> {
    contents_up_to(pin, ids, MOST_OUTPUT)
}

/// [`contents`], where git answers with at most `most` bytes.
fn contents_up_to<'a>(
    pin: &Pin,
    ids: impl Iterator<Item = &'a str>,
    most: u64,
) -> Result<Vec<Vec<u8>>, String> {
    let ask: String = ids.map(|id| format!("{id}\n")).collect();
    let count = ask.lines().count();
    if count == 0 {
        return Ok(Vec::new());
    }
    let (command, limit) = alone(pin, &["cat-file", "--batch"]);
    let said = run_up_to(command, limit, Some(ask.into_bytes()), most)?;
    let unread = || "git cat-file".to_owned();
    let mut rest = said.as_slice();
    let mut all = Vec::new();
    for _ in 0..count {
        // `<id> blob <size>`, its bytes, a line's end.
        let line = rest
            .iter()
            .position(|byte| *byte == b'\n')
            .ok_or_else(unread)?;
        let head = String::from_utf8_lossy(&rest[..line]);
        let size: usize = head
            .rsplit(' ')
            .next()
            .and_then(|size| size.parse().ok())
            .ok_or_else(unread)?;
        let from = line + 1;
        all.push(rest.get(from..from + size).ok_or_else(unread)?.to_vec());
        rest = rest.get(from + size + 1..).unwrap_or_default();
    }
    Ok(all)
}

/// Whether the link at `path` to `to` leads out of the folder both are read in, or to a [`protected`] name. A `..` that
/// follows a name counts as out: that name may be another link.
fn leads_out(path: &str, to: &str) -> bool {
    // On Windows a link's `\` parts names as `/` does.
    let to = &*glut::paths::slashed(to);
    if glut::paths::is_full(to) || glut::paths::is_read_otherwise(to) {
        return true;
    }
    let mut at: Vec<&str> = path.split('/').collect();
    at.pop();
    let mut named = false;
    for part in to.split('/').filter(|part| *part != ".") {
        match part {
            "" => {}
            ".." if named || at.pop().is_none() => return true,
            ".." => {}
            name => {
                at.push(name);
                named = true;
            }
        }
    }
    protected(&at.join("/"))
}

/// `path` as the owner's disk compares it: APFS tells neither the cases nor the two ways to write an accent apart. For
/// comparing only.
fn as_the_disk_reads(path: &str) -> String {
    if path.is_ascii() {
        return path.to_ascii_lowercase();
    }
    let nfd = DecomposingNormalizerBorrowed::new_nfd();
    let folded = glut::sandbox::folded(&nfd.normalize(path));
    nfd.normalize(&folded).into_owned()
}

/// Of the paths `brought` into the folder at `top`, those that make a folder one git takes for a repository though it
/// is not named `.git`, whose `config` it would run: by what stands there with them (`all`) and what lies there
/// already.
fn made_repositories(top: &Path, brought: &[&str], all: &[&str]) -> Vec<String> {
    const PARTS: [&str; 4] = ["head", "objects", "refs", "commondir"];
    let mut folders: HashMap<String, (&str, [bool; 4])> = HashMap::new();
    for path in brought {
        for (end, _) in path.match_indices('/') {
            let folder = &path[..end];
            let there = |part: &str| std::fs::symlink_metadata(top.join(folder).join(part)).is_ok();
            folders
                .entry(as_the_disk_reads(folder))
                .or_insert_with(|| (path, ["HEAD", "objects", "refs", "commondir"].map(there)));
        }
    }
    for path in all {
        let path = as_the_disk_reads(path);
        for (end, _) in path.match_indices('/') {
            if let Some((_, has)) = folders.get_mut(&path[..end]) {
                let part = path[end + 1..].split('/').next().unwrap_or_default();
                for (known, has) in PARTS.iter().zip(has) {
                    *has |= *known == part;
                }
            }
        }
    }
    let mut made: Vec<String> = folders
        .into_values()
        .filter(|(_, [head, objects, refs, common])| *head && (*common || *objects && *refs))
        .map(|(path, _)| path.to_owned())
        .collect();
    made.sort();
    made.dedup();
    made
}

/// What of the owner's lies where a merge would put `brought`, though git does not hold it: it takes what is ignored
/// for something it may overwrite.
fn overwritten(repo: &Repo, brought: &[&str]) -> Result<Vec<String>, String> {
    let mut there = Vec::new();
    for path in brought {
        let mut at = repo.top.clone();
        let mut parts = path.split('/').peekable();
        let mut shown = String::new();
        while let Some(part) = parts.next() {
            // As the disk spells it: git compares the letters.
            let Some(name) = spelled(&at, part) else {
                break;
            };
            at.push(&name);
            shown.push_str(if shown.is_empty() { "" } else { "/" });
            shown.push_str(&name);
            if parts.peek().is_none() || !at.is_dir() || at.is_symlink() {
                there.push(shown);
                break;
            }
        }
    }
    there.sort();
    there.dedup();
    let mut own = Vec::new();
    for some in there.chunks(MOST_ASKED_AT_ONCE) {
        let mut ask = vec!["--literal-pathspecs", "ls-files", "--others", "-z", "--"];
        ask.extend(some.iter().map(String::as_str));
        let said = git_alone_there(&repo.pin(), &ask, None)?;
        let said = String::from_utf8_lossy(&said);
        own.extend(names(&said).into_iter().map(crate::text::clean));
    }
    Ok(own)
}

/// How the entry `name` opens in `folder` is written there; `None` where it opens none.
fn spelled(folder: &Path, name: &str) -> Option<String> {
    let opened = folder.join(name);
    std::fs::symlink_metadata(&opened).ok()?;
    let read = as_the_disk_reads(name);
    let (mut folded, mut same) = (None, None);
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let written = entry.file_name().to_string_lossy().into_owned();
        if written == name {
            return Some(written);
        }
        if as_the_disk_reads(&written) == read {
            folded = Some(written);
        } else if glut::own::is_same(&entry.path(), &opened) {
            // Read alike by the disk in a way Glut does not know: it is the same file.
            same = Some(written);
        }
    }
    folded.or(same).or_else(|| Some(name.to_owned()))
}

/// Refuses protected paths, naming the first few.
fn refuse_protected(branch: &str, found: &[String]) -> Result<(), String> {
    if found.is_empty() {
        return Ok(());
    }
    let shown: Vec<&str> = found.iter().take(3).map(String::as_str).collect();
    Err(tr!(
        protected_changes,
        branch = branch,
        files = shown.join(", ")
    ))
}

/// Merges `tree`'s branch into the branch its repository's folder was on when the worktree was made, then removes
/// the worktree and the branch. Only with everything committed on both sides, that folder still on that branch with no
/// merge of its own under way, nothing protected among the changes and no conflict: else nothing changes and the
/// message says what was in the way.
///
/// # Errors
///
/// What stood in the way.
pub fn take_over(tree: &Tree) -> Result<String, Stopped> {
    let repo = tree.repo.pin();
    checked(&repo)?;
    let Some(into) = &tree.into else {
        return Err(tr!(repo_no_branch).into());
    };
    let now = git(&repo, &["symbolic-ref", "--quiet", "--short", "HEAD"]).unwrap_or_default();
    if &now != into {
        let now = if now.is_empty() { tr!(no_branch) } else { &now };
        return Err(tr!(repo_other_branch, now = now, into = into).into());
    }
    if standing(tree)?.uncommitted > 0 {
        return Err(tr!(tree_uncommitted, branch = tree.branch).into());
    }
    // Its branch alone is merged: what was committed beside it would be left behind.
    if checked_out(tree).as_ref() != Some(&tree.branch) {
        return Err(tr!(worktree_other_branch, branch = tree.branch).into());
    }
    if git(&repo, &["rev-parse", "--quiet", "--verify", "MERGE_HEAD"]).is_ok() {
        return Err(tr!(repo_merging).into());
    }
    // Untracked files in the folder do not stop a merge that does not touch them; git says so when one would.
    let status = ["status", "--porcelain", "--untracked-files=no", NOT_INSIDE];
    if !git(&repo, &status)?.is_empty() {
        return Err(tr!(repo_uncommitted, folder = tree.repo.top.display()).into());
    }
    // Both sides pinned to what they are now: a ref moved by something still running changes nothing below.
    let head = git(
        &repo,
        &["rev-parse", "--verify", "--end-of-options", "HEAD^{commit}"],
    )?;
    let theirs = git(
        &repo,
        &[
            "rev-parse",
            "--verify",
            "--end-of-options",
            &format!("refs/heads/{}^{{commit}}", tree.branch),
        ],
    )?;
    let early = differs(&repo, &["--end-of-options", &format!("{head}...{theirs}")])?;
    let all = git(&repo, &["ls-tree", "-r", "-z", "--name-only", &theirs])?;
    refuse_protected(&tree.branch, &kept_out(&tree.repo, &early, &names(&all))?)?;
    let brought: Vec<&str> = early
        .iter()
        .filter(|change| change.now.is_some())
        .map(|change| change.path.as_str())
        .collect();
    // Git would write through a junction, and delete there, wherever that is.
    let changed = early.iter().map(|change| change.path.as_str());
    let led = glut::junctions::on_the_way(&tree.repo.top, changed);
    let mut own: Vec<String> = led.iter().map(|way| crate::text::clean(way)).collect();
    own.extend(overwritten(&tree.repo, &brought)?);
    if !own.is_empty() {
        return Err(tr!(
            merge_overwrites,
            branch = tree.branch,
            files = first_of(&own)
        )
        .into());
    }
    // Merged without its commit first, then judged by what it really put in the index against the pinned head.
    let merged = git(
        &repo,
        &[
            "merge",
            "--no-commit",
            "--no-ff",
            "--no-verify",
            "--no-autostash",
            "--strategy=ort",
            // Merged by its pinned id, named by its branch as a merge of the branch would be.
            "-m",
            &format!("Merge branch '{}'", tree.branch),
            "--end-of-options",
            &theirs,
        ],
    );
    let take_back = || {
        // Only the merge this call started is taken back.
        if git(&repo, &["rev-parse", "--quiet", "--verify", "MERGE_HEAD"]).is_ok() {
            let _ = git(&repo, &["merge", "--abort"]);
        }
    };
    if let Err(reason) = merged {
        // Git names them where nobody reads: beside its error, not in it.
        let both = ["diff", "--name-only", "--diff-filter=U", NOT_INSIDE, "-z"];
        let conflicts = git(&repo, &both).unwrap_or_default();
        take_back();
        let conflicts: Vec<String> = conflicts
            .split('\0')
            .filter(|path| !path.is_empty())
            .map(crate::text::clean)
            .collect();
        if conflicts.is_empty() {
            return Err(tr!(merge_stopped, reason = reason).into());
        }
        return Err(Stopped {
            says: tr!(merge_conflicts, files = first_of(&conflicts)),
            conflicts,
        });
    }
    let staged = differs(&repo, &["--cached", "--end-of-options", &head]).and_then(|staged| {
        let all = git(&repo, &["ls-files", "-z"])?;
        kept_out(&tree.repo, &staged, &names(&all))
    });
    let staged = match staged {
        Ok(staged) => staged,
        Err(reason) => {
            take_back();
            return Err(tr!(merge_unreadable, reason = reason).into());
        }
    };
    if let Err(refused) = refuse_protected(&tree.branch, &staged) {
        take_back();
        return Err(refused.into());
    }
    if let Err(reason) = git(&repo, &["commit", "--no-edit", "--no-verify"]) {
        take_back();
        return Err(tr!(merge_uncommitted, reason = reason).into());
    }
    remove(tree, false)?;
    Ok(tr!(merged, branch = tree.branch, into = into))
}

/// The first few of `files`, and how many more there are.
pub fn first_of(files: &[String]) -> String {
    const NAMED: usize = 3;
    let named: Vec<String> = files
        .iter()
        .take(NAMED)
        .map(|file| crate::text::cut(file, NAME_CELLS))
        .collect();
    let named = named.join(", ");
    match files.len().saturating_sub(NAMED) {
        0 => named,
        more => tr!(files_and_more, files = named, n = more),
    }
}

/// Removes `tree`, made for a session nobody wrote in, unless something lies there: also what git ignores, which
/// [`remove`] does not ask about.
///
/// # Errors
///
/// That it stays and where, or why it could not go.
pub fn remove_unused(tree: &Tree) -> Result<(), String> {
    if tree.place.exists() && look(tree)?.loses() {
        return Err(tr!(worktree_unused_kept, place = tree.place.display()));
    }
    remove(tree, false)
}

/// Removes `tree`'s worktree and the branch made with it; `force` also when that loses work (the owner said so twice).
/// A worktree folder removed by hand leaves only git's note of it, which goes too.
///
/// # Errors
///
/// Without `force`, work it would lose (or git could not say); git's refusal.
pub fn remove(tree: &Tree, force: bool) -> Result<(), String> {
    // Asked before anything goes: removing the worktree first would leave its branch behind on a refusal.
    if !force {
        match standing(tree) {
            Ok(standing) if !standing.loses_work() => {}
            Ok(standing) => {
                return Err(tr!(
                    tree_holds,
                    branch = tree.branch,
                    held = standing.said()
                ));
            }
            Err(reason) => {
                return Err(tr!(tree_unreadable, branch = tree.branch, reason = reason));
            }
        }
    }
    let repo = tree.repo.pin();
    // An arena's clone holds nothing of the repository's: it goes with its folder, no branch of the owner's beside it.
    if tree.cloned {
        if !tree.place.exists() {
            let store = store_of(&tree.place);
            return remove_writable(&store).map_err(|err| format!("{}: {err}", store.display()));
        }
        let ours = tree.place.real().ok().is_some_and(|place| {
            place
                .parent()
                .is_some_and(|dir| dir.ends_with(DIR) && dir.is_dir())
        });
        if !ours {
            return Err(tr!(not_glut_worktree, place = tree.place.display()));
        }
        remove_writable(&tree.place).map_err(|err| format!("{}: {err}", tree.place.display()))?;
        let store = store_of(&tree.place);
        return remove_writable(&store).map_err(|err| format!("{}: {err}", store.display()));
    }
    // Read before git's folder of the worktree goes, which says it.
    let own_branch = tree.has_own_branch();
    if tree.place.exists() {
        // Only ever a place of Glut's own making.
        let ours = tree.place.real().ok().is_some_and(|place| {
            place
                .parent()
                .is_some_and(|dir| dir.ends_with(DIR) && dir.is_dir())
        });
        if !ours {
            return Err(tr!(not_glut_worktree, place = tree.place.display()));
        }
        // Git empties what a junction leads to, where it empties the folder.
        let ways = glut::junctions::below(&tree.place, &[], usize::MAX)?;
        glut::junctions::remove(&tree.place, &ways)?;
        let place = tree.place.to_string_lossy().into_owned();
        let mut args = vec!["worktree", "remove"];
        if force {
            args.push("--force");
        }
        args.push("--");
        args.push(&place);
        git(&repo, &args)?;
    } else {
        git(&repo, &["worktree", "prune"])?;
    }
    if own_branch {
        let drop = if force { "-D" } else { "-d" };
        git(&repo, &["branch", drop, &tree.branch])?;
    }
    Ok(())
}

/// The most changed and new files an arena's worktree takes over from the owner's folder (T61).
const MIRROR_FILES: usize = 5_000;
/// The largest of them taken over; a bigger one is left out and named.
const MIRROR_FILE_BYTES: u64 = 50 * 1024 * 1024;
/// The most bytes an arena's worktree takes over in all.
const MIRROR_BYTES: u64 = 500 * 1024 * 1024;
/// Git's mode of a link and of a submodule: neither is brought into the owner's folder.
const LINK_MODES: [&str; 2] = [LINK, "160000"];
/// Git's mode of a link.
const LINK: &str = "120000";
/// Names an arena's winner may not bring at any depth (beyond [`protected`]'s): other tools' files that run things
/// where the owner works.
const ARENA_ANY_DEPTH: [&str; 8] = [
    ".nvim.lua",
    ".exrc",
    "mise.toml",
    ".mise.toml",
    ".tool-versions",
    ".github",
    ".pre-commit-config.yaml",
    ".githooks",
];
/// The files that make a folder beside `objects/` or `refs/` a git folder, in lower case.
const GIT_FILES: [&str; 6] = [
    "head",
    "config",
    "packed-refs",
    "commondir",
    "gitdir",
    "config.worktree",
];
/// Endings and names of key files the mirror leaves out beside the `.env` files.
const KEY_ENDINGS: [&str; 6] = [".pem", ".key", ".p12", ".pfx", ".keystore", ".jks"];
const KEY_NAMES: [&str; 4] = ["id_rsa", "id_ed25519", "id_ecdsa", "credentials.json"];

/// What [`mirror`] made of an arena's worktree (T61): the state every model starts from, as git's tree id, and what
/// it left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mirrored {
    pub start: String,
    pub copied: usize,
    pub left_out: Vec<String>,
}

/// What a model changed in its arena worktree since the start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Changes {
    pub files: usize,
    pub added: u64,
    pub removed: u64,
}

/// What taking an arena's winner would write: every file it changes, those of them it deletes, and those it makes
/// executable.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Taking {
    pub files: Vec<String>,
    pub deleted: Vec<String>,
    pub executable: Vec<String>,
    /// The worktree as git's tree id when it was read: what the owner said yes to is what is applied.
    pub now: String,
    /// A path's name holds what the screen would not show as written (a control, bidi or zero-width character): the
    /// names above are cleaned, so a rule judging them would judge another name than git writes (#142).
    pub unclean: bool,
    /// What a build left behind and is not taken (#171): each kind (`__pycache__`) and how many files of it.
    pub left_out: Vec<(String, usize)>,
}

impl Taking {
    /// The files that stand there afterwards.
    pub fn written(&self) -> Vec<String> {
        let stays = |path: &&String| !self.deleted.contains(path);
        self.files.iter().filter(stays).cloned().collect()
    }

    /// What is left out, on one line: `__pycache__ (3), dist (12)`.
    pub fn left_out_line(&self) -> String {
        let kinds = self.left_out.iter();
        let kinds: Vec<String> = kinds
            .map(|(kind, count)| format!("{kind} ({count})"))
            .collect();
        kinds.join(", ")
    }
}

/// What builds and test runs leave in a folder, never taken where the repository keeps nothing of that kind (#171):
/// a name the screen shows, the pathspec git leaves it out by, and whether a path is one.
const LEFT_BEHIND: [(&str, &str); 6] = [
    ("__pycache__", ":(exclude,glob)**/__pycache__/**"),
    ("*.pyc", ":(exclude,glob)**/*.pyc"),
    ("node_modules", ":(exclude,glob)**/node_modules/**"),
    ("target", ":(exclude,glob)**/target/**"),
    (".pytest_cache", ":(exclude,glob)**/.pytest_cache/**"),
    ("dist", ":(exclude,glob)**/dist/**"),
];

/// Whether `path` is of the kind `name` of [`LEFT_BEHIND`]: a file ending so, or one inside a folder of that name —
/// in any case, as git's pathspec may match on a volume that folds case (`Dist/` is a `dist` the repository keeps).
fn left_behind(name: &str, path: &str) -> bool {
    let path = path.to_lowercase();
    let path = path.as_str();
    match name.strip_prefix('*') {
        Some(ending) => path.ends_with(ending),
        None => {
            let parts: Vec<&str> = path.split('/').collect();
            parts[..parts.len().saturating_sub(1)].contains(&name)
        }
    }
}

/// The kinds of [`LEFT_BEHIND`] a change from `start` to `now` adds files of while `start` holds none of them — what
/// a build left, not what the project keeps —, each with its count.
fn left_out(
    tree: &Tree,
    start: &str,
    now: &str,
) -> Result<Vec<(&'static str, &'static str, usize)>, String> {
    let names = |args: &[&str]| -> Result<Vec<String>, String> {
        let out = git_alone(&tree.objects_pin(), args, None)?;
        Ok(out
            .split(|byte| *byte == 0)
            .filter(|entry| !entry.is_empty())
            .map(|entry| String::from_utf8_lossy(entry).into_owned())
            .collect())
    };
    let added = names(&[
        "diff",
        "--name-only",
        "--no-renames",
        "--diff-filter=A",
        "-z",
        "--end-of-options",
        start,
        now,
    ])?;
    if !LEFT_BEHIND
        .iter()
        .any(|(name, _)| added.iter().any(|path| left_behind(name, path)))
    {
        return Ok(Vec::new());
    }
    let kept = names(&[
        "ls-tree",
        "-r",
        "--name-only",
        "-z",
        "--end-of-options",
        start,
    ])?;
    Ok(LEFT_BEHIND
        .iter()
        .filter(|(name, _)| !kept.iter().any(|path| left_behind(name, path)))
        .filter_map(|(name, spec)| {
            let count = added.iter().filter(|path| left_behind(name, path)).count();
            (count > 0).then_some((*name, *spec, count))
        })
        .collect())
}

/// Whether `name` is one of the `.env` files the sandbox keeps from every command (`sandbox::scan`'s list).
fn secret_name(name: &str) -> bool {
    glut::sandbox::scan::is_env(name)
}

/// Whether `name` looks like a key or a credential file, which an arena's models, with the network open, never get.
fn key_name(name: &str) -> bool {
    let name = name.to_lowercase();
    secret_name(&name)
        || KEY_NAMES
            .iter()
            .any(|key| name == *key || name.starts_with(&format!("{key}.")))
        || KEY_ENDINGS.iter().any(|ending| name.ends_with(ending))
}

/// Whether git's `path` stays below the folder it is read in: no empty, `.` or `..` part, not absolute, nor one the
/// system reads as another.
fn plain_relative(path: &str) -> bool {
    !path.starts_with('/')
        && !glut::paths::is_read_otherwise(path)
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// The folders above `path` in `top`, made where missing; `false` where one is a link or no folder, which a copy
/// must not go through.
fn plain_parents(top: &Path, path: &str, make: bool) -> bool {
    let mut at = top.to_path_buf();
    let parts: Vec<&str> = path.split('/').collect();
    for part in &parts[..parts.len().saturating_sub(1)] {
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            Ok(meta) if meta.is_dir() => {}
            Err(err) if make && err.kind() == std::io::ErrorKind::NotFound => {
                if std::fs::create_dir(&at).is_err() {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

/// Copies the owner's `from` to the new worktree's `to` without following a link on either side: `from` opened as
/// the file it is ([`glut::own::open_below`]), `to` written only where nothing or a plain file stands. The bytes copied, or
/// `None` where it is no plain file within `room`.
fn copy_plain(top: &Path, place: &Path, path: &str, room: u64) -> Option<u64> {
    let mut from = glut::own::open_below(top, path)?;
    let meta = from.metadata().ok()?;
    if !meta.is_file() || meta.len() > MIRROR_FILE_BYTES || meta.len() > room {
        return None;
    }
    if !plain_parents(place, path, true) {
        return None;
    }
    let to = place.join(path);
    if std::fs::symlink_metadata(&to).is_ok_and(|there| !there.is_file()) {
        return None;
    }
    let mut options = glut::own::options();
    options.write(true).create(true).truncate(true);
    let mut out = glut::own::open(&to, &options).ok()?;
    let copied = std::io::copy(&mut (&mut from).take(meta.len()), &mut out).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = meta.permissions().mode() & 0o755;
        let _ = out.set_permissions(std::fs::Permissions::from_mode(mode));
    }
    Some(copied)
}

/// The owner's `HEAD` now, as a commit id: an arena takes a winner only while it has not moved.
///
/// # Errors
///
/// Git's refusal (a repository without a commit).
pub fn head(repo: &Repo) -> Result<String, String> {
    git(
        &repo.pin(),
        &["rev-parse", "--verify", "--end-of-options", "HEAD^{commit}"],
    )
}

/// Every changed, deleted and new file of `repo` that git does not ignore, as git wrote their names: a name's leading
/// space or bytes no UTF-8 holds stay as they are.
fn not_committed(repo: &Pin) -> Result<Vec<Vec<u8>>, String> {
    let changed = [
        "diff",
        "--name-only",
        "-z",
        "--no-renames",
        NOT_INSIDE,
        "HEAD",
    ];
    let changed = git_bytes(repo, &changed)?;
    let untracked = git_bytes(repo, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    let paths = [changed, untracked].concat();
    let paths = paths.split(|byte| *byte == 0);
    Ok(paths
        .filter(|path| !path.is_empty())
        .map(<[u8]>::to_vec)
        .collect())
}

/// How the owner's folder stands, for whoever asks later whether it changed: its commit, and every file that is not as
/// that has it, by its size and its time. Blocks: git runs.
///
/// # Errors
///
/// Git's refusal (a repository without a commit).
pub fn stands_as(repo: &Repo) -> Result<String, String> {
    use std::hash::{Hash, Hasher};
    let head = head(repo)?;
    let mut files = std::collections::hash_map::DefaultHasher::new();
    for path in not_committed(&repo.pin())? {
        path.hash(&mut files);
        let path = String::from_utf8_lossy(&path);
        if let Ok(meta) = std::fs::symlink_metadata(repo.top.join(&*path)) {
            (meta.len(), meta.modified().ok()).hash(&mut files);
        }
    }
    Ok(format!("{head} {:x}", files.finish()))
}

/// Whether a copy of `repo` could be given what stands in it now ([`mirror`]) and would hold `cwd`: a folder git keeps
/// nothing of is in no copy. Blocks: git runs.
pub fn mirrors(repo: &Repo, cwd: &Path) -> bool {
    let kept = || {
        let args = [
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            ".",
        ];
        run_up_to(unpinned(cwd, &args), TIMEOUT, None, MOST_LISTED)
            .is_ok_and(|files| !files.is_empty())
    };
    let top = cwd.real().is_ok_and(|cwd| cwd == repo.top);
    head(repo).is_ok()
        && (top || kept())
        && not_committed(&repo.pin()).is_ok_and(|paths| paths.len() <= MIRROR_FILES)
}

/// Gives an arena's new worktree (T61) the owner's folder as it is now: every changed, deleted and new file git does
/// not ignore, so each model starts from what the owner sees, not from the last commit. A `.env` or key file, a link,
/// a folder (a submodule), a file over [`MIRROR_FILE_BYTES`] or past [`MIRROR_BYTES`] in all stays out and is
/// named. Its state is then kept as git's tree id: what the model changes is measured and taken over against it,
/// whatever it does to the branch.
///
/// # Errors
///
/// A config that could run a program, more than [`MIRROR_FILES`] files, git's refusal.
pub fn mirror(tree: &Tree) -> Result<Mirrored, String> {
    let repo = tree.repo.pin();
    checked(&repo)?;
    checked(&tree.pin())?;
    let paths = not_committed(&repo)?;
    if paths.len() > MIRROR_FILES {
        return Err(tr!(mirror_too_many, n = paths.len(), most = MIRROR_FILES));
    }
    let mut copied = 0;
    let mut bytes = 0;
    let mut left_out = Vec::new();
    for path in &paths {
        let Ok(path) = std::str::from_utf8(path) else {
            left_out.push(crate::text::clean(&String::from_utf8_lossy(path)));
            continue;
        };
        if !plain_relative(path) || path.split('/').any(key_name) {
            left_out.push(crate::text::clean(path));
            continue;
        }
        let from = tree.repo.top.join(path);
        if from.parent().is_some_and(glut::paths::leads_elsewhere) {
            left_out.push(crate::text::clean(path));
            continue;
        }
        match std::fs::symlink_metadata(&from) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                // Deleted in the owner's folder: deleted here too.
                let to = tree.place.join(path);
                if plain_parents(&tree.place, path, false)
                    && std::fs::symlink_metadata(&to).is_ok_and(|there| !there.is_dir())
                {
                    let _ = std::fs::remove_file(&to);
                }
            }
            _ => match copy_plain(&tree.repo.top, &tree.place, path, MIRROR_BYTES - bytes) {
                Some(size) => {
                    bytes += size;
                    copied += 1;
                }
                None => left_out.push(crate::text::clean(path)),
            },
        }
    }
    add_all(&tree.pin())?;
    let start = git_alone_text(&tree.pin(), &["write-tree"])?;
    Ok(Mirrored {
        start,
        copied,
        left_out,
    })
}

/// The worktree as git's tree id now, every file the model wrote included: what the arena's card, numbers and a
/// take are read from, taken once (a check run afterwards writes there too).
///
/// # Errors
///
/// A config that could run a program, git's refusal.
pub fn snapshot(tree: &Tree) -> Result<String, String> {
    written(tree)
}

/// [`snapshot`]'s work.
fn written(tree: &Tree) -> Result<String, String> {
    checked(&tree.pin())?;
    add_all(&tree.pin())?;
    git_alone_text(&tree.pin(), &["write-tree"])
}

/// Takes all that stands in a model's folder into the index of Glut's own store over it. `git add` starts `git status`
/// in every repository the index names already, which runs what that one's `config` names: outside the sandbox, though
/// a command put it there. So those are taken out of the index first — one that still stands is named anew, which runs
/// nothing —, and a submodule of the project's own keeps the commit it was at, never looked at again.
fn add_all(pin: &Pin) -> Result<(), String> {
    // The submodules that keep their commits: git looks into none, and fails over a pathspec that names what lies there.
    let mut kept = Vec::new();
    let named = submodules(pin, &["ls-files", "--stage", "-z"])?;
    if !named.is_empty() {
        let own = submodules(pin, &["ls-tree", "-r", "-z", CLONED_AT])?;
        let (own, others): (Vec<_>, Vec<_>) =
            named.into_iter().partition(|entry| own.contains(entry));
        kept.extend(
            own.iter()
                .map(|(_, path)| String::from_utf8_lossy(path).into_owned()),
        );
        for (entries, how) in [(own, "--assume-unchanged"), (others, "--force-remove")] {
            if entries.is_empty() {
                continue;
            }
            let paths = entries
                .into_iter()
                .flat_map(|(_, path)| path.into_iter().chain([0]))
                .collect();
            git_alone(pin, &["update-index", how, "-z", "--stdin"], Some(paths))?;
        }
    }
    // A command put a junction there: what git would take in through it is none of the folder's, but the owner's keys.
    let most = glut::sandbox::scan::MAX_ENTRIES;
    let mut ways = glut::junctions::below(pin.work_tree, &[".git", "node_modules"], most)?;
    ways.retain(|way| !glut::junctions::leads(&kept, way));
    let (ignores, limit) = alone(pin, &glut::junctions::IGNORED);
    let out = glut::junctions::kept_out(&ways, ignores, limit)?;
    if !ways.is_empty() {
        // Recorded of a folder that stood there, and ignored by now: git would look at each through the junction.
        forget_what_lies_elsewhere(pin)?;
    }
    let mut args = vec!["add", "--all"];
    if !out.is_empty() {
        args.extend(["--", "."]);
        args.extend(out.iter().map(String::as_str));
    }
    git_alone(pin, &args, None)?;
    forget_what_lies_elsewhere(pin)
}

/// Takes out of the index what lies behind a junction.
fn forget_what_lies_elsewhere(pin: &Pin) -> Result<(), String> {
    if !cfg!(windows) {
        return Ok(());
    }
    let held = git_alone(pin, &["ls-files", "--cached", "-z"], None)?;
    let held = String::from_utf8_lossy(&held);
    let ways = glut::junctions::on_the_way(pin.work_tree, held.split('\0'));
    let led = held.split_terminator('\0');
    let led: Vec<&str> = led
        .filter(|path| glut::junctions::leads(&ways, path))
        .collect();
    if !led.is_empty() {
        let forget = ["update-index", "--force-remove", "-z", "--stdin"];
        git_alone(pin, &forget, Some((led.join("\0") + "\0").into_bytes()))?;
    }
    Ok(())
}

/// A repository an index or a tree names: its commit and its path, as git wrote them.
type Submodule = (Vec<u8>, Vec<u8>);

/// The repositories among the entries git lists with `args` (`ls-files --stage`, `ls-tree`).
fn submodules(pin: &Pin, args: &[&str]) -> Result<Vec<Submodule>, String> {
    let (command, limit) = alone(pin, args);
    let listed = run_up_to(command, limit, None, MOST_LISTED)?;
    // `<mode> <id> <stage>` or `<mode> <kind> <id>`, a tab, then the path.
    let entries = listed.split(|byte| *byte == 0);
    Ok(entries
        .filter_map(|entry| {
            let about = entry.strip_prefix(b"160000 ")?;
            let tab = about.iter().position(|byte| *byte == b'\t')?;
            let (about, path) = (&about[..tab], &about[tab + 1..]);
            let id = about
                .split(|byte| *byte == b' ')
                .find(|word| word.len() >= 40)?;
            Some((id.to_vec(), path.to_vec()))
        })
        .collect())
}

/// What the model of an arena's worktree changed from `start` (git's tree id from [`mirror`]) to `now`: files, lines
/// added and removed, new files included (a binary one counts no lines).
///
/// # Errors
///
/// A config that could run a program, git's refusal.
pub fn changes(tree: &Tree, start: &str, now: &str) -> Result<Changes, String> {
    checked(&tree.pin())?;
    let stat = git_alone(
        &tree.objects_pin(),
        &[
            "diff",
            "--numstat",
            "-z",
            "--no-renames",
            "--end-of-options",
            start,
            now,
        ],
        None,
    )?;
    let mut changes = Changes::default();
    for entry in stat
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
    {
        let entry = String::from_utf8_lossy(entry);
        let mut fields = entry.splitn(3, '\t');
        let number =
            |field: Option<&str>| field.and_then(|text| text.parse::<u64>().ok()).unwrap_or(0);
        changes.added += number(fields.next());
        changes.removed += number(fields.next());
        changes.files += 1;
    }
    Ok(changes)
}

/// What the model of an arena's worktree changed from `start` to `now`, as git's text diff, for the owner to read.
///
/// # Errors
///
/// A config that could run a program, git's refusal (a diff past git's output bound among them).
pub fn diff_text(tree: &Tree, start: &str, now: &str) -> Result<String, String> {
    checked(&tree.pin())?;
    let out = git_alone(
        &tree.objects_pin(),
        &[
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--end-of-options",
            start,
            now,
        ],
        None,
    )?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// Whether a path of an arena's winner may not come into the owner's folder: what a take-over refuses, a protected
/// or another tool's name at any depth, any `….git` part, a `.env` or key file.
fn arena_refuses(path: &str) -> bool {
    protected(path)
        || !plain_relative(path)
        || path.split('/').any(|part| {
            let part = glut::sandbox::folded(part);
            glut::sandbox::PROTECTED_IN_ROOT.contains(&part.as_str())
                || ARENA_ANY_DEPTH.contains(&part.as_str())
                || part.ends_with(".git")
                || key_name(&part)
        })
}

/// The folders among `paths` laid out as a git folder (one of [`GIT_FILES`] beside `objects/` or `refs/`): a repository
/// the owner's git would run the config of once it stood in the folder.
fn git_folders(paths: &[String]) -> Vec<String> {
    // In any case: the owner's disk does not tell `HEAD` from `head`.
    let lowered: Vec<String> = paths.iter().map(|path| as_the_disk_reads(path)).collect();
    lowered
        .iter()
        .zip(paths)
        .filter_map(|(path, shown)| {
            let (dir, name) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
            let shaped = GIT_FILES.contains(&name)
                && lowered.iter().any(|other| {
                    let inside = if dir.is_empty() {
                        other.as_str()
                    } else {
                        match other
                            .strip_prefix(dir)
                            .and_then(|rest| rest.strip_prefix('/'))
                        {
                            Some(inside) => inside,
                            None => return false,
                        }
                    };
                    inside.starts_with("objects/") || inside.starts_with("refs/")
                });
            shaped.then(|| shown.clone())
        })
        .collect()
}

/// The patch of what the arena's model changed since `start`, made once, and what it writes as git's `apply` reads
/// these very bytes — checked: nothing [`arena_refuses`], no link or submodule, no git folder.
fn arena_patch(tree: &Tree, start: &str, now: Option<&str>) -> Result<(Vec<u8>, Taking), String> {
    checked(&tree.repo.pin())?;
    let now = match now {
        Some(now) => now.to_owned(),
        None => written(tree)?,
    };
    let left = left_out(tree, start, &now)?;
    let mut args = vec![
        "diff",
        "--binary",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        "--end-of-options",
        start,
        &now,
    ];
    if !left.is_empty() {
        args.extend(["--", "."]);
        args.extend(left.iter().map(|(_, spec, _)| *spec));
    }
    let left_out: Vec<(String, usize)> = left
        .iter()
        .map(|(name, _, count)| ((*name).to_owned(), *count))
        .collect();
    let patch = git_alone(&tree.objects_pin(), &args, None)?;
    if patch.is_empty() {
        // Only what a build left: nothing to take, and said so.
        if !left_out.is_empty() {
            return Ok((
                patch,
                Taking {
                    now,
                    left_out,
                    ..Taking::default()
                },
            ));
        }
        return Err(tr!(arena_nothing).into());
    }
    let repo = tree.repo.pin();
    let listed = git_alone(
        &repo,
        &["apply", "--numstat", "-z", "-"],
        Some(patch.clone()),
    )?;
    let files: Vec<String> = listed
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let entry = String::from_utf8_lossy(entry);
            entry.splitn(3, '\t').nth(2).unwrap_or("").to_owned()
        })
        .collect();
    let summary = git_alone(&repo, &["apply", "--summary", "-"], Some(patch.clone()))?;
    let summary = String::from_utf8_lossy(&summary);
    let mut refused: Vec<String> = files
        .iter()
        .filter(|path| arena_refuses(path))
        .cloned()
        .collect();
    refused.extend(git_folders(&files));
    // A link edited in place keeps its mode and shows in no summary: its headers say it. A header line stands at
    // the line's start, where no line of a file's text or of a binary's base85 can.
    for line in patch.split(|byte| *byte == b'\n') {
        let line = String::from_utf8_lossy(line);
        let header = [
            "index ",
            "old mode ",
            "new mode ",
            "new file mode ",
            "deleted file mode ",
        ]
        .iter()
        .any(|start| line.starts_with(start));
        if header
            && line
                .split_whitespace()
                .any(|word| LINK_MODES.contains(&word))
        {
            refused.push(line.into_owned());
        }
    }
    let (mut executable, mut deleted) = (Vec::new(), Vec::new());
    for line in summary.lines() {
        if line
            .split_whitespace()
            .any(|word| LINK_MODES.contains(&word))
        {
            refused.push(line.trim().to_owned());
        }
        // The name is the rest of its line, spaces and all.
        let line = line.trim_start();
        if let Some(path) = line.strip_prefix("create mode 100755 ").or_else(|| {
            line.strip_prefix("mode change ")?
                .split_once(" => 100755 ")
                .map(|(_, path)| path)
        }) {
            executable.push(path.to_owned());
        } else if let Some((_, path)) = line
            .strip_prefix("delete mode ")
            .and_then(|rest| rest.split_once(' '))
        {
            deleted.push(path.to_owned());
        }
    }
    // And what makes one with what stood there before, or came with an earlier model's work.
    let all = git_alone(
        &tree.objects_pin(),
        &["ls-tree", "-r", "-z", "--name-only", &now],
        None,
    )?;
    let brought: Vec<&str> = files
        .iter()
        .filter(|file| !deleted.contains(file))
        .map(String::as_str)
        .collect();
    let all = String::from_utf8_lossy(&all);
    refused.extend(made_repositories(&tree.repo.top, &brought, &names(&all)));
    let refused: Vec<String> = refused
        .iter()
        .map(|path| crate::text::clean(path))
        .collect();
    refuse_protected(&tree.branch, &refused)?;
    let unclean = files
        .iter()
        .chain(&executable)
        .any(|path| crate::text::clean(path) != *path);
    let clean = |paths: Vec<String>| paths.iter().map(|path| crate::text::clean(path)).collect();
    Ok((
        patch,
        Taking {
            files: clean(files),
            deleted: clean(deleted),
            executable: clean(executable),
            now,
            unclean,
            left_out,
        },
    ))
}

/// A bench task's check folder `place` (T61 step 2), in `~/.glut` where no model's command reads or writes: the
/// task's own `start` folder copied (files and folders alone), a git repository of its own whose one commit is that
/// start (so `git status` there tells what the model changed, whatever it did to its own branch or the shared
/// objects), the model's changes from `start` (git's tree id) to `now` laid over it as the bytes [`arena_patch`]
/// checked (no link, protected or tool name, no git folder — a change it refuses is the check's failure), and the
/// task's `check.sh` and `check/` copied into `.arena/` last, which that repository ignores. Nothing the model left
/// in its worktree besides is in it, and nothing of the model's runs beside it while the check runs.
///
/// # Errors
///
/// What the patch refuses, or what could not be made.
pub fn check_copy(
    tree: &Tree,
    start: &str,
    now: &str,
    task: &Path,
    place: &Path,
) -> Result<(), String> {
    checked(&tree.pin())?;
    let patch = match arena_patch(tree, start, Some(now)) {
        // Only a build's leftovers changed: nothing to lay over the start.
        Ok((patch, _)) if patch.is_empty() => None,
        Ok((patch, _)) => Some(patch),
        Err(reason) if reason == tr!(arena_nothing) => None,
        Err(reason) => return Err(reason),
    };
    if let Ok(there) = std::fs::symlink_metadata(place) {
        if there.is_dir() {
            std::fs::remove_dir_all(place)
        } else {
            std::fs::remove_file(place)
        }
        .map_err(|err| format!("{}: {err}", place.display()))?;
    }
    if let Some(parent) = place.parent() {
        glut::own::make_dir_all(parent).map_err(|err| format!("{}: {err}", parent.display()))?;
    }
    copy_files(&task.join("start"), place)?;
    let ends = line_ends(&tree.repo.pin());
    let scratch = |args: &[&str], input: Option<Vec<u8>>| {
        let mut command = glut::programs::own("git", place);
        command.current_dir(place);
        scrub(&mut command);
        command
            .env("GIT_CONFIG_GLOBAL", glut::own::nowhere())
            .env("GIT_CONFIG_SYSTEM", glut::own::nowhere())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args([
                "-c",
                &format!("core.attributesFile={}", glut::own::nowhere()),
                "-c",
                &format!("core.excludesFile={}", glut::own::nowhere()),
            ])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "user.name=Glut",
                "-c",
                "user.email=glut@localhost",
            ])
            .args(ends.iter().flat_map(|set| ["-c", set.as_str()]))
            .args(args);
        run_bytes(command, TIMEOUT_CHANGING, input)
    };
    scratch(&["init", "-q", "-b", "main"], None)?;
    scratch(&["add", "--all", "--force"], None)?;
    scratch(&["commit", "-q", "--allow-empty", "-m", "start"], None)?;
    if let Some(patch) = patch {
        scratch(&["apply", "--binary", "-"], Some(patch))?;
    }
    let exclude = place.join(".git/info/exclude");
    std::fs::create_dir_all(place.join(".git/info"))
        .and_then(|()| std::fs::write(&exclude, ".arena/\n"))
        .map_err(|err| format!("{}: {err}", exclude.display()))?;
    let arena = place.join(".arena");
    std::fs::create_dir(&arena).map_err(|err| format!("{}: {err}", arena.display()))?;
    copy_files(&task.join("check.sh"), &arena.join("check.sh"))?;
    if task.join("check").is_dir() {
        copy_files(&task.join("check"), &arena.join("check"))?;
    }
    Ok(())
}

/// Copies the owner's `from` (a file or a folder) to `to`, files and folders alone: no link is followed or made.
fn copy_files(from: &Path, to: &Path) -> Result<(), String> {
    let said = |err: std::io::Error| format!("{}: {err}", from.display());
    let meta = std::fs::symlink_metadata(from).map_err(said)?;
    if meta.is_file() {
        std::fs::copy(from, to).map_err(said)?;
    } else if meta.is_dir() {
        if !to.is_dir() {
            std::fs::create_dir(to).map_err(said)?;
        }
        for entry in std::fs::read_dir(from).map_err(said)? {
            let entry = entry.map_err(said)?;
            copy_files(&entry.path(), &to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// What taking the arena's winner would write, for the owner to see before saying yes.
///
/// # Errors
///
/// As [`apply`] refuses.
pub fn taking(tree: &Tree, start: &str, now: Option<&str>) -> Result<Taking, String> {
    arena_patch(tree, start, now).map(|(_, taking)| taking)
}

/// Takes what the winner of an arena (T61) changed from `start` to `now` (the tree [`taking`] showed the owner)
/// into the owner's folder, uncommitted, as a diff:
/// only while the owner's `HEAD` is still `head`, when it applies as a whole to the folder as it is now (git's
/// check first — a file changed there since the start that the winner changed too is a conflict, nothing is
/// written) and brings nothing [`arena_patch`] refuses. The patch goes to git on its standard input: the bytes
/// checked are the bytes applied.
///
/// # Errors
///
/// What stood in the way, the conflict named.
pub fn apply(tree: &Tree, start: &str, now: &str, head_then: &str) -> Result<Taking, String> {
    apply_after(tree, start, now, head_then, |_| Ok(()))
}

/// [`apply`], `before` having its say once the patch is known to go in and nothing is written yet.
///
/// # Errors
///
/// As [`apply`]'s, or what `before` says.
pub fn apply_after(
    tree: &Tree,
    start: &str,
    now: &str,
    head_then: &str,
    before: impl FnOnce(&Taking) -> Result<(), String>,
) -> Result<Taking, String> {
    let repo = tree.repo.pin();
    checked(&repo)?;
    if head(&tree.repo)? != head_then {
        return Err(tr!(arena_head_moved).into());
    }
    let (patch, taking) = arena_patch(tree, start, Some(now))?;
    if patch.is_empty() {
        return Ok(taking);
    }
    let goes_in = |args: &[&str], patch| {
        git_alone_there(&repo, args, Some(patch))
            .map_err(|reason| tr!(arena_conflict, reason = reason))
    };
    past_no_junction(&repo, &patch).map_err(|reason| tr!(arena_conflict, reason = reason))?;
    goes_in(&["apply", "--check", "--binary", "-"], patch.clone())?;
    before(&taking)?;
    goes_in(&["apply", "--binary", "-"], patch)?;
    Ok(taking)
}

/// On Windows git writes through a junction, wherever that leads: none may lie on the way of `patch` into the folder
/// of `pin`.
fn past_no_junction(pin: &Pin, patch: &[u8]) -> Result<(), String> {
    if !cfg!(windows) {
        return Ok(());
    }
    // The files of these very bytes, as git writes them and not as they are shown.
    let named = ["apply", "--numstat", "-z", "-"];
    let named = git_alone(pin, &named, Some(patch.to_vec()))?;
    let named = String::from_utf8_lossy(&named);
    let named = named
        .split('\0')
        .filter_map(|entry| entry.splitn(3, '\t').nth(2));
    let ways = glut::junctions::on_the_way(pin.work_tree, named);
    match ways.first() {
        Some(way) => Err(format!("{} leads elsewhere", crate::text::clean(way))),
        None => Ok(()),
    }
}

/// A file whose change did not fit into a tree, for something else stood at its place by then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    pub path: String,
    /// What was changed in it, as git's `diff` shows it; empty where that shows nothing to read.
    pub change: String,
}

/// What was changed in the copy `from` between `start` and `now`, laid over the tree `onto` in Glut's store of the copy
/// `into`: the tree that comes of it, checked as what comes into the owner's folder is ([`apply`]), and the files whose
/// change did not fit there — all others are in it. `kept` stand in it as they are, whatever was changed in them. Only
/// trees are read and written, never a folder: what a command may still write there has no part in it.
///
/// # Errors
///
/// What the check refuses: nothing went in.
pub fn gather(
    from: &Tree,
    (start, now): (&str, &str),
    into: &Tree,
    onto: &str,
    kept: &[Kept],
) -> Result<(String, Vec<Left>), String> {
    let patch = match arena_patch(from, start, Some(now)) {
        Err(reason) if reason == tr!(arena_nothing) => Vec::new(),
        read => read?.0,
    };
    gathered(into, onto, patch, kept, &[])
}

/// The tree `onto` of the copy `tree` with the files `kept` in it as they are, and none of `gone`.
///
/// # Errors
///
/// Git's word.
pub fn hold_in(tree: &Tree, onto: &str, kept: &[Kept], gone: &[Kept]) -> Result<String, String> {
    gathered(tree, onto, Vec::new(), kept, gone).map(|(tree, _)| tree)
}

/// A patch of git's, one file each. A line of its own begins with these words only where the next file's does: what it
/// quotes of a file has a sign before it, and what it packs has no blanks.
fn by_file(patch: &[u8]) -> Vec<&[u8]> {
    const BEGINS: &[u8] = b"diff --git ";
    let starts = patch.windows(BEGINS.len()).enumerate();
    let starts = starts.filter(|(at, here)| {
        *here == BEGINS
            && at
                .checked_sub(1)
                .is_none_or(|before| patch[before] == b'\n')
    });
    let mut cuts: Vec<usize> = starts.map(|(at, _)| at).collect();
    cuts.push(patch.len());
    cuts.windows(2).map(|cut| &patch[cut[0]..cut[1]]).collect()
}

fn gathered(
    into: &Tree,
    onto: &str,
    patch: Vec<u8>,
    kept: &[Kept],
    gone: &[Kept],
) -> Result<(String, Vec<Left>), String> {
    // An index of its own: the store's follows the files of the copy.
    let index = into.git_dir.join("glut-gathered");
    let gathers = |args: &[&str], input: Option<Vec<u8>>| {
        let (mut command, limit) = alone(&into.objects_pin(), args);
        command.env("GIT_INDEX_FILE", &index);
        run_bytes(command, limit, input)
    };
    gathers(&["read-tree", "--end-of-options", onto], None)?;
    let applies = ["apply", "--cached", "--binary", "-"];
    let mut left = Vec::new();
    if !patch.is_empty() && gathers(&applies, Some(patch.clone())).is_err() {
        // One may make room for another: a folder goes, and a file gets its name.
        let mut stays = by_file(&patch);
        loop {
            let before = stays.len();
            stays.retain(|change| gathers(&applies, Some(change.to_vec())).is_err());
            if stays.is_empty() || stays.len() == before {
                break;
            }
        }
        for change in stays {
            let named = gathers(&["apply", "--numstat", "-z", "-"], Some(change.to_vec()))?;
            let named = String::from_utf8_lossy(&named);
            let path = named.splitn(3, '\t').nth(2).unwrap_or_default();
            let path = path.trim_end_matches('\0').to_owned();
            if kept.iter().any(|file| file.path == path) {
                continue;
            }
            let text = std::str::from_utf8(change).unwrap_or_default();
            let packed = text.contains("\nGIT binary patch\n");
            let change = if packed { "" } else { text }.to_owned();
            left.push(Left { path, change });
        }
    }
    // The mode 0 takes a file out.
    let gone = gone
        .iter()
        .map(|file| format!("0 {}\t{}\0", "0".repeat(file.id.len()), file.path));
    let stand = gone.chain(kept.iter().map(|file| {
        let mode = if file.runs { "100755" } else { "100644" };
        format!("{mode} {}\t{}\0", file.id, file.path)
    }));
    let stand = stand.collect::<String>();
    if !stand.is_empty() {
        let args = ["update-index", "--add", "--replace", "-z", "--index-info"];
        gathers(&args, Some(stand.into_bytes()))?;
    }
    let tree = gathers(&["write-tree"], None)?;
    Ok((String::from_utf8_lossy(&tree).trim_end().to_owned(), left))
}

/// The files that differ between the trees `start` and `now` of a copy, as the screen shows their names.
///
/// # Errors
///
/// Git's word.
pub fn changed_between(tree: &Tree, start: &str, now: &str) -> Result<Vec<String>, String> {
    let changes = differs_in(tree, start, now)?;
    Ok(changes
        .iter()
        .map(|change| crate::text::clean(&change.path))
        .collect())
}

/// What differs between the trees `start` and `now` of a copy.
fn differs_in(tree: &Tree, start: &str, now: &str) -> Result<Vec<Change>, String> {
    let ask: Vec<&str> = RAW_DIFF
        .into_iter()
        .chain(["--end-of-options", start, now])
        .collect();
    let said = git_alone(&tree.objects_pin(), &ask, None)?;
    changes_of(&String::from_utf8_lossy(&said))
}

/// A file of a tree: git's mode, the id of its content and how long that is.
type Listed = (String, String, u64);

/// The files of the tree `now` of a copy, by their paths as git wrote them.
fn files_of(tree: &Tree, now: &str) -> Result<BTreeMap<Vec<u8>, Listed>, String> {
    let ask = ["ls-tree", "-r", "-l", "-z", "--end-of-options", now];
    let (command, limit) = alone(&tree.objects_pin(), &ask);
    let listed = run_up_to(command, limit, None, MOST_LISTED)?;
    // `<mode> <kind> <id> <size>`, a tab, then the path.
    let entries = listed.split(|byte| *byte == 0);
    let entries = entries.filter_map(|entry| {
        let tab = entry.iter().position(|byte| *byte == b'\t')?;
        let about = String::from_utf8_lossy(&entry[..tab]);
        let mut about = about.split_whitespace();
        let (mode, _, id) = (about.next()?, about.next()?, about.next()?);
        // A repository in its place has none.
        let size = about.next()?.parse().unwrap_or(0);
        let path = entry[tab + 1..].to_vec();
        Some((path, (mode.to_owned(), id.to_owned(), size)))
    });
    Ok(entries.collect())
}

/// The most bytes of files read from git at once.
const MOST_AT_ONCE: u64 = 64 * 1024 * 1024;

/// Makes the files of the copy `to` those of the tree `now` of the copy `from`, whatever a command made of them: what
/// differs is written anew and what is none of them goes, through no link ([`glut::own::write_below`]). What git
/// ignores there stays. The tree `to` holds then, in its own store.
///
/// # Errors
///
/// Which file could not be laid there.
pub fn lay(from: &Tree, now: &str, to: &Tree) -> Result<String, String> {
    let there = snapshot(to)?;
    if there == now {
        return Ok(there);
    }
    let (want, have) = (files_of(from, now)?, files_of(to, &there)?);
    let shown = |path: &[u8]| crate::text::clean(&String::from_utf8_lossy(path));
    let failed = |path: &[u8], why: &dyn std::fmt::Display| format!("{}: {why}", shown(path));
    let named = |path: &'_ [u8]| -> Result<String, String> {
        let name = std::str::from_utf8(path).map_err(|err| failed(path, &err))?;
        Ok(name.to_owned())
    };
    // First what goes: a file may stand where a folder was.
    for path in have.keys().filter(|path| !want.contains_key(*path)) {
        glut::own::remove_below(&to.place, &named(path)?).map_err(|err| failed(path, &err))?;
    }
    let same = |path: &Vec<u8>, file: &Listed| have.get(path).is_some_and(|there| there == file);
    let mut due: Vec<(&Vec<u8>, &Listed)> = Vec::new();
    let mut size = 0;
    let write = |due: &[(&Vec<u8>, &Listed)], size: u64| -> Result<(), String> {
        let ids = due.iter().map(|(_, (_, id, _))| id.as_str());
        // Each has a line of its own before it.
        let most = size + 128 * (due.len() as u64 + 1);
        let texts = contents_up_to(&from.objects_pin(), ids, most)?;
        for ((path, (mode, ..)), text) in due.iter().zip(texts) {
            glut::own::write_below(&to.place, &named(path)?, &text, mode == "100755")
                .map_err(|err| failed(path, &err))?;
        }
        Ok(())
    };
    for (path, file) in &want {
        if same(path, file) {
            continue;
        }
        if LINK_MODES.contains(&file.0.as_str()) {
            return Err(failed(path, &"a link stands there no more"));
        }
        due.push((path, file));
        size += file.2;
        if size >= MOST_AT_ONCE {
            write(&std::mem::take(&mut due), std::mem::take(&mut size))?;
        }
    }
    write(&due, size)?;
    snapshot(to)
}

/// A file of a copy as it stood in one of its trees, which stays as it was ([`gather`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub path: String,
    /// Git's id of its content.
    id: String,
    runs: bool,
}

/// The tests a copy's tree `now` brought, of what changed since `start`: a new file, or a changed one named as tests
/// are. Not a changed file of another name: tests may stand in the middle of what a builder has to change. With those
/// kept `before`, as they are now — looked at again beside what was built, a new file too is one by its name alone.
///
/// # Errors
///
/// What changed is nothing that may be taken over ([`apply`]).
pub fn tests_among(
    tree: &Tree,
    start: &str,
    now: &str,
    mut before: Vec<Kept>,
) -> Result<Vec<Kept>, String> {
    let taking = match arena_patch(tree, start, Some(now)) {
        Err(reason) if reason == tr!(arena_nothing) => return Ok(before),
        read => read?.1,
    };
    if taking.unclean {
        return Err("a file's name holds characters the screen would not show as written".into());
    }
    let first = before.is_empty();
    for change in differs_in(tree, start, now)? {
        let was = before.iter().position(|kept| kept.path == change.path);
        let brought = was.is_some() || change.new && first || is_test(&change.path);
        if let Some(at) = was {
            before.remove(at);
        }
        if let Some((mode, id)) = change.now
            && brought
            && taking.files.contains(&change.path)
        {
            before.push(Kept {
                path: change.path,
                id,
                runs: mode == "100755",
            });
        }
    }
    before.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(before)
}

/// Whether a file is called as tests are, by its own name or a folder's: `tests/x.rs`, `x_test.go`, `x.spec.ts`,
/// `XTests.swift`.
pub(crate) fn is_test(path: &str) -> bool {
    let words = |part: &str| {
        // `XTests` is two words, as `x_tests` is.
        let mut spaced = String::new();
        for c in part.chars() {
            if c.is_uppercase() {
                spaced.push(' ');
            }
            spaced.extend(c.to_lowercase());
        }
        spaced
    };
    path.split('/').any(|part| {
        words(part)
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| matches!(word, "test" | "tests" | "spec" | "specs" | "testing"))
    })
}

/// Which of `files` the owner's folder holds in another state than its last commit does.
///
/// # Errors
///
/// Git's word.
pub fn uncommitted(repo: &Repo, files: &[String]) -> Result<Vec<String>, String> {
    // What git ignores too, by its names alone: a `*` in one is no pattern.
    let ask = [
        "--literal-pathspecs",
        "status",
        "--porcelain",
        "-z",
        "--no-renames",
        "--untracked-files=all",
        NOT_INSIDE,
        "--ignored",
        "--",
    ];
    let mut own = Vec::new();
    for some in files.chunks(MOST_ASKED_AT_ONCE) {
        let ask: Vec<&str> = ask
            .into_iter()
            .chain(some.iter().map(String::as_str))
            .collect();
        let said = git_alone_there(&repo.pin(), &ask, None)?;
        // `XY path`, one state after the other.
        let said = String::from_utf8_lossy(&said);
        let changed: std::collections::HashSet<&str> =
            said.split('\0').filter_map(|line| line.get(3..)).collect();
        own.extend(
            some.iter()
                .filter(|file| changed.contains(file.as_str()))
                .cloned(),
        );
    }
    Ok(own)
}

/// How many paths one call of git is asked about: a command line holds no more than so much.
const MOST_ASKED_AT_ONCE: usize = 500;

/// A repository to try worktrees on, for the tests here and of the surfaces.
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod testing {
    use super::*;

    pub fn plain(dir: &Path, args: &[&str]) -> Result<String, String> {
        git_in(dir, args)
    }

    /// A repository with one commit on `main` in a fresh folder, and a home beside it.
    pub fn repo(name: &str) -> (PathBuf, PathBuf) {
        let root =
            std::env::temp_dir().join(format!("glut-worktree-{name}-{}", std::process::id()));
        glut::own::goes_with_the_test(&root);
        let _ = std::fs::remove_dir_all(&root);
        let repo = root.join("project");
        std::fs::create_dir_all(&repo).unwrap();
        plain(&repo, &["init", "-q", "-b", "main"]).unwrap();
        plain(&repo, &["config", "user.email", "test@example.com"]).unwrap();
        plain(&repo, &["config", "user.name", "Test"]).unwrap();
        // Git for Windows would write `\r\n` into every file it checks out.
        plain(&repo, &["config", "core.autocrlf", "false"]).unwrap();
        commit(&repo, "a.txt", "one\n");
        (root.join("home"), repo)
    }

    /// `file` written and committed in `dir`.
    pub fn commit(dir: &Path, file: &str, text: &str) {
        let path = dir.join(file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, text).unwrap();
        plain(dir, &["add", file]).unwrap();
        plain(
            dir,
            &["-c", "commit.gpgsign=false", "commit", "-q", "-m", file],
        )
        .unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{commit, plain, repo};
    use super::*;

    #[test]
    fn a_branch_is_named_by_the_first_words_in_letters_every_git_takes() {
        for (words, branch) in [
            (
                "Translate the help texts into French, please",
                "glut/translate-the-help-texts-into",
            ),
            (
                "Größe der Schaltfläche ändern!",
                "glut/grosse-der-schaltflache-andern",
            ),
            ("../../etc -rf", "glut/etc-rf"),
            ("アップロードを直す", "glut/session"),
            ("", "glut/session"),
        ] {
            assert_eq!(branch_for(words), branch);
        }
        assert!(branch_for(&"x".repeat(300)).len() < 20);
    }

    #[test]
    fn a_session_works_in_a_worktree_of_gluts_and_in_nothing_else_there() {
        let (home, top) = repo("working");
        std::fs::create_dir_all(&home).unwrap();
        let home = home.real().unwrap();
        let tree = begin(&home, &top, "x").unwrap();
        assert_eq!(
            check_working(&tree.place, &home, &[]).as_ref(),
            Ok(&tree.place)
        );
        assert!(check_working(&top, &home, &[]).is_ok());
        let hidden = [tree.place.clone()];
        assert!(check_working(&tree.place, &home, &hidden).is_err());
        assert!(check_working(&tree.place, &home, std::slice::from_ref(&top)).is_err());
        // One that only says it is a worktree of the repository, and what lies in or above a real one.
        let false_one = home.join(".glut/worktrees/false");
        std::fs::create_dir_all(&false_one).unwrap();
        std::fs::copy(tree.place.join(".git"), false_one.join(".git")).unwrap();
        std::fs::create_dir_all(tree.place.join("inner")).unwrap();
        for folder in [
            false_one,
            tree.place.join("inner"),
            home.join(".glut/worktrees"),
            home.join(".glut"),
        ] {
            let checked = check_working(&folder, &home, &[]);
            assert!(checked.is_err(), "{}", folder.display());
        }
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn a_worktree_is_found_again_by_its_folder_and_goes_with_its_branch() {
        let (home, top) = repo("found");
        let first = begin(&home, &top, "Fix the test").unwrap();
        let second = begin(&home, &top, "fix the test").unwrap();
        assert_eq!(
            (&*first.branch, &*second.branch),
            ("glut/fix-the-test", "glut/fix-the-test-2")
        );
        assert!(is_ours(&home, &first.place) && !is_ours(&home, &top));
        commit(&first.place, "b.txt", "two\n");
        let again = found(&home, &top, &first.place).unwrap();
        assert_eq!(again.into.as_deref(), Some("main"));
        assert_eq!(standing(&again).unwrap().ahead, 1);
        take_over(&again).unwrap();
        assert!(top.join("b.txt").exists() && !first.place.exists());
        // Another branch checked out in it is not Glut's to merge or remove; nor is any other folder a worktree of its.
        plain(&second.place, &["switch", "-q", "-c", "other"]).unwrap();
        let again = found(&home, &top, &second.place).unwrap();
        assert_eq!(again.branch, second.branch);
        assert!(found(&home, &top, &top).is_err());
        assert!(begin(&home, &home, "x").is_err(), "no repository");
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    fn pinned(dir: &Path) -> Repo {
        repo_of(dir).unwrap().unwrap()
    }

    /// A subagent is promised a copy only where one can be made: else it would be sent and never start.
    #[test]
    fn a_folder_no_copy_would_hold_or_too_full_for_one_is_none_to_mirror() {
        let (home, top) = repo("mirrors");
        let mirrors = |folder: &Path| super::mirrors(&pinned(&top), folder);
        commit(&top, ".gitignore", "out/\n");
        let (kept, ignored) = (top.join("src"), top.join("out"));
        for folder in [&kept, &ignored] {
            std::fs::create_dir_all(folder).unwrap();
            assert!(!mirrors(folder), "nothing in it yet");
            std::fs::write(folder.join("new.txt"), "x").unwrap();
        }
        assert!(mirrors(&top) && mirrors(&kept) && !mirrors(&ignored));
        for number in 0..=MIRROR_FILES {
            std::fs::write(kept.join(format!("{number}.txt")), "").unwrap();
        }
        assert!(!mirrors(&top) && !mirrors(&kept));
        let _ = std::fs::remove_dir_all(home.parent().unwrap());
    }

    /// T61: an arena's clone has a git folder of its own — what a model does to its refs, its stash or its objects
    /// never reaches the owner's repository — and goes with its folder.
    #[test]
    fn an_arena_clone_keeps_its_git_folder_apart_from_the_owners() {
        let (home, top) = repo("arena-clone");
        commit(&top, "c.txt", "three\n");
        let repo = pinned(&top);
        let branches = || git_in(&top, &["branch", "--list"]).unwrap();
        let before = branches();
        let objects = || {
            let mut found = Vec::new();
            let mut left = vec![repo.common.join("objects")];
            while let Some(dir) = left.pop() {
                for entry in std::fs::read_dir(dir).unwrap().flatten() {
                    match entry.file_type().unwrap().is_dir() {
                        true => left.push(entry.path()),
                        false => found.push(entry.path()),
                    }
                }
            }
            found.sort();
            found
        };
        // A secret staged and taken back is an object no ref reaches: it stays behind.
        std::fs::write(top.join("secret.txt"), "KEY=hidden\n").unwrap();
        let blob = git_in(&top, &["hash-object", "-w", "secret.txt"]).unwrap();
        std::fs::remove_file(top.join("secret.txt")).unwrap();
        let objects_before = objects();
        let tree = clone_for_arena(&home, &repo, "glut/arena-1").unwrap();
        let all = git_in(
            &tree.place,
            &[
                "cat-file",
                "--batch-all-objects",
                "--batch-check=%(objectname)",
            ],
        )
        .unwrap();
        assert!(!all.contains(&blob), "no unreachable object travels");
        assert!(tree.cloned && tree.git_dir == store_of(&tree.place).real().unwrap());
        assert!(tree.private_home().is_dir());
        assert!(
            !repo.common.join("worktrees").exists(),
            "no worktree of the owner's"
        );
        assert_eq!(branches(), before, "no branch in the owner's repository");
        let model = |args: &[&str]| git_in(&tree.place, args);
        assert_eq!(
            model(&["symbolic-ref", "--short", "HEAD"]).unwrap(),
            "glut/arena-1"
        );
        assert_eq!(
            model(&["remote"]).unwrap(),
            "",
            "no way back to the owner's repository"
        );
        assert!(
            !tree.place.join(".git/objects/info/alternates").exists(),
            "no object borrowed: the owner's folder stays hidden"
        );
        // A model's commit and branch stay in the copy; Glut's store never reads its git folder.
        std::fs::write(tree.place.join("b.txt"), "two\n").unwrap();
        for args in [
            &["add", "b.txt"][..],
            &[
                "-c",
                "user.name=m",
                "-c",
                "user.email=m@m",
                "commit",
                "-qm",
                "m",
            ],
            &["branch", "other"],
        ] {
            model(args).unwrap();
        }
        let start = written(&tree).unwrap();
        // Attributes the model writes and hides show the owner every line all the same.
        std::fs::write(tree.place.join(".gitattributes"), "* -diff\n").unwrap();
        std::fs::write(tree.place.join(".gitignore"), ".gitattributes\n").unwrap();
        std::fs::write(tree.place.join("b.txt"), "two\nthree\n").unwrap();
        let now = written(&tree).unwrap();
        let shown = diff_text(&tree, &start, &now).unwrap();
        assert!(
            shown.contains("+three") && !shown.contains("Binary"),
            "{shown}"
        );
        assert_eq!(changes(&tree, &start, &now).unwrap().added, 2, "{shown}");
        let ours = git_alone_text(&tree.pin(), &["ls-tree", "--name-only", &now]).unwrap();
        assert!(
            ours.contains("b.txt"),
            "the store hashes the files as they are: {ours}"
        );
        assert_eq!(branches(), before);
        assert_eq!(
            objects(),
            objects_before,
            "the owner's objects are read, never written"
        );
        assert_eq!(
            head(&repo).unwrap(),
            git_in(&top, &["rev-parse", "HEAD"]).unwrap()
        );
        // A tool's read-only folders (Go's module cache) go with the clone.
        let locked = tree.private_home().join("go-mod/m/v1");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::write(locked.join("f"), "x").unwrap();
        for locked in [locked.join("f"), locked] {
            let mut only_read = locked.metadata().unwrap().permissions();
            only_read.set_readonly(true);
            std::fs::set_permissions(&locked, only_read).unwrap();
        }
        remove(&tree, true).unwrap();
        assert!(!tree.place.exists());
        assert_eq!(branches(), before);
        let taken = clone_for_arena(&home, &repo, "glut/arena-1").unwrap();
        assert!(
            clone_for_arena(&home, &repo, "glut/arena-1").is_err(),
            "a place taken is refused"
        );
        remove(&taken, true).unwrap();
    }

    #[test]
    fn an_arena_worktree_starts_from_the_folder_as_it_is_and_its_changes_go_back_as_a_diff() {
        let (home, top) = repo("arena-mirror");
        commit(&top, "gone.txt", "old\n");
        std::fs::write(top.join("a.txt"), "one changed\n").unwrap();
        std::fs::write(top.join("new.txt"), "new\n").unwrap();
        std::fs::write(top.join(".env"), "SECRET=1\n").unwrap();
        std::fs::write(top.join("server.pem"), "KEY\n").unwrap();
        std::fs::remove_file(top.join("gone.txt")).unwrap();
        let repo = pinned(&top);
        let head_then = head(&repo).unwrap();
        let tree = clone_for_arena(&home, &repo, "glut/arena-1").unwrap();
        let mirrored = mirror(&tree).unwrap();
        let read = |path: PathBuf| std::fs::read_to_string(path).unwrap();
        assert_eq!(read(tree.place.join("a.txt")), "one changed\n");
        assert_eq!(read(tree.place.join("new.txt")), "new\n");
        assert!(
            !tree.place.join("gone.txt").exists(),
            "deleted there, deleted here"
        );
        assert!(!tree.place.join(".env").exists(), "a secret stays out");
        let mut left_out = mirrored.left_out.clone();
        left_out.sort();
        assert_eq!(left_out, [".env", "server.pem"]);
        assert_eq!(
            changes(&tree, &mirrored.start, &snapshot(&tree).unwrap()).unwrap(),
            Changes::default()
        );
        // The model works: a line more, a file more, an executable script.
        std::fs::write(tree.place.join("a.txt"), "one changed\nand more\n").unwrap();
        std::fs::write(tree.place.join("b.txt"), "b\n").unwrap();
        std::fs::write(tree.place.join("run.sh"), "echo\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let startable = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(tree.place.join("run.sh"), startable).unwrap();
        }
        assert_eq!(
            changes(&tree, &mirrored.start, &snapshot(&tree).unwrap()).unwrap(),
            Changes {
                files: 3,
                added: 3,
                removed: 0
            }
        );
        let diff = diff_text(&tree, &mirrored.start, &snapshot(&tree).unwrap()).unwrap();
        assert!(
            diff.contains("+and more") && diff.contains("b/run.sh"),
            "{diff}"
        );
        let shown = taking(&tree, &mirrored.start, None).unwrap();
        assert_eq!(shown.files, ["a.txt", "b.txt", "run.sh"]);
        // Windows' disk does not say what may be started.
        let startable: &[&str] = if cfg!(windows) { &[] } else { &["run.sh"] };
        assert_eq!(shown.executable, startable, "said before it is taken");
        assert_eq!(
            apply(&tree, &mirrored.start, &written(&tree).unwrap(), &head_then)
                .unwrap()
                .files
                .len(),
            3
        );
        assert_eq!(read(top.join("a.txt")), "one changed\nand more\n");
        assert_eq!(read(top.join("b.txt")), "b\n");
        assert_eq!(
            read(top.join(".env")),
            "SECRET=1\n",
            "the owner's own stays"
        );
        // Taken a second time it no longer fits the folder: nothing is written.
        std::fs::write(top.join("a.txt"), "the owner's\n").unwrap();
        assert!(apply(&tree, &mirrored.start, &written(&tree).unwrap(), &head_then).is_err());
        assert_eq!(read(top.join("a.txt")), "the owner's\n");
        // A HEAD moved since the start: refused before anything is looked at.
        commit(&top, "c.txt", "c\n");
        assert_eq!(
            apply(&tree, &mirrored.start, &written(&tree).unwrap(), &head_then).unwrap_err(),
            tr!(arena_head_moved)
        );
        assert!(!home.join(".glut/arena").exists(), "no patch lies anywhere");
        remove(&tree, true).unwrap();
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    /// On Windows no file says of itself that it may be started.
    #[cfg(unix)]
    #[test]
    fn what_a_take_deletes_and_makes_startable_is_named_whole() {
        use std::os::unix::fs::PermissionsExt as _;
        let (home, top) = repo("named-whole");
        for (file, startable) in [("old tool.sh", true), ("mine.txt", false), ("on.sh", false)] {
            std::fs::write(top.join(file), "the owner's\n").unwrap();
            let mode = if startable { 0o755 } else { 0o644 };
            std::fs::set_permissions(top.join(file), std::fs::Permissions::from_mode(mode))
                .unwrap();
        }
        let tree = clone_for_arena(&home, &pinned(&top), "glut/arena-1").unwrap();
        let start = mirror(&tree).unwrap().start;
        std::fs::remove_file(tree.place.join("old tool.sh")).unwrap();
        std::fs::remove_file(tree.place.join("mine.txt")).unwrap();
        std::fs::write(tree.place.join("new tool.sh"), "echo\n").unwrap();
        for file in ["new tool.sh", "on.sh"] {
            let startable = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(tree.place.join(file), startable).unwrap();
        }
        let taking = taking(&tree, &start, None).unwrap();
        assert_eq!(taking.deleted, ["mine.txt", "old tool.sh"]);
        assert_eq!(taking.executable, ["new tool.sh", "on.sh"]);
        assert_eq!(taking.written(), ["new tool.sh", "on.sh"]);
        assert_eq!(taking.files.len(), 4);
        remove(&tree, true).unwrap();
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn what_a_build_left_is_not_taken_unless_the_repository_keeps_that_kind() {
        let (home, top) = repo("left-behind");
        commit(&top, "dist/app.js", "kept\n");
        let repo = pinned(&top);
        let head_then = head(&repo).unwrap();
        let tree = clone_for_arena(&home, &repo, "glut/arena-1").unwrap();
        let mirrored = mirror(&tree).unwrap();
        let write = |path: &str, text: &str| {
            let path = tree.place.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        // Only what a build left: nothing to take, said so.
        write("src/__pycache__/a.cpython-313.pyc", "bytes");
        let shown = taking(&tree, &mirrored.start, None).unwrap();
        assert!(shown.files.is_empty());
        assert_eq!(shown.left_out_line(), "__pycache__ (1), *.pyc (1)");
        // Beside the work: the work is taken, the leftovers stay; a kind the repository keeps (dist) is taken.
        write("a.txt", "one\nmore\n");
        write("node_modules/x/index.js", "x");
        write("dist/app.js", "changed\n");
        let taken = apply(&tree, &mirrored.start, &written(&tree).unwrap(), &head_then).unwrap();
        assert_eq!(taken.files, ["a.txt", "dist/app.js"]);
        assert_eq!(
            taken.left_out_line(),
            "__pycache__ (1), *.pyc (1), node_modules (1)"
        );
        assert!(!top.join("src/__pycache__").exists() && !top.join("node_modules").exists());
        assert_eq!(
            std::fs::read_to_string(top.join("dist/app.js")).unwrap(),
            "changed\n"
        );
        assert!(left_behind("target", "crates/x/target/debug/a"));
        assert!(
            !left_behind("target", "src/target"),
            "a file named so is no folder"
        );
        assert!(
            left_behind("dist", "Dist/app.js"),
            "a case the volume folds"
        );
        remove(&tree, true).unwrap();
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    /// Two copies of one repository, both as its folder stands, and the tree each began with.
    fn two_copies(name: &str) -> (PathBuf, [(Tree, String); 2]) {
        let (home, top) = repo(name);
        std::fs::create_dir_all(&home).unwrap();
        for (file, text) in [("src/lib.rs", "one\n"), ("tests/old.rs", "old\n")] {
            commit(&top, file, text);
        }
        let repo = repo_of(&top).unwrap().unwrap();
        let copy = |branch: &str| {
            let tree = clone_for_arena(&home, &repo, branch).unwrap();
            let start = mirror(&tree).unwrap().start;
            (tree, start)
        };
        (home.clone(), [copy("glut/one"), copy("glut/two")])
    }

    #[test]
    fn a_reviewers_tests_are_told_from_the_code_and_come_back_whatever_became_of_them() {
        let (home, [(tree, start), _]) = two_copies("squad-tests");
        assert_eq!(tests_among(&tree, &start, &start, Vec::new()).unwrap(), []);
        let write = |file: &str, text: &str| {
            let path = tree.place.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("src/lib.rs", "one\n#[cfg(test)] mod tests {}\n");
        write("tests/old.rs", "old\nand new\n");
        write("src/check_x.rs", "new\n");
        std::fs::remove_file(tree.place.join("a.txt")).unwrap();
        let kept = snapshot(&tree).unwrap();
        let tests = tests_among(&tree, &start, &kept, Vec::new()).unwrap();
        // The changed library stays the builder's to change, and what went is no test.
        let named: Vec<&str> = tests.iter().map(|test| &*test.path).collect();
        assert_eq!(named, ["src/check_x.rs", "tests/old.rs"]);

        // Whatever a builder made of them, they stand in the work as they were; what it built stays.
        std::fs::remove_dir_all(tree.place.join("tests")).unwrap();
        write("src/check_x.rs", "passes\n");
        write("src/lib.rs", "built\n");
        write("src/built.rs", "new too\n");
        let built = snapshot(&tree).unwrap();
        let (work, left) = gather(&tree, (&kept, &built), &tree, &kept, &tests).unwrap();
        assert!(left.is_empty());
        lay(&tree, &work, &tree).unwrap();
        let read = |file: &str| std::fs::read_to_string(tree.place.join(file)).unwrap();
        assert_eq!(read("tests/old.rs"), "old\nand new\n");
        assert_eq!(read("src/check_x.rs"), "new\n");
        assert_eq!(read("src/lib.rs"), "built\n", "the builder's work stays");
        // Looked at again: what the reviewer corrects is kept as it is then, what the builder wrote before is not.
        write("src/check_x.rs", "corrected\n");
        write("tests/more.rs", "more\n");
        write("src/lib.rs", "slipped in\n");
        write("src/other.rs", "slipped in\n");
        std::fs::remove_file(tree.place.join("tests/old.rs")).unwrap();
        let again = snapshot(&tree).unwrap();
        let gone = tests[1..].to_vec();
        let kept = tests_among(&tree, &work, &again, tests).unwrap();
        let named: Vec<&str> = kept.iter().map(|test| &*test.path).collect();
        assert_eq!(named, ["src/check_x.rs", "tests/more.rs"]);
        // Nothing else of what was written then is part of the work.
        let work = hold_in(&tree, &work, &kept, &gone).unwrap();
        lay(&tree, &work, &tree).unwrap();
        assert_eq!(read("src/check_x.rs"), "corrected\n");
        assert_eq!(read("tests/more.rs"), "more\n");
        assert_eq!(read("src/lib.rs"), "built\n");
        for file in ["src/other.rs", "tests/old.rs"] {
            assert!(!tree.place.join(file).exists(), "{file}");
        }
        let _ = std::fs::remove_dir_all(home.parent().unwrap());
    }

    #[test]
    fn a_file_is_known_for_a_test_by_its_name() {
        for test in [
            "tests/a.rs",
            "src/__tests__/a.ts",
            "pkg/a_test.go",
            "a.spec.ts",
            "test_a.py",
            "Sources/AppTests/LoginTests.swift",
            "src/a_tests.rs",
        ] {
            assert!(is_test(test), "{test}");
        }
        for code in [
            "src/latest.rs",
            "src/attest/a.rs",
            "contest.py",
            "Cargo.toml",
            "inspect.ts",
        ] {
            assert!(!is_test(code), "{code}");
        }
    }

    #[test]
    fn what_the_builders_made_is_gathered_but_for_what_stands_in_the_way() {
        let (home, [(one, start_one), (two, start_two)]) = two_copies("squad-gather");
        assert_eq!(start_one, start_two, "both began alike");
        let same = gather(&two, (&start_two, &start_two), &one, &start_one, &[]).unwrap();
        assert_eq!(same, (start_one.clone(), Vec::new()));
        std::fs::write(two.place.join("src/two.rs"), "of two\n").unwrap();
        std::fs::write(two.place.join("a.txt"), "changed\n").unwrap();
        std::fs::write(two.place.join("bytes"), [0u8, 159, 146, 150]).unwrap();
        let now = snapshot(&two).unwrap();
        let (work, left) = gather(&two, (&start_two, &now), &one, &start_one, &[]).unwrap();
        assert!(left.is_empty());
        assert_eq!(work, now, "the same files are the same tree");
        let files = changed_between(&one, &start_one, &work).unwrap();
        assert_eq!(files, ["a.txt", "bytes", "src/two.rs"]);
        // No file of the copy whose store it lies in was touched, until it is laid there.
        assert!(!one.place.join("src/two.rs").exists());
        assert_eq!(lay(&one, &work, &one).unwrap(), work);
        let read = |tree: &Tree, file: &str| std::fs::read(tree.place.join(file)).unwrap();
        assert_eq!(read(&one, "bytes"), read(&two, "bytes"));
        assert_eq!(read(&one, "a.txt"), b"changed\n");
        // Where both changed the same place, that file is left, and what was changed in it told.
        std::fs::write(one.place.join("src/lib.rs"), "one\nof one\n").unwrap();
        let (before, after) = (work, snapshot(&one).unwrap());
        let (work, _) = gather(&one, (&before, &after), &one, &before, &[]).unwrap();
        std::fs::write(two.place.join("src/lib.rs"), "one\nof two\n").unwrap();
        // The words a patch's next file begins with, in one and in none.
        std::fs::write(two.place.join("src/more.rs"), "diff --git a/x b/x\n").unwrap();
        std::fs::write(two.place.join("bytes"), [1u8, 0, 255]).unwrap();
        let later = snapshot(&two).unwrap();
        let (most, left) = gather(&two, (&now, &later), &one, &work, &[]).unwrap();
        let [Left { path, change }] = &left[..] else {
            panic!("{left:?}");
        };
        assert_eq!(path, "src/lib.rs");
        assert!(change.contains("\n+of two\n") && !change.contains("more.rs"));
        let files = changed_between(&one, &work, &most).unwrap();
        assert_eq!(files, ["bytes", "src/more.rs"], "all else went in");
        // One nothing can be read of is named all the same.
        std::fs::write(one.place.join("bytes"), [2u8, 0, 254]).unwrap();
        let other = snapshot(&one).unwrap();
        let (work_too, _) = gather(&one, (&after, &other), &one, &work, &[]).unwrap();
        let (_, left) = gather(&two, (&now, &later), &one, &work_too, &[]).unwrap();
        let told: Vec<_> = left
            .iter()
            .map(|left| (&*left.path, left.change.is_empty()))
            .collect();
        assert_eq!(told, [("bytes", true), ("src/lib.rs", false)]);
        // Beside what is left, a file goes, one gets the name of a folder, and one is made to run.
        std::fs::create_dir(two.place.join("sub")).unwrap();
        for name in ["gone.txt", "sub/in.txt", "tool.sh"] {
            std::fs::write(two.place.join(name), "x\n").unwrap();
        }
        let with = snapshot(&two).unwrap();
        let (onto, _) = gather(&two, (&later, &with), &one, &work, &[]).unwrap();
        std::fs::remove_file(two.place.join("gone.txt")).unwrap();
        std::fs::remove_dir_all(two.place.join("sub")).unwrap();
        std::fs::write(two.place.join("sub"), "a file\n").unwrap();
        std::fs::write(two.place.join("src/lib.rs"), "one\nof two again\n").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(
            two.place.join("tool.sh"),
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        let last = snapshot(&two).unwrap();
        let (tree, left) = gather(&two, (&with, &last), &one, &onto, &[]).unwrap();
        let told: Vec<_> = left.iter().map(|left| &*left.path).collect();
        assert_eq!(told, ["src/lib.rs"]);
        let changed = changed_between(&one, &onto, &tree).unwrap();
        let tool: &[&str] = if cfg!(unix) { &["tool.sh"] } else { &[] };
        assert_eq!(changed, [&["gone.txt", "sub", "sub/in.txt"], tool].concat());
        // Nor what may not come into the owner's folder either.
        std::fs::create_dir_all(two.place.join(".vscode")).unwrap();
        std::fs::write(two.place.join(".vscode/tasks.json"), "{}").unwrap();
        let planted = snapshot(&two).unwrap();
        assert!(gather(&two, (&later, &planted), &one, &work, &[]).is_err());
        let _ = std::fs::remove_dir_all(home.parent().unwrap());
    }

    #[test]
    fn a_tree_is_laid_into_a_copy_whatever_stands_there_and_through_no_link() {
        let (home, [(one, start), (two, _)]) = two_copies("squad-lay");
        let outside = home.join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("lib.rs"), "theirs\n").unwrap();
        let place = &two.place;
        // A folder led elsewhere, a file where a folder was, one too many, one gone — and what git ignores.
        std::fs::remove_dir_all(place.join("src")).unwrap();
        glut::own::link(&outside, place.join("src")).unwrap();
        std::fs::remove_dir_all(place.join("tests")).unwrap();
        std::fs::write(place.join("tests"), "no folder\n").unwrap();
        std::fs::write(place.join("new.txt"), "new\n").unwrap();
        std::fs::remove_file(place.join("a.txt")).unwrap();
        std::fs::write(place.join(".gitignore"), "built/\n").unwrap();
        std::fs::create_dir(place.join("built")).unwrap();
        std::fs::write(place.join("built/x"), "x").unwrap();
        lay(&one, &start, &two).unwrap();
        for file in ["src/lib.rs", "tests/old.rs", "a.txt"] {
            let laid = std::fs::read(place.join(file)).unwrap();
            assert_eq!(laid, std::fs::read(one.place.join(file)).unwrap(), "{file}");
        }
        assert!(!place.join("new.txt").exists() && place.join("built/x").exists());
        assert_eq!(
            std::fs::read_to_string(outside.join("lib.rs")).unwrap(),
            "theirs\n"
        );
        // A file where the other one has a folder.
        std::fs::remove_dir_all(one.place.join("tests")).unwrap();
        std::fs::write(one.place.join("tests"), "a file\n").unwrap();
        let now = snapshot(&one).unwrap();
        assert_eq!(lay(&one, &now, &two).unwrap(), now);
        assert!(place.join("tests").is_file());
        let _ = std::fs::remove_dir_all(home.parent().unwrap());
    }

    /// Git for Windows checks files out with `\r\n` and keeps them with `\n`, by a setting of the whole system.
    #[test]
    fn an_arena_clone_has_the_line_ends_of_the_owners_folder() {
        let (home, top) = repo("arena-line-ends");
        plain(&top, &["config", "core.autocrlf", "true"]).unwrap();
        commit(&top, "kept.txt", "one\r\ntwo\r\nthree\r\n");
        commit(&top, "same.txt", "one\r\n");
        // Written anew as it was: the time is another, the text is not.
        std::fs::write(top.join("same.txt"), "one\r\n").unwrap();
        let begun = "one\r\ntwo\r\nthree\r\nfour\r\n";
        std::fs::write(top.join("kept.txt"), begun).unwrap();

        let tree = clone_for_arena(&home, &pinned(&top), "glut/arena-1").unwrap();
        let read = |dir: &Path, file: &str| std::fs::read_to_string(dir.join(file)).unwrap();
        assert_eq!(read(&tree.place, "same.txt"), "one\r\n");
        let mirrored = mirror(&tree).unwrap();
        assert_eq!(
            (mirrored.copied, read(&tree.place, "kept.txt")),
            (1, begun.into())
        );
        std::fs::write(tree.place.join("kept.txt"), begun.replace("two", "2")).unwrap();

        let now = snapshot(&tree).unwrap();
        let taken = apply(&tree, &mirrored.start, &now, &head(&tree.repo).unwrap()).unwrap();
        assert_eq!(taken.files, ["kept.txt"]);
        assert_eq!(read(&top, "kept.txt"), begun.replace("two", "2"));
        remove(&tree, true).unwrap();
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn an_arena_winner_brings_no_link_git_folder_or_protected_secret_or_tool_name() {
        let (home, top) = repo("arena-refuse");
        let repo = pinned(&top);
        let head_then = head(&repo).unwrap();
        let tree = clone_for_arena(&home, &repo, "glut/arena-1").unwrap();
        let start = mirror(&tree).unwrap().start;
        assert!(
            apply(&tree, &start, &written(&tree).unwrap(), &head_then).is_err(),
            "nothing changed"
        );
        glut::own::link("/etc/hosts", tree.place.join("hosts")).unwrap();
        assert!(apply(&tree, &start, &written(&tree).unwrap(), &head_then).is_err());
        assert!(std::fs::symlink_metadata(top.join("hosts")).is_err());
        std::fs::remove_file(tree.place.join("hosts")).unwrap();
        for files in [
            &[".gitattributes"][..],
            &["sub/.envrc"],
            &["config.env"],
            &["keys/deploy.pem"],
            &[".claude/settings.json"],
            &["crates/x/.cargo/config.toml"],
            &["web/.vscode/tasks.json"],
            &["vendor/x.git/HEAD"],
            &["vendor/bare/HEAD", "vendor/bare/objects/info/packs"],
            &["HEAD", "refs/heads/main"],
            &["vendor/foo/head", "vendor/foo/Objects/x"],
            // As the owner's disk reads them: a repository, though no name is written as git writes it.
            &[
                "fx/HEAD",
                "fx/con\u{FB01}g",
                "fx/object\u{17F}/k",
                "fx/ref\u{17F}/k",
            ],
            &["\u{E9}/HEAD", "e\u{301}/objects/k", "e\u{301}/refs/k"],
            &["web/.lfscon\u{FB01}g"],
        ] {
            for name in files {
                let path = tree.place.join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, "x\n").unwrap();
            }
            assert!(
                apply(&tree, &start, &written(&tree).unwrap(), &head_then).is_err(),
                "{files:?}"
            );
            for name in files {
                assert!(!top.join(name).exists(), "{name}");
                std::fs::remove_file(tree.place.join(name)).unwrap();
            }
        }
        // A `HEAD` alone is a file like any other.
        std::fs::write(tree.place.join("HEAD"), "notes\n").unwrap();
        assert_eq!(
            apply(&tree, &start, &written(&tree).unwrap(), &head_then)
                .unwrap()
                .files
                .len(),
            1
        );
        remove(&tree, true).unwrap();
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn an_arena_winner_does_not_turn_a_tracked_link_elsewhere() {
        let (home, top) = repo("arena-link");
        glut::own::link("a.txt", top.join("lk")).unwrap();
        plain(&top, &["add", "lk"]).unwrap();
        plain(
            &top,
            &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "lk"],
        )
        .unwrap();
        let repo = pinned(&top);
        let head_then = head(&repo).unwrap();
        let tree = clone_for_arena(&home, &repo, "glut/arena-1").unwrap();
        let start = mirror(&tree).unwrap().start;
        std::fs::remove_file(tree.place.join("lk")).unwrap();
        glut::own::link("/etc/hosts", tree.place.join("lk")).unwrap();
        assert!(taking(&tree, &start, None).is_err());
        let now = written(&tree).unwrap();
        assert!(apply(&tree, &start, &now, &head_then).is_err());
        assert_eq!(
            std::fs::read_link(top.join("lk")).unwrap(),
            Path::new("a.txt")
        );
        remove(&tree, true).unwrap();
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    /// Git takes a junction for a folder: a copy's work would hold the owner's keys, or be written over them, and a
    /// worktree that goes would take them along.
    #[cfg(windows)]
    #[test]
    fn no_work_comes_goes_or_is_removed_through_a_junction() {
        let (home, top) = repo("junction");
        let outside = top.parent().unwrap().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("notes.txt"), "the owner's").unwrap();
        let alone = || {
            let there = std::fs::read_dir(&outside).unwrap();
            let there: Vec<_> = there.map(|entry| entry.unwrap().file_name()).collect();
            assert_eq!(there, ["notes.txt"]);
        };
        let repo = pinned(&top);
        let head_then = head(&repo).unwrap();
        let tree = clone_for_arena(&home, &repo, "glut/arena-1").unwrap();
        let start = mirror(&tree).unwrap().start;
        for way in ["way", "ignored"] {
            glut::junctions::make(&tree.place.join(way), &outside);
        }
        let store = tree.pin().git_dir.join("info");
        std::fs::create_dir_all(&store).unwrap();
        std::fs::write(store.join("exclude"), "ignored\n").unwrap();
        std::fs::create_dir_all(tree.place.join("sub")).unwrap();
        std::fs::write(tree.place.join("sub/c.txt"), "new\n").unwrap();
        let now = written(&tree).unwrap();
        assert_eq!(
            taking(&tree, &start, Some(&now)).unwrap().files,
            ["sub/c.txt"]
        );
        glut::junctions::make(&top.join("sub"), &outside);
        let why = apply(&tree, &start, &now, &head_then).unwrap_err();
        assert!(why.contains("sub leads elsewhere"), "{why}");
        alone();
        remove(&tree, true).unwrap();
        alone();
        std::fs::remove_dir(top.join("sub")).unwrap();
        // What the owner's folder holds behind one is in no copy either.
        glut::junctions::make(&top.join("way"), &outside);
        let tree = clone_for_arena(&home, &repo, "glut/arena-2").unwrap();
        mirror(&tree).unwrap();
        assert!(!tree.place.join("way").exists());
        remove(&tree, true).unwrap();
        std::fs::remove_dir(top.join("way")).unwrap();
        // A session's worktree, which git removes.
        let tree = add(&home, &repo, "glut/own").unwrap();
        glut::junctions::make(&tree.place.join("way"), &outside);
        remove(&tree, true).unwrap();
        assert!(!tree.place.exists());
        alone();
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn a_check_copy_holds_the_tasks_start_the_checked_patch_and_the_check_alone() {
        let (home, top) = repo("arena-check-copy");
        let tree = clone_for_arena(&home, &pinned(&top), "glut/arena-1").unwrap();
        let start = mirror(&tree).unwrap().start;
        std::fs::write(tree.place.join("a.txt"), "changed\n").unwrap();
        std::fs::write(tree.place.join("b.txt"), "new\n").unwrap();
        let now = snapshot(&tree).unwrap();
        // What the model does after the snapshot is not in it.
        std::fs::write(tree.place.join("late.txt"), "late\n").unwrap();
        let task = top.parent().unwrap().join("task");
        std::fs::create_dir_all(task.join("check")).unwrap();
        std::fs::create_dir_all(task.join("start")).unwrap();
        std::fs::write(task.join("start/a.txt"), "one\n").unwrap();
        std::fs::write(task.join("check.sh"), "exit 0\n").unwrap();
        std::fs::write(task.join("check/t.py"), "pass\n").unwrap();
        let place = top.parent().unwrap().join("checks/glut-arena-1");
        std::fs::create_dir_all(place.parent().unwrap()).unwrap();
        glut::own::link("/tmp", &place).unwrap();
        check_copy(&tree, &start, &now, &task, &place).unwrap();
        assert!(
            std::fs::symlink_metadata(&place).unwrap().is_dir(),
            "the link went, a folder stands"
        );
        let read = |name: &str| std::fs::read_to_string(place.join(name)).unwrap();
        assert_eq!(read("a.txt"), "changed\n");
        assert_eq!(read("b.txt"), "new\n");
        assert!(!place.join("late.txt").exists());
        assert_eq!(read(".arena/check.sh"), "exit 0\n");
        assert_eq!(read(".arena/check/t.py"), "pass\n");
        let status = plain(&place, &["status", "--porcelain", "--untracked-files=all"]).unwrap();
        let mut changed: Vec<&str> = status
            .lines()
            .filter_map(|line| line.split_whitespace().last())
            .collect();
        changed.sort_unstable();
        assert_eq!(
            changed,
            ["a.txt", "b.txt"],
            "its own repository's one commit is the start"
        );
        // A link the model made is refused for the check as for a take.
        glut::own::link("/etc/hosts", tree.place.join("hosts")).unwrap();
        let now = snapshot(&tree).unwrap();
        assert!(check_copy(&tree, &start, &now, &task, &place).is_err());
        std::fs::remove_file(tree.place.join("hosts")).unwrap();
        remove(&tree, true).unwrap();
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn an_arena_snapshot_runs_no_filter_the_models_attributes_name() {
        let (home, top) = repo("arena-filter");
        let tree = clone_for_arena(&home, &pinned(&top), "glut/arena-1").unwrap();
        // A filter in the owner's own git config, chosen by the model's attributes for every file it writes.
        let owner = top.parent().unwrap().join("owner-home");
        let mark = top.parent().unwrap().join("ran");
        std::fs::create_dir_all(&owner).unwrap();
        std::fs::write(
            owner.join(".gitconfig"),
            format!(
                "[filter \"x\"]\n\tclean = touch {}\n",
                glut::paths::text(&mark)
            ),
        )
        .unwrap();
        std::fs::write(tree.place.join(".gitattributes"), "* filter=x\n").unwrap();
        std::fs::write(tree.place.join("b.txt"), "b\n").unwrap();
        let staged = |(mut command, limit): (Command, Duration)| {
            // Git for Windows goes by `HOME` too, and makes it from other variables where there is none.
            command
                .env(glut::ambient::HOME, &owner)
                .env("HOME", &owner)
                .env_remove("XDG_CONFIG_HOME");
            run_bytes(command, limit, None).unwrap();
        };
        staged(alone(&tree.pin(), &["add", "--all"]));
        assert!(!mark.exists(), "the arena's git ran no filter");
        staged(super::pinned(
            &tree.pin(),
            &["add", "--all", "--renormalize"],
        ));
        assert!(mark.exists(), "the owner's git would have");
        remove(&tree, true).unwrap();
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    /// A repository in `dir` with one commit and a change after it, whose own `config` names a program for every file:
    /// git runs it as soon as it looks at what changed in there. The file that says it ran.
    fn planted(dir: &Path, mark: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        plain(dir, &["init", "-q"]).unwrap();
        for (key, value) in [("user.email", "test@example.com"), ("user.name", "Test")] {
            plain(dir, &["config", key, value]).unwrap();
        }
        commit(dir, "f.txt", "one\n");
        std::fs::write(dir.join(".gitattributes"), "* filter=x\n").unwrap();
        let clean = format!("touch {}; cat", glut::paths::text(mark));
        plain(dir, &["config", "filter.x.clean", &clean]).unwrap();
        std::fs::write(dir.join("f.txt"), "two\n").unwrap();
    }

    /// Git looks into every repository its index names, with what that one's `config` says (security audit
    /// 2026-12-25): a command puts one there and names it, and Glut's own git ran the program outside the sandbox.
    #[test]
    fn no_call_of_gluts_looks_into_a_repository_the_index_names() {
        let (home, top) = repo("planted");
        let base = top.parent().unwrap().to_path_buf();
        let mark = base.join("ran");
        // A submodule of the project's own keeps its commit; it stands in the copy as an empty folder.
        planted(&top.join("own"), &mark);
        plain(&top, &["add", "own"]).unwrap();
        commit(&top, "c.txt", "own\n");
        let _ = std::fs::remove_file(&mark);
        let owner = pinned(&top);

        let tree = clone_for_arena(&home, &owner, "glut/arena-1").unwrap();
        let start = mirror(&tree).unwrap().start;
        assert!(!mark.exists(), "the owner's changes were read without it");
        // No name on Windows holds a line break.
        let odd = if cfg!(windows) {
            "odd name"
        } else {
            "line\nbreak"
        };
        for name in ["own", "deep/er/theirs", odd] {
            planted(&tree.place.join(name), &mark);
        }
        let _ = std::fs::remove_file(&mark);
        // Named by the first, looked into by the second, were it not taken out before.
        let first = snapshot(&tree).unwrap();
        for _ in 0..2 {
            assert_eq!(snapshot(&tree).unwrap(), first);
        }
        assert!(!mark.exists(), "a snapshot ran it");
        let listed = |id: &str| git_alone_text(&tree.pin(), &["ls-tree", "-r", id]).unwrap();
        let own = |id: &str| {
            let listed = listed(id);
            let line = listed.lines().find(|line| line.ends_with("\town"));
            line.map(str::to_owned)
        };
        assert!(own(&start).is_some() && own(&start) == own(&first));
        assert!(
            listed(&first).contains("\tdeep/er/theirs"),
            "no work is lost unseen"
        );

        // Nor any look at a worktree, or at the owner's folder.
        let beside = add(&home, &owner, "glut/pane-2").unwrap();
        planted(&beside.place.join("theirs"), &mark);
        plain(&beside.place, &["add", "theirs"]).unwrap();
        let _ = std::fs::remove_file(&mark);
        assert_eq!(standing(&beside).unwrap().uncommitted, 1);
        assert_eq!(uncommitted_beside(&beside).unwrap(), 0);
        assert!(mirrors(&owner, &top));
        let _ = take_over(&beside);
        commit(&beside.place, "d.txt", "theirs\n");
        let _ = std::fs::remove_file(&mark);
        assert_eq!(
            standing(&beside).unwrap().uncommitted,
            1,
            "work in a repository there counts, though nothing of it is read"
        );
        let _ = take_over(&beside);
        // Merged into the folder where the project's own stands, with a change in it.
        let merged = add(&home, &owner, "glut/pane-3").unwrap();
        commit(&merged.place, "e.txt", "e\n");
        let _ = std::fs::remove_file(&mark);
        let said = take_over(&merged).unwrap();
        assert!(
            said.contains("merged into main") && top.join("e.txt").exists(),
            "{said}"
        );
        assert!(!mark.exists(), "a look ran it");
        // The owner's own git does: this is what all of the above is about.
        plain(&beside.place, &["status"]).unwrap();
        assert!(
            mark.exists(),
            "git no longer looks in there: the guards may go"
        );
        remove(&tree, true).unwrap();
        let _ = std::fs::remove_dir_all(base);
    }

    /// Whoever swaps a folder for a link while a copy is made brings nothing into it from elsewhere.
    #[test]
    fn a_file_is_opened_through_no_link_on_its_way() {
        let (_, top) = repo("below");
        let base = top.parent().unwrap().to_path_buf();
        std::fs::create_dir_all(base.join("elsewhere")).unwrap();
        std::fs::write(base.join("elsewhere/key.txt"), "secret").unwrap();
        std::fs::create_dir_all(top.join("d/e")).unwrap();
        std::fs::write(top.join("d/e/f.txt"), "f").unwrap();
        glut::own::link(base.join("elsewhere"), top.join("d/link")).unwrap();
        glut::own::link(base.join("elsewhere/key.txt"), top.join("key.txt")).unwrap();
        for name in ["a.txt", "d/e/f.txt"] {
            assert!(glut::own::open_below(&top, name).is_some(), "{name}");
        }
        for name in [
            "d/link/key.txt",
            "key.txt",
            "../elsewhere/key.txt",
            "d/../d/e/f.txt",
            "gone/f.txt",
        ] {
            assert!(glut::own::open_below(&top, name).is_none(), "{name}");
        }
        let _ = std::fs::remove_dir_all(base);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_locked_file_in_a_copy_does_not_keep_it_for_ever() {
        let (home, top) = repo("locked");
        let base = top.parent().unwrap().to_path_buf();
        std::fs::write(base.join("mine.txt"), "mine").unwrap();
        let locks = |flags: &str, path: &Path| {
            let set = Command::new("/usr/bin/chflags")
                .arg(flags)
                .arg(path)
                .status();
            assert!(set.unwrap().success());
        };
        let tree = clone_for_arena(&home, &pinned(&top), "glut/arena-1").unwrap();
        std::fs::create_dir_all(tree.place.join("d")).unwrap();
        std::fs::write(tree.place.join("d/kept.txt"), "x").unwrap();
        glut::own::link(base.join("mine.txt"), tree.place.join("d/link")).unwrap();
        for path in [
            tree.place.join("d/kept.txt"),
            tree.place.join("d"),
            base.join("mine.txt"),
        ] {
            locks("uchg", &path);
        }
        remove(&tree, true).unwrap();
        assert!(!tree.place.exists());
        let refused = std::fs::remove_file(base.join("mine.txt")).is_err();
        assert!(
            refused,
            "what a link there leads to stays as the owner set it"
        );
        locks("nouchg", &base.join("mine.txt"));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_worktree_is_made_below_home_and_taken_over_into_the_repositorys_branch() {
        let (home, top) = repo("over");
        let repo = pinned(&top);
        assert_eq!(proposed_branch(&repo, 2), "glut/pane-2");
        let tree = add(&home, &repo, "glut/pane-2").unwrap();
        // Where it really lies: a session begins in no folder a link leads to.
        let dir = home.join(DIR).real().unwrap();
        assert!(tree.place.starts_with(dir) && tree.place.join("a.txt").exists());
        assert_eq!(tree.into.as_deref(), Some("main"));
        assert_eq!(
            proposed_branch(&repo, 2),
            "glut/pane-2-2",
            "the name is taken now"
        );
        assert!(
            repo_of(&tree.place).is_err(),
            "worktrees are made from the repository's own folder"
        );
        commit(&tree.place, "b.txt", "two\n");
        assert_eq!(
            standing(&tree).unwrap(),
            Standing {
                uncommitted: 0,
                ahead: 1
            }
        );
        std::fs::write(tree.place.join("c.txt"), "loose\n").unwrap();
        assert!(take_over(&tree).unwrap_err().says.contains("not committed"));
        std::fs::remove_file(tree.place.join("c.txt")).unwrap();
        let said = take_over(&tree).unwrap();
        assert!(said.contains("merged into main"), "{said}");
        assert!(top.join("b.txt").exists() && !tree.place.exists());
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn a_conflict_changes_nothing_and_discarding_needs_force_for_work_it_loses() {
        let (home, top) = repo("conflict");
        let repo = pinned(&top);
        let tree = add(&home, &repo, "glut/pane-2").unwrap();
        commit(&tree.place, "a.txt", "theirs\n");
        commit(&top, "a.txt", "ours\n");
        let refused = take_over(&tree).unwrap_err();
        assert_eq!(refused.conflicts, ["a.txt"]);
        assert!(refused.says.contains("nothing was merged: a.txt"));
        assert_eq!(
            std::fs::read_to_string(top.join("a.txt")).unwrap(),
            "ours\n"
        );
        assert!(
            plain(&top, &["status", "--porcelain"]).unwrap().is_empty(),
            "the merge was taken back"
        );
        assert!(standing(&tree).unwrap().loses_work());
        assert!(
            remove(&tree, false).is_err(),
            "work is not lost without force"
        );
        assert!(tree.place.exists(), "nothing went on a refusal");
        remove(&tree, true).unwrap();
        assert!(!tree.place.exists());
        assert!(add(&home, &repo, "no..name").is_err());
        // An option to git is no branch name.
        assert!(add(&home, &repo, "-D").is_err() && add(&home, &repo, "@").is_err());
        assert!(
            add(&home, &repo, "glut/\u{202e}evil").is_err(),
            "no character that turns text"
        );
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn a_file_the_owners_config_hides_from_git_is_counted_before_its_worktree_goes() {
        let (home, top) = repo("hidden");
        plain(&top, &["config", "status.showUntrackedFiles", "no"]).unwrap();
        let tree = begin(&home, &top, "Fix it").unwrap();
        std::fs::create_dir(tree.place.join("new")).unwrap();
        for name in ["new/b.txt", "new/c.txt"] {
            std::fs::write(tree.place.join(name), "loose\n").unwrap();
        }
        assert_eq!(standing(&tree).unwrap().uncommitted, 2);
        assert!(remove(&tree, false).is_err() && tree.place.exists());
        assert_eq!(uncommitted_beside(&tree).unwrap(), 0);
        std::fs::write(top.join("d.txt"), "loose\n").unwrap();
        assert_eq!(uncommitted_beside(&tree).unwrap(), 1);
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn a_look_names_what_git_ignores_and_tells_a_file_written_once_more() {
        let (home, top) = repo("look");
        commit(&top, ".gitignore", "secret.txt\ndata/\ntarget/\n");
        let tree = begin(&home, &top, "Fix it").unwrap();
        let empty = look(&tree).unwrap();
        assert!(!empty.loses() && empty.strayed.is_none());
        for name in ["data", "target"] {
            std::fs::create_dir(tree.place.join(name)).unwrap();
            std::fs::write(tree.place.join(name).join("x"), "x").unwrap();
        }
        std::fs::write(tree.place.join("secret.txt"), "x").unwrap();
        let ignored = look(&tree).unwrap();
        assert_eq!(ignored.ignored, ["data/", "secret.txt"], "no build's");
        assert!(ignored.loses() && !ignored.standing.loses_work());
        std::fs::write(tree.place.join("b.txt"), "one\n").unwrap();
        let first = look(&tree).unwrap();
        assert_eq!(first, look(&tree).unwrap());
        std::fs::write(tree.place.join("b.txt"), "one more\n").unwrap();
        let second = look(&tree).unwrap();
        assert_eq!(first.standing, second.standing);
        assert_ne!(first.mark, second.mark);
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn a_worktree_is_found_whatever_is_checked_out_and_no_branch_of_the_owners_goes_with_it() {
        let (home, top) = repo("strayed");
        let tree = begin(&home, &top, "Fix it").unwrap();
        let find = || found(&home, &top, &tree.place).unwrap();
        assert_eq!(
            (find().branch, find().git_dir),
            (tree.branch.clone(), tree.git_dir.clone())
        );
        // Another branch in it: its commits stay there, whatever becomes of the worktree.
        plain(&tree.place, &["switch", "-c", "feature"]).unwrap();
        commit(&tree.place, "b.txt", "two\n");
        let on = look(&find()).unwrap();
        assert_eq!(
            (find().branch.as_str(), on.standing.ahead),
            ("glut/fix-it", 1)
        );
        assert_eq!(on.strayed.as_deref(), Some("feature"));
        assert!(!on.loses());
        let refused = take_over(&find()).unwrap_err().says;
        assert!(refused.contains("another branch"), "{refused}");
        assert!(!top.join("b.txt").exists() && tree.place.exists());
        // On none: what was committed there is nowhere else.
        plain(&tree.place, &["checkout", "--detach"]).unwrap();
        plain(&tree.place, &["branch", "-D", "feature"]).unwrap();
        assert_eq!(look(&find()).unwrap().lost.ahead, 1);
        // Renamed by its agent: that one is taken over, and stays.
        plain(&tree.place, &["switch", "glut/fix-it"]).unwrap();
        plain(&tree.place, &["branch", "-m", "fix/login"]).unwrap();
        commit(&tree.place, "c.txt", "three\n");
        let renamed = find();
        assert_eq!(renamed.branch, "fix/login");
        assert!(!renamed.has_own_branch() && !look(&renamed).unwrap().loses());
        take_over(&renamed).unwrap();
        assert!(top.join("c.txt").exists() && !tree.place.exists());
        plain(&top, &["rev-parse", "--verify", "refs/heads/fix/login"]).unwrap();
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn a_branch_of_the_owners_called_as_the_folder_is_stays() {
        let (home, top) = repo("alike");
        let tree = begin(&home, &top, "Fix it").unwrap();
        assert!(tree.has_own_branch());
        plain(&tree.place, &["switch", "-c", "glut-fix-it"]).unwrap();
        plain(&tree.place, &["branch", "-D", "glut/fix-it"]).unwrap();
        let tree = found(&home, &top, &tree.place).unwrap();
        assert_eq!(tree.branch, "glut-fix-it");
        assert!(!tree.has_own_branch());
        remove(&tree, true).unwrap();
        plain(&top, &["rev-parse", "--verify", "refs/heads/glut-fix-it"]).unwrap();
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn an_unused_worktree_with_a_file_git_ignores_stays() {
        let (home, top) = repo("unused");
        commit(&top, ".gitignore", ".env.local\n");
        let (one, other) = (
            begin(&home, &top, "").unwrap(),
            begin(&home, &top, "").unwrap(),
        );
        std::fs::write(one.place.join(".env.local"), "x").unwrap();
        let stays = remove_unused(&one).unwrap_err();
        let place = one.place.display().to_string();
        assert!(stays.contains(&place) && one.place.exists(), "{stays}");
        remove_unused(&other).unwrap();
        assert!(!other.place.exists());
        std::fs::remove_dir_all(&one.place).unwrap();
        remove_unused(&one).unwrap();
        let gone = found(&home, &top, &one.place).unwrap_err();
        assert!(gone.contains("not there any more"), "{gone}");
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn a_repository_whose_config_could_run_a_program_gets_no_worktree() {
        let (home, top) = repo("config");
        let repo = pinned(&top);
        plain(&top, &["config", "filter.ev.smudge", "touch MARK"]).unwrap();
        let found = repo_of(&top).unwrap_err();
        assert!(found.contains("filter.ev.smudge"), "found already: {found}");
        let refused = add(&home, &repo, "glut/pane-2").unwrap_err();
        assert!(refused.contains("filter.ev.smudge"), "{refused}");
        assert!(!top.join("MARK").exists() && !home.join(DIR).exists());
        plain(&top, &["config", "--unset", "filter.ev.smudge"]).unwrap();
        plain(&top, &["config", "hook.ev.command", "touch MARK"]).unwrap();
        assert!(
            add(&home, &repo, "glut/pane-2")
                .unwrap_err()
                .contains("hook.ev.command")
        );
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn a_take_over_never_brings_in_what_the_sandbox_protects() {
        let (home, top) = repo("protected");
        let repo = pinned(&top);
        let tree = add(&home, &repo, "glut/pane-2").unwrap();
        commit(&tree.place, "sub/.envrc", "echo hi\n");
        let refused = take_over(&tree).unwrap_err().says;
        assert!(refused.contains("sub/.envrc"), "{refused}");
        assert!(!top.join("sub/.envrc").exists());
        assert!(
            plain(&top, &["status", "--porcelain"]).unwrap().is_empty(),
            "nothing staged is left"
        );
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn a_lists_first_name_keeps_the_blank_it_begins_with() {
        let (_home, top) = repo("blank");
        commit(&top, " first", "x");
        let listed = git(&pinned(&top).pin(), &["ls-files", "-z"]).unwrap();
        assert_eq!(names(&listed)[0], " first");
        let _ = std::fs::remove_dir_all(&top);
    }

    /// What a branch brings is judged by all it holds, not by its first names and what lies in its worktree (security
    /// audit 2026-12-24).
    #[test]
    fn a_take_over_refuses_at_any_depth_what_would_run_or_lead_out() {
        let (home, top) = repo("deep");
        let repo = pinned(&top);
        std::fs::create_dir_all(top.join(".git/info")).unwrap();
        std::fs::write(
            top.join(".git/info/exclude"),
            "late/\nmine.json\nsettings.local\n",
        )
        .unwrap();
        let taken = |name: &str, make: &dyn Fn(&Path)| {
            let tree = add(&home, &repo, name).unwrap();
            make(&tree.place);
            let said = take_over(&tree).map_err(|stopped| stopped.says);
            if said.is_err() {
                assert!(plain(&top, &["status", "--porcelain"]).unwrap().is_empty());
                remove(&tree, true).unwrap();
            }
            said
        };
        for path in [
            "sub/.vscode/tasks.json",
            "sub/.cargo/config.toml",
            "sub/.v\u{17F}code/tasks.json",
            "sub/.idea/workspace.xml",
            "sub/.env",
            "sub/.lfscon\u{FB01}g",
            "sub/.pre-commit-con\u{FB01}g.yaml",
        ] {
            let refused = taken("glut/one", &|place| commit(place, path, "x")).unwrap_err();
            assert!(refused.contains(path), "{refused}");
        }
        // Only in the index: no file of it ever lay in the worktree.
        let hidden = |place: &Path, path: &str| {
            std::fs::write(place.join("blob"), "x").unwrap();
            let id = plain(place, &["hash-object", "-w", "blob"]).unwrap();
            std::fs::remove_file(place.join("blob")).unwrap();
            let entry = format!("100644,{id},{path}");
            plain(place, &["update-index", "--add", "--cacheinfo", &entry]).unwrap();
            plain(place, &["update-index", "--skip-worktree", path]).unwrap();
        };
        let refused = taken("glut/fx", &|place| {
            for path in ["fx/HEAD", "fx/config", "fx/objects/a", "fx/refs/a"] {
                hidden(place, path);
            }
            plain(place, &["commit", "-m", "fx"]).unwrap();
        });
        assert!(refused.unwrap_err().contains("fx/"));
        assert!(!top.join("fx").exists());
        // The rest of a repository lies there already, in no commit.
        for dir in ["late/objects", "late/refs"] {
            std::fs::create_dir_all(top.join(dir)).unwrap();
        }
        let refused = taken("glut/late", &|place| {
            hidden(place, "late/HEAD");
            plain(place, &["commit", "-m", "late"]).unwrap();
        });
        assert!(refused.unwrap_err().contains("late/HEAD"));
        for to in ["/etc", "../..", "a/../../x", "../.git/hooks"] {
            let refused = taken("glut/link", &|place| {
                std::fs::create_dir_all(place.join("sub")).unwrap();
                glut::own::link(to, place.join("sub/link")).unwrap();
                plain(place, &["add", "."]).unwrap();
                plain(place, &["commit", "-m", "link"]).unwrap();
            });
            assert!(refused.unwrap_err().contains("sub/link"), "{to}");
        }
        // What git ignores it would overwrite unsaid.
        std::fs::write(top.join("mine.json"), "mine").unwrap();
        let refused = taken("glut/own", &|place| {
            std::fs::write(place.join("mine.json"), "theirs").unwrap();
            plain(place, &["add", "-f", "mine.json"]).unwrap();
            plain(place, &["commit", "-m", "own"]).unwrap();
        });
        assert!(refused.unwrap_err().contains("mine.json"));
        // Nor one the disk opens by another name.
        std::fs::write(top.join("settings.local"), "mine").unwrap();
        if top.join("\u{17F}ettings.local").exists() {
            let refused = taken("glut/fold", &|place| {
                commit(place, "\u{17F}ettings.local", "theirs");
            });
            assert!(refused.unwrap_err().contains("settings.local"));
        }
        assert_eq!(
            std::fs::read_to_string(top.join("mine.json")).unwrap(),
            "mine"
        );
        // The rest goes on as it did.
        taken("glut/good", &|place| {
            commit(place, "sub/.github/ci.yml", "x");
            commit(place, ".env.example", "KEY=");
            glut::own::link("../.env.example", place.join("sub/link")).unwrap();
            plain(place, &["add", "."]).unwrap();
            plain(place, &["commit", "-m", "link"]).unwrap();
        })
        .unwrap();
        assert!(top.join("sub/link").exists());
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn a_kept_worktree_is_found_again_by_its_branch_alone_and_never_by_what_it_says_of_itself() {
        let (home, top) = repo("kept");
        let repo = pinned(&top);
        let made = add(&home, &repo, "glut/pane-2").unwrap();
        let found = reopen(&home, &repo, "glut/pane-2", made.into.clone()).unwrap();
        assert_eq!(
            (found.git_dir.clone(), found.branch.clone()),
            (made.git_dir.clone(), made.branch.clone())
        );
        assert_eq!(found.place, made.place.real().unwrap());
        // Its `.git` file is an agent's to write: the repository's own list decides where its git folder is.
        std::fs::write(made.place.join(".git"), "gitdir: /tmp/elsewhere\n").unwrap();
        assert_eq!(
            reopen(&home, &repo, "glut/pane-2", None).unwrap().git_dir,
            made.git_dir
        );
        assert!(
            reopen(&home, &repo, "glut/pane-9", None).is_err(),
            "no such worktree"
        );
        assert!(
            reopen(&home, &repo, "../../etc", None).is_err(),
            "no branch name"
        );
        assert!(reopen(&home, &repo, "glut/pane-2", Some("-D".into())).is_err());
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_worktree_removed_by_hand_is_still_discarded_and_a_redirected_git_folder_is_refused() {
        let (home, top) = repo("gone");
        let repo = pinned(&top);
        let tree = add(&home, &repo, "glut/pane-2").unwrap();
        std::fs::remove_dir_all(&tree.place).unwrap();
        assert_eq!(standing(&tree).unwrap(), Standing::default());
        remove(&tree, false).unwrap();
        assert!(
            plain(
                &top,
                &["rev-parse", "--verify", "--quiet", "refs/heads/glut/pane-2"]
            )
            .is_err()
        );
        std::fs::write(top.join(".git/commondir"), "/tmp/elsewhere\n").unwrap();
        assert!(
            !matches!(repo_of(&top), Ok(Some(_))),
            "a git folder pointed elsewhere is refused"
        );
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn standing_reads_as_the_owner_says_it_and_only_safe_keys_pass() {
        assert_eq!(Standing::default().said(), "nothing new");
        assert_eq!(
            Standing {
                uncommitted: 1,
                ahead: 3
            }
            .said(),
            "3 commits, 1 uncommitted file"
        );
        assert!(
            safe_key("remote.origin.url") && safe_key("core.bare") && safe_key("Branch.Main.Merge")
        );
        assert!(
            !safe_key("filter.lfs.smudge") && !safe_key("include.path") && !safe_key("gpg.program")
        );
        assert!(!safe_key("remote.origin.uploadpack") && !safe_key("core.sshcommand"));
        assert!(safe_key("branch.v1.2.merge"), "a subsection with dots");
        assert!(!safe_key("core.origin.url") && !safe_key("remote.url"));
        assert!(
            protected(".claude/settings.json") && protected(".Claude/x") && protected("sub/.envrc")
        );
        assert!(protected("deep/.GitAttributes") && protected(".idea/workspace.xml"));
        assert!(!protected("src/main.rs") && !protected("docs/claude.md"));
    }
}
