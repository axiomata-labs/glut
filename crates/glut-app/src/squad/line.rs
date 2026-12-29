//! The line a task takes through the owner's team (`/team`, guided): planned by the lead, looked at by the critic,
//! approved by the owner, tested before it is built, checked by Glut itself, reviewed, brought over. Glut leads from
//! station to station; a model fills a station and never decides which one comes next — but by its verdict, which only
//! the reviewer and the critic give, never whoever built.
//!
//! Nothing here runs, writes or asks: [`Line::takes`] says what came of the last step and gets told what to do next.

use glut::planning::{PlanPart, TeamPlan};

use super::words;
use crate::worktree::Left;

/// How often the work goes back to a builder before the owner decides.
pub const MOST_ROUNDS: u8 = 2;
/// How often a plan goes back to the lead on the critic's word before the owner sees it.
pub const MOST_PLANS: u8 = 2;
/// From this rating of the critic's on a plan or a piece of work goes on as it is.
pub const GOOD_ENOUGH: u8 = 75;

/// Who does something for the line; the builders are counted from 0, the first the one every round goes back to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    Lead,
    Builder(u8),
    Reviewer,
    Critic,
}

/// Where a task stands, as the owner sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Station {
    Plan,
    Tests,
    Build,
    Check,
    Review,
    Take,
}

impl Station {
    pub const ALL: [Station; 6] = [
        Station::Plan,
        Station::Tests,
        Station::Build,
        Station::Check,
        Station::Review,
        Station::Take,
    ];
}

/// One of Glut's checks as it ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub command: String,
    pub ok: bool,
    /// The end of what it printed.
    pub output: String,
}

/// The owner's word where the line stands still.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Word {
    /// One more round, or the same step once more.
    Again,
    /// Bring the work over as it is.
    Take,
    /// Leave it.
    Drop,
}

/// What came of a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Came {
    /// The lead's plan, its question for the owner held back meanwhile.
    Plan(Box<TeamPlan>),
    /// The owner's yes to the plan, or their no.
    Approved,
    SentBack,
    /// The team's copies hold the lead's folder as it is now — or why not.
    Ready(Result<(), String>),
    /// What a member said last, its turn done.
    Answer(Part, String),
    /// A member's turn ended without an answer, and why.
    Silent(Part, String),
    /// The files the reviewer wrote: from now on no builder changes them.
    Kept(Result<Vec<String>, String>),
    /// What the builders of this round made is part of the work, whose changed files these are — or what of it stood in
    /// the way.
    Joined(Result<Vec<String>, Clash>),
    /// The checks ran, or could not.
    Checked(Result<Vec<Checked>, String>),
    /// The files brought into the lead's folder, or why none were.
    Taken(Result<Vec<String>, String>),
    Owner(Word),
}

/// What Glut does next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Do {
    /// Give a member its turn.
    Ask(Part, String),
    /// The critic's word on the plan goes back to the lead: the owner has not seen it.
    Rework(String),
    /// The held question goes to the owner now, with what the critic said.
    Offer(Option<String>),
    /// Make the copies as [`Came::Ready`] says.
    Ready,
    /// Keep what the reviewer wrote, and give it to the first so many builders.
    Keep(u8),
    /// Make what the first so many builders changed part of the work.
    Join(u8),
    Check(Vec<String>),
    Take,
    /// The owner reads that the line stands still, and why.
    Stand(Stand),
    /// The task is through, or was dropped.
    End(Box<Report>),
}

/// Why the work goes back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Open {
    /// Glut ran the checks, and not all pass.
    Checks(Vec<Checked>),
    /// The reviewer or the critic found something: their words.
    Found(Part, String),
    /// The parts do not go together, and what stood in the way.
    Conflict(Clash),
    /// The reviewer gave no verdict, or the critic no rating, though asked twice: their words.
    NoVerdict(Part, String),
}

/// What the builders made does not go together: what did not become part of the work, by whose part it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Clash(pub Vec<(u8, Stuck)>);

/// What of a builder's part did not go in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stuck {
    /// Nothing of it did, and why.
    Whole(String),
    /// Its change of these files, where others had changed something too; all else of it did.
    Files(Vec<Left>),
}

impl Report {
    /// Who judged the work last, and their words: the critic's where it was asked.
    pub fn judged(&self) -> Option<(Part, &str)> {
        let judged = [
            (Part::Critic, &*self.weighed),
            (Part::Reviewer, &*self.reviewed),
        ];
        judged.into_iter().find(|(_, said)| !said.is_empty())
    }
}

impl Clash {
    /// Nothing of the first builder's own went in: it is nowhere but in its folder, which stands as it was left.
    pub fn is_the_firsts(&self) -> bool {
        self.0
            .iter()
            .any(|(at, stuck)| *at == 0 && matches!(stuck, Stuck::Whole(_)))
    }
}

/// Why the line waits for the owner's word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stand {
    /// The rounds are used up, and this is still open.
    Rounds(Open),
    /// A member's turn ended without an answer.
    Silent(Part, String),
    /// Something of Glut's own did not work.
    Failed(String),
}

/// What became of a task, for the owner.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// The files brought over; `None`: the owner dropped the work.
    pub files: Option<Vec<String>>,
    pub plan: TeamPlan,
    /// The files with the tests written before it was built.
    pub tests: Vec<String>,
    /// The files the work changes, as Glut put it together.
    pub changed: Vec<String>,
    /// Glut's last checks.
    pub checks: Vec<Checked>,
    /// How often the work went back.
    pub rounds: u8,
    /// The critic's last rating of the work.
    pub rating: Option<u8>,
    /// What the builder and the reviewer said last.
    pub built: String,
    pub reviewed: String,
    /// What the critic said last of the work.
    pub weighed: String,
    /// The owner brought it over although it had not passed.
    pub not_passed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    /// The lead plans; nothing is under way.
    Planning,
    /// The copy is made as the lead's folder is, for the critic to read the plan beside it.
    PlanReadying,
    /// The critic reads the plan.
    PlanWeighed,
    /// The owner reads it.
    Asked,
    Readying,
    /// The reviewer writes the tests.
    Testing,
    Keeping,
    /// These builders still work.
    Building(Vec<u8>),
    Joining,
    Checking,
    Reviewing,
    /// The critic looks at the work.
    Weighing,
    Taking,
    /// It waits for the owner's word; `again` is what one more try does.
    Standing(Box<Again>),
}

