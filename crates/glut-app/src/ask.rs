//! A question of the gate as every surface shows and guards it (glut-gui G9, G14): the time a card must stand before
//! anything answers it, which plain key answers what, the head and tail of a long target, the gate's reason in one
//! bounded line, and the change an edit would make — for the terminal, an editor's session and the window alike.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use axiomata_files::{FilesError, LinkPolicy, MAX_READ_BYTES, Root};
use glut::permissions::{Answer, AskRequest};
use serde_json::Value;

use crate::session::Parts;
use crate::text::{clean, cut, revealed_lines, wrap};

/// How long a question must stand before a key or a click answers it: a key meant for the input, or a click on
/// what was there a moment ago, must not answer what the owner has not seen.
pub const SETTLE: Duration = Duration::from_millis(400);
/// The rows of a long target a card keeps from its end: where a harmless start hides what a command really does.
pub const TAIL_ROWS: usize = 2;
/// The most of the gate's reason a card shows: one sentence, never a text of its own.
pub const WHY_CHARS: usize = 160;
/// The characters of a long target a card keeps from its end where it cuts by characters.
pub const TAIL_CHARS: usize = 400;

/// Since when a card has stood before the owner. Not from when the question came: a window that was busy draws it
/// later, and a key pressed meanwhile must not answer it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Settle {
    since: Option<Instant>,
}

impl Settle {
    /// The card is being drawn: its time counts from the first time.
    pub fn shown(&mut self) {
        self.since.get_or_insert_with(Instant::now);
    }

    /// The card was out of view, or another took its place: the time counts anew from when it is drawn again.
    pub fn restart(&mut self) {
        self.since = None;
    }

    /// The card stood long enough, for a test that does not wait.
    #[doc(hidden)]
    pub fn settle_now(&mut self) {
        self.since = Instant::now().checked_sub(2 * SETTLE);
    }

    /// Whether the card has stood long enough to be answered.
    pub fn settled(&self) -> bool {
        self.settled_at(Instant::now())
    }

    /// Whether `at` (a press that began then) came after the card had settled: a click is judged by where it began.
    pub fn settled_at(&self, at: Instant) -> bool {
        self.since.is_some_and(|since| at >= since + SETTLE)
    }
}

/// A plain key on an open question: a character, or Escape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Escape,
}

/// The answer a plain key gives a question with `scopes` scopes: `y` (`j`, German *ja*) once, `a` always in the
/// narrowest scope, a digit within that scope, `n` or Escape no. `None`: the key answers nothing.
pub fn answer_of(key: Key, scopes: usize) -> Option<Answer> {
    match key {
        Key::Char('y' | 'j') => Some(Answer::Allow),
        Key::Char('a') if scopes > 0 => Some(Answer::AllowAlways),
        Key::Char(digit @ '1'..='9') => {
            let at = digit as usize - '1' as usize;
            (at < scopes).then_some(Answer::AllowWithin(at as u8))
        }
        Key::Char('n') | Key::Escape => Some(Answer::Deny),
        Key::Char(_) => None,
    }
}

/// Whether `key` would allow something: a 🔑 card refuses those until its command was read to its end.
pub fn allows(key: Key) -> bool {
    matches!(key, Key::Char('y' | 'j' | 'a' | '1'..='9'))
}

/// What a card shows of its target in `most` rows of `width` cells: all of it, or its head, how much is left out, and
/// its tail — the end of a long command is where a harmless start hides what it really does. What draws as nothing is
/// named: the owner's yes covers it too.
pub fn rows(target: &str, width: usize, most: usize) -> Vec<String> {
    let rows = wrap(&revealed_lines(target), width);
    if rows.len() <= most {
        return rows;
    }
    let head = most.saturating_sub(TAIL_ROWS + 1).max(1);
    let mut shown: Vec<String> = rows[..head].to_vec();
    shown.push(tr!(more_rows, n = rows.len() - head - TAIL_ROWS));
    shown.extend_from_slice(&rows[rows.len() - TAIL_ROWS..]);
    shown
}

/// A long target in at most `most` of its characters, what draws as nothing named: its head, a mark where its middle
/// was left out, and its last [`TAIL_CHARS`] — for a surface that cuts by characters, not rows.
pub fn head_and_tail(target: &str, most: usize) -> String {
    head_and_tail_of(target, most, target.chars().count())
}

/// As [`head_and_tail`], for a text that is itself what is left of one `whole` characters long: how much is missing is
/// said of that.
pub fn head_and_tail_of(target: &str, most: usize, whole: usize) -> String {
    let count = target.chars().count();
    if count <= most {
        return revealed_lines(target);
    }
    let tail = TAIL_CHARS.min(most / 2);
    let head = most.saturating_sub(tail);
    let first: String = target.chars().take(head).collect();
    let last: String = target.chars().skip(count - tail).collect();
    format!(
        "{}\n{}\n{}",
        revealed_lines(&first),
        tr!(more_chars, n = whole.max(count) - head - tail),
        revealed_lines(&last)
    )
}

