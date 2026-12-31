//! What the conversation shows, kept apart from the window that draws it: the owner's messages, the model's answers as
//! they stream in, the tool calls under them and Glut's own notes — built from the session's events alone, so it is
//! tested without a window.

use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use glut::images::Image;
use glut::model::Role;
use glut::{Event, FinishReason, Message, background, inside};
use glut_app::ask;
use glut_app::calls::{among_agents, field_of};
use glut_app::finder;
use glut_app::sessions::By;
use glut_app::spoken::{self, Spoken};
use glut_app::store::Session;
use glut_app::tell::{self, From, Mark, Told};
use glut_app::text::{self, Tone};
use glut_app::watch::{Aside, beside_the_call};
use serde_json::Value;

use crate::file::Named;
use crate::pictures;
use crate::texts::t;

/// The most characters of a call's target shown under an answer; the whole call stays in the session.
const TARGET_CHARS: usize = 120;
/// A target longer than this is shown whole under its step too: a narrow window's row cuts it.
const ROW_CHARS: usize = 40;
/// The most characters of a call's result shown under it: its head and its tail; the whole stays in the session.
const OUTPUT_CHARS: usize = 4_000;
/// The most characters of a call's arguments it is known again by.
const SENT_CHARS: usize = 2_000;
/// How much is kept of what a call was called with beside what it is about, for the search: a written file's text, say.
const CALLED_CHARS: usize = 60_000;
/// How the note begins that stands where Glut left out the middle of a very long result, before the model read it.
const LEFT_OUT: &str = "[… ";
/// The arguments that name what a call is about, in the order they are looked for.
const TARGET_KEYS: [&str; 10] = [
    "path",
    "file_path",
    "command",
    "pattern",
    "query",
    "url",
    "description",
    "code",
    "plan",
    "name",
];
/// Those of them whose text is shown whole under the step however short it is: what ran is read there.
const RAN_KEYS: [&str; 2] = ["command", "code"];
/// How the names of tools begin that are none of Glut's own: what they were called with is shown whole.
const FOREIGN: [&str; 2] = ["mcp__", "plugin__"];
/// The tool that starts a subagent.
pub const TASK: &str = "task";
/// How a command the owner ran themselves is named among the steps, and one of a kept session known.
pub const OWN: &str = "!";
const OWN_KEPT: &str = "own";
/// The tool that asks a language server, or renames a symbol across the project.
pub const LSP: &str = "lsp";
/// The characters a token holds, roughly: what streams is guessed by it until the provider counts.
const CHARS_PER_TOKEN: usize = 4;

/// How far a tool call has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallState {
    Running,
    Done,
    Failed,
    /// The gate refused it.
    Refused,
}

/// Whether a text of a step is all of it: a run's events carry only the head of a long one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Cut {
    #[default]
    Whole,
    /// Its head: the rest comes from the conversation once the turn ends ([`Talk::fill`]).
    ForNow,
    /// Its head, and no more of it was kept.
    ForGood,
}

/// A tool call under an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub id: String,
    pub name: String,
    /// What it is about (a path, a command), cleaned and cut for the screen.
    pub target: String,
    /// What it was called with, for reading whole under its row: a command always, another target where it is long.
    pub asked: Option<String>,
    pub asked_cut: Cut,
    /// The texts it was called with that neither its row nor `asked` says: what a file is written with, what an edit
    /// changes. Shown where the search finds something in them.
    pub called: String,
    /// The file of the session's it is about, to be read beside the conversation.
    pub file: Option<Named>,
    /// The arguments as their event brought them, their head: how the call is known again in the conversation.
    sent: String,
    /// It renames a symbol across the project: a change, where the tool's other questions only read.
    pub renames: bool,
    pub state: CallState,
    /// Why the gate refused it, in its words.
    pub refused: Option<String>,
    /// What it gave back, cleaned for the screen: its head and its tail where it is long.
    pub output: String,
    pub cut: Cut,
    /// What was refused beside it, while it went on itself: a host, a language server.
    pub blocked: Vec<Aside>,
    /// How many secrets Glut hid in what it gave back.
    pub hidden: usize,
    /// When it began, and how long it took once it ended — as this window saw it.
    began: Instant,
    pub took: Option<Duration>,
    /// The conversation of the subagent it started.
    pub inner: Option<Box<Talk>>,
    /// Beside the turns that one runs as this number, or did (#135): it ends by itself, not with the call.
    pub beside: Option<u64>,
    /// The pictures it showed the model.
    pub images: Vec<Image>,
}

impl Call {
    /// The call `id` of the tool `name`, beginning now.
    fn new(id: &str, name: &str, sent: String) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            target: String::new(),
            asked: None,
            asked_cut: Cut::Whole,
            called: String::new(),
            file: None,
            sent,
            renames: false,
            state: CallState::Running,
            refused: None,
            output: String::new(),
            cut: Cut::Whole,
            blocked: Vec::new(),
            hidden: 0,
            began: Instant::now(),
            took: None,
            inner: None,
            beside: None,
            images: Vec::new(),
        }
    }

    /// The command it ran.
    fn command(&self) -> &str {
        self.asked.as_deref().unwrap_or(&self.target)
    }

    /// How long it ran, or runs; `None` for less than a second — a kept session's steps were not timed.
    pub fn ran(&self) -> Option<Duration> {
        let ran = self.took.unwrap_or_else(|| self.began.elapsed());
        (ran.as_secs() >= 1).then_some(ran)
    }
}

/// One entry of the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// The owner's message, as they wrote it, and the pictures that went with it.
    Mine {
        text: String,
        images: Vec<Image>,
        /// What the owner calls each of them, where they have a name.
        names: Vec<Option<String>>,
        /// Where in the conversation the turn it began stands, as the session's marks name it: the place to go back to.
        at: Option<usize>,
    },
    /// What another agent wrote here, no word of the owner's in this session.
    Letter(Letter),
    /// A command the owner ran themselves (`!`), its output for Glut too — or for them `alone` (`!!`).
    Own { call: Box<Call>, alone: bool },
    /// The model's thinking before a step, `live` while it still grows.
    Thinking { text: String, live: bool },
    /// One step's answer of the model: its words (Markdown), and the calls it made after them.
    Answer { text: String, calls: Vec<Call> },
    /// A line of Glut's own: an error, a refusal, a switch.
    Note { text: String, tone: Tone },
    /// What a command of the owner's offers.
    List(List),
}

/// What came from another session, of this window or of another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Letter {
    /// Who wrote it, as the owner knows them.
    pub from: String,
    pub kind: Kind,
    pub text: String,
}

/// What a letter is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Message,
    /// The turn it begins answers it.
    Request,
    /// It answers a request of this session's.
    Answer,
    /// The owner's own words, from another window or session.
    Owner,
    /// A plan the owner handed over to be built.
    Plan,
    /// Glut's own word, that a request gets no answer, say.
    Notice,
}

impl Letter {
    /// Reads `message` where another agent wrote it; `called` says what the owner calls the one of a number here.
    pub fn of(message: &str, called: impl Fn(u8) -> Option<String>) -> Option<Self> {
        let another = |number| called(number).unwrap_or_else(|| t().letter_another.to_owned());
        if let Some(passed) = tell::passed(message) {
            return Some(Self {
                from: text::clean(&another(passed.from)).replace('\n', " "),
                kind: if passed.plan { Kind::Plan } else { Kind::Owner },
                text: text::clean(passed.text.trim()),
            });
        }
        let Told { from, mark, text } = tell::read(message)?;
        let (from, by, text) = match from {
            From::Pane(number) => (another(number), By::Model, text),
            From::Team => ("Glut".to_owned(), By::Notice, text),
            // The owner set the goal: which round begins is all the news.
            From::Goal(..) => ("Glut".to_owned(), By::Notice, tell::shown(message)?),
            // Glut's word about another names it as the models do.
            From::Window(from, By::Notice) => {
                let named = |text: &str| {
                    let rest = text.strip_prefix("pane ")?;
                    let (number, rest) = rest.split_once(' ')?;
                    Some(format!("{} {rest}", called(number.parse().ok()?)?))
                };
                let text = named(&text).unwrap_or(text);
                // Glut signs in small letters, as the models read it.
                let from = if from == "glut" { "Glut" } else { from };
                (from.to_owned(), By::Notice, text)
            }
            From::Window(from, by) => (from.to_owned(), by, text),
        };
        let kind = match (by, mark) {
            (By::Owner, _) => Kind::Owner,
            (By::Notice, _) => Kind::Notice,
            (By::Model, Mark::Plain) => Kind::Message,
            (By::Model, Mark::Request(_)) => Kind::Request,
            (By::Model, Mark::Answer(_)) => Kind::Answer,
        };
        Some(Self {
            from: text::clean(&from).replace('\n', " "),
            kind,
            text: text::clean(text.trim()),
        })
    }

