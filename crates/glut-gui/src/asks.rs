//! The questions of a session that wait for the owner (glut-gui G9): the gate's, a server's form or page (T67), the
//! model for an agent or a skill of Glut's own (T37c). They stand in the order they came, one at a time on the card;
//! one nobody waits for any more goes by itself.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use glut::mcp::elicit;
use glut::permissions::{Answer, AskRequest};
use glut_app::ask::Settle;
use tokio::sync::oneshot;

use crate::diffs::Changed;
use crate::live::seat::Waits;
use crate::steps::RENAME;
use crate::talk::LSP;

/// The number the next question gets, and the next message that waits.
static NUMBERS: AtomicU64 = AtomicU64::new(1);

/// A number no other question of this window has, nor a message of its queue.
pub fn number() -> u64 {
    NUMBERS.fetch_add(1, Ordering::Relaxed)
}

/// A question that waits for the owner.
pub struct Open {
    /// Which one it is, over all the window's sessions: what was read of one, what was typed on its card and what
    /// Details keeps of it is never another's.
    pub number: u64,
    /// Since when the card stands before the owner: drawn first, or drawn again in a window back in front.
    pub settle: Settle,
    pub what: What,
}

/// What it asks.
pub enum What {
    Gate(Box<GateAsk>),
    /// A server's form or page; one that asks a secret never gets here.
    Server(Box<elicit::Asked>, oneshot::Sender<elicit::Reply>),
    /// The provider and the model of an agent's or a skill's own.
    Model(oneshot::Sender<Option<(String, String)>>),
    /// Whether another agent's message begins a turn here: nobody waits for the word on it, so it stays.
    Waits(Waits),
}

/// A question of the gate.
pub struct GateAsk {
    pub request: AskRequest,
    /// The gate's reason in one bounded line (`glut_app::ask::why`).
    pub why: Option<String>,
    /// What the call would do, where the target alone does not say it (`glut_app::calls::asked`).
    pub call: Option<String>,
    pub reply: oneshot::Sender<Answer>,
    /// What the Details slab shows beside it.
    pub details: Option<Details>,
    /// It asks to approve a plan into `auto` where no sandbox holds a command back.
    pub bare_auto: bool,
}

impl GateAsk {
    /// All the card shows as asked about.
    pub fn about(&self) -> String {
        glut_app::calls::shown(&self.request, self.call.as_deref())
    }

    pub fn is_plan(&self) -> bool {
        self.request.tool == glut::planning::EXIT_PLAN
    }

    pub fn is_rename(&self) -> bool {
        self.request.tool == LSP && self.request.target.starts_with(RENAME)
    }
}

/// What the Details slab shows of a question.
pub enum Details {
    /// The change an edit would make, or a rename: its files with the unchanged lines folded.
    Change {
        title: String,
        files: Arc<[Changed]>,
    },
    /// The plan asked about, as the model wrote it: [`glut_app::source`] draws it.
    Plan(String),
    /// A text whole: Glut's own file as it would be written, with what draws as nothing named.
    Whole { title: String, text: String },
}

impl Open {
    pub fn gate(&self) -> Option<&GateAsk> {
        match &self.what {
            What::Gate(gate) => Some(gate),
            _ => None,
        }
    }

    pub fn details(&self) -> Option<&Details> {
        self.gate()?.details.as_ref()
    }

    /// Whether nobody waits for its answer any more: the call that asked was called off.
    fn abandoned(&self) -> bool {
        match &self.what {
            What::Gate(gate) => gate.reply.is_closed(),
            What::Server(_, reply) => reply.is_closed(),
            What::Model(reply) => reply.is_closed(),
            What::Waits(_) => false,
        }
    }

    /// Whether it is another agent's message, which no turn waits for.
    pub fn waits(&self) -> bool {
        matches!(self.what, What::Waits(_))
    }
}

/// The session's open questions, oldest first: the card shows the first.
#[derive(Default)]
pub struct Asks {
    open: VecDeque<Open>,
}

impl Asks {
    /// The number it stands under.
    pub fn push(&mut self, what: What) -> u64 {
        let number = number();
        self.open.push_back(Open {
            number,
            settle: Settle::default(),
            what,
        });
        number
    }

    /// Whether the question `number` still waits.
    pub fn stands(&self, number: u64) -> bool {
        self.open.iter().any(|open| open.number == number)
    }

    /// Takes the gate's question `number` off, for an answer given elsewhere; where it was the first, the next one
    /// stands anew.
    pub fn take_gate(&mut self, number: u64) -> Option<GateAsk> {
        let holds = |open: &Open| open.number == number && open.gate().is_some();
        let at = self.open.iter().position(holds)?;
        let What::Gate(gate) = self.open.remove(at)?.what else {
            return None;
        };
        if at == 0 {
            self.restart();
        }
        Some(*gate)
    }

    pub fn first(&self) -> Option<&Open> {
        self.open.front()
    }

    pub fn first_mut(&mut self) -> Option<&mut Open> {
        self.open.front_mut()
    }

    pub fn last(&self) -> Option<&Open> {
        self.open.back()
    }

    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }

    /// Takes the first off, for its answer; the next one stands anew.
    pub fn take(&mut self) -> Option<Open> {
        let first = self.open.pop_front();
        self.restart();
        first
    }

    /// The card was out of the owner's view, or stands elsewhere now: its time starts anew.
    pub fn restart(&mut self) {
        if let Some(first) = self.open.front_mut() {
            first.settle.restart();
        }
    }

    /// Drops the questions nobody waits for any more; where one went, the first stands anew.
    pub fn drop_abandoned(&mut self) {
        let before = self.open.len();
        self.open.retain(|open| !open.abandoned());
        if self.open.len() != before {
            self.restart();
        }
    }

    /// Takes off the cards of `server`: what it asked for is not wanted any more.
    pub fn withdraw(&mut self, server: &str) {
        let first = self.open.front().map(|open| open.number);
        self.open
            .retain(|open| !matches!(&open.what, What::Server(asked, _) if asked.server == server));
        if self.open.front().map(|open| open.number) != first {
            self.restart();
        }
    }

    /// Takes off the messages of other agents but the one kept at `note`; whether that one stands here.
    pub fn take_waits(&mut self, note: Option<usize>) -> bool {
        self.open.retain(|open| match &open.what {
            What::Waits(waits) => Some(waits.note) == note,
            _ => true,
        });
        self.open.iter().any(Open::waits)
    }

    /// The turn ended, and each question of its own counts as no. What somebody else still waits to hear stands: a
    /// subagent beside the turn, the team the session leads.
    pub fn turn_ended(&mut self) {
        let first = self.open.front().map(|open| open.number);
        self.open
            .retain(|open| !matches!(open.what, What::Waits(_)) && !open.abandoned());
        if self.open.front().map(|open| open.number) != first {
            self.restart();
        }
    }

    #[cfg(test)]
    pub fn all(&self) -> Vec<&Open> {
        self.open.iter().collect()
    }
}
