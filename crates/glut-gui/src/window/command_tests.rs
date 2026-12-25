//! What the owner writes in the field, in a real window of GPUI's: commands, messages into a turn under way and after
//! it, and what looks like a secret.

use glut::permissions::Answer;
use glut::{Event, FinishReason, Message, RunOutcome, Usage};
use glut_app::prefs::Prefs;
use glut_app::session::Report;
use glut_app::text::Thinking;
use glut_app::warm::CacheMode;
use gpui_kit::{Focusable as _, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext};

use super::card_tests::{Opened, scratch, settle};
use super::commands::Question;
use super::{How, PageKind, Stage};
use crate::live::{Hold, Live, Work};
use crate::talk::{Does, Said};

/// A key as one of the providers writes them, put together here: no scanner takes this file for a leak.
fn key() -> String {
    format!("sk-or-v1-{}", "a1b2c3d4".repeat(8))
}

impl Opened<'_> {
    pub(super) fn live<T>(&mut self, read: impl FnOnce(&mut Live) -> T) -> T {
        self.view
            .update(self.visual, |view, _| match &mut view.stage {
                Stage::Talking(live) => read(live),
                _ => panic!("no session runs"),
            })
    }

    /// `words` written into the field and sent.
    pub(super) fn sends(&mut self, words: &str) {
        self.writes(words);
        self.enter();
    }

    /// Enter pressed and let go.
    pub(super) fn enter(&mut self) {
        self.enter_held(false);
        self.visual.simulate_event(KeyUpEvent {
            keystroke: Keystroke::parse("enter").expect("a key"),
        });
    }

    /// Enter goes down, or comes again while it is `held`.
    fn enter_held(&mut self, held: bool) {
        self.visual.simulate_event(KeyDownEvent {
            keystroke: Keystroke::parse("enter").expect("a key"),
            is_held: held,
            prefer_character_input: false,
        });
        self.visual.run_until_parked();
    }

    pub(super) fn writes(&mut self, words: &str) {
        self.view.update_in(self.visual, |view, window, cx| {
            view.input.update(cx, |field, cx| {
                field.set_value("", window, cx);
                field.insert(words.to_owned(), window, cx);
            });
            gpui_kit::Focusable::focus_handle(&view.input, cx).focus(window, cx);
        });
        self.visual.run_until_parked();
    }

    /// The last line of Glut's own, or the title of the last list.
    pub(super) fn told(&mut self) -> String {
        self.live(|live| match live.talk.said.last() {
            Some(Said::Note { text, .. }) => text.clone(),
            Some(Said::List(list)) => format!("list {}", list.title),
            other => format!("{other:?}"),
        })
    }

    fn waits(&mut self) -> Vec<String> {
        self.live(|live| {
            let words = live.waiting.iter().map(|waiting| waiting.words.clone());
            words.collect()
        })
    }

    fn asks_about_a_secret(&mut self) -> bool {
        self.view.read_with(self.visual, |view, _| {
            matches!(view.asking, Some(Question::Secrets { .. }))
        })
    }

    /// The turn under way ends for `reason`.
    pub(super) fn ends(&mut self, reason: FinishReason) {
        let outcome = RunOutcome {
            reason,
            answer: None,
            turns: 1,
            usage: Usage::default(),
            refusals: 0,
            warm: None,
            prepared: None,
        };
        self.view.update(self.visual, |view, cx| {
            view.report(Report::Done(outcome, vec![Message::user("before")]), cx);
        });
        self.visual.run_until_parked();
    }
}

#[gpui_kit::test]
fn a_command_that_needs_nothing_more_runs_as_enter_takes_its_suggestion(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("/hel");
    assert_eq!(opened.told(), "list Commands");
    assert_eq!(opened.typed(), "");
    // An entry, clicked, is written into the field.
    opened.sends("/help theme");
    let entry = opened.visual.debug_bounds("entry").expect("an entry");
    opened
        .visual
        .simulate_click(entry.center(), Modifiers::default());
    opened.visual.run_until_parked();
    assert_eq!(opened.typed(), "/theme ");
}

