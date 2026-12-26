//! What a PowerShell text runs: on Windows it is the shell of every command (`crate::powershell`), and the gate asks
//! of it what it asks of a POSIX one elsewhere.
//!
//! One reader for both of the gate's questions: the rules' ([`analyze`], deliberately unsure) and `auto`'s
//! ([`super::seen`], which finds the commands worth a question). It reads the text as PowerShell's own parser does — a
//! word begun quoted ends with its quote, a comma makes a list, typographic quotes and dashes count as the plain ones,
//! a backtick escapes — and finds every command in it: in a script block, a substitution, a loop, a string's `$(…)`.
//! What each means is told in the terms the rest of the gate knows ([`cmdlets`]): `Remove-Item -Recurse build` is
//! `rm -r build`, `Get-ChildItem *.log | Remove-Item` a `find` that feeds an `xargs rm`. A call into .NET, a job, a
//! text run as commands is named as what the rules cannot read.

use std::collections::{HashMap, HashSet};

use super::command::{Analysis, Part, names_protected};

mod cmdlets;
#[cfg(test)]
mod tests;

#[cfg(test)]
thread_local! {
    /// A test says which shell it means, whatever system it runs on; one that says nothing means a POSIX one.
    pub(crate) static IS_THE_SHELL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the shell of a command is PowerShell.
pub(crate) fn is_the_shell() -> bool {
    #[cfg(test)]
    return IS_THE_SHELL.get();
    #[cfg(not(test))]
    cfg!(windows)
}

pub(super) use cmdlets::{changes_the_system, heavy_among, names_a_drive, of_cmd};

/// How deep texts handed to another shell are followed.
const MAX_DEPTH: usize = 4;
/// How deep script blocks, brackets and what is set to them lie in each other at most.
const MOST_NESTED: usize = 60;

const COMPOUND: &str = "a compound statement (if, foreach, function, …) in PowerShell";
const EXPANDS: &str = "a variable or another expression in a command's words";
const ENVIRONMENT: &str = "a variable of the environment";
const SETS: &str = "a variable set for a later part";
const CALLS: &str = "a call into .NET";
const JOB: &str = "a job in the background";
const RUNS_TEXT: &str = "a text or a file run as commands";
const REDEFINES: &str = "a name given to another command";
const STARTS: &str = "a program started beside the command";
const UNREADABLE: &str = "PowerShell the rules do not know";

/// Words a statement may begin with that are no command.
const KEYWORDS: [&str; 26] = [
    "if",
    "foreach",
    "for",
    "while",
    "do",
    "switch",
    "function",
    "filter",
    "try",
    "trap",
    "return",
    "exit",
    "throw",
    "break",
    "continue",
    "param",
    "begin",
    "process",
    "end",
    "dynamicparam",
    "class",
    "enum",
    "using",
    "data",
    "workflow",
    "configuration",
];

/// The keywords a loop's name may stand before.
const LOOPS: [&str; 5] = ["foreach", "for", "while", "do", "switch"];

/// What may be said of a script or a function before its parameters.
const OF_PARAMETERS: [&str; 3] = ["cmdletbinding", "outputtype", "alias"];

/// The parts a block may be made of, each with a block of its own.
const PARTS: [&str; 5] = ["begin", "process", "end", "clean", "dynamicparam"];

/// The operators that stand before a value, not between two: what else begins with a dash is a command's name.
const BEFORE_A_VALUE: [&str; 6] = ["not", "bnot", "join", "split", "csplit", "isplit"];

/// Methods of a text that only answer another one: a filter's (`{ $_.Name.EndsWith('.rs') }`).
const OF_TEXTS: [&str; 18] = [
    "contains",
    "startswith",
    "endswith",
    "split",
    "trim",
    "trimstart",
    "trimend",
    "tolower",
    "toupper",
    "tostring",
    "substring",
    "indexof",
    "lastindexof",
    "padleft",
    "padright",
    "equals",
    "compareto",
    "gettype",
];

/// Methods of `[IO.Path]` that only take a path's text apart or put one together.
const OF_NAMES: [&str; 16] = [
    "changeextension",
    "combine",
    "join",
    "getdirectoryname",
    "getextension",
    "getfilename",
    "getfilenamewithoutextension",
    "getpathroot",
    "getinvalidpathchars",
    "getinvalidfilenamechars",
    "getrandomfilename",
    "hasextension",
    "ispathrooted",
    "ispathfullyqualified",
    "endsindirectoryseparator",
    "trimendingdirectoryseparator",
];

/// Types a value is made into without anything else happening; made into any other, its class is at work: a
/// `[IO.StreamWriter]'x'` writes the file anew.
const OF_VALUES: [&str; 41] = [
    "string",
    "char",
    "bool",
    "boolean",
    "byte",
    "sbyte",
    "int",
    "int16",
    "int32",
    "int64",
    "short",
    "long",
    "uint",
    "uint16",
    "uint32",
    "uint64",
    "ushort",
    "ulong",
    "single",
    "float",
    "double",
    "decimal",
    "bigint",
    "numerics.biginteger",
    "datetime",
    "datetimeoffset",
    "timespan",
    "version",
    "semver",
    "guid",
    "regex",
    "text.regularexpressions.regex",
    "uri",
    "array",
    "object",
    "void",
    "switch",
    "hashtable",
    "ordered",
    "pscustomobject",
    "psobject",
];

/// Types whose methods only work something out.
const ONLY_COUNT: [&str; 10] = [
    "math", "string", "char", "int", "long", "double", "datetime", "timespan", "version", "guid",
];

/// Which language a text handed to another shell is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Language {
    PowerShell,
    Posix,
    /// `cmd /c`.
    Cmd,
}

/// Where a word's value comes from, by the place of the command that writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Whence {
    /// All it writes: `(Get-ChildItem *.log)`.
    Output(usize),
    /// Each of it in turn, by its full path: `$_.FullName`.
    Item(usize),
}

/// One word of a command, as PowerShell hands it on.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Arg {
    /// Its text, quotes and escapes resolved; a variable whose value does not show stands as it is written (`$x`).
    pub text: String,
    /// `-Name`, not quoted: a cmdlet's parameter.
    pub parameter: bool,
    /// What is written to it with a colon: `-Recurse:$false`.
    pub value: Option<Box<Arg>>,
    /// A comma follows: the next word belongs to the same value.
    pub listed: bool,
    /// It holds a variable, a substitution or another expression.
    pub expands: bool,
    /// What that puts there does not show.
    pub unknown: bool,
    /// A `*` in it is only that: nothing looks for names that fit.
    pub exact: bool,
    pub from: Option<Whence>,
}

impl Arg {
    /// A word of just `text`.
    pub(super) fn plain(text: impl Into<String>) -> Self {
        Arg {
            text: text.into(),
            ..Arg::default()
        }
    }

    /// One of which nothing shows.
    fn hidden() -> Self {
        Arg {
            text: "$".into(),
            expands: true,
            unknown: true,
            ..Arg::default()
        }
    }

    /// Whether names are looked for that fit it.
    pub(super) fn is_pattern(&self) -> bool {
        !self.exact && self.text.contains(['*', '?', '['])
    }
}

/// A command as it was read.
#[derive(Debug, Clone, Default)]
pub(crate) struct Call {
    /// Its words, the program first.
    pub words: Vec<Arg>,
    /// It reads from a pipe …
    pub piped: bool,
    /// … what the command at this place writes, where that shows.
    pub fed: Option<usize>,
    /// The files its redirections write, and whether at their end.
    pub over: Vec<(Arg, bool)>,
    /// What stands there is a value of its own (`'a', 'b'`), no command.
    pub literal: bool,
    /// What it does in the words of a POSIX system; empty for one that only says something.
    pub means: Vec<Arg>,
    /// It may stand in a drive that holds no files.
    pub adrift: bool,
}

/// What a text runs.
#[derive(Debug, Clone, Default)]
pub(crate) struct Script {
    pub calls: Vec<Call>,
    /// What the rules cannot read in it.
    pub why: Vec<&'static str>,
    /// The words that may hide a command; `None` in one: any of the text may.
    pub suspects: Vec<Option<String>>,
    /// The reading came to no end it knows, or git was pointed at another repository.
    pub lost: bool,
    /// Something in it stands where the reader knows no such thing: what follows may be meant otherwise.
    pub garbled: bool,
    /// Texts handed to another shell.
    pub nested: Vec<(Language, String)>,
}

/// Reads `text` as PowerShell.
pub(super) fn read(text: &str) -> Script {
    let mut reader = Reader {
        chars: text.chars().collect(),
        at: 0,
        deep: 0,
        within: 0,
        script: Script::default(),
        once: set_once(text),
        held: HashMap::new(),
        items: Vec::new(),
        value: None,
        output: None,
        opens: true,
        adrift: false,
    };
    reader.script(None);
    let mut script = reader.script;
    script.why.sort_unstable();
    script.why.dedup();
    script
}

/// What `command` does as far as the rules can tell, told like a POSIX command's.
pub(super) fn analyze(command: &str) -> Analysis {
    analyze_at(command, 0)
}

fn analyze_at(command: &str, depth: usize) -> Analysis {
    analyzed(read(command), depth)
}

