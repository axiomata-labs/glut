//! What a command is about to delete or write over and no snapshot holds — an ignored data folder, a large file —, set
//! aside before it runs: a copy in the folder's shadow store, which an undo puts back. So `auto` asks only about what
//! cannot be kept this way.
//!
//! * **One place per run and step**: `<store>/aside/<run>/<step>/<path in the folder>`. The first copy of a path in a
//!   step stays — it is the folder before the step. It goes with the run's record.
//! * **No room where the file system clones** (APFS, Btrfs, XFS); elsewhere [`MOST_COPIED`] bounds it. A run keeps no
//!   more than [`MOST_BYTES`], and nothing where the disk is nearly full.
//! * **No link is followed**, on the way there or back: Glut does this outside the sandbox while a job of the model's
//!   may still run, and a folder swapped for a link would lead elsewhere.

use std::collections::{BTreeSet, HashSet};
use std::ffi::OsStr;
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rustix::fd::{AsFd, BorrowedFd, OwnedFd};
use rustix::fs::{AtFlags, FileType, Mode, OFlags, RawMode};
use rustix::io::Errno;

use crate::sandbox::scan::open_without_links;

/// What one run sets aside at most.
const MOST_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// What of it is copied byte by byte at most, for one command: the command waits for it.
const MOST_COPIED: u64 = 512 * 1024 * 1024;
/// How many files and folders one command sets aside at most.
const MOST_ENTRIES: usize = 50_000;
/// What stays free on the disk.
const LEFT_FREE: u64 = 5 * 1024 * 1024 * 1024;
/// What is set aside all the same where less is free: a file's worth, not a data folder's.
const SMALL: u64 = 16 * 1024 * 1024;
/// How deep a folder is followed.
const MOST_DEEP: usize = 64;
/// The run that keeps what an undo itself wrote over, by its time.
const REPLACED: &str = "replaced-";

/// Whether something below a folder that goes is not worth keeping: a tool makes it again.
pub(crate) type MadeAgain<'a> = &'a dyn Fn(&Path) -> bool;

/// Why something could not be set aside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Why {
    /// More than there is room for.
    TooLarge,
    /// More files than a command waits for.
    TooMany,
    /// A repository lies in it: its history is no file to put back among others.
    Repository,
    /// It cannot be read whole.
    Unreadable,
}

impl From<Errno> for Why {
    fn from(_: Errno) -> Self {
        Why::Unreadable
    }
}

impl From<std::io::Error> for Why {
    fn from(_: std::io::Error) -> Self {
        Why::Unreadable
    }
}

/// One run's and step's place in a store.
pub(super) struct Place<'a> {
    pub git_dir: &'a Path,
    pub run: &'a str,
    pub step: u32,
}

impl Place<'_> {
    fn of_run(&self) -> PathBuf {
        of_run(self.git_dir, self.run)
    }

    fn of_step(&self) -> PathBuf {
        self.of_run().join(self.step.to_string())
    }
}

/// Where a run's copies lie.
pub(super) fn of_run(git_dir: &Path, run: &str) -> PathBuf {
    git_dir.join("aside").join(run)
}

/// The list of what the snapshot before `step` left out, where it left out anything of this folder's own.
pub(super) fn left_out(git_dir: &Path, run: &str, step: u32) -> PathBuf {
    of_run(git_dir, run).join(format!("left-{step}"))
}

/// Whether anything was set aside before this step.
pub(super) fn holds(git_dir: &Path, run: &str, step: u32) -> bool {
    std::fs::read_dir(of_run(git_dir, run).join(step.to_string()))
        .is_ok_and(|mut entries| entries.next().is_some())
}

/// How far a setting aside goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reach {
    /// All of it; what stays behind is asked about.
    All,
    /// The same, but nobody is asked: what is too large is passed over for the rest.
    Most,
    /// What is only guessed to go: little of it, so no command waits long and the run keeps its room; passed over too.
    Little,
}

/// What is left of the bounds.
struct Room {
    entries: usize,
    bytes: u64,
    copied: u64,
}

impl Room {
    /// What a run that `held` so much already may set aside at once, with `free` bytes on the disk.
    fn of(reach: Reach, held: u64, free: u64) -> Self {
        let bytes = if free < LEFT_FREE {
            SMALL.min(free / 4)
        } else {
            MOST_BYTES.saturating_sub(held)
        };
        match reach {
            Reach::All | Reach::Most => Room {
                entries: MOST_ENTRIES,
                bytes,
                copied: MOST_COPIED,
            },
            Reach::Little => Room {
                entries: MOST_ENTRIES / 25,
                bytes: (bytes / 2).min(MOST_COPIED),
                copied: MOST_COPIED / 8,
            },
        }
    }
}

/// One copying: from the folder into the store, or back.
struct Copying<'a> {
    room: Room,
    /// What cannot be kept is passed over for what can.
    passes_over: bool,
    /// The same file as an earlier step of the run kept it: linked instead of copied again.
    earlier: Option<PathBuf>,
    /// On the way there: what the sandbox holds anyway or a tool makes again stays out.
    leaves_out: Option<MadeAgain<'a>>,
}

