//! Several sessions in a real window of GPUI's: one left at work goes on, asks, ends and is come back to, and none of
//! it reaches the page of the one in the window.

use glut::permissions::{Answer, Mode};
use glut::{Event, FinishReason, Message, RunOutcome, Usage};
use glut_app::session::Report;
use glut_app::team::BACKGROUND_ASKED;
use glut_app::team::told;
use gpui_kit::{
    Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, SystemNotificationResponse,
    TestAppContext, px, size,
};
use tokio::sync::oneshot::Receiver;

use super::Stage;
use super::behind::{MOST_LOOKS, set_up_as};
use super::card_tests::{Opened, scratch, settle};
use super::commands::{How, Question};
use super::team_tests::live_in;
use crate::changes::Changes;
use crate::live::Hold;
use crate::live::tests::{asked, live};
use crate::panel::{Asked, State};
use crate::texts::t;

const NEW: &str = if cfg!(target_os = "macos") {
    "cmd-n"
} else {
    "ctrl-n"
};

impl Opened<'_> {
    /// Another session in the window, as if it had been made; its id.
    pub(super) fn shows_another(&mut self) -> String {
        let another = live();
        let id = another.kept.id.clone();
        self.view.update(self.visual, |view, cx| {
            view.leave(Stage::Talking(Box::new(another)), cx);
            cx.notify();
        });
        self.visual.run_until_parked();
        id
    }

    /// Whether the session `id` runs, in the window or behind it.
    pub(super) fn runs(&mut self, id: &str) -> bool {
        self.view.read_with(self.visual, |view, _| {
            view.each_live().any(|live| live.kept.id == id)
        })
    }

    /// The id of the session in the window.
    pub(super) fn shown(&mut self) -> String {
        self.live(|live| live.kept.id.clone())
    }

    /// How the sessions behind the window stand, by their names.
    pub(super) fn behind(&mut self) -> Vec<(String, State)> {
        self.view.read_with(self.visual, |view, _| {
            let runs = view.runs();
            let behind = runs.behind.iter();
            behind
                .map(|one| (one.title.clone(), runs.state_of(&one.id)))
                .collect()
        })
    }

    /// `report` comes from the session `id`.
    pub(super) fn hears(&mut self, id: &str, report: Report) {
        self.view
            .update(self.visual, |view, cx| view.report_of(id, report, cx));
        self.visual.run_until_parked();
    }

    pub(super) fn ends_of(&mut self, id: &str, reason: FinishReason) {
        let outcome = RunOutcome {
            reason,
            answer: None,
            turns: 1,
            usage: Usage::default(),
            refusals: 0,
            warm: None,
            prepared: None,
        };
        self.hears(id, Report::Done(outcome, vec![Message::user("before")]));
    }

    pub(super) fn asks_of(&mut self, id: &str, target: &str) -> Receiver<Answer> {
        let (request, answer, reply) = asked("bash", target);
        self.hears(id, Report::Ask(request, reply));
        answer
    }

    /// Whether the window asks if the session `id` is to end.
    fn closes(&mut self, id: &str) -> bool {
        self.view.read_with(
            self.visual,
            |view, _| matches!(&view.asking, Some(Question::Close(asked)) if asked == id),
        )
    }

    pub(super) fn brings(&mut self, id: &str) {
        self.view
            .update(self.visual, |view, cx| assert!(view.bring(id, cx)));
        self.visual.run_until_parked();
    }
}