fn analyzed(script: Script, depth: usize) -> Analysis {
    let mut analysis = Analysis {
        opaque: script.why,
        ..Analysis::default()
    };
    script
        .calls
        .iter()
        .for_each(|call| take_in(&mut analysis, call));
    if script.lost {
        analysis.opaque.push(UNREADABLE);
    }
    for (shell, text) in script.nested {
        analysis.opaque.push(RUNS_TEXT);
        if depth >= MAX_DEPTH {
            continue;
        }
        let nested = match shell {
            Language::PowerShell => analyze_at(&text, depth + 1),
            Language::Posix => super::command::analyze_posix(&text),
            Language::Cmd => analyzed(cmdlets::of_cmd(&text), depth + 1),
        };
        analysis.protected |= nested.protected;
        analysis.nested.push(nested);
    }
    analysis.opaque.sort_unstable();
    analysis.opaque.dedup();
    analysis
}

/// Takes one command into what the rules see.
fn take_in(analysis: &mut Analysis, call: &Call) {
    let text = |arg: &Arg| match &arg.value {
        Some(value) => format!("{}:{}", arg.text, value.text),
        None => arg.text.clone(),
    };
    let texts = |args: &[Arg]| args.iter().map(text).collect::<Vec<_>>();
    let says = || vec!["echo".to_owned()];
    for (file, _) in &call.over {
        analysis.writes.push(file.text.clone());
        if file.unknown {
            analysis.opaque.push(EXPANDS);
        }
    }
    let by_name = cmdlets::writes(&call.means);
    analysis
        .writes_by_name
        .extend(by_name.iter().map(|file| file.text.clone()));
    let words = if call.literal {
        says()
    } else {
        texts(&call.words)
    };
    let means = if call.literal || call.means.is_empty() {
        says()
    } else {
        texts(&call.means)
    };
    let mut forms = vec![means];
    forms.extend(cmdlets::full_name(&words));
    let written = call.over.iter().map(|(file, _)| file.text.as_str());
    let all = call.words.iter().map(text).collect::<Vec<_>>();
    analysis.protected |= all.iter().map(String::as_str).chain(written).any(|word| {
        names_protected(word)
            || word
                .split(['/', '\\'])
                .any(|name| name.contains(['*', '?', '[']) && may_be_protected(name))
    });
    analysis.parts.push(Part {
        words,
        forms,
        ..Part::default()
    });
}

/// Whether a pattern may match a protected name: here `*` takes a leading dot like any other sign.
fn may_be_protected(pattern: &str) -> bool {
    globset::GlobBuilder::new(pattern)
        .case_insensitive(true)
        .build()
        .map(|glob| glob.compile_matcher())
        .is_ok_and(|glob| {
            super::command::PROTECTED_NAMES
                .iter()
                .any(|name| glob.is_match(name))
        })
}

/// The variables the text sets exactly once, in small letters: only their value can be told where it is used. Where it
/// may set one without naming it so (`Set-Variable`, a text run as commands), none is.
fn set_once(text: &str) -> HashSet<String> {
    let lower = text.to_lowercase();
    let hidden = [
        "function",
        "filter",
        "param",
        "-outv",
        "-errorv",
        "-warningv",
        "-informationv",
        "-pipelinev",
        "variable",
        "[ref]",
        "iex",
        "invoke-expression",
        "-ov",
        "-ev",
        "-wv",
        "-iv",
        "-pv",
        "sv ",
        "nv ",
        "set ",
    ];
    if hidden.iter().any(|word| lower.contains(word)) {
        return HashSet::new();
    }
    let chars: Vec<char> = lower.chars().collect();
    let mut times: HashMap<String, usize> = HashMap::new();
    for (at, _) in chars.iter().enumerate().filter(|(_, c)| **c == '$') {
        let braced = chars.get(at + 1) == Some(&'{');
        let begins = at + 1 + usize::from(braced);
        let ends = |c: &&char| {
            if braced {
                **c != '}'
            } else {
                c.is_alphanumeric() || matches!(**c, '_' | ':')
            }
        };
        let name: String = chars[begins..].iter().take_while(ends).collect();
        let after = begins + name.chars().count() + usize::from(braced);
        let rest: String = chars.get(after..).unwrap_or_default().iter().collect();
        let rest = rest.trim_start();
        let counted = ["++", "--"].iter().any(|sign| rest.starts_with(sign))
            || at >= 2 && matches!(chars[at - 2..at], ['+', '+'] | ['-', '-']);
        let set = counted
            || assignment(rest).is_some()
            || rest.starts_with(',')
            || rest
                .strip_prefix("in")
                .is_some_and(|rest| rest.starts_with(|c: char| !c.is_alphanumeric()));
        if set {
            *times.entry(without_scope(&name).to_owned()).or_default() += 1;
        }
    }
    times
        .into_iter()
        .filter(|(_, times)| *times == 1)
        .map(|(name, _)| name)
        .collect()
}

/// A variable's name without the scope in front of it (`script:x`).
fn without_scope(name: &str) -> &str {
    ["script:", "global:", "local:", "private:", "variable:"]
        .iter()
        .find_map(|scope| name.strip_prefix(scope))
        .unwrap_or(name)
}

/// The sign that sets a variable at the start of `rest`, by its length.
fn assignment(rest: &str) -> Option<usize> {
    ["??=", "+=", "-=", "*=", "/=", "%=", "="]
        .iter()
        .find(|sign| rest.starts_with(**sign))
        .map(|sign| sign.len())
}

fn is_quote(c: char) -> bool {
    is_single_quote(c) || is_double_quote(c)
}

/// PowerShell takes the typographic ones for the plain ones, wherever a text begins or ends.
fn is_single_quote(c: char) -> bool {
    matches!(c, '\'' | '\u{2018}'..='\u{201b}')
}

fn is_double_quote(c: char) -> bool {
    matches!(c, '"' | '\u{201c}'..='\u{201e}')
}

fn is_dash(c: char) -> bool {
    matches!(c, '-' | '\u{2013}' | '\u{2014}' | '\u{2015}')
}

fn is_newline(c: char) -> bool {
    matches!(c, '\n' | '\r')
}

fn is_blank(c: char) -> bool {
    c.is_whitespace() && !is_newline(c)
}

/// Where a word that is not quoted ends. A `<` or `>` redirects only where a word would begin: `a>b` is one word, and
/// `a<#` begins no comment.
fn ends_word(c: char) -> bool {
    c.is_whitespace() || matches!(c, '|' | '&' | ';' | ',' | '(' | ')' | '{' | '}')
}

/// The words a program makes of a line handed to it whole.
fn apart(line: &str) -> Vec<String> {
    let (mut words, mut word) = (Vec::new(), String::new());
    let (mut quoted, mut begun) = (false, false);
    for c in line.chars() {
        if c == '"' {
            quoted = !quoted;
            begun = true;
        } else if quoted || !c.is_whitespace() {
            word.push(c);
            begun = true;
        } else if std::mem::take(&mut begun) {
            words.push(std::mem::take(&mut word));
        }
    }
    if begun {
        words.push(word);
    }
    words
}

/// What a variable of the text holds.
#[derive(Debug, Clone)]
enum Held {
    Text(String),
    From(Whence),
}

struct Reader {
    chars: Vec<char>,
    at: usize,
    /// How deep the reading itself stands.
    deep: usize,
    /// How many blocks and brackets lie around what is read, the text itself the first.
    within: usize,
    script: Script,
    /// The variables the text sets once.
    once: HashSet<String>,
    held: HashMap<String, Held>,
    /// Which command writes what `$_` stands for, in each block around.
    items: Vec<Option<usize>>,
    /// The one value the statement at hand is, where it is no more than that.
    value: Option<Arg>,
    /// The command whose output the statement at hand is.
    output: Option<usize>,
    /// Nothing but its parameters and its parts stands before what comes next in its block.
    opens: bool,
    /// The text went to a drive that holds no files (`cd HKCU:\`): a name without one is looked for there.
    adrift: bool,
}

