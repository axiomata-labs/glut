//! The running sessions as the panel shows them (S4, S9): how each stands — by a sign of its own, never by its colour
//! alone — at its row, at the head of a folded part and at a folded project.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use glut_app::text;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::*;
use schimmer::parts::ShelfMark;
use schimmer::shell::Palette;

use super::{Entry, SessionsPanel};
use crate::texts::t;

/// The dot of a session at work, px, and the room every sign takes: names under one another stay in line.
const DOT: f32 = 7.;
const SIGN: f32 = 12.;

/// How a running session stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Resting,
    Working,
    /// A question waits for the owner, or something they wrote.
    Waiting,
    /// It ended behind the window, and the owner has not looked at it since.
    Done {
        well: bool,
    },
    /// Its agent has done its turn, and left a command running.
    Serving,
    /// It runs a loop, and rests until the next round.
    Looping,
}

impl State {
    /// The one that wants the owner most comes first.
    pub fn rank(self) -> u8 {
        match self {
            Self::Waiting => 0,
            Self::Done { well: false } => 1,
            Self::Done { well: true } => 2,
            Self::Working => 3,
            Self::Serving => 4,
            Self::Looping => 5,
            Self::Resting => 6,
        }
    }

    /// In words; nothing for one at rest.
    pub fn says(self) -> Option<&'static str> {
        let texts = t();
        match self {
            Self::Resting => None,
            Self::Working => Some(texts.session_working),
            Self::Waiting => Some(texts.session_waiting),
            Self::Done { well: true } => Some(texts.session_done),
            Self::Done { well: false } => Some(texts.session_failed),
            Self::Serving => Some(texts.session_job),
            Self::Looping => Some(texts.session_loops),
        }
    }

    /// Its sign before a row of the shelf, the same as [`Self::sign`] elsewhere; none for one at rest.
    pub fn mark(self) -> Option<ShelfMark> {
        Some(match self {
            Self::Resting => return None,
            Self::Working => ShelfMark::Working,
            Self::Waiting => ShelfMark::Waiting,
            Self::Done { well: true } => ShelfMark::Done,
            Self::Done { well: false } => ShelfMark::Failed,
            Self::Serving => ShelfMark::Serving,
            Self::Looping => ShelfMark::Resting,
        })
    }

    /// Its sign: a dot while it works, a ring while a command of it runs, else a small icon; nothing for one at rest.
    pub fn sign(self, p: &Palette) -> Option<AnyElement> {
        let icon = |icon, hue: Hsla| Icon::new(icon).xsmall().text_color(hue).into_any_element();
        let sign = match self {
            Self::Resting => return None,
            Self::Working => div()
                .size(px(DOT))
                .rounded_full()
                .bg(p.accent)
                .into_any_element(),
            Self::Serving => div()
                .size(px(DOT))
                .rounded_full()
                .border_1()
                .border_color(p.quiet)
                .into_any_element(),
            Self::Looping => icon(IconName::Repeat, p.quiet),
            Self::Waiting => icon(IconName::CircleQuestionMark, p.warning),
            Self::Done { well: true } => icon(IconName::CircleCheck, p.success),
            Self::Done { well: false } => icon(IconName::CircleX, p.danger),
        };
        Some(
            div()
                .flex_none()
                .min_w(px(SIGN))
                .flex()
                .items_center()
                .justify_center()
                .child(sign)
                .into_any_element(),
        )
    }
}

/// A running session: it stands in the list from its first message on, before it has a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub id: String,
    pub title: String,
    pub project: Option<PathBuf>,
    pub cwd: PathBuf,
    pub updated: DateTime<Utc>,
    pub state: State,
    /// A command its agent left running.
    pub job: bool,
    /// Something in it can be stopped: a turn, or a command of the owner's own.
    pub stops: bool,
    /// It runs, and can be ended.
    pub closes: bool,
}

/// How a session ended behind the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    pub project: PathBuf,
    pub well: bool,
}