/// Why a question is asked, as its card says it: the gate's reason without what the card's title says already. The
/// mode alone is no reason worth a row. One line, and bounded: a reason may hold a path the command named, and a line
/// break in it would draw a row of its own, looking like a second word on the question.
pub fn why(reason: &str) -> Option<String> {
    let reason = reason
        .strip_suffix(glut::permissions::ASKED_IN_AUTO)
        .unwrap_or(reason);
    let only_the_mode = reason
        .strip_prefix("mode ")
        .is_some_and(|mode| !mode.contains(' '));
    let told = crate::reasons::told(reason);
    let line = one_line(&glut::permissions::printable(&told), WHY_CHARS);
    (!only_the_mode && !line.is_empty()).then_some(line)
}

/// What a card says of a question beside why the gate asks it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Beside {
    /// A language server is to start ([`crate::calls::starts_server`]).
    pub server: bool,
    /// A subagent asks that works in a copy of its own (#135): the command or file named lies there.
    pub copy: bool,
}

/// As [`why`], with what is to be known `beside` it before it.
pub fn why_of(beside: Beside, reason: Option<&str>) -> Option<String> {
    let parts = [
        beside.copy.then(|| tr!(beside_asks_in_copy).to_owned()),
        beside.server.then(|| tr!(ask_server).to_owned()),
        reason.and_then(why),
    ];
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join("; "))
}

/// Words another party chose (a plugin's or an agent's name, a second model's note) as one line of at most `most`
/// cells: a line break in them would draw a row of its own, looking like a word of Glut's.
pub fn one_line(words: &str, most: usize) -> String {
    let words = clean(words);
    cut(
        &words.split_whitespace().collect::<Vec<_>>().join(" "),
        most,
    )
}

/// The change an edit asked about would make: the file as it is (`None` where `write_file` makes it) and as it would
/// be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposed {
    pub old: Option<String>,
    pub new: String,
}

/// Whether a call with `args` is the one a question about `target` asks of.
pub fn names(args: &Value, target: &str) -> bool {
    args.get("path")
        .and_then(Value::as_str)
        .is_some_and(|path| path.trim().trim_start_matches("./") == target)
}

/// The folder the paths of the open question are in: the session's, or the copy its subagent works in (#135).
pub fn folder(parts: &Parts) -> PathBuf {
    let copy = parts.tools.gate().and_then(|gate| gate.asked_copy());
    copy.unwrap_or_else(|| parts.config.cwd.clone())
}

/// The change an asked `edit_file` or `write_file` would make (T64c): the call found by its tool and its path — the
/// gate's whole arguments while the question is open, else exactly one of `earlier` (calls of the turn, as their
/// events carried them) —, the file read as `edit_file` reads it (inside the call's [`folder`], through its guard,
/// never through a link, no larger than a read may be, held back by no read rule), the new text made by the tool's
/// own rule. `None` wherever any of that does not hold: nothing is shown rather than something else.
pub fn proposed(
    parts: &Parts,
    request: &AskRequest,
    earlier: impl IntoIterator<Item = Value>,
) -> Option<Proposed> {
    if !matches!(request.tool.as_str(), "edit_file" | "write_file") {
        return None;
    }
    let names_target = |args: &Value| names(args, &request.target);
    // T91: the gate holds the asked call's whole arguments while the question is open; the call's event carries them
    // cut, so it is only the way back for a gate that holds none.
    let gate = parts.tools.gate();
    let asked = gate
        .and_then(|gate| gate.asked_arguments())
        .filter(|args| names_target(args));
    let matching: Vec<Value> = match asked {
        Some(args) => vec![args],
        None => earlier
            .into_iter()
            .filter(|args| names_target(args))
            .collect(),
    };
    let [args] = matching.as_slice() else {
        return None;
    };
    let held = gate.is_some_and(|gate| gate.read_held_back(&request.target));
    if held || request.target.starts_with('/') || request.target.starts_with('~') {
        return None;
    }
    let root = Root::dir(&folder(parts), LinkPolicy::Contained).ok()?;
    let text = |field: &str| args.get(field).and_then(Value::as_str).map(str::to_owned);
    let old = match axiomata_files::read_text(&root, &request.target, MAX_READ_BYTES) {
        Ok(file) => Some(file.content),
        Err(FilesError::NotFound { .. }) if request.tool == "write_file" => None,
        Err(_) => return None,
    };
    // What the tool would write, by its own rule: one match, or every one where it is asked to.
    let new = if request.tool == "write_file" {
        text("content")?
    } else {
        let (from, to, base) = (text("old_string")?, text("new_string")?, old.as_ref()?);
        let all = args
            .get("replace_all")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        match base.matches(&from).count() {
            0 => return None,
            1 => base.replacen(&from, &to, 1),
            _ if all => base.replace(&from, &to),
            _ => return None,
        }
    };
    Some(Proposed { old, new })
}

/// The tool that renames: its question's name.
const LSP: &str = "lsp";

