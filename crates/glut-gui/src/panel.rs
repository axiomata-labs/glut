//! The sessions' panel (glut-gui S2–S6), left of the conversation: the open project's name, a key for a new session, a
//! search, and the project's sessions in one list by time. It shows and marks them — names, pins, a deletion that can
//! be undone —; opening one is the window's, which it asks ([`Asked`]). After Lohe's side bar.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Utc};
use glut_app::held::{self, By};
use glut_app::marks::Marks;
use glut_app::moved::{self, Lost};
use glut_app::roster::{self, Entry, Part};
use glut_app::store::Session;
use glut_app::{projects, text, tr};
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

use crate::live::{ENDING_LOOK, ENDING_WAIT};
use crate::lost;
use crate::menus;
use crate::texts::{Texts, fill, t};

/// The room between the panel's parts, px; around them the slab leaves its own.
const GAP: f32 = 10.;
/// The panel's narrowest, and its width until the owner pulls it, px.
const MIN: f32 = 200.;
const WIDTH: f32 = 260.;
/// A row, px: as Lohe's lists draw theirs.
const ROW_PAD_X: f32 = 10.;
const ROW_PAD_Y: f32 = 6.;
const ROW_ROUND: f32 = 8.;
const ROW_GAP: f32 = 2.;
/// The room over a part's name, px.
const PART_TOP: f32 = 10.;
/// The dot of a session at work, px.
const DOT: f32 = 7.;
/// How often a deleted session looks whether its hint, which offers to undo, still stands.
const HINT_LOOK: Duration = Duration::from_secs(1);

/// What the panel asks of its window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// The session of this id opened.
    Open(String),
    /// A new session.
    New,
    /// Another project.
    Projects,
    /// The name of this session changed: a double click, where the window has no question of its own open.
    Rename(String),
    /// This session deleted: the window leaves it first, where it is the one it shows.
    Delete(String),
}

impl EventEmitter<Asked> for SessionsPanel {}

/// How the session in the window stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Resting,
    Working,
    /// A question waits for the owner.
    Waiting,
}

/// The session in the window: it stands in the list from its first message on, before it has a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub id: String,
    pub title: String,
    pub cwd: PathBuf,
    pub updated: DateTime<Utc>,
    pub state: State,
}

/// What the owner can do to a session, in its menu's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    Rename,
    Pin,
    Delete,
}

const ACTS: [Act; 3] = [Act::Rename, Act::Pin, Act::Delete];

/// The panel.
pub struct SessionsPanel {
    home: PathBuf,
    project: Option<PathBuf>,
    entries: Vec<Entry>,
    /// The gone folders of the project's name, whose sessions may be its own from before it moved.
    lost: Vec<Lost>,
    /// The owner's marks as last read: the window's own session has some before it has a file.
    marks: Marks,
    shown: Option<Shown>,
    /// The branch of the window's own session, where it works in a worktree.
    branch: Option<String>,
    search: Entity<InputState>,
    /// The session being renamed, the field of its name, and why its last name was not kept.
    renaming: Option<String>,
    name: Entity<InputState>,
    failed: Option<String>,
    /// Sessions deleted whose hint still offers to undo: off the list, their files there until the hint goes.
    going: HashMap<String, Task<()>>,
    /// The list being read; a newer reading replaces it.
    reading: Option<Task<()>>,
    _searching: Subscription,
    _naming: Subscription,
}

