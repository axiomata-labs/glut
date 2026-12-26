//! The owner's own editor, started from the window for a message ([`glut_app::editing`]): one with a window of its own
//! at once, any other — Neovim, Vim, Helix … — in a terminal of the owner's. How it ended is asked for now and then: an
//! editor may stay open for hours, and no thread waits on it.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use glut_app::editing::{self, Back, Page};
use glut_app::{prefs, tr};

use crate::texts::{fill, t};

/// How a terminal starts what is handed to it: the words before the script. None where the system does it: macOS opens
/// the script with it, which shows it in a new window of the one that runs already, and Windows gives a program of the
/// command line a window by itself, in the terminal the owner chose for it.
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
#[cfg(windows)]
const TERMINALS: [(&str, Handed); 4] = [
    ("Windows Terminal", Some(&["-w", "new", "new-tab"])),
    ("WezTerm", Some(&["start", "--always-new-process", "--"])),
    ("Alacritty", Some(&["-e"])),
    // Always there.
    ("Windows Console", None),
];
#[cfg(not(any(target_os = "macos", windows)))]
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
    let folders: Vec<PathBuf> = if cfg!(target_os = "macos") {
        let own = std::env::var_os("HOME").map(|home| Path::new(&home).join("Applications"));
        let all = ["/Applications", "/System/Applications/Utilities"].map(PathBuf::from);
        all.into_iter().chain(own).collect()
    } else {
        let path = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&path).collect()
    };
    found_in(&folders)
}

fn found_in(folders: &[PathBuf]) -> Vec<Terminal> {
    let found = TERMINALS.iter().filter_map(|(name, handed)| {
        let file = file_of(name);
        // What the Store puts on the `PATH` (`wt.exe`) is a link only the system itself can follow.
        let is_there = |place: &PathBuf| {
            if cfg!(windows) {
                place.is_absolute() && place.symlink_metadata().is_ok()
            } else {
                place.exists()
            }
        };
        let mut places = folders.iter().map(|folder| folder.join(&file));
        Some(Terminal {
            name,
            path: places.find(is_there)?,
            handed: *handed,
        })
    });
    found.collect()
}

/// The file of the terminal called `name`.
fn file_of(name: &str) -> String {
    match name {
        "Windows Terminal" => "wt.exe".to_owned(),
        "Windows Console" => "conhost.exe".to_owned(),
        _ if cfg!(target_os = "macos") => format!("{name}.app"),
        _ => format!("{name}{}", std::env::consts::EXE_SUFFIX),
    }
}

impl Terminal {
    /// What starts `script` in it.
    #[cfg(windows)]
    fn command(&self, script: &Path) -> Command {
        // Read by PowerShell itself: a machine may let it run no script's file.
        let run = format!(
            "& ([scriptblock]::Create([IO.File]::ReadAllText({})))",
            quoted(&script.to_string_lossy())
        );
        let shell = glut::powershell::program();
        let mut command = match self.handed {
            Some(words) => {
                let mut command = Command::new(&self.path);
                command.args(words).arg(shell);
                command
            }
            None => Command::new(shell),
        };
        command.args(["-NoLogo", "-NoProfile", "-Command", &run]);
        command
    }

