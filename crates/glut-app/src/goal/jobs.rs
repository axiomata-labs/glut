//! What Glut does itself for a goal, beside the surface: the folder kept as it was, a check proposed, the check run,
//! the critic asked. Each ends in a [`Did`] that goes back with the session's reports.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use glut::agents::Agent;
use glut::permissions::Mode;
use glut::tools::shell::went_on_as;
use glut::{Cancel, ChatModel as _, Event, EventSink, FinishReason, Prices, RunConfig, Usage};
use serde_json::json;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use super::guides::Guides;
use super::line::{Came, Checked, How, Judged, Turn};
use super::{Proposal, weaker, words};
use crate::btw::{self, Asked};
use crate::budget::{Budget, Spent};
use crate::session::{self, Engine, Parts, Report};
use crate::squad::Runs;

/// How long the check may run.
const CHECK_SECS: u64 = 600;
/// The most of what it printed that is kept: its end.
const MOST_PRINTED: usize = 64 * 1024;
/// How many steps the critic may take to look.
const CRITIC_STEPS: u32 = 60;
/// The role that judges.
const CRITIC: &str = "critic";
/// What the call for a check may write, its thinking among it, and how long the owner waits for it.
const PROPOSAL_TOKENS: u32 = 4_000;
const PROPOSAL_WAITS: std::time::Duration = std::time::Duration::from_secs(60);

/// What came of something Glut did for a goal.
#[derive(Debug)]
pub enum Did {
    /// A command that would show the goal, if there is one, and what asking for it cost.
    Proposed(Option<Proposal>, Usage, Option<Prices>),
    /// The owner's word on the card.
    Answered(glut::mcp::elicit::Reply),
    /// The run of the store that keeps the folder as it was; `None` where it could not be kept.
    Kept(Option<String>, Guides),
    Came(Came),
    /// It broke off.
    Broke(String),
}

/// Something under way for a goal: dropped, it is called off with all it started.
#[derive(Debug)]
pub struct Job([AbortHandle; 2]);

impl Job {
    /// Does `work` for the goal `mark` and tells `reports` what came of it. Inside a runtime.
    pub fn of(
        mark: u64,
        reports: mpsc::UnboundedSender<Report>,
        work: impl Future<Output = Did> + Send + 'static,
    ) -> Self {
        let work = tokio::spawn(work);
        let aborts = work.abort_handle();
        // One that panics still ends: the goal would wait for it for good.
        let told = tokio::spawn(async move {
            let did = match work.await {
                Ok(did) => did,
                Err(err) if err.is_cancelled() => return,
                Err(err) => Did::Broke(err.to_string()),
            };
            let _ = reports.send(Report::Goal(mark, Box::new(did)));
        });
        Job([aborts, told.abort_handle()])
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.0.iter().for_each(AbortHandle::abort);
    }
}

/// Keeps the folder of `parts` as it stands before anything is built, in a run `glut undo` passes over unless it is
/// named.
pub async fn keep(parts: Arc<Parts>) -> Did {
    let kept = tokio::task::spawn_blocking(move || {
        let guides = Guides::of(&parts.config.cwd);
        let Some(root) = parts.config.snapshots.clone() else {
            return (None, guides);
        };
        let when = std::time::SystemTime::now()
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .map_or(0, |since| since.as_millis());
        let run = format!("{}goal-{when}", glut::snapshot::BRANCH_RUN);
        let kept = glut::snapshot::keep_as(&root, &parts.config.cwd, &[], &run);
        (kept.ok(), guides)
    });
    let (run, guides) = kept.await.unwrap_or_default();
    Did::Kept(run, guides)
}

/// How the folder stands against the run that kept it: `None` where nobody kept count.
#[derive(Debug, Clone, Default)]
struct Stands {
    tree: String,
    /// Changed or gone, new, and all of them.
    changed: Vec<String>,
    added: Vec<String>,
    all: Vec<String>,
    /// Not everything a check goes by was looked at.
    cut: bool,
}

