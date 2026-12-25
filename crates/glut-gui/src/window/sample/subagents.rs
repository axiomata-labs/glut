//! The samples of subagents beside the turns, on a model that answers by a script: two at work while the owner may write
//! (`subagents`), one of them with a question (`subagents-asks`), and quitting while they work (`subagents-quit`).

use glut_app::beside::testing::{self, says};

use super::*;

const TASKS: [(&str, &str); 2] = [
    (
        "Find every place that sends",
        "Which files send something to the server?",
    ),
    (
        "Run the tests of the upload",
        "Run them and say what fails.",
    ),
];
const ASKED: &str =
    "Look for every place that sends to the server, and run the upload's tests meanwhile.";
/// Longer than a picture takes, in milliseconds.
const LONG: u64 = 60_000;

pub fn live(project: &Path, page: &str, runtime: &Handle) -> Live {
    let calls = TASKS.iter().enumerate().map(|(at, (label, prompt))| {
        let arguments = json!({"description": label, "prompt": prompt}).to_string();
        json!({"index": at, "id": format!("t{at}"), "type": "function",
               "function": {"name": "task", "arguments": arguments}})
    });
    let gives = json!({"role": "assistant", "content": "I give both to subagents.",
                       "tool_calls": calls.collect::<Vec<_>>()});
    let told = "Both are at work. I tell you as soon as one is back; ask me anything until then.";
    let mut script = testing::Script::from([(ASKED, vec![(0, gives), (0, says(told))])]);
    script.extend(TASKS.map(|(_, prompt)| (prompt, vec![(LONG, says("Done."))])));
    let (parts, mut engine, reports, mut heard) = runtime.block_on(testing::session(script));
    engine.window = Some((200_000, "openrouter"));
    let (_, inbox) = mpsc::unbounded_channel();
    let inbox = Arc::new(tokio::sync::Mutex::new(inbox));
    let wanted = Wanted::new(project.to_owned());
    let mut live = Live::new(wanted, parts, engine, reports, inbox);
    live.go(runtime, ASKED, Vec::new(), None);
    live.kept.title = "Retry the upload when the connection drops".into();
    runtime.block_on(async {
        while live.busy() {
            let Some(report) = heard.recv().await else {
                break;
            };
            live.take(report);
        }
    });
    if page == "subagents-asks" {
        let (reply, answer) = tokio::sync::oneshot::channel();
        // Held for the picture: a question nobody waits for would be dropped.
        std::mem::forget(answer);
        let request = AskRequest {
            tool: "bash".into(),
            target: "cargo test upload -- --ignored".into(),
            scopes: vec!["cargo test *".into(), "cargo *".into()],
            from: Some(TASKS[1].0.into()),
            plugin: None,
            keychain: false,
            unsandboxed: false,
            note: None,
        };
        live.take(Report::Ask(request, reply));
    }
    live
}
