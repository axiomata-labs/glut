//! A subagent's own view (T18): its stream over the session's, opened from its tile (a click) or `/agents`; its own
//! subagents open from it by number, Esc goes back one level.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use glut_app::crew::{self, Stands};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::theme;
use crate::transcript::{Agent, Thinking, ToolState, cut};

/// Which subagent is open, and how far its stream is scrolled up from its end.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct View {
    /// The tile's block in the session's stream, then in that subagent's stream, and so on.
    pub path: Vec<usize>,
    /// Lines up from the end; 0 follows the end while it grows.
    pub scroll: usize,
}

/// What a key in the view asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    None,
    /// One level up: the parent subagent's view, or the session's stream.
    Back,
    /// The subagent's own subagent with this number (1 the first).
    Open(usize),
}

impl View {
    pub fn new(path: Vec<usize>) -> Self {
        View { path, scroll: 0 }
    }

    /// A key, for a view `height` rows high showing `nested` subagents of its own.
    pub fn key(&mut self, key: KeyEvent, height: usize, nested: usize) -> Step {
        let page = height.saturating_sub(2).max(1);
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return Step::None;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => return Step::Back,
            KeyCode::Up | KeyCode::Char('k') => self.scroll = self.scroll.saturating_add(1),
            KeyCode::Down | KeyCode::Char('j') => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::PageUp => self.scroll = self.scroll.saturating_add(page),
            KeyCode::PageDown => self.scroll = self.scroll.saturating_sub(page),
            KeyCode::Home | KeyCode::Char('g') => self.scroll = usize::MAX,
            KeyCode::End | KeyCode::Char('G') => self.scroll = 0,
            KeyCode::Char(digit @ '1'..='9') => {
                let at = digit as usize - '0' as usize;
                if at <= nested {
                    return Step::Open(at);
                }
            }
            _ => {}
        }
        Step::None
    }
}

/// The view's title: the task, its state, what it spent.
pub fn title(agent: &Agent, depth: usize, width: usize) -> String {
    let state = match agent.state {
        ToolState::Running => tr!(agent_running),
        ToolState::Done => tr!(agent_done),
        ToolState::Failed => tr!(agent_stopped),
        ToolState::Refused => tr!(agent_refused),
    };
    let level = if depth > 1 {
        tr!(subagent_level, depth = depth)
    } else {
        tr!(subagent).to_owned()
    };
    cut(
        &format!(
            " {} ",
            tr!(
                subagent_title,
                level = level,
                task = crate::transcript::clean(&agent.task),
                state = state,
                calls = agent.calls,
                input = agent.input_tokens / 1000,
                output = agent.output_tokens / 1000
            )
        ),
        width,
    )
}

/// The rows the view shows at `width` × `height`: its stream from where it is scrolled to, and a last row with its own
/// subagents by number and the keys. The scroll is bounded to the stream here.
pub fn lines(
    agent: &mut Agent,
    view: &mut View,
    width: u16,
    height: usize,
    thinking: Thinking,
) -> Vec<Line<'static>> {
    let mut stream: Vec<Line<'static>> = Vec::new();
    for block in &mut agent.stream.blocks {
        stream.extend_from_slice(block.lines(width, thinking));
    }
    if stream.is_empty() && agent.state == ToolState::Running {
        stream.push(Line::from(Span::styled(
            format!(" {}", tr!(subagent_starting)),
            theme::quiet(),
        )));
    } else if stream.is_empty() {
        // A session opened again keeps the conversation, not a subagent's steps: what it answered is what is left.
        stream.push(Line::from(Span::styled(
            format!(" {}", tr!(subagent_not_kept)),
            theme::quiet(),
        )));
        stream.extend(crate::markdown::render(&agent.answer, usize::from(width)));
    }
    let room = height.saturating_sub(1).max(1);
    view.scroll = view.scroll.min(stream.len().saturating_sub(room));
    let end = stream.len() - view.scroll;
    let start = end.saturating_sub(room);
    let mut shown: Vec<Line<'static>> = stream[start..end].to_vec();
    shown.resize(room, Line::default());
    shown.push(footer(agent, usize::from(width)));
    shown
}

/// The view's last row: its own subagents by number, then the keys.
fn footer(agent: &Agent, width: usize) -> Line<'static> {
    let nested: Vec<String> = agent
        .stream
        .agent_blocks()
        .iter()
        .take(9)
        .enumerate()
        .filter_map(|(at, block)| match &agent.stream.blocks[*block].kind {
            crate::transcript::Kind::Agent(inner) => Some(format!(
                "{} {}",
                at + 1,
                cut(&crate::transcript::clean(&inner.task), 24)
            )),
            _ => None,
        })
        .collect();
    let keys = if nested.is_empty() {
        tr!(subagent_keys).to_owned()
    } else {
        format!("{} · {}", nested.join(" · "), tr!(subagent_keys_nested))
    };
    Line::from(Span::styled(cut(&keys, width), theme::quiet()))
}

