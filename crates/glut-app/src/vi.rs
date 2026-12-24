//! The vi mode of a message being written (T9, TUI3c; `/vim on`), the same in the terminal and in the window: Normal,
//! Insert and Visual as the owner's Neovim has them. Normal mode moves (`h j k l`, `w b e ge W B E`, `0 ^ $ _ |`,
//! `gg G`, `{ }`, `f F t T ; ,`, `%`), changes (`x X r R ~ J D C s S`), takes operators with a motion or an object
//! (`d c y`, `gu gU g~`, `> <` + `w`, `iw`, `ip`, `i"`, `a(` …, doubled for the line), counts (`3w`, `2dd`), puts
//! (`p P`), repeats (`.`) and undoes (`u`, Ctrl+R); `v V` mark, `i a I A o O` go to Insert, Esc comes back. A command
//! of vi's that a message has no use for — a register, a mark, a macro, `:` — takes what belongs to it and does
//! nothing: no letter of it becomes text. Enter sends from any mode; Esc in Normal mode is the surface's again (it
//! stops Glut).
//!
//! What it works on is a [`Buffer`]: the terminal's input, or the [`Text`] a window reads from its field and writes
//! back into it.

mod text;
mod ways;

pub use text::{Sent, Text};
use ways::{
    Span, before_line, before_word, between, bracketed, cased, class, cut, ends_on, find,
    first_letter, first_word, indent_of, over, pair_at, paragraph, paragraphs, quoted, shift,
    to_word, whole_lines, word_at,
};

/// The largest count a command takes.
const MOST_COUNT: usize = 9_999;
/// The most bytes a count before `i`, `a`, `o` or `p` makes of what it puts in.
const MOST_TYPED: usize = 1 << 20;
/// The most steps `9>` takes at once.
const MOST_STEPS: usize = 50;

/// A message as the vi mode works on it.
pub trait Buffer {
    /// Its lines, one at least.
    fn lines(&self) -> &[String];
    /// Its lines, to change; never left without one.
    fn lines_mut(&mut self) -> &mut Vec<String>;
    /// The cursor: line, and character within it.
    fn place(&self) -> (usize, usize);
    /// Puts the cursor there.
    fn go(&mut self, row: usize, col: usize);
    /// Keeps the text as it is now for [`Buffer::undo`].
    fn snapshot(&mut self);
    /// The text before the last change; `false` when there is none.
    fn undo(&mut self) -> bool;
    /// The change `undo` took back, again; `false` when there is none.
    fn redo(&mut self) -> bool;
    /// The message sent before this one takes its place.
    fn older(&mut self);
    /// The message sent after it, or the one begun.
    fn newer(&mut self);

    /// The characters of line `row`.
    fn chars(&self, row: usize) -> Vec<char> {
        self.lines()[row].chars().collect()
    }

    /// Line `row` becomes `chars`.
    fn put_line(&mut self, row: usize, chars: &[char]) {
        self.lines_mut()[row] = chars.iter().collect();
    }

    /// Puts `text` in at line `row`, character `col`; where it ends.
    fn put_text(&mut self, (row, col): (usize, usize), text: &str) -> (usize, usize) {
        let mut head = self.chars(row);
        let tail: String = head.split_off(col.min(head.len())).into_iter().collect();
        let head: String = head.into_iter().collect();
        let mut pieces: Vec<String> = text.split('\n').map(str::to_owned).collect();
        let last = pieces.len() - 1;
        pieces[0].insert_str(0, &head);
        let end = (row + last, pieces[last].chars().count());
        pieces[last].push_str(&tail);
        self.lines_mut().splice(row..=row, pieces);
        end
    }
}

/// A key as the vi mode knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Esc,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Backspace,
    Delete,
    /// Any other.
    Other,
}

/// A key pressed, and what was held with it. Shift alone only makes a capital.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Press {
    pub key: Key,
    pub ctrl: bool,
    pub alt: bool,
    /// Something is held that makes it another key: anything for a named one, all but Shift for a letter.
    pub held: bool,
}

impl Press {
    /// `key` alone.
    pub fn of(key: Key) -> Self {
        Self {
            key,
            ctrl: false,
            alt: false,
            held: false,
        }
    }
}

/// Which of its modes the input is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Insert,
    /// Something is marked, whole lines of it or not.
    Visual {
        lines: bool,
    },
    /// What is typed takes the place of what stands there (`R`).
    Replace,
}

impl Mode {
    /// As vi writes it: `NORMAL`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Insert => "INSERT",
            Self::Visual { lines: false } => "VISUAL",
            Self::Visual { lines: true } => "V-LINE",
            Self::Replace => "REPLACE",
        }
    }
}

/// What the surface does after a key the vi mode saw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The vi mode did it.
    Done,
    /// The key is the surface's (typing in Insert mode, Ctrl keys, Esc in Normal mode).
    Pass,
    /// Enter after `:` or `/`: there is neither a command line nor a search here, and the owner hears so.
    NoLine,
}

/// A key that waits for the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    None,
    /// `g`: waiting for what makes it a command.
    G,
    /// `"`: waiting for the register's name. There is but one here: the command after it goes on.
    Register,
    /// `q`: waiting for the macro's name.
    Record,
    /// A command there is none of here, waiting for the character that belongs to it.
    Skip,
    /// `:`, `/` or `?`: what follows is no text, up to Enter or Esc, or until its characters are taken back.
    Line(usize),
    /// `r`: waiting for the character to put in.
    Replace,
    /// `f`, `F`, `t` or `T`: waiting for the character to go to.
    Find(char),
    /// `i` or `a` after an operator or in Visual mode: waiting for what to take.
    Object {
        around: bool,
    },
}

/// How an operator takes the way to a motion's end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// Up to it.
    Before,
    /// The character there too (`e`, `$`, `f`).
    With,
    /// Whole lines (`j`, `k`, `G`, `gg`).
    Lines,
}

/// A motion's end.
#[derive(Debug, Clone, Copy)]
struct Target {
    row: usize,
    col: usize,
    reach: Reach,
}

/// The last change, for `.`: its keys, and what was typed after them where they went to Insert.
#[derive(Debug, Clone, Default)]
struct Change {
    keys: Vec<Press>,
    typed: Option<String>,
    /// It took what was marked: this much of it.
    marked: Option<Marked>,
}

/// How much was marked: whole lines or not, how many lines on it ended, and where in the last one — counted from the
/// cursor on the same line, from the line's start on another.
#[derive(Debug, Clone, Copy)]
struct Marked {
    lines: bool,
    rows: usize,
    cols: usize,
    past_end: bool,
}

