//! The To-dos tab (T41): the project's `TODO.md` ([`glut_app::todos`]) drawn for the side panel.

pub use glut_app::todos::*;
use ratatui::text::{Line, Span};

use crate::theme;
use crate::transcript::wrap;

/// The tab drawn from the list.
pub trait Lines {
    /// The tab's rows in `width` columns, at most `room` of them: the chosen one in view, marked while the list has the
    /// keys. Each line comes with the pick it shows (what ↑↓ would choose), `None` for a heading, a text or the scroll
    /// note — for a click to find (T71).
    fn lines(&self, width: usize, room: usize) -> Vec<(Option<usize>, Line<'static>)>;
}

impl Lines for Todos {
    fn lines(&self, width: usize, room: usize) -> Vec<(Option<usize>, Line<'static>)> {
        let mut blocks: Vec<(bool, Option<usize>, Vec<Line<'static>>)> = Vec::new();
        let mut pick = 0;
        for row in self.rows() {
            let picked = matches!(row, Row::Item(_) | Row::Done { .. });
            let chosen = picked && self.keys && pick == self.chosen;
            let owner = picked.then_some(pick);
            if picked {
                pick += 1;
            }
            blocks.push((chosen, owner, row_lines(self, &row, chosen, width)));
        }
        let total: usize = blocks.iter().map(|(_, _, lines)| lines.len()).sum();
        let mut skip = 0;
        // A list longer than the room says so on its last row.
        let room = if total > room {
            room.saturating_sub(1)
        } else {
            room
        };
        if total > room {
            // The chosen row's last line ends the view when it would fall below it.
            let mut end = 0;
            for (chosen, _, lines) in &blocks {
                end += lines.len();
                if *chosen {
                    break;
                }
            }
            skip = end.saturating_sub(room).min(total - room);
            if !self.keys {
                skip = 0;
            }
        }
        let mut shown: Vec<(Option<usize>, Line<'static>)> = blocks
            .into_iter()
            .flat_map(|(_, owner, lines)| lines.into_iter().map(move |line| (owner, line)))
            .skip(skip)
            .take(room)
            .collect();
        if total > room {
            let below = total - skip - shown.len();
            let text = match (skip, below) {
                (0, _) => format!(" {}", tr!(rows_below, below = below)),
                (_, 0) => format!(" {}", tr!(rows_above, above = skip)),
                _ => format!(" {}", tr!(rows_around, above = skip, below = below)),
            };
            shown.push((None, Line::from(Span::styled(text, theme::quiet()))));
        }
        shown
    }
}

/// What the tab shows of one row.
fn row_lines(todos: &Todos, row: &Row, chosen: bool, width: usize) -> Vec<Line<'static>> {
    let lead = if chosen { "›" } else { " " };
    let styled = |text: String, style| {
        wrap(&text, width.saturating_sub(1))
            .into_iter()
            .map(|row| Line::from(Span::styled(format!(" {row}"), style)))
            .collect()
    };
    match row {
        Row::Heading(text) => styled(text.clone(), theme::strong()),
        Row::Text(text) => styled(text.clone(), theme::quiet()),
        Row::Done { count, unfolded } => {
            let action = if *unfolded {
                tr!(todos_fold)
            } else {
                tr!(todos_show)
            };
            let style = if chosen {
                theme::glow()
            } else {
                theme::quiet()
            };
            vec![Line::from(Span::styled(
                format!(
                    "{lead}✓ {}",
                    tr!(todos_done, count = count, action = action)
                ),
                style,
            ))]
        }
        Row::Item(line) => {
            let Some(Kind::Item { indent, done, text }) = todos.line(*line) else {
                return Vec::new();
            };
            let steps = (indent / STEP_COLUMNS).min(MAX_STEPS);
            let pad = " ".repeat(steps * STEP_COLUMNS);
            let (mark, style) = match (done, chosen) {
                (_, true) => (if *done { "✓" } else { "○" }, theme::glow()),
                (true, false) => ("✓", theme::quiet()),
                (false, false) => ("○", ratatui::style::Style::default()),
            };
            let room = width.saturating_sub(pad.len() + 3).max(4);
            wrap(text, room)
                .into_iter()
                .enumerate()
                .map(|(at, row)| {
                    let head = if at == 0 {
                        format!("{lead}{pad}{mark} ")
                    } else {
                        format!(" {pad}  ")
                    };
                    Line::from(vec![Span::styled(head, style), Span::styled(row, style)])
                })
                .collect()
        }
    }
}
