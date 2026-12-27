//! `glut schedule …` (T60b) and what the terminal and the window do with plans: made, changed, listed, held and
//! removed, and a plan's run — the one launchd starts at its times (`--scheduled`, by `glut` or by `glut-gui`: the
//! program that made the plan) or the owner's own. A run is a session of the owner's like any (`/resume`, `/search`),
//! built with nobody there: every ask refused, the plan's mode and rules alone beside the owner's `~/.glut/`, its
//! budget and time limit always, and the end said by a macOS notification.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use glut::paths::Real as _;
use glut::permissions::{Answer, AnswerFuture, AskRequest, GateOptions};
use glut::{Event, Mode};
use tokio::sync::mpsc;

use crate::host::{EngineChoice, Host, Launch, Servers};
use crate::schedule::{self, Agents, Allows, Outcome, Plan, Record, Refusal, Schedules, When};
use crate::session::{self, Report};

/// How long past its time limit a run gets to end on its own (the model's last reply, its tools called off) before
/// the process gives up on it.
const GRACE: Duration = Duration::from_secs(120);
/// How long a run called off gets to end and be kept: launchd kills a job 20 s after its SIGTERM.
const STOP_WAIT: Duration = Duration::from_secs(15);
/// How many refused asks a run's record names.
const MOST_REFUSED: usize = 20;
/// The longest question kept whole, in bytes: of a longer one nothing is offered to let. And how much of one the
/// record's short line and a notification have, in cells.
const MOST_ASKED: usize = 8_000;
const REFUSED_CELLS: usize = 130;
/// What a rule for a file reads as more than itself.
const GLOB_SIGNS: [char; 7] = ['*', '?', '[', ']', '{', '}', '\\'];
/// How many characters of a run's answer its record keeps: the first line, as a tile shows it.
const SAID_CHARS: usize = 200;

/// `glut schedule`'s commands.
#[derive(clap::Subcommand)]
pub enum Command {
    /// Make a plan, or change the one of that name and keep what is not given again.
    Add(Box<AddArgs>),
    /// Every plan: when it runs next and how it ran last.
    List,
    /// A plan's run now, as it runs at its times.
    Run {
        /// The plan's name.
        name: String,
        /// Started by launchd: the end is told by a notification.
        #[arg(long)]
        scheduled: bool,
        /// Started by the owner's key, not at its time: a paused plan runs too, and its times stay as they were.
        #[arg(long, requires = "scheduled")]
        by_hand: bool,
    },
    /// Stop the run of a plan that goes on now; what it did until then is kept.
    Stop {
        /// The plan's name.
        name: String,
    },
    /// What Windows' Task Scheduler starts at a plan's times.
    #[command(hide = true)]
    Begin {
        #[arg(long)]
        glut_home: Option<PathBuf>,
        name: String,
    },
    /// Hold a plan: it does not run until resume.
    Pause {
        /// The plan's name.
        name: String,
    },
    /// A held plan runs at its times again.
    Resume {
        /// The plan's name.
        name: String,
    },
    /// A plan and its record of runs gone; its sessions stay.
    Remove {
        /// The plan's name.
        name: String,
    },
}

/// `glut schedule add`'s flags: each one left out keeps what the plan of that name had.
#[derive(clap::Args)]
pub struct AddArgs {
    /// The plan's name: small letters, digits and -, such as morning-tests.
    name: String,
    /// The time it runs at, such as 07:00.
    #[arg(long, conflicts_with = "every")]
    at: Option<String>,
    /// The days it runs on with --at: mo-fr, sa,su; every day without.
    #[arg(long)]
    days: Option<String>,
    /// How often it runs: 30m, 2h, 1d.
    #[arg(long)]
    every: Option<String>,
    /// The folder it works in; where the plan is made otherwise.
    #[arg(long)]
    cwd: Option<PathBuf>,
    /// A provider of ~/.glut/providers.json; the default one otherwise, fixed from now on.
    #[arg(long)]
    provider: Option<String>,
    /// The model; the provider's default otherwise, fixed from now on.
    #[arg(long)]
    model: Option<String>,
    /// What it may do without a rule: ask (the default), build, plan, dont_ask or auto. Nobody is there to answer:
    /// every ask is refused.
    #[arg(long)]
    mode: Option<String>,
    /// A rule it may do, in Claude Code's format (`Bash(cargo test:*)`); repeatable.
    #[arg(long)]
    allow: Vec<String>,
    /// A rule it is refused; repeatable.
    #[arg(long)]
    deny: Vec<String>,
    /// A folder it works in beside its own; repeatable.
    #[arg(long)]
    folder: Vec<String>,
    /// The most a run may cost in USD; 1 otherwise.
    #[arg(long)]
    max_usd: Option<f64>,
    /// The most minutes a run may take; 30 otherwise.
    #[arg(long)]
    max_minutes: Option<u32>,
    /// The most tokens a run may use where its model has no known price (500k, 1M); 1M otherwise.
    #[arg(long, value_parser = tokens_arg)]
    max_tokens: Option<u64>,
    /// The rules and folders given take the place of the plan's, instead of joining them.
    #[arg(long)]
    replace: bool,
    /// The task: a message, or /skill <name> [what for].
    #[arg(trailing_var_arg = true)]
    task: Vec<String>,
}

/// Runs `glut schedule`'s `command`.
pub async fn headless(command: Command) -> ExitCode {
    let home = match glut::permissions::settings::home_dir() {
        Ok(home) => home,
        Err(err) => return failed(&err.to_string()),
    };
    let done = match command {
        Command::Add(args) => match std::env::current_dir() {
            Ok(here) => add(&home, *args, &here, schedule::system()),
            Err(err) => Err(err.to_string()),
        },
        Command::List => list(&home),
        Command::Run {
            name,
            scheduled,
            by_hand,
        } => return run(&home, &name, scheduled, by_hand).await,
        Command::Begin { name, glut_home } => {
            return begin(&home, &name, glut_home.as_deref())
                .unwrap_or_else(|reason| failed(&reason));
        }
        Command::Stop { name } => stop(&home, &name),
        Command::Pause { name } => hold(&home, &name, true, schedule::system()),
        Command::Resume { name } => hold(&home, &name, false, schedule::system()),
        Command::Remove { name } => remove(&home, &name, schedule::system()),
    };
    match done {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(reason) => failed(&reason),
    }
}

/// `reason` on stderr, and the exit code of a failure.
fn failed(reason: &str) -> ExitCode {
    eprintln!("glut: {reason}");
    ExitCode::from(1)
}

/// The program a plan's LaunchAgent starts: this one, by its full path.
fn program() -> Result<PathBuf, String> {
    std::env::current_exe()
        .and_then(|path| path.real())
        .map_err(|err| err.to_string())
}

/// Where a plan's commands may write: its folder, the folders beside it and the sandbox's writable places — what lies
/// there may be the model's by the next run, which launchd starts outside the sandbox.
fn writable_places(
    plan: &Plan,
    home: &Path,
    allow_write: &[PathBuf],
    deny_read: &[PathBuf],
) -> Vec<PathBuf> {
    // A plan's command writes the caches of the user's home, also where Glut's own is moved.
    let users = glut::permissions::settings::user_home_beside(home);
    let mut places = glut::sandbox::Policy::new(&plan.folder, &users, allow_write, &[]).writable;
    places.extend(plan_places(plan, home, deny_read));
    places
}

/// The places a plan itself opens to its commands: its folder and the folders beside it.
fn plan_places(plan: &Plan, home: &Path, deny_read: &[PathBuf]) -> Vec<PathBuf> {
    std::iter::once(plan.folder.clone())
        .chain(
            plan.folders
                .iter()
                .filter_map(|kept| {
                    glut::folders::check_kept(kept, &plan.folder, home, deny_read).ok()
                })
                .map(|folder| folder.real().to_path_buf()),
        )
        .collect()
}

/// Whether `path` lies in one of `places`, by its real path — a folder not made yet by its nearest one that is
/// (`/var/…` is `/private/var/…`), as a run could make it.
fn reached(path: &Path, places: &[PathBuf]) -> bool {
    let real = path
        .ancestors()
        .find_map(|above| {
            let rest = path.strip_prefix(above).ok()?;
            above.real().ok().map(|real| real.join(rest))
        })
        .unwrap_or_else(|| path.to_path_buf());
    places.iter().any(|place| real.starts_with(place))
}

/// The program a plan's agent starts must lie outside where its commands write: else a run could leave the next one
/// a program of its own, started by launchd outside the sandbox.
fn program_outside(program: &Path, places: &[PathBuf]) -> Result<(), String> {
    if reached(program, places) {
        return Err(tr!(schedule_program_writable, program = program.display()));
    }
    Ok(())
}

