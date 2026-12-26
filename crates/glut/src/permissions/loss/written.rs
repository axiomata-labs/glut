//! What a command writes over: the file a `>`, a `tee`, a copy or a program of its own kind names. What no snapshot
//! holds of it is set aside like what a deletion takes. Where the words do not show the file, what they may mean is set
//! aside as far as there is room for it: writing is every step's work, and nobody is asked about a guess. What a move
//! takes away is kept as well: an undo takes back only what it knows.

use std::path::{Path, PathBuf};

use super::super::command::base;
use super::super::powershell::is_the_shell;
use super::super::seen::{self, Word, texts};
use super::{
    FAR, Fed, Found, Looking, MOST_LOOKED_AT, TRUNCATE_VALUED, Tracked, UNCLEAR, Way, Weight,
    matching, merged, positional, synced, weigh,
};
use crate::paths::{Real as _, leads_elsewhere};

/// Programs that write a file anew which their words name, each in its own way ([`named`]).
pub(super) const WRITERS: [&str; 31] = [
    "cp", "mv", "ln", "install", "rsync", "scp", "tee", "sponge", "sed", "gsed", "perl", "ruby",
    "awk", "gawk", "patch", "yq", "sort", "curl", "wget", "gzip", "gunzip", "bzip2", "bunzip2",
    "xz", "unxz", "sqlite3", "unzip", "zip", "tar", "gtar", "bsdtar",
];

/// Programs that empty or overwrite the files they are given.
const CLEARS: [&str; 3] = ["truncate", "shred", "dd"];

/// Programs that only look at the files they are given.
const LOOKS: [&str; 13] = [
    "grep", "egrep", "fgrep", "test", "[", "echo", "printf", "ls", "cat", "head", "wc", "file",
    "stat",
];

/// What stands for the words `xargs` hands over: no word a shell reads becomes this one.
const HANDED: &str = "${}";

/// Whether a program a `find` runs on each file may write it.
pub(super) fn may_write(program: &str) -> bool {
    WRITERS.contains(&program) || CLEARS.contains(&program) || seen::is_shell(&Word::plain(program))
}

/// Whether the program a `find` runs with the words `given` writes the files it is run on; `None`: it does not show.
pub(super) fn writes_each(program: &str, given: &[Word]) -> Option<bool> {
    if seen::is_shell(&Word::plain(program)) {
        let mut words = vec![Word::plain(program)];
        words.extend_from_slice(given);
        let script = seen::given_with_c(&words)?;
        let script = seen::read_posix(&script.text);
        let over = script.over.iter().any(|over| over.file.text != "/dev/null");
        let loses =
            |words: &Vec<Word>| matches!(weigh(words), Some(Weight::Takes(_) | Weight::Loses(_)));
        return Some(over || script.commands.iter().any(loses));
    }
    let of_each = |word: &Word| word.text == "{}";
    match program {
        "truncate" | "shred" => Some(true),
        "dd" => Some(given.iter().any(|word| word.text.starts_with("of={}"))),
        _ if LOOKS.contains(&program) => Some(false),
        _ => WRITERS
            .contains(&program)
            .then(|| writes_to(program, given, of_each)),
    }
}

/// Whether a command hands words to a script of its own (`xargs -I{} sh -c 'rm {}'`) that deletes the files they name
/// or writes over them.
pub(super) fn script_takes_handed(words: &[Word]) -> bool {
    let Some(script) = seen::handed_script(words) else {
        return false;
    };
    // `$f`, `$1`, `$@`: all of the word is put there.
    let whole = |word: &Word| {
        let name = word.text.strip_prefix("./").unwrap_or(&word.text);
        let name = name.strip_prefix('$').filter(|_| word.expands);
        name.is_some_and(|name| {
            name.chars()
                .all(|c| c.is_alphanumeric() || "_@*".contains(c))
        })
    };
    script.over.iter().any(|over| whole(&over.file))
        || script.commands.iter().any(|words| {
            let (_, core) = seen::behind_wrappers(words);
            let Some((first, args)) = core.split_first() else {
                return false;
            };
            match base(&first.text) {
                "rm" | "unlink" | "srm" | "shred" => positional(args, &[]).iter().any(whole),
                "truncate" => positional(args, &TRUNCATE_VALUED).iter().any(whole),
                "dd" => args
                    .iter()
                    .filter_map(|word| word.after("of="))
                    .any(|to| whole(&to)),
                name => WRITERS.contains(&name) && writes_to(name, args, whole),
            }
        })
}

