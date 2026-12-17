//! The branch a screen shows — the TUI's footer (T39), the window's pill: read from the repository's `HEAD` file, never by
//! running git — the folder's repository may be anyone's, and the footer is drawn many times a second.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How often the branch is looked at again: a checkout in another terminal shows within this.
const RECHECK: Duration = Duration::from_secs(2);
/// The most of a `HEAD` or `.git` file read: a ref's line is short, anything longer is no repository's.
const MOST_BYTES: u64 = 1024;
/// The length a detached `HEAD`'s commit id is shown at.
const SHORT_ID: usize = 7;

/// The branch of the folder's repository, looked at again at most every [`RECHECK`].
#[derive(Debug, Default)]
pub struct Branch {
    checked: Option<Instant>,
    name: Option<String>,
    tree: Option<std::path::PathBuf>,
}

impl Branch {
    /// The branch's name, or a detached `HEAD`'s short id; `None` outside a repository.
    pub fn name(&mut self, cwd: &Path) -> Option<&str> {
        if self.checked.is_none_or(|at| at.elapsed() >= RECHECK) {
            self.checked = Some(Instant::now());
            self.tree = tree_of(cwd);
            // One walk up: the tree's `.git` is the one `HEAD` is read through.
            self.name = self
                .tree
                .as_deref()
                .and_then(|tree| head_in(&tree.join(".git")));
        }
        self.name.as_deref()
    }

    /// The working tree's top the branch was last read for (#142): the folder holding the nearest `.git`, a folder or
    /// a worktree's file — two agents with the same one change the same files.
    pub fn tree(&self) -> Option<&Path> {
        self.tree.as_deref()
    }
}

/// The top of the working tree holding `cwd`: the nearest folder up from it with a `.git`, its links resolved — two
/// windows that name it differently (`/tmp`, `/private/tmp`) name one tree.
fn tree_of(cwd: &Path) -> Option<std::path::PathBuf> {
    let top = cwd.ancestors().find(|dir| dir.join(".git").exists())?;
    Some(std::fs::canonicalize(top).unwrap_or_else(|_| top.to_path_buf()))
}

/// Where a folder stands in its repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Standing {
    /// The repository's main folder: the one its worktrees were made from.
    pub main: PathBuf,
    /// The branch, where the folder lies in a worktree of `main` rather than in `main` itself.
    pub worktree: Option<String>,
}

/// The repository holding `cwd`, by its files alone; `None` outside one.
pub(crate) fn standing(cwd: &Path) -> Option<Standing> {
    let tree = tree_of(cwd)?;
    Some(match main_of(&tree) {
        Some(main) => Standing {
            main,
            worktree: Some(head_in(&tree.join(".git")).unwrap_or_default()),
        },
        None => Standing {
            main: tree,
            worktree: None,
        },
    })
}

/// The main folder `tree` is a worktree of; `None` where it is none. The worktree's `.git` file is anyone's to write:
/// it counts only where the repository's own record of the worktree points back at it, as git itself writes both.
fn main_of(tree: &Path) -> Option<PathBuf> {
    let link = tree.join(".git");
    let dir = git_dir(&link).filter(|dir| *dir != link)?;
    let dir = std::fs::canonicalize(dir).ok()?;
    let named = |file: &str| {
        let text = read_small(&dir.join(file))?;
        // Relative ones are from the folder that holds the file.
        std::fs::canonicalize(dir.join(text.trim())).ok()
    };
    let common = named("commondir")?;
    let recorded = named("gitdir")? == std::fs::canonicalize(&link).ok()?;
    // A bare repository has no main folder: its worktrees stand for themselves.
    let plain = common.file_name().is_some_and(|name| name == ".git");
    let inside = dir.parent() == Some(common.join("worktrees").as_path());
    (recorded && plain && inside)
        .then(|| common.parent().map(Path::to_path_buf))
        .flatten()
}

/// What `HEAD` names for the repository holding `cwd`, through its working tree's `.git`.
#[cfg(test)]
fn head_of(cwd: &Path) -> Option<String> {
    head_in(&tree_of(cwd)?.join(".git"))
}

/// What `HEAD` names for the repository whose `.git` is `git`: a folder or — in a worktree or a submodule — a file
/// pointing to one.
fn head_in(git: &Path) -> Option<String> {
    named(&read_small(&git_dir(git)?.join("HEAD"))?)
}

/// The git folder `git` is, or — a worktree's or a submodule's file — points to.
fn git_dir(git: &Path) -> Option<PathBuf> {
    if git.is_dir() {
        return Some(git.to_path_buf());
    }
    let text = read_small(git)?;
    let target = text.trim().strip_prefix("gitdir:")?.trim();
    Some(git.parent()?.join(target))
}

