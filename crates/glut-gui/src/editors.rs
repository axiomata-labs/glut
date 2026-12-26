//! The owner's own editor, started from the window for a message ([`glut_app::editing`]): one with a window of its own
//! at once, any other — Neovim, Vim, Helix … — in a terminal of the owner's. How it ended is asked for now and then: an
//! editor may stay open for hours, and no thread waits on it.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use glut_app::editing::{self, Back, Page};
use glut_app::tr;

use crate::texts::{fill, t};

/// How a terminal starts what is handed to it: the words before the script. None where macOS opens the script with it
/// instead, which shows it in a new window of the one that runs already.
type Handed = Option<&'static [&'static str]>;

/// The terminals known: the ones an owner installed on their own first, of them those that ask nothing.
#[cfg(target_os = "macos")]
const TERMINALS: [(&str, Handed); 6] = [
    // Each its own process, which ends with its window.
    (
        "kitty",
        Some(&["-o", "macos_quit_when_last_window_closed=yes"]),
    ),
    ("WezTerm", Some(&["start", "--always-new-process", "--"])),
    ("Alacritty", Some(&["-e"])),
    ("iTerm", None),
    // It asks before it runs the script. A process of its own would bring the owner's windows back a second time, stay
    // for them, and change what Ghostty keeps for its next start.
    ("Ghostty", None),
    ("Terminal", None),
];
#[cfg(not(target_os = "macos"))]
const TERMINALS: [(&str, Handed); 10] = [
    ("ghostty", Some(&["-e"])),
    ("kitty", Some(&[])),
    ("wezterm", Some(&["start", "--always-new-process", "--"])),
    ("alacritty", Some(&["-e"])),
    ("foot", Some(&[])),
    ("konsole", Some(&["-e"])),
    ("gnome-terminal", Some(&["--wait", "--"])),
    ("xfce4-terminal", Some(&["-x"])),
    ("x-terminal-emulator", Some(&["-e"])),
    ("xterm", Some(&["-e"])),
];

/// A terminal of the owner's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terminal {
    pub name: &'static str,
    /// The app, or the program.
    path: PathBuf,
    handed: Handed,
}

/// The terminals there are, the one to use first where the owner named none.
pub fn terminals() -> Vec<Terminal> {
    if !cfg!(target_os = "macos") {
        let here = glut::programs::here();
        return found(|name| glut::programs::find(name, &here));
    }
    let own = std::env::var_os("HOME").map(|home| Path::new(&home).join("Applications"));
    let all = ["/Applications", "/System/Applications/Utilities"].map(PathBuf::from);
    let folders: Vec<PathBuf> = all.into_iter().chain(own).collect();
    found(|name| app_in(&folders, name))
}

/// The terminals `place` has a place for.
fn found(place: impl Fn(&str) -> Option<PathBuf>) -> Vec<Terminal> {
    let found = TERMINALS.iter().filter_map(|(name, handed)| {
        Some(Terminal {
            name,
            path: place(name)?,
            handed: *handed,
        })
    });
    found.collect()
}

/// The app `name` in the first of `folders` that has it.
fn app_in(folders: &[PathBuf], name: &str) -> Option<PathBuf> {
    let mut places = folders
        .iter()
        .map(|folder| folder.join(format!("{name}.app")));
    places.find(|place| place.exists())
}

impl Terminal {
    /// What starts `script` in it.
    fn command(&self, script: &Path) -> Command {
        if !cfg!(target_os = "macos") {
            let mut command = Command::new(&self.path);
            command
                .args(self.handed.unwrap_or_default())
                .arg(script)
                .env("PATH", glut::programs::path(&glut::programs::here()));
            return command;
        }
        let mut command = Command::new("/usr/bin/open");
        match self.handed {
            Some(words) => command
                .arg("-na")
                .arg(&self.path)
                .arg("--args")
                .args(words)
                .arg(script),
            None => command.arg("-a").arg(&self.path).arg(script),
        };
        command
    }
}

/// How long a terminal may take until it runs what it was handed: past it, it asks the owner first, or never will.
const BEGINS: Duration = Duration::from_secs(10);

/// A message on its way through the owner's editor.
pub struct Writing {
    page: Page,
    /// The editor's name, as the owner knows it.
    pub name: String,
    /// How it was started.
    template: String,
    /// The editor, or what opens the terminal it runs in.
    child: Child,
    began: Instant,
    script: Option<Script>,
    /// The terminal it was handed to.
    terminal: Option<&'static str>,
}

/// What the script in a terminal says of itself.
struct Script {
    /// Its process, once it runs.
    runs: PathBuf,
    /// How its editor ended.
    ended: PathBuf,
}

