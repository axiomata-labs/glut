//! Links among the names the sandbox holds: a `.env` that leads to keys kept elsewhere, a `.claude` shared between
//! repositories. The rules go by a file's name and place, and the systems judge where a link leads — so what it leads
//! to is held as the name itself ([`super::Policy::linked_secrets`], [`super::Policy::linked_names`]), and every link
//! on the way with it: Seatbelt keeps them where they are; on Linux, where nothing can be mounted over a link, a
//! changed one is put back once the command ended ([`put_back`]).

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use super::scan::{Found, Identity};
use crate::paths;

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

impl Link {
    /// It leads to another machine ([`paths::is_elsewhere`]), where nobody looked: [`Link::real`] is what the last
    /// link names.
    pub(super) fn leads_elsewhere(&self) -> bool {
        paths::is_elsewhere(&self.real.to_string_lossy(), &self.name)
    }
}

/// One link on the way.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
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
        let mut real = top_of(name);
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
            if paths::is_elsewhere(&target.to_string_lossy(), name) {
                real.clone_from(&target);
                hops.push(Hop { path: next, target });
                break;
            }
            // Windows knows one more kind: from the top of the drive the link lies on, no drive named.
            if target.has_root() {
                real = top_of(&real.join(&target));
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

/// Where each link lies that `path` (absolute) goes through, itself included.
pub(crate) fn on_the_way(path: &Path) -> Vec<PathBuf> {
    let link = Link::at(path, false);
    let hops = link.into_iter().flat_map(|link| link.hops);
    hops.map(|hop| hop.path).collect()
}

/// What a full path begins at: `/`, on Windows a drive's top or a share.
pub(super) fn top_of(path: &Path) -> PathBuf {
    path.components()
        .take_while(|part| matches!(part, Component::Prefix(_) | Component::RootDir))
        .collect()
}

/// The parts of `path` as they are gone through: its names and each `..`.
fn parts(path: &Path) -> VecDeque<OsString> {
    path.components()
        .filter(|part| matches!(part, Component::Normal(_) | Component::ParentDir))
        .map(|part| part.as_os_str().to_owned())
        .collect()
}

/// The owner's links `found` holds, each hop's place with what it names. The earliest command's word counts: what
/// `found` itself saw may be what one still under way made of the owner's link.
pub(super) fn hops(found: &Found) -> BTreeMap<&Path, &Path> {
    let mut hops = BTreeMap::new();
    let all = found.held_links().flat_map(|link| &link.hops);
    for hop in all.filter(|hop| !found.doubted.contains_key(hop)) {
        hops.entry(hop.path.as_path())
            .or_insert(hop.target.as_path());
    }
    hops
}

/// What appeared among the links between the two searches that cannot stay, and what to say of what does.
#[derive(Debug, Default)]
pub(super) struct New {
    /// New links that lead a secret `.env` name to a file whose own name says nothing of a secret, or that could be led
    /// to one: each would close `src/main.rs`, or the owner's `~/.gitconfig`, to every later command.
    pub links: Vec<PathBuf>,
    /// What a command made where a protected name led to nothing before: on Linux, where nothing can be mounted over a
    /// file that is not there.
    pub made: Vec<PathBuf>,
    pub notes: Vec<String>,
}

/// Whether `link` closes only a secret of another project's, by a file `written` says no command makes.
fn closes_a_secret(link: &Link, written: impl Fn(&Path) -> bool) -> bool {
    let named = link.real.file_name().is_some_and(|name| {
        super::scan::is_env(&name.to_string_lossy()) && super::is_secret_env(&link.real)
    });
    link.secret && named && link.there && !written(&link.real)
}

/// Compares the links of the two searches. One that was there before, or that a command under way was started over, is
/// the owner's; one that such a command may have made ([`Found::doubted`]) is that command's to answer for, as long as
/// it stays what it was. `written`: whether commands write at a place. A new `.env` link that leads to another project's `.env`
/// closes a secret alone: it stays, told of where it lies in the owner's `home` — but only where no command writes on
/// the way, or one beside this one would lead it on.
pub(super) fn new(
    before: &Found,
    after: &Found,
    written: impl Fn(&Path) -> bool,
    home: &Path,
) -> New {
    let known = hops(before);
    let held_so = |hop: &Hop| !written(&hop.path) || known.contains_key(hop.path.as_path());
    let owners = |hop: &Hop| {
        let as_it_was =
            |then: &Option<Identity>| then.is_some() && *then == Identity::at(&hop.path);
        held_so(hop)
            || before.passed.contains(hop)
            || before.doubted.get(hop).is_some_and(as_it_was)
    };
    let mut new = New::default();
    for link in &after.links {
        // The name itself, or a link where the owner's led to nothing.
        let fresh = link.hops.iter().find(|hop| !owners(hop));
        if !link.secret {
            let was = before.held_links().find(|was| was.name == link.name);
            // On macOS no command makes anything there. A new name is judged as any protected one.
            let Some(was) = was.filter(|_| cfg!(target_os = "linux")) else {
                continue;
            };
            let filled = !was.there && link.there && written(&link.real);
            new.made.extend(match fresh {
                Some(hop) => Some(hop.path.clone()),
                None => filled.then(|| link.real.clone()),
            });
            continue;
        }
        let Some(fresh) = fresh.filter(|hop| !before.env_files.contains(&hop.path)) else {
            continue;
        };
        let held = before.held_links().any(|was| {
            let still = |now: &Link| now.name == was.name && now.hops == was.hops;
            let owners = !was.hops.iter().any(|hop| before.doubted.contains_key(hop));
            owners && was.secret && was.real == link.real && after.links.iter().any(still)
        });
        let steady = link.hops.iter().all(|hop| hop == fresh || held_so(hop));
        if !steady || !held && !closes_a_secret(link, &written) {
            new.links.push(fresh.path.clone());
        } else if !held && link.real.starts_with(home) {
            new.notes.push(format!(
                "[the sandbox: {} is a new link; no command reads {} from now on, where it leads]\n",
                link.name.display(),
                link.real.display()
            ));
        }
    }
    for moved in [&mut new.links, &mut new.made] {
        moved.sort();
        moved.dedup();
    }
    new
}

/// Puts back each link the command was started over that names something else now, or is gone, in a place it may write
/// (`written`); what lies there instead goes to `quarantine`. One that was gone before it started is not its to bring
/// back, the owner may have removed it — unless it came back meanwhile. Returns what to say of each. Glut does this
/// outside the sandbox: every folder on the way is opened without following a link, and nothing is written but the link
/// itself.
#[cfg(target_os = "linux")]
pub(super) fn put_back(
    before: &Found,
    written: impl Fn(&Path) -> bool,
    quarantine: &Path,
) -> Vec<String> {
    let mut notes = Vec::new();
    for (at, (path, target)) in hops(before).into_iter().enumerate() {
        let hop = Hop {
            path: path.to_path_buf(),
            target: target.to_path_buf(),
        };
        // Looked at before the book is asked: the watch over a command writes down what it moves before it does.
        let stands = std::fs::read_link(path).is_ok_and(|now| now == target);
        let mut own = before.links.iter().flat_map(|link| &link.hops);
        let seen = own.any(|own| own.path == path);
        {
            let mut book = book();
            let came_back = book
                .stood
                .get(path)
                .is_some_and(|(at, _)| *at > before.began);
            if !written(path) || !seen && !came_back || book.denies(&hop, before.began) {
                continue;
            }
            if stands {
                book.stands(hop);
                continue;
            }
        }
        let put = || -> std::io::Result<Option<PathBuf>> {
            let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
                return Err(std::io::Error::other("not a path to a link"));
            };
            let there = std::fs::symlink_metadata(path).is_ok();
            let moved = there.then(|| super::scan::move_away(path, quarantine, at));
            let moved = moved.transpose()?;
            crate::folder::Folder::open(folder)?.new_link(target, name)?;
            Ok(moved)
        };
        let said = match put() {
            Ok(moved) => {
                book().stands(hop);
                let moved = moved.map(|to| {
                    format!(
                        ". What lay there is in {} now: if the user changed the link themselves meanwhile, they can do \
                         it again while no command runs",
                        to.display()
                    )
                });
                format!("; Glut put it back{}", moved.unwrap_or_default())
            }
            Err(err) => format!("; Glut could not put it back ({err}) — tell the user"),
        };
        notes.push(format!(
            "[refused by the sandbox: no command changes the link {}{said}]\n",
            path.display()
        ));
    }
    notes
}

