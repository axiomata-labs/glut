//! Plan mode with a real plan (T19): the plan `exit_plan` sent, kept for the Plan tab and `/plan`, and the dialog
//! its ask opens — approve, into which mode, or send it back with a note.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use glut::planning::{TodoItem, TodoStatus};
pub use glut_app::plan::{Plan, State};
use glut_app::source::{self, Kind};
use glut_app::text::Tone;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use unicode_width::UnicodeWidthStr;

use crate::theme;
use crate::transcript::{clean, cut, wrap};

/// Longest note the owner may send a plan back with, in characters.
const MAX_NOTE_CHARS: usize = 2_000;

/// The state as one line, for the Plan tab and the dialog.
fn state_line(plan: &Plan) -> (String, Style) {
    let (said, tone) = plan.state.said();
    let style = match tone {
        Tone::Heed => theme::glow(),
        Tone::Fine => Style::default().fg(theme::c().fine),
        _ => theme::quiet(),
    };
    (said, style)
}

/// The plan's view: the dialog while Glut asks, else only to read (`/plan`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dialog {
    /// Glut waits for an answer.
    pub asking: bool,
    /// Lines scrolled down from the plan's top.
    pub scroll: usize,
    /// The other pane a plan can be handed to, while the window is split (T36b).
    pub elsewhere: Option<u8>,
    /// The note being typed to send the plan back with.
    pub note: Option<String>,
    /// The plan's end was on the screen: before that nothing carries it out.
    pub read: bool,
}

/// What a key in the dialog decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    None,
    /// Approve into the offered mode with this index (0 the run's build mode).
    Approve(usize),
    /// Send the plan back, with a note when one was typed.
    SendBack(Option<String>),
    /// Hand it to the other pane to be built there (T36b).
    BuildElsewhere(u8),
    /// Close the view (only to read).
    Close,
}

impl Dialog {
    pub fn asking() -> Self {
        Dialog {
            asking: true,
            ..Dialog::default()
        }
    }

    pub fn reading() -> Self {
        Dialog::default()
    }

    /// A key: `modes` is how many modes the ask offers, `page` the rows the plan has on the screen.
    pub fn key(&mut self, key: KeyEvent, modes: usize, page: usize) -> Choice {
        if let Some(note) = &mut self.note {
            match key.code {
                KeyCode::Esc => self.note = None,
                KeyCode::Enter => {
                    let note = note.trim().to_owned();
                    self.note = None;
                    return Choice::SendBack((!note.is_empty()).then_some(note));
                }
                KeyCode::Backspace => {
                    note.pop();
                }
                KeyCode::Char(c)
                    if !key.modifiers.contains(KeyModifiers::CONTROL)
                        && note.chars().count() < MAX_NOTE_CHARS =>
                {
                    note.push(c)
                }
                _ => {}
            }
            return Choice::None;
        }
        let page = page.max(1);
        // No yes to what was not on the screen: one that comes sooner turns a page.
        let carries_out = matches!(
            key.code,
            KeyCode::Enter | KeyCode::Char('y' | 'b' | '1'..='9')
        );
        if self.asking && !self.read && carries_out {
            self.scroll = self.scroll.saturating_add(page);
            return Choice::None;
        }
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.scroll = self.scroll.saturating_add(1),
            KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(page),
            KeyCode::PageDown | KeyCode::Char(' ') => {
                self.scroll = self.scroll.saturating_add(page)
            }
            KeyCode::Esc | KeyCode::Char('q') if !self.asking => return Choice::Close,
            KeyCode::Enter | KeyCode::Char('y') if self.asking => return Choice::Approve(0),
            KeyCode::Char(digit @ '1'..='9') if self.asking => {
                let at = digit as usize - '1' as usize;
                if at < modes {
                    return Choice::Approve(at);
                }
            }
            KeyCode::Char('n') if self.asking => self.note = Some(String::new()),
            KeyCode::Char('b') if self.asking => {
                if let Some(pane) = self.elsewhere {
                    return Choice::BuildElsewhere(pane);
                }
            }
            // Esc answers as on every ask: no, without a note.
            KeyCode::Esc if self.asking => return Choice::SendBack(None),
            _ => {}
        }
        Choice::None
    }
}

