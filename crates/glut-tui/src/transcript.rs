//! The stream (T2, T6): the session as blocks — the owner's messages, Glut's answers as they stream, one line per tool
//! call that unfolds, notes. Each block is wrapped to the screen's width once and kept until it changes, so a long
//! session costs only the blocks that are on the screen.
//!
//! A subagent (`task`, T18) is a tile in its parent's stream — its task, its live line, its calls and tokens — and
//! keeps a stream of its own that the owner opens as a view; a subagent's subagents are tiles in that stream.

use glut::model::Role;
use glut::{Event, background};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::diagrams::Fresh;
use crate::markdown::{Drawings, Drawn};
use crate::store::Session;
pub use crate::text::{Thinking, Tone, clean, cut, glut_note, hides, tokens_short, wrap};
use crate::theme;
use glut_app::calls;
use glut_app::diff::Change;
use glut_app::spoken::{self, Spoken};
use glut_app::watch;

/// The tool that starts a subagent.
const TASK: &str = "task";

/// How many lines of a tool's result an unfolded tool line shows.
const RESULT_LINES: usize = 40;
/// How many lines of a change — an edit's, a step's (`/steps`) — the stream shows.
const DIFF_LINES: usize = 600;

/// How a tool call stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolState {
    Running,
    Done,
    Failed,
    Refused,
}

/// One block of the stream.
#[derive(Debug, Clone)]
pub enum Kind {
    Owner(String),
    /// Glut's text; `streaming` while it still grows.
    Answer {
        text: String,
        streaming: bool,
    },
    Tool {
        id: String,
        name: String,
        target: String,
        state: ToolState,
        /// The gate's word when it was not a plain allow: the owner's own, a refusal's reason.
        gate: Option<String>,
        /// The change an `edit_file` call asks for: its size stands on the line, its lines under it.
        edit: Option<Box<calls::Edit>>,
        output: String,
        unfolded: bool,
        /// How deep in subagents the call is (HS8): 0 for the session's own.
        depth: u32,
    },
    Note {
        text: String,
        tone: Tone,
    },
    /// A subagent (T18): a tile here, its own stream inside.
    Agent(Box<Agent>),
    /// An image (T46): the owner's under their message, `read_file`'s under its call — drawn as `/images` says,
    /// its line under it.
    Picture(glut::images::Image),
    /// The model's thinking (T8), shown as the owner chose: hidden, a folded line, or open.
    Thinking {
        text: String,
        streaming: bool,
        /// Opened (or, in the open mode, folded) by hand.
        flipped: bool,
    },
}

impl Kind {
    /// What the reading mode's `c` copies (TUI9a): the text as written — a tool's whole output, its call where it
    /// has none.
    pub fn copied(&self) -> String {
        match self {
            Kind::Owner(text)
            | Kind::Answer { text, .. }
            | Kind::Note { text, .. }
            | Kind::Thinking { text, .. } => text.clone(),
            Kind::Tool {
                name,
                target,
                output,
                ..
            } => {
                if output.is_empty() {
                    format!("{name} {target}")
                } else {
                    output.clone()
                }
            }
            Kind::Agent(agent) => agent.task.clone(),
            Kind::Picture(image) => image.label(),
        }
    }
}

/// A subagent the parent started with `task`: what the tile shows and the stream its view shows.
#[derive(Debug, Clone)]
pub struct Agent {
    /// The parent's `task` call.
    pub id: String,
    /// What it does, as the parent's model labelled it.
    pub task: String,
    pub state: ToolState,
    /// The gate's word on the `task` call when it was not a plain allow.
    pub gate: Option<String>,
    /// What it answered, or why it stopped.
    pub answer: String,
    /// Its own stream, its subagents as tiles in it.
    pub stream: Transcript,
    /// Its own tool calls, its subagents' not counted.
    pub calls: u32,
    /// Tokens of every model call in it, its subagents' included.
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// The last thing it did, for the tile.
    pub live: String,
    /// Characters of thinking or text streamed since its last reply ended: a sign of life while a model thinks for
    /// minutes before its first call (the owner took one for stuck).
    streamed: usize,
    /// The model a named agent runs on (T37a), as its stream's start says; `None` for a plain subagent.
    pub model: Option<String>,
    /// Whether its `task` call named an agent.
    named: bool,
    /// When it started and ended, as this window saw it (T69): a stream read back from a kept session saw neither.
    started: Option<std::time::Instant>,
    ended: Option<std::time::Instant>,
    /// Its number where it runs beside the turns (#135): its call is answered before it ends, and a turn's end is not
    /// its own.
    pub beside: Option<u64>,
}

impl Agent {
    /// How long it ran, or runs; `None` for less than a second — a stream read back from a kept session ran none.
    pub fn ran(&self) -> Option<std::time::Duration> {
        let started = self.started?;
        let ran = self
            .ended
            .unwrap_or_else(std::time::Instant::now)
            .saturating_duration_since(started);
        (ran.as_secs() >= 1).then_some(ran)
    }

    /// `state` with the size streamed so far, counted as the thinking's header counts it.
    fn streaming(&self, state: &str) -> String {
        tr!(
            thought_size,
            state = state,
            size = tokens_short(self.streamed.div_ceil(4))
        )
        .to_string()
    }

    /// It ended: its time stops.
    fn end(&mut self) {
        self.ended.get_or_insert_with(std::time::Instant::now);
    }

    /// It came back, `answered` or not: what still ran inside it ended with it.
    fn came_back(&mut self, answered: bool, answer: String) {
        self.stream.settle();
        self.live.clear();
        self.end();
        self.state = if answered {
            ToolState::Done
        } else {
            ToolState::Failed
        };
        self.answer = answer;
    }

    /// Takes in one event the subagent reported (unwrapped once: its own events at depth 0, its subagents' still
    /// wrapped).
    fn take(&mut self, event: &Event) {
        if let Event::Usage {
            input_tokens,
            output_tokens,
            ..
        } = innermost(event)
        {
            self.input_tokens += input_tokens;
            self.output_tokens += output_tokens;
        }
        if matches!(event, Event::Usage { .. } | Event::ToolCall { .. }) {
            self.streamed = 0;
        }
        match event {
            Event::Started { model, .. } if self.named => self.model = Some(model.clone()),
            Event::ToolCall {
                name, arguments, ..
            } => {
                self.calls += 1;
                self.live = doing(name, arguments);
            }
            Event::TextDelta { text, .. } => {
                self.streamed += text.chars().count();
                self.live = self.streaming(tr!(agent_writing));
            }
            Event::ReasoningDelta { text, .. } => {
                self.streamed += text.chars().count();
                self.live = self.streaming(tr!(thinking_live));
            }
            Event::AssistantText { text, .. } => {
                if let Some(line) = text.lines().find(|line| !line.trim().is_empty()) {
                    self.live = line.trim().to_owned();
                }
            }
            Event::Sub { event, .. } => {
                if let Event::ToolCall {
                    name, arguments, ..
                } = innermost(event)
                {
                    self.live = format!("↳ {}", doing(name, arguments));
                }
            }
            _ => {}
        }
        self.stream.take(event);
    }
}

/// The event inside every wrapping of nested runs.
fn innermost(event: &Event) -> &Event {
    match event {
        Event::Sub { event, .. } => innermost(event),
        other => other,
    }
}

/// A block and its wrapped lines for the width they were made for.
#[derive(Debug, Clone)]
pub struct Block {
    pub kind: Kind,
    /// The lines made last, for the width and way of showing thinking they were made for.
    wrapped: Option<(u16, Thinking, Vec<Line<'static>>)>,
    /// Those lines as text, made once for them: what the search looks through (T47).
    texts: Option<Vec<String>>,
    /// The drawings among those lines, an answer's alone, and how the owner has them stand.
    drawn: Drawn,
    drawings: Drawings,
}

impl Block {
    fn new(kind: Kind) -> Self {
        Block {
            kind,
            wrapped: None,
            texts: None,
            drawn: Drawn::default(),
            drawings: Drawings::default(),
        }
    }

    /// The block changed: its lines are made again when next drawn.
    fn touch(&mut self) {
        self.wrapped = None;
        self.texts = None;
    }

    /// Whether a code block in it is drawn, or could be: the owner turns such an answer to its source and back.
    pub fn has_drawings(&self) -> bool {
        !self.drawn.rows.is_empty()
    }

    /// Whether its line `at` belongs to a drawing, or to the source of one.
    pub fn draws_at(&self, at: usize) -> bool {
        self.drawn.rows.iter().any(|rows| rows.contains(&at))
    }

