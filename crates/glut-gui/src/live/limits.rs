//! What a session may spend (`/budget`), and a turn Glut ended before the model was done.

use glut::{Event, RunOutcome};
use glut_app::budget::{self, Budget};
use glut_app::{said, session};

use super::Live;

/// How the turn under way, or the last, stands to the limits Glut ends one at.
#[derive(Debug, Default)]
pub(super) struct Limits {
    /// The model sent the same calls again and again: Glut ends the turn for it.
    repeated: bool,
    /// The session's budget as the turn began: it ends there, whatever the owner sets meanwhile.
    began: Option<Budget>,
    /// Glut ended the last turn before the model was done.
    stopped: bool,
}

/// What the owner may do about a turn Glut ended before the model was done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// It goes on by their word.
    GoesOn,
    /// The session's budget is spent: first it needs a higher one.
    Spent,
}

impl Live {
    /// A turn begins, on the limits as they stand.
    pub(super) fn limits_begin(&mut self) {
        self.limits = Limits {
            began: self.kept.budget,
            ..Limits::default()
        };
    }

    /// Takes what a step of the turn says about its end.
    pub(super) fn limits_heard(&mut self, event: &Event) {
        if let Event::Error { message } = event
            && message.starts_with(glut::planning::REPEATED_END)
        {
            self.limits.repeated = true;
        }
    }

    /// The turn ended by `outcome`: why, where it came to no answer.
    pub(super) fn limits_ended(&mut self, outcome: &RunOutcome) {
        let (spent, priced) = (self.kept.spent(), self.engine.priced());
        let reached = |limit: &Budget| budget::reached(*limit, spent, priced);
        let ended = session::turn_end(
            outcome.reason,
            self.limits.repeated,
            said::steps_now(&self.parts),
            self.kept.budget.filter(reached),
            self.limits.began.filter(reached),
        );
        self.limits.stopped = ended.as_ref().is_some_and(|ended| ended.goes_on);
        if let Some(ended) = ended {
            self.talk.say(ended.said, ended.tone);
        }
    }

    /// The conversation is another one now: there is nothing to go on with.
    pub(super) fn limits_gone(&mut self) {
        self.limits.stopped = false;
    }

    /// Poses the turn under way as one Glut ended, `spent` or at the step limit.
    #[cfg(feature = "shots")]
    pub fn pose_stopped(&mut self, spent: bool) {
        let conversation = self.kept.conversation.clone();
        let outcome = RunOutcome {
            reason: if spent {
                glut::FinishReason::Budget
            } else {
                glut::FinishReason::MaxTurns
            },
            answer: None,
            turns: 4,
            usage: glut::Usage::default(),
            refusals: 0,
            warm: None,
            prepared: None,
        };
        self.ended(Some(&outcome), conversation);
    }

    /// Whether the last turn waits for the owner to say that it goes on: not while something works, asks or waits
    /// itself, nor in a loop, whose next round goes on by itself.
    pub fn stopped(&self) -> Option<Stopped> {
        let rests = !self.busy() && self.waiting.is_empty() && self.asks.is_empty();
        if !self.limits.stopped || !rests || self.looping.is_some() {
            return None;
        }
        Some(match self.budget_over() {
            Some(_) => Stopped::Spent,
            None => Stopped::GoesOn,
        })
    }

    /// `/budget` with `rest` after it: Glut's answer, and whether the session has another limit now.
    ///
    /// # Errors
    ///
    /// Why the words are no limit here.
    pub fn limit(&mut self, rest: &str) -> Result<(String, bool), String> {
        let (spent, priced) = (self.kept.spent(), self.engine.priced());
        let turn = self.works_on.is_some();
        let answer = budget::answer(&mut self.kept.budget, rest, spent, priced, turn)?;
        self.unkept |= answer.1;
        // The cache is kept by paid reads.
        if self.budget_over().is_some() {
            self.keeper = None;
        }
        Ok(answer)
    }

    /// What is spent of the session's budget, and the budget; `None` without one, or for money where the model's
    /// prices are unknown.
    pub fn limit_shown(&self) -> Option<String> {
        budget::shown(self.kept.budget?, self.kept.spent(), self.engine.priced())
    }
}
