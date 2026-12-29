//! The conversation as the window draws it, from [`crate::talk`]'s entries: the owner's messages, the model's thinking
//! and its answers, the steps it took as rows that unfold what each gave back, a subagent's own conversation inside its
//! step, Glut's notes, and the task list over the field. What is unfolded is the window's to keep (`toggle`).

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use glut::images::Image;
use glut::planning::{TodoItem, TodoStatus};
use glut::sandbox::proxy::NETWORK_TOOL;
use glut_app::store::Mark;
use glut_app::text::{self, Thinking, Tone};
use glut_app::tr;
use glut_app::watch::Aside;
use gpui_kit::assets::IconName;
use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{
    self, ChatMessage, ChatPlace, CopyKey, Key, Markdown, ScrollArea, Spinner, grown, words,
};
use schimmer::shell::Palette;

use crate::blocks::{Block, Holds};
use crate::diagram;
use crate::file::Named;
use crate::find::{Left, Marked};
use crate::live::Work;
use crate::named::NamedFiles;
use crate::pictures;
use crate::talk::{Call, CallState, Cut, Does, Entry, LSP, Letter, List, OWN, Said, Talk};
use crate::texts::{Texts, fill, t};
use crate::window::GlutWindow;

/// The name over the model's answers.
const GLUT: &str = "Glut";
/// The widest the conversation is set, px: a longer line is hard to follow back to its start.
pub const READING_WIDTH: f32 = 860.;
/// The room between two entries of an agent's work, and between the parts of one of the conversation's; and the room
/// the scrollbar takes beside them, px.
const ENTRY_GAP: f32 = 14.;
pub const BAR_ROOM: f32 = 16.;
/// A step's row: its height, the room beside and between its parts, and the corner of the block of steps, px.
const ROW_HEIGHT: f32 = 32.;
pub const ROW_PAD: f32 = 12.;
pub const ROW_GAP: f32 = 8.;
/// The height of a line of a step's target, of its size: the monospaced letters' tails need the room.
const TARGET_LINE: f32 = 1.6;
/// The least of its row a step's target keeps, px: what the step took gives way before.
const TARGET_LEAST: f32 = 72.;
const BLOCK_CORNER: f32 = 12.;
/// How far a task's sign stands below the top of its words, px: beside their first line, however many they are.
const TASK_SIGN_DOWN: f32 = 4.;
/// How far a copy key reaches over the line it stands beside, px.
const COPY_UP: f32 = 8.;
/// How far the key that goes back reaches into the room round it, px.
const BACK_UP: f32 = 4.;
/// How the gate's question about a rename across the project begins.
pub const RENAME: &str = "rename ";
/// The tool that sets down the task list.
const TODO: &str = "todo_write";
/// The height a long result scrolls in, px, and from how many lines and characters on it is long.
const OUTPUT_HEIGHT: f32 = 260.;
const LONG_LINES: usize = 15;
const LONG_CHARS: usize = 1_500;
/// A letter of another agent longer than this, in lines or in bytes, stands folded at first.
const LETTER_LINES: usize = 12;
const LETTER_BYTES: usize = 1_200;
/// The height a long task list scrolls in, px, and from how many tasks and characters on it is long.
const TASKS_HEIGHT: f32 = 168.;
const MANY_TASKS: usize = 6;
const MANY_TASK_CHARS: usize = 400;
/// The height a long list to pick from scrolls in, px, and from how many entries on it is long.
const LIST_HEIGHT: f32 = 358.;
const MANY_ENTRIES: usize = 9;
/// The most of its row an entry's name takes where a word about it follows.
const NAME_MOST: f32 = 0.55;
/// How faint a message is that the model has not read yet.
const UNREAD_INK: f32 = 0.6;
/// How faint the edge of a block of steps, its ground and a row under the pointer are.
const EDGE_INK: f32 = 0.22;
const BLOCK_GROUND: f32 = 0.45;
const HOVER_INK: f32 = 0.06;
/// How far the mark round the block being read reaches over it on both sides, px: the conversation keeps that room. And
/// the most of the window that is brought into sight of one.
pub const READ_ACROSS: f32 = 8.;
const READ_SHARE: f32 = 0.3;
/// The corner of a picture, px.
const PICTURE_CORNER: f32 = 10.;
/// A quarter turn: the chevron points down once open.
const QUARTER_TURN: f32 = std::f32::consts::FRAC_PI_2;

/// The ids a conversation's texts and rows are drawn under, for what looks through them without drawing.
///
/// A step's row is known by its call's id and which one of that id it is, never by its place: a session opened again
/// holds neither thoughts nor notes, and a provider without ids of its own has the same ones in every reply.
pub struct Ids<'a> {
    path: &'a str,
    seen: HashMap<&'a str, usize>,
}

impl<'a> Ids<'a> {
    pub fn new(path: &'a str) -> Self {
        Self {
            path,
            seen: HashMap::new(),
        }
    }

    pub fn entry(&self, index: usize) -> SharedString {
        format!("{}/{index}", self.path).into()
    }

    /// The steps of an answer that show, each with its id: the list over the field shows what the others set down.
    pub fn steps(&mut self, calls: &'a [Call]) -> Vec<(&'a Call, SharedString)> {
        let numbered = self.numbered(calls).into_iter();
        let steps = numbered.map(|(at, nth)| (&calls[at], step_of(self.path, &calls[at], nth)));
        steps.collect()
    }

    /// Those that show, by their place among the `calls`, and which one of its id each is.
    fn numbered(&mut self, calls: &'a [Call]) -> Vec<(usize, usize)> {
        let mut steps = Vec::with_capacity(calls.len());
        for (at, call) in calls.iter().enumerate() {
            let nth = self.seen.entry(call.id.as_str()).or_default();
            *nth += 1;
            if call.name != TODO || call.state == CallState::Failed {
                steps.push((at, *nth));
            }
        }
        steps
    }
}

/// The id of the step of `call`, the `nth` with its id under `path`.
fn step_of(path: &str, call: &Call, nth: usize) -> SharedString {
    format!("{path}/call/{}/{nth}", call.id).into()
}

/// A conversation's entries as they are drawn, one under the other, each with what only those before it tell: so one is
/// drawn by itself, once it is in sight.
pub struct Outline(Vec<Line>);

struct Line {
    /// Its place in the conversation.
    said: usize,
    /// The model's name stands over it.
    named: bool,
    /// The steps of an answer that show, as [`Ids::numbered`] gives them.
    steps: Vec<(usize, usize)>,
}

impl Outline {
    pub fn of(talk: &Talk, thinking: Thinking) -> Self {
        let mut ids = Ids::new("");
        let mut lines = Vec::with_capacity(talk.said.len());
        let mut named = false;
        for (said, entry) in talk.said.iter().enumerate() {
            let speaks = match entry {
                Said::Thinking { .. } if thinking == Thinking::Off => continue,
                Said::Thinking { .. } | Said::Answer { .. } => true,
                Said::Mine { .. } | Said::Letter(_) => {
                    named = false;
                    false
                }
                _ => false,
            };
            // The name stands once over a turn, not over each of its steps.
            let names = speaks && !named;
            named = named || speaks;
            let steps = match entry {
                Said::Answer { calls, .. } => ids.numbered(calls),
                _ => Vec::new(),
            };
            let shows = match entry {
                Said::Answer { text, .. } => names || !steps.is_empty() || !text.trim().is_empty(),
                _ => true,
            };
            if shows {
                lines.push(Line {
                    said,
                    named: names,
                    steps,
                });
            }
        }
        Self(lines)
    }

