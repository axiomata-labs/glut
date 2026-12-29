//! Plugins that read documents (glut-notes/plans/pdf-bauplan.md): a PDF's pages as words, and one that is a scan as a
//! picture. Glut reads the file itself, through its guard; the plugin gets its bytes and hands back what they say.
//! What it hands back is a stranger's text and a stranger's pixels: bounded here, masked and quoted by the loop as
//! every tool's result is.

use std::sync::Arc;

use std::cell::Cell;
use std::sync::{Mutex, PoisonError};

use axiomata_plugin::manifest::STORAGE;
use axiomata_plugin::wasmtime::component::{ComponentNamedList, ComponentType, Lift, Lower};

use super::{COMMAND, FILES, Plugins, Session, TOOL, plain, short};
use crate::documents::{KINDS, MOST_BYTES};

/// The right to give pictures of a document's parts into the conversation.
pub const PICTURES: &str = "pictures";
/// The hooks that say what a document is, read its words and show a part of it.
pub const OPEN_HOOK: &str = "open-document";
pub const READ_HOOK: &str = "read-document";
pub const SHOW_HOOK: &str = "show-part";
/// How the right to read a kind of document begins: `read-pdf`. One for each, so the owner sees before they install a
/// plugin which files it gets, and an update that wants another kind asks them.
const READ_RIGHT: &str = "read-";

/// What a plugin that reads documents may not hold beside: what it read could be kept, or come out elsewhere.
const NOT_BESIDE: [&str; 4] = [STORAGE, TOOL, COMMAND, FILES];

/// The most entries of a table of contents, and the longest words of one, of a title and of a part's name.
const MOST_ENTRIES: usize = 500;
const MOST_NAME_CHARS: usize = 200;
/// The most parts a document may have.
const MOST_PARTS: u32 = 10_000;
/// The longest side of a picture asked for, in points: what a model is sent at most.
const LONG_SIDE: u32 = crate::images::LONG_SIDE;

/// The right to read documents of `kind`.
pub fn read_right(kind: &str) -> String {
    format!("{READ_RIGHT}{kind}")
}

/// The kind of document the right `right` opens, `None` for any other right.
pub fn kind_read(right: &str) -> Option<&'static str> {
    let kind = right.strip_prefix(READ_RIGHT)?;
    KINDS.into_iter().find(|known| *known == kind)
}

/// Every right to read a kind of document.
pub(super) fn read_rights() -> impl Iterator<Item = String> {
    KINDS.into_iter().map(read_right)
}

/// What a document is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(enum)]
#[component(wasmtime_crate = axiomata_plugin::wasmtime)]
#[repr(u8)]
pub enum PartKind {
    #[component(name = "page")]
    Page,
    #[component(name = "slide")]
    Slide,
    #[component(name = "sheet")]
    Sheet,
    #[component(name = "chapter")]
    Chapter,
    #[component(name = "section")]
    Section,
}

impl PartKind {
    /// As the model is told of one.
    pub fn word(self) -> &'static str {
        match self {
            Self::Page => "page",
            Self::Slide => "slide",
            Self::Sheet => "sheet",
            Self::Chapter => "chapter",
            Self::Section => "section",
        }
    }
}

/// An entry of a document's own table of contents.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
#[component(wasmtime_crate = axiomata_plugin::wasmtime)]
pub struct Entry {
    pub name: String,
    /// The part it leads to, from one.
    pub part: u32,
    /// How deep it lies, from one.
    pub level: u8,
}

/// What a document is.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
#[component(wasmtime_crate = axiomata_plugin::wasmtime)]
pub struct Document {
    /// Empty where it says none.
    pub title: String,
    pub kind: PartKind,
    pub parts: u32,
    pub contents: Vec<Entry>,
}

/// Why a document cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(variant)]
#[component(wasmtime_crate = axiomata_plugin::wasmtime)]
enum Unreadable {
    #[component(name = "locked")]
    Locked,
    #[component(name = "broken")]
    Broken(String),
    #[component(name = "unknown")]
    Unknown(String),
}

/// Where to read on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, ComponentType, Lift, Lower)]
#[component(record)]
#[component(wasmtime_crate = axiomata_plugin::wasmtime)]
pub struct Place {
    /// A part, from one.
    pub part: u32,
    /// How many characters of it were read already.
    pub after: u32,
}

