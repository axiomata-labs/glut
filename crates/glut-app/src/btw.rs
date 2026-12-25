//! A side question (`/btw`, T57): the owner asks something briefly — about the session they are in or another one that
//! runs — without disturbing the turn under way or filling any conversation. It goes to the asked session's own model
//! as the real messages with the same tools on offer, so the provider's cache of them answers the most of it; no tool
//! is ever run. The answer streams to whoever asked, and stands in a card of the screen's own.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use glut::model::Role;
use glut::{ChatModel, Message, Model, Piece, Prices, ToolSpec};
use tokio::sync::mpsc;

use crate::session::Report;
pub use crate::session::{Answered, Came};

/// How much of the turn under way the question carries, its newest part.
const UNDER_WAY_CHARS: usize = 60_000;
/// How long one step of it may be.
const STEP_CHARS: usize = 600;
/// How much of a conversation sent as text the question carries ([`crate::session::as_text`]).
const AS_TEXT_CHARS: usize = 200_000;
/// How much of the owner's message under way the question carries.
const PROMPT_CHARS: usize = 8_000;
/// The longest answer, in tokens: a side question is answered briefly.
const SIDE_TOKENS: u32 = 4_000;

/// The side questions asked in this process: a late piece of one replaced or closed finds no card.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// The number of a new side question, its own among all of the process.
pub fn number() -> u64 {
    ASKED.fetch_add(1, Ordering::Relaxed)
}

/// What follows `/btw`, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asking {
    /// The first word, where more follow: it may name another agent.
    pub to: Option<String>,
    /// What follows that word, or all of it.
    pub question: String,
    /// All of it: the question where the first word names nobody.
    pub whole: String,
}

impl Asking {
    /// `None` for nothing written.
    pub fn read(rest: &str) -> Option<Self> {
        let whole = rest.trim();
        if whole.is_empty() {
            return None;
        }
        let (to, question) = match whole.split_once(char::is_whitespace) {
            Some((first, question)) => (Some(first.to_owned()), question.trim()),
            None => (None, whole),
        };
        Some(Self {
            to,
            question: question.to_owned(),
            whole: whole.to_owned(),
        })
    }
}

/// What the asked session lends a side question: its model, and the conversation as its next call would begin.
pub struct Asked {
    pub model: Arc<Model>,
    pub prices: Option<Prices>,
    /// Whether its model sees images, as its provider's list says; `None`: unknown.
    pub sees_images: Option<bool>,
    /// Its conversation: between turns the session's, while one runs the one it began with.
    pub conversation: Vec<Message>,
    /// The tools its last call offered; `None` before it called a model in this window (a session opened again).
    pub tools: Option<Vec<ToolSpec>>,
    /// While a turn runs: the owner's message it works on, and what it did of it so far.
    pub under_way: Option<UnderWay>,
}

/// The turn a side question comes into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnderWay {
    pub prompt: String,
    /// The images that message carries: the conversation the turn began with holds them not yet.
    pub images: Vec<glut::images::Image>,
    /// Its steps as text, a line each.
    pub steps: String,
}

/// What the call sends: the messages and the tools on offer. Between turns the conversation is the one the last call
/// began with, so the provider's cache holds its head; while a turn runs it is the one that turn began with, whose
/// system prompt the turn wrote anew — the same but for a day or a role changed since. Older thinking is left out as
/// the loop leaves it out, its images as the loop sends them.
pub fn request(asked: &Asked, question: &str) -> (Vec<Message>, Vec<ToolSpec>) {
    let asked_before = asked
        .conversation
        .iter()
        .any(|message| message.role == Role::User);
    sent(
        asked,
        framed(question, asked.under_way.as_ref(), asked_before),
    )
}

