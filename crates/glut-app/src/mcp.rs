//! `/mcp` (T56): the session's MCP servers and how each stands, signing in to a hosted one
//! and out again, adding a server to the owner's `~/.glut/mcp.json` and removing it — the same as `glut mcp`. The work
//! runs beside the screen; what it comes to arrives as [`Step`]s. Glut never opens a browser unasked: only the
//! owner's `/mcp login` does, after the note that names where they will sign in. What is done to a server is done in
//! every running session it belongs to ([`Reach`]), or, with none running, tried once and kept for the next.

use std::path::{Path, PathBuf};

use glut::mcp::approval::Approvals;
use glut::mcp::config::{self, Origin, ServerConfig, ServerEntry};
use glut::mcp::keys::Signed;
use glut::mcp::oauth::{self, Begun, SignedOut};
use glut::mcp::{Keys, Servers, State, line};
use tokio::sync::{mpsc, oneshot};
use tokio::task::AbortHandle;

use crate::session::{Parts, Report};
use crate::text::Tone;

/// What a `/mcp` command came to, for the screen.
pub enum Step {
    /// A note for the stream.
    Note(String, Tone),
    /// The owner types a token for the server, hidden: it takes no OAuth Glut can use — or, `registered_only`, takes
    /// one only from a client registered beforehand.
    AskToken {
        name: String,
        host: String,
        registered_only: bool,
    },
    /// The owner types the secret of their own client (`"oauth": {"clientId"}`), or none; the sign-in then begins.
    AskClientSecret { name: String, client: String },
    /// The address to sign in at is shown: the owner's ⏎ opens it in this machine's browser, Esc leaves it.
    Open { address: String },
    /// Sign-in `id` waits for the browser; an address the owner pastes back (`/mcp login <name> <address>`) goes
    /// here.
    Waiting {
        name: String,
        id: u64,
        /// The address to sign in at, for a surface that opens it itself.
        address: String,
        /// The host the server gets its tokens from, where it is another than the one signed in at.
        tokens: Option<String>,
        paste: oneshot::Sender<String>,
    },
    /// Sign-in `id` of `name` ended: nothing waits for its paste any more (a newer one of the same server still may).
    Ended { name: String, id: u64 },
    /// How the server stands after what was done to it, for a surface that says it in its own words; the note says the
    /// same.
    Stands { name: String, state: State },
}

/// What a command about a server reaches: the owner's servers, and the running sessions they belong to.
#[derive(Clone, Default)]
pub struct Reach {
    pub home: PathBuf,
    /// The folder whose `.mcp.json` counts beside the owner's file, as the session there reads it; `None`: the owner's
    /// file alone.
    pub folder: Option<PathBuf>,
    /// The sessions, each by its folder and its servers, the one the owner speaks in first. Never one that was given
    /// no servers (a helper's copy, an arena's member): what is connected here would join it.
    pub sessions: Vec<(PathBuf, Servers)>,
}

impl Reach {
    /// One session alone.
    pub fn of(parts: &Parts) -> Self {
        let folder = parts.config.cwd.clone();
        Self {
            home: parts.home.clone(),
            sessions: vec![(folder.clone(), parts.tools.servers().clone())],
            folder: Some(folder),
        }
    }

    fn keys(&self) -> Result<Keys, String> {
        Keys::owner(&self.home).map_err(|err| err.to_string())
    }

    /// The sessions `entry` belongs to: every one for the owner's, those of its folder for a project's.
    fn with<'a>(&'a self, entry: &'a ServerEntry) -> impl Iterator<Item = &'a Servers> {
        self.sessions
            .iter()
            .filter(|(folder, _)| {
                entry.origin == Origin::Owner || Some(folder) == self.folder.as_ref()
            })
            .map(|(_, servers)| servers)
    }

    /// The server `name`, or the note why there is none — or why it is not the owner's to use yet (a project's server
    /// not approved).
    fn entry(&self, name: &str) -> Result<ServerEntry, String> {
        let known = known(self)?
            .into_iter()
            .find(|known| known.entry.name == name)
            .ok_or_else(|| tr!(mcp_no_server, name = name))?;
        if known.state == Some(State::Refused) {
            return Err(tr!(mcp_refused, name = name));
        }
        Ok(known.entry)
    }

    /// Connects `entry` in every session it belongs to — with none, once, to see that it answers — and says how it
    /// stands where the owner is.
    async fn connect(&self, entry: &ServerEntry, keys: &Keys) -> State {
        let mut sessions = self.with(entry).cloned();
        let first = sessions.next().unwrap_or_default();
        for servers in sessions {
            let (entry, keys) = (entry.clone(), keys.clone());
            tokio::spawn(async move { servers.connect(entry, &keys).await });
        }
        first.connect(entry.clone(), keys).await
    }
}

