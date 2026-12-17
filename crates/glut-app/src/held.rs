//! Who has a kept session open (glut-gui S13): a session's file is written whole after every turn, so the same one open
//! twice would lose the turns of one of them. Whoever opens a session holds it by a lock on a small file of
//! `~/.glut/sessions.open/`, which the system takes back however the program ends. Nobody writes or deletes a session
//! another holds.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read as _, Seek as _, Write as _};
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::store;

/// The folder of the locks, below `~/.glut`.
const DIR: &str = "sessions.open";
/// How often, and how long apart, a lock is tried: a list looking who holds it has it for a moment.
const TRIES: u32 = 10;
const BETWEEN: Duration = Duration::from_millis(4);
/// The most read of a lock's file.
const MOST_BYTES: u64 = 256;

/// What holds a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    Terminal,
    Window,
    Editor,
}

/// Who holds a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holder {
    pub by: By,
    /// Its process.
    pub pid: u32,
}

/// Another has the session open — whom, where that could be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Taken(pub Option<Holder>);

impl Taken {
    /// Whether it is this very program: a session it is just letting go of, or has open a second time.
    pub fn is_ours(self) -> bool {
        self.0.is_some_and(|by| by.pid == std::process::id())
    }
}

/// A session held by this program, until it is dropped.
#[derive(Debug)]
pub struct Held {
    /// Open, it keeps the lock.
    _file: File,
    path: PathBuf,
    id: String,
}

impl Held {
    /// Holds the session `id` — or nothing (`None`) where no lock can be kept, as on a full disk: then the session
    /// opens unheld, as it did before there were locks.
    ///
    /// # Errors
    ///
    /// [`Taken`] when another has it open: it must not be written then, nor deleted.
    pub fn take(home: &Path, id: &str, by: By) -> Result<Option<Self>, Taken> {
        let dir = home.join(glut::providers::DIR).join(DIR);
        if !store::is_id(id) || glut::providers::make_private_dir(&dir).is_err() {
            return Ok(None);
        }
        let path = dir.join(id);
        for attempt in 0..TRIES {
            if attempt > 0 {
                std::thread::sleep(BETWEEN);
            }
            let Some(mut file) = open(&path, true) else {
                return Ok(None);
            };
            match file.try_lock() {
                Ok(()) => {}
                Err(TryLockError::WouldBlock) => continue,
                Err(TryLockError::Error(_)) => return Ok(None),
            }
            // Taken away between its opening and its lock: the next opener would hold another file.
            if !same(&file, &path) {
                continue;
            }
            let holder = Holder {
                by,
                pid: std::process::id(),
            };
            // Unwritten, the lock holds all the same; only who has it stays unsaid.
            let _ = serde_json::to_vec(&holder)
                .map_err(std::io::Error::from)
                .and_then(|text| {
                    file.set_len(0)?;
                    file.rewind()?;
                    file.write_all(&text)
                });
            return Ok(Some(Self {
                _file: file,
                path,
                id: id.to_owned(),
            }));
        }
        Err(Taken(holder(home, id)))
    }

    /// The session held.
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // Before the lock goes with the file: whoever opened it meanwhile sees it is gone and takes a new one.
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Who has the session `id` open now; `None` where nobody does.
pub fn holder(home: &Path, id: &str) -> Option<Holder> {
    if !store::is_id(id) {
        return None;
    }
    let path = home.join(glut::providers::DIR).join(DIR).join(id);
    let file = open(&path, false)?;
    if !matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock)) {
        return None;
    }
    let mut text = String::new();
    file.take(MOST_BYTES).read_to_string(&mut text).ok()?;
    serde_json::from_str(&text).ok()
}

/// Takes away the locks' files that programs which ended without letting go left behind.
pub fn sweep(home: &Path) {
    let dir = home.join(glut::providers::DIR).join(DIR);
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        // Held for a moment, its file goes with it; one that is open stays.
        let id = entry.file_name();
        let _ = Held::take(home, &id.to_string_lossy(), By::Terminal);
    }
}

/// The bytes the locks' files take.
pub fn size(home: &Path) -> u64 {
    glut::clean::size_of(&home.join(glut::providers::DIR).join(DIR))
}

/// The lock's file, opened through no link — made where `make`.
pub(crate) fn open(path: &Path, make: bool) -> Option<File> {
    let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
    OpenOptions::new()
        .read(true)
        .write(make)
        .create(make)
        .truncate(false)
        .mode(0o600)
        .custom_flags(flags.bits() as i32)
        .open(path)
        .ok()
}

/// Whether `file` still is what `path` names.
fn same(file: &File, path: &Path) -> bool {
    match (file.metadata(), std::fs::symlink_metadata(path)) {
        (Ok(open), Ok(named)) => (open.dev(), open.ino()) == (named.dev(), named.ino()),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_is_held_by_one_until_it_lets_go() {
        let home = std::env::temp_dir().join(format!("glut-held-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        assert_eq!(holder(&home, "a-1"), None);
        let take = |id: &str| Held::take(&home, id, By::Terminal);
        let held = take("a-1").expect("free").expect("a lock");
        let by = holder(&home, "a-1").expect("held");
        assert_eq!((by.by, by.pid), (By::Terminal, std::process::id()));
        let taken = take("a-1").expect_err("held");
        assert_eq!(taken, Taken(Some(by)));
        assert!(taken.is_ours());
        assert!(take("a-2").expect("free").is_some());
        // What a program that ended left behind goes; what is held stays.
        let dir = home.join(glut::providers::DIR).join(DIR);
        std::fs::write(dir.join("a-3"), "{}").unwrap();
        sweep(&home);
        assert!(!dir.join("a-3").exists());
        assert!(take("a-1").is_err());
        drop(held);
        assert_eq!(holder(&home, "a-1"), None);
        assert!(take("a-1").expect("free").is_some());
        assert!(take("../a").expect("no such session").is_none());
        let _ = std::fs::remove_dir_all(&home);
    }
}
