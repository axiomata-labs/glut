//! What a mount cannot say as a pattern (T59): Seatbelt refuses any `.env` at any depth and any new `.git`, `.envrc`
//! or protected name by a regex, existing or not; bubblewrap covers only what is there when the command starts. So
//! before every command the roots are searched for what to cover, and right after it for what it made that a pattern
//! would have refused — moved to a quarantine below `~/.glut`, never deleted.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsString;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use super::built::{IN_PACKAGES, is_built};
use super::links::{self, Hop, Link, Search, UnderWay};
use super::{GIT_RUNS, JJ_RUNS, PACKAGED, PACKAGES, PROTECTED_IN_ROOT};

/// Folders searched for git's folders alone where they carry their tool's mark: what a build or a package manager
/// fills, where a project keeps no `.env` of its own. One of such a name without its mark is searched like any other —
/// a command could name a folder so to hide an `.env` in it — and one that carries it only since the command ran is
/// searched for `.env` files whole too ([`Filled`]). Git folders are searched on their own ([`guard_git_dir`]).
const SKIPPED: [(&str, &[&str]); 5] = [
    ("target", &["CACHEDIR.TAG"]),
    (
        "node_modules",
        &[
            ".package-lock.json",
            ".yarn-state.yml",
            ".modules.yaml",
            ".yarn-integrity",
        ],
    ),
    (".venv", &["pyvenv.cfg"]),
    ("venv", &["pyvenv.cfg"]),
    (".jj", &["repo"]),
];

/// The most entries one search looks at: a folder beside the working one may hold many projects. Past it the search
/// stops, [`Found::complete`] says so, and no command runs ([`super::Policy::command`]): what was not seen is not
/// covered.
pub const MAX_ENTRIES: usize = 500_000;

/// What one search found, in real paths.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Found {
    /// The `.env` files (`.env`, `.env.*`, `*.env`, `.envrc`, `.envrc.*`) no command reads.
    pub env_files: Vec<PathBuf>,
    /// The links among the secret `.env` files and the protected names ([`links`]), but those to a file closed by its
    /// own name.
    pub links: Vec<Link>,
    /// Those the commands under way in these folders while it searched were started over.
    pub under_way: Vec<Link>,
    /// Every link on the way of those that were left out of [`Self::links`]: the owner's as they are.
    pub(super) passed: BTreeSet<Hop>,
    /// The links a command under way while it searched may have made, each as it was then, if it was still there. They
    /// close what they lead to as the others, but are none of the owner's: Glut puts none back.
    pub(super) doubted: BTreeMap<Hop, Option<Identity>>,
    /// When it began ([`Search::began`]).
    pub(super) began: u64,
    /// What a command may not move, and only a git folder may write: the protected names in a root, every `.git` and
    /// `.envrc` at any depth, a protected name at any depth in a folder beside the working one, and every git folder's
    /// runnable parts — each with what it is now, so one replaced is told from one kept.
    pub guarded: BTreeMap<PathBuf, Guard>,
    /// The git folders found below the roots (a nested repository's or a submodule's `.git`), beside the run's own.
    pub git_dirs: Vec<PathBuf>,
    /// Those of them under another name ([`is_git_folder`]): a bare repository of the project's, or a disguised one.
    pub unnamed_git_dirs: Vec<PathBuf>,
    /// The git folders inside git folders (a submodule's in `modules/`, a worktree's in `worktrees/`).
    pub inner_git_dirs: Vec<PathBuf>,
    /// Every folder the search went through, the roots too: where a watch during the command looks ([`Rules`]).
    pub folders: Vec<PathBuf>,
    /// The folders a build fills ([`super::built`]): what a command that only reads may write.
    pub built: Vec<PathBuf>,
    /// The folders a tool fills that were not searched ([`SKIPPED`]), each by its device and inode.
    pub(super) filled: Filled,
    /// Whether the search saw everything ([`MAX_ENTRIES`]).
    pub complete: bool,
    /// Where it did not, the indexes it could not ask what they name, each with why ([`named_in`]).
    pub(super) not_asked: Vec<(PathBuf, String)>,
    /// The folders it could not list: one a command made unlistable (`chmod 111`) hides what lies in it, which a tool
    /// entering it by its exact path still reads.
    pub unreadable: Vec<PathBuf>,
}

/// The folders a tool fills, told by what they are, not by their name.
type Filled = std::collections::HashSet<(u64, u64)>;

/// One guarded path as the search saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guard {
    /// What makes it this file: another one under the same name is another file.
    id: Identity,
    /// A git folder, one holding git folders (`modules`, `worktrees`) or the `HEAD` of one of another name: written
    /// by commits, only kept in place.
    pub writable: bool,
}

impl Found {
    /// The links that hold for a command started now ([`links`]), those of the earliest command under way first.
    pub(super) fn held_links(&self) -> impl Iterator<Item = &Link> {
        self.under_way.iter().chain(&self.links)
    }
}

/// A guarded path's file, or a link's, as one search saw it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Identity {
    device: u64,
    inode: u64,
    /// When its inode last changed (seconds, nanoseconds).
    changed: (i64, i64),
    size: u64,
    /// What a link names.
    target: Option<PathBuf>,
}

impl Identity {
    /// What lies at `path` now, a link itself.
    pub(super) fn at(path: &Path) -> Option<Self> {
        let meta = std::fs::symlink_metadata(path).ok()?;
        Some(Self::of(path, &meta))
    }

    fn of(path: &Path, meta: &std::fs::Metadata) -> Self {
        // A file system may give a new file the number of one just removed, even within the same tick of its clock:
        // the size and a link's target tell them apart too. Not for a folder, whose time and size move with every
        // entry made in it (a commit, an editor's save). What the sandbox mounts cannot be replaced at all; this
        // tells what it cannot mount (a link) when it is.
        let (device, inode) = (meta.dev(), meta.ino());
        if meta.is_dir() {
            return Identity {
                device,
                inode,
                ..Identity::default()
            };
        }
        Identity {
            device,
            inode,
            changed: (meta.ctime(), meta.ctime_nsec()),
            size: meta.len(),
            target: std::fs::read_link(path).ok(),
        }
    }
}

/// Searches the working folder `root`, the folders `beside` it and the repository's `git_dirs`.
pub fn search(root: &Path, beside: &[PathBuf], git_dirs: &[PathBuf]) -> Found {
    search_since(root, beside, git_dirs, None, MAX_ENTRIES)
}

/// The files in `place`, another folder than a program's own, that it may not read though it reads there: the secret
/// `.env` ones, and what a link among them leads to. Where Linux could not find them all, the place itself; macOS
/// closes every `.env` in the owner's home by its name as well.
///
/// Git's folders too, whole: they keep what was staged and taken back, and what was put aside.
pub(super) fn secrets_in(place: &Path) -> Vec<PathBuf> {
    if place.file_name().is_some_and(|name| name == ".git") || is_git_folder(place) {
        return vec![place.to_path_buf()];
    }
    let found = search(place, &[], &[]);
    let whole = (!found.complete && cfg!(target_os = "linux")).then(|| place.to_path_buf());
    let links = found.links.into_iter().filter(|link| link.secret);
    let led_to = links.map(|link| link.real).filter(|real| real.is_file());
    let files = found.env_files.into_iter().chain(led_to);
    files.chain(found.git_dirs).chain(whole).collect()
}

/// The folders with an index of their own among the roots and what a search `found` there: a repository's, a
/// submodule's, a worktree's.
fn indexed<'a>(roots: impl Iterator<Item = &'a PathBuf>, found: &Found) -> BTreeSet<PathBuf> {
    let git = |path: &&PathBuf| {
        path.file_name()
            .is_some_and(|name| super::folded(&name.to_string_lossy()) == ".git")
    };
    let inner = found
        .guarded
        .keys()
        .filter(git)
        .filter_map(|git| git.parent());
    roots.cloned().chain(inner.map(Path::to_path_buf)).collect()
}

/// What this program saw of a working folder beyond one search.
#[derive(Default)]
struct Past {
    /// The folders with an index of their own ([`indexed`]) when it was last searched whole.
    tops: BTreeSet<PathBuf>,
    /// Whether a search ever gave up there: a command may have hidden a repository then, which a later search takes for
    /// one that was always there.
    gave_up: bool,
}

/// Each working folder's [`Past`], for as long as Glut runs.
static PAST: LazyLock<Mutex<HashMap<PathBuf, Past>>> = LazyLock::new(Mutex::default);

/// Keeps what `found` says of the working folder `root` and those `beside` it for the commands after this one.
fn remember(root: &Path, beside: &[PathBuf], found: &Found) {
    let root = root.to_path_buf();
    let mut past = PAST.lock().unwrap_or_else(PoisonError::into_inner);
    let past = past.entry(root.clone()).or_default();
    if found.complete {
        past.tops = indexed(std::iter::once(&root).chain(beside), found);
    } else {
        past.gave_up = true;
    }
}

/// What each index of `tops` names, however full the folders are: git looks into each repository that is there.
fn named_in(tops: &BTreeSet<PathBuf>) -> Vec<(&PathBuf, Result<Vec<PathBuf>, String>)> {
    /// So many gits at once: a folder may hold a hundred projects, and every command waits for them.
    const AT_ONCE: usize = 8;
    let tops: Vec<&PathBuf> = tops.iter().collect();
    let each = |top: &&'_ PathBuf| crate::snapshot::repositories_named_in(top);
    let mut named = Vec::new();
    for tops in tops.chunks(AT_ONCE) {
        named.extend(std::thread::scope(|scope| {
            let asked: Vec<_> = tops
                .iter()
                .map(|top| scope.spawn(move || each(top)))
                .collect();
            let lost = |_| Err("the look at it ended early".to_owned());
            let answers = asked.into_iter().map(|one| one.join().unwrap_or_else(lost));
            tops.iter().copied().zip(answers).collect::<Vec<_>>()
        }));
    }
    named
}

