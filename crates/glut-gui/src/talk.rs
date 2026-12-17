//! What the conversation shows, kept apart from the window that draws it: the owner's messages, the model's answers as
//! they stream in, the tool calls under them and Glut's own notes — built from the session's events alone, so it is
//! tested without a window.

use glut::Event;
use glut::model::Role;
use glut_app::store::Session;
use glut_app::text;
use serde_json::Value;

/// The most characters of a call's target shown under an answer; the whole call stays in the session.
const TARGET_CHARS: usize = 120;
/// The arguments that name what a call is about, in the order they are looked for.
const TARGET_KEYS: [&str; 6] = ["path", "command", "pattern", "query", "url", "name"];

/// How far a tool call has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallState {
    Running,
    Done,
    Failed,
    /// The gate refused it.
    Refused,
}

/// A tool call under an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub id: String,
    pub name: String,
    /// What it is about (a path, a command), cleaned and cut for the screen.
    pub target: String,
    pub state: CallState,
    /// Why the gate refused it, in its words.
    pub refused: Option<String>,
}

/// One entry of the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// The owner's message, as they wrote it.
    Mine(String),
    /// One step's answer of the model: its words (Markdown), and the calls it made after them.
    Answer { text: String, calls: Vec<Call> },
    /// A line of Glut's own: an error, a refusal, a switch.
    Note(String),
}

/// The conversation as the window shows it.
#[derive(Debug, Default)]
pub struct Talk {
    pub said: Vec<Said>,
    /// Whether the answer under way came in pieces: then its whole text, which follows, is not added again.
    streamed: bool,
}

impl Talk {
    /// A kept session's conversation as it went: the owner's messages, the answers and the calls under them. What Glut
    /// told the model is no word of the owner's.
    pub fn of(session: &Session) -> Self {
        let mut talk = Self::default();
        for message in &session.conversation {
            let words = message.content.as_deref().unwrap_or_default();
            match message.role {
                Role::User if words.starts_with(glut::planning::MARK) || words.is_empty() => {}
                Role::User => talk.mine(words),
                Role::Assistant => {
                    if !words.trim().is_empty() {
                        talk.words(words);
                    }
                    for call in &message.tool_calls {
                        talk.event(&Event::ToolCall {
                            turn: 0,
                            id: call.id.clone(),
                            name: call.function.name.clone(),
                            arguments: call.function.arguments.clone(),
                        });
                    }
                }
                Role::Tool => {
                    // A failed call's result says so in the loop's own words (AGENTS.md: the `error: ` prefix).
                    let state = if words.starts_with("error: ") {
                        CallState::Failed
                    } else {
                        CallState::Done
                    };
                    if let Some(id) = &message.tool_call_id {
                        talk.settle(id, state);
                    }
                }
                Role::System => {}
            }
        }
        // A call whose answer the conversation does not hold was cut off.
        talk.ended();
        talk
    }

    /// The owner's message, before the turn it starts.
    pub fn mine(&mut self, text: &str) {
        self.said.push(Said::Mine(text.to_owned()));
        self.streamed = false;
    }

    /// A line of Glut's own.
    pub fn note(&mut self, text: impl Into<String>) {
        self.said.push(Said::Note(text.into()));
    }

    /// A step of the turn under way. A subagent's steps stay in its own call: the window shows the parent's.
    pub fn event(&mut self, event: &Event) {
        match event {
            Event::TextDelta { text, .. } => {
                self.streamed = true;
                self.words(text);
            }
            Event::AssistantText { text, .. } => {
                if !std::mem::take(&mut self.streamed) {
                    self.words(text);
                }
            }
            Event::ToolCall {
                id,
                name,
                arguments,
                ..
            } => {
                self.streamed = false;
                let call = Call {
                    id: id.clone(),
                    name: text::clean(name),
                    target: target_of(arguments),
                    state: CallState::Running,
                    refused: None,
                };
                match self.said.last_mut() {
                    Some(Said::Answer { calls, .. }) => calls.push(call),
                    _ => self.said.push(Said::Answer {
                        text: String::new(),
                        calls: vec![call],
                    }),
                }
            }
            Event::Permission {
                id,
                allowed: false,
                reason,
                ..
            } => {
                if let Some(call) = self.call(id) {
                    call.state = CallState::Refused;
                    call.refused = Some(text::cut(
                        &text::clean(reason).replace('\n', " "),
                        TARGET_CHARS,
                    ));
                }
            }
            Event::ToolResult { id, ok, .. } => {
                let state = if *ok {
                    CallState::Done
                } else {
                    CallState::Failed
                };
                self.settle(id, state);
            }
            // What Glut itself says of a step — an error, a summary made, a word to the model —, as the terminal
            // and an editor say it.
            other => {
                if let Some((note, _)) = text::glut_note(other) {
                    self.note(text::clean(&note));
                }
            }
        }
    }

    /// Words of the model: on to the answer under way, or a new one after calls — the next step's.
    fn words(&mut self, words: &str) {
        let words = text::clean(words);
        match self.said.last_mut() {
            Some(Said::Answer { text, calls }) if calls.is_empty() => text.push_str(&words),
            _ => self.said.push(Said::Answer {
                text: words,
                calls: Vec::new(),
            }),
        }
    }

    /// The call `id`, the latest of that id.
    fn call(&mut self, id: &str) -> Option<&mut Call> {
        self.said.iter_mut().rev().find_map(|said| match said {
            Said::Answer { calls, .. } => calls.iter_mut().find(|call| call.id == id),
            _ => None,
        })
    }

    /// The call `id` came to `state` — unless it was refused before: its failed result is that refusal.
    fn settle(&mut self, id: &str, state: CallState) {
        if let Some(call) = self.call(id)
            && call.state != CallState::Refused
        {
            call.state = state;
        }
    }

