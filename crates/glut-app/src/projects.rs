//! The projects (T44): the git repositories and folders Glut was started in, as the sessions kept for them say —
//! each with when it was last worked in and the panes kept for it. A repository is one project with its subfolders and
//! its worktrees (glut-gui S1); a folder without git is its own. `/projects` lists them, the welcome shows the
//! newest; one picked is opened as `glut -c` there would (Glut starts anew in its folder, the TUI's `screen`).
//!
//! The owner's picks — the ones pinned to the top, the ones hidden — are `~/.glut/projects.json`, written by Glut
//! alone. Glut's own worktrees are never a project: their panes belong to the folder they were split from, whose
//! layout keeps them.

use std::collections::HashMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use axiomata_projects::project_of;
use chrono::{DateTime, Local, TimeZone, Utc};
use serde::{Deserialize, Serialize};

use crate::branch;
use crate::store::{Head, Session};
use glut::paths::Real as _;

/// The owner's picks, below `~/.glut`.
const FILE: &str = "projects.json";
/// A picks file larger than this is none.
const MAX_BYTES: u64 = 256 * 1024;
/// The most folders pinned or hidden: more is no file Glut wrote.
const MOST_PICKS: usize = 1_000;
/// Where Glut puts its worktrees, below the owner's home (as `crate::worktree` does).
const WORKTREES: &str = ".glut/worktrees";
/// How many projects the welcome shows.
pub const WELCOMED: usize = 5;

/// A folder Glut worked in.
#[derive(Debug, Clone, PartialEq)]
pub struct Project {
    pub folder: PathBuf,
    /// When a session of it was last saved; `None` for a pinned folder no session was kept for yet.
    pub last: Option<DateTime<Utc>>,
    /// How many sessions are kept for it.
    pub sessions: usize,
    /// The panes kept for its next start ("2 panes, 1 agent"), if any.
    pub layout: Option<String>,
    pub pinned: bool,
    /// Its folder is no longer there: its sessions can be read, none goes on.
    pub gone: bool,
}

impl Project {
    /// Its name: the folder's own.
    pub fn name(&self) -> String {
        self.folder.file_name().map_or_else(
            || self.folder.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        )
    }
}

/// The owner's picks: folders pinned to the top, and folders hidden — each hidden one until a session of it is saved
/// after it was hidden.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Picks {
    #[serde(default)]
    pub pinned: Vec<PathBuf>,
    #[serde(default)]
    pub hidden: Vec<Hidden>,
}

/// A folder hidden from the list, and when.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hidden {
    pub folder: PathBuf,
    pub at: DateTime<Utc>,
}

fn path(home: &Path) -> PathBuf {
    home.join(glut::providers::DIR).join(FILE)
}

impl Picks {
    /// The owner's picks; none where the file is missing or not what Glut writes.
    pub fn load(home: &Path) -> Picks {
        Picks::read(home).unwrap_or_default()
    }

    /// The owner's picks, none where there is no file yet. A folder picked before projects were repositories stands for
    /// the project it belongs to.
    ///
    /// # Errors
    ///
    /// A message when there is a file but not one Glut wrote: no plain file, too large, read through a link, or not
    /// its shape — a change of the picks must not write over it.
    pub fn read(home: &Path) -> Result<Picks, String> {
        let mut picks: Picks = read_own(&path(home), MAX_BYTES, |picks: &Picks| {
            picks.pinned.len() <= MOST_PICKS && picks.hidden.len() <= MOST_PICKS
        })?;
        let mut pinned: Vec<PathBuf> = Vec::new();
        for folder in picks.pinned {
            let project = of(&folder, home).project;
            if !pinned.contains(&project) {
                pinned.push(project);
            }
        }
        picks.pinned = pinned;
        Ok(picks)
    }

    /// Writes the picks: into a new file of the owner's alone, moved over the old one.
    ///
    /// # Errors
    ///
    /// A message when the file cannot be written.
    pub fn save(&self, home: &Path) -> Result<(), String> {
        write_own(home, &path(home), self)
    }

    /// `folder` pinned to the top, or no longer; returns whether it is pinned now. A hidden folder pinned shows again.
    pub fn toggle_pin(&mut self, folder: &Path) -> bool {
        if let Some(at) = self.pinned.iter().position(|pinned| pinned == folder) {
            self.pinned.remove(at);
            return false;
        }
        self.hidden.retain(|hidden| hidden.folder != folder);
        self.pinned.push(folder.to_path_buf());
        true
    }