async fn stands(parts: &Parts, run: Option<&str>, guides: Option<Guides>) -> Option<Stands> {
    let (root, run) = (parts.config.snapshots.clone()?, run?.to_owned());
    let cwd = parts.config.cwd.clone();
    let looked = tokio::task::spawn_blocking(move || {
        let mut since = glut::snapshot::since(&root, &cwd, &run)?;
        // What git was told not to see.
        let mut cut = false;
        if let Some(before) = guides {
            let now = Guides::of(&cwd);
            cut = before.is_cut() || now.is_cut();
            let (changed, new) = before.against(&now);
            let hidden =
                |path: &String| !since.changed.contains(path) && !since.added.contains(path);
            let changed: Vec<_> = changed.into_iter().filter(hidden).collect();
            let new: Vec<_> = new.into_iter().filter(hidden).collect();
            since.changed.extend(changed);
            since.added.extend(new);
        }
        Ok::<_, String>((since, cut))
    });
    let (since, cut) = looked.await.ok()?.ok()?;
    let mut all = since.changed.clone();
    all.extend(since.added.iter().cloned());
    all.sort_unstable();
    Some(Stands {
        tree: since.tree,
        changed: since.changed,
        added: since.added,
        all,
        cut,
    })
}

/// Runs `command` in the session's own shell, held as the model's own are, and says what came of it. `run`: where the
/// folder was kept as the goal began, with the `guides` in it.
pub async fn check(parts: Arc<Parts>, command: String, run: Option<String>, guides: Guides) -> Did {
    // Before the check, which may write something itself: a coverage, a lock file.
    let stands = stands(&parts, run.as_deref(), Some(guides)).await;
    parts.tools.back_to_top();
    let id = format!("goal-{}", btw::number());
    let arguments = json!({"command": command, "timeout_secs": CHECK_SECS}).to_string();
    let shown = Shown::begins(&parts, id, "bash", &arguments);
    let began = parts.tools.jobs_started();
    let (ok, mut output) = parts.tools.call("bash", &arguments).await;
    // At its limit a command goes on in the background, and its call went well: a check has not passed by that. One
    // that only prints so has started nothing.
    let went_on = went_on_as(&output)
        .filter(|_| parts.tools.jobs_started() > began)
        .map(str::to_owned);
    if let Some(job) = &went_on {
        let ends = json!({"id": job}).to_string();
        parts.tools.call("kill_shell", &ends).await;
        output.push_str(&format!("\nstopped: it had not ended after {CHECK_SECS} s"));
    }
    if let Some(masks) = &parts.config.masks {
        output = masks.mask(&output, "goal check").text;
    }
    let from = output.ceil_char_boundary(output.len().saturating_sub(MOST_PRINTED));
    let output = output[from..].to_owned();
    let how = match (ok, went_on) {
        (_, Some(_)) => How::Broke,
        (true, None) => How::Passed,
        (false, None) => why_not(&output),
    };
    shown.ends(how == How::Passed, &output);
    let (weaker, blind) = match how {
        How::Passed => weaker_since(&parts, &command, run, stands.as_ref()).await,
        _ => (Vec::new(), false),
    };
    Did::Came(Came::Checked(Checked {
        how,
        output,
        tree: stands.map(|stands| stands.tree),
        weaker,
        blind,
    }))
}

/// How a command ended that did not go well, by the last line of what the shell answered.
fn why_not(output: &str) -> How {
    let last = output.trim_end().lines().next_back().unwrap_or_default();
    let code = last
        .strip_prefix("[exit code ")
        .and_then(|rest| rest.strip_suffix(']'));
    match code {
        // No such program, or none that may be started.
        Some("126" | "127") => How::Broke,
        _ if output.contains("CommandNotFoundException") => How::Broke,
        Some(_) if output.lines().any(lacks_a_tool) => How::Broke,
        Some(_) => How::Failed,
        None if last.starts_with("[killed by signal ") => How::Failed,
        None if last.starts_with("[timed out after ") => How::Broke,
        None => How::Refused,
    }
}

