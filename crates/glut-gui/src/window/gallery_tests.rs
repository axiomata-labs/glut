//! A conversation's pictures large over the window, in a real window of GPUI's: which there are, what closes them, and
//! that no key pressed there reaches a message, a turn or a question.

use glut::images::Image;
use glut::{Event, FinishReason};
use gpui_kit::{ClipboardEntry, Modifiers, TestAppContext};

use super::card_tests::{Opened, scratch, settle};
use crate::diagram::tests::{plugins, started, until};
use crate::diagram::{Dress, Stage, Wanted};
use crate::look;
use crate::pictures::Picture;
use crate::pictures::tests::drawn;

impl Opened<'_> {
    /// A picture as Glut keeps it, `number` in the conversation.
    fn picture(&mut self, number: u32) -> Image {
        let home = self
            .view
            .read_with(self.visual, |view, _| view.home.clone());
        glut::images::keep(&home, &drawn(image::ImageFormat::Png), number).expect("a picture")
    }

    /// Two messages with a picture each, and a step between them that showed the model one.
    fn talks_of_pictures(&mut self) -> [Image; 3] {
        let images = [1, 2, 3].map(|number| self.picture(number));
        let [first, looked, last] = images.clone();
        self.live(|live| {
            let talk = &mut live.talk;
            talk.mine("Look", &[first]);
            talk.named(vec![Some("before.png".to_owned())]);
            let asked = r#"{"path":"docs/plan.png"}"#;
            talk.event(&Event::tool_call(1, "r1", "read_file", asked));
            talk.event(&Event::tool_result(1, "r1", "read_file", true, "an image"));
            if let Some(crate::talk::Said::Answer { calls, .. }) = talk.said.last_mut() {
                calls[0].images = vec![looked];
            }
            talk.mine("And here", &[last]);
        });
        self.view.update(self.visual, |_, cx| cx.notify());
        self.visual.run_until_parked();
        images
    }

    fn shows_large(&mut self, image: &Image) {
        self.view.update(self.visual, |view, cx| {
            let own = view.own_id().expect("a session");
            view.show_picture(&own, image, cx);
        });
        self.visual.run_until_parked();
    }

    /// What stands under the picture shown large; `None` while none is.
    fn large(&mut self) -> Option<String> {
        self.view.read_with(self.visual, |view, _| {
            view.gallery.shown().map(str::to_owned)
        })
    }

    fn strike(&mut self, key: &str) {
        self.visual.simulate_keystrokes(key);
        self.visual.run_until_parked();
    }
}

#[gpui_kit::test]
fn a_press_on_a_picture_shows_it_large_among_all_of_the_conversation(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_of_pictures();
    assert_eq!(opened.large(), None);
    let key = opened.visual.debug_bounds("picture-1").expect("a picture");
    opened
        .visual
        .simulate_click(key.center(), Modifiers::default());
    opened.visual.run_until_parked();
    let first = opened.large().expect("it stands large");
    assert!(first.starts_with("before.png · 8×4 · "), "{first}");
    opened.strike("pagedown");
    let looked = opened.large().expect("the next one");
    assert!(looked.starts_with("docs/plan.png · "), "{looked}");
    opened.strike("pagedown");
    assert!(
        opened.large().expect("the last one").contains('3'),
        "by its number"
    );
    opened.strike("pagedown");
    opened.strike("pageup");
    assert!(opened.large().expect("back").starts_with("docs/plan.png"));
    opened.strike("escape");
    assert_eq!(opened.large(), None);
}

#[gpui_kit::test]
fn a_key_pressed_over_a_picture_is_none_of_the_messages_and_stops_no_turn(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let images = opened.talks_of_pictures();
    opened.sends("Go on");
    assert!(opened.live(|live| live.busy()));
    opened.writes("half a word");
    opened.shows_large(&images[0]);
    opened.strike("x");
    opened.strike("enter");
    opened.strike("cmd-f");
    opened.strike("escape");
    assert_eq!(opened.large(), None);
    assert!(
        opened.live(|live| live.busy()),
        "it closed the picture alone"
    );
    assert_eq!(opened.typed(), "half a word");
    // The message has its keys again.
    opened.strike("s");
    assert_eq!(opened.typed(), "half a words");
}

#[gpui_kit::test]
fn a_question_closes_it_and_a_key_meant_for_the_picture_answers_nothing(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let images = opened.talks_of_pictures();
    opened.shows_large(&images[0]);
    let mut answer = opened.ask("cargo test");
    assert_eq!(opened.large(), None);
    opened.strike("y");
    assert!(answer.try_recv().is_err(), "it only just came up");
    settle();
    opened.strike("y");
    assert!(answer.try_recv().is_ok());
}

#[gpui_kit::test]
fn a_question_that_was_there_already_waits_under_the_picture(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let images = opened.talks_of_pictures();
    let mut answer = opened.ask("cargo test");
    settle();
    opened.shows_large(&images[2]);
    opened.strike("y");
    assert!(answer.try_recv().is_err(), "the card is not in sight");
    assert!(opened.large().is_some());
    opened.strike("escape");
    opened.strike("y");
    assert!(answer.try_recv().is_err(), "it only just came back");
    settle();
    opened.strike("y");
    assert!(answer.try_recv().is_ok());
}

