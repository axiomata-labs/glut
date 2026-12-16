//! Text as Glut shows it, on any surface: what a model or a tool sent made safe to show (control characters as
//! spaces, characters that turn or hide text left out), cut and wrapped by the cells it takes, and the lines Glut
//! itself says of a run's steps. The terminal's drawing of a conversation is the TUI's; these are shared with every
//! surface that shows the same text.

use glut::Event;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// How much of the model's thinking the stream shows (T8; `/thinking`, Ctrl+T).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Thinking {
    /// None of it.
    Off,
    /// One line per block; a click opens one.
    #[default]
    Folded,
    /// Every block open; a click folds one.
    Open,
}

/// A note's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Quiet,
    Fault,
    Fine,
    /// Worth a look, no fault: in Glut's orange (T42, a guide grown too large).
    Heed,
    /// From the pane or agent of this number (T84): in its hue.
    Pane(u8),
}

/// `text` cut to `max` cells, with an ellipsis when it was longer.
pub fn cut(text: &str, max: usize) -> String {
    if text.width() <= max {
        return text.to_owned();
    }
    let mut short = String::new();
    let mut used = 0;
    for c in text.chars() {
        let cells = cell_width(c);
        if used + cells + 1 > max {
            break;
        }
        short.push(c);
        used += cells;
    }
    short.push('…');
    short
}

/// A count as people read it: 840, 1.2k.
pub fn tokens_short(count: usize) -> String {
    if count < 1000 {
        count.to_string()
    } else {
        format!("{}k", glut::lang::decimal(count as f64 / 1000.0, 1))
    }
}

/// A token count short: `950`, `12.3k`, `1.2M` — the footer's and the pill's.
pub fn tokens(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..1_000_000 => format!("{}k", glut::lang::decimal(count as f64 / 1_000.0, 1)),
        _ => format!("{}M", glut::lang::decimal(count as f64 / 1_000_000.0, 1)),
    }
}

/// `text` broken into rows of at most `width` cells: at spaces where it can (the spaces at a break dropped), inside a
/// word where it must. What a model or a tool sent is shown, never obeyed: control characters become spaces, and
/// characters that turn or hide text (bidi overrides, zero-width marks) are left out — an asked command must read as
/// it would run.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut rows = Vec::new();
    for line in clean(text).split('\n') {
        let mut row = String::new();
        let mut used = 0;
        // After a break the spaces that caused it are dropped; a line's own indentation is kept.
        let mut broke = false;
        for part in parts(line) {
            let part_width: usize = part.chars().map(cell_width).sum();
            if part.starts_with(' ') {
                if broke && used == 0 {
                    continue;
                }
                if used + part_width > width {
                    rows.push(std::mem::take(&mut row).trim_end().to_owned());
                    used = 0;
                    broke = true;
                    continue;
                }
                row.push_str(part);
                used += part_width;
                continue;
            }
            if used + part_width > width && used > 0 {
                rows.push(std::mem::take(&mut row).trim_end().to_owned());
                used = 0;
                broke = true;
            }
            for c in part.chars() {
                let cells = cell_width(c);
                if used + cells > width && used > 0 {
                    rows.push(std::mem::take(&mut row));
                    used = 0;
                    broke = true;
                }
                row.push(c);
                used += cells;
            }
        }
        rows.push(row);
    }
    rows
}

/// `text` as it may reach the terminal: control characters (but the line break) as spaces, characters that reorder or
/// hide text left out.
pub fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !hides(*c))
        .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
        .collect()
}

