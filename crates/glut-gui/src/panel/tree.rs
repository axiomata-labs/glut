//! The panel's tree (P1, P6, P9, P10): every project by name and count, the open one unfolded; one whose folder is
//! gone says so quietly, and a click unfolds its sessions to be read. A search unfolds every project it finds a
//! session in.

use std::path::{Path, PathBuf};

use chrono::Utc;
use glut_app::projects::{self, Picks, Project};
use glut_app::roster::{self, Entry};
use glut_app::{text, tr};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{ContextMenu, Key, MenuItem, Toast, show_toast, tip};
use schimmer::shell::Palette;

use super::{Asked, INDENT, ROW_GAP, ROW_PAD_X, ROW_PAD_Y, ROW_ROUND, SessionsPanel, State, grave};
use crate::row::emblem;
use crate::texts::{fill, t};

/// What the owner can do to a project, in its menu's order (P6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    NewSession,
    NewTree,
    Pin,
    Reveal,
    Hide,
}

impl SessionsPanel {
    /// The tree as the search leaves it.
    pub(super) fn tree(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = Palette::of(cx);
        let query = self.search.read(cx).value().to_string();
        let mut tree = v_flex().gap(px(ROW_GAP));
        if !query.trim().is_empty() {
            let mut found = false;
            for (at, project) in self.shown_projects().into_iter().enumerate() {
                let hits = self.found_in(&project.folder, &query);
                if hits.is_empty() {
                    continue;
                }
                found = true;
                tree = tree.child(self.project_row(at, &project, true, &p, cx));
                let parts = self.parts(at, &project.folder, hits, true, cx);
                tree = tree.child(v_flex().gap(px(ROW_GAP)).pl(px(INDENT)).children(parts));
            }
            if self.finding.reads() {
                tree = tree.child(quiet_line(tr!(found_reading), &p));
            } else if !found && !self.finding.looks() {
                tree = tree.child(quiet_line(t().sessions_not_found, &p));
            }
            return tree.into_any_element();
        }
        for (at, project) in self.shown_projects().into_iter().enumerate() {
            let unfolded = self.unfolded(&project.folder);
            tree = tree.child(self.project_row(at, &project, unfolded, &p, cx));
            if unfolded {
                let listed = self.listed_of(&project.folder);
                let mut under = v_flex().gap(px(ROW_GAP)).pl(px(INDENT));
                if listed.is_empty() {
                    under = under.child(quiet_line(t().sessions_none, &p));
                }
                under = under.children(self.parts(at, &project.folder, listed, false, cx));
                tree = tree.child(under);
            }
        }
        tree.into_any_element()
    }

    /// The sessions of `project` whose name or conversation holds `query`.
    fn found_in(&self, project: &Path, query: &str) -> Vec<Entry> {
        let found = |entry: &Entry| {
            roster::finds(&entry.title, query) || self.finding.of(&entry.id).is_some()
        };
        let mut listed = self.listed_of(project);
        listed.retain(found);
        listed
    }