    /// Whether its line `at` is a row of a drawing's picture.
    pub fn is_blank_at(&self, at: usize) -> bool {
        self.drawn.blank.iter().any(|rows| rows.contains(&at))
    }

    /// Where its line `at` stands once its drawings are laid out as they came: what stands below one keeps its
    /// distance to it, and a line of one stays in it.
    fn moved(&mut self, at: usize, fresh: &[Fresh], width: u16, thinking: Thinking) -> usize {
        let before = self.drawn.rows.clone();
        for fresh in fresh {
            self.touch_drawings(*fresh);
        }
        let last = self.lines(width, thinking).len().saturating_sub(1);
        let above = before.iter().rposition(|rows| rows.start <= at);
        let moved = above.and_then(|above| {
            let (was, is) = (&before[above], self.drawn.rows.get(above)?);
            Some(if at < was.end {
                is.start + (at - was.start).min(is.len().saturating_sub(1))
            } else {
                is.end + (at - was.end)
            })
        });
        moved.unwrap_or(at).min(last)
    }

    /// Lays its drawings out anew where `fresh` changes them.
    fn touch_drawings(&mut self, fresh: Fresh) {
        let is_touched = match &mut self.kind {
            Kind::Agent(agent) => {
                agent.stream.touch_drawings(fresh);
                false
            }
            Kind::Answer { text, .. } => match fresh {
                Fresh::Drawers => text.contains("```") || text.contains("~~~"),
                Fresh::Drawing => self.drawn.waits,
                Fresh::Room => self.has_drawings(),
            },
            _ => false,
        };
        if is_touched {
            self.touch();
        }
    }

    /// Whether a picture stands in it.
    pub fn shows_a_picture(&self) -> bool {
        !self.drawn.sheets.is_empty()
    }

    /// The block's lines at `width` where no picture can stand among them: in the terminal's scrollback.
    pub fn lines_in_words(&mut self, width: u16, thinking: Thinking) -> Vec<Line<'static>> {
        let lines = self.lines(width, thinking).to_vec();
        if self.shows_a_picture() {
            return render(&self.kind, width, thinking, Drawings::AsSource).0;
        }
        lines
    }

    /// Its lines' texts given up: the search that read them closed.
    pub fn forget_texts(&mut self) {
        self.texts = None;
    }

    /// The block's lines as text at `width`, made once for each making of its lines (T47: the search reads them at
    /// every frame it is open).
    pub fn texts(&mut self, width: u16, thinking: Thinking) -> &[String] {
        self.lines(width, thinking);
        if self.texts.is_none() {
            let made = self
                .wrapped
                .as_ref()
                .map(|(_, _, lines)| lines.iter().map(crate::select::text_of).collect())
                .unwrap_or_default();
            self.texts = Some(made);
        }
        self.texts.as_deref().unwrap_or(&[])
    }

    /// The block's lines at `width`, made once per change, width and way of showing thinking.
    pub fn lines(&mut self, width: u16, thinking: Thinking) -> &[Line<'static>] {
        if self
            .wrapped
            .as_ref()
            .is_none_or(|(at, shown, _)| *at != width || *shown != thinking)
        {
            let (lines, drawn) = render(&self.kind, width, thinking, self.drawings);
            self.drawn = drawn;
            self.wrapped = Some((width, thinking, lines));
            self.texts = None;
            LAYOUTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        self.wrapped
            .as_ref()
            .map(|(_, _, lines)| lines.as_slice())
            .unwrap_or(&[])
    }
}

/// How many times a block's lines were made, in every stream: a search's matches stand while it has not changed — the
/// block count and the line count alone miss a line that grows as the answer streams (T47).
static LAYOUTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many times a block's lines were made so far.
pub fn layouts() -> u64 {
    LAYOUTS.load(std::sync::atomic::Ordering::Relaxed)
}

/// The whole stream.
#[derive(Debug, Default, Clone)]
pub struct Transcript {
    pub blocks: Vec<Block>,
    /// How the model's thinking is shown.
    pub thinking: Thinking,
}

impl Transcript {
    /// A message under the owner's role, read back as what it is: their words, what another agent said, what Glut told
    /// the model of something they did.
    fn push_spoken(&mut self, message: &str) {
        match spoken::of(message) {
            Spoken::Owner(words) => self.push(Kind::Owner(words.into_owned())),
            Spoken::Ran(command, ran) => self.push(Kind::Tool {
                id: String::new(),
                name: "!".to_owned(),
                target: clean(command),
                state: if ran.ok {
                    ToolState::Done
                } else {
                    ToolState::Failed
                },
                gate: None,
                edit: None,
                output: ran.output,
                unfolded: false,
                depth: 0,
            }),
            Spoken::Other(says, pane) => self.note(says, pane.map_or(Tone::Heed, Tone::Pane)),
            Spoken::Told(says) => self.note(says, Tone::Quiet),
            Spoken::Glut => {}
        }
    }

    /// `session`'s stream as it was: the owner's messages, the answers, a line for each tool call with its result.
    pub fn replay(&mut self, session: &Session) {
        for message in &session.conversation {
            match message.role {
                Role::User => {
                    if let Some(text) = &message.content {
                        if let Some(told) = background::told_in(text) {
                            self.came_back(told);
                        }
                        self.push_spoken(text);
                        // Its images under the words, as they stood when it was sent (T46).
                        for image in &message.images {
                            self.push(Kind::Picture(image.clone()));
                        }
                    }
                }
                Role::Assistant => {
                    if let Some(text) = message
                        .content
                        .as_deref()
                        .filter(|text| !text.trim().is_empty())
                    {
                        self.push(Kind::Answer {
                            text: text.to_owned(),
                            streaming: false,
                        });
                    }
                    for call in &message.tool_calls {
                        let call = glut::inside::call(call.clone(), &session.cwd);
                        self.take(&glut::Event::ToolCall {
                            turn: 0,
                            id: call.id,
                            name: call.function.name,
                            arguments: call.function.arguments,
                        });
                    }
                }
                Role::Tool => {
                    if let Some(id) = &message.tool_call_id {
                        let output = message.content.clone().unwrap_or_default();
                        // A subagent that ran on: its call's answer says so, a later message what it found.
                        if let Some(number) = background::runs_on_in(&output) {
                            self.runs_beside(id, number);
                            continue;
                        }
                        self.take(&glut::Event::ToolResult {
                            turn: 0,
                            id: id.clone(),
                            name: String::new(),
                            // A failed call's result says so in the loop's own words (AGENTS.md: the `error: `
                            // prefix): read back, it fails again rather than standing as done.
                            ok: !output.starts_with("error: "),
                            output,
                            truncated: false,
                        });
                        // The images it showed, under it (T46).
                        self.show_pictures(id, &message.images);
                    }
                }
                Role::System => {}
            }
        }
        // A call whose answer the conversation does not hold was cut off — a subagent's tile too.
        self.settle_all();
    }

    /// The subagent of the `task` call `id` runs beside the turns, as `number` (#135).
    pub fn runs_beside(&mut self, id: &str, number: u64) {
        if let Some(block) = self.tool(id)
            && let Kind::Agent(agent) = &mut block.kind
        {
            agent.beside = Some(number);
        }
    }

    /// Whether the subagent of the `task` call `id`, the latest of that id, runs beside the turns, or did.
    pub fn is_beside(&self, id: &str) -> bool {
        let mut agents = self
            .blocks
            .iter()
            .rev()
            .filter_map(|block| match &block.kind {
                Kind::Agent(agent) => Some(agent),
                _ => None,
            });
        let agent = agents.find(|agent| agent.id == id);
        agent.is_some_and(|agent| agent.beside.is_some())
    }

    /// The tile of the subagent that ran beside the turns as `number`.
    fn beside(&mut self, number: u64) -> Option<&mut Block> {
        self.blocks
            .iter_mut()
            .rev()
            .find(|block| matches!(&block.kind, Kind::Agent(agent) if agent.beside == Some(number)))
    }

    /// A step of the subagent that runs beside the turns as `number`.
    pub fn beside_did(&mut self, number: u64, event: &Event) {
        if let Some(block) = self.beside(number)
            && let Kind::Agent(agent) = &mut block.kind
        {
            agent.take(event);
            block.touch();
        }
    }

