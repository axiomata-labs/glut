//! The harness's own settings files (P4, P5): `~/.glut/settings.json` (the owner's),
//! `<project>/.glut/settings.json` and `<project>/.glut/settings.local.json`.
//!
//! A project may always make a run stricter: its `deny` and `ask` rules count in every folder. What would loosen it —
//! its `allow` rules — counts only in a folder the owner trusted once (`~/.glut/trusted.json`), and its mode never
//! lets through more than the owner's own (security review of HS3a, 2026-10-13).

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Mode, Rule, RuleSet};
use crate::ambient::HOME;
use crate::config::{Compaction, Effort, MIN_CONTEXT_WINDOW, Prices, RefusalLimits};
use crate::error::HarnessError;
use crate::hooks::{Hooks, HooksSection};
use crate::paths::Real as _;

/// The folder of the owner's settings, below the home folder.
pub const USER_DIR: &str = ".glut";
/// The owner's hooks file Glut may write (TUI T37b), below [`USER_DIR`].
pub const HOOKS_FILE: &str = "hooks.json";
/// The folder of a project's settings, below the project.
pub const PROJECT_DIR: &str = ".glut";
const SETTINGS_FILE: &str = "settings.json";
const LOCAL_SETTINGS_FILE: &str = "settings.local.json";
const TRUST_FILE: &str = "trusted.json";
/// A settings file larger than this is no settings file.
const MAX_SETTINGS_BYTES: u64 = 256 * 1024;
/// Rules one file may hold: enough for any real list, a stop for a file that would make every call slow to judge.
const MAX_RULES: usize = 1_000;
/// Overrides the harness's home folder — the `AXIOMATA_HOME` pattern of the repo (AGENTS.md), so a test or an
/// embedder runs against its own `~/.glut` and never reads the owner's settings or starts the owner's MCP servers.
const HOME_ENV: &str = "GLUT_HOME";

/// The harness's home folder: `$GLUT_HOME` when set, else the user's ([`HOME`]).
///
/// # Errors
///
/// [`HarnessError::Settings`] when neither variable holds an absolute path — everything below this folder
/// (`settings.json`, `trusted.json`, `mcp.json`, `skills/`) would otherwise silently resolve somewhere else — and on
/// Windows where the folder `.glut` in it is somebody else's.
pub fn home_dir() -> Result<PathBuf, HarnessError> {
    let home = home_from_env(std::env::var_os(HOME_ENV), std::env::var_os(HOME))?;
    #[cfg(windows)]
    close_once(&home)?;
    Ok(home)
}

/// Closes the folder `.glut` in `home` to others where it is there already, once while Glut runs: on a drive's top
/// Windows lets every user of the machine write into a folder, and what lies in this one is run and obeyed.
#[cfg(windows)]
fn close_once(home: &Path) -> Result<(), HarnessError> {
    static CLOSED: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    let dir = home.join(USER_DIR);
    // A command in the sandbox may not even look at it; one made later is looked at then, whoever made it.
    if std::env::var_os(crate::tools::shell::SANDBOXED_ENV).is_some() || !dir.is_dir() {
        return Ok(());
    }
    let close = || crate::own::make_dir_closed(&dir).map_err(|err| err.to_string());
    let closed = CLOSED.get_or_init(close);
    closed.clone().map_err(|reason| HarnessError::Settings {
        path: dir.display().to_string(),
        reason: format!("cannot be kept from the other users of this machine: {reason}"),
    })
}

/// The user's own home folder beside Glut's `glut_home`: `$HOME` where `GLUT_HOME` moves Glut's folder elsewhere,
/// else `glut_home` itself. A `~` the owner writes, the caches a command writes and the places whose files run as
/// programs are the user's, wherever Glut keeps its own `.glut`.
pub fn user_home_beside(glut_home: &Path) -> PathBuf {
    // Only Glut's own moved home has a user's home beside it: a home a caller names otherwise (an embedder's, a
    // test's) is left as it is.
    if home_dir().ok().as_deref() != Some(glut_home) {
        return glut_home.to_path_buf();
    }
    user_home_from_env(
        std::env::var_os(HOME_ENV),
        std::env::var_os(HOME),
        glut_home,
    )
}

/// [`user_home_beside`] with the environment values handed in, testable without touching the environment.
fn user_home_from_env(
    glut_home_env: Option<OsString>,
    home_env: Option<OsString>,
    glut_home: &Path,
) -> PathBuf {
    let moved = glut_home_env.is_some_and(|value| !value.is_empty());
    match home_env
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
    {
        Some(home) if moved => home,
        _ => glut_home.to_path_buf(),
    }
}

/// [`home_dir`] with the two environment values handed in, so the resolution is testable without touching the
/// environment. An empty variable (`GLUT_HOME=`) counts as unset — a script that exports an empty override must
/// not point every run at `""` below the drive root.
fn home_from_env(
    glut_home: Option<OsString>,
    home: Option<OsString>,
) -> Result<PathBuf, HarnessError> {
    let folder = |value: Option<OsString>| -> Option<PathBuf> {
        let path = PathBuf::from(value?);
        (!path.as_os_str().is_empty()).then_some(path)
    };
    let (name, found) = match folder(glut_home) {
        Some(path) => (HOME_ENV, Some(path)),
        None => (HOME, folder(home)),
    };
    match found {
        Some(path) if path.is_absolute() => Ok(path),
        _ => Err(HarnessError::Settings {
            path: name.to_owned(),
            reason: "is not set to an absolute folder".to_owned(),
        }),
    }
}

