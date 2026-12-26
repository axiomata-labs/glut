//! `/copy`, `/budget` and going on after a turn Glut ended, in a real window of GPUI's.

use glut::{Event, FinishReason, Usage};
use glut_app::budget::Budget;
use glut_app::session::{GO_ON, Report};
use gpui_kit::{Modifiers, TestAppContext};

use super::card_tests::{Opened, settle};
use crate::live::Stopped;
use crate::talk::Said;

impl Opened<'_> {
    fn hears_event(&mut self, event: Event) {
        self.view.update(self.visual, |view, cx| {
            view.report(Report::Event(event), cx);
        });
        self.visual.run_until_parked();
    }

    fn clipboard(&mut self) -> Option<String> {
        self.visual
            .read_from_clipboard()
            .and_then(|item| item.text())
    }

    fn stopped(&mut self) -> Option<Stopped> {
        self.live(|live| live.stopped())
    }

    /// The owner's last message in the conversation.
    fn said_last(&mut self) -> Option<String> {
        self.live(|live| live.talk.mine_sent().pop())
    }
}

/// The model writes `text`.
fn writes(text: &str) -> Event {
    Event::TextDelta {
        text: text.into(),
        turn: 1,
    }
}

/// `tokens` written: what counts towards a budget.
fn used(tokens: u64) -> Usage {
    Usage {
        output_tokens: tokens,
        ..Usage::default()
    }
}

#[gpui_kit::test]
fn copy_takes_the_last_answer_as_the_model_wrote_it_or_its_last_code_block(
    cx: &mut TestAppContext,
) {
    let mut opened = Opened::talking(cx);
    opened.sends("/copy");
    assert!(
        opened.told().contains("nothing to copy"),
        "{}",
        opened.told()
    );
    assert_eq!(opened.typed(), "", "nothing was wrong with the command");
    opened.sends("how do I say it?");
    let answer = "Like **this**:\n\n```rust\nprintln!(\"hi\");\n```\n";
    opened.hears_event(writes(answer));
    // While the turn runs too.
    settle();
    opened.sends("/copy");
    assert_eq!(opened.clipboard().as_deref(), Some(answer));
    settle();
    opened.sends("/copy code");
    assert_eq!(opened.clipboard().as_deref(), Some("println!(\"hi\");"));
    settle();
    opened.sends("/copy all");
    assert_eq!(opened.typed(), "/copy all");
    assert_eq!(opened.clipboard().as_deref(), Some("println!(\"hi\");"));
}

#[gpui_kit::test]
fn a_budget_is_set_shown_and_taken_away(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("/budget 500k");
    assert_eq!(
        opened.live(|live| live.kept.budget),
        Some(Budget::Tokens(500_000))
    );
    opened.live(|live| live.kept.spend(&used(120_000), None));
    assert_eq!(
        opened.live(|live| live.limit_shown()).as_deref(),
        Some("120k / 500k")
    );
    settle();
    opened.sends("/budget");
    let said = opened.told();
    assert!(said.contains("120k") && said.contains("500k"), "{said}");
    settle();
    opened.sends("/budget much");
    assert_eq!(opened.typed(), "/budget much");
    assert_eq!(
        opened.live(|live| live.kept.budget),
        Some(Budget::Tokens(500_000)),
        "a word it does not take leaves the limit"
    );
    settle();
    opened.sends("/budget off");
    assert_eq!(opened.live(|live| live.kept.budget), None);
}

#[gpui_kit::test]
fn a_message_at_a_spent_budget_stays_in_the_field(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.live(|live| {
        live.kept.budget = Some(Budget::Tokens(100_000));
        live.kept.spend(&used(100_000), None);
    });
    opened.sends("one thing more");
    assert_eq!(opened.typed(), "one thing more");
    assert!(!opened.live(|live| live.busy()));
    assert!(opened.told().contains("/budget"), "{}", opened.told());
    // Nor does a guide written anew cost anything.
    opened.sends("/init");
    assert!(!opened.live(|live| live.busy()));
    // With more to spend it goes.
    opened.sends("/budget 1m");
    settle();
    opened.sends("one thing more");
    assert!(opened.live(|live| live.busy()));
}

#[gpui_kit::test]
fn what_waits_at_a_spent_budget_waits_on_and_never_comes_into_the_field(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("/budget 100k");
    settle();
    opened.sends("fix the test");
    // Another agent writes meanwhile: its words are none of the owner's.
    let letter = glut_app::tell::wrapped(2, "look at the parser");
    opened.live(|live| {
        live.wait(letter.clone(), Vec::new());
        live.kept.spend(&used(100_000), None);
    });
    opened.ends(FinishReason::Answered);
    assert!(!opened.live(|live| live.busy()));
    assert_eq!(opened.typed(), "");
    let waits = |live: &mut crate::live::Live| live.waiting[0].words.clone();
    assert_eq!(opened.live(waits), letter);
    // Enter lets it go no sooner than there is more to spend.
    settle();
    opened.enter();
    assert_eq!((opened.typed().as_str(), opened.live(waits)), ("", letter));
    opened.sends("/budget 1m");
    settle();
    opened.writes("");
    opened.enter();
    assert!(opened.live(|live| live.busy() && live.waiting.is_empty()));
}

