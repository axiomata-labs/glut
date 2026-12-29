//! A goal (`/goal`) on the terminal: a pane as its seat, its steps, and what the owner hears of it while they look
//! elsewhere. What a goal is and does is `glut_app::goal`'s.

use glut_app::goal::{self, Kept, Pursuit, Seat, Tiding};

use super::*;
use crate::notify::Occasion;
use crate::tiles::{Goes, Stand, Tile};

impl Seat for Pane {
    fn goal(&self) -> Option<&Pursuit> {
        self.app.goal.as_ref()
    }

    fn goal_mut(&mut self) -> &mut Option<Pursuit> {
        &mut self.app.goal
    }

    fn rests(&self) -> bool {
        self.app.rests()
    }

    fn looks(&mut self, on: bool) {
        self.app.looks_at_goal(on);
    }

    fn lends(&self) -> crate::btw::Asked {
        self.app.side_asked()
    }

    fn pays(&mut self, usage: glut::Usage, prices: Option<glut::Prices>) {
        self.app.pays_beside(usage, prices);
    }

    fn keeps(&mut self, goal: Option<Kept>) {
        self.app.session.pursues(goal);
        // The end of a turn or a look keeps the session with it.
        if !self.app.turn_runs() {
            self.app.keep();
        }
    }
}

impl Panes {
    /// `/goal <rest>` in the active pane.
    pub(super) fn goal_asked(&mut self, rest: &str) {
        let at = self.active;
        let looked = self.list[at].app.is_looked_at();
        match goal::command(&mut self.list[at], rest) {
            Ok(said) => self.list[at].app.tell(said),
            Err(why) => self.list[at].app.transcript.note(why, Tone::Fault),
        }
        self.goal_rests(at, looked);
    }

    /// What the owner and the others wrote while Glut `looked` at the work in the pane at `at` goes on, once it does
    /// not any more.
    pub(super) fn goal_rests(&mut self, at: usize, looked: bool) {
        let app = &mut self.list[at].app;
        if looked && !app.is_looked_at() {
            app.looked();
        } else {
            app.goes_free();
        }
    }

    /// Every goal takes its next step where its session rests.
    pub(super) fn step_goals(&mut self) {
        for at in 0..self.list.len() {
            if let Some(tiding) = goal::steps(&mut self.list[at]) {
                self.goal_told(at, tiding);
            }
        }
    }

    /// The goal of the pane at `at` is reached, stands still or waits for an answer: a tile where the owner does not
    /// see it, a message while they are elsewhere.
    pub(super) fn goal_told(&mut self, at: usize, tiding: Tiding) {
        let pane = &self.list[at];
        let ran = pane.app.working_since.map(|since| since.elapsed());
        let ran = ran.unwrap_or_default();
        let seen = at == self.active;
        let goes = match (&pane.name, pane.background) {
            (Some(name), true) => Goes::Behind {
                name: name.clone(),
                asks: false,
            },
            _ => Goes::Pane(pane.id),
        };
        let who = self.shown_label(at);
        if !seen {
            let stand = match tiding.reached {
                true => Stand::Done,
                false => Stand::Asks,
            };
            let said = tiding.said.lines().next().unwrap_or_default();
            self.tiles.push(Tile::new(who.clone(), stand, said, goes));
        }
        let occasion = Occasion::Ended {
            ran,
            answered: tiding.reached,
        };
        let choice = crate::notify::choice();
        let focused = self.notifier.focused;
        if focused != Some(true) && crate::notify::worth_a_message(choice, focused, &occasion, ran)
        {
            let who = (self.list.len() > 1).then_some(who);
            self.notifier.push(who, &occasion);
        }
    }
}
