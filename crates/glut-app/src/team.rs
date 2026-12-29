//! The agents of one window beside each other (T36c, T83, #142): what they write to each other and to those of other
//! windows, the requests they owe each other an answer to, who works where another does, a lead and its helpers.
//!
//! Every surface that runs several sessions keeps one [`Team`] and hands it its sessions as [`Agent`]s — the terminal
//! UI its panes, the window those it shows and those that go on behind it. The rules live here once: whom a model may
//! start a turn at, what waits for the owner, which answer reaches whom. A surface only begins turns and shows words.

mod begin;
#[cfg(test)]
pub(crate) mod fake;
mod helpers;
mod purse;
mod send;
mod squads;
mod windows;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use glut::RunOutcome;
use glut::permissions::{Mode, printable};
use glut::team::{Note, NoteKind, Profile, State};
use tokio::sync::mpsc;

pub use begin::{Background, Place, Told, apart, parse_background, told};
pub use helpers::{Building, Helper, Leaves, Making, Queued, Take, Taken};
pub(crate) use purse::Pot;
pub use send::{Send, To, Unsent, parse_send};

use crate::beside;
use crate::budget::{Budget, Spent};
use crate::mail::{Delivered, Mail, Stands, Step, Why};
use crate::requests::{self, Back, Owed, Requests, Unanswered};
use crate::session::{self, Engine, Parts, Report};
use crate::sessions::{By, Letter, Link, Seat};
use crate::squad::Squad;
use crate::tell::{self, Beyond, MOST_BYTES, Mark, Sender, WAIT_FOR_ANSWER};
use crate::text::{self, Tone};
use crate::who;

/// How many messages models send each other without the owner's word before the next waits for it.
pub const MOST_CHAIN: u32 = 6;
/// How many messages one session's model may send to others.
pub const MOST_TELLS: u32 = 30;
/// Agents in the background have no limit (T36f), but one beyond this many is asked for once a window: each works, and
/// costs, on its own.
pub const BACKGROUND_ASKED: usize = 6;
/// The most notes the log keeps: the oldest go first.
const MOST_NOTES: usize = 200;
/// The most of a folder the others read of an agent.
const MOST_FOLDER: usize = 80;

/// One session of a window as the others beside it reach it.
pub trait Agent {
    /// Its session's own mark in this window, never given twice.
    fn id(&self) -> u64;
    /// Its number, the lowest free one when it opened.
    fn number(&self) -> u8;
    /// The name it is reached by, where it has one.
    fn name(&self) -> Option<&str>;
    /// An agent in the background: known by its name rather than its number.
    fn in_background(&self) -> bool;
    /// The owner looks at it right now.
    fn on_screen(&self) -> bool {
        !self.in_background()
    }
    /// How the owner knows it.
    fn shown(&self) -> String;
    /// The role it plays.
    fn role(&self) -> Option<&str>;
    /// It plays `role` from now on, its model told already: the surface shows it.
    fn plays(&mut self, role: Option<String>);
    fn parts(&self) -> &Arc<Parts>;
    fn engine(&self) -> &Engine;
    /// Its folder as the owner reads it.
    fn folder(&self) -> String;
    /// The project its session belongs to.
    fn project(&self) -> PathBuf;
    /// The branch its folder is on, and the working tree's top.
    fn place(&mut self) -> (Option<String>, Option<PathBuf>);
    fn mail(&self) -> &Mail;
    fn mail_mut(&mut self) -> &mut Mail;
    /// What it does as a message comes.
    fn stands(&self) -> Stands;
    /// A turn follows by itself: subagents beside its turns work, or what they answered waits (#135).
    fn goes_on(&self) -> bool {
        false
    }
    /// Its subagents beside its turns, where it has any (#135): what they changed in copies is taken from there.
    fn beside(&self) -> Option<&beside::Beside> {
        None
    }
    /// Its conversation's own mark: another one counts from nothing.
    fn session(&self) -> &str;
    /// Its limit (`/budget`), and what it spent of it itself.
    fn budget(&self) -> Option<Budget>;
    fn set_budget(&mut self, limit: Option<Budget>);
    fn used(&self) -> Spent;
    /// None does, though they work or answered: the session's budget is spent.
    fn out_of_budget(&self) -> bool {
        false
    }
    /// A question of its own waits for the owner.
    fn waits_for_owner(&self) -> bool;
    /// How many messages of the owner's wait in it.
    fn owners_waiting(&self) -> usize;
    /// The way its own reports go.
    fn reports(&self) -> mpsc::UnboundedSender<Report>;
    /// Begins a turn on `message`.
    fn begin(&mut self, message: String);
    /// Shows `message` as held, `why`, and keeps it so ([`Mail::hold`]).
    fn hold(&mut self, message: String, why: Why);
    /// Takes `text` as if the owner had written it there.
    fn deliver(&mut self, text: String) -> Delivered;
    /// Tells the owner something in its conversation.
    fn says(&mut self, said: String, tone: Tone);

