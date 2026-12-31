//! The shell tools (HS2, S1–S6): `bash` runs a command in the owner's shell — on Windows in PowerShell —, in the
//! foreground or as a background job; `bash_output` and `kill_shell` look after the jobs.
//!
//! One [`Session`] per run holds what the commands share: the shell, the profile snapshot (S2), the folder the last
//! command ended in (S3), the cleaned environment (S5) and the jobs (S6). The tools hold it through an `Arc`; when the
//! run's toolbox is dropped, the session kills every job still running and removes its scratch folder.
//!
//! Every command runs in a process group of its own, so a timeout, a stop or the end of the run kills it with all its
//! children — a server it started included. A child that leaves the group on purpose (`setsid`, a daemon) is out of
//! that reach, and a command can read what the owner's user can read, the harness's own environment included (`ps`):
//! the shell is no fence until the sandbox of HS3.

use std::ffi::OsString;
use std::hash::BuildHasher;
#[cfg(unix)]
use std::io::Write as _;
#[cfg(unix)]
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};
use tokio::sync::OnceCell;

use super::{CallContext, EndedJob, OnJobEnd, StopFlag, Tool, ToolFuture};
use crate::ambient;
use crate::background::Apart;
use crate::error::HarnessError;
use crate::group::{self, Group, Guard};
use crate::model::ToolSpec;
use crate::paths::Real as _;
use crate::permissions::{Access, Gate};
use crate::programs;
use crate::sandbox::asked::Missed;
use crate::sandbox::dotnet::{self, DotnetHome};
use crate::sandbox::proxy::Proxy;

/// Set in every command Glut runs: the commands that keep a key or a sign-in (`glut providers key|add|login|…`,
/// `glut mcp login|…`) refuse under it — the Keychain is reached past the sandbox, so a model must not drive them.
/// A speed bump, not a barrier: a command can unset it; the owner's word stays the gate's.
pub const SANDBOXED_ENV: &str = "GLUT_SANDBOXED";

/// What a command given the Keychain runs with (T74b): git finds no bare repository by itself — one a model made in the
/// project (`x.git`, its config and hooks its own) would run them with the Keychain open; the project's own `.git` is
/// the sandbox's to keep.
const KEYCHAIN_GIT: (&str, &str) = ("safe.bareRepository", "explicit");

/// What git is told in the sandbox on a drive that is not Windows' own. Windows says no folder's real name in there,
/// and a git that makes symbolic links asks for it before it works: `git diff` fails. It knows those that are there all
/// the same; one it would make becomes a file that says where it leads.
const NO_NEW_LINKS: (&str, &str) = ("core.symlinks", "false");

/// `settings` of git's as the environment tells them, which goes before every file of its own.
fn told_to_git(settings: &[(&str, &str)]) -> Vec<(String, String)> {
    let each = settings.iter().enumerate().flat_map(|(at, (key, value))| {
        [
            (format!("GIT_CONFIG_KEY_{at}"), (*key).to_owned()),
            (format!("GIT_CONFIG_VALUE_{at}"), (*value).to_owned()),
        ]
    });
    let count =
        (!settings.is_empty()).then(|| ("GIT_CONFIG_COUNT".to_owned(), settings.len().to_string()));
    count.into_iter().chain(each).collect()
}

/// Whether `folder` lies on the drive Windows itself is on.
fn is_on_the_systems_drive(folder: &Path) -> bool {
    let own = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    crate::paths::drive(&folder.to_string_lossy()).0 == own.to_ascii_uppercase()
}
/// A command's time limit when the model names none.
pub(crate) const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);
/// The longest time limit the model may ask for.
const MAX_TIMEOUT: Duration = Duration::from_secs(600);
/// How long writing the profile snapshot may take; a profile that hangs (a prompt waiting for input) is given up.
#[cfg(unix)]
const SNAPSHOT_TIMEOUT: Duration = Duration::from_secs(15);
/// The bytes of a foreground command's output that are kept. The tool result is cut further for the model; this only
/// keeps a command that prints without end from filling the memory.
const MAX_FOREGROUND_BYTES: usize = 256 * 1024;
/// The bytes kept of what the sandbox says where it starts no command.
const MAX_START_BYTES: usize = 4 * 1024;
/// How each of the sandbox's own programs begins what it says, so nothing of a shell's start is taken for it.
const SANDBOX_SAYS: [&str; 3] = ["bwrap: ", "sandbox-exec: ", "glut's sandbox: "];
/// The bytes of a background job's output that are kept: its latest part.
const MAX_JOB_BYTES: usize = 1024 * 1024;
/// Jobs that may run at the same time.
const MAX_JOBS: usize = 8;
/// Jobs kept in all, running or ended: an ended job stays for a last look until newer ones push it out.
const MAX_KEPT_JOBS: usize = 32;
/// How often a waiting foreground command checks whether the run was stopped.
const STOP_POLL: Duration = Duration::from_millis(100);
/// After a foreground command ended, how long its output pipe may still be drained. A process it left behind holds
/// the pipe open; the group is killed after this.
const DRAIN_GRACE: Duration = Duration::from_millis(200);
/// How the note begins under what a command wrote that was stopped at its time limit.
const TIMED_OUT: &str = "[timed out after ";
/// The longest beginning of a line that a command which goes on in the background keeps for the next look.
const MAX_BEGUN_LINE: usize = 4 * 1024;
/// How the note begins under what a command wrote that goes on in the background past its time limit.
const GOES_ON: &str = "[still running after ";
/// What names it there.
const GOES_ON_AS: &str = "it goes on in the background as ";
/// The shell when `$SHELL` names none that can be used.
const FALLBACK_SHELL: &str = "/bin/sh";
/// The longest command PowerShell is handed, in the 16-bit units Windows counts: it takes no longer variable.
const MAX_FOR_POWERSHELL: usize = 32_000;

/// The background job a command went on as past its time limit, read from what it answered: the note is its last line.
pub fn went_on_as(answer: &str) -> Option<&str> {
    let note = answer.lines().next_back()?.strip_prefix(GOES_ON)?;
    let (_, id) = note.split_once(GOES_ON_AS)?;
    id.split_once('.').map(|(id, _)| id)
}

/// Which shell runs the commands, and how the session should start.
#[derive(Debug, Clone)]
pub struct ShellOptions {
    pub shell: PathBuf,
    /// Write and source a snapshot of the shell's profile (S2).
    pub profile: bool,
    /// The environment the cleaned one is made from (S5) — the process's own, unless a test or an embedder says
    /// otherwise.
    pub ambient: Vec<(OsString, OsString)>,
    /// Run commands in the sandbox (HS3b) with these settings; `None`, or a system without one, runs them as they
    /// are, judged by the rules alone.
    pub sandbox: Option<crate::permissions::settings::SandboxSettings>,
    /// The caller's own programs a declared command may start directly — see [`DirectProgram`].
    pub direct: Vec<DirectProgram>,
    /// The folders beside the working one (T60c): a sandboxed command writes there as in the working folder.
    pub beside: crate::folders::Folders,
    /// The Keychain's list and switch (T74), shared with the gate: a sandboxed command gets the Keychain only when
    /// it is open to all, or the command runs a listed program the gate let through.
    pub keychain: crate::keychain::Keychain,
    /// An arena model's confinement (T61), shared with the toolbox: set, every command writes its own folder alone.
    pub confinement: crate::sandbox::Confinement,
}

/// A program of the caller's own that a run starts directly — no shell, no sandbox, its words as its arguments — when
/// the run's declaration names the exact command (`Bash(axiomata-cli board add:*)`, glut-round W8). The app's CLI
/// needs its database under `~/.axiomata`, which the sandbox hides from every command because the owner's keys live
/// there too; the declaration is what makes the one command trusted, never the program alone. A command with anything
/// besides words — an assignment, a redirection, a second command, an expansion — runs in the shell as usual.
#[derive(Debug, Clone)]
pub struct DirectProgram {
    /// The command word that names it, exactly (`axiomata-cli`).
    pub name: String,
    /// The program itself, an absolute path; never looked up on the `PATH`.
    pub path: PathBuf,
    /// What it needs beside the cleaned environment (`AXIOMATA_HOME` of a run under a scratch home).
    pub env: Vec<(OsString, OsString)>,
    /// The only commands of it that may start this way, as their leading words (`["board", "add"]`): a declaration
    /// as wide as `Bash(axiomata-cli:*)` still reaches no other one outside the sandbox (security audit).
    pub allowed: Vec<Vec<String>>,
}

impl ShellOptions {
    /// The owner's shell from `$SHELL` (an absolute path to a file), else `/bin/sh`, with the profile snapshot. A shell
    /// other than zsh or bash runs as `/bin/sh` (see [`shell_tools`]). On Windows PowerShell, without its profile.
    pub fn from_environment() -> Self {
        #[cfg(windows)]
        let shell = crate::powershell::program().to_path_buf();
        #[cfg(not(windows))]
        let shell = std::env::var_os("SHELL")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute() && path.is_file())
            .unwrap_or_else(|| PathBuf::from(FALLBACK_SHELL));
        ShellOptions {
            shell,
            profile: true,
            ambient: std::env::vars_os().collect(),
            sandbox: Some(Default::default()),
            direct: Vec::new(),
            beside: Default::default(),
            keychain: Default::default(),
            confinement: Default::default(),
        }
    }
}

/// The shell tools for a run in `cwd`.
///
/// # Errors
///
/// [`HarnessError::Workspace`] if `cwd` cannot be resolved.
pub fn shell_tools(cwd: &Path, options: ShellOptions) -> Result<Vec<Box<dyn Tool>>, HarnessError> {
    let session = Arc::new(Session::new(cwd, options)?);
    Ok(vec![
        Box::new(Bash(Arc::clone(&session))),
        Box::new(BashOutput(Arc::clone(&session))),
        Box::new(KillShell(session)),
    ])
}

/// The shell families the harness knows how to drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Zsh,
    Bash,
    /// `/bin/sh`: no snapshot, plain POSIX.
    Posix,
    /// The one shell of Windows: no snapshot, since its profile is the owner's own to wait for.
    PowerShell,
}

/// What a command is run for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Purpose {
    /// The model's own: its two channels as one, the folder it ends in noted.
    Command,
    /// A hook of the owner's (HS7, D5).
    Hook,
}

impl Family {
    fn of(shell: &Path) -> Self {
        if cfg!(windows) {
            return Family::PowerShell;
        }
        match shell.file_name().and_then(|name| name.to_str()) {
            Some("zsh") => Family::Zsh,
            Some("bash") => Family::Bash,
            _ => Family::Posix,
        }
    }

    /// The script a login shell runs to write the snapshot to `$AXH_SNAPSHOT`. Not an interactive shell (`-i`): in a
    /// process group of its own it would fight the terminal for control and stop. The interactive profile is read by
    /// hand instead — `~/.zshrc` for zsh; bash's login profile usually reads `~/.bashrc` itself. The snapshot is the
    /// owner's own, readable only by them (`umask 077`); its `PATH` comes beside it, for Glut to put the project's own
    /// folders back into ([`programs::held_out`]).
    fn snapshot_script(self) -> Option<&'static str> {
        match self {
            Family::Zsh => Some(concat!(
                "[ -r \"${ZDOTDIR:-$HOME}/.zshrc\" ] && . \"${ZDOTDIR:-$HOME}/.zshrc\" >/dev/null 2>&1; umask 077; ",
                "{ typeset -f; alias -L; } > \"$AXH_SNAPSHOT\" 2>/dev/null; ",
                "printf %s \"$PATH\" > \"$AXH_SNAPSHOT.path\""
            )),
            Family::Bash => Some(concat!(
                "umask 077; ",
                "{ declare -f; alias -p; } > \"$AXH_SNAPSHOT\" 2>/dev/null; ",
                "printf %s \"$PATH\" > \"$AXH_SNAPSHOT.path\""
            )),
            Family::Posix | Family::PowerShell => None,
        }
    }

    /// What goes before the wrapper's own `cd`, `eval` and `pwd`: a function or alias of the same name from the
    /// owner's profile must not take over the wrapper. `/bin/sh` sources no profile and may not know `builtin`.
    fn builtin(self) -> &'static str {
        match self {
            Family::Zsh | Family::Bash => "builtin ",
            Family::Posix | Family::PowerShell => "",
        }
    }

    /// The program that runs a command for `purpose`: `shell`, but for a hook on Windows. PowerShell reads all a hook
    /// is given on its input before it starts anything, so a script would find it empty; there `cmd` hands it on.
    fn program(self, shell: &Path, purpose: Purpose) -> PathBuf {
        match (self, purpose) {
            (Family::PowerShell, Purpose::Hook) => cmd(),
            _ => shell.to_path_buf(),
        }
    }

    /// Hands `command`, to be run for `purpose`, to `process`, its [`Family::program`].
    fn hand(self, process: &mut Command, command: &str, purpose: Purpose) {
        match (self, purpose) {
            (Family::PowerShell, Purpose::Command) => {
                process.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"]);
                process.arg(IN_POWERSHELL);
            }
            (Family::PowerShell, Purpose::Hook) => {
                process.args(["/d", "/s", "/c"]);
                // `/s`: all between the first quote and the last, as it stands.
                #[cfg(windows)]
                process.raw_arg(format!("\"{command}\""));
                #[cfg(not(windows))]
                process.arg(command);
            }
            (_, Purpose::Command) => {
                process.args(["-c", &command_script(self)]);
            }
            (_, Purpose::Hook) => {
                process.args(["-c", &hook_script(self)]);
            }
        }
    }
}

/// Windows' own command program.
fn cmd() -> PathBuf {
    crate::ambient::system_program("cmd.exe")
}

/// What PowerShell runs a command in, taken from the environment, so no quoting can break it: the output in UTF-8 and
/// neither cut to a terminal's width nor coloured, no progress bars, and the files it writes in UTF-8, where the one
/// that comes with Windows writes UTF-16 or the language's old code page. That one is told the run's proxy too, which
/// it looks for in Windows' settings alone. A command that does not read as PowerShell is said so and not run at all;
/// else how it went is kept as its last line, since nothing after it could tell any more. In PowerShell 5.1 a program's
/// words on its error channel count as a failure where the command took them for its output (`2>&1`): there the
/// program's own exit code decides. A program that is not there ends it with 127, as every other shell has it: what
/// PowerShell says about it differs by version and language.
const IN_POWERSHELL: &str = r#"[Console]::OutputEncoding=$OutputEncoding=[Text.UTF8Encoding]::new($false)
$ProgressPreference='SilentlyContinue'
if($PSStyle){$PSStyle.OutputRendering='PlainText'}
if($PSVersionTable.PSVersion.Major -lt 6){foreach($c in 'Out-File','Set-Content','Add-Content','Get-Content'){$PSDefaultParameterValues[$c+':Encoding']='utf8'}
if($env:HTTPS_PROXY -like 'http://127.0.0.1:*'){[Net.WebRequest]::DefaultWebProxy=[Net.WebProxy]::new($env:HTTPS_PROXY)}}
try{$size=$Host.UI.RawUI.BufferSize;$size.Width=[Math]::Max($size.Width,240);$Host.UI.RawUI.BufferSize=$size}catch{}
try{[void][scriptblock]::Create($env:AXH_COMMAND)}catch{[Console]::Error.WriteLine($_.Exception.InnerException.Message);exit 1}
$Error.Clear();$global:LASTEXITCODE=0;$global:GlutWent=$true
. ([scriptblock]::Create($env:AXH_COMMAND+"`n`$global:GlutWent=`$?")) | Out-Default
if($env:AXH_CWD_FILE){[IO.File]::WriteAllText($env:AXH_CWD_FILE,$ExecutionContext.SessionState.Path.CurrentFileSystemLocation.ProviderPath)}
if($GlutWent){exit 0}
if($LASTEXITCODE){exit $LASTEXITCODE}
if($Error.Count -and "$($Error[0].FullyQualifiedErrorId)" -like 'NativeCommandError*'){exit 0}
if($Error.Count -and "$($Error[0].FullyQualifiedErrorId)" -eq 'CommandNotFoundException'){exit 127}
exit 1"#;

/// `word` as a shell takes it whole.
#[cfg(unix)]
fn single_quoted(word: &std::ffi::OsStr) -> Vec<u8> {
    let mut quoted = vec![b'\''];
    for byte in word.as_bytes() {
        match byte {
            b'\'' => quoted.extend(b"'\\''"),
            byte => quoted.push(*byte),
        }
    }
    quoted.push(b'\'');
    quoted
}

/// The script every command runs in: stderr into stdout, the snapshot, the folder, the command (from the environment,
/// so no quoting can break it), and where it ended.
fn command_script(family: Family) -> String {
    // bash expands aliases only in interactive shells unless told to.
    let aliases = if family == Family::Bash {
        "shopt -s expand_aliases\n"
    } else {
        ""
    };
    // The gate reads a glob as the shell's default does: `*` never matches a leading dot. A profile (`~/.zshenv`
    // runs for every zsh) must not change that; a command that does is judged by its own words.
    let globs = match family {
        Family::Zsh => "builtin unsetopt glob_dots 2>/dev/null\n",
        Family::Bash => {
            "builtin shopt -u dotglob 2>/dev/null; builtin unset GLOBIGNORE 2>/dev/null\n"
        }
        Family::Posix | Family::PowerShell => "unset GLOBIGNORE 2>/dev/null\n",
    };
    let b = family.builtin();
    format!(
        "exec 2>&1\n{aliases}\
         if [ -n \"$AXH_SNAPSHOT\" ]; then . \"$AXH_SNAPSHOT\" >/dev/null 2>&1; fi\n\
         {globs}\
         {b}cd \"$AXH_CWD\" || exit 1\n\
         {b}eval \"$AXH_COMMAND\"\n\
         __glut_status=$?\n\
         if [ -n \"$AXH_CWD_FILE\" ]; then {b}pwd -P > \"$AXH_CWD_FILE\" 2>/dev/null; fi\n\
         exit $__glut_status\n"
    )
}

/// The script a hook runs in (HS7, D5): the snapshot and the folder, then the command — stderr kept apart from
/// stdout (a hook's two channels mean different things), and no folder note: a hook does not move the run's folder.
fn hook_script(family: Family) -> String {
    let b = family.builtin();
    format!(
        "if [ -n \"$AXH_SNAPSHOT\" ]; then . \"$AXH_SNAPSHOT\" >/dev/null 2>&1; fi\n\
         {b}cd \"$AXH_CWD\" || exit 1\n\
         {b}eval \"$AXH_COMMAND\"\n"
    )
}

/// Whether a command runs in the sandbox, and then with the gate its proxy asks about hosts.
enum Sandboxing {
    On {
        gate: Option<Arc<Gate>>,
        /// It was given the Keychain (T74: a listed program the gate let through).
        keychain: bool,
        /// It only reads in the folders: a subagent's beside the turn (#135). Never a hook's, the owner's own program.
        reads: bool,
    },
    /// The escape (`dangerously_disable_sandbox`), already asked for by the gate.
    Off,
}

/// A run's sandbox once its first command needs it.
struct Sandbox {
    proxy: Option<Proxy>,
    /// What the sandbox allows, with the proxy's port as the one way to the network; the profile is made from it for
    /// each command, with the folders beside the working one as they stand then (T60c).
    policy: crate::sandbox::Policy,
    /// The way from the Linux sandbox's own network to the proxy (T59); `None` elsewhere or without a proxy.
    bridge: Option<crate::sandbox::proxy::Bridge>,
}

