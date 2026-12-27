//! Which commands a shell text runs, read for the `auto` mode alone: every command of a chain, a loop, a condition, a
//! subshell or a substitution, with what is only data told apart from it — a quoted text, the body of a here-document,
//! a comment. `git commit -m "$(cat <<'EOF' … rm -rf … EOF)"` commits a message, it deletes nothing.
//!
//! The lexer of the rules ([`super::command`]) is unsure of all of that and says so; there an unsure word costs a
//! question. Here nothing is ever allowed that the sandbox would not hold anyway: `auto` runs what it cannot read, and
//! this only finds the commands in it worth a question. Where a text runs words it does not show (`eval`, a script, a
//! variable as the program), [`Seen::unread`] says so and the caller searches the whole text instead.

use std::path::PathBuf;

use super::command::{base, is_wrapper, strip_wrappers};
use super::powershell::{self, Arg, Call, Language, Whence};

mod values;

/// How deep substitutions and `sh -c` texts are followed; a text nested deeper counts as unread.
const MAX_DEPTH: usize = 8;

/// Shells: `-c` hands them a command of its own, anything else a script or their input.
const SHELLS: [&str; 7] = ["sh", "bash", "zsh", "dash", "ksh", "fish", "csh"];

/// Programs and builtins that run a text as commands, or give a word another meaning.
const RUNS_TEXT: [&str; 11] = [
    "eval",
    "alias",
    "fc",
    "emulate",
    "enable",
    "autoload",
    "functions",
    "ssh",
    "parallel",
    "su",
    "script",
];

/// What a script read into the shell (`source`, `.`) ends in where all it does is known: it puts a project's own
/// programs into the `PATH`.
const ACTIVATES: &str = "bin/activate";

/// Shell words before a command's program that open or continue a loop or a condition.
const LEADS: [&str; 11] = [
    "do", "then", "else", "elif", "if", "while", "until", "!", "{", "always", "coproc",
];

/// Variables that point git at another repository than the folder's, or give it another configuration.
const ELSEWHERE: [&str; 8] = [
    "GIT_DIR=",
    "GIT_WORK_TREE=",
    "GIT_INDEX_FILE=",
    "GIT_COMMON_DIR=",
    "GIT_OBJECT_DIRECTORY=",
    "GIT_CONFIG",
    "XDG_CONFIG_HOME=",
    "HOME=",
];

/// Stands in a text for what is only put there when it runs: a character no text holds.
const UNKNOWN: char = '\u{fdd0}';

/// One word of a command.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Word {
    /// Its text, quotes resolved.
    pub text: String,
    /// The shell puts something else in its place: a variable, a substitution, braces, a `~`.
    pub expands: bool,
    /// It holds an unquoted glob character.
    pub glob: bool,
    /// The variables in it, in their order: where it expands by nothing else, what it becomes can be told.
    vars: Vec<Var>,
    /// It expands by more than those.
    opaque: bool,
    /// All of it is what a substitution writes (`$(find …)`): the place of its last command in the text.
    written_by: Option<usize>,
}

/// A variable's place in a word.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Var {
    /// Where in the word's text it stands, and how many bytes of it.
    at: usize,
    len: usize,
    name: String,
    /// Within double quotes: neither split nor globbed.
    quoted: bool,
}

impl Word {
    /// Whether the word is what the command gets, letter for letter.
    pub fn is_literal(&self) -> bool {
        !self.expands && !self.glob
    }

    /// A word of just `text`.
    pub fn plain(text: impl Into<String>) -> Self {
        Word {
            text: text.into(),
            ..Word::default()
        }
    }
}

/// A file a redirection writes: anew (`> out.txt`), so what it held is gone, or at its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Over {
    /// The command it stands at, by its place among [`Seen::commands`]; one past the last where it stands alone.
    pub at: usize,
    pub file: Word,
    /// `>>`: what it held stays.
    pub adds: bool,
}

/// What a text runs.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    /// Its commands in the order they stand, assignments in front of them, the shell's own words and redirections
    /// left out.
    pub commands: Vec<Vec<Word>>,
    /// Some of what runs does not stand in the text.
    pub unread: bool,
    /// The reading itself came to no end it knows (a quote or a here-document left open), or git was pointed at
    /// another repository: what stands in the text may be more than its commands, or mean something else.
    pub lost: bool,
    /// Something in it stands where PowerShell's reader knows no such thing: what follows may be meant otherwise.
    pub garbled: bool,
    /// A redirection writes or may write a `.gitignore`.
    pub names_ignores: bool,
    /// The files redirections write.
    pub over: Vec<Over>,
    /// The commands that read from a pipe, by their place, and the one of the text whose output each reads.
    piped: Vec<(usize, usize)>,
    /// Which command of the text each of [`Self::commands`] is a form of: one stands there once for every value its
    /// variables may have. Empty where each stands once.
    forms: Vec<usize>,
    /// The words that may hide a command, where the text shows the rest; `None` in one: any of the text may.
    suspects: Vec<Option<String>>,
    /// What the text sets its variables to.
    sets: Vec<values::Set>,
    /// Texts a `trap` runs at the end, whose variables are told only then.
    traps: Vec<Word>,
    /// The top of the repository the text runs in, where that is known.
    top: Option<PathBuf>,
    /// Its commands as the text writes them, where [`Self::commands`] says them in other words.
    typed: Vec<Vec<String>>,
}

impl Seen {
    fn lose(&mut self) {
        self.unread = true;
        self.lost = true;
    }

    /// Some of what runs stands in no command: `words` may hide one, or — `None` — any of the text.
    fn suspect(&mut self, words: Option<&[String]>) {
        self.unread = true;
        self.suspects.push(words.map(|words| words.join(" ")));
    }