// Unknown fields are refused: a misspelled `"denny"` would otherwise drop a deny list without a word.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    permissions: Permissions,
    #[serde(default)]
    sandbox: Option<SandboxSection>,
    /// Hooks in Claude's shape (HS7): a project's are parsed here too — a settings file holding hooks must
    /// not fail the load — but only the owner's ever run (B1, `load`).
    #[serde(default)]
    hooks: HooksSection,
    /// How hard the model reasons (Glut effort, E1); the owner's file only — a project's costs no more than the
    /// owner chose.
    #[serde(default)]
    effort: Option<String>,
    /// When refusals end a run (Glut robust, #112); the owner's file only — a project could otherwise lift them.
    #[serde(default)]
    refusals: Option<RefusalsSection>,
    /// Whether a run compacts itself near the limit (#111, K6): `{"auto": false}` turns it off. The owner's only.
    #[serde(default)]
    compact: Option<CompactSection>,
    /// The models' context windows in tokens (#111, K2), for a provider whose model list says none:
    /// `{"gemma4:12b": 32768}`. The owner's only.
    #[serde(default, rename = "contextWindow")]
    context_window: HashMap<String, u32>,
    /// What the models cost, for a budget in money (C6):
    /// `{"deepseek/deepseek-v4.1-flash": {"input_per_m": 0.1, "output_per_m": 0.4}}`. The owner's only.
    #[serde(default)]
    prices: HashMap<String, Prices>,
    /// How many subagents of one reply run at once (TUI T40): `{"parallel": 3}`. The owner's only.
    #[serde(default)]
    subagents: Option<SubagentsSection>,
    /// From which size a project's guide is pointed out as too large (TUI T42): `{"warnAt": 8}` in KB. The owner's
    /// only.
    #[serde(default)]
    guide: Option<GuideSection>,
    /// When the terminal UI tells the owner a turn ended or asks (TUI T53): `{"when": "asks", "after": 20}`. The
    /// owner's only.
    #[serde(default)]
    notify: Option<NotifySection>,
    /// Where a loop of the terminal UI ends by itself (TUI T60a): `{"rounds": 50, "maxUsd": 5}`. The owner's only.
    #[serde(default, rename = "loop")]
    loops: Option<LoopSection>,
    /// Whether a run asks its model once to go on when it ends with its list open (T73): `false` turns it off. The
    /// owner's only.
    #[serde(default)]
    nudge: Option<bool>,
    /// Whether the terminal UI looks once a day for a newer Glut (#159); the owner's only.
    #[serde(default, rename = "updateCheck")]
    update_check: Option<bool>,
    /// Whether the language servers serve the runs (T62): an edit's errors and the `lsp` tool; `false` turns both
    /// off. The owner's only.
    #[serde(default)]
    lsp: Option<bool>,
    /// The most model turns a run takes (T73b), else 100. The owner's only.
    #[serde(default, rename = "maxTurns")]
    max_turns: Option<u32>,
}

/// The `loop` section (TUI T60a): the second source after what `/loop rounds` and `/loop budget` kept.
#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoopSection {
    /// The most rounds one loop runs.
    #[serde(default)]
    pub rounds: Option<u32>,
    /// The most a loop's session may cost in USD, counted where its model's prices are known.
    #[serde(default, rename = "maxUsd")]
    pub max_usd: Option<f64>,
    /// The most tokens a loop on a subscription may use (PV4): input less cache reads, plus output.
    #[serde(default, rename = "maxTokens")]
    pub max_tokens: Option<u64>,
}

/// The most rounds `loop.rounds` may say.
pub const MAX_LOOP_ROUNDS: u32 = 1000;

/// The most tokens `loop.maxTokens` may say.
pub const MAX_LOOP_TOKENS: u64 = 1_000_000_000;

/// The `notify` section (TUI T53): the second source after what `/notify` kept.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotifySection {
    #[serde(default)]
    pub when: Option<NotifyWhen>,
    /// The seconds a turn must have run before its end is told.
    #[serde(default)]
    pub after: Option<u32>,
}

/// When the terminal UI tells the owner (TUI T53).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotifyWhen {
    /// A turn's end and an ask, through the terminal.
    On,
    /// Only an ask.
    Asks,
    /// Never.
    Off,
    /// As `on`, through macOS's own notifications instead of the terminal's (never over SSH).
    System,
}

/// The most seconds `notify.after` may say: an hour.
pub const MAX_NOTIFY_AFTER: u32 = 3600;

/// The `guide` section (TUI T42).
#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuideSection {
    #[serde(default, rename = "warnAt")]
    pub warn_at: Option<u32>,
}

/// The `subagents` section (TUI T40).
#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubagentsSection {
    #[serde(default)]
    pub parallel: Option<u32>,
}

/// The `compact` section (#111, K6).
#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompactSection {
    #[serde(default)]
    pub auto: Option<bool>,
}

/// The `refusals` section (#112, R6): `{"repeat": 3, "total": 15}`, either may be left out.
#[derive(Debug, Default, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefusalsSection {
    #[serde(default)]
    pub repeat: Option<u32>,
    #[serde(default)]
    pub total: Option<u32>,
}

impl RefusalsSection {
    /// The limits this section sets over the defaults.
    ///
    /// # Errors
    ///
    /// A message when `repeat` is below 2 (the warning would never come) or `total` below `repeat`.
    pub fn limits(self) -> Result<RefusalLimits, String> {
        let limits = RefusalLimits {
            repeat: self.repeat.unwrap_or(RefusalLimits::DEFAULT.repeat),
            total: self.total.unwrap_or(RefusalLimits::DEFAULT.total),
        };
        if limits.repeat < 2 {
            return Err(format!("refusals.repeat is {}, at least 2", limits.repeat));
        }
        if limits.total < limits.repeat {
            return Err(format!(
                "refusals.total ({}) is below refusals.repeat ({})",
                limits.total, limits.repeat
            ));
        }
        Ok(limits)
    }
}

/// The `sandbox` section of one settings file (HS3b), as written: paths are still text, `~/…` or relative.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SandboxSection {
    /// `enabled`: whether commands run in the sandbox.
    #[serde(default)]
    pub enabled: Option<bool>,
    /// `allowWrite`: extra places a command may write.
    #[serde(default)]
    pub allow_write: Vec<String>,
    /// `denyRead`: extra places no command reads.
    #[serde(default)]
    pub deny_read: Vec<String>,
    /// `allowLocalBinding`: commands may listen on and connect to anything on localhost (a dev server, a test's own
    /// socket) — which also opens every local service to them.
    #[serde(default)]
    pub allow_local_binding: Option<bool>,
}

/// What the settings say about the sandbox. Writable places and switching it off are the owner's alone (their own
/// settings file); a project may only add secrets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxSettings {
    /// Commands run in the sandbox (where the system has one).
    pub enabled: bool,
    /// Extra places a command may write, resolved.
    pub allow_write: Vec<PathBuf>,
    /// Extra places no command reads, resolved.
    pub deny_read: Vec<PathBuf>,
    /// Localhost is open to commands beyond the proxy (see [`SandboxSection::allow_local_binding`]).
    pub allow_local_binding: bool,
}

impl Default for SandboxSettings {
    fn default() -> Self {
        SandboxSettings {
            enabled: true,
            allow_write: Vec::new(),
            deny_read: Vec::new(),
            allow_local_binding: false,
        }
    }
}

