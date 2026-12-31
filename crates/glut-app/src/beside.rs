//! The subagents a session runs beside its turns (#135), the same in every surface: Glut's library asks for one
//! ([`glut::SubagentHost`]), here it runs on a task of its own with the model and the tools of the turn that asked, its
//! steps going where the turn's go. What came back while no turn runs begins one by itself ([`Beside::due_at`],
//! [`crate::session::TurnInput::Returned`]), where the surface is free for it: no word of the owner's.
//!
//! One that changes files works in a copy of the repository of its own, where the session can have one ([`copies`]);
//! what it left there waits for its model's `take_work` ([`Beside::untaken`]).
//!
//! What they spend reaches the surface as the turn's own does, through their events, and is counted there: nothing of
//! it is told a second time.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use glut::background::{Ended, JOB_ENDED, Kept, RETURNED, Subagent, SubagentHost};
use glut::{Background, Cancel, EndedJob, Event, EventSink, FinishReason, Message};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use self::copies::{Copies, Folder};
use crate::own_copy::Copy;
use crate::session::{Engine, Parts, Report};
use crate::{text, texts};

mod copies;
#[cfg(test)]
mod copies_tests;
#[cfg(any(test, feature = "testing"))]
#[doc(hidden)]
pub mod testing;

pub use copies::Untaken;

/// How long the turn that answers begin waits after the last came back: those that end together go together.
const GATHER: Duration = Duration::from_millis(600);

/// How long a session that closes waits for its subagents' commands to end.
pub const CLOSING: Duration = Duration::from_secs(3);

/// The most columns of a subagent's name where several are named.
const NAME_COLUMNS: usize = 40;

/// The most turns in a row that the ends of background jobs begin: such a turn may start the next job, and would else
/// go on for ever. From there on a job's end waits for the owner's next message.
const MOST_BY_JOBS: u32 = 10;

/// The most columns of a command in [`job_line`].
const COMMAND_COLUMNS: usize = 80;

/// A subagent at work, as the owner sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worker {
    /// Its number in the conversation, as the model knows it.
    pub number: u64,
    /// The `task` call that asked for it. A provider may give the id again in a later turn: by its number a subagent is
    /// known.
    pub task: String,
    /// What it does, in its model's words.
    pub label: String,
    /// The named agent it runs as.
    pub agent: Option<String>,
    pub since: Instant,
    /// It has begun: until then it waits for one of the places.
    pub works: bool,
    /// It changes files, in a copy of the repository of its own.
    pub in_copy: bool,
}

/// What became of a subagent, for the screen ([`Report::Beside`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Began(Worker),
    /// What subagent `number` did: an [`Event::Sub`], whose `task` is [`key`]'s — no call's id.
    Did {
        number: u64,
        /// In a copy of its own: the paths of its files are no files of the session's.
        in_copy: bool,
        event: Event,
    },
    /// `awaited`: its call waited for it, so the turn has the answer.
    Ended {
        worker: Worker,
        reason: FinishReason,
        /// Its last words, for the screen, masked as the model reads them.
        answer: Option<String>,
        awaited: bool,
    },
    /// Not one of them: a command the turns left running in the background ended by itself.
    JobEnded(EndedJob),
}

/// How a subagent's name begins that works beside the turns, among names that are calls' ids.
pub const KEY: char = '#';

/// How the steps of subagent `number` name it.
pub fn key(number: u64) -> String {
    format!("{KEY}{number}")
}

/// How what a subagent changed in its copy is called, before its number.
const WORK: &str = "subagent-";

/// What `take_work` calls the work of subagent `number`.
pub fn name_of(number: u64) -> String {
    format!("{WORK}{number}")
}

/// The subagent whose work `name` is; `None`: it names none.
pub fn numbered(name: &str) -> Option<u64> {
    let number = name.strip_prefix(WORK)?.parse().ok()?;
    // Written one way only: `subagent-03` is another name.
    (name_of(number) == name).then_some(number)
}

/// Whether `name` is kept for subagents' work: a helper called so could not be told from one.
pub fn is_reserved(name: &str) -> bool {
    let rest = name.strip_prefix(WORK);
    rest.is_some_and(|rest| rest.bytes().all(|byte| byte.is_ascii_digit()))
}

/// One conversation's subagents. Another conversation — `/clear`, another session, a rewind — gets another one.
#[derive(Clone)]
pub struct Beside {
    background: Background,
    hands: Arc<Hands>,
}

struct Hands {
    me: Weak<Hands>,
    /// The conversation's own mark in this process ([`Beside::talk`]).
    talk: u64,
    parts: Arc<Parts>,
    reports: mpsc::UnboundedSender<Report>,
    /// Whether copies can be made of it.
    folder: Folder,
    state: Mutex<State>,
}

