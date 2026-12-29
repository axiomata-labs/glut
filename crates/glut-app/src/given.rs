//! A document the owner gives the field — dropped on it, pasted, picked — on its way into the message: Glut looks at it
//! right away, says what it is, and gives the session a copy where its own folders do not hold it. The model gets no
//! more than its name; what it says, `read_file` reads (`glut::documents`).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::time::Duration;

use glut::documents::{self, Documents, Given};
use glut::plugins::documents::{PartKind, Place, Trouble};

use crate::pasted;
use crate::session::{Parts, within};
use crate::text::{self, Tone};
use crate::texts::t;

/// The plugins of Glut's own that read documents, and the kind each reads: where none is installed, the owner is told
/// of it.
const OWN_READERS: [(&str, &str); 1] = [("pdf", "axiomata-labs/glut-pdf")];
/// The longest a picture or a document may take to be read before the owner is told so: a disk that is not there
/// answers nobody, and no message waits for it for ever.
pub const READING_MOST: Duration = Duration::from_secs(20);
/// The first parts looked at to tell a scan: a book's cover is a picture, its pages are not.
const LOOKED_AT: u32 = 3;
/// The most characters read of them for that: a scan's pages have hardly any.
const FEW_WORDS: u32 = 1_000;

/// A document taken in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    /// How the message names it, a space after it.
    pub mention: String,
    /// Its file's name, clean.
    pub name: String,
    pub found: Found,
    /// The copy Glut made for the session, which has it once the owner still wants it ([`Self::given_to`]).
    copy: Option<Given>,
}

/// What Glut found, looking at it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// It can be read: how many of which parts it has, and whether they are pictures without words.
    Parts {
        kind: PartKind,
        count: u32,
        scan: Option<Scan>,
    },
    /// It asks for a password.
    Locked,
    /// It cannot be read: why.
    Unreadable(String),
    /// No plugin reads this kind.
    NoReader(&'static str),
    /// The owner's rules shut out the plugin that would.
    ShutOut(String),
}

/// Who sees what a scan shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scan {
    /// The model does.
    Seen,
    /// Glut does not know whether the model sees images, and shows it none.
    Unknown,
    /// The model sees no images.
    Unseen,
    /// The plugin makes no pictures of its pages.
    Unshown,
}

/// Takes in the document at `path` for the session of `parts`, whose model sees `images` or not, and copies one its
/// folders do not hold where it can be read at all; [`Taken::given_to`] gives it to the session. Blocks: it is read
/// whole, and the plugin looks at it.
pub fn take(parts: &Parts, images: Option<bool>, path: &Path) -> Taken {
    let mut taken = Taken::unread(parts, path, "");
    let (found, bytes) = match looked(parts, images, path) {
        Ok(looked) => looked,
        Err(found) => return Taken { found, ..taken },
    };
    taken.found = found;
    if within(parts, path).is_none() {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        match documents::keep(&parts.home, &bytes, &name) {
            Ok(copy) => taken.copy = Some(copy),
            Err(why) => taken.found = Found::Unreadable(why),
        }
    }
    taken
}

/// Looks at the document at `path` as [`take`] does, for the owner alone: one they named among the session's own files.
pub fn look_at(parts: &Parts, images: Option<bool>, path: &Path) -> Taken {
    let found = looked(parts, images, path).map_or_else(|found| found, |(found, _)| found);
    Taken {
        found,
        ..Taken::unread(parts, path, "")
    }
}

/// Gives the session of `documents` those of `had`, another's, that `words` begun there name. How each is named there,
/// and how it is here, for [`renamed`]: another document may have its name already.
pub fn comes_along(words: &str, had: Vec<Given>, documents: &Documents) -> Vec<(String, String)> {
    let word = |given: &Given| pasted::word(&given.address()).trim_end().to_owned();
    let named = had.into_iter().filter(|given| {
        let word = word(given);
        words
            .match_indices(&word)
            .any(|(at, _)| ends(&words[at + word.len()..]))
    });
    let names = named.map(|given| (word(&given), word(&documents.add(given))));
    names.collect()
}