/// The words of a part, or as many as there was room for.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
#[component(wasmtime_crate = axiomata_plugin::wasmtime)]
pub struct Piece {
    pub part: u32,
    /// What the part is called; empty where it has no name.
    pub name: String,
    pub text: String,
    /// Hardly any words, and it shows something: a scan, a drawing.
    pub scanned: bool,
    /// Words, and it shows something they do not tell.
    pub drawn: bool,
    /// How many characters of the part's text nobody sees who looks at it, the space between words left out.
    pub hidden: u32,
}

/// Consecutive pieces, and where it goes on.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
#[component(wasmtime_crate = axiomata_plugin::wasmtime)]
pub struct Stretch {
    pub pieces: Vec<Piece>,
    pub next: Option<Place>,
}

/// A part as it looks, as the plugin hands it over.
#[derive(Debug, Clone, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
#[component(wasmtime_crate = axiomata_plugin::wasmtime)]
struct Picture {
    width: u32,
    height: u32,
    points: Vec<u8>,
}

/// Why a reader did not answer: what is wrong with the file, or that the plugin came to nothing — then a smaller ask
/// may.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// It asks for a password.
    Locked,
    /// It is damaged or of a sort the plugin does not read: the plugin's words, one short line.
    Unreadable(String),
    /// The plugin ran out of time or memory, failed, or answered what cannot be: why, one short line.
    Failed(String),
}

impl From<Unreadable> for Trouble {
    fn from(why: Unreadable) -> Self {
        match why {
            Unreadable::Locked => Self::Locked,
            Unreadable::Broken(why) | Unreadable::Unknown(why) => Self::Unreadable(short(&why)),
        }
    }
}

/// Who reads the documents of one kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reader {
    /// The kind, by its ending: `pdf`.
    pub kind: &'static str,
    /// The plugin's id.
    pub plugin: String,
}

/// Every kind of document an enabled plugin reads, and a line for each one left out and why: of two plugins that read
/// the same, the first by its id does.
pub fn readers(plugins: &Plugins) -> (Vec<Reader>, Vec<String>) {
    let mut readers: Vec<Reader> = Vec::new();
    let mut left_out = Vec::new();
    for id in plugins.providing(READ_HOOK) {
        let granted = match granted(plugins, &id) {
            Ok(granted) => granted,
            Err(why) => {
                left_out.push(format!("{id}: {why}"));
                continue;
            }
        };
        for kind in granted.iter().filter_map(|right| kind_read(right)) {
            match readers.iter().find(|had| had.kind == kind) {
                Some(other) => {
                    left_out.push(format!("{id}: {kind} files are read by {}", other.plugin));
                }
                None => readers.push(Reader {
                    kind,
                    plugin: id.clone(),
                }),
            }
        }
    }
    (readers, left_out)
}

/// The rights `id` holds now, read from its state on disk — or why it reads nothing.
fn granted(plugins: &Plugins, id: &str) -> Result<Vec<String>, String> {
    let installed = plugins
        .installed(id)
        .map_err(|err| short(&err.to_string()))?;
    let provides = |hook: &str| installed.manifest.provides.iter().any(|had| had == hook);
    if !installed.state.enabled {
        return Ok(Vec::new());
    }
    if !provides(OPEN_HOOK) || !provides(READ_HOOK) {
        return Err(format!(
            "it reads documents only with {OPEN_HOOK} and {READ_HOOK}"
        ));
    }
    let granted = installed.state.granted;
    let reads = granted.iter().any(|right| kind_read(right).is_some());
    let beside = |right: &&str| granted.iter().any(|had| had == right);
    match NOT_BESIDE.iter().find(|right| beside(right)) {
        Some(right) if reads => Err(format!(
            "it reads no document while it has the right {right}: what it read could be kept or come out elsewhere"
        )),
        _ => Ok(granted),
    }
}

impl Reader {
    /// What the document in `bytes` is. Blocks for up to the plugin's time limit, as the others do.
    ///
    /// # Errors
    ///
    /// Why it cannot be read.
    pub fn open(&self, plugins: &Arc<Plugins>, bytes: &Arc<Vec<u8>>) -> Result<Document, Trouble> {
        let mut document: Document = self.call(plugins, OPEN_HOOK, bytes, ())?;
        if document.parts > MOST_PARTS {
            return Err(Trouble::Unreadable(format!(
                "it has {} {}s, more than the {MOST_PARTS} Glut reads",
                document.parts,
                document.kind.word()
            )));
        }
        document.title = line(&document.title);
        document.contents.truncate(MOST_ENTRIES);
        document
            .contents
            .retain(|entry| (1..=document.parts).contains(&entry.part));
        for entry in &mut document.contents {
            entry.name = line(&entry.name);
        }
        Ok(document)
    }