    /// `folder` hidden from the list from `now` on — unpinned with it.
    pub fn hide(&mut self, folder: &Path, now: DateTime<Utc>) {
        self.pinned.retain(|pinned| pinned != folder);
        self.hidden.retain(|hidden| hidden.folder != folder);
        self.hidden.push(Hidden {
            folder: folder.to_path_buf(),
            at: now,
        });
    }

    /// `folder` shown again: a hiding undone.
    pub fn show(&mut self, folder: &Path) {
        self.hidden.retain(|hidden| hidden.folder != folder);
    }
}

/// What the owner picked, as the file `file` of Glut's own keeps it: the default where there is none yet.
///
/// # Errors
///
/// A message when there is a file but not one Glut wrote: no plain file, too large, read through a link, not its
/// shape, or not `fits` — a change must not write over it.
pub(crate) fn read_own<T: Default + serde::de::DeserializeOwned>(
    file: &Path,
    most: u64,
    fits: impl Fn(&T) -> bool,
) -> Result<T, String> {
    let odd = || tr!(not_glut_file, path = file.display());
    match std::fs::symlink_metadata(file) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        // A plain file only: a FIFO would hold the list up on its opening.
        Ok(meta) if meta.is_file() && meta.len() <= most => {}
        _ => return Err(odd()),
    }
    let mut text = String::new();
    glut::providers::open_no_follow(file)
        .and_then(|opened| opened.take(most).read_to_string(&mut text))
        .map_err(|_| odd())?;
    serde_json::from_str::<T>(&text)
        .ok()
        .filter(fits)
        .ok_or_else(odd)
}

/// Writes `what` as the file `file` of Glut's own, in `~/.glut`: a new file of the owner's alone, moved over the old.
///
/// # Errors
///
/// A message when the file cannot be written.
pub(crate) fn write_own<T: Serialize>(home: &Path, file: &Path, what: &T) -> Result<(), String> {
    let dir = home.join(glut::providers::DIR);
    glut::providers::make_private_dir(&dir).map_err(|err| format!("{}: {err}", dir.display()))?;
    let text = serde_json::to_string_pretty(what).map_err(|err| err.to_string())?;
    glut::providers::write_replacing(&dir, file, text.as_bytes(), 0o600)
        .map_err(|err| format!("{}: {err}", file.display()))
}

/// The project a folder belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Belongs {
    /// The project's main folder.
    pub project: PathBuf,
    /// The branch, where the folder lies in a worktree of the project's.
    pub branch: Option<String>,
}

/// The project `folder` belongs to: its git repository's main folder, or itself where there is none — nor one worth
/// the name: an owner who keeps the home folder in git has not made everything below it one project.
///
/// Asked as a session is first kept, which then holds the answer: its project stays when its folder goes.
pub fn of(folder: &Path, home: &Path) -> Belongs {
    match project_of(folder, home) {
        Some(project) => Belongs {
            branch: branch::of_worktree(folder, project.folder()),
            project: project.folder().to_path_buf(),
        },
        None => Belongs {
            project: folder.to_path_buf(),
            branch: None,
        },
    }
}

/// The projects of many sessions: each folder is looked at once.
#[derive(Debug)]
pub(crate) struct Belonging<'a> {
    home: &'a Path,
    /// Whether each folder is still there.
    there: HashMap<PathBuf, bool>,
    /// The projects of the folders whose sessions hold none.
    found: HashMap<PathBuf, Belongs>,
}

impl<'a> Belonging<'a> {
    pub(crate) fn new(home: &'a Path) -> Self {
        Self {
            home,
            there: HashMap::new(),
            found: HashMap::new(),
        }
    }

    /// The project of the session `head`, and whether its folder is still there. The project it was kept with stands;
    /// only a session from before Glut kept one is asked by its folder.
    pub(crate) fn of(&mut self, head: &Head) -> (Belongs, bool) {
        let there = *self
            .there
            .entry(head.cwd.clone())
            .or_insert_with(|| head.cwd.is_dir());
        let belongs = match &head.project {
            Some(project) => Belongs {
                project: project.clone(),
                branch: head.branch.clone(),
            },
            None => self
                .found
                .entry(head.cwd.clone())
                .or_insert_with(|| of(&head.cwd, self.home))
                .clone(),
        };
        (belongs, there)
    }
}