/// A `HEAD` file's text as the footer shows it: `ref: refs/heads/main` is `main`, a commit id its first characters.
fn named(head: &str) -> Option<String> {
    let head = head.trim();
    if let Some(reference) = head.strip_prefix("ref:") {
        let reference = reference.trim();
        let name = reference.strip_prefix("refs/heads/").unwrap_or(reference);
        return (!name.is_empty()).then(|| name.to_owned());
    }
    (head.len() >= SHORT_ID && head.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| head[..SHORT_ID].to_owned())
}

/// A small regular file's text, or `None` when it cannot be read, is not text, is too long to be what it should, or
/// is no regular file: the folder is anyone's, and a FIFO, a device or a link there must not hold up the screen —
/// opened without following a link and without waiting, then checked for what it is.
fn read_small(path: &Path) -> Option<String> {
    use std::os::unix::fs::OpenOptionsExt as _;
    let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits() as i32)
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    file.take(MOST_BYTES + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= MOST_BYTES).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worktree_stands_in_its_repository_only_where_that_one_knows_it() {
        let top = std::env::temp_dir().join(format!("glut-standing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(&top).unwrap();
        let top = std::fs::canonicalize(&top).unwrap();
        let (main, tree, forged) = (top.join("main"), top.join("tree"), top.join("forged"));
        let record = main.join(".git/worktrees/tree");
        for folder in [&record, &main.join("src"), &tree.join("src"), &forged] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let write = |path: PathBuf, text: &str| std::fs::write(path, text).unwrap();
        let link = format!("gitdir: {}\n", record.display());
        write(tree.join(".git"), &link);
        write(record.join("commondir"), "../..\n");
        write(
            record.join("gitdir"),
            &format!("{}\n", tree.join(".git").display()),
        );
        write(record.join("HEAD"), "ref: refs/heads/feature\n");
        let of_main = |worktree: Option<&str>| {
            Some(Standing {
                main: main.clone(),
                worktree: worktree.map(str::to_owned),
            })
        };
        assert_eq!(standing(&main.join("src")), of_main(None));
        assert_eq!(standing(&tree.join("src")), of_main(Some("feature")));
        // Another folder claiming the same record is a repository of its own.
        write(forged.join(".git"), &link);
        assert_eq!(standing(&forged).map(|found| found.main), Some(forged));
        assert_eq!(standing(&top), None);
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn the_working_tree_is_the_nearest_folder_with_a_git() {
        let top = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("glut-tree-{}", std::process::id()));
        let inner = top.join("a/b");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::create_dir_all(top.join(".git")).unwrap();
        assert_eq!(tree_of(&inner).as_deref(), Some(top.as_path()));
        std::fs::write(top.join("a/.git"), "gitdir: elsewhere").unwrap();
        assert_eq!(
            tree_of(&inner).as_deref(),
            Some(top.join("a").as_path()),
            "a worktree is its own"
        );
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn a_head_names_its_branch_or_a_detached_commit_and_nothing_else() {
        assert_eq!(named("ref: refs/heads/main\n").as_deref(), Some("main"));
        assert_eq!(
            named("ref: refs/heads/feat/t39").as_deref(),
            Some("feat/t39")
        );
        assert_eq!(
            named("d3446f1c0ffee0000000000000000000000000000").as_deref(),
            Some("d3446f1")
        );
        assert_eq!(named("not a head"), None);
        assert_eq!(named("ref: "), None);
    }

    #[test]
    fn the_branch_is_found_up_the_folders_and_through_a_worktrees_git_file() {
        let root = std::env::temp_dir().join(format!("glut-tui-branch-{}", std::process::id()));
        let repo = root.join("repo");
        let inner = repo.join("src/deep");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        assert_eq!(head_of(&inner).as_deref(), Some("main"));
        // A worktree: its `.git` is a file naming the folder that holds its own HEAD.
        let tree = root.join("tree");
        let held = repo.join(".git/worktrees/tree");
        std::fs::create_dir_all(&tree).unwrap();
        std::fs::create_dir_all(&held).unwrap();
        std::fs::write(held.join("HEAD"), "ref: refs/heads/t39\n").unwrap();
        std::fs::write(tree.join(".git"), "gitdir: ../repo/.git/worktrees/tree\n").unwrap();
        assert_eq!(head_of(&tree).as_deref(), Some("t39"));
        std::fs::write(held.join("HEAD"), "x".repeat(2000)).unwrap();
        assert_eq!(head_of(&tree), None, "too long to be a HEAD");
        std::fs::remove_file(held.join("HEAD")).unwrap();
        std::os::unix::fs::symlink(repo.join(".git/HEAD"), held.join("HEAD")).unwrap();
        assert_eq!(head_of(&tree), None, "a link is not followed");
        let _ = std::fs::remove_dir_all(&root);
    }
}
