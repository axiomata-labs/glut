//! How Glut writes paths: in one form on every system.
//!
//! On Windows a resolved path comes as `\\?\C:\Users\me`, which many programs do not take, and `\` separates its parts,
//! which no rule and no `~/…` is written with. So a path Glut resolved is `C:\Users\me` ([`Real::real`]), and as text —
//! for the model, a rule, the owner — it is `C:/Users/me` ([`text`]). On Unix both are what the system says.

use std::borrow::Cow;
use std::io;
use std::path::{Path, PathBuf};

/// A path as the system resolves it.
pub trait Real {
    /// The path itself, every link followed, in the form two of them can be compared in and programs take: to be used
    /// in place of `canonicalize`.
    ///
    /// # Errors
    ///
    /// What the system says: nothing is there, or it may not be looked at.
    fn real(&self) -> io::Result<PathBuf>;
}

impl Real for Path {
    #[expect(clippy::disallowed_methods, reason = "the one place it is asked")]
    fn real(&self) -> io::Result<PathBuf> {
        self.canonicalize().map(plain)
    }
}

/// A path the system resolved, in the form of [`Real::real`].
pub fn plain(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    if let Some(short) = path.to_str().and_then(without_prefix) {
        return short.into();
    }
    path
}

/// The folder `root` gives out, in the form of [`Real::real`]: to be used in place of its own `path`, which comes as
/// the system resolved it. Compared with that one, no path a link leads to would ever lie in the folder.
#[expect(clippy::disallowed_methods, reason = "the one place it is asked")]
pub fn folder(root: &axiomata_files::Root) -> PathBuf {
    plain(root.path().to_path_buf())
}

/// `path` as text, `/` between its parts.
pub fn text(path: &Path) -> String {
    slashed(&path.to_string_lossy()).into_owned()
}

/// [`text`] of `path`, below the folder `home` with `~` in its place.
pub fn short(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", text(rest)),
        None => text(path),
    }
}

/// `path`, as a person or a model wrote it, with `/` between its parts: on Windows `\` separates them too.
pub fn slashed(path: &str) -> Cow<'_, str> {
    if cfg!(windows) && path.contains('\\') {
        Cow::Owned(path.replace('\\', "/"))
    } else {
        Cow::Borrowed(path)
    }
}

/// Whether `path`, as a person or a model wrote it, is a full one: `/etc`, on Windows also `C:\Users` or `\\server`,
/// and `C:notes`, which leads to wherever that drive stands.
pub fn is_full(path: &str) -> bool {
    path.starts_with('/') || cfg!(windows) && (path.starts_with('\\') || has_drive(path))
}

/// Whether `path`, as a person or a model wrote it, names a place by itself, whatever folder it is read in: a full one
/// ([`is_full`]) or one below a home folder (`~/…`).
pub fn leads_away(path: &str) -> bool {
    path.starts_with('~') || is_full(path)
}

/// The folder and the name `path` (`/` between its parts) ends in: `.` for a name alone, `/` or `C:/` for one at the
/// top.
pub(crate) fn split_name(path: &str) -> (&str, &str) {
    match path.rfind('/') {
        None => (".", path),
        Some(at) if at == 0 || cfg!(windows) && at == 2 && has_drive(path) => {
            (&path[..=at], &path[at + 1..])
        }
        Some(at) => (&path[..at], &path[at + 1..]),
    }
}

/// Whether `path` holds everything of its drive: `/`, `C:\`.
pub fn is_top(path: &Path) -> bool {
    path.has_root() && path.parent().is_none()
}

/// Whether two names on a path are one name: Windows tells no letters apart by their case. Beyond ASCII only the same
/// ones count, so nothing hangs on which letters it takes for each other.
pub fn is_same_name(one: &str, other: &str) -> bool {
    one == other || cfg!(windows) && one.eq_ignore_ascii_case(other)
}

/// Whether `path` is the folder `folder` or lies in it, each part compared as [`is_same_name`] does: for two full paths
/// that come from two programs. Between paths Glut resolved itself, `starts_with` says the same.
pub fn is_within(path: &Path, folder: &Path) -> bool {
    let mut parts = path.components();
    folder.components().all(|own| {
        parts.next().is_some_and(|part| {
            own == part
                || is_same_name(
                    &own.as_os_str().to_string_lossy(),
                    &part.as_os_str().to_string_lossy(),
                )
        })
    })
}

/// The drive a full path begins with (`C:`, in one form) and what follows it: `/` and the path itself without one.
pub(crate) fn drive(path: &str) -> (String, &str) {
    if cfg!(windows) && has_drive(path) {
        (path[..2].to_ascii_uppercase(), &path[2..])
    } else {
        ("/".into(), path)
    }
}

/// Whether `path` begins with the letter of a drive.
fn has_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic())
}