#[gpui_kit::test]
fn what_no_command_does_is_said_and_stays_written(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("/cmopact now");
    assert!(opened.told().contains("/cmopact"));
    assert_eq!(opened.typed(), "/cmopact now");
    opened.sends("/theme rosa");
    assert!(opened.told().contains("rosa"));
    assert_eq!(opened.typed(), "/theme rosa");
    opened.sends("/footer plain");
    assert!(opened.told().contains("glut"), "the terminal has it");
    assert_eq!(opened.typed(), "/footer plain");
    // A path is no command: it is a message.
    opened.sends("/usr/bin holds what?");
    assert!(opened.live(|live| live.busy()));
}

#[gpui_kit::test]
fn a_message_joins_the_turn_under_way_and_one_queued_follows_it(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("fix the test");
    opened.sends("and the docs");
    assert_eq!(opened.live(|live| live.interjected()), ["and the docs"]);
    opened.writes("then release it");
    opened.visual.simulate_keystrokes("tab");
    opened.visual.run_until_parked();
    opened.sends("/compact");
    assert_eq!(opened.waits(), ["then release it", "/compact"]);
    // What changes nothing under way runs at once.
    opened.sends("/thinking open");
    assert_eq!(opened.waits().len(), 2);
    assert_eq!(
        opened
            .view
            .read_with(opened.visual, |view, _| view.thinking),
        Thinking::Open
    );
    // The turn reads the one, and ends; the next goes on by itself.
    opened.live(|live| {
        for text in live.unread_for_tests() {
            live.take(Report::Event(Event::Steered { turn: 1, text }));
        }
    });
    opened.ends(FinishReason::Answered);
    assert!(opened.live(|live| live.busy()));
    assert_eq!(opened.waits(), ["/compact"]);
    assert_eq!(
        opened.live(|live| live
            .talk
            .said
            .iter()
            .filter(|said| matches!(said, Said::Mine { .. }))
            .count()),
        3
    );
}

#[gpui_kit::test]
fn after_a_stop_nothing_goes_on_by_itself_and_nothing_written_is_lost(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("fix the test");
    opened.sends("too late for it");
    opened.writes("then release it");
    opened.visual.simulate_keystrokes("tab");
    opened.ends(FinishReason::Cancelled);
    assert!(!opened.live(|live| live.busy()));
    assert_eq!(opened.waits(), ["too late for it", "then release it"]);
    // The last one is taken back into the field by its key.
    opened.visual.simulate_keystrokes("alt-up");
    opened.visual.run_until_parked();
    assert_eq!(opened.typed(), "then release it");
    assert_eq!(opened.waits(), ["too late for it"]);
    // Left, the session keeps what never went: it was written for this one.
    let id = opened.live(|live| live.kept.id.clone());
    opened
        .view
        .update(opened.visual, |view, cx| view.back_to_projects(cx));
    opened.visual.run_until_parked();
    assert_eq!(opened.typed(), "then release it");
    opened
        .view
        .update(opened.visual, |view, cx| assert!(view.bring(&id, cx)));
    assert_eq!(opened.waits(), ["too late for it"]);
    assert!(!opened.live(|live| live.busy()));
}

#[gpui_kit::test]
fn what_looks_like_a_secret_is_asked_about_before_it_goes(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.live(|live| {
        let parts = live.parts_alone();
        parts.config.masks = Some(glut::masks::Masks::new(&glut::masks::Owner::default()));
    });
    let words = format!("use {}", key());
    opened.sends(&words);
    assert!(opened.asks_about_a_secret() && !opened.live(|live| live.busy()));
    // Esc: back into the field, nothing sent.
    settle();
    opened.visual.simulate_keystrokes("escape");
    opened.visual.run_until_parked();
    assert!(!opened.asks_about_a_secret());
    assert_eq!(opened.typed(), words);
    opened.enter();
    opened.view.update(opened.visual, |view, cx| {
        view.secrets_answer(Some(true), cx)
    });
    let sent = opened.live(|live| match live.talk.said.last() {
        Some(Said::Mine { text, .. }) => text.clone(),
        other => format!("{other:?}"),
    });
    assert!(sent.starts_with("use ") && !sent.contains(&key()), "{sent}");
}

