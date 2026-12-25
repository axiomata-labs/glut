//! Links among the names the sandbox holds: a `.env` that leads to keys kept elsewhere, a `.claude` shared between
//! repositories. The rules go by a file's name and place, and the systems judge where a link leads — so what it leads
//! to is held as the name itself ([`super::Policy::linked_secrets`], [`super::Policy::linked_names`]).

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::scan::Identity;

/// How many links a chain may have; the systems give up sooner.
const MOST_HOPS: usize = 40;
/// How many links of the commands' own are kept in mind.
const MOST_MADE: usize = 10_000;

/// A link of a held name, as one search saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// Every link on the way, the held name first: replacing one leads the name elsewhere.
    pub hops: Vec<PathBuf>,
    /// Where it leads in the end.
    pub real: PathBuf,
    /// It is a secret `.env`; otherwise a protected name.
    pub secret: bool,
    pub(super) id: Identity,
}

impl Link {
    /// The link at `path`; `None` for one that leads nowhere.
    pub(super) fn at(path: &Path, secret: bool, id: Identity) -> Option<Self> {
        let real = path.canonicalize().ok()?;
        let mut hops = vec![path.to_path_buf()];
        while hops.len() < MOST_HOPS {
            let last = hops.last()?;
            let Ok(target) = std::fs::read_link(last) else {
                break;
            };
            let next = last.parent()?.join(target);
            // By its real folder, as the rules name a path; its own name may be the next link.
            let (folder, name) = (next.parent()?.canonicalize().ok()?, next.file_name());
            hops.push(name.map_or(folder.clone(), |name| folder.join(name)));
        }
        hops.retain(|hop| hop.is_symlink());
        Some(Link {
            hops,
            real,
            secret,
            id,
        })
    }
}

/// What this process keeps in mind of links across commands.
#[derive(Default)]
struct Kept {
    /// The `.env` links a command made: it named a file it could read, no secret of the owner's. Held, it would close
    /// that file to every later command (`ln -s src/main.rs x.env`).
    made: HashSet<Identity>,
    /// What a secret link led to that a command took away: closed all the same, as no mount holds a link on Linux.
    orphaned: BTreeSet<PathBuf>,
}

static KEPT: Mutex<Option<Kept>> = Mutex::new(None);

fn kept() -> MutexGuard<'static, Option<Kept>> {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a command of this process made the secret link `id`.
pub(super) fn is_a_commands(id: &Identity) -> bool {
    kept().as_ref().is_some_and(|kept| kept.made.contains(id))
}

/// What secret links led to that are gone.
pub(super) fn orphaned() -> Vec<PathBuf> {
    let kept = kept();
    kept.iter()
        .flat_map(|kept| kept.orphaned.iter().cloned())
        .collect()
}

/// Keeps in mind what a command did to the secret links, by the searches `before` and `after` it.
pub(super) fn settle(before: &[Link], after: &[Link]) {
    let secret = |links: &'_ [Link]| -> Vec<Link> {
        links.iter().filter(|link| link.secret).cloned().collect()
    };
    let (before, after) = (secret(before), secret(after));
    if before == after {
        return;
    }
    let mut kept = kept();
    let kept = kept.get_or_insert_default();
    let gone = before
        .iter()
        .filter(|link| !after.iter().any(|now| now.real == link.real));
    kept.orphaned.extend(gone.map(|link| link.real.clone()));
    for link in after {
        let there = before.iter().any(|then| then.id == link.id);
        let owners =
            before.iter().any(|then| then.real == link.real) || kept.orphaned.contains(&link.real);
        if !there && !owners && kept.made.len() < MOST_MADE {
            kept.made.insert(link.id);
        }
    }
}
