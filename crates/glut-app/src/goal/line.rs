//! The way of a goal (`/goal`): a round of the model's work, a look at it by somebody else, the next round — until it is
//! reached or something stops it. Whoever built never says that it is reached: a command does that Glut runs itself, or
//! the critic.
//!
//! Nothing here runs, writes or asks: [`Line::takes`] hears what came of the last step and says what comes next.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::prints::Print;
use super::words;

/// How many rounds a goal has unless the owner says otherwise, and the most they may say.
pub const ROUNDS: u32 = 20;
pub const MOST_ROUNDS: u32 = 100;
/// How many rounds in a row may bring nothing new.
pub const MOST_STILL: u32 = 3;

/// The goal as the owner said yes to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Aim {
    /// Their own words.
    pub text: String,
    /// The command that shows it is reached.
    pub check: Option<String>,
    /// The critic reads what was built before the goal counts as reached, though the command passes.
    #[serde(default)]
    pub critic: bool,
    /// The most rounds.
    pub rounds: u32,
}

/// How the last turn before a look ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Turn {
    Answered(String),
    /// At the limit of a turn — its steps, its time, the same call again and again: a round is over, no more.
    Cut,
    /// The owner stopped it.
    Stopped,
    /// The session's budget is spent.
    Spent,
    Failed(String),
}

/// How a check ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Passed,
    Failed,
    /// It ran past its time, or named a program that is not there.
    Broke,
    /// It was not let run, or could not be started.
    Refused,
}

/// Glut's own look at what a round made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub how: How,
    /// The end of what it printed.
    pub output: String,
    /// How the folder stood before it ran, as one name; `None` where nobody keeps count.
    pub tree: Option<String>,
    /// What was changed of what the check itself is made of.
    pub weaker: Vec<String>,
    /// It passed, and nobody can say whether any of that was changed.
    pub blind: bool,
}

/// What the critic holds the work for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Reached,
    /// Not reached, and closer than before.
    Closer,
    /// Not reached, and no closer.
    Still,
}

/// The critic's look at what the rounds made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judged {
    /// `None`: it gave no verdict, though asked twice.
    pub verdict: Option<Verdict>,
    pub said: String,
    pub tree: Option<String>,
}

/// What came of a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Came {
    /// The session rests after a turn.
    Rested(Turn),
    Checked(Checked),
    Judged(Judged),
    /// The critic could not be asked, or could not look, and why.
    NotJudged(Turn),
}

/// What Glut does next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Do {
    /// Run the check.
    Check,
    /// Have the critic look, with these words.
    Judge(String),
    /// The model gets the next round, with these words.
    Round(String),
    /// The model asks the owner this: their answer comes first.
    Wait(String),
    /// The goal stands still until the owner lets it go on.
    Hold(Why),
    Reached(Box<Reached>),
}

/// Why a goal stands still.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// The owner's word: `/goal pause`, a turn stopped, the conversation taken back.
    Owner,
    /// The rounds are used up.
    Rounds(u32),
    /// So many rounds in a row brought nothing new.
    Still(u32),
    Spent,
    /// The check could not run at all, and what was said of it.
    NoCheck(String),
    /// The critic said no clear word, and what it said.
    NoVerdict(String),
    Failed(String),
    /// Glut was closed meanwhile.
    Closed,
}

/// A goal that is reached.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reached {
    pub rounds: u32,
    /// The check that passed.
    pub check: Option<String>,
    /// What the critic said, where it was asked.
    pub judged: Option<String>,
    /// What was changed of what the check is made of.
    pub weaker: Vec<String>,
    /// Nobody can say whether any of that was changed.
    pub blind: bool,
}

/// Where a goal stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum At {
    /// The model works, or the owner and it speak.
    Works,
    /// The model asked the owner something.
    Waits(String),
    Checks,
    Judges,
    Holds(Why),
}

/// What went before a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum After {
    /// Nothing was built yet.
    Nothing,
    /// The owner let it go on: no round it could be measured by.
    Pause,
    Round,
    /// A round that spent the budget: nothing that costs follows.
    Spent,
}