    /// How many entries there are.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// The blocks of `talk`, whose texts are drawn under `path`, from the top down.
    pub fn blocks<'a>(&self, talk: &'a Talk, path: &str) -> Vec<Block<'a>> {
        let ids = Ids::new(path);
        let mut blocks = Vec::with_capacity(self.len());
        for (entry, line) in self.0.iter().enumerate() {
            let mut add = |id, holds| blocks.push(Block { id, entry, holds });
            let id = ids.entry(line.said);
            match talk.said.get(line.said) {
                Some(Said::Mine { text, images, .. }) => add(id, Holds::Mine(text, images)),
                Some(Said::Letter(letter)) => add(id, Holds::Letter(letter)),
                Some(Said::Own { call, .. }) => add(id, Holds::Step(call)),
                Some(Said::Thinking { text, .. }) => add(id, Holds::Thought(text)),
                Some(Said::Answer { text, calls }) => {
                    if !text.trim().is_empty() {
                        add(id, Holds::Words(text));
                    }
                    for &(at, nth) in &line.steps {
                        if let Some(call) = calls.get(at) {
                            add(step_of(path, call, nth), Holds::Step(call));
                        }
                    }
                }
                Some(Said::Note { text, .. }) => add(id, Holds::Words(text)),
                Some(Said::List(list)) => add(id, Holds::List(list)),
                None => {}
            }
        }
        blocks
    }

    /// Which of them shows what stands at `said` in the conversation.
    pub fn place_of(&self, said: usize) -> Option<usize> {
        self.0.binary_search_by_key(&said, |line| line.said).ok()
    }

    /// A name for each of them that it keeps while others come and go.
    pub fn keys(&self) -> impl Iterator<Item = ElementId> {
        self.0.iter().map(|line| ("said", line.said).into())
    }
}

/// The ids of the texts an entry or a step `id` holds.
pub fn words_of(id: &str) -> SharedString {
    format!("{id}/words").into()
}

/// Whether a letter of `text` stands folded at first: the answer of an agent may be pages long.
pub fn is_long_letter(text: &str) -> bool {
    text.lines().count() > LETTER_LINES || text.len() > LETTER_BYTES
}

pub fn thought_of(id: &str) -> SharedString {
    format!("{id}/thought").into()
}

pub fn target_of(id: &str) -> SharedString {
    format!("{id}/target").into()
}

/// The quiet line `at` under a step's row; the first is why it was refused.
pub fn said_of(id: &str, at: usize) -> SharedString {
    format!("{id}/said-{at}").into()
}

pub fn asked_of(id: &str) -> SharedString {
    format!("{id}/asked").into()
}

pub fn called_of(id: &str) -> SharedString {
    format!("{id}/called").into()
}

pub fn output_of(id: &str) -> SharedString {
    format!("{id}/output").into()
}

/// The name under which the long result `output` is kept as one shown in full, not in an area that scrolls.
pub fn whole_of(output: &str) -> SharedString {
    format!("{output}/whole").into()
}

/// Whether a step's result scrolls in an area of its own.
pub fn is_long(output: &str) -> bool {
    output.len() > LONG_CHARS || output.lines().count() > LONG_LINES
}

/// What the drawing needs beside the conversation.
pub struct Drawing<'a> {
    pub texts: &'static Texts,
    pub palette: Palette,
    /// The theme's monospaced family.
    pub mono: SharedString,
    /// The rows the owner turned from how they stand by themselves.
    pub turned: &'a HashSet<SharedString>,
    /// The commands that would choose what is in use already.
    pub in_use: Vec<String>,
    pub view: WeakEntity<GlutWindow>,
    /// The session's id: another one's rows are others.
    pub session: String,
    pub busy: bool,
    /// The tool the open question is about: its step waits for the owner.
    pub waiting: Option<&'a str>,
    /// A question is open, whoever asks.
    pub asking: bool,
    /// The model that speaks: a step another one does names it.
    pub model: Option<&'a str>,
    /// The window is low: the task list stands folded by itself.
    pub low: bool,
    /// How the model's thinking stands by itself (`/thinking`).
    pub thinking: Thinking,
    /// What Glut does itself, where no turn runs.
    pub work: Option<Work>,
    /// The owner's messages the turn under way has not read yet.
    pub on_the_way: Vec<String>,
    /// The places the session can go back to.
    pub marks: &'a [Mark],
    /// What the search found in it.
    pub found: Option<Marked<'a>>,
    /// Where the last search was closed.
    pub left: Option<&'a Left>,
    /// The block the owner reads with the keys alone.
    pub chosen: Option<Chosen<'a>>,
    /// The files of the session's that code in it leads to.
    pub named: Option<&'a Arc<NamedFiles>>,
}

/// The block the owner reads, and what brings it into sight as they came to it.
#[derive(Clone, Copy)]
pub struct Chosen<'a> {
    pub id: &'a str,
    pub jumps: &'a Rc<Cell<bool>>,
    pub reader: &'a ChatPlace,
}

