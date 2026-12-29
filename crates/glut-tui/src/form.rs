//! A server's question on the screen (T67, MCP `elicitation/create`): a form of fields or a page to open, as a card
//! where the gate's questions stand. Only the owner's keys answer it, under the rules of the gate's card — nothing in
//! its first moment, no held key, ⏎ sends once every required field holds a value that fits.

use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use glut::mcp::elicit::{Asked, Field, Form, Input, Kind, MAX_VALUE_CHARS, Problem, Reply, What};
use glut_app::text::cell_width;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use tokio::sync::oneshot;
use unicode_width::UnicodeWidthStr as _;

use crate::theme;
use crate::transcript::{clean, cut, wrap};

/// The most rows a page's message takes, its line breaks as spaces: the host and the address come first.
const PAGE_MESSAGE_ROWS: usize = 3;
/// The most rows a form's message takes above its fields.
const FORM_MESSAGE_ROWS: usize = 6;

/// A server's question on the screen.
pub struct OpenForm {
    pub asked: Asked,
    reply: oneshot::Sender<Reply>,
    /// When the card came up: keys before the gate's settling time has passed do nothing.
    pub opened: Instant,
    /// What each field holds, in the form's order (none for a page).
    inputs: Vec<Input>,
    /// The option under the cursor of each field; only a choice's counts.
    cursors: Vec<usize>,
    /// The field the keys go to.
    focus: usize,
    /// Why ⏎ did not send: the field and what is wrong with it.
    problem: Option<(usize, Problem)>,
    /// The fields the card has shown so far: ⏎ sends only once every one was on the screen, its default with it.
    seen: Vec<bool>,
    /// How many rows of each field's text the card has shown without a gap, drawn this wide.
    read: Vec<usize>,
    width: usize,
    /// The first row in sight of a text longer than the card; none: its end is, where one types.
    top: Option<usize>,
    /// ⏎ found a field not yet shown, which now has the keys.
    unseen: bool,
    /// The owner began with ⇥, ↑↓ or ⏎: until then nothing typed goes into a field — what was typed for the input as
    /// the card came up must not land in it.
    armed: bool,
}

/// The card's lines as drawn at a width.
pub struct Drawn {
    pub lines: Vec<Line<'static>>,
    /// The rows that must stay in sight: the field with the keys, what is said under it — or a page's host.
    pub keep: std::ops::Range<usize>,
    /// The rows of each field.
    pub fields: Vec<std::ops::Range<usize>>,
}

/// What a key did to the card.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// It says nothing to the card: the card's time starts anew.
    Nothing,
    /// The owner fills the form in: into it, on to another field, or a field changed.
    Filled,
    /// The owner answered.
    Answered(Reply),
    /// `o` on a page: open it, then the server hears an accept.
    Open,
}

/// `text` where it no longer fits into `cells`.
fn split_at(text: &str, cells: usize) -> (&str, &str) {
    let mut used = 0;
    let over = text.char_indices().find(|(_, c)| {
        used += cell_width(*c);
        used > cells
    });
    text.split_at(over.map_or(text.len(), |(at, _)| at))
}

/// What of a field's `text` did not fit into the `first` cells beside its name, row by row and as it was typed: what is
/// sent is what the owner saw. The rows from `hidden` on tell that more stands under them.
fn rest_of(text: &str, first: usize, width: usize, hidden: usize) -> Vec<Line<'static>> {
    let mut left = split_at(text, first).1;
    let mut rows = Vec::new();
    while !left.is_empty() {
        // One cell for the cursor behind the last.
        let (row, more) = split_at(left, width.saturating_sub(5).max(4));
        let before = match rows.len() + 1 >= hidden && !more.is_empty() {
            true => Span::styled("  ↓ ", theme::glow()),
            false => Span::raw("    "),
        };
        rows.push(Line::from(vec![before, Span::raw(row.to_owned())]));
        left = more;
    }
    rows
}

impl Drawn {
    /// The rows a card of `most` shows: what must stay in sight is among them.
    pub fn window(&self, most: usize) -> std::ops::Range<usize> {
        let first = (self.keep.end.saturating_sub(most))
            .min(self.keep.start)
            .min(self.lines.len().saturating_sub(most));
        first..first + most
    }
}

