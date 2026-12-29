//! A goal a session works towards by itself (`/goal`): round after round, until something other than the model that
//! builds says that it is reached — a command Glut runs, or the critic.
//!
//! A session keeps its goal as a [`Pursuit`]. The surface hands it every report ([`hears`]) and lets it take its next
//! step whenever the session may rest ([`steps`]); what follows from what is the [`line`]'s, what Glut does beside the
//! surface the [`jobs`]'. A round is no word of the owner's: it comes wrapped as Glut's ([`crate::tell`]), and loosens
//! nothing that waits for theirs.

mod card;
mod guides;
pub mod jobs;
pub mod line;
mod prints;
mod said;
#[cfg(test)]
mod tests;
mod weaker;
mod words;

use std::path::PathBuf;

use glut::model::Role;
use glut::permissions::Mode;
use glut::{Prices, RunOutcome, Usage};
use serde::{Deserialize, Serialize};

pub use card::{ASKER, Proposal};
use jobs::{Did, Job, Judges};
use line::{Aim, At, Came, Do, Line, Turn, Why};

use self::guides::Guides;
use crate::btw::Asked;
use crate::budget::{Budget, Spent};
use crate::prefs::Prefs;
use crate::said::Said;
use crate::session::Report;
use crate::spoken::{self, Spoken};
use crate::squad::Runs;
use crate::team::Agent;
use crate::tell;
use crate::text::Tone;

/// A goal as its session keeps it: opened again, it stands still until the owner lets it go on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Kept {
    pub aim: Aim,
    /// How many rounds it had.
    pub round: u32,
    /// Where the folder is kept as it was before the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// The files its check goes by, as they were then.
    #[serde(default, skip_serializing_if = "Guides::is_empty")]
    pub guides: Guides,
    /// The limit the owner gave it, which the session had none of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<Budget>,
    /// What the session had spent as it began.
    #[serde(default)]
    pub before: Spent,
}

/// A session a goal can be set in: what it needs of one beside what the other agents do.
pub trait Seat: Agent {
    fn goal(&self) -> Option<&Pursuit>;
    fn goal_mut(&mut self) -> &mut Option<Pursuit>;
    /// Nothing works in it and nothing waits in it: no message, no question, no subagent's answer.
    fn rests(&self) -> bool;
    /// Glut looks at its work from now on, or no longer: what the owner writes meanwhile waits.
    fn looks(&mut self, on: bool);
    /// What it lends a question asked aside.
    fn lends(&self) -> Asked;
    /// A call beside its turns counts in what it cost.
    fn pays(&mut self, usage: Usage, prices: Option<Prices>);
    /// Keeps the goal with the session, or none.
    fn keeps(&mut self, goal: Option<Kept>);
}

/// Something the owner should hear of wherever they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tiding {
    /// The goal is reached; else it stands still, or waits for their answer.
    pub reached: bool,
    pub said: String,
}

/// How far a goal is.
#[derive(Debug)]
enum Stage {
    /// A check is looked for, or its card is before the owner; with the way the goal has come already where the one it
    /// had could not run.
    Asked(Option<Box<Line>>),
    /// The owner said yes; it begins once the session rests.
    Agreed(Aim),
    /// The folder is being kept as it is.
    Keeps(Aim),
    On(Box<Line>),
}

/// The goal of a session.
#[derive(Debug)]
pub struct Pursuit {
    /// Tells its reports from those of one before.
    mark: u64,
    /// The owner's words.
    text: String,
    stage: Stage,
    /// The next step, once the session rests.
    due: Option<Do>,
    /// How the last turn ended, until it was looked at.
    last: Option<Turn>,
    /// Its turn sent the same calls again and again.
    repeated: bool,
    job: Option<Job>,
    run: Option<String>,
    guides: Guides,
    limit: Option<Budget>,
    /// The model the critic runs on, where the owner chose one for their team.
    critic: Option<Runs>,
    /// What the session had spent as it began.
    before: Spent,
}

impl Pursuit {
    fn new(text: String, critic: Option<Runs>, before: Spent) -> Self {
        Pursuit {
            mark: crate::btw::number(),
            text,
            stage: Stage::Asked(None),
            due: None,
            last: None,
            repeated: false,
            job: None,
            run: None,
            guides: Guides::default(),
            limit: None,
            critic,
            before,
        }
    }