/// The Agents tab's list (T34): every subagent of the session, each under the one that started it. The session's own
/// subagents that still run come first, then the others, newest first; a subagent's own stay under it in their order.
pub fn overview(stream: &crate::transcript::Transcript) -> Vec<(Vec<usize>, &Agent)> {
    let found = stream.agents();
    let mut groups: Vec<Vec<(Vec<usize>, &Agent)>> = Vec::new();
    for (path, agent) in found {
        if path.len() == 1 {
            groups.push(Vec::new());
        }
        if let Some(group) = groups.last_mut() {
            group.push((path, agent));
        }
    }
    // Stable: equals keep their order, so the newest of the running or of the rest is reached by reversing first.
    groups.reverse();
    groups.sort_by_key(|group| group[0].1.state != ToolState::Running);
    groups.into_iter().flatten().collect()
}

/// Why a subagent stopped, from its result: the reason after Glut's own words, one short line.
fn stopped_why(answer: &str) -> Option<String> {
    let line = answer.lines().next()?.trim();
    let line = line.strip_prefix("error: ").unwrap_or(line);
    // The loop's own words before the reason say nothing the mark does not; a reason with a colon stays whole.
    let why = line
        .strip_prefix("the subagent stopped without answering: ")
        .unwrap_or(line)
        .trim();
    (!why.is_empty()).then(|| cut(&crate::transcript::clean(why), 40))
}

/// A subagent as the Agents tab shows it, without its stream: another session's is told so.
#[derive(Debug, Clone, PartialEq)]
pub struct Sub {
    /// Where it stands in its session's stream.
    pub path: Vec<usize>,
    pub task: String,
    pub state: ToolState,
    /// Its question is the one its session shows.
    pub asks: bool,
    /// The model of its own it runs on.
    pub model: Option<String>,
    pub cost: Option<f64>,
    /// How it ended, in words.
    end: String,
    live: String,
    stats: String,
}

/// The subagents of `stream` in [`overview`]'s order. `copy` says of one beside the turns, by its number, what there is
/// to say of its copy; `cost` what one used so far; `asking` is who the open question comes from.
pub fn subs(
    stream: &crate::transcript::Transcript,
    copy: &dyn Fn(u64) -> Option<String>,
    cost: &dyn Fn(&Agent) -> Option<f64>,
    asking: Option<&str>,
) -> Vec<Sub> {
    let of = |(path, agent): (Vec<usize>, &Agent)| {
        let runs = agent.state == ToolState::Running;
        let model = agent.model.as_deref().map(crate::transcript::clean);
        let cost = cost(agent);
        let copy = agent.beside.and_then(copy);
        let mut stats = copy.map(|said| format!("{said} · ")).unwrap_or_default();
        stats.push_str(&tr!(
            agent_spent,
            calls = agent.calls,
            tokens = crate::meter::tokens(agent.input_tokens + agent.output_tokens),
            model = model
                .iter()
                .map(|model| format!(" · {model}"))
                .collect::<String>()
        ));
        if let Some(cost) = cost {
            stats.push_str(&format!(" · {}", glut::lang::usd(cost, 4)));
        }
        if let Some(ran) = agent.ran() {
            stats.push_str(&format!(" · {}", took(ran)));
        }
        Sub {
            path,
            asks: runs && asking == Some(agent.task.as_str()),
            state: agent.state,
            end: match agent.state {
                ToolState::Done => tr!(agent_done).to_owned(),
                // Why it stopped, as its result says it ("the subagent stopped without answering: Timeout").
                ToolState::Failed => match stopped_why(&agent.answer) {
                    Some(why) => format!("{} ({why})", tr!(agent_stopped)),
                    None => tr!(agent_stopped).to_owned(),
                },
                ToolState::Refused | ToolState::Running => tr!(agent_refused).to_owned(),
            },
            live: if agent.live.is_empty() {
                tr!(agent_starting).to_owned()
            } else {
                agent.live.clone()
            },
            task: agent.task.clone(),
            model,
            cost,
            stats,
        }
    };
    overview(stream).into_iter().map(of).collect()
}