#[gpui_kit::test]
fn an_agent_left_at_work_goes_on_and_says_so_when_it_is_done(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("fix the test");
    let first = opened.shown();
    let project = scratch("behind-project");
    opened.view.update(opened.visual, |view, _| {
        view.project = Some(project.clone())
    });
    opened.writes("half a thought");
    opened.visual.simulate_keystrokes(NEW);
    opened.visual.run_until_parked();
    assert_eq!(opened.behind(), [("fix the test".into(), State::Working)]);
    let words = Event::TextDelta {
        turn: 1,
        text: "Done.".into(),
    };
    opened.hears(&first, Report::Event(words));
    opened.ends_of(&first, FinishReason::Answered);
    let done = State::Done { well: true };
    assert_eq!(opened.behind(), [("fix the test".into(), done)]);
    opened.brings(&first);
    assert_eq!(opened.shown(), first);
    assert_eq!(
        opened.typed(),
        "half a thought",
        "the field is the window's"
    );
    assert!(opened.behind().is_empty());
    let rests = opened
        .view
        .read_with(opened.visual, |view, _| view.runs().state_of(&first));
    assert_eq!(rests, State::Resting, "looked at");
    std::fs::remove_dir_all(&project).ok();
}

#[gpui_kit::test]
fn a_question_behind_the_window_is_a_mark_and_answered_only_once_it_is_seen(
    cx: &mut TestAppContext,
) {
    let mut opened = Opened::talking(cx);
    opened.sends("fix the test");
    let first = opened.shown();
    opened.shows_another();
    let mut answer = opened.asks_of(&first, "cargo test");
    assert_eq!(opened.behind(), [("fix the test".into(), State::Waiting)]);
    assert!(opened.visual.debug_bounds("ask-card").is_none());
    settle();
    opened.visual.simulate_keystrokes("y");
    assert_eq!(opened.typed(), "y", "the field has the keys");
    assert!(answer.try_recv().is_err());
    opened.brings(&first);
    opened.visual.simulate_keystrokes("y");
    assert!(answer.try_recv().is_err(), "seen only now");
    settle();
    opened.visual.simulate_keystrokes("y");
    assert_eq!(answer.try_recv().ok(), Some(Answer::Allow));
}

#[gpui_kit::test]
fn a_question_left_open_is_asked_anew(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("fix the test");
    let first = opened.shown();
    let mut answer = opened.ask("cargo test");
    settle();
    opened.shows_another();
    opened.brings(&first);
    opened.visual.simulate_keystrokes("y");
    assert!(answer.try_recv().is_err(), "it stands anew");
    settle();
    opened.visual.simulate_keystrokes("y");
    assert_eq!(answer.try_recv().ok(), Some(Answer::Allow));
}

#[gpui_kit::test]
fn what_waits_goes_on_behind_the_window_but_what_needs_it(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("one");
    let first = opened.shown();
    opened.view.update(opened.visual, |view, cx| {
        for words in ["two", "/diff"] {
            assert!(view.deliver(words.into(), Vec::new(), How::After, cx));
        }
    });
    let waiting = |opened: &mut Opened| {
        opened.view.update(opened.visual, |view, _| {
            let live = view.live_of(&first).expect("it runs");
            let waiting = live.waiting.iter().map(|one| one.words.clone());
            (live.busy(), waiting.collect::<Vec<_>>())
        })
    };
    let before = waiting(&mut opened);
    assert_eq!(before, (true, vec!["two".to_owned(), "/diff".to_owned()]));
    opened.shows_another();
    opened.ends_of(&first, FinishReason::Answered);
    assert_eq!(waiting(&mut opened), (true, vec!["/diff".to_owned()]));
    opened.ends_of(&first, FinishReason::Answered);
    assert_eq!(waiting(&mut opened), (false, vec!["/diff".to_owned()]));
    assert_eq!(opened.behind(), [("one".into(), State::Waiting)]);
    opened.brings(&first);
    assert_eq!(waiting(&mut opened), (false, Vec::new()), "done, once seen");
}

