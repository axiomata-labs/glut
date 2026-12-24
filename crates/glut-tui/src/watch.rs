//! The Gate tab (T15, "Wache"): the gate's judgements ([`glut_app::watch`]) drawn for the side panel.

pub use glut_app::watch::*;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr as _;

use crate::theme;

/// How many "always" answers and hosts the tab lists before it says how many more there are.
const LISTED: usize = 8;

fn mark(verdict: Verdict) -> (&'static str, Style) {
    match verdict {
        Verdict::Allowed => ("✓", theme::quiet()),
        Verdict::AskedAllowed => ("?✓", theme::glow()),
        Verdict::AskedRefused => ("?✗", theme::fault()),
        Verdict::Refused => ("✗", theme::fault()),
    }
}

/// The tab drawn from the judgements.
pub trait Lines {
    /// The Gate tab's lines, `width` columns wide, as many as `height` holds: how the session is guarded, the turn's
    /// refusals, the "always" answers, the hosts, then the judgements newest first.
    fn lines(&self, guard: &Guard, width: usize, height: usize) -> Vec<Line<'static>>;
}

impl Lines for Watch {
    fn lines(&self, guard: &Guard, width: usize, height: usize) -> Vec<Line<'static>> {
        // What a model or a command named reaches the screen cleaned of control characters, and cut to its room.
        let fit = |text: String, room: usize| {
            crate::transcript::cut(&crate::transcript::clean(&text).replace('\n', " ⏎ "), room)
        };
        let more = |left: usize| {
            Line::from(Span::styled(
                fit(format!("  {}", tr!(more_listed, n = left)), width),
                theme::quiet(),
            ))
        };
        let mut lines = Vec::new();
        let sandbox = match guard.sandbox {
            Some(true) => (tr!(gate_sandbox_on), theme::quiet()),
            Some(false) => (tr!(gate_sandbox_none), theme::fault()),
            None => (tr!(gate_sandbox_off), theme::fault()),
        };
        let mode = fit(format!(" {} · ", tr!(gate_mode, mode = guard.mode)), width);
        let left = width.saturating_sub(mode.width());
        lines.push(Line::from(vec![
            Span::styled(mode, theme::quiet()),
            Span::styled(fit(sandbox.0.to_owned(), left), sandbox.1),
        ]));
        let (allow, ask, deny) = guard.rules;
        lines.push(Line::from(Span::styled(
            fit(
                format!(
                    " {}",
                    tr!(gate_rules, allow = allow, ask = ask, deny = deny)
                ),
                width,
            ),
            theme::quiet(),
        )));
        // Near a limit the count glows: the next refusals end the turn.
        let limits = guard.limits;
        let style = if self.refused == 0 {
            theme::quiet()
        } else if guard.is_near(self) {
            theme::fault()
        } else {
            Style::default()
        };
        lines.push(Line::from(Span::styled(
            fit(
                format!(
                    " {}",
                    tr!(
                        gate_refused,
                        refused = self.refused,
                        total = limits.total,
                        same = self.most_repeated(),
                        repeat = limits.repeat
                    )
                ),
                width,
            ),
            style,
        )));
        if !guard.granted.is_empty() {
            lines.push(Line::default());
            lines.push(Line::from(Span::styled(
                fit(format!(" {}", tr!(gate_from_now)), width),
                theme::glow(),
            )));
            for rules in guard.granted.iter().take(LISTED) {
                let label = rules.join(", ");
                lines.push(Line::from(Span::raw(fit(format!("  ✓ {label}"), width))));
            }
            if guard.granted.len() > LISTED {
                lines.push(more(guard.granted.len() - LISTED));
            }
        }
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            fit(format!(" {}", tr!(gate_network)), width),
            theme::glow(),
        )));
        if self.hosts.is_empty() {
            lines.push(Line::from(Span::styled(
                fit(format!("  {}", tr!(gate_no_hosts)), width),
                theme::quiet(),
            )));
        }
        for (name, host) in self.hosts.iter().take(LISTED) {
            let (mark, style) = if host.refused > 0 && host.reached == 0 {
                ("✗", theme::fault())
            } else {
                ("✓", Style::default())
            };
            let mut count = format!("{}×", host.reached);
            if host.refused > 0 {
                count = tr!(
                    gate_host_refused,
                    reached = host.reached,
                    refused = host.refused
                );
            }
            lines.push(Line::from(vec![
                Span::styled(format!("  {mark} "), style),
                Span::styled(fit(name.clone(), width.saturating_sub(4)), style),
            ]));
            lines.push(Line::from(Span::styled(
                fit(format!("    {count}"), width),
                theme::quiet(),
            )));
        }
        if self.hosts.len() > LISTED {
            lines.push(more(self.hosts.len() - LISTED));
        }
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            fit(format!(" {}", tr!(gate_judgements)), width),
            theme::glow(),
        )));
        if self.seen.is_empty() {
            lines.push(Line::from(Span::styled(
                fit(format!("  {}", tr!(gate_no_judgements)), width),
                theme::quiet(),
            )));
        }
        let room = height.saturating_sub(lines.len());
        for seen in self.seen.iter().rev().take(room / 2) {
            let (mark, style) = mark(seen.verdict);
            let nested = if seen.depth > 0 { "↳ " } else { "" };
            lines.push(Line::from(vec![
                Span::styled(format!("  {mark:<2} "), style),
                Span::raw(fit(
                    format!("{nested}{} {}", seen.tool, seen.target),
                    width.saturating_sub(5),
                )),
            ]));
            lines.push(Line::from(Span::styled(
                fit(format!("     {}", shown_reason(&seen.reason)), width),
                theme::quiet(),
            )));
        }
        // The judgements fill what the rest leaves; on a short panel the rest is cut too, never pushed off.
        lines.truncate(height);
        lines
    }
}

#[cfg(test)]
mod tests {
    use glut::Event;
    use glut::config::RefusalLimits;

    use super::*;

    fn judged(tool: &str, target: &str, allowed: bool, reason: &str) -> Event {
        Event::Permission {
            turn: 1,
            id: "c".into(),
            tool: tool.into(),
            target: target.into(),
            allowed,
            reason: reason.into(),
        }
    }

    #[test]
    fn the_watch_keeps_only_the_newest_and_its_lines_fit_the_width() {
        let mut watch = Watch::default();
        for at in 0..205 {
            watch.take(&judged(
                "bash",
                &format!("echo {at} {}", "x".repeat(80)),
                true,
                "mode auto",
            ));
        }
        assert_eq!(watch.seen.len(), 200);
        assert!(watch.seen[0].target.starts_with("echo 5 "));
        let guard = Guard {
            mode: "build".into(),
            sandbox: Some(true),
            limits: RefusalLimits::DEFAULT,
            granted: vec![vec!["git status *".into()]],
            rules: (2, 0, 1),
        };
        let lines = watch.lines(&guard, 30, 20);
        assert!(lines.len() <= 20, "{}", lines.len());
        for line in &lines {
            assert!(line.width() <= 30, "{line:?}");
        }
        let text: Vec<String> = lines.iter().map(crate::select::text_of).collect();
        assert!(
            text.iter().any(|line| line.contains("git status *")),
            "{text:?}"
        );
        assert!(
            text.iter()
                .any(|line| line.contains(&format!("echo {}", 204))),
            "the newest first"
        );
    }
}
