//! The Windows sandbox: a command runs in a security environment Windows makes for it (Windows 11 24H2 and later).
//! Two of Glut's own programs stand between Glut and the command, both this build's `glut`:
//!
//! - the **starter**, outside the sandbox, which starts what runs inside with nothing of Glut's open to it, and hands
//!   the connections of a command to the run's proxy;
//! - the **helper**, inside, which gives the command back the folders Windows named anew ([`NAMED_ANEW`]); where the
//!   command may go online, it finds that proxy there ([`relay`]). It has no right the command has not.
//!
//! Each hands the command's line on as it was written ([`line`]) and ends as the command ended.

mod environment;
mod line;
mod places;
mod relay;
mod spec;
mod start;

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::Write as _;
use std::os::windows::ffi::OsStrExt as _;
use std::os::windows::io::AsHandle as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};

use axiomata_files::held::{self, Dir};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
use windows_sys::Win32::System::Environment::GetCommandLineW;
use windows_sys::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE};

use super::scan::Found;
use super::{Policy, rules};
use crate::paths::Real as _;
use environment::Environment;
use places::Places;

/// The first argument of a `glut` started as the starter; the file with its [`Plan`] follows.
const STARTER_FLAG: &str = "--glut-sandbox-start";
/// The first argument of a `glut` started as the helper: the proxy's port follows, 0 where there is none.
const HELPER_FLAG: &str = "--glut-sandbox-helper";
/// What Windows names anew for a program it starts in an environment, whatever it was told: a folder made for this one
/// command, so that the next one would find nothing of it, nor any cache. Each with the name the starter tells the
/// helper the run's own by.
const NAMED_ANEW: [(&str, &str); 3] = [
    ("TEMP", "GLUT_SANDBOX_TEMP"),
    ("TMP", "GLUT_SANDBOX_TMP"),
    ("LOCALAPPDATA", "GLUT_SANDBOX_LOCALAPPDATA"),
];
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
    /// What the command reads and writes.
    places: Places,
}

/// Uses `program` as both (a test's own build of `glut`).
pub fn use_helper(program: PathBuf) {
    let _ = PROGRAM.set(program);
}

/// The program that serves as both, where one said it does — in the tests of this crate and those around it, a built
/// `glut` named by `GLUT_TEST_HELPER`, as on Linux.
fn helper_program() -> Option<&'static Path> {
    #[cfg(any(test, feature = "testing"))]
    if PROGRAM.get().is_none()
        && let Some(program) = std::env::var_os("GLUT_TEST_HELPER")
    {
        let _ = PROGRAM.set(PathBuf::from(program));
    }
    PROGRAM.get().map(PathBuf::as_path)
}

/// Whether a command can run in the sandbox here; the error says why not.
pub(super) fn ready() -> Result<(), &'static str> {
    if helper_program().is_none() {
        return Err("this program does not serve the sandbox's helper");
    }
    environment::ready()
}

