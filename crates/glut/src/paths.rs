//! How Glut writes paths: in one form on every system.
//!
//! On Windows a resolved path comes as `\\?\C:\Users\me`, which many programs do not take, and `\` separates its parts,
//! which no rule and no `~/…` is written with. So a path Glut resolved is `C:\Users\me` ([`Real::real`]), and as text —
//! for the model, a rule, the owner — it is `C:/Users/me` ([`text`]). On Unix both are what the system says.

use std::borrow::Cow;
use std::fs::Metadata;
use std::io;
use std::path::{Path, PathBuf};

/// A path as the system resolves it.
///
/// On Windows merely looking whether something lies on another machine signs the user in there, and a link in a folder
/// somebody else made may lead to theirs. So [`Real::real`] and [`Real::look`] follow no link to another machine than
/// the one the path itself names ([`leads_elsewhere`]).
pub trait Real {
    /// The path itself, every link followed, in the form two of them can be compared in and programs take: to be used
    /// in place of `canonicalize`.
    ///
    /// # Errors
    ///
    /// What the system says: nothing is there, or it may not be looked at; `PermissionDenied` where a link leads to
    /// another machine.
    fn real(&self) -> io::Result<PathBuf>;

    /// [`Self::real`] wherever the links lead: for a folder the owner named themselves, and their home.
    ///
    /// # Errors
    ///
    /// What the system says.
    fn opened(&self) -> io::Result<PathBuf>;

    /// What lies at the path, every link followed; `None` where nothing does or a link leads to another machine: to be
    /// used in place of `exists`, `is_dir` and `is_file` for what lies in a project.
    fn look(&self) -> Option<Metadata>;
}

impl Real for Path {
    fn real(&self) -> io::Result<PathBuf> {
        if cfg!(windows) {
            let whole = std::path::absolute(self)?;
            axiomata_files::resolve_here(&whole, &whole).map(plain)
        } else {
            self.opened()
        }
    }

    #[expect(clippy::disallowed_methods, reason = "the one place it is asked")]
    fn opened(&self) -> io::Result<PathBuf> {
        self.canonicalize().map(plain)
    }

    fn look(&self) -> Option<Metadata> {
        stays_here(self).and_then(|()| self.metadata()).ok()
    }
}

/// Fails where a link on the way along `path` leads to another machine than the one `path` itself names, or nobody can
/// tell since a folder on it lets no one look. What is not there leads nowhere.
///
/// # Errors
///
/// `PermissionDenied`, and only on Windows.
pub fn stays_here(path: &Path) -> io::Result<()> {
    match cfg!(windows).then(|| path.real()) {
        Some(Err(err)) if err.kind() == io::ErrorKind::PermissionDenied => Err(err),
        _ => Ok(()),
    }
}

/// Whether [`stays_here`] says no.
pub fn leads_elsewhere(path: &Path) -> bool {
    stays_here(path).is_err()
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

/// Whether `path`, as a person, a model or a file wrote it, leads to another machine (`\\server\share`) or to a device:
/// on Windows alone, where even to look whether something lies there signs the user in at whoever the path names. So a
/// path Glut did not make itself is asked this before anything touches it.
pub fn is_remote(path: &str) -> bool {
    cfg!(windows) && machine(&slashed(path)).is_some()
}

/// Whether `path` [`is_remote`] and `here`, a folder the owner opened, does not lie on that same machine.
pub fn is_elsewhere(path: &str, here: &Path) -> bool {
    let named = machine(&slashed(path)).filter(|_| cfg!(windows));
    named.is_some_and(|named| {
        [".", "?"].contains(&named.as_str()) || machine(&text(here)) != Some(named)
    })
}

/// The path a file in the folder `at` names with `named`, read as git reads its own; `None` where that
/// [`is_elsewhere`] or [`leads_elsewhere`].
pub fn named_in(at: &Path, named: &str) -> Option<PathBuf> {
    let path = (!is_elsewhere(named, at)).then(|| at.join(named))?;
    (!leads_elsewhere(&path)).then_some(path)
}

/// Whether a word of the command `text` may lead to another machine ([`is_remote`]): `\\server\share`, `-Path://server/a`,
/// but no address of the web.
pub(crate) fn may_name_a_machine(text: &str) -> bool {
    cfg!(windows) && names_a_machine(&slashed(text), text)
}

/// [`may_name_a_machine`] for a text and the same with `/` for each `\`.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn names_a_machine(slashed: &str, text: &str) -> bool {
    slashed.match_indices("//").any(|(at, _)| {
        let mut before = text[..at].chars().rev();
        let begins = match before.next() {
            None => true,
            // `https://a` and `C:\\a` are none, `-Path:\\server` is one.
            Some(':') => {
                let lone_drive = before.next().is_some_and(|c| c.is_ascii_alphabetic())
                    && !before.next().is_some_and(char::is_alphanumeric);
                text[at..].starts_with('\\') && !lone_drive
            }
            Some(c) => !c.is_alphanumeric() && !"/\\._-~)]}".contains(c),
        };
        let after = text[at + 2..].chars().next();
        begins && after.is_some_and(|c| !c.is_whitespace())
    }) || slashed.contains("/??/")
}