/// `path`'s folders a plan's run may find programs in: the absolute ones outside where its commands write.
fn path_outside(path: &str, places: &[PathBuf]) -> String {
    let kept: Vec<PathBuf> = std::env::split_paths(path)
        .filter(|dir| dir.is_absolute() && !reached(dir, places))
        .collect();
    std::env::join_paths(kept)
        .map(|joined| joined.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// `glut schedule add`: the plan made or changed, installed, and what it may do said.
fn add(home: &Path, args: AddArgs, here: &Path, agents: &dyn Agents) -> Result<String, String> {
    schedule::check_name(&args.name)?;
    let kept = Schedules::load(home)?.get(&args.name).cloned();
    let plan = plan_of(home, args, here, kept.as_ref())?;
    let kept = keep(home, plan, Making::Either, agents)?;
    let mut said = shown(home, &kept.plan, kept.changed, agents);
    if let Some(note) = kept.note {
        said.push('\n');
        said.push_str(&note);
    }
    Ok(said)
}

/// Whether a plan to keep is a new one.
#[derive(Debug, Clone, PartialEq)]
pub enum Making {
    /// A new one: refused where one of its name is there.
    New,
    /// In the place of the one of its name, refused where that is gone. It holds the plan as it was when the change
    /// began: what was changed elsewhere since then stays ([`Plan::over`]).
    Change(Box<Plan>),
    /// Either, as `glut schedule add` has it.
    Either,
}

/// A plan as [`keep`] kept it.
#[derive(Debug, Clone)]
pub struct Kept {
    pub plan: Plan,
    /// One of its name was there before.
    pub changed: bool,
    /// That the plan was changed elsewhere meanwhile; else when plans run here at all, where that needs saying (Linux:
    /// only while logged in, unless the owner lets them linger).
    pub note: Option<String>,
}

/// `plan` checked, given to the system to start at its times and kept: what the terminal's words, a form of the
/// window's and a change of either end in. Whether it is paused, and since when it counts, are not the caller's to say.
/// It asks launchd or systemd: nothing for a thread that draws.
///
/// # Errors
///
/// What is wrong with the plan, or why the system did not take it — the one of its name is as it was then.
pub fn keep(
    home: &Path,
    mut plan: Plan,
    making: Making,
    agents: &dyn Agents,
) -> Result<Kept, String> {
    plan.check()?;
    if !plan.folder.is_dir() {
        return Err(tr!(schedule_folder_gone, folder = plan.folder.display()));
    }
    let (mut schedules, _changing) = Schedules::to_change(home)?;
    let kept = schedules.get(&plan.name).cloned();
    let had = |folder: &str| {
        let kept = kept.as_ref();
        kept.is_some_and(|kept| kept.folders.iter().any(|one| one == folder))
    };
    // What a change leaves as it was is still that folder: whoever changes the budget opens no other one by it.
    if kept.as_ref().is_some_and(|kept| kept.folder == plan.folder) {
        glut::folders::still(&plan.folder).map_err(|reason| crate::reasons::told(&reason))?;
    }
    plan.folder = glut::folders::check_working(&plan.folder, home, &[])
        .map_err(|reason| crate::reasons::told(&reason))?;
    // Checked again at every run, against the sandbox's own list: here so a plan never made is said at once.
    for typed in &mut plan.folders {
        let check = if had(typed) {
            glut::folders::check_kept
        } else {
            glut::folders::check
        };
        let checked = check(typed, &plan.folder, home, &[])
            .map_err(|reason| format!("{typed}: {}", crate::reasons::told(&reason)))?;
        // Where it leads as the owner names it: a link that leads elsewhere by a run is not followed.
        *typed = checked.shown().to_owned();
    }
    // One given again, written another way, would stand beside itself, which no run starts with.
    let mut met = std::collections::HashSet::new();
    plan.folders.retain(|folder| met.insert(folder.clone()));
    let mut beside = false;
    match (making, &kept) {
        (Making::New, Some(_)) => return Err(tr!(schedule_name_taken, name = plan.name)),
        (Making::Change(_), None) => return Err(unknown(&plan.name)),
        (Making::Change(began), Some(kept)) => (plan, beside) = plan.over(&began, kept),
        _ => {}
    }
    plan.check()?;
    plan.paused = kept.as_ref().is_some_and(|plan| plan.paused);
    let places = writable_places(&plan, home, &[], &[]);
    let program = program()?;
    program_outside(&program, &places)?;
    // Nor may the files launchd or systemd starts it by lie in a folder the plan opens to its commands: a run could
    // change the next run's program line. (The places every command writes are the agents' own check, `unready`.)
    let opened = plan_places(&plan, home, &[]);
    for (file, _) in agents.files(home, &plan, &program) {
        if reached(file.parent().unwrap_or(&file), &opened) {
            return Err(tr!(schedule_unit_writable, file = file.display()));
        }
    }
    plan.path = path_outside(&std::env::var("PATH").unwrap_or_default(), &places);
    // launchd and systemd open the log there before the run makes the folder.
    glut::providers::make_private_dir(&schedule::dir(home)).map_err(|err| err.to_string())?;
    match &kept {
        // Nothing the system knows of it changed: started again, an interval would count from now.
        Some(kept) if standing(home, kept, &plan, &program, agents) => plan.changed = kept.changed,
        _ => {
            plan.changed = Utc::now();
            if let Err(reason) = schedule::install(home, &plan, &program, agents) {
                // The agent of the plan as it was goes back; a new plan leaves none behind.
                match &kept {
                    Some(kept) => {
                        let _ = schedule::install(home, kept, &program, agents);
                    }
                    None => schedule::uninstall(home, &plan, agents),
                }
                return Err(reason);
            }
        }
    }
    schedules.put(plan.clone());
    schedules.save(home)?;
    Ok(Kept {
        plan,
        changed: kept.is_some(),
        note: beside
            .then(|| tr!(schedule_changed_beside).to_owned())
            .or_else(|| agents.note()),
    })
}

/// That there is no plan `name`.
pub fn unknown(name: &str) -> String {
    tr!(schedule_unknown, name = crate::text::clean(name))
}

/// Whether the system starts `plan` already just as it is to be: `kept`'s files say the same, and lie there.
fn standing(home: &Path, kept: &Plan, plan: &Plan, program: &Path, agents: &dyn Agents) -> bool {
    // A task of Windows' names the first time it is due, which counts from there.
    let plan = Plan {
        changed: kept.changed,
        ..plan.clone()
    };
    kept.when == plan.when
        && agents
            .files(home, &plan, program)
            .iter()
            .all(|(file, text)| std::fs::read_to_string(file).is_ok_and(|written| written == *text))
}

/// `rules` from now on allowed to the plan `name`: what a run of it was refused, let by the owner.
///
/// # Errors
///
/// A rule that is none, or a plan that is gone.
pub fn allow(home: &Path, name: &str, rules: &[String]) -> Result<Plan, String> {
    let (mut schedules, _changing) = Schedules::to_change(home)?;
    let mut plan = schedules.get(name).cloned().ok_or_else(|| unknown(name))?;
    for rule in rules {
        if !plan.allow.contains(rule) {
            plan.allow.push(rule.clone());
        }
    }
    plan.check()?;
    schedules.put(plan.clone());
    schedules.save(home)?;
    Ok(plan)
}

/// `/schedule add …` (T60b): `glut schedule add`'s words, read as the command line reads them, in the session's
/// folder `here`.
///
/// # Errors
///
/// What is wrong with the words or the plan, for the owner to read.
pub fn add_line(
    home: &Path,
    line: &str,
    here: &Path,
    agents: &dyn Agents,
) -> Result<String, String> {
    /// `glut schedule add`'s flags without the program's name.
    #[derive(clap::Parser)]
    #[command(no_binary_name = true, disable_help_flag = true)]
    struct Words {
        #[command(flatten)]
        args: AddArgs,
    }
    use clap::Parser as _;
    let words = Words::try_parse_from(split(line)?).map_err(|err| {
        use clap::error::{ContextKind, ContextValue, ErrorKind};
        if let (ErrorKind::UnknownArgument, Some(ContextValue::String(flag))) =
            (err.kind(), err.get(ContextKind::InvalidArg))
        {
            let flags: Vec<String> = <Words as clap::CommandFactory>::command()
                .get_arguments()
                .filter_map(|arg| arg.get_long().map(|long| format!("--{long}")))
                .collect();
            let flag = crate::text::clean(flag);
            return tr!(schedule_flag_unknown, flag = flag, flags = flags.join(" "));
        }
        let said = err.to_string();
        said.lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or_default()
            .trim_start_matches("error: ")
            .to_owned()
    })?;
    add(home, words.args, here, agents)
}

/// A line cut into words at spaces, a word in "…" or '…' kept whole as the shell keeps it.
fn split(line: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut begun = false;
    for c in line.chars() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (Some(_), c) => word.push(c),
            (None, '"' | '\'') if !begun => {
                quote = Some(c);
                begun = true;
            }
            (None, c) if c.is_whitespace() => {
                if begun {
                    words.push(std::mem::take(&mut word));
                    begun = false;
                }
            }
            (None, c) => {
                word.push(c);
                begun = true;
            }
        }
    }
    if quote.is_some() {
        return Err(tr!(schedule_quote_open).to_owned());
    }
    if begun {
        words.push(word);
    }
    Ok(words)
}