    /// Every session the search shows, as they stand under one another; none where nothing is looked for.
    pub(super) fn walked(&self, cx: &App) -> Vec<(PathBuf, String)> {
        let query = self.search.read(cx).value().to_string();
        if query.trim().is_empty() {
            return Vec::new();
        }
        let now = Utc::now();
        let mut walked = Vec::new();
        for project in self.shown_projects() {
            let mut hits = self.found_in(&project.folder, &query);
            hits.sort_by_key(|entry| roster::part(entry.pinned, entry.updated, now));
            walked.extend(hits.into_iter().map(|hit| (project.folder.clone(), hit.id)));
        }
        walked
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

    /// Whether `folder`'s sessions show: the open project's until the owner folds them, a gone one's he looks into.
    fn unfolded(&self, folder: &Path) -> bool {
        if self.project.as_deref() == Some(folder) {
            return !self.folded;
        }
        self.peeking.as_deref() == Some(folder)
    }

    /// A project's row: its fold's arrow, its name and how many sessions it holds; on hover a key for a new session in
    /// it. A click opens it — the open one's folds its sessions away, or back —; its menu does the rest (P6).
    fn project_row(
        &self,
        at: usize,
        project: &Project,
        unfolded: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let texts = t();
        let open = self.project.as_ref() == Some(&project.folder);
        let name = text::clean(&project.name());
        let count = self.count_of(&project.folder);
        let group = SharedString::from(format!("project-row-{at}"));
        let folder = project.folder.clone();
        let gone = project.gone;
        // What one of its sessions says is not folded away with them.
        let folded = (!unfolded).then(|| self.runs.state_in(&project.folder));
        let key = Key::icon_only(
            ("project-session-new", at),
            IconName::Plus,
            texts.session_new,
        )
        .small()
        .quiet();
        let new = if gone {
            // Nothing to start there: the key's room stays, so the counts stand in one line.
            div().flex_none().invisible().child(key.disabled(true))
        } else {
            let folder = folder.clone();
            div()
                .flex_none()
                .opacity(0.)
                .group_hover(group.clone(), |key| key.opacity(1.))
                .child(key.on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    cx.emit(Asked::NewIn(folder.clone()));
                })))
        };
        let clicked = folder.clone();
        let row = div()
            .id(("project", at))
            .debug_selector(move || format!("project-{at}"))
            .group(group)
            .role(Role::Button)
            .aria_label(
                [name.clone(), count.to_string()]
                    .into_iter()
                    .chain(folded.and_then(State::says).map(str::to_owned))
                    .collect::<Vec<_>>()
                    .join(", "),
            )
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(ROW_PAD_X))
            .py(px(ROW_PAD_Y))
            .rounded(px(ROW_ROUND))
            .cursor_pointer()
            .hover(|row| row.bg(p.well))
            .tooltip(tip(text::clean(&projects::shown_path(
                &project.folder,
                &self.home,
            ))))
            .on_click(cx.listener(move |panel, _, _, cx| {
                if panel.project.as_ref() == Some(&clicked) {
                    panel.folded = !panel.folded;
                    cx.notify();
                } else if gone {
                    // Nothing to open there: its sessions unfold, to be read.
                    panel.peeking = (!panel.unfolded(&clicked)).then(|| clicked.clone());
                    cx.notify();
                } else {
                    cx.emit(Asked::Project(clicked.clone()));
                }
            }))
            .child(
                div().text_color(p.quiet).child(
                    Icon::new(if unfolded {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .xsmall(),
                ),
            )
            .child(emblem(
                if gone {
                    IconName::FolderX
                } else {
                    IconName::Folder
                },
                open,
                p,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .text_color(p.ink)
                            .when(open, |name| name.font_weight(FontWeight::SEMIBOLD))
                            .child(name),
                    )
                    .when(gone, |name| {
                        name.child(div().text_xs().text_color(p.quiet).child(texts.lost_title))
                    }),
            )
            .children(folded.and_then(|state| state.sign(p)))
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(p.quiet)
                    .child(count.to_string()),
            )
            .child(new);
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
        if !open {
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
        let panel = cx.entity().downgrade();
        ContextMenu::new(SharedString::from(format!("project-menu-{at}")), row, items)
            .on_take(move |item, _, cx| {
                let Some(act) = acts.get(item) else {
                    return;
                };
                let folder = folder.clone();
                match act {
                    Act::NewSession => {
                        panel.update(cx, |_, cx| cx.emit(Asked::NewIn(folder))).ok();
                    }
                    Act::NewTree => {
                        panel
                            .update(cx, |_, cx| cx.emit(Asked::NewTree(folder)))
                            .ok();
                    }
                    Act::Pin => {
                        panel
                            .update(cx, |panel, cx| panel.pin_project(&folder, cx))
                            .ok();
                    }
                    Act::Reveal => cx.reveal_path(&folder),
                    Act::Hide => {
                        panel.update(cx, |panel, cx| panel.hide(folder, cx)).ok();
                    }
                }
            })
            .into_any_element()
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

/// A quiet line where a list has nothing to show.
fn quiet_line(says: &'static str, p: &Palette) -> AnyElement {
    div()
        .px(px(ROW_PAD_X))
        .py(px(ROW_PAD_Y))
        .text_sm()
        .text_color(p.quiet)
        .child(says)
        .into_any_element()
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
