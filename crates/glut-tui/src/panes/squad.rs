//! The owner's team (`/team`) on the terminal: the choice it opens, a list whose lines turn, its start and its end.
//! What a team is and does is `glut_app::squad`'s and `glut_app::team`'s.

use glut_app::squad::{self, Asks, Choice, Part, Row, Runs, Way, Word};

use super::*;
use crate::picker::{Item, Pick, Picker};

/// What a pane asks for the team it leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TeamAsk {
    /// `/team`, and what followed it.
    Typed(Asks),
    /// A line of the choice.
    Row(Row),
    /// What a part runs on, picked; `None`: the pane's own model.
    Runs(Part, Option<Runs>),
    /// The team begins, or ends: the owner said yes to what goes with the one that is there.
    StartSure,
    EndSure,
}

/// The choice open in the pane of session `lead`.
pub(super) struct Choosing {
    lead: u64,
    choice: Choice,
    /// What the team begins with.
    task: Option<String>,
}

impl Panes {
    pub(super) fn team_asked(&mut self, asked: TeamAsk) {
        match asked {
            TeamAsk::Typed(Asks::Choose(task)) => self.choose_team(task),
            TeamAsk::Typed(Asks::End) | TeamAsk::Row(Row::End) => self.end_team(false),
            TeamAsk::Typed(Asks::Word(word)) | TeamAsk::Row(Row::Word(word)) => {
                self.team_word(word);
            }
            TeamAsk::Row(Row::Start) => self.start_team(false),
            TeamAsk::Row(Row::On(part)) => {
                let choice = self.choosing.as_ref().map(|open| &open.choice);
                let now = choice.and_then(|choice| choice.runs(part)).cloned();
                self.active().picker = Some(self.list[self.active].app.team_models(part, now));
            }
            TeamAsk::Row(row) => self.turn_team(row, |choice| choice.turns(row)),
            TeamAsk::Runs(part, on) => {
                self.turn_team(Row::On(part), |choice| choice.set_runs(part, on));
            }
            TeamAsk::StartSure => self.start_team(true),
            TeamAsk::EndSure => self.end_team(true),
        }
    }

    /// The team the asking pane leads.
    fn team_here(&self) -> Option<&squad::Squad> {
        let lead = self.list[self.active].id;
        self.team.squad_of(lead).filter(|squad| squad.lead == lead)
    }

    /// `/team`: the choice — or, with a team there and nothing under way, the `task` for it at once.
    fn choose_team(&mut self, task: Option<String>) {
        let lead = self.list[self.active].id;
        if let Some(task) = task.clone()
            && self.team_here().is_some()
        {
            if self.team.squad_at_work(lead) {
                return self
                    .active()
                    .tell(crate::text::sentence(tr!(squad_at_work)));
            }
            return self.team.gives_task(lead, task);
        }
        let kept = crate::prefs::Prefs::load(&self.active().parts.home).team;
        self.choosing = Some(Choosing {
            lead,
            choice: kept.unwrap_or_default().tidy(),
            task,
        });
        self.team_choice(Row::Start);
    }

    /// The choice as a list, `at` under the cursor.
    fn team_choice(&mut self, at: Row) {
        let Some(choosing) = &self.choosing else {
            return;
        };
        let asks = |row| Pick::Pane(Request::Team(TeamAsk::Row(row)));
        let model = self.list[self.active].app.engine.model_name();
        let rows = squad::rows(self.team_here(), &choosing.choice);
        let items = rows.into_iter().map(|row| {
            let says = choosing.choice.says(row, model);
            Item::plain(row.label(), says, asks(row))
        });
        let mut title = tr!(squad_title).to_owned();
        if let Some(task) = &choosing.task {
            let task = crate::transcript::clean(&crate::transcript::cut(task, 60));
            title = format!("{title} · {task}");
        }
        self.active().picker = Some(Picker::new(title, items.collect(), Some(&asks(at))));
    }

    /// Changes the line `row` of the choice, which is kept at once and stays open.
    fn turn_team(&mut self, row: Row, turns: impl FnOnce(&mut Choice)) {
        let here = self.list[self.active].id;
        let Some(choosing) = self.choosing.as_mut().filter(|open| open.lead == here) else {
            return;
        };
        turns(&mut choosing.choice);
        let choice = choosing.choice.clone();
        let home = self.active().parts.home.clone();
        if let Err(reason) = crate::prefs::set_team(&home, &choice) {
            self.active().transcript.note(reason, Tone::Fault);
        }
        self.team_choice(row);
    }

    fn start_team(&mut self, sure: bool) {
        let lead = self.list[self.active].id;
        if !sure && !self.team.squad_at_work(lead) && self.team.squad_would_lose(lead) {
            return self.ask_team_ends(TeamAsk::StartSure);
        }
        let Some(choosing) = self.choosing.take().filter(|open| open.lead == lead) else {
            return;
        };
        let Choosing { choice, task, .. } = choosing;
        let started = self.with_team(|team, agents, standing| {
            team.starts_squad(agents, lead, choice.clone(), standing)
        });
        if let Err(reason) = started {
            let said = tr!(squad_not_started, reason = reason);
            self.active().transcript.note(said, Tone::Fault);
            // The choice stands again, with the task in it, for another try.
            self.choosing = Some(Choosing { lead, choice, task });
            return self.team_choice(Row::Start);
        }
        let mut said = choice.comes();
        if let Some(task) = task {
            if choice.way == Way::Free {
                said = format!("{said}\n{}", tr!(squad_task_waits));
            }
            self.team.gives_task(lead, task);
        }
        self.active().tell(said);
    }

    fn end_team(&mut self, sure: bool) {
        let lead = self.team.lead_of(self.list[self.active].id);
        if self.team.squad_of(lead).is_none() {
            return self.active().tell(crate::text::sentence(tr!(squad_none)));
        }
        if !sure && self.team.squad_would_lose(lead) {
            return self.ask_team_ends(TeamAsk::EndSure);
        }
        self.with_team(|team, agents, _| team.ends_squad(agents, lead));
        // The one it was said in may go with the team.
        if let Some(pane) = self.list.iter_mut().find(|pane| pane.id == lead) {
            pane.app.tell(tr!(squad_ended));
        }
    }

    /// Asked before a team ends that has something to lose; `then` is the yes.
    fn ask_team_ends(&mut self, then: TeamAsk) {
        let items = vec![
            Item::plain(tr!(squad_ends_no), "", Pick::Shown),
            Item::plain(
                tr!(squad_ends_yes),
                tr!(squad_ends_lost),
                Pick::Pane(Request::Team(then)),
            ),
        ];
        let picker = Picker::new(tr!(squad_ends_title), items, None).guarded();
        self.active().picker = Some(picker);
    }

    fn team_word(&mut self, word: Word) {
        let here = self.list[self.active].id;
        let said = self.with_team(|team, agents, _| team.squad_word(agents, here, word));
        if let Err(reason) = said {
            self.active().tell(crate::text::sentence(&reason));
        }
    }

    /// Members whose place another takes, or whose team is over, go; and the tasks whose team is here begin.
    pub(super) fn step_teams(&mut self) {
        for id in self.team.take_leaving() {
            if let Some(at) = self.list.iter().position(|pane| pane.id == id) {
                self.close_helper(at);
            }
        }
        for (lead, task) in self.team.take_tasks() {
            if let Some(pane) = self.list.iter_mut().find(|pane| pane.id == lead) {
                pane.app.deliver(task);
            }
        }
    }
}

#[cfg(test)]
mod tests;