/// A path from a settings file: `~/…` below the user's home folder (`home`, see [`user_home_beside`]), a relative one
/// below `base`.
fn settings_path(text: &str, home: &Path, base: &Path) -> PathBuf {
    match text.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None if text == "~" => home.to_path_buf(),
        None => base.join(text),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Permissions {
    #[serde(default)]
    allow: Vec<String>,
    #[serde(default)]
    ask: Vec<String>,
    #[serde(default)]
    deny: Vec<String>,
    #[serde(default)]
    default_mode: Option<String>,
}

/// What one settings file says.
#[derive(Debug, Default)]
pub struct Settings {
    pub rules: RuleSet,
    pub mode: Option<Mode>,
    /// The `sandbox` section, as written.
    pub sandbox: SandboxSection,
    /// The compiled hooks (HS7); empty when the file has none.
    pub hooks: Hooks,
    /// The `effort` as written: [`load`] reads the owner's and leaves a project's unread, so a typo there stops nothing.
    pub effort: Option<String>,
    /// The `refusals` section as written; like `effort`, only the owner's is read.
    pub refusals: Option<RefusalsSection>,
    /// The `compact` section as written; only the owner's is read.
    pub compact: Option<CompactSection>,
    /// `contextWindow` as written; only the owner's is read.
    pub context_window: HashMap<String, u32>,
    /// `prices` as written; only the owner's is read.
    pub prices: HashMap<String, Prices>,
    /// The `subagents` section as written; only the owner's is read.
    pub subagents: Option<SubagentsSection>,
    /// The `guide` section as written; only the owner's is read.
    pub guide: Option<GuideSection>,
    /// The `notify` section as written (TUI T53); only the owner's is read.
    pub notify: Option<NotifySection>,
    /// The `loop` section as written (TUI T60a); only the owner's is read.
    pub loops: Option<LoopSection>,
    /// `nudge` as written (T73); only the owner's is read.
    pub nudge: Option<bool>,
    /// `updateCheck` as written (#159); only the owner's is read.
    pub update_check: Option<bool>,
    /// `lsp` as written (T62); only the owner's is read.
    pub lsp: Option<bool>,
    /// `maxTurns` as written (T73b); only the owner's is read.
    pub max_turns: Option<u32>,
}

/// Reads one settings file; a missing file says nothing.
///
/// # Errors
///
/// [`HarnessError::Settings`] for a file that cannot be read, is too large, is no JSON of the expected shape, or holds
/// a rule or mode that does not parse — a broken deny list must stop the run, not be skipped (P4).
pub fn read(path: &Path) -> Result<Settings, HarnessError> {
    let fail = |reason: String| HarnessError::Settings {
        path: path.display().to_string(),
        reason,
    };
    let Some(text) = read_capped(path)? else {
        return Ok(Settings::default());
    };
    let file: File = serde_json::from_str(&text).map_err(|err| fail(err.to_string()))?;
    settings_of(file, &fail)
}

/// The owner's `~/.glut/hooks.json` (TUI T37b): hooks in Claude's shape (`{"hooks": {…}}`) in a file Glut may write —
/// `make-hook` does, never the owner's hand-written `settings.json`. A missing file has none.
///
/// # Errors
///
/// A file that cannot be read, is no hooks file, or holds a hook that does not compile — like a broken `settings.json`.
pub fn read_hooks(path: &Path) -> Result<Hooks, HarnessError> {
    let fail = |reason: String| HarnessError::Settings {
        path: path.display().to_string(),
        reason,
    };
    let Some(text) = read_capped(path)? else {
        return Ok(Hooks::default());
    };
    let file: HooksFile = serde_json::from_str(&text).map_err(|err| fail(err.to_string()))?;
    Hooks::compile(&file.hooks).map_err(|reason| fail(format!("hooks: {reason}")))
}

/// Whether `text` is a `hooks.json` Glut would run (TUI T37b, before `glut_file` writes it).
///
/// # Errors
///
/// Why it would stop the run: no hooks file, a hook that does not compile.
pub fn check_hooks(text: &str) -> Result<(), String> {
    let file: HooksFile = serde_json::from_str(text).map_err(|err| err.to_string())?;
    Hooks::compile(&file.hooks).map(|_| ())
}

/// `hooks.json` as written: nothing but its hooks.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct HooksFile {
    #[serde(default)]
    hooks: HooksSection,
}

/// A settings-like file's text, at most [`MAX_SETTINGS_BYTES`]; `None` when there is none.
fn read_capped(path: &Path) -> Result<Option<String>, HarnessError> {
    let fail = |reason: String| HarnessError::Settings {
        path: path.display().to_string(),
        reason,
    };
    use std::io::Read as _;
    let file = match crate::own::open_to_look(path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(fail(err.to_string())),
    };
    // Opened once and checked on the open file: a FIFO or a file swapped in between is not read.
    if !file
        .metadata()
        .map_err(|err| fail(err.to_string()))?
        .is_file()
    {
        return Err(fail("not a regular file".into()));
    }
    let mut text = String::new();
    file.take(MAX_SETTINGS_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|err| fail(err.to_string()))?;
    if text.len() as u64 > MAX_SETTINGS_BYTES {
        return Err(fail(format!("larger than {MAX_SETTINGS_BYTES} bytes")));
    }
    Ok(Some(text))
}

/// A settings file's fields, checked: its rules parsed, its mode known, its hooks compiled.
fn settings_of(
    file: File,
    fail: &dyn Fn(String) -> HarnessError,
) -> Result<Settings, HarnessError> {
    let count =
        file.permissions.allow.len() + file.permissions.ask.len() + file.permissions.deny.len();
    if count > MAX_RULES {
        return Err(fail(format!("{count} rules, more than {MAX_RULES}")));
    }
    let parse = |list: Vec<String>| -> Result<Vec<Rule>, HarnessError> {
        list.iter()
            .map(|text| Rule::parse(text).map_err(fail))
            .collect()
    };
    let mode = match file.permissions.default_mode {
        None => None,
        Some(text) => {
            Some(Mode::parse(&text).ok_or_else(|| fail(format!("unknown defaultMode {text:?}")))?)
        }
    };
    let hooks = Hooks::compile(&file.hooks).map_err(|reason| fail(format!("hooks: {reason}")))?;
    Ok(Settings {
        rules: RuleSet {
            allow: parse(file.permissions.allow)?,
            ask: parse(file.permissions.ask)?,
            deny: parse(file.permissions.deny)?,
        },
        mode,
        sandbox: file.sandbox.unwrap_or_default(),
        hooks,
        effort: file.effort,
        refusals: file.refusals,
        compact: file.compact,
        context_window: file.context_window,
        prices: file.prices,
        subagents: file.subagents,
        guide: file.guide,
        notify: file.notify,
        loops: file.loops,
        nudge: file.nudge,
        update_check: file.update_check,
        lsp: file.lsp,
        max_turns: file.max_turns,
    })
}