impl Sub {
    /// Its rows at `width` (T69): while it runs a card — its task and state on the frame, glowing; what it does now
    /// inside; its model, calls, tokens and time below —, ended a line of how it ended and what it spent.
    fn lines(&self, width: usize, picked: bool) -> Vec<Line<'static>> {
        if self.state == ToolState::Running {
            return Card {
                title: &self.task,
                state: if self.asks {
                    tr!(agent_asks_state)
                } else {
                    tr!(agent_running)
                },
                live: &self.live,
                live_style: theme::quiet(),
                stats: &self.stats,
                style: theme::glow(),
                picked,
            }
            .lines(width);
        }
        // The mark in the theme's colour of how it ended, the line in plain ink: a quiet one went unseen beside the
        // cards (the owner's Mac test).
        let (mark, colour) = match self.state {
            ToolState::Done => ("✓", theme::c().fine),
            ToolState::Failed => ("✗", theme::c().fault),
            ToolState::Refused | ToolState::Running => ("⊘", theme::c().fault),
        };
        let mut style = Style::default();
        if picked {
            style = style.add_modifier(ratatui::style::Modifier::BOLD);
        }
        let task = crate::transcript::clean(&self.task).replace('\n', " ");
        let said = format!("{task} · {} · {}", self.end, self.stats);
        vec![Line::from(vec![
            Span::styled(if picked { "▸" } else { " " }, theme::glow()),
            Span::styled(format!("{mark} "), Style::default().fg(colour)),
            Span::styled(cut(&said, width.saturating_sub(3)), style),
        ])]
    }

    fn stands(&self) -> Stands {
        match self.state {
            ToolState::Running if self.asks => Stands::Waits,
            ToolState::Running => Stands::Works,
            _ => Stands::Rests,
        }
    }
}

/// Who stands in a row of the tab.
#[derive(Debug, Clone, PartialEq)]
pub enum Shown {
    Mate(Box<Mate>),
    /// A subagent of the session `of`, or of the one that shows the tab.
    Sub {
        of: Option<u64>,
        sub: Box<Sub>,
    },
}

/// A row of the tab, as every surface orders them.
pub type Entry = crew::Entry<Shown>;

impl Shown {
    /// What the keys and a click know the row by.
    pub fn row(&self) -> Row {
        match self {
            Shown::Mate(mate) => Row::Mate(mate.id),
            Shown::Sub { of: None, sub } => Row::Sub(sub.path.clone()),
            Shown::Sub { of: Some(id), sub } => Row::Theirs(*id, sub.path.clone()),
        }
    }

    fn lines(&self, width: usize, picked: bool) -> Vec<Line<'static>> {
        match self {
            Shown::Mate(mate) if mate.doing == Doing::Rests => mate.line(width, picked),
            Shown::Mate(mate) => mate.lines(width, picked),
            Shown::Sub { sub, .. } => sub.lines(width, picked),
        }
    }
}

/// The subagents `subs` of the session `of`, each under the one that started it.
fn nested(subs: Vec<Sub>, of: Option<u64>) -> Vec<Entry> {
    let mut all: Vec<Entry> = Vec::new();
    for sub in subs {
        let mut among = &mut all;
        for _ in 1..sub.path.len() {
            // One whose parent is not told of stands where the parent would.
            if among.is_empty() {
                break;
            }
            let last = among.len() - 1;
            among = &mut among[last].under;
        }
        among.push(Entry {
            name: sub.task.clone(),
            stands: sub.stands(),
            doing: sub.live.clone(),
            model: sub.model.clone().unwrap_or_default(),
            cost: sub.cost,
            under: Vec::new(),
            at: Shown::Sub {
                of,
                sub: Box::new(sub),
            },
        });
    }
    all
}

/// The tab's list in the owner's order: the sessions of the window, `crew`, each with its subagents under it — for the
/// session `seat`, which shows the tab, `own` —, or `own` alone where there is no other session.
pub fn listed(crew: &[Mate], seat: Option<u64>, own: Vec<Sub>) -> Vec<Entry> {
    let mut own = Some(own);
    let mut all = Vec::new();
    if crew.iter().any(|mate| Some(mate.id) != seat) {
        for mate in crew {
            let mut mate = mate.clone();
            let subs = std::mem::take(&mut mate.subs);
            mate.you = Some(mate.id) == seat;
            let under = if mate.you {
                nested(own.take().unwrap_or_default(), None)
            } else {
                nested(subs, Some(mate.id))
            };
            all.push(Entry {
                name: mate.name.clone(),
                stands: match mate.doing {
                    Doing::Asks | Doing::Holds => Stands::Waits,
                    Doing::Works => Stands::Works,
                    Doing::Rests => Stands::Rests,
                },
                doing: mate.live.clone(),
                model: mate.model.clone(),
                cost: mate.cost,
                under,
                at: Shown::Mate(Box::new(mate)),
            });
        }
    }
    // Whom nobody of the crew is: a session shown before the screen told it so.
    all.extend(nested(own.unwrap_or_default(), None));
    crew::sort(&mut all);
    all
}

