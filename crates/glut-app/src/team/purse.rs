//! One limit for the owner's team (`/budget`): what its lead and everybody in it spend counts as one sum, whoever of
//! them the limit is set in. At it all of them end after their step.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{Agent, Agents, Team, at};
use crate::budget::{self, Budget, Purse, Spent};
use crate::text::Tone;

/// The owner hears how far a team got at this many percent of its limit, and once more at the limit.
const TOLD_AT: u8 = 80;

/// How far the owner was told a team got.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Told {
    #[default]
    Nothing,
    Near,
    Reached,
}

/// What a team may spend, and spent.
#[derive(Debug, Default)]
pub(crate) struct Pot {
    limit: Option<Budget>,
    /// Each session of it: the conversation it had when it was last counted, and what that spent.
    seen: BTreeMap<u64, (String, Spent)>,
    /// What went into it before: sessions that left, conversations that were cleared, the team before this one.
    before: Spent,
    told: Told,
    spent: Arc<AtomicBool>,
}

impl Pot {
    /// The pot of the team that begins in `lead`, on its limit and with what an earlier team of it spent.
    pub(super) fn of(lead: &dyn Agent) -> Self {
        Pot {
            limit: lead.budget(),
            before: lead.parts().pane_link.purse().unwrap_or_default().others,
            ..Pot::default()
        }
    }

    /// Whether nothing more is paid for in the team.
    pub(super) fn is_spent(&self) -> bool {
        self.spent.load(Ordering::Relaxed)
    }

    /// What everybody but session `id` spent.
    fn others(&self, id: u64) -> Spent {
        let others = self.seen.iter().filter(|(other, _)| **other != id);
        others.fold(self.before, |sum, (_, (_, spent))| sum.plus(*spent))
    }

    /// Counts the sessions `ids`, the lead first, and tells each what the others spent. What the owner reads now, if
    /// the team came near its limit or to it.
    fn counts(&mut self, agents: &mut Agents, ids: &[u64]) -> Option<String> {
        let here: Vec<usize> = ids.iter().filter_map(|id| at(agents, *id)).collect();
        // Set in any of them it is the team's. A session that came, or began another conversation, set nothing.
        let set = here.iter().map(|at| &agents[*at]).find(|agent| {
            let seen = self.seen.get(&agent.id());
            seen.is_some_and(|(session, _)| session == agent.session())
                && agent.budget() != self.limit
        });
        if let Some(agent) = set {
            self.limit = agent.budget();
            self.told = Told::default();
        }
        let now = here.iter().map(|at| &agents[*at]);
        let now: BTreeMap<u64, (String, Spent)> = now
            .map(|agent| (agent.id(), (agent.session().to_owned(), agent.used())))
            .collect();
        for (id, (session, spent)) in std::mem::take(&mut self.seen) {
            if now.get(&id).is_none_or(|(other, _)| *other != session) {
                self.before = self.before.plus(spent);
            }
        }
        self.seen = now;
        let total = self.others(0);
        let priced = here.iter().any(|at| agents[*at].engine().priced());
        let reached = |limit: Budget| budget::reached(limit, total, priced);
        self.spent
            .store(self.limit.is_some_and(reached), Ordering::Relaxed);
        for at in here {
            let agent = &mut agents[at];
            if agent.budget() != self.limit {
                agent.set_budget(self.limit);
            }
            let purse = Purse {
                others: self.others(agent.id()),
                spent: Arc::clone(&self.spent),
            };
            agent.parts().pane_link.set_purse(Some(purse));
        }
        let limit = self.limit?;
        let stands = match limit {
            limit if reached(limit) => Told::Reached,
            limit if reached(limit.share(TOLD_AT)) => Told::Near,
            _ => Told::Nothing,
        };
        if stands <= self.told {
            return None;
        }
        self.told = stands;
        let (used, limit) = budget::now(limit, total, priced)?;
        Some(match stands {
            Told::Reached => tr!(squad_budget_spent, used = used, limit = limit),
            _ => tr!(squad_budget_near, used = used, limit = limit),
        })
    }
}

impl Team {
    /// What each team spent, counted anew.
    pub(super) fn counts_squads(&mut self, agents: &mut Agents) {
        for squad in &mut self.squads {
            // Whoever else the lead started works for the same task, and on its rights: on its limit too.
            let helpers = self.helpers.iter();
            let helpers = helpers.filter(|helper| helper.is_own_of(squad.lead));
            let ids: Vec<u64> = std::iter::once(squad.lead)
                .chain(squad.members())
                .chain(helpers.map(|helper| helper.id))
                .collect();
            let said = squad.pot.counts(agents, &ids);
            if let (Some(said), Some(lead)) = (said, at(agents, squad.lead)) {
                agents[lead].says(said, Tone::Heed);
            }
        }
    }

    /// The team of `lead` is over: what it spent stays counted there, for it was on that session's limit.
    pub(super) fn leaves_pot(lead: &dyn Agent, pot: &Pot) {
        let others = pot.others(lead.id());
        let purse = (others != Spent::default()).then(|| Purse {
            others,
            spent: Arc::default(),
        });
        lead.parts().pane_link.set_purse(purse);
    }
}
