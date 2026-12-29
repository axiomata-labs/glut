//! The sessions' panel (glut-gui S2–S6, P1–P11), left of the conversation: a key for a new project, a search, and
//! every project as a row of Schimmer's shelf ([`tree`]) — the open one unfolded with its sessions ([`rows`]) in parts
//! of time that fold, the others by name and count, the ones whose folder is gone marked. It shows and marks them —
//! names, pins, deletions that can be undone —; opening a session or a project is the window's, which it asks
//! ([`Asked`]).

mod found;
mod rows;
mod runs;
mod tree;

pub use runs::{Ended, Runs, Shown, State};
pub use tree::reveal_text;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use chrono::{Local, Utc};
use glut::paths::Real as _;
use glut_app::held::{self, By};
use glut_app::marks::Marks;
use glut_app::projects::{self, Project};
use glut_app::roster::{self, Entry, Part};
use glut_app::store::Session;
use glut_app::worktree::Tree;
use glut_app::{text, tr, worktree};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::*;
use schimmer::parts::{Dialog, Key, Notice, NoticeTone, TextField, Toast, show_toast};
use schimmer::shell::Slab;

use crate::folds::Folds;
use crate::live::{ENDING_LOOK, ENDING_WAIT};
use crate::shelf;
use crate::texts::{Texts, fill, t};
use crate::window::Where;
use tree::Meant;

/// The room between the parts of its dialog, px.
const GAP: f32 = 10.;
/// How often a deletion looks whether its hint, which offers to undo, still stands.
const HINT_LOOK: Duration = Duration::from_secs(1);

/// What the panel asks of its window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// The session of this id opened, of this project — with the search for `find` in it, where its conversation was
    /// found by that.
    Open {
        id: String,
        project: PathBuf,
        find: Option<String>,
    },
    /// The session of this id, of this project, opened in sight of the window's own.
    There {
        id: String,
        project: PathBuf,
        way: Where,
    },
    /// A new session in this project.
    NewIn(PathBuf),
    /// A new session in a worktree of its own, of this project.
    NewTree(PathBuf),
    /// A new session in this worktree.
    NewHere(PathBuf),
    /// The worktree of this session: its work taken over into the project's folder, or — `false` — removed.
    Tree(String, bool),
    /// This project opened.
    Project(PathBuf),
    /// A new project, by the system's folder dialog.
    NewProject,
    /// What this session does called off.
    Stop(String),
    /// This running session ended.
    Close(String),
    /// The name of this session changed: a double click, where the window has no question of its own open.
    Rename(String),
    /// These sessions deleted: the window leaves the one it shows first, and keeps back what may not go.
    Delete(Vec<String>),
}

impl EventEmitter<Asked> for SessionsPanel {}

/// What the disk says, read off the window's thread.
struct Read {
    projects: Vec<Project>,
    entries: HashMap<PathBuf, Vec<Entry>>,
    marks: Marks,
    repos: HashSet<PathBuf>,
}

/// The panel.
pub struct SessionsPanel {
    home: PathBuf,
    /// The open project's main folder.
    project: Option<PathBuf>,
    /// Every project, pinned first, then by its newest session.
    projects: Vec<Project>,
    /// Every project's sessions, its newest first.
    entries: HashMap<PathBuf, Vec<Entry>>,
    /// The owner's marks as last read: the window's own session has some before it has a file.
    marks: Marks,
    runs: Runs,
    /// The branches of the running sessions that work in a worktree.
    branches: HashMap<String, Option<String>>,
    /// The projects that are git repositories: a session there can have a worktree of its own.
    repos: HashSet<PathBuf>,
    search: Entity<InputState>,
    finding: found::Finding,
    /// The sessions the search shows, in the list's order, and the one its arrows are on.
    walk: Vec<(PathBuf, String)>,
    lit: Option<String>,
    /// What the rows are that were drawn last, by their keys.
    meant: HashMap<SharedString, Meant>,
    /// The row that lies on a card: the window's own session, or its project where that is on no list yet.
    chosen: Option<SharedString>,
    /// The row clicked last, while a second click on it means it, too.
    picked: Option<SharedString>,
    /// The session being renamed, the field of its name, and why its last name was not kept.
    renaming: Option<String>,
    name: Entity<InputState>,
    failed: Option<String>,
    /// The parts folded, and the project open last.
    folds: Folds,
    /// The open project's sessions folded away by a click on its row.
    folded: bool,
    /// The other projects the owner unfolded, their sessions to be seen.
    peeked: HashSet<PathBuf>,
    /// A part's sessions the owner asked to delete, and how many they are in words: the question stands while set.
    asking: Option<(Vec<String>, String)>,
    /// Sessions deleted whose hint still offers to undo: off the list, their files there until the hint goes.
    going: HashSet<String>,
    /// The worktrees that go with some of them, each with the mark of what lay in it when the owner said so.
    trees: HashMap<String, (Tree, u64)>,
    /// Each deletion's wait for its hint, by its number; undone, it is dropped, and the sessions stay.
    hints: HashMap<u64, (Vec<String>, Task<()>)>,
    deletions: u64,
    /// The files the window still needs, which go with no session deleted: pictures over its field, waiting, in its
    /// conversation, and documents its sessions were given.
    held: Vec<PathBuf>,
    /// The lists being read; a newer reading replaces it.
    reading: Option<Task<()>>,
    _searching: Subscription,
    _naming: Subscription,
}

impl SessionsPanel {
    /// The field over the sessions.
    pub fn search(&self) -> &Entity<InputState> {
        &self.search
    }