/// `r` on the Runs tab (T60b): the plan's run started beside Glut, as launchd starts it — its end a notification and a
/// tile, Glut free meanwhile and the run going on when Glut ends.
///
/// # Errors
///
/// Why it did not start.
pub fn run_beside(name: &str) -> Result<(), String> {
    let home = glut::permissions::settings::home_dir().map_err(|err| err.to_string())?;
    let plan = Schedules::load(&home)?
        .get(name)
        .cloned()
        .ok_or_else(|| unknown(name))?;
    let mut child = run_of(&plan)?
        .args(["--by-hand", name])
        .spawn()
        .map_err(|err| err.to_string())?;
    // Waited for beside the screen, so its end leaves no zombie behind while Glut is open.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// `glut schedule run --scheduled` for `plan`, whose name is still to be said, with the plan's own `PATH`, as at its
/// times: this program's may reach a folder its commands write, and the run would not begin.
fn run_of(plan: &Plan) -> Result<std::process::Command, String> {
    let mut command = std::process::Command::new(program()?);
    if !plan.path.is_empty() {
        command.env("PATH", &plan.path);
    }
    // The terminal's ⌃C and its closing are Glut's, never the run's.
    glut::group::apart(&mut command);
    command
        .args(["schedule", "run", "--scheduled"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    Ok(command)
}

/// `glut schedule begin` ([`schedule::tasks`]): the plan's run started as launchd starts one, waited for. `glut_home`:
/// the home it was made in, where that is no usual one — the Task Scheduler hands on no variable.
fn begin(home: &Path, name: &str, glut_home: Option<&Path>) -> Result<ExitCode, String> {
    let home = glut_home.unwrap_or(home);
    let plan = Schedules::load(home)?;
    let plan = plan.get(name).ok_or_else(|| unknown(name))?;
    schedule::check_name(name)?;
    let log = schedule::dir(home).join(format!("{name}.log"));
    let log = glut::own::open(&log, glut::own::options().append(true).create(true));
    let log = log.map_err(|err| err.to_string())?;
    let mut run = run_of(plan)?;
    if let Some(glut_home) = glut_home {
        run.env("GLUT_HOME", glut_home);
    }
    let ended = run
        .arg(name)
        .stdout(log.try_clone().map_err(|err| err.to_string())?)
        .stderr(log)
        .status()
        .map_err(|err| err.to_string())?;
    let code = ended.code().and_then(|code| u8::try_from(code).ok());
    Ok(ExitCode::from(code.unwrap_or(1)))
}

/// The plan `args` make of `kept` (none for a new one), a new one in the folder `here` unless `--cwd` names one.
fn plan_of(home: &Path, args: AddArgs, here: &Path, kept: Option<&Plan>) -> Result<Plan, String> {
    let when = match (&args.at, &args.every, kept.map(|plan| &plan.when)) {
        (Some(at), _, kept) => {
            let (hour, minute) = schedule::parse_at(at)?;
            let days = match (&args.days, kept) {
                (Some(days), _) => schedule::parse_days(days)?,
                (None, Some(When::At { days, .. })) => days.clone(),
                (None, _) => Vec::new(),
            };
            When::At { hour, minute, days }
        }
        (None, Some(_), _) if args.days.is_some() => {
            return Err(tr!(schedule_days_without_at).to_owned());
        }
        (None, Some(every), _) => When::Every {
            minutes: schedule::parse_every(every)?,
        },
        (None, None, Some(When::At { hour, minute, days })) => When::At {
            hour: *hour,
            minute: *minute,
            days: match &args.days {
                Some(days) => schedule::parse_days(days)?,
                None => days.clone(),
            },
        },
        (None, None, Some(When::Every { .. })) if args.days.is_some() => {
            return Err(tr!(schedule_days_without_at).to_owned());
        }
        (None, None, Some(kept)) => kept.clone(),
        (None, None, None) => return Err(tr!(schedule_when_missing).to_owned()),
    };
    let folder = match (&args.cwd, kept) {
        (Some(cwd), _) => here.join(cwd),
        (None, Some(plan)) => plan.folder.clone(),
        (None, None) => here.to_path_buf(),
    };
    let (provider, model) = engine_of(home, &args, kept)?;
    let task = if args.task.is_empty() {
        kept.map(|plan| plan.task.clone())
            .ok_or_else(|| tr!(schedule_task_missing).to_owned())?
    } else {
        args.task.join(" ")
    };
    let mode = match (&args.mode, kept) {
        (Some(mode), _) => schedule::parse_mode(mode)?,
        (None, Some(plan)) => plan.mode,
        (None, None) => Mode::Default,
    };
    // Given again, a list joins the plan's (the hint after a refused ask names one rule), unless --replace.
    let replace = args.replace;
    let given_or_kept = |given: Vec<String>, kept: Option<&Vec<String>>| {
        let mut list = if replace {
            Vec::new()
        } else {
            kept.cloned().unwrap_or_default()
        };
        for item in given {
            if !list.contains(&item) {
                list.push(item);
            }
        }
        list
    };
    let max_usd = args
        .max_usd
        .or(kept.map(|plan| plan.max_usd))
        .unwrap_or(schedule::DEFAULT_MAX_USD);
    let max_minutes = args
        .max_minutes
        .or(kept.map(|plan| plan.max_minutes))
        .unwrap_or(schedule::DEFAULT_MAX_MINUTES);
    let max_tokens = args.max_tokens.or(kept.and_then(|plan| plan.max_tokens));
    Ok(Plan {
        name: args.name,
        task,
        when,
        provider,
        model,
        mode,
        allow: given_or_kept(args.allow, kept.map(|plan| &plan.allow)),
        deny: given_or_kept(args.deny, kept.map(|plan| &plan.deny)),
        folders: given_or_kept(args.folder, kept.map(|plan| &plan.folders)),
        max_usd,
        max_minutes,
        max_tokens,
        paused: false,
        path: String::new(),
        changed: Utc::now(),
        folder,
    })
}

/// `--max-tokens` as written: `500000`, `500k`, `1M`.
fn tokens_arg(word: &str) -> Result<u64, String> {
    crate::looping::count(word).ok_or_else(|| tr!(schedule_tokens_bad).to_owned())
}

/// The subscription a plan's provider is, if it is one (PV4): its runs count tokens.
pub fn subscription(
    home: &Path,
    provider: &str,
) -> Option<&'static glut::providers::catalog::Known> {
    let list = glut::providers::Providers::load(home).ok()?;
    let entry = list.providers.get(provider)?;
    glut::providers::catalog::known(&entry.kind)
        .filter(|known| known.plan != glut::providers::catalog::Plan::None)
}

/// The provider and model a plan runs on: the ones given, else the plan's, else the default provider and its model
/// — named now, so a later change of the default never moves a plan.
fn engine_of(home: &Path, args: &AddArgs, kept: Option<&Plan>) -> Result<(String, String), String> {
    if args.provider.is_none()
        && let Some(plan) = kept
    {
        return Ok((
            plan.provider.clone(),
            args.model.clone().unwrap_or_else(|| plan.model.clone()),
        ));
    }
    let list = glut::providers::Providers::load(home).map_err(|err| err.to_string())?;
    let (id, entry) = list.pick(args.provider.as_deref())?;
    let model = args
        .model
        .clone()
        .or_else(|| entry.model.clone())
        .ok_or_else(|| tr!(schedule_no_model, id = id))?;
    Ok((id.to_owned(), model))
}

/// What a plan does and may do, as `add` says it.
fn shown(home: &Path, plan: &Plan, changed: bool, agents: &dyn Agents) -> String {
    let folder = crate::projects::shown_path(&plan.folder, home);
    let mut lines = vec![
        if changed {
            tr!(schedule_changed, name = plan.name)
        } else {
            tr!(schedule_made, name = plan.name)
        },
        tr!(
            schedule_shown_when,
            when = plan.when_shown(),
            folder = folder
        ),
        tr!(schedule_shown_task, task = crate::text::clean(&plan.task)),
        tr!(
            schedule_shown_model,
            provider = plan.provider,
            model = plan.model
        ),
        tr!(
            schedule_shown_mode,
            mode = crate::session::mode_label(plan.mode),
            means = means(plan.mode)
        ),
    ];
    if !plan.allow.is_empty() {
        lines.push(tr!(schedule_shown_allow, rules = plan.allow.join(", ")));
    }
    if !plan.deny.is_empty() {
        lines.push(tr!(schedule_shown_deny, rules = plan.deny.join(", ")));
    }
    if !plan.folders.is_empty() {
        lines.push(tr!(
            schedule_shown_folders,
            folders = plan.folders.join(", ")
        ));
    }
    lines.push(tr!(
        schedule_shown_limits,
        usd = glut::lang::usd(plan.max_usd, 2),
        minutes = plan.max_minutes
    ));
    if let Some(known) = subscription(home, &plan.provider) {
        lines.push(tr!(
            schedule_shown_tokens,
            name = known.name,
            n = crate::looping::tokens_shown(
                plan.max_tokens.unwrap_or(schedule::DEFAULT_MAX_TOKENS)
            )
        ));
        // Its terms allow interactive use only: the owner's decision, said where the plan is made (PV4 Q8).
        if known.plan == glut::providers::catalog::Plan::InteractiveOnly {
            lines.push(tr!(plan_interactive_only, name = known.name));
        }
    }
    lines.push(tr!(schedule_shown_owner_rules).to_owned());
    lines.push(agents.when_line());
    if plan.paused {
        lines.push(tr!(schedule_shown_paused, name = plan.name));
    }
    lines.join("\n  ")
}

/// What a mode lets a plan's run do, with nobody there to ask.
pub fn means(mode: Mode) -> &'static str {
    match mode {
        Mode::Default => tr!(schedule_means_ask),
        Mode::AcceptEdits => tr!(schedule_means_build),
        Mode::Plan => tr!(schedule_means_plan),
        Mode::DontAsk => tr!(schedule_means_dont_ask),
        Mode::Auto => tr!(schedule_means_auto),
    }
}

/// `glut schedule list`: a line for every plan.
pub fn list(home: &Path) -> Result<String, String> {
    let schedules = Schedules::load(home)?;
    if schedules.plans.is_empty() {
        return Ok(tr!(schedule_none).to_owned());
    }
    let now = Utc::now();
    let lines: Vec<String> = schedules
        .plans
        .iter()
        .map(|plan| {
            let runs = schedule::runs(home, &plan.name);
            let last = runs.last();
            let next = match plan.next(schedule::last_timed(&runs), now) {
                Some(next) => next
                    .with_timezone(&chrono::Local)
                    .format(glut::lang::date_time())
                    .to_string(),
                None => tr!(schedule_paused_mark).to_owned(),
            };
            let last = last.map_or_else(
                || tr!(schedule_never).to_owned(),
                |run| {
                    tr!(
                        schedule_last,
                        outcome = run.outcome.said(),
                        ago = crate::projects::ago(run.ended, now),
                        cost = cost_shown(run.cost)
                    )
                },
            );
            tr!(
                schedule_line,
                name = plan.name,
                when = plan.when_shown(),
                folder = crate::projects::shown_path(&plan.folder, home),
                next = next,
                last = last
            )
        })
        .collect();
    let mut text = lines.join("\n");
    if let Some(note) = schedule::system().note() {
        text.push('\n');
        text.push_str(&note);
    }
    Ok(text)
}

/// What a run cost, `—` where the prices are unknown.
pub fn cost_shown(cost: Option<f64>) -> String {
    cost.map_or_else(|| "—".to_owned(), |cost| glut::lang::usd(cost, 2))
}

/// `glut schedule pause|resume`: the plan held or running again, its agent let go or given back.
pub fn hold(home: &Path, name: &str, paused: bool, agents: &dyn Agents) -> Result<String, String> {
    let (mut schedules, _changing) = Schedules::to_change(home)?;
    let mut plan = schedules.get(name).cloned().ok_or_else(|| unknown(name))?;
    plan.paused = paused;
    if !paused {
        // An `--every` plan counts again from now, not from before it was held.
        plan.changed = Utc::now();
    }
    schedule::install(home, &plan, &program()?, agents)?;
    schedules.put(plan);
    schedules.save(home)?;
    Ok(if paused {
        tr!(schedule_paused, name = name)
    } else {
        tr!(schedule_resumed, name = name)
    })
}

/// `glut schedule stop`: the run of the plan that goes on now told to end, whoever started it.
///
/// # Errors
///
/// A plan that is not there, or a run that cannot be told.
pub fn stop(home: &Path, name: &str) -> Result<String, String> {
    if Schedules::load(home)?.get(name).is_none() {
        return Err(unknown(name));
    }
    Ok(if schedule::stop(home, name)? {
        tr!(schedule_stopping, name = name)
    } else {
        tr!(schedule_not_running, name = name)
    })
}

/// The run of a plan that `args` — what stands after the program's name — ask this program for, as launchd, systemd
/// or [`run_beside`] start it; `None` where they are anything else. For the window's program, which has no commands of
/// its own: what makes a plan is what the system starts for it.
pub fn run_asked(args: impl IntoIterator<Item = std::ffi::OsString>) -> Option<Command> {
    let args: Vec<String> = args
        .into_iter()
        .map(|arg| arg.into_string().ok())
        .collect::<Option<_>>()?;
    let rest = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["schedule", "run", "--scheduled", name] => (name.to_owned(), false),
        ["schedule", "run", "--scheduled", "--by-hand", name] => (name.to_owned(), true),
        ["schedule", "begin", name] => {
            let name = name.to_owned();
            return Some(Command::Begin {
                name,
                glut_home: None,
            });
        }
        ["schedule", "begin", "--glut-home", glut_home, name] => {
            return Some(Command::Begin {
                name: name.to_owned(),
                glut_home: Some(glut_home.into()),
            });
        }
        _ => return None,
    };
    let (name, by_hand) = rest;
    Some(Command::Run {
        name,
        scheduled: true,
        by_hand,
    })
}