#[gpui_kit::test]
fn a_month_near_the_owners_sum_is_told_once_in_the_session_in_the_window(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("one");
    let first = opened.shown();
    opened.shows_another();
    opened.sends("two");
    let shown = opened.shown();
    let home = opened.live(|live| live.parts.home.clone());
    glut_app::spending::command(&home, "warn 10").unwrap();
    glut_app::beside::testing::pays(&home, 9);
    let told = |opened: &mut Opened, id: &str| {
        opened.view.update(opened.visual, |view, _| {
            let live = view.live_of(id).expect("it is kept");
            format!("{:?}", live.talk).matches("cost $9").count()
        })
    };
    opened.ends_of(&first, FinishReason::Answered);
    assert_eq!(told(&mut opened, &shown), 0, "not amid an answer");
    opened.ends_of(&shown, FinishReason::Answered);
    let both = (told(&mut opened, &first), told(&mut opened, &shown));
    assert_eq!(both, (0, 1));
    let _ = std::fs::remove_dir_all(home);
}

#[gpui_kit::test]
fn a_message_refused_behind_the_window_waits_in_its_own_session(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("fix the test");
    let first = opened.shown();
    opened.shows_another();
    let refused = Report::Refused {
        reason: "a hook".into(),
        prompt: "fix the test".into(),
        conversation: Vec::new(),
    };
    opened.hears(&first, refused);
    assert_eq!(opened.typed(), "");
    let waits = opened.view.update(opened.visual, |view, _| {
        let live = view.live_of(&first).expect("it is kept");
        (live.hold, live.waiting[0].words.clone())
    });
    assert_eq!(waits, (Hold::Word, "fix the test".to_owned()));
}

#[gpui_kit::test]
fn one_nothing_was_written_in_ends_when_it_is_left_and_few_at_rest_are_kept(
    cx: &mut TestAppContext,
) {
    let mut opened = Opened::talking(cx);
    opened.shows_another();
    assert!(opened.behind().is_empty(), "nothing ran");
    let mut ids = Vec::new();
    for n in 0..6 {
        opened.sends(&format!("task {n}"));
        ids.push(opened.shown());
        opened.shows_another();
    }
    assert_eq!(opened.behind().len(), 6, "all at work");
    for id in &ids {
        opened.ends_of(id, FinishReason::Answered);
    }
    let kept: Vec<String> = opened.behind().into_iter().map(|(name, _)| name).collect();
    assert_eq!(kept, ["task 2", "task 3", "task 4", "task 5"]);
    let marked = opened
        .view
        .read_with(opened.visual, |view, _| view.runs().state_of(&ids[0]));
    assert_eq!(marked, State::Done { well: true }, "still to be looked at");
}

#[gpui_kit::test]
fn the_keys_and_the_pill_go_from_one_running_session_to_another(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.visual.simulate_resize(size(px(1100.), px(760.)));
    let mut ids = Vec::new();
    for n in 0..3 {
        if n > 0 {
            opened.shows_another();
        }
        opened.sends(&format!("task {n}"));
        ids.push(opened.shown());
    }
    opened.visual.simulate_keystrokes("ctrl-tab");
    assert_eq!(opened.shown(), ids[0], "round from the last");
    opened.visual.simulate_keystrokes("ctrl-tab");
    assert_eq!(opened.shown(), ids[1]);
    opened.visual.simulate_keystrokes("ctrl-shift-tab");
    assert_eq!(opened.shown(), ids[0]);
    // The pill goes to the one that waits.
    let _answer = opened.asks_of(&ids[2], "cargo test");
    let pill = opened.visual.debug_bounds("pill-behind").expect("drawn");
    opened
        .visual
        .simulate_click(pill.center(), Modifiers::default());
    opened.visual.run_until_parked();
    assert_eq!(opened.shown(), ids[2]);
}

