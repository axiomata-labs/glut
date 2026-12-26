//! What `auto` still asks about: a command whose effect leaves this machine or the folder, and one that would lose
//! something nobody can bring back.
//!
//! The sandbox holds every write to the working folder, the folders beside it, the temporary ones and the caches; a
//! command that deletes can only take what lies there. Of that the run's snapshot, taken before every changing step,
//! holds the project's files, and a build makes its output again. What neither holds — a file the project's
//! `.gitignore` names, a large one — is set aside before the command runs ([`crate::snapshot::aside`]), so an undo
//! brings it back all the same. So a deletion is asked about only when it takes something that cannot be kept: more
//! than there is room for, a nested repository, the repository's own store, a file outside the folders. Judged by
//! where the paths really lead, never by the words alone; a recursive deletion whose words do not show what it takes
//! is asked. No fence: a script deletes as well, and the sandbox and the snapshot hold that the same way.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use globset::{GlobBuilder, GlobMatcher};

use super::command::{base, is_wrapper, without_git_globals};
use super::kinds;
use super::seen::{self, Seen, Word, is_shell, texts};
use super::tracked::{self, Tracked};
use crate::paths::{Real as _, is_full, leads_elsewhere};
use crate::snapshot::{
    self, Cover, Store, Unrecorded,
    aside::{Reach, Why},
};

mod written;

/// What `auto` makes of one heavy command the sandbox holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    /// Its effect leaves the folder, or nothing brings back what it takes: the owner is asked.
    Asks(&'static str),
    /// It deletes or overwrites files: asked unless all of them can be brought back ([`first_loss`]).
    Loses(&'static str),
    /// It deletes or writes over single files, as every work does: asked only where one is known to be lost.
    Takes(&'static str),
    /// It cannot work in the sandbox, so a yes would change nothing: refused with why.
    Never(&'static str),
}

/// What a command that writes a file anew does with what it held.
pub const WRITES_OVER: &str = "it writes over files";

/// What a command weighs, its wrappers looked through (`time rm -r x`, `xargs rm -r`); `None`: `auto` runs it.
pub fn weigh(words: &[Word]) -> Option<Weight> {
    // `command -v x` only looks where it is.
    let looks = ["-v", "-V"].map(Some);
    if words.first().is_some_and(|word| word.text == "command")
        && looks.contains(&words.get(1).map(|word| word.text.as_str()))
    {
        return None;
    }
    let wrapped = words.first().is_some_and(|word| is_wrapper(&word.text));
    let last = if wrapped {
        words.len()
    } else {
        words.len().min(1)
    };
    (0..last).find_map(|at| weigh_alone(&words[at..]))
}

fn weigh_alone(words: &[Word]) -> Option<Weight> {
    let all = texts(words);
    let name = base(all.first()?).to_ascii_lowercase();
    let args = &all[1..];
    match name.as_str() {
        // Signals reach only what the sandbox itself started, modes and owners only the folder's own files.
        "killall" | "pkill" | "chmod" | "chown" => None,
        // Overwriting is what `>` does too, unasked; here at least the snapshot is looked at.
        "dd" | "truncate" | "shred" | "srm" => {
            Some(Weight::Loses("it overwrites or deletes files"))
        }
        "launchctl" | "crontab" => Some(Weight::Never(
            "the sandbox starts neither launchctl nor crontab: ask to run it outside, or leave it to the user",
        )),
        "glut" if kinds::heavy_words(&all).is_some() => Some(Weight::Never(
            "only the user changes this in Glut: tell them the command to run themselves",
        )),
        "npm" | "cargo" | "pnpm" | "bun" | "deno" | "jsr" | "uv" | "poetry" if only_tries(args) => {
            None
        }
        // `gh release list` only looks.
        "gh" if args
            .iter()
            .any(|arg| matches!(arg.as_str(), "list" | "view" | "download" | "status"))
            && !args
                .iter()
                .any(|arg| matches!(arg.as_str(), "delete" | "merge")) =>
        {
            None
        }
        "git" => weigh_git(&all),
        "rm" | "unlink" => {
            Some(kinds::heavy_words(&all).map_or(Weight::Takes("it deletes files"), Weight::Loses))
        }
        "rsync" if let Some(why) = kinds::heavy_words(&all) => Some(Weight::Loses(why)),
        writes if written::WRITERS.contains(&writes) => Some(Weight::Takes(WRITES_OVER)),
        "find" => match kinds::heavy_words(&all) {
            Some(why) => Some(Weight::Loses(why)),
            None => all
                .iter()
                .any(|word| written::may_write(base(word)))
                .then_some(Weight::Takes(WRITES_OVER)),
        },
        _ => kinds::heavy_words(&all).map(Weight::Asks),
    }
}

/// `publish --dry-run`: by the subcommand itself, not by a script's or an option's word, and not taken back
/// (`--dry-run false`, npm).
fn only_tries(args: &[String]) -> bool {
    let publishes = args
        .iter()
        .find(|arg| !arg.starts_with('+'))
        .is_some_and(|sub| sub == "publish");
    let tries = args.iter().enumerate().any(|(at, arg)| {
        arg == "--dry-run" && args.get(at + 1).is_none_or(|next| next.starts_with('-'))
    });
    let taken_back = args
        .iter()
        .any(|arg| arg.starts_with("--no-dry-run") || arg.starts_with("--dry-run="));
    publishes && tries && !taken_back
}

fn weigh_git(words: &[String]) -> Option<Weight> {
    let core = without_git_globals(words)?;
    let sub = core.get(1)?.as_str();
    let Some(why) = kinds::heavy_words(words) else {
        let of_files = ["checkout", "rm", "mv"].contains(&sub);
        return of_files.then_some(Weight::Takes(WRITES_OVER));
    };
    let args = &core[2..];
    let has = |options: &[&str]| args.iter().any(|arg| options.contains(&arg.as_str()));
    match sub {
        "reset" | "checkout" | "restore" => Some(Weight::Loses(why)),
        "clean" if has(&["--dry-run"]) || clustered(args, 'n') > 0 => None,
        // Without `-x` it takes only what the project does not ignore.
        "clean" => Some(Weight::Loses(why)),
        // The commits before it stay in the reflog and nothing is published — unless it runs commands of its own.
        "rebase"
            if !args
                .iter()
                .any(|arg| arg.starts_with("-x") || arg.starts_with("--ex")) =>
        {
            None
        }
        // Lower case deletes only a merged branch.
        "branch" if has(&["-d", "--delete"]) && !has(&["-D", "-f", "--force", "-M"]) => None,
        // Its commits may be in the history of what was checked out here.
        "branch" if has(&["-D"]) && !has(&["-M"]) => Some(Weight::Loses(why)),
        _ => Some(Weight::Asks(why)),
    }
}

/// How often a letter stands in the short options (`-ff`, `-f -f`: 2).
fn clustered(args: &[String], letter: char) -> usize {
    args.iter()
        .filter(|arg| arg.starts_with('-') && !arg.starts_with("--"))
        .map(|arg| arg.matches(letter).count())
        .sum()
}

/// Programs that change what their words name; of the second kind only the last word is what they write.
const CHANGES: [&str; 13] = [
    "rm", "rmdir", "mv", "unlink", "shred", "srm", "truncate", "touch", "tee", "chmod", "chown",
    "sed", "perl",
];
const WRITES_LAST: [&str; 5] = ["cp", "ln", "install", "rsync", "ditto"];

/// Where a repository's own history lies: no snapshot holds it, and the sandbox must let commits write it.
pub const STORES: [&str; 2] = [".git", ".jj"];

/// Whether a command other than the version control itself changes a repository's own store (`rm .git/index.lock`,
/// `mv .git old`): the one protected name the sandbox leaves open to a command, since a commit writes it.
pub fn touches_store(words: &[Word]) -> bool {
    let wrapped = words.first().is_some_and(|word| is_wrapper(&word.text));
    let last = if wrapped {
        words.len()
    } else {
        words.len().min(1)
    };
    (0..last).any(|at| {
        let name = base(&words[at].text).to_ascii_lowercase();
        let args = &words[at + 1..];
        let named: &[Word] = if name == "rm" && args.iter().all(leaves_store) {
            &[]
        } else if CHANGES.contains(&name.as_str()) {
            args
        } else if WRITES_LAST.contains(&name.as_str()) {
            args.last().map(std::slice::from_ref).unwrap_or_default()
        } else {
            &[]
        };
        named.iter().any(names_store)
    })
}

/// Whether a command of any other program names a repository's own store at all (`find .git -delete`): an allow rule
/// for the program was not given for that.
pub fn names_any_store(words: &[Word]) -> bool {
    let of_its_own = words
        .first()
        .is_some_and(|word| ["git", "jj"].contains(&base(&word.text)));
    !of_its_own && words.iter().any(names_store)
}

/// Whether `rm` with this word takes nothing of a repository: no store is named, or only the lock a git that was
/// killed left behind — an index in the making, never the one that counts.
fn leaves_store(word: &Word) -> bool {
    !names_store(word)
        || word.is_literal()
            && ["index.lock", "HEAD.lock", "config.lock"]
                .iter()
                .any(|lock| word.text.ends_with(&format!(".git/{lock}")))
}

fn names_store(word: &Word) -> bool {
    let store = |part: &str| STORES.iter().any(|store| part.eq_ignore_ascii_case(store));
    // `dd of=.git/index`: the path begins behind the `=`.
    word.text.split(['/', '=', '\\']).any(|part| {
        store(part)
            || (word.glob
                && part.starts_with(['.', '['])
                && glob(part, true)
                    .is_none_or(|glob| STORES.iter().any(|store| glob.is_match(store))))
    })
}

fn glob(pattern: &str, any_case: bool) -> Option<GlobMatcher> {
    GlobBuilder::new(pattern)
        .case_insensitive(any_case)
        .build()
        .ok()
        .map(|glob| glob.compile_matcher())
}

/// Where a command runs and what could bring back what it takes.
pub struct Ground {
    /// The folder the shell stands in.
    pub here: PathBuf,
    /// The run's snapshots, taken before this step.
    pub cover: Cover,
    /// When the session began: what appeared in a temporary folder since is the session's own.
    pub since: SystemTime,
    /// For a subagent beside the turn (#135) the shell whose sandbox keeps the project from it.
    pub reader: Option<std::sync::Arc<dyn crate::tools::Tool>>,
}

/// What the commands of a text would take that no snapshot holds.
#[derive(Debug, Default)]
struct Taken {
    /// What can be set aside first, as it lies now.
    aside: BTreeSet<PathBuf>,
    /// What may be among it, where the words do not show which files a plain `rm` takes.
    maybe: BTreeSet<PathBuf>,
    /// What the words name and lose only for an undo: moved elsewhere, or perhaps written over. Kept as far as there is
    /// room, and no one is asked.
    likely: BTreeSet<PathBuf>,
    /// What may be written over, for all the words show, or a build may make again: little of it is kept.
    perhaps: BTreeSet<PathBuf>,
    /// The first thing that cannot be brought back, or that nobody can tell, as it reads on a card.
    gone: Option<String>,
}

/// The first thing the deleting commands of `seen` would take that nothing brings back, as it reads on a card; `None`
/// when undo, a build or nothing at all would miss it. What only the snapshot lacks is set aside for the undo here, so
/// the commands may run after it. `spared`: the commands an allow rule of the owner's covers, by their place, are not
/// looked at.
pub fn first_loss(seen: &Seen, spared: &[bool], ground: &Ground) -> Option<String> {
    kept(taken(seen, spared, ground), &ground.cover)
}

/// The same for the file tools, about to write over `paths`: they name what they change, and go to no command.
pub fn first_edited(paths: &[PathBuf], cover: Cover) -> Option<String> {
    let mut taken = Taken::default();
    for path in paths {
        let Some((store, real)) = path
            .real()
            .ok()
            .filter(|real| real.is_file())
            .and_then(|real| Some((cover.store_for(&real)?, real)))
        else {
            continue;
        };
        if store.holds(&real) {
            continue;
        }
        if rebuilt(&real, true, store, &Builds::default()) {
            taken.perhaps.insert(real);
        } else {
            taken.aside.insert(real);
        }
    }
    kept(taken, &cover)
}

/// Sets aside what is `taken`; what is lost all the same.
fn kept(taken: Taken, cover: &Cover) -> Option<String> {
    if taken.gone.is_some() {
        return taken.gone;
    }
    let set_aside = |paths: BTreeSet<PathBuf>, reach: Reach| {
        let mut of_store: BTreeMap<&Path, (&Store, BTreeSet<PathBuf>)> = BTreeMap::new();
        let mut missed = Vec::new();
        for path in paths {
            match cover.store_for(&path) {
                Some(store) => {
                    let all = of_store.entry(store.work_tree());
                    let (_, all) = all.or_insert_with(|| (store, BTreeSet::new()));
                    all.insert(path);
                }
                None => missed.push((path, None, Why::Unreadable)),
            }
        }
        for (store, paths) in of_store.into_values() {
            let made_again =
                |below: &Path| is_rebuilt(&store.work_tree().join(below), true, &Builds::default());
            let left = store.set_aside(&paths, &made_again, reach);
            missed.extend(left.into_iter().map(|(path, why)| (path, Some(store), why)));
        }
        missed
    };
    // What goes for certain first, while there is room.
    let gone = set_aside(taken.aside, Reach::All);
    let unclear = set_aside(taken.maybe, Reach::All);
    set_aside(taken.likely, Reach::Most);
    set_aside(taken.perhaps, Reach::Little);
    if let Some((path, store, why)) = gone.first() {
        let lost = not_back(path, *store);
        return Some(match why {
            Why::TooLarge => format!("{lost}: {TOO_LARGE}"),
            Why::TooMany => format!("{lost}: {TOO_MANY}"),
            Why::Repository => format!("{lost}: {A_REPOSITORY}"),
            Why::Unreadable => lost,
        });
    }
    // No plain `rm` takes a repository, and one file of it is not worth a question about all the rest.
    unclear
        .iter()
        .any(|(_, store, why)| store.is_some() && *why != Why::Repository)
        .then(|| UNCLEAR.into())
}

/// Said behind what cannot be set aside.
const TOO_LARGE: &str = "too large to set aside";
const TOO_MANY: &str = "too many files to set aside";
const A_REPOSITORY: &str = "a repository of its own";

/// Whether the commands not `spared` only take single files ([`Weight::Takes`]): nothing is asked where nobody can
/// look at them.
pub fn only_files(seen: &Seen, spared: &[bool]) -> bool {
    !seen
        .commands
        .iter()
        .enumerate()
        .filter(|(at, _)| !spared.get(*at).copied().unwrap_or_default())
        .any(|(_, words)| matches!(weigh(words), Some(Weight::Loses(_))))
}

fn taken(seen: &Seen, spared: &[bool], ground: &Ground) -> Taken {
    let looking = Looking {
        ground,
        seen,
        moves: moves(seen, ground),
        lists: RefCell::default(),
        folders: RefCell::default(),
        names: RefCell::default(),
        builds: Builds::default(),
        taken: RefCell::default(),
    };
    let anywhere = [PathBuf::from("/")];
    let mut folders = Folders::at(&ground.here);
    let mut gone = None;
    for at in 0..=seen.commands.len() {
        for file in seen.over.iter().filter(|over| over.at == at) {
            let from_root = is_full(&file.file.text).then_some(&anywhere[..]);
            let Some(places) = folders.places().or(from_root) else {
                looking.anything();
                continue;
            };
            for folder in places {
                if file.adds {
                    looking.added_to(&file.file, folder);
                } else {
                    looking.written_over(&file.file, folder, Way::Through);
                }
            }
        }
        let Some(words) = seen.commands.get(at) else {
            break;
        };
        if folders.follow(words) || spared.get(at).copied().unwrap_or_default() {
            continue;
        }
        let fed = Fed::to(seen, at);
        let places = folders.places();
        let whole = match weigh(words) {
            Some(Weight::Loses(_)) => true,
            Some(Weight::Takes(_)) => false,
            // What its script does stands among the commands as well; which files, only what names them tells.
            _ if written::script_takes_handed(words) => {
                let Some(places) = places else {
                    looking.anything();
                    continue;
                };
                let mut places = places.iter();
                if let Err(lost) = places.try_for_each(|folder| looking.handed_over(&fed, folder)) {
                    gone = Some(lost);
                    break;
                }
                continue;
            }
            _ => continue,
        };
        let judged = match places.or_else(|| from_root(words).then_some(&anywhere[..])) {
            Some(places) => places.iter().try_for_each(|folder| {
                if whole {
                    looking.takes(words, &fed, folder)
                } else {
                    looking.takes_files(words, &fed, folder)
                }
            }),
            None if folders.far => Err(FAR.into()),
            None if whole => Err(UNCLEAR.into()),
            None => looking.takes_any(words),
        };
        if let Err(lost) = judged {
            gone = Some(lost);
            break;
        }
    }
    let taken = looking.taken.into_inner();
    Taken {
        gone: gone.or(taken.gone),
        ..taken
    }
}

/// Where the names come from that a command reads from a pipe.
#[derive(Debug, Default)]
struct Fed<'a> {
    /// The command that names them, in each form its variables give it; none where nothing shows it.
    by: &'a [Vec<Word>],
    /// Others in between leave some of them out (`| grep -v raw | head -5`).
    thinned: bool,
}

impl<'a> Fed<'a> {
    /// What the command `at` of `seen` reads.
    fn to(seen: &'a Seen, at: usize) -> Self {
        let before = seen.feeds(at);
        before.map(|by| Fed::by(seen, by)).unwrap_or_default()
    }

    /// What the command at `by`, in all its forms, writes.
    fn by(seen: &'a Seen, by: std::ops::Range<usize>) -> Self {
        let mut fed = Fed {
            by: &seen.commands[by.clone()],
            thinned: false,
        };
        let mut at = by.start;
        while fed.by.iter().all(|words| only_drops(words))
            && let Some(before) = seen.feeds(at)
        {
            at = before.start;
            fed = Fed {
                by: &seen.commands[before],
                thinned: true,
            };
        }
        fed
    }
}

/// Whether a command hands on lines it reads as they are, some of them or in another order.
fn only_drops(words: &[Word]) -> bool {
    let Some((first, args)) = words.split_first() else {
        return false;
    };
    let named = positional(args, &["-e", "-n"]);
    match base(&first.text) {
        "grep" | "egrep" | "fgrep" | "rg" => {
            let given = args.iter().any(|word| word.text == "-e");
            named.len() <= usize::from(!given) && !args.iter().any(|word| word.text == "-o")
        }
        "sort" | "uniq" | "head" | "tail" | "cat" | "tac" | "shuf" => named.is_empty(),
        "tr" => matches!(texts(args).as_slice(), [from, to] if from == "\\n" && to == "\\0"),
        _ => false,
    }
}

/// Whether every path a command names begins at the root: then it is no matter where the command runs.
fn from_root(words: &[Word]) -> bool {
    let named = positional(words.get(1..).unwrap_or_default(), &[]);
    !named.is_empty()
        && named
            .iter()
            .all(|word| word.is_literal() && is_full(&word.text))
}

/// What a command of the text moves or links, and to where: deleted there, it is gone as if deleted where it lies now
/// (`mv data old && rm -rf old`).
struct Move {
    /// What it moves; `None` where the words do not show it.
    from: Option<Vec<Word>>,
    /// Where to, settled and in small letters; `None`: anywhere.
    to: Option<PathBuf>,
    /// The folder its words are meant from.
    folder: PathBuf,
    /// A link: what it leads to goes only by a path through it.
    link: bool,
}

/// Every [`Move`] of the text, wherever it stands: in a loop the later one comes first.
fn moves(seen: &Seen, ground: &Ground) -> Vec<Move> {
    let mut folders = Folders::at(&ground.here);
    let mut out = Vec::new();
    for words in &seen.commands {
        if folders.follow(words) {
            continue;
        }
        let Some((first, args)) = words.split_first() else {
            continue;
        };
        let name = base(&first.text).to_ascii_lowercase();
        let of_git = name == "git" && args.first().is_some_and(|sub| sub.text == "mv");
        let empties =
            name == "rsync" && args.iter().any(|word| word.text.starts_with("--remove-so"));
        let plain = ["mv", "ln"].contains(&name.as_str()) || of_git || empties;
        // Behind a wrapper or a `find`, what it moves does not stand in its words.
        let hidden = (is_wrapper(&first.text) || name == "find" || name == "git" && !of_git)
            && args
                .iter()
                .any(|word| ["mv", "ln"].contains(&base(&word.text)));
        if !plain && !hidden {
            continue;
        }
        let named = positional(&args[usize::from(of_git)..], &[]);
        let into = args
            .iter()
            .any(|word| word.text.starts_with("-t") || word.text.starts_with("--target"));
        // `mv -t to what`: every word may be one it moves.
        let last = if into { None } else { named.split_last() };
        for folder in folders.places().unwrap_or_default() {
            let to = last
                .filter(|(to, _)| to.is_literal())
                .and_then(|(to, _)| settled(&folder.join(&to.text)));
            out.push(Move {
                from: plain.then(|| last.map_or_else(|| named.clone(), |(_, from)| from.to_vec())),
                to: to.filter(|_| plain),
                folder: folder.clone(),
                link: name == "ln",
            });
        }
        if folders.places().is_none() {
            out.push(Move {
                from: None,
                to: None,
                folder: ground.here.clone(),
                link: false,
            });
        }
    }
    out
}

/// `path` with its links followed and its `..` gone, a step at a time: the text itself may make a folder on the way
/// (`mkdir q; rm -r q/../data`). An error where it goes up from one that is not there, which may become a link.
fn stepped(path: &Path) -> Result<PathBuf, &'static str> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                std::fs::symlink_metadata(&out).map_err(|_| UNCLEAR)?;
                out.pop();
            }
            Component::CurDir => {}
            other => {
                out.push(other);
                match out.real() {
                    Ok(real) => out = real,
                    Err(_) if leads_elsewhere(&out) => return Err(FAR),
                    Err(_) => {}
                }
            }
        }
    }
    Ok(out)
}

