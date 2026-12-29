//! Draws a frame: the header, the stream (or Glimm's welcome), an open question, the input and a line of keys.

use glut::paths::Real as _;
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::app::App;
use crate::transcript::wrap;
use crate::{glimm, select, session, theme};

/// The most rows the input grows to before it scrolls.
const INPUT_ROWS: usize = 8;
/// The most rows of its target an ask shows.
const ASK_ROWS: usize = 12;
/// How far what an ask is about stands in from the card's edge: apart from the choices under it.
const ASK_INDENT: usize = 2;
/// The most rows the reason takes under what is asked.
const ASK_WHY_ROWS: usize = 2;
/// The most rows the `/` list shows (T85): a handful to choose from, the rest ↑↓ or a letter away.
const SUGGESTION_ROWS: usize = 10;
/// The `/` list's widest: a name and a few words.
const SUGGESTION_WIDTH: u16 = 60;
/// The most rows a server's form takes (T67): a field per row, the focused one always in sight.
const FORM_ROWS: usize = 16;
/// The side panel takes this part of the screen (a third, the owner's choice), never less than its narrowest width;
/// and the screen it needs beside the stream.
const PANEL_SHARE: u16 = 3;
const PANEL_MIN_WIDTH: u16 = 32;
pub const PANEL_MIN_SCREEN: u16 = 100;

/// The side panel's width on a screen `width` columns wide: a third of it, never narrower than its minimum.
fn panel_width(width: u16) -> u16 {
    (width / PANEL_SHARE).max(PANEL_MIN_WIDTH)
}

/// What a session's drawing has around it: the whole screen (one pane), or a pane among others (T36a).
#[derive(Debug, Clone, Default)]
pub struct Chrome {
    /// The pane's number, shown first in its footer; `None` alone on the screen.
    pub number: Option<u8>,
    /// The pane the keys go to: its footer glows, the cursor is its.
    pub active: bool,
    /// It is looked at over another pane: the frame around it says what its keys do.
    pub peeked: bool,
    /// The other panes and background agents waiting for the owner's word, each said with how to reach it ("pane 2
    /// asks — ⌃P", "reviewer asks — /show reviewer"): the active pane's footer says so.
    pub others_ask: Vec<String>,
}

impl Chrome {
    fn whole() -> Self {
        Chrome {
            number: None,
            active: true,
            peeked: false,
            others_ask: Vec::new(),
        }
    }

    fn alone(&self) -> bool {
        self.number.is_none()
    }
}

/// One session alone on the whole screen — what the tests draw.
#[cfg(test)]
pub fn draw(frame: &mut Frame, app: &mut App) {
    draw_in(frame, app, frame.area(), &Chrome::whole());
}

/// The screen's panes (T36a): one is drawn as ever; several share the header, stand side by side or one above the
/// other, each with its own footer, and the active one's side panel takes the right where there is room.
pub fn draw_panes(frame: &mut Frame, panes: &mut crate::panes::Panes) {
    // Who waits for the owner's word elsewhere, and how to get there (T36a, T36e).
    let asking: Vec<(u64, String)> = panes
        .list
        .iter()
        .filter(|pane| {
            // A message held in a background agent waits for an Enter no screen shows (T36e).
            pane.app.waits_for_owner() || (pane.background && !pane.app.mail.held().is_empty())
        })
        .map(|pane| {
            let said = match (&pane.name, pane.background) {
                (Some(name), true) if !pane.app.waits_for_owner() => {
                    tr!(holds_message, name = name)
                }
                (Some(name), true) => tr!(agent_asks, name = name),
                _ => tr!(pane_asks, n = pane.number),
            };
            (pane.id, said)
        })
        .collect();
    let others_ask = |key: u64| -> Vec<String> {
        asking
            .iter()
            .filter(|(other, _)| *other != key)
            .map(|(_, said)| said.clone())
            .collect()
    };
    if !panes.split() {
        let active = panes.active;
        let area = frame.area();
        let pane = &mut panes.list[active];
        pane.area = area;
        let chrome = Chrome {
            others_ask: others_ask(pane.id),
            ..Chrome::whole()
        };
        draw_in(frame, &mut pane.app, area, &chrome);
        draw_peek(frame, panes, area);
        draw_arena_card(frame, panes);
        return draw_tiles(frame, panes);
    }
    let [header, body] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(frame.area());
    let active = panes.active;
    draw_header(frame, &panes.list[active].app, header);
    let panel = panel_width(body.width);
    // The panel only where every pane keeps its minimum beside it.
    let beside = panes.needs(SPLIT_PANE_MIN);
    let room = body.width >= beside + panel;
    let shows_panel = room && panes.list[active].app.panel == Some(true);
    let body = if shows_panel {
        let [body, side] =
            Layout::horizontal([Constraint::Min(1), Constraint::Length(panel)]).areas(body);
        let app = &mut panes.list[active].app;
        let cwd = app.parts.config.cwd.clone();
        app.project_todos.refresh(&cwd);
        draw_panel(frame, app, side);
        body
    } else {
        body
    };
    let (areas, placed) = panes.areas(body);
    // The active pane last: its cursor is the one the terminal shows. Background agents stand nowhere, and a pane
    // held as a tab only on its tab's line (T36f).
    let mut order: Vec<usize> = (0..panes.list.len())
        .filter(|at| *at != active && !panes.list[*at].background)
        .collect();
    order.push(active);
    for at in order {
        let pane = &mut panes.list[at];
        pane.area = areas[at];
        if areas[at].is_empty() {
            pane.app.panel_drawn = false;
            pane.app.panel_fits = room;
            pane.app.ask_area = Rect::default();
            continue;
        }
        let chrome = Chrome {
            number: Some(pane.number),
            active: at == active,
            peeked: false,
            others_ask: if at == active {
                others_ask(pane.id)
            } else {
                Vec::new()
            },
        };
        pane.app.panel_fits = room;
        draw_in(frame, &mut pane.app, areas[at], &chrome);
        // Beside the panes; what lies over the pane's own stream was drawn with it.
        pane.app.panel_drawn |= at == active && shows_panel;
    }
    if let Some(tabs) = &placed.tabs {
        draw_tabs(frame, panes, tabs);
    }
    // A quiet line parts panes side by side.
    for line in placed.lines {
        for y in line.y..line.y + line.height {
            frame.render_widget(
                Paragraph::new(Span::styled("│", theme::quiet())),
                Rect::new(line.x, y, 1, 1),
            );
        }
    }
    let area = panes.list[active].area;
    draw_peek(frame, panes, area);
    draw_arena_card(frame, panes);
    draw_tiles(frame, panes);
}

