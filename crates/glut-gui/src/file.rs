//! A file the owner reads beside the conversation: which one is meant, by a link of the model's or by one of its steps,
//! what stands in it now, and its lines as Schimmer draws them. What the window does with it is `window/file.rs`'s.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use glut::folders::Folders;
use glut::images;
use glut_app::calls::field_of;
use glut_app::highlight::{self, Kind, Word};
use glut_app::reading::{Page, Spot, Unread};
use glut_app::text;
use gpui_kit::SharedString;
use schimmer::parts::{Change, DiffLine, DiffPlace, DiffRow, Span, Token};
use serde_json::Value;

use crate::diffs::{MOST_CELLS, TAB};

/// A file larger than this is shown without its words told apart: it takes about a second, away from the window.
const COLOURED: usize = 512 * 1024;
/// How much of what an edit wrote is looked for in the file.
const SOUGHT: usize = 2_000;
/// The lines over those that are meant that show too.
const OVER: usize = 4;

/// The tools whose steps name a file.
const READS: &str = "read_file";
const EDITS: &str = "edit_file";
const WRITES: &str = "write_file";

/// Whether the tool `name` changes a file.
fn changes(name: &str) -> bool {
    [EDITS, WRITES].contains(&name)
}

/// The file that is meant, and what of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub path: String,
    lines: Option<(u32, u32)>,
    /// What was written there: the lines that hold it now are meant.
    text: Option<String>,
}

impl From<Spot> for Named {
    fn from(spot: Spot) -> Self {
        Self {
            path: spot.path,
            lines: spot.lines,
            text: None,
        }
    }
}

impl Named {
    /// The file a call of `tool` is about; none where that is no text of the project's.
    pub fn by(tool: &str, arguments: &str) -> Option<Self> {
        if tool != READS && !changes(tool) {
            return None;
        }
        let path = field_of(arguments, "path").filter(|path| !path.trim().is_empty())?;
        if path.starts_with(SKILL) || images::is_image_name(&path) {
            return None;
        }
        let number = |key: &str| {
            let said: Value = serde_json::from_str(arguments).ok()?;
            u32::try_from(said.get(key)?.as_u64()?).ok()
        };
        let lines = (tool == READS)
            .then(|| {
                let from = number("offset")?.max(1);
                let many = number("limit")?.max(1);
                Some((from, from.saturating_add(many - 1)))
            })
            .flatten();
        let text = (tool == EDITS)
            .then(|| field_of(arguments, "new_string"))
            .flatten()
            .filter(|text| !text.trim().is_empty())
            .map(|text| text.chars().take(SOUGHT).collect());
        Some(Self { path, lines, text })
    }
}

/// A skill's file lies with the skill.
const SKILL: &str = "skill:";

/// A file as it was read, ready to be drawn.
pub struct Read {
    named: Named,
    pub page: Page,
    /// All of it, to be copied.
    pub text: SharedString,
    /// The lines that are meant, as far as it has them.
    pub lines: Option<(u32, u32)>,
    pub rows: Arc<[DiffRow]>,
}

impl Read {
    /// Reads what is `named`, of a session that works in `cwd` and in the `folders` beside it. It may take a while.
    ///
    /// # Errors
    ///
    /// Why it is not shown.
    pub fn new(named: Named, cwd: &Path, folders: &Folders) -> Result<Self, Unread> {
        let mut page = Page::open(&named.path, cwd, folders)?;
        let rows = rows(&page.text, highlight::language_of(&page.path));
        let last = rows.iter().rev().find_map(number).unwrap_or_default();
        let found = named.text.as_deref().and_then(|text| page.lines_of(text));
        let lines = found.or(named.lines).filter(|(from, _)| *from <= last);
        Ok(Self {
            lines: lines.map(|(from, to)| (from, to.min(last))),
            named,
            text: std::mem::take(&mut page.text).into(),
            page,
            rows,
        })
    }

    /// What it was read for: to read it again.
    pub fn named(&self) -> &Named {
        &self.named
    }

    /// The row of the first line that is meant.
    pub fn row(&self) -> Option<usize> {
        let (from, _) = self.lines?;
        self.rows.iter().position(|row| number(row) == Some(from))
    }
}

