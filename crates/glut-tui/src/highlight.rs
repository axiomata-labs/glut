//! Code blocks in colour (T7): what each word is, [`glut_app::highlight`] says; here is what it looks like.

use glut_app::highlight::{self, Kind};
use ratatui::style::{Modifier, Style};

use crate::theme;

/// A block larger than this is shown plain: colour is not worth a frame's time on a dump, and a streaming answer is
/// laid out again on every frame it grows (about 60 ms for 32 KB of Rust).
const MAX_BYTES: usize = 32 * 1024;

/// A run of text and its style.
pub type Run = (String, Style);

/// `code` as lines of coloured runs, for the language a fence names; `None` when Glut has no grammar for it, or the
/// block is too large.
pub fn lines(code: &str, language: &str) -> Option<Vec<Vec<Run>>> {
    if code.len() > MAX_BYTES {
        return None;
    }
    let words = highlight::lines(code, language)?;
    // A block ends with its last line's break: no empty line after it.
    let lines = code.strip_suffix('\n').unwrap_or(code).split('\n');
    Some(
        lines
            .zip(words)
            .map(|(line, words)| runs(line, &words))
            .collect(),
    )
}

/// `line` with its `words` in colour, what lies between them plain.
fn runs(line: &str, words: &[highlight::Word]) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut end = 0;
    let plain = |from: usize, to: usize| (line[from..to].to_owned(), Style::default());
    for (word, kind) in words {
        if word.start > end {
            runs.push(plain(end, word.start));
        }
        runs.push((line[word.clone()].to_owned(), style_of(*kind)));
        end = word.end;
    }
    if end < line.len() {
        runs.push(plain(end, line.len()));
    }
    runs
}

/// The theme's colour of a kind, comments slanted.
fn style_of(kind: Kind) -> Style {
    let syntax = theme::c().syntax;
    let fg = |color| Style::default().fg(color);
    match kind {
        Kind::Attribute => fg(syntax.attribute),
        Kind::Comment => fg(syntax.comment).add_modifier(Modifier::ITALIC),
        Kind::Constant => fg(syntax.constant),
        Kind::Function => fg(syntax.function),
        Kind::Keyword => fg(syntax.keyword),
        Kind::Number => fg(syntax.number),
        Kind::Operator => fg(syntax.operator),
        Kind::Property => fg(syntax.property),
        Kind::Punctuation => fg(syntax.punctuation),
        Kind::String => fg(syntax.string),
        Kind::Tag => fg(syntax.tag),
        Kind::Type => fg(syntax.kind),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_comes_back_whole_with_its_words_in_colour() {
        let code = "fn main() {\n    // ü\n\n}\n";
        let lines = lines(code, "rust").expect("a grammar");
        let text = |line: &Vec<Run>| line.iter().map(|(text, _)| text.as_str()).collect();
        let whole: Vec<String> = lines.iter().map(text).collect();
        assert_eq!(whole.join("\n") + "\n", code);
        assert_eq!(lines[0][0], ("fn".to_owned(), style_of(Kind::Keyword)));
        assert_eq!(lines[1][0], ("    ".to_owned(), Style::default()));
        assert!(super::lines("x", "cobol").is_none());
        assert!(super::lines(&"a".repeat(MAX_BYTES + 1), "rust").is_none());
    }
}