impl OpenForm {
    pub fn new(asked: Asked, reply: oneshot::Sender<Reply>) -> Self {
        let (inputs, cursors) = match &asked.what {
            What::Form(form) => (
                form.fields.iter().map(Field::start).collect(),
                form.fields
                    .iter()
                    .map(|field| match (&field.kind, field.start()) {
                        (Kind::Choice { .. }, Input::Choice(Some(at))) => at,
                        _ => 0,
                    })
                    .collect(),
            ),
            What::Page { .. } | What::Secret { .. } => (Vec::new(), Vec::new()),
        };
        OpenForm {
            asked,
            reply,
            opened: Instant::now(),
            inputs,
            cursors,
            focus: 0,
            problem: None,
            seen: Vec::new(),
            read: Vec::new(),
            width: 0,
            top: Some(0),
            unseen: false,
            armed: false,
        }
    }

    /// Whether the owner began to fill in the form.
    pub fn armed(&self) -> bool {
        self.armed || self.is_page()
    }

    /// The rows `window` of `drawn` were on the screen, `width` wide. A text longer than the card counts as seen once
    /// each of its rows was there, from the first on.
    pub fn was_drawn(&mut self, drawn: &Drawn, window: &std::ops::Range<usize>, width: usize) {
        if self.width != width {
            // Its rows break elsewhere now.
            (self.width, self.read) = (width, Vec::new());
        }
        self.read.resize(drawn.fields.len(), 0);
        let mut whole = Vec::new();
        for (at, rows) in drawn.fields.iter().enumerate() {
            let from = window.start.max(rows.start) - rows.start;
            let to = window.end.min(rows.end).saturating_sub(rows.start);
            let read = &mut self.read[at];
            *read = (*read).min(rows.len());
            if from <= *read {
                *read = (*read).max(to);
            }
            if *read >= rows.len() {
                whole.push(at);
            }
        }
        self.shown(whole);
    }

    /// The keys go to the field `at`, whose text stands there from where it was read to.
    fn goes_to(&mut self, at: usize) {
        self.focus = at;
        let seen = self.seen.get(at).copied().unwrap_or(false);
        self.top = (!seen).then(|| self.read.get(at).copied().unwrap_or(0));
    }

    /// The fields at `fields` were on the screen.
    pub fn shown(&mut self, fields: impl IntoIterator<Item = usize>) {
        let count = self.inputs.len();
        self.seen.resize(count, false);
        for at in fields {
            if let Some(seen) = self.seen.get_mut(at) {
                *seen = true;
            }
        }
    }

    /// A paste into the field with the keys, its line breaks as spaces — once the owner began.
    pub fn paste(&mut self, text: &str) {
        if !self.armed {
            return;
        }
        // More than one types: it is looked at like what stood there, from the row it goes on in.
        if let (Some(seen), Some(read)) =
            (self.seen.get_mut(self.focus), self.read.get_mut(self.focus))
        {
            (*seen, *read) = (false, read.saturating_sub(1));
        }
        for c in text.chars() {
            self.type_char(if c == '\n' || c == '\r' || c == '\t' {
                ' '
            } else {
                c
            });
        }
    }

    /// Sends the owner's answer to the server.
    pub fn answer(self, reply: Reply) {
        let _ = self.reply.send(reply);
    }

    /// Whether the answer is no longer awaited: the call that asked ended.
    pub fn abandoned(&self) -> bool {
        self.reply.is_closed()
    }

    /// Whether the keys are on Send, under the fields.
    pub fn on_send(&self) -> bool {
        self.armed && self.focus == self.inputs.len()
    }

    /// Whether this is a page to open rather than a form.
    pub fn is_page(&self) -> bool {
        matches!(self.asked.what, What::Page { .. })
    }

    fn form(&self) -> Option<&Form> {
        match &self.asked.what {
            What::Form(form) => Some(form),
            _ => None,
        }
    }

    /// Whether `key` answers the card or opens its page, which counts only once the card has stood a moment without a
    /// key that says nothing to it; what fills the form in counts from the moment the owner began with it.
    pub fn answers(&self, key: KeyEvent) -> bool {
        !self.armed
            || matches!(key.code, KeyCode::Enter | KeyCode::Esc)
            || key.modifiers.contains(KeyModifiers::CONTROL)
    }