/// Whether a program says in `line` that the tool it should start is not there: `python3 -m pytest` where there is no
/// pytest, `cargo nextest` without it. A module of the project's own that is missing is the work.
fn lacks_a_tool(line: &str) -> bool {
    const TOOLS: [&str; 12] = [
        "pytest",
        "tox",
        "nox",
        "nose2",
        "mypy",
        "pyright",
        "ruff",
        "black",
        "flake8",
        "pylint",
        "coverage",
        "hypothesis",
    ];
    line.split_once(": No module named ")
        .is_some_and(|(_, name)| TOOLS.contains(&name.trim()))
        || line.contains("error: no such command: `")
}

/// What was changed of what `command` is made of, and whether nobody can say: no snapshots, a folder git could not
/// read whole, a change too large to look through. That must not pass for "nothing".
async fn weaker_since(
    parts: &Parts,
    command: &str,
    run: Option<String>,
    stands: Option<&Stands>,
) -> (Vec<String>, bool) {
    let (Some(root), Some(run), Some(stands)) = (parts.config.snapshots.clone(), run, stands)
    else {
        return (Vec::new(), true);
    };
    let (cwd, tree) = (parts.config.cwd.clone(), stands.tree.clone());
    // As the folder stood before the command ran: what it ran may have put back what it was to be seen by.
    let diff =
        tokio::task::spawn_blocking(move || glut::snapshot::diff_to(&root, &cwd, &run, &tree).ok());
    let diff = diff.await.ok().flatten().flatten();
    let whole = diff.is_some();
    let diff = diff.unwrap_or_default();
    let weaker = weaker::weaker(command, &stands.changed, &stands.added, &diff);
    (weaker, !whole || stands.cut)
}

/// A call of Glut's own as the surfaces show it. One that is called off is shown as that, never as at work for good.
struct Shown {
    sink: glut::SharedSink,
    id: String,
    name: &'static str,
    open: bool,
}

impl Shown {
    fn begins(parts: &Parts, id: String, name: &'static str, arguments: &str) -> Self {
        let mut sink = parts.sink.clone();
        sink.emit(Event::tool_call(0, &id, name, arguments));
        Shown {
            sink,
            id,
            name,
            open: true,
        }
    }

    fn ends(mut self, well: bool, output: &str) {
        self.says(well, output);
    }

    fn says(&mut self, well: bool, output: &str) {
        self.open = false;
        let result = Event::tool_result(0, &self.id, self.name, well, output);
        self.sink.emit(result);
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        if self.open {
            self.says(false, "stopped");
        }
    }
}

/// How the critic is asked.
pub struct Judges {
    pub parts: Arc<Parts>,
    /// The session's model, and the critic's own where the owner chose one for their team.
    pub engine: Engine,
    pub on: Option<Runs>,
    pub run: Option<String>,
    /// What it is told ([`words::judge`]).
    pub asks: String,
    pub budget: Option<Budget>,
    pub spent: Spent,
}

impl Judges {
    /// Has the critic read what was built, in a conversation of its own: it sees none of the session's, changes
    /// nothing, and its commands only read.
    pub async fn run(self) -> Did {
        Did::Came(match self.looks().await {
            Ok(judged) => Came::Judged(judged),
            Err(turn) => Came::NotJudged(turn),
        })
    }