    /// Whose it is and what, over its text.
    pub fn title(&self) -> String {
        let texts = t();
        let kind = match self.kind {
            Kind::Message => texts.letter_message,
            Kind::Request => texts.letter_request,
            Kind::Answer => texts.letter_answer,
            Kind::Owner => texts.letter_yours,
            Kind::Plan => texts.letter_plan,
            Kind::Notice => texts.letter_notice,
        };
        format!("{} · {kind}", self.from)
    }
}

/// A list of Glut's own the owner may pick from: the commands, the models, the sessions a search found.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct List {
    pub title: String,
    pub parts: Vec<Part>,
    /// What is said under it.
    pub foot: Option<String>,
}

/// The entries of a list that belong together, under their name.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Part {
    pub name: String,
    pub entries: Vec<Entry>,
}

/// One of a list. What it says is cleaned; what it does, Glut made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub about: String,
    /// It is the one in use, where that stays so while the list stands; what a command may change is judged as the
    /// list is drawn.
    pub now: bool,
    pub does: Does,
}

/// What picking an entry of a list does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Does {
    /// Runs this command, written without its `/`.
    Runs(String),
    /// The entry itself is no key: a small one behind it, named by its `about`, runs this command, which takes the
    /// entry away.
    Lifts(String),
    /// Writes this into the field, for the owner to go on with.
    Writes(String),
    /// Opens the kept session `id` of this project, looking for `find` in it.
    Opens {
        id: String,
        project: PathBuf,
        find: Option<String>,
    },
    /// Gives an agent or a skill this model, on the card that asks for one.
    Gives { provider: String, model: String },
    /// Asks what goes back to before the owner's message `prompt`, mark `mark` of the session.
    Rewinds { mark: usize, prompt: String },
}

/// Where a call stands in a conversation: its entry, and which of that answer's calls it is.
pub type Place = (usize, usize);

/// The conversation as the window shows it.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Talk {
    pub said: Vec<Said>,
    /// Whether the answer under way came in pieces: then its whole text, which follows, is not added again.
    streamed: bool,
    /// The model that speaks, where the run said so: a named subagent's may be another.
    pub model: Option<String>,
    /// When the turn under way began.
    began: Option<Instant>,
    /// The tokens the turn's model calls gave out, counted by the provider, and the characters come since.
    counted: u64,
    /// And those they read, the cached ones too.
    read: u64,
    chars: usize,
    /// Where the turn under way begins in `said`.
    from: usize,
    /// A subagent's: the conversation keeps none of its steps, so what came cut stays so.
    inside: bool,
}

impl Talk {
    /// A kept session's conversation as it went: the owner's messages, the answers and the calls under them. What Glut
    /// told the model is no word of the owner's.
    pub fn of(session: &Session) -> Self {
        let mut talk = Self::default();
        let mut marks = session.marks.iter().filter_map(|mark| mark.at).peekable();
        for (index, message) in session.conversation.iter().enumerate() {
            let words = message.content.as_deref().unwrap_or_default();
            // The first message of the owner's side at a mark or after it is the one it stands for.
            let mut place = None;
            while message.role == Role::User
                && let Some(at) = marks.next_if(|at| *at <= index)
            {
                place = Some(at);
            }
            if message.role == Role::User
                && let Some(told) = background::told_in(words)
            {
                let answer = told.text.unwrap_or_default();
                talk.came_back(told.number, told.answered, &answer);
            }
            match message.role {
                Role::User if words.is_empty() && message.images.is_empty() => {}
                Role::User => match spoken::of(pictures::without_marks(words, &message.images)) {
                    Spoken::Owner(words) => match Letter::of(&words, |_| None) {
                        Some(letter) => talk.letter(letter),
                        None => {
                            talk.mine(&words, &message.images);
                            talk.named(pictures::names_in(
                                message.content.as_deref().unwrap_or_default(),
                                &message.images,
                            ));
                            if let Some(place) = place {
                                talk.placed(place);
                            }
                        }
                    },
                    Spoken::Ran(command, ran) => {
                        talk.own(OWN_KEPT, command, false);
                        talk.own_over(OWN_KEPT, ran.ok, &ran.output, 0);
                    }
                    // The others it was written among are gone.
                    Spoken::Other(says, _) => match Letter::of(words, |_| None) {
                        Some(letter) => talk.letter(letter),
                        None => talk.say(says, Tone::Heed),
                    },
                    Spoken::Told(says) => talk.say(says, Tone::Quiet),
                    Spoken::Glut => {}
                },
                Role::Assistant => {
                    if !words.trim().is_empty() {
                        talk.words(words);
                    }
                    for call in &message.tool_calls {
                        let call = inside::call(call.clone(), &session.cwd);
                        talk.event(&Event::ToolCall {
                            turn: 0,
                            id: call.id,
                            name: call.function.name,
                            arguments: call.function.arguments,
                        });
                    }
                }
                Role::Tool => {
                    // A failed call's result says so in the loop's own words (AGENTS.md: the `error: ` prefix).
                    let state = if words.starts_with("error: ") {
                        CallState::Failed
                    } else {
                        CallState::Done
                    };
                    if let Some(id) = &message.tool_call_id {
                        // A subagent that ran on: its call's answer says so, a later message what it found.
                        match background::runs_on_in(words) {
                            Some(number) => talk.runs_beside(id, number),
                            None => talk.settle(id, state, words, Cut::Whole),
                        }
                    }
                }
                Role::System => {}
            }
        }
        talk.show_pictures(&session.conversation);
        // A call whose answer the conversation does not hold was cut off, a subagent's too.
        talk.all_ended();
        talk
    }

    /// The owner's message, before the turn it starts.
    pub fn mine(&mut self, text: &str, images: &[Image]) {
        self.thought();
        self.said.push(Said::Mine {
            text: text::clean(text),
            images: images.to_vec(),
            names: Vec::new(),
            at: None,
        });
        self.streamed = false;
    }

    /// The owner's last message has pictures they call `names`.
    pub fn named(&mut self, names: Vec<Option<String>>) {
        if let Some(Said::Mine { names: own, .. }) = self.said.last_mut() {
            let clean = |name: String| text::clean(&name).replace('\n', " ");
            *own = names.into_iter().map(|name| name.map(clean)).collect();
        }
    }

    /// The pictures of the conversation from its beginning on, each with its name: one the model looked at has its
    /// file's path. A subagent's stand under its call, and are not among them.
    pub fn pictures(&self) -> Vec<(&Image, Option<&str>)> {
        let mut all = Vec::new();
        for said in &self.said {
            match said {
                Said::Mine { images, names, .. } => {
                    let names = names.iter().map(Option::as_deref);
                    all.extend(images.iter().zip(names.chain(std::iter::repeat(None))));
                }
                Said::Answer { calls, .. } => {
                    for call in calls {
                        let name = Some(call.target.as_str()).filter(|target| !target.is_empty());
                        all.extend(call.images.iter().map(|image| (image, name)));
                    }
                }
                _ => {}
            }
        }
        all
    }

    /// What another agent wrote, before the turn it starts.
    pub fn letter(&mut self, letter: Letter) {
        self.thought();
        self.said.push(Said::Letter(letter));
        self.streamed = false;
    }

    /// The owner's message said last began a turn at `place` of the conversation.
    pub fn placed(&mut self, place: usize) {
        if let Some(Said::Mine { at, .. }) = self.said.last_mut() {
            *at = Some(place);
        }
    }

    /// The owner runs `command` themselves, known by `id`: for them `alone`, or for Glut to read too.
    pub fn own(&mut self, id: &str, command: &str, alone: bool) {
        self.thought();
        let mut call = Call::new(id, OWN, String::new());
        call.asks(
            &serde_json::json!({ "command": command }).to_string(),
            Cut::Whole,
        );
        // Its row shows a short one whole.
        call.asked = call.asked.filter(|_| command.chars().count() > ROW_CHARS);
        self.said.push(Said::Own {
            call: Box::new(call),
            alone,
        });
    }

