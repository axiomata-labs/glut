//! Sessions whose folder moved (glut-gui S11): a session names the folder it worked in, so a project moved elsewhere
//! leaves its sessions behind at a place that is no more — off every list, and gone for good once their time is up.
//! [`lost`] finds them, [`take_over`] brings them to where the project lies now, [`put_back`] undoes that.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{DateTime, Utc};

use crate::held::{By, Held};
use crate::projects::{self, Belonging, Picks, Project};
use crate::store::{self, Head, Session};

/// Where the system keeps what is not meant to stay: a folder gone there has moved nowhere.
const FLEETING: [&str; 5] = [
    "/tmp",
    "/private/tmp",
    "/var/tmp",
    "/var/folders",
    "/private/var/folders",
];

/// Where the system mounts the disks it is given: a folder there is gone while its disk is away, not moved.
const VOLUMES: &str = "/Volumes";

/// A move under way in this program: a second click meanwhile would find the sessions still held, and say they are open.
static MOVING: AtomicBool = AtomicBool::new(false);

/// A folder that is gone, with the sessions that worked in it or below it.
#[derive(Debug, Clone, PartialEq)]
pub struct Lost {
    pub folder: PathBuf,
    pub sessions: usize,
    pub last: DateTime<Utc>,
    /// Where it seems to lie now: the one repository of its name near the projects known, or one level up from where it was.
    pub offered: Option<PathBuf>,
}

/// How one session stood before it was brought elsewhere, and where it was brought.
#[derive(Debug, Clone, PartialEq)]
pub struct Before {
    id: String,
    cwd: PathBuf,
    project: Option<PathBuf>,
    branch: Option<String>,
    now: PathBuf,
}

/// What [`take_over`] did.
#[derive(Debug, Default, PartialEq)]
pub struct Moved {
    /// The sessions brought over, as they stood before.
    pub before: Vec<Before>,
    /// How many stayed, open somewhere.
    pub open: usize,
    /// Why another stayed, where one could not be read or written.
    pub failed: Option<String>,
}

/// The folders sessions were kept for that are gone, the last worked in first; `known` are the projects that are there.
/// Neither Glut's own copies for arenas and helpers nor a folder the system keeps for a while is one that moved, nor one
/// on a disk that is away; the owner may hide one, as a project, until a session of it is saved again.
pub fn lost(home: &Path, known: &[Project]) -> Vec<Lost> {
    let mut lost: Vec<Lost> = Vec::new();
    for (folder, head) in strays(home) {
        match lost.iter_mut().find(|lost| lost.folder == folder) {
            Some(lost) => {
                lost.sessions += 1;
                lost.last = lost.last.max(head.updated);
            }
            None => lost.push(Lost {
                offered: offered(&folder, known),
                folder,
                sessions: 1,
                last: head.updated,
            }),
        }
    }
    let picks = Picks::load(home);
    lost.retain(|lost| !picks.hides(&lost.folder, lost.last));
    lost.sort_by_key(|lost| std::cmp::Reverse(lost.last));
    lost
}

/// The lost folders that bear the name of `project`: likely where it lay before.
pub fn of_name(home: &Path, project: &Path) -> Vec<Lost> {
    let mut lost = lost(home, &[]);
    lost.retain(|lost| lost.folder.file_name() == project.file_name());
    lost
}

/// Brings the sessions of the gone folder `from` to `to`, each into the subfolder it worked in where `to` has that.
/// One that is open somewhere stays: its next save would undo it. One move at a time: another asked meanwhile does
/// nothing.
///
/// # Errors
///
/// A message when `to` is no folder Glut works in.
pub fn take_over(home: &Path, from: &Path, to: &Path) -> Result<Moved, String> {
    struct Moving;
    impl Drop for Moving {
        fn drop(&mut self) {
            MOVING.store(false, Ordering::SeqCst);
        }
    }
    let to = glut::folders::check_working(to, home, &[])?;
    if MOVING.swap(true, Ordering::SeqCst) {
        return Ok(Moved::default());
    }
    let _moving = Moving;
    let mut moved = Moved::default();
    for (_, head) in strays(home)
        .into_iter()
        .filter(|(folder, _)| folder == from)
    {
        let Some(id) = head.id.filter(|id| store::is_id(id)) else {
            continue;
        };
        let Ok(_held) = Held::take(home, &id, By::Terminal) else {
            moved.open += 1;
            continue;
        };
        let Ok(mut session) = Session::unnamed(home, &id) else {
            continue;
        };
        // Opened and saved somewhere since it was found: it worked in a folder that is there.
        if session.cwd.is_dir() {
            continue;
        }
        let kept = {
            let now = below(home, &to, session.cwd.strip_prefix(from).ok());
            let before = Before {
                id: id.clone(),
                cwd: std::mem::replace(&mut session.cwd, now.clone()),
                project: session.project.take(),
                branch: session.branch.take(),
                now,
            };
            session.write(home).map(|()| before)
        };
        match kept {
            Ok(before) => moved.before.push(before),
            Err(reason) => moved.failed = Some(reason),
        }
    }
    Ok(moved)
}