/// The vi mode's state between keys.
#[derive(Debug, Clone)]
pub struct Vi {
    pub mode: Mode,
    /// `d`, `c`, `y` …, waiting for its motion, and the count typed before it. Those with a `g` before them stand by
    /// their second letter; `#` is any of those that do nothing here (`gq`, `gc` …).
    operator: Option<(char, usize)>,
    pending: Pending,
    count: Option<usize>,
    /// What `d`, `c`, `y` and `x` took, and whether it was whole lines.
    register: (String, bool),
    /// The last `f`, `F`, `t` or `T` and its character, for `;` and `,`.
    found: Option<(char, char)>,
    /// The column `j` and `k` keep to over shorter lines, while the cursor stands where they put it.
    column: Option<((usize, usize), usize)>,
    /// Where the marking began.
    anchor: (usize, usize),
    /// The keys of the command under way.
    keys: Vec<Press>,
    last: Change,
    /// The text and the cursor as Insert mode began: what was typed since is what `.` types again.
    began: Option<(String, (usize, usize))>,
    /// How often what is typed in Insert mode goes in: the count before `i`, `a`, `o` …
    times: usize,
    /// Insert mode began with a line of its own (`o`, `O`): a count makes several of them.
    opened: bool,
    /// The marking reaches past its line's end (`v$`): the line break goes along.
    past_end: bool,
    /// The key at work changes the text: `.` does it again.
    changes: bool,
    /// The spaces Insert mode began with on a line of its own, as the line it came from has them: they go where
    /// nothing is typed after them.
    indent: String,
    /// What stood where `R` wrote, for Backspace; `None` where the line went on.
    over: Vec<Option<char>>,
    /// What was marked last, for `gv`: its two ends, and the mode; `$` took its lines' ends along or not.
    was: Option<(Span, Mode, bool)>,
    /// Where Insert mode was left, for `gi`.
    left: (usize, usize),
    /// `q` was pressed with a name: the next one ends the macro, and none is kept.
    records: bool,
    /// `"_` was typed: what the command after it takes is not kept, but this again, which was taken before.
    spares: Option<(String, bool)>,
}

impl Default for Vi {
    fn default() -> Self {
        Vi {
            mode: Mode::Insert,
            operator: None,
            pending: Pending::None,
            count: None,
            register: (String::new(), false),
            found: None,
            column: None,
            anchor: (0, 0),
            keys: Vec::new(),
            last: Change::default(),
            began: None,
            times: 1,
            opened: false,
            past_end: false,
            changes: false,
            indent: String::new(),
            over: Vec::new(),
            was: None,
            left: (0, 0),
            records: false,
            spares: None,
        }
    }
}

impl Vi {
    /// Whether letters are commands, not text.
    pub fn commands(&self) -> bool {
        self.mode != Mode::Insert
    }

    /// Insert mode, as a message starts; what was taken stays to be put.
    pub fn starts(&mut self) {
        *self = Vi {
            register: std::mem::take(&mut self.register),
            last: std::mem::take(&mut self.last),
            found: self.found,
            ..Vi::default()
        };
    }

    /// The owner marked the bytes `from` to `to` with the mouse, or let a marking go by it: more than one character of
    /// it is Visual mode's, the cursor on its last.
    pub fn takes(&mut self, text: &mut Text, (from, to): (usize, usize)) {
        self.rests();
        let (from, end) = (text.place_of(from), text.place_of(to));
        if from >= end || (end.0, end.1) == (from.0, from.1 + 1) {
            if self.mode == Mode::Replace {
                // A press of the mouse, a paste: what is typed goes on over what stands there.
                self.goes_over_anew();
                return text.go(from.0, from.1);
            }
            self.mode = Mode::Normal;
            text.go(from.0, from.1);
            return stands(text);
        }
        self.mode = Mode::Visual { lines: false };
        (self.anchor, self.past_end) = (from, false);
        let last = if end.1 > 0 {
            (end.0, end.1 - 1)
        } else {
            (end.0 - 1, text.chars(end.0 - 1).len())
        };
        text.go(last.0, last.1);
        stands(text);
    }

    /// What is marked in Visual mode: from its first character up to the one after its last.
    pub fn marked(&self, text: &impl Buffer) -> Option<((usize, usize), (usize, usize))> {
        let Mode::Visual { lines } = self.mode else {
            return None;
        };
        let last = text.lines().len() - 1;
        // The text may have been changed from outside meanwhile.
        let anchor = (self.anchor.0.min(last), self.anchor.1);
        let (from, to) = (anchor.min(text.place()), anchor.max(text.place()));
        let len = text.chars(to.0).len();
        Some(if lines {
            ((from.0, 0), (to.0, len))
        } else {
            let start = from.1.min(text.chars(from.0).len());
            // As vim has it: an empty line's one character is its line break, and `$` takes it along.
            let past = to.1 >= len || self.past_end && to.1 + 1 == len;
            if past && to.0 < last {
                ((from.0, start), (to.0 + 1, 0))
            } else {
                ((from.0, start), (to.0, (to.1 + 1).min(len)))
            }
        })
    }

    /// A key in the input while the vi mode is on.
    pub fn key(&mut self, text: &mut impl Buffer, press: Press) -> Outcome {
        if self.mode == Mode::Insert {
            if press.key != Key::Esc {
                return Outcome::Pass;
            }
            self.typed(text);
            self.leaves(text);
            return Outcome::Done;
        }
        self.fits(text);
        if press.ctrl {
            match press.key {
                Key::Char('r') => {
                    for _ in 0..self.take_count() {
                        text.redo();
                    }
                    self.mode = Mode::Normal;
                    stands(text);
                    return Outcome::Done;
                }
                Key::Char('h') => return self.key(text, Press::of(Key::Backspace)),
                // They scroll and go to another window there; here they would take words out.
                Key::Char('u' | 'w') => {
                    self.rests();
                    return Outcome::Done;
                }
                _ => {
                    self.rests();
                    // The surface may go elsewhere with it: what is typed over goes on from there.
                    self.goes_over_anew();
                    return Outcome::Pass;
                }
            }
        }
        if self.mode == Mode::Replace {
            return self.writes_over(text, press);
        }
        // The history, an undo or a join can leave the cursor after the line's end: Normal mode stands on it.
        stands(text);
        self.command_key(text, press)
    }

    /// Something else than a key of its own is about to change the text — a paste, a word taken back: `u` brings back
    /// what stood there, and what is marked goes, for the paste takes its place.
    pub fn makes_room(&mut self, text: &mut impl Buffer) {
        self.over.clear();
        if !self.commands() || self.mode == Mode::Replace {
            return;
        }
        self.rests();
        text.snapshot();
        if let Some((from, to)) = self.marked(text) {
            cut(text, from, to);
            text.go(from.0, from.1);
        }
        self.mode = Mode::Normal;
    }

    /// The surface's own undo — `again`, its redo —: whatever was begun or marked is left first.
    pub fn takes_back(&mut self, text: &mut impl Buffer, again: bool) {
        self.rests();
        self.goes_over_anew();
        self.mode = Mode::Normal;
        if again {
            text.redo();
        } else {
            text.undo();
        }
        stands(text);
    }

    /// What is typed over what stands there begins anew: Backspace brings back nothing from before, and a count types
    /// none of it again.
    fn goes_over_anew(&mut self) {
        self.over.clear();
        self.times = 1;
    }

    /// The text may have been changed from outside meanwhile: what was kept of a place in it lies in it again.
    fn fits(&mut self, text: &impl Buffer) {
        let row = self.anchor.0.min(text.lines().len() - 1);
        self.anchor = (row, self.anchor.1.min(text.chars(row).len()));
        if self.over.len() > text.place().1 {
            self.over.clear();
        }
    }