#[gpui_kit::test]
fn a_projects_name_goes_to_the_session_of_it_that_wants_the_owner(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let home = scratch("behind-projects");
    let (first, second) = (home.join("first"), home.join("second"));
    for folder in [&first, &second] {
        std::fs::create_dir_all(folder).expect("a project");
    }
    let goes_in = |opened: &mut Opened, project: &std::path::Path| {
        let project = Some(project.to_path_buf());
        opened.live(|live| live.kept.project.clone_from(&project));
        opened
            .view
            .update(opened.visual, |view, _| view.project = project);
    };
    goes_in(&mut opened, &first);
    opened.sends("fix the test");
    let id = opened.shown();
    opened.shows_another();
    goes_in(&mut opened, &second);
    opened.view.update(opened.visual, |_, cx| cx.notify());
    opened.visual.run_until_parked();
    let stands = opened
        .view
        .read_with(opened.visual, |view, _| view.runs().state_in(&first));
    assert_eq!(stands, State::Working);
    opened.ask_window(Asked::Project(first.clone()));
    assert_eq!(opened.shown(), id);
    let project = opened
        .view
        .read_with(opened.visual, |view, _| view.project.clone());
    assert_eq!(project, Some(first));
    std::fs::remove_dir_all(&home).ok();
}

#[gpui_kit::test]
fn one_behind_the_window_is_asked_about_before_glut_quits_and_can_be_stopped(
    cx: &mut TestAppContext,
) {
    let mut opened = Opened::talking(cx);
    opened.sends("fix the test");
    let first = opened.shown();
    opened.shows_another();
    let may = opened
        .view
        .update(opened.visual, |view, cx| view.may_quit(cx));
    assert!(!may);
    opened
        .view
        .update(opened.visual, |view, cx| view.quit_answer(false, cx));
    // Nor is it deleted while it works.
    opened.ask_window(Asked::Delete(vec![first.clone()]));
    assert_eq!(opened.behind().len(), 1);
    let cancel = opened.view.update(opened.visual, |view, _| {
        let live = view.live_of(&first).expect("it runs");
        live.cancel.clone().expect("a turn")
    });
    opened.ask_window(Asked::Stop(first.clone()));
    assert!(cancel.is_cancelled());
    opened.ends_of(&first, FinishReason::Cancelled);
    let rests = [("fix the test".into(), State::Resting)];
    assert_eq!(opened.behind(), rests, "no news: the owner stopped it");
    opened.ask_window(Asked::Delete(vec![first]));
    assert!(opened.behind().is_empty());
}

#[gpui_kit::test]
fn show_goes_there_by_name_and_close_ends_what_works_here(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("fix the test");
    let first = opened.shown();
    opened.shows_another();
    opened.sends("/show nothing");
    assert!(opened.told().starts_with("list "), "{}", opened.told());
    opened.sends("/show the test");
    assert_eq!(opened.shown(), first);
    opened.shows_another();
    opened.sends("write the docs");
    let second = opened.shown();
    // The one that is named, not the one in the window.
    opened.sends("/close the test");
    assert!(opened.closes(&first), "asked first: it works");
    settle();
    opened.visual.simulate_keystrokes("escape");
    opened.visual.run_until_parked();
    assert_eq!(opened.behind().len(), 1, "it goes on");
    opened.sends("/close the test");
    settle();
    opened.enter();
    assert!(opened.behind().is_empty());
    assert_eq!(opened.shown(), second);
    assert!(opened.live(|live| live.busy()), "untouched");
    // One that no name fits: none ends.
    opened.sends("/close nothing");
    assert!(!opened.closes(&second) && opened.live(|live| live.busy()));
    let third = opened.shows_another();
    opened.sends("look at the logs");
    opened.ends_of(&third, FinishReason::Answered);
    opened.sends("/close");
    assert_eq!(opened.shown(), second, "at rest it ends unasked");
    assert!(opened.behind().is_empty());
}

#[gpui_kit::test]
fn what_waits_in_a_session_stays_there_when_the_window_leaves_it(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("look at the old folder");
    let first = opened.shown();
    opened.view.update(opened.visual, |view, cx| {
        view.deliver("then delete it".into(), Vec::new(), How::After, cx);
    });
    opened.ends_of(&first, FinishReason::Cancelled);
    opened.shows_another();
    assert_eq!(opened.typed(), "", "no word for another session");
    let waits = State::Waiting;
    assert_eq!(opened.behind(), [("look at the old folder".into(), waits)]);
    // There is nothing to stop in it, and it is not deleted with what waits.
    let stops = opened
        .view
        .read_with(opened.visual, |view, _| view.runs().stops(&first));
    assert!(!stops);
    opened.ask_window(Asked::Delete(vec![first.clone()]));
    assert_eq!(opened.behind().len(), 1);
    opened.brings(&first);
    let held = opened.live(|live| (live.busy(), live.hold, live.waiting.len()));
    assert_eq!(held, (false, Hold::Word, 1));
    let state = opened
        .view
        .read_with(opened.visual, |view, _| view.runs().state_of(&first));
    assert_eq!(state, waits, "in the window too");
}

