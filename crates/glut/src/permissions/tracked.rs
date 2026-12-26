//! Which files a repository tracks and whether they stand as it knows them, read from its `index` alone.
//!
//! Never by running git: a command in the sandbox may have made the folder a repository of its own (a planted `HEAD`,
//! `objects`, `refs` and `config`), and git started outside the sandbox does what such a `config` says (security audit
//! 2026-12-23). What is not read here with certainty is `None`, and the caller asks.

use std::path::{Path, PathBuf};

use crate::folder::{number, times_for_git};

/// An index larger than this is not read.
const MOST_BYTES: u64 = 64 * 1024 * 1024;
/// Nor one whose names come to more than this.
const MOST_NAMED: usize = 256 * 1024 * 1024;
/// The length of an object's name: SHA-1's and SHA-256's.
const HASHES: [usize; 2] = [20, 32];
/// The mode of a submodule's entry.
const LINK: u32 = 0o160_000;

/// A repository's index.
#[derive(Debug)]
pub struct Tracked {
    /// The top of its files.
    pub top: PathBuf,
    files: Vec<File>,
    /// When the index was written (seconds, nanoseconds): a file changed in that moment or later may differ unseen.
    written: (i64, i64),
}

/// A plain file's bytes, no more than [`MOST_BYTES`] of them. A command may have put a pipe or a device in its place:
/// neither is waited for or read.
fn plain(path: &Path) -> std::io::Result<(std::fs::Metadata, Vec<u8>)> {
    use std::io::Read as _;
    let file = crate::own::open_to_look(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > MOST_BYTES {
        return Err(std::io::Error::other("no file to read"));
    }
    let mut bytes = Vec::new();
    file.take(MOST_BYTES).read_to_end(&mut bytes)?;
    Ok((meta, bytes))
}

/// One file as the index has it.
#[derive(Debug, PartialEq, Eq)]
struct File {
    path: PathBuf,
    mode: u32,
    size: u32,
    /// When it was changed last (seconds, nanoseconds), as git saw it, and when its entry was.
    changed: (u32, u32),
    entry: (u32, u32),
}

impl Tracked {
    /// The repository `folder` (resolved) lies in.
    pub fn of(folder: &Path) -> Option<Self> {
        let (top, git) = folder.ancestors().find_map(|top| {
            let git = top.join(".git");
            std::fs::symlink_metadata(&git).ok()?;
            Some((top, git))
        })?;
        let git = if git.is_dir() {
            git
        } else {
            let named = String::from_utf8(plain(&git).ok()?.1).ok()?;
            top.join(named.trim_end().strip_prefix("gitdir: ")?)
        };
        let index = git.join("index");
        let (meta, bytes) = match plain(&index) {
            Ok(read) => read,
            // Nothing added yet.
            Err(err)
                if err.kind() == std::io::ErrorKind::NotFound && git.join("HEAD").is_file() =>
            {
                return Some(Tracked {
                    top: top.to_path_buf(),
                    files: Vec::new(),
                    written: (0, 0),
                });
            }
            Err(_) => return None,
        };
        let files = HASHES.iter().find_map(|hash| parse(&bytes, *hash))?;
        Some(Tracked {
            top: top.to_path_buf(),
            files,
            written: times_for_git(&meta).0,
        })
    }

    /// The tracked files that do not stand as the index has them, by their full path: what git writes over is nowhere
    /// else. One that stands so is in the repository's own objects. A submodule counts always, and so does a file
    /// nobody can say it of.
    pub fn changed(&self) -> impl Iterator<Item = PathBuf> {
        self.files.iter().filter_map(|file| {
            let path = self.top.join(&file.path);
            let now = std::fs::symlink_metadata(&path).ok()?;
            let time = |(secs, nanos): (u32, u32)| (i64::from(secs), i64::from(nanos));
            let known = time(file.changed);
            // Windows' index does not say when a file changed at all, and a program sets the other times as it likes.
            let untouched = !cfg!(windows)
                || number(&path, &now).is_ok_and(|(_, changed)| changed <= self.written);
            let same = file.mode != LINK
                && !now.is_dir()
                && u32::try_from(now.len()).is_ok_and(|size| size == file.size)
                && times_for_git(&now) == (known, time(file.entry))
                && untouched
                && known < self.written;
            (!same).then_some(path)
        })
    }

    /// Whether `path` is a file it tracks, by the very name the index has.
    pub fn holds(&self, path: &Path) -> bool {
        path.strip_prefix(&self.top)
            .is_ok_and(|below| self.files.iter().any(|file| file.path == below))
    }
}

/// Whether the last commit of the branch `name` in the repository `folder` lies in is known there by more than the
/// branch: it was checked out here (`HEAD`'s own log keeps it for weeks), or another branch or tag stands at it.
pub fn branch_is_held(folder: &Path, name: &str) -> bool {
    let read = |path: &Path| String::from_utf8(plain(path).ok()?.1).ok();
    let held = || {
        let git = folder
            .ancestors()
            .map(|top| top.join(".git"))
            .find(|git| std::fs::symlink_metadata(git).is_ok())?;
        // A worktree's folder names the repository's own, where the branches lie.
        let own = if git.is_dir() {
            git
        } else {
            let named = read(&git)?;
            git.parent()?
                .join(named.trim_end().strip_prefix("gitdir: ")?)
        };
        let common = match read(&own.join("commondir")) {
            Some(named) => own.join(named.trim_end()),
            None => own.clone(),
        };
        if name
            .split('/')
            .any(|part| part.is_empty() || part.starts_with('.'))
        {
            return None;
        }
        let packed = read(&common.join("packed-refs")).unwrap_or_default();
        let refs = || {
            let entries = packed.lines().filter(|line| !line.starts_with(['#', '^']));
            entries.filter_map(|line| line.split_once(' '))
        };
        let full = format!("refs/heads/{name}");
        let tip = match read(&common.join(&full)) {
            Some(tip) => tip.trim().to_owned(),
            None => refs().find(|(_, of)| *of == full)?.0.to_owned(),
        };
        let hash = tip.len() >= 40 && tip.chars().all(|c| c.is_ascii_hexdigit());
        let logged = [&own, &common]
            .iter()
            .filter_map(|git| read(&git.join("logs/HEAD")))
            .any(|log| {
                log.lines()
                    .any(|line| line.split(' ').take(2).any(|of| of == tip))
            });
        let elsewhere = refs().any(|(at, of)| at == tip && of != full);
        Some(hash && (logged || elsewhere))
    };
    held().unwrap_or(false)
}

/// The entries of an index whose object names are `hash` bytes long; `None` for one of another length, a broken one or
/// one split or thinned out in a way that leaves files unnamed.
fn parse(bytes: &[u8], hash: usize) -> Option<Vec<File>> {
    let number = |at: usize| -> Option<u32> {
        let four = bytes.get(at..at.checked_add(4)?)?;
        Some(u32::from_be_bytes(four.try_into().ok()?))
    };
    let version = number(4)?;
    if bytes.get(..4)? != b"DIRC" || !(2..=4).contains(&version) {
        return None;
    }
    let mut at = 12;
    let mut files = Vec::new();
    let mut name: Vec<u8> = Vec::new();
    let mut named = 0usize;
    for _ in 0..number(8)? {
        let begins = at;
        // Its times, device, inode, mode, owner, size and object, then the flags with the length of its name.
        let flags_at = begins + 40 + hash;
        let flags = bytes.get(flags_at..flags_at + 2)?;
        let extended = version >= 3 && flags[0] & 0x40 != 0;
        at = flags_at + if extended { 4 } else { 2 };
        if version == 4 {
            // Only what differs from the name before it.
            let (cut, used) = offset(bytes.get(at..)?)?;
            name.truncate(name.len().checked_sub(cut)?);
            at += used;
        } else {
            name.clear();
        }
        let rest = bytes.get(at..)?;
        let end = rest.iter().position(|byte| *byte == 0)?;
        name.extend(&rest[..end]);
        at += end + 1;
        if version < 4 {
            // Filled up with zeros to a multiple of eight.
            at = begins + (at - begins).next_multiple_of(8);
        }
        let mode = number(begins + 24)?;
        let kind = mode & 0o170_000;
        // A version 4 index can name the same long folder a million times in a few bytes.
        named = named
            .checked_add(name.len())
            .filter(|all| *all <= MOST_NAMED)?;
        if name.is_empty() || name[0] == b'/' || ![0o100_000, 0o120_000, LINK].contains(&kind) {
            return None;
        }
        files.push(File {
            path: crate::own::path_of(name.clone())?,
            mode,
            size: number(begins + 36)?,
            changed: (number(begins + 8)?, number(begins + 12)?),
            entry: (number(begins)?, number(begins + 4)?),
        });
    }
    let end = bytes.len().checked_sub(hash)?;
    while at < end {
        // Split over two files, or whole folders in one entry.
        if matches!(bytes.get(at..at + 4)?, b"link" | b"sdir") {
            return None;
        }
        let long = usize::try_from(number(at + 4)?).ok()?;
        at = at.checked_add(8)?.checked_add(long)?;
    }
    (at == end).then_some(files)
}

/// A number of git's variable length, and how many bytes it took.
fn offset(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut value = 0usize;
    for (at, byte) in bytes.iter().take(5).enumerate() {
        value = (value << 7) | usize::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            return Some((value, at + 1));
        }
        value += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::Real as _;

    struct Repo(PathBuf);

    impl Repo {
        fn new(name: &str, options: &[&str]) -> Self {
            let dir =
                std::env::temp_dir().join(format!("glut-tracked-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("src/a very long folder name")).unwrap();
            let repo = Repo(dir.real().unwrap());
            for (path, text) in [
                ("a", "1"),
                ("b.txt", "22"),
                ("src/lib.rs", "333"),
                ("src/lib_two.rs", "4444"),
                ("src/a very long folder name/c", "55555"),
                ("Ümlaut", "6"),
            ] {
                std::fs::write(repo.0.join(path), text).unwrap();
            }
            let mut init = vec!["init", "-q"];
            init.extend(options);
            repo.git(&init);
            repo.git(&["add", "."]);
            repo
        }

        fn git(&self, args: &[&str]) {
            let done = std::process::Command::new("git")
                .arg("-C")
                .arg(&self.0)
                .args(args)
                .output()
                .unwrap();
            assert!(done.status.success(), "{args:?}: {done:?}");
        }

        /// The index as if it was written a moment later: files made in the moment before it are no longer in doubt.
        fn settled(&self) -> Option<Tracked> {
            Tracked::of(&self.0.join("src")).map(|mut tracked| {
                tracked.written.0 += 5;
                tracked
            })
        }
    }

    impl Drop for Repo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn every_kind_of_index_git_writes_is_read_or_refused() {
        let repo = Repo::new("kinds", &[]);
        let check = |kind: &str| {
            let tracked = repo.settled().unwrap_or_else(|| panic!("{kind}"));
            assert_eq!(tracked.top, repo.0);
            assert_eq!(tracked.files.len(), 6, "{kind}");
            assert!(tracked.holds(&repo.0.join("src/lib_two.rs")), "{kind}");
            assert!(!tracked.holds(&repo.0.join("src")), "{kind}");
            let changed: Vec<PathBuf> = tracked.changed().collect();
            assert!(changed.is_empty(), "{kind}: {changed:?}");
        };
        check("as it is");
        for version in ["2", "3", "4"] {
            repo.git(&["update-index", "--index-version", version]);
            check(version);
        }
        // An entry with more flags.
        std::fs::write(repo.0.join("later"), "x").unwrap();
        repo.git(&["add", "--intent-to-add", "later"]);
        assert_eq!(repo.settled().unwrap().files.len(), 7);
        repo.git(&["update-index", "--split-index"]);
        assert!(repo.settled().is_none(), "split over two files");
    }

    #[test]
    fn a_file_that_differs_is_told_and_so_is_one_written_with_the_index() {
        let repo = Repo::new("differs", &["--object-format=sha256"]);
        std::fs::write(repo.0.join("b.txt"), "23").unwrap();
        std::fs::remove_file(repo.0.join("a")).unwrap();
        let changed: Vec<PathBuf> = repo.settled().unwrap().changed().collect();
        assert_eq!(changed, [repo.0.join("b.txt")]);
        let mut at_once = repo.settled().unwrap();
        at_once.written = (0, 0);
        assert_eq!(at_once.changed().count(), 5);
    }

    #[test]
    fn no_folder_is_a_repository_but_by_a_git_folder_or_file() {
        let repo = Repo::new("planted", &[]);
        let planted = repo.0.join("src");
        for dir in ["objects", "refs"] {
            std::fs::create_dir_all(planted.join(dir)).unwrap();
        }
        std::fs::write(planted.join("HEAD"), "ref: refs/heads/main").unwrap();
        assert_eq!(repo.settled().unwrap().top, repo.0);
        std::fs::rename(repo.0.join(".git"), repo.0.join("elsewhere")).unwrap();
        assert!(repo.settled().is_none());
        std::fs::write(repo.0.join(".git"), "gitdir: elsewhere\n").unwrap();
        assert_eq!(repo.settled().unwrap().files.len(), 6);
        // A pipe is not waited for, a device not read.
        let index = repo.0.join("elsewhere/index");
        std::fs::remove_file(&index).unwrap();
        #[cfg(unix)]
        {
            let piped = std::process::Command::new("mkfifo").arg(&index).status();
            assert!(piped.unwrap().success());
            assert!(repo.settled().is_none());
            std::fs::remove_file(&index).unwrap();
            crate::own::link("/dev/zero", &index).unwrap();
            assert!(repo.settled().is_none());
            std::fs::remove_file(&index).unwrap();
        }
        for broken in [&b"DIRC"[..], b"DIRC\0\0\0\x02\0\0\0\x09", b"x"] {
            std::fs::write(repo.0.join("elsewhere/index"), broken).unwrap();
            assert!(repo.settled().is_none());
        }
    }
}