    fn mode(&self) -> Mode {
        let gate = self.parts().tools.gate();
        gate.map_or(Mode::Default, |gate| gate.mode())
    }

    fn cwd(&self) -> &Path {
        &self.parts().config.cwd
    }

    /// How the models name it, always English: "pane 2", or its name in the background.
    fn label(&self) -> String {
        match self.name() {
            Some(name) if self.in_background() => name.to_owned(),
            _ => format!("pane {}", self.number()),
        }
    }

    /// What its model can do now.
    fn sender(&self) -> Sender {
        Sender::of(self.parts())
    }
}

/// The sessions of a window, in the order the owner knows them; the first is its main one.
pub type Agents<'a, 'b> = [&'a mut (dyn Agent + 'b)];

fn step(agent: &mut dyn Agent, step: Step) {
    match step {
        Step::Send(message) => agent.begin(message),
        Step::Hold { message, why } => agent.hold(message, why),
    }
}

/// A message of another agent's model for `agent`.
fn deliver_model(
    agent: &mut dyn Agent,
    message: String,
    may_start: bool,
    sender: Sender,
    why: Why,
) -> Result<Delivered, String> {
    let stands = agent.stands();
    let (delivered, next) = agent
        .mail_mut()
        .takes(message, may_start, sender, why, stands)?;
    if let Some(next) = next {
        step(agent, next);
    }
    Ok(delivered)
}

/// An answer owed to `agent`, or Glut's word that none comes.
fn deliver_answer(agent: &mut dyn Agent, message: String) {
    let (mine, stands) = (agent.sender(), agent.stands());
    if let Some(next) = agent.mail_mut().takes_answer(message, mine, stands) {
        step(agent, next);
    }
}

/// Whether more agents than [`BACKGROUND_ASKED`] may run in the background.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum More {
    /// The owner said yes to it.
    Yes,
    /// They can be asked for it.
    #[default]
    Asks,
    Never,
}

/// How a window's agents stand, as only its surface knows.
#[derive(Debug, Default)]
pub struct Standing<'a> {
    /// The window runs more than one agent at all.
    pub may_split: bool,
    /// The names of agents that are being built.
    pub coming: &'a [&'a str],
    /// Those in an arena: they reach no other and are reached by none.
    pub contained: &'a [u64],
    /// Those that lead no helpers besides: a loop's.
    pub leads_none: &'a [u64],
    /// More than [`BACKGROUND_ASKED`] agents in the background: the owner said yes to it, may still be asked — or the
    /// surface has no way to ask them.
    pub more: More,
    /// `tell` only points at `who` for the others, rather than naming them: where sessions come and go often, each
    /// would cost the provider's cache of all of them.
    pub brief: bool,
}

/// What the agents of a window share.
pub struct Team {
    /// Messages between models since the owner's last word in any session.
    pub chain: u32,
    pub requests: Requests,
    /// Helpers asked for and not started yet, one built at a time, and those there are.
    pub queue: std::collections::VecDeque<Queued>,
    pub helpers: Vec<Helper>,
    /// The teams the owner started (`/team`), how many there were, and the sessions of theirs that have to end.
    squads: Vec<Squad>,
    squads_made: u64,
    leaving: Vec<u64>,
    /// What passed between the agents, newest last.
    pub log: Arc<Vec<Note>>,
    /// The agents known at the last look, by id, and how they are named: who came and went.
    known: Vec<(String, String)>,
    /// Notes made beside the surface (a message that did not get to its window), taken in at the next look.
    late: (mpsc::UnboundedSender<Note>, mpsc::UnboundedReceiver<Note>),
    /// This window among the other Glut windows of the machine; `None` where it talks to none.
    pub link: Option<Arc<Link>>,
    /// Nothing from another window comes in (`/sessions off`).
    pub off: bool,
    /// Who asked to hear when a session's turn ends: the session's id and the asker's address.
    notify_back: Vec<(u64, String)>,
    /// The other windows' agents as last seen.
    seats: Vec<Seat>,
    /// The other windows known, once the first look is done.
    windows: Option<Vec<String>>,
    /// The kept window name last tried, so one another window holds is not tried again and again.
    tried: Option<String>,
    /// The first agent is the window's main one, which answers to the window's name alone.
    main: bool,
}