    async fn looks(&self) -> Result<Judged, Turn> {
        let engine = self.engine().await.map_err(Turn::Failed)?;
        let agents = &self.parts.config.agents;
        let critic = agents.get(CRITIC).cloned();
        let critic = critic.ok_or_else(|| Turn::Failed(tr!(no_role, name = CRITIC, known = "")))?;
        let tools = self.tools(&critic).await.map_err(Turn::Failed)?;
        let config = self.config(&engine, &critic);
        let stands = stands(&self.parts, self.run.as_deref(), None).await;
        let files = stands.as_ref().map(|stands| &*stands.all);
        let asks = format!("{}\n\n{}", self.asks, words::changed(files));

        let id = format!("goal-{}", btw::number());
        let label = json!({"description": tr!(goal_judges), "prompt": asks, "agent": CRITIC});
        let shown = Shown::begins(&self.parts, id.clone(), "task", &label.to_string());
        let mut its = Within {
            sink: self.parts.sink.clone(),
            task: id,
            prices: engine.prices,
        };
        let came = says(&config, &engine, &tools, &asks, &mut its).await;
        let said = match &came {
            Ok((said, _)) => said.clone(),
            Err(turn) => format!("{turn:?}"),
        };
        shown.ends(came.is_ok(), &said);
        let (said, verdict) = came?;
        Ok(Judged {
            verdict,
            said,
            tree: stands.map(|stands| stands.tree),
        })
    }

    async fn engine(&self) -> Result<Engine, String> {
        let Some(on) = &self.on else {
            return Ok(self.engine.clone());
        };
        let effort = Some(self.engine.endpoint.effort);
        let made = session::engine(&self.parts, Some(&on.provider), Some(&on.model), effort).await;
        made.map(|(engine, _)| engine)
    }

    /// The critic's own tools: the files and a shell in the session's folder and those beside it, judged by its gate —
    /// no server, no plugin, no Keychain, nobody to write to.
    async fn tools(&self, critic: &Agent) -> Result<glut::Toolbox, String> {
        let parts = &self.parts;
        let gate = parts.tools.gate().ok_or("no gate judges its calls")?;
        let mut gate = gate.in_mode(Mode::Plan);
        gate.set_plans(false);
        gate.set_only_reading_commands(true);
        if let Some(rules) = &critic.tools {
            gate.narrow(format!("the role {CRITIC}"), rules.clone());
        }
        // No skills: they are the builder's.
        let (skills, mut sink) = (Arc::default(), parts.sink.clone());
        let tools = glut::setup::toolbox(
            &parts.config.cwd,
            &skills,
            gate,
            Vec::new(),
            parts.config.sandbox.clone().unwrap_or_default(),
            glut::setup::Extras::default(),
            &mut sink,
        );
        let tools = tools.await.map_err(|err| err.to_string())?;
        tools.keychain().set_session_open(false);
        for folder in parts.tools.folders().list() {
            // One that went meanwhile is none to read.
            let _ = tools.folders().add(folder);
        }
        Ok(tools)
    }

    /// Its run: the guides as the session read them when it began — a model may have changed the file since.
    fn config(&self, engine: &Engine, critic: &Agent) -> RunConfig {
        let mut config = engine.config(&self.parts);
        let guides = config.instructions.take().unwrap_or_default();
        config.instructions = Some(format!(
            "{guides}\n\n## Your role: {CRITIC}\n\n{}",
            critic.prompt
        ));
        config.max_turns = CRITIC_STEPS;
        config.subagents = false;
        config.glut_files = false;
        config.pane_tools = false;
        config.team_tools = false;
        config.todos = false;
        config.nudge = false;
        config.remind = false;
        config.counts_waiting = false;
        config.snapshots = None;
        config.journal = None;
        config.inbox = None;
        config.notes = None;
        crate::budget::tighten_run(
            &mut config.budget,
            self.budget,
            self.spent,
            None,
            engine.prices,
        );
        config
    }
}