/// The path `\\?\C:\Users\me` names without what stands before the drive; `None` where another path would mean
/// something else: a share, or a name Windows only takes as it stands behind that prefix (`a.`, `NUL.txt`).
#[cfg(any(windows, test))]
fn without_prefix(path: &str) -> Option<&str> {
    const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];
    let rest = path.strip_prefix(r"\\?\")?;
    let below = rest.get(2..)?.strip_prefix('\\')?;
    let taken_otherwise = |part: &str| {
        let stem = part.split('.').next().unwrap_or(part).trim_end_matches(' ');
        let port = stem.get(..3).is_some_and(|port| {
            ["COM", "LPT"]
                .iter()
                .any(|own| port.eq_ignore_ascii_case(own))
        });
        part.is_empty()
            || part.ends_with(['.', ' '])
            || part.contains('/')
            || port && stem.chars().count() == 4
            || DEVICES.iter().any(|own| stem.eq_ignore_ascii_case(own))
    };
    let kept = !below.is_empty() && below.split('\\').any(taken_otherwise);
    (has_drive(rest) && !kept).then_some(rest)
}

/// Paths for tests, which name places that need not be there.
#[cfg(test)]
pub(crate) mod testing {
    /// `path`, a full one on Unix (`/a/b`), as a full one of this system: on Windows on its first drive.
    pub(crate) fn full(path: &str) -> String {
        if cfg!(windows) {
            format!("C:{path}")
        } else {
            path.to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resolved_path_loses_only_a_prefix_that_says_nothing() {
        for (path, short) in [
            (r"\\?\C:\Users\me", Some(r"C:\Users\me")),
            (r"\\?\D:\", Some(r"D:\")),
            (
                r"\\?\C:\a b\.git\COM10\console",
                Some(r"C:\a b\.git\COM10\console"),
            ),
            (r"\\?\C:\a\.git.", None),
            (r"\\?\C:\a \b", None),
            (r"\\?\C:\a\nul.txt", None),
            (r"\\?\C:\a\Com1", None),
            (r"\\?\C:\a/b", None),
            (r"\\?\UNC\server\share", None),
            (r"\\?\Volume{1}\a", None),
            (r"C:\a", None),
        ] {
            assert_eq!(without_prefix(path), short, "{path}");
        }
    }

    #[test]
    fn a_folder_holds_what_lies_in_it_by_whole_names() {
        let within = |path: &str, folder: &str| is_within(Path::new(path), Path::new(folder));
        assert!(within("/w/app/src", "/w/app") && within("/w/app", "/w/app/"));
        assert!(!within("/w/application", "/w/app") && !within("/w", "/w/app"));
        assert_eq!(within("/w/App/src", "/w/app"), cfg!(windows));
        assert_eq!(within(r"C:\w\App\src", "c:/w/app"), cfg!(windows));
        assert!(!within(r"C:\w\app", r"D:\w\app"));
    }

    #[test]
    fn a_drive_is_part_of_a_path_where_there_are_drives() {
        assert_eq!(drive("/a"), ("/".into(), "/a"));
        let told = if cfg!(windows) {
            ("C:".into(), "/a")
        } else {
            ("/".into(), "c:/a")
        };
        assert_eq!(drive("c:/a"), told);
        let top = if cfg!(windows) { "c:/" } else { "c:" };
        for (path, parts) in [
            ("a", (".", "a")),
            ("a/b", ("a", "b")),
            ("a/", ("a", "")),
            ("/a", ("/", "a")),
            ("/a/b", ("/a", "b")),
            ("c:/a", (top, "a")),
            ("c:/a/b", ("c:/a", "b")),
        ] {
            assert_eq!(split_name(path), parts, "{path}");
        }
        assert_eq!(is_same_name("Vault", "vault"), cfg!(windows));
        assert!(is_same_name("ä", "ä") && !is_same_name("ä", "Ä"));
    }

    #[test]
    fn a_path_is_written_one_way() {
        assert_eq!(slashed("a/b"), "a/b");
        assert_eq!(slashed(r"a\b"), if cfg!(windows) { "a/b" } else { r"a\b" });
        assert!(is_full("/a") && !is_full("a/b") && !is_full("~/a") && !is_full(""));
        for path in [r"C:\a", "c:/a", "C:a", r"\a", r"\\server\share"] {
            assert_eq!(is_full(path), cfg!(windows), "{path}");
        }
        let here = std::env::temp_dir().real().unwrap();
        assert_eq!(here.real().unwrap(), here);
        assert!(!is_top(&here) && !is_top(Path::new("a")) && !is_top(Path::new("")));
        assert!(is_top(here.ancestors().last().unwrap()));
        assert!(!text(&here).contains(r"\\?") && is_full(&text(&here)));
        assert_eq!(short(&here.join("a").join("b"), Some(&here)), "~/a/b");
        assert_eq!(short(&here, Some(&here)), "~");
        assert_eq!(short(&here, Some(&here.join("a"))), text(&here));
    }
}