impl Team {
    /// A window's agents, `main`: the first of them answers to the window's name alone, rather than by its number.
    pub fn new(main: bool) -> Self {
        Team {
            main,
            chain: 0,
            requests: Requests::default(),
            queue: std::collections::VecDeque::new(),
            helpers: Vec::new(),
            squads: Vec::new(),
            squads_made: 0,
            leaving: Vec::new(),
            log: Arc::default(),
            known: Vec::new(),
            late: mpsc::unbounded_channel(),
            link: None,
            off: false,
            notify_back: Vec::new(),
            seats: Vec::new(),
            windows: None,
            tried: None,
        }
    }
}

/// The agent a word names, other than the one at `except`: its name, its number, or its role — a name wins over a
/// number and a number over a role; a role two of them play names neither.
pub fn resolve(agents: &Agents, word: &str, except: usize) -> Option<usize> {
    let others = || (0..agents.len()).filter(move |at| *at != except);
    if let Some(at) = others().find(|at| agents[*at].name() == Some(word)) {
        return Some(at);
    }
    if let Ok(number) = word.parse::<u8>() {
        return others().find(|at| agents[*at].number() == number);
    }
    let mut playing = others().filter(|at| agents[*at].role() == Some(word));
    let first = playing.next()?;
    playing.next().is_none().then_some(first)
}

/// The one other agent when there is exactly one, for a message that names none.
pub fn only_other(agents: &Agents, except: usize) -> Option<usize> {
    let mut others = (0..agents.len()).filter(|at| *at != except);
    let first = others.next()?;
    others.next().is_none().then_some(first)
}

fn at(agents: &Agents, id: u64) -> Option<usize> {
    agents.iter().position(|agent| agent.id() == id)
}

/// `path` as an overlap names it: from `cwd` on where it lies in it.
fn inside(path: &str, cwd: &Path) -> String {
    Path::new(path)
        .strip_prefix(cwd)
        .map_or_else(|_| path.to_owned(), glut::paths::text)
}

/// Whether an agent can take something now, as `who` says it.
fn busy_word(state: State) -> &'static str {
    match state {
        State::WaitsForOwner => "waits for its owner",
        State::Busy => "busy",
        State::Free => "free",
    }
}

fn state_of(agent: &dyn Agent) -> State {
    if agent.waits_for_owner() {
        State::WaitsForOwner
    } else if at_work(agent) {
        State::Busy
    } else {
        State::Free
    }
}

/// Whether an agent has work of its own under way: a turn, or a request its subagents still work for.
fn at_work(agent: &dyn Agent) -> bool {
    let stands = agent.stands();
    stands.works || stands.turn
}

/// One agent as `who` lists it: the line `tell` describes it by, its branch, busy or free, and its own line.
fn who_line(described: &str, branch: Option<&str>, state: State, doing: Option<&str>) -> String {
    let mut line = described.to_owned();
    if let Some(branch) = branch {
        line.push_str(&format!(", branch {branch}"));
    }
    line.push_str(", ");
    line.push_str(busy_word(state));
    if let Some(doing) = doing {
        line.push_str(", ");
        line.push_str(&who::quoted_doing(doing));
    }
    line
}

/// What `tell` says of an agent to the others: nothing that changes from turn to turn.
fn described(agent: &dyn Agent) -> String {
    let engine = agent.engine();
    let model = format!("{} ({})", engine.model_name(), engine.provider);
    let who = match agent.name() {
        Some(name) if agent.in_background() => {
            format!(
                "{name} (pane {}, an agent in the background)",
                agent.number()
            )
        }
        _ => format!("pane {}", agent.number()),
    };
    format!(
        "{who}: {}, {}, {} mode, in {}",
        agent.role().unwrap_or("all-rounder"),
        printable(&model),
        session::mode_label(agent.mode()),
        text::cut(&printable(&agent.folder()), MOST_FOLDER)
    )
}

/// A folder's last part, as the profiles name it.
fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Who judges the work of a guided team hears nothing from whoever built it but what Glut hands on.
const FROM_APART: &str = "you work in the owner's team: write to nobody. What you have to say belongs in your answer, \
                          which Glut hands on";
const TO_APART: &str =
    "that agent works in the owner's guided team: only Glut and the owner write to it";

/// The list `tell` points at where it does not name the others itself.
const SEE_WHO: &str = "call `who` for the others: it says how to reach each. Their numbers are for you alone — to \
                       the owner, name another by its role or what it works on";