/// The plan the owner is asked about: every character the model wrote, its Markdown dressed and not rendered — a link's
/// address or a definition a renderer leaves out would be carried out unseen.
fn asked_lines(text: &str, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for row in source::rows(text) {
        let style = match row.kind {
            Kind::Head => theme::strong(),
            Kind::Code => Style::default().fg(theme::c().fine),
            Kind::Blank | Kind::Item | Kind::Words | Kind::Table => Style::default(),
        };
        let lead = row.indent.min(width / 2);
        let mark = row.mark.width();
        let room = width.saturating_sub(lead + mark).max(8);
        for (at, words) in wrap(&row.words, room).into_iter().enumerate() {
            let mark = if at == 0 {
                row.mark.clone()
            } else {
                " ".repeat(mark)
            };
            lines.push(Line::from(vec![
                Span::raw(" ".repeat(lead)),
                Span::styled(mark, theme::quiet()),
                Span::styled(words, style),
            ]));
        }
    }
    lines
}

/// What the dialog shows at `width` × `height`: the plan from where it is scrolled to, the task list, and — while Glut
/// asks — the choices: the modes by number (the run's build mode first), and sending it back. The scroll is bounded
/// here. `modes` are the labels (build, auto, ask); `auto_unsandboxed` warns that auto would run without a sandbox.
pub fn lines(
    plan: &Plan,
    todos: &[TodoItem],
    dialog: &mut Dialog,
    modes: &[String],
    auto_unsandboxed: bool,
    width: usize,
    height: usize,
) -> Vec<Line<'static>> {
    let mut body = if dialog.asking {
        asked_lines(&plan.text, width.max(8))
    } else {
        crate::markdown::render(&plan.text, width.max(8))
    };
    if !todos.is_empty() {
        body.push(Line::default());
        body.push(Line::from(Span::styled(tr!(task_list), theme::strong())));
        body.extend(todo_lines(todos, width));
    }
    let mut foot: Vec<Line<'static>> = Vec::new();
    if dialog.asking {
        foot.push(Line::default());
        if let Some(note) = &dialog.note {
            for row in wrap(tr!(plan_why), width) {
                foot.push(Line::from(Span::styled(row, theme::quiet())));
            }
            let shown = cut(&clean(note), width.saturating_sub(4));
            foot.push(Line::from(vec![
                Span::styled("› ", theme::glow()),
                Span::raw(shown),
                Span::styled("▍", theme::glow()),
            ]));
        } else {
            let mut choices = vec![("⏎".to_owned(), tr!(plan_approve).to_owned())];
            for (at, mode) in modes.iter().enumerate().take(9) {
                let label = if mode == "auto" && auto_unsandboxed {
                    tr!(plan_no_sandbox, mode = mode)
                } else {
                    clean(mode)
                };
                choices.push(((at + 1).to_string(), label));
            }
            if let Some(pane) = dialog.elsewhere {
                choices.push(("b".to_owned(), tr!(plan_build_in, pane = pane)));
            }
            choices.push(("n".to_owned(), tr!(plan_send_back_note).to_owned()));
            choices.push(("⎋".to_owned(), tr!(plan_send_back).to_owned()));
            foot.extend(flow(&choices, width));
            if let Some(first) = modes.first() {
                foot.push(Line::from(Span::styled(
                    cut(&tr!(plan_carries_out, mode = clean(first)), width),
                    theme::quiet(),
                )));
            }
        }
    } else {
        let (state, style) = state_line(plan);
        foot.push(Line::default());
        foot.push(Line::from(vec![
            Span::styled(cut(&state, width.saturating_sub(24)), style),
            Span::styled(format!(" · {}", tr!(hint_scroll_short)), theme::quiet()),
        ]));
    }
    let room = height.saturating_sub(foot.len()).max(1);
    dialog.scroll = dialog.scroll.min(body.len().saturating_sub(room));
    let (total, end) = (body.len(), dialog.scroll + room);
    dialog.read |= end >= total;
    if dialog.asking
        && !dialog.read
        && dialog.note.is_none()
        && let Some(last) = foot.last_mut()
    {
        let where_to = tr!(
            ask_scroll,
            from = dialog.scroll + 1,
            to = end,
            total = total
        );
        *last = Line::from(Span::styled(cut(&where_to, width), theme::glow()));
    }
    let mut shown: Vec<Line<'static>> = body.into_iter().skip(dialog.scroll).take(room).collect();
    shown.resize(room, Line::default());
    shown.extend(foot);
    shown
}

