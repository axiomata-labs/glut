//! The sessions' rows in the panel (S3–S9, P3–P5): in parts of time that fold, each with what can be done to it, and
//! what the search found in it.

use std::path::Path;

use chrono::{DateTime, Utc};
use glut_app::projects;
use glut_app::roster::{self, Entry, Part};
use glut_app::{tr, worktree};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{MenuItem, ShelfRow, ShelfWords};

use super::tree::{Drawn, Meant, session_key};
use super::{Asked, SessionsPanel, State, about, counted, open_in, part_name, titled};
use crate::find;
use crate::texts::{fill, t};
use crate::window::Where;

/// Over how many lines the part of a conversation stands that the search found.
const FOUND_LINES: usize = 2;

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

impl SessionsPanel {
    /// The sessions of `project` in their parts, each of which folds.
    pub(super) fn parts(
        &self,
        project: &Path,
        listed: Vec<Entry>,
        now: DateTime<Utc>,
        drawn: &mut Drawn,
        cx: &mut Context<Self>,
    ) -> Vec<ShelfRow> {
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
        let rows = parts.into_iter().map(|(part, entries)| {
            let open = self.folds.is_open(project, part, Some(part) == newest);
            self.part(project, part, entries, open, now, drawn, cx)
        });
        rows.collect()
    }