#[gpui_kit::test]
fn a_choice_is_kept_and_a_list_shows_what_is_chosen(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let home = opened
        .view
        .read_with(opened.visual, |view, _| view.home.clone());
    opened.sends("/notify asks");
    opened.sends("/notify after 30");
    opened.sends("/thinking off");
    let kept = Prefs::load(&home);
    assert_eq!(kept.notify_after, Some(30));
    assert_eq!(kept.thinking, Some(Thinking::Off));
    opened.sends("/notify ");
    assert!(opened.told().starts_with("list "));
    // Every list, an older one too, marks what is in use as it is drawn.
    let in_use = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, cx| match &view.stage {
                Stage::Talking(live) => view.in_use(live, cx),
                _ => Vec::new(),
            })
    };
    let marked = in_use(&mut opened);
    assert!(marked.contains(&"notify asks".to_owned()), "{marked:?}");
    assert!(marked.contains(&"thinking off".to_owned()), "{marked:?}");
    opened.sends("/thinking open");
    let marked = in_use(&mut opened);
    assert!(marked.contains(&"thinking open".to_owned()) && marked.len() == 7);
    opened.sends("/clear ");
    assert!(opened.live(|live| live.talk.said.is_empty()));
}

#[gpui_kit::test]
fn a_skill_runs_by_its_own_name_and_reads_as_its_command(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.live(|live| {
        let parts = live.parts_alone();
        parts.skills = vec![("deploy".into(), "puts it online".into())];
    });
    opened.sends("/deploy the site");
    let (shown, title) = opened.live(|live| {
        let shown = match live.talk.said.last() {
            Some(Said::Mine { text, .. }) => text.clone(),
            other => format!("{other:?}"),
        };
        (shown, live.kept.title.clone())
    });
    assert_eq!(shown, "/skill deploy the site");
    assert_eq!(title, "/skill deploy the site");
}

#[gpui_kit::test]
fn a_command_queued_that_fails_holds_the_rest(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("fix the test");
    opened.view.update(opened.visual, |view, cx| {
        for words in ["/handoff sideways", "go on"] {
            view.send(words.into(), How::After, cx);
        }
    });
    opened.ends(FinishReason::Answered);
    assert!(!opened.live(|live| live.busy()));
    assert_eq!(opened.waits(), ["go on"]);
    assert_eq!(opened.typed(), "/handoff sideways");
}

fn masked(opened: &mut Opened) {
    opened.live(|live| {
        let parts = live.parts_alone();
        parts.config.masks = Some(glut::masks::Masks::new(&glut::masks::Owner::default()));
    });
}

fn queues(opened: &mut Opened, all: &[&str]) {
    opened.view.update(opened.visual, |view, cx| {
        for words in all {
            view.send((*words).into(), How::After, cx);
        }
    });
    opened.visual.run_until_parked();
}

#[gpui_kit::test]
fn what_follows_another_model_waits_until_it_is_there(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("fix the test");
    queues(&mut opened, &["/model other-model", "write the docs"]);
    opened.ends(FinishReason::Answered);
    // Glut takes the other model on; until it has it, the message goes nowhere.
    assert_eq!(opened.live(|live| live.work), Some(Work::Switching));
    assert_eq!(opened.waits(), ["write the docs"]);
    // It could not: the message is not for the model the owner left.
    opened.view.update(opened.visual, |view, cx| {
        view.report(Report::Switched(Err("no such model".into())), cx);
    });
    opened.visual.run_until_parked();
    assert!(!opened.live(|live| live.busy()));
    assert_eq!(opened.waits(), ["write the docs"]);
}

