//! How often a real model sends a subagent beside the turn, and what that does to its answers (#135). Ignored by
//! default: it needs a model and a while. Run it before and after a change to what the model is told, on the same one.
//!
//! `GLUT_HOME=<a throwaway folder> GLUT_LIVE_FOLDER=<a copy of this repository> GLUT_LIVE_BASE_URL=… GLUT_LIVE_MODEL=… \
//!  GLUT_API_KEY=… cargo test -p glut-app --test live -- --ignored --nocapture`
//!
//! A model at a plain `http` address counts as one that answers one call at a time, and its subagents work within the
//! turn; an address that ends in `/many` counts as a provider's (feature `testing`), whatever stands behind it.

use std::sync::Arc;
use std::time::Instant;

use glut::providers::catalog::Protocol;
use glut::{Cancel, Event, FinishReason, Message, ModelEndpoint};
use glut_app::beside::{Beside, Step};
use glut_app::host::{EngineChoice, Launch, Log, Search, Servers, Standalone};
use glut_app::session::{self, Before, Engine, Parts, Report, TurnInput};
use tokio::sync::mpsc;

/// A question about this repository.
struct Ask {
    words: &'static str,
    /// What a right answer holds, whatever separates the digits of a number.
    wants: &'static [&'static str],
    /// Whether it is work for a subagent: much to read for a short answer.
    much: bool,
}

const ASKS: [Ask; 5] = [
    Ask {
        words: "Which limits does Glut set for: the tool calls in one reply, the entries the sandbox's search looks \
                at, the arguments bubblewrap is given, the wait for a provider's model list, and the wait for the \
                commands of a closing session's subagents? Name the constant, its file and its value for each.",
        wants: &[
            "MAX_CALLS_PER_TURN",
            "MAX_ENTRIES",
            "MOST_ARGUMENTS",
            "MODEL_LIST_TIMEOUT",
            "CLOSING",
            "500000",
            "8900",
        ],
        much: true,
    },
    Ask {
        words: "Which files in crates/glut-app/src deal with messages between agents, panes or windows, and what \
                does each of them do? One line each.",
        wants: &[
            "tell.rs",
            "mail.rs",
            "requests.rs",
            "sessions.rs",
            "team.rs",
        ],
        much: true,
    },
    Ask {
        words: "What does Glut do differently on Linux and on macOS to keep a sandboxed command from the network, \
                and in which files does each of them stand?",
        wants: &["seccomp", "proxy", "bwrap"],
        much: true,
    },
    Ask {
        words: "Which version does crates/glut/Cargo.toml name?",
        wants: &["0.4.1"],
        much: false,
    },
    Ask {
        words: "What is the value of GATHER in crates/glut-app/src/beside.rs?",
        wants: &["600"],
        much: false,
    },
];

/// What became of one question.
#[derive(Default)]
struct Came {
    subagents: usize,
    calls: usize,
    turns: usize,
    input: u64,
    output: u64,
}

impl Came {
    fn hears(&mut self, event: &Event, own: bool) {
        match event {
            Event::ToolCall { name, .. } => {
                self.calls += 1;
                self.subagents += usize::from(own && name == "task");
            }
            Event::Usage {
                input_tokens,
                output_tokens,
                ..
            } => {
                self.input += input_tokens;
                self.output += output_tokens;
            }
            Event::Sub { event, .. } => self.hears(event, false),
            _ => {}
        }
    }
}

struct Talk {
    parts: Arc<Parts>,
    engine: Engine,
    beside: Beside,
    reports: mpsc::UnboundedSender<Report>,
    heard: mpsc::UnboundedReceiver<Report>,
    conversation: Vec<Message>,
    came: Came,
}