    pub fn new(home: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t().sessions_search));
        let name = cx.new(|cx| InputState::new(window, cx));
        let mut panel = Self {
            folds: Folds::read(&home),
            home,
            project: None,
            projects: Vec::new(),
            entries: HashMap::new(),
            marks: Marks::default(),
            runs: Runs::default(),
            branches: HashMap::new(),
            repos: HashSet::new(),
            _searching: cx.observe(&search, |panel, _, cx| {
                panel.look(cx);
                cx.notify();
            }),
            _naming: cx.subscribe(&name, |panel, _, event: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    panel.take_name(cx);
                }
            }),
            search,
            finding: found::Finding::default(),
            walk: Vec::new(),
            lit: None,
            meant: HashMap::new(),
            chosen: None,
            picked: None,
            renaming: None,
            name,
            failed: None,
            folded: false,
            peeked: HashSet::new(),
            asking: None,
            going: HashSet::new(),
            trees: HashMap::new(),
            hints: HashMap::new(),
            deletions: 0,
            held: Vec::new(),
            reading: None,
        };
        panel.refresh(cx);
        panel
    }

    /// The project open last, where one was.
    pub fn last_project(&self) -> Option<PathBuf> {
        self.folds.last().map(Path::to_path_buf)
    }

    /// Unfolds `project` from now on — none where the window has no project open —, and keeps it as the one open last.
    pub fn of(&mut self, project: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.project != project {
            if let Some(open) = &project
                && let Err(reason) = self.folds.set_last(&self.home, open)
            {
                eprintln!("glut-gui: {reason}");
            }
            if let Some(open) = &project {
                self.peeked.remove(open);
            }
            self.project = project;
            self.folded = false;
            self.renaming = None;
        }
        self.refresh(cx);
    }

    /// Reads the lists anew, off the window's thread: another Glut may have changed them, and a gone folder on a disk
    /// that hangs would hold the window up.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let (home, open) = (self.home.clone(), self.project.clone());
        let read = cx.background_spawn(async move {
            let projects = projects::listed(&home);
            let folders = projects.iter().map(|project| &project.folder).chain(&open);
            let repos = folders.filter(|folder| {
                let git = folder.join(".git");
                git.look().is_some_and(|git| git.is_dir())
            });
            Read {
                repos: repos.cloned().collect(),
                projects,
                entries: roster::by_project(&home),
                marks: Marks::load(&home),
            }
        });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            this.update(cx, |panel, cx| {
                panel.projects = read.projects;
                panel.entries = read.entries;
                panel.marks = read.marks;
                panel.repos = read.repos;
                panel.look_anew(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    /// The window's sessions, as they stand now.
    pub fn show(&mut self, runs: Runs, held: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.held = held;
        if self.runs != runs {
            let mut before = std::mem::take(&mut self.branches);
            for one in runs.shown.iter().chain(&runs.behind) {
                let branch = before
                    .remove(&one.id)
                    .unwrap_or_else(|| projects::of(&one.cwd, &self.home).branch);
                self.branches.insert(one.id.clone(), branch);
            }
            let new_in_list = runs.shown.as_ref().is_some_and(|now| {
                !now.title.is_empty()
                    && self
                        .runs
                        .shown
                        .as_ref()
                        .is_none_or(|was| was.id != now.id || was.title.is_empty())
            });
            self.runs = runs;
            if new_in_list {
                self.unfold_shown();
            }
            cx.notify();
        }
    }

    /// The part the window's session stands in opened, where the owner had folded it: a session the owner works in
    /// is never hidden in a part folded days ago ("today" is a new day's too).
    fn unfold_shown(&mut self) {
        let (Some(project), Some(shown)) = (&self.project, &self.runs.shown) else {
            return;
        };
        let part = roster::part(self.marks.is_pinned(&shown.id), shown.updated, Utc::now());
        if let Err(reason) = self.folds.unfold(&self.home, project, part) {
            eprintln!("glut-gui: {reason}");
        }
    }

    /// Whether the keys are in the search's field.
    pub fn searches(&self, window: &Window, cx: &App) -> bool {
        self.search.focus_handle(cx).is_focused(window)
    }

    /// Whether one of the panel's dialogs is open: a key of the window's is not meant for what stands behind it.
    pub fn has_dialog(&self) -> bool {
        self.renaming.is_some() || self.asking.is_some()
    }

    /// How many sessions of `project` the list shows, without copying them.
    fn count_of(&self, project: &Path) -> usize {
        let kept = self.entries.get(project).map_or(&[][..], Vec::as_slice);
        let listed = kept
            .iter()
            .filter(|entry| !self.going.contains(&entry.id))
            .count();
        listed + self.unlisted(project, kept).count()
    }

    /// Whether the keys go to one of the panel's fields: then none of them is a card's.
    pub fn takes_keys(&self, window: &Window, cx: &App) -> bool {
        self.renaming.is_some()
            || self.asking.is_some()
            || [&self.search, &self.name]
                .into_iter()
                .any(|field| field.focus_handle(cx).is_focused(window))
    }

    /// The keys go to the search's field, whose words the next ones replace; what was said meanwhile is found too.
    pub fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |field, cx| {
            let all = 0..field.value().len();
            field.set_selected_range(all, cx);
            field.focus_handle(cx).focus(window, cx);
        });
        self.refresh(cx);
    }

    /// `words` written into the search's field, for the pictures of `glut-gui look`.
    #[cfg(feature = "shots")]
    pub fn search_for(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |field, cx| {
            field.insert(words.to_owned(), window, cx);
        });
    }

    /// The sessions of `project` as the list shows them: the kept ones but those just deleted, and before them the
    /// running ones no file holds yet.
    fn listed_of(&self, project: &Path) -> Vec<Entry> {
        let kept = self.entries.get(project).map_or(&[][..], Vec::as_slice);
        let mut listed: Vec<Entry> = self
            .unlisted(project, kept)
            .map(|one| self.running(one))
            .collect();
        listed.sort_by_key(|entry| std::cmp::Reverse(entry.updated));
        let there = kept.iter().filter(|entry| !self.going.contains(&entry.id));
        listed.extend(there.cloned());
        listed
    }

    /// The open project's sessions as the list shows them.
    #[cfg(test)]
    fn listed(&self) -> Vec<Entry> {
        self.project
            .as_deref()
            .map(|project| self.listed_of(project))
            .unwrap_or_default()
    }

    /// The session `id`, of whichever project.
    fn entry(&self, id: &str) -> Option<Entry> {
        let open = self
            .project
            .as_deref()
            .map(|project| self.listed_of(project));
        open.into_iter()
            .flatten()
            .chain(self.entries.values().flatten().cloned())
            .find(|entry| entry.id == id)
    }

    /// Opens the dialog with the name of the session `id`.
    pub fn rename(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.entry(&id) else {
            return;
        };
        self.failed = None;
        self.renaming = Some(id);
        self.name
            .update(cx, |field, cx| field.set_value(entry.title, window, cx));
        self.name.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// The dialog's key, or Enter in its field; an empty name does nothing.
    fn take_name(&mut self, cx: &mut Context<Self>) {
        let Some(id) = &self.renaming else {
            return;
        };
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            return;
        }
        match Marks::rename(&self.home, id, &name) {
            Ok(()) => {
                self.renaming = None;
                self.refresh(cx);
            }
            Err(reason) => self.failed = Some(text::clean(&reason)),
        }
        cx.notify();
    }

    fn pin(&mut self, id: &str, pinned: bool, cx: &mut Context<Self>) {
        if let Err(reason) = Marks::pin(&self.home, id, pinned) {
            return grave(text::clean(&reason), cx);
        }
        self.refresh(cx);
    }

    /// Takes the sessions `ids` off the list, with one hint that offers to undo; their files go when the hint does.
    /// Returns the deletion's number.
    pub fn delete(
        &mut self,
        ids: Vec<String>,
        trees: Vec<(String, Tree, u64)>,
        cx: &mut Context<Self>,
    ) -> u64 {
        self.deletions += 1;
        let number = self.deletions;
        let says = match ids.as_slice() {
            [id] => {
                let title = self.entry(id).as_ref().map(titled).unwrap_or_default();
                fill(t().session_deleted, &[("title", &title)])
            }
            _ => fill(t().sessions_deleted, &[("count", &counted(ids.len()))]),
        };
        // The hint holds them: as long as that can be pressed, the sessions can come back.
        let hint = Rc::new(());
        let stands = Rc::downgrade(&hint);
        let panel = cx.entity().downgrade();
        let toast = Toast::new(says, t().dismiss).key(t().undo, move |_, cx| {
            let _held = &hint;
            panel.update(cx, |panel, cx| panel.undo(number, cx)).ok();
        });
        show_toast(toast, cx);
        let gone = ids.clone();
        let trees = trees.into_iter().map(|(id, tree, mark)| (id, (tree, mark)));
        self.trees.extend(trees);
        let task = cx.spawn(async move |this, cx| {
            while Weak::strong_count(&stands) > 0 {
                cx.background_executor().timer(HINT_LOOK).await;
            }
            let Ok((home, held, ids)) = this.update(cx, |panel, _| {
                let mut with_tree = |id: &String| (id.clone(), panel.tree_with(id, &gone));
                let ids: Vec<_> = gone.iter().map(&mut with_tree).collect();
                (panel.home.clone(), panel.held.clone(), ids)
            }) else {
                return;
            };
            let background = cx.background_executor().clone();
            let failed = cx
                .background_spawn(async move {
                    let mut failed = None;
                    for (id, tree) in ids {
                        // Left a moment ago, its turn may still be ending here, and is written once more.
                        let until = Instant::now() + ENDING_WAIT;
                        while ours(&home, &id) && Instant::now() < until {
                            background.timer(ENDING_LOOK).await;
                        }
                        if let Err(reason) = delete_with(&home, &id, &held, tree) {
                            failed.get_or_insert(reason);
                        }
                    }
                    failed
                })
                .await;
            this.update(cx, |panel, cx| {
                // One that stayed shows again: why, the owner is told.
                if let Some(reason) = failed {
                    grave(text::clean(&reason), cx);
                }
                for id in &gone {
                    panel.going.remove(id);
                }
                panel.refresh(cx);
                // Last: it is this task, which ends with it.
                panel.hints.remove(&number);
            })
            .ok();
        });
        self.going.extend(ids.iter().cloned());
        self.hints.insert(number, (ids, task));
        cx.notify();
        number
    }

    /// The deletion `number` undone: its sessions stand in the list again, their files kept.
    fn undo(&mut self, number: u64, cx: &mut Context<Self>) {
        if let Some((ids, _)) = self.hints.remove(&number) {
            for id in ids {
                self.going.remove(&id);
                self.trees.remove(&id);
            }
            cx.notify();
        }
    }

    /// The window goes, its sessions ended: what the owner deleted goes now, its hint with it.
    pub fn delete_now(&mut self) {
        self.hints.clear();
        let gone: Vec<String> = self.going.iter().cloned().collect();
        for id in &gone {
            let tree = self.tree_with(id, &gone);
            if let Err(reason) = delete_with(&self.home, id, &self.held, tree) {
                eprintln!("glut-gui: {reason}");
            }
        }
        self.going.clear();
    }

    /// Whether the session `id` waits for its hint to go, deleted.
    #[cfg(test)]
    pub fn is_going(&self, id: &str) -> bool {
        self.going.contains(id)
    }

    /// Whether the session `id` is open in another program.
    pub fn elsewhere(&self, id: &str) -> bool {
        held::holder(&self.home, id).is_some_and(|holder| holder.pid != std::process::id())
    }

    /// The folder the kept session `id` worked in, and its project's; none where it is not there any more.
    pub fn place_of(&self, id: &str) -> Option<(PathBuf, PathBuf)> {
        self.entries.iter().find_map(|(project, entries)| {
            let entry = entries.iter().find(|entry| entry.id == id && entry.there)?;
            Some((entry.cwd.clone(), project.clone()))
        })
    }

    /// What the kept session `id` is called.
    pub fn title_of(&self, id: &str) -> String {
        self.entry(id)
            .map_or_else(String::new, |entry| titled(&entry))
    }

    /// Whether a session is kept that worked in `folder`, beside `ids` and those deleted already.
    pub fn others_in(&self, folder: &Path, ids: &[String]) -> bool {
        self.kept_in(folder, ids).any(|id| !self.going.contains(id))
    }

    /// The sessions but `ids` that worked in `folder`, those whose hint still offers to undo among them.
    fn kept_in(&self, folder: &Path, ids: &[String]) -> impl Iterator<Item = &String> {
        let entries = self.entries.values().flatten();
        entries
            .filter(move |entry| entry.cwd == folder && !ids.contains(&entry.id))
            .map(|entry| &entry.id)
    }

    /// The worktree that goes with the session `id`, one of `gone`: none where another session works there again, its
    /// deletion undone, and handed on to one that may still come back.
    fn tree_with(&mut self, id: &str, gone: &[String]) -> Option<(Tree, u64)> {
        let (tree, mark) = self.trees.remove(id)?;
        let others: Vec<String> = self.kept_in(&tree.place, gone).cloned().collect();
        match others.iter().find(|other| !self.going.contains(*other)) {
            Some(_) => None,
            None => match others.first() {
                Some(other) => {
                    self.trees.insert(other.clone(), (tree, mark));
                    None
                }
                None => Some((tree, mark)),
            },
        }
    }

    /// The key of the row that lies on a card.
    #[cfg(test)]
    pub fn own_row_for_tests(&self) -> Option<SharedString> {
        self.chosen.clone()
    }

    /// Whether another Glut has a session open that works in `folder`; `id` is not asked about.
    pub fn open_in(&self, folder: &Path, id: &str) -> bool {
        let mut entries = self.entries.values().flatten();
        entries.any(|entry| entry.cwd == folder && entry.id != id && self.elsewhere(&entry.id))
    }

    /// The panel as a slab beside the page, `folded` or open; `on_fold` is told what its tab asks.
    pub fn side(
        panel: &Entity<Self>,
        folded: bool,
        on_fold: impl Fn(bool, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Slab {
        let name = t().page_sessions;
        shelf::beside("sessions", name, panel.clone(), folded, on_fold, cx)
    }

    /// The sessions of a part its menu deletes (P5): neither a pinned one nor one open elsewhere.
    fn deletable(&self, entries: &[Entry]) -> Vec<String> {
        entries
            .iter()
            .filter(|entry| !entry.pinned && !self.elsewhere_entry(entry))
            .map(|entry| entry.id.clone())
            .collect()
    }

    /// Whether the session of `entry` is open in another program, as the list read it.
    fn elsewhere_entry(&self, entry: &Entry) -> bool {
        entry
            .open
            .is_some_and(|holder| holder.pid != std::process::id())
    }

    /// The dialogs of the panel, while one is open: a session's name, or whether a part's sessions go. The window
    /// lays it over everything.
    pub fn dialog(panel: &Entity<Self>, cx: &App) -> Option<AnyElement> {
        let this = panel.read(cx);
        if let Some((ids, count)) = &this.asking {
            return Some(Self::asking_dialog(panel, ids.clone(), count));
        }
        this.renaming.as_ref()?;
        let texts = t();
        let closing = panel.downgrade();
        let close = Rc::new(move |cx: &mut App| {
            closing
                .update(cx, |panel, cx| {
                    panel.renaming = None;
                    cx.notify();
                })
                .ok();
        });
        let (cancel, taking) = (Rc::clone(&close), panel.downgrade());
        let failed = this
            .failed
            .clone()
            .map(|reason| Notice::new("session-name-failed", NoticeTone::Danger, reason));
        Some(
            Dialog::new("session-rename", texts.session_rename_title)
                .body(
                    v_flex()
                        .gap(px(GAP))
                        .child(TextField::new(&this.name).name(texts.session_name))
                        .children(failed),
                )
                .key(
                    Key::new("session-rename-cancel", texts.cancel)
                        .on_click(move |_, _, cx| cancel(cx)),
                )
                .key(
                    Key::new("session-rename-take", texts.rename)
                        .primary()
                        .on_click(move |_, _, cx| {
                            taking.update(cx, |panel, cx| panel.take_name(cx)).ok();
                        }),
                )
                .open(true)
                .on_close(move |_, cx| close(cx))
                .into_any_element(),
        )
    }

    /// Whether the sessions `ids` of a part go — `count` how many, in words (P5).
    fn asking_dialog(panel: &Entity<Self>, ids: Vec<String>, count: &str) -> AnyElement {
        let texts = t();
        let closing = panel.downgrade();
        let close = Rc::new(move |cx: &mut App| {
            closing
                .update(cx, |panel, cx| {
                    panel.asking = None;
                    cx.notify();
                })
                .ok();
        });
        let (cancel, taking) = (Rc::clone(&close), panel.downgrade());
        Dialog::new(
            "part-delete",
            fill(texts.group_delete_title, &[("count", &count)]),
        )
        .body(texts.group_delete_about)
        .key(Key::new("part-delete-cancel", texts.cancel).on_click(move |_, _, cx| cancel(cx)))
        .key(
            Key::new("part-delete-take", texts.session_delete)
                .primary()
                .on_click(move |_, _, cx| {
                    let ids = ids.clone();
                    taking
                        .update(cx, |panel, cx| {
                            panel.asking = None;
                            // One pinned since the menu was drawn stays, as a part's deletion leaves it.
                            let ids = ids
                                .into_iter()
                                .filter(|id| !panel.marks.is_pinned(id))
                                .collect();
                            cx.emit(Asked::Delete(ids));
                            cx.notify();
                        })
                        .ok();
                }),
        )
        .open(true)
        .on_close(move |_, cx| close(cx))
        .into_any_element()
    }
}

/// Whether this very program holds the session `id`.
fn ours(home: &Path, id: &str) -> bool {
    held::holder(home, id).is_some_and(|by| by.pid == std::process::id())
}

impl Drop for SessionsPanel {
    /// The window went without the app quitting.
    fn drop(&mut self) {
        self.delete_now();
    }
}

impl Render for SessionsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.stand_search(window, cx);
        self.shelf(cx)
    }
}