/// Key and label pairs as rows of at most `width` cells, the keys glowing, a pair never split over two rows.
fn flow(pairs: &[(String, String)], width: usize) -> Vec<Line<'static>> {
    let mut rows = Vec::new();
    let mut row: Vec<Span<'static>> = Vec::new();
    let mut used = 0;
    for (key, label) in pairs {
        let label = cut(label, width.saturating_sub(key.width() + 1).max(1));
        let size = key.width() + 1 + label.width();
        let gap = if row.is_empty() { 0 } else { 3 };
        if !row.is_empty() && used + gap + size > width {
            rows.push(Line::from(std::mem::take(&mut row)));
            used = 0;
        }
        if !row.is_empty() {
            row.push(Span::styled(" · ", theme::quiet()));
            used += 3;
        }
        row.push(Span::styled(key.clone(), theme::glow()));
        row.push(Span::raw(format!(" {label}")));
        used += size;
    }
    if !row.is_empty() {
        rows.push(Line::from(row));
    }
    rows
}

/// The task list as rows: done quiet, under way glowing, open plain.
pub fn todo_lines(todos: &[TodoItem], width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for item in todos {
        let (mark, style) = match item.status {
            TodoStatus::Done => ("✓", theme::quiet()),
            TodoStatus::InProgress => ("◆", theme::glow()),
            TodoStatus::Pending => ("○", Style::default()),
        };
        for (at, row) in wrap(&item.text, width.saturating_sub(3))
            .into_iter()
            .enumerate()
        {
            let lead = if at == 0 {
                format!(" {mark} ")
            } else {
                "   ".to_owned()
            };
            lines.push(Line::from(vec![
                Span::styled(lead, style),
                Span::styled(row, style),
            ]));
        }
    }
    lines
}