    /// Insert mode ends: what was typed goes in as often as the count said.
    fn leaves(&mut self, text: &mut impl Buffer) {
        self.mode = Mode::Normal;
        self.types_on(text);
        let (row, mut col) = text.place();
        let indent = std::mem::take(&mut self.indent);
        // Only the spaces it began with: nothing was meant to stand there.
        if !indent.is_empty()
            && self.last.typed.as_deref() == Some("")
            && text.lines()[row] == indent
        {
            text.put_line(row, &[]);
            col = 0;
        }
        self.left = (row, col);
        // As vi does: Normal mode stands on the last character typed, not after it.
        text.go(row, col.saturating_sub(1));
    }

    /// A key while what is typed takes the place of what stands there.
    fn writes_over(&mut self, text: &mut impl Buffer, press: Press) -> Outcome {
        let (row, col) = text.place();
        match press.key {
            Key::Esc => {
                let start = col.saturating_sub(self.over.len());
                let typed = text.chars(row).into_iter().take(col).skip(start);
                self.last.typed = Some(typed.collect());
                self.overwrites(text, 1);
            }
            Key::Char(c) if !press.alt && !press.held => self.writes(text, c),
            Key::Backspace if !press.held => {
                let mut chars = text.chars(row);
                let at = col.saturating_sub(1);
                match self.over.pop() {
                    Some(Some(was)) => chars[at] = was,
                    Some(None) => drop(chars.remove(at)),
                    None => {}
                }
                text.put_line(row, &chars);
                text.go(row, at);
            }
            key @ (Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End)
                if !press.held =>
            {
                self.goes_over_anew();
                let row = match key {
                    Key::Up => row.saturating_sub(1),
                    Key::Down => (row + 1).min(text.lines().len() - 1),
                    _ => row,
                };
                let len = text.chars(row).len();
                let col = match key {
                    Key::Left => col.saturating_sub(1),
                    Key::Right => (col + 1).min(len),
                    Key::Home => 0,
                    Key::End => len,
                    _ => col.min(len),
                };
                text.go(row, col);
                // As vim has it: `u` takes back what was typed from here on.
                text.snapshot();
            }
            _ => {
                self.goes_over_anew();
                return Outcome::Pass;
            }
        }
        Outcome::Done
    }

    /// What was typed over what stood there goes on as often as the count before `R` said, but for `done` times.
    fn overwrites(&mut self, text: &mut impl Buffer, done: usize) {
        let typed = self.last.typed.clone().unwrap_or_default();
        let most = MOST_TYPED / typed.len().max(1);
        let more = std::mem::replace(&mut self.times, 1).min(most + done) - done;
        for c in typed.repeat(more).chars() {
            self.writes(text, c);
        }
        self.over.clear();
        self.mode = Mode::Normal;
        self.left = text.place();
        text.go(self.left.0, self.left.1.saturating_sub(1));
        stands(text);
    }

    /// `c` over the character the cursor stands on, or after the line's last.
    fn writes(&mut self, text: &mut impl Buffer, c: char) {
        let (row, col) = text.place();
        let mut chars = text.chars(row);
        let stood = chars.get(col).copied();
        match stood {
            Some(_) => chars[col] = c,
            None => chars.push(c),
        }
        self.over.push(stood);
        text.put_line(row, &chars);
        text.go(row, col + 1);
    }

    /// What was typed in Insert mode is kept for `.`: nothing where more than one place was changed.
    fn typed(&mut self, text: &impl Buffer) {
        let Some((before, (row, col))) = self.began.take() else {
            return;
        };
        let at: usize = before
            .split('\n')
            .take(row)
            .map(|line| line.len() + 1)
            .sum::<usize>()
            + before.split('\n').nth(row).map_or(0, |line| {
                line.chars().take(col).map(char::len_utf8).sum::<usize>()
            });
        let (head, tail) = before.split_at(at);
        let now = text.lines().join("\n");
        self.last.typed = now
            .strip_prefix(head)
            .and_then(|rest| rest.strip_suffix(tail))
            .map(str::to_owned);
    }

    /// What was typed goes in as often as the count before `i`, `a` or `o` said.
    fn types_on(&mut self, text: &mut impl Buffer) {
        let more = std::mem::replace(&mut self.times, 1) - 1;
        let typed = self.last.typed.as_ref().filter(|_| more > 0);
        let Some(typed) = typed.filter(|typed| typed.len().saturating_mul(more) <= MOST_TYPED)
        else {
            return;
        };
        let again = if self.opened {
            format!("\n{}{typed}", self.indent)
        } else {
            typed.clone()
        };
        let end = text.put_text(text.place(), &again.repeat(more));
        text.go(end.0, end.1);
    }

    /// The text as it is now is kept for `u`: the key at work changes it.
    fn keeps(&mut self, text: &mut impl Buffer) {
        self.changes = true;
        text.snapshot();
    }

    /// The count typed before a command, 1 without one; it is used up.
    fn take_count(&mut self) -> usize {
        self.count.take().unwrap_or(1).max(1)
    }

    /// Nothing waits any more.
    fn rests(&mut self) {
        (self.operator, self.pending, self.count) = (None, Pending::None, None);
        self.keys.clear();
    }

    /// A key in Normal or Visual mode. What has no vi meaning — Tab, PgUp, a key with Alt, Shift+Tab — is the
    /// surface's.
    fn command_key(&mut self, text: &mut impl Buffer, press: Press) -> Outcome {
        if matches!(self.mode, Mode::Visual { .. }) {
            self.was = Some(((self.anchor, text.place()), self.mode, self.past_end));
        }
        if let Pending::Line(typed) = &mut self.pending
            && !press.held
        {
            match press.key {
                Key::Char(_) => *typed += 1,
                Key::Backspace if *typed > 0 => *typed -= 1,
                Key::Enter | Key::Esc | Key::Backspace => self.rests(),
                _ => {}
            }
            return if press.key == Key::Enter {
                Outcome::NoLine
            } else {
                Outcome::Done
            };
        }
        let waits = self.pending != Pending::None || self.operator.is_some();
        let named = !press.held && self.pending == Pending::None;
        let c = match press.key {
            Key::Char(c) if !press.alt && !press.held => c,
            // Enter is the surface's: it completes a `/` command or sends; a pending key is dropped.
            Key::Enter => {
                self.rests();
                if matches!(self.mode, Mode::Visual { .. }) {
                    self.mode = Mode::Normal;
                }
                return Outcome::Pass;
            }
            Key::Esc if waits || self.count.is_some() => {
                self.rests();
                return Outcome::Done;
            }
            Key::Esc if matches!(self.mode, Mode::Visual { .. }) => {
                self.mode = Mode::Normal;
                return Outcome::Done;
            }
            // The arrows and the like move as their letters do — not after `r`, where they are no character to put in.
            Key::Left | Key::Backspace if named => 'h',
            Key::Right if named => 'l',
            Key::Up if named => 'k',
            Key::Down if named => 'j',
            Key::Home if named => '0',
            Key::End if named => '$',
            Key::Delete if named && self.operator.is_none() => 'x',
            // Nothing for the surface either: it would take a character out.
            Key::Backspace | Key::Delete if !press.held => {
                self.rests();
                return Outcome::Done;
            }
            _ => {
                self.rests();
                return Outcome::Pass;
            }
        };
        if self.keys.is_empty() {
            self.spares = None;
        }
        self.keys.push(Press::of(Key::Char(c)));
        let marked = self.how_much(text);
        let names = self.pending == Pending::Register;
        self.changes = false;
        self.letter(text, c);
        if self.mode == Mode::Normal {
            stands(text);
        }
        // A register's name is but the beginning of its command.
        if !names
            && self.pending == Pending::None
            && self.operator.is_none()
            && self.count.is_none()
        {
            if let Some(kept) = self.spares.take() {
                self.register = kept;
            }
            let keys = std::mem::take(&mut self.keys);
            if self.changes {
                self.last = Change {
                    keys,
                    typed: None,
                    marked,
                };
            }
        }
        Outcome::Done
    }