/// [`search`] after a command, `before` what it found before it: a folder that only now looks like one a tool fills may
/// have been made so to hide a repository in it. At `most` so many entries, and folders in those tools fill.
fn search_since(
    root: &Path,
    beside: &[PathBuf],
    git_dirs: &[PathBuf],
    before: Option<&Found>,
    most: usize,
) -> Found {
    // From here on, so no command ends unseen that led a link elsewhere as it was read.
    let search = Search::begin();
    let mut found = Found {
        complete: true,
        began: search.began(),
        ..Found::default()
    };
    // Each for itself: a `target` filled with folders keeps the search from nothing beside it.
    let mut left = Left {
        entries: most,
        filled: most,
    };
    for name in PROTECTED_IN_ROOT {
        guard(&mut found, root.join(name), false);
    }
    let known = before.map(|before| &before.filled);
    walk(root, false, known, &mut found, &mut left);
    for folder in beside {
        walk(folder, true, known, &mut found, &mut left);
    }
    // The command itself filled them: what it hides behind so much is none git would go into.
    if let Some(before) = before.filter(|before| before.complete && !found.complete) {
        let root = root.to_path_buf();
        let tops = indexed(std::iter::once(&root).chain(beside), before);
        for (top, named) in named_in(&tops) {
            match named {
                Ok(named) => {
                    for path in named {
                        guard(&mut found, top.join(path).join(".git"), true);
                    }
                }
                Err(err) => found.not_asked.push((top.clone(), err)),
            }
        }
    }
    remember(root, beside, &found);
    for dir in git_dirs.iter().chain(found.git_dirs.clone().iter()) {
        guard_git_dir(dir, &mut found);
    }
    found.env_files.sort();
    found.env_files.dedup();
    let closed: std::collections::HashSet<&PathBuf> = found.env_files.iter().collect();
    let (passed, links) = std::mem::take(&mut found.links)
        .into_iter()
        .partition(|link| link.secret && closed.contains(&link.real));
    let passed: Vec<Link> = passed;
    found.links = links;
    found.passed = passed.into_iter().flat_map(|link| link.hops).collect();
    // Another project's say nothing here.
    let tops = std::iter::once(root).chain(beside.iter().map(PathBuf::as_path));
    found.under_way = search
        .links()
        .into_iter()
        .filter(|link| tops.clone().any(|top| link.name.starts_with(top)))
        .collect();
    found.doubted = search.doubts(&found.links, &found.under_way);
    found
}

/// What appeared in `after` that `before` did not hold: made by the command that ran between them. One that was there
/// before under another name only moved with a folder (`mv packages/a packages/b` with a repository in it).
pub fn appeared(before: &Found, after: &Found) -> Vec<PathBuf> {
    // With what a link names: a command may remove one, and make a folder until it gets the freed number.
    fn number(id: &Identity) -> (u64, u64, Option<&Path>) {
        (id.device, id.inode, id.target.as_deref())
    }
    let known: std::collections::HashSet<_> = before
        .guarded
        .values()
        .map(|guard| number(&guard.id))
        .collect();
    // A held link is the owner's as it was: on macOS no command changes one, on Linux Glut put it back
    // ([`links::put_back`]) — one that still names something else could not be. What shows behind one is held where it
    // leads.
    let held = links::hops(before);
    let as_it_was = |at: &Path, now: Option<&Path>| {
        let named = held.get(at);
        named.is_some_and(|target| !cfg!(target_os = "linux") || now == Some(*target))
    };
    let theirs = |path: &Path, now: &Guard| {
        let mut above = path.ancestors().skip(1);
        as_it_was(path, now.id.target.as_deref())
            || above.any(|above| as_it_was(above, std::fs::read_link(above).ok().as_deref()))
    };
    let mut new: Vec<PathBuf> = after
        .guarded
        .iter()
        .filter(|(path, now)| match before.guarded.get(*path) {
            // There at the start, it was mounted as it was — only a link could not be: changed since, the change came
            // from outside the sandbox (the owner's `git config` writes a new `config`), and it stays.
            Some(then) => then.id.target.is_some() && then.id != now.id,
            None => true,
        })
        .filter(|(path, now)| !theirs(path, now))
        .filter(|(path, now)| {
            before.guarded.contains_key(*path) || !known.contains(&number(&now.id))
        })
        .map(|(path, _)| path.clone())
        .collect();
    // A new folder brings what is in it along: only its top is moved.
    new.sort();
    let mut tops: Vec<PathBuf> = Vec::new();
    for path in new {
        if !tops.iter().any(|top| path.starts_with(top)) {
            tops.push(path);
        }
    }
    tops
}

/// Moves each of `paths` below `quarantine`, keeping its whole path there; returns where each went, or why it could
/// not. Glut does this outside the sandbox, so every folder on the way is opened without following a link — one a
/// command put there would lead elsewhere. Where the quarantine lies on another file system, the path is renamed in
/// place to a name nothing runs (`.glut-refused-<n>-<name>`, a link's with `.link` behind it).
pub fn quarantine(paths: &[PathBuf], quarantine: &Path) -> Vec<(PathBuf, Result<PathBuf, String>)> {
    paths
        .iter()
        .enumerate()
        .map(|(at, path)| {
            let moved = move_away(path, quarantine, at).map_err(|err| err.to_string());
            (path.clone(), moved)
        })
        .collect()
}

pub(crate) fn move_away(path: &Path, quarantine: &Path, at: usize) -> std::io::Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    links::takes(path);
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(std::io::Error::other("not a path to move"));
    };
    let made = |held: PathBuf| {
        let mut dirs = std::fs::DirBuilder::new();
        dirs.recursive(true)
            .mode(0o700)
            .create(&held)
            .map(|()| held)
    };
    let whole = quarantine.join(parent.strip_prefix("/").unwrap_or(parent));
    let held = made(whole).or_else(|err| match err.kind() {
        // As long as the system takes a path, or nearly, it is too long below the quarantine.
        std::io::ErrorKind::InvalidFilename => {
            made(quarantine.join(format!("too-long-{}", next())))
        }
        _ => Err(err),
    })?;
    let target = held.join(name);
    let from = open_without_links(parent)?;
    let to = rustix::fs::open(
        &held,
        rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::CLOEXEC | rustix::fs::OFlags::RDONLY,
        rustix::fs::Mode::empty(),
    )?;
    match rustix::fs::renameat(&from, name, &to, name) {
        Ok(()) => Ok(target),
        Err(rustix::io::Errno::XDEV) => {
            let mut refused = std::ffi::OsString::from(format!(".glut-refused-{at}-"));
            refused.push(name);
            let no_link = rustix::fs::AtFlags::SYMLINK_NOFOLLOW;
            let mode = rustix::fs::statat(&from, name, no_link)?.st_mode;
            if rustix::fs::FileType::from_raw_mode(mode) == rustix::fs::FileType::Symlink {
                // Still called an `.env` file, it would close what it leads to from here as well.
                refused.push(".link");
            }
            rustix::fs::renameat(&from, name, &from, refused.as_os_str())?;
            Ok(parent.join(refused))
        }
        Err(err) => Err(err.into()),
    }
}

/// The folder `path` (absolute), opened one part at a time, none of them a link.
pub(crate) fn open_without_links(path: &Path) -> std::io::Result<rustix::fd::OwnedFd> {
    use rustix::fs::{Mode, OFlags};
    let flags = OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::RDONLY;
    let mut folder = rustix::fs::open("/", flags, Mode::empty())?;
    for part in path.components() {
        match part {
            std::path::Component::RootDir => {}
            std::path::Component::Normal(name) => {
                folder = rustix::fs::openat(&folder, name, flags, Mode::empty())?
            }
            _ => return Err(std::io::Error::other("not a plain path")),
        }
    }
    Ok(folder)
}

/// A command's search from before it ran, to tell what it made once it ended.
#[derive(Debug)]
pub struct Watch {
    /// `None` once settled.
    before: Option<Found>,
    /// The watch while the command runs (Linux): what it makes is moved away at once.
    #[cfg(target_os = "linux")]
    watcher: Option<super::watcher::Watcher>,
    root: PathBuf,
    beside: Vec<PathBuf>,
    git_dirs: Vec<PathBuf>,
    home: PathBuf,
    quarantine: PathBuf,
    /// All a command that only reads writes ([`super::Policy::reading`]): what appears elsewhere is another's.
    only_in: Option<Vec<PathBuf>>,
    /// The folders a command writes in.
    places: Vec<PathBuf>,
    /// What those that start beside it need to know of it.
    under_way: Option<UnderWay>,
    /// What each index named before, where a search gave up ([`Past`]).
    named: Option<Named>,
}

/// The repositories each index in some folders names, with what lies at their `.git`, or why it could not be read.
type Named = BTreeMap<PathBuf, Result<BTreeMap<PathBuf, Option<Identity>>, String>>;

impl Watch {
    /// Watches a command about to run under `policy`, with `before` searched for it.
    pub fn new(policy: &super::Policy, before: Found) -> Self {
        let past = PAST.lock().unwrap_or_else(PoisonError::into_inner);
        let gave_up = past.get(&policy.root).is_some_and(|past| past.gave_up);
        drop(past);
        let named = gave_up.then(|| Self::names(policy, &before));
        Self::over(policy, before, named)
    }