/// Sets `paths` (as stored, in `top`) aside, each for itself; those that could not be, with why.
pub(super) fn keep(
    place: &Place,
    top: &Path,
    paths: &BTreeSet<PathBuf>,
    made_again: MadeAgain,
    reach: Reach,
) -> Vec<(PathBuf, Why)> {
    let Some(first) = paths.first() else {
        return Vec::new();
    };
    let step = place.of_step();
    let ready = || -> Result<(OwnedFd, u64), Why> {
        super::make_private_dir(&step).map_err(|_| Why::Unreadable)?;
        let disk = rustix::fs::statvfs(&step)?;
        let free = disk.f_bavail.saturating_mul(disk.f_frsize);
        Ok((open_without_links(&step.canonicalize()?)?, free))
    };
    let (into, free) = match ready() {
        Ok(ready) => ready,
        Err(why) => return vec![(first.clone(), why)],
    };
    let mut copying = Copying {
        room: Room::of(reach, held(&place.of_run()), free),
        passes_over: reach != Reach::All,
        earlier: earlier(place),
        leaves_out: Some(made_again),
    };
    let mut missed = Vec::new();
    for path in paths {
        let kept = match path.strip_prefix(top) {
            Ok(below) => copying.one(top, below, into.as_fd()),
            Err(_) => Err(Why::Unreadable),
        };
        if let Err(why) = kept {
            missed.push((path.clone(), why));
            // No room for any more of them.
            if why == Why::TooMany {
                break;
            }
        }
    }
    missed
}

/// What a run holds already, a file linked into several steps counted once.
fn held(of_run: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt as _;
    let mut counted = HashSet::new();
    entries(of_run)
        .iter()
        .filter_map(|below| std::fs::symlink_metadata(of_run.join(below)).ok())
        .filter(|meta| meta.is_file() && counted.insert(meta.ino()))
        .map(|meta| meta.len())
        .sum()
}

/// Lets go of what `place` keeps and the command left in `top` as it was: an undo would only write an older state over
/// what others changed there since.
pub(super) fn let_go_untouched(place: &Place, top: &Path) {
    let step = place.of_step();
    if step.is_dir() {
        untouched(&step, top);
    }
}

/// [`let_go_untouched`] of one folder of copies; it goes with its last one where its own is still there.
fn untouched(kept: &Path, there: &Path) {
    // Never by way of a link that took the folder's place: what it leads to is not what was kept.
    let same_kind = std::fs::symlink_metadata(there).is_ok_and(|meta| meta.is_dir());
    let (true, Ok(entries)) = (same_kind, std::fs::read_dir(kept)) else {
        return;
    };
    for entry in entries.flatten() {
        let (kept, there) = (entry.path(), there.join(entry.file_name()));
        let kind = entry.file_type();
        if kind.is_ok_and(|kind| kind.is_dir()) {
            untouched(&kept, &there);
        } else if is_untouched(&kept, &there) {
            let _ = std::fs::remove_file(&kept);
        }
    }
    // One that still holds something stays.
    let _ = std::fs::remove_dir(kept);
}

/// Whether `there` is still the file `kept` was copied from: nothing wrote it, renamed it or changed its rights since.
fn is_untouched(kept: &Path, there: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let metas =
        std::fs::symlink_metadata(kept).and_then(|a| Ok((a, std::fs::symlink_metadata(there)?)));
    let Ok((a, b)) = metas else {
        return false;
    };
    if a.is_symlink() || b.is_symlink() {
        return same(kept, there);
    }
    (a.mode(), a.len(), a.mtime(), a.mtime_nsec()) == (b.mode(), b.len(), b.mtime(), b.mtime_nsec())
        && (b.ctime(), b.ctime_nsec()) <= (a.ctime(), a.ctime_nsec())
}

/// The run's newest step before this one that set anything aside.
fn earlier(place: &Place) -> Option<PathBuf> {
    steps(&place.of_run())
        .into_iter()
        .rfind(|step| *step < place.step)
        .map(|step| place.of_run().join(step.to_string()))
}

/// A run's steps that set something aside, oldest first.
fn steps(of_run: &Path) -> Vec<u32> {
    let mut steps: Vec<u32> = std::fs::read_dir(of_run)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .collect();
    steps.sort_unstable();
    steps
}

