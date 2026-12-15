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

use glut::permissions::Mode;
use glut_app::branch::Branch;
use glut_app::host::{Host, Launch, Screen};
use glut_app::meter::{self, Near};
use glut_app::session::{self, Engine, Parts, Report, TurnInput};
use glut_app::{projects, text, tr};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::TextareaState;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::files::{self, Pick};
use schimmer::parts::{ChatInput, ChatLog, ChatMessage, Key, ScrollArea, tip};
use schimmer::shell::{Anchor, Float, Go, Page, Palette, Rail, RailKey, Shell, Slab};
use schimmer::window::{self, Opening};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use crate::live::{Inbox, Live};
use crate::pill::{self, Pill, Spend};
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
/// The context meter's width, px.
const PILL_METER: f32 = 36.;
/// Whether the rail starts folded to its signs (the owner's choice while the window is tested, 2026-12-15; the
/// settings page will keep it).
const RAIL_FOLDED: bool = true;
/// The name over the model's answers.
const GLUT: &str = "Glut";

/// The rail's pages, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PageKind {
    Conversation,
    Sessions,
    Changes,
    Settings,
}

const PAGES: [PageKind; 4] = [
    PageKind::Conversation,
    PageKind::Sessions,
    PageKind::Changes,
    PageKind::Settings,
];

/// Where the window stands.
enum Stage {
    /// No project yet: the picker, and why the last folder was refused.
    Picking {
        projects: Vec<projects::Project>,
        refused: Option<String>,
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
    /// Whether the rail shows its signs alone.
    rail_folded: bool,
}

/// Opens Glut's window — on `folder` straight away where one is named.
pub fn open(home: PathBuf, runtime: Handle, folder: Option<PathBuf>, cx: &mut App) {
    let opening = Opening::main(WINDOW.0, WINDOW.1).title(GLUT);
    let opened = window::open(&opening, cx, move |window, cx| {
        cx.new(|cx| {
            let mut view = GlutWindow::new(home, runtime, window, cx);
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
                view.end_session();
                async {}
            }),
            input,
            branch: Branch::default(),
            title: GLUT.to_owned(),
            rail_folded: RAIL_FOLDED,
        }
    }

    /// Starts a session in `folder` — checked first: Glut works in no system folder, nor the home folder itself.
    fn open_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        if let Err(reason) = glut::folders::check_working(&folder, &self.home, &[]) {
            self.back_to_picker(Some(refused_folder(&reason)), cx);
            return;
        }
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

    /// Back to the project picker, saying why where a folder was refused.
    fn back_to_picker(&mut self, refused: Option<String>, cx: &mut Context<Self>) {
        let projects = projects::list(&self.home);
        self.leave(Stage::Picking { projects, refused });
        cx.notify();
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
        if live.take(report) {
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

    /// The window's title: the project's name while a session runs.
    fn wanted_title(&self) -> String {
        match &self.stage {
            Stage::Talking(live) => fill(
                t().window_title,
                &[("project", &project_name(&live.folder))],
            ),
            Stage::Starting(folder) | Stage::Failed(folder, _) => {
                fill(t().window_title, &[("project", &project_name(folder))])
            }
            Stage::Picking { .. } | Stage::Closed => GLUT.to_owned(),
        }
    }

    fn rail(&self, cx: &mut Context<Self>) -> Rail {
        let this = cx.entity().downgrade();
        let texts = t();
        let pages = PAGES.map(|kind| {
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
                    this.update(cx, |view, cx| {
                        view.page = kind;
                        cx.notify();
                    })
                    .ok();
                }),
            )
        });
        let busy = matches!(&self.stage, Stage::Talking(live) if live.cancel.is_some());
        let back: Go = Rc::new(move |_, cx: &mut App| {
            this.update(cx, |view, cx| view.back_to_picker(None, cx))
                .ok();
        });
        let projects =
            RailKey::new("projects", IconName::FolderOpen, texts.projects_key, back).disabled(busy);
        let chosen = PAGES
            .iter()
            .position(|kind| *kind == self.page)
            .unwrap_or(0);
        let folding = cx.entity().downgrade();
        Rail::new()
            .pages(pages)
            .chosen(chosen)
            .keys([projects])
            .folded(Some(self.rail_folded))
            .on_fold(move |folded, _, cx| {
                folding
                    .update(cx, |view, cx| {
                        view.rail_folded = folded;
                        cx.notify();
                    })
                    .ok();
            })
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
        let model = pill_part("pill-model", Some(IconName::Bot), texts.pill_model)
            .child(pill.provider)
            .child(div().text_color(p.ink).child(pill.model))
            .when_some(pill.effort, |part, effort| part.child(effort));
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
                .when_some(pill.share, |part, share| {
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
        let spend = pill.spend.map(|spend| match spend {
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
            .when_some(pill.rate, |row, rate| {
                row.child(seam())
                    .child(pill_part("pill-rate", None, texts.pill_rate).child(rate))
            })
            .when_some(spend, |row, spend| row.child(seam()).child(spend))
            .when_some(pill.branch, |row, branch| {
                row.child(seam()).child(
                    pill_part("pill-branch", Some(IconName::GitBranch), texts.pill_branch)
                        .child(branch),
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
        if !matches!(self.stage, Stage::Talking(_)) {
            let content = self.conversation(cx);
            return Shell::new("glut").slab(Slab::new("projects", content));
        }
        let content = match self.page {
            PageKind::Conversation => self.conversation(cx),
            PageKind::Sessions | PageKind::Changes | PageKind::Settings => centred(t().later_page),
        };
        // A shell of its own for a session: Schimmer reads the rail's fold when a shell first draws, and the picker's
        // shell has no rail.
        let mut shell = Shell::new("glut-session")
            .rail(self.rail(cx))
            .slab(Slab::new(page_slab(self.page), content));
        if let Some(pill) = self.pill() {
            // Over the middle of the page's foot, going where the page goes as the rail folds.
            let float = Float::new("pill", self.pill_element(pill, cx))
                .anchor(Anchor::Bottom)
                .over_slab(page_slab(self.page));
            shell = shell.float(float);
        }
        shell
    }
}

impl Drop for GlutWindow {
    /// The window went without the app quitting: the session ends as at a quit.
    fn drop(&mut self) {
        self.end_session();
    }
}

/// The slab a page stands on, by name: the pill floats over it.
fn page_slab(page: PageKind) -> SharedString {
    SharedString::from(format!("page-{page:?}"))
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
fn pill_part(id: &'static str, icon: Option<IconName>, tip_text: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(5.))
        .when_some(icon, |part, icon| part.child(Icon::new(icon).xsmall()))
        .tooltip(tip(tip_text))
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

    use super::{escaped, project_name};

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