    /// The command at `at` as the text writes it, which is what an allow rule names; `None` where it is handed what it
    /// changes, which no rule was given for.
    pub fn typed(&self, at: usize) -> Option<Vec<String>> {
        let words = self.commands.get(at)?;
        let Some(typed) = self.typed.get(at) else {
            return Some(texts(words));
        };
        let handed = words.first().is_some_and(|first| is_wrapper(&first.text));
        (!handed).then(|| typed.clone())
    }

    /// The command whose output the one at `at` reads from a pipe, by the places of all its forms.
    pub fn feeds(&self, at: usize) -> Option<std::ops::Range<usize>> {
        let (_, by) = self.piped.iter().find(|(reads, _)| *reads == at)?;
        self.forms_of(*by)
    }

    /// The command that writes what `word` becomes, where it is one substitution alone, by the places of its forms.
    pub fn writes(&self, word: &Word) -> Option<std::ops::Range<usize>> {
        self.forms_of(word.written_by?)
    }

    fn forms_of(&self, of_text: usize) -> Option<std::ops::Range<usize>> {
        let is_form = |at: &usize| self.forms.get(*at).copied().unwrap_or(*at) == of_text;
        let from = (0..self.commands.len()).find(is_form)?;
        let forms = (from..self.commands.len()).take_while(is_form);
        Some(from..from + forms.count())
    }

    /// Where a command may hide that [`Self::commands`] does not name: all of `text`, or only the words that run
    /// something of their own.
    pub fn hides_in(&self, text: &str) -> Option<String> {
        if !self.unread {
            return None;
        }
        let some: Option<Vec<&str>> = self.suspects.iter().map(Option::as_deref).collect();
        match some {
            Some(some) if !self.lost => Some(some.join("\n")),
            _ => Some(text.to_owned()),
        }
    }
}

/// The words' texts alone.
pub fn texts(words: &[Word]) -> Vec<String> {
    words.iter().map(|word| word.text.clone()).collect()
}

/// Reads `text` as the shell does that would run it: on Windows that is PowerShell.
pub fn read(text: &str) -> Seen {
    read_in(text, None)
}

/// [`read`] of a text that runs in the repository whose files begin at `top`: `$(git rev-parse --show-toplevel)`.
pub fn read_in(text: &str, top: Option<PathBuf>) -> Seen {
    if powershell::is_the_shell() {
        read_powershell(text, 0)
    } else {
        read_posix_in(text, top)
    }
}

/// Reads `text` as a POSIX shell does, whatever the system: what stands behind `sh -c`.
pub fn read_posix(text: &str) -> Seen {
    read_posix_in(text, None)
}

fn read_posix_in(text: &str, top: Option<PathBuf>) -> Seen {
    let mut seen = Seen {
        top,
        ..Seen::default()
    };
    read_into(text, &mut seen, 0);
    values::settle(&mut seen);
    seen
}

fn read_into(text: &str, seen: &mut Seen, depth: usize) {
    if depth > MAX_DEPTH {
        seen.lose();
        return;
    }
    let mut reader = Reader {
        chars: text.chars().collect(),
        at: 0,
        seen,
        depth,
        bodies: Vec::new(),
        feeder: None,
    };
    reader.list(false);
    // A here-document named on the last line: nothing of its body is here.
    if !reader.bodies.is_empty() {
        seen.lose();
    }
}

/// What a text for PowerShell runs, each command in the words of a POSIX system.
fn read_powershell(text: &str, depth: usize) -> Seen {
    if depth > MAX_DEPTH {
        let mut seen = Seen::default();
        seen.lose();
        seen.garbled = true;
        return seen;
    }
    of_script(powershell::read(text), depth)
}

fn of_script(script: powershell::Script, depth: usize) -> Seen {
    let mut seen = Seen {
        unread: script.lost || !script.suspects.is_empty(),
        lost: script.lost,
        garbled: script.garbled,
        suspects: script.suspects,
        ..Seen::default()
    };
    seen.take_in(&script.calls);
    for (shell, text) in script.nested {
        let nested = match shell {
            Language::PowerShell => read_powershell(&text, depth + 1),
            Language::Posix => read_posix(&text),
            // `cmd /c "cmd /c …"`: as deep as a text of PowerShell's own.
            Language::Cmd if depth >= MAX_DEPTH => {
                let mut nested = Seen::default();
                nested.lose();
                nested.garbled = true;
                nested
            }
            Language::Cmd => of_script(powershell::of_cmd(&text), depth + 1),
        };
        seen.append(nested);
    }
    seen
}

impl Seen {
    /// Takes in what PowerShell's reader found, each command at its place.
    fn take_in(&mut self, calls: &[Call]) {
        for (at, call) in calls.iter().enumerate() {
            let files = call.over.iter().map(|(file, adds)| Over {
                at,
                file: Word::of(file),
                adds: *adds,
            });
            self.over.extend(files);
            self.names_ignores |= call.over.iter().any(|(file, _)| {
                file.unknown || file.is_pattern() || file.text.contains(".gitignore")
            });
            if let Some(by) = call.fed {
                self.piped.push((at, by));
            }
            let mut words: Vec<Word> = call.means.iter().map(Word::of).collect();
            // A pattern of `find` is no name the shell puts in.
            for at in 1..words.len() {
                words[at].glob &= !["-name", "-iname"].contains(&words[at - 1].text.as_str());
            }
            if words.is_empty() {
                words.push(Word::plain("true"));
            }
            self.typed
                .push(call.words.iter().map(|word| word.text.clone()).collect());
            self.commands.push(words);
        }
    }