/// Whether a command writes over a file at all, as far as its words say.
pub(super) fn writes_over(words: &[Word]) -> bool {
    let (_, core) = seen::behind_wrappers(words);
    core.split_first()
        .is_some_and(|(first, args)| match base(&first.text) {
            "cp" | "mv" | "install" | "scp" | "ln" | "rsync" | "find" => true,
            name => !named(name, args).is_empty(),
        })
}

/// Whether `name` with `args`, one of the [`WRITERS`], writes over the file that `is` its word, or moves it away.
fn writes_to(name: &str, args: &[Word], is: impl Fn(&Word) -> bool) -> bool {
    match name {
        "mv" => true,
        // Only the last of its words is what it writes.
        "cp" | "install" | "ln" | "rsync" | "scp" => {
            values(args, 't', "--target-directory").is_empty()
                && positional(args, &COPY_VALUED).last().is_some_and(is)
        }
        _ => named(name, args)
            .iter()
            .any(|over| matches!(over, Over::File(word) if is(word))),
    }
}

/// What of the folder a word of such a program stands for.
enum Over {
    /// The file it names.
    File(Word),
    /// The file it names, whose end grows.
    Added(Word),
    /// Whatever lies in the folder it names: which files an archive holds does not show.
    Below(Word),
}

/// The values the options `short` and `long` are given, a cluster that ends in the letter (`-fsSLo x`) among them.
fn values(args: &[Word], short: char, long: &str) -> Vec<Word> {
    let mut out = Vec::new();
    for (at, word) in args.iter().enumerate() {
        let next = || args.get(at + 1).cloned();
        let cluster = word
            .text
            .strip_prefix('-')
            .filter(|letters| !letters.is_empty() && letters.chars().all(|c| c.is_alphabetic()));
        if word.text == long || cluster.is_some_and(|letters| letters.ends_with(short)) {
            out.extend(next());
        } else if let Some(value) = word
            .after(&format!("{long}="))
            .or_else(|| word.after(&format!("-{short}")))
        {
            out.push(value);
        }
    }
    out
}

/// Whether an option is there by its letter, in a cluster too, or by its long name.
fn has(args: &[Word], short: char, long: &str) -> bool {
    args.iter().any(|arg| {
        arg.text.starts_with(long)
            || arg.text.starts_with('-') && !arg.text.starts_with("--") && arg.text.contains(short)
    })
}

/// Whether an option of `perl` or `ruby` lets it write its files (`-pi`, `-i.bak`): a `-Ilib` names a folder.
fn edits_in_place(args: &[Word]) -> bool {
    args.iter().any(|arg| {
        let letters = arg.text.strip_prefix('-').unwrap_or_default();
        letters.split_once('i').is_some_and(|(before, _)| {
            before
                .chars()
                .all(|c| "pnlaw".contains(c) || c.is_ascii_digit())
        })
    })
}

/// The files a script given to `sed` or `perl` is run over: its own words are none.
fn behind_script(args: &[Word]) -> Vec<Word> {
    let given = args
        .iter()
        .any(|word| ["-e", "-f"].contains(&word.text.as_str()) || word.text.starts_with("--expr"));
    positional(args, &["-e", "-f"])
        .into_iter()
        // `sed -i ''`: no copy is kept beside it.
        .filter(|word| !word.text.is_empty())
        .skip(usize::from(!given))
        .collect()
}

/// Whether what is written to the file `word` names is thrown away.
fn is_thrown_away(word: &Word) -> bool {
    // Windows' own, whatever shell writes there.
    let nul = || (cfg!(windows) || is_the_shell()) && word.text.eq_ignore_ascii_case("nul");
    word.is_literal() && (word.text == "/dev/null" || nul())
}

/// What `name`, one of the [`WRITERS`] that is no copy, writes over by its words.
fn named(name: &str, args: &[Word]) -> Vec<Over> {
    let mut out = all_named(name, args);
    out.retain(
        |over| !matches!(over, Over::File(word) | Over::Added(word) if is_thrown_away(word)),
    );
    out
}

