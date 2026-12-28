//! A team as its lead's surface shows it: where the task stands, and who does what.

use super::line::{Part, Station};
use super::{Place, Squad};

/// How a station stands for the task under way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Done,
    /// Somebody works at it.
    Now,
    /// It waits for the owner: their answer about the plan, or their word.
    Waits,
    /// This task goes without it.
    Skipped,
    Ahead,
}

/// A member's place, as it is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub part: Part,
    /// The name it is reached by.
    pub name: String,
    pub place: Place,
}

/// The whole of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    /// Its stations in their order; empty for a free team, which has none.
    pub stations: Vec<(Station, Stage)>,
    /// Everybody but the lead.
    pub members: Vec<Member>,
}

impl Squad {
    /// It as it is now; `works`: its lead has a turn under way.
    pub fn view(&self, works: bool) -> View {
        let stations = self.line().map(|line| {
            let here = line.station();
            let waits = line.stands() || line.is_asked();
            let rests = !works && !waits && !line.is_under_way() && !line.is_asking();
            let stage = |station| {
                if line.skips(station) {
                    Stage::Skipped
                } else if station < here {
                    Stage::Done
                } else if station > here || rests {
                    Stage::Ahead
                } else if waits {
                    Stage::Waits
                } else {
                    Stage::Now
                }
            };
            Station::ALL.map(|station| (station, stage(station)))
        });
        let members = self.seats().iter().map(|seat| Member {
            part: seat.part,
            name: seat.name.clone(),
            place: seat.place,
        });
        View {
            stations: stations.into_iter().flatten().collect(),
            members: members.collect(),
        }
    }
}

impl View {
    /// The station the task is at, where one is under way.
    pub fn now(&self) -> Option<(Station, Stage)> {
        let at = |(_, stage): &&(Station, Stage)| matches!(stage, Stage::Now | Stage::Waits);
        self.stations.iter().find(at).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::super::line::Came;
    use super::super::{Choice, Critic, Way, Word};
    use super::*;

    fn stages(squad: &Squad, works: bool) -> Vec<Stage> {
        let stations = squad.view(works).stations;
        stations.into_iter().map(|(_, stage)| stage).collect()
    }

    #[test]
    fn a_tasks_way_shows_what_is_done_what_is_passed_over_and_where_the_owner_is_waited_for() {
        use Stage::{Ahead, Done, Now, Skipped, Waits};
        let choice = Choice {
            critic: Critic::Never,
            ..Choice::default()
        };
        let mut squad = Squad::new(1, 1, choice);
        assert_eq!(stages(&squad, false), [Ahead; 6]);
        assert_eq!(squad.view(false).now(), None);
        assert_eq!(stages(&squad, true)[0], Now);
        // A small task: no tests written first.
        let plan = glut::planning::TeamPlan {
            plan: "p".into(),
            ..Default::default()
        };
        squad.line.takes(Came::Plan(Box::new(plan)));
        assert_eq!(stages(&squad, true)[0], Waits);
        squad.line.takes(Came::Approved);
        squad.line.takes(Came::Ready(Ok(())));
        assert_eq!(
            stages(&squad, false),
            [Done, Skipped, Now, Ahead, Ahead, Ahead]
        );
        squad
            .line
            .takes(Came::Silent(Part::Builder(0), "gone".into()));
        assert_eq!(squad.view(false).now(), Some((Station::Build, Waits)));
        squad.line.takes(Came::Owner(Word::Drop));
        assert_eq!(stages(&squad, false), [Ahead; 6]);
    }

    #[test]
    fn a_free_team_has_members_and_no_stations() {
        let choice = Choice {
            way: Way::Free,
            ..Choice::default()
        };
        let view = Squad::new(1, 1, choice).view(true);
        assert!(view.stations.is_empty() && view.now().is_none());
        let names: Vec<&str> = view.members.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["builder", "reviewer", "critic"]);
    }
}
