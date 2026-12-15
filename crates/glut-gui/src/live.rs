//! A running session of the window, apart from its drawing: the session's reports taken one by one, the owner's
//! message turned into a turn, the session kept on disk in order, and its end when the window goes — as `glut acp`
//! and the terminal keep theirs (`crates/glut-tui/src/acp/mod.rs`, `app.rs`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glut::config::Prices;
use glut::permissions::Answer;
use glut::{Ahead, Cancel, Event, FinishReason, Message, RunOutcome};
use glut_app::meter::Meter;
use glut_app::session::{self, Before, Engine, Parts, Report};
use glut_app::{said, store, text, tr, warm};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use crate::talk::Talk;
use crate::texts::{fill, t};

/// The most characters of an asked call's target in the note that it was refused.
const ASKED_CHARS: usize = 80;
/// How long a turn under way may take to end when the window goes, so its conversation is kept (as `glut acp`).
pub const ENDING_GRACE: Duration = Duration::from_secs(5);
/// How often the window, going, looks whether the turn has ended.
const ENDING_LOOK: Duration = Duration::from_millis(20);
/// What a question for other panes is answered: the window has none yet.
const NO_PANES: &str = "Glut's window has no panes of other agents yet";

/// The session's reports, shared by the task that carries them into the window and the window's end, which takes
/// what is left once that task is gone.
pub type Inbox = Arc<tokio::sync::Mutex<mpsc::UnboundedReceiver<Report>>>;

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
    /// A summary the last turn made ahead (T63), put in before the next one where the conversation still fits it.
    ahead: Option<Ahead>,
    /// A subagent's own prices, by its task (T37a): its tokens are counted at them.
    sub_prices: HashMap<String, Prices>,
    /// How many times the session was handed to be kept, and the latest of them written: an older one coming later
    /// is not written over a newer.
    saves: u64,
    written: Arc<Mutex<u64>>,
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
    /// A new session of `folder`, its notes said first.
    pub fn new(
        folder: PathBuf,
        parts: Parts,
        engine: Engine,
        reports: mpsc::UnboundedSender<Report>,
        inbox: Inbox,
    ) -> Self {
        let kept = store::Session::new(&folder, &engine.provider, engine.model_name());
        let mut talk = Talk::default();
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
            ahead: None,
            sub_prices: HashMap::new(),
            saves: 0,
            written: Arc::new(Mutex::new(0)),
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
        let report = match answered(report) {
            Looked::Answered(Some(note)) => {
                self.talk.note(note);
                return false;
            }
            Looked::Answered(None) => return false,
            Looked::Other(report) => report,
        };
        match report {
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
        let saved = self.keep().write();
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
        // The window answers the gate's questions from its next step on (the card with its guard).
        Report::Ask(request, reply) => {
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
mod tests {
    use std::path::Path;

    use glut::permissions::AskRequest;
    use tokio::sync::oneshot;

    use super::*;

    #[test]
    fn a_question_the_window_does_not_show_is_refused_and_said() {
        let (reply, answer) = oneshot::channel();
        let request = AskRequest {
            tool: "bash".into(),
            target: "rm -rf build\u{202e}".into(),
            scopes: vec!["rm *".into()],
            from: None,
            plugin: None,
            keychain: false,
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
        let mut live = Live::new(PathBuf::from("/tmp"), parts, engine, reports, inbox);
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
        let mut live = Live::new(PathBuf::from("/tmp"), parts, engine, reports, inbox);
        live.event(&Event::Usage {
            turn: 1,
            input_tokens: 1_000,
            cached_input_tokens: 0,
            output_tokens: 40,
        });
        live.ended(None, Vec::new());
        assert!(!live.cache_seen && live.warm_until.is_none());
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