impl Copying<'_> {
    /// Copies `below` of the folder `top` to the same place below `into`.
    fn one(&mut self, top: &Path, below: &Path, into: BorrowedFd) -> Result<(), Why> {
        let (Some(parent), Some(name)) = (below.parent(), below.file_name()) else {
            return Err(Why::Unreadable);
        };
        let from = open_without_links(&top.join(parent))?;
        let to = made_like(into, parent, top)?;
        self.entry(from.as_fd(), name, to.as_fd(), below, 0)
    }

    /// Copies the entry `name` of `from` into `to`, where one of that name stays as it is.
    fn entry(
        &mut self,
        from: BorrowedFd,
        name: &OsStr,
        to: BorrowedFd,
        below: &Path,
        deep: usize,
    ) -> Result<(), Why> {
        if let Some(made_again) = self.leaves_out {
            if is_store(name) {
                return Err(Why::Repository);
            }
            // Named itself it is what goes: a command cannot read a `.env`, but it may write one anew. Below a folder
            // the sandbox lets no command take these, and a copy of a secret would only lie in one more place.
            let within = deep > 0;
            if within && (crate::sandbox::keeps_out(&below.to_string_lossy()) || made_again(below))
            {
                return Ok(());
            }
        }
        self.room.entries = self
            .room
            .entries
            .checked_sub(1)
            .filter(|_| deep < MOST_DEEP)
            .ok_or(Why::TooMany)?;
        // Waits for no pipe and no device a command may have put there.
        let flags =
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
        let file = match rustix::fs::openat(from, name, flags, Mode::empty()) {
            Ok(file) => file,
            Err(Errno::LOOP | Errno::MLINK) => {
                let leads = rustix::fs::readlinkat(from, name, Vec::new())?;
                return match rustix::fs::symlinkat(&leads, to, name) {
                    Ok(()) | Err(Errno::EXIST) => Ok(()),
                    Err(err) => Err(err.into()),
                };
            }
            // Gone meanwhile, or a socket: nothing that could be kept.
            Err(Errno::NOENT | Errno::NXIO | Errno::OPNOTSUPP) => return Ok(()),
            Err(err) => return Err(err.into()),
        };
        let meta = rustix::fs::fstat(&file)?;
        match FileType::from_raw_mode(meta.st_mode) {
            FileType::Directory => {
                let inside = folder_in(to, Path::new(name), 0o700)?;
                for entry in rustix::fs::Dir::read_from(&file)? {
                    let entry = entry?;
                    let name =
                        std::os::unix::ffi::OsStrExt::from_bytes(entry.file_name().to_bytes());
                    if name == OsStr::new(".") || name == OsStr::new("..") {
                        continue;
                    }
                    let (from, to) = (file.as_fd(), inside.as_fd());
                    match self.entry(from, name, to, &below.join(name), deep + 1) {
                        Err(why) if why == Why::TooMany || !self.passes_over => return Err(why),
                        _ => {}
                    }
                }
                // Its rights as they were, but never closed to its owner: the store is swept one day.
                let mode = Mode::from_raw_mode(meta.st_mode) | Mode::RWXU;
                rustix::fs::fchmod(&inside, mode).map_err(Why::from)
            }
            FileType::RegularFile => self.file(file, &meta, to, name, below),
            _ => Ok(()),
        }
    }

    fn file(
        &mut self,
        file: OwnedFd,
        meta: &rustix::fs::Stat,
        to: BorrowedFd,
        name: &OsStr,
        below: &Path,
    ) -> Result<(), Why> {
        if let Some(earlier) = &self.earlier
            && let Ok(known) = rustix::fs::lstat(earlier.join(below))
            && (
                known.st_mode,
                known.st_size,
                known.st_mtime,
                known.st_mtime_nsec,
            ) == (
                meta.st_mode,
                meta.st_size,
                meta.st_mtime,
                meta.st_mtime_nsec,
            )
            && let Ok(()) | Err(Errno::EXIST) = rustix::fs::linkat(
                rustix::fs::CWD,
                earlier.join(below),
                to,
                name,
                AtFlags::empty(),
            )
        {
            return Ok(());
        }
        let size = u64::try_from(meta.st_size).unwrap_or(u64::MAX);
        self.room.bytes = self.room.bytes.checked_sub(size).ok_or(Why::TooLarge)?;
        #[cfg(target_os = "macos")]
        match rustix::fs::fclonefileat(&file, to, name, rustix::fs::CloneFlags::NOOWNERCOPY) {
            Ok(()) | Err(Errno::EXIST) => return Ok(()),
            // Another volume, or one that cannot clone.
            Err(_) => {}
        }
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let made = match rustix::fs::openat(to, name, flags, Mode::RUSR | Mode::WUSR) {
            Ok(made) => made,
            Err(Errno::EXIST) => return Ok(()),
            Err(err) => return Err(err.into()),
        };
        let done = self.contents(file, made, meta, size);
        if done.is_err() {
            // Half a file is worse than none: an undo would put it back.
            let _ = rustix::fs::unlinkat(to, name, AtFlags::empty());
        }
        done
    }

    /// `file`'s bytes, rights and time into `made`.
    fn contents(
        &mut self,
        file: OwnedFd,
        made: OwnedFd,
        meta: &rustix::fs::Stat,
        size: u64,
    ) -> Result<(), Why> {
        #[cfg(target_os = "linux")]
        let cloned = rustix::fs::ioctl_ficlone(&made, &file).is_ok();
        #[cfg(not(target_os = "linux"))]
        let cloned = false;
        let (file, mut made) = (File::from(file), File::from(made));
        if !cloned {
            self.room.copied = self.room.copied.checked_sub(size).ok_or(Why::TooLarge)?;
            // One still being written may have grown: no further than there is room for.
            let copied = std::io::copy(&mut (&file).take(self.room.copied + size), &mut made)?;
            self.room.copied = self.room.copied.saturating_sub(copied.saturating_sub(size));
        }
        rustix::fs::fchmod(&made, Mode::from_raw_mode(meta.st_mode))?;
        made.set_modified(file.metadata()?.modified()?)?;
        Ok(())
    }
}

