//! A repository's folders, as git's own files name them.
//!
//! Git is not asked: it reads the `config` first, which whoever made the folder wrote. A folder that came with somebody
//! else's files may also say in `.git` itself that its repository lies on another machine: such a one is none
//! ([`crate::paths::named_in`]).

use std::io::Read as _;
use std::path::{Path, PathBuf};

use crate::paths::{self, Real as _};

/// A file that names a folder is not longer.
const MOST_BYTES: u64 = 64 * 1024;

/// The git folder `dot_git` is or, as a worktree's or a submodule's file, names; `None` where it is neither.
pub fn git_folder(dot_git: &Path) -> Option<PathBuf> {
    if dot_git.look()?.is_dir() {
        return Some(dot_git.to_path_buf());
    }
    let text = small(dot_git)?;
    paths::named_in(dot_git.parent()?, text.strip_prefix("gitdir: ")?)
}

/// The folder a repository's worktrees share, for the git folder `own` of one of them: that one itself where it names
/// no other. `None` where the one it names is not to be looked at.
pub fn common_folder(own: &Path) -> Option<PathBuf> {
    match small(&own.join("commondir")) {
        Some(named) => paths::named_in(own, &named),
        None => Some(own.to_path_buf()),
    }
}

/// The git folders of the repository `root` lies in, resolved: its own and the common one, once where they are one.
/// None outside a repository.
pub(crate) fn folders(root: &Path) -> Vec<PathBuf> {
    let own = root.ancestors().find_map(|top| {
        let dot_git = top.join(".git");
        match dot_git.symlink_metadata() {
            Ok(_) => Some(git_folder(&dot_git)),
            Err(_) => crate::sandbox::scan::is_git_folder(top).then(|| Some(top.to_path_buf())),
        }
    });
    let Some(own) = own
        .flatten()
        .filter(|own| own.join("HEAD").look().is_some_and(|head| head.is_file()))
    else {
        return Vec::new();
    };
    let real = |path: PathBuf| path.real().unwrap_or(path);
    let common = common_folder(&own).map(real);
    let own = real(own);
    let common = common.filter(|common| *common != own);
    std::iter::once(own).chain(common).collect()
}

/// The text of a small plain file without the end of its line. A pipe or a device in its place is neither waited for
/// nor read, and no link is followed to another machine.
pub fn small(path: &Path) -> Option<String> {
    let file = crate::own::open_to_look(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MOST_BYTES {
        return None;
    }
    let mut text = String::new();
    file.take(MOST_BYTES).read_to_string(&mut text).ok()?;
    text.truncate(text.trim_end_matches(['\r', '\n']).len());
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(folder: &Path, args: &[&str]) {
        let mut git = std::process::Command::new("git");
        git.arg("-C").arg(folder).args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "-c",
            "protocol.file.allow=always",
        ]);
        let done = git.args(args).output().unwrap();
        assert!(done.status.success(), "{args:?}: {done:?}");
    }

    /// The git folders git names itself.
    fn told(folder: &Path) -> Vec<PathBuf> {
        let mut told: Vec<PathBuf> = Vec::new();
        for flag in ["--absolute-git-dir", "--git-common-dir"] {
            let mut git = std::process::Command::new("git");
            let git = git.arg("-C").arg(folder).args(["rev-parse", flag]);
            let said = String::from_utf8(git.output().unwrap().stdout).unwrap();
            let path = folder.join(said.trim()).real().unwrap();
            if !told.contains(&path) {
                told.push(path);
            }
        }
        told
    }

    #[cfg(windows)]
    #[test]
    fn a_repository_on_another_machine_is_none() {
        use std::os::windows::fs::{symlink_dir, symlink_file};

        let base = std::env::temp_dir().join(format!("glut-repository-far-{}", std::process::id()));
        crate::own::goes_with_the_test(&base);
        for (name, head) in [("linked", false), ("named", false), ("head", true)] {
            let repo = base.join(name);
            std::fs::create_dir_all(&repo).unwrap();
            match name {
                "linked" => symlink_dir(r"\\server.invalid\share", repo.join(".git")).unwrap(),
                "named" => std::fs::write(repo.join(".git"), "gitdir: //server.invalid/a").unwrap(),
                _ => {
                    std::fs::create_dir(repo.join(".git")).unwrap();
                    symlink_file(r"\\server.invalid\share\HEAD", repo.join(".git/HEAD")).unwrap();
                }
            }
            assert_eq!(git_folder(&repo.join(".git")).is_some(), head, "{name}");
            assert!(folders(&repo).is_empty(), "{name}");
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn the_folders_are_those_git_names() {
        let base = std::env::temp_dir().join(format!("glut-repository-{}", std::process::id()));
        crate::own::goes_with_the_test(&base);
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("repo/deep/er")).unwrap();
        let base = base.real().unwrap();
        let repo = base.join("repo");
        assert!(folders(&repo).is_empty());
        git(&repo, &["init", "-q"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "one"]);
        git(&repo, &["worktree", "add", "-q", "../tree"]);
        git(&base, &["init", "-q", "--bare", "bare"]);
        git(&repo, &["submodule", "--quiet", "add", "../tree", "sub"]);
        for (folder, count) in [
            (repo.clone(), 1),
            (repo.join("deep/er"), 1),
            (repo.join("sub"), 1),
            (base.join("tree"), 2),
            (base.join("bare"), 1),
            (base.join("bare/refs"), 1),
        ] {
            let found = folders(&folder);
            assert_eq!(found, told(&folder), "{}", folder.display());
            assert_eq!(found.len(), count, "{}", folder.display());
        }
        // One that names no repository hides the one above it from git, too.
        std::fs::create_dir(repo.join("odd")).unwrap();
        for text in ["gitdir: nowhere\n", "gitdir:../.git\n", "x"] {
            std::fs::write(repo.join("odd/.git"), text).unwrap();
            assert!(folders(&repo.join("odd")).is_empty(), "{text}");
        }
        std::fs::remove_dir_all(base).unwrap();
    }
}
