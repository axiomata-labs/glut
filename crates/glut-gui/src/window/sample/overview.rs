//! The overview's samples: a page for each of its tabs, one that looks into an agent at work, and one where it is still
//! empty, one with a file in its place — with a plan, a `TODO.md`, agents, judgements and turns of an invented session.

use std::path::Path;
use std::sync::Arc;

use glut::permissions::settings::SandboxSettings;
use glut::permissions::{Answer, AnswerFuture, AskRequest, Asker};
use glut::talks::{Talk, Talks};
use glut::{Access, Gate, Mode, Rule, RuleSet};
use glut_app::plan::{Plan, State};
use glut_app::reading::Spot;

use super::*;
use crate::file::{OpenFile, Read};
use crate::overview::Tab;
use crate::talk::{Call, CallState};

const PLAN: &str = "## Retry the upload\n\nA dropped connection and a refusal end the same way today. I tell them \
apart and retry only the first.\n\n1. **`src/upload.rs`** — send in a loop, at most three times, the pause doubling \
from 200 ms.\n2. **`src/error.rs`** — a kind of its own for a dropped connection.\n3. **`tests/upload.rs`** — a \
server that drops twice, then answers.\n\nNothing else changes. The timeout stays at 30 s.";
const TODOS: &str = "# Nordlicht\n\nWhat is to be done before 1.5.\n\n## Upload\n\n- [ ] Retry when the connection \
drops\n  - [x] Tell a dropped connection from a refusal\n  - [ ] Test it with a server that drops twice and then \
answers, once with a file of one part and once with one of many\n- [ ] Show how far an upload is\n- [x] One place for \
the limits\n\n## Site\n\n- [ ] Dark colours for the charts\n- [x] The new logo\n";

const CODE: &str = r#"//! Sends files to the server, one after the other.

use std::path::Path;
use std::time::Duration;

use reqwest::Client;
use tokio::time::sleep;

/// How often a dropped connection is tried again.
const RETRIES: u32 = 3;

/// Sends the file at `path`; a refusal of the server's is final.
///
/// # Errors
///
/// The server refused, or the connection dropped more than [`RETRIES`] times.
pub async fn upload(client: &Client, url: &str, path: &Path) -> Result<(), Error> {
    let body = tokio::fs::read(path).await?;
    let mut pause = Duration::from_millis(200);
    for _ in 0..RETRIES {
        match client.put(url).body(body.clone()).send().await {
            Err(err) if err.is_connect() => sleep(pause).await,
            done => return Ok(done?.error_for_status().map(drop)?),
        }
        pause *= 2;
    }
    Err(Error::Dropped { after: RETRIES })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_refusal_is_final() {
        let server = Server::refusing(403).await;
        let sent = upload(&Client::new(), &server.url(), Path::new("a.bin")).await;
        assert!(sent.is_err(), "it was \"sent\" after {} calls", server.calls());
    }
}
"#;

/// Says "always" to every question.
struct Always;

impl Asker for Always {
    fn ask<'a>(&'a self, _request: &'a AskRequest) -> AnswerFuture<'a> {
        Box::pin(async { Answer::AllowAlways })
    }
}

/// The tab `page` is about.
fn tab(page: &str) -> Option<Tab> {
    match page.strip_prefix("overview-")? {
        "agent" | "agent-done" => Some(Tab::Agents),
        "empty" | "file" | "file-find" => Some(Tab::Plan),
        name => Tab::kept_as(name),
    }
}

/// A gate with rules of the settings', and two allowances given in the session.
fn gate() -> Option<Arc<Gate>> {
    let rules = |texts: &[&str]| {
        texts
            .iter()
            .filter_map(|text| Rule::parse(text).ok())
            .collect()
    };
    let rules = RuleSet {
        allow: rules(&["Bash(cargo *)", "Bash(npm run *)"]),
        ask: rules(&["Bash(git push *)"]),
        deny: rules(&["Read(./secrets/**)"]),
    };
    let gate = Arc::new(Gate::new(rules, Mode::AcceptEdits, Arc::new(Always)));
    let runtime = tokio::runtime::Builder::new_current_thread().build().ok()?;
    for command in ["docker compose up database", "make fixtures"] {
        let access = Access::Bash {
            command: command.into(),
            folder: "/tmp".into(),
            unsandboxed: false,
            sandboxed: false,
        };
        runtime.block_on(gate.judge("bash", &access)).ok()?;
    }
    Some(gate)
}

/// Before the conversation: the session works in the project, whose list is written, behind a gate.
pub fn prepare(live: &mut Live, page: &str, project: &Path) {
    if tab(page).is_none() {
        return;
    }
    if page != "overview-empty" {
        std::fs::write(project.join("TODO.md"), TODOS).ok();
    }
    if page.starts_with("overview-file") {
        std::fs::create_dir_all(project.join("src")).ok();
        std::fs::write(project.join("src/upload.rs"), CODE).ok();
        std::fs::create_dir_all(project.join("tests")).ok();
        std::fs::write(project.join("tests/upload.rs"), CODE).ok();
    }
    let parts = live.parts_alone();
    parts.config.cwd = project.to_owned();
    parts.config.sandbox = Some(SandboxSettings::default());
    parts.config.talks = Some(Talks::default());
    if let Some(gate) = gate() {
        parts.tools.set_gate(gate);
    }
}

