//! A message written in the owner's own editor (⌃X E in the terminal, ⇧⌘E in the window): it stands in a file only the
//! owner can read, the editor is started on it, and what stands there once the editor ends is the message. Each surface
//! starts the editor its own way: the terminal hands itself over, the window has another program for it.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use crate::prefs;

/// How the files are called.
const NAME: &str = "message-";
/// One a Glut left behind that ended all at once goes after this long: until then the owner can still find their words.
const KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// An editor that ends unchanged sooner than this was not one: a program that hands the file on and does not wait.
const AT_ONCE: Duration = Duration::from_secs(2);

/// Editors with a window of their own, each with what makes it end only once the file is closed: else it returns at
/// once, and the message would be read before anything was written.
const WINDOWED: [(&str, &str); 18] = [
    ("zed", "--wait"),
    ("code", "--wait"),
    ("code-insiders", "--wait"),
    ("codium", "--wait"),
    ("cursor", "--wait"),
    ("windsurf", "--wait"),
    ("subl", "--wait"),
    ("mate", "--wait"),
    ("bbedit", "--wait"),
    ("nova", "--wait"),
    ("xed", "--wait"),
    ("idea", "--wait"),
    ("pycharm", "--wait"),
    ("webstorm", "--wait"),
    ("rustrover", "--wait"),
    ("gvim", "-f"),
    ("mvim", "-f"),
    ("kate", "--block"),
];

/// What came of a message once its editor ended.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Back {
    /// The message, where it changed.
    pub text: Option<String>,
    /// What the owner hears beside it: the editor ended badly, and what was saved is here all the same.
    pub note: Option<String>,
}

/// The file a message is written in, gone with this — and with it whatever was laid beside it ([`Self::beside`]).
#[derive(Debug)]
pub struct Page {
    file: PathBuf,
    beside: Vec<PathBuf>,
    /// The message as it went out, or as it was last taken over.
    given: String,
    /// The file outlasts this: the owner may still save in it.
    stays: bool,
    /// The line the editor opens it at: the last of what stands there.
    line: usize,
}

impl Page {
    /// `text` in a new file below `home`.
    ///
    /// # Errors
    ///
    /// Why it could not be written.
    pub fn new(home: &Path, text: &str) -> Result<Self, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        // A folder only the owner can list: the name of the file is nobody else's to guess.
        let dir = dir(home);
        glut::providers::make_private_dir(&dir)
            .map_err(|err| tr!(cannot_use, path = dir.display(), reason = err).to_string())?;
        for left in old(&dir, SystemTime::now()) {
            let _ = std::fs::remove_file(left);
        }
        let name = format!(
            "{NAME}{}-{}-{}.md",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let page = Self {
            file: dir.join(name),
            beside: Vec::new(),
            given: text.trim_end().to_owned(),
            stays: false,
            line: text.lines().count().max(1),
        };
        write_new(&page.file, text, 0o600)?;
        Ok(page)
    }

    /// A file beside it that the owner alone may read and, where it `runs`, start; it goes when this one goes.
    ///
    /// # Errors
    ///
    /// Why it could not be written.
    pub fn beside(&mut self, ending: &str, text: &str, runs: bool) -> Result<PathBuf, String> {
        let path = self.file.with_extension(ending);
        write_new(&path, text, if runs { 0o700 } else { 0o600 })?;
        self.beside.push(path.clone());
        Ok(path)
    }

    /// The program the owner's `template` names, and what it is started with to open the file; none where it is empty.
    pub fn command(&self, template: &str) -> Option<(String, Vec<String>)> {
        prefs::editor_command(&waits(template), &self.file, self.line)
    }

    /// What stands there now: the message.
    ///
    /// # Errors
    ///
    /// Why it could not be read.
    fn text(&self) -> Result<String, String> {
        let bytes = std::fs::read(&self.file).map_err(|err| {
            tr!(cannot_read_path, path = self.file.display(), reason = err).to_string()
        })?;
        let wide = |bytes: &[u8], read: fn([u8; 2]) -> u16| {
            let units = bytes.as_chunks::<2>().0.iter().map(|pair| read(*pair));
            String::from_utf16_lossy(&units.collect::<Vec<_>>())
        };
        let text = match bytes.as_slice() {
            [0xff, 0xfe, rest @ ..] => wide(rest, u16::from_le_bytes),
            [0xfe, 0xff, rest @ ..] => wide(rest, u16::from_be_bytes),
            _ => String::from_utf8(bytes)
                // Saved in an old encoding: each byte is a character of Latin-1. Words a little off are the owner's
                // still.
                .unwrap_or_else(|other| other.into_bytes().into_iter().map(char::from).collect()),
        };
        // Some editors begin a file with a mark no message begins with; and one ends the last line.
        let text = text.trim_start_matches('\u{feff}');
        Ok(text.trim_end().to_owned())
    }

