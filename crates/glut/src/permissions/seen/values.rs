//! What the words of a text become, where the text itself says it: `d=web/dist; rm -rf "$d"`, a loop over fixed names,
//! `tmp=$(mktemp -d)`, `{a,b}`, `~/x`. Every value a variable is given anywhere counts, since a condition or a loop may
//! run or not; one that is also given in a way not read here (`read`, `$(…)`) is not told at all.

use super::super::command::base;
use super::{MAX_DEPTH, Over, Seen, Var, Word, read_into, texts};

/// The variable `~` stands for.
pub(super) const HOME: &str = "HOME";
/// The one that names the folder the shell stands in.
const HERE: &str = "PWD";

/// A word is told only up to this many values.
const MOST: usize = 32;
/// And through this many variables that name others.
const MOST_DEEP: usize = 4;

/// A value the text gives a variable.
#[derive(Debug, Clone)]
pub(super) struct Set {
    name: String,
    /// `None`: it does not show.
    value: Option<Word>,
    /// How many commands stand before it.
    at: usize,
    /// One of the words a loop goes through: each a value of its own, already split and matched.
    listed: bool,
}

/// The name of a [`Set`] that may have changed any variable.
const ANYTHING: &str = "*";

impl Set {
    /// What the command `at` reads into the shell from elsewhere (`source`, `eval`) sets.
    pub(super) fn anything(at: usize) -> Self {
        Set {
            at,
            ..Set::unknown(ANYTHING)
        }
    }

    /// What `${x:=dist}` gives `x`.
    pub(super) fn default(name: &str, value: &str, at: usize) -> Self {
        Set {
            value: Some(Word::plain(value)),
            at,
            ..Set::unknown(name)
        }
    }

    /// What the variable is given where it has no value yet and keeps the one it has (`x=${x:-dist}`).
    fn own_default(&self) -> Option<&str> {
        let value = self
            .value
            .as_ref()
            .filter(|word| !word.opaque && word.text == "$")?;
        let [var] = value.vars.as_slice() else {
            return None;
        };
        let (name, default) = with_default(&var.name)?;
        (name == self.name).then_some(default)
    }

    fn unknown(name: impl Into<String>) -> Self {
        Set {
            name: name.into(),
            value: None,
            at: 0,
            listed: false,
        }
    }
}

/// Whether `text` may name a variable.
pub(super) fn is_name(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with(|c: char| c.is_ascii_digit())
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The variable and the plain text of `X:-dist`, as it stands in `${X:-dist}`: that text where the variable is not set.
pub(super) fn with_default(text: &str) -> Option<(&str, &str)> {
    let parts = text.split_once(":-").or_else(|| text.split_once('-'));
    parts.filter(|(name, default)| is_name(name) && is_plain(default))
}

/// The same of `x:=dist`, which gives the variable that text.
pub(super) fn set_to_default(text: &str) -> Option<(&str, &str)> {
    let parts = text.split_once(":=").or_else(|| text.split_once('='));
    parts.filter(|(name, default)| is_name(name) && is_plain(default))
}

fn is_plain(text: &str) -> bool {
    let plain = |c: char| c.is_alphanumeric() || "/._-+@,:".contains(c);
    !text.is_empty() && text.chars().all(plain)
}

/// What a sum (`((n = 1))`) or a `${d:=x}` may set: every name in it, to something not shown.
pub(super) fn changed_in(text: &str) -> Vec<Set> {
    if !["=", "++", "--"].iter().any(|sign| text.contains(sign)) {
        return Vec::new();
    }
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|word| is_name(word))
        .map(Set::unknown)
        .collect()
}

