//! What the owner marked of the kept sessions (glut-gui S5): the names they gave and the ones pinned, in
//! `~/.glut/session-marks.json`, written by Glut alone. A file of their own, not the sessions': a window that has the
//! session open writes its file after every turn, and would write over a name given elsewhere meanwhile.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::held::open;
use crate::projects::{read_own, write_own};
use crate::store::{self, Session};
use crate::text;

/// The marks' file, below `~/.glut`.
const FILE: &str = "session-marks.json";
/// The lock a change of them holds: read, changed and written back by two at once, one change would be lost.
const LOCK: &str = "session-marks.lock";
/// A marks' file larger than this is none: above what the most names can take.
const MAX_BYTES: u64 = 8 * 1024 * 1024;
/// The most names or pins kept: more is no file Glut wrote.
const MOST: usize = 10_000;
/// The longest name given, characters.
const NAME_CHARS: usize = 120;

/// The owner's marks, by the sessions' ids.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marks {
    #[serde(default)]
    names: BTreeMap<String, String>,
    #[serde(default)]
    pinned: BTreeSet<String>,
}

fn path(home: &Path) -> PathBuf {
    home.join(glut::providers::DIR).join(FILE)
}

/// The lock of a change, held until it is dropped; without one, where none can be kept, the change is made all the same.
fn lock(home: &Path) -> Option<File> {
    let dir = home.join(glut::providers::DIR);
    glut::providers::make_private_dir(&dir).ok()?;
    let file = open(&dir.join(LOCK), true)?;
    glut::lock::wait_for(&file).ok()?;
    Some(file)
}

impl Marks {
    /// The marks; none where the file is missing or not what Glut writes.
    pub fn load(home: &Path) -> Self {
        Self::read(home).unwrap_or_default()
    }

    /// The marks, none where there is no file yet.
    ///
    /// # Errors
    ///
    /// A message when there is a file but not one Glut wrote: a change must not write over it, and nobody may take its
    /// sessions for unpinned.
    pub fn read(home: &Path) -> Result<Self, String> {
        read_own(&path(home), MAX_BYTES, |marks: &Self| {
            marks.names.len() <= MOST && marks.pinned.len() <= MOST
        })
    }

    /// The bytes their file takes.
    pub fn size(home: &Path) -> u64 {
        std::fs::metadata(path(home)).map_or(0, |meta| meta.len())
    }

    /// The name the owner gave the session `id`.
    pub fn name_of(&self, id: &str) -> Option<&str> {
        self.names.get(id).map(String::as_str)
    }

    pub fn is_pinned(&self, id: &str) -> bool {
        self.pinned.contains(id)
    }

    /// `session` under the name the owner gave it, if any.
    pub(crate) fn name(&self, session: &mut Session) {
        if let Some(name) = self.name_of(&session.id) {
            name.clone_into(&mut session.title);
        }
    }

    /// Names the session `id`: one clean line, cut short.
    ///
    /// # Errors
    ///
    /// A message when nothing is left of the name, or it cannot be kept.
    pub fn rename(home: &Path, id: &str, name: &str) -> Result<(), String> {
        let name = text::clean(name).replace('\n', " ");
        let name = text::cut(name.trim(), NAME_CHARS);
        if name.is_empty() || !store::is_id(id) {
            return Err(format!("no name for session {id}"));
        }
        Self::change(home, |marks| {
            marks.names.insert(id.to_owned(), name);
        })
    }

    /// The session `id` pinned to the top, or no longer.
    ///
    /// # Errors
    ///
    /// A message when it cannot be kept.
    pub fn pin(home: &Path, id: &str, pinned: bool) -> Result<(), String> {
        Self::change(home, |marks| {
            if pinned {
                marks.pinned.insert(id.to_owned());
            } else {
                marks.pinned.remove(id);
            }
        })
    }

    /// Drops the marks of the sessions `gone`.
    ///
    /// # Errors
    ///
    /// A message when the rest cannot be kept.
    pub fn forget<S: AsRef<str>>(home: &Path, gone: &[S]) -> Result<(), String> {
        Self::change(home, |marks| {
            for id in gone {
                marks.names.remove(id.as_ref());
                marks.pinned.remove(id.as_ref());
            }
        })
    }

    /// Reads the marks, changes them and writes them back — where that changed anything.
    fn change(home: &Path, change: impl FnOnce(&mut Self)) -> Result<(), String> {
        let _one_at_a_time = lock(home);
        let before = Self::read(home)?;
        let mut marks = before.clone();
        change(&mut marks);
        if marks == before {
            return Ok(());
        }
        write_own(home, &path(home), &marks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_given_holds_over_a_later_save_and_goes_with_the_session() {
        let home = std::env::temp_dir().join(format!("glut-marks-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let mut session = Session::new(&home, "p", "m");
        session.title = "first line".into();
        session.conversation = vec![glut::Message::user("first line")];
        session.save(&home).unwrap();
        let id = session.id.clone();
        Marks::rename(&home, &id, " My\nname ").unwrap();
        Marks::pin(&home, &id, true).unwrap();
        assert!(Marks::rename(&home, &id, " \n ").is_err());
        // A window that opened it before saves it under its old title.
        session.save(&home).unwrap();
        assert_eq!(Session::load(&home, &id).unwrap().title, "My name");
        assert_eq!(Session::list(&home, &home)[0].title, "My name");
        assert_eq!(Session::heads(&home)[0].title.as_deref(), Some("My name"));
        assert!(Marks::load(&home).is_pinned(&id));
        Session::delete(&home, &id, &[]).unwrap();
        assert_eq!(Marks::load(&home), Marks::default());
        // A file Glut did not write stays as it is.
        std::fs::write(path(&home), "odd").unwrap();
        assert!(Marks::pin(&home, &id, true).is_err());
        assert_eq!(std::fs::read_to_string(path(&home)).unwrap(), "odd");
        let _ = std::fs::remove_dir_all(&home);
    }
}
