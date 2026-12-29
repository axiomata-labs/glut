//! A running session of the window, apart from its drawing: the session's reports taken one by one, the owner's
//! message turned into a turn, the session kept on disk in order, and its end when the window goes — as `glut acp`
//! and the terminal keep theirs (`crates/glut-tui/src/acp/mod.rs`, `app.rs`).

pub mod aside;
mod goal;
mod limits;
mod onward;
mod rewind;
pub mod round;
pub mod seat;
mod subagents;

use aside::Aside;
use limits::Limits;
pub use limits::Stopped;
use rewind::Following;
pub use rewind::{Again, Back, Undo};
use seat::Seat;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glut::config::Prices;
use glut::images::Image;
use glut::mcp::elicit;
use glut::permissions::{Answer, AskRequest};
use glut::{Ahead, Cancel, Effort, Event, FinishReason, Message, RunOutcome, Usage};
use glut_app::ask::{self, Renamed};
use glut_app::beside::{Beside, CLOSING};
use glut_app::budget::{Budget, Spent};
use glut_app::held::{By, Held};
use glut_app::host::Signal;
use glut_app::ide::{Link, Outcome, Word};
use glut_app::looping::Loop;
use glut_app::meter::Meter;
use glut_app::paid::SubPrices;
use glut_app::plan::{self, Plan};
use glut_app::prefs::Prefs;
use glut_app::session::{self, Before, Engine, Parts, Report};
use glut_app::spoken::{self, Spoken};
use glut_app::text::Tone;
use glut_app::watch::Watch;
use glut_app::worktree::Tree;
use glut_app::{calls, forms, prefs, said, shell, store, text, tr, warm};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};

use crate::asks::{self, Asks, Details, GateAsk, What};
use crate::card;
use crate::diffs::Changed;
use crate::named::NamedFiles;
use crate::pictures::{self, Picture};
use crate::talk::Talk;
use crate::texts::{fill, t};

/// How long a turn under way may take to end when the window goes, so its conversation is kept (as `glut acp`).
const ENDING_GRACE: Duration = Duration::from_secs(5);
/// How long a session just left is waited for, to be opened again or deleted: its grace, and its last writing.
pub const ENDING_WAIT: Duration = Duration::from_secs(8);
/// How often the window, going, looks whether the turn has ended.
pub const ENDING_LOOK: Duration = Duration::from_millis(20);
/// What a question for the other agents is answered once the window has left the session: nobody is there to take it.
const NO_PANES: &str = "this session is closed";

/// The session's reports, shared by the task that carries them into the window and the window's end, which takes
/// what is left once that task is gone.
pub type Inbox = Arc<tokio::sync::Mutex<mpsc::UnboundedReceiver<Report>>>;

/// A turn about to begin.
pub struct Turn {
    /// The owner's words as the model reads them, and the pictures they name.
    pub prompt: String,
    pub images: Vec<Image>,
    pub before: Before,
    /// The key that calls it off.
    pub cancel: Cancel,
    /// The way into it for what the owner writes meanwhile.
    pub steering: glut::Inbox,
}

/// What Glut does for the owner beside the turns: the conversation waits for it, and the stop key calls it off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    Compacting,
    HandingOff,
    Switching,
    /// The files go back to an earlier state.
    Restoring,
    /// Glut looks at what was built for the owner's goal (`/goal`).
    Looking,
}

/// What the owner wrote while Glut worked, to go once it is done: a message, or a command that has to wait.
#[derive(Debug, Clone, PartialEq)]
pub struct Waiting {
    /// Its own among all of the window's.
    pub number: u64,
    pub words: String,
    /// The pictures that go with it.
    pub pictures: Vec<Picture>,
}

/// Why what waits stands still.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Hold {
    /// It does not: it goes once the work under way ended well.
    #[default]
    Free,
    /// A list stands in the conversation, for the model the rest is meant for: it goes once one was picked.
    Pick,
    /// A command of the owner's own that waited with it runs: it goes once that ended, for Glut to read its output.
    Own,
    /// Something was stopped, or came to nothing: it goes by the owner's word, or after a turn of theirs that ends
    /// well.
    Word,
}

/// What a report leaves to do.
#[derive(Debug, Clone, PartialEq)]
pub enum After {
    Nothing,
    /// What waited for it may go on.
    Goes,
    /// What was under way ended: the session is to be kept, and where it went well, what waits goes on.
    Ended {
        well: bool,
    },
    /// A subagent beside the turns ended, `stopped` or by itself: what it spent is to be kept.
    Beside {
        stopped: bool,
    },
    /// A hook refused this message of the owner's, and its pictures: it is theirs to send again.
    Refused(String, Vec<Picture>),
    /// This provider names no model: the owner picks one of its list.
    Choose(String),
}

/// A session the window is to open.
pub struct Wanted {
    pub folder: PathBuf,
    /// A kept session to go on with, the lock on it, and its conversation as it went; a new one without.
    pub kept: Option<Box<store::Session>>,
    pub held: Option<Held>,
    pub talk: Talk,
    /// The provider to begin on, where the owner set one up for it.
    pub on: Option<String>,
    /// The worktree the window made for it, where it has one of its own.
    pub tree: Option<Tree>,
    /// The role it is to play from the start.
    pub role: Option<String>,
}

impl Wanted {
    /// A new session in `folder`.
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            kept: None,
            held: None,
            talk: Talk::default(),
            on: None,
            tree: None,
            role: None,
        }
    }

    /// The kept session `kept` gone on with in its folder.
    pub fn kept(kept: store::Session, held: Option<Held>) -> Self {
        Self {
            folder: kept.cwd.clone(),
            talk: Talk::of(&kept),
            kept: Some(Box::new(kept)),
            held,
            on: None,
            tree: None,
            role: None,
        }
    }
}

/// A running session.
pub struct Live {
    pub folder: PathBuf,
    /// The worktree the window made for it: it goes again where nothing was done in the session.
    pub tree: Option<Tree>,
    /// The loop whose rounds it runs, and what became of the last one.
    pub looping: Option<Box<Loop>>,
    pub looped: Option<String>,
    /// The goal it works towards (`/goal`).
    pub goal: Option<glut_app::goal::Pursuit>,
    pub parts: Arc<Parts>,
    pub engine: Engine,
    pub kept: store::Session,
    pub talk: Talk,
    /// The files its answers name in their code.
    pub named: Arc<NamedFiles>,
    reports: mpsc::UnboundedSender<Report>,
    pub inbox: Inbox,
    /// The turn under way; `None` while the owner may write.
    pub cancel: Option<Cancel>,
    /// The prompt tokens of the last model call: the context the next one starts from.
    pub context_used: u64,
    /// The session's sums by turn, for the speed the model writes at (TUI10) and the overview.
    pub meter: Meter,
    /// What the session's calls read and wrote since it was opened, those beside the turns included.
    pub usage: Usage,
    /// What the gate judged since then.
    pub watch: Watch,
    /// The plan `exit_plan` offered last, and where it stands.
    pub plan: Option<Plan>,
    /// What the owner wrote about it before they answered.
    plan_note: Option<String>,
    /// Whether the provider said it caches at all (T36e), and until when the cache holds after the last turn, or the
    /// last time it was read again.
    pub cache_seen: bool,
    pub warm_until: Option<Instant>,
    /// The answer suggested to the owner after a question of the model's (`/suggest`).
    pub offer: glut_app::suggest::Offer,
    /// The owner's editor beside the window, and the questions that stand open there (`/ide`).
    pub editor: Link,
    /// They asked for the connection: that it is made is said, not only shown.
    pub tells_editor: bool,
    /// What the turn that just ended left in the cache, until [`Self::keep_warm`] keeps it; and what keeps it since.
    /// With it, how long the conversation was then: what a command of the owner's printed since is no turn's.
    left: Option<(glut::Warm, usize)>,
    keeper: Option<warm::Keeper>,
    /// The gate's open questions, the first on the card.
    pub asks: Asks,
    /// How many questions came up in this session.
    pub asked: u64,
    /// The plans the turn's `exit_plan` calls offered, whole: a question carries only its plan's head.
    offered_plans: Vec<String>,
    /// A summary the last turn made ahead (T63), put in before the next one where the conversation still fits it.
    ahead: Option<Ahead>,
    /// The conversation's subagents beside its turns (#135).
    beside: Option<Beside>,
    /// A subagent's own prices, by its task (T37a): its tokens are counted at them.
    sub_prices: SubPrices,
    /// How many times the session was handed to be kept, and the latest of them written: an older one coming later
    /// is not written over a newer.
    pub(crate) saves: u64,
    written: Arc<Mutex<u64>>,
    /// A message was sent since the session was last handed to be kept. One only read is not written again: its file
    /// says when it was last worked in.
    unkept: bool,
    /// Something was written in it since the window opened it.
    pub wrote: bool,
    /// The session held against another Glut opening it, once it has something to lose.
    held: Option<Held>,
    /// What is under way where it is no turn.
    pub work: Option<Work>,
    /// The way into the turn under way: what is written for it now, it reads before its next step.
    steering: Option<glut::Inbox>,
    /// What waits until the work under way is done, oldest first.
    pub waiting: Vec<Waiting>,
    /// Whether that stands still, whatever ends.
    pub hold: Hold,
    /// The owner's rules for this session (`/rule`).
    pub rules: Vec<String>,
    /// Words for the model that go with the owner's next message: Glut's (`/secrets`), and what a command of the
    /// owner's printed (`!`).
    pub pending: Vec<Message>,
    /// The pictures of the message under way: a hook that refuses it gives them back.
    sent: Vec<Picture>,
    /// The highest number a picture of this session was sent under.
    images_sent: u32,
    /// The owner's own commands that run (`!`).
    own: OwnCommands,
    /// One of the arena's: its folder goes with it, so it is kept nowhere.
    pub passes: bool,
    /// What follows once the files under way are back.
    following: Following,
    /// The files the owner had put back last, until they write on.
    pub undo: Vec<Undo>,
    /// Files the window itself puts back beside its thread: heard where it ends meanwhile.
    pub putting: Option<Putting>,
    /// The guide an `/init` turn works on: its size counts as looked at once the turn answered.
    guide: Option<PathBuf>,
    /// The ids of the owner's providers, for what is typed after `/provider`.
    pub providers: Vec<String>,
    /// The key of the provider in use changed: the session goes on with the new one once nothing works.
    pub renews: bool,
    /// The provider, model and effort the owner chose while something worked: it comes at its end.
    pub switch_after: Option<(Option<String>, Option<String>, Option<Effort>)>,
    /// The switch under way is that: the same provider and model with the new key.
    pub renewing: bool,
    /// Its place among the window's sessions.
    pub seat: Seat,
    /// The side question asked last (`/btw`).
    aside: Option<Aside>,
    /// What the turn under way works on: the message, and the pictures with it.
    works_on: Option<(String, Vec<Image>)>,
    /// The limits Glut ends a turn at.
    limits: Limits,
    /// The tools the last turn's calls offered: with them a side question finds its head in the provider's cache.
    tools_offered: Option<Vec<glut::ToolSpec>>,
}

