//! `/team` as every surface asks it: what was typed after it, the lines of the choice it opens, and what each says and
//! turns to.

use super::line::{Critic, Line, Part, Word};
use super::{Choice, MOST_BUILDERS, Runs, Squad, Way};
use crate::text::clean;

/// What follows `/team`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asks {
    /// The choice — for this task, if one was given.
    Choose(Option<String>),
    /// `stop`: the team ends.
    End,
    /// `again`, `take`, `drop`: the owner's word where the team waits for it.
    Word(Word),
}

impl Asks {
    pub fn read(rest: &str) -> Self {
        match rest.trim() {
            "" => Asks::Choose(None),
            "stop" => Asks::End,
            "again" => Asks::Word(Word::Again),
            "take" => Asks::Word(Word::Take),
            "drop" => Asks::Word(Word::Drop),
            task => Asks::Choose(Some(task.to_owned())),
        }
    }
}

/// A line of the choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// The word a waiting team is given.
    Word(Word),
    Start,
    Way,
    Builders,
    Critic,
    /// What a part runs on.
    On(Part),
    End,
}

/// What the owner can say to the team `now` that waits for their word: to bring it over only what is built.
pub fn words(now: Option<&Squad>) -> Vec<Word> {
    match now.and_then(Squad::line) {
        Some(line) if line.may_take() => vec![Word::Again, Word::Take, Word::Drop],
        Some(line) if line.stands() => vec![Word::Again, Word::Drop],
        _ => Vec::new(),
    }
}

/// The lines there are: what the team that is here, `now`, is told, and how the next one is.
pub fn rows(now: Option<&Squad>, choice: &Choice) -> Vec<Row> {
    let line = now.and_then(Squad::line);
    let mut rows = Vec::new();
    rows.extend(words(now).into_iter().map(Row::Word));
    if !line.is_some_and(Line::is_under_way) {
        rows.extend([Row::Start, Row::Way, Row::Builders, Row::Critic]);
        rows.extend([Part::Builder(0), Part::Reviewer].map(Row::On));
        rows.extend((choice.critic != Critic::Never).then_some(Row::On(Part::Critic)));
    }
    rows.extend(now.map(|_| Row::End));
    rows
}

impl Row {
    /// What it is about.
    pub fn label(self) -> String {
        match self {
            Row::Word(Word::Again) => tr!(squad_word_again).to_owned(),
            Row::Word(Word::Take) => tr!(squad_word_take).to_owned(),
            Row::Word(Word::Drop) => tr!(squad_word_drop).to_owned(),
            Row::Start => tr!(squad_row_start).to_owned(),
            Row::Way => tr!(squad_row_way).to_owned(),
            Row::Builders => tr!(squad_row_builders).to_owned(),
            Row::Critic => tr!(squad_critic).to_owned(),
            Row::On(part) => tr!(squad_row_on, name = part.shown()),
            Row::End => tr!(squad_row_end).to_owned(),
        }
    }
}

impl Choice {
    /// What stands in the line `row`; `lead`: the model of the session it is started in.
    pub fn says(&self, row: Row, lead: &str) -> String {
        let guided = self.way == Way::Guided;
        match row {
            Row::Word(_) => String::new(),
            Row::Start => {
                let parts = self.parts().into_iter().map(Part::shown);
                parts.collect::<Vec<_>>().join(", ")
            }
            Row::Way if guided => tr!(squad_way_guided).to_owned(),
            Row::Way => tr!(squad_way_free).to_owned(),
            Row::Builders if self.builders == 1 => "1".to_owned(),
            Row::Builders if guided => tr!(squad_builders_guided, n = self.builders),
            Row::Builders => tr!(squad_builders_free, n = self.builders),
            Row::Critic => match self.critic {
                Critic::Never => tr!(squad_critic_never),
                _ if !guided => tr!(squad_critic_free),
                Critic::Large => tr!(squad_critic_large),
                Critic::Always => tr!(squad_critic_always),
            }
            .to_owned(),
            Row::On(part) => match self.runs(part) {
                Some(on) => format!("{} · {}", clean(&on.provider), clean(&on.model)),
                None => tr!(squad_on_lead, model = clean(lead)),
            },
            Row::End => tr!(squad_ends_lost).to_owned(),
        }
    }