/// The commands and the searches of this process, numbered in the order they began and ended: on Linux a command may
/// have taken a link away, or led it elsewhere, while another is searched for, started or ends.
#[derive(Default)]
struct Book {
    last: u64,
    /// The commands under way.
    commands: BTreeMap<u64, Command>,
    /// The searches under way.
    searches: BTreeSet<u64>,
    /// The commands that ended during a search, which may have seen what they made of a link: each with when it ended.
    ended: Vec<(u64, u64, Command)>,
    /// Where a link stood as the owner had it when a command ended (Linux): when it last did, and what it named.
    stood: BTreeMap<PathBuf, (u64, PathBuf)>,
    /// The links Glut moved away, none of the owner's: when it last did.
    taken: BTreeMap<Hop, u64>,
}

/// A command, as those beside it need to know it.
struct Command {
    /// The links it was started over.
    links: Vec<Link>,
    /// The hops it found there and took for the owner's, of the links [`Found::passed`] too; and those it did not.
    known: BTreeSet<Hop>,
    doubted: BTreeSet<Hop>,
    /// Whether it writes at a place, and whether it answers for what it made there, since it is searched.
    writes: Place,
    makes: Place,
}

/// What a command says of a place.
type Place = Box<dyn Fn(&Path) -> bool + Send + Sync>;

