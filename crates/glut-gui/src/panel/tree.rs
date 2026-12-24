//! The panel's tree (P1, P6, P9, P10) as rows of Schimmer's shelf: every project by name and count, the open one
//! unfolded; one whose folder is gone says so quietly, and its sessions unfold to be read. A search unfolds every
//! project it finds a session in.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use glut_app::projects::{self, Picks, Project};
use glut_app::roster::{self, Entry, Part};
use glut_app::{text, tr};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{
    EmptyState, Key, MenuItem, SearchField, Shelf, ShelfRow, ShelfWords, Spinner, Toast, show_toast,
};

use super::{Asked, SessionsPanel, grave};
use crate::blank;
use crate::texts::{fill, t};

/// Over how many lines a project without sessions says so.
const NONE_LINES: usize = 2;

/// What the owner can do to a project, in its menu's order (P6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    NewSession,
    NewTree,
    Pin,
    Reveal,
    Hide,
}

/// What a row of the panel is, which the shelf knows by its key alone.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Meant {
    Project(PathBuf),
    Part(PathBuf, Part),
    Session { id: String, project: PathBuf },
}

impl Meant {
    pub(super) fn key(&self) -> SharedString {
        match self {
            Self::Project(folder) => project_key(folder),
            Self::Part(folder, part) => format!("part-{}-{}", part.key(), folder.display()).into(),
            Self::Session { id, .. } => session_key(id),
        }
    }
}

/// The key of the row of the project in `folder`.
pub(super) fn project_key(folder: &Path) -> SharedString {
    format!("project-{}", folder.display()).into()
}

/// The key of the row of the session `id`.
pub(super) fn session_key(id: &str) -> SharedString {
    format!("session-{id}").into()
}

/// What the rows are that are being drawn, by their keys.
#[derive(Default)]
pub(super) struct Drawn {
    pub(super) meant: HashMap<SharedString, Meant>,
}

impl Drawn {
    /// The key of the row that is `meant`.
    pub(super) fn means(&mut self, meant: Meant) -> SharedString {
        let key = meant.key();
        self.meant.insert(key.clone(), meant);
        key
    }
}