impl Reader {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn peek_at(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.at + ahead).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += 1;
        Some(c)
    }

    fn starts_with(&self, text: &str) -> bool {
        text.chars()
            .enumerate()
            .all(|(ahead, c)| self.peek_at(ahead) == Some(c))
    }

    fn take(&mut self, text: &str) -> bool {
        let there = self.starts_with(text);
        if there {
            self.at += text.chars().count();
        }
        there
    }

    fn why(&mut self, why: &'static str) {
        self.script.why.push(why);
    }

    /// Whatever the reader does not know for sure ends here, never in a guess.
    fn lose(&mut self) {
        self.script.lost = true;
        self.script.garbled = true;
    }

    /// Passes over blanks and comments; `lines`: over the ends of lines too.
    fn blank(&mut self, lines: bool) {
        while let Some(c) = self.peek() {
            if is_blank(c) || lines && is_newline(c) {
                self.at += 1;
            } else if c == '`' && self.peek_at(1).is_some_and(char::is_whitespace) {
                self.at += if self.starts_with("`\r\n") { 3 } else { 2 };
            } else if self.take("<#") {
                while self.at < self.chars.len() && !self.starts_with("#>") {
                    self.at += 1;
                }
                if !self.take("#>") {
                    self.lose();
                }
            } else if c == '#' {
                while self.peek().is_some_and(|c| !is_newline(c)) {
                    self.at += 1;
                }
            } else {
                return;
            }
        }
    }

    /// Reads the statements of a script or of a block handed about, which may begin with parameters and parts.
    fn script(&mut self, end: Option<char>) {
        self.opens = true;
        self.statements(end);
    }

    /// Reads statements up to `end`, or to the end of the text.
    fn statements(&mut self, end: Option<char>) {
        self.within += 1;
        loop {
            self.blank(true);
            match self.peek() {
                None => {
                    if end.is_some() {
                        self.lose();
                    }
                    break;
                }
                Some(c) if Some(c) == end => {
                    self.at += 1;
                    break;
                }
                Some(';') => {
                    self.at += 1;
                    self.opens = false;
                }
                Some(_) => {
                    let begins = self.at;
                    self.statement();
                    if self.at == begins {
                        // Nothing PowerShell would read here either.
                        self.lose();
                        self.at += 1;
                    }
                }
            }
        }
        self.within -= 1;
    }

    /// Goes one step deeper; `false` where that is too deep to read on, and nothing more is.
    fn deeper(&mut self) -> bool {
        if self.deep >= MOST_NESTED {
            self.lose();
            self.at = self.chars.len();
            return false;
        }
        self.deep += 1;
        true
    }

    /// Reads one statement; [`Self::output`] and [`Self::value`] say what it is.
    fn statement(&mut self) {
        self.output = None;
        self.value = None;
        if self.deeper() {
            self.whole_statement();
            self.deep -= 1;
        }
    }

    fn whole_statement(&mut self) {
        if self.peek() == Some(':') {
            // `:outer foreach (…)`: a loop's name. Before anything else it is a command's.
            let begins = self.at;
            self.at += 1 + self.name_ahead(1);
            self.blank(true);
            if let Some(word) = self.keyword_of(&LOOPS) {
                self.opens = false;
                self.compound(&word);
                self.output = None;
                self.value = None;
                return;
            }
            self.at = begins;
        }
        if self.opens {
            self.said_of_parameters();
        }
        let word = self.keyword();
        self.opens = false;
        if let Some(word) = word {
            self.compound(&word);
            self.output = None;
            self.value = None;
            self.opens = word == "param" || PARTS.contains(&word.as_str());
            return;
        }
        self.chain();
        self.opens = false;
    }

    /// Passes over what is said of a script before its parameters (`[CmdletBinding()] param(…)`).
    fn said_of_parameters(&mut self) {
        let begins = self.at;
        while self.peek() == Some('[') {
            if !self.said_plainly() {
                self.at = begins;
                return;
            }
            self.blank(true);
        }
        let param = self.at;
        let said_of_them = self.keyword_of(&["param"]).is_some();
        self.at = if said_of_them { param } else { begins };
    }

    /// Passes over one of [`OF_PARAMETERS`] in its square brackets; `false` where it holds more than plain words.
    fn said_plainly(&mut self) -> bool {
        self.at += 1;
        let name = self.name_ahead(0);
        let named: String = self.chars[self.at..self.at + name].iter().collect();
        self.at += name;
        if !OF_PARAMETERS.contains(&named.to_ascii_lowercase().as_str()) || !self.take("(") {
            return false;
        }
        // Closed in the order they were opened, each text by the sign it began with.
        let mut open = vec![')'];
        while let Some(until) = open.last().copied() {
            match self.next().unwrap_or('\0') {
                c if c == until => {
                    open.pop();
                }
                c @ ('\'' | '"') if !is_quote(until) => open.push(c),
                '[' if !is_quote(until) => open.push(']'),
                '$' if until == ')' => {
                    let name = self.name_ahead(0);
                    let named: String = self.chars[self.at..self.at + name].iter().collect();
                    if !["true", "false"].contains(&named.to_ascii_lowercase().as_str()) {
                        return false;
                    }
                }
                c if c.is_alphanumeric() || is_blank(c) || "_-.,=".contains(c) => {}
                _ => return false,
            }
        }
        self.take("]")
    }

    /// How many signs from `ahead` on make a plain name.
    fn name_ahead(&self, ahead: usize) -> usize {
        self.chars[self.chars.len().min(self.at + ahead)..]
            .iter()
            .take_while(|c| c.is_alphanumeric() || **c == '_')
            .count()
    }

    /// Reads pipelines joined by `&&` and `||`: what a condition is, where no keyword counts.
    fn chain(&mut self) {
        let output = self.pipeline();
        self.output = output;
        loop {
            self.blank(false);
            if self.take("&&") || self.take("||") {
                self.blank(true);
                self.pipeline();
                self.output = None;
                self.value = None;
            } else if self.peek() == Some('&') {
                self.at += 1;
                self.why(JOB);
                self.output = None;
                return;
            } else {
                return;
            }
        }
    }

    /// The keyword the statement at hand begins with, passed over.
    fn keyword(&mut self) -> Option<String> {
        let word = self.keyword_of(&KEYWORDS)?;
        let begins = self.at;
        let with = match word.as_str() {
            "param" => '(',
            word if PARTS.contains(&word) => '{',
            _ => return Some(word),
        };
        // Without its bracket, or behind anything else in its block, it is a command's name.
        self.blank(true);
        if self.peek() != Some(with) {
            self.at = begins - word.len();
            return None;
        }
        self.at = begins;
        if !self.opens {
            self.lose();
        }
        Some(word)
    }

    /// One of `keywords`, where it comes next, passed over.
    fn keyword_of(&mut self, keywords: &[&str]) -> Option<String> {
        let letters: String = self.chars[self.at..]
            .iter()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        let after = self.peek_at(letters.len());
        let word = letters.to_ascii_lowercase();
        if !after.is_none_or(ends_word) || !keywords.contains(&word.as_str()) {
            return None;
        }
        self.at += letters.len();
        Some(word)
    }

    /// What goes on with the statement `word` began (`else`, `catch`), where it comes next.
    fn goes_on(&mut self, word: &str) -> bool {
        let with: &[&str] = match word {
            "if" => &["elseif", "else"],
            "try" => &["catch", "finally"],
            "do" => &["while", "until"],
            _ => return false,
        };
        let begins = self.at;
        self.blank(true);
        let Some(next) = self.keyword_of(with) else {
            self.at = begins;
            return false;
        };
        self.blank(true);
        self.part(&next);
        // A loop ends with its condition; every other may go on once more.
        word != "do"
    }

    fn compound(&mut self, word: &str) {
        self.why(COMPOUND);
        self.blank(false);
        match word {
            "return" | "exit" | "throw" => {
                if self
                    .peek()
                    .is_some_and(|c| !is_newline(c) && !ends_word(c) || c == '(')
                    && self.deeper()
                {
                    self.chain();
                    self.deep -= 1;
                }
            }
            "break" | "continue" => {
                let name = self.name_ahead(0);
                if self.peek_at(name).is_none_or(ends_word) {
                    self.at += name;
                } else {
                    self.lose();
                    self.word(false);
                }
            }
            // What these hold is no list of statements: whatever stands there may be meant otherwise.
            "class" | "enum" | "using" | "data" | "workflow" | "configuration" => {
                self.lose();
                self.script.suspects.push(None);
                while self.peek().is_some_and(|c| !is_newline(c) && c != '{') {
                    self.at += 1;
                }
                self.body(false);
            }
            _ => {
                self.blank(true);
                self.part(word);
                while self.goes_on(word) {}
            }
        }
    }

    /// One part of a compound statement behind its keyword `word`: a name or options, a condition, a block.
    fn part(&mut self, word: &str) {
        if matches!(word, "function" | "filter" | "switch" | "foreach" | "for") {
            // The function's name, or an option (`switch -Regex`).
            while let Some(c) = self.peek().filter(|c| !matches!(c, '(' | '{')) {
                let begins = self.at;
                if word == "switch" && (is_quote(c) || c == '$') {
                    // `switch -File $log { … }`.
                    self.word(false);
                }
                while let Some(c) = self.peek().filter(|c| !ends_word(*c)) {
                    if !c.is_alphanumeric() && !matches!(c, '-' | '_' | ':' | '.' | '\\' | '/') {
                        self.lose();
                    }
                    self.at += 1;
                }
                self.blank(true);
                if self.at == begins {
                    self.lose();
                    break;
                }
            }
        }
        // `catch [IO.IOException]`, `trap [Exception]`.
        while self.peek() == Some('[') {
            self.of_type();
            self.blank(true);
            if self.peek() == Some(',') {
                self.at += 1;
                self.blank(true);
            }
        }
        if self.peek() == Some('(') {
            self.at += 1;
            if word == "foreach" {
                self.each_of();
            } else if matches!(word, "if" | "elseif" | "while" | "until" | "switch") {
                self.condition();
            } else {
                self.statements(Some(')'));
            }
        }
        match word {
            "switch" => self.clauses(),
            "until" => {}
            _ => self.body(matches!(word, "function" | "filter")),
        }
    }

    /// What a `switch` does in each case: `'a' { … } default { … }`.
    fn clauses(&mut self) {
        self.blank(true);
        if !self.take("{") {
            return self.lose();
        }
        loop {
            self.blank(true);
            if self.take("}") {
                return;
            }
            if self.word(false).is_none() {
                return self.lose();
            }
            self.blank(true);
            if self.peek() != Some('{') {
                return self.lose();
            }
            self.body(false);
        }
    }

    /// The `{…}` that belongs to what was just read, where one comes next: a `script` of its own, or statements.
    fn body(&mut self, script: bool) {
        let begins = self.at;
        self.blank(true);
        if self.peek() == Some('{') {
            self.at += 1;
            self.opens = script;
            self.statements(Some('}'));
        } else {
            self.at = begins;
        }
    }

    /// A condition, its bracket passed.
    fn condition(&mut self) {
        if self.deeper() {
            self.within += 1;
            self.blank(true);
            self.chain();
            self.within -= 1;
            self.deep -= 1;
        }
        self.blank(true);
        if !self.take(")") {
            self.statements(Some(')'));
        }
    }

    /// `$x in <what>)` of a loop: each time `$x` is one of what that writes.
    fn each_of(&mut self) {
        self.blank(true);
        let name = (self.peek() == Some('$')).then(|| {
            self.at += 1;
            self.name()
        });
        self.blank(true);
        let of: String = self.chars[self.at..].iter().take(2).collect();
        if !of.eq_ignore_ascii_case("in") {
            self.lose();
            return self.statements(Some(')'));
        }
        self.at += 2;
        self.blank(true);
        self.output = None;
        self.value = None;
        if self.deeper() {
            self.chain();
            self.deep -= 1;
        }
        let by = self.output;
        if let (Some(name), Some(by)) = (name, by) {
            let name = without_scope(&name.to_lowercase()).to_owned();
            if self.once.contains(&name) {
                self.held.insert(name, Held::From(Whence::Item(by)));
            }
        }
        self.statements(Some(')'));
    }

    /// Reads commands joined by pipes; the last one's place, where all it writes is what the pipeline is.
    fn pipeline(&mut self) -> Option<usize> {
        let (mut piped, mut fed) = (false, None);
        loop {
            self.blank(piped);
            let out = self.element(piped, fed);
            let begins = self.at;
            // A line that begins with a pipe goes on with the one before (PowerShell 7; the older one reads nothing).
            self.blank(true);
            if self.peek() == Some('|') && self.peek_at(1) != Some('|') {
                self.at += 1;
                self.value = None;
                (piped, fed) = (true, out);
                continue;
            }
            self.at = begins;
            return out;
        }
    }

    /// One command or value of a pipeline, and the place it was put at.
    fn element(&mut self, piped: bool, fed: Option<usize>) -> Option<usize> {
        let c = self.peek()?;
        let call = Call {
            piped,
            fed,
            ..Call::default()
        };
        let calls = |c: Option<char>| {
            c.is_none_or(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '$' | '{' | '('))
        };
        if self.redirects() || self.starts_with("1>&") {
            // Nothing a command begins with: what PowerShell makes of it is its own.
            self.lose();
        }
        match c {
            '&' if self.peek_at(1) != Some('&') => {
                self.at += 1;
                self.blank(false);
                self.command(call, false)
            }
            '.' if calls(self.peek_at(1)) => {
                self.at += 1;
                self.blank(false);
                if self.peek() != Some('{') {
                    // A file read into the shell: what it holds does not stand in the text.
                    self.why(RUNS_TEXT);
                    self.script.suspects.push(Some(String::new()));
                    self.held.clear();
                    self.once.clear();
                }
                self.command(call, false)
            }
            '<' | '>' => None,
            _ if ends_word(c) && !matches!(c, '(' | '{' | ',') => None,
            _ if self.begins_value() => self.expression(call),
            _ => self.command(call, true),
        }
    }

    /// Reads a command as [`Self::whole_command`] does. What it writes shows by its place alone, never by a value that
    /// stands in one of its words.
    fn command(&mut self, call: Call, by_name: bool) -> Option<usize> {
        let place = self.whole_command(call, by_name);
        self.value = None;
        place
    }

    /// Whether what comes next is a value, not a command's name.
    fn begins_value(&mut self) -> bool {
        let Some(c) = self.peek() else {
            return false;
        };
        if is_dash(c) {
            let name: String = self.chars[self.at + 1..]
                .iter()
                .take_while(|c| c.is_alphanumeric())
                .collect();
            self.signed();
            return !name.starts_with(char::is_alphabetic)
                || BEFORE_A_VALUE.contains(&name.to_lowercase().as_str());
        }
        if c == '+' {
            self.signed();
        }
        if c == '!' && self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) {
            // A word like any other, where a name behind it is none.
            self.lose();
        }
        if c == '$' {
            return self.peek_at(1).is_some_and(|c| {
                c.is_alphanumeric() || matches!(c, '_' | ':' | '{' | '(' | '$' | '^' | '?')
            });
        }
        if is_quote(c) || matches!(c, '(' | '@' | '[' | '{' | '!' | '+' | ',') {
            return true;
        }
        if !c.is_ascii_digit() && !(c == '.' && self.peek_at(1).is_some_and(|c| c.is_ascii_digit()))
        {
            return false;
        }
        // `7z` is a program, `7kb`, `0x1f` and `1..9` are values.
        let (is_value, newer) = self.number_ahead(0);
        let of_program = |c: &char| c.is_alphanumeric() || "._-/\\".contains(*c);
        if newer
            || !is_value
                && !self.chars[self.at..]
                    .iter()
                    .take_while(|c| !ends_word(**c))
                    .all(of_program)
        {
            // The older PowerShell knows fewer kinds of numbers.
            self.lose();
        }
        is_value
    }

    /// Whether a number stands `ahead` signs on and nothing that makes it a word, and whether the newer PowerShell
    /// alone knows one of its kind.
    fn number_ahead(&self, ahead: usize) -> (bool, bool) {
        let number: String = self.chars[self.at + ahead..]
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric() || **c == '.')
            .collect();
        let ends = |c: char| ends_word(c) || is_dash(c) || "+*/%=!<>]#".contains(c);
        let behind = self.peek_at(ahead + number.len());
        let is_value = is_number(&number) && behind.is_none_or(ends);
        let newer = number.contains(['u', 's', 'y', 'n']) && !number.starts_with("0x");
        (is_value, is_value && newer)
    }

    /// Gives up where a `+` or a `-` begins a word, not a value.
    fn signed(&mut self) {
        let digits = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
        let after = self.peek_at(1);
        if after == Some('=')
            || (digits(after) || after == Some('.') && digits(self.peek_at(2)))
                && self.number_ahead(1) != (true, false)
        {
            self.lose();
        }
    }

    /// The name of a command that begins with neither a quote nor a sign: a `$` in it is only that, and nothing in it
    /// is run.
    fn command_name(&mut self) -> Arg {
        let mut name = Arg::default();
        if self.begins_apart(&mut name) {
            return name;
        }
        while let Some(c) = self.peek().filter(|c| !ends_word(*c)) {
            let begins = self.at;
            self.at += 1;
            if c == '`' {
                if name.text.starts_with(is_dash) {
                    self.lose();
                }
                self.escaped(&mut name);
            } else if c == '$' && self.peek() == Some('{') {
                self.name();
                name.text.extend(&self.chars[begins..self.at]);
            } else if c == '$' && self.peek() == Some('$') {
                self.at += 1;
                name.text.push_str("$$");
            } else if c == '$' && self.peek() == Some('(') || is_quote(c) {
                if c == '$' {
                    self.lose();
                }
                let before = self.script.calls.len();
                let mut piece = Arg::default();
                if is_single_quote(c) {
                    self.single(&mut piece);
                } else if is_quote(c) {
                    self.double(&mut piece);
                } else {
                    self.dollar(&mut piece);
                }
                self.script.calls.truncate(before);
                if piece.expands {
                    self.lose();
                    let raw = self.chars[begins..self.at].iter();
                    name.text.extend(raw.filter(|c| !is_quote(**c)));
                } else {
                    name.text.push_str(&piece.text);
                }
            } else {
                name.text.push(c);
            }
        }
        name
    }

    /// Reads what PowerShell reads otherwise where a word begins with it: a `]` is a word of its own, and the sign
    /// behind `:name` stands for itself, a quote too. `true` where the word ends with it.
    fn begins_apart(&mut self, word: &mut Arg) -> bool {
        if self.peek() == Some(']') {
            self.at += 1;
            word.text.push(']');
            return true;
        }
        let named = |c: char| c.is_alphabetic() || c == '_';
        if self.peek() == Some(':') && self.peek_at(1).is_some_and(named) {
            let mut upto = 1 + self.name_ahead(1);
            if !self.peek_at(upto).is_none_or(ends_word) {
                upto += 1;
            }
            word.text.extend(&self.chars[self.at..self.at + upto]);
            self.at += upto;
        }
        false
    }

    /// Reads a command, its name first, and takes it in; `by_name`: not behind a `&` or a `.`.
    fn whole_command(&mut self, mut call: Call, by_name: bool) -> Option<usize> {
        if self.redirects() || self.starts_with("1>") || self.peek().is_some_and(is_dash) {
            self.lose();
        }
        let name = if by_name {
            Some(self.command_name())
        } else {
            self.word(true)
        };
        let Some(name) = name else {
            self.lose();
            return None;
        };
        call.words.push(name);
        if call.piped {
            self.items.push(call.fed);
        }
        loop {
            self.blank(false);
            let Some(c) = self.peek() else { break };
            if self.redirection(&mut call) {
                continue;
            }
            match c {
                ',' => {
                    self.at += 1;
                    self.blank(true);
                    if let Some(last) = call.words.last_mut() {
                        last.listed = true;
                    }
                }
                '<' => {
                    self.lose();
                    self.at += 1;
                }
                _ if self.stops_reading() => {
                    // Handed on as it stands, but for what `cmd` would put into it.
                    if !self.starts_with("--%") || call.words.last().is_some_and(|word| word.listed)
                    {
                        self.lose();
                    }
                    self.at += 3;
                    let rest = self.verbatim();
                    self.why(UNREADABLE);
                    call.words.extend(apart(&rest).into_iter().map(|word| Arg {
                        unknown: word.contains('%'),
                        ..Arg::plain(word)
                    }));
                }
                '(' | '{' => call.words.extend(self.word(false)),
                _ if is_newline(c) || ends_word(c) => break,
                _ => {
                    let Some(word) = self.word(false) else {
                        break;
                    };
                    if word.text == "--%" && !word.unknown {
                        // Written with quotes in it, PowerShell takes it for the sign all the same.
                        self.lose();
                    }
                    let names_no_more = call
                        .words
                        .iter()
                        .any(|word| word.parameter && word.text == cmdlets::NO_MORE)
                        || call.words.last().is_some_and(|word| word.listed);
                    match word.value {
                        // Where no parameter may stand, its colon ends a word.
                        Some(value) if names_no_more => {
                            call.words.push(Arg::plain(format!("{}:", word.text)));
                            call.words.push(*value);
                        }
                        value => call.words.push(Arg { value, ..word }),
                    }
                }
            }
        }
        if call.piped {
            self.items.pop();
        }
        self.take_in(call)
    }

    /// Whether a `--%` comes next; written with another dash it may be one or not.
    fn stops_reading(&self) -> bool {
        self.peek().is_some_and(is_dash)
            && self.peek_at(1).is_some_and(is_dash)
            && self.peek_at(2) == Some('%')
            && self.peek_at(3).is_none_or(ends_word)
    }

    /// What stands behind a `--%`, up to the line's end, a pipe or a `&&` outside quotes.
    fn verbatim(&mut self) -> String {
        let begins = self.at;
        let mut quoted = false;
        while let Some(c) = self.peek().filter(|c| !is_newline(*c)) {
            if !quoted && (c == '|' || self.starts_with("&&")) {
                break;
            }
            quoted ^= c == '"';
            self.at += 1;
        }
        self.chars[begins..self.at].iter().collect()
    }

    /// Whether a redirection of one of the channels comes next (`2>`, `*>`).
    fn redirects(&self) -> bool {
        self.peek()
            .is_some_and(|c| matches!(c, '2'..='6' | '*') && self.peek_at(1) == Some('>'))
    }

    /// Reads a redirection of `call`, where one comes next.
    fn redirection(&mut self, call: &mut Call) -> bool {
        let stream = self.redirects() || self.starts_with("1>");
        if self.peek_at(usize::from(stream)) != Some('>') {
            return false;
        }
        self.at += usize::from(stream) + 1;
        let adds = self.take(">");
        if self.peek() == Some('&') {
            // `2>&1`: into another of its channels.
            if !matches!(self.peek_at(1), Some('1' | '2')) {
                self.lose();
            }
            self.at += 2;
            return true;
        }
        self.blank(false);
        let begins = self.at;
        let file = self.word(false);
        let written: String = self.chars[begins..self.at].iter().collect();
        if file.as_ref().is_some_and(|file| file.value.is_some()) {
            // `> -a:b`: the file is `-a:`, what stands behind it a word of the command.
            self.lose();
        }
        match file {
            Some(file) if is_nowhere(&written) && !file.unknown => {}
            Some(file) => call.over.push((cmdlets::path(&file), adds)),
            None => self.lose(),
        }
        true
    }

    /// Takes a command in with what it means; its place.
    fn take_in(&mut self, mut call: Call) -> Option<usize> {
        for word in &mut call.words {
            // `$_` alone is a file's name without its folder, or what the text itself lists.
            if let Some(Whence::Item(by)) = word.from
                && !word.text.contains('.')
                && !self.script.calls[by].literal
            {
                word.from = None;
            }
        }
        let kept = cmdlets::keeps(&call);
        if !kept.is_empty() {
            self.why(SETS);
            self.held.clear();
            self.once.clear();
        }
        let a_name = |arg: &Arg| {
            let name = arg.text.trim_start_matches('+');
            !arg.unknown && name.chars().all(|c| c.is_alphanumeric() || c == '_')
        };
        let files = kept.iter().filter(|name| !a_name(name));
        call.over
            .extend(files.map(|file| (cmdlets::slashed(file), false)));
        let files = call.fed.is_some_and(|by| self.names_files(by));
        call.adrift = self.adrift;
        let meant = cmdlets::meaning(&call, files);
        self.adrift |= meant.adrift;
        call.over.extend(meant.over);
        let hides = call.words.first().is_none_or(|name| name.unknown);
        if hides {
            self.script.suspects.push(None);
        }
        if meant.words_matter
            && call
                .words
                .iter()
                .any(|word| word.expands || of(word).expands)
        {
            self.why(EXPANDS);
        }
        if let Some(why) = meant.why {
            self.why(why);
        }
        if let Some(suspect) = meant.suspect {
            self.script.suspects.push(suspect);
        }
        self.script.nested.extend(meant.nested);
        if meant.elsewhere {
            self.script.lost = true;
        }
        call.means = meant.words;
        let whence = call.means.iter().find_map(|word| match word.from {
            Some(Whence::Item(by)) => Some(by),
            _ => None,
        });
        if whence.is_some() {
            call.fed = whence;
        }
        self.script.calls.push(call);
        Some(self.script.calls.len() - 1)
    }

    /// Whether what the command at `by` writes are files, not lines of text.
    fn names_files(&self, by: usize) -> bool {
        let mut call = self.script.calls.get(by);
        while let Some(at) = call {
            match at.means.first().map(|word| word.text.as_str()) {
                Some("find") => return !at.literal,
                Some("head") => call = at.fed.and_then(|by| self.script.calls.get(by)),
                _ => return false,
            }
        }
        false
    }

    /// Reads one word of a command; `first`: its name.
    fn word(&mut self, first: bool) -> Option<Arg> {
        let c = self.peek()?;
        if is_dash(c)
            && !first
            && self
                .peek_at(1)
                .is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '?'))
        {
            return Some(self.parameter());
        }
        if !first
            && is_dash(c)
            && self.peek_at(1).is_some_and(is_dash)
            && self.peek_at(2).is_none_or(ends_word)
        {
            self.at += 2;
            return Some(Arg {
                parameter: true,
                ..Arg::plain(cmdlets::NO_MORE)
            });
        }
        match c {
            '(' | '{' => Some(self.value()),
            '@' if self
                .peek_at(1)
                .is_some_and(|c| matches!(c, '(' | '{') || is_quote(c)) =>
            {
                Some(self.value())
            }
            '@' if self
                .peek_at(1)
                .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | ':')) =>
            {
                let begins = self.at;
                self.at += 1;
                self.take(":");
                self.name();
                if self.starts_with("::")
                    || self
                        .peek()
                        .is_none_or(|c| ends_word(c) || matches!(c, '.' | '['))
                {
                    // `@options`: words the text does not show, the names of parameters among them.
                    self.why(EXPANDS);
                    return Some(Arg::hidden());
                }
                // `@types/node`.
                self.at = begins;
                let mut word = Arg::default();
                self.bare(&mut word);
                Some(word)
            }
            _ if is_quote(c) => Some(self.value()),
            '$' if self.peek_at(1) == Some('(') => Some(self.value()),
            '$' => {
                // `$x` alone or with a member is a value, `$x\bin` a word that begins with it.
                let begins = self.at;
                self.at += 1;
                let name = self.name();
                let after = self.peek();
                // The newer PowerShell ends it before a `=` as well.
                let joined = name.is_empty()
                    || matches!(name.as_str(), "$" | "^" | "?") && !after.is_none_or(ends_word)
                    || !self.starts_with("::")
                        && after.is_some_and(|c| !ends_word(c) && !matches!(c, '.' | '[' | '='));
                self.at = begins;
                if joined {
                    let mut word = Arg::default();
                    self.bare(&mut word);
                    Some(word)
                } else {
                    Some(self.value())
                }
            }
            '<' | '>' => None,
            _ if ends_word(c) => None,
            '.' if self
                .peek_at(1)
                .is_some_and(|c| matches!(c, '$' | '"' | '\'')) =>
            {
                // `."git"` is two words, the first of them the folder at hand.
                self.at += 1;
                Some(Arg::plain("."))
            }
            _ => {
                let mut word = Arg::default();
                if c == '@' && self.peek_at(1) == Some('$') {
                    self.lose();
                }
                if is_dash(c)
                    && self.peek_at(1).is_some_and(is_dash)
                    && self.peek_at(2).is_some_and(is_quote)
                {
                    self.lose();
                }
                if !self.begins_apart(&mut word) {
                    self.bare(&mut word);
                }
                Some(word)
            }
        }
    }

    /// `-Name`, with what stands behind its colon.
    fn parameter(&mut self) -> Arg {
        let dash = self.next().unwrap_or('-');
        let mut arg = Arg {
            text: "-".into(),
            parameter: true,
            ..Arg::default()
        };
        // What it is made of stands for itself, a `$` too; behind a `.` or a `[` begins the next word.
        while let Some(c) = self
            .peek()
            .filter(|c| !ends_word(*c) && !matches!(c, ':' | '.' | '['))
        {
            if is_quote(c) {
                // No name of a parameter: a word like any other (`-I"$dir"`).
                arg.parameter = false;
                arg.text.replace_range(..1, &dash.to_string());
                self.bare(&mut arg);
                return arg;
            }
            arg.text.push(c);
            self.at += 1;
        }
        if self.peek() == Some(':') {
            self.at += 1;
            self.blank(false);
            let value = if self.peek().is_some_and(is_dash) {
                let mut value = Arg::default();
                let begins = self.at + 1;
                self.bare(&mut value);
                if begins + self.name_ahead(0) < self.at
                    && self.chars[begins..self.at]
                        .iter()
                        .any(|c| !c.is_alphanumeric())
                {
                    self.lose();
                }
                Some(value)
            } else {
                self.word(false)
            };
            arg.value = value.map(Box::new);
        }
        arg
    }

    /// The rest of a word that is not quoted, quoted pieces in it resolved.
    fn bare(&mut self, word: &mut Arg) {
        while let Some(c) = self.peek() {
            if ends_word(c) {
                return;
            }
            self.at += 1;
            if is_single_quote(c) {
                self.single(word);
            } else if is_double_quote(c) {
                self.double(word);
            } else if c == '`' {
                self.escaped(word);
            } else if c == '$' {
                self.dollar(word);
            } else {
                word.text.push(c);
            }
        }
    }

    /// The sign behind a backtick.
    fn escaped(&mut self, word: &mut Arg) {
        match self.next() {
            Some('n') => word.text.push('\n'),
            Some('r') => word.text.push('\r'),
            Some('t') => word.text.push('\t'),
            Some('0') => word.text.push('\0'),
            Some('a') => word.text.push('\u{7}'),
            Some('b') => word.text.push('\u{8}'),
            Some('f') => word.text.push('\u{c}'),
            Some('v') => word.text.push('\u{b}'),
            Some(c @ ('e' | 'u')) => {
                // Only one of the two PowerShells knows them: to the older a block begins behind the `u`.
                if self.peek() == Some('{') {
                    self.lose();
                }
                word.text.push(c);
                word.unknown = true;
                word.expands = true;
            }
            Some(c) => word.text.push(c),
            None => self.lose(),
        }
    }

    /// A single-quoted text, its quote passed.
    fn single(&mut self, word: &mut Arg) {
        while let Some(c) = self.next() {
            if is_single_quote(c) {
                // Two of them stand for one, the second.
                match self.peek().filter(|c| is_single_quote(*c)) {
                    Some(second) => word.text.push(second),
                    None => return,
                }
                self.at += 1;
                continue;
            }
            word.text.push(c);
        }
        self.lose();
    }

    /// A double-quoted text, its quote passed: what it names or runs is put in.
    fn double(&mut self, word: &mut Arg) {
        while let Some(c) = self.next() {
            if is_double_quote(c) {
                match self.peek().filter(|c| is_double_quote(*c)) {
                    Some(second) => word.text.push(second),
                    None => return,
                }
                self.at += 1;
            } else if c == '`' {
                self.escaped(word);
            } else if c == '$' {
                self.dollar(word);
            } else {
                word.text.push(c);
            }
        }
        self.lose();
    }

    /// What a `$` puts into a word, the sign passed.
    fn dollar(&mut self, word: &mut Arg) {
        if self.peek() == Some('(') {
            self.at += 1;
            let ends = self.closes();
            self.statements(Some(')'));
            if ends != Some(self.at) {
                self.lose();
            }
            word.text.push('$');
            word.expands = true;
            word.unknown = true;
            return;
        }
        let name = self.name();
        if name.is_empty() {
            word.text.push('$');
            return;
        }
        let value = self.variable(&name);
        word.text.push_str(match value.text.as_str() {
            // Within a text `$null` leaves nothing.
            "$null" => "",
            "$true" => "True",
            "$false" => "False",
            text => text,
        });
        word.expands = true;
        word.unknown |= value.unknown;
    }

    /// Where PowerShell ends the `$(…)` in a text whose bracket was just passed: it counts the brackets before it
    /// reads what stands between them, those in quotes and comments too. `None` where it would read something else
    /// there than what stands: two double quotes become one before, and so does one behind a backtick.
    fn closes(&self) -> Option<usize> {
        let mut open = 1usize;
        for (at, c) in self.chars.iter().enumerate().skip(self.at) {
            let next = self.chars.get(at + 1).copied();
            match c {
                '(' => open += 1,
                ')' => open -= 1,
                '`' if next.is_some_and(|c| is_quote(c) || matches!(c, '(' | ')' | '`' | '$')) => {
                    return None;
                }
                c if is_double_quote(*c) && next.is_some_and(is_double_quote) => return None,
                _ => {}
            }
            if open == 0 {
                return Some(at + 1);
            }
        }
        None
    }

    /// The name of a variable, its `$` passed.
    fn name(&mut self) -> String {
        let mut name = String::new();
        if self.take("{") {
            while let Some(c) = self.next() {
                if c == '}' {
                    return name;
                }
                name.push(c);
                if c == '`' {
                    // The sign behind it is one of the name, a `}` too.
                    self.lose();
                    name.extend(self.next());
                }
            }
            self.lose();
            return name;
        }
        if self.peek() == Some(':') {
            self.lose();
        }
        if let Some(c) = self.peek().filter(|c| matches!(c, '$' | '^' | '?')) {
            self.at += 1;
            if self.peek() == Some(':') {
                self.lose();
            }
            return c.into();
        }
        while let Some(c) = self.peek() {
            let scope = c == ':'
                && !name.contains(':')
                && self
                    .peek_at(1)
                    .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '('));
            if !(c.is_alphanumeric() || c == '_' || c == '?' || scope) {
                break;
            }
            name.push(c);
            self.at += 1;
        }
        name
    }

    /// What the variable `name` holds, where that shows.
    fn variable(&mut self, name: &str) -> Arg {
        let lower = name.to_lowercase();
        let known = |text: String| Arg {
            text,
            expands: true,
            ..Arg::default()
        };
        let unknown = Arg {
            text: format!("${name}"),
            expands: true,
            unknown: true,
            ..Arg::default()
        };
        match without_scope(&lower) {
            "true" | "false" | "null" => {
                return Arg::plain(format!("${}", without_scope(&lower)));
            }
            "_" | "psitem" => {
                return Arg {
                    from: self.items.last().copied().flatten().map(Whence::Item),
                    ..unknown
                };
            }
            "pwd" => return known(".".into()),
            "home" => {
                let home = crate::ambient::home();
                return home.map_or(unknown, |home| known(crate::paths::text(&home)));
            }
            _ => {}
        }
        if let Some(of) = lower.strip_prefix("env:") {
            self.why(ENVIRONMENT);
            let folder = match of {
                "userprofile" | "home" => crate::ambient::home(),
                "temp" | "tmp" | "tmpdir" => Some(std::env::temp_dir()),
                _ => None,
            };
            return folder.map_or(unknown, |folder| known(crate::paths::text(&folder)));
        }
        if without_scope(&lower).contains(':') && !lower.starts_with("using:") {
            // `${C:\x}` is what that file holds, and `$function:x` a command's text.
            self.lose();
        }
        match self.held.get(without_scope(&lower)) {
            Some(Held::Text(text)) => known(text.clone()),
            Some(Held::From(whence)) => Arg {
                from: Some(*whence),
                ..unknown
            },
            None => unknown,
        }
    }

    /// A value a word of a command is: a quoted text, a variable, something in brackets, with its members.
    fn value(&mut self) -> Arg {
        if !self.deeper() {
            return Arg::hidden();
        }
        self.within += 1;
        let value = self.whole_value();
        self.within -= 1;
        self.deep -= 1;
        value
    }

    fn whole_value(&mut self) -> Arg {
        let begins = self.at;
        let mut value = match self.next() {
            Some('(') => self.group(false),
            Some('{') => {
                self.script(Some('}'));
                Arg {
                    text: "{…}".into(),
                    ..Arg::default()
                }
            }
            Some('@') => match self.next() {
                Some('(') => self.group(true),
                Some('{') => {
                    self.table();
                    Arg::hidden()
                }
                Some(c) if is_quote(c) => self.here_text(is_double_quote(c)),
                _ => {
                    self.lose();
                    Arg::hidden()
                }
            },
            Some('$') if self.peek() == Some('(') => {
                self.at += 1;
                self.group(true)
            }
            Some('$') => {
                let name = self.name();
                self.variable(&name)
            }
            Some(c) if is_quote(c) => {
                let mut text = Arg::default();
                if is_single_quote(c) {
                    self.single(&mut text);
                } else {
                    self.double(&mut text);
                }
                text
            }
            Some('[') => {
                self.at = begins;
                let text = self.of_type();
                Arg {
                    text,
                    ..Arg::default()
                }
            }
            _ => Arg::hidden(),
        };
        self.members(&mut value, begins);
        value
    }

    /// What stands in round brackets, the first passed: where that is one command, the word is what it writes.
    /// Behind a `$` or a `@` it is `statements`, else a pipeline, where no keyword counts.
    fn group(&mut self, statements: bool) -> Arg {
        self.blank(true);
        if statements {
            self.statement();
        } else {
            self.output = None;
            self.value = None;
            self.chain();
        }
        let (output, value) = (self.output.take(), self.value.take());
        self.blank(true);
        if self.take(")") {
            return match (value, output) {
                (Some(value), _) => value,
                (None, by) => Arg {
                    from: by.map(Whence::Output),
                    ..Arg::hidden()
                },
            };
        }
        self.statements(Some(')'));
        Arg::hidden()
    }

    /// Whether a member's name comes next, `ahead` signs on.
    fn names_a_member(&self, ahead: usize) -> bool {
        self.peek_at(ahead)
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '(') || is_quote(c))
    }

    /// Passes over what joins a member to the value just read (`.`, `?.`, `::`); `false` where none follows.
    fn joins_member(&mut self) -> bool {
        if self.starts_with("<#") {
            // What stands behind a comment may still belong to the value: a member, an index.
            self.lose();
        }
        let begins = self.at;
        self.blank(true);
        let apart = self.at > begins;
        let sign = if self.starts_with("::") || self.starts_with("?.") {
            2
        } else if self.peek() == Some('.') && self.peek_at(1) != Some('.') {
            1
        } else {
            self.at = begins;
            return false;
        };
        if apart {
            let between = &self.chars[begins..self.at];
            let goes_on = if between.iter().any(|c| is_newline(*c)) {
                // A line that begins with a member goes on with the one before (PowerShell 7), but
                // `.venv\\Scripts\\python` and `. "x.ps1"` start a program.
                let name = self.name_ahead(sign);
                let behind = self.peek_at(sign + name);
                let of_path = matches!(behind, Some('\\' | '/' | '-'));
                sign == 2 || self.names_a_member(sign) && !(name > 0 && of_path)
            } else {
                // A comment parts nothing.
                between.contains(&'#')
            };
            if !goes_on {
                self.at = begins;
                return false;
            }
            self.lose();
        }
        self.at += sign;
        if !self.names_a_member(0) {
            // Blanks may stand before the name, a comment and the line's end too.
            self.lose();
            let begins = self.at;
            self.blank(true);
            if !self.names_a_member(0) {
                self.at = begins;
                return false;
            }
        }
        true
    }

    /// The members of a value (`.Name`, `[0]`, `::Join(…)`), as far as they follow it.
    fn members(&mut self, value: &mut Arg, begins: usize) {
        loop {
            if self.joins_member() {
                let name = self.member_name();
                if matches!(self.peek(), Some('(' | '{')) {
                    let given = if self.peek() == Some('(') {
                        self.at += 1;
                        self.given()
                    } else {
                        // `$files.ForEach{ … }`: a method that is given a block.
                        vec![self.value()]
                    };
                    let name = name.unwrap_or_else(|| {
                        self.lose();
                        "$".into()
                    });
                    self.called(value, &name, &given, begins);
                    *value = Arg::hidden();
                    continue;
                }
                let name = name.unwrap_or_else(|| "$".into());
                let whole = ["fullname", "pspath", "path"].contains(&name.to_lowercase().as_str());
                *value = Arg {
                    text: format!("{}.{name}", value.text),
                    from: value.from.filter(|_| whole),
                    ..Arg::hidden()
                };
            } else if self.peek() == Some('[') && !value.text.ends_with(']') {
                self.at += 1;
                self.operands(Some(']'));
                if self.peek() == Some('(') {
                    // `[Array]::Empty[int]()`: a method that is told a type.
                    self.lose();
                }
                *value = Arg {
                    from: value.from,
                    ..Arg::hidden()
                };
            } else {
                return;
            }
        }
    }

    /// The name of a member; `None` where it does not show.
    fn member_name(&mut self) -> Option<String> {
        let c = self.peek()?;
        if !is_quote(c) && !matches!(c, '$' | '(') {
            let begins = self.at;
            self.at += self.name_ahead(0);
            return Some(self.chars[begins..self.at].iter().collect());
        }
        self.at += 1;
        let name = if c == '(' {
            self.group(false)
        } else if c == '$' && self.peek() == Some('(') {
            self.at += 1;
            self.group(true)
        } else if c == '$' {
            let name = self.name();
            self.variable(&name)
        } else {
            let mut text = Arg::default();
            if is_single_quote(c) {
                self.single(&mut text);
            } else {
                self.double(&mut text);
            }
            text
        };
        (!name.unknown).then_some(name.text)
    }

    /// What a method is given, its bracket passed.
    fn given(&mut self) -> Vec<Arg> {
        self.operands(Some(')'))
    }

    /// Takes in a method called on `on`, or on a type: what it does that a command would be asked about.
    fn called(&mut self, on: &Arg, name: &str, given: &[Arg], begins: usize) {
        let mut name = name.to_lowercase();
        let (mut on, mut given) = (on.clone(), given);
        // `$file.Delete.Invoke()`, `$files.ForEach('Delete')`: that method.
        if name == "invoke"
            && let Some((object, method)) = on.text.clone().rsplit_once('.')
        {
            name = method.to_lowercase();
            on.text = object.to_owned();
        } else if name == "foreach"
            && let Some((method, rest)) = given.split_first()
            && !method.text.starts_with(['{', '['])
        {
            name = method.text.to_lowercase();
            given = rest;
        }
        let of = on.text.to_lowercase();
        let of = of.trim_start_matches('[').trim_end_matches(']');
        let of = of.strip_prefix("system.").unwrap_or(of);
        // Another computer's is asked for there, and so is what a short name (`A~1`) stands for.
        let a_name = |arg: &Arg| {
            let named = cmdlets::slashed(arg).text;
            !arg.unknown && !named.contains('~') && !named.trim_start().starts_with("//")
        };
        if ONLY_COUNT.contains(&of)
            || of == "io.path" && OF_NAMES.contains(&name.as_str())
            || of == "io.path" && name == "getfullpath" && given.iter().all(a_name)
        {
            return;
        }
        if !on.text.starts_with('[') && OF_TEXTS.contains(&name.as_str()) {
            return;
        }
        self.why(CALLS);
        let nth = |at: usize| given.get(at).map_or_else(Arg::hidden, cmdlets::path);
        let of_files = ["io.file", "io.directory", "io.path"].contains(&of);
        let means = match name.as_str() {
            "delete" if of_files => vec![Arg::plain("rm"), Arg::plain("-r"), nth(0)],
            "move" | "replace" if of_files => vec![Arg::plain("mv"), nth(0), nth(1)],
            "copy" if of_files => vec![Arg::plain("cp"), nth(0), nth(1)],
            "createdirectory" if of_files => vec![Arg::plain("mkdir"), Arg::plain("-p"), nth(0)],
            "createsymboliclink" if of_files => {
                vec![Arg::plain("ln"), Arg::plain("-s"), nth(1), nth(0)]
            }
            _ if of_files && name.starts_with("set") => vec![Arg::plain("chmod"), nth(0)],
            "open" | "openwrite" if of_files => vec![Arg::plain("tee"), nth(0)],
            _ if of_files && name.starts_with("append") => {
                vec![Arg::plain("tee"), Arg::plain("-a"), nth(0)]
            }
            _ if of_files && (name.starts_with("write") || name.starts_with("create")) => {
                vec![Arg::plain("tee"), nth(0)]
            }
            _ if of_files
                && ["read", "get", "open", "exists", "enumerate"]
                    .iter()
                    .any(|begins| name.starts_with(begins)) =>
            {
                vec![Arg::plain("cat"), nth(0)]
            }
            // A file's own, one of what a command lists: `(Get-Item x).Delete()`.
            "delete" | "kill" | "moveto" | "createtext" | "openwrite" => {
                on.unknown = true;
                vec![Arg::plain("rm"), Arg::plain("-r"), on]
            }
            _ => {
                let text: String = self.chars[begins..self.at].iter().collect();
                self.script.suspects.push(Some(text));
                return;
            }
        };
        let words = means.iter().map(cmdlets::slashed).collect::<Vec<_>>();
        self.script.calls.push(Call {
            words: words.clone(),
            means: words,
            ..Call::default()
        });
    }

    /// Whether the value at hand ends here, whatever blanks follow: else what comes next is made into the type just
    /// read, by what a sign alone does to it too (`[T]-join 'x'`).
    fn ends_value(&mut self) -> bool {
        let at = self.at;
        self.blank(true);
        let joins = |name: String| ["and", "or", "xor", "eq", "ne"].contains(&name.as_str());
        let ends = match self.peek() {
            None | Some(')' | '}' | ']' | ';' | '|' | '&' | ',') => true,
            Some(c) if is_dash(c) => {
                let name = self.chars[self.at + 1..][..self.name_ahead(1)].iter();
                joins(name.collect::<String>().to_lowercase())
            }
            _ => false,
        };
        self.at = at;
        ends
    }

    /// Takes in that a value is made into the type `written`, or a variable declared as one.
    fn made_into(&mut self, written: &str) {
        let lower: String = written
            .to_lowercase()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let of = lower
            .trim_start_matches('[')
            .trim_end_matches(['[', ']', ',']);
        let of = of.strip_prefix("system.").unwrap_or(of);
        if !OF_VALUES.contains(&of) {
            self.why(CALLS);
        }
        // `[ValidateScript({ … })]$x`: what stands in it is run.
        if written.contains(['(', '{', '$']) {
            self.script.suspects.push(Some(written.to_owned()));
        }
    }

    /// A type in square brackets, or what is said of a parameter (`[ValidateSet('a')]`), as it is written.
    fn of_type(&mut self) -> String {
        let (begins, mut deep) = (self.at, 0usize);
        while let Some(c) = self.next() {
            match c {
                '[' => deep += 1,
                ']' => {
                    deep -= 1;
                    if deep == 0 {
                        return self.chars[begins..self.at].iter().collect();
                    }
                }
                '{' => self.statements(Some('}')),
                c if is_single_quote(c) => self.single(&mut Arg::default()),
                c if is_double_quote(c) => self.double(&mut Arg::default()),
                c if c.is_alphanumeric()
                    || is_blank(c)
                    || "_.,+*&:/-()=$".contains(c) && self.peek() != Some('(') => {}
                '(' | ')' | '=' | ',' => {}
                _ => {
                    self.lose();
                    if is_newline(c) {
                        break;
                    }
                }
            }
        }
        self.lose();
        self.chars[begins..self.at].iter().collect()
    }

    /// The entries of a table (`@{Name = 'x'; Expression = {…}}`), its bracket passed.
    fn table(&mut self) {
        loop {
            self.blank(true);
            match self.peek() {
                None => return self.lose(),
                Some('}') => {
                    self.at += 1;
                    return;
                }
                Some(';' | ',') => self.at += 1,
                Some(_) => {
                    let begins = self.at;
                    if self
                        .peek()
                        .is_some_and(|c| is_quote(c) || matches!(c, '$' | '('))
                    {
                        self.value();
                    } else {
                        while let Some(c) = self.peek().filter(|c| !ends_word(*c) && *c != '=') {
                            if !c.is_alphanumeric() && !matches!(c, '_' | '-' | '.') {
                                self.lose();
                            }
                            self.at += 1;
                        }
                    }
                    self.blank(true);
                    if self.take("=") {
                        self.blank(true);
                        self.statement();
                    } else {
                        self.lose();
                    }
                    self.at = self.at.max(begins + 1);
                }
            }
        }
    }

    /// A text over several lines (`@'` … `'@`), its beginning passed.
    fn here_text(&mut self, expands: bool) -> Arg {
        let mut text = Arg::default();
        while self.peek().is_some_and(is_blank) {
            self.at += 1;
        }
        if !self.peek().is_some_and(is_newline) {
            self.lose();
            return Arg::hidden();
        }
        // The line's end before its first line is none of it, and neither is the one before its end.
        self.at += if self.starts_with("\r\n") { 2 } else { 1 };
        let ends = |reader: &Self| {
            let ahead = usize::from(reader.starts_with("\r\n"));
            let quote = |c: char| {
                if expands {
                    is_double_quote(c)
                } else {
                    is_single_quote(c)
                }
            };
            reader.peek_at(ahead + 1).is_some_and(quote) && reader.peek_at(ahead + 2) == Some('@')
        };
        // Nothing in it: its end stands on its first line.
        if self.at > 0 {
            self.at -= 1;
            if ends(self) {
                self.at += 3;
                return text;
            }
            self.at += 1;
        }
        while let Some(c) = self.peek() {
            if is_newline(c) && ends(self) {
                self.at += if self.starts_with("\r\n") { 4 } else { 3 };
                return text;
            }
            self.at += 1;
            match c {
                '$' if expands => self.dollar(&mut text),
                '`' if expands => self.escaped(&mut text),
                _ => text.text.push(c),
            }
        }
        self.lose();
        text
    }

    /// Reads a value of its own, or what sets a variable to one.
    fn expression(&mut self, mut call: Call) -> Option<usize> {
        let begins = self.at;
        let first = self.script.calls.len();
        if call.piped {
            self.items.push(call.fed);
        }
        let values = self.operands(None);
        if call.piped {
            self.items.pop();
        }
        self.blank(false);
        let rest: String = self.chars[self.at..].iter().take(3).collect();
        if let Some(sign) = assignment(&rest) {
            let set: String = self.chars[begins..self.at].iter().collect();
            self.at += sign;
            self.blank(true);
            self.statement();
            self.sets(set.trim(), sign == 1);
            self.output = None;
            self.value = None;
            return None;
        }
        while self.redirection(&mut call) {
            self.blank(false);
        }
        self.value = None;
        // `(Get-ChildItem *.log) | …`, `$files | …`: what a command before wrote.
        if let [only] = values.as_slice() {
            if only.from.is_none() && !only.unknown {
                self.value = Some(only.clone());
            }
            if let Some(Whence::Output(by)) = only.from
                && call.over.is_empty()
            {
                return Some(by);
            }
        }
        let made = self.script.calls.len() > first;
        call.literal = true;
        call.means = cmdlets::listed(&values);
        call.words = values;
        if made && call.over.is_empty() && call.words.iter().all(|word| word.unknown) {
            // What a call into .NET answers: it stands there already.
            return None;
        }
        self.script.calls.push(call);
        Some(self.script.calls.len() - 1)
    }

    /// Takes in that the text sets `set` to the statement just read.
    fn sets(&mut self, set: &str, anew: bool) {
        self.why(SETS);
        // `[string]$x = …`.
        let name = set.rsplit(']').next().unwrap_or(set).trim();
        let Some(name) = name.strip_prefix('$') else {
            return;
        };
        let name = name.trim_matches(['{', '}']).to_lowercase();
        if let Some(of) = name.strip_prefix("env:") {
            if cmdlets::points_elsewhere(of) {
                self.script.lost = true;
            }
            return;
        }
        let name = without_scope(&name).to_owned();
        // Set within a loop or a condition, it may hold this or not.
        if !anew || self.within > 1 || !self.once.contains(&name) {
            return;
        }
        let held = match (self.value.take(), self.output.take()) {
            (Some(value), _) => Held::Text(value.text),
            (None, Some(by)) => Held::From(Whence::Output(by)),
            _ => return,
        };
        self.held.insert(name, held);
    }

    /// Reads values and what joins them up to `end`, or to where a pipeline's part ends: the values of a list of
    /// them, or one that does not show.
    fn operands(&mut self, end: Option<char>) -> Vec<Arg> {
        let mut values: Vec<Arg> = Vec::new();
        let mut worked_out = false;
        let mut joined = true;
        // Behind `-is` a type is only compared with, and behind `-as` a text names one as well.
        let (mut asks, mut makes) = (false, false);
        loop {
            self.blank(end.is_some() || joined && !values.is_empty());
            let Some(c) = self.peek() else {
                if end.is_some() {
                    self.lose();
                }
                break;
            };
            if Some(c) == end {
                self.at += 1;
                break;
            }
            let rest: String = self.chars[self.at..].iter().take(3).collect();
            if is_newline(c)
                || end.is_none() && (assignment(&rest).is_some() || matches!(c, '|' | ';' | '&'))
                || matches!(c, ')' | '}' | ']' | '<')
                || c == '>'
            {
                if end.is_some() {
                    self.lose();
                    self.at += 1;
                    continue;
                }
                break;
            }
            // `2>out.txt` behind a value.
            if c.is_ascii_digit() && self.peek_at(1) == Some('>') && !joined {
                break;
            }
            match c {
                ',' => {
                    self.at += 1;
                    joined = true;
                }
                '$' | '(' | '@' | '{' | '[' => {
                    let cast = c == '[';
                    let value = self.value();
                    if cast && value.text.starts_with('[') && value.text.ends_with(']') {
                        // `[int]'5'`: made into something of that type.
                        if !asks || !self.ends_value() {
                            self.made_into(&value.text);
                        }
                        makes = false;
                        worked_out |= !matches!(value.text.to_lowercase().as_str(), "[string]");
                        continue;
                    }
                    if std::mem::take(&mut makes) {
                        self.why(CALLS);
                    }
                    worked_out |= !joined;
                    values.push(value);
                    joined = false;
                }
                _ if is_quote(c) => {
                    worked_out |= !joined;
                    let value = self.value();
                    if std::mem::take(&mut makes) {
                        self.made_into(&value.text);
                    }
                    values.push(value);
                    joined = false;
                }
                _ if is_dash(c) && self.peek_at(1).is_some_and(char::is_alphabetic) => {
                    // An operator: `-eq`, `-not`, `-split`.
                    self.at += 1;
                    let begins = self.at;
                    while self.peek().is_some_and(char::is_alphanumeric) {
                        self.at += 1;
                    }
                    let operator: String = self.chars[begins..self.at].iter().collect();
                    let operator = operator.to_lowercase();
                    asks = ["is", "isnot"].contains(&operator.as_str());
                    makes = operator == "as";
                    worked_out = true;
                    joined = true;
                }
                _ if c.is_alphanumeric()
                    || c == '.'
                        && (!joined || self.peek_at(1).is_some_and(|c| c.is_ascii_digit())) =>
                {
                    let mut word = Arg::default();
                    while let Some(c) = self
                        .peek()
                        .filter(|c| c.is_alphanumeric() || matches!(c, '.' | '_'))
                    {
                        word.text.push(c);
                        self.at += 1;
                    }
                    if !is_number(&word.text) {
                        // A bare word is no value, and a `.` that stands apart joins what no rule here knows.
                        self.lose();
                    }
                    // `1..3` is each number between them.
                    worked_out |= !joined || word.text.contains("..");
                    values.push(word);
                    joined = false;
                }
                _ => {
                    if !is_dash(c) && !matches!(c, '+' | '*' | '/' | '%' | '!' | '?' | ':')
                        || self.starts_with("::")
                    {
                        self.lose();
                    }
                    self.at += 1;
                    worked_out = true;
                    joined = true;
                }
            }
        }
        if worked_out && !values.is_empty() {
            return vec![Arg::hidden()];
        }
        values
    }
}