/// The arena's comparison card (T61) over the whole window: a row per model with its numbers and check, below them
/// the chosen model's diff — or two side by side.
fn draw_arena_card(frame: &mut Frame, panes: &mut crate::panes::Panes) {
    let area = frame.area();
    // Too small to read, or a question open in a pane: the card stands aside for the frame, taking no key.
    let asked = panes.list.iter().any(|pane| pane.app.waits_for_owner());
    if let Some(card) = &mut panes.card {
        card.drawn = area.width >= 40 && area.height >= 12 && !asked;
        if !card.drawn {
            return;
        }
    }
    let (task, checks) = match &panes.arena {
        Some(arena) => (
            crate::transcript::clean(&crate::transcript::cut(&arena.task, 60)),
            arena.checks.clone(),
        ),
        None => (String::new(), Vec::new()),
    };
    let Some(card) = &mut panes.card else { return };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme::glow())
        .title(Span::styled(
            format!(" {} ", tr!(arena_compared, task = task)),
            theme::glow(),
        ))
        .title_bottom(Span::styled(
            format!(" {} ", tr!(arena_card_keys)),
            theme::quiet(),
        ));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    let table_rows = card.rows.len() as u16;
    let [table, _, diff] = Layout::vertical([
        Constraint::Length(table_rows),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .areas(inner);
    let wide = |pick: fn(&crate::arena::Row) -> &String| {
        card.rows
            .iter()
            .map(|row| pick(row).chars().count())
            .max()
            .unwrap_or(0)
    };
    let (name_w, state_w, took_w, cost_w) = (
        wide(|row| &row.name),
        wide(|row| &row.state).min(28),
        wide(|row| &row.took),
        wide(|row| &row.cost),
    );
    let [fastest, cheapest, leanest] = crate::arena::best(&card.rows);
    let best = |won: Option<usize>, at: usize, style: Style| {
        if won == Some(at) {
            Style::default()
                .fg(theme::c().fine)
                .add_modifier(Modifier::BOLD)
        } else {
            style
        }
    };
    let lines: Vec<Line> = card
        .rows
        .iter()
        .enumerate()
        .map(|(at, row)| {
            let chosen = at == card.selected || (card.side && at == card.beside());
            let style = if chosen {
                theme::glow()
            } else {
                Style::default()
            };
            let check = checks.get(at).copied().unwrap_or_default();
            let state: String = row.state.chars().take(state_w).collect();
            Line::from(vec![
                Span::styled(if at == card.selected { "▸ " } else { "  " }, theme::glow()),
                Span::styled(format!("{} {:<name_w$}  ", at + 1, row.name), style),
                Span::styled(format!("{} ", tr!(arena_check_label)), theme::quiet()),
                Span::styled(
                    format!("{}  ", check.mark()),
                    match check {
                        crate::arena::Check::Passed => Style::default().fg(theme::c().fine),
                        crate::arena::Check::Failed => theme::fault(),
                        _ => theme::quiet(),
                    },
                ),
                Span::styled(
                    format!("{} ", if row.answered { "✓" } else { "✗" }),
                    if row.answered {
                        Style::default().fg(theme::c().fine)
                    } else {
                        theme::fault()
                    },
                ),
                Span::styled(format!("{state:<state_w$}  "), theme::quiet()),
                Span::styled(
                    format!("{:>took_w$}  ", row.took),
                    best(fastest, at, Style::default()),
                ),
                Span::styled(
                    format!("{:>cost_w$}  ", row.cost),
                    best(cheapest, at, Style::default()),
                ),
                Span::styled(
                    format!("{}  ", row.tokens),
                    best(leanest, at, theme::quiet()),
                ),
                Span::styled(format!("{}  ", row.calls), theme::quiet()),
                Span::raw(format!("{}  ", row.changed)),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), table);
    let shown: Vec<usize> = if card.side {
        vec![card.selected, card.beside()]
    } else {
        vec![card.selected]
    };
    let columns: Vec<Constraint> = shown.iter().map(|_| Constraint::Fill(1)).collect();
    let places = Layout::horizontal(columns).spacing(1).split(diff);
    let height = usize::from(diff.height.saturating_sub(1));
    card.page = height;
    let longest = shown
        .iter()
        .map(|at| card.diff_lines(*at).len())
        .max()
        .unwrap_or(0);
    card.scroll = card.scroll.min(longest.saturating_sub(height));
    for (at, place) in shown.iter().zip(places.iter()) {
        let name = card
            .rows
            .get(*at)
            .map(|row| row.name.clone())
            .unwrap_or_default();
        let mut lines = vec![Line::from(Span::styled(
            format!("{} {name}", at + 1),
            theme::strong(),
        ))];
        lines.extend(
            card.diff_lines(*at)
                .iter()
                .skip(card.scroll)
                .take(height)
                .map(|(sign, row)| {
                    let style = match sign {
                        crate::arena::Sign::Added => Style::default().fg(theme::c().fine),
                        crate::arena::Sign::Removed => Style::default().fg(theme::c().fault),
                        crate::arena::Sign::Hunk => theme::glow(),
                        crate::arena::Sign::Head | crate::arena::Sign::Same => theme::quiet(),
                    };
                    Line::from(Span::styled(row.clone(), style))
                }),
        );
        frame.render_widget(Paragraph::new(lines), *place);
    }
}

/// The tiles (T69) at the window's top right, over everything but the gate's questions.
fn draw_tiles(frame: &mut Frame, panes: &mut crate::panes::Panes) {
    // Only the questions drawn this frame: a pane held as a tab or sent to the background shows none, but where the
    // owner looks at it.
    let asks: Vec<Rect> = panes
        .list
        .iter()
        .filter(|pane| Some(pane.id) == panes.peek || !pane.background && !pane.area.is_empty())
        .map(|pane| pane.app.ask_area)
        .filter(|area| !area.is_empty())
        .collect();
    for (spot, rows) in panes.tiles.place(frame.area(), &asks) {
        frame.render_widget(Clear, spot);
        frame.render_widget(Paragraph::new(rows), spot);
    }
}

/// Panes held as tabs where the room is too small for all (T36f): each by its number and role in its hue, the one shown
/// marked, one that asks the owner in Glut's glow.
fn draw_tabs(frame: &mut Frame, panes: &crate::panes::Panes, tabs: &crate::panes::Tabs) {
    let names: Vec<(u64, String)> = tabs
        .panes
        .iter()
        .map(|id| (*id, panes.tab_name(*id)))
        .collect();
    for (id, spot) in crate::panes::tab_spots(tabs.area, &names, tabs.shown) {
        let name = names
            .iter()
            .find(|(named, _)| *named == id)
            .map_or_else(String::new, |(_, name)| name.clone());
        let asks = panes
            .list
            .iter()
            .any(|pane| pane.id == id && pane.app.waits_for_owner());
        let number = panes
            .list
            .iter()
            .find(|pane| pane.id == id)
            .map_or(1, |pane| pane.number);
        let style = if id == tabs.shown {
            theme::strong().add_modifier(ratatui::style::Modifier::REVERSED)
        } else if asks {
            theme::glow()
        } else {
            // T84: a tab in its pane's hue, muted.
            Style::default().fg(theme::soft(theme::pane_hue(number)))
        };
        frame.render_widget(
            Paragraph::new(Span::styled(format!(" {name} "), style)),
            spot,
        );
    }
}

/// `/peek` (T36e): a background agent's stream over the active pane's area, only to read — its name and how to close
/// it in the frame.
fn draw_peek(frame: &mut Frame, panes: &mut crate::panes::Panes, area: Rect) {
    let Some(id) = panes.peek else { return };
    if area.width < 20 || area.height < 6 {
        // Too small to read: no peek swallowing the keys unseen.
        return panes.close_peek();
    }
    let Some(pane) = panes.list.iter_mut().find(|pane| pane.id == id) else {
        panes.peek = None;
        return;
    };
    let name = pane
        .name
        .clone()
        .unwrap_or_else(|| tr!(pane_named, n = pane.number));
    let title = if pane.app.waits_for_owner() {
        tr!(peek_answers, name = name)
    } else {
        tr!(peek_title, name = name)
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme::quiet())
        .title(Span::styled(format!(" {} ", title), theme::quiet()));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    let chrome = Chrome {
        number: None,
        active: false,
        peeked: true,
        others_ask: Vec::new(),
    };
    draw_in(frame, &mut pane.app, inner, &chrome);
}

/// The narrowest a pane beside another is let be before the side panel stays away.
const SPLIT_PANE_MIN: u16 = 60;

/// One session in `area`: alone, the whole screen with its header and side panel; among panes, without either.
fn draw_in(frame: &mut Frame, app: &mut App, area: Rect, chrome: &Chrome) {
    let input_width = usize::from(area.width.saturating_sub(2));
    let (rows, cursor) = app.input.layout(input_width);
    let input_height = rows.len().clamp(1, INPUT_ROWS) as u16 + 1;
    // Whether the side panel shows this frame.
    // The stream spans the whole width, so whether the panel fits is known before the layout.
    if chrome.alone() {
        app.panel_fits = area.width >= PANEL_MIN_SCREEN;
    }
    // Among panes the panel is the screen's, beside them: it stood there the frame before when it does now.
    let panel_shows = if chrome.alone() {
        app.panel == Some(true) && app.panel_fits
    } else {
        app.panel_drawn
    };
    // The plan's ask is its dialog over the stream (T19), not a card below it.
    let plan_asking = app.plan_asks();
    // A server's card stands where the gate's would (T67); the gate asks one question at a time, so never both.
    // The rows that must stay in sight are; the fields drawn count as seen — ⏎ sends only once each one was.
    let form_lines = app.form.as_mut().map(|form| {
        let width = usize::from(area.width.saturating_sub(4));
        let most = usize::from(area.height / 2).clamp(3, FORM_ROWS);
        let drawn = form.lines(width, most);
        let window = drawn.window(most);
        form.was_drawn(&drawn, &window, width);
        drawn
            .lines
            .into_iter()
            .skip(window.start)
            .take(most)
            .collect::<Vec<_>>()
    });
    let ask_rows = app
        .ask
        .as_mut()
        .filter(|_| !plan_asking && form_lines.is_none())
        .map(|open| {
            let most = usize::from(area.height / 3).clamp(3, ASK_ROWS);
            let width = usize::from(area.width.saturating_sub(4)).saturating_sub(ASK_INDENT);
            if open.request.keychain {
                let mut target = keychain_rows(open, width, most);
                // A command longer than its window ends in the row saying where the window stands.
                let under = (open.rows > open.window)
                    .then(|| target.pop())
                    .flatten()
                    .map(|row| vec![(row, true)])
                    .unwrap_or_default();
                // A 🔑 card stays as tall as it was: every row it counts as shown is one it has the room to draw.
                return AskRows {
                    target,
                    under,
                    why: Vec::new(),
                    airy: false,
                    roomy: false,
                };
            }
            // What must stand under what is asked — a run outside the sandbox, every time; else what the second model
            // said (T52) — shares the card's rows with it, as one text: a long command gives way, never the line.
            let said = if open.request.unsandboxed {
                Some((tr!(ask_unsandboxed_line).to_owned(), false))
            } else {
                open.request
                    .note
                    .as_ref()
                    .map(|note| (tr!(ask_judged, note = note), true))
            };
            let (target, under) = match said {
                Some((line, quietly)) => {
                    let together = format!("{}\n{line}", open.about());
                    let together = glut_app::text::revealed_lines(&together);
                    let mut rows = glut_app::ask::rows(&together, width, most);
                    let own = wrap(&line, width).len();
                    // Cut short, the rows end in the text's tail: that much of the line at most.
                    let cut_short = rows.len() < wrap(&together, width).len();
                    let own = if cut_short {
                        own.min(glut_app::ask::TAIL_ROWS)
                    } else {
                        own
                    };
                    let under = rows
                        .split_off(rows.len().saturating_sub(own))
                        .into_iter()
                        .map(|row| (row, quietly))
                        .collect();
                    (rows, under)
                }
                None => (glut_app::ask::rows(&open.about(), width, most), Vec::new()),
            };
            // Why the gate asks, where that is more than the mode: shown only where the pane has the room. A run
            // outside the sandbox has said its reason already, in the title and the line under the command.
            let reason = open.reason.as_deref();
            let why = glut_app::ask::why_of(open.beside, reason)
                .filter(|_| !open.request.unsandboxed)
                .map(|reason| {
                    let mut rows = wrap(&tr!(ask_why, reason = reason), width);
                    if rows.len() > ASK_WHY_ROWS {
                        rows.truncate(ASK_WHY_ROWS);
                        if let Some(last) = rows.last_mut() {
                            *last = crate::transcript::cut(&format!("{last}…"), width);
                        }
                    }
                    rows
                })
                .unwrap_or_default();
            AskRows {
                target,
                under,
                why,
                airy: false,
                roomy: true,
            }
        });
    let mut ask_rows = ask_rows;
    let waiting = waiting_lines(app, usize::from(area.width));
    let (side_lines, side_height) = side_rows(app, area);
    // The target, then a row per choice: once, each scope, refuse.
    let height_of = |rows: &AskRows, scopes: usize| (rows.len() + 2 + scopes.min(9)) as u16 + 2;
    let scopes = app
        .ask
        .as_ref()
        .filter(|_| !plan_asking)
        .map(|open| open.request.scopes.len());
    // The reason and the empty rows around what is asked are extras: given only from the rows the pane has beyond
    // the input, the card itself and a few rows of the stream — a short pane's card is as tall as it always was, so
    // its last choice is never cut.
    if let (Some(rows), Some(scopes)) = (&mut ask_rows, scopes) {
        let reason = std::mem::take(&mut rows.why);
        let needed =
            input_height + height_of(rows, scopes) + side_height + waiting.len() as u16 + LIVE_ROOM;
        let mut spare = usize::from(area.height.saturating_sub(needed));
        if rows.roomy && reason.len() <= spare {
            spare -= reason.len();
            rows.why = reason;
        }
        rows.airy = rows.roomy && spare >= 2;
    }
    let ask_height = ask_rows
        .as_ref()
        .zip(scopes)
        .map_or(0, |(rows, scopes)| height_of(rows, scopes));
    let ask_height = match &form_lines {
        Some(lines) => lines.len() as u16 + 2,
        None => ask_height,
    };
    // A short pane keeps its rows for the stream and the input (T75): the line needs room beyond them — the header,
    // the keys' row and a few rows of the stream.
    let room = input_height + ask_height + side_height + waiting.len() as u16 + LIVE_ROOM;
    let live = live_line(app, usize::from(area.width)).filter(|_| area.height >= room);
    // Theirs needs one row more, the live line first.
    let beside =
        beside_line(app, usize::from(area.width)).filter(|_| area.height > room.saturating_add(1));
    // The team it leads, in what is left beyond both: its stations before its members. The goal goes before it.
    let mut spare = area
        .height
        .saturating_sub(room + u16::from(live.is_some()) + u16::from(beside.is_some()));
    let goal = goal_line(app, usize::from(area.width)).filter(|_| spare > 0);
    spare -= u16::from(goal.is_some());
    let width = usize::from(area.width);
    let team = app.squad.as_ref().map_or_else(Vec::new, |team| {
        crate::squad::rows(team, &app.crew, app.seat, width, usize::from(spare))
    });
    let [
        header,
        stream,
        side,
        ask,
        team_rows,
        goal_row,
        queue,
        live_row,
        input,
        beside_row,
        keys,
    ] = Layout::vertical([
        Constraint::Length(if chrome.alone() { 1 } else { 0 }),
        Constraint::Min(1),
        Constraint::Length(side_height),
        Constraint::Length(ask_height),
        Constraint::Length(team.len() as u16),
        Constraint::Length(u16::from(goal.is_some())),
        Constraint::Length(waiting.len() as u16),
        Constraint::Length(u16::from(live.is_some())),
        Constraint::Length(input_height),
        Constraint::Length(u16::from(beside.is_some())),
        Constraint::Length(1),
    ])
    .areas(area);
    if let Some(beside) = beside {
        frame.render_widget(Paragraph::new(beside), beside_row);
    }
    if let Some(goal) = goal {
        frame.render_widget(Paragraph::new(goal), goal_row);
    }
    let spots = team.iter().zip(team_rows.rows());
    app.squad_spots = spots
        .filter_map(|((id, _), row)| Some((row, (*id)?)))
        .collect();
    let team: Vec<Line> = team.into_iter().map(|(_, line)| line).collect();
    frame.render_widget(Paragraph::new(team), team_rows);
    if !waiting.is_empty() {
        frame.render_widget(Paragraph::new(waiting), queue);
    }
    if let Some(live) = live {
        frame.render_widget(Paragraph::new(live), live_row);
    }
    if chrome.alone() {
        draw_header(frame, app, header);
    }
    // The side panel (T28) takes the right of the stream where the screen is wide enough for both; among panes it is
    // the screen's, drawn beside them.
    app.stream_width = stream.x + stream.width;
    let stream = if chrome.alone() && panel_shows {
        // The to-dos are looked at once per frame the panel shows: their count heads the tab, the model may change
        // them.
        let cwd = app.parts.config.cwd.clone();
        app.project_todos.refresh(&cwd);
        let [stream, panel] = Layout::horizontal([
            Constraint::Min(40),
            Constraint::Length(panel_width(stream.width)),
        ])
        .areas(stream);
        draw_panel(frame, app, panel);
        app.stream_width = stream.x + stream.width;
        app.panel_drawn = true;
        stream
    } else {
        app.panel_drawn = false;
        stream
    };
    // Before the first message there are only notes (the guides read, a provider's word): Glimm welcomes above them.
    if app.welcoming() {
        let width = stream.width.saturating_sub(1).max(8);
        let thinking = app.transcript.thinking;
        let notes: usize = app
            .transcript
            .blocks
            .iter_mut()
            .map(|block| block.lines(width, thinking).len())
            .sum();
        let notes = (notes as u16).min(stream.height / 2);
        let [welcome, below] =
            Layout::vertical([Constraint::Min(1), Constraint::Length(notes)]).areas(stream);
        draw_welcome(frame, app, welcome);
        if notes > 0 {
            draw_stream(frame, app, below);
        }
    } else {
        draw_stream(frame, app, stream);
    }
    app.ask_area = Rect::default();
    if let Some(rows) = ask_rows {
        app.ask_area = ask;
        draw_ask(frame, app, ask, rows);
    }
    if let Some(lines) = form_lines {
        draw_form(frame, app, ask, lines);
    }
    draw_input(
        frame,
        app,
        input,
        (&rows, cursor, input_width),
        chrome.active,
    );
    let cwd = app.parts.config.cwd.clone();
    // One row: a line break in a hostile HEAD would part the width counted from the width drawn.
    let branch = app
        .branch
        .name(&cwd)
        .map(|name| crate::transcript::clean(name).replace('\n', " "));
    app.chord_card = chord_card_fits(stream);
    // Over the stream while it has the keys, where there is no room for it beside: every tab is reached in a narrow
    // window too.
    if chrome.active && app.panel_over() {
        let cwd = app.parts.config.cwd.clone();
        app.project_todos.refresh(&cwd);
        frame.render_widget(Clear, stream);
        draw_panel(frame, app, stream);
        app.stream_width = stream.x;
        app.panel_drawn = true;
    }
    draw_keys(frame, app, keys, branch, chrome);
    // The window takes the wheel only where it was drawn whole this frame.
    if let Some(side) = &mut app.side {
        side.area = Rect::default();
    }
    draw_side(frame, app, side, side_lines);
    if app.picker.is_some() {
        draw_picker(frame, app, stream);
    } else if app.help.is_some() {
        draw_help(frame, app, stream);
    } else if app.keys_sheet.is_some() {
        draw_keys_sheet(frame, app, stream);
    } else if app.review.open {
        draw_review(frame, app, stream);
    } else if app.plan_view.is_some() {
        draw_plan(frame, app, stream);
    } else if app.agent_view.is_some() {
        draw_agent(frame, app, stream);
    } else if app.picture_view.is_some() {
        draw_picture(frame, app, stream);
    } else {
        draw_suggestions(frame, app, stream);
        draw_paths(frame, app, stream);
    }
    // Over whatever stands there: what the next key does comes first.
    draw_chord(frame, app, stream);
}

/// The side answer's window (T79) between the stream and the input: its rows and its height — one row while a list
/// or a view stands over the stream, else as many as the answer needs, a third of the screen at most.
fn side_rows(app: &mut App, area: Rect) -> (Vec<Line<'static>>, u16) {
    if app.side.is_none() || area.width < 20 || area.height < 12 {
        return (Vec::new(), 0);
    }
    if side_folded(app) {
        return (Vec::new(), 1);
    }
    let thinking = app.transcript.thinking;
    let Some(side) = &mut app.side else {
        return (Vec::new(), 0);
    };
    // Inside the frame, a cell short of its right side as the stream is.
    let width = area.width.saturating_sub(3).max(8);
    let mut lines: Vec<Line<'static>> = side
        .stream
        .blocks
        .iter_mut()
        .flat_map(|block| block.lines(width, thinking).to_vec())
        .collect();
    if side.waiting() {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(tr!(btw_waiting), theme::glow())));
    }
    // The question's empty row above it is the frame's.
    if lines.first().is_some_and(|line| line.width() == 0) {
        lines.remove(0);
    }
    let most = (area.height / 3).max(5);
    let height = u16::try_from(lines.len())
        .unwrap_or(u16::MAX)
        .saturating_add(2)
        .clamp(5, most);
    (lines, height)
}

/// Whether something stands over the stream that the side answer's window makes room for, folded to one row: a
/// picker, a sheet, a view, the commands' or the paths' list (T79).
fn side_folded(app: &App) -> bool {
    app.picker.is_some()
        || app.help.is_some()
        || app.keys_sheet.is_some()
        || app.review.open
        || app.plan_view.is_some()
        || app.agent_view.is_some()
        || app.picture_view.is_some()
        || app.panel_over()
        || app.paths.is_some()
        || !app.suggestions().is_empty()
}

/// A side question's window (T57, T79) in its own rows above the input: the question, the thinking, the answer as it
/// streams, framed in the glow while it comes — or, folded, one row naming it. The keys go to the input but Esc and
/// the pages.
fn draw_side(frame: &mut Frame, app: &mut App, place: Rect, lines: Vec<Line<'static>>) {
    let Some(side) = &mut app.side else {
        return;
    };
    if place.height == 0 {
        return;
    }
    let style = if side.state == crate::btw::State::Asking {
        theme::glow()
    } else {
        theme::quiet()
    };
    let about = side.about.as_deref().map(|about| {
        crate::transcript::cut(
            &crate::transcript::clean(about),
            usize::from(place.width / 2),
        )
    });
    if place.height == 1 {
        let head = match &about {
            Some(about) => format!("btw · {about} · "),
            None => "btw · ".to_owned(),
        };
        let room = usize::from(place.width).saturating_sub(head.width() + 1);
        let question = crate::transcript::cut(
            &crate::transcript::clean(&side.question).replace('\n', " "),
            room,
        );
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(head, style),
                Span::styled(question, theme::quiet()),
            ])),
            place,
        );
        return;
    }
    let title = match &about {
        Some(about) => format!(" btw · {about} "),
        None => " btw ".to_owned(),
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(style)
        .title(Span::styled(title, style));
    let inner = block.inner(place);
    side.rows = lines.len();
    side.room = usize::from(inner.height);
    let last = side.rows.saturating_sub(side.room);
    side.scroll = if side.follow {
        last
    } else {
        side.scroll.min(last)
    };
    let shown: Vec<Line<'static>> = lines
        .into_iter()
        .skip(side.scroll)
        .take(side.room)
        .collect();
    side.area = place;
    frame.render_widget(Clear, place);
    frame.render_widget(Paragraph::new(shown).block(block), place);
}

