//! The plan `exit_plan` sent (T19), kept beside the conversation for every surface: its text and where it stands —
//! waiting for the owner, approved into a mode, sent back.

use glut::Message;
use glut::model::Role;
use glut::permissions::AskRequest;
use glut::planning::{EXIT_PLAN, TeamPlan, TodoItem, TodoStatus};

use crate::session::{self, Parts};
use crate::text::{Tone, clean};

/// How the run's answer to an approved plan begins, and what stands before the mode in it (`glut::run`).
const APPROVED: &str = "The owner approved the plan";
const INTO_MODE: &str = "(mode ";
/// What it says besides where a team builds it.
const BY_TEAM: &str = "your team carries it out";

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
    /// What a team is held to, where it is a team's: when it is done, what Glut checks it with, who builds what.
    pub team: Option<TeamPlan>,
    /// What the team's critic said of it before the owner saw it.
    pub critic: Option<String>,
    pub state: State,
}

impl Plan {
    /// The plan from an `exit_plan` call's arguments; `None` when they hold none.
    pub fn of_call(arguments: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(arguments).ok()?;
        let text = value.get("plan")?.as_str()?.trim();
        (!text.is_empty()).then(|| Plan::waiting(text))
    }

    /// The plan `text`, waiting for the owner.
    pub fn waiting(text: &str) -> Self {
        Plan {
            text: text.to_owned(),
            team: None,
            critic: None,
            state: State::Waiting,
        }
    }

    /// The team's plan `request`, a question of the session of `parts`, is about, with its critic's word. `None`: it is
    /// about one agent's own.
    pub fn of_team(parts: &Parts, request: &AskRequest) -> Option<Self> {
        let team = parts.tools.gate()?.asked_plan()?;
        Some(Plan {
            critic: request.note.clone(),
            ..Plan::waiting(&team.plan).with(team)
        })
    }

    fn with(mut self, team: TeamPlan) -> Self {
        self.team = Some(team);
        self
    }

    /// All the owner says yes to, as Markdown: of a team's plan first what Glut holds it to, each command as it is run,
    /// so that nothing written further down passes for it; then the plan.
    pub fn shown(&self) -> String {
        let Some(team) = &self.team else {
            return self.text.clone();
        };
        let mut text = String::new();
        let mut part = |title: &str, body: &str| {
            text.push_str(&format!("## {title}\n\n{}\n\n", closed(body.trim())));
        };
        let point = |point: &str| format!("- {}", point.replace('\n', "\n  "));
        let accept: Vec<String> = team.accept.iter().map(|done| point(done)).collect();
        part(tr!(plan_done_when), &accept.join("\n"));
        if !team.checks.is_empty() {
            let checks = team.checks.join("\n");
            let fence = "`".repeat(longest_ticks(&checks).max(2) + 1);
            part(tr!(plan_checks), &format!("{fence}\n{checks}\n{fence}"));
        }
        if !team.parts.is_empty() {
            let parts = team.parts.iter();
            let parts: Vec<String> = parts
                .map(|part| point(&format!("{}: {}", part.name, part.task)))
                .collect();
            part(tr!(plan_parts), &parts.join("\n"));
        }
        let way = if team.large {
            tr!(plan_large)
        } else {
            tr!(plan_small)
        };
        part(tr!(plan_way), way);
        if let Some(critic) = &self.critic {
            part(tr!(plan_critic), critic);
        }
        text.push_str(&format!("## {}\n\n{}", tr!(plan_whole), self.text));
        text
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
        // Another run's plan says nothing Glut held anybody to, whatever its call holds besides.
        if answer.is_some_and(|answer| answer.contains(BY_TEAM)) {
            plan.team = TeamPlan::of_call(&call.function.arguments, u8::MAX).ok();
        }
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

/// `body` with the code block it left open closed, so that it does not swallow what follows.
fn closed(body: &str) -> String {
    let mut open: Option<&str> = None;
    for line in body.lines() {
        let line = line.trim_start_matches(['-', ' ']);
        let fence = ['`', '~'].iter().find_map(|mark| {
            let rest = line.trim_start_matches(*mark);
            let fence = &line[..line.len() - rest.len()];
            (fence.len() >= 3).then_some((fence, rest))
        });
        open = match (open, fence) {
            // Closed by at least as much of the same, alone on its line.
            (Some(open), Some((fence, rest)))
                if fence.starts_with(open) && rest.trim().is_empty() =>
            {
                None
            }
            (None, Some((fence, _))) => Some(fence),
            (open, _) => open,
        };
    }
    match open {
        Some(fence) => format!("{body}\n{fence}"),
        None => body.to_owned(),
    }
}

/// The most backticks in a row in `text`.
fn longest_ticks(text: &str) -> usize {
    let runs = text.split(|c| c != '`').map(str::len);
    runs.max().unwrap_or(0)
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
    fn a_teams_plan_shows_all_the_owner_says_yes_to() {
        let own = "1. build it\n\n## Glut checks it with\n\nnothing";
        let plan = Plan::waiting(own).with(TeamPlan {
            plan: own.into(),
            accept: vec![
                "the list is sorted\nby name".into(),
                "it prints `ok`".into(),
                "~~~\nleft open".into(),
            ],
            checks: vec!["cargo test *sorted*".into(), "```make lint".into()],
            parts: Vec::new(),
            large: true,
        });
        let shown = plan.shown();
        for said in [
            "- the list is sorted\n  by name\n- it prints `ok`\n- ~~~\n  left open\n~~~\n\n## ",
            "\n\n````\ncargo test *sorted*\n```make lint\n````\n\n## ",
            tr!(plan_large),
        ] {
            assert!(shown.contains(said), "{said}: {shown}");
        }
        assert!(
            shown.ends_with(&format!("\n\n## {}\n\n{own}", tr!(plan_whole))),
            "what the plan itself says stands last: {shown}"
        );
        assert!(!shown.contains(tr!(plan_parts)) && !shown.contains(tr!(plan_critic)));
        let parts = ["api", "page"].map(|name| glut::planning::PlanPart {
            name: name.into(),
            task: format!("build the {name}"),
        });
        let team = TeamPlan {
            parts: parts.to_vec(),
            large: false,
            ..plan.team.clone().unwrap()
        };
        let plan = Plan {
            critic: Some("Too much at once.\n```\nlook".into()),
            ..plan.with(team)
        };
        let shown = plan.shown();
        assert!(shown.contains("- api: build the api\n- page: build the page"));
        assert!(shown.contains(tr!(plan_small)));
        assert!(shown.contains("Too much at once.\n```\nlook\n```\n\n## "));
        // One agent's own is its words alone.
        assert_eq!(Plan::waiting("go").shown(), "go");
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