    /// The goal `kept` with a session that is opened again.
    pub fn opened(kept: Kept, home: &std::path::Path) -> Self {
        Pursuit {
            stage: Stage::On(Box::new(Line::kept(kept.aim.clone(), kept.round))),
            run: kept.run,
            guides: kept.guides,
            limit: kept.limit,
            ..Self::new(kept.aim.text, critics_model(home), kept.before)
        }
    }

    /// What to say of a goal that stands still, as it comes back with its session.
    pub fn stands_still(&self) -> String {
        let why = match self.line().map(Line::at) {
            Some(At::Holds(why)) => why,
            _ => &Why::Owner,
        };
        let measured = self.line().map(said::measured).unwrap_or_default();
        let text = crate::text::clean(&self.text);
        format!("{text}\n\n{measured}\n\n{}", said::held(why))
    }

    /// The goal as its session keeps it; `None` before the owner said yes to it.
    pub fn kept(&self) -> Option<Kept> {
        let (aim, round) = match &self.stage {
            Stage::On(line) | Stage::Asked(Some(line)) => (line.keeps(), line.round()),
            Stage::Agreed(aim) | Stage::Keeps(aim) => (aim.clone(), 0),
            Stage::Asked(None) => return None,
        };
        Some(Kept {
            aim,
            round,
            run: self.run.clone(),
            guides: self.guides.clone(),
            limit: self.limit,
            before: self.before,
        })
    }

    pub fn line(&self) -> Option<&Line> {
        match &self.stage {
            Stage::On(line) => Some(line),
            _ => None,
        }
    }

    /// A turn that ends is not the end of the work: Glut looks at it next.
    pub fn follows(&self) -> bool {
        match &self.stage {
            Stage::Asked(_) => false,
            Stage::Agreed(_) | Stage::Keeps(_) => true,
            Stage::On(line) => !line.is_held(),
        }
    }

    /// It goes on by itself, with no word of the owner's.
    pub fn goes_on(&self) -> bool {
        let waits = self
            .line()
            .is_some_and(|line| matches!(line.at(), At::Waits(_)));
        self.follows() && !waits
    }

    /// Stands still from now on by the owner's word, and what to say of it; `None` where it does already, or has not
    /// begun.
    pub fn pauses(&mut self) -> Option<String> {
        self.is_agreed_to();
        let Stage::On(line) = &mut self.stage else {
            return None;
        };
        if line.is_held() {
            return None;
        }
        line.hold(Why::Owner);
        (self.job, self.due, self.last) = (None, None, None);
        Some(said::held(&Why::Owner))
    }
}

impl Pursuit {
    /// One the owner said yes to and nothing was done for yet has a way too, to stand still on. [`resume`] begins it.
    fn is_agreed_to(&mut self) {
        if let Stage::Agreed(aim) | Stage::Keeps(aim) = &self.stage {
            self.stage = Stage::On(Box::new(Line::kept(aim.clone(), 0)));
            if let Stage::On(line) = &mut self.stage {
                line.goes();
            }
        }
    }

    /// Whether its card is before the owner, or what stands on it is looked for.
    pub fn asks(&self) -> bool {
        matches!(self.stage, Stage::Asked(_))
    }

    /// The limit it brought its session.
    pub fn limit(&self) -> Option<Budget> {
        self.limit
    }
}

/// The model the owner chose for their team's critic, if they chose one: it judges here too.
fn critics_model(home: &std::path::Path) -> Option<Runs> {
    Prefs::load(home).team?.critic_on
}

/// Why no goal can be set in `seat`.
fn refused(seat: &dyn Seat) -> Option<&'static str> {
    let parts = seat.parts();
    if parts.pane_link.is_contained() {
        return Some(tr!(goal_in_arena));
    }
    if parts.loop_link.on() {
        return Some(tr!(goal_in_loop));
    }
    if parts.pane_link.team_plan().is_some() || parts.pane_link.is_apart() {
        return Some(tr!(goal_in_team));
    }
    (seat.mode() == Mode::Plan).then_some(tr!(goal_in_plan))
}

/// What follows `/goal`: nothing shows how it stands, `pause`, `resume` and `stop` are said to it, anything else is a
/// new one. Inside a runtime.
///
/// # Errors
///
/// What stands in the way.
pub fn command(seat: &mut dyn Seat, rest: &str) -> Said {
    match rest.trim() {
        "" => Ok(match seat.goal() {
            Some(goal) => said::stands(goal, seat),
            None => tr!(goal_none).to_owned(),
        }),
        "stop" => stop(seat),
        "pause" => pause(seat),
        "resume" => resume(seat),
        text => begin(seat, text),
    }
}