/// A server as the owner knows it.
#[derive(Debug, Clone)]
pub struct Known {
    pub entry: ServerEntry,
    /// How it stands in the session the owner speaks in; `None`: it is not in it, it comes with the next.
    pub state: Option<State>,
}

/// The servers there are: the files' as they stand now, then what the session holds beside them.
///
/// # Errors
///
/// Why the owner's file cannot be read or does not parse, in their words. The project's is [`project_unread`]: their
/// own servers are theirs all the same.
pub fn known(reach: &Reach) -> Result<Vec<Known>, String> {
    let theirs = config::owner(&reach.home).map_err(|err| tr!(mcp_error, reason = err))?;
    let whole = reach.folder.as_ref();
    let whole = whole.and_then(|folder| config::load(&reach.home, folder).ok());
    let entries = whole.unwrap_or(theirs);
    let mut held = reach.sessions.first().map(|(_, servers)| servers.list());
    let mut known = Vec::with_capacity(entries.len());
    for entry in entries {
        let held = held.as_mut().and_then(|held| {
            let at = held.iter().position(|held| held.entry.name == entry.name)?;
            Some(held.remove(at))
        });
        let state = match held {
            Some(held) if held.entry == entry => Some(stands(held)),
            // Another one than the session holds, or none of its: a project's needs its own yes.
            _ if entry.origin == Origin::Project && !approved(reach, &entry)? => {
                Some(State::Refused)
            }
            _ => None,
        };
        known.push(Known { entry, state });
    }
    // One of another project's is nothing here: only a session in the background holds it.
    let here = |origin| origin == Origin::Owner || reach.folder.is_some();
    let held = held.into_iter().flatten();
    known.extend(
        held.filter(|held| here(held.entry.origin))
            .map(|held| Known {
                entry: held.entry.clone(),
                state: Some(stands(held)),
            }),
    );
    Ok(known)
}

/// How a server of the session stands, why it did not come up in the owner's words.
fn stands(held: glut::mcp::Listed) -> State {
    match held.state {
        State::Failed(reason) => State::Failed(in_words(&held.entry, &reason)),
        state => state,
    }
}

/// Why the project's file cannot be read or does not parse, where it cannot.
pub fn project_unread(reach: &Reach) -> Option<String> {
    let read = config::load(&reach.home, reach.folder.as_ref()?);
    // Only the project's own: with the owner's file broken there is nothing to say of it.
    let mine = config::owner(&reach.home).is_ok();
    read.err().filter(|_| mine).map(|err| err.to_string())
}

/// Why the server `entry` did not come up, in the owner's words where Glut knows it: `reason` as the core has it else.
pub fn in_words(entry: &ServerEntry, reason: &str) -> String {
    match glut::mcp::missing_program(&entry.config, reason) {
        Some(program) => tr!(mcp_no_program, program = program),
        None => {
            let own = format!("MCP server {}: ", entry.name);
            crate::reasons::told(reason.strip_prefix(&own).unwrap_or(reason))
        }
    }
}

/// Whether the owner let this very server of the folder start.
fn approved(reach: &Reach, entry: &ServerEntry) -> Result<bool, String> {
    let Some(folder) = &reach.folder else {
        return Ok(false);
    };
    let hash = entry.config_hash().map_err(|err| err.to_string())?;
    let approvals = Approvals::load(&reach.home).map_err(|err| tr!(mcp_error, reason = err))?;
    Ok(approvals.is_approved(folder, &entry.name, &hash))
}

/// What a server is signed in with — never the secret itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signs {
    /// Glut starts it itself: there is nothing to sign in to.
    Never,
    /// The `Authorization` header of its entry does it.
    Header,
    /// A sign-in in the browser.
    Browser,
    /// A token the owner typed.
    Token,
    /// Nothing is kept for it.
    Nothing,
}

/// What `entry` is signed in with. It reads the secret store.
pub fn signs(keys: &Keys, entry: &ServerEntry) -> Signs {
    match (&entry.config, hosted(entry)) {
        (ServerConfig::Stdio { .. }, _) => Signs::Never,
        (ServerConfig::Http { .. }, Err(_)) => Signs::Header,
        // One sign-in that cannot be read leaves the others listed.
        (_, Ok(url)) => match keys.signed(&entry.name, &url).ok().flatten() {
            Some(Signed::OAuth(_)) => Signs::Browser,
            Some(Signed::Token(_)) => Signs::Token,
            None => Signs::Nothing,
        },
    }
}

/// The number the next sign-in is told by.
static SIGN_INS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The number the next sign-in is told by — an MCP server's or a subscription's (PV4), one count for both.
pub fn next_sign_in() -> u64 {
    SIGN_INS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// What a hidden entry is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretFor {
    Token {
        name: String,
    },
    ClientSecret {
        name: String,
    },
    /// A provider's new key (`/provider key [id]`, T70): kept under `account` — the entry around it unchanged.
    Key {
        id: String,
        account: String,
    },
}