/// The same with what is thrown away.
fn all_named(name: &str, args: &[Word]) -> Vec<Over> {
    let files = |words: Vec<Word>| words.into_iter().map(Over::File).collect();
    let below = |words: Vec<Word>| words.into_iter().map(Over::Below).collect();
    match name {
        "tee" | "sponge" if has(args, 'a', "--append") => {
            positional(args, &[]).into_iter().map(Over::Added).collect()
        }
        "tee" | "sponge" => files(positional(args, &[])),
        "sed" | "gsed" if has(args, 'i', "--in-place") => files(behind_script(args)),
        "perl" | "ruby" if edits_in_place(args) => files(behind_script(args)),
        "awk" | "gawk"
            if values(args, 'i', "--include")
                .iter()
                .any(|word| word.text == "inplace") =>
        {
            let given = args.iter().any(|word| word.text == "-f");
            let words = positional(args, &["-i", "--include", "-f", "-v", "-F"]);
            files(words.into_iter().skip(usize::from(!given)).collect())
        }
        "yq" if has(args, 'i', "--inplace") => files(behind_script(args)),
        // Without a file it goes by what the patch names: the project's own, and those are recorded.
        "patch" => files(
            positional(args, &["-i", "-d", "-o", "-p"])
                .into_iter()
                .take(1)
                .collect(),
        ),
        "sort" => files(values(args, 'o', "--output")),
        "curl" => {
            let mut out = values(args, 'o', "--output");
            if has(args, 'O', "--remote-name") {
                let urls = args.iter().filter(|word| word.text.contains("://"));
                out.extend(urls.filter_map(|url| {
                    let path = url.text.split(['?', '#']).next()?;
                    let last = path.rsplit('/').next().filter(|last| !last.is_empty())?;
                    Some(Word::plain(last))
                }));
            }
            if let Some(dir) = values(args, '\0', "--output-dir").pop() {
                for file in &mut out {
                    let expands = dir.expands || file.expands;
                    *file = Word::plain(format!("{}/{}", dir.text, file.text));
                    file.expands = expands;
                }
            }
            files(out)
        }
        "wget" => files(values(args, 'O', "--output-document")),
        "gzip" | "gunzip" | "bzip2" | "bunzip2" | "xz" | "unxz" => {
            let mut out = Vec::new();
            for file in positional(args, &["-S"]) {
                for end in [".gz", ".bz2", ".xz"] {
                    let other = match file.text.strip_suffix(end) {
                        Some(bare) => bare.to_owned(),
                        None => format!("{}{end}", file.text),
                    };
                    if file.is_literal() {
                        out.push(Word::plain(other));
                    }
                }
                out.push(file);
            }
            files(out)
        }
        "sqlite3" => files(
            positional(args, &["-cmd", "-separator"])
                .into_iter()
                .take(1)
                .collect(),
        ),
        "unzip" if has(args, 'l', "--list") || has(args, 'p', "--pipe") => Vec::new(),
        "unzip" => below(or_here(values(args, 'd', "--directory"))),
        "tar" | "gtar" | "bsdtar" => {
            let first = args.first().is_some_and(|word| {
                !word.text.starts_with("--") && word.text.contains('x') && !word.text.contains('/')
            });
            if first || has(args, 'x', "--extract") || has(args, 'x', "--get") {
                return below(or_here(values(args, 'C', "--directory")));
            }
            // `tar czf x.tgz src`: its letters stand without a sign as well.
            let bare = args.first().filter(|word| {
                word.text.ends_with('f') && word.text.chars().all(|c| c.is_ascii_lowercase())
            });
            let bare = bare.and_then(|_| args.get(1).cloned());
            let lists = has(args, 't', "--list")
                || args
                    .first()
                    .is_some_and(|word| word.text.contains('t') && bare.is_some());
            if lists {
                return Vec::new();
            }
            let archives = bare.into_iter().chain(values(args, 'f', "--file"));
            // `-`: into the pipe.
            files(archives.filter(|word| word.text != "-").collect())
        }
        "zip" => files(
            positional(args, &["-x", "-i"])
                .into_iter()
                .take(1)
                .collect(),
        ),
        _ => Vec::new(),
    }
}

/// `folders`, or the one at hand where a command names none.
fn or_here(folders: Vec<Word>) -> Vec<Word> {
    if folders.is_empty() {
        vec![Word::plain(".")]
    } else {
        folders
    }
}