/// [`request`] with `ask` as the last message, as it stands.
pub(crate) fn sent(asked: &Asked, ask: String) -> (Vec<Message>, Vec<ToolSpec>) {
    let called_tools = asked
        .conversation
        .iter()
        .any(|message| !message.tool_calls.is_empty() || message.role == Role::Tool);
    match &asked.tools {
        // Tool calls without the tools that made them: a model then tends to go on calling them in its raw markup
        // (as a handoff found) — the conversation goes as text, which no cache holds anyway.
        None if called_tools => {
            let text = crate::session::as_text(&asked.conversation, AS_TEXT_CHARS);
            let messages = vec![
                Message::system(SYSTEM),
                with_turn_images(
                    Message::user(format!(
                        "The conversation so far, between the lines:\n----\n{text}\n----\n\n{ask}"
                    )),
                    asked.under_way.as_ref(),
                ),
            ];
            let messages = glut::run::sendable(&messages, asked.sees_images).into_owned();
            (messages, Vec::new())
        }
        tools => {
            let mut messages = asked.conversation.clone();
            if messages
                .first()
                .is_none_or(|first| first.role != Role::System)
            {
                messages.insert(0, Message::system(SYSTEM));
            }
            messages.push(with_turn_images(
                Message::user(ask),
                asked.under_way.as_ref(),
            ));
            let messages = glut::run::sendable(&messages, asked.sees_images).into_owned();
            (messages, tools.clone().unwrap_or_default())
        }
    }
}

/// The question with the images of the message under way: the model sees what the owner showed it, as the turn does.
fn with_turn_images(mut message: Message, under_way: Option<&UnderWay>) -> Message {
    if let Some(turn) = under_way {
        message.images = turn.images.clone();
    }
    message
}

/// The system prompt of a side question that has no session's own to go after.
const SYSTEM: &str = "You answer the owner's side questions about a coding session. You have no tools; answer briefly.";

/// The owner's question, framed so the model answers it from what it knows and leaves its work alone.
/// `asked_before`: whether the session was ever given a message — an agent at rest says so, or a model asked what it
/// does makes up a task (the owner saw one invent an article it was never asked for).
fn framed(question: &str, under_way: Option<&UnderWay>, asked_before: bool) -> String {
    let mut text = String::from(
        "[A side question from the owner. Answer it briefly from what you know and what the conversation shows. Do \
         not call any tool and do not go on with the work: this answer goes to the owner alone and is not part of \
         it.]\n\n",
    );
    match under_way {
        None if asked_before => text.push_str("You are not working on anything right now.\n\n"),
        None => text.push_str(
            "You are not working on anything right now: nothing has been asked of you in this session yet.\n\n",
        ),
        Some(_) => {}
    }
    if let Some(turn) = under_way {
        text.push_str(&format!(
            "You are working on this message of the owner's right now:\n----\n{}\n----\n",
            piece_of(turn.prompt.trim(), PROMPT_CHARS)
        ));
        if turn.steps.trim().is_empty() {
            text.push_str("You have done nothing of it yet.\n\n");
        } else {
            text.push_str(&format!(
                "What you did of it so far:\n----\n{}\n----\n\n",
                turn.steps.trim_end()
            ));
        }
    }
    text.push_str(&format!("The side question:\n{}", question.trim()));
    text
}

/// A step of the turn under way, as the screen that shows it knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step<'a> {
    /// The owner's words, sent while it worked.
    Owner(&'a str),
    /// The model's own.
    Answer(&'a str),
    Tool {
        name: &'a str,
        target: &'a str,
        stands: Stands,
    },
    /// What a subagent was given.
    Agent { task: &'a str, stands: Stands },
}

/// How a call of the turn stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    Running,
    Done,
    Failed,
    Refused,
}

impl Stands {
    /// In words for the model.
    fn said(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Refused => "refused",
        }
    }
}

/// The turn under way on `prompt` and its `images`, `steps` what it did so far — the newest part where that is long.
pub fn under_way<'a>(
    prompt: &str,
    images: &[glut::images::Image],
    steps: impl IntoIterator<Item = Step<'a>>,
) -> UnderWay {
    let mut said = String::new();
    for step in steps {
        let line = match step {
            Step::Owner(text) => format!("[owner, while you worked] {}", piece(text)),
            Step::Answer(text) if text.trim().is_empty() => continue,
            Step::Answer(text) => format!("[you] {}", piece(text)),
            Step::Tool {
                name,
                target,
                stands,
            } => format!("[tool {name}] {} ({})", piece(target), stands.said()),
            Step::Agent { task, stands } => {
                format!("[subagent] {} ({})", piece(task), stands.said())
            }
        };
        said.push_str(&line);
        said.push('\n');
    }
    let count = said.chars().count();
    if count > UNDER_WAY_CHARS {
        said = said.chars().skip(count - UNDER_WAY_CHARS).collect();
    }
    UnderWay {
        prompt: prompt.to_owned(),
        images: images.to_vec(),
        steps: said,
    }
}