/// A repository's own store: Glut's snapshots of a project never hold one.
fn is_store(name: &OsStr) -> bool {
    [".git", ".jj", ".hg"]
        .iter()
        .any(|store| name.eq_ignore_ascii_case(store))
}

/// The folder `below` of `top`, made where it is not there; none on the way may be a link.
fn folder_in(top: BorrowedFd, below: &Path, mode: RawMode) -> Result<OwnedFd, Errno> {
    let flags = OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::RDONLY;
    let mut folder = rustix::fs::openat(top, ".", flags, Mode::empty())?;
    for part in below {
        match rustix::fs::mkdirat(&folder, part, Mode::from_raw_mode(mode)) {
            Ok(()) | Err(Errno::EXIST) => {}
            Err(err) => return Err(err),
        }
        folder = rustix::fs::openat(&folder, part, flags, Mode::empty())?;
    }
    Ok(folder)
}

/// [`folder_in`] for the way back: a folder that has to be made gets the rights its copy in `from` has.
fn made_like(top: BorrowedFd, below: &Path, from: &Path) -> Result<OwnedFd, Errno> {
    let mut folder = folder_in(top, Path::new(""), 0o755)?;
    let mut kept = from.to_path_buf();
    for part in below {
        kept.push(part);
        let there = rustix::fs::statat(&folder, part, AtFlags::SYMLINK_NOFOLLOW).is_ok();
        // Closed first: what comes into it may be private.
        folder = folder_in(folder.as_fd(), Path::new(part), 0o700)?;
        if !there {
            let mode = rustix::fs::lstat(&kept).map_or(0o755, |meta| meta.st_mode);
            rustix::fs::fchmod(&folder, Mode::from_raw_mode(mode & 0o777 | 0o700))?;
        }
    }
    Ok(folder)
}

/// Puts back into `top` what `run` set aside from its step `since` on (its first without one), but for the files
/// `recorded` in the snapshot, which came back with it. What lies there now and is not kept yet is kept first. Returns
/// what could not be put back.
pub(super) fn put_back(
    git_dir: &Path,
    run: &str,
    since: Option<u32>,
    top: &Path,
    recorded: &HashSet<PathBuf>,
) -> Vec<PathBuf> {
    // The store as it really lies: nothing in it is reached through a link either.
    let Ok(of_run) = of_run(git_dir, run).canonicalize() else {
        return Vec::new();
    };
    let mut done: HashSet<PathBuf> = HashSet::new();
    let mut missed = Vec::new();
    for step in steps(&of_run) {
        if since.is_some_and(|since| step < since) {
            continue;
        }
        let from = of_run.join(step.to_string());
        for below in entries(&from) {
            // The oldest copy is the folder as it was before.
            if recorded.contains(&below) || !done.insert(below.clone()) {
                continue;
            }
            if put(git_dir, &from, top, &below).is_err() {
                missed.push(below);
            }
        }
    }
    missed
}

/// The files, links and empty folders below `folder`, by their path in it.
fn entries(folder: &Path) -> Vec<PathBuf> {
    fn walk(folder: &Path, below: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(folder.join(below)) else {
            return;
        };
        let mut empty = true;
        for entry in entries.flatten() {
            empty = false;
            let path = below.join(entry.file_name());
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                walk(folder, &path, out);
            } else {
                out.push(path);
            }
        }
        if empty && !below.as_os_str().is_empty() {
            out.push(below.to_path_buf());
        }
    }
    let mut out = Vec::new();
    walk(folder, Path::new(""), &mut out);
    out
}

/// Puts one entry of `from` back at the same place in `top`.
fn put(git_dir: &Path, from: &Path, top: &Path, below: &Path) -> Result<(), Why> {
    let (Some(parent), Some(name)) = (below.parent(), below.file_name()) else {
        return Err(Why::Unreadable);
    };
    let kept = from.join(below);
    let top_folder = open_without_links(top)?;
    let to = made_like(top_folder.as_fd(), parent, from)?;
    if std::fs::symlink_metadata(&kept)?.is_dir() {
        return made_like(top_folder.as_fd(), below, from)
            .map(drop)
            .map_err(Why::from);
    }
    let there = top.join(below);
    if std::fs::symlink_metadata(&there).is_ok() {
        if same(&kept, &there) {
            return Ok(());
        }
        keep_replaced(git_dir, top, below)?;
    }
    let mut copying = Copying {
        room: Room {
            entries: 1,
            bytes: u64::MAX,
            copied: u64::MAX / 4,
        },
        passes_over: false,
        earlier: None,
        leaves_out: None,
    };
    // Beside it first, then in its place in one step: a copy that fails leaves what is there.
    let beside = std::ffi::OsString::from(format!(".glut-back-{}", std::process::id()));
    let _ = rustix::fs::unlinkat(&to, &beside, AtFlags::empty());
    let source = open_without_links(kept.parent().unwrap_or(from))?;
    copying.renamed(source.as_fd(), name, to.as_fd(), &beside)?;
    rustix::fs::renameat(&to, &beside, &to, name).map_err(|err| {
        let _ = rustix::fs::unlinkat(&to, &beside, AtFlags::empty());
        err.into()
    })
}

