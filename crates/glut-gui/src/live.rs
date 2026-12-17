//! A running session of the window, apart from its drawing: the session's reports taken one by one, the owner's
//! message turned into a turn, the session kept on disk in order, and its end when the window goes — as `glut acp`
//! and the terminal keep theirs (`crates/glut-tui/src/acp/mod.rs`, `app.rs`).

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glut::config::Prices;
use glut::permissions::{Answer, AskRequest};
use glut::{Ahead, Cancel, Event, FinishReason, Message, RunOutcome};
use glut_app::ask::{self, Settle};
use glut_app::held::{By, Held};
use glut_app::meter::Meter;
use glut_app::session::{self, Before, Engine, Parts, Report};
use glut_app::{diff, said, store, text, tr, warm};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};

use crate::talk::Talk;
use crate::texts::{fill, t};

/// The most characters of an asked call's target in the note that it was refused.
const ASKED_CHARS: usize = 80;
/// How long a turn under way may take to end when the window goes, so its conversation is kept (as `glut acp`).
const ENDING_GRACE: Duration = Duration::from_secs(5);
/// How long a session just left is waited for, to be opened again or deleted: its grace, and its last writing.
pub const ENDING_WAIT: Duration = Duration::from_secs(8);
/// How often the window, going, looks whether the turn has ended.
pub const ENDING_LOOK: Duration = Duration::from_millis(20);
/// What a question for other panes is answered: the window has none yet.
const NO_PANES: &str = "Glut's window has no panes of other agents yet";

/// The session's reports, shared by the task that carries them into the window and the window's end, which takes
/// what is left once that task is gone.
pub type Inbox = Arc<tokio::sync::Mutex<mpsc::UnboundedReceiver<Report>>>;

/// The most characters of a text Details shows whole; a longer one keeps its head and tail.
const WHOLE_CHARS: usize = 200_000;

/// A question of the gate the window shows, oldest first: the card answers the first.
pub struct OpenAsk {
    /// Which question of the session it is, counted from 1: what Details keeps of one is never the next one's.
    pub number: u64,
    pub request: AskRequest,
    /// The gate's reason in one bounded line (`ask::why`).
    pub why: Option<String>,
    reply: oneshot::Sender<Answer>,
    /// Since when the card stands before the owner: drawn first, or drawn again in a window back in front.
    pub settle: Settle,
    /// What the Details slab shows beside it: the change an edit would make, the plan, Glut's own file whole.
    pub details: Option<Details>,
}

/// What the Details slab shows of a question.
pub enum Details {
    /// An edit's change: the file (cleaned), whether it is new, its lines with the unchanged ones folded.
    Change {
        path: String,
        new_file: bool,
        pieces: Arc<[diff::Piece]>,
    },
    /// A text whole: the plan asked about, Glut's own file as it would be written. Cleaned.
    Whole { title: String, text: String },
}

/// A session the window is to open.
pub struct Wanted {
    pub folder: PathBuf,
    /// A kept session to go on with, the lock on it, and its conversation as it went; a new one without.
    pub kept: Option<Box<store::Session>>,
    pub held: Option<Held>,
    pub talk: Talk,
}

impl Wanted {
    /// A new session in `folder`.
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            kept: None,
            held: None,
            talk: Talk::default(),
        }
    }

    /// The kept session `kept` gone on with in its folder.
    pub fn kept(kept: store::Session, held: Option<Held>) -> Self {
        Self {
            folder: kept.cwd.clone(),
            talk: Talk::of(&kept),
            kept: Some(Box::new(kept)),
            held,
        }
    }
}