    /// The turn ended: a call still running never will.
    pub fn ended(&mut self) {
        self.streamed = false;
        for said in &mut self.said {
            if let Said::Answer { calls, .. } = said {
                for call in calls
                    .iter_mut()
                    .filter(|call| call.state == CallState::Running)
                {
                    call.state = CallState::Failed;
                }
            }
        }
    }

    /// The last answer, for a screen reader once the turn ended.
    pub fn last_answer(&self) -> Option<&str> {
        self.said.iter().rev().find_map(|said| match said {
            Said::Answer { text, .. } if !text.is_empty() => Some(text.as_str()),
            _ => None,
        })
    }
}

/// What a call is about, from its arguments: the first of [`TARGET_KEYS`] it names, on one line and cut.
fn target_of(arguments: &str) -> String {
    let Ok(Value::Object(fields)) = serde_json::from_str::<Value>(arguments) else {
        return String::new();
    };
    let named = TARGET_KEYS
        .iter()
        .find_map(|key| fields.get(*key).and_then(Value::as_str))
        .unwrap_or_default();
    let one_line = text::clean(named).replace('\n', " ");
    text::cut(&one_line, TARGET_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_conversation_shows_as_it_went() {
        let mut session = Session::new(std::path::Path::new("/w"), "p", "m");
        session.conversation = serde_json::from_value(serde_json::json!([
            {"role": "system", "content": "rules"},
            {"role": "user", "content": "look"},
            {"role": "user", "content": "[glut] a reminder"},
            {"role": "assistant", "content": "Looking.", "tool_calls": [
                {"id": "c1", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"a\"}"}},
                {"id": "c2", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"b\"}"}},
                {"id": "c3", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"c\"}"}}
            ]},
            {"role": "tool", "tool_call_id": "c1", "content": "text"},
            {"role": "tool", "tool_call_id": "c2", "content": "error: no such file"},
            {"role": "assistant", "content": "Done."}
        ]))
        .expect("a conversation");
        let said = Talk::of(&session).said;
        let [
            Said::Mine(mine),
            Said::Answer { text, calls },
            Said::Answer { text: last, .. },
        ] = said.as_slice()
        else {
            panic!("a message and two answers: {said:?}");
        };
        assert_eq!(
            (mine.as_str(), text.as_str(), last.as_str()),
            ("look", "Looking.", "Done.")
        );
        let states: Vec<CallState> = calls.iter().map(|call| call.state).collect();
        assert_eq!(
            states,
            [CallState::Done, CallState::Failed, CallState::Failed]
        );
    }

    fn delta(text: &str) -> Event {
        Event::TextDelta {
            turn: 1,
            text: text.into(),
        }
    }

    fn call(id: &str, arguments: &str) -> Event {
        Event::ToolCall {
            turn: 1,
            id: id.into(),
            name: "read_file".into(),
            arguments: arguments.into(),
        }
    }

    #[test]
    fn streamed_words_make_one_answer_and_the_whole_text_is_not_added_again() {
        let mut talk = Talk::default();
        talk.mine("hi");
        talk.event(&delta("Hel"));
        talk.event(&delta("lo"));
        talk.event(&Event::AssistantText {
            turn: 1,
            text: "Hello".into(),
        });
        assert_eq!(
            talk.said,
            vec![
                Said::Mine("hi".into()),
                Said::Answer {
                    text: "Hello".into(),
                    calls: vec![]
                }
            ]
        );
    }

    #[test]
    fn calls_go_under_their_answer_and_the_next_words_start_a_new_one() {
        let mut talk = Talk::default();
        talk.event(&delta("Let me look."));
        talk.event(&call("c1", r#"{"path":"src/main.rs"}"#));
        talk.event(&Event::ToolResult {
            turn: 1,
            id: "c1".into(),
            name: "read_file".into(),
            ok: true,
            output: String::new(),
            truncated: false,
        });
        talk.event(&delta("Done."));
        let [Said::Answer { calls, .. }, Said::Answer { text, .. }] = talk.said.as_slice() else {
            panic!("two answers: {:?}", talk.said);
        };
        assert_eq!(calls[0].target, "src/main.rs");
        assert_eq!(calls[0].state, CallState::Done);
        assert_eq!(text, "Done.");
    }

    #[test]
    fn a_refused_call_stays_refused_when_its_failed_result_comes() {
        let mut talk = Talk::default();
        talk.event(&call("c1", r#"{"command":"rm -rf x"}"#));
        talk.event(&Event::Permission {
            turn: 1,
            id: "c1".into(),
            tool: "bash".into(),
            target: "rm -rf x".into(),
            allowed: false,
            reason: "asked, refused".into(),
        });
        talk.event(&Event::ToolResult {
            turn: 1,
            id: "c1".into(),
            name: "bash".into(),
            ok: false,
            output: String::new(),
            truncated: false,
        });
        let Some(Said::Answer { calls, .. }) = talk.said.last() else {
            panic!("an answer");
        };
        assert_eq!(calls[0].state, CallState::Refused);
        assert_eq!(calls[0].refused.as_deref(), Some("asked, refused"));
    }

    #[test]
    fn a_target_is_one_clean_line() {
        assert_eq!(
            target_of("{\"command\":\"echo a\\nb\u{202e}\"}"),
            "echo a b"
        );
        assert_eq!(target_of("not json"), "");
    }

    #[test]
    fn a_call_still_running_at_the_end_failed() {
        let mut talk = Talk::default();
        talk.event(&call("c1", "{}"));
        talk.ended();
        let Some(Said::Answer { calls, .. }) = talk.said.last() else {
            panic!("an answer");
        };
        assert_eq!(calls[0].state, CallState::Failed);
    }
}