fn begin(seat: &mut dyn Seat, text: &str) -> Said {
    if seat.goal().is_some() {
        return Err(tr!(goal_there).to_owned());
    }
    if let Some(why) = refused(seat) {
        return Err(why.to_owned());
    }
    // What asks for a command costs already.
    if spent(seat) {
        return Err(tr!(goal_spent_still).to_owned());
    }
    let parts = seat.parts().clone();
    let (text, _) = crate::session::masked(parts.config.masks.as_ref(), text);
    let mut goal = Pursuit::new(text, critics_model(&parts.home), seat.used());
    goal.proposes(seat, None);
    *seat.goal_mut() = Some(goal);
    Ok(tr!(goal_proposing).to_owned())
}

/// Whether the limit of `seat` is used up.
fn spent(seat: &dyn Seat) -> bool {
    seat.budget().is_some_and(|limit| {
        let purse = seat.parts().pane_link.purse();
        seat.engine().past(limit, seat.used(), purse.as_ref())
    })
}

/// The owner lets a goal that stands still go on.
fn resume(seat: &mut dyn Seat) -> Said {
    if let Some(why) = refused(seat) {
        return Err(why.to_owned());
    }
    if seat.goal().is_none() {
        return Err(tr!(goal_none).to_owned());
    }
    if spent(seat) {
        return Err(tr!(goal_spent_still).to_owned());
    }
    let parts = seat.parts().clone();
    let failed = seat.goal().and_then(Pursuit::cannot_run);
    if let Some(failed) = failed
        && let Some(mut goal) = seat.goal_mut().take()
    {
        // The same command again would only fail again.
        goal.proposes(seat, Some(failed));
        *seat.goal_mut() = Some(goal);
        return Ok(tr!(goal_proposing).to_owned());
    }
    let Some(goal) = seat.goal_mut() else {
        return Err(tr!(goal_none).to_owned());
    };
    match &mut goal.stage {
        Stage::On(line) if line.is_held() => {
            // Opened again, the session does not know any more what the owner allowed with the goal.
            allows(&parts, line.aim());
            goal.last = None;
            if line.round() == 0 && goal.run.is_none() {
                // Nothing was done for it yet, not even to keep the folder as it is.
                goal.stage = Stage::Agreed(line.keeps());
                goal.due = None;
            } else {
                goal.due = Some(line.resume());
            }
        }
        _ => return Err(tr!(goal_goes_on_already).to_owned()),
    }
    Ok(tr!(goal_resumed).to_owned())
}

fn stop(seat: &mut dyn Seat) -> Said {
    let Some(goal) = seat.goal_mut().take() else {
        return Err(tr!(goal_none).to_owned());
    };
    let began = match &goal.stage {
        Stage::On(line) | Stage::Asked(Some(line)) => line.round() > 0,
        _ => false,
    };
    leaves(seat, goal);
    if began {
        let notes = &seat.parts().glut_notes;
        notes.send(words::over(false));
    }
    Ok(tr!(goal_stopped).to_owned())
}

/// `goal` is over in `seat`, however it ended: what it did there ends, and the limit it brought goes with it.
fn leaves(seat: &mut dyn Seat, goal: Pursuit) {
    // The card, and what is asked for it, is no work the session waits for.
    if goal.job.is_some() && !matches!(goal.stage, Stage::Asked(_)) {
        seat.looks(false);
    }
    if goal.limit.is_some() && seat.budget() == goal.limit {
        seat.set_budget(None);
    }
    seat.keeps(None);
}

/// The command the owner said yes to runs unasked from now on, for the model as well.
fn allows(parts: &crate::session::Parts, aim: &Aim) {
    if let (Some(gate), Some(check)) = (parts.tools.gate(), &aim.check) {
        gate.allow_exactly(check);
    }
}

/// The goal stands still from now on by the owner's word, `⎋` while Glut looks at the work among it. One that has not
/// begun has nothing to go on with: it ends.
fn pause(seat: &mut dyn Seat) -> Said {
    let Some(goal) = seat.goal_mut() else {
        return Err(tr!(goal_none).to_owned());
    };
    // Another command is asked for, for a goal that stands still: it does so on.
    if goal.stands_on() {
        let kept = goal.kept();
        seat.keeps(kept);
        return Ok(said::held(&Why::Owner));
    }
    if goal.asks() {
        return stop(seat);
    }
    let looked = goal.job.is_some();
    let Some(said) = goal.pauses() else {
        return Err(tr!(goal_holds_already).to_owned());
    };
    let kept = goal.kept();
    if looked {
        seat.looks(false);
    }
    seat.keeps(kept);
    Ok(said)
}