/// Puts the sessions of a [`take_over`] back where they stood — but one brought elsewhere since.
///
/// # Errors
///
/// A message when some stayed, as they are open or could not be written.
pub fn put_back(home: &Path, before: &[Before]) -> Result<(), String> {
    let mut stayed = None;
    for was in before {
        let Ok(_held) = Held::take(home, &was.id, By::Terminal) else {
            stayed = Some(tr!(session_open_elsewhere).to_owned());
            continue;
        };
        let back = Session::unnamed(home, &was.id).and_then(|mut session| {
            if session.cwd != was.now {
                return Ok(());
            }
            session.cwd.clone_from(&was.cwd);
            session.project.clone_from(&was.project);
            session.branch.clone_from(&was.branch);
            session.write(home)
        });
        if let Err(reason) = back {
            stayed = Some(reason);
        }
    }
    stayed.map_or(Ok(()), Err)
}

/// The sessions whose project is gone, each with the gone folder it counts to: the topmost one that sessions worked in,
/// so a project's subfolders move with it.
fn strays(home: &Path) -> Vec<(PathBuf, Head)> {
    let mut belonging = Belonging::new(home);
    let mut strays: Vec<(PathBuf, Head)> = Session::heads(home)
        .into_iter()
        .filter_map(|head| {
            let (belongs, there) = belonging.of(&head);
            let folder = belongs.project;
            let moved = !there
                && folder.is_absolute()
                && !projects::is_worktree(home, &folder)
                && !fleeting(home, &folder)
                && !away(&folder)
                && !folder.is_dir();
            moved.then_some((folder, head))
        })
        .collect();
    let folders: BTreeSet<PathBuf> = strays.iter().map(|(folder, _)| folder.clone()).collect();
    for (folder, _) in &mut strays {
        // From the root down, so the first one found is the topmost.
        if let Some(top) = folders.iter().find(|top| folder.starts_with(top)) {
            folder.clone_from(top);
        }
    }
    strays
}

/// Whether `folder` lies on a disk that is not mounted now.
fn away(folder: &Path) -> bool {
    let mut parts = folder.components();
    let on_volume = parts.next() == Some(Component::RootDir)
        && parts.next() == Some(Component::Normal(VOLUMES[1..].as_ref()));
    on_volume
        && parts
            .next()
            .is_some_and(|disk| !Path::new(VOLUMES).join(disk).exists())
}

fn fleeting(home: &Path, folder: &Path) -> bool {
    FLEETING
        .iter()
        .any(|place| folder.starts_with(place) && !home.starts_with(place))
}

/// Where the gone `folder` seems to lie now: only what can be but one place is offered, and only a repository's main
/// folder — a worktree, or the folder that holds a project's worktrees, often bears its name.
fn offered(folder: &Path, known: &[Project]) -> Option<PathBuf> {
    let name = folder.file_name()?;
    let near = known
        .iter()
        .filter_map(|project| Some(project.folder.parent()?.join(name)));
    // `~/Documents/Development/x` moved to `~/Development/x`.
    let parts: Vec<Component> = folder.components().collect();
    let up = (1..parts.len().saturating_sub(1)).map(|left_out| {
        let kept = parts.iter().enumerate().filter(|(at, _)| *at != left_out);
        kept.map(|(_, part)| part).collect::<PathBuf>()
    });
    let mut found: BTreeSet<PathBuf> = near
        .chain(up)
        .filter(|place| place.join(".git").is_dir())
        .filter_map(|place| place.canonicalize().ok())
        .collect();
    let first = found.pop_first()?;
    found.is_empty().then_some(first)
}

