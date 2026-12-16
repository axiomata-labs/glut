//! The login shell's `PATH` for a window started from its icon, after Lohe's module of the same name.
//!
//! The Finder and the Dock start an app with `/usr/bin:/bin:/usr/sbin:/sbin`, which holds nothing of Homebrew's,
//! cargo's or npm's. The agent's commands read the owner's profile anyway (`glut::tools::shell`), but what Glut starts
//! by name itself — language servers, MCP servers, the owner's editor — would then fail only in the installed app.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{Read as _, Seek as _};
use std::os::unix::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process_group};

/// Wraps the printed `PATH`, so whatever a shell's start-up files print (a banner, a warning) is not mistaken for it.
const MARK: &str = "__GLUT_PATH__";
/// A shell may run a slow `.zshrc`: the window does not wait on it for ever and keeps its own `PATH` then.
const TIMEOUT: Duration = Duration::from_secs(5);
/// The most read of what the start-up files print, bytes.
const MOST_SAID: u64 = 1 << 20;

/// Puts the login shell's `PATH` before the process's own where the window was not started from a terminal: there the
/// shell gave it already, and an interactive one started beside it would fight over the terminal.
///
/// Must run first thing, while no other thread exists: it changes the environment.
pub fn adopt() {
    if !cfg!(target_os = "macos") || std::env::var_os("TERM").is_some() {
        return;
    }
    let Some(login) = login_shell_path() else {
        eprintln!("glut-gui: could not read the login shell's PATH; keeping the process's own");
        return;
    };
    let merged = merge(&login, &std::env::var_os("PATH").unwrap_or_default());
    // SAFETY: called first thing in `main`, before the async runtime, GPUI or any other thread exists, so nothing reads
    // the environment while it changes — what `set_var`'s contract asks for.
    unsafe { std::env::set_var("PATH", merged) };
}

fn login_shell_path() -> Option<OsString> {
    // Only a shell the system lists: whatever else `SHELL` names is not started with the owner's start-up files.
    let listed = std::fs::read_to_string("/etc/shells").unwrap_or_default();
    let shell = std::env::var_os("SHELL")
        .filter(|shell| known_shell(&listed, shell))
        .unwrap_or_else(|| "/bin/zsh".into());
    // `-i` as well as `-l`: `PATH` is often extended in `.zshrc` (nvm, pyenv), not only in `.zprofile`. Printed by a
    // program, since fish keeps it as a list.
    let script = format!("printf %s {MARK}; /usr/bin/printenv PATH; printf %s {MARK}");
    let mut command = Command::new(shell);
    command
        .args(["-l", "-i", "-c", &script])
        .env("TERM", "dumb");
    between_marks(&said(command, TIMEOUT)?).map(OsString::from)
}

/// What `command` prints until it ends; `None` when it takes longer than `limit`: then it ends with all it started.
///
/// Into a file, not a pipe: whatever a profile leaves running holds its output open, and a pipe would be read until
/// that ends too — the window would wait on it.
fn said(mut command: Command, limit: Duration) -> Option<String> {
    let mut output = unnamed_file()?;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(output.try_clone().ok()?)
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;
    let deadline = Instant::now() + limit;
    while child.try_wait().ok()?.is_none() {
        if Instant::now() >= deadline {
            kill_process_group(Pid::from_child(&child), Signal::KILL).ok();
            child.wait().ok();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut text = Vec::new();
    output.rewind().ok()?;
    output.take(MOST_SAID).read_to_end(&mut text).ok()?;
    Some(String::from_utf8_lossy(&text).into_owned())
}

/// A new file for this process alone, its name gone at once, so nothing of it stays behind.
fn unnamed_file() -> Option<File> {
    let path = std::env::temp_dir().join(format!("glut-gui-path-{}", std::process::id()));
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)
        .ok()?;
    std::fs::remove_file(&path).ok();
    Some(file)
}

/// What stands between the two marks.
fn between_marks(output: &str) -> Option<&str> {
    let (_, rest) = output.split_once(MARK)?;
    let (path, _) = rest.split_once(MARK)?;
    Some(path.trim()).filter(|path| !path.is_empty())
}

/// Whether `shell` is one of the lines of `/etc/shells` (`listed`).
fn known_shell(listed: &str, shell: &OsStr) -> bool {
    listed
        .lines()
        .map(str::trim)
        .any(|line| !line.is_empty() && !line.starts_with('#') && OsStr::new(line) == shell)
}

/// The login `PATH`'s folders first, then the ones only `current` has, each once. Only absolute ones: a `.` or `bin`
/// would find a program in whatever folder Glut starts it in — a project, say.
fn merge(login: &OsStr, current: &OsStr) -> OsString {
    let mut folders = Vec::<PathBuf>::new();
    for folder in std::env::split_paths(login).chain(std::env::split_paths(current)) {
        if folder.is_absolute() && !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    std::env::join_paths(folders).unwrap_or_else(|_| current.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_is_read_between_its_marks_whatever_the_profile_prints() {
        let said = format!("Welcome back\n{MARK}/opt/homebrew/bin:/usr/bin\n{MARK}bye");
        assert_eq!(between_marks(&said), Some("/opt/homebrew/bin:/usr/bin"));
        assert_eq!(between_marks("no marks"), None);
        assert_eq!(between_marks(&format!("{MARK}/usr/bin")), None);
        assert_eq!(between_marks(&format!("{MARK}\n{MARK}")), None);
    }

    #[test]
    fn the_login_folders_go_first_each_once_and_none_relative() {
        let merged = merge(
            OsStr::new(".:bin:/opt/homebrew/bin:/usr/bin"),
            OsStr::new("/usr/bin:/bin"),
        );
        assert_eq!(merged, OsString::from("/opt/homebrew/bin:/usr/bin:/bin"));
    }

    #[test]
    fn neither_a_hanging_profile_nor_one_that_leaves_something_running_holds_the_window_up() {
        let shell = |script: &str| {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", script]);
            command
        };
        let started = Instant::now();
        let left_running = said(shell("sleep 20 & printf here"), Duration::from_secs(10));
        assert_eq!(left_running.as_deref(), Some("here"));
        assert_eq!(said(shell("sleep 20"), Duration::from_millis(100)), None);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn only_a_listed_shell_is_started() {
        let listed = "# List of acceptable shells\n/bin/bash\n/bin/zsh\n\n";
        assert!(known_shell(listed, OsStr::new("/bin/zsh")));
        assert!(!known_shell(listed, OsStr::new("/tmp/evil")));
        assert!(!known_shell(listed, OsStr::new("")));
    }
}