    /// The words of the document in `bytes`, from `at` up to the end of the part `last`, in at most `most` characters.
    ///
    /// # Errors
    ///
    /// Why they cannot be read. After [`Trouble::Failed`] fewer may be.
    pub fn read(
        &self,
        plugins: &Arc<Plugins>,
        bytes: &Arc<Vec<u8>>,
        at: Place,
        last: u32,
        most: u32,
    ) -> Result<Stretch, Trouble> {
        let mut stretch: Stretch = self.call(plugins, READ_HOOK, bytes, (at, last, most))?;
        let chars: usize = stretch
            .pieces
            .iter()
            .map(|piece| piece.text.chars().count())
            .sum();
        if chars > most as usize {
            return Err(Trouble::Failed(format!(
                "it answered {chars} characters where {most} were asked for"
            )));
        }
        // In order, from where it was asked, and further on each time: else a document would never end.
        let mut parts = stretch.pieces.iter().map(|piece| piece.part);
        let in_order = parts.next().is_none_or(|first| first == at.part)
            && stretch
                .pieces
                .windows(2)
                .all(|two| two[0].part.checked_add(1) == Some(two[1].part));
        let too_far = stretch.pieces.iter().any(|piece| piece.part > last);
        if !in_order || too_far || stretch.next.is_some_and(|next| next <= at) {
            return Err(Trouble::Failed("its parts are out of order".into()));
        }
        for piece in &mut stretch.pieces {
            piece.name = line(&piece.name);
            piece.text = plain(&piece.text);
        }
        Ok(stretch)
    }

    /// The part `part` as a picture, a PNG Glut writes itself: no decoder of Glut's reads what a stranger encoded.
    ///
    /// # Errors
    ///
    /// Why there is none: the plugin may not show any, too.
    pub fn show(
        &self,
        plugins: &Arc<Plugins>,
        bytes: &Arc<Vec<u8>>,
        part: u32,
    ) -> Result<Vec<u8>, Trouble> {
        if !self.shows(plugins) {
            return Err(Trouble::Failed(format!(
                "the plugin {} has not the right {PICTURES}",
                self.plugin
            )));
        }
        let picture: Picture = self.call(plugins, SHOW_HOOK, bytes, (part, LONG_SIDE))?;
        let sides = [picture.width, picture.height];
        let points = u64::from(picture.width) * u64::from(picture.height) * 3;
        if sides.iter().any(|side| !(1..=LONG_SIDE).contains(side))
            || points != picture.points.len() as u64
        {
            return Err(Trouble::Failed("its picture is of no size it says".into()));
        }
        crate::images::png_of_points(picture.width, picture.height, picture.points)
            .map_err(Trouble::Failed)
    }

    /// Whether the plugin may give pictures now, and can.
    pub fn shows(&self, plugins: &Plugins) -> bool {
        plugins.installed(&self.plugin).is_ok_and(|installed| {
            installed.state.enabled
                && installed
                    .state
                    .granted
                    .iter()
                    .any(|right| right == PICTURES)
                && installed
                    .manifest
                    .provides
                    .iter()
                    .any(|hook| hook == SHOW_HOOK)
        })
    }

