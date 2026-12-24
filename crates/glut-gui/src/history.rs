//! Where the owner reads in the conversation: every session keeps its own place while another one shows, the search
//! goes off from it and back to it, and keys pressed elsewhere scroll it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::*;
use schimmer::parts::ChatPlace;

/// How many sessions keep their place at most: beyond that they are forgotten, and each opens at its end.
const MOST_PLACES: usize = 32;

/// The conversation that shows, by its session.
#[derive(Default)]
pub struct History {
    session: String,
    /// Where the owner stands in it.
    pub place: ChatPlace,
    /// Where they stood in the ones shown before.
    others: Vec<(String, ChatPlace)>,
    drawn: Rc<Drawn>,
}

/// What was in sight as it was last laid out.
#[derive(Default)]
struct Drawn {
    area: Cell<Bounds<Pixels>>,
    entries: RefCell<Vec<usize>>,
}

impl History {
    /// It is `session`'s now.
    pub fn of(&mut self, session: &str) {
        if self.session == session {
            return;
        }
        let kept = self.others.iter().position(|(of, _)| of == session);
        let place = kept.map(|at| self.others.remove(at).1).unwrap_or_default();
        let left = std::mem::replace(&mut self.place, place);
        let was = std::mem::replace(&mut self.session, session.to_owned());
        if self.others.len() >= MOST_PLACES {
            // The one left longest ago.
            self.others.remove(0);
        }
        self.others.push((was, left));
        self.drawn.entries.borrow_mut().clear();
    }

    /// The session `session`, seen beside the one that shows, has a place of its own from here on.
    pub fn keeps(&mut self, session: &str) {
        if self.session != session && self.place_of(session).is_none() {
            self.others.push((session.to_owned(), ChatPlace::default()));
        }
    }

    /// Where the owner stood in `session`, which does not show.
    pub fn place_of(&self, session: &str) -> Option<&ChatPlace> {
        let kept = self.others.iter().find(|(of, _)| of == session);
        kept.map(|(_, place)| place)
    }

    /// Whether entry `at` was in sight, a part of it at least.
    pub fn shows(&self, at: usize) -> bool {
        self.drawn.entries.borrow().contains(&at)
    }

    /// The first entry that was in sight.
    #[cfg(test)]
    pub fn first(&self) -> Option<usize> {
        self.drawn.entries.borrow().iter().min().copied()
    }

    /// Notes where the conversation stands: an element that draws nothing, laid before it in the same room.
    pub fn stands(&self) -> impl IntoElement + use<> {
        let drawn = Rc::clone(&self.drawn);
        canvas(
            move |bounds, _, _| {
                drawn.area.set(bounds);
                drawn.entries.borrow_mut().clear();
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
    }

    /// `entry`, the one at `at`, noted once it is in sight: those the list only measures are laid out, not placed.
    pub fn noted(&self, at: usize, entry: AnyElement) -> impl IntoElement + use<> {
        let drawn = Rc::clone(&self.drawn);
        let notes = canvas(
            move |_, _, _| drawn.entries.borrow_mut().push(at),
            |_, (), _, _| {},
        );
        div()
            .relative()
            .w_full()
            .child(entry)
            .child(notes.absolute().size_0())
    }

    /// Scrolls by `pages`, each as high as what is in sight, down where it is more than nothing.
    pub fn scroll_pages(&self, pages: f32, window: &mut Window, cx: &mut App) {
        // What would stand that far off is brought to the middle.
        let area = self.drawn.area.get();
        let off = point(Pixels::ZERO, area.size.height * pages);
        let there = Bounds::new(area.center() + off, Size::default());
        self.place.into_sight(there, window, cx);
    }
}