/// The window's sessions as they stand now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Runs {
    /// The one in the window, running or not.
    pub shown: Option<Shown>,
    /// Those that go on behind it.
    pub behind: Vec<Shown>,
    /// Those of them that stand in sight beside it.
    pub beside: Vec<String>,
    /// How those ended that the owner has not looked at since, by their ids.
    pub ended: HashMap<String, Ended>,
}

impl Runs {
    /// How the session `id` stands.
    pub fn state_of(&self, id: &str) -> State {
        let one = self.one(id);
        let state = one.map_or(State::Resting, |one| one.state);
        match (state, self.ended.get(id)) {
            (State::Resting, Some(ended)) => State::Done { well: ended.well },
            (State::Resting, None) if one.is_some_and(|one| one.job) => State::Serving,
            (state, _) => state,
        }
    }

    fn one(&self, id: &str) -> Option<&Shown> {
        let mut all = self.shown.iter().chain(&self.behind);
        all.find(|one| one.id == id)
    }

    /// The projects of the sessions behind the window.
    pub(super) fn projects(&self) -> impl Iterator<Item = &Path> {
        self.behind.iter().filter_map(|one| one.project.as_deref())
    }

    /// Whether the session `id` can be stopped from its row.
    pub fn stops(&self, id: &str) -> bool {
        self.one(id).is_some_and(|one| one.stops)
    }

    /// Whether the session `id` runs here, and can be ended from its row.
    pub fn closes(&self, id: &str) -> bool {
        self.one(id).is_some_and(|one| one.closes)
    }

    /// Those with a message that belong to `project`.
    fn of<'a>(&'a self, project: &'a Path) -> impl Iterator<Item = &'a Shown> {
        self.shown
            .iter()
            .chain(&self.behind)
            .filter(move |one| !one.title.is_empty() && one.project.as_deref() == Some(project))
    }

    /// The running sessions of `project`, and those that ended there unseen.
    pub(super) fn ids_in<'a>(&'a self, project: &'a Path) -> impl Iterator<Item = &'a str> {
        let ended = self.ended.iter();
        let ended = ended.filter(move |(_, ended)| ended.project == project);
        let running = self.of(project).map(|one| one.id.as_str());
        running.chain(ended.map(|(id, _)| id.as_str()))
    }

    /// Which of the sessions `ids` stand for all of them while they are folded away: the one that wants the owner most,
    /// with how it stands, and the window's own, which makes the closed row the one that holds it. That one is told as
    /// at rest: a closed row shows a single sign, and picks it in an order of its own.
    pub(super) fn stand_in<'a>(
        &self,
        ids: impl Iterator<Item = &'a str> + Clone,
    ) -> Vec<(&'a str, State)> {
        let first = ids.clone().min_by_key(|id| self.state_of(id).rank());
        let shown = self.shown.as_ref().map(|shown| shown.id.as_str());
        let own = ids.into_iter().find(|id| Some(*id) == shown);
        let own = own.filter(|own| Some(*own) != first);
        let first = first.map(|id| (id, self.state_of(id)));
        let own = own.map(|id| (id, State::Resting));
        first.into_iter().chain(own).collect()
    }

    /// How the sessions of `project` stand, by the one that wants the owner most.
    #[cfg(test)]
    pub fn state_in(&self, project: &Path) -> State {
        let ids: Vec<&str> = self.ids_in(project).collect();
        let first = self.stand_in(ids.into_iter()).into_iter().next();
        first.map_or(State::Resting, |(_, state)| state)
    }
}