/// What shows of a word the shell puts something into: the folder it leads to, and how a name in it begins. `None`
/// where nothing of it is fixed, or it may lead elsewhere.
pub(super) fn shown(word: &Word) -> Option<(&str, &str)> {
    let (fixed, rest) = word.text.split_once('$')?;
    let told = !fixed.contains(['*', '?', '[', '{', '~']) && !rest.contains("..");
    if fixed.is_empty() || !told {
        return None;
    }
    let (dir, begins) = crate::paths::split_name(fixed);
    let only_dots = |name: &str| name.chars().all(|c| c == '.');
    let told = if begins.is_empty() {
        // `./$x` and `../$x` name nothing.
        fixed.split('/').any(|part| !only_dots(part))
    } else {
        !only_dots(begins)
    };
    told.then_some((dir, begins))
}

/// Everything a word can name of which only the start shows ([`shown`]): what lies there and begins so.
pub(super) fn at_most(folder: &Path, word: &Word) -> Result<Vec<PathBuf>, &'static str> {
    let (dir, begins) = shown(word).ok_or(UNCLEAR)?;
    let dir = folder.join(dir);
    if begins.is_empty() {
        return Ok(vec![dir]);
    }
    let begins = crate::sandbox::folded(begins);
    if leads_elsewhere(&dir) {
        return Err(FAR);
    }
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if super::is_nowhere(&err) => return Ok(Vec::new()),
        Err(_) => return Err(UNCLEAR),
    };
    let fits = |entry: &std::fs::DirEntry| {
        crate::sandbox::folded(&entry.file_name().to_string_lossy()).starts_with(&begins)
    };
    let found = entries.flatten().filter(fits);
    Ok(found.map(|entry| entry.path()).collect())
}

/// The options of the copying programs that take the next word.
const COPY_VALUED: [&str; 5] = ["-t", "-m", "-o", "-g", "-S"];

/// Whether git, given `args`, names only files it knows itself.
fn names_known(args: &[String]) -> bool {
    let known = ["ls-files", "grep", "diff", "show", "log", "diff-tree"];
    args.first()
        .is_some_and(|sub| known.contains(&sub.as_str()))
        && !args.iter().any(|arg| {
            ["--others", "--untracked", "--no-index", "--no-exclude"]
                .iter()
                .any(|option| arg.starts_with(option))
                || arg.starts_with('-') && !arg.starts_with("--") && arg.contains('o')
        })
}