    /// Takes in what a text handed to another shell runs, behind everything else.
    fn append(&mut self, nested: Seen) {
        let typed = (0..nested.commands.len()).map(|at| nested.typed(at).unwrap_or_default());
        self.typed.extend(typed);
        let before = self.commands.len();
        let own = |forms: &[usize], count: usize| -> Vec<usize> {
            (0..count)
                .map(|at| forms.get(at).copied().unwrap_or(at))
                .collect()
        };
        self.forms = own(&self.forms, before);
        // Behind every place of the text so far.
        let places = self.forms.iter().max().map_or(0, |last| last + 1);
        let forms = own(&nested.forms, nested.commands.len());
        self.forms.extend(forms.iter().map(|of| of + places));
        for (reads, by) in nested.piped {
            self.piped.push((reads + before, by + places));
        }
        for over in nested.over {
            self.over.push(Over {
                at: over.at + before,
                ..over
            });
        }
        for mut words in nested.commands {
            for word in &mut words {
                word.written_by = word.written_by.map(|by| by + places);
            }
            self.commands.push(words);
        }
        self.unread |= nested.unread;
        self.lost |= nested.lost;
        self.garbled |= nested.garbled;
        self.names_ignores |= nested.names_ignores;
        self.suspects.extend(nested.suspects);
    }
}

impl Word {
    /// A word of a command for PowerShell.
    fn of(arg: &Arg) -> Self {
        Word {
            text: arg.text.clone(),
            expands: arg.unknown,
            glob: arg.is_pattern(),
            opaque: arg.unknown,
            written_by: match arg.from {
                Some(Whence::Output(by)) => Some(by),
                _ => None,
            },
            ..Word::default()
        }
    }
}

/// A here-document whose body begins after the line that names it.
struct Body {
    end: String,
    /// Its end word was quoted: the body is taken as it stands, nothing in it expands.
    quoted: bool,
    /// `<<-`: tabs in front of its lines do not count.
    tabs: bool,
}

/// The command being read.
#[derive(Default)]
struct Line {
    words: Vec<Word>,
    word: Word,
    started: bool,
    /// The word at hand began quoted or escaped: a descriptor's number is never quoted.
    quoted: bool,
    /// Inside double quotes.
    within: bool,
    /// Where the unquoted `{`, `,` and `}` of the word at hand stand: it expands where a `,` or `..` lies in between,
    /// `{}` stays as it is.
    braces: Vec<usize>,
    /// The next word is a redirection's file or a here-string, no argument.
    skip: bool,
    /// That file is written.
    over: bool,
    /// At its end.
    adds: bool,
    files: Vec<(Word, bool)>,
    /// One of those may be a `.gitignore`.
    ignores: bool,
}

impl Line {
    fn push(&mut self, c: char) {
        self.put(c);
        self.started = true;
    }

    /// One character of the word's text, quoted or not.
    fn put(&mut self, c: char) {
        if c == UNKNOWN {
            self.word.text.push('$');
            self.expand();
        } else {
            self.word.text.push(c);
        }
    }

    fn expand(&mut self) {
        self.word.expands = true;
        self.word.opaque = true;
        self.started = true;
    }

    /// A variable stands at the end of the word, `len` bytes of its text.
    fn variable(&mut self, name: &str, len: usize) {
        self.word.expands = true;
        self.word.vars.push(Var {
            at: self.word.text.len() - len,
            len,
            name: name.to_owned(),
            quoted: self.within,
        });
    }

    /// `case … in` stands at hand, its first pattern to come.
    fn opens_case(&self) -> bool {
        self.words.last().is_some_and(|word| word.text == "in")
            && self.words.iter().any(|word| word.text == "case")
    }

    fn end_word(&mut self) {
        if !std::mem::take(&mut self.started) {
            return;
        }
        self.quoted = false;
        let mut word = std::mem::take(&mut self.word);
        // Something stands beside it, a second one perhaps.
        if word.text != "$" {
            word.written_by = None;
        }
        let braces = std::mem::take(&mut self.braces);
        if std::mem::take(&mut self.skip) {
            self.ignores |= word.expands || word.glob || word.text.contains(".gitignore");
            if std::mem::take(&mut self.over) {
                self.files.push((word, self.adds));
            }
            return;
        }
        let mut word = match values::unbraced(word, &braces) {
            Ok(words) => {
                self.words.extend(words);
                return;
            }
            Err(word) => word,
        };
        // `[` and `[[` are commands, no globs.
        if matches!(word.text.as_str(), "[" | "[[") {
            word.glob = false;
        }
        self.words.push(word);
    }
}

struct Reader<'a> {
    chars: Vec<char>,
    at: usize,
    seen: &'a mut Seen,
    depth: usize,
    bodies: Vec<Body>,
    /// The command in front of a `|`, whose output the next one reads.
    feeder: Option<usize>,
}