/// `glut schedule remove`: the plan, its agent and its record gone, a run of it that goes on told to stop; its sessions
/// stay.
pub fn remove(home: &Path, name: &str, agents: &dyn Agents) -> Result<String, String> {
    let (mut schedules, _changing) = Schedules::to_change(home)?;
    let plan = schedules.take(name).ok_or_else(|| unknown(name))?;
    schedule::uninstall(home, &plan, agents);
    schedules.save(home)?;
    // Whose run it is stands in the lock, which goes with the record.
    let stopped = schedule::stop(home, name).unwrap_or_default();
    schedule::forget_runs(home, name);
    Ok(if stopped {
        tr!(schedule_removed_stopped, name = name)
    } else {
        tr!(schedule_removed, name = name)
    })
}

/// `glut schedule run`: the plan's run, kept in its record and told — by a notification when launchd started it,
/// on stdout when the owner did.
async fn run(home: &Path, name: &str, scheduled: bool, by_hand: bool) -> ExitCode {
    let started = Utc::now();
    let plan = match Schedules::load(home)
        .and_then(|schedules| schedules.get(name).cloned().ok_or_else(|| unknown(name)))
    {
        Ok(plan) => plan,
        Err(reason) => {
            if scheduled {
                schedule::notify(&format!("Glut · {name}"), &reason);
            }
            return failed(&reason);
        }
    };
    // A job launchd still had while the plan was paused does nothing; the owner's own run goes.
    if plan.paused && scheduled && !by_hand {
        return ExitCode::SUCCESS;
    }
    let attempt = match schedule::Lock::take(home, name) {
        Ok(Some(_lock)) => watched(home, &plan).await,
        Ok(None) => Attempt::ended(Outcome::Skipped, tr!(schedule_running_already).to_owned()),
        Err(reason) => Attempt::ended(Outcome::Unstarted, reason),
    };
    let record = Record {
        started,
        ended: Utc::now(),
        by_hand: by_hand || !scheduled,
        outcome: attempt.outcome,
        cost: attempt.cost,
        said: attempt.said,
        session: attempt.session,
        refused: attempt
            .refusals
            .iter()
            .map(|refusal| in_a_line(&refusal.asked))
            .collect(),
        refusals: attempt.refusals,
        unpriced: attempt.unpriced,
    };
    let kept = keep_record(home, name, &record);
    let told = told(&plan, &record);
    if scheduled {
        schedule::notify(&format!("Glut · {name}"), &told);
    } else {
        println!("{told}");
    }
    if let Err(reason) = kept {
        eprintln!("glut: {reason}");
    }
    if record.outcome.well() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

/// `record` kept after the plan's others — none of a plan deleted while it ran: a new one of its name would show this
/// run as its own.
fn keep_record(home: &Path, name: &str, record: &Record) -> Result<(), String> {
    if Schedules::load(home).is_ok_and(|schedules| schedules.get(name).is_none()) {
        return Ok(());
    }
    schedule::keep_run(home, name, record)
}

/// The plan's run, called off when it outlasts its time limit or launchd ends it (`bootout`, SIGTERM): what it did
/// until then is kept and told, as for a run that ended by itself.
async fn watched(home: &Path, plan: &Plan) -> Attempt {
    let cancel = glut::Cancel::new();
    let work = attempt(home, plan, cancel.clone());
    tokio::pin!(work);
    let limit = Duration::from_secs(u64::from(plan.max_minutes) * 60) + GRACE;
    let ended = tokio::select! {
        done = &mut work => return done,
        () = tokio::time::sleep(limit) => Outcome::Timeout,
        () = glut::processes::asked_to_end() => Outcome::Stopped,
    };
    cancel.cancel();
    match tokio::time::timeout(STOP_WAIT, &mut work).await {
        Ok(mut done) => {
            done.outcome = ended;
            done
        }
        Err(_) => Attempt::ended(ended, ended.said().to_owned()),
    }
}

/// What was asked, as a line for a terminal: a model wrote it, and nothing of it is obeyed there.
fn in_a_line(asked: &str) -> String {
    crate::text::cut(&crate::text::clean(asked).replace('\n', " "), REFUSED_CELLS)
}

/// A run's end as the owner is told it: how it ended, what it said, what it cost — and what it was refused.
fn told(plan: &Plan, record: &Record) -> String {
    let mut told = tr!(
        schedule_run_line,
        name = plan.name,
        outcome = record.outcome.said(),
        said = record.said,
        cost = cost_shown(record.cost)
    );
    if record.unpriced {
        told.push('\n');
        told.push_str(tr!(schedule_no_prices));
    }
    if let Some(first) = record.refused.first() {
        told.push('\n');
        told.push_str(&tr!(
            schedule_asks_refused,
            n = record.refused.len(),
            first = first,
            name = plan.name
        ));
    }
    told
}

/// How a run went, before it is kept.
struct Attempt {
    outcome: Outcome,
    cost: Option<f64>,
    said: String,
    session: Option<String>,
    refusals: Vec<Refusal>,
    unpriced: bool,
}

impl Attempt {
    fn ended(outcome: Outcome, said: String) -> Attempt {
        Attempt {
            outcome,
            cost: None,
            said: first_line(&said),
            session: None,
            refusals: Vec::new(),
            unpriced: false,
        }
    }
}

/// The first line of `text` with something in it, cut to [`SAID_CHARS`] and cleaned for a terminal and a notification.
fn first_line(text: &str) -> String {
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim();
    crate::text::clean(&crate::text::cut(line, SAID_CHARS))
}

/// The host of a plan's run: nobody there — every ask refused at once and noted for the record.
#[derive(Default)]
struct Unattended {
    /// The folders the plan works in: no rule lets it write anywhere else.
    places: Vec<PathBuf>,
    refused: Mutex<Vec<Refusal>>,
}

impl Host for Unattended {
    fn ask<'a>(&'a self, request: &'a AskRequest, on_screen: AnswerFuture<'a>) -> AnswerFuture<'a> {
        drop(on_screen);
        if let Ok(mut refused) = self.refused.lock()
            && refused.len() < MOST_REFUSED
        {
            // Whole: what the owner lets from here on, they have to be able to read.
            let whole = request.target.len() <= MOST_ASKED;
            let target = match whole {
                true => request.target.clone(),
                false => crate::text::cut(&request.target, MOST_ASKED),
            };
            let asked = format!("{}: {target}", crate::text::clean(&request.tool));
            // What a model asks again and again is one thing to let.
            if refused.iter().all(|refusal| refusal.asked != asked) {
                let writes = matches!(request.tool.as_str(), "write_file" | "edit_file");
                let lets = whole && !(writes && outside(&request.target, &self.places));
                refused.push(Refusal {
                    asked,
                    allows: if lets {
                        allowances(request)
                    } else {
                        Vec::new()
                    },
                });
            }
        }
        Box::pin(async { Answer::Deny })
    }
}

/// Whether `target`, a file as the gate names it — a whole path without its first `/`, on Windows with its drive —, lies
/// beside `places`.
fn outside(target: &str, places: &[PathBuf]) -> bool {
    // Who looked there would be signed in at whoever the path names.
    if glut::paths::is_remote(target) {
        return false;
    }
    let whole = Path::new("/").join(target);
    let begins = Path::new(target).components().next();
    let (Some(first), Some(above)) = (begins, whole.parent()) else {
        return false;
    };
    // One that begins with a folder of the plan's is named from there; a drive, which is there always, is none.
    let known = matches!(first, std::path::Component::Normal(_))
        && places
            .iter()
            .any(|place| place.join(first).look().is_some());
    !known
        && above.look().is_some_and(|meta| meta.is_dir())
        && !glut::paths::is_top(above)
        && !reached(&whole, places)
}

/// Whether `rule` lets something run that is asked about even in the `auto` mode: it deletes, publishes or changes the
/// system.
pub fn is_heavy(rule: &str) -> bool {
    use glut::permissions::{command, kinds};
    let command = rule
        .strip_prefix("Bash(")
        .and_then(|rule| rule.strip_suffix(')'))
        .map(|rule| rule.trim_end_matches(":*"));
    command.is_some_and(|command| {
        kinds::heavy(&command::analyze(command)).is_some()
            || kinds::heavy_in_text(command).is_some()
    })
}

