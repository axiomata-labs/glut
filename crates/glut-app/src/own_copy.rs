//! A copy of the repository that one agent works in, the same for a lead's helper (#142) and for a subagent that
//! changes files beside the turn (#135): how it is made and what it hides, and what taking its work over would bring.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use crate::helpers::Preview;
use crate::worktree::{self, Repo, Tree};
use glut::paths::Real as _;

/// An agent's own copy of the repository.
#[derive(Debug, Clone)]
pub struct Copy {
    pub tree: Tree,
    /// The tree id its work is measured from.
    pub start: String,
    /// The lead's repository's `HEAD` when the copy was made: a take is laid only on the base it was made from.
    pub head: String,
}

/// A copy just made.
pub struct Made {
    pub copy: Copy,
    /// What the commands in it may not read: the lead's repository.
    pub hidden: Vec<PathBuf>,
    /// What it leaves out of the lead's folder, for the lead to know.
    pub left_out: Vec<String>,
}

impl Copy {
    /// Where an agent stands in the copy whose lead works in `lead`: the same folder of the repository.
    ///
    /// # Errors
    ///
    /// The copy has no such folder, or a link in its place.
    pub fn stands_in(&self, lead: &Path) -> Result<PathBuf, String> {
        let place = &self.tree.place;
        // Git names the repository by its real path.
        let lead = lead.real().unwrap_or_else(|_| lead.to_path_buf());
        let within = lead.strip_prefix(&self.tree.repo.top);
        let cwd = place.join(within.unwrap_or(Path::new("")));
        let cwd = cwd.real().map_err(
            |_| "git keeps nothing of this folder, so a copy of the repository has none of it",
        )?;
        // Git may keep a link there where the session has a folder by now.
        if !cwd.starts_with(place) {
            return Err(
                "this folder is a link in the repository, which a copy does not follow".into(),
            );
        }
        Ok(cwd)
    }

    /// A copy of the repository `cwd` lies in, below `home` on a branch named like `branch`, mirrored from the lead's
    /// folder as an arena's model's is. Blocks: git runs.
    ///
    /// # Errors
    ///
    /// Why it could not be made: nothing of it is left.
    pub fn make(home: &Path, cwd: &Path, branch: &str) -> Result<Made, String> {
        let repo = worktree::repo_of(cwd)?.ok_or("this folder is no git repository")?;
        Self::filled(home, &repo, branch, |tree| {
            let mirrored = worktree::mirror(tree)?;
            Ok((mirrored.start, mirrored.left_out))
        })
    }

    /// A fresh copy that holds the tree `now` of the copy `of` and nothing else: no file git ignores, for nobody was
    /// ever at work in it. Blocks: git runs.
    ///
    /// # Errors
    ///
    /// Why it could not be made: nothing of it is left.
    pub fn afresh(home: &Path, of: &Tree, now: &str, branch: &str) -> Result<Made, String> {
        Self::filled(home, &of.repo, branch, |tree| {
            Ok((worktree::lay(of, now, tree)?, Vec::new()))
        })
    }

    /// A clone of `repo`, and in it what `fills` puts there: the tree it begins with, and what was left out.
    fn filled(
        home: &Path,
        repo: &Repo,
        branch: &str,
        fills: impl FnOnce(&Tree) -> Result<(String, Vec<String>), String>,
    ) -> Result<Made, String> {
        let tree = {
            // Two made at once would find the same place free.
            static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
            let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
            // One left behind — by a Glut that ended all at once — keeps its place: this one gets another.
            let branch = worktree::free(home, repo, branch);
            worktree::clone_for_arena(home, repo, &branch)?
        };
        let filled = fills(&tree).and_then(|filled| Ok((filled, worktree::head(&tree.repo)?)));
        let ((start, left_out), head) = filled.inspect_err(|_| {
            let _ = worktree::remove(&tree, true);
        })?;
        // The copy lies outside the lead's repository: that repository's `.env` and keys are no secrets of the copy's
        // folder, so the commands in it read none of it (as an arena's model's).
        let common = &tree.repo.common;
        let mut hidden = vec![tree.repo.top.clone(), common.clone()];
        hidden.extend(
            common
                .parent()
                .filter(|_| common.ends_with(".git"))
                .map(Path::to_path_buf),
        );
        Ok(Made {
            copy: Copy { start, head, tree },
            hidden,
            left_out,
        })
    }
}