/// `text` with what [`clean`] would leave out or blank named instead (`⟨U+200B⟩`): where the owner judges a change, a
/// character that draws as nothing is part of it.
pub fn revealed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if hides(c) || c.is_control() {
            out.push_str(&format!("⟨U+{:04X}⟩", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    out
}

/// Bidi controls and zero-width characters: they make what is shown differ from what is there.
pub fn hides(c: char) -> bool {
    matches!(
        c,
        '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206f}'
            | '\u{feff}'
            // T74b: drawn as nothing too, or as a blank — a 🔑 card's command shows every character it holds.
            | '\u{00ad}'
            | '\u{034f}'
            | '\u{061c}'
            | '\u{115f}'
            | '\u{1160}'
            | '\u{180e}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{ffa0}'
            | '\u{e0000}'..='\u{e007f}'
    )
}

/// `text` cut to `max` cells in its middle, its end kept: what a long permission ends in (` *`) says how far it goes.
pub fn cut_middle(text: &str, max: usize) -> String {
    if text.width() <= max {
        return text.to_owned();
    }
    let side = max.saturating_sub(1) / 2;
    let fits = |chars: &mut dyn Iterator<Item = char>| {
        let mut used = 0;
        chars
            .take_while(|c| {
                used += cell_width(*c);
                used <= side
            })
            .collect::<Vec<char>>()
    };
    let head = fits(&mut text.chars());
    let tail = fits(&mut text.chars().rev());
    head.into_iter()
        .chain(['…'])
        .chain(tail.into_iter().rev())
        .collect()
}

/// `text` in pieces of at most `width` cells, every character kept in order: a line of code, whose blanks count.
pub fn pieces(text: &str, width: usize) -> Vec<String> {
    let width = width.max(2);
    let mut out = vec![String::new()];
    let mut used = 0;
    for c in text.chars() {
        let cells = cell_width(c);
        if used + cells > width {
            out.push(String::new());
            used = 0;
        }
        used += cells;
        if let Some(last) = out.last_mut() {
            last.push(c);
        }
    }
    out
}

/// A text's cells on the terminal: a Chinese or Japanese character takes two.
pub fn text_width(text: &str) -> usize {
    text.chars().map(cell_width).sum()
}

/// A character's cells.
pub fn cell_width(c: char) -> usize {
    c.width().unwrap_or(0)
}

/// `line` as runs of spaces and runs of everything else, in order — a run of Chinese or Japanese parted where a row
/// may break inside it (`linebreak::between`).
fn parts(line: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut in_space = None;
    let mut last = None;
    for (at, c) in line.char_indices() {
        let space = c == ' ';
        let breaks = !space
            && in_space == Some(false)
            && last.is_some_and(|before| crate::linebreak::between(before, c));
        if in_space.is_some_and(|was| was != space) || breaks {
            parts.push(&line[start..at]);
            start = at;
        }
        in_space = Some(space);
        last = Some(c);
    }
    if start < line.len() {
        parts.push(&line[start..]);
    }
    parts
}

/// What Glut itself says of a step of the run, as a line in the stream: a summary made, a word to the model, an
/// error, a mode left — shared with an editor's session (T64b), which says the same.
pub fn glut_note(event: &Event) -> Option<(String, Tone)> {
    Some(match event {
        Event::Compacted {
            before_tokens,
            after_tokens,
            prepared,
            ..
        } => (
            format!(
                "{}{}",
                tr!(
                    compacted_tokens,
                    before = before_tokens / 1000,
                    after = after_tokens / 1000
                ),
                if *prepared {
                    tr!(compacted_prepared)
                } else {
                    ""
                }
            ),
            Tone::Quiet,
        ),
        // Glut spoke to the model in its own words (T73): a quiet line, so the owner knows why it went on.
        Event::Nudged { kind, .. } => (
            match kind {
                glut::NudgeKind::Reminder => tr!(nudged_reminder),
                glut::NudgeKind::NoList => tr!(nudged_no_list),
                glut::NudgeKind::Pressed => tr!(nudged_pressed),
                glut::NudgeKind::OpenItems => tr!(nudged_open),
                glut::NudgeKind::Announced => tr!(nudged_announced),
                glut::NudgeKind::Repeated => tr!(nudged_repeated),
                glut::NudgeKind::Reading => tr!(nudged_reading),
            }
            .to_owned(),
            Tone::Quiet,
        ),
        Event::Error { message } => (message.clone(), Tone::Fault),
        Event::ModeChanged { mode, .. } => (tr!(mode_now, mode = mode).to_string(), Tone::Fine),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_middle_cut_keeps_the_end_and_pieces_keep_every_character() {
        assert_eq!(cut_middle("git push *", 20), "git push *");
        let cut = cut_middle(&format!("git {} *", "a".repeat(90)), 21);
        assert!(cut.starts_with("git a") && cut.ends_with("a *"), "{cut}");
        assert!(text_width(&cut) <= 21);
        let line = format!("let x = 1;{}run();", " ".repeat(50));
        let shown = pieces(&line, 12);
        assert_eq!(shown.concat(), line);
        assert!(shown.iter().all(|piece| text_width(piece) <= 12));
        assert_eq!(pieces("", 12), [""]);
        assert_eq!(pieces("日本語", 4), ["日本", "語"]);
    }

    #[test]
    fn what_draws_as_nothing_is_named() {
        assert_eq!(revealed("adm\u{200b}in\r"), "adm⟨U+200B⟩in⟨U+000D⟩");
        assert_eq!(revealed("größe 日本"), "größe 日本");
    }
}