impl Team {
    /// What the agents share, told to each: who the others are, what `who` says of them, whether an answer is still to
    /// come. The profiles of all of them come back, this window's first.
    pub fn sync(&mut self, agents: &mut Agents, standing: &Standing) -> Vec<Profile> {
        self.sync_windows(agents);
        let places: Vec<(Option<String>, Option<PathBuf>)> = agents
            .iter_mut()
            .map(|agent| agent.place())
            .map(|(branch, tree)| (branch.as_deref().map(printable), tree))
            .collect();
        let here: Vec<Profile> = agents
            .iter()
            .zip(&places)
            .map(|(agent, (branch, _))| Profile {
                address: agent.label(),
                window: None,
                you: false,
                role: agent.role().map(str::to_owned),
                model: agent.engine().model_name().to_owned(),
                mode: session::mode_label(agent.mode()).to_owned(),
                folder: folder_name(agent.cwd()),
                branch: branch.clone(),
                state: state_of(&**agent),
                doing: agent.parts().pane_link.doing(),
            })
            .collect();
        self.note_comings(agents);
        self.helpers
            .retain(|helper| agents.iter().any(|agent| agent.id() == helper.id));
        self.settle_requests(agents);
        self.settles_squads(agents);
        self.counts_squads(agents);
        self.tell_overlaps(agents, &places);
        let described: Vec<String> = agents.iter().map(|agent| described(&**agent)).collect();
        for (at, agent) in agents.iter().enumerate() {
            let id = agent.id();
            let link = &agent.parts().pane_link;
            // An arena's member reaches no other and sees none (T61).
            let contained = standing.contained.contains(&id);
            if contained {
                link.contain();
            }
            let others = || (0..here.len()).filter(|other| *other != at);
            let lines = match standing.brief {
                true if here.len() > 1 => vec![SEE_WHO.to_owned()],
                _ => others().map(|other| described[other].clone()).collect(),
            };
            link.set(agent.number(), lines);
            link.set_apart(self.is_apart(id));
            let team = others().map(|other| {
                let profile = &here[other];
                let (branch, doing) = (profile.branch.as_deref(), profile.doing.as_deref());
                who_line(&described[other], branch, profile.state, doing)
            });
            link.set_team_here(team.collect());
            // Only a session the owner started leads helpers: not a helper, not an arena's member.
            let leads = standing.may_split
                && !contained
                && !self.is_helper(id)
                && !standing.leads_none.contains(&id);
            link.set_lead(leads);
            link.set_awaits(self.requests.awaits(id) || self.asked_first(id));
        }
        here.into_iter().chain(self.elsewhere()).collect()
    }

    /// Whether session `id` must stay although it rests: it leads a helper or waits for an answer, or it is a helper
    /// whose lead is there.
    pub fn needs(&self, id: u64) -> bool {
        self.requests.awaits(id)
            || self.queue.iter().any(|queued| queued.lead == id)
            || self.squad_of(id).is_some()
            || self
                .helpers
                .iter()
                .any(|helper| helper.id == id || helper.lead == id)
    }

    /// Whether a helper is still to come that answers session `id` with its first task.
    fn asked_first(&self, id: u64) -> bool {
        let mut queue = self.queue.iter();
        queue.any(|queued| queued.lead == id && queued.request.is_some())
    }

    /// The owner spoke: what the models wrote to each other counts anew.
    pub fn owner_spoke(&mut self) {
        self.chain = 0;
    }

    /// A report of the session `id`, before the session takes it: what asks for the other agents is done here and
    /// answered. `None`: nothing is left of it.
    ///
    /// A helper's work is not taken here — it reads and writes files —: [`Team::looks`] and [`Team::takes`] do.
    pub fn hears(
        &mut self,
        agents: &mut Agents,
        id: u64,
        report: Report,
        standing: &Standing,
    ) -> Option<Report> {
        match report {
            Report::Helpers { asked, reply } => {
                let _ = reply.send(self.ask_helpers(agents, id, asked, standing));
                None
            }
            Report::Tell {
                to,
                text,
                notify,
                answer,
                reply,
            } => {
                // A word none here answers to, but another window's name: the message goes there.
                let source = at(agents, id);
                let window = source.and_then(|source| {
                    to.as_deref()
                        .filter(|word| resolve(agents, word, source).is_none())
                        .filter(|word| self.reaches_window(word))
                });
                match (source, window) {
                    (Some(source), Some(address)) => {
                        let address = address.to_owned();
                        self.tell_window(agents, source, address, text, notify, answer, reply);
                    }
                    _ => {
                        let _ = reply.send(self.tell(agents, id, to, text, answer));
                    }
                }
                None
            }
            Report::Ask(request, reply) => self.squad_asked(agents, id, request, reply),
            Report::Squad(mark, did) => self.squad_did(agents, mark, *did),
            Report::Done(outcome, conversation) => {
                self.ended(agents, id, &outcome);
                Some(Report::Done(outcome, conversation))
            }
            Report::Refused { .. } => {
                if let Some(at) = at(agents, id) {
                    agents[at].mail_mut().gives_up(Unanswered::Refused);
                }
                Some(report)
            }
            Report::Beside(_, beside::Step::Ended { .. }) => {
                self.rests(agents, id);
                Some(report)
            }
            other => Some(other),
        }
    }