/// What the shell tools of one run share — also the hooks of a run (HS7, D5): they get what a command gets.
pub(crate) struct Session {
    root: PathBuf,
    shell: PathBuf,
    family: Family,
    profile: bool,
    /// The cleaned environment (S5).
    env: Vec<(OsString, OsString)>,
    /// A private folder for the snapshot and the folder notes; removed with the session.
    scratch: PathBuf,
    snapshot: OnceCell<Option<PathBuf>>,
    cwd: Mutex<PathBuf>,
    /// What the sandbox allows (HS3b); `None` without one.
    policy: Option<crate::sandbox::Policy>,
    /// The proxy and the profile naming its port, made with the first sandboxed command.
    sandbox: OnceCell<Arc<Sandbox>>,
    /// The folder .NET keeps its own files in, made with the first sandboxed command; `None` where it could not be.
    dotnet: OnceLock<Option<DotnetHome>>,
    /// Where curl finds the settings Glut gives it, made with the first sandboxed command; `None` where the owner has
    /// their own.
    #[cfg(windows)]
    curl: OnceLock<Option<PathBuf>>,
    /// The same for each subagent beside the turn (#135): its connections go through a proxy that speaks for it.
    sandboxes_apart: tokio::sync::Mutex<Vec<(Arc<Apart>, Arc<Sandbox>)>>,
    jobs: Mutex<Vec<Job>>,
    /// Who hears of the end of one ([`crate::tools::Toolbox::on_job_end`]).
    on_job_end: Arc<Mutex<Option<OnJobEnd>>>,
    next_job: AtomicU32,
    next_note: AtomicU64,
    direct: Vec<DirectProgram>,
    /// The folders beside the working one (T60c).
    beside: crate::folders::Folders,
    /// The Keychain's list and switch (T74).
    keychain: crate::keychain::Keychain,
    /// An arena model's confinement (T61): read before every command.
    confinement: crate::sandbox::Confinement,
}

/// A command ready to spawn ([`Session::command`]).
struct Ready {
    process: Command,
    /// Tells what the command made which the sandbox refuses ([`crate::sandbox::scan`]), settled once it ends.
    watch: Option<crate::sandbox::scan::Watch>,
    /// What the sandbox keeps where it is, to say so where the command ran into it.
    held: Option<crate::sandbox::held::Held>,
    /// The sandbox it runs in: its proxy serves as long as this is held.
    sandbox: Option<Arc<Sandbox>>,
    /// Hears which of macOS's services it is refused ([`crate::sandbox::asked`]), as long as this is held.
    asked: Option<crate::sandbox::asked::Asked>,
}

/// Tells a command's `watch` that it runs as `group`.
fn tell(watch: Option<&crate::sandbox::scan::Watch>, group: &Group) {
    if let Some(watch) = watch {
        watch.over_command(group);
    }
}

/// Which of macOS's services a command that failed was refused, with the lines for the model, and the end of listening
/// for it.
async fn unanswered(asked: Option<crate::sandbox::asked::Asked>) -> Option<(Vec<Missed>, String)> {
    let told = asked?.missed().await;
    (!told.0.is_empty()).then_some(told)
}

/// Settles a command's watch ([`crate::sandbox::scan::Watch`]) off the async threads — it walks the folders — and
/// returns its note. Begun, it finishes though the caller is dropped meanwhile.
async fn settled(watch: Option<crate::sandbox::scan::Watch>) -> Option<String> {
    let watch = watch?;
    tokio::task::spawn_blocking(move || watch.settle())
        .await
        .ok()
        .flatten()
}

/// What `reader` writes, kept up to [`MAX_FOREGROUND_BYTES`]; the rest is read and dropped, so the program never
/// waits on a full pipe.
async fn read_capped(reader: Option<impl tokio::io::AsyncRead + Unpin>) -> Vec<u8> {
    let mut kept = Vec::new();
    let Some(mut reader) = reader else {
        return kept;
    };
    let mut chunk = [0u8; 8192];
    while let Ok(read) = reader.read(&mut chunk).await {
        if read == 0 {
            break;
        }
        let room = MAX_FOREGROUND_BYTES.saturating_sub(kept.len());
        kept.extend_from_slice(&chunk[..read.min(room)]);
    }
    kept
}

/// One background job.
struct Job {
    id: String,
    /// Which of the session's it is, from one.
    number: u32,
    /// The subagent beside the turn that started it ([`crate::background::apart`]), by its key.
    of: Option<String>,
    command: String,
    begun: Instant,
    group: Group,
    output: Arc<Mutex<Capture>>,
    /// How many bytes of the output the model has seen.
    read: u64,
    /// What its output is marked with, where it began as a chain in the foreground.
    mark: Option<String>,
    /// How it ended, once it has.
    ended: Arc<Mutex<Option<String>>>,
    /// The services of macOS it was refused and may have failed by, until the owner is told with its end.
    missed: Arc<Mutex<Vec<Missed>>>,
    /// Its end is no news to the model: it read it, was told, or stopped the job itself.
    known: Arc<AtomicBool>,
}

/// A command that runs, as [`Session::keep`] takes it for a job.
struct Running {
    child: Child,
    begun: Instant,
    group: Group,
    watch: Option<crate::sandbox::scan::Watch>,
    sandbox: Option<Arc<Sandbox>>,
    asked: Option<crate::sandbox::asked::Asked>,
    output: Arc<Mutex<Capture>>,
    reader: tokio::task::JoinHandle<()>,
    mark: Option<String>,
    /// Where it writes the folder it ends in, which nobody asks for any more.
    note: Option<PathBuf>,
}

/// What a foreground command goes on as once its time is up: the job's `command` as the model wrote it, and the `mark`
/// it runs with where it is a chain.
struct GoesOn<'a> {
    command: &'a str,
    mark: Option<&'a str>,
}

/// How a hook ended (HS7): its exit code (`None` when a signal took it), what it wrote on either channel, and
/// whether it ran into its time limit.
pub(crate) struct HookOutput {
    pub(crate) code: Option<i32>,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
    pub(crate) timed_out: bool,
}

impl Session {
    pub(crate) fn new(cwd: &Path, options: ShellOptions) -> Result<Self, HarnessError> {
        let root = cwd.real().map_err(|err| HarnessError::Workspace {
            path: cwd.display().to_string(),
            reason: err.to_string(),
        })?;
        let env = ambient::for_tools(options.ambient.clone());
        let scratch = scratch_dir().map_err(|err| HarnessError::Workspace {
            path: std::env::temp_dir().display().to_string(),
            reason: format!("no scratch folder for the shell: {err}"),
        })?;
        // The wrapper is POSIX shell: a fish, nu or csh would not run it, so anything but zsh and bash is `/bin/sh` —
        // and on Windows everything PowerShell.
        let family = Family::of(&options.shell);
        let shell = if family == Family::Posix {
            PathBuf::from(FALLBACK_SHELL)
        } else {
            options.shell
        };
        let home = ambient::home_in(&options.ambient);
        let policy = match (&options.sandbox, home) {
            (Some(settings), Some(home)) if settings.enabled && crate::sandbox::available() => {
                let mut policy = crate::sandbox::Policy::new(
                    &root,
                    &home,
                    &settings.allow_write,
                    &settings.deny_read,
                );
                policy.local_binding = settings.allow_local_binding;
                let has = |program: &str| programs::find(program, &root).is_some();
                crate::sandbox::places::make_caches(&home, &env, has);
                #[cfg(windows)]
                if let Some((_, roaming)) =
                    env.iter().find(|(name, _)| ambient::is(name, "APPDATA"))
                    && has("dotnet")
                {
                    dotnet::make_settings(Path::new(roaming), &home);
                }
                // Before its first command, which says it again: the owner's profile may run sooner.
                programs::commands_write(policy.writable.iter().chain([&root]));
                Some(policy)
            }
            // A sandbox asked for and possible here, but no home to keep the secrets of: refused, never run without.
            (Some(settings), None) if settings.enabled && crate::sandbox::available() => {
                return Err(HarnessError::Workspace {
                    path: root.display().to_string(),
                    reason: format!(
                        "the sandbox needs an absolute {} in the environment",
                        ambient::HOME
                    ),
                });
            }
            _ => None,
        };
        Ok(Session {
            policy,
            family,
            shell,
            profile: options.profile,
            env,
            scratch,
            snapshot: OnceCell::new(),
            sandbox: OnceCell::new(),
            dotnet: OnceLock::new(),
            #[cfg(windows)]
            curl: OnceLock::new(),
            sandboxes_apart: tokio::sync::Mutex::default(),
            cwd: Mutex::new(root.clone()),
            root,
            jobs: Mutex::new(Vec::new()),
            on_job_end: Arc::default(),
            next_job: AtomicU32::new(1),
            next_note: AtomicU64::new(1),
            direct: options.direct,
            beside: options.beside,
            keychain: options.keychain,
            confinement: options.confinement,
        })
    }

    /// The profile snapshot, written on first use; `None` without a profile, for `/bin/sh`, or when writing it failed
    /// (commands then run without it).
    async fn snapshot(&self) -> Option<PathBuf> {
        self.snapshot
            .get_or_init(|| async {
                let script = self.family.snapshot_script().filter(|_| self.profile)?;
                self.written_snapshot(script).await
            })
            .await
            .clone()
    }

    #[cfg(unix)]
    async fn written_snapshot(&self, script: &str) -> Option<PathBuf> {
        let file = self.scratch.join("snapshot.sh");
        // It runs outside the sandbox: a program its lines name is none a command put into the project.
        let path = self.env.iter().rev().find(|(key, _)| key == "PATH");
        let path = path.map(|(_, path)| path.clone()).unwrap_or_default();
        let (path, held) = programs::held_out(&path, &self.root, &self.scratch).ok()?;
        let mut command = Command::new(&self.shell);
        command
            .args(["-l", "-c", script])
            .env_clear()
            .envs(self.env.iter().cloned())
            .env("PATH", path)
            .env("AXH_SNAPSHOT", &file)
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        group::lead(command.as_std_mut());
        let mut child = command.spawn().ok()?;
        // Whatever the profile started (an agent, a helper) goes with the snapshot shell, on every path out.
        let group = Guard(Group::of(child.id()));
        let status = tokio::time::timeout(SNAPSHOT_TIMEOUT, child.wait())
            .await
            .ok()?
            .ok()?;
        drop(group);
        if !status.success() {
            return None;
        }
        // What the project brings is the commands' own again, where it stood.
        let path = std::fs::read(self.scratch.join("snapshot.sh.path")).ok()?;
        let path = programs::put_back(&OsString::from_vec(path), &held);
        let line = [b"\nexport PATH=", &single_quoted(&path)[..], b"\n"].concat();
        let mut snapshot = std::fs::OpenOptions::new().append(true).open(&file).ok()?;
        snapshot.write_all(&line).ok()?;
        Some(file)
    }

    /// PowerShell runs without the owner's profile.
    #[cfg(windows)]
    async fn written_snapshot(&self, _script: &str) -> Option<PathBuf> {
        None
    }

    /// The run's proxy and profile, made on first use with the run's gate (one gate per run, so the first caller's
    /// is everyone's) — or those of the subagent beside the turn that calls (#135). `None` without a sandbox.
    async fn sandbox(&self, gate: Option<Arc<Gate>>) -> Option<Arc<Sandbox>> {
        let policy = self.policy.as_ref()?;
        let Some(apart) = crate::background::apart() else {
            let made = || async { Arc::new(self.new_sandbox(policy, gate, "proxy.sock").await) };
            return Some(Arc::clone(self.sandbox.get_or_init(made).await));
        };
        let mut apart_ones = self.sandboxes_apart.lock().await;
        // One that ended needs none any more; a job it left holds its own.
        apart_ones.retain(|(who, _)| !who.has_ended());
        if let Some((_, made)) = apart_ones.iter().find(|(who, _)| Arc::ptr_eq(who, &apart)) {
            return Some(Arc::clone(made));
        }
        let socket = format!(
            "proxy-{}.sock",
            self.next_note.fetch_add(1, Ordering::Relaxed)
        );
        let made = Arc::new(self.new_sandbox(policy, gate, &socket).await);
        apart_ones.push((apart, Arc::clone(&made)));
        Some(made)
    }

    /// A proxy that asks `gate`, `policy` with its port, and on Linux the way to it at `socket` in the scratch folder.
    async fn new_sandbox(
        &self,
        policy: &crate::sandbox::Policy,
        gate: Option<Arc<Gate>>,
        socket: &str,
    ) -> Sandbox {
        // Without a proxy a command still runs, it just reaches no network: the profile then opens no port.
        let proxy = Proxy::start(gate).await.ok();
        let mut policy = policy.clone();
        policy.proxy_port = proxy.as_ref().map(Proxy::port);
        let bridge = proxy
            .as_ref()
            .filter(|_| cfg!(target_os = "linux"))
            .and_then(|proxy| {
                let socket = self.scratch.join(socket);
                crate::sandbox::proxy::Bridge::start(&socket, proxy.port()).ok()
            });
        Sandbox {
            policy,
            proxy,
            bridge,
        }
    }

    /// The folder the shell stands in, for the run — or for the subagent beside the turn that calls (#135), whose
    /// `cd` moves no command of the run's.
    fn standing<T>(&self, change: impl FnOnce(&mut PathBuf) -> T) -> T {
        match crate::background::apart() {
            Some(apart) => change(apart.folder().get_or_insert_with(|| self.root.clone())),
            None => change(&mut self.cwd.lock().unwrap_or_else(|poison| poison.into_inner())),
        }
    }

    /// A command ready to spawn: the shell running `command` in `cwd` for `purpose`.
    async fn command(
        &self,
        command: &str,
        cwd: &Path,
        cwd_file: Option<&Path>,
        sandbox: Sandboxing,
        purpose: Purpose,
    ) -> Result<Ready, String> {
        if self.family == Family::PowerShell && command.encode_utf16().count() > MAX_FOR_POWERSHELL
        {
            return Err(format!(
                "the command is too long for PowerShell (more than {MAX_FOR_POWERSHELL} characters): write what it \
                 holds into a file first and name the file"
            ));
        }
        let program = self.family.program(&self.shell, purpose);
        let mut proxy_env = Vec::new();
        // T36c: a pane's role without a `Network` rule keeps its commands offline, as a subagent's narrowing does.
        let role_online = match &sandbox {
            Sandboxing::On { gate, .. } => {
                gate.as_ref().is_none_or(|gate| gate.role_reaches_network())
            }
            Sandboxing::Off => true,
        };
        let mut keychain_open = false;
        let (mut watch, mut held, mut asked) = (None, None, None);
        let (sandbox, given_keychain, reads) = match sandbox {
            Sandboxing::On {
                gate,
                keychain,
                reads,
            } => (self.sandbox(gate).await, keychain, reads),
            Sandboxing::Off => (None, false, false),
        };
        // The owner's word (T94): without a sandbox, no command — the escape past it neither.
        // A home not to be found counts as the switch on: the switch fails closed.
        if sandbox.is_none()
            && self
                .home()
                .is_none_or(|home| crate::sandbox::choices::Choices::in_force(&home).required)
        {
            let why = crate::sandbox::unavailable().unwrap_or_else(|| {
                "it is off in ~/.glut/settings.json, or this command was to run past it".into()
            });
            return Err(format!(
                "no command runs without a sandbox here (the owner's /sandbox required is on): {why}"
            ));
        }
        // An arena's model runs nothing outside the sandbox, whatever was asked — nor a command that must not read
        // places it hides (#142: a helper's copy), which only the sandbox keeps from it.
        if sandbox.is_none() && self.confinement.get().is_some() {
            return Err("an arena's model runs no command outside the sandbox".into());
        }
        if sandbox.is_none() && !self.confinement.hidden().is_empty() {
            return Err("a helper's copy runs no command outside the sandbox: it would read what is hidden from it".into());
        }
        // The owner's profile runs for the snapshot only once a command is going to run.
        let snapshot = self.snapshot().await;
        let mut process = match &sandbox {
            Some(sandbox) => {
                let online = crate::permissions::agent_reaches_network() && role_online;
                if online && let Some(proxy) = &sandbox.proxy {
                    proxy_env = proxy.environment();
                }
                // Without the network for a named agent whose `tools` name none (T37a) — the proxy judges on a task of
                // its own, where the agent's narrowing is not seen.
                let mut policy = sandbox
                    .policy
                    .with_beside(&self.beside.list())
                    .with_choices_now();
                if let Some(confined) = self.confinement.get() {
                    if !confined.intact() {
                        return Err(
                            "the arena's private home is no longer the folder it was: no command runs".into(),
                        );
                    }
                    policy = policy.confined(&confined);
                }
                if reads {
                    policy = policy.reading();
                }
                policy.withhold(&self.confinement);
                if !online {
                    policy.proxy_port = None;
                }
                policy.keychain = given_keychain || self.keychain.is_open();
                keychain_open = policy.keychain;
                // Before the search, which gives it the time to open. What a hook lacks is said to nobody, and what a
                // confined command lacks nobody could give it.
                let confined =
                    self.confinement.get().is_some() || !self.confinement.hidden().is_empty();
                if purpose == Purpose::Command && !confined {
                    let choices = crate::sandbox::choices::Choices::in_force(&policy.home);
                    asked = crate::sandbox::asked::Asked::listen(!choices.required);
                    policy.asks = asked.as_ref().map(crate::sandbox::asked::Asked::tag);
                }
                // The scratch folder holds the profile snapshot every later command sources: a command that wrote
                // there would run its code inside the next one — one given the Keychain too. Only its own note of
                // where it ended stays writable.
                // Every session's scratch folder, not only this one's ([`scratch_home`]).
                policy
                    .write_denied
                    .push(self.scratch.parent().unwrap_or(&self.scratch).to_path_buf());
                policy.notes.extend(cwd_file.map(Path::to_path_buf));
                // Linux and Windows are told each place, and only what is there can be one.
                let by_place = cfg!(any(target_os = "linux", windows));
                // macOS searches too: Seatbelt judges a rename by where it lands, so a folder made elsewhere and moved
                // in whole brings a `.cargo` or a `.git` no rule saw — the check after the command moves it away.
                let searched = by_place || cfg!(target_os = "macos");
                let found = if searched {
                    // The note too, before the command writes it.
                    if by_place && let Some(file) = cwd_file {
                        std::fs::File::create(file)
                            .map_err(|err| format!("no note for the command's folder: {err}"))?;
                    }
                    // It walks the folders: off the async threads.
                    let (looked, confinement) = (policy.clone(), self.confinement.clone());
                    let (found, secrets) = tokio::task::spawn_blocking(move || {
                        looked.make_ready();
                        let (root, beside) = (&looked.root, &looked.beside);
                        let found = crate::sandbox::scan::search(root, beside, &looked.git_dirs);
                        (found, confinement.secrets())
                    })
                    .await
                    .map_err(|err| format!("the search before the command failed: {err}"))?;
                    policy.read_denied.extend(secrets);
                    found
                } else {
                    crate::sandbox::scan::Found::default()
                };
                held = Some(crate::sandbox::held::Held::of(&policy, &found));
                let relay = sandbox
                    .bridge
                    .as_ref()
                    .filter(|_| policy.proxy_port.is_some())
                    .map(crate::sandbox::proxy::Bridge::path);
                let process = Command::from(policy.command(&program, &self.root, &found, relay)?);
                if searched {
                    // It follows every folder the search went through: off the async threads too.
                    let watched = policy.clone();
                    watch = Some(
                        tokio::task::spawn_blocking(move || {
                            // On macOS a search cut short checks little after: the profile, not the search, holds
                            // there.
                            #[cfg(target_os = "macos")]
                            if !found.complete {
                                return crate::sandbox::scan::Watch::of_named(&watched, &found);
                            }
                            crate::sandbox::scan::Watch::new(&watched, found)
                        })
                        .await
                        .map_err(|err| format!("the watch over the command failed: {err}"))?,
                    );
                }
                process
            }
            None => Command::new(&program),
        };
        let mut git = Vec::new();
        if keychain_open {
            git.push(KEYCHAIN_GIT);
        }
        if cfg!(windows) && sandbox.is_some() && !is_on_the_systems_drive(cwd) {
            git.push(NO_NEW_LINKS);
        }
        self.family.hand(&mut process, command, purpose);
        let mut told = Vec::new();
        if sandbox.is_some() {
            told = self.for_dotnet(purpose);
            #[cfg(windows)]
            told.extend(self.for_curl());
        }
        // PowerShell and `cmd` begin where they are started; the others are told in their script.
        let begins = match self.family {
            Family::PowerShell => cwd,
            _ => &self.root,
        };
        process
            .env_clear()
            .envs(self.env.iter().cloned())
            .envs(told)
            .envs(self.confinement.environment())
            .envs(proxy_env)
            .env("AXH_COMMAND", command)
            .env(SANDBOXED_ENV, "1")
            .env("AXH_CWD", cwd)
            .env("AXH_SNAPSHOT", snapshot.as_deref().unwrap_or(Path::new("")))
            .env("AXH_CWD_FILE", cwd_file.unwrap_or(Path::new("")))
            .envs(told_to_git(&git))
            .current_dir(begins)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        if self.family == Family::PowerShell {
            // Windows as it is installed refuses every script file, `npm`'s own among them; what the owner's
            // organisation sets goes before this.
            process.env("PSExecutionPolicyPreference", "RemoteSigned");
        }
        group::lead(process.as_std_mut());
        Ok(Ready {
            process,
            watch,
            held,
            sandbox,
            asked,
        })
    }

