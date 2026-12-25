//! Links among the names the sandbox holds: a `.env` that leads to keys kept elsewhere, a `.claude` shared between
//! repositories. The rules go by a file's name and place, and the systems judge where a link leads — so what it leads
//! to is held as the name itself ([`super::Policy::linked_secrets`], [`super::Policy::linked_names`]), and every link
//! on the way with it: Seatbelt keeps them where they are; on Linux, where nothing can be mounted over a link, a
//! changed one is put back once the command ended ([`put_back`]).

use std::collections::{BTreeMap, VecDeque};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// How many links one way may have; the systems give up sooner.
const MOST_HOPS: usize = 40;

/// A link of a held name, as one search saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The held name.
    pub name: PathBuf,
    /// Every link on the way, a folder's in the middle of a path too: changing one leads the name elsewhere.
    pub hops: Vec<Hop>,
    /// Where it leads in the end, whether anything lies there or not.
    pub real: PathBuf,
    /// Something lies there.
    pub there: bool,
    /// It is a secret `.env`; otherwise a protected name.
    pub secret: bool,
}

/// One link on the way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hop {
    /// Where it lies, by its real folder.
    pub path: PathBuf,
    /// What it names, as it stands in it.
    pub target: PathBuf,
}

impl Link {
    /// Follows `name` (absolute, its folder real) part by part. `None` for what is no link, and for one that goes round
    /// in circles.
    pub(super) fn at(name: &Path, secret: bool) -> Option<Self> {
        let mut hops = Vec::new();
        let mut real = PathBuf::from("/");
        let mut there = true;
        let mut ahead: VecDeque<OsString> = parts(name);
        while let Some(part) = ahead.pop_front() {
            if part == ".." {
                real.pop();
                continue;
            }
            let next = real.join(&part);
            let Ok(target) = std::fs::read_link(&next) else {
                there = there && std::fs::symlink_metadata(&next).is_ok();
                real = next;
                continue;
            };
            if hops.len() == MOST_HOPS {
                return None;
            }
            if target.is_absolute() {
                real = PathBuf::from("/");
            }
            for part in parts(&target).into_iter().rev() {
                ahead.push_front(part);
            }
            hops.push(Hop { path: next, target });
        }
        (!hops.is_empty()).then(|| Link {
            name: name.to_path_buf(),
            hops,
            real,
            there,
            secret,
        })
    }
}

/// The parts of `path` as they are gone through: its names and each `..`.
fn parts(path: &Path) -> VecDeque<OsString> {
    path.components()
        .filter(|part| matches!(part, Component::Normal(_) | Component::ParentDir))
        .map(|part| part.as_os_str().to_owned())
        .collect()
}

/// What of `after` the command between the two searches made that no command may leave: a `.env` link to a file whose
/// own name says nothing (it would close `src/main.rs` to every later command), and what a protected name led to where
/// nothing lay before. A name that was there already is the owner's: on macOS no command changes it, on Linux it was
/// put back.
pub(super) fn made(before: &super::scan::Found, after: &super::scan::Found) -> Vec<PathBuf> {
    let known: BTreeMap<&Path, &Link> = before
        .links
        .iter()
        .map(|link| (link.name.as_path(), link))
        .collect();
    let held = |real: &Path| {
        before
            .links
            .iter()
            .any(|link| link.secret && link.real == real)
    };
    let mut made = Vec::new();
    for link in &after.links {
        match known.get(link.name.as_path()) {
            Some(then) if !link.secret && !then.there && link.there => made.push(link.real.clone()),
            Some(_) => {}
            None if link.secret && !held(&link.real) && !before.env_files.contains(&link.name) => {
                made.push(link.name.clone());
            }
            None => {}
        }
    }
    made
}