/// Says that something failed, over the window.
pub fn grave(says: impl Into<SharedString>, cx: &mut App) {
    show_toast(Toast::new(says, t().dismiss).grave(), cx);
}

/// Says over the window why nothing came of what the owner asked for.
pub fn light(says: impl Into<SharedString>, cx: &mut App) {
    show_toast(Toast::new(says, t().dismiss), cx);
}

/// How many sessions, in words ("12 sessions").
fn counted(sessions: usize) -> String {
    glut_app::texts::t().sessions_count.of(sessions as u64)
}

/// What a session is called where it has no name.
fn titled(entry: &Entry) -> String {
    if entry.title.trim().is_empty() {
        format!("({})", tr!(no_message))
    } else {
        entry.title.clone()
    }
}

/// A session's tip: its whole name, when it was last worked in, its model and what it cost.
fn about(entry: &Entry, title: &str) -> String {
    let when = entry
        .updated
        .with_timezone(&Local)
        .format(glut::lang::date_time())
        .to_string();
    let cost = entry.cost.map(|cost| glut::lang::usd(cost, 4));
    let rest: Vec<&str> = [when.as_str(), entry.model.as_str()]
        .into_iter()
        .chain(cost.as_deref())
        .filter(|part| !part.is_empty())
        .collect();
    format!("{title}\n{}", rest.join(" · "))
}