struct State {
    /// The last turn's: one that begins now answers on it.
    engine: Engine,
    at_work: BTreeMap<u64, Hand>,
    copies: Copies,
    /// When the last one came back.
    back: Option<Instant>,
    /// Nothing begins by itself until the owner speaks or another one is back: the last turn went wrong, or the owner
    /// stopped it.
    rests: bool,
    /// How many turns the ends of background jobs began since the owner's last message ([`MOST_BY_JOBS`]).
    by_jobs: u32,
    /// The jobs that ended while a loop ran: its next round learns of them, or the owner's next message brings them
    /// along — a turn of their own would be paid past the loop's limits.
    looped: Vec<usize>,
    /// The conversation is closed: none starts, and none of its steps is told any more.
    over: bool,
}

struct Hand {
    worker: Worker,
    cancel: Cancel,
    task: JoinHandle<()>,
}

impl Beside {
    /// [`Self::new`] where the session's host lets its subagents run on ([`crate::host::Host::beside`]).
    pub fn of(
        parts: &Arc<Parts>,
        engine: &Engine,
        reports: &mpsc::UnboundedSender<Report>,
        kept: Kept,
    ) -> Option<Self> {
        let runs_on = parts.host.beside();
        runs_on.then(|| Self::new(Arc::clone(parts), engine.clone(), reports.clone(), kept))
    }

    /// The subagents of a conversation: a new one's (`Kept::default()`), or one's opened again, as it was `kept`.
    pub fn new(
        parts: Arc<Parts>,
        engine: Engine,
        reports: mpsc::UnboundedSender<Report>,
        kept: Kept,
    ) -> Self {
        let hands = Hands::new(parts, engine, reports, Folder::default(), false);
        let host: Arc<dyn SubagentHost> = Arc::clone(&hands) as _;
        let background = Background::reopened(host, kept);
        // What runs already was started in another conversation, which this one knows nothing of.
        background.jobs_after(hands.parts.tools.jobs_started());
        Self { background, hands }.hears_jobs()
    }

    /// Tells of the background jobs that end from here on.
    fn hears_jobs(self) -> Self {
        // Weak: the tools are the session's, and so is what listens to them.
        let hands = Arc::downgrade(&self.hands);
        let earlier = self.background.earlier_jobs();
        let listener = move |job: &EndedJob| {
            if let Some(hands) = hands.upgrade().filter(|_| job.number > earlier) {
                hands.job_ended(job);
            }
        };
        self.hands.parts.tools.on_job_end(Arc::new(listener));
        self
    }

    /// Whether something waits that a turn may begin for: an answer, or a job's end the model does not know.
    fn waits(&self, state: &State) -> bool {
        if self.background.waiting() > 0 {
            return true;
        }
        // An arena's model is done when it says so: its copy is compared and checked then, and changes no more.
        let parts = &self.hands.parts;
        if state.by_jobs >= MOST_BY_JOBS || parts.pane_link.is_contained() || parts.loop_link.on() {
            return false;
        }
        let ended = self.background.ended_jobs(&parts.tools);
        ended.iter().any(|job| !state.looped.contains(&job.number))
    }

