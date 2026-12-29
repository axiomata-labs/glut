//! The owner's team (`/team`): agents the owner sets up at once, each with its part — a lead, who is the session it is
//! started in, one builder or more, a reviewer, a critic. Free, they stand ready and the lead gives them work as it
//! gives its helpers; guided, Glut takes each task through its stations ([`line`]).
//!
//! Here is what a team is and how it stands; [`crate::team`] seats its members and takes the line's steps.

mod chosen;
mod jobs;
pub mod line;
mod said;
mod view;
pub(crate) mod words;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use glut::permissions::{Answer, AskRequest, Mode};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use tokio::task::AbortHandle;

pub use chosen::{Asks, Row, rows, words as words_for};
pub(crate) use jobs::{Brings, Checks, Hold, SHUT, Work, join, keep, let_go, make};
pub use jobs::{Did, Made, Own};
pub use line::{Clash, Critic, Part, Report, Stand, Station, Stuck, Word};
pub use view::{Member, Stage, View};

use crate::arena::Took;
use crate::team::Pot;
use line::Line;

/// The most builders a team has.
pub const MOST_BUILDERS: u8 = 3;

/// How a team works.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    /// Glut takes each task through its stations.
    #[default]
    Guided,
    /// The lead gives the others work, and the owner writes to each as they like.
    Free,
}

/// What a member runs on, where it is not the lead's model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Runs {
    pub provider: String,
    pub model: String,
}

/// The team the owner chose, kept for the next one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Choice {
    pub way: Way,
    /// How many builders at most: a plan takes more than one only for parts that touch different files.
    pub builders: u8,
    /// When the critic looks, in a guided team; `never` seats none in either.
    pub critic: Critic,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub builder_on: Option<Runs>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviewer_on: Option<Runs>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub critic_on: Option<Runs>,
}

impl Default for Choice {
    fn default() -> Self {
        Choice {
            way: Way::default(),
            builders: 1,
            critic: Critic::default(),
            builder_on: None,
            reviewer_on: None,
            critic_on: None,
        }
    }
}

impl Choice {
    /// Within what a team may be, whatever a file says.
    pub fn tidy(mut self) -> Self {
        self.builders = self.builders.clamp(1, MOST_BUILDERS);
        self
    }

    /// Everybody but the lead, as they are shown.
    pub fn parts(&self) -> Vec<Part> {
        let builders = (0..self.builders).map(Part::Builder);
        let critic = (self.critic != Critic::Never).then_some(Part::Critic);
        builders.chain([Part::Reviewer]).chain(critic).collect()
    }

    /// What `part` runs on; `None`: the lead's model.
    pub fn runs(&self, part: Part) -> Option<&Runs> {
        match part {
            Part::Lead => None,
            Part::Builder(_) => self.builder_on.as_ref(),
            Part::Reviewer => self.reviewer_on.as_ref(),
            Part::Critic => self.critic_on.as_ref(),
        }
    }
}

/// A place in the owner's team that a session is made for, or has.
#[derive(Debug, Clone)]
pub struct Sits {
    /// The team's mark.
    pub squad: u64,
    pub part: Part,
    /// The mode the member begins in.
    pub(crate) mode: Mode,
    /// The team's copy it works in; `None` in a free team.
    pub(crate) own: Option<Arc<Own>>,
}

/// Who has a member's place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Empty,
    /// Its session is being made.
    Coming,
    /// Its session.
    Here(u64),
}

/// One member's place in a team.
#[derive(Debug, Clone)]
pub struct Seat {
    pub part: Part,
    pub name: String,
    pub place: Place,
    /// What it is asked once it is here.
    pub(crate) due: Option<String>,
    /// The number of what it was asked and has not answered yet.
    pub(crate) asked: Option<u32>,
    /// How often it was told to go on with that, its turn having ended at a limit of a turn's.
    pub(crate) went_on: u8,
}

/// A lead's question about its plan, which the owner has not seen yet.
pub(crate) struct Held {
    pub request: AskRequest,
    pub reply: oneshot::Sender<Answer>,
}