/// What the owner's [`Word::Again`] does.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Again {
    /// The step that failed once more: where the line stood, and what it did there.
    Step(Phase, Vec<Do>),
    /// One more round, with what is still open.
    Round(Open),
}

/// One team's line, from task to task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    phase: Phase,
    /// A critic sits in the team, and for which tasks.
    critic: Critic,
    plan: TeamPlan,
    /// How often this plan went back to the lead.
    plans: u8,
    round: u8,
    /// What a judge said without a verdict, for which it was asked once more.
    reminded: Option<String>,
    /// What builders say is wrong with a test, until whoever wrote it has read it.
    wrong: Vec<String>,
    /// What the line did last, for a step that is tried again, and what each member was asked last.
    last: Vec<Do>,
    asked: Vec<(Part, String)>,
    report: Report,
}

/// When the critic looks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Critic {
    /// At large tasks, as the plan says.
    #[default]
    Large,
    Always,
    Never,
}

impl Line {
    pub fn new(critic: Critic) -> Self {
        Line {
            phase: Phase::Planning,
            critic,
            plan: TeamPlan::default(),
            plans: 0,
            round: 0,
            reminded: None,
            wrong: Vec::new(),
            last: Vec::new(),
            asked: Vec::new(),
            report: Report::default(),
        }
    }

    /// The station the task is at.
    pub fn station(&self) -> Station {
        Self::station_of(&self.phase)
    }

    fn station_of(phase: &Phase) -> Station {
        match phase {
            Phase::Planning | Phase::PlanReadying | Phase::PlanWeighed | Phase::Asked => {
                Station::Plan
            }
            Phase::Readying | Phase::Testing | Phase::Keeping => Station::Tests,
            Phase::Building(_) | Phase::Joining => Station::Build,
            Phase::Checking => Station::Check,
            Phase::Reviewing | Phase::Weighing => Station::Review,
            Phase::Taking => Station::Take,
            Phase::Standing(again) => match &**again {
                Again::Step(phase, _) => Self::station_of(phase),
                Again::Round(_) => Station::Review,
            },
        }
    }

    /// Whether `station` is passed over: a small task has no tests written first.
    pub fn skips(&self, station: Station) -> bool {
        station == Station::Tests && self.station() > Station::Plan && !self.plan.large
    }

    /// The last plan the lead made.
    pub fn plan(&self) -> &TeamPlan {
        &self.plan
    }

    /// Which time the work is built: 0 the first.
    pub fn round(&self) -> u8 {
        self.round
    }

    /// A plan is approved and its work not over yet: no other is taken up meanwhile.
    pub fn is_under_way(&self) -> bool {
        !matches!(
            self.phase,
            Phase::Planning | Phase::PlanReadying | Phase::PlanWeighed | Phase::Asked
        )
    }

    /// The lead's question about its plan is held back, or waits for the owner.
    pub fn is_asking(&self) -> bool {
        matches!(
            self.phase,
            Phase::PlanReadying | Phase::PlanWeighed | Phase::Asked
        )
    }

    /// The owner reads the plan now.
    pub fn is_asked(&self) -> bool {
        self.phase == Phase::Asked
    }

    /// The owner's word is asked for.
    pub fn stands(&self) -> bool {
        matches!(self.phase, Phase::Standing(_))
    }

    /// Whether the owner's [`Word::Take`] brings anything over: they are asked, and something was built.
    pub fn may_take(&self) -> bool {
        self.stands() && (self.round > 0 || self.station() >= Station::Build)
    }

    /// Whether what builders made lies in the copy the others read it in.
    pub fn is_built(&self) -> bool {
        self.round > 0 || self.station() > Station::Build
    }

    /// The owner says `more` with their yes to the plan: whoever builds it reads that too.
    pub fn owner_adds(&mut self, more: &str) {
        if self.is_asked() && !more.trim().is_empty() {
            let plan = &mut self.plan.plan;
            plan.push_str("\n\nWhat the owner said with their yes:\n");
            plan.push_str(more.trim());
        }
    }

    /// Whether `part` has something to do now.
    pub fn is_on(&self, part: Part) -> bool {
        match (&self.phase, part) {
            (Phase::Planning, Part::Lead)
            | (Phase::PlanWeighed | Phase::Weighing, Part::Critic)
            | (Phase::Testing | Phase::Reviewing, Part::Reviewer) => true,
            (Phase::Building(left), Part::Builder(at)) => left.contains(&at),
            _ => false,
        }
    }

    /// Whether what `part` says still counts: it has something to do, or goes on while the line stands for another.
    pub fn awaits(&self, part: Part) -> bool {
        match (&self.phase, part) {
            (Phase::Standing(again), Part::Builder(at)) => {
                matches!(&**again, Again::Step(Phase::Building(left), _) if left.contains(&at))
            }
            _ => self.is_on(part),
        }
    }

    /// The critic looks at this task.
    fn weighs(&self) -> bool {
        match self.critic {
            Critic::Large => self.plan.large,
            Critic::Always => true,
            Critic::Never => false,
        }
    }

    /// The builders the plan takes: one, or one for each of its parts.
    fn builders(&self) -> u8 {
        u8::try_from(self.plan.parts.len()).unwrap_or(1).max(1)
    }