    /// The same where the folders are too full to be searched whole, as far as `found` goes: only which repositories
    /// each index there names is looked at, since git looks into those.
    #[cfg(target_os = "macos")]
    pub fn of_named(policy: &super::Policy, found: &Found) -> Self {
        let named = Self::names(policy, found);
        let built = found.built.clone();
        let mut watch = Self::over(
            policy,
            Found {
                built,
                ..Found::default()
            },
            Some(named),
        );
        watch.before = None;
        watch.under_way = None;
        watch
    }

    /// What each index names now in the folders of `policy`: in those `found`, and in those there when they were last
    /// searched whole.
    fn names(policy: &super::Policy, found: &Found) -> Named {
        let mut tops = indexed(policy.roots(), found);
        let past = PAST.lock().unwrap_or_else(PoisonError::into_inner);
        tops.extend(
            past.get(&policy.root)
                .into_iter()
                .flat_map(|past| past.tops.clone()),
        );
        drop(past);
        tops.retain(|top| top.is_dir());
        let named = named_in(&tops).into_iter().map(|(top, named)| {
            let there = |path: PathBuf| {
                let git = Identity::at(&top.join(&path).join(".git"));
                (path, git)
            };
            let named = named.map(|named| named.into_iter().map(there).collect());
            (top.clone(), named)
        });
        named.collect()
    }

    fn over(policy: &super::Policy, mut before: Found, named: Option<Named>) -> Self {
        links::forget(&mut before);
        let only_in = policy
            .reads
            .then(|| policy.open_inside(&before).cloned().collect());
        #[cfg(target_os = "linux")]
        let watcher = {
            let rules = Rules::new(&policy.root, &policy.beside, &policy.git_dirs, &before);
            let mut folders = before.folders.clone();
            folders.extend(rules.git_folders());
            folders.retain(|folder| may_write(&only_in, folder));
            super::watcher::Watcher::start(rules, folders, policy.quarantine.join(held_name()))
        };
        let places: Vec<PathBuf> = policy.roots().chain(&policy.writable).cloned().collect();
        // Where it is searched for what it made, too: a temporary folder is every command's, and another's project there
        // none of its own.
        let writes = {
            let (places, only_in) = (places.clone(), only_in.clone());
            move |path: &Path| writes_at(&places, &only_in, path)
        };
        let makes = {
            let (tops, writes) = (policy.roots().cloned().collect::<Vec<_>>(), writes.clone());
            move |path: &Path| tops.iter().any(|top| path.starts_with(top)) && writes(path)
        };
        Watch {
            under_way: Some(UnderWay::over(&before, writes, makes)),
            named,
            before: Some(before),
            #[cfg(target_os = "linux")]
            watcher,
            root: policy.root.clone(),
            beside: policy.beside.clone(),
            git_dirs: policy.git_dirs.clone(),
            home: policy.home.clone(),
            quarantine: policy.quarantine.clone(),
            places,
            only_in,
        }
    }

    /// Looks at what the command did to the repositories git goes into. One it named is taken out of the index again:
    /// its own or the owner's, nobody can tell here, so the folder stays where it is, and git goes into it no more than
    /// before. One it put where a name stood already goes to the quarantine as ever, and so does one that stays named.
    fn settle_named(&self, before: &Named) -> String {
        let mut notes = String::new();
        let mut made = Vec::new();
        let tops: BTreeSet<PathBuf> = before.keys().cloned().collect();
        let none = BTreeMap::new();
        for (top, named) in named_in(&tops) {
            let (then, now) = match (&before[top], named) {
                (_, Err(err)) => {
                    notes.push_str(&not_checked(top, &err));
                    continue;
                }
                (Ok(then), Ok(now)) => (then, now),
                // A command before this one may have broken it to name one unseen: each counts as named now.
                (Err(err), Ok(now)) => {
                    notes.push_str(&not_checked(top, err));
                    (&none, now)
                }
            };
            for path in now {
                let git = top.join(&path).join(".git");
                let there = Identity::at(&git);
                match then.get(&path) {
                    Some(was) if *was != there && there.is_some() => made.push(git),
                    None if there.is_some() || is_too_long(&git) => {
                        let done = crate::snapshot::unname_repository(top, &path);
                        if done.is_err() {
                            made.push(git);
                        }
                        notes.push_str(&unnamed(&top.join(&path), done));
                    }
                    _ => {}
                }
            }
        }
        made.retain(|path| may_write(&self.only_in, path));
        notes + &moved_away(&made, &self.quarantine.join(held_name()))
    }

    /// Moves what the command made that the sandbox refuses to the quarantine, and says so for its output.
    pub fn settle(mut self) -> Option<String> {
        self.settle_now()
    }

    fn settle_now(&mut self) -> Option<String> {
        let mut notes = self.settle_found().unwrap_or_default();
        if let Some(named) = self.named.take() {
            notes.push_str(&self.settle_named(&named));
        }
        (!notes.is_empty()).then_some(notes)
    }

    /// What the search after the command finds that the one before it did not.
    fn settle_found(&mut self) -> Option<String> {
        let mut before = self.before.take()?;
        let mut notes = String::new();
        #[cfg(target_os = "linux")]
        if let Some(watcher) = self.watcher.take() {
            notes.extend(watcher.stop());
        }
        let held = self.quarantine.join(held_name());
        let linked = before.held_links().next().is_some();
        // Until what may not stay is gone.
        let mut weighing = linked.then(links::weighing);
        links::forget(&mut before);
        #[cfg(target_os = "linux")]
        {
            notes.extend(links::put_back(&before, |path| self.written(path), &held));
            links::forget(&mut before);
        }
        let look = || {
            let (root, beside, dirs) = (&self.root, &self.beside, &self.git_dirs);
            search_since(root, beside, dirs, Some(&before), MAX_ENTRIES)
        };
        let mut after = look();
        if weighing.is_none() && !after.links.is_empty() {
            weighing = Some(links::weighing());
            after = look();
        }
        // A folder the command let nobody into hides what it holds (security audit 2026-11-04): its owner's rights
        // come back, and what lies there is looked at as the rest.
        let closed = |after: &Found| -> Vec<PathBuf> {
            let new = after.unreadable.iter();
            new.filter(|dir| !before.unreadable.contains(dir) && may_write(&self.only_in, dir))
                .cloned()
                .collect()
        };
        let hidden = closed(&after);
        if !hidden.is_empty() {
            hidden.iter().for_each(|dir| open_up(dir));
            after = look();
        }
        // As they are again: whoever starts now finds them by its own search.
        self.under_way = None;
        let mut made = appeared(&before, &after);
        let new = links::new(&before, &after, |path| self.written(path), &self.home);
        notes.extend(new.notes);
        made.extend(new.made);
        // Closed again meanwhile, by what the command left running: away with it whole.
        made.extend(closed(&after));
        made.retain(|path| may_write(&self.only_in, path));
        // macOS: Seatbelt keeps commands out of every git folder's own parts, so what changes there came from
        // outside — the owner's `git worktree add` in another pane — and stays. A new `.git` itself is still the
        // command's.
        #[cfg(not(target_os = "linux"))]
        {
            let mut kept = self.git_dirs.clone();
            kept.extend(before.unnamed_git_dirs.iter().cloned());
            made.retain(|path| !inside_git_dir(path, &kept));
        }
        if !after.complete {
            notes.push_str(&format!(
                "[the folders hold more than {MAX_ENTRIES} entries: what the command made past them was not checked, \
                 but for the repositories git's index names]\n"
            ));
            notes.extend(
                after
                    .not_asked
                    .iter()
                    .map(|(top, err)| not_checked(top, err)),
            );
        }
        notes.push_str(&moved_away(&made, &held));
        for (path, moved) in quarantine(&new.links, &held) {
            notes.push_str(&match moved {
                Ok(to) => format!(
                    "[the sandbox: the new link {} closes, or could close, a file no secret lies in to every command; \
                     Glut moved it to {}. Only the user may put it back]\n",
                    path.display(),
                    to.display()
                ),
                Err(err) => format!(
                    "[the sandbox: the new link {} closes the file it leads to for every command; Glut could not move \
                     it away ({err})]\n",
                    path.display()
                ),
            });
        }
        drop(weighing);
        (!notes.is_empty()).then_some(notes)
    }

    /// Whether the command writes at `path`.
    fn written(&self, path: &Path) -> bool {
        writes_at(&self.places, &self.only_in, path)
    }
}

/// Moves what a command `made` and may not to `held` ([`quarantine`]), and says so for its output.
fn moved_away(made: &[PathBuf], held: &Path) -> String {
    let said = quarantine(made, held).into_iter().map(|(path, moved)| match moved {
        Ok(to) => format!(
            "[refused by the sandbox: the command made {}, which no command may; Glut moved it to {}]\n",
            path.display(),
            to.display()
        ),
        Err(err) => format!(
            "[refused by the sandbox: the command made {}, which no command may; Glut could not move it away ({err}) \
             — do not use it]\n",
            path.display()
        ),
    });
    said.collect()
}

/// What stands in a command's output about the repository `at`, which it added to git's index and Glut took out again,
/// or could not.
fn unnamed(at: &Path, done: Result<(), String>) -> String {
    let added = format!(
        "[refused by the sandbox: the command added the repository {} to git's index, where git runs what its config \
         names",
        at.display()
    );
    match done {
        Ok(()) => format!(
            "{added}. The folders here are or were too full to tell whose it is: Glut took it out of the index again, \
             the user may add it]\n"
        ),
        Err(err) => {
            format!(
                "{added}, and Glut could not take it out again ({err}): its git folder may not stay]\n"
            )
        }
    }
}