/// A secret the owner types, hidden (T56): a server's token, a client's secret.
pub struct Secret {
    /// What is asked, shown before the hidden text.
    pub prompt: String,
    pub typed: String,
    pub purpose: SecretFor,
    /// When it was asked: a key typed for the input in the moment it came up is not the secret's.
    pub opened: std::time::Instant,
}

/// What waits for the owner's word in the terminal, ⏎ or Esc.
pub struct Opening {
    pub what: Opens,
    pub opened: std::time::Instant,
}

/// What that word is for.
pub enum Opens {
    /// The address of a sign-in opens in the browser.
    Address(String),
    /// A project's server may start.
    Server(Asking),
}

/// The dots the hidden text shows once anything is typed: that a paste landed, never how long the secret is.
pub const DOTS: &str = "••••••••";

fn note(reports: &mpsc::UnboundedSender<Report>, text: String, tone: Tone) {
    let _ = reports.send(Report::Mcp(Step::Note(text, tone)));
}

/// The session's servers, each with how it stands.
pub fn listing(servers: &Servers) -> String {
    let listed = servers.list();
    if listed.is_empty() {
        return tr!(mcp_none).to_owned();
    }
    let mut lines = vec![tr!(mcp_head).to_owned()];
    for server in listed {
        let state = match &server.state {
            State::Starting => tr!(mcp_starting).to_owned(),
            State::Connected { tools } => tr!(mcp_connected, count = tools),
            State::SignIn => tr!(mcp_wants, name = server.entry.name),
            State::Failed(reason) => tr!(mcp_failed, reason = in_words(&server.entry, reason)),
            State::Refused => tr!(mcp_refused, name = server.entry.name),
        };
        let what = line::named(&server.entry.config);
        let origin = match server.entry.origin {
            Origin::Owner => String::new(),
            Origin::Project => format!(" ({})", tr!(mcp_project)),
        };
        lines.push(format!("  {}  {what}{origin} — {state}", server.entry.name));
    }
    crate::text::clean(&lines.join("\n"))
}

/// The URL of a hosted server the owner can sign in to; a refusal says why not.
fn hosted(entry: &ServerEntry) -> Result<String, String> {
    match &entry.config {
        ServerConfig::Stdio { .. } => Err(tr!(mcp_stdio_no_login, name = entry.name)),
        ServerConfig::Http { headers, .. }
            if headers
                .keys()
                .any(|name| name.eq_ignore_ascii_case("authorization")) =>
        {
            Err(tr!(mcp_header_login, name = entry.name))
        }
        ServerConfig::Http { url, .. } => Ok(url.clone()),
    }
}

/// Whether one can sign in to the server `name`; a refusal says why not.
///
/// # Errors
///
/// Why not, in the owner's words.
pub fn signs_in(reach: &Reach, name: &str) -> Result<(), String> {
    hosted(&reach.entry(name)?).map(|_| ())
}

/// `/mcp login <name>`: a sign-in begun beside the screen — the client's secret asked first where the owner's own
/// client has none kept, a token where the server takes no OAuth. What comes back calls it off.
pub fn login(
    reach: Reach,
    name: &str,
    reports: mpsc::UnboundedSender<Report>,
) -> Option<AbortHandle> {
    let found = reach
        .entry(name)
        .and_then(|entry| Ok((hosted(&entry)?, entry)));
    let (entry, url) = match found {
        Ok((url, entry)) => (entry, url),
        Err(reason) => {
            note(&reports, reason, Tone::Quiet);
            return None;
        }
    };
    let keys = match reach.keys() {
        Ok(keys) => keys,
        Err(reason) => {
            note(&reports, tr!(mcp_error, reason = reason), Tone::Fault);
            return None;
        }
    };
    if let ServerConfig::Http {
        oauth: Some(client),
        ..
    } = &entry.config
        && keys.client_secret(name, &url).ok().flatten().is_none()
    {
        let _ = reports.send(Report::Mcp(Step::AskClientSecret {
            name: name.to_owned(),
            client: client.client_id.clone(),
        }));
        return None;
    }
    Some(begin(reach, entry, url, keys, reports))
}

