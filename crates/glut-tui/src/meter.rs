//! The Meter tab (T16): the session's sums (`glut_app::meter`) drawn for the side panel.

use glut::model::Usage;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

pub use glut_app::meter::*;

use crate::theme;

/// How many turns the tab lists, the newest first.
const TURNS_LISTED: usize = 8;
/// How many tools the tab lists, the most called first.
const TOOLS_LISTED: usize = 10;

/// The Meter tab drawn from a meter's sums.
pub trait Lines {
    /// The Meter tab's lines, `width` columns wide, as many as `height` holds.
    fn lines(&self, window: &Window, width: usize, height: usize) -> Vec<Line<'static>>;
}

impl Lines for Meter {
    fn lines(&self, window: &Window, width: usize, height: usize) -> Vec<Line<'static>> {
        let fit = |text: String| crate::transcript::cut(&crate::transcript::clean(&text), width);
        let quiet = |text: String| Line::from(Span::styled(fit(text), theme::quiet()));
        let head = |text: &str| Line::from(Span::styled(fit(format!(" {text}")), theme::glow()));
        let mut lines = vec![head(tr!(meter_context))];
        match window.window {
            Some((size, source)) => {
                lines.push(bar(window.used, u64::from(size), window.compacts_at, width));
                lines.push(Line::from(Span::raw(fit(format!(
                    "  {}",
                    tr!(
                        meter_of,
                        used = tokens(window.used),
                        size = tokens(u64::from(size)),
                        share = window.used * 100 / u64::from(size.max(1))
                    )
                )))));
                lines.push(quiet(match window.compacts_at {
                    Some(at) => format!("  {}", tr!(meter_compacts_at, at = tokens(at))),
                    None => format!("  {}", tr!(meter_compacts_manual)),
                }));
                // Where the window came from, as the session named it — its own words read in the language now.
                let source = match source {
                    crate::session::WINDOW_SET_HERE => tr!(window_set_here),
                    crate::session::WINDOW_FROM_LIST => tr!(window_from_list),
                    other => other,
                };
                lines.push(quiet(format!("  {}", tr!(meter_window, source = source))));
            }
            None => {
                lines.push(Line::from(Span::raw(fit(format!(
                    "  {}",
                    tr!(meter_used, used = tokens(window.used))
                )))));
                lines.push(quiet(format!("  {}", tr!(meter_window_unknown))));
            }
        }

        let (all, cost) = (window.usage, window.cost);
        lines.push(Line::default());
        lines.push(head(tr!(meter_session)));
        lines.push(Line::from(Span::raw(fit(format!(
            "  {}",
            tr!(
                meter_in_out,
                input = tokens(all.input_tokens),
                cached = cached_share(&all),
                output = tokens(all.output_tokens)
            )
        )))));
        lines.push(quiet(match cost {
            Some(cost) => format!("  {}", tr!(meter_price, cost = glut::lang::usd(cost, 4))),
            None if window.plan.is_some() => {
                format!("  {}", window.plan.clone().unwrap_or_default())
            }
            None => format!("  {}", tr!(meter_no_price)),
        }));
        if let Some(effort) = &window.effort {
            lines.push(quiet(format!("  {}", tr!(meter_effort, effort = effort))));
        }
        if let Some(budget) = &window.budget {
            lines.push(quiet(format!("  {}", tr!(meter_budget, budget = budget))));
        }

        lines.push(Line::default());
        lines.push(head("Glut lean"));
        let (calls, before, after) = self.lean;
        lines.push(quiet(if calls == 0 {
            format!("  {}", tr!(meter_lean_none))
        } else {
            format!(
                "  {}",
                tr!(
                    meter_lean_session,
                    chars = count(before.saturating_sub(after)),
                    calls = calls,
                    share = before.saturating_sub(after) * 100 / before.max(1)
                )
            )
        }));
        if let Some((calls, saved)) = self.lean_all {
            lines.push(quiet(format!(
                "  {}",
                tr!(meter_lean_all, chars = count(saved), calls = calls)
            )));
        }

        lines.push(Line::default());
        lines.push(head(tr!(meter_turns)));
        if self.turns.is_empty() {
            lines.push(quiet(format!("  {}", tr!(meter_none_yet))));
        }
        for turn in self.turns.iter().rev().take(TURNS_LISTED) {
            let cost = turn
                .cost
                .map(|cost| format!(" · {}", glut::lang::usd(cost, 4)))
                .unwrap_or_default();
            lines.push(Line::from(vec![
                Span::styled(format!("  #{:<3}", turn.number), theme::glow()),
                Span::raw(crate::transcript::cut(
                    &tr!(
                        meter_turn_in_out,
                        input = tokens(turn.usage.input_tokens),
                        output = tokens(turn.usage.output_tokens),
                        cost = cost
                    ),
                    width.saturating_sub(6),
                )),
            ]));
            lines.push(quiet(format!(
                "       {}",
                tr!(
                    meter_turn_detail,
                    cached = cached_share(&turn.usage),
                    calls = turn.calls,
                    tools = turn.tools
                )
            )));
            // TUI10: how fast the model wrote, and how long the first piece took.
            let speed = match (turn.rate(), turn.first_token) {
                (Some(rate), Some(first)) => Some(format!(
                    "       {rate:.0} tok/s · {}",
                    tr!(
                        meter_first_token,
                        secs = glut::lang::decimal(first.as_secs_f64(), 1)
                    )
                )),
                (Some(rate), None) => Some(format!("       {rate:.0} tok/s")),
                (None, Some(first)) => Some(format!(
                    "       {}",
                    tr!(
                        meter_first_token,
                        secs = glut::lang::decimal(first.as_secs_f64(), 1)
                    )
                )),
                (None, None) => None,
            };
            if let Some(speed) = speed {
                lines.push(quiet(speed));
            }
        }