/// Puts back each link of `links` a command changed, in a place it may write (`written`); what lies there instead goes
/// to `quarantine`. Returns what to say of each. Glut does this outside the sandbox: every folder on the way is opened
/// without following a link, and nothing is written but the link itself.
#[cfg(target_os = "linux")]
pub(super) fn put_back(
    links: &[Link],
    written: impl Fn(&Path) -> bool,
    quarantine: &Path,
) -> Vec<String> {
    let hops: BTreeMap<&Path, &Path> = links
        .iter()
        .flat_map(|link| &link.hops)
        .map(|hop| (hop.path.as_path(), hop.target.as_path()))
        .collect();
    let mut notes = Vec::new();
    for (at, (path, target)) in hops.into_iter().enumerate() {
        if !written(path) || std::fs::read_link(path).is_ok_and(|now| now == target) {
            continue;
        }
        let put = || -> std::io::Result<()> {
            let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
                return Err(std::io::Error::other("not a path to a link"));
            };
            if std::fs::symlink_metadata(path).is_ok() {
                super::scan::move_away(path, quarantine, at)?;
            }
            let folder = super::scan::open_without_links(folder)?;
            Ok(rustix::fs::symlinkat(target, &folder, name)?)
        };
        notes.push(match put() {
            Ok(()) => format!(
                "[refused by the sandbox: no command changes the link {}; Glut put it back]\n",
                path.display()
            ),
            Err(err) => format!(
                "[refused by the sandbox: no command changes the link {}; Glut could not put it back ({err}) — tell \
                 the user]\n",
                path.display()
            ),
        });
    }
    notes
}

/// The links the commands under way were started over, by a number of each.
#[derive(Default)]
struct Running {
    last: u64,
    links: BTreeMap<u64, Vec<Link>>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

fn running() -> MutexGuard<'static, Option<Running>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The links a command under way was started over. They hold for one started beside it too: on Linux the first may just
/// have taken one away.
#[derive(Debug)]
pub(super) struct UnderWay(u64);

impl UnderWay {
    pub(super) fn over(links: &[Link]) -> Option<Self> {
        if links.is_empty() {
            return None;
        }
        let mut running = running();
        let running = running.get_or_insert_default();
        running.last += 1;
        running.links.insert(running.last, links.to_vec());
        Some(UnderWay(running.last))
    }

    /// Those of every command under way.
    pub(super) fn links() -> Vec<Link> {
        let running = running();
        let all = running.iter().flat_map(|running| running.links.values());
        all.flatten().cloned().collect()
    }
}

impl Drop for UnderWay {
    fn drop(&mut self) {
        if let Some(running) = running().as_mut() {
            running.links.remove(&self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn a_link_is_followed_part_by_part_to_where_nothing_lies_yet_too() {
        let root = std::env::temp_dir().join(format!("glut-links-{}", std::process::id()));
        std::fs::create_dir_all(root.join("shared/claude")).unwrap();
        let root = root.canonicalize().unwrap();
        for (name, to) in [
            (".claude", "cfg/claude"),
            ("cfg", "shared/../shared"),
            (".zed", "gone/zed"),
            ("round", "round"),
        ] {
            symlink(to, root.join(name)).unwrap();
        }
        let at = |name: &str| Link::at(&root.join(name), false);
        let hops = |link: &Link| -> Vec<PathBuf> {
            let hops = link.hops.iter().map(|hop| hop.path.clone());
            hops.map(|path| path.strip_prefix(&root).unwrap().to_path_buf())
                .collect()
        };
        let link = at(".claude").unwrap();
        assert_eq!(hops(&link), [Path::new(".claude"), Path::new("cfg")]);
        assert!(link.there && link.real == root.join("shared/claude"));
        let link = at(".claude/settings.json").unwrap();
        assert!(!link.there && link.real == root.join("shared/claude/settings.json"));
        let link = at(".zed").unwrap();
        assert!(!link.there && link.real == root.join("gone/zed"));
        assert!(at("shared").is_none() && at("round").is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
}
