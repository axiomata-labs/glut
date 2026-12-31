//! Text as Glut shows it, on any surface: what a model or a tool sent made safe to show (control characters as
//! spaces, characters that turn or hide text left out), cut and wrapped by the cells it takes, and the lines Glut
//! itself says of a run's steps. The terminal's drawing of a conversation is the TUI's; these are shared with every
//! surface that shows the same text.

use icu_normalizer::DecomposingNormalizerBorrowed;
use std::time::Duration;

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

/// A turn's time as a person reads it: `45s`, `2m 23s`, `1h 02m`.
pub fn elapsed(time: Duration) -> String {
    let seconds = time.as_secs();
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m {:02}s", seconds / 60, seconds % 60),
        _ => format!("{}h {:02}m", seconds / 3600, seconds % 3600 / 60),
    }
}

/// Words read as a list: "a", "a and b", "a, b and c".
pub fn listed(words: &[String]) -> String {
    match words.split_last() {
        Some((last, rest)) if !rest.is_empty() => {
            tr!(list_and, rest = rest.join(tr!(list_comma)), last = last)
        }
        _ => words.join(""),
    }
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

/// `words` begun large: what the terminal says after a key's letter or a colon, where it stands by itself. A branch or
/// a path they begin with stays as it is called.
pub fn sentence(words: &str) -> String {
    let first = words.split(char::is_whitespace).next().unwrap_or_default();
    if first.contains('/') {
        return words.to_owned();
    }
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// As [`revealed`], for a text of several lines: its line breaks stay — a tab is a space, a break of Windows' is one.
pub fn revealed_lines(text: &str) -> String {
    text.split('\n')
        .map(|line| {
            let line = line.strip_suffix('\r').unwrap_or(line);
            revealed(&line.replace('\t', " "))
        })
        .collect::<Vec<_>>()
        .join("\n")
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

/// `text` in pieces of at most `width` cells, every character kept in order: a line of code, whose blanks count. A
/// piece ends after a blank or a sign of the code's where one stands near its end, so a word is not cut without need.
pub fn pieces(text: &str, width: usize) -> Vec<String> {
    let width = width.max(2);
    let mut out = vec![String::new()];
    let mut used = 0;
    for c in text.chars() {
        let cells = cell_width(c);
        if used + cells > width {
            let tail = out
                .last_mut()
                .map(|full| full.split_off(break_in(full, width / 4)))
                .unwrap_or_default();
            used = text_width(&tail);
            out.push(tail);
        }
        used += cells;
        if let Some(last) = out.last_mut() {
            last.push(c);
        }
    }
    out
}

/// Where `piece` best ends for the next to go on: after the last blank or sign within its last `most` cells, else at
/// its end.
fn break_in(piece: &str, most: usize) -> usize {
    let mut cells = 0;
    for (at, c) in piece.char_indices().rev() {
        if c == ' ' || ",;(){}[]".contains(c) {
            return at + c.len_utf8();
        }
        cells += cell_width(c);
        if cells > most {
            break;
        }
    }
    piece.len()
}

/// A text's cells on the terminal: a Chinese or Japanese character takes two.
pub fn text_width(text: &str) -> usize {
    text.chars().map(cell_width).sum()
}

/// A character's cells.
pub fn cell_width(c: char) -> usize {
    match c {
        // Makes a narrow sign before it a picture of two cells. Counted as nothing, a row of them ran over the edge of
        // its card, and what stood behind was not seen.
        '\u{fe0f}' => 1,
        c => c.width().unwrap_or(0),
    }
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
        Event::ServicesMissed { missed, .. } => {
            let lines: Vec<String> = missed.iter().map(missed_service).collect();
            (lines.join("\n"), Tone::Quiet)
        }
        Event::ModeChanged { mode, .. } => (
            tr!(mode_now, mode = crate::session::mode_label_of(mode)).to_string(),
            Tone::Fine,
        ),
        _ => return None,
    })
}

/// Which service of macOS a failed command was refused, and how the owner opens it.
pub(crate) fn missed_service(missed: &glut::sandbox::asked::Missed) -> String {
    use glut::sandbox::asked::Opens;
    let (program, service) = (&missed.program, &missed.service);
    match missed.opens {
        Opens::Windows => tr!(missed_windows, program = program),
        Opens::ByName => tr!(missed_service, program = program, service = service),
        Opens::Never => tr!(missed_shut, program = program, service = service),
    }
}

/// The first words of what the owner wrote as one name of small ASCII letters, digits and `-`, which any disk takes:
/// at most `most_words` of them, shorter than `most_chars`; empty where it has no such letters.
pub fn slug(words: &str, most_words: usize, most_chars: usize) -> String {
    let mut plain = words.to_lowercase().replace('ß', "ss");
    if glut::lang::current() == glut::lang::Lang::De {
        // As it is written without them; in another language `ü` is an `u`. Composed first: a Mac's file names are not.
        plain = crate::finder::composed(&plain).into_owned();
        for (umlaut, letters) in [('ä', "ae"), ('ö', "oe"), ('ü', "ue")] {
            plain = plain.replace(umlaut, letters);
        }
    }
    let plain = DecomposingNormalizerBorrowed::new_nfd().normalize(&plain);
    let letters: String = plain
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect();
    let mut name = String::new();
    let words = letters.split(|c: char| !c.is_ascii_alphanumeric());
    for word in words.filter(|word| !word.is_empty()).take(most_words) {
        if name.len() + word.len() >= most_chars {
            break;
        }
        if !name.is_empty() {
            name.push('-');
        }
        name.push_str(word);
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_made_of_the_words_letters_as_their_language_writes_them() {
        let words = "Prüfe die Übersetzungen, große";
        assert_eq!(slug(words, 4, 40), "prufe-die-ubersetzungen-grosse");
        glut::lang::set_for_thread(Some(glut::lang::Lang::De));
        assert_eq!(slug(words, 4, 40), "pruefe-die-uebersetzungen-grosse");
        assert_eq!(slug("u\u{308}ber", 4, 40), "ueber", "as a Mac names files");
        glut::lang::set_for_thread(None);
        assert_eq!(sentence("glut/fix is gone"), "glut/fix is gone");
        assert_eq!(sentence("the branch is gone"), "The branch is gone");
    }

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
        assert_eq!(
            pieces("-> Result<(), Error> {", 16),
            ["-> Result<(), ", "Error> {"]
        );
        assert_eq!(
            pieces("abcdefgh ijklmnopqrs", 12),
            ["abcdefgh ", "ijklmnopqrs"]
        );
        assert_eq!(
            pieces("a bcdefghijklmnop", 12),
            ["a bcdefghijk", "lmnop"],
            "too far back"
        );
        assert_eq!(pieces("日本語", 4), ["日本", "語"]);
    }

    #[test]
    fn what_draws_as_nothing_is_named() {
        assert_eq!(revealed("adm\u{200b}in\r"), "adm⟨U+200B⟩in⟨U+000D⟩");
        assert_eq!(revealed("größe 日本"), "größe 日本");
        assert_eq!(revealed_lines("a\tb\r\n\u{202e}c\r"), "a b\n⟨U+202E⟩c");
    }
}
