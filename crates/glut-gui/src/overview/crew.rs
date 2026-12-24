//! Whom a session works beside, in the overview's Agents tab (#142): the window's other sessions, those of other Glut
//! windows, and what went between them.

use std::collections::VecDeque;

use chrono::{DateTime, Local, Utc};
use glut::team::{Note, NoteKind};
use glut_app::text;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use schimmer::parts::{Key, grown, words};

use super::Sheet;
use crate::panel::State;
use crate::row::{ROW_GAP, Row};
use crate::texts::{Texts, fill, t};
use crate::window::GlutWindow;

/// The most of what went between them that is kept, the newest.
const MOST_SAID: usize = 100;
/// The room of a sign, so the names under each other begin alike, px.
const SIGN: f32 = 12.;
/// How far a sign stands below the top of its row, px: beside the name.
const SIGN_DOWN: f32 = 4.;
/// How far the time, in smaller letters, stands below the top of its line, px: on the words' own.
const TIME_DOWN: f32 = 2.;
/// The lines what was said takes at most.
const SAID_LINES: usize = 2;

/// Where an agent is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum At {
    /// The session of this id, in this window.
    Session(String),
    Window,
}

/// Another agent as the owner sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mate {
    pub at: At,
    /// How `/send` reaches it.
    pub address: String,
    pub name: String,
    pub about: String,
    pub state: State,
}

/// Something that went between two agents, both as the owner knew them then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub at: DateTime<Utc>,
    pub from: String,
    pub to: String,
    pub kind: NoteKind,
    pub text: String,
}

/// Everyone beside the session in the window.
#[derive(Debug, Default)]
pub struct Crew {
    pub here: Vec<Mate>,
    pub elsewhere: Vec<Mate>,
}

/// What went between the agents since the window opened, the newest last.
#[derive(Debug, Default)]
pub struct Said(VecDeque<Word>);

