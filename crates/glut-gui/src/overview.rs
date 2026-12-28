//! The overview beside the conversation: the plan with the task list, the project's to-dos, the session's agents, what
//! the gate let through and what the session used — what the terminal keeps in its side panel. Here is how it is drawn,
//! and what it keeps while the window is open; what its keys do is the window's (`window/overview.rs`).

mod crew;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use glut::permissions::Gate;
use glut_app::meter::{self, Near, Turn, cached_share};
use glut_app::text::{self, Tone, tokens};
use glut_app::todos::{Failure, Kind, MAX_STEPS, Row as TodoRow, STEP_COLUMNS, Todos};
use glut_app::watch::{Guard, Host, Seen, Verdict, shown_reason};
use glut_app::{plan, said, tr};
use gpui_kit::assets::IconName;
use gpui_kit::base::{Checkbox, CheckboxState};
use gpui_kit::component::input::InputState;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{
    Card, CopyKey, EmptyState, Facts, Key, Notice, NoticeTone, Progress, ScrollArea,
    SectionHeading, Spinner, Tabs, TextField, grown, words,
};

pub use self::crew::{At, Crew, Mate, One, Said, Sent, Who, about, runs_on, stands, stands_as};
use crate::file::OpenFile;
use crate::live::Live;
use crate::row::{ROW_GAP, ROW_PAD_Y, Row};
use crate::steps::{BAR_ROOM, Drawing, agent_facts, asked, doing, tasks_title, verb_of};
use crate::talk::{Call, CallState, Place, Talk};
use crate::texts::{Texts, fill};
use crate::window::{GlutWindow, foot_room};

/// The room under what it shows, and between its parts, px.
const PAD: f32 = 16.;
const GAP: f32 = 12.;
/// The room inside one of its cards, and the card's corner, px.
const CARD_PAD: f32 = 14.;
const CARD_CORNER: f32 = 14.;
/// How far a quiet key's words stand in it, px: its words begin where the others under it do.
const KEY_IN: f32 = 10.;
/// The room between a heading's rows, px.
const LINE_GAP: f32 = 8.;
/// The column of what a fact is about, px.
const TERMS: f32 = 132.;
/// How far each step of the to-dos' list stands in, px; the box before one, and its corner.
const STEP: f32 = 20.;
const BOX: f32 = 18.;
const BOX_CORNER: f32 = 5.;
/// How far a sign stands below the top of its words, px: beside their first line, however many they are.
const SIGN_DOWN: f32 = 3.;
/// How wide the mark is where Glut sums up by itself, and how far the bar's room reaches over it, px.
const MARK: f32 = 2.;
const MARK_OVER: f32 = 4.;
/// How many of a long list show before the owner asks for all of it.
const FEW: usize = 8;
/// The most turns shown.
const TURNS: usize = 8;
/// The most characters of what a judgement was about.
const TARGET_CHARS: usize = 400;
/// The most of a judgement's line the name of the tool takes: what it was about is to be seen beside it.
const TOOL_SHARE: f32 = 0.5;
/// The lines what it was about takes at most.
const TARGET_LINES: usize = 2;

/// What the overview shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Plan,
    Todos,
    Agents,
    Gate,
    Usage,
}

impl Tab {
    pub const ALL: [Self; 5] = [
        Self::Plan,
        Self::Todos,
        Self::Agents,
        Self::Gate,
        Self::Usage,
    ];

    /// Its name in `~/.glut/gui.json`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::Todos => "todos",
            Self::Agents => "agents",
            Self::Gate => "gate",
            Self::Usage => "usage",
        }
    }

    /// The tab kept as `key`.
    pub fn kept_as(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.key() == key)
    }

    pub fn name(self, texts: &'static Texts) -> &'static str {
        match self {
            Self::Plan => texts.step_plan,
            Self::Todos => texts.overview_todos,
            Self::Agents => texts.overview_agents,
            Self::Gate => texts.overview_gate,
            Self::Usage => texts.overview_usage,
        }
    }

    fn at(self) -> usize {
        self as usize
    }
}

/// What the overview keeps while the window is open.
pub struct Overview {
    /// The owner opened it where there is no room beside the conversation: it stands in its place.
    pub called: bool,
    /// The session it shows; the rest is this one's.
    pub session: String,
    /// The agent whose steps it shows, from the session's own down, and its call's id: a conversation gone back in may
    /// have another at that place.
    pub agent: Option<(Vec<Place>, String)>,
    /// The file that stands in its place, and what reads one, the last that was asked for alone.
    pub file: Option<OpenFile>,
    pub reads: Option<Task<()>>,
    /// The long lists shown whole.
    pub whole: HashSet<&'static str>,
    /// How far each tab is scrolled, and the agent's steps.
    scrolls: [ScrollHandle; Tab::ALL.len()],
    pub steps: ScrollHandle,
    pub todos: Todos,
    /// The field for a new to-do.
    pub item: Entity<InputState>,
    /// Why the last change of the to-dos did not come about.
    pub fault: Option<String>,
    /// The guides of the session that are too long.
    pub guides: Vec<String>,
    /// Its own focus: whether the keys are in it.
    pub focus: FocusHandle,
    /// The keys were in it as the last frame was drawn.
    pub had_keys: bool,
    /// The press of the mouse under way began while the owner wrote a message: they go on with it after.
    pub from_message: bool,
    /// The question that stood in the last frame, and whether it came while the owner wrote a to-do: then the overview
    /// keeps its room, with the field in it, as long as that question stands.
    pub asked: Option<u64>,
    pub held: bool,
    /// The folder whose to-dos the field is for, and what stood in it for others: nothing written for one project
    /// becomes another's.
    pub folder: Option<PathBuf>,
    pub drafts: HashMap<PathBuf, String>,
}

impl Overview {
    /// Whether a to-do was begun that stands in no file yet, for this project or another.
    pub fn holds_words(&self, cx: &App) -> bool {
        let words = |written: &str| !written.trim().is_empty();
        words(&self.item.read(cx).value()) || self.drafts.values().any(|draft| words(draft))
    }

