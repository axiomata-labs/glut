//! The owner's own commands from the input (T9): `!cmd` runs a command and hands its output to the model with the
//! next message, `!!cmd` runs it for the owner alone. The owner typed it, so it runs as in the owner's terminal —
//! their shell, their folder, no gate and no sandbox — and never as the model's tool call. It runs in a process group
//! of its own, away from Glut's terminal: a timeout or Glut's end stops all of it, and a password prompt cannot take
//! Glut's keys.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use glut::group::{Group, Guard};
use glut::masks::Masks;
use tokio::io::{AsyncRead, AsyncReadExt as _};
use tokio::process::Command;

/// How long an owner's command may run before Glut stops it.
const TIMEOUT: Duration = Duration::from_secs(120);
/// The most of a command's output kept, each of its two streams: what comes after is read and dropped, so a command
/// that prints without end costs no memory.
const MAX_OUTPUT: usize = 64 * 1024;

/// What a command did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    /// Whether it ended with success.
    pub ok: bool,
    /// What it printed — its errors after its output — cut where it was too long, with how it ended below.
    pub output: String,
}

/// The owner's command in `text` — `!cmd` or `!!cmd` as its whole line, the command right after the marks — and
/// whether it is for the owner alone; `None` for any other message ("! wow", "!!!", two lines).
pub fn owners_command(text: &str) -> Option<(bool, String)> {
    if text.contains('\n') {
        return None;
    }
    let (alone, rest) = match text.strip_prefix("!!") {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('!')?),
    };
    let first = rest.chars().next()?;
    if first.is_whitespace() || first == '!' {
        return None;
    }
    Some((alone, rest.trim_end().to_owned()))
}

/// `command` in the owner's shell (`$SHELL -c`, `/bin/sh` without one; on Windows PowerShell).
fn in_the_shell(command: &str) -> std::process::Command {
    #[cfg(windows)]
    return glut::powershell::command(command);
    #[cfg(not(windows))]
    {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
        let mut shell = std::process::Command::new(shell);
        shell.arg("-c").arg(command);
        shell
    }
}

/// Runs `command` in `cwd` with the owner's shell.
pub async fn run(command: &str, cwd: &Path) -> Ran {
    run_within(command, cwd, TIMEOUT).await
}

async fn run_within(command: &str, cwd: &Path, timeout: Duration) -> Ran {
    let mut command = in_the_shell(command);
    glut::group::lead(&mut command);
    let spawned = Command::from(command)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(err) => {
            return Ran {
                ok: false,
                output: format!("could not start it: {err}"),
            };
        }
    };
    // Ended when nobody waits for it any more: at its time limit, and where the screen that started it stopped it or
    // went — a server started with `&` as well as the shell.
    let group = Guard(Group::of(child.id()));
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Ran {
            ok: false,
            output: "no output streams".into(),
        };
    };
    let reading = async {
        let (out, err) = tokio::join!(bounded(stdout), bounded(stderr));
        let status = child.wait().await;
        (out, err, status)
    };
    match tokio::time::timeout(timeout, reading).await {
        Ok((out, err, status)) => {
            // It ended by itself: what it left running on purpose stays, and its number may be another's by now.
            group.0.let_go();
            let ok = status.as_ref().is_ok_and(std::process::ExitStatus::success);
            let ending = match status {
                Ok(status) if status.success() => String::new(),
                Ok(status) => format!("({status})"),
                Err(err) => format!("(could not wait for it: {err})"),
            };
            Ran {
                ok,
                output: joined(&out, &err, &ending),
            }
        }
        Err(_) => Ran {
            ok: false,
            output: format!("(stopped after {} s)", timeout.as_secs()),
        },
    }
}

/// A stream read to its end, its first [`MAX_OUTPUT`] bytes kept; whether more came.
async fn bounded(mut stream: impl AsyncRead + Unpin) -> (Vec<u8>, bool) {
    let mut kept = Vec::new();
    let mut more = false;
    let mut chunk = [0_u8; 8192];
    loop {
        match stream.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(read) => {
                let room = MAX_OUTPUT.saturating_sub(kept.len());
                kept.extend_from_slice(&chunk[..read.min(room)]);
                more |= read > room;
            }
        }
    }
    (kept, more)
}

