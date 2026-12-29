//! A session whose model answers by a script, for the tests of whoever shows subagents beside the turns.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use glut::paths::Real as _;
use glut::permissions::settings::SandboxSettings;
use glut::permissions::{Mode, Rule};
use glut::tools::shell::{ShellOptions, shell_tools};
use glut::{Event, EventSink, Gate, RuleSet, SharedSink, setup, skills};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

use crate::session::{self, Engine, OnScreen, Parts, Report};
use crate::{helpers, worktree};

/// What a model answers to the conversation that begins with these words, each after some milliseconds.
pub type Script = HashMap<&'static str, Vec<(u64, Value)>>;

/// A model server that answers by `script`.
async fn server(script: Script) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let root = format!("http://{}", listener.local_addr().unwrap());
    let script = Arc::new(Mutex::new(script));
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let script = Arc::clone(&script);
            tokio::spawn(async move {
                let asked = body(&mut socket).await;
                let messages = asked["messages"].as_array().cloned().unwrap_or_default();
                let first = messages.iter().find(|message| message["role"] == "user");
                let first = first.and_then(|message| message["content"].as_str());
                let first = first.unwrap_or_default().to_owned();
                let next = {
                    let mut script = script.lock().unwrap();
                    let left = script
                        .iter_mut()
                        .find(|(words, _)| first.starts_with(*words));
                    left.filter(|(_, left)| !left.is_empty())
                        .map(|(_, left)| left.remove(0))
                };
                let (pause, delta) = next.unwrap_or_else(|| (0, says("nothing more")));
                tokio::time::sleep(Duration::from_millis(pause)).await;
                let piece = json!({"choices": [{"index": 0, "delta": delta}]});
                let used = json!({"choices": [], "usage": {
                    "prompt_tokens": 3, "completion_tokens": 1, "total_tokens": 4
                }});
                let answer = format!("data: {piece}\n\ndata: {used}\n\ndata: [DONE]\n\n");
                let reply = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\n\
                     connection: close\r\n\r\n{answer}",
                    answer.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            });
        }
    });
    root
}

async fn body(socket: &mut tokio::net::TcpStream) -> Value {
    let (mut read, mut buffer) = (Vec::new(), [0u8; 8192]);
    loop {
        let count = socket.read(&mut buffer).await.unwrap();
        read.extend_from_slice(&buffer[..count]);
        let text = String::from_utf8_lossy(&read).into_owned();
        let Some((head, rest)) = text.split_once("\r\n\r\n") else {
            continue;
        };
        let head = head.to_lowercase();
        let length = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|length| length.trim().parse().ok())
            .unwrap_or(0);
        if rest.len() >= length || count == 0 {
            return serde_json::from_str(rest).unwrap_or_default();
        }
    }
}

/// A reply of `text`.
pub fn says(text: &str) -> Value {
    json!({"role": "assistant", "content": text})
}

/// A reply that gives a subagent each of `prompts`, by the calls `t0`, `t1`, ….
pub fn sends(prompts: &[&str]) -> Value {
    tasks(prompts, false)
}

/// [`sends`] for subagents that change files.
pub fn sends_to_edit(prompts: &[&str]) -> Value {
    tasks(prompts, true)
}

/// A reply that writes `text` into the file `path`.
pub fn writes(path: &str, text: &str) -> Value {
    let arguments = json!({"path": path, "content": text});
    calls("write_file", &arguments.to_string())
}

/// A reply that takes over the work of subagent `number`.
pub fn takes(number: u64) -> Value {
    let arguments = json!({"helper": crate::beside::name_of(number)});
    calls(helpers::TAKE, &arguments.to_string())
}

fn tasks(prompts: &[&str], edits: bool) -> Value {
    let calls = prompts.iter().enumerate().map(|(at, prompt)| {
        let mut arguments = json!({"description": format!("do {prompt}"), "prompt": prompt});
        if edits {
            arguments["edits"] = json!(true);
        }
        json!({"index": at, "id": format!("t{at}"), "type": "function",
               "function": {"name": "task", "arguments": arguments.to_string()}})
    });
    json!({"role": "assistant", "tool_calls": calls.collect::<Vec<_>>()})
}