impl SessionsPanel {
    pub fn new(home: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t().sessions_search));
        let name = cx.new(|cx| InputState::new(window, cx));
        Self {
            home,
            project: None,
            entries: Vec::new(),
            lost: Vec::new(),
            marks: Marks::default(),
            shown: None,
            branch: None,
            _searching: cx.observe(&search, |_, _, cx| cx.notify()),
            _naming: cx.subscribe(&name, |panel, _, event: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    panel.take_name(cx);
                }
            }),
            search,
            renaming: None,
            name,
            failed: None,
            going: HashMap::new(),
            reading: None,
        }
    }

    /// Shows the sessions of `project` from now on.
    pub fn of(&mut self, project: PathBuf, cx: &mut Context<Self>) {
        if self.project.as_ref() != Some(&project) {
            self.project = Some(project);
            self.entries.clear();
            self.lost.clear();
            self.renaming = None;
        }
        self.refresh(cx);
    }

    /// Reads the list anew, off the window's thread: another Glut may have changed it.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(project) = self.project.clone() else {
            return;
        };
        let home = self.home.clone();
        let read = cx.background_spawn(async move {
            (
                roster::of(&home, &project),
                Marks::load(&home),
                moved::of_name(&home, &project),
            )
        });
        self.reading = Some(cx.spawn(async move |this, cx| {
            let (entries, marks, lost) = read.await;
            this.update(cx, |panel, cx| {
                panel.entries = entries;
                panel.marks = marks;
                panel.lost = lost;
                cx.notify();
            })
            .ok();
        }));
    }

    /// The session in the window, as it stands now.
    pub fn show(&mut self, shown: Option<Shown>, cx: &mut Context<Self>) {
        if self.shown != shown {
            let before = self.shown.as_ref().map(|shown| &shown.id);
            if before != shown.as_ref().map(|shown| &shown.id) {
                self.branch = shown
                    .as_ref()
                    .and_then(|shown| projects::of(&shown.cwd, &self.home).branch);
            }
            self.shown = shown;
            cx.notify();
        }
    }

    /// Whether the keys go to one of the panel's fields: then none of them is a card's.
    pub fn takes_keys(&self, window: &Window, cx: &App) -> bool {
        self.renaming.is_some()
            || [&self.search, &self.name]
                .into_iter()
                .any(|field| field.focus_handle(cx).is_focused(window))
    }

    #[cfg(test)]
    pub fn focus_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.focus_handle(cx).focus(window, cx);
    }

    /// The sessions as the list shows them: the kept ones but those just deleted, and the window's own.
    fn listed(&self) -> Vec<Entry> {
        let mut listed: Vec<Entry> = self
            .entries
            .iter()
            .filter(|entry| !self.going.contains_key(&entry.id))
            .cloned()
            .collect();
        if let Some(shown) = &self.shown
            && !shown.title.is_empty()
            && !listed.iter().any(|entry| entry.id == shown.id)
        {
            listed.insert(
                0,
                Entry {
                    id: shown.id.clone(),
                    title: text::clean(self.marks.name_of(&shown.id).unwrap_or(&shown.title)),
                    cwd: shown.cwd.clone(),
                    there: true,
                    branch: self.branch.as_deref().map(text::clean),
                    updated: shown.updated,
                    provider: String::new(),
                    model: String::new(),
                    cost: None,
                    pinned: self.marks.is_pinned(&shown.id),
                    open: None,
                },
            );
        }
        listed
    }

    /// The name of the session `id`.
    fn title_of(&self, id: &str) -> String {
        self.listed()
            .iter()
            .find(|entry| entry.id == id)
            .map(titled)
            .unwrap_or_default()
    }

    /// Opens the dialog with the name of the session `id`.
    pub fn rename(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.listed().into_iter().find(|entry| entry.id == id) else {
            return;
        };
        let title = entry.title;
        self.failed = None;
        self.renaming = Some(id);
        self.name
            .update(cx, |field, cx| field.set_value(title, window, cx));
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

    /// Takes the session `id` off the list, with a hint that offers to undo; its files go when the hint does.
    pub fn delete(&mut self, id: String, cx: &mut Context<Self>) {
        // The hint holds it: as long as that can be pressed, the session can come back.
        let hint = Rc::new(());
        let stands = Rc::downgrade(&hint);
        let panel = cx.entity().downgrade();
        let back = id.clone();
        let title = self.title_of(&id);
        let toast = Toast::new(fill(t().session_deleted, &[("title", &title)]), t().dismiss).key(
            t().undo,
            move |_, cx| {
                let _held = &hint;
                panel
                    .update(cx, |panel, cx| {
                        panel.going.remove(&back);
                        cx.notify();
                    })
                    .ok();
            },
        );
        show_toast(toast, cx);
        let gone = id.clone();
        let task = cx.spawn(async move |this, cx| {
            while Weak::strong_count(&stands) > 0 {
                cx.background_executor().timer(HINT_LOOK).await;
            }
            let Ok(home) = this.read_with(cx, |panel, _| panel.home.clone()) else {
                return;
            };
            let id = gone.clone();
            let background = cx.background_executor().clone();
            let deleted = cx
                .background_spawn(async move {
                    // Left a moment ago, its turn may still be ending here, and is written once more.
                    let until = Instant::now() + ENDING_WAIT;
                    while ours(&home, &id) && Instant::now() < until {
                        background.timer(ENDING_LOOK).await;
                    }
                    Session::delete(&home, &id, &[])
                })
                .await;
            this.update(cx, |panel, cx| {
                match deleted {
                    Ok(_) => panel.entries.retain(|entry| entry.id != gone),
                    // It shows again: why, the owner is told.
                    Err(reason) => grave(text::clean(&reason), cx),
                }
                panel.refresh(cx);
                // Last: it is this task, which ends with it.
                panel.going.remove(&gone);
            })
            .ok();
        });
        self.going.insert(id, task);
        cx.notify();
    }

    /// The window goes, its sessions ended: what the owner deleted goes now, its hint with it.
    pub fn delete_now(&mut self) {
        for (id, _) in self.going.drain() {
            if let Err(reason) = Session::delete(&self.home, &id, &[]) {
                eprintln!("glut-gui: {reason}");
            }
        }
    }

    /// Whether the session `id` is open in another program.
    pub fn elsewhere(&self, id: &str) -> bool {
        held::holder(&self.home, id).is_some_and(|holder| holder.pid != std::process::id())
    }

    /// The panel as a slab beside the page, `folded` or open; `on_fold` is told what its tab asks.
    pub fn side(
        panel: &Entity<Self>,
        folded: bool,
        on_fold: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Slab {
        Slab::new("sessions", panel.clone())
            .min(MIN)
            .grow(0.)
            .width(Some(WIDTH))
            .folds(t().page_sessions)
            .folded(folded)
            .on_fold(on_fold)
    }

    /// The panel's head: the project's name, which goes to the projects, and the key for a new session.
    fn head(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self
            .project
            .as_ref()
            .and_then(|project| project.file_name())
            .map(|name| text::clean(&name.to_string_lossy()))
            .unwrap_or_default();
        h_flex()
            .gap(px(GAP))
            .child(
                div().flex_1().min_w_0().child(
                    Key::new("sessions-project", name)
                        .quiet()
                        .icon(IconName::FolderOpen)
                        .tooltip(t().projects_other)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(Asked::Projects))),
                ),
            )
            .child(
                Key::icon_only("session-new", IconName::Plus, t().session_new)
                    .quiet()
                    .tooltip(t().session_new)
                    .tooltip_keys(menus::NEW_SESSION)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Asked::New))),
            )
    }

    /// A session's row: a dot while it works or waits, its name — and under it when it was worked in, the branch of
    /// its worktree, and who else has it open. The rest stands in its tip; a right click opens its menu.
    fn row(
        &self,
        entry: Entry,
        now: DateTime<Utc>,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let texts = t();
        let chosen = self.shown.as_ref().filter(|shown| shown.id == entry.id);
        let state = chosen.map_or(State::Resting, |shown| shown.state);
        let chosen = chosen.is_some();
        let other = entry
            .open
            .filter(|holder| !chosen && holder.pid != std::process::id())
            .map(|holder| open_in(holder.by, texts));
        let title = titled(&entry);
        let when = projects::ago(entry.updated, now);
        let dot = match state {
            State::Resting => None,
            State::Working => Some((p.accent, texts.session_working)),
            State::Waiting => Some((p.warning, texts.session_waiting)),
        };
        let spoken = std::iter::once(title.as_str())
            .chain(dot.map(|(_, says)| says))
            .chain(other)
            .chain([when.as_str()])
            .collect::<Vec<_>>()
            .join(", ");
        let ink = if chosen { p.chosen_ink } else { p.ink };
        let id = entry.id.clone();
        let row = div()
            .id(SharedString::from(format!("session-{id}")))
            .debug_selector({
                let id = id.clone();
                move || format!("session-{id}")
            })
            .role(Role::Button)
            .aria_label(spoken)
            .tab_index(0)
            .px(px(ROW_PAD_X))
            .py(px(ROW_PAD_Y))
            .rounded(px(ROW_ROUND))
            .cursor_pointer()
            .when(chosen, |row| row.bg(p.chosen))
            .when(!chosen, |row| row.hover(|row| row.bg(p.well)))
            .focus_visible(|row| row.bg(p.well))
            .tooltip(tip(about(&entry, &title)))
            .on_click(cx.listener(move |_, event: &ClickEvent, _, cx| {
                cx.emit(if event.click_count() == 2 {
                    Asked::Rename(id.clone())
                } else {
                    Asked::Open(id.clone())
                });
            }))
            .child(
                h_flex()
                    .gap(px(6.))
                    .when_some(dot, |row, (hue, _)| {
                        row.child(div().flex_none().size(px(DOT)).rounded_full().bg(hue))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(ink)
                            .when(chosen, |name| name.font_weight(FontWeight::SEMIBOLD))
                            .child(title),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(if chosen { p.chosen_ink } else { p.quiet })
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(div().flex_none().child(when))
                            .children(
                                entry
                                    .branch
                                    .clone()
                                    .map(|branch| under_line(Some(IconName::GitBranch), branch)),
                            ),
                    )
                    .children(other.map(|says| under_line(None, says.to_owned()))),
            );
        let items = ACTS.map(|act| match act {
            Act::Rename => MenuItem::new(texts.session_rename).icon(IconName::Pencil),
            Act::Pin if entry.pinned => MenuItem::new(texts.session_unpin).icon(IconName::PinOff),
            Act::Pin => MenuItem::new(texts.session_pin).icon(IconName::Pin),
            Act::Delete => MenuItem::new(texts.session_delete)
                .icon(IconName::Trash)
                .grave()
                .divided(),
        });
        let panel = cx.entity().downgrade();
        let (id, pinned) = (entry.id, entry.pinned);
        ContextMenu::new(SharedString::from(format!("session-menu-{id}")), row, items)
            .on_take(move |item, _, cx| {
                let Some(act) = ACTS.get(item) else {
                    return;
                };
                panel
                    .update(cx, |panel, cx| match act {
                        Act::Rename => cx.emit(Asked::Rename(id.clone())),
                        Act::Pin => panel.pin(&id, !pinned, cx),
                        Act::Delete => cx.emit(Asked::Delete(id.clone())),
                    })
                    .ok();
            })
            .into_any_element()
    }

    /// What the project's former folder still holds, at the list's end, with the key that brings it over.
    fn left_behind(&self, p: &Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(project) = &self.project else {
            return Vec::new();
        };
        let rows = self.lost.iter().enumerate().map(|(at, gone)| {
            let says = fill(
                t().moved_from,
                &[
                    ("count", &lost::counted(gone.sessions)),
                    ("folder", &lost::shown(&gone.folder, &self.home)),
                ],
            );
            let (from, to) = (gone.folder.clone(), project.clone());
            v_flex()
                .gap(px(ROW_PAD_Y))
                .items_start()
                .debug_selector(move || format!("left-behind-{at}"))
                .px(px(ROW_PAD_X))
                .pt(px(PART_TOP))
                .child(div().text_xs().text_color(p.quiet).child(says))
                .child(
                    Key::new(("sessions-take-over", at), t().moved_from_key).on_click(cx.listener(
                        move |panel, _, _, cx| {
                            let this = cx.entity().downgrade();
                            let then = Rc::new(move |cx: &mut App| {
                                this.update(cx, |panel, cx| panel.refresh(cx)).ok();
                            });
                            let home = panel.home.clone();
                            lost::take_over(home, from.clone(), to.clone(), then, cx);
                        },
                    )),
                )
                .into_any_element()
        });
        rows.collect()
    }

    /// The sessions the search leaves, under the names of the list's parts.
    fn list(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let query = self.search.read(cx).value().to_string();
        let all = self.listed();
        let none = all.is_empty();
        let now = Utc::now();
        let mut found: Vec<(Part, Entry)> = all
            .into_iter()
            .filter(|entry| roster::finds(&entry.title, &query))
            .map(|entry| (roster::part(entry.pinned, entry.updated, now), entry))
            .collect();
        if found.is_empty() {
            let says = if none {
                t().sessions_none
            } else {
                t().sessions_not_found
            };
            return div()
                .px(px(ROW_PAD_X))
                .text_sm()
                .text_color(p.quiet)
                .child(says)
                .into_any_element();
        }
        // Stable: within a part the newest stay first.
        found.sort_by_key(|(part, _)| *part);
        let mut last = None;
        let mut list = v_flex().gap(px(ROW_GAP));
        for (part, entry) in found {
            if last.replace(part) != Some(part) {
                list = list.child(
                    div()
                        .px(px(ROW_PAD_X))
                        .pt(px(PART_TOP))
                        .text_xs()
                        .text_color(p.quiet)
                        .child(part_name(part, t())),
                );
            }
            list = list.child(self.row(entry, now, p, cx));
        }
        list.into_any_element()
    }

    /// The dialog of a session's name, while it is open: the window lays it over everything.
    pub fn dialog(panel: &Entity<Self>, cx: &App) -> Option<AnyElement> {
        let this = panel.read(cx);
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::of(cx);
        let searched = !self.search.read(cx).value().is_empty();
        let list = v_flex()
            .child(self.list(&p, cx))
            .when(!searched, |list| list.children(self.left_behind(&p, cx)));
        v_flex()
            .size_full()
            .gap(px(GAP))
            .child(self.head(cx))
            .child(SearchField::new(&self.search, t().sessions_search))
            .child(div().flex_1().min_h_0().child(ScrollArea::new(
                "sessions-list",
                t().page_sessions,
                list,
            )))
    }
}