/// A team there is.
pub struct Squad {
    /// Tells it from every other of the window.
    pub(crate) mark: u64,
    /// The session the owner started it in.
    pub lead: u64,
    pub choice: Choice,
    pub(crate) line: Line,
    pub(crate) seats: Vec<Seat>,
    /// The copies of a guided team ([`Made::copies`]).
    pub(crate) copies: Vec<Arc<Own>>,
    /// What it has made so far.
    pub(crate) work: Work,
    /// How the lead's folder stood when the copies were made of it.
    pub(crate) stood: String,
    /// The copies hold work that is over: the next task gets new ones, and new members.
    pub(crate) worn: bool,
    /// Copies are being made.
    pub(crate) makes: bool,
    /// The line waits for the copies.
    pub(crate) waits: bool,
    pub(crate) held: Option<Held>,
    /// The mode the owner approved the plan into, and the lead's own before the team.
    pub(crate) mode: Mode,
    pub(crate) mode_before: Option<Mode>,
    /// The first copy's tree before the reviewer began to write its tests: what is there since is theirs, however
    /// often it is asked. `None`: it writes none now.
    pub(crate) before: Option<String>,
    /// Who is asked for what, once the work lies where they read it.
    pub(crate) due: Option<(Part, String)>,
    /// What runs beside the surface for it and may ask the owner: it ends with the team.
    pub(crate) runs: Vec<AbortHandle>,
    /// The team is over: what still runs changes nothing any more.
    pub(crate) over: Arc<AtomicBool>,
    /// The owner said to bring the work over as it is.
    pub(crate) forced: bool,
    /// How the last work lies in the lead's folder.
    pub(crate) took: Option<Took>,
    /// The lead was told that everybody is here.
    pub(crate) told: bool,
    /// What `/team` was given for the lead to begin with.
    pub(crate) task: Option<String>,
    /// What all of them may spend together.
    pub(crate) pot: Pot,
}

impl Squad {
    pub(crate) fn new(mark: u64, lead: u64, choice: Choice) -> Self {
        let seats = choice.parts().into_iter().map(|part| Seat {
            name: said::name(part),
            part,
            place: Place::Empty,
            due: None,
            asked: None,
            went_on: 0,
        });
        Squad {
            mark,
            lead,
            line: Line::new(choice.critic),
            seats: seats.collect(),
            choice,
            copies: Vec::new(),
            work: Work::default(),
            stood: String::new(),
            worn: false,
            makes: false,
            waits: false,
            held: None,
            mode: Mode::Plan,
            mode_before: None,
            before: None,
            due: None,
            runs: Vec::new(),
            over: Arc::default(),
            forced: false,
            took: None,
            told: false,
            task: None,
            pot: Pot::default(),
        }
    }

    pub fn is_guided(&self) -> bool {
        self.choice.way == Way::Guided
    }

    /// Its task's way so far; a free team has none.
    pub fn line(&self) -> Option<&Line> {
        self.is_guided().then_some(&self.line)
    }

    /// Everybody but the lead.
    pub fn seats(&self) -> &[Seat] {
        &self.seats
    }

    /// The sessions of its members, the lead's not among them.
    pub fn members(&self) -> impl Iterator<Item = u64> {
        self.seats.iter().filter_map(|seat| match seat.place {
            Place::Here(id) => Some(id),
            _ => None,
        })
    }

    /// The part session `id` has in it.
    pub fn part_of(&self, id: u64) -> Option<Part> {
        if id == self.lead {
            return Some(Part::Lead);
        }
        let seat = self.seats.iter().find(|seat| seat.place == Place::Here(id));
        seat.map(|seat| seat.part)
    }

    pub(crate) fn seat(&mut self, part: Part) -> Option<&mut Seat> {
        self.seats.iter_mut().find(|seat| seat.part == part)
    }

    /// The copy `part` works in: a builder in its own, whoever judges the work where no builder writes.
    pub(crate) fn copy_of(&self, part: Part) -> Option<&Arc<Own>> {
        match part {
            Part::Builder(at) => self.copies.get(usize::from(at) + 1),
            _ => self.copies.first(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_team_is_kept_as_the_owner_chose_it_and_never_larger_than_one_may_be() {
        let read = |text: &str| serde_json::from_str::<Choice>(text).unwrap().tidy();
        assert_eq!(read("{}"), Choice::default());
        let chosen = Choice {
            way: Way::Free,
            builders: 2,
            critic: Critic::Always,
            critic_on: Some(Runs {
                provider: "p".into(),
                model: "m".into(),
            }),
            ..Choice::default()
        };
        let kept = serde_json::to_string(&chosen).unwrap();
        assert_eq!(read(&kept), chosen, "{kept}");
        assert_eq!(read(r#"{"builders": 40}"#).builders, MOST_BUILDERS);
        assert_eq!(read(r#"{"builders": 0}"#).builders, 1);
        assert_eq!(
            chosen.parts(),
            [
                Part::Builder(0),
                Part::Builder(1),
                Part::Reviewer,
                Part::Critic
            ]
        );
        let alone = Choice {
            critic: Critic::Never,
            ..Choice::default()
        };
        assert_eq!(alone.parts(), [Part::Builder(0), Part::Reviewer]);
    }
}
