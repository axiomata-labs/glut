//! A file the owner reads beside the conversation: which one is meant, by a link of the model's or by one of its steps,
//! what stands in it now, and its lines as Schimmer draws them. What the window does with it is `window/file.rs`'s.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use glut::folders::Folders;
use glut::{documents, images};
use glut_app::calls::field_of;
use glut_app::highlight::{self, Kind, Word};
use glut_app::reading::{Page, Spot, Unread};
use glut_app::text;
use gpui_kit::SharedString;
use schimmer::parts::{FilePlace, Span, Token};
use serde_json::Value;

use crate::seek::Seek;

/// A file larger than this is shown without its words told apart: it takes about a second, away from the window.
const COLOURED: usize = 512 * 1024;
/// How much of what an edit wrote is looked for in the file.
const SOUGHT: usize = 2_000;
/// The lines over those that are meant that show too.
const OVER: u32 = 4;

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
        let is_text = !images::is_image_name(&path) && documents::kind_of(&path).is_none();
        if path.starts_with(SKILL) || !is_text {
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
    /// It as it is drawn: what draws as nothing shows in it.
    pub shown: SharedString,
    /// The kinds of its words, line by line; none where they are not told apart.
    pub words: Option<Words>,
    /// The lines that are meant, as far as it has them.
    pub lines: Option<(u32, u32)>,
}

/// The kinds of a file's words, line by line.
type Words = Arc<[Arc<[Span]>]>;

impl Read {
    /// Reads what is `named`, of a session that works in `cwd` and in the `folders` beside it. It may take a while.
    ///
    /// # Errors
    ///
    /// Why it is not shown.
    pub fn new(named: Named, cwd: &Path, folders: &Folders) -> Result<Self, Unread> {
        let mut page = Page::open(&named.path, cwd, folders)?;
        // The end of the last line begins no line.
        let last = u32::try_from(page.text.lines().count()).unwrap_or(u32::MAX);
        let found = named.text.as_deref().and_then(|text| page.lines_of(text));
        let lines = found.or(named.lines).filter(|(from, _)| *from <= last);
        let words = words(&page.text, highlight::language_of(&page.path));
        let text = SharedString::from(std::mem::take(&mut page.text));
        Ok(Self {
            lines: lines.map(|(from, to)| (from, to.min(last))),
            named,
            shown: shown(&text),
            words,
            text,
            page,
        })
    }

    /// What it was read for: to read it again.
    pub fn named(&self) -> &Named {
        &self.named
    }
}

/// `text` as it is drawn: a character that draws as nothing is named.
fn shown(text: &SharedString) -> SharedString {
    let hides = |c: char| text::hides(c) || c.is_control() && c != '\t';
    if !lines(text).any(|(words, _)| words.contains(hides)) {
        return text.clone();
    }
    let mut out = String::with_capacity(text.len());
    for (words, end) in lines(text) {
        for part in words.split_inclusive('\t') {
            let word = part.trim_end_matches('\t');
            out.push_str(&text::revealed(word));
            out.push_str(&part[word.len()..]);
        }
        out.push_str(end);
    }
    out.into()
}

/// The lines of `text`, each with its end. `\r` is one before `\n` alone.
fn lines(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.split_inclusive('\n').map(|line| {
        let words = line
            .strip_suffix("\r\n")
            .or_else(|| line.strip_suffix('\n'));
        line.split_at(words.unwrap_or(line).len())
    })
}