/// The review (T17) over the stream: framed in the glow, it waits for the owner's decisions.
fn draw_review(frame: &mut Frame, app: &mut App, area: Rect) {
    if area.width < 20 || area.height < 8 {
        return;
    }
    let (done, all) = app.review.progress();
    let scope = match app.review.scope {
        Some(crate::review::Scope::Session) => tr!(review_session),
        _ => tr!(review_turn),
    };
    let since = crate::transcript::cut(&crate::transcript::clean(&app.review.since), 40);
    let title = crate::transcript::cut(
        &format!(
            " {} ",
            tr!(
                review_title,
                scope = scope,
                since = since,
                done = done,
                all = all
            )
        ),
        usize::from(area.width).saturating_sub(4),
    );
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme::glow())
        .title(Span::styled(title, theme::glow()));
    let inner = block.inner(area);
    let lines = app
        .review
        .lines(usize::from(inner.width), usize::from(inner.height));
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// The plan (T19) over the stream: while Glut asks, framed in the glow with the choices below it; else only to read.
fn draw_plan(frame: &mut Frame, app: &mut App, area: Rect) {
    // Drawn on any screen: while it asks, it is the only place the question shows.
    if area.width < 4 || area.height < 3 {
        return;
    }
    let asking = app.plan_view.as_ref().is_some_and(|view| view.asking);
    let style = if asking {
        theme::glow()
    } else {
        theme::quiet()
    };
    let title = if asking {
        format!(" {} ", tr!(plan_asking_title))
    } else {
        format!(" {} ", tr!(plan_title))
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(style)
        .title(Span::styled(title, style));
    let inner = block.inner(area);
    app.overlay_rows = usize::from(inner.height);
    let modes = app.plan_modes();
    let auto_unsandboxed = !session::sandboxed(&app.parts);
    let others = app.builds_elsewhere();
    let (Some(plan), Some(view)) = (&app.plan, &mut app.plan_view) else {
        return;
    };
    view.elsewhere = others;
    let lines = crate::plan::lines(
        plan,
        &app.todos,
        view,
        &modes,
        auto_unsandboxed,
        usize::from(inner.width),
        usize::from(inner.height),
    );
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// An image shown whole over the stream (T46): as large as the stream holds it, its proportions kept, its line in
/// the frame.
fn draw_picture(frame: &mut Frame, app: &mut App, area: Rect) {
    let Some(image) = app.picture_view.clone() else {
        return;
    };
    if area.width < 12 || area.height < 6 {
        return;
    }
    let title = tr!(picture_title, label = image.label());
    let title = match app.pictures_around(&image) {
        (at, all) if all.len() > 1 => format!(" ← {}/{} → {title} ", at + 1, all.len()),
        _ => format!(" {title} "),
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme::glow())
        .title(Span::styled(title, theme::glow()));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    if crate::pictures::drawing() == crate::pictures::Drawing::Off {
        return;
    }
    let (columns, rows) =
        crate::pictures::fitted(image.width, image.height, inner.width, inner.height);
    let place = Rect {
        x: inner.x + (inner.width - columns) / 2,
        y: inner.y + (inner.height - rows) / 2,
        width: columns,
        height: rows,
    };
    match crate::pictures::lines(&image, columns, rows) {
        Some(lines) => frame.render_widget(Paragraph::new(lines), place),
        None => frame.render_widget(
            Paragraph::new(Span::styled(
                tr!(picture_gone, n = image.number),
                theme::fault(),
            )),
            inner,
        ),
    }
}

/// A subagent's own stream (T18) over the session's: the frame glows while it works.
fn draw_agent(frame: &mut Frame, app: &mut App, area: Rect) {
    if area.width < 20 || area.height < 6 {
        return;
    }
    let thinking = app.transcript.thinking;
    let Some(mut view) = app.agent_view.take() else {
        return;
    };
    let depth = view.path.len();
    let Some(agent) = app.transcript.agent(&view.path) else {
        // Its stream is gone (a rewind, a new session): nothing to show.
        return;
    };
    let style = if agent.state == crate::transcript::ToolState::Running {
        theme::glow()
    } else {
        theme::quiet()
    };
    let title = crate::agents::title(agent, depth, usize::from(area.width).saturating_sub(4));
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(style)
        .title(Span::styled(title, style));
    let inner = block.inner(area);
    let lines = crate::agents::lines(
        agent,
        &mut view,
        inner.width.saturating_sub(1).max(8),
        usize::from(inner.height),
        thinking,
    );
    app.overlay_rows = usize::from(inner.height);
    app.agent_view = Some(view);
    frame.render_widget(Clear, area);
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// The columns the folder keeps in the header before the window's address gives way.
const HEADER_FOLDER_ROOM: usize = 24;

fn draw_header(frame: &mut Frame, app: &App, area: Rect) {
    let working = app.working() || app.ask.is_some() || app.form.is_some();
    let spark_style = if working {
        theme::glow()
    } else {
        Style::default().fg(theme::c().ember)
    };
    // The status lives in the footer (T39): the header names Glut and the folder.
    let mut spans = vec![
        Span::styled(
            format!(" {} ", glimm::spark(app.working(), app.frame)),
            spark_style,
        ),
        Span::styled("Glut", theme::strong()),
    ];
    // The window's address on the right (T83), the name other windows reach this pane by; it gives way first.
    let address = app
        .address
        .as_deref()
        .map(|address| format!("⇄ {} ", crate::transcript::clean(address)))
        .filter(|shown| {
            usize::from(area.width) >= left_width(&spans) + shown.width() + HEADER_FOLDER_ROOM
        });
    let right = address.as_ref().map_or(0, |shown| shown.width());
    let room = usize::from(area.width).saturating_sub(left_width(&spans) + 2 + right);
    if room > 4 {
        spans.push(Span::styled(
            crate::transcript::cut(&format!("  {}", app.folder), room),
            theme::quiet(),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
    if let Some(shown) = address {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(shown, theme::quiet())))
                .alignment(Alignment::Right),
            area,
        );
    }
}

/// The most waiting messages shown above the input; the rest are counted.
const WAITING_ROWS: usize = 4;

/// What waits above the input (T10): messages sent to steer the turn, not taken in yet, and the ones queued for
/// after it — one line each, cut to the width.
fn waiting_lines(app: &App, width: usize) -> Vec<Line<'static>> {
    let steering = app
        .steering
        .as_ref()
        .map(glut::Inbox::waiting)
        .unwrap_or_default();
    let mut all: Vec<(bool, String)> = steering.into_iter().map(|text| (true, text)).collect();
    all.extend(app.queue.iter().map(|text| (false, text.clone())));
    // The mark, the gap and the longest label beside the text.
    let room = width.saturating_sub(26).max(8);
    let working = app.working();
    let mut lines: Vec<Line<'static>> = all
        .iter()
        .take(WAITING_ROWS)
        .map(|(steer, text)| {
            let first = crate::transcript::clean(text.lines().next().unwrap_or(""));
            let (mark, word) = match (steer, working) {
                (true, _) => (Span::styled("↪ ", theme::glow()), tr!(steer_before)),
                (false, true) => (Span::styled("⏭ ", theme::quiet()), tr!(queued_after)),
                (false, false) => (Span::styled("⏭ ", theme::quiet()), tr!(queued_send)),
            };
            Line::from(vec![
                mark,
                Span::raw(crate::transcript::cut(&first, room)),
                Span::styled(format!("  {word}"), theme::quiet()),
            ])
        })
        .collect();
    if all.len() > WAITING_ROWS {
        lines.push(Line::from(Span::styled(
            format!("  {}", tr!(more_waiting, n = all.len() - WAITING_ROWS)),
            theme::quiet(),
        )));
    }
    lines
}

/// The rows a pane keeps beside its input, its card, its panel and its queue before the live line shows (T75): the
/// header, the keys' row, the line itself and three of the stream.
const LIVE_ROOM: u16 = 6;

/// The subagents at work beside the turns (#135), quietly under the input: how many, which of them in copies and what
/// is still to be taken from those, whether one of them asks, and where they are seen. `None` while there is none.
fn beside_line(app: &App, width: usize) -> Option<Line<'static>> {
    let at_work = app.at_work_beside().len();
    let count = (at_work > 0).then(|| crate::texts::t().beside_count.of(at_work as u64));
    let said: Vec<String> = count.into_iter().chain(app.copies_said()).collect();
    if said.is_empty() {
        return None;
    }
    let quiet = theme::quiet();
    let mut spans = vec![Span::styled(format!("  ⬡ {}", said.join(" · ")), quiet)];
    if app.subagent_asks() {
        spans.push(Span::styled(" · ", quiet));
        spans.push(Span::styled(tr!(beside_needs), theme::glow()));
    }
    let hint = Span::styled(format!(" · {}", tr!(beside_hint)), quiet);
    let taken: usize = spans.iter().map(Span::width).sum();
    if taken + hint.width() <= width {
        spans.push(hint);
    }
    Some(Line::from(spans))
}

/// How the goal stands (`/goal`), above the input; `None` without one.
fn goal_line(app: &App, width: usize) -> Option<Line<'static>> {
    let said = glut_app::goal::shown(app.goal.as_ref())?;
    let said = crate::transcript::cut(&said, width.saturating_sub(3));
    let calls = app.goal.as_ref().is_some_and(|goal| !goal.goes_on());
    let style = if calls { theme::glow() } else { theme::quiet() };
    Some(Line::styled(format!("  {said}"), style))
}

/// The live line of the turn under way (T75): above the input while Glut works, `None` at rest.
fn live_line(app: &App, width: usize) -> Option<Line<'static>> {
    if !app.turn_runs() {
        return None;
    }
    let said = crate::live::Said {
        time: app
            .busy_since
            .map(|since| since.elapsed())
            .unwrap_or_default(),
        tokens: app.live.tokens(),
        rate: app.meter.live_rate(),
        effort: app.engine.endpoint.effort.map(|effort| effort.to_string()),
        asking: app.waits_for_owner(),
        frame: (!crate::motion::still()).then_some(app.frame),
    };
    let text = crate::live::line(&app.live, &said, width.saturating_sub(1));
    // The reader mode reads keys as words (`⌃C` as "control C").
    let text = crate::motion::spoken_keys(&text).into_owned();
    // The mark before the time glows as Glimm does; the rest is quiet beside the input.
    let mut chars = text.chars();
    let mark: String = chars.by_ref().take(1).collect();
    Some(Line::from(vec![
        Span::styled(mark, theme::glow()),
        Span::styled(chars.collect::<String>(), theme::quiet()),
    ]))
}

/// How many cells `spans` take.
fn left_width(spans: &[Span]) -> usize {
    spans.iter().map(|span| span.content.width()).sum()
}

/// The widest a text on the start page is set: past it the eye loses the next row.
const WELCOME_WIDTH: usize = 76;

/// `rows` filled to the longest of them: centred, they keep their left edge.
fn set_left(rows: Vec<Line<'static>>) -> Vec<Line<'static>> {
    let widest = rows.iter().map(Line::width).max().unwrap_or(0);
    rows.into_iter()
        .map(|mut row| {
            let fill = widest.saturating_sub(row.width());
            row.spans.push(Span::raw(" ".repeat(fill)));
            row
        })
        .collect()
}

/// What is new in `entry`, in the language read now, in at most `room` rows: a point is there whole or not at all —
/// the first in any case —, and last the command that shows it all.
fn news_rows(entry: &crate::news::Entry, width: usize, room: usize) -> Vec<Line<'static>> {
    let mut rows = vec![Line::from(Span::styled(
        tr!(news_title, version = entry.version),
        theme::strong(),
    ))];
    for (at, point) in crate::news::lines(entry, glut::lang::current())
        .iter()
        .enumerate()
    {
        let parts = crate::transcript::wrap(point, width.saturating_sub(2));
        if at > 0 && rows.len() + parts.len() + 1 > room {
            break;
        }
        let mut code = false;
        for (at, part) in parts.into_iter().enumerate() {
            let mut spans = vec![Span::styled(
                if at == 0 { "• " } else { "  " },
                theme::glow(),
            )];
            // What stands in backticks is typed as it is: set apart, without them.
            for (at, piece) in part.split('`').enumerate() {
                code ^= at > 0;
                let style = if code {
                    theme::strong()
                } else {
                    theme::quiet()
                };
                spans.push(Span::styled(piece.to_owned(), style));
            }
            rows.push(Line::from(spans));
        }
    }
    rows.push(Line::from(Span::styled(
        crate::motion::spoken(tr!(news_again)).into_owned(),
        theme::glow(),
    )));
    rows
}

fn draw_welcome(frame: &mut Frame, app: &mut App, area: Rect) {
    app.rows.clear();
    let mut lines = vec![Line::from(Span::styled("Glut", theme::strong()))];
    lines.push(Line::from(Span::styled(
        app.disguise
            .clone()
            .unwrap_or_else(|| format!("{} · {}", app.engine.provider, app.engine.model_name())),
        theme::quiet(),
    )));
    lines.push(Line::from(Span::styled(app.folder.clone(), theme::quiet())));
    // Read left to right, a block is easier than lines each centred for itself: its rows start under each other.
    let width = usize::from(area.width.saturating_sub(4)).clamp(20, WELCOME_WIDTH);
    // The very first start (TUI9c): the keys to begin with, and `/init` where the folder has no guide yet.
    if app.first_start {
        let mut first = vec![tr!(welcome_keys), tr!(welcome_modes)];
        if app.parts.config.cwd.join("AGENTS.md").look().is_none() {
            first.push(tr!(welcome_init));
        }
        let rows = first
            .into_iter()
            .flat_map(|line| crate::transcript::wrap(&crate::motion::spoken(line), width))
            .map(|row| Line::from(Span::styled(row, theme::glow())))
            .collect();
        lines.push(Line::default());
        lines.extend(set_left(rows));
    }
    // #158: once after an update, what is new — until the first message or command. The newest version alone: what
    // came before it, and what the screen has no room for, is /news'.
    // Glimm above them all, as large as there is room for: what is to be read comes first.
    let large = glimm::lines(glimm::Size::Large, glimm::Mood::Resting, app.frame);
    let height = usize::from(area.height);
    let news = app.news.first().copied();
    // An empty row, the news' head, their first point and where the rest is.
    let least = lines.len() + news.map_or(0, |entry| 1 + news_rows(entry, width, 0).len());
    let figure = if least + large.len() < height {
        large
    } else {
        glimm::lines(glimm::Size::Mini, glimm::Mood::Resting, app.frame)
    };
    let figure = if least + figure.len() < height {
        figure.into_iter().chain([Line::default()]).collect()
    } else {
        Vec::new()
    };
    let mut lines: Vec<Line> = figure.into_iter().chain(lines).collect();
    let room = height.saturating_sub(lines.len() + 1);
    if let Some(entry) = news {
        lines.push(Line::default());
        lines.extend(set_left(news_rows(entry, width, room)));
        // Cut off, it was not read: it comes again.
        app.news_shown |= lines.len() <= height;
    }
    // T44: started where no session was kept yet, the newest projects — `/projects` picks one, no key of its own.
    let home = app.parts.home.clone();
    let now = chrono::Utc::now();
    let projects: Vec<Line> = app
        .welcome_projects()
        .iter()
        .map(|project| {
            let when = project.last.map_or_else(
                || tr!(pinned).into(),
                |last| crate::projects::ago(last, now),
            );
            Line::from(vec![
                Span::styled(crate::transcript::clean(&project.name()), theme::strong()),
                Span::styled(
                    format!(
                        "  {} · {when}",
                        crate::transcript::clean(&crate::projects::shown_path(
                            &project.folder,
                            &home
                        ))
                    ),
                    theme::quiet(),
                ),
            ])
        })
        .collect();
    if !projects.is_empty() {
        lines.push(Line::default());
        lines.extend(projects);
        lines.push(Line::from(Span::styled(
            crate::motion::spoken(tr!(projects_pick)).into_owned(),
            theme::glow(),
        )));
    }
    let height = lines.len() as u16;
    let top = area.y + area.height.saturating_sub(height) / 2;
    let place = Rect {
        y: top,
        height: height.min(area.height),
        ..area
    };
    frame.render_widget(Paragraph::new(lines).centered(), place);
}

/// The keys of the reading mode, as they act on the block it is at.
fn reading_hint(app: &App) -> &'static str {
    let block = app
        .reading
        .and_then(|reading| app.transcript.blocks.get(reading.block));
    if block.is_some_and(crate::transcript::Block::has_drawings) {
        tr!(hint_reading_drawing)
    } else {
        tr!(hint_reading)
    }
}