/// The number of the line that begins in `row`.
fn number(row: &DiffRow) -> Option<u32> {
    match row {
        DiffRow::Line(line) => line.new,
        _ => None,
    }
}

/// `text` as rows, a line longer than one takes in several, the first of them numbered; what draws as nothing shows.
fn rows(text: &str, language: &str) -> Arc<[DiffRow]> {
    let words = (text.len() <= COLOURED)
        .then(|| highlight::lines(text, language))
        .flatten()
        .unwrap_or_default();
    // The end of the last line begins no line.
    let lines = text.strip_suffix('\n').unwrap_or(text).split('\n');
    let mut rows = Vec::new();
    for (at, line) in lines.enumerate() {
        let number = u32::try_from(at + 1).ok();
        let line = line.strip_suffix('\r').unwrap_or(line);
        let shown = text::revealed(&line.replace('\t', TAB));
        let parts = text::pieces(&shown, MOST_CELLS);
        // As it stands in the file, where nothing in it had to be made visible: its words lie where they were found,
        // and what the owner copies has its tabs.
        if parts.len() < 2 && shown == line.replace('\t', TAB) {
            let spans: Vec<Span> = words.get(at).into_iter().flatten().map(span).collect();
            let row = DiffLine::new(Change::Same, None, number, line.to_owned()).spans(spans);
            rows.push(DiffRow::Line(row));
            continue;
        }
        for (nth, part) in parts.into_iter().enumerate() {
            let number = number.filter(|_| nth == 0);
            rows.push(DiffRow::Line(DiffLine::new(
                Change::Same,
                None,
                number,
                part,
            )));
        }
    }
    rows.into()
}

/// A word of the code as Schimmer's theme colours it.
fn span((range, kind): &Word) -> Span {
    let token = match kind {
        Kind::Attribute => Token::Attribute,
        Kind::Comment => Token::Comment,
        Kind::Constant => Token::Constant,
        Kind::Function => Token::Function,
        Kind::Keyword => Token::Keyword,
        Kind::Number => Token::Number,
        Kind::Operator => Token::Operator,
        Kind::Property => Token::Property,
        Kind::Punctuation => Token::Punctuation,
        Kind::String => Token::String,
        Kind::Tag => Token::Tag,
        Kind::Type => Token::Type,
    };
    Span::new(range.clone(), token)
}

/// The file that is open beside the conversation.
pub struct OpenFile {
    pub read: Read,
    /// Which opening it is: another file, or the same one asked for again, begins where it is meant.
    pub number: u64,
    /// Where the owner stands in it.
    pub place: DiffPlace,
    /// Why it could not be read again: what is shown is how it was.
    pub fault: Option<Unread>,
    /// The overview was not to be seen as it opened, and goes with it again.
    pub alone: bool,
}

