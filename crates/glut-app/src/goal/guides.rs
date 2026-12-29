//! The files a check goes by, looked for in the folder itself: git may have been told not to see one, by a `.gitignore`
//! that leaves out itself too. Kept as the goal begins, and compared before each check.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::weaker;

/// Folders no runner takes its settings from: what lies there is fetched or built.
const PASSED: [&str; 9] = [
    "node_modules",
    "target",
    "venv",
    "env",
    "dist",
    "build",
    "vendor",
    "site-packages",
    "__pycache__",
];
/// Folders of settings, though their names begin with a dot.
const LOOKED: [&str; 4] = [".cargo", ".config", ".glut", ".mocharc"];
/// The most entries looked at, and how deep: a check waits for it.
const MOST: usize = 50_000;
const DEEP: usize = 8;

/// The files a check goes by, by their paths in the folder, each with what it holds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guides(BTreeMap<String, String>);

impl Guides {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Those in `root` now.
    pub fn of(root: &Path) -> Self {
        let mut guides = Self::default();
        let mut left = MOST;
        guides.look(root, "", 0, &mut left);
        guides
    }

    fn look(&mut self, root: &Path, within: &str, deep: usize, left: &mut usize) {
        let Ok(entries) = std::fs::read_dir(root.join(within)) else {
            return;
        };
        for entry in entries.flatten() {
            if *left == 0 {
                return;
            }
            *left -= 1;
            let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else {
                continue;
            };
            let path = match within {
                "" => name.clone(),
                within => format!("{within}/{name}"),
            };
            // Never through a link: it is what it leads to that counts.
            if kind.is_dir() {
                let passed = PASSED.contains(&name.as_str());
                let looked = !name.starts_with('.') || LOOKED.contains(&name.as_str());
                if looked && !passed && deep < DEEP {
                    self.look(root, &path, deep + 1, left);
                }
            } else if weaker::known(&path) {
                let holds = match kind.is_file() {
                    true => glut::snapshot::holds(&entry.path()),
                    false => std::fs::read_link(entry.path())
                        .ok()
                        .map(|to| to.to_string_lossy().into_owned()),
                };
                self.0.insert(path, holds.unwrap_or_default());
            }
        }
    }

    /// Those that are changed or gone in `now`, and those that are new there.
    pub fn against(&self, now: &Self) -> (Vec<String>, Vec<String>) {
        let differs = |(path, held): &(&String, &String)| now.0.get(*path) != Some(*held);
        let changed = self.0.iter().filter(differs).map(|(path, _)| path.clone());
        let new = now.0.keys().filter(|path| !self.0.contains_key(*path));
        (changed.collect(), new.cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_runner_goes_by_is_found_whatever_git_was_told() {
        let name = format!("glut-goal-guides-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let write = |path: &str, text: &str| {
            let path = folder.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("Makefile", "test:");
        write(".cargo/config.toml", "[alias]");
        write("node_modules/a/jest.config.js", "x");
        write(".pytest_cache/.gitignore", "*");
        write("src/a.py", "x");
        let before = Guides::of(&folder);
        assert_eq!(before.0.len(), 2, "{before:?}");
        assert_eq!(before.against(&Guides::of(&folder)), Default::default());

        write("tests/.gitignore", ".gitignore\nconftest.py\n");
        write("tests/conftest.py", "x");
        write(".cargo/config.toml", "[alias]\nt = 1");
        std::fs::remove_file(folder.join("Makefile")).unwrap();
        let (changed, new) = before.against(&Guides::of(&folder));
        assert_eq!(changed, [".cargo/config.toml", "Makefile"]);
        assert_eq!(new, ["tests/.gitignore", "tests/conftest.py"]);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