fn does(seat: &mut dyn Seat, mark: u64, work: impl Future<Output = Did> + Send + 'static) {
    let job = Job::of(mark, seat.reports(), work);
    if let Some(goal) = seat.goal_mut() {
        goal.job = Some(job);
    }
}

/// What a session's goal reads off its reports before the surface has them: how its turns end. What comes back is the
/// surface's to take.
pub fn hears(seat: &mut dyn Seat, report: Report) -> (Option<Report>, Option<Tiding>) {
    match report {
        Report::Goal(mark, did) => (None, came(seat, mark, *did)),
        report => {
            if let Some(goal) = seat.goal_mut() {
                goal.hears(&report);
            }
            (Some(report), None)
        }
    }
}

impl Pursuit {
    fn hears(&mut self, report: &Report) {
        match report {
            Report::Event(glut::Event::Error { message }) => {
                self.repeated = message.starts_with(glut::planning::REPEATED_END);
            }
            Report::Done(outcome, conversation) => {
                let RunOutcome { reason, answer, .. } = outcome;
                let repeated = std::mem::take(&mut self.repeated);
                let turn = jobs::turn_of(*reason, answer.clone(), repeated);
                let waits = self.line().map(Line::at);
                let waits = matches!(waits, Some(At::Waits(_)));
                let more = answer.as_deref().and_then(words::question);
                if waits && more.is_none() && !is_answered(conversation) {
                    // What a subagent or another agent brought is no answer of the owner's.
                    if matches!(turn, Turn::Answered(_) | Turn::Cut) {
                        return;
                    }
                }
                self.ended(turn);
            }
            Report::Refused { reason, .. } => self.ended(Turn::Failed(reason.clone())),
            _ => {}
        }
    }

    /// A turn ended so. Stopped or failed, the goal stands still at once: what is written there next, or comes back to
    /// it, begins a turn of its own, whose end must not pass for this one's.
    fn ended(&mut self, turn: Turn) {
        let why = match &turn {
            Turn::Stopped => Why::Owner,
            Turn::Failed(why) => Why::Failed(why.clone()),
            _ => {
                self.last = Some(turn);
                return;
            }
        };
        self.last = None;
        if turn == Turn::Stopped {
            // Also where the turn was one of theirs, and the goal would have begun after it.
            self.is_agreed_to();
        }
        if let Stage::On(line) = &mut self.stage
            && !line.is_held()
        {
            // Said once the session rests.
            self.due = Some(line.hold(why));
        }
    }

    /// The command of a goal that stands still because it could not run, and what came of it.
    fn cannot_run(&self) -> Option<(String, String)> {
        let line = self.line()?;
        let At::Holds(Why::NoCheck(said)) = line.at() else {
            return None;
        };
        Some((line.aim().check.clone()?, said.clone()))
    }

    /// A card for another command goes away without an answer, and what was built stands: the goal does too, still.
    /// `false`: there is no such card.
    fn stands_on(&mut self) -> bool {
        match std::mem::replace(&mut self.stage, Stage::Asked(None)) {
            Stage::Asked(Some(line)) if line.round() > 0 => {
                (self.stage, self.job) = (Stage::On(line), None);
                true
            }
            stage => {
                self.stage = stage;
                false
            }
        }
    }

    /// Has the session's model name a command that shows the goal, for a card; `failed`: one that could not run.
    fn proposes(&mut self, seat: &mut dyn Seat, failed: Option<(String, String)>) {
        let stage = std::mem::replace(&mut self.stage, Stage::Asked(None));
        if let Stage::On(line) = stage {
            self.stage = Stage::Asked(Some(line));
        }
        (self.due, self.last) = (None, None);
        let cwd: PathBuf = seat.parts().config.cwd.clone();
        let looks = jobs::propose(seat.lends(), self.text.clone(), cwd, failed);
        self.job = Some(Job::of(self.mark, seat.reports(), looks));
    }
}

