//! The card of a side question (`/btw`, T57; the question itself is `glut_app::btw`'s): its answer streams into it over
//! the pane that asked, and nothing of it stays in that pane's stream.

use glut::{Prices, Usage};
pub use glut_app::btw::{Asked, Asking, Call, Came, State, ask, request, under_way};
use glut_app::btw::{Stands, Step, number};
use ratatui::layout::Rect;

use crate::transcript::{Block, Kind, Tone, ToolState, Transcript};

/// The steps of a turn as its stream shows them in `blocks`: the owner's words sent while it worked, Glut's, each tool
/// call and subagent with how it stands.
pub fn steps(blocks: &[Block]) -> impl Iterator<Item = Step<'_>> {
    blocks.iter().filter_map(|block| match &block.kind {
        Kind::Owner(text) => Some(Step::Owner(text)),
        Kind::Answer { text, .. } => Some(Step::Answer(text)),
        Kind::Tool {
            name,
            target,
            state,
            depth: 0,
            ..
        } => Some(Step::Tool {
            name,
            target,
            stands: stands(*state),
        }),
        Kind::Agent(agent) => Some(Step::Agent {
            task: &agent.task,
            stands: stands(agent.state),
        }),
        _ => None,
    })
}

fn stands(state: ToolState) -> Stands {
    match state {
        ToolState::Running => Stands::Running,
        ToolState::Done => Stands::Done,
        ToolState::Failed => Stands::Failed,
        ToolState::Refused => Stands::Refused,
    }
}

/// The card of the side question asked last.
pub struct Side {
    pub id: u64,
    /// The pane or background agent asked, as the owner knows it; `None`: this pane's own session.
    pub about: Option<String>,
    pub question: String,
    /// The card's stream: the question, the thinking, the answer.
    pub stream: Transcript,
    pub state: State,
    pub prices: Option<Prices>,
    /// The first of the card's rows shown, and whether it follows the answer's end as it grows.
    pub scroll: usize,
    pub follow: bool,
    /// How many rows the card had and showed when last drawn, and where it stood.
    pub rows: usize,
    pub room: usize,
    pub area: Rect,
    _call: Option<Call>,
}

impl Side {
    /// A side question's card, its call on its way.
    pub fn new(
        about: Option<String>,
        question: String,
        prices: Option<Prices>,
        call: impl FnOnce(u64) -> Call,
    ) -> Self {
        let id = number();
        let mut stream = Transcript::default();
        stream.push(Kind::Owner(question.clone()));
        Side {
            id,
            about,
            question,
            stream,
            state: State::Asking,
            prices,
            scroll: 0,
            follow: true,
            rows: 0,
            room: 0,
            area: Rect::default(),
            _call: Some(call(id)),
        }
    }

    /// Takes in a piece of the answer; at its end, what the call used — when it ended answered.
    pub fn take(&mut self, came: Came) -> Option<Usage> {
        if self.state != State::Asking {
            return None;
        }
        match came {
            Came::Text(text) => self.stream.take(&glut::Event::TextDelta { turn: 0, text }),
            Came::Thinking(text) => self
                .stream
                .take(&glut::Event::ReasoningDelta { turn: 0, text }),
            Came::Done(Ok(answered)) => {
                // A model that does not stream hands its whole text over at the end.
                if self.answer().is_empty()
                    && let Some(text) = &answered.text
                {
                    self.stream.take(&glut::Event::TextDelta {
                        turn: 0,
                        text: text.clone(),
                    });
                }
                self.stream.settle();
                self._call = None;
                if answered.wanted_tools {
                    self.state = State::WantedTools;
                    self.stream.note(tr!(btw_wanted_tools), Tone::Heed);
                } else {
                    self.state = State::Answered;
                }
                return Some(answered.usage);
            }
            Came::Done(Err(reason)) => {
                self.stream.settle();
                self._call = None;
                self.state = State::Failed;
                self.stream.note(
                    tr!(btw_failed, reason = crate::transcript::clean(&reason)),
                    Tone::Fault,
                );
            }
        }
        None
    }

