//! What is looked for in the file beside the conversation, and where in it that stands. What the window does with it is
//! `window/seek.rs`'s.

use gpui_kit::component::input::InputState;
use gpui_kit::{Entity, SharedString, Subscription};
use schimmer::parts::{Sought, hits_in};

use crate::texts::{fill, t};

/// The search under way in a file.
pub struct Seek {
    pub field: Entity<InputState>,
    words: SharedString,
    /// Where each place begins, in bytes of the text as it is drawn.
    pub places: Vec<usize>,
    /// The place the owner is at, counted from the top.
    pub at: usize,
    /// Where the owner read as it began, in bytes: other words are looked for from there on.
    from: usize,
    _typed: Subscription,
}

impl Seek {
    /// A search in `text`, read from the line `top` on; `typed` hears its `field`.
    pub fn new(field: Entity<InputState>, typed: Subscription, text: &str, top: u32) -> Self {
        Self {
            field,
            words: SharedString::default(),
            places: Vec::new(),
            at: 0,
            from: begins(text, top),
            _typed: typed,
        }
    }

    /// Looks for `words` in `text`; whether they are others than before.
    pub fn typed(&mut self, words: SharedString, text: &str) -> bool {
        let anew = words != self.words;
        if anew {
            self.words = words;
            self.looks(text, self.from);
        }
        anew
    }

    /// On to the next place, or `back` to the one before, round and round.
    pub fn on(&mut self, back: bool) {
        let count = self.places.len();
        if count > 0 {
            self.at = (self.at + if back { count - 1 } else { 1 }) % count;
        }
    }

    /// Looks for the words anew: the place is the first `from` there on, else the first of all.
    fn looks(&mut self, text: &str, from: usize) {
        self.places = hits_in(text, &self.words)
            .into_iter()
            .map(|place| place.start)
            .collect();
        let next = self.places.iter().position(|place| *place >= from);
        self.at = next.unwrap_or_default();
    }

    /// The file's text was `before` and is `text` now: the owner stays at their place, or comes to the next one where it
    /// is gone.
    pub fn renew(&mut self, before: &str, text: &str) {
        let there = self.places.get(self.at).copied().unwrap_or(self.from);
        self.from = moved(before, text, self.from);
        self.looks(text, moved(before, text, there));
    }

    /// What the file marks; nothing before there are words.
    pub fn sought(&self) -> Option<Sought> {
        let words = !self.words.trim().is_empty();
        words.then(|| Sought::new(self.words.clone()).current(self.at))
    }

    /// What came of it, in words.
    pub fn says(&self) -> String {
        match self.places.len() {
            0 if self.words.trim().is_empty() => String::new(),
            0 => t().find_none.to_owned(),
            count => fill(t().find_count, &[("at", &(self.at + 1)), ("count", &count)]),
        }
    }
}

/// Where the byte `at` of `before` is in `text`, which is the same but for a part written anew: what stands behind that
/// part is as far from the end as it was.
fn moved(before: &str, text: &str, at: usize) -> usize {
    let same = before.bytes().rev().zip(text.bytes().rev());
    let behind = same.take_while(|(was, is)| was == is).count();
    match before.len().checked_sub(at) {
        Some(left) if left <= behind => text.len() - left,
        _ => at,
    }
}

/// Where the line `line`, counted from 1, begins in `text`, in bytes.
fn begins(text: &str, line: u32) -> usize {
    let before = usize::try_from(line.saturating_sub(1)).unwrap_or(usize::MAX);
    let lines = text.split_inclusive('\n').take(before);
    lines.map(str::len).sum()
}

#[cfg(test)]
mod tests {
    use super::{begins, moved};

    #[test]
    fn a_line_begins_after_those_before_it() {
        let text = "one\r\ntwo\n\nfour";
        let at = [1, 2, 3, 4, 9].map(|line| begins(text, line));
        assert_eq!(at, [0, 5, 9, 10, 14]);
    }

    #[test]
    fn a_place_goes_with_what_is_written_above_it_alone() {
        let before = "fn a\nfn b\n";
        assert_eq!(moved(before, "fn zero\nfn a\nfn b\n", 0), 8);
        assert_eq!(moved(before, "fn a\nfn zero\nfn b\n", 5), 13);
        assert_eq!(moved(before, "fn a\nfn zero\nfn b\n", 0), 0);
        assert_eq!(moved(before, "fn b\n", 5), 0);
        assert_eq!(moved(before, "fn a\nfn c\n", 5), 5);
        assert_eq!(moved(before, "", 5), 5);
    }
}