    /// The message as the owner saved it since it went out, or since it was last asked for here.
    pub fn saved(&mut self) -> Option<String> {
        let text = self.text().ok().filter(|text| *text != self.given)?;
        self.given.clone_from(&text);
        Some(text)
    }

    /// What came of the message: the editor of `template` ended, `badly` with what is said of it, after it `took` so
    /// long. What was saved counts however it ended: a terminal's window closed ends its editor badly too.
    ///
    /// # Errors
    ///
    /// Why the message stays as it was: nothing was saved, and the editor ended badly or was none that waits.
    pub fn back(
        &mut self,
        template: &str,
        badly: Option<&str>,
        took: Option<Duration>,
    ) -> Result<Back, String> {
        let program = name(template);
        self.text()?;
        let text = self.saved();
        let Some(status) = badly else {
            if text.is_none() && !is_waited_for(template) && took.is_some_and(|took| took < AT_ONCE)
            {
                return Err(tr!(
                    editor_at_once,
                    program = program,
                    path = self.stays().display()
                ));
            }
            return Ok(Back { text, note: None });
        };
        // Cut to nothing by an editor that died as it wrote: no message the owner emptied.
        let text = text.filter(|text| !text.is_empty());
        let mut said = if text.is_some() {
            tr!(editor_ended_saved, program = program, status = status)
        } else {
            tr!(editor_ended_input, program = program, status = status)
        };
        if self.has_unsaved(swap_folder().as_deref()) {
            let path = self.stays().display();
            said = tr!(editor_unsaved, said = said, program = program, path = path);
        }
        match text {
            Some(_) => Ok(Back {
                text,
                note: Some(said),
            }),
            None => Err(said),
        }
    }

    /// Whether the editor left behind what was typed in it and not saved: beside the file, as Vim does, or in `swaps`.
    fn has_unsaved(&self, swaps: Option<&Path>) -> bool {
        let (Some(dir), Some(stem)) = (self.file.parent(), self.file.file_stem()) else {
            return false;
        };
        let stem = stem.to_string_lossy();
        let laid = |dir: &Path| {
            let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
            entries.map(|entry| entry.path()).any(|path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                // `…~` is a copy of how it was.
                name.contains(&*stem)
                    && !name.ends_with('~')
                    && path != self.file
                    && !self.beside.contains(&path)
            })
        };
        laid(dir) || swaps.is_some_and(laid)
    }

    /// The file is left where it is, for a week: the owner may still save in it. Where that is.
    pub fn stays(&mut self) -> &Path {
        self.stays = true;
        &self.file
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        for path in &self.beside {
            let _ = std::fs::remove_file(path);
        }
        if self.stays {
            return;
        }
        let _ = std::fs::remove_file(&self.file);
        // What the editor laid there itself, with the message in it: a swap file, a copy of how it was.
        let (Some(dir), Some(stem)) = (self.file.parent(), self.file.file_stem()) else {
            return;
        };
        let stem = stem.to_string_lossy();
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.trim_start_matches(['.', '#']).starts_with(&*stem) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

/// Where Neovim keeps what is typed and not saved yet.
fn swap_folder() -> Option<PathBuf> {
    let (state, own_folder) = if cfg!(windows) {
        ("AppData/Local", "nvim-data/swap")
    } else {
        (".local/state", "nvim/swap")
    };
    let named = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from);
    let state = named.or_else(|| Some(std::env::home_dir()?.join(state)))?;
    Some(state.join(own_folder))
}

fn write_new(path: &Path, text: &str, mode: u32) -> Result<(), String> {
    let mut options = glut::own::options_of(mode);
    let made = glut::own::open(path, options.write(true).create_new(true));
    made.and_then(|mut file| file.write_all(text.as_bytes()))
        .map_err(|err| tr!(cannot_write, path = path.display(), reason = err).to_string())
}

/// Where the messages lie, below `home`.
pub fn dir(home: &Path) -> PathBuf {
    home.join(glut::providers::DIR).join("tmp")
}

/// What lies in `dir` of messages longer than [`KEPT`] before `now`, a swap file of an editor's (`.message-….swp`) with
/// them.
pub fn old(dir: &Path, now: SystemTime) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let ours = name.trim_start_matches(['.', '#']).starts_with(NAME);
        // Of the entry itself, never of where a link leads.
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|then| now.duration_since(then).is_ok_and(|age| age > KEPT));
        if ours && old {
            found.push(entry.path());
        }
    }
    found
}