/// The folder `inner` below `to`, or `to` itself where there is none or it would be a project of its own (a subfolder
/// of a folder without git): what a file names never leads out of `to`.
fn below(home: &Path, to: &Path, inner: Option<&Path>) -> PathBuf {
    let project = projects::of(to, home).project;
    inner
        .and_then(|inner| to.join(inner).canonicalize().ok())
        .filter(|place| place.is_dir() && place.starts_with(to))
        .filter(|place| projects::of(place, home).project == project)
        .unwrap_or_else(|| to.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("glut-moved-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        home.canonicalize().unwrap()
    }

    fn kept(home: &Path, cwd: &Path, title: &str) -> Session {
        std::fs::create_dir_all(cwd).unwrap();
        let mut session = Session::new(cwd, "p", "m");
        session.title = title.into();
        session.conversation = vec![glut::Message::user(title)];
        session.save(home).unwrap();
        session
    }

    #[test]
    fn a_moved_projects_sessions_come_over_with_their_subfolders_and_go_back() {
        let home = home("over");
        let old = home.join("Documents/Development/app");
        std::fs::create_dir_all(old.join(".git")).unwrap();
        let top = kept(&home, &old, "top");
        let inner = kept(&home, &old.join("src"), "inner");
        let built = kept(&home, &old.join("target/release"), "built");
        let glut_copy = kept(&home, &home.join(".glut/worktrees/app-1"), "copy");
        let other = kept(&home, &home.join("other"), "other");
        std::fs::remove_dir_all(&glut_copy.cwd).unwrap();
        assert_eq!(lost(&home, &[]), [], "a copy of Glut's own has not moved");
        std::fs::remove_dir_all(old.join("target")).unwrap();
        let new = home.join("Development/app");
        std::fs::create_dir_all(new.parent().unwrap()).unwrap();
        std::fs::rename(&old, &new).unwrap();

        let found = lost(&home, &projects::list(&home));
        assert_eq!(found.len(), 1);
        assert_eq!((&found[0].folder, found[0].sessions), (&old, 3));
        assert_eq!(found[0].offered.as_ref(), Some(&new));
        assert_eq!(of_name(&home, &new).len(), 1);
        assert_eq!(of_name(&home, &other.cwd), []);

        let lock = Held::take(&home, &built.id, By::Terminal).unwrap();
        let moved = take_over(&home, &old, &new).unwrap();
        assert_eq!(
            (moved.before.len(), moved.open, &moved.failed),
            (2, 1, &None)
        );
        drop(lock);
        let rest = take_over(&home, &old, &new).unwrap();
        assert_eq!(rest.before.len(), 1);
        let cwd = |session: &Session| Session::load(&home, &session.id).unwrap().cwd;
        assert_eq!(cwd(&top), new);
        assert_eq!(cwd(&inner), new.join("src"));
        assert_eq!(cwd(&built), new, "its subfolder is not there");
        assert_eq!(cwd(&other), other.cwd);
        assert_eq!(lost(&home, &[]), []);
        let after = Session::load(&home, &top.id).unwrap();
        assert_eq!(
            after.updated, top.updated,
            "it stays where it stood in the list"
        );
        assert_eq!(crate::roster::of(&home, &new).len(), 3);

        put_back(&home, &moved.before).unwrap();
        put_back(&home, &rest.before).unwrap();
        assert_eq!(cwd(&inner), old.join("src"));
        assert_eq!(lost(&home, &[])[0].sessions, 3);
        // Hidden by the owner, until one of its sessions is saved again.
        let mut picks = Picks::default();
        picks.hide(&old, Utc::now());
        picks.save(&home).unwrap();
        assert_eq!(lost(&home, &[]), []);
        picks.show(&old);
        picks.save(&home).unwrap();
        assert_eq!(lost(&home, &[]).len(), 1);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn what_a_session_names_never_leads_out_of_the_new_folder() {
        let home = home("out");
        let (new, secret) = (home.join("new"), home.join("secret"));
        for folder in [&new, &secret] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::os::unix::fs::symlink(&secret, new.join("link")).unwrap();
        std::fs::create_dir_all(new.join("src")).unwrap();
        assert_eq!(below(&home, &new, Some(Path::new("../secret"))), new);
        assert_eq!(below(&home, &new, Some(Path::new("link"))), new);
        assert_eq!(below(&home, &new, None), new);
        // Without git, `src` would be a project of its own.
        assert_eq!(below(&home, &new, Some(Path::new("src"))), new);
        std::fs::create_dir(new.join(".git")).unwrap();
        assert_eq!(below(&home, &new, Some(Path::new("src"))), new.join("src"));
        assert!(away(Path::new("/Volumes/no-such-disk/app")));
        assert!(!away(Path::new("/Users/app")));
        assert!(take_over(&home, &home.join("old"), &home).is_err());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_place_is_offered_only_where_there_is_but_one() {
        let home = home("offer");
        let gone = home.join("a/b/app");
        assert_eq!(offered(&gone, &[]), None);
        std::fs::create_dir_all(home.join("a/app/.git")).unwrap();
        assert_eq!(offered(&gone, &[]), Some(home.join("a/app")));
        std::fs::create_dir_all(home.join("b/app")).unwrap();
        assert_eq!(offered(&gone, &[]), Some(home.join("a/app")));
        std::fs::create_dir_all(home.join("b/app/.git")).unwrap();
        assert_eq!(offered(&gone, &[]), None);
        let _ = std::fs::remove_dir_all(&home);
    }
}
