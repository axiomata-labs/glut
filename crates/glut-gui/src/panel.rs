//! The sessions' panel (glut-gui S2–S6, P1–P11), left of the conversation: a key for a new project, a search, and
//! every project as a tree — the open one unfolded with its sessions in parts of time that fold, the others by name
//! and count, the ones whose folder is gone with where they may lie now ([`tree`]). It shows and marks them — names,
//! pins, deletions that can be undone —; opening a session or a project is the window's, which it asks ([`Asked`]).
//! After Lohe's side bar.

mod found;
mod runs;
mod tree;

pub use runs::{Ended, Runs, Shown, State};
pub use tree::reveal_text;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Utc};
use glut_app::held::{self, By};
use glut_app::marks::Marks;
use glut_app::projects::{self, Project};
use glut_app::roster::{self, Entry, Part};
use glut_app::store::Session;
use glut_app::worktree::Tree;
use glut_app::{text, tr, worktree};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{
    ContextMenu, Dialog, Key, MenuItem, Notice, NoticeTone, ScrollArea, SearchField, TextField,
    Toast, show_toast, tip,
};
use schimmer::shell::{Palette, Slab};

use crate::find;
use crate::folds::Folds;
use crate::live::{ENDING_LOOK, ENDING_WAIT};
use crate::row::picked;
use crate::shelf;
use crate::texts::{Texts, fill, t};
use crate::window::Where;

/// The room between the panel's parts, px; around them the slab leaves its own.
const GAP: f32 = 10.;
/// A row, px: as Lohe's lists draw theirs.
const ROW_PAD_X: f32 = 10.;
const ROW_PAD_Y: f32 = 6.;
const ROW_ROUND: f32 = 8.;
const ROW_GAP: f32 = 2.;
/// How far the key that deletes a session stands in from its row's corner, px.
const BIN_IN: f32 = 5.;
/// How far a project's sessions stand in from its row, px.
const INDENT: f32 = 12.;
/// The room over a part's name, px, and under one that is folded: what comes next does not hang on it.
const PART_TOP: f32 = 10.;
const PART_FOOT: f32 = 6.;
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

/// What the owner can do to a session, in its menu's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    /// While something runs in it.
    Stop,
    /// While the window holds it: nobody else can go on with it until then.
    Close,
    /// Beside or under the window's own.
    There(Where),
    Rename,
    Pin,
    /// In a worktree of Glut's: another session there, its work taken over, the worktree removed.
    NewHere,
    TakeTree,
    DropTree,
    Delete,
}

const ACTS: [Act; 10] = [
    Act::There(Where::Beside),
    Act::There(Where::Under),
    Act::Stop,
    Act::Close,
    Act::Rename,
    Act::Pin,
    Act::NewHere,
    Act::TakeTree,
    Act::DropTree,
    Act::Delete,
];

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
    scroll: ScrollHandle,
    /// The one the arrows are on is yet to be brought into sight.
    jumps: Rc<Cell<bool>>,
    /// The session being renamed, the field of its name, and why its last name was not kept.
    renaming: Option<String>,
    name: Entity<InputState>,
    failed: Option<String>,
    /// The parts folded, and the project open last.
    folds: Folds,
    /// The open project's sessions folded away by a click on its row.
    folded: bool,
    /// The project whose folder is gone that the owner unfolded, its sessions to be read.
    peeking: Option<PathBuf>,
    /// A part's sessions the owner asked to delete, and how many they are in words: the question stands while set.
    asking: Option<(Vec<String>, String)>,
    /// Sessions deleted whose hint still offers to undo: off the list, their files there until the hint goes.
    going: HashSet<String>,
    /// The worktrees that go with some of them, each with the mark of what lay in it when the owner said so.
    trees: HashMap<String, (Tree, u64)>,
    /// Each deletion's wait for its hint, by its number; undone, it is dropped, and the sessions stay.
    hints: HashMap<u64, (Vec<String>, Task<()>)>,
    deletions: u64,
    /// The pictures the window still needs, which go with no session deleted: over its field, waiting, in its
    /// conversation.
    held: Vec<PathBuf>,
    /// The lists being read; a newer reading replaces it.
    reading: Option<Task<()>>,
    _searching: Subscription,
    _naming: Subscription,
}

