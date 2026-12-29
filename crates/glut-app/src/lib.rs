//! What every surface of Glut shares (glut-notes/plans/glut-gui.md G14): a session's turns and the questions they ask,
//! the sessions kept, the owner's text commands, the messages between agents and windows, and the words Glut says in
//! each of its languages. The library `glut` is the harness; this crate is what a screen built on it needs beside it —
//! the terminal UI (`glut-tui`), an editor's session and the window each draw it their own way.

// `tr!` reaches the library through this crate, so a crate using the macro needs no `glut` of its own.
#[doc(hidden)]
pub use glut as __glut;

#[macro_use]
pub mod texts;
pub mod arena;
pub mod ask;
pub mod bench;
pub mod beside;
pub mod branch;
pub mod btw;
pub mod budget;
pub mod calls;
pub mod choices;
pub mod clean;
pub mod commands;
pub mod crew;
pub mod diff;
pub mod drawings;
pub mod editing;
pub mod export;
pub mod finder;
pub mod forms;
pub mod given;
pub mod goal;
pub mod goes_on;
pub mod guides;
pub mod held;
pub mod helpers;
pub mod highlight;
pub mod host;
pub mod ide;
pub mod key;
pub mod layout;
pub mod lent;
pub mod linebreak;
pub mod log;
pub mod login;
pub mod looping;
pub mod mail;
pub mod markdown;
pub mod marks;
pub mod mcp;
pub mod memory;
pub mod meter;
pub mod models;
pub mod news;
pub mod notify;
pub mod own_copy;
pub mod paid;
pub mod pasted;
pub mod plan;
pub mod plugins;
pub mod prefs;
pub mod projects;
pub mod providers;
pub mod reading;
pub mod reasons;
pub mod requests;
pub mod review;
pub mod rewind;
pub mod roles;
pub mod roster;
pub mod said;
pub mod schedule;
pub mod scheduled;
pub mod session;
pub mod sessions;
pub mod shell;
pub mod source;
pub mod spending;
pub mod spoken;
pub mod squad;
pub mod store;
pub mod suggest;
pub mod team;
pub mod tell;
pub mod text;
pub mod todos;
pub mod version;
pub mod vi;
pub mod warm;
pub mod watch;
pub mod who;
pub mod worktree;