fn draw_stream(frame: &mut Frame, app: &mut App, area: Rect) {
    let width = area.width.saturating_sub(1).max(8);
    let height = usize::from(area.height);
    // A selection belongs to the width it was made at: laid out anew, its lines are other lines.
    if app
        .selection
        .is_some_and(|selection| selection.width != width)
    {
        app.selection = None;
    }
    let texts = app.search.is_some();
    let chosen = app.reading.map(|reading| reading.block);
    // The reading mode's block is scrolled into view first: whole where it fits, else its head at the top. Only the
    // blocks' lengths are needed for that (each laid out once and kept), not their lines.
    if let Some(reading) = &mut app.reading
        && std::mem::take(&mut reading.jump)
        && reading.block < app.transcript.blocks.len()
    {
        let after: usize = app.transcript.blocks[reading.block + 1..]
            .iter_mut()
            .map(|block| block.lines(width, app.transcript.thinking).len())
            .sum();
        let length = app.transcript.blocks[reading.block]
            .lines(width, app.transcript.thinking)
            .len();
        let top = after + length;
        if top > app.scroll + height || length > height {
            app.scroll = top.saturating_sub(height);
        } else if after < app.scroll {
            app.scroll = after;
        }
    }
    // Each block's lines are made once and kept: their count is cheap, their text kept beside them (T47).
    let thinking = app.transcript.thinking;
    let total: usize = app
        .transcript
        .blocks
        .iter_mut()
        .map(|block| block.lines(width, thinking).len())
        .sum();
    // The search finds its matches when its query or the stream changed — not at every frame — and scrolls to the
    // one shown before the screen's lines are taken.
    if texts {
        app.search_texts = true;
        let layouts = crate::transcript::layouts();
        let changed = app.search.as_ref().is_some_and(|search| {
            search.fresh || search.searched.as_ref() != Some(&(search.query.clone(), layouts))
        });
        if changed {
            let mut all: Vec<String> = Vec::with_capacity(total);
            for block in &mut app.transcript.blocks {
                all.extend_from_slice(block.texts(width, thinking));
            }
            if let Some(search) = &mut app.search {
                search.matches = select::matches(&search.query, &all);
                search.searched = Some((search.query.clone(), layouts));
            }
        }
    }
    // A search closed gives its texts up: kept, they would double what a long stream holds.
    if !texts && std::mem::take(&mut app.search_texts) {
        app.transcript
            .blocks
            .iter_mut()
            .for_each(crate::transcript::Block::forget_texts);
    }
    if let Some(search) = &mut app.search {
        if search.fresh {
            search.fresh = false;
            search.current = search.matches.len().checked_sub(1);
            search.jump = true;
        }
        search.current = search.current.filter(|at| *at < search.matches.len());
        // The match shown is scrolled to the middle of the stream.
        if std::mem::take(&mut search.jump)
            && let Some((line, _, _)) = search.current.map(|at| search.matches[at])
        {
            app.scroll = total.saturating_sub(line + 1 + height / 2);
        }
    }
    // Only what can be on the screen is taken: lines from the end until the screen and the scroll are covered.
    let wanted = height + app.scroll.min(total.saturating_sub(height));
    let mut taken: Vec<(usize, Line<'static>)> = Vec::new();
    for at in (0..app.transcript.blocks.len()).rev() {
        if taken.len() >= wanted {
            break;
        }
        let lines = app.transcript.blocks[at].lines(width, thinking);
        for line in lines.iter().rev() {
            taken.push((at, line.clone()));
        }
    }
    taken.reverse();
    app.stream_lines = total;
    app.stream_height = height;
    app.stream_x = area.x;
    app.stream_layout = width;
    // A stream that shrank (tool lines folded) cannot stay scrolled further than it is long.
    app.scroll = app.scroll.min(total.saturating_sub(height));
    let end = taken.len().saturating_sub(app.scroll.min(taken.len()));
    let start = end.saturating_sub(height);
    let shown = &taken[start..end];
    // The stream's line of the first one taken: the taken lines are the stream's last.
    let first_line = total - taken.len() + start;
    // Short streams sit at the bottom, next to the input, like a terminal's.
    let pad = height.saturating_sub(shown.len());
    app.rows = shown
        .iter()
        .enumerate()
        .map(|(row, (block, _))| (area.y + (pad + row) as u16, *block, first_line + row))
        .collect();
    let mut lines: Vec<Line> = vec![Line::default(); pad];
    lines.extend(shown.iter().map(|(_, line)| line.clone()));
    let place = Rect { width, ..area };
    frame.render_widget(Paragraph::new(lines), place);
    mark_stream(frame, app, place);
    // The reading mode's block: its rows faintly underlaid across the stream, so it is seen where its text is however
    // wide the window — what has a background of its own (code, a match, a selection) keeps it —, and a bar in the
    // column the stream leaves free at its right.
    if let Some(chosen) = chosen {
        let tint = theme::mix(theme::ground(), theme::c().quiet, 0.25);
        for (row, block, _) in &app.rows {
            if *block == chosen {
                for x in area.x..area.x + width {
                    if let Some(cell) = frame.buffer_mut().cell_mut(Position { x, y: *row })
                        && cell.bg == ratatui::style::Color::Reset
                    {
                        cell.bg = tint;
                    }
                }
                let bar = Rect {
                    x: area.x + width,
                    y: *row,
                    width: 1,
                    height: 1,
                };
                frame.render_widget(Paragraph::new(Span::styled("▐", theme::glow())), bar);
            }
        }
    }
    if app.scroll > 0 {
        let mark = format!(" {} ", tr!(scroll_more, n = app.scroll));
        let place = Rect {
            x: area.x + area.width.saturating_sub(mark.width() as u16 + 1),
            y: area.y + area.height.saturating_sub(1),
            width: mark.width() as u16,
            height: 1,
        };
        frame.render_widget(Paragraph::new(Span::styled(mark, theme::glow())), place);
    }
}

/// The selection and the search's matches over the stream drawn: the selection reversed, the matches on a dim
/// amber, the match shown in the glow.
fn mark_stream(frame: &mut Frame, app: &App, area: Rect) {
    let paint = |frame: &mut Frame, row: u16, from: usize, to: usize, style: Style| {
        let right = area.x + area.width;
        for col in from..to {
            let Ok(col) = u16::try_from(col) else { break };
            let x = area.x.saturating_add(col);
            if x >= right {
                break;
            }
            if let Some(cell) = frame.buffer_mut().cell_mut(Position { x, y: row }) {
                cell.set_style(style);
            }
        }
    };
    for (row, _, line) in &app.rows {
        if let Some(search) = &app.search {
            for (at, (found, from, to)) in search.matches.iter().enumerate() {
                if found == line {
                    let style = if search.current == Some(at) {
                        Style::default().bg(theme::c().glow).fg(theme::c().ink)
                    } else {
                        Style::default().bg(theme::c().found)
                    };
                    paint(frame, *row, *from, *to, style);
                }
            }
        }
        if let Some((from, to)) = app
            .selection
            .and_then(|selection| selection.columns(*line, usize::from(area.width)))
        {
            paint(
                frame,
                *row,
                from,
                to,
                Style::default().add_modifier(Modifier::REVERSED),
            );
        }
    }
}

/// What an ask card shows above its choices.
struct AskRows {
    /// What is asked about — the command, the path, the host —, wrapped.
    target: Vec<String>,
    /// What must be said under it, and whether quietly: the second model's word is, the warning of a run outside
    /// the sandbox is not.
    under: Vec<(String, bool)>,
    /// Why the gate asks, where the pane has the room for it.
    why: Vec<String>,
    /// An empty row above and below, where the pane has the room.
    airy: bool,
    /// Whether this card takes the reason and the empty rows at all: a 🔑 card does not.
    roomy: bool,
}

impl AskRows {
    fn len(&self) -> usize {
        self.target.len() + self.under.len() + self.why.len() + if self.airy { 2 } else { 0 }
    }
}

fn draw_ask(frame: &mut Frame, app: &App, area: Rect, rows: AskRows) {
    let Some(open) = &app.ask else { return };
    // The mode beside the tool: in `auto` a question is rare, and says so.
    let mode = session::mode_label(app.mode());
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme::glow())
        .title(Span::styled(
            match (&open.request.plugin, &open.request.from) {
                // Plugins step 3: a plugin's command or read says whose it is — the owner answers the plugin.
                (Some(plugin), _) => format!(
                    " ⬡ {} · {mode} ",
                    tr!(
                        plugin_asks_tool,
                        name = crate::transcript::cut(&crate::transcript::clean(plugin), 40),
                        tool = crate::transcript::clean(&open.request.tool)
                    )
                ),
                // T40: beside others a subagent's ask says whose it is.
                (None, Some(from)) => format!(
                    " ⬡ {} · {mode} ",
                    tr!(
                        agent_asks_tool,
                        name = crate::transcript::cut(&crate::transcript::clean(from), 40),
                        tool = crate::transcript::clean(&open.request.tool)
                    )
                ),
                (None, None) => format!(
                    " {} · {mode} ",
                    tr!(
                        glut_asks_tool,
                        tool = crate::transcript::clean(&open.request.tool)
                    )
                ),
            } + &if open.request.keychain {
                // T74: the command would run with the Keychain open.
                format!("· 🔑 {} ", tr!(ask_keychain))
            } else if open.request.unsandboxed {
                format!("· ⚠ {} ", tr!(ask_unsandboxed))
            } else {
                String::new()
            },
            theme::glow(),
        ));
    let indent = " ".repeat(ASK_INDENT);
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let mut lines: Vec<Line> = Vec::new();
    if rows.airy {
        lines.push(Line::default());
    }
    lines.extend(
        rows.target
            .into_iter()
            .map(|row| Line::from(Span::styled(format!("{indent}{row}"), bold))),
    );
    lines.extend(rows.under.into_iter().map(|(row, quietly)| {
        let style = if quietly {
            theme::quiet()
        } else {
            Style::default()
        };
        Line::from(Span::styled(format!("{indent}{row}"), style))
    }));
    lines.extend(
        rows.why
            .into_iter()
            .map(|row| Line::from(Span::styled(format!("{indent}{row}"), theme::quiet()))),
    );
    if rows.airy {
        lines.push(Line::default());
    }
    let key = |key: String| {
        Span::styled(
            format!(" {key}  "),
            theme::glow().add_modifier(Modifier::BOLD),
        )
    };
    let width = usize::from(area.width.saturating_sub(4));
    lines.push(Line::from(vec![
        key("y".into()),
        Span::raw(tr!(allow_once)),
    ]));
    // The scope stands where the language puts it, in bold.
    // A plugin's "always" holds for it alone and lasts until /plugins takes it back (plugins step 5).
    let allow_scope = if open.request.plugin.is_some() {
        crate::texts::t().allow_scope_plugin
    } else {
        crate::texts::t().allow_scope
    };
    let (before, after) = allow_scope
        .split_once("{scope}")
        .unwrap_or((allow_scope, ""));
    for (at, scope) in open.request.scopes.iter().take(9).enumerate() {
        let scope =
            // Its end stays: ` *` there is how far it goes.
            glut_app::text::cut_middle(&crate::transcript::clean(scope), width.saturating_sub(30));
        lines.push(Line::from(vec![
            key((at + 1).to_string()),
            Span::raw(before),
            Span::styled(scope, Style::default().add_modifier(Modifier::BOLD)),
            Span::styled(after, theme::quiet()),
        ]));
    }
    lines.push(Line::from(vec![key("n".into()), Span::raw(tr!(refuse))]));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    // The question takes every column: no Glimm beside it (owner, 2026-11-05: a figure there was too playful).
    frame.render_widget(Paragraph::new(lines), inner);
}

/// A server's card (T67): who asks in its title, its lines.
fn draw_form(frame: &mut Frame, app: &App, area: Rect, lines: Vec<Line<'static>>) {
    let Some(form) = &app.form else { return };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme::glow())
        .title(Span::styled(form.title(), theme::glow()));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(Paragraph::new(lines), inner);
}

/// The side panel's first line: the header's spark and a word for what the session does now.
fn panel_state(app: &App) -> Line<'static> {
    use glimm::Mood;
    let (word, style) = match app.mood() {
        Mood::Working => (tr!(panel_working), theme::glow()),
        Mood::Waiting => (tr!(panel_waiting), theme::glow()),
        Mood::Done => (tr!(panel_done), theme::quiet()),
        Mood::Failed => (tr!(panel_failed), theme::fault()),
        Mood::Resting => (tr!(panel_resting), theme::quiet()),
    };
    Line::from(vec![
        Span::styled(
            format!(" {} ", glimm::spark(app.working(), app.frame)),
            style,
        ),
        Span::styled(word.to_string(), style),
    ])
}

/// A 🔑 card's command (T74b): all of it, never its middle left out — a window of `most` rows the owner moves with
/// ↑↓, a last row saying where it stands; the card marks when the window has reached the end.
pub(crate) fn keychain_rows(
    open: &mut crate::app::OpenAsk,
    width: usize,
    most: usize,
) -> Vec<String> {
    let rows = wrap(&glut_app::text::revealed_lines(&open.request.target), width);
    // Wrapped anew (the window resized): what was seen counts afresh.
    if rows.len() != open.rows {
        open.rows = rows.len();
        open.seen_rows = 0;
    }
    if rows.len() <= most {
        open.window = rows.len();
        open.seen_rows = rows.len();
        return rows;
    }
    let window = most.saturating_sub(1).max(1);
    open.window = window;
    let last_start = rows.len() - window;
    open.scroll = open.scroll.min(last_start);
    // Only rows read in order count: a jump past unseen rows leaves them unseen.
    if open.scroll <= open.seen_rows {
        open.seen_rows = open.seen_rows.max(open.scroll + window);
    }
    let mut shown: Vec<String> = rows[open.scroll..open.scroll + window].to_vec();
    shown.push(tr!(
        ask_scroll,
        from = open.scroll + 1,
        to = open.scroll + window,
        total = rows.len()
    ));
    shown
}

fn draw_input(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    (rows, cursor, width): (&[String], (usize, usize), usize),
    active: bool,
) {
    let [rule, text] = Layout::vertical([Constraint::Length(1), Constraint::Min(1)]).areas(area);
    app.input_spot = None;
    // A line that runs as the owner's command says so before Enter: `!` for Glut to see, `‼` for the owner alone —
    // its rule, its mark and its whole line in the theme's warning colour, so a shell command about to run is told
    // apart from a message while it is still being typed (`! glut` is not one and stays plain). A secret, a sign-in
    // or the search in the input's place hides the line, and the warning with it.
    let command = if app.secret.is_none() && !app.asks_to_open() && app.search.is_none() {
        crate::shell::owners_command(&app.input.text())
    } else {
        None
    };
    let in_command = command.is_some();
    // T84: the rule above the input shows the mode the next message runs in — the default's stays quiet.
    let rule_style = if in_command {
        theme::shell()
    } else {
        use glut::permissions::Mode;
        match app.mode() {
            Mode::Plan => Style::default().fg(theme::soft(theme::c().owner)),
            Mode::AcceptEdits => Style::default().fg(theme::soft(theme::c().fine)),
            Mode::Auto => Style::default().fg(theme::soft(theme::c().glow)),
            _ => theme::quiet(),
        }
    };
    frame.render_widget(
        Paragraph::new(Span::styled(
            "─".repeat(usize::from(area.width)),
            rule_style,
        )),
        rule,
    );
    // A secret asked for (T56) takes the input's place: its prompt, and a dot for each character up to a few.
    if let Some(secret) = &app.secret {
        let label = format!("{} ", crate::transcript::clean(&secret.prompt));
        let dots = if secret.typed.is_empty() {
            String::new()
        } else {
            crate::mcp::DOTS.to_owned()
        };
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(label.clone(), theme::glow()),
                Span::raw(dots.clone()),
            ])),
            text,
        );
        if active {
            frame.set_cursor_position(Position {
                x: text.x + (label.width() + dots.width()).min(usize::from(text.width)) as u16,
                y: text.y,
            });
        }
        return;
    }
    // A sign-in's address waits for the owner's word to open it (T56).
    if let Some(opening) = app.opening.as_ref().filter(|_| app.asks_to_open()) {
        let asks = match &opening.what {
            glut_app::mcp::Opens::Address(_) => tr!(mcp_open_ask),
            glut_app::mcp::Opens::Server(_) => tr!(mcp_allow_ask),
        };
        frame.render_widget(Paragraph::new(Span::styled(asks, theme::glow())), text);
        return;
    }
    // The search takes the input's place while it is open; the input waits below it, unchanged.
    if let Some(search) = &app.search {
        let found = match (search.current, search.matches.len()) {
            (_, 0) if search.query.is_empty() => String::new(),
            (_, 0) => format!("  {}", tr!(no_match)),
            (Some(at), count) => format!("  {}", tr!(match_of, at = at + 1, count = count)),
            (None, count) => format!("  {}", tr!(matches, count = count)),
        };
        let query = crate::transcript::clean(&search.query);
        let label = format!("{} ", tr!(search_label));
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(label.clone(), theme::glow()),
                Span::raw(query.clone()),
                Span::styled(found, theme::quiet()),
            ])),
            text,
        );
        if active {
            frame.set_cursor_position(Position {
                x: text.x + (label.width() + query.width()) as u16,
                y: text.y,
            });
        }
        return;
    }
    let visible = usize::from(text.height);
    let first = cursor.0.saturating_sub(visible.saturating_sub(1));
    let first_mark = match command {
        Some((true, _)) => Span::styled("‼ ", theme::shell().add_modifier(Modifier::BOLD)),
        Some((false, _)) => Span::styled("! ", theme::shell().add_modifier(Modifier::BOLD)),
        None => Span::styled("› ", theme::glow()),
    };
    app.input_spot = Some((text, first, width));
    // What a drag or the vi mode marked, lit as the stream lights its selection.
    let marked = app
        .input_selection
        .or_else(|| app.vi.as_ref()?.marked(&app.input));
    let spans = marked.map(|_| app.input.row_spans(width));
    let lines: Vec<Line> = rows
        .iter()
        .enumerate()
        .skip(first)
        .take(visible)
        .map(|(at, row)| {
            let mark = if at == 0 {
                first_mark.clone()
            } else {
                Span::raw("  ")
            };
            let lit = marked.zip(spans.as_ref().and_then(|spans| spans.get(at)));
            match lit {
                Some(((a, b), &(line, start, end))) => {
                    let (from, to) = if a <= b { (a, b) } else { (b, a) };
                    let lo = if from.0 < line {
                        start
                    } else if from.0 == line {
                        from.1.clamp(start, end)
                    } else {
                        end
                    };
                    let hi = if to.0 > line {
                        end
                    } else if to.0 == line {
                        to.1.clamp(start, end)
                    } else {
                        start
                    };
                    let chars: Vec<char> = row.chars().collect();
                    // An empty line that is marked shows as one cell of it.
                    let break_alone = chars.is_empty() && (from.0..to.0).contains(&line);
                    let part = |a: usize, b: usize| -> String {
                        chars[a.saturating_sub(start).min(chars.len())
                            ..b.saturating_sub(start).min(chars.len())]
                            .iter()
                            .collect()
                    };
                    Line::from(vec![
                        mark,
                        Span::raw(part(start, lo)),
                        Span::styled(
                            if break_alone {
                                " ".to_owned()
                            } else {
                                part(lo, hi.max(lo))
                            },
                            Style::default().add_modifier(Modifier::REVERSED),
                        ),
                        Span::raw(part(hi.max(lo), end)),
                    ])
                }
                None => Line::from(vec![mark, Span::raw(row.clone())]),
            }
        })
        .collect();
    let mut lines = lines;
    // The line's own text takes that colour too — its mark and every row of it, so a command about to run in the
    // owner's terminal is seen at once among ordinary messages.
    if in_command {
        for line in &mut lines {
            line.style = theme::shell();
        }
    }
    // What a typed command still takes, faint after the cursor: its arguments, or the rest of the word begun.
    if rows.len() == 1
        && app.input.at_end()
        && let Some(ghost) =
            crate::commands::ghost(&app.input.text(), |source| app.argument_values(source))
        && let Some(line) = lines.last_mut()
    {
        line.spans.push(Span::styled(
            ghost,
            theme::quiet().add_modifier(Modifier::DIM),
        ));
    }
    // An answer to the model's question, as faint: ⇥ takes it.
    if app.input.is_empty()
        && let Some(reply) = app.offer.reply()
        && let Some(line) = lines.last_mut()
    {
        line.spans.push(Span::styled(
            crate::text::cut(&crate::suggest::shown(reply), width),
            theme::quiet().add_modifier(Modifier::DIM),
        ));
    }
    frame.render_widget(Paragraph::new(lines), text);
    if active && app.ask.is_none() && app.form.is_none() && app.picker.is_none() {
        frame.set_cursor_position(Position {
            x: text.x + 2 + cursor.1 as u16,
            y: text.y + (cursor.0 - first) as u16,
        });
    }
}