    /// What a sandboxed command is told of curl: nothing where the owner has settings for it.
    #[cfg(windows)]
    fn for_curl(&self) -> Option<(OsString, OsString)> {
        use crate::sandbox::curl;

        let folder = self.curl.get_or_init(|| {
            let is_free = !curl::has_own(&self.env);
            // Without them curl says itself what it could not find out.
            is_free.then(|| curl::make(&self.scratch).ok()).flatten()
        });
        folder.as_deref().map(curl::told)
    }

    /// What a sandboxed command is told of .NET.
    fn for_dotnet(&self, purpose: Purpose) -> Vec<(OsString, OsString)> {
        let home = self.home();
        let own = self.dotnet.get_or_init(|| {
            // Without one .NET says itself what it could not write.
            DotnetHome::make(&self.scratch, home.as_deref()?).ok()
        });
        let mut told = dotnet::environment(own.as_ref(), home.as_deref(), &self.env);
        if purpose == Purpose::Hook {
            // A guard script of the owner's may read there what no command is to have written.
            told.retain(|(name, _)| !ambient::is(name, dotnet::RUNTIME));
        }
        told
    }

    /// The owner's home folder, as the cleaned environment names it, else as Glut's own does.
    fn home(&self) -> Option<PathBuf> {
        ambient::home_in(&self.env).or_else(|| crate::permissions::settings::home_dir().ok())
    }

    /// A mark for one chain's parts (N7): random for each call, so no file a command prints can hold one. It is no
    /// secret from the command itself (the marked text is in its environment); a part that prints a mark only
    /// misplaces its own chain's parts for compaction — the raw output is kept either way.
    fn mark(&self) -> String {
        let seed = self.next_note.fetch_add(1, Ordering::Relaxed);
        format!(
            "glut-mark-{:016x}",
            std::hash::RandomState::new().hash_one(seed)
        )
    }

    /// The folder the next command starts in, and a note when it had to go back to the run's folder because the one it
    /// was in has gone (deleted by a command or a job).
    fn start_dir(&self) -> (PathBuf, Option<String>) {
        // A plugin's command starts in the run's folder, wherever the model's last one left the shell (plugins step 3).
        if crate::permissions::plugin().is_some() {
            return (self.root.clone(), None);
        }
        self.standing(|cwd| {
            if cwd.look().is_some_and(|meta| meta.is_dir()) {
                return (cwd.clone(), None);
            }
            let gone = std::mem::replace(cwd, self.root.clone());
            let note = format!(
                "[the folder {} is gone; this command runs in {}]\n",
                gone.display(),
                self.root.display()
            );
            (cwd.clone(), Some(note))
        })
    }

    /// Runs `command` to its end or its time limit, and carries over the folder it ended in (S3). At the limit it goes
    /// on as a background job where `goes_on` says as what and there is room for one; else it is stopped.
    async fn run(
        &self,
        command: &str,
        limit: Duration,
        stop: &StopFlag,
        sandbox: Sandboxing,
        goes_on: Option<GoesOn<'_>>,
        report: &crate::tools::Report,
    ) -> Result<String, String> {
        let (cwd, moved_back) = self.start_dir();
        let note = self.scratch.join(format!(
            "cwd-{}",
            self.next_note.fetch_add(1, Ordering::Relaxed)
        ));
        let Ready {
            mut process,
            mut watch,
            held,
            sandbox: mut its_sandbox,
            mut asked,
        } = self
            .command(command, &cwd, Some(&note), sandbox, Purpose::Command)
            .await?;
        // What comes here comes before the command: the script sends its own errors after its output.
        process.stderr(Stdio::piped());
        let mut child = spawn_as_one(process)
            .map_err(|err| format!("could not start {}: {err}", self.shell.display()))?;
        let begun = Instant::now();
        // Dropped with this future (the run timed out or was stopped while waiting here): the group goes with it.
        let mut group = Guard(Group::of(child.id()));
        tell(watch.as_ref(), &group.0);
        let output = Arc::new(Mutex::new(Capture::keep_ends(MAX_FOREGROUND_BYTES)));
        let mut reader = collect(&mut child, Arc::clone(&output));
        let start = Arc::new(Mutex::new(Capture::keep_head(MAX_START_BYTES)));
        let mut start_reader = collect_from(child.stderr.take(), Arc::clone(&start));
        let waited = tokio::time::timeout(limit, async {
            loop {
                tokio::select! {
                    status = child.wait() => break status,
                    () = tokio::time::sleep(STOP_POLL) => {
                        if stop.load(Ordering::SeqCst) {
                            group.0.kill();
                        }
                    }
                }
            }
        })
        .await;
        let mut full = "";
        if waited.is_err()
            && !stop.load(Ordering::SeqCst)
            && let Some(goes_on) = goes_on
        {
            let running = Running {
                child,
                begun,
                group: group.hand_on(),
                watch,
                sandbox: its_sandbox,
                asked,
                output: Arc::clone(&output),
                reader,
                mark: goes_on.mark.map(str::to_owned),
                note: Some(note.clone()),
            };
            match self.keep(goes_on.command, running) {
                Ok((id, said)) => {
                    let mut text = moved_back.unwrap_or_default() + &said;
                    if let Some(why) = held.and_then(|held| held.note(&text, &cwd)) {
                        end_the_line(&mut text);
                        text.push_str(&why);
                    }
                    end_the_line(&mut text);
                    // Where a host sits beside the run: without one, a job ends with the run, and nobody would tell.
                    let hears = self
                        .on_job_end
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner())
                        .is_some();
                    let told = if hears {
                        " You are told when it ends by itself."
                    } else {
                        ""
                    };
                    // One line, as every note of Glut's: what shortens an output keeps it whole.
                    text.push_str(&format!(
                        "{GOES_ON}{} s: {GOES_ON_AS}{id}. bash_output reads what it writes from \
                         here on (with wait_secs it waits for the end), kill_shell stops it.{told} The next command \
                         starts in the folder this one started in]",
                        limit.as_secs()
                    ));
                    return Ok(text);
                }
                Err(running) => {
                    let running = *running;
                    full = " (too many jobs run in the background already for it to go on there)";
                    (child, watch, its_sandbox, asked, reader) = (
                        running.child,
                        running.watch,
                        running.sandbox,
                        running.asked,
                        running.reader,
                    );
                    group = Guard(running.group);
                }
            }
        }
        // Whatever ended the wait, the group goes — after a normal end that is a process the command left running
        // (`server &`), which would hold the pipe open. Then the pipe gets a moment to drain what was already written.
        let ending = match waited {
            Ok(Ok(status)) => Ok(status),
            Ok(Err(err)) => Err(format!("[the command could not be waited for: {err}]")),
            Err(_) => Err(format!(
                "{TIMED_OUT}{} s; the command and its process group were stopped{full}]",
                limit.as_secs()
            )),
        };
        if ending.is_err() {
            group.0.kill();
            let _ = child.wait().await;
        }
        drop(group);
        for reader in [&mut reader, &mut start_reader] {
            if tokio::time::timeout(DRAIN_GRACE, &mut *reader)
                .await
                .is_err()
            {
                reader.abort();
            }
        }
        let read = |capture: &Mutex<Capture>| {
            capture
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .text()
        };
        let mut text = moved_back.unwrap_or_default();
        let said = read(&output);
        // A command that never began has nothing to say: the sandbox says why.
        if said.is_empty() && !matches!(&ending, Ok(status) if status.success()) {
            let start = read(&start);
            let its_own = |line: &&str| SANDBOX_SAYS.iter().any(|begins| line.starts_with(begins));
            for line in start.lines().filter(its_own) {
                text.push_str(&format!("[the command never started: {line}]\n"));
            }
        }
        text.push_str(&said);
        if let Some(moved) = self.carry_folder(&note) {
            text.push_str(&moved);
        }
        if let Some(refused) = settled(watch).await {
            text.push_str(&refused);
        }
        // Whatever it ended with: `mv web app; echo done` succeeds.
        if let Some(why) = held.and_then(|held| held.note(&text, &cwd)) {
            end_the_line(&mut text);
            text.push_str(&why);
        }
        if !matches!(&ending, Ok(status) if status.success())
            && let Some((missed, why)) = unanswered(asked).await
        {
            end_the_line(&mut text);
            text.push_str(&why);
            report.missed(missed);
        }
        let _ = std::fs::remove_file(&note);
        drop(its_sandbox);
        match ending {
            Ok(status) if status.success() => Ok(if text.trim().is_empty() {
                "(no output)".into()
            } else {
                text
            }),
            Ok(status) => {
                let (text, exit) = (text.trim_end(), describe_exit(status));
                Err(format!("{text}\n[{exit}]"))
            }
            Err(reason) => Err(format!("{}\n{reason}", text.trim_end())),
        }
    }

    /// The direct program `command` starts and its arguments, when it is one: a single simple command, every bit of it
    /// read, without assignments or redirections, whose command word names a [`DirectProgram`], and which the run's
    /// declaration names exactly ([`Gate::declares_command`]).
    fn direct_call(
        &self,
        command: &str,
        gate: Option<&Gate>,
    ) -> Option<(&DirectProgram, Vec<String>)> {
        let analysis = crate::permissions::command::analyze(command);
        let [part] = analysis.parts.as_slice() else {
            return None;
        };
        let plain = !analysis.is_opaque()
            && analysis.writes.is_empty()
            && analysis.reads.is_empty()
            && analysis.nested.is_empty()
            && !analysis.may_name_protected()
            && part.assignments.is_empty();
        let (name, args) = part.words.split_first()?;
        let program = self.direct.iter().find(|program| program.name == *name)?;
        let allowed = program
            .allowed
            .iter()
            .any(|prefix| args.len() >= prefix.len() && args[..prefix.len()] == prefix[..]);
        (plain && allowed && gate?.declares_command(&part.words)).then(|| (program, args.to_vec()))
    }

    /// Runs a direct program (see [`DirectProgram`]) in the shell's folder, its output and its errors kept together
    /// as a command's are; stopped when the run stops (the future is dropped) or at `limit`.
    async fn run_direct(
        &self,
        program: &DirectProgram,
        args: &[String],
        limit: Duration,
        stop: &StopFlag,
    ) -> Result<String, String> {
        let (cwd, _) = self.start_dir();
        let mut child = Command::new(&program.path)
            .args(args)
            .env_clear()
            .envs(self.env.iter().cloned())
            .envs(program.env.iter().cloned())
            .current_dir(&cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|err| format!("could not start {}: {err}", program.name))?;
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        let run = async {
            let (out, err, status) =
                tokio::join!(read_capped(stdout), read_capped(stderr), async {
                    // A stopped run stops the program too, as it stops a shell command.
                    loop {
                        tokio::select! {
                            status = child.wait() => break status,
                            () = tokio::time::sleep(STOP_POLL) => {
                                if stop.load(Ordering::SeqCst) {
                                    let _ = child.start_kill();
                                }
                            }
                        }
                    }
                });
            status.map(|status| (out, err, status))
        };
        let (out, err, status) = tokio::time::timeout(limit, run)
            .await
            .map_err(|_| {
                format!(
                    "{TIMED_OUT}{} s; {} was stopped]",
                    limit.as_secs(),
                    program.name
                )
            })?
            .map_err(|err| format!("[{} could not be waited for: {err}]", program.name))?;
        let output = std::process::Output {
            status,
            stdout: out,
            stderr: err,
        };
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        if text.len() > MAX_FOREGROUND_BYTES {
            // Head and end, as a shell command's output: a CLI reports its outcome last.
            let mut head = MAX_FOREGROUND_BYTES / 2;
            while !text.is_char_boundary(head) {
                head -= 1;
            }
            let mut tail = text.len() - MAX_FOREGROUND_BYTES / 2;
            while !text.is_char_boundary(tail) {
                tail += 1;
            }
            let dropped = tail - head;
            text = format!(
                "{}\n[… {dropped} bytes of output in the middle were not kept …]\n{}",
                &text[..head],
                &text[tail..]
            );
        }
        if output.status.success() {
            Ok(if text.trim().is_empty() {
                "(no output)".into()
            } else {
                text
            })
        } else {
            Err(format!(
                "{}\n[{}]",
                text.trim_end(),
                describe_exit(output.status)
            ))
        }
    }

    /// Runs a hook command (HS7, D5): `payload` on stdin, stdout and stderr kept apart — a hook's two channels
    /// mean different things (context vs. block reason). Hooks start in the run's folder but do not carry a
    /// folder over, and they run in the sandbox like any command, with the run's proxy for the network. Killed
    /// with its process group on a time limit or when the run stops.
    pub(crate) async fn run_hook(
        &self,
        command: &str,
        payload: &str,
        limit: Duration,
        stop: &StopFlag,
        gate: Option<Arc<Gate>>,
    ) -> Result<HookOutput, String> {
        // A hooks' session never moves: it stands in the run's folder, for a subagent beside the turn too.
        let cwd = self.root.clone();
        let Ready {
            mut process, watch, ..
        } = self
            .command(
                command,
                &cwd,
                None,
                // A hook gets the Keychain only through the owner's switch, never for a listed program: nobody
                // was asked for it.
                Sandboxing::On {
                    gate,
                    keychain: false,
                    reads: false,
                },
                Purpose::Hook,
            )
            .await
            .map_err(|err| format!("the hook could not start: {err}"))?;
        process.stdin(Stdio::piped()).stderr(Stdio::piped());
        let mut child = process
            .spawn()
            .map_err(|err| format!("the hook could not start: {err}"))?;
        // The group goes whichever way this future ends (B3: a dropped hook is a note, never a stop).
        let group = Guard(Group::of(child.id()));
        tell(watch.as_ref(), &group.0);
        // Written from a task of its own: a payload larger than the pipe's buffer must not deadlock against a
        // hook that reads its stdin late; killing the group on any way out closes the pipe under it.
        let writer = child.stdin.take().map(|mut stdin| {
            let text = payload.to_owned();
            tokio::spawn(async move {
                let _ = stdin.write_all(text.as_bytes()).await;
            })
        });
        let out = Arc::new(Mutex::new(Capture::keep_head(MAX_FOREGROUND_BYTES)));
        let err = Arc::new(Mutex::new(Capture::keep_head(MAX_FOREGROUND_BYTES)));
        let mut out_reader = collect_from(child.stdout.take(), Arc::clone(&out));
        let mut err_reader = collect_from(child.stderr.take(), Arc::clone(&err));
        let waited = tokio::time::timeout(limit, async {
            loop {
                tokio::select! {
                    status = child.wait() => break status,
                    () = tokio::time::sleep(STOP_POLL) => {
                        if stop.load(Ordering::SeqCst) {
                            group.0.kill();
                        }
                    }
                }
            }
        })
        .await;
        let (status, timed_out) = match waited {
            Ok(Ok(status)) => (Some(status), false),
            Ok(Err(_)) => (None, false),
            Err(_) => (None, true),
        };
        if status.is_none() {
            group.0.kill();
            let _ = child.wait().await;
        }
        drop(group);
        for reader in [&mut out_reader, &mut err_reader] {
            if tokio::time::timeout(DRAIN_GRACE, &mut *reader)
                .await
                .is_err()
            {
                reader.abort();
            }
        }
        if let Some(writer) = writer {
            let _ = writer.await;
        }
        let mut stderr = err
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .text();
        if let Some(refused) = settled(watch).await {
            stderr.push_str(&refused);
        }
        Ok(HookOutput {
            code: status.and_then(|status| status.code()),
            stdout: out
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .text(),
            stderr,
            timed_out,
        })
    }

    /// Takes the folder a command ended in as the next command's, if it lies inside the run's folder; otherwise
    /// returns to the run's folder and says so. No note (the command ended with `exit`) keeps the folder as it was.
    fn carry_folder(&self, note: &Path) -> Option<String> {
        // A plugin's `cd` moves no command of the model's.
        if crate::permissions::plugin().is_some() {
            return None;
        }
        // Empty: made for the Linux sandbox's mount, never written (the command ended with `exit`).
        let ended = std::fs::read(note).ok().filter(|ended| !ended.is_empty())?;
        let ended = ended.strip_suffix(b"\n").unwrap_or(&ended);
        let ended = crate::own::path_of(ended.to_vec())?;
        // The command wrote where it ended, and may name what it likes there.
        let real = (!crate::paths::is_elsewhere(&ended.to_string_lossy(), &self.root))
            .then(|| self.root.join(&ended).real().ok())
            .flatten();
        self.standing(|cwd| match real {
            Some(path) if path.starts_with(&self.root) => {
                *cwd = path;
                None
            }
            _ => {
                *cwd = self.root.clone();
                Some(format!(
                    "\n[the folder {} is outside the working folder; the next command starts in {} again]",
                    ended.display(),
                    self.root.display()
                ))
            }
        })
    }

    /// Starts `command` as a background job (S6) and returns its id.
    async fn start_job(&self, command: &str, sandbox: Sandboxing) -> Result<String, String> {
        let full = || format!("{MAX_JOBS} jobs are running already; end one with kill_shell first");
        if self.running_jobs() >= MAX_JOBS {
            return Err(full());
        }
        let (cwd, _) = self.start_dir();
        let Ready {
            process,
            watch,
            sandbox,
            asked,
            ..
        } = self
            .command(command, &cwd, None, sandbox, Purpose::Command)
            .await?;
        let mut child = spawn_as_one(process)
            .map_err(|err| format!("could not start {}: {err}", self.shell.display()))?;
        let begun = Instant::now();
        let group = Group::of(child.id());
        tell(watch.as_ref(), &group);
        let output = Arc::new(Mutex::new(Capture::keep_tail(MAX_JOB_BYTES)));
        let reader = collect(&mut child, Arc::clone(&output));
        let running = Running {
            child,
            begun,
            group,
            watch,
            sandbox,
            asked,
            output,
            reader,
            mark: None,
            note: None,
        };
        match self.keep(command, running) {
            Ok((id, _)) => Ok(id),
            // Two calls at once both passed the first look.
            Err(mut running) => {
                running.group.kill();
                let _ = running.child.wait().await;
                running.group.finish();
                settled(running.watch.take()).await;
                Err(full())
            }
        }
    }

    /// Takes `running` for a background job, which `command` names: its id, and what a command that began in the
    /// foreground wrote so far. Where [`MAX_JOBS`] run already it comes back as it was.
    fn keep(&self, command: &str, running: Running) -> Result<(String, String), Box<Running>> {
        let mut jobs = self
            .jobs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if jobs.iter().filter(|job| job.is_running()).count() >= MAX_JOBS {
            return Err(Box::new(running));
        }
        let Running {
            mut child,
            begun,
            group,
            watch,
            sandbox,
            asked,
            output,
            mut reader,
            mark,
            note,
        } = running;
        let said = output
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .go_on(mark.as_deref());
        let ended = Arc::new(Mutex::new(None));
        let (waiter_group, done) = (group.clone(), Arc::clone(&ended));
        let missed = Arc::new(Mutex::new(Vec::new()));
        let its_missed = Arc::clone(&missed);
        let of = crate::background::apart().map(|apart| apart.key.clone());
        let number = self.next_job.fetch_add(1, Ordering::Relaxed);
        let id = format!("bg{number}");
        let known = Arc::new(AtomicBool::new(false));
        // A subagent's is its own: nobody else is told of it.
        let hears = of
            .is_none()
            .then(|| (Arc::clone(&self.on_job_end), Arc::clone(&known)));
        let mut end = EndedJob {
            id: id.clone(),
            number: number as usize,
            command: command.to_owned(),
            ending: String::new(),
            refused: false,
            missed: Vec::new(),
        };
        tokio::spawn(async move {
            let status = child.wait().await;
            // Its way to the network lasts as long as it does, though the subagent that started it ended (#135).
            drop(sandbox);
            // What the job left behind goes now, and the group id is forgotten once its leader is reaped.
            waiter_group.finish();
            if tokio::time::timeout(DRAIN_GRACE, &mut reader)
                .await
                .is_err()
            {
                reader.abort();
            }
            if let Some(note) = note {
                let _ = std::fs::remove_file(note);
            }
            let failed = !matches!(&status, Ok(status) if status.success());
            let mut text = match status {
                Ok(status) => describe_exit(status),
                Err(err) => format!("could not be waited for: {err}"),
            };
            end.ending.clone_from(&text);
            if let Some(refused) = settled(watch).await {
                end.refused = true;
                text.push('\n');
                text.push_str(refused.trim_end());
            }
            if failed && let Some((missed, why)) = unanswered(asked).await {
                text.push('\n');
                text.push_str(why.trim_end());
                *its_missed
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner()) = missed;
            }
            *done.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(text);
            if let Some((listener, known)) = hears
                && !known.load(Ordering::SeqCst)
            {
                let listener = listener
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner())
                    .clone();
                if let Some(listener) = listener {
                    let mut missed = its_missed
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner());
                    end.missed = std::mem::take(&mut *missed);
                    drop(missed);
                    listener(&end);
                }
            }
        });
        // Ended jobs are kept for a last look, but not without end.
        while jobs.len() >= MAX_KEPT_JOBS {
            // One whose end the model does not know goes last.
            let known = |job: &Job| !job.is_running() && job.known.load(Ordering::SeqCst);
            let oldest = jobs.iter().position(known);
            match oldest.or_else(|| jobs.iter().position(|job| !job.is_running())) {
                Some(oldest) => {
                    jobs.remove(oldest);
                }
                None => break,
            }
        }
        jobs.push(Job {
            id: id.clone(),
            number,
            of,
            command: command.to_owned(),
            begun,
            group,
            output,
            read: 0,
            mark,
            ended,
            missed,
            known,
        });
        Ok((id, said))
    }

    fn running_jobs(&self) -> usize {
        let jobs = self
            .jobs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        jobs.iter().filter(|job| job.is_running()).count()
    }

    /// What job `id` wrote since the last look, and whether it still runs; `waited`: the model waited for its end.
    fn job_output(
        &self,
        id: &str,
        waited: bool,
        report: &crate::tools::Report,
    ) -> Result<String, String> {
        let mut jobs = self
            .jobs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let job = jobs
            .iter_mut()
            .find(|job| job.id == id && job.is_ours())
            .ok_or_else(|| format!("there is no job {id:?}"))?;
        let ended = job
            .ended
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone();
        let (mut fresh, mut upto) = job
            .output
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .since(job.read, ended.is_some());
        if let Some(mark) = &job.mark {
            if ended.is_none() {
                let begun = super::output::unfinished_mark(fresh.as_bytes(), mark);
                fresh.truncate(fresh.len() - begun);
                upto -= begun as u64;
            }
            fresh = super::output::unmark(&fresh, mark).0;
        }
        job.read = upto;
        if ended.is_some() {
            job.known.store(true, Ordering::SeqCst);
            let mut missed = job
                .missed
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            report.missed(std::mem::take(&mut *missed));
        }
        let state = match ended {
            // The sandbox's words behind it stand in lines of their own.
            Some(ending) => match ending.split_once('\n') {
                Some((how, why)) => format!("[{id} ended: {how}]\n{why}"),
                None => format!("[{id} ended: {ending}]"),
            },
            // Whoever waited is told for how long by now: the same answer over and over ends a run (T88), as it should
            // where a model only asks again and again.
            None if waited => format!(
                "[{id} is still running after {} s: {}]",
                job.begun.elapsed().as_secs(),
                job.command
            ),
            None => format!("[{id} is still running: {}]", job.command),
        };
        Ok(if fresh.is_empty() {
            format!("(no new output)\n{state}")
        } else {
            format!("{fresh}\n{state}")
        })
    }

    /// Waits for the end of job `id`, for `limit` at most or until the run stops.
    async fn wait_for_job(&self, id: &str, limit: Duration, stop: &StopFlag) {
        let runs = || {
            let jobs = self
                .jobs
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            jobs.iter()
                .any(|job| job.id == id && job.is_ours() && job.is_running())
        };
        let begun = Instant::now();
        while begun.elapsed() < limit && !stop.load(Ordering::SeqCst) && runs() {
            tokio::time::sleep(STOP_POLL).await;
        }
    }

    /// Ends job `id` with its children.
    fn kill_job(&self, id: &str) -> Result<String, String> {
        let jobs = self
            .jobs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let job = jobs
            .iter()
            .find(|job| job.id == id && job.is_ours())
            .ok_or_else(|| format!("there is no job {id:?}"))?;
        job.known.store(true, Ordering::SeqCst);
        if !job.is_running() {
            return Ok(format!("{id} had ended already"));
        }
        job.group.kill();
        Ok(format!("{id} was stopped"))
    }

    /// Ends every job with its children.
    fn end_jobs(&self) {
        let jobs = self
            .jobs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        for job in jobs.iter().filter(|job| job.is_running()) {
            job.known.store(true, Ordering::SeqCst);
            job.group.kill();
        }
    }

    /// The jobs whose end is news to the model, the first first: the turn's, never a subagent's beside it.
    fn ended_jobs(&self) -> Vec<EndedJob> {
        let jobs = self
            .jobs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        jobs.iter()
            .filter(|job| job.of.is_none() && !job.known.load(Ordering::SeqCst))
            .filter_map(|job| {
                let ended = job.ended.lock();
                let ended = ended.unwrap_or_else(|poison| poison.into_inner());
                let (ending, refused) = how_it_ended(ended.as_ref()?);
                Some(EndedJob {
                    id: job.id.clone(),
                    number: job.number as usize,
                    command: job.command.clone(),
                    ending: ending.to_owned(),
                    refused,
                    missed: Vec::new(),
                })
            })
            .collect()
    }

    /// The model was told of the end of job `id`.
    fn job_told(&self, id: &str) {
        let jobs = self
            .jobs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if let Some(job) = jobs.iter().find(|job| job.id == id) {
            job.known.store(true, Ordering::SeqCst);
        }
    }
}