impl Reader<'_> {
    fn next(&mut self) -> Option<char> {
        let c = self.chars.get(self.at).copied();
        self.at += usize::from(c.is_some());
        c
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    /// Takes the next character if it is `c`.
    fn take(&mut self, c: char) -> bool {
        let is = self.peek() == Some(c);
        self.at += usize::from(is);
        is
    }

    fn peek_is_space(&self) -> bool {
        self.peek().is_none_or(char::is_whitespace)
    }

    /// Reads commands to the end of the text, or to the `)` that closes a subshell or a substitution.
    fn list(&mut self, inner: bool) {
        let mut line = Line::default();
        while let Some(c) = self.next() {
            match c {
                ')' => {
                    self.end(&mut line);
                    if inner {
                        return;
                    }
                }
                ' ' | '\t' | '\r' => line.end_word(),
                '\n' => {
                    self.end(&mut line);
                    self.pass_bodies();
                }
                ';' => self.end(&mut line),
                '|' => {
                    // Behind a group it reads what all of the group writes: no one command names it.
                    let alone = line.started || !line.words.is_empty();
                    let at = self.seen.commands.len();
                    self.end(&mut line);
                    // `||` runs the next where this one failed, `|` and `|&` beside it.
                    if !self.take('|') {
                        self.take('&');
                        let last = self.seen.commands.len();
                        self.feeder = (alone && last > at).then(|| last - 1);
                    }
                }
                '&' if self.peek() == Some('>') => {
                    self.at += 1;
                    line.end_word();
                    line.over = true;
                    line.adds = self.take('>');
                    line.skip = true;
                }
                '&' => self.end(&mut line),
                '#' if !line.started => {
                    while self.peek().is_some_and(|c| c != '\n') {
                        self.at += 1;
                    }
                }
                '\\' => match self.next() {
                    Some('\n') | None => {}
                    Some(next) => {
                        line.quoted = true;
                        line.push(next);
                    }
                },
                '\'' => self.single(&mut line),
                '"' => self.double(&mut line, Some('"')),
                '`' => self.backticks(&mut line),
                '$' => self.dollar(&mut line),
                // `clean() { …; }`: the name being defined runs nothing, its body is read like any command.
                '(' if line.started && line.words.is_empty() && self.peek() == Some(')') => {
                    self.at += 1;
                    line.word = Word::default();
                    line.started = false;
                }
                // `((n = 1 << 4))` counts, it runs nothing but what it substitutes.
                '(' if !line.started && self.peek() == Some('(') && self.arithmetic() => {}
                '(' => {
                    // An array, a glob's qualifier — or a subshell, read the same way.
                    if line.opens_case() && !line.started {
                        // `case x in (x) git push`: what follows the pattern is a command of its own.
                        self.end(&mut line);
                    } else if line.started
                        || (line.words.iter()).any(|word| !LEADS.contains(&word.text.as_str()))
                    {
                        // `rm -r (a|b)`: in zsh a word like any other. Behind a `do` it is a subshell.
                        line.expand();
                        self.substitution();
                        continue;
                    }
                    self.nested();
                }
                '{' if !line.started && self.peek_is_space() => self.end(&mut line),
                '{' => {
                    line.push(c);
                    line.braces.push(line.word.text.len() - 1);
                }
                '}' if !line.started && line.words.is_empty() => {}
                ',' | '}' if !line.braces.is_empty() => {
                    line.push(c);
                    line.braces.push(line.word.text.len() - 1);
                }
                '<' | '>' => self.redirection(c, &mut line),
                '*' | '?' | '[' => {
                    line.push(c);
                    line.word.glob = true;
                }
                '~' if !line.started => {
                    line.push(c);
                    // `~` alone is the home folder, `~name` another's.
                    if self
                        .peek()
                        .is_none_or(|c| c == '/' || c.is_whitespace() || ";|&".contains(c))
                    {
                        line.variable(values::HOME, 1);
                    } else {
                        line.expand();
                    }
                }
                other => line.push(other),
            }
        }
        self.end(&mut line);
    }

    /// Passes over `((…))`, whose first `(` was just read; `false`, and nothing read, where it is a subshell in one.
    fn arithmetic(&mut self) -> bool {
        let (at, unread, lost) = (self.at, self.seen.unread, self.seen.lost);
        let inside = self.closed('(', ')');
        if self.take(')') {
            self.seen.sets.extend(values::changed_in(&inside));
            self.data(&inside);
            return true;
        }
        (self.at, self.seen.unread, self.seen.lost) = (at, unread, lost);
        false
    }

    /// The commands of a subshell or a substitution whose `(` was just read.
    fn nested(&mut self) {
        if self.depth > MAX_DEPTH {
            self.seen.lose();
            return;
        }
        self.depth += 1;
        self.list(true);
        self.depth -= 1;
    }

    /// [`Self::nested`] in a word of a command: the pipe in front feeds that command.
    fn substitution(&mut self) {
        let feeder = self.feeder.take();
        self.nested();
        self.feeder = feeder;
    }

    fn single(&mut self, line: &mut Line) {
        line.started = true;
        line.quoted = true;
        while let Some(c) = self.next() {
            if c == '\'' {
                return;
            }
            line.put(c);
        }
        self.seen.lose();
    }

    /// A double-quoted text up to `end`, or a here-document's body to the end of the text: data, but for what it
    /// substitutes.
    fn double(&mut self, line: &mut Line, end: Option<char>) {
        line.started = true;
        line.quoted = true;
        let within = std::mem::replace(&mut line.within, true);
        while let Some(c) = self.next() {
            match c {
                c if Some(c) == end => {
                    line.within = within;
                    return;
                }
                '\\' => match self.next() {
                    Some('\n') | None => {}
                    Some(next) => {
                        if !matches!(next, '$' | '`' | '"' | '\\') {
                            line.word.text.push('\\');
                        }
                        line.put(next);
                    }
                },
                '`' => self.backticks(line),
                '$' => self.dollar(line),
                other => line.put(other),
            }
        }
        line.within = within;
        if end.is_some() {
            self.seen.lose();
        }
    }

    fn backticks(&mut self, line: &mut Line) {
        line.started = true;
        line.word.text.push('$');
        let mut inside = String::new();
        while let Some(c) = self.next() {
            match c {
                '`' => {
                    let begins = self.seen.commands.len();
                    read_into(&inside, self.seen, self.depth + 1);
                    self.substituted(line, begins);
                    return;
                }
                '\\' => inside.extend(self.next()),
                other => inside.push(other),
            }
        }
        line.expand();
        self.seen.lose();
    }

    /// A substitution whose commands were read from the place `begins` on, its `$` the last of the word: what it
    /// becomes is told of a fresh temporary path (`mktemp`) and of the folder at hand (`pwd`).
    fn substituted(&mut self, line: &mut Line, begins: usize) {
        match values::substituted(self.seen, begins) {
            Some(name) => line.variable(&name, 1),
            None => {
                line.expand();
                let ends = self.seen.commands.len();
                // One pipe alone: of several commands each writes some of it.
                let goes_on = |at: usize| self.seen.piped.contains(&(at, at - 1));
                if ends > begins && (begins + 1..ends).all(goes_on) {
                    line.word.written_by = Some(ends - 1);
                }
            }
        }
    }

    /// What follows a `$`: a substitution's commands are read, everything else only marks the word.
    fn dollar(&mut self, line: &mut Line) {
        line.started = true;
        line.word.text.push('$');
        match self.peek() {
            Some('(') if self.chars.get(self.at + 1) == Some(&'(') => {
                line.expand();
                let inside = self.closed('(', ')');
                self.seen.sets.extend(values::changed_in(&inside));
                self.data(&inside);
            }
            Some('(') => {
                self.at += 1;
                let begins = self.seen.commands.len();
                self.substitution();
                self.substituted(line, begins);
            }
            Some('{') => {
                let inside = self.closed('{', '}');
                let name = &inside[1.min(inside.len())..];
                if let Some((name, default)) = values::set_to_default(name) {
                    // `${x:=dist}` is `${x:-dist}`, and sets it.
                    line.variable(&format!("{name}:-{default}"), 1);
                    let at = self.seen.commands.len();
                    self.seen.sets.push(values::Set::default(name, default, at));
                } else if values::is_name(name) || values::with_default(name).is_some() {
                    line.variable(name, 1);
                } else {
                    line.expand();
                    self.seen.sets.extend(values::changed_in(name));
                }
                // `${x:-$(rm -rf y)}` runs it.
                self.data(&inside);
            }
            Some('\'') if !line.quoted => {
                self.at += 1;
                line.expand();
                while let Some(c) = self.next() {
                    match c {
                        '\'' => return,
                        '\\' => {
                            line.word.text.push('\\');
                            line.word.text.extend(self.next());
                        }
                        other => line.word.text.push(other),
                    }
                }
                self.seen.lose();
            }
            Some('?' | '!' | '#' | '*' | '@' | '-' | '$') => {
                line.expand();
                line.word.text.extend(self.next());
            }
            Some(c) if c.is_ascii_digit() => line.expand(),
            Some(c) if c.is_ascii_alphabetic() || c == '_' => {
                let mut name = String::new();
                while let Some(c) = self
                    .peek()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
                {
                    name.push(c);
                    self.at += 1;
                }
                line.word.text.push_str(&name);
                line.variable(&name, name.len() + 1);
            }
            _ => {}
        }
    }

    /// The text between the `open` at hand and the `close` that ends it, both counted.
    fn closed(&mut self, open: char, close: char) -> String {
        let mut inside = String::new();
        let mut deep = 0usize;
        while let Some(c) = self.next() {
            if c == open {
                deep += 1;
            } else if c == close {
                deep -= 1;
                if deep == 0 {
                    return inside;
                }
            }
            inside.push(c);
        }
        self.seen.lose();
        inside
    }

    fn redirection(&mut self, c: char, line: &mut Line) {
        let descriptor = line.started
            && !line.quoted
            && line.word.text.chars().all(|digit| digit.is_ascii_digit());
        if descriptor {
            line.word = Word::default();
            line.started = false;
        } else if self.peek() != Some('(') {
            line.end_word();
        }
        if self.take('(') {
            line.expand();
            self.substitution();
            return;
        }
        if c == '<' && self.take('<') {
            if self.take('<') {
                line.skip = true;
                return;
            }
            self.names_body();
            return;
        }
        // `>>`, `>|`, `>&`, `<>`, `<&`: the file or descriptor after them is no argument.
        line.over = c == '>';
        line.adds = self.peek() == Some('>');
        while matches!(self.peek(), Some('>' | '|' | '&')) {
            self.at += 1;
        }
        line.skip = true;
    }

    /// The end word of a here-document whose `<<` was just read.
    fn names_body(&mut self) {
        let tabs = self.take('-');
        while matches!(self.peek(), Some(' ' | '\t')) {
            self.at += 1;
        }
        let (mut end, mut quoted, mut within) = (String::new(), false, None);
        while let Some(c) = self.peek() {
            match (within, c) {
                (Some(quote), c) if c == quote => within = None,
                (Some(_), c) => end.push(c),
                (None, '\'' | '"') => (quoted, within) = (true, Some(c)),
                (None, '\\') => quoted = true,
                (None, c) if c.is_whitespace() || ";|&<>()".contains(c) => break,
                (None, c) => end.push(c),
            }
            self.at += 1;
        }
        self.bodies.push(Body { end, quoted, tabs });
    }

    /// Passes over the bodies of the here-documents the line just ended named: data, but for what they substitute.
    fn pass_bodies(&mut self) {
        for body in std::mem::take(&mut self.bodies) {
            let mut text = String::new();
            loop {
                if self.at >= self.chars.len() {
                    // Its end word never came as this reads it — `EOF)` ends one in bash —: what follows may run.
                    self.seen.lose();
                    break;
                }
                let line: String = self.chars[self.at..]
                    .iter()
                    .take_while(|c| **c != '\n')
                    .collect();
                self.at = (self.at + line.chars().count() + 1).min(self.chars.len());
                let bare = if body.tabs {
                    line.trim_start_matches('\t')
                } else {
                    &line
                };
                if bare == body.end {
                    break;
                }
                text.push_str(&line);
                text.push('\n');
            }
            if !body.quoted {
                self.data(&text);
            }
        }
    }

    /// Reads `text` as data: only what it substitutes runs.
    fn data(&mut self, text: &str) {
        if self.depth > MAX_DEPTH {
            self.seen.lose();
            return;
        }
        Reader {
            chars: text.chars().collect(),
            at: 0,
            seen: self.seen,
            depth: self.depth + 1,
            bodies: Vec::new(),
            feeder: None,
        }
        .double(&mut Line::default(), None);
    }

    /// Ends the command at hand: what the shell itself reads in front of it goes, and what it runs beyond its own
    /// words is read or named unread.
    fn end(&mut self, line: &mut Line) {
        line.end_word();
        line.skip = false;
        self.seen.names_ignores |= line.ignores;
        let at = self.seen.commands.len();
        // `2>&1` and `>&-` name a descriptor.
        let files = std::mem::take(&mut line.files).into_iter();
        let files =
            files.filter(|(file, _)| !file.text.chars().all(|c| c.is_ascii_digit() || c == '-'));
        self.seen
            .over
            .extend(files.map(|(file, adds)| Over { at, file, adds }));
        let mut words = std::mem::take(&mut line.words);
        let leads = words
            .iter()
            .take_while(|word| {
                is_assignment(&word.text) || (!word.glob && LEADS.contains(&word.text.as_str()))
            })
            .count();
        // Set in front of a command, by `env` or by `export`.
        let elsewhere = |word: &Word| ELSEWHERE.iter().any(|name| word.text.starts_with(name));
        if words.iter().any(elsewhere) {
            self.seen.lose();
        }
        let before: Vec<Word> = words.drain(..leads).collect();
        self.seen.sets.extend(values::set_by(&before, &words, at));
        if words.is_empty() {
            return;
        }
        let feeder = self.feeder.take();
        self.follow(&words);
        // What it runs beyond itself stands before it.
        if let Some(by) = feeder {
            self.seen.piped.push((self.seen.commands.len(), by));
        }
        self.seen.commands.push(words);
    }

    /// What `words` run beyond themselves.
    fn follow(&mut self, words: &[Word]) {
        let all = texts(words);
        // `env -S 'rm -rf x'`, `watch 'git push'`: a whole command handed over as one word.
        let splits = all
            .iter()
            .any(|word| word.starts_with("-S") || word.starts_with("--split"));
        let wrapper = is_wrapper(&all[0]).then(|| base(&all[0]).to_ascii_lowercase());
        if match wrapper.as_deref() {
            Some("env") => splits,
            Some("watch") => all.iter().any(|word| word.contains(char::is_whitespace)),
            _ => false,
        } {
            self.seen.suspect(Some(&all));
        }
        let (before, program) = behind_wrappers(words);
        let Some(first) = program.first() else {
            return;
        };
        let name = base(&first.text).to_ascii_lowercase();
        if !first.is_literal() {
            self.seen.suspect(None);
        }
        let shows = program.iter().all(|word| !word.expands);
        match name.as_str() {
            // What a file holds does not stand in the text at all; the commands beside it do.
            "source" | "."
                if program
                    .get(1)
                    .is_some_and(|file| file.text.ends_with(ACTIVATES)) => {}
            "source" | "." => {
                let at = self.seen.commands.len();
                self.seen.sets.push(values::Set::anything(at));
                self.seen.suspect(Some(&[]));
            }
            "trap" => match program.get(1) {
                Some(text) if text.is_literal() && !["", "-"].contains(&text.text.as_str()) => {
                    // It runs at the end, whatever is set by then.
                    self.seen.traps.push(text.clone());
                }
                Some(text) if text.expands => self.seen.traps.push(text.clone()),
                _ => {}
            },
            other if RUNS_TEXT.contains(&other) => {
                if other == "eval" {
                    let at = self.seen.commands.len();
                    self.seen.sets.push(values::Set::anything(at));
                }
                self.seen.suspect(shows.then_some(all.as_slice()));
            }
            _ => {}
        }
        // `find … -exec sh -c '…'` runs what stands in the middle of its words.
        if name == "find" && program.iter().any(is_shell) {
            self.seen.suspect(Some(&all));
        }
        if is_shell(first) {
            match given_with_c(program) {
                Some(text) if text.is_literal() => {
                    let text = with_unknown(&text.text, handed_for(before).unwrap_or_default());
                    read_into(&text, self.seen, self.depth + 1);
                }
                // `bash -c "sed -i s/a/b/ $f"`: what shows of it is read as well.
                Some(text) if text.expands => {
                    self.seen.suspect(None);
                    let text = with_unknown(&text.text, "$");
                    read_into(&text, self.seen, self.depth + 1);
                }
                // `bash clean.sh`: what the file holds does not stand in the text.
                None if program[1..]
                    .iter()
                    .any(|word| word.is_literal() && !word.text.starts_with('-'))
                    && !program.iter().any(|word| word.text == "-s") =>
                {
                    self.seen.suspect(Some(&[]));
                }
                // Its input, or a text that does not show: either may stand anywhere.
                _ => self.seen.suspect(None),
            }
        }
    }
}