    /// How much is marked now, for `.` to mark again.
    fn how_much(&self, text: &impl Buffer) -> Option<Marked> {
        let Mode::Visual { lines } = self.mode else {
            return None;
        };
        let place = text.place();
        let (from, to) = (self.anchor.min(place), self.anchor.max(place));
        let rows = to.0 - from.0;
        Some(Marked {
            lines,
            rows,
            cols: if rows == 0 { to.1 - from.1 } else { to.1 },
            past_end: self.past_end,
        })
    }

    fn letter(&mut self, text: &mut impl Buffer, c: char) {
        match std::mem::replace(&mut self.pending, Pending::None) {
            Pending::Replace => return self.replace(text, c),
            Pending::Find(kind) => {
                self.found = Some((kind, c));
                return self.moves(text, kind);
            }
            Pending::Object { around } => return self.object(text, around, c),
            Pending::G => return self.after_g(text, c),
            Pending::Register => {
                self.spares = (c == '_').then(|| self.register.clone());
                return;
            }
            Pending::Record => {
                self.records = true;
                return self.rests();
            }
            Pending::Skip => return self.rests(),
            Pending::Line(_) | Pending::None => {}
        }
        if let Some(digit) = c.to_digit(10)
            && (digit != 0 || self.count.is_some())
        {
            let so_far = self.count.unwrap_or(0).saturating_mul(10);
            self.count = Some(so_far.saturating_add(digit as usize).min(MOST_COUNT));
            return;
        }
        let marks = matches!(self.mode, Mode::Visual { .. });
        let twice = |(operator, _): (char, usize)| {
            operator == c || operator == '#' && matches!(c, 'c' | 'q' | 'w' | '?')
        };
        match c {
            _ if self.operator.is_some_and(twice) => self.doubled(text),
            'g' => self.pending = Pending::G,
            'f' | 'F' | 't' | 'T' => self.pending = Pending::Find(c),
            'i' | 'a' if self.operator.is_some() || marks => {
                self.pending = Pending::Object { around: c == 'a' };
            }
            ':' | '/' | '?' => self.pending = Pending::Line(0),
            '"' if self.operator.is_none() => self.pending = Pending::Register,
            'q' if self.operator.is_none() => {
                if std::mem::take(&mut self.records) {
                    self.rests();
                } else {
                    self.pending = Pending::Record;
                }
            }
            '"' | '\'' | '`' | 'm' | '@' | 'z' | 'Z' | '[' | ']' | 'q' => {
                self.pending = Pending::Skip;
            }
            _ if self.operator.is_some() => self.moves(text, c),
            _ if marks => self.visual(text, c),
            _ => self.command(text, c),
        }
    }

    /// An operator twice takes the line, or as many as the count says.
    fn doubled(&mut self, text: &mut impl Buffer) {
        let count = self.whole_count().unwrap_or(1);
        let Some((operator, _)) = self.operator.take() else {
            return;
        };
        let (row, col) = text.place();
        let some = count == 1 || row + 1 < text.lines().len();
        self.rows(text, operator, count);
        if some && !matches!(operator, 'd' | 'c' | 'y' | '>' | '<') {
            text.go(row, col.min(first_letter(&text.chars(row))));
        }
    }

    /// The letter after `g`.
    fn after_g(&mut self, text: &mut impl Buffer, c: char) {
        let (row, col) = text.place();
        let last = text.lines().len() - 1;
        let alone = self.operator.is_none() && !matches!(self.mode, Mode::Visual { .. });
        match c {
            // `gg` goes to the first line, `3gg` to the third.
            'g' => {
                let line = self.whole_count().map_or(0, |count| count - 1);
                let row = line.min(last);
                let col = self.column_in(text, row);
                let reach = Reach::Lines;
                self.goes(text, Target { row, col, reach });
            }
            'e' | 'E' | '_' => {
                let count = self.whole_count().unwrap_or(1);
                let mut to = (row, col);
                let mut reached = true;
                if c == '_' {
                    reached = count == 1 || row < last;
                    if reached {
                        to.0 = (row + count - 1).min(last);
                        let chars = text.chars(to.0);
                        let letter = chars.iter().rposition(|c| !c.is_whitespace());
                        to.1 = letter.unwrap_or(0);
                    }
                }
                for nth in 0..if c == '_' { 0 } else { count } {
                    let before = before_word(text.lines(), to, c == 'E');
                    reached &= before.is_some() || nth > 0;
                    to = before.unwrap_or(to);
                }
                // An operator takes no way that is not there.
                if !reached && self.operator.is_some() {
                    return self.rests();
                }
                let (row, col) = to;
                self.past_end = false;
                let reach = Reach::With;
                self.goes(text, Target { row, col, reach });
            }
            // As vim has it: an operator takes these by the character, not whole lines.
            'j' | 'k' if self.operator.is_some() => match self.motion(text, c) {
                Some(target) => {
                    let reach = Reach::Before;
                    self.goes(text, Target { reach, ..target });
                }
                None => self.rests(),
            },
            'j' | 'k' => self.moves(text, c),
            'u' | 'U' | '~' | 'c' | 'q' | 'w' | '?' | '@' => {
                let operator = if matches!(c, 'u' | 'U' | '~') { c } else { '#' };
                match self.operator {
                    Some((waits, _)) if waits == operator => self.doubled(text),
                    Some(_) => self.rests(),
                    None if alone => {
                        self.operator = Some((operator, self.count.take().unwrap_or(0)));
                    }
                    None => self.visual(text, operator),
                }
            }
            'v' if self.operator.is_none() => {
                self.rests();
                if let Some(((anchor, place), mode, past_end)) = self.was {
                    let row = place.0.min(last);
                    text.go(row, place.1);
                    stands(text);
                    (self.anchor, self.past_end) = ((anchor.0.min(last), anchor.1), past_end);
                    self.mode = mode;
                }
            }
            'i' | 'I' if alone => {
                self.keeps(text);
                let count = self.take_count();
                let to = if c == 'I' { (row, 0) } else { self.left };
                let row = to.0.min(last);
                text.go(row, to.1.min(text.chars(row).len()));
                self.inserts(text);
                self.times = count;
            }
            'J' if alone => {
                let joins = self.take_count().max(2) - 1;
                self.join(text, row, joins, false);
            }
            'J' if self.operator.is_none() => self.joins_marked(text, false),
            'r' | '\'' | '`' => self.pending = Pending::Skip,
            _ => self.rests(),
        }
    }