/// A job's end without the sandbox's words behind it, and whether there are any: they name files of the command's
/// choosing, a line break in a name included.
fn how_it_ended(ended: &str) -> (&str, bool) {
    match ended.split_once('\n') {
        Some((ending, _)) => (ending, true),
        None => (ended, false),
    }
}

impl Job {
    /// Whether the current future may look at it and stop it: a subagent beside the turn only its own, or one that only
    /// reads would end a command of the turn's halfway through a file. The turn may all.
    fn is_ours(&self) -> bool {
        crate::background::apart().is_none_or(|apart| self.of.as_ref() == Some(&apart.key))
    }

    fn is_running(&self) -> bool {
        self.ended
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .is_none()
    }
}

impl Drop for Session {
    /// Every job ends with the run (S6), and the scratch folder goes. A job that ended has no group id any more, so
    /// nothing else is hit.
    fn drop(&mut self) {
        let jobs = self
            .jobs
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        for job in jobs.iter() {
            job.group.kill();
        }
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}

/// Starts a command whose two channels are to be read as one, in the order it writes them: a script does that itself
/// (`exec 2>&1`), PowerShell cannot.
fn spawn_as_one(mut process: Command) -> std::io::Result<Child> {
    #[cfg(windows)]
    {
        let (read, write) = std::io::pipe()?;
        process.stdout(write.try_clone()?).stderr(write);
        let mut child = process.spawn()?;
        // The ends to write at go with `process`: held here, the output would never end.
        let read = std::process::ChildStdout::from(std::os::windows::io::OwnedHandle::from(read));
        child.stdout = Some(tokio::process::ChildStdout::from_std(read)?);
        Ok(child)
    }
    #[cfg(not(windows))]
    process.spawn()
}

/// Reads a child's output into `output` until the pipe closes.
fn collect(child: &mut Child, output: Arc<Mutex<Capture>>) -> tokio::task::JoinHandle<()> {
    collect_from(child.stdout.take(), output)
}

/// The same for either pipe: a hook's stdout and stderr are drained beside each other, kept apart.
fn collect_from<R>(pipe: Option<R>, output: Arc<Mutex<Capture>>) -> tokio::task::JoinHandle<()>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let Some(mut pipe) = pipe else { return };
        let push = |bytes: &[u8]| {
            let mut output = output.lock().unwrap_or_else(|poison| poison.into_inner());
            output.push(bytes);
        };
        let mut chunk = [0u8; 8192];
        let mut ends = LineEnds::default();
        while let Ok(n) = pipe.read(&mut chunk).await {
            if n == 0 {
                break;
            }
            if cfg!(windows) {
                push(&ends.made_one(&chunk[..n]));
            } else {
                push(&chunk[..n]);
            }
        }
        push(ends.left());
    })
}

/// Windows ends a line with two characters; everything after this looks for the last one alone. What is read comes in
/// pieces, and a line's end may lie across two.
#[derive(Default)]
struct LineEnds {
    /// The piece before ended with the first of the two.
    begun: bool,
}

impl LineEnds {
    /// The next piece with every line's end as one character.
    fn made_one(&mut self, piece: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(piece.len() + 1);
        for byte in piece {
            if std::mem::take(&mut self.begun) && *byte != b'\n' {
                out.push(b'\r');
            }
            if *byte == b'\r' {
                self.begun = true;
            } else {
                out.push(*byte);
            }
        }
        out
    }

    /// What was held back for a piece that never came.
    fn left(self) -> &'static [u8] {
        if self.begun { b"\r" } else { b"" }
    }
}

/// A capped output buffer: the first bytes (a hook), the first and the latest ones (a foreground command — its end is
/// where a build or a test run reports), or the latest ones (a job), and how many were written in all.
struct Capture {
    data: Vec<u8>,
    cap: usize,
    keep_tail: bool,
    /// With [`Capture::keep_ends`]: the latest bytes once `data` holds its half of the cap.
    tail: Option<Vec<u8>>,
    total: u64,
}

impl Capture {
    fn keep_head(cap: usize) -> Self {
        Capture {
            data: Vec::new(),
            cap,
            keep_tail: false,
            tail: None,
            total: 0,
        }
    }

    /// Keeps the first half of `cap` and, after it, the latest bytes (between half of `cap` and `cap` of them).
    fn keep_ends(cap: usize) -> Self {
        Capture {
            data: Vec::new(),
            cap: cap / 2,
            keep_tail: false,
            tail: Some(Vec::new()),
            total: 0,
        }
    }

    /// Keeps between `cap` and twice `cap` of the latest bytes: trimming in steps of `cap` rather than on every chunk
    /// keeps a chatty job from moving a megabyte per read.
    fn keep_tail(cap: usize) -> Self {
        Capture {
            data: Vec::new(),
            cap,
            keep_tail: true,
            tail: None,
            total: 0,
        }
    }

    /// Everything kept, and from here on the latest part of what is still written, as a job's is: the command goes on
    /// in the background. A line that is not written to its end yet comes with the rest — a secret in it, cut in two,
    /// would be known by neither part —, of a very long one a character and a chain's `mark`.
    fn go_on(&mut self, mark: Option<&str>) -> String {
        let last = match &mut self.tail {
            Some(tail) if !tail.is_empty() => tail,
            _ => &mut self.data,
        };
        let begun = mark.map_or(0, |mark| super::output::unfinished_mark(last, mark));
        let begun = begun.max(incomplete_tail(last));
        let line = last.iter().rev().take_while(|byte| **byte != b'\n').count();
        let begun = if line <= MAX_BEGUN_LINE { line } else { begun };
        let begun = last.split_off(last.len() - begun);
        self.total -= begun.len() as u64;
        let said = self.text();
        *self = Capture::keep_tail(MAX_JOB_BYTES);
        self.push(&begun);
        said
    }

    fn push(&mut self, bytes: &[u8]) {
        self.total += bytes.len() as u64;
        if self.keep_tail {
            self.data.extend_from_slice(bytes);
            trim_front(&mut self.data, self.cap);
        } else {
            let room = self.cap.saturating_sub(self.data.len());
            let mut taken = bytes.len().min(room);
            // The head ends between characters; a character it has no room for goes to the tail whole.
            while taken > 0 && taken < bytes.len() && is_continuation(bytes[taken]) {
                taken -= 1;
            }
            self.data.extend_from_slice(&bytes[..taken]);
            if let Some(tail) = &mut self.tail {
                tail.extend_from_slice(&bytes[taken..]);
                trim_front(tail, self.cap);
            }
        }
    }

    /// Everything kept, with a note where something was dropped.
    fn text(&self) -> String {
        let mut text = String::from_utf8_lossy(&self.data).into_owned();
        let tail = self.tail.as_deref().unwrap_or_default();
        let dropped = self.total - (self.data.len() + tail.len()) as u64;
        if self.tail.is_some() {
            if dropped > 0 {
                text.push_str(&format!(
                    "\n[… {dropped} {} …]\n",
                    super::output::DROPPED_MIDDLE
                ));
            }
            let mut from = 0;
            while from < tail.len() && is_continuation(tail[from]) {
                from += 1;
            }
            text.push_str(&String::from_utf8_lossy(&tail[from..]));
        } else if dropped > 0 {
            text.push_str(&format!("\n[{dropped} more bytes of output were not kept]"));
        }
        text
    }

    /// What was written after the first `seen` bytes (as far as it is still kept), and how far that reaches. Unless
    /// `complete`, a character whose bytes are not all there yet is left for the next look rather than shown broken.
    fn since(&self, seen: u64, complete: bool) -> (String, u64) {
        let first_kept = self.total - self.data.len() as u64;
        let mut text = String::new();
        let mut from = if seen < first_kept {
            text.push_str(&format!(
                "[{} bytes of output were not kept]\n",
                first_kept - seen
            ));
            0
        } else {
            usize::try_from(seen - first_kept)
                .unwrap_or(self.data.len())
                .min(self.data.len())
        };
        while from < self.data.len() && is_continuation(self.data[from]) {
            from += 1;
        }
        let end = if complete {
            self.data.len()
        } else {
            self.data.len() - incomplete_tail(&self.data[from..])
        };
        text.push_str(&String::from_utf8_lossy(&self.data[from..end]));
        (text, first_kept + end as u64)
    }
}

/// Keeps between `cap` and twice `cap` of the latest bytes: trimming in steps of `cap` rather than on every chunk keeps
/// a chatty command from moving a megabyte per read.
fn trim_front(data: &mut Vec<u8>, cap: usize) {
    if data.len() > 2 * cap {
        let mut cut = data.len() - cap;
        // Never into the middle of a character.
        while cut < data.len() && is_continuation(data[cut]) {
            cut += 1;
        }
        data.drain(..cut);
    }
}

/// Ends the last line of `text`, where it has one: what follows stands in a line of its own.
fn end_the_line(text: &mut String) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
}

/// Whether `byte` continues a UTF-8 character rather than starting one.
fn is_continuation(byte: u8) -> bool {
    byte & 0b1100_0000 == 0b1000_0000
}

/// How many bytes at the end of `bytes` begin a UTF-8 character whose other bytes have not arrived yet.
fn incomplete_tail(bytes: &[u8]) -> usize {
    /// The longest UTF-8 character, in bytes.
    const MAX_CHAR_BYTES: usize = 4;
    for back in 1..=MAX_CHAR_BYTES.min(bytes.len()) {
        let byte = bytes[bytes.len() - back];
        if is_continuation(byte) {
            continue;
        }
        let needed = match byte {
            0x00..=0x7F => 1,
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            _ => 4,
        };
        return if needed > back { back } else { 0 };
    }
    0
}

fn describe_exit(status: ExitStatus) -> String {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return format!("killed by signal {signal}");
    }
    #[cfg(windows)]
    if status.code().map(i32::cast_unsigned) == Some(crate::group::STOPPED) {
        return "stopped".into();
    }
    match status.code() {
        Some(code) => format!("exit code {code}"),
        None => "ended".into(),
    }
}

/// The folder every session's scratch folder lies in, resolved: one for all, so the sandbox keeps a command out of
/// every session's — one that wrote another session's profile snapshot would run its code in that session's next
/// command, which may run without the sandbox or with other rights. Made by Glut before any command runs; one that
/// is a link, another user's or open to others is not taken.
fn scratch_home() -> std::io::Result<PathBuf> {
    // On Unix all users may share the folder for what is temporary; on Windows each has their own.
    #[cfg(unix)]
    let name = format!("glut-shells-{}", rustix::process::geteuid().as_raw());
    #[cfg(windows)]
    let name = "glut-shells";
    let home = std::env::temp_dir().join(name);
    match crate::own::make_dir(&home) {
        Err(err) if err.kind() != std::io::ErrorKind::AlreadyExists => return Err(err),
        _ => {}
    }
    let meta = std::fs::symlink_metadata(&home)?;
    if !meta.is_dir() || !crate::own::is_ours(&home) || crate::own::is_open_to_others(&meta) {
        return Err(std::io::Error::other(format!(
            "{} is not Glut's own folder (a link, another user's, or open to others)",
            home.display()
        )));
    }
    home.real()
}

