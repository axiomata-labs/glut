//! Drawing on a picture, in a real window of GPUI's: what becomes of it, that nothing drawn is lost by a slip, and that
//! no key pressed there reaches a message or a question.

use std::time::Instant;

use glut::images::Image;
use glut_app::ask::SETTLE;
use gpui_kit::TestAppContext;
use schimmer::parts::Markup;

use super::card_tests::{Opened, settle};
use super::commands::Question;
use crate::pictures::Picture;
use crate::talk::Said;

const PAPER: image::Rgb<u8> = image::Rgb([250, 250, 250]);

impl Opened<'_> {
    /// An empty picture as Glut keeps it, `number` in the conversation.
    fn paper(&mut self, number: u32) -> Image {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(240, 160, PAPER)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .expect("a picture");
        let home = self
            .view
            .read_with(self.visual, |view, _| view.home.clone());
        glut::images::keep(&home, &bytes.into_inner(), number).expect("it is kept")
    }

    /// One waits over the field, called `after.png`; its number.
    fn paper_waits(&mut self) -> u64 {
        let image = self.paper(0);
        self.view.update(self.visual, |view, cx| {
            view.pictures = vec![Picture {
                id: 7,
                name: Some("after.png".into()),
                image,
                drawn: None,
            }];
            view.show_waiting(7, cx);
        });
        self.visual.run_until_parked();
        7
    }

    /// The key with the pen under the picture that stands large.
    fn takes_the_pen(&mut self) {
        self.view
            .update(self.visual, |view, cx| view.draw_on_large(0, cx));
        self.visual.run_until_parked();
    }

    fn plays(&mut self, keys: &str) {
        self.visual.simulate_keystrokes(keys);
        self.visual.run_until_parked();
    }

    /// A rectangle from the middle of the picture, by the keys alone.
    fn draws_a_rectangle(&mut self) {
        self.plays("r space shift-right shift-right shift-down space");
    }

    fn draws(&mut self) -> bool {
        self.view
            .read_with(self.visual, |view, _| view.marking.is_open())
    }

    fn asks_about_marks(&mut self) -> bool {
        self.view.read_with(self.visual, |view, _| {
            matches!(view.asking, Some(Question::DropMarks))
        })
    }

    fn waiting(&mut self) -> Vec<Picture> {
        self.view.read_with(self.visual, |view, _| {
            assert!(view.reading_pictures.is_empty());
            view.pictures.clone()
        })
    }
}

/// How many of the picture's points are not paper.
fn inked(image: &Image) -> usize {
    let read = image::open(&image.path).expect("it is kept").into_rgb8();
    assert_eq!(read.dimensions(), (240, 160));
    read.pixels().filter(|pixel| **pixel != PAPER).count()
}

#[gpui_kit::test]
fn what_is_drawn_goes_with_the_picture_that_waits_and_can_be_taken_away(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let id = opened.paper_waits();
    let before = opened.waiting();
    opened.takes_the_pen();
    assert!(opened.draws());
    opened.draws_a_rectangle();
    opened.plays("secondary-enter");
    assert!(!opened.draws());
    let [once] = opened.waiting().try_into().expect("one, as before");
    assert_eq!(once.id, id);
    assert_eq!(once.name.as_deref(), Some("after.png, with my marks"));
    assert!(inked(&once.image) > 100);
    let drawn = once.drawn.as_ref().expect("what was drawn stays apart");
    assert_eq!(drawn.markup.marks().len(), 1);
    assert_eq!((inked(&drawn.under), &drawn.under), (0, &before[0].image));

    // Drawn on again, it goes on with what is there — not with the picture that has it in it.
    opened
        .view
        .update(opened.visual, |view, cx| view.draw_on_waiting(id, cx));
    opened.visual.run_until_parked();
    opened.plays("a space shift-left space secondary-enter");
    let [twice] = opened.waiting().try_into().expect("still one");
    let drawn = twice.drawn.as_ref().expect("both");
    assert_eq!(drawn.markup.marks().len(), 2);
    assert_eq!(twice.name, once.name);
    assert!(inked(&twice.image) > inked(&once.image));

    // Nothing changed, nothing is painted anew; all of it taken away, the picture is what it was.
    for (markup, wanted) in [
        (drawn.markup.clone(), vec![twice.clone()]),
        (Markup::default(), before),
    ] {
        opened
            .view
            .update(opened.visual, |view, cx| view.draw_on_waiting(id, cx));
        opened
            .view
            .update(opened.visual, |view, cx| view.marked(markup, cx));
        opened.visual.run_until_parked();
        assert_eq!(opened.waiting(), wanted);
    }
}