#[gpui_kit::test]
fn a_list_to_pick_from_holds_what_waits_for_the_pick(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("fix the test");
    queues(&mut opened, &["/effort", "write the docs"]);
    opened.ends(FinishReason::Answered);
    assert_eq!(opened.live(|live| live.hold), Hold::Pick);
    assert_eq!(opened.waits(), ["write the docs"]);
    // A question about something else is no pick either: what waits is meant for the model to come.
    opened.live(|live| live.frees(None, true));
    assert_eq!(opened.live(|live| live.hold), Hold::Pick);
    // Glut's own work that ends well is no pick; the one picked is.
    opened.live(|live| live.frees(Some(Work::Compacting), true));
    assert_eq!(opened.live(|live| live.hold), Hold::Pick);
    opened.live(|live| live.frees(Some(Work::Switching), true));
    assert_eq!(opened.live(|live| live.hold), Hold::Free);
}

#[gpui_kit::test]
fn what_a_stop_held_back_goes_by_the_owners_word_alone(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    masked(&mut opened);
    opened.sends("fix the test");
    queues(&mut opened, &["then release it", "and tell them"]);
    opened.ends(FinishReason::Cancelled);
    // A question waved away is no word for what waits, nor is a command that ran.
    opened.sends(&format!("use {}", key()));
    settle();
    opened.visual.simulate_keystrokes("escape");
    opened.visual.run_until_parked();
    assert!(!opened.live(|live| live.busy()));
    opened.sends("/thinking open");
    assert_eq!(opened.waits(), ["then release it", "and tell them"]);
    // Enter in the empty field is the word, as in the terminal — not the second of the two that sent the command.
    opened.writes("");
    opened.enter();
    assert!(!opened.live(|live| live.busy()), "pressed twice");
    settle();
    opened.enter();
    assert!(opened.live(|live| live.busy()));
    assert_eq!(opened.waits(), ["and tell them"]);
}

#[gpui_kit::test]
fn a_new_session_under_a_question_loses_nothing(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    masked(&mut opened);
    let words = format!("use {}", key());
    opened.sends(&words);
    // Behind the dialog no shortcut acts.
    opened
        .view
        .update(opened.visual, |view, cx| view.new_session(cx));
    assert!(opened.asks_about_a_secret());
    // However the session is left, the words it asked about go with the owner.
    opened
        .view
        .update(opened.visual, |view, cx| view.back_to_projects(cx));
    opened.visual.run_until_parked();
    assert_eq!(opened.typed(), words);
}

#[gpui_kit::test]
fn a_message_a_hook_refuses_stands_in_the_field_again(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("drop the table");
    assert_eq!(
        opened.live(|live| live.kept.title.clone()),
        "drop the table"
    );
    let refused = Report::Refused {
        reason: "not here".into(),
        prompt: "drop the table".into(),
        conversation: Vec::new(),
    };
    opened
        .view
        .update(opened.visual, |view, cx| view.report(refused, cx));
    opened.visual.run_until_parked();
    assert_eq!(opened.typed(), "drop the table");
    assert_eq!(opened.live(|live| live.kept.title.clone()), "");
    assert!(opened.told().contains("not here"));
}

#[gpui_kit::test]
fn enter_answers_a_dialog_once_it_stood_and_masks_the_secret(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    masked(&mut opened);
    let words = format!("use {}", key());
    opened.sends(&words);
    // The Enter that sent it, pressed twice; then one held, however late the system begins to repeat it.
    opened.enter();
    assert!(opened.asks_about_a_secret());
    opened.enter_held(false);
    settle();
    opened.enter_held(true);
    assert!(opened.asks_about_a_secret(), "held");
    opened.visual.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("enter").expect("a key"),
    });
    settle();
    opened.enter();
    assert!(!opened.asks_about_a_secret());
    let sent = opened.live(|live| live.talk.mine_sent().concat());
    assert!(sent.starts_with("use ") && !sent.contains(&key()), "{sent}");
}