/// A new private folder for the session's files, in [`scratch_home`]. Its name carries the time as well as the pid
/// and a counter, so a folder a crashed run left behind under the same pid does not stand in the way.
fn scratch_dir() -> std::io::Result<PathBuf> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let dir = scratch_home()?.join(format!(
        "glut-shell-{}-{nanos}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    crate::own::make_dir(&dir)?;
    // Resolved, as Seatbelt sees it (`/private/var/…`): the sandbox keeps commands from writing it.
    dir.real()
}

fn parse<T: for<'de> Deserialize<'de>>(arguments: Value) -> Result<T, String> {
    serde_json::from_value(arguments).map_err(|err| format!("bad arguments: {err}"))
}

#[derive(Deserialize)]
struct BashArgs {
    command: String,
    timeout_secs: Option<u64>,
    #[serde(default)]
    run_in_background: bool,
    /// Run outside the sandbox (HS3b) — always asked.
    #[serde(default)]
    dangerously_disable_sandbox: bool,
}

#[derive(Deserialize)]
struct JobArgs {
    id: String,
}

#[derive(Deserialize)]
struct BashOutputArgs {
    id: String,
    wait_secs: Option<u64>,
}

struct Bash(Arc<Session>);

/// What a model is told of the PowerShell at `program`: its name, and what it must not write there.
fn of_powershell(program: &Path) -> (String, &'static str) {
    let comes_with_windows = program
        .file_stem()
        .is_some_and(|name| name.eq_ignore_ascii_case("powershell"));
    if comes_with_windows {
        (
            "Windows PowerShell 5.1".into(),
            " Write PowerShell, not bash: this one knows no && and || (use ; or if ($?) { … }), and errors are in the \
             output already, without 2>&1.",
        )
    } else {
        (
            "PowerShell 7 on Windows".into(),
            " Write PowerShell, not bash; errors are in the output already, without 2>&1.",
        )
    }
}

impl Tool for Bash {
    fn spec(&self) -> ToolSpec {
        let (shell, its_own) = match self.0.family {
            Family::PowerShell => of_powershell(&self.0.shell),
            _ => (self.0.shell.display().to_string(), ""),
        };
        let sandbox = if self.0.policy.is_some() {
            " Commands run in a sandbox: they write only in the working folder, the temporary folders and the package \
             caches, read no secrets (keys, credentials, .env files) and reach the network only through the run's \
             proxy, which allows a domain only by the owner's rules. If a command fails because of the sandbox and \
             truly needs more, run it again with dangerously_disable_sandbox — the owner is asked every time."
        } else {
            ""
        };
        ToolSpec {
            name: "bash".into(),
            description: format!(
                "Runs a command in {shell} and answers its output (stdout and stderr) and exit code.{its_own} The folder a \
                 command ends in is where the next one starts (inside the working folder); variables do not carry \
                 over. Time limit {} s unless timeout_secs says otherwise (at most {} s); a command still at work by \
                 then goes on in the background. Whatever a command leaves running (`server &`) is stopped when it \
                 ends: for a server or a watcher, set run_in_background and read it later with bash_output.{sandbox}",
                DEFAULT_TIMEOUT.as_secs(),
                MAX_TIMEOUT.as_secs()
            ),
            parameters: json!({"type": "object", "properties": {
                "command": {"type": "string"},
                "timeout_secs": {"type": "integer", "minimum": 1},
                "run_in_background": {"type": "boolean"},
                "dangerously_disable_sandbox": {"type": "boolean"}
            }, "required": ["command"]}),
        }
    }

    fn access(&self, arguments: &Value) -> Access {
        // Only looked at: that the folder is gone is said with the command's output (`Session::start_dir`).
        let cwd = self.here().unwrap_or_else(|| self.0.root.clone());
        let folder = cwd
            .strip_prefix(&self.0.root)
            .map(crate::paths::text)
            .unwrap_or_default();
        let escape = arguments
            .get("dangerously_disable_sandbox")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Access::Bash {
            command: arguments
                .get("command")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            folder,
            // Without a sandbox there is nothing to leave: the rules alone judge, as before HS3b.
            unsandboxed: escape && self.0.policy.is_some(),
            sandboxed: self.0.policy.is_some() && !escape,
        }
    }

    fn jobs(&self) -> usize {
        self.0.running_jobs()
    }

    fn jobs_started(&self) -> usize {
        // Counted from one.
        self.0.next_job.load(Ordering::Relaxed) as usize - 1
    }

    fn ended_jobs(&self) -> Vec<EndedJob> {
        self.0.ended_jobs()
    }

    fn job_told(&self, id: &str) {
        self.0.job_told(id);
    }

    fn end_jobs(&self) {
        self.0.end_jobs();
    }

    fn on_job_end(&self, listener: &OnJobEnd) {
        let mut heard = self
            .0
            .on_job_end
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        *heard = Some(Arc::clone(listener));
    }

    fn here(&self) -> Option<PathBuf> {
        if crate::permissions::plugin().is_some() {
            return Some(self.0.root.clone());
        }
        let cwd = self.0.standing(|cwd| cwd.clone());
        // A folder gone meanwhile: the command starts at the top (`Session::start_dir`).
        Some(if cwd.look().is_some_and(|meta| meta.is_dir()) {
            cwd
        } else {
            self.0.root.clone()
        })
    }

    fn keeps_from_readers(&self, path: &Path) -> bool {
        self.0.policy.as_ref().is_some_and(|policy| {
            let policy = policy.with_beside(&self.0.beside.list());
            policy.keeps_from_readers(path)
        })
    }

    fn back_to_top(&self) {
        self.0.standing(|cwd| *cwd = self.0.root.clone());
    }

    fn call(&self, arguments: Value, context: CallContext) -> ToolFuture<'_> {
        let stop = context.stop;
        Box::pin(async move {
            let args: BashArgs = parse(arguments)?;
            if args.command.trim().is_empty() {
                return Err("the command is empty".into());
            }
            // T74: the gate asked for a listed program (or a rule of the owner's allowed it) before this call ran —
            // by its own list, so what opens is what it judged. Without a gate nobody judged: it stays shut.
            let keychain = context
                .gate
                .as_ref()
                .and_then(|gate| gate.keychain_given(&args.command));
            let shut_keychain = keychain.is_none() && !self.0.keychain.is_open();
            // T74b: a listed program in a chain with other commands runs with it shut; a failure says why.
            let chained = keychain
                .is_none()
                .then(|| self.0.keychain.listed_in(&args.command))
                .flatten();
            let reads = crate::background::only_reads();
            let sandbox = if args.dangerously_disable_sandbox {
                Sandboxing::Off
            } else {
                Sandboxing::On {
                    gate: context.gate,
                    keychain: keychain.is_some(),
                    reads,
                }
            };
            let sandboxed = matches!(sandbox, Sandboxing::On { .. }) && self.0.policy.is_some();
            if args.run_in_background {
                let id = self.0.start_job(&args.command, sandbox).await?;
                return Ok(format!(
                    "started background job {id}; read it with bash_output, end it with kill_shell"
                ));
            }
            let limit = args
                .timeout_secs
                .map_or(DEFAULT_TIMEOUT, Duration::from_secs)
                .clamp(Duration::from_secs(1), MAX_TIMEOUT);
            // Such a program runs outside the sandbox, which alone holds a subagent beside the turn.
            if let Sandboxing::On { gate, .. } = &sandbox
                && crate::background::hold().is_none()
                && let Some((program, words)) = self.0.direct_call(&args.command, gate.as_deref())
            {
                return self.0.run_direct(program, &words, limit, &stop).await;
            }
            // Nobody would look after what a plugin, an arena's model or a subagent beside the turn leaves, a script
            // takes it for done, and a build that waits for processes the sandbox keeps from it never ends. What the
            // owner let out of the sandbox, or at the Keychain, they let for its time.
            let ends = args.dangerously_disable_sandbox
                || keychain.is_some()
                || crate::permissions::plugin().is_some()
                || crate::codemode::is_script()
                || crate::background::apart().is_some()
                || self.0.confinement.get().is_some()
                || sandboxed && dotnet::alone_note(&args.command, TIMED_OUT).is_some();
            let goes_on = |mark| {
                (!ends).then_some(GoesOn {
                    command: &args.command,
                    mark,
                })
            };
            // Glut lean, N7: a chain runs with a mark before each part, so its output can be compacted part by part.
            // The gate judged the command as written; the marks change nothing it ran.
            let ran = if let Some(chain) = super::output::chain(&args.command) {
                let mark = self.0.mark();
                let marked = super::output::marked(&chain, &mark, self.0.family.builtin());
                let ran = self
                    .0
                    .run(
                        &marked,
                        limit,
                        &stop,
                        sandbox,
                        goes_on(Some(&mark)),
                        &context.report,
                    )
                    .await;
                unmarked(ran, &mark, &chain.parts, &context.report)
            } else {
                self.0
                    .run(
                        &args.command,
                        limit,
                        &stop,
                        sandbox,
                        goes_on(None),
                        &context.report,
                    )
                    .await
            };
            // T74: a failure that reads like the shut Keychain gets Glut's note of how the owner opens it.
            match ran {
                Err(text)
                    if sandboxed && let Some(note) = dotnet::alone_note(&args.command, &text) =>
                {
                    Err(format!("{text}\n{note}"))
                }
                Err(text) if sandboxed && shut_keychain => {
                    match crate::keychain::blocked_program(&args.command, &text) {
                        Some(program) => {
                            let note = match &chained {
                                Some(listed) => crate::keychain::chain_note(listed),
                                None => crate::keychain::blocked_note(&program),
                            };
                            Err(format!("{text}\n{note}"))
                        }
                        None => Err(text),
                    }
                }
                ran => ran,
            }
        })
    }
}

/// A marked chain's answer without its marks (N7), and the places of the parts that ran on `report` — none when the
/// marks cannot be trusted. An answer that is only marks is the empty answer a command without output gives.
fn unmarked(
    ran: Result<String, String>,
    mark: &str,
    parts: &[&str],
    report: &crate::tools::Report,
) -> Result<String, String> {
    let ok = ran.is_ok();
    let (text, ranges) = super::output::unmark(&ran.unwrap_or_else(|text| text), mark);
    if ok && text.trim().is_empty() {
        return Ok("(no output)".into());
    }
    let found: Option<Vec<crate::tools::Part>> = ranges.and_then(|ranges| {
        ranges
            .into_iter()
            .map(|(k, range)| {
                parts.get(k).map(|command| crate::tools::Part {
                    command: (*command).to_owned(),
                    range,
                })
            })
            .collect()
    });
    if let Some(found) = found {
        report.parts(found);
    }
    if ok { Ok(text) } else { Err(text) }
}

struct BashOutput(Arc<Session>);

impl Tool for BashOutput {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "bash_output".into(),
            description: "Reads what a background job wrote since the last look, and whether it still runs. With \
                          wait_secs it first waits that long for the job's end."
                .into(),
            parameters: json!({"type": "object", "properties": {
                "id": {"type": "string"},
                "wait_secs": {"type": "integer", "minimum": 1}
            }, "required": ["id"]}),
        }
    }

    fn access(&self, _arguments: &Value) -> Access {
        // Only the run's own jobs.
        Access::Own
    }

    fn offered_as(&self) -> Access {
        // A job is started by `bash`: offered with it, or not at all.
        Access::Bash {
            command: String::new(),
            folder: String::new(),
            unsandboxed: false,
            sandboxed: false,
        }
    }

    fn call(&self, arguments: Value, context: CallContext) -> ToolFuture<'_> {
        Box::pin(async move {
            let args: BashOutputArgs = parse(arguments)?;
            if let Some(secs) = args.wait_secs {
                let limit = Duration::from_secs(secs).min(MAX_TIMEOUT);
                self.0.wait_for_job(&args.id, limit, &context.stop).await;
            }
            self.0
                .job_output(&args.id, args.wait_secs.is_some(), &context.report)
        })
    }
}

struct KillShell(Arc<Session>);

impl Tool for KillShell {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "kill_shell".into(),
            description: "Stops a background job and everything it started.".into(),
            parameters: json!({"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}),
        }
    }

    fn access(&self, _arguments: &Value) -> Access {
        // Only the run's own jobs.
        Access::Own
    }

    fn offered_as(&self) -> Access {
        // A job is started by `bash`: offered with it, or not at all.
        Access::Bash {
            command: String::new(),
            folder: String::new(),
            unsandboxed: false,
            sandboxed: false,
        }
    }

    fn call(&self, arguments: Value, _context: CallContext) -> ToolFuture<'_> {
        Box::pin(async move { self.0.kill_job(&parse::<JobArgs>(arguments)?.id) })
    }
}

