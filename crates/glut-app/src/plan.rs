//! The plan `exit_plan` sent (T19), kept beside the conversation for every surface: its text and where it stands —
//! waiting for the owner, approved into a mode, sent back.

use glut::Message;
use glut::model::Role;
use glut::planning::{EXIT_PLAN, TodoItem, TodoStatus};

use crate::session;
use crate::text::{Tone, clean};

/// How the run's answer to an approved plan begins, and what stands before the mode in it (`glut::run`).
const APPROVED: &str = "The owner approved the plan";
const INTO_MODE: &str = "(mode ";

/// Where the plan stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    /// Glut waits for the owner's word.
    Waiting,
    /// Approved; Glut works in this mode now (its label: build, auto, ask).
    Approved(String),
    /// Sent back, with the owner's note when there was one.
    SentBack(Option<String>),
    /// The turn ended before the owner decided.
    Dropped,
    /// Handed to another pane to be built there (T36b); this one stays in plan mode.
    Handed(u8),
}

impl State {
    /// The state in one line, and how it is meant.
    pub fn said(&self) -> (String, Tone) {
        match self {
            State::Waiting => (tr!(plan_waiting).to_owned(), Tone::Heed),
            State::Approved(mode) => (tr!(plan_approved, mode = mode), Tone::Fine),
            State::SentBack(Some(note)) => {
                (tr!(plan_sent_back_note, note = clean(note)), Tone::Quiet)
            }
            State::SentBack(None) => (tr!(plan_sent_back).to_owned(), Tone::Quiet),
            State::Dropped => (tr!(plan_dropped).to_owned(), Tone::Quiet),
            State::Handed(pane) => (tr!(plan_handed, pane = pane), Tone::Fine),
        }
    }
}

/// The plan as the model wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub text: String,
    pub state: State,
}

impl Plan {
    /// The plan from an `exit_plan` call's arguments; `None` when they hold none.
    pub fn of_call(arguments: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(arguments).ok()?;
        let text = value.get("plan")?.as_str()?.trim();
        (!text.is_empty()).then(|| Plan {
            text: text.to_owned(),
            state: State::Waiting,
        })
    }

    /// The last plan of a kept conversation, as its answer left it: a session opened again still shows it.
    pub fn of_kept(conversation: &[Message]) -> Option<Self> {
        let (at, call) = conversation
            .iter()
            .enumerate()
            .rev()
            .find_map(|(at, message)| {
                let mut calls = message.tool_calls.iter().rev();
                Some((at, calls.find(|call| call.function.name == EXIT_PLAN)?))
            })?;
        let mut plan = Self::of_call(&call.function.arguments)?;
        let answer = conversation[at..]
            .iter()
            .find(|message| {
                message.role == Role::Tool
                    && message.tool_call_id.as_deref() == Some(call.id.as_str())
            })
            .and_then(|message| message.content.as_deref());
        plan.state = match answer {
            Some(answer) if answer.starts_with(APPROVED) => {
                let mode = answer
                    .split_once(INTO_MODE)
                    .and_then(|(_, rest)| rest.split_once(')'))
                    .map_or("", |(mode, _)| mode);
                State::Approved(session::mode_label_of(mode))
            }
            Some(_) => State::SentBack(None),
            None => State::Dropped,
        };
        Some(plan)
    }
}

impl Plan {
    /// The plan with its task list as another agent gets it to build (T36b).
    pub fn to_build(&self, tasks: &[TodoItem]) -> String {
        let mut text = format!("Build this plan:\n\n{}", self.text);
        if !tasks.is_empty() {
            text.push_str("\n\nTask list:");
            for item in tasks {
                let mark = if item.status == TodoStatus::Done {
                    "x"
                } else {
                    " "
                };
                text.push_str(&format!("\n- [{mark}] {}", item.text));
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_is_read_from_its_call() {
        let plan = Plan::of_call(r#"{"plan":"  1. change a.rs  "}"#).unwrap();
        assert_eq!(plan.text, "1. change a.rs");
        assert_eq!(plan.state, State::Waiting);
        assert!(Plan::of_call(r#"{"plan":" "}"#).is_none());
        assert!(Plan::of_call("{\"plan\":\"cut").is_none());
    }

    #[test]
    fn a_kept_conversations_last_plan_stands_as_its_answer_left_it() {
        let asks = |id: &str, plan: &str| {
            let mut message = Message::user("");
            message.role = Role::Assistant;
            let call = serde_json::json!({
                "id": id, "type": "function",
                "function": { "name": EXIT_PLAN, "arguments": format!(r#"{{"plan":"{plan}"}}"#) }
            });
            message.tool_calls = vec![serde_json::from_value(call).unwrap()];
            message
        };
        let mut kept = vec![
            asks("1", "first"),
            Message::tool("1", "The owner did not approve the plan: stay in plan mode"),
        ];
        assert_eq!(
            Plan::of_kept(&kept).unwrap().state,
            State::SentBack(None),
            "no is no"
        );
        kept.push(asks("2", "second"));
        assert_eq!(Plan::of_kept(&kept).unwrap().state, State::Dropped);
        // As the run answers it.
        let yes = "The owner approved the plan: carry it out now (mode accept_edits).";
        kept.push(Message::tool("2", yes));
        let plan = Plan::of_kept(&kept).unwrap();
        assert_eq!(plan.text, "second");
        assert_eq!(plan.state, State::Approved("build".into()));
        assert_eq!(Plan::of_kept(&[Message::user("hi")]), None);
    }
}
