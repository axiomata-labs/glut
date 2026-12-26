//! A file the owner reads beside the conversation: where an answer or a step of the model's names one, and what stands
//! in it now. The words that name it are the model's, so only a text in the session's own folders is opened, through
//! their guard; nothing of it goes to the model.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use axiomata_files::{FilesError, LARGE_FILE_BYTES, LinkPolicy, Root, read_text};
use glut::folders::Folders;
use glut::{ambient, inside, paths};

/// A file, and the lines of it that are meant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    pub path: String,
    /// The first and the last of them, from 1.
    pub lines: Option<(u32, u32)>,
}

impl Spot {
    /// The file a link or a piece of code names: `src/main.rs`, with a line behind it (`:42`, `:42:7`, `:10-20`,
    /// `#L42`, `#L10-L20`), or `file:///…`. `None` for an address on the web, or of another kind.
    pub fn read(said: &str) -> Option<Self> {
        let said = decoded(said.trim());
        let said = match said.split_once("://") {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("file") => on_this_machine(rest)?,
            Some(_) => return None,
            None => &said,
        };
        let (path, lines) = match said.rsplit_once('#') {
            Some((path, place)) if marked(place).is_some() => (path, marked(place)),
            // A chapter's name.
            Some((path, place)) if !place.contains(['/', '.']) => (path, None),
            _ => numbered(said),
        };
        // `mailto:…`; a drive has one letter.
        let kind = path.split_once(':').map_or("", |(kind, _)| kind);
        let other = kind.len() > 1 && !kind.contains(['/', '\\', '.']);
        (!path.is_empty() && !other).then(|| Self {
            path: path.to_owned(),
            lines,
        })
    }
}

/// The path of a `file://` address behind its host.
fn on_this_machine(rest: &str) -> Option<&str> {
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    let path = path.starts_with('/').then_some(path)?;
    // `/C:/x`
    let drive = path[1..]
        .split_once(':')
        .is_some_and(|(at, _)| at.len() == 1);
    Some(if drive { &path[1..] } else { path })
}

/// `42`, `42-57` or `42-L57`, behind an `L` or a `:`.
fn range(said: &str) -> Option<(u32, u32)> {
    let line = |said: &str| said.parse::<u32>().ok().filter(|line| *line > 0);
    let (from, to) = said.split_once('-').unwrap_or((said, said));
    let (from, to) = (line(from)?, line(to.strip_prefix('L').unwrap_or(to))?);
    Some((from.min(to), from.max(to)))
}

/// `L42`, `L42C7`, `L10-L20`: how web pages of code name a place.
fn marked(place: &str) -> Option<(u32, u32)> {
    let place = place.strip_prefix('L')?;
    range(place).or_else(|| range(place.split_once('C')?.0))
}

/// `said` without the line and the column behind it.
fn numbered(said: &str) -> (&str, Option<(u32, u32)>) {
    let Some((before, last)) = said.rsplit_once(':') else {
        return (said, None);
    };
    let Some(lines) = range(last) else {
        return (said, None);
    };
    match before.rsplit_once(':') {
        Some((path, line)) if range(line).is_some() => (path, range(line)),
        _ => (before, Some(lines)),
    }
}

/// `said` with the signs an address writes as `%20` put back; as it is where they make no text.
fn decoded(said: &str) -> String {
    let mut out = Vec::with_capacity(said.len());
    let mut rest = said.as_bytes();
    while let [first, more @ ..] = rest {
        let sign = more
            .first_chunk::<2>()
            .filter(|_| *first == b'%')
            .and_then(|digits| str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        out.push(sign.unwrap_or(*first));
        rest = if sign.is_some() { &more[2..] } else { more };
    }
    String::from_utf8(out)
        .ok()
        .filter(|text| !text.contains('\0'))
        .unwrap_or_else(|| said.to_owned())
}

/// Why a file is not shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    /// There is none.
    Gone,
    /// It is no file in the session's folders.
    Outside,
    /// A picture, a program: no text.
    NoText,
    /// More than Glut shows.
    Large,
    /// What the system says.
    Failed(String),
}