/// Whether `folder` is one of Glut's own worktrees, below the owner's `home`.
fn is_worktree(home: &Path, folder: &Path) -> bool {
    folder.starts_with(home.join(WORKTREES))
}

/// The projects sessions were kept for that still are folders — none the owner hid since its last session, and no copy
/// Glut made for an arena or a helper — and the pinned ones; pinned first, then the newest.
pub fn list(home: &Path) -> Vec<Project> {
    let mut projects = listed(home);
    projects.retain(|project| !project.gone);
    projects
}

/// [`list`], and the projects whose folder is gone among them, marked: the window shows them, their sessions to read.
pub fn listed(home: &Path) -> Vec<Project> {
    let picks = Picks::load(home);
    let mut projects: Vec<Project> = Vec::new();
    let mut belonging = Belonging::new(home);
    for head in Session::heads(home) {
        let (Belongs { project, .. }, _) = belonging.of(&head);
        match projects.iter_mut().find(|known| known.folder == project) {
            Some(project) => {
                project.sessions += 1;
                project.last = project.last.max(Some(head.updated));
            }
            None => projects.push(Project {
                folder: project,
                last: Some(head.updated),
                sessions: 1,
                layout: None,
                pinned: false,
                gone: false,
            }),
        }
    }
    for pinned in &picks.pinned {
        if !projects.iter().any(|project| &project.folder == pinned) {
            projects.push(Project {
                folder: pinned.clone(),
                last: None,
                sessions: 0,
                layout: None,
                pinned: true,
                gone: false,
            });
        }
    }
    // Folders as Glut writes them — whole paths: a start there names the folder by it.
    projects.retain(|project| {
        project.folder.is_absolute()
            && !is_worktree(home, &project.folder)
            && !picks.hidden.iter().any(|hidden| {
                hidden.folder == project.folder && project.last.is_none_or(|last| last <= hidden.at)
            })
    });
    for project in &mut projects {
        project.gone = !project.folder.is_dir();
        project.pinned = picks.pinned.contains(&project.folder);
        project.layout = crate::layout::load(home, &project.folder).map(|layout| layout.summary());
    }
    projects.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.last.cmp(&a.last)));
    projects
}

/// The folder `typed` names, as `/projects <path>` opens it: `~` the owner's `home`, a relative path from `cwd`. It
/// must be a folder, and none of Glut's own worktrees.
///
/// # Errors
///
/// A message naming what `typed` is instead.
pub fn folder_of(typed: &str, home: &Path, cwd: &Path) -> Result<PathBuf, String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Err(tr!(projects_no_folder).into());
    }
    let named = match glut::paths::slashed(typed).strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            home.join(rest.trim_start_matches('/'))
        }
        _ => cwd.join(typed),
    };
    let shown = crate::text::clean(typed);
    let folder = named
        .opened()
        .map_err(|_| tr!(no_such_folder, folder = shown))?;
    if !folder.is_dir() {
        return Err(tr!(not_a_folder, folder = shown));
    }
    if is_worktree(home, &folder) {
        return Err(tr!(is_glut_worktree, folder = shown));
    }
    Ok(folder)
}

/// `folder` as the list writes it: the owner's home as `~`.
pub fn shown_path(folder: &Path, home: &Path) -> String {
    glut::paths::short(folder, Some(home))
}

/// How long ago `then` was, in a few words: the last day in hours, before that by the days of the owner's calendar.
pub fn ago(then: DateTime<Utc>, now: DateTime<Utc>) -> String {
    ago_in(then, now, &Local)
}