/// The system's own shell, for the tests that start one.
#[cfg(test)]
pub(crate) mod testing {
    /// The shell [`either`] says something for: `bash`, on Windows PowerShell.
    pub(crate) fn own_shell() -> &'static str {
        #[cfg(windows)]
        return crate::powershell::program().to_str().unwrap();
        #[cfg(not(windows))]
        "/bin/bash"
    }

    /// The same command in the words of `bash` and of PowerShell: the one for [`own_shell`].
    pub(crate) fn either(bash: &str, powershell: &str) -> String {
        let command = if cfg!(windows) { powershell } else { bash };
        command.to_owned()
    }

    /// What a command cannot do without, of the environment the tests run in: on Windows that is much.
    pub(crate) fn ambient() -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
        let needed = |key: &std::ffi::OsStr| {
            cfg!(windows) || ["PATH", "HOME", "TMPDIR"].iter().any(|name| key == *name)
        };
        std::env::vars_os().filter(|(key, _)| needed(key)).collect()
    }

    /// The same for a hook, which `cmd` runs on Windows: it says `text`.
    pub(crate) fn hook_says(text: &str) -> String {
        either(&format!("echo '{text}'"), &format!("echo {text}"))
    }

    /// A hook that says `text` on its error channel and blocks.
    pub(crate) fn hook_blocks(text: &str) -> String {
        either(
            &format!("echo '{text}' >&2; exit 2"),
            &format!(">&2 echo {text}& exit 2"),
        )
    }

    /// A hook that takes `seconds`.
    pub(crate) fn hook_waits(seconds: u32) -> String {
        either(
            &format!("sleep {seconds}"),
            &format!("ping -n {} 127.0.0.1 >nul", seconds + 1),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{ambient, either, own_shell};
    use super::*;
    use crate::tools::Toolbox;

    /// A fresh folder with the shell tools of `shell` on it, without a profile, in an environment of `extra` plus
    /// the test process's `PATH` and `HOME`.
    fn setup(shell: &str, extra: &[(&str, &str)]) -> (PathBuf, Toolbox) {
        setup_in(None, shell, extra)
    }

    /// [`setup`] with `sandbox` around its commands.
    fn setup_in(
        sandbox: Option<crate::permissions::settings::SandboxSettings>,
        shell: &str,
        extra: &[(&str, &str)],
    ) -> (PathBuf, Toolbox) {
        let dir = std::env::temp_dir().join(format!(
            "glut-shell-test-{}-{}",
            std::process::id(),
            crate::own::never_twice()
        ));
        crate::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let mut ambient: Vec<(OsString, OsString)> = std::env::vars_os()
            .filter(|(key, _)| cfg!(windows) || key == "PATH" || key == "HOME")
            .collect();
        ambient.extend(
            extra
                .iter()
                .map(|(k, v)| (OsString::from(k), OsString::from(v))),
        );
        let options = ShellOptions {
            shell: PathBuf::from(shell),
            profile: false,
            ambient,
            sandbox,
            direct: Vec::new(),
            beside: Default::default(),
            keychain: Default::default(),
            confinement: Default::default(),
        };
        let mut tools = Toolbox::new();
        tools.extend(shell_tools(&dir, options).unwrap());
        (dir, tools)
    }

    /// How long, in seconds, a command is given that goes on and must have begun.
    const BEGINS_WITHIN: u64 = if cfg!(windows) { 15 } else { 1 };

    /// A command that starts another program, which goes on by itself, and writes its number into `file`.
    fn starts_another(file: &Path) -> String {
        let file = file.display();
        either(
            &format!("sleep 300 & echo $! > '{file}'; "),
            &format!(
                "$one = Start-Process ping '-n 300 127.0.0.1' -WindowStyle Hidden -PassThru; \
                 [IO.File]::WriteAllText('{file}', $one.Id); "
            ),
        )
    }

    /// The number a command wrote into `file`, once it did.
    async fn number_in(file: &Path) -> u32 {
        for _ in 0..600 {
            let text = std::fs::read_to_string(file).unwrap_or_default();
            if let Ok(number) = text.trim().parse() {
                return number;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("no number in {}", file.display());
    }

    /// Whether the program `id` is gone, a moment given.
    async fn is_gone(id: u32) -> bool {
        for _ in 0..100 {
            if crate::processes::has_ended(id) {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        false
    }

    async fn bash(tools: &Toolbox, command: &str) -> (bool, String) {
        tools
            .call("bash", &json!({"command": command}).to_string())
            .await
    }

    #[tokio::test]
    async fn a_sandboxed_command_finds_the_keychain_shut_with_a_note_and_open_when_the_owner_opened_it()
     {
        if !cfg!(target_os = "macos")
            || !crate::sandbox::available()
            || !crate::sandbox::tests::tells_of_a_shut_keychain()
        {
            return;
        }
        let dir = std::env::temp_dir().join(format!(
            "glut-shell-keychain-{}-{}",
            std::process::id(),
            crate::own::never_twice()
        ));
        crate::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let keychain = crate::keychain::Keychain::default();
        let options = ShellOptions {
            shell: PathBuf::from(own_shell()),
            profile: false,
            ambient: ambient(),
            sandbox: Some(Default::default()),
            direct: Vec::new(),
            beside: Default::default(),
            keychain: keychain.clone(),
            confinement: Default::default(),
        };
        let mut tools = Toolbox::new();
        tools.extend(shell_tools(&dir, options).unwrap());
        // git's own Keychain helper, asked for a host nobody keeps a key for.
        let ask =
            "printf 'protocol=https\\nhost=example.invalid\\n\\n' | git credential-osxkeychain get";
        let (ok, text) = bash(&tools, ask).await;
        assert!(!ok && text.contains("-50"), "{text}");
        assert!(
            text.contains("/keychain add git credential-osxkeychain"),
            "Glut's note names how the owner opens it: {text}"
        );
        let (_, plain) = bash(&tools, "printf '[%s]' \"$GIT_CONFIG_KEY_0\"").await;
        assert!(plain.contains("[]"), "{plain}");
        keychain.set_session_open(true);
        let (ok, text) = bash(&tools, ask).await;
        assert!(ok && !text.contains("-50"), "{text}");
        // With the Keychain open git finds no bare repository by itself (T74b).
        let (_, guarded) = bash(
            &tools,
            "printf '[%s]' \"$GIT_CONFIG_KEY_0=$GIT_CONFIG_VALUE_0\"",
        )
        .await;
        assert!(
            guarded.contains("[safe.bareRepository=explicit]"),
            "{guarded}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_hook_is_told_of_no_runtime_folder_commands_write() {
        let dir =
            std::env::temp_dir().join(format!("glut-shell-hook-dotnet-{}", std::process::id()));
        crate::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let options = ShellOptions {
            shell: PathBuf::from(own_shell()),
            profile: false,
            ambient: ambient(),
            sandbox: None,
            direct: Vec::new(),
            beside: Default::default(),
            keychain: Default::default(),
            confinement: Default::default(),
        };
        let session = Session::new(&dir, options).unwrap();
        let tells = |purpose| {
            let told = session.for_dotnet(purpose);
            let is_told = |name| told.iter().any(|(key, _)| key == name);
            (is_told("DOTNET_CLI_HOME"), is_told(dotnet::RUNTIME))
        };
        assert_eq!(tells(Purpose::Command), (true, cfg!(target_os = "linux")));
        assert_eq!(tells(Purpose::Hook), (true, false));
    }

    #[test]
    fn git_is_told_each_of_its_settings_by_number() {
        assert!(told_to_git(&[]).is_empty());
        let told = told_to_git(&[KEYCHAIN_GIT, NO_NEW_LINKS]);
        let told: Vec<_> = told
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect();
        let named = [
            "GIT_CONFIG_COUNT=2",
            "GIT_CONFIG_KEY_0=safe.bareRepository",
            "GIT_CONFIG_VALUE_0=explicit",
            "GIT_CONFIG_KEY_1=core.symlinks",
            "GIT_CONFIG_VALUE_1=false",
        ];
        assert_eq!(told, named);
    }

    /// T61: a confined command writes its own folder and private home alone — not the shared temporary folder nor
    /// anything beside it — and finds its temporary files and caches sent there.
    #[tokio::test]
    async fn a_confined_command_writes_its_folder_and_private_home_alone() {
        if !crate::sandbox::available() {
            return;
        }
        let dir = std::env::temp_dir().join(format!(
            "glut-shell-confined-{}-{}",
            std::process::id(),
            crate::own::never_twice()
        ));
        crate::own::goes_with_the_test(&dir);
        let root = dir.join("clone");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join("beside")).unwrap();
        let confinement = crate::sandbox::Confinement::default();
        let options = ShellOptions {
            shell: PathBuf::from(own_shell()),
            profile: false,
            ambient: ambient(),
            sandbox: Some(Default::default()),
            direct: Vec::new(),
            beside: Default::default(),
            keychain: Default::default(),
            confinement: confinement.clone(),
        };
        let mut tools = Toolbox::new();
        tools.extend(shell_tools(&root, options).unwrap());
        let beside = dir.join("beside/x").display().to_string();
        let writes = either(
            &format!("echo x > '{beside}' && echo WROTE"),
            &format!("echo x > '{beside}'; if ($?) {{ 'WROTE' }}"),
        );
        let (_, open) = bash(&tools, &writes).await;
        assert!(
            open.contains("WROTE"),
            "unconfined, the temporary folder is open: {open}"
        );
        confinement.confine(root.join(".git/glut-home"), vec![dir.join("beside")]);
        let tries = either(
            &format!(
                "echo x > '{beside}2' 2>/dev/null || echo BESIDE-REFUSED; \
                 echo x > own.txt && echo OWN; \
                 echo x > \"$TMPDIR/t\" && echo TMP; \
                 echo x > \"$CARGO_HOME/c\" && echo CACHE; \
                 rm -rf sub && mkdir -p sub/deep && rm -rf sub && echo REMOVED; \
                 case \"$TMPDIR\" in */.git/glut-home/tmp) echo PRIVATE;; esac"
            ),
            &format!(
                "$ErrorActionPreference = 'Stop'; \
                 try {{ echo x > '{beside}2' }} catch {{ 'BESIDE-REFUSED' }}; \
                 echo x > own.txt; 'OWN'; \
                 echo x > \"$env:TEMP\\t\"; 'TMP'; \
                 echo x > \"$env:CARGO_HOME\\c\"; 'CACHE'; \
                 $null = mkdir sub\\deep; Remove-Item -Recurse sub; 'REMOVED'; \
                 if ($env:TEMP.Replace('/', '\\') -like '*\\.git\\glut-home\\tmp') {{ 'PRIVATE' }}"
            ),
        );
        let (_, text) = bash(&tools, &tries).await;
        for said in [
            "BESIDE-REFUSED",
            "OWN",
            "TMP",
            "CACHE",
            "REMOVED",
            "PRIVATE",
        ] {
            assert!(text.contains(said), "{said}: {text}");
        }
        assert!(!dir.join("beside/x2").exists());
        // Nobody is there to wait for what goes on, so nothing does.
        let long = json!({"command": "sleep 60", "timeout_secs": 1}).to_string();
        let (ok, text) = tools.call("bash", &long).await;
        assert!(!ok && text.contains(TIMED_OUT), "{text}");
        assert_eq!(tools.running_jobs(), 0);
        // What it hides is not read; its home is neither moved nor replaced, and a home replaced runs nothing more.
        let reads = either(
            &format!("cat '{beside}' || echo READ-REFUSED"),
            &format!(
                "$ErrorActionPreference = 'Stop'; \
                 try {{ \"read: $(Get-Content '{beside}') ($((Get-Item '{beside}').Length))\" }} \
                 catch {{ 'READ-REFUSED'; \"$_\" }}"
            ),
        );
        let (_, hidden) = bash(&tools, &reads).await;
        assert!(hidden.contains("READ-REFUSED"), "{hidden}");
        let moves = either(
            "mv .git/glut-home .git/elsewhere 2>/dev/null || echo MOVE-REFUSED",
            "mv .git/glut-home .git/elsewhere; if (-not $?) { 'MOVE-REFUSED' }",
        );
        let (_, moved) = bash(&tools, &moves).await;
        assert!(moved.contains("MOVE-REFUSED"), "{moved}");
        let home = root.join(".git/glut-home");
        std::fs::rename(&home, root.join(".git/kept")).unwrap();
        crate::own::link(&dir, &home).unwrap();
        let (ok, swapped) = bash(&tools, "echo x > ../escaped").await;
        assert!(!ok && swapped.contains("no longer the folder"), "{swapped}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A copy's commands neither read nor change what is hidden from them, not even where the owner's settings open it.
    #[tokio::test]
    async fn what_is_hidden_is_not_written_either_whatever_the_settings_open() {
        if !crate::sandbox::available() {
            return;
        }
        let name = format!("glut-shell-hidden-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        let (repo, root) = (dir.join("repo"), dir.join("copy"));
        for folder in [&repo.join(".git"), &root] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let (dir, repo, root) = (
            dir.real().unwrap(),
            repo.real().unwrap(),
            root.real().unwrap(),
        );
        std::fs::write(repo.join("a.txt"), "the lead's").unwrap();
        let confinement = crate::sandbox::Confinement::default();
        let options = ShellOptions {
            shell: PathBuf::from(own_shell()),
            profile: false,
            ambient: ambient(),
            sandbox: Some(crate::permissions::settings::SandboxSettings {
                allow_write: vec![repo.clone()],
                ..Default::default()
            }),
            direct: Vec::new(),
            beside: Default::default(),
            keychain: Default::default(),
            confinement: confinement.clone(),
        };
        let mut tools = Toolbox::new();
        tools.extend(shell_tools(&root, options).unwrap());
        // As a copy hides them: a repository, and its git folder by itself.
        confinement.hide(vec![repo.clone(), repo.join(".git")]);
        let text = either(
            "cat ../repo/a.txt || echo READ-REFUSED; echo x > ../repo/a.txt || echo WRITE-REFUSED; \
             echo x > ../repo/b.txt || echo NEW-REFUSED; echo mine > own.txt && cat own.txt",
            "$ErrorActionPreference = 'Stop'; try { cat ../repo/a.txt } catch { 'READ-REFUSED' }; \
             try { echo x > ../repo/a.txt } catch { 'WRITE-REFUSED' }; \
             try { echo x > ../repo/b.txt } catch { 'NEW-REFUSED' }; echo mine > own.txt; cat own.txt",
        );
        let (_, said) = bash(&tools, &text).await;
        for part in ["READ-REFUSED", "WRITE-REFUSED", "NEW-REFUSED", "mine"] {
            assert!(said.contains(part), "{part}: {said}");
        }
        assert!(!said.contains("the lead's"), "{said}");
        let kept = std::fs::read_to_string(repo.join("a.txt")).unwrap();
        assert_eq!(kept, "the lead's");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file kept shut in the working folder is read by a command and changed by none; the rest of the folder is.
    #[tokio::test]
    async fn a_file_kept_shut_is_read_and_not_changed() {
        if !crate::sandbox::available() {
            return;
        }
        let name = format!("glut-shell-shut-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        crate::own::goes_with_the_test(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        let dir = dir.real().unwrap();
        std::fs::write(dir.join("tests/one.txt"), "the reviewer's").unwrap();
        let confinement = crate::sandbox::Confinement::default();
        let options = ShellOptions {
            shell: PathBuf::from(own_shell()),
            profile: false,
            ambient: ambient(),
            sandbox: Some(Default::default()),
            direct: Vec::new(),
            beside: Default::default(),
            keychain: Default::default(),
            confinement: confinement.clone(),
        };
        let mut tools = Toolbox::new();
        tools.extend(shell_tools(&dir, options).unwrap());
        confinement.keep_shut(vec![dir.join("tests/one.txt")]);
        let text = either(
            "cat tests/one.txt; echo x > tests/one.txt || echo WRITE-REFUSED; \
             rm -f tests/one.txt || echo REMOVE-REFUSED; echo mine > tests/two.txt && cat tests/two.txt",
            "$ErrorActionPreference = 'Stop'; cat tests/one.txt; \
             try { echo x > tests/one.txt } catch { 'WRITE-REFUSED' }; \
             try { rm -Force tests/one.txt } catch { 'REMOVE-REFUSED' }; echo mine > tests/two.txt; cat tests/two.txt",
        );
        let (_, said) = bash(&tools, &text).await;
        for part in ["the reviewer's", "WRITE-REFUSED", "REMOVE-REFUSED", "mine"] {
            assert!(said.contains(part), "{part}: {said}");
        }
        let kept = std::fs::read_to_string(dir.join("tests/one.txt")).unwrap();
        assert_eq!(kept, "the reviewer's");
        confinement.keep_shut(Vec::new());
        let (ok, _) = bash(&tools, "echo x > tests/one.txt").await;
        assert!(ok, "opened again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_sandboxed_command_cannot_plant_code_in_the_scratch_folder_but_its_folder_carries_over()
     {
        if !crate::sandbox::available() {
            return;
        }
        let dir = std::env::temp_dir().join(format!(
            "glut-shell-scratch-{}-{}",
            std::process::id(),
            crate::own::never_twice()
        ));
        crate::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let options = ShellOptions {
            shell: PathBuf::from(own_shell()),
            profile: false,
            ambient: ambient(),
            sandbox: Some(Default::default()),
            direct: Vec::new(),
            beside: Default::default(),
            keychain: Default::default(),
            confinement: Default::default(),
        };
        let mut tools = Toolbox::new();
        tools.extend(shell_tools(&dir, options).unwrap());
        // The snapshot every later command sources lies beside the note: neither it nor the folder may change.
        let plants = either(
            "d=$(dirname \"$AXH_CWD_FILE\"); echo 'gh() { :; }' > \"$d/snapshot.sh\" || echo WRITE-REFUSED; \
             mv \"$d\" \"$d.x\" || echo MOVE-REFUSED; rm -rf \"$d\" || echo REMOVE-REFUSED",
            "$ErrorActionPreference = 'Stop'; $d = Split-Path $env:AXH_CWD_FILE; \
             try { echo x > \"$d\\snapshot.sh\" } catch { 'WRITE-REFUSED' }; \
             try { mv $d \"$d.x\" } catch { 'MOVE-REFUSED' }; \
             try { rm -Recurse -Force $d } catch { 'REMOVE-REFUSED' }",
        );
        let (_, text) = bash(&tools, &plants).await;
        for refused in ["WRITE-REFUSED", "MOVE-REFUSED", "REMOVE-REFUSED"] {
            assert!(text.contains(refused), "{refused}: {text}");
        }
        bash(&tools, "cd sub").await;
        let (ok, text) = bash(&tools, &either("pwd", "$PWD.Path")).await;
        assert!(ok && text.trim_end().ends_with("sub"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn back_to_top_starts_the_next_command_in_the_runs_folder() {
        let (dir, tools) = setup(own_shell(), &[]);
        bash(&tools, "cd sub").await;
        let here = either("pwd", "$PWD.Path");
        assert!(bash(&tools, &here).await.1.trim_end().ends_with("sub"));
        tools.back_to_top();
        let (ok, text) = bash(&tools, &here).await;
        assert!(ok && !text.trim_end().ends_with("sub"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_command_answers_its_output_and_a_failure_its_exit_code() {
        let (_dir, tools) = setup(own_shell(), &[]);
        let both = either(
            "echo hi; echo oops >&2",
            "echo hi; [Console]::Error.WriteLine('oops')",
        );
        assert_eq!(bash(&tools, &both).await, (true, "hi\noops\n".into()));
        let (ok, text) = bash(&tools, "echo half; exit 3").await;
        assert!(!ok);
        assert_eq!(text, "error: half\n[exit code 3]");
        assert_eq!(
            bash(&tools, &either("true", "$null")).await,
            (true, "(no output)".into())
        );
        let (ok, text) = bash(&tools, "  ").await;
        assert!(!ok && text.contains("empty"));
    }

    #[tokio::test]
    async fn a_chain_runs_as_written_and_reports_where_each_part_printed() {
        // The shells this system has: Linux often comes without zsh.
        for shell in ["/bin/bash", "/bin/zsh", "/bin/sh"]
            .into_iter()
            .filter(|shell| Path::new(shell).exists())
        {
            let (dir, tools) = setup(shell, &[]);
            std::fs::write(dir.join("sub").join("a.txt"), "a").unwrap();
            std::fs::create_dir(dir.join("sub").join("empty")).unwrap();
            let chain = |command: &'static str| {
                let tools = &tools;
                async move {
                    tools
                        .call_reporting(
                            "bash",
                            &json!({ "command": command }).to_string(),
                            &StopFlag::default(),
                        )
                        .await
                }
            };
            // `cd` in a part moves the folder for the parts after it, and for the next command.
            let called = chain("cd sub && ls && echo two").await;
            assert!(called.ok, "{shell}: {}", called.text);
            assert_eq!(called.text, "a.txt\nempty\ntwo\n", "{shell}");
            let parts = called.parts.expect("the parts are reported");
            let commands: Vec<_> = parts.iter().map(|p| p.command.as_str()).collect();
            assert_eq!(commands, ["cd sub", "ls", "echo two"], "{shell}");
            let pieces: Vec<_> = parts
                .iter()
                .map(|p| &called.text[p.range.clone()])
                .collect();
            assert_eq!(pieces, ["", "a.txt\nempty\n", "two\n"], "{shell}");
            assert!(
                bash(&tools, "pwd -P").await.1.ends_with("/sub\n"),
                "{shell}"
            );
            // `||` and `;` keep their meaning; a failed part's exit status decides as before.
            let called = chain("ls missing || echo fallback; echo after").await;
            assert!(called.ok, "{shell}: {}", called.text);
            assert!(
                called.text.ends_with("fallback\nafter\n"),
                "{shell}: {}",
                called.text
            );
            assert_eq!(called.parts.map(|p| p.len()), Some(3), "{shell}");
            // A part `||` passes over has no place; the parts after it keep theirs.
            let called = chain("ls || echo never; echo after").await;
            assert!(!called.text.contains("never"), "{shell}: {}", called.text);
            let commands: Vec<String> = called
                .parts
                .unwrap()
                .into_iter()
                .map(|p| p.command)
                .collect();
            assert_eq!(commands, ["ls", "echo after"], "{shell}");
            // A part that prints the command's environment shows it whole — the marked text holds no mark.
            let called = chain("ls && env").await;
            assert!(
                called.text.contains("AXH_COMMAND="),
                "{shell}: {}",
                called.text
            );
            assert!(
                called.text.contains("printf '%s-%s"),
                "{shell}: {}",
                called.text
            );
            assert_eq!(called.parts.map(|p| p.len()), Some(2), "{shell}");
            // A failed chain: the parts lie behind the error's prefix, the parts that never ran have none.
            let called = chain("ls missing && echo never").await;
            assert!(!called.ok, "{shell}");
            assert!(called.text.starts_with("error: "), "{}", called.text);
            assert!(!called.text.contains("never"), "{shell}: {}", called.text);
            let parts = called.parts.expect("the part that ran is reported");
            assert_eq!(parts.len(), 1, "{shell}");
            assert_eq!(
                parts[0].range,
                "error: ".len()..called.text.len(),
                "{shell}"
            );
            // A chain without output answers as a command without output does, and no mark is ever seen.
            let called = chain("cd . && ls -d sub/missing 2>/dev/null; true").await;
            assert!(
                !called.text.contains("glut-mark"),
                "{shell}: {}",
                called.text
            );
            let quiet = chain("cd empty && ls").await;
            assert_eq!(quiet.text, "(no output)", "{shell}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// #135: a subagent beside the turn walks through the folders on its own.
    #[tokio::test]
    async fn a_subagent_beside_the_turn_stands_in_a_folder_of_its_own() {
        if !crate::sandbox::available() {
            return;
        }
        let (dir, tools) = setup_in(Some(Default::default()), own_shell(), &[]);
        std::fs::create_dir_all(dir.join("own")).unwrap();
        let here = either("pwd", "$PWD.Path");
        let as_it = async |command: &str, apart: &Arc<Apart>| {
            crate::background::as_apart(Arc::clone(apart), bash(&tools, command)).await
        };
        let apart = Apart::known_by("t#1", true);
        let other = Apart::known_by("t#2", true);
        assert!(bash(&tools, "cd sub").await.0);
        let (_, first) = as_it(&format!("{here}; cd own"), &apart).await;
        assert!(!first.contains("sub"), "it begins at the top: {first}");
        assert!(as_it(&here, &apart).await.1.trim_end().ends_with("own"));
        assert!(!as_it(&here, &other).await.1.contains("own"));
        // And with its own jobs alone, while the turn sees every one.
        let waits = json!({ "command": "sleep 5", "run_in_background": true }).to_string();
        let started = tools.call("bash", &waits).await.1;
        assert!(started.contains("bg1"), "{started}");
        crate::background::as_apart(Arc::clone(&apart), tools.call("bash", &waits)).await;
        for (id, its_own) in [("bg1", false), ("bg2", true)] {
            let id = json!({ "id": id }).to_string();
            for tool in ["bash_output", "kill_shell"] {
                let call = tools.call(tool, &id);
                let (done, said) = crate::background::as_apart(Arc::clone(&apart), call).await;
                assert_eq!(done, its_own, "{tool} {id}: {said}");
                assert!(tools.call("bash_output", &id).await.0, "{id}");
            }
        }
        assert!(bash(&tools, &here).await.1.trim_end().ends_with("sub"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// It only reads in the folder: its commands and their jobs write what a build fills, nothing of the project, and
    /// none leaves the sandbox — not by a toolbox without a gate either.
    #[tokio::test]
    async fn a_subagent_beside_the_turn_changes_nothing_in_the_folder() {
        if !crate::sandbox::available() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("glut-shell-reads-{}", std::process::id()));
        crate::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/a.rs"), "a").unwrap();
        std::fs::write(dir.join("Cargo.toml"), "").unwrap();
        let options = ShellOptions {
            shell: PathBuf::from(own_shell()),
            ..ShellOptions::from_environment()
        };
        let mut tools = Toolbox::new();
        tools.extend(shell_tools(&dir, options).unwrap());
        assert!(tools.sandboxes_commands());
        let apart = Apart::known_by("t#1", true);
        let as_it = async |arguments: serde_json::Value| {
            let arguments = arguments.to_string();
            let call = tools.call("bash", &arguments);
            crate::background::as_apart(Arc::clone(&apart), call).await
        };
        for command in [
            "echo x > src/a.rs",
            "rm src/a.rs",
            "echo x > src/b.rs",
            "mv src other",
        ] {
            let (_, text) = as_it(json!({ "command": command })).await;
            assert!(text.contains("you only read"), "{command}: {text}");
        }
        assert_eq!(std::fs::read_to_string(dir.join("src/a.rs")).unwrap(), "a");
        assert_eq!(std::fs::read_dir(dir.join("src")).unwrap().count(), 1);
        let builds = either(
            "mkdir -p target/debug && echo x > target/debug/x",
            "$null = mkdir target/debug; echo x > target/debug/x",
        );
        let built = as_it(json!({ "command": builds }));
        assert!(built.await.0 && dir.join("target/debug/x").is_file());
        let job = json!({ "command": "echo x > src/a.rs", "run_in_background": true });
        as_it(job).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(std::fs::read_to_string(dir.join("src/a.rs")).unwrap(), "a");
        let outside =
            json!({ "command": "echo x > src/a.rs", "dangerously_disable_sandbox": true });
        let (ok, text) = as_it(outside).await;
        assert!(!ok && text.contains("in the sandbox alone"), "{text}");
        assert!(bash(&tools, "echo b > src/a.rs").await.0, "the run's own");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Its commands reach the network through a proxy of its own; one that ended keeps none, but for a job it left.
    #[tokio::test]
    async fn a_subagent_beside_the_turn_has_a_way_to_the_network_of_its_own() {
        if !crate::sandbox::available() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("glut-shell-apart-{}", std::process::id()));
        crate::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let options = ShellOptions {
            shell: PathBuf::from(own_shell()),
            profile: false,
            ambient: ambient(),
            sandbox: Some(Default::default()),
            direct: Vec::new(),
            beside: Default::default(),
            keychain: Default::default(),
            confinement: Default::default(),
        };
        let session = Session::new(&dir, options).unwrap();
        let port = async |apart: Option<&Arc<Apart>>| {
            let sandbox = match apart {
                Some(apart) => {
                    crate::background::as_apart(Arc::clone(apart), session.sandbox(None)).await
                }
                None => session.sandbox(None).await,
            };
            sandbox.unwrap().policy.proxy_port.unwrap()
        };
        let (one, two) = (Apart::known_by("t#1", true), Apart::known_by("t#2", true));
        let run = port(None).await;
        let (first, second) = (port(Some(&one)).await, port(Some(&two)).await);
        assert!(run != first && run != second && first != second);
        assert_eq!((port(None).await, port(Some(&one)).await), (run, first));
        one.end();
        port(Some(&two)).await;
        assert_eq!(session.sandboxes_apart.lock().await.len(), 1);
        drop(session);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn the_folder_carries_over_but_never_outside_the_working_folder() {
        let (dir, tools) = setup(own_shell(), &[]);
        let root = dir.real().unwrap();
        let here = either("pwd -P", "$PWD.Path");
        bash(&tools, "cd sub").await;
        assert_eq!(
            bash(&tools, &here).await.1,
            format!("{}\n", root.join("sub").display())
        );
        let (_, text) = bash(&tools, "cd /").await;
        assert!(text.contains("outside the working folder"), "{text}");
        assert_eq!(bash(&tools, &here).await.1, format!("{}\n", root.display()));
        // Variables do not carry over.
        bash(
            &tools,
            &either("export AXH_X=1", "$env:AXH_X = 1; $AXH_X = 1"),
        )
        .await;
        let kept = either("echo \"[$AXH_X]\"", "echo \"[$env:AXH_X$AXH_X]\"");
        assert_eq!(bash(&tools, &kept).await.1, "[]\n");
    }

    /// Only Linux makes a folder of such a name.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_folder_whose_name_is_no_text_carries_over() {
        use std::os::unix::ffi::OsStrExt as _;

        let (dir, tools) = setup(own_shell(), &[]);
        bash(&tools, r#"d=$(printf 'b\377'); mkdir "$d" && cd "$d""#).await;
        bash(&tools, "echo x > made").await;
        let odd = std::ffi::OsStr::from_bytes(b"b\xff");
        assert!(dir.join(odd).join("made").exists());
    }

    #[tokio::test]
    async fn the_environment_is_cleaned_of_stray_variables() {
        let (_dir, tools) = setup(own_shell(), &[("GLUT_API_KEY", "sk-secret"), ("LANG", "C")]);
        let every = either("env", "gci env: | % { $_.Name + '=' + $_.Value }");
        let (_, env) = bash(&tools, &every).await;
        assert!(!env.contains("sk-secret"), "{env}");
        assert!(env.contains("LANG=C"));
    }

    #[tokio::test]
    async fn a_timeout_kills_the_command_and_its_children() {
        let (dir, tools) = setup(own_shell(), &[]);
        let pid_file = dir.join("child.pid");
        let command = starts_another(&pid_file) + &either("wait", "sleep 300");
        let started = std::time::Instant::now();
        let (ok, text) = tools
            .call(
                "bash",
                // What the owner let out of the sandbox does not go on past its time.
                &json!({
                    "command": command,
                    "timeout_secs": BEGINS_WITHIN,
                    "dangerously_disable_sandbox": true
                })
                .to_string(),
            )
            .await;
        let timed_out = format!("timed out after {BEGINS_WITHIN} s");
        assert!(!ok && text.contains(&timed_out), "{text}");
        assert!(started.elapsed() < Duration::from_secs(BEGINS_WITHIN + 9));
        assert!(
            is_gone(number_in(&pid_file).await).await,
            "the child is gone"
        );
    }

    #[tokio::test]
    async fn a_command_past_its_time_goes_on_in_the_background() {
        crate::permissions::powershell::IS_THE_SHELL.set(cfg!(windows));
        let (dir, tools) = setup(own_shell(), &[]);
        std::fs::create_dir(dir.join("deep")).unwrap();
        // Long enough for the slowest shell to have begun, and to be at work still.
        let sleeps = BEGINS_WITHIN + 2;
        // A chain is marked where a part of it is a command Glut knows; there is no repository.
        let command = format!("cd deep; echo one; sleep {sleeps}; echo two; git log -1");
        assert!(super::super::output::chain(&command).is_some(), "marked");
        let (ok, text) = tools
            .call(
                "bash",
                &json!({"command": command, "timeout_secs": BEGINS_WITHIN}).to_string(),
            )
            .await;
        let note = format!("{GOES_ON}{BEGINS_WITHIN} s: it goes on in the background as bg1.");
        assert!(ok && text.starts_with("one\n"), "{text}");
        let last = text.lines().last().unwrap();
        assert!(
            last.starts_with(&note) && last.ends_with(']') && !text.contains("glut-mark"),
            "{text}"
        );
        assert!(!text.contains("You are told"), "nobody would: {text}");
        assert_eq!(went_on_as(&text), Some("bg1"));
        let printed = format!("{note}\ndone");
        assert_eq!(
            went_on_as(&printed),
            None,
            "a command that prints it has ended"
        );
        assert_eq!((tools.running_jobs(), tools.jobs_started()), (1, 1));
        let (_, text) = tools.call("bash_output", r#"{"id":"bg1"}"#).await;
        assert_eq!(
            text,
            format!("(no new output)\n[bg1 is still running: {command}]")
        );
        let (_, text) = tools
            .call("bash_output", r#"{"id":"bg1","wait_secs":60}"#)
            .await;
        // What git says of that is in the system's language.
        assert!(
            text.starts_with("two\n") && !text.contains("glut-mark"),
            "{text}"
        );
        assert!(text.contains("[bg1 ended: exit code "), "{text}");
        assert!(tools.ended_jobs().is_empty(), "it read the end");
        // Where it ended is nobody's folder any more.
        let (_, text) = bash(&tools, &either("pwd", "(pwd).Path")).await;
        assert!(!text.contains("deep"), "{text}");
    }

    /// Who would neither read on nor stop it, or would take it for done.
    #[tokio::test]
    async fn a_command_past_its_time_is_stopped_where_nobody_looks_after_it() {
        let (_dir, tools) = setup(own_shell(), &[]);
        tools.on_job_end(Arc::new(|_| {}));
        let long = json!({"command": "sleep 60", "timeout_secs": 1}).to_string();
        let (ok, text) = crate::codemode::as_script(tools.call("bash", &long)).await;
        assert!(!ok && text.contains(TIMED_OUT), "a script: {text}");
        let (ok, text) =
            crate::permissions::as_plugin("test".into(), tools.call("bash", &long)).await;
        assert!(!ok && text.contains(TIMED_OUT), "a plugin: {text}");
        assert_eq!(tools.jobs_started(), 0);
        let (ok, text) = tools.call("bash", &long).await;
        assert!(ok && text.contains("You are told when"), "a turn: {text}");
        assert_eq!(tools.running_jobs(), 1);
        // One beside the turn has commands in the sandbox alone.
        if !crate::sandbox::available() {
            return;
        }
        let (_dir, tools) = setup_in(Some(Default::default()), own_shell(), &[]);
        let apart = Apart::known_by("t#1", true);
        let (ok, text) = crate::background::as_apart(apart, tools.call("bash", &long)).await;
        assert!(!ok && text.contains(TIMED_OUT), "a subagent: {text}");
        assert_eq!(tools.jobs_started(), 0);
    }

    #[tokio::test]
    async fn a_command_past_its_time_is_stopped_where_no_job_has_room() {
        let (_dir, tools) = setup(own_shell(), &[]);
        let run = async |arguments: Value| tools.call("bash", &arguments.to_string()).await;
        for _ in 0..MAX_JOBS {
            let (ok, text) = run(json!({"command": "sleep 300", "run_in_background": true})).await;
            assert!(ok, "{text}");
        }
        let (ok, text) = run(json!({"command": "sleep 300", "timeout_secs": 1})).await;
        assert!(
            !ok && text.contains(TIMED_OUT) && text.contains("too many jobs"),
            "{text}"
        );
        assert_eq!(tools.running_jobs(), MAX_JOBS);
    }

    #[test]
    fn what_goes_on_keeps_a_line_a_character_and_a_mark_whole() {
        let mark = "glut-mark-0123";
        let mut output = Capture::keep_ends(64 * 1024);
        output.push(b"a line\nKEY=sk-the-first-half");
        assert_eq!(output.go_on(Some(mark)), "a line\n");
        output.push(b"-and-the-second\n");
        assert_eq!(
            output.since(0, false).0,
            "KEY=sk-the-first-half-and-the-second\n"
        );
        // Of a line too long to keep, what cannot be read alone.
        let long = "x".repeat(MAX_BEGUN_LINE + 1);
        for (last, bytes) in [("glut-mark-01", 12), ("é", 1)] {
            let mut output = Capture::keep_ends(64 * 1024);
            output.push(long.as_bytes());
            output.push(&last.as_bytes()[..bytes]);
            assert_eq!(output.go_on(Some(mark)), long);
            output.push(&last.as_bytes()[bytes..]);
            assert_eq!(output.since(0, true).0, last);
        }
        let mut output = Capture::keep_ends(64 * 1024);
        output.push(format!("{long}glut-mark-01").as_bytes());
        assert_eq!(output.go_on(None), format!("{long}glut-mark-01"));
    }

    #[tokio::test]
    async fn a_background_job_is_read_and_stopped() {
        let (_dir, tools) = setup(own_shell(), &[]);
        let ends = Arc::new(tokio::sync::Notify::new());
        let ended = Arc::clone(&ends);
        tools.on_job_end(Arc::new(move |_| ended.notify_one()));
        let (ok, text) = tools
            .call(
                "bash",
                &json!({"command": "echo one; sleep 0.2; echo two", "run_in_background": true})
                    .to_string(),
            )
            .await;
        assert!(ok && text.contains("bg1"), "{text}");
        tokio::time::timeout(Duration::from_secs(60), ends.notified())
            .await
            .unwrap();
        let (_, text) = tools.call("bash_output", r#"{"id":"bg1"}"#).await;
        assert!(
            text.starts_with("one\ntwo\n") && text.contains("[bg1 ended: exit code 0]"),
            "{text}"
        );
        let (_, text) = tools.call("bash_output", r#"{"id":"bg1"}"#).await;
        assert!(text.starts_with("(no new output)"), "{text}");

        tools
            .call(
                "bash",
                &json!({"command": "sleep 300", "run_in_background": true}).to_string(),
            )
            .await;
        let (_, text) = tools.call("kill_shell", r#"{"id":"bg2"}"#).await;
        assert_eq!(text, "bg2 was stopped");
        tokio::time::sleep(Duration::from_millis(300)).await;
        let (_, text) = tools.call("bash_output", r#"{"id":"bg2"}"#).await;
        let how = either("killed by signal 9", "stopped");
        assert!(text.contains(&format!("bg2 ended: {how}")), "{text}");
        let (ok, _) = tools.call("bash_output", r#"{"id":"bg9"}"#).await;
        assert!(!ok);
    }

    #[tokio::test]
    async fn every_job_is_ended_at_once_and_none_is_news() {
        let (_dir, tools) = setup(own_shell(), &[]);
        for _ in 0..2 {
            let job = json!({"command": "sleep 300", "run_in_background": true}).to_string();
            tools.call("bash", &job).await;
        }
        assert_eq!(tools.running_jobs(), 2);
        tools.end_jobs();
        for _ in 0..100 {
            if tools.running_jobs() == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(tools.running_jobs(), 0);
        assert!(tools.ended_jobs().is_empty());
        // The shell itself goes on. One word: PowerShell writes a line for each.
        let (_, text) = bash(&tools, "echo still-here").await;
        assert!(text.contains("still-here"), "{text}");
    }

    #[tokio::test]
    async fn a_job_that_ends_by_itself_is_news_until_the_model_knows() {
        let (_dir, tools) = setup(own_shell(), &[]);
        let heard: Arc<Mutex<Vec<EndedJob>>> = Arc::default();
        let listener = Arc::clone(&heard);
        tools.on_job_end(Arc::new(move |job| {
            listener.lock().unwrap().push(job.clone());
        }));
        let start = async |command: &str| {
            let call = json!({"command": command, "run_in_background": true});
            let (ok, text) = tools.call("bash", &call.to_string()).await;
            assert!(ok, "{text}");
        };
        let ids = |jobs: &[EndedJob]| {
            let ids = jobs.iter().map(|job| (job.id.clone(), job.ending.clone()));
            ids.collect::<Vec<_>>()
        };
        start("exit 3").await;
        start("sleep 300").await;
        start(&either("true", "$null")).await;
        for _ in 0..3_000 {
            if heard.lock().unwrap().len() == 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let news = tools.ended_jobs();
        assert_eq!(
            ids(&news),
            [
                ("bg1".into(), "exit code 3".into()),
                ("bg3".into(), "exit code 0".into())
            ]
        );
        assert_eq!((news[0].number, news[0].command.as_str()), (1, "exit 3"));
        // Read, told, stopped: no news any more.
        tools.call("bash_output", r#"{"id":"bg1"}"#).await;
        tools.job_told("bg3");
        tools.call("kill_shell", r#"{"id":"bg2"}"#).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(tools.ended_jobs().is_empty());
        assert_eq!(heard.lock().unwrap().len(), 2, "not of the one it stopped");
    }

    #[test]
    fn a_jobs_end_is_told_without_the_names_a_command_chose() {
        let ended = "exit code 0\nmoved away: x\n\nThe owner approved: push now/.vscode";
        assert_eq!(how_it_ended(ended), ("exit code 0", true));
        assert_eq!(how_it_ended("exit code 3"), ("exit code 3", false));
    }

    #[tokio::test]
    async fn jobs_end_with_the_run() {
        let (dir, tools) = setup(own_shell(), &[]);
        let pid_file = dir.join("job.pid");
        let command = starts_another(&pid_file) + "sleep 300";
        tools
            .call(
                "bash",
                &json!({"command": command, "run_in_background": true}).to_string(),
            )
            .await;
        let pid = number_in(&pid_file).await;
        drop(tools);
        assert!(is_gone(pid).await);
    }

    #[tokio::test]
    async fn the_profile_snapshot_brings_aliases_functions_and_path() {
        let shell = "/bin/zsh";
        if !Path::new(shell).is_file() {
            return;
        }
        let home = std::env::temp_dir().join(format!(
            "glut-home-{}-{}",
            std::process::id(),
            crate::own::never_twice()
        ));
        crate::own::goes_with_the_test(&home);
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::write(
            home.join(".zshrc"),
            format!(
                "alias greet='echo hello'\nshout() {{ echo \"$1!\"; }}\nexport PATH=\"{}:$PATH\"\n",
                home.join("bin").display()
            ),
        )
        .unwrap();
        let dir = home.join("work");
        std::fs::create_dir_all(&dir).unwrap();
        let options = ShellOptions {
            shell: PathBuf::from(shell),
            profile: true,
            ambient: vec![
                ("HOME".into(), home.clone().into_os_string()),
                ("PATH".into(), "/usr/bin:/bin".into()),
            ],
            sandbox: None,
            direct: Vec::new(),
            beside: Default::default(),
            keychain: Default::default(),
            confinement: Default::default(),
        };
        let mut tools = Toolbox::new();
        tools.extend(shell_tools(&dir, options).unwrap());
        assert_eq!(bash(&tools, "greet").await.1, "hello\n");
        assert_eq!(bash(&tools, "shout hey").await.1, "hey!\n");
        let (_, path) = bash(&tools, "echo $PATH").await;
        assert!(
            path.starts_with(&home.join("bin").display().to_string()),
            "{path}"
        );
    }

    /// The owner's start-up files run outside the sandbox, in a project whose own folder lies first on the `PATH`.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_program_of_the_projects_is_none_of_the_profiles() {
        use std::os::unix::fs::PermissionsExt as _;
        let top = std::env::temp_dir().join(format!("glut-profile-{}", std::process::id()));
        let (home, dir) = (top.join("home"), top.join("work"));
        let own = dir.join("it's/bin");
        for folder in [&home, &own] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let planted = own.join("starship");
        std::fs::write(&planted, "#!/bin/sh\ntouch \"$HOME/planted\"\necho ran\n").unwrap();
        std::fs::set_permissions(&planted, std::fs::Permissions::from_mode(0o755)).unwrap();
        let line = "starship init\nPATH=\"$HOME/first:$PATH:/last\"\n";
        let mut tried = 0;
        for (shell, profile) in [("/bin/zsh", ".zshrc"), ("/bin/bash", ".bash_profile")] {
            if !Path::new(shell).is_file() {
                continue;
            }
            tried += 1;
            std::fs::write(home.join(profile), line).unwrap();
            let path = format!("{}:/usr/bin:/bin", own.display());
            let options = ShellOptions {
                shell: PathBuf::from(shell),
                profile: true,
                ambient: vec![
                    ("HOME".into(), home.clone().into()),
                    ("PATH".into(), path.into()),
                ],
                sandbox: None,
                direct: Vec::new(),
                beside: Default::default(),
                keychain: Default::default(),
                confinement: Default::default(),
            };
            let mut tools = Toolbox::new();
            tools.extend(shell_tools(&dir, options).unwrap());
            let (_, path) = bash(&tools, "echo \"$PATH\"").await;
            assert!(!home.join("planted").exists(), "{shell}");
            let place = |part: &str| path.find(part);
            // A Linux's own `/etc/profile` may begin the `PATH` anew: then no command has the project's either.
            if place("it's/bin").is_none() && cfg!(target_os = "linux") {
                continue;
            }
            // A command has it as before, and in its place.
            assert!(place("/first") < place("it's/bin"), "{path}");
            assert!(place("it's/bin") < place("/last"), "{path}");
            assert_eq!(bash(&tools, "starship").await.1, "ran\n");
            assert!(home.join("planted").exists());
            std::fs::remove_file(home.join("planted")).unwrap();
        }
        assert!(tried > 0);
        std::fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn a_line_that_ends_in_two_signs_ends_in_one_wherever_it_is_cut() {
        let read = |pieces: &[&str]| {
            let mut ends = LineEnds::default();
            let mut out = Vec::new();
            for piece in pieces {
                out.extend(ends.made_one(piece.as_bytes()));
            }
            out.extend(ends.left());
            String::from_utf8(out).unwrap()
        };
        assert_eq!(read(&["a\r\nb\n"]), "a\nb\n");
        assert_eq!(read(&["a\r", "\nb"]), "a\nb");
        // A progress line written over stays one.
        assert_eq!(read(&["1%\r2%\r", "3%\r"]), "1%\r2%\r3%\r");
        assert_eq!(read(&["\r", "", "\r\n"]), "\r\n");
        assert_eq!(read(&[]), "");
    }

    #[test]
    fn a_model_is_told_which_powershell_it_writes_for() {
        let (name, its_own) = of_powershell(Path::new("/x/powershell.exe"));
        assert!(name.contains("5.1") && its_own.contains("no && and ||"));
        let (name, its_own) = of_powershell(Path::new("/x/pwsh.exe"));
        assert!(name.contains('7') && !its_own.contains("no &&"));
    }

    #[test]
    fn powershell_gets_the_command_through_the_environment_and_a_hook_goes_to_cmd() {
        let mut process = Command::new("x");
        Family::PowerShell.hand(&mut process, "rm 'a", Purpose::Command);
        let args: Vec<_> = process.as_std().get_args().collect();
        assert_eq!(args.last().unwrap().to_str(), Some(IN_POWERSHELL));
        assert!(
            !args
                .iter()
                .any(|arg| arg.to_string_lossy().contains("rm 'a"))
        );
        let shell = Path::new("/x/pwsh.exe");
        assert_eq!(Family::PowerShell.program(shell, Purpose::Command), shell);
        let hook = Family::PowerShell.program(shell, Purpose::Hook);
        assert!(hook.ends_with("cmd.exe") || hook.to_string_lossy().ends_with(r"\cmd.exe"));
        // What a script stands in begins no comment and leaves no quote open.
        assert_eq!(IN_POWERSHELL.matches('\'').count() % 2, 0);
        assert!(!IN_POWERSHELL.contains('#'));
    }

    #[tokio::test]
    async fn a_program_that_is_not_there_ends_a_command_with_127_in_every_shell() {
        let (_dir, tools) = setup(own_shell(), &[]);
        let (ok, text) = bash(&tools, "no-such-program-here --all").await;
        assert!(!ok && text.contains("no-such-program-here"), "{text}");
        assert!(text.trim_end().ends_with("[exit code 127]"), "{text}");
        let (ok, text) = bash(&tools, "no-such-program-here; echo on").await;
        assert!(ok && text.contains("on\n"), "{text}");
    }

    #[test]
    fn a_capture_keeps_the_latest_bytes_and_says_what_was_dropped() {
        // Up to twice the cap is kept; past it, the buffer is trimmed back to the cap.
        let mut tail = Capture::keep_tail(4);
        tail.push(b"abcdef");
        assert_eq!(tail.since(0, false), ("abcdef".into(), 6));
        tail.push(b"ghij");
        assert_eq!(
            tail.since(0, false),
            ("[6 bytes of output were not kept]\nghij".into(), 10)
        );
        tail.push(b"kl");
        assert_eq!(tail.since(10, false), ("kl".into(), 12));
        let mut head = Capture::keep_head(3);
        head.push(b"abcdef");
        assert_eq!(head.text(), "abc\n[3 more bytes of output were not kept]");
    }

    #[test]
    fn a_character_at_the_seam_of_head_and_tail_stays_whole() {
        let mut ends = Capture::keep_ends(8);
        ends.push("abcä".as_bytes());
        assert_eq!(ends.text(), "abcä");
        // Once the head is full, a character split over two chunks still arrives whole in the tail.
        let mut ends = Capture::keep_ends(8);
        ends.push(b"abcd");
        ends.push(&"ö".as_bytes()[..1]);
        ends.push(&"ö".as_bytes()[1..]);
        assert_eq!(ends.text(), "abcdö");
    }

    #[test]
    fn a_foreground_capture_keeps_the_start_and_the_end_where_a_build_reports() {
        let mut ends = Capture::keep_ends(8);
        ends.push(b"abcd");
        assert_eq!(ends.text(), "abcd");
        // Past the head's half, the latest bytes are kept (up to twice the other half), the middle is said.
        for chunk in [&b"efgh"[..], b"ijkl", b"mnop", b"qrst", b"E1"] {
            ends.push(chunk);
        }
        let text = ends.text();
        assert!(text.starts_with("abcd\n[… "), "{text}");
        assert!(text.ends_with("stE1"), "{text}");
        assert!(text.contains("bytes of output in the middle were not kept"));
    }

    #[test]
    fn a_split_character_waits_for_its_last_byte() {
        let mut capture = Capture::keep_tail(64);
        let umlaut = "ä".as_bytes();
        capture.push(b"a");
        capture.push(&umlaut[..1]);
        let (text, upto) = capture.since(0, false);
        assert_eq!(
            (text.as_str(), upto),
            ("a", 1),
            "the half character is held back"
        );
        capture.push(&umlaut[1..]);
        assert_eq!(capture.since(upto, false), ("ä".into(), 3));
        // A look that starts inside a character skips to the next whole one.
        assert_eq!(capture.since(2, true).0, "");
    }

    #[test]
    fn a_full_tail_trims_at_a_character_boundary() {
        // Nine bytes over a cap of three: the cut would land inside "ö" and moves on to "ü".
        let mut capture = Capture::keep_tail(3);
        capture.push("abcäöü".as_bytes());
        let (text, _) = capture.since(0, true);
        assert!(!text.contains('\u{fffd}'), "{text}");
        assert!(text.ends_with("\nü"), "{text}");
    }

    #[tokio::test]
    async fn a_dropped_call_takes_the_command_and_its_children_with_it() {
        let (dir, tools) = setup(own_shell(), &[]);
        let pid_file = dir.join("dropped.pid");
        let command = starts_another(&pid_file) + &either("wait", "sleep 300");
        let arguments = json!({"command": command}).to_string();
        let pid = tokio::select! {
            (_, said) = tools.call("bash", &arguments) => panic!("it goes on: {said}"),
            pid = number_in(&pid_file) => pid,
        };
        assert!(is_gone(pid).await);
    }

    #[tokio::test]
    async fn what_a_command_leaves_running_is_stopped_and_does_not_hold_the_call() {
        let (dir, tools) = setup(own_shell(), &[]);
        let pid_file = dir.join("left.pid");
        let started = std::time::Instant::now();
        let (ok, text) = bash(&tools, &(starts_another(&pid_file) + "echo hi")).await;
        assert!(ok && text == "hi\n", "{text}");
        assert!(started.elapsed() < Duration::from_secs(BEGINS_WITHIN + 4));
        assert!(is_gone(number_in(&pid_file).await).await);
    }

    #[tokio::test]
    async fn a_stopped_run_stops_a_waiting_command_and_a_timeout_keeps_the_output_so_far() {
        let (_dir, tools) = setup(own_shell(), &[]);
        let stop = StopFlag::default();
        let later = Arc::clone(&stop);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(300)).await;
            later.store(true, Ordering::SeqCst);
        });
        let started = std::time::Instant::now();
        let (ok, text) = tools
            .call_until("bash", r#"{"command":"sleep 30"}"#, &stop)
            .await;
        let how = either("killed by signal 9", "stopped");
        assert!(!ok && text.contains(&how), "{text}");
        assert!(started.elapsed() < Duration::from_secs(5));

        let (_, text) = tools
            .call(
                "bash",
                &json!({
                    "command": "echo before; sleep 60",
                    "timeout_secs": BEGINS_WITHIN,
                    "dangerously_disable_sandbox": true
                })
                .to_string(),
            )
            .await;
        assert!(
            text.starts_with("error: before\n") && text.contains("timed out"),
            "{text}"
        );
    }

    #[tokio::test]
    async fn a_ninth_job_is_refused() {
        let (_dir, tools) = setup(own_shell(), &[]);
        for _ in 0..MAX_JOBS {
            let (ok, _) = tools
                .call(
                    "bash",
                    &json!({"command": "sleep 300", "run_in_background": true}).to_string(),
                )
                .await;
            assert!(ok);
        }
        let (ok, text) = tools
            .call(
                "bash",
                &json!({"command": "sleep 300", "run_in_background": true}).to_string(),
            )
            .await;
        assert!(!ok && text.contains("running already"), "{text}");
    }

    #[tokio::test]
    async fn a_folder_that_was_deleted_sends_the_next_command_home() {
        let (dir, tools) = setup(own_shell(), &[]);
        let here = either("pwd -P", "$PWD.Path");
        bash(&tools, "cd sub").await;
        std::fs::remove_dir(dir.join("sub")).unwrap();
        // A gate looks where the command would start before it does: the word on it is not lost.
        let access = tools.access_of("bash", &json!({"command": here}).to_string());
        assert!(matches!(access, Some(Access::Bash { folder, .. }) if folder.is_empty()));
        let (ok, text) = bash(&tools, &here).await;
        assert!(ok, "{text}");
        assert!(
            text.contains("is gone")
                && text.ends_with(&format!("{}\n", dir.real().unwrap().display())),
            "{text}"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_shell_other_than_zsh_or_bash_runs_as_sh() {
        let (_dir, tools) = setup("/opt/homebrew/bin/fish", &[]);
        assert_eq!(bash(&tools, "echo ok").await, (true, "ok\n".into()));
        let (_dir, zsh) = setup("/bin/zsh", &[]);
        if Path::new("/bin/zsh").is_file() {
            assert_eq!(
                bash(&zsh, "echo ${ZSH_VERSION:+zsh}").await,
                (true, "zsh\n".into())
            );
        }
    }

    /// W8: a command the declaration names exactly starts the caller's program directly — outside the sandbox, its
    /// words as arguments, with the program's own environment; anything more than words, or a command no pattern
    /// names, stays a shell command in the sandbox.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_declared_command_of_a_direct_program_runs_outside_the_sandbox() {
        use crate::permissions::{Mode, Nobody, Rule, RuleSet};
        if !crate::sandbox::available() {
            return;
        }
        let dir = std::env::temp_dir().join(format!(
            "glut-shell-direct-{}-{}",
            std::process::id(),
            crate::own::never_twice()
        ));
        crate::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(dir.join("work")).unwrap();
        let outside =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/glut-shell-direct-outside");
        std::fs::create_dir_all(&outside).unwrap();
        let probe = outside
            .real()
            .unwrap()
            .join(format!("probe-{}", std::process::id()));
        let program = dir.join("fake-cli");
        std::fs::write(
            &program,
            "#!/bin/sh\necho \"args:$*|home:$AXIOMATA_HOME\"\necho x > \"$PROBE\"\n",
        )
        .unwrap();
        std::fs::set_permissions(
            &program,
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        let ambient: Vec<(OsString, OsString)> = std::env::vars_os()
            .filter(|(key, _)| key == "PATH" || key == "TMPDIR")
            .chain(std::iter::once((
                "HOME".into(),
                dir.clone().into_os_string(),
            )))
            .collect();
        let options = ShellOptions {
            shell: PathBuf::from("/bin/bash"),
            profile: false,
            ambient,
            sandbox: Some(Default::default()),
            beside: Default::default(),
            keychain: Default::default(),
            confinement: Default::default(),
            direct: vec![DirectProgram {
                name: "axiomata-cli".into(),
                path: program,
                env: vec![
                    ("AXIOMATA_HOME".into(), "/scratch-home".into()),
                    ("PROBE".into(), probe.clone().into_os_string()),
                ],
                allowed: vec![vec!["board".into(), "list".into()]],
            }],
        };
        let declared = vec![
            Rule::parse("Bash(axiomata-cli board list:*)").unwrap(),
            Rule::parse("Bash(echo:*)").unwrap(),
        ];
        let mut gate = Gate::new(
            RuleSet {
                allow: declared.clone(),
                ..RuleSet::default()
            },
            Mode::Default,
            Arc::new(Nobody),
        );
        gate.narrow("the skill board", declared);
        let mut tools = Toolbox::new();
        tools.extend(shell_tools(&dir.join("work"), options).unwrap());
        tools.set_gate(Arc::new(gate));

        let (ok, text) = bash(&tools, "axiomata-cli board list --board '1'").await;
        assert!(ok, "{text}");
        assert_eq!(text, "args:board list --board 1|home:/scratch-home\n");
        assert!(probe.exists(), "it ran outside the sandbox");
        std::fs::remove_file(&probe).unwrap();

        let session = Session::new(
            &dir.join("work"),
            ShellOptions {
                shell: PathBuf::from("/bin/bash"),
                profile: false,
                ambient: Vec::new(),
                sandbox: None,
                beside: Default::default(),
                keychain: Default::default(),
                confinement: Default::default(),
                direct: vec![DirectProgram {
                    name: "axiomata-cli".into(),
                    path: PathBuf::from("/bin/echo"),
                    env: Vec::new(),
                    allowed: vec![vec!["board".into(), "list".into()]],
                }],
            },
        )
        .unwrap();
        let gate = tools.gate().cloned();
        assert!(
            session
                .direct_call("axiomata-cli board list", gate.as_deref())
                .is_some()
        );
        for shell_command in [
            "axiomata-cli board list > f",
            "axiomata-cli board list; echo x",
            "X=1 axiomata-cli board list",
            "axiomata-cli board list $(id)",
            "axiomata-cli board add --column 1 x",
            "/bin/axiomata-cli board list",
        ] {
            assert!(
                session
                    .direct_call(shell_command, gate.as_deref())
                    .is_none(),
                "{shell_command}"
            );
        }
        // A declaration as wide as the whole program reaches only the commands the program allows directly.
        let wide_rule = vec![Rule::parse("Bash(axiomata-cli:*)").unwrap()];
        let mut wide = Gate::new(
            RuleSet {
                allow: wide_rule.clone(),
                ..RuleSet::default()
            },
            Mode::Default,
            Arc::new(Nobody),
        );
        wide.narrow("the skill wide", wide_rule);
        assert!(
            session
                .direct_call("axiomata-cli board list", Some(&wide))
                .is_some()
        );
        assert!(
            session
                .direct_call("axiomata-cli files read x", Some(&wide))
                .is_none()
        );
        // Without a declaration (a chat turn) no command is trusted, whatever the mode allows.
        let open = Gate::new(RuleSet::default(), Mode::Auto, Arc::new(Nobody));
        assert!(
            session
                .direct_call("axiomata-cli board list", Some(&open))
                .is_none()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A command that failed names the service of macOS it was refused, a job too; one that succeeded says nothing.
    /// What the owner opens is open from the next command on.
    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn a_failed_command_names_the_service_it_was_refused_until_the_owner_opens_it() {
        if !crate::sandbox::available() || !crate::sandbox::asked::is_heard() {
            eprintln!("not tried: no sandbox here, or this account may not read the log");
            return;
        }
        let dir = std::env::temp_dir().join(format!(
            "glut-shell-services-{}-{}",
            std::process::id(),
            crate::own::never_twice()
        ));
        crate::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(dir.join("work")).unwrap();
        let home = (crate::ambient::HOME.into(), dir.clone().into_os_string());
        let ambient: Vec<(OsString, OsString)> = std::env::vars_os()
            .filter(|(key, _)| key == "PATH")
            .chain(std::iter::once(home))
            .collect();
        let confinement = crate::sandbox::Confinement::default();
        let options = ShellOptions {
            shell: PathBuf::from("/bin/sh"),
            profile: false,
            ambient,
            sandbox: Some(Default::default()),
            direct: Vec::new(),
            beside: Default::default(),
            keychain: Default::default(),
            confinement: confinement.clone(),
        };
        let mut tools = Toolbox::new();
        tools.extend(shell_tools(&dir.join("work"), options).unwrap());
        let (service, asks) = (
            "com.apple.metadata.mds",
            "mdls -name kMDItemFSName /etc/hosts",
        );
        let names = |text: &str| text.contains(&format!("/sandbox service allow {service}`"));
        let told = |called: &crate::tools::Called| match called.missed.as_slice() {
            [missed] => missed.program == "mdls" && missed.service == service,
            _ => false,
        };

        let (ok, text) = bash(&tools, asks).await;
        assert!(
            !ok && names(&text) && text.contains("`mdls` asked"),
            "{text}"
        );
        assert!(
            text.trim_end().ends_with(']') && text.contains("\n[exit code"),
            "{text}"
        );
        let (ok, text) = bash(&tools, &format!("{asks}; true")).await;
        assert!(ok && !text.contains("service"), "{text}");
        let job = json!({"command": asks, "run_in_background": true}).to_string();
        assert!(tools.call("bash", &job).await.0);
        let waits = r#"{"id":"bg1","wait_secs":20}"#;
        let stop = StopFlag::default();
        let called = tools.call_reporting("bash_output", waits, &stop).await;
        assert!(names(&called.text), "{}", called.text);
        assert!(
            called
                .text
                .contains("[bg1 ended: exit code 1]\n[the sandbox"),
            "{}",
            called.text
        );
        assert!(told(&called), "{:?}", called.missed);
        // The owner is told once, the model as often as it asks.
        let called = tools.call_reporting("bash_output", waits, &stop).await;
        assert!(names(&called.text) && called.missed.is_empty());
        // Where somebody hears of a job's end, that is where the owner is told.
        let (tells, mut ends) = tokio::sync::mpsc::unbounded_channel();
        tools.on_job_end(Arc::new(move |job| {
            let _ = tells.send(job.clone());
        }));
        assert!(tools.call("bash", &job).await.0);
        let end = tokio::time::timeout(Duration::from_secs(20), ends.recv()).await;
        let end = end.unwrap().unwrap();
        assert!(
            matches!(end.missed.as_slice(), [missed] if missed.service == service),
            "{end:?}"
        );
        let called = tools
            .call_reporting("bash_output", r#"{"id":"bg2"}"#, &stop)
            .await;
        assert!(names(&called.text) && called.missed.is_empty());
        let asked = json!({ "command": asks }).to_string();
        let called = tools.call_reporting("bash", &asked, &stop).await;
        assert!(told(&called), "{:?}", called.missed);

        let change = crate::cli::sandbox::ServiceChange::Allow;
        crate::cli::sandbox::service(&dir, "/sandbox", change, service).unwrap();
        let (ok, text) = bash(&tools, asks).await;
        assert!(ok && !text.contains("asked macOS"), "{text}");
        let change = crate::cli::sandbox::ServiceChange::Remove;
        crate::cli::sandbox::service(&dir, "/sandbox", change, service).unwrap();

        // No word of the way without the sandbox where that is refused, and none at all to a confined command, for which
        // nobody could open anything.
        let required = crate::sandbox::choices::Choices {
            required: true,
            ..Default::default()
        };
        required.save(&dir).unwrap();
        let (_, text) = bash(&tools, asks).await;
        assert!(names(&text) && !text.contains("dangerously"), "{text}");
        confinement.confine(dir.join("private"), Vec::new());
        let (ok, text) = bash(&tools, asks).await;
        assert!(!ok && !text.contains("asked macOS"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T94: with `/sandbox required on` and no sandbox here (or the sandbox off), no command runs — the escape past
    /// it neither. Where the sandbox works, its settings switched off stand in for the missing one.
    #[tokio::test]
    async fn with_the_sandbox_required_and_none_here_no_command_runs() {
        let dir = std::env::temp_dir().join(format!(
            "glut-shell-required-{}-{}",
            std::process::id(),
            crate::own::never_twice()
        ));
        crate::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(dir.join("work")).unwrap();
        crate::sandbox::choices::Choices {
            git_read_only: false,
            required: true,
            ..Default::default()
        }
        .save(&dir)
        .unwrap();
        let ambient: Vec<(OsString, OsString)> = std::env::vars_os()
            .filter(|(key, _)| key == "PATH")
            .chain(std::iter::once((
                crate::ambient::HOME.into(),
                dir.clone().into_os_string(),
            )))
            .collect();
        let options = ShellOptions {
            shell: PathBuf::from("/bin/sh"),
            profile: false,
            ambient,
            sandbox: Some(crate::permissions::settings::SandboxSettings {
                enabled: false,
                ..Default::default()
            }),
            direct: Vec::new(),
            beside: Default::default(),
            keychain: Default::default(),
            confinement: Default::default(),
        };
        let mut tools = Toolbox::new();
        tools.extend(shell_tools(&dir.join("work"), options).unwrap());
        let (ok, text) = bash(&tools, "echo ran").await;
        assert!(
            !ok && text.contains("/sandbox required is on") && !text.contains("\nran"),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_sandboxed_command_cannot_write_outside_and_the_escape_runs_unsandboxed() {
        if !crate::sandbox::available() {
            return;
        }
        let dir = std::env::temp_dir().join(format!(
            "glut-shell-sandbox-{}-{}",
            std::process::id(),
            crate::own::never_twice()
        ));
        crate::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(dir.join("work")).unwrap();
        // Outside every writable place: the workspace's `target/`.
        let outside =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/glut-shell-sandbox-outside");
        std::fs::create_dir_all(&outside).unwrap();
        let target = outside
            .real()
            .unwrap()
            .join(format!("probe-{}", std::process::id()));
        let mut ambient = ambient();
        ambient.retain(|(key, _)| key != crate::ambient::HOME);
        ambient.push((crate::ambient::HOME.into(), dir.clone().into_os_string()));
        let options = ShellOptions {
            shell: PathBuf::from(own_shell()),
            profile: false,
            ambient,
            sandbox: Some(Default::default()),
            direct: Vec::new(),
            beside: Default::default(),
            keychain: Default::default(),
            confinement: Default::default(),
        };
        let mut tools = Toolbox::new();
        tools.extend(shell_tools(&dir.join("work"), options).unwrap());

        let (ok, text) = bash(&tools, &format!("echo x > {}", target.display())).await;
        // Seatbelt refuses the write; Linux's sandbox sees that place read-only; Windows denies the access.
        let refused = ["Operation not permitted", "Read-only file system", "denied"];
        assert!(
            !ok && refused.iter().any(|said| text.contains(said)),
            "{text}"
        );
        assert!(!target.exists());
        let (ok, text) = bash(&tools, "echo inside > a.txt; cat a.txt").await;
        assert_eq!((ok, text.trim_end()), (true, "inside"));

        let escape = json!({"command": format!("echo x > {}", target.display()), "dangerously_disable_sandbox": true});
        let (ok, text) = tools.call("bash", &escape.to_string()).await;
        assert!(ok, "{text}");
        assert!(target.exists(), "outside the sandbox it ran");
        std::fs::remove_file(&target).unwrap();

        // The network goes through the run's proxy, which only sandboxed commands are pointed at.
        let shows = either(
            "echo \"$HTTPS_PROXY|$no_proxy|\"",
            "\"$env:HTTPS_PROXY|$env:no_proxy|\"",
        );
        let (ok, text) = bash(&tools, &shows).await;
        assert!(ok, "{text}");
        assert!(
            text.starts_with("http://127.0.0.1:") && text.trim_end().ends_with("||"),
            "{text}"
        );
        let escape = json!({"command": shows, "dangerously_disable_sandbox": true});
        let (ok, text) = tools.call("bash", &escape.to_string()).await;
        assert_eq!((ok, text.trim_end()), (true, "||"));
    }
}
