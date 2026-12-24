//! The samples of several sessions at once: one in the window, and behind it one that waits, one at work, one that is
//! done — and in another project one that failed; some of them in sight beside and under it; the list `/show` offers; a
//! question that waits behind the overview while the owner writes a to-do.

use super::*;
use crate::overview::Tab;
use crate::panel::Ended;
use crate::stood::{Seat, Stood};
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
        "behind" | "behind-list" | "behind-beside" | "behind-under" | "behind-grid" => {}
        "behind-todo" => return waits_behind_a_todo(view, window, cx),
        "behind-again" => return stood_together(view, project),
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
    let ids = [&asks, &works, &done, &elsewhere].map(|live| live.kept.id.clone());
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
    let [asks, works, done, elsewhere] = ids.map(Some);
    match page {
        "behind-list" => {
            view.show_running("", cx).ok();
        }
        "behind-beside" => view.pose_sides(vec![vec![None], vec![works]]),
        "behind-under" => view.pose_sides(vec![vec![None, asks]]),
        "behind-grid" => {
            view.pose_sides(vec![vec![asks, works], vec![None], vec![done, elsewhere]]);
        }
        _ => {}
    }
}

/// A new session right after the start, and three that stood together when the window closed.
fn stood_together(view: &mut GlutWindow, project: &Path) {
    view.stage = Stage::Talking(Box::new(live(project)));
    let seat = |id: &str| Seat {
        id: id.to_owned(),
        project: project.to_owned(),
    };
    view.offers_again(Stood {
        columns: vec![vec![seat("a")], vec![seat("b"), seat("c")]],
        own: "a".into(),
    });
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