/// Everything the settings files of a run say.
#[derive(Debug, Default)]
pub struct Loaded {
    pub rules: RuleSet,
    /// The mode the files name: the owner's, or a project's where it is no looser.
    pub mode: Option<Mode>,
    /// The project has allow rules or a mode of its own that were left out because the folder is not trusted.
    pub untrusted_project: bool,
    pub sandbox: SandboxSettings,
    /// The owner's hooks (HS7, B1) — the only ones that ever run.
    pub hooks: Hooks,
    /// The project has hooks of its own; they were parsed but not taken over (B1).
    pub project_hooks_skipped: bool,
    /// The owner's `effort`; a project's is left out unread — it would spend the owner's money.
    pub effort: Option<Effort>,
    /// The owner's refusal limits, else the defaults (#112).
    pub refusals: RefusalLimits,
    /// Whether runs compact themselves (#111, K6): the owner's `compact.auto`, else on.
    pub compact_auto: bool,
    /// The owner's context windows by model id (#111, K2).
    pub context_windows: HashMap<String, u32>,
    /// The owner's prices by model id (C6).
    pub prices: HashMap<String, Prices>,
    /// How many subagents of one reply run at once (T40): the owner's `subagents.parallel`, else the default.
    pub parallel_subagents: u32,
    /// From how many bytes a project's guide is pointed out as too large (T42): the owner's `guide.warnAt` in KB,
    /// else the default.
    pub guide_warn_bytes: u64,
    /// The owner's `notify` section (TUI T53).
    pub notify: NotifySection,
    /// The owner's `loop` section (TUI T60a).
    pub loops: LoopSection,
    /// Whether runs ask their model once to go on (T73): the owner's `nudge`, else on.
    pub nudge: bool,
    /// Whether the terminal UI looks once a day for a newer Glut (#159): the owner's `updateCheck`, else on.
    pub update_check: bool,
    /// Whether the language servers serve the runs (T62): the owner's `lsp`, else on.
    pub lsp: bool,
    /// The owner's `maxTurns` (T73b); `None`: the default.
    pub max_turns: Option<u32>,
}

impl Loaded {
    /// The run's compaction for `model`: the owner's switch and the window the settings name for it.
    pub fn compaction(&self, model: &str) -> Compaction {
        Compaction {
            auto: self.compact_auto,
            context_window: self.context_windows.get(model).copied(),
        }
    }
}

/// The project's settings files.
pub fn project_files(project: &Path) -> [PathBuf; 2] {
    let dir = project.join(PROJECT_DIR);
    [dir.join(SETTINGS_FILE), dir.join(LOCAL_SETTINGS_FILE)]
}

/// Whether the project has settings files of its own.
pub fn project_has_settings(project: &Path) -> bool {
    project_files(project)
        .iter()
        .any(|file| file.look().is_some_and(|meta| meta.is_file()))
}

/// What the project's files would add if the folder were trusted: their allow rules and mode, for the trust prompt.
///
/// # Errors
///
/// Whatever [`read`] refuses.
pub fn project_summary(project: &Path) -> Result<(Vec<String>, Option<Mode>), HarnessError> {
    let mut allow = Vec::new();
    let mut mode = None;
    for file in project_files(project) {
        let settings = read(&file)?;
        allow.extend(
            settings
                .rules
                .allow
                .iter()
                .map(|rule| rule.text().to_owned()),
        );
        mode = settings.mode.or(mode);
    }
    Ok((allow, mode))
}

/// Reads the owner's settings below `home` and the project's: its deny and ask rules always, its allow rules and mode
/// only if `trusted`, and its mode only where it is no looser than the owner's (or the default).
///
/// # Errors
///
/// Whatever [`read`] refuses.
pub fn load(home: &Path, project: &Path, trusted: bool) -> Result<Loaded, HarnessError> {
    let owners = home.join(USER_DIR).join(SETTINGS_FILE);
    let user = read(&owners)?;
    let effort = user
        .effort
        .as_deref()
        .map(Effort::parse_or_explain)
        .transpose()
        .map_err(|reason| HarnessError::Settings {
            path: owners.display().to_string(),
            reason,
        })?;
    let refusals = user
        .refusals
        .unwrap_or_default()
        .limits()
        .map_err(|reason| HarnessError::Settings {
            path: owners.display().to_string(),
            reason,
        })?;
    if let Some((model, tokens)) = user
        .context_window
        .iter()
        .find(|(_, tokens)| **tokens < MIN_CONTEXT_WINDOW)
    {
        return Err(HarnessError::Settings {
            path: owners.display().to_string(),
            reason: format!("contextWindow of {model} is {tokens}, at least {MIN_CONTEXT_WINDOW}"),
        });
    }
    if let Some((model, _)) = user.prices.iter().find(|(_, prices)| !prices.valid()) {
        return Err(HarnessError::Settings {
            path: owners.display().to_string(),
            reason: format!(
                "prices of {model} must be finite, non-negative USD per million tokens"
            ),
        });
    }
    let parallel_subagents = match user.subagents.and_then(|section| section.parallel) {
        None => crate::config::DEFAULT_PARALLEL_SUBAGENTS,
        Some(parallel @ 1..=crate::config::MAX_PARALLEL_SUBAGENTS) => parallel,
        Some(parallel) => {
            return Err(HarnessError::Settings {
                path: owners.display().to_string(),
                reason: format!(
                    "subagents.parallel is {parallel}, from 1 to {}",
                    crate::config::MAX_PARALLEL_SUBAGENTS
                ),
            });
        }
    };
    let guide_warn_kb = match user.guide.and_then(|section| section.warn_at) {
        None => crate::config::DEFAULT_GUIDE_WARN_KB,
        Some(kb @ 1..=crate::config::MAX_GUIDE_WARN_KB) => kb,
        Some(kb) => {
            return Err(HarnessError::Settings {
                path: owners.display().to_string(),
                reason: format!(
                    "guide.warnAt is {kb}, from 1 to {} (KB)",
                    crate::config::MAX_GUIDE_WARN_KB
                ),
            });
        }
    };
    let notify = user.notify.unwrap_or_default();
    if let Some(after) = notify.after.filter(|after| *after > MAX_NOTIFY_AFTER) {
        return Err(HarnessError::Settings {
            path: owners.display().to_string(),
            reason: format!("notify.after is {after}, from 0 to {MAX_NOTIFY_AFTER} (seconds)"),
        });
    }
    let loops = user.loops.unwrap_or_default();
    if let Some(rounds) = loops
        .rounds
        .filter(|rounds| !(1..=MAX_LOOP_ROUNDS).contains(rounds))
    {
        return Err(HarnessError::Settings {
            path: owners.display().to_string(),
            reason: format!("loop.rounds is {rounds}, from 1 to {MAX_LOOP_ROUNDS}"),
        });
    }
    if let Some(turns) = user
        .max_turns
        .filter(|turns| !(1..=crate::config::MOST_TURNS).contains(turns))
    {
        return Err(HarnessError::Settings {
            path: owners.display().to_string(),
            reason: format!(
                "maxTurns is {turns}, from 1 to {}",
                crate::config::MOST_TURNS
            ),
        });
    }
    if let Some(usd) = loops.max_usd.filter(|usd| !usd.is_finite() || *usd <= 0.0) {
        return Err(HarnessError::Settings {
            path: owners.display().to_string(),
            reason: format!("loop.maxUsd is {usd}, a positive amount in USD"),
        });
    }
    if let Some(tokens) = loops
        .max_tokens
        .filter(|tokens| !(1..=MAX_LOOP_TOKENS).contains(tokens))
    {
        return Err(HarnessError::Settings {
            path: owners.display().to_string(),
            reason: format!("loop.maxTokens is {tokens}, from 1 to {MAX_LOOP_TOKENS}"),
        });
    }
    let ceiling = user.mode.unwrap_or_default().looseness();
    let owner = &user.sandbox;
    // A `~` in a path is the user's home, also where Glut's own is moved (`GLUT_HOME`); a relative one is Glut's.
    let users = user_home_beside(home);
    let mut sandbox = SandboxSettings {
        enabled: owner.enabled.unwrap_or(true),
        allow_write: owner
            .allow_write
            .iter()
            .map(|path| settings_path(path, &users, home))
            .collect(),
        deny_read: owner
            .deny_read
            .iter()
            .map(|path| settings_path(path, &users, home))
            .collect(),
        allow_local_binding: owner.allow_local_binding.unwrap_or(false),
    };
    let mut loaded = Loaded {
        mode: user.mode,
        rules: user.rules,
        untrusted_project: false,
        sandbox: SandboxSettings::default(),
        hooks: {
            // T37b: the hooks of the owner's `hooks.json` run beside those of `settings.json`.
            let mut hooks = user.hooks;
            hooks.extend(read_hooks(&home.join(USER_DIR).join(HOOKS_FILE))?);
            hooks
        },
        project_hooks_skipped: false,
        effort,
        refusals,
        compact_auto: user
            .compact
            .and_then(|section| section.auto)
            .unwrap_or(true),
        nudge: user.nudge.unwrap_or(true),
        update_check: user.update_check.unwrap_or(true),
        lsp: user.lsp.unwrap_or(true),
        max_turns: user.max_turns,
        context_windows: user.context_window,
        prices: user.prices,
        parallel_subagents,
        guide_warn_bytes: u64::from(guide_warn_kb) * 1024,
        notify,
        loops,
    };
    for file in project_files(project) {
        let settings = read(&file)?;
        // HS7, B1: a project's hooks are parsed (above) but never run — nothing a stored file says may start
        // a process. The caller is told and puts a note where a person will see it.
        loaded.project_hooks_skipped |= !settings.hooks.is_empty();
        // A project may keep more secret; it may not open places to write, localhost, or switch the sandbox off.
        sandbox.deny_read.extend(
            settings
                .sandbox
                .deny_read
                .iter()
                .map(|path| settings_path(path, &users, project)),
        );
        loaded.rules.deny.extend(settings.rules.deny);
        loaded.rules.ask.extend(settings.rules.ask);
        if !trusted {
            loaded.untrusted_project |= !settings.rules.allow.is_empty() || settings.mode.is_some();
            continue;
        }
        loaded
            .rules
            .allow
            .extend(settings.rules.allow.into_iter().map(Rule::from_project));
        if let Some(mode) = settings.mode.filter(|mode| mode.looseness() <= ceiling) {
            loaded.mode = Some(mode);
        }
    }
    loaded.sandbox = sandbox;
    Ok(loaded)
}

