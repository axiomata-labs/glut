//! The window (glut-gui G5–G10, S1–S13): a project picked, then its sessions — the open one's conversation with the
//! model's answers as they stream, the rail of pages and the panel of the project's sessions beside it, the pill at its
//! foot.
//!
//! The session runs on tokio (`glut_app::session`), the window on GPUI's main thread: the session's reports cross on
//! its channel, one by one, into [`GlutWindow::report`]. Nothing of the session is dropped on the window's thread —
//! its parts may hold what only tokio may end (servers, language servers) — but handed back to the runtime.

mod arena;
#[cfg(test)]
mod arena_tests;
mod aside;
#[cfg(test)]
mod aside_tests;
#[cfg(test)]
mod ask_tests;
pub mod asks;
mod attach;
#[cfg(test)]
mod attach_tests;
mod behind;
#[cfg(test)]
mod behind_tests;
mod blocks;
#[cfg(test)]
mod blocks_tests;
mod changes;
#[cfg(test)]
mod changes_tests;
#[cfg(test)]
mod command_tests;
mod commands;
#[cfg(test)]
mod copies_tests;
mod editor;
#[cfg(test)]
mod editor_tests;
mod file;
#[cfg(test)]
mod file_tests;
mod find;
#[cfg(test)]
mod find_tests;
mod gallery;
#[cfg(test)]
mod gallery_tests;
mod goal;
#[cfg(test)]
mod goal_tests;
mod hints;
mod house;
#[cfg(test)]
mod house_tests;
mod keys;
#[cfg(test)]
mod limit_tests;
#[cfg(test)]
mod loop_tests;
mod loops;
mod marking;
#[cfg(test)]
mod marking_tests;
mod overview;
#[cfg(test)]
mod overview_tests;
#[cfg(test)]
mod plan_tests;
mod plans;
#[cfg(test)]
mod plugin_tests;
mod plugins;
mod providers;
#[cfg(test)]
mod providers_tests;
mod rewind;
#[cfg(feature = "shots")]
pub mod sample;
mod seek;
mod send;
#[cfg(test)]
mod server_tests;
mod servers;
mod side;
#[cfg(test)]
mod side_tests;
#[cfg(test)]
mod side_ways_tests;
mod squad;
#[cfg(test)]
mod squad_tests;
mod start;
#[cfg(test)]
mod start_tests;
mod subagents;
#[cfg(test)]
mod subagents_tests;
mod talk_keys;
mod team;
#[cfg(test)]
mod team_tests;
#[cfg(test)]
mod tree_tests;
mod trees;
mod vim;
#[cfg(test)]
mod vim_tests;
mod writing;
#[cfg(test)]
mod writing_tests;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use glut::Event;
use glut::paths::Real as _;
use glut::permissions::Mode;
use glut::permissions::settings::Trust;
use glut_app::ask::Settle;
use glut_app::branch::Branch;
use glut_app::budget::Budget;
use glut_app::goes_on::Rights;
use glut_app::held::{By, Held, Taken};
use glut_app::host::{Host, Launch, Screen};
use glut_app::meter::{self, Near};
use glut_app::notify::Choice;
use glut_app::prefs::Prefs;
use glut_app::providers::Lacking;
use glut_app::session::{self, Report};
use glut_app::team::{Leaves, Queued, Team};
use glut_app::text::Thinking;
use glut_app::vi::Mode as Vi;
use glut_app::worktree::{self, Tree};
use glut_app::{projects, store, text, tr};
use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::TextareaState;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::files::{self, Pick};
use schimmer::parts::{
    ChatAsk, ChatHistory, ChatInput, ChatPlace, Dialog, DiffRow, EmptyState, Key, Notice,
    NoticeTone, Tip, grown, tip,
};
use schimmer::shell::{Anchor, Float, Page, Palette, Rail, Shell, Slab, text_scale};
use schimmer::theme;
use schimmer::window::Opening;
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::sync::oneshot::Receiver;
use tokio::sync::oneshot::error::TryRecvError;
use tokio::task::JoinHandle;

use crate::arena::Arenas;
use crate::asks::Open;
use crate::blank;
use crate::card;
use crate::changes::Changes;
use crate::diagram::Diagrams;
use crate::diffs::Unfolded;
use crate::form::Draft;
use crate::history::History;
use crate::live::{After, ENDING_LOOK, ENDING_WAIT, Hold, Inbox, Live, Wanted, Work};
use crate::look;
use crate::menus;
use crate::overview::{Overview, Said, Tab};
use crate::panel::{self, Asked, SessionsPanel};
use crate::pictures::Picture;
use crate::pill::{self, Fit, Pill, Spend};
use crate::place::Place;
use crate::plans::Plans;
use crate::settings::{self, SettingsPage};
use crate::steps::{BAR_ROOM, Drawing, Outline, READ_ACROSS, READING_WIDTH};
use crate::supply::{Supplying, Target};
use crate::talk::Talk;
use crate::texts::{fill, t};
use commands::How;
use overview::OVERVIEW_WIDTH;
use providers::Unmade;
pub(crate) use side::{To, Where};

/// How many of `count` cards of at least `least` stand beside each other in `room` with `gap` between them, px: four as
/// two and two, not three and one.
fn abreast(count: usize, room: f32, least: f32, gap: f32) -> u16 {
    let fits = ((room + gap) / (least + gap)) as usize;
    match fits.clamp(1, count.max(1)) {
        3 if count == 4 => 2,
        beside => beside as u16,
    }
}

/// The window's size at its first opening, px.
const WINDOW: (f32, f32) = (1100., 760.);
/// The smallest it gets, px: a little higher than Schimmer's own, so the rail's pages keep their names.
const LEAST: (f32, f32) = (480., 390.);
/// The room around and between a page's parts, px.
const PAD: f32 = 16.;
const GAP: f32 = 12.;
/// The room the pill takes at the window's foot, kept free under the conversation's field, px.
pub(crate) const PILL_ROOM: f32 = 56.;
/// The room under a page that scrolls, px: only what stands fast at its foot — its `keys` — keeps clear of the pill,
/// what scrolls goes down to it.
pub(crate) fn foot_room(keys: bool) -> f32 {
    if keys { PILL_ROOM } else { 0. }
}
/// The pill's seams between its parts: their height, px, and how faint.
const PILL_SEAM: f32 = 14.;
const PILL_SEAM_INK: f32 = 0.35;
/// The mode chip's dot, px, and how strong the accent washes a chip of a mode that changes things unasked.
const PILL_DOT: f32 = 6.;
const PILL_CHIP_WASH: f32 = 0.16;
/// How often the page is drawn while a turn runs.
const CLOCK: std::time::Duration = std::time::Duration::from_secs(1);
/// How long after the provider's cache lapses the pill is drawn again.
const LAPSE_MARGIN: std::time::Duration = std::time::Duration::from_millis(50);
/// The longest a name in the pill is drawn, px: the rest is cut with "…", whole in its tip.
const PILL_NAME: f32 = 180.;
/// The context meter's width, px.
const PILL_METER: f32 = 36.;
/// The app's name to the system.
const APP_ID: &str = "com.glut-ai.glut-gui";
/// The tags of the notifications that a question waits and that a turn ended: a newer one replaces its like, the window
/// in front takes them away.
const ASK_NOTIFICATION: &str = "glut-ask";
const END_NOTIFICATION: &str = "glut-end";
/// What the rail and the sessions' panel take of the window's width, and the least of it a conversation is read well
/// in, px in words of the look's own size: where both do not fit, the panel folds by itself.
const SIDES: f32 = 412.;
const PAGE_LEAST: f32 = 448.;
/// The page's narrowest beside Details, px in words of the look's own size: a card with its keys, and the pill over its
/// foot. Where both do not fit, what Details shows stands on the card. Beside it, what the folded rail takes, and the
/// gaps.
const PAGE_MIN: f32 = 340.;
const RAIL: f32 = 96.;
const GAPS: f32 = 44.;
/// The page's width below which a card's keys are named short, and the window's height below which an open question
/// stands alone, px in words of the look's own size.
const TIGHT: f32 = 480.;
const LOW: f32 = 560.;
/// The trust card's widest, px.
const TRUST_WIDTH: f32 = 560.;
/// The Details slab's narrowest width, px: a diff's numbers and a line beside them.
const DETAILS_MIN: f32 = 360.;
/// The name over the model's answers.
const GLUT: &str = "Glut";

/// The rail's pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKind {
    Conversation,
    Changes,
    Plans,
    Arena,
    Settings,
}

/// The pages of the work, in the rail's order; the settings stand apart at its foot, as in the family's other apps.
const WORK: [PageKind; 4] = [
    PageKind::Conversation,
    PageKind::Changes,
    PageKind::Plans,
    PageKind::Arena,
];

/// Where the window stands.
enum Stage {
    /// No project open: the panel lists them, the page says so — and why the last folder was refused.
    Empty { refused: Option<String> },
    /// A project whose own `.glut/` brings something, not trusted yet: what trust would add, and since when the card
    /// stands (a click before it settled counts for nothing).
    Trusting {
        /// As a question's: what was read of one card is never another's.
        number: u64,
        wanted: Wanted,
        offered: Vec<String>,
        settle: Settle,
    },
    /// This session is being made; a kept one shows its conversation meanwhile.
    Starting(Wanted),
    /// It cannot be made yet: a provider, its key or its model is missing.
    Lacking { wanted: Wanted, lacking: Lacking },
    /// It could not be made: why, and which, to try it again.
    Failed {
        reason: String,
        wanted: Option<Box<Wanted>>,
    },
    /// A session runs.
    Talking(Box<Live>),
    /// A kept session that can only be read here.
    Reading(Box<Reading>),
    /// The app quits.
    Closed,
}

/// A kept session shown without running.
struct Reading {
    kept: store::Session,
    talk: Talk,
    why: ReadOnly,
}

/// Why a session can only be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadOnly {
    /// The folder it worked in is gone: it goes on in the project's main folder.
    Gone,
    /// The project's main folder is gone too: there is nowhere to go on.
    ProjectGone,
    /// It is open elsewhere — where, if that could be read.
    Elsewhere(Option<By>),
}

/// Where the owner goes from the session in the window.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Next {
    /// To this kept session, of this project.
    Session {
        id: String,
        project: PathBuf,
        find: Option<String>,
    },
    /// To a new one.
    New,
    /// To this project, with a new session in it.
    Project(PathBuf),
}

/// The host a window's session runs under: no studio around it, nothing to split into yet.
struct WindowHost;

impl Host for WindowHost {
    fn beside(&self) -> bool {
        true
    }
}

/// Makes a session in `folder`, its reports on `reports`.
async fn make(
    folder: PathBuf,
    on: behind::On,
    reports: mpsc::UnboundedSender<Report>,
) -> Result<behind::Made, String> {
    let mut launch = Launch::owner(folder, on.provider, on.model);
    // The window's projects are its own.
    launch.projects = false;
    launch.screen = Screen::Window;
    launch.granted = on.granted;
    let (parts, engine) = session::build(launch, Arc::new(WindowHost), reports).await?;
    if on
        .effort
        .is_none_or(|effort| effort == engine.endpoint.effort)
    {
        return Ok((parts, engine));
    }
    let (provider, model) = (engine.provider.as_str(), engine.model_name());
    let (engine, _) = session::engine(&parts, Some(provider), Some(model), on.effort).await?;
    Ok((parts, engine))
}

/// Glut's window.
pub struct GlutWindow {
    home: PathBuf,
    runtime: Handle,
    page: PageKind,
    stage: Stage,
    /// Counts the sessions started: a session built after the owner went elsewhere is not taken.
    started: u64,
    /// The task that carries the running session's reports into the window; dropped, it stops.
    carry: Option<Task<()>>,
    /// The sessions that go on behind the one in the window, the one left last at the end.
    behind: Vec<behind::Behind>,
    /// Those of them that stand in sight beside the window's own.
    sides: side::Sides,
    /// How those ended that the owner has not looked at since, by their ids.
    ended: HashMap<String, panel::Ended>,
    /// The answer suggested in the empty field, as it stands there.
    offered: Option<String>,
    /// Whether the month came near the sum the owner wants to hear about.
    month: glut_app::spending::Watch,
    /// `/bg`'s words whose sessions are still being made.
    begins: Vec<behind::Begin>,
    /// What was done to each server last, by its number.
    server_acts: HashMap<String, u64>,
    /// The window said that one of them waits: until this runs out it says nothing of others, which asked meanwhile.
    asked_again: Option<Task<()>>,
    asked_meanwhile: bool,
    /// What the sessions share: their messages, requests and helpers (#142).
    team: Team,
    team_watch: Option<Task<()>>,
    /// What went between the sessions.
    said: Said,
    /// A worktree is being made for a new session.
    treeing: Option<u64>,
    /// How the sessions stood that the window ended by itself, by their ids.
    stood: HashMap<String, Rights>,
    /// Wakes for the round of a loop that is due next.
    loop_watch: Option<Task<()>>,
    /// Wakes for the turn that begins on what subagents answered, and when that is.
    answers_watch: Option<(Instant, Task<()>)>,
    /// The owner's plans, and how they are started.
    plans: Plans,
    arenas: Arenas,
    editors: editor::Editors,
    starts: plans::Starts,
    /// This window is still to find the other Glut windows of the machine: never in a test, nor for a picture.
    meets: bool,
    /// What they ask of this one, taken as it comes.
    inlet: Option<Task<()>>,
    /// Looks after the sessions behind the window, while there are any.
    behind_watch: Option<Task<()>>,
    /// The commands agents left running, at the last look.
    jobs: usize,
    /// The helper being made, by its name.
    coming: Option<Queued>,
    /// The owner said yes to more agents at work than they are first asked about.
    more_sure: bool,
    /// The timer that draws the pill again when the provider's cache lapses; a newer one replaces (and ends) it.
    lapse: Option<Task<()>>,
    /// Draws the page every second while a turn runs, for the time it says: nothing else may move, least of all where
    /// the system asks for less motion.
    clock: Option<Task<()>>,
    /// Ends the session when the app quits.
    _quitting: Subscription,
    /// The window itself, for what needs it where only the app is at hand.
    window: AnyWindowHandle,
    input: Entity<TextareaState>,
    _typed: Subscription,
    /// What a command written in the field still expects, faint after the cursor.
    hint: Option<String>,
    /// Whether what stands in the field is a command of the owner's own (`!`), and for them alone (`!!`).
    own: Option<bool>,
    /// The pictures over the field, for the next message, and how many are being read.
    pictures: Vec<Picture>,
    being_read: Vec<attach::Coming>,
    /// The documents of the session left last that the message in the field names: sent to another, it takes them
    /// along.
    along: Vec<glut::documents::Given>,
    /// Where the pictures shown over the field begin, where there is no room for all of them.
    pictures_from: usize,
    /// The word with a `/` or an `@` being written, and the files that fit one.
    ask: Option<ChatAsk>,
    found: Option<(ChatAsk, Vec<String>)>,
    /// The files listed last, and the folder being listed.
    files: Option<commands::Files>,
    listing: Option<PathBuf>,
    /// What Glut asks before something the owner wrote goes on.
    asking: Option<commands::Question>,
    /// What the owner is doing with their providers, over the page.
    supplying: Option<Supplying>,
    /// The field of it that is still to get the keys.
    supply_keys: Option<FocusHandle>,
    /// Since when a dialog of the window's stands, and whether the owner went to one of its keys with ⇥.
    dialog: Settle,
    /// The dialog's yes covers all it shows, and the end of that was not in sight yet.
    unread: bool,
    /// The team the owner is choosing (`/team`), and since when one waits for their word over the field.
    teaming: Option<squad::Teaming>,
    team_settle: Settle,
    dialog_tabbed: bool,
    /// When Escape was pressed last with nothing to stop: a second one goes back.
    escaped: Option<Instant>,
    /// What the owner sent from this window, and how far back in it ↑ went.
    sent: keys::Sent,
    /// The field is edited the vi way (`/vim`).
    vim: Option<vim::Vim>,
    /// The words an open list stood for when Escape closed it: the next one stops Glut.
    list_left: Option<SharedString>,
    /// The message in the owner's own editor.
    out: writing::Out,
    /// Answers keys before the field and the dialogs hear them.
    _keys: Subscription,
    /// What the system is to tell the owner, as `/notify` last said it.
    notify: Option<&'static str>,
    /// How the model's thinking stands in the conversation (`/thinking`).
    thinking: Thinking,
    /// The open project's main folder, and the panel of its sessions.
    project: Option<PathBuf>,
    panel: Entity<SessionsPanel>,
    _asked: Subscription,
    /// The owner opened the panel in a window too narrow to keep it open by itself.
    panel_called: bool,
    narrow: bool,
    /// Too narrow for a card's keys at their full length, and too low for more than an open question.
    tight: bool,
    low: bool,
    /// The window's height, px.
    height: f32,
    /// The field gives a question its room: one line of `resting` stands for it.
    rests: bool,
    resting: Entity<TextareaState>,
    /// The owner is asked whether Glut may quit, for something would go with it.
    quitting: bool,
    /// The session shown for its question alone, and where the owner came from.
    visit: Option<behind::Visit>,
    /// Counts the kept sessions read from the disk: one another choice overtook is not opened.
    loads: u64,
    /// The one being read now.
    loading: Option<String>,
    /// The conversation's pictures large over the window.
    gallery: gallery::Gallery,
    marking: marking::Marking,
    /// What the answers name is looked up once this frame is drawn.
    names_due: bool,
    /// What lay before a card as it last looked for the keys, and when it got them back from a field beside it.
    covered: asks::Covered,
    /// The dialog that had them went just now.
    uncovered: bool,
    keys_back: Option<Instant>,
    /// The sessions left whose turns still end, on the runtime.
    ending: Vec<JoinHandle<()>>,
    branch: Branch,
    /// The title the window was given last.
    title: String,
    settings: Entity<SettingsPage>,
    /// The owner's plugins as the settings manage them.
    shelf: plugins::Shelf,
    house: house::House,
    _supplies: [Subscription; 6],
    changes: Changes,
    /// The window's own focus: a card's keys answer also where the key the owner clicked went with the card before.
    focus: FocusHandle,
    /// The conversation's rows the owner folded or unfolded against how they stand by themselves.
    turned: HashSet<SharedString>,
    /// Where the owner reads in the conversation that shows.
    history: History,
    /// What is looked for in it.
    finding: Option<find::Finding>,
    /// How far the owner read in a side question's answer.
    aside: aside::Reading,
    /// Where the owner was as they had every key shown.
    before_keys: PageKind,
    /// The conversation is read block by block, with the keys alone.
    reader: Option<blocks::Reader>,
    /// Where the last search was closed, in a text that was only shown for it.
    left: Option<crate::find::Left>,
    /// The words to look for in a session once it is open: it was found by them.
    to_find: Option<(String, String)>,
    /// What had the keys before a dialog stood over it.
    under_dialog: Option<FocusHandle>,
    /// The owner had the keys in the message's field as the session went that it belongs to.
    wrote: bool,
    /// The overview beside the conversation, and what looks at the to-dos while it is seen.
    overview: Overview,
    overview_clock: Option<Task<()>>,
    _adding: [Subscription; 2],
    /// How far the open question's card is scrolled, and whether its end was seen.
    reading: card::Reading,
    /// The page's width as last laid out, px.
    page_width: f32,
    /// The height the conversation and the search's bar over it have together, px, as it was drawn last.
    history_height: f32,
    /// How Enter was pressed last.
    enter: keys::HeldKey,
    /// The same of Escape.
    escape: keys::HeldKey,
    /// The key now on its way was taken before anything heard it.
    taken: bool,
    /// How much the pill says, by the page's width as last laid out.
    pill_fit: Fit,
    /// The rows of the diff in Details, and for which question they were made.
    diff_rows: Option<(u64, Arc<[DiffRow]>)>,
    /// How far the owner unfolded the diff of which question.
    unfolded: (u64, Unfolded),
    /// What the owner filled in on the open question's card so far.
    pub(crate) draft: Option<Draft>,
    /// What the field is about to hold: it changes only with the window at hand, a moment after what goes on here.
    due: VecDeque<side::Due>,
    /// The card's own focus, and whether a card stood when the page was last drawn: what had the keys went with it.
    ask_focus: FocusHandle,
    carded: bool,
    /// When a press on the question card began, where it may count: on the card, in a window already in front.
    pub(crate) pressed: Option<Instant>,
    /// When Enter or the space bar went down on one of the card's keys, and whether ⇥ went there from another.
    struck: Option<Instant>,
    tabbing: bool,
    /// What has the keys since the mouse was pressed in the conversation; none once they went on from there. Never held
    /// by this alone: what is gone has them no more.
    talk_pressed: Option<WeakFocusHandle>,
    /// The window has the room for Details beside the conversation; else the card shows what stands there.
    beside: bool,
    /// Whether the window is in front: a question asked while it is not says so by a system notification, and the
    /// card's time starts when it comes forward.
    active: bool,
    _activation: Subscription,
    /// Dresses the window anew when the system turns light or dark and the owner's theme follows it.
    _appearance: Subscription,
    /// Where the window stands since the owner last moved or sized it; kept as it closes.
    place: Option<Place>,
    _placed: Subscription,
}