/// The critic's words and its verdict: asked once more for one it left out.
async fn says(
    config: &RunConfig,
    engine: &Engine,
    tools: &glut::Toolbox,
    asks: &str,
    sink: &mut Within,
) -> Result<(String, Option<super::line::Verdict>), Turn> {
    let (model, cancel) = (engine.model.as_ref(), Cancel::new());
    let (outcome, conversation) =
        glut::run_continuing(config, model, tools, Vec::new(), asks, sink, &cancel).await;
    let said = answered(outcome)?;
    let verdict = words::verdict(&said);
    if verdict.is_some() {
        return Ok((said, verdict));
    }
    let again = words::ask_verdict();
    let (outcome, _) =
        glut::run_continuing(config, model, tools, conversation, &again, sink, &cancel).await;
    let word = answered(outcome)?;
    let verdict = words::verdict(&word);
    Ok((format!("{said}\n\n{word}"), verdict))
}

fn answered(outcome: glut::RunOutcome) -> Result<String, Turn> {
    match turn_of(outcome.reason, outcome.answer, false) {
        Turn::Answered(said) => Ok(said),
        // Without a word at its limit it said nothing clear either.
        turn => Err(turn),
    }
}

/// How a turn ended that ended for `why` with `answer`; `repeated`: its model sent the same calls again and again.
pub fn turn_of(why: FinishReason, answer: Option<String>, repeated: bool) -> Turn {
    match why {
        FinishReason::Answered => Turn::Answered(answer.unwrap_or_default()),
        FinishReason::MaxTurns | FinishReason::Timeout => Turn::Cut,
        FinishReason::Refused if repeated => Turn::Cut,
        FinishReason::Cancelled => Turn::Stopped,
        FinishReason::Budget => Turn::Spent,
        FinishReason::Refused | FinishReason::Failed => {
            Turn::Failed(session::reason(why).to_owned())
        }
    }
}

/// The critic's events as those of a subagent: the surfaces show and count them as such.
struct Within {
    sink: glut::SharedSink,
    task: String,
    prices: Option<Prices>,
}

impl EventSink for Within {
    fn emit(&mut self, mut event: Event) {
        // A run does not know what its model costs; it may be another than the session's.
        if let Event::Started { prices, .. } = &mut event {
            *prices = self.prices;
        }
        self.sink.emit(Event::Sub {
            depth: 1,
            task: Some(self.task.clone()),
            event: Box::new(event),
        });
    }
}

/// How a check is asked for.
const ASKS: &str = "[Glut asks, not the owner. The owner sets the goal below; you will work towards it, and after \
                    each of your turns Glut runs one command itself to see whether it is reached. Name that command: \
                    one line, run in the working folder, that ends with exit code 0 once the goal is reached and with \
                    another one before. Where the owner names a command for it, take that, letter by letter. Else \
                    take what the project has — its tests, its linter, its build — by what you \
                    know of it and by the files listed; make up none that is not there, and \
                    use no tool that is not installed. A plain command line: no \
                    subshell, no loop, no substitution. It must end by itself, ask nothing, and change nothing that \
                    is anybody's work. Call no tool and do not begin the work. Write \
                    exactly two lines and nothing else:\n\
                    COMMAND: <the command, or NONE where none can show it>\n\
                    SHOWS: goal, where its passing alone proves the whole goal; part, where it could pass without \
                    it]";

/// A command that would show the goal `text` is reached, by the session's own model; `failed`: one that could not run,
/// and what came of it.
pub async fn propose(
    asked: Asked,
    text: String,
    cwd: PathBuf,
    failed: Option<(String, String)>,
) -> Did {
    let looked = tokio::task::spawn_blocking(move || (files_in(&cwd), lacking(&cwd)));
    let (listed, lacking) = looked.await.unwrap_or_default();
    let mut ask = format!(
        "{ASKS}\n\n{}\n\n{}",
        crate::squad::words::quoted("goal", &text),
        crate::squad::words::quoted("files", &listed.join("\n"))
    );
    if !lacking.is_empty() {
        ask.push_str("\n\n");
        ask.push_str(&crate::squad::words::quoted("not_installed_here", &lacking));
    }
    if let Some((command, output)) = failed {
        ask.push_str("\n\n");
        ask.push_str(&words::not_this(&command, &output));
    }
    let (messages, tools) = btw::sent(&asked, ask);
    let call = asked
        .model
        .complete(&messages, &tools, Some(PROPOSAL_TOKENS));
    let Ok(Ok(reply)) = tokio::time::timeout(PROPOSAL_WAITS, call).await else {
        return Did::Proposed(None, Usage::default(), None);
    };
    let words = reply.message.content.as_deref().unwrap_or_default();
    Did::Proposed(Proposal::read(words), reply.usage, asked.prices)
}