/// The value a parameter is written with, or the word itself.
fn of(word: &Arg) -> &Arg {
    word.value.as_deref().unwrap_or(word)
}

/// Whether what is written to `file`, as the text names it, is thrown away. In a folder `nul` is a file like any other,
/// on another machine always, and so is a `$null` in quotes.
fn is_nowhere(file: &str) -> bool {
    ["$null", "nul", "/dev/null"]
        .iter()
        .any(|name| file.eq_ignore_ascii_case(name))
}

/// Whether `word`, read where a value stands, is a number or a range of them (`0x1f`, `1.5e3`, `10kb`, `1..3`, `1..`).
fn is_number(word: &str) -> bool {
    let word = word.to_ascii_lowercase();
    let digits = |text: &str| text.chars().take_while(char::is_ascii_digit).count();
    let ends = |rest: &str| {
        let rest = ["kb", "mb", "gb", "tb", "pb"]
            .iter()
            .find_map(|size| rest.strip_suffix(size))
            .unwrap_or(rest);
        ["", "l", "d", "u", "ul", "s", "us", "y", "uy", "n"].contains(&rest)
    };
    let one = |part: &str| {
        if let Some(hex) = part.strip_prefix("0x") {
            let many = hex.chars().take_while(char::is_ascii_hexdigit).count();
            return many > 0 && ends(&hex[many..]);
        }
        let (whole, rest) = part.split_at(digits(part));
        let (broken, rest) = match rest.strip_prefix('.') {
            Some(rest) => rest.split_at(digits(rest)),
            None => ("", rest),
        };
        let rest = match rest.strip_prefix('e') {
            Some(power) if digits(power) > 0 => &power[digits(power)..],
            _ => rest,
        };
        !(whole.is_empty() && broken.is_empty()) && ends(rest)
    };
    let ranges = word.contains("..");
    word.split("..")
        .all(|part| part.is_empty() && ranges || one(part))
}