    /// The subagent that ran beside the turns as `number` came to its end, for `reason`.
    pub fn beside_ended(
        &mut self,
        number: u64,
        reason: glut::FinishReason,
        answer: Option<String>,
    ) {
        let answered = reason == glut::FinishReason::Answered;
        // As a call that waited for one says it.
        let answer = answer.unwrap_or_else(|| match answered {
            true => String::new(),
            false => format!("error: the subagent stopped without answering: {reason:?}"),
        });
        if let Some(block) = self.beside(number)
            && let Kind::Agent(agent) = &mut block.kind
        {
            agent.came_back(answered, answer);
            block.touch();
        }
    }

    /// What a kept conversation tells of a subagent that ran beside its turns, in its tile.
    fn came_back(&mut self, told: background::Told) {
        if let Some(block) = self.beside(told.number)
            && let Kind::Agent(agent) = &mut block.kind
        {
            agent.came_back(told.answered, told.text.unwrap_or_default());
            block.touch();
        }
    }

    /// The images a tool's answer showed (T46), under its call — once, when the turn's conversation is back. Returns
    /// where they went in and how many: blocks after them moved on by that many.
    pub fn show_pictures(
        &mut self,
        call: &str,
        images: &[glut::images::Image],
    ) -> Option<(usize, usize)> {
        // Most results show none, and the call is near the end: a resumed session's thousands of results would
        // each walk the whole stream otherwise (T47).
        if images.is_empty() {
            return None;
        }
        let at = self
            .blocks
            .iter()
            .rposition(|block| matches!(&block.kind, Kind::Tool { id, .. } if id == call))?;
        if matches!(
            self.blocks.get(at + 1).map(|block| &block.kind),
            Some(Kind::Picture(_))
        ) {
            return None;
        }
        for (offset, image) in images.iter().enumerate() {
            self.blocks
                .insert(at + 1 + offset, Block::new(Kind::Picture(image.clone())));
        }
        Some((at + 1, images.len()))
    }

    pub fn push(&mut self, kind: Kind) {
        self.blocks.push(Block::new(kind));
    }

    /// The note at `index` with a new text and tone: a note that said what waits says what came of it. `false` where
    /// the block there is no note (the stream was cleared meanwhile).
    pub fn renote(&mut self, index: usize, text: String, tone: Tone) -> bool {
        let Some(block) = self.blocks.get_mut(index) else {
            return false;
        };
        let Kind::Note {
            text: old,
            tone: was,
        } = &mut block.kind
        else {
            return false;
        };
        *old = text;
        *was = tone;
        block.touch();
        true
    }

    pub fn note(&mut self, text: impl Into<String>, tone: Tone) {
        self.push(Kind::Note {
            text: text.into(),
            tone,
        });
    }

    /// Takes in one step of a run.
    pub fn take(&mut self, event: &Event) {
        self.take_at(event, 0);
    }

    fn take_at(&mut self, event: &Event, depth: u32) {
        match event {
            Event::ReasoningDelta { text, .. } if depth == 0 => self.think(text),
            Event::TextDelta { text, .. } if depth == 0 => {
                self.close_thinking();
                self.stream(text)
            }
            Event::AssistantText { text, .. } if depth == 0 => self.answered(text),
            // The owner's message sent while Glut worked, where the run took it in.
            Event::Steered { text, .. } if depth == 0 => {
                self.close_answer();
                self.close_thinking();
                self.push(Kind::Owner(text.clone()));
            }
            Event::ToolCall {
                id,
                name,
                arguments,
                ..
            } => {
                // A streamed answer (or thinking) that stopped for a tool call is complete: the call comes after it.
                self.close_answer();
                self.close_thinking();
                if name == TASK && depth == 0 {
                    // A named agent heads its tile by its name (T37a).
                    let agent = serde_json::from_str::<serde_json::Value>(arguments)
                        .ok()
                        .and_then(|value| value.get("agent")?.as_str().map(str::to_owned))
                        .filter(|agent| !agent.trim().is_empty());
                    let order = calls::about(name, arguments);
                    let task = match &agent {
                        Some(agent) => format!("{agent}: {order}"),
                        None => order,
                    };
                    self.push(Kind::Agent(Box::new(Agent {
                        id: id.clone(),
                        task,
                        state: ToolState::Running,
                        gate: None,
                        answer: String::new(),
                        stream: Transcript {
                            thinking: self.thinking,
                            ..Transcript::default()
                        },
                        calls: 0,
                        input_tokens: 0,
                        output_tokens: 0,
                        live: tr!(agent_starting).into(),
                        streamed: 0,
                        model: None,
                        named: agent.is_some(),
                        started: Some(std::time::Instant::now()),
                        ended: None,
                        beside: None,
                    })));
                    return;
                }
                self.push(Kind::Tool {
                    id: id.clone(),
                    name: name.clone(),
                    target: calls::about(name, arguments),
                    state: ToolState::Running,
                    gate: None,
                    edit: calls::change(name, arguments).map(Box::new),
                    output: String::new(),
                    unfolded: false,
                    depth,
                });
            }
            Event::Permission {
                id,
                tool,
                target,
                allowed,
                reason,
                ..
            } => {
                if let Some(block) = self.tool(id) {
                    let aside = match &block.kind {
                        Kind::Tool { name, .. } => watch::beside_the_call(name, tool, target),
                        _ => None,
                    };
                    if let Some((state, gate)) = judged(&mut block.kind) {
                        let word = watch::beside(*allowed, reason);
                        match aside {
                            None => {
                                if !allowed {
                                    *state = ToolState::Refused;
                                }
                                *gate = word.or_else(|| gate.take());
                            }
                            // The call goes on: only what it wanted beside it was judged.
                            Some(aside) => {
                                let word = word.map(|word| format!("{}: {word}", aside.name()));
                                *gate = word.or_else(|| gate.take());
                            }
                        }
                    }
                    block.touch();
                }
            }
            // T58: said beside the call, as the gate's word is — the placeholders stand in its output.
            Event::Masked { id, hidden, .. } => {
                if let Some(block) = self.tool(id)
                    && let Kind::Tool { gate, .. } = &mut block.kind
                {
                    let said = tr!(secrets_hidden_note, n = hidden.len()).to_string();
                    *gate = Some(match gate.take() {
                        Some(was) => format!("{was} · {said}"),
                        None => said,
                    });
                    block.touch();
                }
            }
            Event::ToolResult { id, ok, output, .. } => {
                if let Some(block) = self.tool(id) {
                    let kept = match &mut block.kind {
                        // One beside the turn is told of by its own end.
                        Kind::Agent(agent) if agent.beside.is_some() => None,
                        Kind::Tool {
                            state,
                            output: kept,
                            ..
                        } => Some((state, kept)),
                        Kind::Agent(agent) => {
                            // What still ran inside it ended with it.
                            agent.stream.settle();
                            agent.live.clear();
                            agent.end();
                            Some((&mut agent.state, &mut agent.answer))
                        }
                        _ => None,
                    };
                    if let Some((state, kept)) = kept {
                        if *state != ToolState::Refused {
                            *state = if *ok {
                                ToolState::Done
                            } else {
                                ToolState::Failed
                            };
                        }
                        kept.clone_from(output);
                    }
                    block.touch();
                }
            }
            Event::Nudged { .. } | Event::Error { .. } if depth == 0 => {
                if let Some((text, tone)) = glut_note(event) {
                    self.note(text, tone);
                }
            }
            // Said below the call in the owner's language, so the lines for the model go from what it wrote.
            Event::ServicesMissed { id, missed, .. } => {
                if let Some(block) = self.tool(id)
                    && let Kind::Tool { output, .. } = &mut block.kind
                {
                    *output = glut::sandbox::asked::without_lines(output, missed);
                    block.touch();
                }
                if let Some((text, tone)) = glut_note(event) {
                    self.note(text, tone);
                }
            }
            // A summary and a mode are said at any depth, as they always were.
            Event::Compacted { .. } | Event::ModeChanged { .. } => {
                if let Some((text, tone)) = glut_note(event) {
                    self.note(text, tone);
                }
            }
            // A subagent's step goes to its tile; one with no tile to go to (none runs) stands indented here.
            Event::Sub {
                depth: inner,
                task,
                event,
            } if depth > 0 || !self.hand_to_agent(task.as_deref(), event) => {
                self.take_at(event, *inner)
            }
            _ => {}
        }
    }