    /// The count before the operator and the one after it, each used up: `2d3w` takes six words.
    fn whole_count(&mut self) -> Option<usize> {
        let outer = self
            .operator
            .as_mut()
            .map(|(_, count)| std::mem::replace(count, 0));
        match (outer.filter(|count| *count > 0), self.count.take()) {
            (None, None) => None,
            (outer, inner) => {
                Some((outer.unwrap_or(1).max(1) * inner.unwrap_or(1).max(1)).min(MOST_COUNT))
            }
        }
    }

    /// Motion `c`: the cursor goes there, or the operator that waits takes the way. An operator with a motion it does
    /// not know is dropped whole.
    fn moves(&mut self, text: &mut impl Buffer, c: char) {
        // As vim does: `cw` on a word changes to its end, the space after it stays.
        let (row, col) = text.place();
        let on_word = text
            .chars(row)
            .get(col)
            .is_some_and(|here| !here.is_whitespace());
        let changes = self
            .operator
            .is_some_and(|(operator, _)| operator == 'c' && on_word);
        if matches!(self.mode, Mode::Visual { .. }) {
            self.past_end = c == '$';
        }
        let target = match c {
            'w' if changes => self.word_ends(text, false),
            'W' if changes => self.word_ends(text, true),
            _ => self.motion(text, c),
        };
        match target {
            Some(target) => self.goes(text, target),
            None => self.rests(),
        }
    }

    /// To the end of the word the cursor stands on, `count` words on: its own last letter counts as one.
    fn word_ends(&mut self, text: &impl Buffer, big: bool) -> Option<Target> {
        let count = self.whole_count().unwrap_or(1);
        let (row, mut col) = text.place();
        let chars = text.chars(row);
        let last = chars.get(col + 1).is_none_or(|next| {
            chars
                .get(col)
                .is_none_or(|here| class(*next, big) != class(*here, big))
        });
        let mut row = row;
        for _ in usize::from(last)..count {
            (row, col) = to_word(text.lines(), (row, col), 'e', big);
        }
        let reach = Reach::With;
        Some(Target { row, col, reach })
    }

    /// The cursor goes to `target`, or the operator that waits takes the way there.
    fn goes(&mut self, text: &mut impl Buffer, target: Target) {
        let Some((operator, _)) = self.operator.take() else {
            text.go(target.row, target.col);
            stands(text);
            return;
        };
        let (here, there) = (text.place(), (target.row, target.col));
        let (from, mut to) = (here.min(there), here.max(there));
        if target.reach == Reach::Lines {
            return self.take_rows(text, operator, from.0, to.0);
        }
        let blank = |chars: &[char]| chars.iter().all(|c| c.is_whitespace());
        let begins = blank(&text.chars(from.0)[..from.1.min(text.chars(from.0).len())]);
        if target.reach == Reach::With {
            to.1 += 1;
        } else if to.1 == 0 && to.0 > from.0 {
            // As vim has it: a way that ends where a line begins ends on the line before — all of the lines, where it
            // began before their first word.
            if begins {
                return self.take_rows(text, operator, from.0, to.0 - 1);
            }
            to = (to.0 - 1, text.chars(to.0 - 1).len());
        }
        self.take_span(text, operator, from, to);
    }

    /// Operator `operator` over what a way or an object covers, from `from` up to `to`. As vim has it: `d` over several
    /// lines with nothing else on them takes them whole.
    fn take_span(
        &mut self,
        text: &mut impl Buffer,
        operator: char,
        from: (usize, usize),
        to: (usize, usize),
    ) {
        let blank = |chars: &[char]| chars.iter().all(|c| c.is_whitespace());
        let (first, last) = (text.chars(from.0), text.chars(to.0));
        let whole =
            blank(&first[..from.1.min(first.len())]) && blank(&last[to.1.min(last.len())..]);
        if operator == 'd' && to.0 > from.0 && whole {
            return self.take_rows(text, operator, from.0, to.0);
        }
        self.take(text, operator, from, to);
    }

    /// The column the cursor takes in line `row`: the one it kept to so far, or the line's last.
    fn column_in(&mut self, text: &impl Buffer, row: usize) -> usize {
        let place = text.place();
        let kept = self.column.filter(|(stood, _)| *stood == place);
        let column = kept.map_or(place.1, |(_, column)| column);
        let col = column.min(text.chars(row).len().saturating_sub(1));
        self.column = Some(((row, col), column));
        col
    }

    /// Where motion `c` goes from the cursor; `None` for no motion, or where there is nothing to go to.
    fn motion(&mut self, text: &mut impl Buffer, c: char) -> Option<Target> {
        let (mut row, mut col) = text.place();
        let last = text.lines().len() - 1;
        let mut reach = Reach::Before;
        let alone = self.operator.is_none() && !matches!(self.mode, Mode::Visual { .. });
        let counted = self.whole_count();
        let count = counted.unwrap_or(1);
        match c {
            'G' => {
                // `G` goes to the last line, `5G` to the fifth.
                row = counted.map_or(last, |line| (line - 1).min(last));
                col = self.column_in(text, row);
                reach = Reach::Lines;
            }
            '%' if count > 100 => return None,
            // `50%` goes to the line in the middle.
            '%' if counted.is_some() => {
                row = (count * (last + 1)).div_ceil(100).saturating_sub(1);
                reach = Reach::Lines;
            }
            '%' => return pair_at(text.lines(), (row, col)),
            'f' | 'F' | 't' | 'T' => {
                let (_, wanted) = self.found?;
                return find(&text.chars(row), row, col, (c, wanted), count, false);
            }
            ';' | ',' => {
                let (kind, wanted) = self.found?;
                let kind = match (c, kind) {
                    (';', kind) => kind,
                    (_, kind) if kind.is_lowercase() => kind.to_ascii_uppercase(),
                    (_, kind) => kind.to_ascii_lowercase(),
                };
                return find(&text.chars(row), row, col, (kind, wanted), count, true);
            }
            '0' => col = 0,
            '^' => col = first_letter(&text.chars(row)),
            '|' => col = (count - 1).min(text.chars(row).len().saturating_sub(1)),
            '_' | '+' | '-' => {
                let way = if c == '_' { count - 1 } else { count };
                if way > 0 && (c == '-' && row == 0 || c != '-' && row == last) {
                    return None;
                }
                row = if c == '-' {
                    row.saturating_sub(way)
                } else {
                    (row + way).min(last)
                };
                col = first_letter(&text.chars(row));
                reach = Reach::Lines;
            }
            '{' | '}' => {
                row = paragraph(text.lines(), row, c == '}', count)?;
                col = 0;
                // The text's end is its last character, not a line before which to stop.
                let len = text.chars(row).len();
                if c == '}' && row == last && len > 0 {
                    (col, reach) = (len - 1, Reach::With);
                }
            }
            '$' if count > 1 && row == last => return None,
            '$' => {
                row = (row + count - 1).min(last);
                col = text.chars(row).len().saturating_sub(1);
                self.column = Some(((row, col), usize::MAX));
                reach = Reach::With;
            }
            'h' => col = col.saturating_sub(count),
            'l' | ' ' => col = (col + count).min(text.chars(row).len()),
            'j' | 'k' => {
                // `j` on the last line and `k` on the first go through what was sent, as the arrows do outside the vi
                // mode.
                if alone && (c == 'j' && row == last || c == 'k' && row == 0) {
                    if c == 'j' {
                        text.newer();
                    } else {
                        text.older();
                    }
                    return None;
                }
                if !alone && (c == 'j' && row == last || c == 'k' && row == 0) {
                    return None;
                }
                row = if c == 'j' {
                    (row + count).min(last)
                } else {
                    row.saturating_sub(count)
                };
                col = self.column_in(text, row);
                reach = Reach::Lines;
            }
            'w' | 'W' | 'b' | 'B' | 'e' | 'E' => {
                // Nowhere to go back to.
                if c.eq_ignore_ascii_case(&'b') && (row, col) == (0, 0) {
                    return None;
                }
                let (start, takes) = (row, self.operator.is_some());
                for _ in 0..count {
                    let word = c.to_ascii_lowercase();
                    (row, col) = to_word(text.lines(), (row, col), word, c.is_uppercase());
                }
                if c.eq_ignore_ascii_case(&'e') {
                    reach = Reach::With;
                } else if takes && c.eq_ignore_ascii_case(&'w') && row > start {
                    // An operator over a word stops at its line's end.
                    (row, col) = before_line(text.lines(), start, row, col);
                }
            }
            _ => return None,
        }
        Some(Target { row, col, reach })
    }

