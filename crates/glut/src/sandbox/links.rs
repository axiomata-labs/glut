//! Links among the names the sandbox holds: a `.env` that leads to keys kept elsewhere, a `.claude` shared between
//! repositories. The rules go by a file's name and place, and the systems judge where a link leads — so what it leads
//! to is held as the name itself ([`super::Policy::linked_secrets`], [`super::Policy::linked_names`]), and every link
//! on the way with it: Seatbelt keeps them where they are; on Linux, where nothing can be mounted over a link, a
//! changed one is put back once the command ended ([`put_back`]).

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// How many links one way may have; the systems give up sooner.
const MOST_HOPS: usize = 40;

/// A link of a held name, as one search saw it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Link {
    /// The held name.
    pub name: PathBuf,
    /// Every link on the way, a folder's in the middle of a path too: changing one leads the name elsewhere.
    pub hops: Vec<Hop>,
    /// Where it leads in the end, whether anything lies there or not.
    pub real: PathBuf,
    /// Something lies there, or nobody can tell: a folder on the way lets no one in.
    pub there: bool,
    /// It is a secret `.env`; otherwise a protected name.
    pub secret: bool,
}

/// One link on the way.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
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
                let gone = |err: std::io::Error| {
                    matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
                };
                there = there && !std::fs::symlink_metadata(&next).is_err_and(gone);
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

/// The links `found` holds, each hop's place with what it names. The earliest command's word counts: what `found`
/// itself saw may be what one still under way made of the owner's link.
pub(super) fn hops(found: &super::scan::Found) -> BTreeMap<&Path, &Path> {
    let mut hops = BTreeMap::new();
    for hop in found.held_links().flat_map(|link| &link.hops) {
        hops.entry(hop.path.as_path())
            .or_insert(hop.target.as_path());
    }
    hops
}

/// What appeared among the links between the two searches that cannot stay, and what to say of what does.
#[derive(Debug, Default)]
pub(super) struct New {
    /// New `.env` links to a file whose own name says nothing of a secret: each would close `src/main.rs`, or the
    /// owner's `~/.gitconfig`, to every later command.
    pub links: Vec<PathBuf>,
    /// What a protected name led to where nothing lay before, made by the command: on Linux, where nothing can be
    /// mounted over a file that is not there.
    pub made: Vec<PathBuf>,
    pub notes: Vec<String>,
}

/// Compares the links of the two searches. A name that was there before, or that a command under way was started over,
/// is the owner's. `written`: whether commands write at a place. A new `.env` link that leads to another project's
/// `.env` closes a secret alone: it stays, told of where it lies in the owner's `home`.
pub(super) fn new(
    before: &super::scan::Found,
    after: &super::scan::Found,
    written: impl Fn(&Path) -> bool,
    home: &Path,
) -> New {
    let mut known: BTreeMap<&Path, &Link> = BTreeMap::new();
    for link in before.held_links() {
        known.entry(link.name.as_path()).or_insert(link);
    }
    let held = |real: &Path| {
        before
            .held_links()
            .any(|link| link.secret && link.real == real)
    };
    let mut new = New::default();
    for link in &after.links {
        let there = known.get(link.name.as_path());
        if let Some(then) = there {
            let made = !link.secret && !then.there && link.there && link.real == then.real;
            if made && cfg!(target_os = "linux") && written(&link.real) {
                new.made.push(link.real.clone());
            }
            continue;
        }
        let was_file = before.env_files.contains(&link.name);
        if !link.secret || was_file || held(&link.real) || !written(&link.name) {
            continue;
        }
        let names_a_secret = link.real.file_name().is_some_and(|name| {
            super::scan::is_env(&name.to_string_lossy()) && super::is_secret_env(&link.real)
        });
        if !names_a_secret {
            new.links.push(link.name.clone());
        } else if link.real.starts_with(home) {
            new.notes.push(format!(
                "[the sandbox: {} is a new link; no command reads {} from now on, where it leads]\n",
                link.name.display(),
                link.real.display()
            ));
        }
    }
    new
}

/// Puts back each link the command was started over that names something else now, or is gone, in a place it may write
/// (`written`); what lies there instead goes to `quarantine`. One that was gone before it started is not its to bring
/// back: the owner may have removed it. Returns what to say of each. Glut does this outside the sandbox: every folder
/// on the way is opened without following a link, and nothing is written but the link itself.
#[cfg(target_os = "linux")]
pub(super) fn put_back(
    before: &super::scan::Found,
    written: impl Fn(&Path) -> bool,
    quarantine: &Path,
) -> Vec<String> {
    let mut notes = Vec::new();
    let was_there = |path: &Path| {
        let mut own = before.links.iter().flat_map(|link| &link.hops);
        own.any(|hop| hop.path == path)
    };
    for (at, (path, target)) in hops(before).into_iter().enumerate() {
        if !was_there(path)
            || !written(path)
            || std::fs::read_link(path).is_ok_and(|now| now == target)
        {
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
    pub(super) fn over(links: Vec<Link>) -> Option<Self> {
        if links.is_empty() {
            return None;
        }
        let mut running = running();
        let running = running.get_or_insert_default();
        running.last += 1;
        running.links.insert(running.last, links);
        Some(UnderWay(running.last))
    }

    /// Those of every command under way, each once, the earliest command's first.
    pub(super) fn links() -> Vec<Link> {
        let running = running();
        let all = running.iter().flat_map(|running| running.links.values());
        let mut seen = HashSet::new();
        all.flatten()
            .filter(|link| seen.insert(*link))
            .cloned()
            .collect()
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