impl Command {
    /// Whether it may have made `hop`, on the way of `link`, or moved it there, so that it would close more than another
    /// project's secret. No time of the link's tells: one made long ago comes in with its folder unchanged.
    fn may_have_made(&self, hop: &Hop, link: &Link) -> bool {
        let is_known = |hop: &Hop| self.known.contains(hop);
        let harmless = || {
            let stays =
                |other: &Hop| other == hop || is_known(other) || !(self.writes)(&other.path);
            closes_a_secret(link, &self.writes) && link.hops.iter().all(stays)
        };
        (self.makes)(&hop.path) && !is_known(hop) && !harmless()
    }
}

impl Book {
    fn next(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// Whether Glut found after `since` that `hop` is not how the owner has it.
    fn denies(&self, hop: &Hop, since: u64) -> bool {
        let stood = self.stood.get(&hop.path).filter(|(at, _)| *at > since);
        let taken = self.taken.get(hop).filter(|at| **at > since);
        match (stood, taken) {
            (Some((_, target)), _) if *target != hop.target => true,
            (Some((at, _)), Some(taken)) => taken > at,
            (_, taken) => taken.is_some(),
        }
    }

    /// `hop` stands as the owner has it: what a command saw there else was another's doing.
    #[cfg(target_os = "linux")]
    fn stands(&mut self, hop: Hop) {
        self.let_go(|other| other.path == hop.path && other.target != hop.target);
        let now = self.next();
        self.stood.insert(hop.path, (now, hop.target));
    }

    /// Drops the links with such a hop from every command's: they close what they lead to no more.
    fn let_go(&mut self, such: impl Fn(&Hop) -> bool) {
        let ended = self.ended.iter_mut().map(|(_, _, command)| command);
        for command in self.commands.values_mut().chain(ended) {
            command.links.retain(|link| !link.hops.iter().any(&such));
            command.known.retain(|hop| !such(hop));
        }
    }

    /// The commands that were under way at any time after `since`, the earliest first.
    fn under_way(&self, since: u64) -> BTreeMap<u64, &Command> {
        let ended = self.ended.iter().filter(|(_, at, _)| *at > since);
        let ended = ended.map(|(number, _, command)| (*number, command));
        let now = self.commands.iter().map(|(number, it)| (*number, it));
        ended.chain(now).collect()
    }
}

/// Held by a command that ends while it weighs the links: one after another, or what one still looks at the next leaves
/// for its own.
pub(super) fn weighing() -> MutexGuard<'static, ()> {
    static WEIGHING: Mutex<()> = Mutex::new(());
    WEIGHING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes down that what lies at `path` is about to be moved away, if it is a link: every command that saw it there
/// takes it for the owner's no more.
pub(super) fn takes(path: &Path) {
    let Ok(target) = std::fs::read_link(path) else {
        return;
    };
    let hop = Hop {
        path: path.to_path_buf(),
        target,
    };
    let mut book = book();
    book.let_go(|other| *other == hop);
    let now = book.next();
    book.taken.insert(hop, now);
}

/// Drops from `found` the links another command made, as Glut found since that search began.
pub(super) fn forget(found: &mut Found) {
    let book = book();
    let since = found.began;
    for links in [&mut found.links, &mut found.under_way] {
        links.retain(|link| !link.hops.iter().any(|hop| book.denies(hop, since)));
    }
}

static BOOK: LazyLock<Mutex<Book>> = LazyLock::new(Mutex::default);

fn book() -> MutexGuard<'static, Book> {
    BOOK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A command under way. The links it was started over hold for one started beside it too: on Linux the first may just
/// have taken one away — and what it made of links is no word of the owner's to that one.
#[derive(Debug)]
pub(super) struct UnderWay(u64);

impl UnderWay {
    /// Started over what `before` found; `writes`: whether it writes at a place, `makes`: whether it answers for what it
    /// made there, too.
    pub(super) fn over(
        before: &Found,
        writes: impl Fn(&Path) -> bool + Send + Sync + 'static,
        makes: impl Fn(&Path) -> bool + Send + Sync + 'static,
    ) -> Self {
        let links: Vec<Link> = before.held_links().cloned().collect();
        let hops = links.iter().flat_map(|link| &link.hops);
        let known = hops.filter(|hop| !before.doubted.contains_key(hop));
        let command = Command {
            known: known.chain(&before.passed).cloned().collect(),
            doubted: before.doubted.keys().cloned().collect(),
            links,
            writes: Box::new(writes),
            makes: Box::new(makes),
        };
        let mut book = book();
        let number = book.next();
        book.commands.insert(number, command);
        UnderWay(number)
    }
}

impl Drop for UnderWay {
    fn drop(&mut self) {
        let mut book = book();
        let command = book.commands.remove(&self.0);
        if let Some(command) = command.filter(|_| !book.searches.is_empty()) {
            let now = book.next();
            book.ended.push((self.0, now, command));
        }
    }
}

/// A search under way.
#[derive(Debug)]
pub(super) struct Search(u64);

impl Search {
    pub(super) fn begin() -> Self {
        let mut book = book();
        let number = book.next();
        book.searches.insert(number);
        Search(number)
    }