/// A running session.
pub struct Live {
    pub folder: PathBuf,
    pub parts: Arc<Parts>,
    pub engine: Engine,
    pub kept: store::Session,
    pub talk: Talk,
    reports: mpsc::UnboundedSender<Report>,
    pub inbox: Inbox,
    /// The turn under way; `None` while the owner may write.
    pub cancel: Option<Cancel>,
    /// The prompt tokens of the last model call: the context the next one starts from.
    pub context_used: u64,
    /// The session's sums by turn, for the speed the model writes at (TUI10).
    pub meter: Meter,
    /// Whether the provider said it caches at all (T36e), and until when the cache holds after the last turn: the
    /// window keeps no cache warm while resting, so it lives the providers' common lifetime.
    pub cache_seen: bool,
    pub warm_until: Option<Instant>,
    /// The gate's open questions, the first on the card.
    pub asks: VecDeque<OpenAsk>,
    /// How many questions came up in this session.
    pub asked: u64,
    /// The plans the turn's `exit_plan` calls offered, whole: a question carries only its plan's head.
    offered_plans: Vec<String>,
    /// A summary the last turn made ahead (T63), put in before the next one where the conversation still fits it.
    ahead: Option<Ahead>,
    /// A subagent's own prices, by its task (T37a): its tokens are counted at them.
    sub_prices: HashMap<String, Prices>,
    /// How many times the session was handed to be kept, and the latest of them written: an older one coming later
    /// is not written over a newer.
    saves: u64,
    written: Arc<Mutex<u64>>,
    /// A message was sent since the session was last handed to be kept. One only read is not written again: its file
    /// says when it was last worked in.
    unkept: bool,
    /// The session held against another Glut opening it, once it has something to lose.
    held: Option<Held>,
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
        } = wanted;
        let kept = kept.map_or_else(
            || store::Session::new(&folder, &engine.provider, engine.model_name()),
            |kept| *kept,
        );
        let mut talk = talk;
        for note in &parts.notes {
            talk.note(text::clean(note));
        }
        Self {
            folder,
            parts: Arc::new(parts),
            engine,
            kept,
            talk,
            reports,
            inbox,
            cancel: None,
            context_used: 0,
            meter: Meter::default(),
            cache_seen: false,
            warm_until: None,
            asks: VecDeque::new(),
            asked: 0,
            offered_plans: Vec::new(),
            ahead: None,
            sub_prices: HashMap::new(),
            saves: 0,
            written: Arc::new(Mutex::new(0)),
            unkept: false,
            held,
        }
    }

    /// A question of the gate comes up: its card after those before it, with its reason and what Details shows.
    fn open_ask(&mut self, request: AskRequest, reply: oneshot::Sender<Answer>) {
        // Called off while its report waited: what the gate holds now may be another question's.
        if reply.is_closed() {
            return;
        }
        // The gate holds the reason and the whole arguments while this question is open: read them now.
        let gate = self.parts.tools.gate();
        let why = gate
            .and_then(|gate| gate.asked_reason())
            .and_then(|reason| ask::why(&reason));
        let details = self.details_of(&request);
        self.asked += 1;
        self.asks.push_back(OpenAsk {
            number: self.asked,
            request,
            why,
            reply,
            settle: Settle::default(),
            details,
        });
    }

    /// What Details shows beside a question: an edit's change as the tool would make it, the plan offered whole,
    /// Glut's own file whole — or nothing.
    fn details_of(&self, request: &AskRequest) -> Option<Details> {
        if request.tool == glut::planning::EXIT_PLAN {
            // The plan asked about, known by its head: two plans alike in that are told apart by nothing here.
            let mut asked = self.offered_plans.iter().filter(|plan| {
                request
                    .target
                    .starts_with(&glut::planning::asked_as(plan.trim()))
            });
            let plan = asked.next()?;
            return asked.all(|other| other == plan).then(|| Details::Whole {
                title: tr!(plan_title).to_owned(),
                text: ask::head_and_tail(plan, WHOLE_CHARS),
            });
        }
        if request.tool == glut::tools::glut_files::NAME && request.target.contains('\n') {
            return Some(Details::Whole {
                title: tr!(glut_file_whole).to_owned(),
                text: ask::head_and_tail(&request.target, WHOLE_CHARS),
            });
        }
        let proposed = ask::proposed(&self.parts, request, std::iter::empty())?;
        let lines = diff::lines(proposed.old.as_deref(), &proposed.new)?;
        Some(Details::Change {
            path: text::clean(&request.target),
            new_file: proposed.old.is_none(),
            pieces: diff::folded(lines, diff::CONTEXT).into(),
        })
    }

    /// The owner answered the question on the card; `false` where none was open.
    pub fn answer(&mut self, answer: Answer) -> bool {
        let Some(open) = self.asks.pop_front() else {
            return false;
        };
        let _ = open.reply.send(answer);
        if let Some(next) = self.asks.front_mut() {
            next.settle.restart();
        }
        true
    }

    /// Drops the questions nobody waits for any more; the next one stands anew.
    fn drop_answered(&mut self) {
        let before = self.asks.len();
        let first_went = self.asks.front().is_some_and(|open| open.reply.is_closed());
        self.asks.retain(|open| !open.reply.is_closed());
        if (first_went || self.asks.len() != before)
            && let Some(next) = self.asks.front_mut()
        {
            next.settle.restart();
        }
    }

    /// The provider's cache holds no longer what the next turn sends (another mode's tools, a compacted head).
    pub fn forget_warm(&mut self) {
        self.cache_seen = false;
        self.warm_until = None;
    }

    pub fn busy(&self) -> bool {
        self.cancel.is_some()
    }

    /// One report of the session; `true` when it ended the turn under way (the session is then to be kept).
    pub fn take(&mut self, report: Report) -> bool {
        // A question whose call was called off (the turn stopped, the host answered) is no longer the owner's.
        self.drop_answered();
        let report = match answered(report) {
            Looked::Answered(Some(note)) => {
                self.talk.note(note);
                return false;
            }
            Looked::Answered(None) => return false,
            Looked::Other(report) => report,
        };
        match report {
            Report::Ask(request, reply) => {
                self.open_ask(request, reply);
                false
            }
            Report::Event(event) => {
                self.event(&event);
                false
            }
            Report::Done(outcome, conversation) => {
                self.ended(Some(&outcome), conversation);
                true
            }
            Report::Refused {
                reason,
                conversation,
                ..
            } => {
                self.talk.note(text::clean(&reason));
                self.ended(None, conversation);
                true
            }
            _ => false,
        }
    }

    /// A step of the turn: what it cost, its task list, its first snapshot, a compaction — and what it shows.
    fn event(&mut self, event: &Event) {
        self.count(event);
        self.meter.take(event, self.engine.prices);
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
    }

    /// The cost of a model call — a subagent's at its own prices where it has them, as the terminal counts it.
    fn count(&mut self, event: &Event) {
        let mut task = None;
        let mut inner = event;
        while let Event::Sub {
            task: named,
            event: wrapped,
            ..
        } = inner
        {
            if named.is_some() {
                task.clone_from(named);
            }
            inner = wrapped;
        }
        match inner {
            Event::Started { prices, .. } => {
                if let Some(task) = task {
                    match prices {
                        Some(own) => self.sub_prices.insert(task, *own),
                        None => self.sub_prices.remove(&task),
                    };
                }
            }
            Event::Usage {
                input_tokens,
                cached_input_tokens,
                output_tokens,
                ..
            } => {
                let call = glut::Usage {
                    input_tokens: *input_tokens,
                    cached_input_tokens: *cached_input_tokens,
                    output_tokens: *output_tokens,
                };
                let prices = task
                    .and_then(|task| self.sub_prices.get(&task).copied())
                    .or(self.engine.prices);
                if let Some(prices) = prices {
                    *self.kept.cost.get_or_insert(0.0) += prices.cost_usd(&call);
                }
            }
            _ => {}
        }
    }

    /// The turn ended (`outcome` `None`: a hook refused its message); the conversation goes on from `conversation`.
    fn ended(&mut self, outcome: Option<&RunOutcome>, conversation: Vec<Message>) {
        self.cancel = None;
        // A turn that ends drops its open questions: each counts as no.
        self.asks.clear();
        self.offered_plans.clear();
        self.talk.ended();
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
        self.kept.conversation = conversation;
        // A plan has no cache that is only kept (PV4): nothing to say about its warmth.
        if self.cache_seen && !self.engine.signed_in {
            self.warm_until = Some(Instant::now() + warm::LIFE);
        }
        let Some(outcome) = outcome else { return };
        self.ahead.clone_from(&outcome.prepared);
        match outcome.reason {
            FinishReason::Answered => {}
            FinishReason::Cancelled => self.talk.note(tr!(stopped)),
            other => self
                .talk
                .note(tr!(turn_ended, reason = session::reason(other))),
        }
    }

    /// The owner's message: what the turn goes on from, and the key that calls it off. `None` while a turn runs or
    /// for nothing written.
    pub fn begin(&mut self, words: &str) -> Option<(Before, Cancel)> {
        if self.busy() || words.trim().is_empty() {
            return None;
        }
        self.summary_ahead();
        self.talk.mine(words);
        // The session's event log, as the terminal writes it (`glut watch`, and what was asked and allowed later).
        self.parts.log.follow(&self.kept.id);
        self.parts.log.owner(words);
        if self.kept.title.is_empty() {
            self.kept.title = store::title_of(words);
        }
        self.unkept = true;
        if self.held.is_none() {
            // A new session's id is its own; a kept one came with its lock, where one can be kept at all.
            self.held = Held::take(&self.parts.home, &self.kept.id, By::Window)
                .ok()
                .flatten();
        }
        self.kept.marks.push(store::Mark {
            at: Some(self.kept.conversation.len()),
            prompt: store::title_of(words),
            run: None,
        });
        let before = Before {
            session: self.kept.id.clone(),
            conversation: self.kept.conversation.clone(),
            todos: self.kept.todos.clone(),
            nudge: said::nudges(&self.parts),
            remind: self.parts.config.remind,
            steps: said::steps_now(&self.parts),
            rules: Vec::new(),
            lsp: self.parts.config.diagnostics,
        };
        let cancel = Cancel::new();
        self.cancel = Some(cancel.clone());
        Some((before, cancel))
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
        if let Some(cancel) = &self.cancel {
            cancel.cancel();
        }
        let until = Instant::now() + ENDING_GRACE;
        let inbox = Arc::clone(&self.inbox);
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
        let saved = if self.unkept || written < self.saves {
            self.keep().write()
        } else {
            Ok(())
        };
        let _inside = runtime.enter();
        drop(self);
        saved
    }
}