    /// The turn of session `id` ended: whoever asked to hear of it does, and the request it answered gets its last
    /// reply — before the session goes on to its next message, which may be another request. Not while subagents of its
    /// own still work: a turn follows with what they found, and its last reply is the answer.
    fn ended(&mut self, agents: &mut Agents, id: u64, outcome: &RunOutcome) {
        let Some(at) = at(agents, id) else {
            return;
        };
        if agents[at].goes_on() {
            return;
        }
        self.notify_done(agents, id);
        // Its reply was the word before theirs, and that is all there will be.
        if agents[at].out_of_budget() {
            agents[at].mail_mut().gives_up(Unanswered::Budget);
        }
        let token = agents[at].mail_mut().answered();
        let Some(owed) = token.and_then(|token| self.requests.take(token, id)) else {
            return;
        };
        if matches!(owed.back, Back::Squad { .. }) {
            return self.squad_answered(agents, &owed, outcome);
        }
        // Named as the asker reads it now: one closed since may have renumbered this one.
        let label = agents[at].label();
        let reply = outcome.answer.as_deref();
        let said = requests::answer_text(outcome.reason, reply, &label, MOST_BYTES);
        self.answer(agents, at, owed, &said);
    }

    /// A subagent of session `id` ended. Where no turn follows (the owner stopped them, or the budget is spent), whoever
    /// waited for that turn hears so.
    fn rests(&mut self, agents: &mut Agents, id: u64) {
        let Some(at) = at(agents, id) else {
            return;
        };
        if agents[at].stands().works || agents[at].goes_on() {
            return;
        }
        self.notify_done(agents, id);
        let why = match agents[at].out_of_budget() {
            true => Unanswered::Budget,
            false => Unanswered::Stopped,
        };
        agents[at].mail_mut().gives_up(why);
    }

    /// A `tell` of the model of session `id` to another agent of this window: delivered there at once, or held.
    fn tell(
        &mut self,
        agents: &mut Agents,
        id: u64,
        to: Option<String>,
        text: String,
        answer: bool,
    ) -> Result<String, String> {
        let source = at(agents, id).ok_or("this pane is closed")?;
        let from = agents[source].number();
        let target = match &to {
            Some(word) => resolve(agents, word, source)
                .ok_or_else(|| format!("there is no pane or agent {}", text::clean(word)))?,
            None => match only_other(agents, source) {
                Some(at) => at,
                None if agents.len() == 1 => return Err("there is no other pane".into()),
                None => return Err("name the pane or agent: there are several".into()),
            },
        };
        if self.is_apart(id) {
            return Err(FROM_APART.into());
        }
        if self.is_apart(agents[target].id()) {
            return Err(TO_APART.into());
        }
        self.counts(&mut *agents[source], "messages to other panes", answer)?;
        let label = agents[target].label();
        // A request is marked by its number, which the answering turn carries back.
        let request = answer.then(|| self.requests.number());
        let mark = request.map_or(Mark::Plain, Mark::Request);
        let message = tell::wrapped_marked(from, &text, mark);
        // A model may start a turn only in a session that can do no more than its own: no looser mode, no "always" it
        // lacks, and the same folder — one elsewhere (a worktree, the repository) writes where the sender cannot —
        // unless it only plans. Else, and past the chain, it waits for the owner's word there, its text shown.
        let sender = agents[source].sender();
        let same_folder = agents[target].cwd() == agents[source].cwd();
        let only_plans = agents[target].mode() == Mode::Plan;
        let theirs = agents[target].sender();
        let wider = beyond(&theirs, &sender, same_folder || only_plans);
        let often = self.chain > MOST_CHAIN;
        let may_start = wider.is_none() && !often;
        let why = wider.map_or(Why::Often, Why::Wider);
        let delivered = deliver_model(&mut *agents[target], message, may_start, sender, why)?;
        let said = match delivered {
            Delivered::Now => format!("delivered: {label} starts on it now"),
            Delivered::AfterTurn if request.is_some() => format!(
                "delivered: {label} is busy — yours is number {} in its line and starts once its turn ends",
                agents[target].mail().waiting()
            ),
            Delivered::AfterTurn => format!("delivered: {label} reads it after its current turn"),
            Delivered::WhenFree => format!("delivered: {label} reads it once it is free"),
            Delivered::OnEnter if wider.is_some() => format!(
                "held: {label} can do more than this pane (its mode, its rules or its folder), so it reads it once the \
                 owner says so there"
            ),
            Delivered::OnEnter if often => format!(
                "held: the panes have written to each other often without the owner — {label} reads it once the \
                 owner says so"
            ),
            Delivered::OnEnter => format!("held: {label} reads it once the owner goes on there"),
        };
        let kind = request.map_or(NoteKind::Message, NoteKind::Request);
        self.note(&agents[source].label(), &label, kind, &text);
        let Some(request) = request else {
            return Ok(said);
        };
        let back = Back::Pane { id, request };
        let shown = agents[target].shown();
        self.requests
            .owe(request, agents[target].id(), label, shown, back);
        Ok(sent_request(request, &said))
    }

