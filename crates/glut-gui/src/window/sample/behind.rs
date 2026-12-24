//! The samples of several sessions at once: one in the window, and behind it one that waits, one at work, one that is
//! done — and in another project one that failed; the list `/show` offers; and a question that waits behind the
//! overview while the owner writes a to-do.

use super::*;
use crate::overview::Tab;
use crate::panel::Ended;
use crate::window::behind::Behind;

/// How long a page is drawn before it is posed further.
const FIRST_FRAMES: std::time::Duration = std::time::Duration::from_millis(50);

/// A session behind the window: what it was asked, and how it stands.
fn one(words: &str, project: &Path) -> Live {
    let mut live = live(project);
    live.begin(words, Vec::new());
    live
}

/// The sessions behind the window that `page` is about.
pub fn pose(
    view: &mut GlutWindow,
    page: &str,
    project: &Path,
    window: &mut Window,
    cx: &mut Context<GlutWindow>,
) {
    match page {
        "behind" | "behind-list" => {}
        "behind-todo" => return waits_behind_a_todo(view, window, cx),
        _ => return,
    }
    let other = project.with_file_name("seekarte");
    std::fs::create_dir_all(&other).ok();
    let mut asks = one("Look up why the nightly build is red", project);
    let mut turn = Turn {
        live: &mut asks,
        calls: 60,
    };
    turn.ask("bash", "gh run view --log-failed", &["gh run *", "gh *"]);
    let works = one("Translate the help texts into French", project);
    let mut done = one("Draw the logo for the dark page", project);
    done.ended(None, vec![Message::user("sample")]);
    let elsewhere = one("Load the tiles from the new server", &other);
    let id = done.kept.id.clone();
    for (live, project) in [
        (asks, project),
        (works, project),
        (done, project),
        (elsewhere, &other),
    ] {
        view.behind.push(Behind::posed(live, project.to_owned()));
    }
    let project = project.to_owned();
    view.ended.insert(
        id,
        Ended {
            project,
            well: true,
        },
    );
    if page == "behind-list" {
        view.show_running("", cx).ok();
    }
}

/// The overview before the conversation, a to-do begun, and a question behind it.
fn waits_behind_a_todo(view: &mut GlutWindow, window: &mut Window, cx: &mut Context<GlutWindow>) {
    let Stage::Talking(live) = &mut view.stage else {
        return;
    };
    let mut turn = Turn { live, calls: 60 };
    turn.ask("bash", "cargo test upload", &["cargo test *"]);
    let asked = turn.live.asks.first().map(|open| open.number);
    let id = turn.live.kept.id.clone();
    view.overview.of(&id);
    view.show_overview(Tab::Todos, cx);
    // Once the first frames were drawn: before them no field had the keys, and the question would come before it.
    let begins = move |view: &mut GlutWindow, window: &mut Window, cx: &mut Context<GlutWindow>| {
        (view.overview.called, view.overview.held) = (true, true);
        view.overview.asked = asked;
        view.overview.item.update(cx, |field, cx| {
            field.insert("Ask for the server's own limit", window, cx);
            field.focus_handle(cx).focus(window, cx);
        });
        cx.notify();
    };
    cx.spawn_in(window, async move |this, cx| {
        cx.background_executor().timer(FIRST_FRAMES).await;
        this.update_in(cx, begins).ok();
    })
    .detach();
}