/// Says who the app is, before a window opens: without it the system takes no notification from it.
pub fn identify(cx: &App) {
    cx.set_app_identity(APP_ID, GLUT);
}

/// Opens Glut's window — on `folder` straight away where one is named.
pub fn open(home: PathBuf, runtime: Handle, folder: Option<PathBuf>, cx: &mut App) {
    let opened = open_with(home, runtime, WINDOW, cx, move |view, _, cx| {
        view.meets = true;
        view.starts = plans::Starts::system();
        view.watch_runs(cx);
        view.keep_house(cx);
        match folder {
            Some(folder) => view.open_folder(where_it_lies(folder), cx),
            None => view.open_last(cx),
        }
    });
    cx.spawn(async move |cx| {
        if let Err(err) = opened.await {
            eprintln!("glut-gui: the window did not open: {err}");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

/// Opens the window, `size` at its first opening, and has `begin` fill it.
fn open_with(
    home: PathBuf,
    runtime: Handle,
    size: (f32, f32),
    cx: &mut App,
    begin: impl FnOnce(&mut GlutWindow, &mut Window, &mut Context<GlutWindow>) + 'static,
) -> Task<Result<(AnyWindowHandle, Entity<GlutWindow>)>> {
    let opening = Opening::main(size.0, size.1).title(GLUT);
    let mut options = opening.options(cx);
    options.window_min_size = Some(gpui_kit::size(px(LEAST.0), px(LEAST.1)));
    // By this name a Linux desktop finds the entry the window belongs to, and with it its icon.
    options.app_id = Some(APP_ID.to_owned());
    if let Some(place) = Place::read(&home) {
        place.apply(&mut options, cx);
    }
    // As Schimmer's own `window::open`, which takes no place: gpui-kit's root is made after the view, so its ground is
    // cleared once this is done, before the first frame.
    gpui_kit::open_window(options, cx, move |window, cx| {
        window.defer(cx, theme::clear_ground);
        cx.new(|cx| {
            let mut view = GlutWindow::new(home, runtime, window, cx);
            menus::bind(&cx.weak_entity(), cx);
            // The window's own close button.
            let closing = cx.weak_entity();
            window.on_window_should_close(cx, move |_, cx| {
                closing
                    .update(cx, |view, cx| view.may_quit(cx))
                    .unwrap_or(true)
            });
            begin(&mut view, window, cx);
            view
        })
    })
}

impl GlutWindow {
    fn new(home: PathBuf, runtime: Handle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        look::fit(window.viewport_size(), cx);
        let input = cx.new(|cx| ChatInput::state(t().placeholder, window, cx));
        let settings = cx.new(|_| SettingsPage::new());
        // The tree's slab is drawn by the window: a pick or a fold draws it again.
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();
        // Whatever changed here may be what a goal waited for: a question answered, words taken back.
        cx.observe_self(Self::step_goals).detach();
        let panel = cx.new(|cx| SessionsPanel::new(home.clone(), window, cx));
        let thinking = Prefs::load(&home).thinking.unwrap_or_default();
        let vim = Self::vim_of(&home);
        let (overview, _adding) = Self::make_overview(window, cx);
        let view = cx.weak_entity();
        cx.on_system_notification_response(move |pressed, cx| {
            view.update(cx, |view, cx| view.notice_pressed(&pressed.tag, cx))
                .ok();
        });
        let sides = side::Sides::of(&home);
        Self {
            _asked: cx.subscribe_in(&panel, window, |view, _, asked: &Asked, window, cx| {
                view.asked_by_panel(asked.clone(), window, cx);
            }),
            panel,
            project: None,
            panel_called: false,
            narrow: false,
            tight: false,
            low: false,
            height: f32::from(window.viewport_size().height),
            rests: false,
            resting: cx.new(|cx| ChatInput::state("", window, cx)),
            quitting: false,
            visit: None,
            loads: 0,
            loading: None,
            gallery: gallery::Gallery::default(),
            marking: marking::Marking::default(),
            names_due: false,
            covered: asks::Covered::default(),
            uncovered: false,
            keys_back: None,
            ending: Vec::new(),
            stage: Stage::Empty { refused: None },
            home,
            runtime,
            page: PageKind::Conversation,
            started: 0,
            carry: None,
            behind: Vec::new(),
            sides,
            ended: HashMap::new(),
            offered: None,
            month: Default::default(),
            begins: Vec::new(),
            server_acts: HashMap::new(),
            asked_again: None,
            asked_meanwhile: false,
            team: Team::new(false),
            team_watch: None,
            said: Said::default(),
            treeing: None,
            stood: HashMap::new(),
            loop_watch: None,
            answers_watch: None,
            plans: Plans::new(),
            arenas: Arenas::default(),
            editors: editor::Editors::default(),
            starts: plans::Starts::nothing(),
            meets: false,
            inlet: None,
            behind_watch: None,
            jobs: 0,
            coming: None,
            more_sure: false,
            lapse: None,
            clock: None,
            _quitting: cx.on_app_quit(|view, cx| {
                view.close();
                // Last: one deleted may have been the one that ended just now.
                view.panel.update(cx, |panel, _| panel.delete_now());
                async {}
            }),
            window: window.window_handle(),
            _typed: cx.observe_in(&input, window, |view, _, window, cx| {
                view.vim_sees(window, cx);
                view.typed(cx);
            }),
            input,
            hint: None,
            own: None,
            pictures: Vec::new(),
            being_read: Vec::new(),
            along: Vec::new(),
            pictures_from: 0,
            ask: None,
            found: None,
            files: None,
            listing: None,
            asking: None,
            supplying: None,
            supply_keys: None,
            dialog: Settle::default(),
            teaming: None,
            team_settle: Settle::default(),
            unread: false,
            dialog_tabbed: false,
            escaped: None,
            sent: keys::Sent::default(),
            vim,
            list_left: None,
            out: writing::Out::default(),
            _keys: Self::hear_keys(cx),
            notify: None,
            thinking,
            branch: Branch::default(),
            title: GLUT.to_owned(),
            _supplies: [
                cx.subscribe(&settings, |view, _, asked: &settings::Asked, cx| {
                    view.asked_by_settings(asked.clone(), cx);
                }),
                cx.subscribe(&settings, |view, _, asked: &settings::AskedServer, cx| {
                    view.asked_of_server(asked.clone(), cx);
                }),
                cx.subscribe(&settings, |view, _, asked: &settings::AskedPlugin, cx| {
                    view.asked_of_plugin(asked.clone(), cx);
                }),
                cx.subscribe(&settings, |view, _, asked: &settings::AskedStorage, cx| {
                    view.asked_of_storage(asked, cx);
                }),
                cx.subscribe(&settings, |view, _, asked: &settings::AskedAbout, cx| {
                    view.asked_about(asked, cx);
                }),
                cx.subscribe(&settings, |view, _, asked: &settings::AskedWriting, cx| {
                    view.asked_of_writing(asked, cx);
                }),
            ],
            shelf: plugins::Shelf::default(),
            house: house::House::default(),
            settings,
            changes: Changes::of(String::new()),
            focus: cx.focus_handle(),
            turned: HashSet::new(),
            history: History::default(),
            finding: None,
            aside: aside::Reading::default(),
            before_keys: PageKind::Conversation,
            reader: None,
            left: None,
            to_find: None,
            under_dialog: None,
            wrote: false,
            overview,
            overview_clock: None,
            _adding,
            reading: card::Reading::default(),
            page_width: f32::from(window.viewport_size().width),
            history_height: f32::from(window.viewport_size().height),
            enter: keys::HeldKey::default(),
            escape: keys::HeldKey::default(),
            taken: false,
            pill_fit: Fit::default(),
            diff_rows: None,
            unfolded: Default::default(),
            draft: None,
            due: VecDeque::new(),
            ask_focus: cx.focus_handle(),
            carded: false,
            pressed: None,
            talk_pressed: None,
            struck: None,
            tabbing: false,
            beside: true,
            active: window.is_window_active(),
            _activation: cx.observe_window_activation(window, |view, window, cx| {
                view.active = window.is_window_active();
                // Where another window came to the front meanwhile, a key let go was told to that one.
                view.enter.let_go();
                view.escape.let_go();
                if view.active {
                    // Files may have changed in another program meanwhile, and an editor been opened.
                    view.read_changes(cx);
                    view.meet_editor(cx);
                    // The owner may come from a shell where they did something to a plugin.
                    if let Some(diagrams) = Diagrams::of(cx) {
                        diagrams.plugins_changed();
                    }
                    // A card stands for the owner from the moment the window is in front.
                    match &mut view.stage {
                        Stage::Talking(live) => {
                            live.asks.restart();
                        }
                        Stage::Trusting { settle, .. } => settle.restart(),
                        _ => {}
                    }
                    view.behind_seen(cx);
                    for told in [ASK_NOTIFICATION, END_NOTIFICATION] {
                        cx.dismiss_system_notification(told).detach();
                    }
                    // Another Glut may have worked on the project meanwhile.
                    view.panel.update(cx, |panel, cx| panel.refresh(cx));
                }
                view.pressed = None;
                cx.notify();
            }),
            place: None,
            _placed: cx.observe_window_bounds(window, |view, window, cx| {
                view.place = Some(Place::of(window, cx));
                look::fit(window.viewport_size(), cx);
            }),
            _appearance: cx.observe_window_appearance(window, |_, window, cx| {
                look::system_changed(window, cx);
            }),
        }
    }

    /// Opens the project `folder` belongs to, with a new session in `folder`.
    fn open_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.open(Wanted::new(folder), cx);
    }

    /// Opens the project open last (P8) — the one worked in last where the panel kept none, its folder is gone or the
    /// owner took it off the list —, with a new session; none where there is none. Looked for off the window's thread:
    /// every kept session may be read for it, and a folder on a disk that hangs would hold the window up.
    fn open_last(&mut self, cx: &mut Context<Self>) {
        let (home, kept) = (self.home.clone(), self.panel.read(cx).last_project());
        let found = cx.background_spawn(async move {
            // One the owner took off the list since is not brought back.
            let hidden = projects::Picks::load(&home).hidden;
            let shown = |kept: &PathBuf| !hidden.iter().any(|hidden| &hidden.folder == kept);
            kept.filter(|kept| kept.is_dir() && shown(kept))
                .or_else(|| {
                    projects::list(&home)
                        .into_iter()
                        .max_by_key(|project| project.last)
                        .map(|project| project.folder)
                })
        });
        cx.spawn(async move |this, cx| {
            let Some(last) = found.await else { return };
            this.update(cx, |view, cx| {
                // The owner chose meanwhile: that stands.
                if matches!(view.stage, Stage::Empty { refused: None }) && view.project.is_none() {
                    view.open_folder(last, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Opens a session — its folder checked first: Glut works in no system folder, nor the home folder itself.
    fn open(&mut self, mut wanted: Wanted, cx: &mut Context<Self>) {
        // From here on the folder where it really lies: trust is kept for, and judged by, that path. One kept from
        // before is still the one it was: what the owner names comes resolved.
        let checked = glut::folders::still(&wanted.folder)
            .and_then(|()| worktree::check_working(&wanted.folder, &self.home, &[]));
        match checked {
            Ok(folder) => wanted.folder = folder,
            Err(reason) => {
                self.close_project(Some(refused_folder(&reason)), cx);
                if let Some(tree) = wanted.tree {
                    self.drop_tree(tree, cx);
                }
                return;
            }
        }
        // A kept session holds its project: a helper's copy would name itself.
        let project = wanted
            .kept
            .as_ref()
            .and_then(|kept| kept.project.clone())
            .unwrap_or_else(|| projects::of(&wanted.folder, &self.home).project);
        self.project = Some(project.clone());
        self.panel
            .update(cx, |panel, cx| panel.of(Some(project), cx));
        // The terminal's rules, asked first: what the project's own `.glut/` would add once trusted, where it may be.
        match untrusted_offers(&wanted.folder, &self.home) {
            Some(offered) => self.ask_trust(wanted, offered, cx),
            None => self.start(wanted, cx),
        }
    }

    /// Puts up the trust card of the folder of `wanted`.
    fn ask_trust(&mut self, wanted: Wanted, offered: Vec<String>, cx: &mut Context<Self>) {
        self.leave(
            Stage::Trusting {
                number: crate::asks::number(),
                wanted,
                offered,
                settle: Settle::default(),
            },
            cx,
        );
        self.page = PageKind::Conversation;
        cx.notify();
    }

    /// The owner's answer on the trust card: trusted (kept in `~/.glut/trusted.json`, as `/trust on` keeps it) or not,
    /// the session then starts. What trust would add is read again first: changed meanwhile, the owner is asked anew.
    fn trust_answer(&mut self, trusted: bool, cx: &mut Context<Self>) {
        if !matches!(self.stage, Stage::Trusting { .. }) {
            return;
        }
        let Stage::Trusting {
            wanted, offered, ..
        } = std::mem::replace(&mut self.stage, Stage::Closed)
        else {
            return;
        };
        let folder = &wanted.folder;
        if trusted && let Some(now) = untrusted_offers(folder, &self.home) {
            if now != offered {
                self.ask_trust(wanted, now, cx);
                return;
            }
            let kept = Trust::load(&self.home)
                .map_err(|err| err.to_string())
                .and_then(|mut trust| trust.add(&self.home, folder).map_err(|err| err.to_string()));
            if let Err(reason) = kept {
                let failed = Stage::Failed {
                    reason,
                    wanted: Some(Box::new(wanted)),
                };
                self.leave(failed, cx);
                cx.notify();
                return;
            }
        }
        self.start(wanted, cx);
    }

    /// Makes the session on the runtime; the window waits on it.
    fn start(&mut self, wanted: Wanted, cx: &mut Context<Self>) {
        let folder = wanted.folder.clone();
        let (provider, model) = providers::begins_on(&wanted, &self.home);
        let (home, asked) = (self.home.clone(), provider.clone());
        let stood = wanted
            .kept
            .as_ref()
            .and_then(|kept| self.stood.get(&kept.id));
        let granted = stood.map(|stood| stood.granted.clone()).unwrap_or_default();
        self.leave(Stage::Starting(wanted), cx);
        let started = self.started;
        self.shows_talk();
        let (reports, inbox) = mpsc::unbounded_channel();
        let on = behind::On {
            provider,
            model,
            effort: None,
            granted,
            budget: None,
        };
        let making = make(folder, on, reports.clone());
        let built = self.runtime.spawn(async move {
            match making.await {
                Ok(built) => Ok(built),
                Err(reason) => Err(Unmade::of(reason, home, asked).await),
            }
        });
        cx.spawn(async move |this, cx| {
            let built = built
                .await
                .map_err(|err| Unmade::Why(err.to_string()))
                .flatten();
            this.update(cx, |view, cx| {
                view.built(started, built, reports, inbox, cx)
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The session of start `started` was made, or why not.
    fn built(
        &mut self,
        started: u64,
        built: Result<behind::Made, Unmade>,
        reports: mpsc::UnboundedSender<Report>,
        inbox: mpsc::UnboundedReceiver<Report>,
        cx: &mut Context<Self>,
    ) {
        let wanted = match std::mem::replace(&mut self.stage, Stage::Closed) {
            Stage::Starting(wanted) if started == self.started => wanted,
            other => {
                self.stage = other;
                return self.built_beside(started, built, reports, inbox, cx);
            }
        };
        let made = match built {
            Ok(made) => made,
            Err(unmade) => {
                self.stage = match unmade {
                    Unmade::Lacks(lacking) => Stage::Lacking { wanted, lacking },
                    Unmade::Why(reason) => Stage::Failed {
                        reason,
                        wanted: Some(Box::new(wanted)),
                    },
                };
                return cx.notify();
            }
        };
        if let Err(reason) = Self::may_work_in(&wanted, &made) {
            self.hand_back(made);
            self.close_project(Some(reason), cx);
            return;
        }
        let inbox: Inbox = Arc::new(tokio::sync::Mutex::new(inbox));
        self.branch = Branch::default();
        self.takes_sent(wanted.talk.mine_sent());
        let live = match self.live_from(wanted, made, reports, Arc::clone(&inbox), cx) {
            Ok(live) => live,
            Err(reason) => {
                self.stage = Stage::Failed {
                    reason,
                    wanted: None,
                };
                return cx.notify();
            }
        };
        self.carry = Some(Self::carries(live.kept.id.clone(), inbox, cx));
        self.stage = Stage::Talking(Box::new(live));
        // A plugin installed in a terminal meanwhile draws from now on, too.
        if let Some(diagrams) = Diagrams::of(cx) {
            diagrams.plugins_changed();
        }
        self.sync_team(cx);
        self.meet_others(cx);
        self.meet_editor(cx);
        self.ask_branch_files(cx);
        cx.notify();
    }

    /// Why Glut does not work in the folder of `wanted`: asked again with the owner's read-deny list as the sandbox of
    /// what was `made` holds it — a folder it hides is no place to work.
    fn may_work_in(wanted: &Wanted, (parts, _): &behind::Made) -> Result<(), String> {
        let sandbox = parts.config.sandbox.as_ref();
        let deny_read = sandbox.map(|sandbox| sandbox.deny_read.clone());
        worktree::check_working(&wanted.folder, &parts.home, &deny_read.unwrap_or_default())
            .map(drop)
            .map_err(|reason| refused_folder(&reason))
    }

    /// The session `wanted`, of what was `made` for it, in its role and as the owner left it.
    ///
    /// # Errors
    ///
    /// Why it does not come to be: Glut may not work there, or without its role it would be free to do more than the
    /// owner meant.
    fn live_from(
        &mut self,
        mut wanted: Wanted,
        made: behind::Made,
        reports: mpsc::UnboundedSender<Report>,
        inbox: Inbox,
        cx: &mut Context<Self>,
    ) -> Result<Live, String> {
        if let Err(reason) = Self::may_work_in(&wanted, &made) {
            self.hand_back(made);
            self.drops(wanted.tree, cx);
            return Err(reason);
        }
        let role = wanted.role.take();
        let mut live = Live::new(wanted, made.0, made.1, reports, inbox);
        if let Some(role) = role
            && let Err(reason) = live.play(Some(&role))
        {
            self.end(Box::new(live), cx);
            return Err(reason);
        }
        self.ended.remove(&live.kept.id);
        if let Some(stood) = self.stood.remove(&live.kept.id) {
            behind::set_up_as(&mut live, stood);
        }
        Ok(live)
    }

    /// The conversation stands in the window — but where those that stood together come back by themselves: whoever
    /// looks something up elsewhere meanwhile stays there.
    fn shows_talk(&mut self) {
        if !self.sides.come_back() {
            self.page = PageKind::Conversation;
        }
    }

    /// A session's parts the window no longer wants go back to the runtime, which ends them.
    fn hand_back<T: Send + 'static>(&self, what: T) {
        drop(self.runtime.spawn_blocking(move || drop(what)));
    }

    /// The window moves to `next`: the session there goes on behind it (S9), or ends where the owner did nothing in it;
    /// and a session still being built is no longer wanted.
    fn leave(&mut self, next: Stage, cx: &mut Context<Self>) {
        self.started += 1;
        // Said for one still being read: whatever overtakes it has no part in it.
        let arrived = self.loading.is_none() && !self.tree_comes();
        let comes = self.sides.goes_on().filter(|_| arrived);
        if matches!(next, Stage::Closed) {
            // To one that runs ([`Self::bring`]): what was on its way back meanwhile comes after.
            if !(arrived && self.settled()) {
                self.sides.comes_later();
            }
        } else if comes.is_none() && !matches!(self.stage, Stage::Closed) {
            // The owner goes elsewhere: what was still to come stays away. One only goes on over `Closed`.
            self.sides.goes_alone();
        }
        self.drop_load();
        let carry = self.carry.take();
        self.quitting = false;
        self.ask = None;
        // What Glut still asked about, or what waited, goes with the owner, in the field: it was never sent.
        let mut asked = match self.asking.take() {
            Some(commands::Question::Secrets { words, .. }) => Some(words),
            // About a session by its name, whichever the window shows: it stands until it is answered.
            tree @ Some(commands::Question::Tree(_)) => {
                self.asking = tree;
                None
            }
            _ => None,
        };
        let id = self.own_id();
        let left = std::mem::replace(&mut self.stage, next);
        let mut unsent = Vec::new();
        self.sides_go_on(comes, id.clone());
        if let Some(id) = id.filter(|id| self.sides.apart() || self.out.is_for(id)) {
            self.hold_draft(&id, asked.take(), cx);
        }
        if let Stage::Talking(live) = left {
            self.names_along(live.parts.tools.documents(), cx);
            if self.stays(&live, cx) {
                let draft = self.draft.take();
                self.put_behind(live, carry, draft);
                self.end_rested(cx);
            } else {
                drop(carry);
                self.keep_in_mind(&live);
                let pictures;
                (unsent, pictures) = self.end(live, cx);
                self.take_in(pictures);
            }
        } else if let Some(tree) = made_for(left) {
            self.drop_tree(tree, cx);
        }
        // Wherever the owner goes now, no answer leads them back; [`Self::visit`] says so anew.
        self.visit = None;
        unsent.extend(asked);
        if !unsent.is_empty() {
            self.give_back(unsent.join("\n"), cx);
        }
    }

    /// Ends a session, the task that carried its reports gone: its turn called off and given its grace, the session
    /// kept, its parts ended, all on the runtime. What the owner wrote that no model got is theirs again.
    fn end(&mut self, mut live: Box<Live>, cx: &mut Context<Self>) -> (Vec<String>, Vec<Picture>) {
        let unsent = live.unsent();
        self.gone_from_sight(&live.kept.id);
        let runtime = self.runtime.clone();
        self.leave_shared_tree(&mut live);
        let leaves = self.team.helper_ends(live.seat.id);
        let (ended, waits) = tokio::sync::oneshot::channel();
        let ending = self.runtime.spawn_blocking(move || {
            let _ = ended.send(ends_with(live, leaves, &runtime));
        });
        self.ending.retain(|ending| !ending.is_finished());
        self.ending.push(ending);
        // Its last turn stands in the list once it is written.
        cx.spawn(async move |this, cx| {
            let Some(kept) = came(waits, cx).await else {
                return;
            };
            this.update(cx, |view, cx| {
                if let Err(reason) = kept {
                    panel::grave(text::clean(&reason), cx);
                }
                view.panel.update(cx, |panel, cx| panel.refresh(cx));
            })
            .ok();
        })
        .detach();
        unsent
    }

    /// Whether an agent works in the window.
    fn busy(&self) -> bool {
        matches!(&self.stage, Stage::Talking(live) if live.busy())
    }

    /// Whether something runs in the window's session: an agent, a subagent beside its turns, or a command of the
    /// owner's own.
    fn occupied(&self) -> bool {
        self.busy()
            || matches!(&self.stage, Stage::Talking(live)
                if live.runs_own() || live.subagents() > 0)
    }

    /// The kept session the window shows, running or not.
    fn shown_session(&self) -> Option<&store::Session> {
        match &self.stage {
            Stage::Talking(live) => Some(&live.kept),
            Stage::Reading(reading) => Some(&reading.kept),
            Stage::Starting(wanted)
            | Stage::Trusting { wanted, .. }
            | Stage::Lacking { wanted, .. } => wanted.kept.as_deref(),
            Stage::Empty { .. } | Stage::Failed { .. } | Stage::Closed => None,
        }
    }

    /// What the owner did in the sessions' panel.
    fn asked_by_panel(&mut self, asked: Asked, window: &mut Window, cx: &mut Context<Self>) {
        let shown = |view: &Self, id: &str| view.shown_session().is_some_and(|kept| kept.id == id);
        match asked {
            Asked::Open { id, find, .. } if shown(self, &id) => {
                self.panel_done(cx);
                self.drop_load();
                self.turn_to(PageKind::Conversation, cx);
                self.to_find = find.map(|words| (id, words));
            }
            Asked::Open { id, project, find } => {
                self.panel_done(cx);
                self.go(Next::Session { id, project, find }, cx)
            }
            Asked::NewIn(project) if self.project.as_ref() == Some(&project) => {
                self.new_session(cx)
            }
            // Folded, its name bears the sign of a session of it: a click on it goes there.
            Asked::Project(project) if self.go_to_wanting(Some(&project), cx) => {}
            Asked::NewIn(project) | Asked::Project(project) => self.go(Next::Project(project), cx),
            Asked::There { id, project, way } => self.open_there(id, project, way, cx),
            Asked::NewTree(project) => self.new_in_tree(Some(project), String::new(), None, cx),
            Asked::NewHere(folder) => self.new_here(folder, cx),
            Asked::Tree(id, takes) => self.ask_tree(&id, takes, cx),
            Asked::NewProject => self.pick_folder(cx),
            Asked::Stop(id) => self.stop_of(&id, cx),
            Asked::Close(id) => {
                if !self.behind_dialog(cx) {
                    self.close_or_ask(&id, true, cx);
                }
            }
            Asked::Rename(id) => {
                if !self.quitting && self.asking.is_none() && self.supplying.is_none() {
                    self.panel
                        .update(cx, |panel, cx| panel.rename(id, window, cx));
                }
            }
            Asked::Delete(ids) => self.delete(ids, cx),
        }
    }

    /// Whether a dialog, or a picture shown large, stands over the page: no shortcut acts behind it.
    fn behind_dialog(&self, cx: &App) -> bool {
        self.behind_picture() || self.has_dialog(cx)
    }

    /// Whether a picture stands over the page, to be looked at or drawn on.
    fn behind_picture(&self) -> bool {
        self.gallery.is_open() || self.marking.is_open()
    }

    fn has_dialog(&self, cx: &App) -> bool {
        self.quitting
            || self.asking.is_some()
            || self.supplying.is_some()
            || self.panel.read(cx).has_dialog()
    }

    /// ⇧⌘⌫: the session in the window deleted, where it is kept.
    pub(crate) fn delete_shown(&mut self, cx: &mut Context<Self>) {
        // Nor a session the trust card still asks about.
        if self.behind_dialog(cx) || matches!(self.stage, Stage::Trusting { .. }) {
            return;
        }
        if let Some(kept) = self.shown_session().filter(|kept| !kept.title.is_empty()) {
            let id = kept.id.clone();
            self.delete(vec![id], cx);
        }
    }

    /// A new session of the project — the one in the window, where nothing was said in it yet.
    pub(crate) fn new_session(&mut self, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) {
            return;
        }
        self.drop_load();
        match &self.stage {
            Stage::Talking(live)
                if live.kept.title.is_empty()
                    && Some(&live.folder) == self.project.as_ref()
                    // A session keeps the plugins it began with: after a change only a new one has the owner's.
                    && live.parts.plugins == glut::plugins::stand(&self.home) =>
            {
                self.turn_to(PageKind::Conversation, cx);
            }
            Stage::Talking(_) | Stage::Reading(_) | Stage::Failed { .. } => {
                self.go(Next::New, cx);
            }
            Stage::Starting(wanted) | Stage::Lacking { wanted, .. } if wanted.kept.is_some() => {
                self.go(Next::New, cx);
            }
            Stage::Lacking { .. } => self.turn_to(PageKind::Conversation, cx),
            Stage::Starting(_) | Stage::Empty { .. } | Stage::Trusting { .. } | Stage::Closed => {}
        }
    }

    /// Whether the app may quit now: else the owner is asked first, for an agent works, or something they wrote was
    /// never sent. Asking to quit once more is no answer, nor is what was meant for a question this one takes the place
    /// of.
    pub(crate) fn may_quit(&mut self, cx: &mut Context<Self>) -> bool {
        let work = self.at_work(cx);
        let goes = work.busy > 0
            || work.beside.is_some()
            || work.own
            || work.job
            || work.looping
            || work.copies
            || work.arena;
        if !goes && !self.unsent(cx) {
            return true;
        }
        self.quitting = true;
        self.dialog.restart();
        self.dialog_tabbed = false;
        cx.notify();
        false
    }

    /// `/quit`, ⌘Q, ⌘W: out of the app, asked first where something would go with it.
    pub(crate) fn quit(&mut self, cx: &mut Context<Self>) {
        if self.may_quit(cx) {
            cx.quit();
        }
    }

    /// Whether something the owner wrote was not sent yet: it waits, a question holds it, or it stands in the field.
    fn unsent(&self, cx: &App) -> bool {
        let waits = matches!(&self.stage, Stage::Talking(live)
            if !live.waiting.is_empty() || !live.interjected().is_empty());
        waits
            || self.at_work(cx).unread
            || matches!(self.asking, Some(commands::Question::Secrets { .. }))
            || !self.pictures.is_empty()
            || !self.being_read.is_empty()
            || self.marking.is_open()
            || !self.input.read(cx).value().trim().is_empty()
            || self.sides.holds_words()
            || self.out.holds_words()
            || self.changes.holds_words(cx)
            || self.overview.holds_words(cx)
            || self.plans.holds_words(cx)
            || self.arenas.holds_words(cx)
    }

    /// The owner's answer to whether Glut may quit.
    fn quit_answer(&mut self, quits: bool, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.quitting) {
            return;
        }
        if quits {
            cx.quit();
        }
        self.pressed = None;
        cx.notify();
    }

    /// Goes to `next`; an agent at work here goes on behind the window.
    fn go(&mut self, next: Next, cx: &mut Context<Self>) {
        self.sides.goes_alone();
        self.go_to_next(next, cx);
    }

    fn go_to_next(&mut self, next: Next, cx: &mut Context<Self>) {
        match next {
            Next::Session { id, project, find } => {
                self.to_find = find.map(|words| (id.clone(), words));
                if !self.bring(&id, cx) {
                    self.load(id, Some(project), None, cx);
                }
            }
            Next::New => self.open_new(None, cx),
            Next::Project(project) => self.open_folder(project, cx),
        }
    }

    /// A new session in the project's main folder, playing `role`.
    fn open_new(&mut self, role: Option<String>, cx: &mut Context<Self>) {
        match self.project.clone() {
            Some(project) if project.is_dir() => {
                let wanted = Wanted::new(project);
                self.open(Wanted { role, ..wanted }, cx);
            }
            // Gone: nowhere to start one; the panel lists the projects.
            Some(_) => self.close_project(None, cx),
            None => {}
        }
    }

    /// Reads the kept session `id` off the window's thread, and opens it — `on` where it could only be read until now
    /// and the owner goes on with it: in the project's main folder, its own being gone, or with a copy of it, as
    /// another has it open. It is read anew for that: the other may have written on meanwhile. `of` is the project it
    /// belongs to, which the window opens with it.
    fn load(
        &mut self,
        id: String,
        of: Option<PathBuf>,
        on: Option<ReadOnly>,
        cx: &mut Context<Self>,
    ) {
        self.loads += 1;
        self.loading = Some(id.clone());
        let load = self.loads;
        let home = self.home.clone();
        let project = of.clone().or_else(|| self.project.clone());
        let background = cx.background_executor().clone();
        let read = cx.background_spawn(async move {
            if let Some(ReadOnly::Elsewhere(_)) = on {
                let kept = store::Session::load(&home, &id)?.copy_in_budget();
                let held = Held::take(&home, &kept.id, By::Window).ok().flatten();
                return Ok((Wanted::kept(in_folder(kept, project), held), None));
            }
            let until = Instant::now() + ENDING_WAIT;
            let held = loop {
                match Held::take(&home, &id, By::Window) {
                    // Left a moment ago, its turn may still be ending here: its last words are waited for.
                    Err(taken) if taken.is_ours() && Instant::now() < until => {
                        background.timer(ENDING_LOOK).await;
                    }
                    held => break held,
                }
            };
            let mut kept = store::Session::load(&home, &id)?;
            let (held, taken) = match held {
                Ok(held) => (held, None),
                Err(taken) => (None, Some(taken)),
            };
            if on.is_some() && taken.is_none() {
                kept = in_folder(kept, project);
            }
            Ok((Wanted::kept(kept, held), taken))
        });
        cx.spawn(async move |this, cx| {
            let read: Result<_, String> = read.await;
            this.update(cx, |view, cx| {
                // Overtaken by another choice, or the owner wrote on meanwhile.
                if view.loads != load {
                    return;
                }
                view.loading = None;
                match read {
                    Ok((wanted, taken)) => {
                        // Another project's: the panel unfolds it with it, also where it can only be read.
                        if let Some(of) = of.filter(|of| view.project.as_ref() != Some(of)) {
                            view.project = Some(of.clone());
                            view.panel.update(cx, |panel, cx| panel.of(Some(of), cx));
                        }
                        view.open_kept(wanted, taken, cx);
                    }
                    Err(reason) => {
                        view.sides.goes_on();
                        let reason = text::clean(&reason);
                        panel::grave(fill(t().session_not_opened, &[("reason", &reason)]), cx);
                        view.panel.update(cx, |panel, cx| panel.refresh(cx));
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// A kept session still being read is not opened any more: the owner chose otherwise.
    fn drop_load(&mut self) {
        self.sides.goes_on();
        self.loads += 1;
        self.loading = None;
    }

    /// Opens a kept session — to be read alone, where its folder is gone or another has it open.
    fn open_kept(&mut self, wanted: Wanted, taken: Option<Taken>, cx: &mut Context<Self>) {
        // A project whose folder is gone has nowhere to go on: not in a worktree of it, nor with a copy.
        let project = wanted.kept.as_ref().and_then(|kept| kept.project.as_ref());
        let project_gone = !project
            .or(self.project.as_ref())
            .is_some_and(|project| project.is_dir());
        let why = match taken {
            _ if project_gone => ReadOnly::ProjectGone,
            Some(Taken(holder)) => ReadOnly::Elsewhere(holder.map(|holder| holder.by)),
            None if !wanted.folder.is_dir() => ReadOnly::Gone,
            None => return self.open(wanted, cx),
        };
        let Some(kept) = wanted.kept else { return };
        let reading = Reading {
            kept: *kept,
            talk: wanted.talk,
            why,
        };
        self.leave(Stage::Reading(Box::new(reading)), cx);
        self.shows_talk();
        cx.notify();
    }

    /// Goes on with the session that could only be read.
    fn read_on(&mut self, cx: &mut Context<Self>) {
        if let Stage::Reading(reading) = &self.stage {
            let (id, why) = (reading.kept.id.clone(), reading.why);
            self.load(id, None, Some(why), cx);
        }
    }

    /// Folds the sessions' panel away, or opens it.
    pub(crate) fn toggle_panel(&mut self, cx: &mut Context<Self>) {
        let folded = self.panel_folded(cx);
        self.fold_panel(!folded, cx);
    }

    fn panel_folded(&self, cx: &App) -> bool {
        if self.narrow {
            !self.panel_called
        } else {
            look::now(cx).panel_folded
        }
    }

    /// Folds the panel as the owner asks. In a narrow window, where it folds by itself, that holds only while the
    /// window stays narrow.
    fn fold_panel(&mut self, folded: bool, cx: &mut Context<Self>) {
        if self.narrow {
            self.panel_called = !folded;
        } else {
            look::set_panel_folded(folded, cx);
        }
        cx.notify();
    }

    /// The owner took a session from the panel: in a narrow window, whose page it stands over, it folds again.
    pub(super) fn panel_done(&mut self, cx: &mut Context<Self>) {
        if self.narrow {
            self.fold_panel(true, cx);
        }
    }

    /// Back to no project open, from a card.
    pub(crate) fn back_to_projects(&mut self, cx: &mut Context<Self>) {
        self.sides.goes_alone();
        self.close_project(None, cx);
    }

    /// To no project open — the panel lists them —, saying why where a folder was refused.
    fn close_project(&mut self, refused: Option<String>, cx: &mut Context<Self>) {
        self.leave(Stage::Empty { refused }, cx);
        self.project = None;
        self.page = PageKind::Conversation;
        self.panel.update(cx, |panel, cx| panel.of(None, cx));
        cx.notify();
    }

    /// The window goes: its place is kept first, for a turn may take its time to end.
    fn close(&mut self) {
        if let Some(place) = self.place.take()
            && let Err(reason) = place.save(&self.home)
        {
            eprintln!("glut-gui: {reason}");
        }
        self.keep_sides();
        self.keep_shared_trees();
        self.drop_arena();
        // Those behind it end beside each other, each within its own grace, as the ones left a moment ago do.
        for live in self.behind.drain(..).map(|one| one.live) {
            let runtime = self.runtime.clone();
            let leaves = self.team.helper_ends(live.seat.id);
            self.ending.push(self.runtime.spawn_blocking(move || {
                if let Err(reason) = ends_with(live, leaves, &runtime) {
                    eprintln!("glut-gui: {reason}");
                }
            }));
        }
        self.end_session();
        for ending in self.ending.drain(..) {
            let _ = self.runtime.block_on(ending);
        }
    }

    /// The app quits: the session ends here and now, its turn given its grace to end and the session kept.
    fn end_session(&mut self) {
        self.started += 1;
        self.carry = None;
        let left = std::mem::replace(&mut self.stage, Stage::Closed);
        if let Stage::Talking(live) = left {
            let leaves = self.team.helper_ends(live.seat.id);
            if let Err(reason) = ends_with(live, leaves, &self.runtime) {
                eprintln!("glut-gui: {reason}");
            }
        } else if let Some(tree) = made_for(left)
            && let Err(reason) = worktree::remove_unused(&tree)
        {
            eprintln!("glut-gui: {reason}");
        }
    }

    /// One report of the session, taken into its state; what waits goes on where it ended well.
    fn report(&mut self, report: Report, cx: &mut Context<Self>) {
        let Stage::Talking(live) = &mut self.stage else {
            return;
        };
        let id = live.kept.id.clone();
        let (asked, ran) = (live.asked, live.talk.running());
        // A turn's end, that is: Glut's own work ends in a moment, with nobody away for it.
        let work = live.work;
        let ends_a_step = matches!(report, Report::Event(Event::ToolResult { .. }));
        // What was paid beside a turn is kept at once: none may follow.
        let paid = matches!(
            report,
            Report::Warmed(_) | Report::Rested(..) | Report::Suggested(..)
        );
        let stayed = match &report {
            Report::Restored(Err(reason)) => {
                let reason = text::clean(reason);
                Some(tr!(files_not_restored, reason = reason).to_string())
            }
            _ => None,
        };
        let after = live.take(report);
        let mut asked = asked;
        if let Some(stayed) = stayed.filter(|_| self.page == PageKind::Changes) {
            self.changes.said = Some((stayed, true));
        }
        if live.asked > asked {
            asked = live.asked;
            self.ask_came(cx);
        }
        let mut refused = None;
        let (well, choose) = match after {
            After::Nothing => {
                if ends_a_step {
                    self.read_changes(cx);
                }
                if paid {
                    self.watch_cache(cx);
                    self.save(cx);
                }
                return cx.notify();
            }
            After::Goes => return self.let_go(cx),
            After::Beside { .. } => return self.subagent_ended(&id, cx),
            After::Ended { well } => (well, None),
            After::Refused(words, pictures) => {
                refused = Some((words, pictures));
                (false, None)
            }
            After::Choose(provider) => (false, Some(provider)),
        };
        if let Stage::Talking(live) = &mut self.stage {
            match choose {
                Some(_) => live.hold_for_pick(),
                None => live.frees(work, well),
            }
        }
        self.hear_of_month(cx);
        self.watch_cache(cx);
        self.save(cx);
        self.read_changes(cx);
        let picks = choose.is_some();
        if let Some(provider) = choose {
            self.choose_model(provider, cx);
        }
        if let Some((words, pictures)) = refused {
            self.take_in(pictures);
            self.give_back(words, cx);
        }
        if work == Some(Work::Switching) && !well {
            // A key that could not be renewed is not asked for again before the next message.
            self.switch_late(cx);
        } else if !picks {
            self.catch_up(cx);
        }
        // What another agent wrote meanwhile goes before what the owner has waiting, as in the terminal.
        let runtime = self.runtime.clone();
        if let Stage::Talking(live) = &mut self.stage {
            let worked = live.busy();
            live.heeds_mail(work.is_none().then_some(well), &runtime);
            if live.asked > asked {
                self.ask_came(cx);
            } else if live.busy() && !worked {
                self.drop_load();
                self.run_clock(cx);
            }
        }
        if well {
            self.go_on(cx);
        }
        if let Stage::Talking(live) = &mut self.stage {
            live.keep_warm(&runtime);
            if well && work.is_none() {
                live.suggest_reply(&runtime);
            }
        }
        if work.is_none()
            && let Stage::Talking(live) = &self.stage
            && !live.still_works()
        {
            self.tell_end(live, END_NOTIFICATION, well, ran.unwrap_or_default(), cx);
        }
        cx.notify();
    }

    /// The system says that a turn of `live` ended, where it ran a while and the owner looks elsewhere.
    fn tell_end(
        &self,
        live: &Live,
        tag: impl Into<SharedString>,
        well: bool,
        ran: std::time::Duration,
        cx: &mut Context<Self>,
    ) {
        // A loop's rounds are told of where the owner asked for it; its end is.
        let quiet = live
            .looping
            .as_ref()
            .is_some_and(|looping| !looping.asked.notify);
        if !quiet && self.tells_end(live, ran) {
            let time = text::elapsed(ran);
            let said = if well {
                tr!(notify_done, time = time).to_string()
            } else {
                tr!(notify_ended, time = time).to_string()
            };
            self.notify_system(tag, GLUT, &live.folder, &said, cx);
        }
    }

    /// Whether the owner wants to be told that something of `live` ended that `ran` so long.
    fn tells_end(&self, live: &Live, ran: std::time::Duration) -> bool {
        self.told(live).tells_end(ran)
    }

    /// Of what the owner wants to be told (`/notify`).
    fn told(&self, live: &Live) -> Choice {
        let prefs = Prefs::load(&self.home);
        Choice::of(prefs.notify, prefs.notify_after, live.parts.notify)
    }

    /// Has the system say `what` of the project `folder`, while the window is behind others.
    fn notify_system(
        &self,
        tag: impl Into<SharedString>,
        title: &'static str,
        folder: &Path,
        what: &str,
        cx: &mut Context<Self>,
    ) {
        if self.active {
            return;
        }
        let project = project_name(folder).replace('\n', " ");
        cx.show_system_notification(SystemNotification {
            tag: tag.into(),
            title: title.into(),
            body: format!("{project} · {what}").into(),
            actions: Vec::new(),
        });
    }

    /// The pill's cache dot goes cold when the provider's cache lapses, with nothing else to draw it again.
    fn watch_cache(&mut self, cx: &mut Context<Self>) {
        let Stage::Talking(live) = &self.stage else {
            return;
        };
        if let Some(until) = live.warm_until {
            // A hair past the lapse, so the pill finds it cold when it draws.
            let lapse = until.saturating_duration_since(Instant::now()) + LAPSE_MARGIN;
            self.lapse = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(lapse).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            }));
        }
    }

    /// Keeps the session as it stands, off the window's thread. One nothing was sent in yet is none to keep.
    fn save(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.live().map(|live| live.kept.id.clone()) {
            self.save_of(&id, cx);
        }
    }

    /// Keeps the running session `id`, in the window or behind it.
    fn save_of(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        let Some(live) = self.live_of(&id) else {
            return;
        };
        if live.kept.title.is_empty() {
            return;
        }
        let save = live.keep();
        let saving = cx.background_spawn(async move { save.write() });
        cx.spawn(async move |this, cx| {
            let saved = saving.await;
            this.update(cx, |view, cx| {
                if let Err(reason) = saved
                    && let Some(live) = view.live_of(&id)
                {
                    live.talk.note(text::clean(&reason));
                    cx.notify();
                }
                view.panel.update(cx, |panel, cx| panel.refresh(cx));
            })
            .ok();
        })
        .detach();
    }

    /// The stop key: the turn under way is called off.
    fn stop(&mut self, cx: &mut Context<Self>) {
        if self.live().is_some_and(|live| live.is_looked_at()) {
            // What Glut looks at is the goal's: that stands still, until the owner lets it go on.
            let _ = self.goal_command("pause", cx);
            return;
        }
        if let Stage::Talking(live) = &self.stage
            && let Some(cancel) = &live.cancel
        {
            cancel.cancel();
        }
    }

    /// The pill's mode: plan → ask → build → auto → plan, from the next call on — said as the terminal says it.
    fn cycle_mode(&mut self, cx: &mut Context<Self>) {
        let Stage::Talking(live) = &mut self.stage else {
            return;
        };
        if live.parts.mode_locked {
            live.talk.note(tr!(mode_locked));
            return cx.notify();
        }
        let Some(gate) = live.parts.tools.gate() else {
            return;
        };
        let next = session::next_mode(gate.mode());
        gate.set_mode(next);
        // Another mode offers other tools: the cache's head is not the next turn's.
        live.forget_warm();
        let mut what = match next {
            Mode::Plan => tr!(mode_plan).to_owned(),
            Mode::Default => tr!(mode_ask).to_owned(),
            Mode::AcceptEdits => tr!(mode_build).to_owned(),
            // Auto leans on the sandbox; where there is none, the owner hears it before Glut does anything.
            Mode::Auto if session::sandboxed(&live.parts) => tr!(mode_auto).to_owned(),
            Mode::Auto => tr!(mode_auto_unsandboxed).to_owned(),
            Mode::DontAsk => tr!(mode_dont_ask).to_owned(),
        };
        if live.cancel.is_some() {
            what.push_str(&format!(" ({})", tr!(mode_next_message)));
        }
        live.talk.note(what);
        cx.notify();
    }

    /// The system's dialog for a new project's folder (P6): chosen, the window goes there.
    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        files::open(
            &Pick::folder().prompt(t().open_folder_prompt),
            cx,
            move |answer, cx| match answer {
                Ok(paths) => {
                    if let Some(folder) = paths.into_iter().flatten().next() {
                        let next = Next::Project(where_it_lies(folder));
                        this.update(cx, |view, cx| view.go(next, cx)).ok();
                    }
                }
                Err(err) => panel::grave(text::clean(&err.to_string()), cx),
            },
        );
    }

    /// The window's shell, its keys heard by a card first.
    fn keyed(&self, shell: Shell, cx: &mut Context<Self>) -> AnyElement {
        div()
            .size_full()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::on_key))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if view.escape_left(key, cx)
                    || view.escape_closes_file(key, cx)
                    || view.stop_left(key, window, cx)
                    // Held down since it answered a question, it is no letter of the message's.
                    || !event.is_held && view.types_left(key, window, cx)
                {
                    cx.stop_propagation();
                }
            }))
            .capture_key_up(cx.listener(|view, event: &KeyUpEvent, _, _| {
                match event.keystroke.key.as_str() {
                    "enter" => view.enter.let_go(),
                    // Ctrl+[ is Escape too where the owner writes the vi way.
                    "escape" | "[" => view.escape.let_go(),
                    _ => {}
                }
            }))
            .child(shell)
            .child(self.light_box(cx))
            .children(self.marking_room(cx))
            .children(SessionsPanel::dialog(&self.panel, cx))
            .children(
                self.quit_dialog(cx)
                    .or_else(|| self.question_dialog(cx))
                    .or_else(|| self.supply_dialog(cx)),
            )
            .into_any_element()
    }

    /// Goes to `page` by a key or the menu.
    pub(crate) fn go_page(&mut self, page: PageKind, cx: &mut Context<Self>) {
        // A key being typed into a dialog must not go on in the page's field.
        if self.behind_dialog(cx) {
            return;
        }
        self.turn_to(page, cx);
    }

    /// ⌘/: every key on a page of the settings, and back from there to where the owner was.
    pub(crate) fn show_keys(&mut self, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) {
            return;
        }
        let stood = self.settings.update(cx, SettingsPage::show_keys);
        if stood && self.page == PageKind::Settings {
            return self.turn_to(self.before_keys, cx);
        }
        self.before_keys = match self.page {
            // From another section: there is no way back to it.
            PageKind::Settings => PageKind::Conversation,
            page => page,
        };
        self.turn_to(PageKind::Settings, cx);
    }

    /// ⌘O: another project, picked in the system's own dialog.
    pub(crate) fn open_project(&mut self, cx: &mut Context<Self>) {
        if !self.behind_dialog(cx) {
            self.pick_folder(cx);
        }
    }

    /// Sizes what is read a step, or as the interface again (⌘+, ⌘−, ⌘0). Not behind a picture shown large: nobody
    /// would see what they did.
    pub(crate) fn size_text(&mut self, larger: Option<bool>, cx: &mut Context<Self>) {
        if self.behind_picture() {
            return;
        }
        self.in_window(cx, move |view, window, cx| {
            if let Err(reason) = look::size_reading(larger, window, cx) {
                view.say(text::clean(&reason), text::Tone::Fault);
            }
            // A question's keys stand elsewhere now: it stands anew.
            view.pressed = None;
            if let Stage::Talking(live) = &mut view.stage {
                live.asks.restart();
            }
            cx.notify();
        });
    }

    /// Shows another page. A question's card stands on the conversation's page alone: back there, it stands anew.
    fn turn_to(&mut self, page: PageKind, cx: &mut Context<Self>) {
        if page == PageKind::Conversation {
            self.overview_gives_way(cx);
            // From another page too: called there, it stands no longer before the conversation.
            self.overview.called = false;
        }
        if self.page != page {
            if self.page == PageKind::Changes {
                self.changes.left();
            }
            if page == PageKind::Changes {
                self.changes.comes_back();
            }
            self.page = page;
            self.pressed = None;
            if let Stage::Talking(live) = &mut self.stage {
                live.asks.restart();
            }
            self.read_changes(cx);
            match page {
                PageKind::Conversation => {
                    self.in_window(cx, |view, window, cx| {
                        view.input.focus_handle(cx).focus(window, cx);
                    });
                    self.look_again(cx);
                }
                PageKind::Settings => {
                    self.list_providers(cx);
                    self.list_servers(cx);
                    self.list_plugins(cx);
                    self.tell_itself(cx);
                    if self.settings.read(cx).storage_in_sight() {
                        self.count_storage(cx);
                    }
                }
                PageKind::Plans => self.watch_plans(cx),
                PageKind::Arena => self.stand_arena(cx),
                PageKind::Changes => {}
            }
        }
        cx.notify();
    }

    /// The keys go with the owner: the fields of the conversation's page are not on the others, where ⇥ would go
    /// nowhere from them and a key let go would not be heard.
    fn keep_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Nor is the message's field there while no session is: once one is, the owner writes on in it.
        let written_in = self.input.focus_handle(cx).is_focused(window);
        let talks = matches!(self.stage, Stage::Talking(_));
        if self.page == PageKind::Conversation && !talks && written_in {
            self.wrote = true;
            let window_keys = self.focus.clone();
            window.defer(cx, move |window, cx| window_keys.focus(window, cx));
        } else if talks && std::mem::take(&mut self.wrote) && self.focus.is_focused(window) {
            let field = self.input.focus_handle(cx);
            window.defer(cx, move |window, cx| field.focus(window, cx));
        }
        let writing = self.changes.writing_here();
        let noted = self.changes.note_keys.as_ref().is_some_and(|keys| {
            keys.is_focused(window)
                && writing.is_none_or(|note| note.field.focus_handle(cx) != *keys)
        });
        let left = self.page != PageKind::Conversation
            && (noted
                || self.input.focus_handle(cx).is_focused(window)
                || self.finds(window, cx)
                || self.panel.read(cx).searches(window, cx));
        if left {
            let window_keys = self.focus.clone();
            // Once this frame is drawn: whoever sent the message still has the keys on their way.
            window.defer(cx, move |window, cx| window_keys.focus(window, cx));
        }
        // What had them may go with this frame — a key pressed that is there no more, the conversation read block by
        // block —: from the window they go on to the message, or to the card that waits. Nobody would hear the next.
        cx.defer_in(window, |view, window, cx| {
            let talks = matches!(view.stage, Stage::Talking(_));
            let here = talks && view.page == PageKind::Conversation && !view.behind_dialog(cx);
            if here && window.focused(cx).is_none() {
                view.focus.focus(window, cx);
                cx.notify();
            }
        });
    }

    /// What the pill shows now; `None` without a session.
    fn pill(&mut self, cx: &App) -> Option<Pill> {
        let behind = self.rest(cx);
        let Stage::Talking(live) = &self.stage else {
            return None;
        };
        let mode = live
            .parts
            .tools
            .gate()
            .map_or(Mode::Default, |gate| gate.mode());
        let config = &live.parts.config;
        let window = live.engine.window.map(|(tokens, _)| tokens);
        // Where the run compacts itself, as the terminal's meter reckons it: the context warms towards it.
        let compacts_at = window
            .filter(|_| config.compaction.auto)
            .map(|window| glut::compact_from(window, config.max_output_tokens));
        // A subscription's use is the plan's (PV4): its name where money would stand.
        let plan = live.engine.plan;
        let spend = Spend::of(
            live.kept.cost,
            plan.map(|plan| tr!(plan_footer, name = plan.name)),
            live.limit_shown(),
            matches!(live.kept.budget, Some(Budget::Usd(_))),
        );
        let branch = self.branch.name(&live.folder).map(text::clean);
        Some(Pill {
            mode,
            role: live.seat.role.as_deref().map(text::clean),
            keychain_open: live.parts.tools.keychain().is_open(),
            provider: text::clean(&live.engine.provider),
            model: text::clean(pill::model_shown(live.engine.model_name())),
            effort: live.engine.endpoint.effort.map(|effort| effort.to_string()),
            context: pill::context(live.context_used, window),
            share: pill::share(live.context_used, window),
            near: meter::near(live.context_used, window, compacts_at),
            warm: live
                .cache_seen
                .then(|| live.warm_until.is_some_and(|until| until > Instant::now())),
            // While a turn works its speed is still being measured.
            rate: if live.busy() {
                None
            } else {
                live.meter.last_rate().map(pill::rate)
            },
            spend,
            branch,
            editor: live.editor.name(),
            behind,
            vim: self.vim.as_ref().map(vim::Vim::mode),
        })
    }

    /// Measures the page, so the pill fits it: an empty element as wide as the page.
    fn measured_page(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        let drawn = (self.pill_fit, self.page_width);
        canvas(
            move |bounds, _, cx| {
                let width = f32::from(bounds.size.width);
                let fit = Fit::of(width / text_scale(cx));
                if (fit, width) != drawn {
                    // After this frame: a change told while it is drawn would be lost.
                    cx.defer(move |cx| {
                        view.update(cx, |view, cx| {
                            view.pill_fit = fit;
                            view.page_width = width;
                            view.settings.update(cx, |page, cx| page.fit(width, cx));
                            cx.notify();
                        })
                        .ok();
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .w_full()
        .h_0()
    }

    /// The window's title: the project's name while a session runs.
    fn wanted_title(&self) -> String {
        match &self.stage {
            Stage::Empty { .. } | Stage::Closed => GLUT.to_owned(),
            _ => self.project.as_ref().map_or_else(
                || GLUT.to_owned(),
                |project| fill(t().window_title, &[("project", &project_name(project))]),
            ),
        }
    }

    fn rail(&self, cx: &mut Context<Self>) -> Rail {
        let this = cx.entity().downgrade();
        let texts = t();
        let page = |kind: PageKind| {
            let this = this.clone();
            let (icon, label) = match kind {
                PageKind::Conversation => (IconName::MessageSquare, texts.page_conversation),
                PageKind::Changes => (IconName::FileDiff, texts.page_changes),
                PageKind::Plans => (IconName::CalendarClock, texts.page_plans),
                PageKind::Arena => (IconName::Swords, texts.page_arena),
                PageKind::Settings => (IconName::Settings, texts.page_settings),
            };
            Page::new(
                icon,
                label,
                Rc::new(move |_, cx: &mut App| {
                    this.update(cx, |view, cx| view.turn_to(kind, cx)).ok();
                }),
            )
            .tip_keys(label, menus::keys(kind))
        };
        let pages = WORK.map(&page);
        let settings = page(PageKind::Settings);
        // The page apart counts after the work's.
        let chosen = WORK
            .iter()
            .position(|kind| *kind == self.page)
            .unwrap_or(WORK.len());
        Rail::new()
            .pages(pages)
            .apart(settings)
            .chosen(chosen)
            .folded(Some(look::now(cx).rail_folded))
            .on_fold(|folded, _, cx| look::set_rail_folded(folded, cx))
    }

    fn conversation(&self, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let live = match &self.stage {
            Stage::Talking(live) => live,
            Stage::Starting(Wanted {
                kept: Some(_),
                talk,
                ..
            }) => {
                let foot = div()
                    .text_color(Palette::of(cx).quiet)
                    .child(texts.starting)
                    .into_any_element();
                return talk_page(self.history(talk, false, cx), [], foot, cx);
            }
            Stage::Reading(reading) => {
                let log = self.history(&reading.talk, false, cx);
                return talk_page(log, [], Self::read_only(reading.why, cx), cx);
            }
            Stage::Starting(_) => return blank::waits("starting", texts.starting, cx),
            Stage::Trusting {
                wanted, offered, ..
            } => {
                return centred_card(self.trust_card(&wanted.folder, offered, cx), cx);
            }
            Stage::Lacking { lacking, .. } => return self.lacking_page(lacking, cx),
            Stage::Failed { reason, wanted } => {
                return self.failed_page(reason, wanted.is_some(), cx);
            }
            Stage::Empty { refused } => return empty_page(refused.as_deref()),
            Stage::Closed => return div().into_any_element(),
        };
        let busy = live.busy();
        let log = self.history(&live.talk, busy, cx);
        let this = cx.entity().downgrade();
        let card = live
            .asks
            .first()
            .map(|open| self.question_card(open, this.clone(), cx));
        let [stop, joins, queues, asks_for, picks] = std::array::from_fn(|_| this.clone());
        let (found_for, suggestions) = self.suggestions(cx);
        let mut input = ChatInput::new(
            "message",
            if self.rests {
                &self.resting
            } else {
                &self.input
            },
            texts.message,
            texts.send,
            texts.stop,
        )
        .busy(busy)
        .on_send(move |words, _, cx| {
            this.update(cx, |view, cx| view.send(words.to_string(), How::Now, cx))
                .ok();
        })
        .on_stop(move |_, cx| {
            stop.update(cx, |view, cx| view.stop(cx)).ok();
        })
        .on_interject(texts.interject, move |words, _, cx| {
            joins
                .update(cx, |view, cx| view.send(words.to_string(), How::Now, cx))
                .ok();
        })
        .on_queue(texts.queue, move |words, _, cx| {
            queues
                .update(cx, |view, cx| view.send(words.to_string(), How::After, cx))
                .ok();
        })
        .queued(texts.queued, self.waiting(live, cx))
        .suggest_for(['/', '@'], move |ask, _, cx| {
            asks_for.update(cx, |view, cx| view.asked_for(ask, cx)).ok();
        })
        .suggestions(texts.suggestions, found_for, suggestions)
        .on_attach(texts.attach, move |_, cx| {
            picks.update(cx, |view, cx| view.pick_files(cx)).ok();
        });
        // While a question stands they are named in the field's one line.
        if !self.rests {
            for picture in self.waiting_pictures(cx) {
                input = input.attachment(picture);
            }
        }
        if let Some(hint) = &self.hint {
            input = input.hint(hint.clone());
        }
        // After a stop or a failure what waits goes on only by the owner's word.
        let held = (!busy && !live.waiting.is_empty()).then(|| {
            let says = if (self.low || self.tight) && live.hold == Hold::Word {
                texts.queue_held_short
            } else if live.hold == Hold::Pick {
                texts.queue_held_pick
            } else if live.hold == Hold::Own {
                texts.queue_held_own
            } else {
                texts.queue_held
            };
            Notice::new("queue-held", NoticeTone::Info, says)
                .action(
                    texts.queue_go,
                    cx.listener(|view, _, _, cx| view.let_go(cx)),
                )
                .into_any_element()
        });
        let drawing = self.drawing(busy, cx.entity().downgrade(), cx);
        // An open question has the room first, and what waits for a word.
        let asks = card.is_some() || held.is_some();
        let own = self.own.map(|alone| drawing.own_hint(alone));
        let over = [
            drawing.live_line(&live.talk),
            drawing
                .tasks(&live.kept.todos, live.meter.stale_list(&live.kept.todos))
                .filter(|_| {
                    !((asks || live.open_aside().is_some()) && self.low || self.shows_tasks(cx))
                }),
            self.loop_over_field(live, cx)
                .filter(|_| !(asks && self.low)),
            self.goal_over(live, cx).filter(|_| !(asks && self.low)),
            self.team_over(live, self.low || asks && self.tight, cx)
                .filter(|_| !(asks && self.low)),
            self.subagents_over(live, cx)
                .filter(|_| !(asks && self.low)),
            held,
            self.stopped_over(live, cx),
            self.undo_over(live, cx).filter(|_| !(asks && self.low)),
            self.stood_over(live, cx),
            self.out_over(live, cx),
            self.aside_over(live, cx),
            self.visit_over(cx).filter(|_| !(asks && self.low)),
            card,
            own,
        ];
        let page = talk_page(log, over, input.into_any_element(), cx);
        self.takes_files(page, cx)
    }

    /// Folds or unfolds the row `id`: of the conversation, which then stays where it is, or one `apart` from it.
    pub(crate) fn turn_row(&mut self, id: SharedString, apart: bool, cx: &mut Context<Self>) {
        if !apart {
            self.history.place.hold();
        }
        if !self.turned.remove(&id) {
            self.turned.insert(id);
        }
        cx.notify();
    }

    fn drawing(&self, busy: bool, view: WeakEntity<Self>, cx: &App) -> Drawing<'_> {
        Drawing {
            texts: t(),
            palette: Palette::of(cx),
            mono: mono_of(cx),
            turned: &self.turned,
            in_use: match &self.stage {
                Stage::Talking(live) => self.in_use(live, cx),
                _ => Vec::new(),
            },
            view,
            session: self
                .shown_session()
                .map_or_else(String::new, |kept| kept.id.clone()),
            busy,
            // A subagent's own steps stand under its call.
            waiting: match &self.stage {
                Stage::Talking(live) => live
                    .asks
                    .first()
                    .and_then(Open::gate)
                    .filter(|gate| gate.request.from.is_none())
                    .map(|gate| gate.request.tool.as_str()),
                _ => None,
            },
            asking: matches!(&self.stage, Stage::Talking(live) if !live.asks.is_empty()),
            low: self.low,
            thinking: self.thinking,
            work: match &self.stage {
                Stage::Talking(live) => live.work,
                _ => None,
            },
            on_the_way: match &self.stage {
                Stage::Talking(live) => live.interjected(),
                _ => Vec::new(),
            },
            marks: match &self.stage {
                Stage::Talking(live) => &live.kept.marks,
                _ => &[],
            },
            found: self
                .finding
                .as_ref()
                .map(|finding| finding.marked(&self.history.place)),
            left: self.left.as_ref(),
            chosen: self.chosen_block(),
            named: match &self.stage {
                Stage::Talking(live) => Some(&live.named),
                _ => None,
            },
            model: match &self.stage {
                Stage::Talking(live) => live.talk.model.as_deref(),
                _ => None,
            },
        }
    }

    /// For a session that stands beside the window's own, or one of the arena's: nobody goes back in it, searches it
    /// or answers it from here.
    fn drawing_model<'a>(
        &'a self,
        live: &'a Live,
        view: WeakEntity<Self>,
        cx: &App,
    ) -> Drawing<'a> {
        Drawing {
            in_use: self.in_use(live, cx),
            session: live.kept.id.clone(),
            waiting: None,
            asking: false,
            work: live.work,
            on_the_way: Vec::new(),
            marks: &[],
            found: None,
            left: None,
            chosen: None,
            named: Some(&live.named),
            model: live.talk.model.as_deref(),
            ..self.drawing(live.busy(), view, cx)
        }
    }

    /// A conversation as the list `id` of these `keys` that follows its end, the owner standing at `place`; `entry`
    /// draws what is in sight of it, and what is new is announced as `says`.
    fn chat_log(
        &self,
        id: String,
        keys: Vec<ElementId>,
        says: Option<String>,
        place: &ChatPlace,
        entry: impl Fn(&Self, usize, WeakEntity<Self>, &App) -> Option<AnyElement> + 'static,
        cx: &Context<Self>,
    ) -> Div {
        let texts = t();
        let view = cx.entity().downgrade();
        let log = ChatHistory::new(
            SharedString::from(id),
            texts.history,
            texts.to_latest,
            keys,
            move |at, _, cx| {
                // Drawn as the list is laid out: the window's own state is free to read then.
                let shown = view.upgrade();
                let drawn = shown.and_then(|shown| entry(shown.read(cx), at, view.clone(), cx));
                // The scrollbar stands beside it.
                let entry = drawn.map(|entry| {
                    let room = div().w_full().pl(grown(READ_ACROSS)).pr(grown(BAR_ROOM));
                    room.child(entry)
                });
                entry.map_or_else(|| Empty.into_any_element(), IntoElement::into_any_element)
            },
        )
        .track(place)
        .reading_width(READ_ACROSS + READING_WIDTH + BAR_ROOM)
        .when_some(says, ChatHistory::announce);
        // It reaches out to the left by the room for the mark round a block, which it would cut off else.
        div().relative().size_full().child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .left(grown(-READ_ACROSS))
                .child(log),
        )
    }

    /// The conversation `talk`, following its end; only what is in sight of it is drawn.
    fn history(&self, talk: &Talk, busy: bool, cx: &mut Context<Self>) -> AnyElement {
        let outline = Outline::of(talk, self.thinking);
        let drawing = self.drawing(busy, cx.entity().downgrade(), cx);
        let unread = (0..drawing.on_the_way.len()).map(|at| ("way", at).into());
        let keys: Vec<ElementId> = outline.keys().chain(unread).collect();
        let says = self.says_block().or_else(|| drawing.says(talk));
        let id = self
            .shown_session()
            .map_or_else(String::new, |kept| kept.id.clone());
        let log = self.chat_log(
            format!("chat-{id}"),
            keys,
            says,
            &self.history.place,
            move |shown, at, view, cx| {
                let talk = talk_of(&shown.stage)?;
                let entry = shown.drawing(busy, view, cx).entry(talk, &outline, at);
                Some(shown.history.noted(at, entry).into_any_element())
            },
            cx,
        );
        let log = div()
            .relative()
            .size_full()
            .child(self.history.stands())
            .child(log);
        let log = match self.find_bar(cx).or_else(|| self.reader_bar(cx)) {
            Some(bar) => v_flex()
                .size_full()
                .gap(px(GAP))
                .child(bar)
                .child(div().flex_1().min_h_0().child(log))
                .into_any_element(),
            None => log.into_any_element(),
        };
        div()
            .relative()
            .size_full()
            .capture_any_mouse_down(cx.listener(|_, _, window, cx| {
                // The press itself gives them on, after this.
                cx.defer_in(window, |view, window, cx| {
                    view.talk_pressed = window.focused(cx).map(|focus| focus.downgrade());
                });
            }))
            .on_mouse_down_out(cx.listener(|view, _, _, _| view.talk_pressed = None))
            .child(self.measured_history(cx))
            .child(log)
            .children(
                self.start_card(cx)
                    .map(|card| div().absolute().inset_0().child(card)),
            )
            .into_any_element()
    }

    /// Measures the room of the conversation, for what stands over the field takes from it: an empty element as high.
    fn measured_history(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        let drawn = self.history_height;
        canvas(
            move |bounds, _, cx| {
                let height = f32::from(bounds.size.height);
                if height != drawn {
                    cx.defer(move |cx| {
                        view.update(cx, |view, cx| {
                            let waited = view.find_waits(cx);
                            view.history_height = height;
                            if view.find_waits(cx) != waited {
                                cx.notify();
                            }
                        })
                        .ok();
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .w_0()
        .h_full()
    }

    /// Why a session can only be read, and the key that goes on with it where it can, where its field would stand.
    fn read_only(why: ReadOnly, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let (says, key) = match why {
            ReadOnly::Gone => (texts.reading_gone.to_owned(), Some(texts.reading_gone_key)),
            ReadOnly::ProjectGone => (texts.reading_project_gone.to_owned(), None),
            ReadOnly::Elsewhere(by) => (
                fill(
                    texts.reading_elsewhere,
                    &[("where", &panel::open_in(by.unwrap_or(By::Window), texts))],
                ),
                Some(texts.reading_elsewhere_key),
            ),
        };
        let notice = Notice::new("read-only", NoticeTone::Info, says);
        match key {
            Some(key) => notice.action(key, cx.listener(|view, _, _, cx| view.read_on(cx))),
            None => notice,
        }
        .into_any_element()
    }

    /// The question whether Glut may quit, for agents work or something the owner wrote was never sent.
    fn quit_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.quitting {
            return None;
        }
        let texts = t();
        let view = cx.entity().downgrade();
        let work = self.at_work(cx);
        let mut about = Vec::new();
        match work.busy {
            0 => {}
            1 => about.push(texts.quit_busy.to_owned()),
            n => about.push(fill(texts.quit_busy_many, &[("n", &n.to_string())])),
        }
        if let Some(who) = &work.beside {
            about.push(fill(texts.ends_subagents, &[("who", who)]));
        }
        if work.own {
            about.push(texts.quit_own.to_owned());
        }
        if work.job {
            about.push(texts.quit_job.to_owned());
        }
        if work.looping {
            about.push(texts.quit_loop.to_owned());
        }
        if work.copies {
            about.push(texts.close_copy.to_owned());
        }
        if work.arena {
            about.push(texts.quit_arena.to_owned());
        }
        if self.unsent(cx) {
            about.push(texts.quit_unsent.to_owned());
        }
        Some(
            Dialog::new("quit", texts.quit_title)
                .body(about.join("\n\n"))
                .key(
                    Key::new("quit-no", texts.cancel)
                        .on_click(cx.listener(|view, _, _, cx| view.quit_answer(false, cx))),
                )
                .key(
                    Key::new("quit-yes", texts.quit_yes)
                        .primary()
                        .on_click(Self::on_yes(cx, |view, cx| view.quit_answer(true, cx))),
                )
                .open(true)
                .on_close(move |_, cx| {
                    view.update(cx, |view, cx| {
                        if view.dialog.settled() {
                            view.quit_answer(false, cx);
                        }
                    })
                    .ok();
                })
                .into_any_element(),
        )
    }

    /// Tells the panel which session the window shows and how it stands.
    fn tell_panel(&self, cx: &mut Context<Self>) {
        let runs = self.runs();
        let held = self.held_files();
        self.panel
            .update(cx, |panel, cx| panel.show(runs, held, cx));
    }

    /// The pictures over the field, and over those of the sessions beside it, with what is under a drawing.
    fn images_over_fields(&self) -> impl Iterator<Item = &glut::images::Image> {
        let over = self.pictures.iter().chain(self.sides.pictures());
        let coming = self.being_read.iter().chain(self.sides.coming());
        let under = coming.filter_map(|coming| Some(&coming.drawn.as_ref()?.under));
        over.flat_map(Picture::images).chain(under)
    }

    /// The files the window still needs, whatever session is deleted meanwhile: its pictures, and the documents its
    /// sessions were given.
    fn held_files(&self) -> Vec<PathBuf> {
        let over = self.images_over_fields();
        let shown = match &self.stage {
            Stage::Talking(live) => Some(live),
            _ => None,
        };
        let behind = self.behind.iter().map(|one| &one.live);
        let live: Vec<_> = shown.into_iter().chain(behind).collect();
        let given = live
            .iter()
            .flat_map(|live| live.parts.tools.documents().list());
        let given: Vec<PathBuf> = given.map(|given| given.path).collect();
        let images = live.into_iter().flat_map(|live| {
            let waits = live.waiting.iter().flat_map(|next| &next.pictures);
            let sent = live.sent().iter().chain(waits).flat_map(Picture::images);
            live.kept.images().chain(sent)
        });
        over.chain(images)
            .map(|image| image.path.clone())
            .chain(given)
            .chain(self.along.iter().map(|given| given.path.clone()))
            .collect()
    }

    /// Takes in how wide the window is: in a narrow one the panel stands folded until the owner calls it.
    fn take_width(&mut self, window: &Window, cx: &App) {
        let size = window.viewport_size();
        // Larger words fill a window sooner, and so does a change beside its question.
        let (reading, interface) = (look::reading_scale(cx), text_scale(cx));
        self.tight = self.page_width < TIGHT * reading;
        self.height = f32::from(size.height);
        self.low = size.height < px(LOW * reading);
        let read = PAGE_LEAST
            + if self.detailed() {
                DETAILS_MIN
            } else if self.wants_overview(cx) {
                OVERVIEW_WIDTH
            } else {
                0.
            };
        let least = PAGE_MIN * reading.max(interface) + DETAILS_MIN * reading;
        self.beside = size.width >= px(RAIL * interface + 2. * GAPS + least)
            && self.leaves_room_beside(f32::from(size.width), cx);
        let read = if self.beside { read } else { PAGE_LEAST };
        let wide =
            |columns: usize| px(SIDES * interface + (read + Self::sides_want(columns)) * reading);
        let narrow = size.width < wide(self.sides_wide());
        if narrow != self.narrow {
            self.narrow = narrow;
            self.panel_called = false;
        }
        self.measure_sides(window, |columns| size.width < wide(columns), cx);
    }

    /// Whether there is room beside the conversation for what the open question is about; else it stands on the card.
    fn details_fit(&self) -> bool {
        self.beside && !self.overview.held
    }

    /// Whether Details shows what the open question is about.
    fn detailed(&self) -> bool {
        self.page == PageKind::Conversation
            && !self.overview.held
            && matches!(&self.stage, Stage::Talking(live)
                if live.asks.first().is_some_and(|open| open.details().is_some()))
    }

    /// Why the session could not be made, and what may help.
    fn failed_page(&self, reason: &str, again: bool, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let said = fill(texts.start_failed, &[("reason", &text::clean(reason))]);
        let again = again.then(|| {
            Key::new("start-again", texts.again)
                .primary()
                .on_click(cx.listener(|view, _, _, cx| view.start_again(cx)))
        });
        let providers = Key::new("start-providers", texts.providers_title)
            .on_click(cx.listener(|view, _, _, cx| view.show_providers(cx)));
        let projects = Key::new("back-to-projects", texts.projects_key)
            .on_click(cx.listener(|view, _, _, cx| view.close_project(None, cx)));
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(GAP))
            .p(px(PAD))
            .child(div().max_w(grown(READING_WIDTH)).child(said))
            .child(
                h_flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(GAP))
                    .child(projects)
                    .child(providers)
                    .children(again),
            )
            .into_any_element()
    }

    /// The pill: the mode as a chip (a click goes on to the next), the Keychain's warning while it is open, then the
    /// provider, model and effort, the context with its meter and the cache's warmth, the speed, the cost and the
    /// branch, apart by fine seams — Lohe's pill in Glut's words, saying what the terminal's footer says.
    fn pill_element(&self, pill: Pill, cx: &mut Context<Self>) -> impl IntoElement {
        let texts = t();
        let p = Palette::of(cx);
        let this = cx.entity().downgrade();
        let seam = || {
            div()
                .w(px(1.))
                .h(px(PILL_SEAM))
                .bg(p.quiet.opacity(PILL_SEAM_INK))
        };
        // The modes that change things without asking wear the accent.
        let lively = matches!(pill.mode, Mode::Auto | Mode::AcceptEdits);
        let mode = chip("pill-mode", if lively { p.accent } else { p.well }, lively)
            .cursor_pointer()
            .text_color(p.ink)
            .child(div().size(px(PILL_DOT)).rounded_full().bg(if lively {
                p.accent
            } else {
                p.quiet
            }))
            .child(session::mode_label(pill.mode))
            .tooltip({
                let says = texts.pill_mode;
                move |window: &mut Window, cx: &mut App| {
                    Tip::new(says).keys("shift-tab").build(window, cx)
                }
            })
            .on_click(move |_, _, cx| {
                this.update(cx, |view, cx| view.cycle_mode(cx)).ok();
            });
        let keychain = pill.keychain_open.then(|| {
            chip("pill-keychain", p.danger, true)
                .text_color(p.danger)
                .child(tr!(keychain_footer))
                .tooltip(tip(texts.pill_keychain))
        });
        let full = self.pill_fit == Fit::Full;
        let bare = self.pill_fit == Fit::Bare;
        let least = bare || self.pill_fit == Fit::Least;
        let role = pill.role.filter(|_| !least).map(|role| {
            pill_part("pill-role", None, format!("{}: {role}", texts.pill_role))
                .child(pill_name(role).text_color(p.ink))
        });
        // What a narrow page cuts stands whole in the tip.
        let whole: Vec<&str> = [pill.provider.as_str(), pill.model.as_str()]
            .into_iter()
            .chain(pill.effort.as_deref())
            .collect();
        let model_tip = format!("{}: {}", texts.pill_model, whole.join(" · "));
        let choosing = cx.entity().downgrade();
        let model = pill_part("pill-model", Some(IconName::Bot), model_tip)
            .role(Role::Button)
            .aria_label(texts.model_choose)
            .cursor_pointer()
            .hover(|part| part.text_color(p.ink))
            .on_click(move |_, _, cx| {
                choosing
                    .update(cx, |view, cx| {
                        if !view.behind_dialog(cx) {
                            view.choose_model_for(Target::Session, cx);
                        }
                    })
                    .ok();
            })
            .when(full, |part| part.child(pill.provider))
            .child(pill_name(pill.model).text_color(p.ink))
            .when_some(pill.effort.filter(|_| full), |part, effort| {
                part.child(effort)
            });
        let near = match pill.near {
            Near::Calm => p.quiet,
            Near::Heed => p.accent,
            Near::Fault => p.danger,
        };
        let context = pill.context.filter(|_| !bare || pill.near != Near::Calm);
        let context = context.map(|context| {
            opens_usage(
                pill_part("pill-context", Some(IconName::ChartPie), texts.pill_context),
                &p,
                cx,
            )
            .child(
                div()
                    .when(pill.near != Near::Calm, |words| words.text_color(near))
                    .child(context),
            )
            .when_some(pill.share.filter(|_| full), |part, share| {
                part.child(
                    div()
                        .w(px(PILL_METER))
                        .h(px(3.))
                        .rounded_full()
                        .bg(p.quiet.opacity(PILL_SEAM_INK))
                        .child(
                            div()
                                .h_full()
                                .w(px(PILL_METER * share))
                                .rounded_full()
                                .bg(near),
                        ),
                )
            })
            .when_some(pill.warm, |part, warm| {
                part.child(cache_dot(warm, &p, texts))
            })
        });
        let spend = pill.spend.filter(|_| !least).map(|spend| match spend {
            Spend::Cost(cost) => {
                opens_usage(pill_part("pill-cost", None, texts.pill_cost), &p, cx).child(cost)
            }
            Spend::Plan(plan) => {
                opens_usage(pill_part("pill-cost", None, texts.pill_plan), &p, cx).child(plan)
            }
            Spend::Limit(limit) => {
                opens_usage(pill_part("pill-cost", None, texts.pill_limit), &p, cx).child(limit)
            }
        });
        let ink = p.ink;
        let behind = pill.behind.map(|rest| {
            let n = rest.count.to_string();
            let count = if least {
                n.clone()
            } else {
                fill(texts.behind_count, &[("n", &n)])
            };
            let whole = rest.lines.join("\n");
            pill_part("pill-behind", None, whole.clone())
                .debug_selector(|| "pill-behind".into())
                .role(Role::Button)
                .aria_label(format!("{}: {whole}", texts.behind_title))
                .cursor_pointer()
                .hover(move |part| part.text_color(ink))
                // The second press of a double one would lead back: the session left first is the next one then.
                .on_click(cx.listener(|view, press: &ClickEvent, _, cx| {
                    if press.click_count() < 2 {
                        view.go_to_wanting(None, cx);
                    }
                }))
                .children(rest.state.sign(&p))
                .child(count)
        });
        // As a vi user looks for it; what only types is no news where there is little room.
        let commands = pill.vim.is_some_and(|mode| mode != Vi::Insert);
        let vim = pill.vim.filter(|_| commands || !bare).map(|mode| {
            pill_part("pill-vim", None, tr!(vim_on))
                .debug_selector(|| "pill-vim".into())
                .role(Role::Label)
                .aria_label(mode.name())
                .when(commands, |part| part.text_color(p.ink))
                .child(mode.name())
        });
        h_flex()
            .items_center()
            .gap(px(12.))
            .pl(px(5.))
            .pr(px(14.))
            .py(px(5.))
            .text_xs()
            .text_color(p.quiet)
            .child(mode)
            .when_some(vim, |row, vim| row.child(vim))
            .when_some(keychain, |row, keychain| row.child(keychain))
            .when_some(role, |row, role| row.child(seam()).child(role))
            .child(seam())
            .child(model)
            .when_some(context, |row, context| row.child(seam()).child(context))
            .when_some(pill.rate.filter(|_| full), |row, rate| {
                row.child(seam())
                    .child(pill_part("pill-rate", None, texts.pill_rate).child(rate))
            })
            .when_some(spend, |row, spend| row.child(seam()).child(spend))
            .when_some(pill.branch.filter(|_| !least), |row, branch| {
                let tip = format!("{}: {branch}", texts.pill_branch);
                row.child(seam()).child(
                    pill_part("pill-branch", Some(IconName::GitBranch), tip)
                        .child(pill_name(branch)),
                )
            })
            .when_some(pill.editor, |row, editor| {
                let tip = format!("{editor} — {}", texts.pill_editor);
                row.child(seam()).child(
                    pill_part("pill-editor", Some(IconName::CodeXml), tip)
                        .debug_selector(|| "pill-editor".into())
                        .when(full, |part| part.child(pill_name(editor))),
                )
            })
            .when_some(behind, |row, behind| row.child(seam()).child(behind))
    }
}

impl Render for GlutWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.wanted_title();
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
        self.hold_overview(window, cx);
        self.tidy_sides(cx);
        self.take_width(window, cx);
        self.watch_behind(cx);
        self.watch_subagents(cx);
        self.tell_panel(cx);
        self.stand_gallery(cx);
        self.stand_marking(cx);
        self.stand_dialog(window, cx);
        self.supply_takes_keys(window, cx);
        self.rest_field(window, cx);
        self.stand_card(window, cx);
        self.stand_overview(window, cx);
        self.stand_offer(window, cx);
        self.stand_team();
        self.keep_keys(window, cx);
        self.keep_overview_keys(window, cx);
        self.stand_find(cx);
        self.stand_aside();
        self.stand_reader(window);
        self.know_names(cx);
        // Reads the branch, which a session that begins names in its middle too.
        let mut pill = self.pill(cx);
        let content = match self.page {
            PageKind::Conversation => match self.overview_over(cx) {
                Some(overview) => overview,
                None => self.conversation(cx),
            },
            PageKind::Changes => self.changes_page(cx),
            PageKind::Plans => self.plans_page(cx),
            PageKind::Arena => self.arena_page(cx),
            PageKind::Settings => self.settings.clone().into_any_element(),
        };
        let mut content = div()
            .relative()
            .size_full()
            .child(content)
            .child(self.measured_page(cx))
            .into_any_element();
        let (mut left, mut right) = (Vec::new(), Vec::new());
        if self.is_split() {
            // It stands over the window's own session, not over what is under that.
            let pill = pill.take_if(|_| self.stands_over_another()).map(|pill| {
                let pill = self.pill_element(pill, cx);
                pill.into_any_element()
            });
            content = self.own_page(content, pill, cx);
            (left, content, right) = self.grid(content, cx);
        }
        let mut shell = Shell::new("glut-session").rail(self.rail(cx));
        match self.page {
            PageKind::Settings => {
                shell = shell.slab(SettingsPage::side(&self.settings, self.narrow, cx))
            }
            PageKind::Conversation => {
                let view = cx.entity().downgrade();
                let on_fold = move |folded, _: &mut Window, cx: &mut App| {
                    view.update(cx, |view, cx| view.fold_panel(folded, cx)).ok();
                };
                let folded = self.panel_folded(cx);
                shell = shell.slab(SessionsPanel::side(&self.panel, folded, on_fold, cx));
            }
            PageKind::Changes => shell = shell.slab(self.changes_side(cx)),
            PageKind::Plans => {
                if let Some(side) = self.plans_side(cx) {
                    shell = shell.slab(side);
                }
            }
            PageKind::Arena => shell = shell.slab(self.arena_side(cx)),
        }
        let interface = text_scale(cx);
        // Alone with the rail it takes what there is.
        let least = (PAGE_MIN * look::reading_scale(cx).max(interface))
            .min(f32::from(window.viewport_size().width) - RAIL * interface - GAPS)
            .max(0.);
        for column in left {
            shell = shell.slab(column);
        }
        shell = shell.slab(Slab::new(self.own_slab(), content).min(least).grow(1.));
        for column in right {
            shell = shell.slab(column);
        }
        // Beside the conversation, what the open question is about.
        if let Some(details) = self.details(cx) {
            let least = DETAILS_MIN * look::reading_scale(cx);
            shell = shell.slab(Slab::new("details", details).min(least));
        }
        if let Some(overview) = self.overview_slab(window, cx) {
            shell = shell.slab(overview);
        }
        if let Some(pill) = pill {
            // Over the middle of the page's foot, going where the page goes as the rail folds.
            let float = Float::new("pill", self.pill_element(pill, cx))
                .anchor(Anchor::Bottom)
                .over_slab(self.own_slab());
            shell = shell.float(float);
        }
        self.keyed(shell, cx)
    }
}

impl Drop for GlutWindow {
    /// The window went without the app quitting: the session ends as at a quit.
    fn drop(&mut self) {
        self.close();
    }
}

/// The conversation that shows on `stage`.
fn talk_of(stage: &Stage) -> Option<&Talk> {
    match stage {
        Stage::Talking(live) => Some(&live.talk),
        Stage::Reading(reading) => Some(&reading.talk),
        Stage::Starting(Wanted {
            kept: Some(_),
            talk,
            ..
        }) => Some(talk),
        _ => None,
    }
}

/// A conversation's page: its history, what stands over the field — what the turn does, its tasks, a question's card —
/// and the field at its foot. Where the window is too low for all of it, the history gives way first, then the card's
/// question, which scrolls.
fn talk_page(
    log: AnyElement,
    over: impl IntoIterator<Item = Option<AnyElement>>,
    foot: AnyElement,
    cx: &App,
) -> AnyElement {
    let page = v_flex()
        .size_full()
        .p(px(PAD))
        .pb(px(PILL_ROOM))
        .gap(px(GAP))
        .child(div().flex_1().min_h_0().child(log))
        .child(
            // As wide as the conversation over it, whose scrollbar stands beside it.
            v_flex()
                .w_full()
                .min_h_0()
                .items_center()
                .pr(grown(BAR_ROOM))
                .child(
                    v_flex()
                        .w_full()
                        .max_w(grown(READING_WIDTH))
                        .min_h_0()
                        .gap(px(GAP))
                        .children(over.into_iter().flatten())
                        .child(
                            div()
                                .debug_selector(|| "field".into())
                                .flex_none()
                                .w_full()
                                .child(foot),
                        ),
                ),
        );
    look::reading(page, cx).into_any_element()
}

/// The page where no project is open (P8): why the last folder was refused, and where to go.
fn empty_page(refused: Option<&str>) -> AnyElement {
    let choose = t().projects_choose;
    match refused {
        None => blank::blank(IconName::Folder, choose),
        Some(refused) => {
            let state = EmptyState::new(IconName::FolderX, refused.to_owned()).lead(choose);
            blank::card(state)
        }
    }
}

/// `kept` in the folder it worked in — in `project` where that is gone.
fn in_folder(mut kept: store::Session, project: Option<PathBuf>) -> store::Session {
    if let Some(project) = project.filter(|_| !kept.cwd.is_dir()) {
        kept.cwd = project;
    }
    kept
}

/// The slab a page stands on, by name: the pill floats over it.
fn page_slab(page: PageKind) -> SharedString {
    SharedString::from(format!("page-{page:?}"))
}

/// What trusting `folder` would add, with what draws as nothing named — `None` where nothing waits for the owner's
/// word: trusted already, nothing its `.glut/` brings, or a folder that may never be trusted (the home, the root, a
/// shared one), whose session says so itself.
fn untrusted_offers(folder: &Path, home: &Path) -> Option<Vec<String>> {
    let trust = Trust::load(home).ok()?;
    if trust.trusts(folder, home) || glut::cli::trust::may_trust(folder, home).is_err() {
        return None;
    }
    let offered = glut::cli::trust::offered(folder).ok()?;
    (!offered.is_empty()).then(|| offered.iter().map(|line| text::revealed(line)).collect())
}

/// What another thread sends, `None` where it went without a word. Looked for, not awaited: such a thread wakes nothing
/// of the window's.
async fn came<T>(mut waits: Receiver<T>, cx: &AsyncApp) -> Option<T> {
    loop {
        match waits.try_recv() {
            Ok(came) => return Some(came),
            Err(TryRecvError::Empty) => cx.background_executor().timer(ENDING_LOOK).await,
            Err(TryRecvError::Closed) => return None,
        }
    }
}

/// The theme's monospaced family: a command and a file read as in the terminal.
pub(crate) fn mono_of(cx: &App) -> SharedString {
    cx.theme().mono_font_family.clone()
}

/// A card in the middle of the page, no higher than it: past that its question scrolls.
fn centred_card(card: AnyElement, cx: &App) -> AnyElement {
    let page = v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .p(px(PAD))
        .child(
            v_flex()
                .w_full()
                .max_w(grown(TRUST_WIDTH))
                .max_h_full()
                .min_h_0()
                .child(card),
        );
    look::reading(page, cx).into_any_element()
}

/// Why a folder is no place to work, as the picker says it.
fn refused_folder(reason: &str) -> String {
    let reason = text::clean(&glut_app::reasons::told(reason));
    fill(t().folder_refused, &[("reason", &reason)])
}

/// `folder`, which the owner named just now, where it really lies.
fn where_it_lies(folder: PathBuf) -> PathBuf {
    folder.opened().unwrap_or(folder)
}

/// A folder's name, as the title and the picker show it.
fn project_name(folder: &Path) -> String {
    text::clean(&folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    ))
}

/// The worktree made for the session `stage` was to begin, if that never came to be.
fn made_for(stage: Stage) -> Option<Tree> {
    match stage {
        Stage::Starting(wanted)
        | Stage::Trusting { wanted, .. }
        | Stage::Lacking { wanted, .. } => wanted.tree,
        Stage::Failed { wanted, .. } => wanted?.tree,
        _ => None,
    }
}

/// Winds a session down, and lets go of what it `leaves` as a helper: once nothing of it writes there any more.
fn ends_with(mut live: Box<Live>, leaves: Option<Leaves>, runtime: &Handle) -> Result<(), String> {
    let made = live.tree.take().filter(|_| live.kept.title.is_empty());
    let kept = live.wind_down(runtime);
    // Never with something in it, however that came there.
    let unused = made.map_or(Ok(()), |tree| worktree::remove_unused(&tree));
    let gone = leaves.map_or(Ok(()), Leaves::go);
    kept.and(unused).and(gone)
}

/// One part of the pill: a sign, and what it is when the pointer rests on it; its words are added after.
fn pill_part(
    id: &'static str,
    icon: Option<IconName>,
    tip_text: impl Into<SharedString>,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(5.))
        .when_some(icon, |part, icon| part.child(Icon::new(icon).xsmall()))
        .tooltip(tip(tip_text))
}

/// A `part` of the pill that says what the session used: a click opens the overview's page about it.
fn opens_usage(
    part: Stateful<Div>,
    palette: &Palette,
    cx: &mut Context<GlutWindow>,
) -> Stateful<Div> {
    let ink = palette.ink;
    part.role(Role::Button)
        .aria_label(t().overview_usage)
        .cursor_pointer()
        .hover(move |part| part.text_color(ink))
        .on_click(cx.listener(|view, _, _, cx| {
            if !view.behind_dialog(cx) {
                view.show_overview(Tab::Usage, cx);
            }
        }))
}

/// A name in the pill, cut where it is long.
fn pill_name(name: String) -> Div {
    div().max_w(grown(PILL_NAME)).truncate().child(name)
}

/// A round chip of the pill on `hue`: faintly washed in it where `washed`, else solid.
fn chip(id: &'static str, hue: Hsla, washed: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(3.))
        .rounded_full()
        .font_weight(FontWeight::MEDIUM)
        .bg(if washed {
            hue.opacity(PILL_CHIP_WASH)
        } else {
            hue
        })
}

/// Whether the provider's cache still holds the conversation: a full dot while it does, a ring once it lapsed.
fn cache_dot(warm: bool, p: &Palette, texts: &'static crate::texts::Texts) -> Stateful<Div> {
    div()
        .id("pill-cache")
        .size(px(PILL_DOT))
        .rounded_full()
        .map(|dot| {
            if warm {
                dot.bg(p.accent)
            } else {
                dot.border_1().border_color(p.quiet)
            }
        })
        .tooltip(tip(if warm {
            texts.pill_cache_warm
        } else {
            texts.pill_cache_cold
        }))
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's own `test` attribute would come with it.
    use std::path::Path;

    use super::project_name;

    #[test]
    fn a_project_is_named_by_its_folder() {
        assert_eq!(project_name(Path::new("/x/Glut")), "Glut");
        assert_eq!(project_name(Path::new("/")), "/");
    }
}

/// The cards' guard in a real window of GPUI's: what is pressed and clicked there, and what it answers.
#[cfg(test)]
mod card_tests {
    use glut::paths::Real as _;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use glut::Event;
    use glut::permissions::Answer;
    use glut::permissions::settings::Trust;
    use glut::planning::{TodoItem, TodoStatus};
    use glut_app::ask::SETTLE;
    use glut_app::held::{By, Held};
    use glut_app::session::Report;
    use glut_app::store::Session;
    use gpui_kit::{
        AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext, WindowOptions,
    };
    use tokio::sync::oneshot::Receiver;

    use super::{GlutWindow, Opening, PageKind, Place, Stage, WINDOW};
    use crate::live::tests::{asked, live};
    use crate::look::{self, Letters, Look};
    use crate::panel::Asked;

    pub(super) struct Opened<'a> {
        pub(super) view: Entity<GlutWindow>,
        pub(super) visual: &'a mut VisualTestContext,
        runtime: tokio::runtime::Runtime,
    }

    impl Opened<'_> {
        pub(super) fn with(home: PathBuf, cx: &mut TestAppContext) -> Opened<'_> {
            // Never driven: a session the window starts is not made, so no test reaches the owner's home.
            // Only [`Self::drive`] runs what was given to it.
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime");
            let handle = runtime.handle().clone();
            let opened = cx.update(|cx| {
                gpui_kit::init(cx);
                super::identify(cx);
                schimmer::theme::install(cx);
                gpui_kit::open_window(WindowOptions::default(), cx, move |window, cx| {
                    cx.new(|cx| GlutWindow::new(home, handle, window, cx))
                })
            });
            let (window, view) = cx
                .foreground_executor()
                .block_test(opened)
                .expect("a test window opens");
            let visual = VisualTestContext::from_window(window, cx).into_mut();
            let bound = view.downgrade();
            visual.update(|window, cx| {
                crate::menus::bind(&bound, cx);
                window.activate_window();
            });
            visual.run_until_parked();
            Opened {
                view,
                visual,
                runtime,
            }
        }

        /// Runs what the window gave the runtime, for `time`: a request to a test's own server comes back.
        pub(super) fn drive(&self, time: std::time::Duration) {
            self.runtime
                .block_on(async { tokio::time::sleep(time).await });
        }

        /// What `future` comes to, on the window's runtime.
        pub(super) fn makes<T>(&self, future: impl Future<Output = T>) -> T {
            self.runtime.block_on(future)
        }

        pub(super) fn talking(cx: &mut TestAppContext) -> Opened<'_> {
            let opened = Self::with(scratch("talking"), cx);
            opened.view.update(opened.visual, |view, cx| {
                view.stage = Stage::Talking(Box::new(live()));
                cx.notify();
            });
            opened.visual.run_until_parked();
            opened
        }

        pub(super) fn ask(&mut self, target: &str) -> Receiver<Answer> {
            let (request, answer, reply) = asked("bash", target);
            self.view.update(self.visual, |view, cx| {
                view.report(Report::Ask(request, reply), cx);
            });
            self.visual.run_until_parked();
            answer
        }

        /// Pages to the card's end.
        pub(super) fn read_the_card(&mut self) {
            for _ in 0..200 {
                if self
                    .view
                    .read_with(self.visual, |view, _| view.reading.done())
                {
                    return;
                }
                self.visual.simulate_keystrokes("pagedown");
                self.visual.run_until_parked();
            }
            panic!("the card has no end");
        }

        /// Enter or the space bar pressed and let go where the keys are.
        pub(super) fn strikes(&mut self, key: &'static str) {
            let keystroke = gpui_kit::Keystroke::parse(key).expect("a key");
            self.visual.simulate_keystrokes(key);
            self.visual
                .simulate_event(gpui_kit::KeyUpEvent { keystroke });
            self.visual.run_until_parked();
        }

        pub(super) fn click_once(&mut self) {
            let key = self
                .visual
                .debug_bounds("ask-once")
                .expect("the card's key");
            self.visual
                .simulate_click(key.center(), Modifiers::default());
        }

        pub(super) fn typed(&mut self) -> String {
            self.view.read_with(self.visual, |view, cx| {
                view.input.read(cx).value().to_string()
            })
        }
    }

    /// How often a test looks, some 10 ms apart, for what is made beside the window before it gives up: git and a
    /// helper of Glut's take their time on a machine busy with every other test.
    pub(super) const LOOKS: usize = 6_000;

    pub(super) fn settle() {
        std::thread::sleep(SETTLE + std::time::Duration::from_millis(30));
    }

    pub(super) fn scratch(name: &str) -> PathBuf {
        // Each its own: tests run beside each other, and an earlier run may have had the same number.
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let nth = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("glut-gui-card-{name}-{}-{nth}", std::process::id());
        let home = std::env::temp_dir().join(name);
        glut::own::goes_with_the_test(&home);
        std::fs::remove_dir_all(&home).ok();
        std::fs::create_dir_all(&home).expect("a scratch home");
        home.real().expect("a real folder")
    }

    #[gpui_kit::test]
    fn a_key_answers_once_the_card_stood_and_never_reaches_the_input(cx: &mut TestAppContext) {
        let mut opened = Opened::talking(cx);
        let mut answer = opened.ask("cargo test");
        opened.visual.simulate_keystrokes("y");
        assert!(answer.try_recv().is_err(), "too early");
        settle();
        opened.visual.simulate_keystrokes("shift-y x enter");
        assert!(answer.try_recv().is_err(), "no plain answer");
        opened.visual.simulate_keystrokes("y");
        assert!(answer.try_recv().is_err(), "typed on without looking");
        settle();
        opened.visual.simulate_keystrokes("y");
        assert_eq!(answer.try_recv().ok(), Some(Answer::Allow));
        assert_eq!(opened.typed(), "");
    }

    #[gpui_kit::test]
    fn a_message_typed_on_over_a_card_answers_nothing(cx: &mut TestAppContext) {
        let mut opened = Opened::talking(cx);
        let mut answer = opened.ask("git push --force origin main");
        for key in "b u m p space i t s space y".split(' ') {
            opened.visual.simulate_keystrokes(key);
            std::thread::sleep(SETTLE / 5);
        }
        assert!(answer.try_recv().is_err(), "the y of a word");
        // And after a pause, in the middle of the next word.
        settle();
        opened.visual.simulate_keystrokes("a w a y");
        assert!(answer.try_recv().is_err(), "nor after a pause");
    }

    #[gpui_kit::test]
    fn after_a_click_the_next_card_waits_anew_and_still_hears_its_keys(cx: &mut TestAppContext) {
        let mut opened = Opened::talking(cx);
        let mut first = opened.ask("cargo test");
        let mut second = opened.ask("cargo build");
        opened.click_once();
        assert!(first.try_recv().is_err(), "too early");
        settle();
        opened.click_once();
        assert_eq!(first.try_recv().ok(), Some(Answer::Allow));
        opened.click_once();
        assert!(
            second.try_recv().is_err(),
            "a double click is no second answer"
        );
        settle();
        opened.visual.simulate_keystrokes("n");
        assert_eq!(second.try_recv().ok(), Some(Answer::Deny));
    }

    #[gpui_kit::test]
    fn no_key_answers_a_card_another_page_hides(cx: &mut TestAppContext) {
        let mut opened = Opened::talking(cx);
        let mut answer = opened.ask("cargo test");
        settle();
        let turn = |opened: &mut Opened, page| {
            opened
                .view
                .update(opened.visual, |view, cx| view.turn_to(page, cx));
            opened.visual.run_until_parked();
        };
        turn(&mut opened, PageKind::Settings);
        opened.visual.simulate_keystrokes("y");
        turn(&mut opened, PageKind::Conversation);
        opened.visual.simulate_keystrokes("y");
        assert!(answer.try_recv().is_err(), "unseen, then not settled");
        settle();
        opened.visual.simulate_keystrokes("1");
        assert_eq!(answer.try_recv().ok(), Some(Answer::AllowWithin(0)));
    }

    /// The words of the interface and of what is read in `percent` of their size.
    pub(super) fn sized(opened: &mut Opened, home: PathBuf, percent: u16) {
        opened.visual.update(|window, cx| {
            look::start(home, cx);
            look::fit(window.viewport_size(), cx);
            let letters = Letters {
                interface_size: Some(percent),
                reading_size: Some(percent),
                ..Letters::default()
            };
            let look = Look {
                letters,
                ..look::now(cx)
            };
            look::show(look, window, cx).expect("kept");
        });
        opened.visual.run_until_parked();
    }

    #[gpui_kit::test]
    fn however_large_the_words_the_field_and_the_cards_keys_lie_in_the_window(
        cx: &mut TestAppContext,
    ) {
        let home = scratch("large-words");
        let mut opened = Opened::talking(cx);
        sized(&mut opened, home.clone(), 200);
        for (width, height) in [(480., 360.), (600., 420.), (760., 640.), (1100., 900.)] {
            let size = gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height));
            opened.visual.simulate_resize(size);
            opened.visual.run_until_parked();
            let mut answer = opened.ask("cargo publish");
            settle();
            opened.read_the_card();
            let mut at = |name| opened.visual.debug_bounds(name).expect("drawn");
            let (card, key, field) = (at("ask-card"), at("ask-once"), at("field"));
            let told = format!("{width}x{height}: card {card:?}, key {key:?}, field {field:?}");
            assert!(
                key.right() <= card.right() && key.bottom() <= card.bottom(),
                "{told}"
            );
            assert!(
                key.left() >= card.left() && card.top() >= gpui_kit::px(0.),
                "{told}"
            );
            assert!(
                field.top() >= card.bottom() && field.bottom() <= size.height,
                "{told}"
            );
            assert!(card.right() <= size.width, "{told}");
            opened.visual.simulate_keystrokes("n");
            assert_eq!(answer.try_recv().ok(), Some(Answer::Deny), "{told}");
        }
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn words_sized_under_a_question_let_it_stand_anew(cx: &mut TestAppContext) {
        let home = scratch("sized-under");
        let mut opened = Opened::talking(cx);
        sized(&mut opened, home.clone(), 100);
        let mut answer = opened.ask("cargo publish");
        settle();
        opened
            .view
            .update(opened.visual, |view, cx| view.size_text(Some(true), cx));
        opened.visual.run_until_parked();
        opened.visual.simulate_keystrokes("y");
        assert!(answer.try_recv().is_err(), "its keys stand elsewhere now");
        settle();
        opened.visual.simulate_keystrokes("y");
        assert_eq!(answer.try_recv().ok(), Some(Answer::Allow));
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn another_sessions_first_question_starts_unread(cx: &mut TestAppContext) {
        let mut opened = Opened::talking(cx);
        opened
            .visual
            .simulate_resize(gpui_kit::size(gpui_kit::px(480.), gpui_kit::px(360.)));
        let mut first = opened.ask("ls");
        settle();
        opened.read_the_card();
        opened.visual.simulate_keystrokes("y");
        assert_eq!(first.try_recv().ok(), Some(Answer::Allow));
        opened.view.update(opened.visual, |view, cx| {
            view.stage = Stage::Talking(Box::new(live()));
            cx.notify();
        });
        opened.visual.run_until_parked();
        let mut other = opened.ask(&"cargo publish --exclude tools ".repeat(40));
        settle();
        opened.visual.simulate_keystrokes("y");
        assert!(other.try_recv().is_err(), "never read");
    }

    #[gpui_kit::test]
    fn a_list_folded_by_hand_stays_folded_in_a_low_window(cx: &mut TestAppContext) {
        let opened = Opened::talking(cx);
        let size = |height| gpui_kit::size(gpui_kit::px(900.), gpui_kit::px(height));
        let items = vec![TodoItem {
            text: "a task".into(),
            status: TodoStatus::Pending,
        }];
        opened.view.update(opened.visual, |view, cx| {
            view.report(Report::Event(Event::Todo { turn: 1, items }), cx);
        });
        let open = |opened: &mut Opened, height: f32| {
            opened.visual.simulate_resize(size(height));
            opened.visual.run_until_parked();
            opened.visual.debug_bounds("task").is_some()
        };
        let mut opened = opened;
        assert!(
            open(&mut opened, 800.) && !open(&mut opened, 500.),
            "by itself"
        );
        opened.view.update(opened.visual, |view, cx| {
            let id = view
                .shown_session()
                .map(|kept| format!("{}/tasks", kept.id));
            view.turn_row(id.expect("a session").into(), true, cx);
        });
        assert!(!open(&mut opened, 800.), "folded by hand");
        assert!(!open(&mut opened, 500.), "and so it stays");
    }

    #[gpui_kit::test]
    fn no_yes_is_taken_in_a_low_window_before_the_question_was_read(cx: &mut TestAppContext) {
        let mut opened = Opened::talking(cx);
        opened
            .visual
            .simulate_resize(gpui_kit::size(gpui_kit::px(480.), gpui_kit::px(360.)));
        let items = (0..50)
            .map(|_| TodoItem {
                text: "a task of many words ".repeat(14),
                status: TodoStatus::Pending,
            })
            .collect();
        opened.view.update(opened.visual, |view, cx| {
            view.report(Report::Event(Event::Todo { turn: 1, items }), cx);
        });
        let mut answer = opened.ask(&"cargo publish --exclude tools ".repeat(40));
        settle();
        let height = opened
            .visual
            .update(|window, _| window.viewport_size().height);
        let in_view = |opened: &mut Opened| {
            let key = opened.visual.debug_bounds("ask-once").expect("the key");
            let card = opened.visual.debug_bounds("ask-card").expect("the card");
            assert!(card.top() >= gpui_kit::px(0.) && card.bottom() < height);
            key.top() >= card.top() && key.bottom() <= card.bottom()
        };
        assert!(!in_view(&mut opened), "too long to stand there whole");
        opened.visual.simulate_keystrokes("y");
        assert!(answer.try_recv().is_err(), "its end was not seen yet");
        opened.read_the_card();
        // Back up to the key that allows: the last ones may fill the card by themselves.
        for _ in 0..20 {
            if in_view(&mut opened) {
                break;
            }
            opened.visual.simulate_keystrokes("up");
            opened.visual.run_until_parked();
        }
        assert!(in_view(&mut opened), "scrolled to its keys");
        settle();
        opened.click_once();
        assert_eq!(
            answer.try_recv().ok(),
            Some(Answer::Allow),
            "read stays read"
        );
        let mut next = opened.ask(&"cargo publish --exclude tools ".repeat(40));
        settle();
        opened.visual.simulate_keystrokes("y");
        assert!(next.try_recv().is_err(), "another question starts unread");
        settle();
        opened.visual.simulate_keystrokes("n");
        assert_eq!(
            next.try_recv().ok(),
            Some(Answer::Deny),
            "a no is always taken"
        );
    }

    #[gpui_kit::test]
    fn a_closed_window_opens_again_in_its_size(cx: &mut TestAppContext) {
        let home = scratch("place");
        let opened = Opened::with(home.clone(), cx);
        let wanted = gpui_kit::size(gpui_kit::px(900.), gpui_kit::px(600.));
        opened.visual.simulate_resize(wanted);
        opened.visual.run_until_parked();
        opened.view.update(opened.visual, |view, _| view.close());
        let place = Place::read(&home).expect("kept as it closed");
        opened.visual.update(|_, cx| {
            let mut options = Opening::main(WINDOW.0, WINDOW.1).options(cx);
            place.apply(&mut options, cx);
            let bounds = options.window_bounds.expect("a place").get_bounds();
            assert_eq!(bounds.size, wanted);
        });
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn the_keys_turn_a_sessions_pages_also_where_nothing_is_focused(cx: &mut TestAppContext) {
        let opened = Opened::talking(cx);
        for page in [
            PageKind::Settings,
            PageKind::Changes,
            PageKind::Conversation,
        ] {
            opened.visual.simulate_keystrokes(crate::menus::keys(page));
            let shown = opened.view.read_with(opened.visual, |view, _| view.page);
            assert_eq!(shown, page);
        }
        // Without a project the settings are there all the same; back to none, the page says where to go.
        opened.view.update(opened.visual, |view, cx| {
            view.close_project(None, cx);
            assert_eq!(view.page, PageKind::Conversation);
            view.go_page(PageKind::Settings, cx);
            assert_eq!(view.page, PageKind::Settings);
        });
    }

    /// A kept session of `cwd` in `home`.
    fn kept(home: &Path, cwd: &Path, title: &str) -> Session {
        let mut session = Session::new(cwd, "p", "m");
        session.title = title.to_owned();
        session.conversation = vec![glut::Message::user(title)];
        session.save(home).expect("kept");
        session
    }

    impl Opened<'_> {
        /// The panel's list read, and what was asked of the window done.
        fn settled(&mut self) {
            self.visual.run_until_parked();
        }

        pub(super) fn ask_window(&mut self, asked: Asked) {
            let panel = self
                .view
                .read_with(self.visual, |view, _| view.panel.clone());
            panel.update(self.visual, |_, cx| cx.emit(asked));
            self.settled();
        }

        fn stage(&mut self) -> String {
            self.view
                .read_with(self.visual, |view, _| match &view.stage {
                    Stage::Empty { .. } => "empty".into(),
                    Stage::Trusting { .. } => "trusting".into(),
                    Stage::Starting(wanted) => {
                        let title = wanted.kept.as_ref().map_or("", |kept| kept.title.as_str());
                        format!("starting {title}")
                    }
                    Stage::Failed { .. } => "failed".into(),
                    Stage::Lacking { .. } => "lacking".into(),
                    Stage::Talking(_) => "talking".into(),
                    Stage::Reading(reading) => format!("reading {}", reading.kept.title),
                    Stage::Closed => "closed".into(),
                })
        }
    }

    #[gpui_kit::test]
    fn the_question_whether_to_quit_stands_over_a_card(cx: &mut TestAppContext) {
        let mut opened = Opened::talking(cx);
        let cancel = glut::Cancel::new();
        opened.view.update(opened.visual, |view, _| {
            if let Stage::Talking(live) = &mut view.stage {
                live.cancel = Some(cancel.clone());
            }
        });
        let mut answer = opened.ask("cargo test");
        settle();
        opened.view.update(opened.visual, |view, cx| {
            assert!(!view.may_quit(cx));
        });
        opened.settled();
        // A key meant for it answers no card.
        opened.visual.simulate_keystrokes("y");
        assert!(answer.try_recv().is_err());
        opened.visual.simulate_keystrokes("escape");
        opened.settled();
        assert!(!cancel.is_cancelled());
        assert!(answer.try_recv().is_err(), "the escape was the dialog's");
        assert_eq!(opened.stage(), "talking");
    }

    #[gpui_kit::test]
    fn a_session_whose_folder_is_gone_or_that_is_open_elsewhere_is_only_read(
        cx: &mut TestAppContext,
    ) {
        let home = scratch("reading-home");
        let project = home.join("project");
        std::fs::create_dir_all(project.join(".git")).expect("a repository");
        let inner = project.join("inner");
        std::fs::create_dir_all(&inner).expect("a folder");
        let gone = kept(&home, &inner, "gone");
        std::fs::remove_dir_all(&inner).expect("gone");
        let there = kept(&home, &project, "there");
        let taken = kept(&home, &project, "taken");
        let _lock = Held::take(&home, &taken.id, By::Terminal).expect("free");
        // As another program's: this one's own would be waited for.
        std::fs::write(
            home.join(".glut/sessions.open").join(&taken.id),
            r#"{"by":"terminal","pid":1}"#,
        )
        .expect("its holder");

        let mut opened = Opened::with(home.clone(), cx);
        opened.view.update(opened.visual, |view, cx| {
            view.open_folder(project.clone(), cx);
        });
        opened.settled();
        assert_eq!(opened.stage(), "starting ");
        opened.ask_window(Asked::Open {
            id: gone.id.clone(),
            project: project.clone(),
            find: None,
        });
        assert_eq!(opened.stage(), "reading gone");
        opened
            .view
            .update(opened.visual, |view, cx| view.read_on(cx));
        opened.settled();
        let folder = opened.view.read_with(opened.visual, |view, _| {
            view.shown_session()
                .map(|kept| (kept.id.clone(), kept.cwd.clone()))
        });
        assert_eq!(folder, Some((gone.id.clone(), project.clone())));
        opened.ask_window(Asked::Open {
            id: taken.id.clone(),
            project: project.clone(),
            find: None,
        });
        assert_eq!(opened.stage(), "reading taken");
        opened
            .view
            .update(opened.visual, |view, cx| view.read_on(cx));
        opened.settled();
        let parent = opened.view.read_with(opened.visual, |view, _| {
            view.shown_session().and_then(|kept| kept.parent.clone())
        });
        assert_eq!(parent, Some(taken.id), "a copy");
        opened.ask_window(Asked::Open {
            id: there.id,
            project: project.clone(),
            find: None,
        });
        assert_eq!(opened.stage(), "starting there");
        // One that cannot be read leaves the window where it was.
        opened.ask_window(Asked::Open {
            id: "no-such".into(),
            project: project.clone(),
            find: None,
        });
        assert_eq!(opened.stage(), "starting there");
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn the_panel_opens_another_project_and_another_projects_session_and_the_last_one_at_the_start(
        cx: &mut TestAppContext,
    ) {
        let home = scratch("projects-home");
        let (one, two) = (home.join("one"), home.join("two"));
        for project in [&one, &two] {
            std::fs::create_dir_all(project.join(".git")).expect("a repository");
        }
        let (one, two) = (one.real().expect("real"), two.real().expect("real"));
        let first = kept(&home, &one, "first");
        let mut opened = Opened::with(home.clone(), cx);
        let project = |opened: &mut Opened| {
            opened
                .view
                .read_with(opened.visual, |view, _| view.project.clone())
        };
        opened.ask_window(Asked::Project(two.clone()));
        assert_eq!(project(&mut opened), Some(two.clone()));
        assert_eq!(opened.stage(), "starting ");
        // A session found under another project opens that project with it.
        opened.ask_window(Asked::Open {
            id: first.id.clone(),
            project: one.clone(),
            find: None,
        });
        assert_eq!(project(&mut opened), Some(one.clone()));
        assert_eq!(opened.stage(), "starting first");
        // A new session in another project's row goes there.
        opened.ask_window(Asked::NewIn(two.clone()));
        assert_eq!(project(&mut opened), Some(two.clone()));
        // Back to none, a start opens the project open last; the file keeps it for the next (`folds`).
        opened
            .view
            .update(opened.visual, |view, cx| view.close_project(None, cx));
        assert_eq!(project(&mut opened), None);
        opened
            .view
            .update(opened.visual, |view, cx| view.open_last(cx));
        opened.settled();
        assert_eq!(project(&mut opened), Some(two.clone()));
        assert_eq!(crate::folds::Folds::read(&home).last(), Some(two.as_path()));
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn a_deletion_keeps_back_a_session_open_elsewhere(cx: &mut TestAppContext) {
        let home = scratch("delete-home");
        let project = home.join("project");
        std::fs::create_dir_all(project.join(".git")).expect("a repository");
        let project = project.real().expect("real");
        let free = kept(&home, &project, "free");
        let taken = kept(&home, &project, "taken");
        let _lock = Held::take(&home, &taken.id, By::Terminal).expect("free");
        std::fs::write(
            home.join(".glut/sessions.open").join(&taken.id),
            r#"{"by":"terminal","pid":1}"#,
        )
        .expect("its holder");
        let mut opened = Opened::with(home.clone(), cx);
        opened.view.update(opened.visual, |view, cx| {
            view.open_folder(project.clone(), cx);
        });
        opened.settled();
        opened.ask_window(Asked::Delete(vec![free.id.clone(), taken.id.clone()]));
        let going = opened.view.read_with(opened.visual, |view, cx| {
            let panel = view.panel.read(cx);
            (panel.is_going(&free.id), panel.is_going(&taken.id))
        });
        assert_eq!(going, (true, false));
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn a_key_in_the_panels_search_answers_no_card(cx: &mut TestAppContext) {
        let mut opened = Opened::talking(cx);
        let mut answer = opened.ask("cargo test");
        settle();
        let panel = opened
            .view
            .read_with(opened.visual, |view, _| view.panel.clone());
        opened.visual.update(|window, cx| {
            panel.update(cx, |panel, cx| panel.focus_search(window, cx));
        });
        opened.visual.simulate_keystrokes("y");
        assert!(answer.try_recv().is_err());
        assert_eq!(opened.typed(), "");
    }

    #[gpui_kit::test]
    fn a_card_uncovered_settles_anew(cx: &mut TestAppContext) {
        let mut opened = Opened::talking(cx);
        let mut answer = opened.ask("cargo test");
        settle();
        opened.view.update(opened.visual, |view, cx| {
            view.quitting = true;
            cx.notify();
        });
        opened.settled();
        opened.view.update(opened.visual, |view, cx| {
            view.quitting = false;
            cx.notify();
        });
        opened.visual.simulate_keystrokes("y");
        assert!(answer.try_recv().is_err(), "meant for the dialog");
        settle();
        opened.visual.simulate_keystrokes("y");
        assert!(answer.try_recv().is_ok());
    }

    #[gpui_kit::test]
    fn the_panel_folds_by_its_key_and_by_itself_where_the_window_is_narrow(
        cx: &mut TestAppContext,
    ) {
        let opened = Opened::talking(cx);
        let folded = |opened: &mut Opened| {
            opened.visual.run_until_parked();
            opened
                .view
                .read_with(opened.visual, |view, cx| view.panel_folded(cx))
        };
        let mut opened = opened;
        let sized = |opened: &mut Opened, width: f32| {
            let size = gpui_kit::size(gpui_kit::px(width), gpui_kit::px(600.));
            opened.visual.simulate_resize(size);
        };
        sized(&mut opened, 1100.);
        assert!(!folded(&mut opened));
        sized(&mut opened, 700.);
        assert!(folded(&mut opened));
        let key = if cfg!(target_os = "macos") {
            "cmd-b"
        } else {
            "ctrl-b"
        };
        opened.visual.simulate_keystrokes(key);
        assert!(!folded(&mut opened), "called by the owner");
        sized(&mut opened, 1100.);
        sized(&mut opened, 700.);
        assert!(folded(&mut opened), "narrow anew");
    }

    #[gpui_kit::test]
    fn a_window_behind_others_answers_nothing_and_its_notice_names_the_kind_alone(
        cx: &mut TestAppContext,
    ) {
        let mut opened = Opened::talking(cx);
        opened.visual.deactivate_window();
        let mut answer = opened.ask("curl -H 'Authorization: sk-secret' x.y");
        let told = opened.visual.shown_system_notifications();
        assert_eq!(told.len(), 1);
        let said = format!("{} {}", told[0].title, told[0].body);
        assert!(!said.contains("curl") && !said.contains("sk-"), "{said}");
        settle();
        opened.visual.simulate_keystrokes("y");
        opened.click_once();
        assert!(answer.try_recv().is_err());
        opened.visual.update(|window, _| window.activate_window());
        opened.visual.run_until_parked();
        opened.visual.simulate_keystrokes("y");
        assert!(answer.try_recv().is_err(), "just come forward");
        settle();
        opened.visual.simulate_keystrokes("y");
        assert_eq!(answer.try_recv().ok(), Some(Answer::Allow));
    }

    #[gpui_kit::test]
    fn the_trust_card_keeps_trust_only_for_the_list_it_showed(cx: &mut TestAppContext) {
        let home = scratch("trust-home");
        let project = home.join("project");
        let settings = project.join(".glut/settings.json");
        let allow = |rule: &str| {
            std::fs::create_dir_all(project.join(".glut")).expect("a folder");
            let rules = format!(r#"{{"permissions":{{"allow":["{rule}"]}}}}"#);
            std::fs::write(&settings, rules).expect("its settings");
        };
        allow("Bash(cargo test *)");
        let trusted =
            |home: &Path| Trust::load(home).is_ok_and(|trust| trust.trusts(&project, home));
        let opened = Opened::with(home.clone(), cx);
        opened.view.update(opened.visual, |view, cx| {
            view.open_folder(project.clone(), cx);
        });
        opened.visual.run_until_parked();
        opened.visual.simulate_keystrokes("y");
        assert!(!trusted(&home), "too early");
        settle();
        allow("Bash(*)");
        opened.visual.simulate_keystrokes("y");
        assert!(!trusted(&home), "another list than the one shown");
        settle();
        opened.visual.simulate_keystrokes("y");
        assert!(trusted(&home));
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn a_project_is_trusted_only_once_all_it_brings_was_read(cx: &mut TestAppContext) {
        use gpui_kit::px;
        let home = scratch("trust-long");
        let mut opened = Opened::with(home.clone(), cx);
        for (at, (width, height)) in [(1100., 760.), (480., 360.)].into_iter().enumerate() {
            let project = home.join(format!("project-{at}"));
            std::fs::create_dir_all(project.join(".glut")).expect("a folder");
            let rules: Vec<String> = (0..60)
                .map(|n| format!(r#""Bash(cargo test part-{n} *)""#))
                .collect();
            let rules = format!(r#"{{"permissions":{{"allow":[{}]}}}}"#, rules.join(","));
            std::fs::write(project.join(".glut/settings.json"), rules).expect("its settings");
            let trusted = || Trust::load(&home).is_ok_and(|trust| trust.trusts(&project, &home));
            opened
                .visual
                .simulate_resize(gpui_kit::size(px(width), px(height)));
            opened.view.update(opened.visual, |view, cx| {
                view.open_folder(project.clone(), cx);
            });
            opened.visual.run_until_parked();
            let card = opened.visual.debug_bounds("ask-card").expect("a card");
            assert!(
                card.top() >= px(0.) && card.bottom() <= px(height),
                "{card:?}"
            );
            settle();
            opened.visual.simulate_keystrokes("y");
            opened.visual.run_until_parked();
            assert!(!trusted(), "its end was not seen at {width}");
            opened.read_the_card();
            settle();
            opened.visual.simulate_keystrokes("y");
            assert!(trusted());
        }
        std::fs::remove_dir_all(&home).ok();
    }
}