    /// What a turn that begins now by itself is told first.
    pub fn returns(&self) -> &'static str {
        match self.background.waiting() {
            0 => JOB_ENDED,
            _ => RETURNED,
        }
    }

    /// [`Self::returns`] for the turn that does begin.
    pub(crate) fn begins(&self) -> &'static str {
        let first = self.returns();
        if first == JOB_ENDED {
            self.hands.state().by_jobs += 1;
        }
        first
    }

    /// The conversation's own mark in this process: a report that carries another one ([`Report::Beside`]) tells of a
    /// conversation that is closed.
    pub fn talk(&self) -> u64 {
        self.hands.talk
    }

    /// For the run of a turn on `engine`.
    pub(crate) async fn for_turn(&self, engine: &Engine) -> Background {
        self.hands.state().engine = engine.clone();
        if self.hands.may_give_copies() {
            self.hands.folder.look(&self.hands.parts).await;
        }
        self.background.clone()
    }

    /// The owner's own message begins a turn: how many may start counts anew, and what comes back may begin turns.
    pub(crate) fn owner_spoke(&self) {
        self.background.owners_turn();
        let mut state = self.hands.state();
        state.rests = false;
        state.by_jobs = 0;
    }

    /// A turn ended, `well` or not.
    pub(crate) fn turn_ended(&self, well: bool) {
        self.hands.state().rests = !well;
    }

    /// When what came back should begin a turn, where the session is free for one; past for one that is due. `None`:
    /// nothing waits, or not before the owner speaks.
    pub fn due_at(&self) -> Option<Instant> {
        let state = self.hands.state();
        if state.over || state.rests || !self.waits(&state) {
            return None;
        }
        Some(state.back.map_or_else(Instant::now, |back| back + GATHER))
    }

    /// Whether that is now.
    pub fn due(&self) -> bool {
        self.due_at().is_some_and(|at| at <= Instant::now())
    }

    /// Whether a turn is still to come by itself: subagents work, or something waits. Not for a job that runs: it may
    /// be a server, which runs on for good.
    pub fn awaits(&self) -> bool {
        let state = self.hands.state();
        self.background.running() > 0 || !state.rests && self.waits(&state)
    }

    /// How many work, or wait for a place.
    pub fn running(&self) -> usize {
        self.background.running()
    }

    /// How many answered, and no turn read it yet.
    pub fn unread(&self) -> usize {
        self.background.waiting()
    }

    /// What goes with the conversation if it closes now, in the owner's words: who works, by name, whose work in a copy
    /// nobody took over yet, and how many answers nobody read; `None` for nothing.
    pub fn named(&self) -> Option<String> {
        let untaken = self.untaken();
        let mut at_work = self.at_work();
        // One that ends just now stands in both.
        at_work.retain(|worker| untaken.iter().all(|left| left.number != worker.number));
        let name = |worker: &Worker| text::cut(&text::clean(&worker.label), NAME_COLUMNS);
        let mut names: Vec<String> = at_work.iter().map(name).collect();
        names.extend(untaken.iter().map(Untaken::named));
        let unread = self.unread() as u64;
        if unread > 0 {
            names.push(texts::t().beside_unread.of(unread));
        }
        (!names.is_empty()).then(|| text::listed(&names))
    }

    /// Those at work now, the first started first.
    pub fn at_work(&self) -> Vec<Worker> {
        let state = self.hands.state();
        state
            .at_work
            .values()
            .map(|hand| hand.worker.clone())
            .collect()
    }

    /// What subagents changed in copies of their own and nobody took over yet, the first started first.
    pub fn untaken(&self) -> Vec<Untaken> {
        self.hands.state().copies.untaken().cloned().collect()
    }

    /// What the owner reads of subagent `number`'s copy beside how it stands: that it works in one, or what is still to
    /// be taken from it; `None` where it has none.
    pub fn copy_said(&self, number: u64) -> Option<String> {
        let state = self.hands.state();
        let left = state.copies.untaken().find(|left| left.number == number);
        let works = || {
            state
                .at_work
                .get(&number)
                .filter(|hand| hand.worker.in_copy)
        };
        left.map(Untaken::said)
            .or_else(|| works().map(|_| tr!(beside_in_copy).to_owned()))
    }

    /// [`Self::copy_said`] of all together, for a line that says how many work; `None` where there is no copy.
    pub fn copies_said(&self) -> Option<String> {
        let state = self.hands.state();
        let at_work = state.at_work.len();
        let in_copies = state.at_work.values().filter(|hand| hand.worker.in_copy);
        let mut said = match (in_copies.count(), at_work) {
            (0, _) => Vec::new(),
            (1, 1) => vec![tr!(beside_in_copy).to_owned()],
            (n, _) => vec![texts::t().beside_in_copies.of(n as u64)],
        };
        let files: Vec<Option<usize>> = state.copies.untaken().map(|left| left.files).collect();
        if !files.is_empty() {
            said.push(copies::files_said(files.into_iter().sum()));
        }
        (!said.is_empty()).then(|| said.join(" · "))
    }

    /// The copy subagent `number` left its work in.
    ///
    /// # Errors
    ///
    /// Why there is none to take from, for the model.
    pub(crate) fn work_of(&self, number: u64) -> Result<Copy, String> {
        let state = self.hands.state();
        if let Some(copy) = state.copies.of(number) {
            return Ok(copy.clone());
        }
        let name = name_of(number);
        Err(if state.at_work.contains_key(&number) {
            format!("{name} is still working: take its work once it has answered")
        } else {
            format!(
                "there is no copy of {name}'s to take from: it changed nothing or only read, its work was taken \
                 already, or its copy went as the session was closed. Send a subagent anew if its work is missing"
            )
        })
    }

    /// The work of subagent `number` was taken: its copy goes, for it works no further.
    pub(crate) fn taken(&self, number: u64) {
        self.hands.state().copies.taken(number);
    }

    /// Calls off subagent `number`; its model is told with the next turn. `false`: it ended already.
    pub fn stop(&self, number: u64) -> bool {
        let state = self.hands.state();
        let hand = state.at_work.get(&number);
        hand.inspect(|hand| hand.cancel.cancel()).is_some()
    }

    /// Calls off every one, and says how many.
    pub fn stop_all(&self) -> usize {
        let state = self.hands.state();
        for hand in state.at_work.values() {
            hand.cancel.cancel();
        }
        state.at_work.len()
    }

    /// What is written with the conversation, whenever that is.
    pub fn kept(&self) -> Kept {
        self.background.kept()
    }

    /// The conversation closes: every one is called off, none of them is heard any more, and their copies go. The future
    /// ends once their commands did and the copies are gone, or after `most`.
    pub fn close(&self, most: Duration) -> impl Future<Output = ()> + Send + use<> {
        let (hands, copies): (Vec<Hand>, _) = {
            let mut state = self.hands.state();
            state.over = true;
            let hands = std::mem::take(&mut state.at_work);
            (
                hands.into_values().collect(),
                std::mem::take(&mut state.copies),
            )
        };
        let copies = copies.go();
        for hand in &hands {
            hand.cancel.cancel();
        }
        async move {
            let ended = async {
                for hand in hands {
                    let _ = hand.task.await;
                }
                copies.await;
            };
            let _ = tokio::time::timeout(most, ended).await;
        }
    }

    /// The subagents of `conversation`, which goes on from an earlier place of this one (a rewind): those at work are
    /// called off, since what they were asked may be gone. Their model is told of those whose call still stands, and what
    /// these answered already waits for the owner's next message; what they left in copies can still be taken.
    pub fn rewound(&self, conversation: &[Message]) -> Beside {
        let kept = within(&self.kept(), conversation);
        let copies = std::mem::take(&mut self.hands.state().copies).within(conversation);
        // Nobody waits for their commands to end here: a stop reaches them at once.
        drop(self.close(Duration::ZERO));
        let hands = Hands::new(
            Arc::clone(&self.hands.parts),
            self.hands.state().engine.clone(),
            self.hands.reports.clone(),
            self.hands.folder.clone(),
            true,
        );
        hands.state().copies = copies;
        let host: Arc<dyn SubagentHost> = Arc::clone(&hands) as _;
        Beside {
            background: self.background.rewound(host, kept),
            hands,
        }
        .hears_jobs()
    }
}