impl Drawing<'_> {
    /// What a screen reader says of the conversation now: what Glut itself said at once, an answer once it is whole.
    pub fn says(&self, talk: &Talk) -> Option<String> {
        match talk.said.last() {
            Some(Said::Note { text, .. }) => Some(text.clone()),
            Some(Said::List(list)) => Some(list.title.clone()),
            _ => talk
                .last_answer()
                .filter(|_| !self.busy)
                .map(|answer| format!("{GLUT}: {answer}")),
        }
    }

    /// Entry `at` of the conversation: of its `outline`, and after those the messages the model has not read yet.
    pub fn entry(&self, talk: &Talk, outline: &Outline, at: usize) -> AnyElement {
        if let Some(line) = outline.0.get(at) {
            return self.line(talk, &self.session, line);
        }
        let Some(words) = self.on_the_way.get(at - outline.len()) else {
            return Empty.into_any_element();
        };
        let id = SharedString::from(format!("{}/way/{}", self.session, at - outline.len()));
        self.unread(id, &text::clean(words))
    }

    /// An agent's work by itself, under its name: what it was told, its own steps, and its answer.
    pub fn within(&self, call: &Call, id: &str) -> AnyElement {
        let quiet = |id: String, said: &'static str| {
            div()
                .text_xs()
                .text_color(self.palette.quiet)
                .child(words(SharedString::from(id), said))
        };
        let told = call.asked.as_ref().map(|asked| {
            let id = asked_of(id);
            h_flex()
                .items_start()
                .w_full()
                .gap(grown(ROW_GAP))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_sm()
                        .text_color(self.palette.quiet)
                        .child(self.said(id.clone(), asked.clone())),
                )
                .child(self.copy_beside(&id, asked))
        });
        let inner = call.inner.as_ref();
        let kept =
            call.state == CallState::Running || inner.is_some_and(|inner| !inner.said.is_empty());
        let answer = call.output.trim_end();
        let answer = (!answer.is_empty()).then(|| {
            let id = output_of(id);
            h_flex()
                .items_start()
                .w_full()
                .gap(grown(ROW_GAP))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(self.markdown(id.clone(), answer).small(true)),
                )
                .child(self.copy_beside(&id, answer))
        });
        v_flex()
            .w_full()
            .gap(grown(ENTRY_GAP))
            .children(told)
            .children(
                self.cut(format!("{id}/asked-cut"), call.asked_cut)
                    .filter(|_| call.asked.is_some()),
            )
            .children(inner.into_iter().flat_map(|inner| self.entries(inner, id)))
            .when(!kept, |work| {
                work.child(quiet(format!("{id}/not-kept"), self.texts.step_not_kept))
            })
            .children(answer)
            .children(self.cut(format!("{id}/cut"), call.cut))
            .into_any_element()
    }

    /// All of the conversation `talk`, whose texts are drawn under `path`.
    fn entries(&self, talk: &Talk, path: &str) -> Vec<AnyElement> {
        let outline = Outline::of(talk, self.thinking);
        let lines = outline.0.iter();
        lines.map(|line| self.line(talk, path, line)).collect()
    }

    /// What stands at one place of the conversation `talk`.
    fn line(&self, talk: &Talk, path: &str, line: &Line) -> AnyElement {
        let Some(said) = talk.said.get(line.said) else {
            return Empty.into_any_element();
        };
        let id = Ids::new(path).entry(line.said);
        let read = |entry| self.read(&id, false, entry);
        match said {
            Said::Mine {
                text,
                images,
                names,
                at,
            } => read(self.mine(id.clone(), text, (images, names), *at)),
            Said::Letter(letter) => read(self.letter(&id, letter)),
            Said::Own { call, alone } => read(self.own(call, id.clone(), *alone)),
            Said::Thinking { text, live } if line.named => v_flex()
                .w_full()
                .gap(grown(ROW_GAP / 2.))
                .child(self.name(&id))
                .child(read(self.thought(id.clone(), text, *live)))
                .into_any_element(),
            Said::Thinking { text, live } => read(self.thought(id.clone(), text, *live)),
            Said::Answer { text, calls } => {
                let answer = (!text.trim().is_empty()).then(|| {
                    let last = calls.is_empty() && ends_turn(&talk.said[line.said + 1..]);
                    let answer = self.answer(&id, text, line.named, last);
                    read(answer.into_any_element())
                });
                let name = (answer.is_none() && line.named).then(|| self.name(&id));
                let waiting = self.waiting.and_then(|tool| {
                    let mut open = talk.calls().rev();
                    open.find(|call| call.state == CallState::Running && call.name == tool)
                });
                let steps = line.steps.iter().filter_map(|&(at, nth)| {
                    let call = calls.get(at)?;
                    let waits = waiting.is_some_and(|open| std::ptr::eq(open, call));
                    let id = step_of(path, call, nth);
                    let step = self.step(call, id.clone(), waits);
                    Some(self.read(&id, true, step))
                });
                let steps: Vec<_> = steps.collect();
                v_flex()
                    .w_full()
                    .gap(grown(ENTRY_GAP))
                    .children(name)
                    .children(answer)
                    .when(!steps.is_empty(), |line| line.child(self.steps(steps)))
                    .into_any_element()
            }
            Said::Note { text, tone } => read(self.note(id.clone(), text, *tone)),
            Said::List(list) => read(self.list(&id, list)),
        }
    }

    /// The block `id`, marked where it is the one the owner reads: round it, or `inside` a row of others.
    fn read(&self, id: &str, inside: bool, block: AnyElement) -> AnyElement {
        let Some(chosen) = self.chosen.filter(|chosen| chosen.id == id) else {
            return block;
        };
        let (jumps, reader) = (Rc::clone(chosen.jumps), chosen.reader.clone());
        let came = canvas(
            move |bounds: Bounds<Pixels>, window, cx| {
                if jumps.replace(false) {
                    // Of one higher than the window its beginning.
                    let most = window.viewport_size().height * READ_SHARE;
                    let height = bounds.size.height.min(most);
                    let there = Bounds::new(bounds.origin, size(bounds.size.width, height));
                    reader.into_sight(there, window, cx);
                }
            },
            |_, (), _, _| {},
        );
        let across = if inside { 0. } else { -READ_ACROSS };
        let mark = div()
            .absolute()
            .left(grown(across))
            .right(grown(across))
            .top_0()
            .bottom_0()
            .rounded(grown(BLOCK_CORNER))
            .border_1()
            .border_color(self.palette.ink)
            .bg(self.palette.ink.opacity(HOVER_INK));
        div()
            .debug_selector(|| "read".into())
            .relative()
            .w_full()
            .child(mark)
            .child(came.absolute().inset_0())
            .child(block)
            .into_any_element()
    }

    fn name(&self, id: &SharedString) -> AnyElement {
        div()
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(self.palette.quiet)
            .child(words(SharedString::from(format!("{id}/name")), GLUT))
            .into_any_element()
    }

    /// The owner's message as they wrote it: what they typed is no Markdown.
    fn mine(
        &self,
        id: SharedString,
        text: &str,
        (images, names): (&[Image], &[Option<String>]),
        at: Option<usize>,
    ) -> AnyElement {
        let message = (!text.is_empty()).then(|| {
            let words = words_of(&id);
            let sought = self.sought_in(&words);
            ChatMessage::mine(words, self.texts.you, text.to_owned())
                .plain()
                .when_some(sought, ChatMessage::found)
        });
        v_flex()
            .w_full()
            .items_end()
            .gap(grown(ROW_GAP))
            .when(!images.is_empty(), |mine| {
                mine.child(self.pictures(&id, images, names).justify_end())
            })
            .children(message)
            .children(self.back_key(&id, at))
            .into_any_element()
    }

    /// What another agent wrote: apart from the owner's words, a long one folded to its title.
    fn letter(&self, id: &SharedString, letter: &Letter) -> AnyElement {
        let title = letter.title();
        let folds = is_long_letter(&letter.text);
        let open = !folds || self.turned.contains(id);
        let sign = Icon::new(IconName::Bot).small();
        let row = h_flex()
            .flex_1()
            .min_w_0()
            .gap(grown(ROW_GAP))
            .text_sm()
            .text_color(self.palette.quiet)
            .child(sign)
            .child(div().min_w_0().truncate().child(title.clone()));
        let head = if folds {
            self.row(id, title.clone().into(), Some(open))
                .bare()
                .child(row)
                .into_any_element()
        } else {
            row.into_any_element()
        };
        let markdown = open.then(|| self.markdown(words_of(id), &letter.text));
        v_flex()
            .id(id.clone())
            .role(Role::Article)
            .aria_label(title)
            .debug_selector(|| "letter".into())
            .w_full()
            .gap(grown(ROW_GAP))
            .pl(grown(ROW_PAD))
            .border_l_2()
            .border_color(self.palette.quiet.opacity(EDGE_INK))
            .text_color(self.palette.ink)
            .child(head)
            .children(markdown)
            .into_any_element()
    }

    /// The key under a message of the owner's that goes back to before it, where the conversation still can.
    fn back_key(&self, id: &SharedString, at: Option<usize>) -> Option<AnyElement> {
        let at = at?;
        let mark = self.marks.iter().position(|mark| mark.at == Some(at))?;
        let (view, prompt) = (self.view.clone(), self.marks[mark].prompt.clone());
        let key = Key::icon_only(
            SharedString::from(format!("{id}/back")),
            IconName::Undo2,
            self.texts.rewind_here,
        )
        .quiet()
        .small()
        .disabled(self.busy || self.asking)
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            let prompt = prompt.clone();
            view.update(cx, |view, cx| view.ask_rewind(mark, prompt, cx))
                .ok();
        });
        let key = div()
            .debug_selector(move || format!("back-{mark}"))
            .my(grown(-BACK_UP))
            .child(key);
        Some(key.into_any_element())
    }

    /// Pictures beside each other, each a key that shows it large; those the owner has `names` for say them.
    fn pictures(&self, id: &SharedString, images: &[Image], names: &[Option<String>]) -> Div {
        h_flex()
            .w_full()
            .flex_wrap()
            .gap(grown(ROW_GAP))
            .children(images.iter().enumerate().map(|(at, image)| PictureKey {
                id: SharedString::from(format!("{id}/picture-{at}")),
                image: image.clone(),
                name: names.get(at).cloned().flatten(),
                palette: self.palette,
                of: self.session.clone(),
                view: self.view.clone(),
            }))
    }

    /// A command the owner ran themselves: what it printed stands open under it, a key stops it while it runs.
    fn own(&self, call: &Call, id: SharedString, alone: bool) -> AnyElement {
        let step = self.step(call, id.clone(), false);
        let whose = if alone {
            tr!(shell_alone)
        } else {
            tr!(shell_for_glut)
        };
        let stop = (call.state == CallState::Running).then(|| {
            let (view, own) = (self.view.clone(), call.id.clone());
            let of = self.session.clone();
            Key::new(
                SharedString::from(format!("{id}/stop")),
                self.texts.own_stop,
            )
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                view.update(cx, |view, cx| view.stop_own(&of, &own, cx))
                    .ok();
            })
        });
        let stop = stop.map(|stop| div().debug_selector(|| "own-stop".into()).child(stop));
        self.block()
            .child(step)
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .pr(grown(ROW_PAD))
                    .child(self.aside(format!("{id}/whose"), whose).pb_0())
                    .children(stop)
                    .pb(grown(ROW_GAP)),
            )
            .into_any_element()
    }

    /// Over the field: what Enter does with the command that stands there, `alone` or for Glut to read too.
    pub fn own_hint(&self, alone: bool) -> AnyElement {
        let says = if alone {
            self.texts.own_alone
        } else {
            self.texts.own_for_glut
        };
        h_flex()
            .flex_none()
            .w_full()
            .items_start()
            .gap(grown(ROW_GAP))
            .px(grown(ROW_PAD))
            .text_xs()
            .text_color(self.palette.quiet)
            .child(Icon::new(IconName::SquareTerminal).small())
            .child(div().flex_1().min_w_0().child(words("own-hint", says)))
            .into_any_element()
    }

    /// An answer; the first of its turn is `named`, the `last` has a key that copies it.
    fn answer(&self, id: &SharedString, text: &str, named: bool, last: bool) -> ChatMessage {
        let words = words_of(id);
        let sought = self.sought_in(&words);
        ChatMessage::theirs(words, GLUT, text.to_owned())
            .copy(self.texts.menu_copy, self.texts.copied)
            .on_link(self.opens_link())
            .when_some(self.leads(), |answer, leads| {
                answer.on_code(leads, self.opens_link())
            })
            .code_pictures(diagram::in_answer, self.opens_drawing())
            .when_some(sought, ChatMessage::found)
            .when(!named, ChatMessage::unnamed)
            .when(last && !self.busy, |answer| {
                // Its sign stands under the text's first letter: the key has room round it.
                answer.under(h_flex().ml(grown(-COPY_UP)).child(self.copy(id, text)))
            })
    }

    /// A text of the conversation's own, what the search found in it marked.
    fn said(&self, id: SharedString, text: impl Into<SharedString>) -> AnyElement {
        let text = text.into();
        match self.found.as_ref().and_then(|found| found.of(&id, &text)) {
            // Its words as a screen reader reads them.
            Some(spots) => div()
                .id(id)
                .role(Role::Label)
                .aria_value(text.clone())
                .child(spots.mark(text, &self.palette))
                .into_any_element(),
            None => words(id, text).into_any_element(),
        }
    }

    /// What is looked for in the text that Schimmer's own parts draw under `id`, where it holds some of it.
    fn sought_in(&self, id: &str) -> Option<parts::Sought> {
        let found = self.found.as_ref()?;
        Some(found.about(id)?.sought())
    }

    /// The Markdown `text`, what the search found in it marked.
    pub fn markdown(&self, id: SharedString, text: &str) -> Markdown {
        let sought = self.sought_in(&id);
        Markdown::new(id, text.to_owned())
            .copy(self.texts.menu_copy, self.texts.copied)
            .on_link(self.opens_link())
            .when_some(self.leads(), |text, leads| {
                text.on_code(leads, self.opens_link())
            })
            .code_pictures(diagram::in_answer, self.opens_drawing())
            .when_some(sought, Markdown::found)
    }

    /// A code block a plugin drew opens large.
    fn opens_drawing(&self) -> impl Fn(&str, &str, &mut Window, &mut App) + 'static {
        let view = self.view.clone();
        move |language, source, _, cx| {
            view.update(cx, |view, cx| view.show_drawing(language, source, cx))
                .ok();
        }
    }

    /// A link's address is shown before it is opened; a file of the session's opens beside its conversation.
    fn opens_link(&self) -> impl Fn(&str, &mut Window, &mut App) + 'static {
        let (view, of) = (self.view.clone(), self.session.clone());
        move |address, _, cx| {
            view.update(cx, |view, cx| view.follow_link(&of, address, cx))
                .ok();
        }
    }

    /// Whether code names a file that is there: it opens as a link to it does.
    fn leads(&self) -> Option<impl Fn(&str) -> bool + 'static> {
        let named = Arc::clone(self.named?);
        Some(move |code: &str| named.leads(code))
    }

    /// The key that copies `text`, its sign beside the text's first line: the key itself is taller than one.
    fn copy_beside(&self, id: &SharedString, text: &str) -> Div {
        div()
            .flex_none()
            .my(grown(-COPY_UP))
            .child(self.copy(id, text))
    }

    /// The key that copies `text`.
    pub fn copy(&self, id: &SharedString, text: &str) -> CopyKey {
        CopyKey::new(
            SharedString::from(format!("{id}/copy")),
            text.to_owned(),
            self.texts.menu_copy,
            self.texts.copied,
        )
    }

    fn note(&self, id: SharedString, text: &str, tone: Tone) -> AnyElement {
        let ink = match tone {
            Tone::Fault => self.palette.danger,
            Tone::Heed => self.palette.warning,
            Tone::Fine => self.palette.success,
            Tone::Quiet | Tone::Pane(_) => self.palette.quiet,
        };
        div()
            .w_full()
            .text_sm()
            .text_color(ink)
            .child(self.said(id, text.to_owned()))
            .into_any_element()
    }

    /// A message sent into the turn under way, until the model reads it.
    fn unread(&self, id: SharedString, text: &str) -> AnyElement {
        v_flex()
            .w_full()
            .items_end()
            .gap(grown(ROW_GAP / 2.))
            .child(div().w_full().opacity(UNREAD_INK).child(self.mine(
                id.clone(),
                text,
                (&[], &[]),
                None,
            )))
            .child(div().text_xs().text_color(self.palette.quiet).child(words(
                SharedString::from(format!("{id}/unread")),
                self.texts.on_the_way,
            )))
            .into_any_element()
    }

    /// What a command offers, each entry a key; a long list scrolls.
    fn list(&self, id: &SharedString, list: &List) -> AnyElement {
        let mut at = 0;
        let mut rows = v_flex().w_full().pb(grown(ROW_GAP / 2.));
        for part in &list.parts {
            if !part.name.is_empty() {
                rows = rows.child(
                    div()
                        .px(grown(ROW_PAD))
                        .pt(grown(ROW_GAP))
                        .text_xs()
                        .text_color(self.palette.quiet)
                        .child(words(
                            SharedString::from(format!("{id}/part-{at}")),
                            text::clean(&part.name),
                        )),
                );
            }
            for entry in &part.entries {
                if let Does::Lifts(line) = &entry.does {
                    let there = self.in_use.contains(line);
                    rows = rows.child(self.liftable(&format!("{id}/entry-{at}"), entry, there));
                    at += 1;
                    continue;
                }
                let chosen = matches!(&entry.does, Does::Runs(line) if self.in_use.contains(line));
                let entry = Entry {
                    now: entry.now || chosen,
                    ..entry.clone()
                };
                let mono = matches!(&entry.does, Does::Writes(_)).then(|| self.mono.clone());
                rows = rows.child(PickRow {
                    id: SharedString::from(format!("{id}/entry-{at}")),
                    entry,
                    marked: false,
                    mono,
                    in_use: self.texts.in_use,
                    palette: self.palette,
                    of: Some(self.session.clone()),
                    view: self.view.clone(),
                });
                at += 1;
            }
        }
        let rows = if at > MANY_ENTRIES {
            ScrollArea::new(
                SharedString::from(format!("{id}/entries")),
                list.title.clone(),
                rows.pr(grown(BAR_ROOM)),
            )
            .height(LIST_HEIGHT)
            .into_any_element()
        } else {
            rows.into_any_element()
        };
        self.block()
            .child(
                div()
                    .px(grown(ROW_PAD))
                    .pt(grown(ROW_GAP))
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(self.palette.ink)
                    .child(words(
                        SharedString::from(format!("{id}/title")),
                        list.title.clone(),
                    )),
            )
            .when(at > 0, |block| block.child(rows))
            .children(list.foot.as_ref().map(|foot| {
                self.aside(format!("{id}/foot"), foot.clone())
                    .pt(grown(ROW_GAP))
                    .when(at > 0, |foot| {
                        foot.border_t_1()
                            .border_color(self.palette.quiet.opacity(EDGE_INK))
                    })
            }))
            .when(at == 0 && list.foot.is_none(), |block| {
                block.pb(grown(ROW_GAP))
            })
            .into_any_element()
    }

    /// An entry of a list with the key that takes it away; one that went stays as a quiet word.
    fn liftable(&self, id: &str, entry: &Entry, there: bool) -> AnyElement {
        let (view, does) = (self.view.clone(), entry.does.clone());
        let of = self.session.clone();
        let key = there.then(|| {
            Key::icon_only(
                SharedString::from(format!("{id}/lift")),
                IconName::Close,
                format!("{}: {}", entry.name, entry.about),
            )
            .quiet()
            .small()
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                view.update(cx, |view, cx| view.pick(Some(&of), does.clone(), cx))
                    .ok();
            })
        });
        h_flex()
            .w_full()
            .h(grown(ROW_HEIGHT))
            .px(grown(ROW_PAD))
            .gap(grown(ROW_GAP))
            .items_center()
            .text_sm()
            .text_color(if there {
                self.palette.ink
            } else {
                self.palette.quiet
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    // Two folders of one place differ at their end.
                    .text_ellipsis_middle()
                    .when(!there, |name| name.line_through())
                    .child(words(
                        SharedString::from(format!("{id}/name")),
                        entry.name.clone(),
                    )),
            )
            .children(key)
            .into_any_element()
    }

    /// The model's thinking: one line that unfolds it.
    fn thought(&self, id: SharedString, text: &str, live: bool) -> AnyElement {
        let open = self.turned.contains(&id) != (self.thinking == Thinking::Open);
        let title = if live {
            self.texts.thinking_now
        } else {
            self.texts.thought
        };
        let row = self
            .row(&id, title.into(), Some(open))
            .bare()
            .child(div().text_color(self.palette.quiet).child(title))
            .when(live, |row| {
                row.child(Spinner::new(
                    SharedString::from(format!("{id}/live")),
                    title,
                ))
            });
        v_flex()
            .w_full()
            .child(row)
            .when(open, |thought| {
                thought.child(
                    div()
                        .pl(grown(ROW_PAD))
                        .border_l_1()
                        .border_color(self.palette.quiet.opacity(EDGE_INK))
                        .text_sm()
                        .text_color(self.palette.quiet)
                        .child(self.said(thought_of(&id), text.trim().to_owned())),
                )
            })
            .into_any_element()
    }

    /// The steps after an answer, in one block, a line between each two.
    fn steps(&self, steps: Vec<AnyElement>) -> AnyElement {
        let line = self.palette.quiet.opacity(EDGE_INK);
        self.block()
            .children(steps.into_iter().enumerate().map(|(at, step)| {
                div()
                    .w_full()
                    .when(at > 0, |row| row.border_t_1().border_color(line))
                    .child(step)
            }))
            .into_any_element()
    }

    pub fn block(&self) -> Div {
        v_flex()
            .w_full()
            .overflow_hidden()
            .rounded(grown(BLOCK_CORNER))
            .border_1()
            .border_color(self.palette.quiet.opacity(EDGE_INK))
            .bg(self.palette.well.opacity(BLOCK_GROUND))
    }

    fn step(&self, call: &Call, id: SharedString, waits: bool) -> AnyElement {
        let texts = self.texts;
        let over = call.state != CallState::Running;
        let found = self.found.as_ref();
        let unfolds = call.unfolds()
            || found.is_some_and(|found| found.about(&called_of(&id)).is_some())
            || self.left.is_some_and(|left| left.is_in(&called_of(&id)));
        // The owner reads what their own command printed at once.
        let open = unfolds && (self.turned.contains(&id) != (call.name == OWN));
        let icon = if call.renames {
            IconName::Pencil
        } else {
            kind(&call.name, texts).0
        };
        let verb = verb(call, texts);
        let (state, ink) = match call.state {
            CallState::Running if waits => (tr!(live_asking), self.palette.ink),
            CallState::Running => (texts.step_running, self.palette.quiet),
            CallState::Done => (texts.step_done, self.palette.quiet),
            CallState::Failed => (texts.step_failed, self.palette.danger),
            CallState::Refused => (texts.step_refused, self.palette.warning),
        };
        // A subagent at work says what it does; one that ended, what it took.
        let doing = call
            .inner
            .as_ref()
            .filter(|_| !over)
            .and_then(|inner| doing(inner, texts))
            .map_or_else(String::new, |doing| format!(" — {doing}"));
        let facts = agent_facts(call, self.model, texts);
        let name = format!("{verb} {}, {state}", call.target);
        let row = self
            .row(&id, name.into(), unfolds.then_some(open))
            .child(Icon::new(icon).small().text_color(self.palette.quiet))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::MEDIUM)
                    .child(SharedString::from(verb)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(grown(if call.target.is_empty() {
                        0.
                    } else {
                        TARGET_LEAST
                    }))
                    .truncate()
                    .font_family(self.mono.clone())
                    .text_xs()
                    .line_height(relative(TARGET_LINE))
                    .text_color(self.palette.quiet)
                    .child(self.file_key(
                        call,
                        &id,
                        self.target(&id, format!("{}{doing}", call.target)),
                    )),
            )
            .when(!facts.is_empty(), |row| {
                row.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(self.palette.quiet)
                        .child(SharedString::from(facts.join(" · "))),
                )
            })
            .when(!over && !waits, |row| {
                row.child(Spinner::new(
                    SharedString::from(format!("{id}/runs")),
                    state,
                ))
            })
            .when(
                waits || matches!(call.state, CallState::Failed | CallState::Refused),
                |row| row.child(div().flex_none().text_xs().text_color(ink).child(state)),
            );
        let hidden =
            (call.hidden > 0).then(|| fill(texts.step_hidden, &[("n", &call.hidden.to_string())]));
        let blocked = call.blocked.iter().map(|aside| match aside {
            Aside::Host(host) => fill(texts.step_blocked, &[("host", host)]),
            Aside::Server(name) => fill(texts.step_unstarted, &[("name", name)]),
        });
        let said = call
            .refused
            .clone()
            .into_iter()
            .chain(blocked)
            .chain(hidden);
        v_flex()
            .w_full()
            .child(row)
            .children(
                said.enumerate()
                    .map(|(at, said)| self.aside(said_of(&id, at), said)),
            )
            .when(open, |step| step.child(self.unfolded(call, &id)))
            .when(!call.images.is_empty(), |step| {
                let pictures = self.pictures(&id, &call.images, &[]);
                step.child(pictures.px(grown(ROW_PAD)).pb(grown(ROW_GAP)))
            })
            .into_any_element()
    }

    /// What a step is about, in its row, which names itself to a screen reader.
    fn target(&self, id: &str, text: String) -> AnyElement {
        let text = SharedString::from(text);
        let found = self.found.as_ref();
        match found.and_then(|found| found.of(&target_of(id), &text)) {
            Some(spots) => spots.mark(text, &self.palette),
            None => text.into_any_element(),
        }
    }

    /// The step's `target`, a key where it is a file: a press shows it beside the conversation.
    fn file_key(&self, call: &Call, id: &SharedString, target: AnyElement) -> AnyElement {
        let Some(file) = call.file.clone() else {
            return target;
        };
        FileKey {
            id: SharedString::from(format!("{id}/file")),
            name: fill(self.texts.file_show, &[("path", &call.target)]).into(),
            file,
            target,
            palette: self.palette,
            of: self.session.clone(),
            view: self.view.clone(),
        }
        .into_any_element()
    }

    /// A quiet line that belongs to the step over it.
    fn aside(&self, id: impl Into<SharedString>, said: impl Into<SharedString>) -> Div {
        div()
            .px(grown(ROW_PAD))
            .pb(grown(ROW_GAP))
            .text_xs()
            .text_color(self.palette.quiet)
            .child(self.said(id.into(), said))
    }

    /// What lies under a step: the call whole where its row cannot hold it, a subagent's own steps, and what came back.
    fn unfolded(&self, call: &Call, id: &SharedString) -> Div {
        let mono = |text: AnyElement| {
            div()
                .flex_1()
                .min_w_0()
                .font_family(self.mono.clone())
                .text_xs()
                .text_color(self.palette.ink)
                .child(text)
        };
        let part = || {
            h_flex()
                .items_start()
                .w_full()
                .gap(grown(ROW_GAP))
                .px(grown(ROW_PAD))
                .py(grown(ROW_GAP))
                .border_t_1()
                .border_color(self.palette.quiet.opacity(EDGE_INK))
        };
        let asked = call.asked.as_ref().map(|asked| {
            let id = asked_of(id);
            part()
                .child(mono(self.said(id.clone(), asked.clone())))
                .child(self.copy_beside(&id, asked))
        });
        // What a file was written with, say: long, and to be read in the changes. Where the search found something in
        // it, that part of it stands here, and stays once the search is closed.
        let found = self.found.as_ref();
        let marked = found.and_then(|found| found.of(&called_of(id), &call.called));
        let called = marked.map(|spots| {
            let (text, spots) = spots.round(&call.called);
            spots.mark(text.into(), &self.palette)
        });
        let called = called.or_else(|| {
            let id = called_of(id);
            let left = self.left?.round(&id, &call.called)?;
            Some(self.said(id, left).into_any_element())
        });
        let called = called.map(|text| {
            let heading = div()
                .text_xs()
                .text_color(self.palette.quiet)
                .child(self.texts.step_called);
            let text = mono(text);
            part().child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(grown(ROW_GAP))
                    .child(heading)
                    .child(text),
            )
        });
        let inner = call.inner.as_ref().map(|inner| {
            let kept = !inner.said.is_empty() || call.state == CallState::Running;
            v_flex()
                .gap(grown(ENTRY_GAP))
                .p(grown(ROW_PAD))
                .border_t_1()
                .border_color(self.palette.quiet.opacity(EDGE_INK))
                .children(self.entries(inner, id))
                .when(!kept, |steps| {
                    let id = SharedString::from(format!("{id}/not-kept"));
                    steps.child(
                        div()
                            .text_xs()
                            .text_color(self.palette.quiet)
                            .child(words(id, self.texts.step_not_kept)),
                    )
                })
        });
        let output = call.output.trim_end();
        let result = (!output.is_empty()).then(|| {
            let id = output_of(id);
            let long = is_long(output) && !self.turned.contains(&whole_of(&id));
            let shown = if call.inner.is_some() {
                // A subagent answers as a model does.
                let answer = self.markdown(id.clone(), output).small(true);
                div().flex_1().min_w_0().child(answer)
            } else {
                mono(self.said(id.clone(), output.to_owned()))
            };
            let shown = if long {
                let area = ScrollArea::new(
                    SharedString::from(format!("{id}/area")),
                    call.target.clone(),
                    shown.pr(grown(BAR_ROOM)),
                );
                div().flex_1().min_w_0().child(area.height(OUTPUT_HEIGHT))
            } else {
                shown
            };
            part().child(shown).child(self.copy_beside(&id, output))
        });
        v_flex()
            .w_full()
            .children(asked)
            // Said of a call that stands there; a written file's text, say, does not.
            .children(
                call.asked
                    .is_some()
                    .then(|| self.cut(format!("{id}/asked-cut"), call.asked_cut))
                    .flatten(),
            )
            .children(called)
            .children(inner)
            .children(result)
            .children(self.cut(format!("{id}/cut"), call.cut))
    }

    /// What is said under a text that is not all of it.
    fn cut(&self, id: String, cut: Cut) -> Option<Div> {
        let said = match cut {
            Cut::Whole => return None,
            Cut::ForNow => self.texts.step_cut,
            Cut::ForGood => self.texts.step_head_only,
        };
        Some(self.aside(id, said))
    }

    /// A row that unfolds what lies under it, where `open` says whether it does; one without is no key.
    fn row(&self, id: &SharedString, name: SharedString, open: Option<bool>) -> StepRow {
        StepRow {
            id: SharedString::from(format!("{id}/row")),
            turns: id.clone(),
            name,
            open,
            bare: false,
            apart: false,
            palette: self.palette,
            view: self.view.clone(),
            holds: Vec::new(),
        }
    }

    /// What the turn does now, how long it runs and what came down so far, over the field; `None` between turns, and
    /// while a question stands there, which says itself what the turn waits for.
    pub fn live_line(&self, talk: &Talk) -> Option<AnyElement> {
        if !self.busy || self.asking {
            return None;
        }
        let mut facts: Vec<String> = talk.running().map(text::elapsed).into_iter().collect();
        let doing = match self.work {
            Some(Work::Compacting) => self.texts.work_compacting.to_owned(),
            Some(Work::HandingOff) => self.texts.work_handing_off.to_owned(),
            Some(Work::Switching) => self.texts.work_switching.to_owned(),
            Some(Work::Restoring) => self.texts.work_restoring.to_owned(),
            Some(Work::Looking) => self.texts.work_looking.to_owned(),
            None => {
                let tokens = text::tokens_short(talk.tokens() as usize).to_string();
                facts.push(fill(self.texts.live_tokens, &[("n", &tokens)]));
                doing(talk, self.texts).unwrap_or_else(|| tr!(live_thinking).to_owned())
            }
        };
        Some(
            h_flex()
                .flex_none()
                .w_full()
                .gap(grown(ROW_GAP))
                .px(grown(ROW_PAD))
                .text_xs()
                .text_color(self.palette.quiet)
                .child(Spinner::new("live-sign", doing.clone()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(words("live-doing", doing)),
                )
                .child(
                    div()
                        .flex_none()
                        .child(SharedString::from(facts.join(" · "))),
                )
                .into_any_element(),
        )
    }

    /// The task list as it stands, over the field; `None` where there is none, or all of it is done and nothing runs.
    /// While a question stands under it, it is one line: the question comes first. `stale` is for how many steps it was
    /// not told, where that is worth a word.
    pub fn tasks(&self, items: &[TodoItem], stale: Option<u32>) -> Option<AnyElement> {
        let done = items
            .iter()
            .filter(|item| item.status == TodoStatus::Done)
            .count();
        if items.is_empty() || (done == items.len() && !self.busy) {
            return None;
        }
        // Open by itself, for it is there to be watched, but not in a low window. What the owner did in the one is kept
        // apart from the other: a list they folded does not open because the window got low.
        let id = SharedString::from(format!(
            "{}/tasks{}",
            self.session,
            if self.low { "-low" } else { "" }
        ));
        let turned = self.turned.contains(&id);
        let open = !self.asking && turned == self.low;
        let turns = (!self.asking).then_some(open);
        let title = tasks_title(items, stale, self.texts);
        let list = v_flex()
            .px(grown(ROW_PAD))
            .pb(grown(ROW_GAP))
            .gap(grown(ROW_GAP / 2.))
            .text_sm()
            .children(
                items
                    .iter()
                    .enumerate()
                    .map(|(at, item)| self.task(at, item)),
            );
        let words: usize = items.iter().map(|item| item.text.chars().count()).sum();
        let list = if items.len() > MANY_TASKS || words > MANY_TASK_CHARS {
            ScrollArea::new("tasks-list", title.clone(), list.pr(grown(BAR_ROOM)))
                .height(TASKS_HEIGHT)
                .into_any_element()
        } else {
            list.into_any_element()
        };
        Some(
            self.block()
                .flex_none()
                .child(
                    self.row(&id, title.clone().into(), turns)
                        .apart()
                        .child(SharedString::from(title)),
                )
                .when(open, |block| block.child(list))
                .into_any_element(),
        )
    }

    /// A task: how it stands, and what it is.
    pub fn task(&self, at: usize, item: &TodoItem) -> impl IntoElement + use<> {
        let quiet = self.palette.quiet;
        let (icon, tone, ink, state) = match item.status {
            TodoStatus::Done => (IconName::CircleCheck, quiet, quiet, self.texts.step_done),
            // Orange is for what lives: between turns nobody works on it.
            TodoStatus::InProgress => (
                IconName::Play,
                if self.busy {
                    self.palette.accent
                } else {
                    quiet
                },
                self.palette.ink,
                self.texts.step_running,
            ),
            TodoStatus::Pending => (
                IconName::Minus,
                quiet,
                self.palette.ink,
                self.texts.task_open,
            ),
        };
        let said = text::clean(&item.text);
        h_flex()
            .id(("task", at))
            .debug_selector(|| "task".into())
            .role(Role::ListItem)
            .aria_label(format!("{said}, {state}"))
            .items_start()
            .gap(grown(ROW_GAP))
            .text_color(ink)
            .child(
                div()
                    .flex_none()
                    .pt(grown(TASK_SIGN_DOWN))
                    .child(Icon::new(icon).small().text_color(tone)),
            )
            .child(div().flex_1().min_w_0().child(SharedString::from(said)))
    }
}