/// How long the provider is to keep its cache, as the owner's `/cache` says.
fn set_cache(home: &Path, engine: &Engine) {
    let hour = cache_mode(home) == warm::CacheMode::Hour;
    engine.model.set_cache_hour(hour);
}

fn cache_mode(home: &Path) -> warm::CacheMode {
    Prefs::load(home).cache.unwrap_or_default()
}

fn provider_ids(home: &Path) -> Vec<String> {
    glut::providers::Providers::load(home)
        .map(|list| list.providers.into_keys().collect())
        .unwrap_or_default()
}

/// The guide `/init` just went over, at the size it has now: not pointed out as too long again until it grows (T42).
fn guide_looked_at(home: &Path, guide: &Path) -> Result<(), String> {
    let size = guide
        .symlink_metadata()
        .ok()
        .filter(std::fs::Metadata::is_file)
        .map(|meta| meta.len());
    size.map_or(Ok(()), |bytes| {
        prefs::set_guide_checked(home, &guide.display().to_string(), bytes)
    })
}

/// What a session is called after its first message: its words, or the picture it is alone.
fn title_of(words: &str, images: &[Image]) -> String {
    match images.first() {
        Some(image) if words.trim().is_empty() => {
            fill(t().picture, &[("n", &image.number.to_string())])
        }
        _ => store::title_of(words),
    }
}

/// The owner's own commands under way, by their ids: they stop with the session.
#[derive(Default)]
struct OwnCommands(HashMap<String, tokio::task::AbortHandle>);

impl Drop for OwnCommands {
    fn drop(&mut self) {
        for running in self.0.values() {
            running.abort();
        }
    }
}

/// The session as it stood when it was handed to be kept.
pub struct Save {
    kept: store::Session,
    home: PathBuf,
    count: u64,
    written: Arc<Mutex<u64>>,
}

impl Save {
    /// Writes it — unless a newer one was written already.
    pub fn write(mut self) -> Result<(), String> {
        let mut written = self
            .written
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if self.count <= *written {
            return Ok(());
        }
        self.kept.save(&self.home)?;
        *written = self.count;
        Ok(())
    }
}

impl Live {
    /// The session of `wanted` — a new one, or the kept one it names as it went —, its notes said last.
    pub fn new(
        wanted: Wanted,
        parts: Parts,
        engine: Engine,
        reports: mpsc::UnboundedSender<Report>,
        inbox: Inbox,
    ) -> Self {
        let Wanted {
            folder,
            kept,
            held,
            talk,
            on: _,
            tree,
            // Played once the session stands.
            role: _,
        } = wanted;
        let kept = kept.map_or_else(
            || store::Session::new(&folder, &engine.provider, engine.model_name()),
            |kept| *kept,
        );
        let plan = Plan::of_kept(&kept.conversation);
        let mut talk = talk;
        for note in &parts.notes {
            talk.note(text::clean(note));
        }
        set_cache(&parts.home, &engine);
        let providers = provider_ids(&parts.home);
        // One that works for another was lent some already.
        for given in &kept.documents {
            parts.tools.documents().add(given.clone());
        }
        let subagents = kept.beside.clone();
        let goal = kept.goal.clone();
        let goal = goal.map(|goal| glut_app::goal::Pursuit::opened(goal, &parts.home));
        if let Some(goal) = &goal {
            talk.say(goal.stands_still(), Tone::Heed);
        }
        let mut live = Self {
            folder,
            tree,
            looping: None,
            looped: None,
            goal,
            parts: Arc::new(parts),
            engine,
            kept,
            talk,
            reports,
            inbox,
            cancel: None,
            context_used: 0,
            meter: Meter::default(),
            usage: Usage::default(),
            watch: Watch::default(),
            plan,
            plan_note: None,
            cache_seen: false,
            warm_until: None,
            offer: Default::default(),
            editor: Link::default(),
            tells_editor: false,
            left: None,
            keeper: None,
            asks: Asks::default(),
            asked: 0,
            offered_plans: Vec::new(),
            ahead: None,
            beside: None,
            sub_prices: SubPrices::default(),
            saves: 0,
            written: Arc::new(Mutex::new(0)),
            unkept: false,
            wrote: false,
            held,
            work: None,
            steering: None,
            waiting: Vec::new(),
            hold: Hold::default(),
            rules: Vec::new(),
            pending: Vec::new(),
            sent: Vec::new(),
            images_sent: 0,
            named: Arc::default(),
            own: OwnCommands::default(),
            passes: false,
            following: Following::default(),
            undo: Vec::new(),
            putting: None,
            guide: None,
            providers,
            renews: false,
            switch_after: None,
            renewing: false,
            seat: Seat::new(),
            aside: None,
            works_on: None,
            limits: Limits::default(),
            tools_offered: None,
        };
        live.beside = live.subagents_of(subagents);
        live
    }

    /// A question of the gate comes up: its card after those before it, with its reason and what Details shows.
    fn open_ask(&mut self, request: AskRequest, reply: oneshot::Sender<Answer>) {
        // Called off while its report waited: what the gate holds now may be another question's.
        if reply.is_closed() {
            return;
        }
        // The gate holds the reason and the whole arguments while this question is open: read them now.
        let gate = self.parts.tools.gate();
        let reason = gate.and_then(|gate| gate.asked_reason());
        let arguments = gate.and_then(|gate| gate.asked_arguments());
        let beside = ask::Beside {
            server: calls::starts_server(&request, arguments.as_ref()),
            copy: gate.is_some_and(|gate| gate.asked_copy().is_some()),
        };
        let why = ask::why_of(beside, reason.as_deref());
        let call = calls::asked(&request, arguments.as_ref());
        let details = self.details_of(&request).or_else(|| {
            // Longer than the card shows it, it is read whole beside it.
            let call = call.as_deref()?;
            card::cut_short(&calls::shown(&request, Some(call))).then(|| Details::Whole {
                title: t().asked_whole.to_owned(),
                text: text::revealed_lines(call),
            })
        });
        let is_plan = request.tool == glut::planning::EXIT_PLAN;
        let bare_auto = is_plan && !session::sandboxed(&self.parts);
        if is_plan {
            let teams = Plan::of_team(&self.parts, &request);
            self.plan = Some(teams.unwrap_or_else(|| match &details {
                Some(Details::Plan(whole)) => Plan::waiting(whole.trim()),
                _ => Plan::waiting(&request.target),
            }));
            self.plan_note = None;
        }
        self.asked += 1;
        let number = self.asks.push(What::Gate(Box::new(GateAsk {
            request: request.clone(),
            why,
            call,
            reply,
            details,
            bare_auto,
        })));
        self.editor.show(
            &self.parts,
            &self.kept.id,
            number,
            &request,
            std::iter::empty(),
            &self.reports,
        );
    }

    /// The owner answered the diff `id` in their editor: the first answer counts, there or on the card.
    fn answered_in_editor(&mut self, id: &str, outcome: Outcome) {
        match self.editor.answered(id, outcome, &self.parts) {
            Word::Answers(question, answer) => {
                if let Some(gate) = self.asks.take_gate(question) {
                    self.settle_gate(gate, answer);
                }
            }
            Word::OwnLines => self.talk.say(tr!(ide_rename_own), Tone::Fault),
            Word::Nothing => {}
        }
    }