/// The name of the program `template` starts, as the owner knows it.
pub fn name(template: &str) -> String {
    let program = prefs::words(template)
        .into_iter()
        .next()
        .unwrap_or_default();
    let program = Path::new(&program);
    let name = if cfg!(windows) {
        // `Code.exe` and `code.cmd` are `code`.
        program.file_stem()
    } else {
        program.file_name()
    };
    let name = name.unwrap_or_default().to_string_lossy();
    if cfg!(windows) {
        name.to_lowercase()
    } else {
        name.into_owned()
    }
}

/// What [`WINDOWED`] knows of it.
fn windowed(template: &str) -> Option<&'static str> {
    let program = name(template);
    let known = WINDOWED.iter().find(|(name, _)| program == *name)?;
    Some(known.1)
}

/// Whether the editor of `template` has a window of its own: any other is started in a terminal, where one that has
/// one all the same comes up too.
pub fn has_window(template: &str) -> bool {
    windowed(template).is_some()
}

/// Whether the program of `template` is known to end only with the file closed: an editor in its terminal, or one told
/// to wait. One that hands the file to another that runs already does not.
fn is_waited_for(template: &str) -> bool {
    let hands_on = |word: &str| word.starts_with("--remote") && !word.contains("wait");
    let program = name(template);
    let known = prefs::EDITORS.iter().any(|(known, _)| *known == program);
    (known || has_window(template)) && !template.split_whitespace().any(hands_on)
}