/// The sign-in itself, once nothing more is to be asked first.
fn begin(
    reach: Reach,
    entry: ServerEntry,
    url: String,
    keys: Keys,
    reports: mpsc::UnboundedSender<Report>,
) -> AbortHandle {
    let task = tokio::spawn(async move {
        let name = entry.name.clone();
        let sign_in = match oauth::begin(&name, &entry.config, &keys).await {
            Ok(Begun::Open) => return note(&reports, tr!(mcp_open, name = name), Tone::Quiet),
            Ok(Begun::Token { registered_only }) => {
                if registered_only {
                    note(&reports, tr!(mcp_registered_only, name = name), Tone::Quiet);
                }
                let _ = reports.send(Report::Mcp(Step::AskToken {
                    host: glut::mcp::keys::host_of(&url),
                    name,
                    registered_only,
                }));
                return;
            }
            Ok(Begun::SignIn(sign_in)) => sign_in,
            Err(err) => {
                return note(
                    &reports,
                    tr!(mcp_sign_in_failed, name = name, reason = err),
                    Tone::Fault,
                );
            }
        };
        note(
            &reports,
            tr!(
                mcp_sign_in_at,
                name = name,
                host = sign_in.host(),
                address = sign_in.address()
            ),
            Tone::Heed,
        );
        if let Some(host) = sign_in.token_host() {
            note(
                &reports,
                tr!(mcp_token_elsewhere, name = name, host = host),
                Tone::Heed,
            );
        }
        // Nothing opens by itself: the owner reads where they will sign in, then says so — over SSH they open the
        // address where they sit.
        if oauth::can_open() {
            let _ = reports.send(Report::Mcp(Step::Open {
                address: sign_in.address().to_owned(),
            }));
        } else {
            note(&reports, tr!(mcp_paste_back, name = name), Tone::Quiet);
        }
        let id = SIGN_INS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (paste, pasted) = oneshot::channel();
        let _ = reports.send(Report::Mcp(Step::Waiting {
            name: name.clone(),
            id,
            address: sign_in.address().to_owned(),
            tokens: sign_in.token_host(),
            paste,
        }));
        let finished = sign_in.finish(async { pasted.await.ok() }).await;
        let _ = reports.send(Report::Mcp(Step::Ended {
            name: name.clone(),
            id,
        }));
        match finished.and_then(|grant| keys.keep_grant(&name, &url, &grant)) {
            // On its own: a sign-in called off now is done all the same, and must not leave the server half connected.
            Ok(()) => join(reach, entry, keys, reports, Joins::SignedIn),
            Err(err) => note(
                &reports,
                tr!(mcp_sign_in_failed, name = name, reason = err),
                Tone::Fault,
            ),
        }
    });
    task.abort_handle()
}

/// Why a server is connected, as the note that it is says it.
#[derive(Clone, Copy)]
enum Joins {
    SignedIn,
    /// Added, changed, allowed or started anew.
    Up,
}

/// Connects `entry` at once, beside the screen: its tools join the sessions' it belongs to.
fn join(
    reach: Reach,
    entry: ServerEntry,
    keys: Keys,
    reports: mpsc::UnboundedSender<Report>,
    why: Joins,
) {
    tokio::spawn(async move {
        let name = entry.name.clone();
        let state = reach.connect(&entry, &keys).await;
        match &state {
            State::Connected { tools } => {
                let said = match why {
                    Joins::SignedIn => tr!(mcp_signed_in, name = name, count = tools),
                    Joins::Up => tr!(mcp_up, name = name, count = tools),
                };
                note(&reports, said, Tone::Fine);
            }
            State::SignIn => note(&reports, tr!(mcp_wants_note, name = name), Tone::Heed),
            State::Failed(reason) => note(
                &reports,
                tr!(mcp_not_up, name = name, reason = in_words(&entry, reason)),
                Tone::Fault,
            ),
            // Another word on this server overtook this one: what came of that is said there.
            State::Starting | State::Refused => return,
        }
        let state = match state {
            State::Failed(reason) => State::Failed(in_words(&entry, &reason)),
            state => state,
        };
        let _ = reports.send(Report::Mcp(Step::Stands { name, state }));
    });
}