/// The footer (T39): the status as segments — the vi state, the mode, the model, the context, the cost, the branch —
/// and the key hints, the moment's or the usual ones.
fn draw_keys(frame: &mut Frame, app: &App, area: Rect, branch: Option<String>, chrome: &Chrome) {
    use crate::footer::Segment;
    // The reader mode's footer is plain: Powerline's glyphs say nothing to a screen reader (TUI9b).
    let separators = if crate::motion::reader() {
        crate::footer::Separators::Plain
    } else {
        app.separators
    };
    let mode = app.mode();
    let mut segments = Vec::new();
    let asks = app.waits_for_owner();
    // Among panes the number comes first (T36a): the active one glows, one that waits for the owner's word while
    // the keys are elsewhere is the fault colour, so it is seen from the other pane.
    // The pane's role beside its number (T36c): "2 reviewer"; alone, a segment of its own after the mode.
    let role = app.role.as_deref().map(crate::transcript::clean);
    if let Some(number) = chrome.number {
        let label = match &role {
            Some(role) => format!("{number} {role}"),
            None => number.to_string(),
        };
        // T84: each pane in its own hue — strong where the keys are, muted beside.
        segments.push(if chrome.active {
            Segment::marked(
                label,
                if theme::plain() {
                    theme::c().glow
                } else {
                    theme::pane_hue(number)
                },
                0,
            )
        } else if asks {
            Segment::marked(label, theme::c().fault, 0)
        } else {
            Segment::hued(label, theme::pane_hue(number), 0)
        });
    }
    // The vi mode's state first, where a vi user looks for it.
    if let Some(vi) = &app.vi {
        let name = vi.mode.name();
        segments.push(if vi.commands() {
            Segment::marked(name, theme::c().glow, 0)
        } else {
            Segment::calm(name, 0)
        });
    }
    // The mode is where the owner looks before sending: auto glows, it does the most without asking.
    segments.push(match mode {
        glut::permissions::Mode::Auto => {
            Segment::marked(session::mode_label(mode), theme::c().glow, 0)
        }
        glut::permissions::Mode::Plan => {
            Segment::marked(session::mode_label(mode), theme::c().owner, 0)
        }
        glut::permissions::Mode::AcceptEdits => {
            Segment::hued(session::mode_label(mode), theme::c().fine, 0)
        }
        _ => Segment::hued(session::mode_label(mode), theme::c().owner, 0),
    });
    if let (None, Some(role)) = (chrome.number, &role) {
        segments.push(Segment::hued(role.clone(), theme::c().syntax.kind, 0));
    }
    // T64c: the owner's editor Glut is connected to.
    if let Some(name) = app.ide.name() {
        let name = footer_name(&name);
        segments.push(Segment::hued(
            tr!(ide_footer, ide = name),
            theme::c().fine,
            1,
        ));
    }
    // T74: the Keychain open to every command stands beside the mode, in the fault colour, as long as it is.
    if app.parts.tools.keychain().is_open() {
        segments.push(Segment::marked(tr!(keychain_footer), theme::c().fault, 0));
    }
    let mut model = format!("{} · {}", app.engine.provider, app.engine.model_name());
    if let Some(effort) = app.engine.endpoint.effort {
        model.push_str(&format!(" · {effort}"));
    }
    // A blind arena's model goes by its letter until the owner picked (T61).
    if let Some(disguise) = &app.disguise {
        model.clone_from(disguise);
    }
    segments.push(Segment::hued(
        crate::transcript::clean(&model).replace('\n', " "),
        theme::c().link,
        1,
    ));
    let window = app.meter_window();
    let mut context = crate::footer::context(
        window.used,
        window.window.map(|(size, _)| size),
        window.compacts_at,
    );
    // T36e: whether the provider still holds the cache — only once it has said it caches at all.
    if app.cache_seen {
        let warm = app
            .warm_until
            .is_some_and(|until| until > std::time::Instant::now());
        context.text.push_str(if warm { " ●" } else { " ○" });
    }
    segments.push(context);
    // TUI10: how fast the model wrote at the last turn — while one works, the live line above the input (T75) counts
    // its time and its speed.
    let rate = if app.working() {
        None
    } else {
        app.meter.last_rate().map(|rate| format!("{rate:.0} tok/s"))
    };
    if let Some(rate) = rate {
        segments.push(Segment::hued(rate, theme::c().code, 2));
    }
    // `/budget`: the session's limit beside the cost it counts — `0.84 $ / 2 $`, or tokens on a subscription.
    let budget = app.session.budget;
    let budget_replaces_cost =
        matches!(budget, Some(glut_app::budget::Budget::Usd(_))) && app.budget_footer().is_some();
    if let Some(text) = app.budget_footer().filter(|_| budget_replaces_cost) {
        segments.push(Segment::hued(text, theme::c().code, 2));
    } else if let Some(cost) = app.cost {
        segments.push(Segment::hued(glut::lang::usd(cost, 4), theme::c().code, 2));
    } else if let Some(known) = app.engine.plan {
        // A subscription's use is the plan's (PV4): its name where money would stand.
        segments.push(Segment::hued(
            tr!(plan_footer, name = known.name),
            theme::c().code,
            2,
        ));
    }
    if let Some(text) = app.budget_footer().filter(|_| !budget_replaces_cost) {
        segments.push(Segment::hued(text, theme::c().code, 2));
    }
    // A switch kept for the turn's end (T73b).
    if let Some(after) = &app.switch_after {
        segments.push(Segment::calm(tr!(switch_footer, what = after.shown), 1));
    }
    if let Some(branch) = branch {
        segments.push(Segment::hued(
            format!("{} {branch}", separators.branch_sign()),
            theme::c().syntax.keyword,
            3,
        ));
    }
    // #159: a newer Glut is out — marked, so it is seen, and kept longer than the branch where the line is short.
    if let Some(version) = crate::version::available() {
        segments.push(Segment::marked(
            tr!(update_footer, version = version),
            theme::c().glow,
            2,
        ));
    }
    // P4: a plugin's update waits for `glut plugin update`.
    let waiting = crate::version::plugins_waiting();
    if !waiting.is_empty() {
        segments.push(Segment::marked(
            tr!(plugins_update_footer, n = waiting.len()),
            theme::c().glow,
            2,
        ));
    }
    let scopes = app
        .ask
        .as_ref()
        .map_or(0, |open| open.request.scopes.len().min(9));
    // An open question's keys come before any toast.
    let hints = if app.chord_waits() {
        // Its card lists the keys; the line does only where there is no room for that.
        if app.chord_card {
            tr!(chord_leaves).to_owned()
        } else {
            tr!(hint_chord).to_owned()
        }
    } else if let Some(form) = &app.form {
        if form.is_page() {
            tr!(hint_page).to_owned()
        } else if !form.armed() {
            tr!(hint_form_begin).to_owned()
        } else {
            tr!(hint_form).to_owned()
        }
    } else if let Some(toast) = app.toast().filter(|_| app.ask.is_none()) {
        toast.to_owned()
    } else if let Some((alone, _)) = crate::shell::owners_command(&app.input.text()) {
        if alone {
            tr!(hint_shell_alone).to_owned()
        } else {
            tr!(hint_shell).to_owned()
        }
    } else if app.secret.is_some() {
        tr!(hint_secret).to_owned()
    } else if app.side.is_some() && app.ask.is_none() {
        tr!(hint_btw).to_owned()
    } else if app.asks_to_open() {
        tr!(hint_opening).to_owned()
    } else if app.search.is_some() {
        tr!(hint_search).to_owned()
    } else if app.plan_asks() {
        tr!(hint_plan).to_owned()
    } else if app.ask.is_some() && app.reads_on() {
        reading_hint(app).to_owned()
    } else if app.ask.is_some() && scopes > 0 {
        // `a` is the first scope's other key (T71): named, as it works.
        let keys = if scopes == 1 {
            "1/a".to_owned()
        } else {
            format!("1–{scopes}/a")
        };
        tr!(hint_ask_scopes, keys = keys)
    } else if app.ask.is_some() {
        tr!(hint_ask).to_owned()
    } else if app.reading.is_some() {
        reading_hint(app).to_owned()
    } else if app.plan_view.is_some() || app.keys_sheet.is_some() {
        tr!(hint_scroll).to_owned()
    } else if app.agent_view.is_some() {
        tr!(hint_agent).to_owned()
    } else if app.picker.is_some() {
        tr!(hint_picker).to_owned()
    } else if app.working() {
        tr!(hint_working).to_owned()
    } else {
        tr!(hint_usual).to_owned()
    };
    // A pane the keys are not in shows only what waits there; the active one says which other pane asks.
    let hints = if !chrome.active {
        if asks && !chrome.peeked {
            tr!(hint_other_asks).to_owned()
        } else {
            String::new()
        }
    } else if !chrome.others_ask.is_empty() {
        format!("{} · {hints}", chrome.others_ask.join(" · "))
    } else {
        hints
    };
    // Any other hint is the moment's: it goes after the segments that may.
    let moment = hints != tr!(hint_working) && hints != tr!(hint_usual);
    let line = crate::footer::line(
        segments,
        &crate::motion::spoken(&hints),
        usize::from(area.width),
        separators,
        moment,
    );
    frame.render_widget(Paragraph::new(line), area);
}

/// The panel width from which the To-dos tab shows its count beside its name.
const TABS_WITH_COUNT: u16 = 46;