    /// A server asks: its form or page comes up — one that asks a secret is declined unshown, and the owner hears why.
    fn open_server(&mut self, asked: elicit::Asked, reply: oneshot::Sender<elicit::Reply>) {
        if reply.is_closed() {
            return;
        }
        if let elicit::What::Secret { field } = &asked.what {
            self.talk
                .say(forms::secret(&asked.server, field), Tone::Heed);
            let _ = reply.send(elicit::Reply::Decline);
            return;
        }
        self.asked += 1;
        self.asks.push(What::Server(Box::new(asked), reply));
    }

    /// What Details shows beside a question: an edit's change as the tool would make it, a rename's, the plan offered
    /// whole, Glut's own file whole — or nothing.
    fn details_of(&self, request: &AskRequest) -> Option<Details> {
        if request.tool == glut::planning::EXIT_PLAN {
            if let Some(plan) = Plan::of_team(&self.parts, request) {
                return Some(Details::Plan(plan.shown()));
            }
            // The plan asked about, known by its head: two plans alike in that are told apart by nothing here.
            let mut asked = self.offered_plans.iter().filter(|plan| {
                request
                    .target
                    .starts_with(&glut::planning::asked_as(plan.trim()))
            });
            let plan = asked.next()?;
            return asked
                .all(|other| other == plan)
                .then(|| Details::Plan(plan.clone()));
        }
        if request.tool == glut::tools::glut_files::NAME && request.target.contains('\n') {
            return Some(Details::Whole {
                title: tr!(glut_file_whole).to_owned(),
                text: text::revealed_lines(&request.target),
            });
        }
        if let Some(renamed) = ask::renamed(&self.parts, request) {
            let Renamed::Files(files) = renamed else {
                return None;
            };
            let files = files
                .iter()
                .map(|(path, old, new)| Changed::of(path, Some(old), new))
                .collect::<Option<Vec<_>>>()?;
            return Some(Details::Change {
                title: t().step_rename.to_owned(),
                files: files.into(),
            });
        }
        let proposed = ask::proposed(&self.parts, request, std::iter::empty())?;
        let file = Changed::of(&request.target, proposed.old.as_deref(), &proposed.new)?;
        let said = if file.new_file {
            t().new_file
        } else {
            t().change_of
        };
        Some(Details::Change {
            title: fill(said, &[("path", &file.path)]),
            files: [file].into(),
        })
    }

    /// The owner answered the gate's question on the card; `false` where none stands there.
    pub fn answer(&mut self, answer: Answer) -> bool {
        let first = self.asks.first().map(|open| open.number);
        let Some(gate) = first.and_then(|number| self.asks.take_gate(number)) else {
            return false;
        };
        self.settle_gate(gate, answer);
        let asks = &self.asks;
        self.editor.keep(|question| asks.stands(question));
        true
    }

    fn settle_gate(&mut self, gate: GateAsk, answer: Answer) {
        let into_auto = |at: usize| gate.request.scopes.get(at).map(String::as_str) == Some("auto");
        let auto = match answer {
            Answer::Allow | Answer::AllowAlways => into_auto(0),
            Answer::AllowWithin(at) => into_auto(usize::from(at)),
            Answer::Deny => false,
        };
        if gate.bare_auto && auto {
            self.talk.say(tr!(plan_auto_unsandboxed), Tone::Fault);
        }
        if gate.is_plan()
            && let Some(plan) = &mut self.plan
        {
            let into = |at: usize| {
                let mode = gate.request.scopes.get(at).map_or("build", String::as_str);
                plan::State::Approved(session::mode_label_of(mode))
            };
            plan.state = match answer {
                Answer::Allow | Answer::AllowAlways => into(0),
                Answer::AllowWithin(at) => into(usize::from(at)),
                Answer::Deny => plan::State::SentBack(self.plan_note.take()),
            };
        }
        let _ = gate.reply.send(answer);
    }

    /// What the owner wrote about the plan on the card, before it is answered: it joins the conversation as their word,
    /// right after the plan's answer, whether that is yes or no.
    pub fn about_plan(&mut self, note: &str) {
        if !self.asks_plan() {
            return;
        }
        let note = note.trim();
        if !note.is_empty() {
            self.plan_note = Some(note.to_owned());
            // Before the answer: the run goes on the moment it has that.
            let (note, masked) = session::about_plan(&self.parts, note);
            if let Some(masked) = masked {
                self.talk.say(masked, Tone::Heed);
            }
            if !self.interject(&note) {
                self.wait(note, Vec::new());
            }
        }
    }

    /// Whether the question on the card is about a plan.
    pub fn asks_plan(&self) -> bool {
        let first = self.asks.first().and_then(asks::Open::gate);
        first.is_some_and(GateAsk::is_plan)
    }

    /// The owner answered the server's question on the card.
    pub fn answer_server(&mut self, reply: elicit::Reply) {
        if let Some((asked, answer)) = self.take_server() {
            // What came of a goal's card, the goal says.
            if asked.server != glut_app::goal::ASKER {
                self.talk
                    .say(forms::answered(&asked.server, &reply), Tone::Quiet);
            }
            let _ = answer.send(reply);
        }
    }

    /// Takes the server's question off the card, for an answer that takes a while.
    pub fn take_server(&mut self) -> Option<(elicit::Asked, oneshot::Sender<elicit::Reply>)> {
        if !matches!(self.asks.first()?.what, What::Server(..)) {
            return None;
        }
        match self.asks.take()?.what {
            What::Server(asked, reply) => Some((*asked, reply)),
            _ => None,
        }
    }

    /// The owner picked the provider and the model of an agent's or a skill's own, or none.
    pub fn answer_model(&mut self, model: Option<(String, String)>) {
        if !matches!(
            self.asks.first().map(|open| &open.what),
            Some(What::Model(_))
        ) {
            return;
        }
        if let Some(What::Model(reply)) = self.asks.take().map(|open| open.what) {
            let _ = reply.send(model);
        }
    }

    /// The provider's cache holds no longer what the next turn sends (another mode's tools, a compacted head).
    pub fn forget_warm(&mut self) {
        self.cache_seen = false;
        self.warm_until = None;
        (self.left, self.keeper) = (None, None);
        // The tools offered with that head go with it: a side question offers none the session may not hold.
        self.tools_offered = None;
    }

    /// The turn is over and the session rests: its cache is kept as the owner's `/cache` says, until the next turn.
    pub fn keep_warm(&mut self, runtime: &Handle) {
        let rests = !self.busy() && self.budget_over().is_none();
        let Some((left, length)) = self.left.take().filter(|_| rests) else {
            return;
        };
        let _inside = runtime.enter();
        self.keeper = warm::rest(
            cache_mode(&self.parts.home),
            &self.parts,
            &self.engine,
            &left,
            &self.kept.conversation[..length],
            self.context_used,
            self.reports(),
        );
    }

    /// The turn is over and nothing follows it by itself: where it ended with a question, an answer is suggested.
    pub fn suggest_reply(&mut self, runtime: &Handle) {
        if self.follows_goal()
            || self.busy()
            || self.awaits()
            || !self.waiting.is_empty()
            || self.budget_over().is_some()
        {
            return;
        }
        let _inside = runtime.enter();
        let mut offer = std::mem::take(&mut self.offer);
        let (conversation, reports) = (&self.kept.conversation, self.reports());
        let lends = || self.lends();
        offer.after(&self.parts, &self.engine, conversation, lends, reports);
        self.offer = offer;
    }

    /// The session's budget, once it is spent: nothing more is paid in it.
    fn budget_over(&self) -> Option<Budget> {
        self.kept.budget.filter(|limit| self.past(*limit))
    }

    /// Whether what counts now is past `limit`.
    fn past(&self, limit: Budget) -> bool {
        let purse = self.parts.pane_link.purse();
        self.engine.past(limit, self.counts(), purse.as_ref())
    }

    /// What counts against its budget: what it spent, and the others of its team with it.
    fn counts(&self) -> Spent {
        let others = self.parts.pane_link.purse().map(|purse| purse.others);
        self.kept.spent().plus(others.unwrap_or_default())
    }

    /// What is left of its budget: the budget of a session it starts.
    pub fn budget_left(&self) -> Option<Budget> {
        self.kept.budget.map(|limit| limit.left(self.counts()))
    }

    /// That the session's budget is spent, where it is: no paid call is made then.
    pub fn budget_spent(&self) -> Option<String> {
        self.budget_over()
            .map(|limit| tr!(budget_spent, limit = limit.shown()).to_string())
    }

    /// Whether the session's budget is spent, said where it is: what was to be paid for is not done then.
    pub fn budget_stops(&mut self) -> bool {
        let said = self.budget_spent();
        let stops = said.is_some();
        if let Some(said) = said {
            self.talk.say(said, Tone::Heed);
        }
        stops
    }

    /// The owner's `/cache` says another thing now.
    pub fn cache_changed(&mut self) {
        set_cache(&self.parts.home, &self.engine);
        if cache_mode(&self.parts.home) == warm::CacheMode::Off {
            self.keeper = None;
        }
    }

    #[cfg(test)]
    pub fn is_kept_warm(&self) -> bool {
        self.keeper.is_some()
    }