/// What the owner typed hidden: a token kept and the server connected with it, or the client's secret kept and the
/// sign-in begun.
pub fn secret_given(
    reach: Reach,
    purpose: SecretFor,
    typed: String,
    reports: mpsc::UnboundedSender<Report>,
) -> Option<AbortHandle> {
    let refuse = |reason: String, tone| {
        note(&reports, reason, tone);
        None
    };
    let name = match &purpose {
        SecretFor::Token { name } | SecretFor::ClientSecret { name } => name.clone(),
        // `/provider key` never comes here: the screen sends it to `key::change` (T70).
        SecretFor::Key { id, .. } => id.clone(),
    };
    let found = reach
        .entry(&name)
        .and_then(|entry| Ok((hosted(&entry)?, entry)));
    let ((url, entry), keys) = match found.and_then(|found| Ok((found, reach.keys()?))) {
        Ok(found) => found,
        Err(reason) => return refuse(reason, Tone::Quiet),
    };
    let typed = typed.trim().to_owned();
    if typed.chars().any(|c| c.is_control() || c == ' ') {
        return refuse(tr!(secret_odd).to_owned(), Tone::Fault);
    }
    match purpose {
        SecretFor::Token { .. } => {
            if typed.is_empty() {
                return refuse(tr!(secret_none).to_owned(), Tone::Quiet);
            }
            if let Err(err) = keys.keep_token(&name, &url, &typed) {
                return refuse(tr!(mcp_error, reason = err), Tone::Fault);
            }
            join(reach, entry, keys, reports, Joins::SignedIn);
            None
        }
        SecretFor::ClientSecret { .. } => {
            // Empty: a public client — nothing to keep, and the next sign-in asks again.
            if !typed.is_empty()
                && let Err(err) = keys.keep_client_secret(&name, &url, &typed)
            {
                return refuse(tr!(mcp_error, reason = err), Tone::Fault);
            }
            Some(begin(reach, entry, url, keys, reports))
        }
        // `/provider key` never comes here (T70): `on_secret_key` sends it to `key::change`.
        SecretFor::Key { .. } => None,
    }
}

/// What a sign-out did, in the owner's words.
fn signed_out(name: &str, done: &SignedOut) -> String {
    match done {
        SignedOut::Nothing => tr!(mcp_out_nothing, name = name),
        SignedOut::Token => tr!(mcp_out_token, name = name),
        SignedOut::Revoked => tr!(mcp_out_revoked, name = name),
        SignedOut::NotOffered => tr!(mcp_out_here, name = name),
        SignedOut::RevokeFailed(reason) => tr!(mcp_out_failed, name = name, reason = reason),
    }
}

/// `/mcp logout <name>`: revoked at the server where it offers that, forgotten here, its tools withdrawn.
pub fn logout(reach: Reach, name: &str, reports: mpsc::UnboundedSender<Report>) {
    let found = reach
        .entry(name)
        .and_then(|entry| Ok((hosted(&entry)?, entry)));
    let ((url, entry), keys) = match found.and_then(|found| Ok((found, reach.keys()?))) {
        Ok(found) => found,
        Err(reason) => return note(&reports, reason, Tone::Quiet),
    };
    let name = name.to_owned();
    tokio::spawn(async move {
        match oauth::sign_out(&name, &url, &keys).await {
            Ok(done) => {
                if done != SignedOut::Nothing {
                    reach
                        .with(&entry)
                        .for_each(|servers| servers.signed_out(&name));
                }
                note(&reports, signed_out(&name, &done), Tone::Quiet);
            }
            Err(err) => note(&reports, tr!(mcp_error, reason = err), Tone::Fault),
        }
    });
}

/// `/mcp add <name> <url>` or `/mcp add <name> [NAME=value …] <command…>`: into the owner's file, then connected at
/// once.
pub fn add(reach: Reach, args: &str, reports: mpsc::UnboundedSender<Report>) {
    let named = || {
        // One Glut cannot take over: its first word names no server.
        if line::for_another(&line::words(args)?) {
            return None;
        }
        let (name, what) = args.trim().split_once(char::is_whitespace)?;
        Some((name.to_owned(), read(what, None)?))
    };
    // A line copied for Claude Code names the server itself.
    let copied = copied_name(args).and_then(|name| Some((name, read(args, None)?)));
    match copied.or_else(named) {
        Some((name, server)) => {
            if let Err(reason) = begin_with(reach, &name, &server, reports.clone()) {
                note(&reports, reason, Tone::Fault);
            }
        }
        None => note(&reports, tr!(mcp_usage).to_owned(), Tone::Quiet),
    }
}

/// The server a line names ([`line`]); `None`: it names neither an address nor a command. `kept` is the one it changes.
pub fn read(what: &str, kept: Option<&ServerConfig>) -> Option<ServerConfig> {
    line::read(&line::words(what)?, kept)
}

/// The name `what` gives the server, where it is a line copied for Claude Code ([`line::copied`]).
pub fn copied_name(what: &str) -> Option<String> {
    line::copied(&line::words(what)?).map(|(name, _)| name)
}

/// Keeps `server` as `name` in the owner's file and connects it at once.
///
/// # Errors
///
/// Why it could not be kept, in the owner's words.
pub fn begin_with(
    reach: Reach,
    name: &str,
    server: &ServerConfig,
    reports: mpsc::UnboundedSender<Report>,
) -> Result<(), String> {
    if owned(&reach.home, name).is_ok() {
        return Err(tr!(mcp_name_taken, name = name));
    }
    let entry =
        config::add_whole(&reach.home, name, server).map_err(|err| tr!(mcp_error, reason = err))?;
    note(&reports, tr!(mcp_added, name = name), Tone::Quiet);
    let keys = reach.keys().unwrap_or_default();
    join(reach, entry, keys, reports, Joins::Up);
    Ok(())
}