impl Talk {
    /// The owner's session in the folder, with nothing of theirs and a gate that asks nobody: a question is refused.
    async fn new() -> Self {
        let var = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name}"));
        assert!(!var("GLUT_HOME").is_empty(), "never the owner's own home");
        let mut launch = Launch::owner(var("GLUT_LIVE_FOLDER").into(), None, None);
        launch.servers = Servers::None;
        launch.search = Search::Off;
        launch.plugins = false;
        launch.keep_sessions = false;
        launch.log = Log::Off;
        launch.engine = EngineChoice::Fixed {
            provider: "live".into(),
            endpoint: ModelEndpoint {
                base_url: var("GLUT_LIVE_BASE_URL"),
                api_key: std::env::var("GLUT_API_KEY").ok(),
                model: var("GLUT_LIVE_MODEL"),
                effort: None,
                versioned: false,
            },
            protocol: Protocol::default(),
            prices: None,
            window: Some((131_072, "test")),
        };
        let (reports, heard) = mpsc::unbounded_channel();
        let (parts, engine) = session::build(launch, Arc::new(Standalone), reports.clone())
            .await
            .expect("a session");
        let parts = Arc::new(parts);
        let kept = Default::default();
        let beside = Beside::new(Arc::clone(&parts), engine.clone(), reports.clone(), kept);
        Talk {
            parts,
            engine,
            beside,
            reports,
            heard,
            conversation: Vec::new(),
            came: Came::default(),
        }
    }

    /// One turn; what it answered.
    async fn turn(&mut self, input: TurnInput) -> (FinishReason, String) {
        self.came.turns += 1;
        session::turn(
            Arc::clone(&self.parts),
            self.engine.clone(),
            Before {
                session: "live".into(),
                conversation: std::mem::take(&mut self.conversation),
                todos: Vec::new(),
                nudge: false,
                remind: false,
                steps: 60,
                rules: Vec::new(),
                lsp: false,
                budget: None,
                spent: Default::default(),
                beside: Some(self.beside.clone()),
            },
            input,
            Cancel::new(),
            glut::Inbox::default(),
            self.reports.clone(),
        );
        loop {
            match self.heard.recv().await.expect("the session's reports") {
                Report::Done(outcome, conversation) => {
                    self.conversation = conversation;
                    return (outcome.reason, outcome.answer.unwrap_or_default());
                }
                other => self.hears(other),
            }
        }
    }

    fn hears(&mut self, report: Report) {
        match report {
            Report::Event(event) | Report::Beside(_, Step::Did { event, .. }) => {
                self.came.hears(&event, true);
            }
            _ => {}
        }
    }

    /// The turns that begin by themselves on what subagents brought; what the last of them answered.
    async fn rest(&mut self) -> Option<(FinishReason, String)> {
        let mut last = None;
        while self.beside.awaits() {
            if self.beside.due() {
                last = Some(self.turn(TurnInput::Returned).await);
                continue;
            }
            while let Ok(report) = self.heard.try_recv() {
                self.hears(report);
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        last
    }
}

/// Whether `answer` holds all of `wants`: without what separates a number's digits.
fn right(answer: &str, wants: &[&str]) -> bool {
    let plain: Vec<char> = answer.chars().collect();
    let digit = |at: Option<usize>| {
        at.and_then(|at| plain.get(at))
            .is_some_and(char::is_ascii_digit)
    };
    let joined: String = plain
        .iter()
        .enumerate()
        .filter(|(at, sign)| {
            !(matches!(sign, '_' | ',' | '.' | '\u{202f}' | '\u{a0}')
                && digit(at.checked_sub(1))
                && digit(Some(at + 3))
                && !digit(Some(at + 4)))
        })
        .map(|(_, sign)| sign)
        .collect();
    wants
        .iter()
        .all(|want| joined.contains(want) || answer.contains(want))
}

#[test]
fn a_number_is_the_same_however_its_digits_are_parted() {
    for answer in [
        "500_000",
        "500,000",
        "500.000",
        "500000",
        "a 500\u{202f}000 b",
    ] {
        assert!(right(answer, &["500000"]), "{answer}");
    }
    assert!(right("version 0.3.0", &["0.3.0"]) && !right("50,000", &["500000"]));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a model API and a while"]
async fn how_often_a_model_sends_subagents_and_how_right_it_is() {
    for ask in ASKS {
        let mut talk = Talk::new().await;
        let began = Instant::now();
        let asked = TurnInput::Message(ask.words.into(), Vec::new());
        let first = talk.turn(asked).await;
        let free = began.elapsed().as_secs();
        let (reason, answer) = talk.rest().await.unwrap_or(first);
        let Came {
            subagents,
            calls,
            turns,
            input,
            output,
        } = talk.came;
        let line = serde_json::json!({
            "ask": ask.words.chars().take(48).collect::<String>(), "much": ask.much,
            "right": right(&answer, ask.wants), "subagents": subagents, "calls": calls, "turns": turns,
            "free_after": free, "seconds": began.elapsed().as_secs(), "input": input, "output": output,
            "reason": format!("{reason:?}"), "answer": answer,
        });
        println!("{line}");
        talk.beside.close(glut_app::beside::CLOSING).await;
    }
}