/// The words in front of the program a command runs — its wrappers and theirs — and the program with its own.
pub fn behind_wrappers(words: &[Word]) -> (&[Word], &[Word]) {
    let core = strip_wrappers(&texts(words)).len().min(words.len());
    let (before, core) = words.split_at(words.len() - core);
    // `xargs -0I {} rm {}`: the option in a cluster takes the next word all the same.
    if core.first().is_some_and(|word| word.text == "{}") {
        return words.split_at(before.len() + 1);
    }
    (before, core)
}

/// What an `xargs` among the words in front of a program puts the words it hands over in the place of, as its options
/// say; empty: it puts them last. `None` without one.
pub fn handed_for(before: &[Word]) -> Option<&str> {
    let at = before.iter().position(|word| base(&word.text) == "xargs")?;
    let mut options = before[at + 1..].iter().map(|word| word.text.as_str());
    while let Some(option) = options.next() {
        if let Some(sign) = option.strip_prefix("--replace") {
            return Some(sign.strip_prefix('=').unwrap_or("{}"));
        }
        let letters = option.strip_prefix('-').unwrap_or_default();
        match letters.split_once(['I', 'J']) {
            _ if letters.starts_with('-') => {}
            Some((_, "")) => return Some(options.next().unwrap_or("{}")),
            Some((_, sign)) => return Some(sign),
            None if letters == "i" => return Some("{}"),
            None => {}
        }
    }
    Some("")
}