fn goes_up(path: &Path) -> bool {
    path.components().any(|part| part == Component::ParentDir)
}

/// [`stepped`] but for the last name, which may be a link that is meant itself.
fn standing(path: &Path) -> Result<PathBuf, String> {
    if path.parent().is_some_and(leads_elsewhere) {
        return Err(FAR.into());
    }
    match (goes_up(path), path.components().next_back(), path.parent()) {
        (false, ..) => Ok(path.to_path_buf()),
        (true, Some(Component::Normal(name)), Some(parent)) => {
            stepped(parent).map(|parent| parent.join(name))
        }
        _ => stepped(path),
    }
    .map_err(str::to_owned)
}

/// [`stepped`] as the disk folds it: for comparing only.
fn settled(path: &Path) -> Option<PathBuf> {
    let stepped = stepped(path).ok()?;
    Some(crate::sandbox::folded(&stepped.to_string_lossy()).into())
}

/// Whether no `cd` of the commands leaves the working folder, given the folder the shell stands in and its path from
/// the working folder's top: only there an allow rule of the owner's was meant (`cd ../other && git push`).
pub fn stays_below(seen: &Seen, here: Option<&Path>, from_top: &str) -> bool {
    let moves = |words: &&Vec<Word>| Folders::default().follow(words);
    let mut moves = seen.commands.iter().filter(moves).peekable();
    if moves.peek().is_none() {
        return true;
    }
    // What a pattern matches when the command runs may be another folder than now.
    if moves.any(|words| words.iter().any(|word| word.glob)) {
        return false;
    }
    let Some(here) = here else {
        return false;
    };
    let up = Path::new(from_top).components().count();
    let Some(top) = here.ancestors().nth(up) else {
        return false;
    };
    let mut folders = Folders::at(here);
    for words in &seen.commands {
        folders.follow(words);
    }
    folders.places().is_some_and(|places| {
        places.iter().all(|place| {
            place.starts_with(top) && !place.components().any(|step| step == Component::ParentDir)
        })
    })
}

/// Said where the words do not show what would go.
const UNCLEAR: &str = "what exactly it takes does not show";
/// Said where a link leads to another machine: to see what would go there, Glut would have to go there itself, before
/// anybody said yes.
pub(super) const FAR: &str = "it reaches another machine";
/// Said of a text whose reader found something it does not know: a command may stand behind it unseen.
pub(super) const GARBLED: &str = "part of it cannot be read";

/// Why nobody can tell what goes at `path`.
fn unclear(path: &Path) -> &'static str {
    if leads_elsewhere(path) { FAR } else { UNCLEAR }
}

/// The folders a command of the chain may run in: a `cd` before it may have failed, so the ones before it stay.
#[derive(Default)]
struct Folders {
    /// `None`: it may stand anywhere.
    all: Option<Vec<PathBuf>>,
    /// The text went somewhere already, so the way back leads to one of them.
    moved: bool,
    /// Where it stands does not show, since that may be on another machine.
    far: bool,
}

/// More folders than this are not followed: a chain of `cd` would double them each time.
const MOST_FOLDERS: usize = 32;

impl Folders {
    fn at(here: &Path) -> Self {
        Folders {
            all: Some(vec![here.to_path_buf()]),
            moved: false,
            far: false,
        }
    }

    fn places(&self) -> Option<&[PathBuf]> {
        self.all.as_deref()
    }

    /// Takes a `cd` in; `false` for any other command.
    fn follow(&mut self, words: &[Word]) -> bool {
        let Some(first) = words.first() else {
            return false;
        };
        if !["cd", "pushd", "popd", "chdir"].contains(&first.text.as_str()) {
            return false;
        }
        let back = first.text == "popd" && words.len() == 1
            || matches!(&words[1..], [to] if to.is_literal() && to.text == "-");
        if back && self.moved {
            return true;
        }
        let to = match &words[1..] {
            [to] if !to.expands && !to.text.starts_with('-') => to,
            _ => {
                self.all = None;
                return true;
            }
        };
        self.moved = true;
        if let Some(places) = &mut self.all {
            for place in places.clone() {
                // `for d in web/*/; do (cd "$d" && …)`: each of them.
                let next = if to.glob {
                    matching(&place, &to.text)
                } else {
                    Ok(vec![place.join(&to.text)])
                };
                let next = match next {
                    Ok(next) => next,
                    Err(why) => {
                        self.far |= why == FAR;
                        self.all = None;
                        return true;
                    }
                };
                // The pattern itself as well: a way up from a folder the text makes first cannot be told.
                let shown = to.glob.then(|| place.join(&to.text));
                let next = next
                    .into_iter()
                    .filter(|next| !to.glob || is_dir(next) || leads_elsewhere(next));
                for next in next.chain(shown) {
                    let next = named(&next);
                    if !places.contains(&next) {
                        places.push(next);
                    }
                }
            }
            if places.len() > MOST_FOLDERS {
                self.all = None;
            }
        }
        true
    }
}

/// Whether `path` is a folder or leads to one, on no other machine.
fn is_dir(path: &Path) -> bool {
    path.look().is_some_and(|meta| meta.is_dir())
}

/// Whether `path` is a file or leads to one, on no other machine.
fn is_file(path: &Path) -> bool {
    path.look().is_some_and(|meta| meta.is_file())
}

/// `path` with its `..` gone by name, as a shell's `cd` goes back the way it came whatever links it took.
fn named(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        if part == Component::ParentDir {
            out.pop();
        } else {
            out.push(part);
        }
    }
    out
}

/// The options of `truncate` that take the next word.
const TRUNCATE_VALUED: [&str; 4] = ["-s", "-r", "--size", "--reference"];

/// One look at a text's deletions.
struct Looking<'a> {
    ground: &'a Ground,
    seen: &'a Seen,
    moves: Vec<Move>,
    /// What each recorded folder holds beside its snapshot, listed once.
    lists: RefCell<BTreeMap<PathBuf, Rc<Vec<Unrecorded>>>>,
    /// Where each folder a path was named in really lies, looked up once: Windows is asked for every step of the way.
    folders: RefCell<HashMap<PathBuf, PathBuf>>,
    /// The names each folder holds as the file system writes them, read once.
    names: RefCell<HashMap<PathBuf, Rc<HashSet<OsString>>>>,
    /// Which folders a build makes again, as found before.
    builds: Builds,
    /// What was found to go and to be set aside before.
    taken: RefCell<Taken>,
}

/// How a command takes the paths it names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Whole, folders with what they hold; a link itself, not what it leads to.
    Whole,
    /// What a link leads to, not the link.
    Through,
    /// Files and links alone: a folder is refused.
    Files,
}

/// The command behind its wrappers, and what `xargs` puts the words it hands over in the place of — nothing: behind
/// the others —, where one does; `None` where a wrapper runs it elsewhere.
fn behind_wrappers(words: &[Word]) -> Option<(&[Word], Option<&str>)> {
    let (before, core) = seen::behind_wrappers(words);
    let elsewhere = |word: &Word| {
        ["-C", "-S", "--chdir", "--split"]
            .iter()
            .any(|option| word.text.starts_with(option))
    };
    let by_xargs = seen::handed_for(before);
    (by_xargs.is_some() || !before.iter().any(elsewhere)).then_some((core, by_xargs))
}

/// What becomes of the files a `find` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Found {
    /// They go: by the `find` itself, or by an `rm` it hands them to.
    Taken,
    /// A program it runs may write over them.
    Written,
    /// It hands their names to one that does.
    Named,
}