    /// Counts a message of `source`'s model, `answer`: one that asks for an answer.
    fn counts(&mut self, source: &mut dyn Agent, what: &str, answer: bool) -> Result<(), String> {
        let mail = source.mail_mut();
        if mail.sent >= MOST_TELLS {
            return Err(format!(
                "this session has sent {MOST_TELLS} {what}: no more — tell the owner instead"
            ));
        }
        if answer {
            self.requests.room()?;
        }
        mail.sent += 1;
        self.chain += 1;
        Ok(())
    }

    /// The answer `text` of the agent at `at` to the request `owed`: to the asker here, or to its window. It may start
    /// a turn there whatever the asker's mode — the asker asked for it, as a subagent's result comes back to its
    /// parent, and the turn runs on the asker's own rights. It adds nothing to the chain of messages without the
    /// owner and is never held by it: each request is answered once, and the requests count.
    fn answer(&mut self, agents: &mut Agents, from: usize, owed: Owed, text: &str) {
        let by = agents[from].label();
        match owed.back {
            Back::Pane { id, request } => {
                let mark = Mark::Answer(request);
                let message = tell::wrapped_marked(agents[from].number(), text, mark);
                if let Some(asker) = at(agents, id) {
                    let to = agents[asker].label();
                    self.note(&by, &to, NoteKind::Answer(request), text);
                    deliver_answer(&mut *agents[asker], message);
                }
            }
            Back::Window { address, nonce } => {
                let letter = Letter {
                    text: text.to_owned(),
                    answers: Some(nonce),
                    ..self.letter(agents, from, By::Model)
                };
                self.note(&by, &address, NoteKind::Answer(0), text);
                self.send_answer(agents[0].reports(), address, letter);
            }
            // The line reads how the turn ended too ([`Team::squad_answered`]).
            Back::Squad { .. } => {}
        }
    }

    /// Glut's word to the asking session `asker` that its request `request` gets no answer: `why` — owed like an
    /// answer, so outside the chain too.
    fn notice_asker(&mut self, agents: &mut Agents, asker: u64, request: u32, why: &Silence) {
        let mark = Mark::Answer(request);
        let message = tell::wrapped_session_marked("glut", By::Notice, &why.model, mark);
        if let Some(at) = at(agents, asker) {
            let to = agents[at].label();
            self.note("glut", &to, NoteKind::Unanswered(request), &why.owner);
            deliver_answer(&mut *agents[at], message);
        }
    }

    /// Keeps a note in the log.
    fn note(&mut self, from: &str, to: &str, kind: NoteKind, text: &str) {
        self.keep(Note::now(from, to, kind, text));
    }

    fn keep(&mut self, note: Note) {
        let log = Arc::make_mut(&mut self.log);
        log.push(note);
        let excess = log.len().saturating_sub(MOST_NOTES);
        log.drain(..excess);
    }

    /// Who came and went since the last look: noted once each.
    fn note_comings(&mut self, agents: &Agents) {
        while let Ok(note) = self.late.1.try_recv() {
            self.keep(note);
        }
        let now: Vec<(String, String)> = agents
            .iter()
            .map(|agent| (agent.id().to_string(), agent.label()))
            .collect();
        let before = std::mem::replace(&mut self.known, now.clone());
        // The first look tells nobody's coming: they were there.
        if before.is_empty() {
            return;
        }
        let missing = |from: &[(String, String)], of: &[(String, String)]| -> Vec<String> {
            of.iter()
                .filter(|entry| !from.iter().any(|other| other.0 == entry.0))
                .map(|(_, name)| name.clone())
                .collect()
        };
        for name in missing(&before, &now) {
            self.note(&name, "", NoteKind::Arrived, "");
        }
        for name in missing(&now, &before) {
            self.note(&name, "", NoteKind::Left, "");
        }
    }