/// The rows of `entries` at `width`, the chosen one marked, each line with whose it is: a click finds it so (T71). Where
/// sessions stand among them, under a heading of how they stand, and with what they cost together.
pub fn listed_lines(
    entries: &[Entry],
    chosen: Option<&Row>,
    width: usize,
) -> Vec<(Option<Row>, Line<'static>)> {
    let crew = entries
        .iter()
        .any(|entry| matches!(entry.at, Shown::Mate(_)));
    let (pad, width) = if crew {
        (" ", width.saturating_sub(1))
    } else {
        ("", width)
    };
    let mut lines = Vec::new();
    for stands in Stands::ALL {
        let group = entries.iter().filter(|entry| entry.presses() == stands);
        let group: Vec<&Entry> = group.collect();
        if group.is_empty() {
            continue;
        }
        if crew {
            if !lines.is_empty() {
                lines.push((None, Line::default()));
            }
            let title = match stands {
                Stands::Waits => tr!(crew_waits),
                Stands::Works => tr!(crew_works),
                Stands::Rests => tr!(crew_rests),
            };
            let style = if stands == Stands::Waits {
                theme::glow()
            } else {
                theme::strong()
            };
            let title = format!("{pad}{title} · {}", group.len());
            lines.push((None, Line::from(Span::styled(title, style))));
        }
        for entry in group {
            for (depth, entry) in crew::rows(std::slice::from_ref(entry)) {
                // Deep nesting stops indenting where the panel would have no room left for the task.
                let indent = format!("{pad}{}", "  ".repeat(depth.min(width / 4)));
                let row = entry.at.row();
                let picked = chosen == Some(&row);
                for mut line in entry
                    .at
                    .lines((width + pad.len()).saturating_sub(indent.len()), picked)
                {
                    if !indent.is_empty() {
                        line.spans.insert(0, Span::raw(indent.clone()));
                    }
                    lines.push((Some(row.clone()), line));
                }
            }
        }
    }
    if crew && let Some(total) = crew::total(entries) {
        let usd = glut::lang::usd(total.usd, 4);
        let said = if total.at_least {
            tr!(crew_total_least, cost = usd)
        } else {
            tr!(crew_total, cost = usd)
        };
        lines.push((None, Line::default()));
        let said = format!("{pad}{said}");
        lines.push((None, Line::from(Span::styled(said, theme::quiet()))));
    }
    lines
}

/// The first of `lines` to show in `room` rows, `scroll` where it can be: every row of the chosen one in sight, its first
/// before its last.
pub fn from_which(
    lines: &[(Option<Row>, Line<'static>)],
    chosen: Option<&Row>,
    scroll: usize,
    room: usize,
) -> usize {
    let scroll = scroll.min(lines.len().saturating_sub(room));
    let is_chosen =
        |(row, _): &(Option<Row>, Line<'static>)| row.is_some() && row.as_ref() == chosen;
    let (Some(first), Some(last)) = (
        lines.iter().position(is_chosen),
        lines.iter().rposition(is_chosen),
    ) else {
        return scroll;
    };
    // The list's first row brings its heading with it.
    let first = if lines[..first].iter().all(|(row, _)| row.is_none()) {
        0
    } else {
        first
    };
    scroll.max((last + 1).saturating_sub(room)).min(first)
}

/// An agent as a card (T69), the stream's tile (T18) in the panel: the title and the state on the frame, what it does
/// now inside, its numbers below. Too narrow for a frame: one line.
pub struct Card<'a> {
    pub title: &'a str,
    pub state: &'a str,
    pub live: &'a str,
    pub live_style: ratatui::style::Style,
    pub stats: &'a str,
    /// The frame's: the glow while it works or asks.
    pub style: ratatui::style::Style,
    /// Chosen in the list: its title stands out.
    pub picked: bool,
}

impl Card<'_> {
    /// Its rows at `width`; text from a model or an agent's name is cleaned before it is drawn.
    pub fn lines(&self, width: usize) -> Vec<Line<'static>> {
        use unicode_width::UnicodeWidthStr;
        let one_line = |text: &str| crate::transcript::clean(text).replace('\n', " ");
        let title_style = if self.picked {
            theme::strong().add_modifier(ratatui::style::Modifier::REVERSED)
        } else {
            theme::strong()
        };
        let state = one_line(self.state);
        if width < 24 {
            return vec![Line::from(vec![
                Span::styled(if self.picked { "▸" } else { " " }, theme::glow()),
                Span::styled(
                    cut(
                        &format!("⬡ {} · {state}", one_line(self.title)),
                        width.saturating_sub(1),
                    ),
                    self.style,
                ),
            ])];
        }
        // Inside the side rows' "│ " and " │".
        let inner = width.saturating_sub(4).max(4);
        let state = cut(&state, inner / 2);
        // The top row: "╭─ ⬡ ", the title, " ─… ", the state, " ─╮" — ten cells of frame and at least one of line.
        let title = cut(
            &one_line(self.title),
            width.saturating_sub(state.width() + 11).max(1),
        );
        let fill = width.saturating_sub(title.width() + state.width() + 10);
        // Room above and below what it says, its last words on up to two rows, its numbers whole on their own rows.
        let padded = |text: String, style: ratatui::style::Style| {
            let pad = inner.saturating_sub(text.width());
            Line::from(vec![
                Span::styled("│ ", self.style),
                Span::styled(text, style),
                Span::raw(" ".repeat(pad)),
                Span::styled(" │", self.style),
            ])
        };
        let mut lines = vec![
            Line::from(vec![
                Span::styled("╭─ ⬡ ", self.style),
                Span::styled(title, title_style),
                Span::styled(format!(" {} ", "─".repeat(fill)), self.style),
                Span::styled(state, self.style),
                Span::styled(" ─╮", self.style),
            ]),
            padded(String::new(), self.style),
        ];
        lines.extend(
            folded(&one_line(self.live), inner, CARD_LIVE_ROWS)
                .into_iter()
                .map(|text| padded(text, self.live_style)),
        );
        lines.push(padded(String::new(), self.style));
        lines.extend(
            folded(&one_line(self.stats), inner, CARD_STATS_ROWS)
                .into_iter()
                .map(|text| padded(text, theme::quiet())),
        );
        lines.push(Line::from(Span::styled(
            format!("╰{}╯", "─".repeat(width.saturating_sub(2))),
            self.style,
        )));
        lines
    }
}

