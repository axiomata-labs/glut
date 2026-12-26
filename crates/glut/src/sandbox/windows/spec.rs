//! What a command may reach, in the form Windows is told it: a `PSEC` FlatBuffer, version 1.0. Its schema is Microsoft's
//! (`external/windows-sdk/ProcessSecurityEnvironment.fbs` in microsoft/mxc, MIT); Glut needs one shape of it, so that
//! shape is laid out here by hand.
//!
//! In a FlatBuffer a table begins with the way back to its list of fields, which says where in the table each one lies
//! (0 for one left out, which then has its default), and everything of no fixed size lies behind the table, named by how
//! far ahead it is. Numbers begin with their lowest byte and lie at a multiple of their size.

use std::path::{Path, PathBuf};

use super::places::Places;

/// The limits of what a command does with the screen (`JOB_OBJECT_UILIMIT_*`), all there are: no window, menu or name of
/// another program's, no clipboard, no setting of the system's, no other desktop, no end of the session, no input method,
/// no key pressed for the owner. Programs start all the same; without the screen's calls altogether none does.
const UI_LIMITS: u64 = 0x3ff;
/// The version of the schema this is, its two halves: the first one there was has all of it.
const VERSION: [u16; 2] = [1, 0];

/// `places` and no network at all: no way out, none in, and nothing of this machine's own on `127.0.0.1`. The only way
/// for a command that may go online is the helper's ([`super::relay`]).
///
/// # Errors
///
/// A path is not text Windows would take for the same: what it names could not be held.
pub(super) fn of(places: &Places) -> Result<Vec<u8>, String> {
    // Where the root table begins, and the name of the format.
    let mut out = Out(Vec::new());
    out.number(ROOT_AT);
    out.0.extend(b"PSEC");
    let lists = [&places.write, &places.read, &places.shut];
    // The root's fields in the schema's order, each by where it lies in the table: the version, the capabilities (none),
    // whether the screen's calls are refused (no), the limits of them, the three lists, the network.
    let at = |list: usize| {
        if lists[list].is_empty() {
            0
        } else {
            16 + 4 * list as u16
        }
    };
    for part in [20, 32, 4, 0, 0, 8, at(0), at(1), at(2), 28] {
        out.half(part);
    }
    out.pad(8);
    out.number(ROOT_AT - LISTED_AT);
    VERSION.into_iter().for_each(|half| out.half(half));
    out.0.extend(UI_LIMITS.to_le_bytes());
    let [write, read, shut, network] = [(); 4].map(|()| out.ahead());
    for (list, from) in lists.into_iter().zip([write, read, shut]) {
        if !list.is_empty() {
            out.leads(from)?;
            out.texts(list.iter())?;
        }
    }
    // The network: its fields are the proxy (none) and the way out, a table with all its defaults. That means: nothing
    // goes out; and with no table for the way in, nothing comes in.
    let listed = out.table(&[8, 8, 0, 4], network)?;
    out.number(listed);
    let egress = out.ahead();
    let listed = out.table(&[4, 4], egress)?;
    out.number(listed);
    Ok(out.0)
}

/// Where the root's list of fields lies, and where the root itself.
const LISTED_AT: u32 = 8;
const ROOT_AT: u32 = 32;

struct Out(Vec<u8>);

impl Out {
    fn half(&mut self, number: u16) {
        self.0.extend(number.to_le_bytes());
    }

    fn number(&mut self, number: u32) {
        self.0.extend(number.to_le_bytes());
    }

    /// Goes on at a multiple of `size`.
    fn pad(&mut self, size: usize) {
        self.0.resize(self.0.len().next_multiple_of(size), 0);
    }

    /// Room for how far ahead something lies that is not written yet.
    fn ahead(&mut self) -> usize {
        self.number(0);
        self.0.len() - 4
    }

    /// What `from` leads to begins here.
    fn leads(&mut self, from: usize) -> Result<(), String> {
        self.pad(4);
        let far = u32::try_from(self.0.len() - from).map_err(|_| "too many places to hold")?;
        self.0[from..from + 4].copy_from_slice(&far.to_le_bytes());
        Ok(())
    }

    /// The list of fields `listed` and, right behind it, where the table begins that `from` leads to; says how far back
    /// the list lies.
    fn table(&mut self, listed: &[u16], from: usize) -> Result<u32, String> {
        self.pad(4);
        let at = self.0.len();
        listed.iter().for_each(|&part| self.half(part));
        self.leads(from)?;
        u32::try_from(self.0.len() - at).map_err(|_| "too many places to hold".into())
    }

    /// How many texts there are, how far ahead each lies, and then they: each its length, itself and a zero.
    fn texts<'a>(
        &mut self,
        paths: impl ExactSizeIterator<Item = &'a PathBuf>,
    ) -> Result<(), String> {
        self.number(u32::try_from(paths.len()).map_err(|_| "too many places to hold")?);
        let all: Vec<_> = paths.map(|path| (path, self.ahead())).collect();
        for (path, from) in all {
            let text = whole(path)
                .ok_or_else(|| format!("{} is no name the sandbox can be told", path.display()))?;
            self.leads(from)?;
            self.number(u32::try_from(text.len()).map_err(|_| "too long a path to hold")?);
            self.0.extend(text.bytes().chain([0]));
        }
        Ok(())
    }
}