/// What a command sets: `before` are the assignments and the shell's words in front of it, `words` the command itself.
pub(super) fn set_by(before: &[Word], words: &[Word], at: usize) -> Vec<Set> {
    // In front of a command an assignment is that command's alone.
    let Some(first) = words.first() else {
        return before
            .iter()
            .filter_map(|word| assigned(word, at))
            .collect();
    };
    let args = &words[1..];
    let unknown = |words: &[Word]| -> Vec<Set> {
        words
            .iter()
            .map(|word| word.text.split(['=', '[', '+']).next().unwrap_or_default())
            .filter(|name| is_name(name))
            .map(Set::unknown)
            .collect()
    };
    match first.text.as_str() {
        "export" | "readonly" | "local" | "declare" | "typeset" => {
            let plain = args
                .iter()
                .filter(|word| word.text.starts_with('-'))
                .all(|word| ["-x", "-r", "-g"].contains(&word.text.as_str()));
            if !plain {
                return unknown(args);
            }
            let keeps = ["export", "readonly"].contains(&first.text.as_str());
            args.iter()
                .filter_map(|word| match assigned(word, at) {
                    None if !keeps && is_name(&word.text) => Some(Set::unknown(&word.text)),
                    set => set,
                })
                .collect()
        }
        "for" | "select" => match args {
            [name, into, values @ ..] if is_name(&name.text) && into.text == "in" => {
                if values.len() > MOST {
                    return vec![Set::unknown(&name.text)];
                }
                values
                    .iter()
                    .map(|value| Set {
                        name: name.text.clone(),
                        value: Some(value.clone()),
                        at,
                        listed: true,
                    })
                    .collect()
            }
            [name, ..] => vec![Set::unknown(&name.text)],
            [] => Vec::new(),
        },
        "read" | "mapfile" | "readarray" | "getopts" | "unset" | "let" | "vared" | "zparseopts" => {
            unknown(args)
        }
        "printf" | "print" if args.iter().any(|word| word.text.starts_with("-v")) => unknown(args),
        _ => Vec::new(),
    }
}

/// `NAME=value`, with the variables of the value where they stand in it.
fn assigned(word: &Word, at: usize) -> Option<Set> {
    let (name, _) = word.text.split_once('=')?;
    if let Some(name) = name.strip_suffix('+') {
        return is_name(name).then(|| Set::unknown(name));
    }
    is_name(name).then(|| Set {
        name: name.to_owned(),
        value: Some(cut(word, name.len() + 1, word.text.len())),
        at,
        listed: false,
    })
}

impl Word {
    /// What follows `prefix` in the word (`of=x` → `x`).
    pub fn after(&self, prefix: &str) -> Option<Word> {
        let begins = self.text.starts_with(prefix).then_some(prefix.len())?;
        Some(cut(self, begins, self.text.len()))
    }
}

/// The part of `word` between two places of its text, neither within a variable.
fn cut(word: &Word, from: usize, to: usize) -> Word {
    let vars: Vec<Var> = word
        .vars
        .iter()
        .filter(|var| var.at >= from && var.at + var.len <= to)
        .map(|var| Var {
            at: var.at - from,
            ..var.clone()
        })
        .collect();
    Word {
        text: word.text[from..to].to_owned(),
        expands: word.opaque || !vars.is_empty(),
        glob: word.glob,
        vars,
        opaque: word.opaque,
        written_by: None,
    }
}

/// `one` and `other` as one word.
fn joined(mut one: Word, other: &Word) -> Word {
    let begins = one.text.len();
    one.text.push_str(&other.text);
    one.expands |= other.expands;
    one.glob |= other.glob;
    one.opaque |= other.opaque;
    one.vars.extend(other.vars.iter().map(|var| Var {
        at: var.at + begins,
        ..var.clone()
    }));
    one
}