/// `text` with each of `names` as [`comes_along`] says it reads now.
pub fn renamed(text: &str, names: &[(String, String)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    // In one go: a new name may be the old one of another.
    while let Some(next) = rest.chars().next() {
        let named = names.iter().find(|(was, _)| {
            let after = rest.strip_prefix(was.as_str());
            after.is_some_and(ends)
        });
        match named {
            Some((was, is)) => {
                out.push_str(is);
                rest = &rest[was.len()..];
            }
            None => {
                out.push(next);
                rest = &rest[next.len_utf8()..];
            }
        }
    }
    out
}

/// Whether a name ends where `after` begins: `a.pdf` is not named by `a.pdf.txt`, but by the end of a sentence.
fn ends(after: &str) -> bool {
    let mut next = after.chars();
    match next.next() {
        Some('.') => !next.next().is_some_and(char::is_alphanumeric),
        Some(next) => !next.is_alphanumeric(),
        None => true,
    }
}

/// [`look`], whatever goes wrong: whoever waits for it hears of it.
fn looked(parts: &Parts, images: Option<bool>, path: &Path) -> Result<(Found, Vec<u8>), Found> {
    let looks = catch_unwind(AssertUnwindSafe(|| look(parts, images, path)));
    looks.unwrap_or_else(|_| Err(Found::Unreadable("it broke off".to_owned())))
}

/// What the document is, with its bytes — or why it cannot be read.
fn look(parts: &Parts, images: Option<bool>, path: &Path) -> Result<(Found, Vec<u8>), Found> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let kind = documents::kind_of(&name).ok_or(Found::Unreadable(String::new()))?;
    let readers = parts.tools.documents().readers();
    let (readers, reader) = readers
        .and_then(|readers| Some((readers, readers.of_kind(kind)?)))
        .ok_or(Found::NoReader(kind))?;
    if parts
        .tools
        .gate()
        .is_some_and(|gate| gate.shuts_out_plugin(&reader.plugin))
    {
        return Err(Found::ShutOut(reader.plugin.clone()));
    }
    let bytes = documents::bytes_of(path).map_err(Found::Unreadable)?;
    let opened = readers
        .open(reader, bytes)
        .map_err(|trouble| match trouble {
            Trouble::Locked => Found::Locked,
            Trouble::Unreadable(why) | Trouble::Failed(why) => Found::Unreadable(why),
        })?;
    let count = opened.document.parts;
    let (first, last) = (Place { part: 1, after: 0 }, count.min(LOOKED_AT));
    let is_scan = count > 0
        && opened.read(first, last, FEW_WORDS).is_ok_and(|some| {
            // Where it stopped before the last one there were words.
            let whole = some.next.is_none_or(|next| next.part > last);
            whole && some.pieces.iter().all(|piece| piece.scanned)
        });
    let scan = is_scan.then(|| match (opened.shows(), images) {
        (false, _) => Scan::Unshown,
        (true, Some(true)) => Scan::Seen,
        (true, Some(false)) => Scan::Unseen,
        (true, None) => Scan::Unknown,
    });
    let found = Found::Parts {
        kind: opened.document.kind,
        count,
        scan,
    };
    Ok((found, opened.into_bytes()))
}

impl Taken {
    /// The session of `parts` has the copy from here on, and the message names it by that. A document nobody waits for
    /// any more — taken back, or it took too long — never comes to this: nobody gave it.
    pub fn given_to(mut self, parts: &Parts) -> Self {
        if let Some(copy) = self.copy.take() {
            self.mention = pasted::word(&parts.tools.documents().add(copy).address());
        }
        self
    }

    /// The document at `path` where nobody can say what it is, and `why`. The message of the session of `parts` names
    /// it by its path.
    pub fn unread(parts: &Parts, path: &Path, why: &str) -> Self {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        Self {
            mention: pasted::mention(path, &parts.config.cwd),
            name: text::clean(&name),
            found: Found::Unreadable(why.to_owned()),
            copy: None,
        }
    }