        lines.push(Line::default());
        lines.push(head(tr!(meter_tools)));
        if self.tools.is_empty() {
            lines.push(quiet(format!("  {}", tr!(meter_none_called))));
        }
        let mut tools: Vec<(&String, &ToolCount)> = self.tools.iter().collect();
        tools.sort_by(|a, b| b.1.calls.cmp(&a.1.calls).then(a.0.cmp(b.0)));
        for (name, tool) in tools.iter().take(TOOLS_LISTED) {
            let failed = if tool.failed > 0 {
                format!(" · {}", tr!(meter_failed, n = tool.failed))
            } else {
                String::new()
            };
            let style = if tool.failed > 0 {
                theme::fault()
            } else {
                Style::default()
            };
            lines.push(Line::from(Span::styled(
                fit(format!("  {:>4}× {name}{failed}", tool.calls)),
                style,
            )));
        }
        if tools.len() > TOOLS_LISTED {
            lines.push(quiet(format!(
                "  {}",
                tr!(more_listed, n = tools.len() - TOOLS_LISTED)
            )));
        }
        lines.truncate(height);
        lines
    }
}

/// The context as a bar: used filled, the compaction point a `│`, the rest empty.
fn bar(used: u64, window: u64, compacts_at: Option<u64>, width: usize) -> Line<'static> {
    let cells = width.saturating_sub(4).clamp(4, 40);
    let window = window.max(1);
    let to_cell =
        |tokens: u64| usize::try_from(tokens.min(window) * cells as u64 / window).unwrap_or(cells);
    let filled = to_cell(used);
    let mark = compacts_at.map(to_cell);
    let near = compacts_at.is_some_and(|at| used * 10 >= at * 9);
    let style = if near { theme::fault() } else { theme::glow() };
    let mut spans = vec![Span::raw("  ")];
    for cell in 0..cells {
        let (text, style) = if Some(cell) == mark {
            ("│", theme::strong())
        } else if cell < filled {
            ("█", style)
        } else {
            ("░", theme::quiet())
        };
        spans.push(Span::styled(text, style));
    }
    Line::from(spans)
}

/// The cached part of the input, with its share.
fn cached_share(usage: &Usage) -> String {
    if usage.cached_input_tokens == 0 {
        return "0".to_owned();
    }
    format!(
        "{} ({}%)",
        tokens(usage.cached_input_tokens),
        usage.cached_input_tokens * 100 / usage.input_tokens.max(1)
    )
}

/// A character count short.
fn count(chars: usize) -> String {
    tokens(chars as u64)
}

#[cfg(test)]
mod tests {
    use glut::Event;
    use glut::config::Prices;

    use super::*;

    fn started() -> Event {
        Event::Started {
            model: "m".into(),
            cwd: ".".into(),
            tools: Vec::new(),
            prices: None,
        }
    }

    fn usage(input: u64, cached: u64, output: u64) -> Event {
        Event::Usage {
            turn: 1,
            input_tokens: input,
            cached_input_tokens: cached,
            output_tokens: output,
        }
    }

    #[test]
    fn the_tab_fits_its_width_and_height_and_marks_the_compaction_point() {
        let mut meter = Meter::default();
        let prices = Prices {
            input_per_m: 1_000.0,
            output_per_m: 1_000.0,
            cached_input_per_m: None,
        };
        for _ in 0..20 {
            meter.take(&started(), Some(prices));
            meter.take(&usage(123_456_789, 0, 98_765_432), Some(prices));
            meter.take(
                &Event::tool_call(1, "c", "a_tool_with_a_very_long_name_indeed", "{}"),
                None,
            );
        }
        let window = Window {
            used: 150_000,
            window: Some((200_000, crate::session::WINDOW_FROM_LIST)),
            compacts_at: Some(160_000),
            effort: Some("high".into()),
            budget: None,
            usage: Usage::default(),
            cost: Some(12_345.678),
            plan: None,
        };
        let lines = meter.lines(&window, 30, 25);
        assert!(lines.len() <= 25);
        for line in &lines {
            assert!(line.width() <= 30, "{line:?}");
        }
        let text: Vec<String> = lines.iter().map(crate::select::text_of).collect();
        assert!(text[1].contains('│'), "{:?}", text[1]);
        assert!(
            text.iter()
                .any(|line| line.contains("compacts itself at 160.0k"))
        );
        assert!(
            text.iter().any(|line| line.contains("#20")),
            "the newest turn first"
        );
    }
}
