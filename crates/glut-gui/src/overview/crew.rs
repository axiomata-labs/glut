//! Every agent in the overview's Agents tab: the window's sessions with their subagents, those of other Glut windows, and
//! what went between them (#142).

use std::collections::VecDeque;

use chrono::{DateTime, Local, Utc};
use glut::team::{Note, NoteKind};
use glut_app::crew::{self, Entry, Stands, Total};
use glut_app::{text, tr};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use schimmer::parts::{Key, grown, words};

use super::Sheet;
use crate::panel::State;
use crate::pill::model_shown;
use crate::row::{ROW_GAP, Row};
use crate::talk::{Call, Place};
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
    /// It is the one the window shows.
    pub you: bool,
    /// How `/send` reaches it.
    pub address: String,
    pub name: String,
    pub about: String,
    /// The model it runs on and what it cost.
    pub runs_on: String,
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

/// The most cells of a model's name at the end of a row.
const MODEL_CELLS: usize = 22;

/// Who stands in a row of the tab.
#[derive(Debug, Clone)]
pub enum Who<'a> {
    Mate(Mate),
    Agent(Sent<'a>),
}

/// A subagent, for its row.
#[derive(Debug, Clone)]
pub struct Sent<'a> {
    /// The session that sent it out, where that is not the one shown.
    pub of: Option<String>,
    pub path: Vec<Place>,
    pub call: &'a Call,
    /// What there is to say of its copy.
    pub copy: Option<String>,
}

pub type One<'a> = Entry<Who<'a>>;

/// Everyone the tab names: the window's sessions with their subagents, or only those of the session shown where it is
/// alone; and the agents of the other windows.
#[derive(Debug, Default)]
pub struct Crew<'a> {
    pub here: Vec<One<'a>>,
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
    /// The tab's headed parts: who waits for the owner, who works, who is done or free, what they cost together, the
    /// other windows, and what was said. A session alone has its subagents on one card, with no heading.
    pub(super) fn crew(&self, cx: &mut Context<GlutWindow>) -> Vec<AnyElement> {
        let here = &self.crew.here;
        let sessions = here.iter().any(|one| matches!(one.at, Who::Mate(_)));
        let mut rows = Rows::default();
        let mut parts = Vec::new();
        if sessions {
            for stands in Stands::ALL {
                let group = here.iter().filter(|one| one.presses() == stands);
                let group: Vec<&One> = group.collect();
                if group.is_empty() {
                    continue;
                }
                let (id, title) = match stands {
                    Stands::Waits => ("crew-waits", tr!(crew_waits)),
                    Stands::Works => ("crew-works", tr!(crew_works)),
                    Stands::Rests => ("crew-rests", tr!(crew_rests)),
                };
                let title = format!("{title} · {}", group.len());
                let shown = group
                    .into_iter()
                    .flat_map(|one| self.rows_of(one, &mut rows, cx));
                let shown: Vec<AnyElement> = shown.collect();
                parts.push(self.part(id, title, [self.under(shown)]));
            }
            parts.extend(crew::total(here).map(|total| self.quiet("crew-total", together(total))));
        } else if !here.is_empty() {
            let shown = here.iter().flat_map(|one| self.rows_of(one, &mut rows, cx));
            let shown: Vec<AnyElement> = shown.collect();
            parts.push(
                super::sheet_card()
                    .child(self.under(shown))
                    .into_any_element(),
            );
        }
        let elsewhere = &self.crew.elsewhere;
        if !elsewhere.is_empty() {
            let mates = elsewhere.iter().enumerate();
            let mates = mates.map(|(at, mate)| self.mate("crew-windows", at, mate, cx));
            let mates: Vec<AnyElement> = mates.collect();
            parts.push(self.part(
                "crew-windows",
                self.texts().send_windows,
                [self.under(mates)],
            ));
        }
        if !self.said.is_empty() {
            let rows = self.said.0.iter().rev().enumerate();
            let rows = rows.map(|(at, word)| self.word(at, word)).collect();
            let rows = self.few("crew-said", rows, cx);
            parts.push(self.part("crew-said", self.texts().crew_said, rows));
        }
        parts
    }

    /// `one` and its subagents under it.
    fn rows_of(&self, one: &One, rows: &mut Rows, cx: &mut Context<GlutWindow>) -> Vec<AnyElement> {
        let all = crew::rows(std::slice::from_ref(one)).into_iter();
        let all = all.map(|(steps, one)| match &one.at {
            Who::Mate(mate) => self.mate("crew-here", next(&mut rows.mates), mate, cx),
            Who::Agent(sent) => self.agent_row(next(&mut rows.agents), steps, sent, one.cost, cx),
        });
        all.collect()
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
        let palette = &self.drawing.palette;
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
        let (place, you) = (mate.at.clone(), mate.you);
        let waits = mate.state == State::Waiting;
        let sign = div()
            .flex_none()
            .w(px(SIGN))
            .pt(grown(SIGN_DOWN))
            .children(mate.state.sign(palette));
        let row = Row::new(
            format!("{list}-{at}"),
            mate.name.clone(),
            &self.drawing.view,
            move |view, cx| match &place {
                // Back from a file or a page to the conversation it is.
                At::Session(id) if you || !waits => view.go_to(id, cx),
                At::Session(id) => view.visit(id, cx),
                At::Window => writes(view, cx),
            },
        )
        .about(mate.about.clone())
        .facts(mate.runs_on.clone())
        .spoken(format!(
            "{}, {}, {}, {}",
            mate.name,
            stands_as(mate.state),
            mate.about,
            mate.runs_on
        ))
        .sign(sign);
        h_flex()
            .w_full()
            .child(div().flex_1().min_w_0().child(row))
            .children((!mate.you).then_some(write))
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

/// How many rows of either kind stand already: a row is known by its number among its own.
#[derive(Default)]
struct Rows {
    mates: usize,
    agents: usize,
}

fn next(count: &mut usize) -> usize {
    let at = *count;
    *count += 1;
    at
}

/// What all of them cost.
fn together(total: Total) -> String {
    let cost = glut::lang::usd(total.usd, 4);
    if total.at_least {
        tr!(crew_total_least, cost = cost)
    } else {
        tr!(crew_total, cost = cost)
    }
}

/// How an agent in `state` stands for the owner's order.
pub fn stands(state: State) -> Stands {
    match state {
        State::Waiting => Stands::Waits,
        State::Working | State::Looping => Stands::Works,
        State::Done { .. } | State::Serving | State::Resting => Stands::Rests,
    }
}

/// How an agent in `state` stands, in a word or two.
pub fn stands_as(state: State) -> &'static str {
    state.says().unwrap_or(t().session_rests)
}

/// `model` and what was spent on it, for the end of a row: short enough to stand there whole.
pub fn runs_on(model: Option<&str>, cost: Option<f64>) -> String {
    let model = model.map(|model| text::cut(&text::clean(model_shown(model)), MODEL_CELLS));
    let facts = model.into_iter().chain(cost.map(crate::pill::cost));
    facts.collect::<Vec<_>>().join(" · ")
}

/// Those of `facts` that are known, in a line.
pub fn about(facts: impl IntoIterator<Item = Option<String>>) -> String {
    let facts = facts.into_iter().flatten().filter(|fact| !fact.is_empty());
    facts.collect::<Vec<_>>().join(" · ")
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