/// What became of a report [`answered`] looked at.
enum Looked {
    /// It asked something the window does not show yet, and was answered; what to say of it.
    Answered(Option<String>),
    /// Any other report, given back.
    Other(Report),
}

/// A report that asks the window something it does not show yet, answered — refused, never allowed unseen — with
/// what to say of it; every other report is given back.
fn answered(report: Report) -> Looked {
    match report {
        // A question about the Keychain or a command outside the sandbox asks more than a card shows (the terminal
        // has the owner read the whole command first): refused, as an editor's session refuses it.
        Report::Ask(request, reply) if request.keychain || request.unsandboxed => {
            let what = text::cut(
                &text::clean(&format!("{} {}", request.tool, request.target)).replace('\n', " "),
                ASKED_CHARS,
            );
            let _ = reply.send(Answer::Deny);
            Looked::Answered(Some(fill(t().ask_refused, &[("what", &what)])))
        }
        Report::Form(_, reply) => {
            let _ = reply.send(glut::mcp::elicit::Reply::Decline);
            Looked::Answered(Some(t().form_declined.to_owned()))
        }
        Report::PickModel(reply) => {
            let _ = reply.send(None);
            Looked::Answered(None)
        }
        Report::Tell { reply, .. }
        | Report::Helpers { reply, .. }
        | Report::TakeWork { reply, .. } => {
            let _ = reply.send(Err(NO_PANES.to_owned()));
            Looked::Answered(None)
        }
        Report::TakePreview { reply, .. } => {
            let _ = reply.send(Err(NO_PANES.to_owned()));
            Looked::Answered(None)
        }
        other => Looked::Other(other),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use glut::permissions::AskRequest;
    use tokio::sync::oneshot;

    use super::*;

    #[test]
    fn a_keychain_question_the_window_does_not_show_is_refused_and_said() {
        let (reply, answer) = oneshot::channel();
        let request = AskRequest {
            tool: "bash".into(),
            target: "rm -rf build\u{202e}".into(),
            scopes: vec!["rm *".into()],
            from: None,
            plugin: None,
            keychain: true,
            unsandboxed: false,
            note: None,
        };
        let Looked::Answered(said) = answered(Report::Ask(request, reply)) else {
            panic!("answered");
        };
        assert_eq!(answer.blocking_recv().ok(), Some(Answer::Deny));
        let said = said.expect("a note");
        assert!(said.contains("bash rm -rf build"), "{said}");
        assert!(!said.contains('\u{202e}'), "cleaned: {said:?}");
    }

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
        assert!(matches!(answered(report), Looked::Answered(None)));
        assert!(answer.blocking_recv().is_ok_and(|said| said.is_err()));
        assert!(matches!(
            answered(Report::Editor("x".into())),
            Looked::Other(_)
        ));
    }

    #[test]
    fn a_turn_tells_the_pill_its_speed_and_the_caches_warmth() {
        let (parts, engine) = session::for_tests();
        let (reports, inbox) = mpsc::unbounded_channel();
        let inbox = Arc::new(tokio::sync::Mutex::new(inbox));
        let mut live = Live::new(
            Wanted::new(PathBuf::from("/tmp")),
            parts,
            engine,
            reports,
            inbox,
        );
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
    fn a_provider_that_never_said_it_caches_has_no_warmth() {
        let (parts, engine) = session::for_tests();
        let (reports, inbox) = mpsc::unbounded_channel();
        let inbox = Arc::new(tokio::sync::Mutex::new(inbox));
        let mut live = Live::new(
            Wanted::new(PathBuf::from("/tmp")),
            parts,
            engine,
            reports,
            inbox,
        );
        live.event(&Event::Usage {
            turn: 1,
            input_tokens: 1_000,
            cached_input_tokens: 0,
            output_tokens: 40,
        });
        live.ended(None, Vec::new());
        assert!(!live.cache_seen && live.warm_until.is_none());
    }

    pub(crate) fn live() -> Live {
        let (parts, engine) = session::for_tests();
        let (reports, inbox) = mpsc::unbounded_channel();
        let inbox = Arc::new(tokio::sync::Mutex::new(inbox));
        Live::new(
            Wanted::new(PathBuf::from("/tmp")),
            parts,
            engine,
            reports,
            inbox,
        )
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
        assert!(!live.take(Report::Ask(first, reply)));
        let (second, mut second_answer, reply) = asked("bash", "cargo build");
        live.take(Report::Ask(second, reply));
        assert_eq!(live.asks.len(), 2);
        assert!(live.answer(Answer::AllowWithin(0)));
        assert_eq!(
            first_answer.blocking_recv().ok(),
            Some(Answer::AllowWithin(0))
        );
        assert!(second_answer.try_recv().is_err(), "the second still waits");
        assert_eq!(
            live.asks.front().map(|open| open.request.target.as_str()),
            Some("cargo build")
        );
        assert!(!live.asks[0].settle.settled(), "the next card stands anew");
    }

    #[test]
    fn a_turn_that_ends_drops_its_questions_as_no_and_a_called_off_one_goes() {
        let mut live = live();
        let (request, answer, reply) = asked("bash", "cargo test");
        live.take(Report::Ask(request, reply));
        live.ended(None, Vec::new());
        assert!(live.asks.is_empty());
        assert!(
            answer.blocking_recv().is_err(),
            "dropped: the gate reads no"
        );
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
        let Some(Details::Whole { text, .. }) = &live.asks[0].details else {
            panic!("the plan whole");
        };
        assert!(
            text.contains("2. write") && !text.contains('\u{202e}'),
            "{text:?}"
        );
        let (request, _answer, reply) = asked(glut::tools::glut_files::NAME, "settings.json\n{}");
        live.take(Report::Ask(request, reply));
        assert!(matches!(live.asks[1].details, Some(Details::Whole { .. })));
        let (request, _answer, reply) = asked("bash", "ls");
        live.take(Report::Ask(request, reply));
        assert!(live.asks[2].details.is_none());
    }

    /// A scratch home of its own for each test.
    fn scratch(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("glut-gui-{name}-{}", std::process::id()));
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
