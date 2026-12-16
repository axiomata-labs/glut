//! The window (glut-gui G5–G10): a project picked, then its session — the conversation with the model's answers as
//! they stream, the rail of pages beside it and the pill at its foot.
//!
//! The session runs on tokio (`glut_app::session`), the window on GPUI's main thread: the session's reports cross on
//! its channel, one by one, into [`GlutWindow::report`]. Nothing of the session is dropped on the window's thread —
//! its parts may hold what only tokio may end (servers, language servers) — but handed back to the runtime.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use glut::permissions::settings::Trust;
use glut::permissions::{Answer, Mode};
use glut_app::ask::{self, Settle};
use glut_app::branch::Branch;
use glut_app::host::{Host, Launch, Screen};
use glut_app::meter::{self, Near};
use glut_app::notify::{self, Choice};
use glut_app::prefs::Prefs;
use glut_app::session::{self, Engine, Parts, Report, TurnInput};
use glut_app::{projects, text, tr};
use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::TextareaState;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::files::{self, Pick};
use schimmer::parts::{ChatInput, ChatLog, ChatMessage, DiffRow, Key, ScrollArea, tip};
use schimmer::shell::{Anchor, Float, Go, Page, Palette, Rail, RailKey, Shell, Slab};
use schimmer::theme;
use schimmer::window::Opening;
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use crate::card;
use crate::live::{Details, Inbox, Live};
use crate::look;
use crate::menus;
use crate::pill::{self, Fit, Pill, Spend};
use crate::place::Place;
use crate::settings::SettingsPage;
use crate::talk::{Call, CallState, Said};
use crate::texts::{fill, t};

/// The window's size at its first opening, px.
const WINDOW: (f32, f32) = (1100., 760.);
/// The room around and between a page's parts, px.
const PAD: f32 = 16.;
const GAP: f32 = 12.;
/// The room the pill takes at the window's foot, kept free under the conversation's field, px.
const PILL_ROOM: f32 = 56.;
/// The pill's seams between its parts: their height, px, and how faint.
const PILL_SEAM: f32 = 14.;
const PILL_SEAM_INK: f32 = 0.35;
/// The mode chip's dot, px, and how strong the accent washes a chip of a mode that changes things unasked.
const PILL_DOT: f32 = 6.;
const PILL_CHIP_WASH: f32 = 0.16;
/// How long after the provider's cache lapses the pill is drawn again.
const LAPSE_MARGIN: std::time::Duration = std::time::Duration::from_millis(50);
/// The longest a name in the pill is drawn, px: the rest is cut with "…", whole in its tip.
const PILL_NAME: f32 = 180.;
/// The context meter's width, px.
const PILL_METER: f32 = 36.;
/// The app's name to the system.
const APP_ID: &str = "com.glut-ai.glut-gui";
/// The tag of the notification that a question waits: a newer one replaces it, the window in front takes it away.
const ASK_NOTIFICATION: &str = "glut-ask";
/// The trust card's widest, px.
const TRUST_WIDTH: f32 = 560.;
/// The Details slab's narrowest width, px: a diff's numbers and a line beside them.
const DETAILS_MIN: f32 = 360.;
/// The size of the code in Schimmer's diff, rem, and a cell's width in it where the font does not say.
const DIFF_CODE_REMS: f32 = 0.875;
const CELL_GUESS: f32 = 0.6;
/// The name over the model's answers.
const GLUT: &str = "Glut";

/// The rail's pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKind {
    Conversation,
    Sessions,
    Changes,
    Settings,
}

/// The pages of the work, in the rail's order; the settings stand apart at its foot, as in the family's other apps.
const WORK: [PageKind; 3] = [
    PageKind::Conversation,
    PageKind::Sessions,
    PageKind::Changes,
];

/// Where the window stands.
enum Stage {
    /// No project yet: the picker, and why the last folder was refused.
    Picking {
        projects: Vec<projects::Project>,
        refused: Option<String>,
    },
    /// A project whose own `.glut/` brings something, not trusted yet: what trust would add, and since when the card
    /// stands (a click before it settled counts for nothing).
    Trusting {
        folder: PathBuf,
        offered: Vec<String>,
        settle: Settle,
    },
    /// The session of this folder is being made.
    Starting(PathBuf),
    /// It could not be made.
    Failed(PathBuf, String),
    /// A session runs.
    Talking(Box<Live>),
    /// The app quits.
    Closed,
}

/// The host a window's session runs under: no studio around it, nothing to split into yet.
struct WindowHost;