    /// The builders at work in this round: all of them at first, then the one it comes back to.
    fn hands(&self) -> u8 {
        match self.round {
            0 => self.builders(),
            _ => 1,
        }
    }

    /// What follows from `came`. Something that fits no step — a member answered late, the owner said a word where none
    /// was asked for — changes nothing.
    pub fn takes(&mut self, came: Came) -> Vec<Do> {
        let next = self.follows(came);
        // A line that stands tries again what came before it stood.
        if !next.is_empty() && !self.stands() {
            self.last.clone_from(&next);
        }
        // A reminder is none of its own: who is asked anew reads the whole question.
        let reminds =
            self.reminded.is_some() && matches!(self.phase, Phase::Reviewing | Phase::Weighing);
        for step in next.iter().filter(|_| !reminds) {
            if let Do::Ask(part, text) = step {
                self.asked.retain(|(asked, _)| asked != part);
                self.asked.push((*part, text.clone()));
            }
        }
        next
    }

    fn follows(&mut self, came: Came) -> Vec<Do> {
        let phase = self.phase.clone();
        match (phase, came) {
            (Phase::Planning, Came::Plan(plan)) => self.planned(*plan),
            (Phase::PlanReadying, Came::Ready(Ok(()))) => {
                let asks = words::weigh_plan(&self.plan);
                self.go(Phase::PlanWeighed, vec![Do::Ask(Part::Critic, asks)])
            }
            (Phase::PlanWeighed, Came::Answer(Part::Critic, said)) => self.plan_weighed(&said),
            // Without the critic's word the owner decides alone, and reads why it is missing.
            (Phase::PlanReadying, Came::Ready(Err(why)))
            | (Phase::PlanWeighed, Came::Silent(Part::Critic, why)) => self.offer(Some(why)),
            (Phase::Asked, Came::Approved) => {
                self.report = Report {
                    plan: self.plan.clone(),
                    ..Report::default()
                };
                self.round = 0;
                self.wrong.clear();
                self.go(Phase::Readying, vec![Do::Ready])
            }
            (Phase::PlanReadying | Phase::PlanWeighed | Phase::Asked, Came::SentBack) => {
                self.phase = Phase::Planning;
                self.plans = 0;
                Vec::new()
            }
            (Phase::Readying, Came::Ready(Ok(()))) if self.plan.large => {
                let tests = words::tests(&self.plan);
                self.go(Phase::Testing, vec![Do::Ask(Part::Reviewer, tests)])
            }
            (Phase::Readying, Came::Ready(Ok(()))) => self.build(),
            (Phase::Testing, Came::Answer(Part::Reviewer, _)) => {
                self.go(Phase::Keeping, vec![Do::Keep(self.hands())])
            }
            (Phase::Keeping, Came::Kept(Ok(files))) => {
                self.report.tests = files;
                // Written anew because one was wrong: the work stands there already.
                match self.round {
                    0 => self.build(),
                    _ => self.rework(words::tests_changed(&self.report.tests)),
                }
            }
            (Phase::Building(left), Came::Answer(Part::Builder(at), said)) => {
                self.built(left, at, said)
            }
            (Phase::Joining, Came::Joined(Ok(files))) => {
                self.report.changed = files;
                self.joined()
            }
            // The owner said to bring it over as it is: without what did not go in, or not, is theirs to say.
            (Phase::Joining, Came::Joined(Err(clash))) if self.report.not_passed => {
                self.asks_owner(Open::Conflict(clash))
            }
            (Phase::Joining, Came::Joined(Err(clash))) => self.back(Open::Conflict(clash)),
            (Phase::Checking, Came::Checked(Ok(checks))) => {
                self.report.checks.clone_from(&checks);
                match checks.iter().all(|check| check.ok) {
                    true => self.review(),
                    false => self.back(Open::Checks(checks)),
                }
            }
            (Phase::Reviewing, Came::Answer(Part::Reviewer, said)) => self.reviewed(&said),
            (Phase::Weighing, Came::Answer(Part::Critic, said)) => self.weighed(&said),
            (Phase::Taking, Came::Taken(Ok(files))) => {
                self.report.files = Some(files);
                self.end()
            }
            (Phase::Standing(again), Came::Owner(word)) => self.owner_said(*again, word),
            (Phase::Standing(again), came) => self.meanwhile(*again, came),
            (at, Came::Silent(part, why)) if self.is_on(part) => {
                self.stand(at, Stand::Silent(part, why))
            }
            (at @ Phase::Readying, Came::Ready(Err(why)))
            | (at @ Phase::Keeping, Came::Kept(Err(why)))
            | (at @ Phase::Checking, Came::Checked(Err(why)))
            | (at @ Phase::Taking, Came::Taken(Err(why))) => self.stand(at, Stand::Failed(why)),
            _ => Vec::new(),
        }
    }

    fn go(&mut self, phase: Phase, does: Vec<Do>) -> Vec<Do> {
        self.phase = phase;
        does
    }

    /// The line waits for the owner's word at `at`; one more try does what it did last.
    fn stand(&mut self, at: Phase, why: Stand) -> Vec<Do> {
        // Of several builders only the silent one is asked again: the others go on, or answered.
        let last = match &why {
            Stand::Silent(part, _) => self.asked_of(*part),
            _ => self.last.clone(),
        };
        let again = Box::new(Again::Step(at, last));
        self.go(Phase::Standing(again), vec![Do::Stand(why)])
    }

    /// What `part` was asked last, in full.
    pub fn asked(&self, part: Part) -> Option<&str> {
        let asked = self.asked.iter().find(|(asked, _)| *asked == part);
        asked.map(|(_, text)| text.as_str())
    }

