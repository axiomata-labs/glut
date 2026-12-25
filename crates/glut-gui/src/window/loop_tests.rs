//! Loops in a real window of GPUI's: their rounds, their end, and what they hold.

use std::time::Instant;

use glut::FinishReason;
use glut::permissions::{Granted, Mode};
use glut_app::budget::Budget;
use glut_app::session::Report;
use gpui_kit::TestAppContext;

use super::PageKind;
use super::behind::On;
use super::card_tests::Opened;
use super::loops::Round;
use super::team_tests::live_in;
use crate::live::Live;
use crate::live::tests::live;
use crate::panel::State;
use crate::texts::t;

impl Opened<'_> {
    /// A loop begun in the window with `words`, its session made; that one's id.
    fn loops(&mut self, words: &str) -> String {
        self.loops_in(words, live())
    }

    /// As [`Self::loops`], the session `made` for it.
    fn loops_in(&mut self, words: &str, made: Live) -> String {
        let from = self.shown();
        let id = made.kept.id.clone();
        let said = (words.to_owned(), from);
        self.view.update(self.visual, |view, cx| {
            view.round_made(Round::first(words), Ok(made), None, said, cx);
        });
        self.visual.run_until_parked();
        id
    }

    /// The next round of the loop in `id` is due now.
    fn due(&mut self, id: &str) {
        self.view.update(self.visual, |view, cx| {
            let looping = view.live_of(id).and_then(|live| live.looping.as_mut());
            looping.expect("it runs a loop").next = Some(Instant::now());
            view.step_loops(cx);
        });
        self.visual.run_until_parked();
    }

    /// The session of the round being made is there, or not; its id.
    fn next_is_made(&mut self, made: Result<Live, String>) -> String {
        let id = made.as_ref().ok().map(|live| live.kept.id.clone());
        self.view.update(self.visual, |view, cx| {
            let number = view.begins.last().expect("a round is made").number;
            view.made_behind(number, made, None, cx);
        });
        self.visual.run_until_parked();
        id.unwrap_or_default()
    }

    /// How many rounds the loop in `id` has done; `None` once it is over.
    fn rounds(&mut self, id: &str) -> Option<u32> {
        self.view.update(self.visual, |view, _| {
            let live = view.live_of(id)?;
            Some(live.looping.as_ref()?.rounds)
        })
    }
}

#[gpui_kit::test]
fn a_loop_works_behind_the_window_round_after_round(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let id = opened.loops("10m run the tests");
    assert!(opened.told().contains("10m"), "{}", opened.told());
    assert_eq!(opened.behind(), [("run the tests".into(), State::Working)]);
    opened.ends_of(&id, FinishReason::Answered);
    assert_eq!(opened.rounds(&id), Some(1));
    assert_eq!(opened.behind(), [("run the tests".into(), State::Looping)]);
    opened.due(&id);
    assert_eq!(opened.behind(), [("run the tests".into(), State::Working)]);
    opened.ends_of(&id, FinishReason::Answered);
    assert_eq!(opened.rounds(&id), Some(2));
    // Rested as long as it likes, it stays; and quitting asks.
    for _ in 0..200 {
        opened
            .view
            .update(opened.visual, |view, cx| view.look_behind(cx));
    }
    assert!(opened.runs(&id));
    let quits = opened
        .view
        .update(opened.visual, |view, cx| view.may_quit(cx));
    assert!(!quits);
}

#[gpui_kit::test]
fn a_loop_ends_with_a_round_that_fails_or_that_the_owner_stops(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    for reason in [FinishReason::Cancelled, FinishReason::MaxTurns] {
        let id = opened.loops("10m run the tests");
        opened.ends_of(&id, reason);
        assert_eq!(opened.rounds(&id), None, "{reason:?}");
        assert!(opened.runs(&id), "to be read");
        opened
            .view
            .update(opened.visual, |view, cx| view.end_behind(&id, cx));
    }
    // A hook's word against the round: its task does not wait there as if the owner had written it.
    let id = opened.loops("10m run the tests");
    let refused = Report::Refused {
        reason: "not now".into(),
        prompt: "run the tests".into(),
        conversation: Vec::new(),
    };
    opened.hears(&id, refused);
    assert_eq!(opened.rounds(&id), None);
    let waits = opened.view.update(opened.visual, |view, _| {
        view.live_of(&id).expect("it stays").waiting.len()
    });
    assert_eq!(waits, 0);
}

#[gpui_kit::test]
fn a_loop_ends_after_its_most_rounds(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let id = opened.loops("10m run the tests");
    opened.view.update(opened.visual, |view, _| {
        let live = view.live_of(&id).expect("it runs");
        live.looping.as_mut().expect("a loop").limits.rounds = 1;
    });
    opened.ends_of(&id, FinishReason::Answered);
    assert_eq!(opened.rounds(&id), None);
    assert_eq!(
        opened.behind(),
        [("run the tests".into(), State::Done { well: true })]
    );
}

