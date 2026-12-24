//! The side question in the window: asked beside what works, answered in a card over the field, and put away again.

use glut::Usage;
use glut_app::btw::{Answered, Came, State};
use glut_app::session::Report;
use gpui_kit::{Context, TestAppContext};

use super::GlutWindow;
use super::card_tests::Opened;

fn done(text: &str, wanted_tools: bool) -> Came {
    Came::Done(Ok(Answered {
        usage: Usage::default(),
        text: Some(text.to_owned()),
        wanted_tools,
    }))
}

impl Opened<'_> {
    /// The open card: whom it asks, what, the answer, and how it stands.
    fn aside(&mut self) -> Option<(Option<String>, String, String, State)> {
        self.live(|live| {
            let aside = live.open_aside()?;
            Some((
                aside.about.clone().map(|about| about.name),
                aside.question.clone(),
                aside.answer.clone(),
                aside.state.clone(),
            ))
        })
    }

    /// The model says `came` to the side question.
    fn answers_aside(&mut self, came: Came) {
        let (session, id) = self.live(|live| {
            let id = live.open_aside().expect("a side question").id;
            (live.kept.id.clone(), id)
        });
        self.hears(&session, Report::Side(id, came));
    }

    fn presses(&mut self, key: fn(&mut GlutWindow, &mut Context<GlutWindow>)) {
        self.view.update(self.visual, key);
        self.visual.run_until_parked();
    }

    fn written_here(&mut self) -> String {
        self.view.update(self.visual, |view, cx| {
            view.input.read(cx).value().to_string()
        })
    }
}

#[gpui_kit::test]
fn a_side_question_goes_beside_the_turn_and_its_answer_stands_over_the_field(
    cx: &mut TestAppContext,
) {
    let mut opened = Opened::talking(cx);
    opened.sends("Fix the parser");
    opened.sends("/btw how far?");
    let said = opened.live(|live| {
        assert!(live.busy() && live.waiting.is_empty(), "the turn goes on");
        live.talk.said.len()
    });
    let (about, question, answer, state) = opened.aside().unwrap();
    assert_eq!(
        (about, question.as_str(), answer.as_str()),
        (None, "how far?", "")
    );
    assert_eq!(state, State::Asking);
    opened.answers_aside(Came::Text("Half **way**.".into()));
    opened.answers_aside(done("Half **way**.", false));
    assert_eq!(opened.aside().unwrap().2, "Half **way**.");
    assert!(opened.visual.debug_bounds("aside").is_some());
    assert_eq!(opened.live(|live| live.talk.said.len()), said);
    // Escape puts it away first, and stops the turn only then.
    opened.strikes("escape");
    assert_eq!(opened.aside(), None);
    assert!(opened.live(|live| live.busy()));
    // Alone it brings the last answer back.
    opened.sends("/btw ");
    assert_eq!(opened.aside().unwrap().2, "Half **way**.");
}

#[gpui_kit::test]
fn the_first_word_may_name_another_session(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let first = opened.shown();
    opened.sends("Review the parser");
    let other = opened.shows_another();
    assert_ne!(first, other);
    let number = opened.view.update(opened.visual, |view, cx| {
        view.sync_team(cx);
        view.live_of(&first).unwrap().seat.number
    });
    opened.sends(&format!("/btw {number} how far?"));
    let (about, question, ..) = opened.aside().unwrap();
    assert!(about.is_some());
    assert_eq!(question, "how far?");
    // It wanted to look something up: the question goes there as a message, once the owner sends it.
    opened.answers_aside(done("", true));
    opened.presses(GlutWindow::aside_as_message);
    assert_eq!(opened.aside(), None);
    assert_eq!(opened.written_here(), format!("/send {number} how far?"));
    opened.writes("");
    // Its number alone asks nothing, and nobody of that name is a question's first word.
    opened.sends(&format!("/btw {number}"));
    assert_eq!(opened.aside(), None);
    opened.sends("/btw update the plan?");
    assert_eq!(opened.aside().unwrap().1, "update the plan?");
}

#[gpui_kit::test]
fn a_question_that_failed_can_be_asked_again(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("/btw why?");
    opened.answers_aside(Came::Done(Err("429".into())));
    assert_eq!(opened.aside().unwrap().3, State::Failed);
    opened.presses(GlutWindow::aside_again);
    let (_, question, _, state) = opened.aside().unwrap();
    assert_eq!((question.as_str(), state), ("why?", State::Asking));
    // An answer without a word says so, with the way on.
    opened.answers_aside(done(" ", false));
    assert!(opened.visual.debug_bounds("aside").is_some());
    opened.presses(GlutWindow::aside_again);
    assert_eq!(opened.aside().unwrap().3, State::Asking);
    // Put away while it is asked, it is called off: there is nothing to bring back.
    opened.strikes("escape");
    opened.sends("/btw ");
    assert_eq!(opened.aside(), None);
}

#[gpui_kit::test]
fn a_question_to_a_session_that_ended_goes_to_no_other_one(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let first = opened.shown();
    opened.sends("Review the parser");
    opened.shows_another();
    let number = opened.view.update(opened.visual, |view, cx| {
        view.sync_team(cx);
        view.live_of(&first).unwrap().seat.number
    });
    opened.sends(&format!("/btw {number} how far?"));
    opened.answers_aside(Came::Done(Err("429".into())));
    opened.view.update(opened.visual, |view, cx| {
        // It still works: the owner is asked, and says yes.
        view.close_or_ask(&first, true, cx);
        view.close_answer(true, cx);
        assert!(view.live_of(&first).is_none());
    });
    opened.presses(GlutWindow::aside_again);
    assert_eq!(opened.aside().unwrap().3, State::Failed, "asked of no one");
    opened.presses(GlutWindow::aside_as_message);
    assert_eq!(opened.written_here(), "");
    assert!(opened.aside().is_some());
}
