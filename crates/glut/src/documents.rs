//! Documents: files whose words a plugin reads (a PDF), and those the owner gave a session from outside its folders —
//! dragged in from the downloads. Glut keeps a copy of such a one in `~/.glut/documents`, named by what it holds, and
//! the model reads it as `document:<name>`. Only what the session was given opens: no name leads to a document of
//! another session, and none to its folder.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, PoisonError, RwLock};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::plugins::documents::Readers;

/// How a path begins that names a document the session was given.
pub const PREFIX: &str = "document:";
/// The folder below `~/.glut` the copies lie in.
pub const DIR: &str = "documents";
/// The largest document read.
pub const MOST_BYTES: u64 = 32 * 1024 * 1024;
/// The kinds of files a plugin may read, by their endings. Fixed here: text and code are Glut's own to read, and no
/// plugin says what else it wants.
pub const KINDS: [&str; 7] = ["pdf", "docx", "xlsx", "pptx", "odt", "ods", "epub"];
/// The longest name one goes by.
const MOST_NAME_CHARS: usize = 120;

/// The kind of document a file of this name is, `None` for any other file.
pub fn kind_of(name: &str) -> Option<&'static str> {
    let ending = Path::new(name).extension()?.to_str()?;
    KINDS
        .into_iter()
        .find(|kind| ending.eq_ignore_ascii_case(kind))
}

/// The document's name in `path`, where it names one the session was given.
pub fn named(path: &str) -> Option<&str> {
    path.trim().strip_prefix(PREFIX).map(str::trim)
}

/// Where the copies lie, below the owner's `home`.
pub fn dir(home: &Path) -> PathBuf {
    home.join(crate::providers::DIR).join(DIR)
}

/// Whether the file at `path` goes by the name Glut gives a copy.
pub fn is_copy(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.len() == 64 && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

/// A document the owner gave a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Given {
    /// What it goes by in the session: its file's name, numbered where the session has another of that name.
    pub name: String,
    /// The copy Glut keeps. Its file's name is the SHA-256 of what it holds, checked at every read.
    pub path: PathBuf,
    pub bytes: u64,
}

impl Given {
    /// The path the model reads it by.
    pub fn address(&self) -> String {
        format!("{PREFIX}{}", self.name)
    }
}

/// Keeps a copy of a document below `home`: `bytes`, as [`bytes_of`] read them, to be given to a session as `name`.
///
/// # Errors
///
/// For the owner to read: it is none of [`KINDS`], or cannot be written.
pub fn keep(home: &Path, bytes: &[u8], name: &str) -> Result<Given, String> {
    if kind_of(name).is_none() {
        return Err(format!("{name} is no document"));
    }
    let dir = dir(home);
    let kept = dir.join(hash(bytes));
    if kept.exists() {
        crate::images::renew(&kept);
    } else {
        crate::providers::make_private_dir(&dir)
            .map_err(|err| format!("{}: {err}", dir.display()))?;
        crate::providers::write_replacing(&dir, &kept, bytes, 0o600)
            .map_err(|err| format!("{}: {err}", kept.display()))?;
    }
    Ok(Given {
        name: short(name),
        path: kept,
        bytes: bytes.len() as u64,
    })
}