/// [`ago`] by the days of `zone`.
fn ago_in(then: DateTime<Utc>, now: DateTime<Utc>, zone: &impl TimeZone) -> String {
    let minutes = (now - then).num_minutes().max(0);
    match minutes {
        0 => return tr!(just_now).into(),
        1..=59 => return tr!(minutes_ago, n = minutes),
        60..=1439 => return tr!(hours_ago, n = minutes / 60),
        _ => {}
    }
    // The lists put a session under the day it was: what lies under this week was not "yesterday", also where fewer
    // than two days went by since.
    let day = |at: DateTime<Utc>| at.with_timezone(zone).date_naive();
    match (day(now) - day(then)).num_days() {
        ..=1 => tr!(yesterday).into(),
        days => crate::texts::t().days_ago.of(days.unsigned_abs()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(name: &str) -> PathBuf {
        let home =
            std::env::temp_dir().join(format!("glut-projects-{name}-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        home.real().unwrap()
    }

    /// A session of `cwd` saved `minutes_ago` (negative: later than now), written as `save` writes it.
    fn kept(home: &Path, cwd: &Path, minutes_ago: i64) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let mut session = Session::new(cwd, "p", "m");
        session.id = format!("t{}", NEXT.fetch_add(1, Ordering::Relaxed));
        session.updated = Utc::now() - chrono::Duration::minutes(minutes_ago);
        let dir = home.join(".glut/sessions");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("{}.json", session.id)),
            serde_json::to_string(&session).unwrap(),
        )
        .unwrap();
    }

    /// A git repository in `folder`, as far as its files tell.
    fn repository(folder: &Path) {
        for part in ["objects", "refs"] {
            std::fs::create_dir_all(folder.join(".git").join(part)).unwrap();
        }
        std::fs::write(folder.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    }

    #[test]
    fn a_worktree_is_its_repositorys_project_on_its_branch() {
        let home = home("worktree");
        let (main, tree) = (home.join("main"), home.join("tree"));
        let record = main.join(".git/worktrees/tree");
        repository(&main);
        for folder in [&record, &tree.join("src")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let link = format!("gitdir: {}\n", record.display());
        std::fs::write(tree.join(".git"), link).unwrap();
        std::fs::write(record.join("commondir"), "../..\n").unwrap();
        std::fs::write(
            record.join("gitdir"),
            format!("{}\n", tree.join(".git").display()),
        )
        .unwrap();
        std::fs::write(record.join("HEAD"), "ref: refs/heads/feature\n").unwrap();
        let of_main = |branch: Option<&str>| Belongs {
            project: main.clone(),
            branch: branch.map(str::to_owned),
        };
        assert_eq!(of(&main, &home), of_main(None));
        assert_eq!(of(&tree.join("src"), &home), of_main(Some("feature")));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_session_keeps_the_project_it_was_made_in() {
        let home = home("kept");
        let (research, copy) = (home.join("dev/research"), home.join("copy"));
        std::fs::create_dir_all(&research).unwrap();
        repository(&copy);
        let save = |cwd: &Path, project: Option<&Path>| {
            let mut session = Session::new(cwd, "p", "m");
            session.project = project.map(Path::to_path_buf);
            session.conversation = vec![glut::Message::user("hello")];
            session.save(&home).unwrap();
            session
        };
        // A folder without git is a project of its own — the home folder's git is not its, nor that one's branch —, and
        // stays it with a repository made around it later.
        repository(&home);
        let mut session = save(&research, None);
        assert_eq!(session.project.as_ref(), Some(&research));
        assert_eq!(session.branch, None);
        repository(&home.join("dev"));
        assert_eq!(of(&research, &home).project, home.join("dev"));
        session.save(&home).unwrap();
        assert_eq!(session.project.as_ref(), Some(&research));
        assert_eq!(session.copy().project, session.project);
        // A helper's copy is a repository of its own; its session is the project's it was given, the copy gone too.
        save(&copy, Some(&research));
        std::fs::remove_dir_all(&copy).unwrap();
        let listed: Vec<_> = list(&home)
            .into_iter()
            .map(|project| (project.folder, project.sessions))
            .collect();
        assert_eq!(listed, [(research, 2)]);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_folders_of_the_sessions_newest_first_pinned_on_top_hidden_until_worked_in_again() {
        let home = home("list");
        let (a, b, gone) = (home.join("a"), home.join("b"), home.join("gone"));
        let tree = home.join(WORKTREES).join("a-glut-pane-2");
        for folder in [&a, &b, &tree] {
            std::fs::create_dir_all(folder).unwrap();
        }
        kept(&home, &a, 60);
        kept(&home, &a, 5);
        kept(&home, &b, 30);
        kept(&home, &gone, 1);
        kept(&home, &tree, 1);
        let listed = list(&home);
        let names: Vec<String> = listed.iter().map(Project::name).collect();
        // Newest first; a folder that is gone and a worktree of Glut's are no project.
        assert_eq!(names, ["a", "b"]);
        assert_eq!(listed[0].sessions, 2);
        // The window lists the gone one too, marked: its sessions can be read.
        let marked: Vec<(String, bool)> = super::listed(&home)
            .iter()
            .map(|project| (project.name(), project.gone))
            .collect();
        assert_eq!(
            marked,
            [
                ("gone".into(), true),
                ("a".into(), false),
                ("b".into(), false)
            ]
        );
        let mut picks = Picks::default();
        assert!(picks.toggle_pin(&b));
        picks.save(&home).unwrap();
        assert_eq!(list(&home)[0].name(), "b");
        assert!(list(&home)[0].pinned);
        // Hidden — and unpinned — until a session of it is saved after.
        picks.hide(&b, Utc::now());
        picks.save(&home).unwrap();
        assert_eq!(Picks::load(&home).pinned, Vec::<PathBuf>::new());
        assert_eq!(list(&home).len(), 1);
        kept(&home, &b, -1);
        assert_eq!(list(&home).len(), 2);
        // A file Glut did not write is left as it is: no change of the picks writes over it.
        std::fs::write(home.join(".glut").join(FILE), "not json").unwrap();
        assert!(Picks::read(&home).unwrap_err().contains("left as it is"));
        assert_eq!(Picks::load(&home), Picks::default());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_repositorys_subfolders_are_one_project_and_a_home_in_git_is_none() {
        let home = home("repo");
        let repo = home.join("dev/repo");
        let (inner, plain) = (repo.join("src"), home.join("plain"));
        for folder in [&inner, &plain] {
            std::fs::create_dir_all(folder).unwrap();
        }
        repository(&repo);
        repository(&home);
        kept(&home, &repo, 5);
        kept(&home, &inner, 3);
        kept(&home, &plain, 9);
        let listed = list(&home);
        let found: Vec<_> = listed
            .iter()
            .map(|project| (project.folder.clone(), project.sessions))
            .collect();
        assert_eq!(found, [(repo.clone(), 2), (plain.clone(), 1)]);
        // A subfolder pinned before is its project's pin, and is taken off with it.
        let mut picks = Picks::default();
        picks.toggle_pin(&inner);
        picks.save(&home).unwrap();
        let mut picks = Picks::load(&home);
        assert!(list(&home)[0].pinned);
        assert!(!picks.toggle_pin(&repo));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_typed_folder_is_a_folder_and_no_worktree() {
        let home = home("typed");
        let project = home.join("Development").join("Glut");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(home.join("Documents")).unwrap();
        std::fs::create_dir_all(home.join(WORKTREES).join("x")).unwrap();
        std::fs::write(home.join("file.txt"), "").unwrap();
        assert_eq!(
            folder_of("~/Development/Glut", &home, &home),
            Ok(project.clone())
        );
        assert_eq!(
            folder_of("Glut", &home.join("Development"), &home.join("Development")),
            Ok(project)
        );
        assert!(
            folder_of("~/nowhere", &home, &home)
                .unwrap_err()
                .contains("no such folder")
        );
        assert!(
            folder_of("~/file.txt", &home, &home)
                .unwrap_err()
                .contains("not a folder")
        );
        assert!(
            folder_of("~/.glut/worktrees/x", &home, &home)
                .unwrap_err()
                .contains("worktrees")
        );
        assert_eq!(shown_path(&home.join("a/b"), &home), "~/a/b");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn how_long_ago_in_a_few_words() {
        let now = Utc::now();
        assert_eq!(ago(now, now), "just now");
        assert_eq!(ago(now - chrono::Duration::minutes(5), now), "5 min ago");
        assert_eq!(ago(now - chrono::Duration::hours(3), now), "3 h ago");
        assert_eq!(ago(now - chrono::Duration::days(4), now), "4 days ago");
        // By the calendar of the one who reads it: 30 hours reach back over one midnight or over two.
        let zone = chrono::FixedOffset::east_opt(2 * 60 * 60).expect("a zone");
        let at = |hour| {
            let local = zone.with_ymd_and_hms(2026, 12, 27, hour, 0, 0).unwrap();
            local.with_timezone(&Utc)
        };
        let hours_before = |hour, hours| {
            let now = at(hour);
            ago_in(now - chrono::Duration::hours(hours), now, &zone)
        };
        assert_eq!(hours_before(20, 30), "yesterday");
        assert_eq!(hours_before(3, 30), "2 days ago");
        assert_eq!(hours_before(1, 24), "yesterday");
        assert_eq!(hours_before(3, 23), "23 h ago");
    }
}