    /// The owner's command `id` ended, `ok` or not, with `output`, `hidden` secrets of it masked.
    pub fn own_over(&mut self, id: &str, ok: bool, output: &str, hidden: usize) {
        let running = self.said.iter_mut().rev().find_map(|said| match said {
            Said::Own { call, .. } if call.id == id && call.state == CallState::Running => {
                Some(call)
            }
            _ => None,
        });
        let Some(call) = running else { return };
        call.state = if ok {
            CallState::Done
        } else {
            CallState::Failed
        };
        call.took = Some(call.began.elapsed());
        call.output = shown(output);
        call.hidden = hidden;
    }

    /// The pictures the calls showed the model, from the `conversation`: a turn's events do not bring them.
    pub fn show_pictures(&mut self, conversation: &[Message]) {
        let answers = || {
            let answers = conversation.iter().rev();
            answers.filter_map(|message| Some((message.tool_call_id.as_deref()?, &message.images)))
        };
        if answers().all(|(_, images)| images.is_empty()) {
            return;
        }
        // From the end, for a compaction takes the beginning; the same id may stand there more than once.
        let mut held: HashMap<&str, VecDeque<&Vec<Image>>> = HashMap::new();
        for (id, images) in answers() {
            held.entry(id).or_default().push_back(images);
        }
        let calls = self.said.iter_mut().rev().flat_map(|said| match said {
            Said::Answer { calls, .. } => calls.iter_mut().rev(),
            _ => [].iter_mut().rev(),
        });
        for call in calls {
            let images = held.get_mut(call.id.as_str()).and_then(VecDeque::pop_front);
            if let Some(images) = images {
                call.images.clone_from(images);
            }
        }
    }

    /// The turn's clock and count begin anew: the owner sent a message.
    pub fn begin(&mut self) {
        self.began = Some(Instant::now());
        (self.counted, self.chars, self.read) = (0, 0, 0);
        self.from = self.said.len();
    }

    /// What was said in the turn under way.
    pub fn under_way(&self) -> &[Said] {
        self.said.get(self.from..).unwrap_or_default()
    }

    /// What the owner sent, oldest first.
    pub fn mine_sent(&self) -> Vec<String> {
        let mine = self.said.iter().filter_map(|said| match said {
            Said::Mine { text, .. } if !text.is_empty() => Some(text.clone()),
            Said::Own { call, alone } => {
                let mark = if *alone { "!!" } else { "!" };
                Some(format!("{mark}{}", call.command()))
            }
            _ => None,
        });
        mine.collect()
    }

    /// Whether a command of the owner's runs whose output Glut is to read.
    pub fn runs_for_glut(&self) -> bool {
        self.said.iter().any(|said| {
            matches!(said, Said::Own { call, alone: false } if call.state == CallState::Running)
        })
    }

    /// How long the turn under way runs.
    pub fn running(&self) -> Option<Duration> {
        self.began.map(|began| began.elapsed())
    }

    /// The tokens the turn under way brought so far, its subagents' included: counted, and guessed for what streams
    /// now.
    pub fn tokens(&self) -> u64 {
        let turn = self.said.get(self.from..).unwrap_or_default();
        let inner: u64 = calls_of(turn)
            .filter_map(|call| call.inner.as_ref())
            .map(|inner| inner.tokens())
            .sum();
        self.counted + (self.chars / CHARS_PER_TOKEN) as u64 + inner
    }

    /// The tokens the turn's model calls read so far, its subagents' included.
    pub fn read(&self) -> u64 {
        let turn = self.said.get(self.from..).unwrap_or_default();
        let inner: u64 = calls_of(turn)
            .filter_map(|call| call.inner.as_ref())
            .map(|inner| inner.read())
            .sum();
        self.read + inner
    }

    /// The subagents of the conversation, each with its [`Place`], as the overview lists them: the session's own that
    /// still run first, then the others, newest first, and under each those it started itself.
    pub fn agents(&self) -> Vec<(Vec<Place>, &Call)> {
        let mut own: Vec<(Place, &Call)> = placed_calls(&self.said)
            .filter(|(_, call)| call.inner.is_some())
            .collect();
        own.reverse();
        // Stable: within the running and the rest the newest stay first.
        own.sort_by_key(|(_, call)| call.state != CallState::Running);
        let mut agents = Vec::new();
        for (place, call) in own {
            agents.push((vec![place], call));
            for (below, inner) in call.inner.iter().flat_map(|inner| inner.agents()) {
                agents.push(([vec![place], below].concat(), inner));
            }
        }
        agents
    }

    /// The subagent at `path`, where one stands there.
    pub fn agent(&self, path: &[Place]) -> Option<&Call> {
        let ((entry, at), below) = path.split_first()?;
        let Said::Answer { calls, .. } = self.said.get(*entry)? else {
            return None;
        };
        let call = calls.get(*at)?;
        let inner = call.inner.as_ref()?;
        if below.is_empty() {
            Some(call)
        } else {
            inner.agent(below)
        }
    }

    /// Every call of the conversation, a subagent's own not among them.
    pub fn calls(&self) -> impl DoubleEndedIterator<Item = &Call> {
        calls_of(&self.said)
    }

    /// The whole of what the turn's events brought cut — a long result, a long call —, from the `conversation` it left:
    /// its messages hold them, each call as the model wrote it for the session's folder `cwd`. What is not found there
    /// stays cut, and says so.
    pub fn fill(&mut self, conversation: &[Message], cwd: &Path) {
        if !self
            .calls()
            .any(|call| call.cut == Cut::ForNow || call.asked_cut == Cut::ForNow)
        {
            return;
        }
        let held = held(conversation, cwd);
        let sent: Vec<(String, String)> = self
            .calls()
            .map(|call| (call.id.clone(), call.sent.clone()))
            .collect();
        let calls = self.said.iter_mut().flat_map(|said| match said {
            Said::Answer { calls, .. } => calls.as_mut_slice(),
            _ => &mut [],
        });
        for (at, call) in calls.enumerate() {
            if call.cut != Cut::ForNow && call.asked_cut != Cut::ForNow {
                continue;
            }
            let found = call.found_in(&held, &sent, at);
            if call.cut == Cut::ForNow {
                call.cut = Cut::ForGood;
                if let Some(whole) = found.and_then(|held| held.result) {
                    call.output = shown(whole);
                    call.cut = Cut::Whole;
                }
            }
            if call.asked_cut == Cut::ForNow {
                call.asked_cut = Cut::ForGood;
                if let Some(held) = found {
                    call.asks(&held.arguments, Cut::Whole);
                }
            }
        }
    }

    /// A line of Glut's own.
    pub fn note(&mut self, text: impl Into<String>) {
        self.say(text, Tone::Quiet);
    }

    /// What a command offers, to pick from.
    pub fn offer(&mut self, list: List) {
        self.thought();
        self.said.push(Said::List(list));
    }

    /// A line of Glut's own, in `tone`.
    pub fn say(&mut self, text: impl Into<String>, tone: Tone) {
        self.thought();
        self.said.push(Said::Note {
            text: text.into(),
            tone,
        });
    }

    /// As [`Self::say`], for what happened beside the turn: the words still coming are not parted by it.
    pub fn aside(&mut self, text: impl Into<String>, tone: Tone) {
        let grows = self.streamed
            && matches!(self.said.last(), Some(Said::Answer { calls, .. }) if calls.is_empty())
            || matches!(self.said.last(), Some(Said::Thinking { live: true, .. }));
        if !grows {
            return self.say(text, tone);
        }
        let text = text.into();
        let before = self.said.len() - 1;
        self.said.insert(before, Said::Note { text, tone });
    }

    /// The subagent of the call `id` runs beside the turns, as `number` (#135).
    pub fn runs_beside(&mut self, id: &str, number: u64) {
        if let Some(call) = self.call(id).filter(|call| call.inner.is_some()) {
            call.beside = Some(number);
        }
    }

    /// The call whose subagent runs beside the turns as `number`, or did.
    fn beside(&mut self, number: u64) -> Option<&mut Call> {
        self.said.iter_mut().rev().find_map(|said| match said {
            Said::Answer { calls, .. } => {
                let mut calls = calls.iter_mut().rev();
                calls.find(|call| call.beside == Some(number))
            }
            _ => None,
        })
    }

