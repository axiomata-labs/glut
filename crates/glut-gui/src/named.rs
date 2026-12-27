//! The files of a session's that an answer names in its code: `src/upload.rs:42` leads to the file, `cargo test` does
//! not. An answer is drawn many times a second, so what is asked then is answered from memory; whether there is such a
//! file is looked up beside the window.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use glut::images;
use glut_app::reading::Spot;

/// After so long what was found is looked up again, once it is drawn again: an agent makes and removes files.
const FRESH: Duration = Duration::from_secs(5);
/// Longer code names no file, in bytes; and more names than these are not kept.
const LONGEST: usize = 300;
const MOST_KEPT: usize = 2_000;
/// Signs of a call, a pattern or a command, not of a path.
const NO_PATH: &[char] = &[
    '(', ')', '<', '>', '|', '*', '?', '"', '\'', '`', '$', '=', ';', ',', '{', '}',
];

/// What is known of the names one session's conversation holds.
#[derive(Default)]
pub struct NamedFiles(Mutex<Known>);

#[derive(Default)]
struct Known {
    /// Whether each is a file, and since when that is known.
    files: HashMap<String, (bool, Instant)>,
    /// Those to be looked up.
    wanted: HashSet<String>,
    /// They are being looked up.
    under_way: bool,
}

impl NamedFiles {
    fn known(&self) -> MutexGuard<'_, Known> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `code` leads to a file, as far as is known.
    pub fn leads(&self, code: &str) -> bool {
        let Some(path) = path_in(code) else {
            return false;
        };
        let known = &mut *self.known();
        let found = known.files.get(&path).copied();
        if found.is_none_or(|(_, since)| since.elapsed() >= FRESH) {
            known.wanted.insert(path);
        }
        found.is_some_and(|(is, _)| is)
    }

    /// The names to look up now; none while others are looked up.
    pub fn take_wanted(&self) -> Option<Vec<String>> {
        let known = &mut *self.known();
        if known.under_way || known.wanted.is_empty() {
            return None;
        }
        known.under_way = true;
        Some(known.wanted.drain().collect())
    }

    /// Takes in what was looked up. Whether the conversation is to be drawn again: something is another than it was, or
    /// was named meanwhile and waits to be looked up.
    pub fn found(&self, files: Vec<(String, bool)>) -> bool {
        let known = &mut *self.known();
        known.under_way = false;
        if known.files.len() + files.len() > MOST_KEPT {
            known.files.clear();
        }
        let now = Instant::now();
        let mut changed = false;
        for (path, is) in files {
            let before = known.files.insert(path, (is, now));
            changed |= before.is_some_and(|(was, _)| was) != is;
        }
        changed || !known.wanted.is_empty()
    }
}

/// The path that `code` may be: with a folder or an ending, and no sign of anything else. A picture is no text to read.
fn path_in(code: &str) -> Option<String> {
    let code = code.trim();
    let plain = code.len() <= LONGEST
        && code.contains(['/', '\\', '.'])
        && !code.contains(NO_PATH)
        && !code.contains(char::is_whitespace);
    let spot = plain.then(|| Spot::read(code)).flatten()?;
    let names = spot.path.chars().any(char::is_alphanumeric) && !images::is_image_name(&spot.path);
    names.then_some(spot.path)
}

#[cfg(test)]
mod tests {
    use super::{NamedFiles, path_in};

    #[test]
    fn a_path_is_told_from_other_code() {
        for (code, path) in [
            ("src/upload.rs", "src/upload.rs"),
            ("src/upload.rs:42", "src/upload.rs"),
            ("Cargo.toml", "Cargo.toml"),
            ("./a/b.py#L3-L9", "./a/b.py"),
            (".github/workflows/ci.yml", ".github/workflows/ci.yml"),
        ] {
            assert_eq!(path_in(code).as_deref(), Some(path), "{code}");
        }
        for code in [
            "cargo test",
            "retry",
            "a.send(b)",
            "*.rs",
            "https://example.org/a.html",
            "..",
            "docs/plan.png",
            "Vec<T>",
            "x.y = 3",
            "",
        ] {
            assert_eq!(path_in(code), None, "{code}");
        }
    }

    #[test]
    fn a_name_leads_once_its_file_was_found_and_is_looked_up_once() {
        let files = NamedFiles::default();
        assert!(!files.leads("src/a.rs:3") && !files.leads("src/a.rs") && !files.leads("self.x"));
        let mut wanted = files.take_wanted().expect("both names");
        wanted.sort();
        assert_eq!(wanted, ["self.x", "src/a.rs"]);
        files.leads("src/b.rs");
        assert_eq!(files.take_wanted(), None, "one search at a time");
        let found = |a, x| vec![("src/a.rs".to_owned(), a), ("self.x".to_owned(), x)];
        assert!(
            files.found(found(false, false)),
            "one more is to be looked up"
        );
        assert!(!files.leads("src/a.rs:3"));
        assert_eq!(
            files.take_wanted().as_deref(),
            Some(&["src/b.rs".to_owned()][..])
        );
        assert!(files.found(found(true, false)));
        assert!(files.leads("src/a.rs:3") && !files.leads("self.x"));
        assert!(!files.found(found(true, false)), "nothing is new");
        assert_eq!(
            files.take_wanted(),
            None,
            "what is known is not asked again at once"
        );
    }
}