    pub fn new(item: Entity<InputState>, focus: FocusHandle) -> Self {
        Self {
            called: false,
            session: String::new(),
            agent: None,
            file: None,
            reads: None,
            whole: HashSet::new(),
            scrolls: Default::default(),
            steps: ScrollHandle::new(),
            todos: Todos::default(),
            item,
            fault: None,
            guides: Vec::new(),
            focus,
            had_keys: false,
            from_message: false,
            asked: None,
            held: false,
            folder: None,
            drafts: HashMap::new(),
        }
    }

    /// How far the content of `tab` is scrolled.
    pub fn scroll(&self, tab: Tab) -> &ScrollHandle {
        if tab == Tab::Agents && self.agent.is_some() {
            &self.steps
        } else {
            &self.scrolls[tab.at()]
        }
    }

    /// The agent looked into, where it stands in `talk` still; else back to all of them.
    pub fn keep_agent(&mut self, talk: &Talk) {
        self.agent = self
            .agent
            .take()
            .filter(|(path, id)| talk.agent(path).is_some_and(|call| call.id == *id));
    }

    /// Another session's: nothing of the last one stays, nor does it stand before the new one's conversation.
    pub fn of(&mut self, session: &str) {
        if self.session == session {
            return;
        }
        *self = Self {
            session: session.to_owned(),
            had_keys: self.had_keys,
            folder: self.folder.take(),
            drafts: std::mem::take(&mut self.drafts),
            ..Self::new(self.item.clone(), self.focus.clone())
        };
    }
}

/// The overview as it is drawn.
pub struct Sheet<'a> {
    pub drawing: &'a Drawing<'a>,
    pub live: &'a Live,
    pub state: &'a Overview,
    /// Whom it works beside, and what went between them.
    pub crew: &'a Crew<'a>,
    pub said: &'a Said,
    pub tab: Tab,
    /// It stands in the conversation's place: a key closes it.
    pub covers: bool,
    /// How far it stands in, px: clear of the tab at the slab's edge, which grows with the words.
    pub inset: f32,
}