impl Script {
    /// Whether it began and is no more, though it never said how its editor ended: its terminal died, and it too.
    fn died(&self) -> bool {
        let process = std::fs::read_to_string(&self.runs).unwrap_or_default();
        let process = process.strip_suffix('\n').and_then(|id| id.parse().ok());
        process
            .and_then(rustix::process::Pid::from_raw)
            .is_some_and(|id| {
                rustix::process::test_kill_process(id) == Err(rustix::io::Errno::SRCH)
            })
    }

    /// How long its editor was open.
    fn took(&self) -> Option<Duration> {
        let at = |path: &Path| {
            std::fs::metadata(path)
                .and_then(|meta| meta.modified())
                .ok()
        };
        at(&self.ended)?.duration_since(at(&self.runs)?).ok()
    }
}

impl Writing {
    /// Opens `text` in the editor of `template` — in `terminal` where it has no window of its own —, working in
    /// `folder`.
    ///
    /// # Errors
    ///
    /// Why it could not.
    pub fn start(
        home: &Path,
        text: &str,
        template: &str,
        terminal: Option<&Terminal>,
        folder: &Path,
    ) -> Result<Self, String> {
        let mut page = Page::new(home, text)?;
        let (program, args) = page
            .command(template)
            .ok_or_else(|| tr!(editor_empty).to_string())?;
        let name = editing::name(template);
        let (mut command, script) = if editing::has_window(template) {
            let mut command = glut::programs::own(&program, folder);
            command.args(&args);
            (command, None)
        } else {
            let terminal = terminal.ok_or_else(|| fill(t().no_terminal, &[("name", &name)]))?;
            let says = Script {
                runs: page.beside("runs", "", false)?,
                ended: page.beside("ended", "", false)?,
            };
            // The terminal reads the owner's profile first: the script names what Glut found.
            let path = glut::programs::path(folder).to_string_lossy().into_owned();
            let program = glut::programs::named(&program, folder);
            let program = program.to_string_lossy().into_owned();
            let words = std::iter::once(&program).chain(&args);
            let script = script(words, &path, folder, &says);
            let script = page.beside("command", &script, true)?;
            (terminal.command(&script), Some(says))
        };
        // A folder that is gone meanwhile is no reason to have no editor.
        let child = command
            .current_dir(if folder.is_dir() { folder } else { home })
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let child = child
            .map_err(|err| tr!(editor_unstartable, program = name, reason = err).to_string())?;
        Ok(Self {
            page,
            name,
            template: template.to_owned(),
            child,
            began: Instant::now(),
            terminal: script
                .is_some()
                .then(|| terminal.map(|one| one.name))
                .flatten(),
            script,
        })
    }

    /// One called `name` that opens nothing, for a picture.
    #[cfg(feature = "shots")]
    pub fn pose(home: &Path, name: &str) -> Result<Self, String> {
        Ok(Self {
            page: Page::new(home, "")?,
            name: name.to_owned(),
            child: Command::new("true")
                .spawn()
                .map_err(|err| err.to_string())?,
            template: name.to_owned(),
            began: Instant::now(),
            script: None,
            terminal: None,
        })
    }

    /// What came of the message, once the editor ended — or why it stays as it was; `None` while it runs.
    pub fn over(&mut self) -> Option<Result<Back, String>> {
        let child = self.child.try_wait();
        let Some(script) = &self.script else {
            let badly = match child {
                Ok(None) => return None,
                Ok(Some(status)) => (!status.success()).then(|| status.to_string()),
                Err(err) => Some(err.to_string()),
            };
            let took = self.began.elapsed();
            return Some(self.page.back(&self.template, badly.as_deref(), Some(took)));
        };
        // Written whole or not yet: the line's end comes last. Whether the script lives is asked before: one that ends
        // meanwhile has written by then.
        let died = script.died();
        let code = std::fs::read_to_string(&script.ended).unwrap_or_default();
        let badly = match (code.strip_suffix('\n'), child) {
            (Some("0"), _) => None,
            (Some(code), _) => Some(code.to_owned()),
            (None, _) if died => Some(tr!(editor_status_gone).to_owned()),
            // The terminal itself did not open; one that did may well go on alone.
            (None, Ok(Some(status))) if !status.success() => Some(status.to_string()),
            _ => return None,
        };
        let took = script.took();
        Some(self.page.back(&self.template, badly.as_deref(), took))
    }