#[gpui_kit::test]
fn one_of_the_conversation_is_drawn_on_for_the_next_message(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let said = opened.paper(1);
    opened.live(|live| {
        live.talk.mine("Look", std::slice::from_ref(&said));
        live.talk.named(vec![Some("before.png".to_owned())]);
    });
    opened.writes("Move this");
    opened.view.update(opened.visual, |view, cx| {
        let own = view.own_id().expect("a session");
        view.show_picture(&own, &said, cx);
    });
    opened.visual.run_until_parked();
    opened.takes_the_pen();
    opened.draws_a_rectangle();
    opened.plays("secondary-enter");
    let [drawn] = opened.waiting().try_into().expect("a new one");
    assert!(inked(&drawn.image) > 0 && inked(&said) == 0);
    // The field has its keys again, with what stood in it.
    opened.plays("!");
    assert_eq!(opened.typed(), "Move this!");
    opened.sends("Move this");
    let sent = opened.live(|live| match live.talk.said.last() {
        Some(Said::Mine { images, names, .. }) => (images.len(), names.clone()),
        other => panic!("{other:?}"),
    });
    let name = Some("before.png, with my marks".to_owned());
    assert_eq!(sent, (1, vec![name]));
}

#[gpui_kit::test]
fn what_is_drawn_is_lost_only_by_the_owners_word(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.paper_waits();
    let before = opened.waiting();
    opened.takes_the_pen();
    // The large view it began in has faded out by then.
    settle();
    opened.view.update(opened.visual, |_, cx| cx.notify());
    opened.visual.run_until_parked();
    opened.plays("escape");
    assert!(!opened.draws() && !opened.asks_about_marks(), "none yet");
    opened.plays("h i");
    assert_eq!(opened.typed(), "hi", "the field has the keys again");
    opened
        .view
        .update(opened.visual, |view, cx| view.draw_on_waiting(7, cx));
    opened.visual.run_until_parked();
    opened.draws_a_rectangle();
    opened.plays("escape");
    assert!(opened.draws() && opened.asks_about_marks());
    settle();
    opened.plays("escape");
    assert!(opened.draws() && !opened.asks_about_marks(), "it goes on");
    // The room has its keys back.
    opened.draws_a_rectangle();
    opened.plays("escape");
    assert!(opened.asks_about_marks());
    settle();
    opened.plays("enter");
    assert!(!opened.draws() && !opened.asks_about_marks());
    assert_eq!(opened.waiting(), before);
    opened.plays("!");
    assert_eq!(opened.typed(), "hi!");
}

#[gpui_kit::test]
fn who_reads_by_the_keys_reads_on_where_nothing_was_drawn(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let said = opened.paper(1);
    opened.live(|live| live.talk.mine("Look", std::slice::from_ref(&said)));
    let reads = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, _| view.reader.is_some())
    };
    opened.view.update(opened.visual, |_, cx| cx.notify());
    opened.visual.run_until_parked();
    opened.plays(if cfg!(target_os = "macos") {
        "cmd-r"
    } else {
        "alt-r"
    });
    assert!(reads(&mut opened));
    for thrown_away in [false, true] {
        opened.plays("enter");
        opened.takes_the_pen();
        settle();
        opened.view.update(opened.visual, |_, cx| cx.notify());
        opened.visual.run_until_parked();
        assert!(opened.draws() && reads(&mut opened));
        if thrown_away {
            opened.draws_a_rectangle();
            opened.plays("escape");
            settle();
            opened.plays("enter");
        } else {
            opened.plays("escape");
        }
        assert!(
            !opened.draws() && reads(&mut opened),
            "thrown away: {thrown_away}"
        );
        settle();
        opened.view.update(opened.visual, |_, cx| cx.notify());
        opened.visual.run_until_parked();
        assert!(reads(&mut opened), "and stays so: {thrown_away}");
    }
    // The keys are the reading's: Escape ends it, and the field has them.
    opened.plays("x escape");
    assert!(!reads(&mut opened) && opened.typed().is_empty());
    opened.plays("h i");
    assert_eq!(opened.typed(), "hi");
}