/// The side panel: its tabs — the plan the run keeps (done quiet, under way glowing, open plain) and the gate, live
/// (T15) — under Glimm, who heads it with the session's mood.
fn draw_panel(frame: &mut Frame, app: &mut App, area: Rect) {
    use crate::app::Tab;
    use glut::planning::TodoStatus;
    let open = app.project_todos.open();
    // The count stands beside the name only where the panel has room for it.
    let names = crate::texts::t().tab_names;
    let todos_title = if open > 0 && area.width >= TABS_WITH_COUNT {
        format!("{} {open}", names[4])
    } else {
        names[4].to_owned()
    };
    // The panel with the keys (TUI9a) shows it in its edge.
    let edge = if app.panel_focus {
        theme::glow()
    } else {
        theme::quiet()
    };
    let tabs = [
        (Tab::Plan, names[0]),
        (Tab::Gate, names[1]),
        (Tab::Meter, names[2]),
        (Tab::Agents, names[3]),
        (Tab::Todos, todos_title.as_str()),
        (Tab::Runs, names[5]),
        (Tab::Plugins, names[7]),
        (Tab::Keys, names[6]),
    ];
    app.panel_area = area;
    // The names stand right of the edge, over the panel's own rows where one row does not take them all; each where a
    // click finds it (T71).
    let mut rows = Vec::new();
    app.panel_spots.clear();
    for (down, names) in tab_rows(&tabs, usize::from(area.width.saturating_sub(1)))
        .into_iter()
        .enumerate()
    {
        let (mut spans, mut x) = (Vec::new(), area.x + 1);
        for (tab, name) in names {
            let cells = u16::try_from(name.width()).unwrap_or(u16::MAX);
            if let Some(tab) = tab {
                let y = area.y + u16::try_from(down).unwrap_or(u16::MAX);
                let spot = Rect::new(x, y, cells, 1).intersection(area);
                app.panel_spots
                    .push((spot, crate::app::PanelSpot::Tab(tab)));
            }
            x = x.saturating_add(cells);
            // The shown one as the panes' tabs show theirs: filled, so it is seen without its colour too.
            spans.push(if tab == Some(app.tab) {
                Span::styled(name, theme::strong().add_modifier(Modifier::REVERSED))
            } else {
                Span::styled(name, theme::quiet())
            });
        }
        rows.push(Line::from(spans));
    }
    let title = rows.remove(0);
    let block = Block::default()
        .borders(Borders::LEFT)
        .border_style(edge)
        .title(title);
    let inner = block.inner(area);
    let width = usize::from(area.width.saturating_sub(4)).max(8);
    // One quiet line heads the panel with the session's state; Glimm stays out of it (owner, 2026-11-05: a figure
    // there was too playful).
    let mut lines: Vec<Line> = rows;
    lines.push(Line::default());
    lines.push(panel_state(app));
    if app.tab == Tab::Meter {
        lines.push(Line::default());
        // T42: a guide grown too large heads the meter, in orange, as long as it is.
        for warning in app.guide_warnings() {
            for row in wrap(&warning, width) {
                lines.push(Line::from(Span::styled(format!(" {row}"), theme::glow())));
            }
            lines.push(Line::default());
        }
        let keys = panel_keys(app, width);
        let room = usize::from(area.height).saturating_sub(lines.len() + keys.len() + 2);
        let body =
            crate::meter::Lines::lines(&app.meter, &app.meter_window(), width + 2, PANEL_BODY_MOST);
        lines.extend(scrolled(body, &mut app.panel_scroll, room));
        lines.push(Line::default());
        lines.extend(keys);
        frame.render_widget(Paragraph::new(lines).block(block), area);
        return;
    }
    if app.tab == Tab::Agents {
        lines.push(Line::default());
        let keys = panel_keys(app, width);
        let room = usize::from(area.height).saturating_sub(lines.len() + keys.len() + 3);
        let chosen = app.agents_row();
        let body = agent_lines(app, chosen.as_ref(), width);
        let kept = chosen.as_ref().filter(|_| !app.agents_rolled);
        let from = crate::agents::from_which(&body, kept, app.panel_scroll, room);
        app.panel_scroll = from;
        let mut spots = Vec::new();
        for (row, line) in body.into_iter().skip(from).take(room) {
            spots.extend(row.map(|row| (lines.len(), crate::app::PanelSpot::Agent(row))));
            lines.push(line);
        }
        app.panel_spots.extend(row_spots(inner, spots));
        lines.push(Line::default());
        lines.extend(keys);
        frame.render_widget(Paragraph::new(lines).block(block), area);
        return;
    }
    if app.tab == Tab::Keys {
        lines.push(Line::default());
        let keys = panel_keys(app, width);
        let sheet = crate::commands::sheet(width + 2);
        // The tab names' row and the gap above the keys come off too.
        let room = usize::from(area.height).saturating_sub(lines.len() + keys.len() + 2);
        // Scrolled no further than its end: the wheel past it does not leave rows to scroll back first.
        app.keys_scroll = app.keys_scroll.min(sheet.len().saturating_sub(room));
        lines.extend(sheet.into_iter().skip(app.keys_scroll).take(room));
        lines.push(Line::default());
        lines.extend(keys);
        frame.render_widget(Paragraph::new(lines).block(block), area);
        return;
    }
    if app.tab == Tab::Runs {
        lines.push(Line::default());
        app.runs.refresh(&app.parts.home);
        let keys = panel_keys(app, width);
        let room = usize::from(area.height).saturating_sub(lines.len() + keys.len() + 3);
        let loops = app
            .crew
            .iter()
            .filter(|mate| mate.hidden && mate.looping.is_some())
            .count();
        let mut spots = Vec::new();
        for (plan, line) in
            app.runs
                .lines(&app.parts.home, width + 1, room, loops, chrono::Utc::now())
        {
            if let Some(plan) = plan {
                spots.push((lines.len(), crate::app::PanelSpot::Plan(plan)));
            }
            lines.push(line);
        }
        app.panel_spots.extend(row_spots(inner, spots));
        lines.push(Line::default());
        lines.extend(keys);
        frame.render_widget(Paragraph::new(lines).block(block), area);
        return;
    }
    if app.tab == Tab::Plugins {
        lines.push(Line::default());
        app.plugins_refresh();
        let keys = panel_keys(app, width);
        let room = usize::from(area.height).saturating_sub(lines.len() + keys.len() + 3);
        let mut spots = Vec::new();
        for (plugin, line) in app.plugin_shelf.lines(width + 1, room) {
            if let Some(plugin) = plugin {
                spots.push((lines.len(), crate::app::PanelSpot::Plugin(plugin)));
            }
            lines.push(line);
        }
        app.panel_spots.extend(row_spots(inner, spots));
        lines.push(Line::default());
        lines.extend(keys);
        frame.render_widget(Paragraph::new(lines).block(block), area);
        return;
    }
    if app.tab == Tab::Todos {
        lines.push(Line::default());
        let keys = panel_keys(app, width);
        let todos = &app.project_todos;
        if let Some(fault) = &todos.fault {
            for row in wrap(
                &tr!(todos_unreadable, name = todos.name(), fault = fault),
                width,
            ) {
                lines.push(Line::from(Span::styled(format!(" {row}"), theme::fault())));
            }
        } else if todos.open() + todos.done() == 0 {
            let text = match todos.path() {
                Some(_) => tr!(todos_nothing, name = todos.name()),
                None => tr!(todos_none, name = todos.name()),
            };
            for row in wrap(&text, width) {
                lines.push(Line::from(Span::styled(format!(" {row}"), theme::quiet())));
            }
        }
        let room = usize::from(area.height).saturating_sub(lines.len() + keys.len() + 3);
        if todos.fault.is_none() {
            let mut spots = Vec::new();
            for (pick, line) in crate::todos::Lines::lines(todos, width + 1, room) {
                if let Some(pick) = pick {
                    spots.push((lines.len(), crate::app::PanelSpot::Todo(pick)));
                }
                lines.push(line);
            }
            app.panel_spots.extend(row_spots(inner, spots));
        }
        lines.push(Line::default());
        lines.extend(keys);
        frame.render_widget(Paragraph::new(lines).block(block), area);
        return;
    }
    if app.tab == Tab::Gate {
        lines.push(Line::default());
        let guard = crate::watch::Guard::of(&app.parts);
        // The last row is the panel's hint.
        let keys = panel_keys(app, width);
        let room = usize::from(area.height).saturating_sub(lines.len() + keys.len() + 2);
        let body = crate::watch::Lines::lines(&app.watch, &guard, width + 2, PANEL_BODY_MOST);
        lines.extend(scrolled(body, &mut app.panel_scroll, room));
        lines.push(Line::default());
        lines.extend(keys);
        frame.render_widget(Paragraph::new(lines).block(block), area);
        return;
    }
    // The plan and its task list scroll below Glimm, above the hint (TUI9a).
    let header = lines.len();
    let mut body: Vec<Line> = Vec::new();
    if let Some(plan) = &app.plan {
        body.push(Line::default());
        // The plan takes at most half of what is left; the task list and the hint keep the rest.
        let most = usize::from(area.height).saturating_sub(header + 4) / 2;
        body.extend(crate::plan::head(plan, width + 2, most.max(2)));
    }
    if app.todos.is_empty() {
        // With a plan above, no hint for a list that may never come.
        if app.plan.is_none() {
            body.push(Line::default());
            for row in wrap(tr!(no_plan), width) {
                body.push(Line::from(Span::styled(format!(" {row}"), theme::quiet())));
            }
        }
    } else {
        let done = app
            .todos
            .iter()
            .filter(|item| item.status == TodoStatus::Done)
            .count();
        body.push(Line::default());
        body.push(Line::from(Span::styled(
            format!(" {}", tr!(done_of, done = done, all = app.todos.len())),
            theme::quiet(),
        )));
        if let Some(steps) = app.meter.stale_list(&app.todos) {
            for row in wrap(&tr!(list_stale, n = steps), width) {
                body.push(Line::from(Span::styled(format!(" {row}"), theme::quiet())));
            }
        }
        body.push(Line::default());
        body.extend(crate::plan::todo_lines(&app.todos, width + 1));
    }
    let keys = panel_keys(app, width);
    let room = usize::from(area.height).saturating_sub(header + keys.len() + 3);
    lines.extend(scrolled(body, &mut app.panel_scroll, room));
    lines.push(Line::default());
    lines.extend(keys);
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// How many rows of the Gate or Meter tab are laid out to scroll through: all of them, sliced once (TUI9a) — asked
/// for fewer, a tab that fills its rows in pairs would leave a scroll of one row nothing to move.
const PANEL_BODY_MOST: usize = 2_000;

/// The Agents tab whole, each line with the row it belongs to: this window's sessions with their subagents (T34, T69),
/// then the other windows' agents and what passed between them all (#142).
fn agent_lines(
    app: &App,
    chosen: Option<&crate::agents::Row>,
    width: usize,
) -> Vec<(Option<crate::agents::Row>, Line<'static>)> {
    let quiet = |text: &str| {
        wrap(text, width)
            .into_iter()
            .map(|row| {
                (
                    None,
                    Line::from(Span::styled(format!(" {row}"), theme::quiet())),
                )
            })
            .collect::<Vec<_>>()
    };
    let listed = app.agents_listed();
    let mut lines = crate::agents::listed_lines(&listed, chosen, width + 2);
    if listed.is_empty() {
        lines.extend(quiet(tr!(no_subagent)));
    }
    if app.crew.iter().any(|mate| mate.hidden) {
        lines.push((None, Line::default()));
        lines.extend(quiet(tr!(background_keys)));
    }
    if app.team.iter().all(|profile| profile.you) {
        lines.push((None, Line::default()));
        lines.extend(quiet(tr!(team_alone)));
        if app.team_log.is_empty() {
            return lines;
        }
    }
    let elsewhere = app.team.iter().filter(|profile| profile.window.is_some());
    lines.extend(elsewhere_lines(elsewhere, chosen, width));
    lines.push((None, Line::default()));
    lines.extend(
        talk_lines(&app.team_log, width)
            .into_iter()
            .map(|line| (None, line)),
    );
    lines
}

/// The agents of other Glut windows (#142), each by its facts and its own line: looked at and written to from here, what
/// they ask is answered in their own window.
fn elsewhere_lines<'a>(
    team: impl Iterator<Item = &'a glut::team::Profile>,
    chosen: Option<&crate::agents::Row>,
    width: usize,
) -> Vec<(Option<crate::agents::Row>, Line<'static>)> {
    use glut::team::State;
    let clean = |text: &str| crate::transcript::clean(text).replace('\n', " ");
    let mut lines = Vec::new();
    for profile in team {
        if lines.is_empty() {
            let heading = Span::styled(format!(" {}", tr!(team_elsewhere)), theme::strong());
            lines.push((None, Line::default()));
            lines.push((None, Line::from(heading)));
        }
        let row = crate::agents::Row::Window(profile.address.clone());
        let picked = chosen == Some(&row);
        let (dot, word) = match profile.state {
            State::Free => (theme::quiet(), tr!(team_free)),
            State::Busy => (theme::glow(), tr!(team_busy)),
            State::WaitsForOwner => (theme::fault(), tr!(team_waits)),
        };
        let mut head = vec![
            Span::styled(if picked { "▸" } else { " " }, theme::glow()),
            Span::styled("● ", dot),
            Span::styled(clean(&profile.address), theme::strong()),
        ];
        if let Some(role) = &profile.role {
            head.push(Span::raw(format!(" · {}", clean(role))));
        }
        let mut said = vec![Line::from(head)];
        let mut facts = vec![
            clean(&profile.model),
            clean(&profile.mode),
            clean(&profile.folder),
        ];
        facts.extend(
            profile
                .branch
                .as_ref()
                .map(|branch| format!("⎇ {}", clean(branch))),
        );
        facts.push(word.to_owned());
        let facts = wrap(&facts.join(" · "), width.saturating_sub(2));
        said.extend(
            facts
                .into_iter()
                .map(|row| Line::from(Span::styled(format!("   {row}"), theme::quiet()))),
        );
        if let Some(doing) = &profile.doing {
            let doing = tr!(team_doing, doing = clean(doing));
            let doing = wrap(&doing, width.saturating_sub(3));
            said.extend(doing.into_iter().map(|row| Line::from(format!("   {row}"))));
        }
        lines.extend(said.into_iter().map(|line| (Some(row.clone()), line)));
    }
    lines
}

/// What passed between the agents (#142), newest first: what just happened stands right under them, not past the scroll.
fn talk_lines(log: &[glut::team::Note], width: usize) -> Vec<Line<'static>> {
    use glut::team::NoteKind;
    let clean = |text: &str| crate::transcript::clean(text).replace('\n', " ");
    let mut lines = Vec::new();
    let heading = |text: &str| Line::from(Span::styled(format!(" {text}"), theme::strong()));
    let quiet_rows = |lines: &mut Vec<Line<'static>>, text: &str, indent: &str| {
        for row in wrap(text, width.saturating_sub(indent.len())) {
            lines.push(Line::from(Span::styled(
                format!(" {indent}{row}"),
                theme::quiet(),
            )));
        }
    };
    lines.push(heading(tr!(team_talk)));
    if log.is_empty() {
        quiet_rows(&mut lines, tr!(team_quiet), "");
    }
    for note in log.iter().rev() {
        let number = |request: u32| {
            if request == 0 {
                String::new()
            } else {
                format!("r{request}")
            }
        };
        let (word, style) = match note.kind {
            NoteKind::Message => (tr!(team_message).to_owned(), theme::quiet()),
            NoteKind::Request(n) => (tr!(team_request, n = number(n)), theme::glow()),
            NoteKind::Answer(n) => (tr!(team_answer, n = number(n)), theme::glow()),
            NoteKind::Unanswered(n) => (tr!(team_unanswered, n = number(n)), theme::fault()),
            NoteKind::Arrived => (tr!(team_arrived).to_owned(), theme::quiet()),
            NoteKind::Left => (tr!(team_left).to_owned(), theme::quiet()),
            NoteKind::Overlap => (tr!(team_overlap).to_owned(), theme::glow()),
        };
        let when = note
            .at
            .with_timezone(&chrono::Local)
            .format("%H:%M")
            .to_string();
        let mut head = vec![
            Span::styled(format!(" {when} "), theme::quiet()),
            Span::styled(clean(&note.from), theme::strong()),
        ];
        if !note.to.is_empty() {
            head.push(Span::raw(format!(" → {}", clean(&note.to))));
        }
        head.push(Span::styled(format!(" {}", word.trim_end()), style));
        lines.push(Line::from(head));
        if !note.text.is_empty() {
            let rows = wrap(&clean(&note.text), width.saturating_sub(3));
            for row in rows.into_iter().take(2) {
                lines.push(Line::from(Span::styled(
                    format!("   {row}"),
                    theme::quiet(),
                )));
            }
        }
    }
    lines
}

/// `room` rows of `body` from `scroll` on — scrolled no further than its end, so the keys past it leave nothing to
/// scroll back first.
fn scrolled(body: Vec<Line<'static>>, scroll: &mut usize, room: usize) -> Vec<Line<'static>> {
    *scroll = (*scroll).min(body.len().saturating_sub(room));
    body.into_iter().skip(*scroll).take(room).collect()
}

/// Where lines of a panel tab stand once drawn in `inner`, each a row a click finds; those below it are left out.
fn row_spots(
    inner: Rect,
    spots: impl IntoIterator<Item = (usize, crate::app::PanelSpot)>,
) -> Vec<(Rect, crate::app::PanelSpot)> {
    spots
        .into_iter()
        .filter_map(|(line, spot)| {
            let line = u16::try_from(line)
                .ok()
                .filter(|line| *line < inner.height)?;
            Some((Rect::new(inner.x, inner.y + line, inner.width, 1), spot))
        })
        .collect()
}

/// The most rows the tabs' names take: past them a narrow panel's own rows would go under.
const TAB_ROWS: usize = 3;

/// The panel's tabs in rows of `width` cells, each name whole: with room around each where the rows take it, else with
/// one cell between them; `None` is what stands between two. A tab takes the same cells shown or not, so nothing moves
/// under a click.
fn tab_rows(
    tabs: &[(crate::app::Tab, &str)],
    width: usize,
) -> Vec<Vec<(Option<crate::app::Tab>, String)>> {
    let laid = |airy: bool| {
        let mut rows = Vec::new();
        let (mut row, mut used) = (Vec::new(), 0);
        for (tab, name) in tabs {
            let name = if airy {
                format!(" {name} ")
            } else {
                (*name).to_owned()
            };
            let gap = usize::from(!airy && used > 0);
            if used > 0 && used + gap + name.width() > width {
                rows.push(std::mem::take(&mut row));
                used = 0;
            } else if gap > 0 {
                row.push((None, " ".to_owned()));
                used += gap;
            }
            used += name.width();
            row.push((Some(*tab), name));
        }
        rows.push(row);
        rows
    };
    let airy = laid(true);
    if airy.len() < TAB_ROWS {
        return airy;
    }
    let mut rows = laid(false);
    rows.truncate(TAB_ROWS);
    rows
}

/// The key that shows a tab at once, and hides it again.
fn tab_key(tab: crate::app::Tab) -> &'static str {
    use crate::app::Tab;
    match tab {
        Tab::Plan => "⌃B",
        Tab::Gate => "⌃G",
        Tab::Meter => "⌃N",
        Tab::Agents => "⌃X A",
        Tab::Todos => "⌃Y",
        Tab::Runs => "⌃X R",
        Tab::Plugins => "⌃X P",
        Tab::Keys => "⌃K",
    }
}

/// What follows ⌃X, as its card lists it: each tab by its letter, then what a letter does — its words are the
/// catalog's `chord_words`, in this order.
const CHORD_TABS: [(&str, usize); 8] = [
    ("L", 0),
    ("G", 1),
    ("M", 2),
    ("A", 3),
    ("D", 4),
    ("R", 5),
    ("P", 7),
    ("K", 6),
];
pub const CHORD_KEYS: [&str; 8] = ["2", "0", "{}", "B", "H", "E", "↑", "⇥"];

