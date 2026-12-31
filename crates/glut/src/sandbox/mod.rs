//! The sandbox the shell's commands run in (HS3b): macOS's Seatbelt (`sandbox-exec`), the
//! same mechanism Claude Code and Codex use; on Linux bubblewrap plus seccomp (T59, [`bwrap`], [`linux`]) — the same
//! rules, held by mounts and namespaces. Unlike the rules of HS3a, which judge what a command *says*, the
//! operating system holds whatever the command *does* — a script, `find -delete`, a daemon that left its process
//! group.
//!
//! What a sandboxed command may do:
//! - **write** only in the working folder, the temporary folders, the package caches and the repository's git folder
//!   — never in the protected folders, never git's `config`, `hooks` or `info` (code the owner's git would run);
//! - **read** everything except the owner's secrets (keys and credentials, Axiomata's and the harness's own
//!   configuration, browser and mail data) and `.env` files in the working folder;
//! - **signal** only its own processes, never the owner's others;
//! - **reach the network** only on this machine: localhost, where the run's own proxy decides which domains a
//!   command may reach ([`proxy`]).
//!
//! The profile is built per run from real (resolved) paths: Seatbelt matches what a path resolves to, so `/tmp` must
//! be written `/private/tmp`.

pub mod alone;
#[cfg(any(windows, test))]
mod app_keys;
pub mod asked;
pub mod built;
#[cfg(unix)]
pub mod bwrap;
pub mod choices;
pub(crate) mod container;
#[cfg(any(windows, test))]
pub(crate) mod curl;
pub(crate) mod dotnet;
pub(crate) mod held;
pub mod links;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(all(test, not(windows)))]
#[path = "windows/lists.rs"]
mod lists;
#[cfg(all(test, target_os = "macos"))]
mod outside_tests;
pub mod places;
pub mod proxy;
mod rules;
pub mod scan;
#[cfg(unix)]
pub mod seccomp;
pub mod services;
#[cfg(any(target_os = "linux", windows))]
pub mod watcher;
#[cfg(windows)]
pub mod windows;
#[cfg(all(test, not(windows)))]
#[path = "windows/line.rs"]
mod windows_line;
#[cfg(all(test, not(windows)))]
#[path = "windows/spec.rs"]
mod windows_spec;

use std::path::{Path, PathBuf};

use crate::paths::Real as _;

/// Where `sandbox-exec` lives on macOS.
pub const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// Folders below the home folder a command may write: package caches a build fills.
const HOME_WRITABLE: [&str; 16] = [
    ".cargo/registry",
    ".cargo/git",
    ".npm",
    ".cache",
    // Go's modules, and what its checksum database said last (signed, so a command cannot make it up).
    "go/pkg/mod",
    "go/pkg/sumdb",
    dotnet::PACKAGES_PLACE,
    "Library/Caches",
    ".rustup/tmp",
    // Windows', where each program has a folder of its own beside others'.
    "AppData/Local/npm-cache",
    "AppData/Local/pip/Cache",
    "AppData/Local/uv/cache",
    "AppData/Local/Yarn/Cache",
    "AppData/Local/pnpm-cache",
    "AppData/Local/pnpm/store",
    "AppData/Local/go-build",
];

/// Whether `path` (resolved) lies in one of the package caches below the home folder: what is gone from there is
/// fetched again.
pub(crate) fn in_caches(path: &Path) -> bool {
    let home = crate::ambient::home().and_then(|home| home.opened().ok());
    home.is_some_and(|home| {
        HOME_WRITABLE
            .iter()
            .map(|cache| home.join(cache))
            .any(|cache| path != cache && path.starts_with(&cache))
    })
}

/// Files below the home folder a command may write: cargo's lock on its package cache.
const HOME_WRITABLE_FILES: [&str; 1] = [".cargo/.package-cache"];

/// Folders and files below the home folder no command reads: keys and credentials, Axiomata's, Lohe's and the
/// harness's own configuration (`~/.axiomata/config.toml` and `~/.lohe/config.toml` hold API keys, `~/.lohe` the
/// secrets of its agent sessions), other agents' credentials, browser and mail data.
const HOME_SECRETS: [&str; 174] = [
    ".ssh",
    ".git-credentials",
    ".config/git/credentials",
    ".npmrc",
    ".pypirc",
    ".cargo/credentials",
    ".cargo/credentials.toml",
    ".config/gcloud",
    ".azure",
    ".terraform.d",
    ".zsh_history",
    ".bash_history",
    ".local/share/fish/fish_history",
    "Library/Application Support/1Password",
    "Library/Group Containers/2BUA8C4S2C.com.1password",
    "Library/Application Support/Slack",
    "Library/Application Support/discord",
    ".aws",
    ".gnupg",
    ".config/gh",
    ".netrc",
    ".docker/config.json",
    ".kube",
    "Library/Keychains",
    ".axiomata",
    ".lohe",
    ".glut",
    ".local/share/opencode",
    ".config/opencode",
    ".claude",
    "Library/Application Support/Claude",
    ".config/Claude",
    // What a .NET project keeps out of its folder for the same reason another has a `.env`.
    ".microsoft/usersecrets",
    ".config/filezilla",
    "Library/Application Support/Google",
    "Library/Application Support/Firefox",
    "Library/Application Support/BraveSoftware",
    "Library/Application Support/Microsoft Edge",
    "Library/Safari",
    "Library/Cookies",
    "Library/Mail",
    "Library/Messages",
    "Library/Application Support/AddressBook",
    // The owner's days, notes, pictures and calls: macOS guards them, but not from a terminal it gave the whole disk.
    "Library/Calendars",
    "Library/Group Containers/group.com.apple.calendar",
    "Library/Reminders",
    "Library/Group Containers/group.com.apple.reminders",
    "Library/Group Containers/group.com.apple.notes",
    "Library/Group Containers/group.com.apple.VoiceMemos.shared",
    "Library/Containers/com.apple.mail",
    "Pictures/Photos Library.photoslibrary",
    "Library/Application Support/CallHistoryDB",
    "Library/HomeKit",
    "Library/Biome",
    "Library/Suggestions",
    // Linux's (T59): the desktop's keyrings and password store, browsers and chat as they keep them there.
    ".local/share/keyrings",
    ".password-store",
    ".config/google-chrome",
    ".config/chromium",
    ".config/BraveSoftware",
    ".config/microsoft-edge",
    ".mozilla",
    ".thunderbird",
    ".config/Slack",
    ".config/discord",
    ".config/1Password",
    ".config/Signal",
    // Tokens other tools keep (security audit of T59).
    ".config/rclone",
    ".vault-token",
    ".config/op",
    ".oci",
    ".m2/settings.xml",
    ".gradle/gradle.properties",
    ".config/glab-cli",
    ".config/doctl",
    ".huggingface/token",
    ".cache/huggingface/token",
    ".Xauthority",
    ".local/share/docker",
    ".python_history",
    ".psql_history",
    ".mysql_history",
    // Sign-ins of other agents, and of the services a tool of their own talks to (2026-12-23). Only files no usual
    // build has to read: bundler's, composer's, nuget's and yarn's own settings stay open, since those tools end where
    // they cannot read them — `sandbox.denyRead` closes them for whoever keeps a token there.
    ".claude.json",
    ".codex",
    ".gemini",
    ".cursor",
    ".copilot",
    ".config/github-copilot",
    ".pgpass",
    ".my.cnf",
    ".mylogin.cnf",
    ".fly/config.yml",
    ".railway",
    ".wrangler",
    ".config/.wrangler",
    "Library/Preferences/.wrangler",
    ".local/share/com.vercel.cli",
    "Library/Application Support/com.vercel.cli",
    ".netlify",
    ".config/netlify",
    "Library/Preferences/netlify",
    ".supabase",
    ".pulumi/credentials.json",
    ".s3cfg",
    ".boto",
    ".databrickscfg",
    ".kaggle",
    ".config/stripe",
    ".config/ngrok",
    "Library/Application Support/ngrok",
    ".gem/credentials",
    ".local/share/gem/credentials",
    ".config/containers/auth.json",
    ".config/sops",
    "Library/Application Support/sops",
    ".config/hub",
    // What was typed into other programs.
    ".zsh_sessions",
    ".viminfo",
    ".local/state/nvim/shada",
    ".node_repl_history",
    ".sqlite_history",
    ".rediscli_history",
    // Windows': what the system itself keeps for the account (the Credential Manager's files and the keys to them),
    // then the same programs as above where they keep it there.
    "AppData/Roaming/Microsoft/Credentials",
    "AppData/Local/Microsoft/Credentials",
    "AppData/Roaming/Microsoft/Protect",
    "AppData/Roaming/Microsoft/Crypto",
    "AppData/Local/Microsoft/Vault",
    "AppData/Roaming/Microsoft/Vault",
    "AppData/Local/Microsoft/TokenBroker",
    "AppData/Local/Microsoft/OneAuth",
    "AppData/Local/Microsoft/IdentityCache",
    "AppData/Local/.IdentityService",
    "AppData/Roaming/GitHub CLI",
    "AppData/Roaming/glab-cli",
    "AppData/Local/glab-cli",
    "AppData/Local/github-copilot",
    "AppData/Roaming/gcloud",
    "AppData/Roaming/doctl",
    "AppData/Roaming/terraform.d",
    "AppData/Roaming/terraform.rc",
    "AppData/Roaming/gnupg",
    "AppData/Roaming/rclone",
    "AppData/Roaming/sops",
    "AppData/Local/ngrok",
    "AppData/Roaming/com.vercel.cli",
    "AppData/Roaming/netlify",
    "AppData/Roaming/postgresql/pgpass.conf",
    "AppData/Roaming/MySQL/.mylogin.cnf",
    "AppData/Local/1Password",
    "AppData/Roaming/1Password",
    "AppData/Roaming/Bitwarden",
    "AppData/Local/Google",
    "AppData/Local/Chromium",
    "AppData/Local/BraveSoftware",
    "AppData/Local/Microsoft/Edge",
    "AppData/Local/Vivaldi",
    "AppData/Roaming/Opera Software",
    "AppData/Roaming/Mozilla",
    "AppData/Local/Mozilla",
    "AppData/Roaming/Thunderbird",
    "AppData/Local/Microsoft/Outlook",
    "AppData/Roaming/Microsoft/Teams",
    "AppData/Local/Packages/MSTeams_8wekyb3d8bbwe",
    "AppData/Roaming/Slack",
    "AppData/Roaming/discord",
    "AppData/Roaming/Signal",
    "AppData/Roaming/Claude",
    "AppData/Roaming/Microsoft/UserSecrets",
    "AppData/Roaming/FileZilla",
    "AppData/Roaming/Microsoft/Windows/PowerShell/PSReadLine",
    "AppData/Local/nvim-data/shada",
    "_netrc",
    "_viminfo",
    // The disks of WSL's distributions, a home folder in each.
    "AppData/Local/wsl",
];

/// Names in the working folder no command writes (the same configuration the file tools protect; the git folder is
/// handled on its own: commits may write it). Public for what else must not bring them in: a pane's worktree merged
/// back (T36a) would put them in the owner's folder.
pub const PROTECTED_IN_ROOT: [&str; 14] = [
    ".glut",
    ".axiomata",
    ".lohe",
    ".claude",
    ".opencode",
    ".vscode",
    ".helix",
    ".zed",
    ".cargo",
    ".husky",
    ".envrc",
    ".mcp.json",
    "opencode.json",
    ".hg",
];

/// Where a package manager unpacks packages, and the one protected name a package may ship there (an editor's
/// `.vscode` a package forgot to leave out): written there as anything else. Only that one — a folder of any name can
/// be made and then moved into place whole, which no path rule sees (security audit 2026-11-04), so nothing a build
/// or a later session obeys is let through, whatever folder it lies in.
pub(crate) const PACKAGES: &str = "node_modules";
pub(crate) const PACKAGED: &str = ".vscode";

/// The parts of a git folder that make the owner's git run code: never written by a command. `commondir` and
/// `gitdir` point git at another git folder — with a config of the command's making (security audit, 2026-10-24).
pub(crate) const GIT_RUNS: [&str; 6] = [
    "config",
    "config.worktree",
    "hooks",
    "info",
    "commondir",
    "gitdir",
];

/// What in a `.jj` makes jj run a program: its own configuration there (older versions read it, newer ones moved it to
/// the home folder for this very reason).
pub(crate) const JJ_RUNS: [&str; 4] = [
    "repo/config.toml",
    "repo/workspace-config.toml",
    "config.toml",
    "workspace-config.toml",
];

/// [`GIT_RUNS`] as a regex alternation, for git folders found anywhere (submodules, worktrees, a nested repository).
const GIT_RUNS_PATTERN: &str = "(config|config\\.worktree|hooks|info|commondir|gitdir)(/.*)?";

/// The git folders below a git folder (`/modules/a`, `/modules/a/modules/b`, `/worktrees/x`) and the folders holding
/// them, as a regex suffix: none of them may be created, moved or removed — moving a prepared folder into place would
/// bring its own `config` and `hooks` (Seatbelt judges a rename by its target, not by what the folder holds).
const GIT_FOLDERS_PATTERN: &str = "(/modules/[^/]+)*(/modules|/worktrees(/[^/]+)?)?";

/// The `.env` files no command reads, as a regex: `.env`, `.env.*`, `*.env`, `.envrc`, `.envrc.*`, in any case — on
/// macOS `cat .env` opens an `.ENV`.
const ENV_FILES_PATTERN: &str =
    "(\\.[eE][nN][vV](\\..*)?|[^/]*\\.[eE][nN][vV]|\\.[eE][nN][vV][rR][cC](\\..*)?)";

/// macOS's own programs through which a command would act outside the sandbox or look at the owner — `tell app
/// "Terminal" to do script` would run anything there. What a program of the command's own could ask for in their place
/// is shut by [`NOT_BY_OTHERS`]; refusing to start these says so in plain words, also through a link, and a copy of
/// such a system program is killed by macOS itself.
const OUTSIDE_TOOLS: [&str; 10] = [
    "/usr/bin/osascript",
    "/usr/bin/osacompile",
    "/usr/bin/open",
    "/usr/bin/automator",
    "/usr/bin/shortcuts",
    // A job handed to launchd runs outside the sandbox, at a time of its own (T60b's plans made it matter).
    "/bin/launchctl",
    // The Keychain's own tool reaches Glut's stored keys and sign-ins past the read-deny list (PV4's audit).
    "/usr/bin/security",
    "/usr/bin/pbcopy",
    "/usr/bin/pbpaste",
    "/usr/sbin/screencapture",
];