/// What would let a plan's next runs do what this one asked, narrowest first: exactly the command, or — for one that
/// is not heavy — its program with the sub-command (`cargo test *`); a host; a file. Nothing where the gate itself
/// offers no "always", nor for a plugin, the Keychain or a command outside the sandbox: a run nobody watches gets no
/// more than the owner would grant for good with the card before them.
fn allowances(request: &AskRequest) -> Vec<Allows> {
    use glut::permissions::{command, kinds};
    let shut = request.plugin.is_some() || request.keychain || request.unsandboxed;
    if shut || request.scopes.is_empty() {
        return Vec::new();
    }
    let one = |rule: String| {
        let label = request.target.clone();
        glut::Rule::parse(&rule).map_or_else(
            |_| Vec::new(),
            |_| {
                vec![Allows {
                    label,
                    rules: vec![rule],
                }]
            },
        )
    };
    match request.tool.as_str() {
        "bash" => {
            let analysis = command::analyze(&request.target);
            let changes: Vec<_> = analysis
                .parts
                .iter()
                .filter(|part| !kinds::reader(&part.words))
                .map(kinds::reaches)
                .collect();
            let heavy = kinds::heavy(&analysis).is_some()
                || kinds::heavy_in_text(&request.target).is_some();
            let unread = analysis.is_opaque()
                || analysis
                    .parts
                    .iter()
                    .any(|part| !part.assignments.is_empty());
            if unread || changes.is_empty() {
                return Vec::new();
            }
            let mut out: Vec<Allows> = Vec::new();
            for tier in 0..=usize::from(!heavy) {
                let picked: Option<Vec<&kinds::Reach>> = changes
                    .iter()
                    .map(|reaches| reaches.iter().rfind(|reach| reach.tier() <= tier))
                    .collect();
                let Some(mut picked) = picked else { continue };
                picked.dedup();
                let label: Vec<String> = picked.iter().map(|reach| reach.label()).collect();
                let allows = Allows {
                    label: label.join(", "),
                    rules: picked.iter().map(|reach| reach.rule()).collect(),
                };
                let reads = allows
                    .rules
                    .iter()
                    .all(|rule| glut::Rule::parse(rule).is_ok());
                if reads && out.iter().all(|kept| kept.label != allows.label) {
                    out.push(allows);
                }
            }
            out
        }
        "write_file" | "edit_file" if !request.target.contains(GLOB_SIGNS) => {
            one(format!("Edit({})", request.target))
        }
        glut::sandbox::proxy::NETWORK_TOOL | "web_fetch" => {
            one(format!("Network({})", request.target))
        }
        _ => Vec::new(),
    }
}

/// The session a plan's run is: the owner's own in the plan's folder, with the plan's rights alone — a project's
/// rules, skills, agents and servers never count, as if the folder were not trusted.
fn launch_of(plan: &Plan, folder: PathBuf) -> Launch {
    let mut launch = Launch::owner(
        folder,
        Some(plan.provider.clone()),
        Some(plan.model.clone()),
    );
    launch.gate = GateOptions {
        mode: Some(plan.mode),
        allow: plan.allow.clone(),
        ask: Vec::new(),
        deny: plan.deny.clone(),
        trusted: false,
    };
    launch.owner_trust = false;
    launch.servers = Servers::OwnerAlone;
    // A plan runs on its own rules alone: what the owner allowed a plugin at the screen does not hold there.
    launch.plugin_allowances = false;
    launch.mode_locked = true;
    launch.owner_shell = false;
    launch.projects = false;
    launch.engine = EngineChoice::Providers {
        provider: Some(plan.provider.clone()),
        model: Some(plan.model.clone()),
    };
    launch
}

/// The plan's one turn, and how it went.
async fn attempt(home: &Path, plan: &Plan, cancel: glut::Cancel) -> Attempt {
    if let Err(reason) = glut::folders::still(&plan.folder) {
        return Attempt::ended(Outcome::Unstarted, crate::reasons::told(&reason));
    }
    let Some(folder) = plan.folder.opened().ok().filter(|folder| folder.is_dir()) else {
        return Attempt::ended(
            Outcome::Unstarted,
            tr!(schedule_folder_gone, folder = plan.folder.display()),
        );
    };
    let host = Arc::new(Unattended {
        places: plan_places(plan, home, &[]),
        ..Unattended::default()
    });
    let (reports, mut inbox) = mpsc::unbounded_channel();
    let built = session::build(
        launch_of(plan, folder.clone()),
        Arc::clone(&host) as Arc<dyn Host>,
        reports.clone(),
    )
    .await;
    let (mut parts, engine) = match built {
        Ok(built) => built,
        Err(reason) => return Attempt::ended(Outcome::Unstarted, reason),
    };
    let (deny_read, allow_write) = parts
        .config
        .sandbox
        .as_ref()
        .map(|sandbox| (sandbox.deny_read.clone(), sandbox.allow_write.clone()))
        .unwrap_or_default();
    // Asked again with the owner's settings as they are now: what was refused at making is refused at every run.
    if let Err(reason) = glut::folders::check_working(&folder, home, &deny_read) {
        return Attempt::ended(Outcome::Unstarted, reason);
    }
    let places = writable_places(plan, home, &allow_write, &deny_read);
    let path = std::env::var("PATH").unwrap_or_default();
    let unsafe_start = program()
        .and_then(|program| program_outside(&program, &places))
        .and_then(|()| {
            (path_outside(&path, &places) == path)
                .then_some(())
                .ok_or_else(|| tr!(schedule_path_writable).to_owned())
        });
    if let Err(reason) = unsafe_start {
        return Attempt::ended(Outcome::Unstarted, reason);
    }
    // `auto` with nobody there: only behind the sandbox.
    if plan.mode == Mode::Auto && !session::sandboxed(&parts) {
        return Attempt::ended(
            Outcome::Unstarted,
            tr!(schedule_auto_unsandboxed).to_owned(),
        );
    }
    for kept in &plan.folders {
        let checked = glut::folders::check_kept(kept, &folder, home, &deny_read);
        let added = checked.and_then(|checked| {
            parts
                .tools
                .folders()
                .add(checked)
                .map_err(|err| format!("{err:?}"))
        });
        if let Err(reason) = added {
            return Attempt::ended(Outcome::Unstarted, format!("--folder {reason}"));
        }
    }
    parts.config.timeout = Duration::from_secs(u64::from(plan.max_minutes) * 60);
    // T74: a plan runs with its own rights alone — the Keychain the owner keeps open for sessions stays shut to it;
    // a listed program still gets it through a rule of the plan's.
    parts.tools.keychain().set_session_open(false);
    // A plan's run ends as its budget and its task say: nobody to ask it on (T73).
    parts.config.nudge = false;
    parts.config.budget = glut::Budget {
        max_usd: Some(plan.max_usd),
        // A subscription's use has no price, nor has a model without known prices: its tokens end the run then.
        max_tokens: (engine.plan.is_some() || engine.prices.is_none())
            .then(|| plan.max_tokens.unwrap_or(schedule::DEFAULT_MAX_TOKENS)),
        prices: engine.prices,
        ..glut::Budget::default()
    };
    let prompt = match plan.task.trim().strip_prefix("/skill ") {
        Some(rest) => {
            let (name, text) = rest
                .trim()
                .split_once(char::is_whitespace)
                .unwrap_or((rest.trim(), ""));
            crate::said::skill_prompt(name, text)
        }
        None => plan.task.trim().to_owned(),
    };
    let mut kept = crate::store::Session::new(&folder, &engine.provider, engine.model_name());
    kept.title = crate::store::title_of(&format!("{}: {}", plan.name, plan.task));
    kept.marks.push(crate::store::Mark {
        at: Some(0),
        prompt: crate::store::title_of(&plan.task),
        run: None,
    });
    let prices = engine.prices;
    let parts = Arc::new(parts);
    session::turn(
        Arc::clone(&parts),
        engine,
        session::Before {
            session: kept.id.clone(),
            conversation: Vec::new(),
            todos: Vec::new(),
            nudge: false,
            // Nobody watches a plan's run: the list keeps it on course all the more (T80).
            remind: true,
            steps: parts.config.max_turns,
            rules: Vec::new(),
            lsp: parts.config.diagnostics,
            budget: None,
            spent: crate::budget::Spent::default(),
            beside: None,
        },
        session::TurnInput::Message(prompt, Vec::new()),
        cancel,
        glut::Inbox::default(),
        reports,
    );
    let mut costs = Costs {
        prices,
        ..Costs::default()
    };
    let mut error = None;
    let (outcome, conversation) = loop {
        let Some(report) = inbox.recv().await else {
            return Attempt::ended(
                Outcome::Failed,
                error.unwrap_or_else(|| Outcome::Failed.said().to_owned()),
            );
        };
        match report {
            Report::Event(event) => {
                costs.count(&event);
                match &event {
                    Event::Error { message } => error = Some(message.clone()),
                    Event::Snapshot { run, .. } => {
                        if let Some(mark) = kept.marks.last_mut()
                            && mark.run.is_none()
                        {
                            mark.run = Some(run.clone());
                        }
                    }
                    Event::Compacted { .. } => {
                        for mark in &mut kept.marks {
                            mark.at = None;
                        }
                    }
                    _ => {}
                }
            }
            Report::Ask(_, reply) => {
                let _ = reply.send(Answer::Deny);
            }
            Report::Form(_, reply) => {
                let _ = reply.send(glut::mcp::elicit::Reply::Decline);
            }
            Report::PickModel(reply) => {
                let _ = reply.send(None);
            }
            Report::Tell { reply, .. }
            | Report::Helpers { reply, .. }
            | Report::TakeWork { reply, .. } => {
                let _ = reply.send(Err(tr!(schedule_no_panes).to_owned()));
            }
            Report::TakePreview { reply, .. } => {
                let _ = reply.send(Err(tr!(schedule_no_panes).to_owned()));
            }
            Report::Done(outcome, conversation) => break (outcome, conversation),
            Report::Refused { reason, .. } => return Attempt::ended(Outcome::Unstarted, reason),
            _ => {}
        }
    };
    kept.conversation = conversation;
    kept.cost = costs.spent;
    let session = match kept.save(home) {
        Ok(()) => Some(kept.id.clone()),
        Err(reason) => {
            eprintln!("glut: {reason}");
            None
        }
    };
    // A failure that is the plan's usage limit (PV4) is kept as that: the owner's way out is the plan's settings.
    let limit = error
        .as_deref()
        .is_some_and(|said| said.contains(glut::responses::PLAN_LIMIT));
    let outcome_of = match Outcome::of(outcome.reason) {
        Outcome::Failed if limit => Outcome::PlanLimit,
        other => other,
    };
    let said = match (&outcome.answer, outcome_of.well()) {
        (Some(answer), true) => first_line(answer),
        _ => first_line(&error.unwrap_or_else(|| outcome_of.said().to_owned())),
    };
    let refusals = host
        .refused
        .lock()
        .map(|refused| refused.clone())
        .unwrap_or_default();
    Attempt {
        outcome: outcome_of,
        cost: costs.spent,
        said,
        session,
        refusals,
        unpriced: prices.is_none(),
    }
}