/// Whether Windows opens something else than what `path`, `/` between its parts, says: a `\` parts names too, a `:`
/// names a drive or a file's stream (`.git::$INDEX_ALLOCATION` is `.git`), dots and spaces at a name's end go, and
/// `GIT~1` is the short name of another. For paths that come from elsewhere, where any name may stand (a branch's).
pub fn is_read_otherwise(path: &str) -> bool {
    cfg!(windows) && reads_otherwise(path)
}

/// [`is_read_otherwise`] on Windows.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn reads_otherwise(path: &str) -> bool {
    path.contains(['\\', ':'])
        || path.split('/').any(|part| {
            let up = [".", ".."].contains(&part);
            !up && part.ends_with(['.', ' ']) || is_short(part)
        })
}

/// Whether `name` has the shape of the short names Windows gives beside the long ones: `PROGRA~1`, `OPENCO~2.JSO`.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn is_short(name: &str) -> bool {
    let (stem, end) = name.split_once('.').unwrap_or((name, ""));
    let Some((begins, number)) = stem.split_once('~') else {
        return false;
    };
    stem.len() <= 8
        && !begins.is_empty()
        && !number.is_empty()
        && number.bytes().all(|digit| digit.is_ascii_digit())
        && end.len() <= 3
        && !end.contains('.')
}

/// The machine a path (`/` between its parts) names, in small letters; `None` for one on this machine's drives. What
/// Windows takes as it stands (`//?/`) is a drive, a share or some device of the system's; written with `/` it does not
/// stand, and a `..` takes the drive away: `//?/C:/../UNC/server` is `server`.
fn machine(path: &str) -> Option<String> {
    let path = path.trim_start();
    let as_it_stands = path
        .strip_prefix("//?/")
        .or_else(|| path.strip_prefix("/??/"));
    let named = match as_it_stands {
        Some(rest) if climbs(rest) => "?",
        Some(rest) if has_drive(rest) => return None,
        Some(rest) => match rest.split_at_checked(4) {
            Some((unc, named)) if unc.eq_ignore_ascii_case("UNC/") => named,
            _ => "?",
        },
        None => path.strip_prefix("//")?,
    };
    let named = named.trim_start_matches('/');
    Some(named.split('/').next()?.to_ascii_lowercase())
}

/// Whether a part of `path` (`/` between its parts) may lead a folder up, as Windows reads it: dots and spaces alone.
fn climbs(path: &str) -> bool {
    path.split('/')
        .any(|part| part.len() > 1 && part.trim_end_matches(['.', ' ']).is_empty())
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
                    drive_alone(&own.as_os_str().to_string_lossy()),
                    drive_alone(&part.as_os_str().to_string_lossy()),
                )
        })
    })
}