    /// The cache was read again while the session rested: what that used is paid for here. `Err`: why it is kept no
    /// longer.
    fn warmed(&mut self, read: Result<Usage, String>) {
        match read {
            Ok(usage) => {
                self.pays(usage, self.engine.prices);
                // One that came back as a turn began: the turn's own reads say what is cached.
                if usage.cached_input_tokens > 0 && !self.busy() {
                    self.cache_seen = true;
                    self.warm_until = Some(Instant::now() + warm::LIFE);
                }
            }
            Err(reason) => {
                self.keeper = None;
                let said = tr!(warm_ended, reason = text::clean(&reason));
                self.talk.say(said, Tone::Quiet);
            }
        }
    }

    /// Whether a turn runs or Glut does something itself: the conversation waits for it.
    pub fn busy(&self) -> bool {
        // Files going back are not to be called off half way.
        self.cancel.is_some() || self.work == Some(Work::Restoring)
    }

    /// One report of the session.
    pub fn take(&mut self, report: Report) -> After {
        let after = self.taken(report);
        self.show_held();
        // A question that went — called off, or its turn over — goes in the editor too.
        let asks = &self.asks;
        self.editor.keep(|question| asks.stands(question));
        after
    }

    fn taken(&mut self, report: Report) -> After {
        // A question whose call was called off (the turn stopped, the host answered) is no longer the owner's.
        self.asks.drop_abandoned();
        let Some(report) = without_panes(report) else {
            return After::Nothing;
        };
        let well = match report {
            Report::Ask(request, reply) => {
                self.open_ask(request, reply);
                return After::Nothing;
            }
            Report::Form(asked, reply) => {
                self.open_server(asked, reply);
                return After::Nothing;
            }
            Report::PickModel(reply) => {
                self.asked += 1;
                self.asks.push(What::Model(reply));
                return After::Nothing;
            }
            Report::Event(event) => {
                self.event(&event);
                return After::Nothing;
            }
            Report::Done(outcome, conversation) => {
                if let Some(looping) = &mut self.looping {
                    let answer = outcome.answer.clone().unwrap_or_default();
                    looping.last = Some((outcome.reason, answer));
                }
                self.ended(Some(&outcome), conversation);
                outcome.reason == FinishReason::Answered
            }
            Report::Refused {
                reason,
                prompt,
                conversation,
            } => {
                if let Some(looping) = &mut self.looping {
                    looping.last = Some((FinishReason::Refused, reason.clone()));
                }
                if let Some(letter) = self.letter_of(&prompt) {
                    let (name, reason) = (letter.from, text::clean(&reason));
                    let said = fill(t().letter_refused, &[("name", &name), ("reason", &reason)]);
                    self.talk.say(said, Tone::Fault);
                    self.ended(None, conversation);
                    return After::Ended { well: false };
                }
                // Named after a message that never went: the next one names it.
                let images: Vec<Image> = self.sent.iter().map(|sent| sent.image.clone()).collect();
                let prompt = pictures::without_marks(&prompt, &images);
                let shown = said::as_typed(prompt).unwrap_or_else(|| prompt.to_owned());
                if conversation.is_empty() && self.kept.title == title_of(&shown, &images) {
                    self.kept.title.clear();
                }
                let reason = text::clean(&reason);
                self.talk
                    .say(tr!(not_sent_back, reason = reason), Tone::Fault);
                self.ended(None, conversation);
                self.hold = Hold::Word;
                return After::Refused(shown, std::mem::take(&mut self.sent));
            }
            Report::Compacted(result, before) => self.compacted(result, before),
            Report::HandedOff(result, conversation) => {
                self.worked();
                self.kept.conversation = conversation;
                match result {
                    Ok((path, usage)) => {
                        self.spent(usage);
                        self.limits_gone();
                        let path = session::shown_folder(&path);
                        self.talk.say(tr!(handoff_written, path = path), Tone::Fine);
                        true
                    }
                    Err(reason) => self.failed(tr!(no_handoff, reason = text::clean(&reason))),
                }
            }
            Report::Beside(talk, step) => return self.beside_did(talk, step),
            Report::Shell {
                id,
                command,
                ran,
                to_model,
            } => {
                let held = self.hold == Hold::Own;
                self.own_ended(&id, &command, ran, to_model);
                return if held && self.hold == Hold::Free {
                    After::Goes
                } else {
                    After::Nothing
                };
            }
            Report::Side(id, came) => {
                self.aside_came(id, came);
                return After::Nothing;
            }
            Report::Rested(made, base) => {
                self.pays(made.usage, self.engine.prices);
                if !self.busy() {
                    let ahead = warm::rested(made, base, &self.kept.conversation);
                    self.ahead = ahead.or(self.ahead.take());
                }
                return After::Nothing;
            }
            Report::Suggested(id, came) => {
                let (usage, prices) = self.offer.came(id, came);
                self.pays(usage, prices);
                return After::Nothing;
            }
            Report::Editor(said) => {
                self.talk.say(said, Tone::Quiet);
                return After::Nothing;
            }
            Report::EditorDiff(id, outcome) => {
                self.answered_in_editor(&id, outcome);
                return After::Nothing;
            }
            Report::Ide(made) => {
                let told = std::mem::take(&mut self.tells_editor);
                match made {
                    Ok(bridge) => {
                        let name = self.editor.made(bridge, &self.parts);
                        if let Some(name) = name.filter(|_| told) {
                            self.talk.say(tr!(ide_connected, ide = name), Tone::Fine);
                        }
                    }
                    Err(reason) => self.talk.say(reason, Tone::Heed),
                }
                return After::Nothing;
            }
            Report::Warmed(read) => {
                self.warmed(read);
                return After::Nothing;
            }
            Report::Switched(result) => self.switched(result),
            Report::Restored(result) => self.restored(result),
            Report::Host(Signal::Note(said)) => {
                self.talk.say(text::clean(&said), Tone::Quiet);
                return After::Nothing;
            }
            Report::ChooseModel(provider) => {
                self.worked();
                return After::Choose(provider);
            }
            _ => return After::Nothing,
        };
        After::Ended { well }
    }

    /// Something ended, `well` or not — Glut's own `work`, or a turn where there was none —: whether what waits may go.
    pub fn frees(&mut self, work: Option<Work>, well: bool) {
        self.hold = match (self.hold, work) {
            _ if !well => Hold::Word,
            // A turn about something else is no pick: what waits is still meant for the model to come.
            (Hold::Word, None) | (Hold::Pick, Some(Work::Switching)) => Hold::Free,
            (hold, _) => hold,
        };
    }

    /// Whether something works still that the owner waits for, or a turn follows by itself: Glut's own switch to the
    /// model picked meanwhile is none, unless what waits goes on after it.
    pub fn still_works(&self) -> bool {
        let waits = !self.waiting.is_empty() && self.hold == Hold::Free;
        self.awaits()
            || self.follows_goal()
            || self.busy() && (self.work != Some(Work::Switching) || waits)
    }

    /// A list stands there for the owner to pick from: what waits is meant for what they pick.
    pub fn hold_for_pick(&mut self) {
        if self.hold == Hold::Free {
            self.hold = Hold::Pick;
        }
    }

    /// The owner's providers changed: what is typed after `/provider` names those there are now.
    pub fn know_providers(&mut self) {
        self.providers = provider_ids(&self.parts.home);
    }

    /// Glut looks for the model the owner named: nothing begins meanwhile, or it would go to the one they leave.
    pub fn look_for_model(&mut self) -> Cancel {
        self.work(Work::Switching)
    }

    /// The model was found, or not.
    pub fn looked_for_model(&mut self) {
        self.work = None;
        self.cancel = None;
    }

    /// Work of Glut's own is over, however it ended.
    fn worked(&mut self) {
        self.work = None;
        self.cancel = None;
        // The conversation's head changed, or another model reads it: the provider's cache is not the next turn's.
        self.forget_warm();
    }

    /// Why something did not come about, said; `false`, as what waits does not go on after it.
    fn failed(&mut self, why: impl Into<String>) -> bool {
        self.talk.say(why, Tone::Fault);
        false
    }

    /// Whether the session has used no token yet, as far as anybody knows.
    pub fn unused(&self) -> bool {
        self.kept.conversation.is_empty() && self.usage.budgeted_tokens() == 0
    }

    /// What a call beside the turns cost.
    fn spent(&mut self, usage: Usage) {
        self.spent_at(usage, self.engine.prices);
    }

    fn spent_at(&mut self, usage: Usage, prices: Option<Prices>) {
        self.usage += usage;
        self.kept.spend(&usage, prices);
    }

    /// `/compact` ended: the shorter conversation, or the one `before` and why it stays.
    fn compacted(
        &mut self,
        result: Result<glut::compact::Compacted, String>,
        before: Vec<Message>,
    ) -> bool {
        self.worked();
        match result {
            Ok(compacted) => {
                self.spent(compacted.usage);
                self.kept.conversation = compacted.conversation;
                self.unkept = true;
                self.context_used = 0;
                // One made ahead is of the conversation this one replaced, and so is every mark's place.
                self.ahead = None;
                for mark in &mut self.kept.marks {
                    mark.at = None;
                }
                let said = tr!(compacted, n = compacted.replaced).to_string();
                self.talk.say(said, Tone::Fine);
                true
            }
            Err(reason) => {
                self.kept.conversation = before;
                self.failed(tr!(not_compacted, reason = text::clean(&reason)))
            }
        }
    }