impl Looking<'_> {
    /// Whether everything one deleting command takes when run in `folder` can be brought back; the error names what
    /// not. `fed`: where the names come from that it reads.
    fn takes(&self, words: &[Word], fed: &Fed, folder: &Path) -> Result<(), String> {
        let (core, by_xargs) = behind_wrappers(words).ok_or(UNCLEAR)?;
        let (name, args) = core
            .split_first()
            .map(|(first, args)| (base(&first.text).to_ascii_lowercase(), args))
            .ok_or(UNCLEAR)?;
        if by_xargs.is_some() {
            return self.handed(&name, args, fed, folder);
        }
        match name.as_str() {
            "rm" | "srm" => self.each(&positional(args, &[]), folder, Way::Whole),
            // What a link leads to is overwritten, not the link.
            "shred" => self.each(&positional(args, &[]), folder, Way::Through),
            "truncate" => self.each(&positional(args, &TRUNCATE_VALUED), folder, Way::Through),
            "dd" => {
                let to: Vec<Word> = args.iter().filter_map(|word| word.after("of=")).collect();
                self.each(&to, folder, Way::Through)
            }
            "rsync" => {
                let named = synced(args).ok_or(UNCLEAR)?;
                let to = named.last().filter(|to| !to.text.contains(':'));
                // It deletes inside the folder it writes to, wherever a link of that name leads.
                self.each(
                    std::slice::from_ref(to.ok_or(UNCLEAR)?),
                    folder,
                    Way::Through,
                )
            }
            "find" => self.found(args, folder, Found::Taken),
            "git" => self.git(args, folder),
            _ => Err(UNCLEAR.into()),
        }
    }

    /// `find … | xargs rm`: what `rm` is handed is what the `find` before it names, or less.
    fn handed(&self, name: &str, args: &[Word], fed: &Fed, folder: &Path) -> Result<(), String> {
        let valued: &[&str] = match name {
            "rm" | "unlink" | "srm" | "shred" => &[],
            "truncate" => &TRUNCATE_VALUED,
            _ => return Err(UNCLEAR.into()),
        };
        let alone = args.iter().all(Word::is_literal)
            && positional(args, valued)
                .iter()
                .all(|word| word.text == "{}");
        if !alone {
            return Err(UNCLEAR.into());
        }
        self.names_found(fed, folder)
    }

    /// Whether everything a `find` names can go, handed to a command that deletes.
    fn names_found(&self, fed: &Fed, folder: &Path) -> Result<(), String> {
        if fed.by.is_empty() {
            return Err(UNCLEAR.into());
        }
        fed.by.iter().try_for_each(|by| match by.split_first() {
            Some((first, tests)) if base(&first.text) == "find" => {
                self.found(tests, folder, Found::Taken)
            }
            _ => Err(UNCLEAR.into()),
        })
    }

    /// The same for a command that deletes or writes over single files: only what is known to be lost is an error.
    fn takes_files(&self, words: &[Word], fed: &Fed, folder: &Path) -> Result<(), String> {
        let Some((core, by_xargs)) = behind_wrappers(words) else {
            return self.takes_any(words);
        };
        let Some((first, args)) = core.split_first() else {
            return Ok(());
        };
        let name = base(&first.text).to_ascii_lowercase();
        match name.as_str() {
            "rm" | "unlink" => {
                let judged = if by_xargs.is_some() {
                    self.handed(&name, args, fed, folder)
                } else {
                    self.each(&positional(args, &[]), folder, Way::Files)
                };
                match judged {
                    Err(why) if why == UNCLEAR => self.takes_any(words),
                    judged => judged,
                }
            }
            // What a repository keeps for itself is no file among others: git reads it no more.
            "git" => {
                self.git_files(args, folder);
                Ok(())
            }
            "find" => match self.found(args, folder, Found::Written) {
                // What a script of its own does with each is read by its words alone.
                Err(why) if why == UNCLEAR || args.iter().any(is_shell) => {
                    self.anything();
                    Ok(())
                }
                found => found,
            },
            _ => match by_xargs {
                Some(place) => self.writes_handed(&name, args, place, fed, folder),
                None => {
                    self.writes(&name, args, folder);
                    Ok(())
                }
            },
        }
    }

    /// Where the words of an `rm` do not show its files: everything the snapshots lack may be among them.
    fn takes_any(&self, words: &[Word]) -> Result<(), String> {
        // `git rm` takes only what git knows.
        let of_git = words.first().is_some_and(|word| base(&word.text) == "git");
        let deletes = words
            .iter()
            .any(|word| ["rm", "unlink"].contains(&base(&word.text)));
        if of_git {
            return Ok(());
        }
        if !deletes {
            if written::writes_over(words) {
                self.anything();
            }
            return Ok(());
        }
        let stores = self.ground.cover.stores();
        if stores.is_empty() && !in_temporary(&self.ground.here) {
            return Err(UNCLEAR.into());
        }
        for store in stores {
            let left = self.unrecorded(store, store.work_tree())?;
            self.taken.borrow_mut().maybe.extend(
                left.into_iter()
                    .filter(|left| !self.rebuilt(&left.path, left.ignored, store))
                    .map(|left| left.path),
            );
        }
        Ok(())
    }

    /// Whether each of `targets` can go.
    fn each(&self, targets: &[Word], folder: &Path, way: Way) -> Result<(), String> {
        for target in targets {
            if let Some(by) = self.seen.writes(target) {
                // `rm -rf $(find … -name dist)`.
                self.names_found(&Fed::by(self.seen, by), folder)?;
                continue;
            }
            if target.expands {
                // `dist/app-$VERSION`: no more than what begins so.
                let (dir, begins) = written::shown(target).ok_or(UNCLEAR)?;
                for there in written::at_most(folder, target)? {
                    if way == Way::Files {
                        self.one_of(&there)?;
                    } else {
                        self.path(&there, &there.to_string_lossy(), way)?;
                    }
                }
                self.brought_there(&folder.join(dir), begins, target)?;
                continue;
            }
            if !target.glob {
                self.path(&folder.join(&target.text), &target.text, way)?;
                self.named_alone(&folder.join(&target.text), way);
                self.brought_there(&folder.join(&target.text), "", target)?;
                continue;
            }
            for hit in matching(folder, &target.text)? {
                self.path(&hit, &hit.to_string_lossy(), way)?;
            }
            // Where its first sign stands, whatever the text moves below may be among what it matches.
            let fixed = target.text.split(['*', '?', '[']).next().unwrap_or("");
            let (dir, begins) = crate::paths::split_name(fixed);
            self.brought_there(&folder.join(dir), begins, target)?;
        }
        Ok(())
    }

    /// One file of what lies at `there` goes, which one does not show (`rm "data/$f"`): all of it is kept.
    fn one_of(&self, there: &Path) -> Result<(), String> {
        if leads_elsewhere(there) {
            return Err(FAR.into());
        }
        let cover = &self.ground.cover;
        let held = |real: PathBuf| cover.store_for(&real).is_some();
        // Elsewhere — a temporary folder — it is no file known to be lost.
        if cover.stores().is_empty() || there.real().is_ok_and(held) {
            let going = self.going(there, "", Way::Whole)?;
            self.taken.borrow_mut().maybe.extend(going);
        }
        Ok(())
    }

    /// Whether what the text itself moves to where `target` lies can go too; `begins`: to a name in it that begins so.
    fn brought_there(&self, target: &Path, begins: &str, said: &Word) -> Result<(), String> {
        let mut followed = vec![false; self.moves.len()];
        self.brought(target, begins, said, &mut followed)
    }

    /// [`Self::brought_there`], each move followed once.
    fn brought(
        &self,
        target: &Path,
        begins: &str,
        said: &Word,
        followed: &mut [bool],
    ) -> Result<(), String> {
        if self.moves.is_empty() {
            return Ok(());
        }
        let at = settled(target).ok_or(UNCLEAR)?;
        let begins = crate::sandbox::folded(begins);
        for (nth, moved) in self.moves.iter().enumerate() {
            let related = moved.to.as_ref().is_none_or(|to| {
                let through = at != *to || said.glob || said.expands || said.text.ends_with('/');
                let below = to
                    .strip_prefix(&at)
                    .is_ok_and(|rest| rest.to_string_lossy().starts_with(&begins));
                (below || at.starts_with(to)) && (!moved.link || through)
            });
            if !related || followed[nth] {
                continue;
            }
            for from in moved.from.as_ref().ok_or(UNCLEAR)? {
                // Moved again, it lies where an earlier move brought it.
                let earlier = moved.folder.join(&from.text);
                if settled(&earlier).is_some_and(|earlier| earlier == at) {
                    continue;
                }
                followed[nth] = true;
                let (earlier, begins) = if from.expands {
                    for there in written::at_most(&moved.folder, from)? {
                        self.path(&there, &there.to_string_lossy(), Way::Whole)?;
                    }
                    let (dir, begins) = written::shown(from).ok_or(UNCLEAR)?;
                    (moved.folder.join(dir), begins)
                } else if from.glob {
                    for hit in matching(&moved.folder, &from.text)? {
                        self.path(&hit, &hit.to_string_lossy(), Way::Whole)?;
                    }
                    (earlier, "")
                } else {
                    self.path(&earlier, &from.text, Way::Whole)?;
                    (earlier, "")
                };
                self.brought(&earlier, begins, from, followed)?;
            }
        }
        Ok(())
    }

    /// Whether one path can go ([`Self::going`]); what of it no snapshot holds is taken in.
    fn path(&self, target: &Path, said: &str, way: Way) -> Result<(), String> {
        let going = self.going(target, said, way)?;
        self.taken.borrow_mut().aside.extend(going);
        Ok(())
    }

    /// What has to be set aside before one path goes: nothing where nothing lies there, for the session's own in a
    /// temporary folder, what a tool makes again and what the snapshot holds. An error where it cannot go.
    fn going(&self, target: &Path, said: &str, way: Way) -> Result<Vec<PathBuf>, String> {
        // The folder it lies in as it really is; the last step as it stands, since `rm` takes a link and not its
        // target.
        let target = &self.standing(target)?;
        let ends_in_name = matches!(target.components().next_back(), Some(Component::Normal(_)));
        let real = if ends_in_name && way != Way::Through {
            self.stored(target)
        } else {
            target.real()
        };
        let real = match real {
            Ok(real) => real,
            Err(err) if is_nowhere(&err) && !dangles(target) => return Ok(Vec::new()),
            Err(_) => return Err(unclear(target).into()),
        };
        let meta = std::fs::symlink_metadata(&real).map_err(|_| UNCLEAR)?;
        // `rm -r link/` empties what the link names.
        if meta.is_symlink() && said.ends_with('/') {
            return Err(unclear(target).into());
        }
        if way == Way::Files && meta.is_dir() {
            return Ok(Vec::new());
        }
        let kept = |shell: &std::sync::Arc<dyn crate::tools::Tool>| shell.keeps_from_readers(&real);
        if self.ground.reader.as_ref().is_some_and(kept) {
            return Ok(Vec::new());
        }
        let Some(store) = self.ground.cover.store_for(&real) else {
            // Where the run keeps no snapshots at all, a file made since the session began is taken for its own.
            let own = (in_temporary(&real) || self.ground.cover.is_none())
                && born(&real, &meta).is_some_and(|born| born >= self.ground.since);
            return if own || crate::sandbox::in_caches(&real) || in_git(&real, &meta) {
                Ok(Vec::new())
            } else {
                Err(not_back(&real, None))
            };
        };
        if real == store.work_tree() || in_store(&real, store) {
            return Err(not_back(&real, Some(store)));
        }
        let left = self.unrecorded(store, &real)?;
        let left = left
            .into_iter()
            .filter(|left| !self.rebuilt(&left.path, left.ignored, store));
        Ok(left.map(|left| left.path).collect())
    }

    /// One file named by itself in a build's output may be somebody's own (`rm out/notes.txt`): kept, but no reason to
    /// ask.
    fn named_alone(&self, there: &Path, way: Way) {
        let link = way != Way::Through && there.is_symlink();
        let real = there.real().ok();
        let real = real.filter(|real| !link && real.is_file());
        if let Some(real) = real
            && let Some(store) = self.ground.cover.store_for(&real)
            && !in_cache(&real, store)
            && self
                .unrecorded(store, &real)
                .is_ok_and(|left| !left.is_empty())
        {
            self.taken.borrow_mut().perhaps.insert(real);
        }
    }

    /// Where `folder` really lies, looked up once.
    fn real(&self, folder: &Path) -> std::io::Result<PathBuf> {
        let known = self.folders.borrow().get(folder).cloned();
        if let Some(real) = known {
            return Ok(real);
        }
        let real = folder.real()?;
        self.folders
            .borrow_mut()
            .insert(folder.to_path_buf(), real.clone());
        Ok(real)
    }

    /// [`standing`], each folder looked up once.
    fn standing(&self, path: &Path) -> Result<PathBuf, String> {
        // One that has a real place leads to no other machine.
        let known = path.parent().is_some_and(|dir| self.real(dir).is_ok());
        if known && !goes_up(path) {
            Ok(path.to_path_buf())
        } else {
            standing(path)
        }
    }

    /// [`as_stored`], each folder read once.
    fn stored(&self, path: &Path) -> std::io::Result<PathBuf> {
        std::fs::symlink_metadata(path)?;
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return as_stored(path);
        };
        let parent = self.real(parent)?;
        let known = self.names.borrow().get(&parent).cloned();
        let names = match known {
            Some(names) => names,
            None => {
                let entries = std::fs::read_dir(&parent)?.flatten();
                let names = Rc::new(
                    entries
                        .map(|entry| entry.file_name())
                        .collect::<HashSet<_>>(),
                );
                self.names
                    .borrow_mut()
                    .insert(parent.clone(), Rc::clone(&names));
                names
            }
        };
        if names.contains(name) {
            return Ok(parent.join(name));
        }
        as_stored(path)
    }

    fn rebuilt(&self, path: &Path, ignored: bool, store: &Store) -> bool {
        rebuilt(path, ignored, store, &self.builds)
    }

    /// What of `path` (as stored, in the folder of `store`) no snapshot holds.
    fn unrecorded(&self, store: &Store, path: &Path) -> Result<Vec<Unrecorded>, String> {
        let known = self.lists.borrow().get(store.work_tree()).cloned();
        let all = match known {
            Some(all) => all,
            None => {
                let mut all = store.unrecorded().map_err(|_| UNCLEAR)?;
                for left in &mut all {
                    // Git composes an accent the file system keeps apart, or the other way round.
                    if !left.path.as_os_str().is_ascii() {
                        left.path = self.stored(&left.path).map_err(|_| UNCLEAR)?;
                    }
                }
                all.sort_by(|one, other| one.path.cmp(&other.path));
                let all = Rc::new(all);
                self.lists
                    .borrow_mut()
                    .insert(store.work_tree().to_path_buf(), Rc::clone(&all));
                all
            }
        };
        // Sorted, what lies below a path stands behind it in one piece.
        let from = all.partition_point(|left| left.path.as_path() < path);
        let below = all[from..]
            .iter()
            .take_while(|left| left.path.starts_with(path))
            .cloned();
        // Inside a folder nothing of which is recorded, it is all of it that goes.
        let above = path.ancestors().skip(1).filter_map(|dir| {
            let at = all.binary_search_by(|left| left.path.as_path().cmp(dir));
            Some(Unrecorded {
                path: path.to_path_buf(),
                ignored: all[at.ok()?].ignored,
            })
        });
        Ok(below.chain(above).collect())
    }

    /// Whether nothing in the text changes a `.gitignore` before a `git clean` reads it (`git restore . && git clean
    /// -fd`, where the owner's line for `data/` is in no commit yet).
    fn ignores_stay(&self, tracked: &Tracked) -> bool {
        if self.seen.names_ignores {
            return false;
        }
        let mut changed = tracked.changed();
        let own_line = changed.any(|path| path.file_name().is_some_and(|name| name == IGNORES));
        self.seen.commands.iter().all(|words| {
            if words.iter().any(may_name_ignores) {
                return false;
            }
            if words
                .iter()
                .enumerate()
                .any(|(at, word)| base(&word.text) == "git" && !known_to_git(&texts(&words[at..])))
            {
                return false;
            }
            // Wherever it stands: behind `git -C sub` or a wrapper too.
            let sub = words
                .iter()
                .position(|word| BRINGS_OTHERS.contains(&word.text.as_str()));
            sub.is_none_or(|at| !own_line && puts_back(&words[at].text, &words[at + 1..]))
        })
    }

    /// `find <folders> -name <glob> … -delete` or `-exec rm …`: what its names match below its folders. `what`: what
    /// becomes of them.
    fn found(&self, args: &[Word], folder: &Path, what: Found) -> Result<(), String> {
        // What the shell puts into a test's value narrows it like any other.
        let of_a_test = |at: usize| {
            at.checked_sub(1).is_some_and(|before| {
                let test = args[before].text.as_str();
                ["-name", "-iname"].contains(&test) || FIND_VALUED.contains(&test)
            })
        };
        if (0..args.len()).any(|at| args[at].expands && !of_a_test(at)) {
            return Err(UNCLEAR.into());
        }
        let writes = what != Found::Taken;
        let roots = args
            .iter()
            .take_while(|word| !word.text.starts_with(['-', '(', '!']))
            .count();
        let here = [Word::plain(".")];
        let names = find_names(&args[roots..], what).ok_or(UNCLEAR)?;
        let tests = Tests(&args[roots..]);
        let (files_only, flat) = (tests.files_only(), tests.stay_at_top());
        let paths = tests.paths();
        for root in if roots == 0 {
            &here[..]
        } else {
            &args[..roots]
        } {
            if root.glob {
                return Err(UNCLEAR.into());
            }
            // What a move brought there is kept as moved, and only a deletion takes it for good.
            if !writes {
                self.brought_there(&folder.join(&root.text), "", root)?;
            }
            let root_at = standing(&folder.join(&root.text))?;
            let real = match root_at.real() {
                Ok(real) => real,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(_) => return Err(unclear(&root_at).into()),
            };
            let Some(store) = self.ground.cover.store_for(&real) else {
                self.path(&real, &root.text, Way::Whole)?;
                continue;
            };
            if in_store(&real, store) {
                return Err(not_back(&real, Some(store)));
            }
            let matches = |path: &Path| {
                if flat && (path.parent() != Some(&real) || is_dir(path)) {
                    return false;
                }
                path.strip_prefix(&real).is_ok_and(|below| {
                    let named = Path::new(&root.text).join(below);
                    paths.iter().all(|glob| glob.is_match(&named))
                        && names.as_ref().is_none_or(|names| {
                            below.components().any(|part| {
                                names.iter().any(|name| name.is_match(part.as_os_str()))
                            })
                        })
                })
            };
            let mut looked = MOST_IN_STORE;
            // No listing names the repository's own store, and `find` walks through it like any folder.
            let mut of_store = Vec::new();
            // `-not -path './.git/*'` leaves the folder itself in: no program writes it, and `-delete` takes no folder
            // that holds something.
            let whole = !tests.has("-delete") || tests.has("-exec") || tests.has_or();
            let left_out = flat
                || (writes || files_only || !whole) && tests.leave_out_git(&root.text)
                || tests.prune_git()
                || writes && args.iter().any(|word| word.text.contains(".git"));
            for own in STORES.iter().map(|name| real.join(name)) {
                if !left_out && std::fs::symlink_metadata(&own).is_ok() {
                    matched_and_lost(
                        &own,
                        false,
                        (store, &self.builds),
                        &matches,
                        &mut looked,
                        &mut of_store,
                    );
                }
            }
            if let Some(lost) = of_store.first() {
                return Err(not_back(lost, Some(store)));
            }
            if !writes && tests.only_empty_folders() {
                continue;
            }
            let mut lost = Vec::new();
            for left in self.unrecorded(store, &real)? {
                matched_and_lost(
                    &left.path,
                    left.ignored,
                    (store, &self.builds),
                    &matches,
                    &mut looked,
                    &mut lost,
                );
            }
            self.taken.borrow_mut().aside.extend(lost);
        }
        Ok(())
    }

    /// `git checkout <file>`, `git rm`, `git mv`: what of the files they name no snapshot holds, one too large for it.
    fn git_files(&self, args: &[Word], folder: &Path) {
        let mut folder = folder.to_path_buf();
        let mut rest = args;
        while let [option, to, more @ ..] = rest
            && option.text == "-C"
        {
            folder = folder.join(&to.text);
            rest = more;
        }
        let Some((sub, args)) = rest.split_first() else {
            return;
        };
        let has = |option: &str| args.iter().any(|word| word.text == option);
        match sub.text.as_str() {
            "mv" => {
                self.moved_away(args, &folder);
                self.copied(true, args, &folder);
            }
            "rm" if has("--cached") => {}
            // A new branch's name is no file's.
            "checkout" if has("-b") || has("-B") => {}
            "rm" | "checkout" => {
                for word in positional(args, &[]) {
                    match self.there(&word, &folder) {
                        Some(there) => there.iter().for_each(|there| self.may_write_at(there)),
                        None => self.anything(),
                    }
                }
            }
            _ => {}
        }
    }

    /// `git branch -D`: whether each branch's last commit is known elsewhere in the repository.
    fn branches(&self, args: &[Word], folder: &Path) -> Result<(), String> {
        for name in positional(args, &[]) {
            if name.glob || !tracked::branch_is_held(folder, &name.text) {
                return Err(format!(
                    "undo cannot bring back the branch {}",
                    super::named(&name.text)
                ));
            }
        }
        Ok(())
    }

    /// Git throwing changes away (`restore`, `checkout --`, `reset --hard`) or untracked files (`clean`): whether the
    /// snapshot holds every file it may touch.
    fn git(&self, args: &[Word], folder: &Path) -> Result<(), String> {
        if args.iter().any(|word| word.expands) {
            return Err(UNCLEAR.into());
        }
        let mut folder = folder.to_path_buf();
        let mut rest = args;
        // `git -C sub restore .`; any other option before the sub-command may name another repository.
        while let [option, to, more @ ..] = rest
            && option.text == "-C"
        {
            folder = folder.join(&to.text);
            rest = more;
        }
        let (sub, args) = rest.split_first().ok_or(UNCLEAR)?;
        if sub.text.starts_with('-') {
            return Err(UNCLEAR.into());
        }
        let folder = folder.real().map_err(|_| UNCLEAR)?;
        if sub.text == "branch" {
            return self.branches(args, &folder);
        }
        let store = self.ground.cover.store_for(&folder).ok_or(UNCLEAR)?;
        let tracked = Tracked::of(&folder).ok_or(UNCLEAR)?;
        // Of a repository that begins above the recorded folder only that much is written.
        let reach = if tracked.top.starts_with(store.work_tree()) {
            tracked.top.clone()
        } else {
            store.work_tree().to_path_buf()
        };
        self.brought_there(&reach, "", sub)?;
        let left = self.unrecorded(store, &reach)?;
        let lost: Vec<PathBuf> = if sub.text == "clean" {
            cleaned(args, &left, &tracked, store, self.ignores_stay(&tracked))?
        } else {
            // What git has as it stands is in its own objects.
            tracked
                .changed()
                .filter_map(|path| self.stored(&path).ok())
                .filter(|path| left.iter().any(|left| path.starts_with(&left.path)))
                .collect()
        };
        self.taken.borrow_mut().aside.extend(lost);
        Ok(())
    }
}