    /// A subagent's event to its tile: the one of its `task` call (T40: several run at once), or — from a log
    /// written before events named it — the last tile still running, as they then ran one at a time.
    fn hand_to_agent(&mut self, task: Option<&str>, event: &Event) -> bool {
        let Some(block) = self
            .blocks
            .iter_mut()
            .rev()
            .find(|block| match (&block.kind, task) {
                (Kind::Agent(agent), Some(task)) => agent.id == task && agent.beside.is_none(),
                (Kind::Agent(agent), None) => agent.state == ToolState::Running,
                _ => false,
            })
        else {
            return false;
        };
        if let Kind::Agent(agent) = &mut block.kind {
            agent.take(event);
        }
        block.touch();
        true
    }

    /// The subagent at `path` — the block's index in this stream, then in its stream, and so on.
    pub fn agent(&mut self, path: &[usize]) -> Option<&mut Agent> {
        let (first, rest) = path.split_first()?;
        let Kind::Agent(agent) = &mut self.blocks.get_mut(*first)?.kind else {
            return None;
        };
        if rest.is_empty() {
            Some(agent)
        } else {
            agent.stream.agent(rest)
        }
    }

    /// The call and the number of the subagent at `path`, where the owner may go on with it as a session of its own:
    /// the run sent it itself, it ended, and no later call has its id.
    pub fn ended_agent(&self, path: &[usize]) -> Option<(&str, Option<u64>)> {
        let [at] = path else {
            return None;
        };
        let Kind::Agent(agent) = &self.blocks.get(*at)?.kind else {
            return None;
        };
        let ended = matches!(agent.state, ToolState::Done | ToolState::Failed);
        (ended && self.is_latest(agent)).then_some((agent.id.as_str(), agent.beside))
    }

    /// Whether no later call of this stream has the id of `agent`: a provider gives one again.
    pub fn is_latest(&self, agent: &Agent) -> bool {
        let same = self
            .blocks
            .iter()
            .rev()
            .find_map(|block| match &block.kind {
                Kind::Agent(other) if other.id == agent.id && other.beside == agent.beside => {
                    Some(&**other)
                }
                _ => None,
            });
        same.is_none_or(|latest| std::ptr::eq(latest, agent))
    }

    /// Every subagent of the stream, each under its parent, with its path (one index per level, so its depth is the
    /// path's length less one).
    pub fn agents(&self) -> Vec<(Vec<usize>, &Agent)> {
        let mut found = Vec::new();
        self.gather(&mut Vec::new(), &mut found);
        found
    }

    fn gather<'a>(&'a self, path: &mut Vec<usize>, found: &mut Vec<(Vec<usize>, &'a Agent)>) {
        for (at, block) in self.blocks.iter().enumerate() {
            if let Kind::Agent(agent) = &block.kind {
                path.push(at);
                found.push((path.clone(), agent));
                agent.stream.gather(path, found);
                path.pop();
            }
        }
    }

    /// How many subagents the session started since the owner's last message: the turn's, as far as it has come.
    pub fn agents_this_turn(&self) -> usize {
        self.blocks
            .iter()
            .rev()
            .take_while(|block| !matches!(block.kind, Kind::Owner(_)))
            .filter(|block| matches!(block.kind, Kind::Agent(_)))
            .count()
    }

    /// The indexes of the blocks that are subagents, in order.
    pub fn agent_blocks(&self) -> Vec<usize> {
        self.blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| matches!(block.kind, Kind::Agent(_)))
            .map(|(at, _)| at)
            .collect()
    }

    /// A piece of the model's thinking as it streams.
    fn think(&mut self, piece: &str) {
        // Thinking after streamed text: the text so far is complete, the thought comes after it.
        self.close_answer();
        if let Some(block) = self.open_thought()
            && let Kind::Thinking { text, .. } = &mut block.kind
        {
            text.push_str(piece);
            block.touch();
            return;
        }
        self.push(Kind::Thinking {
            text: piece.to_owned(),
            streaming: true,
            flipped: false,
        });
    }

    fn close_thinking(&mut self) {
        if let Some(block) = self.open_thought()
            && let Kind::Thinking { streaming, .. } = &mut block.kind
        {
            *streaming = false;
            block.touch();
        }
    }

    /// The thought that still streams. What the owner did meanwhile may stand after it — a note of ⌃T's, a `!!cmd` —,
    /// so it is looked for past that, in this turn: else it would say for good that the model thinks.
    fn open_thought(&mut self) -> Option<&mut Block> {
        self.blocks
            .iter_mut()
            .rev()
            .take_while(|block| !matches!(block.kind, Kind::Owner(_)))
            .find(|block| {
                matches!(
                    block.kind,
                    Kind::Thinking {
                        streaming: true,
                        ..
                    }
                )
            })
    }

    /// Shows the thinking as `thinking` says from now on; a block opened or folded by hand keeps it.
    pub fn show_thinking(&mut self, thinking: Thinking) {
        self.thinking = thinking;
        for block in &mut self.blocks {
            if let Kind::Thinking { flipped, .. } = &mut block.kind {
                *flipped = false;
            }
        }
    }

    /// A piece of Glut's answer as it streams.
    fn stream(&mut self, piece: &str) {
        if let Some(block) = self.blocks.last_mut()
            && let Kind::Answer {
                text,
                streaming: true,
            } = &mut block.kind
        {
            text.push_str(piece);
            block.touch();
            return;
        }
        self.push(Kind::Answer {
            text: piece.to_owned(),
            streaming: true,
        });
    }

    /// The answer's whole text: it replaces what streamed, or stands alone when nothing did. A note may stand after
    /// the streamed part (who serves the answers arrives with the whole reply), so the open answer is looked for
    /// past it.
    fn answered(&mut self, whole: &str) {
        self.close_thinking();
        if let Some(block) = self
            .blocks
            .iter_mut()
            .rev()
            .take_while(|block| matches!(block.kind, Kind::Answer { .. } | Kind::Note { .. }))
            .find(|block| {
                matches!(
                    block.kind,
                    Kind::Answer {
                        streaming: true,
                        ..
                    }
                )
            })
            && let Kind::Answer { text, streaming } = &mut block.kind
        {
            whole.clone_into(text);
            *streaming = false;
            block.touch();
            return;
        }
        if !whole.trim().is_empty() {
            self.push(Kind::Answer {
                text: whole.to_owned(),
                streaming: false,
            });
        }
    }

    fn close_answer(&mut self) {
        if let Some(block) = self.blocks.last_mut()
            && let Kind::Answer { streaming, .. } = &mut block.kind
            && *streaming
        {
            *streaming = false;
            block.touch();
        }
    }

    /// The turn ended: whatever still runs or streams is settled, but for the subagents beside it.
    pub fn settle(&mut self) {
        self.settles(false);
    }

    /// The session ended, or one is read back: nothing runs any more.
    pub fn settle_all(&mut self) {
        self.settles(true);
    }

    fn settles(&mut self, all: bool) {
        self.close_answer();
        self.close_thinking();
        for block in &mut self.blocks {
            match &mut block.kind {
                Kind::Tool { state, .. } if *state == ToolState::Running => {
                    *state = ToolState::Failed;
                    block.touch();
                }
                Kind::Agent(agent)
                    if agent.state == ToolState::Running && (all || agent.beside.is_none()) =>
                {
                    agent.state = ToolState::Failed;
                    agent.stream.settle();
                    agent.live.clear();
                    agent.end();
                    block.touch();
                }
                _ => {}
            }
        }
    }

    fn tool(&mut self, wanted: &str) -> Option<&mut Block> {
        self.blocks
            .iter_mut()
            .rev()
            .find(|block| match &block.kind {
                Kind::Tool { id, .. } => id == wanted,
                Kind::Agent(agent) => agent.id == wanted,
                _ => false,
            })
    }

    /// Every block laid out anew at its next frame: its colours changed (`/theme`).
    pub fn touch_all(&mut self) {
        for block in &mut self.blocks {
            if let Kind::Agent(agent) = &mut block.kind {
                agent.stream.touch_all();
            }
            block.touch();
        }
    }

    /// The pictures of `files` laid out anew: made beside the screen, they are ready now (T47).
    pub fn touch_pictures(&mut self, files: &[std::path::PathBuf]) {
        if files.is_empty() {
            return;
        }
        for block in &mut self.blocks {
            match &mut block.kind {
                Kind::Agent(agent) => agent.stream.touch_pictures(files),
                Kind::Picture(image) if files.contains(&image.path) => block.touch(),
                _ => {}
            }
        }
    }