    /// The terminal that has not begun with it, long after it was handed over.
    pub fn unbegun(&self) -> Option<&'static str> {
        self.unbegun_after(BEGINS)
    }

    fn unbegun_after(&self, most: Duration) -> Option<&'static str> {
        let runs = &self.script.as_ref()?.runs;
        let silent = std::fs::metadata(runs).is_ok_and(|runs| runs.len() == 0);
        self.terminal
            .filter(|_| silent && self.began.elapsed() >= most)
    }

    /// What the owner saved so far, where that is more than what is known here.
    pub fn saved(&mut self) -> Option<String> {
        self.page.saved()
    }

    /// The message's file is left to the owner; where it is.
    pub fn stays(&mut self) -> &Path {
        self.page.stays()
    }
}

/// What the terminal runs: the editor's `words` with the owner's `path` in `folder` — where that is gone, at home —,
/// and into the files of `says` that it runs and how the editor ended, also where its window was closed, which ends the
/// editor alone.
fn script<'a>(
    words: impl Iterator<Item = &'a String>,
    path: &str,
    folder: &Path,
    says: &Script,
) -> String {
    let words: Vec<String> = words.map(|word| quoted(word)).collect();
    format!(
        "#!/bin/sh\ntrap : HUP INT TERM\necho $$ > {}\nPATH={}\nexport PATH\ncd {} || cd\n{}\necho $? > {}\n",
        quoted(&says.runs.to_string_lossy()),
        quoted(path),
        quoted(&folder.to_string_lossy()),
        words.join(" "),
        quoted(&says.ended.to_string_lossy()),
    )
}

/// `word` as a shell takes it whole.
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