/// The words `{a,b}` stands for, its unquoted signs at `signs`; `Err` gives the word back where it holds no such list,
/// marked where it holds one not read here (one in another, a range).
pub(super) fn unbraced(mut word: Word, signs: &[usize]) -> Result<Vec<Word>, Word> {
    let sign = |at: usize| word.text.as_bytes()[at];
    let mut parts: Vec<Vec<(usize, usize)>> = Vec::new();
    let (mut open, mut from, mut list) = (None, 0, Vec::new());
    let mut plain = true;
    for &at in signs {
        match (sign(at), open) {
            (b'{', None) => {
                parts.push(vec![(from, at)]);
                (open, from) = (Some(at), at + 1);
            }
            (b',', Some(_)) => {
                list.push((from, at));
                from = at + 1;
            }
            (b'}', Some(begins)) => {
                if list.is_empty() {
                    // `{}` is no list: its text stands as it is.
                    plain &= !word.text[begins..at].contains("..");
                    let whole = (begins, at + 1);
                    parts.push(vec![whole]);
                } else {
                    list.push((from, at));
                    parts.push(std::mem::take(&mut list));
                }
                (open, from) = (None, at + 1);
            }
            (b'{', Some(_)) => plain = false,
            _ => {}
        }
    }
    let lists = parts.iter().any(|part| part.len() > 1);
    plain &= open.is_none();
    if !lists && plain || open.is_some() && !word.text.contains([',']) {
        return Err(word);
    }
    let many: usize = parts.iter().map(Vec::len).product();
    if !plain || many > MOST {
        word.expands = true;
        word.opaque = true;
        return Err(word);
    }
    parts.push(vec![(from, word.text.len())]);
    let mut out = vec![Word::default()];
    for part in parts {
        out = out
            .iter()
            .flat_map(|one| {
                let pieces = part.iter().map(|&(from, to)| cut(&word, from, to));
                pieces
                    .map(|piece| joined(one.clone(), &piece))
                    .collect::<Vec<_>>()
            })
            .collect();
    }
    Ok(out)
}

/// The variable a substitution stands for, its commands those from `begins` on: a path made fresh by `mktemp`, which
/// holds nothing yet, the folder at hand, or the top of the repository it lies in.
pub(super) fn substituted(seen: &mut Seen, begins: usize) -> Option<String> {
    let [words] = &seen.commands[begins..] else {
        return None;
    };
    let (first, args) = words.split_first()?;
    let nth = seen.sets.len();
    let mut told = |name: String, path: &std::path::Path| {
        seen.sets.push(Set {
            name: name.clone(),
            value: Some(Word::plain(crate::paths::text(path))),
            at: 0,
            listed: false,
        });
        Some(name)
    };
    match base(&first.text) {
        "pwd" => Some(HERE.to_owned()),
        "git" if texts(args) == ["rev-parse", "--show-toplevel"] => {
            // After a `cd` it may be another repository's.
            let went = |words: &Vec<Word>| {
                let first = words.first().map(|word| word.text.as_str());
                first.is_some_and(|name| ["cd", "pushd", "popd", "chdir"].contains(&name))
            };
            let top = seen.top.clone()?;
            if seen.commands[..begins].iter().any(went) {
                return None;
            }
            told(format!("git {nth}"), &top)
        }
        "mktemp"
            if !args
                .iter()
                .any(|arg| arg.text.starts_with("-u") || arg.text.starts_with("--dry")) =>
        {
            // No name a script could write: it is told by its number.
            let path = std::env::temp_dir().join(format!(".glut-fresh-{nth}"));
            told(format!("mktemp {nth}"), &path)
        }
        _ => None,
    }
}

/// Puts into `seen` what its variables stand for, a command of its own for each value they may have.
pub(super) fn settle(seen: &mut Seen) {
    if seen.lost {
        if !seen.traps.is_empty() {
            seen.suspect(None);
        }
        return;
    }
    for _ in 0..MAX_DEPTH {
        for text in std::mem::take(&mut seen.traps) {
            let values = known(&seen.sets, &text, usize::MAX, 0).filter(|values| {
                // Put into a text that is read again, a value must not end a quote or split.
                !text.expands || values.iter().all(|value| !odd_in(value, &text))
            });
            match values {
                Some(values) => {
                    for value in values {
                        read_into(&value.text, seen, 1);
                    }
                }
                None => seen.suspect(None),
            }
        }
    }
    let mut places = Vec::with_capacity(seen.commands.len() + 1);
    let (mut commands, mut forms) = (Vec::new(), Vec::new());
    for (at, words) in seen.commands.iter().enumerate() {
        places.push(commands.len());
        commands.extend(each(&seen.sets, words, at));
        forms.resize(commands.len(), at);
    }
    places.push(commands.len());
    let place = |at: usize| places[at.min(places.len() - 1)];
    seen.over = seen
        .over
        .iter()
        .flat_map(|over| {
            let files = known(&seen.sets, &over.file, over.at, 0);
            let files = files.unwrap_or_else(|| vec![over.file.clone()]);
            let (at, adds) = (place(over.at), over.adds);
            files.into_iter().map(move |file| Over { at, file, adds })
        })
        .collect();
    seen.piped = seen
        .piped
        .iter()
        .flat_map(|&(at, by)| (place(at)..place(at + 1)).map(move |at| (at, by)))
        .collect();
    seen.commands = commands;
    seen.forms = forms;
}

