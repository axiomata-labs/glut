//! The session's subagents beside its turns (#135): what `glut_app::beside` tells of them, what they spend, and the
//! turn that begins by itself on what they answered.

use std::sync::Arc;
use std::time::Instant;

use glut::background::Kept;
use glut::talks::Talks;
use glut::{Event, FinishReason};
use glut_app::beside::{self, Beside, Step};
use glut_app::goes_on::{self, GoesOn};
use glut_app::session::{self, TurnInput};
use glut_app::text::{self, Tone};
use glut_app::tr;
use tokio::runtime::Handle;

use super::{After, Hold, Live, Turn};
use crate::talk::{Call, CallState};

impl Live {
    /// How many work beside the turns, or wait for a place.
    pub fn subagents(&self) -> usize {
        self.beside.as_ref().map_or(0, Beside::running)
    }

    /// Who of them would be lost with the conversation, in the owner's words ([`Beside::named`]).
    pub fn subagents_named(&self) -> Option<String> {
        self.beside.as_ref()?.named()
    }

    /// What the subagent of `call` cost so far; `None` where nobody knows its prices.
    pub fn sub_cost(&self, call: &Call) -> Option<f64> {
        match call.beside {
            Some(number) => self.sub_prices.cost(&glut_app::beside::key(number)),
            // Known by its call's id, which a later one may have too: then it is that one's.
            None if !self.is_latest(call) => None,
            None => self.sub_prices.cost(&call.id),
        }
    }

    /// Whether the owner may go on with the subagent of `call` as a session of its own: the session sent it itself, it
    /// is done, and what it said is still known.
    pub fn may_go_on(&self, call: &Call) -> bool {
        let done = matches!(call.state, CallState::Done | CallState::Failed);
        let kept = |talks: &Talks| talks.has(&call.id, call.beside);
        // Only the session's own are among the calls of its conversation.
        let own = || self.talk.calls().any(|own| std::ptr::eq(own, call));
        done && self.parts.config.talks.as_ref().is_some_and(kept) && own() && self.is_latest(call)
    }

    /// Whether no later call of the conversation has the id of `call`: a provider gives one again.
    fn is_latest(&self, call: &Call) -> bool {
        let of_it = |other: &&Call| other.id == call.id && other.beside == call.beside;
        let latest = self.talk.calls().rev().find(of_it);
        latest.is_none_or(|latest| std::ptr::eq(latest, call))
    }

    /// The session in which the owner goes on with the subagent of the call `id` — `beside` the turns the one of that
    /// number —, kept from here on.
    ///
    /// # Errors
    ///
    /// Why there is none.
    pub fn goes_on_with(&self, id: &str, beside: Option<u64>) -> Result<GoesOn, String> {
        let role = self.seat.role.as_deref();
        let known = (id, beside);
        let (parts, engine) = (&self.parts, &self.engine);
        let mut on = goes_on::subagent(
            parts,
            engine,
            &self.kept,
            self.seat.number,
            (role, &self.rules),
            known,
        )
        .map_err(|reason| text::sentence(&text::clean(&reason)))?;
        on.session
            .save(&parts.home)
            .map_err(|reason| tr!(session_unkept, reason = text::clean(&reason)).to_string())?;
        Ok(on)
    }

    /// What the owner reads of the copy subagent `number` works in, or left work in ([`Beside::copy_said`]).
    pub fn copy_said(&self, number: u64) -> Option<String> {
        self.beside.as_ref()?.copy_said(number)
    }

    /// The same of all of them together ([`Beside::copies_said`]).
    pub fn copies_said(&self) -> Option<String> {
        self.beside.as_ref()?.copies_said()
    }

    /// Whether a turn follows by itself: they work, or what they answered waits — and the budget lets one begin.
    pub fn awaits(&self) -> bool {
        self.beside.as_ref().is_some_and(Beside::awaits) && self.budget_over().is_none()
    }

    /// Whether none follows though they work, or answered: the budget is spent.
    pub(super) fn awaits_in_vain(&self) -> bool {
        self.beside.as_ref().is_some_and(Beside::awaits) && self.budget_over().is_some()
    }

    /// When what they answered begins a turn; `None` while something else goes before it: a turn or other work, a
    /// question, a model to be picked, what the owner wrote, a loop, a spent budget.
    pub fn answers_due(&self) -> Option<Instant> {
        let due = self.beside.as_ref()?.due_at()?;
        let free = !self.busy()
            && self.work.is_none()
            && self.waiting.is_empty()
            && self.hold != Hold::Pick
            && self.looping.is_none()
            && !self.asks_owner()
            && self.budget_over().is_none();
        free.then_some(due)
    }

    /// Whether a question of its own stands: another agent's message, which waits as well, holds nothing up.
    fn asks_owner(&self) -> bool {
        self.asks.first().is_some_and(|open| !open.waits())
    }