/// What taking an agent's work would bring, to be read beside the surface.
pub struct Look {
    pub(crate) name: String,
    /// `None`: it works in the lead's folder, and there is nothing to bring.
    pub(crate) copy: Option<Copy>,
    /// The lead's folder.
    pub(crate) cwd: PathBuf,
    /// The tree of the copy that is taken; `None`: its files as they are now.
    pub(crate) now: Option<String>,
}

impl Look {
    /// The copy's tree and the files changed since the last take, as paths in the lead's folder — a file outside
    /// that folder (a lead in a subfolder of the repository), or one whose name the screen shows other than git writes
    /// it, is none it may take. Blocks: git runs.
    ///
    /// # Errors
    ///
    /// Why nothing may be taken.
    pub fn run(self) -> Result<Preview, String> {
        let Some(copy) = self.copy else {
            return Ok(Preview::default());
        };
        let now = match self.now {
            Some(now) => now,
            None => worktree::snapshot(&copy.tree)?,
        };
        if now == copy.start {
            return Ok(Preview {
                now: Some(now),
                start: Some(copy.start),
                ..Preview::default()
            });
        }
        let taking = worktree::taking(&copy.tree, &copy.start, Some(&now))?;
        if taking.unclean {
            return Err(format!(
                "{} wrote a file whose name holds characters no rule could judge as written: nothing is taken",
                self.name
            ));
        }
        let real = |path: &PathBuf| path.real().unwrap_or_else(|_| path.clone());
        let (cwd, top) = (real(&self.cwd), real(&copy.tree.repo.top));
        let inside = |path: &String| -> Result<String, String> {
            top.join(path)
                .strip_prefix(&cwd)
                .map(glut::paths::text)
                .map_err(|_| {
                    format!("{path} lies outside your folder: take it from the repository's top")
                })
        };
        let all = |paths: &[String]| paths.iter().map(inside).collect::<Result<Vec<_>, _>>();
        Ok(Preview {
            files: all(&taking.files)?,
            executable: all(&taking.executable)?,
            now: Some(now),
            start: Some(copy.start),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worktree::testing::repo;

    #[test]
    fn a_copy_begins_as_the_folder_stands_and_hides_the_repository() {
        let (home, repo) = repo("own-copy");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(repo.join("a.txt"), "two, not committed\n").unwrap();
        std::fs::write(repo.join("new.txt"), "new\n").unwrap();
        let made = Copy::make(&home, &repo, "glut/subagent-1").unwrap();
        let place = &made.copy.tree.place;
        for file in ["a.txt", "new.txt"] {
            let (own, theirs) = (place.join(file), repo.join(file));
            assert_eq!(std::fs::read(own).unwrap(), std::fs::read(theirs).unwrap());
        }
        let top = repo.real().unwrap();
        assert!(made.hidden.contains(&top) && made.hidden.contains(&top.join(".git")));
        let look = |copy: &Copy| {
            let look = Look {
                name: "subagent-1".into(),
                copy: Some(copy.clone()),
                cwd: repo.clone(),
                now: None,
            };
            look.run().unwrap().files
        };
        assert!(look(&made.copy).is_empty(), "nothing is its own yet");
        std::fs::write(place.join("a.txt"), "three\n").unwrap();
        assert_eq!(look(&made.copy), ["a.txt"]);
        // One made afresh of it holds the same files, and nothing git ignores.
        std::fs::write(place.join(".gitignore"), "built\n").unwrap();
        std::fs::write(place.join("built"), "built").unwrap();
        let now = worktree::snapshot(&made.copy.tree).unwrap();
        let fresh = Copy::afresh(&home, &made.copy.tree, &now, "glut/checks").unwrap();
        let there = &fresh.copy.tree.place;
        assert_eq!(fresh.copy.start, now);
        for file in ["a.txt", "new.txt", ".gitignore"] {
            let (one, other) = (place.join(file), there.join(file));
            assert_eq!(std::fs::read(one).unwrap(), std::fs::read(other).unwrap());
        }
        assert!(!there.join("built").exists() && fresh.hidden == made.hidden);
        let _ = std::fs::remove_dir_all(home.parent().unwrap());
    }

    #[test]
    fn a_folder_without_a_repository_has_no_copy_and_nothing_is_left_of_the_try() {
        let root = std::env::temp_dir().join(format!("glut-own-copy-none-{}", std::process::id()));
        glut::own::goes_with_the_test(&root);
        let _ = std::fs::remove_dir_all(&root);
        let (home, folder) = (root.join("home"), root.join("folder"));
        for dir in [&home, &folder] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let refused = Copy::make(&home, &folder, "glut/subagent-1").err();
        assert_eq!(refused.as_deref(), Some("this folder is no git repository"));
        assert!(!home.join(".glut").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