/// What a rename's question shows beside it, while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Renamed {
    /// Every file it changes: its path, its text as it is, and as the rename would leave it.
    Files(Vec<(String, String, String)>),
    /// More files than are shown one by one.
    TooMany,
}

/// The files the rename asked about would change (T91), as the run read them through the folder's guard. `None` where
/// it holds none, one is held back by a read rule or lies outside the folder: then nothing is shown of any.
pub fn renamed(parts: &Parts, request: &AskRequest) -> Option<Renamed> {
    // While another question waits beside the rename's, the gate still holds the rename.
    if request.tool != LSP {
        return None;
    }
    let gate = parts.tools.gate()?;
    let shown = gate.asked_rename()?;
    let Some(files) = shown.get("rename").and_then(Value::as_array) else {
        let too_many = shown.get("tooMany").and_then(Value::as_bool) == Some(true);
        return too_many.then_some(Renamed::TooMany);
    };
    let text =
        |file: &Value, field: &str| file.get(field).and_then(Value::as_str).map(str::to_owned);
    files
        .iter()
        .map(|file| {
            let path = text(file, "path")?;
            if gate.read_held_back(&path) || path.starts_with(['/', '~']) {
                return None;
            }
            Some((path, text(file, "oldText")?, text(file, "newText")?))
        })
        .collect::<Option<Vec<_>>>()
        .map(Renamed::Files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_servers_start_says_what_it_is_for_before_why_it_asks() {
        let reason = "it reaches the network";
        let none = Beside::default();
        let server = Beside {
            server: true,
            ..none
        };
        let why = why_of(none, Some(reason));
        assert!(why.is_some());
        assert_eq!(why_of(none, None), None);
        assert_eq!(why_of(server, None).as_deref(), Some(tr!(ask_server)));
        let both = format!("{}; {}", tr!(ask_server), why.unwrap());
        assert_eq!(why_of(server, Some(reason)), Some(both));
        // A subagent's command in its own copy says so first: the owner knows their own folder's `./check.sh`.
        let copy = Beside { copy: true, ..none };
        let said = why_of(copy, Some(reason)).unwrap();
        assert!(said.starts_with(tr!(beside_asks_in_copy)) && said.contains("network"));
    }

    #[test]
    fn plain_keys_answer_by_the_terminals_rules() {
        assert_eq!(answer_of(Key::Char('y'), 0), Some(Answer::Allow));
        assert_eq!(answer_of(Key::Char('j'), 0), Some(Answer::Allow));
        assert_eq!(answer_of(Key::Char('a'), 0), None, "no scope, no always");
        assert_eq!(answer_of(Key::Char('a'), 2), Some(Answer::AllowAlways));
        assert_eq!(answer_of(Key::Char('2'), 2), Some(Answer::AllowWithin(1)));
        assert_eq!(answer_of(Key::Char('3'), 2), None);
        assert_eq!(answer_of(Key::Char('n'), 2), Some(Answer::Deny));
        assert_eq!(answer_of(Key::Escape, 0), Some(Answer::Deny));
        assert_eq!(answer_of(Key::Char('x'), 2), None);
        assert!(allows(Key::Char('1')) && !allows(Key::Char('n')) && !allows(Key::Escape));
    }

    #[test]
    fn a_card_settles_and_a_click_counts_only_if_it_began_after() {
        let mut settle = Settle::default();
        assert!(!settle.settled_at(Instant::now() + SETTLE), "never drawn");
        settle.shown();
        assert!(!settle.settled());
        assert!(settle.settled_at(Instant::now() + SETTLE));
        settle.since = settle.since.map(|since| since - SETTLE);
        settle.shown();
        assert!(settle.settled(), "drawn again, it goes on standing");
        settle.restart();
        assert!(!settle.settled());
    }

    #[test]
    fn a_long_target_keeps_its_head_and_its_tail() {
        let target = (1..=30)
            .map(|n| format!("line{n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let shown = rows(&target, 40, 6);
        assert_eq!(shown.len(), 6);
        assert_eq!(shown[0], "line1");
        assert!(shown[3].contains("25"), "{shown:?}");
        assert_eq!(shown[5], "line30");
        let hidden = head_and_tail("rm\u{200b} -r build\nls", 100);
        assert_eq!(hidden, "rm⟨U+200B⟩ -r build\nls");
        let short = head_and_tail("a short one", 100);
        assert_eq!(short, "a short one");
        let long = format!("{}{}", "a".repeat(3_000), "rm -rf /");
        let cut = head_and_tail(&long, 1_000);
        assert!(
            cut.starts_with('a') && cut.ends_with("rm -rf /"),
            "the end stays"
        );
        assert!(cut.chars().count() < 1_100);
    }

    #[test]
    fn the_reason_is_one_bounded_line_and_never_the_mode_alone() {
        assert_eq!(why("mode default"), None);
        assert_eq!(
            why("writes outside\nthe folder").as_deref(),
            Some("writes outside the folder")
        );
        assert!(why(&"x".repeat(500)).is_some_and(|line| line.chars().count() <= WHY_CHARS));
    }
}