    /// A part of `project`'s sessions: its name and how many it holds. A click folds it, and the owner's choice is
    /// kept; its menu deletes the sessions in it that may go.
    #[expect(
        clippy::too_many_arguments,
        reason = "a part is drawn from its project's own lists"
    )]
    fn part(
        &self,
        project: &Path,
        part: Part,
        entries: Vec<Entry>,
        open: bool,
        now: DateTime<Utc>,
        drawn: &mut Drawn,
        cx: &mut Context<Self>,
    ) -> ShelfRow {
        let texts = t();
        let key = drawn.means(Meant::Part(project.to_path_buf(), part));
        let count = entries.len().to_string();
        let ids = self.deletable(&entries);
        let rows = if open {
            let rows = entries.into_iter();
            rows.map(|entry| self.session_row(entry, project, now, drawn, cx))
                .collect()
        } else {
            let ids = entries.iter().map(|entry| entry.id.as_str());
            self.folded_away(project, ids, drawn)
        };
        let row = ShelfRow::group(key, part_name(part, texts), rows)
            .note(count)
            .open(open);
        if ids.is_empty() {
            return row;
        }
        let count = counted(ids.len());
        let item = MenuItem::new(fill(texts.group_delete, &[("count", &count)]))
            .icon(IconName::Trash)
            .grave();
        let panel = cx.entity().downgrade();
        row.menu([item], move |_, _, cx| {
            let asked = (ids.clone(), count.clone());
            panel
                .update(cx, |panel, cx| {
                    panel.asking = Some(asked);
                    cx.notify();
                })
                .ok();
        })
    }

    /// What a closed row holds of the sessions `ids`: those that stand for all of them ([`super::Runs::stand_in`]). The rest
    /// would only be counted.
    pub(super) fn folded_away<'a>(
        &self,
        project: &Path,
        ids: impl Iterator<Item = &'a str> + Clone,
        drawn: &mut Drawn,
    ) -> Vec<ShelfRow> {
        let rows = self.runs.stand_in(ids).into_iter().map(|(id, state)| {
            let key = drawn.means(Meant::Session {
                id: id.to_owned(),
                project: project.to_path_buf(),
            });
            marked(ShelfRow::new(key, SharedString::default()), state)
        });
        rows.collect()
    }

    /// A session's row: how it stands, its name — and under it when it was worked in, the branch of its worktree, who
    /// else has it open and what the search found in it. The rest stands in its tip; a bin at its end deletes it, and
    /// its menu does the rest.
    pub(super) fn session_row(
        &self,
        entry: Entry,
        project: &Path,
        now: DateTime<Utc>,
        drawn: &mut Drawn,
        cx: &mut Context<Self>,
    ) -> ShelfRow {
        let texts = t();
        let shown = self.runs.shown.as_ref();
        let chosen = shown.is_some_and(|shown| shown.id == entry.id);
        let other = entry
            .open
            .filter(|holder| !chosen && holder.pid != std::process::id())
            .map(|holder| open_in(holder.by, texts));
        let found = self.finding.of(&entry.id);
        let snippet = found.and_then(|hit| hit.snippet.clone());
        let more = found.filter(|hit| hit.more > 0);
        let more = more.map(|hit| tr!(found_more, count = hit.more).to_string());
        let title = titled(&entry);
        let tip = about(&entry, &title);
        let key = drawn.means(Meant::Session {
            id: entry.id.clone(),
            project: project.to_path_buf(),
        });
        let when = ShelfWords::new(projects::ago(entry.updated, now));
        let branch = entry.branch.clone();
        let branch = branch.map(|name| ShelfWords::new(name).icon(IconName::GitBranch));
        let line = [when].into_iter().chain(more.map(ShelfWords::new));
        let row = ShelfRow::new(key, title)
            .line(line.chain(branch))
            .when_some(other, |row, says| row.line([ShelfWords::new(says)]))
            .when_some(snippet, |row, snippet| {
                let sought = find::any_of(self.finding.words(), &snippet);
                row.passage(ShelfWords::new(snippet).lit(sought), FOUND_LINES)
            })
            .tip(tip);
        let row = marked(row, self.runs.state_of(&entry.id));
        // Neither a pinned one nor one open elsewhere shows the bin (P4): those stay.
        let row = if entry.pinned || other.is_some() {
            row
        } else {
            let (panel, id) = (cx.entity().downgrade(), entry.id.clone());
            row.key(IconName::Trash, texts.session_delete, move |_, cx| {
                let asked = Asked::Delete(vec![id.clone()]);
                panel.update(cx, |_, cx| cx.emit(asked)).ok();
            })
        };
        self.with_menu(row, entry, project, chosen, cx)
    }

    /// What the owner can do to the session of `entry` now, `chosen` being the window's own.
    fn acts(&self, entry: &Entry, chosen: bool) -> Vec<Act> {
        let seen = self.runs.beside.contains(&entry.id);
        // A worktree of the owner's own making is theirs alone to take over or remove.
        let tree =
            entry.branch.is_some() && entry.there && worktree::is_ours(&self.home, &entry.cwd);
        let there = |act: &Act| match act {
            Act::Stop => self.runs.stops(&entry.id),
            Act::Close => self.runs.closes(&entry.id),
            Act::There(_) => !chosen && !seen,
            Act::NewHere | Act::TakeTree | Act::DropTree => tree,
            _ => true,
        };
        ACTS.into_iter().filter(there).collect()
    }

    /// `row` with what can be done to the session of `entry`, `chosen` being the window's own.
    fn with_menu(
        &self,
        row: ShelfRow,
        entry: Entry,
        project: &Path,
        chosen: bool,
        cx: &mut Context<Self>,
    ) -> ShelfRow {
        let texts = t();
        let acts = self.acts(&entry, chosen);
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
        let panel = cx.entity().downgrade();
        let (id, pinned, cwd, of) = (entry.id, entry.pinned, entry.cwd, project.to_owned());
        row.menu(items, move |item, _, cx| {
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
    }

    /// The key of the window's own session, where `drawn` holds a row of it.
    pub(super) fn own_row(&self, drawn: &Drawn) -> Option<SharedString> {
        let shown = self.runs.shown.as_ref()?;
        Some(session_key(&shown.id)).filter(|key| drawn.meant.contains_key(key))
    }
}

/// `row` with the sign of a session that stands so.
fn marked(row: ShelfRow, state: State) -> ShelfRow {
    match (state.mark(), state.says()) {
        (Some(mark), Some(says)) => row.mark(mark, says),
        _ => row,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use chrono::Utc;
    use glut_app::roster::Entry;
    use gpui_kit::TestAppContext;

    use super::super::{Runs, Shown, State};
    use super::{Act, SessionsPanel, Where};

    #[gpui_kit::test]
    fn a_sessions_menu_offers_what_can_be_done_to_it_now(cx: &mut TestAppContext) {
        let home = std::env::temp_dir().join(format!("glut-gui-acts-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        std::fs::create_dir_all(&home).expect("a scratch home");
        cx.update(gpui_kit::init);
        let window = cx.add_window(|window, cx| SessionsPanel::new(home.clone(), window, cx));
        let entry = Entry {
            id: "a".into(),
            title: "a".into(),
            cwd: home.clone(),
            there: true,
            branch: Some("theirs".into()),
            updated: Utc::now(),
            provider: String::new(),
            model: String::new(),
            cost: None,
            pinned: false,
            open: None,
        };
        let always = [Act::Rename, Act::Pin, Act::Delete];
        let beside = [Act::There(Where::Beside), Act::There(Where::Under)];
        let run = Shown {
            id: "a".into(),
            title: "a".into(),
            project: Some(Path::new("/x").into()),
            cwd: home.clone(),
            updated: Utc::now(),
            state: State::Working,
            job: false,
            stops: true,
            closes: true,
        };
        window
            .update(cx, |panel, _, _| {
                // The worktree is the owner's own: Glut neither takes it over nor removes it.
                assert_eq!(panel.acts(&entry, false), [&beside[..], &always].concat());
                assert_eq!(panel.acts(&entry, true), always);
                panel.runs = Runs {
                    behind: vec![run],
                    beside: vec!["a".into()],
                    ..Runs::default()
                };
                let runs = [&[Act::Stop, Act::Close][..], &always].concat();
                assert_eq!(panel.acts(&entry, false), runs, "in sight already");
            })
            .expect("a window");
        std::fs::remove_dir_all(&home).ok();
    }
}