/// The card over the input once ⌃X was pressed: every key that may follow it, in columns.
fn draw_chord(frame: &mut Frame, app: &App, area: Rect) {
    if !app.chord_card || !app.chord_waits() {
        return;
    }
    let ChordCard {
        entries,
        keys,
        cell,
        columns,
        rows,
    } = ChordCard::in_width(area.width);
    let height = u16::try_from(rows + 2).unwrap_or(u16::MAX).min(area.height);
    let width = u16::try_from(cell * columns + 2).unwrap_or(area.width);
    let card = Rect::new(
        area.x,
        area.bottom().saturating_sub(height),
        width.min(area.width),
        height,
    );
    let lines: Vec<Line> = (0..rows)
        .map(|row| {
            let mut spans = Vec::new();
            for column in 0..columns {
                let Some((key, word)) = entries.get(column * rows + row) else {
                    continue;
                };
                let gap = 2 + keys - key.width();
                let pad = cell.saturating_sub(keys + word.width() + 3);
                spans.push(Span::styled(
                    format!(" {key}{}", " ".repeat(gap)),
                    theme::glow().add_modifier(Modifier::BOLD),
                ));
                spans.push(Span::raw(format!("{word}{}", " ".repeat(pad))));
            }
            Line::from(spans)
        })
        .collect();
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme::quiet())
        .title(Span::styled(" ⌃X ", theme::strong()))
        .title_bottom(Span::styled(
            format!(" {} ", tr!(chord_leaves)),
            theme::quiet(),
        ));
    frame.render_widget(Clear, card);
    frame.render_widget(Paragraph::new(lines).block(block), card);
}

/// ⌃X's card: each key with its word, in as many columns as there is room for.
struct ChordCard {
    entries: Vec<(&'static str, &'static str)>,
    /// The widest key, in cells.
    keys: usize,
    /// One column's width.
    cell: usize,
    columns: usize,
    rows: usize,
}

impl ChordCard {
    fn in_width(width: u16) -> Self {
        let texts = crate::texts::t();
        let tabs = CHORD_TABS
            .iter()
            .map(|(key, name)| (*key, texts.tab_words[*name]));
        let others = CHORD_KEYS
            .iter()
            .copied()
            .zip(texts.chord_words.iter().copied());
        let entries: Vec<(&str, &str)> = tabs.chain(others).collect();
        let keys = entries.iter().map(|(key, _)| key.width()).max();
        let words = entries.iter().map(|(_, word)| word.width()).max();
        let keys = keys.unwrap_or_default();
        let cell = keys + words.unwrap_or_default() + 5;
        let columns = (usize::from(width.saturating_sub(2)) / cell).clamp(1, 4);
        ChordCard {
            rows: entries.len().div_ceil(columns),
            entries,
            keys,
            cell,
            columns,
        }
    }
}

/// Whether ⌃X's card has room in the stream's `area`, every key of it: else the keys' row says them.
fn chord_card_fits(area: Rect) -> bool {
    let card = ChordCard::in_width(area.width);
    usize::from(area.width) >= card.cell + 2 && usize::from(area.height) >= card.rows + 2
}

/// The panel's last rows: how to hide it and where the other tabs' keys are; a list's own keys while it has them.
fn panel_keys(app: &App, width: usize) -> Vec<Line<'static>> {
    use crate::app::Tab;
    // With the panel's focus, ←→ go round the tabs (TUI9a).
    let tabs = if app.panel_focus {
        format!("{} · ", tr!(keys_tabs))
    } else {
        String::new()
    };
    let text = if app.tab == Tab::Agents && app.agents_list.is_some() {
        format!("{tabs}{}", tr!(keys_agents))
    } else if app.tab == Tab::Todos && app.project_todos.keys {
        format!("{tabs}{}", tr!(keys_todos))
    } else if app.tab == Tab::Runs && app.runs.running {
        tr!(
            runs_run_ask,
            name = app.runs.chosen_name().unwrap_or_default()
        )
    } else if app.tab == Tab::Runs && app.runs.deleting {
        tr!(
            runs_delete_ask,
            name = app.runs.chosen_name().unwrap_or_default()
        )
    } else if app.tab == Tab::Runs && app.runs.keys {
        format!("{tabs}{}", tr!(keys_runs))
    } else if app.tab == Tab::Plugins && app.plugin_shelf.editing.is_some() {
        tr!(
            keys_plugin_field,
            label = app.plugin_shelf.editing_label().unwrap_or_default()
        )
    } else if let Some(question) = app
        .plugin_shelf
        .question()
        .filter(|_| app.tab == Tab::Plugins)
    {
        question
    } else if app.tab == Tab::Plugins && app.plugin_shelf.keys {
        if app.plugin_shelf.opened.is_some() {
            format!("{tabs}{}", tr!(keys_plugin))
        } else {
            format!("{tabs}{}", tr!(keys_plugins))
        }
    } else if app.panel_focus {
        tr!(keys_focus).to_owned()
    } else {
        let hides = tr!(key_hides, key = tab_key(app.tab));
        format!("{hides} · {}", tr!(panel_more))
    };
    wrap(&crate::motion::spoken(&text), width)
        .into_iter()
        .map(|row| Line::from(Span::styled(format!(" {row}"), theme::quiet())))
        .collect()
}

/// The commands a typed `/` fits, in a small list just above the input, the chosen one marked; a lone `/` shows
/// them by topic (T38), the topic quiet beside the first of each (T85).
fn draw_suggestions(frame: &mut Frame, app: &App, area: Rect) {
    let suggestions = app.suggestions();
    if suggestions.is_empty() || area.height < 3 {
        return;
    }
    // `/` alone lists every command by topic: the topic stands quiet beside the first of each (T85).
    let grouped = app.input.text() == "/";
    let chosen = app.suggested.min(suggestions.len() - 1);
    // A few rows, never more than half the stream — a short one gives what it has inside the frame: the rest is ↑↓
    // away, or a letter typed. The row saying how many more goes first where there is no room for it.
    let fits = usize::from(area.height) - 2;
    let room = usize::from(area.height / 2)
        .clamp(1, SUGGESTION_ROWS)
        .min(fits);
    let more_row = usize::from(suggestions.len() > room && room >= 2);
    let shown = suggestions.len().min(room - more_row);
    let first = chosen.saturating_sub(shown.saturating_sub(1));
    let below = suggestions.len().saturating_sub(first + shown);
    let height = (shown + more_row) as u16 + 2;
    let width = area.width.min(SUGGESTION_WIDTH);
    let inner = usize::from(width.saturating_sub(2));
    let place = Rect {
        x: area.x,
        y: area.y + area.height - height,
        width,
        height,
    };
    let mut lines: Vec<Line> = suggestions
        .iter()
        .enumerate()
        .skip(first)
        .take(shown)
        .map(|(at, command)| {
            let style = if at == chosen {
                theme::glow()
            } else {
                Style::default()
            };
            let topic = if grouped && (at == 0 || suggestions[at - 1].topic != command.topic) {
                command.topic.label()
            } else {
                ""
            };
            let name = format!("/{:<10}", command.name);
            let used = 2 + name.width() + 1;
            let text_room =
                inner.saturating_sub(used + topic.width() + usize::from(!topic.is_empty()));
            let what = crate::transcript::cut(command.short(), text_room);
            let gap = inner.saturating_sub(used + what.width() + topic.width());
            Line::from(vec![
                Span::styled(if at == chosen { "▸ " } else { "  " }, theme::glow()),
                Span::styled(name, style),
                Span::styled(format!(" {what}"), theme::quiet()),
                Span::raw(" ".repeat(gap)),
                Span::styled(
                    topic.to_owned(),
                    theme::quiet().add_modifier(Modifier::ITALIC),
                ),
            ])
        })
        .collect();
    if more_row > 0 {
        let said = if below > 0 {
            tr!(commands_more, n = below)
        } else {
            String::new()
        };
        lines.push(Line::from(Span::styled(
            format!("  {said}"),
            theme::quiet(),
        )));
    }
    // Framed as the pickers are (/model): the glow, it waits for the owner's choice.
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme::glow())
        .title(Span::styled(
            format!(" {} ", tr!(commands_title)),
            theme::glow(),
        ));
    // Its rows clear across the stream: no cut-off tail of what stands behind peeks out beside the narrow list.
    frame.render_widget(
        Clear,
        Rect {
            x: area.x,
            width: area.width,
            ..place
        },
    );
    frame.render_widget(Paragraph::new(lines).block(block), place);
}

/// The names that fit the path being typed (T68), in a small list just above the input as the commands' is, the
/// chosen one marked, folders with their `/`.
fn draw_paths(frame: &mut Frame, app: &App, area: Rect) {
    let Some(listing) = &app.paths else {
        return;
    };
    if area.height < 3 || listing.entries.is_empty() {
        return;
    }
    let more = usize::from(listing.more > 0);
    let shown = (listing.entries.len() + more).min(usize::from(area.height) - 2);
    let height = shown as u16 + 2;
    let chosen = app.path_chosen.min(listing.entries.len() - 1);
    let rows = shown - more.min(shown.saturating_sub(1));
    let first = chosen.saturating_sub(rows.saturating_sub(1));
    let mut lines: Vec<Line> = listing
        .entries
        .iter()
        .enumerate()
        .skip(first)
        .take(rows)
        .map(|(at, entry)| {
            let marked = at == chosen;
            let name = if entry.dir {
                format!("{}/", entry.name)
            } else {
                entry.name.clone()
            };
            let style = match (marked, entry.dir) {
                (true, _) => theme::glow(),
                (false, true) => Style::default().add_modifier(Modifier::BOLD),
                (false, false) => Style::default(),
            };
            Line::from(vec![
                Span::styled(if marked { "▸ " } else { "  " }, theme::glow()),
                Span::styled(name, style),
            ])
        })
        .collect();
    if more == 1 && lines.len() < shown {
        lines.push(Line::from(Span::styled(
            format!("  {}", tr!(paths_more, n = listing.more)),
            theme::quiet(),
        )));
    }
    let title = match &listing.values {
        Some(command) => format!(" {command} "),
        None => {
            let folder = crate::transcript::clean(&crate::projects::shown_path(
                &listing.folder,
                &app.parts.home,
            ));
            format!(" {} ", tr!(paths_title, folder = folder))
        }
    };
    let needed = listing
        .entries
        .iter()
        .map(|entry| entry.name.width() + 6)
        .chain([title.width() + 2])
        .max()
        .unwrap_or(40);
    let width = area.width.min(needed as u16);
    let place = Rect {
        x: area.x,
        y: area.y + area.height - height,
        width,
        height,
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme::glow())
        .title(Span::styled(title, theme::glow()));
    frame.render_widget(Clear, place);
    frame.render_widget(Paragraph::new(lines).block(block), place);
}

/// The Keys sheet over the stream (T38), where the window has no room for the panel: only to read, framed quiet.
fn draw_keys_sheet(frame: &mut Frame, app: &mut App, area: Rect) {
    // Too small to show: closed rather than left taking keys unseen.
    if area.width < 20 || area.height < 4 {
        app.keys_sheet = None;
        return;
    }
    let width = area.width.min(80);
    let place = Rect { width, ..area };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme::quiet())
        .title(Span::styled(
            format!(" {} ", tr!(keys_title)),
            theme::quiet(),
        ));
    let inner = block.inner(place);
    let rows = usize::from(inner.height);
    app.overlay_rows = rows;
    let sheet = crate::commands::sheet(usize::from(inner.width).saturating_sub(1));
    let most = sheet.len().saturating_sub(rows);
    let scroll = app.keys_sheet.map_or(0, |scroll| scroll.min(most));
    app.keys_sheet = Some(scroll);
    let lines: Vec<Line> = sheet.into_iter().skip(scroll).take(rows).collect();
    frame.render_widget(Clear, place);
    frame.render_widget(Paragraph::new(lines).block(block), place);
}

/// The help box over the stream (`/help`), framed in yellow: its list or a command's page, its keys at the foot.
fn draw_help(frame: &mut Frame, app: &mut App, area: Rect) {
    // Too small to show: closed rather than left taking keys unseen.
    if area.width < 24 || area.height < 6 {
        app.help = None;
        return;
    }
    let width = area.width.saturating_sub(4).min(100);
    let place = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + 1,
        width,
        height: area.height.saturating_sub(2),
    };
    let yellow = Style::default().fg(ratatui::style::Color::Yellow);
    let Some(help) = &mut app.help else { return };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(yellow)
        .title(Span::styled(format!(" {} ", help.title()), yellow))
        .title_bottom(Span::styled(
            format!(" {} ", crate::motion::spoken(help.hint())),
            theme::quiet(),
        ));
    let inner = block.inner(place);
    let rows = usize::from(inner.height);
    let lines = help.lines(usize::from(inner.width).saturating_sub(1), rows);
    app.overlay_rows = rows;
    frame.render_widget(Clear, place);
    frame.render_widget(Paragraph::new(lines).block(block), place);
}

/// The most rows a picker takes, its frame and the row typed in with them; the rows of a list that is worth
/// explaining, and the most its explanation gets.
const PICKER_ROWS: u16 = 20;
const PICKER_FRAME: usize = 3;
const LEAST_LISTED: usize = 3;
const EXPLAINED_ROWS: usize = 6;

/// What stands beside an entry's name.
fn picker_detail(item: &crate::picker::Item) -> String {
    if item.dim {
        // Not allowed by the account (OpenRouter's settings), or of an API Glut does not speak yet (a gateway's).
        tr!(not_usable, detail = item.detail)
    } else {
        item.detail.clone()
    }
}

/// The cells before it: the mark, the box to tick, the name and the space after it.
fn picker_ahead(picker: &crate::picker::Picker, item: &crate::picker::Item) -> usize {
    let tick = if picker.marked.is_some() { 4 } else { 0 };
    2 + tick + item.label.width() + 2
}

fn picker_fits(picker: &crate::picker::Picker, item: &crate::picker::Item, width: usize) -> bool {
    picker_ahead(picker, item) + picker_detail(item).width() <= width
}

/// The rows under the list that explain the chosen entry, an empty one above them: as many as the longest takes of
/// those with no room beside their names, so that nothing moves as ↑↓ go on. None where all have, and under kept
/// sessions, whose words are only where the search found them.
fn picker_foot(picker: &crate::picker::Picker, width: usize) -> usize {
    if picker.finding.is_some() {
        return 0;
    }
    let cut = picker
        .all()
        .iter()
        .filter(|item| !picker_fits(picker, item, width));
    cut.map(|item| wrap(&picker_detail(item), width.saturating_sub(2)).len())
        .max()
        .map_or(0, |rows| rows.min(EXPLAINED_ROWS) + 1)
}