#[gpui_kit::test]
fn the_keys_lead_there_and_back_where_one_is_at_rest(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("one");
    let first = opened.shown();
    let second = opened.shows_another();
    opened.sends("two");
    opened.ends_of(&first, FinishReason::Answered);
    for shown in [&first, &second, &first] {
        opened.visual.simulate_keystrokes("ctrl-tab");
        assert_eq!(&opened.shown(), shown);
    }
    opened.visual.simulate_keystrokes("ctrl-shift-tab");
    assert_eq!(opened.shown(), second);
}

#[gpui_kit::test]
fn a_command_that_leads_away_waits_until_the_owner_looked(cx: &mut TestAppContext) {
    for command in ["/clear", "/close"] {
        let mut opened = Opened::talking(cx);
        opened.sends("one");
        let first = opened.shown();
        opened.view.update(opened.visual, |view, cx| {
            view.deliver(command.into(), Vec::new(), How::After, cx);
        });
        opened.shows_another();
        opened.ends_of(&first, FinishReason::Answered);
        opened.brings(&first);
        assert_eq!(opened.shown(), first, "{command}");
        let held = opened.live(|live| (live.hold, live.waiting.len()));
        assert_eq!(held, (Hold::Word, 1), "{command}");
    }
}

#[gpui_kit::test]
fn an_own_command_in_a_new_session_shows_and_is_not_deleted(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("!!sleep 30");
    let first = opened.shown();
    opened.shows_another();
    let name = t().session_new.to_owned();
    assert_eq!(opened.behind(), [(name.clone(), State::Working)]);
    let lines = opened
        .view
        .read_with(opened.visual, |view, cx| view.rest(cx))
        .expect("the pill says so")
        .lines;
    assert!(lines[0].starts_with(&name), "{lines:?}");
    opened.ask_window(Asked::Delete(vec![first.clone()]));
    assert_eq!(opened.behind().len(), 1);
    opened.ask_window(Asked::Stop(first));
}

#[gpui_kit::test]
fn a_double_press_on_the_pill_leads_there_and_stays(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.visual.simulate_resize(size(px(1100.), px(760.)));
    opened.sends("one");
    let first = opened.shown();
    opened.shows_another();
    opened.sends("two");
    let pill = opened.visual.debug_bounds("pill-behind").expect("drawn");
    for click_count in [1, 2] {
        let (position, modifiers) = (pill.center(), Modifiers::default());
        opened.visual.simulate_event(MouseDownEvent {
            position,
            modifiers,
            button: MouseButton::Left,
            click_count,
            first_mouse: false,
        });
        opened.visual.simulate_event(MouseUpEvent {
            position,
            modifiers,
            button: MouseButton::Left,
            click_count,
        });
        opened.visual.run_until_parked();
        assert_eq!(opened.shown(), first, "press {click_count}");
    }
}

#[gpui_kit::test]
fn what_was_begun_about_a_change_is_there_again(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("one");
    let first = opened.shown();
    let holds = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, cx| view.changes.holds_words(cx))
    };
    opened.view.update(opened.visual, |view, _| {
        view.changes = Changes::of(first.clone());
        view.changes.set_aside_for_tests("a.rs", "do it otherwise");
    });
    opened.ends_of(&first, FinishReason::Answered);
    opened.shows_another();
    assert!(!holds(&mut opened));
    let may = opened
        .view
        .update(opened.visual, |view, cx| view.may_quit(cx));
    assert!(!may, "it would go with it");
    opened
        .view
        .update(opened.visual, |view, cx| view.quit_answer(false, cx));
    opened.brings(&first);
    assert!(holds(&mut opened));
}