    /// What `part` was asked last, to be asked once more.
    fn asked_of(&self, part: Part) -> Vec<Do> {
        let asked = self.asked(part).map(|text| Do::Ask(part, text.to_owned()));
        asked.into_iter().collect()
    }

    /// While the line stands for one builder the others go on: what they say counts.
    fn meanwhile(&mut self, again: Again, came: Came) -> Vec<Do> {
        let Again::Step(Phase::Building(mut left), mut does) = again else {
            return Vec::new();
        };
        match came {
            Came::Answer(Part::Builder(at), said) if left.contains(&at) => {
                left.retain(|builder| *builder != at);
                self.says_built(&said);
            }
            Came::Silent(part @ Part::Builder(at), _) if left.contains(&at) => {
                let asked = self.asked_of(part);
                does.extend(
                    asked
                        .into_iter()
                        .filter(|ask| !does.contains(ask))
                        .collect::<Vec<_>>(),
                );
            }
            _ => return Vec::new(),
        }
        self.phase = Phase::Standing(Box::new(Again::Step(Phase::Building(left), does)));
        Vec::new()
    }

    /// Keeps what a builder said last: of several, each one's.
    fn says_built(&mut self, said: &str) {
        let built = &mut self.report.built;
        if self.round > 0 {
            built.clear();
        } else if !built.is_empty() {
            built.push_str("\n\n");
        }
        built.push_str(said);
        self.wrong.extend(words::tests_wrong(said));
    }

    fn planned(&mut self, plan: TeamPlan) -> Vec<Do> {
        self.plan = plan;
        if !self.weighs() {
            return self.offer(None);
        }
        self.go(Phase::PlanReadying, vec![Do::Ready])
    }

    fn offer(&mut self, said: Option<String>) -> Vec<Do> {
        self.plans = 0;
        self.go(Phase::Asked, vec![Do::Offer(said)])
    }

    fn plan_weighed(&mut self, said: &str) -> Vec<Do> {
        let below = words::rating(said).is_some_and(|rating| rating < GOOD_ENOUGH);
        if !below || self.plans >= MOST_PLANS {
            return self.offer(Some(said.to_owned()));
        }
        self.plans += 1;
        self.go(Phase::Planning, vec![Do::Rework(said.to_owned())])
    }

    /// The first time it is built: each builder its part, or the one all of it.
    fn build(&mut self) -> Vec<Do> {
        let asks = |part: Option<&PlanPart>| words::build(&self.plan, part, &self.report.tests);
        let asks: Vec<Do> = match self.plan.parts.as_slice() {
            [] => vec![Do::Ask(Part::Builder(0), asks(None))],
            parts => (0u8..)
                .zip(parts)
                .map(|(at, part)| Do::Ask(Part::Builder(at), asks(Some(part))))
                .collect(),
        };
        let left = (0..self.builders()).collect();
        self.go(Phase::Building(left), asks)
    }

    /// Builder `at` is done; `left` were at work with it.
    fn built(&mut self, mut left: Vec<u8>, at: u8, said: String) -> Vec<Do> {
        let Some(place) = left.iter().position(|builder| *builder == at) else {
            return Vec::new();
        };
        left.remove(place);
        self.says_built(&said);
        if !left.is_empty() {
            self.phase = Phase::Building(left);
            return Vec::new();
        }
        self.join()
    }

    fn join(&mut self) -> Vec<Do> {
        self.go(Phase::Joining, vec![Do::Join(self.hands())])
    }

    /// The work of this round is put together.
    fn joined(&mut self) -> Vec<Do> {
        if !self.report.not_passed && self.round < MOST_ROUNDS && self.doubts_tests() {
            self.round += 1;
            return self.tests_again();
        }
        self.check()
    }

    /// A builder says that a test is wrong, and nobody has looked at it since.
    fn doubts_tests(&self) -> bool {
        !self.wrong.is_empty() && !self.report.tests.is_empty()
    }

    /// Whoever wrote the tests says whether one is wrong, never whoever has to pass them.
    fn tests_again(&mut self) -> Vec<Do> {
        let why = std::mem::take(&mut self.wrong).join("\n");
        let asks = words::tests_again(&why, &self.plan, &self.report.tests);
        self.go(Phase::Testing, vec![Do::Ask(Part::Reviewer, asks)])
    }

    fn check(&mut self) -> Vec<Do> {
        self.report.checks.clear();
        if self.report.not_passed {
            return self.take();
        }
        match self.plan.checks.is_empty() {
            true => self.review(),
            false => self.go(Phase::Checking, vec![Do::Check(self.plan.checks.clone())]),
        }
    }

    fn review(&mut self) -> Vec<Do> {
        self.reminded = None;
        let asks = words::review(&self.plan, &self.report);
        self.go(Phase::Reviewing, vec![Do::Ask(Part::Reviewer, asks)])
    }

    /// All a judge said, and whether it was asked for its verdict once more: that answer alone may leave out why.
    fn in_full(&mut self, said: &str) -> (String, bool) {
        match self.reminded.take() {
            Some(first) if first.trim() == said.trim() => (first, true),
            Some(first) => (format!("{first}\n\n{said}"), true),
            None => (said.to_owned(), false),
        }
    }

    fn reviewed(&mut self, said: &str) -> Vec<Do> {
        let (said, reminded) = self.in_full(said);
        let Some(passes) = words::verdict(&said) else {
            // Once more, then the owner decides.
            if reminded {
                return self.asks_owner(Open::NoVerdict(Part::Reviewer, said));
            }
            self.reminded = Some(said);
            return vec![Do::Ask(Part::Reviewer, words::ask_verdict())];
        };
        self.report.reviewed.clone_from(&said);
        // What the critic said was of the work before this.
        self.report.weighed.clear();
        self.report.rating = None;
        match passes {
            false => self.back(Open::Found(Part::Reviewer, said)),
            true if self.weighs() => {
                let asks = words::weigh_work(&self.plan, &self.report);
                self.go(Phase::Weighing, vec![Do::Ask(Part::Critic, asks)])
            }
            true => self.take(),
        }
    }