impl SessionsPanel {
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
            scroll: ScrollHandle::new(),
            jumps: Rc::default(),
            renaming: None,
            name,
            failed: None,
            folded: false,
            peeking: None,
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
            let repos = folders.filter(|folder| folder.join(".git").is_dir());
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
        shelf::slab("sessions", name, panel.clone(), folded, on_fold, cx)
    }

    /// The panel's head: the keys for a new project and for a new session in the open one.
    fn head(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let texts = t();
        let project = Key::icon_only("project-new", IconName::FolderPlus, texts.project_new)
            .small()
            .quiet()
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Asked::NewProject)));
        let mut keys = vec![project.into_any_element()];
        if let Some(open) = self.project.clone() {
            let session = Key::icon_only("session-new", IconName::Plus, texts.session_new)
                .small()
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Asked::NewIn(open.clone()))));
            keys.push(session.into_any_element());
        }
        let name = SharedString::from(texts.page_sessions);
        shelf::head(&name, keys, &Palette::of(cx))
    }

    /// The sessions of `project` in their parts, each part's head with its fold — or all of them open, where a search
    /// left them.
    fn parts(
        &self,
        at: usize,
        project: &Path,
        listed: Vec<Entry>,
        searched: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let p = Palette::of(cx);
        let now = Utc::now();
        let mut parted: Vec<(Part, Entry)> = listed
            .into_iter()
            .map(|entry| (roster::part(entry.pinned, entry.updated, now), entry))
            .collect();
        // Stable: within a part the newest stay first.
        parted.sort_by_key(|(part, _)| *part);
        let newest = parted
            .iter()
            .map(|(part, _)| *part)
            .find(|part| *part != Part::Pinned);
        let mut parts: Vec<(Part, Vec<Entry>)> = Vec::new();
        for (part, entry) in parted {
            match parts.last_mut() {
                Some((last, entries)) if *last == part => entries.push(entry),
                _ => parts.push((part, vec![entry])),
            }
        }
        let mut rows = Vec::new();
        for (part, entries) in parts {
            let open = searched || self.folds.is_open(project, part, Some(part) == newest);
            rows.push(self.part_head((at, project), part, &entries, open, searched, &p, cx));
            if open {
                rows.extend(
                    entries
                        .into_iter()
                        .map(|entry| self.row(entry, project, now, &p, cx)),
                );
            }
        }
        rows
    }

    /// A part's head: its fold's arrow, its name and how many it holds. A click folds it, and the owner's choice is
    /// kept; its menu deletes the sessions in it that may go.
    #[expect(
        clippy::too_many_arguments,
        reason = "a part's head is drawn from its project's own lists"
    )]
    fn part_head(
        &self,
        (at, project): (usize, &Path),
        part: Part,
        entries: &[Entry],
        open: bool,
        searched: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let texts = t();
        let name = part_name(part, texts);
        let key = part.key();
        let folder = project.to_path_buf();
        // What one in it says is not folded away with it.
        let folded = entries
            .iter()
            .map(|entry| self.runs.state_of(&entry.id))
            .min_by_key(|state| state.rank())
            .filter(|_| !open);
        let head = div()
            .id(SharedString::from(format!("part-{at}-{key}")))
            .debug_selector({
                let key = key.clone();
                move || format!("part-{at}-{key}")
            })
            .role(Role::Button)
            .aria_label(
                [name.clone(), entries.len().to_string()]
                    .into_iter()
                    .chain(folded.and_then(State::says).map(str::to_owned))
                    .collect::<Vec<_>>()
                    .join(", "),
            )
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(ROW_PAD_X))
            .pt(px(PART_TOP))
            .when(!open, |head| head.pb(px(PART_FOOT)))
            .text_xs()
            .text_color(p.quiet)
            .when(!searched, |head| {
                head.cursor_pointer()
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        if let Err(reason) = panel.folds.set_open(&panel.home, &folder, part, !open)
                        {
                            eprintln!("glut-gui: {reason}");
                        }
                        cx.notify();
                    }))
            })
            .child(
                Icon::new(if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .xsmall(),
            )
            .child(name.clone())
            .child(format!("· {}", entries.len()))
            .children(folded.and_then(|state| state.sign(p)));
        let ids = self.deletable(entries);
        if ids.is_empty() {
            return head.into_any_element();
        }
        let count = counted(ids.len());
        let item = MenuItem::new(fill(texts.group_delete, &[("count", &count)]))
            .icon(IconName::Trash)
            .grave();
        let panel = cx.entity().downgrade();
        ContextMenu::new(
            SharedString::from(format!("part-menu-{at}-{key}")),
            head,
            [item],
        )
        .on_take(move |_, _, cx| {
            let (ids, count) = (ids.clone(), count.clone());
            panel
                .update(cx, |panel, cx| {
                    panel.asking = Some((ids, count));
                    cx.notify();
                })
                .ok();
        })
        .into_any_element()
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

    /// A session's row: a dot while it works or waits, its name — and under it when it was worked in, the branch of
    /// its worktree, and who else has it open. The rest stands in its tip; on hover a bin at its end deletes it; a
    /// right click opens its menu.
    fn row(
        &self,
        entry: Entry,
        project: &Path,
        now: DateTime<Utc>,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let texts = t();
        let shown = self.runs.shown.as_ref();
        let chosen = shown.is_some_and(|shown| shown.id == entry.id);
        let seen = self.runs.beside.contains(&entry.id);
        let state = self.runs.state_of(&entry.id);
        let (stops, closes) = (self.runs.stops(&entry.id), self.runs.closes(&entry.id));
        let other = entry
            .open
            .filter(|holder| !chosen && holder.pid != std::process::id())
            .map(|holder| open_in(holder.by, texts));
        let lit = self.lit.as_ref() == Some(&entry.id);
        let title = titled(&entry);
        let when = projects::ago(entry.updated, now);
        let found = self.finding.of(&entry.id);
        let snippet = found.and_then(|hit| hit.snippet.clone());
        let more = found.filter(|hit| hit.more > 0);
        let more = more.map(|hit| tr!(found_more, count = hit.more).to_string());
        let spoken = std::iter::once(title.as_str())
            .chain(state.says())
            .chain(other)
            .chain([when.as_str()])
            .chain(snippet.as_deref())
            .collect::<Vec<_>>()
            .join(", ");
        let ink = if chosen { p.card_ink } else { p.ink };
        let id = entry.id.clone();
        let group = SharedString::from(format!("session-row-{id}"));
        // Neither a pinned one nor one open elsewhere shows the bin (P4): those stay.
        let bin = (!entry.pinned && other.is_none()).then(|| {
            let id = id.clone();
            // Over the end of the name, which has the whole row until then.
            div()
                .absolute()
                .top(px(BIN_IN))
                .right(px(BIN_IN))
                .rounded_full()
                .bg(p.card)
                .opacity(0.)
                .group_hover(group.clone(), |bin| bin.opacity(1.))
                .child(
                    Key::icon_only(
                        SharedString::from(format!("session-bin-{id}")),
                        IconName::Trash,
                        texts.session_delete,
                    )
                    .small()
                    .quiet()
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(Asked::Delete(vec![id.clone()]));
                    })),
                )
        });
        let opened = project.to_path_buf();
        let find = found.map(|hit| hit.find.clone());
        let row = div()
            .id(SharedString::from(format!("session-{id}")))
            .debug_selector({
                let id = id.clone();
                move || format!("session-{id}")
            })
            .group(group)
            .role(Role::Button)
            .aria_label(spoken)
            .tab_index(0)
            .px(px(ROW_PAD_X))
            .py(px(ROW_PAD_Y))
            .rounded(px(ROW_ROUND))
            .cursor_pointer()
            .border_1()
            .border_color(transparent_black())
            .when(chosen, |row| picked(row, p))
            .when(!chosen, |row| row.hover(|row| row.bg(p.well)))
            .when((lit || seen) && !chosen, |row| row.bg(p.well))
            // The open one has its ground already: its edge says that the arrows are on it.
            .when(lit && chosen, |row| row.border_color(p.quiet))
            .focus_visible(|row| row.border_color(p.ink))
            .tooltip(tip(about(&entry, &title)))
            .on_click(cx.listener(move |_, event: &ClickEvent, _, cx| {
                cx.emit(if event.click_count() == 2 {
                    Asked::Rename(id.clone())
                } else {
                    Asked::Open {
                        id: id.clone(),
                        project: opened.clone(),
                        find: find.clone(),
                    }
                });
            }))
            .child(
                h_flex().gap(px(6.)).children(state.sign(p)).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .text_color(ink)
                        .when(chosen, |name| name.font_weight(FontWeight::MEDIUM))
                        .child(title),
                ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(if chosen { p.card_quiet } else { p.quiet })
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(div().flex_none().child(when))
                            .children(more.map(|more| div().flex_none().child(more)))
                            .children(
                                entry
                                    .branch
                                    .clone()
                                    .map(|branch| under_line(Some(IconName::GitBranch), branch)),
                            ),
                    )
                    .children(other.map(|says| under_line(None, says.to_owned())))
                    .children(snippet.map(|snippet| self.snippet(&entry.id, snippet, ink))),
            );
        // A worktree of the owner's own making is theirs alone to take over or remove.
        let tree =
            entry.branch.is_some() && entry.there && worktree::is_ours(&self.home, &entry.cwd);
        let cwd = entry.cwd.clone();
        let acts: Vec<Act> = ACTS
            .into_iter()
            .filter(|act| match act {
                Act::Stop => stops,
                Act::Close => closes,
                Act::There(_) => !chosen && !seen,
                Act::NewHere | Act::TakeTree | Act::DropTree => tree,
                _ => true,
            })
            .collect();
        let items = acts.clone().into_iter().map(|act| match act {
            Act::Stop => MenuItem::new(texts.session_stop).icon(IconName::CircleStop),
            Act::Close => MenuItem::new(texts.close_yes).icon(IconName::Close),
            Act::There(Where::Beside) => {
                MenuItem::new(texts.session_beside).icon(IconName::PanelRight)
            }
            Act::There(Where::Under) => {
                MenuItem::new(texts.session_under).icon(IconName::PanelBottom)
            }
            Act::Rename => MenuItem::new(texts.session_rename).icon(IconName::Pencil),
            Act::Pin if entry.pinned => MenuItem::new(texts.session_unpin).icon(IconName::PinOff),
            Act::Pin => MenuItem::new(texts.session_pin).icon(IconName::Pin),
            Act::NewHere => MenuItem::new(texts.tree_new_here)
                .icon(IconName::Plus)
                .divided(),
            Act::TakeTree => MenuItem::new(texts.tree_take).icon(IconName::GitBranch),
            Act::DropTree => MenuItem::new(texts.tree_drop).icon(IconName::FolderX),
            Act::Delete => MenuItem::new(texts.session_delete)
                .icon(IconName::Trash)
                .grave()
                .divided(),
        });
        let row = row.relative().children(bin);
        let row = if lit { row.child(self.jump()) } else { row };
        let panel = cx.entity().downgrade();
        let (id, pinned, of) = (entry.id, entry.pinned, project.to_owned());
        ContextMenu::new(SharedString::from(format!("session-menu-{id}")), row, items)
            .on_take(move |item, _, cx| {
                let Some(act) = acts.get(item) else {
                    return;
                };
                panel
                    .update(cx, |panel, cx| match act {
                        Act::Stop => cx.emit(Asked::Stop(id.clone())),
                        Act::Close => cx.emit(Asked::Close(id.clone())),
                        Act::There(way) => cx.emit(Asked::There {
                            id: id.clone(),
                            project: of.clone(),
                            way: *way,
                        }),
                        Act::Rename => cx.emit(Asked::Rename(id.clone())),
                        Act::Pin => panel.pin(&id, !pinned, cx),
                        Act::NewHere => cx.emit(Asked::NewHere(cwd.clone())),
                        Act::TakeTree => cx.emit(Asked::Tree(id.clone(), true)),
                        Act::DropTree => cx.emit(Asked::Tree(id.clone(), false)),
                        Act::Delete => cx.emit(Asked::Delete(vec![id.clone()])),
                    })
                    .ok();
            })
            .into_any_element()
    }

    /// The part of a conversation the words of the search stand in, each of them in `ink`.
    fn snippet(&self, id: &str, snippet: String, ink: Hsla) -> impl IntoElement {
        let look = HighlightStyle {
            color: Some(ink),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..HighlightStyle::default()
        };
        let marks = find::any_of(self.finding.words(), &snippet);
        let marks: Vec<_> = marks.into_iter().map(|spot| (spot, look)).collect();
        let id = id.to_owned();
        div()
            .debug_selector(move || format!("session-found-{id}"))
            .line_clamp(2)
            .text_ellipsis()
            .child(StyledText::new(snippet).with_highlights(marks))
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
        let tree = self.tree(cx);
        let list = ScrollArea::new("sessions-list", t().page_sessions, tree).track(&self.scroll);
        v_flex()
            .size_full()
            .gap(px(GAP))
            .child(self.head(cx))
            .child(SearchField::new(&self.search, t().sessions_search))
            .child(shelf::outset(list))
    }
}