#[gpui_kit::test]
fn a_part_of_a_name_ends_no_session_unasked(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("review the docs");
    let first = opened.shown();
    opened.ends_of(&first, FinishReason::Answered);
    opened.sends("/close docs");
    assert!(
        opened.closes(&first),
        "it is asked whether that one is meant"
    );
    settle();
    opened.visual.simulate_keystrokes("escape");
    opened.visual.run_until_parked();
    assert_eq!(opened.shown(), first);
    // One still being made may be the one that is meant.
    opened.view.update(opened.visual, |view, _| {
        view.begins_on("write the docs");
    });
    opened.sends("/close docs");
    assert!(!opened.closes(&first));
    assert_eq!(opened.shown(), first);
    opened.sends("/close Review the docs");
    assert!(!opened.runs(&first), "by its whole name at once");
}

#[gpui_kit::test]
fn what_was_begun_about_a_change_is_asked_about_before_it_goes(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("one");
    let first = opened.shown();
    opened.view.update(opened.visual, |view, _| {
        view.changes = Changes::of(first.clone());
        view.changes.set_aside_for_tests("a.rs", "do it otherwise");
    });
    opened.ends_of(&first, FinishReason::Answered);
    opened.shows_another();
    opened.ask_window(Asked::Delete(vec![first.clone()]));
    assert!(opened.view.read_with(opened.visual, |view, _| {
        view.behind.iter().any(|one| one.live.kept.id == first)
    }));
    opened.ask_window(Asked::Close(first.clone()));
    assert!(opened.closes(&first));
    let goes = opened
        .view
        .read_with(opened.visual, |view, cx| view.goes(&first, cx));
    let only = super::behind::Goes {
        notes: true,
        ..Default::default()
    };
    assert_eq!(goes, only);
}

#[gpui_kit::test]
fn a_session_that_rests_long_enough_is_let_go(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("one");
    let first = opened.shown();
    opened.ends_of(&first, FinishReason::Answered);
    opened.shows_another();
    opened.sends("two");
    let second = opened.shown();
    opened.shows_another();
    let looks = |opened: &mut Opened, times: u32| {
        for _ in 0..times {
            opened
                .view
                .update(opened.visual, |view, cx| view.look_behind(cx));
        }
        opened.visual.run_until_parked();
        opened.view.read_with(opened.visual, |view, _| {
            let ids = view.behind.iter().map(|one| one.live.kept.id.clone());
            ids.collect::<Vec<_>>()
        })
    };
    assert_eq!(looks(&mut opened, MOST_LOOKS - 1), [first, second.clone()]);
    assert_eq!(looks(&mut opened, 1), [second], "the one at work stays");
}

#[gpui_kit::test]
fn what_waits_for_the_owner_to_come_back_never_leads_away_then(cx: &mut TestAppContext) {
    let opened = Opened::talking(cx);
    drop(opened);
    for words in ["/q", "/exit", "/clear", "/peek docs", "/hide"] {
        assert!(super::behind::leaves(words), "{words}");
    }
    assert!(!super::behind::leaves("/diff"));
}