/// The same where the index of `top` could not be read.
fn not_checked(top: &Path, err: &str) -> String {
    format!(
        "[the folders are or were too full to be searched, and git's index in {} could not be checked: {err}]\n",
        top.display()
    )
}

/// Whether a command that writes in `places`, and `only_in` some folders there, writes at `path`.
fn writes_at(places: &[PathBuf], only_in: &Option<Vec<PathBuf>>, path: &Path) -> bool {
    places.iter().any(|place| path.starts_with(place)) && may_write(only_in, path)
}

/// Gives the owner of `dir` back the rights to look into it and into every folder below it a command closed. Glut does
/// this outside the sandbox, and a command left running may put a link where a folder was: each is opened from the one
/// it lies in, never through a link.
fn open_up(dir: &Path) {
    use std::os::unix::ffi::OsStrExt as _;
    use std::rc::Rc;
    let (Some(parent), Some(name)) = (dir.parent(), dir.file_name()) else {
        return;
    };
    let Ok(parent) = open_without_links(parent) else {
        return;
    };
    let mut seen = 0usize;
    let mut pending = vec![(Rc::new(parent), name.to_owned())];
    while let Some((above, name)) = pending.pop() {
        let Ok(folder) = opened(&above, &name).map(Rc::new) else {
            continue;
        };
        let entries = rustix::fs::Dir::read_from(&*folder);
        for entry in entries.into_iter().flatten().flatten() {
            let name = std::ffi::OsStr::from_bytes(entry.file_name().to_bytes());
            if name == "." || name == ".." {
                continue;
            }
            seen += 1;
            if seen > MAX_ENTRIES {
                return;
            }
            if entry.file_type() == rustix::fs::FileType::Directory {
                pending.push((Rc::clone(&folder), name.to_owned()));
            }
        }
    }
}

/// The folder `name` of `above`, no link, opened with its owner's rights to it back.
fn opened(
    above: &rustix::fd::OwnedFd,
    name: &std::ffi::OsStr,
) -> std::io::Result<rustix::fd::OwnedFd> {
    use rustix::fs::{Mode, OFlags};
    let flags = OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd as _;
        let folder = rustix::fs::openat(above, name, flags | OFlags::PATH, Mode::empty())?;
        let mode = Mode::from_raw_mode(rustix::fs::fstat(&folder)?.st_mode);
        if !mode.contains(Mode::RWXU) {
            // By what is held open: an older Linux changes no mode without following a link of that name.
            let held = format!("/proc/self/fd/{}", folder.as_raw_fd());
            rustix::fs::chmod(held, mode | Mode::RWXU)?;
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let no_link = rustix::fs::AtFlags::SYMLINK_NOFOLLOW;
        let mode = Mode::from_raw_mode(rustix::fs::statat(above, name, no_link)?.st_mode);
        if !mode.contains(Mode::RWXU) {
            rustix::fs::chmodat(above, name, mode | Mode::RWXU, no_link)?;
        }
    }
    Ok(rustix::fs::openat(
        above,
        name,
        flags | OFlags::RDONLY,
        Mode::empty(),
    )?)
}

/// Whether a command writes at `path`, `only_in` being all it may write in the folders where it only reads.
fn may_write(only_in: &Option<Vec<PathBuf>>, path: &Path) -> bool {
    only_in
        .as_ref()
        .is_none_or(|places| places.iter().any(|place| path.starts_with(place)))
}

/// Whether `dir`, in the folder `top`, is a protected name or lies in one: no build's folder there is open.
fn below_protected(top: &Path, dir: &Path) -> bool {
    let below = dir.strip_prefix(top).unwrap_or(dir);
    below.components().any(|part| {
        PROTECTED_IN_ROOT.contains(&super::folded(&part.as_os_str().to_string_lossy()).as_str())
    })
}

/// Whether `path` lies inside a git folder (one named `.git` on the way, or one of `git_dirs`), not being one itself.
#[cfg(not(target_os = "linux"))]
fn inside_git_dir(path: &Path, git_dirs: &[PathBuf]) -> bool {
    let parents = path.parent().map(Path::ancestors).into_iter().flatten();
    parents.into_iter().any(|parent| {
        parent
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(".git"))
            || git_dirs.iter().any(|dir| dir == parent)
    })
}

/// A new folder's name in the quarantine: when, which Glut, and a count, so no two moves meet.
fn held_name() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    format!("{secs}-{}-{}", std::process::id(), next())
}

/// A number this program gave to nothing yet.
fn next() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Drop for Watch {
    /// A command whose run stopped or timed out before it was settled is settled all the same: what it made goes,
    /// though nobody reads the note.
    fn drop(&mut self) {
        let _ = self.settle_now();
    }
}

/// Records `path` as guarded if it is there (a link too, never followed); its folder as one nobody can look into where
/// that cannot be told ([`is_too_long`]).
fn guard(found: &mut Found, path: PathBuf, writable: bool) {
    if is_too_long(&path) {
        let folder = path.parent().unwrap_or(&path).to_path_buf();
        if !found.unreadable.contains(&folder) {
            found.unreadable.push(folder);
        }
        return;
    }
    if let Ok(meta) = std::fs::symlink_metadata(&path) {
        let id = Identity::of(&path, &meta);
        // Where a git folder's link leads is a git folder, held as those are.
        if meta.is_symlink() && !writable {
            found.links.extend(Link::at(&path, false));
        }
        let writable = writable && meta.is_dir();
        found.guarded.insert(path, Guard { id, writable });
    }
}

/// Whether `name` is one of the `.env` files, in any case.
pub fn is_env(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name == ".env"
        || name.starts_with(".env.")
        || (name.ends_with(".env") && name.len() > ".env".len())
        || name == ".envrc"
        || name.starts_with(".envrc.")
}

/// Notes the secret `.env` link `path` in the folder `top`, one that leads nowhere yet too. One to a folder
/// (`ln -s /usr .env`) is no secret, and neither is one to a program outside `top`.
fn linked_env(top: &Path, path: &Path, found: &mut Found) {
    use std::os::unix::fs::PermissionsExt;
    let link = Link::at(path, true).filter(|link| {
        !link.there
            || std::fs::metadata(&link.real).is_ok_and(|meta| {
                let program = meta.permissions().mode() & 0o111 != 0;
                meta.is_file() && (link.real.starts_with(top) || !program)
            })
    });
    found.links.extend(link);
}

/// Searches `top` without following a link. A protected name counts at any depth and in any case — in the working
/// folder but a package's `.vscode` where packages are unpacked ([`PACKAGED`]), in a folder `beside` it everywhere.
fn walk(top: &Path, beside: bool, known: Option<&Filled>, found: &mut Found, left: &mut Left) {
    // Breadth first: past the limit, what is left uncovered lies deepest. Each folder with whether it lies where
    // packages are unpacked.
    let mut pending = std::collections::VecDeque::from([(top.to_path_buf(), false)]);
    while let Some((dir, filled)) = pending.pop_front() {
        found.folders.push(dir.clone());
        // One that shows its names but lets nobody at what lies there (`chmod 600`) hides as much.
        let entries = std::fs::read_dir(&dir)
            .ok()
            .filter(|_| std::fs::symlink_metadata(dir.join(".")).is_ok());
        let Some(entries) = entries else {
            found.unreadable.push(dir.clone());
            continue;
        };
        let mut head = None;
        for entry in entries.flatten() {
            let Some(rest) = left.entries.checked_sub(1) else {
                found.complete = false;
                return;
            };
            left.entries = rest;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let lower = super::folded(&name);
            if lower == GIT_HEAD && !kind.is_dir() {
                head = Some(path.clone());
            }
            if lower == ".git" {
                guard(found, path.clone(), true);
                if kind.is_dir() {
                    found.git_dirs.push(path);
                }
                continue;
            }
            if lower == ".jj" && !beside {
                // Written as jj commits, kept in place, and what makes jj run something left as it is.
                guard(found, path.clone(), true);
                for part in JJ_RUNS {
                    guard(found, path.join(part), false);
                    if kind.is_symlink() {
                        found.links.extend(Link::at(&path.join(part), false));
                    }
                }
            }
            let protected = PROTECTED_IN_ROOT.contains(&lower.as_str());
            let packaged = filled && !beside && lower == PACKAGED;
            if beside && (protected || lower == ".jj")
                || protected && !packaged
                || lower == ".envrc"
            {
                guard(found, path.clone(), false);
            }
            if is_env(&name) {
                if kind.is_file() {
                    found.env_files.push(path.clone());
                } else if kind.is_symlink() && super::is_secret_env(&path) {
                    linked_env(top, &path, found);
                }
            }
            if kind.is_dir() && is_built(&dir, &name) && !below_protected(top, &dir) {
                found.built.push(path.clone());
            }
            if kind.is_dir() && lower == PACKAGES && !below_protected(top, &dir) {
                let caches = IN_PACKAGES.map(|cache| path.join(cache));
                found.built.extend(caches.into_iter().filter(|cache| {
                    std::fs::symlink_metadata(cache).is_ok_and(|meta| meta.is_dir())
                }));
            }
            if kind.is_dir() && skipped(&name, &path) {
                if let Ok(meta) = std::fs::symlink_metadata(&path) {
                    let id = (meta.dev(), meta.ino());
                    found.filled.insert(id);
                    let new = known.is_some_and(|known| !known.contains(&id));
                    look_for_repositories(&path, new, found, left);
                }
            } else if kind.is_dir() {
                let filled = filled || lower == PACKAGES;
                pending.push_back((path, filled));
            }
        }
        if let Some(head) = head.filter(|_| is_git_folder(&dir)) {
            holds_repository(found, dir, head);
        }
    }
}