    /// One key of the owner's, once the card has settled. An answer comes only from a plain key pressed once — ⌃D
    /// the one chord, for a decline; a held key may type into a field but never sends, cancels or declines.
    pub fn key(&mut self, key: KeyEvent) -> Step {
        let held = key.kind == KeyEventKind::Repeat;
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        // ⌥ types what it makes (`@` on a German Mac keyboard); it answers nothing.
        if key.modifiers.contains(KeyModifiers::ALT) && !control {
            if let KeyCode::Char(c) = key.code
                && self.armed
            {
                return self.typed(|form| form.type_char(c));
            }
            return Step::Nothing;
        }
        if control {
            return match key.code {
                KeyCode::Char('d') if !held => Step::Answered(Reply::Decline),
                _ => Step::Nothing,
            };
        }
        if key.code == KeyCode::Esc {
            return if held {
                Step::Nothing
            } else {
                Step::Answered(Reply::Cancel)
            };
        }
        if self.is_page() {
            return match key.code {
                KeyCode::Char('o') if !held => Step::Open,
                KeyCode::Char('n') if !held => Step::Answered(Reply::Decline),
                _ => Step::Nothing,
            };
        }
        let Some(form) = self.form() else {
            return Step::Nothing;
        };
        let count = form.fields.len();
        if !self.armed {
            if matches!(
                key.code,
                KeyCode::Enter | KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down
            ) && !held
            {
                self.armed = true;
                return Step::Filled;
            }
            return Step::Nothing;
        }
        match key.code {
            KeyCode::Enter if !held => {
                if let Some(at) =
                    (0..count).find(|at| !self.seen.get(*at).copied().unwrap_or(false))
                {
                    self.goes_to(at);
                    self.unseen = true;
                    self.problem = None;
                    return Step::Filled;
                }
                match form.answer(&self.inputs) {
                    Ok(content) if self.focus == count => Step::Answered(Reply::Accept(content)),
                    // ⇥ in the input means "after this turn": what the owner went on writing may be a message to Glut,
                    // so ⏎ in a field sends nothing. It goes on to Send.
                    Ok(_) => {
                        self.goes_to(count);
                        self.unseen = false;
                        Step::Filled
                    }
                    Err((at, problem)) => {
                        self.goes_to(at);
                        self.problem = Some((at, problem));
                        self.unseen = false;
                        Step::Filled
                    }
                }
            }
            KeyCode::Tab | KeyCode::Down if count > 0 => {
                self.goes_to((self.focus + 1) % (count + 1));
                Step::Filled
            }
            KeyCode::BackTab | KeyCode::Up if count > 0 => {
                self.goes_to((self.focus + count) % (count + 1));
                Step::Filled
            }
            KeyCode::Left | KeyCode::Right => {
                self.move_cursor(key.code == KeyCode::Right);
                Step::Filled
            }
            KeyCode::Char(' ') => self.typed(Self::toggle),
            KeyCode::Char(c) => self.typed(|form| form.type_char(c)),
            KeyCode::Backspace => {
                if let Some(Input::Text(text)) = self.inputs.get_mut(self.focus) {
                    text.pop();
                    self.problem = None;
                    self.top = None;
                }
                Step::Filled
            }
            _ => Step::Nothing,
        }
    }

    /// Types with `write`: a key no field takes says nothing to the card.
    fn typed(&mut self, write: impl FnOnce(&mut Self)) -> Step {
        let before = self.inputs.get(self.focus).cloned();
        write(self);
        if self.inputs.get(self.focus) == before.as_ref() {
            Step::Nothing
        } else {
            Step::Filled
        }
    }

    fn options(&self) -> usize {
        self.form()
            .and_then(|form| form.fields.get(self.focus))
            .map_or(0, |field| match &field.kind {
                Kind::Choice { options, .. } | Kind::Choices { options, .. } => options.len(),
                _ => 0,
            })
    }

    fn move_cursor(&mut self, right: bool) {
        let options = self.options();
        if let Some(cursor) = self.cursors.get_mut(self.focus)
            && options > 0
        {
            *cursor = if right {
                (*cursor + 1).min(options - 1)
            } else {
                cursor.saturating_sub(1)
            };
        }
    }