#[gpui_kit::test]
fn the_words_for_a_session_being_made_are_kept_until_it_is(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("one");
    let first = opened.shown();
    let begins = |opened: &mut Opened| {
        opened
            .view
            .update(opened.visual, |view, _| view.begins_on("write the docs"))
    };
    let fails = |opened: &mut Opened, number| {
        opened.view.update(opened.visual, |view, cx| {
            view.made_behind(number, Err("no key".into()), None, cx);
        });
        opened.visual.run_until_parked();
    };
    let number = begins(&mut opened);
    let said = opened
        .view
        .read_with(opened.visual, |view, cx| view.rest(cx).expect("said"));
    assert!(said.lines[0].contains("write the docs"), "{said:?}");
    // Here still, they are written again.
    fails(&mut opened, number);
    assert_eq!(opened.typed(), "/bg write the docs");
    // Gone on to another, they wait where they were written, and the field is left alone.
    opened.writes("");
    let number = begins(&mut opened);
    opened.shows_another();
    opened.writes("half a thought");
    fails(&mut opened, number);
    assert_eq!(opened.typed(), "half a thought");
    let waits = opened.view.update(opened.visual, |view, _| {
        let live = view.live_of(&first).expect("it is kept");
        live.waiting[0].words.clone()
    });
    assert_eq!(waits, "/bg write the docs");
}

#[gpui_kit::test]
fn a_new_session_stays_until_the_one_begun_from_it_is_made(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let first = opened.shown();
    let number = opened
        .view
        .update(opened.visual, |view, _| view.begins_on("write the docs"));
    opened.shows_another();
    opened.writes("half a thought");
    opened.view.update(opened.visual, |view, cx| {
        view.made_behind(number, Err("no key".into()), None, cx);
    });
    opened.visual.run_until_parked();
    assert_eq!(opened.typed(), "half a thought");
    let waits = opened.view.update(opened.visual, |view, _| {
        let live = view.live_of(&first).expect("it is kept");
        live.waiting[0].words.clone()
    });
    assert_eq!(waits, "/bg write the docs");
}

#[gpui_kit::test]
fn a_session_begun_from_one_that_plays_a_role_plays_it_too(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let role = |opened: &mut Opened, words: &str| {
        let mut made = live_in(Mode::Auto);
        made.kept.title = words.into();
        let id = made.kept.id.clone();
        opened.view.update(opened.visual, |view, cx| {
            let number = view.begins_on(words);
            view.made_behind(number, Ok(made), Some(Mode::Auto), cx);
            view.live_of(&id)
                .expect("it works behind")
                .seat
                .role
                .clone()
        })
    };
    assert_eq!(role(&mut opened, "write the docs"), None);
    opened.view.update(opened.visual, |view, _| {
        let mut plays = live_in(Mode::Auto);
        plays.play(Some("reviewer")).expect("Glut's own role");
        view.stage = Stage::Talking(Box::new(plays));
    });
    assert_eq!(role(&mut opened, "write more").as_deref(), Some("reviewer"));
    // Another one named is the owner's word.
    assert_eq!(
        role(&mut opened, "write it as tester").as_deref(),
        Some("tester")
    );
}

#[gpui_kit::test]
fn one_more_than_a_few_is_asked_about(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    for n in 0..BACKGROUND_ASKED {
        opened.sends(&format!("task {n}"));
        opened.shows_another();
    }
    opened.sends("/bg one more");
    let asked = opened.view.read_with(
        opened.visual,
        |view, _| matches!(&view.asking, Some(Question::More(words)) if words == "one more"),
    );
    assert!(asked);
    settle();
    opened.visual.simulate_keystrokes("escape");
    opened.visual.run_until_parked();
    assert_eq!(opened.typed(), "/bg one more", "written again");
}

#[test]
fn the_role_and_the_worktree_stand_on_either_side_of_the_message() {
    let roles = glut::agents::Catalog::default().with_glut_own();
    for (words, message, role, tree) in [
        ("--tree fix it", "fix it", None, true),
        (
            "--tree as reviewer look at it",
            "look at it",
            Some("reviewer"),
            true,
        ),
        (
            "as reviewer --tree look at it",
            "look at it",
            Some("reviewer"),
            true,
        ),
        (
            "look at it as reviewer --tree",
            "look at it",
            Some("reviewer"),
            true,
        ),
        (
            "look at it --tree as reviewer",
            "look at it",
            Some("reviewer"),
            true,
        ),
        ("fix it as planned", "fix it as planned", None, false),
    ] {
        let told = told(words, &roles);
        assert_eq!(
            (told.message, told.role, told.tree),
            (message, role, tree),
            "{words}"
        );
    }
}