#[gpui_kit::test]
fn a_limit_set_while_a_turn_runs_is_written_down_with_it(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("fix the test");
    let before = opened.live(|live| live.saves);
    settle();
    opened.sends("/budget 2m");
    let (budget, saves) = opened.live(|live| (live.kept.budget, live.saves));
    assert_eq!(budget, Some(Budget::Tokens(2_000_000)));
    assert_eq!(saves, before, "the turn is not in the session yet");
    opened.ends(FinishReason::Answered);
    assert!(opened.live(|live| live.saves) > before);
}

#[gpui_kit::test]
fn a_turn_ended_at_the_step_limit_goes_on_by_enter_or_its_button(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("fix the test");
    assert_eq!(opened.stopped(), None, "it works");
    opened.ends(FinishReason::MaxTurns);
    assert_eq!(opened.stopped(), Some(Stopped::GoesOn));
    assert!(opened.visual.debug_bounds("stopped").is_some());
    settle();
    opened.writes("");
    opened.enter();
    assert!(opened.live(|live| live.busy()));
    assert_eq!(opened.said_last().as_deref(), Some(GO_ON));
    assert!(opened.visual.debug_bounds("stopped").is_none());
    // Again, and by the button.
    opened.ends(FinishReason::MaxTurns);
    let button = opened.visual.debug_bounds("stopped").expect("the notice");
    let at = gpui_kit::point(button.right() - gpui_kit::px(30.), button.center().y);
    opened.visual.simulate_click(at, Modifiers::default());
    opened.visual.run_until_parked();
    assert!(opened.live(|live| live.busy()));
    // An answer, a stop and a failure are no such end.
    for reason in [
        FinishReason::Answered,
        FinishReason::Cancelled,
        FinishReason::Refused,
        FinishReason::Failed,
    ] {
        opened.live(|live| live.begin("again", Vec::new()));
        opened.ends(reason);
        assert_eq!(opened.stopped(), None, "{reason:?}");
    }
}

#[gpui_kit::test]
fn a_model_that_repeats_itself_is_stopped_and_may_go_on(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("fix the test");
    opened.hears_event(Event::Error {
        message: format!("{} 5 steps in a row", glut::planning::REPEATED_END),
    });
    opened.ends(FinishReason::Refused);
    assert_eq!(opened.stopped(), Some(Stopped::GoesOn));
    // The next turn begins anew.
    opened.live(|live| live.begin("again", Vec::new()));
    opened.ends(FinishReason::Refused);
    assert_eq!(opened.stopped(), None);
}

#[gpui_kit::test]
fn a_turn_ended_at_the_budget_goes_on_once_there_is_more(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("/budget 100k");
    settle();
    opened.sends("fix the test");
    opened.live(|live| live.kept.spend(&used(100_000), None));
    opened.ends(FinishReason::Budget);
    assert_eq!(opened.stopped(), Some(Stopped::Spent));
    // Enter alone says what is missing, the button begins the command.
    settle();
    opened.writes("");
    opened.enter();
    assert!(!opened.live(|live| live.busy()));
    assert_eq!(opened.stopped(), Some(Stopped::Spent));
    let button = opened.visual.debug_bounds("stopped").expect("the notice");
    let at = gpui_kit::point(button.right() - gpui_kit::px(30.), button.center().y);
    opened.visual.simulate_click(at, Modifiers::default());
    opened.visual.run_until_parked();
    assert_eq!(opened.typed(), "/budget ");
    settle();
    opened.sends("/budget 1m");
    assert_eq!(opened.stopped(), Some(Stopped::GoesOn));
    settle();
    opened.writes("");
    opened.enter();
    assert!(opened.live(|live| live.busy()));
    // Raised while it runs, the turn still ends at the limit it began with, and goes on.
    opened.sends("/budget 2m");
    assert!(opened.told().contains("next message"), "{}", opened.told());
    opened.live(|live| live.kept.spend(&used(900_000), None));
    opened.ends(FinishReason::Budget);
    assert!(opened.live(|live| {
        live.talk.said.iter().any(
            |said| matches!(said, Said::Note { text, .. } if text.contains("old budget of 1M")),
        )
    }));
    assert_eq!(opened.stopped(), Some(Stopped::GoesOn));
}