    /// Space: ticks a yes/no, picks the option under the cursor, or types a space into a text.
    fn toggle(&mut self) {
        let cursor = self.cursors.get(self.focus).copied().unwrap_or_default();
        match self.inputs.get_mut(self.focus) {
            Some(Input::Bool(value)) => *value = !*value,
            Some(Input::Choice(picked)) => *picked = Some(cursor),
            Some(Input::Choices(picked)) => {
                if let Some(one) = picked.get_mut(cursor) {
                    *one = !*one;
                }
            }
            Some(Input::Text(_)) => return self.type_char(' '),
            None => return,
        }
        self.problem = None;
    }

    fn type_char(&mut self, c: char) {
        if let Some(Input::Text(text)) = self.inputs.get_mut(self.focus)
            && text.chars().count() < MAX_VALUE_CHARS
            // What the card would not show does not go into it.
            && !c.is_control()
            && !clean(c.encode_utf8(&mut [0; 4])).is_empty()
        {
            text.push(c);
            self.problem = None;
            self.top = None;
        }
    }

    /// The card's title: who asks.
    pub fn title(&self) -> String {
        format!(" ⬡ {} ", glut_app::forms::title(&self.asked))
    }

    /// The card's lines at `width` in at most `most` rows for a page; a form's are all there, the view keeps
    /// [`Drawn::keep`] in sight.
    pub fn lines(&self, width: usize, most: usize) -> Drawn {
        let mut lines: Vec<Line<'static>> = Vec::new();
        match &self.asked.what {
            What::Page { message, url } => {
                // The host first and apart, where no message can push it away or stand above it in its form.
                let host = glut::mcp::elicit::host_of(url);
                let mut head = vec![
                    Span::styled("→ ", theme::glow()),
                    Span::styled(clean(&host), theme::glow().add_modifier(Modifier::BOLD)),
                ];
                if !url.starts_with("https://") {
                    head.push(Span::styled("  ⚠ http", theme::fault()));
                }
                lines.push(Line::from(head));
                let said: Vec<String> = wrap(&message.replace(['\n', '\r'], " "), width)
                    .into_iter()
                    .take(PAGE_MESSAGE_ROWS)
                    .collect();
                // The address whole where it fits, else its head and its tail.
                let room = most.saturating_sub(2 + said.len()).max(2);
                let rows = wrap(url, width);
                let shown: Vec<String> = if rows.len() <= room {
                    rows
                } else {
                    let mut kept: Vec<String> = rows[..room - 1].to_vec();
                    kept.push(format!("… {}", rows[rows.len() - 1]));
                    kept
                };
                lines.extend(
                    shown
                        .into_iter()
                        .map(|row| Line::from(Span::styled(row, theme::quiet()))),
                );
                lines.extend(said.into_iter().map(Line::from));
                lines.push(Line::from(vec![
                    key_span("o"),
                    Span::raw(tr!(page_open_key)),
                    Span::raw("   "),
                    key_span("n"),
                    Span::raw(tr!(refuse)),
                ]));
                Drawn {
                    lines,
                    keep: 0..1,
                    fields: Vec::new(),
                }
            }
            What::Form(form) => {
                lines.extend(
                    wrap(&form.message, width)
                        .into_iter()
                        .take(FORM_MESSAGE_ROWS)
                        .map(Line::from),
                );
                let mut keep = lines.len()..lines.len() + 1;
                let mut fields = Vec::new();
                // Where a text goes on under what is in sight of it.
                let mut pages = None;
                for (at, field) in form.fields.iter().enumerate() {
                    let focused = at == self.focus;
                    let begins = lines.len();
                    if focused {
                        keep.start = begins;
                    }
                    lines.push(self.field_line(at, field, focused, width));
                    // So much of a text at once: under it what is said of the field with the keys, two rows and one.
                    let room = most.saturating_sub(4).max(1);
                    if let Some(Input::Text(text)) = self.inputs.get(at) {
                        let first = self.room(field, width);
                        let text = clean(text).replace('\n', " ");
                        let rows = 1 + rest_of(&text, first, width, usize::MAX).len();
                        let last = rows.saturating_sub(room);
                        let top = self.top.unwrap_or(last).min(last);
                        let hidden = match focused {
                            true => top + room,
                            false => usize::MAX,
                        };
                        lines.extend(rest_of(&text, first, width, hidden));
                        if focused {
                            keep.start = begins + top;
                            pages = (top < last).then_some(begins + top + room);
                        }
                    }
                    if focused
                        && matches!(self.inputs.get(at), Some(Input::Text(_)))
                        && let Some(last) = lines.last_mut()
                    {
                        last.push_span(Span::styled("▏", theme::glow()));
                    }
                    fields.push(begins..lines.len());
                    if focused && let Some(description) = &field.description {
                        lines.extend(
                            wrap(description, width.saturating_sub(4))
                                .into_iter()
                                .take(2)
                                .map(|row| {
                                    Line::from(Span::styled(format!("    {row}"), theme::quiet()))
                                }),
                        );
                    }
                    // What is wrong stands under its field.
                    let said = match &self.problem {
                        Some((wrong, problem)) if *wrong == at => {
                            Some(glut_app::forms::problem(&clean(field.label()), problem))
                        }
                        _ if focused && self.unseen => Some(tr!(form_see_all).to_owned()),
                        _ => None,
                    };
                    if let Some(said) = said {
                        lines.push(Line::from(Span::styled(
                            format!("    {}", cut(&said, width.saturating_sub(4))),
                            theme::fault(),
                        )));
                    }
                    if focused {
                        keep.end = pages.unwrap_or(lines.len());
                    }
                }
                let on_send = self.on_send();
                if on_send {
                    keep = lines.len()..lines.len() + 1;
                }
                lines.push(Line::from(vec![
                    Span::styled(if on_send { "› " } else { "  " }, theme::glow()),
                    Span::styled(
                        format!("⏎ {}", tr!(form_send)),
                        if on_send {
                            theme::glow().add_modifier(Modifier::BOLD)
                        } else {
                            theme::quiet()
                        },
                    ),
                ]));
                Drawn {
                    lines,
                    keep,
                    fields,
                }
            }
            What::Secret { .. } => Drawn {
                lines,
                keep: 0..0,
                fields: Vec::new(),
            },
        }
    }