/// The output, its errors after it, each said cut where it was, and how the command ended last.
fn joined(out: &(Vec<u8>, bool), err: &(Vec<u8>, bool), ending: &str) -> String {
    let text = |(bytes, more): &(Vec<u8>, bool)| {
        let mut text = String::from_utf8_lossy(bytes).into_owned();
        if cfg!(windows) {
            text = text.replace("\r\n", "\n");
        }
        if *more {
            text.push_str(&format!(
                "\n… more than {} KB, the rest left out\n",
                MAX_OUTPUT / 1024
            ));
        }
        text
    };
    let mut output = text(out);
    let errors = text(err);
    if !errors.trim().is_empty() {
        if !output.is_empty() && !output.ends_with('\n') {
            output.push('\n');
        }
        output.push_str(&errors);
    }
    if !ending.is_empty() {
        if !output.is_empty() && !output.ends_with('\n') {
            output.push('\n');
        }
        output.push_str(ending);
    }
    output
}

/// What goes on from a command run with `!`: the output as the screen shows it, the owner's message about it, and how
/// many secrets were hidden in both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    pub ran: Ran,
    pub message: String,
    pub hidden: Vec<String>,
}

/// What the model is told of `command`, run with `!`, and the owner shown: masked like a tool's result (T58).
pub fn told(command: &str, mut ran: Ran, masks: Option<&Masks>) -> Told {
    let Some(masks) = masks else {
        let message = for_the_model(command, &ran);
        return Told {
            ran,
            message,
            hidden: Vec::new(),
        };
    };
    let program = command.split_whitespace().next().unwrap_or_default();
    let at = format!("! {program}");
    // The command ran with what the owner typed; the model reads of it what it may.
    let command = masks.mask(command, &at).text;
    let masked = masks.mask(&ran.output, &at);
    if !masked.hidden.is_empty() {
        ran.output = masked.text;
    }
    Told {
        message: for_the_model(&command, &ran),
        ran,
        hidden: masked.hidden,
    }
}

/// How the owner's message about a command of theirs begins, and what follows the command.
const RAN: &str = "I ran `";
const MYSELF: &str = "` myself";
const FAILED: &str = " (it failed)";
const OUTPUT: &str = ". Its output:\n";

/// The command and what it did, out of the message [`for_the_model`] made of them: how a kept conversation shows it.
/// `None` for any other message.
pub fn read_back(message: &str) -> Option<(&str, Ran)> {
    let rest = message.strip_prefix(RAN)?;
    // The marks after the command are Glut's, so the last of them before the output's fence are meant.
    let fence = rest.find(OUTPUT)?;
    let (command, state) = rest[..fence].rsplit_once(MYSELF)?;
    let fenced = &rest[fence + OUTPUT.len()..];
    let mark = &fenced[..fenced.find(|c| c != '`')?];
    let output = fenced
        .strip_prefix(mark)?
        .strip_prefix('\n')?
        .strip_suffix(mark)?
        .strip_suffix('\n')?;
    let ok = match state {
        "" => true,
        FAILED => false,
        _ => return None,
    };
    (mark.len() >= 3).then(|| {
        (
            command,
            Ran {
                ok,
                output: output.to_owned(),
            },
        )
    })
}

/// What the model is told of a command the owner ran with `!`: the command and its output, as the owner's — a key of
/// the owner's providers that the output shows (`!env`) left out, and the output fenced so no line of it closes the
/// fence.
pub fn for_the_model(command: &str, ran: &Ran) -> String {
    let state = if ran.ok { "" } else { FAILED };
    // The owner ran it, but its output is a program's or a file's: it never speaks as Glut (T89).
    let output = glut::planning::unforged(redacted(ran.output.trim_end()));
    let longest = output.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{RAN}{command}{MYSELF}{state}{OUTPUT}{fence}\n{output}\n{fence}")
}