/// Takes `dir` in as a git folder of another name, by its `head`.
fn holds_repository(found: &mut Found, dir: PathBuf, head: PathBuf) {
    guard(found, head.clone(), false);
    // Kept in mind to tell a new one; one that was there is git's to write.
    if let Some(guard) = found.guarded.get_mut(&head) {
        guard.writable = true;
    }
    found.git_dirs.push(dir.clone());
    found.unnamed_git_dirs.push(dir);
}

/// Looks for git's folders and `.env` files in `top`, which a tool fills. Git's all the way down: one moved in whole
/// passes every path rule, and named in the index as a submodule is, it runs what its `config` names at the owner's
/// next `git status` in the folder above (security audit 2026-12-25). `.env` files where the tools put a repository
/// (`.venv/src/<name>`, `node_modules/@<scope>/<name>`), and all the way down where the command itself made it one
/// (`whole`). There may be thousands of folders and every command asks, so what each holds is kept ([`Kept`]).
fn look_for_repositories(top: &Path, whole: bool, found: &mut Found, left: &mut Left) {
    let named = |dir: &Path| {
        dir.file_name()
            .map(|name| super::folded(&name.to_string_lossy()))
    };
    // A package's `.env` files are its own.
    let packages = named(top).is_some_and(|name| name == PACKAGES);
    // jj keeps its objects in a bare repository of its own there, which it writes itself.
    let jj = named(top).is_some_and(|name| name == ".jj");
    let mut pending = vec![(top.to_path_buf(), 0u8)];
    while let Some((dir, depth)) = pending.pop() {
        let Some(rest) = left.filled.checked_sub(1) else {
            found.complete = false;
            return;
        };
        left.filled = rest;
        let Some(holds) = Kept::of(&dir) else {
            // A build at work makes and removes folders meanwhile: one that is gone hides nothing.
            if std::fs::symlink_metadata(&dir).is_ok() || is_too_long(&dir) {
                found.unreadable.push(dir);
            }
            continue;
        };
        if holds.git {
            let git = dir.join(".git");
            guard(found, git.clone(), true);
            if std::fs::symlink_metadata(&git).is_ok_and(|meta| meta.is_dir()) {
                found.git_dirs.push(git);
            }
        }
        if holds.head && !(jj && depth > 2) && is_git_folder(&dir) {
            holds_repository(found, dir.clone(), dir.join("HEAD"));
        }
        if !packages && (whole || depth < 2) {
            found
                .env_files
                .extend(holds.env.iter().map(|name| dir.join(name)));
        }
        let below = holds.folders.iter();
        pending.extend(below.map(|name| (dir.join(name), depth.saturating_add(1))));
    }
}

/// How much more one search looks at.
struct Left {
    /// Entries of the folders it goes through.
    entries: usize,
    /// Folders in those a tool fills.
    filled: usize,
}

/// Whether `path` is longer than the system takes one whole: that says nothing of what lies there, and git reaches it
/// all the same, from a folder on the way.
fn is_too_long(path: &Path) -> bool {
    let long = std::io::ErrorKind::InvalidFilename;
    std::fs::symlink_metadata(path).is_err_and(|err| err.kind() == long)
}

/// What a folder in one a tool fills holds that the search asks for.
#[derive(Debug, Default)]
struct Holds {
    folders: Vec<OsString>,
    env: Vec<OsString>,
    /// Something named as git's folder is, whatever it is.
    git: bool,
    /// Something named as the file is that makes a folder one of git's.
    head: bool,
}

/// What was read of the folders tools fill, by device and inode, for as long as nothing in them changes: a `target`
/// has tens of thousands of folders, and looking at each folder's times takes a millionth of a second where reading it
/// takes fifty (measured on 24,000 folders: 25 ms instead of 1.2 s).
#[derive(Default)]
struct Kept(HashMap<(u64, u64), (Changed, Arc<Holds>)>);

/// When a folder last changed. Its `ctime`, which no command sets — it turns back an `mtime` as it likes.
type Changed = (i64, i64);

/// The most folders kept: past it all are read anew.
const MAX_KEPT: usize = 2 * MAX_ENTRIES;

/// How long a folder has to stand unchanged before what was read of it is kept: a file system's clock may tell two
/// changes that follow each other at once the same time.
const SETTLED_SECS: i64 = 2;

impl Kept {
    /// What the folder `dir` holds; `None` where it cannot be read, or is none.
    fn of(dir: &Path) -> Option<Arc<Holds>> {
        static KEPT: LazyLock<Mutex<Kept>> = LazyLock::new(Mutex::default);
        let kept = || KEPT.lock().unwrap_or_else(PoisonError::into_inner);
        // Before it is read: a change during the reading leaves an older time here, and it is read again.
        let meta = std::fs::symlink_metadata(dir).ok()?;
        let (id, changed) = ((meta.dev(), meta.ino()), (meta.ctime(), meta.ctime_nsec()));
        if let Some((then, holds)) = kept().0.get(&id)
            && *then == changed
        {
            return Some(Arc::clone(holds));
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .and_then(|now| i64::try_from(now.as_secs()).ok());
        let holds = Arc::new(Holds::read(dir)?);
        let settled = now.is_some_and(|now| changed.0 < now - SETTLED_SECS);
        let mut kept = kept();
        if kept.0.len() >= MAX_KEPT {
            kept.0.clear();
        }
        if settled {
            kept.0.insert(id, (changed, Arc::clone(&holds)));
        } else {
            kept.0.remove(&id);
        }
        Some(holds)
    }
}

impl Holds {
    fn read(dir: &Path) -> Option<Self> {
        // One that shows its names but lets nobody at what lies there hides as much.
        std::fs::symlink_metadata(dir.join(".")).ok()?;
        let mut holds = Self::default();
        for entry in std::fs::read_dir(dir).ok()? {
            let entry = entry.ok()?;
            let (name, kind) = (entry.file_name(), entry.file_type());
            let text = name.to_string_lossy();
            let folded = super::folded(&text);
            if folded == ".git" {
                holds.git = true;
                continue;
            }
            holds.head |= folded == GIT_HEAD;
            if kind.as_ref().is_ok_and(|kind| kind.is_dir()) {
                holds.folders.push(name);
            } else if is_env(&text) && kind.is_ok_and(|kind| kind.is_file()) {
                holds.env.push(name);
            }
        }
        Some(holds)
    }
}

/// The file that makes a folder one of git's, folded.
const GIT_HEAD: &str = "head";
/// What git looks for beside it: its objects and refs, or the folder that holds them.
const GIT_PARTS: [&str; 3] = ["objects", "refs", "commondir"];

/// Whether git takes `dir` for a repository though it is not named `.git`: standing in it, `git status` — the owner's
/// own, or their prompt's — runs what its `config` names (measured with git 2.98, 2026-12-23).
fn is_git_folder(dir: &Path) -> bool {
    // A link that leads nowhere yet counts: what it names may come later, past every look at this folder.
    let there = |name: &str| std::fs::symlink_metadata(dir.join(name)).is_ok();
    std::fs::symlink_metadata(dir.join("HEAD")).is_ok_and(|head| !head.is_dir())
        && (there("commondir") || there("objects") && there("refs"))
}

/// Whether a file written at `inside` below the folder `root` (both as they really lie) would make git run what a model
/// wrote: one named `HEAD`, whichever part of a repository comes last beside one, and the settings and hooks of a
/// folder git takes for a repository already. For Glut's own file tools, which write where no sandbox holds them.
pub(crate) fn makes_git_run(root: &Path, inside: &Path) -> bool {
    let mut dir = root.to_path_buf();
    let mut parts = inside.components().peekable();
    while let Some(part) = parts.next() {
        if !matches!(part, Component::Normal(_) | Component::CurDir) {
            // Not below `root` at all: nothing that could be judged here.
            return true;
        }
        let written = part.as_os_str().to_string_lossy();
        let name = super::folded(&written);
        if is_git_folder(&dir) {
            if GIT_RUNS.contains(&name.as_str()) {
                return true;
            }
        } else {
            let head = std::fs::symlink_metadata(dir.join("HEAD"));
            // Linux's disks tell `head`, a name of its own, from git's.
            let heads = written == "HEAD" || cfg!(target_os = "macos") && name == GIT_HEAD;
            if heads && parts.peek().is_none() && head.is_err() {
                return true;
            }
            let there =
                |part: &str| name == part || std::fs::symlink_metadata(dir.join(part)).is_ok();
            if head.is_ok_and(|head| !head.is_dir())
                && (there("commondir") || there("objects") && there("refs"))
            {
                return true;
            }
        }
        dir.push(part);
    }
    false
}

/// What a name may not become in a folder, while a command runs (T59's watch): the same rules the search follows,
/// asked of one new entry at a time.
#[derive(Debug, Clone, Default)]
pub struct Rules {
    root: PathBuf,
    beside: Vec<PathBuf>,
    git_dirs: std::collections::HashSet<PathBuf>,
    /// The device and inode of every guarded path the search found: one of them under a new name only moved.
    known: std::collections::HashSet<(u64, u64)>,
    /// The guarded paths the sandbox mounted as they were (all but links): the command cannot make them anew, so
    /// what appears there came from outside — the owner's own tools.
    mounted: std::collections::HashSet<PathBuf>,
    /// The held links and what each names: one that appears so was put back after another command.
    links: std::collections::HashMap<PathBuf, PathBuf>,
}

impl Rules {
    /// The rules for the working folder `root`, the folders `beside` it and the git folders `found` and named.
    pub fn new(root: &Path, beside: &[PathBuf], git_dirs: &[PathBuf], found: &Found) -> Self {
        Rules {
            root: root.to_path_buf(),
            beside: beside.to_vec(),
            git_dirs: git_dirs
                .iter()
                .chain(&found.git_dirs)
                .chain(&found.inner_git_dirs)
                .cloned()
                .collect(),
            known: found
                .guarded
                .values()
                .map(|guard| (guard.id.device, guard.id.inode))
                .collect(),
            mounted: found
                .guarded
                .iter()
                .filter(|(_, guard)| guard.id.target.is_none())
                .map(|(path, _)| path.clone())
                .collect(),
            links: links::hops(found)
                .into_iter()
                .map(|(path, target)| (path.to_path_buf(), target.to_path_buf()))
                .collect(),
        }
    }

