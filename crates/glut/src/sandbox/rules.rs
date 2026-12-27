//! What each place is to a command under a [`Policy`], path by path: the rules of the systems whose sandbox takes a list
//! of places (bubblewrap's mounts, the lists of Windows' security environment). The deepest place named over a path
//! counts. macOS has a profile of patterns instead ([`Policy::profile`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::Policy;
use super::scan::Found;
use crate::paths::Real as _;

/// What one path becomes in the sandbox; a path named twice takes the strongest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Mount {
    /// Writable, as on the host.
    Write,
    /// Read-only.
    Read,
    /// No command reads it.
    Hide,
}

/// Where the rule for `path` holds: there; or, to be hidden, where it leads if it is a link, since bubblewrap mounts over
/// none (it would start no command at all) and Windows judges the real path. The links among the held names come with
/// their targets ([`Policy::linked_names`]), and to write through one would open what it names.
fn place(path: &Path, mount: Mount) -> Option<PathBuf> {
    // All that is written was named by its real path: one that leads elsewhere now has a link on its way, which a
    // command of this session may have put there.
    if mount == Mount::Write && !super::links::on_the_way(path).is_empty() {
        return None;
    }
    if !path.is_symlink() {
        return Some(path.to_path_buf());
    }
    (mount == Mount::Hide).then(|| path.real().ok()).flatten()
}

/// Every path the policy and the search name, and `shut`, hidden beside them; ordered so a folder comes before what lies
/// in it: bubblewrap mounts in order, and a later mount over a folder would cover what was mounted inside it.
pub(super) fn of<'a>(
    policy: &Policy,
    found: &Found,
    shut: impl IntoIterator<Item = &'a Path>,
) -> BTreeMap<PathBuf, Mount> {
    let mut mounts: BTreeMap<PathBuf, Mount> = BTreeMap::new();
    let mut name = |path: &Path, mount: Mount| {
        let Some(place) = place(path, mount) else {
            return;
        };
        let entry = mounts.entry(place).or_insert(mount);
        *entry = (*entry).max(mount);
    };
    // Where the command only reads, the folders a build fills are bound over the folder holding them.
    let own = if policy.reads {
        Mount::Read
    } else {
        Mount::Write
    };
    let folders = policy.roots().chain(&policy.git_dirs);
    for path in folders.chain(&found.git_dirs) {
        name(path, own);
    }
    for path in policy.writable.iter().chain(&policy.writable_files) {
        name(path, Mount::Write);
    }
    if policy.reads {
        for path in policy.built(found) {
            name(path, Mount::Write);
        }
    }
    for path in &policy.write_denied {
        name(path, Mount::Read);
    }
    for (path, guard) in &found.guarded {
        // A git folder and the folders holding others stay writable: only bound, so they cannot be moved — unless
        // the owner keeps every git folder read-only.
        let write = guard.writable && !policy.git_read_only && !policy.reads;
        // A `HEAD` is written by renaming another file over it, which none mounted by itself takes.
        if write && path.look().is_some_and(|meta| meta.is_file()) {
            continue;
        }
        name(path, if write { Mount::Write } else { Mount::Read });
    }
    // Only what is there: what a command makes where such a name leads is moved away after it.
    for path in policy
        .linked_names(found)
        .filter(|path| path.look().is_some())
    {
        name(path, Mount::Read);
    }
    if policy.git_read_only {
        for path in policy.git_dirs.iter().chain(&found.git_dirs) {
            name(path, Mount::Read);
        }
    }
    for path in &policy.notes {
        name(path, Mount::Write);
    }
    let secrets = policy.read_denied.iter().chain(&found.env_files);
    for path in secrets.chain(policy.linked_secrets(found)) {
        name(path, Mount::Hide);
    }
    for path in shut {
        name(path, Mount::Hide);
    }
    // A working folder inside a hidden one (a Studio worktree in `~/.axiomata/worktrees`) is read and written again:
    // its own mount comes after the cover, the folder sorting after the one holding it.
    for root in policy.roots() {
        if policy
            .read_denied
            .iter()
            .any(|hidden| hidden != root && root.starts_with(hidden))
        {
            mounts.insert(root.clone(), own);
        }
    }
    cover_once(policy, &mut mounts);
    mounts
}

/// Leaves out what lies in a covered folder anyway: nothing can be mounted there any more, and bubblewrap would start
/// no command at all. (A repository and its `.git`, both hidden from a copy.) A working folder in one stays, and with
/// it what the command writes there.
fn cover_once(policy: &Policy, mounts: &mut BTreeMap<PathBuf, Mount>) {
    let covered = |path: &PathBuf| {
        let over = path
            .ancestors()
            .skip(1)
            .find(|above| mounts.contains_key(*above));
        over.is_some_and(|over| {
            let opened = policy.roots().any(|root| root.starts_with(over));
            let stays =
                opened && mounts[path] == Mount::Write || policy.roots().any(|root| root == path);
            mounts[over] == Mount::Hide && !stays
        })
    };
    let covered: Vec<PathBuf> = mounts
        .keys()
        .filter(|path| covered(path))
        .cloned()
        .collect();
    for path in covered {
        mounts.remove(&path);
    }
}
