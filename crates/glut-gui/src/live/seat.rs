//! A running session's seat among the others of the window (#142): how they reach it, what they wrote to it, and what
//! it changed. The rules between them live in `glut_app::team`; here a session only begins a turn on what may begin
//! one, and holds the rest before the owner.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use glut::Event;
use glut_app::branch::Branch;
use glut_app::budget::{Budget, Spent};
use glut_app::mail::{Delivered, Held, Mail, Stands, Step, Why};
use glut_app::session::{self, Engine, Parts, Report};
use glut_app::team::Agent;
use glut_app::tell::{Beyond, Sender};
use glut_app::text::{self, Tone};
use glut_app::worktree::Tree;
use glut_app::{projects, roles};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use super::{Hold, Live, Work};
use crate::asks::{self, What};
use crate::talk::Letter;
use crate::texts::{fill, t};

/// What the owner calls the sessions of a window, by their numbers.
pub type Called = Arc<[(u8, String)]>;

/// A session's place among the others.
pub struct Seat {
    /// Its own among all the window has ever had.
    pub id: u64,
    /// The lowest free one as it came in; 0 until then.
    pub number: u8,
    /// The name the others reach it by: a helper's.
    pub name: Option<String>,
    /// The role it plays.
    pub role: Option<String>,
    pub mail: Mail,
    pub branch: Branch,
    /// The window shows it.
    pub on_screen: bool,
    /// What the owner calls all of them, itself among them.
    pub called: Called,
    /// The working tree it was given for itself.
    pub tree: Option<Tree>,
    /// Why each held message waits, by its note.
    why: Vec<(usize, String)>,
    /// The newest held message the owner was told of.
    told: usize,
    /// The files its calls under way write, by the call.
    writes: HashMap<String, String>,
    /// How the last turn ended, until what other agents wrote meanwhile went on.
    answered: Option<bool>,
    /// And how it ended, whatever went on since.
    pub(super) went_well: bool,
}

impl Seat {
    pub(super) fn new() -> Self {
        Self {
            id: asks::number(),
            number: 0,
            name: None,
            role: None,
            mail: Mail::default(),
            branch: Branch::default(),
            on_screen: false,
            called: Arc::default(),
            tree: None,
            why: Vec::new(),
            told: 0,
            writes: HashMap::new(),
            answered: None,
            went_well: false,
        }
    }

    /// What the owner calls the session with this `number`.
    fn called(&self, number: u8) -> Option<String> {
        let mut called = self.called.iter();
        let (_, name) = called.find(|(of, _)| *of == number)?;
        Some(name.clone())
    }
}

/// A message of another agent that waits for the owner's word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waits {
    /// Where the session keeps it.
    pub note: usize,
    pub letter: Letter,
    pub why: String,
}

impl Live {
    /// `message` as the owner reads it, where another agent wrote it.
    pub fn letter_of(&self, message: &str) -> Option<Letter> {
        Letter::of(message, |number| self.seat.called(number))
    }

    /// The first message that waits for the owner's word stands on the card while nothing works here: let in, it begins
    /// a turn.
    pub(super) fn show_held(&mut self) {
        let held = self.seat.mail.held().first().filter(|_| !self.busy());
        let Some(Held { message, note }) = held.cloned() else {
            self.asks.take_waits(None);
            return;
        };
        if self.asks.take_waits(Some(note)) {
            return;
        }
        let Some(letter) = self.letter_of(&message) else {
            return;
        };
        let why = self.seat.why.iter().find(|(of, _)| *of == note);
        let why = why.map(|(_, why)| why.clone()).unwrap_or_default();
        self.asks.push(What::Waits(Waits { note, letter, why }));
        if note > self.seat.told {
            self.seat.told = note;
            self.asked += 1;
        }
    }

    /// The owner's word for the held message kept at `note`: it begins a turn, or goes unread.
    pub fn answer_held(&mut self, note: usize, lets_in: bool, runtime: &Handle) {
        let mail = &mut self.seat.mail;
        let held = if lets_in {
            mail.let_in(Some(note))
        } else {
            mail.drop_held(Some(note))
        };
        self.seat.why.retain(|(of, _)| *of != note);
        if let Some(Held { message, .. }) = held {
            if lets_in {
                self.go(runtime, &message, Vec::new(), None);
            } else if let Some(letter) = self.letter_of(&message) {
                let said = fill(t().letter_dropped, &[("name", &letter.from)]);
                self.talk.say(said, Tone::Quiet);
            }
        }
        self.show_held();
    }