    /// The next that may stand in `row`; one that is no choice between a few stays.
    pub fn turns(&mut self, row: Row) {
        match row {
            Row::Way => {
                self.way = match self.way {
                    Way::Guided => Way::Free,
                    Way::Free => Way::Guided,
                };
            }
            Row::Builders => self.builders = self.builders % MOST_BUILDERS + 1,
            Row::Critic => {
                self.critic = match (self.critic, self.way) {
                    // In a free team it is there or not: nobody but the owner and the lead asks it.
                    (Critic::Large, Way::Guided) => Critic::Always,
                    (Critic::Never, _) => Critic::Large,
                    _ => Critic::Never,
                };
            }
            Row::Word(_) | Row::Start | Row::On(_) | Row::End => {}
        }
    }

    /// `part` runs on `on` from now on; `None`: on the lead's model. All builders run on the same.
    pub fn set_runs(&mut self, part: Part, on: Option<Runs>) {
        match part {
            Part::Lead => {}
            Part::Builder(_) => self.builder_on = on,
            Part::Reviewer => self.reviewer_on = on,
            Part::Critic => self.critic_on = on,
        }
    }

    /// What the owner reads as the team begins.
    pub fn comes(&self) -> String {
        let names = self.says(Row::Start, "");
        match self.way {
            Way::Guided => tr!(squad_comes_guided, names = names),
            Way::Free => tr!(squad_comes_free, names = names),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_alone_is_the_owners_and_anything_longer_a_task() {
        assert_eq!(Asks::read("  "), Asks::Choose(None));
        assert_eq!(Asks::read("stop"), Asks::End);
        assert_eq!(Asks::read(" take "), Asks::Word(Word::Take));
        for task in ["stop the flicker", "again and again", "Take"] {
            assert_eq!(Asks::read(task), Asks::Choose(Some(task.to_owned())));
        }
    }

    #[test]
    fn every_line_turns_through_what_it_may_be_and_back() {
        let mut choice = Choice::default();
        let turns = |choice: &mut Choice, row| {
            choice.turns(row);
            choice.says(row, "m")
        };
        let first = choice.says(Row::Critic, "m");
        let turned: Vec<String> = (0..3).map(|_| turns(&mut choice, Row::Critic)).collect();
        assert_eq!(turned[2], first);
        assert_ne!(turned[0], turned[1]);
        let builders: Vec<u8> = (0..3)
            .map(|_| {
                choice.turns(Row::Builders);
                choice.builders
            })
            .collect();
        assert_eq!(builders, [2, 3, 1]);
        // In a free team the critic is there or not.
        choice.turns(Row::Way);
        assert_eq!(choice.way, Way::Free);
        choice.turns(Row::Critic);
        assert_eq!(choice.critic, Critic::Never);
        assert!(!rows(None, &choice).contains(&Row::On(Part::Critic)));
        choice.turns(Row::Critic);
        assert_eq!(choice.critic, Critic::Large);
        choice.turns(Row::Way);
        assert_eq!(choice, Choice::default());
    }

    #[test]
    fn a_team_at_work_is_only_ended_and_one_that_waits_is_told() {
        let choice = Choice::default();
        let alone = rows(None, &choice);
        assert!(alone.first() == Some(&Row::Start) && !alone.contains(&Row::End));
        let mut squad = Squad::new(1, 1, choice.clone());
        let rests = rows(Some(&squad), &choice);
        assert!(rests.first() == Some(&Row::Start) && rests.last() == Some(&Row::End));
        let plan = glut::planning::TeamPlan {
            plan: "p".into(),
            ..Default::default()
        };
        squad
            .line
            .takes(super::super::line::Came::Plan(Box::new(plan)));
        squad.line.takes(super::super::line::Came::Approved);
        assert_eq!(rows(Some(&squad), &choice), [Row::End]);
        // A free team has no stations: it is asked for nothing.
        let free = Squad::new(
            2,
            1,
            Choice {
                way: Way::Free,
                ..choice.clone()
            },
        );
        assert_eq!(rows(Some(&free), &choice).first(), Some(&Row::Start));
    }

    #[test]
    fn a_part_runs_on_what_the_owner_picked_or_as_the_lead() {
        let mut choice = Choice::default();
        let on = Some(Runs {
            provider: "p".into(),
            model: "big".into(),
        });
        choice.set_runs(Part::Builder(1), on);
        assert_eq!(choice.says(Row::On(Part::Builder(0)), "small"), "p · big");
        assert!(
            choice
                .says(Row::On(Part::Reviewer), "small")
                .contains("small")
        );
    }
}