/// Makes the owner's server `name` `server`, in its place, and connects it anew. What it was signed in with at another
/// address is forgotten: it belonged to that one. `began` is the server as the owner saw it when they began.
///
/// # Errors
///
/// Why it could not be changed, in the owner's words — also that it is no longer what they saw: nothing is changed
/// then.
pub fn change(
    reach: Reach,
    name: &str,
    began: &ServerConfig,
    server: &ServerConfig,
    reports: mpsc::UnboundedSender<Report>,
) -> Result<(), String> {
    let old = owned(&reach.home, name)?;
    if old.config != *began {
        return Err(tr!(mcp_changed_beside, name = name));
    }
    let entry =
        config::change(&reach.home, name, server).map_err(|err| tr!(mcp_error, reason = err))?;
    let keys = reach.keys().unwrap_or_default();
    if let Ok(url) = hosted(&old)
        && !matches!(server, ServerConfig::Http { url: new, .. } if *new == url)
    {
        let _ = keys.forget(name, &url);
        let _ = keys.forget_client_secret(name, &url);
    }
    join(reach, entry, keys, reports, Joins::Up);
    Ok(())
}

/// `/mcp restart <name>`: connected anew as its file has it now — one that did not start, one that hangs.
pub fn restart(reach: Reach, name: &str, reports: mpsc::UnboundedSender<Report>) {
    match reach
        .entry(name)
        .and_then(|entry| Ok((entry, reach.keys()?)))
    {
        Ok((entry, keys)) => join(reach, entry, keys, reports, Joins::Up),
        Err(reason) => note(&reports, reason, Tone::Quiet),
    }
}

/// A project's server the owner is asked about: this very one, in this folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Asking {
    pub folder: PathBuf,
    pub entry: ServerEntry,
}

impl Asking {
    /// What the owner's yes means, before the lines it covers.
    pub fn says(&self) -> String {
        let (name, folder) = (&self.entry.name, self.folder.display());
        let folder = crate::text::revealed(&folder.to_string());
        match &self.entry.config {
            ServerConfig::Stdio { .. } => tr!(mcp_allow_starts, name = name, folder = folder),
            ServerConfig::Http { .. } => tr!(mcp_allow_reaches, name = name, folder = folder),
        }
    }

    /// All the yes covers, a line each: the command or address, then every variable and header as written.
    pub fn lines(&self) -> Vec<String> {
        let described = self.entry.describe();
        described.lines().map(crate::text::revealed).collect()
    }

    /// What the yes to a program does not hold: the project's own files it runs, which a command may change afterwards
    /// — named where its command line names them (`node server` or `npm run x` does not).
    pub fn warns(&self) -> Option<String> {
        if !matches!(self.entry.config, ServerConfig::Stdio { .. }) {
            return None;
        }
        let files = self.entry.files_of(&self.folder);
        let files = crate::text::revealed(&files.join(", "));
        Some(if files.is_empty() {
            tr!(mcp_allow_any).to_owned()
        } else {
            tr!(mcp_allow_file, files = files)
        })
    }
}

/// `/mcp allow <name>`: the question whether the project's server `name` may start.
///
/// # Errors
///
/// Why there is nothing to ask, in the owner's words.
pub fn asking(reach: &Reach, name: &str) -> Result<Asking, String> {
    let known = known(reach)?
        .into_iter()
        .find(|known| known.entry.name == name)
        .ok_or_else(|| tr!(mcp_no_server, name = name))?;
    match (&reach.folder, known.state) {
        (Some(folder), Some(State::Refused)) => Ok(Asking {
            folder: folder.clone(),
            entry: known.entry,
        }),
        _ => Err(tr!(mcp_allowed_already, name = name)),
    }
}

/// The owner's yes to `asked`: kept for this very server in this folder, which then starts.
pub fn allow(reach: Reach, asked: Asking, reports: mpsc::UnboundedSender<Report>) {
    let kept = asked.entry.config_hash().and_then(|hash| {
        let mut approvals = Approvals::load(&reach.home)?;
        approvals.approve(&reach.home, &asked.folder, &asked.entry.name, &hash)
    });
    match kept {
        Ok(()) => {
            let keys = reach.keys().unwrap_or_default();
            join(reach, asked.entry, keys, reports, Joins::Up);
        }
        Err(err) => note(&reports, tr!(mcp_error, reason = err), Tone::Fault),
    }
}

/// The owner's own server `name`; a refusal says that it is none.
fn owned(home: &Path, name: &str) -> Result<ServerEntry, String> {
    config::owner(home)
        .map_err(|err| tr!(mcp_error, reason = err))?
        .into_iter()
        .find(|entry| entry.name == name)
        .ok_or_else(|| tr!(mcp_not_owners, name = name))
}