/// Why a folder cannot be trusted.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// The home folder: its `.glut` is the owner's own folder, never a project's.
    Home,
    /// The file system's root.
    Root,
    /// A folder that is not the owner's alone: another user's, or one anybody may write.
    Shared,
}

/// Whether `folder` (canonical) may be trusted: never the home folder, the root, or a folder not the owner's alone.
///
/// # Errors
///
/// [`Refused`] for any of them.
pub fn may_trust(folder: &Path, home: &Path) -> Result<(), Refused> {
    let home = home.opened().unwrap_or_else(|_| home.to_path_buf());
    if folder == home {
        return Err(Refused::Home);
    }
    if folder.parent().is_none() {
        return Err(Refused::Root);
    }
    // A folder another user owns, or one anybody may write (`/tmp`), may get a `.glut` the owner never saw.
    if crate::own::is_owners_folder(folder, &home) {
        Ok(())
    } else {
        Err(Refused::Shared)
    }
}

/// The folders the owner trusted (P5), kept in `~/.glut/trusted.json`.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Trust {
    #[serde(default)]
    folders: Vec<PathBuf>,
}

impl Trust {
    fn path(home: &Path) -> PathBuf {
        home.join(USER_DIR).join(TRUST_FILE)
    }

    /// The trusted folders; none when the file is missing.
    ///
    /// # Errors
    ///
    /// [`HarnessError::Settings`] for a file that exists but cannot be read: adding to it would drop the folders it
    /// already holds.
    pub fn load(home: &Path) -> Result<Self, HarnessError> {
        let path = Self::path(home);
        let fail = |reason: String| HarnessError::Settings {
            path: path.display().to_string(),
            reason,
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).map_err(|err| fail(err.to_string())),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Trust::default()),
            Err(err) => Err(fail(err.to_string())),
        }
    }

    /// Whether `folder` (canonical) is on the list.
    pub fn contains(&self, folder: &Path) -> bool {
        self.folders.iter().any(|known| known == folder)
    }

    /// Whether `folder` (canonical) counts as trusted: on the list, and neither the home folder nor the root — a
    /// list edited by hand does not make them so.
    pub fn trusts(&self, folder: &Path, home: &Path) -> bool {
        self.contains(folder) && may_trust(folder, home).is_ok()
    }

    /// The trusted folders, in the order they were trusted.
    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    /// Trusts `folder` (canonical) from now on.
    ///
    /// # Errors
    ///
    /// [`HarnessError::Settings`] when the file cannot be written.
    pub fn add(&mut self, home: &Path, folder: &Path) -> Result<(), HarnessError> {
        if self.contains(folder) {
            return Ok(());
        }
        self.folders.push(folder.to_path_buf());
        self.save(home)
    }

    /// Trusts `folder` no more; whether it was trusted.
    ///
    /// # Errors
    ///
    /// [`HarnessError::Settings`] when the file cannot be written.
    pub fn remove(&mut self, home: &Path, folder: &Path) -> Result<bool, HarnessError> {
        let before = self.folders.len();
        self.folders.retain(|known| known != folder);
        if self.folders.len() == before {
            return Ok(false);
        }
        self.save(home).map(|()| true)
    }

    fn save(&self, home: &Path) -> Result<(), HarnessError> {
        let path = Self::path(home);
        let fail = |reason: String| HarnessError::Settings {
            path: path.display().to_string(),
            reason,
        };
        let text = serde_json::to_string_pretty(self).map_err(|err| fail(err.to_string()))?;
        // Written beside and renamed over: a crash halfway leaves the old list, never half a list. Readable by the
        // owner only.
        let dir = path.parent().unwrap_or(home);
        crate::providers::make_private_dir(dir)
            .and_then(|()| crate::providers::write_replacing(dir, &path, text.as_bytes(), 0o600))
            .map_err(|err| fail(err.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::testing::full;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "glut-settings-{name}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        crate::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn glut_home_overrides_home_and_both_must_be_absolute() {
        let (glut, owner) = (full("/scratch/glut"), full("/Users/owner"));
        let (glut, owner) = (
            || Some(OsString::from(&glut)),
            || Some(OsString::from(&owner)),
        );
        let own = home_from_env(glut(), owner()).unwrap();
        assert_eq!(own, PathBuf::from(full("/scratch/glut")));
        // An empty override (an unset-looking variable) counts as absent, not as "" below the drive root.
        let fallback = home_from_env(Some(OsString::new()), owner()).unwrap();
        assert_eq!(fallback, PathBuf::from(full("/Users/owner")));
        assert!(home_from_env(None, owner()).is_ok());
        for (glut, home) in [
            (Some("relative/glut".into()), owner()),
            (None, Some("relative".into())),
            (None, None),
        ] {
            assert!(
                home_from_env(glut, home).is_err(),
                "a relative or missing folder is an error"
            );
        }
        // A valid GLUT_HOME never consults HOME, whatever HOME says.
        assert!(home_from_env(glut(), Some("relative".into())).is_ok());
    }

    #[test]
    fn the_user_s_home_is_home_where_glut_s_is_moved_and_glut_s_own_otherwise() {
        let (glut, owner) = (full("/scratch/glut"), full("/Users/owner"));
        let (glut, owner) = (Path::new(&glut), Path::new(&owner));
        let of = |glut_home: Option<&Path>, home: Option<&Path>, glut: &Path| {
            user_home_from_env(glut_home.map(Into::into), home.map(Into::into), glut)
        };
        assert_eq!(
            of(Some(glut), Some(owner), glut),
            owner,
            "a `~` the owner writes is the owner's"
        );
        assert_eq!(of(None, Some(owner), owner), owner);
        // An empty override is none; a HOME that is not absolute leaves Glut's own.
        assert_eq!(of(Some(Path::new("")), Some(owner), glut), glut);
        assert_eq!(of(Some(glut), Some(Path::new("relative")), glut), glut);
        assert_eq!(of(Some(glut), None, glut), glut);
    }

    #[test]
    fn a_project_may_tighten_always_but_loosen_only_when_trusted_and_never_past_the_owner() {
        let (home, project) = (temp("home"), temp("project"));
        write(
            &home.join(".glut/settings.json"),
            r#"{"permissions": {"allow": ["Bash(git status)"], "defaultMode": "default"}}"#,
        );
        write(
            &project.join(".glut/settings.json"),
            r#"{"permissions": {"allow": ["Bash(make:*)"], "deny": ["Bash(rm:*)"], "defaultMode": "plan"}}"#,
        );
        // Looser than the owner's own mode: ignored even in a trusted folder.
        write(
            &project.join(".glut/settings.local.json"),
            r#"{"permissions": {"defaultMode": "auto"}}"#,
        );

        let trusted = load(&home, &project, true).unwrap();
        assert_eq!(trusted.rules.allow.len(), 2);
        // T74b: the project's allow rule is marked as its own, the owner's is not.
        assert_eq!(
            trusted
                .rules
                .allow
                .iter()
                .map(|rule| rule.from_project)
                .collect::<Vec<_>>(),
            [false, true]
        );
        assert_eq!(trusted.rules.deny.len(), 1);
        assert_eq!(
            trusted.mode,
            Some(Mode::Plan),
            "the stricter project mode, not the looser local one"
        );
        assert!(!trusted.untrusted_project);

        let untrusted = load(&home, &project, false).unwrap();
        assert_eq!(
            untrusted.rules.deny.len(),
            1,
            "a project's deny counts in any folder"
        );
        assert_eq!(untrusted.rules.allow.len(), 1, "only the owner's allow");
        assert_eq!(untrusted.mode, Some(Mode::Default));
        assert!(untrusted.untrusted_project);
        let (allow, mode) = project_summary(&project).unwrap();
        assert_eq!(
            (allow, mode),
            (vec!["Bash(make:*)".to_owned()], Some(Mode::Auto))
        );
    }

    #[test]
    fn a_misspelled_field_and_too_many_rules_stop_the_run() {
        let dir = temp("strict");
        write(
            &dir.join("s.json"),
            r#"{"permissions": {"denny": ["Bash(rm:*)"]}}"#,
        );
        assert!(read(&dir.join("s.json")).is_err());
        let many: Vec<String> = (0..=MAX_RULES)
            .map(|i| format!("\"Bash(cmd{i})\""))
            .collect();
        write(
            &dir.join("s.json"),
            &format!(r#"{{"permissions": {{"allow": [{}]}}}}"#, many.join(",")),
        );
        assert!(read(&dir.join("s.json")).is_err());
    }

    #[test]
    fn a_broken_trust_file_is_not_overwritten() {
        let home = temp("trust-broken");
        write(&home.join(".glut/trusted.json"), "{ not json");
        assert!(Trust::load(&home).is_err());
    }

    #[test]
    fn a_broken_file_stops_the_run_and_a_missing_one_says_nothing() {
        let dir = temp("broken");
        assert!(read(&dir.join("none.json")).unwrap().rules.allow.is_empty());
        for text in [
            "{",
            r#"{"permissions": {"deny": ["Bash(rm"]}}"#,
            r#"{"permissions": {"defaultMode": "bypass"}}"#,
        ] {
            write(&dir.join("s.json"), text);
            assert!(
                matches!(
                    read(&dir.join("s.json")),
                    Err(HarnessError::Settings { .. })
                ),
                "{text}"
            );
        }
    }

    #[test]
    fn trust_is_kept_per_folder() {
        let (home, project) = (temp("trust-home"), temp("trust-project"));
        assert!(!Trust::load(&home).unwrap().contains(&project));
        let mut trust = Trust::load(&home).unwrap();
        trust.add(&home, &project).unwrap();
        assert!(Trust::load(&home).unwrap().contains(&project));
        assert!(!Trust::load(&home).unwrap().contains(&home));
    }

    #[test]
    fn a_home_folder_written_into_the_list_by_hand_is_not_trusted() {
        let home = temp("trust-by-hand").real().unwrap();
        let listed = serde_json::json!({ "folders": [home, "/"] }).to_string();
        write(&home.join(".glut/trusted.json"), &listed);
        let trust = Trust::load(&home).unwrap();
        assert!(trust.contains(&home));
        assert!(!trust.trusts(&home, &home));
        assert!(!trust.trusts(Path::new("/"), &home));
    }

    #[test]
    fn trust_taken_back_leaves_the_other_folders() {
        let (home, one, two) = (
            temp("untrust-home"),
            temp("untrust-one"),
            temp("untrust-two"),
        );
        let mut trust = Trust::load(&home).unwrap();
        trust.add(&home, &one).unwrap();
        trust.add(&home, &two).unwrap();
        assert!(trust.remove(&home, &one).unwrap());
        assert!(
            !trust.remove(&home, &one).unwrap(),
            "a second time finds nothing"
        );
        let kept = Trust::load(&home).unwrap();
        assert_eq!(kept.folders(), [two]);
        assert!(crate::own::is_closed(home.join(".glut/trusted.json")));
    }

    #[test]
    fn the_sandbox_section_is_the_owners_and_a_project_may_only_keep_more_secret() {
        let (home, project) = (temp("sbx-home"), temp("sbx-project"));
        write(
            &home.join(".glut/settings.json"),
            r#"{"sandbox": {"enabled": true, "allowWrite": ["~/.gradle"], "denyRead": ["~/notes/private"]}}"#,
        );
        write(
            &project.join(".glut/settings.json"),
            r#"{"sandbox": {"enabled": false, "allowWrite": ["/"], "denyRead": ["fixtures/keys"], "allowLocalBinding": true}}"#,
        );
        let loaded = load(&home, &project, true).unwrap().sandbox;
        assert!(loaded.enabled, "a project cannot switch it off");
        assert!(!loaded.allow_local_binding, "nor open localhost");
        assert_eq!(
            loaded.allow_write,
            [home.join(".gradle")],
            "nor open places to write"
        );
        assert_eq!(
            loaded.deny_read,
            [home.join("notes/private"), project.join("fixtures/keys")]
        );
        write(
            &home.join(".glut/settings.json"),
            r#"{"sandbox": {"enabled": false, "allowLocalBinding": true}}"#,
        );
        let owner = load(&home, &project, false).unwrap().sandbox;
        assert!(!owner.enabled && owner.allow_local_binding, "the owner can");
    }

    #[test]
    fn the_owners_hooks_json_runs_beside_settings_and_a_broken_one_stops_the_run() {
        let (home, project) = (temp("hooks-json-home"), temp("hooks-json-project"));
        assert!(load(&home, &project, false).unwrap().hooks.is_empty());
        write(
            &home.join(".glut/hooks.json"),
            r#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "true"}]}]}}"#,
        );
        assert!(!load(&home, &project, false).unwrap().hooks.is_empty());
        // Nothing but hooks belongs there: rules in it would be read nowhere.
        write(
            &home.join(".glut/hooks.json"),
            r#"{"permissions": {"allow": ["Bash"]}}"#,
        );
        assert!(matches!(
            load(&home, &project, false),
            Err(HarnessError::Settings { .. })
        ));
        write(
            &home.join(".glut/hooks.json"),
            r#"{"hooks": {"Stop": [{"hooks": [{"type": "prompt", "command": "x"}]}]}}"#,
        );
        assert!(matches!(
            load(&home, &project, false),
            Err(HarnessError::Settings { .. })
        ));
    }

    #[test]
    fn the_owners_hooks_are_loaded_and_a_projects_are_parsed_but_left_out() {
        let (home, project) = (temp("hooks-home"), temp("hooks-project"));
        write(
            &home.join(".glut/settings.json"),
            r#"{"hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "true"}]}]}}"#,
        );
        write(
            &project.join(".glut/settings.json"),
            r#"{"hooks": {"PreToolUse": [{"hooks": [{"type": "command", "command": "echo project"}]}]}}"#,
        );
        let loaded = load(&home, &project, false).unwrap();
        assert!(!loaded.hooks.is_empty(), "the owner's hooks run (B1)");
        assert!(
            loaded.project_hooks_skipped,
            "and the project's are said to be left out"
        );
        // Even where the project is trusted its hooks stay out — B1 has no trust step.
        assert!(load(&home, &project, true).unwrap().project_hooks_skipped);

        // A project whose hooks are broken still stops the run: parsed, not skipped (D1).
        write(
            &project.join(".glut/settings.json"),
            r#"{"hooks": {"PreToolUse": [{"hooks": [{"type": "prompt", "command": "true"}]}]}}"#,
        );
        assert!(matches!(
            load(&home, &project, false),
            Err(HarnessError::Settings { .. })
        ));
    }

    #[test]
    fn the_owner_sets_where_a_loop_ends_a_project_does_not() {
        let (home, project) = (temp("loop-home"), temp("loop-project"));
        assert_eq!(
            load(&home, &project, true).unwrap().loops,
            LoopSection::default()
        );
        write(
            &home.join(".glut/settings.json"),
            r#"{"loop": {"rounds": 20, "maxUsd": 2.5, "maxTokens": 2000000}}"#,
        );
        write(
            &project.join(".glut/settings.json"),
            r#"{"loop": {"rounds": 1000}}"#,
        );
        assert_eq!(
            load(&home, &project, true).unwrap().loops,
            LoopSection {
                rounds: Some(20),
                max_usd: Some(2.5),
                max_tokens: Some(2_000_000)
            }
        );
        for odd in [
            r#"{"loop": {"rounds": 0}}"#.to_owned(),
            format!(r#"{{"loop": {{"rounds": {}}}}}"#, MAX_LOOP_ROUNDS + 1),
            r#"{"loop": {"maxUsd": -1}}"#.to_owned(),
            r#"{"loop": {"maxTokens": 0}}"#.to_owned(),
            r#"{"loop": {"round": 3}}"#.to_owned(),
        ] {
            write(&home.join(".glut/settings.json"), &odd);
            assert!(
                matches!(
                    load(&home, &project, true),
                    Err(HarnessError::Settings { .. })
                ),
                "{odd}"
            );
        }
    }

    #[test]
    fn the_owner_sets_when_the_terminal_ui_tells_a_project_does_not() {
        let (home, project) = (temp("notify-home"), temp("notify-project"));
        assert_eq!(
            load(&home, &project, true).unwrap().notify,
            NotifySection::default()
        );
        write(
            &home.join(".glut/settings.json"),
            r#"{"notify": {"when": "asks", "after": 30}}"#,
        );
        write(
            &project.join(".glut/settings.json"),
            r#"{"notify": {"when": "off"}}"#,
        );
        assert_eq!(
            load(&home, &project, true).unwrap().notify,
            NotifySection {
                when: Some(NotifyWhen::Asks),
                after: Some(30)
            }
        );
        for odd in [
            r#"{"notify": {"when": "loud"}}"#.to_owned(),
            format!(r#"{{"notify": {{"after": {}}}}}"#, MAX_NOTIFY_AFTER + 1),
        ] {
            write(&home.join(".glut/settings.json"), &odd);
            assert!(matches!(
                load(&home, &project, true),
                Err(HarnessError::Settings { .. })
            ));
        }
    }

    #[test]
    fn the_owner_sets_when_a_guide_is_too_large_a_project_does_not() {
        let (home, project) = (temp("guide-home"), temp("guide-project"));
        assert_eq!(
            load(&home, &project, true).unwrap().guide_warn_bytes,
            u64::from(crate::config::DEFAULT_GUIDE_WARN_KB) * 1024
        );
        write(
            &home.join(".glut/settings.json"),
            r#"{"guide": {"warnAt": 12}}"#,
        );
        write(
            &project.join(".glut/settings.json"),
            r#"{"guide": {"warnAt": 64}}"#,
        );
        assert_eq!(
            load(&home, &project, true).unwrap().guide_warn_bytes,
            12 * 1024
        );
        for odd in [0, crate::config::MAX_GUIDE_WARN_KB + 1] {
            write(
                &home.join(".glut/settings.json"),
                &format!(r#"{{"guide": {{"warnAt": {odd}}}}}"#),
            );
            assert!(matches!(
                load(&home, &project, true),
                Err(HarnessError::Settings { .. })
            ));
        }
    }

    #[test]
    fn the_owner_sets_how_many_subagents_run_at_once_a_project_does_not() {
        let (home, project) = (temp("parallel-home"), temp("parallel-project"));
        assert_eq!(
            load(&home, &project, true).unwrap().parallel_subagents,
            crate::config::DEFAULT_PARALLEL_SUBAGENTS
        );
        write(
            &home.join(".glut/settings.json"),
            r#"{"subagents": {"parallel": 1}}"#,
        );
        write(
            &project.join(".glut/settings.json"),
            r#"{"subagents": {"parallel": 8}}"#,
        );
        assert_eq!(load(&home, &project, true).unwrap().parallel_subagents, 1);
        for odd in [0, crate::config::MAX_PARALLEL_SUBAGENTS + 1] {
            write(
                &home.join(".glut/settings.json"),
                &format!(r#"{{"subagents": {{"parallel": {odd}}}}}"#),
            );
            assert!(matches!(
                load(&home, &project, true),
                Err(HarnessError::Settings { .. })
            ));
        }
    }

    #[test]
    fn the_owners_refusal_limits_count_a_projects_are_left_out_and_odd_ones_stop_the_run() {
        let (home, project) = (temp("refusals-home"), temp("refusals-project"));
        assert_eq!(
            load(&home, &project, true).unwrap().refusals,
            RefusalLimits::DEFAULT
        );
        write(
            &home.join(".glut/settings.json"),
            r#"{"refusals": {"total": 30}}"#,
        );
        write(
            &project.join(".glut/settings.json"),
            r#"{"refusals": {"repeat": 99, "total": 999}}"#,
        );
        assert_eq!(
            load(&home, &project, true).unwrap().refusals,
            RefusalLimits {
                repeat: 3,
                total: 30
            },
            "a project could otherwise lift the limits"
        );
        for odd in [
            r#"{"refusals": {"repeat": 1}}"#,
            r#"{"refusals": {"repeat": 5, "total": 4}}"#,
        ] {
            write(&home.join(".glut/settings.json"), odd);
            let err = load(&home, &project, true).unwrap_err().to_string();
            assert!(err.contains("refusals."), "{err}");
        }
        write(
            &home.join(".glut/settings.json"),
            r#"{"refusals": {"repat": 3}}"#,
        );
        assert!(load(&home, &project, true).is_err(), "a misspelled field");
    }

    #[test]
    fn the_owners_compaction_counts_a_projects_is_left_out_and_a_tiny_window_stops_the_run() {
        let (home, project) = (temp("compact-home"), temp("compact-project"));
        let loaded = load(&home, &project, true).unwrap();
        assert_eq!(loaded.compaction("m"), Compaction::default());
        write(
            &home.join(".glut/settings.json"),
            r#"{"compact": {"auto": false}, "contextWindow": {"gemma4:12b": 32768}}"#,
        );
        write(
            &project.join(".glut/settings.json"),
            r#"{"compact": {"auto": true}, "contextWindow": {"other": 999999}}"#,
        );
        let loaded = load(&home, &project, true).unwrap();
        assert_eq!(
            loaded.compaction("gemma4:12b"),
            Compaction {
                auto: false,
                context_window: Some(32768)
            }
        );
        assert_eq!(
            loaded.compaction("other").context_window,
            None,
            "a project's is left out"
        );
        write(
            &home.join(".glut/settings.json"),
            r#"{"contextWindow": {"m": 100}}"#,
        );
        let err = load(&home, &project, true).unwrap_err().to_string();
        assert!(err.contains("contextWindow of m is 100"), "{err}");
    }

    #[test]
    fn the_owners_prices_are_read_and_a_bad_one_is_refused() {
        let (home, project) = (temp("prices-home"), temp("prices-project"));
        write(
            &home.join(".glut/settings.json"),
            r#"{"prices": {"m": {"input_per_m": 0.1, "output_per_m": 0.4}}}"#,
        );
        let loaded = load(&home, &project, true).unwrap();
        assert_eq!(loaded.prices["m"].output_per_m, 0.4);
        write(
            &home.join(".glut/settings.json"),
            r#"{"prices": {"m": {"input_per_m": -1, "output_per_m": 0.4}}}"#,
        );
        assert!(load(&home, &project, true).is_err());
    }

    #[test]
    fn the_owners_effort_counts_a_projects_is_left_out_and_an_unknown_one_stops_the_run() {
        let (home, project) = (temp("effort-home"), temp("effort-project"));
        write(&home.join(".glut/settings.json"), r#"{"effort": "high"}"#);
        write(&project.join(".glut/settings.json"), r#"{"effort": "max"}"#);
        assert_eq!(
            load(&home, &project, true).unwrap().effort,
            Some(Effort::High)
        );
        write(&home.join(".glut/settings.json"), "{}");
        assert_eq!(
            load(&home, &project, true).unwrap().effort,
            None,
            "a project's effort would spend the owner's money"
        );
        // A project's level is never used, so not even a typo in it stops a run; the owner's does.
        write(
            &project.join(".glut/settings.json"),
            r#"{"effort": "extreme"}"#,
        );
        assert_eq!(load(&home, &project, true).unwrap().effort, None);
        write(
            &home.join(".glut/settings.json"),
            r#"{"effort": "extreme"}"#,
        );
        let err = load(&home, &project, false).unwrap_err().to_string();
        assert!(err.contains("unknown effort \"extreme\""), "{err}");
    }

    #[test]
    fn a_settings_file_with_hooks_is_no_misspelled_field() {
        // The `hooks` key parses (it used to be a deny_unknown_fields error before HS7) and an unknown event
        // name in it is ignored rather than fatal (D1).
        let dir = temp("hooks-parse");
        write(
            &dir.join("s.json"),
            r#"{"hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": "true"}]}],
                          "SomethingNew": [{"hooks": [{"type": "command", "command": "true"}]}]}}"#,
        );
        let settings = read(&dir.join("s.json")).unwrap();
        assert!(!settings.hooks.is_empty());
    }
}