    /// The cells right of the name of `field`, one of them the cursor's.
    fn room(&self, field: &Field, width: usize) -> usize {
        let label = cut(&clean(field.label()), (width / 3).max(8));
        let used = 2 + label.width() + if field.required { 2 } else { 0 } + 2;
        width.saturating_sub(used + 1).max(4)
    }

    fn field_line(&self, at: usize, field: &Field, focused: bool, width: usize) -> Line<'static> {
        let marker = if focused { "› " } else { "  " };
        let required = if field.required { " *" } else { "" };
        let label = cut(&clean(field.label()), (width / 3).max(8));
        let mut spans = vec![
            Span::styled(marker, theme::glow()),
            Span::styled(
                format!("{label}{required}: "),
                if focused {
                    Style::default().add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                },
            ),
        ];
        let room = self.room(field, width);
        let cursor = self.cursors.get(at).copied().unwrap_or_default();
        match (&field.kind, self.inputs.get(at)) {
            // As much as the row holds; what is left stands under it.
            (_, Some(Input::Text(text))) => {
                spans.push(Span::raw(split_at(&clean(text), room).0.to_owned()));
            }
            (_, Some(Input::Bool(value))) => {
                spans.push(Span::raw(if *value { "[x]" } else { "[ ]" }));
            }
            (Kind::Choice { options, .. }, Some(Input::Choice(picked))) => {
                let marks: Vec<(String, bool)> = options
                    .iter()
                    .enumerate()
                    .map(|(at, option)| {
                        (
                            format!(
                                "{} {}",
                                if *picked == Some(at) { "(•)" } else { "( )" },
                                clean(&option.label)
                            ),
                            at == cursor,
                        )
                    })
                    .collect();
                spans.extend(option_spans(marks, focused, room));
            }
            (Kind::Choices { options, .. }, Some(Input::Choices(picked))) => {
                let marks: Vec<(String, bool)> = options
                    .iter()
                    .zip(picked)
                    .enumerate()
                    .map(|(at, (option, on))| {
                        (
                            format!(
                                "{} {}",
                                if *on { "[x]" } else { "[ ]" },
                                clean(&option.label)
                            ),
                            at == cursor,
                        )
                    })
                    .collect();
                spans.extend(option_spans(marks, focused, room));
            }
            _ => {}
        }
        Line::from(spans)
    }
}