/// A goal on its way.
#[derive(Debug, Clone)]
pub struct Line {
    aim: Aim,
    at: At,
    after: After,
    /// How many rounds began, and how many there may be.
    round: u32,
    most: u32,
    still: u32,
    /// How the folder stood after each round, and what the check printed.
    trees: HashSet<String>,
    prints: HashSet<Print>,
    /// The folder never stood after a round as it did at the last check.
    fresh: bool,
    /// The check passed before anything was built: it does not show the goal by itself.
    passed_before: bool,
    /// The model's last word, and the critic's.
    said: String,
    judged: String,
    last: Option<Checked>,
}

impl Line {
    /// The goal `aim`, and the first step towards it.
    pub fn begin(aim: Aim) -> (Self, Do) {
        let mut line = Line {
            at: At::Works,
            after: After::Nothing,
            round: 0,
            most: aim.rounds,
            still: 0,
            trees: HashSet::new(),
            prints: HashSet::new(),
            fresh: true,
            passed_before: false,
            said: String::new(),
            judged: String::new(),
            last: None,
            aim,
        };
        let first = match line.aim.check {
            Some(_) => line.checks(),
            None => line.next(&words::Open::Nothing),
        };
        (line, first)
    }

    /// A goal kept with its session, `round` of whose rounds were used: it stands still until the owner says so.
    pub fn kept(aim: Aim, round: u32) -> Self {
        let (mut line, _) = Self::begin(aim);
        line.round = round;
        line.at = At::Holds(Why::Closed);
        if round > 0 {
            line.after = After::Pause;
        }
        line
    }

    /// The goal as its session keeps it for [`Self::kept`]: that the check showed nothing by itself among it.
    pub fn keeps(&self) -> Aim {
        Aim {
            critic: self.aim.critic || self.passed_before,
            ..self.aim.clone()
        }
    }

    pub fn aim(&self) -> &Aim {
        &self.aim
    }

    pub fn at(&self) -> &At {
        &self.at
    }

    /// The round under way, or the last one there was; 0 before the first.
    pub fn round(&self) -> u32 {
        self.round
    }

    pub fn most(&self) -> u32 {
        self.most
    }

    pub fn is_held(&self) -> bool {
        matches!(self.at, At::Holds(_))
    }

    /// Glut or the critic looks at it right now.
    pub fn looks(&self) -> bool {
        matches!(self.at, At::Checks | At::Judges)
    }

    /// It stands no longer still, and nothing was done for it yet.
    pub fn goes(&mut self) {
        self.at = At::Works;
    }

    /// Stands still from now on.
    pub fn hold(&mut self, why: Why) -> Do {
        self.at = At::Holds(why.clone());
        Do::Hold(why)
    }

    /// The owner lets it go on: with a look first, for they may have changed something themselves.
    pub fn resume(&mut self) -> Do {
        if self.round >= self.most {
            self.most = self.round + self.aim.rounds;
        }
        self.still = 0;
        if self.after != After::Nothing {
            self.after = After::Pause;
        }
        match self.round {
            0 if self.aim.check.is_none() => self.next(&words::Open::Nothing),
            _ => self.look(),
        }
    }

    /// The owner said yes to another card of the same goal: it is measured by `aim` from now on, and goes on with that.
    pub fn measured_by(&mut self, aim: Aim) -> Do {
        self.most = self.round + aim.rounds;
        // Nobody saw this one fail without the work: the critic reads too.
        let critic = aim.critic || self.round > 0;
        self.aim = Aim { critic, ..aim };
        self.passed_before = false;
        self.prints.clear();
        self.resume()
    }

    /// What was looked at is no longer what stands there: the owner spoke in between.
    pub fn forget_look(&mut self) {
        if self.looks() {
            self.at = At::Works;
        }
    }

    /// What comes after `came`; `None` where it came too late to matter.
    pub fn takes(&mut self, came: Came) -> Option<Do> {
        Some(match (&self.at, came) {
            (At::Works | At::Waits(_), Came::Rested(turn)) => self.rested(turn),
            (At::Checks, Came::Checked(checked)) => self.checked(checked),
            (At::Judges, Came::Judged(judged)) => self.judged(judged),
            (At::Judges, Came::NotJudged(turn)) => match turn {
                Turn::Spent => self.hold(Why::Spent),
                Turn::Stopped => self.hold(Why::Owner),
                Turn::Failed(why) => self.hold(Why::Failed(why)),
                Turn::Answered(said) => self.hold(Why::NoVerdict(said)),
                Turn::Cut => self.hold(Why::NoVerdict(String::new())),
            },
            _ => return None,
        })
    }