/// Whether the owner wrote anything in `conversation` since its model asked them something.
fn is_answered(conversation: &[glut::Message]) -> bool {
    for message in conversation.iter().rev() {
        let said = message.content.as_deref().unwrap_or_default();
        match message.role {
            Role::User if matches!(spoken::of(said), Spoken::Owner(_)) => return true,
            Role::Assistant if words::question(said).is_some() => return false,
            _ => {}
        }
    }
    // The question is gone from it with a summary: nothing says that it still stands.
    true
}

/// What Glut did for the goal `mark` of `seat` came to its end.
fn came(seat: &mut dyn Seat, mark: u64, did: Did) -> Option<Tiding> {
    // What it cost counts, also where the goal is gone.
    if let Did::Proposed(_, usage, prices) = &did {
        seat.pays(*usage, *prices);
    }
    let mut goal = seat.goal_mut().take()?;
    if goal.mark != mark {
        *seat.goal_mut() = Some(goal);
        return None;
    }
    goal.job = None;
    match did {
        Did::Proposed(proposal, ..) => {
            let before = match &goal.stage {
                Stage::Asked(line) => line.as_deref(),
                _ => None,
            };
            let on = goal.critic.as_ref();
            let asked = card::of(&goal.text, proposal.as_ref(), before, seat, on);
            *seat.goal_mut() = Some(goal);
            let (reply, answer) = tokio::sync::oneshot::channel();
            let _ = seat.reports().send(Report::Form(asked, reply));
            does(seat, mark, async move {
                Did::Answered(answer.await.unwrap_or(glut::mcp::elicit::Reply::Cancel))
            });
        }
        Did::Answered(reply) => match card::read(&goal.text, &reply, seat.used()) {
            Some((aim, limit)) => {
                allows(seat.parts(), &aim);
                if let Some(limit) = limit {
                    seat.set_budget(Some(limit));
                    goal.limit = Some(limit);
                }
                goal.stage = match goal.stage {
                    Stage::Asked(Some(mut line)) => {
                        goal.due = Some(line.measured_by(aim));
                        Stage::On(line)
                    }
                    _ => Stage::Agreed(aim),
                };
                seat.keeps(goal.kept());
                *seat.goal_mut() = Some(goal);
            }
            None if goal.stands_on() => {
                *seat.goal_mut() = Some(goal);
                seat.says(tr!(goal_held).to_owned(), Tone::Heed);
            }
            None => {
                leaves(seat, goal);
                seat.says(tr!(goal_not_set).to_owned(), Tone::Quiet);
            }
        },
        Did::Kept(run, guides) => {
            seat.looks(false);
            (goal.run, goal.guides) = (run, guides);
            if let Stage::Keeps(aim) = &goal.stage {
                let (line, first) = Line::begin(aim.clone());
                (goal.stage, goal.due) = (Stage::On(Box::new(line)), Some(first));
            }
            *seat.goal_mut() = Some(goal);
        }
        Did::Came(came) => {
            seat.looks(false);
            goal.looked(came, seat.rests());
            *seat.goal_mut() = Some(goal);
        }
        Did::Broke(why) => {
            seat.looks(false);
            goal.stands_on();
            match &mut goal.stage {
                Stage::On(line) => goal.due = Some(line.hold(Why::Failed(why))),
                // Nothing began: the goal is as good as not set.
                _ => {
                    leaves(seat, goal);
                    seat.says(why, Tone::Fault);
                    return None;
                }
            }
            *seat.goal_mut() = Some(goal);
        }
    }
    steps(seat)
}

impl Pursuit {
    /// A look at the work ended; `rests`: nothing came in between.
    fn looked(&mut self, came: Came, rests: bool) {
        let Stage::On(line) = &mut self.stage else {
            return;
        };
        if rests {
            self.due = line.takes(came);
        } else {
            // The owner wrote meanwhile: their turn comes first, and what stands there then is looked at.
            line.forget_look();
        }
    }
}