    fn weighed(&mut self, said: &str) -> Vec<Do> {
        let (said, reminded) = self.in_full(said);
        let Some(rating) = words::rating(&said) else {
            // As with the reviewer: words without a number let nothing through.
            if reminded {
                return self.asks_owner(Open::NoVerdict(Part::Critic, said));
            }
            self.reminded = Some(said);
            return vec![Do::Ask(Part::Critic, words::ask_rating())];
        };
        self.report.rating = Some(rating);
        self.report.weighed.clone_from(&said);
        match rating < GOOD_ENOUGH {
            true => self.back(Open::Found(Part::Critic, said)),
            false => self.take(),
        }
    }

    /// The work goes back to the first builder for `why`, or the owner decides.
    fn back(&mut self, why: Open) -> Vec<Do> {
        if self.round >= MOST_ROUNDS {
            return self.asks_owner(why);
        }
        self.round += 1;
        self.rework(words::open(&why))
    }

    fn asks_owner(&mut self, why: Open) -> Vec<Do> {
        let again = Box::new(Again::Round(why.clone()));
        self.go(Phase::Standing(again), vec![Do::Stand(Stand::Rounds(why))])
    }

    fn rework(&mut self, why: String) -> Vec<Do> {
        let asks = words::rework(&why, &self.plan, &self.report.tests);
        self.go(
            Phase::Building(vec![0]),
            vec![Do::Ask(Part::Builder(0), asks)],
        )
    }

    fn take(&mut self) -> Vec<Do> {
        self.go(Phase::Taking, vec![Do::Take])
    }

    fn owner_said(&mut self, again: Again, word: Word) -> Vec<Do> {
        // Only a reminder that is tried again still knows what it is about.
        if !matches!((&word, &again), (Word::Again, Again::Step(..))) {
            self.reminded = None;
        }
        // The owner's word to bring it over holds until it is there, whatever stands in the way.
        if !matches!(again, Again::Step(Phase::Taking, _)) {
            self.report.not_passed = false;
        }
        match (word, again) {
            (Word::Again, Again::Step(phase, does)) => self.go(phase, does),
            (Word::Again, Again::Round(why)) => {
                self.round += 1;
                match why {
                    // The checks cannot pass where the test is wrong.
                    Open::Checks(_) if self.doubts_tests() => self.tests_again(),
                    why => self.rework(words::open(&why)),
                }
            }
            // Before anything is built there is nothing to bring over.
            (Word::Take, _) if !self.may_take() => Vec::new(),
            (Word::Take, Again::Step(Phase::Taking, _)) => self.take(),
            (Word::Take, again) => {
                self.report.not_passed = true;
                match again {
                    // What was built since is no part of the work yet. What did not go in then stays out.
                    Again::Step(Phase::Building(_), _) => self.join(),
                    _ => self.take(),
                }
            }
            (Word::Drop, _) => {
                self.report.files = None;
                self.end()
            }
        }
    }