    fn rested(&mut self, turn: Turn) -> Do {
        match turn {
            Turn::Answered(said) => {
                if let Some(question) = words::question(&said) {
                    self.at = At::Waits(question.to_owned());
                    return Do::Wait(question.to_owned());
                }
                self.said = said;
                self.look()
            }
            Turn::Cut => {
                self.said.clear();
                self.look()
            }
            Turn::Stopped => self.hold(Why::Owner),
            Turn::Failed(why) => self.hold(Why::Failed(why)),
            // The check costs nothing, and may find it reached.
            Turn::Spent if self.aim.check.is_some() => {
                self.after = After::Spent;
                self.checks()
            }
            Turn::Spent => self.hold(Why::Spent),
        }
    }

    fn look(&mut self) -> Do {
        match self.aim.check {
            Some(_) => self.checks(),
            None => self.judges(),
        }
    }

    fn checks(&mut self) -> Do {
        self.at = At::Checks;
        Do::Check
    }

    fn judges(&mut self) -> Do {
        self.at = At::Judges;
        Do::Judge(words::judge(&words::Look {
            aim: &self.aim,
            checked: self.last.as_ref(),
            passed_before: self.passed_before,
            built: &self.said,
            judged: &self.judged,
        }))
    }

    fn checked(&mut self, checked: Checked) -> Do {
        self.fresh = self.is_new(&checked.tree);
        let (how, output) = (checked.how, checked.output.clone());
        self.last = Some(checked);
        let first = self.after == After::Nothing;
        match how {
            How::Refused => self.hold(Why::NoCheck(output)),
            // Nothing the model did broke it: what it is missing the owner knows.
            How::Broke if first => self.hold(Why::NoCheck(output)),
            How::Passed if first => {
                self.passed_before = true;
                self.next(&words::Open::PassedBefore)
            }
            How::Passed => {
                let weaker = self
                    .last
                    .as_ref()
                    .is_some_and(|last| last.blind || !last.weaker.is_empty());
                match self.aim.critic || self.passed_before || weaker {
                    true if self.after == After::Spent => self.hold(Why::Spent),
                    true => self.judges(),
                    false => self.reached(None),
                }
            }
            How::Failed | How::Broke => {
                let printed = self.prints.insert(Print::of(&output));
                self.again(self.fresh && printed, &words::Open::Check(output))
            }
        }
    }

    fn judged(&mut self, judged: Judged) -> Do {
        let new = self.is_new(&judged.tree);
        match judged.verdict {
            Some(Verdict::Reached) => self.reached(Some(judged.said)),
            None => self.hold(Why::NoVerdict(judged.said)),
            Some(verdict) => {
                self.judged.clone_from(&judged.said);
                // Where a check ran, how the folder stands was counted with it.
                let new = match self.aim.check {
                    Some(_) => self.fresh,
                    None => new,
                };
                self.again(
                    new && verdict == Verdict::Closer,
                    &words::Open::Critic(judged.said),
                )
            }
        }
    }

    /// Whether the folder never stood like this after a round. Where nobody keeps count it may have changed.
    fn is_new(&mut self, tree: &Option<String>) -> bool {
        let Some(tree) = tree else { return true };
        self.trees.insert(tree.clone())
    }

    /// Not reached: the next round, unless there is none left, or the last ones brought nothing. `moved`: this one did.
    fn again(&mut self, moved: bool, open: &words::Open) -> Do {
        match self.after {
            After::Spent => return self.hold(Why::Spent),
            After::Round if moved => self.still = 0,
            After::Round => self.still += 1,
            After::Nothing | After::Pause => {}
        }
        if self.still >= MOST_STILL {
            return self.hold(Why::Still(self.still));
        }
        if self.round >= self.most {
            return self.hold(Why::Rounds(self.round));
        }
        self.next(open)
    }