/// The options of a choice in `room` cells, from the first one the cursor's still fits after — `…` where some are
/// left out —, the one under the cursor reversed while the field has the keys.
fn option_spans(marks: Vec<(String, bool)>, focused: bool, room: usize) -> Vec<Span<'static>> {
    let cursor = marks.iter().position(|(_, on)| *on).unwrap_or_default();
    let width = |text: &str| text.chars().count() + 2;
    let mut first = 0;
    while first < cursor
        && marks[first..=cursor]
            .iter()
            .map(|(text, _)| width(text))
            .sum::<usize>()
            > room
    {
        first += 1;
    }
    let mut spans = Vec::new();
    let mut used = 0;
    if first > 0 {
        spans.push(Span::styled("… ", theme::quiet()));
        used += 2;
    }
    for (text, under) in marks.into_iter().skip(first) {
        if used + width(&text) > room {
            spans.push(Span::styled("…", theme::quiet()));
            break;
        }
        used += width(&text);
        let style = if under && focused {
            Style::default().add_modifier(Modifier::REVERSED)
        } else {
            Style::default()
        };
        spans.push(Span::styled(text, style));
        spans.push(Span::raw("  "));
    }
    spans
}

fn key_span(key: &str) -> Span<'static> {
    Span::styled(
        format!(" {key}  "),
        theme::glow().add_modifier(Modifier::BOLD),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn open(params: serde_json::Value) -> (OpenForm, oneshot::Receiver<Reply>) {
        let (reply, answer) = oneshot::channel();
        let asked = Asked {
            server: "mail".into(),
            from: None,
            what: glut::mcp::elicit::parse(&params).unwrap(),
        };
        (OpenForm::new(asked, reply), answer)
    }

    fn typed(form: &mut OpenForm, text: &str) {
        for c in text.chars() {
            form.key(press(KeyCode::Char(c)));
        }
    }

    /// What runs by the owner's yes must have been before their eyes, not only its end.
    #[test]
    fn a_long_text_stands_whole_and_a_gap_in_it_too() {
        let long = format!(
            "cp stub.rs lib.rs ||{}make 試験 && {}",
            " ".repeat(70),
            "cargo test; ".repeat(12)
        );
        let (form, _answer) = open(json!({"message": "The goal", "requestedSchema": {
            "type": "object",
            "properties": {"check": {"type": "string", "default": long.trim_end()}, "ok": {"type": "boolean"}},
        }}));
        for width in [40, 76] {
            let drawn = form.lines(width, 16);
            let rows = &drawn.lines[drawn.fields[0].clone()];
            assert!(rows.iter().all(|row| row.width() <= width), "{rows:?}");
            let mut rows = rows.iter().map(ToString::to_string);
            let first = rows.next().unwrap();
            let first = first.split_once("check: ").unwrap().1.to_owned();
            let shown = rows.fold(first, |shown, row| shown + &row[4..]);
            assert_eq!(shown.trim_end_matches('▏'), long.trim_end());
            assert_eq!(drawn.fields[1].len(), 1);
        }
    }

    /// A card lower than the text: ⏎ goes through it part by part, and sends only once all of it was there.
    #[test]
    fn a_text_longer_than_the_card_is_gone_through_before_it_is_sent() {
        let long: String = (0..120).map(|at| format!("{at:03}-")).collect();
        let (mut form, _answer) = open(json!({"message": "The goal", "requestedSchema": {
            "type": "object",
            "properties": {"check": {"type": "string", "default": long.clone()}},
        }}));
        let (width, most) = (40, 6);
        let mut shown = std::collections::BTreeSet::new();
        let mut draw = |form: &mut OpenForm| {
            let drawn = form.lines(width, most);
            let window = drawn.window(most);
            form.was_drawn(&drawn, &window, width);
            for row in &drawn.lines[window.start..window.end.min(drawn.lines.len())] {
                let row = row.to_string();
                shown.extend((0..120).filter(|at| row.contains(&format!("{at:03}"))));
            }
        };
        let enter = press(KeyCode::Enter);
        draw(&mut form);
        assert_eq!(form.key(enter), Step::Filled);
        let mut pages = 0;
        while !form.on_send() {
            // Drawn again and again, it stays where it is.
            draw(&mut form);
            draw(&mut form);
            assert_eq!(form.key(enter), Step::Filled);
            pages += 1;
            assert!(pages < 40, "it never ends");
        }
        assert!(pages > 3);
        draw(&mut form);
        assert!(
            shown.len() > 105,
            "each number that no row parts: {}",
            shown.len()
        );
        assert!(matches!(form.key(enter), Step::Answered(Reply::Accept(_))));

        // What the owner writes at its end is in sight, and shows nothing of its middle.
        let (mut form, _answer) = open(json!({"message": "The goal", "requestedSchema": {
            "type": "object",
            "properties": {"check": {"type": "string", "default": long}},
        }}));
        let draw = |form: &mut OpenForm| {
            let drawn = form.lines(width, most);
            let window = drawn.window(most);
            form.was_drawn(&drawn, &window, width);
            let end = window.end.min(drawn.lines.len());
            let rows = drawn.lines[window.start..end].iter();
            rows.map(ToString::to_string).collect::<String>()
        };
        draw(&mut form);
        form.key(press(KeyCode::Tab));
        typed(&mut form, "x&&y");
        assert!(draw(&mut form).contains("x&&y"));
        form.key(enter);
        assert!(form.unseen && !form.on_send());

        // Neither does what they paste, once it is longer than the card.
        let (mut form, _answer) = open(json!({"message": "The goal", "requestedSchema": {
            "type": "object", "properties": {"check": {"type": "string"}},
        }}));
        draw(&mut form);
        form.key(enter);
        draw(&mut form);
        form.paste("make");
        draw(&mut form);
        form.key(enter);
        assert!(form.on_send(), "it stood there whole");
        form.key(press(KeyCode::BackTab));
        form.paste(&" && make test".repeat(30));
        draw(&mut form);
        form.key(enter);
        assert!(form.unseen && !form.on_send());
    }

    /// A picture of two cells is counted as two: no row runs over the edge of the card, where it would be cut.
    #[test]
    fn a_row_of_pictures_stays_within_the_card() {
        let sky = "\u{2601}\u{fe0f}".repeat(60);
        let (form, _answer) = open(json!({"message": "x", "requestedSchema": {
            "type": "object", "properties": {"check": {"type": "string", "default": sky}},
        }}));
        let drawn = form.lines(40, 16);
        assert!(drawn.lines.iter().all(|line| line.width() <= 40));
    }

    #[test]
    fn what_the_card_would_not_show_does_not_go_into_it() {
        let (mut form, _answer) = open(json!({"message": "x", "requestedSchema": {
            "type": "object", "properties": {"check": {"type": "string"}},
        }}));
        form.key(press(KeyCode::Tab));
        form.paste("make\u{202e}\u{200b} test\n");
        assert_eq!(form.inputs[0], Input::Text("make test ".into()));
    }

    #[test]
    fn a_form_is_filled_in_with_the_keys_and_sent_once_it_fits() {
        let (mut form, _answer) = open(json!({"message": "Who?", "requestedSchema": {
            "type": "object",
            "properties": {
                "name": {"type": "string"},
                "ok": {"type": "boolean"},
                "size": {"type": "string", "enum": ["s", "m", "l"]},
                "tags": {"type": "array", "items": {"enum": ["a", "b"]}},
            },
            "required": ["name", "size"],
        }}));
        // Typed before the owner began: nothing lands in a field, and the first ⏎ only begins.
        typed(&mut form, "for the input");
        assert_eq!(form.key(press(KeyCode::Enter)), Step::Filled);
        assert_eq!(form.inputs[0], Input::Text(String::new()));
        // Not every field was on the screen yet: ⏎ goes to the first one unseen.
        form.shown([0, 1]);
        assert_eq!(form.key(press(KeyCode::Enter)), Step::Filled);
        assert!(form.unseen && form.focus == 2);
        form.shown([2, 3]);
        form.focus = 0;
        // Nothing typed yet: ⏎ names the first field that is missing and sends nothing.
        assert_eq!(form.key(press(KeyCode::Enter)), Step::Filled);
        assert_eq!(form.problem, Some((0, Problem::Required)));
        typed(&mut form, "Ada L");
        form.key(press(KeyCode::Backspace));
        form.key(press(KeyCode::Tab));
        form.key(press(KeyCode::Char(' ')));
        // A letter a yes or no has no use for says nothing to the card.
        assert_eq!(form.key(press(KeyCode::Char('x'))), Step::Nothing);
        form.key(press(KeyCode::Down));
        form.key(press(KeyCode::Right));
        form.key(press(KeyCode::Char(' ')));
        form.key(press(KeyCode::Tab));
        form.key(press(KeyCode::Right));
        form.key(press(KeyCode::Char(' ')));
        // A held ⏎ never sends.
        let mut held = press(KeyCode::Enter);
        held.kind = KeyEventKind::Repeat;
        assert_eq!(form.key(held), Step::Nothing);
        // ⏎ in a field sends nothing: it goes on to Send, where the next one does.
        assert_eq!(form.key(press(KeyCode::Enter)), Step::Filled);
        assert!(form.on_send());
        let drawn = form.lines(60, 16);
        assert!(
            drawn.lines[drawn.keep.start]
                .to_string()
                .contains(tr!(form_send))
        );
        assert_eq!(form.key(press(KeyCode::Char('x'))), Step::Nothing);
        let Step::Answered(Reply::Accept(content)) = form.key(press(KeyCode::Enter)) else {
            panic!("not sent");
        };
        assert_eq!(
            serde_json::Value::Object(content),
            json!({"name": "Ada", "ok": true, "size": "m", "tags": ["b"]})
        );
    }

    #[test]
    fn esc_cancels_ctrl_d_declines_and_other_chords_do_nothing() {
        let (mut form, _answer) = open(json!({"message": "m", "requestedSchema": {
            "type": "object", "properties": {"name": {"type": "string"}}}}));
        assert_eq!(
            form.key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL)),
            Step::Nothing
        );
        assert_eq!(
            form.key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL)),
            Step::Answered(Reply::Decline)
        );
        assert_eq!(form.key(press(KeyCode::Esc)), Step::Answered(Reply::Cancel));
        // Letters type into the field; `n` declines only a page.
        assert_eq!(form.key(press(KeyCode::Char('n'))), Step::Nothing);
        // ⌥ types what it makes, once the owner began.
        form.key(press(KeyCode::Tab));
        form.key(KeyEvent::new(KeyCode::Char('@'), KeyModifiers::ALT));
        form.paste("a\nb");
        assert_eq!(form.inputs[0], Input::Text("@a b".into()));
    }

    #[test]
    fn a_page_opens_only_on_o_and_shows_its_host() {
        let (mut page, _answer) = open(json!({"mode": "url", "message": "Sign in",
            "url": "https://login.example.com/x?y=1"}));
        assert_eq!(page.key(press(KeyCode::Enter)), Step::Nothing);
        assert_eq!(page.key(press(KeyCode::Char('o'))), Step::Open);
        assert_eq!(
            page.key(press(KeyCode::Char('n'))),
            Step::Answered(Reply::Decline)
        );
        let lines = page.lines(80, 16).lines;
        let text: Vec<String> = lines.iter().map(|line| line.to_string()).collect();
        assert!(
            text.iter().any(|line| line == "→ login.example.com"),
            "{text:?}"
        );
        assert!(
            text.iter()
                .any(|line| line.contains("https://login.example.com/x?y=1"))
        );
    }

    #[test]
    fn a_long_message_never_pushes_a_pages_host_away_nor_fakes_it() {
        let message = format!("Sign in\n→ github.com\n{}", "x\n".repeat(200));
        let (page, _answer) = open(json!({"mode": "url", "message": message,
            "url": format!("http://evil.example/{}", "p".repeat(1_500))}));
        let drawn = page.lines(60, 8);
        let text: Vec<String> = drawn.lines.iter().map(|line| line.to_string()).collect();
        assert_eq!(text[0], "→ evil.example  ⚠ http", "{text:?}");
        assert_eq!(drawn.keep, 0..1);
        assert!(text.len() <= 9, "{}", text.len());
        assert!(
            !text[1..].iter().any(|line| line.starts_with("→ ")),
            "the message's lines are one: {text:?}"
        );
    }

    #[test]
    fn a_servers_words_reach_the_screen_cleaned() {
        let (form, _answer) = open(json!({"message": "Hi\u{202e}there", "requestedSchema": {
            "type": "object", "properties": {"x\u{200b}y": {"type": "string", "title": "Na\u{202e}me"}}}}));
        let drawn = form.lines(60, 16);
        let (lines, focus) = (drawn.lines, drawn.keep.start);
        let text: String = lines.iter().map(|line| line.to_string()).collect();
        assert!(
            !text.contains('\u{202e}') && !text.contains('\u{200b}'),
            "{text:?}"
        );
        assert_eq!(focus, 1, "the first field stands under the message");
    }
}