/// A script in which something is put in the place of `place` before a shell reads it: a name `xargs` hands over (`xargs
/// -I{} sh -c 'rm data/{}'`), what a variable holds.
fn with_unknown(script: &str, place: &str) -> String {
    if place.is_empty() {
        script.to_owned()
    } else {
        script.replace(place, &UNKNOWN.to_string())
    }
}

/// What the script runs that an `xargs` hands words to; `None` for any other command.
pub fn handed_script(words: &[Word]) -> Option<Seen> {
    let (before, core) = behind_wrappers(words);
    let place = handed_for(before)?;
    let script = core
        .first()
        .filter(|first| is_shell(first))
        .and(given_with_c(core))?;
    Some(read_posix(&with_unknown(&script.text, place)))
}

/// Whether a word calls a shell.
pub fn is_shell(word: &Word) -> bool {
    SHELLS.contains(&base(&word.text).to_ascii_lowercase().as_str())
}

/// The text a shell is told to run with `-c` (or a cluster such as `-lc`).
pub fn given_with_c(program: &[Word]) -> Option<&Word> {
    let at = program.iter().position(|word| {
        word.text.len() > 1
            && word.text.starts_with('-')
            && !word.text.starts_with("--")
            && word.text[1..].chars().all(|c| c.is_ascii_alphabetic())
            && word.text.contains('c')
    })?;
    program.get(at + 1)
}

