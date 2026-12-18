//! What every surface of Glut shares (glut-notes/plans/glut-gui.md G14): a session's turns and the questions they ask,
//! the sessions kept, the owner's text commands, the messages between agents and windows, and the words Glut says in
//! each of its languages. The library `glut` is the harness; this crate is what a screen built on it needs beside it —
//! the terminal UI (`glut-tui`), an editor's session and the window each draw it their own way.

// `tr!` reaches the library through this crate, so a crate using the macro needs no `glut` of its own.
#[doc(hidden)]
pub use glut as __glut;

#[macro_use]
pub mod texts;
pub mod ask;
pub mod branch;
pub mod choices;
pub mod diff;
pub mod export;
pub mod finder;
pub mod held;
pub mod helpers;
pub mod host;
pub mod ide;
pub mod key;
pub mod layout;
pub mod linebreak;
pub mod log;
pub mod looping;
pub mod marks;
pub mod mcp;
pub mod meter;
pub mod moved;
pub mod notify;
pub mod prefs;
pub mod projects;
pub mod roster;
pub mod said;
pub mod session;
pub mod sessions;
pub mod shell;
pub mod store;
pub mod tell;
pub mod text;
pub mod warm;
pub mod who;
