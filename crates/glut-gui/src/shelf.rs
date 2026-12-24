//! How Schimmer's `Shelf` stands beside a page of Glut's window: it folds by the tab on the page's edge and by its key,
//! in a narrow window by itself. `Shelf::slab` would make a drawer of it there, a second way to the same.

use gpui_kit::{App, IntoElement, SharedString, Window};
use schimmer::shell::{Ground, Slab, text_scale};

/// Its narrowest, and its width until the owner pulls it, px: as `Shelf::slab` has them.
const LEAST: f32 = 200.;
const WIDTH: f32 = 268.;

/// The slab of `shelf`, which is called `name`, `folded` or open; `on_fold` is told what its tab asks.
pub fn beside(
    id: &'static str,
    name: impl Into<SharedString>,
    shelf: impl IntoElement,
    folded: bool,
    on_fold: impl Fn(bool, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Slab {
    // Larger names want more room.
    let scale = text_scale(cx);
    Slab::new(id, shelf)
        .ground(Ground::Deep)
        .min(LEAST * scale)
        .grow(0.)
        .width(Some(WIDTH * scale))
        .folds(name)
        .folded(folded)
        .on_fold(on_fold)
}