impl Copying<'_> {
    /// Copies the file or link `name` of `from` to `to` under the name `named`.
    fn renamed(
        &mut self,
        from: BorrowedFd,
        name: &OsStr,
        to: BorrowedFd,
        named: &OsStr,
    ) -> Result<(), Why> {
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        match rustix::fs::openat(from, name, flags, Mode::empty()) {
            Ok(file) => {
                let meta = rustix::fs::fstat(&file)?;
                self.file(file, &meta, to, named, Path::new(named))
            }
            Err(Errno::LOOP | Errno::MLINK) => {
                let leads = rustix::fs::readlinkat(from, name, Vec::new())?;
                rustix::fs::symlinkat(&leads, to, named).map_err(Why::from)
            }
            Err(err) => Err(err.into()),
        }
    }
}

/// Whether two files hold the same, or two links lead to the same.
fn same(one: &Path, other: &Path) -> bool {
    let metas =
        std::fs::symlink_metadata(one).and_then(|a| Ok((a, std::fs::symlink_metadata(other)?)));
    let Ok((a, b)) = metas else {
        return false;
    };
    if a.is_symlink() || b.is_symlink() {
        return std::fs::read_link(one)
            .ok()
            .is_some_and(|leads| std::fs::read_link(other).is_ok_and(|other| leads == other));
    }
    if !a.is_file() || !b.is_file() || a.len() != b.len() {
        return false;
    }
    if a.modified().ok() == b.modified().ok() {
        return true;
    }
    let (Ok(a), Ok(b)) = (
        crate::providers::open_no_follow(one),
        crate::providers::open_no_follow(other),
    ) else {
        return false;
    };
    let (mut a, mut b) = (std::io::BufReader::new(a), std::io::BufReader::new(b));
    let (mut left, mut right) = ([0u8; 8192], [0u8; 8192]);
    loop {
        let Ok(read) = a.read(&mut left) else {
            return false;
        };
        if read == 0 {
            return b.read(&mut right).is_ok_and(|read| read == 0);
        }
        if b.read_exact(&mut right[..read]).is_err() || left[..read] != right[..read] {
            return false;
        }
    }
}