    /// Calls `hook` for the document in `bytes`. The rights are read anew from the owner's state, so one taken back
    /// holds from the next call. No session is there meanwhile: a call into Glut is refused.
    fn call<More, Answer>(
        &self,
        plugins: &Arc<Plugins>,
        hook: &str,
        bytes: &Arc<Vec<u8>>,
        more: More,
    ) -> Result<Answer, Trouble>
    where
        (String, Arc<Vec<u8>>): With<More>,
        <(String, Arc<Vec<u8>>) as With<More>>::Out: ComponentNamedList + Lower + Send + Sync,
        (Result<Answer, Unreadable>,): ComponentNamedList + Lift + Send + Sync,
    {
        let right = read_right(self.kind);
        let granted = granted(plugins, &self.plugin).map_err(Trouble::Failed)?;
        if !granted.contains(&right) {
            return Err(Trouble::Failed(format!(
                "the plugin {} has not the right {right} now",
                self.plugin
            )));
        }
        if bytes.len() as u64 > MOST_BYTES {
            return Err(Trouble::Unreadable("it is too large".into()));
        }
        let _nobody = Session::nobody();
        let _unheard = Unheard::begin();
        let params = (self.kind.to_owned(), Arc::clone(bytes)).with(more);
        let (answer,) = plugins
            .call::<_, (Result<Answer, Unreadable>,)>(&self.plugin, hook, params)
            .map_err(|err| Trouble::Failed(short(&err.to_string())))?;
        answer.map_err(Trouble::from)
    }
}

/// The parameters every hook begins with, and the rest of them.
trait With<More> {
    type Out;
    fn with(self, more: More) -> Self::Out;
}

impl<A, B> With<()> for (A, B) {
    type Out = (A, B);
    fn with(self, (): ()) -> Self::Out {
        self
    }
}

impl<A, B, C, D> With<(C, D)> for (A, B) {
    type Out = (A, B, C, D);
    fn with(self, (c, d): (C, D)) -> Self::Out {
        (self.0, self.1, c, d)
    }
}

impl<A, B, C, D, E> With<(C, D, E)> for (A, B) {
    type Out = (A, B, C, D, E);
    fn with(self, (c, d, e): (C, D, E)) -> Self::Out {
        (self.0, self.1, c, d, e)
    }
}

thread_local! {
    /// Whether a plugin reads a document on this thread: a call is synchronous, and so is what it logs.
    static READS: Cell<bool> = const { Cell::new(false) };
}

/// While it lives, what a plugin logs on this thread is dropped: it could be the document's own words, and the log is
/// everybody's.
struct Unheard;

impl Unheard {
    fn begin() -> Self {
        READS.set(true);
        Unheard
    }
}

impl Drop for Unheard {
    fn drop(&mut self) {
        READS.set(false);
    }
}

/// Whether what a plugin logs on this thread now is to be dropped.
pub(super) fn is_unheard() -> bool {
    READS.get()
}

/// How many documents a session remembers what they are.
const MOST_KNOWN: usize = 16;

/// What reads the documents of a session: fixed as it begins, for the whole of it, as its tools are.
pub struct Readers {
    plugins: Arc<Plugins>,
    all: Vec<Reader>,
    /// What the latest documents are, by the hash of their bytes: every read of a page asks it.
    known: Mutex<Vec<([u8; 32], Document)>>,
}

impl std::fmt::Debug for Readers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Readers").field(&self.all).finish()
    }
}

/// A document at hand: who reads it, and its bytes.
pub struct Opened<'a> {
    readers: &'a Readers,
    reader: &'a Reader,
    bytes: Arc<Vec<u8>>,
    pub document: Document,
}

impl Readers {
    /// The readers among `plugins`, `None` where none reads documents, and a line for each one left out.
    pub fn of(plugins: Arc<Plugins>) -> (Option<Self>, Vec<String>) {
        let (all, left_out) = readers(&plugins);
        let readers = (!all.is_empty()).then(|| Readers {
            plugins,
            all,
            known: Mutex::default(),
        });
        (readers, left_out)
    }

    /// The kinds of documents read here.
    pub fn kinds(&self) -> impl Iterator<Item = &'static str> {
        self.all.iter().map(|reader| reader.kind)
    }

    /// Who reads documents of `kind`.
    pub fn of_kind(&self, kind: &str) -> Option<&Reader> {
        self.all.iter().find(|reader| reader.kind == kind)
    }

    /// Opens the document in `bytes` with `reader`, one of these.
    ///
    /// # Errors
    ///
    /// Why it cannot be read.
    pub fn open<'a>(&'a self, reader: &'a Reader, bytes: Vec<u8>) -> Result<Opened<'a>, Trouble> {
        use sha2::Digest as _;
        let hash: [u8; 32] = sha2::Sha256::digest(&bytes).into();
        let bytes = Arc::new(bytes);
        let known = || self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let had = known().iter().find(|(of, _)| *of == hash).cloned();
        let document = match had {
            Some((_, document)) => document,
            None => {
                let document = reader.open(&self.plugins, &bytes)?;
                let mut known = known();
                if known.len() >= MOST_KNOWN {
                    known.remove(0);
                }
                known.push((hash, document.clone()));
                document
            }
        };
        Ok(Opened {
            readers: self,
            reader,
            bytes,
            document,
        })
    }
}