    /// When it began.
    pub(super) fn began(&self) -> u64 {
        self.0
    }

    /// The links of every command that was under way at any time since it began, each once, the earliest command's
    /// first.
    pub(super) fn links(&self) -> Vec<Link> {
        let book = book();
        let mut seen = HashSet::new();
        let commands = book.under_way(self.0).into_values();
        let all = commands.flat_map(|command| &command.links);
        all.filter(|link| seen.insert(*link)).cloned().collect()
    }

    /// The hops of the links it found (`own`) that a command under way since it began may have made, each as it is now;
    /// `None` for one that is gone. And those of the links such commands were started over (`theirs`) that none of them
    /// took for the owner's.
    pub(super) fn doubts(&self, own: &[Link], theirs: &[Link]) -> BTreeMap<Hop, Option<Identity>> {
        let book = book();
        let commands = book.under_way(self.0);
        let mut doubted = BTreeMap::new();
        if commands.is_empty() {
            return doubted;
        }
        let mut found = HashSet::new();
        for link in own {
            for hop in &link.hops {
                found.insert(hop);
                let put_back = |since: u64| {
                    let stood = book.stood.get(&hop.path);
                    stood.is_some_and(|(at, target)| *at > since && *target == hop.target)
                };
                let made = commands.iter().any(|(number, command)| {
                    !put_back(*number) && command.may_have_made(hop, link)
                });
                if made {
                    doubted.insert(hop.clone(), Identity::at(&hop.path));
                }
            }
        }
        let theirs = theirs.iter().flat_map(|link| &link.hops);
        for hop in theirs.filter(|hop| !found.contains(hop)) {
            let doubts = commands.values().any(|it| it.doubted.contains(hop));
            if doubts && !commands.values().any(|it| it.known.contains(hop)) {
                doubted.insert(hop.clone(), None);
            }
        }
        doubted
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        let mut book = book();
        book.searches.remove(&self.0);
        let first = book.searches.first().copied();
        book.ended
            .retain(|(_, at, _)| first.is_some_and(|first| *at > first));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::own::link as symlink;
    use crate::paths::Real as _;

    #[test]
    fn a_link_is_followed_part_by_part_to_where_nothing_lies_yet_too() {
        let root = std::env::temp_dir().join(format!("glut-links-{}", std::process::id()));
        crate::own::goes_with_the_test(&root);
        std::fs::create_dir_all(root.join("shared/claude")).unwrap();
        let root = root.real().unwrap();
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

    /// A command that ends while another is searched for may have led a link elsewhere as the search read it: its word
    /// counts there all the same, before those of later ones, and to no search begun after it.
    #[test]
    fn a_search_knows_the_links_of_every_command_under_way_since_it_began() {
        let link = |to: &str| Link {
            name: PathBuf::from("/links-of-a-search/.env"),
            hops: vec![Hop {
                path: PathBuf::from("/links-of-a-search/.env"),
                target: PathBuf::from(to),
            }],
            real: PathBuf::from("/links-of-a-search").join(to),
            there: true,
            secret: true,
        };
        let of = |search: &Search| -> Vec<PathBuf> {
            let links = search.links().into_iter();
            let own = links.filter(|link| link.name.starts_with("/links-of-a-search"));
            own.map(|link| link.hops[0].target.clone()).collect()
        };
        let over = |links: Vec<Link>| {
            let found = Found {
                links,
                ..Found::default()
            };
            UnderWay::over(&found, |_| false, |_| false)
        };
        let first = over(vec![link("keys")]);
        let during = Search::begin();
        let second = over(vec![link("keys"), link("dummy")]);
        drop(first);
        let after = Search::begin();
        assert_eq!(of(&during), [Path::new("keys"), Path::new("dummy")]);
        drop(second);
        assert_eq!(of(&during), [Path::new("keys"), Path::new("dummy")]);
        assert_eq!(of(&after), [Path::new("keys"), Path::new("dummy")]);
        drop((during, after));
        assert!(of(&Search::begin()).is_empty());
    }
}