/// The process running `program` under `policy` over what the search before it `found`: the starter, told all of it.
pub(super) fn command(policy: &Policy, program: &Path, found: &Found) -> Result<Command, String> {
    let glut = helper_program().ok_or("no helper for the sandbox")?;
    policy.can_run(found, glut)?;
    let names = |path: &Path| {
        let file = crate::own::open_to_look(path)?;
        held::names_of(&file).map_err(std::io::Error::other)
    };
    // What is not there moves nowhere: a cache no build has filled yet. The rules name only what is there, too.
    let is_there = |path: &PathBuf| match std::fs::symlink_metadata(path) {
        Ok(_) => Some(Ok(path.clone())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => Some(Err(format!("{} cannot be held: {err}", path.display()))),
    };
    let held = policy.stays(found);
    let plan = Plan {
        proxy: policy.proxy_port,
        held: held.iter().filter_map(is_there).collect::<Result<_, _>>()?,
        places: Places::of(&rules::of(policy, found, []), drives(), names)?,
    };
    let untold = |err: &dyn std::fmt::Display| format!("the sandbox's plan cannot be told: {err}");
    let plan = serde_json::to_vec(&plan).map_err(|err| untold(&err))?;
    // Its folder is the owner's alone, and no command reads it.
    crate::own::make_dir_all(&policy.covers).map_err(|err| untold(&err))?;
    let place = policy
        .covers
        .join(format!("plan-{}", crate::oauth::random_text()?));
    crate::own::open(&place, crate::own::options().write(true).create_new(true))
        .and_then(|mut file| file.write_all(&plan))
        .map_err(|err| untold(&err))?;
    let mut command = Command::new(glut);
    command.arg(STARTER_FLAG).arg(place).arg("--").arg(program);
    Ok(command)
}

/// The drives of this machine itself, each by its top (`C:\`): another machine's under a letter is not looked at.
fn drives() -> Vec<PathBuf> {
    // SAFETY: takes nothing.
    let there = unsafe { GetLogicalDrives() };
    let tops = (0..26_u8).filter(|at| there & (1 << at) != 0);
    tops.map(|at| format!("{}:\\", char::from(b'A' + at)))
        .filter(|top| {
            let named: Vec<u16> = top.encode_utf16().chain([0]).collect();
            // SAFETY: the text ends with a zero and outlives the call.
            let kind = unsafe { GetDriveTypeW(named.as_ptr()) };
            [DRIVE_FIXED, DRIVE_REMOVABLE, DRIVE_RAMDISK].contains(&kind)
        })
        .map(PathBuf::from)
        .collect()
}

/// Runs the starter or the helper when this process was started as one, and returns the exit code; otherwise remembers
/// that this program serves both and returns `None`.
pub fn serve_helper() -> Option<i32> {
    // For what is started with this program's own environment, git among it.
    let (name, on) = crate::ambient::NOT_FROM_HERE;
    // SAFETY: called first thing in `main`, before any thread starts.
    unsafe { std::env::set_var(name, on) };
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    let ended = match first.as_deref().and_then(OsStr::to_str) {
        Some(STARTER_FLAG) => starter(args),
        Some(HELPER_FLAG) => helper(args),
        _ => {
            // As it really lies: compared with the places commands write, which are.
            if let Ok(program) = std::env::current_exe().and_then(|program| program.real()) {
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
    for (name, told) in NAMED_ANEW {
        if let Some(value) = std::env::var_os(name) {
            // SAFETY: this program has one thread yet.
            unsafe { std::env::set_var(told, value) };
        }
    }
    // Until this program ends, and it ends after the command.
    let _held = hold(&plan.held)?;
    let fence = Environment::new(&plan.places)?;
    let glut = std::env::current_exe()
        .map_err(|err| format!("the helper's program is not known: {err}"))?;
    let mut line = quoted(&glut);
    let port = plan.proxy.unwrap_or_default();
    line.extend(format!(" {HELPER_FLAG} {port} -- ").encode_utf16());
    line.extend(command);
    if port == 0 {
        let helper =
            start::within(&fence, &line, None).map_err(|err| cannot_start(command, &err))?;
        return whole(&helper);
    }
    let unmade = |err: std::io::Error| format!("the relay cannot be made: {err}");
    let (mut outside, inside) = relay::sides().map_err(unmade)?;
    let helper = Arc::new(
        start::within(&fence, &line, Some(inside.answers.as_handle()))
            .map_err(|err| cannot_start(command, &err))?,
    );
    outside.meet(helper.program(), inside).map_err(unmade)?;
    let served = Arc::clone(&helper);
    std::thread::spawn(move || outside.serve(served.program(), port));
    whole(&helper)
}

/// How `command` ended, with nothing of what it started left: only then may its environment go, which would leave what
/// still runs without its walls.
fn whole(command: &start::Started) -> Result<i32, String> {
    let code = start::ended(command);
    command.end_the_rest();
    code.map_err(|err| format!("cannot wait for the command: {err}"))
}

/// Inside the sandbox: `--glut-sandbox-helper <port> -- <the command's line>`.
fn helper(mut args: impl Iterator<Item = OsString>) -> Result<i32, String> {
    let port = args.next().and_then(|port| port.to_str()?.parse().ok());
    let port: u16 = port.ok_or("the helper's arguments are not its own")?;
    for (name, told) in NAMED_ANEW {
        if let Some(value) = std::env::var_os(told) {
            // SAFETY: this program has one thread yet.
            unsafe {
                std::env::set_var(name, value);
                std::env::remove_var(told);
            }
        }
    }
    let own = own_line();
    let command = line::behind_dashes(&own).ok_or("no command to run")?;
    if port == 0 {
        let command = start::start(command).map_err(|err| cannot_start(command, &err))?;
        return start::ended(&command).map_err(|err| format!("cannot wait for the command: {err}"));
    }
    // SAFETY: the flag says this program is the helper, and nothing has read its input.
    let relay = unsafe { relay::Listening::new() };
    let relay = relay.map_err(|err| format!("the relay cannot listen: {err}"))?;
    let here = relay
        .port()
        .map_err(|err| format!("the relay cannot listen: {err}"))?;
    if !relay.is_heard() {
        let _ = writeln!(
            std::io::stderr(),
            "glut's sandbox: this command reaches no network, since this Windows lets nothing listen in the sandbox; \
             its updates of September 2026 change that"
        );
    }
    // The proxy's port is this machine's; in here the relay stands for it.
    let [theirs, ours] = [port, here].map(|port| format!("http://127.0.0.1:{port}"));
    for (name, _) in std::env::vars_os().filter(|(_, value)| *value == *theirs) {
        // SAFETY: this program has one thread yet.
        unsafe { std::env::set_var(name, &ours) };
    }
    let command = start::start(command).map_err(|err| cannot_start(command, &err))?;
    std::thread::spawn(|| relay.serve());
    start::ended(&command).map_err(|err| format!("cannot wait for the command: {err}"))
}