    /// A step of the subagent that runs beside the turns as `number`. `in_copy` it has a copy of the project of its own:
    /// what its steps name is no file of the session's.
    pub fn beside_did(&mut self, number: u64, in_copy: bool, event: &Event) {
        if let Some(inner) = self.beside(number).and_then(|call| call.inner.as_mut()) {
            inner.event(event);
            if in_copy && matches!(event, Event::ToolCall { .. }) {
                inner.names_no_file();
            }
        }
    }

    fn names_no_file(&mut self) {
        for said in &mut self.said {
            if let Said::Answer { calls, .. } = said {
                calls.iter_mut().for_each(|call| call.file = None);
            }
        }
    }

    /// The subagent that ran beside the turns as `number` came to its end, for `reason`.
    pub fn beside_ended(&mut self, number: u64, reason: FinishReason, answer: Option<String>) {
        let answered = reason == FinishReason::Answered;
        // As a call that waited for one says it.
        let answer = answer.unwrap_or_else(|| match answered {
            true => String::new(),
            false => format!("error: the subagent stopped without answering: {reason:?}"),
        });
        self.came_back(number, answered, &answer);
    }

    /// It came back, `answered` or not: what still ran inside it ended with it.
    fn came_back(&mut self, number: u64, answered: bool, answer: &str) {
        let Some(call) = self.beside(number) else {
            return;
        };
        if let Some(inner) = &mut call.inner {
            inner.all_ended();
        }
        call.took = Some(call.began.elapsed());
        call.state = if answered {
            CallState::Done
        } else {
            CallState::Failed
        };
        call.output = shown(answer);
        call.cut = Cut::Whole;
    }

    /// A step of the turn under way. A subagent's steps go into the conversation of the call that started it.
    pub fn event(&mut self, event: &Event) {
        match event {
            Event::TextDelta { text, .. } => {
                self.streamed = true;
                self.chars += text.chars().count();
                self.words(text);
            }
            Event::AssistantText { text, .. } => {
                if !std::mem::take(&mut self.streamed) {
                    self.words(text);
                }
            }
            Event::ToolCall {
                id,
                name,
                arguments,
                ..
            } => {
                self.streamed = false;
                self.thought();
                // Not whole, they are no JSON any more.
                let whole = serde_json::from_str::<Value>(arguments).is_ok();
                let inner = Talk {
                    inside: true,
                    ..Talk::default()
                };
                let sent = arguments.chars().take(SENT_CHARS).collect();
                let mut call = Call::new(id, &text::clean(name), sent);
                call.inner = (name == TASK).then(|| Box::new(inner));
                call.asks(arguments, self.cut(!whole));
                match self.said.last_mut() {
                    Some(Said::Answer { calls, .. }) => calls.push(call),
                    _ => self.said.push(Said::Answer {
                        text: String::new(),
                        calls: vec![call],
                    }),
                }
            }
            Event::Permission {
                id,
                tool,
                target,
                allowed,
                reason,
                ..
            } => {
                let Some(call) = self.call(id) else { return };
                // What the call wanted beside it was judged, the call itself was not refused.
                if let Some(aside) = beside_the_call(&call.name, tool, target) {
                    if !allowed && !call.blocked.contains(&aside) {
                        call.blocked.push(aside);
                    }
                    return;
                }
                call.name_target(target);
                if !allowed {
                    call.state = CallState::Refused;
                    call.refused = Some(text::cut(
                        &text::clean(reason).replace('\n', " "),
                        TARGET_CHARS,
                    ));
                }
            }
            Event::ReasoningDelta { text, .. } => {
                self.chars += text.chars().count();
                self.think(text);
            }
            Event::Started { model, .. } => self.model = Some(text::clean(model)),
            // A provider that counts nothing leaves the guess standing.
            Event::Usage {
                input_tokens,
                output_tokens,
                ..
            } if *output_tokens > 0 => {
                self.read += input_tokens;
                self.counted += output_tokens;
                self.chars = 0;
            }
            // The owner's message sent while Glut worked, where the run took it in.
            Event::Steered { text, .. } => self.mine(text, &[]),
            Event::Masked { id, hidden, .. } => {
                if let Some(call) = self.call(id) {
                    call.hidden = hidden.len();
                }
            }
            Event::Sub { task, event, .. } if self.hand_on(task.as_deref(), event) => {}
            Event::ToolResult {
                id,
                ok,
                output,
                truncated,
                ..
            } => {
                let state = if *ok {
                    CallState::Done
                } else {
                    CallState::Failed
                };
                self.settle(id, state, output, self.cut(*truncated));
            }
            // Said below the call in the owner's language, so the lines for the model go from what it wrote.
            Event::ServicesMissed { id, missed, .. } => {
                if let Some(call) = self.call(id) {
                    call.output = glut::sandbox::asked::without_lines(&call.output, missed);
                }
                if let Some((note, tone)) = text::glut_note(event) {
                    self.say(text::clean(&note), tone);
                }
            }
            // What Glut itself says of a step — an error, a summary made, a word to the model —, as the terminal
            // and an editor say it.
            other => {
                if let Some((note, tone)) = text::glut_note(other) {
                    self.say(text::clean(&note), tone);
                }
            }
        }
    }

    /// How a text stands that came `cut` or not.
    fn cut(&self, cut: bool) -> Cut {
        match (cut, self.inside) {
            (false, _) => Cut::Whole,
            (true, false) => Cut::ForNow,
            (true, true) => Cut::ForGood,
        }
    }

    /// Words of the model: on to the answer under way, or a new one after calls — the next step's.
    fn words(&mut self, words: &str) {
        self.thought();
        let words = text::clean(words);
        match self.said.last_mut() {
            Some(Said::Answer { text, calls }) if calls.is_empty() => text.push_str(&words),
            _ => self.said.push(Said::Answer {
                text: words,
                calls: Vec::new(),
            }),
        }
    }

    /// A piece of the model's thinking: on to the thought under way, or a new one.
    fn think(&mut self, piece: &str) {
        let piece = text::clean(piece);
        match self.said.last_mut() {
            Some(Said::Thinking { text, live: true }) => text.push_str(&piece),
            _ => self.said.push(Said::Thinking {
                text: piece,
                live: true,
            }),
        }
    }

    /// The thought under way is complete: something else comes after it.
    fn thought(&mut self) {
        if let Some(Said::Thinking { live, .. }) = self.said.last_mut() {
            *live = false;
        }
    }

    /// A subagent's event into its own conversation: that of the call `task`, or — from a log written before events
    /// named it — of the last one still running. `false` where there is none.
    fn hand_on(&mut self, task: Option<&str>, event: &Event) -> bool {
        let inner = self.said.iter_mut().rev().find_map(|said| match said {
            Said::Answer { calls, .. } => calls
                .iter_mut()
                .rev()
                .filter(|call| match task {
                    Some(task) => call.id == task,
                    None => call.state == CallState::Running,
                })
                .find_map(|call| call.inner.as_mut()),
            _ => None,
        });
        let Some(inner) = inner else { return false };
        inner.event(event);
        true
    }

    /// The call `id`, the latest of that id: Glut numbers a reply's calls itself where the provider names none, so the
    /// same ids come again with every reply.
    fn call(&mut self, id: &str) -> Option<&mut Call> {
        self.said.iter_mut().rev().find_map(|said| match said {
            Said::Answer { calls, .. } => calls.iter_mut().rev().find(|call| call.id == id),
            _ => None,
        })
    }

    /// The call `id` came to `state` with `output`, `cut` as that came. One refused before stays so where
    /// it failed: its failed result is that refusal.
    fn settle(&mut self, id: &str, state: CallState, output: &str, cut: Cut) {
        // One beside the turns is told of by its own end.
        let Some(call) = self.call(id).filter(|call| call.beside.is_none()) else {
            return;
        };
        // What still ran inside it ended with it.
        if let Some(inner) = &mut call.inner {
            inner.all_ended();
        }
        call.took = Some(call.began.elapsed());
        if call.state != CallState::Refused || state == CallState::Done {
            call.state = state;
        }
        call.output = shown(output);
        call.cut = cut;
    }

    /// The call `id` writes to the agent `written` as a number there: it reads as the owner calls that one now.
    pub fn addressed(&mut self, id: &str, written: &str, called: &str) {
        let Some(call) = self.call(id) else { return };
        let text = call.target.strip_prefix(written);
        if let Some(text) = text.and_then(|text| text.strip_prefix(": ")) {
            call.target = format!("{}: {text}", one_line(called));
        }
    }