    /// `i` or `a` with what to take: a word, what stands in quotes, what stands in brackets.
    fn object(&mut self, text: &mut impl Buffer, around: bool, c: char) {
        let count = self.whole_count().unwrap_or(1);
        let place = text.place();
        let chars = text.chars(place.0);
        // Something is marked already, forward: the word after it is marked too.
        let marks_on = matches!(self.mode, Mode::Visual { .. }) && self.anchor < place;
        let span = match c {
            'p' => {
                let Some((first, last)) = paragraphs(text.lines(), place.0, around, count) else {
                    return self.rests();
                };
                if let Some((operator, _)) = self.operator.take() {
                    text.go(first, if operator == 'd' { place.1 } else { 0 });
                    return self.take_rows(text, operator, first, last);
                }
                self.mode = Mode::Visual { lines: true };
                self.anchor = (first, 0);
                return text.go(last, 0);
            }
            // As vim has it: from an empty line on, that line and the next word, past lines of blanks alone — an empty
            // line is a word too.
            'w' | 'W' if around && chars.is_empty() && !marks_on => {
                (place.0 + 1..text.lines().len()).find_map(|next| {
                    let line = text.chars(next);
                    if line.is_empty() {
                        return Some((place, (next, 0)));
                    }
                    let begins = line.iter().position(|c| !c.is_whitespace())?;
                    let (_, end) = word_at(&line, begins, false, c == 'W')?;
                    Some((place, (next, end)))
                })
            }
            'w' | 'W' => {
                let word = |at| word_at(&chars, at, around, c == 'W');
                let first = word(place.1 + usize::from(marks_on));
                first.map(|(mut from, mut to)| {
                    if marks_on {
                        from = place.1;
                    }
                    // `3iw` takes the words after it too, the space between them counted.
                    for _ in 1..count {
                        to = word(to).map_or(to, |(_, end)| end);
                    }
                    ((place.0, from), (place.0, to))
                })
            }
            '"' | '\'' | '`' => quoted(&chars, place.1, c, around)
                .map(|(from, to)| ((place.0, from), (place.0, to))),
            _ => {
                let pair = match c {
                    '(' | ')' | 'b' => ('(', ')'),
                    '[' | ']' => ('[', ']'),
                    '{' | '}' | 'B' => ('{', '}'),
                    '<' | '>' => ('<', '>'),
                    _ => return self.rests(),
                };
                let found = bracketed(text.lines(), place, pair, around, count);
                let inner = found.filter(|_| !around);
                match inner.and_then(|(from, to)| whole_lines(text.lines(), from, to)) {
                    // The brackets stay on lines of their own: what stands between them is taken as lines.
                    Some((first, last)) if first <= last => match self.operator.take() {
                        Some((operator, _)) => {
                            text.go(first, 0);
                            self.take_rows(text, operator, first, last);
                            if operator == 'd' {
                                let (row, _) = text.place();
                                text.go(row, first_word(&text.chars(row)));
                            }
                            return;
                        }
                        None => Some(((first, 0), (last, text.chars(last).len()))),
                    },
                    Some(_) => return self.rests(),
                    None => found,
                }
            }
        };
        let Some((from, to)) = span else {
            return self.rests();
        };
        match self.operator.take() {
            Some((operator, _)) => {
                // `>` and `<` keep the column the cursor has; lines taken whole leave it where they began.
                if operator == 'd' {
                    text.go(from.0, from.1);
                }
                self.take_span(text, operator, from, to);
            }
            None if from < to => {
                self.mode = Mode::Visual { lines: false };
                self.past_end = false;
                if !(marks_on && matches!(c, 'w' | 'W')) {
                    self.anchor = from;
                }
                // The marking ends on a character, or on a line with none: the last of the line before where the end is
                // a line's start.
                let (row, col) = to;
                let last = if col > 0 || text.chars(row).is_empty() {
                    (row, col.saturating_sub(1))
                } else {
                    (row - 1, text.chars(row - 1).len().saturating_sub(1))
                };
                text.go(last.0, last.1);
            }
            None => {}
        }
    }

    /// Operator `operator` over the text from `from` up to `to`.
    fn take(
        &mut self,
        text: &mut impl Buffer,
        operator: char,
        from: (usize, usize),
        to: (usize, usize),
    ) {
        self.count = None;
        let to = (to.0, to.1.min(text.chars(to.0).len()));
        if self.reworks(text, operator, from, to) {
            return;
        }
        if operator == 'y' {
            if from < to {
                self.register = (between(text.lines(), from, to), false);
            }
            text.go(from.0, from.1);
            return stands(text);
        }
        self.changes = true;
        if from < to || operator == 'c' {
            self.keeps(text);
        }
        if from < to {
            self.register = (between(text.lines(), from, to), false);
            cut(text, from, to);
        }
        text.go(from.0, from.1);
        if operator == 'c' {
            self.inserts(text);
        } else {
            stands(text);
        }
    }

    /// An operator that takes nothing out: `gu gU g~` change the case, `>` and `<` how far the lines stand in. What
    /// else vi has of them (`=`, `!`, `gq`, `gc` …) does nothing here. Whether it was one.
    fn reworks(
        &mut self,
        text: &mut impl Buffer,
        operator: char,
        from: (usize, usize),
        to: (usize, usize),
    ) -> bool {
        match operator {
            'd' | 'c' | 'y' => return false,
            'u' | 'U' | '~' => {
                self.keeps(text);
                // As vim has it: a way that goes nowhere takes the character there.
                let to = if from == to { (to.0, to.1 + 1) } else { to };
                over(text, from, to, |c| cased(c, operator));
            }
            '>' | '<' => {
                self.keeps(text);
                for row in from.0..=to.0 {
                    shift(&mut text.lines_mut()[row], operator == '>');
                }
                let kept = self.column.filter(|(stood, _)| *stood == text.place());
                let col = kept.map_or(text.place().1, |(_, column)| column);
                text.go(from.0, col);
                stands(text);
                return true;
            }
            _ => {}
        }
        text.go(from.0, from.1);
        stands(text);
        true
    }

