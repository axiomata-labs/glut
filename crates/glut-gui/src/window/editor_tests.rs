//! The owner's editor beside the window: `/ide`, and what an answer there does to the card.

use glut::Mode;
use glut::permissions::{Answer, AskRequest};
use glut_app::ide::Outcome;
use glut_app::session::Report;
use gpui_kit::TestAppContext;
use tokio::sync::oneshot;

use super::card_tests::Opened;
use super::{Stage, team_tests};
use crate::live::After;

impl Opened<'_> {
    /// A question about an edit comes up, as it would stand in the editor too under the ids `diff`.
    fn asks_there(&mut self, diff: &[&str]) -> oneshot::Receiver<Answer> {
        let (reply, answer) = oneshot::channel();
        let request = AskRequest {
            tool: "edit_file".into(),
            target: "src/a.rs".into(),
            scopes: Vec::new(),
            from: None,
            plugin: None,
            keychain: false,
            unsandboxed: false,
            note: None,
        };
        self.view.update(self.visual, |view, cx| {
            let live = view.live().expect("a session");
            live.take(Report::Ask(request, reply));
            let number = live.asks.last().expect("it stands").number;
            live.editor.stands_for_tests(number, diff, Some("new"));
            cx.notify();
        });
        answer
    }

    fn answers_there(&mut self, diff: &str, outcome: Outcome) {
        self.view.update(self.visual, |view, cx| {
            let live = view.live().expect("a session");
            let after = live.take(Report::EditorDiff(diff.into(), outcome));
            assert_eq!(after, After::Nothing);
            cx.notify();
        });
    }

    fn stand_open(&mut self) -> usize {
        self.view.update(self.visual, |view, _| {
            view.live().expect("a session").asks.all().len()
        })
    }
}

fn opened(cx: &mut TestAppContext) -> Opened<'_> {
    let opened = Opened::talking(cx);
    opened.view.update(opened.visual, |view, cx| {
        view.stage = Stage::Talking(Box::new(team_tests::live_in(Mode::Default)));
        cx.notify();
    });
    opened
}

#[gpui_kit::test]
fn an_answer_in_the_editor_answers_its_own_question_and_no_other(cx: &mut TestAppContext) {
    let mut opened = opened(cx);
    let mut first = opened.asks_there(&["a"]);
    let mut second = opened.asks_there(&["b"]);
    opened.answers_there("b", Outcome::Accepted(None));
    assert_eq!(second.try_recv().ok(), Some(Answer::Allow));
    assert!(first.try_recv().is_err(), "the one on the card still waits");
    opened.answers_there("b", Outcome::Accepted(None));
    assert!(first.try_recv().is_err(), "an answer counts once");
    opened.answers_there("a", Outcome::Closed);
    assert_eq!(opened.stand_open(), 1, "closed there, it stands here");
}

#[gpui_kit::test]
fn a_question_answered_on_the_card_takes_no_answer_from_the_editor(cx: &mut TestAppContext) {
    let mut opened = opened(cx);
    let mut first = opened.asks_there(&["a"]);
    let mut second = opened.asks_there(&["b"]);
    opened.view.update(opened.visual, |view, _| {
        assert!(view.live().expect("a session").answer(Answer::Deny));
    });
    assert_eq!(first.try_recv().ok(), Some(Answer::Deny));
    opened.answers_there("a", Outcome::Accepted(None));
    assert!(second.try_recv().is_err() && opened.stand_open() == 1);
}

#[gpui_kit::test]
fn the_owners_own_lines_are_no_yes_where_none_are_taken(cx: &mut TestAppContext) {
    let mut opened = opened(cx);
    let mut answer = opened.asks_there(&["a"]);
    let own = Outcome::Accepted(Some("the owner's".into()));
    // The gate holds no such call here: it would write the model's text.
    opened.answers_there("a", own);
    assert!(answer.try_recv().is_err() && opened.stand_open() == 1);
}

#[gpui_kit::test]
fn ide_says_that_no_editor_is_there_and_what_it_takes(cx: &mut TestAppContext) {
    let mut opened = opened(cx);
    opened.sends("/ide");
    let none = glut_app::tr!(ide_none).to_string();
    assert!(opened.told().contains(&none));
    opened.sends("/ide off");
    let off = glut_app::tr!(ide_off).to_string();
    assert!(opened.told().contains(&off));
    opened.sends("/ide sideways");
    assert_eq!(opened.typed(), "/ide sideways", "not taken: it stays");
}