impl Said {
    /// Keeps `note`; `called` says what the owner calls the session of a number now — a later one may have the number
    /// then. That a session of this window came or went the owner saw: they did it.
    pub fn keep(&mut self, note: Note, called: impl Fn(u8) -> Option<String>) {
        let number = |label: &str| label.strip_prefix("pane ")?.parse::<u8>().ok();
        let comes = matches!(note.kind, NoteKind::Arrived | NoteKind::Left);
        if comes && number(&note.from).is_some() {
            return;
        }
        let name = |label: &str| match label {
            "" => String::new(),
            "glut" => "Glut".to_owned(),
            label => number(label)
                .and_then(&called)
                .unwrap_or_else(|| text::clean(label)),
        };
        self.0.push_back(Word {
            at: note.at,
            from: name(&note.from),
            to: name(&note.to),
            kind: note.kind,
            text: text::clean(&note.text),
        });
        while self.0.len() > MOST_SAID {
            self.0.pop_front();
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[cfg(test)]
    pub fn all(&self) -> impl Iterator<Item = &Word> {
        self.0.iter()
    }
}

impl Word {
    /// Who said what to whom.
    fn head(&self, texts: &Texts) -> String {
        let kind = match self.kind {
            NoteKind::Message => texts.letter_message,
            NoteKind::Request(_) => texts.letter_request,
            NoteKind::Answer(_) => texts.letter_answer,
            NoteKind::Unanswered(_) => texts.crew_unanswered,
            NoteKind::Arrived => texts.crew_arrived,
            NoteKind::Left => texts.crew_left,
            NoteKind::Overlap => texts.crew_overlap,
        };
        if self.to.is_empty() {
            format!("{} · {kind}", self.from)
        } else {
            format!("{} → {} · {kind}", self.from, self.to)
        }
    }
}

impl Sheet<'_> {
    /// The headed parts of the tab under the session's own agents; none where it is alone and always was.
    pub(super) fn crew(&self, cx: &mut Context<GlutWindow>) -> Vec<AnyElement> {
        let texts = self.texts();
        let mut parts = Vec::new();
        let groups = [
            ("crew-here", texts.crew_here, &self.crew.here),
            ("crew-windows", texts.send_windows, &self.crew.elsewhere),
        ];
        for (id, title, mates) in groups {
            if !mates.is_empty() {
                let rows = mates.iter().enumerate();
                let rows = rows.map(|(at, mate)| self.mate(id, at, mate, cx));
                parts.push(self.part(id, title, [self.under(rows)]));
            }
        }
        if !self.said.is_empty() {
            let rows = self.said.0.iter().rev().enumerate();
            let rows = rows.map(|(at, word)| self.word(at, word)).collect();
            let rows = self.few("crew-said", rows, cx);
            parts.push(self.part("crew-said", texts.crew_said, rows));
        }
        parts
    }

    /// `rows`, whose ground reaches past the words of the tab: their own words stand under them.
    pub(super) fn under(&self, rows: impl IntoIterator<Item = AnyElement>) -> AnyElement {
        v_flex()
            .w_full()
            .mx(grown(-crate::row::ROW_PAD_X))
            .gap(grown(super::MARK))
            .children(rows)
            .into_any_element()
    }

    fn mate(
        &self,
        list: &'static str,
        at: usize,
        mate: &Mate,
        cx: &mut Context<GlutWindow>,
    ) -> AnyElement {
        let texts = self.texts();
        let address = mate.address.clone();
        let writes = move |view: &mut GlutWindow, cx: &mut Context<GlutWindow>| {
            view.begin_send(&address, cx);
        };
        let write = Key::icon_only(
            SharedString::from(format!("{list}-write-{at}")),
            IconName::MessageSquare,
            fill(texts.crew_write, &[("name", &mate.name)]),
        )
        .quiet()
        .small()
        .on_click({
            let writes = writes.clone();
            cx.listener(move |view, _, _, cx| writes(view, cx))
        });
        let place = mate.at.clone();
        let sign = div()
            .flex_none()
            .w(px(SIGN))
            .pt(grown(SIGN_DOWN))
            .children(mate.state.sign(&self.drawing.palette, false));
        let row = Row::new(
            format!("{list}-{at}"),
            mate.name.clone(),
            &self.drawing.view,
            move |view, cx| match &place {
                At::Session(id) => view.go_to(id, cx),
                At::Window => writes(view, cx),
            },
        )
        .about(mate.about.clone())
        .spoken(format!("{}, {}", mate.name, mate.about))
        .sign(sign);
        h_flex()
            .w_full()
            .child(div().flex_1().min_w_0().child(row))
            .child(write)
            .into_any_element()
    }

    fn word(&self, at: usize, word: &Word) -> AnyElement {
        let palette = self.drawing.palette;
        let when = word.at.with_timezone(&Local).format("%H:%M").to_string();
        let lost = matches!(word.kind, NoteKind::Unanswered(_) | NoteKind::Overlap);
        let said = (!word.text.is_empty()).then(|| {
            div()
                .w_full()
                .line_clamp(SAID_LINES)
                .text_ellipsis()
                .text_color(palette.quiet)
                .child(word.text.clone())
        });
        v_flex()
            .w_full()
            .text_sm()
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(grown(ROW_GAP))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(if lost { palette.warning } else { palette.ink })
                            .child(words(("crew-word", at), word.head(self.texts()))),
                    )
                    .child(
                        div()
                            .flex_none()
                            .pt(grown(TIME_DOWN))
                            .text_xs()
                            .text_color(palette.quiet)
                            .child(when),
                    ),
            )
            .children(said)
            .into_any_element()
    }
}

/// What the tab says of an agent beside its name: how it stands, and what else is known.
pub fn about(state: State, facts: impl IntoIterator<Item = Option<String>>) -> String {
    let stands = state.says().unwrap_or(t().session_rests).to_owned();
    let facts = facts.into_iter().flatten().filter(|fact| !fact.is_empty());
    let all: Vec<String> = std::iter::once(stands).chain(facts).collect();
    all.join(" · ")
}

#[cfg(test)]
mod tests {
    use glut::team::{Note, NoteKind};

    use super::Said;

    #[test]
    fn what_was_said_names_the_sessions_as_the_owner_knew_them_then() {
        let mut said = Said::default();
        let called = |number: u8| (number == 1).then(|| "Fix the test".to_owned());
        said.keep(
            Note::now("pane 1", "docs", NoteKind::Request(1), "look"),
            called,
        );
        said.keep(
            Note::now("glut", "pane 2", NoteKind::Unanswered(1), "gone"),
            called,
        );
        // The owner began that one themselves.
        said.keep(Note::now("pane 1", "", NoteKind::Arrived, ""), called);
        said.keep(Note::now("docs", "", NoteKind::Arrived, ""), called);
        let names: Vec<(&str, &str)> = said
            .all()
            .map(|word| (word.from.as_str(), word.to.as_str()))
            .collect();
        assert_eq!(
            names,
            [("Fix the test", "docs"), ("Glut", "pane 2"), ("docs", "")]
        );
    }
}