/// One step's text on one line, cut short.
fn piece(text: &str) -> String {
    let line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    piece_of(&line, STEP_CHARS)
}

/// `text`'s first `most` characters, and how many more there were.
fn piece_of(text: &str, most: usize) -> String {
    let count = text.chars().count();
    if count <= most {
        return text.to_owned();
    }
    let kept: String = text.chars().take(most).collect();
    format!("{kept} … ({} more characters)", count - most)
}

/// A side question on its way: dropping it ends its call.
pub struct Call(tokio::task::JoinHandle<()>);

impl Call {
    /// `work` in the background. Inside a runtime.
    pub(crate) fn new(work: impl Future<Output = ()> + Send + 'static) -> Self {
        Call(tokio::spawn(work))
    }

    /// A call that asks nothing, for a screen's tests. Inside a runtime.
    pub fn idle() -> Self {
        Call(tokio::spawn(async {}))
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Sends the side question in the background, each piece of its answer — and its end — reported as
/// [`Report::Side`] under `id`.
pub fn ask(
    model: Arc<Model>,
    messages: Vec<Message>,
    tools: Vec<ToolSpec>,
    id: u64,
    reports: mpsc::UnboundedSender<Report>,
) -> Call {
    Call(tokio::spawn(async move {
        let pieces = reports.clone();
        let mut on_piece = move |piece: Piece<'_>| {
            let came = match piece {
                Piece::Text(text) => Came::Text(text.to_owned()),
                Piece::Reasoning(text) => Came::Thinking(text.to_owned()),
            };
            let _ = pieces.send(Report::Side(id, came));
        };
        let reply = model
            .complete_streaming(&messages, &tools, Some(SIDE_TOKENS), &mut on_piece)
            .await;
        let done = reply
            .map(|reply| {
                let text = reply.message.content.filter(|text| !text.trim().is_empty());
                let wanted_tools = !reply.message.tool_calls.is_empty()
                    || text.as_deref().is_some_and(crate::session::calls_tools);
                Answered {
                    usage: reply.usage,
                    text,
                    wanted_tools,
                }
            })
            .map_err(|err| err.to_string());
        let _ = reports.send(Report::Side(id, Came::Done(done)));
    }))
}

/// How a side question stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Asking,
    Answered,
    /// It wanted to look something up: its call dropped.
    WantedTools,
    Failed,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(
        conversation: Vec<Message>,
        tools: Option<Vec<ToolSpec>>,
        under_way: Option<UnderWay>,
    ) -> Asked {
        let (_, engine) = crate::session::for_tests();
        Asked {
            model: engine.model,
            prices: None,
            sees_images: None,
            conversation,
            tools,
            under_way,
        }
    }

    fn tool(name: &str) -> ToolSpec {
        ToolSpec {
            name: name.into(),
            description: String::new(),
            parameters: serde_json::json!({"type": "object"}),
        }
    }

    fn called() -> Vec<Message> {
        let call: glut::ToolCall = serde_json::from_value(serde_json::json!({
            "id": "c1", "type": "function", "function": {"name": "bash", "arguments": "{\"command\":\"ls\"}"}
        }))
        .unwrap();
        let mut answer = Message::user("Looking.");
        answer.role = Role::Assistant;
        answer.tool_calls = vec![call];
        let mut result = Message::user("a.rs");
        result.role = Role::Tool;
        result.tool_call_id = Some("c1".into());
        let mut done = Message::user("Done.");
        done.role = Role::Assistant;
        vec![
            Message::system("You are Glut."),
            Message::user("List it"),
            answer,
            result,
            done,
        ]
    }

    #[test]
    fn an_agent_at_rest_is_told_so_and_one_never_asked_that_it_has_no_task() {
        let asked_text = |conversation: Vec<Message>, under_way: Option<UnderWay>| {
            let (messages, _) =
                request(&asked(conversation, None, under_way), "what are you doing?");
            messages
                .last()
                .and_then(|m| m.content.clone())
                .unwrap_or_default()
        };
        let fresh = asked_text(vec![Message::system("You are a reviewer.")], None);
        assert!(fresh.contains("nothing has been asked of you"), "{fresh}");
        let resting = asked_text(called(), None);
        assert!(
            resting.contains("not working on anything")
                && !resting.contains("nothing has been asked"),
            "{resting}"
        );
        let working = asked_text(
            vec![
                Message::system("You are a reviewer."),
                Message::user("Review it"),
            ],
            Some(under_way("Review it", &[], [])),
        );
        assert!(!working.contains("not working on anything"), "{working}");
    }