/// How many rows a card gives an agent's last words, and its numbers (the owner's Mac test of T60a: more room).
const CARD_LIVE_ROWS: usize = 2;
const CARD_STATS_ROWS: usize = 2;

/// `next` after `text` as words go on: a space between, but none where Chinese or Japanese goes on — its characters
/// stand without one.
pub(crate) fn join_words(text: &mut String, next: &str) {
    let wide =
        |c: Option<char>| c.is_some_and(|c| unicode_width::UnicodeWidthChar::width(c) == Some(2));
    if !text.is_empty() && !wide(text.chars().next_back()) && !wide(next.chars().next()) {
        text.push(' ');
    }
    text.push_str(next);
}

/// `text` wrapped at `width` on at most `rows` rows, the last one cut where more was left; one empty row for none.
fn folded(text: &str, width: usize, rows: usize) -> Vec<String> {
    let mut wrapped = crate::transcript::wrap(text, width);
    if wrapped.len() > rows {
        let mut rest = String::new();
        for part in &wrapped[rows - 1..] {
            join_words(&mut rest, part);
        }
        wrapped.truncate(rows - 1);
        wrapped.push(cut(&rest, width));
    }
    if wrapped.is_empty() {
        wrapped.push(String::new());
    }
    wrapped
}

/// A session of the window as the Agents tab shows it (T69), told by the screen once per frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Mate {
    /// Its session's id in the window.
    pub id: u64,
    /// It is the one that shows the tab: [`listed`] says so.
    pub you: bool,
    /// It works in the background, on no part of the screen.
    pub hidden: bool,
    pub name: String,
    /// Its number among the panes and agents: its hue (T84).
    pub number: u8,
    pub role: String,
    pub model: String,
    pub doing: Doing,
    /// What it does now, what it asks, or the first line of its last answer.
    pub live: String,
    pub cost: Option<f64>,
    /// Its cache: `Some(true)` kept warm now, `Some(false)` seen but cold, `None` never seen.
    pub cache: Option<bool>,
    /// How long it has worked without a rest.
    pub working: Option<std::time::Duration>,
    /// The loop it runs (T60a): its interval and its rounds, `↻ 5m 3/50`.
    pub looping: Option<String>,
    /// The loop it ran, ended: `↻ ended 2/2`.
    pub looped: Option<String>,
    /// The branch its folder is on.
    pub branch: Option<String>,
    /// What its model said it works on: its own words (#142).
    pub says: Option<String>,
    pub subs: Vec<Sub>,
}

/// A row of the Agents tab its keys may stand on (T34, T69) — never a row number, so the choice stays on its agent as the
/// tab reorders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// A session of this window, by its id.
    Mate(u64),
    /// A subagent of the session that shows the tab, by its path.
    Sub(Vec<usize>),
    /// Another session's subagent.
    Theirs(u64, Vec<usize>),
    /// An agent of another Glut window, by its address.
    Window(String),
}