impl Host for WindowHost {}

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
    /// The timer that draws the pill again when the provider's cache lapses; a newer one replaces (and ends) it.
    lapse: Option<Task<()>>,
    /// Ends the session when the app quits.
    _quitting: Subscription,
    input: Entity<TextareaState>,
    branch: Branch,
    /// The title the window was given last.
    title: String,
    settings: Entity<SettingsPage>,
    /// The window's own focus: a card's keys answer also where the key the owner clicked went with the card before.
    focus: FocusHandle,
    /// The Details slab's width as last laid out, px; its diff's lines are broken to it.
    details_width: f32,
    /// How much the pill says, by the page's width as last laid out.
    pill_fit: Fit,
    /// The rows of the diff in Details: for which question and how many cells they were made.
    diff_rows: Option<(u64, usize, Arc<[DiffRow]>)>,
    /// When a press on the question card began, where it may count: on the card, in a window already in front.
    pub(crate) pressed: Option<Instant>,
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
    let opening = Opening::main(WINDOW.0, WINDOW.1).title(GLUT);
    let mut options = opening.options(cx);
    if let Some(place) = Place::read(&home) {
        place.apply(&mut options, cx);
    }
    // As Schimmer's own `window::open`, which takes no place: gpui-kit's root is made after the view, so its ground is
    // cleared once this is done, before the first frame.
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        window.defer(cx, theme::clear_ground);
        cx.new(|cx| {
            let mut view = GlutWindow::new(home, runtime, window, cx);
            menus::bind(&cx.weak_entity(), cx);
            if let Some(folder) = folder {
                view.open_folder(folder, cx);
            }
            view
        })
    });
    cx.spawn(async move |cx| {
        if let Err(err) = opened.await {
            eprintln!("glut-gui: the window did not open: {err}");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

impl GlutWindow {
    fn new(home: PathBuf, runtime: Handle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| ChatInput::state(t().placeholder, window, cx));
        let projects = projects::list(&home);
        let settings = cx.new(|_| SettingsPage::new());
        // The tree's slab is drawn by the window: a pick or a fold draws it again.
        cx.observe(&settings, |_, _, cx| cx.notify()).detach();
        Self {
            home,
            runtime,
            page: PageKind::Conversation,
            stage: Stage::Picking {
                projects,
                refused: None,
            },
            started: 0,
            carry: None,
            lapse: None,
            _quitting: cx.on_app_quit(|view, _| {
                view.close();
                async {}
            }),
            input,
            branch: Branch::default(),
            title: GLUT.to_owned(),
            settings,
            focus: cx.focus_handle(),
            details_width: DETAILS_MIN,
            pill_fit: Fit::default(),
            diff_rows: None,
            pressed: None,
            active: window.is_window_active(),
            _activation: cx.observe_window_activation(window, |view, window, cx| {
                view.active = window.is_window_active();
                if view.active {
                    // A card stands for the owner from the moment the window is in front.
                    match &mut view.stage {
                        Stage::Talking(live) => {
                            if let Some(open) = live.asks.front_mut() {
                                open.settle.restart();
                            }
                        }
                        Stage::Trusting { settle, .. } => settle.restart(),
                        _ => {}
                    }
                    cx.dismiss_system_notification(ASK_NOTIFICATION).detach();
                }
                view.pressed = None;
                cx.notify();
            }),
            place: None,
            _placed: cx.observe_window_bounds(window, |view, window, cx| {
                view.place = Some(Place::of(window, cx));
            }),
            _appearance: cx.observe_window_appearance(window, |_, window, cx| {
                look::system_changed(window, cx);
            }),
        }
    }

    /// Starts a session in `folder` — checked first: Glut works in no system folder, nor the home folder itself.
    fn open_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        // From here on the folder where it really lies: trust is kept for, and judged by, that path.
        let folder = match glut::folders::check_working(&folder, &self.home, &[]) {
            Ok(folder) => folder,
            Err(reason) => {
                self.back_to_picker(Some(refused_folder(&reason)), cx);
                return;
            }
        };
        // The terminal's rules, asked first: what the project's own `.glut/` would add once trusted, where it may be.
        match untrusted_offers(&folder, &self.home) {
            Some(offered) => self.ask_trust(folder, offered, cx),
            None => self.start(folder, cx),
        }
    }

    /// Puts up the trust card of `folder`.
    fn ask_trust(&mut self, folder: PathBuf, offered: Vec<String>, cx: &mut Context<Self>) {
        self.leave(Stage::Trusting {
            folder,
            offered,
            settle: Settle::default(),
        });
        self.page = PageKind::Conversation;
        cx.notify();
    }

    /// A key of the trust card was clicked: it counts only as the question card's do.
    pub(crate) fn trust_clicked(&mut self, trusted: bool, cx: &mut Context<Self>) {
        let pressed = self.pressed.take();
        if let Stage::Trusting { settle, .. } = &self.stage
            && pressed.is_some_and(|at| settle.settled_at(at))
        {
            self.trust_answer(trusted, cx);
        }
    }

    /// The owner's answer on the trust card: trusted (kept in `~/.glut/trusted.json`, as `/trust on` keeps it) or not,
    /// the session then starts. What trust would add is read again first: changed meanwhile, the owner is asked anew.
    fn trust_answer(&mut self, trusted: bool, cx: &mut Context<Self>) {
        let Stage::Trusting {
            folder, offered, ..
        } = &self.stage
        else {
            return;
        };
        let folder = folder.clone();
        if trusted && let Some(now) = untrusted_offers(&folder, &self.home) {
            if now != *offered {
                self.ask_trust(folder, now, cx);
                return;
            }
            let kept = Trust::load(&self.home)
                .map_err(|err| err.to_string())
                .and_then(|mut trust| {
                    trust
                        .add(&self.home, &folder)
                        .map_err(|err| err.to_string())
                });
            if let Err(reason) = kept {
                self.leave(Stage::Failed(folder, reason));
                cx.notify();
                return;
            }
        }
        self.start(folder, cx);
    }

    /// Makes the session of `folder` on the runtime; the window waits on it.
    fn start(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.leave(Stage::Starting(folder.clone()));
        let started = self.started;
        self.page = PageKind::Conversation;
        let (reports, inbox) = mpsc::unbounded_channel();
        let sender = reports.clone();
        let built = self.runtime.spawn(async move {
            let mut launch = Launch::owner(folder, None, None);
            // The window is no terminal: no `!cmd`, and its projects are its own.
            launch.owner_shell = false;
            launch.projects = false;
            launch.screen = Screen::Window;
            session::build(launch, Arc::new(WindowHost), sender).await
        });
        cx.spawn(async move |this, cx| {
            let built = built.await.map_err(|err| err.to_string()).flatten();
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
        built: Result<(Parts, Engine), String>,
        reports: mpsc::UnboundedSender<Report>,
        inbox: mpsc::UnboundedReceiver<Report>,
        cx: &mut Context<Self>,
    ) {
        let folder = match &self.stage {
            Stage::Starting(folder) if started == self.started => folder.clone(),
            _ => return self.hand_back(built),
        };
        let (parts, engine) = match built {
            Ok(built) => built,
            Err(reason) => {
                self.stage = Stage::Failed(folder, reason);
                return cx.notify();
            }
        };
        // Again with the owner's read-deny list as the sandbox holds it: a folder it hides is no place to work.
        let deny_read = parts
            .config
            .sandbox
            .as_ref()
            .map(|sandbox| sandbox.deny_read.clone())
            .unwrap_or_default();
        if let Err(reason) = glut::folders::check_working(&folder, &parts.home, &deny_read) {
            self.hand_back((parts, engine));
            self.back_to_picker(Some(refused_folder(&reason)), cx);
            return;
        }
        let inbox: Inbox = Arc::new(tokio::sync::Mutex::new(inbox));
        let carried = Arc::clone(&inbox);
        self.carry = Some(cx.spawn(async move |this, cx| {
            loop {
                // The lock is held only while waiting here: the window's end takes what is left once this is gone.
                let report = carried.lock().await.recv().await;
                let Some(report) = report else { break };
                if this.update(cx, |view, cx| view.report(report, cx)).is_err() {
                    break;
                }
            }
        }));
        self.branch = Branch::default();
        self.stage = Stage::Talking(Box::new(Live::new(folder, parts, engine, reports, inbox)));
        cx.notify();
    }

    /// A session's parts the window no longer wants go back to the runtime, which ends them.
    fn hand_back<T: Send + 'static>(&self, what: T) {
        drop(self.runtime.spawn_blocking(move || drop(what)));
    }

    /// The window moves to `next`: a session there was ends — its turn called off, its parts handed back to the
    /// runtime —, and a session still being built is no longer wanted.
    fn leave(&mut self, next: Stage) {
        self.started += 1;
        self.carry = None;
        if let Stage::Talking(live) = std::mem::replace(&mut self.stage, next) {
            if let Some(cancel) = &live.cancel {
                cancel.cancel();
            }
            self.hand_back(live);
        }
    }

    /// Back to the project picker from a card.
    pub(crate) fn back_to_projects(&mut self, cx: &mut Context<Self>) {
        self.back_to_picker(None, cx);
    }

    /// Back to the project picker, saying why where a folder was refused.
    fn back_to_picker(&mut self, refused: Option<String>, cx: &mut Context<Self>) {
        let projects = projects::list(&self.home);
        self.leave(Stage::Picking { projects, refused });
        cx.notify();
    }

    /// The window goes: its place is kept first, for a turn may take its time to end.
    fn close(&mut self) {
        if let Some(place) = self.place.take()
            && let Err(reason) = place.save(&self.home)
        {
            eprintln!("glut-gui: {reason}");
        }
        self.end_session();
    }

    /// The app quits: the session ends here and now, its turn given its grace to end and the session kept.
    fn end_session(&mut self) {
        self.started += 1;
        self.carry = None;
        let left = std::mem::replace(&mut self.stage, Stage::Closed);
        if let Stage::Talking(live) = left
            && let Err(reason) = live.wind_down(&self.runtime)
        {
            eprintln!("glut-gui: {reason}");
        }
    }

    /// One report of the session; a turn that ended is kept on disk off the window's thread.
    fn report(&mut self, report: Report, cx: &mut Context<Self>) {
        let Stage::Talking(live) = &mut self.stage else {
            return;
        };
        let asked = live.asked;
        let ended = live.take(report);
        if live.asked > asked {
            // A question brings its page up: a card nobody sees would leave the turn waiting.
            if self.page != PageKind::Conversation {
                self.page = PageKind::Conversation;
                self.pressed = None;
            }
            // While the window is behind others the system says so, where the owner wants to be told (`/notify`): the
            // project and the kind of question, never the model's or a command's words — a lock screen shows them.
            let prefs = Prefs::load(&self.home);
            let choice = Choice::of(prefs.notify, prefs.notify_after, live.parts.notify);
            if !self.active
                && choice.tells_asks()
                && let Some(open) = live.asks.back()
            {
                let kind = notify::ask_kind(&open.request.tool);
                let project = text::clean(&project_name(&live.folder)).replace('\n', " ");
                cx.show_system_notification(SystemNotification {
                    tag: ASK_NOTIFICATION.into(),
                    title: t().notify_title.into(),
                    body: format!("{project} · {kind}").into(),
                    actions: Vec::new(),
                });
            }
        }
        if ended {
            // The pill's cache dot goes cold when the provider's cache lapses, with nothing else to draw it again.
            if let Some(until) = live.warm_until {
                // A hair past the lapse, so the pill finds it cold when it draws.
                let lapse = until.saturating_duration_since(Instant::now()) + LAPSE_MARGIN;
                self.lapse = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(lapse).await;
                    this.update(cx, |_, cx| cx.notify()).ok();
                }));
            }
            let save = live.keep();
            let saving = cx.background_spawn(async move { save.write() });
            cx.spawn(async move |this, cx| {
                if let Err(reason) = saving.await {
                    this.update(cx, |view, cx| {
                        if let Stage::Talking(live) = &mut view.stage {
                            live.talk.note(text::clean(&reason));
                            cx.notify();
                        }
                    })
                    .ok();
                }
            })
            .detach();
        }
        cx.notify();
    }

    /// The owner's message: a turn begins.
    fn send(&mut self, words: String, cx: &mut Context<Self>) {
        let Stage::Talking(live) = &mut self.stage else {
            return;
        };
        let Some((before, cancel)) = live.begin(&words) else {
            return;
        };
        // The turn starts its tasks on the runtime.
        let _inside = self.runtime.enter();
        session::turn(
            Arc::clone(&live.parts),
            live.engine.clone(),
            before,
            TurnInput::Message(words, Vec::new()),
            cancel,
            glut::Inbox::default(),
            live.reports(),
        );
        cx.notify();
    }

    /// The stop key: the turn under way is called off.
    fn stop(&mut self) {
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

    /// The system's dialog for a folder to work in.
    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        files::open(
            &Pick::folder().prompt(t().open_folder_prompt),
            cx,
            move |answer, cx| {
                let folder = match answer {
                    Ok(Some(paths)) => paths.into_iter().next(),
                    Ok(None) => None,
                    Err(err) => {
                        this.update(cx, |view, cx| {
                            // A dialog's word never ends a session: only the picker hears it.
                            if matches!(view.stage, Stage::Picking { .. }) {
                                view.back_to_picker(Some(text::clean(&err.to_string())), cx);
                            }
                        })
                        .ok();
                        return;
                    }
                };
                // Chosen while the picker still stands: a session started meanwhile is not left for it.
                if let Some(folder) = folder {
                    this.update(cx, |view, cx| {
                        if matches!(view.stage, Stage::Picking { .. }) {
                            view.open_folder(folder, cx);
                        }
                    })
                    .ok();
                }
            },
        );
    }

    /// The window's shell, its keys heard by a card first.
    fn keyed(&self, shell: Shell, cx: &mut Context<Self>) -> AnyElement {
        div()
            .size_full()
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::on_key))
            .child(shell)
            .into_any_element()
    }

    /// Goes to `page` by a key or the menu: only a session has pages.
    pub(crate) fn go(&mut self, page: PageKind, cx: &mut Context<Self>) {
        if matches!(self.stage, Stage::Talking(_)) {
            self.turn_to(page, cx);
        }
    }

    /// Shows another page. A question's card stands on the conversation's page alone: back there, it stands anew.
    fn turn_to(&mut self, page: PageKind, cx: &mut Context<Self>) {
        if self.page != page {
            self.page = page;
            self.pressed = None;
            if let Stage::Talking(live) = &mut self.stage
                && let Some(open) = live.asks.front_mut()
            {
                open.settle.restart();
            }
        }
        cx.notify();
    }

    /// A key of the question card was clicked: it answers only where the press began on the card after the card had
    /// settled, in a window already in front.
    pub(crate) fn clicked(&mut self, answer: Answer, cx: &mut Context<Self>) {
        let pressed = self.pressed.take();
        let Stage::Talking(live) = &mut self.stage else {
            return;
        };
        let Some(open) = live.asks.front() else {
            return;
        };
        if pressed.is_some_and(|at| open.settle.settled_at(at)) {
            live.answer(answer);
            cx.notify();
        }
    }

    /// A key while a card is on the page: plain keys are the card's — none reaches the input meanwhile —, and one
    /// answers only by the terminal's rules (`card_key`), in a window in front, once the card settled. On another page
    /// the question's card is not seen, so no key answers it.
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let settled = match &self.stage {
            Stage::Trusting { settle, .. } => settle.settled(),
            Stage::Talking(live) if self.page == PageKind::Conversation => {
                match live.asks.front() {
                    Some(open) => open.settle.settled(),
                    None => return,
                }
            }
            _ => return,
        };
        let pressed = card_key(event);
        if pressed == CardKey::Passes {
            return;
        }
        cx.stop_propagation();
        let CardKey::Plain(key) = pressed else {
            return;
        };
        if !settled || !window.is_window_active() {
            return;
        }
        match &mut self.stage {
            Stage::Trusting { .. } => match key {
                ask::Key::Char('y' | 'j') => self.trust_answer(true, cx),
                ask::Key::Char('n') => self.trust_answer(false, cx),
                ask::Key::Escape => self.back_to_projects(cx),
                ask::Key::Char(_) => {}
            },
            Stage::Talking(live) => {
                let scopes = live
                    .asks
                    .front()
                    .map_or(0, |open| open.request.scopes.len());
                if let Some(answer) = ask::answer_of(key, scopes) {
                    live.answer(answer);
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// Before a card is drawn: its time starts, and the window takes the keys where nothing in it has them — the key
    /// the owner clicked last went with its card. With no card left they go back to the input.
    fn stand_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let standing = match &mut self.stage {
            Stage::Trusting { settle, .. } => Some(settle),
            Stage::Talking(live) if self.page == PageKind::Conversation => {
                live.asks.front_mut().map(|open| &mut open.settle)
            }
            _ => None,
        };
        if let Some(settle) = standing {
            settle.shown();
            if !self.focus.contains_focused(window, cx) {
                self.focus.focus(window, cx);
            }
        } else if self.focus.is_focused(window) && matches!(self.stage, Stage::Talking(_)) {
            self.input.focus_handle(cx).focus(window, cx);
        }
    }

    /// The Details slab of the first open question, where it shows something: an edit's change, the plan, Glut's own
    /// file.
    fn details(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.page != PageKind::Conversation {
            return None;
        }
        let Stage::Talking(live) = &self.stage else {
            return None;
        };
        let open = live.asks.front()?;
        let shown = open.details.as_ref()?;
        let mono = mono_of(cx);
        let rows = match shown {
            Details::Change { pieces, .. } => {
                let size = rems(DIFF_CODE_REMS).to_pixels(window.rem_size());
                let font = window.text_system().resolve_font(&font(mono.clone()));
                let advance = window
                    .text_system()
                    .ch_advance(font, size)
                    .map_or(f32::from(size) * CELL_GUESS, f32::from);
                let cells = card::code_cells(pieces, self.details_width, advance);
                match &self.diff_rows {
                    Some((number, made, rows)) if (*number, *made) == (open.number, cells) => {
                        Arc::clone(rows)
                    }
                    _ => {
                        let rows = card::rows(pieces, cells);
                        self.diff_rows = Some((open.number, cells, Arc::clone(&rows)));
                        rows
                    }
                }
            }
            Details::Whole { .. } => Arc::new([]),
        };
        let content = card::details(open.number, shown, rows, &Palette::of(cx), &mono);
        let view = cx.entity().downgrade();
        let drawn = self.details_width;
        let measure = canvas(
            move |bounds, _, cx| {
                let width = f32::from(bounds.size.width);
                if (width - drawn).abs() >= 1. {
                    // After this frame: a change told while it is drawn would be lost.
                    cx.defer(move |cx| {
                        view.update(cx, |view, cx| {
                            view.details_width = width;
                            cx.notify();
                        })
                        .ok();
                    });
                }
            },
            |_, (), _, _| {},
        );
        Some(
            div()
                .relative()
                .size_full()
                .child(content)
                .child(measure.absolute().inset_0())
                .into_any_element(),
        )
    }

    /// What the pill shows now; `None` without a session.
    fn pill(&mut self) -> Option<Pill> {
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
        let spend = match (live.kept.cost, live.engine.plan) {
            (Some(dollars), _) => Some(Spend::Cost(pill::cost(dollars))),
            (None, Some(plan)) => Some(Spend::Plan(tr!(plan_footer, name = plan.name))),
            (None, None) => None,
        };
        let branch = self.branch.name(&live.folder).map(text::clean);
        Some(Pill {
            mode,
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
        })
    }

    /// Measures the page, so the pill fits it: an empty element as wide as the page.
    fn measured_page(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        let drawn = self.pill_fit;
        canvas(
            move |bounds, _, cx| {
                let fit = Fit::of(f32::from(bounds.size.width));
                if fit != drawn {
                    // After this frame: a change told while it is drawn would be lost.
                    cx.defer(move |cx| {
                        view.update(cx, |view, cx| {
                            view.pill_fit = fit;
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
            Stage::Talking(live) => fill(
                t().window_title,
                &[("project", &project_name(&live.folder))],
            ),
            Stage::Starting(folder) | Stage::Failed(folder, _) | Stage::Trusting { folder, .. } => {
                fill(t().window_title, &[("project", &project_name(folder))])
            }
            Stage::Picking { .. } | Stage::Closed => GLUT.to_owned(),
        }
    }

    fn rail(&self, cx: &mut Context<Self>) -> Rail {
        let this = cx.entity().downgrade();
        let texts = t();
        let page = |kind: PageKind| {
            let this = this.clone();
            let (icon, label) = match kind {
                PageKind::Conversation => (IconName::MessageSquare, texts.page_conversation),
                PageKind::Sessions => (IconName::List, texts.page_sessions),
                PageKind::Changes => (IconName::FileDiff, texts.page_changes),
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
        let busy = matches!(&self.stage, Stage::Talking(live) if live.cancel.is_some());
        let back: Go = Rc::new(move |_, cx: &mut App| {
            this.update(cx, |view, cx| view.back_to_picker(None, cx))
                .ok();
        });
        let projects =
            RailKey::new("projects", IconName::FolderOpen, texts.projects_key, back).disabled(busy);
        // The page apart counts after the work's.
        let chosen = WORK
            .iter()
            .position(|kind| *kind == self.page)
            .unwrap_or(WORK.len());
        Rail::new()
            .pages(pages)
            .apart(settings)
            .chosen(chosen)
            .keys([projects])
            .folded(Some(look::now(cx).rail_folded))
            .on_fold(|folded, _, cx| look::set_rail_folded(folded, cx))
    }

    fn picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let Stage::Picking { projects, refused } = &self.stage else {
            return div().into_any_element();
        };
        let texts = t();
        let quiet = Palette::of(cx).quiet;
        let this = cx.entity().downgrade();
        let open = {
            let this = this.clone();
            Key::new("open-folder", texts.open_folder)
                .primary()
                .on_click(move |_, _, cx| {
                    this.update(cx, |view, cx| view.pick_folder(cx)).ok();
                })
        };
        let rows = projects.iter().enumerate().map(|(index, project)| {
            let this = this.clone();
            let folder = project.folder.clone();
            let label = format!(
                "{} — {}",
                text::clean(&project.name()),
                text::clean(&projects::shown_path(&project.folder, &self.home))
            );
            Key::new(("project", index), label)
                .quiet()
                .on_click(move |_, _, cx| {
                    let folder = folder.clone();
                    this.update(cx, |view, cx| view.open_folder(folder, cx))
                        .ok();
                })
                .into_any_element()
        });
        let list = v_flex()
            .gap(px(4.))
            .items_start()
            .when(projects.is_empty(), |list| {
                list.child(div().text_color(quiet).child(texts.projects_none))
            })
            .children(rows);
        v_flex()
            .size_full()
            .p(px(PAD))
            .gap(px(GAP))
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(texts.projects_title),
            )
            .child(div().text_color(quiet).child(texts.projects_intro))
            .when_some(refused.clone(), |page, refused| {
                page.child(div().child(refused))
            })
            .child(h_flex().child(open))
            .child(div().flex_1().min_h_0().child(ScrollArea::new(
                "projects",
                texts.projects_title,
                list,
            )))
            .into_any_element()
    }

    fn conversation(&self, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let live = match &self.stage {
            Stage::Talking(live) => live,
            Stage::Starting(_) => return self.waypoint(texts.starting.to_owned(), cx),
            Stage::Trusting {
                folder, offered, ..
            } => {
                let view = cx.entity().downgrade();
                let card = card::trust(
                    &text::clean(&project_name(folder)),
                    &text::clean(&folder.display().to_string()),
                    offered,
                    view,
                    &Palette::of(cx),
                    &mono_of(cx),
                );
                return centred_card(card);
            }
            Stage::Failed(_, reason) => {
                let said = fill(texts.start_failed, &[("reason", &text::clean(reason))]);
                return self.waypoint(said, cx);
            }
            Stage::Picking { .. } | Stage::Closed => return self.picker(cx),
        };
        let busy = live.cancel.is_some();
        let last = live.talk.said.len().saturating_sub(1);
        let quiet = Palette::of(cx).quiet;
        let mut messages: Vec<ChatMessage> = live
            .talk
            .said
            .iter()
            .enumerate()
            .map(|(index, said)| match said {
                Said::Mine(words) => ChatMessage::mine(("said", index), texts.you, words.clone()),
                Said::Answer { text, calls } => {
                    ChatMessage::theirs(("said", index), GLUT, text.clone())
                        .when(!calls.is_empty(), |message| {
                            message.under(calls_list(calls, quiet))
                        })
                        .when(busy && index == last, |message| {
                            message.writing(texts.writing)
                        })
                }
                Said::Note(note) => ChatMessage::theirs(("said", index), GLUT, escaped(note)),
            })
            .collect();
        // Sent, and nothing come yet: the answer is being written.
        if busy && !matches!(live.talk.said.last(), Some(Said::Answer { .. })) {
            messages.push(ChatMessage::theirs("writing", GLUT, "").writing(texts.writing));
        }
        let mut log = ChatLog::new("log", texts.history).messages(messages);
        if !busy && let Some(answer) = live.talk.last_answer() {
            log = log.announce(format!("{GLUT}: {answer}"));
        }
        let this = cx.entity().downgrade();
        let mono = mono_of(cx);
        let card = live
            .asks
            .front()
            .map(|open| card::card(open, this.clone(), &Palette::of(cx), &mono));
        let stop = this.clone();
        let input = ChatInput::new(
            "message",
            &self.input,
            texts.message,
            texts.send,
            texts.stop,
        )
        .busy(busy)
        .on_send(move |words, _, cx| {
            this.update(cx, |view, cx| view.send(words.to_string(), cx))
                .ok();
        })
        .on_stop(move |_, cx| {
            stop.update(cx, |view, _| view.stop()).ok();
        });
        v_flex()
            .size_full()
            .p(px(PAD))
            .pb(px(PILL_ROOM))
            .gap(px(GAP))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(ScrollArea::new("chat", texts.history, log).follow_end(texts.to_latest)),
            )
            .when_some(card, |page, card| page.child(card))
            .child(input)
            .into_any_element()
    }

    /// A line of where the session stands — starting, or why it did not —, with the way back to the projects.
    fn waypoint(&self, said: String, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(GAP))
            .p(px(PAD))
            .child(said)
            .child(
                Key::new("back-to-projects", t().projects_key).on_click(move |_, _, cx| {
                    this.update(cx, |view, cx| view.back_to_picker(None, cx))
                        .ok();
                }),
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
            .tooltip(tip(texts.pill_mode))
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
        let least = self.pill_fit == Fit::Least;
        // What a narrow page cuts stands whole in the tip.
        let whole: Vec<&str> = [pill.provider.as_str(), pill.model.as_str()]
            .into_iter()
            .chain(pill.effort.as_deref())
            .collect();
        let model_tip = format!("{}: {}", texts.pill_model, whole.join(" · "));
        let model = pill_part("pill-model", Some(IconName::Bot), model_tip)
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
        let context = pill.context.map(|context| {
            pill_part("pill-context", Some(IconName::ChartPie), texts.pill_context)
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
            Spend::Cost(cost) => pill_part("pill-cost", None, texts.pill_cost).child(cost),
            Spend::Plan(plan) => pill_part("pill-cost", None, texts.pill_plan).child(plan),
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
            .when_some(keychain, |row, keychain| row.child(keychain))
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
    }
}

impl Render for GlutWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.wanted_title();
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
        self.stand_card(window, cx);
        if !matches!(self.stage, Stage::Talking(_)) {
            let content = self.conversation(cx);
            let shell = Shell::new("glut").slab(Slab::new("projects", content));
            return self.keyed(shell, cx);
        }
        let content = match self.page {
            PageKind::Conversation => self.conversation(cx),
            PageKind::Sessions | PageKind::Changes => centred(t().later_page),
            PageKind::Settings => self.settings.clone().into_any_element(),
        };
        let content = div()
            .relative()
            .size_full()
            .child(content)
            .child(self.measured_page(cx));
        // A shell of its own for a session: Schimmer reads the rail's fold when a shell first draws, and the picker's
        // shell has no rail.
        let mut shell = Shell::new("glut-session").rail(self.rail(cx));
        if self.page == PageKind::Settings {
            shell = shell.slab(SettingsPage::side(&self.settings, cx));
        }
        shell = shell.slab(Slab::new(page_slab(self.page), content).grow(1.));
        // Beside the conversation, what the open question is about.
        if let Some(details) = self.details(window, cx) {
            shell = shell.slab(
                Slab::new("details", details)
                    .min(DETAILS_MIN)
                    .yields(t().details, IconName::FileDiff),
            );
        }
        if let Some(pill) = self.pill() {
            // Over the middle of the page's foot, going where the page goes as the rail folds.
            let float = Float::new("pill", self.pill_element(pill, cx))
                .anchor(Anchor::Bottom)
                .over_slab(page_slab(self.page));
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

/// The slab a page stands on, by name: the pill floats over it.
fn page_slab(page: PageKind) -> SharedString {
    SharedString::from(format!("page-{page:?}"))
}

/// What a key is to an open question's card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CardKey {
    /// One of the window's own shortcuts (⌘, ⌃, ⌥, fn): not the card's.
    Passes,
    /// Kept from the input, answering nothing: held down, shifted, or no key of a letter's kind.
    Kept,
    /// A plain press that may answer.
    Plain(ask::Key),
}

/// Reads a key for the card by the terminal's rules: plain keys only, no key held down.
fn card_key(event: &KeyDownEvent) -> CardKey {
    let held = &event.keystroke.modifiers;
    if held.control || held.alt || held.platform || held.function {
        return CardKey::Passes;
    }
    if event.is_held || held.shift {
        return CardKey::Kept;
    }
    let key = event.keystroke.key.as_str();
    let mut chars = key.chars();
    match (key, chars.next(), chars.next()) {
        ("escape", _, _) => CardKey::Plain(ask::Key::Escape),
        (_, Some(c), None) => CardKey::Plain(ask::Key::Char(c)),
        _ => CardKey::Kept,
    }
}

/// What trusting `folder` would add, cleaned — `None` where nothing waits for the owner's word: trusted already,
/// nothing its `.glut/` brings, or a folder that may never be trusted (the home, the root, a shared one), whose
/// session says so itself.
fn untrusted_offers(folder: &Path, home: &Path) -> Option<Vec<String>> {
    let trust = Trust::load(home).ok()?;
    if trust.trusts(folder, home) || glut::cli::trust::may_trust(folder, home).is_err() {
        return None;
    }
    let offered = glut::cli::trust::offered(folder).ok()?;
    (!offered.is_empty()).then(|| offered.iter().map(|line| text::clean(line)).collect())
}

/// The theme's monospaced family: a command and a file read as in the terminal.
fn mono_of(cx: &App) -> SharedString {
    cx.theme().mono_font_family.clone()
}

/// A card in the middle of the page.
fn centred_card(card: AnyElement) -> AnyElement {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .p(px(PAD))
        .child(div().max_w(px(TRUST_WIDTH)).child(card))
        .into_any_element()
}

/// Why a folder is no place to work, as the picker says it.
fn refused_folder(reason: &str) -> String {
    fill(t().folder_refused, &[("reason", &text::clean(reason))])
}

/// A folder's name, as the title and the picker show it.
fn project_name(folder: &Path) -> String {
    text::clean(&folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    ))
}

/// One line in the middle of a page.
fn centred(words: impl Into<SharedString>) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .p(px(PAD))
        .child(words.into())
        .into_any_element()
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

/// A name in the pill, cut where it is long.
fn pill_name(name: String) -> Div {
    div().max_w(px(PILL_NAME)).truncate().child(name)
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

/// The calls under an answer: a sign of how far each came, its tool and what it is about.
fn calls_list(calls: &[Call], quiet: Hsla) -> impl IntoElement {
    v_flex()
        .gap(px(2.))
        .text_sm()
        .text_color(quiet)
        .children(calls.iter().map(|call| {
            let sign = match call.state {
                CallState::Running => "…",
                CallState::Done => "✓",
                CallState::Failed => "✕",
                CallState::Refused => "⊘",
            };
            h_flex()
                .gap(px(6.))
                .child(sign)
                .child(SharedString::from(call.name.clone()))
                .child(SharedString::from(call.target.clone()))
                .when_some(call.refused.clone(), |row, reason| {
                    row.child(SharedString::from(format!("— {reason}")))
                })
        }))
}

/// A note of Glut's as Markdown that shows it as written: its own marks are not Markdown's, and an address in it is
/// no link (`:` escaped).
fn escaped(note: &str) -> String {
    let mut out = String::with_capacity(note.len());
    for c in note.chars() {
        if matches!(
            c,
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '!' | '|' | '~' | ':'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's own `test` attribute would come with it.
    use std::path::Path;

    use glut_app::ask;
    use gpui_kit::{KeyDownEvent, Keystroke};

    use super::{CardKey, card_key, escaped, project_name};

    fn press(keys: &'static str, is_held: bool) -> CardKey {
        card_key(&KeyDownEvent {
            keystroke: Keystroke::parse(keys).expect("a keystroke"),
            is_held,
            prefer_character_input: false,
        })
    }

    #[test]
    fn only_a_plain_single_press_may_answer_the_card() {
        assert_eq!(press("y", false), CardKey::Plain(ask::Key::Char('y')));
        assert_eq!(press("escape", false), CardKey::Plain(ask::Key::Escape));
        assert_eq!(press("y", true), CardKey::Kept, "held down");
        assert_eq!(press("shift-y", false), CardKey::Kept);
        assert_eq!(press("enter", false), CardKey::Kept);
        assert_eq!(press("cmd-y", false), CardKey::Passes);
        assert_eq!(press("ctrl-n", false), CardKey::Passes);
    }

    #[test]
    fn a_note_shows_its_marks_as_written() {
        assert_eq!(escaped("a *b* [c](d)"), r"a \*b\* \[c\](d)");
        assert_eq!(escaped("see https://x.y"), r"see https\://x.y");
    }

    #[test]
    fn a_project_is_named_by_its_folder() {
        assert_eq!(project_name(Path::new("/x/Glut")), "Glut");
        assert_eq!(project_name(Path::new("/")), "/");
    }
}

/// The cards' guard in a real window of GPUI's: what is pressed and clicked there, and what it answers.
#[cfg(test)]
mod card_tests {
    use std::path::{Path, PathBuf};

    use glut::permissions::Answer;
    use glut::permissions::settings::Trust;
    use glut_app::ask::SETTLE;
    use glut_app::session::Report;
    use gpui_kit::{
        AppContext as _, Entity, Modifiers, TestAppContext, VisualTestContext, WindowOptions,
    };
    use tokio::sync::oneshot::Receiver;

    use super::{GlutWindow, Opening, PageKind, Place, Stage, WINDOW};
    use crate::live::tests::{asked, live};

    struct Opened<'a> {
        view: Entity<GlutWindow>,
        visual: &'a mut VisualTestContext,
        _runtime: tokio::runtime::Runtime,
    }

    impl Opened<'_> {
        fn with(home: PathBuf, cx: &mut TestAppContext) -> Opened<'_> {
            // Never driven: a session the window starts is not made, so no test reaches the owner's home.
            let runtime = tokio::runtime::Builder::new_current_thread()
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
                _runtime: runtime,
            }
        }

        fn talking(cx: &mut TestAppContext) -> Opened<'_> {
            let opened = Self::with(scratch("talking"), cx);
            opened.view.update(opened.visual, |view, cx| {
                view.stage = Stage::Talking(Box::new(live()));
                cx.notify();
            });
            opened.visual.run_until_parked();
            opened
        }

        fn ask(&mut self, target: &str) -> Receiver<Answer> {
            let (request, answer, reply) = asked("bash", target);
            self.view.update(self.visual, |view, cx| {
                view.report(Report::Ask(request, reply), cx);
            });
            self.visual.run_until_parked();
            answer
        }

        fn click_once(&mut self) {
            let key = self
                .visual
                .debug_bounds("ask-once")
                .expect("the card's key");
            self.visual
                .simulate_click(key.center(), Modifiers::default());
        }

        fn typed(&mut self) -> String {
            self.view.read_with(self.visual, |view, cx| {
                view.input.read(cx).value().to_string()
            })
        }
    }

    fn settle() {
        std::thread::sleep(SETTLE + std::time::Duration::from_millis(30));
    }

    fn scratch(name: &str) -> PathBuf {
        let home =
            std::env::temp_dir().join(format!("glut-gui-card-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&home).expect("a scratch home");
        home.canonicalize().expect("a real folder")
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
        assert_eq!(answer.try_recv().ok(), Some(Answer::Allow));
        assert_eq!(opened.typed(), "");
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
            PageKind::Sessions,
            PageKind::Conversation,
        ] {
            opened.visual.simulate_keystrokes(crate::menus::keys(page));
            let shown = opened.view.read_with(opened.visual, |view, _| view.page);
            assert_eq!(shown, page);
        }
        // Without a session there are no pages to go to.
        opened.view.update(opened.visual, |view, cx| {
            view.back_to_picker(None, cx);
            view.go(PageKind::Settings, cx);
            assert_eq!(view.page, PageKind::Conversation);
        });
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
}