    /// What was under way ended, `answered` or not where it was a turn: what other agents wrote meanwhile goes on —
    /// once nothing works any more, a model the owner chose meanwhile being made first.
    pub fn heeds_mail(&mut self, answered: Option<bool>, runtime: &Handle) {
        self.seat.went_well = answered.unwrap_or(self.seat.went_well);
        self.seat.answered = answered.or(self.seat.answered);
        if self.busy() {
            return;
        }
        let Some(answered) = self.seat.answered.take() else {
            return;
        };
        // A session at its budget begins nothing more until the owner raises it — but a team's word to go on, whose
        // turn ends before its first step and tells the team why.
        let answered = answered && self.budget_over().is_none();
        let mine = Sender::of(&self.parts);
        for step in self.seat.mail.after_turn(answered, &mine) {
            match step {
                Step::Send(message) => {
                    self.go(runtime, &message, Vec::new(), None);
                }
                Step::Hold { message, why } => Agent::hold(self, message, why),
            }
        }
    }

    /// Plays the role `name` from its next turn on, or none.
    pub fn play(&mut self, name: Option<&str>) -> Result<(), String> {
        self.seat.role = roles::play(&self.parts, name)?;
        // Another role is another system prompt.
        self.forget_warm();
        Ok(())
    }

    /// The agent a call of `tell` with these `arguments` writes to by its number, and what the owner calls it now: a
    /// later session may have the number then.
    pub(super) fn addressed(&self, arguments: &str) -> Option<(String, String)> {
        let said: serde_json::Value = serde_json::from_str(arguments).ok()?;
        let number = said.get("pane")?.as_str()?.trim().to_owned();
        let called = self.seat.called(number.parse().ok()?)?;
        Some((number, called))
    }

    /// The files the model changes, for the others to hear of an overlap.
    pub(super) fn follow_writes(&mut self, event: &Event) {
        let mut event = event;
        while let Event::Sub { event: inner, .. } = event {
            event = inner;
        }
        match event {
            Event::ToolCall {
                id,
                name,
                arguments,
                ..
            } if matches!(name.as_str(), "edit_file" | "write_file") => {
                let path = serde_json::from_str::<serde_json::Value>(arguments)
                    .ok()
                    .and_then(|value| value.get("path")?.as_str().map(str::to_owned));
                if let Some(path) = path {
                    self.seat.writes.insert(id.clone(), path);
                }
            }
            Event::ToolResult { id, ok, .. } => {
                if let Some(path) = self.seat.writes.remove(id).filter(|_| *ok) {
                    let files = &mut self.seat.mail.files;
                    self.editor
                        .wrote(files.wrote(&self.parts.config.cwd, &path));
                }
            }
            _ => {}
        }
    }

    /// Why `message` waits for the owner's word.
    fn held_because(&self, message: &str, why: &Why) -> String {
        let texts = t();
        let from = || {
            let letter = self.letter_of(message);
            letter.map(|letter| letter.from).unwrap_or_default()
        };
        match why {
            Why::Wider(beyond) => match beyond {
                Beyond::Mode => texts.letter_wider_mode,
                Beyond::Role => texts.letter_wider_role,
                Beyond::Rules => texts.letter_wider_rules,
                Beyond::Folder => texts.letter_wider_folder,
                Beyond::Unknown => texts.letter_wider_unknown,
            }
            .to_owned(),
            Why::Open => texts.letter_open.to_owned(),
            Why::Unfinished => texts.letter_unfinished.to_owned(),
            Why::WiderNow => texts.letter_wider_now.to_owned(),
            Why::Often => texts.letter_often.to_owned(),
            Why::Answer => texts.letter_answers.to_owned(),
            Why::Mode { theirs, ours } => fill(
                texts.letter_mode,
                &[
                    ("name", &from()),
                    ("theirs", &session::mode_label_of(theirs)),
                    ("ours", &session::mode_label(*ours)),
                ],
            ),
        }
    }
}

