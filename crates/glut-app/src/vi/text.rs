//! The text the vi mode of a surface with a field of its own works on.

use super::Buffer;

/// The most changes [`Text`] goes back.
const UNDO: usize = 200;

/// Where the owner went in what they sent, from a [`Text`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    Older,
    Newer,
}

/// A [`Text`] before a change: its lines and its cursor.
type Before = (Vec<String>, (usize, usize));

/// A message that lies in a field of another's making: read from it before a key, and written back after.
#[derive(Debug, Clone)]
pub struct Text {
    lines: Vec<String>,
    place: (usize, usize),
    undo: Vec<Before>,
    redo: Vec<Before>,
    /// The owner went through what they sent: the surface puts it in the field.
    pub sent: Option<Sent>,
}

impl Default for Text {
    fn default() -> Self {
        Self {
            lines: vec![String::new()],
            place: (0, 0),
            undo: Vec::new(),
            redo: Vec::new(),
            sent: None,
        }
    }
}

impl Text {
    /// The field holds `text` now, its cursor at byte `at`.
    pub fn reads(&mut self, text: &str, at: usize) {
        self.lines = text.split('\n').map(str::to_owned).collect();
        self.place = self.place_of(at);
        self.sent = None;
    }

    /// The whole of it.
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    /// The byte at which character `col` of line `row` begins.
    pub fn byte(&self, (row, col): (usize, usize)) -> usize {
        let before: usize = self.lines[..row].iter().map(|line| line.len() + 1).sum();
        let within = self.lines[row].chars().take(col).map(char::len_utf8);
        before + within.sum::<usize>()
    }

    /// Where byte `at` stands.
    pub(super) fn place_of(&self, at: usize) -> (usize, usize) {
        let mut left = at;
        for (row, line) in self.lines.iter().enumerate() {
            if left <= line.len() {
                let before = line.char_indices().take_while(|(byte, _)| *byte < left);
                return (row, before.count());
            }
            left -= line.len() + 1;
        }
        let last = self.lines.len() - 1;
        (last, self.lines[last].chars().count())
    }

    /// Whether `text` stood here before a change, or after one taken back.
    pub fn stood_so(&self, text: &str) -> bool {
        let same = |(lines, _): &Before| lines.join("\n") == text;
        self.undo.iter().chain(&self.redo).any(same)
    }

    fn stood(&mut self) -> Before {
        (self.lines.clone(), self.place)
    }
}

impl Buffer for Text {
    fn lines(&self) -> &[String] {
        &self.lines
    }

    fn lines_mut(&mut self) -> &mut Vec<String> {
        &mut self.lines
    }

    fn place(&self) -> (usize, usize) {
        self.place
    }

    fn go(&mut self, row: usize, col: usize) {
        self.place = (row, col);
    }

    fn snapshot(&mut self) {
        let now = self.stood();
        self.undo.push(now);
        if self.undo.len() > UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn undo(&mut self) -> bool {
        let Some(before) = self.undo.pop() else {
            return false;
        };
        let now = self.stood();
        self.redo.push(now);
        (self.lines, self.place) = before;
        true
    }

    fn redo(&mut self) -> bool {
        let Some(after) = self.redo.pop() else {
            return false;
        };
        let now = self.stood();
        self.undo.push(now);
        (self.lines, self.place) = after;
        true
    }

    fn older(&mut self) {
        self.sent = Some(Sent::Older);
    }

    fn newer(&mut self) {
        self.sent = Some(Sent::Newer);
    }
}