    /// The requests' books: one that never reached its window waits for nothing, a closed asker hears nothing more,
    /// and the asker of a request nobody will answer hears so — set aside, refused, behind a turn that did not
    /// finish, its session closed, an hour gone.
    fn settle_requests(&mut self, agents: &mut Agents) {
        self.requests.settle_failures();
        let open: Vec<u64> = agents.iter().map(|agent| agent.id()).collect();
        self.requests.forget_asker(&open);
        for owed in self.requests.closed(&open) {
            self.unanswered(agents, owed, "it was closed", tr!(silent_closed));
        }
        for (at, id) in open.iter().enumerate() {
            // The budget was lowered, or spent beside the turns, before one began on what its subagents brought.
            if agents[at].out_of_budget() && !agents[at].stands().works {
                agents[at].mail_mut().gives_up(Unanswered::Budget);
            }
            for (token, why) in agents[at].mail_mut().take_declined() {
                if let Some(owed) = self.requests.take(token, *id) {
                    self.unanswered(agents, owed, why.why(), why.shown());
                }
            }
        }
        let (old, stale) = self.requests.expired(Instant::now());
        for owed in old {
            let why = "no answer came within an hour";
            self.unanswered(agents, owed, why, tr!(silent_hour));
        }
        for (asker, request, address) in stale {
            let why = Silence {
                model: format!("{address} gave no answer within an hour: the request is closed"),
                owner: tr!(silent, name = address, why = tr!(silent_hour)),
            };
            self.notice_asker(agents, asker, request, &why);
        }
    }

    /// Glut's own answer to a request no turn will answer: `why` none will, and that as the owner reads it, `shown`.
    fn unanswered(&mut self, agents: &mut Agents, owed: Owed, why: &str, shown: &str) {
        if matches!(owed.back, Back::Squad { .. }) {
            return self.squad_unanswered(agents, &owed, shown);
        }
        let why = Silence {
            model: format!("{} will not answer: {why}", owed.label),
            owner: tr!(silent, name = owed.shown, why = shown),
        };
        match owed.back {
            Back::Pane { id, request } => self.notice_asker(agents, id, request, &why),
            Back::Window { address, nonce } => {
                let Some(link) = &self.link else {
                    return;
                };
                let letter = Letter {
                    from: link.name(),
                    text: why.model,
                    by: By::Notice,
                    chain: self.chain,
                    answers: Some(nonce),
                    ..Letter::default()
                };
                self.note("glut", &address, NoteKind::Unanswered(0), &why.owner);
                if let Some(first) = agents.first() {
                    self.send_answer(first.reports(), address, letter);
                }
            }
            Back::Squad { .. } => {}
        }
    }