impl Sheet<'_> {
    fn texts(&self) -> &'static Texts {
        self.drawing.texts
    }

    /// The tabs, and the chosen one's content.
    pub fn draw(&self, cx: &mut Context<GlutWindow>) -> AnyElement {
        let texts = self.texts();
        let agent = self.state.agent.as_ref();
        let agent = agent.and_then(|(path, _)| self.live.talk.agent(path));
        let content = match self.tab {
            Tab::Plan => self.plan(),
            Tab::Todos => self.todos(cx),
            Tab::Agents => match agent {
                Some(call) => self.agent(call, cx),
                None => self.agents(cx),
            },
            Tab::Gate => self.gate(cx),
            Tab::Usage => self.usage(cx),
        };
        let steps = self.tab == Tab::Agents && agent.is_some();
        let scroll = self.state.scroll(self.tab);
        let area = ScrollArea::new(
            SharedString::from(format!(
                "overview-{}{}",
                self.tab.key(),
                if steps { "-steps" } else { "" }
            )),
            self.tab.name(texts),
            div()
                .w_full()
                .pr(grown(BAR_ROOM))
                .pb(grown(PAD))
                .child(content),
        )
        .track(scroll);
        // An agent at work is watched at its end; everything else stays where it is read.
        let runs = agent.is_some_and(|call| call.state == CallState::Running);
        let area = if steps && runs {
            area.follow_end(texts.to_latest)
        } else {
            area
        };
        let view = cx.entity().downgrade();
        let mut tabs = Tabs::new("overview-tabs", Tab::ALL.map(|tab| tab.name(texts)))
            .name(texts.overview)
            .chosen(self.tab.at())
            .on_pick(move |at, _, cx| {
                let tab = Tab::ALL[at.min(Tab::ALL.len() - 1)];
                view.update(cx, |view, cx| view.pick_tab(tab, cx)).ok();
            });
        let running = self.live.talk.calls().filter(runs_as_agent).count();
        if running > 0 {
            tabs = tabs.count(Tab::Agents.at(), running.to_string());
        }
        let close = self.covers.then(|| {
            Key::icon_only("overview-close", IconName::Close, texts.close)
                .quiet()
                .small()
                .on_click(cx.listener(|view, _, _, cx| view.fold_overview(true, cx)))
        });
        let asked = (self.covers && self.state.held).then(|| {
            Notice::new("overview-asked", NoticeTone::Warning, texts.overview_asked).action(
                texts.behind_look,
                cx.listener(|view, _, _, cx| view.fold_overview(true, cx)),
            )
        });
        v_flex()
            .debug_selector(|| "overview".into())
            .track_focus(&self.state.focus)
            .capture_any_mouse_down(cx.listener(|view, _, window, cx| view.presses(window, cx)))
            .size_full()
            .when(self.covers, |sheet| {
                sheet.pb(px(foot_room(self.tab == Tab::Todos)))
            })
            .pl(px(self.inset))
            .gap(grown(GAP))
            .children(asked)
            .child(
                h_flex()
                    .flex_none()
                    .w_full()
                    .gap(grown(GAP))
                    .child(div().flex_1().min_w_0().child(tabs))
                    .children(close),
            )
            // The scrollbar stands in the slab's own room: the cards end where the tabs do.
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .mr(grown(-BAR_ROOM))
                    .child(area),
            )
            .children((self.tab == Tab::Todos).then(|| {
                div().flex_none().child(
                    TextField::new(&self.state.item)
                        .name(texts.todo_new)
                        .icon(IconName::Plus),
                )
            }))
            .into_any_element()
    }

    /// The headed part `title` with its `rows`.
    fn part(
        &self,
        id: &'static str,
        title: impl Into<SharedString>,
        rows: impl IntoIterator<Item = AnyElement>,
    ) -> AnyElement {
        sheet_card()
            .title(title)
            .child(v_flex().id(id).w_full().gap(grown(LINE_GAP)).children(rows))
            .into_any_element()
    }

    /// The first of `rows` under the name `list`, and the key that shows them all, or few again.
    fn few(
        &self,
        list: &'static str,
        mut rows: Vec<AnyElement>,
        cx: &mut Context<GlutWindow>,
    ) -> Vec<AnyElement> {
        let count = rows.len();
        // One more alone is as short as the key that would show it.
        if count <= FEW + 1 {
            return rows;
        }
        let whole = self.state.whole.contains(list);
        if !whole {
            rows.truncate(FEW);
        }
        let name = if whole {
            self.texts().show_fewer.to_owned()
        } else {
            fill(self.texts().show_all, &[("n", &count)])
        };
        let key = Key::new(SharedString::from(format!("{list}-all")), name)
            .quiet()
            .small()
            .on_click(cx.listener(move |view, _, _, cx| view.show_whole(list, cx)));
        rows.push(beside_rows(key));
        rows
    }

    /// Something quiet that is said there.
    fn quiet(&self, id: &'static str, said: impl Into<SharedString>) -> AnyElement {
        div()
            .w_full()
            .text_sm()
            .text_color(self.drawing.palette.quiet)
            .child(words(id, said))
            .into_any_element()
    }

    /// A sign beside the first line of what it stands for.
    fn sign(&self, icon: IconName, ink: Hsla) -> AnyElement {
        div()
            .flex_none()
            .pt(grown(SIGN_DOWN))
            .child(Icon::new(icon).small().text_color(ink))
            .into_any_element()
    }

    /// The plan as the model offered it and where it stands, then the task list it keeps.
    fn plan(&self) -> AnyElement {
        let (texts, palette) = (self.texts(), &self.drawing.palette);
        let tasks = &self.live.kept.todos;
        let plan = self.live.plan.as_ref().map(|plan| {
            let (mut said, tone) = plan.state.said();
            if let plan::State::Handed(session) = plan.state {
                said = fill(texts.plan_handed_to, &[("n", &session)]);
            }
            let (icon, ink) = match tone {
                Tone::Fine => (IconName::CircleCheck, palette.success),
                Tone::Heed => (IconName::Pause, palette.warning),
                _ if matches!(plan.state, plan::State::SentBack(_)) => {
                    (IconName::Undo2, palette.quiet)
                }
                _ => (IconName::Minus, palette.quiet),
            };
            let copy = CopyKey::new(
                "overview-plan-copy",
                plan.text.clone(),
                texts.menu_copy,
                texts.copied,
            );
            sheet_card()
                .child(
                    h_flex()
                        .w_full()
                        .items_start()
                        .gap(grown(ROW_GAP))
                        .text_sm()
                        .child(self.sign(icon, ink))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(words("overview-plan-state", said)),
                        )
                        .child(copy),
                )
                .child(
                    self.drawing
                        .markdown("overview-plan".into(), &text::clean(&plan.text))
                        .small(true),
                )
                .into_any_element()
        });
        if plan.is_none() && tasks.is_empty() {
            let none = EmptyState::new(IconName::Map, texts.plan_none).lead(texts.tasks_none);
            return sheet_card().child(none).into_any_element();
        }
        let list = (!tasks.is_empty()).then(|| {
            let rows = tasks.iter().enumerate();
            let rows = rows.map(|(at, item)| {
                let row = self.drawing.task(at, item);
                div().text_sm().child(row).into_any_element()
            });
            let stale = self.live.meter.stale_list(tasks);
            self.part("overview-tasks", tasks_title(tasks, stale, texts), rows)
        });
        v_flex()
            .w_full()
            .gap(grown(GAP))
            .children(plan)
            .children(list)
            .into_any_element()
    }

    /// The project's `TODO.md`: its headings and items as the file has them, ticked in the file itself.
    fn todos(&self, cx: &mut Context<GlutWindow>) -> AnyElement {
        let texts = self.texts();
        let todos = &self.state.todos;
        let name = text::clean(&todos.name());
        let unread = todos.fault.clone();
        let unread = unread.map(|reason| Failure::Unreadable(reason).message(&name));
        // Not twice: a change of a file that cannot be read fails for that reason too.
        let failed = self.state.fault.as_ref();
        let failed = failed.filter(|fault| Some(*fault) != unread.as_ref());
        let faults = [
            unread.as_ref().map(|fault| {
                Notice::new("todos-unread", NoticeTone::Danger, text::clean(fault))
                    .into_any_element()
            }),
            failed.map(|fault| {
                Notice::new("todos-fault", NoticeTone::Danger, text::clean(fault))
                    .closable(
                        texts.close,
                        cx.listener(|view, _, _, cx| view.close_todos_fault(cx)),
                    )
                    .into_any_element()
            }),
        ];
        let faults: Vec<AnyElement> = faults.into_iter().flatten().collect();
        if todos.path().is_none() {
            let says = fill(texts.todos_no_file, &[("name", &name)]);
            return v_flex()
                .w_full()
                .children(faults)
                .gap(grown(GAP))
                .child(sheet_card().child(EmptyState::new(IconName::Check, says)))
                .into_any_element();
        }
        let (open, done) = (todos.open(), todos.done());
        let file = Key::icon_only(
            "todos-open",
            IconName::Pencil,
            fill(texts.todos_open_file, &[("name", &name)]),
        )
        .quiet()
        .small()
        .on_click(cx.listener(|view, _, _, cx| view.open_todos(cx)));
        let drop = (done > 0).then(|| {
            Key::icon_only("todos-drop", IconName::Trash, texts.todos_drop)
                .quiet()
                .small()
                .on_click(cx.listener(|view, _, _, cx| {
                    view.ask_drop_todos();
                    cx.notify();
                }))
        });
        let count = fill(texts.todos_count, &[("open", &open), ("done", &done)]);
        let head = h_flex()
            .w_full()
            .gap(grown(ROW_GAP))
            .child(
                div().flex_1().min_w_0().child(
                    SectionHeading::new("todos-title", name.clone())
                        .when(unread.is_none(), |title| title.note(count)),
                ),
            )
            .children(drop)
            .child(file);
        let rows = todos.rows();
        let none = rows.is_empty() && faults.is_empty();
        let rows = rows.into_iter().enumerate();
        let rows = rows.map(|(at, row)| self.todo(at, &row, cx));
        let list = v_flex()
            .w_full()
            .gap(grown(LINE_GAP))
            .children(rows)
            .when(none, |list| {
                let says = fill(texts.todos_empty, &[("name", &name)]);
                list.child(self.quiet("todos-empty", says))
            });
        sheet_card()
            .child(head)
            .children(faults)
            .child(list)
            .into_any_element()
    }

    fn todo(&self, at: usize, row: &TodoRow, cx: &mut Context<GlutWindow>) -> AnyElement {
        let palette = self.drawing.palette;
        match row {
            TodoRow::Heading(title) => div()
                .pt(grown(ROW_GAP))
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.ink)
                .child(words(("todo-heading", at), text::clean(title)))
                .into_any_element(),
            TodoRow::Text(said) => div()
                .text_sm()
                .text_color(palette.quiet)
                .child(words(("todo-text", at), text::clean(said)))
                .into_any_element(),
            TodoRow::Item(line) => {
                let Some(Kind::Item { indent, done, text }) = self.state.todos.line(*line) else {
                    return div().into_any_element();
                };
                let line = *line;
                Tick {
                    id: ("todo", line).into(),
                    label: text::clean(text).into(),
                    ticked: *done,
                    steps: (indent / STEP_COLUMNS).min(MAX_STEPS),
                    on_tick: Box::new(cx.listener(move |view, (), _, cx| view.tick(line, cx))),
                }
                .into_any_element()
            }
            TodoRow::Done { count, unfolded } => {
                let name = fill(self.texts().todos_done, &[("n", count)]);
                let icon = if *unfolded {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                };
                let key = Key::new("todos-done", name)
                    .quiet()
                    .small()
                    .icon(icon)
                    .on_click(cx.listener(|view, _, _, cx| view.unfold_done(cx)));
                beside_rows(key)
            }
        }
    }

    /// Every agent of the session, those at work first, then the newest; and whom it works beside.
    fn agents(&self, cx: &mut Context<GlutWindow>) -> AnyElement {
        let parts = self.crew(cx);
        if parts.is_empty() {
            let none = EmptyState::new(IconName::Bot, self.texts().agents_none);
            return sheet_card().child(none).into_any_element();
        }
        let stop = (self.live.subagents() > 1).then(|| {
            let stop = Key::new("agents-stop", self.texts().agents_stop)
                .quiet()
                .small()
                .icon(IconName::CircleStop)
                .on_click(cx.listener(|view, _, _, cx| view.stop_agents(cx)));
            let stop = beside_rows(stop);
            let stop = div().debug_selector(|| "agents-stop".into()).child(stop);
            h_flex().child(stop)
        });
        v_flex()
            .w_full()
            .gap(grown(GAP))
            .children(stop)
            .children(parts)
            .into_any_element()
    }

    /// The row of a subagent, `steps` deep under the session that sent it out or the agent that did.
    fn agent_row(
        &self,
        at: usize,
        steps: usize,
        sent: &Sent,
        cost: Option<f64>,
        cx: &mut Context<GlutWindow>,
    ) -> AnyElement {
        let texts = self.texts();
        let call = sent.call;
        let about = self.agent_about(call, sent.copy.clone());
        let model = call.inner.as_ref().and_then(|inner| inner.model.as_deref());
        let facts = runs_on(model, cost);
        let name = if call.target.is_empty() {
            texts.step_agent.to_owned()
        } else {
            call.target.clone()
        };
        // Another session's is stopped there, as is one that a subagent sent out.
        let own = sent.of.is_none() && sent.path.len() == 1;
        let stop = (own && call.state == CallState::Running).then(|| {
            let (id, beside) = (call.id.clone(), call.beside);
            Key::icon_only(("agent-stop", at), IconName::CircleStop, texts.agent_stop)
                .quiet()
                .small()
                .on_click(cx.listener(move |view, _, _, cx| view.stop_agent(&id, beside, cx)))
        });
        let spoken = format!("{name}, {}, {about}, {facts}", agent_state(call, texts).0);
        let (of, path) = (sent.of.clone(), sent.path.clone());
        let row = Row::new(
            format!("agent-{at}"),
            name,
            &self.drawing.view,
            move |view, cx| {
                view.show_agent(of.as_deref(), path.clone(), cx);
            },
        )
        .about(about)
        .facts(facts)
        .spoken(spoken)
        .sign(self.agent_sign(at, call));
        h_flex()
            .w_full()
            .pl(grown(STEP * steps as f32))
            .child(div().flex_1().min_w_0().child(row))
            .children(stop)
            .into_any_element()
    }

    fn agent_sign(&self, at: usize, call: &Call) -> AnyElement {
        let (state, icon) = agent_state(call, self.texts());
        let palette = &self.drawing.palette;
        let ink = match call.state {
            CallState::Failed => palette.danger,
            CallState::Refused => palette.warning,
            _ => palette.quiet,
        };
        match icon {
            Some(icon) => self.sign(icon, ink),
            None => div()
                .flex_none()
                .pt(grown(SIGN_DOWN))
                .child(Spinner::new(("agent-runs", at), state))
                .into_any_element(),
        }
    }

    /// What an agent does or how it ended, what there is to say of its `copy`, and what it took.
    fn agent_about(&self, call: &Call, copy: Option<String>) -> String {
        let texts = self.texts();
        let state = agent_state(call, texts).0;
        let does = call
            .inner
            .as_ref()
            .filter(|_| call.state == CallState::Running)
            .and_then(|inner| doing(inner, texts));
        let mut said = vec![does.unwrap_or_else(|| state.to_owned())];
        said.extend(copy);
        // Its model stands with what it cost.
        let model = call.inner.as_ref().and_then(|inner| inner.model.as_deref());
        said.extend(agent_facts(call, model, texts));
        said.join(" · ")
    }

    /// One agent: its order, its steps as they come, and its answer.
    fn agent(&self, call: &Call, cx: &mut Context<GlutWindow>) -> AnyElement {
        let texts = self.texts();
        let copy = call.beside.and_then(|number| self.live.copy_said(number));
        let model = call.inner.as_ref().and_then(|inner| inner.model.as_deref());
        let on = runs_on(model, self.live.sub_cost(call));
        let about = about([Some(self.agent_about(call, copy)), Some(on)]);
        let back = Key::new("agent-back", texts.agents_all)
            .quiet()
            .small()
            .icon(IconName::ChevronLeft)
            .on_click(cx.listener(|view, _, _, cx| view.leave_agent(cx)));
        // One an agent sent itself ends with that one.
        let own = matches!(&self.state.agent, Some((path, _)) if path.len() == 1);
        let runs = call.state == CallState::Running && own;
        let stop = runs.then(|| {
            let (id, beside) = (call.id.clone(), call.beside);
            Key::icon_only("agent-stop", IconName::CircleStop, texts.agent_stop)
                .quiet()
                .small()
                .on_click(cx.listener(move |view, _, _, cx| view.stop_agent(&id, beside, cx)))
        });
        let goes_on = self.live.may_go_on(call).then(|| {
            let (id, beside) = (call.id.clone(), call.beside);
            Key::new("agent-go-on", texts.agent_go_on)
                .quiet()
                .small()
                .icon(IconName::MessageSquare)
                .on_click(cx.listener(move |view, _, _, cx| view.go_on_with(&id, beside, cx)))
        });
        let read = call.inner.as_ref().map_or(0, |inner| inner.read());
        let read = (read > 0).then(|| {
            let wrote = call.inner.as_ref().map_or(0, |inner| inner.tokens());
            let (input, output) = (tokens(read), tokens(wrote));
            let said = fill(
                texts.usage_in_out,
                &[("input", &input), ("output", &output)],
            );
            self.quiet("agent-tokens", said)
        });
        let id = SharedString::from(format!("{}/overview/{}", self.state.session, call.id));
        v_flex()
            .w_full()
            .gap(grown(LINE_GAP))
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .child(beside_rows(back))
                    .children(stop)
                    .children(
                        goes_on.map(|key| div().debug_selector(|| "agent-go-on".into()).child(key)),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(words("agent-title", call.target.clone())),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(grown(ROW_GAP))
                    .child(self.agent_sign(0, call))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.quiet("agent-about", about)),
                    ),
            )
            .children(read)
            .child(self.drawing.within(call, &id))
            .into_any_element()
    }

    /// How the session is guarded, what the owner allowed for good, the rules, the hosts, and what was judged.
    fn gate(&self, cx: &mut Context<GlutWindow>) -> AnyElement {
        let (texts, watch) = (self.texts(), &self.live.watch);
        let guard = Guard::of(&self.live.parts);
        let sandbox = match guard.sandbox {
            Some(true) => texts.guard_on,
            Some(false) => texts.guard_none,
            None => texts.guard_off,
        };
        let warn = guard.sandbox != Some(true);
        let palette = self.drawing.palette;
        let of = |n: u32, most: u32| fill(texts.guard_of, &[("n", &n), ("most", &most)]);
        let facts = Facts::new("guard")
            .column(TERMS)
            .fact(texts.guard_mode, fact(guard.mode.clone()))
            .fact(
                texts.guard_sandbox,
                fact(sandbox).when(warn, |said| said.text_color(palette.warning)),
            )
            .fact(
                texts.guard_refused,
                fact(of(watch.refused, guard.limits.total)),
            )
            .fact(
                texts.guard_same,
                fact(of(watch.most_repeated(), guard.limits.repeat)),
            );
        let near = guard
            .is_near(watch)
            .then(|| Notice::new("guard-near", NoticeTone::Warning, texts.guard_ends));
        let said = (watch.refused > 0 && near.is_none())
            .then(|| self.quiet("guard-ends", texts.guard_ends));
        let rules = self
            .live
            .parts
            .tools
            .gate()
            .map(|gate| self.rules(gate, cx));
        let hosts: Vec<AnyElement> = watch
            .hosts
            .iter()
            .enumerate()
            .map(|(at, (name, host))| self.host(at, name, *host))
            .collect();
        let hosts = if hosts.is_empty() {
            vec![self.quiet("hosts-none", texts.guard_hosts_none)]
        } else {
            self.few("hosts", hosts, cx)
        };
        let judged: Vec<AnyElement> = watch
            .seen
            .iter()
            .rev()
            .enumerate()
            .map(|(at, seen)| self.judged(at, seen))
            .collect();
        let judged = if judged.is_empty() {
            vec![self.quiet("judged-none", texts.guard_judged_none)]
        } else {
            self.few("judged", judged, cx)
        };
        v_flex()
            .w_full()
            .gap(grown(GAP))
            .child(sheet_card().child(facts).children(near).children(said))
            .children(rules.into_iter().flatten())
            .child(self.part("guard-hosts", tr!(gate_network), hosts))
            .child(self.part("guard-judged", texts.guard_judged, judged))
            .into_any_element()
    }

    /// What the owner allowed from now on, each with the key that takes it back, and the settings' own rules.
    fn rules(&self, gate: &Gate, cx: &mut Context<GlutWindow>) -> [AnyElement; 2] {
        let (texts, palette) = (self.texts(), self.drawing.palette);
        let (granted, settings) = said::gate_rules(gate);
        let line = |id: ElementId, before: Option<&'static str>, rule: String| {
            h_flex()
                .flex_1()
                .min_w_0()
                .items_start()
                .gap(grown(ROW_GAP))
                .children(before.map(|verdict| {
                    div()
                        .flex_none()
                        .text_sm()
                        .text_color(palette.quiet)
                        .child(verdict)
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family(self.drawing.mono.clone())
                        .text_sm()
                        .text_color(palette.ink)
                        .child(words(id, rule)),
                )
        };
        let given: Vec<AnyElement> = granted
            .into_iter()
            .enumerate()
            .map(|(at, rules)| {
                let shown = text::clean(&rules.join(", "));
                let name = fill(texts.guard_take_back, &[("rule", &shown)]);
                let key = Key::icon_only(("take-back", at), IconName::Undo2, name)
                    .quiet()
                    .small()
                    .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                        // The second of a double click is where the next one's key stands by now.
                        if event.click_count() < 2 {
                            view.take_back(&rules, cx);
                        }
                    }));
                h_flex()
                    .w_full()
                    .gap(grown(ROW_GAP))
                    .child(line(("given", at).into(), None, shown))
                    .child(
                        div()
                            .debug_selector(move || format!("take-back-{at}"))
                            .child(key),
                    )
                    .into_any_element()
            })
            .collect();
        let given = if given.is_empty() {
            vec![self.quiet("given-none", texts.guard_always_none)]
        } else {
            self.few("given", given, cx)
        };
        let kept: Vec<AnyElement> = settings
            .into_iter()
            .enumerate()
            .map(|(at, (verdict, rule))| {
                let verdict = match verdict {
                    "allow" => texts.rule_allow,
                    "ask" => texts.rule_ask,
                    _ => texts.rule_deny,
                };
                line(("rule", at).into(), Some(verdict), text::clean(&rule))
                    .w_full()
                    .into_any_element()
            })
            .collect();
        let kept = if kept.is_empty() {
            vec![self.quiet("rules-none", texts.guard_rules_none)]
        } else {
            self.few("rules", kept, cx)
        };
        [
            self.part("guard-always", texts.guard_always, given),
            self.part("guard-rules", texts.guard_rules, kept),
        ]
    }

    fn host(&self, at: usize, name: &str, host: Host) -> AnyElement {
        let palette = &self.drawing.palette;
        let count = if host.refused > 0 {
            tr!(
                gate_host_refused,
                reached = host.reached,
                refused = host.refused
            )
            .to_string()
        } else {
            format!("{}×", host.reached)
        };
        let (icon, ink) = if host.reached == 0 {
            (IconName::CircleX, palette.warning)
        } else {
            (IconName::Globe, palette.quiet)
        };
        h_flex()
            .w_full()
            .items_start()
            .gap(grown(ROW_GAP))
            .text_sm()
            .child(self.sign(icon, ink))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(words(("host", at), text::clean(name))),
            )
            .child(div().flex_none().text_color(palette.quiet).child(count))
            .into_any_element()
    }

    /// A judgement: what it was about, how it ended and why.
    fn judged(&self, at: usize, seen: &Seen) -> AnyElement {
        let (texts, palette) = (self.texts(), &self.drawing.palette);
        let (icon, ink, verdict) = match seen.verdict {
            Verdict::Allowed => (IconName::Check, palette.quiet, texts.judged_allowed),
            Verdict::AskedAllowed => (IconName::Check, palette.success, texts.judged_you_allowed),
            Verdict::AskedRefused => (IconName::Close, palette.warning, texts.judged_you_refused),
            Verdict::Refused => (IconName::Close, palette.warning, texts.step_refused),
        };
        let target = text::cut(&text::clean(&seen.target).replace('\n', " "), TARGET_CHARS);
        let why = text::clean(&shown_reason(&seen.reason));
        let whose = (seen.depth > 0).then(|| texts.step_agent.to_owned());
        let about = whose
            .into_iter()
            .chain([verdict.to_owned(), why])
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        h_flex()
            .w_full()
            .items_start()
            .gap(grown(ROW_GAP))
            .text_sm()
            .child(self.sign(icon, ink))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        h_flex()
                            .w_full()
                            .items_start()
                            .gap(grown(ROW_GAP))
                            .child(
                                div()
                                    .flex_none()
                                    .max_w(relative(TOOL_SHARE))
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(text::clean(&asked(&seen.tool, &seen.target, texts))),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(self.drawing.mono.clone())
                                    .line_clamp(TARGET_LINES)
                                    .text_ellipsis()
                                    .child(words(("judged", at), target)),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_xs()
                            .text_color(palette.quiet)
                            .child(words(("judged-why", at), about)),
                    ),
            )
            .into_any_element()
    }

    /// How full the context is, what the session used, what short outputs spared, its last turns and its tools.
    fn usage(&self, cx: &mut Context<GlutWindow>) -> AnyElement {
        let live = self.live;
        let window = meter::Window::of(
            &live.parts.config,
            &live.engine,
            &live.meter,
            live.context_used,
            (live.usage, live.kept.cost),
        );
        let guides = self.state.guides.iter().enumerate().map(|(at, guide)| {
            Notice::new(("guide", at), NoticeTone::Warning, guide.clone()).into_any_element()
        });
        let parts = [
            self.context(&window),
            self.sums(&window),
            self.spared(),
            self.turns(),
            self.tools(cx),
        ];
        v_flex()
            .w_full()
            .gap(grown(GAP))
            .children(guides)
            .children(parts)
            .into_any_element()
    }

    fn context(&self, window: &meter::Window) -> AnyElement {
        let (texts, palette) = (self.texts(), &self.drawing.palette);
        let size = window
            .window
            .map(|(size, _)| u64::from(size))
            .filter(|size| *size > 0);
        let ink = match meter::near(
            window.used,
            window.window.map(|(size, _)| size),
            window.compacts_at,
        ) {
            Near::Calm => palette.ink,
            Near::Heed => palette.warning,
            Near::Fault => palette.danger,
        };
        let share = |of: u64, size: u64| of as f32 / size as f32;
        let figure = |large: String, small: Option<String>| {
            h_flex()
                .items_baseline()
                .gap(grown(ROW_GAP))
                .child(
                    div()
                        .text_2xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ink)
                        .child(words("context-share", large)),
                )
                .children(small.map(|small| {
                    div()
                        .text_sm()
                        .text_color(palette.quiet)
                        .child(words("context-used", small))
                }))
                .into_any_element()
        };
        let mut rows = Vec::new();
        match size {
            // Opened again: its next answer tells.
            Some(size) if window.used == 0 && !self.live.kept.conversation.is_empty() => {
                rows.push(figure(tokens(size), None));
                rows.push(self.quiet("context-yet", texts.usage_unknown_yet));
            }
            Some(size) => {
                let used = share(window.used, size).min(1.);
                let said = format!("{} / {}", tokens(window.used), tokens(size));
                rows.push(figure(format!("{:.0}%", used * 100.), Some(said)));
                let mark = window.compacts_at.map(|at| share(at, size).min(1.));
                rows.push(
                    div()
                        .relative()
                        .w_full()
                        .py(grown(MARK_OVER))
                        .child(Progress::new("context", tr!(meter_context)).done(used * 100.))
                        .children(mark.map(|at| {
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .left(relative(at))
                                .w(grown(MARK))
                                .bg(palette.quiet)
                        }))
                        .into_any_element(),
                );
                rows.push(self.quiet(
                    "context-compacts",
                    match window.compacts_at {
                        Some(at) => fill(texts.usage_compacts_at, &[("at", &tokens(at))]),
                        None => texts.usage_compacts_asked.to_owned(),
                    },
                ));
            }
            None => {
                rows.push(figure(tokens(window.used), None));
                rows.push(self.quiet("context-unknown", texts.usage_window_unknown));
            }
        }
        if let Some(source) = window.source() {
            let said = fill(texts.usage_window_from, &[("source", &text::clean(source))]);
            rows.push(self.quiet("context-from", said));
        }
        self.part("usage-context", tr!(meter_context), rows)
    }

    fn sums(&self, window: &meter::Window) -> AnyElement {
        let texts = self.texts();
        let usage = &window.usage;
        let cost = match (window.cost, &window.plan) {
            (Some(cost), _) => glut::lang::usd(cost, 4),
            (None, Some(plan)) => plan.clone(),
            (None, None) => texts.usage_no_price.to_owned(),
        };
        let cached = format!("{} {}", cached_share(usage), texts.usage_cached);
        let mut facts = Facts::new("usage")
            .column(TERMS)
            .fact(
                texts.usage_read,
                v_flex()
                    .child(SharedString::from(tokens(usage.input_tokens)))
                    .when(usage.cached_input_tokens > 0, |read| {
                        read.child(
                            div()
                                .text_xs()
                                .text_color(self.drawing.palette.quiet)
                                .child(cached),
                        )
                    }),
            )
            .fact(texts.usage_written, fact(tokens(usage.output_tokens)))
            .fact(texts.usage_cost, fact(cost));
        if let Some(usd) = self.live.meter.month {
            facts = facts.fact(texts.usage_month, fact(glut_app::spending::shown(usd)));
        }
        if let Some(effort) = &window.effort {
            facts = facts.fact(texts.usage_effort, fact(effort.clone()));
        }
        if let Some(budget) = &window.budget {
            facts = facts.fact(texts.usage_budget, fact(budget.clone()));
        }
        if let Some(limit) = self.live.kept.budget {
            // Money counts only where the model's prices are known.
            let said = self
                .live
                .limit_shown()
                .unwrap_or_else(|| tr!(budget_uncounted, max = limit.shown()).to_string());
            facts = facts.fact(texts.usage_limit, fact(said));
        }
        // The cost is the whole session's, for its file keeps it; the tokens are not kept.
        let since = (!self.live.kept.conversation.is_empty())
            .then(|| self.quiet("usage-since", texts.usage_since));
        let rows = [Some(facts.into_any_element()), since];
        self.part(
            "usage-session",
            tr!(meter_session),
            rows.into_iter().flatten(),
        )
    }

    fn spared(&self) -> AnyElement {
        let texts = self.texts();
        let chars = |n: usize| fact(fill(texts.usage_chars, &[("n", &tokens(n as u64))]));
        let (_, before, after) = self.live.meter.lean;
        let mut facts = Facts::new("spared")
            .column(TERMS)
            .fact(texts.usage_spared_here, chars(before.saturating_sub(after)));
        if let Some((_, saved)) = self.live.meter.lean_all {
            facts = facts.fact(texts.usage_spared_ever, chars(saved));
        }
        self.part(
            "usage-spared",
            texts.usage_spared,
            [facts.into_any_element()],
        )
    }

    fn turns(&self) -> AnyElement {
        let texts = self.texts();
        let turns = &self.live.meter.turns;
        let rows: Vec<AnyElement> = if turns.is_empty() {
            vec![self.quiet("turns-none", texts.usage_none)]
        } else {
            let last = turns.iter().rev().take(TURNS);
            last.map(|turn| self.turn(turn)).collect()
        };
        self.part("usage-turns", texts.usage_turns, rows)
    }

    fn turn(&self, turn: &Turn) -> AnyElement {
        let texts = self.texts();
        let (input, output) = (
            tokens(turn.usage.input_tokens),
            tokens(turn.usage.output_tokens),
        );
        let first = turn.first_token.map(|first| {
            let secs = glut::lang::decimal(first.as_secs_f64(), 1);
            fill(texts.usage_first, &[("secs", &secs)])
        });
        let about = [
            Some(fill(
                texts.usage_in_out,
                &[("input", &input), ("output", &output)],
            )),
            (turn.usage.cached_input_tokens > 0)
                .then(|| format!("{} {}", cached_share(&turn.usage), texts.usage_cached)),
            Some(fill(texts.usage_calls, &[("n", &turn.calls)])),
            (turn.tools > 0).then(|| fill(texts.usage_tool_calls, &[("n", &turn.tools)])),
            turn.rate().map(crate::pill::rate),
            first,
        ];
        let name = fill(texts.usage_turn, &[("n", &turn.number)]);
        let cost = turn.cost.map(|cost| glut::lang::usd(cost, 4));
        self.counted(
            ("turn", turn.number).into(),
            name.into_any_element(),
            cost.unwrap_or_default(),
            about.into_iter().flatten().collect::<Vec<_>>().join(" · "),
        )
    }

    fn tools(&self, cx: &mut Context<GlutWindow>) -> AnyElement {
        let texts = self.texts();
        let mono = &self.drawing.mono;
        let called = self.live.meter.most_called();
        let rows: Vec<AnyElement> = called
            .iter()
            .enumerate()
            .map(|(at, (name, count))| {
                // Glut's own by what it does, with its name beside; anyone else's by its name alone.
                let does = verb_of(name, texts);
                let named = h_flex()
                    .min_w_0()
                    .gap(grown(ROW_GAP))
                    .children(does.map(|does| div().flex_none().child(does)))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .when(does.is_some(), |name| {
                                name.text_color(self.drawing.palette.quiet)
                                    .font_family(mono.clone())
                            })
                            .child(SharedString::from(asked_as(name, does.is_some(), texts))),
                    );
                let failed = if count.failed > 0 {
                    tr!(meter_failed, n = count.failed).to_string()
                } else {
                    String::new()
                };
                self.counted(
                    ("tool", at).into(),
                    named.into_any_element(),
                    format!("{}×", count.calls),
                    failed,
                )
            })
            .collect();
        let rows = if rows.is_empty() {
            vec![self.quiet("tools-none", tr!(meter_none_called))]
        } else {
            self.few("tools", rows, cx)
        };
        self.part("usage-tools", tr!(meter_tools), rows)
    }

    /// A line of a count: what is counted, the count at its end, and what is said of it under both.
    fn counted(&self, id: ElementId, name: AnyElement, count: String, about: String) -> AnyElement {
        let palette = &self.drawing.palette;
        v_flex()
            .w_full()
            .text_sm()
            .text_color(palette.ink)
            .child(
                h_flex()
                    .w_full()
                    .gap(grown(ROW_GAP))
                    .child(div().flex_1().min_w_0().child(name))
                    .child(div().flex_none().child(count)),
            )
            .when(!about.is_empty(), |line| {
                line.child(
                    div()
                        .w_full()
                        .text_xs()
                        .text_color(palette.quiet)
                        .child(words(id, about)),
                )
            })
            .into_any_element()
    }
}