/// The goal of `seat` takes its next step where the session rests. Called whenever that may be so. Inside a runtime.
pub fn steps(seat: &mut dyn Seat) -> Option<Tiding> {
    if seat.goal().is_none() || !seat.rests() {
        return None;
    }
    let mut goal = seat.goal_mut().take()?;
    let mark = goal.mark;
    // The owner thinks it over, or gave the session something else to do.
    // Nothing begins there; what Glut has to tell, it tells.
    let begins = matches!(
        goal.due,
        None | Some(Do::Check | Do::Judge(_) | Do::Round(_))
    );
    if refused(seat).is_some()
        && begins
        && goal.job.is_none()
        && let Stage::On(line) = &mut goal.stage
        && !line.is_held()
    {
        goal.due = Some(line.hold(Why::Owner));
    }
    let next = match &mut goal.stage {
        // The card is open, or something of Glut's is under way.
        _ if goal.job.is_some() => None,
        Stage::Asked(_) | Stage::Keeps(_) => None,
        Stage::Agreed(aim) => {
            goal.stage = Stage::Keeps(aim.clone());
            goal.last = None;
            *seat.goal_mut() = Some(goal);
            seat.looks(true);
            let parts = seat.parts().clone();
            does(seat, mark, jobs::keep(parts));
            return None;
        }
        Stage::On(line) => goal.due.take().or_else(|| {
            let turn = goal.last.take();
            // Nothing works and no turn ended: a look was given up for a message that never became one.
            let turn = turn.or_else(|| (*line.at() == At::Works).then_some(Turn::Cut));
            line.takes(Came::Rested(turn?))
        }),
    };
    let Some(next) = next else {
        *seat.goal_mut() = Some(goal);
        return None;
    };
    goal.last = None;
    if let Do::Hold(why @ Why::NoCheck(_)) = &next
        && goal.line().is_some_and(|line| line.round() == 0)
        && !spent(seat)
    {
        // Nothing is built yet, and the card was before the owner a moment ago: another one stands there right away.
        let said = format!("{}\n\n{}", said::because(why), tr!(goal_proposing));
        seat.says(said, Tone::Heed);
        let failed = goal.cannot_run();
        goal.proposes(seat, failed);
        seat.keeps(goal.kept());
        *seat.goal_mut() = Some(goal);
        return None;
    }
    let over = matches!(next, Do::Reached(_));
    let tiding = goal.does(seat, next);
    if over {
        leaves(seat, goal);
    } else {
        seat.keeps(goal.kept());
        *seat.goal_mut() = Some(goal);
    }
    tiding
}

impl Pursuit {
    /// Does `next`, and says what the owner should hear of it wherever they are.
    fn does(&mut self, seat: &mut dyn Seat, next: Do) -> Option<Tiding> {
        let Stage::On(line) = &mut self.stage else {
            return None;
        };
        let parts = seat.parts().clone();
        let stops = |said| {
            Some(Tiding {
                reached: false,
                said,
            })
        };
        match next {
            Do::Check => {
                let check = line.aim().check.clone().unwrap_or_default();
                let work = jobs::check(parts, check, self.run.clone(), self.guides.clone());
                self.looks(seat, work)
            }
            Do::Judge(asks) => {
                let judges = Judges {
                    parts,
                    engine: seat.engine().clone(),
                    on: self.critic.clone(),
                    run: self.run.clone(),
                    asks,
                    budget: seat.budget(),
                    spent: seat.used(),
                };
                self.looks(seat, judges.run())
            }
            Do::Round(text) => {
                seat.begin(tell::of_the_goal(&text, line.round(), line.most()));
                // A turn that did not begin would be waited for forever.
                if !seat.rests() {
                    return None;
                }
                let why = Why::Failed(tr!(loop_no_turn).to_owned());
                let said = said::held(&why);
                line.hold(why);
                seat.says(said.clone(), Tone::Fault);
                stops(said)
            }
            Do::Wait(question) => {
                let said = tr!(goal_asks, question = crate::text::clean(&question));
                seat.says(said.clone(), Tone::Heed);
                stops(said)
            }
            Do::Hold(why) => {
                let said = said::held(&why);
                seat.says(said.clone(), Tone::Heed);
                // Their own word needs no telling.
                if why == Why::Owner {
                    return None;
                }
                stops(said)
            }
            Do::Reached(reached) => {
                parts.glut_notes.send(words::over(true));
                let said = said::reached(&reached, self.run.as_deref(), self.before, seat);
                seat.says(said, Tone::Fine);
                Some(Tiding {
                    reached: true,
                    said: said::reached_short(&reached),
                })
            }
        }
    }

    fn looks(
        &mut self,
        seat: &mut dyn Seat,
        work: impl Future<Output = Did> + Send + 'static,
    ) -> Option<Tiding> {
        seat.looks(true);
        self.job = Some(Job::of(self.mark, seat.reports(), work));
        None
    }
}

/// The line that says how the goal of `seat` stands, for the place above the input; `None` without one.
pub fn shown(goal: Option<&Pursuit>) -> Option<String> {
    goal.map(said::line)
}