/// The usual tools a check begins with that this computer has not: a model names them all the same, and the owner would
/// be asked for nothing.
fn lacking(cwd: &Path) -> String {
    const USUAL: [&str; 24] = [
        "python", "python3", "pytest", "uv", "tox", "node", "npm", "npx", "pnpm", "yarn", "bun",
        "deno", "cargo", "make", "just", "go", "ruby", "bundle", "php", "composer", "mvn",
        "gradle", "dotnet", "swift",
    ];
    // One the project brings, on the `PATH` of whoever began Glut, no program of Glut's own is ever taken from.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let brought = |name: &str| std::env::split_paths(&path).any(|dir| dir.join(name).is_file());
    let lacks = |name: &&str| glut::programs::find(name, cwd).is_none() && !brought(name);
    let lacking: Vec<&str> = USUAL.into_iter().filter(lacks).collect();
    lacking.join(" ")
}

/// What lies in `cwd` itself, by name.
fn files_in(cwd: &Path) -> Vec<String> {
    const MOST: usize = 80;
    let Ok(entries) = std::fs::read_dir(cwd) else {
        return Vec::new();
    };
    let named = entries.flatten().map(|entry| {
        let folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        let name = entry.file_name().to_string_lossy().into_owned();
        if folder { format!("{name}/") } else { name }
    });
    let mut named: Vec<String> = named.collect();
    named.sort_unstable();
    named.truncate(MOST);
    named
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_a_command_failed_is_read_from_its_last_line() {
        for (output, how) in [
            ("error: 2 failed\n[exit code 1]", How::Failed),
            ("error: mak: command not found\n[exit code 127]", How::Broke),
            ("error: x\n[killed by signal 9]", How::Failed),
            (
                "error: x\n[timed out after 600 s; the command …]",
                How::Broke,
            ),
            ("error: not permitted: the owner said no", How::Refused),
            ("error: could not start /bin/zsh: gone", How::Refused),
            (
                "error: /usr/bin/python3: No module named pytest\n[exit code 1]",
                How::Broke,
            ),
            (
                "error: /usr/bin/python3: No module named shop.cli\n[exit code 1]",
                How::Failed,
            ),
            (
                "error: error: no such command: `nextest`\n\nhelp: x\n[exit code 101]",
                How::Broke,
            ),
            // What the command printed itself says nothing.
            ("error: [exit code 127]\nx\n[exit code 2]", How::Failed),
        ] {
            assert_eq!(why_not(output), how, "{output}");
        }
    }

    #[test]
    fn a_tool_that_is_there_is_not_named_as_missing() {
        let lacking = lacking(&std::env::temp_dir());
        let is_named = |name: &str| lacking.split(' ').any(|word| word == name);
        // Cargo runs this test.
        assert!(!is_named("cargo"), "{lacking}");
    }

    #[test]
    fn a_turn_at_its_limit_is_a_round_and_one_that_failed_is_none() {
        let turn = |why, repeated| turn_of(why, Some("x".into()), repeated);
        assert_eq!(turn(FinishReason::MaxTurns, false), Turn::Cut);
        assert_eq!(turn(FinishReason::Refused, true), Turn::Cut);
        assert!(matches!(
            turn(FinishReason::Refused, false),
            Turn::Failed(_)
        ));
        assert_eq!(turn(FinishReason::Cancelled, false), Turn::Stopped);
        assert_eq!(turn(FinishReason::Budget, false), Turn::Spent);
    }
}