    fn next(&mut self, open: &words::Open) -> Do {
        self.round += 1;
        (self.at, self.after) = (At::Works, After::Round);
        Do::Round(words::round(&self.aim, self.round, self.most, open))
    }

    fn reached(&mut self, judged: Option<String>) -> Do {
        let (weaker, blind) = (self.last.take())
            .map(|last| (last.weaker, last.blind))
            .unwrap_or_default();
        Do::Reached(Box::new(Reached {
            rounds: self.round,
            check: self.aim.check.clone(),
            judged,
            weaker,
            blind,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aim(check: Option<&str>) -> Aim {
        Aim {
            text: "make the tests pass".into(),
            check: check.map(str::to_owned),
            critic: false,
            rounds: 5,
        }
    }

    fn checked(how: How, output: &str, tree: &str) -> Came {
        Came::Checked(Checked {
            how,
            output: output.into(),
            tree: Some(tree.into()),
            weaker: Vec::new(),
            blind: false,
        })
    }

    fn judged(verdict: Option<Verdict>, tree: &str) -> Came {
        Came::Judged(Judged {
            verdict,
            said: "the size is missing".into(),
            tree: Some(tree.into()),
        })
    }

    fn done() -> Came {
        Came::Rested(Turn::Answered("done".into()))
    }

    /// A goal with a check that failed before anything was built, its first round under way.
    fn under_way() -> Line {
        let (mut line, first) = Line::begin(aim(Some("make test")));
        assert_eq!(first, Do::Check);
        let next = line.takes(checked(How::Failed, "2 failed", "a"));
        assert!(matches!(next, Some(Do::Round(_))), "{next:?}");
        assert_eq!((line.round(), line.at()), (1, &At::Works));
        line
    }

    #[test]
    fn a_goal_is_reached_when_its_check_passes_after_a_round() {
        let mut line = under_way();
        assert_eq!(line.takes(done()), Some(Do::Check));
        let next = line.takes(checked(How::Failed, "1 failed", "b"));
        let Some(Do::Round(said)) = next else {
            panic!("{next:?}")
        };
        assert!(
            said.contains("make the tests pass") && said.contains("1 failed"),
            "{said}"
        );
        assert_eq!(line.takes(done()), Some(Do::Check));
        let Some(Do::Reached(reached)) = line.takes(checked(How::Passed, "ok", "c")) else {
            panic!("not reached")
        };
        assert_eq!((reached.rounds, reached.judged), (2, None));
        assert_eq!(reached.check.as_deref(), Some("make test"));
    }

    #[test]
    fn a_check_that_passes_before_anything_is_built_shows_nothing_and_the_critic_reads_at_the_end()
    {
        let (mut line, _) = Line::begin(aim(Some("make test")));
        let next = line.takes(checked(How::Passed, "ok", "a"));
        assert!(matches!(next, Some(Do::Round(_))), "{next:?}");
        line.takes(done());
        let next = line.takes(checked(How::Passed, "ok", "b"));
        assert!(matches!(next, Some(Do::Judge(_))), "{next:?}");
        let next = line.takes(judged(Some(Verdict::Reached), "b"));
        let Some(Do::Reached(reached)) = next else {
            panic!("{next:?}")
        };
        assert!(reached.judged.is_some());
    }

    #[test]
    fn the_critic_reads_too_where_the_owner_wants_it_or_the_check_was_touched() {
        let (mut line, _) = Line::begin(Aim {
            critic: true,
            ..aim(Some("make test"))
        });
        line.takes(checked(How::Failed, "x", "a"));
        line.takes(done());
        let next = line.takes(checked(How::Passed, "ok", "b"));
        assert!(matches!(next, Some(Do::Judge(_))), "{next:?}");

        let mut line = under_way();
        line.takes(done());
        let next = line.takes(Came::Checked(Checked {
            how: How::Passed,
            output: "ok".into(),
            tree: Some("b".into()),
            weaker: vec!["tests/a.rs".into()],
            blind: false,
        }));
        let Some(Do::Judge(said)) = next else {
            panic!("{next:?}")
        };
        assert!(said.contains("tests/a.rs"), "{said}");
        let next = line.takes(judged(Some(Verdict::Reached), "b"));
        let Some(Do::Reached(reached)) = next else {
            panic!("{next:?}")
        };
        assert_eq!(reached.weaker, ["tests/a.rs"]);
    }

    #[test]
    fn without_a_check_the_critic_judges_each_round() {
        let (mut line, first) = Line::begin(aim(None));
        assert!(matches!(first, Do::Round(_)), "{first:?}");
        let next = line.takes(done());
        assert!(matches!(next, Some(Do::Judge(_))), "{next:?}");
        let next = line.takes(judged(Some(Verdict::Closer), "a"));
        let Some(Do::Round(said)) = next else {
            panic!("{next:?}")
        };
        assert!(said.contains("the size is missing"), "{said}");
        line.takes(done());
        let next = line.takes(judged(None, "b"));
        assert!(
            matches!(next, Some(Do::Hold(Why::NoVerdict(_)))),
            "{next:?}"
        );
    }

    #[test]
    fn three_rounds_in_a_row_that_bring_nothing_new_hold_the_goal() {
        let mut line = under_way();
        // The folder moves each time, what the check prints does not.
        for (tree, holds) in [("b", false), ("c", false), ("d", true)] {
            line.takes(done());
            let next = line.takes(checked(How::Failed, "2 failed", tree));
            assert_eq!(
                next == Some(Do::Hold(Why::Still(3))),
                holds,
                "{tree}: {next:?}"
            );
        }
        // Back and forth between two states is no progress either.
        let mut line = under_way();
        for (output, tree, holds) in [
            ("1 failed", "b", false),
            ("2 failed", "a", false),
            ("1 failed", "b", false),
            ("2 failed", "a", true),
        ] {
            line.takes(done());
            let next = line.takes(checked(How::Failed, output, tree));
            assert_eq!(matches!(next, Some(Do::Hold(_))), holds, "{next:?}");
        }
    }

    #[test]
    fn the_rounds_end_and_the_owner_grants_as_many_again_after_a_look() {
        let mut line = under_way();
        for n in 1..=5 {
            line.takes(done());
            let next = line.takes(checked(
                How::Failed,
                &format!("test {} failed", ["a", "b", "c", "d", "e"][n - 1]),
                &format!("t{n}"),
            ));
            assert_eq!(next == Some(Do::Hold(Why::Rounds(5))), n == 5, "{next:?}");
        }
        assert_eq!(line.resume(), Do::Check);
        // What the owner did in between is no round.
        let next = line.takes(checked(How::Failed, "test e failed", "t5"));
        assert!(matches!(next, Some(Do::Round(_))), "{next:?}");
        assert_eq!((line.round(), line.most()), (6, 10));
    }

    #[test]
    fn a_check_that_cannot_run_holds_the_goal_before_anything_is_spent() {
        for how in [How::Broke, How::Refused] {
            let (mut line, _) = Line::begin(aim(Some("mak test")));
            let next = line.takes(checked(how, "mak: not found", "a"));
            assert_eq!(
                next,
                Some(Do::Hold(Why::NoCheck("mak: not found".into()))),
                "{how:?}"
            );
            assert_eq!(line.resume(), Do::Check);
            let next = line.takes(checked(How::Failed, "1 failed", "a"));
            assert!(matches!(next, Some(Do::Round(_))), "{next:?}");
        }
        // Later on it is the model's work that broke it.
        let mut line = under_way();
        line.takes(done());
        let next = line.takes(checked(How::Broke, "it had not ended", "b"));
        assert!(matches!(next, Some(Do::Round(_))), "{next:?}");
        line.takes(done());
        let next = line.takes(checked(How::Refused, "not permitted", "c"));
        assert!(matches!(next, Some(Do::Hold(Why::NoCheck(_)))), "{next:?}");
    }

    #[test]
    fn where_nobody_can_say_what_was_changed_the_critic_reads_too() {
        let mut line = under_way();
        line.takes(done());
        let Came::Checked(passed) = checked(How::Passed, "ok", "b") else {
            unreachable!()
        };
        let blind = Checked {
            blind: true,
            ..passed
        };
        let next = line.takes(Came::Checked(blind));
        assert!(matches!(next, Some(Do::Judge(_))), "{next:?}");
        let Some(Do::Reached(reached)) = line.takes(judged(Some(Verdict::Reached), "b")) else {
            panic!("reached")
        };
        assert!(reached.blind);
    }

    #[test]
    fn another_command_goes_on_where_the_goal_stood() {
        let mut line = under_way();
        line.takes(done());
        line.takes(checked(How::Refused, "not permitted", "b"));
        let other = Aim {
            rounds: 4,
            ..aim(Some("make check"))
        };
        assert_eq!(line.measured_by(other), Do::Check);
        assert_eq!((line.round(), line.most()), (1, 5));
        assert_eq!(line.aim().check.as_deref(), Some("make check"));
        // It was never seen to fail.
        let next = line.takes(checked(How::Passed, "ok", "b"));
        assert!(matches!(next, Some(Do::Judge(_))), "{next:?}");
    }

    #[test]
    fn a_question_waits_for_the_owner_and_their_turn_goes_on_with_a_look() {
        let mut line = under_way();
        let asks = "I am not sure.\nQUESTION: Which of the two databases?";
        let next = line.takes(Came::Rested(Turn::Answered(asks.into())));
        assert_eq!(next, Some(Do::Wait("Which of the two databases?".into())));
        assert_eq!(line.takes(done()), Some(Do::Check));
    }

    #[test]
    fn how_a_turn_ends_decides_whether_a_look_follows() {
        for (turn, next) in [
            (Turn::Cut, Do::Check),
            (Turn::Stopped, Do::Hold(Why::Owner)),
            (
                Turn::Failed("no network".into()),
                Do::Hold(Why::Failed("no network".into())),
            ),
            (Turn::Spent, Do::Check),
        ] {
            assert_eq!(
                under_way().takes(Came::Rested(turn.clone())),
                Some(next),
                "{turn:?}"
            );
        }
        let (mut line, _) = Line::begin(aim(None));
        assert_eq!(
            line.takes(Came::Rested(Turn::Spent)),
            Some(Do::Hold(Why::Spent))
        );
    }

    #[test]
    fn a_spent_budget_still_finds_the_goal_reached_but_nothing_that_costs_follows() {
        let spent = || {
            let mut line = under_way();
            line.takes(Came::Rested(Turn::Spent));
            line
        };
        let next = spent().takes(checked(How::Passed, "ok", "b"));
        assert!(matches!(next, Some(Do::Reached(_))), "{next:?}");
        let next = spent().takes(checked(How::Failed, "1 failed", "b"));
        assert_eq!(next, Some(Do::Hold(Why::Spent)));
        let next = spent().takes(Came::Checked(Checked {
            how: How::Passed,
            output: "ok".into(),
            tree: None,
            weaker: vec!["Makefile".into()],
            blind: false,
        }));
        assert_eq!(next, Some(Do::Hold(Why::Spent)));
    }

    #[test]
    fn what_comes_too_late_says_nothing() {
        let mut line = under_way();
        assert_eq!(line.takes(checked(How::Passed, "ok", "b")), None);
        line.takes(done());
        line.hold(Why::Owner);
        assert_eq!(line.takes(checked(How::Passed, "ok", "b")), None);
        assert!(line.is_held());
    }

    #[test]
    fn a_kept_goal_still_knows_that_its_check_shows_nothing_by_itself() {
        let (mut line, _) = Line::begin(aim(Some("make test")));
        line.takes(checked(How::Passed, "ok", "a"));
        let mut line = Line::kept(line.keeps(), line.round());
        line.resume();
        let next = line.takes(checked(How::Passed, "ok", "b"));
        assert!(matches!(next, Some(Do::Judge(_))), "{next:?}");
    }

    #[test]
    fn a_kept_goal_stands_still_until_the_owner_lets_it_go_on() {
        let mut line = Line::kept(aim(Some("make test")), 4);
        assert_eq!(line.at(), &At::Holds(Why::Closed));
        assert_eq!(line.takes(done()), None);
        assert_eq!(line.resume(), Do::Check);
        let next = line.takes(checked(How::Passed, "ok", "b"));
        assert!(matches!(next, Some(Do::Reached(_))), "{next:?}");
    }
}