    /// Whether `name`, new in the folder `dir`, is one the sandbox refuses: a git folder's runnable part or a new
    /// folder for git folders in it, a git folder in those, a protected name in the working folder, a `.git` or an
    /// `.envrc` anywhere, a protected name at any depth and in any case in a folder beside the working one.
    pub fn refuses(&self, dir: &Path, name: &str) -> bool {
        let lower = super::folded(name);
        if self.git_dirs.contains(dir) {
            return GIT_RUNS.contains(&name) || name == "modules" || name == "worktrees";
        }
        let holds_git_dirs = dir
            .file_name()
            .is_some_and(|last| last == "modules" || last == "worktrees")
            && dir.parent().is_some_and(|git| self.git_dirs.contains(git));
        if holds_git_dirs {
            return true;
        }
        // Below the working folder's top as at it, but a package's `.vscode` where packages are unpacked.
        if PROTECTED_IN_ROOT.contains(&lower.as_str())
            && dir.strip_prefix(&self.root).is_ok_and(|inside| {
                lower != PACKAGED
                    || !inside
                        .components()
                        .any(|part| super::folded(&part.as_os_str().to_string_lossy()) == PACKAGES)
            })
        {
            return true;
        }
        if [".git", ".jj", ".envrc"].contains(&lower.as_str()) {
            return true;
        }
        if JJ_RUNS
            .iter()
            .any(|part| dir.join(name).ends_with(Path::new(".jj").join(part)))
        {
            return true;
        }
        // Whichever part comes last makes the folder one of git's.
        if (lower == GIT_HEAD || GIT_PARTS.contains(&lower.as_str())) && is_git_folder(dir) {
            return true;
        }
        self.beside.iter().any(|folder| dir.starts_with(folder))
            && PROTECTED_IN_ROOT.contains(&lower.as_str())
    }

    /// Whether `path` is no new thing of the command's: a guarded path the sandbox mounted (what appears there is the
    /// owner's), or one the search found under whatever name it has now (never followed).
    pub fn knows(&self, path: &Path) -> bool {
        let put_back = |target: &PathBuf| std::fs::read_link(path).is_ok_and(|now| now == *target);
        self.mounted.contains(path)
            || self.links.get(path).is_some_and(put_back)
            || std::fs::symlink_metadata(path)
                .is_ok_and(|meta| self.known.contains(&(meta.dev(), meta.ino())))
    }

    /// Whether `dir` is one of the git folders.
    pub fn is_git_dir(&self, dir: &Path) -> bool {
        self.git_dirs.contains(dir)
    }

    /// The folders a watch follows beside the searched ones: the git folders and those holding git folders.
    pub fn git_folders(&self) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = Vec::new();
        for git in &self.git_dirs {
            folders.push(git.clone());
            for holder in ["modules", "worktrees"] {
                if git.join(holder).is_dir() {
                    folders.push(git.join(holder));
                }
            }
        }
        folders
    }
}

/// Whether the folder `name` at `path` is one a tool fills, by the mark it leaves ([`SKIPPED`]).
fn skipped(name: &str, path: &Path) -> bool {
    SKIPPED.iter().any(|(skip, marks)| {
        *skip == name
            && marks
                .iter()
                .any(|mark| std::fs::symlink_metadata(path.join(mark)).is_ok())
    })
}