/// Git's commands that may put another commit's files into the folder, its `.gitignore` among them.
const BRINGS_OTHERS: [&str; 16] = [
    "switch",
    "checkout",
    "reset",
    "restore",
    "stash",
    "merge",
    "pull",
    "rebase",
    "revert",
    "cherry-pick",
    "apply",
    "am",
    "checkout-index",
    "read-tree",
    "sparse-checkout",
    "submodule",
];

/// Git's commands that leave the folder's files as they are, or only add to what the index holds. Not `rm` and `mv`:
/// they may take a `.gitignore` along, and what it kept would go with the next `git clean`.
const LEAVES_FILES: [&str; 30] = [
    "add",
    "blame",
    "branch",
    "cat-file",
    "check-ignore",
    "clean",
    "commit",
    "count-objects",
    "describe",
    "diff",
    "diff-index",
    "diff-tree",
    "fetch",
    "for-each-ref",
    "gc",
    "grep",
    "log",
    "ls-files",
    "ls-remote",
    "ls-tree",
    "merge-base",
    "push",
    "reflog",
    "remote",
    "rev-list",
    "rev-parse",
    "shortlog",
    "show",
    "status",
    "tag",
];

/// Whether `words`, from a `git` on, call one of git's commands Glut knows: another may be a name of the owner's for
/// anything (`git back`, an alias of `checkout -`).
fn known_to_git(words: &[String]) -> bool {
    let core = without_git_globals(words).unwrap_or_default();
    let sub = core.get(1).map(String::as_str);
    sub.is_none_or(|sub| LEAVES_FILES.contains(&sub) || BRINGS_OTHERS.contains(&sub))
}

/// The file whose lines keep what git passes over.
const IGNORES: &str = ".gitignore";

/// Whether the command may get a `.gitignore` by `word`: by its name, or by a pattern it fits.
fn may_name_ignores(word: &Word) -> bool {
    let text = word.text.to_lowercase();
    if text.contains(IGNORES) || word.expands && text.contains(".g") {
        return true;
    }
    let last = text.rsplit('/').next().unwrap_or_default();
    // The shell's `*` passes over a dotted name; one in quotes is git's or find's, whose does not.
    if word.glob && !last.starts_with('.') {
        return false;
    }
    last.contains(['*', '?', '[']) && glob(last, true).is_none_or(|glob| glob.is_match(IGNORES))
}

/// Whether git's command `sub` with `args` only puts back what the last commit or the index holds: by what is known to
/// do no more — `-` is another branch, `-sHEAD~1` another commit.
fn puts_back(sub: &str, args: &[Word]) -> bool {
    let known: &[&str] = match sub {
        "checkout" => &["-f", "--force", "-q", "--quiet", "--", "HEAD", ".", ":/"],
        "reset" => &[
            "--hard", "--mixed", "--soft", "--merge", "--keep", "-q", "--quiet", "--", "HEAD", ".",
            ":/",
        ],
        "restore" => &[
            "-S",
            "--staged",
            "-W",
            "--worktree",
            "-SW",
            "-WS",
            "-q",
            "--quiet",
            "--",
            ".",
            ":/",
        ],
        "stash" => &[
            "push",
            "save",
            "-u",
            "--include-untracked",
            "-k",
            "--keep-index",
            "-q",
            "--quiet",
            "--",
            ".",
            ":/",
        ],
        _ => return false,
    };
    args.iter()
        .all(|word| word.is_literal() && known.contains(&word.text.as_str()))
}

/// What `git clean` with `args` takes of what is `left` out of the snapshot; `ignores_stay`: what the `.gitignore`
/// files name now they will name then.
fn cleaned(
    args: &[Word],
    left: &[Unrecorded],
    tracked: &Tracked,
    store: &Store,
    ignores_stay: bool,
) -> Result<Vec<PathBuf>, String> {
    let plain = args.iter().all(|word| {
        !word.text.starts_with('-')
            || matches!(
                word.text.as_str(),
                "--" | "--force" | "--quiet" | "--dry-run"
            )
            || word.text.starts_with("--exclude=")
            || (!word.text.starts_with("--")
                && word.text[1..].chars().all(|c| "fdqnxXe".contains(c)))
    });
    if !plain {
        return Err(UNCLEAR.into());
    }
    // Asked for, it takes what is ignored too.
    let ignored = clustered(&texts(args), 'x') + clustered(&texts(args), 'X') > 0;
    let forced = args.iter().filter(|word| word.text == "--force").count();
    let twice = clustered(&texts(args), 'f') + forced > 1;
    let mut looked = MOST_LOOKED_AT;
    let builds = Builds::default();
    Ok(left
        .iter()
        .filter(|left| ignored || !(left.ignored && ignores_stay))
        .filter(|left| {
            !tracked.holds(&left.path) && !rebuilt(&left.path, left.ignored, store, &builds)
        })
        .filter(|left| twice || beside_repositories(&left.path, &mut looked).is_some())
        .flat_map(|left| {
            if twice {
                vec![left.path.clone()]
            } else {
                outside_repositories(&left.path)
            }
        })
        .collect())
}

/// `path`, or what lies in it beside the repositories a `git clean` passes over.
fn outside_repositories(path: &Path) -> Vec<PathBuf> {
    let mut left = MOST_LOOKED_AT;
    let entries = || std::fs::read_dir(path).into_iter().flatten().flatten();
    let holds_one = entries().any(|entry| {
        is_dir(&entry.path()) && beside_repositories(&entry.path(), &mut left).is_none()
    });
    if !holds_one {
        return vec![path.to_path_buf()];
    }
    entries()
        .map(|entry| entry.path())
        .filter(|entry| beside_repositories(entry, &mut left).is_some())
        .collect()
}

/// The first file at or below `path` that lies in no other repository: `git clean` passes over those unless it is told
/// twice. `path` itself where there is too much to look through.
fn beside_repositories(path: &Path, left: &mut usize) -> Option<PathBuf> {
    if !std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir()) {
        return Some(path.to_path_buf());
    }
    if std::fs::symlink_metadata(path.join(".git")).is_ok() {
        return None;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return Some(path.to_path_buf());
    };
    for entry in entries {
        match (left.checked_sub(1), entry) {
            (Some(rest), Ok(entry)) => {
                *left = rest;
                let deeper = beside_repositories(&entry.path(), left);
                if deeper.is_some() {
                    return deeper;
                }
            }
            _ => return Some(path.to_path_buf()),
        }
    }
    None
}

/// `path`, whose last step may be a link, as the file system itself writes it: APFS opens `DATA` and a composed `ä`
/// where `data` and a decomposed one lie, and git lists only those.
fn as_stored(path: &Path) -> std::io::Result<PathBuf> {
    let not_found = || std::io::Error::from(std::io::ErrorKind::NotFound);
    let number = |path: &Path| -> std::io::Result<_> {
        Ok(crate::folder::number(path, &std::fs::symlink_metadata(path)?)?.0)
    };
    let meant = number(path)?;
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(not_found());
    };
    let parent = parent.real()?;
    let mut others = Vec::new();
    for entry in std::fs::read_dir(&parent)? {
        let entry = entry?;
        if entry.file_name() == name {
            return Ok(parent.join(name));
        }
        if number(&entry.path()).is_ok_and(|other| other == meant) {
            others.push(entry.file_name());
        }
    }
    // Two names of one file: which of them is meant does not show.
    match others.as_slice() {
        [one] => Ok(parent.join(one)),
        _ => Err(std::io::Error::other("no single name")),
    }
}

/// Whether nothing lies at the path an error is about: it is not there, or a file stands where a folder would.
fn is_nowhere(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
    )
}

/// Whether `path` is a link that leads nowhere.
fn dangles(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_symlink())
}

/// The words that are no option, `--` and the values of `valued` options left out.
fn positional(args: &[Word], valued: &[&str]) -> Vec<Word> {
    let mut out = Vec::new();
    let (mut only_paths, mut skip) = (false, false);
    for word in args {
        if std::mem::take(&mut skip) {
            continue;
        }
        if only_paths || !word.text.starts_with('-') {
            out.push(word.clone());
        } else if word.text == "--" {
            only_paths = true;
        } else {
            skip = valued.contains(&word.text.as_str());
        }
    }
    out
}

/// The options of `rsync` that take a value of their own word, and those that take none.
const RSYNC_VALUED: [&str; 8] = [
    "--exclude",
    "--include",
    "--filter",
    "--exclude-from",
    "--include-from",
    "--rsh",
    "-f",
    "-e",
];
const RSYNC_BARE: &str = "avzrlptgoDhnuxcHAXSPiqWmkKLRbdyOJE";
const RSYNC_BARE_LONG: [&str; 24] = [
    "--archive",
    "--verbose",
    "--compress",
    "--recursive",
    "--links",
    "--perms",
    "--times",
    "--group",
    "--owner",
    "--human-readable",
    "--dry-run",
    "--update",
    "--checksum",
    "--progress",
    "--stats",
    "--quiet",
    "--partial",
    "--force",
    "--existing",
    "--ignore-existing",
    "--size-only",
    "--itemize-changes",
    "--copy-links",
    "--remove-source-files",
];

/// What `rsync` copies and to where, the last word; `None` where an option is not known, since its value would be
/// taken for a folder.
fn synced(args: &[Word]) -> Option<Vec<Word>> {
    let known = |option: &str| {
        RSYNC_VALUED.contains(&option)
            || RSYNC_BARE_LONG.contains(&option)
            || option == "--"
            || option.starts_with("--") && option.contains('=')
            || option.starts_with("--delete")
            || option.starts_with("--no-")
            || !option.starts_with("--") && option[1..].chars().all(|c| RSYNC_BARE.contains(c))
    };
    args.iter()
        .filter(|word| word.text.starts_with('-') && word.text.len() > 1)
        .all(|word| known(&word.text))
        .then(|| positional(args, &RSYNC_VALUED))
}

/// What the glob `word` matches in `folder` now; an error where that cannot be told.
fn matching(folder: &Path, word: &str) -> Result<Vec<PathBuf>, &'static str> {
    if word.contains(['(', '#', '^', '~']) || word.ends_with('/') && word.contains("**") {
        return Err(UNCLEAR);
    }
    // From the root, from a drive's, or from the folder.
    let (from, word) = match word.split_once('/') {
        Some((drive, rest)) if is_full(word) => (PathBuf::from(format!("{drive}/")), rest),
        _ if is_full(word) => return Err(UNCLEAR),
        _ => (folder.to_path_buf(), word),
    };
    let mut dirs = vec![from];
    let parts: Vec<&str> = word.split('/').filter(|part| !part.is_empty()).collect();
    let mut left = MOST_IN_STORE;
    for (at, part) in parts.iter().enumerate() {
        let last = at + 1 == parts.len();
        dirs = if *part == "**" {
            // zsh goes through every folder, bash through one: the more counts.
            let mut out = dirs.clone();
            for dir in &dirs {
                if leads_elsewhere(dir) {
                    return Err(FAR);
                }
                below(dir, last, &mut left, &mut out).ok_or(UNCLEAR)?;
            }
            out
        } else if part.contains(['*', '?', '[']) {
            let hits = glob(part, cfg!(windows)).ok_or(UNCLEAR)?;
            let mut out = Vec::new();
            for dir in &dirs {
                if leads_elsewhere(dir) {
                    return Err(FAR);
                }
                let dir = standing(dir).map_err(|_| UNCLEAR)?;
                let entries = match std::fs::read_dir(&dir) {
                    Ok(entries) => entries,
                    Err(err) if is_nowhere(&err) => continue,
                    Err(_) => return Err(UNCLEAR),
                };
                for entry in entries {
                    left = left.checked_sub(1).ok_or(UNCLEAR)?;
                    // A shell may be told to let `*` match a leading dot: then it counts here too.
                    let name = entry.map_err(|_| UNCLEAR)?.file_name();
                    if hits.is_match(&name) {
                        out.push(dir.join(name));
                    }
                }
            }
            out
        } else {
            dirs.iter().map(|dir| dir.join(part)).collect()
        };
    }
    Ok(dirs)
}

/// Every folder below `dir` into `out`, `files` too; no link is followed.
fn below(dir: &Path, files: bool, left: &mut usize, out: &mut Vec<PathBuf>) -> Option<()> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Some(());
    };
    for entry in entries {
        *left = left.checked_sub(1)?;
        let entry = entry.ok()?;
        let folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if folder || files {
            out.push(entry.path());
        }
        if folder {
            below(&entry.path(), files, left, out)?;
        }
    }
    Some(())
}

/// What `from`, copied to `there`, writes over: every file that is there already, handed to `over`.
fn merged(from: &Path, there: &Path, left: &mut usize, over: &impl Fn(&Path)) {
    if !is_dir(from) || !is_dir(there) {
        return over(there);
    }
    for entry in std::fs::read_dir(from).into_iter().flatten().flatten() {
        let Some(rest) = left.checked_sub(1) else {
            return;
        };
        *left = rest;
        merged(&entry.path(), &there.join(entry.file_name()), left, over);
    }
}

/// Whether the file at `path` stands in a repository as its index has it: git holds it.
fn in_git(path: &Path, meta: &std::fs::Metadata) -> bool {
    meta.is_file()
        && path
            .parent()
            .and_then(Tracked::of)
            .is_some_and(|known| known.holds(path) && !known.changed().any(|other| other == path))
}

/// How a card names what is lost.
fn not_back(path: &Path, store: Option<&Store>) -> String {
    let shown = store
        .and_then(|store| path.strip_prefix(store.work_tree()).ok())
        .filter(|below| !below.as_os_str().is_empty())
        .unwrap_or(path);
    format!(
        "undo cannot bring back {}",
        super::named(&crate::paths::text(shown))
    )
}

/// Whether `path` lies in a repository's own store below the recorded folder.
fn in_store(path: &Path, store: &Store) -> bool {
    path.strip_prefix(store.work_tree()).is_ok_and(|below| {
        below.components().any(|part| {
            STORES
                .iter()
                .chain(&[".hg"])
                .any(|name| part.as_os_str().eq_ignore_ascii_case(name))
        })
    })
}

/// Below a folder for temporary files, the ones every program shares.
fn in_temporary(path: &Path) -> bool {
    let shared = (!cfg!(windows)).then(|| PathBuf::from("/tmp"));
    shared
        .into_iter()
        .chain([std::env::temp_dir()])
        .filter_map(|folder| folder.real().ok())
        .any(|folder| path != folder && path.starts_with(&folder))
}

/// Folders only a tool fills, whatever lies beside them.
const CACHES: [&str; 24] = [
    "node_modules",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
    ".nox",
    ".eggs",
    ".next",
    ".nuxt",
    ".turbo",
    ".parcel-cache",
    ".svelte-kit",
    ".angular",
    ".astro",
    ".vite",
    ".nyc_output",
    ".gradle",
    ".dart_tool",
    "DerivedData",
    ".cache",
    ".terraform",
    ".expo",
    ".docusaurus",
];

/// Folders a build fills by custom: only where the project ignores them and is one that builds ([`BUILDS`]).
const OUTPUTS: [&str; 18] = [
    "target",
    "dist",
    "build",
    "out",
    "coverage",
    "htmlcov",
    ".build",
    "_site",
    "_build",
    ".output",
    "Pods",
    "cdk.out",
    "storybook-static",
    "playwright-report",
    "test-results",
    "cmake-build-debug",
    "cmake-build-release",
    "cmake-build-relwithdebinfo",
];

/// What no build makes again, written into a folder named like one's output: a trained model, a database.
const DATA: [&str; 22] = [
    "pt",
    "pth",
    "ckpt",
    "safetensors",
    "gguf",
    "onnx",
    "h5",
    "hdf5",
    "pkl",
    "npz",
    "parquet",
    "sqlite",
    "sqlite3",
    "db",
    // Written by hand, or by nobody a second time: a table, a key a release is signed with.
    "csv",
    "tsv",
    "xlsx",
    "jks",
    "keystore",
    "p12",
    "pfx",
    "pem",
];

/// What a project that builds something keeps beside its output.
const BUILDS: [&str; 18] = [
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "setup.py",
    "go.mod",
    "Package.swift",
    "CMakeLists.txt",
    "Makefile",
    "meson.build",
    "build.gradle",
    "build.gradle.kts",
    "pom.xml",
    "composer.json",
    "Gemfile",
    "mix.exs",
    "pubspec.yaml",
    "mkdocs.yml",
    "_config.yml",
];

/// Files only a tool writes.
const LEFTOVERS: [&str; 7] = [
    ".pyc",
    ".pyo",
    ".tsbuildinfo",
    ".DS_Store",
    ".eslintcache",
    ".egg-info",
    ".coverage",
];

