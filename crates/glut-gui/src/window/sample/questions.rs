//! The questions of the samples: each kind of card, with what Details shows beside it.

use glut::mcp::elicit::{self, Asked};
use glut::permissions::AskRequest;
use glut::planning::EXIT_PLAN;
use serde_json::json;
use tokio::sync::oneshot;

use crate::asks::{Details, GateAsk, What};
use crate::diffs::Changed;
use crate::live::Live;
use crate::texts::t;

const PLAN: &str = "## Retry the upload\n\nA dropped connection and a refusal end the same way today. I tell them \
apart and retry only the first.\n\n1. **`src/upload.rs`** — send in a loop, at most three times, the pause doubling \
from 200 ms.\n2. **`src/error.rs`** — a kind of its own for a dropped connection.\n3. **`tests/upload.rs`** — a \
server that drops twice, then answers.\n\n| Case | Now | Then |\n|---|---|---|\n| Connection drops | fails | retries \
|\n| Server refuses | fails | fails at once |\n\nNothing else changes. The timeout stays at 30 s.";

/// Puts the question of `page` on the card; none where it asks none.
pub fn pose(live: &mut Live, page: &str) {
    let what = match page {
        "keychain" => gate(
            request(
                "bash",
                "gh pr create --title 'Retry the upload' --body-file notes.md",
                &[],
            ),
            |request| request.keychain = true,
            Some("gh reads the Keychain"),
            None,
        ),
        "bare" => gate(
            request(
                "bash",
                &format!(
                    "docker run --rm {} build",
                    "-v /tmp/cache:/cache ".repeat(24)
                ),
                &[],
            ),
            |request| request.unsandboxed = true,
            None,
            None,
        ),
        "edit" => gate(
            request("edit_file", "src/upload.rs", &["src/upload.rs", "src/*"]),
            |_| {},
            None,
            Some(edit()),
        ),
        "rename" => gate(
            request(
                "lsp",
                "rename upload → send_file: 4 place(s) in 2 file(s): src/upload.rs, src/main.rs",
                &[],
            ),
            |_| {},
            None,
            Some(rename()),
        ),
        "plan" => gate(
            request(EXIT_PLAN, "the plan", &["acceptEdits", "auto", "default"]),
            |_| {},
            None,
            Some(Details::Plan(PLAN.into())),
        ),
        "form" => server(json!({
            "message": "Where should the ticket go?",
            "requestedSchema": {"type": "object", "properties": {
                "title": {"type": "string", "title": "Title", "description": "One line, as it stands in the list."},
                "due": {"type": "string", "format": "date", "title": "Due"},
                "size": {"type": "string", "title": "Size", "enum": ["small", "medium", "large"], "default": "medium"},
                "labels": {"type": "array", "title": "Labels", "items": {"enum": ["bug", "network", "tests"]}},
                "notify": {"type": "boolean", "title": "Tell the team", "default": true},
            }, "required": ["title", "size"]},
        })),
        "page" => server(json!({
            "mode": "url",
            "message": "Sign in so that the tickets of your team can be read.",
            "url": "http://accounts.tickets.example/authorize?client=glut&scope=read&state=8f2a1c",
        })),
        "model" => {
            let (reply, answer) = oneshot::channel();
            std::mem::forget(answer);
            What::Model(reply)
        }
        _ => return,
    };
    live.asks.push(what);
}

fn request(tool: &str, target: &str, scopes: &[&str]) -> AskRequest {
    AskRequest {
        tool: tool.into(),
        target: target.into(),
        scopes: scopes.iter().map(|scope| (*scope).to_owned()).collect(),
        from: None,
        plugin: None,
        keychain: false,
        unsandboxed: false,
        note: None,
    }
}

fn gate(
    mut request: AskRequest,
    with: impl FnOnce(&mut AskRequest),
    why: Option<&str>,
    details: Option<Details>,
) -> What {
    with(&mut request);
    let (reply, answer) = oneshot::channel();
    // Held for the picture: a question nobody waits for would be dropped.
    std::mem::forget(answer);
    What::Gate(Box::new(GateAsk {
        request,
        why: why.map(str::to_owned),
        call: None,
        reply,
        details,
        bare_auto: false,
    }))
}

fn server(params: serde_json::Value) -> What {
    let (reply, answer) = oneshot::channel();
    std::mem::forget(answer);
    let asked = Asked {
        server: "tickets".into(),
        from: None,
        what: elicit::parse(&params).expect("a question of the protocol's"),
    };
    What::Server(Box::new(asked), reply)
}

fn edit() -> Details {
    let head: String = (1..=40).map(|n| format!("// line {n}\n")).collect();
    let old = format!(
        "{head}pub async fn upload(file: &Path) -> Result<()> {{\n    client.put(url).send().await?;\n    Ok(())\n}}\n"
    );
    let new = old.replace(
        "    client.put(url).send().await?;\n    Ok(())\n",
        "    let mut pause = PAUSE;\n    for _ in 0..RETRIES {\n        match send(file).await {\n            Err(err) if err.is_connect() => sleep(pause).await,\n            done => return done,\n        }\n        pause *= 2;\n    }\n    send(file).await\n",
    );
    let file = Changed::of("src/upload.rs", Some(&old), &new).expect("small");
    Details::Change {
        title: crate::texts::fill(t().change_of, &[("path", &file.path)]),
        files: [file].into(),
    }
}

fn rename() -> Details {
    let file = |path: &str, old: &str| {
        Changed::of(path, Some(old), &old.replace("upload(", "send_file(")).expect("small")
    };
    Details::Change {
        title: format!("{} · upload → send_file", t().step_rename),
        files: [
            file("src/upload.rs", "use crate::client;\n\npub async fn upload(file: &Path) -> Result<()> {\n    client.put(url).send().await\n}\n"),
            file("src/main.rs", "fn main() {\n    let file = file();\n    upload(&file).await;\n    upload(&other).await;\n}\n"),
        ]
        .into(),
    }
}