/// A row that unfolds what lies under it: a stop for the Tab key that shows where the keys are.
#[derive(IntoElement)]
struct StepRow {
    id: SharedString,
    /// The row's name to the window, which keeps what is unfolded.
    turns: SharedString,
    name: SharedString,
    open: Option<bool>,
    bare: bool,
    /// It stands outside the conversation.
    apart: bool,
    palette: Palette,
    view: WeakEntity<GlutWindow>,
    holds: Vec<AnyElement>,
}

impl StepRow {
    /// Without a room beside it: it stands in no block.
    fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// Outside the conversation, which goes on following its end as this one unfolds.
    fn apart(mut self) -> Self {
        self.apart = true;
        self
    }
}

impl ParentElement for StepRow {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.holds.extend(elements);
    }
}

impl RenderOnce for StepRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = self.palette;
        let focus = window
            .use_keyed_state(
                SharedString::from(format!("{}/focus", self.id)),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let hover = palette.ink.opacity(HOVER_INK);
        let (view, turns, apart) = (self.view, self.turns, self.apart);
        BaseButton::new(self.id)
            .accessibility_label(self.name)
            .disabled(self.open.is_none())
            .flex()
            .items_center()
            .justify_start()
            .gap(grown(ROW_GAP))
            .w_full()
            .h(grown(ROW_HEIGHT))
            .when(!self.bare, |row| row.px(grown(ROW_PAD)))
            .text_sm()
            .text_color(palette.ink)
            // Drawn inside the row: a ring round it would be cut off by the block's corners.
            .border_1()
            .border_color(if focused {
                palette.ink
            } else {
                transparent_black()
            })
            .rounded(grown(BLOCK_CORNER))
            .when(self.open.is_none() && !self.bare, |row| {
                // The signs under each other stand in one line.
                row.child(div().flex_none().size_3())
            })
            .when_some(self.open, |row, open| {
                row.track_focus(&focus)
                    .aria_expanded(open)
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        view.update(cx, |view, cx| view.turn_row(turns.clone(), apart, cx))
                            .ok();
                    })
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .xsmall()
                            .text_color(palette.quiet)
                            .rotate(radians(if open { QUARTER_TURN } else { 0. })),
                    )
            })
            .children(self.holds)
    }
}