/// `text` with the values of the provider keys in Glut's environment replaced: they never go to a model.
fn redacted(text: &str) -> String {
    let mut names: Vec<String> = glut::providers::catalog::key_envs()
        .map(str::to_owned)
        .collect();
    names.extend(glut::providers::configured_key_envs());
    names.push("GLUT_API_KEY".into());
    let mut text = text.to_owned();
    for name in names {
        if let Ok(value) = std::env::var(&name)
            && value.trim().len() >= 8
        {
            text = text.replace(value.trim(), &format!("[{name} left out]"));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_command_runs_in_the_folder_and_brings_its_output_and_errors() {
        let cwd = std::env::temp_dir();
        let says_wrong = |text: &str| match cfg!(windows) {
            true => format!("[Console]::Error.WriteLine('{text}')"),
            false => format!("echo {text} >&2"),
        };
        let ran = run(&format!("echo out; {}", says_wrong("err")), &cwd).await;
        assert!(ran.ok);
        assert_eq!(ran.output, "out\nerr\n");
        let failed = run("exit 3", &cwd).await;
        assert!(!failed.ok);
        assert!(failed.output.contains('3'), "{:?}", failed.output);
        assert!(for_the_model("exit 3", &failed).contains("(it failed)"));
        let only_errors = run(&says_wrong("bad"), &cwd).await;
        assert_eq!(only_errors.output, "bad\n");
    }

    #[tokio::test]
    async fn a_command_without_end_is_cut_and_stopped_with_all_it_started() {
        let cwd = std::env::temp_dir();
        let much = match cfg!(windows) {
            true => "'y' * 200000",
            false => "yes | head -c 200000",
        };
        let flood = run(much, &cwd).await;
        assert!(
            flood.output.len() < MAX_OUTPUT + 200,
            "{}",
            flood.output.len()
        );
        assert!(flood.output.contains("the rest left out"));
        let waits = match cfg!(windows) {
            true => "ping -n 30 127.0.0.1",
            false => "sleep 30 & sleep 30",
        };
        let slow = run_within(waits, &cwd, Duration::from_millis(300)).await;
        assert!(!slow.ok);
        assert!(slow.output.contains("stopped after"), "{:?}", slow.output);
    }

    #[test]
    fn the_model_gets_the_output_in_a_fence_it_cannot_close() {
        let ran = Ran {
            ok: true,
            output: "before\n```\nafter".into(),
        };
        let told = for_the_model("cat README.md", &ran);
        assert!(told.contains("````\nbefore\n```\nafter\n````"), "{told}");
    }

    #[test]
    fn a_kept_conversation_gives_the_command_and_its_output_back() {
        for (command, ok, output) in [
            ("cat README.md", true, "before\n```\nafter"),
            ("echo '` myself'", false, "it said: I ran `x` myself"),
            ("true", true, ""),
        ] {
            let ran = Ran {
                ok,
                output: output.into(),
            };
            let told = for_the_model(command, &ran);
            assert_eq!(read_back(&told), Some((command, ran)), "{told}");
        }
        for message in ["I ran `ls` myself", "I ran the tests myself.", "", "hello"] {
            assert_eq!(read_back(message), None, "{message:?}");
        }
    }

    #[test]
    fn only_a_bang_right_before_a_command_makes_one() {
        assert_eq!(owners_command("!ls -la"), Some((false, "ls -la".into())));
        assert_eq!(
            owners_command("!!git status "),
            Some((true, "git status".into()))
        );
        for message in ["! wow", "!!!", "!", "!!", "hi !ls", " !ls", "!ls\nmore"] {
            assert_eq!(owners_command(message), None, "{message:?}");
        }
    }

    #[tokio::test]
    async fn a_command_nobody_waits_for_any_more_stops_with_all_it_started() {
        let folder = std::env::temp_dir().join(format!("glut-shell-{}", std::process::id()));
        glut::own::goes_with_the_test(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mark = folder.join("late");
        let at = folder.clone();
        let command = match cfg!(windows) {
            // The first `ping` ends after two seconds.
            true => {
                "[IO.File]::WriteAllText(\"$PWD\\begun\", ''); \
                 cmd /c 'ping -n 3 127.0.0.1 >nul & echo late >late'; sleep 5"
            }
            // What it started waits for a word that comes once nobody waits for it: a slow machine changes nothing.
            false => "touch begun; (until [ -e go ]; do sleep 0.05; done; touch late) & sleep 60",
        };
        let running = tokio::spawn(async move { run(command, &at).await });
        while !folder.join("begun").exists() {
            assert!(!running.is_finished());
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        running.abort();
        assert!(running.await.unwrap_err().is_cancelled());
        std::fs::write(folder.join("go"), "").unwrap();
        tokio::time::sleep(Duration::from_millis(2500)).await;
        let late = mark.exists();
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(!late, "what it started went on without it");
    }
}