/// Where else a session is open.
pub fn open_in(by: By, texts: &Texts) -> &'static str {
    match by {
        By::Terminal => texts.open_in_terminal,
        By::Window => texts.open_in_window,
        By::Editor => texts.open_in_editor,
    }
}

/// Deletes the session `id` for good, and the worktree that goes with it — if that is still as the owner saw it.
fn delete_with(
    home: &Path,
    id: &str,
    held: &[PathBuf],
    tree: Option<(Tree, u64)>,
) -> Result<(), String> {
    Session::delete(home, id, held)?;
    let Some((tree, mark)) = tree.filter(|(tree, _)| tree.place.exists()) else {
        return Ok(());
    };
    if worktree::look(&tree)?.mark != mark {
        return Err(tr!(worktree_stays, place = tree.place.display()));
    }
    worktree::remove(&tree, true)
}

/// A part's name in the owner's language: a month by the catalog's names.
fn part_name(part: Part, texts: &Texts) -> String {
    match part {
        Part::Pinned => texts.part_pinned.into(),
        Part::Today => texts.part_today.into(),
        Part::Yesterday => texts.part_yesterday.into(),
        Part::Week => texts.part_week.into(),
        Part::LastWeek => texts.part_last_week.into(),
        Part::Month { year, month } => {
            let name = texts
                .months
                .split(',')
                .nth(month.saturating_sub(1) as usize)
                .unwrap_or_default();
            fill(texts.month_year, &[("month", &name), ("year", &year)])
        }
    }
}

#[cfg(test)]
mod tests {
    use glut::paths::Real as _;
    use std::path::Path;
    use std::time::Duration;

