//! What the terminal adds to the shared catalogue of commands and keys (`glut_app::commands`): the Keys sheet as it
//! draws it, and which of a command's places take a path.

pub use glut_app::commands::*;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::theme;
use crate::transcript::wrap;

/// Whether command `name` takes a path (T68: its arguments name `[path]`), what that place takes, and its fixed words
/// (`/export`'s `html`, `full`), which a word they begin is completed to instead.
pub fn takes_path(name: &str) -> Option<(crate::paths::Wants, Vec<&'static str>)> {
    let command = COMMANDS.iter().find(|command| command.name == name)?;
    if !command.args.contains("[path]") {
        return None;
    }
    let fixed = command
        .args
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty() && *word != "path")
        .collect();
    // A project is a folder, and so is one beside the working folder (T60c); every other place takes a file as well.
    let wants = if name == "projects" || name == "folder" {
        crate::paths::Wants::Folders
    } else {
        crate::paths::Wants::Any
    };
    Some((wants, fixed))
}

/// The panel width from which a key's row also names its `/` command.
pub const SHEET_WITH_COMMANDS: usize = 46;

/// The Keys sheet `width` cells wide: each topic's heading, then its keys — the key in a column of its own, what it
/// does wrapped beside it, the `/` command after it where the sheet is wide enough.
pub fn sheet(width: usize) -> Vec<Line<'static>> {
    let key_width = KEYS
        .iter()
        .map(|key| crate::motion::spoken(key.key).width())
        .max()
        .unwrap_or(0)
        + 2;
    let what_width = width.saturating_sub(key_width + 1).max(8);
    let commands = width >= SHEET_WITH_COMMANDS;
    // What the key symbols stand for (T39), read once, then the short forms are plain.
    let mut lines: Vec<Line<'static>> = wrap(tr!(legend), width.saturating_sub(1).max(8))
        .into_iter()
        .map(|row| Line::from(Span::styled(format!(" {row}"), theme::quiet())))
        .collect();
    for topic in Topic::ALL {
        let keys: Vec<&Key> = KEYS.iter().filter(|key| key.topic == topic).collect();
        if keys.is_empty() {
            continue;
        }
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.push(Line::from(Span::styled(
            format!(" {}", topic.label()),
            theme::glow().add_modifier(Modifier::BOLD),
        )));
        for key in keys {
            let what = match key.command {
                command if commands && !command.is_empty() => format!("{} · {command}", key.what()),
                _ => key.what().to_owned(),
            };
            // The reader mode says the keys in words (TUI9b): the column takes the longest.
            let spoken = crate::motion::spoken(key.key);
            for (at, row) in wrap(&crate::motion::spoken(&what), what_width)
                .into_iter()
                .enumerate()
            {
                let head: &str = if at == 0 { &spoken } else { "" };
                let pad = key_width - head.width();
                lines.push(Line::from(vec![
                    Span::styled(format!(" {head}{}", " ".repeat(pad)), theme::strong()),
                    Span::styled(row, theme::quiet()),
                ]));
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use glut::lang::Lang;

    #[test]
    fn the_sheet_speaks_the_language_read_now() {
        glut::lang::set_for_thread(Some(Lang::De));
        let sheet: Vec<String> = sheet(60).iter().map(ToString::to_string).collect();
        assert!(
            sheet.iter().any(|line| line.contains("Glut anhalten")),
            "{sheet:?}"
        );
        glut::lang::set_for_thread(None);
    }

    #[test]
    fn the_sheet_names_the_commands_only_where_there_is_room() {
        let text = |lines: Vec<Line>| {
            lines
                .iter()
                .map(|line| {
                    line.spans
                        .iter()
                        .map(|span| span.content.as_ref())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let narrow = text(sheet(28));
        assert!(narrow.contains(" Session") && narrow.contains(" Help"));
        assert!(!narrow.contains("/gate"));
        assert!(narrow.lines().all(|row| row.width() <= 28), "{narrow}");
        let wide = text(sheet(60));
        assert!(wide.contains("· /gate"));
    }
}