    /// Operator `operator` over `count` lines from the cursor's; several from the last one are none.
    fn rows(&mut self, text: &mut impl Buffer, operator: char, count: usize) {
        let ((row, _), end) = (text.place(), text.lines().len() - 1);
        if count == 1 || row < end {
            self.take_rows(text, operator, row, (row + count - 1).min(end));
        }
    }

    /// Operator `operator` over lines `from` to `last`, both with it.
    fn take_rows(&mut self, text: &mut impl Buffer, operator: char, from: usize, last: usize) {
        self.count = None;
        let to = (last + 1).min(text.lines().len());
        let col = text.place().1;
        if self.reworks(
            text,
            operator,
            (from, 0),
            (to - 1, text.chars(to - 1).len()),
        ) {
            if !matches!(operator, '>' | '<') {
                text.go(from, col);
                stands(text);
            }
            return;
        }
        // Nothing stands there to take.
        if operator == 'd' && text.lines().iter().all(String::is_empty) && text.lines().len() == 1 {
            return;
        }
        self.register = (text.lines()[from..to].join("\n"), true);
        if operator == 'y' {
            // As vim does: the cursor goes to the first of them.
            text.go(from, col);
            return stands(text);
        }
        self.keeps(text);
        if operator == 'c' {
            text.lines_mut().drain(from + 1..to);
            // As far in as the first of them stood.
            let indent = indent_of(&text.lines()[from]).to_owned();
            text.lines_mut()[from].clone_from(&indent);
            text.go(from, indent.chars().count());
            self.inserts(text);
            self.indent = indent;
            return;
        }
        text.lines_mut().drain(from..to);
        if text.lines().is_empty() {
            text.lines_mut().push(String::new());
        }
        // The cursor keeps its column, as in Neovim.
        let (_, col) = text.place();
        text.go(from, col);
        stands(text);
    }

    /// Insert mode from here; the text before it was kept for `u`.
    fn inserts(&mut self, text: &impl Buffer) {
        self.mode = Mode::Insert;
        (self.times, self.opened, self.count) = (1, false, None);
        self.indent.clear();
        self.began = Some((text.lines().join("\n"), text.place()));
    }

    /// A Normal-mode command, or a motion.
    fn command(&mut self, text: &mut impl Buffer, c: char) {
        let (row, col) = text.place();
        let len = text.chars(row).len();
        match c {
            'd' | 'c' | 'y' | '>' | '<' | '=' | '!' => {
                self.operator = Some((c, self.count.take().unwrap_or(0)))
            }
            'r' => self.pending = Pending::Replace,
            'v' | 'V' => {
                self.count = None;
                (self.mode, self.anchor) = (Mode::Visual { lines: c == 'V' }, (row, col));
                self.past_end = false;
            }
            'i' | 'a' | 'I' | 'A' => {
                self.keeps(text);
                let count = self.take_count();
                let blank = text.chars(row).iter().all(|c| c.is_whitespace());
                let col = match c {
                    'a' => (col + 1).min(len),
                    'I' if !blank => first_word(&text.chars(row)),
                    'A' | 'I' => len,
                    _ => col,
                };
                text.go(row, col);
                self.inserts(text);
                self.times = count;
            }
            'o' | 'O' => {
                self.keeps(text);
                let indent = indent_of(&text.lines()[row]).to_owned();
                let row = if c == 'o' { row + 1 } else { row };
                let count = self.take_count();
                text.lines_mut().insert(row, indent.clone());
                text.go(row, indent.chars().count());
                self.inserts(text);
                (self.times, self.opened, self.indent) = (count, true, indent);
            }
            'R' => {
                self.keeps(text);
                self.times = self.take_count();
                self.over.clear();
                self.mode = Mode::Replace;
            }
            'x' | 'X' => {
                let count = self.take_count();
                let (from, to) = if c == 'x' {
                    (col, (col + count).min(len))
                } else {
                    (col.saturating_sub(count), col)
                };
                self.take(text, 'd', (row, from), (row, to));
            }
            // As Neovim has it: `Y` takes the line's rest, as `D` and `C` do.
            'D' | 'C' | 'Y' => {
                self.operator = Some((c.to_ascii_lowercase(), self.count.take().unwrap_or(0)));
                self.moves(text, '$');
            }
            's' => {
                let to = (col + self.take_count()).min(len);
                self.take(text, 'c', (row, col), (row, to));
            }
            'S' => {
                let count = self.take_count();
                self.rows(text, 'c', count);
            }
            'p' | 'P' => {
                let count = self.take_count();
                self.put(text, c == 'p', count);
            }
            'u' => {
                for _ in 0..self.take_count() {
                    text.undo();
                }
                stands(text);
            }
            '.' => self.again(text),
            '~' => {
                let end = (col + self.take_count()).min(len);
                if col < end {
                    self.keeps(text);
                    over(text, (row, col), (row, end), |c| cased(c, '~'));
                    text.go(row, end);
                    stands(text);
                }
            }
            'J' => {
                let joins = self.take_count().max(2) - 1;
                self.join(text, row, joins, true);
            }
            _ => self.moves(text, c),
        }
    }

    /// A key while something is marked: an operator takes it, a motion marks on.
    fn visual(&mut self, text: &mut impl Buffer, c: char) {
        let Mode::Visual { lines } = self.mode else {
            return;
        };
        let Some((from, to)) = self.marked(text) else {
            return;
        };
        // Capitals take the lines whole, whatever of them is marked.
        let (lines, from, to) = if matches!(c, 'D' | 'X' | 'C' | 'S' | 'R' | 'Y') {
            let (one, other) = (self.anchor.0, text.place().0);
            (true, (one.min(other), 0), (one.max(other), 0))
        } else {
            (lines, from, to)
        };
        let operator = match c {
            'v' | 'V' => {
                self.count = None;
                let whole = c == 'V';
                self.mode = if whole == lines {
                    Mode::Normal
                } else {
                    Mode::Visual { lines: whole }
                };
                return;
            }
            'o' => {
                self.count = None;
                let place = text.place();
                text.go(self.anchor.0, self.anchor.1);
                self.anchor = place;
                self.past_end = false;
                return stands(text);
            }
            'd' | 'x' | 'D' | 'X' => 'd',
            'c' | 's' | 'C' | 'S' | 'R' => 'c',
            'y' | 'Y' => 'y',
            'u' | 'U' | '~' | '=' | '!' | '#' => {
                self.rests_from_marking(text, from);
                self.reworks(text, c, from, to);
                return;
            }
            '>' | '<' => {
                let times = self.take_count().min(MOST_STEPS);
                let last = self.anchor.0.max(text.place().0);
                self.rests_from_marking(text, from);
                self.reworks(text, c, (from.0, 0), (last, 0));
                for row in (from.0..=last)
                    .cycle()
                    .take((times - 1) * (last + 1 - from.0))
                {
                    shift(&mut text.lines_mut()[row], c == '>');
                }
                return stands(text);
            }
            'r' => return self.pending = Pending::Replace,
            'J' => return self.joins_marked(text, true),
            'p' | 'P' => {
                let (put, whole) = self.register.clone();
                self.mode = Mode::Normal;
                // Nothing would be left: what is put stands alone then, without the empty line a text keeps.
                let all = lines && from.0 == 0 && to.0 + 1 == text.lines().len();
                if lines {
                    self.take_rows(text, 'd', from.0, to.0);
                } else {
                    self.take(text, 'd', from, to);
                }
                let taken = std::mem::replace(&mut self.register, (put, whole));
                self.changes = true;
                // Where the marked text stood, not after what is left before it.
                let place = if lines { (from.0, 0) } else { from };
                self.put_at(text, place, lines, all);
                // `P` keeps what it put, `p` takes what was marked for it.
                if c == 'p' {
                    self.register = taken;
                }
                return;
            }
            _ => return self.moves(text, c),
        };
        self.mode = Mode::Normal;
        if lines {
            if operator == 'y' {
                text.go(from.0, 0);
            }
            self.take_rows(text, operator, from.0, to.0);
        } else {
            self.take(text, operator, from, to);
        }
    }