    /// The answer written so far.
    pub fn answer(&self) -> String {
        self.stream
            .blocks
            .iter()
            .filter_map(|block| match &block.kind {
                Kind::Answer { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    /// Whether nothing of the answer came yet: the card says it waits.
    pub fn waiting(&self) -> bool {
        self.state == State::Asking && self.stream.blocks.len() == 1
    }

    /// Rolls the card by `rows` (up when negative); at its end it follows the answer again.
    pub fn roll(&mut self, rows: isize) {
        let last = self.rows.saturating_sub(self.room);
        let at = self.scroll.saturating_add_signed(rows).min(last);
        self.scroll = at;
        self.follow = at >= last;
    }
}

#[cfg(test)]
mod tests {
    use glut_app::btw::Answered;

    use super::*;

    #[test]
    fn the_turn_under_way_is_told_from_its_stream() {
        let mut stream = Transcript::default();
        stream.take(&glut::Event::ToolCall {
            turn: 1,
            id: "c1".into(),
            name: "read_file".into(),
            arguments: "{\"path\":\"src/parse.rs\"}".into(),
        });
        stream.take(&glut::Event::AssistantText {
            turn: 1,
            text: "The bug is in the lexer.".into(),
        });
        stream.note("a note", Tone::Quiet);
        stream.push(Kind::Owner("also the tests".into()));
        let turn = under_way("Fix the parser", &[], steps(&stream.blocks));
        assert_eq!(turn.prompt, "Fix the parser");
        assert_eq!(
            turn.steps,
            "[tool read_file] src/parse.rs (running)\n[you] The bug is in the lexer.\n[owner, while you worked] also \
             the tests\n"
        );
    }

    #[tokio::test]
    async fn the_card_streams_and_settles() {
        let fake = |_| Call::idle();
        let mut side = Side::new(
            Some("reviewer".into()),
            "what did you find?".into(),
            None,
            fake,
        );
        assert!(side.waiting());
        side.take(Came::Thinking("hm".into()));
        side.take(Came::Text("Two ".into()));
        side.take(Came::Text("bugs.".into()));
        assert!(!side.waiting());
        let usage = Usage {
            input_tokens: 10,
            cached_input_tokens: 8,
            output_tokens: 2,
        };
        let done = Came::Done(Ok(Answered {
            usage,
            text: Some("Two bugs.".into()),
            wanted_tools: false,
        }));
        assert_eq!(side.take(done.clone()), Some(usage));
        assert_eq!(side.state, State::Answered);
        assert_eq!(side.answer(), "Two bugs.", "streamed once, not twice");
        assert_eq!(side.take(done), None, "a late end counts nothing");
        let mut quiet = Side::new(None, "q".into(), None, fake);
        quiet.take(Came::Done(Ok(Answered {
            usage,
            text: Some("whole".into()),
            wanted_tools: true,
        })));
        assert_eq!(quiet.state, State::WantedTools);
        assert_eq!(quiet.answer(), "whole", "a model that did not stream");
        let mut failed = Side::new(None, "q".into(), None, fake);
        failed.take(Came::Done(Err("refused".into())));
        assert_eq!(failed.state, State::Failed);
    }

    #[tokio::test]
    async fn the_card_rolls_and_follows_its_end_again() {
        let fake = |_| Call::idle();
        let mut side = Side::new(None, "q".into(), None, fake);
        side.rows = 30;
        side.room = 10;
        side.scroll = 20;
        side.roll(-5);
        assert_eq!((side.scroll, side.follow), (15, false));
        side.roll(-50);
        assert_eq!(side.scroll, 0);
        side.roll(100);
        assert_eq!((side.scroll, side.follow), (20, true));
    }
}
