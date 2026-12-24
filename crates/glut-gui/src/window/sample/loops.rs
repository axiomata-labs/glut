//! The samples of loops: the session in the window rests until its next round, another one works on its own behind it;
//! and the list `/loop` shows.

use std::sync::Arc;
use std::time::{Duration, Instant};

use glut_app::looping::{self, Command, Limits, Loop};

use super::*;
use crate::window::behind::Behind;

/// The loop `words` begin, `rounds` of it done.
fn begun(live: &Live, words: &str, rounds: u32, next: Option<Duration>) -> Option<Box<Loop>> {
    let Ok(Command::Start(asked)) = looping::parse(words) else {
        return None;
    };
    let limits = Limits {
        rounds: 50,
        max_usd: 5.,
        max_tokens: None,
    };
    let mut looping = Loop::new(asked, limits, Arc::clone(&live.parts.loop_link));
    looping.rounds = rounds;
    looping.spent = Some(f64::from(rounds) * 0.031);
    looping.next = next.map(|next| Instant::now() + next);
    Some(Box::new(looping))
}

pub fn pose(view: &mut GlutWindow, page: &str, project: &Path, cx: &mut Context<GlutWindow>) {
    if let Stage::Talking(live) = &mut view.stage {
        let next = Some(Duration::from_secs(7 * 60));
        live.looping = begun(live, "10m retry the upload and look at the log", 3, next);
    }
    let words = "look for red builds and say why";
    let mut other = live(project);
    other.begin(words, Vec::new());
    other.looping = begun(&other, &format!("1h {words}"), 11, None);
    view.behind.push(Behind::posed(other, project.to_owned()));
    if page == "loop-list" {
        view.loop_command("", cx).ok();
    }
    cx.notify();
}