#[gpui_kit::test]
fn glut_does_not_quit_over_a_drawing_unasked(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let paper = opened.paper(1);
    opened.view.update(opened.visual, |view, cx| {
        assert!(view.may_quit(cx));
        view.draw_on(&paper, None, cx);
        assert!(!view.may_quit(cx));
        view.quit_answer(false, cx);
        assert!(view.marking.is_open());
    });
}

#[gpui_kit::test]
fn words_that_come_back_take_no_key_from_the_room(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.paper_waits();
    opened.takes_the_pen();
    opened.view.update(opened.visual, |view, cx| {
        view.give_back("Refused".into(), cx)
    });
    opened.visual.run_until_parked();
    opened.draws_a_rectangle();
    assert_eq!(opened.typed(), "Refused");
    opened.plays("secondary-enter");
    assert!(opened.waiting()[0].drawn.is_some());
}

#[gpui_kit::test]
fn a_question_that_comes_up_waits_and_hears_none_of_the_drawings_keys(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.paper_waits();
    opened.takes_the_pen();
    opened.draws_a_rectangle();
    let mut answer = opened.ask("cargo test");
    assert!(opened.draws(), "what is drawn is not thrown away");
    settle();
    opened.plays("y a n");
    assert!(answer.try_recv().is_err(), "the card is not in sight");
    let shown = Instant::now();
    opened.plays("secondary-enter");
    assert!(!opened.draws());
    opened.plays("y");
    // A machine busy with every other test may take longer for the two keys than the card for its time.
    if shown.elapsed() < SETTLE {
        assert!(answer.try_recv().is_err(), "it only just came in sight");
    }
    settle();
    opened.plays("y");
    assert!(answer.try_recv().is_ok());
    assert!(opened.waiting()[0].drawn.is_some());
}

#[gpui_kit::test]
fn what_cannot_be_painted_waits_on_the_picture_to_be_tried_again(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.paper_waits();
    let before = opened.waiting();
    opened.takes_the_pen();
    opened.draws_a_rectangle();
    let (file, away) = (
        &before[0].image.path,
        before[0].image.path.with_extension("away"),
    );
    std::fs::rename(file, &away).expect("the disk loses it");
    opened.plays("secondary-enter");
    let [picture] = opened.waiting().try_into().expect("it is there again");
    assert_eq!(
        (&picture.name, &picture.image),
        (&before[0].name, &before[0].image)
    );
    assert!(picture.lacks_marks());
    let said = opened.live(|live| format!("{:?}", live.talk.said.last()));
    assert!(said.contains("What you drew is kept"), "{said}");

    std::fs::rename(&away, file).expect("the disk is back");
    opened
        .view
        .update(opened.visual, |view, cx| view.draw_on_waiting(7, cx));
    opened.visual.run_until_parked();
    opened.plays("secondary-enter");
    let [picture] = opened.waiting().try_into().expect("the same");
    assert!(!picture.lacks_marks() && inked(&picture.image) > 0);
}

#[gpui_kit::test]
fn only_a_picture_that_can_go_with_the_next_message_is_drawn_on(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let paper = opened.paper(1);
    opened.view.update(opened.visual, |view, cx| {
        view.draw_on(&crate::pictures::tests::image(1), None, cx);
        assert!(!view.marking.is_open(), "Glut does not keep that one");
        view.draw_on(&paper, None, cx);
        assert!(view.marking.is_open());
    });
    opened.visual.run_until_parked();
    // The session leaves the window: what is drawn would go with another's message.
    opened.live(|live| live.kept.id = "another".into());
    opened.view.update(opened.visual, |_, cx| cx.notify());
    opened.visual.run_until_parked();
    assert!(!opened.draws());
}