/// The words of `text` told apart by its `language`; none where it is too large, or of a language Glut does not know. A
/// line in which something has to be made visible has none: they would stand beside their places.
fn words(text: &str, language: &str) -> Option<Words> {
    let found = (text.len() <= COLOURED)
        .then(|| highlight::lines(text, language))
        .flatten()?;
    let lines = text.lines().zip(found.iter()).map(|(line, words)| {
        let as_it_is = !line.contains(|c: char| text::hides(c) || c.is_control() && c != '\t');
        let words = words.iter().filter(|_| as_it_is);
        words.map(span).collect()
    });
    Some(lines.collect())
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
    pub place: FilePlace,
    /// Why it could not be read again: what is shown is how it was.
    pub fault: Option<Unread>,
    /// The overview was not to be seen as it opened, and goes with it again.
    pub alone: bool,
    /// What is looked for in it.
    pub seek: Option<Seek>,
}

impl OpenFile {
    pub fn new(read: Read, alone: bool) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let place = FilePlace::new();
        if let Some((line, _)) = read.lines {
            // The lines over it show too; the keys go on from the one that is meant.
            place.go_to(line.saturating_sub(OVER).max(1));
            place.reach(line);
        }
        Self {
            read,
            number: NEXT.fetch_add(1, Ordering::Relaxed),
            place,
            fault: None,
            alone,
            seek: None,
        }
    }

    /// Takes in what stands in the file by now; the owner stays where they are in it.
    pub fn renew(&mut self, read: Result<Read, Unread>) {
        match read {
            Ok(read) => {
                if let Some(seek) = &mut self.seek {
                    seek.renew(&self.read.shown, &read.shown);
                }
                (self.read, self.fault) = (read, None);
            }
            Err(why) => self.fault = Some(why),
        }
    }

    /// The line the owner is at: the one pressed, found or meant last, else the first in sight — that one too where they
    /// scrolled past the other.
    pub fn line(&self) -> u32 {
        let at = self.place.current().max(self.place.top());
        at.or(self.read.lines.map(|(from, _)| from)).unwrap_or(1)
    }

    /// Scrolls as `key` asks, and says whether it was one of those that do.
    pub fn scrolled_by(&self, key: &str) -> bool {
        match key {
            "up" => self.place.scroll_lines(-2.),
            "down" => self.place.scroll_lines(2.),
            "pageup" => self.place.scroll_pages(-1.),
            "pagedown" => self.place.scroll_pages(1.),
            "home" => self.place.go_to(1),
            // Past the end is the last.
            "end" => self.place.go_to(u32::MAX),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_words_are_told_apart_and_what_draws_as_nothing_shows() {
        let code = "fn a() {\r\n\tb;\r\n\r\n}\n";
        let words = super::words(code, "rs").expect("a language it knows");
        assert_eq!(words.len(), 4);
        assert!(!words[0].is_empty(), "its words have colours");
        assert_eq!(super::shown(&code.into()), code);
        let hidden = "a\u{202e}b\r\n\tfn c() {}\n";
        assert_eq!(super::shown(&hidden.into()), "a⟨U+202E⟩b\r\n\tfn c() {}\n");
        // A line written over the one before it, on a terminal.
        let over = "a\rb\r\r\n\r";
        let named = "a⟨U+000D⟩b⟨U+000D⟩\r\n⟨U+000D⟩";
        assert_eq!(super::shown(&over.into()), named);
        let words = super::words(hidden, "rs").expect("a language it knows");
        assert!(words[0].is_empty() && !words[1].is_empty());
        assert!(super::words("a b\n", "nothing").is_none());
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
            (READS, r#"{"path":"docs/spec.pdf","pages":"2"}"#),
            (READS, r#"{"path":"document:Bill.pdf"}"#),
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
        assert_eq!(first.lines, Some((3, 4)));

        let mut open = OpenFile::new(first, true);
        write("two\nlet a;\nlet b;\n");
        open.renew(read(open.read.named().clone()));
        assert_eq!(open.read.lines, Some((2, 3)));
        std::fs::remove_file(folder.join("a.rs")).expect("gone");
        open.renew(read(named));
        assert_eq!(open.fault, Some(Unread::Gone));
        assert_eq!(
            open.read.text, "two\nlet a;\nlet b;\n",
            "it stays as it was"
        );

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