impl Opened<'_> {
    /// [`Reader::read`] of this document.
    ///
    /// # Errors
    ///
    /// As there.
    pub fn read(&self, at: Place, last: u32, most: u32) -> Result<Stretch, Trouble> {
        self.reader
            .read(&self.readers.plugins, &self.bytes, at, last, most)
    }

    /// [`Reader::show`] of this document.
    ///
    /// # Errors
    ///
    /// As there.
    pub fn show(&self, part: u32) -> Result<Vec<u8>, Trouble> {
        self.reader.show(&self.readers.plugins, &self.bytes, part)
    }

    /// Whether pictures of its parts can be had now.
    pub fn shows(&self) -> bool {
        self.reader.shows(&self.readers.plugins)
    }

    /// Its bytes again, once it was looked at.
    pub fn into_bytes(self) -> Vec<u8> {
        Arc::unwrap_or_clone(self.bytes)
    }

    /// Its bytes, for a mark nothing in them can know.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// `text` as one line of at most [`MOST_NAME_CHARS`].
fn line(text: &str) -> String {
    let text = crate::permissions::printable(text);
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match words.char_indices().nth(MOST_NAME_CHARS) {
        Some((cut, _)) => format!("{}…", &words[..cut]),
        None => words,
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::super::testing::{opened, scratch, sha256};
    use super::*;

    /// The plugin that reads (`tests/reader.wasm`, built by `tests/reader/build.sh`).
    const READER: &[u8] = include_bytes!("../../tests/reader.wasm");

    /// The reading plugin installed as each of `ids`, with `rights`.
    pub(crate) fn reading(tag: &str, ids: &[&str], rights: &[&str]) -> Arc<Plugins> {
        let dir = scratch(tag);
        let plugins = opened(&dir);
        for id in ids {
            install(&plugins, &dir, id, rights);
        }
        Arc::new(plugins)
    }

    /// Installs the reading plugin among `plugins` as `id`, from a release folder made in `dir`.
    pub(super) fn install(plugins: &Plugins, dir: &std::path::Path, id: &str, rights: &[&str]) {
        let release = dir.join(format!("release-{id}"));
        std::fs::create_dir_all(&release).unwrap();
        let manifest = serde_json::json!({
            "id": id, "name": id, "version": "0.1.0", "app": "glut", "interface": "0.1.2",
            "description": "Reads for Glut's tests", "author": "Axiomata",
            "rights": rights, "provides": [OPEN_HOOK, READ_HOOK, SHOW_HOOK], "sha256": sha256(READER),
        });
        std::fs::write(release.join("plugin.json"), manifest.to_string()).unwrap();
        std::fs::write(release.join("plugin.wasm"), READER).unwrap();
        let offer = plugins
            .fetch(&release.display().to_string())
            .expect("fetched");
        plugins.install(offer).expect("installed");
    }
}

#[cfg(test)]
mod tests {
    use super::super::testing::scratch;
    use super::testing::{install, reading};
    use super::*;

    fn pdf(plugin: &str) -> Reader {
        Reader {
            kind: "pdf",
            plugin: plugin.into(),
        }
    }

    fn bytes(text: &str) -> Arc<Vec<u8>> {
        Arc::new(text.as_bytes().to_vec())
    }

    const START: Place = Place { part: 1, after: 0 };

    #[test]
    fn a_document_is_opened_read_and_shown() {
        let plugins = reading("reads", &["first"], &["read-pdf", PICTURES]);
        let (readers, left_out) = readers(&plugins);
        assert_eq!(
            (&readers[..], &left_out[..]),
            (&[pdf("first")][..], &[][..])
        );
        let text = "title: A \u{202e}bill\ncontents: One@1@1;Nowhere@9@1\nfirst\u{c}!name Two\n!hidden 3\nsecond";
        let bill = bytes(text);
        let document = readers[0].open(&plugins, &bill).unwrap();
        assert_eq!((document.title.as_str(), document.parts), ("A bill", 2));
        // An entry that leads nowhere is out.
        assert_eq!(document.contents.len(), 1);
        let stretch = readers[0].read(&plugins, &bill, START, 9, 100).unwrap();
        let said: Vec<_> = stretch
            .pieces
            .iter()
            .map(|piece| (piece.part, piece.name.as_str(), piece.text.as_str()))
            .collect();
        assert_eq!(said, [(1, "", "first"), (2, "Two", "second")]);
        assert_eq!((stretch.pieces[1].hidden, stretch.next), (3, None));
        let png = readers[0].show(&plugins, &bill, 2).unwrap();
        assert_eq!(
            crate::images::dimensions(&png),
            Some((LONG_SIDE / 2, LONG_SIDE))
        );
    }

    #[test]
    fn what_cannot_be_read_says_why_and_an_answer_that_cannot_be_is_none() {
        let plugins = reading("trouble", &["first"], &["read-pdf", PICTURES]);
        let first = pdf("first");
        let open = |text: &str| first.open(&plugins, &bytes(text)).unwrap_err();
        assert_eq!(open("locked"), Trouble::Locked);
        assert_eq!(
            open("broken"),
            Trouble::Unreadable("no end in sight".into())
        );
        assert_eq!(open("unknown"), Trouble::Unreadable("version 9".into()));
        let read = |text: &str| first.read(&plugins, &bytes(text), START, 9, 100);
        for text in ["backwards", "too much", "!never\nx"] {
            let why = read(text).unwrap_err();
            assert!(matches!(why, Trouble::Failed(_)), "{text}: {why:?}");
        }
        let why = first.show(&plugins, &bytes("flat"), 1).unwrap_err();
        assert_eq!(
            why,
            Trouble::Failed("its picture is of no size it says".into())
        );
        let many = "\u{c}".repeat(MOST_PARTS as usize + 1);
        assert!(matches!(open(&many), Trouble::Unreadable(_)));
    }

    #[test]
    fn a_right_taken_back_holds_from_the_next_call_and_one_beside_shuts_it_out() {
        let plugins = reading("rights", &["zeta", "alpha"], &["read-pdf", PICTURES]);
        let (all, left_out) = readers(&plugins);
        assert_eq!(all, [pdf("alpha")]);
        assert_eq!(left_out, ["zeta: pdf files are read by alpha"]);
        let bill = bytes("x");
        assert!(all[0].shows(&plugins));
        plugins.set_right("alpha", PICTURES, false).unwrap();
        assert!(!all[0].shows(&plugins) && all[0].show(&plugins, &bill, 1).is_err());
        plugins.set_right("alpha", "read-pdf", false).unwrap();
        assert!(all[0].open(&plugins, &bill).is_err());
        assert_eq!(readers(&plugins).0, [pdf("zeta")]);

        for right in NOT_BESIDE {
            let plugins = reading(&format!("beside-{right}"), &["first"], &["read-pdf", right]);
            let (all, left_out) = readers(&plugins);
            assert!(
                all.is_empty() && left_out[0].contains(right),
                "{left_out:?}"
            );
            assert!(pdf("first").open(&plugins, &bill).is_err());
        }
        // A kind it did not ask for.
        let words = Reader {
            kind: "docx",
            plugin: "zeta".into(),
        };
        assert!(words.open(&plugins, &bill).is_err());
    }

    #[test]
    fn what_a_plugin_logs_while_it_reads_is_heard_by_nobody() {
        let heard = Arc::new(Mutex::new(Vec::new()));
        let hears = Arc::clone(&heard);
        let log: super::super::LogSink =
            Arc::new(move |_, _, line| hears.lock().unwrap().push(line.to_owned()));
        let dir = scratch("log");
        let plugins = super::super::open(dir.join("plugins"), "de", log).unwrap();
        install(&plugins, &dir, "first", &["read-pdf"]);
        let plugins = Arc::new(plugins);
        pdf("first").open(&plugins, &bytes("a secret")).unwrap();
        assert!(heard.lock().unwrap().is_empty());
        // The same words are heard where nothing is read for the owner: the log listens.
        let params = ("pdf".to_owned(), b"a secret".to_vec());
        plugins
            .call::<_, (Result<Document, Unreadable>,)>("first", OPEN_HOOK, params)
            .unwrap()
            .0
            .unwrap();
        assert_eq!(*heard.lock().unwrap(), ["a secret"]);
    }
}