/// How a session stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doing {
    Asks,
    Holds,
    Works,
    Rests,
}

impl Mate {
    fn title(&self) -> String {
        if self.you {
            format!("{} · {}", self.name, tr!(team_you))
        } else {
            self.name.clone()
        }
    }

    /// What it does now, below its model's own words for the whole of it.
    fn does(&self) -> String {
        match self.says.as_deref().filter(|_| self.doing == Doing::Works) {
            Some(says) if self.live.is_empty() => tr!(team_doing, doing = says),
            Some(says) => format!("{} · {}", tr!(team_doing, doing = says), self.live),
            None => self.live.clone(),
        }
    }

    /// It at rest: its name and what it said last, below them who it is and what it cost.
    fn line(&self, width: usize, picked: bool) -> Vec<Line<'static>> {
        let clean = |text: &str| crate::transcript::clean(text).replace('\n', " ");
        let hue = Style::default().fg(theme::pane_hue(self.number));
        let mut style = Style::default();
        if picked {
            style = style.add_modifier(ratatui::style::Modifier::BOLD);
        }
        let mut said = clean(&self.title());
        if !self.live.is_empty() {
            said.push_str(&format!(" · {}", clean(&self.live)));
        }
        vec![
            Line::from(vec![
                Span::styled(if picked { "▸" } else { " " }, theme::glow()),
                Span::styled("⬡ ", hue),
                Span::styled(cut(&said, width.saturating_sub(3)), style),
            ]),
            Line::from(Span::styled(
                cut(&format!("   {}", clean(&self.stats())), width),
                theme::quiet(),
            )),
        ]
    }

    /// Its role, its model, its loop, what it cost, its cache and how long it works already.
    fn stats(&self) -> String {
        let mut stats = format!("{} · {}", self.role, self.model);
        if let Some(branch) = &self.branch {
            stats.push_str(&format!(" · ⎇ {branch}"));
        }
        if let Some(looping) = self.looping.as_ref().or(self.looped.as_ref()) {
            stats.push_str(&format!(" · {looping}"));
        }
        if let Some(cost) = self.cost {
            stats.push_str(&format!(" · {}", glut::lang::usd(cost, 4)));
        }
        match self.cache {
            Some(true) => stats.push_str(" · cache ●"),
            Some(false) => stats.push_str(" · cache ○"),
            None => {}
        }
        if let Some(working) = self.working.filter(|working| working.as_secs() >= 1) {
            stats.push_str(&format!(" · {}", took(working)));
        }
        stats
    }

    /// Its card at `width`: glowing while it works or asks, what it asks in the glow; `picked` while the tab's keys
    /// stand on it.
    pub fn lines(&self, width: usize, picked: bool) -> Vec<Line<'static>> {
        let (state, style) = match self.doing {
            Doing::Asks => (tr!(agent_asks_state), theme::glow()),
            Doing::Holds => (tr!(agent_holds_state), theme::glow()),
            Doing::Works => (tr!(agent_works_state), theme::glow()),
            // At rest its frame takes its own hue, muted (T84): which agent it is, seen at a glance.
            Doing::Rests => (
                tr!(agent_rests_state),
                Style::default().fg(theme::soft(theme::pane_hue(self.number))),
            ),
        };
        let live_style = match self.doing {
            Doing::Asks => theme::glow(),
            Doing::Works => theme::strong(),
            Doing::Holds | Doing::Rests => theme::quiet(),
        };
        Card {
            title: &self.title(),
            state,
            live: &self.does(),
            live_style,
            stats: &self.stats(),
            style,
            picked,
        }
        .lines(width)
    }
}