    /// The turn on what they answered: no word of the owner's, so nothing of theirs is closed or named by it, and a
    /// request that is open stays so.
    pub fn go_on_with_answers(&mut self, runtime: &Handle) {
        if self.busy() {
            return;
        }
        self.makes_way();
        self.parts.log.follow(&self.kept.id);
        self.seat.mail.goes_on();
        self.unkept = true;
        let returns = self.beside.as_ref().map(Beside::returns);
        let turn = self.turn(returns.unwrap_or_default().to_owned(), Vec::new());
        self.starts(runtime, turn, TurnInput::Returned);
    }

    /// Starts `turn` on `input`.
    pub(super) fn starts(&self, runtime: &Handle, turn: Turn, input: TurnInput) {
        // The turn starts its tasks on the runtime.
        let _inside = runtime.enter();
        session::turn(
            Arc::clone(&self.parts),
            self.engine.clone(),
            turn.before,
            input,
            turn.cancel,
            turn.steering,
            self.reports(),
        );
    }

    /// What became of one of them, in the conversation `talk`.
    pub(super) fn beside_did(&mut self, talk: u64, step: Step) -> After {
        // Told before its conversation closed, heard after.
        if self.beside.as_ref().is_none_or(|it| it.talk() != talk) {
            return After::Nothing;
        }
        match step {
            Step::Began(worker) => {
                self.sub_prices
                    .runs_beside(worker.number, self.engine.prices);
                self.talk.runs_beside(&worker.task, worker.number);
                After::Nothing
            }
            Step::Did {
                number,
                in_copy,
                event,
            } => {
                self.count(&event);
                self.meter.take(&event, self.engine.prices);
                self.watch.take(&event);
                if let Event::Sub { event, .. } = &event {
                    self.talk.beside_did(number, in_copy, event);
                }
                After::Nothing
            }
            Step::Ended {
                worker,
                reason,
                answer,
                awaited,
            } => {
                self.talk.beside_ended(worker.number, reason, answer);
                // Its step may stand far up. Whoever stopped it knows, and a call that waited goes on under it.
                if !awaited && reason != FinishReason::Cancelled {
                    let state = match reason {
                        FinishReason::Answered => tr!(agent_done),
                        _ => tr!(agent_stopped),
                    };
                    let task = text::clean(&worker.label).replace('\n', " ");
                    self.talk.aside(format!("{task}: {state}"), Tone::Quiet);
                }
                self.unkept = true;
                After::Beside {
                    stopped: reason == FinishReason::Cancelled,
                }
            }
            Step::JobEnded(job) => {
                self.talk.aside(beside::job_line(&job), Tone::Quiet);
                After::Nothing
            }
        }
    }

    /// Calls off the one that runs as `number`, and says so; `false` where it ended already.
    pub fn stop_subagent(&self, number: u64) -> bool {
        self.beside.as_ref().is_some_and(|all| all.stop(number))
    }

    /// Calls off all of them; the turn goes on.
    pub fn stop_subagents(&self) -> usize {
        self.beside.as_ref().map_or(0, Beside::stop_all)
    }

    /// Nothing follows the subagents any more: what other agents wrote meanwhile goes on, as after the last turn.
    pub fn heeds_late_mail(&mut self, runtime: &Handle) {
        if !self.busy() && !self.awaits() && self.seat.mail.waiting() > 0 {
            self.heeds_mail(Some(self.seat.went_well), runtime);
        }
    }

    /// What of them is kept with the conversation, as it stands now.
    pub(super) fn note_subagents(&mut self) {
        if let Some(beside) = &self.beside {
            self.kept.beside = beside.kept();
        }
    }

    /// The conversation was cut to its beginning: those of the rest end, and their questions with them.
    pub(super) fn cut_subagents(&mut self) {
        let conversation = &self.kept.conversation;
        let cut = self
            .beside
            .take()
            .map(|beside| beside.rewound(conversation));
        self.beside = cut;
        // A call cut off may have had the id of one that stays: what its subagent said would stand for the other's.
        if let Some(talks) = &self.parts.config.talks {
            talks.forget();
        }
        self.note_subagents();
        self.sub_prices.clear();
        self.asks.turn_ended();
        self.show_held();
    }

    /// The subagents of the conversation `kept`, on the session's parts as they are.
    pub(super) fn subagents_of(&self, kept: Kept) -> Option<Beside> {
        Beside::of(&self.parts, &self.engine, &self.reports, kept)
    }

    /// The session's parts, for a test or a picture to change: held by nothing else, its subagents neither.
    #[cfg(any(test, feature = "shots"))]
    pub fn parts_alone(&mut self) -> &mut session::Parts {
        self.beside = None;
        Arc::get_mut(&mut self.parts).expect("nobody else has them")
    }
}