impl SessionsPanel {
    /// The panel as it stands beside the page.
    pub(super) fn shelf(&mut self, cx: &mut Context<Self>) -> Shelf {
        let texts = t();
        let query = self.search.read(cx).value().trim().to_owned();
        let mut drawn = Drawn::default();
        let now = Utc::now();
        let rows = if query.is_empty() {
            self.tree(now, &mut drawn, cx)
        } else {
            self.found(&query, now, &mut drawn, cx)
        };
        // A session without a message is on no list yet: it is its project the owner is in.
        self.chosen = self.own_row(&drawn).or_else(|| {
            let open = self.project.as_deref().filter(|_| query.is_empty());
            open.map(project_key)
        });
        let beside = self.runs.beside.iter().map(|id| session_key(id));
        let asks = |asked: Asked| {
            cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.emit(asked.clone());
            })
        };
        let project = Key::icon_only("project-new", IconName::FolderPlus, texts.project_new)
            .small()
            .quiet()
            .on_click(asks(Asked::NewProject));
        let session = self.project.clone().map(|open| {
            Key::icon_only("session-new", IconName::Plus, texts.session_new)
                .small()
                .on_click(asks(Asked::NewIn(open)))
        });
        let reads = self.finding.reads();
        let (found, settled) = (!rows.is_empty(), !self.finding.looks());
        let shelf = Shelf::new("sessions", texts.page_sessions)
            .when(reads && found, |shelf| {
                shelf.key(Spinner::new("sessions-read", tr!(found_reading)))
            })
            .key(project)
            .when_some(session, Shelf::key)
            .fixed(SearchField::new(&self.search, texts.sessions_search))
            .rows(rows)
            .when(reads, |shelf| {
                shelf.empty(blank::waits("sessions-waits", tr!(found_reading), cx))
            })
            .when(!query.is_empty() && settled, |shelf| {
                shelf.empty(EmptyState::new(IconName::SearchX, texts.sessions_not_found))
            })
            .chosen(self.chosen.clone())
            .beside(beside)
            .ringed(self.lit.as_deref().map(session_key))
            // Whoever looks for another session goes on writing in this one's field.
            .leaves_focus();
        self.meant = drawn.meant;
        let panel = cx.entity().downgrade();
        let (twice, opened) = (panel.clone(), panel.clone());
        shelf
            .on_pick(move |key, _, cx| {
                panel.update(cx, |panel, cx| panel.pick(key, cx)).ok();
            })
            .on_double(move |key, _, cx| {
                twice.update(cx, |panel, cx| panel.pick_again(key, cx)).ok();
            })
            .on_open(move |key, open, _, cx| {
                opened
                    .update(cx, |panel, cx| panel.set_open(key, open, cx))
                    .ok();
            })
    }

    /// The sessions of the project in `folder` unfolded, for the pictures of `glut-gui look`.
    #[cfg(feature = "shots")]
    pub fn peek(&mut self, folder: PathBuf) {
        self.peeked.insert(folder);
    }

    /// Every project, those unfolded with their sessions.
    fn tree(&self, now: DateTime<Utc>, drawn: &mut Drawn, cx: &mut Context<Self>) -> Vec<ShelfRow> {
        let projects = self.shown_projects().into_iter();
        let rows = projects.map(|project| {
            let open = self.unfolded(&project.folder);
            let rows = if open {
                let listed = self.listed_of(&project.folder);
                self.parts(&project.folder, listed, now, drawn, cx)
            } else {
                let ids: Vec<&str> = self.runs.ids_in(&project.folder).collect();
                self.folded_away(&project.folder, ids.into_iter(), drawn)
            };
            let count = self.count_of(&project.folder);
            self.project_row(&project, count, (rows, open), drawn, cx)
        });
        rows.collect()
    }

    /// The projects with a session `query` finds, and those sessions.
    fn found(
        &self,
        query: &str,
        now: DateTime<Utc>,
        drawn: &mut Drawn,
        cx: &mut Context<Self>,
    ) -> Vec<ShelfRow> {
        let mut found = Vec::new();
        for project in self.shown_projects() {
            let hits = self.found_in(&project.folder, query, now);
            if hits.is_empty() {
                continue;
            }
            let (count, open) = (hits.len(), self.finding.is_open(&project.folder));
            let rows = if open {
                let hits = hits.into_iter();
                hits.map(|hit| self.session_row(hit, &project.folder, now, drawn, cx))
                    .collect()
            } else {
                let ids = hits.iter().map(|hit| hit.id.as_str());
                self.folded_away(&project.folder, ids, drawn)
            };
            found.push(self.project_row(&project, count, (rows, open), drawn, cx));
        }
        found
    }

    /// The sessions of `project` whose name or conversation holds `query`, as they stand under one another.
    fn found_in(&self, project: &Path, query: &str, now: DateTime<Utc>) -> Vec<Entry> {
        let found = |entry: &Entry| {
            roster::finds(&entry.title, query) || self.finding.of(&entry.id).is_some()
        };
        let mut listed = self.listed_of(project);
        listed.retain(found);
        listed.sort_by_key(|entry| roster::part(entry.pinned, entry.updated, now));
        listed
    }

    /// Every session the search shows, as they stand under one another; none where nothing is looked for.
    pub(super) fn walked(&self, cx: &App) -> Vec<(PathBuf, String)> {
        let query = self.search.read(cx).value().trim().to_owned();
        if query.is_empty() {
            return Vec::new();
        }
        let now = Utc::now();
        let mut walked = Vec::new();
        for project in self.shown_projects() {
            if self.finding.is_open(&project.folder) {
                let hits = self.found_in(&project.folder, &query, now).into_iter();
                walked.extend(hits.map(|hit| (project.folder.clone(), hit.id)));
            }
        }
        walked
    }

    /// A click on the row `key`, or Enter: a session opens, and so does a project — the open one's row folds its
    /// sessions away, or back.
    fn pick(&mut self, key: &SharedString, cx: &mut Context<Self>) {
        self.picked = Some(key.clone());
        match self.meant.get(key).cloned() {
            Some(Meant::Session { id, project }) => cx.emit(Asked::Open {
                find: self.finding.of(&id).map(|hit| hit.find.clone()),
                id,
                project,
            }),
            Some(Meant::Project(folder)) => {
                // Nothing to open where the folder is gone: its sessions unfold, to be read.
                let mut projects = self.projects.iter();
                let gone = projects.any(|project| project.folder == folder && project.gone);
                let open = if self.search.read(cx).value().trim().is_empty() {
                    self.unfolded(&folder)
                } else {
                    self.finding.is_open(&folder)
                };
                if gone || self.project.as_ref() == Some(&folder) {
                    return self.set_open(key, !open, cx);
                }
                // Whoever clicks twice to open it does not fold it with the second.
                self.picked = None;
                // Folded, its name bears the sign of a session of it, and a click goes there; else each has its row.
                cx.emit(if open {
                    Asked::NewIn(folder)
                } else {
                    Asked::Project(folder)
                });
            }
            // The shelf opens and closes a part by itself.
            Some(Meant::Part(..)) | None => {}
        }
    }

    /// The second click of two on the row `key`: a session's asks for its new name, a project's folds it once more. Not
    /// where the first was on another row, and what it did brought this one under the pointer.
    fn pick_again(&mut self, key: &SharedString, cx: &mut Context<Self>) {
        if self.picked.as_ref() != Some(key) {
            return;
        }
        match self.meant.get(key) {
            Some(Meant::Session { id, .. }) => cx.emit(Asked::Rename(id.clone())),
            _ => self.pick(key, cx),
        }
    }

    /// The sessions of the row `key` shown, or folded away.
    fn set_open(&mut self, key: &SharedString, open: bool, cx: &mut Context<Self>) {
        match self.meant.get(key) {
            Some(Meant::Project(folder)) if !self.search.read(cx).value().trim().is_empty() => {
                self.finding.set_open(folder, open);
            }
            Some(Meant::Project(folder)) if self.project.as_ref() == Some(folder) => {
                self.folded = !open;
            }
            Some(Meant::Project(folder)) if open => {
                self.peeked.insert(folder.clone());
            }
            Some(Meant::Project(folder)) => {
                self.peeked.remove(folder);
            }
            Some(Meant::Part(folder, part)) => {
                if let Err(reason) = self.folds.set_open(&self.home, folder, *part, open) {
                    eprintln!("glut-gui: {reason}");
                }
            }
            Some(Meant::Session { .. }) | None => {}
        }
        cx.notify();
    }

    /// The projects the tree lists: the open one too, and any a session runs in, where none of its sessions is kept
    /// yet.
    fn shown_projects(&self) -> Vec<Project> {
        let mut shown = self.projects.clone();
        for folder in self.runs.projects().chain(self.project.as_deref()) {
            if !shown.iter().any(|project| project.folder == folder) {
                shown.insert(
                    0,
                    Project {
                        folder: folder.to_path_buf(),
                        last: None,
                        sessions: 0,
                        layout: None,
                        pinned: false,
                        gone: false,
                    },
                );
            }
        }
        shown
    }

    /// Whether `folder`'s sessions show: the open project's until the owner folds them, another's once they unfold it.
    fn unfolded(&self, folder: &Path) -> bool {
        if self.project.as_deref() == Some(folder) {
            return !self.folded;
        }
        self.peeked.contains(folder)
    }

    /// A project's row with the `rows` in it, shown where it is `open`: its name and how many sessions it holds, a key
    /// for a new one, and its menu (P6).
    fn project_row(
        &self,
        project: &Project,
        count: usize,
        (rows, open): (Vec<ShelfRow>, bool),
        drawn: &mut Drawn,
        cx: &mut Context<Self>,
    ) -> ShelfRow {
        let texts = t();
        let folder = project.folder.clone();
        let gone = project.gone;
        let key = drawn.means(Meant::Project(folder.clone()));
        let sign = if gone {
            IconName::FolderX
        } else {
            IconName::Folder
        };
        let none = open && rows.is_empty();
        let panel = cx.entity().downgrade();
        let row = ShelfRow::new(key, text::clean(&project.name()))
            .icon(sign)
            .when(gone, |row| row.about(texts.lost_title))
            .when(none, |row| {
                row.passage(ShelfWords::new(texts.sessions_none), NONE_LINES)
            })
            .note(count.to_string())
            .tip(text::clean(&projects::shown_path(&folder, &self.home)))
            .rows(rows)
            .open(open)
            .when(!gone, |row| {
                let (panel, folder) = (panel.clone(), folder.clone());
                row.key(IconName::Plus, texts.session_new, move |_, cx| {
                    let asked = Asked::NewIn(folder.clone());
                    panel.update(cx, |_, cx| cx.emit(asked)).ok();
                })
            });
        // A gone folder has nothing to start or show: it can be pinned, or taken off the list.
        let mut acts = if gone {
            vec![Act::Pin]
        } else {
            vec![Act::NewSession, Act::Pin, Act::Reveal]
        };
        if !gone && self.repos.contains(&project.folder) {
            acts.insert(1, Act::NewTree);
        }
        // The open project stays in the list: it is where the window works.
        if self.project.as_ref() != Some(&folder) {
            acts.push(Act::Hide);
        }
        let items: Vec<MenuItem> = acts
            .iter()
            .map(|act| match act {
                Act::NewSession => MenuItem::new(texts.session_new).icon(IconName::Plus),
                Act::NewTree => MenuItem::new(texts.tree_new).icon(IconName::GitBranch),
                Act::Pin if project.pinned => {
                    MenuItem::new(texts.session_unpin).icon(IconName::PinOff)
                }
                Act::Pin => MenuItem::new(texts.session_pin).icon(IconName::Pin),
                Act::Reveal => MenuItem::new(reveal_text()).icon(IconName::FolderOpen),
                Act::Hide => MenuItem::new(texts.project_hide)
                    .icon(IconName::EyeOff)
                    .divided(),
            })
            .collect();
        row.menu(items, move |item, _, cx| {
            let Some(act) = acts.get(item) else {
                return;
            };
            let folder = folder.clone();
            panel
                .update(cx, |panel, cx| match act {
                    Act::NewSession => cx.emit(Asked::NewIn(folder)),
                    Act::NewTree => cx.emit(Asked::NewTree(folder)),
                    Act::Pin => panel.pin_project(&folder, cx),
                    Act::Reveal => cx.reveal_path(&folder),
                    Act::Hide => panel.hide(folder, cx),
                })
                .ok();
        })
    }

    /// `folder` pinned to the top of the projects, or no longer.
    fn pin_project(&mut self, folder: &Path, cx: &mut Context<Self>) {
        let pinned = Picks::read(&self.home).and_then(|mut picks| {
            picks.toggle_pin(folder);
            picks.save(&self.home)
        });
        if let Err(reason) = pinned {
            return grave(text::clean(&reason), cx);
        }
        self.refresh(cx);
    }

    /// The project `folder` — its folder there or gone — off the list, with a hint that offers to undo it. Its sessions
    /// and files stay; a session kept there later brings it back.
    pub(super) fn hide(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let home = self.home.clone();
        // Hiding unpins: the undo pins it again, or a pinned project without sessions would be gone for good.
        let pinned = self
            .projects
            .iter()
            .any(|project| project.folder == folder && project.pinned);
        let change = move |show: bool, folder: &Path, home: &Path| {
            let mut picks = Picks::read(home)?;
            if show {
                picks.show(folder);
                if pinned && !picks.pinned.iter().any(|kept| kept == folder) {
                    picks.toggle_pin(folder);
                }
            } else {
                picks.hide(folder, Utc::now());
            }
            picks.save(home)
        };
        if let Err(reason) = change(false, &folder, &home) {
            return grave(text::clean(&reason), cx);
        }
        self.refresh(cx);
        let this = cx.entity().downgrade();
        let says = fill(t().project_hidden, &[("name", &name_of(&folder))]);
        let toast = Toast::new(says, t().dismiss).key(t().undo, move |_, cx| {
            if let Err(reason) = change(true, &folder, &home) {
                grave(text::clean(&reason), cx);
            }
            this.update(cx, |panel, cx| panel.refresh(cx)).ok();
        });
        show_toast(toast, cx);
    }
}

/// A folder's name as the list shows it.
fn name_of(folder: &Path) -> String {
    text::clean(&folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    ))
}

/// The menu's item that shows a project's folder: in the Finder on macOS, else in the system's file manager.
pub fn reveal_text() -> &'static str {
    if cfg!(target_os = "macos") {
        t().project_reveal
    } else {
        t().project_reveal_files
    }
}