    fn end(&mut self) -> Vec<Do> {
        self.report.rounds = self.round;
        let report = Box::new(std::mem::take(&mut self.report));
        self.phase = Phase::Planning;
        self.plans = 0;
        vec![Do::End(report)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(large: bool, parts: usize) -> TeamPlan {
        let part = |at: usize| PlanPart {
            name: format!("part {at}"),
            task: "its files".into(),
        };
        TeamPlan {
            plan: "add /x".into(),
            accept: vec!["/x answers".into()],
            checks: vec!["cargo test".into()],
            parts: (0..parts).map(part).collect(),
            large,
        }
    }

    fn said(part: Part, text: &str) -> Came {
        Came::Answer(part, text.into())
    }

    fn checks(ok: bool) -> Came {
        Came::Checked(Ok(vec![Checked {
            command: "cargo test".into(),
            ok,
            output: "x failed".into(),
        }]))
    }

    /// The last builder of a round answers `text`, and what they made is part of the work.
    fn built(line: &mut Line, text: &str) -> Vec<Do> {
        let does = line.takes(said(BUILDER, text));
        assert!(matches!(does[..], [Do::Join(_)]), "{does:?}");
        line.takes(Came::Joined(Ok(vec!["src/x.rs".into()])))
    }

    /// Whom the line asks next; panics on anything else.
    fn asked(does: &[Do]) -> Vec<Part> {
        let asked = does.iter().map(|step| match step {
            Do::Ask(part, _) => *part,
            other => panic!("{other:?}"),
        });
        asked.collect()
    }

    /// What the line does with `plan`, the copy for its critic made.
    fn planned(line: &mut Line, plan: TeamPlan) -> Vec<Do> {
        let does = line.takes(Came::Plan(Box::new(plan)));
        match does[..] {
            [Do::Ready] => line.takes(Came::Ready(Ok(()))),
            _ => does,
        }
    }

    /// A line whose plan the owner said yes to, the copies made.
    fn approved(critic: Critic, plan: TeamPlan) -> (Line, Vec<Do>) {
        let mut line = Line::new(critic);
        let mut does = planned(&mut line, plan);
        if asked_critic(&does) {
            does = line.takes(said(Part::Critic, "good\nRATING: 90"));
        }
        assert!(matches!(does[..], [Do::Offer(_)]), "{does:?}");
        assert_eq!(line.takes(Came::Approved), [Do::Ready]);
        let does = line.takes(Came::Ready(Ok(())));
        (line, does)
    }

    fn asked_critic(does: &[Do]) -> bool {
        matches!(does, [Do::Ask(Part::Critic, _)])
    }

    const BUILDER: Part = Part::Builder(0);

    #[test]
    fn a_large_task_goes_through_every_station_and_nobody_skips_one() {
        let (mut line, does) = approved(Critic::Large, plan(true, 0));
        assert_eq!(asked(&does), [Part::Reviewer]);
        assert_eq!(line.station(), Station::Tests);
        // The builder has no say before it is its turn.
        assert!(line.takes(said(BUILDER, "done, VERDICT: pass")).is_empty());
        assert_eq!(line.takes(said(Part::Reviewer, "wrote it")), [Do::Keep(1)]);
        let does = line.takes(Came::Kept(Ok(vec!["tests/x.rs".into()])));
        assert_eq!(asked(&does), [BUILDER]);
        let does = built(&mut line, "built\nVERDICT: pass");
        assert_eq!(does, [Do::Check(vec!["cargo test".into()])]);
        let does = line.takes(checks(true));
        // What changed the reviewer reads from Glut, not from the builder alone.
        assert!(matches!(&does[..], [Do::Ask(Part::Reviewer, asks)] if asks.contains("src/x.rs")));
        let does = line.takes(said(Part::Reviewer, "fine\nVERDICT: pass"));
        assert_eq!(asked(&does), [Part::Critic]);
        assert_eq!(line.takes(said(Part::Critic, "RATING: 80")), [Do::Take]);
        assert_eq!(line.station(), Station::Take);
        let does = line.takes(Came::Taken(Ok(vec!["src/x.rs".into()])));
        let [Do::End(report)] = &does[..] else {
            panic!("{does:?}")
        };
        assert_eq!(report.files.as_deref(), Some(&["src/x.rs".to_owned()][..]));
        assert_eq!(report.tests, ["tests/x.rs"]);
        assert_eq!((report.rounds, report.rating), (0, Some(80)));
        assert!(!report.not_passed && !line.is_under_way());
    }

    #[test]
    fn a_small_task_takes_the_short_way() {
        let (mut line, does) = approved(Critic::Large, plan(false, 0));
        assert_eq!(asked(&does), [BUILDER], "no tests first, no critic");
        assert!(line.skips(Station::Tests));
        built(&mut line, "built");
        line.takes(checks(true));
        assert_eq!(
            line.takes(said(Part::Reviewer, "VERDICT: pass")),
            [Do::Take]
        );
    }

    #[test]
    fn a_critic_sends_a_plan_back_twice_at_most_then_the_owner_decides() {
        let mut line = Line::new(Critic::Large);
        let poor = || said(Part::Critic, "misses the point\nRATING: 40");
        for _ in 0..MOST_PLANS {
            assert!(asked_critic(&planned(&mut line, plan(true, 0))));
            assert!(line.is_asking());
            assert!(matches!(line.takes(poor())[..], [Do::Rework(_)]));
        }
        planned(&mut line, plan(true, 0));
        let does = line.takes(poor());
        assert!(matches!(&does[..], [Do::Offer(Some(said))] if said.contains("40")));
        // A plan the owner sends back begins anew.
        assert!(line.takes(Came::SentBack).is_empty() && !line.is_asking());
        planned(&mut line, plan(true, 0));
        assert!(matches!(line.takes(poor())[..], [Do::Rework(_)]));
        // Without the critic the owner is asked all the same.
        planned(&mut line, plan(true, 0));
        let silent = Came::Silent(Part::Critic, "it was stopped".into());
        assert!(matches!(line.takes(silent)[..], [Do::Offer(Some(_))]));
        line.takes(Came::SentBack);
        assert_eq!(line.takes(Came::Plan(Box::new(plan(true, 2)))), [Do::Ready]);
        assert!(line.is_asking());
        let does = line.takes(Came::Ready(Err("no room".into())));
        assert_eq!(does, [Do::Offer(Some("no room".into()))]);
    }

    #[test]
    fn the_critic_sits_where_the_owner_said() {
        for (critic, large, sits) in [
            (Critic::Large, true, true),
            (Critic::Large, false, false),
            (Critic::Always, false, true),
            (Critic::Never, true, false),
        ] {
            let does = planned(&mut Line::new(critic), plan(large, 0));
            assert_eq!(asked_critic(&does), sits, "{critic:?}, large: {large}");
        }
    }

    #[test]
    fn work_goes_back_twice_whoever_finds_the_fault_and_then_the_owner_decides() {
        let (mut line, _) = approved(Critic::Always, plan(false, 0));
        built(&mut line, "built");
        // Round one: Glut's checks.
        let does = line.takes(checks(false));
        assert!(matches!(&does[..], [Do::Ask(BUILDER, why)] if why.contains("x failed")));
        built(&mut line, "fixed");
        line.takes(checks(true));
        // Round two: the reviewer's.
        let does = line.takes(said(Part::Reviewer, "it leaks\nVERDICT: rework"));
        assert!(matches!(&does[..], [Do::Ask(BUILDER, why)] if why.contains("it leaks")));
        assert_eq!(line.round(), 2);
        built(&mut line, "fixed");
        line.takes(checks(true));
        line.takes(said(Part::Reviewer, "VERDICT: pass"));
        let does = line.takes(said(Part::Critic, "ugly\nRATING: 30"));
        assert!(matches!(
            &does[..],
            [Do::Stand(Stand::Rounds(Open::Found(Part::Critic, why)))] if why.contains("ugly")
        ));
        assert!(line.stands());
        // One more round is one, and stands again.
        assert_eq!(asked(&line.takes(Came::Owner(Word::Again))), [BUILDER]);
        built(&mut line, "fixed");
        assert!(matches!(line.takes(checks(false))[..], [Do::Stand(_)]));
        assert_eq!(line.takes(Came::Owner(Word::Take)), [Do::Take]);
        let does = line.takes(Came::Taken(Ok(Vec::new())));
        assert!(matches!(&does[..], [Do::End(report)] if report.not_passed && report.rounds == 3));
    }

    #[test]
    fn a_wrong_test_goes_to_whoever_wrote_it_not_to_the_builder() {
        let (mut line, _) = approved(Critic::Never, plan(true, 2));
        assert_eq!(line.takes(said(Part::Reviewer, "wrote")), [Do::Keep(2)]);
        let kept = || Came::Kept(Ok(vec!["tests/x.rs".into()]));
        line.takes(kept());
        // Whichever builder says it, and whoever answers last.
        let second = said(Part::Builder(1), "stuck\nTESTS: it asks for port 80");
        assert!(line.takes(second).is_empty());
        let does = built(&mut line, "done");
        assert!(matches!(&does[..], [Do::Ask(Part::Reviewer, why)] if why.contains("port 80")));
        assert_eq!(line.round(), 1, "it counts as a round");
        assert_eq!(line.takes(said(Part::Reviewer, "right")), [Do::Keep(1)]);
        assert_eq!(asked(&line.takes(kept())), [BUILDER]);
        // Said once it is looked at once; the rounds used up, the owner's word sends it there.
        assert!(matches!(built(&mut line, "done")[..], [Do::Check(_)]));
        line.takes(checks(false));
        assert!(matches!(
            built(&mut line, "no way\nTESTS: port 80 still")[..],
            [Do::Check(_)]
        ));
        assert!(matches!(line.takes(checks(false))[..], [Do::Stand(_)]));
        let does = line.takes(Came::Owner(Word::Again));
        assert!(matches!(&does[..], [Do::Ask(Part::Reviewer, why)] if why.contains("still")));
        // There is work by now, though the tests are at hand: it can be brought over.
        line.takes(Came::Silent(Part::Reviewer, "it was stopped".into()));
        assert!(line.station() == Station::Tests && line.may_take());
        assert_eq!(line.takes(Came::Owner(Word::Take)), [Do::Take]);
    }

    #[test]
    fn parts_are_built_side_by_side_joined_and_a_conflict_is_a_round() {
        let (mut line, does) = approved(Critic::Never, plan(false, 2));
        assert_eq!(asked(&does), [BUILDER, Part::Builder(1)]);
        assert!(line.is_on(Part::Builder(1)));
        assert!(line.takes(said(Part::Builder(1), "b done")).is_empty());
        assert!(!line.is_on(Part::Builder(1)) && line.is_on(BUILDER));
        assert!(line.takes(said(Part::Builder(1), "again")).is_empty());
        assert_eq!(line.takes(said(BUILDER, "a done")), [Do::Join(2)]);
        let clash = Clash(vec![(1, Stuck::Whole("src/a.rs".into()))]);
        let does = line.takes(Came::Joined(Err(clash)));
        assert!(matches!(&does[..], [Do::Ask(BUILDER, why)] if why.contains("src/a.rs")));
        // From then on there is one builder.
        assert_eq!(line.takes(said(BUILDER, "done")), [Do::Join(1)]);
        let does = line.takes(Came::Joined(Ok(Vec::new())));
        assert!(matches!(does[..], [Do::Check(_)]));
        // Checks that could not run are nobody's fault: the owner is told, and they run once more.
        let does = line.takes(Came::Checked(Err("no room".into())));
        assert!(matches!(does[..], [Do::Stand(Stand::Failed(_))]));
        let does = line.takes(Came::Owner(Word::Again));
        assert!(matches!(does[..], [Do::Check(_)]));
    }

    #[test]
    fn a_member_without_an_answer_and_a_failed_step_wait_for_the_owner_and_are_tried_again() {
        let (mut line, _) = approved(Critic::Never, plan(false, 2));
        let silent = Came::Silent(Part::Builder(1), "it spent its budget".into());
        assert!(matches!(
            line.takes(silent)[..],
            [Do::Stand(Stand::Silent(Part::Builder(1), _))]
        ));
        // What nobody asked for changes nothing.
        assert!(line.takes(checks(true)).is_empty() && line.stands());
        // The other still works, and its answer counts until the owner has brought over what there is.
        assert!(line.awaits(BUILDER) && !line.is_on(BUILDER) && !line.awaits(Part::Reviewer));
        let mut taken = line.clone();
        taken.takes(Came::Owner(Word::Take));
        assert!(!taken.awaits(BUILDER) && !taken.awaits(Part::Builder(1)));
        let does = line.takes(Came::Owner(Word::Again));
        assert_eq!(asked(&does), [Part::Builder(1)], "the other one goes on");
        let silent = |at| Came::Silent(Part::Builder(at), "it was stopped".into());
        line.takes(silent(1));
        // What the others say while it stands is not lost, nor who else fell silent.
        assert!(line.takes(silent(0)).is_empty() && line.stands());
        let does = line.takes(Came::Owner(Word::Again));
        assert_eq!(asked(&does), [Part::Builder(1), BUILDER]);
        line.takes(silent(1));
        assert!(line.takes(said(BUILDER, "a")).is_empty() && line.stands());
        assert_eq!(
            asked(&line.takes(Came::Owner(Word::Again))),
            [Part::Builder(1)]
        );
        line.takes(said(Part::Builder(1), "b"));
        line.takes(Came::Joined(Ok(Vec::new())));
        line.takes(checks(true));
        line.takes(said(Part::Reviewer, "VERDICT: pass"));
        let does = line.takes(Came::Taken(Err("you changed src/a.rs meanwhile".into())));
        assert!(matches!(does[..], [Do::Stand(Stand::Failed(_))]));
        // It had passed, and has, whatever stood in the way of bringing it over.
        assert_eq!(line.takes(Came::Owner(Word::Take)), [Do::Take]);
        assert!(!line.report.not_passed);
        line.takes(Came::Taken(Err("still".into())));
        let does = line.takes(Came::Owner(Word::Drop));
        assert!(matches!(&does[..], [Do::End(report)] if report.files.is_none()));
        assert!(!line.is_under_way());
    }

    #[test]
    fn work_brought_over_on_the_owners_word_alone_is_joined_first_and_said_so() {
        let (mut line, _) = approved(Critic::Never, plan(false, 2));
        line.takes(said(Part::Builder(1), "b"));
        line.takes(Came::Silent(BUILDER, "it was stopped".into()));
        assert_eq!(line.takes(Came::Owner(Word::Take)), [Do::Join(2)]);
        let clash = || Came::Joined(Err(Clash(vec![(1, Stuck::Whole("src/a.rs".into()))])));
        let conflict = |does: &[Do]| matches!(does, [Do::Stand(Stand::Rounds(Open::Conflict(_)))]);
        assert!(conflict(&line.takes(clash())));
        // Once more is a round on what stood in the way.
        let does = line.takes(Came::Owner(Word::Again));
        assert!(matches!(&does[..], [Do::Ask(BUILDER, why)] if why.contains("src/a.rs")));
        line.takes(Came::Silent(BUILDER, "it was stopped".into()));
        assert_eq!(line.takes(Came::Owner(Word::Take)), [Do::Join(1)]);
        assert!(conflict(&line.takes(clash())));
        // Said again with that known, it comes over without what did not go in.
        assert_eq!(line.takes(Came::Owner(Word::Take)), [Do::Take]);
        line.takes(Came::Taken(Err("your folder changed".into())));
        assert_eq!(line.takes(Came::Owner(Word::Again)), [Do::Take]);
        let does = line.takes(Came::Taken(Ok(Vec::new())));
        assert!(matches!(&does[..], [Do::End(report)] if report.not_passed));
    }

    #[test]
    fn nothing_is_brought_over_before_it_is_built() {
        let mut line = Line::new(Critic::Never);
        line.takes(Came::Plan(Box::new(plan(true, 0))));
        line.takes(Came::Approved);
        let does = line.takes(Came::Ready(Err("no room".into())));
        assert!(matches!(does[..], [Do::Stand(Stand::Failed(_))]));
        assert!(!line.may_take());
        assert!(line.takes(Came::Owner(Word::Take)).is_empty() && line.stands());
        assert_eq!(line.takes(Came::Owner(Word::Again)), [Do::Ready]);
    }

    #[test]
    fn a_reviewer_without_a_verdict_is_asked_once_more_then_the_owner_decides() {
        let (mut line, _) = approved(Critic::Never, plan(false, 0));
        built(&mut line, "built");
        line.takes(checks(true));
        let whole = line.asked(Part::Reviewer).unwrap().to_owned();
        assert_eq!(
            asked(&line.takes(said(Part::Reviewer, "looks good"))),
            [Part::Reviewer]
        );
        // Who comes in its place, or is asked again later, reads all of it.
        assert_eq!(line.asked(Part::Reviewer), Some(whole.as_str()));
        let mut short = line.clone();
        let does = line.takes(said(Part::Reviewer, "looks good"));
        assert!(
            matches!(
                does[..],
                [Do::Stand(Stand::Rounds(Open::NoVerdict(Part::Reviewer, _)))]
            ),
            "{does:?}"
        );
        // One that then gives nothing but its verdict has said why before, also where the owner had to ask again.
        short.takes(Came::Silent(Part::Reviewer, "no network".into()));
        assert_eq!(
            asked(&short.takes(Came::Owner(Word::Again))),
            [Part::Reviewer]
        );
        let does = short.takes(said(Part::Reviewer, "VERDICT: rework"));
        let [Do::Ask(Part::Builder(0), why)] = &does[..] else {
            panic!("{does:?}");
        };
        assert!(why.contains("looks good"), "{why}");
    }

    #[test]
    fn work_the_critic_did_not_get_to_waits_for_the_owner() {
        let (mut line, _) = approved(Critic::Always, plan(false, 0));
        built(&mut line, "built");
        line.takes(checks(true));
        let does = line.takes(said(Part::Reviewer, "VERDICT: pass"));
        assert!(asked_critic(&does));
        let does = line.takes(Came::Silent(Part::Critic, "you stopped it".into()));
        assert!(matches!(
            does[..],
            [Do::Stand(Stand::Silent(Part::Critic, _))]
        ));
        assert!(asked_critic(&line.takes(Came::Owner(Word::Again))));
        // Its words without a number let nothing through: it is asked once more, then the owner.
        let whole = line.asked(Part::Critic).unwrap().to_owned();
        let doubts = || said(Part::Critic, "it drops the check of who asks");
        assert!(asked_critic(&line.takes(doubts())));
        assert_eq!(line.asked(Part::Critic), Some(whole.as_str()));
        let does = line.takes(doubts());
        assert!(
            matches!(
                does[..],
                [Do::Stand(Stand::Rounds(Open::NoVerdict(Part::Critic, _)))]
            ),
            "{does:?}"
        );
        assert_eq!(line.takes(Came::Owner(Word::Take)), [Do::Take]);
    }

    #[test]
    fn what_the_owner_says_with_their_yes_stands_in_the_plan_everybody_reads() {
        let mut line = Line::new(Critic::Never);
        line.owner_adds("too early");
        planned(&mut line, plan(false, 0));
        line.owner_adds("  but in French\n");
        line.takes(Came::Approved);
        line.owner_adds("too late");
        let does = line.takes(Came::Ready(Ok(())));
        let [Do::Ask(BUILDER, asks)] = &does[..] else {
            panic!("{does:?}")
        };
        assert!(asks.contains("but in French") && !asks.contains("too "));
    }
}
