//! What a mount cannot say as a pattern (T59): Seatbelt refuses any `.env` at any depth and any new `.git`, `.envrc`
//! or protected name by a regex, existing or not; bubblewrap covers only what is there when the command starts. So
//! before every command the roots are searched for what to cover, and right after it for what it made that a pattern
//! would have refused — moved to a quarantine below `~/.glut`, never deleted.

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use super::built::{IN_PACKAGES, is_built};
use super::links::{self, Hop, Link, Search, UnderWay};
use super::{GIT_RUNS, JJ_RUNS, PACKAGED, PACKAGES, PROTECTED_IN_ROOT};

/// Folders searched no further where they carry their tool's mark: what a build or a package manager fills, where a
/// project keeps no `.env` of its own. One of such a name without its mark is searched like any other — a command
/// could name a folder so to hide a `.git` in it — and one that carries it only since the command ran is searched for
/// git's folders whole ([`Filled`]). Git folders are searched on their own ([`guard_git_dir`]).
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
    search_since(root, beside, git_dirs, None)
}

/// [`search`] after a command, `before` what it found before it: a folder that only now looks like one a tool fills may
/// have been made so to hide a repository in it.
fn search_since(
    root: &Path,
    beside: &[PathBuf],
    git_dirs: &[PathBuf],
    before: Option<&Found>,
) -> Found {
    // From here on, so no command ends unseen that led a link elsewhere as it was read.
    let search = Search::begin();
    let mut found = Found {
        complete: true,
        began: search.began(),
        ..Found::default()
    };
    let mut seen = 0usize;
    for name in PROTECTED_IN_ROOT {
        guard(&mut found, root.join(name), false);
    }
    let known = before.map(|before| &before.filled);
    walk(root, false, known, &mut found, &mut seen);
    for folder in beside {
        walk(folder, true, known, &mut found, &mut seen);
    }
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
    let known: std::collections::HashSet<(u64, u64)> = before
        .guarded
        .values()
        .map(|guard| (guard.id.device, guard.id.inode))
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
            before.guarded.contains_key(*path) || !known.contains(&(now.id.device, now.id.inode))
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
    let target = quarantine.join(path.strip_prefix("/").unwrap_or(path));
    let held = target.parent().unwrap_or(quarantine);
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(held)?;
    let from = open_without_links(parent)?;
    let to = rustix::fs::open(
        held,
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
}

impl Watch {
    /// Watches a command about to run under `policy`, with `before` searched for it.
    pub fn new(policy: &super::Policy, mut before: Found) -> Self {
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

    /// Moves what the command made that the sandbox refuses to the quarantine, and says so for its output.
    pub fn settle(mut self) -> Option<String> {
        self.settle_now()
    }

    fn settle_now(&mut self) -> Option<String> {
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
        let look = || search_since(&self.root, &self.beside, &self.git_dirs, Some(&before));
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
                "[the folders hold more than {MAX_ENTRIES} entries: what the command made past them was not checked]\n"
            ));
        }
        if !made.is_empty() {
            for (path, moved) in quarantine(&made, &held) {
                notes.push_str(&match moved {
                    Ok(to) => format!(
                        "[refused by the sandbox: the command made {}, which no command may; Glut moved it to {}]\n",
                        path.display(),
                        to.display()
                    ),
                    Err(err) => format!(
                        "[refused by the sandbox: the command made {}, which no command may; Glut could not move it \
                         away ({err}) — do not use it]\n",
                        path.display()
                    ),
                });
            }
        }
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
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    format!(
        "{secs}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

impl Drop for Watch {
    /// A command whose run stopped or timed out before it was settled is settled all the same: what it made goes,
    /// though nobody reads the note.
    fn drop(&mut self) {
        let _ = self.settle_now();
    }
}

/// Records `path` as guarded if it is there (a link too, never followed).
fn guard(found: &mut Found, path: PathBuf, writable: bool) {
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

/// Whether `name` is one of the `.env` files.
pub(super) fn is_env(name: &str) -> bool {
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
fn walk(top: &Path, beside: bool, known: Option<&Filled>, found: &mut Found, seen: &mut usize) {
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
            *seen += 1;
            if *seen > MAX_ENTRIES {
                found.complete = false;
                return;
            }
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
                    look_for_repositories(&path, new, found);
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

/// Looks for git's folders and `.env` files in `top`, which a tool fills: not far — every command asks, and there may
/// be thousands of files —, but where the tools put a repository (`.venv/src/<name>`, `node_modules/@<scope>/<name>`),
/// and all the way down where the command itself made it one (`whole`).
fn look_for_repositories(top: &Path, whole: bool, found: &mut Found) {
    let named = |dir: &Path| {
        dir.file_name()
            .map(|name| super::folded(&name.to_string_lossy()))
    };
    // Of thousands of packages only those of a scope lie deeper; their `.env` files are their own.
    let packages = named(top).is_some_and(|name| name == PACKAGES);
    let mut seen = 0usize;
    let mut pending = vec![(top.to_path_buf(), 0u8)];
    while let Some((dir, depth)) = pending.pop() {
        let git = dir.join(".git");
        if let Ok(meta) = std::fs::symlink_metadata(&git) {
            guard(found, git.clone(), true);
            if meta.is_dir() {
                found.git_dirs.push(git);
            }
        }
        if is_git_folder(&dir) {
            holds_repository(found, dir.clone(), dir.join("HEAD"));
        }
        let scope = || named(&dir).is_some_and(|name| name.starts_with('@'));
        let goes_on = whole || depth == 0 || depth == 1 && (!packages || scope());
        if !goes_on {
            continue;
        }
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                found.complete = false;
                return;
            }
            let (name, kind) = (entry.file_name(), entry.file_type());
            let name = name.to_string_lossy();
            if super::folded(&name) == ".git" {
                continue;
            }
            if kind.as_ref().is_ok_and(|kind| kind.is_dir()) {
                pending.push((entry.path(), depth.saturating_add(1)));
            } else if !packages && is_env(&name) && kind.is_ok_and(|kind| kind.is_file()) {
                found.env_files.push(entry.path());
            }
        }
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
        let since = || search_since(&root, &[], &[], Some(&before));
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