/// A file as it stood when it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// How the owner and the model call it.
    pub path: String,
    /// Where it lies.
    pub file: PathBuf,
    pub text: String,
    stamp: Option<(SystemTime, u64)>,
}

impl Page {
    /// Reads the file `path` of a session that works in `cwd` and in the `folders` beside it.
    ///
    /// # Errors
    ///
    /// Why it is not shown.
    pub fn open(path: &str, cwd: &Path, folders: &Folders) -> Result<Self, Unread> {
        let Place {
            path,
            root,
            within,
            file,
        } = Place::of(path, cwd, folders)?;
        // Looked at before it is read: what comes in between is seen as a change.
        let stamp = stamp(&file);
        let read = read_text(&root, &within, LARGE_FILE_BYTES).map_err(|err| unread(&err))?;
        if read.content.contains('\0') {
            return Err(Unread::NoText);
        }
        Ok(Self {
            path,
            file,
            text: read.content,
            stamp,
        })
    }

    /// Where the file lies by now, for another program to open: what was read may have become a link that leads out.
    ///
    /// # Errors
    ///
    /// Why it is none of the session's any more.
    pub fn find(&self, cwd: &Path, folders: &Folders) -> Result<PathBuf, Unread> {
        Place::of(&self.path, cwd, folders).map(|place| place.file)
    }

    /// Whether another text may stand there by now.
    pub fn is_old(&self) -> bool {
        self.stamp.is_none() || stamp(&self.file) != self.stamp
    }

    /// The lines that hold `text`, the first time it stands there, whichever line ends either has.
    pub fn lines_of(&self, text: &str) -> Option<(u32, u32)> {
        let text = in_lines(text);
        let text = text.trim_matches('\n');
        let own = in_lines(&self.text);
        let at = own.find(text).filter(|_| !text.is_empty())?;
        let breaks = |text: &str| u32::try_from(text.matches('\n').count()).ok();
        let from = breaks(&own[..at])? + 1;
        Some((from, from + breaks(text)?))
    }
}

/// Whether `path` names a file in the folders of a session that works in `cwd`, as [`Page::open`] finds it.
pub fn is_there(path: &str, cwd: &Path, folders: &Folders) -> bool {
    Place::of(path, cwd, folders).is_ok_and(|place| place.file.is_file())
}

/// `text` with every line ended as on Unix.
fn in_lines(text: &str) -> Cow<'_, str> {
    if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

/// A file of the session's, found by what the model or the owner calls it.
struct Place {
    /// As the session's own steps name it.
    path: String,
    root: Root,
    /// Its path below `root`.
    within: String,
    file: PathBuf,
}

impl Place {
    fn of(path: &str, cwd: &Path, folders: &Folders) -> Result<Self, Unread> {
        let said = paths::slashed(path.trim());
        // One beside the session's may be known by a `~`.
        let path = if folders.place(&said).is_some() {
            said.into_owned()
        } else {
            let path = inside::path(&at_home(&said), cwd);
            path.trim_start_matches("./").to_owned()
        };
        let (dir, within) = match folders.place(&path) {
            Some((folder, within)) => (folder.real().to_path_buf(), within),
            None => (cwd.to_path_buf(), path.clone()),
        };
        let root = Root::dir(&dir, LinkPolicy::Contained).map_err(|err| unread(&err))?;
        let file = root.resolve(&within).map_err(|err| unread(&err))?;
        Ok(Self {
            path,
            root,
            within,
            file,
        })
    }
}

/// `path` with the owner's home for its `~`.
fn at_home(path: &str) -> String {
    match (path.strip_prefix("~/"), ambient::home()) {
        (Some(rest), Some(home)) => paths::text(&home.join(rest)),
        _ => path.to_owned(),
    }
}

