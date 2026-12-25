//! A side question (`/btw`, T57; asked by `glut_app::btw`): the owner asks something briefly, about this session or
//! another one that runs. The turn under way goes on undisturbed, and nothing of it joins a conversation: its answer
//! stands in a card over the field until it is put away.

use glut::{Message, Prices, Usage};
use glut_app::btw::{self, Asked, Call, Came, Stands, State, Step};
use glut_app::session::Report;
use glut_app::text;
use tokio::sync::mpsc;

use super::Live;
use crate::talk::{CallState, Said, TASK, Talk};

/// Another session a side question is about, as the owner knew it when it was asked.
#[derive(Clone)]
pub struct About {
    /// The session's place in the window, which no later one takes.
    pub session: u64,
    pub name: String,
    pub number: u8,
}

/// The side question asked last.
pub struct Aside {
    pub id: u64,
    /// The session it is about; `None`: the one that asks.
    pub about: Option<About>,
    pub question: String,
    /// The answer as far as it came (Markdown).
    pub answer: String,
    pub state: State,
    /// Why it failed.
    pub why: String,
    /// The card is there; put away, `/btw` alone brings it back.
    pub open: bool,
    prices: Option<Prices>,
    /// Dropped, it calls the question off.
    call: Option<Call>,
}

impl Aside {
    fn asked(id: u64, question: String, prices: Option<Prices>, call: Call) -> Self {
        Self {
            id,
            about: None,
            question,
            answer: String::new(),
            state: State::Asking,
            why: String::new(),
            open: true,
            prices,
            call: Some(call),
        }
    }

    /// One that was answered, for a picture.
    #[cfg(feature = "shots")]
    pub fn sample(answer: &str) -> Self {
        Self {
            id: 0,
            about: None,
            question: String::new(),
            answer: answer.to_owned(),
            state: State::Answered,
            why: String::new(),
            open: true,
            prices: None,
            call: None,
        }
    }

    fn ends(&mut self, state: State) {
        self.state = state;
        self.call = None;
    }

    /// A piece of the answer to the question `id`, or its end: what it used then, at the prices it is paid with.
    pub fn take(&mut self, id: u64, came: Came) -> Option<(Usage, Option<Prices>)> {
        if self.id != id || self.state != State::Asking {
            return None;
        }
        match came {
            Came::Text(words) => self.answer.push_str(&text::clean(&words)),
            Came::Thinking(_) => {}
            Came::Done(Ok(answered)) => {
                // A model that does not stream hands its whole text over at the end.
                if self.answer.is_empty()
                    && let Some(whole) = &answered.text
                {
                    self.answer = text::clean(whole);
                }
                self.ends(if answered.wanted_tools {
                    State::WantedTools
                } else {
                    State::Answered
                });
                return Some((answered.usage, self.prices));
            }
            Came::Done(Err(reason)) => {
                self.why = text::clean(&reason);
                self.ends(State::Failed);
            }
        }
        None
    }
}

/// The steps of the turn under way, as `talk` shows them.
fn steps(talk: &Talk) -> impl Iterator<Item = Step<'_>> {
    talk.under_way().iter().flat_map(|said| {
        let (words, calls) = match said {
            Said::Mine { text, .. } => (Some(Step::Owner(text)), &[][..]),
            Said::Answer { text, calls } => (Some(Step::Answer(text)), &calls[..]),
            _ => (None, &[][..]),
        };
        let calls = calls.iter().map(|call| {
            let stands = match call.state {
                CallState::Running => Stands::Running,
                CallState::Done => Stands::Done,
                CallState::Failed => Stands::Failed,
                CallState::Refused => Stands::Refused,
            };
            if call.name == TASK {
                Step::Agent {
                    task: &call.target,
                    stands,
                }
            } else {
                Step::Tool {
                    name: &call.name,
                    target: &call.target,
                    stands,
                }
            }
        });
        words.into_iter().chain(calls)
    })
}

impl Live {
    /// What this session lends a side question: its model, its conversation — while a turn runs the one it began with,
    /// and what it did so far —, the tools its calls offer.
    pub fn lends(&self) -> Asked {
        let under_way = self
            .works_on
            .as_ref()
            .map(|(prompt, images)| btw::under_way(prompt, images, steps(&self.talk)));
        Asked {
            model: self.engine.model.clone(),
            prices: self.engine.prices,
            sees_images: self.engine.images,
            conversation: self.kept.conversation.clone(),
            tools: self.tools_offered.clone(),
            under_way,
        }
    }

    /// Asks `question` of the session that lent `asked`: `about` where it is another. One still open goes. Inside the
    /// runtime.
    pub fn ask_aside(&mut self, asked: &Asked, about: Option<About>, question: String) {
        let id = btw::number();
        let (messages, tools) = btw::request(asked, &question);
        let call = btw::ask(asked.model.clone(), messages, tools, id, self.reports());
        self.aside = Some(Aside {
            about,
            ..Aside::asked(id, question, asked.prices, call)
        });
    }