/// What a run's calls cost, as the screen counts a session's ([`crate::paid`]): a subagent's priced by its
/// own model where it runs on one, else by the run's.
#[derive(Default)]
struct Costs {
    /// The run's model's prices.
    prices: Option<glut::Prices>,
    /// Those of the subagents on models of their own.
    subagents: crate::paid::SubPrices,
    /// What was spent so far; `None` while nothing priced was.
    spent: Option<f64>,
}

impl Costs {
    fn count(&mut self, event: &Event) {
        if let Some((used, Some(prices))) = self.subagents.call(event, self.prices) {
            *self.spent.get_or_insert(0.0) += prices.cost_usd(&used);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use clap::Parser as _;

    use super::*;

    /// `glut schedule …` as clap reads it.
    #[derive(clap::Parser)]
    struct Cli {
        #[command(subcommand)]
        command: Command,
    }

    fn add_args(words: &[&str]) -> AddArgs {
        let mut all = vec!["glut", "add"];
        all.extend(words);
        match Cli::parse_from(all).command {
            Command::Add(args) => *args,
            _ => unreachable!(),
        }
    }

    #[derive(Default)]
    struct Seen(RefCell<Vec<String>>);

    impl Agents for Seen {
        fn start(&self, label: &str, _file: &Path) -> Result<(), String> {
            self.0.borrow_mut().push(format!("start {label}"));
            Ok(())
        }

        fn stop(&self, label: &str) {
            self.0.borrow_mut().push(format!("stop {label}"));
        }
    }

    /// `add` in the test's home folder.
    fn add_here(home: &Path, args: AddArgs, agents: &dyn Agents) -> Result<String, String> {
        add(home, args, home, agents)
    }

    fn home() -> PathBuf {
        // Counted: two tests that begin in the same microsecond would share a home named by the time.
        static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let home = std::env::temp_dir().join(format!(
            "glut-scheduled-{}-{}",
            std::process::id(),
            MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        glut::own::goes_with_the_test(&home);
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("project")).unwrap();
        std::fs::create_dir_all(home.join(".glut")).unwrap();
        std::fs::write(
            home.join(".glut").join("providers.json"),
            r#"{"default": "local", "providers": {"local": {"kind": "ollama", "model": "qwen"}}}"#,
        )
        .unwrap();
        home
    }

    #[test]
    fn a_plan_is_made_with_its_engine_fixed_and_changed_keeping_what_is_not_given() {
        let home = home();
        let project = home.join("project");
        let seen = Seen::default();
        let cwd = project.to_string_lossy().into_owned();
        let said = add_here(
            &home,
            add_args(&[
                "tests",
                "--at",
                "07:00",
                "--days",
                "mo-fr",
                "--cwd",
                &cwd,
                "--allow",
                "Bash(cargo test:*)",
                "run",
                "the",
                "tests",
            ]),
            &seen,
        )
        .unwrap();
        assert!(
            said.contains("Bash(cargo test:*)"),
            "what it may do is said: {said}"
        );
        let plan = Schedules::load(&home)
            .unwrap()
            .get("tests")
            .cloned()
            .unwrap();
        assert_eq!(plan.task, "run the tests");
        assert_eq!(
            (plan.provider.as_str(), plan.model.as_str()),
            ("local", "qwen"),
            "the default, named now"
        );
        assert_eq!(
            plan.mode,
            Mode::Default,
            "asks without a mode named, never auto"
        );
        assert_eq!(plan.folder, project.real().unwrap());
        assert_eq!((plan.max_usd, plan.max_minutes), (1.0, 30));
        // Changed: a new time, the days, the task, the rules kept.
        add_here(
            &home,
            add_args(&[
                "tests",
                "--at",
                "08:30",
                "--max-usd",
                "2",
                "--max-tokens",
                "500k",
            ]),
            &seen,
        )
        .unwrap();
        let changed = Schedules::load(&home)
            .unwrap()
            .get("tests")
            .cloned()
            .unwrap();
        assert_eq!(
            changed.when,
            When::At {
                hour: 8,
                minute: 30,
                days: vec![1, 2, 3, 4, 5]
            }
        );
        assert_eq!(
            (changed.task.as_str(), changed.max_usd),
            ("run the tests", 2.0)
        );
        assert_eq!(changed.allow, plan.allow);
        assert_eq!((plan.max_tokens, changed.max_tokens), (None, Some(500_000)));
        assert!(tokens_arg("lots").is_err() && tokens_arg("0").is_err());
        assert!(add_here(&home, add_args(&["tests", "--days", "sa"]), &seen).is_ok());
        assert!(
            add_here(
                &home,
                add_args(&["tests", "--every", "2h", "--days", "sa"]),
                &seen
            )
            .is_err()
        );
        // A new plan needs its time and its task; a command for a task is refused.
        assert!(add_here(&home, add_args(&["new", "--cwd", &cwd, "x"]), &seen).is_err());
        assert!(
            add_here(
                &home,
                add_args(&["new", "--every", "1h", "--cwd", &cwd]),
                &seen
            )
            .is_err()
        );
        assert!(
            add_here(
                &home,
                add_args(&["new", "--every", "1h", "--cwd", &cwd, "/quit"]),
                &seen
            )
            .is_err()
        );
        assert!(
            add_here(
                &home,
                add_args(&["new", "--every", "1h", "--cwd", &cwd, "--mode", "x", "y"]),
                &seen
            )
            .is_err()
        );
        assert!(
            add_here(
                &home,
                add_args(&["new", "--every", "1h", "--cwd", "/nowhere/at/all", "y"]),
                &seen
            )
            .is_err()
        );
        assert!(
            add_here(
                &home,
                add_args(&["Bad", "--every", "1h", "--cwd", &cwd, "y"]),
                &seen
            )
            .is_err()
        );
        assert!(
            add_here(
                &home,
                add_args(&[
                    "new", "--every", "1h", "--allow", "Bash(", "--cwd", &cwd, "y"
                ]),
                &seen
            )
            .is_err()
        );
        assert_eq!(
            Schedules::load(&home).unwrap().plans.len(),
            1,
            "nothing refused was kept"
        );
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_plan_never_starts_from_where_its_commands_write_and_a_list_given_again_joins() {
        let home = home();
        let seen = Seen::default();
        let project = home.join("project");
        let cwd = project.to_string_lossy().into_owned();
        // Its folder: never the home folder nor one above it.
        assert!(
            add_here(
                &home,
                add_args(&["h", "--every", "1h", "--cwd", &home.to_string_lossy(), "x"]),
                &seen
            )
            .is_err()
        );
        assert!(
            add_here(
                &home,
                add_args(&["r", "--every", "1h", "--cwd", "/", "x"]),
                &seen
            )
            .is_err()
        );
        // The program and the PATH: nothing where the plan's commands write.
        let plan = Plan {
            folder: project.real().unwrap(),
            ..crate::schedule::sample("p")
        };
        let places = writable_places(&plan, &home, &[], &[]);
        assert!(program_outside(&plan.folder.join("target/release/glut"), &places).is_err());
        assert!(program_outside(Path::new("/usr/local/bin/glut"), &places).is_ok());
        // A plan whose own folder would hold the file launchd or systemd starts it by is not made.
        struct Inside(PathBuf, Seen);
        impl Agents for Inside {
            fn start(&self, label: &str, file: &Path) -> Result<(), String> {
                self.1.start(label, file)
            }
            fn stop(&self, label: &str) {
                self.1.stop(label);
            }
            fn files(&self, _home: &Path, plan: &Plan, _program: &Path) -> Vec<(PathBuf, String)> {
                vec![(
                    self.0.join(format!("{}.plist", plan.label())),
                    String::new(),
                )]
            }
        }
        let inside = Inside(project.real().unwrap().join("units"), Seen::default());
        let refused = add_here(
            &home,
            add_args(&[
                "u",
                "--every",
                "1h",
                "--cwd",
                &project.to_string_lossy(),
                "x",
            ]),
            &inside,
        );
        assert!(
            refused.as_ref().is_err_and(|why| why.contains("units")),
            "{refused:?}"
        );
        assert!(inside.1.0.borrow().is_empty(), "nothing installed");
        let tools = ["/usr/bin", "/bin"].map(|dir| {
            if cfg!(windows) {
                PathBuf::from(format!("C:{dir}"))
            } else {
                dir.into()
            }
        });
        let path = std::env::join_paths([
            &tools[0],
            &plan.folder.join(".venv/bin"),
            Path::new("bin"),
            &std::env::temp_dir().join("x"),
            &tools[1],
        ])
        .unwrap();
        let outside = path_outside(&path.to_string_lossy(), &places);
        assert_eq!(std::env::split_paths(&outside).collect::<Vec<_>>(), tools);
        // Given again, rules join the plan's; --replace takes their place.
        add_here(
            &home,
            add_args(&[
                "j",
                "--every",
                "1h",
                "--cwd",
                &cwd,
                "--allow",
                "Bash(a:*)",
                "x",
            ]),
            &seen,
        )
        .unwrap();
        add_here(
            &home,
            add_args(&["j", "--allow", "Bash(b:*)", "--allow", "Bash(a:*)"]),
            &seen,
        )
        .unwrap();
        let joined = Schedules::load(&home).unwrap().get("j").cloned().unwrap();
        assert_eq!(joined.allow, ["Bash(a:*)", "Bash(b:*)"]);
        add_here(
            &home,
            add_args(&["j", "--replace", "--allow", "Bash(c:*)"]),
            &seen,
        )
        .unwrap();
        assert_eq!(
            Schedules::load(&home).unwrap().get("j").unwrap().allow,
            ["Bash(c:*)"]
        );
        // A word in quotes stays whole; a quote inside a word is the word's.
        assert_eq!(
            split("j --at 07:00 \"run it\" check what's failing").unwrap(),
            ["j", "--at", "07:00", "run it", "check", "what's", "failing"]
        );
        assert!(split("j \"open").is_err());
        let _ = std::fs::remove_dir_all(home);
    }

    #[tokio::test]
    async fn a_paused_plans_job_does_nothing_but_the_owners_own_run_goes() {
        let home = home();
        let seen = Seen::default();
        let folder = home.join("project").join("held");
        std::fs::create_dir_all(&folder).unwrap();
        let cwd = folder.to_string_lossy().into_owned();
        add_here(
            &home,
            add_args(&["held", "--every", "1h", "--cwd", &cwd, "x"]),
            &seen,
        )
        .unwrap();
        hold(&home, "held", true, &seen).unwrap();
        std::fs::remove_dir(&folder).unwrap();
        assert_eq!(run(&home, "held", true, false).await, ExitCode::SUCCESS);
        assert!(
            schedule::runs(&home, "held").is_empty(),
            "a stale job leaves no record"
        );
        assert_eq!(run(&home, "held", true, true).await, ExitCode::from(1));
        let runs = schedule::runs(&home, "held");
        assert_eq!(runs.len(), 1);
        assert!(runs[0].by_hand, "by hand: its times stay as they were");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_plan_paused_resumed_and_removed_takes_its_agent_and_its_record_with_it() {
        let home = home();
        let seen = Seen::default();
        let cwd = home.join("project").to_string_lossy().into_owned();
        add_here(
            &home,
            add_args(&["sync", "--every", "2h", "--cwd", &cwd, "pull"]),
            &seen,
        )
        .unwrap();
        hold(&home, "sync", true, &seen).unwrap();
        assert!(Schedules::load(&home).unwrap().get("sync").unwrap().paused);
        assert!(list(&home).unwrap().contains(tr!(schedule_paused_mark)));
        // Changed while paused, it stays paused.
        add_here(&home, add_args(&["sync", "--every", "3h"]), &seen).unwrap();
        assert!(Schedules::load(&home).unwrap().get("sync").unwrap().paused);
        hold(&home, "sync", false, &seen).unwrap();
        assert!(!Schedules::load(&home).unwrap().get("sync").unwrap().paused);
        assert!(hold(&home, "nope", true, &seen).is_err());
        remove(&home, "sync", &seen).unwrap();
        assert!(Schedules::load(&home).unwrap().plans.is_empty());
        assert_eq!(list(&home).unwrap(), tr!(schedule_none));
        assert_eq!(
            seen.0
                .borrow()
                .iter()
                .filter(|said| said.starts_with("start"))
                .count(),
            2,
            "made, and resumed: a paused plan has no agent"
        );
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_plans_run_is_its_owners_session_with_the_plans_rights_alone() {
        let plan = Plan {
            name: "tests".into(),
            folder: "/p".into(),
            task: "t".into(),
            when: When::Every { minutes: 60 },
            provider: "local".into(),
            model: "qwen".into(),
            mode: Mode::Auto,
            allow: vec!["Bash(cargo test:*)".into()],
            deny: vec!["Bash(git push:*)".into()],
            folders: Vec::new(),
            max_usd: 1.0,
            max_minutes: 30,
            max_tokens: None,
            paused: false,
            path: String::new(),
            changed: Utc::now(),
        };
        let launch = launch_of(&plan, "/p".into());
        assert_eq!(launch.gate.mode, Some(Mode::Auto));
        assert_eq!(launch.gate.allow, plan.allow);
        assert_eq!(launch.gate.deny, plan.deny);
        assert!(launch.gate.ask.is_empty());
        assert!(
            !launch.gate.trusted && !launch.owner_trust,
            "a project's rules never count"
        );
        assert!(matches!(launch.servers, Servers::OwnerAlone));
        assert!(
            launch.mode_locked && !launch.owner_shell && !launch.projects && launch.keep_sessions
        );
        assert!(matches!(
            launch.engine,
            EngineChoice::Providers { provider: Some(ref p), model: Some(ref m) } if p == "local" && m == "qwen"
        ));
        assert_eq!(
            first_line("\n  first\u{1b}[31m line \nsecond"),
            "first [31m line"
        );
        // A subagent's tokens count, at its own model's prices where it has them.
        let per_m = |usd: f64| glut::Prices {
            input_per_m: usd,
            cached_input_per_m: None,
            output_per_m: usd,
        };
        let mut costs = Costs {
            prices: Some(per_m(1.0)),
            ..Costs::default()
        };
        let sub = |task: &str, event: Event| Event::Sub {
            depth: 1,
            task: Some(task.into()),
            event: Box::new(event),
        };
        let used = |tokens: u64| Event::Usage {
            turn: 1,
            input_tokens: tokens,
            cached_input_tokens: 0,
            output_tokens: 0,
        };
        costs.count(&used(1_000_000));
        costs.count(&sub("cheap", used(1_000_000)));
        assert_eq!(
            costs.spent,
            Some(2.0),
            "without its own prices, at the run's"
        );
        let began = Event::Started {
            model: "dear".into(),
            cwd: "/w".into(),
            tools: Vec::new(),
            prices: Some(per_m(10.0)),
        };
        costs.count(&sub("dear", began));
        costs.count(&sub("dear", used(1_000_000)));
        assert_eq!(costs.spent, Some(12.0));
    }

    #[tokio::test]
    async fn nobody_is_there_to_answer_a_plans_run() {
        let host = Unattended::default();
        let request = AskRequest {
            tool: "bash".into(),
            target: "rm -rf build".into(),
            scopes: Vec::new(),
            from: None,
            plugin: None,
            keychain: false,
            unsandboxed: false,
            note: None,
        };
        let never: AnswerFuture<'_> = Box::pin(std::future::pending());
        assert_eq!(host.ask(&request, never).await, Answer::Deny);
        let refused = host.refused.lock().unwrap().clone();
        assert_eq!(refused.len(), 1);
        assert_eq!(refused[0].asked, "bash: rm -rf build");
        assert!(refused[0].allows.is_empty(), "the gate offered nothing");
        let never: AnswerFuture<'_> = Box::pin(std::future::pending());
        host.ask(&request, never).await;
        assert_eq!(host.refused.lock().unwrap().len(), 1, "asked again: once");
        let line = in_a_line("bash: ls\u{1b}[2J\r\u{202e}x\nrm y");
        assert!(
            !line.contains(['\u{1b}', '\r', '\u{202e}', '\n']),
            "{line:?}"
        );
    }

    #[test]
    fn a_program_without_commands_knows_a_plans_run_as_the_system_starts_it() {
        let asked = |words: &str| run_asked(words.split(' ').map(Into::into));
        let run = |words: &str| match asked(words) {
            Some(Command::Run {
                name,
                scheduled: true,
                by_hand,
            }) => Some((name, by_hand)),
            _ => None,
        };
        let tests = |by_hand| Some(("tests".to_owned(), by_hand));
        assert_eq!(run("schedule run --scheduled tests"), tests(false));
        assert_eq!(run("schedule run --scheduled --by-hand tests"), tests(true));
        for folder in [
            "schedule",
            "schedule run",
            "schedule add tests",
            "/projects/app",
        ] {
            assert!(asked(folder).is_none(), "{folder}");
        }
        // What the agents' files hold is what is known here.
        let text =
            schedule::agent_text(Path::new("/h"), &schedule::sample("tests"), Path::new("/g"));
        let args = text.split("ProgramArguments").nth(1).unwrap();
        let args = args.split("</array>").next().unwrap();
        let args = args
            .split("<string>")
            .skip(2)
            .map(|arg| arg.split('<').next().unwrap());
        assert!(run_asked(args.map(Into::into)).is_some());
        for home in [None, Some(Path::new("D:/glut"))] {
            let (plan, folder) = (schedule::sample("tests"), Path::new("/s"));
            let text = schedule::tasks::task_text(&plan, Path::new("g"), home, folder);
            let words = text
                .split_once("\"g\" ")
                .unwrap()
                .1
                .split('<')
                .next()
                .unwrap();
            let begun = asked(&words.replace('"', ""));
            assert!(
                matches!(begun, Some(Command::Begin { ref name, ref glut_home })
                    if name == "tests" && glut_home.as_deref() == home),
                "{words}"
            );
        }
    }

    #[tokio::test]
    async fn a_refusal_is_kept_whole_and_lets_nothing_that_lies_elsewhere() {
        let home = home();
        std::fs::create_dir_all(home.join("project/src")).unwrap();
        let home = home.real().unwrap();
        let folder = home.join("project");
        let host = Unattended {
            places: vec![folder.clone()],
            ..Unattended::default()
        };
        let long = format!("cargo test {}", "a".repeat(200));
        let too_long = format!("cargo test {}", "a".repeat(MOST_ASKED));
        let beside = glut::paths::text(&home.join("beside.md"));
        let within = glut::paths::text(&folder.join("notes.md"));
        for (tool, target) in [
            ("bash", format!("{long} && git push --force origin main")),
            ("bash", format!("{long} && ls")),
            ("bash", too_long),
            ("write_file", beside.trim_start_matches('/').to_owned()),
            ("write_file", within.trim_start_matches('/').to_owned()),
            ("write_file", "src/new.rs".to_owned()),
        ] {
            let request = AskRequest {
                tool: tool.into(),
                target,
                scopes: vec!["as the gate has it".into()],
                from: None,
                plugin: None,
                keychain: false,
                unsandboxed: false,
                note: None,
            };
            let never: AnswerFuture<'_> = Box::pin(std::future::pending());
            host.ask(&request, never).await;
        }
        let refused = host.refused.lock().unwrap().clone();
        let lets: Vec<bool> = refused.iter().map(|one| !one.allows.is_empty()).collect();
        assert_eq!(lets, [true, true, false, false, true, true]);
        assert!(refused[0].asked.ends_with("git push --force origin main"));
        let rules = &refused[0].allows[0].rules;
        assert!(!is_heavy(&rules[0]) && is_heavy(&rules[1]), "{rules:?}");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_plan_deleted_while_it_ran_keeps_no_record_of_that_run() {
        let home = home();
        let mut schedules = Schedules::default();
        schedules.put(schedule::sample("tests"));
        schedules.save(&home).unwrap();
        let now = Utc::now();
        let record = Record {
            started: now,
            ended: now,
            by_hand: true,
            outcome: Outcome::Answered,
            cost: None,
            said: String::new(),
            session: None,
            refused: Vec::new(),
            refusals: Vec::new(),
            unpriced: false,
        };
        keep_record(&home, "tests", &record).unwrap();
        assert_eq!(schedule::runs(&home, "tests").len(), 1);
        remove(&home, "tests", &Seen::default()).unwrap();
        keep_record(&home, "tests", &record).unwrap();
        assert!(schedule::runs(&home, "tests").is_empty());
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_word_schedule_add_does_not_know_is_answered_with_those_it_does() {
        let home = home();
        let said = add_line(&home, "tests --evry 2h run", &home, &Seen::default()).unwrap_err();
        assert!(
            said.contains("--evry") && said.contains("--every --"),
            "{said}"
        );
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_refusal_offers_what_would_let_it_and_no_more_than_a_card_would() {
        let ask = |tool: &str, target: &str| AskRequest {
            tool: tool.into(),
            target: target.into(),
            scopes: vec!["as the gate has it".into()],
            from: None,
            plugin: None,
            keychain: false,
            unsandboxed: false,
            note: None,
        };
        let rules = |request: &AskRequest| -> Vec<Vec<String>> {
            let offered = allowances(request).into_iter();
            offered.map(|allows| allows.rules).collect()
        };
        assert_eq!(
            rules(&ask("bash", "ls && cargo test --lib")),
            [["Bash(cargo test --lib)"], ["Bash(cargo test:*)"]],
            "what only reads needs no rule"
        );
        assert_eq!(
            rules(&ask("bash", "git push origin main")),
            [["Bash(git push origin main)"]],
            "a heavy one is let as it stands, never wider"
        );
        assert!(rules(&ask("bash", "make $(cat list)")).is_empty());
        assert_eq!(
            rules(&ask("network", "crates.io")),
            [["Network(crates.io)"]]
        );
        assert_eq!(
            rules(&ask("write_file", "report.md")),
            [["Edit(report.md)"]]
        );
        assert!(rules(&ask("write_file", "[id].ts")).is_empty(), "a pattern");
        let mut open = ask("bash", "cargo test");
        open.unsandboxed = true;
        assert!(rules(&open).is_empty());
        let mut none = ask("bash", "cargo test");
        none.scopes.clear();
        assert!(rules(&none).is_empty());
    }

    #[test]
    fn a_form_never_writes_over_a_plan_and_a_change_of_its_rules_leaves_its_times() {
        /// Writes nothing down but what it is asked, with the files where launchd has them.
        struct Lies(PathBuf, Seen);
        impl Agents for Lies {
            fn start(&self, label: &str, file: &Path) -> Result<(), String> {
                self.1.start(label, file)
            }
            fn stop(&self, label: &str) {
                self.1.stop(label);
            }
            fn files(&self, home: &Path, plan: &Plan, program: &Path) -> Vec<(PathBuf, String)> {
                let text = schedule::agent_text(home, plan, program);
                vec![(self.0.join(format!("{}.plist", plan.label())), text)]
            }
        }
        let home = home();
        let agents = Lies(home.join("agents"), Seen::default());
        let starts = || {
            agents
                .1
                .0
                .borrow()
                .iter()
                .filter(|said| said.starts_with("start"))
                .count()
        };
        let plan = Plan {
            folder: home.join("project"),
            ..schedule::sample("sync")
        };
        let change = |plan: &Plan| Making::Change(Box::new(plan.clone()));
        assert!(keep(&home, plan.clone(), change(&plan), &agents).is_err());
        let made = keep(&home, plan.clone(), Making::New, &agents).unwrap();
        assert!(!made.changed && starts() == 1);
        let taken = keep(&home, plan.clone(), Making::New, &agents).unwrap_err();
        assert_eq!(taken, tr!(schedule_name_taken, name = "sync"));
        // Other rules and another task: launchd's agent stays, and the hour goes on from where it was.
        let other = Plan {
            task: "pull".into(),
            allow: vec!["Bash(git pull:*)".into()],
            ..plan.clone()
        };
        let changed = keep(&home, other.clone(), change(&plan), &agents).unwrap();
        assert!(changed.changed && starts() == 1);
        assert_eq!(changed.plan.changed, made.plan.changed);
        let later = Plan {
            when: When::Every { minutes: 120 },
            ..other.clone()
        };
        let later = keep(&home, later, change(&other), &agents).unwrap();
        assert!(starts() == 2 && later.plan.changed > made.plan.changed);
        // Let from a refusal: once in its rules, and nothing that is no rule.
        let rule = ["Bash(git push origin main)".to_owned()];
        allow(&home, "sync", &rule).unwrap();
        let plan = allow(&home, "sync", &rule).unwrap();
        assert_eq!(
            plan.allow,
            ["Bash(git pull:*)", "Bash(git push origin main)"]
        );
        assert!(allow(&home, "sync", &["Bash(".to_owned()]).is_err());
        assert!(allow(&home, "gone", &rule).is_err());
        assert_eq!(
            Schedules::load(&home).unwrap().plans,
            std::slice::from_ref(&plan)
        );
        // What was let meanwhile stays through a change begun before.
        let mine = Plan {
            task: "push".into(),
            ..later.plan.clone()
        };
        let kept = keep(&home, mine, change(&later.plan), &agents).unwrap();
        assert_eq!(kept.note.as_deref(), Some(tr!(schedule_changed_beside)));
        assert_eq!(
            (kept.plan.task.as_str(), kept.plan.allow),
            ("push", plan.allow)
        );
        let _ = std::fs::remove_dir_all(home);
    }

    /// A command of another session's moved a plan's folder away and put a link there: the plan, with nobody at it,
    /// would write what the link names.
    #[tokio::test]
    async fn a_plan_whose_folder_became_a_link_does_not_start() {
        let home = home().real().unwrap();
        for made in ["project", "notes", "Documents"] {
            std::fs::create_dir_all(home.join(made)).unwrap();
        }
        let mut plan = schedule::sample("tests");
        plan.folder = home.join("project");
        let notes = home.join("notes");
        plan.folders = vec![notes.display().to_string()];
        assert_eq!(plan_places(&plan, &home, &[]), [plan.folder.clone(), notes]);
        for folder in ["project", "notes"] {
            std::fs::remove_dir_all(home.join(folder)).unwrap();
            glut::own::link(home.join("Documents"), home.join(folder)).unwrap();
        }
        assert_eq!(plan_places(&plan, &home, &[]), [plan.folder.clone()]);
        let ended = attempt(&home, &plan, glut::Cancel::default()).await;
        assert!(matches!(ended.outcome, Outcome::Unstarted));
        assert!(ended.said.contains("Documents"), "{}", ended.said);
        std::fs::remove_dir_all(home).unwrap();
    }

    /// Nor does a change of anything else of it take the link's folder for the plan's.
    #[test]
    fn a_changed_plan_keeps_its_folder_or_is_refused() {
        let home = home().real().unwrap();
        let (project, seen) = (home.join("project"), Seen::default());
        for made in [&project, &home.join("notes"), &home.join("Documents")] {
            std::fs::create_dir_all(made).unwrap();
        }
        let cwd = project.to_string_lossy().into_owned();
        let notes = home.join("notes").to_string_lossy().into_owned();
        let made = [
            "tests", "--every", "1h", "--cwd", &cwd, "--folder", &notes, "x",
        ];
        add_here(&home, add_args(&made), &seen).unwrap();
        let cheaper = || add_here(&home, add_args(&["tests", "--max-usd", "0.5"]), &seen);
        cheaper().unwrap();
        // Written another way it is the same.
        let again = ["tests", "--folder", "../notes"];
        add_here(&home, add_args(&again), &seen).unwrap();
        let kept = Schedules::load(&home).unwrap();
        assert_eq!(kept.get("tests").unwrap().folders.len(), 1);
        for (at, back) in [(&project, true), (&home.join("notes"), false)] {
            std::fs::remove_dir_all(at).unwrap();
            glut::own::link(home.join("Documents"), at).unwrap();
            let why = cheaper().unwrap_err();
            assert!(why.contains("Documents"), "{why}");
            if back {
                // There a link to a folder is one itself.
                let gone = if cfg!(windows) {
                    std::fs::remove_dir(at)
                } else {
                    std::fs::remove_file(at)
                };
                gone.unwrap();
                std::fs::create_dir_all(at).unwrap();
            }
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[tokio::test]
    async fn a_run_of_a_plan_whose_folder_is_gone_is_kept_as_unstarted() {
        let home = home();
        let seen = Seen::default();
        let folder = home.join("project").join("gone");
        std::fs::create_dir_all(&folder).unwrap();
        let cwd = folder.to_string_lossy().into_owned();
        add_here(
            &home,
            add_args(&["gone", "--every", "1h", "--cwd", &cwd, "x"]),
            &seen,
        )
        .unwrap();
        std::fs::remove_dir(&folder).unwrap();
        assert_eq!(run(&home, "gone", false, false).await, ExitCode::from(1));
        let runs = schedule::runs(&home, "gone");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].outcome, Outcome::Unstarted);
        assert!(runs[0].said.contains("gone"), "{}", runs[0].said);
        // One still running: the next skips, and says so.
        let lock = schedule::Lock::take(&home, "gone").unwrap();
        assert_eq!(run(&home, "gone", false, false).await, ExitCode::from(1));
        assert_eq!(schedule::runs(&home, "gone")[1].outcome, Outcome::Skipped);
        drop(lock);
        let _ = std::fs::remove_dir_all(home);
    }
}