    /// Normal mode again, at the marking's start.
    fn rests_from_marking(&mut self, text: &mut impl Buffer, from: (usize, usize)) {
        (self.mode, self.count) = (Mode::Normal, None);
        text.go(from.0, from.1);
    }

    /// The lines marked become one, a space between where `spaced`.
    fn joins_marked(&mut self, text: &mut impl Buffer, spaced: bool) {
        let Some((from, _)) = self.marked(text) else {
            return;
        };
        let last = self.anchor.0.max(text.place().0);
        self.rests_from_marking(text, from);
        self.join(text, from.0, last.saturating_sub(from.0).max(1), spaced);
    }

    /// `J`: the `joins` lines after `row` join it, a space between; as they are where they are not `spaced` (`gJ`).
    fn join(&mut self, text: &mut impl Buffer, row: usize, joins: usize, spaced: bool) {
        if row + 1 >= text.lines().len() {
            return;
        }
        self.keeps(text);
        for _ in 0..joins {
            if row + 1 >= text.lines().len() {
                break;
            }
            let next = text.lines_mut().remove(row + 1);
            let line = &mut text.lines_mut()[row];
            let col = line.chars().count();
            let next = if spaced { next.trim_start() } else { &next };
            // As vim has it: none after a space, and none before what closes a bracket.
            let ends = line
                .chars()
                .last()
                .is_some_and(|c| !matches!(c, ' ' | '\t'));
            if spaced && ends && !next.is_empty() && !next.starts_with(')') {
                line.push(' ');
            }
            line.push_str(next);
            text.go(row, col);
        }
        stands(text);
    }

    /// `p` after the cursor, `P` before it: whole lines below or above, else inside the line.
    fn put(&mut self, text: &mut impl Buffer, after: bool, count: usize) {
        let (row, col) = text.place();
        let count = count.min(MOST_TYPED / self.register.0.len().max(1)).max(1);
        let (taken, lines) = self.register.clone();
        // An empty line taken (`dd` on one) is something to put; an empty piece of a line is not.
        if taken.is_empty() && !lines {
            return;
        }
        self.keeps(text);
        if lines {
            let at = if after { row + 1 } else { row };
            let put = std::iter::repeat_n(taken.split('\n'), count).flatten();
            let put: Vec<String> = put.map(str::to_owned).collect();
            text.lines_mut().splice(at..at, put);
            text.go(at, first_word(&text.chars(at)));
            return;
        }
        let len = text.chars(row).len();
        let at = (row, (col + usize::from(after)).min(len));
        let end = text.put_text(at, &taken.repeat(count));
        ends_on(text, at, end);
    }

    /// The register put at `place`, where what was marked — whole `lines` of it, or `all` there were — stood; the
    /// change is kept already.
    fn put_at(&mut self, text: &mut impl Buffer, place: (usize, usize), lines: bool, all: bool) {
        let (taken, whole) = self.register.clone();
        if whole || lines {
            let put: Vec<String> = taken.split('\n').map(str::to_owned).collect();
            if lines {
                let at = place.0.min(text.lines().len());
                text.lines_mut().splice(at..at, put);
                if all {
                    text.lines_mut().pop();
                }
                text.go(at, first_word(&text.chars(at)));
            } else {
                // Lines in the middle of one part it.
                let rest = place.1 < text.chars(place.0).len();
                text.put_text(place, &format!("\n{taken}{}", if rest { "\n" } else { "" }));
                let at = place.0 + 1;
                text.go(at, first_word(&text.chars(at)));
            }
            return;
        }
        let end = text.put_text(place, &taken);
        ends_on(text, place, end);
    }

    /// `r`: the characters under the cursor, or all that is marked, become `c`.
    fn replace(&mut self, text: &mut impl Buffer, c: char) {
        if let Some((from, to)) = self.marked(text) {
            self.rests_from_marking(text, from);
            self.keeps(text);
            return over(text, from, to, |_| c);
        }
        let count = self.take_count();
        let (row, col) = text.place();
        if col + count > text.chars(row).len() {
            return;
        }
        self.keeps(text);
        over(text, (row, col), (row, col + count), |_| c);
        text.go(row, col + count - 1);
    }

    /// `.`: the last change again, here.
    fn again(&mut self, text: &mut impl Buffer) {
        let count = self.count.take();
        let change = self.last.clone();
        if change.keys.is_empty() {
            return;
        }
        if let Some(marked) = change.marked {
            // As much as was marked then, from here on.
            let (row, col) = text.place();
            self.anchor = (row, if marked.lines { 0 } else { col });
            self.mode = Mode::Visual {
                lines: marked.lines,
            };
            self.past_end = marked.past_end;
            let last = (row + marked.rows).min(text.lines().len() - 1);
            let on = if marked.rows == 0 { col } else { 0 };
            let end = text.chars(last).len().saturating_sub(1);
            text.go(last, (on + marked.cols).min(end));
        }
        let mut keys = change.keys.as_slice();
        if let Some(count) = count.filter(|_| change.marked.is_none()) {
            // A count of its own takes the place of the change's.
            let digits = keys
                .iter()
                .take_while(|press| matches!(press.key, Key::Char('0'..='9')))
                .count();
            keys = &keys[digits..];
            self.count = Some(count);
        }
        for press in keys {
            if let Key::Char(c) = press.key {
                self.letter(text, c);
            }
        }
        if self.mode == Mode::Insert {
            if let Some(typed) = &change.typed {
                let end = text.put_text(text.place(), typed);
                text.go(end.0, end.1);
            }
            self.last.typed.clone_from(&change.typed);
            self.leaves(text);
            self.began = None;
            stands(text);
        }
        if self.mode == Mode::Replace {
            self.last.typed.clone_from(&change.typed);
            self.overwrites(text, 0);
        }
        self.rests();
        self.last = change;
        // It is no change of its own: what it did is what a next one does again.
        self.changes = false;
    }
}

/// Normal mode stands on a character, never after the line's last.
pub fn stands(text: &mut impl Buffer) {
    let (row, col) = text.place();
    let row = row.min(text.lines().len() - 1);
    text.go(row, col.min(text.chars(row).len().saturating_sub(1)));
}

#[cfg(test)]
#[path = "vi_tests.rs"]
mod tests;