    /// What the owner is told of it, and how much it wants their eye; `model` is the one that would read it.
    pub fn said(&self, model: &str) -> (String, Tone) {
        let name = &self.name;
        match &self.found {
            Found::Parts { kind, count, scan } => {
                let texts = t();
                let parts = match kind {
                    PartKind::Page => texts.document_pages,
                    PartKind::Slide => texts.document_slides,
                    PartKind::Sheet => texts.document_sheets,
                    PartKind::Chapter => texts.document_chapters,
                    PartKind::Section => texts.document_sections,
                };
                let what = format!("{name} · {}", parts.of(u64::from(*count)));
                match scan {
                    None => (what, Tone::Fine),
                    Some(Scan::Seen) => (tr!(document_scan, what = what), Tone::Fine),
                    Some(Scan::Unseen) => (
                        tr!(
                            document_scan_unseen,
                            what = what,
                            model = text::clean(model)
                        ),
                        Tone::Heed,
                    ),
                    Some(Scan::Unknown) => (
                        tr!(
                            document_scan_unknown,
                            what = what,
                            model = text::clean(model)
                        ),
                        Tone::Heed,
                    ),
                    Some(Scan::Unshown) => (tr!(document_scan_unshown, what = what), Tone::Heed),
                }
            }
            Found::Locked => (tr!(document_locked, name = name), Tone::Heed),
            Found::Unreadable(why) => {
                let why = text::clean(why);
                (
                    tr!(document_unreadable, name = name, reason = why),
                    Tone::Fault,
                )
            }
            Found::ShutOut(plugin) => (
                tr!(document_shut_out, name = name, plugin = text::clean(plugin)),
                Tone::Heed,
            ),
            Found::NoReader(kind) => {
                let own = OWN_READERS.iter().find(|(reads, _)| reads == kind);
                let says = match own {
                    Some((_, plugin)) => tr!(document_plugin, name = name, plugin = plugin),
                    None => tr!(document_no_plugin, name = name, kind = kind),
                };
                (says, Tone::Heed)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use glut::permissions::{Gate, Mode, Nobody, Rule, RuleSet};

    use super::*;
    use crate::plugins::testing::reads;

    /// A session that reads PDFs with `rights`, and a folder that is none of its own.
    fn session(tag: &str, rights: &[&str]) -> (Parts, PathBuf) {
        let (mut parts, _) = crate::session::for_tests();
        let name = format!("glut-given-{tag}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        glut::own::goes_with_the_test(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        parts.home = dir.join("home");
        parts.config.cwd = dir.join("project");
        for folder in [&parts.home, &parts.config.cwd, &dir.join("downloads")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        if !rights.is_empty() {
            reads(&parts.tools, &dir, rights);
        }
        (parts, dir.join("downloads"))
    }

    fn write(path: PathBuf, holds: &str) -> PathBuf {
        std::fs::write(&path, holds).unwrap();
        path
    }

    #[test]
    fn a_document_from_outside_is_the_sessions_and_one_in_its_folder_stays_where_it_is() {
        let (parts, downloads) = session("both", &["read-pdf"]);
        let bill = write(downloads.join("Bill March.pdf"), "one\u{c}two\u{c}three");
        let taken = take(&parts, None, &bill);
        // Whoever took it back meanwhile gave nothing.
        assert!(parts.tools.documents().list().is_empty());
        let taken = taken.given_to(&parts);
        assert_eq!(taken.mention, "\"document:Bill March.pdf\" ");
        let said = taken.said("m");
        assert_eq!(said, ("Bill March.pdf · 3 pages".to_owned(), Tone::Fine));
        let list = parts.tools.documents().list();
        assert_eq!(list.len(), 1);
        assert!(list[0].path.starts_with(documents::dir(&parts.home)));
        assert_eq!(
            parts
                .tools
                .documents()
                .read("Bill March.pdf")
                .unwrap()
                .len(),
            13
        );

        let inside = write(parts.config.cwd.join("spec.pdf"), "one");
        let taken = take(&parts, None, &inside).given_to(&parts);
        assert_eq!(taken.mention, "@spec.pdf ");
        assert_eq!(taken.said("m").0, "spec.pdf · 1 page");
        assert_eq!(parts.tools.documents().list().len(), 1);
        assert_eq!(look_at(&parts, None, &inside).said("m"), taken.said("m"));
    }

    #[test]
    fn a_message_begun_takes_the_documents_it_names_into_the_next_session() {
        let (parts, downloads) = session("along", &["read-pdf"]);
        let other = Documents::default();
        let keep = |holds: &[u8], name: &str| documents::keep(&parts.home, holds, name).unwrap();
        for (holds, name) in [
            ("one", "Bill.pdf"),
            ("two", "Bill (2).pdf"),
            ("three", "Terms.pdf"),
            ("four", "Terms.pdf.signed.pdf"),
        ] {
            let taken = take(&parts, None, &write(downloads.join(name), holds));
            assert_eq!(taken.given_to(&parts).said("m").1, Tone::Fine);
        }
        other.add(keep(b"another", "Bill.pdf"));
        let words =
            "\"document:Bill (2).pdf\" or document:Terms.pdf.signed.pdf, not document:Bill.pdf.";
        let names = comes_along(words, parts.tools.documents().list(), &other);
        assert_eq!(
            renamed(words, &names),
            "\"document:Bill (2) (2).pdf\" or document:Terms.pdf.signed.pdf, not \"document:Bill (2).pdf\"."
        );
        // One it does not name stays behind.
        assert_eq!(other.list().len(), 4);
        assert_eq!(other.read("Bill (2) (2).pdf").unwrap(), b"two");
        assert_eq!(other.read("Bill (2).pdf").unwrap(), b"one");
    }

    #[test]
    fn a_scan_is_told_by_its_pages_and_not_by_a_books_cover() {
        let (parts, downloads) = session("scan", &["read-pdf", "pictures"]);
        let scan = write(downloads.join("scan.pdf"), "!scan\n\u{c}!scan\n12");
        let said = |images| take(&parts, images, &scan).said("small");
        let seen = ("scan.pdf · 2 pages · a scan".to_owned(), Tone::Fine);
        assert_eq!(said(Some(true)), seen);
        let unknown = said(None);
        assert!(
            unknown.0.contains("does not know whether small sees"),
            "{unknown:?}"
        );
        assert_eq!(unknown.1, Tone::Heed);
        let unseen = said(Some(false));
        assert!(unseen.0.contains("small sees no images"), "{unseen:?}");
        assert_eq!(unseen.1, Tone::Heed);
        let book = write(downloads.join("book.pdf"), "!scan\n\u{c}Words.");
        assert_eq!(take(&parts, None, &book).said("m").0, "book.pdf · 2 pages");

        let (parts, _) = session("scan-unshown", &["read-pdf"]);
        let said = take(&parts, Some(true), &scan).said("m");
        assert!(said.0.contains("may not show its pages"), "{said:?}");
    }

    #[test]
    fn what_cannot_be_read_goes_by_its_path_and_says_why() {
        let (mut parts, downloads) = session("why", &["read-pdf"]);
        let named = |name: &str| pasted::mention(&downloads.join(name), &parts.config.cwd);
        for (name, holds, why) in [
            ("locked.pdf", "locked", "locked with a password"),
            ("broken.pdf", "broken", "cannot be read: no end in sight"),
            ("letter.docx", "x", "no plugin here reads docx files"),
        ] {
            let taken = take(&parts, None, &write(downloads.join(name), holds)).given_to(&parts);
            assert_eq!(taken.mention, named(name));
            let (says, tone) = taken.said("m");
            assert!(says.contains(why) && tone != Tone::Fine, "{says}");
        }
        assert!(!documents::dir(&parts.home).exists());
        assert!(parts.tools.documents().list().is_empty());

        let rules = RuleSet {
            deny: vec![Rule::parse("plugin__reader").unwrap()],
            ..RuleSet::default()
        };
        let gate = Gate::new(rules, Mode::Default, Arc::new(Nobody));
        parts.tools.set_gate(Arc::new(gate));
        let bill = write(downloads.join("bill.pdf"), "one");
        let says = take(&parts, None, &bill).said("m").0;
        assert!(
            says.contains("your rules shut out the plugin reader"),
            "{says}"
        );

        // Without a plugin the owner hears of the one there is.
        let (parts, _) = session("none", &[]);
        let taken = take(&parts, None, &bill);
        assert!(
            taken
                .said("m")
                .0
                .contains("/plugins add axiomata-labs/glut-pdf")
        );
        assert_eq!(taken.mention, pasted::mention(&bill, &parts.config.cwd));
    }
}