/// `/mcp remove <name>`: out of the owner's file — never a project's —, signed out, gone from the sessions.
pub fn remove(reach: Reach, name: &str, reports: mpsc::UnboundedSender<Report>) {
    let entry = match owned(&reach.home, name) {
        Ok(entry) => entry,
        Err(reason) => return note(&reports, reason, Tone::Quiet),
    };
    let name = name.to_owned();
    tokio::spawn(async move {
        if let ServerConfig::Http { url, .. } = &entry.config
            && let Ok(keys) = reach.keys()
        {
            let _ = keys.forget_client_secret(&name, url);
            match oauth::sign_out(&name, url, &keys).await {
                Ok(SignedOut::Nothing) => {}
                Ok(done) => note(&reports, signed_out(&name, &done), Tone::Quiet),
                Err(err) => note(&reports, tr!(mcp_error, reason = err), Tone::Fault),
            }
        }
        match config::remove(&reach.home, &name) {
            Ok(_) => {
                reach.with(&entry).for_each(|servers| servers.remove(&name));
                note(&reports, tr!(mcp_removed, name = name), Tone::Quiet);
            }
            Err(err) => note(&reports, tr!(mcp_error, reason = err), Tone::Fault),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A home and a project of its own, gone with the test. Its secrets are kept in a file, never the Keychain.
    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Self {
            let place =
                std::env::temp_dir().join(format!("glut-mcp-{name}-{}", std::process::id()));
            glut::own::goes_with_the_test(&place);
            std::fs::remove_dir_all(&place).ok();
            let place = Self(place);
            place.write(
                "home/.glut/providers.json",
                r#"{"credentialStore": "file"}"#,
            );
            for folder in ["one", "two"] {
                std::fs::create_dir_all(place.0.join(folder)).unwrap();
            }
            place
        }

        fn write(&self, path: &str, text: &str) {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn reach(&self, sessions: &[(&str, Servers)]) -> Reach {
            Reach {
                home: self.0.join("home"),
                folder: Some(self.0.join("one")),
                sessions: sessions
                    .iter()
                    .map(|(folder, servers)| (self.0.join(folder), servers.clone()))
                    .collect(),
            }
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    fn states(reach: &Reach) -> Vec<(String, Option<State>)> {
        let known = known(reach).unwrap().into_iter();
        known.map(|known| (known.entry.name, known.state)).collect()
    }

    /// How the server stood once what `does` began was over.
    async fn comes_to(does: impl FnOnce(mpsc::UnboundedSender<Report>)) -> Option<State> {
        let (reports, mut came) = mpsc::unbounded_channel();
        does(reports);
        let mut last = None;
        while let Some(report) = came.recv().await {
            if let Report::Mcp(Step::Stands { state, .. }) = report {
                last = Some(state);
            }
        }
        last
    }

    const PROJECTS: &str = r#"{"mcpServers": {"own": {"command": "/nowhere/theirs"},
        "theirs": {"command": "/nowhere/two", "args": ["--at", "a b"], "env": {"KEY": "1"}}}}"#;

    #[tokio::test]
    async fn a_projects_server_waits_for_the_owners_yes_to_that_very_one() {
        let place = Place::new("allow");
        place.write(
            "home/.glut/mcp.json",
            r#"{"mcpServers": {"own": {"command": "/nowhere/one"}}}"#,
        );
        place.write("one/.mcp.json", PROJECTS);
        let reach = place.reach(&[]);
        let named = |state| vec![("own".to_owned(), None), ("theirs".to_owned(), state)];
        assert_eq!(states(&reach), named(Some(State::Refused)));
        // Nothing but the question touches it, and the owner's own waits for none.
        assert!(signs_in(&reach, "theirs").is_err() && asking(&reach, "own").is_err());
        assert_eq!(
            comes_to(|reports| restart(reach.clone(), "theirs", reports)).await,
            None
        );
        let asked = asking(&reach, "theirs").unwrap();
        assert_eq!(asked.lines(), ["/nowhere/two --at \"a b\"", "env KEY=1"]);
        let state = comes_to(|reports| allow(reach.clone(), asked, reports)).await;
        assert!(matches!(state, Some(State::Failed(_))), "{state:?}");
        assert_eq!(states(&reach), named(None));
        assert!(asking(&reach, "theirs").is_err());
        // Another command under the same name is another server.
        place.write("one/.mcp.json", &PROJECTS.replace("--at", "--from"));
        assert_eq!(states(&reach), named(Some(State::Refused)));
        // The owner's file alone, where no folder is open.
        let alone = Reach {
            folder: None,
            ..reach
        };
        assert_eq!(states(&alone), [("own".to_owned(), None)]);
    }

    #[tokio::test]
    async fn what_is_done_to_a_server_reaches_the_sessions_it_belongs_to() {
        let place = Place::new("reach");
        place.write("one/.mcp.json", PROJECTS);
        let (here, there) = (Servers::default(), Servers::default());
        let reach = place.reach(&[("one", here.clone()), ("two", there.clone())]);
        let names = |servers: &Servers| {
            let listed = servers.list().into_iter();
            listed.map(|one| one.entry.name).collect::<Vec<_>>()
        };
        let state =
            comes_to(|reports| add(reach.clone(), "mine KEY=1 /nowhere/mine", reports)).await;
        assert!(matches!(state, Some(State::Failed(_))), "{state:?}");
        while names(&there).is_empty() {
            tokio::task::yield_now().await;
        }
        assert_eq!(
            (names(&here), names(&there)),
            (vec!["mine".into()], vec!["mine".into()])
        );
        // The project's stays in its project.
        let asked = asking(&reach, "theirs").unwrap();
        comes_to(|reports| allow(reach.clone(), asked, reports)).await;
        assert_eq!((names(&here).len(), names(&there).len()), (2, 1));

        // Changed in its place: the session holds the new one, the variable's value stays.
        let kept = known(&reach).unwrap().remove(0).entry.config;
        let line = line::shown(&kept).replace("mine", "other");
        let server = read(&line, Some(&kept)).unwrap();
        comes_to(|reports| change(reach.clone(), "mine", &kept, &server, reports).unwrap()).await;
        assert_eq!(here.entry("mine").unwrap().config, server);
        assert!(matches!(&server, ServerConfig::Stdio { command, env, .. }
            if command == "/nowhere/other" && env["KEY"] == "1"));
        let (reports, _came) = mpsc::unbounded_channel();
        assert!(
            change(reach.clone(), "theirs", &server, &server, reports).is_err(),
            "not the owner's"
        );

        // What was changed elsewhere since the owner looked is never written over.
        let (reports, _came) = mpsc::unbounded_channel();
        assert!(change(reach.clone(), "mine", &kept, &server, reports.clone()).is_err());
        // Nor is one that is there taken for a new one.
        assert!(begin_with(reach.clone(), "mine", &server, reports).is_err());
        assert_eq!(here.entry("mine").unwrap().config, server);

        comes_to(|reports| remove(reach.clone(), "mine", reports)).await;
        assert_eq!(
            (names(&here), names(&there)),
            (vec!["theirs".into()], Vec::new())
        );
        assert_eq!(states(&reach).len(), 2, "both the project's now");
    }

    #[tokio::test]
    async fn a_projects_broken_file_leaves_the_owner_their_servers() {
        let place = Place::new("broken");
        place.write("one/.mcp.json", "{");
        let reach = place.reach(&[("one", Servers::default())]);
        let state = comes_to(|reports| add(reach.clone(), "mine /nowhere/mine", reports)).await;
        let Some(State::Failed(reason)) = state else {
            panic!("{state:?}");
        };
        assert!(
            reason.contains("/nowhere/mine") && !reason.contains("cannot start"),
            "{reason}"
        );
        assert_eq!(states(&reach).len(), 1);
        assert!(project_unread(&reach).is_some());
        place.write("one/.mcp.json", PROJECTS);
        assert_eq!((states(&reach).len(), project_unread(&reach)), (3, None));
    }

    #[tokio::test]
    async fn another_address_forgets_what_the_old_one_was_signed_in_with() {
        let place = Place::new("change");
        place.write(
            "home/.glut/mcp.json",
            r#"{"mcpServers": {"web": {"type": "http", "url": "http://127.0.0.1:9/mcp"}}}"#,
        );
        let reach = place.reach(&[]);
        let keys = reach.keys().unwrap();
        let entry = || known(&reach).unwrap().remove(0).entry;
        assert_eq!(signs(&keys, &entry()), Signs::Nothing);
        keys.keep_token("web", "http://127.0.0.1:9/mcp", "token")
            .unwrap();
        assert_eq!(signs(&keys, &entry()), Signs::Token);
        for (line, signed) in [
            ("http://127.0.0.1:9/mcp -H X-Key:1", Signs::Token),
            ("http://127.0.0.1:8/mcp", Signs::Nothing),
            ("http://127.0.0.1:9/mcp", Signs::Nothing),
            ("http://127.0.0.1:9/mcp -H Authorization:x", Signs::Header),
            ("/nowhere/web", Signs::Never),
        ] {
            let server = read(line, None).unwrap();
            let began = entry().config;
            comes_to(|reports| change(reach.clone(), "web", &began, &server, reports).unwrap())
                .await;
            assert_eq!(signs(&keys, &entry()), signed, "{line}");
        }
    }
}