    /// The turn ended: a call still running never will, but for the subagents beside it.
    pub fn ended(&mut self) {
        self.ends(false);
    }

    /// The session ended, or one is read back: nothing runs any more.
    pub fn all_ended(&mut self) {
        self.ends(true);
    }

    fn ends(&mut self, all: bool) {
        self.streamed = false;
        self.thought();
        for said in &mut self.said {
            if let Said::Answer { calls, .. } = said {
                let runs = |call: &&mut Call| call.state == CallState::Running;
                let ends = |call: &&mut Call| runs(call) && (all || call.beside.is_none());
                for call in calls.iter_mut().filter(ends) {
                    call.state = CallState::Failed;
                    call.took = Some(call.began.elapsed());
                    if let Some(inner) = &mut call.inner {
                        inner.all_ended();
                    }
                }
            }
        }
    }

    /// The model's last answer that says anything, as it wrote it: for a screen reader once the turn ended, and to copy.
    pub fn last_answer(&self) -> Option<&str> {
        self.said.iter().rev().find_map(|said| match said {
            Said::Answer { text, .. } if !text.trim().is_empty() => Some(text.as_str()),
            _ => None,
        })
    }
}

impl Call {
    /// Whether there is something to read under its row.
    pub fn unfolds(&self) -> bool {
        self.inner.is_some() || !self.output.trim().is_empty() || self.asked.is_some()
    }

    /// What it is about in the gate's words, where its arguments came cut before they said it.
    fn name_target(&mut self, target: &str) {
        if self.target.is_empty() {
            self.target = one_line(target);
        }
    }
}

impl Call {
    /// Takes in what it was called with: what it is about, for its row, and what is read under it.
    fn asks(&mut self, arguments: &str, cut: Cut) {
        let field = |key: &str| field_of(arguments, key).filter(|text| !text.trim().is_empty());
        self.asked_cut = cut;
        self.file = Named::by(&self.name, arguments);
        self.renames = self.name == LSP && field("op").as_deref() == Some("rename");
        if self.renames {
            let part = |key: &str| one_line(&field(key).unwrap_or_default());
            self.target = format!("{} → {}", part("symbol"), part("new_name"));
            self.asked = listed(arguments);
            return;
        }
        if let Some((target, whole)) = among_agents(&self.name, arguments) {
            self.target = one_line(&target);
            self.asked = Some(ask::head_and_tail(&text::clean(&whole), OUTPUT_CHARS));
            return;
        }
        let named = TARGET_KEYS.iter().find_map(|key| Some((*key, field(key)?)));
        let foreign = FOREIGN.iter().any(|own| self.name.starts_with(own));
        let all = listed(arguments).filter(|_| foreign || named.is_none());
        // Cut they are no list any more: their beginning as it came says more than nothing.
        let raw =
            (cut != Cut::Whole && (foreign || named.is_none())).then(|| text::clean(arguments));
        let Some((key, text)) = named else {
            self.target = all.as_deref().map(one_line).unwrap_or_default();
            self.asked = all.or(raw);
            return;
        };
        let target = one_line(&text);
        self.target = match field("agent") {
            Some(agent) if self.name == TASK => format!("{}: {target}", one_line(&agent)),
            _ => target,
        };
        if all.is_none() && raw.is_none() {
            self.called = called(arguments, |said| {
                said == key || self.name == TASK && ["agent", "prompt"].contains(&said)
            });
        }
        // A subagent's order says more than its title.
        let text = field("prompt")
            .filter(|_| self.name == TASK)
            .unwrap_or(text);
        let whole = text::clean(text.trim());
        let long = whole.contains('\n') || whole.chars().count() > ROW_CHARS;
        self.asked = all.or(raw).or_else(|| {
            (long || RAN_KEYS.contains(&key)).then(|| ask::head_and_tail(&whole, OUTPUT_CHARS))
        });
    }

    /// This call among those the conversation holds, `at` being its place among all those `sent`. Its id alone does not
    /// tell: a provider without ids of its own has the same ones in every reply. Its result does not either, for Glut
    /// may have shortened it before the model read it.
    fn found_in<'a>(
        &self,
        held: &'a [Held<'a>],
        sent: &[(String, String)],
        at: usize,
    ) -> Option<&'a Held<'a>> {
        let mine = |id: &str, arguments: &str| id == self.id && arguments == self.sent;
        let alike: Vec<&Held> = held
            .iter()
            .filter(|held| held.id == self.id && held.arguments.starts_with(&self.sent))
            .collect();
        let before = sent[..at]
            .iter()
            .filter(|(id, sent)| mine(id, sent))
            .count();
        let all = sent.iter().filter(|(id, sent)| mine(id, sent)).count();
        if alike.len() == all {
            return alike.get(before).copied();
        }
        // Some of them went with a summary, or never joined the conversation: only the result's own words tell them.
        alike.into_iter().rev().find(|held| {
            held.result
                .is_some_and(|result| text::clean(result).starts_with(&self.output))
        })
    }
}

/// A call as the conversation holds it, and what it gave back there.
struct Held<'a> {
    id: &'a str,
    /// As it ran: what its event said, a full path into the folder made relative ([`inside`]).
    arguments: Cow<'a, str>,
    result: Option<&'a str>,
}

/// The calls of `conversation` in their order.
fn held<'a>(conversation: &'a [Message], cwd: &Path) -> Vec<Held<'a>> {
    let mut held: Vec<Held> = Vec::new();
    for message in conversation {
        held.extend(message.tool_calls.iter().map(|call| Held {
            id: &call.id,
            arguments: inside::arguments(&call.function.name, &call.function.arguments, cwd),
            result: None,
        }));
        if message.role == Role::Tool
            && let Some(id) = &message.tool_call_id
            && let Some(asked) = held
                .iter_mut()
                .rev()
                .find(|held| held.id == id && held.result.is_none())
        {
            asked.result = Some(message.content.as_deref().unwrap_or_default());
        }
    }
    held
}

/// A result as it stands under its step: cleaned, a long one's head and tail. How much is missing counts what Glut left
/// out of it before the model read it, too.
fn shown(result: &str) -> String {
    let result = text::clean(result);
    let whole = result
        .split_once(LEFT_OUT)
        .and_then(|(_, note)| {
            note.split_once(" of ")?
                .1
                .split_once(" characters left out")
        })
        .and_then(|(whole, _)| whole.parse().ok())
        .unwrap_or_default();
    ask::head_and_tail_of(&result, OUTPUT_CHARS, whole)
}

/// Every call of the answers in `said`.
fn calls_of(said: &[Said]) -> impl DoubleEndedIterator<Item = &Call> {
    placed_calls(said).map(|(_, call)| call)
}

/// Every call of `said`, with where it stands.
fn placed_calls(said: &[Said]) -> impl DoubleEndedIterator<Item = (Place, &Call)> {
    said.iter().enumerate().flat_map(|(entry, said)| {
        let calls = match said {
            Said::Answer { calls, .. } => calls.as_slice(),
            _ => &[],
        };
        let calls = calls.iter().enumerate();
        calls.map(move |(at, call)| ((entry, at), call))
    })
}

/// A call's arguments as they are, a line for each; `None` where there are none, or they came cut.
fn listed(arguments: &str) -> Option<String> {
    let Ok(Value::Object(fields)) = serde_json::from_str(arguments) else {
        return None;
    };
    let lines: Vec<String> = fields
        .iter()
        .map(|(name, value)| match value.as_str() {
            Some(text) => format!("{name}: {text}"),
            None => format!("{name}: {value}"),
        })
        .collect();
    let all = text::clean(&lines.join("\n"));
    (!all.is_empty()).then(|| ask::head_and_tail(&all, OUTPUT_CHARS))
}

/// The texts of a call's `arguments` but those in the fields `said` elsewhere; nothing where they came cut.
fn called(arguments: &str, said: impl Fn(&str) -> bool) -> String {
    let Ok(Value::Object(fields)) = serde_json::from_str(arguments) else {
        return String::new();
    };
    let mut texts = Vec::new();
    for (_, value) in fields.iter().filter(|(name, _)| !said(name)) {
        finder::texts_in(value, &mut texts);
    }
    ask::head_and_tail(text::clean(&texts.join("\n\n")).trim(), CALLED_CHARS)
}