#[gpui_kit::test]
fn quitting_asks_where_something_would_go_with_it(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let may = |opened: &mut Opened| {
        let may = opened
            .view
            .update(opened.visual, |view, cx| view.may_quit(cx));
        opened.view.update(opened.visual, |view, cx| {
            view.quit_answer(false, cx);
        });
        opened.visual.run_until_parked();
        may
    };
    assert!(may(&mut opened));
    opened.writes("half a thought");
    assert!(!may(&mut opened), "written, never sent");
    opened.sends("fix the test");
    assert!(!may(&mut opened), "an agent works");
    assert!(opened.live(|live| live.busy()), "and goes on working");
}

#[gpui_kit::test]
fn quitting_twice_is_no_answer_to_whether_to_quit(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    masked(&mut opened);
    opened.sends(&format!("use {}", key()));
    settle();
    // Over a question that settled the new one stands anew: the Enter meant for the first quits nothing.
    let asks = |opened: &mut Opened| {
        let may = opened
            .view
            .update(opened.visual, |view, cx| view.may_quit(cx));
        opened.visual.run_until_parked();
        assert!(!may);
    };
    asks(&mut opened);
    opened.enter();
    asks(&mut opened);
    settle();
    asks(&mut opened);
    let leaving = opened
        .view
        .read_with(opened.visual, |view, _| view.quitting);
    assert!(leaving, "still asked");
}

#[gpui_kit::test]
fn what_was_half_written_comes_back_after_an_older_message_went_again(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("/thinking open");
    opened.writes("half a thought");
    opened.visual.simulate_keystrokes("home up");
    assert_eq!(opened.typed(), "/thinking open");
    opened.enter();
    assert_eq!(opened.typed(), "half a thought");
}

#[gpui_kit::test]
fn the_arrows_bring_back_what_was_sent(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("/thinking open");
    opened.sends("fix the test");
    opened.writes("");
    opened.visual.simulate_keystrokes("up");
    assert_eq!(opened.typed(), "fix the test");
    // A command among them opens no list the next arrow would go through.
    opened.visual.simulate_keystrokes("up");
    opened.visual.run_until_parked();
    assert_eq!(opened.typed(), "/thinking open");
    opened.visual.simulate_keystrokes("up down");
    assert_eq!(opened.typed(), "fix the test");
    opened.visual.simulate_keystrokes("down");
    assert_eq!(opened.typed(), "");
}

#[gpui_kit::test]
fn help_knows_a_second_name_a_skill_and_what_only_the_terminal_has(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.live(|live| {
        let parts = live.parts_alone();
        parts.skills = vec![("deploy".into(), "puts it online".into())];
    });
    let mut said = |about: &str| {
        opened.sends(&format!("/help {about}"));
        opened.live(|live| match live.talk.said.last() {
            Some(Said::List(list)) => format!(
                "{:?} {}",
                list.parts
                    .iter()
                    .flat_map(|part| &part.entries)
                    .map(|entry| entry.name.as_str())
                    .collect::<Vec<_>>(),
                list.foot.as_deref().unwrap_or_default()
            ),
            other => format!("{other:?}"),
        })
    };
    assert!(said("deploy").contains("/deploy"));
    assert!(said("q").contains("/quit"));
    assert!(said("footer").contains("glut"));
}