fn stamp(file: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::symlink_metadata(file).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn unread(err: &FilesError) -> Unread {
    match err {
        FilesError::NotFound { .. } => Unread::Gone,
        FilesError::Io { source, .. } if source.kind() == std::io::ErrorKind::NotFound => {
            Unread::Gone
        }
        FilesError::Refused { .. } => Unread::Outside,
        FilesError::NotUtf8 { .. } => Unread::NoText,
        FilesError::TooLarge { .. } => Unread::Large,
        other => Unread::Failed(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spot(said: &str) -> Option<(String, Option<(u32, u32)>)> {
        Spot::read(said).map(|spot| (spot.path, spot.lines))
    }

    #[test]
    fn a_file_is_read_with_the_lines_behind_it() {
        for (said, path, lines) in [
            ("src/main.rs", "src/main.rs", None),
            (" src/main.rs:42 ", "src/main.rs", Some((42, 42))),
            ("src/main.rs:42:7", "src/main.rs", Some((42, 42))),
            ("src/main.rs:20-10", "src/main.rs", Some((10, 20))),
            ("src/main.rs#L42", "src/main.rs", Some((42, 42))),
            ("src/main.rs#L42C7", "src/main.rs", Some((42, 42))),
            ("src/main.rs#L10-L20", "src/main.rs", Some((10, 20))),
            ("Makefile:3", "Makefile", Some((3, 3))),
            ("docs/a%20b.md#how-to", "docs/a b.md", None),
            ("lib/c#/x.cs", "lib/c#/x.cs", None),
            ("100%.md", "100%.md", None),
            ("src/main.rs:0", "src/main.rs:0", None),
            ("file:///home/me/a.rs:3", "/home/me/a.rs", Some((3, 3))),
            ("file://localhost/C:/me/a.rs", "C:/me/a.rs", None),
            (r"C:\me\a.rs:3", r"C:\me\a.rs", Some((3, 3))),
        ] {
            assert_eq!(spot(said), Some((path.into(), lines)), "{said}");
        }
        for other in [
            "",
            "#chapter",
            "https://x.example/a.rs",
            "file://share/a.rs",
            "mailto:me@x.example",
            "javascript:alert(1)",
        ] {
            assert_eq!(spot(other), None, "{other}");
        }
    }

    #[test]
    fn only_a_text_in_the_sessions_folders_is_opened_and_known_to_be_old() {
        let home = std::env::temp_dir().join(format!("glut-app-reading-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        std::fs::remove_dir_all(&home).ok();
        let cwd = home.join("work");
        std::fs::create_dir_all(cwd.join("src")).unwrap();
        std::fs::write(cwd.join("src/a.rs"), "one\ntwo\nthree\nfour\n").unwrap();
        std::fs::write(cwd.join("tool"), b"\x7fELF\0\0").unwrap();
        std::fs::write(home.join("secret"), "mine").unwrap();
        let folders = Folders::default();
        let open = |path: &str| Page::open(path, &cwd, &folders);

        let page = open("src/a.rs").unwrap();
        assert_eq!((page.path.as_str(), page.is_old()), ("src/a.rs", false));
        assert_eq!(page.lines_of("two\nthree\n"), Some((2, 3)));
        assert_eq!(page.lines_of("five"), None);
        // By its whole path it is the same one.
        let whole = paths::text(&cwd.join("src/a.rs"));
        assert_eq!(open(&whole), Ok(page.clone()));

        assert_eq!(open("src/b.rs"), Err(Unread::Gone));
        assert_eq!(open("lib/b.rs"), Err(Unread::Gone));
        assert_eq!(open("tool"), Err(Unread::NoText));
        for outside in ["src", "../secret", &paths::text(&home.join("secret"))] {
            assert_eq!(open(outside), Err(Unread::Outside), "{outside}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(home.join("secret"), cwd.join("link")).unwrap();
            assert_eq!(open("link"), Err(Unread::Outside));
        }
        let long = "x".repeat(usize::try_from(LARGE_FILE_BYTES).unwrap() + 1);
        std::fs::write(cwd.join("long"), long).unwrap();
        assert_eq!(open("long"), Err(Unread::Large));

        std::fs::write(cwd.join("src/a.rs"), "one\n").unwrap();
        assert!(page.is_old());
        std::fs::remove_dir_all(home).ok();
    }
}