#[gpui_kit::test]
fn a_fresh_round_goes_on_in_a_session_of_its_own(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let first = opened.loops("10m fresh run the tests");
    opened.ends_of(&first, FinishReason::Answered);
    opened.due(&first);
    assert_eq!(
        opened.rounds(&first),
        Some(1),
        "there until the next is made"
    );
    let id = opened.next_is_made(Ok(live()));
    assert_eq!(opened.rounds(&first), None, "it went on elsewhere");
    assert_eq!(opened.rounds(&id), Some(1), "its count goes on");
    opened.ends_of(&id, FinishReason::Answered);
    assert_eq!(opened.rounds(&id), Some(2));
}

#[gpui_kit::test]
fn a_loop_is_stopped_while_its_next_round_is_made(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let first = opened.loops("10m fresh run the tests");
    opened.ends_of(&first, FinishReason::Answered);
    opened.due(&first);
    let number = opened
        .view
        .read_with(opened.visual, |view, _| view.begins[0].number);
    opened.sends("/loop stop");
    assert_eq!(opened.told(), t().loop_stopped);
    assert_eq!(opened.rounds(&first), None);
    // Its session comes too late: nothing begins there.
    let late = live();
    let id = late.kept.id.clone();
    opened.view.update(opened.visual, |view, cx| {
        assert!(view.begins.is_empty());
        view.made_behind(number, Ok(late), None, cx);
    });
    opened.visual.run_until_parked();
    assert!(!opened.runs(&id));
}

#[gpui_kit::test]
fn a_round_that_cannot_be_made_ends_the_loop_where_it_ran(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let first = opened.loops("10m fresh run the tests");
    opened.ends_of(&first, FinishReason::Answered);
    opened.due(&first);
    opened.visual.deactivate_window();
    opened.next_is_made(Err("the provider is gone".into()));
    assert_eq!(opened.rounds(&first), None);
    let said = opened.view.update(opened.visual, |view, _| {
        let live = view.live_of(&first).expect("it stays, to be read");
        format!("{:?}", live.talk.said.last())
    });
    assert!(said.contains("the provider is gone"), "{said}");
    let marked = opened
        .view
        .read_with(opened.visual, |view, _| view.ended.contains_key(&first));
    assert!(marked, "its row says it");
}

#[gpui_kit::test]
fn a_fresh_round_has_what_the_owner_set_in_the_last(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let first = opened.loops_in("10m fresh run the tests", live_in(Mode::Default));
    let granted = Granted {
        label: "touch *".into(),
        rules: vec!["Bash(touch:*)".into()],
    };
    opened.view.update(opened.visual, |view, _| {
        let live = view.live_of(&first).expect("it runs");
        live.seat.role = Some("tester".into());
        let gate = live.parts.tools.gate();
        gate.expect("a gate")
            .hand_on(std::slice::from_ref(&granted));
        live.kept.budget = Some(Budget::Tokens(500_000));
        live.kept.used_tokens = Some(120_000);
        let on = On::of(live);
        assert_eq!(on.granted, [granted], "it goes on to the next");
        assert_eq!(on.budget, Some(Budget::Tokens(380_000)), "in what is left");
    });
    opened.ends_of(&first, FinishReason::Answered);
    opened.due(&first);
    let role = opened.view.read_with(opened.visual, |view, _| {
        let round = view.begins[0].round.as_ref().expect("a round");
        round.asked.role.clone()
    });
    assert_eq!(role.as_deref(), Some("tester"));
}

#[gpui_kit::test]
fn a_loop_that_only_begins_is_stopped_by_its_name_beside_one_that_runs(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let runs = opened.loops("10m run the tests");
    opened.ends_of(&runs, FinishReason::Answered);
    opened.sends("/loop 10m read the log");
    let begins = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, _| view.begins.len())
    };
    assert_eq!(begins(&mut opened), 1);
    opened.sends("/loop stop");
    assert_eq!(opened.typed(), "/loop stop", "which of the two");
    assert_eq!((begins(&mut opened), opened.rounds(&runs)), (1, Some(1)));
    opened.writes("");
    opened.sends("/loop stop read the log");
    assert_eq!((begins(&mut opened), opened.rounds(&runs)), (0, Some(1)));
}

#[gpui_kit::test]
fn a_loops_row_beside_the_plans_leads_to_its_session(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let id = opened.loops("10m run the tests");
    let row: &str = format!("shelf-row:loop:{id}").leak();
    // From another session, and from the page over its own.
    for _ in 0..2 {
        opened
            .view
            .update(opened.visual, |view, cx| view.turn_to(PageKind::Plans, cx));
        opened.visual.run_until_parked();
        opened.clicks(row);
        let page = opened.view.read_with(opened.visual, |view, _| view.page);
        assert_eq!(page, PageKind::Conversation);
        assert_eq!(opened.shown(), id);
    }
}

#[gpui_kit::test]
fn a_loop_is_ended_from_the_window(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("/loop stop");
    assert_eq!(opened.typed(), "/loop stop", "none runs");
    opened.writes("");
    let id = opened.loops("10m run the tests");
    opened.ends_of(&id, FinishReason::Answered);
    opened.sends("/loop stop");
    assert_eq!(opened.told(), t().loop_stopped);
    assert_eq!(opened.rounds(&id), None);
    let id = opened.loops("10m look at the log");
    opened.ends_of(&id, FinishReason::Answered);
    // Its session's own menu does it too, between two rounds.
    opened
        .view
        .update(opened.visual, |view, cx| view.stop_of(&id, cx));
    assert_eq!(opened.rounds(&id), None);
}
