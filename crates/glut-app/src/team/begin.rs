//! `/bg`: what the owner has a new agent begin as.

use glut::agents::Catalog;

use crate::layout::is_name;
use crate::worktree::Tree;

/// Where a new session works.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// Asked in a git repository; this folder elsewhere.
    Ask,
    /// The folder of the one that asks for it.
    Here,
    /// A new worktree on this new branch.
    Tree(String),
    /// A worktree made before, found again (TUI9e).
    Kept(Tree),
}

/// An agent for the background: how it is called, what it plays, where it works, and what it begins with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Background {
    pub name: Option<String>,
    pub role: Option<String>,
    pub place: Place,
    /// Its first message; `None`: it waits for one.
    pub task: Option<String>,
}

impl Background {
    /// The agent as a session that plays `ours` starts it: with no role named, it plays that one too — a role narrows,
    /// and an agent begun from it is not free of it unsaid.
    pub fn under(mut self, ours: Option<&str>) -> Self {
        self.role = self.role.or_else(|| ours.map(str::to_owned));
        self
    }
}

/// `/bg`'s words: a name, `as <role>`, and where — `here`, or `tree` with an optional branch name. Words that are none
/// of it are its task, read as [`told`] reads one: `/bg fix the tests as builder --tree`.
///
/// # Errors
///
/// What `/bg` takes, for a word it does not.
pub fn parse_background(rest: &str, roles: &Catalog) -> Result<Background, String> {
    let reason = match named(rest) {
        Ok(background) => return Ok(background),
        Err(reason) => reason,
    };
    let Told {
        message,
        role,
        tree,
    } = told(rest, roles);
    // One word alone is a name mistyped.
    if !message.contains(char::is_whitespace) {
        return Err(reason);
    }
    Ok(Background {
        name: None,
        role: role.map(str::to_owned),
        place: if tree {
            Place::Tree(String::new())
        } else {
            Place::Here
        },
        task: Some(message.to_owned()),
    })
}

/// `/bg`'s words without a task.
fn named(rest: &str) -> Result<Background, String> {
    let mut name = None;
    let mut role = None;
    let mut place = Place::Ask;
    let mut words = rest.split_whitespace().peekable();
    while let Some(word) = words.next() {
        match word {
            "here" => place = Place::Here,
            "as" => match words.next() {
                Some(given) => role = Some(given.to_owned()),
                None => return Err(tr!(bg_as_usage).to_owned()),
            },
            "tree" => {
                let branch = words.next_if(|next| !matches!(*next, "here" | "tree" | "as"));
                place = Place::Tree(branch.unwrap_or_default().to_owned());
            }
            given if name.is_none() && is_name(given) => name = Some(given.to_owned()),
            other => return Err(tr!(bg_unknown, word = other)),
        }
    }
    Ok(Background {
        name,
        role,
        place,
        task: None,
    })
}

/// What `/bg` was told: the message, the role its session plays, and whether it gets a worktree of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Told<'a> {
    pub message: &'a str,
    pub role: Option<&'a str>,
    pub tree: bool,
}

/// `/bg`'s `words` taken apart: the role and the worktree may stand on either side of the message, in any order.
pub fn told<'a>(words: &'a str, roles: &Catalog) -> Told<'a> {
    let (words, tree) = apart(words);
    let (message, role) = with_role(words, roles);
    let (message, between) = if role.is_some() {
        apart(message)
    } else {
        (message, false)
    };
    Told {
        message,
        role,
        tree: tree || between,
    }
}

/// `/bg`'s `words` without the role they name before the message or after it, and that role: `as reviewer look at the
/// change`, `look at the change as reviewer`. "Fix it as planned" names none.
fn with_role<'a>(words: &'a str, roles: &Catalog) -> (&'a str, Option<&'a str>) {
    let known = |word: &str| roles.get(word).is_some();
    let words = words.trim();
    if let Some(rest) = words.strip_prefix("as ") {
        let rest = rest.trim_start();
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (role, message) = rest.split_at(end);
        if known(role) {
            return (message.trim_start(), Some(role));
        }
    }
    if let Some((before, role)) = words.rsplit_once(char::is_whitespace)
        && let Some(message) = before.trim_end().strip_suffix("as")
        && message.ends_with(char::is_whitespace)
        && known(role)
    {
        return (message.trim_end(), Some(role));
    }
    (words, None)
}

/// `/bg`'s `words` without the word for a worktree of its own, before or after the message, and whether it stood there.
pub fn apart(words: &str) -> (&str, bool) {
    const TREE: &str = "--tree";
    let words = words.trim();
    let ends = |rest: &str| rest.is_empty() || rest.starts_with(char::is_whitespace);
    if let Some(rest) = words.strip_prefix(TREE).filter(|rest| ends(rest)) {
        return (rest.trim_start(), true);
    }
    match words.strip_suffix(TREE) {
        Some(rest) if rest.ends_with(char::is_whitespace) => (rest.trim_end(), true),
        _ => (words, false),
    }
}