    /// The answers that show something else after `fresh` laid out anew, in every subagent's stream too.
    pub fn touch_drawings(&mut self, fresh: Fresh) {
        for block in &mut self.blocks {
            block.touch_drawings(fresh);
        }
    }

    /// The same, and where its line `at` stands after: what is being read keeps its place while a drawing takes that of
    /// its source.
    pub fn touch_drawings_at(&mut self, fresh: &[Fresh], at: usize, width: u16) -> usize {
        let thinking = self.thinking;
        let (mut before, mut now) = (0, 0);
        let mut place = None;
        for block in &mut self.blocks {
            let was = block.lines(width, thinking).len();
            let within = (before..before + was).contains(&at).then(|| at - before);
            let moved = block.moved(within.unwrap_or(0), fresh, width, thinking);
            if within.is_some() {
                place = Some(now + moved);
            }
            before += was;
            now += block.lines(width, thinking).len();
        }
        place.unwrap_or(at)
    }

    /// Unfolds every tool line, or — when all are unfolded already — folds them all.
    pub fn unfold_all(&mut self) {
        let open = self.blocks.iter().any(|block| {
            matches!(
                block.kind,
                Kind::Tool {
                    unfolded: false,
                    ..
                }
            )
        });
        for block in &mut self.blocks {
            if let Kind::Tool { unfolded, .. } = &mut block.kind {
                *unfolded = open;
                block.touch();
            }
        }
    }

    /// Folds or unfolds block `at`, when it is a tool line; an answer's drawings turn to their source, or back.
    pub fn toggle(&mut self, at: usize) {
        if let Some(block) = self.blocks.get_mut(at) {
            match &mut block.kind {
                Kind::Tool { unfolded, .. } => *unfolded = !*unfolded,
                Kind::Thinking { flipped, .. } => *flipped = !*flipped,
                Kind::Answer { .. } if !block.drawn.rows.is_empty() => {
                    block.drawings = match block.drawings {
                        Drawings::AsPictures => Drawings::AsSource,
                        Drawings::AsSource => Drawings::AsPictures,
                    };
                }
                _ => return,
            }
            block.touch();
        }
    }
}

/// What a call does, as a tile's live line says it.
fn doing(name: &str, arguments: &str) -> String {
    format!("{name} {}", calls::about(name, arguments))
        .trim_end()
        .to_owned()
}

/// The state and the gate's word of a tool line or a tile.
fn judged(kind: &mut Kind) -> Option<(&mut ToolState, &mut Option<String>)> {
    match kind {
        Kind::Tool { state, gate, .. } => Some((state, gate)),
        Kind::Agent(agent) => Some((&mut agent.state, &mut agent.gate)),
        _ => None,
    }
}

/// A block as lines of the screen's width, and the drawings among them.
fn render(
    kind: &Kind,
    width: u16,
    thinking: Thinking,
    drawings: Drawings,
) -> (Vec<Line<'static>>, Drawn) {
    let mut drawn = Drawn::default();
    let width = usize::from(width.max(8));
    let reading = (width - 2).min(crate::markdown::READING);
    let mut lines = Vec::new();
    match kind {
        Kind::Owner(text) => {
            lines.push(Line::default());
            let style = Style::default().fg(theme::c().owner);
            for (at, row) in wrap(text, reading).into_iter().enumerate() {
                let mark = if at == 0 { "› " } else { "  " };
                lines.push(Line::from(vec![
                    Span::styled(mark, theme::quiet()),
                    Span::styled(row, style),
                ]));
            }
        }
        Kind::Answer { text, streaming } => {
            lines.push(Line::default());
            let (rows, found) = crate::markdown::answer(text, width - 2, *streaming, drawings);
            drawn = found;
            // They stand below the empty line.
            for rows in drawn.rows.iter_mut().chain(&mut drawn.blank) {
                *rows = rows.start + lines.len()..rows.end + lines.len();
            }
            // A dot in the theme's glow marks where the model speaks, its lines kept under the dot's column; the
            // tools' dots below say how each call went (the owner, 2026-10-26).
            for (at, mut row) in rows.into_iter().enumerate() {
                let mark = if at == 0 {
                    Span::styled("● ", theme::glow())
                } else {
                    Span::raw("  ")
                };
                row.spans.insert(0, mark);
                lines.push(row);
            }
            if *streaming {
                lines.push(Line::from(Span::styled("  ▍", theme::glow())));
            }
        }
        Kind::Tool {
            name,
            target,
            state,
            gate,
            edit,
            output,
            unfolded,
            depth,
            ..
        } => {
            let indent = "  ".repeat(*depth as usize);
            let (mark, mark_style) = match state {
                // A ring that fills as the call is done: colour alone tells the two apart to some eyes only.
                ToolState::Running => ("○", theme::glow()),
                ToolState::Done => ("●", Style::default().fg(theme::c().fine)),
                ToolState::Failed => ("✗", Style::default().fg(theme::c().fault)),
                ToolState::Refused => ("⊘", Style::default().fg(theme::c().fault)),
            };
            // The head is one line: the name and the gate's word cut first to what fits, the target gets the rest.
            // A step's change (`/steps`) is read whole and in colour; a tool's result is a glance.
            let diff = name == "diff";
            // T84: the name in its kind's colour, one meaning each; a tool of no kind stays as it was.
            let name_style = theme::tool_hue(name)
                .map_or_else(theme::strong, |hue| theme::strong().fg(theme::soft(hue)));
            let name = cut(&clean(name), 32);
            let gate = gate
                .as_deref()
                .map(|gate| format!("  ({})", cut(&clean(gate), 48)));
            let size = edit.as_ref().map(|edit| format!("  {}", edit.size()));
            let used = indent.len()
                + 2
                + name.width()
                + 1
                + size.as_deref().map_or(0, UnicodeWidthStr::width)
                + gate.as_deref().map_or(0, UnicodeWidthStr::width);
            let room = width.saturating_sub(used).max(8);
            let mut head = vec![
                Span::raw(indent.clone()),
                Span::styled(format!("{mark} "), mark_style),
                Span::styled(name, name_style),
                Span::raw(" "),
                Span::styled(cut(&clean(target), room), theme::quiet()),
            ];
            if let Some(size) = size {
                head.push(Span::raw(size));
            }
            if let Some(gate) = gate {
                head.push(Span::styled(gate, theme::quiet()));
            }
            lines.push(Line::from(head));
            if let Some(edit) = edit.as_ref().filter(|_| *unfolded) {
                edited(edit, &indent, width, &mut lines);
            }
            if *unfolded && !output.is_empty() {
                let shown: Vec<&str> = output.lines().collect();
                let most = if diff { DIFF_LINES } else { RESULT_LINES };
                for row in shown.iter().take(most) {
                    let style = match row.chars().next() {
                        Some('+') if diff && !row.starts_with("+++") => {
                            Style::default().fg(theme::c().fine)
                        }
                        Some('-') if diff && !row.starts_with("---") => {
                            Style::default().fg(theme::c().fault)
                        }
                        Some('@') if diff => theme::glow(),
                        _ => theme::quiet(),
                    };
                    for part in wrap(row, width.saturating_sub(indent.len() + 4)) {
                        lines.push(Line::from(vec![
                            Span::raw(format!("{indent}  │ ")),
                            Span::styled(part, style),
                        ]));
                    }
                }
                if shown.len() > most {
                    lines.push(Line::from(Span::styled(
                        format!("{indent}  │ {}", tr!(more_lines, n = shown.len() - most)),
                        theme::quiet().add_modifier(Modifier::ITALIC),
                    )));
                }
            }
        }
        Kind::Thinking {
            text,
            streaming,
            flipped,
        } => {
            let open = match thinking {
                Thinking::Off => return (lines, drawn),
                Thinking::Folded => *flipped,
                Thinking::Open => !*flipped,
            };
            // About four characters to a token: the size of the thought, not a count to bill by.
            let size = text.chars().count().div_ceil(4);
            let state = if *streaming {
                tr!(thinking_live)
            } else {
                tr!(thought)
            };
            let style = if *streaming {
                theme::glow()
            } else {
                theme::quiet()
            };
            lines.push(Line::default());
            let header = vec![
                Span::styled(if open { "▾ " } else { "▸ " }, style),
                Span::styled(
                    tr!(thought_size, state = state, size = tokens_short(size)),
                    style,
                ),
            ];
            // T84: no flame before a thought — the live line's spinner says the model thinks, and Glimm stands in one
            // place at a time.
            lines.push(Line::from(header));
            if open {
                let italic = theme::quiet().add_modifier(Modifier::ITALIC);
                for row in wrap(text.trim(), reading) {
                    lines.push(Line::from(vec![Span::raw("  "), Span::styled(row, italic)]));
                }
            }
        }
        Kind::Agent(agent) => tile(agent, width, &mut lines),
        Kind::Picture(image) => {
            // Half the stream wide at most, ten rows high, its proportions kept; inline drawing (T46b) stands on
            // the same cells.
            if crate::pictures::drawing() != crate::pictures::Drawing::Off {
                let room = u16::try_from(width.saturating_sub(2) / 2)
                    .unwrap_or(u16::MAX)
                    .max(8);
                let (columns, rows) = crate::pictures::fitted(
                    image.width,
                    image.height,
                    room,
                    crate::pictures::MOST_ROWS,
                );
                if let Some(rows) = crate::pictures::lines(image, columns, rows) {
                    for mut row in rows {
                        row.spans.insert(0, Span::raw("  "));
                        lines.push(row);
                    }
                }
            }
            lines.push(Line::from(Span::styled(
                format!("  {}", image.label()),
                theme::quiet(),
            )));
        }
        Kind::Note { text, tone } => {
            let style = match tone {
                Tone::Quiet => theme::quiet(),
                Tone::Fault => Style::default().fg(theme::c().fault),
                Tone::Fine => Style::default().fg(theme::c().fine),
                Tone::Heed => theme::glow(),
                // Plain, it stands apart in the accent as before T84.
                Tone::Pane(_) if theme::plain() => theme::glow(),
                Tone::Pane(number) => Style::default().fg(theme::soft(theme::pane_hue(*number))),
            };
            // A note may name keys: the reader mode says them in words (TUI9b).
            for (at, row) in points(&crate::motion::spoken_keys(text), reading)
                .into_iter()
                .enumerate()
            {
                let mark = if at == 0 { "· " } else { "  " };
                lines.push(Line::from(vec![
                    Span::styled(mark, theme::quiet()),
                    Span::styled(row, style),
                ]));
            }
        }
    }
    (lines, drawn)
}