#[gpui_kit::test]
fn what_waits_over_the_field_is_looked_at_by_itself(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_of_pictures();
    let waiting = [(7, Some("after.png")), (9, None)].map(|(id, name)| Picture {
        id,
        name: name.map(str::to_owned),
        image: opened.picture(0),
        drawn: None,
    });
    opened.view.update(opened.visual, |view, cx| {
        view.pictures = waiting.into();
        view.show_waiting(9, cx);
    });
    opened.visual.run_until_parked();
    let pasted = opened.large().expect("the pasted one");
    assert!(pasted.starts_with("Pasted picture · "), "{pasted}");
    opened.strike("pageup");
    assert!(opened.large().expect("the other").starts_with("after.png"));
}

#[gpui_kit::test]
fn the_reading_goes_on_where_it_was_once_the_picture_closed(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_of_pictures();
    opened
        .view
        .update(opened.visual, |view, cx| view.read_blocks(cx));
    opened.visual.run_until_parked();
    let at = |opened: &mut Opened<'_>| {
        opened.view.read_with(opened.visual, |view, _| {
            view.chosen_block().map(|chosen| chosen.id.to_owned())
        })
    };
    let read = at(&mut opened).expect("a block is read");
    opened.strike("enter");
    assert!(opened.large().is_some(), "the last message's picture");
    opened.strike("escape");
    assert_eq!(at(&mut opened), Some(read));
}

#[gpui_kit::test]
fn one_glut_does_not_keep_is_not_shown(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let own = scratch("no-picture").join("private.png");
    std::fs::write(&own, drawn(image::ImageFormat::Png)).expect("a file");
    let mut foreign = crate::pictures::tests::image(1);
    foreign.path = own;
    opened.live(|live| live.talk.mine("Look", std::slice::from_ref(&foreign)));
    opened.shows_large(&foreign);
    assert_eq!(opened.large(), None);
    opened.ends(FinishReason::Answered);
}

#[gpui_kit::test]
fn what_is_read_keeps_its_size_behind_a_picture(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_of_pictures();
    let sized = |opened: &mut Opened<'_>| {
        opened
            .view
            .update(opened.visual, |view, cx| view.size_text(Some(true), cx));
        opened.visual.run_until_parked();
        opened.visual.update(|_, cx| look::reading_scale(cx))
    };
    let home = scratch("picture-sized");
    let before = opened.visual.update(|_, cx| {
        look::start(home, cx);
        look::reading_scale(cx)
    });
    let picture = opened.picture(0);
    opened.shows_large(&picture);
    assert_eq!(sized(&mut opened).to_bits(), before.to_bits());
    opened.strike("escape");
    assert!(sized(&mut opened) > before);
}

#[gpui_kit::test]
fn a_drawn_code_block_stands_large_by_itself_and_is_copied_as_a_picture(cx: &mut TestAppContext) {
    let owners = plugins("large");
    let diagrams = started(&owners, cx);
    let mut opened = Opened::talking(cx);
    let shows = |opened: &mut Opened| {
        opened.view.update(opened.visual, |view, cx| {
            view.show_drawing("boxes", "a box", cx);
        });
        opened.visual.run_until_parked();
    };
    shows(&mut opened);
    assert_eq!(opened.large(), None, "nothing is drawn yet: no empty box");
    let dress = opened
        .visual
        .update(|_, cx| Dress::of(&schimmer::shell::Palette::of(cx)));
    let is_drawn = |wanted| {
        let stage = diagrams.stage("boxes", "a box", dress, wanted);
        matches!(stage, Some(Stage::Drawn(_)))
    };
    until(opened.visual, || is_drawn(Wanted::Beside));
    shows(&mut opened);
    assert_eq!(opened.large().as_deref(), Some("boxes"));
    // The small one stands in for the large one until that is drawn.
    until(opened.visual, || is_drawn(Wanted::Large));
    opened.view.update(opened.visual, |_, cx| cx.notify());
    opened.visual.run_until_parked();
    opened
        .view
        .update(opened.visual, |view, cx| view.copy_picture(0, cx));
    let copied = opened.visual.read_from_clipboard().expect("a picture");
    let [ClipboardEntry::Image(picture)] = copied.entries() else {
        panic!("a picture alone");
    };
    let read = image::load_from_memory(&picture.bytes).expect("a PNG file");
    assert!(read.width() > 160 && read.height() > 80);
    opened.strike("escape");
    assert_eq!(opened.large(), None);
}

#[gpui_kit::test]
fn a_code_block_a_plugin_draws_stands_in_the_answer_as_its_picture(cx: &mut TestAppContext) {
    let owners = plugins("answer");
    let diagrams = started(&owners, cx);
    let mut opened = Opened::talking(cx);
    let answers = |opened: &mut Opened, fence: &str| {
        let text = format!("So it goes:\n\n```{fence}\na box\n```\n\nThat is all.");
        opened.live(|live| {
            live.talk.begin();
            live.talk.event(&Event::AssistantText { turn: 1, text });
            live.talk.ended();
        });
        opened.view.update(opened.visual, |_, cx| cx.notify());
        opened.visual.run_until_parked();
    };
    answers(&mut opened, "rust");
    assert_eq!(opened.visual.debug_bounds("code-picture"), None);
    answers(&mut opened, "boxes");
    let dress = opened
        .visual
        .update(|_, cx| Dress::of(&schimmer::shell::Palette::of(cx)));
    until(opened.visual, || {
        let stage = diagrams.stage("boxes", "a box", dress, Wanted::Beside);
        matches!(stage, Some(Stage::Drawn(_)))
    });
    opened.visual.run_until_parked();
    let picture = opened.visual.debug_bounds("code-picture");
    let picture = picture.expect("the answer shows it by itself, once it is drawn");
    opened
        .visual
        .simulate_click(picture.center(), Modifiers::default());
    opened.visual.run_until_parked();
    assert_eq!(opened.large().as_deref(), Some("boxes"));
}