    /// `/model`, `/provider` or `/effort` built the engine the session goes on with, or could not.
    fn switched(&mut self, result: Result<(Engine, Vec<String>), String>) -> bool {
        self.worked();
        let renewed = std::mem::take(&mut self.renewing);
        let (engine, notes) = match result {
            Ok(built) => built,
            Err(reason) => {
                // Stopped or not, the old key is no good any more: the next message asks for the new one again.
                self.renews |= renewed;
                return self.failed(text::clean(&reason));
            }
        };
        if self.kept.cost.is_some() && engine.prices.is_none() {
            let model = text::clean(engine.model_name());
            self.talk.note(tr!(no_prices, model = model));
        }
        let same = self.engine.provider == engine.provider
            && self.engine.model_name() == engine.model_name();
        self.engine = engine;
        set_cache(&self.parts.home, &self.engine);
        self.providers = provider_ids(&self.parts.home);
        // The next start begins where the owner switched to; a new key is no switch.
        if !renewed && let Err(reason) = session::keep_choice(&self.parts.home, &self.engine) {
            self.talk.note(tr!(choice_unkept, reason = reason));
        }
        // A new model has read nothing of this session yet: the window fills on its next call. A new key, or another
        // effort, leaves what is in it.
        if !same {
            self.context_used = 0;
        }
        for note in notes {
            self.talk.note(text::clean(&note));
        }
        self.talk.say(
            tr!(
                model_now,
                provider = text::clean(&self.engine.provider),
                model = text::clean(self.engine.model_name())
            ),
            Tone::Fine,
        );
        true
    }

    /// Glut's own work begins: the key that calls it off.
    fn work(&mut self, work: Work) -> Cancel {
        debug_assert!(!self.busy(), "what runs would never be stopped again");
        let cancel = Cancel::new();
        self.work = Some(work);
        self.cancel = Some(cancel.clone());
        self.asks.take_waits(None);
        self.offer.clear();
        self.talk.begin();
        cancel
    }

    /// Hands on what the work reports, or `off` once the owner called it off. Inside the runtime.
    fn carry(
        &self,
        mut came: mpsc::UnboundedReceiver<Report>,
        cancel: Cancel,
        off: impl FnOnce(String) -> Report + Send + 'static,
    ) {
        let reports = self.reports.clone();
        tokio::spawn(async move {
            let report = tokio::select! {
                report = came.recv() => report,
                () = cancel.cancelled() => None,
            };
            let _ = reports.send(report.unwrap_or_else(|| off(tr!(stopped).to_string())));
        });
    }

    /// `/compact`: the conversation summarised now. Inside the runtime.
    pub fn compact(&mut self) {
        if self.budget_stops() {
            return;
        }
        let cancel = self.work(Work::Compacting);
        let (told, came) = mpsc::unbounded_channel();
        let before = self.kept.conversation.clone();
        session::compact(self.engine.clone(), before.clone(), told);
        self.carry(came, cancel, |why| Report::Compacted(Err(why), before));
    }

    /// Tells the model, with the owner's next message, what they did to its change.
    pub fn tell(&mut self, told: String) {
        self.pending.push(Message::user(told));
    }

    /// The owner took back what the model was `told`: it hears of neither, or, where it read that already, of both.
    pub fn untell(&mut self, told: &str) {
        let same = |message: &Message| message.content.as_deref() == Some(told);
        match self.pending.iter().rposition(same) {
            Some(at) => drop(self.pending.remove(at)),
            None => self.pending.push(glut_app::rewind::taken_back(told)),
        }
    }

    /// How many such words wait for the owner's next message.
    pub fn told_waiting(&self) -> usize {
        let is_told = |message: &&Message| {
            let words = message.content.as_deref().unwrap_or_default();
            matches!(spoken::of(words), Spoken::Told(_))
        };
        self.pending.iter().filter(is_told).count()
    }

    /// `/handoff write`: what was done and what comes next, for the next session. Inside the runtime.
    pub fn write_handoff(&mut self) {
        if self.budget_stops() {
            return;
        }
        let cancel = self.work(Work::HandingOff);
        let (told, came) = mpsc::unbounded_channel();
        let conversation = self.kept.conversation.clone();
        session::write_handoff(
            Arc::clone(&self.parts),
            self.engine.clone(),
            conversation.clone(),
            told,
        );
        self.carry(came, cancel, |why| {
            Report::HandedOff(Err(why), conversation)
        });
    }

    /// `/handoff read`: the folder's handoff joins the conversation, and is said.
    pub fn read_handoff(&mut self) -> Result<(), String> {
        let (message, said, moved) = session::read_handoff(&self.parts)?;
        self.kept.conversation.push(message);
        self.unkept = true;
        self.limits_gone();
        let path = session::shown_folder(&moved);
        self.talk.say(
            format!(
                "{}\n{}",
                tr!(handoff_read, path = path),
                text::clean(said.trim())
            ),
            Tone::Fine,
        );
        Ok(())
    }

    /// Goes on with another provider, model or thinking level once its engine is built. `effort`: `Some(None)` the
    /// provider's own. Inside the runtime.
    pub fn switch(
        &mut self,
        provider: Option<String>,
        model: Option<String>,
        effort: Option<Effort>,
    ) -> Result<(), String> {
        if self.parts.fixed_engine {
            self.renewing = false;
            return Err(tr!(model_locked).to_string());
        }
        let cancel = self.work(Work::Switching);
        let (told, came) = mpsc::unbounded_channel();
        session::switch(
            Arc::clone(&self.parts),
            provider.or_else(|| Some(self.engine.provider.clone())),
            model,
            Some(effort),
            told,
        );
        self.carry(came, cancel, |why| Report::Switched(Err(why)));
        Ok(())
    }

    /// Glut's word for a command of this session whose answer is words alone; `None` for one that is not.
    pub fn answer_to(&mut self, name: &str, rest: &str) -> Option<said::Said> {
        let session = said::Asked {
            parts: &self.parts,
            engine: &mut self.engine,
            rules: &mut self.rules,
            used: self.context_used,
        };
        said::answer(session, name, rest)
    }

    /// The owner's words for the turn under way: it reads them before its next step. `false` where none runs.
    pub fn interject(&self, words: &str) -> bool {
        let Some(steering) = &self.steering else {
            return false;
        };
        steering.send(words);
        self.parts.log.owner(words);
        true
    }

    /// The owner's messages the turn under way has not read yet.
    pub fn interjected(&self) -> Vec<String> {
        self.steering
            .as_ref()
            .map(glut::Inbox::waiting)
            .unwrap_or_default()
    }

    /// What the turn would read now, taken as it takes it.
    #[cfg(test)]
    pub(crate) fn unread_for_tests(&self) -> Vec<String> {
        self.steering
            .as_ref()
            .map(glut::Inbox::take)
            .unwrap_or_default()
    }

    /// What the owner wrote that no model got, and the pictures that were to go with it: the session is left.
    pub fn unsent(&mut self) -> (Vec<String>, Vec<Picture>) {
        let late = self.steering.as_ref().map(glut::Inbox::take);
        let mut words: Vec<String> = late.into_iter().flatten().collect();
        let mut pictures = Vec::new();
        for waiting in self.waiting.drain(..) {
            pictures.extend(waiting.pictures);
            words.extend(Some(waiting.words).filter(|words| !words.is_empty()));
        }
        (words, pictures)
    }

    /// Runs the owner's own `command` beside everything else, for Glut to read too or for them `alone`. Inside the
    /// runtime.
    pub fn run_own(&mut self, command: String, alone: bool) {
        let id = format!("own-{}", asks::number());
        self.talk.own(&id, &command, alone);
        let (cwd, reports) = (self.parts.config.cwd.clone(), self.reports.clone());
        let named = id.clone();
        let running = tokio::spawn(async move {
            let ran = shell::run(&command, &cwd).await;
            let _ = reports.send(Report::Shell {
                id: named,
                command,
                ran,
                to_model: !alone,
            });
        });
        self.own.0.insert(id, running.abort_handle());
    }

    /// The arena's check `command` runs in this session's copy as `id`: it shows as a command of the owner's own, and
    /// the model hears nothing of it.
    pub fn checks(&mut self, id: &str, command: &str, running: tokio::task::AbortHandle) {
        self.talk.own(id, command, true);
        self.own.0.insert(id.to_owned(), running);
    }

    /// What waits goes on only after the owner's own command that waited before it, just begun.
    pub fn hold_for_own(&mut self) {
        if self.hold == Hold::Free && !self.waiting.is_empty() {
            self.hold = Hold::Own;
        }
    }

    /// Whether a command runs whose output Glut is to read.
    pub fn awaits_output(&self) -> bool {
        self.talk.runs_for_glut()
    }