/// Keeps what an undo is about to write over, unless a run holds just that already.
fn keep_replaced(git_dir: &Path, top: &Path, below: &Path) -> Result<(), Why> {
    let there = top.join(below);
    let known = std::fs::read_dir(git_dir.join("aside"))?
        .flatten()
        .flat_map(|run| {
            steps(&run.path())
                .into_iter()
                .map(move |step| run.path().join(step.to_string()))
        })
        .any(|step| same(&step.join(below), &there));
    if known {
        return Ok(());
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let place = Place {
        git_dir,
        run: &format!("{REPLACED}{now}"),
        step: 0,
    };
    let missed = keep(
        &place,
        top,
        &BTreeSet::from([there]),
        &|_| false,
        Reach::All,
    );
    missed.first().map_or(Ok(()), |(_, why)| Err(*why))
}

/// Sets aside, under `run`, what lies in `top` now of everything any run set aside before: an undo that puts those
/// back can itself be undone. What cannot be kept is left to [`put_back`], which writes nothing over unkept.
pub(super) fn keep_present(git_dir: &Path, top: &Path, run: &str, recorded: &HashSet<PathBuf>) {
    let mut present = BTreeSet::new();
    let runs = std::fs::read_dir(git_dir.join("aside"));
    for of_run in runs.into_iter().flatten().flatten().map(|run| run.path()) {
        for step in steps(&of_run) {
            for below in entries(&of_run.join(step.to_string())) {
                let there = top.join(&below);
                let file = std::fs::symlink_metadata(&there)
                    .is_ok_and(|meta| meta.is_file() || meta.is_symlink());
                if file && !recorded.contains(&below) {
                    present.insert(there);
                }
            }
        }
    }
    let place = Place {
        git_dir,
        run,
        step: 0,
    };
    keep(&place, top, &present, &|_| false, Reach::All);
}

/// Removes what lies there for a run without a record, once older than `keep`.
pub(super) fn sweep(git_dir: &Path, keep: Duration) {
    for run in std::fs::read_dir(git_dir.join("aside"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let mut record = run.file_name();
        record.push(".json");
        let old = run
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|made| made.elapsed().is_ok_and(|age| age > keep));
        if old && !git_dir.join("runs").join(record).exists() {
            let _ = std::fs::remove_dir_all(run.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Cover, Snapshots, keep_now, restore, restore_all, unchanged_steps};
    use super::*;

    /// A folder with an ignored `data/` and its store.
    struct Folder {
        dir: PathBuf,
        root: PathBuf,
        work: PathBuf,
        taken: Snapshots,
    }

    impl Folder {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("glut-aside-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("work/data/deep/empty")).unwrap();
            let dir = dir.canonicalize().unwrap();
            let (root, work) = (dir.join("store"), dir.join("work"));
            std::fs::write(work.join(".gitignore"), "data/\n*.db\n").unwrap();
            std::fs::write(work.join("a.txt"), "a").unwrap();
            std::fs::write(work.join("data/one.csv"), "1").unwrap();
            std::fs::write(work.join("data/deep/two.csv"), "2").unwrap();
            std::os::unix::fs::symlink("one.csv", work.join("data/way")).unwrap();
            let mut taken = Snapshots::open(&root, &work, "run").unwrap();
            taken.take(1).unwrap();
            Folder {
                dir,
                root,
                work,
                taken,
            }
        }

        fn aside(&self, paths: &[&str]) -> Result<(), (PathBuf, Why)> {
            let paths = paths.iter().map(|path| self.work.join(path)).collect();
            let cover = Cover::of([&self.taken]);
            let made_again = |below: &Path| below.ends_with("node_modules");
            let missed = cover.stores()[0].set_aside(&paths, &made_again, Reach::All);
            missed.into_iter().next().map_or(Ok(()), Err)
        }

        /// What the command left as it was is let go of.
        fn let_go(&self) {
            Cover::of([&self.taken]).let_go_untouched();
        }

        fn read(&self, path: &str) -> Option<String> {
            std::fs::read_to_string(self.work.join(path)).ok()
        }

        fn kept(&self, path: &str) -> PathBuf {
            super::super::store_of(&self.root, &self.work)
                .join("aside")
                .join(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn what_was_set_aside_comes_back_with_its_step_and_the_undo_can_be_undone() {
        use std::os::unix::fs::PermissionsExt as _;
        let mut folder = Folder::new("back");
        let run = folder.work.join("data/one.csv");
        std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o750)).unwrap();
        let made = std::fs::metadata(&run).unwrap().modified().unwrap();
        folder.aside(&["data"]).unwrap();
        std::fs::remove_dir_all(folder.work.join("data")).unwrap();
        assert!(
            unchanged_steps(&folder.root, &folder.work, "run").is_empty(),
            "a step that took only what no snapshot holds is one to undo"
        );
        // A later step writes one of them anew, and that is written over in turn.
        folder.taken.take(2).unwrap();
        std::fs::create_dir_all(folder.work.join("data")).unwrap();
        std::fs::write(&run, "second").unwrap();
        folder.aside(&["data/one.csv"]).unwrap();
        std::fs::write(&run, "third").unwrap();

        let before = keep_now(&folder.root, &folder.work, &[]).unwrap();
        restore(&folder.root, &folder.work, "run", Some(2)).unwrap();
        assert_eq!(folder.read("data/one.csv").as_deref(), Some("second"));
        assert_eq!(
            folder.read("data/deep/two.csv"),
            None,
            "gone before that step"
        );
        let (_, missed) = restore_all(&folder.root, &folder.work, "run", None).unwrap();
        assert!(missed.is_empty(), "{missed:?}");
        assert_eq!(folder.read("data/one.csv").as_deref(), Some("1"));
        assert_eq!(folder.read("data/deep/two.csv").as_deref(), Some("2"));
        assert!(folder.work.join("data/deep/empty").is_dir());
        assert_eq!(
            std::fs::read_link(folder.work.join("data/way")).unwrap(),
            Path::new("one.csv")
        );
        let back = std::fs::metadata(&run).unwrap();
        assert_eq!(back.permissions().mode() & 0o777, 0o750);
        assert_eq!(back.modified().unwrap(), made);

        restore(&folder.root, &folder.work, &before, None).unwrap();
        assert_eq!(folder.read("data/one.csv").as_deref(), Some("third"));
    }

    /// A folder comes back with its rights, and so does the one it lies in.
    #[test]
    fn a_folder_comes_back_as_closed_as_it_was() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = Folder::new("closed");
        let mode = |path: &str| {
            let meta = std::fs::metadata(folder.work.join(path)).unwrap();
            meta.permissions().mode() & 0o777
        };
        for path in ["data", "data/deep"] {
            let closed = std::fs::Permissions::from_mode(0o700);
            std::fs::set_permissions(folder.work.join(path), closed).unwrap();
        }
        folder.aside(&["data/deep/two.csv"]).unwrap();
        std::fs::remove_dir_all(folder.work.join("data")).unwrap();
        restore(&folder.root, &folder.work, "run", None).unwrap();
        assert_eq!(folder.read("data/deep/two.csv").as_deref(), Some("2"));
        assert_eq!((mode("data"), mode("data/deep")), (0o700, 0o700));
    }

    /// What the snapshot left out for its size was there before: made small by the run, it is still none of its files.
    #[test]
    fn an_undo_never_removes_what_was_left_out_when_the_run_began() {
        let mut folder = Folder::new("large");
        let large = folder.work.join("big one.bin");
        let file = File::create(&large).unwrap();
        file.set_len(super::super::MAX_FILE_BYTES + 1).unwrap();
        folder.taken.take(2).unwrap();
        std::fs::write(&large, "small now").unwrap();
        std::fs::write(folder.work.join("added.txt"), "the run's").unwrap();
        folder.taken.take(3).unwrap();
        restore(&folder.root, &folder.work, "run", Some(2)).unwrap();
        assert_eq!(folder.read("big one.bin").as_deref(), Some("small now"));
        assert_eq!(folder.read("added.txt"), None);
    }

    /// A guess takes in more than a command touches: what it left alone is no part of the undo.
    #[test]
    fn what_a_command_left_as_it_was_is_let_go_of() {
        let folder = Folder::new("untouched");
        folder.aside(&["data"]).unwrap();
        folder.let_go();
        assert!(!folder.kept("run/1").exists(), "nothing was touched");
        assert_eq!(unchanged_steps(&folder.root, &folder.work, "run"), [1]);

        folder.aside(&["data"]).unwrap();
        std::fs::write(folder.work.join("data/one.csv"), "9").unwrap();
        folder.let_go();
        let kept = entries(&folder.kept("run/1"));
        assert_eq!(kept, [Path::new("data/one.csv")]);
        // The owner's since.
        std::fs::write(folder.work.join("data/deep/two.csv"), "mine").unwrap();
        restore(&folder.root, &folder.work, "run", None).unwrap();
        assert_eq!(folder.read("data/one.csv").as_deref(), Some("1"));
        assert_eq!(folder.read("data/deep/two.csv").as_deref(), Some("mine"));
    }

    /// The same size and time are no proof, and a folder that took the place of another is not the one kept.
    #[test]
    fn what_was_moved_replaced_or_closed_counts_as_touched() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = Folder::new("touched");
        let one = folder.work.join("data/one.csv");
        folder.aside(&["data"]).unwrap();
        let time = std::fs::metadata(&one).unwrap().modified().unwrap();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&one, "9").unwrap();
        File::options()
            .write(true)
            .open(&one)
            .unwrap()
            .set_modified(time)
            .unwrap();
        let closed = std::fs::Permissions::from_mode(0o600);
        std::fs::set_permissions(folder.work.join("data/deep/two.csv"), closed).unwrap();
        folder.let_go();
        let kept = entries(&folder.kept("run/1"));
        assert!(kept.contains(&"data/one.csv".into()), "{kept:?}");
        assert!(kept.contains(&"data/deep/two.csv".into()), "{kept:?}");
        assert!(!kept.contains(&"data/way".into()), "{kept:?}");

        let folder = Folder::new("swapped");
        folder.aside(&["data"]).unwrap();
        std::fs::rename(folder.work.join("data"), folder.work.join("old")).unwrap();
        std::os::unix::fs::symlink("old", folder.work.join("data")).unwrap();
        folder.let_go();
        assert!(
            folder.kept("run/1/data/one.csv").is_file(),
            "never by way of a link"
        );
    }

    /// Nobody is asked about a guess, so what is too large does not keep the rest from being kept.
    #[test]
    fn a_guess_passes_over_what_is_too_large() {
        let folder = Folder::new("passes");
        let large = File::create(folder.work.join("data/a.bin")).unwrap();
        large.set_len(MOST_BYTES + 1).unwrap();
        std::fs::create_dir_all(folder.work.join("data/b/.git")).unwrap();
        std::fs::write(folder.work.join("data/b/x"), "x").unwrap();
        let keep = |reach| {
            let _ = std::fs::remove_dir_all(folder.kept("run/1"));
            let paths = BTreeSet::from([folder.work.join("data")]);
            let cover = Cover::of([&folder.taken]);
            cover.stores()[0].set_aside(&paths, &|_| false, reach);
            entries(&folder.kept("run/1"))
        };
        for reach in [Reach::Most, Reach::Little] {
            let kept = keep(reach);
            for there in ["data/one.csv", "data/deep/two.csv", "data/b/x"] {
                assert!(kept.contains(&there.into()), "{reach:?}: {kept:?}");
            }
            assert!(!kept.contains(&"data/a.bin".into()), "{reach:?}: {kept:?}");
        }
    }

    /// A secret a command writes anew is kept where it is named itself.
    #[test]
    fn a_secret_named_itself_is_kept_and_comes_back() {
        let folder = Folder::new("secret");
        std::fs::write(folder.work.join("data/.env"), "KEY=1").unwrap();
        folder.aside(&["data/.env"]).unwrap();
        std::fs::write(folder.work.join("data/.env"), "").unwrap();
        restore(&folder.root, &folder.work, "run", None).unwrap();
        assert_eq!(folder.read("data/.env").as_deref(), Some("KEY=1"));
    }

    #[test]
    fn an_undo_writes_nothing_over_that_is_not_kept() {
        let folder = Folder::new("over");
        folder.aside(&["data/one.csv"]).unwrap();
        std::fs::write(folder.work.join("data/one.csv"), "the owner's since").unwrap();
        restore(&folder.root, &folder.work, "run", None).unwrap();
        assert_eq!(folder.read("data/one.csv").as_deref(), Some("1"));
        let kept: Vec<PathBuf> = entries(&folder.kept(""))
            .into_iter()
            .filter(|path| path.starts_with(REPLACED) || path.to_string_lossy().contains(REPLACED))
            .collect();
        assert_eq!(kept.len(), 1, "{kept:?}");
        let kept = std::fs::read_to_string(folder.kept("").join(&kept[0])).unwrap();
        assert_eq!(kept, "the owner's since");
    }

    /// A job of the model's may swap a folder for a link while Glut copies: nothing is read or written through it.
    #[test]
    fn no_link_leads_out_of_the_folder_on_the_way_there_or_back() {
        let folder = Folder::new("links");
        let outside = folder.dir.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("one.csv"), "secret").unwrap();
        let data = folder.work.join("data");
        folder.aside(&["data/one.csv"]).unwrap();
        std::fs::rename(&data, folder.work.join("moved")).unwrap();
        std::os::unix::fs::symlink(&outside, &data).unwrap();
        let (_, missed) = restore_all(&folder.root, &folder.work, "run", None).unwrap();
        assert_eq!(
            std::fs::read_to_string(outside.join("one.csv")).unwrap(),
            "secret"
        );
        // The link is a file made since, which an undo takes away: the folder is made again in its place.
        assert!(missed.is_empty() && !data.is_symlink(), "{missed:?}");
        assert_eq!(folder.read("data/one.csv").as_deref(), Some("1"));
        std::fs::remove_dir_all(&data).unwrap();
        std::os::unix::fs::symlink(&outside, &data).unwrap();
        let store = super::super::store_of(&folder.root, &folder.work);
        let kept = folder.kept("run/1");
        assert!(put(&store, &kept, &folder.work, Path::new("data/one.csv")).is_err());
        assert_eq!(
            std::fs::read_to_string(outside.join("one.csv")).unwrap(),
            "secret"
        );
        let refused = folder.aside(&["data/one.csv", "data/two.csv"]).unwrap_err();
        assert_eq!(refused.1, Why::Unreadable);
        assert!(!folder.kept("run/1/data/two.csv").exists());
    }

    #[test]
    fn a_repository_and_too_much_are_refused_and_a_secret_and_a_cache_stay_out() {
        let folder = Folder::new("refused");
        let make = |path: &str| {
            let path = folder.work.join("data").join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        };
        make(".env");
        make("node_modules/p/index.js");
        // A pipe nobody writes to would hold whoever opens it to read.
        let pipe = std::process::Command::new("mkfifo")
            .arg(folder.work.join("data/pipe"))
            .status();
        assert!(pipe.unwrap().success());
        folder.aside(&["data"]).unwrap();
        assert!(folder.kept("run/1/data/one.csv").is_file());
        assert!(!folder.kept("run/1/data/.env").exists());
        assert!(!folder.kept("run/1/data/node_modules").exists());
        make("lib/.git/HEAD");
        assert_eq!(folder.aside(&["data"]).unwrap_err().1, Why::Repository);
        std::fs::remove_dir_all(folder.work.join("data/lib")).unwrap();
        let mut copying = Copying {
            room: Room {
                entries: MOST_ENTRIES,
                bytes: 0,
                copied: 0,
            },
            passes_over: false,
            earlier: None,
            leaves_out: None,
        };
        let into = open_without_links(&folder.dir).unwrap();
        let refused = copying.one(&folder.work, Path::new("a.txt"), into.as_fd());
        assert_eq!(refused, Err(Why::TooLarge));
        copying.room = Room {
            entries: 2,
            bytes: 9,
            copied: 9,
        };
        let refused = copying.one(&folder.work, Path::new("data"), into.as_fd());
        assert_eq!(refused, Err(Why::TooMany));
        // A disk nearly full still has room for a file's worth, and a guess takes less than what is known to go.
        let gb = 1024 * 1024 * 1024;
        assert_eq!(Room::of(Reach::All, gb, 100 * gb).bytes, MOST_BYTES - gb);
        assert_eq!(Room::of(Reach::All, gb, gb).bytes, SMALL);
        assert_eq!(Room::of(Reach::All, 0, 4096).bytes, 1024);
        let little = Room::of(Reach::Little, 0, 100 * gb);
        assert!(little.bytes <= MOST_BYTES / 4 && little.entries < MOST_ENTRIES / 10);
    }

    #[test]
    fn an_unchanged_file_is_kept_once_and_all_goes_with_the_record() {
        use std::os::unix::fs::MetadataExt as _;
        let mut folder = Folder::new("once");
        folder.aside(&["data"]).unwrap();
        let held_first = held(&folder.kept("run"));
        folder.taken.take(2).unwrap();
        folder.aside(&["data"]).unwrap();
        let second = std::fs::metadata(folder.kept("run/2/data/one.csv")).unwrap();
        assert_eq!(second.nlink(), 2);
        assert_eq!(held(&folder.kept("run")), held_first);
        super::super::clean(&folder.root, Duration::from_secs(3600), false);
        assert!(folder.kept("run").exists());
        std::thread::sleep(Duration::from_millis(20));
        super::super::clean(&folder.root, Duration::ZERO, false);
        assert!(!folder.kept("run").exists());
    }
}