/// The picker over the stream: its title, what was typed, and the entries that match, the chosen one marked.
fn draw_picker(frame: &mut Frame, app: &App, area: Rect) {
    let Some(picker) = &app.picker else { return };
    let width = area.width.saturating_sub(4).min(100);
    let inside = usize::from(width.saturating_sub(2));
    let shown = picker.shown();
    let foot = picker_foot(picker, inside);
    // As tall as the whole list asks for, not as what was typed leaves of it: it stands still under the typing. One
    // that is still being read may grow.
    let rows = match &picker.finding {
        Some(_) => usize::from(PICKER_ROWS),
        None => picker.all().len().max(1) + foot + PICKER_FRAME,
    };
    let height = u16::try_from(rows)
        .unwrap_or(PICKER_ROWS)
        .min(PICKER_ROWS)
        .min(area.height.saturating_sub(4));
    // Two rows above the input: the stream's last line, often what led to the picker, stays readable.
    let place = Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + area.height.saturating_sub(height + 2),
        width,
        height,
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(theme::glow())
        .title(Span::styled(format!(" {} ", picker.title), theme::glow()));
    let block = match picker.sort {
        Some(sort) => {
            let free = if picker.free_only {
                format!(" · {}", tr!(free_only))
            } else {
                String::new()
            };
            block.title_bottom(Span::styled(
                format!(" {} ", tr!(sorted_by, sort = sort.label(), free = free)),
                theme::quiet(),
            ))
        }
        None => match &picker.finding {
            // `/resume`'s search (T55): whether the sessions are still read, and which ones it looks in.
            Some(finding) => {
                let hint = match (finding.reading() && !picker.query.is_empty(), finding.all) {
                    (true, _) => tr!(found_reading),
                    (false, true) => tr!(found_all),
                    (false, false) => tr!(found_folder),
                };
                block.title_bottom(Span::styled(format!(" {hint} "), theme::quiet()))
            }
            None => block,
        },
    };
    // What is explained gives way to the list where there is room for but a few of its rows.
    let rows = usize::from(height).saturating_sub(PICKER_FRAME);
    let least = LEAST_LISTED.min(picker.all().len());
    let foot = if rows >= foot + least { foot } else { 0 };
    let rows = rows - foot;
    let first = picker.selected.saturating_sub(rows.saturating_sub(1));
    let mut lines = vec![Line::from(vec![
        Span::styled("› ", theme::glow()),
        Span::raw(picker.query.clone()),
    ])];
    for (at, item) in shown.iter().enumerate().skip(first).take(rows) {
        let chosen = at == picker.selected;
        let mark = if chosen { "▸ " } else { "  " };
        // A list of several picks (`/arena`): a box as wide as two letters, its tick in the green of what passed —
        // the font's own ☐/☑ is drawn too small to read at a glance.
        let tick = picker.marked.is_some().then(|| {
            if picker.is_marked(&item.pick) {
                Span::styled(
                    "[✓] ",
                    Style::default()
                        .fg(theme::c().fine)
                        .add_modifier(Modifier::BOLD),
                )
            } else {
                Span::styled("[ ] ", theme::quiet())
            }
        });
        let style = match (chosen, item.dim) {
            (true, _) => theme::glow(),
            (false, true) => theme::quiet().add_modifier(Modifier::DIM),
            (false, false) => Style::default(),
        };
        let ahead = picker_ahead(picker, item);
        let detail = crate::transcript::cut(&picker_detail(item), inside.saturating_sub(ahead));
        let detail = format!("  {detail}");
        let mut spans = vec![Span::styled(mark, theme::glow())];
        spans.extend(tick);
        spans.push(Span::styled(item.label.clone(), style));
        if picker.finding.is_some() {
            spans.extend(marked(&detail, &picker.query));
        } else {
            spans.push(Span::styled(detail, theme::quiet()));
        }
        lines.push(Line::from(spans));
    }
    if shown.is_empty() {
        let says = if picker.all().is_empty() && picker.query.is_empty() {
            tr!(nothing_here)
        } else {
            tr!(nothing_matches)
        };
        lines.push(Line::from(Span::styled(
            format!("  {says}"),
            theme::quiet(),
        )));
    }
    // What had no room beside the chosen entry's name stands below, whole.
    if let Some(item) = shown.get(picker.selected).filter(|_| foot > 0) {
        lines.resize(rows + 1, Line::default());
        lines.push(Line::default());
        if !picker_fits(picker, item, inside) {
            let inside = inside.saturating_sub(2);
            let mut said = wrap(&picker_detail(item), inside);
            if said.len() >= foot {
                said.truncate(foot - 1);
                if let Some(last) = said.last_mut() {
                    *last = crate::transcript::cut(&format!("{last}…"), inside);
                }
            }
            let said = said.into_iter();
            lines.extend(
                said.map(|row| Line::from(Span::styled(format!("  {row}"), theme::quiet()))),
            );
        }
    }
    frame.render_widget(Clear, place);
    frame.render_widget(Paragraph::new(lines).block(block), place);
}

/// `text` quiet, the words of `query` in it marked (T55: where `/resume`'s search found them).
fn marked(text: &str, query: &str) -> Vec<Span<'static>> {
    let lowered: Vec<char> = text.chars().map(select::lower).collect();
    let words: Vec<Vec<char>> = query
        .split_whitespace()
        .map(|word| word.chars().map(select::lower).collect())
        .collect();
    let mut hit = vec![false; lowered.len()];
    for word in words.iter().filter(|word| !word.is_empty()) {
        for start in 0..lowered.len().saturating_sub(word.len() - 1) {
            if lowered[start..start + word.len()] == word[..] {
                hit[start..start + word.len()].fill(true);
            }
        }
    }
    let chars: Vec<char> = text.chars().collect();
    let mut spans = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let on = hit[at];
        let end = (at..chars.len())
            .find(|next| hit[*next] != on)
            .unwrap_or(chars.len());
        let part: String = chars[at..end].iter().collect();
        spans.push(Span::styled(
            part,
            if on { theme::glow() } else { theme::quiet() },
        ));
        at = end;
    }
    spans
}

/// An editor's name as the footer shows it (T65): short — VS Code names itself "Visual Studio Code", a JetBrains IDE
/// "IntelliJ IDEA" — lower-case like the rest of the footer.
fn footer_name(name: &str) -> String {
    let short = match name {
        name if name.starts_with("Visual Studio Code") => "vs code",
        "IntelliJ IDEA" => "idea",
        name => return name.to_lowercase(),
    };
    short.to_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_agents_tab_tells_of_other_windows_and_of_the_newest_talk_first() {
        use crate::agents::Row;
        use glut::team::{Note, NoteKind, Profile, State};
        let profile = |address: &str| Profile {
            address: address.into(),
            window: Some("w-ab".into()),
            you: false,
            role: None,
            model: "m".into(),
            mode: "build".into(),
            folder: "p".into(),
            branch: Some("main".into()),
            state: State::WaitsForOwner,
            doing: Some("docs\u{1b}[31m".into()),
        };
        let team = [profile("w-ab/1"), profile("w-ab/2")];
        let chosen = Row::Window("w-ab/2".into());
        let rows = super::elsewhere_lines(team.iter(), Some(&chosen), 60);
        let said: Vec<String> = rows.iter().map(|(_, line)| line.to_string()).collect();
        assert_eq!(rows.iter().filter(|(row, _)| row.is_none()).count(), 2);
        let marked = said.iter().position(|row| row.starts_with('▸')).unwrap();
        assert_eq!(rows[marked].0, Some(chosen), "{said:?}");
        assert!(said[marked].contains("w-ab/2") && said[marked + 1].contains("⎇ main"));
        assert!(said[marked + 1].contains("waits for you"), "{said:?}");
        assert!(!said.concat().contains('\u{1b}'), "{said:?}");
        assert!(super::elsewhere_lines([].iter(), None, 60).is_empty());
        let log = [
            Note::now("pane 1", "pane 2", NoteKind::Request(1), "count"),
            Note::now("pane 2", "pane 1", NoteKind::Answer(1), "seven"),
        ];
        let talk = super::talk_lines(&log, 60);
        let at = |what: &str| talk.iter().position(|line| line.to_string().contains(what));
        assert!(at("seven").unwrap() < at("count").unwrap());
    }

    use super::{footer_name, marked, panel_state, panel_width};
    use crate::meter::tokens;
    use crate::theme;
    use ratatui::text::Line;
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn an_editors_long_name_is_short_in_the_footer() {
        assert_eq!(footer_name("Visual Studio Code - Insiders"), "vs code");
        assert_eq!(footer_name("PyCharm"), "pycharm");
        assert_eq!(footer_name("Cursor"), "cursor");
    }

    #[test]
    fn a_found_word_is_marked_in_any_case_the_rest_quiet() {
        let parts: Vec<(String, bool)> = marked("the Sandbox and seatbelt", "sandbox SEAT")
            .into_iter()
            .map(|span| {
                (
                    span.content.into_owned(),
                    span.style == crate::theme::glow(),
                )
            })
            .collect();
        assert_eq!(
            parts,
            [
                ("the ".into(), false),
                ("Sandbox".into(), true),
                (" and ".into(), false),
                ("seat".into(), true),
                ("belt".into(), false),
            ]
        );
    }

    #[test]
    fn the_tab_names_stand_whole_in_as_many_rows_as_they_need() {
        use crate::app::Tab;
        let tabs = [
            (Tab::Plan, "Plan"),
            (Tab::Gate, "Gate"),
            (Tab::Meter, "Messung"),
            (Tab::Agents, "Agenten"),
            (Tab::Todos, "To-dos 3"),
            (Tab::Runs, "Läufe"),
            (Tab::Plugins, "Plugins"),
            (Tab::Keys, "Tasten"),
        ];
        let text = |width| -> Vec<String> {
            super::tab_rows(&tabs, width)
                .iter()
                .map(|row| row.iter().map(|(_, name)| name.as_str()).collect())
                .collect()
        };
        assert_eq!(text(80).len(), 1);
        assert_eq!(
            text(44),
            [
                " Plan  Gate  Messung  Agenten  To-dos 3 ",
                " Läufe  Plugins  Tasten ",
            ]
        );
        // The narrowest panel: closer together, still every name whole.
        assert_eq!(
            text(31),
            ["Plan Gate Messung Agenten", "To-dos 3 Läufe Plugins Tasten",]
        );
        for lang in glut::lang::Lang::ALL {
            let names = crate::texts::of(lang).tab_names;
            let named: Vec<(Tab, &str)> = tabs
                .iter()
                .zip(names.iter())
                .map(|((tab, _), name)| (*tab, *name))
                .collect();
            let rows = super::tab_rows(&named, 31);
            let shown = rows.iter().flatten().filter(|(tab, _)| tab.is_some());
            assert_eq!(shown.count(), 8, "{}", lang.code());
            for row in &rows {
                let cells: usize = row.iter().map(|(_, name)| name.width()).sum();
                assert!(cells <= 31, "{}: {rows:?}", lang.code());
            }
        }
    }

    #[test]
    fn a_long_ask_shows_its_head_what_is_left_out_and_its_tail() {
        let target: String = (1..=20)
            .map(|n| format!("line{n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let rows = glut_app::ask::rows(&target, 40, 6);
        assert_eq!(
            rows,
            [
                "line1",
                "line2",
                "line3",
                "… 15 more rows …",
                "line19",
                "line20"
            ]
        );
        assert_eq!(glut_app::ask::rows("ls -la", 40, 6), ["ls -la"]);
        // The card's reason: the gate's words without what the title says, and never the mode alone.
        assert_eq!(
            glut_app::ask::why("git clean deletes untracked files: asked even in auto mode")
                .as_deref(),
            Some("git clean deletes untracked files")
        );
        assert_eq!(
            glut_app::ask::why("rule Bash(make *)").as_deref(),
            Some("rule Bash(make *)")
        );
        assert_eq!(glut_app::ask::why("mode default"), None);
        assert_eq!(glut_app::ask::why("mode accept_edits"), None);
        assert_eq!(
            glut_app::ask::why("mode auto; Glut's own files are always asked").as_deref(),
            Some("mode auto; Glut's own files are always asked")
        );
        assert_eq!(glut_app::ask::why(" "), None);
        assert_eq!(
            glut_app::ask::why(
                "the command writes /tmp/a\nsecond model: only reads, outside the working folder"
            )
            .as_deref(),
            Some("the command writes /tmp/a second model: only reads, outside the working folder"),
            "one line: a path's line break draws no row of its own"
        );
        assert!(
            glut_app::ask::why(&"x".repeat(900))
                .unwrap()
                .chars()
                .count()
                <= 160
        );
        assert_eq!(panel_width(90), 32, "never narrower than its minimum");
        assert_eq!(panel_width(210), 70, "a third of the screen");
    }

    #[test]
    fn token_counts_read_short() {
        assert_eq!(tokens(840), "840");
        assert_eq!(tokens(12_345), "12.3k");
        assert_eq!(tokens(1_250_000), "1.2M");
    }

    #[test]
    fn the_side_panel_heads_with_a_line_of_the_sessions_state_and_no_glimm() {
        let mut app = app();
        let text = |line: Line| {
            line.spans
                .iter()
                .map(|span| span.content.to_string())
                .collect::<String>()
        };
        let resting = text(panel_state(&app));
        assert!(resting.ends_with(tr!(panel_resting)), "{resting}");
        // One line, so no figure of rows: the tabs keep the room Glimm took.
        app.last_turn = Some(false);
        let failed = panel_state(&app);
        assert_eq!(failed.spans[1].style, theme::fault());
        assert!(text(failed).ends_with(tr!(panel_failed)));
        app.last_turn = Some(true);
        assert!(text(panel_state(&app)).ends_with(tr!(panel_done)));
    }

    /// A session that talks to nothing, as the tests draw it.
    fn app() -> crate::app::App {
        let (parts, engine) = crate::session::for_tests();
        let (send, _receive) = tokio::sync::mpsc::unbounded_channel();
        crate::app::App::new(std::sync::Arc::new(parts), engine, send)
    }

    /// The input's mark and its text, their colours as [`draw`] paints them: the mark first, then the line's own.
    /// The colours of the input's mark, its text and the rule above it.
    fn input_colors(
        app: &mut crate::app::App,
    ) -> (
        Option<ratatui::style::Color>,
        Option<ratatui::style::Color>,
        Option<ratatui::style::Color>,
    ) {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
        terminal.draw(|frame| super::draw(frame, app)).unwrap();
        let buffer = terminal.backend().buffer();
        let (spot, ..) = app.input_spot.expect("the input was drawn");
        let color = |x: u16, y: u16| buffer[(x, y)].style().fg;
        (
            color(spot.x, spot.y),
            color(spot.x + 2, spot.y),
            color(spot.x, spot.y - 1),
        )
    }

    /// T75: while a turn works its live line stands right above the input, saying what it does; at rest it is gone.
    #[tokio::test]
    async fn a_working_turn_has_its_live_line_above_the_input() {
        let mut app = app();
        app.working_for_tests();
        app.live.take(&glut::Event::ToolCall {
            turn: 1,
            id: "c".into(),
            name: "bash".into(),
            arguments: r#"{"command": "cargo test"}"#.into(),
        });
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 24)).unwrap();
        terminal.draw(|frame| super::draw(frame, &mut app)).unwrap();
        let (spot, ..) = app.input_spot.expect("the input was drawn");
        let buffer = terminal.backend().buffer();
        let row = |y: u16| {
            (0..100)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        };
        // The rule above the input, and the live line above it.
        let live = row(spot.y - 2);
        assert!(
            live.contains("running: cargo test") && live.contains("⌃C stops"),
            "{live}"
        );
        assert!(
            super::live_line(&super::tests::app(), 100).is_none(),
            "at rest: no line"
        );
    }

    /// A key the terminal sent, as the app takes it.
    fn typed(app: &mut crate::app::App, text: &str) {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        for c in text.chars() {
            app.on_terminal(crossterm::event::Event::Key(KeyEvent::new(
                KeyCode::Char(c),
                KeyModifiers::NONE,
            )));
        }
    }

    /// T79: a side answer has rows of its own between the stream and the input — the stream gives them up, nothing
    /// is drawn over it — and folds to one row while a list stands over the stream.
    #[tokio::test]
    async fn a_side_answer_takes_rows_above_the_input_and_folds_under_a_list() {
        let mut app = app();
        let draw = |app: &mut crate::app::App| {
            let mut terminal =
                ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 30)).unwrap();
            terminal.draw(|frame| super::draw(frame, app)).unwrap();
        };
        draw(&mut app);
        let (input, ..) = app.input_spot.expect("the input was drawn");
        let fake = |_| crate::btw::Call::idle();
        let mut side = crate::btw::Side::new(
            Some("reviewer".into()),
            "what did you find?".into(),
            None,
            fake,
        );
        side.take(crate::btw::Came::Text("Two bugs.".into()));
        app.side = Some(side);
        draw(&mut app);
        let area = app.side.as_ref().unwrap().area;
        let (moved, ..) = app.input_spot.unwrap();
        assert_eq!(moved, input, "the input stays where it was");
        assert!(
            area.height >= 5 && area.height <= 10,
            "{area:?}: a third of 30 rows at most"
        );
        assert_eq!(
            area.y + area.height + 1,
            input.y,
            "right above the input's rule"
        );
        // A list over the stream: the window is one row, and takes no wheel.
        app.picker = Some(crate::picker::Picker::new("list", Vec::new(), None));
        draw(&mut app);
        assert_eq!(
            app.side.as_ref().unwrap().area,
            ratatui::layout::Rect::default()
        );
    }

    #[test]
    fn an_owners_command_is_coloured_in_its_rule_mark_and_line_and_a_bang_before_a_space_is_not() {
        let palette = crate::theme::c();
        // A command for Glut to see and one for the owner alone: both stand out in the theme's warning colour.
        for text in ["!ls -la", "!!git status"] {
            let mut app = app();
            typed(&mut app, text);
            let (mark, line, rule) = input_colors(&mut app);
            assert_eq!(mark, Some(palette.fault), "{text}: the mark");
            assert_eq!(line, Some(palette.fault), "{text}: the line");
            assert_eq!(rule, Some(palette.fault), "{text}: the rule above it");
        }
        // `! glut` with a space after the bang is no command: its mark is the one a message gets and its line keeps
        // the ordinary colour.
        let mut app = app();
        typed(&mut app, "! glut");
        let (mark, line, rule) = input_colors(&mut app);
        assert_ne!(rule, Some(palette.fault), "the rule stays quiet");
        assert_eq!(
            mark,
            Some(palette.glow),
            "the mark is a message's, not a command's"
        );
        assert_ne!(line, Some(palette.fault), "the line stays as it was");
    }
}