/// The part `\\?\C:` of a path that Windows takes as it stands ([`plain`]) as `C:`, the same drive; any other as it is.
fn drive_alone(part: &str) -> &str {
    let short = part.strip_prefix(r"\\?\");
    short
        .filter(|short| cfg!(windows) && has_drive(short))
        .unwrap_or(part)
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
    fn a_path_to_another_machine_is_known_by_its_text() {
        for (path, named) in [
            ("//Server/share/a", Some("server")),
            ("  //server", Some("server")),
            ("///server/share", Some("server")),
            ("//./pipe/x", Some(".")),
            ("//?/UNC/Server/share", Some("server")),
            ("/??/unc/server/share", Some("server")),
            ("//?/GLOBALROOT/Device/Mup/server", Some("?")),
            ("//?/C:/a", None),
            ("/??/C:/a", None),
            ("//?/C:/./a b/.c", None),
            ("//?/C:/../UNC/server/share", Some("?")),
            ("//?/C:/a/../../UNC/server/share", Some("?")),
            ("/??/C:/.. /UNC/server/share", Some("?")),
            ("C:/a//b", None),
            ("C:/../UNC/server/share", None),
            ("/server/share", None),
            ("a//b", None),
            ("", None),
        ] {
            assert_eq!(machine(path).as_deref(), named, "{path}");
        }
        assert_eq!(is_remote(r"\\server\share"), cfg!(windows));
        assert_eq!(is_remote("//server/share"), cfg!(windows));
        let elsewhere = |path: &str, here: &str| is_elsewhere(path, Path::new(here));
        assert_eq!(elsewhere(r"\\one\a", r"C:\w"), cfg!(windows));
        assert_eq!(elsewhere(r"\\one\a", r"\\two\a"), cfg!(windows));
        assert!(!elsewhere(r"\\one\a\b", r"\\ONE\a") && !elsewhere(r"C:\a", r"\\one\a"));
        let here = std::env::temp_dir();
        assert_eq!(named_in(&here, "a/b"), Some(here.join("a/b")));
        assert_eq!(named_in(&here, "//server/a").is_none(), cfg!(windows));
    }

    /// Whoever only looked behind such a link would sign the user in at `server.invalid`; that nobody did shows in the
    /// answer, which is another one than that of a machine nobody finds.
    #[cfg(windows)]
    #[test]
    fn no_link_is_followed_to_another_machine() {
        use std::os::windows::fs::{symlink_dir, symlink_file};

        let top = std::env::temp_dir().join(format!("glut-paths-far-{}", std::process::id()));
        crate::own::goes_with_the_test(&top);
        std::fs::create_dir_all(top.join("in")).unwrap();
        std::fs::write(top.join("in/a"), "a").unwrap();
        let top = top.real().unwrap();
        symlink_dir(r"\\server.invalid\share", top.join("far")).unwrap();
        symlink_dir("far", top.join("through")).unwrap();
        symlink_file(r"\\server.invalid\share\a", top.join("file")).unwrap();
        symlink_dir("in", top.join("near")).unwrap();
        for name in [
            "far",
            "far/a",
            "far/a/b",
            "through/a",
            "file",
            "near/../far/a",
        ] {
            let path = top.join(name);
            let refused = |err: io::Error| err.kind() == io::ErrorKind::PermissionDenied;
            assert!(path.real().is_err_and(refused), "{name}");
            assert!(leads_elsewhere(&path) && path.look().is_none(), "{name}");
            assert!(named_in(&top, name).is_none(), "{name}");
            assert!(
                crate::own::open_to_look(&path).is_err_and(refused),
                "{name}"
            );
        }
        for path in [
            "//?/C:/../UNC/server.invalid/share/a",
            r"\\?\C:/x/../../UNC/server.invalid/share/a",
        ] {
            assert!(is_remote(path) && named_in(&top, path).is_none(), "{path}");
        }
        // Nor is a program looked for behind one.
        let search = std::env::join_paths(["far", "through", "in"].map(|name| top.join(name)));
        let found = |name: &str| crate::ambient::program_on(name, search.as_deref().ok());
        std::fs::write(top.join("in/tool.exe"), "").unwrap();
        assert_eq!(found("tool"), top.join("in").join("tool.exe"));
        let by_path = top.join("far/tool");
        assert_eq!(found(&by_path.to_string_lossy()), by_path);
        for name in ["far/new", "through/new"] {
            let mut options = crate::own::options();
            let opened = crate::own::open(&top.join(name), options.write(true).create_new(true));
            let refused = |err: io::Error| err.kind() == io::ErrorKind::PermissionDenied;
            assert!(opened.is_err_and(refused), "{name}");
        }
        assert_eq!(top.join("near/a").real().unwrap(), top.join("in").join("a"));
        for name in ["near/a", "near/no", "no/no", "in"] {
            assert_eq!(named_in(&top, name), Some(top.join(name)), "{name}");
        }
        assert!(top.join("near/a").look().is_some_and(|meta| meta.is_file()));
        assert!(top.join("near/no").look().is_none());
        std::fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn a_name_windows_reads_as_another_is_known() {
        for path in [
            "src/GIT~1/config",
            "openco~2.jso",
            ".git./config",
            "a/.envrc ",
            ".env::$DATA",
            "c:/a",
            r"a\..\..\b",
        ] {
            assert!(reads_otherwise(path), "{path}");
            assert_eq!(is_read_otherwise(path), cfg!(windows), "{path}");
        }
        for path in [
            "src/main.rs",
            "../a/./b",
            "a b/c.d.e",
            "~/a",
            "notes~",
            "a~b",
            "backup~2024-11-01.tar",
            "longname~1",
            "",
        ] {
            assert!(!reads_otherwise(path), "{path}");
        }
    }

    #[test]
    fn a_command_that_may_name_a_machine_is_told_from_one_with_an_address() {
        let names = |text: &str| names_a_machine(&text.replace('\\', "/"), text);
        for text in [
            r"rm \\server\share\a",
            r"cd '\\server\share'; rm a",
            r"rm -Path:\\server\a",
            r"rm -Path=//server/a",
            "//server/a/tool.exe x",
            r"rm \\?\UNC\server\a",
            r"rm C:\a,\\server\b",
            r"rm \??\UNC\server\a",
        ] {
            assert!(names(text), "{text}");
        }
        for text in [
            "curl https://example.com/a",
            r"rm C:\\a\\b",
            r"rm a\\b ./c//d",
            "rm a // that is all",
            "rm $dir//a.txt",
            "rm a",
        ] {
            assert!(!names(text), "{text}");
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
        // What only that form names lies in the folder all the same.
        assert_eq!(within(r"\\?\C:\w\app\nul.txt", r"C:\w\app"), cfg!(windows));
        assert_eq!(within(r"C:\w\app", r"\\?\C:\w"), cfg!(windows));
        assert!(!within(r"\\?\UNC\server\w\app", r"C:\w"));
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