    /// Has this session's model answer `messages`, with no tool, in nothing of this session: what comes of it goes to
    /// `reports`. Inside the runtime.
    pub fn comments(
        &self,
        messages: Vec<Message>,
        reports: mpsc::UnboundedSender<Report>,
    ) -> Aside {
        let id = btw::number();
        let call = btw::ask(self.engine.model.clone(), messages, Vec::new(), id, reports);
        Aside::asked(id, String::new(), self.engine.prices, call)
    }

    /// `usage` of a call beside its turns, at `prices`: it counts in this session's cost, in no context.
    pub fn pays(&mut self, usage: Usage, prices: Option<Prices>) {
        self.spent_at(usage, prices);
        self.unkept = true;
        if self.budget_over().is_some() {
            self.keeper = None;
        }
    }

    /// A piece of a side question's answer, or its end: what it used counts in this session's cost, in no context.
    pub(super) fn aside_came(&mut self, id: u64, came: Came) {
        let ended = self.aside.as_mut().and_then(|aside| aside.take(id, came));
        if let Some((usage, prices)) = ended {
            self.pays(usage, prices);
        }
    }

    /// The card over the field, while it is open.
    pub fn open_aside(&self) -> Option<&Aside> {
        self.aside.as_ref().filter(|aside| aside.open)
    }

    /// Puts the card away: an answer that came can be brought back, one still coming is called off.
    pub fn close_aside(&mut self) {
        match &mut self.aside {
            Some(aside) if aside.state != State::Asking => aside.open = false,
            _ => self.aside = None,
        }
    }

    /// Brings the last answer back; `false` where there is none.
    pub fn show_aside(&mut self) -> bool {
        let Some(aside) = &mut self.aside else {
            return false;
        };
        aside.open = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use glut::{Event, Usage};
    use glut_app::btw::Answered;

    use super::*;
    use crate::live::tests::live;

    fn done(text: &str, wanted_tools: bool) -> Came {
        Came::Done(Ok(Answered {
            usage: Usage {
                input_tokens: 1_000,
                cached_input_tokens: 0,
                output_tokens: 10,
            },
            text: Some(text.to_owned()),
            wanted_tools,
        }))
    }

    /// A session with a side question on its way.
    fn asked() -> Live {
        let mut live = live();
        let lent = live.lends();
        live.ask_aside(&lent, None, "why?".into());
        live
    }

    #[tokio::test]
    async fn the_answer_streams_into_the_card_and_into_nothing_else() {
        let mut live = asked();
        let (said, id) = (live.talk.said.len(), live.aside.as_ref().unwrap().id);
        live.aside_came(id, Came::Thinking("hm".into()));
        assert_eq!(live.open_aside().unwrap().answer, "");
        live.aside_came(id, Came::Text("Two ".into()));
        live.aside_came(id, Came::Text("bugs.".into()));
        live.aside_came(id + 1, Came::Text(" Not mine.".into()));
        live.aside_came(id, done("Two bugs.", false));
        let aside = live.open_aside().unwrap();
        assert_eq!(
            (aside.answer.as_str(), &aside.state),
            ("Two bugs.", &State::Answered)
        );
        assert_eq!(
            (live.talk.said.len(), live.usage.input_tokens),
            (said, 1_000)
        );
        assert!(live.kept.conversation.is_empty());
        live.aside_came(id, done("again", false));
        assert_eq!(live.usage.input_tokens, 1_000, "a late end counts nothing");
        // Put away it can be brought back.
        live.close_aside();
        assert!(live.open_aside().is_none());
        assert!(live.show_aside() && live.open_aside().is_some());
    }

    #[tokio::test]
    async fn one_put_away_while_it_is_asked_is_gone() {
        let mut live = asked();
        live.close_aside();
        assert!(!live.show_aside());
        let mut live = asked();
        let id = live.aside.as_ref().unwrap().id;
        live.aside_came(id, done("whole", true));
        let aside = live.open_aside().unwrap();
        assert_eq!(aside.answer, "whole", "a model that did not stream");
        assert_eq!(aside.state, State::WantedTools);
    }

    #[tokio::test]
    async fn the_turn_under_way_is_lent_as_far_as_it_came() {
        let mut live = live();
        assert!(live.lends().under_way.is_none());
        live.begin("Fix the parser", Vec::new());
        live.talk.event(&Event::ToolCall {
            turn: 1,
            id: "c1".into(),
            name: "read_file".into(),
            arguments: r#"{"path":"src/parse.rs"}"#.into(),
        });
        let lent = live.lends().under_way.unwrap();
        assert!(lent.prompt.contains("Fix the parser"), "{}", lent.prompt);
        assert_eq!(lent.steps, "[tool read_file] src/parse.rs (running)\n");
        live.ended(None, Vec::new());
        assert!(live.lends().under_way.is_none());
    }
}