    /// The owner's own command `id` ended: its output stands under it, and the model reads it with the next message.
    fn own_ended(&mut self, id: &str, command: &str, ran: shell::Ran, to_model: bool) {
        // One the owner stopped meanwhile has its end already.
        if self.own.0.remove(id).is_none() {
            return;
        }
        let (ran, hidden) = if to_model {
            let told = shell::told(command, ran, self.parts.config.masks.as_ref());
            self.pending.push(Message::user(told.message));
            (told.ran, told.hidden.len())
        } else {
            (ran, 0)
        };
        self.talk.own_over(id, ran.ok, &ran.output, hidden);
        if self.hold == Hold::Own && !self.awaits_output() {
            self.hold = Hold::Free;
        }
    }

    /// Stops the owner's own command `id`, and all it started; the model hears nothing of it.
    pub fn stop_own(&mut self, id: &str) {
        if let Some(running) = self.own.0.remove(id) {
            running.abort();
            self.talk.own_over(id, false, t().own_stopped, 0);
            // It was to read what is not there now: the owner says whether it goes all the same.
            if self.hold == Hold::Own {
                self.hold = Hold::Word;
            }
        }
    }

    /// Calls off all that runs: the turn, Glut's own work, and the owner's own commands.
    pub fn stop_all(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.cancel();
        }
        let own: Vec<String> = self.own.0.keys().cloned().collect();
        for id in own {
            self.stop_own(&id);
        }
    }

    /// Whether a command of the owner's own runs.
    pub fn runs_own(&self) -> bool {
        !self.own.0.is_empty()
    }

    /// `words` go once the work under way is done, `pictures` with them.
    pub fn wait(&mut self, words: String, pictures: Vec<Picture>) {
        // What held others back does not hold what comes after them.
        if self.waiting.is_empty() {
            self.hold = Hold::Free;
        }
        let number = asks::number();
        self.waiting.push(Waiting {
            number,
            words,
            pictures,
        });
    }

    /// A step of the turn: what it cost, its task list, its first snapshot, a compaction — and what it shows.
    fn event(&mut self, event: &Event) {
        self.count(event);
        self.limits_heard(event);
        self.follow_writes(event);
        self.meter.take(event, self.engine.prices);
        self.watch.take(event);
        match event {
            Event::Usage {
                input_tokens,
                cached_input_tokens,
                ..
            } => {
                self.context_used = *input_tokens;
                if *cached_input_tokens > 0 {
                    self.cache_seen = true;
                }
            }
            Event::Todo { items, .. } => self.kept.todos.clone_from(items),
            Event::ToolCall {
                name, arguments, ..
            } if name == glut::planning::EXIT_PLAN => {
                self.offered_plans.extend(
                    serde_json::from_str::<serde_json::Value>(arguments)
                        .ok()
                        .and_then(|value| value.get("plan")?.as_str().map(str::to_owned)),
                );
            }
            // The turn is known by its first snapshot, so the terminal can rewind to before it (`glut -r`).
            Event::Snapshot { run, .. } => {
                if let Some(mark) = self.kept.marks.last_mut()
                    && mark.run.is_none()
                {
                    mark.run = Some(run.clone());
                }
            }
            // A compaction rewrote what came before: no mark's place holds.
            Event::Compacted { .. } => {
                for mark in &mut self.kept.marks {
                    mark.at = None;
                }
            }
            _ => {}
        }
        self.talk.event(event);
        if let Event::ToolCall {
            id,
            name,
            arguments,
            ..
        } = event
            && name == glut_app::tell::NAME
            && let Some((number, called)) = self.addressed(arguments)
        {
            self.talk.addressed(id, &number, &called);
        }
    }

    /// The cost of a model call — a subagent's at its own prices where it has them, as the terminal counts it.
    fn count(&mut self, event: &Event) {
        if let Some((call, prices)) = self.sub_prices.call(event, self.engine.prices) {
            self.usage += call;
            self.kept.spend(&call, prices);
        }
    }

    /// The turn ended (`outcome` `None`: a hook refused its message); the conversation goes on from `conversation`.
    pub(crate) fn ended(&mut self, outcome: Option<&RunOutcome>, conversation: Vec<Message>) {
        self.cancel = None;
        self.works_on = None;
        // What was meant for the turn and came too late for it goes first of what waits.
        let late = self.steering.take().map(|steering| steering.take());
        for (at, words) in late.into_iter().flatten().enumerate() {
            let number = asks::number();
            let pictures = Vec::new();
            self.waiting.insert(
                at,
                Waiting {
                    number,
                    words,
                    pictures,
                },
            );
        }
        let guide = self.guide.take();
        self.asks.turn_ended();
        self.offered_plans.clear();
        if let Some(plan) = &mut self.plan
            && plan.state == plan::State::Waiting
        {
            plan.state = plan::State::Dropped;
        }
        self.talk.ended();
        self.talk.fill(&conversation, &self.parts.config.cwd);
        self.talk.show_pictures(&conversation);
        // A turn that broke off before its message joined the conversation leaves no place to rewind to.
        if self
            .kept
            .marks
            .last()
            .and_then(|mark| mark.at)
            .is_some_and(|at| conversation.len() <= at)
        {
            self.kept.marks.pop();
        }
        let length = conversation.len();
        self.kept.conversation = conversation;
        // What a command of the owner's printed belongs to the session even where no message follows it.
        self.kept.conversation.append(&mut self.pending);
        if self.cache_seen
            && let Some(life) = warm::life(cache_mode(&self.parts.home), &self.engine)
        {
            self.warm_until = Some(Instant::now() + life);
        }
        self.left = None;
        let Some(outcome) = outcome else { return };
        self.ahead.clone_from(&outcome.prepared);
        let answered = outcome.reason == FinishReason::Answered;
        let left = outcome.warm.clone().filter(|_| answered);
        self.left = left.map(|warm| (warm, length));
        if let Some(warm) = &outcome.warm {
            self.tools_offered = Some(warm.tools.clone());
        }
        self.limits_ended(outcome);
        if answered
            && let Some(guide) = guide
            && let Err(reason) = guide_looked_at(&self.parts.home, &guide)
        {
            self.talk.note(text::clean(&reason));
        }
    }

    /// The turn an `/init` begins, whose answer has looked at `guide`.
    pub fn begin_on(
        &mut self,
        words: &str,
        pictures: Vec<Picture>,
        guide: Option<PathBuf>,
    ) -> Option<Turn> {
        let turn = self.begin(words, pictures)?;
        self.guide = guide;
        Some(turn)
    }

    /// The pictures of the owner's last message.
    pub fn sent(&self) -> &[Picture] {
        &self.sent
    }

    /// The number of the first picture of the next message: on from every one the conversation holds, and every one
    /// sent before, which a summary may have taken out of it.
    fn next_image(&self) -> u32 {
        let held = self.kept.images().map(|image| image.number).max();
        held.unwrap_or(0).max(self.images_sent) + 1
    }

    /// The owner's message, `words` as the conversation shows it, and the `pictures` with it — or what another agent
    /// wrote —: what the turn goes on from. `None` while Glut works or for nothing written.
    pub fn begin(&mut self, words: &str, mut pictures: Vec<Picture>) -> Option<Turn> {
        if self.busy() || (words.trim().is_empty() && pictures.is_empty()) {
            return None;
        }
        self.makes_way();
        for (number, picture) in (self.next_image()..).zip(&mut pictures) {
            picture.image.number = number;
            self.images_sent = number;
        }
        let images: Vec<Image> = pictures.iter().map(|sent| sent.image.clone()).collect();
        let names = pictures::names(&pictures);
        let prompt = pictures::with_marks(words, &images, &names);
        self.sent = pictures;
        // What Glut made of a command reads as the owner gave it.
        let typed = said::as_typed(words);
        let letter = self.letter_of(words);
        let shown = match &letter {
            Some(letter) => &letter.text,
            None => typed.as_deref().unwrap_or(words),
        };
        match &letter {
            Some(letter) => self.talk.letter(letter.clone()),
            None => {
                self.talk.mine(shown, &images);
                self.talk.named(names);
                self.talk.placed(self.kept.conversation.len());
            }
        }
        self.seat.mail.begins(&prompt);
        let title = title_of(shown, &images);
        // The session's event log, as the terminal writes it (`glut watch`, and what was asked and allowed later).
        self.parts.log.follow(&self.kept.id);
        self.parts.log.owner(&prompt);
        if self.kept.title.is_empty() {
            self.kept.title.clone_from(&title);
        }
        (self.unkept, self.wrote) = (true, true);
        if self.held.is_none() {
            // A new session's id is its own; a kept one came with its lock, where one can be kept at all.
            self.held = Held::take(&self.parts.home, &self.kept.id, By::Window)
                .ok()
                .flatten();
        }
        self.kept.marks.push(store::Mark {
            at: Some(self.kept.conversation.len()),
            prompt: title,
            run: None,
        });
        Some(self.turn(prompt, images))
    }

    /// What stood between two turns goes, or goes into the conversation, before the next one reads it.
    fn makes_way(&mut self) {
        self.summary_ahead();
        // The turn reads the cache itself.
        (self.left, self.keeper) = (None, None);
        self.undo.clear();
        self.kept.conversation.append(&mut self.pending);
        self.asks.take_waits(None);
    }

    /// The turn that begins now, on `prompt`: the conversation waits for it from here on.
    fn turn(&mut self, prompt: String, images: Vec<Image>) -> Turn {
        self.offer.clear();
        self.limits_begin();
        self.talk.begin();
        let before = Before {
            session: self.kept.id.clone(),
            conversation: self.kept.conversation.clone(),
            todos: self.kept.todos.clone(),
            nudge: said::nudges(&self.parts),
            remind: self.parts.config.remind,
            steps: said::steps_now(&self.parts),
            rules: self.rules.clone(),
            lsp: said::lsp_on(&self.parts),
            // Set in the terminal, it holds here as well.
            budget: self.kept.budget,
            spent: self.counts(),
            beside: self.beside.clone(),
        };
        self.works_on = Some((prompt.clone(), images.clone()));
        let cancel = Cancel::new();
        self.cancel = Some(cancel.clone());
        let steering = glut::Inbox::default();
        self.steering = Some(steering.clone());
        Turn {
            prompt,
            images,
            before,
            cancel,
            steering,
        }
    }

    /// The channel the turn reports on.
    pub fn reports(&self) -> mpsc::UnboundedSender<Report> {
        self.reports.clone()
    }

    /// A summary made ahead goes in where the conversation still begins as it did (as `glut acp` puts it in).
    fn summary_ahead(&mut self) {
        let Some(ahead) = self.ahead.take() else {
            return;
        };
        if self.kept.conversation.len() < ahead.base {
            return;
        }
        let mut conversation = ahead.conversation;
        conversation.extend_from_slice(&self.kept.conversation[ahead.base..]);
        self.kept.conversation = conversation;
        for mark in &mut self.kept.marks {
            mark.at = None;
        }
        self.context_used = 0;
        // The conversation's head changed: the provider's cache holds no longer what comes next.
        self.forget_warm();
        self.talk.note(format!(
            "{}{}",
            tr!(compacted, n = ahead.replaced),
            tr!(compacted_prepared)
        ));
    }

    /// The session as it stands, to be kept.
    pub fn keep(&mut self) -> Save {
        self.saves += 1;
        self.unkept = false;
        self.note_subagents();
        self.kept.documents = self.parts.tools.documents().list();
        // The model the next opening starts with is the one it ended on.
        self.kept.provider.clone_from(&self.engine.provider);
        self.engine.model_name().clone_into(&mut self.kept.model);
        Save {
            kept: self.kept.clone(),
            home: self.parts.home.clone(),
            count: self.saves,
            written: Arc::clone(&self.written),
        }
    }

    /// The window goes: the turn under way is called off and gets [`ENDING_GRACE`] to end, its last reports are
    /// taken, the session kept, and its parts end inside the runtime — the jobs' process groups, the servers and the
    /// sandbox's check after a command run there as they drop. Blocks the calling thread, which must be no
    /// runtime's; the task that carried the reports must be gone.
    pub fn wind_down(mut self, runtime: &Handle) -> Result<(), String> {
        // It stands kept with the session. A look at the work ends here, for nobody reads what comes of it.
        self.goal = None;
        glut_app::goal::Seat::looks(&mut self, false);
        if let Some(cancel) = &self.cancel {
            cancel.cancel();
        }
        let inbox = Arc::clone(&self.inbox);
        if self.subagents_named().is_some() {
            // What they spent since the last turn, told before they end: none is heard any more then.
            if let Ok(mut inbox) = inbox.try_lock() {
                while let Ok(report) = inbox.try_recv() {
                    self.take(report);
                }
            }
            self.unkept = true;
        }
        self.note_subagents();
        let subagents = self.beside.as_ref().map(|beside| beside.close(CLOSING));
        let until = Instant::now() + ENDING_GRACE;
        if let Some(putting) = self.putting.take()
            && let Ok(well) = putting.done.recv_timeout(ENDING_GRACE)
        {
            self.work = None;
            // The model hears of it when the session goes on.
            if let Some(told) = putting.told.filter(|_| well) {
                self.tell(told);
            }
        }
        if let Ok(mut inbox) = inbox.try_lock() {
            while self.busy() && Instant::now() < until {
                match inbox.try_recv() {
                    Ok(report) => {
                        self.take(report);
                    }
                    Err(mpsc::error::TryRecvError::Empty) => std::thread::sleep(ENDING_LOOK),
                    Err(mpsc::error::TryRecvError::Disconnected) => break,
                }
            }
        }
        // A turn that ended while the window still took its reports may not be written yet: the newest of them is.
        let written = *self
            .written
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        // What a command of the owner's printed after the last turn stays in the session; of one with no message yet
        // there is nothing to keep.
        if !self.kept.title.is_empty() && !self.pending.is_empty() {
            self.kept.conversation.append(&mut self.pending);
            self.unkept = true;
        }
        let saved = if !self.passes && (self.unkept || written < self.saves) {
            self.keep().write()
        } else {
            Ok(())
        };
        if let Some(subagents) = subagents {
            runtime.block_on(subagents);
        }
        let _inside = runtime.enter();
        let parts = Arc::clone(&self.parts);
        self.editor.let_go(&parts);
        drop(self);
        saved
    }
}

