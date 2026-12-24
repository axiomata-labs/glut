//! What a page says where it has nothing to show: a sign and a sentence on a card, never bare words on its ground.

use gpui_kit::assets::IconName;
use gpui_kit::component::h_flex;
use gpui_kit::*;
use schimmer::parts::{Card, EmptyState, Spinner, grown};
use schimmer::shell::Palette;

/// The widest such a card gets, px: a sentence is read at a glance.
const WIDTH: f32 = 440.;
/// The room round it, and in the small one that says what is waited for, px.
const AROUND: f32 = 16.;
const WAIT_PAD_X: f32 = 16.;
const WAIT_PAD_Y: f32 = 9.;
const WAIT_GAP: f32 = 9.;

/// `says` in the middle of a page.
pub fn blank(icon: IconName, says: impl Into<SharedString>) -> AnyElement {
    card(EmptyState::new(icon, says))
}

/// `state` on its card, in the middle of a page.
pub fn card(state: EmptyState) -> AnyElement {
    let card = Card::new().child(state);
    in_the_middle(div().w_full().max_w(grown(WIDTH)).child(card))
}

/// What a page waits for, in its middle: a moment's word.
pub fn waits(id: &'static str, says: &'static str, cx: &App) -> AnyElement {
    let palette = Palette::of(cx);
    let word = h_flex()
        .gap(grown(WAIT_GAP))
        .px(grown(WAIT_PAD_X))
        .py(grown(WAIT_PAD_Y))
        .rounded_full()
        .border_1()
        .border_color(palette.ink.opacity(palette.edge))
        .bg(palette.card)
        .text_sm()
        .text_color(palette.card_quiet)
        .child(Spinner::new(id, says))
        .child(says);
    in_the_middle(word)
}

/// `part` in the middle of what holds it.
pub fn in_the_middle(part: impl IntoElement) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .p(px(AROUND))
        .child(part)
        .into_any_element()
}
