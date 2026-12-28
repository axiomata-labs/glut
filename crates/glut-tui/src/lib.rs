//! Glut's terminal interface: a full-screen session over the glut harness — run by the
//! standalone `glut`, and by a host that runs Glut for its own ends (TUI8a): [`run`] takes the terminal for one
//! session built as a [`Launch`] says, with a [`Host`] taking part in it.

#[macro_use]
extern crate glut_app;
use glut_app::memory;
use glut_app::texts;
mod acp;
mod agents;
mod app;
mod arena;
mod background;
use glut_app::bench;
use glut_app::beside;
use glut_app::branch;
mod btw;
use glut_app::choices;
use glut_app::clean;
mod cli_help;
mod commands;
mod diagrams;
use glut_app::export;
use glut_app::finder;
mod follow;
mod footer;
mod form;
mod glimm;
mod graphics;
mod helpbox;
use glut_app::held;
use glut_app::helpers;
mod highlight;
pub use glut_app::host;
use glut_app::ide;
mod input;
use glut_app::key;
use glut_app::layout;
use glut_app::linebreak;
mod links;
mod live;
pub use glut_app::log;
use glut_app::login;
use glut_app::looping;
mod manual;
mod markdown;
use glut_app::mail;
use glut_app::mcp;
mod meter;
pub mod motion;
use glut_app::news;
mod notify;
mod panes;
mod paths;
mod picker;
mod pictures;
mod plan;
mod plugin_tab;
use glut_app::prefs;
use glut_app::projects;
mod review;
use glut_app::roles;
mod runs;
use glut_app::said;
use glut_app::{schedule, scheduled};
mod screen;
mod scrollback;
mod select;
use glut_app::session;
use glut_app::sessions;
pub mod setup;
use glut_app::shell;
use glut_app::store;
use glut_app::suggest;
use glut_app::team;
use glut_app::tell;
use glut_app::text;
mod squad;
mod theme;
mod tiles;
mod todos;
mod transcript;
use glut_app::version;
mod vi;
mod view;
mod words;
use glut_app::spending;
use glut_app::warm;
mod watch;
use glut_app::worktree;

pub use acp::serve as acp_serve;
pub use clean::{
    Command as CleanCommand, auto as clean_auto, freed as clean_freed, headless as clean_headless,
};
pub use cli_help::{localized as localized_cli, untranslated as untranslated_cli};
pub use export::{Format as ExportFormat, headless as export_headless};
pub use finder::headless as search_headless;
pub use follow::{resolve as watched_log, watch};
pub use glut_app::scheduled::{Command as ScheduleCommand, headless as schedule_headless};
pub use host::{
    EngineChoice, Host, HostFuture, HostLink, Instructions, Launch, Log, Search, Servers, Signal,
    Standalone, State, Turn,
};
pub use panes::Switch;
pub use screen::{Open, restart_in, run, standalone, standalone_switching};
pub use spending::headless as spending_headless;
pub use texts::force as force_language;

/// The language a command starts in before any session does (`glut --help`, `glut watch`): the one `/language` kept,
/// else the system's — a `--lang` forced before wins (T48).
pub fn apply_kept_language() {
    let kept = glut::permissions::settings::home_dir()
        .ok()
        .and_then(|home| prefs::Prefs::load(&home).language);
    texts::apply(kept.as_deref(), None);
}
