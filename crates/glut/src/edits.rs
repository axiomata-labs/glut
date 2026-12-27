//! What a file holds after an `edit_file` or a `write_file`: one rule for the tool that writes it and for the surface
//! that shows the change before.
//!
//! A model reads a file line by line and never sees how its lines end, so it writes `\n`. In a file whose lines all end
//! in `\r\n` — most of them on Windows — its text means those: else no edit over several lines would find its place, and
//! every other one would leave the file with both.

use std::borrow::Cow;

/// Why an edit has no one place in a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unclear {
    /// The text to replace is not there.
    Missing,
    /// It is there this many times.
    Several(usize),
}

/// Whether every line of `text` ends in `\r\n`, and there is one.
fn ends_in_two(text: &str) -> bool {
    let ends = text.matches('\n').count();
    ends > 0 && text.matches("\r\n").count() == ends
}

/// `text` with its lines ending as those of `file` do.
fn as_in<'a>(file: &str, text: &'a str) -> Cow<'a, str> {
    if text.contains('\n') && !text.contains("\r\n") && ends_in_two(file) {
        text.replace('\n', "\r\n").into()
    } else {
        text.into()
    }
}

/// What `content` is with `old` replaced by `new` — once, or everywhere with `all` —, and in how many places.
///
/// # Errors
///
/// `old` is not there, or in several places without `all`.
pub fn edited(content: &str, old: &str, new: &str, all: bool) -> Result<(String, usize), Unclear> {
    let (old, new) = (as_in(content, old), as_in(content, new));
    match content.matches(&*old).count() {
        0 => Err(Unclear::Missing),
        1 => Ok((content.replacen(&*old, &new, 1), 1)),
        n if all => Ok((content.replace(&*old, &new), n)),
        n => Err(Unclear::Several(n)),
    }
}

/// What a file that holds `before` gets when it is written anew with `content`.
pub fn written<'a>(before: Option<&str>, content: &'a str) -> Cow<'a, str> {
    match before {
        Some(before) => as_in(before, content),
        None => content.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_finds_its_place_whatever_ends_the_lines() {
        let two = "a\r\nb\r\nc\r\n";
        assert_eq!(
            edited(two, "a\nb", "x\ny\nz", false),
            Ok(("x\r\ny\r\nz\r\nc\r\n".into(), 1))
        );
        // One line replaced by several: the file does not end up with both.
        assert_eq!(
            edited(two, "b", "b\nb", false),
            Ok(("a\r\nb\r\nb\r\nc\r\n".into(), 1))
        );
        // One who writes them out means them.
        assert_eq!(
            edited(two, "a\r\nb", "x\r\n", false),
            Ok(("x\r\n\r\nc\r\n".into(), 1))
        );
        assert_eq!(edited("a\nb\n", "a\nb", "x", false), Ok(("x\n".into(), 1)));
        // A file with both stays as it is but for what is replaced.
        assert_eq!(
            edited("a\r\nb\nc", "b\nc", "d\ne", false),
            Ok(("a\r\nd\ne".into(), 1))
        );
        assert_eq!(
            edited("a\r\nb\nc", "a\nb", "x", false),
            Err(Unclear::Missing)
        );
    }

    #[test]
    fn an_edit_is_made_once_or_everywhere_it_is_asked_to() {
        assert_eq!(edited("a a", "a", "b", false), Err(Unclear::Several(2)));
        assert_eq!(edited("a a", "a", "b", true), Ok(("b b".into(), 2)));
        assert_eq!(edited("a", "x", "b", true), Err(Unclear::Missing));
    }

    #[test]
    fn a_file_written_anew_keeps_how_its_lines_end() {
        assert_eq!(written(Some("a\r\n"), "x\ny\n"), "x\r\ny\r\n");
        assert_eq!(written(Some("a\r\n"), "x\r\ny\n"), "x\r\ny\n");
        assert_eq!(written(Some("a\n"), "x\n"), "x\n");
        assert_eq!(written(Some("a"), "x\n"), "x\n");
        assert_eq!(written(None, "x\n"), "x\n");
    }
}