/// Says that something failed, over the window.
pub fn grave(says: impl Into<SharedString>, cx: &mut App) {
    show_toast(Toast::new(says, t().dismiss).grave(), cx);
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

/// A quiet line under a session's name.
fn under_line(icon: Option<IconName>, words: String) -> AnyElement {
    h_flex()
        .gap(px(4.))
        .when_some(icon, |line, icon| line.child(Icon::new(icon).xsmall()))
        .child(div().min_w_0().truncate().child(words))
        .into_any_element()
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
    use std::path::Path;
    use std::time::Duration;

    use glut_app::held::{By, Held};
    use glut_app::marks::Marks;
    use glut_app::roster;
    use glut_app::store::Session;
    use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext, WindowOptions};

    use super::{Asked, SessionsPanel};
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
        std::fs::remove_dir_all(&home).ok();
        let project = home.join("project");
        std::fs::create_dir_all(&project).expect("a scratch project");
        let project = project.canonicalize().expect("a real folder");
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
        std::fs::remove_dir_all(&home).ok();
        std::fs::create_dir_all(&home).expect("a scratch home");
        let project = home.canonicalize().expect("a real folder");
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
        std::fs::remove_dir_all(&home).ok();
        std::fs::create_dir_all(&home).expect("a scratch home");
        let project = home.canonicalize().expect("a real folder");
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
        let selector: &'static str = format!("session-{}", session.id).leak();
        let row = cx.debug_bounds(selector).expect("its row");
        // The bin at the end of its first line deletes it, and opens nothing.
        let bin = gpui_kit::point(
            row.right() - gpui_kit::px(21.),
            row.top() + gpui_kit::px(16.),
        );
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
        std::fs::remove_dir_all(&home).ok();
        std::fs::create_dir_all(&home).expect("a scratch home");
        home.canonicalize().expect("a real folder")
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
            let selector: &'static str = format!("session-{id}").leak();
            cx.debug_bounds(selector).is_some()
        };
        assert!(row(cx, &today) && row(cx, &pinned));
        assert!(!row(cx, &old), "an old month stands folded");
        let part = roster::part(
            false,
            chrono::Utc::now() - chrono::Duration::days(120),
            chrono::Utc::now(),
        );
        let head: &'static str = format!("part-0-{}", part.key()).leak();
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
            let selector: &'static str = format!("session-{id}").leak();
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
            let selector: &'static str = format!("session-{id}").leak();
            cx.debug_bounds(selector).is_some()
        };
        assert!(
            shows(cx, &first) && !shows(cx, &other),
            "only the open project unfolds"
        );
        // The open one first, the newest on top.
        let open = cx.debug_bounds("project-0").expect("its row").center();
        cx.simulate_click(open, gpui_kit::Modifiers::default());
        cx.run_until_parked();
        assert!(!shows(cx, &first), "folded by its row");
        let next = cx.debug_bounds("project-1").expect("its row").center();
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
        let session: &'static str = format!("session-{read}").leak();
        assert!(cx.debug_bounds(session).is_none(), "folded at first");
        // A click unfolds its sessions to be read: there is nothing to open.
        let row = cx.debug_bounds("project-0").expect("its row").center();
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
}