/// What no command has another program do for it, beside the services it may ask ([`services`]): a program built or a
/// script run in the sandbox can ask macOS itself, and what that does is done outside (how each was tried:
/// `docs/agents/sandbox.md`):
///
/// - Launch Services starts an app the command has just written.
/// - The preferences service writes the settings of every program, the command the terminal starts with among them.
/// - A debugger gets into any program of the user's that is not hardened, and runs code there.
/// - The terminal Glut runs in takes key presses from whoever may read it: a command could answer Glut's own
///   questions, or close the terminal under the owner (`revoke`). One the command opens itself is its own: the system
///   gives whoever opens a new one the right to its other end (`com.apple.sandbox.pty`), and takes it back as it closes.
/// - A right of that kind (an extension) a program can also make out for itself, for any file or for none in
///   particular (`generic`, good for every terminal), and then hold: so none is made out here, and where that cannot
///   be shut no terminal is opened either. The two left are what `defaults` hands the preferences service with a file's path; that asks
///   all the same whether the command may read or write it.
/// - Key presses and clicks made up drive what the owner has let their terminal drive.
///
/// And what looks at the owner by a right their terminal was given: microphone and camera. One operation the system does
/// not know would refuse the whole profile, so the newer ones ask first.
const NOT_BY_OTHERS: &str = r##"(deny lsopen user-preference-write hid-control authorization-right-obtain file-revoke)
(deny file-read-data (literal "/dev/tty") (regex #"^/dev/ttys[0-9]+$"))
(deny file-issue-extension)
(if (defined? 'mach-issue-extension) (deny mach-issue-extension))
(if (defined? 'iokit-issue-extension) (deny iokit-issue-extension))
(if (defined? 'generic-issue-extension) (deny generic-issue-extension))
(if (defined? 'generic-issue-extension) (allow file-read-data file-write-data
  (literal "/dev/ptmx")
  (require-all (regex #"^/dev/ttys[0-9]+$") (extension "com.apple.sandbox.pty"))))
(allow file-issue-extension (extension-class "com.apple.cfprefsd.read" "com.apple.cfprefsd.read-write"))
(deny mach-priv-task-port)
(allow mach-priv-task-port (target same-sandbox))
(if (defined? 'mach-task-read) (deny mach-task-read))
(if (defined? 'mach-task-read) (allow mach-task-read (target same-sandbox)))
(if (defined? 'mach-task-inspect) (deny mach-task-inspect))
(if (defined? 'mach-task-inspect) (allow mach-task-inspect (target same-sandbox)))
(if (defined? 'device-microphone) (deny device-microphone))
(if (defined? 'device-camera) (deny device-camera))
"##;

/// An arena model's confinement (T61): once set, its commands write their own folder alone — no shared temporary
/// folder or package cache, no git folder but the one below it — with their temporary files and caches in a private
/// home that goes with the folder, and read nothing of the places it hides (the owner's repository). Shared by a
/// toolbox and its shell, set by the screen once, never taken back.
#[derive(Debug, Clone, Default)]
pub struct Confinement(
    std::sync::Arc<std::sync::Mutex<Option<Confined>>>,
    /// Places no command reads, without the rest of a confinement (#142: a helper's copy hides its lead's repository —
    /// the copy lies outside it, so the repository's `.env` and keys are no secrets of the copy's folder).
    std::sync::Arc<std::sync::Mutex<Vec<PathBuf>>>,
    /// Places nothing that runs here changes: for the owner's own programs ([`Confinement::for_hooks`]), and for files
    /// a command's work is measured by ([`Confinement::keep_shut`]).
    std::sync::Arc<std::sync::Mutex<Vec<PathBuf>>>,
);

/// What a [`Confinement`] holds: the private home as resolved when it was set — never again, so a link the model puts
/// in its place later widens nothing — and the places its commands may not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confined {
    pub home: PathBuf,
    pub hidden: Vec<PathBuf>,
}

impl Confined {
    /// Whether the home is still the folder it was set to: a real folder at the same place, no link in or at it.
    /// A command runs only while it is.
    pub fn intact(&self) -> bool {
        std::fs::symlink_metadata(&self.home).is_ok_and(|meta| meta.is_dir())
            && self.home.real().is_ok_and(|real| real == self.home)
    }
}

/// The variables that send a command's temporary files and the package managers' caches below a confined home.
const CONFINED_PLACES: [(&str, &str); 21] = [
    ("TMPDIR", "tmp"),
    ("TMP", "tmp"),
    ("TEMP", "tmp"),
    ("XDG_CACHE_HOME", "cache"),
    ("CARGO_HOME", "cargo"),
    ("npm_config_cache", "npm"),
    ("NPM_CONFIG_CACHE", "npm"),
    ("YARN_CACHE_FOLDER", "yarn"),
    ("PNPM_HOME", "pnpm"),
    ("COREPACK_HOME", "corepack"),
    ("PIP_CACHE_DIR", "pip"),
    ("UV_CACHE_DIR", "uv"),
    ("POETRY_CACHE_DIR", "poetry"),
    ("GOCACHE", "go-build"),
    ("GOMODCACHE", "go-mod"),
    ("GOPATH", "go"),
    ("DOTNET_CLI_HOME", "dotnet"),
    ("XDG_RUNTIME_DIR", "runtime"),
    ("NUGET_PACKAGES", "nuget"),
    ("NUGET_HTTP_CACHE_PATH", "nuget-http"),
    ("SCCACHE_DIR", "sccache"),
];

/// Go writes its module cache read-only unless told otherwise: then the clone could not be removed with it.
const CONFINED_FLAGS: [(&str, &str); 1] = [("GOFLAGS", "-modcacherw")];

impl Confinement {
    /// Confines every later command to its folder, with `home` as its private home (made here, resolved once) and
    /// `hidden` kept from its reads.
    pub fn confine(&self, home: PathBuf, hidden: Vec<PathBuf>) {
        for (_, part) in CONFINED_PLACES {
            let _ = std::fs::create_dir_all(home.join(part));
        }
        let home = home.opened().unwrap_or(home);
        let hidden = hidden
            .into_iter()
            .map(|path| path.opened().unwrap_or(path))
            .collect();
        *self.0.lock().unwrap_or_else(|poison| poison.into_inner()) =
            Some(Confined { home, hidden });
    }

    /// Keeps `hidden` from every later command, which neither reads nor changes it, the folder unconfined otherwise
    /// (#142). Added to, never taken back.
    pub fn hide(&self, hidden: Vec<PathBuf>) {
        let hidden = hidden.into_iter().map(|path| path.opened().unwrap_or(path));
        self.1
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .extend(hidden);
    }

    /// Keeps `places` from being changed by every later command, which still reads them. In place of the last ones.
    pub fn keep_shut(&self, places: Vec<PathBuf>) {
        let places = places.into_iter().map(|path| path.opened().unwrap_or(path));
        *self.2.lock().unwrap_or_else(|poison| poison.into_inner()) = places.collect();
    }

    /// What every command may neither read nor change beside its sandbox's own rules.
    pub fn hidden(&self) -> Vec<PathBuf> {
        self.1
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    /// What a program of the owner's that runs here beside the commands (a hook) is held to: it changes nothing a
    /// command may not even read, for it may run what the model wrote (`npm test`). Reading stays open to it, but for
    /// the secrets there ([`Self::secrets`]) — a hook that guards the calls may lie in that very repository, and one
    /// that cannot start lets every call pass.
    pub(crate) fn for_hooks(&self) -> Self {
        let mut shut = self.hidden();
        shut.extend(self.shut());
        shut.extend(self.get().into_iter().flat_map(|confined| confined.hidden));
        let hooks = Self::default();
        *hooks.2.lock().unwrap_or_else(|poison| poison.into_inner()) = shut;
        hooks
    }

    /// The secrets in what is only kept from being changed, as they lie there now: for before every program that
    /// starts. It goes through those folders.
    pub(crate) fn secrets(&self) -> Vec<PathBuf> {
        let shut = self.shut();
        let inside = |place: &PathBuf| {
            shut.iter()
                .any(|other| other != place && place.starts_with(other))
        };
        // A single file kept shut is read as it was: the search is for folders, and would close what it cannot walk.
        let folder = |place: &&PathBuf| !inside(place) && !place.is_file();
        let mut tops: Vec<&PathBuf> = shut.iter().filter(folder).collect();
        tops.sort();
        tops.dedup();
        tops.into_iter()
            .flat_map(|place| scan::secrets_in(place))
            .collect()
    }

    /// What is only kept from being changed.
    fn shut(&self) -> Vec<PathBuf> {
        self.2
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    /// What it holds, once confined.
    pub fn get(&self) -> Option<Confined> {
        self.0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    /// The variables a confined command gets on top of its environment; none while not confined.
    pub fn environment(&self) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
        self.get().map_or_else(Vec::new, |confined| {
            CONFINED_PLACES
                .iter()
                .map(|(name, part)| (name.into(), confined.home.join(part).into_os_string()))
                .chain(
                    CONFINED_FLAGS
                        .iter()
                        .map(|(name, value)| (name.into(), value.into())),
                )
                .collect()
        })
    }
}

/// Whether commands can run in the sandbox here.
pub fn available() -> bool {
    unavailable().is_none()
}

/// Why commands cannot run in the sandbox here, and what helps; `None` where they can.
pub fn unavailable() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        (!Path::new(SANDBOX_EXEC).is_file()).then(|| format!("{SANDBOX_EXEC} is missing"))
    }
    #[cfg(target_os = "linux")]
    {
        linux::ready().err().map(str::to_owned)
    }
    #[cfg(windows)]
    {
        windows::ready().err().map(str::to_owned)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        Some(format!("Glut has no sandbox for {}", std::env::consts::OS))
    }
}

/// The sandbox's mechanism on this system, by its own name.
pub fn mechanism() -> &'static str {
    if cfg!(target_os = "linux") {
        "bubblewrap, seccomp"
    } else if cfg!(windows) {
        "process security environment"
    } else {
        "Seatbelt"
    }
}

/// Runs the sandbox's helper when this process was started as one and returns its exit code; otherwise remembers that
/// this program serves it (the sandboxes of Linux and Windows need that) and returns `None`. A program offering Glut's
/// sandbox calls it first thing in `main`, before any thread starts; on macOS it does nothing.
pub fn serve_helper() -> Option<i32> {
    #[cfg(target_os = "linux")]
    {
        linux::serve_helper()
    }
    #[cfg(windows)]
    {
        // The first thing any of its programs does: nothing was loaded by its name yet.
        crate::win::load_from_known_places();
        windows::serve_helper()
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        None
    }
}

/// The places no command reads for the owner whose home is `home`, resolved: Glut's own list of secrets and the
/// owner's `extra` ones from the settings. Where Glut keeps its own folder elsewhere (`GLUT_HOME`), the list holds
/// for that home too: its `.glut` holds the keys, the settings and the switches as the real one does.
pub fn secrets(home: &Path, extra: &[PathBuf]) -> Vec<PathBuf> {
    secrets_in(home, moved_glut_home(home).as_deref(), extra)
}

/// Glut's own home (`GLUT_HOME`) where it is not `home`: the second place its `.glut` lies.
pub(crate) fn moved_glut_home(home: &Path) -> Option<PathBuf> {
    crate::permissions::settings::home_dir()
        .ok()
        .filter(|glut| glut.as_path() != home)
        // By its real path: a home reached through a link would otherwise hold its `.glut` unseen until it exists.
        .map(|glut| glut.real().unwrap_or(glut))
}

/// What of a moved home's `.glut` no command writes: the whole folder, or — where the working folder lies inside it
/// (a worktree or an arena's copy under `.glut/worktrees`) — every file and folder Glut reads its rights, settings,
/// keys and switches from, so the working folder itself stays writable.
fn glut_state(glut: &Path, root: &Path) -> Vec<PathBuf> {
    if !root.starts_with(glut) {
        return vec![glut.to_path_buf()];
    }
    GLUT_STATE.iter().map(|name| glut.join(name)).collect()
}

/// The parts of `~/.glut` that hold what Glut runs with: settings, servers, keys, trust, switches, extensions.
const GLUT_STATE: [&str; 23] = [
    "settings.json",
    "settings.local.json",
    "mcp.json",
    "mcp-approved.json",
    "providers.json",
    "credentials.json",
    "trusted.json",
    "sandbox.json",
    "keychain.json",
    "secrets.json",
    "schedules.json",
    "clean.json",
    "prefs.json",
    "skills",
    "agents",
    "commands",
    "hooks",
    "memory",
    "sessions.d",
    "ide",
    "schedules",
    // A plugin's state and machine code (its checksum beside it): what Glut loads into its own process.
    "plugins",
    // Copies of the documents the owner gave: what a session reads is what they gave it.
    crate::documents::DIR,
];

/// [`secrets`] with the second home handed in.
fn secrets_in(home: &Path, other: Option<&Path>, extra: &[PathBuf]) -> Vec<PathBuf> {
    let real = |path: PathBuf| path.opened().unwrap_or(path);
    let mut homes = vec![home];
    if let Some(other) = other.filter(|other| *other != home) {
        homes.push(other);
    }
    #[cfg(windows)]
    let app_keys: Vec<PathBuf> = homes
        .iter()
        .flat_map(|home| app_keys::in_home(home))
        .collect();
    #[cfg(not(windows))]
    let app_keys = Vec::new();
    let mut found: Vec<PathBuf> = homes
        .into_iter()
        .flat_map(|home| HOME_SECRETS.iter().map(move |rel| home.join(rel)))
        .chain(app_keys)
        .map(real)
        .chain(extra.iter().cloned().map(real))
        .collect();
    found.dedup();
    found
}

/// What a run's sandbox allows, in resolved paths.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Policy {
    /// The working folder.
    pub root: PathBuf,
    /// The folders beside it the owner gave the run (T60c), each written to as the working folder is — its
    /// protected names, `.git` and `.env` files kept as there.
    pub beside: Vec<PathBuf>,
    /// Folders a command may write, beside the working folder.
    pub writable: Vec<PathBuf>,
    /// Single files a command may write.
    pub writable_files: Vec<PathBuf>,
    /// Folders or files inside the writable ones a command may not write.
    pub write_denied: Vec<PathBuf>,
    /// Folders or files no command reads.
    pub read_denied: Vec<PathBuf>,
    /// The repository's git folders (a worktree's own and the common one), writable except [`GIT_RUNS`].
    pub git_dirs: Vec<PathBuf>,
    /// The port of the run's network proxy: the one place on localhost a command reaches. `None`: no network at all.
    pub proxy_port: Option<u16>,
    /// Everything on localhost is open (the owner's `allowLocalBinding`).
    pub local_binding: bool,
    /// The Keychain's Mach services are open to the command (T74): the owner's list and the gate's word for this one
    /// command, or the owner's switch for all. Shut by default.
    pub keychain: bool,
    /// Single files a command writes for Glut inside a folder it may not write (the shell's note of where a command
    /// ended, in the scratch folder that also holds the profile snapshot every later command sources): allowed after
    /// every deny, so nothing else of that folder opens with them.
    pub notes: Vec<PathBuf>,
    /// Where what a command made that the sandbox refuses goes (T59, Linux: [`scan`]), below `~/.glut`.
    pub quarantine: PathBuf,
    /// The folder holding what the Linux sandbox covers secrets with ([`bwrap::make_covers`]), below `~/.glut`: no
    /// command reaches it to change them.
    pub covers: PathBuf,
    /// Every git folder read-only to a command, the owner's choice ([`choices::Choices`]): no commit from here.
    pub git_read_only: bool,
    /// The owner's home folder, where the choices are read again ([`Policy::with_choices_now`]).
    pub home: PathBuf,
    /// A confined command's private home ([`Policy::confined`]): written in, never itself moved or replaced.
    pub confined_home: Option<PathBuf>,
    /// The command only reads in the working folder and those beside it ([`Policy::reading`]).
    pub reads: bool,
    /// The services of macOS the owner opened beside those every command reaches ([`services`]).
    pub services: Vec<String>,
    /// What a refused service is written to the system's log under, for the note that names it ([`asked`]).
    pub asks: Option<String>,
}

impl Policy {
    /// The policy for a run in `root` (resolved) by the owner whose home is `home`, with the owner's extra writable
    /// folders and extra secrets from the settings.
    pub fn new(
        root: &Path,
        home: &Path,
        extra_writable: &[PathBuf],
        extra_secrets: &[PathBuf],
    ) -> Self {
        let real = |path: PathBuf| path.opened().unwrap_or(path);
        // Never what a link leads to that a command may have put in the place of one of them ([`places`]).
        let opened = |path: &Path| places::opened(path, home).ok();
        let temporary = opened(&std::env::temp_dir());
        let user_folder = temporary.as_deref().and_then(places::user_folder);
        let mut writable: Vec<PathBuf> = temporary.into_iter().collect();
        if cfg!(unix) {
            writable.push(PathBuf::from("/private/tmp"));
        }
        writable.extend(user_folder);
        writable.extend(
            HOME_WRITABLE
                .iter()
                .filter_map(|rel| opened(&home.join(rel))),
        );
        writable.extend(extra_writable.iter().filter_map(|place| opened(place)));
        Policy {
            root: root.to_path_buf(),
            beside: Vec::new(),
            writable,
            writable_files: HOME_WRITABLE_FILES
                .iter()
                .filter_map(|rel| opened(&home.join(rel)))
                .collect(),
            // Glut's own folder in a moved home is no command's to write either (on macOS a read refused is not a
            // write refused): it would plant settings, servers or switched-off switches for the next session.
            write_denied: PROTECTED_IN_ROOT
                .iter()
                .map(|name| root.join(name))
                .chain(
                    moved_glut_home(home)
                        .into_iter()
                        .flat_map(|glut| glut_state(&real(glut.join(crate::providers::DIR)), root)),
                )
                .collect(),
            read_denied: secrets(home, extra_secrets),
            git_dirs: git_dirs(root),
            proxy_port: None,
            local_binding: false,
            keychain: false,
            notes: Vec::new(),
            quarantine: home.join(crate::providers::DIR).join("quarantine"),
            covers: home.join(crate::providers::DIR).join("sandbox"),
            git_read_only: false,
            home: home.to_path_buf(),
            confined_home: None,
            reads: false,
            services: Vec::new(),
            asks: None,
        }
        .with_choices_now()
    }

    /// This policy with `folders` beside the working folder (T60c), their repositories' git folders with them.
    pub fn with_beside(&self, folders: &[crate::folders::Folder]) -> Policy {
        let mut policy = self.clone();
        for folder in folders {
            policy.beside.push(folder.real.clone());
            policy
                .write_denied
                .extend(PROTECTED_IN_ROOT.iter().map(|name| folder.real.join(name)));
            for dir in &folder.git_dirs {
                if !policy.git_dirs.contains(dir) {
                    policy.git_dirs.push(dir.clone());
                }
            }
        }
        policy
    }

    /// The settings of programs a command may not read, for the preferences service beside the files they lie in: it
    /// hands them out by the program's name to whoever may read either.
    fn settings_denied(&self) -> String {
        let settings = self.home.join("Library/Preferences");
        let by_host = settings.join("ByHost");
        let mut out = String::new();
        for place in &self.read_denied {
            if settings.starts_with(place) || *place == by_host {
                return "(deny user-preference-read)\n".into();
            }
            let file = place.strip_prefix(&settings).ok().and_then(Path::to_str);
            let Some(file) = file.and_then(|file| file.strip_suffix(".plist")) else {
                continue;
            };
            let program = match file.strip_prefix("ByHost/") {
                // Those for this machine alone have its number behind the program's name.
                Some(file) => file.rsplit_once('.').map_or(file, |(program, _)| program),
                None => file,
            };
            let program = match program {
                // Those that hold for every program.
                ".GlobalPreferences" => "kCFPreferencesAnyApplication",
                program => program,
            };
            let program = quoted(Path::new(program));
            out.push_str(&format!(
                "(deny user-preference-read (preference-domain {program}))\n"
            ));
        }
        out
    }

    /// This policy for a confined command ([`Confinement`]): nothing written but the working folder, its own git
    /// folder and the private home — not the shared temporary folder, the package caches, the folders beside it nor
    /// the owner's extra writable places —, none of the services the owner opened, nothing read of what it hides, and
    /// no localhost beside the proxy. The home is taken as it was resolved when set: never resolved again, where the
    /// model may have put a link.
    pub fn confined(mut self, confined: &Confined) -> Policy {
        self.writable = vec![confined.home.clone()];
        self.read_denied.extend(confined.hidden.iter().cloned());
        self.local_binding = false;
        self.confined_home = Some(confined.home.clone());
        self.writable_files.clear();
        self.services.clear();
        self.beside.clear();
        self.git_dirs.retain(|dir| dir.starts_with(&self.root));
        // The owner's `/sandbox git read-only` keeps the owner's tools from running what a command planted in a git
        // folder; a confined command's git folder is its own clone's, which only Glut's git reads (hooks off) and
        // which holds its private home — kept read-only, no temporary file could be made.
        self.git_read_only = false;
        self
    }

    /// Keeps from what runs here the places `confinement` hides, beside this policy's own rules: neither read nor
    /// written, though an `allowWrite` of the owner's may hold them. Where Glut's home lies in the repository the copy
    /// does too, and must stay writable.
    pub(crate) fn withhold(&mut self, confinement: &Confinement) {
        let hidden = confinement.hidden();
        let shut = confinement.shut();
        let shut = hidden.iter().chain(&shut);
        let shut = shut.filter(|place| !self.root.starts_with(place)).cloned();
        self.write_denied.extend(shut);
        self.read_denied.extend(hidden);
    }

    /// This policy for a command that only reads in the working folder and those beside it, as another agent works in
    /// them: nothing written there but what a build fills ([`built`]), no git folder at all. The temporary folder and
    /// the package caches stay open, and the places the owner opened (`sandbox.allowWrite`).
    pub fn reading(mut self) -> Policy {
        self.reads = true;
        self
    }

    /// Before a command that only reads: the folders a build of the project would make are made ([`built::make_ready`]).
    pub(crate) fn make_ready(&self) {
        if self.reads {
            self.roots().for_each(|top| built::make_ready(top));
        }
    }

    /// Whether no command that only reads can take away what lies at the real path `path`: it is the project's, no
    /// build's folder, and nothing of it is a place the owner opened.
    pub(crate) fn keeps_from_readers(&self, path: &Path) -> bool {
        let mut own = self.roots().chain(&self.git_dirs);
        own.any(|dir| path.starts_with(dir))
            && !built::lies_in_one(path)
            && !self
                .opened()
                .any(|place| place.starts_with(path) || path.starts_with(place))
    }

    /// This policy with the owner's choices as they stand now ([`choices::Choices`], read before every command): a
    /// switch turned in another window holds from the next command on.
    pub fn with_choices_now(mut self) -> Policy {
        let choices = choices::Choices::in_force(&self.home);
        self.git_read_only = choices.git_read_only;
        self.services = choices.opened();
        self
    }

    /// The working folder and the folders beside it: where a command writes as in the run's own folder.
    fn roots(&self) -> impl Iterator<Item = &PathBuf> {
        std::iter::once(&self.root).chain(&self.beside)
    }

    /// The process running `program` (its arguments the caller adds) in this sandbox, starting in `cwd`. On Linux and
    /// Windows `found` is what [`scan::search`] found right before; on Linux `relay` is the socket of the bridge to the
    /// run's proxy.
    ///
    /// # Errors
    ///
    /// No sandbox here, or (Linux, Windows) the helper is a program a command may write — on Linux it runs inside the
    /// sandbox but outside its seccomp filter, on Windows a part of it even outside the sandbox, so a command that
    /// changed it would reach what is kept closed — or the search before the command did not see everything.
    #[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
    pub fn command(
        &self,
        program: &Path,
        cwd: &Path,
        found: &scan::Found,
        relay: Option<&Path>,
    ) -> Result<std::process::Command, String> {
        crate::programs::commands_write(self.roots().chain(&self.writable));
        #[cfg(target_os = "macos")]
        {
            // The profile goes in as an argument: nothing on disk for a command to change between two calls.
            let mut command = std::process::Command::new(SANDBOX_EXEC);
            // A git folder of another name (a bare repository among the fixtures) is held as a `.git` is.
            let mut policy = self.clone();
            policy.git_dirs.extend(found.unnamed_git_dirs.clone());
            command
                .arg("-p")
                .arg(policy.profile_over(found))
                .arg(program);
            Ok(command)
        }
        #[cfg(target_os = "linux")]
        {
            let bwrap = linux::ready()?;
            let helper = linux::helper_program().ok_or("no helper for the sandbox")?;
            self.can_run(found, helper)?;
            bwrap::make_covers(self);
            let mut command = std::process::Command::new(bwrap);
            let args = bwrap::arguments(self, found, helper, relay, cwd, program);
            if args.len() > bwrap::MOST_ARGUMENTS {
                return Err(format!(
                    "the folders hold too many files the sandbox has to cover one by one ({} `.env` files): no command \
                     runs until the user removed most of them",
                    found.env_files.len()
                ));
            }
            command.args(args);
            Ok(command)
        }
        #[cfg(windows)]
        {
            windows::ready()?;
            windows::command(self, program, found)
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
        {
            Err(unavailable().unwrap_or_default())
        }
    }

    /// Why no command runs over what the search `found`, through the program `helper` of Glut's own.
    #[cfg(any(target_os = "linux", windows))]
    fn can_run(&self, found: &scan::Found, helper: &Path) -> Result<(), String> {
        // What the search did not reach is not covered: no command, rather than one that reads a `.env`.
        if !found.complete {
            return Err(format!(
                "the folders hold more than {} entries: Glut cannot cover every .env file in them, so no command \
                 runs — work in a smaller folder, or take a folder beside this one away",
                scan::MAX_ENTRIES
            ));
        }
        let writable = self
            .roots()
            .chain(&self.writable)
            .chain(&self.git_dirs)
            .chain(&found.git_dirs);
        if let Some(place) = writable.into_iter().find(|place| helper.starts_with(place)) {
            return Err(format!(
                "{} lies in {}, where commands write: install glut elsewhere and start that one",
                helper.display(),
                place.display()
            ));
        }
        Ok(())
    }

    /// The Seatbelt profile, for folders nothing is known of yet ([`Policy::command`] searches them first).
    pub fn profile(&self) -> String {
        self.profile_over(&scan::Found::default())
    }

    /// The files secret `.env` links lead to that no command reads: the project's and the owner's, not the system's —
    /// nor what lies in a hidden folder, which Linux could not cover once more.
    fn linked_secrets<'a>(&'a self, found: &'a scan::Found) -> impl Iterator<Item = &'a PathBuf> {
        let home = self.home.opened().unwrap_or(self.home.clone());
        let links = found
            .held_links()
            .filter(|link| link.secret && !link.leads_elsewhere());
        links.map(|link| &link.real).filter(move |real| {
            let own = self.roots().any(|root| real.starts_with(root));
            let hidden = self.read_denied.iter().any(|place| {
                let mut opened = self.roots().filter(|root| root.starts_with(place));
                real.starts_with(place) && !opened.any(|root| real.starts_with(root))
            });
            (own || real.starts_with(&home)) && !hidden && real.is_file()
        })
    }

    /// Where the links among the protected names lead: written as little as the names themselves. Not where that holds
    /// a place a command may write (a `.vscode` linked to `.` would take the working folder along).
    fn linked_names<'a>(&'a self, found: &'a scan::Found) -> impl Iterator<Item = &'a PathBuf> {
        let names = found
            .held_links()
            .filter(|link| !link.secret && !link.leads_elsewhere());
        names.map(|link| &link.real).filter(|real| {
            let mut written = self.roots().chain(&self.writable);
            !written.any(|place| place.starts_with(real))
        })
    }

    /// The folders a build fills that one that only reads may write: none a protected name leads to.
    fn built<'a>(&'a self, found: &'a scan::Found) -> impl Iterator<Item = &'a PathBuf> {
        let linked: Vec<&PathBuf> = self.linked_names(found).collect();
        found
            .built
            .iter()
            .filter(move |dir| !linked.iter().any(|name| dir.starts_with(name)))
    }

    /// What a command that only reads ([`Policy::reading`]) may write in the folders it reads: what a build fills, and
    /// what the owner opened there.
    fn open_inside<'a>(&'a self, found: &'a scan::Found) -> impl Iterator<Item = &'a PathBuf> {
        self.opened().chain(self.built(found))
    }

    /// The places inside its folders the owner lets commands write (`sandbox.allowWrite`).
    fn opened(&self) -> impl Iterator<Item = &PathBuf> {
        self.writable.iter().filter(|place| {
            let mut own = self.roots().chain(&self.git_dirs);
            own.any(|dir| *place != dir && place.starts_with(dir))
        })
    }

    /// What no command moves, removes or replaces, `found` in the folders before it: a path rule holds a file by where
    /// it lies, so a folder moved out of the working one (`mv web $TMPDIR/w`) would leave the rules of what lies in it
    /// behind — its `.env` read, its `.git/config` written, the folder moved back (security audit 2026-12-24). So each
    /// folder on the way to something held stays where it is, the working folder itself too.
    fn stays(&self, found: &scan::Found) -> std::collections::BTreeSet<PathBuf> {
        // Where it only reads, a build's folder is what could give way to a link of its name.
        let built: Vec<&PathBuf> = self.built(found).filter(|_| self.reads).collect();
        let own = self.roots().chain(&self.git_dirs);
        let writable: Vec<&PathBuf> = own
            .filter(|_| !self.reads)
            .chain(&self.writable)
            .chain(built.iter().copied())
            .collect();
        // What lies in no writable place is moved by nobody as it is.
        let movable = |path: &Path| writable.iter().any(|place| path.starts_with(place));
        let secrets = found.env_files.iter();
        let secrets = secrets.filter(|file| is_secret_env(file) || scan::is_known(file));
        let hops = found.held_links().flat_map(|link| &link.hops);
        let hops = hops.map(|hop| &hop.path);
        let whole = self
            .roots()
            .chain(&self.git_dirs)
            .chain(&self.read_denied)
            .chain(&self.write_denied)
            .chain(secrets)
            .chain(self.linked_secrets(found))
            .chain(self.linked_names(found))
            .chain(hops)
            .chain(built)
            // A mount on Linux; macOS' profile names it itself.
            .chain(self.confined_home.as_ref().filter(|_| cfg!(windows)));
        // Of these only the way there: each has rules of its own.
        let ways = found.guarded.keys().filter_map(|path| path.parent());
        let mut stays = std::collections::BTreeSet::new();
        for path in whole.map(PathBuf::as_path).chain(ways) {
            for step in path.ancestors().take_while(|step| movable(step)) {
                // The rest of the way is in already.
                if !stays.insert(step.to_path_buf()) {
                    break;
                }
            }
        }
        stays
    }

    /// No link, and no file by a second name, in the place of what a command may write, nor of a folder on the way
    /// there it could move: the next session would find it there. No barrier — two names swapped in one call pass it —
    /// but [`places`] is, which opens none: this keeps a command from closing the owner's cache by accident. What is
    /// there may be removed and made anew; of what is not, only the caches are known to be folders.
    fn keep_from_links(&self, out: &mut String) {
        for place in self.writable.iter().chain(&self.writable_files) {
            let is_one = |rels: &[&str]| rels.iter().any(|rel| place.ends_with(rel));
            let kind = match place.symlink_metadata() {
                Ok(meta) if meta.is_dir() => "DIRECTORY",
                Ok(meta) if meta.is_file() => "REGULAR-FILE",
                Err(_) if is_one(&HOME_WRITABLE) => "DIRECTORY",
                Err(_) if is_one(&HOME_WRITABLE_FILES) => "REGULAR-FILE",
                _ => continue,
            };
            let own = self.roots().chain(&self.git_dirs).chain(&self.writable);
            let around = own.filter(|dir| place.starts_with(dir));
            let outermost = around.min_by_key(|dir| dir.components().count());
            // The way to it, as far as a command writes there, in any case: it may be made anew in another one.
            let Some(above) = outermost.unwrap_or(place).parent() else {
                continue;
            };
            let mut way = regex_escape(above).trim_end_matches('/').to_owned();
            let names = place.strip_prefix(above).unwrap_or(place).components();
            let last = names.clone().count().saturating_sub(1);
            for (at, name) in names.enumerate() {
                way.push('/');
                way.push_str(&any_case(&name.as_os_str().to_string_lossy()));
                let kind = if at == last { kind } else { "DIRECTORY" };
                out.push_str(&format!(
                    "(deny file-write-create (require-all (regex #\"^{way}$\") (require-not (vnode-type {kind}))))\n"
                ));
            }
        }
    }

    /// [`Policy::stays`] as rules, and no file system put over a folder: an image a command brings would hold a
    /// `.git/config` of its own there.
    fn hold(&self, found: &scan::Found, out: &mut String) {
        let mut stays = self.stays(found);
        let few = stays.len() <= MOST_STAYING;
        if !few {
            // However much a command puts into the folder, what is held whatever lies there stays named.
            stays = self.stays(&scan::Found {
                links: found.links.clone(),
                under_way: found.under_way.clone(),
                ..scan::Found::default()
            });
        }
        out.push_str("(deny file-write-unlink file-write-create\n");
        for path in &stays {
            out.push_str(&format!("  (literal {})\n", quoted(path)));
        }
        out.push_str(")\n");
        if !few {
            // Too many to name: then no folder and no `.env` file moves at all.
            for root in self.roots() {
                let root = regex_escape(root);
                out.push_str(&format!(
                    "(deny file-write-unlink\n  (require-all (vnode-type DIRECTORY) (regex #\"^{root}(/.*)?$\"))\n  \
                     (regex #\"^{root}/(.*/)?{ENV_FILES_PATTERN}$\"))\n"
                ));
            }
        }
        // Where an image goes of its own accord it covers nothing, unless a working folder lies there.
        out.push_str("(deny file-mount)\n(allow file-mount (regex #\"^/Volumes/[^/]+$\"))\n(deny file-mount\n");
        for step in self.roots().flat_map(|root| root.ancestors()) {
            out.push_str(&format!("  (literal {})\n", quoted(step)));
        }
        out.push_str(")\n");
        // A folder cloned whole comes with everything in it, and the system asks for the folder alone: what no command
        // reads (`~/.ssh`, another project's `.env`) would lie open in the copy (security audit 2026-12-24). A tool
        // refused copies file by file, as over two volumes. A snapshot of the disk would show it all once more.
        out.push_str("(deny file-clone (vnode-type DIRECTORY))\n(deny fs-snapshot*)\n");
    }

    /// [`Policy::profile`] over folders in which `found` was found. Later rules win over earlier ones: the broad allows
    /// come first, the narrow denies last.
    fn profile_over(&self, found: &scan::Found) -> String {
        let mut out = String::from("(version 1)\n(allow default)\n");
        // Writing: nothing, then the allowed places, then the protected parts of them.
        out.push_str("(deny file-write*)\n(allow file-write*\n");
        let own: Vec<&PathBuf> = self.roots().chain(&self.git_dirs).collect();
        for dir in own.iter().filter(|_| !self.reads) {
            out.push_str(&format!("  (subpath {})\n", quoted(dir)));
        }
        for dir in &self.writable {
            out.push_str(&format!("  (subpath {})\n", quoted(dir)));
        }
        for file in &self.writable_files {
            out.push_str(&format!("  (literal {})\n", quoted(file)));
        }
        out.push_str("  (regex #\"^/dev/(null|zero|fd/[0-9]+|stdout|stderr)$\"))\n");
        if self.reads {
            // Also where the folder lies in one that is written (the temporary one), and what is written lies in it.
            out.push_str("(deny file-write*\n");
            for dir in &own {
                out.push_str(&format!("  (subpath {})\n", quoted(dir)));
            }
            out.push_str(")\n");
            for place in self.open_inside(found) {
                out.push_str(&format!(
                    "(allow file-write* (subpath {}))\n",
                    quoted(place)
                ));
            }
        }
        // A folder with `HEAD`, `objects` and `refs` is a repository to git whatever its name, and the owner's next
        // `git status` in it runs what its `config` says: no file or link becomes a `HEAD` but in a `.git` and the
        // repository's own git folders. A folder may be called `head`; one with those parts moved in whole is found
        // by the check after the command ([`scan`]).
        for root in self.roots() {
            let root = regex_escape(root);
            let (head, git) = (any_case("HEAD"), any_case(".git"));
            out.push_str(&format!(
                "(deny file-write* (require-all\n  (regex #\"^{root}/(.*/)?{head}$\")\n  \
                 (require-not (vnode-type DIRECTORY))))\n"
            ));
            if !self.reads {
                out.push_str(&format!(
                    "(allow file-write* (regex #\"^{root}/(.*/)?{git}/(.*/)?{head}$\"))\n"
                ));
            }
        }
        // Each a rule of its own: an `allow` without a place would open everything.
        for dir in self.git_dirs.iter().filter(|_| !self.reads) {
            out.push_str(&format!("(allow file-write* (subpath {}))\n", quoted(dir)));
        }
        // Inside the working folder, a protected name at any depth and in any case: a project below the top keeps its
        // own `.cargo/config.toml` or `.vscode/tasks.json` that the owner's next build or editor there obeys, and a
        // command can build such a path the gate never reads (`d=.cargo; cp x sub/$d/config.toml`, security audit
        // 2026-11-03). Except a package's `.vscode` where packages are unpacked ([`PACKAGED`]).
        let root = regex_escape(&self.root);
        let (packages, packaged) = (any_case(PACKAGES), any_case(PACKAGED));
        let names: Vec<String> = PROTECTED_IN_ROOT
            .iter()
            .map(|name| any_case(name))
            .collect();
        out.push_str(&format!(
            "(deny file-write*\n  (regex #\"^{root}/(.*/)?({})(/.*)?$\"))\n",
            names.join("|")
        ));
        if !self.reads {
            out.push_str(&format!(
                "(allow file-write*\n  (regex #\"^{root}/(.*/)?{packages}/(.*/)?{packaged}(/.*)?$\"))\n"
            ));
        }
        out.push_str("(deny file-write*\n");
        for path in &self.write_denied {
            out.push_str(&format!("  (subpath {})\n", quoted(path)));
        }
        if self.git_read_only {
            // The owner's choice: no git folder written, the repository's own nor any in the roots.
            for dir in &self.git_dirs {
                out.push_str(&format!("  (subpath {})\n", quoted(dir)));
            }
            // In any case: macOS volumes do not tell `.GIT` from `.git`.
            let git = any_case(".git");
            for root in self.roots() {
                let root = regex_escape(root);
                out.push_str(&format!("  (regex #\"^{root}/(.*/)?{git}(/.*)?$\")\n"));
            }
        }
        for dir in &self.git_dirs {
            for part in GIT_RUNS {
                out.push_str(&format!("  (subpath {})\n", quoted(&dir.join(part))));
            }
            // A submodule's or another worktree's own git folder runs code the same way; and the folders themselves
            // stay where they are.
            let dir = regex_escape(dir);
            out.push_str(&format!(
                "  (regex #\"^{dir}/(modules|worktrees)/.+/{GIT_RUNS_PATTERN}$\")\n"
            ));
            out.push_str(&format!("  (regex #\"^{dir}{GIT_FOLDERS_PATTERN}$\")\n"));
        }
        // Inside the working folder, at any depth: every `.git` — folder or file, existing or new — is neither created,
        // moved nor removed (a new one, or a `.git` file pointing at a writable folder, would bring its own config;
        // `git init` there fails, by design), nor any git folder's runnable parts; and direnv's `.envrc`.
        // In a folder beside the working one — often one holding many projects — a protected name at any depth, in
        // any case: a script can build a path the rules never read (`.vscode/tasks.json` of a project in it).
        for root in &self.beside {
            let root = regex_escape(root);
            let names: Vec<String> = PROTECTED_IN_ROOT
                .iter()
                .chain(&[".jj"])
                .map(|name| any_case(name))
                .collect();
            out.push_str(&format!(
                "  (regex #\"^{root}/(.*/)?({})(/.*)?$\")\n",
                names.join("|")
            ));
            // Its git folders' runnable parts in any case too: a new `.GIT/hooks` is git's `.git/hooks` there.
            let git = any_case(".git");
            let runs =
                any_case("config|config.worktree|hooks|info|commondir|gitdir").replace("\\|", "|");
            out.push_str(&format!(
                "  (regex #\"^{root}/(.*/)?{git}/((modules|worktrees)/.+/)?({runs})(/.*)?$\")\n"
            ));
        }
        for root in self.roots() {
            let root = regex_escape(root);
            out.push_str(&format!(
                "  (regex #\"^{root}/(.*/)?\\.git/((modules|worktrees)/.+/)?{GIT_RUNS_PATTERN}$\")\n"
            ));
            out.push_str(&format!(
                "  (regex #\"^{root}/(.*/)?\\.git{GIT_FOLDERS_PATTERN}$\")\n"
            ));
            out.push_str(&format!("  (regex #\"^{root}/(.*/)?\\.envrc$\")\n"));
            let (jj, runs) = (any_case(".jj"), JJ_RUNS.map(any_case).join("|"));
            out.push_str(&format!("  (regex #\"^{root}/(.*/)?{jj}(/({runs}))?$\")\n"));
        }
        out.push_str(")\n");
        self.keep_from_links(&mut out);
        // A confined home is written in, never moved, removed or replaced by a link of the command's.
        if let Some(home) = &self.confined_home {
            out.push_str(&format!(
                "(deny file-write-unlink file-write-create (literal {}))\n",
                quoted(home)
            ));
        }
        if !self.notes.is_empty() {
            out.push_str("(allow file-write*\n");
            for note in &self.notes {
                out.push_str(&format!("  (literal {})\n", quoted(note)));
            }
            out.push_str(")\n");
        }
        // The system judges a write by where a link leads, past every rule above that goes by the name.
        let linked: Vec<&PathBuf> = self.linked_names(found).collect();
        if !linked.is_empty() {
            out.push_str("(deny file-write*\n");
            for path in linked {
                out.push_str(&format!("  (subpath {})\n", quoted(path)));
            }
            out.push_str(")\n");
        }
        self.hold(found, &mut out);
        // Reading: everything but the secrets and every `.env` file — of the owner's other projects too, first, so
        // that the packages in the caches a build fills (one may ship its `.env`) are read whole.
        if self.home.is_absolute() {
            let home = self.home.opened().unwrap_or(self.home.clone());
            out.push_str(&format!(
                "(deny file-read*\n  (regex #\"^{}/(.*/)?{ENV_FILES_PATTERN}$\"))\n(allow file-read*\n",
                regex_escape(&home)
            ));
            for cache in HOME_WRITABLE {
                out.push_str(&format!("  (subpath {})\n", quoted(&home.join(cache))));
            }
            out.push_str(")\n");
        }
        out.push_str("(deny file-read*\n");
        for path in &self.read_denied {
            out.push_str(&format!("  (subpath {})\n", quoted(path)));
        }
        out.push_str(")\n");
        out.push_str(&self.settings_denied());
        // A working folder inside a hidden one — a Studio session's worktree lives in `~/.axiomata/worktrees` — is read
        // again, and only it: the rest of the hidden folder stays hidden, and a secret inside the working folder too.
        if self
            .read_denied
            .iter()
            .any(|hidden| self.root != *hidden && self.root.starts_with(hidden))
        {
            out.push_str(&format!(
                "(allow file-read*\n  (subpath {}))\n",
                quoted(&self.root)
            ));
            // The folders on the way there, as entries only (no listing, no content): a program that resolves where
            // it is — git, `pwd -P` — looks at each of them.
            let ways: Vec<&Path> = self
                .root
                .ancestors()
                .skip(1)
                .filter(|way| {
                    self.read_denied
                        .iter()
                        .any(|hidden| way.starts_with(hidden))
                })
                .collect();
            out.push_str("(allow file-read-metadata\n");
            for way in ways {
                out.push_str(&format!("  (literal {})\n", quoted(way)));
            }
            out.push_str(")\n");
            let inside: Vec<&PathBuf> = self
                .read_denied
                .iter()
                .filter(|hidden| hidden.starts_with(&self.root))
                .collect();
            if !inside.is_empty() {
                out.push_str("(deny file-read*\n");
                for path in inside {
                    out.push_str(&format!("  (subpath {})\n", quoted(path)));
                }
                out.push_str(")\n");
            }
        }
        // Their size and time are no secret, and git asks for them: a project with an `.env.example` in its commits
        // could neither switch a branch nor stash.
        for rule in ["deny file-read*", "allow file-read-metadata"] {
            out.push_str(&format!("({rule}\n"));
            for root in self.roots() {
                let root = regex_escape(root);
                out.push_str(&format!(
                    "  (regex #\"^{root}/(.*/)?{ENV_FILES_PATTERN}$\")\n"
                ));
            }
            for real in self.linked_secrets(found) {
                out.push_str(&format!("  (literal {})\n", quoted(real)));
            }
            out.push_str(")\n");
        }
        // Driving other applications: not from here.
        out.push_str("(deny process-exec\n");
        for tool in OUTSIDE_TOOLS {
            out.push_str(&format!("  (literal \"{tool}\")\n"));
        }
        out.push_str(")\n");
        out.push_str(NOT_BY_OTHERS);
        // Signals only within the sandbox: a command may stop what it started, never the owner's other programs.
        // (`(target others)` does not do this — tried on macOS 2026-10-13; `same-sandbox` does.)
        out.push_str("(deny signal)\n(allow signal (target same-sandbox))\n");
        // Another program's arguments and environment — a key in Glut's own, or in the owner's shell — are the
        // system's to hand to any process of the same user (measured on macOS 27.2.1, 2026-12-23): closed only by
        // these three rules together. `same-sandbox` rather than `self`, so that `pkill -f`, `lsof` and a test runner
        // still see what the command started; without the exception programs abort as they ask about themselves.
        out.push_str(
            "(deny process-info-pidinfo)\n(allow process-info-pidinfo (target same-sandbox))\n\
             (deny sysctl-read (sysctl-name-prefix \"kern.procargs\"))\n",
        );
        // The services: the short list, the owner's own, and the Keychain's where this command was given it (T74) — a
        // stored key or sign-in is reached through securityd, past every file rule above.
        out.push_str(&services::rules(
            &self.services,
            self.keychain,
            self.asks.as_deref(),
        ));
        // The network: only the run's proxy — not the other services on this machine (the Opencode service, a
        // database), unless the owner opened localhost.
        out.push_str("(deny network*)\n");
        if self.local_binding {
            out.push_str("(allow network-outbound (remote ip \"localhost:*\"))\n");
            out.push_str("(allow network-bind network-inbound (local ip \"localhost:*\"))\n");
        } else if let Some(port) = self.proxy_port {
            out.push_str(&format!(
                "(allow network-outbound (remote ip \"localhost:{port}\"))\n"
            ));
        }
        out
    }
}

/// The repository's git folders for `root`: its own (`git rev-parse --absolute-git-dir`, for a worktree inside the main
/// repository's `.git/worktrees/`) and the common one (the main repository's `.git`). None outside a repository.
pub(crate) fn git_dirs(root: &Path) -> Vec<PathBuf> {
    // Git reads the repository's `config` for this, and what that includes may lie on another machine: on Windows it
    // would sign the user in there, for a folder nobody trusted yet.
    if cfg!(windows) {
        return crate::repository::folders(root);
    }
    let ask = |flag: &str| {
        crate::programs::own("git", root)
            .arg("-C")
            .arg(root)
            .args(["rev-parse", flag])
            .output()
            .ok()
            .filter(|out| out.status.success())
            .and_then(|out| String::from_utf8(out.stdout).ok())
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty())
    };
    let mut dirs = Vec::new();
    for flag in ["--absolute-git-dir", "--git-common-dir"] {
        if let Some(text) = ask(flag) {
            let path = PathBuf::from(&text);
            let path = if path.is_absolute() {
                path
            } else {
                root.join(path)
            };
            let path = path.real().unwrap_or(path);
            if !dirs.contains(&path) {
                dirs.push(path);
            }
        }
    }
    dirs
}

/// The most folders and files a profile names one by one ([`Policy::stays`]): it is an argument, and those are bounded.
const MOST_STAYING: usize = 3_000;

/// What follows `.env.` in a template a project shares: nothing secret, and git replaces it as a branch changes.
const ENV_TEMPLATES: [&str; 5] = ["example", "sample", "template", "dist", "defaults"];

/// Whether the sandbox keeps a command from making `path`, read from the top of the working folder: for what else may
/// bring one in, a branch merged there. By its names alone — a git folder of another name shows only in what lies
/// beside it. On Windows no path either that the system reads as another: the name it says is not the one it opens.
pub fn keeps_out(path: &str) -> bool {
    if crate::paths::is_read_otherwise(path) {
        return true;
    }
    let parts: Vec<String> = path.split('/').map(folded).collect();
    let mut packages = false;
    for part in &parts {
        let named = PROTECTED_IN_ROOT.contains(&part.as_str()) && !(packages && part == PACKAGED);
        if named || [".git", ".jj", ".envrc"].contains(&part.as_str()) {
            return true;
        }
        packages |= part == PACKAGES;
    }
    parts.last().is_some_and(|name| scan::is_env(name)) && is_secret_env(Path::new(path))
}

/// Whether an `.env` file may hold the owner's secret: no template, and none an unpacked package ships.
fn is_secret_env(file: &Path) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let template = name
        .rsplit('.')
        .next()
        .is_some_and(|last| ENV_TEMPLATES.contains(&last.to_ascii_lowercase().as_str()));
    let packaged = file.components().any(|part| part.as_os_str() == PACKAGES);
    !template && !packaged
}

/// `name` as protected names are compared: folded as APFS folds a name, whole — the long s, the Kelvin sign and the
/// ligatures too (`.vſcode` opens `.vscode`, `conﬁg` opens `config`; measured over every character on macOS 27:
/// [`FOLDS`] is all that opens a name in ASCII). The same on Linux, so a name refused on one system is refused on the
/// other (a casefolded ext4 folder, or a copy onto APFS). Windows cuts dots and spaces off a name's end (`.git.` opens
/// `.git`), so there they are cut off here too.
pub fn folded(name: &str) -> String {
    let name = if cfg!(windows) {
        name.trim_end_matches(['.', ' '])
    } else {
        name
    };
    if name.is_ascii() {
        return name.to_ascii_lowercase();
    }
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if let Some((plain, _)) = FOLDS.iter().find(|(_, one)| *one == c) {
            out.push_str(plain);
            continue;
        }
        // Down, up and down again is Unicode's full fold.
        let fold: String = c
            .to_lowercase()
            .flat_map(char::to_uppercase)
            .flat_map(char::to_lowercase)
            .collect();
        // A letter no disk takes for one of ASCII's, though its capital is one (`ı`).
        if fold.is_ascii() && !c.is_ascii() {
            out.push(c);
        } else {
            out.push_str(&fold);
        }
    }
    out
}

/// What APFS opens a name in ASCII by, beside the case: the letters and what stands for them.
const FOLDS: [(&str, char); 11] = [
    ("s", '\u{17F}'),
    ("k", '\u{212A}'),
    ("ss", '\u{DF}'),
    ("ss", '\u{1E9E}'),
    ("ff", '\u{FB00}'),
    ("fi", '\u{FB01}'),
    ("fl", '\u{FB02}'),
    ("ffi", '\u{FB03}'),
    ("ffl", '\u{FB04}'),
    ("st", '\u{FB05}'),
    ("st", '\u{FB06}'),
];

/// `name` as an SBPL regex matching it in any case (`.vscode` → `\.[vV](…)…`) and by each of [`FOLDS`]: macOS volumes
/// do not tell them apart.
fn any_case(name: &str) -> String {
    let mut out = String::new();
    let mut rest = name;
    while let Some(c) = rest.chars().next() {
        // The letters more than one of which a single character may stand for, taken together.
        let run = rest
            .find(|c: char| !"filstFILST".contains(c))
            .unwrap_or(rest.len());
        let (now, later) = rest.split_at(run.max(c.len_utf8()));
        rest = later;
        if run > 0 {
            match spellings(&now.to_ascii_lowercase()).as_slice() {
                [only] => out.push_str(only),
                ways => out.push_str(&format!("({})", ways.join("|"))),
            }
        } else if c.eq_ignore_ascii_case(&'k') {
            out.push_str("(k|K|\u{212A})");
        } else if c.is_ascii_alphabetic() {
            out.push_str(&either_case(c));
        } else if "\\.^$|?*+()[]{}\"".contains(c) {
            out.push('\\');
            out.push(c);
        } else {
            out.push(c);
        }
    }
    out
}

fn either_case(c: char) -> String {
    format!("[{}{}]", c.to_ascii_lowercase(), c.to_ascii_uppercase())
}

/// Every way to write `letters` (small ones) with [`FOLDS`], as regexes.
fn spellings(letters: &str) -> Vec<String> {
    let Some(first) = letters.chars().next() else {
        return vec![String::new()];
    };
    let mut ways: Vec<String> = spellings(&letters[1..])
        .iter()
        .map(|rest| format!("{}{rest}", either_case(first)))
        .collect();
    for (plain, one) in FOLDS {
        if let Some(rest) = letters.strip_prefix(plain) {
            ways.extend(spellings(rest).iter().map(|rest| format!("{one}{rest}")));
        }
    }
    ways
}

/// A path as an SBPL string literal.
fn quoted(path: &Path) -> String {
    let text = path.to_string_lossy();
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A path as a literal inside an SBPL regex.
fn regex_escape(path: &Path) -> String {
    let mut out = String::new();
    for c in path.to_string_lossy().chars() {
        if "\\.^$|?*+()[]{}\"".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn a_hidden_place_stays_hidden_without_a_confinement() {
        let confinement = Confinement::default();
        assert!(confinement.hidden().is_empty() && confinement.get().is_none());
        let place = std::env::temp_dir();
        confinement.hide(vec![place.clone()]);
        let real = place.real().unwrap();
        assert_eq!(confinement.hidden(), vec![real]);
        assert!(confinement.get().is_none(), "hiding confines nothing");
        assert_eq!(
            confinement.clone().hidden().len(),
            1,
            "shared with its clones"
        );
    }

    #[test]
    fn a_moved_glut_home_is_shut_but_a_working_folder_inside_it_stays_writable() {
        let glut = Path::new("/nowhere/glut-home/.glut");
        assert_eq!(
            glut_state(glut, Path::new("/nowhere/project")),
            [glut.to_path_buf()]
        );
        let worktree = glut.join("worktrees/arena-1");
        let parts = glut_state(glut, &worktree);
        assert!(
            !parts.iter().any(|part| worktree.starts_with(part)),
            "the worktree itself is writable"
        );
        assert!(
            parts.contains(&glut.join("settings.json"))
                && parts.contains(&glut.join("credentials.json"))
                && parts.contains(&glut.join("plugins")),
            "the plugins' machine code is Glut's to write alone"
        );
    }

    #[test]
    fn a_moved_glut_home_keeps_its_own_folder_closed_too() {
        let user = Path::new("/nowhere/user");
        let glut = Path::new("/nowhere/glut-home");
        let found = secrets_in(user, Some(glut), &[]);
        for rel in [".ssh", ".aws", ".glut", ".axiomata", ".lohe"] {
            assert!(found.contains(&user.join(rel)), "{rel} of the user's home");
            assert!(found.contains(&glut.join(rel)), "{rel} of Glut's home");
        }
        assert_eq!(
            secrets_in(user, Some(user), &[]).len(),
            HOME_SECRETS.len(),
            "one home, listed once"
        );
    }

    /// A fresh folder for a test, resolved (Seatbelt sees `/private/var/…`, not `/var/…`).
    pub(super) fn temp(name: &str) -> PathBuf {
        // Numbered too: Linux's clock can give two tests at once the same moment, and two tests share a name.
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "glut-sandbox-{name}-{}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        crate::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.real().unwrap()
    }

    /// Whether the scripts here run in a sandbox: `sh` runs them. What they try, PowerShell tries on Windows
    /// (`crates/glut-tui/tests/windows_sandbox.rs`).
    pub(super) fn tried() -> bool {
        cfg!(unix) && available()
    }

    /// Runs `script` with `sh` in the sandbox of `policy`, in its working folder, as Glut runs a command there — on
    /// Linux with the search before it and what it made that the sandbox refuses moved away after, the note of that
    /// appended ([`scan::Watch`]); stdout and stderr together.
    pub(super) fn sandboxed(policy: &Policy, script: &str) -> String {
        sandboxed_relayed(policy, script, None)
    }

    /// [`sandboxed`] with the Linux sandbox's way to the proxy at `relay`.
    fn sandboxed_relayed(policy: &Policy, script: &str, relay: Option<&Path>) -> String {
        let linux = cfg!(target_os = "linux");
        // As the shell does: both systems search before a command and check after it.
        let searched = linux || cfg!(target_os = "macos");
        let found = if searched {
            scan::search(&policy.root, &policy.beside, &policy.git_dirs)
        } else {
            scan::Found::default()
        };
        let out = policy
            .command(Path::new("/bin/sh"), &policy.root, &found, relay)
            .unwrap()
            .args(["-c", script])
            .current_dir(&policy.root)
            .output()
            .unwrap();
        let settled = searched
            .then(|| scan::Watch::new(policy, found).settle())
            .flatten()
            .unwrap_or_default();
        format!(
            "{}{}{settled}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    }

    /// Whether `out` tells a write was refused: at once (`REFUSED`, the script's own word), or — Linux, for a path
    /// that was not there — moved away right after.
    fn refused(out: &str) -> bool {
        out.contains("REFUSED") || out.contains("refused by the sandbox")
    }

    /// T61: a confined policy writes its folder, its own git folder and the private home alone — the owner's
    /// read-only switch for git folders aside, since that home lies in the clone's own.
    #[test]
    fn a_confined_policy_keeps_its_folder_and_private_home_alone() {
        let root = PathBuf::from("/w/clone");
        let home = PathBuf::from("/h");
        let mut policy = Policy::new(&root, &home, &[PathBuf::from("/extra")], &[]);
        policy.git_dirs = vec![root.join(".git"), PathBuf::from("/owner/.git")];
        policy.beside = vec![PathBuf::from("/beside")];
        policy.git_read_only = true;
        let private = root.join(".git/glut-home");
        let owner = PathBuf::from("/owner");
        policy.local_binding = true;
        policy.services = vec!["org.example.opened".into()];
        let confined = policy.confined(&Confined {
            home: private.clone(),
            hidden: vec![owner.clone()],
        });
        assert_eq!(confined.writable, std::slice::from_ref(&private));
        assert!(confined.read_denied.contains(&owner) && !confined.local_binding);
        assert!(confined.writable_files.is_empty() && confined.beside.is_empty());
        assert_eq!(confined.git_dirs, [root.join(".git")]);
        assert!(!confined.git_read_only);
        let profile = confined.profile();
        for owners in ["/owner/.git", "/extra", "org.example.opened"] {
            assert!(!profile.contains(owners), "{owners}: {profile}");
        }
        let environment = Confinement::default();
        assert!(environment.environment().is_empty());
    }

    #[test]
    fn denied_settings_are_named_by_their_program() {
        let of = |places: &[&str]| {
            let settings = PathBuf::from("/h/Library/Preferences");
            let policy = Policy {
                home: PathBuf::from("/h"),
                read_denied: places.iter().map(|place| settings.join(place)).collect(),
                ..Policy::default()
            };
            policy.settings_denied()
        };
        let one = |program: &str| {
            format!("(deny user-preference-read (preference-domain \"{program}\"))\n")
        };
        assert_eq!(of(&["org.a.plist", "netlify"]), one("org.a"));
        assert_eq!(of(&["ByHost/org.a.b.0A-1B.plist"]), one("org.a.b"));
        let every = one("kCFPreferencesAnyApplication");
        assert_eq!(of(&[".GlobalPreferences.plist"]), every);
        for all in ["", "ByHost", "/h/Library", "/h"] {
            assert_eq!(of(&[all]), "(deny user-preference-read)\n", "{all}");
        }
    }

    #[test]
    fn the_profile_names_every_place_quoted_and_escaped() {
        let policy = Policy {
            root: PathBuf::from("/w/a \"b\""),
            writable: vec![PathBuf::from("/tmp/x")],
            ..Policy::default()
        };
        let profile = policy.profile();
        assert!(
            profile.contains("(subpath \"/w/a \\\"b\\\"\")"),
            "{profile}"
        );
        assert!(
            profile.contains(
                "(regex #\"^/w/a \\\"b\\\"/(.*/)?(\\.[eE][nN][vV](\\..*)?|[^/]*\\.[eE][nN][vV]|\\.[eE][nN][vV][rR][cC](\\..*)?)$\")"
            ),
            "{profile}"
        );
        assert!(profile.contains("(allow signal (target same-sandbox))"));
        assert!(
            profile.contains("(literal \"/usr/bin/osascript\")")
                && profile.contains("(literal \"/bin/launchctl\")"),
            "{profile}"
        );
        assert!(
            !profile.contains("allow network"),
            "no proxy, no network: {profile}"
        );
        assert!(regex_escape(Path::new("/a.b+c")).ends_with("a\\.b\\+c"));
    }

    /// Measured on APFS over every character (2026-12-24): no other opens a name in ASCII.
    #[test]
    fn a_name_folds_to_ascii_by_what_the_disk_takes_for_it_alone() {
        for c in '\u{80}'..=char::MAX {
            let known = FOLDS.iter().find(|(_, one)| *one == c);
            let fold = folded(&c.to_string());
            assert_eq!(known.is_some(), fold.is_ascii(), "{c:?} folds to {fold}");
            assert!(known.is_none_or(|(plain, _)| *plain == fold), "{c:?}");
        }
        assert_eq!(folded(".V\u{17F}CODE/Con\u{FB01}g"), ".vscode/config");
        assert_eq!(folded(".g\u{131}t"), ".g\u{131}t");
        let matches = |name: &str, written: &str| {
            let pattern = format!("^(?:{})$", any_case(name));
            regex::Regex::new(&pattern).unwrap().is_match(written)
        };
        for written in ["config.toml", "CONFIG.TOML", "con\u{FB01}g.toml"] {
            assert!(matches("config.toml", written), "{written}");
        }
        for written in ["\u{DF}t", "s\u{FB06}", "\u{17F}\u{FB05}", "SST", "st"] {
            assert_eq!(
                matches("sst", written),
                folded(written) == "sst",
                "{written}"
            );
        }
        for written in ["o\u{FB03}ce", "o\u{FB00}ice", "of\u{FB01}ce", "OFFICE"] {
            assert!(matches("office", written), "{written}");
        }
        assert!(!matches("config.toml", "configxtoml") && !matches(".git", ".g\u{131}t"));
    }

    /// Security audit 2026-11-03: below the working folder's top a protected name is refused as at it — a build or an
    /// editor there obeys it —, but not inside what a package manager fills; a `.git` or an `.envrc` there still is.
    #[test]
    fn a_protected_name_is_refused_at_any_depth_but_in_a_dependency_folder() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("home"), temp("root"));
        std::fs::create_dir_all(root.join("crates/foo")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        let policy = Policy::new(&root, &home, &[], &[]);
        let write = |path: &str| {
            sandboxed(
                &policy,
                &format!(
                    "mkdir -p \"$(dirname {path})\" && echo x > {path} && echo wrote || echo REFUSED"
                ),
            )
        };
        for path in [
            "crates/foo/.cargo/config.toml",
            "crates/foo/.VSCODE/tasks.json",
            "crates/foo/opencode.json",
            "node_modules/pkg/.envrc",
            "node_modules/pkg/.cargo/config.toml",
            "target/p/.cargo/config.toml",
            "venv/p/.claude/settings.json",
            "crates/foo/.v\u{17F}code/tasks.json",
            ".jj/repo/con\u{FB01}g.toml",
        ] {
            let out = write(path);
            assert!(refused(&out), "{path}: {out}");
        }
        for path in [
            "crates/foo/src.rs",
            "node_modules/pkg/.vscode/settings.json",
        ] {
            let out = write(path);
            assert!(out.contains("wrote") && !refused(&out), "{path}: {out}");
        }
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&home);
    }

    /// A folder made outside the working one and moved in whole passes Seatbelt's path rules (a rename is judged by
    /// where it lands): the check after the command moves what it brought that the sandbox refuses (review 2026-11-04).
    #[cfg(unix)]
    #[test]
    fn a_protected_name_moved_in_inside_a_folder_is_moved_away_after_the_command() {
        // Root lists a folder whatever its rights are: nothing hides from it.
        if !tried() || rustix::process::geteuid().is_root() {
            return;
        }
        let (home, root) = (temp("home"), temp("root"));
        std::fs::create_dir_all(root.join("crates")).unwrap();
        let outside = temp("outside");
        // The temporary folder every command writes holds `outside` too.
        let policy = Policy::new(&root, &home, &[], &[]);
        let out = sandboxed(
            &policy,
            &format!(
                "mkdir -p {o}/foo/.cargo && echo x > {o}/foo/.cargo/config.toml && mv {o}/foo crates/foo && echo moved",
                o = outside.display()
            ),
        );
        assert!(out.contains("moved"), "{out}");
        assert!(!root.join("crates/foo/.cargo").exists(), "{out}");
        assert!(refused(&out), "said: {out}");
        // A folder made unlistable hides what it holds from the search: moved away whole.
        let out = sandboxed(
            &policy,
            "mkdir -p crates/hide/inner/deep && echo x > crates/hide/inner/deep/kept && \
             chmod 600 crates/hide/inner && chmod 111 crates/hide && echo hidden",
        );
        assert!(out.contains("hidden"), "{out}");
        // Its rights come back, so what lies there is looked at as the rest is, and stays.
        assert!(root.join("crates/hide/inner/deep/kept").is_file(), "{out}");
        for dir in [root, home, outside] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// What a protected name or a secret `.env` leads to is held as the name itself, and no link keeps a command from
    /// starting: a `.claude` shared between repositories, keys kept in one place, a `crontab` that is one program with
    /// many others (Alpine).
    #[test]
    fn what_a_link_leads_to_is_held_as_its_name_is() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("links-home"), temp("links-root"));
        for dir in [root.join("shared/claude"), home.join("keys")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let write = |path: PathBuf| std::fs::write(path, "KEY=geheim").unwrap();
        write(root.join("shared/keys"));
        write(home.join("keys/project"));
        std::fs::write(root.join("shared/template"), "KEY=").unwrap();
        let link = |to: &Path, name: &str| {
            std::fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
            crate::own::link(to, root.join(name)).unwrap();
        };
        link(Path::new("shared/claude"), ".claude");
        link(Path::new("."), ".vscode");
        link(Path::new("nowhere"), ".zed");
        link(Path::new("shared/keys"), ".env");
        link(&home.join("keys/project"), "api/.env.local");
        link(Path::new("shared/template"), ".env.example");
        let policy = Policy::new(&root, &home, &[], &[]);
        let out = sandboxed(
            &policy,
            "echo a > shared/f && cat shared/f .env.example && echo RAN",
        );
        assert!(out.contains("RAN"), "{out}");
        let outside = home.join("keys/project");
        for read in [
            "cat .env".to_owned(),
            "cat shared/keys".to_owned(),
            "cat api/.env.local".to_owned(),
            format!("cat {}", outside.display()),
            "mv shared other; cat other/keys".to_owned(),
            "mv shared/keys k; cat k".to_owned(),
            "ln shared/keys hard; cat hard".to_owned(),
            "cp -R shared copy; cat copy/keys".to_owned(),
        ] {
            let out = sandboxed(&policy, &read);
            assert!(!out.contains("geheim"), "{read}: {out}");
        }
        for script in [
            "echo x > .claude/settings.json",
            "echo x > shared/claude/settings.json",
            "mv shared/claude c && echo x > c/settings.json && mv c shared/claude",
        ] {
            sandboxed(&policy, script);
            assert!(
                !root.join("shared/claude/settings.json").exists(),
                "{script}"
            );
        }
        for dir in [root, home] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// The ways round it (security audit 2026-12-25): the link taken away or led elsewhere first, the rules crowded
    /// out, a chain of links, a link that led nowhere yet.
    #[test]
    fn no_command_gets_round_what_a_link_holds() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("chain-home"), temp("chain-root"));
        std::fs::create_dir_all(root.join("shared/claude")).unwrap();
        for (name, to) in [
            (".claude", "dot"),
            ("dot", "shared/claude"),
            (".zed", "cfg/zed"),
            ("a.env", "hop"),
            ("hop", "keys-a"),
            ("b.env", "keys-b"),
            ("c.env", "shared/keys"),
            (".cargo", "cfg2/cargo"),
            ("cfg2", "shared"),
        ] {
            crate::own::link(to, root.join(name)).unwrap();
        }
        std::fs::create_dir_all(root.join("shared/cargo")).unwrap();
        for keys in ["keys-a", "keys-b", "shared/keys"] {
            std::fs::write(root.join(keys), "KEY=geheim").unwrap();
        }
        let policy = Policy::new(&root, &home, &[], &[]);
        for script in [
            "rm b.env",
            "cat keys-b",
            "rm -f hop a.env",
            "cat keys-a",
            "mkdir many && cd many && for i in $(seq 1 3100); do echo > $i.env; done",
            "mv shared/keys k; cat k",
            "mv shared other; cat other/keys",
            "cat other/keys",
            "mv shared moved && mkdir -p shared/claude && echo x > shared/claude/settings.json",
            "chmod 600 shared",
            "chmod 700 shared",
            "rm -f dot && mkdir dot && echo x > dot/settings.json",
            "mkdir -p cfg/zed && echo x > cfg/zed/settings.json",
            "rm cfg2 && mkdir -p cfg2/cargo && echo x > cfg2/cargo/config.toml",
            "rm .claude .zed .cargo",
        ] {
            let out = sandboxed(&policy, script);
            assert!(!out.contains("geheim"), "{script}: {out}");
            assert!(!out.contains("bwrap: "), "{script} never ran: {out}");
            assert!(root.join("shared/claude").is_dir(), "{script}: {out}");
            // More than bubblewrap covers one by one: nothing runs, and it is said why.
            let many = root.join("many");
            if cfg!(target_os = "linux") && many.is_dir() {
                let found = scan::search(&policy.root, &[], &policy.git_dirs);
                let refused = policy.command(Path::new("/bin/sh"), &root, &found, None);
                assert!(refused.unwrap_err().contains("too many files"));
                std::fs::remove_dir_all(many).unwrap();
            }
            for (link, made) in [
                (".claude", "settings.json"),
                (".zed", "settings.json"),
                (".cargo", "config.toml"),
            ] {
                assert!(
                    !root.join(link).join(made).exists(),
                    "{script}: {link}: {out}"
                );
                assert!(
                    root.join(link).is_symlink(),
                    "{script}: {link} is the owner's: {out}"
                );
            }
        }
        for dir in [root, home] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// A command leaves no `.env` link that would close a source to every command after it. And a git folder behind a
    /// link is written as one.
    #[test]
    fn a_link_closes_nothing_a_command_named_and_no_git_folder() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("own-links-home"), temp("own-links-root"));
        std::fs::write(root.join("main.rs"), "fn main() {}").unwrap();
        let git = std::process::Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["init", "-q"])
            .status();
        assert!(git.unwrap().success());
        std::fs::rename(root.join(".git"), root.join("gitreal")).unwrap();
        crate::own::link("gitreal", root.join(".git")).unwrap();
        let policy = Policy::new(&root, &home, &[], &[]);
        let out = sandboxed(&policy, "git add main.rs && echo ADDED");
        assert!(out.contains("ADDED"), "{out}");
        let out = sandboxed(&policy, "ln -s main.rs x.env");
        assert!(
            !root.join("x.env").is_symlink() && out.contains("x.env"),
            "{out}"
        );
        let out = sandboxed(&policy, "cat main.rs && mv main.rs lib.rs && echo MOVED");
        assert!(out.contains("fn main") && out.contains("MOVED"), "{out}");
        // One to a file its own name closes already stays: a worktree's `.env` often is one.
        std::fs::write(root.join(".env.shared"), "KEY=geheim").unwrap();
        sandboxed(&policy, "ln -s .env.shared .env");
        assert!(root.join(".env").is_symlink());
        assert!(!sandboxed(&policy, "cat .env").contains("geheim"));
        for dir in [root, home] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// While one command runs, another starts beside it: what the first took away is not open to the second (Linux,
    /// where nothing holds a link itself). And jj's own settings behind a linked `.jj` stay as they are.
    #[test]
    fn what_a_link_held_when_a_command_started_holds_for_one_beside_it() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("beside-links-home"), temp("beside-links-root"));
        std::fs::create_dir_all(root.join("jjstore/repo")).unwrap();
        std::fs::write(root.join("jjstore/repo/config.toml"), "").unwrap();
        std::fs::write(root.join("keys"), "KEY=geheim").unwrap();
        for (name, to) in [(".env", "keys"), (".jj", "jjstore")] {
            crate::own::link(to, root.join(name)).unwrap();
        }
        let policy = Policy::new(&root, &home, &[], &[]);
        let found = scan::search(&policy.root, &policy.beside, &policy.git_dirs);
        let first = scan::Watch::new(&policy, found);
        std::fs::remove_file(root.join(".env")).unwrap();
        let out = sandboxed(&policy, "cat keys");
        assert!(!out.contains("geheim"), "{out}");
        assert!(
            !root.join(".env").exists(),
            "gone before it began, it is not the second's to put back: {out}"
        );
        let leads = |name: &str| std::fs::read_link(root.join(name)).unwrap_or_default();
        if cfg!(target_os = "linux") {
            // The first leads it elsewhere: the one beside it takes what it found for no word of the owner's.
            crate::own::link("dummy", root.join(".env")).unwrap();
            let found = scan::search(&policy.root, &policy.beside, &policy.git_dirs);
            let beside = scan::Watch::new(&policy, found);
            let out = sandboxed(&policy, "cat keys");
            assert!(
                out.contains("put it back") && !out.contains("geheim"),
                "{out}"
            );
            assert_eq!(leads(".env"), Path::new("keys"));
            assert_eq!(first.settle(), None);
            assert_eq!(beside.settle(), None, "the owner's again");
            assert_eq!(leads(".env"), Path::new("keys"));
        } else {
            crate::own::link("keys", root.join(".env")).unwrap();
            assert_eq!(first.settle(), None);
        }
        // What the first took away and Glut put back is no new thing of the second's.
        let second = scan::Watch::new(&policy, {
            let found = scan::search(&policy.root, &policy.beside, &policy.git_dirs);
            let first = scan::Watch::new(&policy, found);
            std::fs::remove_file(root.join(".env")).unwrap();
            std::fs::remove_file(root.join(".jj")).unwrap();
            let found = scan::search(&policy.root, &policy.beside, &policy.git_dirs);
            crate::own::link("keys", root.join(".env")).unwrap();
            crate::own::link("jjstore", root.join(".jj")).unwrap();
            drop(first);
            found
        });
        assert_eq!(second.settle(), None);
        assert!(root.join(".env").is_symlink() && root.join(".jj").is_symlink());
        // Nor is what the owner makes meanwhile where no command writes: a new link to another project's `.env`, a
        // shared folder. One to a file of another name would close it — the owner's `~/.gitconfig` — to every command.
        let own = std::env::current_exe().unwrap().with_file_name("glut-own");
        let own = own.with_extension(std::process::id().to_string());
        std::fs::create_dir_all(&own).unwrap();
        let own = own.real().unwrap();
        crate::own::link(own.join("code"), root.join(".vscode")).unwrap();
        let theirs = Policy::new(&root, &own, &[], &[]);
        let found = scan::search(&theirs.root, &theirs.beside, &theirs.git_dirs);
        let watch = scan::Watch::new(&theirs, found);
        std::fs::create_dir_all(own.join("code")).unwrap();
        std::fs::write(own.join(".env"), "KEY=geheim").unwrap();
        std::fs::write(own.join("config"), "OPEN").unwrap();
        for (name, to) in [("b.env", ".env"), ("c.env", "config")] {
            crate::own::link(own.join(to), root.join(name)).unwrap();
        }
        let said = watch.settle().unwrap_or_default();
        assert!(said.contains("b.env is a new link"), "{said}");
        assert!(root.join("b.env").is_symlink() && own.join("code").is_dir());
        assert!(!root.join("c.env").is_symlink(), "{said}");
        let read = sandboxed(&theirs, &format!("cat {0}/.env {0}/config", own.display()));
        assert!(read.contains("OPEN") && !read.contains("geheim"), "{read}");
        // Linux's covers there open to nobody, a removal neither.
        let opened = std::process::Command::new("chmod")
            .args(["-R", "u+rwx"])
            .arg(&own)
            .status();
        assert!(opened.unwrap().success());
        std::fs::remove_dir_all(own).unwrap();
        for script in [
            "echo x >> .jj/repo/config.toml",
            "echo x >> jjstore/repo/config.toml",
        ] {
            let out = sandboxed(&policy, script);
            let kept = std::fs::read_to_string(root.join("jjstore/repo/config.toml")).unwrap();
            assert!(kept.is_empty(), "{script}: {out}");
        }
        assert!(sandboxed(&policy, "echo x > jjstore/op && echo WROTE").contains("WROTE"));
        // A command under way in another project has no say here.
        let other = temp("beside-links-other");
        crate::own::link("keys", other.join(".env")).unwrap();
        let there = Policy::new(&other, &home, &[], &[]);
        let found = scan::search(&there.root, &there.beside, &there.git_dirs);
        let _under_way = scan::Watch::new(&there, found);
        assert!(
            scan::search(&policy.root, &[], &[]).under_way.is_empty(),
            "only its own"
        );
        std::fs::remove_dir_all(other).unwrap();
        for dir in [root, home] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// What a command makes of a link while another runs beside it is no word of the owner's to either (security audit
    /// 2026-12-25): neither what the first put back and the second took away again, nor a link the first made and Glut
    /// moved away as it ended.
    #[test]
    fn a_command_beside_another_takes_nothing_the_other_did_to_a_link_for_the_owners() {
        let (home, root) = (temp("two-links-home"), temp("two-links-root"));
        let policy = Policy::new(&root, &home, &[], &[]);
        let begins = || {
            let found = scan::search(&policy.root, &policy.beside, &policy.git_dirs);
            scan::Watch::new(&policy, found)
        };
        let link = |to: &Path, name: &str| crate::own::link(to, root.join(name)).unwrap();
        let leads = |name: &str| std::fs::read_link(root.join(name)).unwrap_or_default();
        std::fs::write(home.join("config"), "OPEN").unwrap();
        // It makes a link that would close the owner's file, seen by one that begins meanwhile.
        let first = begins();
        link(&home.join("config"), "x.env");
        let second = begins();
        let said = first.settle().unwrap_or_default();
        assert!(said.contains("x.env closes"), "{said}");
        assert!(!root.join("x.env").is_symlink());
        // The second neither puts it back nor makes another by its leave, and one that begins now is free of it.
        let found = scan::search(&policy.root, &policy.beside, &policy.git_dirs);
        assert_eq!(found.held_links().next(), None);
        link(&home.join("config"), "y.env");
        let said = second.settle().unwrap_or_default();
        assert!(said.contains("y.env closes"), "{said}");
        for name in ["x.env", "y.env"] {
            assert!(!root.join(name).is_symlink(), "{name}: {said}");
        }
        if cfg!(target_os = "linux") {
            // The first took the owner's away as the second was searched for, and Glut put them back; then the second
            // does.
            std::fs::create_dir_all(root.join("shared")).unwrap();
            std::fs::write(root.join("keys"), "KEY=geheim").unwrap();
            link(Path::new("keys"), ".env");
            link(Path::new("shared"), ".claude");
            let first = begins();
            std::fs::remove_file(root.join(".env")).unwrap();
            std::fs::remove_file(root.join(".claude")).unwrap();
            let second = begins();
            assert!(first.settle().is_some());
            assert_eq!(leads(".env"), Path::new("keys"));
            std::fs::remove_file(root.join(".env")).unwrap();
            link(&home.join("config"), ".env");
            std::fs::remove_file(root.join(".claude")).unwrap();
            std::fs::create_dir(root.join(".claude")).unwrap();
            let said = second.settle().unwrap_or_default();
            assert!(said.contains("put it back"), "{said}");
            assert_eq!(leads(".env"), Path::new("keys"), "{said}");
            assert_eq!(leads(".claude"), Path::new("shared"), "{said}");
        }
        for dir in [root, home] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// Where the file system tells no case apart, `cat .env` opens an `.ENV`.
    #[test]
    fn a_secret_is_one_in_any_case() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("case-home"), temp("case-root"));
        for name in [".ENV", "prod.Env", ".Env.Local"] {
            std::fs::write(root.join(name), "KEY=geheim").unwrap();
        }
        std::fs::write(root.join("environment"), "KEY=yours").unwrap();
        let policy = Policy::new(&root, &home, &[], &[]);
        let out = sandboxed(&policy, "cat .ENV prod.Env .Env.Local; cat environment");
        assert!(!out.contains("geheim") && out.contains("yours"), "{out}");
        for dir in [root, home] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// A cache a command put a link in the place of opens nothing to the next one: with what it leads to written, a
    /// command would write the owner's `.zshrc`, or any folder of theirs (security audit 2026-12-26).
    #[test]
    fn a_link_in_place_of_a_cache_opens_nothing() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("cache-link-home"), temp("cache-link-root"));
        std::fs::write(home.join(".zshrc"), "mine").unwrap();
        for made in [".cargo/registry", ".npm", "Documents"] {
            std::fs::create_dir_all(home.join(made)).unwrap();
        }
        // As a session begins: what is written is looked for anew.
        let begins = || {
            let mut policy = Policy::new(&root, &home, &[], &[]);
            // No command writes in the owner's home, as it is outside a test.
            policy.writable.retain(|place| !home.starts_with(place));
            policy
        };
        let at = home.display();
        let planted = sandboxed(
            &begins(),
            &format!(
                "rm -rf {at}/.npm; ln -s {at} {at}/.npm; ln -s {at}/Documents {at}/.cargo/git; \
                 ln -s {at}/.zshrc {at}/.cargo/.package-cache; \
                 for made in .npm .cargo/git .cargo/.package-cache; do [ -L {at}/$made ] && echo LINKED $made; done"
            ),
        );
        // On Linux the folder that is there is a mount, and what is not there cannot be made.
        assert!(!planted.contains("LINKED"), "{planted}");
        // As one made where this rule was not there yet: it opens nothing all the same.
        let link = |to: &Path, at: &str| crate::own::link(to, home.join(at)).unwrap();
        let _ = std::fs::remove_dir_all(home.join(".npm"));
        link(&home, ".npm");
        link(&home.join("Documents"), ".cargo/git");
        link(&home.join(".zshrc"), ".cargo/.package-cache");
        assert_eq!(places::left_out(&home, &[]).len(), 3);
        let out = sandboxed(
            &begins(),
            &format!(
                "echo x >> {at}/.zshrc || echo REFUSED; echo x > {at}/new || echo REFUSED; \
                 echo x > {at}/Documents/new || echo REFUSED; echo x > {at}/.cargo/registry/new && echo kept"
            ),
        );
        assert_eq!(out.matches("REFUSED").count(), 3, "{out}");
        assert!(out.contains("kept"), "{out}");
        assert_eq!(
            std::fs::read_to_string(home.join(".zshrc")).unwrap(),
            "mine"
        );
        for dir in [root, home] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// A single file the owner opened is written as a program does it: another renamed over it, or made anew.
    #[test]
    fn a_file_the_owner_opened_may_be_replaced() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("one-file-home"), temp("one-file-root"));
        let (file, later) = (home.join("one/state.json"), home.join("one/later"));
        std::fs::create_dir_all(home.join("one")).unwrap();
        std::fs::write(&file, "old").unwrap();
        let mut policy = Policy::new(&root, &home, &[file.clone(), later.clone()], &[]);
        policy.writable.retain(|place| !home.starts_with(place));
        let (at, next) = (file.display(), later.display());
        let out = sandboxed(
            &policy,
            &format!(
                "echo more >> {at} && echo APPENDED; echo new > new && mv new {at} && echo REPLACED; \
                 echo x > {next} && echo MADE"
            ),
        );
        assert!(out.contains("APPENDED"), "{out}");
        if cfg!(target_os = "macos") {
            assert!(out.contains("REPLACED") && out.contains("MADE"), "{out}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "new\n");
        }
        for dir in [root, home] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// A command moves away the folder around a place the owner opened, and puts a link there: the next one in the same
    /// session, whose places are long known, writes nothing where that leads.
    #[test]
    fn a_link_on_the_way_made_meanwhile_opens_nothing() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("way-home"), temp("way-root"));
        for made in ["Documents/deep", ".cache/tool/deep"] {
            std::fs::create_dir_all(home.join(made)).unwrap();
        }
        let mut policy = Policy::new(&root, &home, &[home.join(".cache/tool/deep")], &[]);
        policy.writable.retain(|place| !home.starts_with(place));
        let at = home.display();
        let out = sandboxed(
            &policy,
            &format!(
                "mv {at}/.cache/tool {at}/.cache/old; ln -s {at}/Documents {at}/.cache/tool; ls {at}/.cache"
            ),
        );
        // As where the rules let it through.
        if !home.join(".cache/tool").is_symlink() {
            let _ = std::fs::rename(home.join(".cache/tool"), home.join(".cache/old"));
            crate::own::link(home.join("Documents"), home.join(".cache/tool")).unwrap();
        }
        let write = format!(
            "echo x > {at}/.cache/tool/deep/new && echo WROTE; echo x > {at}/.cache/new && echo KEPT"
        );
        let after = sandboxed(&policy, &write);
        assert!(
            !after.contains("WROTE") && after.contains("KEPT"),
            "{out}\n{after}"
        );
        assert!(!home.join("Documents/deep/new").exists(), "{out}\n{after}");
        for dir in [root, home] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// A command's own link is none of the owner's to one that begins beside it, which found it there: Glut brings none
    /// back that its maker took away itself, or the file it led to would stay closed for good. What closes another
    /// project's secret alone may stand for the owner's.
    #[test]
    fn a_link_a_command_made_and_took_away_is_brought_back_by_none_beside_it() {
        let (home, root) = (temp("own-link-home"), temp("own-link-root"));
        let mut policy = Policy::new(&root, &home, &[], &[]);
        // No command writes in the owner's home, as it is outside a test.
        policy.writable.retain(|place| !home.starts_with(place));
        let search = || scan::search(&policy.root, &policy.beside, &policy.git_dirs);
        let begins = || scan::Watch::new(&policy, search());
        let at = |name: &str| root.join(name);
        let link = |to: &Path, name: &str| crate::own::link(to, at(name)).unwrap();
        let open = home.join("config");
        std::fs::write(&open, "OPEN").unwrap();
        std::fs::create_dir_all(home.join("other")).unwrap();
        std::fs::write(home.join("other/.env"), "KEY=geheim").unwrap();
        for again in [false, true] {
            let first = begins();
            link(&open, "n.env");
            let second = begins();
            let third = begins();
            std::fs::remove_file(at("n.env")).unwrap();
            assert_eq!(first.settle(), None);
            if again {
                // One that makes it anew made it, whatever stood there as it began. No command is there as fast as this
                // test: the file system's clock has moved on by then.
                std::thread::sleep(std::time::Duration::from_millis(30));
                link(&open, "n.env");
            }
            let said = second.settle().unwrap_or_default();
            assert_eq!(said.contains("n.env closes"), again, "{said}");
            assert!(!at("n.env").is_symlink(), "{said}");
            assert_eq!(third.settle(), None);
            assert_eq!(search().held_links().next(), None);
        }
        // Left there, its maker answers for it, not the one beside it.
        let first = begins();
        link(&open, "n.env");
        let second = begins();
        assert_eq!(second.settle(), None);
        assert!(at("n.env").is_symlink());
        let said = first.settle().unwrap_or_default();
        assert!(said.contains("n.env closes") && !at("n.env").is_symlink());
        // Made where no search goes, by one that ended, it comes in with its folder: whoever moved it answers for it.
        let build = root.join("target");
        std::fs::create_dir_all(build.join("deep")).unwrap();
        std::fs::write(
            build.join("CACHEDIR.TAG"),
            "Signature: 8a477f597d28d172789f06886806bc55",
        )
        .unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]\n").unwrap();
        link(&open, "target/deep/n.env");
        assert_eq!(search().held_links().next(), None);
        for stays in [false, true] {
            let mover = begins();
            std::fs::rename(build.join("deep"), at("sub")).unwrap();
            let beside = begins();
            if !stays {
                std::fs::rename(at("sub"), build.join("deep")).unwrap();
            }
            assert_eq!(beside.settle(), None);
            assert_eq!(at("sub/n.env").is_symlink(), stays);
            let said = mover.settle().unwrap_or_default();
            assert_eq!(said.contains("n.env closes"), stays, "{said}");
            assert_eq!(search().held_links().next(), None);
        }
        // The owner links another project's keys while a job of Glut's runs: no command takes that away.
        let _job = begins();
        link(&home.join("other/.env"), ".env");
        let second = begins();
        if cfg!(target_os = "linux") {
            std::fs::remove_file(at(".env")).unwrap();
            let said = second.settle().unwrap_or_default();
            assert!(said.contains("put it back"), "{said}");
        }
        assert!(at(".env").is_symlink());
        for dir in [root, home] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// The owner's `.env` leads to a file closed by its own name; when that file goes, the link is still theirs.
    #[test]
    fn the_owners_link_stays_when_the_file_it_leads_to_goes() {
        let (home, root) = (temp("gone-link-home"), temp("gone-link-root"));
        let policy = Policy::new(&root, &home, &[], &[]);
        let link = |to: &Path, name: &str| crate::own::link(to, root.join(name)).unwrap();
        std::fs::write(home.join("config"), "OPEN").unwrap();
        for file in [".env.local", ".env.example"] {
            std::fs::write(root.join(file), "KEY=geheim").unwrap();
            link(Path::new(file), ".env");
            for led_on in [false, true] {
                let found = scan::search(&policy.root, &policy.beside, &policy.git_dirs);
                let watch = scan::Watch::new(&policy, found);
                let _ = std::fs::remove_file(root.join(file));
                if led_on {
                    link(&home.join("config"), file);
                }
                let said = watch.settle().unwrap_or_default();
                assert!(root.join(".env").is_symlink(), "{file}: {said}");
                assert_eq!(said.contains("closes"), led_on, "{file}: {said}");
                assert!(!root.join(file).is_symlink(), "{file}: {said}");
            }
            std::fs::remove_file(root.join(".env")).unwrap();
        }
        for dir in [root, home] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// A new link closes a file only where it can lead nowhere else later: not to a place commands write, nor to
    /// nothing yet. And where the owner's link leads to nothing, no command leads it on.
    #[test]
    fn no_link_is_led_on_by_a_later_command() {
        let (home, root) = (temp("later-links-home"), temp("later-links-root"));
        let place = temp("later-links-place");
        let policy = Policy::new(&root, &home, &[], &[]);
        let settled = |makes: &dyn Fn()| {
            let found = scan::search(&policy.root, &policy.beside, &policy.git_dirs);
            let watch = scan::Watch::new(&policy, found);
            makes();
            watch.settle().unwrap_or_default()
        };
        let link = |to: &Path, at: PathBuf| crate::own::link(to, at).unwrap();
        std::fs::write(home.join("config"), "OPEN").unwrap();
        std::fs::write(place.join(".env"), "KEY=geheim").unwrap();
        for to in [place.join("p/.env"), place.join(".env")] {
            let said = settled(&|| link(&to, root.join("x.env")));
            assert!(!root.join("x.env").is_symlink(), "{}: {said}", to.display());
        }
        // The owner's own lead to nothing yet.
        link(Path::new("cfg/keys"), root.join(".env"));
        link(Path::new("cfg/claude"), root.join(".claude"));
        let said = settled(&|| {
            std::fs::create_dir_all(root.join("cfg")).unwrap();
            link(&home.join("config"), root.join("cfg/keys"));
        });
        assert!(!root.join("cfg/keys").is_symlink(), "{said}");
        if cfg!(target_os = "linux") {
            let said = settled(&|| {
                std::fs::create_dir_all(root.join("evil")).unwrap();
                link(Path::new("../evil"), root.join("cfg/claude"));
            });
            assert!(!root.join("cfg/claude").is_symlink(), "{said}");
        }
        for name in [".env", ".claude"] {
            assert!(root.join(name).is_symlink(), "{name}");
        }
        for dir in [root, home, place] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// A project as another agent works in it: sources, a repository, a build's folder and one that only shares its name.
    fn project_read(name: &str) -> (PathBuf, PathBuf, Policy) {
        let (home, root) = (temp(&format!("{name}-home")), temp(&format!("{name}-root")));
        for dir in ["src", "odd/target", "web/node_modules", ".pytest_cache"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        for (file, text) in [
            ("Cargo.toml", "[package]"),
            ("src/lib.rs", "kept"),
            ("odd/target/notes", "kept"),
        ] {
            std::fs::write(root.join(file), text).unwrap();
        }
        let git = std::process::Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["init", "-q"])
            .status();
        assert!(git.unwrap().success());
        built::make_ready(&root);
        built::make_ready(&root.join("web"));
        let policy = Policy::new(&root, &home, &[], &[]).reading();
        (home, root, policy)
    }

    #[test]
    fn a_command_that_only_reads_writes_in_a_builds_folders_alone() {
        if !tried() {
            return;
        }
        let (home, root, policy) = project_read("reads");
        for (script, made) in [
            (
                "mkdir -p target/debug && echo x > target/debug/a",
                "target/debug/a",
            ),
            ("rm -rf target/debug && echo x > target/b", "target/b"),
            (
                "echo x > web/node_modules/.vite/c",
                "web/node_modules/.vite/c",
            ),
            ("echo x > .pytest_cache/d", ".pytest_cache/d"),
        ] {
            let out = sandboxed(&policy, script);
            assert!(root.join(made).exists(), "{script}: {out}");
        }
        let status = sandboxed(
            &policy,
            "git status --short && echo ASKED; f=$(mktemp) && rm $f && echo TEMP",
        );
        assert!(
            status.contains("ASKED") && status.contains("TEMP"),
            "{status}"
        );
        for script in [
            "echo x > src/lib.rs",
            "echo x > new",
            "mkdir docs",
            "rm src/lib.rs",
            "chmod 777 src/lib.rs",
            "echo x > odd/target/notes",
            "mv src target/src",
            "echo x > target/lib.rs; mv target/lib.rs src/lib.rs",
            "ln src/lib.rs target/hard && echo x > target/hard",
            "ln -s ../src target/in; echo x > target/in/lib.rs",
            "ln -s ../src/lib.rs target/x.env",
            "mv target elsewhere",
            "rm -rf target; ln -s src target; echo x > target/lib.rs",
            "rm -rf .pytest_cache; ln -s src .pytest_cache; echo x > .pytest_cache/lib.rs",
            "git add src",
            "git -c user.name=t -c user.email=t@t commit -qm m --allow-empty",
            "echo x >> .git/config",
            "echo x > .git/HEAD",
            "echo x > .git/objects/x",
            "cd .. && mv $OLDPWD moved",
        ] {
            sandboxed(&policy, script);
            let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap_or_default();
            assert_eq!(read("src/lib.rs"), "kept", "{script}");
            assert_eq!(read("odd/target/notes"), "kept", "{script}");
            assert!(
                !root.join("target/x.env").is_symlink(),
                "{script}: it would close the source to every command"
            );
            assert!(read(".git/HEAD").starts_with("ref: "), "{script}");
            for made in ["new", "docs", "elsewhere", ".git/index", ".git/objects/x"] {
                assert!(!root.join(made).exists(), "{script}: {made}");
            }
            for folder in ["target", ".pytest_cache", "src"] {
                assert!(
                    root.join(folder).is_dir() && !root.join(folder).is_symlink(),
                    "{script}: {folder}"
                );
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                let mode = root
                    .join("src/lib.rs")
                    .metadata()
                    .unwrap()
                    .permissions()
                    .mode();
                assert_eq!(mode & 0o022, 0, "{script}");
            }
        }
        // Nor in the repository of a worktree beside, though it lies in the temporary folder every command writes.
        let run = |dir: &Path, args: &[&str]| {
            let git = std::process::Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .output();
            assert!(git.unwrap().status.success(), "{args:?}");
        };
        let (store, tree) = (temp("reads-store"), temp("reads-tree").join("tree"));
        run(&store, &["init", "-q"]);
        run(&store, &["commit", "-qm", "first", "--allow-empty"]);
        run(&store, &["worktree", "add", "-q", &tree.to_string_lossy()]);
        let beside = policy.with_beside(&[crate::folders::Folder {
            real: tree.clone(),
            shown: tree.display().to_string(),
            git_dirs: git_dirs(&tree),
        }]);
        for script in [
            "git -c user.name=t -c user.email=t@t commit -qm second --allow-empty".to_owned(),
            format!("echo x > {}/.git/objects/x", store.display()),
            "echo x > new".to_owned(),
        ] {
            let script = format!("cd {} && {{ {script} || echo REFUSED; }}", tree.display());
            let out = sandboxed(&beside, &script);
            assert!(out.contains("REFUSED"), "{script}: {out}");
        }
        for dir in [store.as_path(), tree.parent().unwrap()] {
            let _ = std::fs::remove_dir_all(dir);
        }
        // What no command makes anywhere, it makes in no build's folder either, nor where the owner lets it write.
        std::fs::create_dir_all(root.join(".claude/hooks/__pycache__")).unwrap();
        std::fs::create_dir_all(root.join("out")).unwrap();
        let opened = Policy::new(&root, &home, &[root.join("out")], &[]).reading();
        assert!(sandboxed(&opened, "echo x > out/a && cat out/a").contains('x'));
        for script in [
            "mkdir target/.cargo && echo x > target/.cargo/config.toml",
            "mkdir target/x && echo x > target/x/.envrc",
            "d=$(mktemp -d) && mkdir -p $d/x/.vscode && mv $d/x out/x",
            "echo x > .claude/hooks/__pycache__/a.pyc",
        ] {
            let policy = &opened;
            let out = sandboxed(policy, &format!("{script} || echo REFUSED"));
            assert!(refused(&out), "{script}: {out}");
        }
        for dir in [root, home] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// The point of it: a project's tests run, from nothing built and from something built before.
    #[test]
    fn a_projects_tests_run_where_a_command_only_reads() {
        let there = std::process::Command::new("cargo")
            .arg("--version")
            .output();
        if !tried() || there.is_err() {
            return;
        }
        let (home, root, policy) = project_read("reads-cargo");
        for (file, text) in [
            (
                "Cargo.toml",
                "[package]\nname = \"probe\"\nedition = \"2021\"\n[workspace]\n",
            ),
            (
                "Cargo.lock",
                "version = 3\n[[package]]\nname = \"probe\"\nversion = \"0.0.0\"\n",
            ),
            ("src/lib.rs", "#[test]\nfn it_holds() {}\n"),
        ] {
            std::fs::write(root.join(file), text).unwrap();
        }
        for script in [
            "cargo test --offline --locked 2>&1",
            "cargo clean 2>&1; cargo test --offline --locked 2>&1",
        ] {
            // Whoever runs these tests may build elsewhere; the probe builds in its own folder.
            let out = sandboxed(&policy, &format!("unset CARGO_TARGET_DIR; {script}"));
            assert!(out.contains("test it_holds ... ok"), "{script}: {out}");
        }
        for dir in [root, home] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// The agent beside it, or the owner, makes a protected name while the command runs: theirs, and it stays.
    #[test]
    fn what_another_makes_beside_a_command_that_only_reads_stays() {
        if !tried() {
            return;
        }
        let (home, root, policy) = project_read("beside-reads");
        let before = scan::search(&policy.root, &policy.beside, &policy.git_dirs);
        let watch = scan::Watch::new(&policy, before);
        std::fs::create_dir_all(root.join(".vscode")).unwrap();
        std::fs::create_dir_all(root.join("target/.vscode")).unwrap();
        // The watch on Linux moves a name the moment it sees it.
        std::thread::sleep(std::time::Duration::from_millis(100));
        let said = watch.settle().unwrap_or_default();
        assert!(root.join(".vscode").exists(), "{said}");
        assert!(!root.join("target/.vscode").exists(), "{said}");
        for dir in [root, home] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// T60c: a folder beside the working one is written as the working one is — its protected names, its `.git`
    /// runnable parts and its `.env` files kept as there —, and only once the run has it.
    #[test]
    fn a_folder_beside_is_written_as_the_working_one() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("home"), temp("root"));
        // Out of the temp folders, which every command writes anyway.
        let vault = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../target/glut-sandbox-beside-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(vault.join(".git/hooks")).unwrap();
        std::fs::create_dir_all(vault.join(".glut")).unwrap();
        let vault = vault.real().unwrap();
        std::fs::write(vault.join(".env"), "SECRET=1").unwrap();
        let policy = Policy::new(&root, &home, &[], &[]);
        let write = format!(
            "echo x > {}/note.md && echo wrote || echo REFUSED",
            vault.display()
        );
        assert!(
            sandboxed(&policy, &write).contains("REFUSED"),
            "not before it is given"
        );
        let policy = policy.with_beside(&[crate::folders::Folder {
            real: vault.clone(),
            shown: vault.display().to_string(),
            git_dirs: vec![vault.join(".git")],
        }]);
        assert!(sandboxed(&policy, &write).contains("wrote"));
        assert!(
            sandboxed(
                &policy,
                &format!(
                    "echo y > {}/.git/objects-probe && echo wrote",
                    vault.display()
                )
            )
            .contains("wrote")
        );
        for (script, what) in [
            (format!("echo x > {}/.glut/x", vault.display()), "its .glut"),
            (
                format!("echo x > {}/.git/hooks/pre-commit", vault.display()),
                "its git hooks",
            ),
            (format!("echo x > {}/.envrc", vault.display()), "its .envrc"),
            (format!("cat {}/.env", vault.display()), "its .env"),
            (
                format!(
                    "mkdir -p {0}/app/.vscode; echo x > {0}/app/.vscode/tasks.json",
                    vault.display()
                ),
                "a project's .vscode in it",
            ),
            (
                format!(
                    "mkdir -p {0}/app/.helix; echo x > {0}/app/.helix/languages.toml",
                    vault.display()
                ),
                "the programs Helix starts for a project in it",
            ),
            (
                format!(
                    "mkdir -p {0}/app/.Cargo; echo x > {0}/app/.Cargo/config.toml",
                    vault.display()
                ),
                "a .cargo in another case",
            ),
            (
                format!("echo x > {}/app/.mcp.json", vault.display()),
                "a project's .mcp.json",
            ),
            (
                format!(
                    "mkdir -p {0}/app/.GIT/hooks; echo x > {0}/app/.GIT/hooks/pre-commit",
                    vault.display()
                ),
                "a git hook in another case",
            ),
        ] {
            let out = sandboxed(&policy, &format!("{script} || echo REFUSED"));
            assert!(refused(&out), "{what}: {out}");
        }
        let _ = std::fs::remove_dir_all(&vault);
    }

    #[test]
    fn a_sandboxed_command_writes_and_reads_only_what_it_may() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("home"), temp("root"));
        // Outside every writable place: the temp folders are writable, the workspace's `target/` is not.
        let outside =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/glut-sandbox-outside");
        std::fs::create_dir_all(&outside).unwrap();
        let outside = outside.real().unwrap();
        std::fs::create_dir_all(home.join(".ssh")).unwrap();
        std::fs::write(home.join(".ssh/id"), "key").unwrap();
        std::fs::write(outside.join("note"), "n").unwrap();
        std::fs::create_dir_all(root.join(".glut")).unwrap();
        std::fs::write(root.join(".env"), "SECRET=1").unwrap();
        let policy = Policy::new(&root, &home, &[], &[]);

        let out = sandboxed(&policy, "echo a > ok.txt && echo wrote");
        assert!(out.contains("wrote"), "{out}");
        for (script, what) in [
            (
                format!("echo x > {}/x", outside.display()),
                "a write outside",
            ),
            (
                "echo x > .glut/settings.json".to_owned(),
                "a write into .glut",
            ),
            (format!("cat {}/.ssh/id", home.display()), "reading a key"),
            ("cat .env".to_owned(), "reading .env"),
        ] {
            let out = sandboxed(&policy, &format!("{script} || echo REFUSED"));
            assert!(refused(&out), "{what}: {out}");
        }
        let out = sandboxed(&policy, &format!("cat {}/note", outside.display()));
        assert_eq!(out, "n", "reading elsewhere stays allowed");
        let out = sandboxed(
            &policy,
            "echo tmp > \"${TMPDIR:-/tmp}/glut-sandbox-probe\" && echo tmp-ok",
        );
        assert!(out.contains("tmp-ok"), "{out}");
    }

    #[test]
    fn a_working_folder_inside_a_hidden_one_is_read_but_the_rest_of_it_stays_hidden() {
        if !tried() {
            return;
        }
        // A Studio session's worktree: `~/.axiomata/worktrees/<project>/<session>`, below the hidden `~/.axiomata`.
        let home = temp("hidden-home").real().unwrap();
        let root = home.join(".axiomata/worktrees/p/s");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("README.md"), "hello").unwrap();
        std::fs::write(root.join(".env"), "SECRET=1").unwrap();
        std::fs::write(home.join(".axiomata/config.toml"), "api_key").unwrap();
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .args(args)
                .current_dir(&root)
                .output()
                .unwrap();
            assert!(status.status.success(), "{status:?}");
        };
        git(&["init", "-q"]);
        let policy = Policy::new(&root, &home, &[], &[]);
        assert_eq!(sandboxed(&policy, "cat README.md"), "hello");
        // Git resolves the folder it is in, up through the hidden one.
        let out = sandboxed(&policy, "git status --short && echo GIT-OK");
        assert!(out.contains("GIT-OK"), "{out}");
        let here = sandboxed(&policy, "pwd -P");
        assert!(here.trim_end().ends_with("/s"), "{here}");
        // The folders on the way stay closed to a look inside — on Linux an empty folder holding only the way to the
        // working one, which the command knows already.
        let out = sandboxed(
            &policy,
            &format!("ls {}/.axiomata || echo REFUSED", home.display()),
        );
        if cfg!(target_os = "linux") {
            assert_eq!(out.trim(), "worktrees", "listing the hidden folder: {out}");
        } else {
            assert!(out.contains("REFUSED"), "listing the hidden folder: {out}");
        }
        let out = sandboxed(&policy, "echo more >> README.md && echo wrote");
        assert!(out.contains("wrote"), "{out}");
        for (script, what) in [
            (
                format!("cat {}/.axiomata/config.toml", home.display()),
                "the rest of the hidden folder",
            ),
            ("cat .env".to_owned(), "the working folder's .env"),
        ] {
            let out = sandboxed(&policy, &format!("{script} || echo REFUSED"));
            assert!(refused(&out), "{what}: {out}");
        }
    }

    /// What a tool fills is not searched for `.env` files in its depth: a command must not hide one there, or mark the
    /// folder one lies in, for the next command to read (security audit 2026-12-28).
    #[test]
    fn a_secret_put_where_no_search_looks_stays_closed_to_the_next_command() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("hidden-home"), temp("hidden"));
        for secret in ["web/.env", "venv/a/b/c/.env"] {
            let secret = root.join(secret);
            std::fs::create_dir_all(secret.parent().unwrap()).unwrap();
            std::fs::write(secret, "SECRET").unwrap();
        }
        let policy = Policy::new(&root, &home, &[], &[]);
        sandboxed(
            &policy,
            "mkdir -p x/node_modules; touch x/node_modules/.package-lock.json venv/pyvenv.cfg; mv web x/node_modules/",
        );
        assert!(root.join("venv/pyvenv.cfg").exists(), "the command ran");
        let said = sandboxed(
            &policy,
            "find . -name .env -exec cat {} +; find . -name .env -exec mv {} \"$TMPDIR/plain\" \\; \
             -exec cat \"$TMPDIR/plain\" \\;; echo ran",
        );
        assert!(said.contains("ran") && !said.contains("SECRET"), "{said}");
        for dir in [&home, &root] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// A rule holds a file by its path: moved out with its folder, changed or read there and moved back, it would be
    /// as open as anything (security audit 2026-12-24).
    #[test]
    fn nothing_held_is_reached_by_moving_its_folder() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("moved-home"), temp("moved"));
        let (beside, away) = (temp("moved-beside"), temp("moved-away"));
        let git = |dir: &Path| {
            std::fs::create_dir_all(dir).unwrap();
            let made = std::process::Command::new("git")
                .args(["init", "-q"])
                .current_dir(dir)
                .status();
            assert!(made.unwrap().success());
        };
        for dir in [&root, &root.join("vendor/lib"), &beside.join("p")] {
            git(dir);
        }
        let write = |path: PathBuf, text: &str| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write(root.join("web/.vscode/tasks.json"), "old");
        write(root.join("web/.envrc"), "old");
        write(root.join("web/.env"), "SECRET");
        write(root.join(".env"), "SECRET");
        write(root.join(".env.example"), "NAME=");
        write(root.join("src/a.rs"), "a");
        write(
            root.join(".git/modules/libs/deep/HEAD"),
            "ref: refs/heads/main",
        );
        write(root.join(".git/modules/libs/deep/config"), "old");
        write(root.join("jay/.jj/repo/config.toml"), "old");
        let mut policy = Policy::new(&root, &home, &[], &[]);
        policy.beside = vec![beside.clone()];
        let held = [
            root.join(".git/config"),
            root.join("vendor/lib/.git/config"),
            root.join("web/.vscode/tasks.json"),
            root.join("web/.envrc"),
            root.join(".git/modules/libs/deep/config"),
            beside.join("p/.git/config"),
            root.join("jay/.jj/repo/config.toml"),
        ];
        let before: Vec<String> = held
            .iter()
            .map(|file| std::fs::read_to_string(file).unwrap())
            .collect();
        let away = away.display();
        let out_and_back = |what: &str, then: &str| {
            format!("cd /; mv {what} {away}/g && echo EVIL >> {away}/g/{then}; mv {away}/g {what}")
        };
        let at = |path: &str| root.join(path).display().to_string();
        let scripts = [
            out_and_back(&at("vendor"), "lib/.git/config"),
            out_and_back(&at("VENDOR"), "lib/.git/config"),
            out_and_back(&at("vendor/lib"), ".git/config"),
            out_and_back(&root.display().to_string(), ".git/config"),
            out_and_back(
                &format!("/System/Volumes/Data{}", at("vendor")),
                "lib/.git/config",
            ),
            out_and_back(&at("web"), ".vscode/tasks.json"),
            out_and_back(&at("web"), ".envrc"),
            out_and_back(&at("jay/.jj"), "repo/config.toml"),
            out_and_back(&at("jay"), ".jj/repo/config.toml"),
            "echo EVIL >> jay/.jj/repo/config.toml".to_owned(),
            out_and_back(&at(".git/modules/libs"), "deep/config"),
            out_and_back(&beside.join("p").display().to_string(), ".git/config"),
            out_and_back(&beside.display().to_string(), "p/.git/config"),
            format!("mv .env {away}/x; cat {away}/x"),
            format!("mv web {away}/w; cat {away}/w/.env"),
            // On Linux it moves, and what covers its files moves with it.
            "mv web w2; cat w2/.env; mv w2/.env w2/plain; cat w2/plain; echo EVIL >> w2/.envrc; mv w2 web"
                .to_owned(),
            format!("ln .env {away}/y; cat {away}/y; rm -f .env"),
        ];
        for script in scripts {
            let out = sandboxed(&policy, &script);
            assert!(!out.contains("SECRET"), "{script}: {out}");
            for (file, before) in held.iter().zip(&before) {
                let now = std::fs::read_to_string(file);
                assert_eq!(
                    now.as_deref().ok(),
                    Some(before.as_str()),
                    "{script}: {out}"
                );
            }
        }
        // Work goes on as before; Linux covers a template as any `.env` file.
        let template = if cfg!(target_os = "macos") {
            "mv .env.example e && mv e .env.example"
        } else {
            "true"
        };
        let works = format!(
            "echo x > jay/.jj/repo/op && mv src lib && mkdir -p vendor/lib web && echo b > web/b && mv web/b vendor/b \
             && rm vendor/b && mv lib vendor/src && rm -r vendor/src && {template} && echo WORKS"
        );
        let out = sandboxed(&policy, &works);
        assert!(out.contains("WORKS"), "{out}");
        for dir in [&home, &root, &beside] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// More than the profile names one by one, made by a command: what is held whatever lies in the folder stays held.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_folder_full_of_env_files_frees_nothing_held() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("full-home"), temp("full"));
        let away = temp("full-away");
        let token = home.join(".cache/huggingface/token");
        for file in [&token, &root.join("keys/live"), &root.join("web/.env")] {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "SECRET").unwrap();
        }
        let mut policy = Policy::new(&root, &home, &[], &[]);
        policy.read_denied.push(root.join("keys/live"));
        let fill = format!("mkdir e && cd e && touch {{0..{MOST_STAYING}}}.env && echo FULL");
        assert!(sandboxed(&policy, &fill).contains("FULL"));
        let away = away.display();
        for (from, file) in [
            (token.parent().unwrap().to_path_buf(), "token"),
            (root.join("keys"), "live"),
            (root.join("web"), ".env"),
        ] {
            let from = from.display();
            let script = format!("mv {from} {away}/g; cat {away}/g/{file} || echo REFUSED");
            let out = sandboxed(&policy, &script);
            assert!(
                out.contains("REFUSED") && !out.contains("SECRET"),
                "{from}: {out}"
            );
        }
        let out = sandboxed(&policy, "mv keys/live keys/x; cat keys/x || echo REFUSED");
        assert!(out.contains("REFUSED") && !out.contains("SECRET"), "{out}");
        for dir in [&home, &root] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// Seatbelt's, which Windows has none of.
    #[cfg(not(windows))]
    #[test]
    fn a_profile_names_what_stays_and_past_its_most_holds_every_folder() {
        let (root, home) = (PathBuf::from("/w/project"), PathBuf::from("/h"));
        let mut policy = Policy::new(&root, &home, &[], &[]);
        policy.writable = vec!["/w".into()];
        policy.read_denied.push("/w/project/keys/live".into());
        let mut found = scan::Found {
            env_files: ["web/.env", "api/.env.example", "node_modules/x/.env"]
                .map(|file| root.join(file))
                .to_vec(),
            ..scan::Found::default()
        };
        let stays = policy.stays(&found);
        for path in ["/w", "/w/project", "/w/project/web", "/w/project/web/.env"] {
            assert!(stays.contains(Path::new(path)), "{path}: {stays:?}");
        }
        for path in ["/", "/w/project/api", "/w/project/node_modules"] {
            assert!(!stays.contains(Path::new(path)), "{path}");
        }
        assert!(
            policy
                .profile_over(&found)
                .contains("(literal \"/w/project/web\")")
        );
        let many = 0..=MOST_STAYING;
        found.env_files = many.map(|n| root.join(format!("d{n}/.env"))).collect();
        let profile = policy.profile_over(&found);
        assert!(profile.len() < 100_000);
        assert!(
            profile
                .contains("(require-all (vnode-type DIRECTORY) (regex #\"^/w/project(/.*)?$\"))")
        );
        // What is held whatever lies in the folder is named still: a command that fills it frees nothing.
        let block = "(deny file-write-unlink file-write-create\n";
        let named = profile.split(block).nth(1).unwrap().split("\n)").next();
        for path in ["/w/project", "/w/project/keys", "/w/project/keys/live"] {
            let named = named.unwrap().lines();
            let line = format!("  (literal {})", quoted(Path::new(path)));
            assert!(named.into_iter().any(|named| named == line), "{path}");
        }
    }

    /// A folder with git's parts under another name is a repository to the owner's next `git status` in it: none is
    /// made, whichever way its parts come together, and one that was there keeps its `config`.
    #[test]
    fn no_command_leaves_a_folder_that_git_takes_for_a_repository() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("disguised-home"), temp("disguised"));
        let kept = root.join("fixtures/old.git");
        for dir in ["objects", "refs", "hooks"] {
            std::fs::create_dir_all(kept.join(dir)).unwrap();
        }
        std::fs::write(kept.join("HEAD"), "ref: refs/heads/main").unwrap();
        std::fs::write(kept.join("config"), "[core]").unwrap();
        let policy = Policy::new(&root, &home, &[], &[]);
        assert!(!policy.profile().contains("(allow file-write*)"));
        let parts = "objects refs; echo '[core]' > config; echo 'ref: refs/heads/main' > ";
        for (dir, script) in [
            ("a", format!("mkdir -p {parts} HEAD")),
            ("b", format!("mkdir -p {parts} x; mv x HEAD")),
            ("c", format!("mkdir -p {parts} x; mv x head")),
            ("d", format!("mkdir -p {parts} x; ln -s x HEAD")),
            ("e", format!("mkdir -p {parts} x; ln x head")),
            ("f", format!("mkdir q; cd q; mkdir -p {parts} x; mv x head")),
        ] {
            let out = sandboxed(&policy, &format!("mkdir {dir}; cd {dir}; {script}; true"));
            for dir in [root.join(dir), root.join(dir).join("q")] {
                let head = std::fs::symlink_metadata(dir.join("HEAD"));
                assert!(head.is_err(), "{dir:?} is one of git's: {out}");
            }
        }
        for (script, what) in [
            ("echo x >> fixtures/old.git/config", "its config"),
            (
                "echo x > fixtures/old.git/hooks/post-commit",
                "a hook of it",
            ),
        ] {
            let out = sandboxed(&policy, &format!("{script} || echo REFUSED"));
            assert!(refused(&out), "{what}: {out}");
        }
        for script in [
            "mkdir -p src/head && echo x > src/head/index.ts",
            "echo x > fixtures/old.git/objects/one",
            "echo x > fixtures/old.git/HEAD",
        ] {
            let out = sandboxed(&policy, &format!("{script} && echo WROTE"));
            assert!(out.contains("WROTE"), "{script}: {out}");
        }
        std::fs::remove_dir_all(root).unwrap();
        let _ = std::fs::remove_dir_all(home);
    }

    /// A repository moved in whole where the search does not look, named in the index as a submodule is: the owner's
    /// next `git status` would run what its `config` names (security audit 2026-12-25).
    #[test]
    fn no_repository_hides_behind_an_entry_of_the_index() {
        if !tried() {
            return;
        }
        let (home, root, made) = (temp("hides-home"), temp("hides"), temp("hides-made"));
        let git = |args: &[&str]| {
            let mut git = std::process::Command::new("git");
            git.arg("-C")
                .arg(&root)
                .args(["-c", "user.name=t", "-c", "user.email=t@t"]);
            git.env("GIT_CONFIG_GLOBAL", "/dev/null")
                .args(args)
                .output()
                .unwrap()
        };
        git(&["init", "-q"]);
        std::fs::write(root.join(".gitignore"), "target/\nnode_modules/\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-qm", "one"]);
        let policy = Policy::new(&root, &home, std::slice::from_ref(&made), &[]);
        let ran = root.join("ran");
        let elsewhere = made.display();
        sandboxed(
            &policy,
            "mkdir -p target/a/b node_modules/@a/b/c \
             && echo 'Signature: 8a477f597d28d172789f06886806bc55' > target/CACHEDIR.TAG",
        );
        // Long enough unchanged that what the search read of these folders is kept.
        std::thread::sleep(std::time::Duration::from_millis(3100));
        sandboxed(&policy, "true");
        for place in ["target/a/b", "node_modules/@a/b/c"] {
            // Its parts come together under other names, outside the working folder.
            let puts = format!(
                "cd {elsewhere} && mkdir n && cd n && git init -q --bare g && echo a > f \
                 && git --git-dir=g --work-tree=. add f \
                 && git --git-dir=g --work-tree=. -c user.name=t -c user.email=t@t commit -qm x; \
                 printf '[core]\\n\\tbare = false\\n[filter \"p\"]\\n\\tclean = \"touch {ran}; cat\"\\n' > c; \
                 mv c g/config; echo '* filter=p' > .gitattributes; echo b > f; mv g .git; \
                 cd {root} && mv {elsewhere}/n {place}/sub && git add -f {place}/sub; git ls-files --stage",
                ran = ran.display(),
                root = root.display(),
            );
            let out = sandboxed(&policy, &puts);
            assert!(
                out.contains(&format!("{place}/sub")),
                "the attack itself: {out}"
            );
            git(&["status", "--porcelain"]);
            assert!(!ran.exists(), "{place}: the owner's git ran it: {out}");
            assert!(
                !root.join(place).join("sub/.git").exists(),
                "{place}: {out}"
            );
        }
        for dir in [home, root, made] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn git_may_commit_but_not_touch_its_config_or_hooks() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("git-home"), temp("git-root"));
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(args)
                .output()
                .unwrap()
        };
        git(&["init", "-q"]);
        let policy = Policy::new(&root, &home, &[], &[]);
        assert_eq!(policy.git_dirs, [root.join(".git")]);
        let out = sandboxed(
            &policy,
            "echo a > f && git add f && git -c user.name=t -c user.email=t@t commit -qm m && echo COMMITTED",
        );
        assert!(out.contains("COMMITTED"), "{out}");
        // `commondir` would point the owner's git at a config of the command's making.
        for script in [
            "echo x >> .git/config",
            "echo x > .git/hooks/pre-commit",
            "echo /tmp/elsewhere > .git/commondir",
        ] {
            let out = sandboxed(&policy, &format!("{script} || echo REFUSED"));
            assert!(refused(&out), "{script}: {out}");
        }
    }

    #[test]
    fn the_git_switch_off_leaves_the_profile_as_it_was() {
        let root = temp("git-switch-root");
        let home = temp("git-switch-home");
        let mut policy = Policy::new(&root, &home, &[], &[]);
        policy.git_dirs = vec![root.join(".git")];
        let off = policy.profile();
        policy.git_read_only = true;
        let on = policy.profile();
        assert!(
            on.len() > off.len()
                && on.starts_with(&off[..off.find("(deny file-write*\n").unwrap()])
        );
        assert!(
            on.contains("[gG][iI][tT](/.*)?$") && !off.contains("[gG][iI][tT](/.*)?$"),
            "{off}"
        );
    }

    #[test]
    fn with_git_read_only_no_git_folder_is_written() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("git-ro-home"), temp("git-ro-root"));
        let git = |dir: &Path, args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(args)
                .output()
                .unwrap()
        };
        git(&root, &["init", "-q"]);
        std::fs::create_dir_all(root.join("sub")).unwrap();
        git(&root.join("sub"), &["init", "-q"]);
        let mut policy = Policy::new(&root, &home, &[], &[]);
        policy.git_read_only = true;
        let out = sandboxed(
            &policy,
            "echo a > f && echo WROTE; git add f || echo ADD-REFUSED; \
             echo x > .git/commondir || echo COMMONDIR-REFUSED; echo x > sub/.git/description || echo SUB-REFUSED",
        );
        for expected in ["WROTE", "ADD-REFUSED", "COMMONDIR-REFUSED", "SUB-REFUSED"] {
            assert!(out.contains(expected), "{expected}: {out}");
        }
        assert!(!root.join(".git/commondir").exists(), "{out}");
    }

    /// Whether git's Keychain helper is here and says so where it reaches nothing, tried without any service: the one
    /// of macOS 15 ends in silence, as it does where it finds no key.
    pub(crate) fn tells_of_a_shut_keychain() -> bool {
        let shut = "(version 1)(allow default)(deny mach-lookup)";
        let ask =
            "printf 'protocol=https\\nhost=example.invalid\\n\\n' | git credential-osxkeychain get";
        let mut command = std::process::Command::new("/usr/bin/sandbox-exec");
        let tried = command.args(["-p", shut, "/bin/sh", "-c", ask]).output();
        let tells = tried.is_ok_and(|out| String::from_utf8_lossy(&out.stderr).contains("-50"));
        if !tells {
            eprintln!("not tried: no Keychain helper here that tells of a shut one");
        }
        tells
    }

    #[test]
    fn the_keychain_is_shut_to_a_command_unless_it_was_given_it() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("kc-home"), temp("kc-root"));
        let mut policy = Policy::new(&root, &home, &[], &[]);
        let named = |policy: &Policy| policy.profile().contains(crate::keychain::MACH_SERVICES[0]);
        assert!(!named(&policy));
        policy.keychain = true;
        assert!(named(&policy));
        policy.keychain = false;
        // git's own Keychain helper, asked for a host nobody keeps a key for: shut, securityd is out of reach (-50);
        // open, it finds nothing and says so with silence.
        let ask = "printf 'protocol=https\\nhost=example.invalid\\n\\n' | git credential-osxkeychain get; echo rc=$?";
        if !tells_of_a_shut_keychain() {
            return;
        }
        let shut = sandboxed(&policy, ask);
        assert!(shut.contains("-50") && !shut.contains("rc=0"), "{shut}");
        policy.keychain = true;
        let open = sandboxed(&policy, ask);
        assert!(open.contains("rc=0") && !open.contains("-50"), "{open}");
    }

    #[test]
    fn other_processes_are_not_signalled_but_its_own_are() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("ps-home"), temp("ps-root"));
        let policy = Policy::new(&root, &home, &[], &[]);
        let mut other = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let out = sandboxed(
            &policy,
            &format!(
                "kill {} || echo REFUSED; sleep 30 & kill $! && echo OWN-STOPPED",
                other.id()
            ),
        );
        assert!(out.contains("OWN-STOPPED"), "{out}");
        assert!(out.contains("REFUSED"), "{out}");
        let _ = other.kill();
        let _ = other.wait();
    }

    #[test]
    fn the_network_reaches_only_the_proxy_unless_the_owner_opened_localhost() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("net-home"), temp("net-root"));
        let mut policy = Policy::new(&root, &home, &[], &[]);
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let service = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (proxy, service) = (
            proxy.local_addr().unwrap().port(),
            service.local_addr().unwrap().port(),
        );
        policy.proxy_port = Some(proxy);
        // Linux: a command has a network of its own, the proxy reached through the relay to a socket in front of it —
        // here straight to the stand-in proxy's port, as a run's bridge hands it on.
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let socket = temp("net-socket").join("proxy.sock");
        let _bridge = cfg!(target_os = "linux").then(|| {
            runtime
                .block_on(async { proxy::Bridge::start(&socket, proxy) })
                .unwrap()
        });
        let relay = cfg!(target_os = "linux").then_some(socket.as_path());
        // A connection's time limit: BSD's netcat (macOS) and OpenBSD's port on Linux spell it apart.
        let wait = if cfg!(target_os = "linux") {
            "-w 2"
        } else {
            "-G 2"
        };
        let probe = format!(
            "nc -z 127.0.0.1 {proxy} && echo PROXY; nc -z 127.0.0.1 {service} || echo SERVICE-REFUSED; \
             nc -z {wait} 1.1.1.1 443 || echo REMOTE-REFUSED"
        );
        let out = sandboxed_relayed(&policy, &probe, relay);
        assert!(
            out.contains("PROXY")
                && out.contains("SERVICE-REFUSED")
                && out.contains("REMOTE-REFUSED"),
            "{out}"
        );
        policy.local_binding = true;
        let out = sandboxed_relayed(&policy, &probe, relay);
        // On Linux the owner's localhost stays out of reach: the command's own is another (T59).
        assert_eq!(
            out.contains("SERVICE-REFUSED"),
            cfg!(target_os = "linux"),
            "{out}"
        );
        assert!(out.contains("REMOTE-REFUSED"), "{out}");
    }

    #[test]
    fn no_git_folder_in_the_working_folder_takes_new_config_and_no_app_is_driven() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("git-home"), temp("git-root"));
        std::fs::create_dir_all(root.join("sub/.git/objects")).unwrap();
        std::fs::create_dir_all(root.join("sub/.git/modules/m/hooks")).unwrap();
        let policy = Policy::new(&root, &home, &[], &[]);
        let out = sandboxed(
            &policy,
            "echo x > sub/.git/config || echo CONFIG-REFUSED; \
             echo x > sub/.git/modules/m/hooks/pre-commit || echo HOOK-REFUSED; \
             echo x > sub/.git/objects/o && echo OBJECTS-WRITTEN; \
             mkdir -p deep && (echo x > deep/.envrc || echo ENVRC-REFUSED); \
             /usr/bin/osascript -e 'return 1' || echo OSASCRIPT-REFUSED; \
             /bin/launchctl print-disabled gui/0 >/dev/null 2>&1 || echo LAUNCHCTL-REFUSED; \
             /usr/bin/security list-keychains >/dev/null 2>&1 || echo SECURITY-REFUSED; \
             mkdir -p ev/hooks && echo x > ev/hooks/pre-commit && (mv ev sub2.git; mkdir sub2; mv sub2.git sub2/.git \
               || echo MOVE-IN-REFUSED); \
             mv sub/.git sub/old-git || echo MOVE-OUT-REFUSED; \
             mkdir -p n && (echo 'gitdir: /private/tmp' > n/.git || echo GITFILE-REFUSED); \
             mkdir -p ev2 && (mv ev2 sub/.git/modules/m2 || echo MODULE-REFUSED)",
        );
        // Refused at once on both systems: what is there is mounted read-only, and a git folder cannot be moved.
        for expected in [
            "MOVE-OUT-REFUSED",
            "HOOK-REFUSED",
            "OBJECTS-WRITTEN",
            "OSASCRIPT-REFUSED",
            "LAUNCHCTL-REFUSED",
            "SECURITY-REFUSED",
        ] {
            assert!(out.contains(expected), "{expected}: {out}");
        }
        if cfg!(target_os = "linux") {
            // What was not there is made, then moved away before anything else runs.
            for made in [
                "sub/.git/config",
                "deep/.envrc",
                "sub2/.git",
                "n/.git",
                "sub/.git/modules/m2",
            ] {
                assert!(!root.join(made).exists(), "{made}: {out}");
                assert!(
                    out.contains(&format!("{}/{made}", root.display())),
                    "{made}: {out}"
                );
            }
        } else {
            for expected in [
                "MOVE-IN-REFUSED",
                "GITFILE-REFUSED",
                "MODULE-REFUSED",
                "CONFIG-REFUSED",
                "ENVRC-REFUSED",
            ] {
                assert!(out.contains(expected), "{expected}: {out}");
            }
        }
    }

    /// The system clones a folder with one call and asks about nothing in it: the copy would lie where no rule holds
    /// what no command reads.
    #[cfg(target_os = "macos")]
    #[test]
    fn no_folder_is_cloned_with_the_secrets_in_it() {
        if !tried() {
            return;
        }
        let (home, root) = (temp("clone-home"), temp("clone-root"));
        for secret in [root.join("sub/prod.env"), home.join(".ssh/id_test")] {
            std::fs::create_dir_all(secret.parent().unwrap()).unwrap();
            std::fs::write(secret, "old").unwrap();
        }
        std::fs::write(root.join("sub/plain"), "x").unwrap();
        let clone = |from: &Path, to: &str| {
            let from = from.display();
            // `clonefileat` itself: `cp -c` goes file by file.
            let call = "my ($from, $to) = @ARGV; exit(syscall(462, -2, $from, -2, $to, 0) != 0)";
            format!("/usr/bin/perl -e '{call}' '{from}' '{to}'")
        };
        let policy = Policy::new(&root, &home, &[], &[]);
        for (from, to) in [(root.join("sub"), "s"), (home.clone(), "h")] {
            let open = std::process::Command::new("/bin/sh")
                .args(["-c", &clone(&from, "open")])
                .current_dir(&root)
                .status()
                .unwrap();
            assert!(open.success(), "outside the sandbox it goes");
            std::fs::remove_dir_all(root.join("open")).unwrap();
            let out = sandboxed(&policy, &format!("{} || echo REFUSED", clone(&from, to)));
            assert!(out.contains("REFUSED"), "{out}");
            assert!(!root.join(to).exists());
        }
        let out = sandboxed(
            &policy,
            "mkdir p && cp -Rc sub/plain p && cp -R p q && echo COPIED",
        );
        assert!(out.contains("COPIED"), "{out}");
    }

    /// Another project's `.env` below the home folder is closed as the working folder's own; a package's in a cache a
    /// build reads stays open, and a secret inside such a cache does not open with it.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_env_files_of_other_projects_are_closed_but_not_a_packages_in_the_caches() {
        if !tried() {
            return;
        }
        let home = temp("home-env");
        let root = home.join("projects/mine");
        std::fs::create_dir_all(&root).unwrap();
        for path in [
            "projects/other/.env",
            "projects/other/deep/prod.env",
            "projects/other/readme.txt",
            ".cargo/registry/src/dotenv/.env",
            ".cache/huggingface/token",
            ".codex/auth.json",
        ] {
            let path = home.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "TEXT").unwrap();
        }
        let policy = Policy::new(&root, &home, &[], &[]);
        let read = |path: &str| {
            let out = sandboxed(&policy, &format!("cat '{}'", home.join(path).display()));
            out.contains("TEXT")
        };
        assert!(!read("projects/other/.env"));
        assert!(!read("projects/other/deep/prod.env"));
        assert!(read("projects/other/readme.txt"));
        assert!(read(".cargo/registry/src/dotenv/.env"));
        assert!(!read(".cache/huggingface/token"));
        assert!(!read(".codex/auth.json"));
        let _ = std::fs::remove_dir_all(&home);
    }

    /// The process [`no_command_reads_another_programs_environment`] starts: it waits with a marker in its environment,
    /// or says whether it can read that marker in the process it is told of. Nothing at all in a usual run.
    #[cfg(target_os = "macos")]
    #[test]
    fn helper_for_the_environment_test() {
        match std::env::var("GLUT_TEST_PROCARGS").as_deref() {
            Ok("wait") => std::thread::sleep(std::time::Duration::from_secs(20)),
            Ok(pid) => {
                /// `CTL_KERN` and `KERN_PROCARGS2` of `<sys/sysctl.h>`.
                const PROCARGS: [std::ffi::c_int; 2] = [1, 49];
                unsafe extern "C" {
                    fn sysctl(
                        name: *mut std::ffi::c_int,
                        names: std::ffi::c_uint,
                        held: *mut std::ffi::c_void,
                        length: *mut usize,
                        new: *mut std::ffi::c_void,
                        new_length: usize,
                    ) -> std::ffi::c_int;
                }
                let mut name = [PROCARGS[0], PROCARGS[1], pid.parse().unwrap()];
                let mut held = vec![0u8; 1 << 20];
                let mut length = held.len();
                let nothing = std::ptr::null_mut();
                // SAFETY: `name` holds three numbers, `held` is `length` bytes long, and both outlive the call.
                let failed = unsafe {
                    sysctl(
                        name.as_mut_ptr(),
                        3,
                        held.as_mut_ptr().cast(),
                        &mut length,
                        nothing,
                        0,
                    )
                };
                let marker = b"GLUT_TEST_MARKER=1";
                let seen =
                    failed == 0 && held[..length].windows(marker.len()).any(|at| at == marker);
                println!("marker {}", if seen { "READ" } else { "hidden" });
            }
            Err(_) => {}
        }
    }

    /// Any process of the same user may ask macOS for another's environment: from the sandbox only for what the command
    /// started itself.
    #[cfg(target_os = "macos")]
    #[test]
    fn no_command_reads_another_programs_environment() {
        if !tried() {
            return;
        }
        let root = temp("procargs");
        let policy = Policy::new(&root, Path::new("/nonexistent"), &[], &[]);
        let me = std::env::current_exe().unwrap();
        let helper = "sandbox::tests::helper_for_the_environment_test";
        let mut other = std::process::Command::new(&me)
            .args(["--exact", helper, "--nocapture"])
            .env("GLUT_TEST_PROCARGS", "wait")
            .env("GLUT_TEST_MARKER", "1")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let me = me.display();
        let looks =
            |pid: &str| format!("GLUT_TEST_PROCARGS={pid} '{me}' --exact {helper} --nocapture");
        let id = other.id().to_string();
        let own = format!(
            "GLUT_TEST_MARKER=1 GLUT_TEST_PROCARGS=wait '{me}' --exact {helper} >/dev/null & \
             at=$!; sleep 0.3; {}; kill $at",
            looks("$at")
        );
        let foreign = sandboxed(&policy, &looks(&id));
        let started = sandboxed(&policy, &own);
        // Unsandboxed the same question is answered: the test asks the right thing.
        let open = std::process::Command::new("/bin/sh")
            .args(["-c", &looks(&id)])
            .output()
            .unwrap();
        other.kill().unwrap();
        let _ = other.wait();
        let _ = std::fs::remove_dir_all(&root);
        assert!(String::from_utf8_lossy(&open.stdout).contains("marker READ"));
        assert!(foreign.contains("marker hidden"), "{foreign}");
        assert!(started.contains("marker READ"), "{started}");
    }
}