impl Agent for Live {
    fn id(&self) -> u64 {
        self.seat.id
    }

    fn number(&self) -> u8 {
        self.seat.number
    }

    fn name(&self) -> Option<&str> {
        self.seat.name.as_deref()
    }

    fn in_background(&self) -> bool {
        self.seat.name.is_some()
    }

    fn on_screen(&self) -> bool {
        self.seat.on_screen
    }

    fn shown(&self) -> String {
        self.seat.called(self.seat.number).unwrap_or_default()
    }

    fn role(&self) -> Option<&str> {
        self.seat.role.as_deref()
    }

    fn plays(&mut self, role: Option<String>) {
        self.seat.role = role;
    }

    fn parts(&self) -> &Arc<Parts> {
        &self.parts
    }

    fn engine(&self) -> &Engine {
        &self.engine
    }

    fn folder(&self) -> String {
        session::shown_folder(&self.parts.config.cwd)
    }

    fn project(&self) -> PathBuf {
        let kept = self.kept.project.clone();
        kept.unwrap_or_else(|| projects::of(&self.folder, &self.parts.home).project)
    }

    fn place(&mut self) -> (Option<String>, Option<PathBuf>) {
        let branch = &mut self.seat.branch;
        let name = branch.name(&self.parts.config.cwd).map(str::to_owned);
        (name, branch.tree().map(std::path::Path::to_path_buf))
    }

    fn mail(&self) -> &Mail {
        &self.seat.mail
    }

    fn mail_mut(&mut self) -> &mut Mail {
        &mut self.seat.mail
    }

    fn goes_on(&self) -> bool {
        self.awaits()
    }

    fn beside(&self) -> Option<&glut_app::beside::Beside> {
        self.beside.as_ref()
    }

    fn session(&self) -> &str {
        &self.kept.id
    }

    fn budget(&self) -> Option<Budget> {
        self.kept.budget
    }

    fn set_budget(&mut self, limit: Option<Budget>) {
        self.kept.budget = limit;
        self.unkept = true;
    }

    fn used(&self) -> Spent {
        self.kept.spent()
    }

    fn out_of_budget(&self) -> bool {
        self.awaits_in_vain()
    }

    fn stands(&self) -> Stands {
        // What the owner wrote or is asked here goes before another agent's words.
        let asked = self.asks.first().is_some_and(|open| !open.waits());
        Stands {
            // A request its subagents still work for is a turn not over yet (#135).
            turn: self.steering.is_some()
                || self.seat.mail.answering.is_some()
                || self.work == Some(Work::Looking),
            works: self.busy(),
            open: asked || !self.waiting.is_empty() || self.hold == Hold::Pick,
        }
    }

    fn waits_for_owner(&self) -> bool {
        !self.asks.is_empty()
    }

    fn owners_waiting(&self) -> usize {
        self.waiting.len()
    }

    fn reports(&self) -> mpsc::UnboundedSender<Report> {
        self.reports.clone()
    }

    /// Inside the runtime.
    fn begin(&mut self, message: String) {
        self.go(&Handle::current(), &message, Vec::new(), None);
    }

    fn hold(&mut self, message: String, why: Why) {
        let why = self.held_because(&message, &why);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "counted from one, and a usize holds as much on every Mac and Linux"
        )]
        let note = asks::number() as usize;
        self.seat.why.push((note, why));
        self.seat.mail.hold(message, note);
        self.show_held();
    }

    fn deliver(&mut self, text: String) -> Delivered {
        let Stands { turn, works, open } = Agent::stands(self);
        if !works && !open {
            Agent::begin(self, text);
            return Delivered::Now;
        }
        self.wait(text, Vec::new());
        match (turn, works) {
            (true, _) => Delivered::AfterTurn,
            (false, true) => Delivered::WhenFree,
            (false, false) => Delivered::OnEnter,
        }
    }

    fn says(&mut self, said: String, tone: Tone) {
        self.talk.say(text::clean(&said), tone);
    }
}