/// `template` so that its editor ends only once the owner closed the file.
fn waits(template: &str) -> String {
    let Some(flag) = windowed(template) else {
        return template.to_owned();
    };
    let short = |word: &str| flag == "--wait" && word == "-w";
    if template
        .split_whitespace()
        .any(|word| word == flag || short(word))
    {
        return template.to_owned();
    }
    let template = template.trim();
    let program_ends = match template.strip_prefix('"') {
        Some(rest) => rest.find('"').map(|at| at + 2),
        None => template.find(char::is_whitespace),
    };
    let (program, rest) = template.split_at(program_ends.unwrap_or(template.len()));
    format!("{program} {flag}{rest}").trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(tag: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("glut-editing-{tag}-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        home
    }

    #[test]
    fn a_page_is_the_owners_alone_and_leaves_nothing_behind() {
        let home = home("page");
        let mut page = Page::new(&home, "one\ntwo\n").unwrap();
        let script = page.beside("command", "#!/bin/sh\n", true).unwrap();
        let dir = page.file.parent().unwrap().to_owned();
        assert!(glut::own::is_closed(&page.file) && glut::own::is_closed(&dir));
        if cfg!(unix) {
            assert_eq!(glut::own::mode_of(&script.metadata().unwrap()), 0o700);
        }

        let (program, args) = page.command("nvim +{line} {file}").unwrap();
        let file = page.file.display().to_string();
        assert_eq!((program.as_str(), args), ("nvim", vec!["+2".into(), file]));
        assert_eq!(page.command("  "), None);
        std::fs::write(&page.file, "two\nthree\n\n").unwrap();
        assert_eq!(page.text().unwrap(), "two\nthree");
        // Vim died and left the message beside it.
        let stem = page
            .file
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        std::fs::write(dir.join(format!(".{stem}.md.swp")), "two").unwrap();
        drop(page);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn what_was_saved_comes_back_however_the_editor_ended() {
        let home = home("back");
        let mut page = Page::new(&home, "one\n").unwrap();
        // Nothing saved: well is well, badly keeps the message as it was and says so.
        assert_eq!(page.back("nvim", None, None), Ok(Back::default()));
        let said = page.back("nvim", Some("1"), None).unwrap_err();
        assert!(said.contains("nvim") && said.contains('1'), "{said}");
        // The terminal's window was closed after a save: that is a bad end too.
        std::fs::write(&page.file, "one\ntwo\n").unwrap();
        let back = page.back("nvim", Some("129"), None).unwrap();
        assert_eq!(back.text.as_deref(), Some("one\ntwo"));
        assert!(back.note.is_some_and(|note| note.contains("129")));
        assert_eq!(page.saved(), None, "taken over once");
        std::fs::write(&page.file, "three").unwrap();
        assert_eq!(page.saved().as_deref(), Some("three"));
        // Saved in Latin-1, or with a mark before the first word: the owner's words all the same.
        std::fs::write(&page.file, b"gr\xfc\xdfe").unwrap();
        assert_eq!(page.saved().as_deref(), Some("grüße"));
        std::fs::write(&page.file, "\u{feff}/clear").unwrap();
        assert_eq!(page.saved().as_deref(), Some("/clear"));
        let wide = |mark: u16, bytes: fn(u16) -> [u8; 2]| {
            let units = std::iter::once(mark).chain("größer 🦊\n".encode_utf16());
            units.flat_map(bytes).collect::<Vec<u8>>()
        };
        for bytes in [
            wide(0xfeff, u16::to_le_bytes),
            wide(0xfeff, u16::to_be_bytes),
        ] {
            std::fs::write(&page.file, bytes).unwrap();
            assert_eq!(page.text().unwrap(), "größer 🦊");
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    /// Its terminal's window closed with words typed and not saved: they lie in the swap file, which stays with the
    /// message, and the owner hears where.
    #[test]
    fn what_was_typed_and_not_saved_stays_where_the_editor_laid_it() {
        let home = home("unsaved");
        let mut page = Page::new(&home, "one").unwrap();
        let script = page.beside("command", "", true).unwrap();
        let file = page.file.clone();
        let named = |ending: &str| {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            file.with_file_name(format!("{ending}{name}"))
        };
        // Glut's own files and a copy of how it was hold nothing new.
        std::fs::write(named("").with_extension("md~"), "one").unwrap();
        assert!(!page.has_unsaved(None));
        let swaps = home.join("swap");
        std::fs::create_dir_all(&swaps).unwrap();
        assert!(!page.has_unsaved(Some(&swaps)));
        let far = file.to_string_lossy().replace('/', "%");
        std::fs::write(swaps.join(format!("{far}.swp")), "two").unwrap();
        assert!(page.has_unsaved(Some(&swaps)));

        let swap = named(".").with_extension("md.swp");
        std::fs::write(&swap, "two").unwrap();
        // Nothing saved, or the file cut to nothing as the editor died: the input stays, and the way back is told.
        for left in ["one", ""] {
            std::fs::write(&file, left).unwrap();
            let said = page.back("vim", Some("129"), None).unwrap_err();
            assert!(said.contains(&file.display().to_string()), "{said}");
        }
        std::fs::write(&file, "saved").unwrap();
        let back = page.back("vim", Some("129"), None).unwrap();
        assert_eq!(back.text.as_deref(), Some("saved"));
        assert!(back.note.unwrap().contains(&file.display().to_string()));
        drop(page);
        assert!(file.exists() && swap.exists() && !script.exists());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_program_that_does_not_wait_leaves_the_file_to_the_owner() {
        let home = home("at-once");
        let soon = Some(Duration::from_millis(300));
        let mut page = Page::new(&home, "one").unwrap();
        // A quick `:q` in an editor that waits is what it looks like.
        assert_eq!(page.back("nvim {file}", None, soon), Ok(Back::default()));
        assert_eq!(page.back("gvim {file}", None, soon), Ok(Back::default()));
        let file = page.file.clone();
        for hands_on in ["open -t {file}", "nvim --server /tmp/s --remote {file}"] {
            let said = page.back(hands_on, None, soon).unwrap_err();
            assert!(said.contains(&file.display().to_string()), "{said}");
        }
        assert!(is_waited_for("gvim --remote-wait {file}"));
        drop(page);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "one");
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn what_was_left_behind_goes_after_a_week_and_nothing_else_does() {
        let home = home("sweep");
        for name in ["message-1-2-3.md", ".message-1-2-3.md.swp", "other.md"] {
            std::fs::write(home.join(name), "words").unwrap();
        }
        let names = || {
            let found = std::fs::read_dir(&home).unwrap().flatten();
            let mut names: Vec<_> = found.map(|entry| entry.file_name()).collect();
            names.sort();
            names
        };
        let now = SystemTime::now();
        assert_eq!(
            old(&home, now + KEPT - Duration::from_secs(60)),
            Vec::<PathBuf>::new()
        );
        for left in old(&home, now + KEPT + Duration::from_secs(60)) {
            std::fs::remove_file(left).unwrap();
        }
        assert_eq!(names(), ["other.md"]);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn an_editor_with_a_window_is_told_to_wait_once() {
        for (template, told) in [
            ("code {file}", "code --wait {file}"),
            ("/usr/local/bin/code", "/usr/local/bin/code --wait"),
            ("code -w {file}", "code -w {file}"),
            ("zed --wait {file}:{line}", "zed --wait {file}:{line}"),
            ("mvim +{line} {file}", "mvim -f +{line} {file}"),
            ("nvim +{line} {file}", "nvim +{line} {file}"),
        ] {
            assert_eq!(waits(template), told);
        }
        assert!(has_window("cursor -g {file}") && !has_window("nvim {file}"));
        assert!(has_window("\"/My Apps/code\" {file}"));
        assert_eq!(
            waits("\"/My Apps/code\" {file}"),
            "\"/My Apps/code\" --wait {file}"
        );
        assert_eq!(has_window(r"C:\x\Code.exe {file}"), cfg!(windows));
        // Every one offered that has a window says so, or it would come up in a terminal.
        for (program, template) in prefs::EDITORS {
            assert_eq!(
                has_window(template),
                template.contains("--wait"),
                "{program}"
            );
        }
    }
}
