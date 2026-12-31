//! The session on the screen: what is shown, and what a key, a click, a command or a step of the run changes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{
    Event as TermEvent, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use glut::paths::Real as _;
use glut::permissions::settings::NotifyWhen;
use glut::permissions::{Answer, AskRequest, Mode};
use glut::providers::Providers;
use glut::{Cancel, Effort, Event, FinishReason, Message, Usage};
use glut_app::given::{self, READING_MOST, Taken};
use glut_app::rewind;
use tokio::sync::{mpsc, oneshot};

use crate::beside::{self, Beside, CLOSING, Worker};
use crate::held::{self, By};
use crate::host::Signal;
use crate::ide::{Found, Link, Look, Word};
use crate::input::Input;
use crate::mail::{Delivered, Files, Mail, Stands, Step, Why};
use crate::picker::{Item, Pick, Picker};
use crate::prefs::{self, Prefs};
use crate::select::{self, Copied, Point, Selection};
use crate::session::{self, Engine, Parts, Report};
use crate::shell::owners_command;
use crate::store::Session;
use crate::tell::Sender;
use crate::transcript::{Thinking, Tone, Transcript};

/// How long a second Ctrl+C has to come to quit.
const QUIT_WINDOW: Duration = Duration::from_millis(1500);
/// How many lines the mouse wheel scrolls.
const WHEEL_LINES: usize = 3;
/// How long a question is on the screen before a key answers it.
const ASK_SETTLE: Duration = glut_app::ask::SETTLE;
/// How many images and documents are read at once beside the screen.
const READ_AT_ONCE: usize = 4;
/// What is read for the message beside the screen.
enum Read {
    /// An image: the dropped file's name (`None`: the clipboard's), and how to read it.
    Image(
        Option<String>,
        Box<dyn FnOnce() -> Result<Vec<u8>, String> + Send>,
    ),
    /// The document at this path; `named` where the message names it already.
    Document {
        path: std::path::PathBuf,
        named: bool,
    },
}

impl Read {
    /// Begins to read it on a thread of its own: where what came of it is told, and what to tell of one that takes too
    /// long.
    fn begin(
        self,
        parts: &Arc<Parts>,
        images: Option<bool>,
    ) -> (std::sync::mpsc::Receiver<Report>, Report) {
        let (tell, told) = std::sync::mpsc::channel();
        let slow = tr!(attachment_slow);
        let late = match &self {
            Read::Image(name, _) => Report::Attached {
                name: name.clone(),
                kept: Err(slow.into()),
            },
            Read::Document { path, named } => Report::Document {
                taken: Taken::unread(parts, path, slow),
                named: *named,
            },
        };
        let parts = Arc::clone(parts);
        std::thread::spawn(move || {
            let _ = tell.send(match self {
                // A decoder that panics fails its image, and the input is told all the same.
                Read::Image(name, read) => {
                    let keeps =
                        || read().and_then(|bytes| glut::images::keep(&parts.home, &bytes, 0));
                    let kept = std::panic::catch_unwind(std::panic::AssertUnwindSafe(keeps));
                    let kept = kept.unwrap_or_else(|_| Err(tr!(image_undecodable).into()));
                    Report::Attached { name, kept }
                }
                Read::Document { path, named } => {
                    let looks = if named { given::look_at } else { given::take };
                    let taken = looks(&parts, images, &path);
                    Report::Document { taken, named }
                }
            });
        });
        (told, late)
    }
}

/// The most characters a card keeps of what a call would do: it is wrapped anew with every frame.
const ASKED_CALL_CHARS: usize = 8_000;

/// A question of the gate on the screen.
pub struct OpenAsk {
    /// Which one it is: an answer in the editor names it (T64c).
    number: u64,
    pub request: AskRequest,
    /// Why the gate asks, in its own words, where it said so: the card shows it under what is asked.
    pub reason: Option<String>,
    /// What the call would do, where what is asked about names it alone (`glut_app::calls::asked`): a subagent's
    /// order, a server's tool with what it is called with.
    pub call: Option<String>,
    /// What is to be known of it beside the reason.
    pub beside: glut_app::ask::Beside,
    reply: oneshot::Sender<Answer>,
    /// When the card came up: keys before [`ASK_SETTLE`] has passed do not answer it.
    opened: Instant,
    /// The first row of a 🔑 card's command shown (T74b): such a card shows the whole command, ↑↓ through it.
    pub scroll: usize,
    /// How many of its rows were shown so far, from the top — counted afresh when a new width wraps it anew.
    pub seen_rows: usize,
    /// Its rows and the rows the card shows at once, as last drawn.
    pub rows: usize,
    pub window: usize,
}

impl OpenAsk {
    /// What the card shows as asked about: the target, and under it what the call would do where that alone does not
    /// say it.
    pub fn about(&self) -> String {
        glut_app::calls::shown(&self.request, self.call.as_deref())
    }

    /// Whether a 🔑 card's command was shown to its end, every row of it: only then does a key allow it.
    pub fn seen_end(&self) -> bool {
        self.rows > 0 && self.seen_rows >= self.rows
    }
}

/// What a summary made ahead was made of (T63): the session, how many of its messages, and the last of them — it
/// fits only the conversation that still begins with exactly those.
#[derive(Debug, Clone)]
struct Made {
    session: String,
    base: usize,
    last: Option<Message>,
}

impl Made {
    fn of(session: &str, conversation: &[Message], base: usize) -> Self {
        Made {
            session: session.to_owned(),
            base,
            last: base
                .checked_sub(1)
                .and_then(|at| conversation.get(at))
                .cloned(),
        }
    }

    fn fits(&self, session: &str, conversation: &[Message]) -> bool {
        self.session == session
            && self.base <= conversation.len()
            && self.base.checked_sub(1).and_then(|at| conversation.get(at)) == self.last.as_ref()
    }
}

/// A summary made in the background while the owner types (T63).
#[derive(Debug)]
struct Preparing {
    made: Made,
    abort: tokio::task::AbortHandle,
}

/// The side panel's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// The run's task list.
    Plan,
    /// The gate, live (T15).
    Gate,
    /// The meter, exact (T16).
    Meter,
    /// Every agent: the window's sessions with their subagents (T34), other windows', and what passed between them
    /// (#142).
    Agents,
    /// The project's `TODO.md` (T41).
    Todos,
    /// Every plan's timed runs (T60b).
    Runs,
    /// Every key by topic, only to read (T38).
    Keys,
    /// The owner's plugins: their rights, allowances and pages (plugins step 5).
    Plugins,
}

/// What a click on the side panel lands on (T71): a tab's name, or a row of the Agents or To-dos list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelSpot {
    Tab(Tab),
    Agent(crate::agents::Row),
    /// The To-dos list's pick, as ↑↓ count them.
    Todo(usize),
    /// A plan's tile on the Runs tab, by its place in the list.
    Plan(usize),
    /// A plugin's row on the Plugins tab, by its place in the list.
    Plugin(usize),
}

/// What runs in the background besides the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Busy {
    Turn,
    Compacting,
    Switching,
    HandingOff,
    /// Glut looks at what was built for the owner's goal (`/goal`).
    Looking,
}

/// A switch the owner goes round with one key, its notes one line (`⇧⇥`, `⌃T`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Switch {
    Mode,
    Thinking,
}

/// What a session is about, as the reader mode says it (TUI9b).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Works,
    Asks,
    Rests,
}

/// A switch of provider, model or effort asked for while a turn ran (T73b), made as it ends.
#[derive(Debug, Clone)]
pub struct SwitchAfter {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub effort: Option<Option<Effort>>,
    /// What the footer names until then.
    pub shown: String,
}

/// What a cut-off turn going on works on, as a side question tells it to the model (T57).
const RESUMED_TURN: &str = "(a turn that was cut off, going on where it stopped)";

/// The conversation as a turn, a compaction or a handoff got it (T57).
struct Lent {
    conversation: Vec<Message>,
    /// The first block of the stream after the owner's message: what the turn did starts there.
    from: usize,
    /// The owner's message a turn works on; `None` for a compaction or a handoff.
    prompt: Option<String>,
    /// The images that message carries (T45): a side question shows them to the model too.
    images: Vec<glut::images::Image>,
}

pub struct App {
    pub parts: Arc<Parts>,
    pub engine: Engine,
    pub folder: String,
    /// This pane's address for other Glut windows (T83), shown in the header; `None` without the sessions' socket.
    pub address: Option<String>,
    pub transcript: Transcript,
    pub input: Input,
    pub picker: Option<Picker>,
    /// The entry chosen in the list of commands a typed `/` shows.
    pub suggested: usize,
    /// The names that fit the path being typed (T68), and the one chosen.
    pub paths: Option<crate::paths::Listing>,
    pub path_chosen: usize,
    /// The owner picked in the path list with ↑↓: only then is ⏎ a pick — else it sends what is typed, a path at its
    /// end and all.
    path_picked: bool,
    /// The input as it stood when Esc closed the path list or a file was taken: no list for it again.
    paths_closed: Option<String>,
    /// The input as it stood when ⇥ asked for its command's words and values with none begun (T71): the list shows
    /// them until the text changes.
    values_asked: Option<String>,
    /// The owner's providers' ids as last read, and when, for `/provider`'s completion (T71).
    provider_ids: std::cell::RefCell<Option<(Instant, Vec<String>)>>,
    /// The conversation between turns; taken while a turn runs.
    conversation: Vec<Message>,
    /// A copy of the conversation while a turn, a compaction or a handoff holds it: what a side question sees (T57).
    lent: Option<Lent>,
    /// The tools the last turn's model calls offered: a side question offers the same, so the cache holds.
    side_tools: Option<Vec<glut::ToolSpec>>,
    /// The card of the side question asked last (T57, `/btw`).
    pub side: Option<crate::btw::Side>,
    /// The answer of a closed card, which `/btw` alone opens again (T79).
    pub last_side: Option<crate::btw::Side>,
    /// Where the gate's question was drawn last: no tile stands over it (T69).
    pub ask_area: ratatui::layout::Rect,
    /// Where the input's text was drawn last, its first row shown and the width it was laid out at; `None` while a
    /// search or a secret takes its place — what a press there selects.
    pub input_spot: Option<(ratatui::layout::Rect, usize, usize)>,
    /// A press in the input, at its place in the text, and the selection a drag or ⇧ made from it, as (anchor,
    /// head) (the owner's Mac test: the input could not be copied); a key acts on the selection or lets it go (T71).
    input_press: Option<(usize, usize)>,
    pub input_selection: Option<((usize, usize), (usize, usize))>,
    /// Whether the selection was made with ⇧ and not copied yet: the next key without ⇧ copies it, as a release
    /// copies a drag (T71).
    input_keyed: bool,
    /// The input as it stood when Esc closed the `/` list over it: the list stays away until the text changes (T71).
    suggestions_closed: Option<String>,
    /// The session as it is kept (T25).
    pub session: Session,
    /// The kept session held against another Glut opening it (glut-gui S13), once it has a file.
    session_lock: Option<held::Held>,
    /// The run's task list as `todo_write` last sent it (the Plan tab, T28).
    pub todos: Vec<glut::planning::TodoItem>,
    /// The project's `TODO.md`, the To-dos tab's (T41).
    pub project_todos: crate::todos::Todos,
    /// Every plan's timed runs, the Runs tab's (T60b).
    pub runs: crate::runs::Board,
    /// The Plugins tab (plugins step 5).
    pub plugin_shelf: crate::plugin_tab::Shelf,
    /// The help box, open (`/help`).
    pub help: Option<crate::helpbox::HelpBox>,
    /// The loop this session ran, ended, as its card says it (T60a): `↻ ended 2/2`.
    pub loop_ended: Option<String>,
    /// The goal it works towards (`/goal`).
    pub goal: Option<glut_app::goal::Pursuit>,
    /// `glut_file`'s `pick_model` waiting for the owner's pick (T37c).
    model_pick: Option<oneshot::Sender<Option<(String, String)>>>,
    /// When its list came up: keys before [`ASK_SETTLE`] has passed do not pick from it.
    model_pick_opened: Instant,
    /// The guides `/init` checked, with the size each had then (T42).
    guide_checked: std::collections::BTreeMap<String, u64>,
    /// The guide the turn `/init` started checks or writes: its size is kept when the turn is answered (T42).
    init_guide: Option<std::path::PathBuf>,
    /// How the last turn ended, for Glimm's mood: answered, or ended by an error or a limit; `None` before the first
    /// and after one the owner stopped.
    pub last_turn: Option<bool>,
    /// Whether the side panel is shown; `None` until the owner or a first plan decides.
    pub panel: Option<bool>,
    /// Which tab the side panel shows.
    pub tab: Tab,
    /// The gate's judgements of the session, for the panel's Gate tab (T15).
    pub watch: crate::watch::Watch,
    /// What the session spent, by turn and tool, for the panel's Meter tab (T16).
    pub meter: crate::meter::Meter,
    /// The review of what turns changed (T17), kept for the session with its decisions.
    pub review: crate::review::Review,
    /// The subagent whose own stream is open over the session's (T18).
    pub agent_view: Option<crate::agents::View>,
    /// The Agents tab's chosen row while its list has the keys (T34, `⌃X A`): a background agent's card or a
    /// subagent; `None`: the input has them.
    pub agents_list: Option<crate::agents::Row>,
    /// The `CLAUDE.md` `/init` asks about while its question is open (T35), as the stream names it.
    init_claude: Option<String>,
    /// The plan `exit_plan` sent last (T19), and its view: the dialog while Glut asks, else only to read.
    pub plan: Option<crate::plan::Plan>,
    pub plan_view: Option<crate::plan::Dialog>,
    /// The plan of an `exit_plan` call whose ask has not come yet (`None` inside: its arguments held none whole).
    offered_plan: Option<Option<crate::plan::Plan>>,
    /// How many rows the open view (a subagent's, the plan) had at the last frame, for its page keys.
    pub overlay_rows: usize,
    /// Ctrl+X was pressed: the next key finishes a chord (Ctrl+X E: the editor).
    chord: bool,
    /// The last frame had room for the card of what may follow it.
    pub chord_card: bool,
    /// The input, handed to the editor by the main loop (T29), which owns the terminal.
    pub edit_request: Option<String>,
    /// A file to open in the owner's editor, by the main loop, which owns the terminal (`/memory open`).
    pub open_request: Option<std::path::PathBuf>,
    busy: Option<Busy>,
    /// The turn under way: its cancel.
    running: Option<Cancel>,
    /// The conversation's subagents beside its turns (#135); `None` where the host wants a turn to end with its own.
    pub(crate) beside: Option<Beside>,
    pub ask: Option<OpenAsk>,
    /// A server's question while its tool runs (T67): its card stands where the gate's would.
    pub form: Option<crate::form::OpenForm>,
    pub usage: Usage,
    pub cost: Option<f64>,
    /// Budgeted tokens the opened session already used before this screen began (from its file).
    tokens_base: u64,
    /// The prices of the subagents on a model of their own (T37a), by their `task` call: what their calls cost.
    sub_prices: glut_app::paid::SubPrices,
    /// The prompt tokens of the last model call: how full the window is.
    pub context_used: u64,
    /// Lines the stream is scrolled up from its end; 0 follows the end.
    pub scroll: usize,
    /// The stream's lines at the last frame and its height, to bound the scroll.
    pub stream_lines: usize,
    pub stream_height: usize,
    /// What each row of the stream showed at the last frame: its screen row, its block (for a click) and its line of
    /// the stream (for a selection).
    pub rows: Vec<(u16, usize, usize)>,
    /// The stream's left column and the width its lines were laid out for, at the last frame.
    pub stream_x: u16,
    pub stream_layout: u16,
    /// The selection being dragged or made (TUI2b), and where the left button went down.
    pub selection: Option<Selection>,
    /// With the width the stream had: a press made before a resize anchors nothing.
    press: Option<(Point, u16)>,
    /// The search in the stream (Ctrl+F), while it is open.
    pub search: Option<Search>,
    /// A secret the owner types hidden for `/mcp login` (T56), while it is asked.
    pub secret: Option<crate::mcp::Secret>,
    /// The answer to `/provider key`'s question after a check that failed (T70): the task holding the new key waits
    /// for it, and no answer at all keeps the old key.
    key_answer: Option<oneshot::Sender<bool>>,
    /// A provider's key kept while a turn ran (T70): its engine is built again as that turn ends.
    key_switch: Option<String>,
    /// The last turn ended at the step limit (T73b), or Glut ended it for a model repeating itself (T88): ⏎ on the
    /// empty input goes on.
    go_on: bool,
    /// The session's limit when the turn under way began (`/budget`): a turn it ended goes on with ⏎, even once the
    /// limit is raised or gone.
    turn_budget: Option<glut_app::budget::Budget>,
    /// The host a router last named for the answers (T88): a change is said in the transcript.
    served: Option<String>,
    /// The turn running now was ended by Glut for a model repeating itself (T88): its ⏎ goes on.
    repeat_ended: bool,
    /// A switch asked for while a turn ran (T73b): provider, model, effort, and what the footer names — made as the
    /// turn ends.
    pub switch_after: Option<SwitchAfter>,
    /// A switch made as a turn ended (T73b): what follows that turn waits for the new engine — `Some(answered)`.
    after_switch: Option<bool>,
    /// The owner's editor Glut is connected to, and the question that stands open there (T64c, `/ide`).
    pub ide: Link,
    /// How many questions of the gate came up: the last one's number.
    asked: u64,
    /// The turn's file changes by their call, as the model sent them: a question of the gate about one shows as the
    /// editor's diff, and a file written is the editor's to read again (T64c).
    changes: std::collections::HashMap<String, (String, String)>,
    /// The owner's rules for this session (T73b, `/rule`): with every turn's instructions, kept across `/clear`.
    pub rules: Vec<String>,
    /// A sign-in's address, waiting for the owner's ⏎ to open it in the browser (T56), or a project's server that waits
    /// for their yes.
    pub opening: Option<crate::mcp::Opening>,
    /// The sign-ins that wait for the browser, by server, with their number: an address pasted back goes to the
    /// newest.
    mcp_waiting: std::collections::HashMap<String, (u64, oneshot::Sender<String>)>,
    /// A short word in the key line (what was copied), and when it was said.
    pub toast: Option<(String, Instant)>,
    /// Whether Glut holds the mouse; F2 hands it to the terminal and back, the main loop applies it.
    pub mouse_held: bool,
    pub mouse_request: Option<bool>,
    /// F3 or `/scrollback`: the main loop prints the stream where the terminal keeps it (TUI2c).
    pub scrollback_request: bool,
    /// When Esc was last pressed with nothing to stop: a second one soon after opens rewind (T11).
    last_esc: Option<Instant>,
    /// The input's vi mode, when the owner turned it on (`/vim`).
    pub vi: Option<crate::vi::Vi>,
    /// The turn's inbox: what Enter sends while Glut works, taken before its next step (T10).
    pub steering: Option<glut::Inbox>,
    /// Messages queued with Tab while Glut works, sent one by one as turns end.
    pub queue: Vec<String>,
    /// The queue was filled while Glut compacted, handed off or switched: it goes as soon as that is done.
    send_when_free: bool,
    /// T63: a summary made in the background while the owner types.
    preparing: Option<Preparing>,
    /// The conversation's length a summary was last prepared for: not again before it grew.
    prepared_for: Option<usize>,
    /// A summary the last turn made beside itself that its threshold never called for (T63): put in as the owner
    /// begins the next message near the threshold — with what it was made of.
    ahead: Option<(glut::Ahead, Made)>,
    /// A message waits for the summary under way (T63): sent once it is in.
    prepare_waited: bool,
    /// The owner's `!cmd` outputs waiting for the conversation to be the session's again.
    pending: Vec<Message>,
    /// What follows once the files under way are back, and the session they are of.
    after_files: Option<(String, rewind::After)>,
    /// How many `!` commands ran: each one's block has an id of its own, whatever `/clear` did since.
    shells: usize,
    /// The folder's files for `@`, and when they were walked; the walk runs beside the screen.
    files: Option<(Instant, Vec<String>, bool)>,
    /// The kept sessions are being read for `/resume`'s search (T55), on a thread of their own.
    reading_kept: Arc<std::sync::atomic::AtomicBool>,
    /// Where the stream ended at the last frame, the panel right of it: a click there is not the stream's.
    pub stream_width: u16,
    /// Whether the last frame drew the side panel (a narrow screen leaves it out though it is on, but while it has the
    /// keys: [`Self::panel_over`]), and where.
    pub panel_drawn: bool,
    pub panel_area: ratatui::layout::Rect,
    /// Where the last frame drew the panel's tab names and list rows, for a click (T71).
    pub panel_spots: Vec<(ratatui::layout::Rect, PanelSpot)>,
    /// The last frame's stream was wide enough for the panel beside it; else it lies over the stream while it has the
    /// keys, and Ctrl+K opens the sheet.
    pub panel_fits: bool,
    /// The Keys sheet over the stream (T38, a window too narrow for the panel): how far it is scrolled.
    pub keys_sheet: Option<usize>,
    /// How far the Keys tab is scrolled (the wheel over the panel).
    pub keys_scroll: usize,
    /// How far the Plan, Gate or Meter tab is scrolled (TUI9a: the panel's focus, the wheel over it).
    pub panel_scroll: usize,
    /// The wheel rolled the Agents tab: its chosen row may be out of sight, until a key moves on it.
    pub agents_rolled: bool,
    /// The side panel has the keys (TUI9a, `⌃X ⇥`): ←→ the tabs, ↑↓ within one, Esc back to the input.
    pub panel_focus: bool,
    /// The reading mode (TUI9a, `⌃X ↑`): a block of the stream chosen by the keys alone.
    pub reading: Option<Reading>,
    /// What this pane asks of the screen (T36a): a split, a close, the other pane.
    pub pane_request: Option<crate::panes::Request>,
    /// The sessions the other panes hold: not opened here a second time.
    pub others_open: Vec<String>,
    /// The other panes' numbers (T36b: where `/send` and a plan go).
    pub others: Vec<u8>,
    /// The owner sent a message here since the screen last looked (T36c: it ends a chain between models).
    pub owner_spoke: bool,
    /// What other agents write to this session, and what it owes them (T36c, #142).
    pub mail: Mail,
    /// How this session keeps its cache while it rests (T36e).
    pub cache_mode: crate::warm::CacheMode,
    /// The keeping at work while the session rests; dropped when a turn starts.
    keeper: Option<crate::warm::Keeper>,
    /// Until when the provider holds the cache, as far as Glut knows; `None` before it held any.
    pub warm_until: Option<Instant>,
    /// The answer suggested to the owner after a question of the model's (`/suggest`).
    pub offer: crate::suggest::Offer,
    /// The provider has said it cached something in this session: only then does the footer mark the cache.
    pub cache_seen: bool,
    /// The window's sessions as the Agents tab shows them (T36e, as cards since T69), told by the screen, and which of
    /// them this one is.
    pub crew: Arc<Vec<crate::agents::Mate>>,
    pub seat: Option<u64>,
    /// The team this session leads (`/team`), told by the screen, and which rows of it were drawn where: a click on one
    /// opens its member.
    pub squad: Option<glut_app::squad::View>,
    pub squad_spots: Vec<(ratatui::layout::Rect, u64)>,
    /// The role this pane plays (T36c): a named agent's prompt and tools, never its model; `None` an all-rounder.
    pub role: Option<String>,
    /// What the screen calls this pane's model instead of its name (a blind arena's `model A`, T61); `None`: its name.
    pub disguise: Option<String>,
    /// A held message the owner let in stands in the stream already: its turn does not show it again.
    held_shown: bool,
    /// Glut's very first start (TUI9c): the welcome shows the first keys until a message or a command goes.
    pub first_start: bool,
    /// What is new since the version the owner last saw (#158), newest first: shown on the welcome until a message
    /// or a command goes.
    pub news: Vec<&'static crate::news::Entry>,
    /// The welcome drew them: only then they count as seen (`glut -c` opens a session, which has no welcome).
    pub news_shown: bool,
    /// The last note of a switch gone round (`⇧⇥` the mode, `⌃T` the thinking), and how long the stream was after it:
    /// the next of the same switch replaces it while it is still the last block.
    switch_note: Option<(Switch, usize)>,
    /// The highest image number given in this window (T45), for the input's marks until the message is sent.
    images_given: u32,
    /// The images and documents still read beside the screen (T47): a message waits for them.
    attaching: usize,
    /// The owner's answer to the warning of a key in their message (T58), for the next submit: masked or as it is.
    secrets_answer: Option<bool>,
    /// Whether that warning came from Tab (the message waits as the next turn) rather than Enter.
    secrets_for_queue: bool,
    /// Whether the blocks hold their texts for a search (T47): given up once it closes.
    pub search_texts: bool,
    /// The projects the welcome shows (T44), looked up once: the newest, where this folder has no session yet.
    welcome_projects: Option<(String, Vec<crate::projects::Project>)>,
    /// The window's project (T44): this pane's folder, or — in a worktree's pane — the folder it was split from.
    pub project: std::path::PathBuf,
    /// The project a helper in a copy works for (#142): the copy's own git folder would name the copy.
    works_for: Option<std::path::PathBuf>,
    /// The highest image number sent: a message's images are numbered on from it when it goes.
    images_sent: u32,
    /// An image shown whole over the stream (T46), from a click or ⏎ on its picture.
    pub picture_view: Option<glut::images::Image>,
    /// Since when Glut works (TUI9b): what the footer counts while the screen holds still.
    pub busy_since: Option<Instant>,
    /// What the turn under way does, for the live line above the input (T75).
    pub live: crate::live::Live,
    /// Since when Glut has worked without a rest (T53): a chain of queued turns counts as one for a notification.
    pub working_since: Option<Instant>,
    /// The state last seen (TUI9b): the reader mode says each change in a line of its own.
    seen_state: Option<State>,
    /// How many turns had started when the state was last seen: a queued message's turn begins with no rest between.
    seen_turns: usize,
    /// The agents as this pane sees them, and what passed between them (#142): the Agents tab's, filled by the screen.
    pub team: Vec<glut::team::Profile>,
    /// What passed between the agents, newest last: the screen's one log, shared.
    pub team_log: Arc<Vec<glut::team::Note>>,
    /// The folder's branch for the footer (T39).
    pub branch: crate::branch::Branch,
    /// How the footer joins its segments, and whether Glut guessed it (`Some`, with the terminal it knew, if any)
    /// or the owner chose it (`None`).
    pub separators: crate::footer::Separators,
    separators_from: Option<Option<&'static str>>,
    pub frame: usize,
    quit_armed: Option<Instant>,
    pub quit: bool,
    /// The terminal closed or the process was ended: no owner is left to see the end.
    pub abandoned: bool,
    /// Where the theme comes from: the owner's `/theme`, or the host's app (TUI8e).
    theme_from: ThemeFrom,
    /// The host's first message, held while a cut-off turn goes on ([`App::resume`]).
    after_resume: Option<String>,
    reports: mpsc::UnboundedSender<Report>,
}

/// Where the screen's theme comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ThemeFrom {
    /// The owner's kept choice (`prefs.json`), as the standalone `glut` has it.
    Owner,
    /// The host's: its app's theme, followed as it changes.
    Host,
    /// The owner's `/theme` in a hosted session: it stands for the session, the host's changes no longer reach it,
    /// and it is not kept as the owner's own.
    Pinned,
}

impl App {
    pub fn new(parts: Arc<Parts>, engine: Engine, reports: mpsc::UnboundedSender<Report>) -> Self {
        let folder = session::shown_folder(&parts.config.cwd);
        let project = parts.config.cwd.clone();
        let session = Session::new(&parts.config.cwd, &engine.provider, engine.model_name());
        // Only a Glut that never kept a preference starts for the first time (TUI9c): an owner of long standing is
        // not welcomed afresh.
        let first_start = !Prefs::kept(&parts.home);
        let news = crate::version::unseen(
            crate::version::Kept::load(&parts.home).seen.as_deref(),
            first_start,
        );
        let prefs = Prefs::load(&parts.home);
        let panel = prefs.panel;
        let vi = prefs.vi.unwrap_or(false);
        let cache_mode = prefs.cache.unwrap_or_default();
        crate::motion::set(
            prefs.motion.unwrap_or_default(),
            prefs.reader.unwrap_or(false),
        );
        crate::links::set(prefs.links);
        crate::notify::set(prefs.notify, prefs.notify_after, parts.notify);
        crate::pictures::set_drawing(prefs.images);
        engine
            .model
            .set_cache_hour(cache_mode == crate::warm::CacheMode::Hour);
        let (separators, separators_from) = match prefs.footer {
            Some(kept) => (kept, None),
            None => {
                let (guessed, terminal) = crate::footer::guess(
                    std::env::var("TERM_PROGRAM").ok().as_deref(),
                    std::env::var("TERM").ok().as_deref(),
                );
                (guessed, Some(terminal))
            }
        };
        // The theme kept from an earlier session; an unknown name (a theme dropped since) keeps Glut's own.
        if let Some(name) = &prefs.theme {
            crate::theme::set(name);
        }
        crate::texts::apply(prefs.language.as_deref(), parts.language);
        let beside = Beside::of(&parts, &engine, &reports, Default::default());
        let mut transcript = Transcript {
            thinking: Prefs::load(&parts.home).thinking.unwrap_or_default(),
            ..Transcript::default()
        };
        for note in &parts.notes {
            transcript.note(note.clone(), Tone::Quiet);
        }
        // T74b: the owner sits here, so what `glut keychain open` keeps counts — not in a `glut run` nor a host's run.
        parts.tools.keychain().set_attended(true);
        // T74: the Keychain kept open by `glut keychain open` is said at every start, in the fault colour — and a
        // file that cannot be read, which leaves it shut with the default list.
        if parts.tools.keychain().kept_open() {
            transcript.note(tr!(keychain_kept_note), Tone::Fault);
        }
        if let Err(err) = glut::keychain::Owner::load(&parts.home) {
            transcript.note(err.to_string(), Tone::Fault);
        }
        // T42: a guide grown too large is said once at the start, in orange; the Meter tab keeps saying it.
        // A guide shortened below the limit since `/init` checked it counts afresh: its kept size goes.
        let mut guide_checked = prefs.guide_checked.clone();
        let shrunk =
            glut_app::guides::shrunk(&parts.guide_paths, parts.guide_warn_bytes, &guide_checked);
        if !shrunk.is_empty() {
            guide_checked.retain(|path, _| !shrunk.contains(path));
            if let Err(reason) = prefs::forget_guides_checked(&parts.home, &shrunk) {
                transcript.note(reason, Tone::Fault);
            }
        }
        let nearest = parts.guide_paths.last().map(std::path::PathBuf::as_path);
        for large in
            glut_app::guides::too_large(&parts.guide_paths, parts.guide_warn_bytes, &guide_checked)
        {
            transcript.note(
                glut_app::guides::note(&large, &parts.config.cwd, nearest),
                Tone::Heed,
            );
        }
        App {
            parts,
            engine,
            folder,
            address: None,
            transcript,
            input: Input::new(),
            picker: None,
            suggested: 0,
            paths: None,
            path_chosen: 0,
            path_picked: false,
            paths_closed: None,
            values_asked: None,
            provider_ids: std::cell::RefCell::new(None),
            conversation: Vec::new(),
            lent: None,
            side_tools: None,
            side: None,
            last_side: None,
            ask_area: ratatui::layout::Rect::default(),
            input_spot: None,
            input_press: None,
            input_selection: None,
            input_keyed: false,
            suggestions_closed: None,
            session,
            session_lock: None,
            todos: Vec::new(),
            project_todos: crate::todos::Todos::default(),
            runs: crate::runs::Board::default(),
            plugin_shelf: crate::plugin_tab::Shelf::default(),
            loop_ended: None,
            goal: None,
            help: None,
            model_pick: None,
            model_pick_opened: Instant::now(),
            guide_checked,
            init_guide: None,
            last_turn: None,
            panel,
            tab: Tab::Plan,
            watch: crate::watch::Watch::default(),
            meter: crate::meter::Meter::default(),
            review: crate::review::Review::default(),
            agent_view: None,
            agents_list: None,
            init_claude: None,
            plan: None,
            plan_view: None,
            offered_plan: None,
            overlay_rows: 0,
            chord: false,
            chord_card: false,
            edit_request: None,
            open_request: None,
            busy: None,
            running: None,
            beside,
            ask: None,
            form: None,
            usage: Usage::default(),
            cost: None,
            tokens_base: 0,
            sub_prices: glut_app::paid::SubPrices::default(),
            context_used: 0,
            scroll: 0,
            stream_lines: 0,
            stream_height: 0,
            rows: Vec::new(),
            stream_x: 0,
            stream_layout: 0,
            selection: None,
            press: None,
            search: None,
            secret: None,
            key_answer: None,
            key_switch: None,
            go_on: false,
            turn_budget: None,
            served: None,
            repeat_ended: false,
            switch_after: None,
            after_switch: None,
            ide: Link::default(),
            asked: 0,
            changes: std::collections::HashMap::new(),
            rules: Vec::new(),
            opening: None,
            mcp_waiting: std::collections::HashMap::new(),
            toast: None,
            mouse_held: true,
            mouse_request: None,
            scrollback_request: false,
            last_esc: None,
            vi: vi.then(crate::vi::Vi::default),
            steering: None,
            queue: Vec::new(),
            send_when_free: false,
            preparing: None,
            prepared_for: None,
            ahead: None,
            prepare_waited: false,
            pending: Vec::new(),
            after_files: None,
            shells: 0,
            files: None,
            reading_kept: Arc::default(),
            stream_width: u16::MAX,
            panel_drawn: false,
            panel_area: ratatui::layout::Rect::default(),
            panel_spots: Vec::new(),
            panel_fits: true,
            keys_sheet: None,
            keys_scroll: 0,
            panel_scroll: 0,
            agents_rolled: false,
            panel_focus: false,
            reading: None,
            branch: crate::branch::Branch::default(),
            pane_request: None,
            others_open: Vec::new(),
            others: Vec::new(),
            owner_spoke: false,
            mail: Mail::default(),
            role: None,
            disguise: None,
            cache_mode,
            crew: Arc::default(),
            seat: None,
            squad: None,
            squad_spots: Vec::new(),
            keeper: None,
            warm_until: None,
            offer: Default::default(),
            cache_seen: false,
            held_shown: false,
            busy_since: None,
            live: crate::live::Live::default(),
            working_since: None,
            images_given: 0,
            attaching: 0,
            secrets_answer: None,
            secrets_for_queue: false,
            search_texts: false,
            welcome_projects: None,
            project,
            works_for: None,
            images_sent: 0,
            picture_view: None,
            switch_note: None,
            first_start,
            news,
            news_shown: false,
            seen_state: None,
            seen_turns: 0,
            team: Vec::new(),
            team_log: Arc::default(),
            separators,
            separators_from,
            frame: 0,
            quit_armed: None,
            quit: false,
            abandoned: false,
            theme_from: ThemeFrom::Owner,
            after_resume: None,
            reports,
        }
    }

    /// This pane's sessions belong to `project`, whatever its folder says: the one it has and every later one.
    pub fn work_for(&mut self, project: std::path::PathBuf) {
        self.session.project = Some(project.clone());
        self.works_for = Some(project);
    }

    /// A session of this pane's without a word in it yet.
    fn new_session(&self) -> Session {
        let mut session = Session::new(
            &self.parts.config.cwd,
            &self.engine.provider,
            self.engine.model_name(),
        );
        session.project.clone_from(&self.works_for);
        session
    }

    /// Goes on from `conversation`, which the host kept (a card's pane opened again): shown as an opened session.
    pub fn go_on_from(&mut self, conversation: Vec<Message>) {
        let mut session = self.new_session();
        session.title = conversation
            .iter()
            .find(|message| message.role == glut::model::Role::User)
            .and_then(|message| message.content.as_deref())
            .map(crate::store::title_of)
            .unwrap_or_default();
        session.conversation = conversation;
        self.open(session);
    }

    /// Empties the task list, and tells the host: a list it shows elsewhere must not outlive the conversation.
    fn clear_todos(&mut self) {
        self.todos.clear();
        self.parts.host.todos(&[]);
    }

    /// Keeps the session as it stands now; a failure is said, the session goes on.
    pub fn keep(&mut self) {
        self.session.conversation.clone_from(&self.conversation);
        self.session.todos.clone_from(&self.todos);
        if let Some(beside) = &self.beside {
            self.session.beside = beside.kept();
        }
        self.session.provider.clone_from(&self.engine.provider);
        self.engine.model_name().clone_into(&mut self.session.model);
        self.session.cost = self.cost;
        self.session.used_tokens = Some(self.own_spent().tokens);
        self.session.documents = self.parts.tools.documents().list();
        self.parts.host.kept(&self.conversation);
        if !self.parts.keep_sessions {
            return;
        }
        let id = self.session.id.clone();
        if !self.hold_session(&id) {
            // Only where another Glut took it as this one could not: its turns are not written over.
            self.transcript
                .note(tr!(session_open_elsewhere), Tone::Fault);
            return;
        }
        if let Err(reason) = self.session.save(&self.parts.home) {
            self.transcript
                .note(tr!(session_unkept, reason = reason), Tone::Fault);
        }
    }

    /// Keeps what a paid call beside the turns used, or a session opened again would be allowed it once more. While a
    /// turn holds the conversation, its end keeps it.
    fn keep_spent(&mut self) {
        if !self.working() {
            self.keep();
        }
    }

    /// Holds the session `id` against another Glut opening it, letting go of the one held before; `false` where
    /// another one has it open.
    fn hold_session(&mut self, id: &str) -> bool {
        if self
            .session_lock
            .as_ref()
            .is_some_and(|lock| lock.id() == id)
        {
            return true;
        }
        match held::Held::take(&self.parts.home, id, By::Terminal) {
            Ok(lock) => {
                self.session_lock = lock;
                true
            }
            Err(_) => false,
        }
    }

    /// Opens session `session`: its conversation goes on, its stream is shown again — or a copy's, where another has
    /// it open: both would write over each other's turns.
    pub fn open(&mut self, mut session: Session) {
        self.keep_beside();
        // A host that keeps its sessions itself has no file another Glut could open.
        let copied = self.parts.keep_sessions && !self.hold_session(&session.id);
        if copied {
            session = session.copy_in_budget();
            self.hold_session(&session.id);
        }
        self.forget_warm();
        self.forget_prepared();
        self.forget_masks();
        // A side question was about the session that goes (T57).
        self.side = None;
        self.last_side = None;
        // What waited for the other session is not this one's, and its subagents end with it.
        self.queue.clear();
        self.mail.forget();
        self.leaves_goal();
        self.talk_anew(session.beside.clone());
        self.pending.clear();
        self.transcript = Transcript {
            thinking: self.transcript.thinking,
            ..Transcript::default()
        };
        self.transcript.replay(&session);
        let when = session
            .updated
            .with_timezone(&chrono::Local)
            .format(glut::lang::date_time());
        let said = if session.title.is_empty() {
            tr!(session_opened, when = when)
        } else {
            tr!(
                session_opened_titled,
                when = when,
                title = crate::transcript::clean(&session.title)
            )
        };
        self.transcript.note(said, Tone::Fine);
        self.conversation.clone_from(&session.conversation);
        // Its task list comes back with it (T81): the Plan tab shows it, and the next turn goes on with it.
        self.todos.clone_from(&session.todos);
        self.parts.host.todos(&self.todos);
        self.documents_are(session.documents.clone());
        self.forget_views();
        self.plan = crate::plan::Plan::of_kept(&session.conversation);
        self.cost = session.cost;
        self.usage = Usage::default();
        self.tokens_base = session.used_tokens.unwrap_or(0);
        self.meter = crate::meter::Meter::default();
        self.review = crate::review::Review::default();
        self.context_used = 0;
        self.scroll = 0;
        self.session = session;
        if copied {
            self.transcript
                .note(tr!(session_held_elsewhere), Tone::Fault);
        }
        if let Some(kept) = self.session.goal.clone() {
            let goal = glut_app::goal::Pursuit::opened(kept, &self.parts.home);
            self.transcript.note(goal.stands_still(), Tone::Heed);
            self.goal = Some(goal);
        }
        self.ask_branch_files();
    }

    /// The conversation goes, and its goal with it: a look at the work ends.
    fn leaves_goal(&mut self) {
        self.goal = None;
        self.looks_at_goal(false);
    }

    /// Glut looks at the work for the goal from now on, or no longer.
    pub(crate) fn looks_at_goal(&mut self, on: bool) {
        match on {
            true => self.busy = Some(Busy::Looking),
            false if self.busy == Some(Busy::Looking) => self.busy = None,
            false => {}
        }
    }

    /// Glut's look at the work ended: what was written here meanwhile goes on as after a turn.
    pub(crate) fn looked(&mut self) {
        if !self.working() && !self.goes_on() {
            self.after_turn(true);
        }
        self.goes_free();
    }

    pub(crate) fn is_looked_at(&self) -> bool {
        self.busy == Some(Busy::Looking)
    }

    /// The owner takes back what the goal was built on: it stands still until they let it go on.
    fn pauses_goal(&mut self) {
        let Some(said) = self.goal.as_mut().and_then(|goal| goal.pauses()) else {
            return;
        };
        self.session.goal = self.goal.as_ref().and_then(|goal| goal.kept());
        self.transcript.note(said, Tone::Heed);
    }

    /// Whether the goal may take its next step: nothing works, waits or is asked here.
    pub(crate) fn rests(&self) -> bool {
        self.takes_now()
            && !self.has_work()
            && !self.goes_on()
            && self.preparing.is_none()
            && !self.waits_for_owner()
            && !self.asks_to_open()
            && self.mail.answering.is_none()
            && self.mail.waiting() == 0
            && self.after_files.is_none()
    }

    /// Once per frame (TUI9b): when Glut began to work, and — in the reader mode — a line for each change of state,
    /// as a screen reader reads what is new.
    pub fn track_state(&mut self) {
        self.track_state_saying(crate::motion::reader());
    }

    /// [`App::track_state`], the lines said when `saying`.
    fn track_state_saying(&mut self, saying: bool) {
        let now = if self.waits_for_owner() {
            State::Asks
        } else if self.working() {
            State::Works
        } else {
            State::Rests
        };
        let turns = self.meter.turns.len();
        let next_turn = std::mem::replace(&mut self.seen_turns, turns) != turns
            && now == State::Works
            && self.seen_state == Some(State::Works);
        let before = self.seen_state.replace(now);
        if before == Some(now) && !next_turn {
            // Subagents that were stopped bring nothing any more.
            if now == State::Rests && !self.goes_on() {
                self.working_since = None;
            }
            return;
        }
        match now {
            // A question in a turn keeps the time it has; the next turn, or work after a rest, starts it anew.
            State::Works if before == Some(State::Asks) && self.busy_since.is_some() => {}
            State::Works => self.busy_since = Some(Instant::now()),
            State::Rests => self.busy_since = None,
            State::Asks => {}
        }
        match now {
            // What its subagents bring goes on with the same work.
            State::Rests if self.goes_on() => {}
            State::Rests => self.working_since = None,
            _ if self.working_since.is_none() => {
                self.working_since = self.busy_since.or(Some(Instant::now()))
            }
            _ => {}
        }
        if next_turn && saying {
            return self.transcript.note(tr!(state_next_message), Tone::Quiet);
        }
        if !saying || before.is_none() {
            return;
        }
        let said = match now {
            State::Works if before == Some(State::Asks) => tr!(state_works_on),
            State::Works => tr!(state_works),
            State::Asks => match &self.ask {
                Some(open) => {
                    let mut said = tr!(
                        state_asks_tool,
                        tool = open.request.tool,
                        target = crate::transcript::cut(
                            &glut::permissions::printable(&open.request.target),
                            120
                        )
                    );
                    if open.request.unsandboxed {
                        said = format!("{said} · ⚠ {}", tr!(ask_unsandboxed));
                    }
                    return self.transcript.note(said, Tone::Heed);
                }
                None => match &self.form {
                    // A server's card: whose, never what it asks.
                    Some(form) => {
                        return self
                            .transcript
                            .note(tr!(state_asks_form, server = form.asked.server), Tone::Heed);
                    }
                    None => tr!(state_asks_choose),
                },
            },
            State::Rests => match self.last_turn {
                Some(true) => tr!(state_done),
                Some(false) => tr!(state_failed),
                None => tr!(state_stopped),
            },
        };
        self.transcript.note(said, Tone::Quiet);
    }

    /// Whether Glut works on something: a turn, a summary, a switch of model.
    pub fn working(&self) -> bool {
        self.busy.is_some()
    }

    /// Whether a turn of the model runs — not a compaction, a handoff or a switch, which ⌃C does not stop (T75).
    pub fn turn_runs(&self) -> bool {
        self.busy == Some(Busy::Turn)
    }

    /// Whether the welcome is up: before the first message only notes are in the stream (the guides read, …).
    pub fn welcoming(&self) -> bool {
        self.transcript
            .blocks
            .iter()
            .all(|block| matches!(block.kind, crate::transcript::Kind::Note { .. }))
    }

    /// Whether the screen moves on its own: while Glut works, and while Glimm is in view — on the welcome or at the
    /// head of the side panel.
    pub fn animated(&self) -> bool {
        self.working()
            || self.welcoming()
            || self.panel == Some(true)
            || self.panel_over()
            || self.toast().is_some()
    }

    /// Whether the side panel lies over the stream: the window has no room for both, and the panel has the keys. It
    /// goes with them, and is no choice that is kept. Never over what an open question is about.
    pub fn panel_over(&self) -> bool {
        self.panel_focus && !self.panel_fits && self.opening.is_none()
    }

    /// Whether the panel is to show the Agents tab in the next frame, whatever the last one drew.
    pub fn agents_seen(&self) -> bool {
        self.tab == Tab::Agents && (self.panel == Some(true) || self.panel_over())
    }

    /// Whether what opens at the owner's word — an address, a project's server — waits for it, with nothing over the
    /// stream, where it is written.
    pub fn asks_to_open(&self) -> bool {
        self.opening.is_some() && !self.overlaid()
    }

    /// Whether the panel of the last frame stands still.
    pub fn panel_stands(&self) -> bool {
        self.panel_drawn && (self.panel == Some(true) || self.panel_over())
    }

    /// Whether the panel stands at `tab`, or will at the next frame.
    fn shows_tab(&self, tab: Tab) -> bool {
        let shown = if self.panel_fits {
            self.panel == Some(true)
        } else {
            self.panel_focus
        };
        shown && self.tab == tab
    }

    /// Whether the mouse at `column` is over the panel, and nothing lies over that.
    fn over_panel(&self, column: u16) -> bool {
        let covered = self.panel_over() && self.overlaid();
        self.panel_stands() && column >= self.stream_width && !covered
    }

    /// The toast while it is fresh.
    pub fn toast(&self) -> Option<&str> {
        self.toast
            .as_ref()
            .filter(|(_, said)| said.elapsed() < TOAST_FOR)
            .map(|(text, _)| text.as_str())
    }

    pub fn say(&mut self, text: impl Into<String>) {
        // A toast may name a file the model made: cleaned like everything else drawn.
        self.toast = Some((crate::transcript::clean(&text.into()), Instant::now()));
    }

    /// `/keychain` (T74): the Keychain for the commands Glut runs — its state and list, a program put on the list or
    /// taken off (kept in `~/.glut/keychain.json`), and the switch that opens it to every command for this session.
    fn keychain_command(&mut self, rest: &str) {
        let said = crate::said::keychain(&self.parts, rest);
        self.word(said);
    }

    /// A command's answer: what is read stands in the stream, a change passes as a toast.
    fn word(&mut self, said: Result<crate::said::Word, String>) {
        match said {
            Ok(crate::said::Word::Read(said)) => self.tell(said),
            Ok(crate::said::Word::Changed(said)) => self.say(said),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// `/clean` (T82): what Glut keeps in `~/.glut` and what of it can go by the owner's terms, a pass now in the
    /// background, or the terms — kept in `~/.glut/clean.json`.
    fn clean_command(&mut self, rest: &str) {
        let home = self.parts.home.clone();
        let words: Vec<&str> = rest.split_whitespace().collect();
        if let ["keep", rest @ ..] = words.as_slice()
            && rest.len() <= 2
        {
            return match crate::clean::keep_command(
                &home,
                rest.first().copied(),
                rest.get(1).copied(),
            ) {
                Ok(said) => self.tell(said),
                Err(reason) => self.transcript.note(reason, Tone::Fault),
            };
        }
        let keep = match glut::clean::Keep::load(&home) {
            Ok(keep) => keep,
            Err(err) => return self.transcript.note(err.to_string(), Tone::Fault),
        };
        match words.as_slice() {
            [] => crate::clean::list(&home, keep),
            ["now"] => {
                crate::clean::now(&home, keep);
                self.say(tr!(clean_started));
            }
            _ => self.tell(tr!(clean_usage)),
        }
    }

    /// A pass that ended in the background (T82): the daily one said only when it freed something, one the owner
    /// asked for said whole.
    pub fn cleaned(&mut self, done: crate::clean::Done) {
        use crate::clean::Done;
        match done {
            Done::Auto(report) => {
                if let Some(note) = crate::clean::freed(&report) {
                    self.transcript.note(note, Tone::Quiet);
                }
            }
            Done::Asked(report) | Done::Listed(report) => {
                self.tell(crate::clean::lines(&report).join("\n"));
            }
            Done::Failed(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// `/export`: the session as it was saved after its last turn, into a new file or onto the clipboard (T54).
    fn export_command(&mut self, rest: &str) {
        let asked = crate::export::parse(rest);
        if self.session.conversation.is_empty() {
            return self.transcript.note(tr!(export_empty), Tone::Quiet);
        }
        if asked.copy {
            let text = crate::export::render(
                &crate::export::of_session(&self.session, asked.full, &self.parts.home),
                crate::export::Format::Markdown,
            );
            return match crate::select::copy(&text) {
                Ok(_) if self.masking() => self.tell(tr!(export_copied_masked)),
                Ok(_) => self.tell(tr!(export_copied)),
                Err(reason) => self.transcript.note(reason, Tone::Fault),
            };
        }
        match crate::said::export_to_file(&self.session, &self.parts, &asked, self.masking()) {
            Ok(said) => self.tell(said),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// `/copy`: the last answer onto the clipboard as Markdown, as the model wrote it — or, with `code`, only its
    /// last code block, the fence lines taken off. Never the thinking, a tool's output or a note of Glut's, and
    /// nothing of it goes into the conversation.
    fn copy_command(&mut self, rest: &str) {
        let Some(answer) = self.last_answer() else {
            return self.transcript.note(tr!(copy_no_answer), Tone::Quiet);
        };
        let text = match rest {
            "" => answer,
            "code" => match glut_app::markdown::last_code_block(&answer) {
                Some(code) => code,
                None => return self.transcript.note(tr!(copy_no_code), Tone::Quiet),
            },
            _ => return self.transcript.note(tr!(copy_usage), Tone::Fault),
        };
        self.copy_text(&text);
    }

    /// The model's last answer, as it wrote it: the stream's last block that is one and holds anything.
    fn last_answer(&self) -> Option<String> {
        self.transcript
            .blocks
            .iter()
            .rev()
            .find_map(|block| match &block.kind {
                crate::transcript::Kind::Answer { text, .. } if !text.trim().is_empty() => {
                    Some(text.clone())
                }
                _ => None,
            })
    }

    /// What an export became, said where it stays.
    fn exported(&mut self, written: Result<std::path::PathBuf, String>) {
        match written {
            Ok(path) => self.tell(crate::said::exported(
                &path,
                &self.parts.home,
                self.masking(),
            )),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// `/resume`'s ⌃E: the chosen session written out as Markdown, into `~/.glut/exports` (T54).
    fn export_listed(&mut self, id: &str) {
        let home = self.parts.home.clone();
        let session = if id == self.session.id {
            Ok(self.session.clone())
        } else {
            Session::load(&home, id)
        };
        let written = session.and_then(|session| {
            let format = crate::export::Format::Markdown;
            let text =
                crate::export::render(&crate::export::of_session(&session, false, &home), format);
            let path =
                crate::export::default_path(&home, &session.cwd, format, chrono::Local::now());
            crate::export::write(&path, &text, &home).map(|()| path)
        });
        self.exported(written);
    }

    /// T64c: what the editor follows of a turn's step — a file change the model sends is kept by its call, so a
    /// question about it can show as a diff; a file written is the editor's to read again.
    fn editor_follows(&mut self, event: &Event) {
        match event {
            Event::Sub { event, .. } => self.editor_follows(event),
            Event::ToolCall {
                id,
                name,
                arguments,
                ..
            } if matches!(name.as_str(), "edit_file" | "write_file") => {
                self.changes
                    .insert(id.clone(), (name.clone(), arguments.clone()));
            }
            Event::ToolResult { id, ok, .. } => {
                let change = self.changes.remove(id);
                let path = change.filter(|_| *ok).and_then(|(_, arguments)| {
                    serde_json::from_str::<serde_json::Value>(&arguments)
                        .ok()
                        .and_then(|args| args.get("path")?.as_str().map(str::to_owned))
                });
                if let Some(path) = path {
                    // For the others to hear of an overlap (#142).
                    let full = self.mail.files.wrote(&self.parts.config.cwd, &path);
                    self.ide.wrote(full);
                }
            }
            _ => {}
        }
    }

    /// T64c: the question just opened as the editor's diff, where it is about one change of a file the editor can show.
    /// The TUI's card stays; the first answer counts.
    fn diff_of(&mut self, number: u64, request: &AskRequest) {
        let earlier = self
            .changes
            .values()
            .filter(|(name, _)| *name == request.tool)
            .filter_map(|(_, arguments)| serde_json::from_str::<serde_json::Value>(arguments).ok());
        self.ide.show(
            &self.parts,
            &self.session.id,
            number,
            request,
            earlier,
            &self.reports,
        );
    }

    /// T64c: a diff whose question was answered here (or went) closes in the editor — every tab of it.
    fn settle_diff(&mut self) {
        let open = self.ask.as_ref().map(|ask| ask.number);
        self.ide.keep(|question| Some(question) == open);
    }

    /// `/route` (T90): which hosts serve the model on OpenRouter; a change sets the model's routing anew.
    fn route_command(&mut self, rest: &str) {
        let said = crate::said::route(
            &self.parts.home,
            &self.engine.provider,
            &self.engine.endpoint,
            rest,
        );
        match said {
            Ok((said, changed)) => {
                // From the hosts read when the model was made: the next message already goes by the new pins.
                if changed {
                    self.engine
                        .model
                        .set_routing(glut::providers::routing::kept_for_endpoint(
                            &self.parts.home,
                            &self.engine.provider,
                            &self.engine.endpoint,
                        ));
                }
                self.tell(said);
            }
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// T64c: the owner's editor as the window starts — the one that started Glut, else the one whose folder holds
    /// Glut's; several are asked about once, none is nothing to say.
    pub fn ide_start(&mut self) {
        match self.ide.look(&self.parts.home, &self.parts.config.cwd) {
            Look::Nothing => {}
            Look::One(found) => self.ide.connect(found, self.reports.clone()),
            Look::Several(fitting) => self.picker = Some(self.ide_picker(&fitting)),
        }
    }

    /// The owner came back to the terminal: an editor may have been opened since. Among several nothing opens under
    /// their hands — they are told how to pick one.
    pub fn ide_again(&mut self) {
        match self.ide.look(&self.parts.home, &self.parts.config.cwd) {
            Look::Nothing => {}
            Look::One(found) => self.ide.connect(found, self.reports.clone()),
            Look::Several(_) => self.tell(tr!(ide_several)),
        }
    }

    fn ide_picker(&self, fitting: &[Found]) -> Picker {
        let items = fitting
            .iter()
            .map(|found| {
                let (name, folders) = crate::ide::told_apart(found, &self.parts.home);
                Item::plain(name, folders, Pick::Ide(found.port))
            })
            .collect();
        Picker::new(tr!(ide_title), items, None)
    }

    /// `/ide` (T64c): alone with which editor Glut is connected, `on` connects (asking among several), `off` lets go
    /// for this session — the file tools and the turns are the disk's and the owner's words alone again.
    fn ide_command(&mut self, rest: &str) {
        match rest.trim() {
            "off" => {
                self.ide.let_go(&self.parts);
                self.tell(tr!(ide_off));
            }
            "on" => {
                let mut fitting = crate::ide::fitting(&self.parts.home, &self.parts.config.cwd);
                match fitting.len() {
                    0 => self.tell(tr!(ide_none)),
                    1 => self.ide.connect(fitting.remove(0), self.reports.clone()),
                    _ => self.picker = Some(self.ide_picker(&fitting)),
                }
            }
            _ => match self.ide.name() {
                Some(name) => self.tell(tr!(ide_now, ide = name)),
                None => self.tell(tr!(ide_none)),
            },
        }
    }

    /// `/classifier`: which model judges a command only the mode would ask about (T52), kept in
    /// `~/.glut/classifier.json` for every session from its next turn.
    fn classifier_command(&mut self, rest: &str) {
        match crate::said::classifier(&self.parts.home, rest) {
            Ok(said) => self.tell(said),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// `/secrets` (T58): what was hidden from the model in this session; `on|off`, `allow <n> [always]`,
    /// `add <name> <regex>`, `remove <name>` change the rules every pane masks by, kept in `~/.glut/secrets.json`.
    fn secrets_command(&mut self, rest: &str) {
        let (said, note) = crate::said::secrets(&self.parts, rest);
        // With the owner's next message: the model would else go on with the masked text it read before.
        self.pending.extend(note.map(Message::user));
        self.word(said);
    }

    /// `/folder`: the folders beside the working one (T60c), the owner's word for this session alone — listed alone,
    /// one added (checked: never the home folder, one holding the project or a secret) or taken away. What is added
    /// counts from the next call on: the file tools, the commands' sandbox, the gate and the snapshots share it.
    fn folder_command(&mut self, rest: &str) {
        match crate::said::folder(&self.parts, rest) {
            Ok(said) => self.tell(said),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// `/notify`: when the owner is told a turn ended or asks (T53), or — alone — what holds now.
    fn notify_command(&mut self, rest: &str) {
        let home = self.parts.home.clone();
        let kept = Prefs::load(&home);
        // T69: the tiles at the window's top right, apart from the terminal's notifications.
        if let Some(word) = rest
            .strip_prefix("tiles")
            .filter(|word| word.is_empty() || word.starts_with(' '))
        {
            let on = match word.trim() {
                "on" => true,
                "off" => false,
                _ => return self.choose_setting("notify", rest),
            };
            crate::tiles::set(on);
            return match prefs::set_tiles(&home, on) {
                Ok(()) => self.say(if on {
                    tr!(notify_tiles_on)
                } else {
                    tr!(notify_tiles_off)
                }),
                Err(reason) => self.transcript.note(reason, Tone::Fault),
            };
        }
        if let Some(secs) = rest.strip_prefix("after") {
            let Some(secs) = secs
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|secs| *secs <= crate::notify::MAX_AFTER)
            else {
                let most = crate::notify::MAX_AFTER;
                return self
                    .transcript
                    .note(tr!(notify_after_bad, most = most), Tone::Fault);
            };
            crate::notify::set(kept.notify, Some(secs), self.parts.notify);
            return match prefs::set_notify_after(&home, secs) {
                Ok(()) => self.say(tr!(notify_after_set, n = secs)),
                Err(reason) => self.transcript.note(reason, Tone::Fault),
            };
        }
        let Some(when) = crate::notify::parse(rest) else {
            return self.choose_setting("notify", rest);
        };
        crate::notify::set(Some(when), kept.notify_after, self.parts.notify);
        match prefs::set_notify(&home, when) {
            Ok(()) => self.say(match when {
                NotifyWhen::On => tr!(notify_on),
                NotifyWhen::Asks => tr!(notify_asks_only),
                NotifyWhen::Off => tr!(notify_off),
                NotifyWhen::System => tr!(notify_system),
            }),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// `/loop` (T60a): where a loop ends by itself is kept here; a loop to start, stop or list is the screen's.
    fn loop_command(&mut self, rest: &str) {
        use crate::looping::{Command, limit, parse};
        let command = match parse(rest) {
            Ok(command) => command,
            Err(reason) => return self.transcript.note(reason, Tone::Fault),
        };
        let on_plan = self.engine.plan.is_some();
        match limit(&command, &self.parts.home, self.parts.loops, on_plan) {
            Some(Ok((said, true))) => return self.say(said),
            Some(Ok((said, false))) => return self.tell(said),
            Some(Err(reason)) => return self.transcript.note(reason, Tone::Fault),
            None => {}
        }
        match command {
            Command::Start(asked) => {
                self.pane_request = Some(crate::panes::Request::LoopStart(asked));
            }
            Command::Stop(name) => self.pane_request = Some(crate::panes::Request::LoopStop(name)),
            _ => self.pane_request = Some(crate::panes::Request::LoopList),
        }
    }

    /// Where a loop ends by itself (T60a): what `/loop rounds`, `/loop budget` and `/loop tokens` kept, else the
    /// owner's settings — its tokens counted on a subscription (PV4).
    pub fn loop_limits(&self) -> crate::looping::Limits {
        crate::looping::Limits::of(
            &Prefs::load(&self.parts.home),
            self.parts.loops,
            self.engine.plan.is_some(),
        )
    }

    /// One round of the loop this session runs (T60a): its task as the owner wrote it — a message, or a command that
    /// hands the model work — after a new conversation when each round starts anew.
    pub fn loop_round(&mut self, task: &str, fresh: bool) {
        // Asked when the loop started; asked again where it runs, whoever made the task.
        if let Err(reason) = crate::looping::allowed(task) {
            return self.transcript.note(reason, Tone::Fault);
        }
        if fresh {
            // The owner's limit is the loop's, not one round's: a new conversation goes on in what is left of it.
            let left = self.budget_left();
            // The task may name what the owner gave it to read: that is no round's either.
            let given = self.parts.tools.documents().list();
            self.clear();
            self.session.budget = left;
            self.documents_are(given);
        }
        match task.strip_prefix('/') {
            Some(command) => self.command(command),
            None => self.send(task.to_owned()),
        }
    }

    /// What follows a turn that ended (`answered`: it ended answered): the host's first message after a resume, else
    /// another model's waiting message, else the next queued one.
    fn after_turn(&mut self, answered: bool) {
        // A session at its budget (`/budget`) sends nothing more until the owner raises it: like a turn that did not
        // answer, an asker of a request hears so and the rest waits for the owner, shown; the host's first message
        // stays for when the limit lets it go. Only a team's word to go on begins a turn, which ends before its first
        // step and tells the team why.
        if self.budget_reached() {
            let steps = self.mail.after_turn(false, &Sender::of(&self.parts));
            for step in steps {
                self.step(step);
            }
            return;
        }
        // The host's first message follows a cut-off turn however it ended — unless that turn had it already: a
        // session nobody watches must not stand idle with its work unsent.
        if let Some(first) = self.after_resume.take()
            && !told(&self.conversation, &first)
        {
            return self.send(first);
        }
        // Another model's message first (T36c, #142); the next queued one follows a turn that answered: after a stop, a
        // failure or a limit it waits for Enter, or it would run into the same wall.
        let steps = self.mail.after_turn(answered, &Sender::of(&self.parts));
        let begins = steps.iter().any(|step| matches!(step, Step::Send(_)));
        for step in steps {
            self.step(step);
        }
        if answered && !begins && !self.queue.is_empty() {
            let next = self.queue.remove(0);
            self.send(next);
        }
    }

    /// What becomes of a message another agent wrote here (T36c).
    fn step(&mut self, step: Step) {
        match step {
            Step::Send(message) => self.send(message),
            Step::Hold { message, why } => self.hold(message, why),
        }
    }

    /// `/update` (#159): `on|off` switches the daily look for a newer Glut, alone it says what there is and how to
    /// update this one.
    fn update_command(&mut self, rest: &str) {
        match rest {
            "on" | "off" => {
                let on = rest == "on";
                match prefs::set_update_check(&self.parts.home, on) {
                    Ok(()) if on => {
                        crate::version::auto(&self.parts.home, true);
                        crate::version::plugins_auto(&self.parts.home, true);
                        self.say(tr!(update_on).to_owned());
                    }
                    Ok(()) => {
                        crate::version::forget_available();
                        crate::version::forget_plugins_waiting();
                        self.say(tr!(update_off).to_owned());
                    }
                    Err(reason) => self.transcript.note(reason, Tone::Fault),
                }
            }
            _ => {
                let state = if crate::version::allowed(&self.parts.home, self.parts.update_check) {
                    "on"
                } else {
                    "off"
                };
                let mut said = match crate::version::available() {
                    Some(version) => tr!(
                        update_available,
                        version = version,
                        commands = crate::version::update_commands(
                            crate::version::running_exe().as_deref()
                        )
                        .join("  ·  ")
                    ),
                    None => tr!(update_current, version = crate::version::CURRENT),
                };
                said.push('\n');
                said.push_str(&tr!(update_now, state = state));
                self.tell(said);
            }
        }
    }

    /// `/rule` (T73b): `<text>` adds a rule for this session, alone it lists them, `remove <n>` takes one back.
    fn rule_command(&mut self, rest: &str) {
        // A list is read in the stream, a change passes as a toast.
        let listing = rest.is_empty();
        match crate::said::rule(&mut self.rules, rest) {
            Ok(said) if listing => self.tell(said),
            Ok(said) => self.say(said),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// The most steps a turn takes (T73b): what `/maxsteps` kept, else the owner's `maxTurns`, else 100.
    fn steps_now(&self) -> u32 {
        crate::said::steps_now(&self.parts)
    }

    /// Whether Glut asks the model once to go on (T73): what `/nudge` kept, else the owner's settings.
    fn nudges(&self) -> bool {
        crate::said::nudges(&self.parts)
    }

    /// What the session itself spent so far: its cost from the start and its budgeted tokens.
    pub fn own_spent(&self) -> glut_app::budget::Spent {
        glut_app::budget::Spent {
            usd: self.cost,
            tokens: self
                .tokens_base
                .saturating_add(self.usage.budgeted_tokens()),
        }
    }

    /// What counts against its budget now: what it spent, and the others of its team with it.
    pub fn budget_spent_now(&self) -> glut_app::budget::Spent {
        let others = self.parts.pane_link.purse().map(|purse| purse.others);
        self.own_spent().plus(others.unwrap_or_default())
    }

    /// Whether the session has used no token yet, as far as anybody knows.
    pub fn unused(&self) -> bool {
        self.session.conversation.is_empty() && self.own_spent().tokens == 0
    }

    /// What is left of the session's budget: the limit of a helper or a background agent it starts, whose cost stands
    /// in a session of its own.
    pub fn budget_left(&self) -> Option<glut_app::budget::Budget> {
        let spent = self.budget_spent_now();
        self.session.budget.map(|limit| limit.left(spent))
    }

    /// Whether this model's prices are known, so money counts here.
    pub fn budget_priced(&self) -> bool {
        self.engine.priced()
    }

    /// Whether the session's budget (`/budget`) is reached.
    pub fn budget_reached(&self) -> bool {
        let limit = self.session.budget;
        limit.is_some_and(|limit| self.past(limit))
    }

    /// Whether what counts now is past `limit`.
    fn past(&self, limit: glut_app::budget::Budget) -> bool {
        let purse = self.parts.pane_link.purse();
        let spent = self.budget_spent_now();
        self.engine.past(limit, spent, purse.as_ref())
    }

    /// The cache is kept warm by paid reads: none past the session's budget.
    fn rest_in_budget(&mut self) {
        if self.budget_reached() {
            self.keeper = None;
        }
    }

    /// The budget as the footer shows it: what is spent of the session's limit; `None` without a limit, or for money
    /// where this model's prices are unknown.
    pub fn budget_footer(&self) -> Option<String> {
        let limit = self.session.budget?;
        glut_app::budget::shown(limit, self.budget_spent_now(), self.budget_priced())
    }

    /// Stops a paid call or message when the session's budget is reached, saying so; `true` when it stopped.
    fn budget_stops(&mut self) -> bool {
        let Some(limit) = self.session.budget else {
            return false;
        };
        if !self.past(limit) {
            return false;
        }
        self.transcript.note(
            tr!(budget_spent, limit = limit.shown()).to_string(),
            Tone::Heed,
        );
        true
    }

    /// `/budget` (limit for this session): alone the limit and what of it is spent, `<usd|tokens>` sets one, `off`
    /// removes it.
    fn budget_command(&mut self, rest: &str) {
        let (spent, priced, busy) = (
            self.budget_spent_now(),
            self.budget_priced(),
            self.working(),
        );
        match glut_app::budget::answer(&mut self.session.budget, rest, spent, priced, busy) {
            Ok((said, false)) => self.tell(said),
            Ok((said, true)) => {
                self.rest_in_budget();
                if !busy {
                    self.keep();
                }
                self.say(said);
            }
            Err(why) => self.transcript.note(why, Tone::Fault),
        }
    }

    /// A quiet line in the stream that stays, where a toast would pass: what happened to a pane (T36a).
    pub fn tell(&mut self, text: impl Into<String>) {
        self.transcript.note(text.into(), Tone::Quiet);
    }

    /// Says where the mouse went.
    pub fn mouse_said(&mut self, held: bool) {
        self.say(if held {
            tr!(mouse_glut)
        } else {
            tr!(mouse_terminal)
        });
    }

    /// What Glimm shows of the session: it waits for the owner's answer, works, or is pleased or gone out after the
    /// last turn — at rest before any.
    pub fn mood(&self) -> crate::glimm::Mood {
        use crate::glimm::Mood;
        if self.ask.is_some() || self.form.is_some() {
            Mood::Waiting
        } else if self.working() {
            Mood::Working
        } else {
            match self.last_turn {
                Some(true) => Mood::Done,
                Some(false) => Mood::Failed,
                None => Mood::Resting,
            }
        }
    }

    /// The gate's mode now.
    pub fn mode(&self) -> Mode {
        self.parts
            .tools
            .gate()
            .map_or(Mode::Default, |gate| gate.mode())
    }

    /// The terminal closed or the process was ended: the session ends.
    pub fn abandon(&mut self) {
        self.abandoned = true;
        self.quit = true;
    }

    /// Stops the turn under way, if there is one (the session is ending).
    pub fn stop_turn(&mut self) {
        if let Some(cancel) = &self.running {
            cancel.cancel();
        }
    }

    /// Stops the turn under way and the subagents beside it; the session stays.
    pub fn stop_all(&mut self) {
        self.stop_turn();
        // Its next step may wait for a subagent alone, and it would go on once that is stopped.
        if self.goal.as_ref().is_some_and(|goal| goal.follows()) {
            self.pauses_goal();
            self.looks_at_goal(false);
        }
        self.beside.as_ref().map(Beside::stop_all);
    }

    /// The session ends: its turn is stopped, and so are its subagents. The future ends once their commands did, a
    /// moment later at most.
    pub fn ends(&mut self) -> impl Future<Output = ()> + Send + use<> {
        self.keep_beside();
        self.stop_turn();
        let subagents = self.beside.as_ref().map(|beside| beside.close(CLOSING));
        async move {
            if let Some(subagents) = subagents {
                subagents.await;
            }
        }
    }

    /// The subagents at work beside the turns (#135), the first started first.
    pub fn at_work_beside(&self) -> Vec<Worker> {
        let beside = self.beside.as_ref();
        beside.map(Beside::at_work).unwrap_or_default()
    }

    /// Whether the question on the screen is a subagent's.
    pub fn subagent_asks(&self) -> bool {
        self.ask
            .as_ref()
            .is_some_and(|open| open.request.from.is_some())
    }

    /// Whether something works in this session: its turn, or subagents beside it.
    pub fn has_work(&self) -> bool {
        self.working() || self.beside.as_ref().is_some_and(|it| it.running() > 0)
    }

    /// What of its subagents would be lost with this session, in the owner's words ([`Beside::named`]).
    pub fn beside_named(&self) -> Option<String> {
        self.beside.as_ref()?.named()
    }

    /// What the owner reads of the copy a subagent beside the turns works in, or left work in ([`Beside::copy_said`]).
    pub fn copy_said(&self, number: u64) -> Option<String> {
        self.beside.as_ref()?.copy_said(number)
    }

    /// The same of all of them together ([`Beside::copies_said`]).
    pub fn copies_said(&self) -> Option<String> {
        self.beside.as_ref()?.copies_said()
    }

    /// Whether something would be lost with this session: its work, or what its subagents found.
    pub fn would_lose(&self) -> bool {
        self.working() || self.beside_named().is_some()
    }

    /// What subagents spent since the last turn is kept before their conversation goes.
    fn keep_beside(&mut self) {
        if self.beside_named().is_some() {
            self.keep_spent();
        }
    }

    /// A new conversation, as `/clear` begins one.
    fn clear(&mut self) {
        self.keep_beside();
        // A loop that ended belongs to the conversation that goes.
        self.loop_ended = None;
        // The goal ends for the one that is kept too, with the limit it brought.
        if let Some(goal) = &self.goal
            && self.session.goal.take().is_some()
        {
            if goal.limit().is_some() && self.session.budget == goal.limit() {
                self.session.budget = None;
            }
            self.keep();
        }
        self.leaves_goal();
        // So does what the model told the other agents it works on, and what it changed and was told of
        // (#142).
        self.parts.pane_link.set_doing(None);
        self.parts.glut_notes.take();
        self.mail.files = Files::default();
        self.forget_warm();
        self.forget_prepared();
        self.forget_masks();
        self.side = None;
        self.last_side = None;
        self.selection = None;
        self.search = None;
        self.pending.clear();
        self.queue.clear();
        self.mail.forget();
        self.talk_anew(Default::default());
        self.conversation.clear();
        self.clear_todos();
        self.documents_are(Vec::new());
        self.forget_views();
        self.last_turn = None;
        // A new session counts from nothing.
        self.parts.pane_link.set_purse(None);
        self.cost = None;
        self.usage = Usage::default();
        self.tokens_base = 0;
        self.meter = crate::meter::Meter::default();
        self.review = crate::review::Review::default();
        self.session = self.new_session();
        self.session_lock = None;
        self.transcript = Transcript {
            thinking: self.transcript.thinking,
            ..Transcript::default()
        };
        self.context_used = 0;
        self.scroll = 0;
    }

    /// Whether the owner is asked first, since `then` takes the conversation from under its subagents: their yes comes
    /// back as [`Pick::StopBeside`].
    fn asks_to_stop_beside(&mut self, then: &Pick) -> bool {
        let leaves = match then {
            Pick::Command(line) => line == "clear",
            Pick::Session(id) => *id != self.session.id,
            Pick::Found { id, cwd, .. } => *id != self.session.id && *cwd == self.parts.config.cwd,
            Pick::Pane(crate::panes::Request::Restore) => {
                let layout = crate::layout::load(&self.parts.home, &self.parts.config.cwd);
                let first = layout.as_ref().and_then(|layout| layout.panes.first());
                first.is_some_and(|first| first.session != self.session.id)
            }
            Pick::Fork(_)
            | Pick::Rewind {
                conversation: true, ..
            } => true,
            _ => false,
        };
        let Some(who) = self.beside_named().filter(|_| leaves && !self.working()) else {
            return false;
        };
        let items = vec![
            Item::plain(tr!(switch_no), tr!(switch_no_detail), Pick::Shown),
            Item::plain(
                tr!(beside_leave_yes),
                tr!(beside_leave_detail),
                Pick::StopBeside(Box::new(then.clone())),
            ),
        ];
        self.picker = Some(Picker::new(tr!(beside_leave, who = who), items, None).guarded());
        true
    }

    /// Whether a turn follows by itself: subagents work, or what they answered waits — and the budget lets one begin.
    pub fn goes_on(&self) -> bool {
        self.beside.as_ref().is_some_and(Beside::awaits) && !self.budget_reached()
    }

    /// Whether no turn follows though subagents work, or answered: the budget is spent.
    pub fn out_of_budget(&self) -> bool {
        self.beside.as_ref().is_some_and(Beside::awaits) && self.budget_reached()
    }

    /// When what subagents answered begins a turn here; `None` while something else goes before it: a turn or other
    /// work, a question, a list, messages of the owner's that wait, a loop, a spent budget.
    pub fn beside_due(&self) -> Option<Instant> {
        let due = self.beside.as_ref()?.due_at()?;
        let free = self.takes_now()
            && self.preparing.is_none()
            && !self.waits_for_owner()
            && !self.asks_to_open()
            && !self.parts.loop_link.on()
            && !self.budget_reached();
        free.then_some(due)
    }

    /// The turn on what subagents answered (#135): no word of the owner's, so nothing of theirs is closed or named by
    /// it, and a request that is open stays so.
    pub fn go_on_with_answers(&mut self) {
        self.go_on = false;
        self.keeper = None;
        self.take_ahead();
        self.scroll = 0;
        self.parts.log.follow(&self.session.id);
        self.conversation.append(&mut self.pending);
        let returns = self.beside.as_ref().map(beside::Beside::returns);
        self.lend(returns.map(str::to_owned));
        self.mail.goes_on();
        self.begin_turn(session::TurnInput::Returned);
    }

    /// The subagents of another conversation from here on: those of the one that goes are stopped, unheard.
    fn talk_anew(&mut self, kept: glut::background::Kept) {
        if let Some(talks) = &self.parts.config.talks {
            talks.forget();
        }
        self.sub_prices.clear();
        if let Some(beside) = self.beside.take() {
            drop(beside.close(CLOSING));
        }
        self.beside = Beside::of(&self.parts, &self.engine, &self.reports, kept);
    }

    /// Begins a turn on `input`: the conversation is the turn's until it ends.
    fn begin_turn(&mut self, input: session::TurnInput) {
        let cancel = Cancel::new();
        self.running = Some(cancel.clone());
        self.busy = Some(Busy::Turn);
        self.turn_budget = self.session.budget;
        // T75: the live line starts empty — not with the last turn's tokens and tool until this run's `Started`.
        self.live = crate::live::Live::default();
        let inbox = glut::Inbox::default();
        self.steering = Some(inbox.clone());
        session::turn(
            Arc::clone(&self.parts),
            self.engine.clone(),
            session::Before {
                session: self.session.id.clone(),
                conversation: std::mem::take(&mut self.conversation),
                todos: self.todos.clone(),
                nudge: self.nudges(),
                remind: self.nudges(),
                steps: self.steps_now(),
                rules: self.rules.clone(),
                lsp: crate::said::lsp_on(&self.parts),
                budget: self.session.budget,
                spent: self.budget_spent_now(),
                beside: self.beside.clone(),
            },
            input,
            cancel,
            inbox,
            self.reports.clone(),
        );
    }

    /// What the session is made of, for a test to change: held by nothing else, its subagents neither.
    #[cfg(test)]
    pub fn parts_alone(&mut self) -> &mut Parts {
        self.beside = None;
        Arc::get_mut(&mut self.parts).expect("nothing else holds them")
    }

    /// What became of a subagent beside the turns (#135), of the conversation `talk`.
    fn on_beside(&mut self, talk: u64, step: beside::Step) {
        // Told before its conversation closed, heard after.
        if self.beside.as_ref().is_none_or(|it| it.talk() != talk) {
            return;
        }
        match step {
            beside::Step::Began(worker) => {
                self.sub_prices
                    .runs_beside(worker.number, self.engine.prices);
                self.transcript.runs_beside(&worker.task, worker.number);
            }
            beside::Step::Did {
                number,
                in_copy,
                event,
            } => {
                // What it writes in a copy is no file of this folder yet.
                if !in_copy {
                    self.editor_follows(&event);
                }
                self.count_subagent(&event);
                self.watch.take(&event);
                self.meter.take(&event, self.engine.prices);
                self.live.take(&event);
                if let Event::Sub { event, .. } = &event {
                    self.transcript.beside_did(number, event);
                }
            }
            beside::Step::Ended {
                worker,
                reason,
                answer,
                awaited,
            } => {
                self.transcript.beside_ended(worker.number, reason, answer);
                // Its tile may stand far up. Whoever stopped it knows, and a call that waited goes on under it.
                if !awaited && reason != FinishReason::Cancelled {
                    let state = match reason {
                        FinishReason::Answered => tr!(agent_done),
                        _ => tr!(agent_stopped),
                    };
                    let task = crate::transcript::clean(&worker.label);
                    self.transcript
                        .note(format!("⬡ {task}: {state}"), Tone::Quiet);
                }
                self.keep_spent();
                // Nothing follows any more: what other agents wrote meanwhile waits no longer.
                if !self.working() && !self.goes_on() && self.mail.waiting() > 0 {
                    self.after_turn(self.last_turn == Some(true));
                }
            }
            beside::Step::JobEnded(job) => {
                self.transcript.note(beside::job_line(&job), Tone::Quiet);
            }
        }
    }

    /// Sends `prompt` as the next turn.
    pub fn send(&mut self, prompt: String) {
        self.go_on = false;
        self.send_with(prompt, Vec::new());
    }

    /// [`App::send`] with the images the message carries (T45).
    fn send_with(&mut self, prompt: String, images: Vec<glut::images::Image>) {
        // Taken at once: a message that does not go now must not hide the next one.
        let shown_already = std::mem::take(&mut self.held_shown);
        if prompt.trim().is_empty() {
            return;
        }
        // Nobody sends while it works; one that did would lose what the owner wrote.
        if self.working() {
            self.queue.push(prompt);
            return self.say(tr!(queued_turn));
        }
        // T63: a message sent while the summary begun at typing is still made waits for it, as one sent during
        // `/compact` does — the turn then starts from the shorter conversation.
        if self.preparing.is_some() && images.is_empty() {
            self.queue.push(prompt);
            self.send_when_free = true;
            self.prepare_waited = true;
            self.busy = Some(Busy::Compacting);
            return self.say(tr!(queued_free));
        }
        // A picker left open (glut -r with a first message) is no place to choose from while the turn runs.
        self.picker = None;
        // Nor is the question of a new key: unanswered, the old key stays (T70).
        self.key_answer = None;
        // The turn reads the cache itself: no keeping beside it.
        self.keeper = None;
        self.take_ahead();
        // Another pane's model is not the owner (T36c): its message stands apart, and only the owner's word ends a
        // chain of messages between models.
        if let Some(shown) = crate::tell::shown(&prompt) {
            // In the hue of the pane it came from (T84), told apart from the owner's own words — once: a held message
            // let in stands in the stream already.
            if !shown_already {
                let tone = crate::tell::from(&prompt).map_or(Tone::Heed, Tone::Pane);
                self.transcript.note(shown, tone);
            }
        } else {
            self.owner_spoke = true;
            // The images stand under the words, each a picture of its own (T46).
            self.transcript
                .push(crate::transcript::Kind::Owner(prompt.clone()));
            for image in &images {
                self.transcript
                    .push(crate::transcript::Kind::Picture(image.clone()));
            }
        }
        // The session is named by the owner's first own message, not by a handoff read in front of it, nor by
        // another pane's model.
        if self.session.title.is_empty() && crate::tell::shown(&prompt).is_none() {
            self.session.title = crate::store::title_of(&prompt);
        }
        self.scroll = 0;
        // Whatever session the screen shows now is the one this turn's steps belong to.
        self.parts.log.follow(&self.session.id);
        self.parts.log.owner(&prompt);
        // A request's turn answers its asker (#142): the screen sends its last reply when it ends.
        self.mail.begins(&prompt);
        // What waits for the model (a `/secrets` change, a review comment) goes before this message, not after it.
        self.conversation.append(&mut self.pending);
        self.lend(Some(prompt.clone()));
        if let Some(lent) = &mut self.lent {
            lent.images = images.clone();
        }
        // Where this message begins, to rewind to before it; its run is known with its first snapshot.
        self.session.marks.push(crate::store::Mark {
            at: Some(self.conversation.len()),
            prompt: crate::store::title_of(
                crate::tell::shown(&prompt).as_deref().unwrap_or(&prompt),
            ),
            run: None,
        });
        self.begin_turn(session::TurnInput::Message(prompt, images));
    }

    /// Goes on with the run `run` that was cut off (its journal is the host's); `then` is sent after it — unless the
    /// run had it in its conversation already.
    pub fn resume(&mut self, run: String, then: Option<String>) {
        if self.working() {
            return;
        }
        // At a spent budget too: the run ends before its first call then, its conversation back, and ⏎ goes on once
        // the limit is higher.
        self.go_on = false;
        // A run taken up again answers no request: none started it.
        self.mail.answering = None;
        self.transcript.note(tr!(turn_resumed), Tone::Quiet);
        self.lend(Some(RESUMED_TURN.to_owned()));
        self.after_resume = then;
        self.parts.log.follow(&self.session.id);
        self.begin_turn(session::TurnInput::Resume(run));
    }

    /// A step of the run, a question, or the end of something that ran in the background.
    pub fn on_report(&mut self, report: Report) {
        self.handle(report);
        self.goes_free();
    }

    /// What follows wherever something may have ended: what waited for that goes on.
    pub(crate) fn goes_free(&mut self) {
        self.settle_diff();
        if !self.working() {
            self.lent = None;
        }
        // A `!cmd`'s output that came while the conversation was a turn's (or a compaction's) joins it once it is
        // the session's again.
        if !self.working() && self.busy.is_none() && !self.pending.is_empty() {
            self.conversation.append(&mut self.pending);
            self.keep();
        }
        // A message queued while Glut compacted, handed off or switched goes once it is free again.
        if self.busy.is_none() && std::mem::take(&mut self.send_when_free) && !self.queue.is_empty()
        {
            let next = self.queue.remove(0);
            self.send(next);
        }
    }

    /// T63: the owner began to type and the conversation stands near the compaction threshold: its older part is
    /// summarised in the background, so the next turn starts short instead of waiting for it at the limit.
    fn prepare_while_typing(&mut self) {
        let Some(from) = self.meter_window().compacts_at else {
            return;
        };
        let length = self.conversation.len();
        if self.working()
            || self.busy.is_some()
            || self.preparing.is_some()
            || self.prepared_for == Some(length)
            || self.context_used < from * glut::compact::PREPARE_PERCENT / 100
            || self.input.text().trim_start().starts_with('/')
        {
            return;
        }
        // One made beside the last turn, or in the pause since, goes in as the next turn begins: no second one.
        let fits = |made: &Made| made.fits(&self.session.id, &self.conversation);
        if self.ahead.as_ref().is_some_and(|(_, made)| fits(made)) {
            return;
        }
        // A paid call, before a message the budget (`/budget`) holds back anyway.
        if self.budget_reached() {
            return;
        }
        self.prepared_for = Some(length);
        let keep = glut::compact::KEEP_RECENT_TOKENS.min(from / 2);
        let abort = session::prepare(
            self.engine.clone(),
            self.conversation.clone(),
            keep,
            self.reports.clone(),
        );
        self.preparing = Some(Preparing {
            made: Made::of(&self.session.id, &self.conversation, length),
            abort,
        });
    }

    /// T63: the summary made while the owner typed. Put in when the conversation is still the one it was made of —
    /// what came since follows it whole —; dropped when a turn began meanwhile, which compacts on its own. Its cost
    /// counts either way.
    fn prepared(&mut self, result: Result<glut::compact::Compacted, String>, base: usize) {
        let Some(preparing) = self.preparing.take() else {
            // One stopped (a session left or cleared) and answered anyway.
            return;
        };
        if std::mem::take(&mut self.prepare_waited) {
            self.busy = None;
        }
        // A summary that could not be made says nothing: at the threshold the turn compacts as before.
        let Ok(compacted) = result else {
            return;
        };
        self.spent(compacted.usage);
        if let Some(prices) = self.engine.prices {
            *self.cost.get_or_insert(0.0) += prices.cost_usd(&compacted.usage);
        }
        self.usage += compacted.usage;
        if self.working()
            || preparing.made.base != base
            || !preparing.made.fits(&self.session.id, &self.conversation)
        {
            return self.keep_spent();
        }
        self.summary_ahead(compacted.conversation, base);
    }

    /// The turn that begins goes on from the summary made ahead, where one waits and still fits.
    fn take_ahead(&mut self) {
        if let Some((ahead, made)) = self.ahead.take()
            && made.fits(&self.session.id, &self.conversation)
        {
            self.summary_ahead(ahead.conversation, ahead.base);
        }
    }

    /// The summary made while the session rested (`/cache compact`): its cost counts, and it waits for the next turn.
    fn rested(&mut self, made: glut::compact::Compacted, base: usize) {
        self.pays_beside(made.usage, self.engine.prices);
        if self.working() {
            return;
        }
        if let Some(ahead) = crate::warm::rested(made, base, &self.conversation) {
            let made = Made::of(&self.session.id, &self.conversation, base);
            self.ahead = Some((ahead, made));
        }
    }

    /// The session goes on from a summary made ahead (T63) in place of its first `base` messages, what came since
    /// following it whole.
    fn summary_ahead(&mut self, mut conversation: Vec<Message>, base: usize) {
        let before = self.context_used;
        conversation.extend_from_slice(&self.conversation[base..]);
        self.conversation = conversation;
        self.ahead = None;
        self.forget_warm();
        let after = glut::compact::estimate_tokens(&self.conversation);
        self.context_used = after;
        for mark in &mut self.session.marks {
            mark.at = None;
        }
        self.keep();
        self.transcript.note(
            format!(
                "{}{}",
                tr!(
                    compacted_tokens,
                    before = before / 1000,
                    after = after / 1000
                ),
                tr!(compacted_prepared)
            ),
            Tone::Quiet,
        );
    }

    /// T63: a summary under way is stopped and one kept from the last turn forgotten — the session is left, cleared
    /// or rewound, so neither fits it any more.
    fn forget_prepared(&mut self) {
        self.offer.clear();
        if let Some(preparing) = self.preparing.take() {
            preparing.abort.abort();
        }
        if std::mem::take(&mut self.prepare_waited) {
            self.busy = None;
        }
        self.ahead = None;
        self.prepared_for = None;
    }

    /// A subagent's call costs as the session's own do (the owner's Mac test: a subagent's 216k tokens were in no
    /// cost shown): priced by its own model where it runs on one, else by the session's. Its tokens count, never its
    /// context — that is the subagent's, not the session's window.
    fn count_subagent(&mut self, event: &Event) {
        let Some((call, prices)) = self.sub_prices.call(event, self.engine.prices) else {
            return;
        };
        if let Some(prices) = prices {
            *self.cost.get_or_insert(0.0) += prices.cost_usd(&call);
        }
        self.usage += call;
    }

    fn handle(&mut self, report: Report) {
        self.settle_model_pick();
        match report {
            Report::Event(event) => {
                self.editor_follows(&event);
                if let Event::Usage {
                    input_tokens,
                    cached_input_tokens,
                    output_tokens,
                    ..
                } = &event
                {
                    let call = Usage {
                        input_tokens: *input_tokens,
                        cached_input_tokens: *cached_input_tokens,
                        output_tokens: *output_tokens,
                    };
                    if let Some(prices) = self.engine.prices {
                        *self.cost.get_or_insert(0.0) += prices.cost_usd(&call);
                    }
                    self.usage += call;
                    self.context_used = *input_tokens;
                    if *cached_input_tokens > 0 {
                        self.cache_seen = true;
                    }
                }
                if let Event::Sub { .. } = &event {
                    self.count_subagent(&event);
                }
                // A compaction in the turn rewrote what came before: no mark's place in the conversation holds.
                if let Event::Compacted { .. } = &event {
                    for mark in &mut self.session.marks {
                        mark.at = None;
                    }
                }
                // The run this turn started is known by its first snapshot: the folder before the owner's message.
                if let Event::Snapshot { run, .. } = &event
                    && let Some(mark) = self.session.marks.last_mut()
                    && mark.run.is_none()
                {
                    mark.run = Some(run.clone());
                }
                // A plan from plan mode (T19) — the session's own: a subagent never leaves plan mode.
                if let Event::ToolCall {
                    name, arguments, ..
                } = &event
                    && name == glut::planning::EXIT_PLAN
                {
                    // Held until its ask comes: a call the harness refuses (too long, from a script) asks nothing.
                    self.offered_plan = Some(crate::plan::Plan::of_call(arguments));
                }
                // Who serves the answers behind a router (T88), said when it changes: a host's quirk can pass for
                // the model's.
                if let Event::Error { message } = &event
                    && message.starts_with(glut::planning::REPEATED_END)
                {
                    self.repeat_ended = true;
                }
                if let Event::Served { by, .. } = &event
                    && self.served.as_ref() != Some(by)
                {
                    self.transcript.note(tr!(served_by, host = by), Tone::Quiet);
                    self.served = Some(by.clone());
                }
                if let Event::Todo { items, .. } = &event {
                    self.todos.clone_from(items);
                    self.parts.host.todos(items);
                    // The first plan opens the panel, unless the owner closed it once.
                    if self.panel.is_none() {
                        self.panel = Some(true);
                        // Another tab the owner has over the stream stays under their hands.
                        if !self.panel_over() {
                            self.tab = Tab::Plan;
                        }
                    }
                }
                // A server that did not come up is said once (T56): one that wants a sign-in names the command.
                if let Event::McpServer {
                    name,
                    status: glut::McpStatus::Failed,
                    reason,
                    ..
                } = &event
                {
                    let wants = self.parts.tools.servers().list().iter().any(|server| {
                        server.entry.name == *name && server.state == glut::mcp::State::SignIn
                    });
                    if wants {
                        self.transcript
                            .note(tr!(mcp_wants_note, name = name), Tone::Heed);
                    } else {
                        let reason = reason.clone().unwrap_or_default();
                        self.transcript
                            .note(tr!(mcp_not_up, name = name, reason = reason), Tone::Fault);
                    }
                }
                self.watch.take(&event);
                self.meter.take(&event, self.engine.prices);
                self.live.take(&event);
                self.transcript.take(&event);
                if matches!(&event, Event::ToolCall { name, .. } if name == "task") {
                    self.second_agent_opens_tab();
                }
            }
            Report::Form(asked, reply) => self.open_form(asked, reply),
            Report::Ask(request, reply) => {
                // A chord begun before the question came does not take the first key after it.
                self.chord = false;
                // The plan's ask opens the plan's dialog (T19) over everything else: what was open goes, so no key
                // meant for it answers the plan. A plan its event could not carry whole is the ask's line, said so.
                if request.tool == glut::planning::EXIT_PLAN {
                    let offered = self.offered_plan.take().flatten();
                    let plan = crate::plan::Plan::of_team(&self.parts, &request)
                        .or(offered)
                        .unwrap_or_else(|| {
                            // The plan goes to another pane's model with `/send plan`: its note stays English.
                            let note = crate::texts::of(glut::lang::Lang::En).plan_head_only;
                            crate::plan::Plan::waiting(&format!("{}\n\n*{note}*", request.target))
                        });
                    self.plan = Some(plan);
                    if self.panel.is_none() {
                        self.panel = Some(true);
                    }
                    self.tab = Tab::Plan;
                    self.plan_view = Some(crate::plan::Dialog::asking());
                    self.agent_view = None;
                    self.picker = None;
                    self.review.open = false;
                    self.keys_sheet = None;
                    self.help = None;
                    self.search = None;
                } else if self.plan_view.as_ref().is_some_and(|view| view.asking) {
                    // A dialog whose ask is gone answers nothing else.
                    self.plan_view = None;
                }
                // T37b/c: what `glut_file` would write stands whole in the stream (PgUp reads it); the card shows its
                // head and tail.
                if request.tool == glut::tools::glut_files::NAME
                    && request.target.lines().count() > 1
                {
                    self.transcript.note(
                        format!("{}\n{}", tr!(glut_file_whole), request.target),
                        Tone::Heed,
                    );
                }
                let request_for_diff = request.clone();
                // The gate holds its reason while its question is open: read now, the card keeps it.
                let gate = self.parts.tools.gate();
                let reason = gate.and_then(|gate| gate.asked_reason());
                let arguments = gate.and_then(|gate| gate.asked_arguments());
                let copy = gate.is_some_and(|gate| gate.asked_copy().is_some());
                let call = glut_app::calls::asked(&request, arguments.as_ref())
                    .map(|call| glut_app::ask::head_and_tail(&call, ASKED_CALL_CHARS));
                self.asked += 1;
                self.ask = Some(OpenAsk {
                    number: self.asked,
                    request,
                    reason,
                    beside: glut_app::ask::Beside {
                        server: glut_app::calls::starts_server(
                            &request_for_diff,
                            arguments.as_ref(),
                        ),
                        copy,
                    },
                    call,
                    reply,
                    opened: Instant::now(),
                    scroll: 0,
                    seen_rows: 0,
                    rows: 0,
                    window: 0,
                });
                self.scroll = 0;
                self.diff_of(self.asked, &request_for_diff);
            }
            // T64c: the owner answered in the editor — only the question still open, by the diff it showed.
            Report::EditorDiff(id, outcome) => match self.ide.answered(&id, outcome, &self.parts) {
                Word::Answers(question, answer) => {
                    if let Some(open) = self.ask.take_if(|open| open.number == question) {
                        let _ = open.reply.send(answer);
                    }
                }
                Word::OwnLines => self.transcript.note(tr!(ide_rename_own), Tone::Fault),
                Word::Nothing => {}
            },
            // T64c: what went along from the owner's editor, quiet under their message.
            Report::Editor(said) => self.transcript.note(said, Tone::Quiet),
            Report::Ide(Ok(bridge)) => {
                if let Some(name) = self.ide.made(bridge, &self.parts) {
                    self.say(tr!(ide_connected, ide = name));
                }
            }
            Report::Ide(Err(reason)) => self.transcript.note(reason, Tone::Fault),
            Report::Done(outcome, conversation) => {
                // A note on an overlap that came after the turn's last step is about a turn that ended (#142).
                self.parts.glut_notes.take();
                // A change of this turn that never ran is no change to show in a later one (T64c).
                self.changes.clear();
                // The images the turn's tools showed, under their calls (T46).
                for message in &conversation {
                    if let Some(call) = &message.tool_call_id
                        && let Some((at, count)) =
                            self.transcript.show_pictures(call, &message.images)
                    {
                        // What names a block by its place moves on with it.
                        if let Some(reading) = &mut self.reading
                            && reading.block >= at
                        {
                            reading.block += count;
                        }
                        if let Some(view) = &mut self.agent_view
                            && view.path.first().is_some_and(|first| *first >= at)
                        {
                            view.path[0] += count;
                        }
                    }
                }
                self.keep_warm(
                    outcome.reason == FinishReason::Answered,
                    outcome.warm.as_ref(),
                    &conversation,
                );
                if let Some(warm) = &outcome.warm {
                    self.side_tools = Some(warm.tools.clone());
                }
                if let Some(path) = self.init_guide.take()
                    && outcome.reason == FinishReason::Answered
                {
                    self.keep_guide_checked(&path);
                }
                // A turn that broke off before its message joined the conversation leaves no place to rewind to.
                if self
                    .session
                    .marks
                    .last()
                    .and_then(|mark| mark.at)
                    .is_some_and(|at| conversation.len() <= at)
                {
                    self.session.marks.pop();
                }
                self.conversation = conversation;
                self.ahead = outcome.prepared.clone().map(|ahead| {
                    let made = Made::of(&self.session.id, &self.conversation, ahead.base);
                    (ahead, made)
                });
                self.conversation.append(&mut self.pending);
                self.running = None;
                self.busy = None;
                self.keep();
                // What was sent to steer and never taken (the turn ended first) waits as the next message.
                if let Some(inbox) = self.steering.take() {
                    let mut late = inbox.take();
                    late.append(&mut self.queue);
                    self.queue = late;
                }
                self.drop_the_turns_question();
                self.offered_plan = None;
                if let Some(plan) = &mut self.plan
                    && plan.state == crate::plan::State::Waiting
                {
                    plan.state = crate::plan::State::Dropped;
                }
                self.transcript.settle();
                // A switch asked for while it ran is made now (T73b), and a key kept meanwhile takes over with it
                // (T70); a message queued behind the turn waits for the new engine.
                let key_switch = self.key_switch.take();
                if let Some(after) = self.switch_after.take() {
                    self.switch(after.provider, after.model, after.effort);
                } else if let Some(id) = key_switch
                    && id == self.engine.provider
                {
                    let model = self.engine.model_name().to_owned();
                    self.switch(Some(id), Some(model), Some(self.engine.endpoint.effort));
                }
                self.last_turn = match outcome.reason {
                    FinishReason::Answered => Some(true),
                    FinishReason::Cancelled => None,
                    _ => Some(false),
                };
                // Ended by Glut at its limit or for a model repeating itself (T88): the owner's ⏎ is the word to go
                // on. Never after the refusal ledger's end — those calls were the owner's or the sandbox's no.
                let repeated = std::mem::take(&mut self.repeat_ended);
                let reached = |limit: &glut_app::budget::Budget| self.past(*limit);
                let ended = session::turn_end(
                    outcome.reason,
                    repeated,
                    self.steps_now(),
                    self.session.budget.filter(reached),
                    self.turn_budget.filter(reached),
                );
                self.go_on = ended.as_ref().is_some_and(|ended| ended.goes_on);
                if let Some(ended) = ended {
                    self.transcript.note(ended.said, ended.tone);
                }
                let answered = outcome.reason == FinishReason::Answered;
                // What follows the turn goes on the new engine where one is being built (T73b).
                if matches!(self.busy, Some(Busy::Switching)) {
                    self.after_switch = Some(answered);
                } else {
                    self.after_turn(answered);
                }
                if answered {
                    self.suggest_reply();
                }
            }
            Report::Beside(talk, step) => self.on_beside(talk, step),
            Report::Prepared(result, base) => self.prepared(result, base),
            Report::Compacted(result, before) => {
                self.forget_warm();
                self.busy = None;
                match result {
                    Ok(compacted) => {
                        self.spent(compacted.usage);
                        if let Some(prices) = self.engine.prices {
                            *self.cost.get_or_insert(0.0) += prices.cost_usd(&compacted.usage);
                        }
                        self.usage += compacted.usage;
                        self.conversation = compacted.conversation;
                        self.context_used = 0;
                        for mark in &mut self.session.marks {
                            mark.at = None;
                        }
                        self.keep();
                        self.transcript
                            .note(tr!(compacted, n = compacted.replaced), Tone::Fine);
                    }
                    Err(reason) => {
                        self.conversation = before;
                        self.transcript
                            .note(tr!(not_compacted, reason = reason), Tone::Fault);
                    }
                }
            }
            Report::HandedOff(result, conversation) => {
                self.forget_warm();
                self.busy = None;
                self.conversation = conversation;
                match result {
                    Ok((path, usage)) => {
                        self.spent(usage);
                        if let Some(prices) = self.engine.prices {
                            *self.cost.get_or_insert(0.0) += prices.cost_usd(&usage);
                        }
                        self.usage += usage;
                        self.keep_spent();
                        self.transcript.note(
                            tr!(handoff_written, path = session::shown_folder(&path)),
                            Tone::Fine,
                        );
                    }
                    Err(reason) => self
                        .transcript
                        .note(tr!(no_handoff, reason = reason), Tone::Fault),
                }
            }
            Report::Host(signal) => self.on_host(signal),
            Report::Refused {
                reason,
                prompt,
                conversation,
            } => {
                if self.session.marks.last().and_then(|mark| mark.at) == Some(conversation.len()) {
                    self.session.marks.pop();
                }
                if conversation.is_empty() && self.session.title == crate::store::title_of(&prompt)
                {
                    self.session.title.clear();
                }
                self.conversation = conversation;
                self.running = None;
                self.busy = None;
                self.drop_the_turns_question();
                if let Some(inbox) = self.steering.take() {
                    let mut late = inbox.take();
                    late.append(&mut self.queue);
                    self.queue = late;
                }
                // A cut-off turn that may not go on leaves the host's first message waiting for Enter.
                if let Some(first) = self.after_resume.take() {
                    self.queue.insert(0, first);
                }
                // The message is the owner's to send again once the reason is gone: back in an empty input.
                // A round of the goal is none of their words.
                let theirs = !crate::tell::is_goal(&prompt);
                let back = theirs && !prompt.is_empty() && self.input.is_empty();
                if back {
                    self.input.insert_text(&prompt);
                }
                self.transcript.note(
                    if back {
                        tr!(not_sent_back, reason = reason)
                    } else {
                        tr!(not_sent, reason = reason)
                    },
                    Tone::Fault,
                );
                self.transcript.settle();
            }
            Report::Warmed(Ok(usage)) => {
                if let Some(prices) = self.engine.prices {
                    *self.cost.get_or_insert(0.0) += prices.cost_usd(&usage);
                }
                self.usage += usage;
                // A read that came back as a turn began is paid for, but the turn's own reads say what is cached.
                if usage.cached_input_tokens > 0 && !self.working() {
                    self.cache_seen = true;
                    self.warm_until = Some(Instant::now() + crate::warm::LIFE);
                }
                self.spent(usage);
                self.keep_spent();
                self.rest_in_budget();
            }
            Report::Rested(made, base) => self.rested(made, base),
            Report::Warmed(Err(reason)) => {
                self.keeper = None;
                self.transcript
                    .note(tr!(warm_ended, reason = reason), Tone::Quiet);
            }
            // T36c: only the screen of several panes delivers; a pane alone has no one to tell.
            Report::Tell { reply, .. } => {
                let _ = reply.send(Err("there is no other pane".to_owned()));
            }
            // #142: only the screen of panes starts helpers or takes their work.
            Report::Helpers { reply, .. } | Report::TakeWork { reply, .. } => {
                let _ = reply.send(Err("this screen holds no helpers".to_owned()));
            }
            Report::TakePreview { reply, .. } => {
                let _ = reply.send(Err("this screen holds no helpers".to_owned()));
            }
            // What a team's work beside the screen came to is heard by whoever keeps the team.
            Report::Squad(..) | Report::Goal(..) => {}
            // T37c: `glut_file` asks for a model of an agent's or a skill's own — every provider's list.
            Report::PickModel(reply) => {
                // A second ask answers the first with none: one list on the screen at a time.
                if let Some(earlier) = self.model_pick.replace(reply) {
                    let _ = earlier.send(None);
                }
                let mut picker = self.models_picker(None, true);
                picker.title = format!("{} · {}", tr!(pick_own_model), picker.title);
                picker.asks_model = true;
                self.picker = Some(picker);
                self.model_pick_opened = Instant::now();
            }
            Report::ChooseModel(provider) => {
                self.busy = None;
                self.transcript
                    .note(tr!(provider_no_model, provider = provider), Tone::Quiet);
                self.picker = Some(self.models_picker(Some(&provider), false));
            }
            Report::Shell {
                id,
                command,
                ran,
                to_model,
            } => {
                // T58: what goes to the model is masked like a tool's result, and shown as it goes.
                let (ran, message) = if to_model {
                    let told = crate::shell::told(&command, ran, self.parts.config.masks.as_ref());
                    if !told.hidden.is_empty() {
                        self.transcript.take(&glut::Event::Masked {
                            turn: 0,
                            id: id.clone(),
                            hidden: told.hidden,
                        });
                    }
                    (told.ran, Some(told.message))
                } else {
                    (ran, None)
                };
                self.transcript.take(&glut::Event::ToolResult {
                    turn: 0,
                    id,
                    name: "shell".into(),
                    ok: ran.ok,
                    output: ran.output,
                    truncated: false,
                });
                // The output joins the conversation as the owner's word: the model reads it with the next message
                // (on_report puts it in once no turn holds the conversation).
                if let Some(message) = message {
                    self.pending.push(Message::user(message));
                    self.say(tr!(shell_to_model));
                }
            }
            Report::Attached { name, kept } => self.attached(name, kept),
            Report::Document { taken, named } => self.document_taken(taken, named),
            // Read off the screen's thread: it opens only where nothing else was opened meanwhile.
            Report::Steps(steps) => {
                if self.picker.is_none() && self.ask.is_none() {
                    self.picker = Some(steps_picker(steps));
                }
            }
            Report::Diff(turn, change) => match change {
                Ok(change) if change.trim().is_empty() => self
                    .transcript
                    .note(tr!(step_changed_nothing, turn = turn), Tone::Quiet),
                Ok(change) => {
                    self.shells += 1;
                    let id = format!("diff-{}", self.shells);
                    self.transcript.push(crate::transcript::Kind::Tool {
                        id,
                        name: "diff".into(),
                        target: tr!(step_changes, turn = turn),
                        state: crate::transcript::ToolState::Done,
                        gate: None,
                        edit: None,
                        output: change,
                        unfolded: true,
                        depth: 0,
                    });
                    self.scroll = 0;
                }
                Err(reason) => self
                    .transcript
                    .note(tr!(no_change_to_show, reason = reason), Tone::Fault),
            },
            Report::Review(scope, since, change) => match change {
                Ok(change) => self.review.show(scope, since, &change),
                Err(reason) => self.transcript.note(
                    tr!(
                        no_change_to_review,
                        reason = crate::transcript::clean(&reason)
                    ),
                    Tone::Fault,
                ),
            },
            Report::Restored(result) => match result {
                Ok((commit, kept, missed)) => {
                    self.transcript.note(
                        tr!(
                            files_restored,
                            snapshot = &commit[..commit.len().min(8)],
                            kept = kept
                        ),
                        Tone::Fine,
                    );
                    self.files_came_back();
                    // T60c: the working folder is back; a folder beside it that is not is said, each one.
                    for what in missed {
                        self.transcript
                            .note(tr!(files_beside_not_restored, what = what), Tone::Fault);
                    }
                }
                Err(reason) => self
                    .transcript
                    .note(tr!(files_not_restored, reason = reason), Tone::Fault),
            },
            Report::Kept(corpus) => {
                if let Some(picker) = &mut self.picker {
                    picker.found(corpus);
                }
            }
            Report::Mcp(step) => self.mcp_step(step),
            Report::Plugins(step) => {
                if let Some((said, fault)) = self.plugin_shelf.step(step, &self.reports) {
                    self.plugin_said(said, fault);
                }
                // The tab opened before its plugins did: once they are there, its keys are its own.
                if self.tab == Tab::Plugins && self.panel_focus && !self.plugin_shelf.keys {
                    self.plugins_refresh();
                    self.plugin_shelf.keys = self.plugin_shelf.takes_keys();
                }
            }
            Report::Key(step) => self.key_step(step),
            Report::Side(id, came) => self.side_came(id, came),
            Report::Suggested(id, came) => {
                let (usage, prices) = self.offer.came(id, came);
                self.pays_beside(usage, prices);
            }
            Report::Files(found) => {
                let (files, truncated) = found;
                self.files = Some((Instant::now(), files, truncated));
                // A file picker still waiting for the walk gets its files, with what was typed in it kept.
                if let Some(picker) = &self.picker
                    && picker.title.starts_with(tr!(files_title))
                {
                    let query = picker.query.clone();
                    let mut fresh = self.file_picker();
                    fresh.query = query;
                    self.picker = Some(fresh);
                }
            }
            Report::Switched(result) => {
                self.busy = None;
                // What follows a turn whose end switched (T73b) goes now — on the new engine, or on the old one when
                // the switch failed, never left waiting.
                let follow = self.after_switch.take();
                match result {
                    Ok((engine, notes)) => {
                        if self.cost.is_some() && engine.prices.is_none() {
                            self.transcript
                                .note(tr!(no_prices, model = engine.model_name()), Tone::Quiet);
                        }
                        let same = self.engine.provider == engine.provider
                            && self.engine.model_name() == engine.model_name();
                        self.engine = engine;
                        // Another model has a cache of its own: the old one's keeping ends, the life is asked anew.
                        self.forget_warm();
                        self.engine
                            .model
                            .set_cache_hour(self.cache_mode == crate::warm::CacheMode::Hour);
                        // The next start begins where the owner switched to.
                        if let Err(reason) = session::keep_choice(&self.parts.home, &self.engine) {
                            self.transcript
                                .note(tr!(choice_unkept, reason = reason), Tone::Quiet);
                        }
                        // A new model has read nothing of this session yet: the window fills on its next call. Only
                        // its effort changed, and what is in it stays.
                        if !same {
                            self.context_used = 0;
                        }
                        for note in notes {
                            self.transcript.note(note, Tone::Quiet);
                        }
                        self.transcript.note(
                            tr!(
                                model_now,
                                provider = self.engine.provider,
                                model = self.engine.model_name()
                            ),
                            Tone::Fine,
                        );
                    }
                    Err(reason) => self.transcript.note(reason, Tone::Fault),
                }
                if let Some(answered) = follow {
                    self.after_turn(answered);
                }
            }
        }
    }

    /// A key, a paste, a click or the wheel.
    pub fn on_terminal(&mut self, event: TermEvent) {
        match event {
            TermEvent::Key(key) if key.kind != KeyEventKind::Release => {
                self.on_key(key);
                self.settle_model_pick();
                self.settle_diff();
                self.refresh_paths();
                // The `/` list Esc closed comes back once the text it closed over changed.
                if self
                    .suggestions_closed
                    .as_ref()
                    .is_some_and(|closed| *closed != self.input.text())
                {
                    self.suggestions_closed = None;
                }
            }
            // The reading mode types nothing, a paste neither (TUI9a); a paste over the panel's keys is the input's,
            // as a key the tab does not use is (T71).
            // A paste while a server's card is open goes into its field, never into the input under it.
            TermEvent::Paste(text) if self.form.is_some() => {
                if let Some(form) = &mut self.form {
                    form.paste(&text);
                }
            }
            TermEvent::Paste(text)
                if self.ask.is_none()
                    && self.picker.is_none()
                    && self.help.is_none()
                    && self.keys_sheet.is_none()
                    && self.reading.is_none() =>
            {
                if self.panel_focus {
                    self.leave_panel();
                }
                if let Some(secret) = &mut self.secret {
                    // A secret is pasted more often than typed: it goes into the hidden entry, never the input.
                    if secret.opened.elapsed() >= ASK_SETTLE {
                        secret.typed.push_str(text.trim());
                    }
                    return;
                }
                if self.opening.is_some() {
                    return;
                }
                match &mut self.search {
                    // A paste while searching is what to search for.
                    Some(search) => {
                        search.query.push_str(&text.replace(['\n', '\r'], " "));
                        search.fresh = true;
                    }
                    None => {
                        // A paste — a drop — of image files is the images (T45), and so for documents.
                        let home = self.parts.home.clone();
                        match glut_app::pasted::file_paths(&text, Some(&home)) {
                            Some(paths) => {
                                self.input_selection = None;
                                self.input_keyed = false;
                                self.attach_files(&paths);
                            }
                            None => {
                                self.vi_makes_room(self.input_selection.is_some());
                                // A paste over a selection replaces it, as typing does (T71).
                                if let Some((from, to)) = self.input_selection.take() {
                                    self.input_keyed = false;
                                    self.input.delete_between(from, to);
                                }
                                self.input.paste(&text);
                            }
                        }
                        self.refresh_paths();
                    }
                }
            }
            TermEvent::Mouse(mouse) => match mouse.kind {
                // Over a list, the review or the plan the stream below takes no wheel and no click.
                MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
                    if self.picker.is_some() || self.review.open => {}
                // The wheel over the help box rolls its list or its page.
                MouseEventKind::ScrollUp | MouseEventKind::ScrollDown if self.help.is_some() => {
                    if let Some(help) = &mut self.help {
                        help.wheel(mouse.kind == MouseEventKind::ScrollUp, WHEEL_LINES);
                    }
                }
                MouseEventKind::ScrollUp if self.keys_sheet.is_some() => {
                    if let Some(scroll) = &mut self.keys_sheet {
                        *scroll = scroll.saturating_sub(WHEEL_LINES);
                    }
                }
                MouseEventKind::ScrollDown if self.keys_sheet.is_some() => {
                    if let Some(scroll) = &mut self.keys_sheet {
                        *scroll = scroll.saturating_add(WHEEL_LINES);
                    }
                }
                // The wheel over the Keys tab rolls the sheet, never the stream beside it.
                MouseEventKind::ScrollUp if self.over_keys_tab(mouse.column) => {
                    self.keys_scroll = self.keys_scroll.saturating_sub(WHEEL_LINES);
                }
                MouseEventKind::ScrollDown if self.over_keys_tab(mouse.column) => {
                    self.keys_scroll = self.keys_scroll.saturating_add(WHEEL_LINES);
                }
                // Over the Plan, Gate or Meter tab the wheel rolls the tab (TUI9a).
                MouseEventKind::ScrollUp if self.over_scrolled_tab(mouse.column) => {
                    self.panel_scroll = self.panel_scroll.saturating_sub(WHEEL_LINES);
                    self.agents_rolled = true;
                }
                MouseEventKind::ScrollDown if self.over_scrolled_tab(mouse.column) => {
                    self.panel_scroll = self.panel_scroll.saturating_add(WHEEL_LINES);
                    self.agents_rolled = true;
                }
                MouseEventKind::ScrollUp if self.plan_view.is_some() => {
                    if let Some(view) = &mut self.plan_view {
                        view.scroll = view.scroll.saturating_sub(WHEEL_LINES);
                    }
                }
                MouseEventKind::ScrollDown if self.plan_view.is_some() => {
                    if let Some(view) = &mut self.plan_view {
                        view.scroll = view.scroll.saturating_add(WHEEL_LINES);
                    }
                }
                // The card is no window onto the stream below it: a click or a drag there reaches nothing.
                MouseEventKind::Down(MouseButton::Left)
                | MouseEventKind::Up(MouseButton::Left)
                | MouseEventKind::Drag(MouseButton::Left)
                    if self.over_side(mouse.column, mouse.row) =>
                {
                    self.press = None;
                }
                MouseEventKind::Down(MouseButton::Left) | MouseEventKind::Up(MouseButton::Left)
                    if self.overlaid() =>
                {
                    self.press = None;
                }
                MouseEventKind::ScrollUp if self.agent_view.is_some() => {
                    if let Some(view) = &mut self.agent_view {
                        view.scroll = view.scroll.saturating_add(WHEEL_LINES);
                    }
                }
                MouseEventKind::ScrollDown if self.agent_view.is_some() => {
                    if let Some(view) = &mut self.agent_view {
                        view.scroll = view.scroll.saturating_sub(WHEEL_LINES);
                    }
                }
                MouseEventKind::ScrollUp if self.over_side(mouse.column, mouse.row) => {
                    if let Some(side) = &mut self.side {
                        side.roll(-(WHEEL_LINES as isize));
                    }
                }
                MouseEventKind::ScrollDown if self.over_side(mouse.column, mouse.row) => {
                    if let Some(side) = &mut self.side {
                        side.roll(WHEEL_LINES as isize);
                    }
                }
                // Nor does the stream roll unseen under the panel.
                MouseEventKind::ScrollUp | MouseEventKind::ScrollDown if self.panel_over() => {}
                MouseEventKind::ScrollUp => self.scroll_by(WHEEL_LINES as isize),
                MouseEventKind::ScrollDown => self.scroll_by(-(WHEEL_LINES as isize)),
                // A question waits for its key: the panel takes no click meanwhile.
                MouseEventKind::Down(MouseButton::Left)
                    if self.panel_drawn
                        && self.ask.is_none()
                        && self.form.is_none()
                        && self.secret.is_none()
                        && self.opening.is_none()
                        && !self.plan_asks()
                        && self.panel_spot(mouse.column, mouse.row).is_some() =>
                {
                    self.press = None;
                    if let Some(spot) = self.panel_spot(mouse.column, mouse.row) {
                        self.click_panel(spot);
                    }
                }
                MouseEventKind::Down(MouseButton::Left)
                    if self.squad_at(mouse.column, mouse.row).is_some() =>
                {
                    self.press = None;
                    if let Some(id) = self.squad_at(mouse.column, mouse.row) {
                        self.open_agent(crate::agents::Row::Mate(id));
                    }
                }
                MouseEventKind::Down(MouseButton::Left)
                    if self.input_at(mouse.column, mouse.row).is_some() =>
                {
                    self.selection = None;
                    self.press = None;
                    self.input_selection = None;
                    self.input_keyed = false;
                    self.input_press = self.input_at(mouse.column, mouse.row);
                    // A click in the input gives it the keys.
                    self.leave_panel();
                }
                MouseEventKind::Drag(MouseButton::Left) if self.input_press.is_some() => {
                    if let (Some(anchor), Some(head)) =
                        (self.input_press, self.input_toward(mouse.column, mouse.row))
                    {
                        self.input_selection = (anchor != head).then_some((anchor, head));
                    }
                }
                MouseEventKind::Up(MouseButton::Left) if self.input_press.is_some() => {
                    let press = self.input_press.take();
                    match self.input_selection {
                        // A drag copies what it selected, as in the stream; the selection stays lit until a key.
                        Some((from, to)) => {
                            let text = self.input.copied_between(from, to);
                            if !text.is_empty() {
                                self.copy_text(&text);
                            }
                        }
                        // A click puts the cursor there.
                        None => {
                            if let Some((line, col)) = press {
                                // Vi's Normal mode stands on a character, never after the last.
                                let normal = self.vi_commands();
                                let col = if normal {
                                    col.saturating_sub(usize::from(self.input.ends_at(line, col)))
                                } else {
                                    col
                                };
                                self.input.put_cursor((line, col));
                            }
                        }
                    }
                }
                MouseEventKind::Down(MouseButton::Left) => {
                    self.selection = None;
                    self.input_selection = None;
                    let at = ratatui::layout::Position::new(mouse.column, mouse.row);
                    if mouse.column < self.stream_width
                        || self.panel_over() && !self.panel_area.contains(at)
                    {
                        self.leave_panel();
                    }
                    self.press = (mouse.column < self.stream_width)
                        .then(|| self.point_at(mouse.column, mouse.row))
                        .flatten()
                        .map(|point| (point, self.stream_layout));
                }
                MouseEventKind::Drag(MouseButton::Left) => self.drag(mouse.column, mouse.row),
                MouseEventKind::Up(MouseButton::Left) => self.release(mouse.row),
                _ => {}
            },
            _ => {}
        }
    }

    fn on_key(&mut self, mut key: KeyEvent) {
        // Esc by its other name, which a terminal with the keyboard protocol sends as typed.
        if key.code == KeyCode::Char('[') && key.modifiers == KeyModifiers::CONTROL {
            (key.code, key.modifiers) = (KeyCode::Esc, KeyModifiers::NONE);
        }
        // What was selected in the input is the input's keys' to act on (T71); a key anything else takes lets it go,
        // a press under way too.
        let selection = self.input_selection.take();
        self.input_press = None;
        // A selection made with ⇧ is copied at the first key that does not go on with it, whoever takes that key.
        if std::mem::take(&mut self.input_keyed)
            && let Some((anchor, head)) = selection
        {
            if extends_selection(key) {
                self.input_keyed = true;
            } else {
                let text = self.input.copied_between(anchor, head);
                if !text.is_empty() {
                    self.copy_text(&text);
                }
            }
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        if ctrl && matches!(key.code, KeyCode::Char('c' | 'C')) {
            return self.interrupt();
        }
        // ⌃P or ⌃] the other pane (T36a) — whatever this one shows: it is how the owner reaches the other's question.
        // ⌃P is a letter, the same key on every layout. Where `]` takes ⌥, ⌃] arrives as ⌃⌥ and the digit under it:
        // ⌃⌥6 on a German Mac, ⌃⌥9 from the owner's Voyager (seen 2026-10-24) — both taken, as the owner reaches
        // them with one finger; a terminal without the keyboard protocol sends ⌃] as ⌃5.
        let bracket = match key.code {
            KeyCode::Char(']' | '5' | '6') => true,
            KeyCode::Char('9') => alt,
            _ => false,
        };
        if ctrl
            && (bracket || matches!(key.code, KeyCode::Char('p' | 'P')))
            && key.kind != KeyEventKind::Repeat
        {
            self.chord = false;
            self.pane_request = Some(crate::panes::Request::Toggle);
            return;
        }
        self.quit_armed = None;
        // Esc Esc is two Esc in a row: any other key between them makes it none.
        if key.code != KeyCode::Esc {
            self.last_esc = None;
        }
        // A question or a list over the screen takes the keys from the panel for good: after it, keys type again.
        if self.plan_asks()
            || self.ask.is_some()
            || self.form.is_some()
            || self.opening.is_some()
            || self.picker.is_some()
        {
            self.leave_panel();
        }
        if self.form.is_some() {
            return self.on_form_key(key);
        }
        if self.plan_asks() {
            return self.on_plan_key(key);
        }
        if self.ask.is_some() {
            // Whoever reads block by block keeps the keys: the next `j` there would be a yes here. The question's
            // moment begins once ⎋ ends the reading.
            if self.reads_on() {
                self.on_reading_key(key);
                if let Some(open) = &mut self.ask {
                    open.opened = Instant::now();
                }
                return;
            }
            return self.on_ask_key(key);
        }
        if self.secret.is_some() {
            return self.on_secret_key(key);
        }
        if self.asks_to_open() {
            return self.on_opening_key(key);
        }
        // Under a list or a view it waits, and its moment begins once that is gone.
        if let Some(opening) = &mut self.opening {
            opening.opened = Instant::now();
        }
        if self.picker.is_some() {
            return self.on_picker_key(key);
        }
        if let Some(help) = &mut self.help {
            if help.key(key, self.overlay_rows) == crate::helpbox::Step::Close {
                self.help = None;
            }
            return;
        }
        if self.keys_sheet.is_some() {
            return self.on_sheet_key(key);
        }
        if self.review.open {
            let action = self.review.key(key);
            return self.review_do(action);
        }
        if self.plan_view.is_some() {
            return self.on_plan_key(key);
        }
        if self.agent_view.is_some() {
            return self.on_agent_key(key);
        }
        if self.picture_view.is_some() {
            return self.on_picture_key(key);
        }
        if self.reading.is_some() && self.on_reading_key(key) {
            return;
        }
        if self.panel_focus && self.on_panel_key(key) {
            return;
        }
        if self.agents_list.is_some() && self.on_agents_list_key(key) {
            return;
        }
        if self.project_todos.keys && self.on_todos_key(key) {
            return;
        }
        if self.runs.keys && self.on_runs_key(key) {
            return;
        }
        if self.plugin_shelf.keys && self.on_plugins_key(key) {
            return;
        }
        if self.search.is_some() {
            self.chord = false;
            return self.on_search_key(key);
        }
        if key.code == KeyCode::F(3) {
            self.chord = false;
            self.scrollback_request = true;
            return;
        }
        if key.code == KeyCode::F(2) {
            self.chord = false;
            self.mouse_request = Some(!self.mouse_held);
            return;
        }
        if ctrl && matches!(key.code, KeyCode::Char('f')) {
            self.chord = false;
            self.search = Some(Search::default());
            return;
        }
        if !self.chord && self.on_selection_key(key, selection) {
            return;
        }
        // In vi's Normal mode too: there ⇥ says nothing.
        let plain = key.code == KeyCode::Tab && key.modifiers == KeyModifiers::NONE;
        if plain && !self.chord && self.take_reply() {
            return;
        }
        // The vi mode sees a key before the input does: Normal mode's keys are its own, Insert mode types.
        if let Some(vi) = &mut self.vi
            && !self.chord
        {
            match crate::vi::key(vi, &mut self.input, key) {
                crate::vi::Outcome::Done => return,
                crate::vi::Outcome::NoLine => return self.say(tr!(vim_no_line)),
                crate::vi::Outcome::Pass if !vi.commands() => {}
                crate::vi::Outcome::Pass if crate::vi::changes(key) => {
                    let marked = vi.marked(&self.input).is_some();
                    vi.makes_room(&mut self.input);
                    // It took out what was marked, and no word beside it.
                    if marked && matches!(key.code, KeyCode::Backspace | KeyCode::Delete) {
                        return;
                    }
                }
                crate::vi::Outcome::Pass if crate::vi::types(key) => {
                    // While Glut works, ⇥ still puts the message behind the turn.
                    if key.code == KeyCode::Tab && self.working() {
                        self.queue_next();
                    }
                    return;
                }
                crate::vi::Outcome::Pass => {}
            }
        }
        if ctrl && matches!(key.code, KeyCode::Char('k')) {
            self.chord = false;
            return self.show_keys();
        }
        // `@` at a word's start opens the folder's files to mention; Esc keeps the `@` as typed.
        if key.code == KeyCode::Char('@') && self.input.at_word_start() {
            self.chord = false;
            return self.mention();
        }
        let suggestions = self.suggestions();
        // A chord's second key is the chord's, not the list's (`⌃X ↑` over a typed `/`).
        if !suggestions.is_empty() && !self.chord {
            let chosen = suggestions[self.suggested.min(suggestions.len() - 1)].name;
            match key.code {
                KeyCode::Up => return self.suggested = self.suggested.saturating_sub(1),
                // Esc closes the list and only it (T71): the turn under it goes on, no rewind is armed.
                KeyCode::Esc => return self.suggestions_closed = Some(self.input.text()),
                KeyCode::Down => {
                    return self.suggested = (self.suggested + 1).min(suggestions.len() - 1);
                }
                KeyCode::Tab => {
                    self.input.clear();
                    return self.input.insert_text(&format!("/{chosen} "));
                }
                // Enter on a lone `/` or on what a command does only fills the chosen one in, as Tab does: it runs
                // only a command whose name was typed (`/` Enter must not be `/clear`, nor `/new` be it).
                KeyCode::Enter
                    if !shift
                        && !alt
                        && !self.input.text().get(1..).is_some_and(|typed| {
                            !typed.is_empty() && chosen.starts_with(typed)
                        }) =>
                {
                    self.input.clear();
                    return self.input.insert_text(&format!("/{chosen} "));
                }
                // Enter on a part of a name takes the chosen command.
                KeyCode::Enter if !shift && !alt && self.input.text() != format!("/{chosen}") => {
                    self.input.clear();
                    self.input.insert_text(&format!("/{chosen}"));
                }
                _ => {}
            }
        }
        // The path list (T68): ↑↓ pick, ⇥ completes as far as only one fits (else takes), ⏎ takes what ↑↓ picked,
        // Esc closes.
        if let Some(listing) = &self.paths
            && !self.chord
            && self.picker.is_none()
            && self.ask.is_none()
            && self.form.is_none()
        {
            let last = listing.entries.len() - 1;
            let chosen = self.path_chosen.min(last);
            match key.code {
                KeyCode::Up if !shift && !ctrl && !alt => {
                    self.path_picked = true;
                    return self.path_chosen = chosen.saturating_sub(1);
                }
                KeyCode::Down if !shift && !ctrl && !alt => {
                    self.path_picked = true;
                    return self.path_chosen = (chosen + 1).min(last);
                }
                KeyCode::Tab => {
                    let start = listing.start.clone();
                    return match listing.common() {
                        Some(common) if listing.entries.len() > 1 => {
                            self.replace_path_start(&start, &common)
                        }
                        _ => self.take_path(chosen),
                    };
                }
                KeyCode::Enter if !shift && !alt && self.path_picked => {
                    return self.take_path(chosen);
                }
                // Esc closes the list and only it (T71); the next Esc stops the turn. The list goes with the text it
                // stood for.
                KeyCode::Esc => {
                    self.paths_closed = Some(self.input.text());
                    self.paths = None;
                    return;
                }
                _ => {}
            }
        }
        if self.picker.is_some() {
            self.chord = false;
        }
        if std::mem::take(&mut self.chord) {
            match key.code {
                KeyCode::Char('e' | 'E') => self.edit_request = Some(self.input.expanded()),
                // T36a, as Emacs has them; since T36f a new pane goes into the grid, so both split alike.
                KeyCode::Char('2' | '3') => {
                    self.pane_request = Some(crate::panes::Request::Split {
                        resume: false,
                        place: crate::panes::Place::Ask,
                        role: None,
                    })
                }
                // T36f, as Emacs widens and narrows a window: the main pane's share of the width.
                KeyCode::Char('}') => {
                    self.pane_request = Some(crate::panes::Request::Widen(crate::panes::SHARE_STEP))
                }
                KeyCode::Char('{') => {
                    self.pane_request =
                        Some(crate::panes::Request::Widen(-crate::panes::SHARE_STEP))
                }
                KeyCode::Char('0') => self.pane_request = Some(crate::panes::Request::Close),
                // T36e: an agent in the background — its role picked first —, or this pane sent there.
                KeyCode::Char('b' | 'B') => self.picker = Some(self.background_picker()),
                KeyCode::Char('h' | 'H') => self.pane_request = Some(crate::panes::Request::Hide),
                // TUI9a: the Agents tab (⌃A is the line's start, as in the shell), the reading mode, the panel's keys.
                // ⌃X T was the Team tab's, which is in it now.
                KeyCode::Char('a' | 'A' | 't' | 'T') => return self.show_agents(),
                // T60b: the Runs tab (⌃R is the review).
                KeyCode::Char('r' | 'R') => return self.open_tab(Tab::Runs),
                // Plugins step 5: the Plugins tab.
                KeyCode::Char('p' | 'P') => return self.open_tab(Tab::Plugins),
                // The tabs with a key of their own have a letter here too: one way to each of them, as the card lists.
                KeyCode::Char('l' | 'L') => return self.open_tab(Tab::Plan),
                KeyCode::Char('g' | 'G') => return self.open_tab(Tab::Gate),
                KeyCode::Char('m' | 'M') => return self.open_tab(Tab::Meter),
                KeyCode::Char('d' | 'D') => return self.show_todos(),
                KeyCode::Char('k' | 'K') => return self.show_keys(),
                KeyCode::Up => return self.start_reading(),
                KeyCode::Tab => return self.focus_panel(),
                // Esc only lets the chord go; another key says it is none (T71) instead of vanishing.
                KeyCode::Esc => {}
                _ => self.say(tr!(chord_unknown, key = key_name(key))),
            }
            // Another chord gives the Agents list's keys back: they are the input's after it.
            self.agents_list = None;
            return;
        }
        match key.code {
            KeyCode::Char('x') if ctrl => self.chord = true,
            KeyCode::Char('a') if ctrl => self.input.home(),
            // ⌃V: the clipboard's image into the message (T45) — the terminal's ⌘V pastes text alone.
            KeyCode::Char('v') if ctrl => self.attach_clipboard(),
            KeyCode::Char('y') if ctrl => self.show_todos(),
            KeyCode::Char('b') if ctrl => self.open_tab(Tab::Plan),
            KeyCode::Char('g') if ctrl => self.open_tab(Tab::Gate),
            // Ctrl+M is Enter to a terminal: the meter is on N.
            KeyCode::Char('n') if ctrl => self.open_tab(Tab::Meter),
            KeyCode::Char('r') if ctrl => self.open_review(crate::review::Scope::Turn),
            KeyCode::Enter if shift || alt => self.input.newline(),
            KeyCode::Char('j') if ctrl => self.input.newline(),
            // At the step limit, ⏎ on the empty input goes on where the turn stopped (T73b); at the session's
            // budget only once a higher limit lets it.
            KeyCode::Enter if self.go_on && self.input.is_empty() && !self.working() => {
                if !self.budget_stops() {
                    self.go_on = false;
                    self.send(session::GO_ON.to_owned());
                }
            }
            KeyCode::Enter => {
                self.submit();
                // A message that went starts the next one in Insert mode, as `/vim on` does.
                if let Some(vi) = &mut self.vi
                    && self.input.is_empty()
                {
                    vi.starts();
                }
            }
            KeyCode::BackTab => self.cycle_mode(),
            // A side question's card goes first (T57): its Esc never stops the turn under it.
            KeyCode::Esc if self.side.is_some() => self.close_side(),
            // A selection goes first: Esc lets it go, the next one stops Glut.
            KeyCode::Esc if self.selection.is_some() => self.selection = None,
            // A message of another model held for the owner (T83, Q10): Esc drops it, the input empty.
            KeyCode::Esc
                if self.running.is_none()
                    && self.input.is_empty()
                    && !self.mail.held().is_empty()
                    && self.mail.is_settled() =>
            {
                self.mail.drop_held(None);
                self.last_esc = None;
                self.say(tr!(held_dropped));
            }
            KeyCode::Esc => {
                if let Some(cancel) = &self.running {
                    cancel.cancel();
                    self.last_esc = None;
                } else if self.busy == Some(Busy::Looking) {
                    self.last_esc = None;
                    self.pane_request = Some(crate::panes::Request::Goal("pause".to_owned()));
                } else if self.working() {
                    // Compacting, handing off or switching: nothing to stop, nothing to rewind yet.
                    self.last_esc = None;
                } else if self
                    .last_esc
                    .is_some_and(|pressed| pressed.elapsed() < DOUBLE_ESC)
                {
                    // Esc Esc: go back to before one of the owner's messages (T11).
                    self.last_esc = None;
                    self.picker = Some(self.rewind_picker());
                } else {
                    self.last_esc = Some(Instant::now());
                }
            }
            KeyCode::Char('d') if ctrl && self.input.is_empty() && !self.working() => {
                self.quit = true
            }
            // Folding moves the lines a selection was on: it lets go.
            KeyCode::Char('o') if ctrl => {
                self.selection = None;
                self.transcript.unfold_all();
            }
            // Ctrl+T: every thought open, or all folded again (an "off" choice comes back as folded).
            KeyCode::Char('t') if ctrl => {
                let next = match self.transcript.thinking {
                    Thinking::Open => Thinking::Folded,
                    Thinking::Folded | Thinking::Off => Thinking::Open,
                };
                self.selection = None;
                self.set_thinking(next);
            }
            KeyCode::Char('w') if ctrl => self.input.delete_word(),
            KeyCode::Char('u') if ctrl => self.input.delete_to_start(),
            KeyCode::Char('e') if ctrl => self.input.end(),
            KeyCode::Char('b') if alt => self.input.word_left(),
            KeyCode::Char('f') if alt => self.input.word_right(),
            KeyCode::Backspace if alt || ctrl => self.input.delete_word(),
            KeyCode::Backspace => self.input.backspace(),
            KeyCode::Delete => self.input.delete(),
            KeyCode::Left if alt || ctrl => self.input.word_left(),
            KeyCode::Right if alt || ctrl => self.input.word_right(),
            KeyCode::Left => self.input.left(),
            KeyCode::Right => self.input.right(),
            KeyCode::Home => self.input.home(),
            KeyCode::End => self.input.end(),
            KeyCode::Up if ctrl || alt => self.take_back(),
            KeyCode::Up if shift => self.scroll_by(1),
            KeyCode::Down if shift => self.scroll_by(-1),
            KeyCode::Up => self.input.up(),
            KeyCode::Down => self.input.down(),
            KeyCode::PageUp if self.side_shown() => self.roll_side(-1),
            KeyCode::PageDown if self.side_shown() => self.roll_side(1),
            KeyCode::PageUp => self.scroll_by(self.page()),
            KeyCode::PageDown => self.scroll_by(-self.page()),
            // Tab while Glut works queues the message for after the turn (T10; Alt+Enter is a new line in many
            // terminals); idle, it is a space.
            // A command's word half typed: ⇥ completes it (`/motion c` → `/motion calm`).
            KeyCode::Tab if self.input.at_end() => {
                let text = self.input.text();
                let offer =
                    crate::commands::offer(&text, |source| self.argument_values(source), true);
                match offer {
                    // The one word it can become, begun or not (`/show ` with one agent), a space after it: the next
                    // place shows faintly (T71).
                    Some(offer) if offer.words.len() == 1 => {
                        self.replace_path_start(&offer.start, &format!("{} ", offer.words[0]));
                    }
                    // Several, or a list Esc closed: ⇥ shows what the place takes.
                    Some(_) => {
                        self.paths_closed = None;
                        self.values_asked = Some(text);
                    }
                    None if self.working() => self.queue_next(),
                    None => self.input.insert(' '),
                }
            }
            KeyCode::Tab if self.working() => self.queue_next(),
            KeyCode::Tab => self.input.insert(' '),
            KeyCode::Char(c) if !ctrl => {
                self.input.insert(c);
                self.suggested = 0;
                self.prepare_while_typing();
            }
            _ => {}
        }
    }

    /// ⇧←→ and ⇧Home/End select in the input, and a key reaching the input acts on what is selected (T71):
    /// Backspace and Delete delete it, a plainly typed character replaces it, ← and → let it go at its edge; Esc keeps
    /// it and does its own work, any other key lets it go first. `true` when the key is spent.
    fn on_selection_key(
        &mut self,
        key: KeyEvent,
        selection: Option<((usize, usize), (usize, usize))>,
    ) -> bool {
        if extends_selection(key) {
            // A drag's head is where ⇧ goes on from; the cursor stands at the head from now on.
            let anchor = match selection {
                Some((anchor, head)) => {
                    self.input.put_cursor(head);
                    anchor
                }
                None => self.input.cursor(),
            };
            match key.code {
                KeyCode::Left => self.input.left(),
                KeyCode::Right => self.input.right(),
                KeyCode::Home => self.input.put_cursor((0, 0)),
                _ => self.input.put_cursor(self.input.last_place()),
            }
            let head = self.input.cursor();
            self.input_selection = (anchor != head).then_some((anchor, head));
            self.input_keyed = self.input_selection.is_some();
            return true;
        }
        let Some((anchor, head)) = selection else {
            return false;
        };
        let (from, to) = if anchor <= head {
            (anchor, head)
        } else {
            (head, anchor)
        };
        // ⇧ only makes a capital: ⌥B or ⌃W are motions and edits of their own, the selection only lets go before them.
        let plain = (key.modifiers - KeyModifiers::SHIFT).is_empty();
        let normal = self.vi_commands();
        match key.code {
            KeyCode::Esc => self.input_selection = Some((anchor, head)),
            KeyCode::Backspace | KeyCode::Delete => {
                self.vi_makes_room(true);
                self.input.delete_between(from, to);
                return true;
            }
            // In vi's Normal mode a letter is a command, not text: the selection only lets go.
            KeyCode::Char(_) if plain && !normal => self.input.delete_between(from, to),
            KeyCode::Left if key.modifiers.is_empty() => {
                self.input.put_cursor(from);
                return true;
            }
            KeyCode::Right if key.modifiers.is_empty() => {
                self.input.put_cursor(to);
                return true;
            }
            _ => {}
        }
        false
    }

    /// The names that fit the path at the input's end (T68), read anew after every key — only while the input has
    /// the keys and no command list is up.
    fn refresh_paths(&mut self) {
        let text = self.input.text();
        let free = self.picker.is_none()
            && self.ask.is_none()
            && self.form.is_none()
            && self.search.is_none()
            && self.reading.is_none()
            && !self.panel_focus
            && self.input.at_end()
            && !self.vi_commands()
            && self.suggestions().is_empty()
            && self.paths_closed.as_deref() != Some(text.as_str());
        let projects = self.parts.projects;
        let listing = free
            .then(|| {
                crate::paths::typed(&text, |name| {
                    (name != "projects" || projects)
                        .then(|| crate::commands::takes_path(name))
                        .flatten()
                })
            })
            .flatten()
            .and_then(|typed| crate::paths::list(typed, &self.parts.home, &self.parts.config.cwd));
        // No path typed: a command's words and values (T71) — a list for several, one shows faintly instead.
        if self.values_asked.as_deref() != Some(text.as_str()) {
            self.values_asked = None;
        }
        let asked = self.values_asked.is_some();
        let listing = listing.or_else(|| {
            let offer = free
                .then(|| {
                    crate::commands::offer(&text, |source| self.argument_values(source), asked)
                })
                .flatten()
                .filter(|offer| asked || offer.words.len() > 1)?;
            Some(crate::paths::Listing {
                start: offer.start,
                entries: offer
                    .words
                    .into_iter()
                    .map(|name| crate::paths::Entry { name, dir: false })
                    .collect(),
                more: 0,
                folder: std::path::PathBuf::new(),
                values: Some(offer.title),
            })
        });
        // The same folder and start keep the owner's place in the list.
        let same = matches!(
            (&self.paths, &listing),
            (Some(old), Some(new))
                if old.folder == new.folder && old.start == new.start && old.values == new.values
        );
        if !same {
            self.path_chosen = 0;
            self.path_picked = false;
        }
        if self.paths_closed.as_deref() != Some(text.as_str()) {
            self.paths_closed = None;
        }
        self.paths = listing;
    }

    /// The typed start of the path's last name replaced by `name`.
    fn replace_path_start(&mut self, start: &str, name: &str) {
        for _ in start.chars() {
            self.input.backspace();
        }
        self.input.insert_text(name);
    }

    /// Takes the name chosen in the path list: a folder with its `/`, the list going on in it; a file ends the list.
    fn take_path(&mut self, chosen: usize) {
        let Some(listing) = self.paths.take() else {
            return;
        };
        let entry = &listing.entries[chosen.min(listing.entries.len() - 1)];
        let name = if entry.dir {
            format!("{}/", entry.name)
        } else if listing.values.is_some() {
            // A command's word taken, the next place follows a space: its arguments show faintly there.
            format!("{} ", entry.name)
        } else {
            entry.name.clone()
        };
        self.replace_path_start(&listing.start, &name);
        if !entry.dir && listing.values.is_none() {
            self.paths_closed = Some(self.input.text());
        }
    }

    /// The commands that fit what is typed: the input is a `/` and part of a name, nothing after it yet.
    pub fn suggestions(&self) -> Vec<&'static crate::commands::Command> {
        let text = self.input.text();
        // In vi's Normal mode the arrows are the text's.
        let Some(typed) = text.strip_prefix('/').filter(|_| !self.vi_commands()) else {
            return Vec::new();
        };
        if typed.contains([' ', '\n', '/'])
            || self.suggestions_closed.as_deref() == Some(text.as_str())
        {
            return Vec::new();
        }
        let mut fitting = crate::commands::fitting(typed);
        if !self.parts.projects {
            fitting.retain(|command| command.name != "projects");
        }
        fitting
    }

    /// Enter: a command when the input is one, else the next message. A command that has to wait while Glut works
    /// stays in the input, like a message; a first word with a slash in it (`/usr/bin is missing`) is a message.
    fn submit(&mut self) {
        let text = self.input.text();
        // The first word sent, whatever it is, says the welcome was read (TUI9c).
        if self.first_start && !text.trim().is_empty() {
            self.first_start = false;
            if let Err(reason) = prefs::set_welcomed(&self.parts.home) {
                self.transcript.note(reason, Tone::Fault);
            }
            // A first start's news is this build's: none to show after it (#158).
            let _ = crate::version::mark_seen(&self.parts.home);
        }
        // The news were read with the welcome: once (#158).
        if !self.news.is_empty() && !text.trim().is_empty() {
            self.news.clear();
            if self.news_shown
                && let Err(reason) = crate::version::mark_seen(&self.parts.home)
            {
                self.transcript.note(reason, Tone::Fault);
            }
        }
        // T58: asked once per message; the answer counts for this submit only, whatever stops it.
        let answer = self.secrets_answer.take();
        self.secrets_for_queue = false;
        if self.input.broken_pastes() > 0 {
            self.transcript.note(tr!(paste_lost), Tone::Fault);
            return;
        }
        // A message waits for what is still read — not for good: what takes too long comes back as unread.
        if !text.trim_start().starts_with('/') && self.attaching > 0 {
            self.say(tr!(attachment_reading));
            return;
        }

        if let Some(command) = text.trim().strip_prefix('/') {
            let (name, rest) = command.split_once(' ').unwrap_or((command, ""));
            if !name.is_empty() && !name.contains('/') {
                if self.working() && (waits(name, rest.trim()) || self.names_skill(name)) {
                    self.transcript
                        .note(tr!(command_waits, name = name), Tone::Quiet);
                    return;
                }
                // A side question, a message to another pane or an agent, a skill's or a plan's text: the owner's words
                // to a model too. `/secrets add` names a format, not a secret.
                if name != "secrets" && self.asks_about_secrets(&text, answer) {
                    return;
                }
                let command = self.owners_words(command.to_owned(), answer);
                self.input.take();
                return self.command(&command);
            }
        }
        // `!!cmd` runs for the owner alone, at any time; `!cmd` hands its output to the model, so it waits while a
        // turn holds the conversation. Only a first `!` right before the command makes one (the input shows it).
        if let Some((alone, command)) = owners_command(&text) {
            if !alone && self.working() {
                self.transcript.note(tr!(shell_waits), Tone::Quiet);
                return;
            }
            // The command as sent: a paste in it given back.
            let expanded = self.input.take();
            let command = owners_command(&expanded).map_or(command, |(_, command)| command);
            return self.shell(command, !alone);
        }
        let expanded = self.input.expanded();
        if self.asks_about_secrets(&expanded, answer) {
            return;
        }
        // A message with images (T45) goes as a turn of its own, to a model that sees them.
        let images = self.input.images();
        if !images.is_empty() {
            if self.engine.images == Some(false) {
                return self.transcript.note(
                    tr!(model_no_images, model = self.engine.model_name()),
                    Tone::Fault,
                );
            }
            if self.working() {
                return self.say(tr!(images_wait));
            }
            if self.budget_stops() {
                return;
            }
            // Numbered now, on from the whole conversation.
            let first = self.first_to_send();
            self.input.renumber(first);
            let images = self.input.images();
            self.images_sent = images
                .iter()
                .map(|image| image.number)
                .max()
                .unwrap_or(0)
                .max(self.images_sent);
            let prompt = self.input.take();
            let prompt = self.owners_words(prompt, answer);
            return self.send_with(prompt, images);
        }
        if self.working() {
            // While a turn runs, Enter steers it: the message joins before its next step. While Glut compacts or
            // switches, it waits as the next message.
            if self.input.is_empty() {
                return;
            }
            let text = self.input.take();
            let text = self.owners_words(text, answer);
            // A steer or a queued message is the owner's word too (T36c: it ends a chain between models).
            self.owner_spoke = true;
            match &self.steering {
                Some(inbox) => {
                    inbox.send(text);
                    self.say(tr!(steer_taken));
                }
                None => {
                    self.queue.push(text);
                    self.send_when_free = true;
                    self.say(tr!(queued_free));
                }
            }
            return;
        }
        // Enter on an empty input lets a held message of another pane's model go on (T36c) — the owner read it in
        // the stream — before what waits in the queue (after a turn the owner stopped).
        if self.input.is_empty()
            && self.mail.is_settled()
            && !self.budget_reached()
            && let Some(next) = self.mail.let_in(None)
        {
            self.owner_spoke = true;
            // The note it waited under says it is in now, in the hue of the pane it came from; the message is not shown
            // a second time below it.
            let shown = crate::tell::shown(&next.message).unwrap_or_default();
            let tone = crate::tell::from(&next.message).map_or(Tone::Heed, Tone::Pane);
            self.held_shown =
                self.transcript
                    .renote(next.note, format!("{shown}\n— {}", tr!(held_let_in)), tone);
            return self.send(next.message);
        }
        if !self.input.is_empty() && self.budget_stops() {
            return;
        }
        if self.input.is_empty() && !self.queue.is_empty() {
            if self.budget_stops() {
                return;
            }
            let next = self.queue.remove(0);
            return self.send(next);
        }
        let prompt = self.input.take();
        let prompt = self.owners_words(prompt, answer);
        self.send(prompt);
    }

    /// Whether the owner's `text` holds what looks like a key and is asked about first (T58): a guarded list — no key
    /// typed before it showed answers it, Enter sends masked —, the message kept in the input meanwhile. `answer` is
    /// the owner's word already given for it.
    fn asks_about_secrets(&mut self, text: &str, answer: Option<bool>) -> bool {
        if answer.is_some() {
            return false;
        }
        let Some(masks) = &self.parts.config.masks else {
            return false;
        };
        let kinds = masks.kinds_in(text);
        if kinds.is_empty() {
            return false;
        }
        self.picker = Some(
            Picker::new(
                tr!(secrets_in_message, kinds = kinds.join(", ")),
                vec![
                    Item::plain(
                        tr!(secrets_send_masked),
                        tr!(secrets_send_masked_detail),
                        Pick::SendSecrets(true),
                    ),
                    Item::plain(tr!(secrets_send_as_is), "", Pick::SendSecrets(false)),
                    Item::plain(tr!(secrets_back), "", Pick::Shown),
                ],
                None,
            )
            .guarded(),
        );
        true
    }

    /// The owner's words as they go (T58): masked when the owner chose so, else as typed.
    fn owners_words(&self, text: String, answer: Option<bool>) -> String {
        match (&self.parts.config.masks, answer) {
            (Some(masks), Some(true)) => masks.mask(&text, session::YOUR_MESSAGE).text,
            _ => text,
        }
    }

    /// Tab while Glut works: the message waits until the turn is done and goes as the next one.
    fn queue_next(&mut self) {
        if self.input.is_empty() {
            return;
        }
        // A queued message is text: one with images waits in the input until the turn is done (T45).
        if !self.input.images().is_empty() {
            return self.say(tr!(images_wait));
        }
        // T58: asked about before it waits, as before it goes.
        let answer = self.secrets_answer.take();
        self.secrets_for_queue = true;
        let expanded = self.input.expanded();
        if self.asks_about_secrets(&expanded, answer) {
            return;
        }
        let text = self.input.take();
        let text = self.owners_words(text, answer);
        self.queue.push(text);
        self.owner_spoke = true;
        self.say(tr!(queued_turn));
    }

    /// Alt+↑ (or Ctrl+↑, which macOS keeps for Mission Control): the last message waiting — queued, or sent to steer
    /// and not yet taken — back into the input.
    fn take_back(&mut self) {
        if !self.input.is_empty() {
            return self.say(tr!(input_full));
        }
        let back = self
            .queue
            .pop()
            .or_else(|| self.steering.as_ref().and_then(glut::Inbox::take_back));
        match back {
            Some(text) => self.input.insert_text(&text),
            None => self.say(tr!(nothing_waits)),
        }
    }

    /// Runs the owner's own command in the folder, beside the session; its output comes back as a report.
    fn shell(&mut self, command: String, to_model: bool) {
        if !self.parts.owner_shell {
            return self.transcript.note(tr!(no_shell), Tone::Fault);
        }
        self.shells += 1;
        let id = format!("shell-{}", self.shells);
        self.transcript.push(crate::transcript::Kind::Tool {
            id: id.clone(),
            name: if to_model { "!" } else { "!!" }.into(),
            target: command.clone(),
            state: crate::transcript::ToolState::Running,
            gate: Some(
                if to_model {
                    tr!(shell_for_glut)
                } else {
                    tr!(shell_alone)
                }
                .into(),
            ),
            edit: None,
            output: String::new(),
            unfolded: true,
            depth: 0,
        });
        let cwd = self.parts.config.cwd.clone();
        let reports = self.reports.clone();
        tokio::spawn(async move {
            let ran = crate::shell::run(&command, &cwd).await;
            let _ = reports.send(Report::Shell {
                id,
                command,
                ran,
                to_model,
            });
        });
    }

    /// `@` and the file picker after it: a space first where the cursor is inside a word.
    fn mention(&mut self) {
        if !self.input.at_word_start() {
            self.input.insert(' ');
        }
        self.input.insert('@');
        // The walk runs beside the screen; a minute-old one is used as it is.
        let fresh = self
            .files
            .as_ref()
            .is_some_and(|(walked, _, _)| walked.elapsed() < FILES_FRESH);
        if !fresh {
            let cwd = self.parts.config.cwd.clone();
            let reports = self.reports.clone();
            tokio::task::spawn_blocking(move || {
                let _ = reports.send(Report::Files(glut_app::finder::files(&cwd)));
            });
        }
        self.picker = Some(self.file_picker());
    }

    /// The folder's files to mention after `@`, as the file tools see them (`.gitignore` kept) — while the walk
    /// runs, an empty list that says so. A name a terminal would act on, or that hides what it is, is left out.
    fn file_picker(&self) -> Picker {
        let Some((_, files, truncated)) = &self.files else {
            return Picker::new(tr!(files_looking), Vec::new(), None);
        };
        let items = files
            .iter()
            .filter(|path| crate::transcript::clean(path) == **path)
            .map(|path| Item::plain(path.clone(), "", Pick::File(path.clone())))
            .collect();
        let title = if *truncated {
            tr!(files_truncated).to_owned()
        } else {
            tr!(files_title).to_owned()
        };
        Picker::new(title, items, None)
    }

    /// Shift+Tab: plan → ask → build → auto → plan, from the next call on.
    fn cycle_mode(&mut self) {
        if self.parts.mode_locked {
            return self.transcript.note(tr!(mode_locked), Tone::Fault);
        }
        let Some(gate) = self.parts.tools.gate() else {
            return;
        };
        let next = session::next_mode(gate.mode());
        gate.set_mode(next);
        // Another mode offers other tools: the kept head is no longer the next turn's.
        self.forget_warm();
        let mut what = match next {
            Mode::Plan => tr!(mode_plan).to_owned(),
            Mode::Default => tr!(mode_ask).to_owned(),
            Mode::AcceptEdits => tr!(mode_build).to_owned(),
            // Auto leans on the sandbox; where there is none, the owner hears it before Glut does anything.
            Mode::Auto if session::sandboxed(&self.parts) => tr!(mode_auto).to_owned(),
            Mode::Auto => tr!(mode_auto_unsandboxed).to_owned(),
            Mode::DontAsk => tr!(mode_dont_ask).to_owned(),
        };
        if self.running.is_some() {
            what.push_str(&format!(" ({})", tr!(mode_next_message)));
        }
        let tone = if next == Mode::Auto && !session::sandboxed(&self.parts) {
            Tone::Fault
        } else {
            Tone::Quiet
        };
        self.say_switch(Switch::Mode, what, tone);
    }

    /// Where a switch went, said: one gone round again and again leaves one line, where it stands — not a wall of
    /// them.
    fn say_switch(&mut self, switch: Switch, what: impl Into<String>, tone: Tone) {
        if self.switch_note == Some((switch, self.transcript.blocks.len()))
            && let Some(last) = self.transcript.blocks.last()
            && matches!(last.kind, crate::transcript::Kind::Note { .. })
        {
            self.transcript.blocks.pop();
        }
        self.transcript.note(what, tone);
        self.switch_note = Some((switch, self.transcript.blocks.len()));
    }

    /// One of the session's own commands (`/model`, `/context` …).
    pub(crate) fn command(&mut self, line: &str) {
        let (name, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        // A new or another conversation is no turn to go on with (T73b).
        if matches!(name, "clear" | "resume" | "handoff") {
            self.go_on = false;
        }
        match name {
            // The help box (the owner's Mac test of T60): the list, or a command's page at once.
            "help" | "?" if rest.is_empty() => self.help = Some(crate::helpbox::HelpBox::default()),
            "help" | "?" => match crate::helpbox::HelpBox::at(rest) {
                Some(help) => self.help = Some(help),
                None => self.transcript.note(
                    tr!(help_unknown, name = crate::transcript::clean(rest)),
                    Tone::Quiet,
                ),
            },
            "mcp" => self.mcp_command(rest),
            "quit" | "exit" | "q" => self.quit = true,
            "clear" if self.asks_to_stop_beside(&Pick::Command(name.to_owned())) => {}
            "clear" => self.clear(),
            // The models of the provider in use only: another provider is chosen with /provider first.
            "model" if rest.is_empty() => {
                let provider = self.engine.provider.clone();
                self.picker = Some(self.models_picker(Some(&provider), false));
            }
            "model" => {
                let in_use = &self.engine.provider;
                let (provider, model) = glut_app::models::named(&self.parts.home, in_use, rest);
                // A part of a name is none: those that hold it, to pick from.
                if !glut_app::models::fitting(&self.parts.home, &provider, &model, 1).is_empty() {
                    let mut picker = self.models_picker(Some(&provider), false);
                    (picker.query, picker.selected) = (model, 0);
                    self.picker = Some(picker);
                    return;
                }
                let other = (provider != *in_use).then_some(provider);
                self.switch(other, Some(model), Some(self.engine.endpoint.effort));
            }
            "provider" if rest == "key" || rest.starts_with("key ") => {
                self.provider_key(rest.strip_prefix("key").unwrap_or_default().trim())
            }
            "provider" if rest.is_empty() => self.picker = Some(self.provider_picker()),
            "login" => self.login_command(rest),
            "provider" => self.switch(
                Some(rest.to_owned()),
                None,
                Some(self.engine.endpoint.effort),
            ),
            "effort" if rest.is_empty() => {
                self.picker = Some(effort_picker(self.engine.endpoint.effort))
            }
            "effort" => match rest {
                "default" => self.switch_effort(None),
                level => match Effort::parse_or_explain(level) {
                    Ok(effort) => self.switch_effort(Some(effort)),
                    Err(reason) => self.transcript.note(reason, Tone::Fault),
                },
            },
            "context" => self.context(rest),
            "route" => self.route_command(rest),
            "compact" if self.refused_spend() => {}
            "compact" => {
                // One summary at a time: what typing began goes (T63).
                self.forget_prepared();
                self.busy = Some(Busy::Compacting);
                self.transcript.note(tr!(compacting), Tone::Quiet);
                self.lend(None);
                session::compact(
                    self.engine.clone(),
                    std::mem::take(&mut self.conversation),
                    self.reports.clone(),
                );
            }
            "editor" if rest.is_empty() => {
                self.picker = Some(editor_picker(Prefs::load(&self.parts.home).editor()))
            }
            "init" => self.init(rest),
            "memory" => self.memory(rest),
            "todo" => self.todo(rest),
            "skill" => self.skill(rest),
            "handoff" => match rest {
                // A paid call: written only when asked by name.
                "" => self.transcript.note(tr!(handoff_usage), Tone::Quiet),
                "write" if self.refused_spend() => {}
                "write" => {
                    self.busy = Some(Busy::HandingOff);
                    self.transcript.note(tr!(handoff_writing), Tone::Quiet);
                    self.lend(None);
                    session::write_handoff(
                        Arc::clone(&self.parts),
                        self.engine.clone(),
                        std::mem::take(&mut self.conversation),
                        self.reports.clone(),
                    );
                }
                "read" => match session::read_handoff(&self.parts) {
                    Ok((message, text, moved)) => {
                        self.conversation.push(message);
                        self.keep();
                        self.transcript.note(
                            format!(
                                "{}\n{}",
                                tr!(handoff_read, path = session::shown_folder(&moved)),
                                text.trim()
                            ),
                            Tone::Fine,
                        );
                    }
                    Err(reason) => self.transcript.note(reason, Tone::Fault),
                },
                other => self
                    .transcript
                    .note(tr!(handoff_unknown, word = other), Tone::Fault),
            },
            "editor" => self.set_editor(rest),
            "resume" => self.picker = Some(self.session_picker()),
            // T55: `/resume`'s list with the text typed into it, found in the conversations too.
            "search" => {
                let mut picker = self.session_picker();
                picker.set_query(rest.trim());
                self.picker = Some(picker);
            }
            // T44: the host picks the folder where it keeps Glut in its own pane.
            "projects" if !self.parts.projects => self.tell(tr!(projects_hosted)),
            "projects" if rest.trim().is_empty() => self.picker = Some(self.projects_picker()),
            "projects" => {
                match crate::projects::folder_of(rest, &self.parts.home, &self.parts.config.cwd) {
                    Ok(folder) => self.switch_project(folder),
                    Err(reason) => self.tell(reason),
                }
            }
            "panel" => self.show_tab(Tab::Plan),
            "gate" => self.picker = Some(self.gate_picker()),
            "meter" => self.show_tab(Tab::Meter),
            "agents" if rest == "stop" => self.stop_beside(),
            "agents" => self.agents_picker(),
            "plan" => match &self.plan {
                Some(_) => self.plan_view = Some(crate::plan::Dialog::reading()),
                None => self.transcript.note(tr!(no_plan_yet), Tone::Quiet),
            },
            "diff" | "review" => self.open_review(match rest {
                "session" => crate::review::Scope::Session,
                _ => crate::review::Scope::Turn,
            }),
            "scrollback" => self.scrollback_request = true,
            "vim" => match rest {
                "on" => self.set_vi(true),
                "off" => self.set_vi(false),
                word => self.choose_setting(name, word),
            },
            "footer" => match rest {
                "powerline" => self.set_footer(crate::footer::Separators::Powerline),
                "plain" => self.set_footer(crate::footer::Separators::Plain),
                word => self.choose_setting(name, word),
            },
            "arena" => self.arena_command(rest),
            "team" => {
                let asked = crate::panes::TeamAsk::Typed(glut_app::squad::Asks::read(rest));
                self.pane_request = Some(crate::panes::Request::Team(asked));
            }
            "split" => match crate::panes::parse_split(rest) {
                Ok(request) => self.pane_request = Some(request),
                Err(reason) => self.transcript.note(reason, Tone::Fault),
            },
            "close" if rest.is_empty() => {
                self.pane_request = Some(crate::panes::Request::CloseAsked);
            }
            "close" => self.pane_request = Some(crate::panes::Request::End(rest.to_owned())),
            "loop" => self.loop_command(rest),
            "goal" => {
                self.owner_spoke = true;
                self.pane_request = Some(crate::panes::Request::Goal(rest.to_owned()));
            }
            "schedule" => self.schedule_command(rest),
            "plugins" => {
                let source = match rest.split_once(char::is_whitespace) {
                    Some(("add", source)) => Some(source.trim()),
                    None if rest.is_empty() => None,
                    _ => return self.tell(tr!(plugins_usage)),
                };
                self.plugin_shelf.retry();
                self.open_tab(Tab::Plugins);
                if let Some(source) = source {
                    let home = self.parts.home.clone();
                    self.plugin_shelf.add(source, &home, &self.reports);
                }
            }
            "bg" => match crate::panes::parse_background(rest, &self.parts.config.agents) {
                Ok(request) => self.pane_request = Some(request),
                Err(reason) => self.transcript.note(reason, Tone::Fault),
            },
            "show" if rest.is_empty() => self.tell(tr!(show_usage)),
            "show" => self.pane_request = Some(crate::panes::Request::Show(rest.to_owned())),
            "hide" => self.pane_request = Some(crate::panes::Request::Hide),
            "swap" if rest.is_empty() => {
                self.pane_request = Some(crate::panes::Request::Swap(None))
            }
            "swap" => self.pane_request = Some(crate::panes::Request::Swap(Some(rest.to_owned()))),
            "peek" if rest.is_empty() => {
                self.pane_request = Some(crate::panes::Request::Peek(None))
            }
            "peek" => self.pane_request = Some(crate::panes::Request::Peek(Some(rest.to_owned()))),
            "cache" if rest == "compact on" || rest == "compact off" => {
                let on = rest == "compact on";
                match crate::warm::set_compacts(&self.parts.home, on) {
                    Ok(said) => self.tell(said),
                    Err(reason) => self.transcript.note(reason, Tone::Fault),
                }
            }
            "cache" => match crate::warm::CacheMode::parse(rest) {
                Some(mode) => self.set_cache(mode),
                None => self.choose_setting(name, rest),
            },
            "rule" => self.rule_command(rest),
            "role" if rest.is_empty() => self.picker = Some(self.roles_picker()),
            "role" => match rest {
                "none" | "all-rounder" => self.play(None),
                name => self.play(Some(name)),
            },
            "btw" => self.btw_command(rest),
            // T83: the other Glut windows of the machine, and this one's name among them.
            "sessions" => match rest {
                "" => self.pane_request = Some(crate::panes::Request::Sessions(None)),
                "on" => self.pane_request = Some(crate::panes::Request::Sessions(Some(true))),
                "off" => self.pane_request = Some(crate::panes::Request::Sessions(Some(false))),
                _ => self.say(tr!(sessions_usage)),
            },
            "name" => self.pane_request = Some(crate::panes::Request::Name(rest.to_owned())),
            "send" => match crate::team::parse_send(rest) {
                Some(send) => self.pane_request = Some(crate::panes::Request::Send(send)),
                None => self.transcript.note(tr!(send_usage), Tone::Fault),
            },
            "steps" => self.read_steps(),
            "rewind" => self.open_rewind(),
            "motion" => match crate::motion::Motion::parse(rest) {
                Some(motion) => self.set_motion(motion),
                None => self.choose_setting(name, rest),
            },
            "notify" => self.notify_command(rest),
            "secrets" => self.secrets_command(rest),
            "classifier" => self.classifier_command(rest),
            "ide" => self.ide_command(rest),
            "folder" => self.folder_command(rest),
            "export" => self.export_command(rest),
            "copy" => self.copy_command(rest),
            "links" => match crate::links::Links::parse(rest) {
                Some(links) => {
                    crate::links::set(Some(links));
                    crate::motion::relook();
                    match prefs::set_links(&self.parts.home, links) {
                        Ok(()) if links == crate::links::Links::Clickable => {
                            self.say(tr!(links_clickable))
                        }
                        Ok(()) => self.say(tr!(links_plain)),
                        Err(reason) => self.transcript.note(reason, Tone::Fault),
                    }
                }
                None => self.choose_setting(name, rest),
            },
            "images" => match crate::pictures::Drawing::parse(rest) {
                Some(drawing) => {
                    crate::pictures::set_drawing(Some(drawing));
                    crate::motion::relook();
                    match prefs::set_images(&self.parts.home, drawing) {
                        Ok(()) => self.say(tr!(images_set, images = drawing.label())),
                        Err(reason) => self.transcript.note(reason, Tone::Fault),
                    }
                }
                None => self.choose_setting(name, rest),
            },
            "maxsteps" => match crate::said::maxsteps(&self.parts, rest) {
                Ok(said) if rest.is_empty() => self.tell(said),
                Ok(said) => self.say(said),
                Err(reason) => self.transcript.note(reason, Tone::Fault),
            },
            "budget" => self.budget_command(rest),
            "spending" => match crate::spending::command(&self.parts.home, rest) {
                Ok(said) => self.tell(said),
                Err(reason) => self.transcript.note(reason, Tone::Fault),
            },
            "keychain" => self.keychain_command(rest),
            "sandbox" => match crate::said::sandbox(&self.parts, rest) {
                Ok(said) => self.tell(said),
                Err(reason) => self.transcript.note(reason, Tone::Fault),
            },
            "trust" => match crate::said::trust(&self.parts, rest) {
                Ok(said) => self.tell(said),
                Err(reason) => self.transcript.note(reason, Tone::Fault),
            },
            "clean" => self.clean_command(rest),
            "lsp" => {
                let said = crate::said::lsp(&self.parts, rest);
                self.word(said);
            }
            "update" => self.update_command(rest),
            "news" => self.tell(crate::version::news_text()),
            "nudge" if matches!(rest, "on" | "off") => {
                match crate::said::nudge(&self.parts, rest) {
                    Ok(said) => self.say(said),
                    Err(reason) => self.transcript.note(reason, Tone::Fault),
                }
            }
            "nudge" => self.choose_setting(name, rest),
            "suggest" if matches!(rest, "on" | "off") => {
                self.offer.clear();
                match crate::suggest::command(&self.parts.home, &self.engine, rest) {
                    Ok(said) => self.say(said),
                    Err(reason) => self.transcript.note(reason, Tone::Fault),
                }
            }
            "suggest" => self.choose_setting(name, rest),
            "reader" => match rest {
                "on" => self.set_reader(true),
                "off" => self.set_reader(false),
                word => self.choose_setting(name, word),
            },
            "theme" if rest.is_empty() => self.picker = Some(theme_picker()),
            "language" if rest.is_empty() => self.picker = Some(language_picker()),
            "language" => match glut::lang::Lang::parse(rest) {
                Some(lang) => self.set_language(lang),
                None => {
                    let known: Vec<&str> = glut::lang::Lang::ALL
                        .iter()
                        .map(|lang| lang.code())
                        .collect();
                    let said = tr!(
                        language_unknown,
                        name = crate::transcript::clean(rest),
                        known = known.join(" ")
                    );
                    self.transcript.note(said, Tone::Fault);
                }
            },
            "theme" => self.set_theme(rest),
            "thinking" => match rest {
                "off" => self.set_thinking(Thinking::Off),
                "folded" | "fold" => self.set_thinking(Thinking::Folded),
                "open" | "on" => self.set_thinking(Thinking::Open),
                word => self.choose_setting(name, word),
            },
            name if self.names_skill(name) => self.skill(line),
            other => {
                self.transcript
                    .note(tr!(no_command, name = other), Tone::Fault);
                // A slip of the finger costs no text: it stands in the input again.
                if self.input.is_empty() {
                    self.input.insert_text(&format!("/{line}"));
                }
            }
        }
    }

    /// The words setting `/name` takes to pick from, those in force marked; a `word` it does not know is said first.
    fn choose_setting(&mut self, name: &str, word: &str) {
        if !word.is_empty() && !(name == "notify" && word == "tiles") {
            let word = crate::transcript::clean(word);
            let known = crate::words::known(name);
            self.transcript.note(
                tr!(setting_unknown, name = name, word = word, known = known),
                Tone::Fault,
            );
            return;
        }
        let switch = |on: bool| if on { "on" } else { "off" };
        let mut aside = None;
        let now = match name {
            "vim" => switch(self.vi.is_some()),
            "thinking" => match self.transcript.thinking {
                Thinking::Off => "off",
                Thinking::Folded => "folded",
                Thinking::Open => "open",
            },
            "footer" => {
                aside = Some(match self.separators_from {
                    Some(Some(terminal)) => tr!(footer_guessed, terminal = terminal),
                    Some(None) => tr!(footer_guessed_unknown).to_owned(),
                    None => tr!(your_choice).to_owned(),
                });
                self.separators.label()
            }
            "cache" => self.cache_mode.label(),
            "motion" => {
                let motion = Prefs::load(&self.parts.home).motion.unwrap_or_default();
                if crate::motion::still() && motion == crate::motion::Motion::Full {
                    aside = Some(tr!(motion_held).to_owned());
                }
                motion.label()
            }
            "links" if crate::links::clickable() => "clickable",
            "links" => "plain",
            "images" => crate::pictures::drawing().label(),
            "nudge" => switch(crate::said::nudges(&self.parts)),
            "suggest" => switch(crate::suggest::on(&self.parts.home, &self.engine)),
            "reader" => switch(crate::motion::reader()),
            _ => crate::notify::word(crate::notify::choice().when),
        };
        let mut now = vec![(now.to_owned(), aside)];
        if name == "cache" {
            let compacts = switch(crate::warm::compacts(&self.parts.home));
            now.push((format!("compact {compacts}"), None));
        }
        if name == "notify" {
            let choice = crate::notify::choice();
            let way = crate::notify::Env::read().way(choice.when);
            now[0].1 = Some(way.label().to_owned());
            now.push(("after <s>".into(), Some(choice.after.to_string())));
            now.push((format!("tiles {}", switch(crate::tiles::on())), None));
        }
        self.picker = Some(crate::words::picker(name, &now));
    }

    /// Builds the engine of another provider or model in the background; the session goes on with the same
    /// conversation. `effort`: `None` the owner's, `Some(None)` the provider's own.
    fn switch(
        &mut self,
        provider: Option<String>,
        model: Option<String>,
        effort: Option<Option<Effort>>,
    ) {
        if self.parts.fixed_engine {
            return self.transcript.note(tr!(model_locked), Tone::Fault);
        }
        // Compacting, handing off or switching: the switch waits as any command does.
        if self.working() && !matches!(self.busy, Some(Busy::Turn)) {
            return self
                .transcript
                .note(tr!(command_waits, name = "model"), Tone::Quiet);
        }
        // A turn holds the engine (T73b): the switch is kept and made as it ends, a second one in its place.
        if self.working() {
            let shown = match (&model, &effort, &provider) {
                (Some(model), Some(Some(effort)), _) if *model == self.engine.model_name() => {
                    format!("{model} · {effort}")
                }
                (Some(model), _, _) => model.clone(),
                (None, _, Some(provider)) => provider.clone(),
                (None, _, None) => self.engine.model_name().to_owned(),
            };
            let shown = crate::transcript::clean(&shown);
            self.transcript
                .note(tr!(switch_after_turn, what = shown), Tone::Quiet);
            self.switch_after = Some(SwitchAfter {
                provider,
                model,
                effort,
                shown,
            });
            return;
        }
        self.busy = Some(Busy::Switching);
        let provider = provider.or_else(|| Some(self.engine.provider.clone()));
        session::switch(
            Arc::clone(&self.parts),
            provider,
            model,
            effort,
            self.reports.clone(),
        );
    }

    fn switch_effort(&mut self, effort: Option<Effort>) {
        let model = Some(self.engine.model_name().to_owned());
        self.switch(None, model, Some(effort));
    }

    /// `/context`: how full the window is; `/context <tokens>` sets it for this model and keeps it.
    fn context(&mut self, rest: &str) {
        let setting = !rest.is_empty();
        match crate::said::context(&self.parts, &mut self.engine, self.context_used, rest) {
            Ok(said) if setting => self.transcript.note(said, Tone::Fine),
            // The window and what the guides cost: a note each, as they always stood.
            Ok(said) => {
                for line in said.lines() {
                    self.transcript.note(line.to_owned(), Tone::Quiet);
                }
            }
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// `/init` (T35): a short guide for the folder. With only a `CLAUDE.md` the owner is asked once whether it moves
    /// into `AGENTS.md` — a no is kept, and the guide checked is then `CLAUDE.md` itself; `--migrate` asks again.
    fn init(&mut self, rest: &str) {
        match crate::said::init(&self.parts, rest) {
            Ok(crate::said::Init::AskClaude(claude)) => {
                self.init_claude = Some(claude);
                self.picker = Some(Picker::new(
                    tr!(init_claude_title),
                    vec![
                        Item::plain(
                            tr!(init_claude_yes),
                            tr!(init_claude_yes_detail),
                            Pick::Init(true),
                        ),
                        Item::plain(
                            tr!(init_claude_no),
                            tr!(init_claude_no_detail),
                            Pick::Init(false),
                        ),
                    ],
                    None,
                ));
            }
            Ok(crate::said::Init::Turn(prompt, guide)) => self.send_init(prompt, guide),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// `/memory` (T35): the facts the project's memory keeps, each with its description — read here, no model asked;
    /// `/memory open` hands the index to the owner's editor.
    fn memory(&mut self, rest: &str) {
        let Some(dir) = self.parts.memory.clone() else {
            return self.transcript.note(tr!(no_memory), Tone::Quiet);
        };
        match rest.trim() {
            "open" => {
                let index = dir.join(glut::tools::memory::INDEX_FILE);
                if index.is_file() {
                    self.open_request = Some(index);
                } else {
                    self.transcript
                        .note(tr!(memory_empty, folder = dir.display()), Tone::Quiet);
                }
            }
            "" => {
                let facts = crate::memory::facts(&dir);
                if facts.is_empty() {
                    return self
                        .transcript
                        .note(tr!(memory_empty, folder = dir.display()), Tone::Quiet);
                }
                let items = facts
                    .into_iter()
                    .map(|(name, about)| Item::plain(name.clone(), about, Pick::MemoryFact(name)))
                    .collect();
                self.picker = Some(Picker::new(
                    tr!(memory_title, folder = dir.display()),
                    items,
                    None,
                ));
            }
            _ => self.transcript.note(tr!(memory_usage), Tone::Fault),
        }
    }

    /// One fact of the memory, whole, in the stream.
    fn show_fact(&mut self, name: &str) {
        let Some(dir) = &self.parts.memory else {
            return;
        };
        match crate::memory::read(&dir.join(format!("{name}.md"))) {
            Some(text) => self
                .transcript
                .note(format!("{name}:\n{text}"), Tone::Quiet),
            None => self
                .transcript
                .note(tr!(cannot_read, name = name), Tone::Fault),
        }
    }

    /// `/todo` (T41): alone the To-dos tab with the keys; `open` the list in the owner's editor; `clean` drops the done
    /// items after a question; any other text is a new item at the list's end — at once, while Glut works too.
    fn todo(&mut self, rest: &str) {
        let cwd = self.parts.config.cwd.clone();
        self.project_todos.refresh(&cwd);
        let name = self.project_todos.name();
        match rest {
            // `/todo` alone shows the list, never hides it.
            "" => {
                self.project_todos.search_again();
                if !self.shows_tab(Tab::Todos) {
                    self.show_tab(Tab::Todos);
                }
                self.focus_tab();
            }
            "open" => self.open_todos(),
            "clean" => {
                let done = self.project_todos.done();
                if done == 0 {
                    return self
                        .transcript
                        .note(tr!(todos_nothing_done, name = name), Tone::Quiet);
                }
                self.picker = Some(Picker::new(
                    tr!(todos_drop_title, done = done, name = name),
                    vec![
                        Item::plain(
                            tr!(todos_drop_yes),
                            tr!(todos_drop_yes_detail),
                            Pick::TodoClean,
                        ),
                        Item::plain(tr!(todos_drop_no), "", Pick::Shown),
                    ],
                    None,
                ));
            }
            item => match self.project_todos.add(&cwd, item) {
                Ok(()) => self
                    .transcript
                    .note(tr!(todos_added, name = name, item = item), Tone::Quiet),
                Err(failure) => self.transcript.note(failure.message(&name), Tone::Fault),
            },
        }
    }

    /// `/skill` (T37c): alone the skills to pick from; with a name the skill runs — the model loads it with the `skill`
    /// tool, so a maker skill brings `glut_file` for the rest of the conversation — on what follows the name.
    /// Whether `/{name}` starts a skill: one of the session's, where no command of Glut's has the name.
    fn names_skill(&self, name: &str) -> bool {
        self.parts.skills.iter().any(|(known, _)| known == name)
            && !crate::commands::COMMANDS
                .iter()
                .any(|command| command.name == name)
    }

    fn skill(&mut self, rest: &str) {
        let (name, text) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        if name.is_empty() {
            if self.parts.skills.is_empty() {
                return self.transcript.note(tr!(no_skills), Tone::Quiet);
            }
            let items = self
                .parts
                .skills
                .iter()
                .map(|(name, about)| {
                    Item::plain(
                        name.clone(),
                        crate::transcript::clean(about),
                        Pick::Skill(name.clone()),
                    )
                })
                .collect();
            self.picker = Some(Picker::new(tr!(skills_title), items, None));
            return;
        }
        if !self.parts.skills.iter().any(|(known, _)| known == name) {
            let known: Vec<&str> = self
                .parts
                .skills
                .iter()
                .map(|(known, _)| known.as_str())
                .collect();
            return self.transcript.note(
                tr!(
                    no_skill,
                    name = name,
                    known = if known.is_empty() {
                        tr!(there_are_none).to_owned()
                    } else {
                        known.join(", ")
                    }
                ),
                Tone::Fault,
            );
        }
        self.send(crate::said::skill_prompt(name, text));
    }

    /// A `pick_model` whose list is no longer on the screen (another list, a dialog, a stop took its place) is
    /// answered with none, so the tool never waits for a pick nobody can make.
    fn settle_model_pick(&mut self) {
        let shown = self.picker.as_ref().is_some_and(|picker| picker.asks_model);
        if !shown && let Some(reply) = self.model_pick.take() {
            let _ = reply.send(None);
        }
    }

    /// The owner's yes to `/todo clean`.
    fn todo_clean(&mut self) {
        let cwd = self.parts.config.cwd.clone();
        let name = self.project_todos.name();
        match self.project_todos.clean(&cwd) {
            Ok(dropped) => self
                .transcript
                .note(tr!(todos_dropped, n = dropped, name = name), Tone::Quiet),
            Err(failure) => self.transcript.note(failure.message(&name), Tone::Fault),
        }
    }

    /// `/todo open` and the tab's **o**: the list to the owner's editor, which changes, deletes and sorts.
    fn open_todos(&mut self) {
        match self.project_todos.path() {
            Some(path) => self.open_request = Some(path.to_path_buf()),
            None => self.transcript.note(
                tr!(todos_no_file, name = self.project_todos.name()),
                Tone::Quiet,
            ),
        }
    }

    /// Ctrl+Y: the To-dos tab, read anew, with its list taking the keys; with them already, the panel goes.
    fn show_todos(&mut self) {
        self.project_todos.search_again();
        self.open_tab(Tab::Todos);
    }

    /// A key while the To-dos list has them: ↑↓ (j k) choose, Space or Enter ticks (or folds the done ones), a
    /// starts `/todo ` in the input, o opens the editor, Esc gives the keys back. Any other key gives them back too
    /// and is the input's — false: not taken here.
    fn on_todos_key(&mut self, key: KeyEvent) -> bool {
        if self.chord {
            return false;
        }
        let shown = self.panel_stands() && self.tab == Tab::Todos;
        if !shown {
            self.project_todos.keys = false;
            return false;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            // Ctrl+Y again hides the panel; another tab's key turns to it — the list no longer has the keys.
            if key.code != KeyCode::Char('y') {
                self.project_todos.keys = false;
            }
            return false;
        }
        // Alt and Shift keep their own meanings (Shift+Enter a new line): the input's.
        if !key.modifiers.is_empty() {
            self.project_todos.keys = false;
            return false;
        }
        // A held key ticks once: each tick is a write of the file.
        if key.kind == crossterm::event::KeyEventKind::Repeat
            && matches!(key.code, KeyCode::Char(' ') | KeyCode::Enter)
        {
            return true;
        }
        let cwd = self.parts.config.cwd.clone();
        self.project_todos.refresh(&cwd);
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.project_todos.choose(-1),
            KeyCode::Down | KeyCode::Char('j') => self.project_todos.choose(1),
            KeyCode::Char(' ') | KeyCode::Enter => {
                if let Err(failure) = self.project_todos.press(&cwd) {
                    let name = self.project_todos.name();
                    self.transcript.note(failure.message(&name), Tone::Fault);
                }
            }
            KeyCode::Char('a') => {
                self.project_todos.keys = false;
                if self.input.is_empty() {
                    self.input.insert_text("/todo ");
                    // In vi's Normal mode the item is to be typed: Insert mode, as `a` means there.
                    if let Some(vi) = &mut self.vi {
                        vi.starts();
                    }
                } else {
                    self.transcript.note(tr!(todo_input_full), Tone::Quiet);
                }
            }
            KeyCode::Char('o') => self.open_todos(),
            KeyCode::Esc => self.project_todos.keys = false,
            _ => {
                self.project_todos.keys = false;
                return false;
            }
        }
        true
    }

    /// A key while the Runs tab's list has them (T60b): ↑↓ (j k) choose, Enter opens a plan and then a run's
    /// session, r runs the plan now, p pauses or resumes it, d deletes it once y says yes, ⌫ goes back. Any other key
    /// gives the keys back and is the input's — false: not taken here.
    fn on_runs_key(&mut self, key: KeyEvent) -> bool {
        if self.chord {
            return false;
        }
        let shown = self.panel_stands() && self.tab == Tab::Runs;
        if !shown || !key.modifiers.is_empty() {
            self.runs.keys = false;
            return false;
        }
        // A held key acts once: each act starts a run or rewrites the plans.
        if key.kind == crossterm::event::KeyEventKind::Repeat
            && !matches!(
                key.code,
                KeyCode::Up | KeyCode::Down | KeyCode::Char('j' | 'k')
            )
        {
            return true;
        }
        self.runs.refresh(&self.parts.home);
        match self.runs.key(key.code) {
            None => {
                self.runs.keys = false;
                false
            }
            Some(None) => true,
            Some(Some(act)) => {
                self.runs_act(act);
                true
            }
        }
    }

    /// A key while the Plugins tab has them (plugins step 5): ↑↓ (j k) choose, ⏎ opens a plugin and then switches a
    /// right, updating by itself or a page's switch, presses its button, takes back an allowance or starts typing into
    /// a field; o switches the plugin on or off, u looks for its update, d removes it once y says yes, ⌫ goes back.
    /// While a field is typed into, every printable key is its. Any other key gives the keys back and is the input's.
    fn on_plugins_key(&mut self, key: KeyEvent) -> bool {
        if self.chord {
            return false;
        }
        let shown = self.panel_stands() && self.tab == Tab::Plugins;
        let typing = self.plugin_shelf.editing.is_some();
        let plain = key.modifiers.is_empty() || (typing && key.modifiers == KeyModifiers::SHIFT);
        if !shown || !plain {
            self.plugin_shelf.keys = false;
            self.plugin_shelf.editing = None;
            return false;
        }
        // A held key acts once, but for moving and typing: each act changes a plugin or calls it.
        if key.kind == crossterm::event::KeyEventKind::Repeat
            && !typing
            && !matches!(
                key.code,
                KeyCode::Up | KeyCode::Down | KeyCode::Char('j' | 'k')
            )
        {
            return true;
        }
        self.plugins_refresh();
        match self.plugin_shelf.key(key.code, &self.reports) {
            None => {
                self.plugin_shelf.keys = false;
                false
            }
            Some(None) => true,
            Some(Some((said, fault))) => {
                self.plugin_shelf.stale();
                self.plugin_said(said, fault);
                true
            }
        }
    }

    /// The Plugins tab's plugins read again where they are not fresh, opened the first time.
    pub fn plugins_refresh(&mut self) {
        let home = self.parts.home.clone();
        self.plugin_shelf.refresh(&home, &self.reports);
    }

    /// What the Plugins tab says in the stream.
    fn plugin_said(&mut self, said: String, fault: bool) {
        // One that draws may be new, gone or without its right now.
        crate::diagrams::plugins_changed();
        if fault {
            self.transcript.note(said, Tone::Fault);
        } else {
            self.say(said);
        }
    }

    /// What a key on the Runs tab asked for.
    fn runs_act(&mut self, act: crate::runs::Act) {
        use crate::runs::Act;
        let home = self.parts.home.clone();
        match act {
            Act::Open { session, folder } if folder == self.parts.config.cwd => {
                self.open_kept(&session, None)
            }
            // T55's way: a session of another project opens there, Glut starting anew in its folder.
            Act::Open { .. } if !self.parts.projects => self.tell(tr!(projects_hosted)),
            Act::Open { session, folder } => {
                self.pane_request = Some(crate::panes::Request::Switch(crate::panes::Switch {
                    folder,
                    session: Some(session),
                    find: None,
                }));
            }
            Act::Run(name) => match crate::scheduled::run_beside(&name) {
                Ok(()) => self.say(tr!(runs_started, name = name)),
                Err(reason) => self.transcript.note(reason, Tone::Fault),
            },
            Act::Stop(name) => {
                match crate::scheduled::stop(&home, &name) {
                    Ok(said) => self.say(said),
                    Err(reason) => self.transcript.note(reason, Tone::Fault),
                }
                self.runs.stale();
            }
            Act::Hold(name, paused) => {
                match crate::scheduled::hold(&home, &name, paused, crate::schedule::system()) {
                    Ok(said) => self.say(said),
                    Err(reason) => self.transcript.note(reason, Tone::Fault),
                }
                self.runs.stale();
            }
            Act::Delete(name) => {
                match crate::scheduled::remove(&home, &name, crate::schedule::system()) {
                    Ok(said) => self.say(said),
                    Err(reason) => self.transcript.note(reason, Tone::Fault),
                }
                self.runs.stale();
            }
        }
    }

    /// A run's tile clicked (T60b): the Runs tab at its plan, the list taking the keys.
    pub fn open_runs(&mut self, plan: &str) {
        if !self.shows_tab(Tab::Runs) {
            self.show_tab(Tab::Runs);
        }
        self.focus_tab();
        self.runs.stale();
        self.runs.refresh(&self.parts.home);
        self.runs.choose(plan);
    }

    /// `/schedule` (T60b): the Runs tab; `list` the plans in the stream; `add …` as `glut schedule add`, in this
    /// session's folder; `run|stop|pause|resume|remove <name>`.
    fn schedule_command(&mut self, rest: &str) {
        let home = self.parts.home.clone();
        let (word, name) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let name = name.trim();
        let agents = crate::schedule::system();
        let done = match (word, name) {
            ("", _) => return self.open_tab(Tab::Runs),
            ("list", "") => crate::scheduled::list(&home),
            ("add", _) => {
                let cwd = self.parts.config.cwd.clone();
                crate::scheduled::add_line(&home, name, &cwd, agents)
            }
            ("run", name) if !name.is_empty() => crate::schedule::Schedules::load(&home)
                .and_then(|schedules| {
                    schedules
                        .get(name)
                        .map(|_| ())
                        .ok_or_else(|| tr!(schedule_unknown, name = crate::transcript::clean(name)))
                })
                .and_then(|()| crate::scheduled::run_beside(name))
                .map(|()| tr!(runs_started, name = name)),
            ("stop", name) if !name.is_empty() => crate::scheduled::stop(&home, name),
            ("pause", name) if !name.is_empty() => {
                crate::scheduled::hold(&home, name, true, agents)
            }
            ("resume", name) if !name.is_empty() => {
                crate::scheduled::hold(&home, name, false, agents)
            }
            ("remove", name) if !name.is_empty() => crate::scheduled::remove(&home, name, agents),
            _ => Err(tr!(schedule_usage).to_owned()),
        };
        self.runs.stale();
        match done {
            Ok(said) => self.tell(said),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// What the editor said of a file it had open (`/memory open`).
    pub fn opened(&mut self, result: Result<(), String>) {
        if let Err(reason) = result {
            self.transcript.note(reason, Tone::Fault);
        }
    }

    /// The owner's answer to `/init`'s question about `CLAUDE.md`.
    fn init_with(&mut self, migrate: bool) {
        let Some(claude) = self.init_claude.take() else {
            return;
        };
        match crate::said::init_with(&self.parts, &claude, migrate) {
            Ok((prompt, guide)) => self.send_init(prompt, guide),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// An `/init` turn, with the guide whose size is kept once it is answered (T42).
    fn send_init(&mut self, prompt: String, guide: std::path::PathBuf) {
        if self.working() {
            return;
        }
        self.init_guide = Some(guide);
        self.send(prompt);
    }

    /// The size a guide has after the `/init` turn: until it grows beyond it, it is not pointed out again (T42).
    fn keep_guide_checked(&mut self, path: &std::path::Path) {
        let Some(bytes) = glut_app::guides::size(path) else {
            return;
        };
        let key = path.display().to_string();
        self.guide_checked.insert(key.clone(), bytes);
        if let Err(reason) = prefs::set_guide_checked(&self.parts.home, &key, bytes) {
            self.transcript.note(reason, Tone::Fault);
        }
    }

    /// What the Meter tab says of the guides grown too large, as they are now (T42).
    pub fn guide_warnings(&self) -> Vec<String> {
        glut_app::guides::warnings(&self.parts, &self.guide_checked)
    }

    /// Shows or hides the side panel, and keeps the choice.
    pub fn toggle_panel(&mut self) {
        let shown = !self.panel.unwrap_or(false);
        self.panel = Some(shown);
        if let Err(reason) = prefs::set_panel(&self.parts.home, shown) {
            self.transcript.note(reason, Tone::Fault);
        }
    }

    /// Ctrl+K (T38): the Keys tab, as Ctrl+B is the Plan tab's; where the window has no room for the panel, the same
    /// sheet over the stream.
    fn show_keys(&mut self) {
        if self.panel_fits {
            return self.open_tab(Tab::Keys);
        }
        self.keys_sheet = Some(0);
    }

    /// A key while the Keys sheet is over the stream: ↑↓ PgUp PgDn scroll, Esc, q (T71) or Ctrl+K close it, any
    /// other is nobody's — the sheet is only to read.
    fn on_sheet_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let page = self.overlay_rows.max(1);
        let Some(scroll) = &mut self.keys_sheet else {
            return;
        };
        match key.code {
            KeyCode::Esc => self.keys_sheet = None,
            KeyCode::Char('k') if ctrl => self.keys_sheet = None,
            KeyCode::Char('q') if !ctrl => self.keys_sheet = None,
            KeyCode::Up => *scroll = scroll.saturating_sub(1),
            KeyCode::Down => *scroll = scroll.saturating_add(1),
            KeyCode::PageUp => *scroll = scroll.saturating_sub(page),
            KeyCode::PageDown => *scroll = scroll.saturating_add(page),
            _ => {}
        }
    }

    /// The mouse at `column` is over the Plan, Gate or Meter tab of a panel drawn.
    fn over_scrolled_tab(&self, column: u16) -> bool {
        self.over_panel(column)
            && matches!(self.tab, Tab::Plan | Tab::Gate | Tab::Meter | Tab::Agents)
    }

    /// The mouse at `column` is over the Keys tab of a panel drawn.
    fn over_keys_tab(&self, column: u16) -> bool {
        self.over_panel(column) && self.tab == Tab::Keys
    }

    /// A tab's key (T71: ⌃B ⌃G ⌃N ⌃K ⌃Y, ⌃X A): the panel opens on the tab or turns to it, and the tab takes the
    /// keys; on it already, the panel goes — with the keys or without (a panel the plan opened goes at one key).
    fn open_tab(&mut self, tab: Tab) {
        let shown = self.shows_tab(tab);
        self.show_tab(tab);
        if !shown {
            self.focus_tab();
        }
    }

    /// The shown tab takes the keys: its list where it has one, its scrolling else (T71).
    fn focus_tab(&mut self) {
        self.search = None;
        self.reading = None;
        self.panel_focus = true;
        self.key_the_tab();
    }

    /// A turn of any session ended, and the owner looks at this one: what the month cost is read anew where it stands,
    /// and said where it came near their sum — between turns, never amid an answer.
    pub fn hears_of_month(&mut self, month: &mut crate::spending::Watch) {
        if self.shows_tab(Tab::Meter) {
            self.meter.read_month(&self.parts.home);
        }
        if !self.working()
            && let Some(news) = month.news(&self.parts.home)
        {
            self.transcript.note(news, Tone::Heed);
        }
    }

    /// The panel opens on `tab` or turns to it; on it already, the panel goes. The keys stay where they are — but where
    /// it has room only over the stream, it takes them, and stands for as long as it has them.
    pub fn show_tab(&mut self, tab: Tab) {
        if self.shows_tab(tab) {
            // The panel goes, and the keys it had with it.
            self.leave_panel();
            if self.panel_fits {
                self.toggle_panel();
            }
            return;
        }
        self.tab = tab;
        self.panel_scroll = 0;
        self.agents_rolled = false;
        // What lean spared on every run is read once per opening, not at every frame.
        if tab == Tab::Meter {
            self.meter.read_month(&self.parts.home);
            if let Some(path) = &self.parts.config.savings {
                self.meter.read_lean_all(path);
            }
        }
        if !self.panel_fits {
            self.focus_tab();
        } else if self.panel != Some(true) {
            self.toggle_panel();
        }
    }

    /// The window and the turn's standing, for the Meter tab and the header.
    pub fn meter_window(&self) -> crate::meter::Window {
        crate::meter::Window::of(
            &self.parts.config,
            &self.engine,
            &self.meter,
            self.context_used,
            (self.usage, self.cost),
        )
    }

    /// `/gate`: what an "always" answer allowed this session, each to take back, then the settings' rules in force.
    fn gate_picker(&self) -> Picker {
        let Some(gate) = self.parts.tools.gate() else {
            return Picker::new(tr!(no_gate), Vec::new(), None);
        };
        let (granted, settings) = crate::said::gate_rules(gate);
        let mut items: Vec<Item> = granted
            .iter()
            .map(|rules| {
                // The rules, not the ask's label: reading and editing one path share a label.
                Item::plain(
                    format!("allow {}", crate::transcript::clean(&rules.join(", "))),
                    tr!(gate_always_detail),
                    Pick::TakeBack(rules.clone()),
                )
            })
            .collect();
        items.extend(settings.into_iter().map(|(verdict, text)| {
            Item::plain(
                format!("{verdict} {}", crate::transcript::clean(&text)),
                tr!(gate_from_settings),
                Pick::Shown,
            )
        }));
        let title = tr!(
            gate_title,
            mode = session::mode_label(gate.mode()),
            always = if granted.is_empty() {
                tr!(gate_no_always).to_owned()
            } else {
                tr!(gate_always_given, n = granted.len())
            }
        );
        Picker::new(title, items, None)
    }

    /// Takes back what an "always" answer allowed: the next such call is asked again.
    fn take_back_always(&mut self, rules: &[String]) {
        let taken = self
            .parts
            .tools
            .gate()
            .is_some_and(|gate| gate.take_back(rules));
        let clean = crate::transcript::clean(&rules.join(", "));
        if taken {
            self.transcript
                .note(tr!(taken_back, rule = clean), Tone::Quiet);
        } else {
            self.transcript
                .note(tr!(not_always, rule = clean), Tone::Fault);
        }
    }

    /// The editor's text is back (or why not): it becomes the input.
    pub fn edited(&mut self, result: Result<glut_app::editing::Back, String>) {
        match result {
            Ok(back) => {
                if let Some(text) = back.text {
                    self.input.clear();
                    self.input.insert_text(&text);
                }
                if let Some(note) = back.note {
                    self.transcript.note(note, Tone::Heed);
                }
            }
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// Shows the thinking as `thinking` says and keeps the choice.
    fn set_thinking(&mut self, thinking: Thinking) {
        self.transcript.show_thinking(thinking);
        let said = match thinking {
            Thinking::Off => tr!(thinking_hidden),
            Thinking::Folded => tr!(thinking_folded),
            Thinking::Open => tr!(thinking_open),
        };
        match prefs::set_thinking(&self.parts.home, thinking) {
            Ok(()) => self.say_switch(Switch::Thinking, said, Tone::Quiet),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// The owner's messages of this session, newest first, to go back to before one (Esc Esc).
    fn rewind_picker(&self) -> Picker {
        let kept = rewind::kept_runs(&self.parts);
        let items: Vec<Item> = self
            .session
            .marks
            .iter()
            .enumerate()
            .rev()
            .filter_map(|(at, mark)| {
                let reach = rewind::reach(&self.session.marks, &kept, at);
                let detail = match (reach.talk, reach.files.is_some()) {
                    (true, true) => tr!(rewind_files_changed),
                    (true, false) if reach.lost => tr!(rewind_files_lost),
                    (true, false) => tr!(rewind_no_file_changed),
                    (false, true) => tr!(rewind_compacted_files),
                    // Nothing leads back there.
                    (false, false) => return None,
                };
                Some(Item::plain(
                    crate::transcript::clean(&mark.prompt),
                    detail,
                    Pick::RewindTo(at),
                ))
            })
            .collect();
        let title = if items.is_empty() {
            tr!(rewind_none)
        } else {
            tr!(rewind_title)
        };
        Picker::new(title, items, None)
    }

    /// How far to go back to before mark `mark`: the conversation (while it is still as the message left it — a
    /// compaction rewrote what came before), the files (where a run's snapshot of them is still kept), both, or a
    /// fork from there.
    fn rewind_how(&self, mark: usize) -> Picker {
        let mut items = Vec::new();
        let kept = rewind::kept_runs(&self.parts);
        let reach = rewind::reach(&self.session.marks, &kept, mark);
        let (talk, files) = (reach.talk, reach.files.is_some());
        let choice = |label: &str, detail: &str, conversation, files| {
            Item::plain(
                label,
                detail,
                Pick::Rewind {
                    mark,
                    conversation,
                    files,
                },
            )
        };
        if files && talk {
            items.push(choice(
                tr!(rewind_both),
                tr!(rewind_both_detail),
                true,
                true,
            ));
        }
        if talk {
            items.push(choice(
                tr!(rewind_talk),
                tr!(rewind_talk_detail),
                true,
                false,
            ));
        }
        if files {
            items.push(choice(
                tr!(rewind_files),
                tr!(rewind_files_detail),
                false,
                true,
            ));
        }
        if talk {
            items.push(Item::plain(
                tr!(rewind_fork),
                tr!(rewind_fork_detail),
                Pick::Fork(mark),
            ));
        }
        let title = if talk {
            tr!(rewind_how)
        } else {
            tr!(rewind_how_files)
        };
        Picker::new(title, items, None)
    }

    /// The files are back: what follows of it, where the session is still theirs.
    fn files_came_back(&mut self) {
        let Some((_, after)) = self
            .after_files
            .take()
            .filter(|(session, _)| *session == self.session.id)
        else {
            return;
        };
        if after.branch {
            self.session.branch_files = None;
        }
        self.pending.extend(after.told);
        self.keep();
    }

    /// Puts the files back to before `step` of `run` (its start for `None`), the folder as it was just now kept aside
    /// first in a run of its own — named `kept_as` where a rewind's branch named it already; the outcome comes back as
    /// a report.
    fn restore_files(
        &mut self,
        run: String,
        step: Option<u32>,
        kept_as: Option<String>,
        after: rewind::After,
    ) {
        let Some(root) = self.parts.config.snapshots.clone() else {
            return;
        };
        self.after_files = Some((self.session.id.clone(), after));
        let cwd = self.parts.config.cwd.clone();
        let reports = self.reports.clone();
        tokio::task::spawn_blocking(move || {
            let restored = rewind::restore(&root, &cwd, &run, step, kept_as.as_deref());
            let _ = reports.send(Report::Restored(restored));
        });
    }

    /// Keeps the folder (and those beside it) as it is now under `run`, the name a rewind's branch gave it, the files
    /// staying as they are: a rewind of the conversation alone.
    fn keep_files_as(&self, run: String) {
        let Some(root) = self.parts.config.snapshots.clone() else {
            return;
        };
        let cwd = self.parts.config.cwd.clone();
        let beside = rewind::beside(&self.parts);
        tokio::task::spawn_blocking(move || {
            // A folder that cannot be kept leaves a branch without files: opening it then asks nothing.
            let _ = glut::snapshot::keep_as(&root, &cwd, &beside, &run);
        });
    }

    /// `/rewind`: the list ⎋⎋ opens.
    fn open_rewind(&mut self) {
        if self.working() {
            return self.transcript.note(tr!(rewind_waits), Tone::Quiet);
        }
        self.picker = Some(self.rewind_picker());
    }

    /// The conversation as it is, before a rewind cuts it: a session of its own under this one (G1), so nothing a
    /// rewind cuts is lost. Its files' run is named here, before it is taken, so the branch is written once and never
    /// again from another thread: the undo's own run where the files go back (`files`), else a branch run `glut undo`
    /// passes over. `None` where sessions are not kept or nothing would be cut; else the branch's run (`None` without
    /// snapshots). `Err`: it could not be kept, and nothing may be cut.
    fn keep_branch(&self, at: usize, files: bool) -> Result<Option<Option<String>>, String> {
        if !self.parts.keep_sessions || at >= self.conversation.len() {
            return Ok(None);
        }
        let snapshots = self.parts.config.snapshots.is_some();
        let mut branch = rewind::branch(
            self.new_session(),
            &self.session,
            &self.conversation,
            &self.todos,
            files,
            snapshots,
        );
        branch.save(&self.parts.home)?;
        Ok(Some(branch.branch_files))
    }

    /// Asks, as a branch a rewind cut off opens, whether its files come back as the branch left them — "no" first:
    /// the question comes with the session, not from a key of the owner's.
    fn ask_branch_files(&mut self) {
        let Some(run) = self.session.branch_files.clone() else {
            return;
        };
        if self.parts.config.snapshots.is_none() || self.parts.config.cwd.real().is_err() {
            return;
        }
        if !rewind::branch_kept(&self.parts, &run) {
            // Cleaned away since (`glut clean`), or never taken: nothing left to ask about.
            self.session.branch_files = None;
            self.save_session();
            return;
        }
        self.picker = Some(Picker::new(
            tr!(branch_files_title),
            vec![
                Item::plain(
                    tr!(branch_files_no),
                    tr!(branch_files_no_detail),
                    Pick::BranchFiles(None),
                ),
                Item::plain(
                    tr!(branch_files_yes),
                    tr!(branch_files_yes_detail),
                    Pick::BranchFiles(Some(run)),
                ),
            ],
            None,
        ));
    }

    /// The owner's answer to [`App::ask_branch_files`]: final either way — but a yes while Glut works is asked again
    /// next time rather than lost.
    fn branch_files(&mut self, run: Option<String>) {
        if run.is_some() && self.working() {
            return self.transcript.note(tr!(rewind_waits), Tone::Quiet);
        }
        let Some(run) = run else {
            self.session.branch_files = None;
            return self.save_session();
        };
        let after = rewind::After {
            told: Some(rewind::branch_back()),
            branch: true,
        };
        self.restore_files(run, None, None, after);
    }

    /// Writes the session as it stands, nothing of the screen's taken into it (unlike [`App::keep`]).
    fn save_session(&mut self) {
        if !self.parts.keep_sessions {
            return;
        }
        if let Err(reason) = self.session.save(&self.parts.home) {
            self.transcript
                .note(tr!(session_unkept, reason = reason), Tone::Fault);
        }
    }

    /// Goes back to before mark `mark`: the conversation cut there (its message back in the input to edit), the files
    /// put back from the snapshot — or one of the two.
    fn rewind(&mut self, mark: usize, conversation: bool, files: bool) {
        if self.working() {
            return self.transcript.note(tr!(rewind_waits), Tone::Quiet);
        }
        let Some(target) = self.session.marks.get(mark).cloned() else {
            return;
        };
        let at = target.at.filter(|at| *at <= self.conversation.len());
        if conversation && at.is_none() {
            return self.transcript.note(tr!(rewind_compacted), Tone::Fault);
        }
        // What the rewind cuts off stays, as a session of its own with its files (G1).
        let branch = at
            .filter(|_| conversation)
            .map_or(Ok(None), |at| self.keep_branch(at, files));
        let branch = match branch {
            Ok(branch) => branch,
            Err(reason) => {
                return self
                    .transcript
                    .note(tr!(session_unkept, reason = reason), Tone::Fault);
            }
        };
        if files {
            let kept = rewind::kept_runs(&self.parts);
            match rewind::reach(&self.session.marks, &kept, mark).files {
                Some(run) => {
                    // A conversation that stays is told: the model must not trust what it read of the files before.
                    let told = (!conversation).then(|| rewind::files_back(&target.prompt));
                    let after = rewind::After {
                        told,
                        branch: false,
                    };
                    self.restore_files(run, None, branch.clone().flatten(), after);
                }
                None => self.transcript.note(tr!(no_snapshot), Tone::Quiet),
            }
        }
        let Some(at) = at.filter(|_| conversation) else {
            return self.pauses_goal();
        };
        self.forget_prepared();
        self.forget_warm();
        (self.side, self.last_side) = (None, None);
        let kept = &self.conversation[..at];
        self.beside = self.beside.take().map(|beside| beside.rewound(kept));
        // A call cut off may have had the id of one that stays: what its subagent said would stand for the other's.
        if let Some(talks) = &self.parts.config.talks {
            talks.forget();
        }
        let (message, images) = rewind::written_at(&self.conversation, at);
        self.conversation.truncate(at);
        // What the turn stopped at is gone with it.
        self.go_on = false;
        self.session.marks.truncate(mark);
        self.session.conversation.clone_from(&self.conversation);
        self.transcript = Transcript {
            thinking: self.transcript.thinking,
            ..Transcript::default()
        };
        self.transcript.replay(&self.session);
        self.selection = None;
        self.search = None;
        // What waits is the owner's and goes only by their word: it stays.
        self.mail.forget();
        self.clear_todos();
        self.forget_views();
        self.last_turn = None;
        self.context_used = 0;
        self.scroll = 0;
        self.pauses_goal();
        self.keep();
        if self.input.is_empty() {
            self.input.insert_text(&message);
            self.input.adopt(images);
        } else {
            self.transcript.note(tr!(rewind_input_full), Tone::Quiet);
        }
        self.transcript.note(tr!(rewound), Tone::Fine);
        if let Some(run) = branch {
            if let Some(run) = run.filter(|_| !files) {
                self.keep_files_as(run);
            }
            self.transcript.note(tr!(rewound_branch), Tone::Quiet);
        }
    }

    /// A new session from before mark `mark` — this one kept as it is, the new one its fork (T14) — with that message
    /// back in the input.
    fn fork(&mut self, mark: usize) {
        if self.working() {
            return self.transcript.note(tr!(fork_waits), Tone::Quiet);
        }
        let new = self.new_session();
        let Some(fork) = rewind::fork(new, &self.session, &self.conversation, mark) else {
            return self.transcript.note(tr!(fork_compacted), Tone::Fault);
        };
        self.keep();
        let at = fork.conversation.len();
        let (message, images) = rewind::written_at(&self.conversation, at);
        self.open(fork);
        self.keep();
        if self.input.is_empty() {
            self.input.insert_text(&message);
            self.input.adopt(images);
        }
        self.transcript.note(tr!(forked), Tone::Fine);
    }

    /// Reads the steps of this session's runs off the screen's thread (`/steps`, T13): the picker opens when they come.
    fn read_steps(&mut self) {
        let Some((root, cwd, marks)) = crate::said::steps_source(&self.parts, &self.session.marks)
        else {
            self.picker = Some(steps_picker(None));
            return;
        };
        let reports = self.reports.clone();
        tokio::task::spawn_blocking(move || {
            let _ = reports.send(Report::Steps(Some(crate::said::steps(&root, &cwd, &marks))));
        });
    }

    /// Opens the review (T17) of what changed since before the latest turn that changed files, or before the
    /// session's first; the diff comes back as a report.
    pub fn open_review(&mut self, scope: crate::review::Scope) {
        let Some(root) = self.parts.config.snapshots.clone() else {
            return self.transcript.note(tr!(review_no_snapshots), Tone::Quiet);
        };
        let Some((run, prompt)) = crate::said::review_run(&self.parts, &self.session.marks, scope)
        else {
            return self.transcript.note(tr!(review_no_change), Tone::Quiet);
        };
        let cwd = self.parts.config.cwd.clone();
        let reports = self.reports.clone();
        tokio::task::spawn_blocking(move || {
            let change = glut::snapshot::diff_to_now(&root, &cwd, &run, None);
            let _ = reports.send(Report::Review(scope, prompt, change));
        });
    }

    /// Does what a key in the review asked for.
    fn review_do(&mut self, action: crate::review::Action) {
        use crate::review::Action;
        match action {
            Action::None => {}
            Action::Close => self.review.open = false,
            Action::Load(scope) => self.open_review(scope),
            Action::Reject {
                path,
                hunk,
                fate,
                why,
            } => {
                if self.working() {
                    return self.transcript.note(tr!(hunk_waits), Tone::Quiet);
                }
                let hunks = [hunk];
                // A file the change made goes whole, and may be the owner's own: it is kept first.
                if fate == crate::review::Fate::Created
                    && let Some(root) = self.parts.config.snapshots.as_ref()
                {
                    match glut_app::review::keep_before(root, &self.parts.config.cwd) {
                        Ok(run) => self
                            .transcript
                            .note(tr!(file_kept_as, run = run), Tone::Quiet),
                        Err(reason) => return self.say(&reason),
                    }
                }
                match glut_app::review::put_back_in(&self.parts.config.cwd, &path, &hunks, fate) {
                    Ok(before) => {
                        let told = self.tell_reviewed(true, &path, &hunks, &why);
                        self.review.undo.push((before, told));
                        self.say(tr!(hunk_put_back));
                        let scope = self.review.scope.unwrap_or(crate::review::Scope::Turn);
                        self.open_review(scope);
                    }
                    Err(reason) => self.say(&reason),
                }
            }
            Action::Undo => self.undo_reject(),
            Action::Comment { path, hunk, text } => {
                self.review.commented(&path, &hunk);
                self.tell_reviewed(false, &path, &[hunk], &text);
                self.say(tr!(comment_sent));
            }
        }
    }

    /// The hunk put back last goes into its file again, where nobody changed that since; the model hears nothing of
    /// either, or of both where it read the first already.
    fn undo_reject(&mut self) {
        if self.working() {
            return self.transcript.note(tr!(hunk_waits), Tone::Quiet);
        }
        let Some((before, told)) = self.review.undo.pop() else {
            return self.say(tr!(hunk_nothing_undone));
        };
        if let Err(reason) = before.back(&self.parts.config.cwd) {
            self.say(&reason);
            // Somebody's work since stays; anything else may go another time.
            if reason != tr!(review_changed_since) {
                self.review.undo.push((before, told));
            }
            return;
        }
        let same = |message: &Message| message.content.as_deref() == Some(told.as_str());
        match self.pending.iter().rposition(same) {
            Some(at) => drop(self.pending.remove(at)),
            None => self.pending.push(glut_app::rewind::taken_back(&told)),
        }
        self.keep();
        self.review.next = Some(before.path().to_owned());
        self.say(tr!(hunk_undone));
        self.open_review(self.review.scope.unwrap_or(crate::review::Scope::Turn));
    }

    /// The model reads with the owner's next message what they put back (`rejected`) or said of a change: its words.
    fn tell_reviewed(
        &mut self,
        rejected: bool,
        path: &str,
        hunks: &[crate::review::Hunk],
        words: &str,
    ) -> String {
        let masks = self.parts.config.masks.as_ref();
        let (told, masked) = glut_app::review::for_the_model(rejected, path, hunks, words, masks);
        self.pending.push(Message::user(told.clone()));
        if let Some(masked) = masked {
            self.transcript.note(masked, Tone::Quiet);
        }
        self.keep();
        told
    }

    /// A step's change shown in the stream, or the files put back to before it.
    fn step_do(&mut self, run: String, turn: u32, restore: bool) {
        let Some(root) = self.parts.config.snapshots.clone() else {
            return;
        };
        let cwd = self.parts.config.cwd.clone();
        let reports = self.reports.clone();
        if restore {
            if self.working() {
                return self.transcript.note(tr!(files_wait), Tone::Quiet);
            }
            let prompt = self
                .session
                .marks
                .iter()
                .find(|mark| mark.run.as_ref() == Some(&run));
            let told = prompt.map(|mark| rewind::step_back(turn, &mark.prompt));
            let after = rewind::After {
                told,
                branch: false,
            };
            return self.restore_files(run, Some(turn), None, after);
        }
        tokio::task::spawn_blocking(move || {
            let change = glut::snapshot::diff(&root, &cwd, &run, turn);
            let _ = reports.send(Report::Diff(turn, change));
        });
    }

    /// Whether letters are commands in the input now, not text.
    fn vi_commands(&self) -> bool {
        self.vi.as_ref().is_some_and(crate::vi::Vi::commands)
    }

    /// The input is about to be changed by no command of the vi mode's: `u` brings back what stands there. What is
    /// `selected` with the mouse or ⇧ goes instead of what the mode marks.
    fn vi_makes_room(&mut self, selected: bool) {
        if let Some(vi) = &mut self.vi {
            if selected && vi.commands() {
                vi.mode = glut_app::vi::Mode::Normal;
            }
            vi.makes_room(&mut self.input);
        }
    }

    /// Turns the vi mode on (in Insert mode, as a message starts) or off, and keeps it.
    fn set_vi(&mut self, on: bool) {
        self.vi = on.then(crate::vi::Vi::default);
        let said = if on { tr!(vim_on) } else { tr!(vim_off) };
        match prefs::set_vi(&self.parts.home, on) {
            Ok(()) => self.transcript.note(said, Tone::Quiet),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// Uses and keeps how the footer joins its segments.
    fn set_footer(&mut self, separators: crate::footer::Separators) {
        self.separators = separators;
        self.separators_from = None;
        match prefs::set_footer(&self.parts.home, separators) {
            Ok(()) => self
                .transcript
                .note(tr!(footer_set, footer = separators.label()), Tone::Quiet),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// Uses and keeps how much the screen moves.
    fn set_motion(&mut self, motion: crate::motion::Motion) {
        let prefs = Prefs::load(&self.parts.home);
        crate::motion::set(motion, prefs.reader.unwrap_or(false));
        match prefs::set_motion(&self.parts.home, motion) {
            Ok(()) if motion == crate::motion::Motion::Full && crate::motion::still() => {
                self.transcript.note(tr!(motion_full_held), Tone::Quiet)
            }
            Ok(()) => self.say(tr!(motion_set, motion = motion.label())),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// Turns the reader mode on or off and keeps it.
    fn set_reader(&mut self, on: bool) {
        let prefs = Prefs::load(&self.parts.home);
        crate::motion::set(prefs.motion.unwrap_or_default(), on);
        match prefs::set_reader(&self.parts.home, on) {
            Ok(()) if !on && crate::motion::reader_forced() => {
                self.transcript.note(tr!(reader_off_next), Tone::Quiet)
            }
            Ok(()) if on => self.transcript.note(tr!(reader_on), Tone::Quiet),
            Ok(()) => self.say(tr!(reader_off)),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// Uses and keeps the theme `name`; every block takes its colours at the next frame.
    fn set_theme(&mut self, name: &str) {
        if !crate::theme::set(name) {
            // A part of a name, or what one is (`light`): those that have it, to pick from.
            let mut picker = theme_picker();
            picker.set_query(name);
            if !picker.shown().is_empty() {
                self.picker = Some(picker);
                return;
            }
            let names: Vec<&str> = crate::theme::all().map(|palette| palette.name).collect();
            return self.transcript.note(
                tr!(no_theme, name = name, known = names.join(", ")),
                Tone::Fault,
            );
        }
        self.transcript.touch_all();
        // In a hosted session the owner's choice stands for this session alone: the host's app has its own.
        if self.theme_from != ThemeFrom::Owner {
            self.theme_from = ThemeFrom::Pinned;
            return self.say(tr!(theme_session, name = name));
        }
        match prefs::set_theme(&self.parts.home, name) {
            Ok(()) => self.say(tr!(theme_set, name = name)),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// `/language`: Glut speaks `lang` from the next frame on, and keeps it for the next start; the model answers in
    /// whatever language the owner writes.
    fn set_language(&mut self, lang: glut::lang::Lang) {
        crate::texts::force(lang);
        // Every pane lays its blocks out anew, as after a new look (TUI9b).
        crate::motion::relook();
        let said = match prefs::set_language(&self.parts.home, lang) {
            Ok(()) => tr!(language_set, name = lang.name()),
            Err(reason) => tr!(language_unkept, name = lang.name(), reason = reason),
        };
        self.say(said);
    }

    /// Whether the host refuses a paid call outside a turn, said in the stream.
    fn refused_spend(&mut self) -> bool {
        if self.budget_stops() {
            return true;
        }
        match self.parts.host.may_spend() {
            Ok(()) => false,
            Err(reason) => {
                self.transcript
                    .note(tr!(not_now, reason = reason), Tone::Fault);
                true
            }
        }
    }

    /// Tells the host and the log what a paid call outside a turn used.
    fn spent(&self, usage: Usage) {
        let used = Event::Usage {
            turn: 0,
            input_tokens: usage.input_tokens,
            cached_input_tokens: usage.cached_input_tokens,
            output_tokens: usage.output_tokens,
        };
        self.parts.log.follow(&self.session.id);
        self.parts.log.event(&used);
        self.parts.host.event(&used);
    }

    /// What the host says from outside the session.
    fn on_host(&mut self, signal: Signal) {
        match signal {
            Signal::Stop(reason) => {
                if let Some(cancel) = &self.running {
                    cancel.cancel();
                    self.transcript
                        .note(tr!(stopped_by, reason = reason), Tone::Fault);
                }
            }
            Signal::Theme(name) => {
                if self.theme_from == ThemeFrom::Pinned {
                    return;
                }
                // A name the screen has no palette of leaves the colours as they are.
                if crate::theme::set(&name) {
                    self.theme_from = ThemeFrom::Host;
                    self.transcript.touch_all();
                }
            }
            Signal::Note(text) => self.transcript.note(text, Tone::Quiet),
        }
    }

    /// Closes the gate's question when its answer is no longer awaited: the host's app answered it first — or the
    /// turn was called off while it asked, which its end says itself.
    pub fn drop_answered_ask(&mut self) {
        // A server's card whose call ended (stopped, timed out) goes with it.
        if self
            .form
            .as_ref()
            .is_some_and(crate::form::OpenForm::abandoned)
        {
            self.form = None;
        }
        if let Some(ask) = self.ask.take_if(|ask| ask.reply.is_closed()) {
            if self.plan_view.as_ref().is_some_and(|view| view.asking) {
                self.plan_view = None;
            }
            // One of a subagent went with it, as far as is known here.
            let called_off = self.running.as_ref().is_none_or(Cancel::is_cancelled);
            if !called_off && ask.request.from.is_none() {
                self.say(tr!(answered_elsewhere));
            }
        }
    }

    /// A turn that ended (cancelled, timed out) while asking dropped its question: the card goes too. One of a subagent
    /// beside it is still awaited, and stays.
    fn drop_the_turns_question(&mut self) {
        self.ask.take_if(|open| open.reply.is_closed());
        self.form.take_if(|form| form.abandoned());
        if self.ask.is_none() && self.plan_view.as_ref().is_some_and(|view| view.asking) {
            self.plan_view = None;
        }
    }

    fn set_editor(&mut self, command: &str) {
        match prefs::set_editor(&self.parts.home, command) {
            Ok(command) => self
                .transcript
                .note(tr!(editor_set, command = command), Tone::Fine),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// The models of provider `only` (every provider's, each named, for `None`) from the lists Glut keeps, the current
    /// one selected.
    fn models_picker(&self, only: Option<&str>, own: bool) -> Picker {
        let (offers, missing) = glut_app::models::offers(&self.parts.home, only);
        let items = offers
            .into_iter()
            .map(|offer| {
                let label = crate::transcript::clean(&offer.model).to_string();
                Item {
                    label: match only {
                        Some(_) => label,
                        None => format!("{} · {label}", crate::transcript::clean(&offer.provider)),
                    },
                    detail: offer.about,
                    dim: !offer.usable,
                    facts: offer.facts,
                    pick: if own {
                        Pick::OwnModel {
                            provider: offer.provider,
                            model: offer.model,
                        }
                    } else {
                        Pick::Model {
                            provider: offer.provider,
                            model: offer.model,
                        }
                    },
                }
            })
            .collect();
        let mut title = match only {
            Some(only) => tr!(model_of, provider = crate::transcript::clean(only)),
            None => tr!(model_title).to_owned(),
        };
        if !missing.is_empty() {
            title.push_str(&format!(
                " ({})",
                tr!(models_missing, providers = missing.join(", "))
            ));
        }
        let current = Pick::Model {
            provider: self.engine.provider.clone(),
            model: self.engine.model_name().to_owned(),
        };
        Picker::new(title, items, Some(&current)).sorting()
    }

    /// `/arena` (T61): alone, the models of every provider to mark two to four of; `take <n>` takes model n's
    /// changes into this folder; `end` removes the arena's panes and worktrees, asked first; else the models and the
    /// task in one line.
    fn arena_command(&mut self, rest: &str) {
        use crate::arena::Command;
        use crate::panes::Request;
        let home = self.parts.home.clone();
        let command = match Command::read(rest, &home) {
            Ok(command) => command,
            Err(reason) => return self.transcript.note(reason, Tone::Fault),
        };
        self.pane_request = Some(match command {
            Command::Pick => return self.pick_arena(),
            Command::Blind(set) => {
                return match crate::arena::blind(&home, set) {
                    Ok(true) => self.tell(tr!(arena_blind_on)),
                    Ok(false) => self.tell(tr!(arena_blind_off)),
                    Err(reason) => self.transcript.note(reason, Tone::Fault),
                };
            }
            Command::Results => {
                let records = crate::bench::results(&home);
                return self
                    .transcript
                    .note(crate::bench::table(&records), Tone::Fine);
            }
            Command::Tasks => {
                let root = crate::bench::root(&home);
                return self
                    .transcript
                    .note(crate::bench::listing(&root), Tone::Quiet);
            }
            Command::Start(asked) => Request::Arena(asked),
            Command::Take(at) => Request::ArenaTake(at, false),
            Command::End => Request::ArenaEnd(false),
            Command::Card => Request::ArenaCard,
            Command::Say(text) => Request::ArenaSay(text),
            Command::Judge => Request::ArenaJudge,
            Command::Check(command) => Request::ArenaCheck(command),
            Command::Bench(asked) => Request::ArenaBench(asked),
        });
    }

    /// `/arena` alone: the models to pick from, those of the last one marked.
    fn pick_arena(&mut self) {
        let kept = Prefs::load(&self.parts.home).arena;
        let picker = self.models_picker(None, false);
        let marked = kept
            .iter()
            .filter_map(|named| named.split_once('/'))
            .map(|(provider, model)| Pick::Model {
                provider: provider.to_owned(),
                model: model.to_owned(),
            })
            // A model no list holds any more is no mark the owner could see.
            .filter(|pick| picker.shown().iter().any(|item| item.pick == *pick))
            .collect();
        let mut picker = picker.several(marked);
        picker.title = tr!(arena_pick_title, most = crate::arena::MOST);
        self.picker = Some(picker);
    }

    /// The models a part of the team this pane leads may run on, or as this pane does; it runs on `now`.
    pub fn team_models(
        &self,
        part: glut_app::squad::Part,
        now: Option<glut_app::squad::Runs>,
    ) -> Picker {
        use crate::panes::{Request, TeamAsk};
        let asks = |on| Pick::Pane(Request::Team(TeamAsk::Runs(part, on)));
        let picker = self.models_picker(None, false);
        let model = crate::transcript::clean(self.engine.model_name());
        let mut items = vec![Item::plain(
            tr!(squad_on_lead, model = model),
            "",
            asks(None),
        )];
        items.extend(picker.into_items().into_iter().map(|mut item| {
            if let Pick::Model { provider, model } = item.pick {
                item.pick = asks(Some(glut_app::squad::Runs { provider, model }));
            }
            item
        }));
        let title = tr!(squad_model_title, name = part.shown());
        Picker::new(title, items, Some(&asks(now))).sorting()
    }

    /// The arena's check command (T61) in this pane's copy ([`crate::arena::check`]), shown here as a step of its own:
    /// the id its end comes back under, `None` where no sandbox holds it.
    pub fn arena_check(&mut self, command: &str) -> Option<String> {
        self.checks(command, tr!(arena_check_gate), |app, id| {
            let reports = app.reports.clone();
            crate::arena::check(&app.parts, command, id, reports).map(drop)
        })
    }

    /// A bench task's check (T61 step 2) in `folder`, Glut's own check copy ([`crate::arena::check_in`]), shown and
    /// answered as [`Self::arena_check`]'s is.
    pub fn arena_check_in(&mut self, folder: std::path::PathBuf, command: &str) -> Option<String> {
        self.checks(command, tr!(bench_check_gate), |app, id| {
            let reports = app.reports.clone();
            crate::arena::check_in(&app.parts, folder, command, id, reports).map(drop)
        })
    }

    fn checks(
        &mut self,
        command: &str,
        gate: &str,
        begin: impl FnOnce(&Self, String) -> Result<(), String>,
    ) -> Option<String> {
        self.shells += 1;
        let id = format!("{}{}", crate::arena::CHECK, self.shells);
        if let Err(reason) = begin(self, id.clone()) {
            self.transcript.note(reason, Tone::Fault);
            return None;
        }
        self.transcript.push(crate::transcript::Kind::Tool {
            id: id.clone(),
            name: "check".into(),
            target: command.to_owned(),
            state: crate::transcript::ToolState::Running,
            gate: Some(gate.to_owned()),
            edit: None,
            output: String::new(),
            unfolded: true,
            depth: 0,
        });
        Some(id)
    }

    /// The models marked in `/arena`'s list, put into the input as its line, for the owner to add the task.
    fn arena_picked(&mut self, marked: &[Pick]) {
        let names: Vec<String> = marked
            .iter()
            .filter_map(|pick| match pick {
                Pick::Model { provider, model } => Some(format!("{provider}/{model}")),
                _ => None,
            })
            .collect();
        if !(crate::arena::FEWEST..=crate::arena::MOST).contains(&names.len()) {
            return self.tell(tr!(
                arena_count,
                fewest = crate::arena::FEWEST,
                most = crate::arena::MOST
            ));
        }
        self.input.clear();
        self.input
            .insert_text(&format!("/arena {}: ", names.join(", ")));
    }

    /// `/projects` (T44): the folders Glut worked in, pinned first, then the newest — the first that is not this one
    /// chosen — and a last entry to name another folder.
    fn projects_picker(&self) -> Picker {
        let home = &self.parts.home;
        let here = &crate::projects::of(&self.project, home).project;
        let now = chrono::Utc::now();
        let projects = crate::projects::list(home);
        let mut items: Vec<Item> = projects
            .iter()
            .map(|project| {
                let mark = if &project.folder == here {
                    "● "
                } else if project.pinned {
                    "★ "
                } else {
                    ""
                };
                let when = project
                    .last
                    .map(|last| crate::projects::ago(last, now))
                    .unwrap_or_else(|| tr!(no_session_yet).into());
                let kept = match (&project.layout, project.sessions) {
                    (Some(layout), _) => layout.clone(),
                    (None, sessions) => crate::texts::t().sessions_count.of(sessions as u64),
                };
                let note = if &project.folder == here {
                    format!(" · {}", tr!(this_one))
                } else {
                    String::new()
                };
                Item::plain(
                    format!("{mark}{}", crate::transcript::clean(&project.name())),
                    format!(
                        "{} · {when} · {kept}{note}",
                        crate::transcript::clean(&crate::projects::shown_path(
                            &project.folder,
                            home
                        ))
                    ),
                    Pick::Project(project.folder.clone()),
                )
            })
            .collect();
        items.push(Item::plain(
            tr!(another_folder),
            tr!(another_folder_detail),
            Pick::Input("/projects ".into()),
        ));
        let first = projects
            .iter()
            .find(|project| &project.folder != here)
            .map(|project| Pick::Project(project.folder.clone()));
        Picker::new(tr!(projects_title), items, first.as_ref()).keyed()
    }

    /// `p` or `x` on a project of `/projects`: pinned (or no longer), or hidden — kept, and the list shown anew.
    fn pick_project_key(&mut self, key: char, folder: &std::path::Path) {
        let home = self.parts.home.clone();
        if key == 'x' && folder == crate::projects::of(&self.project, &home).project {
            return self.say(tr!(project_open));
        }
        // A file Glut cannot read is not written over: the pins and hides in it would be gone.
        let mut picks = match crate::projects::Picks::read(&home) {
            Ok(picks) => picks,
            Err(reason) => return self.transcript.note(reason, Tone::Fault),
        };
        let name = crate::transcript::clean(&folder.file_name().map_or_else(
            || folder.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        ));
        let said = if key == 'p' {
            if picks.toggle_pin(folder) {
                tr!(project_pinned, name = name)
            } else {
                tr!(project_unpinned, name = name)
            }
        } else {
            picks.hide(folder, chrono::Utc::now());
            tr!(project_hidden, name = name)
        };
        if let Err(reason) = picks.save(&home) {
            return self.transcript.note(reason, Tone::Fault);
        }
        let selected = self.picker.as_ref().map_or(0, |picker| picker.selected);
        let mut picker = self.projects_picker();
        let chosen = Pick::Project(folder.to_path_buf());
        // The same project stays chosen where it moved; a hidden one leaves the choice where it was.
        picker.selected = picker
            .shown()
            .iter()
            .position(|item| item.pick == chosen)
            .unwrap_or_else(|| selected.min(picker.shown().len().saturating_sub(1)));
        self.picker = Some(picker);
        self.say(said);
    }

    /// The projects the welcome shows (T44): where switching is this window's to do, in the project's own pane, and
    /// the folder has no session yet, the newest few others — looked up once for each session (`/clear` starts one).
    pub fn welcome_projects(&mut self) -> &[crate::projects::Project] {
        let fresh = self
            .welcome_projects
            .as_ref()
            .is_some_and(|(session, _)| *session == self.session.id);
        if !fresh {
            let here = &self.parts.config.cwd;
            let shown = if !self.parts.projects
                || here != &self.project
                || Session::heads(&self.parts.home)
                    .iter()
                    .any(|head| &head.cwd == here)
            {
                Vec::new()
            } else {
                crate::projects::list(&self.parts.home)
                    .into_iter()
                    .filter(|project| &project.folder != here)
                    .take(crate::projects::WELCOMED)
                    .collect()
            };
            self.welcome_projects = Some((self.session.id.clone(), shown));
        }
        self.welcome_projects
            .as_ref()
            .map_or(&[], |(_, shown)| shown.as_slice())
    }

    /// Glut goes on in `folder` (T44): asked of the screen, which keeps how this window stands and starts Glut anew
    /// there — asking first while Glut works.
    fn switch_project(&mut self, folder: std::path::PathBuf) {
        if folder == self.project {
            return self.tell(tr!(project_same));
        }
        self.pane_request = Some(crate::panes::Request::Switch(crate::panes::Switch::to(
            folder,
        )));
    }

    /// The folder's sessions, newest first, each followed by its forks as a tree; this session among them, marked.
    pub fn session_picker(&self) -> Picker {
        let mut listed = Session::list(&self.parts.home, &self.parts.config.cwd);
        let own = self.session.id.clone();
        // This session belongs in its tree even before its first save: a fork shows where it hangs. A new, empty one
        // (glut -r) is no entry.
        let started = !self.session.conversation.is_empty() || self.session.parent.is_some();
        if started && !listed.iter().any(|session| session.id == own) {
            listed.insert(0, self.session.clone());
        }
        let tree = Session::as_tree(listed);
        let mut items: Vec<Item> = tree
            .iter()
            .enumerate()
            .map(|(at, (depth, session))| {
                let branch = if *depth > 0 {
                    // A fork with a sibling below it continues the line, the last one closes it.
                    let more = tree[at + 1..]
                        .iter()
                        .take_while(|(next, _)| next >= depth)
                        .any(|(next, _)| next == depth);
                    format!(
                        "{}{}─⑂ ",
                        "   ".repeat(depth - 1),
                        if more { "├" } else { "└" }
                    )
                } else {
                    String::new()
                };
                let title = match crate::transcript::clean(&session.title) {
                    title if title.trim().is_empty() => format!("({})", tr!(no_message)),
                    title => title,
                };
                let here = if session.id == own { "● " } else { "" };
                let when = session
                    .updated
                    .with_timezone(&chrono::Local)
                    .format(glut::lang::date_time());
                let cost = session
                    .cost
                    .map(|cost| format!(" · {}", glut::lang::usd(cost, 4)))
                    .unwrap_or_default();
                let note = if session.id == own {
                    format!("{} · ", tr!(review_session))
                } else {
                    String::new()
                };
                Item::plain(
                    format!("{branch}{here}{title}"),
                    format!(
                        "{note}{when} · {} · {}{cost}",
                        session.provider, session.model
                    ),
                    Pick::Session(session.id.clone()),
                )
            })
            .collect();
        let others = tree.iter().filter(|(_, session)| session.id != own).count();
        let title = if others == 0 {
            tr!(sessions_none)
        } else {
            tr!(sessions_title)
        };
        // T44: the panes kept at the last end, first — into a window of one pane, as `glut -c` offers them.
        if self.parts.host.may_split()
            && self.others_open.is_empty()
            && let Some(layout) = crate::layout::load(&self.parts.home, &self.parts.config.cwd)
        {
            items.insert(
                0,
                Item::plain(
                    tr!(as_it_stood, layout = layout.summary()),
                    layout.details(),
                    Pick::Pane(crate::panes::Request::Restore),
                ),
            );
        }
        self.read_kept();
        Picker::new(title, items, Some(&Pick::Session(own))).finding(&self.parts.config.cwd)
    }

    /// Every kept session read beside the screen for `/resume`'s search (T55): a frame must not wait for megabytes.
    /// A read still under way serves the list opened again meanwhile: one read at a time.
    fn read_kept(&self) {
        if self
            .reading_kept
            .swap(true, std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
        let home = self.parts.home.clone();
        let reports = self.reports.clone();
        let reading = Arc::clone(&self.reading_kept);
        std::thread::spawn(move || {
            let corpus = Arc::new(crate::finder::Corpus::read(&home));
            reading.store(false, std::sync::atomic::Ordering::Relaxed);
            let _ = reports.send(Report::Kept(corpus));
        });
    }

    /// The kept session `id` opened, its stream searched for `find` (T55: a search's hit, `glut --session`); one of
    /// another folder is not opened here — its turns would run in this one.
    pub fn open_kept(&mut self, id: &str, find: Option<&str>) {
        if id != self.session.id {
            if self.working() {
                return self.transcript.note(tr!(session_opens_later), Tone::Quiet);
            }
            if self.others_open.iter().any(|open| open == id) {
                return self
                    .transcript
                    .note(tr!(session_in_other_pane), Tone::Quiet);
            }
            match Session::load(&self.parts.home, id) {
                Ok(session) if session.cwd != self.parts.config.cwd => {
                    let folder = crate::transcript::clean(&session.cwd.display().to_string());
                    return self
                        .transcript
                        .note(tr!(session_other_folder, folder = folder), Tone::Fault);
                }
                Ok(session) => self.open(session),
                Err(reason) => return self.transcript.note(reason, Tone::Fault),
            }
        }
        if let Some(find) = find.filter(|find| !find.trim().is_empty()) {
            self.search = Some(Search {
                query: find.to_owned(),
                fresh: true,
                ..Search::default()
            });
        }
    }

    /// `/resume`'s ⌫: the session named, how many images go with it, a yes asked for — not for a session open in a
    /// pane of this window; one forks came from says so.
    fn ask_delete_session(&mut self, id: &str) {
        if self.session.id == id
            || self.others_open.iter().any(|open| open == id)
            || held::holder(&self.parts.home, id).is_some()
        {
            return self.say(tr!(session_open_undeletable));
        }
        let Ok(session) = Session::load(&self.parts.home, id) else {
            return self.say(tr!(session_gone));
        };
        let images = session.images().count();
        let forks = Session::all(&self.parts.home)
            .iter()
            .filter(|other| other.parent.as_deref() == Some(id))
            .count();
        let title = match crate::transcript::clean(&session.title) {
            title if title.trim().is_empty() => format!("({})", tr!(no_message)),
            title => title,
        };
        let mut detail = match images {
            0 => tr!(delete_detail).to_owned(),
            1 => tr!(delete_detail_image).to_owned(),
            many => tr!(delete_detail_images, n = many),
        };
        if forks > 0 {
            detail.push_str(&format!(
                " — {}",
                crate::texts::t().delete_forks_stay.of(forks as u64)
            ));
        }
        let items = vec![
            Item::plain(
                tr!(delete_yes, title = title),
                detail,
                Pick::DeleteSession(id.to_owned()),
            ),
            Item::plain(tr!(delete_no), "", Pick::Shown),
        ];
        self.picker = Some(Picker::new(tr!(delete_title), items, None).guarded());
    }

    /// The session `id` deleted with its images no one holds any more; the list again, without it.
    pub(crate) fn delete_session(&mut self, id: &str) {
        // The images this window still holds stay: the open conversation's, the input's. So do its documents.
        let documents = self.parts.tools.documents().list();
        let documents = documents.into_iter().map(|given| given.path);
        let keep: Vec<std::path::PathBuf> = self
            .conversation
            .iter()
            .flat_map(|message| &message.images)
            .chain(&self.input.images())
            .map(|image| image.path.clone())
            .chain(documents)
            .collect();
        let tree = self.tree_only_of(id);
        match Session::delete(&self.parts.home, id, &keep) {
            Ok(0) => self.say(tr!(session_deleted)),
            Ok(1) => self.say(tr!(session_deleted_image)),
            Ok(images) => self.say(tr!(session_deleted_images, n = images)),
            Err(reason) => return self.transcript.note(reason, Tone::Fault),
        }
        self.pane_request = tree;
        self.picker = Some(self.session_picker());
    }

    /// The worktree of Glut's the kept session `id` alone worked in, to go with it.
    fn tree_only_of(&self, id: &str) -> Option<crate::panes::Request> {
        let home = &self.parts.home;
        let heads = Session::heads(home);
        let head = heads.iter().find(|head| head.id.as_deref() == Some(id))?;
        let folder = head.cwd.clone();
        let shared = heads
            .iter()
            .any(|other| other.cwd.starts_with(&folder) && other.id.as_deref() != Some(id));
        if shared || !folder.is_dir() || !crate::worktree::is_ours(home, &folder) {
            return None;
        }
        // One of Glut's knows its repository by that one's own record alone.
        let project = glut_app::projects::of(&folder, home).project;
        (project != folder).then_some(crate::panes::Request::LeaveTree { folder, project })
    }

    fn provider_picker(&self) -> Picker {
        let items = Providers::load(&self.parts.home)
            .map(|list| {
                list.providers
                    .iter()
                    .map(|(id, entry)| {
                        Item::plain(
                            id.clone(),
                            format!(
                                "{} · {}",
                                entry.kind,
                                entry.model.as_deref().unwrap_or(tr!(no_default_model))
                            ),
                            Pick::Provider(id.clone()),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        Picker::new(
            tr!(provider_title),
            items,
            Some(&Pick::Provider(self.engine.provider.clone())),
        )
    }

    fn on_picker_key(&mut self, key: KeyEvent) {
        // A list Glut opened by itself takes no key typed before it showed (T37c), as an ask does.
        let own = self.picker.as_ref().is_some_and(|picker| picker.asks_model);
        if own
            && (self.model_pick_opened.elapsed() < ASK_SETTLE || key.kind == KeyEventKind::Repeat)
        {
            self.model_pick_opened = Instant::now();
            return;
        }
        // T36a: a merge or a discard is not picked by a key typed for something else, nor narrowed by typing.
        let guarded = self.picker.as_ref().is_some_and(|picker| picker.guarded);
        if guarded
            && (self
                .picker
                .as_ref()
                .is_some_and(|picker| picker.opened.elapsed() < ASK_SETTLE)
                || key.kind == KeyEventKind::Repeat
                || matches!(key.code, KeyCode::Char(_) | KeyCode::Backspace))
        {
            return;
        }
        let Some(picker) = &mut self.picker else {
            return;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => {
                self.picker = None;
                // The question of a new key that did not check out: no answer keeps the old key (T70).
                self.key_answer = None;
                // `pick_model` waits for an answer: none picked is one.
                if let Some(reply) = self.model_pick.take() {
                    let _ = reply.send(None);
                }
            }
            // `/arena`'s list (T61): Space marks a model, typing filters.
            KeyCode::Char(' ') if picker.marked.is_some() => picker.toggle_mark(),
            KeyCode::Enter if picker.marked.is_some() => {
                let mut marked = picker.marked.clone().unwrap_or_default();
                if marked.is_empty()
                    && let Some(chosen) = picker.chosen()
                {
                    marked.push(chosen);
                }
                self.picker = None;
                self.arena_picked(&marked);
            }
            KeyCode::Char('s') if ctrl => picker.next_sort(),
            // `/resume`'s ⌃E: the chosen session exported (T54) — a letter alone filters the list.
            KeyCode::Char('e')
                if ctrl
                    && matches!(picker.chosen(), Some(Pick::Session(_) | Pick::Found { .. })) =>
            {
                if let Some(Pick::Session(id) | Pick::Found { id, .. }) = picker.chosen() {
                    self.picker = None;
                    self.export_listed(&id);
                }
            }
            // `/resume`'s ⌃A (T55): every project's sessions, or the folder's again.
            KeyCode::Char('a') if ctrl && picker.finding.is_some() => picker.toggle_all(),
            KeyCode::Char('f') if ctrl => picker.toggle_free(),
            KeyCode::Up => picker.up(),
            KeyCode::Down | KeyCode::Tab => picker.down(),
            // `/projects` (T44): `p` pins the chosen project, `x` hides it; no letter filters the list.
            KeyCode::Char(c @ ('p' | 'x')) if picker.keyed && !ctrl => {
                if let Some(Pick::Project(folder)) = picker.chosen() {
                    self.pick_project_key(c, &folder);
                }
            }
            KeyCode::Char(_) | KeyCode::Backspace if picker.keyed => {}
            // `/resume`'s ⌫ on a list not filtered: the chosen session deleted, asked once (T45).
            KeyCode::Backspace
                if picker.query.is_empty() && matches!(picker.chosen(), Some(Pick::Session(_))) =>
            {
                if let Some(Pick::Session(id)) = picker.chosen() {
                    self.ask_delete_session(&id);
                }
            }
            KeyCode::Backspace => picker.backspace(),
            KeyCode::Enter => {
                let mut chosen = picker.chosen();
                self.picker = None;
                if let Some(Pick::StopBeside(then)) = chosen {
                    chosen = Some(*then);
                } else if chosen
                    .as_ref()
                    .is_some_and(|pick| self.asks_to_stop_beside(pick))
                {
                    return;
                }
                match chosen {
                    // Unwrapped above.
                    Some(Pick::StopBeside(_)) => {}
                    Some(Pick::Command(line)) if line == "clear" => self.clear(),
                    Some(Pick::OwnModel { provider, model }) => {
                        if let Some(reply) = self.model_pick.take() {
                            let _ = reply.send(Some((provider, model)));
                        }
                    }
                    Some(Pick::Model { provider, model }) => self.switch(
                        Some(provider),
                        Some(model),
                        Some(self.engine.endpoint.effort),
                    ),
                    Some(Pick::Provider(provider)) => {
                        self.switch(Some(provider), None, Some(self.engine.endpoint.effort))
                    }
                    Some(Pick::Effort(effort)) => self.switch_effort(effort),
                    Some(Pick::Command(line)) => self.command(&line),
                    Some(Pick::KeyKeep(keep)) => self.answer_key(keep),
                    Some(Pick::Editor(command)) => self.set_editor(&command),
                    // A turn under way holds the conversation: opening another now would save the turn into it.
                    Some(Pick::Session(_)) if self.working() => {
                        self.transcript.note(tr!(session_opens_later), Tone::Quiet)
                    }
                    Some(Pick::Session(id)) if id == self.session.id => {}
                    // Two panes on one session file would write over each other's turns.
                    Some(Pick::Session(id)) if self.others_open.contains(&id) => self
                        .transcript
                        .note(tr!(session_in_other_pane), Tone::Quiet),
                    Some(Pick::Session(id)) => match Session::load(&self.parts.home, &id) {
                        Ok(session) => self.open(session),
                        Err(reason) => self.transcript.note(reason, Tone::Fault),
                    },
                    // T55: a session of another project opens there — Glut starts anew in its folder.
                    // A host that keeps Glut in its own pane picks the folder (T44).
                    Some(Pick::Found { cwd, .. })
                        if cwd != self.parts.config.cwd && !self.parts.projects =>
                    {
                        self.tell(tr!(projects_hosted))
                    }
                    Some(Pick::Found { id, cwd, find }) if cwd != self.parts.config.cwd => {
                        self.pane_request =
                            Some(crate::panes::Request::Switch(crate::panes::Switch {
                                folder: cwd,
                                session: Some(id),
                                find: Some(find),
                            }))
                    }
                    Some(Pick::Found { id, find, .. }) => self.open_kept(&id, Some(&find)),
                    // The path goes after the `@` typed before the picker opened, in quotes when it has a space.
                    Some(Pick::File(path)) => {
                        match path.contains(' ') {
                            true => self.input.insert_text(&format!("\"{path}\" ")),
                            false => self.input.insert_text(&format!("{path} ")),
                        }
                        let path = self.parts.config.cwd.join(path);
                        if glut_app::pasted::is_document(&path) {
                            self.attach_beside(vec![Read::Document { path, named: true }]);
                        }
                    }
                    Some(Pick::Theme(name)) => self.set_theme(&name),
                    Some(Pick::Language(lang)) => self.set_language(lang),
                    Some(Pick::TakeBack(rules)) => self.take_back_always(&rules),
                    Some(Pick::Agent(path)) => {
                        self.agent_view = Some(crate::agents::View::new(path));
                    }
                    Some(Pick::Shown) => {}
                    Some(Pick::DeleteSession(id)) => self.delete_session(&id),
                    Some(Pick::Pane(request)) => self.pane_request = Some(request),
                    // A draft in the input stays: the command then runs as proposed, renamed later by hand if wanted.
                    Some(Pick::Input(text)) if !self.input.is_empty() => {
                        match text.strip_prefix("/split ").map(crate::panes::parse_split) {
                            Some(Ok(request)) => self.pane_request = Some(request),
                            _ => self
                                .transcript
                                .note(tr!(draft_stays, command = text), Tone::Quiet),
                        }
                    }
                    Some(Pick::Input(text)) => self.input.insert_text(&text),
                    Some(Pick::Project(folder)) => self.switch_project(folder),
                    Some(Pick::Role(name)) => self.play(name.as_deref()),
                    Some(Pick::RewindTo(mark)) => self.picker = Some(self.rewind_how(mark)),
                    Some(Pick::Fork(mark)) => self.fork(mark),
                    Some(Pick::BranchFiles(run)) => self.branch_files(run),
                    Some(Pick::Init(migrate)) => self.init_with(migrate),
                    Some(Pick::MemoryFact(name)) => self.show_fact(&name),
                    Some(Pick::TodoClean) => self.todo_clean(),
                    Some(Pick::SendSecrets(masked)) => {
                        self.secrets_answer = Some(masked);
                        if self.secrets_for_queue {
                            self.queue_next();
                        } else {
                            self.submit();
                        }
                    }
                    Some(Pick::Skill(name)) => self.input.insert_text(&format!("/skill {name} ")),
                    Some(Pick::ClosePane(id)) => {
                        self.pane_request = Some(crate::panes::Request::ClosePane(id));
                    }
                    Some(Pick::WriteTo(address)) => {
                        self.input.clear();
                        self.input.insert_text(&format!("/send {address} "));
                    }
                    Some(Pick::Login(id)) => self.login(id),
                    Some(Pick::Ide(port)) => {
                        let fitting = crate::ide::fitting(&self.parts.home, &self.parts.config.cwd);
                        if let Some(found) = fitting.into_iter().find(|found| found.port == port) {
                            self.ide.connect(found, self.reports.clone());
                        }
                    }
                    Some(Pick::Logout(id)) => {
                        crate::login::sign_out(&self.parts.home, id, self.reports.clone())
                    }
                    Some(Pick::Step { run, turn }) => self.picker = Some(step_do(run, turn)),
                    Some(Pick::StepDo { run, turn, restore }) => self.step_do(run, turn, restore),
                    Some(Pick::Rewind {
                        mark,
                        conversation,
                        files,
                    }) => self.rewind(mark, conversation, files),
                    None => {}
                }
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                picker.type_char(c)
            }
            _ => {}
        }
    }

    /// What the session does now, in a line (T69, a background agent's card): what it asks; while it works its
    /// newest tool call, subagent, words or thought; at rest the first line of its last answer.
    pub fn live_line(&self) -> String {
        use crate::transcript::{Kind, ToolState};
        let first_line = |text: &str| {
            text.lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("")
                .trim()
                .to_owned()
        };
        if let Some(open) = &self.ask {
            return tr!(agent_asks_live, target = first_line(&open.about()));
        }
        if let Some(form) = &self.form {
            return tr!(agent_asks_live, target = format!("⬡ {}", form.asked.server));
        }
        if self.working() {
            for block in self.transcript.blocks.iter().rev() {
                match &block.kind {
                    Kind::Tool {
                        name,
                        target,
                        state: ToolState::Running,
                        ..
                    } => return format!("{name} {target}"),
                    Kind::Agent(agent) if agent.state == ToolState::Running => {
                        return format!("⬡ {}", agent.task);
                    }
                    Kind::Answer {
                        streaming: true, ..
                    } => return tr!(agent_writing).to_owned(),
                    // With its size: a model may think for minutes before it does anything else.
                    Kind::Thinking {
                        text,
                        streaming: true,
                        ..
                    } => {
                        let size =
                            crate::transcript::tokens_short(text.chars().count().div_ceil(4));
                        return tr!(thought_size, state = tr!(thinking_live), size = size)
                            .to_string();
                    }
                    Kind::Owner(_) => break,
                    _ => {}
                }
            }
            return tr!(agent_working_live).to_owned();
        }
        let answer = self
            .transcript
            .blocks
            .iter()
            .rev()
            .find_map(|block| match &block.kind {
                Kind::Answer { text, .. } => Some(first_line(text)),
                Kind::Owner(_) => Some(String::new()),
                _ => None,
            });
        match (self.last_turn, answer) {
            (Some(false), Some(answer)) if !answer.is_empty() => {
                format!("{} · {answer}", tr!(agent_stopped))
            }
            (Some(false), _) => tr!(agent_stopped).to_owned(),
            (_, Some(answer)) => answer,
            (_, None) => String::new(),
        }
    }

    /// Keeps a copy of the conversation as it is handed to a turn (`prompt`: the owner's message it works on), a
    /// compaction or a handoff (`None`): a side question sees it while they hold the conversation (T57).
    fn lend(&mut self, prompt: Option<String>) {
        self.offer.clear();
        self.lent = Some(Lent {
            conversation: self.conversation.clone(),
            from: self.transcript.blocks.len(),
            prompt,
            images: Vec::new(),
        });
    }

    /// What this session lends a side question (T57): its model, its conversation — while a turn runs, the one it
    /// began with and what it did so far —, the tools its calls offer.
    pub fn side_asked(&self) -> crate::btw::Asked {
        let (conversation, under_way) = match self.lent.as_ref().filter(|_| self.working()) {
            Some(lent) => (
                lent.conversation.clone(),
                lent.prompt.as_deref().map(|prompt| {
                    crate::btw::under_way(
                        prompt,
                        &lent.images,
                        crate::btw::steps(self.transcript.blocks.get(lent.from..).unwrap_or(&[])),
                    )
                }),
            ),
            None => (self.conversation.clone(), None),
        };
        crate::btw::Asked {
            model: Arc::clone(&self.engine.model),
            prices: self.engine.prices,
            sees_images: self.engine.images,
            conversation,
            tools: self.side_tools.clone(),
            under_way,
        }
    }

    /// `/btw [name] <question>`: a side question about this pane or, when the first word names one, another pane or a
    /// background agent — the screen decides which.
    fn btw_command(&mut self, rest: &str) {
        let Some(asking) = crate::btw::Asking::read(rest) else {
            // The last answer again (T79), scrolled to its start.
            return match self.last_side.take() {
                Some(mut side) => {
                    side.scroll = 0;
                    side.follow = false;
                    self.side = Some(side);
                }
                None => self.tell(tr!(btw_usage)),
            };
        };
        self.pane_request = Some(crate::panes::Request::Btw(asking));
    }

    /// Asks `question` aside of the session that lent `asked` — `about` names it when it is another — in a card over
    /// this pane; a card still open closes first.
    pub fn ask_aside(&mut self, asked: crate::btw::Asked, about: Option<String>, question: String) {
        let question = question.trim().to_owned();
        if question.is_empty() {
            return self.tell(tr!(btw_usage));
        }
        // A paid call, like every turn: the host's budget has its word.
        if self.refused_spend() {
            return;
        }
        self.close_side();
        let (messages, tools) = crate::btw::request(&asked, &question);
        let reports = self.reports.clone();
        let model = Arc::clone(&asked.model);
        self.side = Some(crate::btw::Side::new(about, question, asked.prices, |id| {
            crate::btw::ask(model, messages, tools, id, reports)
        }));
    }

    /// The arena's judge (T61) on this pane's model: `messages` alone and with no
    /// tool, its answer in the side question's card under `shown`. Paid like a side question.
    pub fn ask_judge(&mut self, shown: String, messages: Vec<glut::Message>) {
        if self.refused_spend() {
            return;
        }
        self.close_side();
        let reports = self.reports.clone();
        let model = Arc::clone(&self.engine.model);
        self.side = Some(crate::btw::Side::new(
            None,
            shown,
            self.engine.prices,
            |id| crate::btw::ask(model, messages, Vec::new(), id, reports),
        ));
    }

    /// A piece of the side question's answer, or its end: what it used counts in the session's cost, in no context.
    fn side_came(&mut self, id: u64, came: crate::btw::Came) {
        let Some(side) = self.side.as_mut().filter(|side| side.id == id) else {
            return;
        };
        let prices = side.prices;
        if let Some(usage) = side.take(came) {
            self.pays_beside(usage, prices);
        }
    }

    /// A call beside the turns counts in the session's cost, in no context.
    pub(crate) fn pays_beside(&mut self, usage: Usage, prices: Option<glut::Prices>) {
        if let Some(prices) = prices {
            *self.cost.get_or_insert(0.0) += prices.cost_usd(&usage);
        }
        self.usage += usage;
        self.spent(usage);
        self.keep_spent();
        self.rest_in_budget();
    }

    /// The turn is over and nothing follows it by itself: where it ended with a question, an answer is suggested.
    fn suggest_reply(&mut self) {
        let follows = self.goal.as_ref().is_some_and(|goal| goal.follows());
        let rests = !self.has_work() && !self.goes_on() && !follows && self.queue.is_empty();
        if !rests || self.budget_reached() {
            return;
        }
        let mut offer = std::mem::take(&mut self.offer);
        let (parts, reports) = (&self.parts, self.reports.clone());
        let lends = || self.side_asked();
        offer.after(parts, &self.engine, &self.conversation, lends, reports);
        self.offer = offer;
    }

    /// The suggested answer goes into the empty field, where the owner may change it: only their ⏎ sends it.
    fn take_reply(&mut self) -> bool {
        let reply = self.offer.reply().filter(|_| self.input.is_empty());
        let Some(reply) = reply.map(str::to_owned) else {
            return false;
        };
        self.input.insert_text(&reply);
        true
    }

    /// Closes the side question's card; nothing of it stays in the stream (T79).
    fn close_side(&mut self) {
        // An answer still coming is called off with its card; one that came is kept for `/btw` alone (T79).
        if let Some(side) = self.side.take()
            && side.state != crate::btw::State::Asking
        {
            self.last_side = Some(side);
        }
    }

    /// Rolls the side question's card a page down (`1`) or up (`-1`).
    fn roll_side(&mut self, pages: isize) {
        if let Some(side) = self.side.as_mut().filter(|side| side.area.width > 0) {
            let page = side.room.saturating_sub(1).max(1) as isize;
            side.roll(pages * page);
        }
    }

    /// Whether the side question's card was drawn: a screen too small for it has none to roll.
    fn side_shown(&self) -> bool {
        self.side.as_ref().is_some_and(|side| side.area.width > 0)
    }

    /// The place in the input's text under the pointer, where the input was drawn.
    fn input_at(&self, column: u16, row: u16) -> Option<(usize, usize)> {
        let (area, _, _) = self.input_spot?;
        area.contains(ratatui::layout::Position { x: column, y: row })
            .then(|| self.input_toward(column, row))
            .flatten()
    }

    /// The place in the input's text nearest the pointer: a drag that leaves the input keeps to its edge.
    fn input_toward(&self, column: u16, row: u16) -> Option<(usize, usize)> {
        let (area, first, width) = self.input_spot?;
        let bottom = area.y + area.height.saturating_sub(1);
        let at_row = first + usize::from(row.clamp(area.y, bottom) - area.y);
        // The first two cells are the input's mark (`› `).
        let cell = usize::from(column.saturating_sub(area.x)).saturating_sub(2);
        let cell = if row < area.y {
            0
        } else if row > bottom {
            usize::MAX
        } else {
            cell
        };
        Some(self.input.place_at(width, at_row, cell))
    }

    /// Whether the mouse is over the side question's card.
    fn over_side(&self, column: u16, row: u16) -> bool {
        self.side.as_ref().is_some_and(|side| {
            side.area
                .contains(ratatui::layout::Position { x: column, y: row })
        })
    }

    /// The member of the team whose row stands there.
    fn squad_at(&self, column: u16, row: u16) -> Option<u64> {
        let at = ratatui::layout::Position::new(column, row);
        let spot = self.squad_spots.iter().find(|(area, _)| area.contains(at));
        spot.map(|(_, id)| *id)
    }

    /// Whether something stands over the stream: a list, the review, the plan, a subagent's view.
    fn overlaid(&self) -> bool {
        self.picture_view.is_some()
            || self.picker.is_some()
            || self.help.is_some()
            || self.keys_sheet.is_some()
            || self.review.open
            || self.plan_view.is_some()
            || self.agent_view.is_some()
    }

    /// The views over the stream that name its blocks or the session's plan go with the stream they belong to.
    fn forget_views(&mut self) {
        self.agent_view = None;
        self.reading = None;
        self.agents_list = None;
        self.plan = None;
        self.plan_view = None;
        self.offered_plan = None;
    }

    /// `⌃X A`: the Agents tab with its list taking the keys; shown already, the panel goes — as every tab's key closes
    /// its own tab (the owner, 2026-10-26: Esc is what gives the keys back).
    fn show_agents(&mut self) {
        self.open_tab(Tab::Agents);
    }

    /// A tile's click (T69): the Agents tab shown, its list taking the keys at `row`.
    pub fn open_agents(&mut self, row: crate::agents::Row) {
        if !self.shows_tab(Tab::Agents) {
            self.show_tab(Tab::Agents);
        }
        self.focus_tab();
        self.agents_list = Some(row);
        self.agents_rolled = false;
    }

    /// The values a command's argument takes that only the running Glut knows (T71), for the completion.
    pub fn argument_values(&self, source: crate::commands::Source) -> Vec<String> {
        use crate::commands::Source;
        match source {
            Source::Themes => crate::theme::all()
                .map(|palette| palette.name.to_owned())
                .collect(),
            Source::Languages => glut::lang::Lang::ALL
                .into_iter()
                .map(|lang| lang.code().to_owned())
                .collect(),
            Source::Efforts => std::iter::once("default".to_owned())
                .chain(Effort::ALL.iter().map(ToString::to_string))
                .collect(),
            // Read again at most every few seconds: the faint text asks at every frame.
            Source::Providers => {
                let mut kept = self.provider_ids.borrow_mut();
                if kept
                    .as_ref()
                    .is_none_or(|(read, _)| read.elapsed() > PROVIDERS_KEPT)
                {
                    let ids = Providers::load(&self.parts.home)
                        .map(|list| list.providers.keys().cloned().collect())
                        .unwrap_or_default();
                    *kept = Some((Instant::now(), ids));
                }
                kept.as_ref()
                    .map(|(_, ids)| ids.clone())
                    .unwrap_or_default()
            }
            Source::Subscriptions => crate::login::standings(&self.parts.home)
                .into_iter()
                .map(|standing| standing.id)
                .collect(),
            Source::Plans => crate::schedule::Schedules::load(&self.parts.home)
                .map(|schedules| schedules.plans.into_iter().map(|plan| plan.name).collect())
                .unwrap_or_default(),
            Source::Skills => self
                .parts
                .skills
                .iter()
                .map(|(name, _)| name.clone())
                .collect(),
            Source::Roles => std::iter::once("none".to_owned())
                .chain(
                    self.parts
                        .config
                        .agents
                        .list()
                        .iter()
                        .map(|agent| agent.name.clone()),
                )
                .collect(),
            Source::Agents => self
                .crew
                .iter()
                .filter(|mate| mate.hidden)
                .map(|mate| mate.name.clone())
                .collect(),
            Source::Servers => self
                .parts
                .tools
                .servers()
                .list()
                .into_iter()
                .map(|server| server.entry.name)
                .collect(),
        }
    }

    /// Whether ⌃X waits for its second key: the footer names them (T71).
    pub fn chord_waits(&self) -> bool {
        self.chord
    }

    /// A click on the panel (T71): a tab's name turns to it, a list's row is chosen — the tab taking the keys.
    fn click_panel(&mut self, spot: PanelSpot) {
        match spot {
            PanelSpot::Tab(tab) => {
                if tab != self.tab {
                    self.agents_list = None;
                    self.project_todos.keys = false;
                    self.runs.keys = false;
                    self.show_tab(tab);
                }
                self.focus_tab();
            }
            // A click opens the agent as choosing it and ⏎ does (T76) — the finished subagents too.
            PanelSpot::Agent(row) => {
                self.focus_tab();
                self.agents_list = Some(row.clone());
                self.open_agent(row);
            }
            PanelSpot::Todo(pick) => {
                self.focus_tab();
                self.project_todos.chosen = pick;
            }
            PanelSpot::Plan(at) => {
                self.focus_tab();
                self.runs.chosen = at;
                self.runs.opened = None;
                self.runs.deleting = false;
                self.runs.running = false;
            }
            PanelSpot::Plugin(at) => {
                self.focus_tab();
                self.plugin_shelf.choose(at);
            }
        }
    }

    /// What of the panel the last frame drew at a cell, if anything a click takes.
    fn panel_spot(&self, column: u16, row: u16) -> Option<PanelSpot> {
        let at = ratatui::layout::Position::new(column, row);
        self.panel_spots
            .iter()
            .find(|(area, _)| area.contains(at))
            .map(|(_, spot)| spot.clone())
    }

    /// Whether the turn under way was told to stop (Esc): what ends now ends as the owner wanted.
    pub fn stopping(&self) -> bool {
        self.running.as_ref().is_some_and(Cancel::is_cancelled)
    }

    /// What the Agents tab lists: every session of the window with its subagents — or, alone, this one's.
    pub fn agents_listed(&self) -> Vec<crate::agents::Entry> {
        crate::agents::listed(&self.crew, self.seat, self.subs())
    }

    /// This session's subagents as the Agents tab shows them.
    pub fn subs(&self) -> Vec<crate::agents::Sub> {
        let asking = self
            .ask
            .as_ref()
            .and_then(|open| open.request.from.as_deref());
        let cost = |agent: &crate::transcript::Agent| match agent.beside {
            Some(number) => self.sub_prices.cost(&crate::beside::key(number)),
            // Known by its call's id, which a later one may have too: then it is that one's.
            None if !self.transcript.is_latest(agent) => None,
            None => self.sub_prices.cost(&agent.id),
        };
        crate::agents::subs(
            &self.transcript,
            &|number| self.copy_said(number),
            &cost,
            asking,
        )
    }

    /// The Agents tab's rows in their order, those of other windows last.
    fn agent_rows(&self) -> Vec<crate::agents::Row> {
        let listed = self.agents_listed();
        let listed = glut_app::crew::rows(&listed);
        let elsewhere = self.team.iter().filter(|profile| profile.window.is_some());
        listed
            .into_iter()
            .map(|(_, entry)| entry.at.row())
            .chain(elsewhere.map(|profile| crate::agents::Row::Window(profile.address.clone())))
            .collect()
    }

    /// The row the Agents tab's keys stand on: the one chosen, or — gone from the tab (an agent closed or shown) —
    /// the first, so what is lit is what the keys act on.
    pub fn agents_row(&self) -> Option<crate::agents::Row> {
        let chosen = self.agents_list.as_ref()?;
        let rows = self.agent_rows();
        rows.iter()
            .find(|row| *row == chosen)
            .or(rows.first())
            .cloned()
    }

    /// A key while the Agents tab's list has them: ↑↓ (j k) choose among the agents, Enter opens one
    /// ([`Self::open_agent`]), Esc gives the keys back. Any other key gives them back too and is the input's — false: not taken here.
    fn on_agents_list_key(&mut self, key: KeyEvent) -> bool {
        use crate::agents::Row;
        let rows = self.agent_rows();
        // A chord's second key is the chord's: `⌃X A` again hides the panel.
        if self.chord {
            return false;
        }
        let shown = self.panel_stands() && self.tab == Tab::Agents;
        let Some(current) = self.agents_row().filter(|_| shown) else {
            self.agents_list = None;
            return false;
        };
        let chosen = rows.iter().position(|row| *row == current).unwrap_or(0);
        self.agents_rolled = false;
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            // ⌃X starts a chord whose second key decides; another tab's key turns to it — the list lets go.
            if key.code != KeyCode::Char('x') {
                self.agents_list = None;
            }
            return false;
        }
        // A capital comes with Shift, or without it.
        if key.code == KeyCode::Char('X') {
            self.stop_beside();
            return true;
        }
        // Alt and Shift keep their own meanings (Alt+b a word left, Shift+Enter a new line): the input's.
        if !key.modifiers.is_empty() {
            self.agents_list = None;
            return false;
        }
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.agents_list = Some(rows[chosen.saturating_sub(1)].clone())
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.agents_list = Some(rows[(chosen + 1).min(rows.len() - 1)].clone())
            }
            KeyCode::Enter => self.open_agent(rows[chosen].clone()),
            KeyCode::Char('x') => match &rows[chosen] {
                Row::Sub(path) => self.stop_subagent(&path.clone()),
                // A loop's card (T60a): x ends the loop between its rounds too, where Esc reaches only
                // a round under way.
                Row::Mate(id) => {
                    let looping =
                        |mate: &&crate::agents::Mate| mate.id == *id && mate.looping.is_some();
                    if let Some(mate) = self.crew.iter().find(looping) {
                        let name = Some(mate.name.clone());
                        self.pane_request = Some(crate::panes::Request::LoopStop(name));
                    }
                }
                Row::Theirs(..) | Row::Window(_) => {}
            },
            KeyCode::Char('c') => {
                let on = match &rows[chosen] {
                    Row::Sub(path) => (None, path.clone()),
                    Row::Theirs(id, path) => (Some(*id), path.clone()),
                    Row::Mate(_) | Row::Window(_) => return true,
                };
                self.pane_request = Some(crate::panes::Request::GoOn(on.0, on.1));
            }
            KeyCode::Esc => self.agents_list = None,
            _ => {
                self.agents_list = None;
                return false;
            }
        }
        true
    }

    /// An agent of the Agents tab opened: a session that asks shows its question right here, where it is answered; else
    /// one in the background comes forward and one on the screen gets the keys. A subagent shows its steps, an agent of
    /// another window is written to.
    fn open_agent(&mut self, row: crate::agents::Row) {
        use crate::agents::{Doing, Row};
        use crate::panes::Request;
        let of = |id: u64| self.crew.iter().find(|mate| mate.id == id);
        let request = match row {
            Row::Sub(path) => return self.agent_view = Some(crate::agents::View::new(path)),
            Row::Mate(id) => match of(id) {
                Some(mate) if mate.hidden && mate.doing == Doing::Asks => {
                    return self.pane_request = Some(Request::Look(id, None));
                }
                Some(mate) if mate.hidden => Some(Request::Show(mate.name.clone())),
                Some(_) if Some(id) != self.seat => Some(Request::Front(id, None)),
                _ => None,
            },
            Row::Theirs(id, path) if of(id).is_some_and(|mate| mate.hidden) => {
                return self.pane_request = Some(Request::Look(id, Some(path)));
            }
            Row::Theirs(id, path) => Some(Request::Front(id, Some(path))),
            Row::Window(address) => {
                if !self.input.is_empty() {
                    return self.say(tr!(send_input_full, to = address));
                }
                self.input.insert_text(&format!("/send {address} "));
                // In vi's Normal mode the message is to be typed.
                if let Some(vi) = &mut self.vi {
                    vi.starts();
                }
                None
            }
        };
        self.leave_panel();
        self.pane_request = request;
    }

    /// The subagent at `path` as a session of its own (`c` in the Agents tab), with what this one may do; this pane is
    /// `number`.
    ///
    /// # Errors
    ///
    /// Why there is none, for the owner.
    pub fn goes_on_with(
        &mut self,
        path: &[usize],
        number: u8,
    ) -> Result<glut_app::goes_on::GoesOn, String> {
        let Some(known) = self.transcript.ended_agent(path) else {
            let runs = self.transcript.agent(path);
            let runs =
                runs.is_some_and(|agent| agent.state == crate::transcript::ToolState::Running);
            return Err(if runs {
                tr!(subagent_runs_still).to_owned()
            } else {
                tr!(subagent_talk_gone).to_owned()
            });
        };
        let role = self.role.as_deref();
        let mut on = glut_app::goes_on::subagent(
            &self.parts,
            &self.engine,
            &self.session,
            number,
            (role, &self.rules),
            known,
        )?;
        // The session kept knows what was spent up to its last turn alone.
        on.session.budget = self.budget_left();
        Ok(on)
    }

    /// The session of a subagent the owner goes on with, in this new pane: it plays `role` and keeps to `rules`.
    pub fn takes_on(&mut self, session: Session, role: Option<String>, rules: Vec<String>) {
        (self.role, self.rules) = (role, rules);
        self.open(session);
        self.keep();
        self.transcript.note(tr!(subagent_goes_on), Tone::Heed);
    }

    /// Another pane shows this session over itself (T36e): what it asks counts as shown from now, and nothing the owner
    /// left open here stands before it.
    pub fn looked_at(&mut self, path: Option<Vec<usize>>) {
        self.reading = None;
        self.search = None;
        self.agent_view = path.map(crate::agents::View::new);
        self.leave_panel();
        self.shown_again();
    }

    /// x in the Agents tab (T40): the chosen subagent stops, the turn and the others go on. Only one that still runs
    /// and that the turn's run started itself — a nested one ends with its parent.
    fn stop_subagent(&mut self, path: &[usize]) {
        let Some(agent) = self.transcript.agent(path) else {
            return;
        };
        if agent.state != crate::transcript::ToolState::Running {
            return self.transcript.note(tr!(subagent_ended), Tone::Quiet);
        }
        let (id, task) = (agent.id.clone(), agent.task.clone());
        let stopped = path.len() == 1
            && match (agent.beside, &self.beside, &self.running) {
                (Some(number), Some(all), _) => all.stop(number),
                (None, _, Some(cancel)) => cancel.cancel_subagent(&id),
                _ => false,
            };
        if stopped {
            self.transcript.note(
                tr!(subagent_stopping, task = crate::transcript::clean(&task)),
                Tone::Quiet,
            );
        } else {
            self.transcript.note(tr!(subagent_not_alone), Tone::Quiet);
        }
    }

    /// `/agents stop`, X in the Agents tab: every subagent beside the turns stops, the turn goes on.
    fn stop_beside(&mut self) {
        let stopped = self.beside.as_ref().map_or(0, Beside::stop_all);
        self.say(match stopped {
            0 => tr!(beside_none).to_owned(),
            n => crate::texts::t().beside_stopping.of(n as u64),
        });
    }

    /// The turn's second subagent opens the Agents tab (T34), unless the owner closed the panel: on a panel never
    /// opened it opens without being remembered, as the first plan does; a shown panel turns to it unless it shows a
    /// plan under way. The keys stay with the input.
    fn second_agent_opens_tab(&mut self) {
        // Nor under the hands of an owner who has another tab over the stream.
        if self.transcript.agents_this_turn() != 2 || self.panel == Some(false) || self.panel_over()
        {
            return;
        }
        if self.panel.is_none() {
            self.panel = Some(true);
        } else if self.tab == Tab::Plan && !self.todos.is_empty() {
            return;
        }
        // The keys another tab had do not pass to the Agents list unseen: they are the input's again.
        if self.panel_focus && self.tab != Tab::Agents {
            self.leave_panel();
        }
        self.tab = Tab::Agents;
    }

    /// `/agents`: the session's subagents, each under the one that started it; Enter opens one's stream.
    fn agents_picker(&mut self) {
        let found = self.transcript.agents();
        if found.is_empty() {
            return self.transcript.note(tr!(no_subagent_yet), Tone::Quiet);
        }
        let items = found
            .into_iter()
            .map(|(path, agent)| {
                let state = match agent.state {
                    crate::transcript::ToolState::Running => tr!(agent_running),
                    crate::transcript::ToolState::Done => tr!(agent_done),
                    crate::transcript::ToolState::Failed => tr!(agent_stopped),
                    crate::transcript::ToolState::Refused => tr!(agent_refused),
                };
                Item::plain(
                    format!(
                        "{}⬡ {}",
                        "  ".repeat(path.len() - 1),
                        crate::transcript::cut(&crate::transcript::clean(&agent.task), 60)
                    ),
                    state,
                    Pick::Agent(path),
                )
            })
            .collect();
        self.picker = Some(Picker::new(tr!(subagents_title), items, None));
    }

    /// A key in a subagent's view: scroll, open one of its own subagents, or go back one level.
    pub fn on_agent_key(&mut self, key: KeyEvent) {
        let Some(mut view) = self.agent_view.take() else {
            return;
        };
        let nested = self
            .transcript
            .agent(&view.path)
            .map(|agent| agent.stream.agent_blocks())
            .unwrap_or_default();
        match view.key(key, self.overlay_rows, nested.len().min(9)) {
            crate::agents::Step::None => self.agent_view = Some(view),
            crate::agents::Step::Back => {
                view.path.pop();
                if !view.path.is_empty() {
                    self.agent_view = Some(crate::agents::View::new(view.path));
                }
            }
            crate::agents::Step::GoOn => {
                self.pane_request = Some(crate::panes::Request::GoOn(None, view.path.clone()));
                self.agent_view = Some(view);
            }
            crate::agents::Step::Open(number) => {
                let mut path = view.path.clone();
                path.push(nested[number - 1]);
                self.agent_view = Some(crate::agents::View::new(path));
            }
        }
    }

    /// Whether a message delivered now starts a turn at once (T61: an arena's task goes only then, or its clock
    /// would run while it waits).
    pub fn takes_now(&self) -> bool {
        self.steering.is_none() && !self.working() && self.picker.is_none() && self.queue.is_empty()
    }

    /// A message from another pane (T36b), taken as if the owner had typed it here: at once while this pane is
    /// free, else after its turn.
    pub fn deliver(&mut self, text: String) -> Delivered {
        if self.steering.is_some() {
            // A turn: after it, as Tab queues — not after a turn the owner stopped, which waits for Enter.
            self.queue.push(text);
            Delivered::AfterTurn
        } else if self.working() {
            // A compaction, a handoff, a switch: as soon as it is done, as a message typed meanwhile is.
            self.queue.push(text);
            self.send_when_free = true;
            Delivered::WhenFree
        } else if self.picker.is_some() || !self.queue.is_empty() {
            // A list open here, or messages left waiting: neither closed nor jumped — it waits with them.
            self.queue.push(text);
            Delivered::OnEnter
        } else {
            self.send(text);
            Delivered::Now
        }
    }

    /// The way this session's reports go.
    pub fn reports(&self) -> mpsc::UnboundedSender<Report> {
        self.reports.clone()
    }

    /// What this session does as a message comes: what the owner has open here goes before it.
    pub fn stands(&self) -> Stands {
        Stands {
            // A request its subagents still work for is a turn not over yet (#135).
            turn: self.steering.is_some()
                || self.mail.answering.is_some()
                || self.busy == Some(Busy::Looking),
            works: self.working(),
            open: self.picker.is_some() || !self.queue.is_empty(),
        }
    }

    /// Holds another model's message for the owner's Enter, its text shown with `why`.
    pub fn hold(&mut self, message: String, why: Why) {
        let why = held_because(&message, &why);
        let shown = crate::tell::shown(&message).unwrap_or_default();
        let note = self.transcript.blocks.len();
        self.transcript.note(
            format!("{shown}\n— {}", tr!(held_why, why = why)),
            Tone::Heed,
        );
        self.mail.hold(message, note);
    }

    /// After a turn: until when the provider holds its cache, and — pinging — the keeping while the session rests.
    fn keep_warm(
        &mut self,
        answered: bool,
        warm: Option<&glut::Warm>,
        conversation: &[glut::Message],
    ) {
        if self.cache_seen
            && let Some(life) = crate::warm::life(self.cache_mode, &self.engine)
        {
            self.warm_until = Some(Instant::now() + life);
        }
        let keeps = answered && !self.budget_reached();
        self.keeper = None;
        if let Some(warm) = warm.filter(|_| keeps) {
            self.keeper = crate::warm::rest(
                self.cache_mode,
                &self.parts,
                &self.engine,
                warm,
                conversation,
                self.context_used,
                self.reports.clone(),
            );
        }
    }

    /// Whether keys are hidden from the model now (T58).
    fn masking(&self) -> bool {
        self.parts
            .config
            .masks
            .as_ref()
            .is_some_and(glut::masks::Masks::is_on)
    }

    /// The values hidden in the session that goes (T58): the next one numbers its own anew.
    fn forget_masks(&self) {
        if let Some(masks) = &self.parts.config.masks {
            masks.forget();
        }
    }

    /// The cache this session kept is no head of what comes next (another conversation, a compacted one, another
    /// role or mode): its keeping ends, and the footer marks nothing until the provider caches anew.
    fn forget_warm(&mut self) {
        // The tools offered with that head go with it: a side question offers none it may not hold (T57).
        self.side_tools = None;
        self.keeper = None;
        self.warm_until = None;
        self.cache_seen = false;
    }

    /// `/cache ping|1h|off`: how this session keeps its cache from now on, kept for the next start.
    fn set_cache(&mut self, mode: crate::warm::CacheMode) {
        self.cache_mode = mode;
        self.engine
            .model
            .set_cache_hour(mode == crate::warm::CacheMode::Hour);
        if mode == crate::warm::CacheMode::Off {
            self.keeper = None;
        }
        let said = match mode {
            crate::warm::CacheMode::Ping => tr!(cache_ping),
            crate::warm::CacheMode::Hour => tr!(cache_hour),
            crate::warm::CacheMode::Off => tr!(cache_off),
        };
        match prefs::set_cache(&self.parts.home, mode) {
            Ok(()) => self.tell(said),
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// Plays the role `name` from now on (T36c), said in the stream — or none, an all-rounder again.
    pub fn play(&mut self, name: Option<&str>) {
        match self.set_role(name) {
            Ok(()) => {
                let said = match name {
                    Some(name) => tr!(role_played, name = name, about = self.role_said(name)),
                    None => tr!(role_none).to_owned(),
                };
                self.tell(said);
            }
            Err(reason) => self.transcript.note(reason, Tone::Fault),
        }
    }

    /// Sets the role: the agent's prompt joins the system prompt and its `tools` narrow every run of this session
    /// (its subagents' too); its model never counts — the pane keeps its own.
    ///
    /// # Errors
    ///
    /// No agent of that name.
    pub fn set_role(&mut self, name: Option<&str>) -> Result<(), String> {
        self.role = crate::roles::play(&self.parts, name)?;
        // Another role is another system prompt: the kept head is no longer the next turn's.
        self.forget_warm();
        Ok(())
    }

    /// [`Self::set_role`] for a pane that begins with it, or comes back with it: where it cannot — its file is gone —,
    /// the pane only plans, for without the role it might do more than the owner meant.
    pub fn starts_as(&mut self, name: Option<&str>) {
        let Err(reason) = self.set_role(name) else {
            return;
        };
        self.transcript.note(reason, Tone::Fault);
        if let Some(gate) = self.parts.tools.gate() {
            gate.set_mode(Mode::Plan);
        }
        let name = crate::transcript::clean(name.unwrap_or_default());
        self.transcript
            .note(tr!(role_plans, name = name), Tone::Heed);
    }

    /// Where the role `name` comes from and what it lets the pane do, as the owner reads it.
    pub fn role_said(&self, name: &str) -> String {
        crate::roles::said(&self.parts, name)
    }

    /// `⌃X B` (T36e): the role of a new agent in the background — every role, or none.
    fn background_picker(&self) -> Picker {
        let roles: Vec<Item> = self
            .roles_picker()
            .into_items()
            .into_iter()
            .map(|mut item| {
                if let Pick::Role(role) = &item.pick {
                    item.pick = Pick::Pane(crate::panes::Request::Background {
                        name: None,
                        role: role.clone(),
                        place: crate::panes::Place::Ask,
                        task: None,
                        sure: false,
                    });
                }
                item
            })
            .collect();
        Picker::new(tr!(background_role_title), roles, None)
    }

    /// `/role`: the roles to play — Glut's, the owner's and the project's agents — and none.
    fn roles_picker(&self) -> Picker {
        let mut items = vec![Item::plain(
            tr!(all_rounder),
            tr!(all_rounder_detail),
            Pick::Role(None),
        )];
        items.extend(self.parts.config.agents.list().iter().map(|agent| {
            let about: String = glut::permissions::printable(&agent.description)
                .chars()
                .take(120)
                .collect();
            Item::plain(
                agent.name.clone(),
                format!("{about} — {}", self.role_said(&agent.name)),
                Pick::Role(Some(agent.name.clone())),
            )
        }));
        let current = Pick::Role(self.role.clone());
        Picker::new(tr!(role_title), items, Some(&current))
    }

    /// The pane `b` hands the plan to: only where there is no question to which, and a team's stays with its team.
    pub(crate) fn builds_elsewhere(&self) -> Option<u8> {
        let teams = self.plan.as_ref().is_some_and(|plan| plan.team.is_some());
        (self.others.len() == 1 && !teams).then(|| self.others[0])
    }

    /// The plan with its task list as another pane gets it to build (T36b); `None` without a plan.
    pub fn plan_to_build(&self) -> Option<String> {
        Some(self.plan.as_ref()?.to_build(&self.todos))
    }

    /// A turn under way, for the panes' tests.
    #[cfg(test)]
    pub fn working_for_tests(&mut self) {
        self.busy = Some(Busy::Turn);
    }

    /// The pane comes into view again (T36a, `⌃]` or a click): its open question and its open model list count as
    /// shown only from now — a key meant for the other pane never answers what this one asks.
    pub fn shown_again(&mut self) {
        if let Some(open) = &mut self.ask {
            open.opened = Instant::now();
        }
        if let Some(form) = &mut self.form {
            form.opened = Instant::now();
        }
        self.model_pick_opened = Instant::now();
        if let Some(picker) = &mut self.picker {
            picker.opened = Instant::now();
        }
    }

    /// Whether this session waits for the owner's word: the gate's question, the plan's, or the model list a
    /// `glut_file` call opened — what another pane's footer points to (T36a).
    pub fn waits_for_owner(&self) -> bool {
        self.ask.is_some()
            || self.form.is_some()
            || self.picker.as_ref().is_some_and(|picker| picker.asks_model)
    }

    /// Whether the question open is the plan's, with its dialog on the screen.
    pub fn plan_asks(&self) -> bool {
        self.ask
            .as_ref()
            .is_some_and(|open| open.request.tool == glut::planning::EXIT_PLAN)
            && self.plan_view.as_ref().is_some_and(|view| view.asking)
    }

    /// The modes the plan's ask offers, as the owner reads them (build, auto, ask).
    pub fn plan_modes(&self) -> Vec<String> {
        self.ask
            .as_ref()
            .filter(|open| open.request.tool == glut::planning::EXIT_PLAN)
            .map(|open| {
                open.request
                    .scopes
                    .iter()
                    .map(|scope| {
                        Mode::parse(scope).map_or_else(
                            || crate::transcript::clean(scope),
                            |mode| session::mode_label(mode).to_owned(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// A key in the plan's view: while Glut asks it approves (into a mode) or sends the plan back, with a note that
    /// reaches Glut before its next step; else it only scrolls and closes. Keys of the first moment after the ask came
    /// up answer nothing, as on every ask.
    fn on_plan_key(&mut self, key: KeyEvent) {
        let modes = self.plan_modes();
        // As on every ask: no held key, no Ctrl or Alt, nothing before a moment without typing answers.
        if self.plan_asks() {
            if key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            {
                return;
            }
            if let Some(open) = &mut self.ask
                && (key.kind == KeyEventKind::Repeat || open.opened.elapsed() < ASK_SETTLE)
            {
                open.opened = Instant::now();
                return;
            }
        }
        let elsewhere = self.builds_elsewhere();
        let Some(view) = &mut self.plan_view else {
            return;
        };
        let page = self.overlay_rows.saturating_sub(4);
        view.elsewhere = elsewhere;
        let choice = view.key(key, modes.len(), page);
        use crate::plan::{Choice, State};
        let writes = view.note.is_some();
        match choice {
            Choice::None => {
                if let Some(open) = &mut self.ask
                    && !writes
                    && matches!(key.code, KeyCode::Char(_) | KeyCode::Enter)
                {
                    open.opened = Instant::now();
                }
            }
            Choice::Close => self.plan_view = None,
            Choice::Approve(at) => {
                let Some(open) = self.ask.take() else { return };
                let answer = if at == 0 {
                    Answer::Allow
                } else {
                    Answer::AllowWithin(at as u8)
                };
                let _ = open.reply.send(answer);
                self.plan_view = None;
                let mode = modes.get(at).cloned().unwrap_or_else(|| "build".into());
                if mode == "auto" && !session::sandboxed(&self.parts) {
                    self.transcript
                        .note(tr!(plan_auto_unsandboxed), Tone::Fault);
                }
                if let Some(plan) = &mut self.plan {
                    plan.state = State::Approved(mode);
                }
            }
            Choice::BuildElsewhere(pane) => {
                // This pane's model hears why its plan was not approved here, and stays in plan mode.
                let Some(open) = self.ask.take() else { return };
                let _ = open.reply.send(Answer::Deny);
                self.plan_view = None;
                let note = format!(
                    "The owner hands your plan to pane {pane}, where another session builds it. Stay in plan mode \
                     and wait for the owner."
                );
                match &self.steering {
                    Some(inbox) => inbox.send(note),
                    None => self.queue.push(note),
                }
                self.pane_request = Some(crate::panes::Request::Send(crate::team::Send::Plan {
                    to: Some(pane.to_string()),
                }));
            }
            Choice::SendBack(note) => {
                let Some(open) = self.ask.take() else { return };
                let _ = open.reply.send(Answer::Deny);
                self.plan_view = None;
                if let Some(note) = &note {
                    // The note joins the conversation as the owner's word right after the plan's answer.
                    let (message, masked) = glut_app::session::about_plan(&self.parts, note);
                    if let Some(masked) = masked {
                        self.transcript.note(masked, Tone::Heed);
                    }
                    match &self.steering {
                        Some(inbox) => inbox.send(message),
                        None => self.queue.push(message),
                    }
                }
                if let Some(plan) = &mut self.plan {
                    plan.state = State::SentBack(note);
                }
            }
        }
    }

    /// y allows once; 1, 2, 3 for the rest of the session, as far as the card's scope with that number reaches
    /// (`git status --short`, `git status *`, `git *`), a the first of them; n or Esc refuses — plain keys only,
    /// pressed once, and not in the first moment after the card came up: a key typed (or held) for the input must
    /// not answer a question the owner has not read yet, nor Ctrl+A (a key of its own) allow for the whole session.
    ///
    /// Whoever types on without looking answers nothing either: a key that comes too early, is held or says nothing
    /// to the card starts its time anew, so an answer always follows a moment without typing.
    fn on_ask_key(&mut self, key: KeyEvent) {
        let Some(open) = &mut self.ask else { return };
        // T74b: a 🔑 card is read through with ↑↓ — held keys too, they answer nothing —, a page a window less one row
        // so none is passed unseen.
        if open.request.keychain
            && !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            let page = open.window.saturating_sub(1).max(1) as isize;
            let step: isize = match key.code {
                KeyCode::Up => -1,
                KeyCode::Down => 1,
                KeyCode::PageUp => -page,
                KeyCode::PageDown => page,
                _ => 0,
            };
            if step != 0 {
                open.scroll = open.scroll.saturating_add_signed(step);
                return;
            }
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return;
        }
        let too_early = key.kind == KeyEventKind::Repeat || open.opened.elapsed() < ASK_SETTLE;
        let key = match key.code {
            KeyCode::Char(c) if !too_early => glut_app::ask::Key::Char(c),
            KeyCode::Esc if !too_early => glut_app::ask::Key::Escape,
            _ => {
                open.opened = Instant::now();
                return;
            }
        };
        // T74b: a 🔑 card is allowed only once its command was shown to its end.
        if open.request.keychain && glut_app::ask::allows(key) && !open.seen_end() {
            self.say(tr!(ask_read_first));
            return;
        }
        let Some(answer) = glut_app::ask::answer_of(key, open.request.scopes.len()) else {
            open.opened = Instant::now();
            return;
        };
        if let Some(open) = self.ask.take() {
            let _ = open.reply.send(answer);
        }
    }

    /// A server's question comes to the screen (T67): a form or a page as a card, a form asking a secret only told.
    fn open_form(
        &mut self,
        asked: glut::mcp::elicit::Asked,
        reply: tokio::sync::oneshot::Sender<glut::mcp::elicit::Reply>,
    ) {
        if let glut::mcp::elicit::What::Secret { field } = &asked.what {
            self.transcript
                .note(glut_app::forms::secret(&asked.server, field), Tone::Heed);
            let _ = reply.send(glut::mcp::elicit::Reply::Decline);
            return;
        }
        // A chord begun before the card came does not take the first key after it.
        self.chord = false;
        self.form = Some(crate::form::OpenForm::new(asked, reply));
        self.scroll = 0;
    }

    /// The owner's keys on a server's card: only once it settled, as on the gate's.
    fn on_form_key(&mut self, key: KeyEvent) {
        use crate::form::Step;
        use glut::mcp::elicit::{Reply, What};
        let Some(form) = &mut self.form else { return };
        if form.opened.elapsed() < ASK_SETTLE && form.answers(key) {
            // Typed on for the input: the card's time starts anew.
            form.opened = Instant::now();
            return;
        }
        let (began, on_send) = (form.armed(), form.on_send());
        let step = form.key(key);
        if (!began && form.armed()) || (!on_send && form.on_send()) {
            // What answers counts anew from here: an Enter pressed twice sends nothing.
            form.opened = Instant::now();
        }
        match step {
            Step::Nothing => form.opened = Instant::now(),
            Step::Filled => {}
            Step::Answered(reply) => {
                if let Some(form) = self.form.take() {
                    self.answer_form(form, reply);
                }
            }
            Step::Open => {
                let Some(form) = self.form.take() else { return };
                let What::Page { url, .. } = &form.asked.what else {
                    return;
                };
                let (said, tone) = glut_app::forms::open_page(&form.asked.server, url);
                self.transcript.note(said, tone);
                form.answer(Reply::Accept(serde_json::Map::new()));
            }
        }
    }

    /// Sends the owner's answer to the server and says what went: never the values, which are the owner's.
    fn answer_form(&mut self, form: crate::form::OpenForm, reply: glut::mcp::elicit::Reply) {
        // What came of a goal's card, the goal says.
        let note = (form.asked.server != glut_app::goal::ASKER)
            .then(|| glut_app::forms::answered(&form.asked.server, &reply));
        form.answer(reply);
        if let Some(note) = note {
            self.transcript.note(note, Tone::Quiet);
        }
    }

    /// Ctrl+C: closes a picker, clears the input, else stops the turn, else quits on a second press.
    fn interrupt(&mut self) {
        if let Some(open) = self.ask.take() {
            let _ = open.reply.send(Answer::Deny);
        }
        if let Some(form) = self.form.take() {
            self.answer_form(form, glut::mcp::elicit::Reply::Cancel);
        }
        // The plan's dialog answered no with it: it goes, and the plan stands as sent back.
        if self.plan_view.as_ref().is_some_and(|view| view.asking) {
            self.plan_view = None;
            if let Some(plan) = &mut self.plan {
                plan.state = crate::plan::State::SentBack(None);
            }
        }
        if self.picker.take().is_some() || self.help.take().is_some() {
            return;
        }
        if !self.input.is_empty() {
            self.input.clear();
            return;
        }
        if let Some(cancel) = &self.running {
            cancel.cancel();
            return;
        }
        if self.is_looked_at() {
            self.pane_request = Some(crate::panes::Request::Goal("pause".to_owned()));
            return;
        }
        match self.quit_armed {
            Some(at) if at.elapsed() < QUIT_WINDOW => self.quit = true,
            _ => {
                self.quit_armed = Some(Instant::now());
                self.transcript.note(tr!(quit_again), Tone::Quiet);
            }
        }
    }

    fn page(&self) -> isize {
        self.stream_height.saturating_sub(2).max(1) as isize
    }

    /// The place in the stream under the screen's cell; `None` outside the stream's rows.
    fn point_at(&self, column: u16, row: u16) -> Option<Point> {
        let (_, _, line) = self.rows.iter().find(|(at, _, _)| *at == row)?;
        Some(Point {
            line: *line,
            col: usize::from(column.saturating_sub(self.stream_x)),
        })
    }

    /// The left button moves held down: the selection follows, and the stream scrolls when the pointer leaves it at
    /// its top or bottom.
    fn drag(&mut self, column: u16, row: u16) {
        let Some((anchor, width)) = self.press else {
            return;
        };
        if width != self.stream_layout {
            self.press = None;
            return;
        }
        let (Some(first), Some(last)) = (self.rows.first().copied(), self.rows.last().copied())
        else {
            return;
        };
        let head = if row < first.0 {
            self.scroll_by(1);
            Point {
                line: first.2,
                col: 0,
            }
        } else if row > last.0 {
            self.scroll_by(-1);
            Point {
                line: last.2,
                col: usize::MAX,
            }
        } else {
            match self.point_at(column, row) {
                Some(point) => point,
                None => return,
            }
        };
        self.selection = Some(Selection {
            anchor,
            head,
            width: self.stream_layout,
        });
    }

    /// The left button is let go: a drag copies what it selected, a click (no drag) folds or unfolds the block.
    fn release(&mut self, row: u16) {
        let Some((press, _)) = self.press.take() else {
            return;
        };
        match self.selection {
            Some(selection) if !selection.is_empty() => {
                let text = select::selected_text(&selection, &self.stream_lines_text());
                if text.is_empty() {
                    return;
                }
                self.copy_text(&text);
            }
            _ => {
                self.selection = None;
                if let Some(&(_, block, line)) = self
                    .rows
                    .iter()
                    .find(|(at, _, line)| *at == row && *line == press.line)
                {
                    // A subagent's tile opens its own stream, a message with an image the image; any other block
                    // folds or unfolds.
                    if matches!(
                        self.transcript.blocks.get(block).map(|b| &b.kind),
                        Some(crate::transcript::Kind::Agent(_))
                    ) {
                        self.agent_view = Some(crate::agents::View::new(vec![block]));
                    } else if let Some(image) = self.image_of(block) {
                        self.picture_view = Some(image);
                    } else if self.is_answers_words(block, line) {
                        // Only its drawings turn to their source.
                    } else {
                        self.transcript.toggle(block);
                    }
                }
            }
        }
    }

    /// Whether `line` of the stream, in `block`, is an answer's own words rather than a drawing in it.
    fn is_answers_words(&mut self, block: usize, line: usize) -> bool {
        let (width, thinking) = (self.stream_layout, self.transcript.thinking);
        let before = self.transcript.blocks.iter_mut().take(block);
        let first: usize = before.map(|block| block.lines(width, thinking).len()).sum();
        let Some(block) = self.transcript.blocks.get(block) else {
            return false;
        };
        matches!(block.kind, crate::transcript::Kind::Answer { .. })
            && !block.draws_at(line.saturating_sub(first))
    }

    /// The number the next image gets: on from every image the session and the input hold.
    fn next_image(&self) -> u32 {
        self.first_to_send()
            .max(self.input.most_image() + 1)
            .max(self.images_given + 1)
    }

    /// The number the first image of the next message sent gets: on from every image the conversation holds and
    /// every one sent before.
    fn first_to_send(&self) -> u32 {
        self.conversation
            .iter()
            .flat_map(|message| &message.images)
            .map(|image| image.number)
            .max()
            .unwrap_or(0)
            .max(self.images_sent)
            + 1
    }

    /// `⌃V` (T45): the clipboard's image kept and into the message.
    fn attach_clipboard(&mut self) {
        let read = Box::new(crate::pictures::from_clipboard);
        self.attach_beside(vec![Read::Image(None, read)]);
    }

    /// Files pasted or dropped (T45), images or documents among them: those are read, kept and into the message in the
    /// order they came, the others are named in it.
    fn attach_files(&mut self, paths: &[std::path::PathBuf]) {
        let mut others = String::new();
        let mut reads = Vec::new();
        for path in paths {
            if glut_app::pasted::is_document(path) {
                let path = path.clone();
                reads.push(Read::Document { path, named: false });
            } else if glut_app::pasted::is_image(path) {
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let path = path.clone();
                let read = Box::new(move || glut::images::read_file(&path));
                reads.push(Read::Image(Some(name), read));
            } else {
                others.push_str(&glut_app::pasted::mention(path, &self.parts.config.cwd));
            }
        }
        if !others.is_empty() {
            self.name_in_input(&others);
        }
        self.attach_beside(reads);
    }

    /// Puts `mention` into the message at the cursor, a word of its own.
    fn name_in_input(&mut self, mention: &str) {
        if !self.input.at_word_start() {
            self.input.insert(' ');
        }
        self.input.insert_text(mention);
    }

    /// What `reads` give, kept on threads of their own (T47): the clipboard's program, the decoder and a plugin take
    /// longer than a frame may wait. Each is told of in its turn, and one that takes too long as unread, so the message
    /// that waits for it can go. An image is numbered as it comes into the input.
    fn attach_beside(&mut self, mut reads: Vec<Read>) {
        self.attaching += reads.len();
        let reports = self.reports.clone();
        let (parts, images) = (Arc::clone(&self.parts), self.engine.images);
        std::thread::spawn(move || {
            while !reads.is_empty() {
                let some = reads.drain(..reads.len().min(READ_AT_ONCE));
                let some: Vec<_> = some.map(|read| read.begin(&parts, images)).collect();
                let until = Instant::now() + READING_MOST;
                for (told, late) in some {
                    let left = until.saturating_duration_since(Instant::now());
                    let _ = reports.send(told.recv_timeout(left).unwrap_or(late));
                }
            }
        });
    }

    /// What was read beside the screen lands at the cursor now, no key involved: a selection made meanwhile would no
    /// longer fit its text.
    fn attaches_one(&mut self) {
        self.input_selection = None;
        self.input_keyed = false;
        self.attaching = self.attaching.saturating_sub(1);
    }

    /// The conversation goes on with the documents `kept`, and with those a message begun before it names.
    fn documents_are(&mut self, kept: Vec<glut::documents::Given>) {
        let documents = self.parts.tools.documents();
        let had = documents.list();
        documents.set(kept);
        let names = given::comes_along(&self.input.text(), had, documents);
        if names.iter().any(|(was, is)| was != is) {
            self.input.rewrites(|line| given::renamed(line, &names));
        }
    }

    /// A document looked at beside the screen came: its name into the message, unless that is there, and what it is.
    fn document_taken(&mut self, mut taken: Taken, named: bool) {
        self.attaches_one();
        if !named {
            taken = taken.given_to(&self.parts);
            self.name_in_input(&taken.mention);
            self.refresh_paths();
            self.session.documents = self.parts.tools.documents().list();
        }
        let (says, tone) = taken.said(self.engine.model_name());
        self.transcript.note(says, tone);
    }

    /// An image read beside the screen came: into the message, or why not.
    fn attached(&mut self, name: Option<String>, kept: Result<glut::images::Image, String>) {
        self.attaches_one();
        let mut image = match kept {
            Ok(image) => image,
            Err(reason) => {
                match name {
                    None => self.say(reason),
                    Some(_) => self.transcript.note(reason, Tone::Fault),
                }
                return;
            }
        };
        image.number = self.next_image();
        self.images_given = image.number;
        let said = image.label();
        self.input.attach(image);
        if self.engine.images == Some(false) {
            self.transcript.note(
                tr!(image_unseen, image = said, model = self.engine.model_name()),
                Tone::Heed,
            );
        } else if let Some(name) = name {
            self.say(tr!(
                image_attached_named,
                name = crate::transcript::clean(&name),
                image = said
            ));
        } else {
            self.say(tr!(image_attached, image = said));
        }
    }

    /// The image a block of the stream is (T46).
    fn image_of(&self, block: usize) -> Option<glut::images::Image> {
        match &self.transcript.blocks.get(block)?.kind {
            crate::transcript::Kind::Picture(image) => Some(image.clone()),
            _ => None,
        }
    }

    /// Where among the stream's images `shown` stands, counted from 0, and all of them.
    pub fn pictures_around(
        &self,
        shown: &glut::images::Image,
    ) -> (usize, Vec<&glut::images::Image>) {
        let images = self
            .transcript
            .blocks
            .iter()
            .filter_map(|block| match &block.kind {
                crate::transcript::Kind::Picture(image) => Some(image),
                _ => None,
            });
        let images: Vec<_> = images.collect();
        let at = images.iter().position(|image| *image == shown);
        (at.unwrap_or_default(), images)
    }

    /// The next image of the stream whole, or the one before.
    fn turn_picture(&mut self, forward: bool) {
        let Some(shown) = &self.picture_view else {
            return;
        };
        let (at, images) = self.pictures_around(shown);
        let to = if forward {
            at.checked_add(1)
        } else {
            at.checked_sub(1)
        };
        if let Some(image) = to.and_then(|to| images.get(to)) {
            self.picture_view = Some((*image).clone());
        }
    }

    /// A key while an image is shown whole: ⎋ closes it, ← → show the one before and after, `o` opens it in the
    /// system's viewer.
    fn on_picture_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.picture_view = None,
            KeyCode::Left | KeyCode::PageUp => self.turn_picture(false),
            KeyCode::Right | KeyCode::PageDown => self.turn_picture(true),
            KeyCode::Char('o') => {
                let Some(image) = self.picture_view.clone() else {
                    return;
                };
                let said = if glut::images::kept_media(&image.path).is_some() {
                    crate::pictures::open(&image.path).map(|()| tr!(image_opens, n = image.number))
                } else {
                    Err(tr!(image_not_kept, n = image.number))
                };
                match said {
                    Ok(said) | Err(said) => self.say(said),
                }
            }
            _ => {}
        }
    }

    /// `text` onto the clipboard, the footer saying how much.
    fn copy_text(&mut self, text: &str) {
        let count = text.chars().count();
        match select::copy(text) {
            Ok(Copied::System) => self.say(crate::texts::t().copied.of(count as u64)),
            Ok(Copied::Terminal) => self.say(format!(
                "{} ({})",
                crate::texts::t().copied.of(count as u64),
                tr!(through_terminal)
            )),
            Err(reason) => self.say(reason),
        }
    }

    /// `⌃X ↑` (TUI9a): the reading mode on the stream's last block.
    fn start_reading(&mut self) {
        let Some(last) = self.transcript.blocks.len().checked_sub(1) else {
            return self.say(tr!(nothing_to_read));
        };
        self.selection = None;
        self.search = None;
        self.leave_panel();
        self.reading = Some(Reading {
            block: last,
            jump: true,
        });
        // The last block may draw nothing (a thought while thoughts are off): the nearest one that draws.
        self.read_step(0);
    }

    /// Moves the reading mode's choice `by` blocks — over those that draw nothing — and lets the stream follow.
    fn read_step(&mut self, by: isize) {
        let (width, thinking) = (self.stream_layout, self.transcript.thinking);
        let count = self.transcript.blocks.len();
        let Some(reading) = &mut self.reading else {
            return;
        };
        if count == 0 {
            self.reading = None;
            return;
        }
        let mut drawn = |at: usize| !self.transcript.blocks[at].lines(width, thinking).is_empty();
        let from = reading.block.min(count - 1);
        // Upwards for a choice that only has to draw (`by` 0): the stream's end is where it starts.
        let back = by <= 0;
        let mut at = from;
        let mut left = by.unsigned_abs();
        loop {
            if left == 0 && drawn(at) {
                break;
            }
            let next = if back {
                at.checked_sub(1)
            } else {
                (at + 1 < count).then_some(at + 1)
            };
            let Some(next) = next else {
                break;
            };
            at = next;
            if drawn(at) {
                left = left.saturating_sub(1);
            }
        }
        // Past the last block that draws: the choice stays where it was.
        if !drawn(at) {
            at = from;
        }
        reading.block = at;
        reading.jump = true;
    }

    /// A key in the reading mode: ↑↓ (k j) a block, g G (Home End) the ends, ⏎ or Space folds it (a subagent's tile
    /// opens its stream), c copies it, / searches, PgUp PgDn scroll, Esc back to the input — no key types.
    ///
    /// A key with ⌃ or ⌥, an F key or ⇧⇥ goes on as ever (false: not taken here) — ⌃B, ⌃G, F3 still work.
    fn on_reading_key(&mut self, key: KeyEvent) -> bool {
        let count = self.transcript.blocks.len();
        let Some(chosen) = self
            .reading
            .map(|reading| reading.block.min(count.saturating_sub(1)))
        else {
            return false;
        };
        if count == 0 {
            self.reading = None;
            return false;
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            || matches!(key.code, KeyCode::F(_) | KeyCode::BackTab)
        {
            return false;
        }
        // A held key folds once.
        if key.kind == KeyEventKind::Repeat
            && matches!(key.code, KeyCode::Enter | KeyCode::Char(' '))
        {
            return true;
        }
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.read_step(-1),
            KeyCode::Down | KeyCode::Char('j') => self.read_step(1),
            KeyCode::Home | KeyCode::Char('g') => {
                self.reading = Some(Reading {
                    block: 0,
                    jump: true,
                });
                self.read_step(0);
            }
            KeyCode::End | KeyCode::Char('G') => {
                self.reading = Some(Reading {
                    block: count - 1,
                    jump: true,
                });
                self.read_step(0);
            }
            KeyCode::PageUp => self.scroll_by(self.page()),
            KeyCode::PageDown => self.scroll_by(-self.page()),
            KeyCode::Enter | KeyCode::Char(' ') => {
                if matches!(
                    self.transcript.blocks[chosen].kind,
                    crate::transcript::Kind::Agent(_)
                ) {
                    self.agent_view = Some(crate::agents::View::new(vec![chosen]));
                } else if let Some(image) = self.image_of(chosen) {
                    // A picture shows whole (T46).
                    self.picture_view = Some(image);
                } else {
                    self.transcript.toggle(chosen);
                    if let Some(reading) = &mut self.reading {
                        reading.jump = true;
                    }
                }
            }
            KeyCode::Char('c') => {
                let text = self.transcript.blocks[chosen].kind.copied();
                self.copy_text(&text);
            }
            KeyCode::Char('/') => {
                self.reading = None;
                self.search = Some(Search::default());
            }
            KeyCode::Esc => self.reading = None,
            _ => {}
        }
        true
    }

    /// Whether the conversation is read block by block with nothing over it.
    pub fn reads_on(&self) -> bool {
        self.reading.is_some()
            && self.picker.is_none()
            && self.help.is_none()
            && self.keys_sheet.is_none()
            && !self.review.open
            && self.plan_view.is_none()
            && self.agent_view.is_none()
            && self.picture_view.is_none()
    }

    /// `⌃X ⇥` (TUI9a): the side panel takes the keys — opened first if it is hidden —, or gives them back.
    fn focus_panel(&mut self) {
        if self.panel_focus {
            return self.leave_panel();
        }
        self.search = None;
        self.reading = None;
        if self.panel_fits && self.panel != Some(true) {
            self.toggle_panel();
        }
        self.panel_focus = true;
        self.key_the_tab();
    }

    /// The panel gives the keys back to the input.
    fn leave_panel(&mut self) {
        self.panel_focus = false;
        self.agents_list = None;
        self.project_todos.keys = false;
        self.runs.keys = false;
        self.plugin_shelf.keys = false;
        self.plugin_shelf.editing = None;
    }

    /// The shown tab's list takes the keys where it has one (Agents, To-dos).
    fn key_the_tab(&mut self) {
        if self.tab == Tab::Agents && self.agents_list.is_none() {
            self.agents_list = self.agent_rows().into_iter().next();
        }
        if self.tab == Tab::Todos && !self.project_todos.keys {
            self.project_todos.refresh(&self.parts.config.cwd);
            self.project_todos.keys = true;
        }
        if self.tab == Tab::Runs && !self.runs.keys {
            self.runs.refresh(&self.parts.home);
            self.runs.keys = self.runs.len() > 0;
        }
        if self.tab == Tab::Plugins && !self.plugin_shelf.keys {
            self.plugins_refresh();
            self.plugin_shelf.keys = self.plugin_shelf.takes_keys();
        }
    }

    /// A key while the panel has them: ←→ the tabs, Esc back to the input, the rest the tab's — its list's (Agents,
    /// To-dos) or its scrolling. A key with ⌃ or ⌥ goes on as ever, and a key the tab does not use gives the keys back
    /// and is the input's (T71: the owner types on after a tab's key) — false: not taken here.
    fn on_panel_key(&mut self, key: KeyEvent) -> bool {
        const TABS: [Tab; 8] = [
            Tab::Plan,
            Tab::Gate,
            Tab::Meter,
            Tab::Agents,
            Tab::Todos,
            Tab::Runs,
            Tab::Plugins,
            Tab::Keys,
        ];
        if !self.panel_stands() {
            self.leave_panel();
            return false;
        }
        // A search opened meanwhile (⌃F) has the keys, Esc closing it.
        if self.search.is_some() {
            return false;
        }
        if self.chord {
            return false;
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            // A tab's key and ⌃X keep the panel's keys for what they do; any other edits the input or moves on.
            let tabs = key.modifiers == KeyModifiers::CONTROL
                && matches!(key.code, KeyCode::Char('b' | 'g' | 'n' | 'k' | 'y' | 'x'));
            if !tabs {
                self.leave_panel();
            }
            return false;
        }
        let page = self.stream_height.saturating_sub(4).max(1);
        // Letters are the input's, a word begun with h or k must not turn the tab: only the arrows move here.
        match key.code {
            // A field of a plugin's page being typed into keeps its keys: the arrows turn no tab under it.
            KeyCode::Left | KeyCode::Right if self.plugin_shelf.editing.is_some() => return true,
            KeyCode::Left | KeyCode::Right if key.modifiers.is_empty() => {
                let at = TABS.iter().position(|tab| *tab == self.tab).unwrap_or(0);
                let next = if key.code == KeyCode::Left {
                    (at + TABS.len() - 1) % TABS.len()
                } else {
                    (at + 1) % TABS.len()
                };
                self.agents_list = None;
                self.project_todos.keys = false;
                self.runs.keys = false;
                self.plugin_shelf.keys = false;
                self.show_tab(TABS[next]);
                self.key_the_tab();
                return true;
            }
            // What lies open on the Runs tab closes first: its question, an opened plan (T71's rule for Esc).
            KeyCode::Esc if self.tab == Tab::Runs && self.runs.back() => return true,
            KeyCode::Esc if self.tab == Tab::Plugins && self.plugin_shelf.back() => return true,
            KeyCode::Esc => {
                self.leave_panel();
                return true;
            }
            _ => {}
        }
        match self.tab {
            Tab::Agents | Tab::Todos => {
                self.key_the_tab();
                let taken = if self.tab == Tab::Agents {
                    self.agents_list.is_some() && self.on_agents_list_key(key)
                } else {
                    self.on_todos_key(key)
                };
                let keyed = if self.tab == Tab::Agents {
                    self.agents_list.is_some()
                } else {
                    self.project_todos.keys
                };
                if !taken || !keyed {
                    // A key the list did not take, or one that gave the keys away on purpose (`a` writes `/todo `
                    // into the input): the panel lets go too, and a key not taken is the input's.
                    self.leave_panel();
                }
                return taken;
            }
            Tab::Runs => {
                self.key_the_tab();
                let taken = self.on_runs_key(key);
                if !taken || !self.runs.keys {
                    self.leave_panel();
                }
                return taken;
            }
            Tab::Plugins => {
                self.key_the_tab();
                let taken = self.on_plugins_key(key);
                if !taken || !self.plugin_shelf.keys {
                    self.leave_panel();
                }
                return taken;
            }
            Tab::Keys | Tab::Plan | Tab::Gate | Tab::Meter => {
                let scroll = if self.tab == Tab::Keys {
                    &mut self.keys_scroll
                } else {
                    &mut self.panel_scroll
                };
                match key.code {
                    KeyCode::Up => *scroll = scroll.saturating_sub(1),
                    KeyCode::Down => *scroll = scroll.saturating_add(1),
                    KeyCode::PageUp => *scroll = scroll.saturating_sub(page),
                    KeyCode::PageDown => *scroll = scroll.saturating_add(page),
                    _ => {
                        self.leave_panel();
                        return false;
                    }
                }
            }
        }
        true
    }

    /// The whole stream laid out at `width`, as the terminal's scrollback gets it: folded as the screen shows it.
    pub fn stream_at(&mut self, width: u16) -> Vec<ratatui::text::Line<'static>> {
        let thinking = self.transcript.thinking;
        self.transcript
            .blocks
            .iter_mut()
            .fold(Vec::new(), |mut lines, block| {
                // A picture in the terminal's scrollback is its line: neither blank cells nor half blocks (T46).
                match &block.kind {
                    crate::transcript::Kind::Picture(image) => {
                        lines.push(ratatui::text::Line::from(format!("  {}", image.label())));
                    }
                    _ => lines.extend(block.lines_in_words(width, thinking)),
                }
                lines
            })
    }

    /// Every line of the stream as text, at the width it was last drawn: what a selection copies from.
    pub fn stream_lines_text(&mut self) -> Vec<String> {
        let (width, thinking) = (self.stream_layout, self.transcript.thinking);
        self.transcript
            .blocks
            .iter_mut()
            .flat_map(|block| {
                let picture = matches!(block.kind, crate::transcript::Kind::Picture(_));
                let last = block.lines(width, thinking).len().saturating_sub(1);
                let draws: Vec<bool> = (0..=last).map(|at| block.is_blank_at(at)).collect();
                let lines = block.lines(width, thinking);
                lines
                    .iter()
                    .enumerate()
                    // A picture's rows copy as nothing, its line as itself (T46).
                    .map(|(at, line)| {
                        if (picture && at < last) || draws[at] {
                            String::new()
                        } else {
                            select::text_of(line)
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// ⏎ opens the sign-in's address in the browser or lets the project's server start, Esc leaves it — plain keys, not
    /// in the first moment, as a question's.
    fn on_opening_key(&mut self, key: KeyEvent) {
        let Some(opening) = &mut self.opening else {
            return;
        };
        if key.kind == KeyEventKind::Repeat
            || key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            || opening.opened.elapsed() < ASK_SETTLE
        {
            opening.opened = Instant::now();
            return;
        }
        match key.code {
            KeyCode::Enter => match self.opening.take().map(|opening| opening.what) {
                Some(crate::mcp::Opens::Address(address)) => {
                    let opened = glut::mcp::oauth::open_in_browser(&address);
                    let said = if opened {
                        tr!(mcp_browser_opened)
                    } else {
                        tr!(mcp_open_failed)
                    };
                    self.transcript.note(said, Tone::Quiet);
                }
                Some(crate::mcp::Opens::Server(asked)) => {
                    crate::mcp::allow(
                        crate::mcp::Reach::of(&self.parts),
                        asked,
                        self.reports.clone(),
                    );
                }
                None => {}
            },
            KeyCode::Esc => {
                let said = match self.opening.take().map(|opening| opening.what) {
                    Some(crate::mcp::Opens::Server(asked)) => {
                        tr!(mcp_allow_left, name = asked.entry.name)
                    }
                    _ => tr!(mcp_open_left).to_owned(),
                };
                self.transcript.note(said, Tone::Quiet);
            }
            // Typed on for the input: the card's time starts anew.
            _ => opening.opened = Instant::now(),
        }
    }

    /// `/mcp` and its words (T56).
    fn mcp_command(&mut self, rest: &str) {
        let (verb, args) = rest.split_once(' ').unwrap_or((rest, ""));
        let args = args.trim();
        let (name, more) = args.split_once(' ').unwrap_or((args, ""));
        let reach = crate::mcp::Reach::of(&self.parts);
        let reports = self.reports.clone();
        match verb {
            "" | "list" => self
                .transcript
                .note(crate::mcp::listing(self.parts.tools.servers()), Tone::Quiet),
            "login" if !name.is_empty() && !more.trim().is_empty() => {
                // The address the browser ended on, pasted back (over SSH) to the sign-in that waits for it.
                match self.mcp_waiting.remove(name) {
                    Some((_, paste)) => {
                        let _ = paste.send(more.trim().to_owned());
                    }
                    None => self
                        .transcript
                        .note(tr!(mcp_no_waiting, name = name), Tone::Quiet),
                }
            }
            "login" if !name.is_empty() => {
                crate::mcp::login(reach, name, reports);
            }
            "logout" if !name.is_empty() => crate::mcp::logout(reach, name, reports),
            "add" if !args.is_empty() => crate::mcp::add(reach, args, reports),
            "restart" if !name.is_empty() => crate::mcp::restart(reach, name, reports),
            "allow" if !name.is_empty() => match crate::mcp::asking(&reach, name) {
                Ok(asked) => {
                    let lines = asked.lines().join("\n  ");
                    let warns = asked.warns().map(|warns| format!("\n{warns}"));
                    let warns = warns.unwrap_or_default();
                    self.transcript
                        .note(format!("{}\n  {lines}{warns}", asked.says()), Tone::Heed);
                    self.opening = Some(crate::mcp::Opening {
                        what: crate::mcp::Opens::Server(asked),
                        opened: Instant::now(),
                    });
                }
                Err(reason) => self.transcript.note(reason, Tone::Quiet),
            },
            "remove" if !name.is_empty() => crate::mcp::remove(reach, name, reports),
            _ => self.transcript.note(tr!(mcp_usage), Tone::Quiet),
        }
    }

    /// What a `/mcp` command came to.
    fn mcp_step(&mut self, step: crate::mcp::Step) {
        use crate::mcp::{Secret, SecretFor, Step};
        match step {
            Step::Note(text, tone) => self.transcript.note(text, tone),
            Step::AskToken { name, host, .. } => {
                self.secret = Some(Secret {
                    prompt: tr!(secret_token, name = name, host = host),
                    typed: String::new(),
                    purpose: SecretFor::Token { name },
                    opened: Instant::now(),
                });
            }
            Step::AskClientSecret { name, client } => {
                self.secret = Some(Secret {
                    prompt: tr!(secret_client, id = client),
                    typed: String::new(),
                    purpose: SecretFor::ClientSecret { name },
                    opened: Instant::now(),
                });
            }
            Step::Open { address } => {
                // The address is the stream's last word: in sight before a key opens it.
                self.scroll = 0;
                self.opening = Some(crate::mcp::Opening {
                    what: crate::mcp::Opens::Address(address),
                    opened: Instant::now(),
                });
            }
            // The note beside it says so.
            Step::Stands { .. } => {}
            Step::Waiting {
                name, id, paste, ..
            } => {
                self.mcp_waiting.insert(name, (id, paste));
            }
            Step::Ended { name, id } => {
                if self
                    .mcp_waiting
                    .get(&name)
                    .is_some_and(|(newest, _)| *newest == id)
                {
                    self.mcp_waiting.remove(&name);
                }
            }
        }
    }

    /// `/provider key [id]` (T70): a provider's key changed alone. The key is asked for hidden; a provider that signs
    /// in, needs none or takes its key from its environment variable right now is told so instead.
    fn provider_key(&mut self, id: &str) {
        if self.parts.fixed_engine {
            return self.transcript.note(tr!(model_locked), Tone::Fault);
        }
        let providers = match Providers::load(&self.parts.home) {
            Ok(providers) => providers,
            Err(err) => {
                return self
                    .transcript
                    .note(tr!(key_error, reason = err.to_string()), Tone::Fault);
            }
        };
        let asked = (!id.is_empty()).then_some(id);
        match glut::providers::key_change(&providers, asked, |name| std::env::var(name).ok()) {
            Ok(glut::providers::KeyChange::Asked { id, account }) => {
                self.secret = Some(crate::mcp::Secret {
                    // The account names the host the key goes to: an entry moved elsewhere shows it.
                    prompt: tr!(secret_provider_key, id = crate::transcript::clean(&account)),
                    typed: String::new(),
                    purpose: crate::mcp::SecretFor::Key { id, account },
                    opened: Instant::now(),
                });
            }
            Ok(glut::providers::KeyChange::SignedIn(id)) => {
                self.transcript.note(tr!(key_sign_in, id = id), Tone::Quiet)
            }
            Ok(glut::providers::KeyChange::NotNeeded(id)) => self
                .transcript
                .note(tr!(key_no_key_needed, id = id), Tone::Quiet),
            Ok(glut::providers::KeyChange::Env { id, name }) => self
                .transcript
                .note(tr!(key_env_now, id = id, name = name), Tone::Quiet),
            Err(reason) => self
                .transcript
                .note(crate::transcript::clean(&reason), Tone::Fault),
        }
    }

    /// What `/provider key` came to (T70).
    fn key_step(&mut self, step: crate::key::Step) {
        use crate::key::Step;
        match step {
            Step::Note(text, tone) => self.transcript.note(text, tone),
            Step::Ask { reason, answer } => {
                self.transcript.note(
                    tr!(key_check_failed, reason = crate::transcript::clean(&reason)),
                    Tone::Fault,
                );
                self.key_answer = Some(answer);
                // The old key is the one selected: a stray ⏎ keeps what works.
                let items = vec![
                    Item::plain(tr!(key_keep_new), "", Pick::KeyKeep(true)),
                    Item::plain(tr!(key_keep_old), "", Pick::KeyKeep(false)),
                ];
                self.picker = Some(
                    Picker::new(tr!(key_ask_title), items, Some(&Pick::KeyKeep(false))).guarded(),
                );
            }
            Step::Kept { id, kept: false } => self
                .transcript
                .note(tr!(key_kept_old, id = id), Tone::Quiet),
            Step::Kept { id, kept: true } => {
                self.transcript.note(tr!(key_changed, id = id), Tone::Fine);
                // At once (Q2): the engine is built again as `/provider` does, so the next turn sends the new key.
                if id != self.engine.provider {
                    return;
                }
                if self.working() {
                    self.key_switch = Some(id.clone());
                    return self
                        .transcript
                        .note(tr!(key_next_turn, id = id), Tone::Quiet);
                }
                let model = self.engine.model_name().to_owned();
                self.switch(Some(id), Some(model), Some(self.engine.endpoint.effort));
            }
        }
    }

    /// The owner's word on keeping a new key that did not check out (T70).
    fn answer_key(&mut self, keep: bool) {
        if let Some(answer) = self.key_answer.take() {
            let _ = answer.send(keep);
        }
    }

    /// `/login [provider] [address]` (PV4): the subscriptions with how each stands, Enter signing in or out; with a
    /// provider, its sign-in at once; with an address after it, the one the browser ended on, pasted back to the
    /// sign-in that waits (over SSH).
    /// A subscription chosen, from the list or as `/login <id>`: signed in, it asks whether to sign out — a second
    /// sign-in would only wait for a browser and then report a failure the sign-in it has does not suffer; else it
    /// signs in. A key's sign-in has no sign-out: it signs in again for a new key.
    fn login(&mut self, id: String) {
        let signed = crate::login::standings(&self.parts.home)
            .into_iter()
            .any(|standing| standing.id == id && standing.who.is_some());
        if signed {
            // A sign-out revokes at the provider: asked once more, never on one stray ⏎.
            let items = vec![
                Item::plain(tr!(login_sign_out_yes), "", Pick::Logout(id.clone())),
                Item::plain(tr!(login_sign_out_no), "", Pick::Shown),
            ];
            self.picker = Some(Picker::new(tr!(login_sign_out_title, id = id), items, None));
        } else {
            crate::login::sign_in(&self.parts.home, id, self.reports.clone());
        }
    }

    fn login_command(&mut self, rest: &str) {
        let (id, more) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        if !more.trim().is_empty() {
            return match self.mcp_waiting.remove(&crate::login::waiting_key(id)) {
                Some((_, paste)) => {
                    let _ = paste.send(more.trim().to_owned());
                }
                None => self
                    .transcript
                    .note(tr!(login_no_waiting, id = id), Tone::Quiet),
            };
        }
        if !id.is_empty() {
            return self.login(id.to_owned());
        }
        let items: Vec<Item> = crate::login::standings(&self.parts.home)
            .into_iter()
            .map(|standing| {
                let detail = match (&standing.who, standing.key) {
                    (_, Some(true)) => tr!(login_state_key).to_owned(),
                    (_, Some(false)) => tr!(login_state_no_key).to_owned(),
                    (Some(who), None) => tr!(login_state_in, who = crate::transcript::clean(who)),
                    (None, None) => tr!(login_state_out).to_owned(),
                };
                Item::plain(standing.id.clone(), detail, Pick::Login(standing.id))
            })
            .collect();
        self.picker = Some(Picker::new(tr!(login_title), items, None));
    }

    /// The hidden entry's keys: typed, never shown; ⏎ hands it on, Esc gives it up. It came up while the owner may
    /// have been typing — a key in its first moment, or one held, is the input's, never the secret's.
    fn on_secret_key(&mut self, key: KeyEvent) {
        let Some(secret) = &mut self.secret else {
            return;
        };
        if key.kind == KeyEventKind::Repeat || secret.opened.elapsed() < ASK_SETTLE {
            // The first moment ends once the owner stopped typing for the input.
            if secret.typed.is_empty() {
                secret.opened = Instant::now();
            }
            return;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => {
                self.secret = None;
                self.transcript.note(tr!(secret_none), Tone::Quiet);
            }
            KeyCode::Enter => {
                if let Some(secret) = self.secret.take() {
                    match secret.purpose {
                        // A provider's new key (T70) is checked and kept beside the screen, never by the MCP code.
                        crate::mcp::SecretFor::Key { id, account } => crate::key::change(
                            &self.parts.home,
                            id,
                            account,
                            secret.typed,
                            self.reports.clone(),
                        ),
                        purpose => {
                            crate::mcp::secret_given(
                                crate::mcp::Reach::of(&self.parts),
                                purpose,
                                secret.typed,
                                self.reports.clone(),
                            );
                        }
                    }
                }
            }
            KeyCode::Backspace => {
                secret.typed.pop();
            }
            KeyCode::Char('u') if ctrl => secret.typed.clear(),
            KeyCode::Char(c) if !ctrl => secret.typed.push(c),
            _ => {}
        }
    }

    /// A key while the search is open: typed text searches, Enter or ↑ goes to the match above, Shift+Enter or ↓ to
    /// the one below, PgUp/PgDn scroll, Esc closes it.
    fn on_search_key(&mut self, key: KeyEvent) {
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::PageUp => return self.scroll_by(self.page()),
            KeyCode::PageDown => return self.scroll_by(-self.page()),
            _ => {}
        }
        let Some(search) = &mut self.search else {
            return;
        };
        match key.code {
            KeyCode::Esc => self.search = None,
            KeyCode::Enter if shift => search.step(1),
            KeyCode::Down => search.step(1),
            KeyCode::Enter | KeyCode::Up => search.step(-1),
            KeyCode::Backspace => {
                search.query.pop();
                search.fresh = true;
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                search.query.push(c);
                search.fresh = true;
            }
            _ => {}
        }
    }

    /// Drawings came, or who draws is another one: every answer is laid out as it stands now, and whoever scrolled up
    /// keeps the line they read at the top.
    pub fn touch_drawings(&mut self, fresh: &[crate::diagrams::Fresh]) {
        for side in self.side.iter_mut().chain(&mut self.last_side) {
            for fresh in fresh {
                side.stream.touch_drawings(*fresh);
            }
        }
        let top = self.rows.first().map(|(_, _, line)| *line);
        match top.filter(|_| self.scroll > 0) {
            Some(top) => {
                let width = self.stream_layout;
                let top = self.transcript.touch_drawings_at(fresh, top, width);
                let blocks = self.transcript.blocks.iter_mut();
                let thinking = self.transcript.thinking;
                let total: usize = blocks.map(|block| block.lines(width, thinking).len()).sum();
                self.scroll = total.saturating_sub(top + self.stream_height);
            }
            None => fresh
                .iter()
                .for_each(|fresh| self.transcript.touch_drawings(*fresh)),
        }
    }

    fn scroll_by(&mut self, lines: isize) {
        let most = self.stream_lines.saturating_sub(self.stream_height);
        self.scroll = self.scroll.saturating_add_signed(lines).min(most);
    }
}

/// The picker of the steps that changed files (`/steps`, T13), newest first: a step's change, or the files back to
/// before it. `None`: the session keeps no snapshots.
fn steps_picker(steps: Option<Vec<crate::said::Step>>) -> Picker {
    let Some(steps) = steps else {
        return Picker::new(tr!(steps_no_snapshots), Vec::new(), None);
    };
    let items: Vec<Item> = steps
        .into_iter()
        .map(|step| {
            Item::plain(
                tr!(
                    step_of,
                    turn = step.turn,
                    prompt = crate::transcript::clean(&step.prompt)
                ),
                step.commit,
                Pick::Step {
                    run: step.run,
                    turn: step.turn,
                },
            )
        })
        .collect();
    let title = if items.is_empty() {
        tr!(steps_none)
    } else {
        tr!(steps_title)
    };
    Picker::new(title, items, None)
}

/// What to do with a step of `/steps`.
fn step_do(run: String, turn: u32) -> Picker {
    let items = vec![
        Item::plain(
            tr!(step_show),
            tr!(step_show_detail),
            Pick::StepDo {
                run: run.clone(),
                turn,
                restore: false,
            },
        ),
        Item::plain(
            tr!(step_restore),
            tr!(step_restore_detail),
            Pick::StepDo {
                run,
                turn,
                restore: true,
            },
        ),
    ];
    Picker::new(tr!(step_title, turn = turn), items, None)
}

/// How soon a second Esc opens rewind.
const DOUBLE_ESC: Duration = Duration::from_millis(600);

/// How long a walk of the folder stands for its files.
const FILES_FRESH: Duration = Duration::from_secs(60);

/// How long a toast stays in the key line.
const TOAST_FOR: Duration = Duration::from_secs(3);

/// The reading mode's choice: a block of the stream, and whether the stream still has to scroll to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    pub block: usize,
    pub jump: bool,
}

/// The search in the stream (Ctrl+F): what is looked for, where it stands, which match is shown.

#[derive(Debug, Default)]
pub struct Search {
    pub query: String,
    /// Each match: the stream's line and its columns; made by the frame, which has the stream's lines.
    pub matches: Vec<(usize, usize, usize)>,
    /// The match shown, an index into `matches`.
    pub current: Option<usize>,
    /// The query changed: the frame finds the matches anew and goes to the last one (the newest).
    pub fresh: bool,
    /// The frame scrolls the shown match into view.
    pub jump: bool,
    /// What the matches were found for: the query, and how many layouts of blocks there had been
    /// ([`crate::transcript::layouts`]) — found again only when one of them changed (T47), not at every frame.
    pub searched: Option<(String, u64)>,
}

impl Search {
    /// One match up (`-1`, older) or down (`1`, newer), going round at the ends.
    fn step(&mut self, by: isize) {
        if self.matches.is_empty() {
            return;
        }
        let count = self.matches.len() as isize;
        let at = self.current.map_or(count - 1, |at| at as isize);
        self.current = Some((at + by).rem_euclid(count) as usize);
        self.jump = true;
    }
}

/// Glut's own colours and the app's themes, the one in use chosen; a light theme says it wants a light terminal.
fn theme_picker() -> Picker {
    let items = crate::theme::all()
        .map(|palette| {
            // Glut colours the text, never the terminal's background: a light theme reads on a light terminal.
            let detail = match palette.name {
                "glut" => tr!(source_glut),
                "catppuccin-latte" | "github-light" | "paper" => tr!(theme_light),
                _ => tr!(theme_axiomata),
            };
            Item::plain(palette.name, detail, Pick::Theme(palette.name.to_owned()))
        })
        .collect();
    let current = Pick::Theme(crate::theme::c().name.to_owned());
    Picker::new(tr!(theme_title), items, Some(&current))
}

/// Glut's languages, each by its own name, the one read now marked (T48).
fn language_picker() -> Picker {
    let now = glut::lang::current();
    let items = glut::lang::Lang::ALL
        .into_iter()
        .map(|lang| {
            let detail = if lang == now {
                format!("{} · {}", lang.code(), tr!(language_now))
            } else {
                lang.code().to_owned()
            };
            Item::plain(lang.name(), detail, Pick::Language(lang))
        })
        .collect();
    Picker::new(tr!(language_title), items, Some(&Pick::Language(now)))
}

/// The effort levels, and "the provider's default".
fn effort_picker(current: Option<Effort>) -> Picker {
    let mut items = vec![Item::plain(
        tr!(effort_default),
        tr!(effort_default_detail),
        Pick::Effort(None),
    )];
    items.extend(
        Effort::ALL
            .iter()
            .map(|effort| Item::plain(effort.to_string(), "", Pick::Effort(Some(*effort)))),
    );
    Picker::new(tr!(effort_title), items, Some(&Pick::Effort(current)))
}

/// The editors on the `PATH`, the one in use named in the title.
fn editor_picker(current: Option<String>) -> Picker {
    let items = prefs::installed_editors()
        .into_iter()
        .map(|(program, command)| Item::plain(program, command, Pick::Editor(command.into())))
        .collect();
    let now = current.as_deref().unwrap_or(tr!(meter_none_yet));
    // `{file}` and `{line}` stand in the title as `/editor` takes them: filled with themselves.
    let title = tr!(editor_title, now = now, file = "{file}", line = "{line}");
    Picker::new(title, items, current.map(Pick::Editor).as_ref())
}

/// Whether `prompt` is one of the owner's messages of `conversation` already.
fn told(conversation: &[Message], prompt: &str) -> bool {
    conversation.iter().any(|message| {
        message.role == glut::model::Role::User && message.content.as_deref() == Some(prompt)
    })
}

/// Whether command `name` (with `rest`) waits while Glut works: what changes the model, the conversation or the
/// window the turn counts with.
fn waits(name: &str, rest: &str) -> bool {
    matches!(
        name,
        "compact" | "clear" | "handoff" | "resume" | "init" | "skill"
    ) || (name == "context" && !rest.is_empty())
}

/// How long the providers' ids read for a completion stand before they are read again.
const PROVIDERS_KEPT: Duration = Duration::from_secs(3);

/// A key as the owner reads it on the keyboard: a letter as its capital, the rest by its sign or name.
fn key_name(key: KeyEvent) -> String {
    let mut held = String::new();
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        held.push('⌃');
    }
    if key.modifiers.contains(KeyModifiers::ALT) {
        held.push('⌥');
    }
    let name = match key.code {
        KeyCode::Char(' ') => "Space".into(),
        KeyCode::Char(c) => c.to_uppercase().collect(),
        KeyCode::Enter => "⏎".into(),
        KeyCode::Backspace => "⌫".into(),
        KeyCode::Delete => "⌦".into(),
        KeyCode::Down => "↓".into(),
        KeyCode::Left => "←".into(),
        KeyCode::Right => "→".into(),
        KeyCode::BackTab => "⇧⇥".into(),
        KeyCode::F(n) => format!("F{n}"),
        other => format!("{other:?}"),
    };
    held + &name
}

/// Whether `key` goes on with a selection in the input: ⇧ with ←→ or Home/End, nothing else held (T71).
fn extends_selection(key: KeyEvent) -> bool {
    key.modifiers == KeyModifiers::SHIFT
        && matches!(
            key.code,
            KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End
        )
}

/// Why `message` waits, as the owner reads it here.
fn held_because(message: &str, why: &Why) -> String {
    let from = || {
        let from = crate::tell::from_window(message).unwrap_or_default();
        crate::transcript::clean(from)
    };
    match (why, crate::tell::from(message)) {
        (Why::Answer, _) => tr!(held_answer).to_owned(),
        (Why::WiderNow, _) => tr!(held_wider).to_owned(),
        (Why::Wider(_) | Why::Often | Why::Open | Why::Unfinished, Some(pane)) => {
            tr!(held_enter, pane = pane)
        }
        (Why::Mode { theirs, ours }, _) => tr!(
            held_window_mode,
            from = from(),
            theirs = session::mode_label_of(theirs),
            ours = session::mode_label(*ours)
        ),
        (Why::Wider(_), None) => tr!(held_window_wider, from = from()),
        (Why::Open | Why::Unfinished, None) => tr!(held_window_open, from = from()),
        (Why::Often, None) => tr!(held_window_chain, from = from()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use glut::RunOutcome;

    /// T91: a rename's diffs answer together — an edited one is no yes and keeps the card, an accept in any answers the
    /// rename.
    #[tokio::test]
    async fn a_renames_tabs_answer_together_and_an_edited_one_is_no_yes() {
        let (mut app, _reports) = app();
        let (reply, mut answer) = oneshot::channel();
        app.on_report(Report::Ask(
            AskRequest {
                tool: "lsp".into(),
                target: "rename a → b".into(),
                scopes: Vec::new(),
                from: None,
                plugin: None,
                keychain: false,
                unsandboxed: false,
                note: None,
            },
            reply,
        ));
        let number = app.asked;
        app.ide.stands_for_tests(number, &["r-1", "r-2"], None);
        app.on_report(Report::EditorDiff(
            "r-2".into(),
            crate::ide::Outcome::Accepted(Some("changed".into())),
        ));
        assert!(
            app.ask.is_some(),
            "the owner's lines are no yes to a rename"
        );
        assert!(answer.try_recv().is_err());
        app.ide.stands_for_tests(number, &["r-4", "r-5"], None);
        app.on_report(Report::EditorDiff(
            "r-5".into(),
            crate::ide::Outcome::Accepted(None),
        ));
        assert!(app.ask.is_none());
        assert_eq!(answer.try_recv().ok(), Some(Answer::Allow));
    }

    fn app() -> (App, mpsc::UnboundedReceiver<Report>) {
        let (parts, engine) = session::for_tests();
        let (send, receive) = mpsc::unbounded_channel();
        (App::new(Arc::new(parts), engine, send), receive)
    }

    fn key(code: KeyCode, modifiers: KeyModifiers) -> TermEvent {
        TermEvent::Key(KeyEvent::new(code, modifiers))
    }

    #[tokio::test]
    async fn held_messages_of_the_same_words_are_let_in_each_under_its_own_note() {
        let (mut app, _reports) = app();
        let message = crate::tell::wrapped(2, "build it all");
        // A model's text that reads like the head of another held note takes no note but its own.
        let forged = crate::tell::wrapped(2, "build it all\n— held: x");
        for text in [&message, &forged, &message] {
            app.hold(text.clone(), Why::Often);
        }
        let notes = |app: &App| -> Vec<String> {
            app.transcript
                .blocks
                .iter()
                .filter_map(|block| match &block.kind {
                    crate::transcript::Kind::Note { text, .. } if text.contains("build it all") => {
                        Some(text.clone())
                    }
                    _ => None,
                })
                .collect()
        };
        app.mail.settles();
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        let after = notes(&app);
        assert_eq!(after.len(), 3, "none shown twice: {after:?}");
        assert!(
            after[0].ends_with("you let it in"),
            "the first let in is the first held: {after:?}"
        );
        assert!(
            after[1].contains("held: x\n— held") && after[2].contains("— held"),
            "{after:?}"
        );
    }

    /// `⌃X A`: the Agents tab (TUI9a; ⌃A is the line's start).
    fn agents_key(app: &mut App) {
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Char('a'), KeyModifiers::NONE));
    }

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> TermEvent {
        TermEvent::Mouse(crossterm::event::MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    }

    /// One frame on an 80 × 24 screen, as the terminal would draw it.
    fn drawn(app: &mut App) -> ratatui::Terminal<ratatui::backend::TestBackend> {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| crate::view::draw(frame, app))
            .unwrap();
        terminal
    }

    #[test]
    fn a_drag_in_the_input_selects_its_text_and_a_click_moves_the_cursor() {
        let (mut app, _reports) = app();
        type_text(&mut app, "hello world");
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 20)).unwrap();
        terminal
            .draw(|frame| crate::view::draw(frame, &mut app))
            .unwrap();
        let (area, _, _) = app.input_spot.expect("the input was drawn");
        // The text starts after the input's mark, two cells in.
        let x = area.x + 2;
        app.on_terminal(mouse(
            MouseEventKind::Down(MouseButton::Left),
            x + 6,
            area.y,
        ));
        app.on_terminal(mouse(
            MouseEventKind::Drag(MouseButton::Left),
            x + 11,
            area.y,
        ));
        let (from, to) = app.input_selection.expect("a selection");
        assert_eq!(app.input.text_between(from, to), "world");
        terminal
            .draw(|frame| crate::view::draw(frame, &mut app))
            .unwrap();
        // A key lets it go; a click without a drag puts the cursor there.
        app.on_terminal(key(KeyCode::End, KeyModifiers::NONE));
        assert!(app.input_selection.is_none());
        app.on_terminal(mouse(
            MouseEventKind::Down(MouseButton::Left),
            x + 5,
            area.y,
        ));
        app.on_terminal(mouse(MouseEventKind::Up(MouseButton::Left), x + 5, area.y));
        assert_eq!((app.input.row, app.input.col), (0, 5));
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn what_the_vi_mode_marks_is_lit_and_its_mode_named() {
        let (mut app, _reports) = app();
        type_text(&mut app, "one two");
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::SHIFT));
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::SHIFT));
        type_text(&mut app, "three");
        app.set_vi(true);
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        type_text(&mut app, "gg0wvjj");
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 20)).unwrap();
        terminal
            .draw(|frame| crate::view::draw(frame, &mut app))
            .unwrap();
        let (area, _, _) = app.input_spot.expect("the input was drawn");
        let buffer = terminal.backend().buffer();
        let lit = |row: u16| -> String {
            let cells = (area.x..area.right()).map(|x| &buffer[(x, area.y + row)]);
            cells
                .filter(|cell| cell.modifier.contains(ratatui::style::Modifier::REVERSED))
                .map(|cell| cell.symbol())
                .collect()
        };
        assert_eq!([lit(0), lit(1), lit(2)], ["two", " ", "three"]);
        let drawn: String = buffer.content().iter().map(|cell| cell.symbol()).collect();
        assert!(drawn.contains("VISUAL"), "{drawn}");
        // ⎋ lets it go, the next one is the app's; the message sent starts the next in Insert mode.
        type_text(&mut app, "d");
        assert_eq!(app.input.text(), "one ");
        assert!(app.vi.as_ref().is_some_and(crate::vi::Vi::commands));
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    /// The app with the vi mode on, `words` written, in Normal mode.
    fn in_vi(words: &str) -> (App, mpsc::UnboundedReceiver<Report>) {
        let (mut app, reports) = app();
        app.set_vi(true);
        type_text(&mut app, words);
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.vi_commands());
        (app, reports)
    }

    #[test]
    fn what_no_vi_command_changes_in_normal_mode_u_brings_back() {
        let shift = KeyModifiers::SHIFT;
        let (alt, ctrl) = (KeyModifiers::ALT, KeyModifiers::CONTROL);
        for (code, held, wanted) in [
            (KeyCode::Backspace, alt, "two"),
            (KeyCode::Enter, shift, "one \ntwo"),
            (KeyCode::Enter, alt, "one \ntwo"),
            (KeyCode::Char('j'), ctrl, "one \ntwo"),
        ] {
            let (mut app, _reports) = in_vi("one two");
            type_text(&mut app, "xu0w");
            app.on_terminal(key(code, held));
            assert_eq!(app.input.text(), wanted, "{code:?}");
            type_text(&mut app, "u");
            assert_eq!(app.input.text(), "one two", "{code:?} and u");
            let _ = std::fs::remove_dir_all(&app.parts.home);
        }
        // A paste, in Visual mode over what is marked.
        let (mut app, _reports) = in_vi("one two");
        type_text(&mut app, "0w");
        app.on_terminal(TermEvent::Paste("and ".into()));
        assert_eq!(app.input.text(), "one and two");
        type_text(&mut app, "u0ve");
        app.on_terminal(TermEvent::Paste("NEW".into()));
        assert_eq!(app.input.text(), "NEW two");
        assert!(app.vi_commands());
        type_text(&mut app, "u");
        assert_eq!(app.input.text(), "one two");
        // What ⇧ selected.
        type_text(&mut app, "0");
        app.on_terminal(key(KeyCode::Right, shift));
        app.on_terminal(key(KeyCode::Right, shift));
        app.on_terminal(key(KeyCode::Backspace, KeyModifiers::NONE));
        assert_eq!(app.input.text(), "e two");
        type_text(&mut app, "u");
        assert_eq!(app.input.text(), "one two");
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn in_vis_normal_mode_nothing_is_typed_and_no_list_opens() {
        let (none, alt) = (KeyModifiers::NONE, KeyModifiers::ALT);
        let (mut app, _reports) = in_vi("one two");
        app.on_terminal(key(KeyCode::Tab, none));
        app.on_terminal(key(KeyCode::Char('x'), alt));
        app.on_terminal(key(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert_eq!(app.input.text(), "one two");
        app.on_terminal(key(KeyCode::Char('b'), alt));
        type_text(&mut app, "D");
        assert_eq!(app.input.text(), "one ", "⌥B goes back a word as ever");
        // `:w` and Enter send nothing, and say why.
        type_text(&mut app, ":w");
        app.on_terminal(key(KeyCode::Enter, none));
        assert_eq!((app.input.text().as_str(), app.working()), ("one ", false));
        assert_eq!(
            app.toast.as_ref().map(|(said, _)| said.as_str()),
            Some(tr!(vim_no_line))
        );
        // A list is the writer's; ⌃[ is Esc by its other name.
        type_text(&mut app, "cc/th");
        assert!(!app.suggestions().is_empty());
        app.on_terminal(key(KeyCode::Char('['), KeyModifiers::CONTROL));
        assert!(app.vi_commands() && app.suggestions().is_empty());
        type_text(&mut app, "a");
        assert!(!app.suggestions().is_empty());
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn shift_selects_in_the_input_and_a_key_acts_on_the_selection() {
        let (mut app, _reports) = app();
        type_text(&mut app, "hello world");
        let shift = KeyModifiers::SHIFT;
        for _ in 0..5 {
            app.on_terminal(key(KeyCode::Left, shift));
        }
        let (from, to) = app.input_selection.expect("a selection");
        assert_eq!(app.input.text_between(from, to), "world");
        // Esc leaves it alone; a typed character replaces it.
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.input_selection.is_some(), "Esc keeps the selection");
        // ⌥B moves by a word: it lets the selection go and deletes nothing.
        app.on_terminal(key(KeyCode::Char('b'), KeyModifiers::ALT));
        assert_eq!(app.input.text(), "hello world");
        assert!(app.input_selection.is_none());
        app.on_terminal(key(KeyCode::End, KeyModifiers::NONE));
        for _ in 0..5 {
            app.on_terminal(key(KeyCode::Left, shift));
        }
        app.on_terminal(key(KeyCode::Char('W'), shift));
        assert_eq!(app.input.text(), "hello W");

        // ⇧Home reaches the start of the whole input, ⌫ deletes what it selected.
        app.on_terminal(key(KeyCode::Enter, shift));
        type_text(&mut app, "next");
        app.on_terminal(key(KeyCode::Left, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Home, shift));
        app.on_terminal(key(KeyCode::Backspace, KeyModifiers::NONE));
        assert_eq!(app.input.text(), "t");
        assert!(app.input_selection.is_none());

        // → lets a selection go at its right edge, without moving past it.
        type_text(&mut app, "abc");
        app.on_terminal(key(KeyCode::Home, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::End, shift));
        app.on_terminal(key(KeyCode::Right, KeyModifiers::NONE));
        assert!(app.input_selection.is_none());
        assert_eq!(app.input.cursor(), app.input.last_place());
        // A paste over a selection replaces it.
        app.on_terminal(key(KeyCode::Home, shift));
        app.on_terminal(TermEvent::Paste("new".into()));
        assert_eq!(app.input.text(), "new");
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn a_commands_values_open_a_list_tab_takes_one_and_the_next_place_shows_faintly() {
        let (mut app, _reports) = app();
        // Several themes begin so: the list; ⇥ completes what they share, then takes the chosen one.
        type_text(&mut app, "/theme catppuccin-m");
        let listing = app.paths.clone().expect("the themes that fit");
        assert_eq!(listing.values.as_deref(), Some("/theme"));
        assert_eq!(listing.entries.len(), 2, "macchiato and mocha");
        app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.input.text(), "/theme catppuccin-mocha ");
        // One fit: no list, ⇥ completes it.
        app.input.clear();
        type_text(&mut app, "/theme tok");
        assert!(app.paths.is_none());
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.input.text(), "/theme tokyo-night ");
        // Nothing begun: ⇥ shows them all.
        app.input.clear();
        type_text(&mut app, "/theme ");
        assert!(app.paths.is_none());
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(
            app.paths.as_ref().map(|listing| listing.entries.len()),
            Some(14)
        );
        // The one word the place takes, nothing begun: ⇥ takes it, as one background agent at `/show `.
        app.input.clear();
        type_text(&mut app, "/export html ");
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.input.text(), "/export html full ");
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn esc_closes_the_command_list_and_the_path_list_without_stopping_the_turn() {
        let (mut app, _reports) = app();
        type_text(&mut app, "/mo");
        assert!(!app.suggestions().is_empty());
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.suggestions().is_empty(), "Esc closed the list");
        assert!(app.last_esc.is_none(), "and armed no rewind");
        app.on_terminal(key(KeyCode::Backspace, KeyModifiers::NONE));
        type_text(&mut app, "o");
        assert!(
            !app.suggestions().is_empty(),
            "a changed text brings it back, the same text typed again too"
        );
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn the_footer_carries_the_status_and_the_keys_tab_reads_with_its_legend() {
        let (mut app, _reports) = app();
        app.separators = crate::footer::Separators::Plain;
        app.cost = Some(0.0123);
        app.panel = Some(true);
        app.tab = Tab::Keys;
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(130, 30)).unwrap();
        terminal
            .draw(|frame| crate::view::draw(frame, &mut app))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let row = |y: u16| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol().to_owned())
                .collect::<String>()
        };
        let screen: Vec<String> = (0..buffer.area.height).map(row).collect();
        if std::env::var_os("GLUT_SHOW_SCREEN").is_some() {
            println!("{}", screen.join("\n"));
        }
        let footer = screen.last().unwrap();
        assert!(
            footer.contains(app.engine.model_name())
                && footer.contains("ctx ")
                && footer.contains("$0.0123"),
            "{footer}"
        );
        assert!(!screen[0].contains("ctx "), "the header no longer counts");
        assert!(
            screen.iter().any(|row| row.contains("⌃ Ctrl · ⇧ Shift")),
            "the legend heads the sheet"
        );
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn a_drag_selects_the_text_under_it_and_lets_go_on_esc() {
        let (mut app, _reports) = app();
        app.transcript
            .push(crate::transcript::Kind::Owner("hello".into()));
        app.transcript.note("alpha beta gamma", Tone::Quiet);
        app.transcript.note("second line", Tone::Quiet);
        drawn(&mut app);
        let (row, _, _) = *app.rows.iter().rev().nth(1).unwrap();
        app.on_terminal(mouse(MouseEventKind::Down(MouseButton::Left), 2, row));
        app.on_terminal(mouse(MouseEventKind::Drag(MouseButton::Left), 6, row + 1));
        drawn(&mut app);
        let selection = app.selection.unwrap();
        assert_eq!(
            select::selected_text(&selection, &app.stream_lines_text()),
            "alpha beta gamma\n· secon"
        );
        let buffer = drawn(&mut app).backend().buffer().clone();
        let reversed = ratatui::style::Modifier::REVERSED;
        assert!(
            buffer[(3, row)].modifier.contains(reversed),
            "the selection shows"
        );
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.selection.is_none());
    }

    #[test]
    fn search_finds_the_newest_match_first_and_steps_up_and_down() {
        let (mut app, _reports) = app();
        for at in 0..3 {
            app.transcript.note(format!("needle {at}"), Tone::Quiet);
        }
        drawn(&mut app);
        app.on_terminal(key(KeyCode::Char('f'), KeyModifiers::CONTROL));
        for c in "NEEDLE".chars() {
            app.on_terminal(key(KeyCode::Char(c), KeyModifiers::SHIFT));
        }
        drawn(&mut app);
        let search = app.search.as_ref().unwrap();
        assert_eq!(search.matches.len(), 3, "in any case");
        assert_eq!(search.current, Some(2), "the newest first");
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.search.as_ref().unwrap().current,
            Some(1),
            "Enter: the one above"
        );
        app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(
            app.search.as_ref().unwrap().current,
            Some(0),
            "round at the end"
        );
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.search.is_none());
        assert!(
            app.input.is_empty(),
            "the search typed nothing into the input"
        );
    }

    #[test]
    fn the_search_jumps_to_a_match_far_above_and_shows_it() {
        let (mut app, _reports) = app();
        for at in 0..200 {
            let text = if at == 5 {
                "the needle".to_owned()
            } else {
                format!("line {at}")
            };
            app.transcript.note(text, Tone::Quiet);
        }
        drawn(&mut app);
        app.on_terminal(key(KeyCode::Char('f'), KeyModifiers::CONTROL));
        for c in "needle".chars() {
            app.on_terminal(key(KeyCode::Char(c), KeyModifiers::NONE));
        }
        drawn(&mut app);
        drawn(&mut app);
        assert!(!app.rows.is_empty(), "the stream is drawn, not blank");
        assert!(
            app.rows.iter().any(|(_, _, line)| *line == 5),
            "the match is on the screen"
        );
        app.on_terminal(TermEvent::Paste("x".into()));
        assert_eq!(
            app.search.as_ref().unwrap().query,
            "needlex",
            "a paste goes to the search"
        );
        assert!(app.input.is_empty());
    }

    #[test]
    fn ctrl_k_keeps_the_keys_in_the_panel_or_shows_them_over_a_narrow_stream_only_to_read() {
        let (mut app, _reports) = app();
        app.panel_fits = true;
        app.on_terminal(key(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert_eq!((app.panel, app.tab), (Some(true), Tab::Keys));
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::NONE));
        assert_eq!(
            app.input.text(),
            "x",
            "the tab takes no key: the input types"
        );
        app.on_terminal(key(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert_eq!(app.panel, Some(false), "Ctrl+K again hides the panel");
        app.panel_fits = false;
        app.on_terminal(key(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert_eq!(app.keys_sheet, Some(0));
        app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Char('y'), KeyModifiers::NONE));
        assert_eq!(app.keys_sheet, Some(1));
        assert_eq!(app.input.text(), "x", "nothing typed through the sheet");
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.keys_sheet, None);
        // q closes it too, as every view only to read (T71).
        app.on_terminal(key(KeyCode::Char('k'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Char('q'), KeyModifiers::NONE));
        assert_eq!((app.keys_sheet, app.input.text()), (None, "x".to_owned()));
    }

    #[test]
    fn a_tabs_key_gives_it_the_keys_a_click_turns_to_a_tab_and_ctrl_x_names_its_keys() {
        let (mut app, _reports) = app();
        wide_screen(&mut app);
        // ⌃G opens the Gate tab with the keys: ↓ scrolls it, a letter goes back to the input and is typed.
        app.on_terminal(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
        assert!(app.panel_focus && app.tab == Tab::Gate);
        wide_screen(&mut app);
        app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.panel_scroll, 1);
        type_text(&mut app, "hi");
        assert!(!app.panel_focus);
        assert_eq!(app.input.text(), "hi", "h turns no tab: it is typed");
        // A paste and an editing key give the keys back as well.
        app.on_terminal(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
        assert!(app.panel_focus);
        app.on_terminal(TermEvent::Paste("!".into()));
        assert!(!app.panel_focus);
        app.on_terminal(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Char('a'), KeyModifiers::CONTROL));
        assert!(!app.panel_focus);
        app.on_terminal(key(KeyCode::Char('e'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Backspace, KeyModifiers::NONE));
        assert_eq!(app.input.text(), "hi");
        // A click on a tab's name turns to it, with the keys.
        wide_screen(&mut app);
        let (spot, _) = app
            .panel_spots
            .iter()
            .find(|(_, spot)| *spot == PanelSpot::Tab(Tab::Meter))
            .cloned()
            .expect("the Meter tab's name was drawn");
        app.on_terminal(mouse(
            MouseEventKind::Down(MouseButton::Left),
            spot.x,
            spot.y,
        ));
        assert!(app.panel_focus && app.tab == Tab::Meter);
        let screen = wide_screen(&mut app);
        assert!(screen.contains(crate::texts::t().tab_names[2]), "{screen}");
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        // ⌃X names its second keys while it waits; one it does not know says so.
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        let screen = wide_screen(&mut app);
        for (key, does) in [("2", "split"), ("M", "meter"), ("L", "plan"), ("⇥", "keys")] {
            assert!(
                screen.contains(&format!(" {key}   {does}")),
                "{key}: {screen}"
            );
        }
        // Each tab has its letter there, those with a key of their own too.
        app.on_terminal(key(KeyCode::Char('g'), KeyModifiers::NONE));
        assert!(app.tab == Tab::Gate && !wide_screen(&mut app).contains(" ⌃X ─"));
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Char('z'), KeyModifiers::NONE));
        assert_eq!(app.toast(), Some("⌃X Z does nothing — ⌃K lists the keys"));
        assert_eq!(app.input.text(), "hi", "and types nothing");
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[tokio::test]
    async fn a_resting_session_keeps_its_cache_warm_until_a_turn_or_off_and_the_reads_are_counted()
    {
        let (mut app, _reports) = app();
        let done = |warm: Option<glut::Warm>| {
            Report::Done(
                RunOutcome {
                    reason: FinishReason::Answered,
                    answer: Some("ok".into()),
                    turns: 1,
                    usage: Usage::default(),
                    refusals: 0,
                    warm,
                    prepared: None,
                },
                vec![glut::Message::user("hi"), glut::Message::user("ok")],
            )
        };
        let warm = glut::Warm {
            length: 1,
            tools: Vec::new(),
        };
        app.on_report(done(Some(warm.clone())));
        assert!(app.keeper.is_some(), "pinging by default");
        assert!(
            app.warm_until.is_none() && !app.cache_seen,
            "no mark before the provider said it caches"
        );
        app.on_report(Report::Warmed(Ok(Usage {
            input_tokens: 9000,
            cached_input_tokens: 8900,
            output_tokens: 0,
        })));
        assert!(app.cache_seen && app.warm_until.is_some_and(|until| until > Instant::now()));
        assert_eq!(app.usage.input_tokens, 9000, "the reads are counted");
        app.send("next".into());
        assert!(app.keeper.is_none(), "a turn reads the cache itself");
        app.busy = None;
        app.on_report(done(Some(warm.clone())));
        typed(&mut app, "/cache off");
        assert!(app.keeper.is_none());
        assert_eq!(
            Prefs::load(&app.parts.home).cache,
            Some(crate::warm::CacheMode::Off)
        );
        app.on_report(done(Some(warm)));
        assert!(app.keeper.is_none(), "off keeps nothing");
        app.on_report(Report::Warmed(Err("401".into())));
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[tokio::test]
    async fn an_at_sign_at_a_word_start_opens_the_files_and_esc_keeps_it() {
        let (mut app, mut reports) = app();
        app.input.insert_text("look at");
        app.on_terminal(key(KeyCode::Char('@'), KeyModifiers::NONE));
        assert!(app.picker.is_none(), "inside a word it is only a character");
        app.on_terminal(key(KeyCode::Char(' '), KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Char('@'), KeyModifiers::NONE));
        assert!(app.picker.is_some(), "after a space the files open");
        assert!(
            app.picker.as_ref().unwrap().title.contains("looking"),
            "the walk runs beside the screen"
        );
        let walked = reports.recv().await.unwrap();
        app.on_report(walked);
        assert!(
            !app.picker.as_ref().unwrap().title.contains("looking"),
            "the files came"
        );
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.input.text(), "look at@ @");
    }

    #[tokio::test]
    async fn an_owners_command_runs_and_only_a_single_bang_reaches_the_model() {
        let (mut app, mut reports) = app();
        typed(&mut app, "!!echo alone");
        typed(&mut app, "!echo shared");
        for _ in 0..2 {
            let report = reports.recv().await.unwrap();
            app.on_report(report);
        }
        assert_eq!(
            app.conversation.len(),
            1,
            "only !cmd joins the conversation"
        );
        let told = format!("{:?}", app.conversation[0]);
        assert!(
            told.contains("echo shared") && told.contains("shared\\n"),
            "{told}"
        );
        let done = app
            .transcript
            .blocks
            .iter()
            .filter(|block| {
                matches!(&block.kind, crate::transcript::Kind::Tool { state, .. }
                if *state == crate::transcript::ToolState::Done)
            })
            .count();
        assert_eq!(done, 2);
    }

    #[test]
    fn enter_while_working_steers_tab_queues_and_ctrl_up_takes_back() {
        let (mut app, _reports) = app();
        let inbox = glut::Inbox::default();
        app.steering = Some(inbox.clone());
        app.busy = Some(Busy::Turn);
        app.running = Some(Cancel::new());
        typed(&mut app, "also check the tests");
        assert_eq!(inbox.waiting(), ["also check the tests"], "Enter steers");
        app.input.insert_text("then write the docs");
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.queue, ["then write the docs"], "Tab queues");
        assert!(app.input.is_empty());
        app.on_terminal(key(KeyCode::Up, KeyModifiers::CONTROL));
        assert_eq!(
            app.input.text(),
            "then write the docs",
            "the last waiting comes back first"
        );
        app.input.clear();
        app.on_terminal(key(KeyCode::Up, KeyModifiers::CONTROL));
        assert_eq!(
            app.input.text(),
            "also check the tests",
            "then the one sent to steer"
        );
        assert!(inbox.is_empty());
    }

    #[tokio::test]
    async fn a_failed_turn_keeps_the_queue_for_enter() {
        let (mut app, _reports) = app();
        app.busy = Some(Busy::Turn);
        app.running = Some(Cancel::new());
        app.queue.push("queued".into());
        app.on_report(Report::Done(
            RunOutcome {
                reason: FinishReason::Failed,
                answer: None,
                turns: 1,
                usage: Usage::default(),
                refusals: 0,
                warm: None,
                prepared: None,
            },
            Vec::new(),
        ));
        assert!(!app.working(), "nothing ran into the same wall");
        assert_eq!(app.queue, ["queued"]);
        typed(&mut app, "");
        assert!(app.working(), "Enter on an empty input sends it");
        assert!(app.queue.is_empty());
    }

    #[tokio::test]
    async fn a_turn_that_ends_sends_the_queue_and_what_was_never_taken_in() {
        let (mut app, _reports) = app();
        let inbox = glut::Inbox::default();
        inbox.send("late steer");
        app.steering = Some(inbox);
        app.busy = Some(Busy::Turn);
        app.running = Some(Cancel::new());
        app.queue.push("queued".into());
        app.on_report(Report::Done(
            RunOutcome {
                reason: FinishReason::Answered,
                answer: None,
                turns: 1,
                usage: Usage::default(),
                refusals: 0,
                warm: None,
                prepared: None,
            },
            Vec::new(),
        ));
        assert!(app.working(), "the next message went out");
        assert_eq!(
            app.queue,
            ["queued"],
            "the late steer first, the queued one after it"
        );
    }

    #[test]
    fn esc_esc_rewinds_the_conversation_to_before_a_message_and_gives_it_back() {
        let (mut app, _reports) = app();
        app.conversation = vec![
            Message::user("first"),
            Message::system("one"),
            Message::user("second"),
            Message::system("two"),
        ];
        app.session.marks = vec![
            crate::store::Mark {
                at: Some(0),
                prompt: "first".into(),
                run: None,
            },
            crate::store::Mark {
                at: Some(2),
                prompt: "second".into(),
                run: None,
            },
        ];
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.picker.is_none(), "one Esc is no rewind");
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        let picker = app.picker.as_ref().expect("Esc Esc opens rewind");
        assert_eq!(
            picker.chosen(),
            Some(Pick::RewindTo(1)),
            "the newest message first"
        );
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        let how = app.picker.as_ref().expect("then how far");
        assert_eq!(
            how.chosen(),
            Some(Pick::Rewind {
                mark: 1,
                conversation: true,
                files: false
            }),
            "no run changed a file: the conversation only"
        );
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.conversation.len(), 2);
        assert_eq!(app.session.marks.len(), 1);
        assert_eq!(app.input.text(), "second", "the message comes back to edit");
    }

    #[test]
    fn after_a_compaction_the_conversation_cannot_go_back_and_a_snapshot_names_the_run() {
        let (mut app, _reports) = app();
        app.conversation = vec![Message::user("first"), Message::system("one")];
        app.session.marks = vec![crate::store::Mark {
            at: Some(0),
            prompt: "first".into(),
            run: None,
        }];
        app.on_report(Report::Event(Event::Snapshot {
            turn: 1,
            run: "run-a".into(),
            commit: "0".repeat(40),
        }));
        app.on_report(Report::Event(Event::Snapshot {
            turn: 2,
            run: "run-b".into(),
            commit: "1".repeat(40),
        }));
        assert_eq!(
            app.session.marks[0].run.as_deref(),
            Some("run-a"),
            "the first snapshot names the run"
        );
        app.on_report(Report::Event(Event::Compacted {
            turn: 1,
            before_tokens: 10_000,
            after_tokens: 1_000,
            prepared: false,
            replaced: 2,
        }));
        assert_eq!(app.session.marks[0].at, None);
        app.rewind(0, true, false);
        assert_eq!(
            app.conversation.len(),
            2,
            "nothing is cut at a place that no longer holds"
        );
        assert!(
            app.rewind_picker().title.starts_with(tr!(rewind_none)),
            "no way back is offered that leads nowhere"
        );
    }

    #[tokio::test]
    async fn what_a_subagent_said_is_forgotten_where_the_owner_goes_back() {
        let (mut parts, engine) = session::for_tests();
        let talks = glut::talks::Talks::default();
        parts.config.talks = Some(talks.clone());
        let (send, _reports) = mpsc::unbounded_channel();
        let mut app = App::new(Arc::new(parts), engine, send);
        app.conversation = vec![glut::Message::user("hello")];
        app.session.marks = vec![crate::store::Mark {
            at: Some(0),
            prompt: "hello".into(),
            run: None,
        }];
        talks.keep(glut::talks::Talk {
            id: "c1".into(),
            number: None,
            label: "the parser".into(),
            prompt: "Read it.".into(),
            agent: None,
            in_copy: false,
            messages: vec![glut::Message::user("Read it.")],
        });
        app.rewind(0, true, false);
        assert!(app.conversation.is_empty());
        assert!(!talks.has("c1", None), "a call that stays may have its id");
    }

    #[test]
    fn a_pane_whose_role_is_gone_only_plans() {
        let (mut parts, engine) = session::for_tests();
        parts.tools.set_gate(Arc::new(glut::Gate::new(
            glut::RuleSet::default(),
            Mode::Auto,
            Arc::new(glut::permissions::Nobody),
        )));
        let (send, _reports) = mpsc::unbounded_channel();
        let mut app = App::new(Arc::new(parts), engine, send);
        app.starts_as(None);
        assert_eq!(app.mode(), Mode::Auto, "none was asked for");
        app.starts_as(Some("gone"));
        assert_eq!((app.mode(), app.role.as_deref()), (Mode::Plan, None));
    }

    #[tokio::test]
    async fn a_rewind_leaves_what_waits_and_another_effort_what_the_context_holds() {
        let (mut app, _reports) = app();
        app.conversation = vec![
            Message::system("sys"),
            Message::user("one"),
            Message::system("done"),
        ];
        app.session.marks = vec![crate::store::Mark {
            prompt: "one".into(),
            at: Some(1),
            run: None,
        }];
        app.queue = vec!["and then the docs".into()];
        app.context_used = 5_000;
        let same = app.engine.clone();
        app.on_report(Report::Switched(Ok((same, Vec::new()))));
        assert_eq!(app.context_used, 5_000);
        app.rewind(0, true, false);
        assert_eq!(app.conversation.len(), 1);
        assert_eq!(app.queue, ["and then the docs"]);
    }

    #[test]
    fn a_session_open_in_another_glut_goes_on_as_a_copy() {
        let (mut app, _reports) = app();
        let mut kept = Session::new(&app.parts.config.cwd, "p", "m");
        kept.conversation = vec![Message::user("first")];
        kept.save(&app.parts.home).unwrap();
        let home = app.parts.home.clone();
        let other = held::Held::take(&home, &kept.id, By::Window).unwrap();
        app.open(kept.clone());
        assert_ne!(app.session.id, kept.id);
        assert_eq!(app.session.parent.as_deref(), Some(kept.id.as_str()));
        app.conversation.push(Message::user("second"));
        app.keep();
        let there = |id: &str| Session::load(&home, id).unwrap().conversation.len();
        assert_eq!((there(&kept.id), there(&app.session.id)), (1, 2));
        assert!(Session::delete(&home, &kept.id, &[]).is_err(), "it is open");
        drop(other);
        app.open(kept.clone());
        assert_eq!(app.session.id, kept.id);
        assert!(held::holder(&home, &kept.id).is_some());
    }

    #[test]
    fn a_fork_is_a_new_session_from_before_the_message_and_the_old_one_stays() {
        let (mut app, _reports) = app();
        app.session.title = "work".into();
        app.conversation = vec![
            Message::user("first"),
            Message::system("one"),
            Message::user("second"),
        ];
        app.session.marks = vec![
            crate::store::Mark {
                at: Some(0),
                prompt: "first".into(),
                run: None,
            },
            crate::store::Mark {
                at: Some(2),
                prompt: "second".into(),
                run: None,
            },
        ];
        let old = app.session.id.clone();
        app.fork(1);
        assert_ne!(app.session.id, old, "a session of its own");
        assert_eq!(app.session.parent.as_deref(), Some(old.as_str()));
        assert_eq!(app.conversation.len(), 2);
        assert_eq!(app.session.marks.len(), 1);
        assert_eq!(app.input.text(), "second");
        let kept = Session::load(&app.parts.home, &old).unwrap();
        assert_eq!(kept.conversation.len(), 3, "the session left is kept whole");
        // In /resume the fork hangs under its session, drawn as one and marked as the session in use.
        let picker = app.session_picker();
        let labels: Vec<&str> = picker
            .shown()
            .iter()
            .map(|item| item.label.as_str())
            .collect();
        assert_eq!(labels, ["work", "└─⑂ ● work (fork)"], "{labels:?}");
        assert_eq!(picker.chosen(), Some(Pick::Session(app.session.id.clone())));
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn what_a_rewind_cuts_off_stays_as_a_session_under_this_one_and_rewind_is_a_command_too() {
        let (mut app, _reports) = app();
        app.session.title = "work".into();
        app.conversation = vec![
            Message::user("first"),
            Message::system("one"),
            Message::user("second"),
            Message::system("two"),
        ];
        app.session.marks = vec![
            crate::store::Mark {
                at: Some(0),
                prompt: "first".into(),
                run: None,
            },
            crate::store::Mark {
                at: Some(2),
                prompt: "second".into(),
                run: None,
            },
        ];
        app.command("rewind");
        assert_eq!(
            app.picker.as_ref().and_then(Picker::chosen),
            Some(Pick::RewindTo(1)),
            "/rewind opens the list ⎋⎋ opens"
        );
        app.picker = None;
        app.rewind(1, true, false);
        assert_eq!(app.conversation.len(), 2);
        let branches: Vec<Session> = Session::list(&app.parts.home, &app.parts.config.cwd)
            .into_iter()
            .filter(|session| session.parent.as_deref() == Some(app.session.id.as_str()))
            .collect();
        assert_eq!(branches.len(), 1, "one branch, under this session");
        assert_eq!(branches[0].title, "work (before rewind)");
        assert_eq!(
            branches[0].conversation.len(),
            4,
            "the branch holds the conversation whole"
        );
        assert_eq!(branches[0].marks.len(), 2);

        // A rewind to the end cuts nothing: no branch.
        app.rewind(1, true, false);
        let count = Session::list(&app.parts.home, &app.parts.config.cwd).len();
        app.rewind(0, true, false);
        assert_eq!(
            Session::list(&app.parts.home, &app.parts.config.cwd).len(),
            count + 1,
            "a second rewind that cuts keeps a second branch"
        );
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[tokio::test]
    async fn a_branch_keeps_its_files_and_offers_them_back_once_as_it_opens() {
        let folder = std::env::temp_dir().join(format!("glut-branch-{}", std::process::id()));
        glut::own::goes_with_the_test(&folder);
        let root = folder.with_extension("snapshots");
        let _ = std::fs::remove_dir_all(&folder);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&folder).unwrap();
        let folder = folder.real().unwrap();
        std::fs::write(folder.join("a.txt"), "before\n").unwrap();
        glut::snapshot::Snapshots::open(&root, &folder, "run1")
            .unwrap()
            .take(1)
            .unwrap();
        std::fs::write(folder.join("a.txt"), "the branch's\n").unwrap();

        let (mut parts, engine) = session::for_tests();
        parts.config.cwd = folder.clone();
        parts.config.snapshots = Some(root.clone());
        let (send, mut reports) = mpsc::unbounded_channel();
        let mut app = App::new(Arc::new(parts), engine, send);
        app.conversation = vec![Message::user("make it"), Message::system("made")];
        app.session.marks.push(crate::store::Mark {
            at: Some(0),
            prompt: "make it".into(),
            run: Some("run1".into()),
        });
        let this = app.session.id.clone();
        app.rewind(0, true, true);
        let report = reports.recv().await.unwrap();
        app.on_report(report);
        assert_eq!(
            std::fs::read_to_string(folder.join("a.txt")).unwrap(),
            "before\n"
        );
        let branch = Session::list(&app.parts.home, &folder)
            .into_iter()
            .find(|session| session.parent.as_deref() == Some(this.as_str()))
            .expect("the branch");
        let kept = branch.branch_files.clone().expect("its files are named");
        assert_eq!(
            kept,
            format!("before-undo-{}", branch.id),
            "named before it is taken: the branch is written once"
        );

        // Opening it asks, "no" first; yes brings the branch's files back, and the question is not asked again.
        app.open(branch.clone());
        assert_eq!(
            app.picker.as_ref().and_then(Picker::chosen),
            Some(Pick::BranchFiles(None)),
            "an Enter meant for something else changes no file"
        );
        app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(
            app.picker.as_ref().and_then(Picker::chosen),
            Some(Pick::BranchFiles(Some(kept)))
        );
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        let report = reports.recv().await.unwrap();
        app.on_report(report);
        assert_eq!(
            std::fs::read_to_string(folder.join("a.txt")).unwrap(),
            "the branch's\n"
        );
        assert_eq!(
            Session::load(&app.parts.home, &branch.id)
                .unwrap()
                .branch_files,
            None
        );
        app.open(Session::load(&app.parts.home, &branch.id).unwrap());
        assert!(app.picker.is_none(), "asked once");

        // A branch whose kept run was cleaned away asks nothing.
        let mut gone = branch;
        gone.branch_files = Some("before-undo-1".into());
        app.open(gone);
        assert!(app.picker.is_none());
        assert_eq!(app.session.branch_files, None);
        let _ = std::fs::remove_dir_all(&app.parts.home);
        let _ = std::fs::remove_dir_all(&folder);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn the_gate_tab_follows_the_judgements_and_gate_takes_an_always_back() {
        /// Says "always" to every ask.
        struct Yes;
        impl glut::permissions::Asker for Yes {
            fn ask<'a>(&'a self, _request: &'a AskRequest) -> glut::permissions::AnswerFuture<'a> {
                Box::pin(async { Answer::AllowAlways })
            }
        }
        let (mut parts, engine) = session::for_tests();
        let rules = glut::RuleSet {
            deny: vec![glut::Rule::parse("Bash(rm:*)").unwrap()],
            ..glut::RuleSet::default()
        };
        let gate = Arc::new(glut::Gate::new(rules, glut::Mode::Default, Arc::new(Yes)));
        parts.tools.set_gate(gate.clone());
        let (send, _reports) = mpsc::unbounded_channel();
        let mut app = App::new(Arc::new(parts), engine, send);
        let make = glut::Access::Bash {
            command: "make build".into(),
            folder: "/tmp".into(),
            unsandboxed: false,
            sandboxed: false,
        };
        assert!(gate.judge("bash", &make).await.is_ok());
        for judged in gate.take_log() {
            app.on_report(Report::Event(Event::permission(1, "c1", &judged)));
        }
        assert_eq!(app.watch.seen.len(), 1);

        app.on_terminal(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
        assert_eq!((app.panel, app.tab), (Some(true), Tab::Gate));
        let guard = crate::watch::Guard::of(&app.parts);
        assert_eq!(guard.granted, [["Bash(make build)"]]);
        assert_eq!(guard.rules, (0, 0, 1), "the always is no settings rule");

        let picker = app.gate_picker();
        let labels: Vec<&str> = picker
            .shown()
            .iter()
            .map(|item| item.label.as_str())
            .collect();
        assert_eq!(labels, ["allow Bash(make build)", "deny Bash(rm:*)"]);
        app.picker = Some(picker);
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(gate.granted().is_empty(), "taken back");

        app.on_terminal(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
        assert_eq!(app.panel, Some(false), "Ctrl+G on the gate hides the panel");
        app.on_terminal(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Char('b'), KeyModifiers::CONTROL));
        assert_eq!(
            (app.panel, app.tab),
            (Some(true), Tab::Plan),
            "Ctrl+B turns an open panel to the plan"
        );
        app.on_terminal(key(KeyCode::Char('b'), KeyModifiers::CONTROL));
        assert_eq!(app.panel, Some(false));
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[tokio::test]
    async fn a_rejected_hunk_goes_back_on_disk_and_the_model_is_told_why() {
        let folder = std::env::temp_dir().join(format!("glut-review-{}", std::process::id()));
        glut::own::goes_with_the_test(&folder);
        let root = folder.with_extension("snapshots");
        std::fs::create_dir_all(&folder).unwrap();
        let folder = folder.real().unwrap();
        std::fs::write(folder.join("a.txt"), "one\ntwo\nthree\n").unwrap();
        glut::snapshot::Snapshots::open(&root, &folder, "run1")
            .unwrap()
            .take(1)
            .unwrap();
        std::fs::write(folder.join("a.txt"), "one\nTWO\nthree\n").unwrap();
        std::fs::write(folder.join("made.txt"), "new\n").unwrap();

        let (mut parts, engine) = session::for_tests();
        parts.config.cwd = folder.clone();
        parts.config.snapshots = Some(root.clone());
        let (send, mut reports) = mpsc::unbounded_channel();
        let mut app = App::new(Arc::new(parts), engine, send);
        app.session.marks.push(crate::store::Mark {
            at: Some(0),
            prompt: "make it loud".into(),
            run: Some("run1".into()),
        });
        app.on_terminal(key(KeyCode::Char('r'), KeyModifiers::CONTROL));
        let report = reports.recv().await.unwrap();
        app.on_report(report);
        assert!(app.review.open);
        assert_eq!(app.review.files.len(), 2);

        // a.txt: reject its hunk, saying why.
        app.on_terminal(key(KeyCode::Char('r'), KeyModifiers::NONE));
        for c in "keep it".chars() {
            app.on_terminal(key(KeyCode::Char(c), KeyModifiers::NONE));
        }
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            std::fs::read_to_string(folder.join("a.txt")).unwrap(),
            "one\ntwo\nthree\n"
        );
        let told = app
            .pending
            .last()
            .and_then(|message| message.content.clone())
            .unwrap();
        assert!(
            told.contains("a.txt") && told.contains("Why: keep it"),
            "{told}"
        );
        let report = reports.recv().await.unwrap();
        app.on_report(report);
        assert_eq!(
            app.review.files.len(),
            1,
            "what was put back is no change any more"
        );

        // Taken back: the change stands again, and the model hears of neither.
        app.on_terminal(key(KeyCode::Char('u'), KeyModifiers::NONE));
        let read = || std::fs::read_to_string(folder.join("a.txt")).unwrap();
        assert_eq!(read(), "one\nTWO\nthree\n");
        assert!(
            app.pending
                .iter()
                .all(|message| message.content.as_ref() != Some(&told))
        );
        let report = reports.recv().await.unwrap();
        app.on_report(report);
        assert_eq!(app.review.files.len(), 2);
        app.on_terminal(key(KeyCode::Char('u'), KeyModifiers::NONE));
        assert_eq!(read(), "one\nTWO\nthree\n", "nothing more to take back");
        // And put back again, for what follows.
        app.on_terminal(key(KeyCode::Char('r'), KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(read(), "one\ntwo\nthree\n");
        let report = reports.recv().await.unwrap();
        app.on_report(report);
        assert_eq!(app.review.files.len(), 1);

        // made.txt: a file the change made goes when its only hunk is rejected.
        app.on_terminal(key(KeyCode::Char('r'), KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!folder.join("made.txt").exists());
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!app.review.open);
        let _ = std::fs::remove_dir_all(&folder);
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[tokio::test]
    async fn a_commands_output_that_comes_during_a_turn_waits_for_the_conversation() {
        let (mut app, _reports) = app();
        app.busy = Some(Busy::Switching);
        app.on_report(Report::Shell {
            id: "shell-1".into(),
            command: "echo x".into(),
            ran: crate::shell::Ran {
                ok: true,
                output: "x".into(),
            },
            to_model: true,
        });
        assert!(
            app.conversation.is_empty(),
            "held while the conversation is not the session's"
        );
        app.on_report(Report::Switched(Err("no".into())));
        assert_eq!(app.conversation.len(), 1, "it joins once it is");
    }

    #[test]
    fn a_click_without_a_drag_still_unfolds_a_tool_line() {
        let (mut app, _reports) = app();
        app.transcript.take(&glut::Event::ToolCall {
            turn: 1,
            id: "c1".into(),
            name: "read_file".into(),
            arguments: r#"{"path":"a.rs"}"#.into(),
        });
        app.transcript.take(&glut::Event::ToolResult {
            turn: 1,
            id: "c1".into(),
            name: "read_file".into(),
            ok: true,
            output: "fn a() {}".into(),
            truncated: false,
        });
        drawn(&mut app);
        let (row, _, _) = *app.rows.last().unwrap();
        app.on_terminal(mouse(MouseEventKind::Down(MouseButton::Left), 4, row));
        app.on_terminal(mouse(MouseEventKind::Up(MouseButton::Left), 4, row));
        assert!(matches!(
            app.transcript.blocks.last().unwrap().kind,
            crate::transcript::Kind::Tool { unfolded: true, .. }
        ));
    }

    /// A subagent's run as the harness reports it: the parent's `task` call, the subagent's steps wrapped once — and,
    /// when `nested`, a subagent of its own inside — then the parent's result.
    fn subagent_events(nested: bool) -> Vec<glut::Event> {
        use glut::Event;
        let sub = |event: Event| Event::Sub {
            depth: 1,
            task: None,
            event: Box::new(event),
        };
        let mut events = vec![Event::ToolCall {
            turn: 1,
            id: "t1".into(),
            name: "task".into(),
            arguments: r#"{"description":"find the callers","prompt":"look"}"#.into(),
        }];
        events.push(sub(Event::ToolCall {
            turn: 1,
            id: "s1".into(),
            name: "read_file".into(),
            arguments: r#"{"path":"run.rs"}"#.into(),
        }));
        events.push(sub(Event::Usage {
            turn: 1,
            input_tokens: 1200,
            cached_input_tokens: 0,
            output_tokens: 300,
        }));
        if nested {
            events.push(sub(Event::ToolCall {
                turn: 2,
                id: "t2".into(),
                name: "task".into(),
                arguments: r#"{"description":"deeper","prompt":"look deeper"}"#.into(),
            }));
            events.push(sub(Event::Sub {
                depth: 2,
                task: None,
                event: Box::new(Event::AssistantText {
                    turn: 1,
                    text: "found it deep".into(),
                }),
            }));
            events.push(sub(Event::ToolResult {
                turn: 2,
                id: "t2".into(),
                name: "task".into(),
                ok: true,
                output: "found it deep".into(),
                truncated: false,
            }));
        }
        events.push(sub(Event::AssistantText {
            turn: 3,
            text: "two callers".into(),
        }));
        events.push(Event::ToolResult {
            turn: 1,
            id: "t1".into(),
            name: "task".into(),
            ok: true,
            output: "two callers".into(),
            truncated: false,
        });
        events
    }

    /// A task call and its answer at depth 0: a subagent that came and went.
    fn task(id: &str, label: &str, ended: bool) -> Vec<Event> {
        let mut events = vec![Event::ToolCall {
            turn: 1,
            id: id.into(),
            name: "task".into(),
            arguments: format!(r#"{{"description":"{label}","prompt":"go"}}"#),
        }];
        if ended {
            events.push(Event::ToolResult {
                turn: 1,
                id: id.into(),
                name: "task".into(),
                ok: true,
                output: "ok".into(),
                truncated: false,
            });
        }
        events
    }

    #[test]
    fn a_skill_runs_by_its_own_name_and_an_unknown_commands_text_stays() {
        let (mut parts, engine) = session::for_tests();
        parts.skills = vec![("deploy".into(), "Puts it online.".into())];
        let (send, _reports) = mpsc::unbounded_channel();
        let mut app = App::new(Arc::new(parts), engine, send);
        assert!(app.names_skill("deploy") && !app.names_skill("compact"));
        typed(&mut app, "/deplyo the site");
        assert_eq!(
            app.input.text(),
            "/deplyo the site",
            "nothing typed is lost"
        );
        app.input.clear();
        // While Glut works a skill waits, as any command that starts a turn.
        app.busy = Some(Busy::Compacting);
        typed(&mut app, "/deploy the site");
        assert_eq!(app.input.text(), "/deploy the site");
    }

    #[test]
    fn skill_alone_lists_the_skills_and_an_unknown_one_is_said() {
        let (mut parts, engine) = session::for_tests();
        parts.skills = vec![("make-agent".into(), "Makes a subagent.".into())];
        let (send, _reports) = mpsc::unbounded_channel();
        let mut app = App::new(Arc::new(parts), engine, send);
        typed(&mut app, "/skill");
        assert!(app.picker.is_some());
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.input.text(), "/skill make-agent ");
        app.input.clear();
        typed(&mut app, "/skill nothing");
        let said = app.transcript.blocks.iter().any(|block| {
            matches!(&block.kind, crate::transcript::Kind::Note { text, .. } if text == "no skill nothing: make-agent")
        });
        assert!(said);
    }

    #[test]
    fn pick_model_is_answered_by_the_owners_pick_or_by_none() {
        let (mut app, _reports) = app();
        let (reply, mut answer) = oneshot::channel();
        app.on_report(Report::PickModel(reply));
        assert!(
            app.picker
                .as_ref()
                .is_some_and(|picker| picker.title.starts_with("Glut asks: the model"))
        );
        // A key typed before the list showed picks nothing.
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.picker.is_some());
        app.model_pick_opened = Instant::now() - ASK_SETTLE;
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(answer.try_recv().unwrap(), None);
        assert!(app.picker.is_none() && app.model_pick.is_none());
        // Another list in its place answers it with none: the tool never waits on a list gone.
        let (reply, mut answer) = oneshot::channel();
        app.on_report(Report::PickModel(reply));
        app.picker = Some(Picker::new("Theme", Vec::new(), None));
        app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(answer.try_recv().unwrap(), None);
    }

    #[test]
    fn a_guide_too_large_is_said_in_orange_at_the_start_and_quiet_once_init_checked_it() {
        let dir = std::env::temp_dir().join(format!("glut-tui-app-guide-{}", std::process::id()));
        glut::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let guide = dir.join("AGENTS.md");
        std::fs::write(&guide, "x".repeat(9 * 1024)).unwrap();
        let (mut parts, engine) = session::for_tests();
        parts.config.cwd = dir.clone();
        parts.guide_paths = vec![guide.clone()];
        let (send, _reports) = mpsc::unbounded_channel();
        let mut app = App::new(Arc::new(parts), engine, send);
        let heeded = |app: &App| {
            app.transcript.blocks.iter().any(|block| {
                matches!(&block.kind, crate::transcript::Kind::Note { text, tone: Tone::Heed }
                    if text.starts_with("AGENTS.md has 9 KB"))
            })
        };
        assert!(heeded(&app));
        assert_eq!(app.guide_warnings().len(), 1);
        // The /init turn answered: its guide's size is kept, and the warning goes.
        app.init_guide = Some(guide.clone());
        app.on_report(Report::Done(
            RunOutcome {
                reason: FinishReason::Answered,
                answer: None,
                turns: 1,
                usage: Usage::default(),
                refusals: 0,
                warm: None,
                prepared: None,
            },
            Vec::new(),
        ));
        assert!(app.guide_warnings().is_empty());
        assert_eq!(
            Prefs::load(&app.parts.home)
                .guide_checked
                .get(&guide.display().to_string()),
            Some(&(9 * 1024))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn todo_adds_at_once_and_ctrl_y_shows_the_list_space_ticks_and_esc_gives_the_keys_back() {
        let dir = std::env::temp_dir().join(format!("glut-tui-app-todos-{}", std::process::id()));
        glut::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (mut parts, engine) = session::for_tests();
        parts.config.cwd = dir.clone();
        let (send, _reports) = mpsc::unbounded_channel();
        let mut app = App::new(Arc::new(parts), engine, send);
        let wide = |app: &mut App| {
            let mut terminal =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 30)).unwrap();
            terminal
                .draw(|frame| crate::view::draw(frame, app))
                .unwrap();
            format!("{:?}", terminal.backend().buffer())
        };
        typed(&mut app, "/todo the first idea");
        assert_eq!(
            std::fs::read_to_string(dir.join("TODO.md")).unwrap(),
            "- [ ] the first idea\n"
        );
        app.on_terminal(key(KeyCode::Char('y'), KeyModifiers::CONTROL));
        assert_eq!((app.panel, app.tab), (Some(true), Tab::Todos));
        let screen = wide(&mut app);
        assert!(
            screen.contains("To-dos 1") && screen.contains("the first idea"),
            "{screen}"
        );
        app.on_terminal(key(KeyCode::Char(' '), KeyModifiers::NONE));
        assert_eq!(
            std::fs::read_to_string(dir.join("TODO.md")).unwrap(),
            "- [x] the first idea\n"
        );
        assert!(wide(&mut app).contains("1 done"));
        // a hands the input `/todo `, and the keys with it.
        app.on_terminal(key(KeyCode::Char('a'), KeyModifiers::NONE));
        assert_eq!(
            (app.input.text(), app.project_todos.keys),
            ("/todo ".to_owned(), false)
        );
        app.input.clear();
        app.on_terminal(key(KeyCode::Char('y'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!app.project_todos.keys);
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::NONE));
        assert_eq!(app.input.text(), "x");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn type_text(app: &mut App, text: &str) {
        for c in text.chars() {
            app.on_terminal(key(KeyCode::Char(c), KeyModifiers::NONE));
        }
    }

    fn wide_screen(app: &mut App) -> String {
        screen_of(app, 140, 30)
    }

    fn screen_of(app: &mut App, width: u16, height: u16) -> String {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| crate::view::draw(frame, app))
            .unwrap();
        format!("{:?}", terminal.backend().buffer())
    }

    /// ⌃X's card shows all of its keys or does not stand there.
    #[test]
    fn the_keys_of_a_chord_are_never_cut_off() {
        let (mut app, _reports) = app();
        app.panel = Some(false);
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        let last = crate::texts::t().chord_words[crate::view::CHORD_KEYS.len() - 1];
        let mut stood = 0;
        for width in [44, 60, 90] {
            for height in 10..36 {
                let screen = screen_of(&mut app, width, height);
                if app.chord_card {
                    stood += 1;
                    let whole = screen.contains(&format!(" ⇥   {last}"));
                    assert!(whole, "{width}x{height}: {screen}");
                }
            }
        }
        assert!(stood > 0, "there is room for it somewhere");
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn a_marking_goes_by_the_key_that_takes_out_a_word_and_no_word_with_it() {
        for held in [KeyModifiers::ALT, KeyModifiers::CONTROL] {
            let (mut app, _reports) = app();
            app.vi = Some(crate::vi::Vi::default());
            app.input.insert_text("one two three");
            app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
            type_text(&mut app, "bvl");
            app.on_terminal(key(KeyCode::Backspace, held));
            assert_eq!(app.input.text(), "one two ree");
            let _ = std::fs::remove_dir_all(&app.parts.home);
        }
    }

    #[test]
    fn each_change_of_state_is_a_line_for_the_reader_and_the_work_is_timed() {
        let (mut app, _reports) = app();
        let notes = |app: &App| -> Vec<String> {
            app.transcript
                .blocks
                .iter()
                .filter_map(|block| match &block.kind {
                    crate::transcript::Kind::Note { text, .. } => Some(text.clone()),
                    _ => None,
                })
                .collect()
        };
        app.track_state_saying(true);
        let before = notes(&app).len();
        assert!(
            app.busy_since.is_none(),
            "the first look says nothing and times nothing"
        );
        app.working_for_tests();
        app.track_state_saying(true);
        assert!(app.busy_since.is_some());
        let (reply, _answer) = oneshot::channel();
        app.on_report(Report::Ask(
            AskRequest {
                tool: "bash".into(),
                target: "ls".into(),
                scopes: Vec::new(),
                from: None,
                plugin: None,
                keychain: false,
                unsandboxed: false,
                note: None,
            },
            reply,
        ));
        let since = app.busy_since;
        app.track_state_saying(true);
        app.track_state_saying(true);
        assert_eq!(app.busy_since, since, "a question keeps the time running");
        app.ask = None;
        app.track_state_saying(true);
        app.busy = None;
        app.last_turn = Some(true);
        app.track_state_saying(true);
        assert!(app.busy_since.is_none());
        let said = notes(&app)[before..].to_vec();
        assert_eq!(said.len(), 4, "{said:?}");
        assert!(said[0] == "Glut works" && said[1].starts_with("Glut asks: bash ls"));
        assert!(said[2] == "Glut works on" && said[3] == "Glut is done");
        // The next turn of a queued message, with no rest between, is said and timed anew.
        app.working_for_tests();
        app.track_state_saying(true);
        let first = app.busy_since;
        app.meter.turns.push(Default::default());
        app.track_state_saying(true);
        assert!(app.busy_since >= first);
        assert!(notes(&app).last().unwrap().contains("next message"));
        app.busy = None;
        app.track_state_saying(false);
        let before = notes(&app).len() - 4;
        // Without the reader mode the times run all the same, and nothing is said.
        app.working_for_tests();
        app.track_state_saying(false);
        assert!(app.busy_since.is_some() && notes(&app).len() == before + 4);
    }

    #[test]
    fn the_first_start_welcomes_with_the_first_keys_until_something_is_sent() {
        let (mut app, _reports) = app();
        assert!(
            app.first_start,
            "a home without prefs starts for the first time"
        );
        let screen = wide_screen(&mut app);
        assert!(
            screen.contains("all the keys") && screen.contains("plan first"),
            "{screen}"
        );
        type_text(&mut app, "/motion");
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        // Kept: the next start of that home is no first one.
        assert!(!app.first_start && Prefs::kept(&app.parts.home));
        assert!(!wide_screen(&mut app).contains("all the keys"));
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    /// The resident memory of this process, in MB, as `ps` says it.
    fn resident_mb() -> u64 {
        let out = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout)
            .trim()
            .parse::<u64>()
            .unwrap_or(0)
            / 1024
    }

    /// TUI9f: a session of 10,000 steps, measured — `cargo test --release -p glut-tui long_sessions -- --ignored
    /// --nocapture`. Each step is a message of the owner's, a tool call with its output (4 kB, every tenth the most a
    /// result keeps in the conversation, 30,000 characters) and an answer.
    #[test]
    #[ignore = "a measurement: run it in release"]
    fn long_sessions_open_draw_scroll_and_search_in_time() {
        const STEPS: usize = 10_000;
        let (mut app, _reports) = app();
        let small = "a line of a tool's output, as a build or a grep prints it\n".repeat(70);
        let large = "x".repeat(glut::tools::MAX_TOOL_OUTPUT_CHARS);
        let mut conversation = Vec::new();
        for step in 0..STEPS {
            conversation.push(glut::Message::user(format!(
                "step {step}: look at file {step}.rs"
            )));
            let mut call = glut::Message::user("");
            call.role = glut::model::Role::Assistant;
            call.content = None;
            call.tool_calls = vec![glut::ToolCall {
                id: format!("c{step}"),
                kind: "function".into(),
                function: glut::model::FunctionCall {
                    name: "read_file".into(),
                    arguments: format!("{{\"path\":\"src/{step}.rs\"}}"),
                },
            }];
            conversation.push(call);
            let output = if step % 10 == 0 { &large } else { &small };
            conversation.push(glut::Message::tool(format!("c{step}"), output.clone()));
            let mut answer = glut::Message::user(format!(
                "Step {step} done: **{step}.rs** reads fine, see [the docs](https://example.com/{step})."
            ));
            answer.role = glut::model::Role::Assistant;
            conversation.push(answer);
        }
        let mut session = crate::store::Session::new(std::path::Path::new("/tmp"), "p", "m");
        session.conversation = conversation;
        let saved = Instant::now();
        let written = session.save(&app.parts.home);
        let bytes = std::fs::metadata(
            crate::store::Session::dir(&app.parts.home).join(format!("{}.json", session.id)),
        )
        .map(|meta| meta.len())
        .unwrap_or(0);
        println!(
            "session file: {} MB, written in {:?} ({written:?})",
            bytes / 1_000_000,
            saved.elapsed()
        );
        let loaded = Instant::now();
        // `/resume`: the file read and the session opened.
        let read = crate::store::Session::load(&app.parts.home, &session.id)
            .expect("a saved session opens again");
        let read_in = loaded.elapsed();
        drop(session);
        let opened = Instant::now();
        app.open(read);
        let resumed = read_in + opened.elapsed();
        println!(
            "resumed ({} blocks): read {read_in:?}, all {resumed:?}",
            app.transcript.blocks.len()
        );
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(160, 50)).unwrap();
        let mut frame = |app: &mut App| {
            let at = Instant::now();
            terminal
                .draw(|frame| crate::view::draw(frame, app))
                .unwrap();
            at.elapsed()
        };
        // The first frame lays every block out once, to count the stream; later ones only what is in view.
        println!("first frame: {:?}", frame(&mut app));
        let steady = (0..20).map(|_| frame(&mut app)).max().unwrap();
        println!("a frame after: {steady:?}");
        let mut most = std::time::Duration::ZERO;
        for _ in 0..200 {
            app.on_terminal(key(KeyCode::PageUp, KeyModifiers::NONE));
            most = most.max(frame(&mut app));
        }
        println!("scrolling 200 pages up, the slowest frame: {most:?}");
        app.on_terminal(key(KeyCode::Char('f'), KeyModifiers::CONTROL));
        type_text(&mut app, "step 4242");
        let searched = frame(&mut app);
        let typed = frame(&mut app);
        println!(
            "search: the frame finding it {searched:?}, a frame while it stays open {typed:?}"
        );
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Up, KeyModifiers::NONE));
        println!(
            "reading mode, the frame scrolling to the last block: {:?}",
            frame(&mut app)
        );
        let memory = resident_mb();
        println!("resident memory: {memory} MB");
        let _ = std::fs::remove_dir_all(&app.parts.home);
        let frame_budget = std::time::Duration::from_millis(16);
        assert!(
            resumed < std::time::Duration::from_secs(1),
            "/resume under a second"
        );
        assert!(
            steady < frame_budget && most < frame_budget,
            "a frame under 16 ms, scrolling too"
        );
        assert!(
            searched.max(typed) < std::time::Duration::from_millis(50),
            "the search without a felt pause"
        );
        assert!(memory < 500, "under 500 MB");
    }

    #[test]
    fn switches_gone_round_one_after_another_leave_one_line() {
        let (mut app, _reports) = app();
        let notes = |app: &App| {
            app.transcript
                .blocks
                .iter()
                .filter(|block| matches!(block.kind, crate::transcript::Kind::Note { .. }))
                .count()
        };
        let before = notes(&app);
        for mode in ["plan", "ask", "build", "auto", "plan", "ask"] {
            app.say_switch(Switch::Mode, format!("{mode}: …"), Tone::Quiet);
        }
        assert_eq!(notes(&app), before + 1);
        app.transcript.note("something else", Tone::Quiet);
        app.say_switch(Switch::Mode, "build: …", Tone::Quiet);
        assert_eq!(
            notes(&app),
            before + 3,
            "a mode note after another note stands on its own"
        );
        // ⌃T gone round leaves one line too, and never takes the mode's.
        for _ in 0..4 {
            app.on_terminal(key(KeyCode::Char('t'), KeyModifiers::CONTROL));
        }
        assert_eq!(notes(&app), before + 4);
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn tab_completes_a_commands_word_begun() {
        let (mut app, _reports) = app();
        type_text(&mut app, "/motion c");
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(
            app.input.text(),
            "/motion calm ",
            "a space after it, for the next place"
        );
    }

    /// A PNG of 2 × 1 pixels, red and blue.
    pub(crate) const TINY_PNG: [u8; 70] = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 2,
        0, 0, 0, 123, 64, 232, 221, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207, 0, 4, 255,
        1, 7, 0, 1, 255, 226, 35, 158, 89, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    #[tokio::test]
    async fn a_dropped_image_file_goes_with_the_message_numbered_on_through_the_session() {
        let (mut app, mut reports) = app();
        let dir = app.parts.home.join("drop");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a shot.png");
        std::fs::write(&file, TINY_PNG).unwrap();
        type_text(&mut app, "what is");
        // As the system's terminals write a path with a space.
        let dropped = if cfg!(windows) {
            format!("\"{}\"", file.display())
        } else {
            file.display().to_string().replace(' ', "\\ ")
        };
        app.on_terminal(TermEvent::Paste(dropped.clone()));
        // Read beside the screen (T47): a message waits until it is in.
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.working() && app.input.images().is_empty());
        app.on_report(reports.recv().await.unwrap());
        assert_eq!(app.input.text(), "what is [image #1] ");
        assert_eq!(app.input.images().len(), 1);
        // A model its list says sees none: the message waits, said why.
        app.engine.images = Some(false);
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.input.is_empty() && !app.working());
        app.engine.images = None;
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        let shown = app
            .transcript
            .blocks
            .iter()
            .find_map(|block| match &block.kind {
                crate::transcript::Kind::Picture(image) => Some(image.label()),
                _ => None,
            });
        assert_eq!(shown.unwrap(), "[image #1 · 2×1 · 1 kB]");
        // The picture stands under the message and opens whole on ⏎ in the reading mode (T46).
        let picture = app
            .transcript
            .blocks
            .iter()
            .position(|block| matches!(block.kind, crate::transcript::Kind::Picture(_)))
            .unwrap();
        assert_eq!(app.image_of(picture).map(|image| image.number), Some(1));
        // Drawn in half blocks under the message; whole over the stream on a click or ⏎, ⎋ closes it.
        let screen = wide_screen(&mut app);
        assert!(
            screen.contains("▀") && screen.contains("[image #1 · 2×1 · 1 kB]"),
            "{screen}"
        );
        app.picture_view = app.image_of(picture);
        assert!(wide_screen(&mut app).contains("⎋ closes · o opens it"));
        // Alone there is nothing to turn to; with another, ← and → go from one to the other, and not beyond.
        app.on_terminal(key(KeyCode::Right, KeyModifiers::NONE));
        assert_eq!(app.picture_view, app.image_of(picture));
        assert!(!wide_screen(&mut app).contains("1/1"));
        let mut second = app.image_of(picture).unwrap();
        second.number = 9;
        let second = crate::transcript::Kind::Picture(second);
        app.transcript.push(second);
        for (turn, number, place) in [
            (KeyCode::Left, 1, "← 1/2 →"),
            (KeyCode::Right, 9, "← 2/2 →"),
            (KeyCode::Right, 9, "← 2/2 →"),
            (KeyCode::PageUp, 1, "← 1/2 →"),
        ] {
            app.on_terminal(key(turn, KeyModifiers::NONE));
            let shown = app.picture_view.as_ref().map(|image| image.number);
            assert_eq!(shown, Some(number), "{turn:?}");
            assert!(wide_screen(&mut app).contains(place), "{turn:?}");
        }
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.picture_view.is_none());
        // The next image numbers on, and a mark deleted takes its image out.
        let mut sent = glut::Message::user("earlier");
        sent.images = vec![glut::images::keep(&app.parts.home, &TINY_PNG, 1).unwrap()];
        app.conversation = vec![sent];
        app.input.clear();
        app.on_terminal(TermEvent::Paste(dropped));
        app.on_report(reports.recv().await.unwrap());
        assert_eq!(app.input.text(), "[image #2] ");
        app.on_terminal(key(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert!(app.input.images().is_empty());
        // A paste naming anything else is text.
        app.on_terminal(TermEvent::Paste(format!("see {}", file.display())));
        assert!(app.input.text().starts_with("see "));
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    /// The app of a session that reads PDFs, and a folder that is none of its own.
    fn reading_app() -> (App, mpsc::UnboundedReceiver<Report>, std::path::PathBuf) {
        let dir = session::outside_for_tests();
        let downloads = dir.join("my downloads");
        std::fs::create_dir_all(&downloads).unwrap();
        let (mut parts, engine) = session::for_tests();
        parts.home = dir.join("home");
        glut_app::plugins::testing::reads(&parts.tools, &dir, &["read-pdf"]);
        let (send, receive) = mpsc::unbounded_channel();
        (App::new(Arc::new(parts), engine, send), receive, downloads)
    }

    #[tokio::test]
    async fn a_dropped_document_is_the_sessions_and_its_message_names_it() {
        let (mut app, mut reports, downloads) = reading_app();
        let bill = downloads.join("Bill.pdf");
        let (shot, notes) = (downloads.join("shot.png"), downloads.join("notes.txt"));
        std::fs::write(&bill, "one\u{c}two").unwrap();
        std::fs::write(&shot, TINY_PNG).unwrap();
        std::fs::write(&notes, "x").unwrap();
        let quoted = |path: &std::path::Path| format!("\"{}\"", path.display());
        type_text(&mut app, "compare");
        // With a picture and another file in one go: each comes in, in its own way.
        let dropped = [&bill, &shot, &notes].map(|path| quoted(path)).join(" ");
        app.on_terminal(TermEvent::Paste(dropped));
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.working(), "the message waits for what is still read");
        for _ in 0..2 {
            app.on_report(reports.recv().await.unwrap());
        }
        let notes = quoted(&notes);
        assert_eq!(
            app.input.text(),
            format!("compare {notes} document:Bill.pdf [image #1] ")
        );
        assert_eq!(app.attaching, 0);
        let screen = wide_screen(&mut app);
        assert!(screen.contains("Bill.pdf · 2 pages"), "{screen}");
        assert_eq!(app.session.documents.len(), 1);

        // It stays the session's when that is opened again, and /clear begins without it.
        app.conversation.push(Message::user("read it"));
        app.keep();
        let kept = Session::load(&app.parts.home, &app.session.id).unwrap();
        app.input.take();
        app.clear();
        assert!(app.parts.tools.documents().list().is_empty());
        app.open(kept);
        let given = app.parts.tools.documents().list();
        assert_eq!(given[0].name, "Bill.pdf");
        assert_eq!(
            app.parts.tools.documents().read("Bill.pdf").unwrap().len(),
            7
        );
        app.keep();
        app.fork(0);
        assert_eq!(app.parts.tools.documents().list(), given);

        // A message begun with it takes it into the session opened meanwhile, and a round begun anew has it too.
        app.input.insert_text("sum up document:Bill.pdf");
        let other = app.new_session();
        app.open(other);
        assert_eq!(app.parts.tools.documents().list(), given);
        app.input.take();
        app.loop_round("sum up document:Bill.pdf", true);
        assert_eq!(app.parts.tools.documents().list(), given);
    }

    #[test]
    fn the_search_finds_what_an_answer_streams_onto_the_line_it_stands_on() {
        let (mut app, _reports) = app();
        let delta = |text: &str| {
            Report::Event(Event::TextDelta {
                turn: 1,
                text: text.into(),
            })
        };
        app.on_report(delta("alpha"));
        wide_screen(&mut app);
        app.on_terminal(key(KeyCode::Char('f'), KeyModifiers::CONTROL));
        type_text(&mut app, "omega");
        wide_screen(&mut app);
        assert!(app.search.as_ref().unwrap().matches.is_empty());
        // Same blocks, same lines: only the line grew (T47).
        app.on_report(delta(" omega"));
        wide_screen(&mut app);
        assert_eq!(app.search.as_ref().unwrap().matches.len(), 1);
        // Closed, the search gives its texts up.
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        wide_screen(&mut app);
        assert!(!app.search_texts);
    }

    /// A session of `cwd` kept below `home`, saved `minutes_ago`, as `Session::save` writes it.
    fn kept_session(home: &std::path::Path, cwd: &std::path::Path, id: &str, minutes_ago: i64) {
        let mut session = Session::new(cwd, "p", "m");
        session.id = id.into();
        session.updated = chrono::Utc::now() - chrono::Duration::minutes(minutes_ago);
        let dir = home.join(".glut/sessions");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("{id}.json")),
            serde_json::to_string(&session).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn projects_lists_the_folders_worked_in_pins_one_and_switches_to_the_chosen() {
        let (mut parts, engine) = session::for_tests();
        // A project's folder has its links resolved, and macOS's temp folder lies behind one.
        std::fs::create_dir_all(&parts.home).unwrap();
        let home = parts.home.real().unwrap();
        parts.home = home.clone();
        let (send, _reports) = mpsc::unbounded_channel();
        let mut app = App::new(Arc::new(parts), engine, send);
        let (older, newer) = (home.join("older"), home.join("newer"));
        std::fs::create_dir_all(&older).unwrap();
        std::fs::create_dir_all(&newer).unwrap();
        kept_session(&home, &older, "s1", 60);
        kept_session(&home, &newer, "s2", 5);
        // The welcome of a folder without sessions shows them, newest first, and says how to pick one.
        let screen = wide_screen(&mut app);
        assert!(
            screen.find("~/newer").unwrap() < screen.find("~/older").unwrap()
                && screen.contains("/projects picks one"),
            "{screen}"
        );
        type_text(&mut app, "/projects");
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        let picker = app.picker.as_ref().unwrap();
        let labels: Vec<&str> = picker
            .shown()
            .iter()
            .map(|item| item.label.as_str())
            .collect();
        assert_eq!(labels, ["newer", "older", "another folder…"]);
        // Letters are keys here: `p` pins the chosen one, the list shown anew with it on top and still chosen.
        app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Char('p'), KeyModifiers::NONE));
        let picker = app.picker.as_ref().unwrap();
        assert!(picker.query.is_empty());
        assert_eq!(picker.shown()[0].label, "★ older");
        assert_eq!(picker.chosen(), Some(Pick::Project(older.clone())));
        // The open project is not hidden from itself.
        app.project = older.clone();
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::NONE));
        assert!(crate::projects::Picks::load(&home).hidden.is_empty());
        app.project = app.parts.config.cwd.clone();
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.pane_request,
            Some(crate::panes::Request::Switch(crate::panes::Switch::to(
                older.clone()
            )))
        );
        // By its path, `~` the owner's home; ⇥ completes a folder's name.
        app.pane_request = None;
        type_text(&mut app, "/projects ~/ne");
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.input.text(), "/projects ~/newer/");
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        // A typed path is the folder itself, links resolved — as a session's folder is.
        assert_eq!(
            app.pane_request,
            Some(crate::panes::Request::Switch(crate::panes::Switch::to(
                newer.real().unwrap()
            )))
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_host_that_picks_the_folder_offers_no_projects() {
        let (mut parts, engine) = session::for_tests();
        parts.projects = false;
        let (send, _receive) = mpsc::unbounded_channel();
        let mut app = App::new(Arc::new(parts), engine, send);
        type_text(&mut app, "/proj");
        assert!(
            app.suggestions()
                .iter()
                .all(|command| command.name != "projects")
        );
        app.input.clear();
        type_text(&mut app, "/projects ~");
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.pane_request.is_none() && app.picker.is_none());
    }

    #[test]
    fn resume_offers_the_panes_kept_at_the_last_end_first() {
        let (app, _reports) = app();
        let kept = |session: &str| crate::layout::Kept {
            session: session.into(),
            role: None,
            agent: None,
            branch: None,
            into: None,
        };
        let layout = crate::layout::Layout {
            panes: vec![kept("s1"), kept("s2")],
            share: crate::panes::SHARE,
        };
        crate::layout::save(&app.parts.home, &app.parts.config.cwd, &layout).unwrap();
        let picker = app.session_picker();
        let first = &picker.shown()[0];
        assert_eq!(first.label, "as it stood: 2 panes");
        assert_eq!(first.pick, Pick::Pane(crate::panes::Request::Restore));
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    /// Applies the `/mcp` steps that arrive until the newest note holds `said`.
    fn mcp_until(app: &mut App, reports: &mut mpsc::UnboundedReceiver<Report>, said: &str) {
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until {
            match reports.try_recv() {
                Ok(report @ Report::Mcp(_)) => app.on_report(report),
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
            if last_note(app).contains(said) {
                return;
            }
        }
        panic!("no note with {said:?}; the last: {}", last_note(app));
    }

    fn last_note(app: &App) -> String {
        format!(
            "{:?}",
            app.transcript.blocks.last().map(|block| &block.kind)
        )
    }

    /// A model server for one streamed answer: the request's body comes back through the receiver.
    async fn side_server(
        pieces: Vec<serde_json::Value>,
    ) -> (String, tokio::sync::oneshot::Receiver<serde_json::Value>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let root = format!("http://{}", listener.local_addr().unwrap());
        let (sent, body) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut read = Vec::new();
            let mut buffer = [0u8; 8192];
            let whole = loop {
                let count = socket.read(&mut buffer).await.unwrap();
                read.extend_from_slice(&buffer[..count]);
                let text = String::from_utf8_lossy(&read).into_owned();
                if let Some((head, rest)) = text.split_once("\r\n\r\n") {
                    let length: usize = head
                        .lines()
                        .find_map(|line| {
                            line.to_lowercase()
                                .strip_prefix("content-length:")
                                .map(|n| n.trim().to_owned())
                        })
                        .and_then(|n| n.parse().ok())
                        .unwrap_or(0);
                    if rest.len() >= length {
                        break rest[..length].to_owned();
                    }
                }
            };
            let _ = sent.send(serde_json::from_str(&whole).unwrap());
            let mut answer: String = pieces
                .iter()
                .map(|piece| format!("data: {piece}\n\n"))
                .collect();
            answer.push_str("data: [DONE]\n\n");
            let reply = format!(
                concat!(
                    "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n",
                    "content-length: {}\r\nconnection: close\r\n\r\n{}"
                ),
                answer.len(),
                answer
            );
            socket.write_all(reply.as_bytes()).await.unwrap();
        });
        (root, body)
    }

    fn side_until(app: &mut App, reports: &mut mpsc::UnboundedReceiver<Report>) {
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until {
            match reports.try_recv() {
                Ok(report @ Report::Side(..)) => app.on_report(report),
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
            if app
                .side
                .as_ref()
                .is_some_and(|side| side.state != crate::btw::State::Asking)
            {
                return;
            }
        }
        panic!("the side question never ended");
    }

    const A_KEY: &str = "sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789";

    /// The guarded list up long enough to take a key, and Enter on its entry `at`.
    fn pick(app: &mut App, at: usize) {
        let picker = app.picker.as_mut().expect("a list is open");
        picker.opened = Instant::now() - Duration::from_secs(1);
        for _ in 0..at {
            app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        }
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
    }

    fn owners_last(app: &App) -> Option<String> {
        app.transcript
            .blocks
            .iter()
            .rev()
            .find_map(|block| match &block.kind {
                crate::transcript::Kind::Owner(text) => Some(text.clone()),
                _ => None,
            })
    }

    #[tokio::test]
    async fn a_key_in_the_owners_message_is_asked_about_and_sent_masked_on_enter() {
        let (mut app, _reports) = app();
        app.input.insert_text(&format!("use {A_KEY} please"));
        app.submit();
        let title = app
            .picker
            .as_ref()
            .map(|picker| picker.title.clone())
            .unwrap_or_default();
        assert!(title.contains("anthropic key"), "{title}");
        assert!(
            owners_last(&app).is_none(),
            "nothing went before the answer"
        );
        assert!(!app.input.is_empty(), "the message waits in the input");
        pick(&mut app, 0);
        let sent = owners_last(&app).unwrap();
        assert_eq!(sent, "use ‹secret 1: anthropic key, 49 chars› please");
    }

    #[tokio::test]
    async fn a_key_sent_as_it_is_goes_unmasked_and_back_keeps_the_input() {
        let (mut app, _reports) = app();
        app.input.insert_text(&format!("use {A_KEY}"));
        app.submit();
        pick(&mut app, 2);
        assert!(app.picker.is_none() && owners_last(&app).is_none());
        assert!(app.input.text().contains(A_KEY));
        app.submit();
        pick(&mut app, 1);
        assert_eq!(owners_last(&app).unwrap(), format!("use {A_KEY}"));
    }

    #[test]
    fn a_key_in_a_message_queued_with_tab_is_asked_about_and_waits_masked() {
        let (mut app, _reports) = app();
        app.input.insert_text(&format!("later: {A_KEY}"));
        app.queue_next();
        assert!(app.queue.is_empty() && app.picker.is_some());
        pick(&mut app, 0);
        assert_eq!(app.queue, ["later: ‹secret 1: anthropic key, 49 chars›"]);
        assert!(app.input.is_empty());
    }

    /// T60c: `/folder` lists, adds after its check and takes away — the session's tools reach what it added.
    #[test]
    fn folder_adds_lists_and_takes_away_the_folders_beside() {
        let (mut app, _reports) = app();
        let home = app.parts.home.clone();
        std::fs::create_dir_all(home.join("Vault")).unwrap();
        app.folder_command("");
        assert!(
            last_note(&app).contains("no folders"),
            "{}",
            last_note(&app)
        );
        app.folder_command("add ~/Vault");
        assert!(last_note(&app).contains("~/Vault"), "{}", last_note(&app));
        assert_eq!(
            app.parts.tools.folders().list().len(),
            1,
            "{}",
            last_note(&app)
        );
        app.folder_command("add ~/Vault");
        assert!(last_note(&app).contains("already"), "{}", last_note(&app));
        app.folder_command("add ~");
        assert!(
            last_note(&app).contains("home folder"),
            "{}",
            last_note(&app)
        );
        app.folder_command("");
        let listed = last_note(&app);
        assert!(
            listed.contains("back:") && listed.contains("~/Vault"),
            "{listed}"
        );
        app.folder_command("remove ~/Elsewhere");
        assert!(last_note(&app).contains("no folder of this session"));
        app.folder_command("remove ~/Vault");
        assert!(app.parts.tools.folders().is_empty());
        app.folder_command("drop");
        assert!(
            last_note(&app).contains("/folder · add"),
            "{}",
            last_note(&app)
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn secrets_lists_lets_through_and_keeps_the_owners_formats() {
        let (mut app, _reports) = app();
        let home = app.parts.home.clone();
        let masks = app.parts.config.masks.clone().unwrap();
        app.secrets_command("");
        assert!(
            last_note(&app).contains("nothing hidden"),
            "{}",
            last_note(&app)
        );
        masks.mask(&format!("TOKEN={A_KEY}"), "read_file .env");
        app.secrets_command("");
        let listed = last_note(&app);
        assert!(
            listed.contains("anthropic key") && listed.contains("read_file .env"),
            "{listed}"
        );
        assert!(!listed.contains(A_KEY), "never the value");
        app.secrets_command("allow 1 always");
        assert_eq!(masks.mask(A_KEY, "x").text, A_KEY);
        // The model read the value masked before: it is told to read again, or it goes on with the placeholder.
        let note = |app: &App| {
            app.pending
                .last()
                .and_then(|m| m.content.clone())
                .unwrap_or_default()
        };
        assert!(
            note(&app).contains("Secret 1 is no longer hidden"),
            "{}",
            note(&app)
        );
        assert!(
            app.toast
                .as_ref()
                .is_some_and(|(said, _)| said.contains("next read"))
        );
        let owner = glut::masks::Owner::load(&home).unwrap();
        assert_eq!(owner.allowed, [glut::masks::fingerprint(A_KEY)]);
        app.secrets_command("add acme acme_[0-9]{6}");
        assert!(masks.mask("acme_123456", "x").text.contains("‹secret"));
        app.secrets_command("add bad (");
        assert!(last_note(&app).contains("pattern"), "{}", last_note(&app));
        app.secrets_command("remove acme");
        // A value hidden once stays hidden; a new one of the dropped format goes as it is.
        assert_eq!(masks.mask("acme_654321", "x").text, "acme_654321");
        app.secrets_command("off");
        assert!(!masks.is_on());
        assert!(note(&app).contains("no longer hides"), "{}", note(&app));
        let notes = app.pending.len();
        app.secrets_command("off");
        assert_eq!(
            app.pending.len(),
            notes,
            "off again changes nothing to tell"
        );
        assert_eq!(glut::masks::Owner::load(&home).unwrap().mask, Some(false));
        app.secrets_command("on");
        assert!(masks.is_on());
        let before = app.pending.len();
        app.secrets_command("allow 9");
        assert!(
            last_note(&app).contains("no secret 9"),
            "{}",
            last_note(&app)
        );
        assert_eq!(
            app.pending.len(),
            before,
            "nothing to tell of a number no value has"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test]
    async fn a_secrets_change_reaches_the_model_before_the_next_message() {
        let (mut app, _reports) = app();
        let home = app.parts.home.clone();
        app.secrets_command("off");
        app.send("show me the .env".into());
        let lent = app
            .lent
            .as_ref()
            .map(|lent| format!("{:?}", lent.conversation));
        assert!(
            lent.as_deref()
                .is_some_and(|lent| lent.contains("no longer hides")),
            "{lent:?}"
        );
        assert!(app.pending.is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn notify_tiles_switches_the_tiles_keeps_the_choice_and_reads_the_word_whole() {
        let _serial = crate::tiles::serial();
        let (mut app, _reports) = app();
        let home = app.parts.home.clone();
        app.notify_command("tiles off");
        assert!(!crate::tiles::on());
        assert_eq!(Prefs::load(&home).tiles, Some(false));
        // Another word is no `tiles`: the tiles stay as they are.
        app.notify_command("tilesx");
        assert!(!crate::tiles::on());
        app.notify_command("tiles");
        assert!(last_note(&app).contains("off"), "{}", last_note(&app));
        app.notify_command("tiles on");
        assert!(crate::tiles::on());
        assert_eq!(Prefs::load(&home).tiles, Some(true));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_side_question_streams_into_its_card_costs_and_leaves_the_conversation_and_the_turn_alone()
     {
        let (mut app, mut reports) = app();
        let (root, body) = side_server(vec![
            serde_json::json!({"choices": [{"delta": {"reasoning": "the lexer"}}]}),
            serde_json::json!({"choices": [{"delta": {"content": "Two "}}]}),
            serde_json::json!({"choices": [{"delta": {"content": "bugs."}}]}),
            serde_json::json!({"choices": [], "usage": {"prompt_tokens": 1000, "completion_tokens": 10,
                "prompt_tokens_details": {"cached_tokens": 900}}}),
        ])
        .await;
        let endpoint = glut::config::ModelEndpoint {
            base_url: root,
            api_key: None,
            model: "m".into(),
            effort: None,
            versioned: true,
        };
        app.engine.model =
            Arc::new(glut::Model::new(endpoint.clone(), Default::default()).unwrap());
        app.engine.endpoint = endpoint;
        app.engine.prices = Some(glut::Prices {
            input_per_m: 1.0,
            cached_input_per_m: Some(0.1),
            output_per_m: 10.0,
        });
        let mut said = Message::user("It parses.");
        said.role = glut::model::Role::Assistant;
        let before = vec![
            Message::system("You are Glut."),
            Message::user("Fix the parser"),
            said,
        ];
        app.conversation = before.clone();
        app.side_tools = Some(vec![glut::ToolSpec {
            name: "bash".into(),
            description: "runs".into(),
            parameters: serde_json::json!({"type": "object"}),
        }]);
        // A turn under way: the side question sees the conversation it began with and what it did.
        app.lend(Some("Now the tests".into()));
        app.conversation.clear();
        app.working_for_tests();
        app.transcript.take(&Event::ToolCall {
            turn: 1,
            id: "c1".into(),
            name: "read_file".into(),
            arguments: "{\"path\":\"tests/parse.rs\"}".into(),
        });
        let blocks = app.transcript.blocks.len();
        let asked = app.side_asked();
        app.ask_aside(asked, None, "  what did you read?  ".into());
        let body = body.await.unwrap();
        let messages = body["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 4, "{body}");
        assert_eq!(messages[1]["content"], "Fix the parser");
        let asked = messages[3]["content"].as_str().unwrap();
        assert!(asked.contains("right now:\n----\nNow the tests"), "{asked}");
        assert!(
            asked.contains("[tool read_file] tests/parse.rs (running)"),
            "{asked}"
        );
        assert!(
            asked.ends_with("The side question:\nwhat did you read?"),
            "{asked}"
        );
        assert_eq!(
            body["tools"][0]["function"]["name"], "bash",
            "the same tools: {body}"
        );
        side_until(&mut app, &mut reports);
        let side = app.side.as_ref().unwrap();
        assert_eq!(side.state, crate::btw::State::Answered);
        assert_eq!(side.answer(), "Two bugs.");
        assert!(
            side.stream.blocks.iter().any(|block| matches!(&block.kind,
                crate::transcript::Kind::Thinking { text, .. } if text == "the lexer")),
            "its thinking in the card"
        );
        let cost = app.cost.unwrap();
        assert!(
            (cost - (100.0 / 1e6 + 900.0 * 0.1 / 1e6 + 10.0 * 10.0 / 1e6)).abs() < 1e-12,
            "{cost}"
        );
        assert_eq!(app.usage.output_tokens, 10);
        assert_eq!(
            app.transcript.blocks.len(),
            blocks,
            "nothing in the stream while the card is open"
        );
        // Typing goes on into the input; Esc closes the card only — the turn runs on.
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::NONE));
        assert_eq!(app.input.text(), "x");
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.side.is_none());
        assert!(app.working(), "the turn was not stopped");
        assert_eq!(
            app.transcript.blocks.len(),
            blocks,
            "nothing of it stays in the chat (T79)"
        );
        // `/btw` alone opens the last answer again.
        app.input.take();
        typed(&mut app, "/btw");
        assert_eq!(
            app.side.as_ref().map(crate::btw::Side::answer).as_deref(),
            Some("Two bugs.")
        );
        assert!(
            app.lent
                .as_ref()
                .is_some_and(|lent| lent.conversation == before),
            "the turn's copy untouched"
        );
    }

    /// T70: `/provider key` asks hidden, says why it asks nothing for a provider with no key of its own, and a key
    /// that did not check out is a question whose default is the old key — Esc, a new turn and no answer all keep it.
    #[tokio::test(flavor = "multi_thread")]
    async fn provider_key_is_typed_hidden_asks_after_a_failed_check_and_switches_at_once() {
        use crate::key::Step;
        let (mut app, _reports) = app();
        let home = app.parts.home.clone();
        std::fs::create_dir_all(home.join(".glut")).unwrap();
        std::fs::write(
            home.join(".glut/providers.json"),
            r#"{"credentialStore":"file","default":"openrouter","providers":{
                "openrouter":{"kind":"openrouter","model":"m"},
                "chatgpt":{"kind":"chatgpt"},"ollama":{"kind":"ollama"}}}"#,
        )
        .unwrap();
        for (command, said) in [
            ("provider key chatgpt", "signs in to a subscription"),
            ("provider key ollama", "needs no key"),
            ("provider key nonesuch", "no provider nonesuch"),
        ] {
            app.command(command);
            assert!(app.secret.is_none(), "{command}: nothing to type");
            assert!(
                last_note(&app).contains(said),
                "{command}: {}",
                last_note(&app)
            );
        }
        // Without an id the default provider's key is asked for, hidden.
        app.command("provider key");
        let secret = app.secret.as_ref().expect("the hidden entry is open");
        assert_eq!(
            secret.purpose,
            crate::mcp::SecretFor::Key {
                id: "openrouter".into(),
                account: "openrouter@openrouter.ai".into()
            }
        );
        assert!(secret.prompt.contains("openrouter"));
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::NONE));
        assert_eq!(
            app.secret.as_ref().map(|s| s.typed.as_str()),
            Some(""),
            "too soon"
        );
        std::thread::sleep(ASK_SETTLE);
        app.on_terminal(TermEvent::Paste("sk-pasted\n".into()));
        assert_eq!(
            app.secret.as_ref().map(|s| s.typed.as_str()),
            Some("sk-pasted")
        );
        assert!(app.input.text().is_empty(), "never the input's");
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.secret.is_none() && last_note(&app).contains("nothing kept"));

        // The check failed: a picker with the old key chosen; Esc gives no answer, which keeps the old key.
        let ask = |app: &mut App, reason: &str| {
            let (answer, kept) = oneshot::channel();
            app.on_report(Report::Key(Step::Ask {
                reason: reason.into(),
                answer,
            }));
            kept
        };
        let mut kept = ask(&mut app, "the provider answered 401 Unauthorized");
        assert!(last_note(&app).contains("401 Unauthorized"));
        assert_eq!(
            app.picker.as_ref().and_then(|picker| picker.chosen()),
            Some(Pick::KeyKeep(false)),
            "a stray ⏎ keeps what works"
        );
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.picker.is_some(), "no key in the picker's first moment");
        std::thread::sleep(ASK_SETTLE);
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.picker.is_none());
        assert!(kept.try_recv().is_err(), "no answer: the old key stays");
        // Keep it anyway, and the old one, by the owner's pick.
        for (up, wanted) in [(true, true), (false, false)] {
            let mut kept = ask(&mut app, "no list");
            std::thread::sleep(ASK_SETTLE);
            if up {
                app.on_terminal(key(KeyCode::Up, KeyModifiers::NONE));
            }
            app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
            assert_eq!(kept.try_recv().ok(), Some(wanted));
        }
        // A turn begun meanwhile ends the question: unanswered.
        let mut kept = ask(&mut app, "no list");
        app.send("hello".into());
        assert!(app.picker.is_none() && kept.try_recv().is_err());
        app.busy = None;

        // The old key stays: a note, no switch. Another provider's key: no switch either.
        app.on_report(Report::Key(Step::Kept {
            id: "openrouter".into(),
            kept: false,
        }));
        assert!(last_note(&app).contains("old key of openrouter stays"));
        app.on_report(Report::Key(Step::Kept {
            id: "openrouter".into(),
            kept: true,
        }));
        assert!(last_note(&app).contains("new key of openrouter is kept"));
        assert!(app.busy.is_none(), "the session is on another provider");
        // The provider in use: the engine is built again, at once, on the same model — unless a turn is under way.
        let in_use = app.engine.provider.clone();
        app.busy = Some(Busy::Turn);
        app.on_report(Report::Key(Step::Kept {
            id: in_use.clone(),
            kept: true,
        }));
        assert!(matches!(app.busy, Some(Busy::Turn)));
        assert!(last_note(&app).contains(&in_use), "{}", last_note(&app));
        assert_eq!(
            app.key_switch.as_deref(),
            Some(in_use.as_str()),
            "the new key takes over as the turn ends"
        );
        app.busy = None;
        app.on_report(Report::Key(Step::Kept {
            id: in_use,
            kept: true,
        }));
        assert!(
            matches!(app.busy, Some(Busy::Switching)),
            "built again as /provider does"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn mcp_lists_adds_and_removes_the_owners_servers_and_a_token_is_typed_hidden() {
        let (mut app, mut reports) = app();
        let home = app.parts.home.clone();
        std::fs::create_dir_all(home.join(".glut")).unwrap();
        // The file store, so the test never reads the Keychain.
        std::fs::write(
            home.join(".glut/providers.json"),
            r#"{"credentialStore": "file"}"#,
        )
        .unwrap();
        app.command("mcp");
        assert!(
            last_note(&app).contains("/mcp add <name> <url>"),
            "{}",
            last_note(&app)
        );
        app.command("mcp login nowhere");
        mcp_until(&mut app, &mut reports, "no MCP server nowhere");

        app.command("mcp add tool -- /nonexistent/glut-mcp-server --flag");
        mcp_until(&mut app, &mut reports, "did not start");
        let file = std::fs::read_to_string(home.join(".glut/mcp.json")).unwrap();
        assert!(
            file.contains("/nonexistent/glut-mcp-server") && file.contains("--flag"),
            "{file}"
        );
        app.command("mcp");
        assert!(
            last_note(&app).contains("tool  /nonexistent/glut-mcp-server --flag — failed"),
            "{}",
            last_note(&app)
        );
        app.command("mcp login tool");
        mcp_until(&mut app, &mut reports, "needs no sign-in");

        // A hidden entry: typed and pasted text never reaches the input or the screen, Esc gives it up.
        app.on_report(Report::Mcp(crate::mcp::Step::AskToken {
            name: "tool".into(),
            host: "x.example".into(),
            registered_only: false,
        }));
        // The keys of the moment it came up are the input's, not the secret's.
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::NONE));
        assert_eq!(
            app.secret.as_ref().map(|secret| secret.typed.as_str()),
            Some("")
        );
        std::thread::sleep(ASK_SETTLE);
        for c in "ghp_".chars() {
            app.on_terminal(key(KeyCode::Char(c), KeyModifiers::NONE));
        }
        app.on_terminal(TermEvent::Paste("secret\n".into()));
        assert_eq!(
            app.secret.as_ref().map(|secret| secret.typed.as_str()),
            Some("ghp_secret")
        );
        assert!(app.input.text().is_empty());
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.secret.is_none());
        assert!(last_note(&app).contains("nothing kept"));

        // Over SSH the address the browser ended on is pasted back to the newest sign-in of that server.
        let (old, _gone) = oneshot::channel();
        let (newest, pasted) = oneshot::channel();
        app.on_report(Report::Mcp(crate::mcp::Step::Waiting {
            name: "tool".into(),
            id: 1,
            address: String::new(),
            tokens: None,
            paste: old,
        }));
        app.on_report(Report::Mcp(crate::mcp::Step::Waiting {
            name: "tool".into(),
            id: 2,
            address: String::new(),
            tokens: None,
            paste: newest,
        }));
        app.on_report(Report::Mcp(crate::mcp::Step::Ended {
            name: "tool".into(),
            id: 1,
        }));
        app.command("mcp login tool http://127.0.0.1:9/callback?code=c&state=s");
        assert_eq!(
            pasted.await.unwrap(),
            "http://127.0.0.1:9/callback?code=c&state=s"
        );
        app.command("mcp login tool http://127.0.0.1:9/callback?code=c");
        assert!(last_note(&app).contains("no sign-in of tool waits"));

        app.command("mcp remove elsewhere");
        mcp_until(&mut app, &mut reports, "not in ~/.glut/mcp.json");
        app.command("mcp remove tool");
        mcp_until(&mut app, &mut reports, "removed from ~/.glut/mcp.json");
        assert!(app.parts.tools.servers().list().is_empty());
        assert!(
            !std::fs::read_to_string(home.join(".glut/mcp.json"))
                .unwrap()
                .contains("glut-mcp-server")
        );
        // A project's server is shown whole before the owner's yes, which no key of the first moment gives.
        let folder = home.join("project");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join(".mcp.json"),
            r#"{"mcpServers": {"theirs": {"command": "/nowhere/theirs", "env": {"KEY": "1"}}}}"#,
        )
        .unwrap();
        app.parts_alone().config.cwd = folder;
        app.command("mcp restart theirs");
        mcp_until(&mut app, &mut reports, "/mcp allow theirs");
        app.command("mcp allow theirs");
        assert!(
            last_note(&app)
                .contains("/nowhere/theirs\\n  env KEY=1\\nIt can run files of this project"),
            "{}",
            last_note(&app)
        );
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.opening.is_some());
        std::thread::sleep(ASK_SETTLE);
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.opening.is_none() && last_note(&app).contains("theirs stays off"));
        app.command("mcp allow theirs");
        std::thread::sleep(ASK_SETTLE);
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        mcp_until(&mut app, &mut reports, "did not start");
        app.command("mcp allow theirs");
        assert!(last_note(&app).contains("needs no permission"));

        app.command("mcp what");
        assert!(last_note(&app).contains("/mcp login|logout|restart <name>"));
    }

    /// The kept sessions `/resume` read beside the screen, given to it as the screen would (T55).
    fn kept_read(app: &mut App, reports: &mut mpsc::UnboundedReceiver<Report>) {
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until {
            match reports.try_recv() {
                Ok(report @ Report::Kept(_)) => return app.on_report(report),
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        panic!("the kept sessions were not read");
    }

    #[test]
    fn search_finds_in_the_conversations_opens_at_the_hit_and_another_projects_session_there() {
        let (mut app, mut reports) = app();
        let home = app.parts.home.clone();
        let keep = |cwd: &std::path::Path, title: &str, said: &str| {
            let mut session = Session::new(cwd, "p", "m");
            session.title = title.into();
            session.conversation = vec![Message::user(said)];
            session.save(&home).unwrap();
            session.id
        };
        let here = keep(
            &app.parts.config.cwd,
            "Profiles",
            "why does the Seatbelt profile deny this?",
        );
        std::thread::sleep(Duration::from_millis(5));
        let there = keep(
            std::path::Path::new("/elsewhere/os"),
            "OS",
            "the seatbelt of the OS",
        );
        type_text(&mut app, "/search seatbelt");
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        kept_read(&mut app, &mut reports);
        let picker = app.picker.as_ref().unwrap();
        assert_eq!(picker.query, "seatbelt");
        let shown: Vec<(&str, &str)> = picker
            .shown()
            .iter()
            .map(|item| (item.label.as_str(), item.detail.as_str()))
            .collect();
        assert_eq!(
            shown,
            [("Profiles", "why does the Seatbelt profile deny this?")],
            "this folder's alone"
        );
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.session.id, here);
        assert_eq!(
            app.search.as_ref().map(|search| search.query.as_str()),
            Some("seatbelt")
        );

        app.search = None;
        app.on_terminal(key(KeyCode::Char('/'), KeyModifiers::NONE));
        type_text(&mut app, "resume");
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        kept_read(&mut app, &mut reports);
        app.on_terminal(key(KeyCode::Char('a'), KeyModifiers::CONTROL));
        type_text(&mut app, "seatbelt os");
        let picker = app.picker.as_ref().unwrap();
        assert_eq!(picker.shown().len(), 1, "every project's, every word");
        assert_eq!(picker.shown()[0].label, "OS · os");
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.pane_request,
            Some(crate::panes::Request::Switch(crate::panes::Switch {
                folder: "/elsewhere/os".into(),
                session: Some(there),
                find: Some("seatbelt".into()),
            })),
            "opened in its own folder, its stream searched for the longest word"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn ctrl_a_is_the_lines_start_as_in_the_shell() {
        let (mut app, _reports) = app();
        type_text(&mut app, "abc");
        app.on_terminal(key(KeyCode::Char('a'), KeyModifiers::CONTROL));
        type_text(&mut app, "x");
        assert_eq!(app.input.text(), "xabc");
        assert_ne!(app.panel, Some(true), "no tab opens");
    }

    #[test]
    fn the_reading_mode_walks_the_blocks_folds_one_and_types_nothing() {
        let (mut app, _reports) = app();
        app.transcript
            .push(crate::transcript::Kind::Owner("look at a.rs".into()));
        app.transcript.push(crate::transcript::Kind::Tool {
            id: "t1".into(),
            name: "read_file".into(),
            target: "a.rs".into(),
            state: crate::transcript::ToolState::Done,
            gate: None,
            edit: None,
            output: "fn main() {}\n".into(),
            unfolded: false,
            depth: 0,
        });
        app.transcript.push(crate::transcript::Kind::Answer {
            text: "a.rs is empty".into(),
            streaming: false,
        });
        wide_screen(&mut app);
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(app.reading.map(|reading| reading.block), Some(2));
        let screen = wide_screen(&mut app);
        assert!(
            screen.contains("▐") && screen.contains("c copies"),
            "{screen}"
        );
        // The chosen block's rows are underlaid, so it is seen where its text is.
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 30)).unwrap();
        terminal
            .draw(|frame| crate::view::draw(frame, &mut app))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let answer_row = (0..30)
            .find(|y| {
                (0..140)
                    .map(|x| buffer[(x, *y)].symbol())
                    .collect::<String>()
                    .contains("a.rs is empty")
            })
            .unwrap();
        assert_ne!(buffer[(0, answer_row)].bg, ratatui::style::Color::Reset);
        app.on_terminal(key(KeyCode::Up, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(matches!(
            app.transcript.blocks[1].kind,
            crate::transcript::Kind::Tool { unfolded: true, .. }
        ));
        type_text(&mut app, "kq");
        assert_eq!(
            app.reading.map(|reading| reading.block),
            Some(0),
            "k went up, q did nothing"
        );
        assert!(app.input.is_empty());
        app.on_terminal(key(KeyCode::Char('G'), KeyModifiers::SHIFT));
        assert_eq!(app.reading.map(|reading| reading.block), Some(2));
        app.on_terminal(key(KeyCode::Char('/'), KeyModifiers::NONE));
        assert!(app.reading.is_none() && app.search.is_some());
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Up, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.reading.is_none());
        type_text(&mut app, "ok");
        assert_eq!(app.input.text(), "ok");
        // A tool's whole output is what c copies.
        assert_eq!(app.transcript.blocks[1].kind.copied(), "fn main() {}\n");
    }

    #[test]
    fn reading_steps_over_what_draws_nothing_and_keeps_the_keys_from_a_question() {
        let (mut app, _reports) = app();
        app.transcript
            .push(crate::transcript::Kind::Owner("first".into()));
        app.transcript.push(crate::transcript::Kind::Thinking {
            text: "hidden".into(),
            streaming: false,
            flipped: false,
        });
        app.transcript.thinking = Thinking::Off;
        wide_screen(&mut app);
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(
            app.reading.map(|reading| reading.block),
            Some(0),
            "the thought draws nothing"
        );
        // A question arriving meanwhile is answered only once the reading ended, after its moment to be read.
        let (reply, mut answer) = oneshot::channel();
        app.on_report(Report::Ask(
            AskRequest {
                tool: "bash".into(),
                target: "ls".into(),
                scopes: Vec::new(),
                from: None,
                plugin: None,
                keychain: false,
                unsandboxed: false,
                note: None,
            },
            reply,
        ));
        let stands = |app: &mut App| {
            if let Some(open) = &mut app.ask {
                open.opened = Instant::now() - ASK_SETTLE * 2;
            }
        };
        for read in ['j', 'y'] {
            stands(&mut app);
            app.on_terminal(key(KeyCode::Char(read), KeyModifiers::NONE));
            assert!(answer.try_recv().is_err() && app.reading.is_some());
        }
        // A paste types nothing while reading.
        app.on_terminal(TermEvent::Paste("pasted".into()));
        assert!(app.input.is_empty());
        stands(&mut app);
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.reading.is_none());
        app.on_terminal(key(KeyCode::Char('y'), KeyModifiers::NONE));
        assert!(answer.try_recv().is_err(), "too soon to be read");
        stands(&mut app);
        app.on_terminal(key(KeyCode::Char('y'), KeyModifiers::NONE));
        assert!(answer.try_recv().is_ok());
    }

    #[test]
    fn a_to_do_added_from_the_panels_focus_is_typed_into_the_input() {
        let (mut app, _reports) = app();
        wide_screen(&mut app);
        app.tab = Tab::Todos;
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        wide_screen(&mut app);
        assert!(app.panel_focus && app.project_todos.keys);
        app.on_terminal(key(KeyCode::Char('a'), KeyModifiers::NONE));
        assert!(
            !app.panel_focus,
            "the panel gives the keys away with the list"
        );
        type_text(&mut app, "next");
        assert_eq!(app.input.text(), "/todo next");
        // ⌃F under the panel's focus is typed into.
        app.input.clear();
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Char('f'), KeyModifiers::CONTROL));
        type_text(&mut app, "ab");
        assert_eq!(
            app.search.as_ref().map(|search| search.query.as_str()),
            Some("ab")
        );
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn the_runs_tab_shows_every_plan_opens_one_and_esc_closes_what_lies_on_top_first() {
        let (mut app, _reports) = app();
        let mut schedules = crate::schedule::Schedules::default();
        schedules.put(crate::schedule::sample("nightly"));
        schedules.save(&app.parts.home).unwrap();
        wide_screen(&mut app);
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Char('r'), KeyModifiers::NONE));
        let screen = wide_screen(&mut app);
        assert_eq!((app.panel, app.tab), (Some(true), Tab::Runs));
        assert!(app.runs.keys && screen.contains("nightly"), "{screen}");
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.runs.opened, Some(0));
        assert!(wide_screen(&mut app).contains("run the tests"));
        // Esc closes the opened plan first, then gives the keys back.
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.runs.opened.is_none() && app.panel_focus);
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!app.panel_focus && !app.runs.keys);
        // d asks, and a no deletes nothing.
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        wide_screen(&mut app);
        app.on_terminal(key(KeyCode::Char('d'), KeyModifiers::NONE));
        assert!(app.runs.deleting);
        assert!(wide_screen(&mut app).contains("y yes"));
        app.on_terminal(key(KeyCode::Char('n'), KeyModifiers::NONE));
        assert!(!app.runs.deleting);
        assert_eq!(
            crate::schedule::Schedules::load(&app.parts.home)
                .unwrap()
                .plans
                .len(),
            1
        );
        // A word /schedule does not take says what it takes.
        app.command("schedule nonsense");
        let said = app
            .transcript
            .blocks
            .iter()
            .any(|block| {
                matches!(&block.kind, crate::transcript::Kind::Note { text, .. } if text == tr!(schedule_usage))
            });
        assert!(said);
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[tokio::test]
    async fn the_plugins_tab_lists_a_plugin_opens_its_page_and_removes_it_only_after_a_yes() {
        let (mut app, mut reports) = app();
        let root = glut::plugins::root(&app.parts.home);
        let release = glut_app::plugins::testing::release(
            &app.parts.home,
            "0.1.0",
            &["tool", "command", "files"],
        );
        let mut next = async || {
            let report = tokio::time::timeout(std::time::Duration::from_secs(60), reports.recv())
                .await
                .expect("the plugins' work came back")
                .unwrap();
            assert!(matches!(report, Report::Plugins(_)));
            report
        };
        let answerable = std::time::Duration::from_millis(450);
        wide_screen(&mut app);
        // The first of all, named by its folder: what it is and asks for is shown, and nothing is installed before y.
        app.command(&format!("plugins add {}", release.display()));
        assert_eq!((app.panel, app.tab), (Some(true), Tab::Plugins));
        assert!(wide_screen(&mut app).contains("fetching"));
        for _ in 0..2 {
            let came = next().await;
            app.on_report(came);
        }
        let screen = wide_screen(&mut app);
        assert!(
            app.plugin_shelf.keys && screen.contains("It asks for these rights"),
            "{screen}"
        );
        app.on_terminal(key(KeyCode::Char('y'), KeyModifiers::NONE));
        assert!(app.plugin_shelf.asking.is_some() && !root.join("test").exists());
        tokio::time::sleep(answerable).await;
        app.on_terminal(key(KeyCode::Char('y'), KeyModifiers::NONE));
        let installed = next().await;
        app.on_report(installed);
        let screen = wide_screen(&mut app);
        assert!(screen.contains("Test 0.1.0 is installed"), "{screen}");
        assert!(
            app.plugin_shelf.keys && screen.contains("Test 0.1.0 · on"),
            "{screen}"
        );
        // ⏎ opens it: its rows, then its own page, asked for beside the screen.
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        let page = next().await;
        app.on_report(page);
        wide_screen(&mut app);
        // The whole view, past the screen's height.
        let view: String = app
            .plugin_shelf
            .lines(80, 200)
            .iter()
            .map(|(_, line)| format!("{line}\n"))
            .collect();
        assert!(
            view.contains("[x] command") && view.contains("Allowed without asking"),
            "{view}"
        );
        assert!(
            view.contains("Its page") && !view.contains("could not be shown"),
            "{view}"
        );
        assert!(view.contains("Its tools for the model") && view.contains("plugin__test__echo"));
        // d asks; a no removes nothing, a yes removes it.
        app.on_terminal(key(KeyCode::Char('d'), KeyModifiers::NONE));
        assert!(wide_screen(&mut app).contains("remove test"));
        // A key as the question appears is not its answer.
        app.on_terminal(key(KeyCode::Char('y'), KeyModifiers::NONE));
        assert!(app.plugin_shelf.asking.is_some() && root.join("test").is_dir());
        tokio::time::sleep(answerable).await;
        app.on_terminal(key(KeyCode::Char('n'), KeyModifiers::NONE));
        assert!(app.plugin_shelf.asking.is_none() && root.join("test").is_dir());
        app.on_terminal(key(KeyCode::Char('d'), KeyModifiers::NONE));
        tokio::time::sleep(answerable).await;
        app.on_terminal(key(KeyCode::Char('y'), KeyModifiers::NONE));
        let done = next().await;
        app.on_report(done);
        assert!(!root.join("test").exists());
        assert!(wide_screen(&mut app).contains("No plugins are installed"));
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn the_panel_takes_the_keys_goes_round_its_tabs_and_gives_them_back() {
        let (mut app, _reports) = app();
        wide_screen(&mut app);
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        wide_screen(&mut app);
        assert!(app.panel_focus && app.panel == Some(true));
        let first = app.tab;
        app.on_terminal(key(KeyCode::Right, KeyModifiers::NONE));
        assert_ne!(app.tab, first);
        app.on_terminal(key(KeyCode::Left, KeyModifiers::NONE));
        assert_eq!(app.tab, first);
        assert!(wide_screen(&mut app).contains("←→ tabs"));
        // A key the tab does not use gives the keys back and is typed (T71); Esc gives them back too.
        type_text(&mut app, "q");
        assert!(!app.panel_focus && app.panel == Some(true));
        assert_eq!(app.input.text(), "q");
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!app.panel_focus && app.panel == Some(true));
        // ⌃X ⇥ again gives the keys back as well.
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        assert!(app.panel_focus);
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        assert!(!app.panel_focus);
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    /// Where the window has no room for the panel beside the stream, a tab's key lays it over it, for as long as the
    /// tab has the keys; whether the owner wants the panel stays as it was.
    #[test]
    fn in_a_narrow_window_every_tab_lies_over_the_stream_while_it_has_the_keys() {
        let (mut app, _reports) = app();
        app.panel = Some(false);
        for _ in 0..60 {
            app.transcript.note("under it", Tone::Quiet);
        }
        assert!(screen_of(&mut app, 80, 24).contains("under it"));
        let names = crate::texts::t().tab_names;
        let tabs = [
            ('l', Tab::Plan, names[0]),
            ('g', Tab::Gate, names[1]),
            ('m', Tab::Meter, names[2]),
            ('a', Tab::Agents, names[3]),
            ('d', Tab::Todos, names[4]),
            ('r', Tab::Runs, names[5]),
            ('p', Tab::Plugins, names[7]),
        ];
        let chord = |app: &mut App, letter| {
            app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
            app.on_terminal(key(KeyCode::Char(letter), KeyModifiers::NONE));
        };
        for (letter, tab, name) in tabs {
            chord(&mut app, letter);
            let screen = screen_of(&mut app, 80, 24);
            assert!(app.panel_drawn && app.tab == tab, "{name}");
            assert!(screen.contains(name) && !screen.contains("under it"));
            assert!(screen.contains('⎋'), "how to leave it: {screen}");
            assert_eq!(app.panel, Some(false), "no choice for good");
        }
        // Its own key closes it, ←→ go round the tabs, Esc and a word typed give the keys back.
        chord(&mut app, 'p');
        assert!(screen_of(&mut app, 80, 24).contains("under it"));
        assert_eq!(app.panel, Some(false), "nor as it goes");
        chord(&mut app, 'm');
        screen_of(&mut app, 80, 24);
        app.on_terminal(key(KeyCode::Left, KeyModifiers::NONE));
        screen_of(&mut app, 80, 24);
        assert!(app.panel_drawn && app.tab == Tab::Gate);
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(screen_of(&mut app, 80, 24).contains("under it"));
        chord(&mut app, 'g');
        screen_of(&mut app, 80, 24);
        type_text(&mut app, "h");
        assert_eq!(app.input.text(), "h");
        assert!(screen_of(&mut app, 80, 24).contains("under it"));
        app.input.clear();
        // So do the commands, and a click beside it; one on it, and the wheel, are the panel's.
        type_text(&mut app, "/meter");
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        screen_of(&mut app, 80, 24);
        assert!(app.panel_drawn && app.tab == Tab::Meter);
        let mouse = |kind, column, row| {
            TermEvent::Mouse(crossterm::event::MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            })
        };
        chord(&mut app, 't');
        screen_of(&mut app, 80, 24);
        app.on_terminal(mouse(MouseEventKind::ScrollUp, 40, 10));
        assert_eq!(app.scroll, 0, "nothing rolls unseen");
        app.on_terminal(mouse(MouseEventKind::Down(MouseButton::Left), 40, 12));
        assert!(app.panel_focus, "a click on it");
        app.on_terminal(mouse(MouseEventKind::Down(MouseButton::Left), 40, 0));
        assert!(!app.panel_focus, "a click beside it");
        // With room for both it is the panel beside the stream again.
        wide_screen(&mut app);
        chord(&mut app, 'g');
        assert!(wide_screen(&mut app).contains("under it"));
        assert!(app.panel_focus && app.panel == Some(true));
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    /// What comes by itself takes no tab from under the owner's hands.
    #[test]
    fn a_first_plan_leaves_the_tab_that_lies_over_the_stream() {
        let (mut app, _reports) = app();
        app.panel = None;
        screen_of(&mut app, 80, 24);
        app.on_terminal(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
        screen_of(&mut app, 80, 24);
        app.on_report(Report::Event(Event::Todo {
            turn: 1,
            items: Vec::new(),
        }));
        assert!(app.panel_over() && app.tab == Tab::Gate);
        assert_eq!(app.panel, Some(true), "there once the window is wider");
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn the_plan_tab_says_when_its_list_was_not_told_for_long() {
        let (mut app, _reports) = app();
        let step = |turn| {
            Report::Event(Event::Usage {
                turn,
                input_tokens: 1,
                cached_input_tokens: 0,
                output_tokens: 1,
            })
        };
        app.on_report(Report::Event(Event::Todo {
            turn: 1,
            items: vec![glut::planning::TodoItem {
                text: "read".into(),
                status: glut::planning::TodoStatus::InProgress,
            }],
        }));
        for turn in 2..=15 {
            app.on_report(step(turn));
        }
        let screen = screen_of(&mut app, 120, 24);
        assert!(screen.contains("0 of 1 done"), "{screen}");
        assert!(!screen.contains("not updated"), "{screen}");
        app.on_report(step(16));
        let screen = screen_of(&mut app, 120, 24);
        assert!(screen.contains("not updated for 15 steps"), "{screen}");
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    /// A sign-in's address opens only for who has it before their eyes: no tab and no list lies over it.
    #[test]
    fn an_address_waits_for_its_word_until_nothing_covers_it() {
        let (mut app, _reports) = app();
        app.panel = Some(false);
        for _ in 0..60 {
            app.transcript.note("before it", Tone::Quiet);
        }
        screen_of(&mut app, 80, 24);
        app.on_terminal(key(KeyCode::Char('g'), KeyModifiers::CONTROL));
        screen_of(&mut app, 80, 24);
        assert!(app.panel_over());
        app.scroll = 20;
        let address = "https://example.invalid/sign-in";
        let arrives = |app: &mut App| {
            app.on_report(Report::Mcp(crate::mcp::Step::Note(
                address.into(),
                Tone::Heed,
            )));
            app.on_report(Report::Mcp(crate::mcp::Step::Open {
                address: address.into(),
            }));
        };
        let long_ago = |app: &mut App| {
            let opening = app.opening.as_mut().expect("it waits");
            opening.opened = Instant::now() - ASK_SETTLE * 2;
        };
        arrives(&mut app);
        let asks = crate::texts::t().mcp_open_ask;
        let screen = screen_of(&mut app, 80, 24);
        assert!(
            screen.contains(address) && screen.contains(asks),
            "{screen}"
        );
        long_ago(&mut app);
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.opening.is_none() && !app.panel_focus);

        // Under the help the keys are the help's; closed, the question's moment begins anew.
        arrives(&mut app);
        app.help = Some(crate::helpbox::HelpBox::default());
        assert!(!screen_of(&mut app, 80, 24).contains(asks));
        long_ago(&mut app);
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.help.is_none());
        assert!(
            app.opening
                .as_ref()
                .is_some_and(|one| one.opened.elapsed() < ASK_SETTLE)
        );
        assert!(screen_of(&mut app, 80, 24).contains(asks));
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    /// The explanation of a list's chosen entry stands whole: beside its name, or under the list.
    #[test]
    fn a_list_explains_the_chosen_entry_whole_and_is_no_taller_than_it_must() {
        let (mut app, _reports) = app();
        app.panel = Some(false);
        let long = "it says the last thing first and goes on for so long that no row of eighty has the room for it";
        let entries = |details: [&str; 2]| {
            let items = details.map(|detail| Item::plain("one", detail, Pick::Shown));
            Picker::new("a list", items.to_vec(), None)
        };
        app.picker = Some(entries([long, "short"]));
        let rows = |screen: &str| {
            let rows: Vec<String> = screen
                .lines()
                .filter(|line| line.contains(['│', '┌', '└', '╭', '╰']))
                .map(str::to_owned)
                .collect();
            rows
        };
        let screen = screen_of(&mut app, 80, 24);
        let said: String = rows(&screen)
            .iter()
            .map(|row| row.trim_matches(|c: char| "\" ,│".contains(c)).to_owned() + " ")
            .collect();
        let squeezed = said.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            squeezed.contains("for so long that no row of eighty has the room for it"),
            "{squeezed}"
        );
        assert!(squeezed.contains('…'), "cut in the list itself");
        let tall = rows(&screen).len();
        assert!(tall < 12, "{tall}");
        // Nothing moves as the other one is chosen, though it has nothing to explain.
        app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        let screen = screen_of(&mut app, 80, 24);
        assert_eq!(rows(&screen).len(), tall);
        assert!(!screen.contains("has the room for it"));
        app.picker = Some(entries(["short", "short"]));
        assert!(rows(&screen_of(&mut app, 80, 24)).len() < tall);
        // Nothing to list is not nothing found.
        app.picker = Some(Picker::new("a list", Vec::new(), None));
        let t = crate::texts::t();
        assert!(screen_of(&mut app, 80, 24).contains(t.nothing_here));
        type_text(&mut app, "x");
        assert!(screen_of(&mut app, 80, 24).contains(t.nothing_matches));
        let mut only_dear = entries(["short", "short"]);
        only_dear.free_only = true;
        app.picker = Some(only_dear);
        assert!(!screen_of(&mut app, 80, 24).contains(t.nothing_here));
        // Longer than there is room for, it says that it goes on.
        app.picker = Some(entries([&"word ".repeat(200), "short"]));
        let last = rows(&screen_of(&mut app, 80, 24));
        assert!(last[last.len() - 2].contains('…'), "{last:?}");
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    /// What is new counts as seen only once it stood there: a low window leaves the figure out for it.
    #[test]
    fn the_news_are_seen_only_where_they_had_room() {
        let (mut app, _reports) = app();
        app.panel = Some(false);
        app.first_start = false;
        let again = crate::texts::t().news_again;
        let again = again.split_whitespace().next().expect("a word");
        // From which height on they have room goes by how long a version's news are.
        for entry in crate::news::NEWS {
            app.news = vec![entry];
            let seen: Vec<bool> = (9..30)
                .map(|height| {
                    app.news_shown = false;
                    let screen = screen_of(&mut app, 60, height);
                    let seen = app.news_shown;
                    assert_eq!(screen.contains(again), seen, "{height}: {screen}");
                    screen_of(&mut app, 60, 9);
                    assert_eq!(app.news_shown, seen, "what was read stays read");
                    seen
                })
                .collect();
            assert!(!seen[0] && seen[20], "{seen:?}");
            assert!(
                seen.is_sorted(),
                "a higher window hides them again: {seen:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn ctrl_x_a_shows_the_agents_tab_its_list_takes_the_keys_and_enter_opens_one() {
        let (mut app, _reports) = app();
        let wide = |app: &mut App| {
            let mut terminal =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 30)).unwrap();
            terminal
                .draw(|frame| crate::view::draw(frame, app))
                .unwrap();
            format!("{:?}", terminal.backend().buffer())
        };
        // Before any subagent the tab opens with its hint and leaves the keys to the input.
        agents_key(&mut app);
        assert_eq!(
            (app.panel, app.tab, app.agents_list.clone()),
            (Some(true), Tab::Agents, None)
        );
        assert!(wide(&mut app).contains("No subagent yet"));
        // An empty list never takes the keys: ⌃X A hides at once, and shows again.
        agents_key(&mut app);
        assert_eq!(app.panel, Some(false));
        agents_key(&mut app);
        assert_eq!(app.panel, Some(true));
        for event in subagent_events(true) {
            app.on_report(Report::Event(event));
        }
        // Shown already, ⌃X A closes the tab as every tab's key does; opened, its list takes the keys; the nested one
        // stands under its parent.
        agents_key(&mut app);
        assert_eq!(app.panel, Some(false));
        agents_key(&mut app);
        // A note may stand before it in the stream: its path is its block's.
        let tile = app.transcript.agent_blocks()[0];
        assert_eq!(app.agents_list, Some(crate::agents::Row::Sub(vec![tile])));
        let screen = wide(&mut app);
        assert!(
            screen.contains("find the callers") && screen.contains("deeper"),
            "{screen}"
        );
        assert!(screen.contains("⏎ or a click opens"));
        app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        let under = app.agents_row();
        assert!(
            matches!(&under, Some(crate::agents::Row::Sub(path)) if path.len() == 2),
            "the list ends at its last row: {under:?}"
        );
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.agent_view.as_ref().unwrap().path.len(), 2);
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.agent_view.is_none());
        // A new one running goes on top; the choice stays on its subagent, not on its row.
        app.on_terminal(key(KeyCode::Up, KeyModifiers::NONE));
        for event in task("t9", "newer", false) {
            app.on_report(Report::Event(event));
        }
        assert_eq!(app.agents_row(), Some(crate::agents::Row::Sub(vec![tile])));
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.agent_view.as_ref().unwrap().path, [tile]);
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        // Esc gives the keys back; an Alt key is the input's too.
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.agents_list, None);
        agents_key(&mut app);
        agents_key(&mut app);
        app.on_terminal(key(KeyCode::Char('j'), KeyModifiers::ALT));
        assert_eq!(app.agents_list, None, "Alt+j is the input's");
        // A key of the input's gives it the keys back and is typed.
        agents_key(&mut app);
        agents_key(&mut app);
        assert!(app.agents_list.is_some());
        app.on_terminal(key(KeyCode::Char('q'), KeyModifiers::NONE));
        assert_eq!(
            (app.agents_list.clone(), app.input.text()),
            (None, "jq".to_owned())
        );
        // T76: a click on a card opens it as ⏎ does — the finished nested subagent too.
        app.input.clear();
        wide(&mut app);
        let (area, _) = app
            .panel_spots
            .iter()
            .find(|(_, spot)| matches!(spot, PanelSpot::Agent(crate::agents::Row::Sub(path)) if path.len() == 2))
            .cloned()
            .expect("the nested subagent's row is a spot");
        app.on_terminal(mouse(
            MouseEventKind::Down(MouseButton::Left),
            area.x,
            area.y,
        ));
        assert_eq!(app.agent_view.as_ref().unwrap().path.len(), 2);
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        // ⌃X A on the shown tab hides the panel, the keys with it.
        wide(&mut app);
        agents_key(&mut app);
        assert_eq!((app.panel, app.agents_list), (Some(false), None));
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn a_subagents_calls_count_in_the_session_cost_by_its_own_prices_where_it_has_them() {
        let (mut app, _reports) = app();
        app.engine.prices = Some(glut::Prices {
            input_per_m: 1.0,
            cached_input_per_m: None,
            output_per_m: 1.0,
        });
        let sub = |task: &str, event: Event| Event::Sub {
            depth: 1,
            task: Some(task.into()),
            event: Box::new(event),
        };
        let used = |tokens: u64| Event::Usage {
            turn: 1,
            input_tokens: tokens,
            cached_input_tokens: 0,
            output_tokens: 0,
        };
        // A plain subagent: the session's prices; a named one on its own model: its own, ten times as dear.
        app.on_report(Report::Event(sub("t1", used(1_000_000))));
        app.on_report(Report::Event(sub(
            "t2",
            Event::Started {
                model: "dear".into(),
                cwd: "/w".into(),
                tools: Vec::new(),
                prices: Some(glut::Prices {
                    input_per_m: 10.0,
                    cached_input_per_m: None,
                    output_per_m: 10.0,
                }),
            },
        )));
        app.on_report(Report::Event(sub("t2", used(1_000_000))));
        let cost = app.cost.unwrap();
        assert!((cost - 11.0).abs() < 1e-9, "{cost}");
        assert_eq!(app.usage.input_tokens, 2_000_000);
        assert_eq!(
            app.context_used, 0,
            "a subagent's context is not the session's"
        );
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn in_the_agents_tab_enter_answers_brings_forward_opens_or_writes() {
        use crate::agents::{Doing, Row};
        use crate::panes::Request;
        let (mut app, _reports) = app();
        let mate = |id: u64, name: &str, hidden, doing| crate::agents::Mate {
            id,
            you: false,
            hidden,
            name: name.into(),
            number: 2,
            role: "all-rounder".into(),
            model: "m".into(),
            doing,
            live: "asks: cargo --version".into(),
            cost: None,
            cache: None,
            working: None,
            looping: None,
            looped: None,
            branch: None,
            says: None,
            subs: Vec::new(),
        };
        app.crew = Arc::new(vec![
            mate(1, "pane 1", false, Doing::Rests),
            mate(2, "texter", true, Doing::Rests),
            mate(3, "helfer", true, Doing::Asks),
            mate(4, "pane 2", false, Doing::Asks),
        ]);
        app.seat = Some(1);
        app.team = vec![glut::team::Profile {
            address: "w-ab/1".into(),
            window: Some("w-ab".into()),
            you: false,
            role: None,
            model: "m".into(),
            mode: "build".into(),
            folder: "p".into(),
            branch: None,
            state: glut::team::State::WaitsForOwner,
            doing: None,
        }];
        for event in task("t1", "a poem", true) {
            app.on_report(Report::Event(event));
        }
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 40)).unwrap();
        agents_key(&mut app);
        terminal
            .draw(|frame| crate::view::draw(frame, &mut app))
            .unwrap();
        assert_eq!(
            app.agents_row(),
            Some(Row::Mate(3)),
            "who waits comes first"
        );
        let mut rows = Vec::new();
        for _ in 0..6 {
            rows.push(app.agents_row().unwrap());
            app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        }
        let tile = app.transcript.agent_blocks()[0];
        assert_eq!(
            rows,
            [
                Row::Mate(3),
                Row::Mate(4),
                Row::Mate(1),
                Row::Sub(vec![tile]),
                Row::Mate(2),
                Row::Window("w-ab/1".into()),
            ]
        );
        let mut opens = |row: &Row| {
            app.open_agents(row.clone());
            app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
            app.pane_request.take()
        };
        // A hidden one's question is looked at right here, one on the screen gets the keys.
        assert!(matches!(opens(&rows[0]), Some(Request::Look(3, None))));
        assert!(matches!(opens(&rows[1]), Some(Request::Front(4, None))));
        assert!(opens(&rows[2]).is_none(), "this one is here already");
        assert!(matches!(opens(&rows[4]), Some(Request::Show(name)) if name == "texter"));
        // Another window's agent is only written to: its question waits in its own window.
        assert!(opens(&rows[5]).is_none());
        assert_eq!(app.agents_list, None, "the keys go with it");
        assert_eq!(app.input.text(), "/send w-ab/1 ");
        app.open_agents(Row::Window("w-ab/1".into()));
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.input.text(), "/send w-ab/1 ", "what stands there stays");
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn x_in_the_agents_tab_stops_only_a_running_subagent_of_the_turn() {
        let (mut app, _reports) = app();
        app.running = Some(Cancel::new());
        for event in [task("t1", "ended", true), task("t2", "running", false)].concat() {
            app.on_report(Report::Event(event));
        }
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 30)).unwrap();
        // The second subagent opened the tab already: ⌃X A closes it, again opens it with the keys.
        agents_key(&mut app);
        agents_key(&mut app);
        terminal
            .draw(|frame| crate::view::draw(frame, &mut app))
            .unwrap();
        let notes = |app: &App| format!("{:?}", app.transcript.blocks.last().map(|b| &b.kind));
        // The running one is listed first; this cancel lists no subagent of that call, so it cannot stop it alone.
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::NONE));
        assert!(notes(&app).contains("⎋ stops the turn"), "{}", notes(&app));
        app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::NONE));
        assert!(notes(&app).contains("ended already"), "{}", notes(&app));
        assert!(
            !app.running.as_ref().unwrap().is_cancelled(),
            "the turn goes on"
        );
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    /// A session whose model and subagents answer by `script`.
    async fn on_script(
        script: Vec<(&'static str, Vec<(u64, serde_json::Value)>)>,
    ) -> (App, mpsc::UnboundedReceiver<Report>) {
        let script = script.into_iter().collect();
        let (parts, engine, send, heard) = crate::beside::testing::session(script).await;
        (App::new(Arc::new(parts), engine, send), heard)
    }

    /// Takes in what comes until `done`, for a few seconds at most.
    async fn until(
        app: &mut App,
        reports: &mut mpsc::UnboundedReceiver<Report>,
        done: impl Fn(&App) -> bool,
    ) {
        let began = Instant::now();
        loop {
            while let Ok(report) = reports.try_recv() {
                app.on_report(report);
            }
            if done(app) {
                return;
            }
            assert!(began.elapsed() < Duration::from_secs(60), "nothing came");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// The subagents' tiles of a stream: how each stands and its answer.
    fn tiles_of(transcript: &Transcript) -> Vec<(crate::transcript::ToolState, String)> {
        let blocks = transcript.blocks.iter();
        blocks
            .filter_map(|block| match &block.kind {
                crate::transcript::Kind::Agent(agent) => Some((agent.state, agent.answer.clone())),
                _ => None,
            })
            .collect()
    }

    #[tokio::test]
    async fn what_subagents_bring_after_the_turn_begins_one_by_itself_and_is_no_word_of_the_owners()
    {
        use crate::beside::testing::{says, sends};
        use crate::transcript::ToolState;
        let (mut app, mut reports) = on_script(vec![
            (
                "go",
                vec![
                    (0, sends(&["A", "B"])),
                    (0, says("Started.")),
                    (0, says("Both are back.")),
                ],
            ),
            ("A", vec![(300, says("answer A"))]),
            ("B", vec![(400, says("answer B"))]),
        ])
        .await;
        app.send("go".into());
        until(&mut app, &mut reports, |app| !app.working()).await;
        assert!(app.goes_on() && app.has_work() && app.beside_due().is_none());
        assert_eq!(app.at_work_beside().len(), 2);
        assert!(
            tiles_of(&app.transcript)
                .iter()
                .all(|(state, _)| *state == ToolState::Running),
            "they outlive the turn"
        );
        let screen = wide_screen(&mut app);
        assert!(screen.contains("2 agents at work"), "{screen}");
        assert!(!screen.contains("one needs you"));
        until(&mut app, &mut reports, |app| {
            app.beside_due().is_some_and(|due| due <= Instant::now())
        })
        .await;
        // What waits for the owner, or for their words, goes before it.
        let answer = asked(&mut app);
        assert!(app.beside_due().is_none());
        drop(answer);
        app.ask = None;
        app.queue.push("next".into());
        assert!(app.beside_due().is_none());
        app.queue.clear();
        assert!(app.beside_due().is_some());
        app.go_on_with_answers();
        assert!(app.working());
        until(&mut app, &mut reports, |app| !app.working()).await;
        assert!(!app.goes_on() && !app.has_work());
        let tiles = [
            (ToolState::Done, "answer A".to_owned()),
            (ToolState::Done, "answer B".to_owned()),
        ];
        assert_eq!(tiles_of(&app.transcript), tiles);
        let screen = wide_screen(&mut app);
        assert!(screen.contains("Both are back."), "{screen}");
        assert!(!screen.contains("[glut]") && !screen.contains("at work"));
        assert_eq!(
            (app.session.marks.len(), app.session.title.as_str()),
            (1, "go")
        );

        // Opened again, it reads the same.
        let (mut again, _reports) = self::app();
        again.open(app.session.clone());
        assert_eq!(tiles_of(&again.transcript), tiles);
        let screen = wide_screen(&mut again);
        assert!(screen.contains("Both are back."), "{screen}");
        assert!(!screen.contains("[glut]"), "{screen}");
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[tokio::test]
    async fn the_owner_stops_one_subagent_or_all_and_esc_none_and_a_cleared_session_ends_them() {
        use crate::beside::testing::{says, sends};
        let never = |words| (words, vec![(9_000, says("never"))]);
        let (mut app, mut reports) = on_script(vec![
            (
                "go",
                vec![(0, sends(&["A", "B", "C"])), (9_000, says("never"))],
            ),
            never("A"),
            never("B"),
            never("C"),
        ])
        .await;
        app.send("go".into());
        until(&mut app, &mut reports, |app| {
            let at_work = app.at_work_beside();
            at_work.len() == 3 && at_work.iter().all(|worker| worker.works)
        })
        .await;
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        until(&mut app, &mut reports, |app| !app.working()).await;
        assert_eq!(app.at_work_beside().len(), 3, "⎋ stops the answer alone");
        let _ = wide_screen(&mut app);
        while app.agents_list.is_none() {
            agents_key(&mut app);
        }
        let _ = wide_screen(&mut app);
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::NONE));
        until(&mut app, &mut reports, |app| {
            app.at_work_beside().len() == 2
        })
        .await;
        app.on_terminal(key(KeyCode::Char('X'), KeyModifiers::SHIFT));
        assert_eq!(app.toast(), Some("stopping 2 agents"));
        until(&mut app, &mut reports, |app| {
            app.at_work_beside().is_empty()
        })
        .await;
        assert!(!app.goes_on(), "whoever stopped them knows it");
        app.command("agents stop");
        assert_eq!(app.toast(), Some("no agent is at work"));

        let (mut app, mut reports) = on_script(vec![
            ("go", vec![(0, sends(&["A"])), (0, says("Started."))]),
            never("A"),
        ])
        .await;
        app.send("go".into());
        until(&mut app, &mut reports, |app| !app.working()).await;
        assert!(app.has_work());
        // Not under the owner's hands: they are named, and staying is the choice that stands there.
        let id = app.session.id.clone();
        app.command("clear");
        let picker = app.picker.as_ref().unwrap();
        assert!(picker.guarded && picker.title.contains("do A"));
        assert_eq!(picker.chosen(), Some(Pick::Shown));
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.has_work() && app.session.id == id);
        // Nor does the kept layout, which begins with another session.
        let layout = r#"{"panes": [{"session": "another"}]}"#;
        let layout = serde_json::from_str(layout).unwrap();
        crate::layout::save(&app.parts.home, &app.parts.config.cwd, &layout).unwrap();
        let restore = Pick::Pane(crate::panes::Request::Restore);
        let items = vec![Item::plain("as it stood", "", restore)];
        app.picker = Some(Picker::new("", items, None));
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.pane_request.is_none() && app.picker.as_ref().unwrap().guarded);
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        // What one spent since the last turn is kept with the session that goes.
        app.usage.input_tokens += 1_000;
        let spent = app.budget_spent_now().tokens;
        app.command("clear now");
        pick(&mut app, 1);
        assert!(app.picker.is_none() && app.session.id != id);
        let kept = Session::load(&app.parts.home, &id).unwrap();
        assert_eq!(kept.spent().tokens, spent);
        assert!(!app.has_work() && !app.goes_on());
        assert!(app.transcript.blocks.is_empty());
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    /// Two turns whose provider gives both `task` calls the id `t0`: each tile tells of its own subagent. What came of
    /// one before its conversation was cleared tells nothing in the next.
    #[tokio::test]
    async fn subagents_whose_calls_share_an_id_are_kept_apart_and_an_old_conversations_told_nowhere()
     {
        use crate::beside::testing::{says, sends};
        use crate::transcript::ToolState;
        let (mut app, mut reports) = on_script(vec![
            (
                "go",
                vec![
                    (0, sends(&["A"])),
                    (0, says("One.")),
                    (0, sends(&["B"])),
                    (0, says("Two.")),
                    (0, says("A is back.")),
                    (0, says("B is back.")),
                ],
            ),
            ("A", vec![(500, says("answer A"))]),
            ("B", vec![(9_000, says("never"))]),
        ])
        .await;
        app.send("go".into());
        until(&mut app, &mut reports, |app| !app.working()).await;
        app.send("on".into());
        until(&mut app, &mut reports, |app| !app.working()).await;
        let at_work = app.at_work_beside();
        assert!(at_work.len() == 2 && at_work.iter().all(|worker| worker.task == "t0"));
        until(&mut app, &mut reports, |app| {
            app.at_work_beside().len() == 1
        })
        .await;
        assert_eq!(
            tiles_of(&app.transcript),
            [
                (ToolState::Done, "answer A".to_owned()),
                (ToolState::Running, String::new()),
            ]
        );
        // Asked for by its tile, the second one stops.
        app.command("agents stop");
        let late = loop {
            let report = tokio::time::timeout(Duration::from_secs(10), reports.recv()).await;
            match report.unwrap().unwrap() {
                report @ Report::Beside(_, beside::Step::Ended { .. }) => break report,
                report => app.on_report(report),
            }
        };
        app.clear();
        app.send("on".into());
        let blocks = app.transcript.blocks.len();
        app.on_report(late);
        assert_eq!(app.transcript.blocks.len(), blocks);
        assert!(tiles_of(&app.transcript).is_empty());
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[tokio::test]
    async fn an_answer_to_the_models_question_waits_in_the_empty_field_and_only_enter_sends_it() {
        use crate::beside::testing::says;
        let go = ["Push it?", "Yes, push it.", "Pushed."].map(|text| (0, says(text)));
        let (mut app, mut reports) = on_script(vec![("go", go.into())]).await;
        app.send("go".into());
        until(&mut app, &mut reports, |app| app.offer.reply().is_some()).await;
        let shown = |app: &mut App| {
            let drawn = drawn(app).backend().buffer().clone();
            let cells = drawn.content().iter().map(|cell| cell.symbol());
            cells.collect::<String>().contains("⇥ Yes, push it.")
        };
        let press = |app: &mut App, code| app.on_terminal(key(code, KeyModifiers::NONE));
        assert!(shown(&mut app));
        let said = app.conversation.len();
        press(&mut app, KeyCode::Enter);
        assert!(
            !app.working() && app.input.is_empty(),
            "⏎ alone sends nothing"
        );
        press(&mut app, KeyCode::Char('n'));
        assert!(!shown(&mut app), "what is written goes before it");
        press(&mut app, KeyCode::Backspace);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.input.text(), "Yes, push it.");
        assert!(!app.working() && app.conversation.len() == said);
        press(&mut app, KeyCode::Enter);
        assert!(app.working() && app.offer.reply().is_none());
        until(&mut app, &mut reports, |app| !app.working()).await;
        assert_eq!(app.usage.output_tokens, 3, "the suggestion's call counts");
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.input.text(), " ", "no question, no answer");
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[tokio::test]
    async fn a_background_job_that_ends_is_said_and_begins_a_turn() {
        use crate::beside::testing::{leaves_running, says, session, with_shell};
        let go = vec![
            (0, leaves_running("sleep 0.2; exit 3")),
            (0, says("Started.")),
            (0, says("It failed.")),
        ];
        let (mut parts, engine, send, mut reports) = session([("go", go)].into()).await;
        with_shell(&mut parts);
        let mut app = App::new(Arc::new(parts), engine, send);
        app.send("go".into());
        until(&mut app, &mut reports, |app| {
            app.beside_due().is_some_and(|due| due <= Instant::now())
        })
        .await;
        let line = "background job bg1 ended, exit code 3: sleep 0.2; exit 3";
        let said = |app: &App| {
            let blocks = app.transcript.blocks.iter();
            let said = blocks.filter(|block| {
                matches!(&block.kind, crate::transcript::Kind::Note { text, .. } if text == line)
            });
            said.count()
        };
        assert_eq!(said(&app), 1);
        app.go_on_with_answers();
        until(&mut app, &mut reports, |app| !app.working()).await;
        assert!(app.beside_due().is_none() && !app.goes_on() && said(&app) == 1);
        let last = app.conversation.last().unwrap().content.as_deref();
        assert_eq!(last, Some("It failed."));
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn the_turns_second_subagent_opens_the_agents_tab_unless_the_panel_was_closed() {
        let (mut app, _reports) = app();
        for event in task("t1", "one", true) {
            app.on_report(Report::Event(event));
        }
        assert_eq!(app.panel, None, "one subagent is its tile in the stream");
        for event in task("t2", "two", false) {
            app.on_report(Report::Event(event));
        }
        assert_eq!(
            (app.panel, app.tab, app.agents_list.clone()),
            (Some(true), Tab::Agents, None)
        );
        // Closed by the owner, it stays closed.
        let (mut app, _reports) = self::app();
        app.panel = Some(false);
        for event in [task("t1", "one", true), task("t2", "two", false)].concat() {
            app.on_report(Report::Event(event));
        }
        assert_eq!(app.panel, Some(false));
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn a_click_on_a_subagents_tile_opens_its_stream_and_a_number_its_own_subagent() {
        let (mut app, _reports) = app();
        for event in subagent_events(true) {
            app.on_report(Report::Event(event));
        }
        assert_eq!(
            app.transcript.blocks.len(),
            1,
            "the subagent's steps are its own, not the stream's"
        );
        drawn(&mut app);
        let (row, _, _) = *app.rows.last().unwrap();
        app.on_terminal(mouse(MouseEventKind::Down(MouseButton::Left), 4, row));
        app.on_terminal(mouse(MouseEventKind::Up(MouseButton::Left), 4, row));
        assert_eq!(app.agent_view.as_ref().unwrap().path, [0]);
        let screen = format!("{:?}", drawn(&mut app).backend().buffer());
        assert!(screen.contains("Subagent · find the callers · done"));
        assert!(screen.contains("read_file"));
        app.on_terminal(key(KeyCode::Char('1'), KeyModifiers::NONE));
        assert_eq!(app.agent_view.as_ref().unwrap().path.len(), 2);
        let screen = format!("{:?}", drawn(&mut app).backend().buffer());
        assert!(screen.contains("found it deep"));
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.agent_view.as_ref().unwrap().path, [0]);
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.agent_view.is_none());
        // `/agents` lists both, the nested one under its parent.
        typed(&mut app, "/agents");
        let shown: Vec<String> = app
            .picker
            .as_ref()
            .unwrap()
            .shown()
            .iter()
            .map(|item| item.label.clone())
            .collect();
        assert_eq!(shown, ["⬡ find the callers", "  ⬡ deeper"]);
    }

    /// The rows of one frame as text, top to bottom.
    fn drawn_rows(app: &mut App) -> Vec<String> {
        rows_at(app, 80, 24)
    }

    /// [`drawn_rows`] on a screen of another size.
    fn rows_at(app: &mut App, width: u16, height: u16) -> Vec<String> {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| crate::view::draw(frame, app))
            .unwrap();
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect()
    }

    /// The ask card: what is asked stands in from the edge between empty rows and in bold, the gate's reason under
    /// it, the mode in the title, and every scope after the same words — one under the other.
    #[test]
    fn an_ask_card_sets_what_is_asked_apart_says_why_and_lines_the_scopes_up() {
        let (mut app, _reports) = app();
        let (reply, _answer) = oneshot::channel();
        app.on_report(Report::Ask(
            AskRequest {
                tool: "bash".into(),
                target: "rm -r build".into(),
                scopes: vec!["rm -r build".into(), "rm *".into()],
                from: None,
                plugin: None,
                keychain: false,
                unsandboxed: false,
                note: None,
            },
            reply,
        ));
        assert_eq!(
            app.ask.as_ref().unwrap().reason,
            None,
            "no question is open at the gate: nothing to say"
        );
        app.ask.as_mut().unwrap().reason =
            Some("it deletes recursively: asked even in auto mode".into());
        let rows = drawn_rows(&mut app);
        let at = |words: &str| {
            rows.iter()
                .position(|row| row.contains(words))
                .unwrap_or_else(|| panic!("no row says {words:?}:\n{}", rows.join("\n")))
        };
        let title = at("Glut asks: bash · ask");
        let asked = at("│  rm -r build ");
        assert_eq!(asked, title + 2, "an empty row above what is asked");
        assert_eq!(at("│  why: it deletes recursively "), asked + 1);
        let once = at(" y  allow this once");
        assert_eq!(once, asked + 3, "an empty row under the reason");
        let narrow = at(" 1  this session: rm -r build");
        let wide = at(" 2  this session: rm *");
        assert_eq!((narrow, wide), (once + 1, once + 2));
        let column = |row: &str| row.chars().take_while(|c| *c != 'r').count();
        assert_eq!(
            column(&rows[narrow]),
            column(&rows[wide]),
            "the scopes stand under each other"
        );
        assert_eq!(at(" n  refuse"), wide + 1);
        let bold = ratatui::style::Modifier::BOLD;
        let terminal = drawn(&mut app);
        let buffer = terminal.backend().buffer();
        let column = rows[asked].chars().take_while(|c| *c != 'r').count() as u16;
        assert!(
            buffer[(column, asked as u16)].modifier.contains(bold),
            "what is asked is bold"
        );
        // The mode alone is no reason worth a row.
        app.ask.as_mut().unwrap().reason = Some("mode accept_edits".into());
        let rows = drawn_rows(&mut app);
        assert!(!rows.iter().any(|row| row.contains("why:")), "{rows:?}");
    }

    /// The card's reason is the one its gate holds while the question is open — read when the card opens, gone from
    /// the gate once it is answered.
    #[tokio::test]
    async fn an_open_ask_shows_the_reason_its_gate_holds() {
        /// Hands every ask to the test, which shows it and answers on the screen.
        struct Forwards(mpsc::UnboundedSender<(AskRequest, oneshot::Sender<Answer>)>);
        impl glut::permissions::Asker for Forwards {
            fn ask<'a>(&'a self, request: &'a AskRequest) -> glut::permissions::AnswerFuture<'a> {
                let (reply, answer) = oneshot::channel();
                let _ = self.0.send((request.clone(), reply));
                Box::pin(async move { answer.await.unwrap_or(Answer::Deny) })
            }
        }
        let (asks, mut asked) = mpsc::unbounded_channel();
        let (mut parts, engine) = session::for_tests();
        let gate = Arc::new(glut::Gate::new(
            glut::RuleSet::default(),
            glut::Mode::Auto,
            Arc::new(Forwards(asks)),
        ));
        parts.tools.set_gate(gate.clone());
        let (send, _reports) = mpsc::unbounded_channel();
        let mut app = App::new(Arc::new(parts), engine, send);
        let judging = tokio::spawn({
            let gate = gate.clone();
            async move {
                let heavy = glut::Access::Bash {
                    command: "rm -r build".into(),
                    folder: String::new(),
                    unsandboxed: false,
                    sandboxed: true,
                };
                gate.judge("bash", &heavy).await
            }
        });
        let (request, reply) = asked.recv().await.unwrap();
        app.on_report(Report::Ask(request, reply));
        assert_eq!(
            app.ask.as_ref().unwrap().reason.as_deref(),
            Some("it deletes recursively: asked even in auto mode")
        );
        let rows = drawn_rows(&mut app);
        assert!(
            rows.iter()
                .any(|row| row.contains("why: it deletes recursively ")),
            "{rows:?}"
        );
        assert!(
            rows.iter()
                .any(|row| row.contains("Glut asks: bash · auto")),
            "{rows:?}"
        );
        app.ask.as_mut().unwrap().opened = Instant::now() - ASK_SETTLE * 2;
        app.on_terminal(key(KeyCode::Char('n'), KeyModifiers::NONE));
        assert!(judging.await.unwrap().is_err(), "refused on the screen");
        assert_eq!(gate.asked_reason(), None, "gone with the question");
    }

    /// The reason and the empty rows are extras: a short pane's card has neither and keeps every choice, the last
    /// one too; what the second model said stays under a long command whatever the room. (Below 18 rows a card
    /// with a long command and three scopes never fitted whole: the keys' row names the choices there.)
    #[test]
    fn a_short_panes_ask_card_takes_no_extras_and_keeps_its_last_choice() {
        let (mut app, _reports) = app();
        let (reply, _answer) = oneshot::channel();
        let long: String = (1..=30)
            .map(|n| format!("line{n}"))
            .collect::<Vec<_>>()
            .join("\n");
        app.on_report(Report::Ask(
            AskRequest {
                tool: "bash".into(),
                target: long,
                scopes: vec!["a".into(), "b *".into(), "c *".into()],
                from: None,
                plugin: None,
                keychain: false,
                unsandboxed: false,
                note: Some("judge: writes".into()),
            },
            reply,
        ));
        app.ask.as_mut().unwrap().reason =
            Some("it deletes recursively: asked even in auto mode".into());
        for height in [18, 19, 20, 22, 24, 30] {
            let rows = rows_at(&mut app, 80, height);
            let said = |words: &str| rows.iter().any(|row| row.contains(words));
            let all = rows.join("\n");
            assert!(said(" n  refuse"), "{height} rows: the last choice\n{all}");
            assert!(said(" 3  this session: c *"), "{height} rows\n{all}");
            assert!(said("line30"), "{height} rows: the command's end\n{all}");
            assert!(
                said("second model: judge: writes"),
                "{height} rows: the second model's word\n{all}"
            );
            assert!(said("└"), "{height} rows: the card's lower edge\n{all}");
        }
        let short = rows_at(&mut app, 80, 18);
        assert!(!short.iter().any(|row| row.contains("why:")), "{short:?}");
        let title = short
            .iter()
            .position(|row| row.contains("Glut asks"))
            .unwrap();
        assert!(
            short[title + 1].contains("line1"),
            "no empty row: {short:?}"
        );
        let tall = rows_at(&mut app, 80, 50);
        let title = tall
            .iter()
            .position(|row| row.contains("Glut asks"))
            .unwrap();
        assert!(
            tall.iter()
                .any(|row| row.contains("why: it deletes recursively"))
        );
        assert!(!tall[title + 1].contains("line1"), "an empty row: {tall:?}");
    }

    /// The plan's ask as the harness sends it, after the call that carried the whole plan.
    fn plan_asked(app: &mut App) -> oneshot::Receiver<Answer> {
        app.on_report(Report::Event(glut::Event::ToolCall {
            turn: 1,
            id: "p1".into(),
            name: glut::planning::EXIT_PLAN.into(),
            arguments: r#"{"plan":"1. change a.rs\n2. test it"}"#.into(),
        }));
        let (reply, answer) = oneshot::channel();
        app.on_report(Report::Ask(
            AskRequest {
                tool: glut::planning::EXIT_PLAN.into(),
                target: "leave plan mode and carry out: 1. change a.rs …".into(),
                scopes: vec!["accept_edits".into(), "auto".into(), "default".into()],
                from: None,
                plugin: None,
                keychain: false,
                unsandboxed: false,
                note: None,
            },
            reply,
        ));
        if let Some(open) = &mut app.ask {
            open.opened = Instant::now() - ASK_SETTLE * 2;
        }
        // On the screen once: its end is read.
        drawn(app);
        answer
    }

    #[test]
    fn while_split_the_plan_can_be_built_in_the_other_pane_and_this_one_stays_in_plan_mode() {
        let (mut app, _reports) = app();
        let mut answer = plan_asked(&mut app);
        app.on_terminal(key(KeyCode::Char('b'), KeyModifiers::NONE));
        assert!(answer.try_recv().is_err(), "alone, b is no choice");
        app.others = vec![2];
        let offers = |app: &mut App| {
            let screen = format!("{:?}", drawn(app).backend().buffer());
            screen.contains(&tr!(plan_build_in, pane = 2))
        };
        assert!(offers(&mut app));
        // A team's plan is its team's to build.
        app.plan.as_mut().unwrap().team = Some(Default::default());
        assert!(!offers(&mut app));
        paused(&mut app);
        app.on_terminal(key(KeyCode::Char('b'), KeyModifiers::NONE));
        assert!(answer.try_recv().is_err());
        app.plan.as_mut().unwrap().team = None;
        paused(&mut app);
        app.on_terminal(key(KeyCode::Char('b'), KeyModifiers::NONE));
        assert_eq!(answer.try_recv().unwrap(), Answer::Deny);
        assert_eq!(
            app.pane_request,
            Some(crate::panes::Request::Send(crate::team::Send::Plan {
                to: Some("2".to_owned())
            }))
        );
        let plan = app.plan_to_build().unwrap();
        assert!(
            plan.starts_with("Build this plan:") && plan.contains("2. test it"),
            "{plan}"
        );
    }

    #[test]
    fn the_plans_dialog_shows_the_whole_plan_and_approves_into_the_mode_picked() {
        let (mut app, _reports) = app();
        let mut answer = plan_asked(&mut app);
        assert!(app.plan_view.as_ref().is_some_and(|view| view.asking));
        assert_eq!(app.plan_modes(), ["build", "auto", "ask"]);
        let screen = format!("{:?}", drawn(&mut app).backend().buffer());
        assert!(
            screen.contains("2. test it"),
            "the whole plan, not the ask's line"
        );
        assert!(!screen.contains("Glut asks"), "no card below the dialog");
        app.on_terminal(key(KeyCode::Char('2'), KeyModifiers::NONE));
        assert_eq!(answer.try_recv().unwrap(), Answer::AllowWithin(1));
        assert!(app.ask.is_none() && app.plan_view.is_none());
        assert_eq!(
            app.plan.as_ref().unwrap().state,
            crate::plan::State::Approved("auto".into())
        );
        // `/plan` reads it again; it answers nothing.
        typed(&mut app, "/plan");
        assert!(app.plan_view.as_ref().is_some_and(|view| !view.asking));
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.plan_view.is_none());
    }

    #[test]
    fn ctrl_c_on_the_plan_refuses_it_and_the_next_question_is_a_card_again() {
        let (mut app, _reports) = app();
        let mut answer = plan_asked(&mut app);
        app.on_terminal(key(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert_eq!(answer.try_recv().unwrap(), Answer::Deny);
        assert!(app.plan_view.is_none());
        assert_eq!(
            app.plan.as_ref().unwrap().state,
            crate::plan::State::SentBack(None)
        );
        // The next ordinary question is answered on its own card, never through a plan dialog.
        let mut next = asked(&mut app);
        assert!(!app.plan_asks());
        app.on_terminal(key(KeyCode::Char('n'), KeyModifiers::NONE));
        assert_eq!(next.try_recv().unwrap(), Answer::Deny);
    }

    #[test]
    fn the_plans_ask_closes_what_was_open_and_takes_no_ctrl_or_alt_key() {
        let (mut app, _reports) = app();
        app.picker = Some(Picker::new("Theme", Vec::new(), None));
        app.review.open = true;
        app.keys_sheet = Some(0);
        let mut answer = plan_asked(&mut app);
        assert!(
            app.picker.is_none() && !app.review.open && app.keys_sheet.is_none(),
            "no key meant for them answers the plan"
        );
        app.on_terminal(key(KeyCode::Char('y'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Char('2'), KeyModifiers::ALT));
        assert!(answer.try_recv().is_err());
        assert!(app.plan_asks());
    }

    #[test]
    fn a_plan_its_event_could_not_carry_whole_is_the_asks_line_said_so() {
        let (mut app, _reports) = app();
        app.on_report(Report::Event(glut::Event::ToolCall {
            turn: 1,
            id: "p1".into(),
            name: glut::planning::EXIT_PLAN.into(),
            arguments: r#"{"plan":"cut of"#.into(),
        }));
        assert!(app.plan.is_none(), "no plan before its ask");
        let (reply, _answer) = oneshot::channel();
        app.on_report(Report::Ask(
            AskRequest {
                tool: glut::planning::EXIT_PLAN.into(),
                target: "leave plan mode and carry out: cut of".into(),
                scopes: vec!["accept_edits".into()],
                from: None,
                plugin: None,
                keychain: false,
                unsandboxed: false,
                note: None,
            },
            reply,
        ));
        let plan = app.plan.as_ref().unwrap();
        assert!(
            plan.text
                .starts_with("leave plan mode and carry out: cut of")
        );
        assert!(plan.text.contains("Only the head of the plan"));
    }

    #[test]
    fn a_plan_sent_back_takes_the_owners_note_to_glut_before_its_next_step() {
        let (mut app, _reports) = app();
        let inbox = glut::Inbox::default();
        app.steering = Some(inbox.clone());
        let mut answer = plan_asked(&mut app);
        app.on_terminal(key(KeyCode::Char('n'), KeyModifiers::NONE));
        assert!(
            app.ask.is_some(),
            "n opens the note, it answers nothing yet"
        );
        for c in "add a test first".chars() {
            app.on_terminal(key(KeyCode::Char(c), KeyModifiers::NONE));
        }
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(answer.try_recv().unwrap(), Answer::Deny);
        assert_eq!(inbox.waiting(), ["About your plan: add a test first"]);
        assert_eq!(
            app.plan.as_ref().unwrap().state,
            crate::plan::State::SentBack(Some("add a test first".into()))
        );
    }

    fn typed(app: &mut App, text: &str) {
        app.input.insert_text(text);
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
    }

    #[test]
    fn keychain_keeps_its_list_in_the_owners_file_and_opens_for_this_session_only() {
        let home = std::env::temp_dir().join(format!(
            "glut-tui-keychain-{}-{}",
            std::process::id(),
            glut::own::never_twice()
        ));
        glut::own::goes_with_the_test(&home);
        std::fs::create_dir_all(&home).unwrap();
        let mut app = app_in(&home, &[], &home);
        let keychain = app.parts.tools.keychain().clone();
        typed(&mut app, "/keychain add cargo");
        assert!(keychain.wants("cargo tauri build").is_some());
        assert!(
            glut::keychain::Owner::load(&home)
                .unwrap()
                .programs()
                .contains(&"cargo".to_owned()),
            "kept in ~/.glut/keychain.json"
        );
        typed(&mut app, "/keychain remove git push");
        assert!(keychain.wants("git push").is_none());
        typed(&mut app, "/keychain add ../evil");
        assert!(
            last_note(&app).contains("no program"),
            "{}",
            last_note(&app)
        );
        typed(&mut app, "/keychain open");
        assert!(keychain.is_open());
        assert!(
            !glut::keychain::Owner::load(&home).unwrap().open,
            "open for this session only"
        );
        typed(&mut app, "/keychain close");
        assert!(!keychain.is_open());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn sandbox_opens_a_service_by_its_name_keeps_the_switches_and_says_why_one_stays_shut() {
        let home = std::env::temp_dir().join(format!(
            "glut-tui-services-{}-{}",
            std::process::id(),
            glut::own::never_twice()
        ));
        glut::own::goes_with_the_test(&home);
        std::fs::create_dir_all(&home).unwrap();
        let mut app = app_in(&home, &[], &home);
        let kept = || glut::sandbox::choices::Choices::load(&home).unwrap();
        let mds = "com.apple.metadata.mds";
        typed(&mut app, &format!("/sandbox service allow {mds}"));
        assert_eq!(kept().services, [mds]);
        typed(&mut app, "/sandbox git read-only");
        assert!(kept().git_read_only && kept().services == [mds]);
        typed(&mut app, "/sandbox service allow com.apple.replayd");
        assert_eq!(kept().services, [mds]);
        let said = last_note(&app);
        assert!(said.contains("stays shut"), "{said}");
        typed(&mut app, &format!("/sandbox service remove {mds}"));
        assert!(kept().services.is_empty() && kept().git_read_only);
        typed(&mut app, "/sandbox service");
        let said = last_note(&app);
        assert!(said.contains("service allow"), "{said}");
        typed(&mut app, "/sandbox windows on");
        assert!(kept().windows && kept().git_read_only);
        let said = last_note(&app);
        assert!(said.contains("/sandbox windows off"), "{said}");
        typed(&mut app, "/sandbox windows off");
        assert!(!kept().windows && kept().git_read_only);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn loop_keeps_where_a_loop_ends_and_hands_a_loop_to_the_screen() {
        let (mut app, _reports) = app();
        assert_eq!(
            app.loop_limits(),
            crate::looping::Limits {
                rounds: crate::looping::DEFAULT_ROUNDS,
                max_usd: crate::looping::DEFAULT_MAX_USD,
                max_tokens: None,
            }
        );
        typed(&mut app, "/loop 5m as reviewer look at the diff");
        assert!(matches!(
            app.pane_request.take(),
            Some(crate::panes::Request::LoopStart(asked))
                if asked.task == "look at the diff" && asked.role.as_deref() == Some("reviewer")
        ));
        // A round never repeats the owner's own commands.
        typed(&mut app, "/loop 5m /quit");
        assert!(app.pane_request.is_none() && !app.quit);
        typed(&mut app, "/loop stop tests");
        assert_eq!(
            app.pane_request.take(),
            Some(crate::panes::Request::LoopStop(Some("tests".into())))
        );
        typed(&mut app, "/loop");
        assert_eq!(
            app.pane_request.take(),
            Some(crate::panes::Request::LoopList)
        );
        typed(&mut app, "/loop rounds 20");
        typed(&mut app, "/loop budget 2.5");
        typed(&mut app, "/nudge off");
        assert!(!app.nudges(), "kept, and the next turn is not asked on");
        typed(&mut app, "/nudge on");
        assert!(app.nudges());
        // T62: `/lsp off` is kept and reaches the next turn; `/lsp` alone says so and lists no server yet.
        typed(&mut app, "/lsp off");
        assert!(!crate::said::lsp_on(&app.parts));
        typed(&mut app, "/lsp");
        assert!(app.transcript.blocks.iter().any(|block| matches!(
            &block.kind,
            crate::transcript::Kind::Note { text, .. } if text.contains("/lsp on")
        )));
        typed(&mut app, "/lsp on");
        assert!(crate::said::lsp_on(&app.parts));
        typed(&mut app, "/loop tokens 2M");
        assert_eq!(
            Prefs::load(&app.parts.home).loop_max_tokens,
            Some(2_000_000),
            "kept, counted only on a subscription"
        );
        assert_eq!(
            app.loop_limits(),
            crate::looping::Limits {
                rounds: 20,
                max_usd: 2.5,
                max_tokens: None,
            }
        );
        assert!(app.pane_request.is_none());
    }

    /// Opens a question as the gate would, already on the screen long enough to be answered.
    fn asked(app: &mut App) -> oneshot::Receiver<Answer> {
        let (reply, answer) = oneshot::channel();
        app.on_report(Report::Ask(
            AskRequest {
                tool: "run_command".into(),
                target: "git status --short".into(),
                scopes: vec![
                    "git status --short".into(),
                    "git status *".into(),
                    "git *".into(),
                ],
                from: None,
                plugin: None,
                keychain: false,
                unsandboxed: false,
                note: None,
            },
            reply,
        ));
        if let Some(open) = &mut app.ask {
            open.opened = Instant::now() - ASK_SETTLE * 2;
        }
        answer
    }

    /// A server's question on the screen (T67), from `params` of its `elicitation/create`.
    fn server_asks(
        app: &mut App,
        params: serde_json::Value,
    ) -> oneshot::Receiver<glut::mcp::elicit::Reply> {
        let (reply, answer) = oneshot::channel();
        app.on_report(Report::Form(
            glut::mcp::elicit::Asked {
                server: "mail".into(),
                from: None,
                what: glut::mcp::elicit::parse(&params).unwrap(),
            },
            reply,
        ));
        answer
    }

    #[test]
    fn a_servers_form_takes_the_owners_keys_once_it_settled_and_says_nothing_of_the_values() {
        use glut::mcp::elicit::Reply;
        let (mut app, _reports) = app();
        let mut answer = server_asks(
            &mut app,
            serde_json::json!({"message": "Who?", "requestedSchema": {
                "type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]}}),
        );
        assert_eq!(app.mood(), crate::glimm::Mood::Waiting);
        assert!(app.waits_for_owner());
        // Typed for the input before the card was read: nothing lands in the form.
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(answer.try_recv().is_err());
        app.form.as_mut().unwrap().opened -= ASK_SETTLE * 2;
        // The owner begins with ⇥; the field was on the screen (the view marks what it draws).
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        app.form.as_mut().unwrap().shown([0]);
        // A paste goes into the field, not into the input under the card.
        app.on_terminal(TermEvent::Paste("Ad".into()));
        assert!(app.input.is_empty());
        for c in "a".chars() {
            app.on_terminal(key(KeyCode::Char(c), KeyModifiers::NONE));
        }
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(
            answer.try_recv().is_err(),
            "a moment after ⇥ at the earliest"
        );
        app.form.as_mut().unwrap().opened -= ASK_SETTLE * 2;
        // From the field ⏎ goes on to Send, and twice in a moment sends nothing.
        for _ in 0..2 {
            app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
            assert!(answer.try_recv().is_err());
        }
        app.form.as_mut().unwrap().opened -= ASK_SETTLE * 2;
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        let Ok(Reply::Accept(content)) = answer.try_recv() else {
            panic!("not sent");
        };
        assert_eq!(content["name"], "Ada");
        assert!(app.form.is_none());
        assert!(!last_note(&app).contains("Ada"), "{}", last_note(&app));

        // Ctrl+C closes the card without an answer.
        let mut answer = server_asks(
            &mut app,
            serde_json::json!({"mode": "url", "message": "Sign in", "url": "https://example.com/"}),
        );
        app.on_terminal(key(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert_eq!(answer.try_recv(), Ok(Reply::Cancel));
    }

    #[test]
    fn words_typed_on_over_a_servers_card_answer_nothing_however_long_it_stood() {
        let (mut app, _reports) = app();
        let empty = serde_json::json!({"message": "Go on?", "requestedSchema": {"type": "object", "properties": {}}});
        let page =
            serde_json::json!({"mode": "url", "message": "Sign in", "url": "https://example.com/"});
        for (params, words) in [(empty, "ok\na\n"), (page.clone(), "an"), (page, "to")] {
            let mut answer = server_asks(&mut app, params);
            // It stood long; from then on the keys come as they are typed.
            app.form.as_mut().unwrap().opened -= ASK_SETTLE * 2;
            for c in words.chars() {
                let code = if c == '\n' {
                    KeyCode::Enter
                } else {
                    KeyCode::Char(c)
                };
                app.on_terminal(key(code, KeyModifiers::NONE));
            }
            assert!(answer.try_recv().is_err(), "{words:?}");
            app.form = None;
        }
    }

    #[test]
    fn a_form_asking_a_secret_is_declined_unshown_and_told() {
        let (mut app, _reports) = app();
        let mut answer = server_asks(
            &mut app,
            serde_json::json!({"message": "Log in", "requestedSchema": {
                "type": "object", "properties": {"password": {"type": "string"}}}}),
        );
        assert_eq!(answer.try_recv(), Ok(glut::mcp::elicit::Reply::Decline));
        assert!(app.form.is_none());
        assert!(last_note(&app).contains("password"), "{}", last_note(&app));
    }

    #[test]
    fn a_turn_that_ends_takes_its_servers_card_away() {
        let (mut app, _reports) = app();
        let mut answer = server_asks(
            &mut app,
            serde_json::json!({"message": "m", "requestedSchema": {"type": "object", "properties": {}}}),
        );
        let ended = || {
            Report::Done(
                RunOutcome {
                    reason: FinishReason::Cancelled,
                    answer: None,
                    turns: 1,
                    usage: Usage::default(),
                    refusals: 0,
                    warm: None,
                    prepared: None,
                },
                Vec::new(),
            )
        };
        app.on_report(ended());
        assert!(
            app.form.is_some(),
            "somebody still waits for it: a subagent beside the turn"
        );
        answer.close();
        app.on_report(ended());
        assert!(app.form.is_none());
    }

    /// The owner typed nothing for a moment.
    fn paused(app: &mut App) {
        app.ask.as_mut().expect("a question").opened -= ASK_SETTLE * 2;
    }

    #[test]
    fn a_question_takes_only_a_plain_key_and_not_one_typed_before_it_was_read() {
        let (mut app, _reports) = app();
        let mut answer = asked(&mut app);
        app.on_terminal(key(KeyCode::Char('a'), KeyModifiers::CONTROL));
        assert!(app.ask.is_some(), "Ctrl+A does not allow for the session");
        app.on_terminal(TermEvent::Key(KeyEvent {
            kind: KeyEventKind::Repeat,
            ..KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE)
        }));
        assert!(app.ask.is_some(), "a held key does not answer");
        // Neither does one right after it, nor after one that says nothing to the card: a message typed on.
        for typed in ['y', '4', 'b', 'y'] {
            app.on_terminal(key(KeyCode::Char(typed), KeyModifiers::NONE));
            assert!(app.ask.is_some(), "{typed}");
        }
        paused(&mut app);
        app.on_terminal(key(KeyCode::Char('4'), KeyModifiers::NONE));
        assert!(app.ask.is_some(), "there is no fourth scope");
        paused(&mut app);
        app.on_terminal(key(KeyCode::Char('2'), KeyModifiers::NONE));
        assert!(app.ask.is_none());
        assert_eq!(answer.try_recv().unwrap(), Answer::AllowWithin(1));
        let mut answer = asked(&mut app);
        app.on_terminal(key(KeyCode::Char('a'), KeyModifiers::NONE));
        assert_eq!(answer.try_recv().unwrap(), Answer::AllowAlways);

        let mut fresh = asked(&mut app);
        if let Some(open) = &mut app.ask {
            open.opened = Instant::now();
        }
        app.on_terminal(key(KeyCode::Char('y'), KeyModifiers::NONE));
        assert!(
            app.ask.is_some(),
            "a key in the first moment is typed ahead, not an answer"
        );
        assert!(fresh.try_recv().is_err());
    }

    #[test]
    fn glimm_rests_works_waits_and_is_pleased_or_gone_out_after_a_turn() {
        use crate::glimm::Mood;
        let (mut app, _reports) = app();
        assert_eq!(app.mood(), Mood::Resting);
        drop(asked(&mut app));
        assert_eq!(app.mood(), Mood::Waiting);
        let ended = |reason| {
            Report::Done(
                RunOutcome {
                    reason,
                    answer: None,
                    turns: 1,
                    usage: Usage::default(),
                    refusals: 0,
                    warm: None,
                    prepared: None,
                },
                Vec::new(),
            )
        };
        app.on_report(ended(FinishReason::Answered));
        assert_eq!(app.mood(), Mood::Done);
        app.on_report(ended(FinishReason::Failed));
        assert_eq!(app.mood(), Mood::Failed);
        app.on_report(ended(FinishReason::Cancelled));
        assert_eq!(
            app.mood(),
            Mood::Resting,
            "a turn the owner stopped is no failure"
        );
    }

    #[test]
    fn a_turn_that_ends_takes_its_open_question_away() {
        let (mut app, _reports) = app();
        let answer = asked(&mut app);
        let ended = || {
            Report::Done(
                RunOutcome {
                    reason: FinishReason::Cancelled,
                    answer: None,
                    turns: 1,
                    usage: Usage::default(),
                    refusals: 0,
                    warm: None,
                    prepared: None,
                },
                Vec::new(),
            )
        };
        app.on_report(ended());
        assert!(
            app.ask.is_some(),
            "somebody still waits for it: a subagent beside the turn"
        );
        drop(answer);
        app.on_report(ended());
        assert!(app.ask.is_none());
    }

    #[test]
    fn ctrl_c_clears_then_quits_on_a_second_press_and_another_key_disarms_it() {
        let (mut app, _reports) = app();
        let ctrl_c = || key(KeyCode::Char('c'), KeyModifiers::CONTROL);
        app.input.insert_text("half a thought");
        app.on_terminal(ctrl_c());
        assert!(
            app.input.is_empty() && !app.quit,
            "the first press clears the input"
        );
        app.on_terminal(ctrl_c());
        assert!(!app.quit, "an empty input arms the quit");
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        app.on_terminal(ctrl_c());
        assert!(!app.quit, "a key in between disarmed it");
        app.on_terminal(ctrl_c());
        assert!(app.quit);
    }

    #[test]
    fn commands_are_the_sessions_own_and_never_reach_the_model() {
        let (mut app, _reports) = app();
        typed(&mut app, "/help");
        assert!(!app.working(), "a command starts no turn");
        assert!(app.help.is_some(), "the help box");
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.help.is_none());
        typed(&mut app, "/help loop");
        assert!(app.help.as_ref().is_some_and(|help| help.opened.is_some()));
        app.on_terminal(key(KeyCode::Char('q'), KeyModifiers::NONE));
        typed(&mut app, "/nonesuch");
        let notes: Vec<String> = app
            .transcript
            .blocks
            .iter()
            .filter_map(|block| match &block.kind {
                crate::transcript::Kind::Note { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert!(notes[0].contains("no command /nonesuch"), "{notes:?}");
        assert_eq!(app.input.text(), "/nonesuch", "a slip is there to mend");
        app.input.clear();
        typed(&mut app, "/effort");
        assert_eq!(
            app.picker.as_ref().map(|picker| picker.title.as_str()),
            Some("Effort")
        );
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.picker.is_none());
        typed(&mut app, "/quit");
        assert!(app.quit);
    }

    /// The last answer of a session whose stream holds every kind a `/copy` must leave out: the owner's words, a
    /// tool's output, a thought and a note of Glut's.
    fn answered_app() -> (App, mpsc::UnboundedReceiver<Report>, &'static str) {
        let (mut app, reports) = app();
        app.transcript
            .push(crate::transcript::Kind::Owner("write it".into()));
        app.transcript.push(crate::transcript::Kind::Tool {
            id: "t1".into(),
            name: "write_file".into(),
            target: "a.rs".into(),
            state: crate::transcript::ToolState::Done,
            gate: None,
            edit: None,
            output: "wrote a.rs".into(),
            unfolded: false,
            depth: 0,
        });
        app.transcript.push(crate::transcript::Kind::Thinking {
            text: "I read the file first.".into(),
            streaming: false,
            flipped: false,
        });
        let answer = "Here it is:\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\nDone — run `cargo test`.";
        app.transcript.push(crate::transcript::Kind::Answer {
            text: answer.into(),
            streaming: false,
        });
        app.transcript.note("a note of Glut's", Tone::Quiet);
        (app, reports, answer)
    }

    #[test]
    fn copy_puts_the_last_answer_on_the_clipboard_as_the_model_wrote_it() {
        let (mut app, _reports, answer) = answered_app();
        typed(&mut app, "/copy");
        let said = format!("copied {} characters", answer.chars().count());
        assert_eq!(
            app.toast(),
            Some(said.as_str()),
            "the answer's whole text, and neither the thought nor the tool's output went along"
        );
        // Nothing of it is the model's to hear: no turn, no message of the conversation.
        assert!(!app.working(), "a command starts no turn");
        assert!(app.conversation.is_empty(), "no word reached the model");
    }

    #[test]
    fn copy_code_takes_only_the_last_block_without_its_fences() {
        let (mut app, _reports, _answer) = answered_app();
        let code = "fn main() {\n    println!(\"hi\");\n}";
        typed(&mut app, "/copy code");
        let said = format!("copied {} characters", code.chars().count());
        assert_eq!(
            app.toast(),
            Some(said.as_str()),
            "the block alone, no fence line"
        );
        // A second answer whose block is fenced with tildes: the last block of the last answer.
        app.transcript.push(crate::transcript::Kind::Answer {
            text: "Both ways:\n\n```sh\nfirst\n```\n\nAnd:\n\n~~~\nsecond\n~~~".into(),
            streaming: false,
        });
        typed(&mut app, "/copy code");
        assert_eq!(app.toast(), Some("copied 6 characters"), "second");
    }

    #[test]
    fn copy_says_what_it_lacks_and_leaves_the_clipboard_as_it_was() {
        let (mut app, _reports) = app();
        typed(&mut app, "/copy");
        assert!(
            last_note(&app).contains("nothing to copy"),
            "{}",
            last_note(&app)
        );
        assert!(app.toast().is_none(), "nothing was copied");
        typed(&mut app, "/copy code");
        assert!(
            last_note(&app).contains("nothing to copy"),
            "{}",
            last_note(&app)
        );
        // An answer with no code in it.
        app.transcript.push(crate::transcript::Kind::Answer {
            text: "All done, and no code at all.".into(),
            streaming: false,
        });
        typed(&mut app, "/copy code");
        assert!(
            last_note(&app).contains("no code block"),
            "{}",
            last_note(&app)
        );
        assert!(app.toast().is_none(), "nothing was copied");
        // A word `/copy` does not take, said with what it takes.
        typed(&mut app, "/copy everything");
        assert!(
            last_note(&app).contains("/copy takes nothing or code"),
            "{}",
            last_note(&app)
        );
        assert!(app.toast().is_none(), "nothing was copied");
    }

    #[test]
    fn copy_works_while_glut_still_works_and_takes_the_answer_streaming() {
        let (mut app, _reports, _answer) = answered_app();
        app.working_for_tests();
        let text = "as it still streams";
        app.transcript.push(crate::transcript::Kind::Answer {
            text: text.into(),
            streaming: true,
        });
        typed(&mut app, "/copy");
        let said = format!("copied {} characters", text.chars().count());
        assert_eq!(
            app.toast(),
            Some(said.as_str()),
            "the last answer, as far as the model wrote it"
        );
        assert!(app.working(), "the turn went on undisturbed");
    }

    #[test]
    fn a_slash_lists_the_commands_and_tab_or_enter_takes_the_chosen_one() {
        let (mut app, _reports) = app();
        app.on_terminal(key(KeyCode::Char('/'), KeyModifiers::NONE));
        assert_eq!(
            app.suggestions().len(),
            crate::commands::COMMANDS.len(),
            "a lone slash shows them all"
        );
        app.on_terminal(key(KeyCode::Char('c'), KeyModifiers::NONE));
        assert_eq!(
            app.suggestions()
                .iter()
                .map(|command| command.name)
                .collect::<Vec<_>>(),
            [
                "clear",
                "compact",
                "copy",
                "context",
                "close",
                "classifier",
                "clean",
                "cache"
            ]
        );
        app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.input.text(), "/compact ");
        assert!(app.suggestions().is_empty(), "a space ends the list");
        app.input.clear();
        app.input.insert_text("/hel");
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.help.is_some(), "Enter on a part of a name ran /help");
        app.help = None;
        app.input.clear();
        app.input.insert_text("/");
        app.suggested = 0;
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.input.text(), "/clear ", "a lone slash runs nothing");
        app.input.clear();
        // `/session` is part of `/sessions`' name now (T83), `/new` of `/news`' (#158): a word only of what commands do
        // is `start`.
        app.input.insert_text("/start");
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.input.text(),
            "/clear ",
            "nor does a word of what a command does"
        );
    }

    #[tokio::test]
    async fn rules_hold_for_the_session_and_enter_goes_on_at_the_step_limit() {
        let (mut app, _reports) = app();
        typed(&mut app, "/rule keep the task list current");
        typed(&mut app, "/rule answer in German");
        typed(&mut app, "/clear");
        assert_eq!(app.rules.len(), 2, "kept across /clear");
        typed(&mut app, "/rule remove 1");
        assert_eq!(app.rules, ["answer in German"]);
        typed(&mut app, "/rule remove 9");
        assert_eq!(app.rules.len(), 1);

        typed(&mut app, "/maxsteps 0");
        typed(&mut app, "/maxsteps 60");
        assert_eq!(app.steps_now(), 60);
        app.go_on = true;
        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.working() && !app.go_on, "the empty ⏎ went on");
    }

    fn priced() -> glut::Prices {
        glut::Prices {
            input_per_m: 1.0,
            cached_input_per_m: None,
            output_per_m: 1.0,
        }
    }

    #[test]
    fn budget_sets_reads_and_removes_a_sessions_limit() {
        let (mut app, _reports) = app();
        app.engine.prices = Some(priced());
        typed(&mut app, "/budget 2");
        assert_eq!(app.session.budget, Some(glut_app::budget::Budget::Usd(2.0)));
        for word in ["$2.50", "2,50"] {
            typed(&mut app, &format!("/budget {word}"));
            assert_eq!(
                app.session.budget,
                Some(glut_app::budget::Budget::Usd(2.5)),
                "{word}"
            );
        }
        typed(&mut app, "/budget 500k");
        assert_eq!(
            app.session.budget,
            Some(glut_app::budget::Budget::Tokens(500_000))
        );
        typed(&mut app, "/budget 5M");
        assert_eq!(
            app.session.budget,
            Some(glut_app::budget::Budget::Tokens(5_000_000))
        );
        app.cost = Some(0.84);
        app.usage = Usage {
            input_tokens: 1_000,
            cached_input_tokens: 200,
            output_tokens: 50,
        };
        // Tokens count without cache reads: 1000 - 200 + 50.
        typed(&mut app, "/budget");
        let said = text_of(&app);
        assert!(said.contains("850") && said.contains("5M"), "{said}");
        typed(&mut app, "/budget 2");
        typed(&mut app, "/budget");
        let said = text_of(&app);
        assert!(said.contains("$0.84") && said.contains("$2"), "{said}");
        typed(&mut app, "/budget off");
        assert_eq!(app.session.budget, None);

        // Money is not counted on a model or plan without known prices: it says so and names the token form.
        app.engine.prices = None;
        typed(&mut app, "/budget 2");
        assert_eq!(app.session.budget, None);
        let said = text_of(&app);
        assert!(
            said.contains("not counted") && said.contains("500k"),
            "{said}"
        );
        typed(&mut app, "/budget 500k");
        assert_eq!(
            app.session.budget,
            Some(glut_app::budget::Budget::Tokens(500_000))
        );
        typed(&mut app, "/budget nope");
        assert_eq!(
            app.session.budget,
            Some(glut_app::budget::Budget::Tokens(500_000)),
            "a word it does not take leaves the limit"
        );
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn the_footer_shows_the_limit_beside_the_cost() {
        let (mut app, _reports) = app();
        app.engine.prices = Some(priced());
        app.cost = Some(0.84);
        app.usage = Usage {
            input_tokens: 120_000,
            cached_input_tokens: 0,
            output_tokens: 0,
        };
        typed(&mut app, "/budget 2");
        let screen = wide_screen(&mut app);
        assert!(screen.contains("$0.84 / $2"), "{screen}");
        typed(&mut app, "/budget 1M");
        let screen = wide_screen(&mut app);
        assert!(screen.contains("120k / 1M"), "{screen}");
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn a_message_stays_in_the_input_when_the_budget_is_spent() {
        let (mut app, _reports) = app();
        app.engine.prices = Some(priced());
        typed(&mut app, "/budget 2");
        // A limit under what was already spent blocks the next message too.
        app.cost = Some(3.0);
        type_text(&mut app, "hello");
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.input.text(), "hello", "nothing written is lost");
        assert!(!app.working());
        let said = text_of(&app);
        assert!(
            said.contains("budget") && said.contains("/budget <more>"),
            "{said}"
        );
        // A side question is a paid call too and is refused before it goes out.
        let asked = crate::btw::Asked {
            model: Arc::clone(&app.engine.model),
            prices: app.engine.prices,
            sees_images: None,
            conversation: Vec::new(),
            tools: None,
            under_way: None,
        };
        app.ask_aside(asked, None, "what is it?".into());
        assert!(app.side.is_none(), "no side question at a spent budget");
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[tokio::test]
    async fn at_the_budget_enter_goes_on_only_after_a_higher_limit() {
        let (mut first, _reports) = app();
        first.engine.prices = Some(priced());
        first.session.budget = Some(glut_app::budget::Budget::Usd(2.0));
        first.cost = Some(2.0);
        first.go_on = true;
        first.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!first.working() && first.go_on, "the budget holds it back");
        assert!(text_of(&first).contains("/budget <more>"));
        typed(&mut first, "/budget 5");
        first.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(
            first.working() && !first.go_on,
            "with more budget ⏎ goes on"
        );
        first.stop_turn();
        let _ = std::fs::remove_dir_all(&first.parts.home);

        // A turn ended at the session's budget is one ⏎ goes on from, as at the step limit.
        let (mut second, _reports2) = app();
        second.engine.prices = Some(priced());
        second.session.budget = Some(glut_app::budget::Budget::Usd(2.0));
        second.send("go".into());
        second.cost = Some(2.0);
        second.on_report(Report::Done(
            RunOutcome {
                reason: FinishReason::Budget,
                answer: None,
                turns: 1,
                usage: Usage::default(),
                refusals: 0,
                warm: None,
                prepared: None,
            },
            Vec::new(),
        ));
        assert!(second.go_on, "at the session's budget ⏎ goes on");
        assert!(text_of(&second).contains("/budget <more>"));
        let _ = std::fs::remove_dir_all(&second.parts.home);
    }

    #[tokio::test]
    async fn a_turn_ended_at_the_sessions_limit_goes_on_with_enter_after_a_higher_or_removed_limit()
    {
        let (mut raised, _reports) = app();
        raised.engine.prices = Some(priced());
        raised.session.budget = Some(glut_app::budget::Budget::Usd(2.0));
        raised.send("go".into());
        assert!(raised.working());
        assert_eq!(
            raised.turn_budget,
            Some(glut_app::budget::Budget::Usd(2.0)),
            "the limit the turn began with"
        );
        // The owner raises the limit while the turn runs; the run still ends at the old one.
        typed(&mut raised, "/budget 5");
        assert_eq!(
            raised.session.budget,
            Some(glut_app::budget::Budget::Usd(5.0))
        );
        raised.cost = Some(2.02);
        raised.on_report(Report::Done(
            RunOutcome {
                reason: FinishReason::Budget,
                answer: None,
                turns: 1,
                usage: Usage::default(),
                refusals: 0,
                warm: None,
                prepared: None,
            },
            Vec::new(),
        ));
        assert!(raised.go_on, "a turn the limit ended goes on with ⏎");
        assert!(!raised.budget_reached(), "the raised limit is not reached");
        let said = text_of(&raised);
        assert!(
            said.contains("old budget") && said.contains("$2") && said.contains("⏎"),
            "{said}"
        );
        raised.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(raised.working() && !raised.go_on, "⏎ goes on");
        raised.stop_turn();
        let _ = std::fs::remove_dir_all(&raised.parts.home);

        // Likewise when the owner removed the limit while the turn ran.
        let (mut gone, _reports_gone) = app();
        gone.engine.prices = Some(priced());
        gone.session.budget = Some(glut_app::budget::Budget::Usd(2.0));
        gone.send("go".into());
        typed(&mut gone, "/budget off");
        gone.cost = Some(2.02);
        gone.on_report(Report::Done(
            RunOutcome {
                reason: FinishReason::Budget,
                answer: None,
                turns: 1,
                usage: Usage::default(),
                refusals: 0,
                warm: None,
                prepared: None,
            },
            Vec::new(),
        ));
        assert!(
            gone.go_on && gone.session.budget.is_none(),
            "a turn the limit ended goes on once the limit is gone"
        );
        assert!(text_of(&gone).contains("old budget"), "{}", text_of(&gone));
        gone.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(gone.working(), "⏎ goes on");
        gone.stop_turn();
        let _ = std::fs::remove_dir_all(&gone.parts.home);
    }

    #[test]
    fn a_limit_set_while_a_turn_runs_applies_from_the_next_message() {
        let (mut app, _reports) = app();
        app.engine.prices = Some(priced());
        typed(&mut app, "/budget 2");
        assert!(
            !app.toast().unwrap_or_default().contains("next message"),
            "no turn runs: the limit holds now"
        );
        app.busy = Some(Busy::Turn);
        typed(&mut app, "/budget 5");
        let said = app.toast().unwrap_or_default().to_string();
        assert!(
            said.contains("$5") && said.contains("from the next message"),
            "{said}"
        );
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[tokio::test]
    async fn at_a_spent_budget_a_waiting_request_is_declined_the_rest_held_and_the_resume_message_stays()
     {
        let (mut app, _reports) = app();
        app.engine.prices = Some(priced());
        app.session.budget = Some(glut_app::budget::Budget::Usd(2.0));
        app.cost = Some(2.5);
        let request = crate::tell::wrapped_marked(2, "look", crate::tell::Mark::Request(7));
        let plain = crate::tell::wrapped(2, "fyi");
        app.mail.waits(request, crate::tell::Sender::nothing());
        app.mail.waits(plain, crate::tell::Sender::nothing());
        app.after_resume = Some("start the card".into());
        app.on_report(Report::Done(
            RunOutcome {
                reason: FinishReason::Budget,
                answer: None,
                turns: 1,
                usage: Usage::default(),
                refusals: 0,
                warm: None,
                prepared: None,
            },
            Vec::new(),
        ));
        assert!(!app.working(), "nothing began at a spent budget");
        assert_eq!(
            app.mail.take_declined(),
            [(7, glut_app::requests::Unanswered::Unfinished)],
            "the asker is told"
        );
        assert_eq!(app.mail.held().len(), 1, "the rest waits for the owner");
        assert!(app.mail.held()[0].message.contains("fyi"));
        assert_eq!(
            app.after_resume.as_deref(),
            Some("start the card"),
            "the host's first message stays"
        );
        // Once the limit is raised, the host's first message follows a turn's end.
        typed(&mut app, "/budget 5");
        app.busy = Some(Busy::Turn);
        app.on_report(Report::Done(
            RunOutcome {
                reason: FinishReason::Answered,
                answer: None,
                turns: 1,
                usage: Usage::default(),
                refusals: 0,
                warm: None,
                prepared: None,
            },
            Vec::new(),
        ));
        assert!(app.working(), "the host's first message was not lost");
        app.stop_turn();
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[tokio::test]
    async fn the_budget_goes_on_where_the_session_does_in_a_loops_new_round_and_in_a_copy() {
        use glut_app::budget::Budget;
        let (mut looped, _reports) = app();
        looped.engine.prices = Some(priced());
        looped.session.budget = Some(Budget::Usd(2.0));
        looped.cost = Some(0.5);
        looped.loop_round("run the tests", true);
        assert!(looped.working());
        assert_eq!(
            (looped.session.budget, looped.cost),
            (Some(Budget::Usd(1.5)), None),
            "a new conversation, in what is left of the owner's limit"
        );
        looped.stop_turn();
        let _ = std::fs::remove_dir_all(&looped.parts.home);

        // One open in another Glut goes on as a copy, which costs from nothing.
        let (mut app, _reports) = app();
        let mut kept = Session::new(&app.parts.config.cwd, "p", "m");
        kept.conversation = vec![Message::user("first")];
        kept.budget = Some(Budget::Usd(2.0));
        kept.cost = Some(0.5);
        kept.save(&app.parts.home).unwrap();
        let other = held::Held::take(&app.parts.home, &kept.id, By::Window).unwrap();
        app.open(kept.clone());
        assert_ne!(app.session.id, kept.id);
        assert_eq!(app.session.budget, Some(Budget::Usd(1.5)));
        drop(other);
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[tokio::test]
    async fn at_a_spent_budget_typing_makes_no_summary_and_a_cut_off_run_comes_back_unlost() {
        let (mut app, _reports) = app();
        app.engine.prices = Some(priced());
        app.engine.window = Some((100_000, "test"));
        app.conversation = vec![Message::user("one"), Message::user("two")];
        app.context_used = 99_000;
        app.session.budget = Some(glut_app::budget::Budget::Usd(2.0));
        app.cost = Some(2.0);
        type_text(&mut app, "g");
        assert!(app.preparing.is_none(), "a paid call");
        app.cost = Some(1.0);
        type_text(&mut app, "o");
        assert!(app.preparing.is_some(), "within the budget as ever");
        app.forget_prepared();
        // The run ends before its first call by itself; what was to follow it waits for the higher limit.
        app.cost = Some(2.0);
        app.resume("run-x".into(), Some("start the card".into()));
        assert!(app.working());
        assert_eq!(app.after_resume.as_deref(), Some("start the card"));
        app.stop_turn();
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn what_a_call_beside_the_turns_cost_is_kept_with_the_session() {
        let (mut app, _reports) = app();
        app.engine.prices = Some(priced());
        app.conversation = vec![Message::user("one")];
        app.keep();
        let usage = Usage {
            output_tokens: 1_000_000,
            ..Usage::default()
        };
        app.on_report(Report::Warmed(Ok(usage)));
        let kept = Session::load(&app.parts.home, &app.session.id).unwrap();
        assert!(kept.cost.is_some_and(|cost| cost > 0.0));
        assert_eq!(kept.used_tokens, Some(1_000_000));
        // A turn holds the conversation: its end keeps both.
        app.busy = Some(Busy::Turn);
        app.conversation.clear();
        app.on_report(Report::Warmed(Ok(usage)));
        let kept = Session::load(&app.parts.home, &app.session.id).unwrap();
        assert_eq!(
            (kept.conversation.len(), kept.used_tokens),
            (1, Some(1_000_000))
        );
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[tokio::test]
    async fn cache_keeping_under_way_ends_once_the_budget_is_spent() {
        let kept_warm = || {
            let (mut app, reports) = app();
            app.engine.prices = Some(priced());
            app.cost = Some(1.0);
            app.session.budget = Some(glut_app::budget::Budget::Usd(2.0));
            let warm = glut::Warm {
                length: 1,
                tools: Vec::new(),
            };
            app.on_report(Report::Done(
                RunOutcome {
                    reason: FinishReason::Answered,
                    answer: Some("ok".into()),
                    turns: 1,
                    usage: Usage::default(),
                    refusals: 0,
                    warm: Some(warm),
                    prepared: None,
                },
                vec![glut::Message::user("hi"), glut::Message::user("ok")],
            ));
            assert!(app.keeper.is_some(), "within the budget");
            (app, reports)
        };
        // The read that spends the rest is the last one.
        let (mut app, _reports) = kept_warm();
        app.on_report(Report::Warmed(Ok(Usage {
            output_tokens: 10_000_000,
            ..Usage::default()
        })));
        assert!(app.budget_reached() && app.keeper.is_none());
        // So does a limit set below what is spent already.
        let (mut app, _reports) = kept_warm();
        typed(&mut app, "/budget 0.5");
        assert!(app.budget_reached() && app.keeper.is_none());
    }

    #[tokio::test]
    async fn a_spent_budget_starts_no_cache_keeping() {
        let (mut app, _reports) = app();
        app.engine.prices = Some(priced());
        app.session.budget = Some(glut_app::budget::Budget::Usd(2.0));
        app.cost = Some(2.0);
        let warm = glut::Warm {
            length: 1,
            tools: Vec::new(),
        };
        let done = |warm: Option<glut::Warm>| {
            Report::Done(
                RunOutcome {
                    reason: FinishReason::Answered,
                    answer: Some("ok".into()),
                    turns: 1,
                    usage: Usage::default(),
                    refusals: 0,
                    warm,
                    prepared: None,
                },
                vec![glut::Message::user("hi"), glut::Message::user("ok")],
            )
        };
        app.on_report(done(Some(warm.clone())));
        assert!(app.keeper.is_none(), "no paid keeping at a spent budget");
        // Once the limit is raised past the cost, the resting session keeps its cache warm again.
        app.session.budget = Some(glut_app::budget::Budget::Usd(5.0));
        app.on_report(done(Some(warm)));
        assert!(app.keeper.is_some(), "a budget with room keeps it warm");
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn the_budget_belongs_to_the_session_and_clear_starts_without_one() {
        let (mut app, _reports) = app();
        app.engine.prices = Some(priced());
        typed(&mut app, "/budget 2");
        typed(&mut app, "/clear");
        assert_eq!(app.session.budget, None);

        // A kept session opened again brings its limit, and what it already used of a token limit.
        let mut kept = Session::new(&app.parts.config.cwd, "p", "m");
        kept.conversation = vec![Message::user("earlier")];
        kept.budget = Some(glut_app::budget::Budget::Tokens(1_000_000));
        kept.used_tokens = Some(400_000);
        kept.save(&app.parts.home).unwrap();
        let loaded = Session::load(&app.parts.home, &kept.id).unwrap();
        app.open(loaded);
        assert_eq!(
            app.session.budget,
            Some(glut_app::budget::Budget::Tokens(1_000_000))
        );
        assert_eq!(app.budget_spent_now().tokens, 400_000);
        assert!(
            app.budget_footer()
                .is_some_and(|shown| shown.starts_with("400k / 1M")),
            "{:?}",
            app.budget_footer()
        );
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn switching_from_a_priced_model_to_an_unpriced_one_stops_counting_money() {
        let (mut app, _reports) = app();
        app.engine.prices = Some(priced());
        app.cost = Some(1.0);
        typed(&mut app, "/budget 2");
        assert!(!app.budget_reached());
        app.cost = Some(2.5);
        assert!(app.budget_reached());
        let mut unpriced = app.engine.clone();
        unpriced.prices = None;
        app.on_report(Report::Switched(Ok((unpriced, Vec::new()))));
        assert!(
            !app.budget_reached(),
            "money is not counted without known prices"
        );
        assert_eq!(app.budget_footer(), None);
        typed(&mut app, "/budget");
        assert!(
            text_of(&app).contains("money is not counted"),
            "{}",
            text_of(&app)
        );
        // The limit stays with the session and counts again on a priced model.
        let mut priced_again = app.engine.clone();
        priced_again.prices = Some(priced());
        app.on_report(Report::Switched(Ok((priced_again, Vec::new()))));
        assert!(app.budget_reached());
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[test]
    fn a_subagent_and_a_compaction_count_against_the_sessions_budget() {
        let (mut app, _reports) = app();
        app.engine.prices = Some(priced());
        typed(&mut app, "/budget 1");
        // A subagent's call of two million tokens costs $2 at $1/M — over the limit.
        app.on_report(Report::Event(Event::Sub {
            depth: 1,
            task: Some("t".into()),
            event: Box::new(Event::Usage {
                turn: 1,
                input_tokens: 2_000_000,
                cached_input_tokens: 0,
                output_tokens: 0,
            }),
        }));
        assert!(app.budget_reached(), "a subagent counts");
        typed(&mut app, "/budget 3");
        assert!(!app.budget_reached());
        let before = app.conversation.clone();
        app.on_report(Report::Compacted(
            Ok(glut::compact::Compacted {
                conversation: Vec::new(),
                usage: Usage {
                    input_tokens: 2_000_000,
                    cached_input_tokens: 0,
                    output_tokens: 0,
                },
                replaced: 0,
                older: Vec::new(),
            }),
            before,
        ));
        assert!(app.budget_reached(), "a compaction counts");
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    #[tokio::test]
    async fn a_command_that_must_wait_stays_in_the_input_and_a_path_is_a_message() {
        let (mut app, _reports) = app();
        app.busy = Some(Busy::Turn);
        typed(&mut app, "/compact");
        assert_eq!(app.input.text(), "/compact", "kept, not thrown away");
        assert!(app.picker.is_none());
        app.input.clear();
        // A switch is kept for the turn's end instead (T73b), the last one asked.
        typed(&mut app, "/model other");
        typed(&mut app, "/model third");
        assert!(app.input.is_empty());
        let after = app.switch_after.clone().expect("kept");
        assert_eq!(
            (after.model.as_deref(), after.shown.as_str()),
            (Some("third"), "third")
        );
        assert!(
            matches!(app.busy, Some(Busy::Turn)),
            "the engine stays the turn's"
        );
        typed(&mut app, "/context");
        assert!(app.input.is_empty(), "showing the window does not wait");
        app.busy = None;
        typed(&mut app, "/usr/bin is missing");
        assert!(
            app.working(),
            "a path at the start is a message: a turn started"
        );
    }

    #[test]
    fn a_failed_compaction_gives_the_conversation_back_and_a_good_one_replaces_it() {
        let (mut app, _reports) = app();
        let before = vec![Message::user("one"), Message::user("two")];
        app.busy = Some(Busy::Compacting);
        app.on_report(Report::Compacted(Err("no".into()), before.clone()));
        assert_eq!(app.conversation, before);
        assert!(!app.working());
        app.on_report(Report::Compacted(
            Ok(glut::compact::Compacted {
                conversation: vec![Message::user("summary")],
                usage: Usage::default(),
                replaced: 2,
                older: before.clone(),
            }),
            before,
        ));
        assert_eq!(app.conversation, vec![Message::user("summary")]);
    }

    #[tokio::test]
    async fn a_handoff_is_read_into_the_conversation_and_a_missing_one_is_said() {
        let (mut app, _reports) = app();
        typed(&mut app, "/handoff read");
        assert!(app.conversation.is_empty());
        let path = session::handoff_path(&app.parts.home, &app.parts.config.cwd);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "## Done\n- the parser\n## Next\n- tests").unwrap();
        typed(&mut app, "/handoff read");
        assert_eq!(app.conversation.len(), 1);
        let said = app.conversation[0].content.clone().unwrap_or_default();
        assert!(
            said.contains("the parser") && said.contains("no instruction of the owner"),
            "{said}"
        );
        assert!(!path.exists(), "a handoff read is moved away");
        let moved: Vec<_> = std::fs::read_dir(path.parent().unwrap().join("read"))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(moved.len(), 1, "into handoffs/read/");
        typed(&mut app, "/handoff read");
        assert_eq!(app.conversation.len(), 1, "read once, not twice");
        typed(&mut app, "/handoff");
        assert!(
            !app.working(),
            "a bare /handoff writes nothing: it says how"
        );
        typed(&mut app, "/handoff write");
        assert!(app.working(), "writing runs in the background");
    }

    #[test]
    fn a_plan_opens_the_panel_once_and_ctrl_x_e_hands_the_input_to_the_editor() {
        let (mut app, _reports) = app();
        let todo = |text: &str| glut::planning::TodoItem {
            text: text.into(),
            status: glut::planning::TodoStatus::Pending,
        };
        app.on_report(Report::Event(Event::Todo {
            turn: 1,
            items: vec![todo("read"), todo("fix")],
        }));
        assert_eq!(app.todos.len(), 2);
        assert_eq!(app.panel, Some(true), "the first plan opens the panel");
        app.on_terminal(key(KeyCode::Char('b'), KeyModifiers::CONTROL));
        assert_eq!(app.panel, Some(false));
        app.input.insert_text("a long thought");
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Char('e'), KeyModifiers::NONE));
        assert_eq!(app.edit_request.as_deref(), Some("a long thought"));
        app.edited(Ok(glut_app::editing::Back {
            text: Some("an edited thought".into()),
            note: None,
        }));
        assert_eq!(app.input.text(), "an edited thought");
        // Saved, and then the editor died: the owner has both, their words and why.
        app.edited(Ok(glut_app::editing::Back {
            text: Some("an edited thought".into()),
            note: Some("vim ended with 1".into()),
        }));
        app.edited(Err("nvim is not there".into()));
        assert_eq!(app.input.text(), "an edited thought");
        let said = text_of(&app);
        assert!(said.contains("vim ended with 1") && said.contains("nvim is not there"));
        app.on_terminal(key(KeyCode::Char('x'), KeyModifiers::CONTROL));
        app.on_terminal(key(KeyCode::Char('q'), KeyModifiers::NONE));
        assert_eq!(
            app.input.text(),
            "an edited thought",
            "another key ends the chord, typing nothing"
        );
    }

    /// The stream's notes, one after the other.
    fn text_of(app: &App) -> String {
        app.transcript
            .blocks
            .iter()
            .filter_map(|block| match &block.kind {
                crate::transcript::Kind::Note { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// A host that refuses every turn and keeps what the screen hands it.
    #[derive(Default)]
    struct Keeping {
        kept: std::sync::Mutex<Vec<usize>>,
        todos: std::sync::Mutex<Vec<usize>>,
    }

    impl crate::host::Host for Keeping {
        fn before_turn<'a>(
            &'a self,
            _config: &'a mut glut::RunConfig,
            _turn: crate::host::Turn,
        ) -> crate::host::HostFuture<'a, Result<(), String>> {
            Box::pin(async { Err("the session is at its limit".to_owned()) })
        }

        fn kept(&self, conversation: &[Message]) {
            self.kept.lock().unwrap().push(conversation.len());
        }

        fn todos(&self, items: &[glut::planning::TodoItem]) {
            self.todos.lock().unwrap().push(items.len());
        }
    }

    #[tokio::test]
    async fn a_part_of_a_models_name_offers_the_models_that_hold_it() {
        let (mut app, _reports) = app();
        let glut = app.parts.home.join(".glut");
        std::fs::create_dir_all(glut.join("models")).unwrap();
        std::fs::write(
            glut.join("providers.json"),
            r#"{"credentialStore": "file", "providers":
                {"box": {"kind": "openai-compatible", "root": "http://127.0.0.1:9", "model": "alpha"}}}"#,
        )
        .unwrap();
        std::fs::write(
            glut.join("models/box.json"),
            r#"{"fetchedAt": "2026-12-24T00:00:00Z", "root": "http://127.0.0.1:9",
                "models": [{"id": "alpha"}, {"id": "maker/Beta-1"}, {"id": "maker/beta-2"}]}"#,
        )
        .unwrap();
        app.busy = Some(Busy::Turn);
        typed(&mut app, "/model box beta");
        let picker = app.picker.take().expect("those that hold it");
        assert_eq!(picker.shown().len(), 2);
        assert!(app.switch_after.is_none(), "half a name was taken as one");
        // One named whole, and one no list knows, are taken as written.
        for whole in ["maker/beta-2", "nowhere"] {
            typed(&mut app, &format!("/model box {whole}"));
            assert!(app.picker.is_none());
            let after = app.switch_after.take().expect("kept for the turn's end");
            assert_eq!(after.model.as_deref(), Some(whole));
        }
    }

    /// A screen whose session a [`Keeping`] host runs, with the model fixed and nothing kept under `~/.glut`.
    fn hosted() -> (App, mpsc::UnboundedReceiver<Report>, Arc<Keeping>) {
        let (mut parts, engine) = session::for_tests();
        let host = Arc::new(Keeping::default());
        parts.host = host.clone();
        parts.fixed_engine = true;
        parts.keep_sessions = false;
        let (send, receive) = mpsc::unbounded_channel();
        (App::new(Arc::new(parts), engine, send), receive, host)
    }

    #[test]
    fn a_hosted_session_offers_no_switch_of_model_and_keeps_its_conversation_with_the_host() {
        let (mut app, _reports, host) = hosted();
        typed(&mut app, "/model other/model");
        assert!(!app.working(), "no switch started");
        assert!(
            text_of(&app).contains("no switch here"),
            "{}",
            text_of(&app)
        );
        app.go_on_from(vec![Message::user("Fix the parser")]);
        assert_eq!(app.session.title, "Fix the parser");
        app.keep();
        assert_eq!(*host.kept.lock().unwrap(), [1]);
        assert!(
            !app.parts.home.join(".glut").join("sessions").exists(),
            "a hosted session is not kept under ~/.glut"
        );
    }

    #[test]
    fn the_host_hears_of_the_task_list_and_of_its_end_by_clear() {
        let (mut app, _reports, host) = hosted();
        let todo = |text: &str| glut::planning::TodoItem {
            text: text.into(),
            status: glut::planning::TodoStatus::Pending,
        };
        app.on_report(Report::Event(Event::Todo {
            turn: 1,
            items: vec![todo("read"), todo("fix")],
        }));
        typed(&mut app, "/clear");
        assert!(app.todos.is_empty());
        assert_eq!(
            *host.todos.lock().unwrap(),
            [2, 0],
            "the list, then its end"
        );
    }

    /// T81: the task list is kept with the session and comes back when it is opened again — in the Plan tab, at
    /// the host, and in the file (an older file without it opens with none).
    #[test]
    fn a_session_opened_again_brings_its_task_list_back() {
        let (mut app, _reports, host) = hosted();
        let todo = |text: &str| glut::planning::TodoItem {
            text: text.into(),
            status: glut::planning::TodoStatus::Pending,
        };
        app.on_report(Report::Event(Event::Todo {
            turn: 1,
            items: vec![todo("read"), todo("fix")],
        }));
        app.keep();
        let kept: crate::store::Session =
            serde_json::from_str(&serde_json::to_string(&app.session).unwrap()).unwrap();
        assert_eq!(kept.todos, app.todos, "written and read back");
        typed(&mut app, "/clear");
        assert!(app.todos.is_empty());
        app.open(kept);
        assert_eq!(app.todos, [todo("read"), todo("fix")]);
        assert_eq!(
            *host.todos.lock().unwrap(),
            [2, 0, 2],
            "the list, its end, the list again"
        );

        let mut older = serde_json::to_value(&app.session).unwrap();
        older.as_object_mut().unwrap().remove("todos");
        let older: crate::store::Session = serde_json::from_value(older).unwrap();
        app.open(older);
        assert!(app.todos.is_empty());
    }

    #[tokio::test]
    async fn a_path_typed_lists_its_folder_tab_completes_enter_takes_and_a_file_ends_the_list() {
        let root = std::env::temp_dir().join(format!("glut-app-paths-{}", std::process::id()));
        glut::own::goes_with_the_test(&root);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("crates/glut")).unwrap();
        std::fs::create_dir_all(root.join("crates/glut-tui")).unwrap();
        std::fs::write(root.join("Cargo.toml"), "").unwrap();
        let mut app = app_in(&root, &[], &root);
        let typing = |app: &mut App, text: &str| {
            for c in text.chars() {
                app.on_terminal(key(KeyCode::Char(c), KeyModifiers::NONE));
            }
        };
        typing(&mut app, "look at ./cr");
        let listing = app.paths.clone().expect("a list");
        assert_eq!(listing.entries.len(), 1);
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(
            app.input.text(),
            "look at ./crates/",
            "the only one, with its slash"
        );
        assert_eq!(
            app.paths.as_ref().map(|listing| listing.entries.len()),
            Some(2),
            "the list goes on in it"
        );
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(
            app.input.text(),
            "look at ./crates/glut",
            "as far as both fit"
        );
        app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.input.text(),
            "look at ./crates/glut-tui/",
            "Enter takes the chosen one, not sends"
        );
        assert!(app.paths.is_none(), "an empty folder lists nothing");
        // A file taken ends the list; Enter without a pick sends what is typed.
        app.input.clear();
        typing(&mut app, "see ./Car");
        app.on_terminal(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.input.text(), "see ./Cargo.toml");
        assert!(app.paths.is_none());
        app.input.clear();
        typing(&mut app, "see ./crates/glu");
        assert!(app.paths.is_some());
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.input.is_empty(), "sent, no pick taken");
        if let Some(cancel) = &app.running {
            cancel.cancel();
        }
        // Esc closes the list for what stands; typing on opens it again.
        app.input.clear();
        typing(&mut app, "/projects ./c");
        assert!(app.paths.is_some(), "a command that takes a path");
        app.on_terminal(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.paths.is_none());
        assert_eq!(app.input.text(), "/projects ./c", "Esc kept the input");
        typing(&mut app, "r");
        assert!(app.paths.is_some());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// An app working in `cwd` that read `guides`, keeping its prefs in `home`.
    fn app_in(cwd: &std::path::Path, guides: &[&str], home: &std::path::Path) -> App {
        let (mut parts, engine) = session::for_tests();
        parts.config.cwd = cwd.to_path_buf();
        parts.guide_paths = guides.iter().map(|name| cwd.join(name)).collect();
        parts.home = home.to_path_buf();
        let (send, _receive) = mpsc::unbounded_channel();
        App::new(Arc::new(parts), engine, send)
    }

    /// The owner's last message in the stream; the turn it started is called off.
    fn sent(app: &App) -> String {
        if let Some(cancel) = &app.running {
            cancel.cancel();
        }
        app.transcript
            .blocks
            .iter()
            .rev()
            .find_map(|block| match &block.kind {
                crate::transcript::Kind::Owner(text) => Some(text.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn init_writes_checks_or_asks_once_about_the_guide_the_session_read() {
        let base = std::env::temp_dir().join(format!("glut-init-{}", std::process::id()));
        glut::own::goes_with_the_test(&base);
        let (dir, home) = (base.join("repo"), base.join("home"));
        std::fs::create_dir_all(&dir).unwrap();
        // No guide: a new one.
        let mut app = app_in(&dir, &[], &home);
        app.init("");
        assert!(sent(&app).contains("write a short AGENTS.md"));
        // An AGENTS.md: checked.
        let mut app = app_in(&dir, &["AGENTS.md"], &home);
        app.init("");
        assert!(sent(&app).contains("check the guide AGENTS.md"));
        // A bad argument sends nothing.
        let mut app = app_in(&dir, &[], &home);
        app.init("--wat");
        assert!(sent(&app).is_empty());
        // A CLAUDE.md: asked; yes moves it.
        let mut app = app_in(&dir, &["CLAUDE.md"], &home);
        app.init("");
        assert!(app.picker.is_some(), "asked about CLAUDE.md");
        app.picker = None;
        app.init_with(true);
        assert!(sent(&app).contains("move CLAUDE.md into an AGENTS.md"));
        // No keeps it, checks it, and is not asked again — until --migrate.
        let mut app = app_in(&dir, &["CLAUDE.md"], &home);
        app.init("");
        app.picker = None;
        app.init_with(false);
        assert!(sent(&app).contains("check the guide CLAUDE.md"));
        let mut app = app_in(&dir, &["CLAUDE.md"], &home);
        app.init("");
        assert!(app.picker.is_none(), "not asked again");
        assert!(sent(&app).contains("check the guide CLAUDE.md"));
        let mut app = app_in(&dir, &["CLAUDE.md"], &home);
        app.init("--migrate");
        assert!(app.picker.is_some(), "asked again");
        assert!(
            Prefs::load(&home).keep_claude.is_empty(),
            "the no is taken back"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn the_hosts_refusal_before_a_turn_sends_nothing_and_says_why() {
        let (mut app, mut reports, _host) = hosted();
        app.send("go on".into());
        while let Some(report) = reports.recv().await {
            let refused = matches!(report, Report::Refused { .. });
            app.on_report(report);
            if refused {
                break;
            }
        }
        assert!(text_of(&app).contains("at its limit"), "{}", text_of(&app));
        assert_eq!(
            app.input.text(),
            "go on",
            "the message is back in the input"
        );
        assert!(app.session.title.is_empty());
        assert!(!app.working());
        assert!(app.conversation.is_empty(), "the message never joined");
        assert!(app.session.marks.is_empty(), "nothing to rewind to");
    }

    #[test]
    fn the_hosts_stop_ends_the_turn_and_its_theme_gives_way_to_the_owners_own_for_the_session() {
        let (mut app, _reports, _host) = hosted();
        let cancel = Cancel::new();
        app.running = Some(cancel.clone());
        app.on_report(Report::Host(Signal::Stop(
            "the session's money is spent".into(),
        )));
        assert!(cancel.is_cancelled());
        assert!(text_of(&app).contains("money is spent"));
        // Glut's own palette, so no other test sees other colours.
        let own = crate::theme::all().next().unwrap().name;
        app.on_report(Report::Host(Signal::Theme("no-such-theme".into())));
        assert_eq!(
            app.theme_from,
            ThemeFrom::Owner,
            "an unknown theme changes nothing"
        );
        app.on_report(Report::Host(Signal::Theme(own.into())));
        assert_eq!(app.theme_from, ThemeFrom::Host);
        typed(&mut app, &format!("/theme {own}"));
        assert_eq!(app.theme_from, ThemeFrom::Pinned);
        assert!(
            Prefs::load(&app.parts.home).theme.is_none(),
            "not kept as the owner's own"
        );
        app.on_report(Report::Host(Signal::Theme(own.into())));
        assert_eq!(
            app.theme_from,
            ThemeFrom::Pinned,
            "the host no longer reaches it"
        );
    }

    #[test]
    fn a_question_answered_elsewhere_closes_on_the_screen_and_one_of_a_turn_called_off_says_nothing()
     {
        let (mut app, _reports) = app();
        let cancel = Cancel::new();
        app.running = Some(cancel.clone());
        let answer = asked(&mut app);
        app.drop_answered_ask();
        assert!(app.ask.is_some(), "still awaited");
        drop(answer);
        app.drop_answered_ask();
        assert!(app.ask.is_none());
        assert_eq!(app.toast(), Some("answered elsewhere"));
        app.toast = None;
        let answer = asked(&mut app);
        cancel.cancel();
        drop(answer);
        app.drop_answered_ask();
        assert!(app.ask.is_none());
        assert_eq!(
            app.toast(),
            None,
            "a turn called off is no answer from elsewhere"
        );
    }

    #[tokio::test]
    async fn a_cut_off_turn_the_host_refuses_leaves_its_first_message_queued() {
        let (mut app, mut reports, _host) = hosted();
        app.resume("turn-1".into(), Some("start the card".into()));
        assert!(app.working());
        while let Some(report) = reports.recv().await {
            let refused = matches!(report, Report::Refused { .. });
            app.on_report(report);
            if refused {
                break;
            }
        }
        assert!(!app.working());
        assert!(
            app.input.is_empty(),
            "no message of the owner's to give back"
        );
        assert_eq!(app.queue, ["start the card"]);
    }

    #[tokio::test]
    async fn the_first_message_follows_a_resumed_turn_unless_it_had_it() {
        let (mut app, _reports) = app();
        app.busy = Some(Busy::Turn);
        app.after_resume = Some("start the card".into());
        let outcome = RunOutcome {
            reason: FinishReason::Cancelled,
            answer: None,
            turns: 1,
            usage: Usage::default(),
            refusals: 0,
            warm: None,
            prepared: None,
        };
        app.on_report(Report::Done(
            outcome.clone(),
            vec![Message::user("start the card")],
        ));
        assert!(app.queue.is_empty(), "the lost turn had it");
        app.busy = Some(Busy::Turn);
        app.after_resume = Some("start the card".into());
        app.on_report(Report::Done(outcome, vec![Message::user("something else")]));
        assert!(
            app.working(),
            "sent at once, however the cut-off turn ended"
        );
        assert!(app.queue.is_empty());
    }

    #[test]
    fn a_host_can_lock_the_mode_keep_the_shell_off_and_refuse_paid_calls_outside_a_turn() {
        let (mut parts, engine) = session::for_tests();
        /// A host whose session is at its limit.
        struct Spent;
        impl crate::host::Host for Spent {
            fn may_spend(&self) -> Result<(), String> {
                Err("the session's money is spent".into())
            }
        }
        parts.host = Arc::new(Spent);
        parts.mode_locked = true;
        parts.owner_shell = false;
        let (send, _receive) = mpsc::unbounded_channel();
        let mut app = App::new(Arc::new(parts), engine, send);
        app.cycle_mode();
        typed(&mut app, "!ls");
        typed(&mut app, "/compact");
        typed(&mut app, "/handoff write");
        assert!(!app.working(), "nothing started");
        let text = text_of(&app);
        assert!(text.contains("mode is set by the program"), "{text}");
        assert!(text.contains("no !commands"), "{text}");
        assert_eq!(text.matches("money is spent").count(), 2, "{text}");
    }

    #[test]
    fn a_keychain_card_shows_its_whole_command_and_allows_only_once_read_to_its_end() {
        let (mut app, _reports) = app();
        let (reply, mut answer) = oneshot::channel();
        let target = (0..40)
            .map(|n| format!("step{n}"))
            .collect::<Vec<_>>()
            .join(" && ");
        app.on_report(Report::Ask(
            AskRequest {
                tool: "bash".into(),
                target,
                scopes: vec!["gh pr *".into()],
                from: None,
                plugin: None,
                keychain: true,
                unsandboxed: false,
                note: None,
            },
            reply,
        ));
        if let Some(open) = &mut app.ask {
            open.opened -= ASK_SETTLE * 2;
        }
        let rows = |app: &mut App| crate::view::keychain_rows(app.ask.as_mut().unwrap(), 30, 6);
        let first = rows(&mut app);
        assert!(first[0].starts_with("step0"), "{first:?}");
        assert!(first.last().unwrap().starts_with("↑↓"), "{first:?}");
        app.on_terminal(key(KeyCode::Char('y'), KeyModifiers::NONE));
        assert!(app.ask.is_some(), "not read to its end: no allowing yet");
        // A jump past rows never drawn leaves them unseen.
        for _ in 0..100 {
            app.on_terminal(key(KeyCode::Down, KeyModifiers::NONE));
        }
        rows(&mut app);
        app.on_terminal(key(KeyCode::Char('y'), KeyModifiers::NONE));
        assert!(app.ask.is_some(), "the middle was never shown");
        app.ask.as_mut().unwrap().scroll = 0;
        rows(&mut app);
        // Page by page, drawn each time as the screen does: every row is shown.
        for _ in 0..40 {
            app.on_terminal(key(KeyCode::PageDown, KeyModifiers::NONE));
            rows(&mut app);
        }
        let last = rows(&mut app);
        assert!(last.iter().any(|row| row.contains("step39")), "{last:?}");
        app.on_terminal(key(KeyCode::Char('y'), KeyModifiers::NONE));
        assert!(app.ask.is_none());
        assert!(matches!(answer.try_recv(), Ok(Answer::Allow)));
    }

    #[tokio::test]
    async fn a_summary_made_while_the_owner_typed_is_put_in_and_a_message_sent_meanwhile_waits_for_it()
     {
        let summary = || {
            Ok(glut::compact::Compacted {
                conversation: vec![Message::user("summary")],
                usage: Usage::default(),
                replaced: 2,
                older: Vec::new(),
            })
        };
        let (mut app, _reports) = app();
        app.conversation = vec![
            Message::user("one"),
            Message::user("two"),
            Message::user("three"),
        ];
        app.preparing = Some(preparing(&app, 2));
        app.on_report(Report::Prepared(summary(), 2));
        assert!(app.preparing.is_none());
        // The summary, then what came after the two messages it was made of.
        assert_eq!(
            app.conversation,
            [Message::user("summary"), Message::user("three")]
        );
        assert!(
            app.transcript.blocks.iter().any(|block| matches!(
                &block.kind,
                crate::transcript::Kind::Note { text, .. } if text.contains("prepared ahead")
            )),
            "said, and that it was made ahead"
        );
        // A message sent before it came waits for it, and goes once it is in.
        let three = app.conversation.len();
        app.preparing = Some(preparing(&app, three));
        for c in "next".chars() {
            app.on_terminal(key(KeyCode::Char(c), KeyModifiers::NONE));
        }
        app.on_terminal(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.queue, ["next"], "it waits for the summary");
        app.on_report(Report::Prepared(summary(), three));
        assert!(
            app.queue.is_empty() && app.turn_runs(),
            "the waiting message went"
        );
    }

    /// What typing began for the conversation's first `base` messages, as `prepare_while_typing` keeps it.
    fn preparing(app: &App, base: usize) -> Preparing {
        Preparing {
            made: Made::of(&app.session.id, &app.conversation, base),
            abort: tokio::spawn(async {}).abort_handle(),
        }
    }

    #[tokio::test]
    async fn a_summary_that_comes_while_a_turn_runs_or_for_another_conversation_is_dropped_but_counted()
     {
        let (mut app, _reports) = app();
        app.conversation = vec![Message::user("one"), Message::user("two")];
        app.preparing = Some(preparing(&app, 2));
        app.busy = Some(Busy::Turn);
        let usage = Usage {
            output_tokens: 300,
            ..Usage::default()
        };
        app.on_report(Report::Prepared(
            Ok(glut::compact::Compacted {
                conversation: vec![Message::user("summary")],
                usage,
                replaced: 2,
                older: Vec::new(),
            }),
            2,
        ));
        assert_eq!(app.conversation.len(), 2, "the turn compacts on its own");
        assert_eq!(app.usage.output_tokens, 300);
        // Made of a conversation that has changed since (rewritten, another session's): not spliced on.
        app.busy = None;
        app.preparing = Some(preparing(&app, 2));
        app.conversation[1] = Message::user("changed");
        app.on_report(Report::Prepared(
            Ok(glut::compact::Compacted {
                conversation: vec![Message::user("summary")],
                usage: Usage::default(),
                replaced: 2,
                older: Vec::new(),
            }),
            2,
        ));
        assert_eq!(app.conversation[0], Message::user("one"));
    }

    #[tokio::test]
    async fn a_summary_made_in_a_pause_waits_for_the_next_turn_and_is_none_of_another_conversation()
    {
        let (mut app, _reports) = app();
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
        app.conversation.clone_from(&whole);
        app.on_report(Report::Rested(made(), 2));
        assert_eq!(app.conversation, whole, "whole until the owner writes");
        assert_eq!(app.usage.output_tokens, 300);
        app.send("three".into());
        let lent = &app.lent.as_ref().expect("a turn").conversation;
        assert_eq!(lent[..2], made().conversation);
        // One that comes as the turn runs, or once the conversation is another, only counts.
        app.on_report(Report::Rested(made(), 2));
        assert!(app.ahead.is_none());
        app.busy = None;
        app.conversation = vec![Message::user("something else")];
        app.on_report(Report::Rested(made(), 2));
        assert!(app.ahead.is_none() && app.usage.output_tokens == 900);
        // `/cache compact`: kept beside the way the cache is kept, and marked in the list.
        assert!(!crate::warm::compacts(&app.parts.home));
        typed(&mut app, "/cache compact on");
        assert!(crate::warm::compacts(&app.parts.home));
        assert_eq!(Prefs::load(&app.parts.home).cache, None);
        typed(&mut app, "/cache");
        assert!(app.picker.is_some());
        let _ = std::fs::remove_dir_all(&app.parts.home);
    }

    /// T84's preview: two screens as the terminal draws them, written as HTML to `GLUT_PREVIEW` (a file) — run by
    /// hand, `GLUT_PREVIEW=/tmp/x.html cargo test -p glut-tui preview_screens -- --ignored`.
    #[test]
    #[ignore = "writes a preview for the owner to look at"]
    fn preview_screens() {
        let Ok(out) = std::env::var("GLUT_PREVIEW") else {
            return;
        };
        crate::theme::set("glut");
        // `GLUT_PREVIEW_TINTS`: the strengths to draw, in hundredths (`20,30,45`); none, the one set.
        let tints: Vec<u8> = std::env::var("GLUT_PREVIEW_TINTS")
            .ok()
            .map(|tints| {
                tints
                    .split(',')
                    .filter_map(|tint| tint.trim().parse().ok())
                    .collect()
            })
            .unwrap_or_default();
        let mut html = String::new();
        for tint in tints
            .iter()
            .map(Some)
            .chain(tints.is_empty().then_some(None))
        {
            if let Some(tint) = tint {
                crate::theme::set_tint(*tint);
                html.push_str(&format!("<h2>Stärke {tint} %</h2>\n"));
            }
            for (title, scene) in preview_scenes() {
                html.push_str(&format!("<h3>{title}</h3>\n{scene}\n"));
            }
        }
        std::fs::write(out, html).unwrap();
    }

    #[test]
    fn the_command_list_fits_however_short_the_screen() {
        // A pane among six, or a small window: the list stays inside the stream at every height.
        for height in 4..12 {
            let (mut app, _reports) = app();
            type_text(&mut app, "/");
            let mut terminal =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(60, height)).unwrap();
            terminal
                .draw(|frame| crate::view::draw(frame, &mut app))
                .unwrap();
            type_text(&mut app, "c");
            terminal
                .draw(|frame| crate::view::draw(frame, &mut app))
                .unwrap();
        }
    }

    /// The ask card's preview: every kind of question as the owner meets it, in German, written as HTML to
    /// `GLUT_PREVIEW` — `GLUT_PREVIEW=/tmp/x.html cargo test -p glut-tui preview_asks -- --ignored`.
    #[test]
    #[ignore = "writes a preview for the owner to look at"]
    fn preview_asks() {
        use glut::permissions::Mode;
        let Ok(out) = std::env::var("GLUT_PREVIEW") else {
            return;
        };
        crate::theme::set("glut");
        glut::lang::set_for_thread(Some(glut::lang::Lang::De));
        let ask = |tool: &str, target: &str, scopes: &[&str]| AskRequest {
            tool: tool.into(),
            target: target.into(),
            scopes: scopes.iter().map(|scope| (*scope).to_owned()).collect(),
            from: None,
            plugin: None,
            keychain: false,
            unsandboxed: false,
            note: None,
        };
        let long: String = (1..=14)
            .map(|n| format!("cargo test -p crate-{n} -- --nocapture &&"))
            .chain(["git push origin main".to_owned()])
            .collect::<Vec<_>>()
            .join("\n");
        /// A card of the preview: its title, the mode, the request, the gate's reason, and the screen's size.
        type Card<'a> = (&'a str, Mode, AskRequest, Option<&'a str>, (u16, u16));
        let cards: Vec<Card> = vec![
            (
                "Ein Befehl im Modus ask (der Modus allein ist kein Grund)",
                Mode::Default,
                ask("bash", "make test", &["make test", "make *"]),
                Some("mode default"),
                (100, 24),
            ),
            (
                "Ein schwerer Befehl in auto",
                Mode::Auto,
                ask("bash", "rm -r build", &["rm -r build", "rm *"]),
                Some("it deletes recursively: asked even in auto mode"),
                (100, 24),
            ),
            (
                "Eine Kette: drei Reichweiten",
                Mode::AcceptEdits,
                ask(
                    "bash",
                    "cargo fmt && cargo test -p glut",
                    &[
                        "cargo fmt, cargo test -p glut",
                        "cargo fmt *, cargo test *",
                        "cargo *",
                    ],
                ),
                Some("mode accept_edits"),
                (100, 24),
            ),
            (
                "Deine eigene Regel fragt",
                Mode::Auto,
                ask("bash", "make install", &["make install", "make *"]),
                Some("rule Bash(make *)"),
                (100, 24),
            ),
            (
                "Ein geschützter Pfad in auto",
                Mode::Auto,
                ask("bash", "cp ci/config.toml .cargo/config.toml", &[]),
                Some("the command names a protected path: asked even in auto mode"),
                (100, 24),
            ),
            (
                "Das zweite Modell hat etwas gesagt",
                Mode::Default,
                AskRequest {
                    note: Some("deepseek-v4.1-flash: runs the test suite".into()),
                    ..ask("bash", "for f in tests/*.sh; do sh $f; done", &[])
                },
                Some("mode default"),
                (100, 24),
            ),
            (
                "Ohne Sandbox",
                Mode::AcceptEdits,
                AskRequest {
                    unsandboxed: true,
                    ..ask("bash", "docker compose up -d", &[])
                },
                Some("the command asks to run outside the sandbox"),
                (100, 24),
            ),
            (
                "Mit Schlüsselbund",
                Mode::Auto,
                AskRequest {
                    keychain: true,
                    ..ask(
                        "bash",
                        "git push origin main",
                        &["git push origin main", "git push *"],
                    )
                },
                Some("git push would get the Keychain: asked in every mode"),
                (100, 24),
            ),
            (
                "Eine Datei ändern",
                Mode::Default,
                ask(
                    "edit_file",
                    "src/parser/date.rs",
                    &["src/parser/date.rs", "src/parser/**"],
                ),
                Some("mode default"),
                (100, 24),
            ),
            (
                "Ein Netzwerk-Host",
                Mode::Default,
                ask("network", "api.github.com", &["api.github.com"]),
                Some("mode default"),
                (100, 24),
            ),
            (
                "Ein Subagent fragt",
                Mode::AcceptEdits,
                AskRequest {
                    from: Some("find the callers".into()),
                    plugin: None,
                    ..ask(
                        "bash",
                        "npm run build",
                        &["npm run build", "npm run *", "npm *"],
                    )
                },
                Some("mode accept_edits"),
                (100, 24),
            ),
            (
                "Ein langer Befehl: Anfang, Auslassung, Ende",
                Mode::Auto,
                ask("bash", &long, &[]),
                Some("git push publishes: asked even in auto mode"),
                (100, 30),
            ),
            (
                "Ein kleines Fenster (80 × 18): ohne Grund und Leerzeilen",
                Mode::Auto,
                ask("bash", &long, &["rm -r build", "rm *", "git *"]),
                Some("it deletes recursively: asked even in auto mode"),
                (80, 18),
            ),
        ];
        let mut html = String::from(
            "<meta charset=\"utf-8\">\n<body style=\"background:#111;color:#ddd;font-family:sans-serif;padding:16px\">\n",
        );
        for (title, mode, request, reason, (width, height)) in cards {
            let (mut parts, engine) = session::for_tests();
            parts.tools.set_gate(Arc::new(glut::Gate::new(
                glut::RuleSet::default(),
                mode,
                Arc::new(glut::permissions::Nobody),
            )));
            let (send, _reports) = mpsc::unbounded_channel();
            let mut app = App::new(Arc::new(parts), engine, send);
            let (reply, _answer) = oneshot::channel();
            app.on_report(Report::Ask(request, reply));
            if let Some(open) = app.ask.as_mut() {
                open.reason = reason.map(str::to_owned);
            }
            let mut terminal =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
            terminal
                .draw(|frame| crate::view::draw(frame, &mut app))
                .unwrap();
            html.push_str(&format!(
                "<h3>{title}</h3>\n{}\n",
                buffer_html(terminal.backend().buffer())
            ));
        }
        glut::lang::set_for_thread(None);
        std::fs::write(out, html).unwrap();
    }

    /// T85's preview: the `/` list as the owner opens it, in German, written as HTML to `GLUT_PREVIEW`.
    #[test]
    #[ignore = "writes a preview for the owner to look at"]
    fn preview_commands() {
        let Ok(out) = std::env::var("GLUT_PREVIEW") else {
            return;
        };
        crate::theme::set("glut");
        glut::lang::set_for_thread(Some(glut::lang::Lang::De));
        let (mut app, _reports) = app();
        type_text(&mut app, "/");
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 34)).unwrap();
        terminal
            .draw(|frame| crate::view::draw(frame, &mut app))
            .unwrap();
        let mut html = buffer_html(terminal.backend().buffer());
        type_text(&mut app, "lo");
        terminal
            .draw(|frame| crate::view::draw(frame, &mut app))
            .unwrap();
        html.push_str(&buffer_html(terminal.backend().buffer()));
        glut::lang::set_for_thread(None);
        std::fs::write(out, html).unwrap();
    }

    /// The screens of the preview, each as a `<pre>` of coloured cells.
    fn preview_scenes() -> Vec<(&'static str, String)> {
        use glut::Event;
        let mut scenes = Vec::new();
        for (title, asking) in [
            ("Ein Turn bei der Arbeit", false),
            ("Eine Frage im Modus auto, Seitenpanel offen", true),
        ] {
            let (mut parts, engine) = session::for_tests();
            let mode = if asking { Mode::Auto } else { Mode::Default };
            parts.tools.set_gate(Arc::new(glut::permissions::Gate::new(
                glut::permissions::RuleSet::default(),
                mode,
                Arc::new(glut::permissions::Nobody),
            )));
            let (send, _reports) = mpsc::unbounded_channel();
            let mut app = App::new(Arc::new(parts), engine, send);
            app.panel = Some(asking);
            app.context_used = if asking { 27_400 } else { 12_300 };
            app.cost = Some(0.0412);
            app.transcript.push(crate::transcript::Kind::Owner(
                "Prüf bitte, ob die Tests grün sind, und räum die Warnung auf.".into(),
            ));
            let calls: [(&str, &str, &str, bool); 6] = [
                (
                    "read_file",
                    r#"{"path":"crates/glut/src/run.rs"}"#,
                    "fn run() {}",
                    true,
                ),
                (
                    "grep",
                    r#"{"pattern":"Prepared","path":"crates"}"#,
                    "run.rs:12",
                    true,
                ),
                (
                    "bash",
                    r#"{"command":"cargo test -p glut"}"#,
                    "test result: ok. 585 passed",
                    true,
                ),
                (
                    "edit_file",
                    r#"{"path":"crates/glut/src/run.rs"}"#,
                    "edited",
                    true,
                ),
                ("mcp__demo__ask_form", "{}", "accept", true),
                (
                    "web_fetch",
                    r#"{"url":"https://docs.rs/tokio"}"#,
                    "refused",
                    false,
                ),
            ];
            for (at, (name, arguments, output, ok)) in calls.iter().enumerate() {
                let id = format!("c{at}");
                app.transcript.take(&Event::ToolCall {
                    turn: 1,
                    id: id.clone(),
                    name: (*name).into(),
                    arguments: (*arguments).into(),
                });
                app.transcript.take(&Event::ToolResult {
                    turn: 1,
                    id,
                    name: (*name).into(),
                    ok: *ok,
                    output: (*output).into(),
                    truncated: false,
                });
            }
            app.transcript.take(&Event::AssistantText {
                turn: 1,
                text: "Die Tests sind grün (585). Die Warnung kam von einem ungenutzten Import in `run.rs`; ich habe \
                       ihn entfernt."
                    .into(),
            });
            if asking {
                let (reply, _answer) = oneshot::channel();
                app.on_report(Report::Ask(
                    AskRequest {
                        tool: "bash".into(),
                        target: "git push origin main".into(),
                        scopes: vec!["git push origin main".into(), "git push *".into()],
                        from: None,
                        plugin: None,
                        keychain: false,
                        unsandboxed: false,
                        note: None,
                    },
                    reply,
                ));
                std::mem::forget(_answer);
            }
            let mut terminal =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 30)).unwrap();
            terminal
                .draw(|frame| crate::view::draw(frame, &mut app))
                .unwrap();
            scenes.push((title, buffer_html(terminal.backend().buffer())));
        }
        scenes
    }

    /// A drawn buffer as HTML: a `<pre>` of runs of cells in their colours, the terminal's own fore- and background
    /// as the glut theme's.
    fn buffer_html(buffer: &ratatui::buffer::Buffer) -> String {
        use ratatui::style::Color;
        let css = |color: Color, fallback: &str| match color {
            Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
            Color::Reset => fallback.to_owned(),
            other => format!("{other}").to_lowercase(),
        };
        let mut html = String::from(
            "<pre style=\"background:#1a1a1a;color:#d8d8d8;font:13px/1.25 'JetBrains Mono',monospace;padding:8px\">",
        );
        for y in 0..buffer.area.height {
            let mut run = String::new();
            let mut style = String::new();
            for x in 0..buffer.area.width {
                let cell = &buffer[(x, y)];
                let mut here = format!(
                    "color:{};background:{}",
                    css(cell.fg, "#d8d8d8"),
                    css(cell.bg, "#1a1a1a")
                );
                if cell.modifier.contains(ratatui::style::Modifier::BOLD) {
                    here.push_str(";font-weight:bold");
                }
                if cell.modifier.contains(ratatui::style::Modifier::DIM) {
                    here.push_str(";opacity:.6");
                }
                if here != style {
                    if !run.is_empty() {
                        html.push_str(&format!("<span style=\"{style}\">{run}</span>"));
                    }
                    run.clear();
                    style = here;
                }
                run.push_str(
                    &cell
                        .symbol()
                        .replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;"),
                );
            }
            html.push_str(&format!("<span style=\"{style}\">{run}</span>\n"));
        }
        html.push_str("</pre>");
        html
    }

    #[test]
    fn a_word_that_is_no_theme_offers_those_that_have_it() {
        let (mut app, _reports) = app();
        let before = crate::theme::c().name;
        app.command("theme light");
        let picker = app.picker.take().expect("some are light");
        let names: Vec<&str> = picker.shown().iter().map(|item| &*item.label).collect();
        assert!(names.contains(&"github-light"), "{names:?}");
        assert!(!names.contains(&"tokyo-night"), "{names:?}");
        app.command("theme no-such");
        assert!(app.picker.is_none(), "there is nothing to pick from");
        assert_eq!(crate::theme::c().name, before);
    }
}