/// A reply that calls `tool`, by the id `c`.
pub fn calls(tool: &str, arguments: &str) -> Value {
    let function = json!({"name": tool, "arguments": arguments});
    let call = json!({"index": 0, "id": "c", "type": "function", "function": function});
    json!({"role": "assistant", "tool_calls": [call]})
}

/// A reply that leaves `command` running in the background.
pub fn leaves_running(command: &str) -> Value {
    let arguments = json!({"command": command, "run_in_background": true});
    calls("bash", &arguments.to_string())
}

/// Gives `parts` a shell of its own, without a sandbox: only for commands that write nothing.
pub fn with_shell(parts: &mut Parts) {
    let options = ShellOptions {
        #[cfg(unix)]
        shell: "/bin/sh".into(),
        profile: false,
        sandbox: None,
        ..ShellOptions::from_environment()
    };
    let tools = shell_tools(&std::env::temp_dir(), options);
    parts.tools.extend(tools.expect("a shell"));
}

/// Writes an answer that cost `usd` into the books below `home`.
pub fn pays(home: &std::path::Path, usd: u64) {
    let prices = glut::Prices {
        input_per_m: 0.0,
        cached_input_per_m: None,
        output_per_m: 1.0,
    };
    let usage = glut::Usage {
        output_tokens: usd * 1_000_000,
        ..Default::default()
    };
    glut::spending::Books::new(home, "openrouter", Some(prices)).count("big", &usage);
}

/// Tells the events as a session's own sink does.
struct ToReports(mpsc::UnboundedSender<Report>);

impl EventSink for ToReports {
    fn emit(&mut self, event: Event) {
        let _ = self.0.send(Report::Event(event));
    }
}

/// What a session is made of, and its reports.
pub type Made = (
    Parts,
    Engine,
    mpsc::UnboundedSender<Report>,
    mpsc::UnboundedReceiver<Report>,
);

/// [`Made`] for a session on `script`.
pub async fn session(script: Script) -> Made {
    let (mut parts, mut engine) = session::for_tests();
    engine.endpoint.base_url = server(script).await + glut::model::TESTS_MANY;
    let model = glut::Model::new(engine.endpoint.clone(), Default::default());
    engine.model = Arc::new(model.expect("a model of the test's own"));
    let (send, heard) = mpsc::unbounded_channel();
    parts.sink = SharedSink::new(Box::new(ToReports(send.clone())));
    (parts, engine, send, heard)
}

/// Has the session of `parts`, which reports to `reports`, work in a repository of its own that `name` tells apart,
/// where it may lead: with the tools and the sandbox of one the owner starts, in the mode `mode`, `allowed` by rules
/// what a test is not about. The repository; it lies in [`Parts::home`]'s parent.
pub async fn in_a_repository(
    name: &str,
    parts: &mut Parts,
    reports: &mpsc::UnboundedSender<Report>,
    mode: Mode,
    allowed: &[&str],
) -> PathBuf {
    let (home, repo) = worktree::testing::repo(name);
    std::fs::create_dir_all(&home).unwrap();
    let (home, repo) = (home.real().unwrap(), repo.real().unwrap());
    let rules = RuleSet {
        allow: (allowed.iter().map(|rule| Rule::parse(rule).unwrap())).collect(),
        ..RuleSet::default()
    };
    let asker = OnScreen::new(reports.clone(), Arc::clone(&parts.host));
    let gate = Gate::new(rules, mode, Arc::new(asker));
    let sandbox = SandboxSettings::default();
    let tools = setup::toolbox(
        &repo,
        &Arc::new(skills::Catalog::default()),
        gate,
        Vec::new(),
        sandbox.clone(),
        setup::Extras::default(),
        &mut parts.sink.clone(),
    )
    .await;
    parts.tools = tools.expect("the tools of a session");
    let take = helpers::Take::new(reports.clone());
    parts.tools.extend([Box::new(take) as Box<dyn glut::Tool>]);
    parts.config.cwd.clone_from(&repo);
    parts.config.agents = Arc::new(glut::agents::Catalog::default().with_glut_own());
    parts.config.sandbox = Some(sandbox);
    parts.config.snapshots = Some(home.join(".glut").join("snapshots"));
    parts.home = home;
    parts.pane_link.set_lead(true);
    repo
}