/// What the tabs show beside what the conversation brought, and the tab of `page` opened.
pub fn pose(view: &mut GlutWindow, page: &str, cx: &mut Context<GlutWindow>) {
    let Some(tab) = tab(page) else { return };
    if let Some(session) = view.shown_session().map(|kept| kept.id.clone()) {
        view.overview.of(&session);
    }
    if page != "overview-empty"
        && let Stage::Talking(live) = &mut view.stage
    {
        live.plan = Some(Plan {
            state: State::Approved(session::mode_label(Mode::AcceptEdits).into()),
            ..Plan::waiting(PLAN)
        });
        used(live);
        agents(live);
        known(live);
        judged(live);
    }
    view.show_overview(tab, cx);
    // How wide the window is it learns only as it is drawn: a narrow one shows it in the conversation's place.
    view.overview.called = true;
    if page.starts_with("overview-file")
        && let Stage::Talking(live) = &view.stage
        && let Some(spot) = Spot::read("src/upload.rs:19-26")
    {
        let folders = live.parts.tools.folders();
        let read = Read::new(spot.into(), &live.parts.config.cwd, folders);
        view.overview.file = read.ok().map(|read| OpenFile::new(read, true));
    }
    if page == "overview-file-find" {
        view.seek_for("retries", cx);
    }
    let at = match page {
        "overview-agent" => |_: &Call| true,
        "overview-agent-done" => |call: &Call| call.state == CallState::Done,
        _ => return,
    };
    if let Stage::Talking(live) = &view.stage
        && let Some((path, _)) = live.talk.agents().into_iter().find(|(_, call)| at(call))
    {
        view.show_agent(None, path, cx);
    }
}

/// What the agents that are done said is still known: the owner may go on with one.
fn known(live: &Live) {
    let talks = live.parts.config.talks.iter();
    for (talks, (_, call)) in
        talks.flat_map(|talks| live.talk.agents().into_iter().map(move |it| (talks, it)))
    {
        talks.keep(Talk {
            id: call.id.clone(),
            number: call.beside,
            label: call.target.clone(),
            prompt: String::new(),
            agent: None,
            in_copy: false,
            messages: Vec::new(),
        });
    }
}

/// Two turns before this one, and what short outputs spared.
fn used(live: &mut Live) {
    live.context_used = 148_600;
    live.meter.lean = (12, 96_000, 31_000);
    live.meter.lean_all = Some((410, 5_400_000));
    live.meter.month = Some(23.4);
    let mut turn = Turn { live, calls: 40 };
    turn.call(
        "mcp__sentry__search_issues",
        r#"{"query":"is:unresolved"}"#,
        "[]",
        true,
    );
}

/// One agent that ended, one that failed, and one at work that sent another.
pub(super) fn agents(live: &mut Live) {
    let mut turn = Turn { live, calls: 20 };
    turn.agent();
    let failed = turn.starts(
        "task",
        r#"{"description":"Ask the server for its limits","prompt":"Which limits does the server name?"}"#,
    );
    turn.event(Event::tool_result(
        1,
        &failed,
        "task",
        false,
        "error: the model did not answer",
    ));
    let id = turn.starts(
        "task",
        r#"{"agent":"tester","description":"Write the test with a server that drops twice","prompt":"Write a test in tests/upload.rs: a server that closes the first two connections and answers the third. Run it and say what came of it."}"#,
    );
    let within = [
        Event::Started {
            model: "deepseek/deepseek-v4".into(),
            cwd: ".".into(),
            tools: Vec::new(),
            prices: None,
        },
        Event::AssistantText {
            turn: 1,
            text: "I look at the server the other tests use.".into(),
        },
        Event::tool_call(1, "b1", "read_file", r#"{"path":"tests/server.rs"}"#),
        Event::tool_result(1, "b1", "read_file", true, "pub struct Server;"),
        Event::Usage {
            turn: 1,
            input_tokens: 12_400,
            cached_input_tokens: 0,
            output_tokens: 960,
        },
        Event::tool_call(
            2,
            "b2",
            "bash",
            r#"{"command":"cargo test --test upload drops_twice"}"#,
        ),
    ];
    for event in within {
        turn.event(Event::Sub {
            depth: 1,
            task: Some(id.clone()),
            event: Box::new(event),
        });
    }
}

fn judged(live: &mut Live) {
    let mut turn = Turn { live, calls: 60 };
    let seen = [
        ("read_file", "src/upload.rs", true, "read-only"),
        ("bash", "cargo test upload", true, "rule Bash(cargo *)"),
        ("network", "index.crates.io", true, "a package registry"),
        ("network", "index.crates.io", true, "a package registry"),
        ("network", "stats.example", false, "not on the list"),
        (
            "bash",
            "docker compose up database",
            true,
            "allowed when asked (once)",
        ),
        ("edit_file", "src/upload.rs", true, "mode accept_edits"),
        (
            "bash",
            "for name in staging production; do curl --silent --fail \"https://$name.nordlicht.example/health\" --max-time 5 | jq '.status, .version, .started'; done",
            false,
            "refused when asked",
        ),
        (
            "bash",
            "git push origin main",
            false,
            "rule Bash(git push *)",
        ),
        (
            "read_file",
            "secrets/key.pem",
            false,
            "rule Read(./secrets/**)",
        ),
        ("bash", "cargo fmt", true, "rule Bash(cargo *)"),
    ];
    for (at, (tool, target, allowed, reason)) in seen.into_iter().enumerate() {
        turn.judged(&format!("judged-{at}"), tool, target, allowed, reason);
    }
}