impl Looking<'_> {
    /// Takes in what `name` with `args`, one of the [`WRITERS`], writes over when run in `folder`.
    pub(super) fn writes(&self, name: &str, args: &[Word], folder: &Path) {
        match name {
            "cp" | "mv" | "install" | "scp" => {
                if name == "mv" {
                    self.moved_away(args, folder);
                }
                if !has(args, 'n', "--no-clobber") {
                    self.copied(name == "mv", args, folder);
                }
            }
            "ln" if has(args, 'f', "--force") => self.copied(true, args, folder),
            "rsync" => {
                let named = synced(args).unwrap_or_default();
                if let Some((to, from)) = named.split_last()
                    && !to.text.contains(':')
                {
                    self.copied_to(false, to, from, folder);
                }
            }
            _ => {
                for over in named(name, args) {
                    match over {
                        Over::File(file) => self.written_over(&file, folder, Way::Through),
                        Over::Added(file) => self.added_to(&file, folder),
                        Over::Below(dir) if dir.is_literal() => {
                            self.may_write_at(&folder.join(&dir.text));
                        }
                        Over::Below(dir) => self.guessed(&dir, folder),
                    }
                }
            }
        }
    }

    /// The same for one that `xargs` hands what it is `fed`, in the place of `place` or behind its own words. Only where
    /// it writes over what git keeps for itself is there an error.
    pub(super) fn writes_handed(
        &self,
        name: &str,
        args: &[Word],
        place: &str,
        fed: &Fed,
        folder: &Path,
    ) -> Result<(), String> {
        let handed = |text: String| {
            let mut word = Word::plain(text);
            word.expands = true;
            word
        };
        let mut args = args.to_vec();
        if place.is_empty() {
            args.push(handed(HANDED.to_owned()));
        } else {
            for word in args.iter_mut().filter(|word| word.text.contains(place)) {
                *word = handed(word.text.replace(place, HANDED));
            }
        }
        self.writes(name, &args, folder);
        if writes_to(name, &args, |word| word.text == HANDED) {
            self.handed_over(fed, folder)
        } else {
            Ok(())
        }
    }

    /// Takes in the files whose names a command is `fed`: those a `find` finds, those below the paths a `grep -l` or an
    /// `ls` is given, or any.
    pub(super) fn handed_over(&self, fed: &Fed, folder: &Path) -> Result<(), String> {
        if fed.by.is_empty() {
            self.anything();
        }
        for by in fed.by {
            let Some((first, args)) = by.split_first() else {
                continue;
            };
            match base(&first.text) {
                "find" => match self.found(args, folder, Found::Named) {
                    // Some of them left out, git's own may be among those.
                    Err(why) if why != UNCLEAR && !fed.thinned => return Err(why),
                    Err(_) => self.anything(),
                    Ok(()) => {}
                },
                "grep" | "egrep" | "fgrep" | "rg" | "ag" => {
                    self.below_named(&behind_script(args), folder);
                }
                "ls" => self.below_named(&positional(args, &[]), folder),
                "git" if names_known(&texts(args)) => self.known_to_git(folder),
                _ => self.anything(),
            }
        }
        Ok(())
    }

    /// Any file at or below `paths` may be written over; without one, any in the folder at hand.
    fn below_named(&self, paths: &[Word], folder: &Path) {
        // The value of an option it does not know (`rg -g '*.rs'`) is none.
        let named = |path: &Word| !path.is_literal() || folder.join(&path.text).look().is_some();
        if !paths.iter().any(named) {
            self.may_write_at(folder);
        }
        for path in paths {
            if path.is_literal() {
                self.may_write_at(&folder.join(&path.text));
            } else {
                self.written_over(path, folder, Way::Through);
            }
        }
    }

    /// What was `found`, where it was; what lies on another machine is asked about.
    fn told<T>(&self, found: Result<T, impl AsRef<str>>) -> Option<T> {
        if found.as_ref().is_err_and(|why| why.as_ref() == FAR) {
            let mut taken = self.taken.borrow_mut();
            taken.gone.get_or_insert_with(|| FAR.to_owned());
        }
        found.ok()
    }

    /// Whether a file lies at `there` that is written over.
    fn is_over(&self, there: &Path) -> bool {
        if leads_elsewhere(there) {
            return self.told(Err::<bool, _>(FAR)).is_some();
        }
        std::fs::metadata(there).is_ok_and(|meta| meta.is_file())
    }

    /// Takes in what `file` holds now, about to be written over; `way`: a link there itself or what it leads to. What
    /// lies in no recorded folder is let go: nothing could hold it.
    pub(super) fn written_over(&self, file: &Word, folder: &Path, way: Way) {
        if file.is_literal() {
            let there = folder.join(&file.text);
            if self.is_over(&there) {
                let _ = self.path(&there, &file.text, way);
                self.named_alone(&there, way);
            }
            return;
        }
        let hits = (!file.expands).then(|| matching(folder, &file.text));
        match hits.and_then(|hits| self.told(hits)) {
            Some(hits) => {
                for hit in hits.iter().filter(|hit| self.is_over(hit)) {
                    let _ = self.path(hit, &hit.to_string_lossy(), way);
                }
            }
            None => self.guessed(file, folder),
        }
    }

    /// The same for a file written at its end: an undo brings back what it was, no one is asked.
    pub(super) fn added_to(&self, file: &Word, folder: &Path) {
        if file.is_literal() {
            let there = folder.join(&file.text);
            if self.is_over(&there)
                && let Ok(going) = self.going(&there, &file.text, Way::Through)
            {
                self.taken.borrow_mut().perhaps.extend(going);
            }
        } else {
            self.guessed(file, folder);
        }
    }

    /// The same where the word does not show the file.
    fn guessed(&self, word: &Word, folder: &Path) {
        // What `xargs` hands over is looked at where it comes from ([`Self::handed_over`]).
        if word.text == HANDED {
            return;
        }
        match self.told(at_most(folder, word)) {
            Some(all) => all.iter().for_each(|there| self.may_write_at(there)),
            None => self.anything(),
        }
    }

    /// Everything the snapshots lack may be written over.
    pub(super) fn anything(&self) {
        for store in self.ground.cover.stores() {
            let left = self
                .unrecorded(store, store.work_tree())
                .unwrap_or_default();
            let kept = left
                .into_iter()
                .filter(|left| !self.rebuilt(&left.path, left.ignored, store));
            let kept = kept.map(|left| left.path);
            self.taken.borrow_mut().perhaps.extend(kept);
        }
    }

    /// Any file git knows may be written over: the snapshot holds them, but for those too large for it.
    fn known_to_git(&self, folder: &Path) {
        let Ok(folder) = folder.real() else {
            return;
        };
        let store = self.ground.cover.store_for(&folder);
        let (Some(store), Some(tracked)) = (store, Tracked::of(&folder)) else {
            return;
        };
        let left = self.unrecorded(store, store.work_tree());
        let known = left.unwrap_or_default().into_iter().map(|left| left.path);
        let known = known.filter(|path| tracked.holds(path));
        self.taken.borrow_mut().likely.extend(known);
    }

    /// What lies at `there` may be written over.
    pub(super) fn may_write_at(&self, there: &Path) {
        match self.going(there, "", Way::Through) {
            Ok(going) => self.taken.borrow_mut().likely.extend(going),
            Err(why) if why == FAR || leads_elsewhere(there) => {
                self.told(Err::<(), _>(FAR));
            }
            // A recorded folder whole: what git keeps for itself is no file among others.
            Err(_) => {
                let holds_one = |real: PathBuf| {
                    let mut stores = self.ground.cover.stores().iter();
                    stores.any(|store| store.work_tree().starts_with(&real))
                };
                if there.real().is_ok_and(holds_one) {
                    self.anything();
                }
            }
        }
    }

    /// Takes in what a `mv` takes from its place: an undo takes the new name away and knows no other.
    pub(super) fn moved_away(&self, args: &[Word], folder: &Path) {
        let named = positional(args, &COPY_VALUED);
        let from = if values(args, 't', "--target-directory").is_empty() {
            named.split_last().map(|(_, from)| from).unwrap_or_default()
        } else {
            &named
        };
        for from in from.iter().filter(|from| from.text != HANDED) {
            let Some(there) = self.there(from, folder) else {
                self.anything();
                continue;
            };
            for there in there {
                let going = self.told(self.going(&there, "", Way::Whole));
                let going = going.unwrap_or_default();
                // A repository moves with its history, and the files alone would be half of it.
                let whole = going
                    .into_iter()
                    .filter(|path| path.join(".git").look().is_none());
                self.taken.borrow_mut().likely.extend(whole);
            }
        }
    }

    /// Everything a word may name; `None` where that does not show.
    pub(super) fn there(&self, word: &Word, folder: &Path) -> Option<Vec<PathBuf>> {
        if word.expands {
            self.told(at_most(folder, word))
        } else if word.glob {
            self.told(matching(folder, &word.text))
        } else {
            Some(vec![folder.join(&word.text)])
        }
    }

    /// What a copy or a move writes over where it goes; `replaces`: a link there itself, not what it leads to.
    pub(super) fn copied(&self, replaces: bool, args: &[Word], folder: &Path) {
        let mut into = values(args, 't', "--target-directory");
        let named = positional(args, &COPY_VALUED);
        match (into.pop(), named.split_last()) {
            (Some(to), _) => self.copied_to(replaces, &to, &named, folder),
            (None, Some((to, from))) => self.copied_to(replaces, to, from, folder),
            (None, None) => {}
        }
    }

    fn copied_to(&self, replaces: bool, to: &Word, from: &[Word], folder: &Path) {
        let way = if replaces { Way::Files } else { Way::Through };
        let over = |there: &Path| {
            if std::fs::symlink_metadata(there).is_ok_and(|meta| !meta.is_dir()) {
                let _ = self.path(there, &there.to_string_lossy(), way);
            }
        };
        let there = folder.join(&to.text);
        if !to.is_literal() || !super::is_dir(&there) {
            return self.written_over(to, folder, way);
        }
        let mut looked = MOST_LOOKED_AT;
        for from in from {
            if from.expands {
                self.may_write_at(&there);
                continue;
            }
            let sources = if from.glob {
                self.told(matching(folder, &from.text)).unwrap_or_default()
            } else {
                vec![folder.join(&from.text)]
            };
            for source in sources {
                // `cp -r a/ b` and `cp -r a/. b` put what lies in `a` into `b`.
                let into = match source.file_name() {
                    Some(name) if !from.text.ends_with(['/', '.']) => there.join(name),
                    _ => there.clone(),
                };
                merged(&source, &into, &mut looked, &over);
            }
        }
    }
}