#[gpui_kit::test]
fn bg_wants_something_to_begin_on_and_begins_behind_the_window(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    for words in ["/bg", "/bg /diff", "/bg tree"] {
        opened.sends(words);
        assert!(
            opened.typed().starts_with("/bg"),
            "{words} is written again"
        );
    }
    opened.writes("");
    let from = opened.shown();
    opened.view.update(opened.visual, |view, cx| {
        let words = ("write the docs".to_owned(), Vec::new());
        view.begun_behind(live(), None, words, &from, cx);
    });
    opened.visual.run_until_parked();
    assert_eq!(opened.shown(), from);
    assert_eq!(opened.behind(), [("write the docs".into(), State::Working)]);
    assert!(opened.told().contains("write the docs"));
}

#[gpui_kit::test]
fn what_the_system_says_of_a_session_behind_names_no_words_and_leads_to_it(
    cx: &mut TestAppContext,
) {
    let mut opened = Opened::talking(cx);
    opened.sends("fix the test");
    let first = opened.shown();
    opened.shows_another();
    opened.visual.deactivate_window();
    let _answer = opened.asks_of(&first, "curl sk-secret");
    let told = opened.visual.shown_system_notifications();
    assert_eq!(told.len(), 1);
    let said = format!("{} {}", told[0].title, told[0].body);
    assert!(!said.contains("sk-") && !said.contains("fix"), "{said}");
    opened
        .visual
        .simulate_system_notification_response(SystemNotificationResponse {
            tag: told[0].tag.clone(),
            action_id: None,
        });
    opened.visual.run_until_parked();
    assert_eq!(opened.shown(), first);
}

#[gpui_kit::test]
fn a_session_the_window_ended_by_itself_stands_again_as_the_owner_left_it(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let mut plans = live_in(Mode::Plan);
    plans.play(Some("reviewer")).expect("Glut's own role");
    plans.kept.title = "look at it".into();
    let kept = plans.kept.clone();
    let id = kept.id.clone();
    let rules = |live: &mut crate::live::Live| {
        let gate = live.parts.tools.gate().expect("a gate");
        (gate.mode(), gate.role_rules(), live.seat.role.clone())
    };
    let before = rules(&mut plans);
    // The one was written in and rests behind the window; without a word it ends as the owner leaves it.
    for wrote in [false, true] {
        let mut plans = live_in(Mode::Plan);
        plans.play(Some("reviewer")).expect("Glut's own role");
        (plans.kept, plans.wrote) = (kept.clone(), wrote);
        plans.rules = vec!["never push".into()];
        opened.view.update(opened.visual, |view, cx| {
            view.stood.clear();
            view.leave(Stage::Talking(Box::new(plans)), cx);
            view.leave(Stage::Talking(Box::new(live())), cx);
            assert_eq!(view.stood.is_empty(), wrote);
            for _ in 0..=MOST_LOOKS {
                view.look_behind(cx);
            }
            assert!(view.stood.contains_key(&id));
        });
        assert!(!opened.runs(&id));
    }
    // Opened again: made as new, which knows none of it.
    let mut made = live_in(Mode::AcceptEdits);
    made.kept = kept;
    assert_ne!(rules(&mut made), before);
    let stood = opened
        .view
        .update(opened.visual, |view, _| view.stood.remove(&id));
    set_up_as(&mut made, stood.expect("kept in mind"));
    assert_eq!(rules(&mut made), before);
    assert_eq!(made.rules, ["never push"]);
    // One the owner ended themselves begins anew.
    let id = made.kept.id.clone();
    opened.view.update(opened.visual, |view, cx| {
        made.wrote = true;
        view.stood.clear();
        view.leave(Stage::Talking(Box::new(made)), cx);
        view.leave(Stage::Talking(Box::new(live())), cx);
        view.end_behind(&id, cx);
        assert!(view.stood.is_empty());
    });
}
