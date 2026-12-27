//! The card a session begins with, and the keys that lead through a page's shelf.

use glut_app::text::Tone;
use gpui_kit::{Bounds, Pixels, TestAppContext};

use super::card_tests::Opened;
use super::{PageKind, Stage};
use crate::talk::Said;

impl Opened<'_> {
    fn start_card(&mut self) -> Option<Bounds<Pixels>> {
        // The room of the conversation is known once it was drawn.
        self.visual.run_until_parked();
        self.view.update(self.visual, |_, cx| cx.notify());
        self.visual.run_until_parked();
        self.visual.debug_bounds("start-card")
    }

    /// `said` alone in the conversation.
    fn stands_there(&mut self, said: Vec<Said>) {
        self.view.update(self.visual, |view, cx| {
            let Stage::Talking(live) = &mut view.stage else {
                panic!("a session");
            };
            live.talk.said = said;
            cx.notify();
        });
        self.visual.run_until_parked();
    }
}

#[gpui_kit::test]
fn a_session_begins_with_a_card_until_something_was_said(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.stands_there(Vec::new());
    let alone = opened.start_card().expect("the card");

    let note = Said::Note {
        text: "No price is known for this model.".into(),
        tone: Tone::Quiet,
    };
    opened.stands_there(vec![note.clone()]);
    let beside = opened.start_card().expect("a note of Glut's leaves it");
    assert!(beside.center().y < alone.center().y, "clear of the note");

    let mine = Said::Mine {
        text: "Hello".into(),
        images: Vec::new(),
        names: Vec::new(),
        at: None,
    };
    opened.stands_there(vec![note, mine]);
    assert_eq!(opened.start_card(), None);
}

#[gpui_kit::test]
fn arrows_lead_through_the_parts_of_the_settings(cx: &mut TestAppContext) {
    let opened = Opened::talking(cx);
    opened.view.update(opened.visual, |view, cx| {
        view.page = PageKind::Settings;
        cx.notify();
    });
    opened.visual.run_until_parked();
    let shown = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, cx| view.settings.read(cx).section())
    };
    let mut opened = opened;
    let first = opened
        .visual
        .debug_bounds("shelf-row:settings-providers")
        .expect("the first part");
    opened
        .visual
        .simulate_click(first.center(), gpui_kit::Modifiers::default());
    opened.visual.run_until_parked();
    let begun = shown(&mut opened);
    opened.visual.simulate_keystrokes("up down down");
    assert_eq!(shown(&mut opened), begun, "arrows only lead there");
    opened.strikes("enter");
    let third = shown(&mut opened);
    assert_ne!(third, begun);
    opened.visual.simulate_keystrokes("up up up up");
    opened.strikes("enter");
    assert_eq!(shown(&mut opened), begun, "and end at the first");
}