/// Whether what was put into `text` to make `value` holds a sign the shell reads.
fn odd_in(value: &Word, text: &Word) -> bool {
    let signs = |text: &str| {
        text.chars()
            .filter(|c| c.is_whitespace() || "'\"\\$`;|&()<>{}*?[".contains(*c))
            .count()
    };
    let named = text.vars.iter().filter(|var| var.len > 0).count();
    // Each variable's own `$` is gone.
    signs(&value.text) + named != signs(&text.text)
}

/// The command `words` with every value of its variables; as it stands where they do not show.
fn each(sets: &[Set], words: &[Word], at: usize) -> Vec<Vec<Word>> {
    if words.iter().all(|word| !word.expands) {
        return vec![words.to_vec()];
    }
    let values: Vec<Vec<Word>> = words
        .iter()
        .map(|word| known(sets, word, at, 0).unwrap_or_else(|| vec![word.clone()]))
        .collect();
    let many = values
        .iter()
        .try_fold(1usize, |many, values| many.checked_mul(values.len()));
    // Never none at all: a command that stands in the text runs.
    if many.is_none_or(|many| many == 0 || many > MOST) {
        return vec![words.to_vec()];
    }
    let mut out = vec![Vec::new()];
    for values in &values {
        out = out
            .iter()
            .flat_map(|words: &Vec<Word>| {
                values.iter().map(move |value| {
                    let mut words = words.clone();
                    words.push(value.clone());
                    words
                })
            })
            .collect();
    }
    out
}

/// What `word` may become at the command `at`; `None` where it does not show.
fn known(sets: &[Set], word: &Word, at: usize, deep: usize) -> Option<Vec<Word>> {
    if !word.expands {
        return Some(vec![word.clone()]);
    }
    if word.opaque || deep > MOST_DEEP {
        return None;
    }
    let mut out = vec![Word {
        glob: word.glob,
        ..Word::default()
    }];
    let mut from = 0;
    for var in &word.vars {
        let alone = var.len == word.text.len();
        let mut pieces = Vec::new();
        for (value, listed) in of(sets, &var.name, at, deep)? {
            if var.quoted || listed {
                pieces.push(value);
            } else if value.text.contains(char::is_whitespace) {
                // Split as bash splits it; in the middle of a word that is two words, not read here.
                if !alone {
                    return None;
                }
                pieces.extend(value.text.split_whitespace().map(globbed));
            } else {
                let found = globbed(&value.text);
                pieces.push(Word {
                    glob: found.glob || value.glob,
                    ..found
                });
            }
        }
        // Nothing at all, or only blanks: the word is gone, or names the folder itself.
        if pieces.is_empty() || pieces.iter().any(|piece| piece.text.is_empty()) {
            return None;
        }
        let before = &word.text[from..var.at];
        out = out
            .iter()
            .flat_map(|one| {
                pieces.iter().map(move |piece| Word {
                    text: format!("{}{before}{}", one.text, piece.text),
                    glob: one.glob || piece.glob,
                    ..Word::default()
                })
            })
            .collect();
        if out.len() > MOST {
            return None;
        }
        from = var.at + var.len;
    }
    for one in &mut out {
        one.text.push_str(&word.text[from..]);
    }
    Some(out)
}

