//! The conversation block by block, as the owner reads it with the keys alone (⌘R, the terminal's `⌃X ↑`): a message, a
//! thought, an answer, each of its steps.

use glut::images::Image;
use gpui_kit::SharedString;

use crate::steps::{is_long_letter, verb};
use crate::talk::{Call, Letter, List, OWN};
use crate::texts::{fill, t};

/// A block of the conversation.
#[derive(Debug)]
pub struct Block<'a> {
    /// The name it is drawn and turned under.
    pub id: SharedString,
    /// Which entry of the conversation it lies in.
    pub entry: usize,
    pub holds: Holds<'a>,
}

/// What a block holds.
#[derive(Debug, Clone, Copy)]
pub enum Holds<'a> {
    Mine(&'a str, &'a [Image]),
    Letter(&'a Letter),
    Thought(&'a str),
    /// The model's words, or a line of Glut's own.
    Words(&'a str),
    Step(&'a Call),
    List(&'a List),
}

impl Block<'_> {
    /// Whether it folds.
    pub fn folds(&self) -> bool {
        match self.holds {
            Holds::Letter(letter) => is_long_letter(&letter.text),
            Holds::Thought(_) => true,
            Holds::Step(call) => call.unfolds(),
            _ => false,
        }
    }

    /// Whether it is a step that stands open while the owner `turned` it, or not; `None` for anything else, and for
    /// one that has nothing to show.
    pub fn step_open(&self, turned: bool) -> Option<bool> {
        match self.holds {
            Holds::Step(call) if call.unfolds() => Some(turned != (call.name == OWN)),
            _ => None,
        }
    }

    /// What `c` copies of it: of a step what came back, or what it was called for where nothing did.
    pub fn copied(&self) -> String {
        match self.holds {
            Holds::Mine(text, _) | Holds::Thought(text) | Holds::Words(text) => {
                text.trim().to_owned()
            }
            Holds::Letter(letter) => letter.text.clone(),
            Holds::Step(call) if call.output.trim().is_empty() => {
                call.asked.clone().unwrap_or_else(|| call.target.clone())
            }
            Holds::Step(call) => call.output.clone(),
            Holds::List(list) => {
                let entries = list.parts.iter().flat_map(|part| &part.entries);
                let names = entries.map(|entry| entry.name.as_str());
                names.collect::<Vec<_>>().join("\n")
            }
        }
    }

    /// What a screen reader says as the owner comes to it.
    pub fn says(&self) -> String {
        let texts = t();
        match self.holds {
            Holds::Mine(text, images) => {
                let pictures = images
                    .iter()
                    .map(|image| fill(texts.picture, &[("n", &image.number)]));
                let said = std::iter::once(text.to_owned()).chain(pictures);
                format!("{}: {}", texts.you, said.collect::<Vec<_>>().join(" "))
            }
            Holds::Letter(letter) => format!("{}: {}", letter.title(), letter.text),
            Holds::Thought(text) => format!("{}: {}", texts.thought, text.trim()),
            Holds::Words(text) => text.trim().to_owned(),
            Holds::Step(call) => format!("{} {}", verb(call, texts), call.target),
            Holds::List(list) => list.title.clone(),
        }
    }
}
