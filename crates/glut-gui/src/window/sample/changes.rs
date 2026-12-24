//! The Changes page's sample: a small project two steps changed, with snapshots of its own, a comment on one part and —
//! where the page asks for it — another being written; and the question before going back.

use std::path::Path;
use std::sync::Arc;

use glut::snapshot::Snapshots;

use super::*;
use crate::changes::{self, Of};

const RUN: &str = "sample";
const UPLOAD: &str = r#"//! Uploads a file in parts.

use std::time::Duration;

use reqwest::{Client, StatusCode};

const PART: usize = 8 * 1024 * 1024;
const TRIES: u32 = 3;
const PAUSE: Duration = Duration::from_millis(200);

/// Sends one part, trying again where the server is busy.
pub async fn send_part(client: &Client, url: &str, part: Vec<u8>) -> Result<(), Error> {
    for attempt in 1..=TRIES {
        let sent = client.put(url).body(part.clone()).send().await?;
        if sent.status().is_success() {
            return Ok(());
        }
        tokio::time::sleep(PAUSE).await;
    }
    Err(Error::GaveUp)
}

/// How many parts a file of `size` bytes has.
pub fn parts(size: u64) -> u64 {
    size.div_ceil(PART as u64)
}

/// The name a part is stored under.
pub fn name(file: &str, part: u64) -> String {
    format!("{file}.{part}")
}

/// Joins the parts on the server.
pub async fn join(client: &Client, url: &str, parts: u64) -> Result<(), Error> {
    let joined = client.post(url).query(&[("parts", parts)]).send().await?;
    match joined.status() {
        StatusCode::OK => Ok(()),
        other => Err(Error::Refused(other)),
    }
}
"#;
const TEST: &str = r#"//! The pauses between two tries.

use upload::pause;

#[test]
fn each_pause_is_twice_the_one_before() {
    assert_eq!(pause(1).as_millis(), 2_000);
    assert_eq!(pause(2).as_millis(), 4_000);
}
"#;

/// Writes the project, its snapshots and what changed since.
fn written(home: &Path, project: &Path) -> Option<()> {
    for folder in ["src", "tests", "docs"] {
        std::fs::create_dir_all(project.join(folder)).ok()?;
    }
    let source = project.join("src/upload.rs");
    std::fs::write(&source, UPLOAD).ok()?;
    std::fs::write(project.join("docs/pauses.md"), "# Pauses\n\n200 ms.\n").ok()?;
    let mut run = Snapshots::open(&home.join("snapshots"), project, RUN).ok()?;
    run.take(1).ok()?;
    let doubled = UPLOAD
        .replace(
            "const PAUSE: Duration = Duration::from_millis(200);",
            "/// The pause after the first try; each one after it is twice as long.\nconst PAUSE: Duration = Duration::from_secs(2);",
        )
        .replace(
            "        tokio::time::sleep(PAUSE).await;",
            "        tokio::time::sleep(pause(attempt)).await;",
        );
    std::fs::write(&source, &doubled).ok()?;
    run.take(4).ok()?;
    let joined = doubled.replace(
        "        StatusCode::OK => Ok(()),",
        "        StatusCode::OK | StatusCode::CREATED => Ok(()),",
    );
    std::fs::write(&source, joined).ok()?;
    std::fs::write(project.join("tests/upload.rs"), TEST).ok()?;
    std::fs::remove_file(project.join("docs/pauses.md")).ok()
}

/// Gives the session on the page the project's changes.
pub(super) fn pose(
    view: &mut GlutWindow,
    page: &str,
    project: &Path,
    window: &mut Window,
    cx: &mut Context<GlutWindow>,
) {
    let home = view.home.clone();
    if written(&home, project).is_none() {
        return;
    }
    let Stage::Talking(live) = &mut view.stage else {
        return;
    };
    if let Some(parts) = Arc::get_mut(&mut live.parts) {
        parts.config.snapshots = Some(home.join("snapshots"));
        parts.config.cwd = project.to_owned();
    }
    for mark in &mut live.kept.marks {
        mark.run = Some(RUN.into());
    }
    let (parts, marks) = (Arc::clone(&live.parts), live.kept.marks.clone());
    let session = live.kept.id.clone();
    if page == "rewind" {
        let prompt = marks[0].prompt.clone();
        return view.ask_rewind(0, prompt, cx);
    }
    view.changes = Changes::of(session);
    let (state, steps) = changes::read(&parts, &marks, &Of::Turn, false);
    let of = match steps.first() {
        Some(step) if page == "step" => Of::Step(step.clone()),
        _ => Of::Turn,
    };
    view.changes.take(state, steps);
    if of != Of::Turn {
        view.changes.turn(of.clone());
        let (state, steps) = changes::read(&parts, &marks, &of, false);
        view.changes.take(state, steps);
    }
    view.page = PageKind::Changes;
    view.changes.choose(1);
    if page == "comment" {
        view.changes
            .commented(0, "Take the pause from the config, please.");
        let part = view.changes.chosen().and_then(|(_, file)| {
            let part = file.diff.hunks.first()?.clone();
            Some(glut_app::review::for_the_model(
                false,
                &file.diff.path,
                &[part],
                "why",
                None,
            ))
        });
        if let (Some((told, _)), Stage::Talking(live)) = (part, &mut view.stage) {
            live.tell(told);
        }
        view.write_about(Some(1), true, window, cx);
        if let Some(writing) = &view.changes.writing {
            writing.field.update(cx, |field, cx| {
                field.insert("It must count the first try too.", window, cx);
            });
        }
    }
}