/// What the document at `path` holds: a plain file, through no link of that name, of at most [`MOST_BYTES`]. Blocks: it
/// may be large.
///
/// # Errors
///
/// For the owner to read.
pub fn bytes_of(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    let failed = |err: std::io::Error| format!("{}: {err}", path.display());
    let file = crate::providers::open_no_follow(path).map_err(failed)?;
    if !file.metadata().map_err(failed)?.is_file() {
        return Err(format!("{} is no file", path.display()));
    }
    let mut bytes = Vec::new();
    file.take(MOST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    if bytes.len() as u64 > MOST_BYTES {
        return Err(format!(
            "{} is larger than {} MB",
            path.display(),
            MOST_BYTES / (1024 * 1024)
        ));
    }
    Ok(bytes)
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// `name` as one plain line of at most [`MOST_NAME_CHARS`], its ending kept.
fn short(name: &str) -> String {
    let name = crate::permissions::printable(name).replace(['/', '\\', '"'], " ");
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let (stem, ending) = name.rsplit_once('.').unwrap_or((&name, ""));
    let room = MOST_NAME_CHARS.saturating_sub(ending.chars().count() + 1);
    if stem.chars().count() <= room {
        return name;
    }
    let stem: String = stem.chars().take(room - 1).collect();
    format!("{}….{ending}", stem.trim_end())
}

/// The documents a session was given and what reads them, shared by everything of it: one given while it runs counts at
/// the next call.
#[derive(Debug, Clone, Default)]
pub struct Documents {
    given: Arc<RwLock<Vec<Given>>>,
    readers: Arc<OnceLock<Arc<Readers>>>,
}

impl Documents {
    /// What reads documents in this session, plugins all; none where no plugin does.
    pub fn readers(&self) -> Option<&Arc<Readers>> {
        self.readers.get()
    }

    /// Sets what reads them, once: a second word on it is not heard, for the model was told of the first.
    pub fn read_by(&self, readers: Arc<Readers>) {
        let _ = self.readers.set(readers);
    }

    /// Those there are, in the order they came.
    pub fn list(&self) -> Vec<Given> {
        self.given
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Those a kept session had, in place of the ones here.
    pub fn set(&self, given: Vec<Given>) {
        *self.given.write().unwrap_or_else(PoisonError::into_inner) = given;
    }

    /// Gives the session `given`, and says what it goes by there: what it has under that name already keeps it, and
    /// another file of the name gets a number.
    pub fn add(&self, mut given: Given) -> Given {
        let mut list = self.given.write().unwrap_or_else(PoisonError::into_inner);
        let name = given.name.clone();
        let mut number = 1;
        while let Some(had) = find(&list, &given.name) {
            if had.path.file_name() == given.path.file_name() {
                return had.clone();
            }
            number += 1;
            given.name = match name.rsplit_once('.') {
                Some((stem, ending)) => format!("{stem} ({number}).{ending}"),
                None => format!("{name} ({number})"),
            };
        }
        list.push(given.clone());
        given
    }

    /// What the document `name` holds.
    ///
    /// # Errors
    ///
    /// For the model to read: the session has none of that name — then those it has are named —, or its copy is gone or
    /// no longer what was given.
    pub fn read(&self, name: &str) -> Result<Vec<u8>, String> {
        let list = self.list();
        let Some(given) = find(&list, name) else {
            let known: Vec<String> = list.iter().map(Given::address).collect();
            return Err(match known.is_empty() {
                true => "the user gave this session no document".to_owned(),
                false => format!(
                    "the user gave this session no document {name:?}; it has {}",
                    known.join(", ")
                ),
            });
        };
        let gone = || {
            format!(
                "Glut's copy of {} is gone: the user can give it again",
                given.name
            )
        };
        let bytes = bytes_of(&given.path).map_err(|_| gone())?;
        let named = given.path.file_name().and_then(|name| name.to_str());
        match named == Some(hash(&bytes).as_str()) {
            true => Ok(bytes),
            false => Err(gone()),
        }
    }
}

fn find<'a>(list: &'a [Given], name: &str) -> Option<&'a Given> {
    let name = crate::sandbox::folded(name.trim());
    list.iter()
        .find(|given| crate::sandbox::folded(&given.name) == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(tag: &str) -> PathBuf {
        let name = format!("glut-documents-{tag}-{}", std::process::id());
        let home = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        home
    }

    fn kept(home: &Path, file: &Path) -> Result<Given, String> {
        let name = file.file_name().unwrap().to_string_lossy();
        keep(home, &bytes_of(file)?, &name)
    }

    #[test]
    fn a_kind_is_told_by_the_ending_and_code_is_none() {
        assert_eq!(kind_of("a/Bill.PDF"), Some("pdf"));
        for none in ["a.rs", "a.md", "pdf", ".env", "a.pdf.txt", "a.png"] {
            assert_eq!(kind_of(none), None, "{none}");
        }
        assert_eq!(named("document: Bill.pdf"), Some("Bill.pdf"));
        assert_eq!(named("docs/Bill.pdf"), None);
    }

    #[test]
    fn a_document_is_read_by_its_name_and_only_where_it_was_given() {
        let home = home("given");
        let file = home.join("Bill März.pdf");
        std::fs::write(&file, "one").unwrap();
        let documents = Documents::default();
        assert!(documents.read("Bill März.pdf").is_err());
        let given = documents.add(kept(&home, &file).unwrap());
        assert_eq!(given.address(), "document:Bill März.pdf");
        assert_eq!(documents.read("bill märz.pdf").unwrap(), b"one");

        // The same again is the same; another of that name gets a number.
        assert_eq!(documents.add(kept(&home, &file).unwrap()), given);
        std::fs::write(&file, "two").unwrap();
        let other = documents.add(kept(&home, &file).unwrap());
        assert_eq!(other.name, "Bill März (2).pdf");
        assert_eq!(documents.read("Bill März.pdf").unwrap(), b"one");
        assert_eq!(documents.read(&other.name).unwrap(), b"two");
        let why = documents.read("Letter.pdf").unwrap_err();
        assert!(why.contains("document:Bill März (2).pdf"), "{why}");
        assert!(Documents::default().read(&other.name).is_err());

        // Another file in the copy's place is not what was given.
        std::fs::write(&given.path, "three").unwrap();
        assert!(documents.read("Bill März.pdf").is_err());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn what_is_no_document_or_no_plain_file_is_not_kept() {
        let home = home("refused");
        std::fs::write(home.join("key.pem"), "x").unwrap();
        assert!(kept(&home, &home.join("key.pem")).is_err());
        assert!(kept(&home, &home.join("none.pdf")).is_err());
        std::fs::create_dir(home.join("folder.pdf")).unwrap();
        assert!(kept(&home, &home.join("folder.pdf")).is_err());
        assert!(!dir(&home).exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_name_is_one_short_line_that_keeps_its_ending() {
        assert_eq!(short("a\n\"b\"/c.pdf"), "a b c.pdf");
        let long = short(&format!("{}.pdf", "x".repeat(300)));
        assert_eq!(long.chars().count(), MOST_NAME_CHARS);
        assert!(long.ends_with("….pdf"));
    }
}
