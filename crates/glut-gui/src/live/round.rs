//! The rounds of a session that runs a loop (T60a): when one is over, when the next is due, and how it begins.

use std::time::Instant;

use glut::FinishReason;
use glut_app::looping::{Ended, tokens_of};
use glut_app::tr;
use tokio::runtime::Handle;

use super::{Hold, Live};

/// What a look at a session's loop comes to.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// A round runs, the next one is not due yet, or something waits for the owner first.
    Nothing,
    /// A round is over, and the loop goes on.
    Done,
    /// The next round begins now — in a conversation of its own, where `fresh`.
    Due { fresh: bool },
    /// The loop is over.
    Over(Ended),
}

impl Live {
    /// Whether nothing works in the session, nor waits in it.
    fn rests(&self) -> bool {
        !self.busy()
            && !self.runs_own()
            && self.subagents() == 0
            && self.asks.is_empty()
            && self.waiting.is_empty()
            && self.seat.mail.is_empty()
    }

    /// When the next round is due, where nothing stands in its way.
    pub fn round_due(&self) -> Option<Instant> {
        self.looping.as_ref()?.next.filter(|_| self.rests())
    }

    /// Takes note of how the round under way ended, which left nothing working.
    pub fn look_at_loop(&mut self, now: Instant) -> Step {
        let Some(looping) = &self.looping else {
            return Step::Nothing;
        };
        // A round that could not begin came back as the owner's words do: it is none of theirs.
        let refused = matches!(looping.last, Some((FinishReason::Refused, _)));
        if refused
            && self
                .waiting
                .first()
                .is_some_and(|first| first.words == looping.asked.task)
        {
            self.waiting.remove(0);
        }
        if !self.rests() {
            return Step::Nothing;
        }
        let used = tokens_of(&self.usage);
        let Some(looping) = &mut self.looping else {
            return Step::Nothing;
        };
        if looping.running() {
            return match looping.round_ended(self.kept.cost, used, now) {
                Some(why) => Step::Over(why),
                None => Step::Done,
            };
        }
        if looping.next.is_some_and(|next| next <= now) {
            let fresh = looping.asked.fresh && !self.kept.title.is_empty();
            return Step::Due { fresh };
        }
        Step::Nothing
    }

    /// Begins the round that is due.
    ///
    /// # Errors
    ///
    /// The loop ends: its task began nothing.
    pub fn begin_round(&mut self, runtime: &Handle) -> Result<(), Ended> {
        let Some(looping) = &self.looping else {
            return Ok(());
        };
        // Its limits stand before its turn starts and reads them.
        looping.round_starts();
        let task = looping.asked.task.clone();
        self.hold = Hold::Free;
        self.wait(task, Vec::new());
        self.go_on_unseen(runtime);
        if !self.busy() {
            self.waiting.clear();
            return Err(Ended::Failed(tr!(loop_no_turn).to_owned()));
        }
        let (cost, used) = (self.kept.cost, tokens_of(&self.usage));
        if let Some(looping) = &mut self.looping {
            looping.round_began(cost, used);
        }
        Ok(())
    }
}