#[gpui_kit::test]
fn how_a_cache_is_kept_is_chosen_by_word_and_in_the_settings(cx: &mut TestAppContext) {
    let home = scratch("cache");
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a home");
    let mut opened = Opened::with(home.clone(), cx);
    opened.view.update(opened.visual, |view, cx| {
        let live = super::team_tests::live_in(glut::Mode::Default);
        view.stage = Stage::Talking(Box::new(live));
        cx.notify();
    });
    let kept = || Prefs::load(&home).cache;
    opened.sends("/cache");
    assert_eq!(kept(), None, "alone it only shows them");
    opened.sends("/cache 1h");
    assert_eq!(kept(), Some(CacheMode::Hour));
    opened.sends("/cache soon");
    assert_eq!(kept(), Some(CacheMode::Hour), "no such way");
    opened.view.update(opened.visual, |view, cx| {
        view.asked_by_settings(crate::settings::Asked::Cache(CacheMode::Off), cx);
    });
    assert_eq!(kept(), Some(CacheMode::Off));
    let compacts = || glut_app::warm::compacts(&home);
    assert!(!compacts(), "off until the owner wants it");
    opened.sends("/cache compact on");
    assert!(compacts() && kept() == Some(CacheMode::Off));
    opened.view.update(opened.visual, |view, cx| {
        view.asked_by_settings(crate::settings::Asked::CacheCompacts(false), cx);
    });
    assert!(!compacts());
}

#[gpui_kit::test]
fn a_folder_beside_is_added_by_the_dialog_and_taken_away_from_the_list(cx: &mut TestAppContext) {
    let beside = scratch("beside");
    let _ = std::fs::remove_dir_all(&beside);
    std::fs::create_dir_all(&beside).expect("a folder");
    let mut opened = Opened::talking(cx);
    let id = opened.view.update(opened.visual, |view, cx| {
        let mut live = super::team_tests::live_in(glut::Mode::Default);
        // Not the temporary folder itself: the one beside it lies in there on Linux.
        let parts = live.parts_alone();
        parts.config.cwd = scratch("works-here");
        let id = live.kept.id.clone();
        view.stage = Stage::Talking(Box::new(live));
        cx.notify();
        id
    });
    let listed = |opened: &mut Opened<'_>| {
        opened.view.update(opened.visual, |view, _| {
            let live = view.live().expect("a session");
            live.parts.tools.folders().list()
        })
    };
    opened.view.update(opened.visual, |view, cx| {
        view.add_folder("another", &beside, cx);
    });
    assert!(listed(&mut opened).is_empty(), "that session went");
    opened
        .view
        .update(opened.visual, |view, cx| view.add_folder(&id, &beside, cx));
    let folders = listed(&mut opened);
    assert_eq!(folders.len(), 1);
    opened.sends("/folder");
    let shown = folders[0].shown().to_owned();
    let lifts = Does::Lifts(format!("folder remove {shown}"));
    let offered = |opened: &mut Opened<'_>| {
        opened.view.update(opened.visual, |view, cx| {
            let Stage::Talking(live) = &view.stage else {
                panic!("a session");
            };
            let listed = live.talk.said.iter().any(|said| {
                matches!(said, Said::List(list)
                    if list.parts.iter().flat_map(|part| &part.entries).any(|entry| entry.does == lifts))
            });
            let there = view.in_use(live, cx).iter().any(|line| line.ends_with(&shown));
            (listed, there)
        })
    };
    assert_eq!(offered(&mut opened), (true, true));
    let does = lifts.clone();
    opened
        .view
        .update(opened.visual, |view, cx| view.pick(None, does, cx));
    assert!(listed(&mut opened).is_empty());
    assert_eq!(
        offered(&mut opened),
        (true, false),
        "the list stays, its key goes"
    );
    let _ = std::fs::remove_dir_all(&beside);
}

#[gpui_kit::test]
fn escape_stops_glut_and_a_list_goes_first(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("first");
    let cancel = opened.live(|live| live.cancel.clone().expect("a turn"));
    // Glut's list of commands stands over the field: the first one is its own.
    opened.writes("/th");
    opened.strikes("escape");
    assert!(!cancel.is_cancelled());
    opened.strikes("escape");
    assert!(cancel.is_cancelled());
    assert_eq!(opened.typed(), "/th", "what was begun stays");
}

#[gpui_kit::test]
fn a_list_open_anew_goes_first_again(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("first");
    let cancel = opened.live(|live| live.cancel.clone().expect("a turn"));
    opened.writes("/th");
    opened.strikes("escape");
    opened.writes("");
    // The same words once more, and the list with them.
    opened.writes("/th");
    opened.strikes("escape");
    assert!(!cancel.is_cancelled());
    opened.strikes("escape");
    assert!(cancel.is_cancelled());
}