/// The card a part of the overview stands on, closer than a page's: the column is narrow.
#[track_caller]
fn sheet_card() -> Card {
    Card::new()
        .w_full()
        .p(grown(CARD_PAD))
        .rounded(grown(CARD_CORNER))
}

/// How a tool is named where `known` says that what it does stands beside it: as the model calls it, else as the
/// conversation's steps name it.
fn asked_as(name: &str, known: bool, texts: &'static Texts) -> String {
    if known {
        name.to_owned()
    } else {
        text::clean(&asked(name, "", texts))
    }
}

/// A quiet key among rows of words: its own begin where theirs do.
fn beside_rows(key: Key) -> AnyElement {
    h_flex().ml(grown(-KEY_IN)).child(key).into_any_element()
}

/// What a fact is, in as many lines as it takes.
fn fact(said: impl Into<SharedString>) -> Div {
    div().w_full().child(said.into())
}

fn runs_as_agent(call: &&Call) -> bool {
    call.inner.is_some() && call.state == CallState::Running
}

/// How an agent stands, and its sign; none while it works.
fn agent_state(call: &Call, texts: &'static Texts) -> (&'static str, Option<IconName>) {
    match call.state {
        CallState::Running => (texts.step_running, None),
        CallState::Done => (texts.step_done, Some(IconName::CircleCheck)),
        CallState::Failed => (texts.step_failed, Some(IconName::CircleX)),
        CallState::Refused => (texts.step_refused, Some(IconName::CircleX)),
    }
}