/// A git folder's runnable parts, and those of the git folders below it (`modules/a`, `worktrees/x`).
fn guard_git_dir(dir: &Path, found: &mut Found) {
    let mut pending = vec![(dir.to_path_buf(), 0u8)];
    while let Some((git, depth)) = pending.pop() {
        for part in GIT_RUNS {
            guard(found, git.join(part), false);
        }
        // Submodules nest: a few levels, never without end.
        if depth >= 6 {
            continue;
        }
        // A submodule at `libs/deep` keeps its git folder in `modules/libs/deep`: what is none itself holds others.
        let of_git = ["HEAD", "objects", "refs"].iter().chain(&GIT_RUNS);
        let between = depth > 0
            && of_git
                .map(|part| git.join(part))
                .all(|part| std::fs::symlink_metadata(part).is_err());
        let holders = ["modules", "worktrees"].map(|holder| git.join(holder));
        for holder in holders.into_iter().chain(between.then(|| git.clone())) {
            guard(found, holder.clone(), true);
            let Ok(entries) = std::fs::read_dir(&holder) else {
                continue;
            };
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    guard(found, entry.path(), true);
                    found.inner_git_dirs.push(entry.path());
                    pending.push((entry.path(), depth + 1));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> PathBuf {
        // Numbered, not timed: Linux's clock can give two tests at once the same moment.
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "glut-scan-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    #[test]
    fn a_closed_folder_is_opened_through_no_link() {
        use std::os::unix::fs::PermissionsExt as _;
        let (root, elsewhere) = (folder(), folder());
        let set = |path: &Path, mode| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
        std::fs::create_dir_all(root.join("shut/below/deep")).unwrap();
        std::fs::create_dir_all(elsewhere.join("theirs")).unwrap();
        std::fs::write(root.join("shut/below/file"), "").unwrap();
        set(&root.join("shut/below/file"), 0o400);
        set(&elsewhere.join("theirs"), 0o500);
        std::os::unix::fs::symlink(&elsewhere, root.join("shut/below/link")).unwrap();
        for closed in ["shut/below/deep", "shut/below", "shut"] {
            set(&root.join(closed), 0o000);
        }
        open_up(&root.join("shut"));
        assert_eq!(mode(&root.join("shut/below/deep")), 0o700);
        assert_eq!(mode(&root.join("shut/below/file")), 0o400, "folders alone");
        assert_eq!(mode(&elsewhere.join("theirs")), 0o500, "not behind a link");
        std::os::unix::fs::symlink(elsewhere.join("theirs"), root.join("top")).unwrap();
        open_up(&root.join("top"));
        open_up(&root.join("top/."));
        assert_eq!(mode(&elsewhere.join("theirs")), 0o500);
        set(&elsewhere.join("theirs"), 0o700);
        for dir in [root, elsewhere] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn env_files_are_found_at_any_depth_but_not_in_build_folders() {
        let root = folder();
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/x")).unwrap();
        std::fs::create_dir_all(root.join("venv")).unwrap();
        for file in [
            ".env",
            "a/.env.local",
            "a/b/prod.env",
            "node_modules/.package-lock.json",
            "node_modules/x/.env",
            "venv/.env",
            "a/environment",
        ] {
            std::fs::write(root.join(file), "").unwrap();
        }
        // A link to a folder named so closes nothing, one to a file closes that — which `.env` itself is already.
        std::os::unix::fs::symlink("/usr", root.join("a/.env.dir")).unwrap();
        std::os::unix::fs::symlink(root.join(".env"), root.join("a/b/.env")).unwrap();
        std::os::unix::fs::symlink("environment", root.join("a/keys.env")).unwrap();
        let found = search(&root, &[], &[]);
        assert_eq!(
            found.env_files,
            vec![
                root.join(".env"),
                root.join("a/.env.local"),
                root.join("a/b/prod.env"),
                // Without npm's mark, a `venv` is searched like any folder.
                root.join("venv/.env"),
            ]
        );
        let links: Vec<_> = found
            .links
            .iter()
            .map(|link| (&link.name, &link.real))
            .collect();
        assert_eq!(
            links,
            [(&root.join("a/keys.env"), &root.join("a/environment"))]
        );
        assert!(found.complete);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn what_a_command_made_is_told_apart_and_moved_whole() {
        let root = folder();
        std::fs::create_dir_all(root.join(".git/hooks")).unwrap();
        std::fs::write(root.join(".git/config"), "").unwrap();
        let before = search(&root, &[], &[root.join(".git")]);
        assert!(before.guarded.contains_key(&root.join(".git/hooks")));
        std::fs::create_dir_all(root.join("sub/.git/hooks")).unwrap();
        std::fs::write(root.join("sub/.envrc"), "").unwrap();
        std::fs::create_dir_all(root.join(".vscode")).unwrap();
        std::fs::write(root.join(".vscode/tasks.json"), "").unwrap();
        let after = search(&root, &[], &[root.join(".git")]);
        let new = appeared(&before, &after);
        // Replaced under the same name: the sandbox had it mounted, so the owner did it (`git config`), and it stays.
        // So does a link that leads elsewhere now on macOS, where no command changes one; on Linux Glut had put it back.
        std::fs::remove_file(root.join(".git/config")).unwrap();
        std::fs::write(root.join(".git/config"), "[core]").unwrap();
        std::os::unix::fs::symlink("/a", root.join(".envrc")).unwrap();
        let linked = search(&root, &[], &[root.join(".git")]);
        std::fs::remove_file(root.join(".envrc")).unwrap();
        std::os::unix::fs::symlink("/b", root.join(".envrc")).unwrap();
        assert!(
            appeared(&after, &linked)
                .iter()
                .all(|path| path != &root.join(".git/config"))
        );
        let replaced = appeared(&linked, &search(&root, &[], &[root.join(".git")]));
        assert_eq!(
            replaced.is_empty(),
            cfg!(target_os = "macos"),
            "{replaced:?}"
        );
        std::fs::remove_file(root.join(".envrc")).unwrap();
        assert_eq!(
            new,
            vec![
                root.join(".vscode"),
                root.join("sub/.envrc"),
                root.join("sub/.git")
            ]
        );
        let held = folder();
        let moved = quarantine(&new, &held);
        assert!(moved.iter().all(|(_, to)| to.is_ok()), "{moved:?}");
        assert!(!root.join("sub/.git").exists());
        assert!(
            held.join(root.strip_prefix("/").unwrap())
                .join("sub/.git/hooks")
                .is_dir()
        );
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(held).unwrap();
    }

    #[test]
    fn the_watch_refuses_what_the_search_guards() {
        let root = folder();
        let beside = folder();
        std::fs::create_dir_all(root.join(".git/hooks")).unwrap();
        std::fs::create_dir_all(root.join(".git/modules/m/hooks")).unwrap();
        std::fs::create_dir_all(root.join("sub/.git/info")).unwrap();
        std::fs::create_dir_all(root.join(".vscode")).unwrap();
        std::fs::write(root.join("deep.envrc"), "").unwrap();
        std::fs::create_dir_all(root.join("a")).unwrap();
        std::fs::write(root.join("a/.envrc"), "").unwrap();
        std::fs::create_dir_all(beside.join("p/.Cargo")).unwrap();
        std::fs::create_dir_all(beside.join("p/.jj")).unwrap();
        std::fs::create_dir_all(root.join("a/.jj/repo")).unwrap();
        std::fs::write(root.join("a/.jj/repo/config.toml"), "").unwrap();
        std::fs::create_dir_all(root.join("a/.claude")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/x/.vscode")).unwrap();
        let git = [root.join(".git")];
        let found = search(&root, std::slice::from_ref(&beside), &git);
        let rules = Rules::new(&root, std::slice::from_ref(&beside), &git, &found);
        for path in found.guarded.keys() {
            let (dir, name) = (
                path.parent().unwrap(),
                path.file_name().unwrap().to_str().unwrap(),
            );
            assert!(
                rules.refuses(dir, name),
                "the search guards {path:?}, the watch would not"
            );
        }
        assert!(found.folders.contains(&root.join("a")));
        assert!(
            found.guarded.contains_key(&root.join("a/.claude")),
            "guarded below the top"
        );
        assert!(
            !found
                .guarded
                .contains_key(&root.join("node_modules/x/.vscode")),
            "not in a package's folder"
        );
        // Below the top as at it, but in what a package manager fills.
        assert!(rules.refuses(&root.join("a"), ".cargo"));
        assert!(rules.refuses(&root.join("b/.jj"), "workspace-config.toml"));
        assert!(!rules.refuses(&root.join("b/.jj/repo"), "store"));
        assert!(rules.refuses(&root.join("a"), "OpenCode.json"));
        // The long s and the Kelvin sign fold as Seatbelt's pattern folds them.
        assert!(rules.refuses(&root.join("a"), ".v\u{17F}code"));
        assert!(rules.refuses(&root.join("a"), ".hus\u{212A}y"));
        assert!(rules.refuses(&root.join("node_modules/x"), ".envrc"));
        assert!(
            rules.refuses(&root.join("node_modules/x"), ".cargo"),
            "only a package's .vscode"
        );
        assert!(rules.refuses(&root.join("a/target/b"), ".cargo"));
        for (dir, name) in [
            (root.clone(), "src"),
            (root.join("a"), "main.rs"),
            (root.join(".git"), "objects"),
            (root.join("node_modules/x"), ".vscode"),
        ] {
            assert!(!rules.refuses(&dir, name), "{dir:?} {name}");
        }
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(beside).unwrap();
    }

    #[test]
    fn a_repository_moved_with_its_folder_is_no_new_one() {
        let root = folder();
        std::fs::create_dir_all(root.join("packages/a/.git/hooks")).unwrap();
        let before = search(&root, &[], &[]);
        std::fs::rename(root.join("packages/a"), root.join("packages/b")).unwrap();
        std::fs::create_dir_all(root.join("packages/c/.git")).unwrap();
        let after = search(&root, &[], &[]);
        assert_eq!(
            appeared(&before, &after),
            vec![root.join("packages/c/.git")]
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A folder that looks filled by a tool is no place to hide a repository in.
    #[test]
    fn a_repository_brought_into_a_folder_a_tool_fills_is_found() {
        let root = folder();
        let make = |dir: &str| {
            for part in ["objects", "refs"] {
                std::fs::create_dir_all(root.join(dir).join(part)).unwrap();
            }
            std::fs::write(root.join(dir).join("HEAD"), "ref: refs/heads/main").unwrap();
        };
        let marked = |dir: &str| {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            std::fs::write(root.join(dir).join("pyvenv.cfg"), "").unwrap();
        };
        marked("a/venv");
        // There before: the owner's, and none of a command's.
        std::fs::create_dir_all(root.join("a/venv/src/own/.git")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/@of/one/.git")).unwrap();
        let mark = "node_modules/.package-lock.json";
        for file in [mark, "a/venv/.env", "node_modules/@of/.env"] {
            std::fs::write(root.join(file), "").unwrap();
        }
        make("a/venv/own.git");
        let before = search(&root, &[], &[]);
        for known in ["a/venv/src/own/.git", "node_modules/@of/one/.git"] {
            assert!(before.git_dirs.contains(&root.join(known)), "{known}");
        }
        assert_eq!(before.env_files, [root.join("a/venv/.env")]);
        let since = || search_since(&root, &[], &[], Some(&before), MAX_ENTRIES);
        assert_eq!(appeared(&before, &since()), Vec::<PathBuf>::new());
        marked("b/venv");
        make("b/venv/lib/deep/r");
        std::fs::create_dir_all(root.join("b/venv/lib/deep/p/.git")).unwrap();
        make("a/venv/r");
        std::fs::create_dir_all(root.join("a/venv/p/.git")).unwrap();
        let new = appeared(&before, &since());
        let expected = [
            "a/venv/p/.git",
            "a/venv/r/HEAD",
            "b/venv/lib/deep/p/.git",
            "b/venv/lib/deep/r/HEAD",
        ];
        assert_eq!(new, expected.map(|path| root.join(path)));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// On Linux a command may remove a held link before Glut puts it back, and the number that frees goes to what it
    /// makes next: a new repository is none that was there under another name.
    #[test]
    fn a_new_folder_with_a_removed_links_number_is_new() {
        let root = folder();
        std::os::unix::fs::symlink("shared", root.join(".vscode")).unwrap();
        let before = search(&root, &[], &[]);
        std::fs::create_dir_all(root.join("a/.git")).unwrap();
        let mut after = search(&root, &[], &[]);
        let link = before.guarded[&root.join(".vscode")].id.clone();
        let made = after.guarded.get_mut(&root.join("a/.git")).unwrap();
        (made.id.device, made.id.inode) = (link.device, link.inode);
        assert_eq!(appeared(&before, &after), [root.join("a/.git")]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A repository in `root` that names one at `path` in its index, where no search has to find it.
    fn names_one(root: &Path, path: &str) {
        let git = |folder: &Path, args: &[&str]| {
            let mut git = std::process::Command::new("git");
            git.args(["-c", "user.name=t", "-c", "user.email=t@t"]);
            let done = git.args(args).current_dir(folder).output().unwrap();
            assert!(done.status.success(), "{args:?}: {done:?}");
        };
        let inner = root.join(path);
        std::fs::create_dir_all(&inner).unwrap();
        // Once: a second time writes `config` anew, and the number it frees may go to the next folder made.
        if !root.join(".git/HEAD").exists() {
            git(root, &["init", "-q"]);
        }
        if !inner.join(".git").exists() {
            git(&inner, &["init", "-q"]);
            std::fs::write(inner.join("f"), "f").unwrap();
            git(&inner, &["add", "f"]);
            git(&inner, &["commit", "-qm", "one"]);
        }
        git(root, &["add", "-f", path]);
    }

    /// Filled with entries past what one search looks at, the folders hide no repository that git would go into: what
    /// the index names is looked at all the same (security audit 2026-12-25).
    #[test]
    fn a_folder_too_full_to_search_hides_no_repository_the_index_names() {
        let root = folder();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let before = search(&root, &[], &[root.join(".git")]);
        assert!(before.complete);
        names_one(&root, "target/a/b/sub");
        std::fs::write(
            root.join("target/CACHEDIR.TAG"),
            "Signature: 8a477f597d28d172789f06886806bc55",
        )
        .unwrap();
        let named = root.join("target/a/b/sub/.git");
        // Before a command there is nothing to compare with, and the index is not asked.
        let alone = search_since(&root, &[], &[], None, 3);
        assert!(!alone.complete && !alone.guarded.contains_key(&named));
        for most in [1, 3, MAX_ENTRIES] {
            let after = search_since(&root, &[], &[], Some(&before), most);
            assert_eq!(after.complete, most == MAX_ENTRIES);
            assert!(appeared(&before, &after).contains(&named), "{most}");
        }
        // Nor where the working folder is no repository itself, but holds some.
        let above = folder();
        names_one(&above.join("one"), "vendor/own");
        let before = search(&above, &[], &[]);
        names_one(&above.join("one"), "a/b/sub");
        let after = search_since(&above, &[], &[], Some(&before), 1);
        let new = appeared(&before, &after);
        assert_eq!(new, [above.join("one/a/b/sub/.git")]);
        std::fs::remove_dir_all(above).unwrap();
        // A tool's own folder, however full, keeps the search from nothing beside it.
        for at in 0..40 {
            std::fs::create_dir_all(root.join(format!("target/fill/{at}"))).unwrap();
        }
        std::fs::create_dir_all(root.join("z/y/.vscode")).unwrap();
        let after = search_since(&root, &[], &[], Some(&before), 30);
        assert!(!after.complete);
        assert!(after.guarded.contains_key(&root.join("z/y/.vscode")));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// What was hidden while the folders were too full to be searched is no old one of the owner's once they are not
    /// any more: whatever an index names from then on is looked at.
    #[test]
    fn a_repository_hidden_while_no_search_went_through_is_not_named_later() {
        let (above, home) = (folder(), folder());
        let root = above.join("one");
        names_one(&root, "vendor/own");
        let mut policy = super::super::Policy::new(&above, &home, &[], &[]);
        policy.quarantine = home.join("quarantine");
        let names = |path: &str, watch: Watch| {
            names_one(&root, path);
            watch.settle().unwrap_or_default()
        };
        let whole = || search(&above, &[], &[]);
        assert_eq!(names("vendor/own", Watch::new(&policy, whole())), "");
        // Put there without a name meanwhile, in the project last seen when the search still went through.
        assert!(!search_since(&above, &[], &[], None, 1).complete);
        names_one(&root, "a/b/sub");
        crate::snapshot::unname_repository(&root, Path::new("a/b/sub")).unwrap();
        #[cfg(target_os = "macos")]
        {
            let found = search_since(&above, &[], &[], None, 0);
            assert!(found.guarded.is_empty());
            let said = names("a/b/sub", Watch::of_named(&policy, &found));
            assert!(said.contains("a/b/sub to git"), "{said}");
        }
        let said = names("a/b/sub", Watch::new(&policy, whole()));
        assert!(said.contains("a/b/sub to git"), "{said}");
        let named = crate::snapshot::repositories_named_in(&root).unwrap();
        assert_eq!(named, [PathBuf::from("vendor/own")]);
        for dir in [above, home] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    /// The same where the folders were too full before the command already, which macOS runs all the same.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_folder_never_searched_whole_is_checked_for_what_its_index_names() {
        let (root, home) = (folder(), folder());
        names_one(&root, "vendor/own");
        let mut policy = super::super::Policy::new(&root, &home, &[], &[]);
        policy.quarantine = home.join("quarantine");
        let found = search_since(&root, &[], &[], None, 1);
        assert!(!found.complete);
        let watch = Watch::of_named(&policy, &found);
        names_one(&root, "a/b/sub");
        let said = watch.settle().unwrap();
        assert!(
            said.contains("a/b/sub to git") && !said.contains("vendor"),
            "{said}"
        );
        // It may be the owner's, who has it here since long: it stays, and git goes into it no more.
        assert!(root.join("a/b/sub/.git").exists());
        let named = crate::snapshot::repositories_named_in(&root).unwrap();
        assert_eq!(named, [PathBuf::from("vendor/own")]);
        assert_eq!(Watch::of_named(&policy, &found).settle(), None);
        // Put where a name stands already, the index says nothing of it: at a submodule never fetched, then in place of
        // one that was.
        let own = root.join("vendor/own/.git");
        for name in ["one", "two", "three"] {
            names_one(&home.join(name), "sub");
        }
        let put = |name: &str| std::fs::rename(home.join(name).join("sub/.git"), &own).unwrap();
        std::fs::rename(&own, home.join("fetched")).unwrap();
        for stands in [false, true] {
            if stands {
                put("two");
            }
            let watch = Watch::of_named(&policy, &found);
            if stands {
                std::fs::rename(&own, home.join("away")).unwrap();
            }
            put(if stands { "three" } else { "one" });
            let said = watch.settle().unwrap();
            assert!(
                said.contains("vendor/own/.git, which no command may"),
                "{said}"
            );
            assert!(!own.exists());
            let still = crate::snapshot::repositories_named_in(&root).unwrap();
            assert_eq!(still, named);
        }
        // An index nobody can read is said, and costs no name.
        let index = std::fs::read(root.join(".git/index")).unwrap();
        std::fs::write(root.join(".git/index"), "none").unwrap();
        let watch = Watch::of_named(&policy, &found);
        std::fs::write(root.join(".git/index"), index).unwrap();
        names_one(&root, "a/b/sub");
        let said = watch.settle().unwrap();
        assert!(
            said.contains("could not be checked") && said.contains("a/b/sub to git"),
            "{said}"
        );
        let still = crate::snapshot::repositories_named_in(&root).unwrap();
        assert_eq!(still, named);
        // Kept from taking it out again, Glut leaves nothing there git could go into.
        let watch = Watch::of_named(&policy, &found);
        names_one(&root, "a/b/sub");
        std::fs::write(root.join(".git/index.lock"), "").unwrap();
        let said = watch.settle().unwrap();
        assert!(said.contains("could not take it out again"), "{said}");
        assert!(!root.join("a/b/sub/.git").exists(), "{said}");
        for dir in [root, home] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    /// Git goes from folder to folder, so it reaches what no whole path names any more: such a folder is none that is
    /// gone.
    #[test]
    fn a_path_too_long_for_the_system_hides_no_repository() {
        use rustix::fs::{Mode, mkdirat};
        let (root, home) = (folder(), folder());
        std::fs::create_dir_all(root.join("target")).unwrap();
        std::fs::write(
            root.join("target/CACHEDIR.TAG"),
            "Signature: 8a477f597d28d172789f06886806bc55",
        )
        .unwrap();
        let mut policy = super::super::Policy::new(&root, &home, &[], &[]);
        policy.quarantine = home.join("quarantine");
        let before = search(&root, &[], &[]);
        assert!(before.complete && before.unreadable.is_empty());
        let watch = Watch::new(&policy, before);
        // Folder by folder, as a command does with `cd`.
        let name = "d".repeat(40);
        let mut at = open_without_links(&root.join("target")).unwrap();
        let mut length = root.join("target").as_os_str().len();
        let most = if cfg!(target_os = "macos") {
            1024
        } else {
            4096
        };
        while length < most {
            mkdirat(&at, name.as_str(), Mode::RWXU).unwrap();
            at = opened(&at, std::ffi::OsStr::new(&name)).unwrap();
            length += name.len() + 1;
        }
        mkdirat(&at, ".git", Mode::RWXU).unwrap();
        let said = watch.settle().unwrap_or_default();
        assert!(
            said.contains("Glut moved it to") && said.contains("/too-long-"),
            "{said}"
        );
        assert!(rustix::fs::openat(&at, ".git", rustix::fs::OFlags::RDONLY, Mode::empty()).is_ok());
        let after = search(&root, &[], &[]);
        assert!(after.unreadable.is_empty(), "it stands there no more");
        for dir in [root, home] {
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    /// A folder git takes for a repository without being named `.git` runs code by its `config` as well: a new one is
    /// taken apart, one that was there keeps its parts as they are.
    #[test]
    fn a_disguised_git_folder_is_found_whole_or_in_parts() {
        let root = folder();
        let make = |dir: &str, parts: &[&str]| {
            for part in parts {
                let path = root.join(dir).join(part);
                if ["HEAD", "head", "config", "commondir"].contains(part) {
                    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                    std::fs::write(path, "ref: refs/heads/main").unwrap();
                } else {
                    std::fs::create_dir_all(path).unwrap();
                }
            }
        };
        make("fixtures/old.git", &["HEAD", "objects", "refs", "config"]);
        make("half", &["HEAD", "objects"]);
        make("src", &["head/objects", "refs", "objects"]);
        let before = search(&root, &[], &[]);
        assert_eq!(before.unnamed_git_dirs, [root.join("fixtures/old.git")]);
        assert!(
            before
                .guarded
                .contains_key(&root.join("fixtures/old.git/config"))
        );
        make("docs", &["HEAD", "objects", "refs", "config", "hooks"]);
        make("half", &["refs"]);
        make("linked", &["HEAD", "commondir"]);
        let after = search(&root, &[], &[]);
        let new = appeared(&before, &after);
        for path in ["docs/HEAD", "docs/config", "docs/hooks", "half/HEAD"] {
            assert!(new.contains(&root.join(path)), "{path}: {new:?}");
        }
        assert!(new.contains(&root.join("linked/HEAD")), "{new:?}");
        assert!(
            !new.iter()
                .any(|path| path.starts_with(root.join("fixtures")))
        );
        // The watch takes whichever part completes it, and leaves such names alone elsewhere.
        let rules = Rules::new(&root, &[], &[], &before);
        assert!(rules.refuses(&root.join("docs"), "HEAD"));
        assert!(rules.refuses(&root.join("half"), "refs"));
        assert!(rules.refuses(&root.join("fixtures/old.git"), "config"));
        assert!(!rules.refuses(&root.join("src"), "refs"));
        assert!(!rules.refuses(&root.join("a"), "objects"));
        let held = folder();
        assert!(quarantine(&new, &held).iter().all(|(_, to)| to.is_ok()));
        assert!(!is_git_folder(&root.join("docs")) && !is_git_folder(&root.join("half")));
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(held).unwrap();
    }

    #[test]
    fn beside_a_protected_name_counts_at_any_depth_in_any_case() {
        let root = folder();
        let beside = folder();
        std::fs::create_dir_all(beside.join("project/.VSCode")).unwrap();
        let found = search(&root, std::slice::from_ref(&beside), &[]);
        assert!(found.guarded.contains_key(&beside.join("project/.VSCode")));
        std::fs::remove_dir_all(root).unwrap();
        std::fs::remove_dir_all(beside).unwrap();
    }
}