fn globbed(text: &str) -> Word {
    Word {
        glob: text.contains(['*', '?', '[']),
        ..Word::plain(text)
    }
}

/// The values of the variable `name` at the command `at`, and whether each is a loop's own word.
fn of(sets: &[Set], name: &str, at: usize, deep: usize) -> Option<Vec<(Word, bool)>> {
    let given = |name: &str| {
        // Windows takes `tmp` for its own `TMP`, a shell does not.
        let is_it = !cfg!(windows) || std::env::vars_os().any(|(key, _)| key == name);
        let value = std::env::var(name).ok();
        value.filter(|value| is_it && !value.is_empty())
    };
    let mut out: Vec<(Word, bool)> = Vec::new();
    let mut before = false;
    // Read in from elsewhere it may be anything, until the text sets it again.
    let read = sets
        .iter()
        .rposition(|set| set.name == ANYTHING && set.at < at);
    if let Some((name, default)) = with_default(name) {
        let told =
            [HERE, HOME, "TMPDIR"].contains(&name) || sets.iter().any(|set| set.name == name);
        let mut out = match given(name) {
            _ if told => of(sets, name, at, deep)?,
            _ if read.is_some() => return None,
            given => given
                .map(|value| (Word::plain(value), false))
                .into_iter()
                .collect(),
        };
        if !out.iter().any(|(known, _)| known.text == default) {
            out.push((Word::plain(default), false));
        }
        return Some(out);
    }
    let again = |set: &Set| set.name == name && set.at <= at;
    if let Some(read) = read
        && !name.contains(' ')
        && sets[..read].iter().any(|set| set.name == name)
        && !sets[read..].iter().any(again)
    {
        return None;
    }
    for set in sets.iter().filter(|set| set.name == name) {
        before |= set.at <= at;
        if let Some(default) = set.own_default() {
            out.push((Word::plain(default), false));
            continue;
        }
        for value in known(sets, set.value.as_ref()?, set.at, deep + 1)? {
            if !out.iter().any(|(known, _)| *known == value) {
                out.push((value, set.listed));
            }
        }
    }
    match (out.is_empty(), name) {
        (true, HERE) => return Some(vec![(Word::plain("."), true)]),
        (true, HOME) => return Some(vec![(Word::plain(given(name)?), true)]),
        (true, "TMPDIR") => {
            let folder = std::env::temp_dir();
            return Some(vec![(Word::plain(crate::paths::text(&folder)), true)]);
        }
        (true, _) => return None,
        // Read before it is set: what it holds then does not show.
        _ if !before => return None,
        _ => {}
    }
    // Set only where a condition holds, it keeps what the environment gave it.
    if let Some(value) = given(name) {
        out.push((Word::plain(value), false));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::super::{read, texts};

    fn runs(text: &str) -> Vec<String> {
        read(text)
            .commands
            .iter()
            .filter(|words| words.iter().all(|word| !word.expands))
            .map(|words| texts(words).join(" "))
            .collect()
    }

    #[test]
    fn a_variable_becomes_every_value_the_text_gives_it() {
        assert_eq!(runs("d=web/dist; rm -rf $d"), ["rm -rf web/dist"]);
        assert_eq!(
            runs("d=web; rm -rf \"${d}/dist\" x$d"),
            ["rm -rf web/dist xweb"]
        );
        assert_eq!(
            runs("a=x; b=$a/y; if true; then b=z; fi; rm $b"),
            ["true", "fi", "rm x/y", "rm z"]
        );
        assert_eq!(
            runs("for d in web api; do rm -rf \"$d/dist\"; done"),
            [
                "for d in web api",
                "rm -rf web/dist",
                "rm -rf api/dist",
                "done"
            ]
        );
        assert_eq!(runs("export D=a E=b; rm $D$E"), ["export D=a E=b", "rm ab"]);
        assert_eq!(runs("d='a b'; rm $d"), ["rm a", "rm b"]);
        assert_eq!(
            runs("rm -rf \"$PWD/dist\" $(pwd)/x"),
            ["pwd", "rm -rf ./dist ./x"]
        );
        assert_eq!(runs("rm -rf {a,b}/c d{1,2}"), ["rm -rf a/c b/c d1 d2"]);
        assert_eq!(runs("d=x; rm -rf {$d,y}"), ["rm -rf x y"]);
        assert_eq!(
            runs("d=x; : ${d:=y}; rm $d"),
            [": x", ": y", "rm x", "rm y"]
        );
        assert_eq!(
            runs("nowhere_set=${nowhere_set:-x}; rm $nowhere_set ${nowhere_set-y}"),
            ["rm x x", "rm x y"]
        );
        // Of blanks alone the word is gone, never the command.
        assert_eq!(
            texts(&read("e=' '; git push $e").commands[0]),
            ["git", "push", "$e"]
        );
        assert_eq!(read("e=' '; echo x > $e").over.len(), 1);
        let globs = read("for f in *.log; do rm \"$f\"; done").commands;
        assert!(globs[1][1].glob && globs[1][1].text == "*.log");
        let quoted = read("d='*'; rm \"$d\" $d").commands;
        assert!(!quoted[0][1].glob && quoted[0][2].glob);
    }

    #[test]
    fn what_does_not_show_stays_a_variable() {
        for text in [
            "rm -rf $d",
            "rm -rf $d; d=x",
            "read d; rm -rf $d",
            "d=x; read d; rm -rf $d",
            "d=$(cat list); rm -rf $d",
            "d=x; d+=y; rm -rf $d",
            "d=x; ((d = 3)); rm -rf $d",
            "d=x; : ${d:=$y}; rm -rf $d",
            "d=x rm -rf $d",
            "d=$d/x; rm -rf $d",
            "d=; rm -rf $d",
            "d='a b'; rm -rf x/$d",
            "rm -rf $1",
            "rm -rf ${d%/}",
            "rm -rf {1..3}",
            "rm -rf {a,{b,c}}",
            "for d; do rm -rf $d; done",
            "local d; rm -rf $d",
            "rm -rf ~other/x",
            "dirs=(a b); rm -rf ${dirs[@]}",
        ] {
            let seen = read(text);
            let rm = |words: &&Vec<super::Word>| words[0].text == "rm";
            let words = seen.commands.iter().find(rm).unwrap();
            assert!(words.iter().any(|word| word.expands), "{text}: {words:?}");
        }
        // `{}` is a word like any other, and so is a brace left open.
        assert_eq!(runs("rm {} a{b"), ["rm {} a{b"]);
    }

    #[test]
    fn a_fresh_temporary_path_is_one_and_a_trap_runs_at_the_end() {
        for text in [
            "tmp=$(mktemp -d); rm -rf \"$tmp\"",
            "tmp=`mktemp -d -t x`; rm -rf \"$tmp\"",
            "tmp=\"$(mktemp -d \"${TMPDIR:-/tmp}/x.XXXX\")\" || exit 1; trap 'rm -rf \"$tmp\"' EXIT",
            "trap 'rm -rf \"$tmp\"' EXIT; tmp=$(mktemp -d)",
            "tmp=$(mktemp -d); trap \"rm -rf '$tmp'\" EXIT",
            "tmp=$(mktemp -d); trap \"rm -rf $tmp\" EXIT INT",
        ] {
            let seen = read(text);
            assert!(!seen.unread, "{text}");
            let last = seen.commands.iter().rfind(|words| words[0].text == "rm");
            let gone = &last.unwrap().last().unwrap();
            assert!(
                !gone.expands && gone.text.contains(".glut-fresh-"),
                "{text}: {gone:?}"
            );
        }
        assert_eq!(
            runs("trap 'git push' EXIT; ls"),
            ["trap git push EXIT", "ls", "git push"]
        );
        assert!(!read("trap - EXIT; trap '' INT").unread);
        assert!(read("trap \"rm -rf $X\" EXIT").unread);
        assert!(read("d=\"x'; git push '\"; trap \"rm '$d'\" EXIT").unread);
    }
}