/// The file a step is about, in its row: a stop for the Tab key that shows it beside the conversation.
#[derive(IntoElement)]
struct FileKey {
    id: SharedString,
    name: SharedString,
    file: Named,
    target: AnyElement,
    palette: Palette,
    /// The session whose step it is.
    of: String,
    view: WeakEntity<GlutWindow>,
}

impl RenderOnce for FileKey {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window
            .use_keyed_state(
                SharedString::from(format!("{}/focus", self.id)),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let (ink, view) = (self.palette.ink, self.view);
        // As wide as its words: beside them the row is what is pressed.
        h_flex().w_full().child(
            BaseButton::new(self.id)
                .accessibility_label(self.name)
                .track_focus(&focus)
                .debug_selector(|| "step-file".into())
                .justify_start()
                .min_w_0()
                .max_w_full()
                .truncate()
                .cursor_pointer()
                .hover(move |style| style.text_color(ink).underline())
                .when(focused, |key| key.text_color(ink).underline())
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    let file = self.file.clone();
                    view.update(cx, |view, cx| view.open_file(&self.of, file, cx))
                        .ok();
                })
                .child(self.target),
        )
    }
}

/// A picture of the conversation: a stop for the Tab key that shows it large.
#[derive(IntoElement)]
struct PictureKey {
    id: SharedString,
    image: Image,
    /// What the owner calls it.
    name: Option<String>,
    palette: Palette,
    /// The session whose conversation it is in.
    of: String,
    view: WeakEntity<GlutWindow>,
}