/// How many entries of an unrecorded folder are looked at before it counts as lost.
const MOST_LOOKED_AT: usize = 2_000;
/// The same for what a `find` walks through, a repository's own store with its objects among it.
const MOST_IN_STORE: usize = 50_000;

/// Which folders are made again ([`is_rebuilt`]), by their path and whether the project ignores them, as found before.
type Builds = RefCell<HashMap<(PathBuf, bool), bool>>;

/// Whether what lies at `path` is made again by the project's own tools: it is a cache or a build's output, lies in
/// one, or is a folder holding nothing else.
fn rebuilt(path: &Path, ignored: bool, store: &Store, builds: &Builds) -> bool {
    let mut left = MOST_LOOKED_AT;
    let bare = || std::fs::read_dir(path).is_ok_and(|mut entries| entries.next().is_none());
    in_rebuilt(path, ignored, store, builds)
        // An empty folder holds nothing a tool made: somebody did.
        || only_rebuilt(path, ignored, store, builds, &mut left) && !bare()
}

fn in_rebuilt(path: &Path, ignored: bool, store: &Store, builds: &Builds) -> bool {
    is_leftover(path)
        || path
            .ancestors()
            .take_while(|dir| *dir != store.work_tree())
            .any(|dir| is_rebuilt(dir, ignored, builds))
}

fn is_leftover(path: &Path) -> bool {
    path.file_name().is_some_and(|name| {
        LEFTOVERS
            .iter()
            .any(|end| name.to_string_lossy().ends_with(end))
    })
}

/// Whether `path` lies in what only tools write, whatever the project calls its output.
fn in_cache(path: &Path, store: &Store) -> bool {
    is_leftover(path)
        || path
            .ancestors()
            .skip(1)
            .take_while(|dir| *dir != store.work_tree())
            .any(is_cache)
}

fn is_cache(dir: &Path) -> bool {
    dir.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| CACHES.contains(&name))
        || snapshot::is_tagged_cache(dir)
        || is_file(&dir.join("pyvenv.cfg"))
}

fn is_rebuilt(dir: &Path, ignored: bool, builds: &Builds) -> bool {
    let of = (dir.to_path_buf(), ignored);
    if let Some(known) = builds.borrow().get(&of) {
        return *known;
    }
    let output = || {
        let (Some(name), Some(parent)) =
            (dir.file_name().and_then(|name| name.to_str()), dir.parent())
        else {
            return false;
        };
        ignored
            && OUTPUTS.contains(&name)
            && BUILDS.iter().any(|file| is_file(&parent.join(file)))
            && !holds_data(dir, &mut MOST_LOOKED_AT.clone())
    };
    let is_dir = std::fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir());
    let made = is_dir && (is_cache(dir) || output());
    if is_dir {
        builds.borrow_mut().insert(of, made);
    }
    made
}

/// Whether a folder holds [`DATA`], as far as it is looked through.
fn holds_data(dir: &Path, left: &mut usize) -> bool {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .any(|entry| {
            let Some(rest) = left.checked_sub(1) else {
                return false;
            };
            *left = rest;
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                // What a cache inside it holds is the cache's.
                let named = entry.file_name();
                return !CACHES.iter().any(|cache| named == *cache) && holds_data(&path, left);
            }
            path.extension()
                .and_then(|end| end.to_str())
                .is_some_and(|end| DATA.contains(&end))
        })
}

/// Whether a folder nothing of which is recorded holds only what is made again.
fn only_rebuilt(
    dir: &Path,
    ignored: bool,
    store: &Store,
    builds: &Builds,
    left: &mut usize,
) -> bool {
    if in_store(dir, store) || !std::fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir()) {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries {
        let Some(rest) = left.checked_sub(1) else {
            return false;
        };
        *left = rest;
        let Ok(entry) = entry else {
            return false;
        };
        let path = entry.path();
        if !in_rebuilt(&path, ignored, store, builds)
            && !only_rebuilt(&path, ignored, store, builds, left)
        {
            return false;
        }
    }
    true
}

/// The names a `find` takes — `None` within: whatever is there, a branch of its test has none —; `None` where its words
/// say more than is read.
fn find_names(tests: &[Word], what: Found) -> Option<Option<Vec<GlobMatcher>>> {
    let mut names = Vec::new();
    let mut named = false;
    let mut all = false;
    let mut acts = what != Found::Written;
    // Where it says itself what it does, a branch that ends in `-prune` does nothing.
    let says = |word: &Word| {
        ["-print", "-print0", "-delete", "-exec", "-execdir"].contains(&word.text.as_str())
    };
    let says = tests.iter().any(says);
    let mut at = 0;
    while let Some(word) = tests.get(at) {
        let value = tests.get(at + 1);
        match word.text.as_str() {
            "-name" | "-iname" => {
                let value = value?;
                // Of what the shell puts in only the rest is known.
                let name = if value.expands {
                    let (begins, _) = value.text.split_once('$')?;
                    format!("{begins}*")
                } else {
                    value.text.clone()
                };
                names.push(glob(&name, word.text == "-iname")?);
                named = true;
                at += 2;
            }
            // A test less, never a file more — but only the one test after it.
            "-not" | "!" => match value?.text.as_str() {
                "-empty" => at += 2,
                "-name" | "-iname" => at += 3,
                test if FIND_VALUED.contains(&test) => at += 3,
                _ => return None,
            },
            "-regex" | "-iregex" => {
                let any_case = word.text == "-iregex";
                if let Some(ends) = value.and_then(endings) {
                    let globs = ends.iter().map(|end| glob(&format!("*.{end}"), any_case));
                    names.extend(globs.collect::<Option<Vec<_>>>()?);
                    named = true;
                }
                at += 2;
            }
            test if FIND_VALUED.contains(&test) => at += 2,
            "-o" | "-or" => {
                let pruned = says && at > 0 && tests[at - 1].text == "-prune";
                all |= !std::mem::take(&mut named) && !pruned;
                at += 1;
            }
            // Before a name was asked for, it takes whatever is there.
            "-delete" => {
                all |= !named;
                at += 1;
            }
            "-empty" | "-print" | "-print0" | "-depth" | "-prune" | "-xdev" | "-a" | "-and"
            | "(" | ")" => at += 1,
            "-exec" | "-execdir" => {
                let program = base(&value?.text);
                let ends = tests[at..]
                    .iter()
                    .position(|word| matches!(word.text.as_str(), ";" | "+"))?;
                let given = tests.get(at + 2..at + ends)?;
                at += ends + 1;
                if what != Found::Taken {
                    // One that only looks is a test like another.
                    let does = written::writes_each(program, given)?;
                    // Beside one that writes, which names come out behind it is not told.
                    if does && what == Found::Named {
                        return None;
                    }
                    acts |= does;
                    all |= does && !named;
                    continue;
                }
                all |= !named;
                // Only what was found, no path of its own.
                let own = given
                    .iter()
                    .any(|word| word.text != "{}" && !word.text.starts_with('-'));
                if own || !["rm", "rmdir", "unlink"].contains(&program) {
                    return None;
                }
            }
            _ => return None,
        }
    }
    // Behind a pipe it is the program there that acts.
    if !acts && tests.iter().any(|word| word.text.starts_with("-exec")) {
        return Some(Some(Vec::new()));
    }
    Some((named && !all).then_some(names))
}

/// What the names end in that a `-regex` of `find` fits: `.*\.csv`, `.*\.\(ts\|js\)`; `None` for any other.
fn endings(regex: &Word) -> Option<Vec<String>> {
    let text = regex.text.trim_end_matches('$');
    let (begins, ends) = text.rsplit_once("\\.").filter(|_| !regex.expands)?;
    let ends = ends.replace(['\\', '(', ')'], "");
    let ends: Vec<String> = ends.split('|').map(str::to_owned).collect();
    let plain = |end: &String| !end.is_empty() && end.chars().all(|c| c.is_ascii_alphanumeric());
    (!begins.contains(['|', '(']) && ends.iter().all(plain)).then_some(ends)
}

/// The tests of a `find`, the words behind its folders.
struct Tests<'a>(&'a [Word]);

impl Tests<'_> {
    fn has(&self, test: &str) -> bool {
        self.0.iter().any(|word| word.text == test)
    }

    /// Whether one branch of them may hold where another does not.
    fn has_or(&self) -> bool {
        self.has("-o") || self.has("-or")
    }

    /// What the path of everything it finds fits: `-path './data/*'`.
    fn paths(&self) -> Vec<GlobMatcher> {
        if self.has_or() {
            return Vec::new();
        }
        let of = |at: usize| self.0.get(at).map_or("", |word| word.text.as_str());
        (0..self.0.len())
            .filter(|at| ["-path", "-wholename", "-ipath"].contains(&of(*at)))
            .filter(|at| !["-not", "!"].contains(&of(at.wrapping_sub(1))))
            .filter(|at| self.0.get(at + 1).is_some_and(|value| !value.expands))
            .filter_map(|at| glob(of(at + 1), of(at) == "-ipath"))
            .collect()
    }

    /// Whether everything it finds passed `test` with `value`.
    fn holds(&self, test: &str, value: &str) -> bool {
        let given = |two: &[Word]| two[0].text == test && two[1].text == value;
        let at = self.0.windows(2).position(given);
        let plain = |at: usize| at == 0 || !["-not", "!"].contains(&self.0[at - 1].text.as_str());
        at.is_some_and(plain) && !self.has_or()
    }

    fn files_only(&self) -> bool {
        self.holds("-type", "f")
    }

    /// Files that lie right in its folders and none below: `-maxdepth 1 -type f`.
    fn stay_at_top(&self) -> bool {
        self.files_only() && self.holds("-maxdepth", "1")
    }

    /// Whether it deletes folders that hold nothing and no more.
    fn only_empty_folders(&self) -> bool {
        let empty = self.0.iter().position(|word| word.text == "-empty");
        let plain = |at: usize| at == 0 || !["-not", "!"].contains(&self.0[at - 1].text.as_str());
        empty.is_some_and(plain)
            && self.holds("-type", "d")
            && !self.has("-exec")
            && !self.has("-execdir")
    }

    /// Whether everything below what git keeps for itself in the folder `root` is left out: `-not -path './.git/*'`,
    /// `-not -path '*/.*'`.
    fn leave_out_git(&self, root: &str) -> bool {
        // A name no pattern spells: one that fits it fits any.
        let below = format!("{}/.git/\u{1}", root.trim_end_matches('/'));
        !self.has_or()
            && self.0.windows(3).any(|three| {
                let [not, path, of] = [0, 1, 2].map(|at| three[at].text.as_str());
                ["-not", "!"].contains(&not)
                    && ["-path", "-wholename", "-ipath"].contains(&path)
                    && of.ends_with('*')
                    && !of.contains(['?', '['])
                    && glob(of, false).is_some_and(|of| of.is_match(&below))
            })
    }

    /// Whether it goes past that folder: `-name .git -prune -o …`. Where it deletes, it goes into every folder first.
    fn prune_git(&self) -> bool {
        let into_all = self.has("-delete") || self.has("-depth") || self.has("-d");
        let says = self.has("-exec") || self.has("-print") || self.has("-print0");
        let mut leading = self.0.iter().skip_while(|word| word.text == "(");
        let four = [0; 4].map(|_| leading.next().map_or("", |word| word.text.as_str()));
        let of_git = matches!(
            four[..2],
            ["-name", ".git"] | ["-path", "./.git" | "*/.git"]
        );
        says && !into_all && of_git && four[2] == "-prune" && ["-o", "-or"].contains(&four[3])
    }
}

/// Tests of a `find` that take one value and only narrow what it finds.
const FIND_VALUED: [&str; 15] = [
    "-type",
    "-maxdepth",
    "-mindepth",
    "-mtime",
    "-mmin",
    "-ctime",
    "-atime",
    "-size",
    "-newer",
    "-path",
    "-ipath",
    "-wholename",
    "-regex",
    "-perm",
    "-user",
];

/// The unrecorded files at or below `path` that `matches` and no tool makes again.
fn matched_and_lost(
    path: &Path,
    ignored: bool,
    (store, builds): (&Store, &Builds),
    matches: &impl Fn(&Path) -> bool,
    left: &mut usize,
    out: &mut Vec<PathBuf>,
) {
    if in_rebuilt(path, ignored, store, builds) {
        return;
    }
    let is_dir = std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir());
    let entries = match is_dir.then(|| std::fs::read_dir(path)) {
        // A folder that matches goes whole.
        _ if matches(path) => return out.push(path.to_path_buf()),
        None => return,
        Some(Err(_)) => return out.push(path.to_path_buf()),
        Some(Ok(entries)) => entries,
    };
    for entry in entries {
        match (left.checked_sub(1), entry) {
            (Some(rest), Ok(entry)) => {
                *left = rest;
                matched_and_lost(&entry.path(), ignored, (store, builds), matches, left, out);
            }
            _ => return out.push(path.to_path_buf()),
        }
    }
}

/// When the file at `path` (no link followed) was made, `meta` its own; `None` where the system does not say.
pub(super) fn born(path: &std::path::Path, meta: &std::fs::Metadata) -> Option<SystemTime> {
    let born = meta.created().ok();
    // The standard library does not ask where Glut is linked against musl, as its Linux releases are.
    #[cfg(target_os = "linux")]
    let born = born.or_else(|| {
        use rustix::fs::{AtFlags, CWD, StatxFlags, statx};
        let seen = statx(CWD, path, AtFlags::SYMLINK_NOFOLLOW, StatxFlags::BTIME).ok()?;
        let said = StatxFlags::from_bits_retain(seen.stx_mask).contains(StatxFlags::BTIME);
        let since = std::time::Duration::new(
            u64::try_from(seen.stx_btime.tv_sec).ok()?,
            seen.stx_btime.tv_nsec,
        );
        said.then(|| SystemTime::UNIX_EPOCH.checked_add(since))
            .flatten()
    });
    #[cfg(not(target_os = "linux"))]
    let _ = path;
    born
}

#[cfg(test)]
mod tests {
    use super::super::seen;
    use super::*;
    use crate::paths;
    use crate::snapshot::Snapshots;

    fn weight(command: &str) -> Option<Weight> {
        let seen = seen::read(command);
        seen.commands.iter().find_map(|words| weigh(words))
    }

    #[test]
    fn only_what_leaves_the_folder_or_cannot_come_back_weighs_something() {
        for free in [
            "cargo test",
            "pkill -f vite",
            "killall node",
            "chmod -R u+x scripts",
            "git rebase main",
            "git rebase --continue",
            "git branch -d done",
            "git commit --amend -m x",
            "gh release list",
            "npm publish --dry-run",
            "cargo +nightly publish --dry-run --allow-dirty",
            "glut plugin list",
        ] {
            assert_eq!(weight(free), None, "{free}");
        }
        for asked in [
            "sudo make install",
            "git push origin main",
            "time git push",
            "cargo publish",
            "npm publish --dry-run false",
            "npm publish --dry-run --no-dry-run",
            "npm run publish --dry-run",
            "yarn publish --dry-run",
            "gh release create v1",
            "gh pr merge 3",
            "git stash drop",
            "git branch -M wip",
            "git tag -d v1",
            "git reflog expire --all",
            "git gc --prune=now",
            "git filter-branch --all",
            "git rebase --exec 'make' main",
            "diskutil eraseDisk x",
        ] {
            assert!(matches!(weight(asked), Some(Weight::Asks(_))), "{asked}");
        }
        for looked_at in [
            "rm -rf build",
            "nice rm -r build",
            "find . -name x -delete",
            "rsync -a --delete a/ b/",
            "git reset --hard",
            "git restore .",
            "git checkout -- a",
            "git clean -fd",
            "git branch -D wip",
            "truncate -s 0 a",
        ] {
            assert!(
                matches!(weight(looked_at), Some(Weight::Loses(_))),
                "{looked_at}"
            );
        }
        for single in ["rm notes.txt", "xargs rm", "cp a b", "tee x", "mv a b"] {
            assert!(matches!(weight(single), Some(Weight::Takes(_))), "{single}");
        }
        for never in ["launchctl load x", "crontab -e", "glut plugin add x/y"] {
            assert!(matches!(weight(never), Some(Weight::Never(_))), "{never}");
        }
    }

    #[test]
    fn a_repositorys_own_store_is_told_apart_from_a_word_that_names_it() {
        let touches = |command: &str| {
            seen::read(command)
                .commands
                .iter()
                .any(|words| touches_store(words))
        };
        for command in [
            "rm .git/index",
            "rm .git/index.lock .git/HEAD",
            "mv .git/index.lock x",
            "mv .git old",
            "cp x .git/hooks/pre-commit",
            "sudo rm -r sub/.GIT",
            "sed -i '' s/a/b/ .git/config",
            "rm -r .g*",
        ] {
            assert!(touches(command), "{command}");
        }
        let named = seen::read("dd if=x of=.git/index").commands;
        assert!(names_any_store(&named[0]));
        for command in [
            "git add .gitignore",
            "rsync -a --exclude .git a b",
            "tar czf x.tgz --exclude=.git .",
            "cp -r .git /tmp/x",
            "cargo build && cat .git/HEAD",
            "rm .gitignore",
            "rm *.txt",
            // Left by a git that was killed.
            "rm -f .git/index.lock",
        ] {
            assert!(!touches(command), "{command}");
        }
    }

    /// A project under git with a snapshot just taken.
    struct Project {
        dir: PathBuf,
        ground: Ground,
    }