    #[test]
    fn a_side_question_goes_after_the_conversation_as_it_is_with_its_tools_so_the_cache_holds() {
        let conversation = called();
        let (messages, tools) = request(
            &asked(conversation.clone(), Some(vec![tool("bash")]), None),
            "why ls?",
        );
        assert_eq!(
            messages[..conversation.len()],
            conversation[..],
            "the head unchanged"
        );
        assert_eq!(messages.len(), conversation.len() + 1);
        let last = messages.last().unwrap();
        assert_eq!(last.role, Role::User);
        let text = last.content.as_deref().unwrap();
        assert!(text.contains("Do not call any tool"), "{text}");
        assert!(text.ends_with("The side question:\nwhy ls?"), "{text}");
        assert!(
            !text.contains("You are working on") && text.contains("not working on anything"),
            "no turn under way: {text}"
        );
        assert_eq!(tools, vec![tool("bash")]);
    }

    #[test]
    fn the_images_of_the_message_under_way_go_with_the_question() {
        let image = glut::images::Image {
            number: 1,
            path: "/kept/receipt".into(),
            media: "image/png".into(),
            width: 420,
            height: 440,
            bytes: 24_911,
        };
        let turn = under_way(
            "does total() agree with [image #1]?",
            std::slice::from_ref(&image),
            [],
        );
        for tools in [Some(vec![tool("bash")]), None] {
            let (messages, _) = request(
                &asked(called(), tools, Some(turn.clone())),
                "what is on it?",
            );
            let last = messages.last().unwrap();
            assert_eq!(
                last.images,
                std::slice::from_ref(&image),
                "the question shows the image the turn was given"
            );
        }
        let (messages, _) = request(&asked(called(), None, None), "what is on it?");
        assert!(
            messages.iter().all(|message| message.images.is_empty()),
            "between turns none is added"
        );
    }

    #[test]
    fn tool_calls_without_their_tools_go_as_text_and_a_new_session_gets_a_system_prompt() {
        let (messages, tools) = request(&asked(called(), None, None), "why?");
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].role, Role::System);
        let text = messages[1].content.as_deref().unwrap();
        assert!(text.contains("[tool bash] {\"command\":\"ls\"}"), "{text}");
        assert!(tools.is_empty());
        let (messages, _) = request(&asked(Vec::new(), None, None), "hello?");
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].content.as_deref(), Some(SYSTEM));
    }

    #[test]
    fn the_turn_under_way_is_told_step_by_step() {
        let steps = [
            Step::Tool {
                name: "read_file",
                target: "src/parse.rs",
                stands: Stands::Running,
            },
            Step::Answer("The bug is\nin the lexer."),
            Step::Answer(" "),
            Step::Owner("also the tests"),
            Step::Agent {
                task: "look for others",
                stands: Stands::Refused,
            },
        ];
        let turn = under_way("Fix the parser", &[], steps);
        assert_eq!(
            turn.steps,
            "[tool read_file] src/parse.rs (running)\n[you] The bug is in the lexer.\n[owner, while you worked] also \
             the tests\n[subagent] look for others (refused)\n"
        );
        let (messages, _) = request(&asked(Vec::new(), None, Some(turn)), "how far?");
        let text = messages[1].content.as_deref().unwrap();
        assert!(
            text.contains("right now:\n----\nFix the parser\n----"),
            "{text}"
        );
        assert!(text.contains("so far:\n----\n[tool read_file]"), "{text}");
        let quiet = under_way("Fix the parser", &[], []);
        let (messages, _) = request(&asked(Vec::new(), None, Some(quiet)), "how far?");
        assert!(
            messages[1]
                .content
                .as_deref()
                .unwrap()
                .contains("done nothing of it yet")
        );
    }

    #[test]
    fn the_first_word_may_name_whom_it_asks() {
        assert_eq!(Asking::read("  "), None);
        let one = Asking::read(" why? ").unwrap();
        assert_eq!((one.to, one.question.as_str()), (None, "why?"));
        let two = Asking::read("critic  how far?").unwrap();
        assert_eq!(two.to.as_deref(), Some("critic"));
        assert_eq!(
            (two.question.as_str(), two.whole.as_str()),
            ("how far?", "critic  how far?")
        );
    }
}