#[cfg(test)]
pub mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let home =
            std::env::temp_dir().join(format!("glut-gui-editors-{tag}-{}", std::process::id()));
        std::fs::remove_dir_all(&home).ok();
        std::fs::create_dir_all(&home).expect("a folder");
        home
    }

    /// A program at `path` that does `does`. A process of its own writes it: one this process had open would stay so in
    /// whatever another test starts meanwhile, and Linux runs no file that is open to be written.
    pub fn runnable(path: &Path, does: &str) {
        let wrote = Command::new("/bin/sh")
            .args([
                "-c",
                "printf '#!/bin/sh\n%s\n' \"$2\" > \"$1\" && chmod 700 \"$1\"",
                "sh",
            ])
            .arg(path)
            .arg(does)
            .status();
        assert!(wrote.expect("a shell").success(), "{}", path.display());
    }

    /// An editor that runs `does` on the file, called `name`, with a blank and a quote in its path.
    fn editor(home: &Path, name: &str, does: &str) -> String {
        let path = home.join(name);
        runnable(&path, does);
        path.display().to_string()
    }

    /// A terminal nobody sees: a shell that runs what it is handed.
    fn unseen(home: &Path) -> PathBuf {
        PathBuf::from(editor(home, "terminal", "exec \"$@\""))
    }

    fn over(writing: &mut Writing) -> Result<Back, String> {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(over) = writing.over() {
                return over;
            }
            assert!(Instant::now() < until, "it never ends");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_message_comes_back_from_an_editor_with_a_window() {
        let home = scratch("window");
        let changes = editor(&home, "code", "echo \"$@\" > said; echo two >> \"$2\"");
        let mut writing = Writing::start(&home, "one\n", &changes, None, &home).expect("started");
        assert_eq!(writing.name, "code");
        let back = over(&mut writing).expect("it ended well");
        assert_eq!((back.text.as_deref(), back.note), (Some("one\ntwo"), None));
        let said = std::fs::read_to_string(home.join("said")).expect("in the folder");
        assert!(said.starts_with("--wait "), "{said}");

        // The session's folder is gone: the editor opens all the same.
        let fails = editor(&home, "zed", "exit 3");
        let gone = home.join("gone");
        let mut writing = Writing::start(&home, "one", &fails, None, &gone).expect("started");
        let reason = over(&mut writing).expect_err("it failed");
        assert!(reason.contains("zed"), "{reason}");
        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn one_without_a_window_needs_a_terminal() {
        let home = scratch("none");
        let none = Writing::start(&home, "one", "nvim {file}", None, &home).err();
        assert!(none.expect("no terminal").contains("nvim"));
        let gone = Terminal {
            name: "gone",
            path: home.join("gone"),
            handed: Some(&[]),
        };
        let mut writing = Writing::start(&home, "one", "nvim {file}", Some(&gone), &home);
        // macOS says so once `open` looked for it, elsewhere the start itself fails.
        let reason = match &mut writing {
            Ok(writing) => over(writing).expect_err("no such app"),
            Err(reason) => reason.clone(),
        };
        assert!(reason.contains("nvim"), "{reason}");
        drop(writing);
        let left = std::fs::read_dir(home.join(".glut/tmp")).expect("the folder");
        assert_eq!(left.count(), 0);
        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn the_script_says_how_the_editor_ended() {
        let home = scratch("it's a script");
        let folder = home.join("pro ject");
        std::fs::create_dir_all(&folder).expect("a folder");
        let says = Script {
            runs: home.join("runs"),
            ended: home.join("ended"),
        };
        let run = |does: &str| {
            std::fs::remove_file(&says.ended).ok();
            let words = ["sh".to_owned(), "-c".to_owned(), does.to_owned()];
            let script = script(words.iter(), "/usr/bin:/bin", &folder, &says);
            let mut shell = Command::new(unseen(&home));
            shell
                .args(["/bin/sh", "-c", &script])
                .status()
                .expect("it runs");
            std::fs::read_to_string(&says.ended).expect("said")
        };
        assert_eq!(run("pwd > where; test \"$PATH\" = /usr/bin:/bin"), "0\n");
        let place = std::fs::read_to_string(folder.join("where")).expect("in the folder");
        assert!(place.trim_end().ends_with("pro ject"));
        assert_eq!(run("exit 1"), "1\n");
        // The terminal's window is closed: its shell and the editor hear of it, and it is said all the same.
        assert_ne!(run("kill -HUP $PPID $$; sleep 5"), "0\n");
        // The project's folder is gone: the message is written all the same.
        std::fs::remove_dir_all(&folder).expect("gone");
        assert_eq!(run("true"), "0\n");
        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn a_terminal_that_dies_keeps_nobody_waiting_and_what_was_saved_comes_back() {
        let home = scratch("died");
        // It saves, and then its script is killed with it: nobody says how it ended.
        let dies = editor(&home, "ed", "echo two >> \"$1\"; kill -KILL $PPID");
        let writing = |does: &str| {
            let mut page = Page::new(&home, "one\n").expect("a page");
            let (program, args) = page.command(does).expect("a command");
            let says = Script {
                runs: page.beside("runs", "", false).expect("a file"),
                ended: page.beside("ended", "", false).expect("a file"),
            };
            let words = std::iter::once(&program).chain(&args);
            let script = script(words, "/usr/bin:/bin", &home, &says);
            // What opened the terminal is long done.
            let child = Command::new("true").spawn().expect("it runs");
            let mut writing = Writing {
                page,
                name: "ed".to_owned(),
                template: does.to_owned(),
                child,
                began: Instant::now(),
                script: Some(says),
                terminal: Some("kitty"),
            };
            assert!(writing.over().is_none(), "not begun yet");
            assert_eq!(writing.unbegun(), None, "it may take a moment");
            assert_eq!(writing.unbegun_after(Duration::ZERO), Some("kitty"));
            let ran = Command::new("/bin/sh").args(["-c", &script]).status();
            assert_eq!(writing.unbegun_after(Duration::ZERO), None);
            (writing.over(), ran.expect("it runs").success())
        };
        let (over, ran) = writing(&dies);
        assert!(!ran);
        let back = over.expect("known to be over").expect("saved");
        assert_eq!(back.text.as_deref(), Some("one\ntwo"));
        assert!(back.note.is_some());
        let (over, _) = writing(&editor(&home, "ed", "kill -KILL $PPID"));
        assert!(over.expect("known to be over").is_err());
        // One that hands the file on and returns: the owner hears where it is, and it stays there.
        let (over, _) = writing(&editor(&home, "opens", "true"));
        let said = over.expect("over").expect_err("it does not wait");
        assert!(said.contains(".glut/tmp/message-"), "{said}");
        std::fs::remove_dir_all(home).ok();
    }

    #[test]
    fn the_terminals_there_are_found_in_the_order_they_are_liked() {
        let home = scratch("found");
        let last = TERMINALS.len() - 1;
        for (name, _) in [TERMINALS[last], TERMINALS[1]] {
            std::fs::create_dir_all(home.join(format!("{name}.app"))).expect("an app");
        }
        let folders = [home.join("none"), home.clone()];
        let found = found(|name| app_in(&folders, name));
        let names: Vec<_> = found.iter().map(|terminal| terminal.name).collect();
        assert_eq!(names, [TERMINALS[1].0, TERMINALS[last].0]);
        let command = found[0].command(Path::new("/a script"));
        let words: Vec<_> = command.get_args().collect();
        assert_eq!(words.last().copied(), Some("/a script".as_ref()));
        std::fs::remove_dir_all(home).ok();
    }
}