impl RenderOnce for PictureKey {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (palette, shown) = (self.palette, self.image.clone());
        let number = self.image.number.to_string();
        let mut says = fill(t().picture, &[("n", &number)]);
        if let Some(name) = &self.name {
            says = format!("{says}, {name}");
        }
        let (width, height) = pictures::room(&self.image);
        let focus = window
            .use_keyed_state(
                SharedString::from(format!("{}/focus", self.id)),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let gone = move || {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_center()
                .text_color(palette.quiet)
                .child(fill(t().picture_gone, &[("n", &number)]))
                .into_any_element()
        };
        // A session's file names it: only what Glut keeps is ever read.
        let drawn = if pictures::kept(&self.image) {
            img(self.image.path.clone())
                .size_full()
                .object_fit(ObjectFit::Cover)
                .rounded(grown(PICTURE_CORNER))
                .with_fallback(gone)
                .into_any_element()
        } else {
            gone()
        };
        BaseButton::new(self.id)
            .accessibility_label(says)
            .track_focus(&focus)
            .flex_none()
            .max_w_full()
            .w(grown(width))
            .h(grown(height))
            .rounded(grown(PICTURE_CORNER))
            .border_1()
            .border_color(if focused {
                palette.ink
            } else {
                palette.quiet.opacity(EDGE_INK)
            })
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                self.view
                    .update(cx, |view, cx| view.show_picture(&self.of, &self.image, cx))
                    .ok();
            })
            .child(
                div()
                    .debug_selector(move || format!("picture-{}", shown.number))
                    .size_full()
                    .child(drawn),
            )
    }
}