/// A run's time as a card says it: `45s`, `2:14`, `1:02:03`.
pub fn took(ran: std::time::Duration) -> String {
    let secs = ran.as_secs();
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}:{:02}", secs / 60, secs % 60),
        _ => format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEventKind;
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn a_stopped_subagent_says_why_in_its_own_last_words() {
        assert_eq!(
            stopped_why("error: the subagent stopped without answering: Timeout").as_deref(),
            Some("Timeout")
        );
        assert_eq!(
            stopped_why("refused by the owner").as_deref(),
            Some("refused by the owner")
        );
        assert_eq!(stopped_why(""), None);
    }

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: crossterm::event::KeyEventState::NONE,
        }
    }

    fn task(id: &str, label: &str) -> glut::Event {
        glut::Event::ToolCall {
            turn: 1,
            id: id.into(),
            name: "task".into(),
            arguments: format!(r#"{{"description":"{label}","prompt":"go"}}"#),
        }
    }

    fn ended(id: &str) -> glut::Event {
        glut::Event::ToolResult {
            turn: 1,
            id: id.into(),
            name: "task".into(),
            ok: true,
            output: "ok".into(),
            truncated: false,
        }
    }

    fn text(rows: &[(Option<Row>, Line<'static>)]) -> Vec<String> {
        rows.iter().map(|(_, line)| line.to_string()).collect()
    }

    /// The subagents of a stream as the tab lists them, with nothing to say of a copy or a cost.
    fn plain(stream: &crate::transcript::Transcript) -> Vec<Sub> {
        subs(stream, &|_| None, &|_| None, None)
    }

    #[test]
    fn alone_the_subagents_stand_running_first_then_the_newest_and_the_chosen_is_marked() {
        let mut stream = crate::transcript::Transcript::default();
        for event in [
            task("a", "first"),
            ended("a"),
            task("b", "second"),
            ended("b"),
            task("c", "third"),
        ] {
            stream.take(&event);
        }
        let list = listed(&[], None, plain(&stream));
        let tasks: Vec<&str> = list.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(tasks, ["third", "second", "first"]);
        let (third, first) = (list[0].at.row(), list[2].at.row());
        let rows = listed_lines(&list, Some(&first), 40);
        let said = text(&rows);
        // The running one is a card of six rows (room above and below its words), an ended one a single line. No heading:
        // there is no other session.
        assert_eq!(said.len(), 6 + 1 + 1, "{said:?}");
        assert!(
            said[0].starts_with("╭─ ⬡ third") && said[0].ends_with("running ─╮"),
            "{said:?}"
        );
        assert!(said[2].starts_with("│ starting…"), "{said:?}");
        assert!(said[4].starts_with("│ 0 calls"), "{said:?}");
        assert!(said[5].starts_with("╰──"), "{said:?}");
        assert!(said[6].contains("✓ second · done · 0 calls"), "{said:?}");
        assert!(said[7].starts_with('▸') && said[7].contains("first"));
        assert!(
            said.iter().take(6).all(|row| row.width() == 40),
            "the card fills the width: {said:?}"
        );
        // Little room: the chosen one is still shown, a card with less room than it needs from its top.
        assert_eq!(from_which(&rows, Some(&first), 0, 1), 7);
        assert_eq!(from_which(&rows, Some(&third), 5, 1), 0);
        // Without one the wheel goes where it likes, no further than the end.
        assert_eq!(from_which(&rows, None, 3, 4), 3);
        assert_eq!(from_which(&rows, None, 99, 4), 4);
    }

    fn mate(id: u64, doing: Doing) -> Mate {
        Mate {
            id,
            you: false,
            hidden: true,
            name: format!("agent {id}"),
            number: 2,
            role: "reviewer".into(),
            model: "m/x".into(),
            doing,
            live: "bash cargo test\u{202e}".into(),
            cost: Some(0.0123),
            cache: Some(true),
            working: Some(std::time::Duration::from_secs(134)),
            looping: None,
            looped: None,
            branch: None,
            says: None,
            subs: Vec::new(),
        }
    }

    #[test]
    fn who_waits_for_the_owner_stands_first_with_its_subagents_under_it() {
        let mut stream = crate::transcript::Transcript::default();
        for event in [task("a", "own one"), task("b", "own two"), ended("a")] {
            stream.take(&event);
        }
        let own = plain(&stream);
        let mut works = mate(3, Doing::Works);
        works.subs = own.clone();
        let mut free = mate(4, Doing::Rests);
        free.cost = None;
        let crew = [mate(1, Doing::Rests), free, works, mate(5, Doing::Asks)];
        let list = listed(&crew, Some(1), own);
        let rows = listed_lines(&list, Some(&Row::Mate(5)), 60);
        let said = text(&rows);
        let at = |what: &str| {
            said.iter()
                .position(|row| row.contains(what))
                .unwrap_or_else(|| panic!("no {what}: {said:#?}"))
        };
        // The session that shows the tab stands at work for its running subagent, though its own turn is over.
        let order = [
            at("Waiting for you · 1"),
            at("agent 5"),
            at("At work · 2"),
            at("agent 1 · you"),
            at("Done or free · 1"),
            at("agent 4"),
            at("at least $0.0369 together"),
        ];
        assert!(order.is_sorted(), "{order:?} {said:#?}");
        assert!(at("agent 3") < at("Done or free · 1"));
        // Whose a row is, a click and the keys know by its session and path.
        let whose: Vec<&Row> = rows.iter().filter_map(|(row, _)| row.as_ref()).collect();
        assert!(whose.contains(&&Row::Sub(vec![0])) && whose.contains(&&Row::Theirs(3, vec![0])));
        // A subagent's card is indented and still ends inside the panel.
        let card = said.iter().find(|row| row.contains("own two")).unwrap();
        assert!(card.starts_with("   ╭─"), "{card}");
        assert!(said.iter().all(|row| row.width() <= 60), "{said:#?}");
        // The first entry's heading comes into sight with it.
        assert_eq!(from_which(&rows, Some(&Row::Mate(5)), 4, 8), 0);
    }

    #[test]
    fn a_nested_subagent_stands_under_the_one_that_started_it() {
        let sub = |path: &[usize], task: &str, state| Sub {
            path: path.to_vec(),
            task: task.into(),
            state,
            asks: false,
            model: None,
            cost: Some(0.5),
            end: "done".into(),
            live: String::new(),
            stats: "1 call".into(),
        };
        let list = nested(
            vec![
                sub(&[4], "parent", ToolState::Done),
                sub(&[4, 1], "child", ToolState::Running),
                sub(&[2], "older", ToolState::Done),
            ],
            None,
        );
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].under[0].name, "child");
        assert_eq!(list[0].presses(), Stands::Works);
        // One whose parent is not told of still stands somewhere.
        assert_eq!(
            nested(vec![sub(&[9, 1], "lost", ToolState::Done)], None).len(),
            1
        );
    }

    #[test]
    fn a_session_is_a_card_with_what_it_does_and_its_numbers() {
        let working = Mate {
            name: "reviewer".into(),
            ..mate(2, Doing::Works)
        };
        let text = |mate: &Mate, width| -> Vec<String> {
            let lines = mate.lines(width, false);
            lines.iter().map(ToString::to_string).collect()
        };
        let said = text(&working, 48);
        // Room above and below its words; its numbers whole, wrapped rather than cut.
        assert_eq!(said.len(), 6, "{said:?}");
        assert!(
            said[0].starts_with("╭─ ⬡ reviewer") && said[0].ends_with("works ─╮"),
            "{said:?}"
        );
        assert!(said[1].trim_matches(|c| c == '│' || c == ' ').is_empty());
        assert!(
            said[2].starts_with("│ bash cargo test ") && !said[2].contains('\u{202e}'),
            "{said:?}"
        );
        assert!(said[3].trim_matches(|c| c == '│' || c == ' ').is_empty());
        assert!(
            said[4].contains("reviewer · m/x · $0.0123 · cache ● · 2:14"),
            "{said:?}"
        );
        let long = Mate {
            live: "word ".repeat(40),
            looped: Some("↻ ended 2/2".into()),
            branch: Some("main".into()),
            ..working.clone()
        };
        let said = text(&long, 48);
        assert_eq!(
            said.len(),
            8,
            "two rows of words at the most, the numbers on two: {said:?}"
        );
        assert!(said[3].contains('…'), "{said:?}");
        assert!(
            said[5].contains("⎇ main · ↻ ended 2/2"),
            "its branch, and an ended loop: {said:?}"
        );
        assert!(said.iter().all(|row| row.width() == 48), "{said:?}");
        // What its model said it works on stands before what it does right now — while it works, and never as Glut's word.
        let told = Mate {
            says: Some("the login".into()),
            ..working.clone()
        };
        assert!(text(&told, 60)[2].contains("\"the login\" · bash cargo test"));
        let rests = Mate {
            doing: Doing::Rests,
            ..told
        };
        let line = rests.line(60, true);
        assert_eq!(line.len(), 2);
        assert!(
            line[0]
                .to_string()
                .starts_with("▸⬡ reviewer · bash cargo test")
        );
        assert_eq!(text(&working, 20).len(), 1, "too narrow for a frame");
        assert_eq!(took(std::time::Duration::from_secs(3723)), "1:02:03");
        assert_eq!(took(std::time::Duration::from_secs(45)), "45s");
    }

    #[test]
    fn keys_scroll_open_a_nested_one_and_go_back() {
        let mut view = View::new(vec![3]);
        assert_eq!(view.key(press(KeyCode::Up), 10, 0), Step::None);
        assert_eq!(view.scroll, 1);
        assert_eq!(view.key(press(KeyCode::PageUp), 10, 0), Step::None);
        assert_eq!(view.scroll, 9);
        view.key(press(KeyCode::End), 10, 0);
        assert_eq!(view.scroll, 0);
        assert_eq!(view.key(press(KeyCode::Char('2')), 10, 1), Step::None);
        assert_eq!(view.key(press(KeyCode::Char('1')), 10, 1), Step::Open(1));
        assert_eq!(view.key(press(KeyCode::Esc), 10, 1), Step::Back);
        // Home and further up never overflow.
        view.key(press(KeyCode::Home), 10, 0);
        view.key(press(KeyCode::Up), 10, 0);
        view.key(press(KeyCode::PageUp), 10, 0);
        assert_eq!(view.scroll, usize::MAX);
    }
}