    /// What starts `script` in it.
    #[cfg(not(windows))]
    fn command(&self, script: &Path) -> Command {
        if !cfg!(target_os = "macos") {
            let mut command = Command::new(&self.path);
            command.args(self.handed.unwrap_or_default()).arg(script);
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

/// What was started: the editor, or what opens the terminal it runs in.
enum Started {
    Program(Child),
    #[cfg(windows)]
    InConsole(glut::desktop::InConsole),
}

impl Started {
    fn ended(&mut self) -> std::io::Result<Option<ExitStatus>> {
        match self {
            Self::Program(child) => child.try_wait(),
            #[cfg(windows)]
            Self::InConsole(runs) => runs.ended(),
        }
    }
}

/// Starts `command` in `folder` with no input or output of this program's — `alone`: in a window Windows opens for it.
fn start(mut command: Command, folder: &Path, alone: bool) -> std::io::Result<Started> {
    #[cfg(windows)]
    if alone {
        // No test opens a window.
        let hidden = cfg!(test);
        return glut::desktop::InConsole::start(&command, folder, hidden).map(Started::InConsole);
    }
    debug_assert!(!alone, "only Windows opens a window by itself");
    command
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(Started::Program)
}

/// Starts the editor of `template` on what its `words` name — in `terminal` where it has no window of its own —, working
/// in `folder`. What the terminal is handed lies beside `page`.
fn launch(
    words: Option<(String, Vec<String>)>,
    page: &mut Page,
    home: &Path,
    template: &str,
    terminal: Option<&Terminal>,
    folder: &Path,
) -> Result<(Started, Option<Script>), String> {
    let (program, args) = words.ok_or_else(|| tr!(editor_empty).to_string())?;
    let name = editing::name(template);
    let (command, script) = if editing::has_window(template) {
        let mut command = Command::new(glut::ambient::program(&program));
        command.args(&args);
        (command, None)
    } else {
        let terminal = terminal.ok_or_else(|| fill(t().no_terminal, &[("name", &name)]))?;
        let says = Script {
            runs: page.beside("runs", "", false)?,
            ended: page.beside("ended", "", false)?,
        };
        let path = std::env::var("PATH").unwrap_or_default();
        let program = match glut::ambient::find_program(&program) {
            Some(place) if cfg!(windows) => place.to_string_lossy().into_owned(),
            // Said here: what looks for it in the terminal would look in the folder it works in, too.
            None if cfg!(windows) => {
                let reason = std::io::Error::from_raw_os_error(2);
                return Err(tr!(editor_unstartable, program = name, reason = reason).to_string());
            }
            _ => program,
        };
        let words = std::iter::once(&program).chain(&args);
        let script = script(words, &path, folder, &says);
        let ending = if cfg!(windows) { "ps1" } else { "command" };
        let script = page.beside(ending, &script, true)?;
        (terminal.command(&script), Some(says))
    };
    // A folder that is gone meanwhile is no reason to have no editor.
    let folder = if folder.is_dir() { folder } else { home };
    let by_system = script.is_some() && terminal.is_some_and(|one| one.handed.is_none());
    let started = start(command, folder, cfg!(windows) && by_system)
        .map_err(|err| tr!(editor_unstartable, program = name, reason = err).to_string())?;
    Ok((started, script))
}

/// A file of the owner's that was opened in their editor: what they do there is theirs, nothing of it comes back here.
pub struct Opened {
    started: Started,
    script: Option<Script>,
    /// What the terminal is handed lies beside it until the editor ended.
    _page: Page,
}

impl Opened {
    /// Opens `file` at `line` in the editor of `template` — in `terminal` where it has no window of its own —, working
    /// in `folder`.
    ///
    /// # Errors
    ///
    /// Why it could not.
    pub fn start(
        home: &Path,
        (file, line): (&Path, usize),
        template: &str,
        terminal: Option<&Terminal>,
        folder: &Path,
    ) -> Result<Self, String> {
        let mut page = Page::new(home, "")?;
        let words = prefs::editor_command(template, file, line);
        let (started, script) = launch(words, &mut page, home, template, terminal, folder)?;
        Ok(Self {
            started,
            script,
            _page: page,
        })
    }

    /// Whether the editor ended, as far as it says so.
    pub fn is_over(&mut self) -> bool {
        let ended = self.started.ended();
        let Some(script) = &self.script else {
            return !matches!(ended, Ok(None));
        };
        let said = std::fs::metadata(&script.ended).map_or(true, |said| said.len() > 0);
        said || script.died() || matches!(ended, Ok(Some(status)) if !status.success())
    }
}

/// A message on its way through the owner's editor.
pub struct Writing {
    page: Page,
    /// The editor's name, as the owner knows it.
    pub name: String,
    /// How it was started.
    template: String,
    started: Started,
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
        process.is_some_and(glut::processes::has_ended)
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
        let words = page.command(template);
        let (started, script) = launch(words, &mut page, home, template, terminal, folder)?;
        Ok(Self {
            page,
            name: editing::name(template),
            template: template.to_owned(),
            started,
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
            started: start(nothing(), home, false).map_err(|err| err.to_string())?,
            template: name.to_owned(),
            began: Instant::now(),
            script: None,
            terminal: None,
        })
    }

    /// What came of the message, once the editor ended — or why it stays as it was; `None` while it runs.
    pub fn over(&mut self) -> Option<Result<Back, String>> {
        let ended = self.started.ended();
        let Some(script) = &self.script else {
            let badly = match ended {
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
        let badly = match (code.strip_suffix('\n'), ended) {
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

/// A program that does nothing and ends well.
#[cfg(any(all(test, unix), feature = "shots"))]
fn nothing() -> Command {
    if cfg!(windows) {
        let mut command = Command::new(glut::ambient::system_program("cmd.exe"));
        command.args(["/d", "/c", "exit"]);
        command
    } else {
        Command::new("true")
    }
}

/// What the terminal runs: the editor's `words` with the owner's `path` in `folder` — where that is gone, at home —,
/// and into the files of `says` that it runs and how the editor ended, also where its window was closed, which ends the
/// editor alone.
#[cfg(not(windows))]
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
#[cfg(not(windows))]
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// What the terminal runs, for PowerShell. Where its window is closed Windows ends the script with it: nobody says then
/// how the editor ended, and that the script is gone shows.
#[cfg(windows)]
fn script<'a>(
    mut words: impl Iterator<Item = &'a String>,
    path: &str,
    folder: &Path,
    says: &Script,
) -> String {
    let program = words.next().map_or("", String::as_str);
    let (program, args) = line(program, words);
    let folder = quoted(&folder.to_string_lossy());
    let (key, on) = glut::ambient::NOT_FROM_HERE;
    // Not by `&`, which waits for no program with a window of its own (Notepad), and hands a batch file's words on as
    // they are.
    format!(
        "[IO.File]::WriteAllText({runs}, \"$PID`n\")\n\
         $env:PATH = {path}\n\
         $env:{key} = '{on}'\n\
         $code = 1\n\
         $how = New-Object Diagnostics.ProcessStartInfo {program}, {args}\n\
         $how.UseShellExecute = $false\n\
         $how.WorkingDirectory = if ([IO.Directory]::Exists({folder})) {{ {folder} }} else {{ $HOME }}\n\
         try {{ $run = [Diagnostics.Process]::Start($how); $run.WaitForExit(); $code = $run.ExitCode }}\n\
         catch {{ $_ | Out-Host }}\n\
         [IO.File]::WriteAllText({ended}, \"$code`n\")\n\
         exit 0\n",
        runs = quoted(&says.runs.to_string_lossy()),
        path = quoted(path),
        program = quoted(&program),
        args = quoted(&args),
        ended = quoted(&says.ended.to_string_lossy()),
    )
}

/// What Windows is to start for `program` with `args`, and the line it hands over: every word in quotes, so that `&` is
/// no sign of a batch file's `cmd` either.
#[cfg(windows)]
fn line<'a>(program: &str, args: impl Iterator<Item = &'a String>) -> (String, String) {
    let in_quotes = |word: &String| glut::desktop::in_quotes(word.as_ref());
    let args = args.map(|arg| in_quotes(arg).to_string_lossy().into_owned());
    let args: Vec<String> = args.collect();
    let args = args.join(" ");
    let ending = Path::new(program).extension().unwrap_or_default();
    if !["cmd", "bat"]
        .iter()
        .any(|batch| ending.eq_ignore_ascii_case(batch))
    {
        return (program.to_owned(), args);
    }
    // `%` names a variable even in quotes; this names an empty one, and leaves the sign (as Rust's own library does).
    let line = format!("\"{program}\" {args}").replace('%', "%%cd:~,%");
    let cmd = glut::ambient::system_program("cmd.exe");
    let cmd = cmd.to_string_lossy().into_owned();
    (cmd, format!("/e:ON /v:OFF /d /c \"{line}\""))
}

/// `word` as PowerShell takes it whole: it takes a curly quote for a straight one.
#[cfg(windows)]
fn quoted(word: &str) -> String {
    let mut out = String::from("'");
    for c in word.chars() {
        if matches!(c, '\'' | '\u{2018}'..='\u{201b}') {
            out.push(c);
        }
        out.push(c);
    }
    out + "'"
}

#[cfg(test)]
pub mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let home =
            std::env::temp_dir().join(format!("glut-gui-editors-{tag}-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        std::fs::remove_dir_all(&home).ok();
        std::fs::create_dir_all(&home).expect("a folder");
        home
    }

    /// Git's shell, which runs what the tests' editors do.
    #[cfg(windows)]
    fn shell() -> PathBuf {
        let git = glut::ambient::find_program("git").expect("git");
        // Its programs lie in several of its folders (`cmd`, `mingw64\bin`).
        let mut shells = git.ancestors().map(|folder| folder.join(r"bin\sh.exe"));
        shells.find(|shell| shell.is_file()).expect("its shell")
    }

    /// A program at `path`, with the ending Windows knows one by, that does `does`.
    #[cfg(windows)]
    pub fn runnable(path: &Path, does: &str) {
        let script = path.with_extension("sh");
        std::fs::write(&script, format!("{does}\n")).expect("a script");
        let starts = format!("@\"{}\" \"{}\" %*\r\n", shell().display(), script.display());
        std::fs::write(path.with_extension("cmd"), starts).expect("a program");
    }

    /// A program at `path` that does `does`. A process of its own writes it: one this process had open would stay so in
    /// whatever another test starts meanwhile, and Linux runs no file that is open to be written.
    #[cfg(unix)]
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
    #[cfg(unix)]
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

    /// Windows' own console, with no window here: what stands in the script runs as in any terminal.
    #[cfg(windows)]
    #[test]
    fn an_editor_in_a_console_brings_the_message_back() {
        let home = scratch("it's a console");
        let system = glut::ambient::system_program("conhost.exe");
        let terminals = found_in(&[system.parent().expect("its folder").to_path_buf()]);
        let console = terminals.last().expect("always there");
        assert_eq!(console.name, "Windows Console");
        let folder = home.join("pro ject");
        std::fs::create_dir_all(&folder).expect("a folder");
        let changes = "pwd > where; echo two >> \"$1\"";
        let ed = format!("\"{}\" {{file}}", editor(&home, "ed", changes));
        let mut writing =
            Writing::start(&home, "one\n", &ed, Some(console), &folder).expect("started");
        let back = over(&mut writing).expect("it ended well");
        assert_eq!((back.text.as_deref(), back.note), (Some("one\ntwo"), None));
        let place = std::fs::read_to_string(folder.join("where")).expect("in the folder");
        assert!(place.trim_end().ends_with("pro ject"), "{place}");

        // A program with a window of its own is waited for all the same.
        let windowed = "powershell -NoProfile -WindowStyle Hidden -Command \
                        \"Start-Sleep 1; Add-Content -LiteralPath '{file}' two\"";
        // Its own quotes hold no path with one in it.
        let plain = scratch("a console");
        let mut writing =
            Writing::start(&plain, "one\n", windowed, Some(console), &folder).expect("started");
        let back = over(&mut writing).expect("it ended well");
        assert_eq!(back.text.as_deref(), Some("one\ntwo"));
        drop(writing);
        std::fs::remove_dir_all(plain).ok();

        let fails = format!("\"{}\" {{file}}", editor(&home, "bad", "exit 3"));
        let mut writing =
            Writing::start(&home, "one", &fails, Some(console), &folder).expect("started");
        let said = over(&mut writing).expect_err("it failed");
        assert!(said.contains("bad") && said.contains('3'), "{said}");
        // The terminal's window is closed over it, with something saved.
        let waits = editor(&home, "waits", "echo two >> \"$1\"; echo > there; sleep 30");
        let waits = format!("\"{waits}\" {{file}}");
        let mut writing =
            Writing::start(&home, "one\n", &waits, Some(console), &folder).expect("started");
        let until = Instant::now() + Duration::from_secs(20);
        while !folder.join("there").exists() {
            assert!(Instant::now() < until, "it never begins");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(writing.over().is_none());
        let runs = &writing.script.as_ref().expect("in a terminal").runs;
        let runs = std::fs::read_to_string(runs).expect("it runs");
        let ends = Command::new(glut::ambient::system_program("taskkill.exe"))
            .args(["/f", "/t", "/pid", runs.trim()])
            .output();
        // It fails where one of them ended by itself meanwhile: what counts is that the window's end is seen.
        println!("{:?}", ends.expect("asked"));
        let back = over(&mut writing).expect("saved");
        assert_eq!(back.text.as_deref(), Some("one\ntwo"));
        assert!(back.note.is_some());
        std::fs::remove_dir_all(home).ok();
    }

    #[cfg(windows)]
    #[test]
    fn the_words_of_a_line_stay_whole() {
        let args = ["+3", r"C:\R&D x\", r#"a "b" 50%"#].map(str::to_owned);
        assert_eq!(
            line(r"C:\nvim.exe", args.iter()),
            (
                r"C:\nvim.exe".to_owned(),
                r#""+3" "C:\R&D x\\" "a \"b\" 50%""#.to_owned()
            )
        );
        let (program, line) = line(r"C:\my vim\vim.BAT", args[..2].iter());
        assert!(program.ends_with("cmd.exe"), "{program}");
        assert_eq!(
            line,
            r#"/e:ON /v:OFF /d /c ""C:\my vim\vim.BAT" "+3" "C:\R&D x\\"""#
        );
    }

    #[cfg(unix)]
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

    #[cfg(unix)]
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
            let started = start(nothing(), &home, false).expect("it runs");
            let mut writing = Writing {
                page,
                name: "ed".to_owned(),
                template: does.to_owned(),
                started,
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
            std::fs::create_dir_all(home.join(file_of(name))).expect("an app");
        }
        let found = found_in(&[home.join("none"), home.clone()]);
        let names: Vec<_> = found.iter().map(|terminal| terminal.name).collect();
        assert_eq!(names, [TERMINALS[1].0, TERMINALS[last].0]);
        let command = found[0].command(Path::new("/a script"));
        let words: Vec<_> = command.get_args().collect();
        let last = words.last().expect("words").to_string_lossy();
        if cfg!(windows) {
            assert!(last.contains("ReadAllText('/a script')"), "{last}");
        } else {
            assert_eq!(last, "/a script");
        }
        std::fs::remove_dir_all(home).ok();
    }
}
