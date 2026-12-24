//! The side question's samples: `aside` with its answer, `aside-asks` while it is asked of another session,
//! `aside-tools` where it wanted to look something up, and `aside-failed`.

use glut::Usage;
use glut_app::btw::{Answered, Came};
use glut_app::session::Report;

use super::*;
use crate::live::aside::About;

const ANSWER: &str = "Because a refusal is final: the server read the file and said no. A dropped connection says \
nothing about the file, so trying again can help.\n\nThe three cases in `src/error.rs`:\n\n- `Dropped` is tried \
again, at most three times\n- `Refused` ends at once\n- `TimedOut` ends too, after 30 s";

pub(super) fn pose(view: &mut GlutWindow, page: &str) {
    let runtime = view.runtime.clone();
    let _inside = runtime.enter();
    let Some(live) = view.live() else { return };
    let lent = live.lends();
    let (about, question) = match page {
        "aside-asks" => {
            let docs = About {
                session: 0,
                name: "Docs".to_owned(),
                number: 2,
            };
            (Some(docs), "How far are you?")
        }
        "aside-tools" => (None, "Is the timeout used anywhere else?"),
        _ => (
            None,
            "Why does only the dropped connection get another try?",
        ),
    };
    live.ask_aside(&lent, about, question.into());
    let Some(id) = live.open_aside().map(|aside| aside.id) else {
        return;
    };
    let came = match page {
        "aside-asks" => return,
        "aside-failed" => Err("the model answers 429: too many requests, try again in 20 s".into()),
        page => Ok(Answered {
            usage: Usage::default(),
            text: (page == "aside").then(|| ANSWER.to_owned()),
            wanted_tools: page == "aside-tools",
        }),
    };
    live.take(Report::Side(id, Came::Done(came)));
}