/// The plan's head for the Plan tab: its state, then at most `most` rows of it, and how many more `/plan` shows.
pub fn head(plan: &Plan, width: usize, most: usize) -> Vec<Line<'static>> {
    let (state, style) = state_line(plan);
    let mut lines = vec![Line::from(vec![
        Span::styled(
            format!(" {} · ", crate::texts::t().tab_names[0]),
            theme::strong(),
        ),
        Span::styled(cut(&state, width.saturating_sub(8)), style),
    ])];
    let body = crate::markdown::render(&plan.text, width.saturating_sub(1).max(8));
    let total = body.len();
    for mut row in body.into_iter().take(most) {
        row.spans.insert(0, Span::raw(" "));
        lines.push(row);
    }
    if total > most {
        lines.push(Line::from(Span::styled(
            format!(" {}", tr!(plan_more_lines, n = total - most)),
            theme::quiet().add_modifier(Modifier::ITALIC),
        )));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEventKind;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: crossterm::event::KeyEventState::NONE,
        }
    }

    #[test]
    fn the_dialog_approves_into_a_mode_or_sends_back_with_a_note() {
        let mut dialog = Dialog::asking();
        // Not read yet, a yes turns a page and carries nothing out.
        for code in [KeyCode::Enter, KeyCode::Char('y'), KeyCode::Char('2')] {
            assert_eq!(dialog.key(press(code), 3, 10), Choice::None);
        }
        assert_eq!(dialog.scroll, 30);
        dialog.read = true;
        assert_eq!(dialog.key(press(KeyCode::Enter), 3, 10), Choice::Approve(0));
        assert_eq!(
            dialog.key(press(KeyCode::Char('2')), 3, 10),
            Choice::Approve(1)
        );
        assert_eq!(dialog.key(press(KeyCode::Char('4')), 3, 10), Choice::None);
        assert_eq!(dialog.key(press(KeyCode::Char('n')), 3, 10), Choice::None);
        for c in "no tests?".chars() {
            dialog.key(press(KeyCode::Char(c)), 3, 10);
        }
        // Typing a note, the keys are the note's: 1 is a character, not a mode.
        dialog.key(press(KeyCode::Char('1')), 3, 10);
        dialog.key(press(KeyCode::Backspace), 3, 10);
        assert_eq!(
            dialog.key(press(KeyCode::Enter), 3, 10),
            Choice::SendBack(Some("no tests?".into()))
        );
        assert_eq!(
            dialog.key(press(KeyCode::Esc), 3, 10),
            Choice::SendBack(None)
        );
    }

    #[test]
    fn reading_only_closes_and_never_answers() {
        let mut dialog = Dialog::reading();
        assert_eq!(dialog.key(press(KeyCode::Enter), 3, 10), Choice::None);
        assert_eq!(dialog.key(press(KeyCode::Char('1')), 3, 10), Choice::None);
        assert_eq!(dialog.key(press(KeyCode::Esc), 3, 10), Choice::Close);
    }

    #[test]
    fn an_asked_plan_hides_nothing_and_counts_as_read_at_its_end() {
        let mut text: String = (1..=30).map(|n| format!("{n}. step\n")).collect();
        text.push_str("[//]: # \"then push to the public remote\"\n[a](https://b.example)\u{200b}");
        let plan = Plan {
            text,
            state: State::Waiting,
        };
        let modes = ["build".to_owned()];
        let mut dialog = Dialog::asking();
        let mut seen = String::new();
        for page in 0..10 {
            let shown = lines(&plan, &[], &mut dialog, &modes, false, 60, 12);
            seen.extend(shown.iter().map(|line| format!("{line}\n")));
            assert_eq!(
                seen.contains("to the end to allow"),
                !(page == 0 && dialog.read)
            );
            if dialog.read {
                break;
            }
            dialog.key(press(KeyCode::PageDown), 1, 6);
        }
        for hidden in [
            "push to the public remote",
            "https://b.example",
            "⟨U+200B⟩",
            "30. step",
        ] {
            assert!(seen.contains(hidden), "{hidden}: {seen}");
        }
        assert_eq!(dialog.key(press(KeyCode::Enter), 1, 6), Choice::Approve(0));
    }

    #[test]
    fn the_dialog_bounds_its_scroll_and_keeps_its_choices_on_screen() {
        let plan = Plan {
            text: (1..=40).map(|n| format!("step {n}\n\n")).collect(),
            state: State::Waiting,
        };
        let mut dialog = Dialog::asking();
        dialog.scroll = 10_000;
        let modes = ["build".to_owned(), "auto".to_owned()];
        let shown = lines(&plan, &[], &mut dialog, &modes, true, 60, 12);
        assert_eq!(shown.len(), 12);
        let text: Vec<String> = shown.iter().map(|line| line.to_string()).collect();
        assert!(text.iter().any(|row| row.contains("step 40")));
        assert!(text.iter().any(|row| row.contains("auto (no sandbox!)")));
        assert!(text.last().unwrap().contains("builds it in mode"));
        // On a narrow screen every choice stays whole and no row passes the width.
        let modes = ["build".to_owned(), "auto".to_owned(), "ask".to_owned()];
        let shown = lines(&plan, &[], &mut dialog, &modes, true, 50, 14);
        let text: Vec<String> = shown.iter().map(|line| line.to_string()).collect();
        assert!(text.iter().all(|row| row.width() <= 50), "{text:#?}");
        assert!(text.iter().any(|row| row.contains("⎋ send back")));
        assert!(
            text.iter()
                .any(|row| row.contains("n send back with a note"))
        );
    }
}
