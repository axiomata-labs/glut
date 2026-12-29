//! A session of the window as the seat of a goal (`/goal`): what `glut_app::goal` needs of it.

use glut::{Prices, Usage};
use glut_app::btw::Asked;
use glut_app::goal::{Kept, Pursuit, Seat};
use glut_app::team::Agent as _;

use super::{Live, Work};

impl Seat for Live {
    fn goal(&self) -> Option<&Pursuit> {
        self.goal.as_ref()
    }

    fn goal_mut(&mut self) -> &mut Option<Pursuit> {
        &mut self.goal
    }

    fn rests(&self) -> bool {
        let stands = self.stands();
        !(stands.turn || stands.works || stands.open)
            && !self.runs_own()
            && self.subagents() == 0
            && !self.awaits()
            && self.seat.mail.waiting() == 0
            && self.switch_after.is_none()
            && !self.renews
    }

    fn looks(&mut self, on: bool) {
        if on {
            self.work(Work::Looking);
        } else if self.is_looked_at() {
            (self.work, self.cancel) = (None, None);
            self.talk.ended();
        }
    }

    fn lends(&self) -> Asked {
        Live::lends(self)
    }

    fn pays(&mut self, usage: Usage, prices: Option<Prices>) {
        Live::pays(self, usage, prices);
    }

    fn keeps(&mut self, goal: Option<Kept>) {
        self.kept.pursues(goal);
        self.unkept = true;
    }
}

impl Live {
    /// Whether Glut looks at the work for the goal now.
    pub fn is_looked_at(&self) -> bool {
        self.work == Some(Work::Looking)
    }

    /// Whether the end of a turn is no end of the work: the goal goes on from it.
    pub fn follows_goal(&self) -> bool {
        self.goal.as_ref().is_some_and(Pursuit::follows)
    }

    /// The owner takes back what the goal was built on: it stands still until they let it go on.
    pub(super) fn pauses_goal(&mut self) {
        let Some(goal) = &mut self.goal else { return };
        let Some(said) = goal.pauses() else { return };
        let kept = goal.kept();
        self.keeps(kept);
        self.talk.say(said, glut_app::text::Tone::Heed);
    }
}