/// Says that something failed, over the window.
pub fn grave(says: impl Into<SharedString>, cx: &mut App) {
    show_toast(Toast::new(says, t().dismiss).grave(), cx);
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

fn part_name(part: Part, texts: &Texts) -> &'static str {
    match part {
        Part::Pinned => texts.part_pinned,
        Part::Today => texts.part_today,
        Part::Yesterday => texts.part_yesterday,
        Part::Week => texts.part_week,
        Part::Older => texts.part_older,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use glut_app::held::{By, Held};
    use glut_app::marks::Marks;
    use glut_app::store::Session;
    use gpui_kit::{AppContext as _, Entity, TestAppContext, VisualTestContext, WindowOptions};

    use super::{Asked, SessionsPanel};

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
        panel.update(cx, |panel, cx| panel.of(project.clone(), cx));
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
        panel.update(cx, |panel, cx| panel.delete(ids[1].clone(), cx));
        cx.run_until_parked();
        assert_eq!(listed(cx), ["one"]);
        assert!(Session::load(&home, &ids[1]).is_ok(), "its hint stands");
        // Undone: as the hint's key does it.
        panel.update(cx, |panel, _| panel.going.remove(&ids[1]));
        assert_eq!(listed(cx), ["two", "one"]);
        panel.update(cx, |panel, cx| panel.delete(ids[1].clone(), cx));
        cx.executor().advance_clock(Duration::from_secs(30));
        cx.run_until_parked();
        assert!(Session::load(&home, &ids[1]).is_err(), "gone with its hint");
        assert_eq!(listed(cx), ["first"]);
        // The window closes while a hint stands.
        panel.update(cx, |panel, cx| {
            panel.delete(ids[0].clone(), cx);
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
        panel.update(cx, |panel, cx| panel.of(project, cx));
        cx.run_until_parked();
        panel.update(cx, |panel, cx| panel.delete(id.clone(), cx));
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
    fn a_project_offers_the_sessions_of_its_former_folder(cx: &mut TestAppContext) {
        let home = std::env::temp_dir().join(format!("glut-gui-former-{}", std::process::id()));
        std::fs::remove_dir_all(&home).ok();
        std::fs::create_dir_all(&home).expect("a scratch home");
        let home = home.canonicalize().expect("a real folder");
        let (old, new) = (home.join("old/app"), home.join("new/app"));
        std::fs::create_dir_all(&old).expect("a scratch project");
        std::fs::create_dir_all(home.join("new")).expect("a scratch folder");
        let mut session = Session::new(&old, "p", "m");
        session.title = "one".into();
        session.conversation = vec![glut::Message::user("one")];
        session.save(&home).expect("kept");
        std::fs::rename(&old, &new).expect("moved");
        let (panel, cx) = opened(&home, cx);
        panel.update(cx, |panel, cx| panel.of(new.clone(), cx));
        cx.run_until_parked();
        let count = |cx: &mut VisualTestContext| {
            panel.read_with(cx, |panel, _| (panel.listed().len(), panel.lost.len()))
        };
        assert_eq!(count(cx), (0, 1));
        let row = cx.debug_bounds("left-behind-0").expect("its offer");
        // Its key stands at the offer's lower left.
        let key = gpui_kit::point(
            row.left() + gpui_kit::px(30.),
            row.bottom() - gpui_kit::px(8.),
        );
        cx.simulate_click(key, gpui_kit::Modifiers::default());
        cx.run_until_parked();
        assert_eq!(count(cx), (1, 0));
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn a_click_on_a_row_asks_for_its_session(cx: &mut TestAppContext) {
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
        panel.update(cx, |panel, cx| panel.of(project, cx));
        cx.run_until_parked();
        let selector: &'static str = format!("session-{}", session.id).leak();
        let row = cx.debug_bounds(selector).expect("its row");
        cx.simulate_click(row.center(), gpui_kit::Modifiers::default());
        assert_eq!(*asked.borrow(), [Asked::Open(session.id)]);
        std::fs::remove_dir_all(&home).ok();
    }
}