/// `text` cleaned, on one line and cut for a row.
fn one_line(text: &str) -> String {
    text::cut(&text::clean(text).replace('\n', " "), TARGET_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_to_another_agent_names_it_as_the_owner_does() {
        let mut talk = Talk::default();
        let arguments = r#"{"pane":"2","text":"2: is mine"}"#;
        talk.event(&Event::tool_call(1, "c1", "tell", arguments));
        talk.addressed("c1", "2", "Fix the parser");
        let call = talk.call("c1").expect("it stands");
        assert_eq!(call.target, "Fix the parser: 2: is mine");
        assert_eq!(call.asked.as_deref(), Some("2: is mine"));
    }

    #[test]
    fn a_missed_service_is_told_below_the_call_and_not_twice() {
        let missed = glut::sandbox::asked::Missed {
            program: "app".into(),
            service: "com.apple.windowserver.active".into(),
            opens: glut::sandbox::asked::Opens::Windows,
        };
        let mut talk = Talk::default();
        talk.event(&Event::tool_call(1, "c1", "bash", r#"{"command":"./app"}"#));
        let answer = format!("no\n{}[exit code 1]", missed.line(true));
        talk.event(&Event::tool_result(1, "c1", "bash", false, &answer));
        talk.event(&Event::ServicesMissed {
            turn: 1,
            id: "c1".into(),
            missed: vec![missed],
        });
        let call = talk.call("c1").expect("it stands");
        assert_eq!(call.output, "no\n[exit code 1]");
        let told = matches!(talk.said.last(), Some(Said::Note { text, .. })
            if text.contains("/sandbox windows on") && !text.contains("windowserver"));
        assert!(told, "{:?}", talk.said);
    }

    #[test]
    fn a_kept_conversation_shows_as_it_went() {
        let mut session = Session::new(std::path::Path::new("/w"), "p", "m");
        session.conversation = serde_json::from_value(serde_json::json!([
            {"role": "system", "content": "rules"},
            {"role": "user", "content": "look"},
            {"role": "user", "content": "[glut] a reminder"},
            {"role": "assistant", "content": "Looking.", "tool_calls": [
                {"id": "c1", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"a\"}"}},
                {"id": "c2", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"b\"}"}},
                {"id": "c3", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"c\"}"}}
            ]},
            {"role": "tool", "tool_call_id": "c1", "content": "text"},
            {"role": "tool", "tool_call_id": "c2", "content": "error: no such file"},
            {"role": "assistant", "content": "Done."}
        ]))
        .expect("a conversation");
        let said = Talk::of(&session).said;
        let [
            Said::Mine { text: mine, .. },
            Said::Answer { text, calls },
            Said::Answer { text: last, .. },
        ] = said.as_slice()
        else {
            panic!("a message and two answers: {said:?}");
        };
        assert_eq!(
            (mine.as_str(), text.as_str(), last.as_str()),
            ("look", "Looking.", "Done.")
        );
        let states: Vec<CallState> = calls.iter().map(|call| call.state).collect();
        assert_eq!(
            states,
            [CallState::Done, CallState::Failed, CallState::Failed]
        );
    }

    fn delta(text: &str) -> Event {
        Event::TextDelta {
            turn: 1,
            text: text.into(),
        }
    }

    fn call(id: &str, arguments: &str) -> Event {
        Event::ToolCall {
            turn: 1,
            id: id.into(),
            name: "read_file".into(),
            arguments: arguments.into(),
        }
    }

    #[test]
    fn streamed_words_make_one_answer_and_the_whole_text_is_not_added_again() {
        let mut talk = Talk::default();
        talk.mine("hi", &[]);
        talk.event(&delta("Hel"));
        talk.event(&delta("lo"));
        talk.event(&Event::AssistantText {
            turn: 1,
            text: "Hello".into(),
        });
        assert_eq!(
            talk.said,
            vec![
                Said::Mine {
                    text: "hi".into(),
                    images: Vec::new(),
                    names: Vec::new(),
                    at: None,
                },
                Said::Answer {
                    text: "Hello".into(),
                    calls: vec![]
                }
            ]
        );
    }

    #[test]
    fn a_step_names_its_file_but_for_one_in_a_copy_of_its_own() {
        let mut talk = Talk::default();
        talk.event(&call("c1", r#"{"path":"src/main.rs"}"#));
        let named = |talk: &Talk| talk.calls().filter(|call| call.file.is_some()).count();
        assert_eq!(named(&talk), 1);
        for (number, in_copy) in [(1, false), (2, true)] {
            let task = format!("t{number}");
            talk.event(&Event::tool_call(1, &task, "task", r#"{"prompt":"x"}"#));
            talk.runs_beside(&task, number);
            talk.beside_did(number, in_copy, &call("s1", r#"{"path":"src/main.rs"}"#));
            let inner = talk.beside(number).and_then(|call| call.inner.as_ref());
            let inner = inner.expect("its own conversation");
            assert_eq!(named(inner), usize::from(!in_copy), "{in_copy}");
        }
    }

    #[test]
    fn calls_go_under_their_answer_and_the_next_words_start_a_new_one() {
        let mut talk = Talk::default();
        talk.event(&delta("Let me look."));
        talk.event(&call("c1", r#"{"path":"src/main.rs"}"#));
        talk.event(&Event::ToolResult {
            turn: 1,
            id: "c1".into(),
            name: "read_file".into(),
            ok: true,
            output: String::new(),
            truncated: false,
        });
        talk.event(&delta("Done."));
        let [Said::Answer { calls, .. }, Said::Answer { text, .. }] = talk.said.as_slice() else {
            panic!("two answers: {:?}", talk.said);
        };
        assert_eq!(calls[0].target, "src/main.rs");
        assert_eq!(calls[0].state, CallState::Done);
        assert_eq!(text, "Done.");
    }

    #[test]
    fn a_refused_call_stays_refused_when_its_failed_result_comes() {
        let mut talk = Talk::default();
        talk.event(&Event::ToolCall {
            turn: 1,
            id: "c1".into(),
            name: "bash".into(),
            arguments: r#"{"command":"rm -rf x"}"#.into(),
        });
        talk.event(&Event::Permission {
            turn: 1,
            id: "c1".into(),
            tool: "bash".into(),
            target: "rm -rf x".into(),
            allowed: false,
            reason: "asked, refused".into(),
        });
        talk.event(&Event::ToolResult {
            turn: 1,
            id: "c1".into(),
            name: "bash".into(),
            ok: false,
            output: String::new(),
            truncated: false,
        });
        let Some(Said::Answer { calls, .. }) = talk.said.last() else {
            panic!("an answer");
        };
        assert_eq!(calls[0].state, CallState::Refused);
        assert_eq!(calls[0].refused.as_deref(), Some("asked, refused"));
    }

    #[test]
    fn a_thought_grows_in_one_piece_and_ends_where_the_answer_begins() {
        let mut talk = Talk::default();
        for piece in ["Let me ", "see."] {
            talk.event(&Event::ReasoningDelta {
                turn: 1,
                text: piece.into(),
            });
        }
        let thought = |live| Said::Thinking {
            text: "Let me see.".into(),
            live,
        };
        assert_eq!(talk.said, [thought(true)]);
        talk.event(&delta("Here."));
        assert_eq!(talk.said.first(), Some(&thought(false)));
        assert_eq!(talk.last_answer(), Some("Here."));
    }

    /// The calls of the last answer.
    fn last_calls(talk: &Talk) -> &[Call] {
        match talk.said.last() {
            Some(Said::Answer { calls, .. }) => calls,
            other => panic!("an answer: {other:?}"),
        }
    }

    #[test]
    fn a_long_result_comes_cut_and_is_whole_with_its_end_once_the_turn_ended() {
        let mut talk = Talk::default();
        talk.event(&call("c1", "{}"));
        let long = format!("start\u{202e}{}the end", "x".repeat(OUTPUT_CHARS * 2));
        talk.event(&Event::tool_result(1, "c1", "read_file", true, &long));
        let head = &last_calls(&talk)[0];
        assert_eq!(head.cut, Cut::ForNow, "said to be cut");
        assert!(head.output.starts_with("startx") && !head.output.contains("the end"));
        // Another step's of the same id is another's.
        let mut conversation = answered("c1", "read_file", r#"{"path":"b"}"#, "something else");
        conversation.extend(answered("c1", "read_file", "{}", &long));
        talk.fill(&conversation, Path::new("/w"));
        let whole = &last_calls(&talk)[0];
        assert!(whole.cut == Cut::Whole && whole.output.ends_with("the end"));
        assert!(whole.output.chars().count() < OUTPUT_CHARS + 200, "bounded");
    }

    #[test]
    fn a_call_whose_arguments_came_cut_still_says_what_it_is_about() {
        let long = "line \\ \"path\": \"no\"\n".repeat(400);
        let arguments = serde_json::json!({"path": "src/über.rs", "content": long}).to_string();
        let mut talk = Talk::default();
        talk.event(&Event::tool_call(1, "c1", "write_file", &arguments));
        // The content first, cut before the path came: the gate names it.
        let content = serde_json::json!({ "content": long }).to_string();
        let later = format!("{},\"path\":\"b.rs\"}}", &content[..content.len() - 1]);
        talk.event(&Event::tool_call(1, "c2", "write_file", &later));
        talk.event(&Event::Permission {
            turn: 1,
            id: "c2".into(),
            tool: "write_file".into(),
            target: "b.rs".into(),
            allowed: true,
            reason: "mode".into(),
        });
        let targets: Vec<&str> = last_calls(&talk)
            .iter()
            .map(|c| c.target.as_str())
            .collect();
        assert_eq!(targets, ["src/über.rs", "b.rs"]);
        assert_eq!(field_of(r#"{"path":"a\u00"#, "path").as_deref(), Some("a"));
    }

    #[test]
    fn a_command_kept_from_a_host_is_not_refused_itself() {
        let mut talk = Talk::default();
        talk.event(&call("c1", r#"{"command":"npm install"}"#));
        for _ in 0..2 {
            talk.event(&Event::Permission {
                turn: 1,
                id: "c1".into(),
                tool: "network".into(),
                target: "stats.example".into(),
                allowed: false,
                reason: "rule".into(),
            });
        }
        talk.event(&Event::tool_result(
            1,
            "c1",
            "bash",
            true,
            "added 3 packages",
        ));
        let call = &last_calls(&talk)[0];
        assert_eq!(call.state, CallState::Done);
        assert_eq!(call.output, "added 3 packages");
        let host = Aside::Host("stats.example".into());
        assert_eq!(call.blocked, [host], "said once");
    }

    #[test]
    fn an_edit_whose_language_server_was_refused_is_made() {
        let mut talk = Talk::default();
        talk.event(&Event::ToolCall {
            turn: 1,
            id: "c1".into(),
            name: "edit_file".into(),
            arguments: r#"{"path":"src/a.rs"}"#.into(),
        });
        talk.event(&Event::Permission {
            turn: 1,
            id: "c1".into(),
            tool: "bash".into(),
            target: "/opt/bin/rust-analyzer".into(),
            allowed: false,
            reason: "refused when asked (mode build)".into(),
        });
        talk.event(&Event::tool_result(1, "c1", "edit_file", true, "changed"));
        let call = &last_calls(&talk)[0];
        assert_eq!((call.state, call.refused.as_ref()), (CallState::Done, None));
        assert_eq!(call.blocked, [Aside::Server("rust-analyzer".into())]);
    }

    #[test]
    fn steps_of_the_same_id_keep_their_own_results() {
        let mut talk = Talk::default();
        for output in ["first", "second"] {
            talk.event(&call("call_0", "{}"));
            talk.event(&Event::tool_result(1, "call_0", "read_file", true, output));
        }
        let outputs: Vec<&str> = last_calls(&talk)
            .iter()
            .map(|c| c.output.as_str())
            .collect();
        assert_eq!(outputs, ["first", "second"]);
        assert!(talk.calls().all(|call| call.state == CallState::Done));
    }

    #[test]
    fn a_turns_tokens_are_guessed_until_they_are_counted() {
        let mut talk = Talk::default();
        talk.begin();
        talk.event(&delta(&"x".repeat(40)));
        assert_eq!(talk.tokens(), 10);
        talk.event(&Event::Usage {
            turn: 1,
            input_tokens: 5,
            cached_input_tokens: 0,
            output_tokens: 7,
        });
        assert_eq!(talk.tokens(), 7);
        assert!(talk.running().is_some());
    }

    #[test]
    fn a_subagents_steps_stay_in_the_call_that_started_it() {
        let mut talk = Talk::default();
        for id in ["t1", "t2"] {
            talk.event(&Event::tool_call(1, id, TASK, r#"{"description":"look"}"#));
        }
        talk.event(&Event::Sub {
            depth: 1,
            task: Some("t1".into()),
            event: Box::new(call("inner", r#"{"path":"a"}"#)),
        });
        talk.event(&Event::tool_result(1, "t1", TASK, true, "found"));
        let [Said::Answer { calls, .. }] = talk.said.as_slice() else {
            panic!("one answer: {:?}", talk.said);
        };
        let steps = |at: usize| calls[at].inner.as_ref().map(|inner| inner.said.len());
        assert_eq!((steps(0), steps(1)), (Some(1), Some(0)));
        assert_eq!(calls[0].output, "found");
        let Some(Said::Answer { calls: inner, .. }) =
            calls[0].inner.as_ref().and_then(|inner| inner.said.last())
        else {
            panic!("the subagent's step");
        };
        assert_eq!(inner[0].state, CallState::Failed, "it ended with its call");
    }

    #[test]
    fn a_target_is_one_clean_line() {
        let target = |arguments: &str| {
            let mut talk = Talk::default();
            talk.event(&call("c1", arguments));
            last_calls(&talk)[0].target.clone()
        };
        assert_eq!(target("{\"command\":\"echo a\\nb\u{202e}\"}"), "echo a b");
        assert_eq!(target("not json"), "");
    }

    #[test]
    fn a_call_to_another_agent_says_to_whom_and_what() {
        let step = |name: &str, arguments: &str| {
            let mut talk = Talk::default();
            talk.event(&Event::ToolCall {
                turn: 1,
                id: "c1".into(),
                name: name.into(),
                arguments: arguments.into(),
            });
            let call = &last_calls(&talk)[0];
            (call.target.clone(), call.asked.clone().unwrap_or_default())
        };
        let (target, asked) = step(tell::NAME, r#"{"pane":"2","text":"the parser\nis mine"}"#);
        assert_eq!(
            (&*target, &*asked),
            ("2: the parser is mine", "the parser\nis mine")
        );
        assert_eq!(step(tell::NAME, r#"{"text":"hello"}"#).0, "hello");
        let two = r#"{"helpers":[{"name":"docs","task":"write"},{"name":"tests","task":"run"}]}"#;
        let (target, asked) = step(glut::TEAM_TOOLS[0], two);
        assert_eq!(
            (&*target, &*asked),
            ("docs, tests", "docs: write\ntests: run")
        );
    }

    #[test]
    fn a_call_still_running_at_the_end_failed() {
        let mut talk = Talk::default();
        talk.event(&call("c1", "{}"));
        talk.ended();
        let Some(Said::Answer { calls, .. }) = talk.said.last() else {
            panic!("an answer");
        };
        assert_eq!(calls[0].state, CallState::Failed);
    }

    fn usage(output_tokens: u64) -> Event {
        Event::Usage {
            turn: 1,
            input_tokens: 1,
            cached_input_tokens: 0,
            output_tokens,
        }
    }

    /// A subagent that read `text` and gave out 5000 tokens.
    fn subagent(talk: &mut Talk, text: &str) {
        talk.event(&Event::tool_call(
            1,
            "t1",
            TASK,
            r#"{"description":"look"}"#,
        ));
        for event in [
            Event::tool_call(1, "i1", "read_file", r#"{"path":"a"}"#),
            Event::tool_result(1, "i1", "read_file", true, text),
            usage(5_000),
        ] {
            talk.event(&Event::Sub {
                depth: 1,
                task: Some("t1".into()),
                event: Box::new(event),
            });
        }
        talk.event(&Event::tool_result(1, "t1", TASK, true, "found"));
    }

    #[test]
    fn the_next_turn_counts_its_own_tokens() {
        let mut talk = Talk::default();
        talk.mine("one", &[]);
        talk.begin();
        subagent(&mut talk, "text");
        assert_eq!(talk.tokens(), 5_000);
        talk.ended();
        talk.mine("two", &[]);
        talk.begin();
        assert_eq!(talk.tokens(), 0);
    }

    #[test]
    fn what_no_conversation_keeps_is_not_promised() {
        let mut talk = Talk::default();
        subagent(&mut talk, &"x".repeat(5_000));
        let inner = |talk: &Talk| -> Option<Cut> {
            let inner = talk.calls().next()?.inner.as_ref()?;
            Some(inner.calls().next()?.cut)
        };
        assert_eq!(inner(&talk), Some(Cut::ForGood), "a subagent's");
        talk.event(&Event::tool_call(1, "c1", "read_file", r#"{"path":"b"}"#));
        talk.event(&Event::tool_result(
            1,
            "c1",
            "read_file",
            true,
            &"y".repeat(5_000),
        ));
        talk.ended();
        talk.fill(&[], Path::new("/w"));
        assert_eq!(talk.calls().last().map(|call| call.cut), Some(Cut::ForGood));
    }

    #[test]
    fn a_long_command_says_that_it_came_cut_and_is_whole_with_its_end_once_the_turn_ended() {
        let command = format!(
            "cat > a.sh <<'E'\n{}\nrm -rf build",
            "echo hello\n".repeat(400)
        );
        let arguments = serde_json::json!({ "command": command }).to_string();
        let mut talk = Talk::default();
        talk.event(&Event::tool_call(1, "c1", "bash", &arguments));
        assert_eq!(last_calls(&talk)[0].asked_cut, Cut::ForNow);
        talk.event(&Event::tool_result(1, "c1", "bash", true, "ok"));
        talk.ended();
        let message: Message = serde_json::from_value(serde_json::json!({
            "role": "assistant", "content": null, "tool_calls": [
                {"id": "c1", "type": "function", "function": {"name": "bash", "arguments": arguments}}]
        }))
        .expect("a message");
        talk.fill(&[message], Path::new("/w"));
        let call = &last_calls(&talk)[0];
        assert_eq!(call.asked_cut, Cut::Whole);
        assert!(
            call.asked
                .as_deref()
                .is_some_and(|asked| asked.ends_with("rm -rf build"))
        );
        assert!(call.target.starts_with("cat > a.sh"));
    }

    /// The turn says a full path into the folder as the relative one, the conversation as the model wrote it: still one
    /// call, live and opened again.
    #[test]
    fn a_file_named_by_its_full_path_is_the_same_step_in_the_conversation() {
        let content = "line\n".repeat(OUTPUT_CHARS);
        let written = |path: &str| {
            serde_json::json!({ "path": path, "content": content.as_str() }).to_string()
        };
        let conversation = answered("c1", "write_file", &written("/w/src/a.rs"), "written");
        let mut talk = Talk::default();
        talk.event(&Event::tool_call(
            1,
            "c1",
            "write_file",
            &written("src/a.rs"),
        ));
        assert_eq!(last_calls(&talk)[0].asked_cut, Cut::ForNow);
        talk.event(&Event::tool_result(1, "c1", "write_file", true, "written"));
        talk.ended();
        talk.fill(&conversation, Path::new("/w"));
        assert_eq!(last_calls(&talk)[0].asked_cut, Cut::Whole);
        assert_eq!(last_calls(&talk)[0].target, "src/a.rs");
        let mut session = Session::new(Path::new("/w"), "p", "m");
        session.conversation = conversation;
        assert_eq!(last_calls(&Talk::of(&session))[0].target, "src/a.rs");
    }

    #[test]
    fn a_step_says_what_it_was_called_with() {
        let asked = |name: &str, arguments: &str| {
            let mut talk = Talk::default();
            talk.event(&Event::tool_call(1, "c1", name, arguments));
            let call = &last_calls(&talk)[0];
            (call.target.clone(), call.asked.clone())
        };
        let (target, all) = asked("mcp__github__merge", r#"{"owner":"x","number":7}"#);
        assert_eq!(target, "owner: x number: 7");
        assert_eq!(all.as_deref(), Some("owner: x\nnumber: 7"));
        assert_eq!(
            asked("bash", r#"{"command":"ls"}"#).1.as_deref(),
            Some("ls"),
            "a command always"
        );
        assert_eq!(
            asked("read_file", r#"{"path":"a.rs"}"#).1,
            None,
            "a short path stands in the row"
        );
        let task = r#"{"agent":"reviewer","description":"tests","prompt":"Which are missing?"}"#;
        assert_eq!(asked(TASK, task).0, "reviewer: tests");
        let (target, _) = asked(
            "lsp",
            r#"{"op":"rename","path":"a","symbol":"old","new_name":"new"}"#,
        );
        assert_eq!(target, "old → new");
        assert_eq!(asked("list_dir", "{}"), (String::new(), None));
    }

    fn answered(id: &str, name: &str, arguments: &str, result: &str) -> Vec<Message> {
        serde_json::from_value(serde_json::json!([
            {"role": "assistant", "content": null, "tool_calls": [
                {"id": id, "type": "function", "function": {"name": name, "arguments": arguments}}]},
            {"role": "tool", "tool_call_id": id, "content": result}
        ]))
        .expect("messages")
    }

    #[test]
    fn a_result_glut_shortened_or_quoted_before_the_model_read_it_is_found_all_the_same() {
        let failure = "adds_wrong ... FAILED";
        let raw = format!("{}{failure}", "test adds ... ok\n".repeat(200));
        for kept in [
            format!("[Glut compacted this output: 200 passed]\n{failure}"),
            raw.replace("test adds", "[quoted glut] adds"),
        ] {
            let asked = r#"{"command":"cargo test"}"#;
            let mut talk = Talk::default();
            talk.event(&Event::tool_call(1, "call_0", "bash", asked));
            talk.event(&Event::tool_result(1, "call_0", "bash", true, &raw));
            assert!(!last_calls(&talk)[0].output.contains(failure), "came cut");
            talk.ended();
            talk.fill(&answered("call_0", "bash", asked, &kept), Path::new("/w"));
            let call = &last_calls(&talk)[0];
            assert_eq!(call.cut, Cut::Whole);
            assert!(call.output.contains(failure), "{}", call.output);
        }
    }

    #[test]
    fn the_same_command_run_twice_under_one_id_gets_each_its_own_result() {
        let asked = r#"{"command":"cargo test"}"#;
        let raw = "test adds ... ok\n".repeat(200);
        let mut talk = Talk::default();
        let mut conversation = Vec::new();
        for end in ["first", "second"] {
            talk.event(&Event::tool_call(1, "call_0", "bash", asked));
            talk.event(&Event::tool_result(1, "call_0", "bash", true, &raw));
            conversation.extend(answered("call_0", "bash", asked, &format!("[short] {end}")));
        }
        talk.ended();
        // One went with a summary: which is left cannot be told, so neither is claimed whole.
        let mut summed = talk.clone();
        summed.fill(&conversation[2..], Path::new("/w"));
        assert!(summed.calls().all(|call| call.cut == Cut::ForGood));
        talk.fill(&conversation, Path::new("/w"));
        let ends: Vec<&str> = talk.calls().map(|call| call.output.as_str()).collect();
        assert_eq!(ends, ["[short] first", "[short] second"]);
    }

    #[test]
    fn a_very_long_result_says_how_much_of_the_whole_is_missing() {
        let kept = format!(
            "{}\n\n[… 170000 of 200000 characters left out of the middle; `read_full_result` with id \"t-1\" and an \
             offset reads the whole text …]\n\n{}",
            "a".repeat(15_000),
            "b".repeat(15_000)
        );
        let missing = (200_000 - OUTPUT_CHARS).to_string();
        assert!(shown(&kept).contains(&missing), "{}", shown(&kept));
        assert_eq!(shown("short"), "short");
    }

    #[test]
    fn a_servers_call_that_came_cut_shows_its_beginning() {
        let asked = serde_json::json!({"owner": "x", "body": "b ".repeat(2_000)}).to_string();
        let mut talk = Talk {
            inside: true,
            ..Talk::default()
        };
        talk.event(&Event::tool_call(
            1,
            "c1",
            "mcp__github__create_issue",
            &asked,
        ));
        let call = &last_calls(&talk)[0];
        assert!(
            call.asked
                .as_ref()
                .is_some_and(|asked| asked.starts_with('{'))
        );
        assert_eq!(call.asked_cut, Cut::ForGood);
    }
}