/// Files going back that the window put to work itself.
pub struct Putting {
    /// Whether they are back.
    pub done: std::sync::mpsc::Receiver<bool>,
    /// What the model reads of it then.
    pub told: Option<String>,
}

/// `report`, where it is none for the other agents: those the window answers before a session hears of them.
fn without_panes(report: Report) -> Option<Report> {
    match report {
        Report::Tell { reply, .. }
        | Report::Helpers { reply, .. }
        | Report::TakeWork { reply, .. } => {
            let _ = reply.send(Err(NO_PANES.to_owned()));
            None
        }
        Report::TakePreview { reply, .. } => {
            let _ = reply.send(Err(NO_PANES.to_owned()));
            None
        }
        Report::Squad(..) | Report::Goal(..) => None,
        other => Some(other),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use glut::permissions::AskRequest;
    use tokio::sync::oneshot;

    use super::*;

    #[test]
    fn a_question_for_other_panes_is_answered_and_others_pass() {
        let (reply, answer) = oneshot::channel();
        let report = Report::Tell {
            to: None,
            text: "hi".into(),
            notify: false,
            answer: false,
            reply,
        };
        assert!(without_panes(report).is_none());
        assert!(answer.blocking_recv().is_ok_and(|said| said.is_err()));
        assert!(without_panes(Report::Editor("x".into())).is_some());
    }

    #[test]
    fn a_limit_set_in_the_terminal_holds_in_the_window_and_what_is_spent_here_counts() {
        use glut_app::budget::Budget;
        let mut live = live();
        live.kept.budget = Some(Budget::Tokens(500_000));
        live.kept.used_tokens = Some(120_000);
        live.spent(Usage {
            output_tokens: 30_000,
            ..Usage::default()
        });
        let turn = live.begin("go", Vec::new()).expect("a turn begins");
        assert_eq!(turn.before.budget, Some(Budget::Tokens(500_000)));
        assert_eq!(turn.before.spent.tokens, 150_000);
    }

    #[test]
    fn at_a_spent_budget_nothing_beside_the_turns_is_paid_either() {
        let mut live = live();
        live.kept.budget = Some(glut_app::budget::Budget::Tokens(100_000));
        live.kept.used_tokens = Some(100_000);
        live.compact();
        live.write_handoff();
        assert!(!live.busy(), "neither began");
        assert!(
            live.budget_spent()
                .is_some_and(|said| said.contains("100k"))
        );
    }

    #[test]
    fn a_switch_after_a_turn_is_awaited_only_where_a_message_goes_on_after_it() {
        let mut live = live();
        assert!(!live.still_works());
        live.work(Work::Switching);
        assert!(!live.still_works(), "the turn is over");
        live.wait("and then".into(), Vec::new());
        assert!(live.still_works(), "it goes after the switch");
        live.frees(None, false);
        assert!(
            !live.still_works(),
            "the turn failed: it waits for the owner's word"
        );
        live.work = Some(Work::Compacting);
        assert!(live.still_works());
    }

    #[test]
    fn a_turn_tells_the_pill_its_speed_and_the_caches_warmth() {
        let (parts, engine) = session::for_tests();
        let (reports, inbox) = mpsc::unbounded_channel();
        let inbox = Arc::new(tokio::sync::Mutex::new(inbox));
        let mut live = Live::new(Wanted::new(full("/tmp")), parts, engine, reports, inbox);
        live.event(&Event::Started {
            model: "m".into(),
            cwd: String::new(),
            tools: Vec::new(),
            prices: None,
        });
        live.event(&Event::TextDelta {
            turn: 1,
            text: "an answer streaming".into(),
        });
        std::thread::sleep(Duration::from_millis(120));
        live.event(&Event::Usage {
            turn: 1,
            input_tokens: 1_000,
            cached_input_tokens: 800,
            output_tokens: 40,
        });
        live.ended(None, Vec::new());
        assert_eq!(live.context_used, 1_000);
        assert!(live.meter.last_rate().is_some(), "the speed of the turn");
        assert!(live.cache_seen);
        assert!(live.warm_until.is_some_and(|until| until > Instant::now()));
    }

    #[test]
    fn a_resting_sessions_cache_is_kept_until_its_next_turn_or_the_owners_off() {
        let home = std::env::temp_dir().join(format!("glut-gui-warm-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        std::fs::create_dir_all(&home).expect("a home");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        let (mut parts, engine) = session::for_tests();
        parts.home = home.clone();
        let (reports, inbox) = mpsc::unbounded_channel();
        let inbox = Arc::new(tokio::sync::Mutex::new(inbox));
        let mut live = Live::new(Wanted::new(home.clone()), parts, engine, reports, inbox);
        let answers = |live: &mut Live, reason| {
            let outcome = RunOutcome {
                reason,
                answer: Some("ok".into()),
                turns: 1,
                usage: Usage::default(),
                refusals: 0,
                warm: Some(glut::Warm {
                    length: 1,
                    tools: Vec::new(),
                }),
                prepared: None,
            };
            let conversation = vec![Message::user("hi"), Message::user("ok")];
            live.take(Report::Done(outcome, conversation));
            live.keep_warm(&runtime.handle().clone());
        };
        answers(&mut live, FinishReason::Cancelled);
        assert!(!live.is_kept_warm(), "a turn that broke off left nothing");
        answers(&mut live, FinishReason::Answered);
        assert!(live.is_kept_warm() && live.warm_until.is_none());
        let read = Usage {
            input_tokens: 9_000,
            cached_input_tokens: 8_900,
            output_tokens: 0,
        };
        live.take(Report::Warmed(Ok(read)));
        assert_eq!(live.usage.input_tokens, 9_000, "it is paid for");
        assert!(live.cache_seen && live.warm_until.is_some());
        assert!(live.begin("next", Vec::new()).is_some());
        assert!(!live.is_kept_warm(), "the turn reads it itself");
        answers(&mut live, FinishReason::Answered);
        assert!(live.is_kept_warm());
        prefs::set_cache(&home, warm::CacheMode::Off).expect("kept");
        live.cache_changed();
        assert!(!live.is_kept_warm());
        answers(&mut live, FinishReason::Answered);
        assert!(!live.is_kept_warm(), "off keeps nothing");
        live.take(Report::Warmed(Err("401".into())));
        assert!(matches!(
            live.talk.said.last(),
            Some(crate::talk::Said::Note { .. })
        ));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_summary_made_in_a_pause_waits_for_the_next_turn_and_is_none_of_another_conversation() {
        let mut live = live();
        let whole = vec![Message::user("one"), Message::user("two")];
        let made = || glut::compact::Compacted {
            conversation: vec![Message::user("summary"), Message::user("two")],
            usage: Usage {
                output_tokens: 300,
                ..Usage::default()
            },
            replaced: 1,
            older: Vec::new(),
        };
        live.kept.conversation = vec![Message::user("something else")];
        live.take(Report::Rested(made(), 2));
        assert!(live.ahead.is_none() && live.usage.output_tokens == 300);
        live.kept.conversation.clone_from(&whole);
        live.take(Report::Rested(made(), 2));
        assert_eq!(live.kept.conversation, whole, "whole until the next turn");
        live.makes_way();
        assert_eq!(live.kept.conversation, made().conversation);
        assert!(live.ahead.is_none());
    }

    #[test]
    fn a_provider_that_never_said_it_caches_has_no_warmth() {
        let (parts, engine) = session::for_tests();
        let (reports, inbox) = mpsc::unbounded_channel();
        let inbox = Arc::new(tokio::sync::Mutex::new(inbox));
        let mut live = Live::new(Wanted::new(full("/tmp")), parts, engine, reports, inbox);
        live.event(&Event::Usage {
            turn: 1,
            input_tokens: 1_000,
            cached_input_tokens: 0,
            output_tokens: 40,
        });
        live.ended(None, Vec::new());
        assert!(!live.cache_seen && live.warm_until.is_none());
    }

    /// `path` with the drive in front that Windows calls a path whole by.
    pub(crate) fn full(path: &str) -> PathBuf {
        std::path::absolute(path).expect("a path")
    }

    pub(crate) fn live() -> Live {
        let (parts, engine) = session::for_tests();
        let (reports, inbox) = mpsc::unbounded_channel();
        let inbox = Arc::new(tokio::sync::Mutex::new(inbox));
        Live::new(Wanted::new(full("/tmp")), parts, engine, reports, inbox)
    }

    pub(crate) fn asked(
        tool: &str,
        target: &str,
    ) -> (
        AskRequest,
        oneshot::Receiver<Answer>,
        oneshot::Sender<Answer>,
    ) {
        let (reply, answer) = oneshot::channel();
        let request = AskRequest {
            tool: tool.into(),
            target: target.into(),
            scopes: vec!["cargo test *".into()],
            from: None,
            plugin: None,
            keychain: false,
            unsandboxed: false,
            note: None,
        };
        (request, answer, reply)
    }

    #[test]
    fn questions_wait_in_turn_and_the_card_answers_the_first() {
        let mut live = live();
        let (first, first_answer, reply) = asked("bash", "cargo test");
        assert_eq!(live.take(Report::Ask(first, reply)), After::Nothing);
        let (second, mut second_answer, reply) = asked("bash", "cargo build");
        live.take(Report::Ask(second, reply));
        assert_eq!(live.asks.all().len(), 2);
        assert!(live.answer(Answer::AllowWithin(0)));
        assert_eq!(
            first_answer.blocking_recv().ok(),
            Some(Answer::AllowWithin(0))
        );
        assert!(second_answer.try_recv().is_err(), "the second still waits");
        assert_eq!(
            live.asks
                .first()
                .and_then(asks::Open::gate)
                .map(|gate| gate.request.target.as_str()),
            Some("cargo build")
        );
        assert!(
            !live.asks.all()[0].settle.settled(),
            "the next card stands anew"
        );
    }

    #[test]
    fn a_turn_that_ends_takes_its_questions_along_and_a_called_off_one_goes() {
        let mut live = live();
        let (request, own, reply) = asked("bash", "cargo test");
        live.take(Report::Ask(request, reply));
        // The team's work is offered beside the turn, by Glut itself.
        let (request, answer, reply) = asked("take_work", "the team's work");
        live.take(Report::Ask(request, reply));
        // The gate that asked goes with the turn.
        drop(own);
        live.ended(None, Vec::new());
        let left = live.asks.first().and_then(asks::Open::gate);
        assert_eq!(
            left.map(|gate| gate.request.tool.as_str()),
            Some("take_work")
        );
        assert!(live.answer(Answer::Allow));
        assert_eq!(answer.blocking_recv().ok(), Some(Answer::Allow));
        assert!(live.asks.is_empty());
        let (request, answer, reply) = asked("bash", "cargo test");
        live.take(Report::Ask(request, reply));
        drop(answer);
        live.take(Report::Editor("x".into()));
        assert!(live.asks.is_empty(), "nobody waits for it");
    }

    #[test]
    fn details_show_the_plan_offered_and_glut_files_whole_cleaned() {
        let mut live = live();
        live.event(&Event::ToolCall {
            turn: 1,
            id: "c".into(),
            name: glut::planning::EXIT_PLAN.into(),
            arguments: r#"{"plan":"1. read\n2. write\u202e"}"#.into(),
        });
        live.event(&Event::ToolCall {
            turn: 1,
            id: "d".into(),
            name: glut::planning::EXIT_PLAN.into(),
            arguments: r#"{"plan":"another one"}"#.into(),
        });
        let target = format!(
            "{} (then mode acceptEdits)",
            glut::planning::asked_as("1. read\n2. write\u{202e}")
        );
        let (request, _answer, reply) = asked(glut::planning::EXIT_PLAN, &target);
        live.take(Report::Ask(request, reply));
        let Some(Details::Plan(text)) = live.asks.all()[0].details() else {
            panic!("the plan whole");
        };
        assert!(
            text.contains("2. write\u{202e}"),
            "whole: what draws as nothing is named as it is drawn — {text:?}"
        );
        let (request, _answer, reply) = asked(glut::tools::glut_files::NAME, "settings.json\n{}");
        live.take(Report::Ask(request, reply));
        assert!(matches!(
            live.asks.all()[1].details(),
            Some(Details::Whole { .. })
        ));
        let (request, _answer, reply) = asked("bash", "ls");
        live.take(Report::Ask(request, reply));
        assert!(live.asks.all()[2].details().is_none());
    }

    /// A scratch home of its own for each test.
    fn scratch(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("glut-gui-{name}-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("a scratch home");
        home
    }

    fn save(home: &Path, kept: &store::Session, count: u64, written: &Arc<Mutex<u64>>) -> Save {
        Save {
            kept: kept.clone(),
            home: home.to_path_buf(),
            count,
            written: Arc::clone(written),
        }
    }

    #[test]
    fn an_older_save_coming_later_does_not_overwrite_a_newer() {
        let home = scratch("saves");
        let mut kept = store::Session::new(&home, "p", "m");
        kept.conversation.push(Message::user("first"));
        let written = Arc::new(Mutex::new(0));
        let older = save(&home, &kept, 1, &written);
        kept.conversation.push(Message::user("second"));
        let newer = save(&home, &kept, 2, &written);
        newer.write().expect("written");
        older.write().expect("skipped");
        let on_disk = store::Session::load(&home, &kept.id).expect("kept");
        assert_eq!(on_disk.conversation.len(), 2);
        let _ = std::fs::remove_dir_all(&home);
    }
}