/// `entry` as a row to pick, for a list that stands elsewhere than in the conversation.
pub fn pick_row(
    id: SharedString,
    entry: Entry,
    marked: bool,
    palette: Palette,
    view: WeakEntity<GlutWindow>,
) -> AnyElement {
    PickRow {
        id,
        entry,
        marked,
        mono: None,
        in_use: t().in_use,
        palette,
        of: None,
        view,
    }
    .into_any_element()
}

/// An entry of a list to pick from: a stop for the Tab key that shows where the keys are.
#[derive(IntoElement)]
struct PickRow {
    id: SharedString,
    entry: Entry,
    /// Enter in the field over the list takes this one.
    marked: bool,
    /// The monospaced family, for a name that is written as it stands.
    mono: Option<SharedString>,
    in_use: &'static str,
    palette: Palette,
    /// The session whose list it stands in; none where the window itself asks.
    of: Option<String>,
    view: WeakEntity<GlutWindow>,
}

impl RenderOnce for PickRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = self.palette;
        let focus = window
            .use_keyed_state(
                SharedString::from(format!("{}/focus", self.id)),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let hover = palette.ink.opacity(HOVER_INK);
        let Entry {
            name,
            about,
            now,
            does,
        } = self.entry;
        let spoken: Vec<&str> = [name.as_str(), about.as_str()]
            .into_iter()
            .chain(now.then_some(self.in_use))
            .filter(|part| !part.is_empty())
            .collect();
        let (spoken, of, view) = (spoken.join(", "), self.of, self.view);
        BaseButton::new(self.id)
            .accessibility_label(spoken)
            .debug_selector(|| "entry".into())
            .track_focus(&focus)
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_start()
            .gap(grown(ROW_GAP))
            .w_full()
            .h(grown(ROW_HEIGHT))
            .px(grown(ROW_PAD))
            .text_sm()
            .text_color(palette.ink)
            .border_1()
            .border_color(if focused {
                palette.ink
            } else {
                transparent_black()
            })
            .rounded(grown(BLOCK_CORNER))
            .when(self.marked, |row| row.bg(hover))
            .hover(move |style| style.bg(hover))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                view.update(cx, |view, cx| view.pick(of.as_deref(), does.clone(), cx))
                    .ok();
            })
            .child(
                div()
                    .flex_none()
                    .when(!about.is_empty(), |name| name.max_w(relative(NAME_MOST)))
                    .truncate()
                    // Cut off at the line's edge, a letter needs the room below it.
                    .line_height(relative(TARGET_LINE))
                    .when_some(self.mono, |name, mono| name.font_family(mono).text_xs())
                    .child(SharedString::from(name)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .line_height(relative(TARGET_LINE))
                    .text_color(palette.quiet)
                    .child(SharedString::from(about)),
            )
            .when(now, |row| {
                row.child(Icon::new(IconName::Check).small().text_color(palette.ink))
            })
    }
}

/// How far the task list `items` came, in words.
pub fn tasks_title(items: &[TodoItem], stale: Option<u32>, texts: &'static Texts) -> String {
    let done = items
        .iter()
        .filter(|item| item.status == TodoStatus::Done)
        .count();
    let counted = [
        ("done", &done.to_string()),
        ("all", &items.len().to_string()),
    ];
    let title = fill(
        texts.tasks,
        &counted.map(|(name, n)| (name, n as &dyn std::fmt::Display)),
    );
    match stale {
        Some(steps) => format!("{title} · {}", tr!(list_stale, n = steps)),
        None => title,
    }
}

/// What the step `call` took: its time, and an agent's model — where it is not `speaks`, the one that sent it —, steps
/// and tokens.
pub fn agent_facts(call: &Call, speaks: Option<&str>, texts: &'static Texts) -> Vec<String> {
    let mut facts: Vec<String> = Vec::new();
    if let Some(inner) = &call.inner {
        let model = inner
            .model
            .as_deref()
            .filter(|model| Some(*model) != speaks);
        facts.extend(model.map(|model| model.rsplit('/').next().unwrap_or(model).to_owned()));
        let steps = inner.calls().count();
        if steps > 0 {
            facts.push(fill(texts.step_count, &[("n", &steps)]));
        }
        if inner.tokens() > 0 {
            let tokens = text::tokens_short(inner.tokens() as usize);
            facts.push(fill(texts.live_tokens, &[("n", &tokens)]));
        }
    }
    facts.extend(call.ran().map(text::elapsed));
    facts
}