    impl Project {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("glut-loss-{name}-{}", std::process::id()));
            crate::own::goes_with_the_test(&dir);
            let _ = std::fs::remove_dir_all(&dir);
            let write = |path: &str, text: &str| {
                let path = dir.join("work").join(path);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text).unwrap();
            };
            write(
                ".gitignore",
                "data/\ntarget/\ndist/\nbuild/\n*.log\n.env.local\n*.pyc\n",
            );
            write("Cargo.toml", "");
            write("src/a.rs", "a");
            write("src/deep/b.rs", "b");
            write("notes/new.md", "untracked");
            write("data/results.csv", "1");
            write("target/debug/x", "x");
            write("dist/app.js", "x");
            write("sub/build/kept", "no project builds here");
            write("sub/c.txt", "c");
            write("old/node_modules/p/index.js", "x");
            write("old/readme.txt", "old");
            write("src/a.pyc", "x");
            write("app.log", "log");
            write("vendor/lib/x.c", "x");
            let work = dir.join("work").real().unwrap();
            let git = |args: &[&str]| {
                let done = std::process::Command::new("git")
                    .arg("-C")
                    .arg(&work)
                    .args([
                        "-c",
                        "user.name=t",
                        "-c",
                        "user.email=t@t",
                        "-c",
                        "commit.gpgsign=false",
                    ])
                    .args(args)
                    .output()
                    .unwrap();
                assert!(done.status.success(), "{done:?}");
            };
            git(&["init", "-q"]);
            git(&["init", "-q", "vendor/lib"]);
            git(&[
                "add",
                ".gitignore",
                "Cargo.toml",
                "src/a.rs",
                "sub/c.txt",
                "old/readme.txt",
            ]);
            git(&["commit", "-qm", "x"]);
            let mut project = Project {
                dir,
                ground: Ground {
                    here: work,
                    cover: Cover::default(),
                    since: SystemTime::now(),
                    reader: None,
                },
            };
            project.snapshot();
            project
        }

        fn git(&self, args: &[&str]) {
            let done = std::process::Command::new("git")
                .arg("-C")
                .arg(&self.ground.here)
                .args(args)
                .output()
                .unwrap();
            assert!(done.status.success(), "{done:?}");
        }

        fn snapshot(&mut self) {
            let mut taken =
                Snapshots::open(&self.dir.join("store"), &self.ground.here, "run").unwrap();
            taken.take(1).unwrap();
            self.ground.cover = Cover::of([&taken]);
        }

        /// The first thing `command` takes that no snapshot holds, set aside or not.
        fn loses(&self, command: &str) -> Option<String> {
            let taken = taken(&seen::read(command), &[], &self.ground);
            let left = taken.aside.first().or(taken.maybe.first());
            let left = left.or(taken.likely.first()).or(taken.perhaps.first());
            taken.gone.or(left.map(|left| not_back(left, None)))
        }

        /// Everything `command` has kept, by its path in the project; `None` where it is asked about.
        fn keeps(&self, command: &str) -> Option<BTreeSet<String>> {
            let taken = taken(&seen::read(command), &[], &self.ground);
            if taken.gone.is_some() || self.asks(command).is_some() {
                return None;
            }
            let all = [taken.aside, taken.maybe, taken.likely, taken.perhaps];
            let below =
                |path: PathBuf| paths::text(path.strip_prefix(&self.ground.here).unwrap_or(&path));
            Some(all.into_iter().flatten().map(below).collect())
        }

        /// What is asked about.
        fn asks(&self, command: &str) -> Option<String> {
            first_loss(&seen::read(command), &[], &self.ground)
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn a_deletion_loses_only_what_neither_the_snapshot_nor_a_build_holds() {
        let project = Project::new("rm");
        for kept in [
            "rm -rf src",
            "rm -rf notes src/deep",
            "rm -rf target dist",
            "rm -rf ./target/debug",
            "rm -rf old",
            "rm -rf not-there && mkdir not-there",
            "cd src && rm -rf deep",
            "rm -rf src/*",
            "rm -rf src/*.pyc",
            "bash -c 'rm -rf src'",
            "for f in 1 2; do rm -rf target; done",
            "for p in web docs; do (cd $p && rm -rf dist); done",
            "if [ -d web ]; then (cd web; rm -rf dist); fi",
            "rm -rf \"${OUT_DIR_OF_NOTHING:-dist}\"",
            "OUT_OF_NOTHING=${OUT_OF_NOTHING:-dist}; rm -rf \"$OUT_OF_NOTHING\"",
            ": \"${OUT_OF_NOTHING:=dist}\"; rm -rf \"$OUT_OF_NOTHING\"",
            "rm -rf $(find . -name '*.pyc')",
            "rm -rf $(find old -name node_modules -type d | head -1)",
            "find . -type d -empty -not -path './.git/*' -delete",
            "rm -rf \"${TMPDIR:-/tmp}/not-there\"",
            "rsync -a --delete src/ notes/",
            "truncate -s 0 src/a.rs",
            "rm -rf ~/not-there/at/all",
            "rm -rf */deep **/*.pyc **/node_modules",
            "rm -rf {src,notes} \"$PWD/dist\"",
            "d=src/deep; rm -rf $d \"$d\"",
            "for d in src notes; do rm -rf \"$d\"; done",
            "tmp=$(mktemp -d); cp -r data \"$tmp\"; rm -rf \"$tmp\"",
            "tmp=$(mktemp -d); trap 'rm -rf \"$tmp\"' EXIT; cargo test",
            "time rm -rf target",
            "timeout 60 rm -rf target && nohup nice -n 5 rm -rf dist",
            "env RUST_LOG=x rm -rf target",
        ] {
            assert_eq!(project.loses(kept), None, "{kept}");
        }
        // Windows takes no `*` in a name, which says nothing of what lies there: asked about.
        let in_each = project.loses("for d in */; do (cd \"$d\" && rm -rf dist); done");
        assert_eq!(in_each.is_some(), cfg!(windows), "{in_each:?}");
        for (lost, names) in [
            ("rm -rf data", "data"),
            ("rm -rf data/results.csv", "data/results.csv"),
            ("rm -rf $(find . -name '*.csv')", "data/results.csv"),
            (
                "D_OF_NOTHING=${D_OF_NOTHING:-data}; rm -rf $D_OF_NOTHING",
                "data",
            ),
            (
                "for d in */; do (cd \"$d\" && rm -rf results.csv); done",
                if cfg!(windows) {
                    "does not show"
                } else {
                    "data/results.csv"
                },
            ),
            ("find . -type d -empty -delete", ".git"),
            ("find . -not -path './.git/*' -exec rm -rf {} +", ".git"),
            ("rm -rf target data", "data"),
            // Named like a build's output where nothing builds.
            ("rm -rf sub/build", "sub/build"),
            ("rm -rf sub", "sub/build"),
            ("rm -rf vendor", "vendor"),
            ("rm -rf .", ""),
            ("rm -rf .git", ".git"),
            ("rm -rf *.log", "app.log"),
            ("rm -rf ../work/data", "data"),
            ("rsync -a --delete src/ data/", "data"),
            ("dd if=/dev/zero of=app.log", "app.log"),
        ] {
            let said = project.loses(lost).unwrap_or_default();
            assert!(said.contains(names) && !said.is_empty(), "{lost}: {said}");
        }
        for unclear in [
            "rm -rf $DIR",
            "cd $X && rm -rf src",
            "mkdir -p q/r && cd q/* && rm -rf ../../data",
            "{ echo data; find src -name x; } | xargs rm -rf",
            "rm -rf $(echo data; find src -name x)",
            "rm -rf $(cat list.txt)",
            "rm -rf $(find . -name x)/src",
            "rm -rf $(find . -name x | sed s/x/src/)",
            "cd - && rm -rf src",
            "rm -rf (a|b)",
            "ls | xargs rm -rf",
            "env -C sub rm -rf x",
        ] {
            assert_eq!(
                project.loses(unclear).as_deref(),
                Some(UNCLEAR),
                "{unclear}"
            );
        }
    }

    #[test]
    fn what_changed_since_the_snapshot_is_not_held() {
        let mut project = Project::new("since");
        std::fs::write(project.ground.here.join("src/fresh.rs"), "new").unwrap();
        assert!(
            project
                .loses("rm -rf src")
                .unwrap()
                .contains("src/fresh.rs")
        );
        std::fs::remove_file(project.ground.here.join("src/fresh.rs")).unwrap();
        std::fs::write(project.ground.here.join("src/a.rs"), "changed since").unwrap();
        assert!(project.loses("rm -rf src").unwrap().contains("src/a.rs"));
        project.snapshot();
        project.ground.cover = Cover::default();
        assert!(
            project.loses("rm -rf src").is_some(),
            "no snapshot holds nothing"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_judged_by_where_it_lies_and_what_goes_through_it_by_where_it_leads() {
        let project = Project::new("link");
        let outside = project.dir.join("outside");
        std::fs::create_dir_all(outside.join("own")).unwrap();
        let mut project = project;
        project.ground.since = SystemTime::now() + std::time::Duration::from_secs(60);
        crate::own::link(&outside, project.ground.here.join("way")).unwrap();
        project.snapshot();
        assert_eq!(
            project.loses("rm -rf way"),
            None,
            "the link alone goes, recorded"
        );
        assert!(project.loses("rm -rf way/").is_some());
        let said = project.loses("rm -rf way/own").unwrap();
        assert!(said.contains("outside/own"), "{said}");
        // Older than the session, in a temporary folder: someone else's.
        project.ground.since = SystemTime::UNIX_EPOCH;
        assert_eq!(project.loses("rm -rf way/own"), None, "the session's own");
    }

    #[test]
    fn find_loses_only_what_its_names_match() {
        let project = Project::new("find");
        for kept in [
            "find . -name '*.pyc' -delete",
            "find . -name __pycache__ -type d -exec rm -rf {} +",
            "find src -type f -name '*.rs' -delete",
            "find . -name '*.pyc' ! -empty ! -name 'k*' -delete",
            "find . \\( -name '*.orig' -o -name '*.rej' \\) -delete",
        ] {
            assert_eq!(project.loses(kept), None, "{kept}");
        }
        for lost in [
            "find . -name '*.log' -delete",
            "find . -name '*.csv' -delete",
            "find . -type f -delete",
            "find . -name '*' -delete",
            "find . -name HEAD -delete",
            "find . -name '*.pyc' -o -type f -delete",
            "find . -name x -exec rm -rf data {} +",
            "find . -name '*.pyc' ! -empty -o -type f -delete",
            "find . -name '*.pyc' ! \\( -name x \\) -delete",
            "find \"$D\" -name '*.pyc' -delete",
        ] {
            assert!(project.loses(lost).is_some(), "{lost}");
        }
    }

    #[test]
    fn git_may_throw_away_what_the_snapshot_holds() {
        let mut project = Project::new("git");
        std::fs::write(project.ground.here.join("src/a.rs"), "edited").unwrap();
        project.snapshot();
        for kept in [
            "git restore .",
            "git checkout -- src/a.rs",
            "git reset --hard",
            "git reset --hard HEAD~1",
            "git clean -nfd",
            "git -C src restore .",
        ] {
            assert_eq!(project.loses(kept), None, "{kept}");
        }
        // A nested repository is in no snapshot; `clean` passes over it unless it is told twice.
        assert_eq!(project.loses("git clean -fd"), None);
        assert!(project.loses("git clean -ffd").unwrap().contains("vendor"));
        // A folder it makes look like one is passed over as git does; what lies beside one goes.
        std::fs::create_dir_all(project.ground.here.join("vendor/other")).unwrap();
        std::fs::write(project.ground.here.join("vendor/other/big.bin"), "x").unwrap();
        assert!(
            project
                .loses("git clean -fd")
                .unwrap()
                .contains("vendor/other")
        );
        std::fs::remove_dir_all(project.ground.here.join("vendor/other")).unwrap();
        // In a folder a command made look like a repository, nothing is asked of git and nothing taken for granted.
        let planted = project.dir.join("work/plain");
        std::fs::create_dir_all(planted.join("objects")).unwrap();
        for lost in [
            "git clean -fdx",
            "git clean -fdX",
            "git --git-dir=x restore .",
            "git -C $D restore .",
        ] {
            assert!(project.loses(lost).is_some(), "{lost}");
        }
        // Tracked although ignored: the snapshot leaves it out, and git holds it as it was added.
        project.git(&["add", "-f", "data/results.csv"]);
        let index = project.ground.here.join(".git/index");
        let later = SystemTime::now() + std::time::Duration::from_secs(5);
        crate::own::set_modified(&index, later).unwrap();
        assert_eq!(project.loses("git restore ."), None);
        std::fs::write(project.ground.here.join("data/results.csv"), "12").unwrap();
        for lost in ["git restore .", "git reset --hard", "git -C src checkout ."] {
            assert!(project.loses(lost).unwrap().contains("data"), "{lost}");
        }
    }

    #[test]
    fn a_branch_is_lost_only_where_nothing_else_knows_its_commits() {
        let project = Project::new("branch");
        let commit = |name: &str| {
            std::fs::write(project.ground.here.join("src/a.rs"), name).unwrap();
            project.git(&[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-qam",
                name,
            ]);
        };
        project.git(&["checkout", "-qb", "work"]);
        commit("one");
        project.git(&["checkout", "-q", "-"]);
        assert_eq!(
            project.asks("git branch -D work"),
            None,
            "checked out here once"
        );
        project.git(&["pack-refs", "--all"]);
        assert_eq!(project.asks("cd src && git branch -D work"), None);
        std::fs::write(project.ground.here.join(".git/logs/HEAD"), "").unwrap();
        let said = project.asks("git branch -D work").unwrap();
        assert!(said.ends_with("the branch work"), "{said}");
        project.git(&["tag", "kept", "work"]);
        project.git(&["pack-refs", "--all"]);
        assert_eq!(project.asks("git branch -D work"), None);
        for lost in [
            "git branch -D not-there",
            "git branch -D \"$B\"",
            "git branch -D work ../x",
        ] {
            assert!(project.asks(lost).is_some(), "{lost}");
        }
    }

    /// What a plain `rm` or a copy takes is found, too, and set aside; what cannot be is asked about.
    #[test]
    fn single_files_are_kept_where_no_snapshot_holds_them() {
        let project = Project::new("files");
        let here = project.ground.here.clone();
        std::fs::create_dir_all(here.join("from/deep")).unwrap();
        std::fs::create_dir_all(here.join("data/deep")).unwrap();
        for file in ["from/results.csv", "from/deep/x", "data/deep/x", "from/new"] {
            std::fs::write(here.join(file), "x").unwrap();
        }
        for (command, taken) in [
            ("rm data/*", "data/results.csv"),
            ("rm -f app.log", "app.log"),
            ("cp from/results.csv data", "data/results.csv"),
            ("cp from/results.csv data/", "data/results.csv"),
            ("cp -r from/ data", "data/deep/x"),
            ("cp -r from/. data", "data/deep/x"),
            ("mv from/r* data", "data/results.csv"),
            ("mv -t data from/results.csv", "data/results.csv"),
            ("install -m 644 x app.log", "app.log"),
            ("ln -sf x app.log", "app.log"),
            ("echo x >| app.log", "app.log"),
            ("make 2> app.log", "app.log"),
            ("make &> app.log", "app.log"),
            ("make | tee app.log", "app.log"),
            ("sed -i '' s/a/b/ app.log", "app.log"),
            ("perl -pi -e s/a/b/ app.log", "app.log"),
            ("while read f; do rm \"$f\"; done < list", "app.log"),
            ("echo x >> app.log", "app.log"),
            ("make &>> app.log", "app.log"),
            ("make | tee -a app.log", "app.log"),
            ("mv app.log data/", "app.log"),
        ] {
            let said = project.loses(command).unwrap_or_default();
            assert!(said.contains(taken), "{command}: {said}");
            assert_eq!(project.asks(command), None, "{command}");
        }
        for nothing in [
            "rm src/*",
            "rm data",
            "cp -n from/results.csv data",
            "cp from/new data",
            "cp data/results.csv src/",
            "sed s/a/b/ app.log",
            "ln -s x app.log",
            "make 2>&1 >&2",
            "echo x > src/a.rs",
        ] {
            assert_eq!(project.loses(nothing), None, "{nothing}");
        }
        for (command, taken) in [
            ("sed -i '' 's/1/9/' data/*.csv", "data/results.csv"),
            (
                "find data -name '*.csv' -exec sed -i '' 's/1/9/' {} +",
                "data/results.csv",
            ),
            (
                "for f in data/*.csv; do sort -u \"$f\" > src/s && mv src/s \"$f\"; done",
                "data/results.csv",
            ),
            (
                "for f in data/*.csv; do tr a b < \"$f\" > \"$f\"; done",
                "data/results.csv",
            ),
            ("cp src/a.rs \"data/$(basename x)\"", "data"),
            ("echo x > \"data/res$N.csv\"", "data/results.csv"),
            ("echo x > \"$OUT\"", "app.log"),
            (
                "curl -fsSLo data/results.csv https://example.org",
                "data/results.csv",
            ),
            (
                "cd data && curl -O https://example.org/a/results.csv?x=1",
                "data/results.csv",
            ),
            (
                "wget -O data/results.csv https://example.org",
                "data/results.csv",
            ),
            (
                "sort -o data/results.csv data/results.csv",
                "data/results.csv",
            ),
            ("gzip -f data/results.csv", "data/results.csv"),
            ("sqlite3 app.log 'delete from x'", "app.log"),
            ("rsync -a from/ data/", "data/deep/x"),
            ("tar -xzf a.tgz -C data", "data"),
            ("unzip -o a.zip -d data", "data"),
            ("unzip -o a.zip", "app.log"),
            ("tar xf a.tar", "app.log"),
            (
                "curl -O --output-dir data https://example.org/results.csv",
                "data/results.csv",
            ),
            ("gawk -i inplace '{print}' app.log", "app.log"),
            ("ruby -pi -e 'x' app.log", "app.log"),
            ("patch app.log fix.diff", "app.log"),
            ("rm -f dist/app.js", "dist/app.js"),
            ("echo x > dist/app.js", "dist/app.js"),
        ] {
            let said = project.loses(command).unwrap_or_default();
            assert!(said.contains(taken), "{command}: {said}");
            assert_eq!(project.asks(command), None, "{command}");
        }
        for nothing in [
            "sort data/results.csv",
            "tar -czf a.tgz data",
            "unzip -l a.zip",
            "ruby -Ilib run.rb app.log",
            "echo x > \"src/$N\"",
            "git ls-files | xargs sed -i '' s/a/b/",
            "sed -i '' \"s/$a/$b/\" src/a.rs",
            "find src -name '*.rs' -exec sed -i '' s/a/b/ {} +",
            "rm -f target/debug/x.rcgu.o",
        ] {
            assert_eq!(project.loses(nothing), None, "{nothing}");
        }
        let other = project.dir.join("elsewhere");
        std::fs::write(&other, "x").unwrap();
        let mut project = project;
        project.ground.since = SystemTime::now() + std::time::Duration::from_secs(60);
        let other = paths::text(&other);
        assert!(project.asks(&format!("rm {other}")).is_some());
    }

    /// A path whose end does not show takes no more than what begins like it, a value read in from elsewhere may be
    /// anything, and the way back from a folder leads where the text came from.
    #[test]
    fn what_a_word_may_name_is_bounded_by_what_shows_of_it() {
        let project = Project::new("bounded");
        let here = project.ground.here.clone();
        for file in ["dist/app-1/x", "dist/web-1/x", "data/run-1/x"] {
            let file = here.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "x").unwrap();
        }
        std::fs::write(here.join("data/two.csv"), "x").unwrap();
        for (command, taken) in [
            ("rm -rf data/run-$(date +%F)", Some("data/run-1")),
            ("rm -rf \"data/run-$N/x\"", Some("data/run-1")),
            ("rm -rf data/$N", Some("data")),
            ("rm -rf \"dist/app-$VERSION\" dist/web$X*", None),
            ("rm -rf \"$(git rev-parse --show-toplevel)/target\"", None),
            (
                "ROOT=$(git rev-parse --show-toplevel); rm -rf \"$ROOT/data\"",
                Some("data"),
            ),
            (
                "cd \"$(git rev-parse --show-toplevel)\"; rm -rf data",
                Some("data"),
            ),
            (
                "t=$(mktemp -d) && cd \"$t\" && make && cd - && rm -rf \"$t\"",
                None,
            ),
            ("pushd src && ls && popd && rm -rf target", None),
            ("d=x; . .venv/bin/activate; d=target; rm -rf \"$d\"", None),
            ("source ./config.sh; d=target; rm -rf \"$d\"", None),
        ] {
            let said = seen::read_in(command, Some(here.clone()));
            let gone = super::taken(&said, &[], &project.ground);
            assert_eq!(gone.gone, None, "{command}");
            let first = gone.aside.first().map(|path| paths::text(path));
            match taken {
                Some(taken) => assert!(first.unwrap().ends_with(taken), "{command}"),
                None => assert_eq!(first, None, "{command}"),
            }
        }
        for unclear in [
            "d=target; source ./config.sh; rm -rf \"$d\"",
            "d=target; eval d=data; rm -rf \"$d\"",
            "rm -rf ./$N",
            "rm -rf data/../$N",
            "rm -rf data/$N/../..",
            "rm -rf ..$N",
            "rm -rf ~/$N",
            "cd - && rm -rf target",
            "popd; rm -rf target",
            "cd ../x; rm -rf \"$(git rev-parse --show-toplevel)\"",
        ] {
            let said = seen::read_in(unclear, Some(here.clone()));
            let gone = super::taken(&said, &[], &project.ground).gone;
            assert!(gone.is_some(), "{unclear}");
        }
    }

    /// Which file of a folder goes does not show: all that lies there is kept, and nobody is asked.
    #[test]
    fn a_file_whose_name_does_not_show_is_kept_with_its_folder() {
        let project = Project::new("nameless");
        for command in [
            "rm -f \"data/$X\"",
            "rm -f data/$(ls -t data | tail -1)",
            "for f in $(ls data); do rm -f \"data/$f\"; done",
            "while read f; do rm \"data/$f\"; done < old.txt",
            "ls -t data | tail -n +5 | while read f; do rm -- \"data/$f\"; done",
            "unlink \"data/$X\"",
            "rm -f \"data/res$N\" \"da$X\"",
        ] {
            let kept = project.keeps(command).expect(command);
            assert!(
                kept.iter().any(|kept| kept.starts_with("data")),
                "{command}: {kept:?}"
            );
        }
        for nothing in ["rm -f \"src/$X\"", "rm -f \"/tmp/$X\"", "rm -f \"dist/$X\""] {
            assert_eq!(
                project.keeps(nothing).unwrap(),
                BTreeSet::new(),
                "{nothing}"
            );
        }
        assert!(project.asks("rm -f \".git/$X\"").is_some());
    }

    /// What is moved to a name that does not show goes with whatever is deleted there.
    #[test]
    fn what_goes_under_a_name_made_up_on_the_way_is_kept() {
        let project = Project::new("made-up");
        for command in [
            "mv data /tmp/x-$$ && rm -rf /tmp/x-$$",
            "mv data \"old-$(date +%F)\" && rm -rf \"old-$(date +%F)\"",
            "mv app.log \"app.log.$$\" && rm -f \"app.log.$$\"",
            "mkdir \"x-$$\" && mv data \"x-$$/\" && rm -rf \"x-$$\"",
            "mv data old1 && rm -rf old*",
            "mv data a; mv a \"b-$$\"; rm -rf \"b-$$\"",
            "ln -s data l && rm -rf \"l/$X\"",
        ] {
            let taken = taken(&seen::read(command), &[], &project.ground);
            assert_eq!(taken.gone, None, "{command}");
            let own = |path: &PathBuf| {
                path.ends_with("data") || path.ends_with("results.csv") || path.ends_with("app.log")
            };
            assert!(taken.aside.iter().any(own), "{command}: {taken:?}");
        }
        // Elsewhere, or by another beginning.
        for command in [
            "mv data old && rm -rf \"x-$$\"",
            "mv data old && rm -rf new*",
            "mv data elsewhere && rm -rf target",
            "mv data old && rm -rf \"dist/$X\"",
        ] {
            let taken = taken(&seen::read(command), &[], &project.ground);
            assert!(
                taken.gone.is_none() && taken.aside.is_empty(),
                "{command}: {taken:?}"
            );
        }
        for unclear in [
            "mv $X old && rm -rf old",
            "mv $X \"old-$$\" && rm -rf \"old-$$\"",
        ] {
            assert!(project.asks(unclear).is_some(), "{unclear}");
        }
    }

    /// Search and replace, the way it is mostly done: the names come from a pipe.
    #[test]
    fn what_xargs_is_handed_is_kept_before_it_is_written_over() {
        let project = Project::new("handed");
        std::fs::remove_dir_all(project.ground.here.join("vendor")).unwrap();
        for (command, all) in [
            ("grep -rl 1 . | xargs sed -i '' s/1/9/", true),
            ("grep -rl 1 ./ | xargs sed -i '' s/1/9/", true),
            ("grep -rl 1 \"$PWD\" | xargs sed -i '' s/1/9/", true),
            ("grep -rl 1 | xargs sed -i '' s/1/9/", true),
            ("rg -l 1 | xargs sed -i '' s/1/9/", true),
            ("rg -l 1 -g '*.csv' | xargs sed -i '' s/1/9/", true),
            (
                "grep -rl --include='*.csv' 1 . | xargs sed -i '' s/1/9/",
                true,
            ),
            ("grep -rl 1 . | grep -v raw | xargs sed -i '' s/1/9/", true),
            (
                "grep -rl 1 . | sort | uniq | head -5 | xargs sed -i '' s/1/9/",
                true,
            ),
            ("cat list.txt | xargs sed -i '' s/1/9/", true),
            ("xargs sed -i '' s/1/9/ < list.txt", true),
            (
                "find . -type f | grep -v '^./.git/' | xargs sed -i '' s/1/9/",
                true,
            ),
            (
                "grep -rl 1 . | xargs -I{} sh -c \"sed -i '' s/1/9/ {}\"",
                true,
            ),
            ("grep -rl 1 data | xargs sed -i '' s/1/9/", false),
            ("grep -rl 1 data | sort -u | xargs sed -i '' s/1/9/", false),
            ("grep -rlZ 1 data | xargs -0 perl -pi -e s/1/9/", false),
            ("find data -name '*.csv' | xargs perl -pi -e s/1/9/", false),
            (
                "find . -type f -name '*.csv' | sort | xargs sed -i '' s/1/9/",
                false,
            ),
            (
                "find . -name '*.csv' -print0 | xargs -0 -I{} cp notes.txt {}",
                false,
            ),
            ("find . -name '*.csv' | xargs -I % cp notes.txt %", false),
            ("find . -name '*.csv' | xargs -0I {} cp notes.txt {}", false),
            ("find . -name '*.csv' | xargs -I{} mv {} src/", false),
            ("find . -name '*.csv' | xargs mv -t src", false),
            ("find . -name '*.csv' | xargs gzip", false),
            ("ls data/*.csv | xargs -n1 sqlite3", false),
            ("find . -name '*.csv' | xargs truncate -s 0", false),
            ("find . -name '*.csv' | head -3 | xargs rm", false),
            (
                "for d in data src; do find $d -name '*.csv' | xargs rm -f; done",
                false,
            ),
            ("find data -name '*.csv' -exec truncate -s 0 {} \\;", false),
            (
                "find data -name '*.csv' -exec dd if=/dev/null of={} \\;",
                false,
            ),
            (
                "find data -name '*.csv' -exec sh -c 'echo x > \"$1\"' _ {} \\;",
                false,
            ),
            (
                "find data -name '*.csv' -exec grep -q 1 {} \\; -exec sed -i '' s/1/9/ {} +",
                false,
            ),
        ] {
            let kept = project.keeps(command).expect(command);
            let data = kept.iter().any(|kept| kept.starts_with("data"));
            assert!(data, "{command}: {kept:?}");
            assert_eq!(kept.contains("app.log"), all, "{command}: {kept:?}");
        }
        for nothing in [
            "find data -name '*.csv' | xargs cat",
            "find data -name '*.csv' | xargs -I{} cp {} src/",
            "find data -name '*.csv' | xargs cp -t src",
            "find data -name '*.csv' -exec sh -c 'wc -l \"$1\" > /dev/null' _ {} \\;",
            "find . -type f -exec sed -n 1p {} \\;",
            "find . -type f -exec cp {} /tmp \\;",
            "find . -type f -exec dd if={} of=/dev/null \\;",
            "find . -name '*.csv' -exec tar czf x.tgz {} +",
            "git ls-files | xargs sed -i '' s/a/b/",
            "git grep -l a | xargs sed -i '' s/a/b/",
            "git diff --name-only | grep rs | xargs perl -pi -e s/a/b/",
            "find src -name '*.rs' | xargs sed -i '' s/a/b/",
        ] {
            assert_eq!(
                project.keeps(nothing).unwrap(),
                BTreeSet::new(),
                "{nothing}"
            );
        }
        // As behind `-exec`: with every file go those git keeps for itself.
        let asked = project.asks("find . -type f | xargs sed -i '' s/1/9/");
        assert!(asked.unwrap().contains(".git"));
        assert!(
            project
                .asks("find . -type f -name '*' | xargs rm -rf data")
                .is_some()
        );
    }

    /// A shell in between reads a script `xargs` has put the names into: what they are does not stand in it.
    #[test]
    fn a_script_behind_xargs_takes_what_it_is_handed() {
        let project = Project::new("script");
        std::fs::remove_dir_all(project.ground.here.join("vendor")).unwrap();
        for command in [
            "ls data | xargs -I{} sh -c 'rm data/{}'",
            "ls data | xargs -I{} sh -c 'rm -r data/{}'",
            "ls data | xargs -I{} bash -c \"rm -f 'data/{}'\"",
            "ls data | xargs -I % sh -c 'f=\"data/%\"; rm \"$f\"'",
            "ls data | xargs -0I {} sh -c 'rm data/{}'",
            "ls data | xargs -I{} sh -c 'echo x > data/{}'",
            "find data -name '*.csv' | xargs -I{} sh -c 'cp {} src/ && rm {}'",
            "find data -name '*.csv' | xargs -n1 sh -c 'rm \"$1\"' _",
            "find data -name '*.csv' | xargs sh -c 'for f in \"$@\"; do rm \"$f\"; done' _",
            "ls data/*.csv | xargs -I % sh -c 'sort % > %.s && mv %.s %'",
            "ls data/*.csv | xargs -I % sh -c 'sort % -o %'",
            "F=data/results.csv; bash -c \"echo x > $F\"",
            "for f in data/*.csv; do bash -c \"sed -i '' s/1/9/ $f\"; done",
            "find . -type f -exec grep -l 1 {} + | grep csv | xargs sed -i '' s/1/9/",
            "find data -type f -exec grep -l 1 {} \\; | xargs sed -i '' s/1/9/",
        ] {
            let kept = project.keeps(command).expect(command);
            let data = kept.iter().any(|kept| kept.starts_with("data"));
            assert!(data, "{command}: {kept:?}");
        }
        for asked in [
            "find data -mindepth 1 -type d | xargs -I{} sh -c 'tar czf {}.tgz {} && rm -r {}'",
            "find . -type f | xargs -I{} sh -c 'rm {}'",
            "find . -type f | xargs -I{} sh -c 'sort {} -o {}'",
            "find . -type f | xargs -n1 sh -c 'echo x > \"$0\"'",
            "find . -type f -exec grep -l 1 {} + | xargs sed -i '' s/1/9/",
        ] {
            assert!(project.asks(asked).is_some(), "{asked}");
        }
        for nothing in [
            "ls data | xargs -I{} sh -c 'wc -l data/{}'",
            "find . -type f | xargs -I{} sh -c 'grep -c x {} > /dev/null'",
            "find . -type f | xargs -I{} sh -c 'cp {} src/'",
            "find src -name '*.rs' | xargs -I{} sh -c 'sort {}'",
        ] {
            assert_eq!(project.keeps(nothing), Some(BTreeSet::new()), "{nothing}");
        }
    }

    /// An archive that is there already is written anew.
    #[test]
    fn an_archive_made_anew_is_kept_first() {
        let project = Project::new("archive");
        std::fs::write(project.ground.here.join("data/old.tgz"), "x").unwrap();
        for command in [
            "tar czf data/old.tgz src",
            "tar -czf data/old.tgz src",
            "tar -c -z --file=data/old.tgz src",
            "zip -r data/old.tgz src",
        ] {
            assert_eq!(
                project.keeps(command),
                Some(BTreeSet::from(["data/old.tgz".to_owned()])),
                "{command}"
            );
        }
        for nothing in [
            "tar tzf data/old.tgz",
            "tar -tzf data/old.tgz",
            "tar czf new.tgz data",
            "tar cz src",
        ] {
            assert_eq!(project.keeps(nothing), Some(BTreeSet::new()), "{nothing}");
        }
    }

    /// Behind a `cd` nobody can follow, what a command writes over may be any file; a path from the root is itself.
    #[test]
    fn what_is_written_in_an_unknown_folder_is_kept_as_well() {
        let project = Project::new("nowhere");
        let whole = paths::text(&project.ground.here.join("data/results.csv"));
        for command in [
            format!("cd \"$D\"; echo x > {whole}"),
            format!("cd \"$D\"; echo x >> {whole}"),
            "cd \"$D\"; echo x > results.csv".to_owned(),
            "cd \"$D\"; sed -i '' s/1/9/ results.csv".to_owned(),
            "cd \"$D\"; cp a.csv results.csv".to_owned(),
            "cd \"$D\"; ls | xargs -I{} sh -c 'sort {} -o {}'".to_owned(),
        ] {
            let kept = project.keeps(&command).expect(&command);
            let data = kept.iter().any(|kept| kept.starts_with("data"));
            assert!(data, "{command}: {kept:?}");
        }
        for nothing in [
            "cd \"$D\"; make > /dev/null 2>&1",
            "cd \"$D\"; sed -n 1p results.csv",
            "cd \"$D\"; tar czf - . | wc -c",
        ] {
            assert_eq!(project.keeps(nothing), Some(BTreeSet::new()), "{nothing}");
        }
        // Blanks alone take a word away, never the command.
        assert!(project.asks("e=' '; rm -rf $e data").is_some());
        // No program at all: nothing it could do.
        for odd in ["find . -exec \\; -delete", "find . -exec + -delete"] {
            assert!(project.asks(odd).is_some(), "{odd}");
        }
    }

    /// What git knows stands in a snapshot, but for what is too large for one.
    #[test]
    fn a_large_file_git_knows_is_kept_as_well() {
        let mut project = Project::new("large");
        let large = "x".repeat(usize::try_from(snapshot::MAX_FILE_BYTES).unwrap() + 1);
        std::fs::write(project.ground.here.join("src/large.json"), &large).unwrap();
        project.git(&["add", "src/large.json"]);
        project.snapshot();
        for command in [
            "git ls-files | xargs sed -i '' s/x/y/",
            "git grep -l x | xargs sed -i '' s/x/y/",
            "git checkout src/large.json",
            "git checkout main src",
            "git -C src checkout large.json",
            "git rm -f src/large.json",
            "git rm -rf src",
            "git mv src/large.json notes/",
            "git mv -f src/a.rs src/large.json",
            "sed -i '' s/x/y/ src/large.json",
        ] {
            let kept = project.keeps(command).expect(command);
            let named = ["src/large.json", "src"].map(|path| kept.contains(path));
            assert!(named.contains(&true), "{command}: {kept:?}");
        }
        for nothing in [
            "git checkout main",
            "git checkout -b src",
            "git rm --cached src/large.json",
            "git mv src/a.rs src/c.rs",
            "git log -- src/large.json",
        ] {
            assert_eq!(project.keeps(nothing), Some(BTreeSet::new()), "{nothing}");
        }
    }

    /// Only a `find` that may reach what git keeps for itself is asked about.
    #[test]
    fn a_find_that_stays_out_of_git_takes_no_question() {
        let project = Project::new("tests");
        for (command, kept) in [
            ("find . -maxdepth 1 -type f -delete", "app.log"),
            ("find . -maxdepth 1 -type f -exec rm {} +", "app.log"),
            (
                "find . -maxdepth 1 -type f -exec sed -i '' s/1/9/ {} +",
                "app.log",
            ),
            (
                "find . -maxdepth 1 -type f | xargs sed -i '' s/1/9/",
                "app.log",
            ),
            (
                "find . -type f -not -path '*/.*' -name '*.log' -delete",
                "app.log",
            ),
            ("find data -name \"$X\" -delete", "data/results.csv"),
            (
                "find . -path './data/*' -type f -delete",
                "data/results.csv",
            ),
            (
                "find . -path './data/*' -type f | xargs sed -i '' s/1/9/",
                "data/results.csv",
            ),
            (
                "find ./ -wholename './data/*.csv' -exec sed -i '' s/1/9/ {} +",
                "data/results.csv",
            ),
            (
                "find . -regex '.*\\.csv' -exec sed -i '' s/1/9/ {} +",
                "data/results.csv",
            ),
            (
                "find . -regex '.*\\.\\(csv\\|ts\\)' | xargs sed -i '' s/1/9/",
                "data/results.csv",
            ),
            (
                "find data -name \"res$X\" -mtime +$DAYS -delete",
                "data/results.csv",
            ),
        ] {
            let all = project.keeps(command).expect(command);
            assert_eq!(all, BTreeSet::from([kept.to_owned()]), "{command}");
        }
        std::fs::remove_dir_all(project.ground.here.join("vendor")).unwrap();
        for command in [
            "find . -type f -not -path '*/.*' | xargs sed -i '' s/1/9/",
            "find . -type f -not -path './.git/*' -exec rm {} +",
            "find . -type f -not -path '*/.git/*' | xargs rm",
            "find ./ -type f ! -path './.git/*' | xargs sed -i '' s/1/9/",
            "find . -name .git -prune -o -type f -exec rm {} +",
            "find . -path ./target -prune -o -name '*.csv' -print | xargs sed -i '' s/1/9/",
            "find . -path ./target -prune -o -name '*.csv' -exec sed -i '' s/1/9/ {} +",
        ] {
            let kept = project.keeps(command).expect(command);
            let data = kept.iter().any(|kept| kept.starts_with("data"));
            assert!(data, "{command}: {kept:?}");
        }
        for asked in [
            "find . -maxdepth 1 -exec rm -rf {} +",
            "find . -maxdepth 2 -type f -delete",
            "find . -maxdepth 1 -type f -o -type f -delete",
            "find . -type f -not -path './src/*' -delete",
            "find . -type f -not -path './.git/h*' -delete",
            "find . -type f -path './.git/*' -delete",
            "find . -type f -path '*/HEAD' -delete",
            "find . -type f -path './data/*' -o -type f -delete",
            "find . -type f -regex '.*' -delete",
            "find . -type f -regex '.*a\\|.*\\.csv' -delete",
            "find . -name .git -prune -o -type f -delete",
            "find . -name .git -o -type f -exec rm {} +",
            "find . -path ./target -prune -o -type f -print | xargs sed -i '' s/1/9/",
            "find . -path ./target -prune -o -type f -exec rm {} +",
            "find . -name \"$X\" -delete",
            "find $X -name '*.csv' -delete",
        ] {
            assert!(project.asks(asked).is_some(), "{asked}");
        }
    }

    /// Moved to a name an undo takes away, a file would be nowhere: its place is kept, whatever becomes of it.
    #[test]
    fn what_a_move_takes_from_its_place_is_kept() {
        let project = Project::new("moved");
        for (command, moved) in [
            ("mv app.log app.log.bak", "app.log"),
            ("mv data old_data && mkdir data", "data"),
            ("mv -n app.log other", "app.log"),
            ("mv *.log src/", "app.log"),
            ("mv -t src app.log", "app.log"),
            ("mv \"data/$X\" src/", "data"),
        ] {
            let kept = project.keeps(command).expect(command);
            assert!(kept.contains(moved), "{command}: {kept:?}");
        }
        for nothing in ["mv src/a.rs src/b.rs", "mv dist out", "cp app.log src/"] {
            assert_eq!(
                project.keeps(nothing).unwrap(),
                BTreeSet::new(),
                "{nothing}"
            );
        }
    }

    /// `sed` over every file of a folder goes through git's own as well, which nothing brings back.
    #[test]
    fn writing_over_every_file_found_is_asked_about_where_git_keeps_its_own() {
        let project = Project::new("every");
        let every = "find . -type f -exec sed -i '' s/a/b/ {} +";
        assert!(project.asks(every).unwrap().contains(".git"));
        std::fs::remove_dir_all(project.ground.here.join("vendor")).unwrap();
        let but = "find . -type f -not -path './.git/*' -exec sed -i '' s/a/b/ {} +";
        assert_eq!(project.asks(but), None);
        assert_eq!(
            project.asks("find . -name '*.md' -exec sed -i '' s/a/b/ {} +"),
            None
        );
    }

    /// Thousands of names in one folder are looked up in one reading of it.
    #[test]
    fn many_hits_in_one_folder_take_no_long_look() {
        let project = Project::new("many");
        for at in 0..6_000 {
            std::fs::write(project.ground.here.join(format!("data/f{at}")), "").unwrap();
        }
        let began = std::time::Instant::now();
        assert!(project.loses("rm -f data/f*").is_some());
        let took = began.elapsed();
        assert!(took < std::time::Duration::from_secs(8), "{took:?}");
    }

    /// The file tools name what they write over: what no snapshot holds is kept, the rest is in the snapshot.
    #[test]
    fn what_an_edit_writes_over_is_kept() {
        let project = Project::new("edit");
        let here = &project.ground.here;
        std::fs::write(here.join(".env.local"), "KEY=1").unwrap();
        let named = [".env.local", "data/results.csv", "src/a.rs", "not/there"];
        let paths: Vec<PathBuf> = named.iter().map(|path| here.join(path)).collect();
        assert_eq!(first_edited(&paths, project.ground.cover.clone()), None);
        let aside = std::fs::read_dir(project.dir.join("store"))
            .unwrap()
            .flatten()
            .find_map(|store| {
                let aside = store.path().join("aside/run/1");
                aside.is_dir().then_some(aside)
            })
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(aside.join(".env.local")).unwrap(),
            "KEY=1"
        );
        assert!(aside.join("data/results.csv").is_file());
        assert!(!aside.join("src").exists(), "the snapshot holds it");
    }

    /// A folder named like a build's output that holds a model or a database is no build's alone.
    #[test]
    fn a_trained_model_is_no_builds_output() {
        let project = Project::new("model");
        assert_eq!(project.loses("rm -rf dist"), None);
        std::fs::create_dir_all(project.ground.here.join("dist/run1")).unwrap();
        std::fs::write(project.ground.here.join("dist/run1/best.pt"), "x").unwrap();
        assert!(project.loses("rm -rf dist").unwrap().contains("dist"));
        assert_eq!(project.asks("rm -rf dist"), None, "set aside");
    }

    /// `git clean` reads the ignore rules as they are when it runs, not as they were when Glut looked.
    #[test]
    fn a_clean_after_the_ignore_rules_moved_takes_what_they_kept() {
        let mut project = Project::new("ignores");
        for kept in [
            "git restore . && git clean -fd",
            "git reset --hard && git clean -fd",
            "git reset --hard HEAD; git clean -fd",
            "git stash && git clean -fd",
            "git stash push -u && git clean -fd",
            "git restore --staged --worktree . && git clean -fd",
            "cargo build > log.txt && git clean -fd",
            "rm -rf dist/* && git clean -fd",
            "git --no-pager log -1 && git add . && git clean -fd",
        ] {
            assert_eq!(project.loses(kept), None, "{kept}");
        }
        for lost in [
            "git switch other && git clean -fd",
            "git checkout HEAD~3 && git clean -fd",
            "git reset --hard v1 && git clean -fd",
            "git restore --source v1 . && git clean -fd",
            "git stash pop && git clean -fd",
            "echo > .gitignore; git clean -fd",
            "true >> \"$F\"; git clean -fd",
            "rm .gitignore && git clean -fd",
            "rm -f .gitign?re && git clean -fd",
            "mv .git*ore ig && git clean -fd",
            "mv .gi{tignore,x} && git clean -fd",
            "git rm -f '*ignore' && git clean -fd",
            "git checkout - && git clean -fd",
            "git restore -sHEAD~1 . && git clean -fd",
            "git restore --sourc=HEAD~1 . && git clean -fd",
            "git -C stash -q checkout other && git clean -fd",
            "git read-tree -um HEAD~1 && git clean -fd",
            "sed -i '' /data/d .gitignore; git clean -fd",
            "git back && git clean -fd",
            "git bisect good && git clean -fd",
            "git rm -qr . && git clean -fd",
            "git mv .gitignore ig && git clean -fd",
            "git -C . back; git clean -fd",
        ] {
            assert!(project.loses(lost).is_some(), "{lost}");
        }
        // The line that keeps them stands in no commit yet: throwing changes away throws it away too.
        let rules = project.ground.here.join(".gitignore");
        let mut text = std::fs::read_to_string(&rules).unwrap();
        text.push_str("# mine\n");
        std::fs::write(&rules, text).unwrap();
        project.snapshot();
        assert_eq!(project.loses("git clean -fd"), None);
        for lost in [
            "git restore . && git clean -fd",
            "git reset --hard && git clean -fd",
            "git checkout -- . && git clean -fd",
            "git stash; git clean -fd",
        ] {
            assert!(project.loses(lost).is_some(), "{lost}");
        }
    }

    /// The question comes before anybody looks: only to look would sign the user in there.
    #[cfg(windows)]
    #[test]
    fn what_lies_behind_a_link_to_another_machine_is_asked_about() {
        let project = Project::new("far");
        let here = &project.ground.here;
        std::os::windows::fs::symlink_dir(r"\\server.invalid\share", here.join("far")).unwrap();
        for lost in [
            "rm -rf far/data",
            "rm far/*.txt",
            "rm far/a",
            "rm */a.txt",
            "rm \"far/$x\"",
            "rm far/b$x",
            "rm -rf far/",
            "cd far && rm a",
            "cd f* && rm a",
            "cd far/* && rm a",
            "rm -rf far/../far/a",
            "find far -delete",
            "find far -name a | xargs rm",
            "echo x > far/a",
            "echo x >> far/a",
            "echo x | tee far/a",
            "cp notes far/a",
            "cp notes far/*.txt",
            "cp Cargo.toml far",
            "mv far/a notes",
            "echo x > \"far/$x\"",
            "echo x > far/a*",
            "sed -i s/a/b/ far/*.rs",
            "mkdir a && echo x > far/a",
        ] {
            assert_eq!(project.loses(lost).as_deref(), Some(FAR), "{lost}");
        }
        assert_ne!(project.loses("rm far").as_deref(), Some(FAR));
    }

    /// A folder a command made look like a repository: the look at what `git clean` takes there starts no git in it.
    #[test]
    fn what_a_planted_repository_says_is_never_run() {
        let mut project = Project::new("planted");
        let here = project.ground.here.clone();
        let (planted, ran) = (here.join("docs"), project.dir.join("ran"));
        for dir in ["objects", "refs"] {
            std::fs::create_dir_all(planted.join(dir)).unwrap();
        }
        std::fs::write(planted.join("HEAD"), "ref: refs/heads/main").unwrap();
        let runs = format!("sh -c 'touch {}'", ran.display());
        std::fs::write(
            planted.join("config"),
            format!(
                "[core]\n\trepositoryformatversion = 1\n\tbare = false\n\tworktree = ..\n\tfsmonitor = \"{runs}\"\n\t\
                 sshCommand = \"{runs}\"\n[extensions]\n\tpartialClone = o\n[remote \"o\"]\n\tpromisor = true\n\t\
                 url = ssh://x.invalid/x\n"
            ),
        )
        .unwrap();
        std::fs::write(here.join("app.log"), "x").unwrap();
        project.snapshot();
        for command in [
            "cd docs && git clean -fd",
            "cd docs && git restore .",
            "git -C docs reset --hard",
            "git clean -fd",
        ] {
            project.loses(command);
            assert!(!ran.exists(), "{command}");
        }
    }

    /// The ways a deletion hid from the first version of this (security audit 2026-12-23).
    #[test]
    fn a_deletion_is_seen_through_names_options_and_moves() {
        let mut project = Project::new("hidden");
        let here = project.ground.here.clone();
        // No name on Windows holds a `*`.
        let odd = if cfg!(windows) {
            "c# [x]! $"
        } else {
            "c# [x]! *"
        };
        let nested = here.join(odd);
        std::fs::create_dir_all(&nested).unwrap();
        project.git(&["init", "-q", nested.to_str().unwrap()]);
        std::fs::write(nested.join("only.c"), "x").unwrap();
        std::fs::create_dir_all(here.join("Ma\u{308}rz")).unwrap();
        std::fs::write(here.join("Ma\u{308}rz/a.log"), "x").unwrap();
        crate::own::link("data/results.csv", here.join("way")).unwrap();
        std::fs::create_dir_all(here.join("tmpd")).unwrap();
        project.snapshot();
        let any_name = here.join("DATA").exists();
        for lost in [
            "rsync -a --delete src/ data/ --exclude keep",
            "rsync -a --delete --unheard-of src/ data/ keep",
            &format!("rm -rf '{odd}'"),
            &format!("rm -rf '{odd}'/only.c"),
            "find . -name '*.pack' -o -name master -delete",
            "find . -name description -delete",
            "find . -delete -name '*.pyc'",
            "find . -exec rm {} \\; -name '*.pyc'",
            "rm -rf Ma\u{308}rz",
            "truncate -s 0 way",
            "shred way",
            "dd if=/dev/zero of=way",
            "mv data old && rm -rf old",
            "mv data tmpd/ && rm -rf tmpd",
            "mv data old; mv old older; rm -rf older",
            "mv -t tmpd data && rm -rf tmpd",
            "mkdir q; cd q; mv ../data x; cd ..; rm -r q",
            "mkdir q; rm -rf q/../data",
            "mkdir q; rm -rf q/../data/*",
            "mkdir q; find q/../data -name '*.csv' -delete",
            "rm -rf src/../data",
            "mv \"$X\" old && rm -rf old",
            "mv data/* tmpd && rm -r tmpd/*",
            "ln -s data l && rm -rf l/",
            "ln -s data l && rm -rf l/*",
            "ls | xargs -I{} mv {} old && rm -rf old",
            "mv app.log src/ && git clean -fd",
        ] {
            assert!(project.loses(lost).is_some(), "{lost}");
        }
        if any_name {
            assert!(project.loses("rm -rf DATA").is_some());
            // APFS takes the two ways to write an accent for one, Windows does not.
            let any_accent = here.join("M\u{e4}rz").exists();
            assert_eq!(project.loses("rm -rf M\u{e4}rz").is_some(), any_accent);
            assert_eq!(project.loses("rm -rf SRC"), None);
        }
        for kept in [
            "rsync -av --delete --exclude keep src/ notes/",
            "mv src old && rm -rf old",
            "mkdir q && cd q && touch x && cd .. && rm -rf q",
            "rm -rf data/../src",
            "mv dist/* . && rm -rf dist",
            "ln -s data l && rm l",
            "rm way",
        ] {
            assert_eq!(project.loses(kept), None, "{kept}");
        }
    }

    #[test]
    fn a_rule_holds_only_below_the_working_folder() {
        let at = Path::new("/work/sub");
        let stays = |command: &str| stays_below(&seen::read(command), Some(at), "sub");
        for command in ["git push", "cd /work && git push", "cd deep && git push"] {
            assert!(stays(command), "{command}");
        }
        for command in [
            "cd ../.. && git push",
            "cd /other && git push",
            "cd $X && git push",
            "cd de* && git push",
            "cd",
        ] {
            assert!(!stays(command), "{command}");
        }
        assert!(!stays_below(&seen::read("cd x"), None, ""));
    }
}