    use glut_app::held::{By, Held};
    use glut_app::marks::Marks;
    use glut_app::roster;
    use glut_app::store::Session;
    use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext, WindowOptions};

    use super::tree::{Meant, project_key};
    use super::{Asked, Runs, SessionsPanel, Shown, State};
    use crate::folds::Folds;

    fn opened<'a>(
        home: &Path,
        cx: &'a mut TestAppContext,
    ) -> (Entity<SessionsPanel>, &'a mut VisualTestContext) {
        let at = home.to_path_buf();
        let window = cx.update(|cx| {
            gpui_kit::init(cx);
            schimmer::theme::install(cx);
            gpui_kit::open_window(WindowOptions::default(), cx, move |window, cx| {
                cx.new(|cx| SessionsPanel::new(at, window, cx))
            })
        });
        let (window, panel) = cx
            .foreground_executor()
            .block_test(window)
            .expect("a test window opens");
        let visual = VisualTestContext::from_window(window, cx).into_mut();
        (panel, visual)
    }

    #[gpui_kit::test]
    fn a_deleted_session_comes_back_by_undo_and_goes_with_its_hint(cx: &mut TestAppContext) {
        let home = std::env::temp_dir().join(format!("glut-gui-panel-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        std::fs::remove_dir_all(&home).ok();
        let project = home.join("project");
        std::fs::create_dir_all(&project).expect("a scratch project");
        let project = project.real().expect("a real folder");
        let ids: Vec<String> = ["one", "two"]
            .into_iter()
            .map(|title| {
                let mut session = Session::new(&project, "p", "m");
                session.title = title.to_owned();
                session.conversation = vec![glut::Message::user(title)];
                session.save(&home).expect("kept");
                session.id
            })
            .collect();
        let (panel, cx) = opened(&home, cx);
        panel.update(cx, |panel, cx| panel.of(Some(project.clone()), cx));
        cx.run_until_parked();
        let listed = |cx: &mut VisualTestContext| -> Vec<String> {
            panel.read_with(cx, |panel, _| {
                panel
                    .listed()
                    .into_iter()
                    .map(|entry| entry.title)
                    .collect()
            })
        };
        assert_eq!(listed(cx), ["two", "one"]);
        Marks::rename(&home, &ids[0], "first").expect("named");
        let deletion = panel.update(cx, |panel, cx| {
            panel.delete(vec![ids[1].clone()], Vec::new(), cx)
        });
        cx.run_until_parked();
        assert_eq!(listed(cx), ["one"]);
        assert!(Session::load(&home, &ids[1]).is_ok(), "its hint stands");
        // Undone: as the hint's key does it.
        panel.update(cx, |panel, cx| panel.undo(deletion, cx));
        assert_eq!(listed(cx), ["two", "one"]);
        cx.executor().advance_clock(Duration::from_secs(30));
        cx.run_until_parked();
        assert!(Session::load(&home, &ids[1]).is_ok(), "undone, it stays");
        panel.update(cx, |panel, cx| {
            panel.delete(vec![ids[1].clone()], Vec::new(), cx)
        });
        cx.executor().advance_clock(Duration::from_secs(30));
        cx.run_until_parked();
        assert!(Session::load(&home, &ids[1]).is_err(), "gone with its hint");
        assert_eq!(listed(cx), ["first"]);
        // The window closes while a hint stands.
        panel.update(cx, |panel, cx| {
            panel.delete(vec![ids[0].clone()], Vec::new(), cx);
            panel.delete_now();
        });
        assert!(Session::load(&home, &ids[0]).is_err());
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn a_session_open_elsewhere_by_the_time_its_hint_goes_stays(cx: &mut TestAppContext) {
        let home = std::env::temp_dir().join(format!("glut-gui-open-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        std::fs::remove_dir_all(&home).ok();
        std::fs::create_dir_all(&home).expect("a scratch home");
        let project = home.real().expect("a real folder");
        let mut session = Session::new(&project, "p", "m");
        session.title = "one".into();
        session.conversation = vec![glut::Message::user("one")];
        session.save(&home).expect("kept");
        let id = session.id;
        let (panel, cx) = opened(&home, cx);
        panel.update(cx, |panel, cx| panel.of(Some(project.clone()), cx));
        cx.run_until_parked();
        panel.update(cx, |panel, cx| {
            panel.delete(vec![id.clone()], Vec::new(), cx)
        });
        let lock = Held::take(&home, &id, By::Terminal).expect("free");
        // As another program's: this one's own would be waited for.
        std::fs::write(
            home.join(".glut/sessions.open").join(&id),
            r#"{"by":"terminal","pid":1}"#,
        )
        .expect("its holder");
        cx.executor().advance_clock(Duration::from_secs(30));
        cx.run_until_parked();
        assert!(Session::load(&home, &id).is_ok());
        assert_eq!(panel.read_with(cx, |panel, _| panel.listed().len()), 1);
        drop(lock);
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn a_click_on_a_row_asks_for_its_session_and_on_its_bin_for_its_deletion(
        cx: &mut TestAppContext,
    ) {
        let home = std::env::temp_dir().join(format!("glut-gui-rows-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        std::fs::remove_dir_all(&home).ok();
        std::fs::create_dir_all(&home).expect("a scratch home");
        let project = home.real().expect("a real folder");
        let mut session = Session::new(&project, "p", "m");
        session.title = "one".into();
        session.conversation = vec![glut::Message::user("one")];
        session.save(&home).expect("kept");
        let (panel, cx) = opened(&home, cx);
        let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let heard = std::rc::Rc::clone(&asked);
        cx.update(|_, cx| {
            cx.subscribe(&panel, move |_, asked: &Asked, _| {
                heard.borrow_mut().push(asked.clone());
            })
            .detach();
        });
        panel.update(cx, |panel, cx| panel.of(Some(project.clone()), cx));
        cx.run_until_parked();
        let selector: &'static str = format!("shelf-row:session-{}", session.id).leak();
        let row = cx.debug_bounds(selector).expect("its row");
        // The bin at its end deletes it, and opens nothing.
        let bin = gpui_kit::point(row.right() - gpui_kit::px(24.), row.center().y);
        cx.simulate_mouse_move(bin, None, gpui_kit::Modifiers::default());
        cx.simulate_click(bin, gpui_kit::Modifiers::default());
        assert_eq!(*asked.borrow(), [Asked::Delete(vec![session.id.clone()])]);
        asked.borrow_mut().clear();
        cx.simulate_click(row.center(), gpui_kit::Modifiers::default());
        assert_eq!(
            *asked.borrow(),
            [Asked::Open {
                id: session.id,
                project,
                find: None,
            }]
        );
        std::fs::remove_dir_all(&home).ok();
    }

    /// Where the row of the project in `folder` stands.
    fn project_row(
        cx: &mut VisualTestContext,
        folder: &Path,
    ) -> gpui_kit::Bounds<gpui_kit::Pixels> {
        let selector: &'static str = format!("shelf-row:{}", project_key(folder)).leak();
        cx.debug_bounds(selector).expect("its row")
    }

    /// A kept session of `cwd` last worked in `days_ago`, written as the store writes it.
    fn kept_ago(home: &Path, cwd: &Path, title: &str, days_ago: i64) -> String {
        let mut session = Session::new(cwd, "p", "m");
        session.title = title.to_owned();
        session.conversation = vec![glut::Message::user(title)];
        session.updated = chrono::Utc::now() - chrono::Duration::days(days_ago);
        let dir = home.join(".glut/sessions");
        std::fs::create_dir_all(&dir).expect("a store");
        std::fs::write(
            dir.join(format!("{}.json", session.id)),
            serde_json::to_string(&session).expect("written"),
        )
        .expect("kept");
        session.id
    }

    fn scratch_home(name: &str) -> std::path::PathBuf {
        let home = std::env::temp_dir().join(format!("glut-gui-{name}-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        std::fs::remove_dir_all(&home).ok();
        std::fs::create_dir_all(&home).expect("a scratch home");
        home.real().expect("a real folder")
    }

    #[gpui_kit::test]
    fn a_months_part_folds_until_opened_and_the_owners_fold_is_kept(cx: &mut TestAppContext) {
        let home = scratch_home("parts");
        let project = home.join("project");
        std::fs::create_dir_all(project.join(".git")).expect("a repository");
        let today = kept_ago(&home, &project, "today", 0);
        let old = kept_ago(&home, &project, "old", 120);
        let pinned = kept_ago(&home, &project, "pinned", 200);
        Marks::pin(&home, &pinned, true).expect("pinned");
        let (panel, cx) = opened(&home, cx);
        panel.update(cx, |panel, cx| panel.of(Some(project.clone()), cx));
        cx.run_until_parked();
        let row = |cx: &mut VisualTestContext, id: &str| -> bool {
            let selector: &'static str = format!("shelf-row:session-{id}").leak();
            cx.debug_bounds(selector).is_some()
        };
        assert!(row(cx, &today) && row(cx, &pinned));
        assert!(!row(cx, &old), "an old month stands folded");
        let part = roster::part(
            false,
            chrono::Utc::now() - chrono::Duration::days(120),
            chrono::Utc::now(),
        );
        let key = Meant::Part(project.clone(), part).key();
        let head: &'static str = format!("shelf-row:{key}").leak();
        let at = cx.debug_bounds(head).expect("its head").center();
        cx.simulate_click(at, gpui_kit::Modifiers::default());
        cx.run_until_parked();
        assert!(row(cx, &old));
        assert!(
            Folds::read(&home).is_open(&project, part, false),
            "kept for the next start"
        );
        // A part's menu deletes neither a pinned session nor one open elsewhere.
        let deletable = panel.read_with(cx, |panel, _| panel.deletable(&panel.listed()));
        assert_eq!(deletable.len(), 2);
        assert!(!deletable.contains(&pinned));
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn a_search_finds_a_session_by_what_was_said_in_it_and_opens_it_there(cx: &mut TestAppContext) {
        let home = scratch_home("content");
        let (one, two) = (home.join("one"), home.join("two"));
        for project in [&one, &two] {
            std::fs::create_dir_all(project.join(".git")).expect("a repository");
        }
        let kept = |project: &Path, title: &str, words: &str| {
            let mut session = Session::new(project, "p", "m");
            session.title = title.to_owned();
            session.conversation = vec![glut::Message::user(words)];
            session.save(&home).expect("kept");
            session.id
        };
        let named = kept(&one, "The needle", "nothing of it here");
        let holds = kept(
            &two,
            "Sewing",
            "Where did the Needle go? I left it in the hay.",
        );
        let neither = kept(&two, "Farming", "The hay is dry.");
        let (panel, cx) = opened(&home, cx);
        let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let heard = std::rc::Rc::clone(&asked);
        cx.update(|_, cx| {
            cx.subscribe(&panel, move |_, asked: &Asked, _| {
                heard.borrow_mut().push(asked.clone());
            })
            .detach();
        });
        panel.update(cx, |panel, cx| panel.of(Some(one.clone()), cx));
        cx.run_until_parked();
        let looks_for = |cx: &mut VisualTestContext, words: &str| {
            panel.update_in(cx, |panel, window, cx| {
                panel.search.update(cx, |field, cx| {
                    field.set_value("", window, cx);
                    field.insert(words.to_owned(), window, cx);
                });
            });
        };
        let row = |cx: &mut VisualTestContext, id: &str| {
            let selector: &'static str = format!("shelf-row:session-{id}").leak();
            cx.debug_bounds(selector)
        };
        looks_for(cx, "needle");
        panel.read_with(cx, |panel, _| {
            assert!(panel.finding.looks() || panel.finding.words().is_empty());
        });
        cx.run_until_parked();
        assert!(row(cx, &named).is_some() && row(cx, &holds).is_some());
        assert!(row(cx, &neither).is_none());
        panel.read_with(cx, |panel, _| {
            assert!(!panel.finding.looks() && !panel.finding.reads());
            assert!(panel.finding.of(&named).is_none(), "only its name says it");
            let hit = panel.finding.of(&holds).expect("found by its words");
            assert!(
                hit.snippet
                    .as_ref()
                    .is_some_and(|words| words.contains("Needle"))
            );
        });
        // One found by its words opens there; one found by its name just opens.
        for (id, find) in [(&holds, Some("needle".to_owned())), (&named, None)] {
            let at = row(cx, id).expect("its row").center();
            cx.simulate_click(at, gpui_kit::Modifiers::default());
            let asked = asked.borrow_mut().pop();
            let Some(Asked::Open {
                id: opens,
                find: looks,
                ..
            }) = asked
            else {
                panic!("a session is asked for: {asked:?}");
            };
            assert_eq!((&opens, looks), (id, find));
        }
        // One letter finds names alone; what is nowhere is said; an empty field lets all of it go.
        looks_for(cx, "y");
        cx.run_until_parked();
        assert!(row(cx, &holds).is_none());
        looks_for(cx, "camel");
        cx.run_until_parked();
        assert!(row(cx, &named).is_none() && row(cx, &holds).is_none());
        looks_for(cx, "");
        cx.run_until_parked();
        assert!(row(cx, &named).is_some());
        panel.read_with(cx, |panel, _| {
            assert!(panel.finding.words().is_empty() && panel.finding.of(&holds).is_none());
        });
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn a_click_on_another_project_asks_for_it_and_on_the_open_one_folds_it(
        cx: &mut TestAppContext,
    ) {
        let home = scratch_home("tree");
        let (one, two) = (home.join("one"), home.join("two"));
        for project in [&one, &two] {
            std::fs::create_dir_all(project.join(".git")).expect("a repository");
        }
        let first = kept_ago(&home, &one, "alpha first", 0);
        let other = kept_ago(&home, &two, "beta other", 1);
        let (panel, cx) = opened(&home, cx);
        let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let heard = std::rc::Rc::clone(&asked);
        cx.update(|_, cx| {
            cx.subscribe(&panel, move |_, asked: &Asked, _| {
                heard.borrow_mut().push(asked.clone());
            })
            .detach();
        });
        panel.update(cx, |panel, cx| panel.of(Some(one.clone()), cx));
        cx.run_until_parked();
        let shows = |cx: &mut VisualTestContext, id: &str| {
            let selector: &'static str = format!("shelf-row:session-{id}").leak();
            cx.debug_bounds(selector).is_some()
        };
        assert!(
            shows(cx, &first) && !shows(cx, &other),
            "only the open project unfolds"
        );
        // The open one first, the newest on top.
        let open = project_row(cx, &one).center();
        cx.simulate_click(open, gpui_kit::Modifiers::default());
        cx.run_until_parked();
        assert!(!shows(cx, &first), "folded by its row");
        let next = project_row(cx, &two).center();
        cx.simulate_click(next, gpui_kit::Modifiers::default());
        assert_eq!(*asked.borrow(), [Asked::Project(two.clone())]);
        // A search looks through every project and unfolds what it finds.
        let search = panel.read_with(cx, |panel, _| panel.search.clone());
        cx.update(|window, cx| {
            search.update(cx, |field, cx| field.set_value("other", window, cx));
        });
        cx.run_until_parked();
        assert!(shows(cx, &other) && !shows(cx, &first));
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn a_gone_projects_sessions_unfold_to_be_read_and_it_goes_off_the_list(
        cx: &mut TestAppContext,
    ) {
        let home = scratch_home("gone");
        let (here, gone) = (home.join("here"), home.join("scratch"));
        for project in [&here, &gone] {
            std::fs::create_dir_all(project).expect("a folder");
        }
        kept_ago(&home, &here, "here", 1);
        let read = kept_ago(&home, &gone, "scratch", 0);
        std::fs::remove_dir_all(&gone).expect("gone");
        let (panel, cx) = opened(&home, cx);
        let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let heard = std::rc::Rc::clone(&asked);
        cx.update(|_, cx| {
            cx.subscribe(&panel, move |_, asked: &Asked, _| {
                heard.borrow_mut().push(asked.clone());
            })
            .detach();
        });
        panel.update(cx, |panel, cx| panel.of(Some(here.clone()), cx));
        cx.run_until_parked();
        let listed = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            panel.read_with(cx, |panel, _| {
                let gone: Vec<_> = panel.projects.iter().map(|project| project.gone).collect();
                gone
            })
        };
        // The newest first: the gone one, marked.
        assert_eq!(listed(cx), [true, false]);
        let session: &'static str = format!("shelf-row:session-{read}").leak();
        assert!(cx.debug_bounds(session).is_none(), "folded at first");
        // A click unfolds its sessions to be read: there is nothing to open.
        let row = project_row(cx, &gone).center();
        cx.simulate_click(row, gpui_kit::Modifiers::default());
        cx.run_until_parked();
        assert!(asked.borrow().is_empty(), "no project asked for");
        let row = cx.debug_bounds(session).expect("its session").center();
        cx.simulate_click(row, gpui_kit::Modifiers::default());
        assert_eq!(
            *asked.borrow(),
            [Asked::Open {
                id: read.clone(),
                project: gone.clone(),
                find: None,
            }]
        );
        // Off the list by its menu, its session kept.
        panel.update(cx, |panel, cx| panel.hide(gone.clone(), cx));
        assert_eq!(listed(cx), [false]);
        assert!(
            home.join(".glut/sessions")
                .join(format!("{read}.json"))
                .exists()
        );
        std::fs::remove_dir_all(&home).ok();
    }

    /// What `panel` asks of its window from now on.
    fn asked_of(
        panel: &Entity<SessionsPanel>,
        cx: &mut VisualTestContext,
    ) -> std::rc::Rc<std::cell::RefCell<Vec<Asked>>> {
        let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let heard = std::rc::Rc::clone(&asked);
        cx.update(|_, cx| {
            cx.subscribe(panel, move |_, asked: &Asked, _| {
                heard.borrow_mut().push(asked.clone());
            })
            .detach();
        });
        asked
    }

    /// Whether the row of the session `id` shows.
    fn shows(cx: &mut VisualTestContext, id: &str) -> bool {
        let selector: &'static str = format!("shelf-row:session-{id}").leak();
        cx.debug_bounds(selector).is_some()
    }

    /// Presses the arrow before the row of the project in `folder`.
    fn presses_arrow(cx: &mut VisualTestContext, folder: &Path) {
        let row = project_row(cx, folder);
        let arrow = gpui_kit::point(row.left() + gpui_kit::px(16.), row.center().y);
        cx.simulate_click(arrow, gpui_kit::Modifiers::default());
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn another_projects_sessions_unfold_by_its_arrow_and_open_from_there(cx: &mut TestAppContext) {
        let home = scratch_home("arrow");
        let (one, two) = (home.join("one"), home.join("two"));
        for project in [&one, &two] {
            std::fs::create_dir_all(project.join(".git")).expect("a repository");
        }
        let first = kept_ago(&home, &one, "first", 0);
        let other = kept_ago(&home, &two, "other", 1);
        let (panel, cx) = opened(&home, cx);
        let asked = asked_of(&panel, cx);
        panel.update(cx, |panel, cx| panel.of(Some(one.clone()), cx));
        cx.run_until_parked();
        presses_arrow(cx, &two);
        assert!(shows(cx, &first) && shows(cx, &other));
        assert!(asked.borrow().is_empty(), "looked into, not opened");
        let row: &'static str = format!("shelf-row:session-{other}").leak();
        let row = cx.debug_bounds(row).expect("its row").center();
        cx.simulate_click(row, gpui_kit::Modifiers::default());
        assert_eq!(
            asked.borrow_mut().pop(),
            Some(Asked::Open {
                id: other.clone(),
                project: two.clone(),
                find: None,
            })
        );
        // Its name begins a session there; folded, it goes to the one whose sign it bears, if any.
        let name = project_row(cx, &two).center();
        cx.simulate_click(name, gpui_kit::Modifiers::default());
        assert_eq!(asked.borrow_mut().pop(), Some(Asked::NewIn(two.clone())));
        presses_arrow(cx, &two);
        assert!(!shows(cx, &other));
        // Once it is the open one, it is open; and folded with the others as the owner leaves it.
        presses_arrow(cx, &two);
        panel.update(cx, |panel, cx| panel.of(Some(two.clone()), cx));
        cx.run_until_parked();
        assert!(shows(cx, &other) && !shows(cx, &first));
        panel.update(cx, |panel, cx| panel.of(Some(one.clone()), cx));
        cx.run_until_parked();
        assert!(shows(cx, &first) && !shows(cx, &other));
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn the_keys_go_from_row_to_row_and_open_what_they_are_on(cx: &mut TestAppContext) {
        let home = scratch_home("keys");
        let project = home.join("project");
        std::fs::create_dir_all(project.join(".git")).expect("a repository");
        let newer = kept_ago(&home, &project, "newer", 0);
        let older = kept_ago(&home, &project, "older", 100);
        let (panel, cx) = opened(&home, cx);
        let asked = asked_of(&panel, cx);
        panel.update(cx, |panel, cx| panel.of(Some(project.clone()), cx));
        cx.run_until_parked();
        // The keys of its head, its search, then the list: one stop.
        cx.update(|window, cx| {
            let search = panel.read(cx).search.clone();
            search.update(cx, |field, cx| {
                gpui_kit::Focusable::focus_handle(field, cx).focus(window, cx);
            });
        });
        cx.simulate_keystrokes("tab home down down enter");
        assert_eq!(
            asked.borrow_mut().pop(),
            Some(Asked::Open {
                id: newer.clone(),
                project: project.clone(),
                find: None,
            })
        );
        // The months before stand folded: → opens the part, and ↓ goes into it.
        assert!(!shows(cx, &older));
        cx.simulate_keystrokes("down right");
        cx.run_until_parked();
        assert!(shows(cx, &older));
        cx.simulate_keystrokes("down enter");
        assert!(matches!(
            asked.borrow_mut().pop(),
            Some(Asked::Open { id, .. }) if id == older
        ));
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn the_arrows_of_the_search_leave_out_a_project_folded_there(cx: &mut TestAppContext) {
        let home = scratch_home("shut");
        let (one, two) = (home.join("one"), home.join("two"));
        for project in [&one, &two] {
            std::fs::create_dir_all(project.join(".git")).expect("a repository");
        }
        let first = kept_ago(&home, &one, "needle one", 0);
        let other = kept_ago(&home, &two, "needle two", 1);
        let (panel, cx) = opened(&home, cx);
        panel.update(cx, |panel, cx| panel.of(Some(one.clone()), cx));
        cx.run_until_parked();
        let looks_for = |cx: &mut VisualTestContext, words: &str| {
            panel.update_in(cx, |panel, window, cx| {
                panel.search.update(cx, |field, cx| {
                    field.set_value(words.to_owned(), window, cx);
                    gpui_kit::Focusable::focus_handle(field, cx).focus(window, cx);
                });
            });
            cx.run_until_parked();
        };
        let goes = |cx: &mut VisualTestContext, key: &'static str| {
            let key = gpui_kit::Keystroke::parse(key).expect("a key");
            panel.update_in(cx, |panel, window, cx| {
                panel.key_of_search(&key, window, cx);
            });
            cx.run_until_parked();
            panel.read_with(cx, |panel, _| panel.lit().cloned())
        };
        looks_for(cx, "needle");
        assert_eq!(goes(cx, "pagedown"), Some(other.clone()));
        assert_eq!(goes(cx, "pageup"), Some(first.clone()));
        presses_arrow(cx, &one);
        assert!(!shows(cx, &first) && shows(cx, &other));
        assert_eq!(goes(cx, "up"), Some(other.clone()), "the only one there");
        // Another search begins with all it finds.
        looks_for(cx, "needl");
        assert!(shows(cx, &first) && shows(cx, &other));
        looks_for(cx, "");
        assert!(shows(cx, &first), "and the list stands as it was");
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn two_clicks_rename_the_session_they_are_both_on(cx: &mut TestAppContext) {
        let home = scratch_home("twice");
        let project = home.join("project");
        std::fs::create_dir_all(project.join(".git")).expect("a repository");
        let ids = [
            kept_ago(&home, &project, "one", 0),
            kept_ago(&home, &project, "two", 0),
        ];
        let pinned = kept_ago(&home, &project, "pinned", 3);
        Marks::pin(&home, &pinned, true).expect("pinned");
        let (panel, cx) = opened(&home, cx);
        let asked = asked_of(&panel, cx);
        panel.update(cx, |panel, cx| panel.of(Some(project.clone()), cx));
        cx.run_until_parked();
        let clicks = |cx: &mut VisualTestContext, at, click_count| {
            let (button, modifiers) = (gpui_kit::MouseButton::Left, gpui_kit::Modifiers::default());
            cx.simulate_mouse_move(at, None, modifiers);
            cx.simulate_event(gpui_kit::MouseDownEvent {
                button,
                position: at,
                modifiers,
                click_count,
                first_mouse: false,
            });
            cx.simulate_event(gpui_kit::MouseUpEvent {
                button,
                position: at,
                modifiers,
                click_count,
            });
            cx.run_until_parked();
        };
        let row = |cx: &mut VisualTestContext, id: &str| {
            let selector: &'static str = format!("shelf-row:session-{id}").leak();
            cx.debug_bounds(selector).expect("its row")
        };
        let [one, two] = [&ids[0], &ids[1]].map(|id| row(cx, id).center());
        clicks(cx, one, 1);
        clicks(cx, one, 2);
        assert!(
            matches!(&asked.borrow()[..], [Asked::Open { .. }, Asked::Rename(id)] if *id == ids[0])
        );
        // The rows moved under the pointer after the first click: the second is not of the row that came there.
        asked.borrow_mut().clear();
        clicks(cx, one, 1);
        clicks(cx, two, 2);
        assert!(matches!(&asked.borrow()[..], [Asked::Open { id, .. }] if *id == ids[0]));
        // The open project folds with the first and unfolds with the second.
        let head = project_row(cx, &project).center();
        clicks(cx, head, 1);
        assert!(!shows(cx, &ids[0]));
        clicks(cx, head, 2);
        assert!(shows(cx, &ids[0]));
        // A pinned one has no bin: where another's is, it opens.
        asked.borrow_mut().clear();
        let row = row(cx, &pinned);
        clicks(
            cx,
            gpui_kit::point(row.right() - gpui_kit::px(24.), row.center().y),
            1,
        );
        assert!(matches!(&asked.borrow()[..], [Asked::Open { id, .. }] if *id == pinned));
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn what_is_folded_away_shows_the_one_that_wants_the_owner_most(cx: &mut TestAppContext) {
        let home = scratch_home("folded");
        let (one, two) = (home.join("one"), home.join("two"));
        for project in [&one, &two] {
            std::fs::create_dir_all(project.join(".git")).expect("a repository");
        }
        let ids: Vec<String> = (0..3)
            .map(|at| kept_ago(&home, &two, &format!("other {at}"), 0))
            .collect();
        let (panel, cx) = opened(&home, cx);
        panel.update(cx, |panel, cx| panel.of(Some(one.clone()), cx));
        let run = |id: &str, state: State| Shown {
            id: id.to_owned(),
            title: "other".into(),
            project: Some(two.clone()),
            cwd: two.clone(),
            updated: chrono::Utc::now(),
            state,
            job: false,
            stops: false,
            closes: true,
        };
        let runs = Runs {
            behind: vec![run(&ids[0], State::Working), run(&ids[1], State::Waiting)],
            ..Runs::default()
        };
        panel.update(cx, |panel, cx| panel.show(runs, Vec::new(), cx));
        cx.run_until_parked();
        let key = project_key(&two);
        let folded: &'static str = format!("shelf-folded:{key}").leak();
        assert!(cx.debug_bounds(folded).is_some());
        panel.read_with(cx, |panel, _| {
            let held: Vec<&Meant> = panel
                .meant
                .values()
                .filter(|meant| matches!(meant, Meant::Session { .. }))
                .collect();
            let waits = Meant::Session {
                id: ids[1].clone(),
                project: two.clone(),
            };
            assert_eq!(held, [&waits], "the rest is only counted");
        });
        presses_arrow(cx, &two);
        assert!(cx.debug_bounds(folded).is_none(), "each says it itself");
        assert!(ids.iter().all(|id| shows(cx, id)));
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn a_session_without_a_message_lights_its_project(cx: &mut TestAppContext) {
        let home = scratch_home("empty");
        let project = home.join("project");
        std::fs::create_dir_all(project.join(".git")).expect("a repository");
        let (panel, cx) = opened(&home, cx);
        panel.update(cx, |panel, cx| panel.of(Some(project.clone()), cx));
        let mut shown = Shown {
            id: "new".into(),
            title: String::new(),
            project: Some(project.clone()),
            cwd: project.clone(),
            updated: chrono::Utc::now(),
            state: State::Resting,
            job: false,
            stops: false,
            closes: false,
        };
        let shows_it = |cx: &mut VisualTestContext, shown: &Shown| {
            let runs = Runs {
                shown: Some(shown.clone()),
                ..Runs::default()
            };
            panel.update(cx, |panel, cx| panel.show(runs, Vec::new(), cx));
            cx.run_until_parked();
            panel.read_with(cx, |panel, _| panel.own_row_for_tests())
        };
        assert_eq!(shows_it(cx, &shown), Some(project_key(&project)));
        shown.title = "fix the test".into();
        assert_eq!(shows_it(cx, &shown), Some("session-new".into()));
        std::fs::remove_dir_all(&home).ok();
    }
}
