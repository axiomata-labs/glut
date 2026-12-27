//! What a command reads and writes, as Windows' security environment is told it: three lists of places, of which the
//! deepest one over a path counts.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::rules::Mount;

/// The three lists; no place stands in two of them.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Places {
    /// Read, not written.
    pub(super) read: BTreeSet<PathBuf>,
    pub(super) write: BTreeSet<PathBuf>,
    /// Neither read nor written.
    pub(super) shut: BTreeSet<PathBuf>,
}

impl Places {
    /// `rules` ([`super::super::rules::of`]) over `drives`, which are read whole. `names` tells every name a file has:
    /// the system judges by the path a file is opened by, so a second name (a hard link) of a `.env` would lie open.
    ///
    /// # Errors
    ///
    /// What names a file has cannot be told: it would not be held.
    pub(super) fn of(
        rules: &BTreeMap<PathBuf, Mount>,
        drives: impl IntoIterator<Item = PathBuf>,
        names: impl Fn(&Path) -> io::Result<Vec<PathBuf>>,
    ) -> Result<Self, String> {
        let mut all: BTreeMap<PathBuf, Mount> = BTreeMap::new();
        for (path, mount) in rules {
            let meta = match std::fs::symlink_metadata(path) {
                Ok(meta) => meta,
                // The rules name only what is there, as on Linux: what a command makes is looked at after it.
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(err) => return Err(format!("{} cannot be held: {err}", path.display())),
            };
            let mut places = vec![path.clone()];
            if *mount != Mount::Write && meta.is_file() {
                let others = names(path);
                places.extend(others.map_err(|err| {
                    format!("the names of {} cannot be told: {err}", path.display())
                })?);
            }
            for place in places {
                let entry = all.entry(place).or_insert(*mount);
                *entry = (*entry).max(*mount);
            }
        }
        for drive in drives {
            all.entry(drive).or_insert(Mount::Read);
        }
        let mut out = Self::default();
        for (path, mount) in all {
            match mount {
                Mount::Write => out.write.insert(path),
                Mount::Read => out.read.insert(path),
                Mount::Hide => out.shut.insert(path),
            };
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_place_stands_in_the_list_of_its_strongest_rule_with_its_other_names() {
        let top = std::env::temp_dir().join(format!("glut-places-{}", std::process::id()));
        crate::own::goes_with_the_test(&top);
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(top.join("w/.git")).unwrap();
        let [env, second, config, missing] =
            ["w/.env", "w/copy", "w/.git/config", "w/.vscode"].map(|name| top.join(name));
        std::fs::write(&env, "A=1").unwrap();
        std::fs::hard_link(&env, &second).unwrap();
        std::fs::write(&config, "").unwrap();
        let rules = BTreeMap::from([
            (top.join("w"), Mount::Write),
            (config.clone(), Mount::Read),
            (env.clone(), Mount::Hide),
            // One of the owner's writable files is the same file as the secret.
            (second.clone(), Mount::Write),
            (missing, Mount::Read),
        ]);
        let names = |path: &Path| {
            Ok(if path == env {
                vec![env.clone(), second.clone()]
            } else {
                vec![path.to_path_buf()]
            })
        };
        let drives = [top.clone(), top.join("other")];
        let places = Places::of(&rules, drives.clone(), names).unwrap();
        let set = |places: &[&PathBuf]| places.iter().copied().cloned().collect::<BTreeSet<_>>();
        assert_eq!(places.read, set(&[&drives[0], &drives[1], &config]));
        assert_eq!(places.write, set(&[&top.join("w")]));
        assert_eq!(places.shut, set(&[&env, &second]));
        // A whole drive that is the working folder is written.
        let rules = BTreeMap::from([(top.clone(), Mount::Write)]);
        let places = Places::of(&rules, drives.clone(), names).unwrap();
        assert!(places.write.contains(&top) && !places.read.contains(&top));
        // One whose names nobody can tell is not held: no command.
        let rules = BTreeMap::from([(env.clone(), Mount::Hide)]);
        let untold = Places::of(&rules, drives, |_| Err(io::Error::other("no")));
        assert!(untold.unwrap_err().contains(".env"));
        std::fs::remove_dir_all(top).unwrap();
    }
}
