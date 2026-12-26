//! The Windows sandbox: a command runs in a security environment Windows makes for it (Windows 11 24H2 and later).
//! Two of Glut's own programs stand between Glut and the command, both this build's `glut`:
//!
//! - the **starter**, outside the sandbox, which starts what runs inside with nothing of Glut's open to it, and hands
//!   the connections of a command to the run's proxy;
//! - the **helper**, inside, where a command that may go online finds that proxy ([`relay`]). It has no right the
//!   command has not.
//!
//! Each hands the command's line on as it was written ([`line`]) and ends as the command ended.

mod line;
mod relay;
mod start;

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::Write as _;
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::io::AsRawHandle as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use axiomata_files::held::Dir;
use serde::{Deserialize, Serialize};
use windows_sys::Win32::System::Environment::GetCommandLineW;

/// The first argument of a `glut` started as the starter; the file with its [`Plan`] follows.
const STARTER_FLAG: &str = "--glut-sandbox-start";
/// The first argument of a `glut` started as the helper: the proxy's port and the numbers of its two handles follow.
const HELPER_FLAG: &str = "--glut-sandbox-helper";
/// The exit code of either where it could not start the command, as the Linux helper's.
const FAILED: i32 = 125;

/// This build's `glut`, once its `main` said it serves both ([`serve_helper`]).
static PROGRAM: OnceLock<PathBuf> = OnceLock::new();

/// What the starter is told, in a file no command reads: too long for a command line.
#[derive(Debug, Serialize, Deserialize)]
struct Plan {
    /// The port of the run's proxy, where the command may go online.
    proxy: Option<u16>,
    /// What stays where it is while the command runs, each folder before what lies in it
    /// ([`super::Policy::stays`]): the system's rules hold a file by its path alone, so one in a renamed folder would
    /// lie open.
    held: Vec<PathBuf>,
}

/// Runs the starter or the helper when this process was started as one, and returns the exit code; otherwise remembers
/// that this program serves both and returns `None`.
pub fn serve_helper() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    let ended = match first.as_deref().and_then(OsStr::to_str) {
        Some(STARTER_FLAG) => starter(args),
        Some(HELPER_FLAG) => helper(args),
        _ => {
            if let Ok(program) = std::env::current_exe() {
                let _ = PROGRAM.set(program);
            }
            return None;
        }
    };
    Some(ended.unwrap_or_else(|reason| {
        let _ = writeln!(std::io::stderr(), "glut's sandbox: {reason}");
        FAILED
    }))
}

/// This program's own command line, as it was started.
fn own_line() -> Vec<u16> {
    // SAFETY: Windows keeps the text, ended by a zero, for as long as the program runs.
    unsafe {
        let line = GetCommandLineW();
        let len = (0..).take_while(|&at| *line.add(at) != 0).count();
        std::slice::from_raw_parts(line, len).to_vec()
    }
}

/// `path` as the first word of a command line. A path holds no quote.
fn quoted(path: &Path) -> Vec<u16> {
    let quote = u16::from(b'"');
    std::iter::once(quote)
        .chain(path.as_os_str().encode_wide())
        .chain([quote])
        .collect()
}

fn cannot_start(command: &[u16], err: &std::io::Error) -> String {
    let program = String::from_utf16_lossy(line::split_program(command).0);
    format!("cannot start {program}: {err}")
}

/// Each of `paths` open in a way that lets nobody rename or remove it, nor a folder it lies in.
///
/// # Errors
///
/// One is not there any more, or somebody is about to move it: what lay there would be held by no rule.
fn hold(paths: &[PathBuf]) -> Result<Vec<File>, String> {
    let held = paths.iter().map(|path| {
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            // A whole drive goes nowhere.
            return Ok(None);
        };
        Dir::open_without_links(folder)
            .and_then(|folder| folder.hold_in_place(name))
            .map(Some)
            .map_err(|fault| {
                format!(
                    "{} moved, or could be moved, as the command started, so it did not run ({fault})",
                    path.display()
                )
            })
    });
    held.filter_map(Result::transpose).collect()
}

/// Outside the sandbox: `--glut-sandbox-start <plan> -- <the command's line>`.
fn starter(mut args: impl Iterator<Item = OsString>) -> Result<i32, String> {
    let place = args
        .next()
        .map(PathBuf::from)
        .ok_or("the starter was told no plan")?;
    let plan =
        std::fs::read(&place).map_err(|err| format!("the starter's plan is not there: {err}"))?;
    let _ = std::fs::remove_file(&place);
    let plan: Plan = serde_json::from_slice(&plan)
        .map_err(|err| format!("the starter's plan is none: {err}"))?;
    let own = own_line();
    let command = line::behind_dashes(&own)
        .filter(|line| !line.is_empty())
        .ok_or("no command to run")?;
    // Until this program ends, and it ends after the command.
    let _held = hold(&plan.held)?;
    let Some(port) = plan.proxy else {
        let command = start::start(command, &[]).map_err(|err| cannot_start(command, &err))?;
        return start::ended(&command).map_err(|err| format!("cannot wait for the command: {err}"));
    };
    let (outside, inside) =
        relay::sides().map_err(|err| format!("the relay cannot be made: {err}"))?;
    let glut = std::env::current_exe()
        .map_err(|err| format!("the helper's program is not known: {err}"))?;
    let [answers, asks] = relay::handed(&inside).map(|handle| handle.as_raw_handle().addr());
    let mut line = quoted(&glut);
    line.extend(format!(" {HELPER_FLAG} {port} {answers} {asks} -- ").encode_utf16());
    line.extend(command);
    let helper = Arc::new(
        start::start(&line, &relay::handed(&inside)).map_err(|err| cannot_start(command, &err))?,
    );
    // Only the helper holds these ends now: closed there, the relay hears that it has ended.
    drop(inside);
    let served = Arc::clone(&helper);
    std::thread::spawn(move || outside.serve(&served, port));
    start::ended(&helper).map_err(|err| format!("cannot wait for the command: {err}"))
}

/// Inside the sandbox: `--glut-sandbox-helper <port> <answers> <asks> -- <the command's line>`.
fn helper(args: impl Iterator<Item = OsString>) -> Result<i32, String> {
    let numbers: Vec<usize> = args
        .take(3)
        .filter_map(|number| number.to_str()?.parse().ok())
        .collect();
    let [port, answers, asks] = *numbers else {
        return Err("the helper's arguments are not its own".into());
    };
    let [answers, asks] = [answers, asks].map(std::ptr::with_exposed_provenance_mut);
    // SAFETY: the starter opened both for this program and named them on its line; nothing else ran here before.
    let relay = unsafe { relay::Listening::new(answers, asks) };
    let relay = relay.map_err(|err| format!("the relay cannot listen: {err}"))?;
    let here = relay
        .port()
        .map_err(|err| format!("the relay cannot listen: {err}"))?;
    let own = own_line();
    let command = line::behind_dashes(&own).ok_or("no command to run")?;
    // The proxy's port is this machine's; in here the relay stands for it.
    let [theirs, ours] = [port, usize::from(here)].map(|port| format!("http://127.0.0.1:{port}"));
    for (name, _) in std::env::vars_os().filter(|(_, value)| *value == *theirs) {
        // SAFETY: this program has one thread yet.
        unsafe { std::env::set_var(name, &ours) };
    }
    let command = start::start(command, &[]).map_err(|err| cannot_start(command, &err))?;
    std::thread::spawn(|| relay.serve());
    start::ended(&command).map_err(|err| format!("cannot wait for the command: {err}"))
}