/// `text` wrapped at `width`, a point of a list (`• …`) with its further rows under its words.
fn points(text: &str, width: usize) -> Vec<String> {
    const POINT: &str = "• ";
    text.split('\n')
        .flat_map(|line| match line.strip_prefix(POINT) {
            Some(point) => wrap(point, width.saturating_sub(POINT.width()))
                .into_iter()
                .enumerate()
                .map(|(at, row)| format!("{}{row}", if at == 0 { POINT } else { "  " }))
                .collect(),
            None => wrap(line, width),
        })
        .collect()
}

/// What an edit takes and brings, under its line: as `/steps` shows a step's change, in the same colours.
fn edited(edit: &calls::Edit, indent: &str, width: usize, lines: &mut Vec<Line<'static>>) {
    for (change, text) in edit.lines.iter().take(DIFF_LINES) {
        let (sign, style) = match change {
            Change::Same => (' ', theme::quiet()),
            Change::Added => ('+', Style::default().fg(theme::c().fine)),
            Change::Removed => ('-', Style::default().fg(theme::c().fault)),
        };
        for part in wrap(
            &format!("{sign}{text}"),
            width.saturating_sub(indent.len() + 4),
        ) {
            lines.push(Line::from(vec![
                Span::raw(format!("{indent}  │ ")),
                Span::styled(part, style),
            ]));
        }
    }
    let left = edit.lines.len().saturating_sub(DIFF_LINES);
    if left > 0 {
        lines.push(Line::from(Span::styled(
            format!("{indent}  │ {}", tr!(more_lines, n = left)),
            theme::quiet().add_modifier(Modifier::ITALIC),
        )));
    }
}