/// The owner's line on a background job that ended by itself, and below it each service of macOS it may have failed by.
pub fn job_line(job: &EndedJob) -> String {
    let command = text::clean(&job.command).replace('\n', " ");
    let mut line = tr!(
        job_ended,
        id = job.id,
        ending = text::clean(&job.ending),
        command = text::cut(&command, COMMAND_COLUMNS)
    );
    for missed in &job.missed {
        line.push('\n');
        line.push_str(&text::missed_service(missed));
    }
    line
}

/// What of `kept` belongs to `conversation`, a part of the one it was kept with: the subagents it still waits for, one
/// whose answer was told only after it among them. The numbers go on from all there were.
pub fn within(kept: &Kept, conversation: &[Message]) -> Kept {
    let mut within = Kept::default();
    within.last = kept.last;
    within.unanswered = glut::background::awaited_in(conversation);
    within
}

impl Hands {
    /// `rests`: nothing begins by itself before the owner speaks.
    fn new(
        parts: Arc<Parts>,
        engine: Engine,
        reports: mpsc::UnboundedSender<Report>,
        folder: Folder,
        rests: bool,
    ) -> Arc<Self> {
        static TALKS: AtomicU64 = AtomicU64::new(0);
        Arc::new_cyclic(|me| Hands {
            me: me.clone(),
            talk: TALKS.fetch_add(1, Ordering::Relaxed),
            parts,
            reports,
            folder,
            state: Mutex::new(State {
                engine,
                at_work: BTreeMap::new(),
                copies: Copies::default(),
                back: None,
                rests,
                by_jobs: 0,
                looped: Vec::new(),
                over: false,
            }),
        })
    }

    fn tells(&self, step: Step) {
        let _ = self.reports.send(Report::Beside(self.talk, step));
    }