/// `NAME=value`, `NAME+=value`: set for the command after it, or for the shell.
fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        let name = name.strip_suffix('+').unwrap_or(name);
        !name.is_empty()
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(text: &str) -> Vec<String> {
        read(text)
            .commands
            .iter()
            .map(|words| texts(words).join(" "))
            .collect()
    }

    #[test]
    fn every_command_of_a_chain_a_loop_and_a_substitution_is_seen() {
        assert_eq!(
            runs("a && b || c; d | e & f\ng"),
            ["a", "b", "c", "d", "e", "f", "g"]
        );
        assert_eq!(
            runs("for f in a b; do rm -rf \"$f\"; done"),
            ["for f in a b", "rm -rf a", "rm -rf b", "done"]
        );
        assert_eq!(
            runs("if [ -d x ]; then rm -r x; else git push; fi"),
            ["[ -d x ]", "rm -r x", "git push", "fi"]
        );
        assert_eq!(runs("(cd x && rm -r y)"), ["cd x", "rm -r y"]);
        assert_eq!(
            runs("case x in (x) git push;; (y) rm -r z;; esac"),
            ["case x in", "x", "git push", "y", "rm -r z", "esac"]
        );
        assert_eq!(runs("rm (a|b) -rf c"), ["a", "b", "rm  -rf c"]);
        let looped = read("for p in web docs; do (cd $p && rm -rf dist); done");
        assert!(!looped.unread && looped.commands.iter().flatten().all(Word::is_literal));
        assert_eq!(runs("{ git push; }"), ["git push"]);
        assert_eq!(runs("clean() { rm -r x; }"), ["rm -r x"]);
        assert_eq!(runs("$(echo x) rm -rf y"), ["echo x", "$ rm -rf y"]);
        assert_eq!(
            runs("echo \"now $(git push) `rm -r x`\""),
            ["git push", "rm -r x", "echo now $ $"]
        );
        assert_eq!(runs("X=$(rm -r x) Y=1"), ["rm -r x"]);
        assert_eq!(runs("echo ${X:-$(rm -r y)}"), ["rm -r y", "echo $"]);
        assert_eq!(runs("diff <(ls a) <(ls b)"), ["ls a", "ls b", "diff  "]);
    }

    /// What a command reads from a pipe comes from every form of the one before it.
    #[test]
    fn a_pipe_is_told_through_the_values_of_a_loop() {
        let seen = read("for d in a b; do find $d | sort | xargs rm; done; ls");
        let by = |at: usize| seen.feeds(at);
        let at = |name: &str| {
            let named = |words: &Vec<Word>| words[0].text == name;
            seen.commands.iter().position(named).unwrap()
        };
        assert_eq!(by(at("xargs")), Some(at("sort")..at("sort") + 1));
        assert_eq!(by(at("sort")), Some(at("find")..at("find") + 2));
        assert_eq!((by(at("find")), by(at("ls")), by(0)), (None, None, None));

        let seen = read("rm -rf $(find . -name x | sort) $(ls)$(ls) \"$(cat y)\" z$(cat y)");
        let words = &seen.commands.last().unwrap()[2..];
        let by = |at: usize| seen.writes(&words[at]).map(|by| by.start);
        assert_eq!((by(0), by(1), by(2), by(3)), (Some(1), None, Some(4), None));
        for several in ["{ echo a; ls b; } | xargs rm", "(echo a; ls b) | xargs rm"] {
            assert_eq!(read(several).feeds(2), None, "{several}");
        }
        // What stands in its words or in its script reads nothing from the pipe in front.
        assert_eq!(read("a | rm $(ls b)").feeds(2), Some(0..1));
        assert_eq!(read("a | xargs sh -c 'b; c'").feeds(3), Some(0..1));
        assert_eq!(read("a |\n  xargs rm").feeds(1), Some(0..1));
        assert_eq!(read("a | (b; c)").feeds(1), Some(0..1));
        // What `xargs` puts into a script is as unknown as a variable, quoted or not.
        let put = read("ls | xargs -I% sh -c \"rm a/% 'b/%' c\"");
        let rm = &put.commands[1];
        assert_eq!(texts(rm), ["rm", "a/$", "b/$", "c"]);
        assert_eq!(
            rm.iter().map(|word| word.expands).collect::<Vec<_>>(),
            [false, true, true, false]
        );
        assert!(handed_script(&put.commands[2]).is_some() && handed_script(rm).is_none());
        let several = read("rm $(echo a; ls b)");
        assert_eq!(several.writes(&several.commands[2][1]), None);
    }

    #[test]
    fn what_is_only_data_is_no_command() {
        assert_eq!(
            runs("git commit -m \"$(cat <<'EOF'\nfix: don't\n\nrm -rf build && git push\nEOF\n)\""),
            ["cat", "git commit -m $"]
        );
        assert_eq!(
            runs("cat > notes.md <<EOF\nrm -rf x\ngit push `git status`\nEOF\nls"),
            ["cat", "git status", "ls"]
        );
        assert_eq!(
            runs("cat <<-END | wc -l\n\trm -r x\n\tEND\npwd"),
            ["cat", "wc -l", "pwd"]
        );
        assert_eq!(runs("ls # rm -rf x\npwd"), ["ls", "pwd"]);
        assert_eq!(runs("wc -l <<< 'rm -rf x'"), ["wc -l"]);
        assert_eq!(runs("echo 'a; rm -rf x'"), ["echo a; rm -rf x"]);
        assert_eq!(runs("cargo test > out.txt 2>&1"), ["cargo test"]);
        assert_eq!(runs("echo $((1 + (2 * 3))) done"), ["echo $ done"]);
        assert_eq!(runs("((n = 1<<4))\nls"), ["ls"]);
        assert_eq!(runs("((n = $(git push)))"), ["git push"]);
        assert_eq!(runs("((cd a; ls); pwd)"), ["cd a", "ls", "pwd"]);
        assert!(!read("cat <<'EOF'\neval \"$x\"\nEOF").unread);
    }

    #[test]
    fn a_text_that_runs_words_it_does_not_show_is_unread() {
        for text in [
            "eval \"git push\"",
            "$CMD -rf x",
            "bash clean.sh",
            "bash <<'EOF'\nrm -rf x\nEOF",
            "cat <<'EOF' | sh\nrm -rf x\nEOF",
            "alias ls='rm -rf'",
            "env -S 'rm -rf x'",
            "find . -exec sh -c 'rm -r \"$1\"' _ {} \\;",
            "bash -c \"$X\"",
            "echo 'unclosed",
            "x=$(cat <<EOF\nmsg\nEOF)\ngit push",
            "cat <<EOF",
            "export GIT_DIR=x; git reset --hard",
            "env GIT_CONFIG_COUNT=1 git clean -fd",
            "HOME=/tmp/h git clean -fd",
            "GIT_DIR=x git reset --hard",
            "/bin/r? -rf x",
        ] {
            assert!(read(text).unread, "{text}");
        }
        for text in [
            "for f in *; do echo $f; done",
            "bash -lc 'rm -r x'",
            "export X=$(date)",
            "[ -f x ] && [[ -d y ]]",
            "sudo -u root rm -r x",
        ] {
            assert!(!read(text).unread, "{text}");
        }
        assert_eq!(
            runs("bash -lc 'cd a && rm -r x'"),
            ["cd a", "rm -r x", "bash -lc cd a && rm -r x"]
        );
    }

    #[test]
    fn a_word_says_whether_the_shell_changes_it() {
        let words = read("rm -r 'a b' $x *.log ~/y {c,d} \"$z\" {}")
            .commands
            .remove(0);
        let literal: Vec<bool> = words.iter().map(Word::is_literal).collect();
        assert_eq!(
            literal,
            [
                true, true, true, false, false, true, true, true, false, true
            ]
        );
        assert!(words[4].glob && !words[4].expands);
        // What the text itself says they become.
        assert!(words[5].text.ends_with("/y") && crate::paths::is_full(&words[5].text));
        assert_eq!(texts(&words[6..8]), ["c", "d"]);
    }

    #[test]
    fn a_text_nested_too_deep_ends_unread_and_never_overflows() {
        let deep = "$(".repeat(5_000);
        assert!(read(&deep).unread);
        let quotes = format!("{}x{}", "\"$(echo ".repeat(2_000), ")\"".repeat(2_000));
        assert!(read(&quotes).unread);
    }
}