    /// Overlaps between agents: one at work in the working tree and on the branch of another at work there (or that
    /// changed something lately), or one that just changed a file another changed lately, is told once — its model by
    /// a `[glut]` note before its next step, the owner in its conversation and the log.
    fn tell_overlaps(&mut self, agents: &mut Agents, places: &[(Option<String>, Option<PathBuf>)]) {
        // Told only to a model at work in a turn, which can reach the others (not plan mode, not an arena's member).
        let tellable = |agent: &dyn Agent| {
            agent.stands().turn && agent.mode() != Mode::Plan && agent.parts().pane_link.split()
        };
        if !agents
            .iter()
            .any(|agent| tellable(&**agent) || agent.mail().files.has_new())
        {
            return;
        }
        struct Other {
            id: Option<u64>,
            label: String,
            shown: String,
            tree: Option<String>,
            branch: Option<String>,
            busy: bool,
            changed: Vec<(String, Option<u64>)>,
        }
        let mut others: Vec<Other> = agents
            .iter()
            .zip(places)
            .map(|(agent, (branch, tree))| Other {
                id: Some(agent.id()),
                label: agent.label(),
                shown: agent.shown(),
                tree: tree.as_ref().map(|tree| tree.display().to_string()),
                branch: branch.as_deref().and_then(crate::sessions::branch_field),
                busy: at_work(&**agent),
                changed: agent
                    .mail()
                    .files
                    .lately()
                    .map(|(path, ago)| (path.display().to_string(), Some(ago.as_secs() / 60)))
                    .collect(),
            })
            .collect();
        others.extend(self.seats.iter().map(|seat| {
            Other {
                id: None,
                label: seat.address.clone(),
                shown: seat.address.clone(),
                tree: seat.tree.clone(),
                branch: seat.branch.clone(),
                busy: seat.works,
                changed: seat
                    .changed
                    .iter()
                    .map(|path| (path.clone(), None))
                    .collect(),
            }
        }));
        for at in 0..agents.len() {
            let agent = &mut *agents[at];
            let new = agent.mail_mut().files.take_new();
            if !tellable(agent) {
                continue;
            }
            let (id, cwd) = (agent.id(), agent.cwd().to_path_buf());
            let mine = &others[at];
            let mut told: Vec<(String, String)> = Vec::new();
            // Keyed by the session, not its name: one closed and another of its number is told anew.
            let key_of = |other: &Other| other.id.map_or(other.label.clone(), |id| id.to_string());
            // A guided team's members work one after the other, and Glut puts together what they do at once.
            let guided = self.squad_of(id).filter(|squad| squad.is_guided());
            let ours: Vec<u64> = guided.map_or(Vec::new(), |squad| squad.members().collect());
            let beside = || {
                others.iter().filter(|other| {
                    other.id != Some(id) && other.id.is_none_or(|other| !ours.contains(&other))
                })
            };
            // The same working tree and branch matters while this agent works: then it may write where the other does
            // — once one of the two changed a file there lately: two that only read are in nobody's way.
            if let (Some(tree), Some(branch)) = (&mine.tree, &mine.branch) {
                for other in beside() {
                    // Only one at work there, or one that changed something lately: one at rest changes nothing.
                    let at_work = other.busy || !other.changed.is_empty();
                    let writes = !mine.changed.is_empty() || !other.changed.is_empty();
                    let same =
                        other.tree.as_ref() == Some(tree) && other.branch.as_ref() == Some(branch);
                    let key = format!("tree {} {branch}", key_of(other));
                    if at_work && writes && same && agent.mail_mut().files.tells(key) {
                        told.push((
                            format!(
                                "{} also works in this working tree, on branch {branch}: what you change and what it \
                                 changes land in the same files. See with `who` what it works on, and agree with \
                                 `tell` before you change the same files.",
                                other.label
                            ),
                            tr!(overlap_tree, other = other.shown, branch = branch),
                        ));
                    }
                }
            }
            for path in new {
                let path = path.display().to_string();
                for other in beside() {
                    let Some((_, ago)) = other.changed.iter().find(|(changed, _)| *changed == path)
                    else {
                        continue;
                    };
                    let key = format!("file {} {path}", key_of(other));
                    if !agent.mail_mut().files.tells(key) {
                        continue;
                    }
                    let shown = inside(&path, &cwd);
                    let ago = ago.map_or(String::new(), |ago| format!(" {ago} min ago"));
                    told.push((
                        format!(
                            "{shown}, which you just changed, was changed by {} too{ago}: read its change before you \
                             build on yours, and tell it with `tell` if your work and its collide.",
                            other.label
                        ),
                        tr!(overlap_file, file = shown, other = other.shown),
                    ));
                }
            }
            for (model, owner) in told {
                agent.parts().glut_notes.send(model);
                let label = agent.label();
                self.note("glut", &label, NoteKind::Overlap, &owner);
                agent.says(owner, Tone::Heed);
            }
        }
    }
}

/// Why a request gets no answer: as its asker's model reads it, always English, and as the owner does.
struct Silence {
    model: String,
    owner: String,
}

/// What the session that can do what `theirs` says may do beyond a `sender`; `reaches`: it writes where the sender
/// does, or nowhere.
fn beyond(theirs: &Sender, sender: &Sender, reaches: bool) -> Option<Beyond> {
    let folder = (!reaches).then_some(Beyond::Folder);
    theirs.beyond(sender).or(folder)
}

/// What the asker's model reads of the request it sent, `said` what became of it.
fn sent_request(request: u32, said: &str) -> String {
    format!(
        "request r{request}, {said}. Its answer comes back to you as a message marked answers=\"r{request}\"; \
         {WAIT_FOR_ANSWER}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_lists_an_agent_by_its_facts_then_its_own_words() {
        assert_eq!(
            who_line(
                "pane 2: reviewer",
                Some("main"),
                State::Busy,
                Some("the \"footer\"")
            ),
            "pane 2: reviewer, branch main, busy, works on (its own words): \"the 'footer'\""
        );
        assert_eq!(
            who_line("pane 3: x", None, State::WaitsForOwner, None),
            "pane 3: x, waits for its owner"
        );
        assert_eq!(busy_word(State::Free), "free");
    }
}