/// `path` in the form that means it letter by letter (`\\?\C:\…`): any other Windows takes for at most 259 letters, and
/// without the dots and blanks a name may end in. `None` for one that is no text, or that does not begin with a drive or
/// another machine.
fn whole(path: &Path) -> Option<String> {
    let text = path.to_str().filter(|text| !text.contains('\0'))?;
    if text.starts_with(r"\\?\") {
        return Some(text.to_owned());
    }
    // The form takes a slash for a letter of a name.
    let text = text.replace('/', r"\");
    if let Some(there) = text.strip_prefix(r"\\") {
        return (!there.starts_with(['.', '?'])).then(|| format!(r"\\?\UNC\{there}"));
    }
    let drive =
        matches!(text.as_bytes(), [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic());
    drive.then(|| format!(r"\\?\{text}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A table of a FlatBuffer, read the way the format says: by its list of fields.
    #[derive(Clone, Copy)]
    struct Table<'a>(&'a [u8], usize);

    fn half(bytes: &[u8], at: usize) -> usize {
        usize::from(u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap()))
    }

    fn number(bytes: &[u8], at: usize) -> usize {
        assert_eq!(at % 4, 0, "it lies at a multiple of its size");
        u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
    }

    impl<'a> Table<'a> {
        fn field(self, which: usize) -> Option<usize> {
            let listed = self.1 - number(self.0, self.1);
            let slot = 4 + 2 * which;
            let there = slot < half(self.0, listed);
            let at = if there {
                half(self.0, listed + slot)
            } else {
                0
            };
            assert!(at < half(self.0, listed + 2), "it lies in its table");
            (at != 0).then_some(self.1 + at)
        }

        fn led_to(self, which: usize) -> Option<usize> {
            self.field(which).map(|at| at + number(self.0, at))
        }

        fn table(self, which: usize) -> Option<Table<'a>> {
            self.led_to(which).map(|at| Table(self.0, at))
        }

        fn texts(self, which: usize) -> Vec<&'a str> {
            let Some(at) = self.led_to(which) else {
                return Vec::new();
            };
            let each = (1..=number(self.0, at)).map(|nth| {
                let from = at + 4 * nth;
                let text = from + number(self.0, from);
                let end = text + 4 + number(self.0, text);
                assert_eq!(self.0[end], 0, "a zero ends it");
                std::str::from_utf8(&self.0[text + 4..end]).unwrap()
            });
            each.collect()
        }
    }

    fn root(bytes: &[u8]) -> Table<'_> {
        assert_eq!(&bytes[4..8], b"PSEC");
        Table(bytes, number(bytes, 0))
    }

    #[test]
    fn the_places_are_told_and_nothing_of_the_network_is_open() {
        let set = |paths: &[&str]| paths.iter().map(PathBuf::from).collect();
        let places = Places {
            read: set(&[r"C:\", r"C:\w\.git\config"]),
            write: set(&[r"C:\w"]),
            shut: set(&[r"C:\w\.env", r"C:\Users\Jürgen\.ssh", r"C:\w\a\.env"]),
        };
        let told = of(&places).unwrap();
        let root = root(&told);
        let version = root.field(0).unwrap();
        assert_eq!([half(&told, version), half(&told, version + 2)], [1, 0]);
        assert_eq!((root.field(1), root.field(2)), (None, None));
        let limits = root.field(3).unwrap();
        assert_eq!(limits % 8, 0);
        assert_eq!(told[limits..limits + 8], UI_LIMITS.to_le_bytes());
        assert_eq!(root.texts(4), [r"\\?\C:\w"]);
        assert_eq!(root.texts(5), [r"\\?\C:\", r"\\?\C:\w\.git\config"]);
        assert_eq!(
            root.texts(6),
            [
                r"\\?\C:\Users\Jürgen\.ssh",
                r"\\?\C:\w\.env",
                r"\\?\C:\w\a\.env"
            ]
        );
        let network = root.table(7).unwrap();
        let out = network.table(1).unwrap();
        // No proxy, no one who may come in, and the defaults on the way out: nothing allowed.
        assert_eq!([0, 2, 3].map(|which| network.field(which)), [None; 3]);
        assert_eq!([0, 1, 2].map(|which| out.field(which)), [None; 3]);
        // The later fields of the schema are not there.
        assert_eq!([8, 9].map(|which| root.field(which)), [None; 2]);
    }

    #[test]
    fn a_path_is_told_letter_by_letter() {
        for (path, told) in [
            ("C:/w/a.", Some(r"\\?\C:\w\a.")),
            (r"\\?\C:\w\a ", Some(r"\\?\C:\w\a ")),
            (r"\\there\share\a", Some(r"\\?\UNC\there\share\a")),
            (r"\\?\UNC\there\share", Some(r"\\?\UNC\there\share")),
            (r"C:a", None),
            (r"\w", None),
            ("w", None),
            (r"\\.\pipe\a", None),
            ("", None),
        ] {
            assert_eq!(whole(Path::new(path)).as_deref(), told, "{path}");
        }
    }

    #[test]
    fn a_list_with_nothing_in_it_is_left_out_and_a_path_that_is_no_text_is_refused() {
        let told = of(&Places::default()).unwrap();
        assert_eq!([4, 5, 6].map(|which| root(&told).field(which)), [None; 3]);
        assert!(root(&told).table(7).unwrap().table(1).is_some());
        let shut = [PathBuf::from("C:\\a\0b")].into();
        let refused = of(&Places {
            shut,
            ..Places::default()
        });
        assert!(refused.unwrap_err().contains("no name"));
    }
}
