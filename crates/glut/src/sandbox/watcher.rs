//! The watch while a command runs (T59, the owner's choice of 2026-11-01): the sandboxes of Linux and Windows cannot
//! refuse a name that is not there yet, so what a command makes that Seatbelt would refuse — a `.git/commondir`, a
//! `.cargo/config.toml`, a new `.git` — exists until it is moved away. Moved only after the command, it could be run
//! meanwhile by a tool of the owner's (an editor's git, rust-analyzer, a prompt's `git status`). So the system tells
//! what is made in the folders the search went through, and such a name goes to the quarantine the moment it appears.
//! It narrows the window to the time a move takes; it does not close it. The search after the command
//! ([`super::scan::Watch::settle`]) still checks everything.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::scan::Rules;

#[cfg(target_os = "linux")]
#[path = "watcher/linux.rs"]
mod system;
#[cfg(windows)]
#[path = "watcher/windows.rs"]
mod system;

pub use system::Watcher;

/// The most folders a new one brings along that the watch follows at once: a command that makes a deep tree in one
/// go is still checked whole after it.
const MOST_NEW_FOLDERS: usize = 10_000;

/// The most notes one watch keeps; past it, a count.
const MOST_NOTES: usize = 50;

/// What became of a new name.
enum Answer {
    /// No rule refuses it.
    Allowed,
    /// It was there before the command, and only moved with a folder.
    Known,
    /// It was refused, and is gone again.
    Gone,
    /// It is refused and still there.
    Stuck(std::io::Error),
}

/// What a watch moves away, and what it says of it.
#[derive(Default)]
struct Refusals {
    rules: Rules,
    quarantine: PathBuf,
    moved: usize,
    notes: Vec<String>,
    /// Notes past [`MOST_NOTES`], counted.
    untold: usize,
}

impl Refusals {
    fn new(rules: Rules, quarantine: PathBuf) -> Self {
        Refusals {
            rules,
            quarantine,
            ..Refusals::default()
        }
    }

    /// Moves `name`, new in `folder`, away if the rules refuse it.
    fn answer(&mut self, folder: &Path, name: &OsStr) -> Answer {
        if !self.rules.refuses(folder, &name.to_string_lossy()) {
            return Answer::Allowed;
        }
        let path = folder.join(name);
        if self.rules.knows(&path) {
            return Answer::Known;
        }
        self.moved += 1;
        // A folder of its own for each: the same name made again is another thing to keep.
        let held = self.quarantine.join(self.moved.to_string());
        match super::scan::move_away(&path, &held, self.moved) {
            // Moved already by the listing of its new folder, or gone with a folder renamed meanwhile.
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Answer::Stuck(err),
            Ok(to) => self.tell(format!(
                "[refused by the sandbox: the command made {}, which no command may; Glut moved it to {} at once]\n",
                path.display(),
                to.display()
            )),
        }
        Answer::Gone
    }

    /// [`Refusals::answer`] for a name at its full path.
    #[cfg(windows)]
    fn answer_at(&mut self, path: &Path) -> Answer {
        match (path.parent(), path.file_name()) {
            (Some(folder), Some(name)) => self.answer(folder, name),
            _ => Answer::Allowed,
        }
    }

    /// Says that the command was ended, since it kept `path` where it was.
    #[cfg(windows)]
    fn tell_ended(&mut self, path: &Path) {
        self.tell(format!(
            "[refused by the sandbox: the command made {}, which no command may, and held it open so that it could not \
             be moved away; Glut ended the command]\n",
            path.display()
        ));
    }

    /// Says that `path` could not be moved away.
    fn tell_stuck(&mut self, path: &Path, err: &std::io::Error) {
        self.tell(format!(
            "[refused by the sandbox: the command made {}, which no command may; Glut could not move it away at once \
             ({err}) — the check after the command tries again]\n",
            path.display()
        ));
    }

    fn tell(&mut self, note: String) {
        if self.notes.len() < MOST_NOTES {
            self.notes.push(note);
        } else {
            self.untold += 1;
        }
    }

    /// All that is to be said, `blind` the folders that could not be followed and `why`, `dropped` whether the system
    /// could not tell all that was made.
    fn told(mut self, blind: usize, why: Option<String>, dropped: bool) -> Vec<String> {
        if self.untold > 0 {
            self.notes
                .push(format!("[and {} more such moves]\n", self.untold));
        }
        if blind > 0 || dropped {
            self.notes.push(format!(
                "[the watch could not follow every folder while the command ran ({blind} not followed{}{}): the check \
                 after it covered them]\n",
                why.map(|why| format!(": {why}")).unwrap_or_default(),
                if dropped { ", events dropped" } else { "" }
            ));
        }
        self.notes
    }
}