/// Whether nothing of the model's comes any more before the owner's next message.
fn ends_turn(after: &[Said]) -> bool {
    !after
        .iter()
        .take_while(|said| !matches!(said, Said::Mine { .. } | Said::Letter(_)))
        .any(|said| matches!(said, Said::Answer { .. } | Said::Thinking { .. }))
}

/// What the conversation is at: the step that runs, the thought or the answer that grows; `None` where nothing says.
pub fn doing(talk: &Talk, texts: &'static Texts) -> Option<String> {
    let running = talk
        .calls()
        .rev()
        .find(|call| call.state == CallState::Running);
    if let Some(call) = running {
        return Some(format!("{} {}", verb(call, texts), call.target));
    }
    match talk.said.last()? {
        Said::Thinking { live: true, .. } => Some(tr!(live_thinking).to_owned()),
        Said::Answer { calls, .. } if calls.is_empty() => Some(tr!(live_writing).to_owned()),
        _ => None,
    }
}

/// What a step does, in the owner's words; an MCP server's tool by the server's name and its own.
pub fn verb(call: &Call, texts: &'static Texts) -> String {
    if call.renames {
        return texts.step_rename.to_owned();
    }
    named(&call.name, texts)
}

/// What a question about the tool `name` is about, as [`verb`] says it. Glut words a rename's `target` itself; the
/// tool's other questions name the file they read.
pub fn asked(name: &str, target: &str, texts: &'static Texts) -> String {
    if name == LSP && target.starts_with(RENAME) {
        return texts.step_rename.to_owned();
    }
    named(name, texts)
}

/// What the tool `name` does, as [`verb`] says it.
fn named(name: &str, texts: &'static Texts) -> String {
    if let Some(verb) = kind(name, texts).1 {
        return verb.to_owned();
    }
    // A server's or a plugin's.
    let served = ["mcp__", "plugin__"]
        .iter()
        .find_map(|begins| name.strip_prefix(begins))
        .and_then(|name| name.split_once("__"));
    served.map_or_else(
        || name.to_owned(),
        |(server, tool)| format!("{server}: {tool}"),
    )
}

/// What Glut's own tool `name` does, in the owner's words; none for one of someone else's.
pub fn verb_of(name: &str, texts: &'static Texts) -> Option<&'static str> {
    kind(name, texts).1
}

/// The sign of the tool `name` and what it does, in the owner's words; a tool of someone else's keeps its name.
fn kind(name: &str, texts: &'static Texts) -> (IconName, Option<&'static str>) {
    match name {
        "read_file" | "read_full_result" => (IconName::FileText, Some(texts.step_read)),
        "list_dir" => (IconName::Folder, Some(texts.step_list)),
        "edit_file" => (IconName::Pencil, Some(texts.step_edit)),
        "write_file" => (IconName::File, Some(texts.step_write)),
        "bash" => (IconName::SquareTerminal, Some(texts.step_run)),
        OWN => (IconName::SquareTerminal, Some(texts.step_own)),
        "bash_output" => (IconName::SquareTerminal, Some(texts.step_read)),
        "kill_shell" => (IconName::SquareTerminal, Some(texts.step_stop)),
        "codemode" => (IconName::SquareTerminal, Some(texts.step_script)),
        "exit_plan" => (IconName::Map, Some(texts.step_plan)),
        "skill" => (IconName::BookOpen, Some(texts.step_skill)),
        "memory" => (IconName::BookOpen, Some(texts.step_memory)),
        "lsp" | "outline" => (IconName::Search, Some(texts.step_lookup)),
        "glut_file" => (IconName::File, Some(texts.step_write)),
        "grep" | "glob" | "search" | "web_search" => (IconName::Search, Some(texts.step_search)),
        "web_fetch" => (IconName::Globe, Some(texts.step_fetch)),
        "task" => (IconName::Bot, Some(texts.step_agent)),
        "tell" => (IconName::MessageSquare, Some(texts.step_tell)),
        "who" => (IconName::Bot, Some(texts.step_who)),
        "start_helpers" => (IconName::Bot, Some(texts.step_helpers)),
        "take_work" => (IconName::FileDiff, Some(texts.step_take)),
        NETWORK_TOOL => (IconName::Globe, Some(texts.step_connect)),
        _ => (IconName::Settings2, None),
    }
}

#[cfg(test)]
mod tests {
    use glut::Event;
    use glut_app::tr;

    // Not all of the module: its `gpui_kit::*` brings a `test` of its own.
    use super::{TodoItem, TodoStatus, asked, doing, ends_turn, kind, tasks_title, verb};
    use crate::talk::{Said, Talk};
    use crate::texts::t;

    fn talk(events: &[Event]) -> Talk {
        let mut talk = Talk::default();
        for event in events {
            talk.event(event);
        }
        talk
    }

    fn call(name: &str, arguments: &str) -> Event {
        Event::tool_call(1, "c1", name, arguments)
    }

    fn says(text: &str) -> Event {
        Event::AssistantText {
            turn: 1,
            text: text.into(),
        }
    }

    #[test]
    fn a_list_not_told_for_long_says_so_beside_its_count() {
        let texts = t();
        let items = [TodoStatus::Done, TodoStatus::Pending].map(|status| TodoItem {
            text: "a task".into(),
            status,
        });
        assert_eq!(tasks_title(&items, None, texts), "Tasks: 1 of 2");
        assert_eq!(
            tasks_title(&items, Some(18), texts),
            "Tasks: 1 of 2 · not updated for 18 steps"
        );
    }

    #[test]
    fn every_tool_of_glut_is_named_in_the_owners_words() {
        let tools = [
            "bash",
            "bash_output",
            "kill_shell",
            "read_file",
            "list_dir",
            "write_file",
            "edit_file",
            "glob",
            "grep",
            "web_fetch",
            "task",
            "skill",
            "memory",
            "lsp",
            "outline",
            "codemode",
            "exit_plan",
            "glut_file",
        ];
        for tool in tools {
            assert!(kind(tool, t()).1.is_some(), "{tool}");
        }
    }

    #[test]
    fn a_servers_tool_is_named_by_the_server_and_itself() {
        let talk = talk(&[call("mcp__sentry__search_issues", "{}")]);
        let named = talk.calls().next().map(|call| verb(call, t()));
        assert_eq!(named.as_deref(), Some("sentry: search_issues"));
    }

    #[test]
    fn a_rename_across_the_project_is_called_a_change() {
        let rename = r#"{"op":"rename","path":"a.rs","line":1,"symbol":"x","new_name":"y"}"#;
        let named = |arguments: &str| {
            let talk = talk(&[call("lsp", arguments)]);
            talk.calls().next().map(|call| verb(call, t()))
        };
        assert_eq!(named(rename).as_deref(), Some(t().step_rename));
        let hover = r#"{"op":"hover","path":"a.rs"}"#;
        assert_eq!(named(hover).as_deref(), Some(t().step_lookup));
        let question = "rename x → y: 3 place(s) in 2 file(s): a.rs, b.rs";
        assert_eq!(asked("lsp", question, t()), t().step_rename);
        assert_eq!(asked("lsp", "src/a.rs", t()), t().step_lookup);
    }

    #[test]
    fn the_line_over_the_field_says_what_goes_on_now() {
        let step = [says("I look."), call("read_file", r#"{"path":"a.rs"}"#)];
        let reading = format!("{} a.rs", t().step_read);
        assert_eq!(doing(&talk(&step), t()), Some(reading));
        let answered = Event::tool_result(1, "c1", "read_file", true, "text");
        let [first, second] = step;
        assert_eq!(doing(&talk(&[first, second, answered]), t()), None);
        assert_eq!(
            doing(&talk(&[says("Done.")]), t()).as_deref(),
            Some(tr!(live_writing))
        );
    }

    #[test]
    fn only_a_turns_last_answer_can_be_copied_whole() {
        let mut talk = talk(&[says("First."), call("bash", "{}"), says("Last.")]);
        talk.mine("And now?", &[]);
        let ends: Vec<bool> = (0..talk.said.len())
            .filter(|at| matches!(talk.said[*at], Said::Answer { .. }))
            .map(|at| ends_turn(&talk.said[at + 1..]))
            .collect();
        assert_eq!(ends, [false, true]);
    }
}