/// A subagent as a tile of three rows: its task and state on the frame, what it does (or answered) inside, its calls
/// and tokens below. The frame glows while it works, as everything that lives does.
fn tile(agent: &Agent, width: usize, lines: &mut Vec<Line<'static>>) {
    let (state, style) = match agent.state {
        ToolState::Running => (tr!(agent_running), theme::glow()),
        ToolState::Done => (tr!(agent_done), theme::quiet()),
        ToolState::Failed => (tr!(agent_stopped), Style::default().fg(theme::c().fault)),
        ToolState::Refused => (tr!(agent_refused), Style::default().fg(theme::c().fault)),
    };
    // Inside the side rows' "│ " and " │".
    let inner = width.saturating_sub(4).max(4);
    let state = match &agent.gate {
        Some(gate) if agent.state == ToolState::Refused => format!("{state}: {}", clean(gate)),
        _ => state.to_owned(),
    };
    // Too narrow for a frame: one line.
    if width < 24 {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            cut(&format!("⬡ {} · {state}", clean(&agent.task)), width),
            style,
        )));
        return;
    }
    let state = cut(&state, inner / 2);
    // The top row: "╭─ ⬡ ", the task, " ─… ", the state, " ─╮" — ten cells of frame and at least one of line.
    let task = cut(
        &clean(&agent.task),
        width.saturating_sub(state.width() + 11).max(1),
    );
    let fill = width.saturating_sub(task.width() + state.width() + 10);
    lines.push(Line::default());
    lines.push(Line::from(vec![
        Span::styled("╭─ ", style),
        Span::styled("⬡ ", style),
        Span::styled(task, theme::strong()),
        Span::styled(format!(" {} ", "─".repeat(fill)), style),
        Span::styled(state, style),
        Span::styled(" ─╮", style),
    ]));
    let live = if agent.live.is_empty() {
        agent
            .answer
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
            .trim()
            .to_owned()
    } else {
        agent.live.clone()
    };
    let live = cut(&clean(&live).replace('\n', " "), inner);
    let pad = inner.saturating_sub(live.width());
    lines.push(Line::from(vec![
        Span::styled("│ ", style),
        Span::styled(live, theme::quiet()),
        Span::raw(" ".repeat(pad)),
        Span::styled(" │", style),
    ]));
    let calls = crate::texts::t().agent_calls.of(agent.calls as u64);
    let model = agent
        .model
        .as_deref()
        .map(|model| format!(" · {}", clean(model)))
        .unwrap_or_default();
    let stats = cut(
        &format!(
            "{}{model}",
            tr!(
                agent_stats,
                calls = calls,
                input = tokens_short(agent.input_tokens as usize),
                output = tokens_short(agent.output_tokens as usize)
            )
        ),
        inner,
    );
    let hint = if inner >= stats.width() + 16 {
        tr!(tile_opens)
    } else {
        ""
    };
    // The bottom row: "╰─ ", the counts, " ─… ", the hint, " ─╯".
    let fill = width.saturating_sub(stats.width() + hint.width() + 8);
    lines.push(Line::from(vec![
        Span::styled("╰─ ", style),
        Span::styled(stats, theme::quiet()),
        Span::styled(format!(" {} ", "─".repeat(fill)), style),
        Span::styled(hint, theme::quiet()),
        Span::styled(" ─╯", style),
    ]));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The block's lines alone, with nothing drawn in them.
    fn render(kind: &Kind, width: u16, thinking: Thinking) -> Vec<Line<'static>> {
        super::render(kind, width, thinking, Drawings::AsSource).0
    }

    #[test]
    fn a_points_further_rows_stand_under_its_words() {
        assert_eq!(
            points("New:\n• one two three\n\nend", 10),
            ["New:", "• one two", "  three", "", "end"]
        );
    }

    #[test]
    fn a_thinking_subagent_shows_how_much_it_thought_until_its_reply_ends() {
        let mut stream = Transcript::default();
        stream.take(&Event::ToolCall {
            turn: 1,
            id: "t1".into(),
            name: "task".into(),
            arguments: r#"{"description":"write a poem","prompt":"p"}"#.into(),
        });
        let sub = |event: Event| Event::Sub {
            depth: 1,
            task: None,
            event: Box::new(event),
        };
        let live = |stream: &Transcript| match &stream.blocks[0].kind {
            Kind::Agent(agent) => agent.live.clone(),
            other => panic!("{other:?}"),
        };
        for _ in 0..3 {
            stream.take(&sub(Event::ReasoningDelta {
                turn: 1,
                text: "x".repeat(2000),
            }));
        }
        assert!(live(&stream).contains("1.5k"), "{}", live(&stream));
        stream.take(&sub(Event::Usage {
            turn: 1,
            input_tokens: 10,
            cached_input_tokens: 0,
            output_tokens: 1500,
        }));
        stream.take(&sub(Event::TextDelta {
            turn: 2,
            text: "abcd".into(),
        }));
        assert!(
            live(&stream).ends_with("~1 tokens"),
            "counted anew: {}",
            live(&stream)
        );
    }

    #[test]
    fn an_answer_starts_at_a_dot_and_a_tool_says_how_it_went_by_its_mark() {
        let mut stream = Transcript::default();
        stream.push(Kind::Answer {
            text: "first line\n\nsecond".into(),
            streaming: false,
        });
        let rows = render(&stream.blocks[0].kind, 40, Thinking::Folded);
        let text = |row: &Line| {
            row.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        };
        assert_eq!(text(&rows[1]), "● first line");
        assert!(
            rows[2..]
                .iter()
                .all(|row| text(row).is_empty() || text(row).starts_with("  "))
        );
        let tool = |state| Kind::Tool {
            id: "c".into(),
            name: "bash".into(),
            target: "ls".into(),
            state,
            gate: None,
            edit: None,
            output: String::new(),
            unfolded: false,
            depth: 0,
        };
        let dot = |state| {
            render(&tool(state), 40, Thinking::Folded)
                .into_iter()
                .flat_map(|row| row.spans)
                .find(|span| ["●", "○", "✗"].contains(&span.content.trim()))
                .map(|span| (span.content.trim().to_owned(), span.style.fg))
        };
        let said = |mark: &str, color| Some((mark.to_owned(), Some(color)));
        assert_eq!(dot(ToolState::Done), said("●", theme::c().fine));
        assert_eq!(dot(ToolState::Failed), said("✗", theme::c().fault));
        assert_eq!(dot(ToolState::Running).unwrap().0, "○");
    }

    #[test]
    fn a_subagent_is_a_tile_with_its_steps_in_its_own_stream() {
        let mut stream = Transcript::default();
        stream.take(&Event::ToolCall {
            turn: 1,
            id: "t1".into(),
            name: "task".into(),
            arguments: r#"{"description":"count the tests","prompt":"p"}"#.into(),
        });
        let sub = |event: Event| Event::Sub {
            depth: 1,
            task: None,
            event: Box::new(event),
        };
        stream.take(&sub(Event::ToolCall {
            turn: 1,
            id: "s1".into(),
            name: "grep".into(),
            arguments: r#"{"pattern":"fn test"}"#.into(),
        }));
        stream.take(&sub(Event::Sub {
            depth: 2,
            task: None,
            event: Box::new(Event::Usage {
                turn: 1,
                input_tokens: 2000,
                cached_input_tokens: 0,
                output_tokens: 100,
            }),
        }));
        assert_eq!(stream.blocks.len(), 1);
        let Kind::Agent(agent) = &stream.blocks[0].kind else {
            panic!("a tile")
        };
        assert_eq!(
            (agent.calls, agent.input_tokens),
            (1, 2000),
            "a nested one's tokens count too"
        );
        assert_eq!(agent.live, "grep fn test");
        assert_eq!(agent.stream.blocks.len(), 1);
        let tile: Vec<String> = stream.blocks[0]
            .lines(50, Thinking::Folded)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(tile.len(), 4);
        assert!(tile[1].starts_with("╭─ ⬡ count the tests") && tile[1].ends_with("running ─╮"));
        assert!(tile[2].contains("grep fn test"));
        assert!(tile[3].contains("1 call · 2.0k in · 100 out"));
        assert!(tile.iter().all(|row| row.width() <= 50), "{tile:#?}");
        // The turn ends with it still running: it stopped, and so did what ran inside it.
        stream.settle();
        let Kind::Agent(agent) = &stream.blocks[0].kind else {
            panic!("a tile")
        };
        assert_eq!(agent.state, ToolState::Failed);
        assert!(matches!(
            agent.stream.blocks[0].kind,
            Kind::Tool {
                state: ToolState::Failed,
                ..
            }
        ));
    }

    #[test]
    fn subagents_at_once_each_get_their_own_events_by_their_task_call() {
        let mut stream = Transcript::default();
        for (id, label) in [("t1", "first"), ("t2", "second")] {
            stream.take(&Event::ToolCall {
                turn: 1,
                id: id.into(),
                name: "task".into(),
                arguments: format!(r#"{{"description":"{label}","prompt":"p"}}"#),
            });
        }
        let sub = |task: &str, tool: &str| Event::Sub {
            depth: 1,
            task: Some(task.into()),
            event: Box::new(Event::ToolCall {
                turn: 1,
                id: "s1".into(),
                name: tool.into(),
                arguments: "{}".into(),
            }),
        };
        // Interleaved, and the first one's step after the second started: each to its own tile.
        stream.take(&sub("t2", "grep"));
        stream.take(&sub("t1", "read_file"));
        stream.take(&sub("t1", "glob"));
        let live: Vec<(String, u32)> = stream
            .agents()
            .iter()
            .map(|(_, agent)| (agent.live.clone(), agent.calls))
            .collect();
        assert_eq!(
            live,
            [("glob".to_owned(), 2), ("grep".to_owned(), 1)],
            "{live:?}"
        );
    }

    #[test]
    fn a_subagent_event_with_no_tile_running_stands_indented_as_before() {
        let mut stream = Transcript::default();
        stream.take(&Event::Sub {
            depth: 1,
            task: None,
            event: Box::new(Event::ToolCall {
                turn: 1,
                id: "s1".into(),
                name: "grep".into(),
                arguments: "{}".into(),
            }),
        });
        assert!(matches!(stream.blocks[0].kind, Kind::Tool { depth: 1, .. }));
    }

    #[test]
    fn wrapping_breaks_at_spaces_counts_cells_and_never_passes_the_width() {
        assert_eq!(wrap("the quick brown fox", 10), ["the quick", "brown fox"]);
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("日本語テキスト", 6), ["日本語", "テキス", "ト"]);
        assert_eq!(
            wrap("Glut 会读取文件。然后它运行测试。", 12),
            ["Glut 会读取", "文件。然后它", "运行测试。"],
            "a Chinese run breaks between its characters, never before 。"
        );
        assert_eq!(wrap("one\n\ntwo", 10), ["one", "", "two"]);
        assert_eq!(
            wrap("a\u{1b}[2Jb", 10),
            ["a [2Jb"],
            "an escape is shown, not sent"
        );
        for row in wrap("lorem ipsum dolor sit amet, consectetur 日本 adipiscing", 7) {
            assert!(row.width() <= 7, "{row:?}");
        }
    }

    #[test]
    fn a_note_after_the_streamed_answer_does_not_show_it_twice() {
        let mut stream = Transcript::default();
        stream.take(&Event::TextDelta {
            turn: 1,
            text: "Das mache ich nicht.".into(),
        });
        stream.note("die Antworten kommen jetzt von Morph", Tone::Quiet);
        stream.take(&Event::AssistantText {
            turn: 1,
            text: "Das mache ich nicht.".into(),
        });
        assert_eq!(stream.blocks.len(), 2);
        assert!(
            matches!(&stream.blocks[0].kind, Kind::Answer { text, streaming: false } if text == "Das mache ich nicht.")
        );
        assert!(matches!(&stream.blocks[1].kind, Kind::Note { .. }));
    }

    #[test]
    fn a_missed_service_is_told_below_the_call_and_not_twice() {
        let missed = glut::sandbox::asked::Missed {
            program: "mdls".into(),
            service: "com.apple.metadata.mds".into(),
            opens: glut::sandbox::asked::Opens::ByName,
        };
        let mut stream = Transcript::default();
        let asks = r#"{"command":"mdls a"}"#;
        stream.take(&Event::tool_call(1, "c1", "bash", asks));
        let answer = format!("no\n{}[exit code 1]", missed.line(true));
        stream.take(&Event::tool_result(1, "c1", "bash", false, &answer));
        stream.take(&Event::ServicesMissed {
            turn: 1,
            id: "c1".into(),
            missed: vec![missed],
        });
        let [call, note] = stream.blocks.as_slice() else {
            panic!("a call and a note");
        };
        assert!(matches!(&call.kind, Kind::Tool { output, .. } if output == "no\n[exit code 1]"));
        assert!(matches!(&note.kind, Kind::Note { text, .. }
                if text.contains("/sandbox service allow com.apple.metadata.mds")));
    }

    #[test]
    fn a_turn_streams_into_one_answer_and_tools_unfold() {
        let mut stream = Transcript::default();
        stream.take(&Event::TextDelta {
            turn: 1,
            text: "Let me ".into(),
        });
        stream.take(&Event::TextDelta {
            turn: 1,
            text: "look.".into(),
        });
        stream.take(&Event::ToolCall {
            turn: 1,
            id: "c1".into(),
            name: "read_file".into(),
            arguments: r#"{"path":"src/main.rs"}"#.into(),
        });
        stream.take(&Event::ToolResult {
            turn: 1,
            id: "c1".into(),
            name: "read_file".into(),
            ok: true,
            output: "fn main() {}".into(),
            truncated: false,
        });
        stream.take(&Event::AssistantText {
            turn: 2,
            text: "Done.".into(),
        });
        assert_eq!(stream.blocks.len(), 3);
        assert!(
            matches!(&stream.blocks[0].kind, Kind::Answer { text, streaming: false } if text == "Let me look.")
        );
        assert!(matches!(
            &stream.blocks[1].kind,
            Kind::Tool { target, state: ToolState::Done, .. } if target == "src/main.rs"
        ));
        assert_eq!(
            stream.blocks[1].lines(80, Thinking::Folded).len(),
            1,
            "folded: one line"
        );
        stream.toggle(1);
        assert_eq!(
            stream.blocks[1].lines(80, Thinking::Folded).len(),
            2,
            "unfolded: the result below"
        );
        assert!(matches!(&stream.blocks[2].kind, Kind::Answer { text, .. } if text == "Done."));
    }

    #[test]
    fn thinking_streams_into_one_block_shown_as_the_owner_chose_and_opened_by_hand() {
        let mut stream = Transcript::default();
        for piece in ["Let me ", "think."] {
            stream.take(&Event::ReasoningDelta {
                turn: 1,
                text: piece.into(),
            });
        }
        stream.take(&Event::TextDelta {
            turn: 1,
            text: "Answer.".into(),
        });
        assert_eq!(stream.blocks.len(), 2);
        assert!(matches!(
            &stream.blocks[0].kind,
            Kind::Thinking { text, streaming: false, .. } if text == "Let me think."
        ));
        let rows = |stream: &mut Transcript| {
            let thinking = stream.thinking;
            stream.blocks[0].lines(80, thinking).len()
        };
        assert_eq!(
            rows(&mut stream),
            2,
            "folded: a blank line and the one line"
        );
        stream.toggle(0);
        assert_eq!(rows(&mut stream), 3, "opened by hand: the text below");
        stream.show_thinking(Thinking::Off);
        assert_eq!(rows(&mut stream), 0, "off: nothing");
        stream.show_thinking(Thinking::Open);
        assert_eq!(rows(&mut stream), 3);
        stream.toggle(0);
        assert_eq!(rows(&mut stream), 2, "in the open mode a click folds one");
    }

    /// Seen in a session: ⌃T while the model thought left two thoughts behind that said for good it was thinking.
    #[test]
    fn a_note_in_the_middle_of_a_thought_neither_parts_it_nor_keeps_it_open() {
        let mut stream = Transcript::default();
        let think = |text: &str| Event::ReasoningDelta {
            turn: 1,
            text: text.into(),
        };
        stream.take(&think("Let me "));
        stream.note("thinking: open", Tone::Quiet);
        stream.take(&think("think."));
        stream.note("thinking: folded", Tone::Quiet);
        stream.push(Kind::Tool {
            id: "!!".into(),
            name: "bash".into(),
            target: "ls".into(),
            state: ToolState::Done,
            gate: None,
            edit: None,
            output: String::new(),
            unfolded: false,
            depth: 0,
        });
        stream.take(&Event::ToolCall {
            turn: 1,
            id: "c1".into(),
            name: "read_file".into(),
            arguments: "{}".into(),
        });
        let thoughts: Vec<(&str, bool)> = stream
            .blocks
            .iter()
            .filter_map(|block| match &block.kind {
                Kind::Thinking {
                    text, streaming, ..
                } => Some((text.as_str(), *streaming)),
                _ => None,
            })
            .collect();
        assert_eq!(thoughts, [("Let me think.", false)]);
    }

    #[test]
    fn what_a_call_wanted_beside_it_may_be_refused_while_the_call_is_done() {
        for (name, tool, target, said) in [
            (
                "edit_file",
                "bash",
                "/opt/bin/rust-analyzer",
                "rust-analyzer: ",
            ),
            ("bash", "network", "example.com", "example.com: "),
        ] {
            let mut stream = Transcript::default();
            stream.take(&Event::ToolCall {
                turn: 1,
                id: "c1".into(),
                name: name.into(),
                arguments: "{}".into(),
            });
            stream.take(&Event::Permission {
                turn: 1,
                id: "c1".into(),
                tool: tool.into(),
                target: target.into(),
                allowed: false,
                reason: "refused when asked (mode build)".into(),
            });
            stream.take(&Event::ToolResult {
                turn: 1,
                id: "c1".into(),
                name: name.into(),
                ok: true,
                output: "done".into(),
                truncated: false,
            });
            let Kind::Tool { state, gate, .. } = &stream.blocks[0].kind else {
                panic!("a call");
            };
            assert!(matches!(state, ToolState::Done), "{name}");
            let word = format!("{said}{}", tr!(you_refused));
            assert_eq!(gate.as_deref(), Some(word.as_str()));
        }
    }

    #[test]
    fn a_refused_call_stays_refused_and_a_cut_turn_settles() {
        let mut stream = Transcript::default();
        for (id, name) in [("c1", "run_command"), ("c2", "edit_file")] {
            stream.take(&Event::ToolCall {
                turn: 1,
                id: id.into(),
                name: name.into(),
                arguments: "{}".into(),
            });
        }
        stream.take(&Event::Permission {
            turn: 1,
            id: "c1".into(),
            tool: "run_command".into(),
            target: "rm -rf /".into(),
            allowed: false,
            reason: "rule Bash(rm:*)".into(),
        });
        stream.take(&Event::ToolResult {
            turn: 1,
            id: "c1".into(),
            name: "run_command".into(),
            ok: false,
            output: "refused".into(),
            truncated: false,
        });
        stream.settle();
        assert!(matches!(
            &stream.blocks[0].kind,
            Kind::Tool {
                state: ToolState::Refused,
                gate: Some(_),
                ..
            }
        ));
        assert!(matches!(
            &stream.blocks[1].kind,
            Kind::Tool {
                state: ToolState::Failed,
                ..
            }
        ));
    }

    #[test]
    fn a_kept_conversation_comes_back_as_the_stream_it_was() {
        let call: glut::ToolCall = serde_json::from_value(serde_json::json!({
            "id": "c1", "type": "function", "function": {"name": "read_file", "arguments": "{\"path\":\"a.rs\"}"}
        }))
        .unwrap();
        let mut answer = glut::Message::user("");
        answer.role = glut::model::Role::Assistant;
        answer.content = Some("Let me look.".into());
        answer.tool_calls = vec![call];
        let mut result = glut::Message::user("fn main() {}");
        result.role = glut::model::Role::Tool;
        result.tool_call_id = Some("c1".into());
        let failed_call: glut::ToolCall = serde_json::from_value(serde_json::json!({
            "id": "c2", "type": "function", "function": {"name": "task", "arguments": "{\"description\":\"x\"}"}
        }))
        .unwrap();
        let mut again = glut::Message::user("");
        again.role = glut::model::Role::Assistant;
        again.tool_calls = vec![failed_call];
        let mut failed =
            glut::Message::user("error: the subagent stopped without answering: Timeout");
        failed.role = glut::model::Role::Tool;
        failed.tool_call_id = Some("c2".into());
        let mut session = Session::new(std::path::Path::new("/w"), "p", "m");
        session.conversation = vec![
            glut::Message::user("Look at a.rs"),
            answer,
            result,
            again,
            failed,
        ];
        let mut transcript = Transcript::default();
        transcript.replay(&session);
        let kinds: Vec<&str> = transcript
            .blocks
            .iter()
            .map(|block| match &block.kind {
                Kind::Owner(_) => "owner",
                Kind::Answer { .. } => "answer",
                Kind::Tool {
                    state: ToolState::Done,
                    ..
                } => "tool done",
                Kind::Agent(agent) if agent.state == ToolState::Failed => "agent failed",
                _ => "other",
            })
            .collect();
        // A result in the loop's words of failure comes back failed, not done.
        assert_eq!(kinds, ["owner", "answer", "tool done", "agent failed"]);
    }
}