impl OpenFile {
    pub fn new(read: Read, alone: bool) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let place = DiffPlace::new();
        if let Some(row) = read.row() {
            place.go_to(row.saturating_sub(OVER));
        }
        Self {
            read,
            number: NEXT.fetch_add(1, Ordering::Relaxed),
            place,
            fault: None,
            alone,
        }
    }

    /// Takes in what stands in the file by now; the owner stays where they are in it.
    pub fn renew(&mut self, read: Result<Read, Unread>) {
        match read {
            Ok(read) => {
                if let Some(top) = self.place.top() {
                    self.place.go_to(top.min(read.rows.len().saturating_sub(1)));
                }
                (self.read, self.fault) = (read, None);
            }
            Err(why) => self.fault = Some(why),
        }
    }

    /// The line the owner is at: the one that is meant, else the first in sight.
    pub fn line(&self) -> u32 {
        let meant = self.read.lines.map(|(from, _)| from);
        let top = self.place.top().unwrap_or_default();
        let rows = self.read.rows.get(..=top).unwrap_or_default();
        meant
            .or_else(|| rows.iter().rev().find_map(number))
            .unwrap_or(1)
    }

    /// Scrolls as `key` asks, and says whether it was one of those that do.
    pub fn scrolled_by(&self, key: &str) -> bool {
        match key {
            "up" => self.place.scroll_lines(-2.),
            "down" => self.place.scroll_lines(2.),
            "pageup" => self.place.scroll_pages(-1.),
            "pagedown" => self.place.scroll_pages(1.),
            "home" => self.place.go_to(0),
            "end" => self.place.go_to(self.read.rows.len().saturating_sub(1)),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(rows: &[DiffRow]) -> Vec<(Option<u32>, &str, usize)> {
        rows.iter()
            .map(|row| match row {
                DiffRow::Line(line) => (line.new, line.text.as_ref(), line.spans.len()),
                other => panic!("only lines: {other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_files_lines_are_numbered_and_their_words_told_apart() {
        let rows = rows("fn a() {\r\n\tb;\r\n\r\n}\n", "rs");
        let shown = shown(&rows);
        let lines: Vec<_> = shown.iter().map(|(at, line, _)| (*at, *line)).collect();
        assert_eq!(
            lines,
            [
                (Some(1), "fn a() {"),
                (Some(2), "\tb;"),
                (Some(3), ""),
                (Some(4), "}")
            ]
        );
        assert!(shown[0].2 > 0, "its words have colours");
        // What would draw as nothing shows, and one far longer than the window stands in rows of its own.
        let long = "x".repeat(MOST_CELLS + 1);
        let rows = super::rows(&format!("a\u{202e}b\n{long}\nc"), "txt");
        let shown = self::shown(&rows);
        assert!(!shown[0].1.contains('\u{202e}'));
        let numbers: Vec<_> = shown.iter().map(|(at, ..)| *at).collect();
        assert_eq!(numbers, [Some(1), Some(2), None, Some(3)]);
    }

    #[test]
    fn a_step_names_its_file_and_the_lines_it_is_about() {
        let read = Named::by(READS, r#"{"path":"a.rs","offset":10,"limit":5}"#).expect("a file");
        assert_eq!((read.path.as_str(), read.lines), ("a.rs", Some((10, 14))));
        let whole = Named::by(READS, r#"{"path":"a.rs"}"#).expect("a file");
        assert_eq!((whole.lines, whole.text), (None, None));
        let edit = r#"{"path":"a.rs","old_string":"x","new_string":"let y"}"#;
        assert_eq!(
            Named::by(EDITS, edit).and_then(|named| named.text),
            Some("let y".into())
        );
        for (tool, arguments) in [
            ("bash", r#"{"command":"cat a.rs"}"#),
            (READS, r#"{"path":"skill:x/a.md"}"#),
            (READS, r#"{"path":"a.png"}"#),
            (WRITES, "{}"),
        ] {
            assert_eq!(Named::by(tool, arguments), None, "{arguments}");
        }
    }

    #[test]
    fn what_an_edit_wrote_is_found_where_it_stands_now() {
        let folder = std::env::temp_dir().join(format!("glut-gui-file-{}", std::process::id()));
        glut::own::goes_with_the_test(&folder);
        std::fs::remove_dir_all(&folder).ok();
        std::fs::create_dir_all(&folder).expect("a folder");
        let write = |text: &str| std::fs::write(folder.join("a.rs"), text).expect("written");
        write("one\ntwo\nlet a;\nlet b;\n");
        let arguments = r#"{"path":"a.rs","old_string":"x","new_string":"let a;\nlet b;"}"#;
        let named = Named::by(EDITS, arguments).expect("a file");
        let read = |named: Named| Read::new(named, &folder, &Folders::default());
        let first = read(named.clone()).expect("read");
        assert_eq!((first.lines, first.row()), (Some((3, 4)), Some(2)));

        let mut open = OpenFile::new(first, true);
        write("two\nlet a;\nlet b;\n");
        open.renew(read(open.read.named().clone()));
        assert_eq!(open.read.lines, Some((2, 3)));
        std::fs::remove_file(folder.join("a.rs")).expect("gone");
        open.renew(read(named));
        assert_eq!(open.fault, Some(Unread::Gone));
        assert_eq!(open.read.rows.len(), 3, "it stays as it was");

        // On Windows a file's lines may end otherwise than the model writes them.
        write("two\r\nlet a;\r\nlet b;\r\n");
        let named = Named::by(EDITS, arguments).expect("a file");
        assert_eq!(read(named).expect("read").lines, Some((2, 3)));

        // Lines past the file's end are none of its.
        write("one\n");
        let far = Spot::read("a.rs:7").expect("a file");
        assert_eq!(read(far.into()).expect("read").lines, None);
        std::fs::remove_dir_all(folder).ok();
    }
}