#[gpui_kit::test]
fn escape_stops_glut_wherever_the_keys_are(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.writes("");
    for away in ["a click", "tab"] {
        opened.sends("fix the parser");
        let id = opened.shown();
        let cancel = opened.live(|live| live.cancel.clone().expect("a turn"));
        if away == "tab" {
            opened.visual.update(|window, cx| window.focus_next(cx));
        } else {
            let field = opened.visual.debug_bounds("field").expect("the field");
            let talk = gpui_kit::point(field.center().x, gpui_kit::px(200.));
            opened
                .visual
                .simulate_click(talk, gpui_kit::Modifiers::default());
        }
        opened.visual.run_until_parked();
        let in_the_field = opened.view.update_in(opened.visual, |view, window, cx| {
            view.input.focus_handle(cx).is_focused(window)
        });
        assert!(!in_the_field, "{away}");
        opened.strikes("escape");
        assert!(cancel.is_cancelled(), "{away}");
        opened.ends_of(&id, glut::FinishReason::Cancelled);
        opened.view.update_in(opened.visual, |view, window, cx| {
            view.input.focus_handle(cx).focus(window, cx);
        });
        opened.writes("");
    }
}

#[gpui_kit::test]
fn escape_held_down_does_but_one_thing(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("first");
    let cancel = opened.live(|live| live.cancel.clone().expect("a turn"));
    opened.writes("/th");
    let press = |opened: &mut Opened<'_>, is_held| {
        opened.visual.simulate_event(KeyDownEvent {
            keystroke: Keystroke::parse("escape").expect("a key"),
            is_held,
            prefer_character_input: false,
        });
        opened.visual.run_until_parked();
    };
    for is_held in [false, true, true] {
        press(&mut opened, is_held);
        assert!(!cancel.is_cancelled(), "it closed the list, no more");
    }
    opened.visual.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("escape").expect("a key"),
    });
    press(&mut opened, false);
    assert!(cancel.is_cancelled());
}

/// Let go over another window, nobody told this one: pressed again here it is no key held down.
#[gpui_kit::test]
fn escape_counts_anew_once_the_window_comes_back(cx: &mut TestAppContext) {
    for goes in [false, true] {
        let mut opened = Opened::talking(cx);
        opened.sends("first");
        let cancel = opened.live(|live| live.cancel.clone().expect("a turn"));
        opened.writes("/th");
        let press = |opened: &mut Opened<'_>| {
            opened.visual.simulate_event(KeyDownEvent {
                keystroke: Keystroke::parse("escape").expect("a key"),
                is_held: false,
                prefer_character_input: false,
            });
            opened.visual.run_until_parked();
        };
        press(&mut opened);
        if goes {
            opened.visual.deactivate_window();
            opened.visual.update(|window, _| window.activate_window());
            opened.visual.run_until_parked();
        }
        press(&mut opened);
        assert_eq!(cancel.is_cancelled(), goes);
    }
}

#[gpui_kit::test]
fn escape_stops_nothing_from_another_page_nor_while_a_question_stands(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("first");
    let id = opened.shown();
    let cancel = opened.live(|live| live.cancel.clone().expect("a turn"));
    opened.view.update(opened.visual, |view, cx| {
        view.page = PageKind::Settings;
        cx.notify();
    });
    opened.strikes("escape");
    opened.view.update(opened.visual, |view, cx| {
        view.page = PageKind::Conversation;
        cx.notify();
    });
    let mut answer = opened.asks_of(&id, "cargo test");
    settle();
    opened.strikes("escape");
    assert_eq!(answer.try_recv(), Ok(Answer::Deny), "the card's");
    assert!(!cancel.is_cancelled());
    opened.strikes("escape");
    assert!(cancel.is_cancelled());
}