impl SessionsPanel {
    /// The running sessions of `project` that no file lists yet: `kept` are those it has.
    pub(super) fn unlisted<'a>(
        &'a self,
        project: &'a Path,
        kept: &'a [Entry],
    ) -> impl Iterator<Item = &'a Shown> {
        self.runs.of(project).filter(|one| {
            !self.going.contains(&one.id) && !kept.iter().any(|entry| entry.id == one.id)
        })
    }

    /// A running session as the list shows it before it has a file.
    pub(super) fn running(&self, one: &Shown) -> Entry {
        let branch = self.branches.get(&one.id).cloned().flatten();
        Entry {
            id: one.id.clone(),
            title: self.named(&one.id, &one.title),
            cwd: one.cwd.clone(),
            there: true,
            branch: branch.as_deref().map(text::clean),
            updated: one.updated,
            provider: String::new(),
            model: String::new(),
            cost: None,
            pinned: self.marks.is_pinned(&one.id),
            open: None,
        }
    }

    /// What the session `id` is called: by the owner, else by its `title`.
    pub fn named(&self, id: &str, title: &str) -> String {
        text::clean(self.marks.name_of(id).unwrap_or(title))
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's own `test` attribute would come with it.
    use std::collections::HashMap;
    use std::path::Path;

    use chrono::Utc;

    use super::{Ended, Runs, Shown, State};

    fn shown(id: &str, project: &str, state: State) -> Shown {
        Shown {
            id: id.into(),
            title: id.into(),
            project: Some(project.into()),
            cwd: project.into(),
            updated: Utc::now(),
            state,
            job: false,
            stops: state == State::Working,
            closes: true,
        }
    }

    #[test]
    fn a_project_stands_as_the_session_of_it_that_wants_the_owner_most() {
        let mut runs = Runs {
            shown: Some(shown("a", "/x", State::Resting)),
            behind: vec![shown("b", "/x", State::Working)],
            beside: Vec::new(),
            ended: HashMap::new(),
        };
        let x = Path::new("/x");
        assert_eq!(runs.state_in(x), State::Working);
        let ended = Ended {
            project: x.into(),
            well: true,
        };
        runs.ended.insert("c".into(), ended);
        assert_eq!(runs.state_in(x), State::Done { well: true });
        runs.behind.push(shown("d", "/x", State::Waiting));
        assert_eq!(runs.state_in(x), State::Waiting);
        assert_eq!(runs.state_in(Path::new("/y")), State::Resting);
    }

    #[test]
    fn a_closed_row_shows_the_one_that_is_done_though_the_windows_own_works() {
        let runs = Runs {
            shown: Some(shown("own", "/x", State::Working)),
            behind: vec![shown("done", "/x", State::Resting)],
            beside: Vec::new(),
            ended: HashMap::from([(
                "done".to_owned(),
                Ended {
                    project: "/x".into(),
                    well: true,
                },
            )]),
        };
        let all = runs.stand_in(["other", "own", "done"].into_iter());
        assert_eq!(
            all,
            [
                ("done", State::Done { well: true }),
                ("own", State::Resting)
            ]
        );
        assert_eq!(
            runs.stand_in(["other", "own"].into_iter()),
            [("own", State::Working)]
        );
        assert_eq!(
            runs.stand_in(["other", "more"].into_iter()),
            [("other", State::Resting)]
        );
    }

    #[test]
    fn one_that_works_again_is_no_longer_done() {
        let mut runs = Runs::default();
        let ended = Ended {
            project: "/x".into(),
            well: false,
        };
        runs.ended.insert("a".into(), ended);
        assert_eq!(runs.state_of("a"), State::Done { well: false });
        assert!(!runs.stops("a"));
        runs.behind.push(shown("a", "/x", State::Working));
        assert_eq!(runs.state_of("a"), State::Working);
        assert!(runs.stops("a"));
    }

    #[test]
    fn a_command_left_running_shows_once_the_owner_saw_that_the_session_is_done() {
        let mut runs = Runs::default();
        let mut one = shown("a", "/x", State::Resting);
        one.job = true;
        runs.behind.push(one);
        assert_eq!(runs.state_of("a"), State::Serving);
        let ended = Ended {
            project: "/x".into(),
            well: true,
        };
        runs.ended.insert("a".into(), ended);
        assert_eq!(runs.state_of("a"), State::Done { well: true });
        runs.ended.clear();
        runs.behind[0].state = State::Working;
        assert_eq!(runs.state_of("a"), State::Working);
    }
}