    /// A background job ended. Where the owner stopped the last turn, or it went wrong, that begins none: they speak
    /// first.
    fn job_ended(&self, job: &EndedJob) {
        let mut state = self.state();
        if state.over {
            return;
        }
        state.back = Some(Instant::now());
        if self.parts.loop_link.on() {
            state.looped.push(job.number);
        }
        drop(state);
        self.tells(Step::JobEnded(job.clone()));
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl SubagentHost for Hands {
    fn copies(&self) -> bool {
        self.gives_copies()
    }

    fn start(&self, subagent: Subagent) -> Result<(), String> {
        let closing = || "the session is closing: no subagent starts any more".to_owned();
        let me = self.me.upgrade().ok_or_else(closing)?;
        // Held until it stands in the list: it may end at once.
        let mut state = self.state();
        if state.over {
            return Err(closing());
        }
        let worker = Worker {
            number: subagent.number(),
            task: subagent.id().to_owned(),
            label: subagent.label().to_owned(),
            agent: subagent.agent().map(str::to_owned),
            since: Instant::now(),
            works: false,
            in_copy: subagent.edits(),
        };
        let in_copy = worker.in_copy;
        let cancel = subagent.cancel();
        let engine = state.engine.clone();
        let number = worker.number;
        let end = End {
            hands: Arc::clone(&me),
            number,
            reason: FinishReason::Failed,
            answer: None,
            awaited: false,
        };
        let task = tokio::spawn(async move {
            let mut told = Told {
                number,
                in_copy,
                hands: Arc::clone(&me),
                began: false,
            };
            let ended = if in_copy {
                me.run_in_a_copy(subagent, &engine, &mut told).await
            } else {
                let (model, tools) = (engine.model.as_ref(), &me.parts.tools);
                subagent.run(model, tools, &mut told).await
            };
            end.well(ended);
        });
        self.tells(Step::Began(worker.clone()));
        state.at_work.insert(
            number,
            Hand {
                worker,
                cancel,
                task,
            },
        );
        Ok(())
    }
}

/// The end of one, told on every way out of its task, a panic's too.
struct End {
    hands: Arc<Hands>,
    number: u64,
    reason: FinishReason,
    answer: Option<String>,
    awaited: bool,
}

impl End {
    /// It came to its end by itself.
    fn well(mut self, ended: Ended) {
        self.reason = ended.outcome.reason;
        // As a call's result is: a key it read stands on no screen either.
        let masks = self.hands.parts.config.masks.as_ref();
        self.answer = ended.outcome.answer.map(|answer| match masks {
            Some(masks) => masks.mask(&answer, "task").text,
            None => answer,
        });
        self.awaited = ended.awaited;
    }
}

impl Drop for End {
    fn drop(&mut self) {
        let mut state = self.hands.state();
        // Closed meanwhile: nobody listens.
        let Some(hand) = state.at_work.remove(&self.number) else {
            return;
        };
        if !self.awaited && self.reason != FinishReason::Cancelled {
            state.back = Some(Instant::now());
            state.rests = false;
        }
        drop(state);
        self.hands.tells(Step::Ended {
            worker: hand.worker,
            reason: self.reason,
            answer: self.answer.take(),
            awaited: self.awaited,
        });
    }
}

/// A subagent's steps, told while its conversation is open: to the log and the host as the session's own, to the screen
/// with its number.
struct Told {
    hands: Arc<Hands>,
    number: u64,
    in_copy: bool,
    began: bool,
}

impl EventSink for Told {
    fn emit(&mut self, event: Event) {
        let mut state = self.hands.state();
        if state.over {
            return;
        }
        if !std::mem::replace(&mut self.began, true)
            && let Some(hand) = state.at_work.get_mut(&self.number)
        {
            hand.worker.works = true;
        }
        drop(state);
        self.hands.parts.log.event(&event);
        self.hands.parts.host.event(&event);
        let event = match event {
            Event::Sub { depth, event, .. } => Event::Sub {
                depth,
                task: Some(key(self.number)),
                event,
            },
            other => other,
        };
        self.hands.tells(Step::Did {
            number: self.number,
            in_copy: self.in_copy,
            event,
        });
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use glut::RunOutcome;
    use glut::permissions::Mode;
    use tokio::sync::mpsc::UnboundedReceiver;

    use super::testing::{Script, leaves_running, says, sends};
    use super::*;
    use crate::session::{self, Before, TurnInput};

    /// What only hangs takes: Windows on a busy machine takes a minute for a few commands in the sandbox.
    const HANGS: Duration = Duration::from_secs(180);

    /// A session on `script`.
    pub(super) struct Talk {
        pub(super) parts: Arc<Parts>,
        engine: Engine,
        pub(super) beside: Beside,
        send: mpsc::UnboundedSender<Report>,
        heard: UnboundedReceiver<Report>,
        pub(super) conversation: Vec<Message>,
        pub(super) steps: Vec<Step>,
        /// How many usages the subagents told.
        paid: usize,
        /// Who asked the owner, who says yes to everything.
        pub(super) asked: Vec<Option<String>>,
    }

    impl Talk {
        async fn new(script: Script) -> Self {
            Self::with(script, |_| {}).await
        }

        async fn with(script: Script, change: impl FnOnce(&mut Parts)) -> Self {
            let mut made = testing::session(script).await;
            change(&mut made.0);
            Self::of(made)
        }

        /// A session that may lead, in a repository of its own ([`testing::in_a_repository`]).
        pub(super) async fn in_a_repository(name: &str, script: Script) -> Self {
            let mut made = testing::session(script).await;
            let (mode, allowed) = (Mode::AcceptEdits, ["task", "Bash"]);
            testing::in_a_repository(name, &mut made.0, &made.2, mode, &allowed).await;
            Self::of(made)
        }

        pub(super) fn of(made: testing::Made) -> Self {
            let (parts, engine, send, heard) = made;
            let parts = Arc::new(parts);
            let beside = Beside::new(
                Arc::clone(&parts),
                engine.clone(),
                send.clone(),
                Kept::default(),
            );
            Talk {
                parts,
                engine,
                beside,
                send,
                heard,
                conversation: Vec::new(),
                steps: Vec::new(),
                paid: 0,
                asked: Vec::new(),
            }
        }

        pub(super) async fn turn(&mut self, prompt: &str) -> RunOutcome {
            self.begins(TurnInput::Message(prompt.into(), Vec::new()))
                .await
        }

        async fn begins(&mut self, input: TurnInput) -> RunOutcome {
            session::turn(
                Arc::clone(&self.parts),
                self.engine.clone(),
                Before {
                    session: "s".into(),
                    conversation: std::mem::take(&mut self.conversation),
                    todos: Vec::new(),
                    nudge: false,
                    remind: false,
                    steps: 20,
                    rules: Vec::new(),
                    lsp: false,
                    budget: None,
                    spent: Default::default(),
                    beside: Some(self.beside.clone()),
                },
                input,
                Cancel::new(),
                glut::Inbox::default(),
                self.send.clone(),
            );
            loop {
                match self.heard.recv().await.unwrap() {
                    Report::Done(outcome, conversation) => {
                        self.conversation = conversation;
                        let well = outcome.reason == FinishReason::Answered;
                        self.beside.turn_ended(well);
                        return outcome;
                    }
                    other => self.hears(other),
                }
            }
        }

        fn hears(&mut self, report: Report) {
            match report {
                Report::Beside(_, Step::Did { event, .. }) => {
                    let Event::Sub { task, event, .. } = event else {
                        panic!("a subagent's step stands in one: {event:?}")
                    };
                    assert!(task.is_some_and(|task| task.starts_with('#')));
                    self.paid += usize::from(matches!(*event, Event::Usage { .. }));
                }
                Report::Beside(talk, step) => {
                    assert_eq!(talk, self.beside.talk());
                    self.steps.push(step);
                }
                Report::Ask(request, reply) => {
                    self.asked.push(request.from);
                    let _ = reply.send(glut::permissions::Answer::Allow);
                }
                _ => {}
            }
        }

        /// Until `done`, which takes a few seconds; only one that hangs takes [`HANGS`].
        pub(super) async fn until(&mut self, done: impl Fn(&Self) -> bool) {
            let began = Instant::now();
            while !done(self) {
                assert!(began.elapsed() < HANGS, "{:?}", self.steps);
                while let Ok(report) = self.heard.try_recv() {
                    self.hears(report);
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }

        pub(super) fn ended(&self) -> Vec<(u64, FinishReason)> {
            let ended = self.steps.iter().filter_map(|step| match step {
                Step::Ended { worker, reason, .. } => Some((worker.number, *reason)),
                _ => None,
            });
            ended.collect()
        }

        fn last(&self) -> &str {
            let last = self.conversation.last().unwrap();
            last.content.as_deref().unwrap_or_default()
        }
    }

    #[tokio::test]
    async fn a_job_that_ends_by_itself_begins_a_turn_but_not_for_ever() {
        let mut script = vec![
            (0, leaves_running("sleep 0.2; exit 3")),
            (0, says("Started.")),
        ];
        let nothing = if cfg!(windows) { "$null" } else { "true" };
        script.extend((0..20).flat_map(|_| [(0, leaves_running(nothing)), (0, says("Again."))]));
        let script = HashMap::from([("go", script)]);
        let mut talk = Talk::with(script, testing::with_shell).await;
        talk.turn("go").await;
        assert_eq!(talk.last(), "Started.");
        let ended = |talk: &Talk| {
            let ends = talk.steps.iter().filter_map(|step| match step {
                Step::JobEnded(job) => Some(job_line(job)),
                _ => None,
            });
            ends.collect::<Vec<_>>()
        };
        talk.until(|talk| talk.beside.due()).await;
        assert_eq!(
            ended(&talk),
            ["background job bg1 ended, exit code 3: sleep 0.2; exit 3"]
        );
        assert_eq!(talk.beside.returns(), JOB_ENDED);
        for turn in 1..=MOST_BY_JOBS {
            talk.until(|talk| talk.beside.due()).await;
            talk.begins(TurnInput::Returned).await;
            assert_eq!(talk.last(), "Again.", "{turn}");
        }
        let told = talk
            .conversation
            .iter()
            .filter_map(|m| m.content.as_deref());
        let told: Vec<&str> = told
            .filter(|text| text.contains("ended by itself"))
            .collect();
        assert!(
            told[0].starts_with(
                "[glut] Background job bg1 ended by itself, exit code 3: sleep 0.2; exit 3."
            ),
            "{told:?}"
        );
        // The turn started another: its end waits for the owner now.
        let all = MOST_BY_JOBS as usize + 1;
        talk.until(|talk| ended(talk).len() == all).await;
        tokio::time::sleep(GATHER).await;
        assert!(!talk.beside.due() && !talk.beside.awaits());
        // Their next message brings it along, and it is told once.
        talk.turn("go on").await;
        let last = format!("[glut] Background job bg{all} ended by itself");
        let told = |message: &&Message| {
            let text = message.content.as_deref();
            text.is_some_and(|text| text.starts_with(&last))
        };
        assert_eq!(talk.conversation.iter().filter(told).count(), 1);
    }

    /// A conversation on a shell that left `command` running, and nobody told of its end yet.
    async fn left_running(command: &str) -> Talk {
        let go = vec![(0, leaves_running(command)), (0, says("Started."))];
        let script = HashMap::from([("go", go)]);
        let mut talk = Talk::with(script, testing::with_shell).await;
        talk.turn("go").await;
        talk
    }

    fn jobs_told(talk: &Talk) -> usize {
        let ends = talk.steps.iter();
        ends.filter(|step| matches!(step, Step::JobEnded(_)))
            .count()
    }

    #[tokio::test]
    async fn a_job_that_ends_begins_no_turn_in_the_arena_nor_for_a_loop_that_is_over() {
        let mut talk = left_running("sleep 0.3").await;
        talk.parts.pane_link.contain();
        talk.until(|talk| jobs_told(talk) == 1).await;
        tokio::time::sleep(GATHER).await;
        assert!(!talk.beside.due() && !talk.beside.awaits());

        let mut talk = left_running("sleep 0.3").await;
        talk.parts.loop_link.start_for_tests();
        talk.until(|talk| jobs_told(talk) == 1).await;
        talk.parts.loop_link.stop();
        tokio::time::sleep(GATHER).await;
        assert!(!talk.beside.due() && !talk.beside.awaits());
        assert_eq!(talk.parts.tools.ended_jobs().len(), 1, "told with the next");
    }

    #[tokio::test]
    async fn a_jobs_end_waits_for_the_owner_after_a_turn_that_went_wrong_and_is_none_of_the_next_conversations()
     {
        let mut talk = left_running("sleep 0.3").await;
        talk.beside.turn_ended(false);
        talk.until(|talk| jobs_told(talk) == 1).await;
        tokio::time::sleep(GATHER).await;
        assert!(!talk.beside.due() && !talk.beside.awaits());
        talk.beside.owner_spoke();
        assert!(talk.beside.due());

        // `/clear`: another conversation on the same tools hears nothing of what this one started, ended or not.
        talk.conversation.clear();
        let (parts, engine) = (Arc::clone(&talk.parts), talk.engine.clone());
        let next = Beside::new(parts, engine, talk.send.clone(), Kept::default());
        assert_eq!(talk.parts.tools.ended_jobs().len(), 1);
        assert!(!next.due() && !next.awaits());
    }

    #[tokio::test]
    async fn what_subagents_answer_after_the_turn_begins_one_together() {
        let mut talk = Talk::new(HashMap::from([
            (
                "go",
                vec![
                    (0, sends(&["A", "B"])),
                    (0, says("Started.")),
                    (0, says("Both.")),
                ],
            ),
            ("A", vec![(150, says("answer A"))]),
            ("B", vec![(250, says("answer B"))]),
        ]))
        .await;
        assert_eq!(talk.turn("go").await.answer.as_deref(), Some("Started."));
        assert_eq!(talk.beside.at_work().len(), 2);
        assert!(talk.beside.awaits() && !talk.beside.due());
        assert_eq!(talk.beside.kept().unanswered.len(), 2);
        talk.until(|talk| talk.ended().len() == 1).await;
        assert!(!talk.beside.due(), "the other may be back in a moment");
        talk.until(|talk| talk.beside.due()).await;
        assert_eq!(talk.ended().len(), 2, "and is");
        assert_eq!(talk.paid, 2, "each told what it used");
        let outcome = talk.begins(TurnInput::Returned).await;
        assert_eq!(outcome.answer.as_deref(), Some("Both."));
        let told: Vec<_> = talk
            .conversation
            .iter()
            .filter_map(|m| m.content.as_deref())
            .collect();
        assert!(
            ["answer A", "answer B"]
                .iter()
                .all(|answer| told.iter().any(|m| m.contains(answer)))
        );
        assert!(!talk.beside.awaits() && !talk.beside.due());
        assert!(talk.beside.kept().unanswered.is_empty());
    }

    /// A provider that fails must not be asked again and again by turns that begin by themselves.
    #[tokio::test]
    async fn after_a_turn_that_went_wrong_nothing_begins_until_the_owner_speaks_or_another_is_back()
    {
        let mut talk = Talk::new(HashMap::from([
            ("go", vec![(0, sends(&["A", "B"])), (0, says("Started."))]),
            ("A", vec![(0, says("answer A"))]),
            ("B", vec![(1_200, says("answer B"))]),
        ]))
        .await;
        talk.turn("go").await;
        talk.until(|talk| talk.beside.due()).await;
        talk.beside.turn_ended(false);
        assert!(!talk.beside.due());
        talk.until(|talk| talk.ended().len() == 2).await;
        talk.until(|talk| talk.beside.due()).await;
        talk.beside.turn_ended(false);
        assert!(!talk.beside.due());
        talk.beside.owner_spoke();
        assert!(talk.beside.due());
    }

    #[tokio::test]
    async fn the_owner_stops_one_or_all_and_a_closed_conversation_hears_nothing_more() {
        let mut talk = Talk::new(HashMap::from([
            (
                "go",
                vec![(0, sends(&["A", "B", "C"])), (0, says("Started."))],
            ),
            ("A", vec![(9_000, says("never"))]),
            ("B", vec![(9_000, says("never"))]),
            ("C", vec![(9_000, says("never"))]),
        ]))
        .await;
        talk.turn("go").await;
        talk.until(|talk| talk.beside.at_work().iter().all(|worker| worker.works))
            .await;
        assert!(talk.beside.stop(2) && !talk.beside.stop(9));
        talk.until(|talk| talk.ended().len() == 1).await;
        assert_eq!(talk.ended(), [(2, FinishReason::Cancelled)]);
        tokio::time::sleep(GATHER).await;
        assert!(!talk.beside.due(), "the owner knows it");
        let left: Vec<u64> = talk
            .beside
            .at_work()
            .iter()
            .map(|worker| worker.number)
            .collect();
        assert_eq!(left, [1, 3]);

        // A rewind to before the call: the new conversation knows none of them, but goes on counting.
        let rewound = talk.beside.rewound(&[]);
        assert_eq!(
            (rewound.kept().last, rewound.kept().unanswered.len()),
            (3, 0)
        );
        let whole = within(&talk.beside.kept(), &talk.conversation);
        assert_eq!(
            whole.unanswered.len(),
            3,
            "where the calls stand their model is told"
        );
        talk.until(|talk| talk.beside.background.running() == 0)
            .await;
        assert_eq!(talk.ended().len(), 1, "no step of a closed conversation");
        assert_eq!(talk.beside.stop_all(), 0);
    }

    /// What one answered is not lost with a rewind, a key in its last words is on no screen, and its steps carry its
    /// number: a provider may give a call's id again.
    #[tokio::test]
    async fn a_rewind_keeps_what_was_answered_and_the_owners_next_word_hands_it_on() {
        let key = "ghp_abcdefghijklmnopqrstuvwxyz0123456789";
        let mut talk = Talk::new(HashMap::from([
            (
                "go",
                vec![
                    (0, sends(&["A", "B"])),
                    (0, says("Started.")),
                    (0, says("I see.")),
                ],
            ),
            ("A", vec![(0, says(&format!("the key is {key}")))]),
            ("B", vec![(9_000, says("never"))]),
        ]))
        .await;
        talk.turn("go").await;
        talk.until(|talk| talk.ended().len() == 1).await;
        let answer = talk.steps.iter().find_map(|step| match step {
            Step::Ended { answer, .. } => answer.clone(),
            _ => None,
        });
        let answer = answer.unwrap();
        assert!(
            answer.starts_with("the key is ") && !answer.contains(key),
            "{answer}"
        );
        assert_eq!(talk.beside.unread(), 1);
        assert_eq!(
            talk.beside.named().as_deref(),
            Some("do B and 1 answer nobody read yet")
        );
        let before = talk.beside.talk();
        talk.beside = talk.beside.rewound(&talk.conversation);
        assert_ne!(talk.beside.talk(), before);
        assert_eq!((talk.beside.unread(), talk.beside.running()), (1, 0));
        assert!(
            !talk.beside.due() && !talk.beside.awaits(),
            "the owner speaks first"
        );
        talk.turn("and now?").await;
        let told: Vec<_> = talk
            .conversation
            .iter()
            .filter_map(|m| m.content.as_deref())
            .collect();
        assert!(told.iter().any(|text| text.contains("the key is ")));
        assert!(
            told.iter()
                .any(|text| text.contains("(\"do B\") is gone") && text.contains("went back"))
        );
        assert!(!talk.beside.awaits() && talk.beside.named().is_none());
    }

    /// Kept with the session, opened again: its model is told in the next turn that they are gone.
    #[tokio::test]
    async fn a_session_opened_again_tells_of_those_that_went_with_it() {
        let mut talk = Talk::new(HashMap::from([
            (
                "go",
                vec![
                    (0, sends(&["A"])),
                    (0, says("Started.")),
                    (0, says("I see.")),
                ],
            ),
            ("A", vec![(9_000, says("never"))]),
        ]))
        .await;
        talk.turn("go").await;
        let mut kept = crate::store::Session::new(std::path::Path::new("/tmp"), "p", "m");
        kept.beside = talk.beside.kept();
        let kept: crate::store::Session =
            serde_json::from_value(serde_json::to_value(&kept).unwrap()).unwrap();
        talk.beside.close(CLOSING).await;
        assert_eq!(kept.beside.unanswered.len(), 1);
        talk.beside = Beside::new(
            Arc::clone(&talk.parts),
            talk.engine.clone(),
            talk.send.clone(),
            kept.beside,
        );
        assert!(!talk.beside.due(), "no turn for that alone");
        talk.turn("and now?").await;
        assert_eq!(talk.last(), "I see.");
        let told = talk
            .conversation
            .iter()
            .filter_map(|m| m.content.as_deref());
        assert!(
            told.into_iter()
                .any(|text| text.starts_with("[glut] Subagent 1"))
        );
    }
}