type Ticked = Box<dyn Fn(&(), &mut Window, &mut App)>;

/// A to-do: its box, and its words however many lines they take.
#[derive(IntoElement)]
struct Tick {
    id: ElementId,
    label: SharedString,
    ticked: bool,
    /// How deep it stands in the list.
    steps: usize,
    on_tick: Ticked,
}

impl RenderOnce for Tick {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = schimmer::shell::Palette::of(cx);
        let focus = window
            .use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let (state, ink) = if self.ticked {
            (CheckboxState::Checked, palette.quiet)
        } else {
            (CheckboxState::Unchecked, palette.ink)
        };
        let on_tick = self.on_tick;
        Checkbox::new(self.id)
            .state(state)
            .accessibility_label(self.label.clone())
            .debug_selector(|| "todo".into())
            .track_focus(&focus)
            .on_change(move |_, _, window, cx| {
                cx.stop_propagation();
                on_tick(&(), window, cx);
            })
            .flex()
            .items_start()
            .gap(grown(ROW_GAP))
            .w_full()
            .pl(grown(STEP * self.steps as f32))
            .py(grown(ROW_PAD_Y / 2.))
            .text_sm()
            .text_color(ink)
            .cursor_pointer()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(grown(BOX))
                    .rounded(grown(BOX_CORNER))
                    .bg(if self.ticked {
                        palette.chosen
                    } else {
                        palette.well
                    })
                    .border_1()
                    .border_color(if focused {
                        palette.accent
                    } else if self.ticked {
                        palette.chosen
                    } else {
                        palette.ink.opacity(palette.mark_edge)
                    })
                    .children(self.ticked.then(|| {
                        Icon::new(IconName::Check)
                            .size_3()
                            .text_color(palette.chosen_ink)
                    })),
            )
            .child(div().flex_1().min_w_0().child(self.label))
    }
}

#[cfg(test)]
mod tests {
    use super::Tab;

    #[test]
    fn a_tab_is_kept_by_its_name() {
        for tab in Tab::ALL {
            assert_eq!(Tab::kept_as(tab.key()), Some(tab));
            assert_eq!(Tab::ALL[tab.at()], tab);
        }
        assert_eq!(Tab::kept_as("runs"), None);
    }
}
