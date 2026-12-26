//! The search in the conversation, in a real window of GPUI's: from the newest place up, through what lies folded away,
//! beside a card, and begun by a session that was found by its words.

use glut::paths::Real as _;
use glut::permissions::Answer;
use glut::{Event, Message};
use glut_app::store::Session;
use gpui_kit::{App, Focusable as _, Modifiers, MouseButton, TestAppContext, px, size};

use super::card_tests::{Opened, settle};
use super::{GlutWindow, PageKind, Stage};
use crate::panel::Asked;
use crate::talk::{Said, Talk};

impl Opened<'_> {
    /// A conversation of many answers; the word looked for stands in the first, in a command's result and in the last.
    fn talks_long(&mut self) {
        self.talks(|talk| {
            talk.mine("Where does the needle lie?", &[]);
            talk.event(&Event::tool_call(
                1,
                "c1",
                "bash",
                r#"{"command":"ls hay"}"#,
            ));
            talk.event(&Event::tool_result(
                1,
                "c1",
                "bash",
                true,
                "straw\nneedle\nstraw",
            ));
            for nth in 0..60 {
                talk.note(format!("straw {nth}"));
            }
            talk.note("The needle lies here.");
        });
    }

    fn talks(&mut self, say: impl FnOnce(&mut Talk)) {
        self.live(|live| say(&mut live.talk));
        self.redrawn();
    }

    fn redrawn(&mut self) {
        self.view.update(self.visual, |_, cx| cx.notify());
        self.visual.run_until_parked();
    }

    fn strikes_all(&mut self, keys: &str) {
        self.visual.simulate_keystrokes(keys);
        self.visual.run_until_parked();
    }

    /// Looks for `words` with ⌘F.
    fn finds(&mut self, words: &str) {
        self.strikes_all(if cfg!(target_os = "macos") {
            "cmd-f"
        } else {
            "ctrl-f"
        });
        self.visual.simulate_input(words);
        self.visual.run_until_parked();
    }

    /// Which place the owner is at, of how many, as the bar says it.
    fn at(&mut self) -> String {
        self.view.read_with(self.visual, |view, _| {
            view.finding
                .as_ref()
                .map_or_else(|| "closed".into(), |finding| finding.says())
        })
    }

    /// How many rows are turned from how they stand by themselves.
    fn turned(&mut self) -> usize {
        self.view
            .read_with(self.visual, |view, _| view.turned.len())
    }

    /// The first entry in sight, and whether the owner stands at the end.
    fn reads(&mut self) -> (usize, bool) {
        self.view.read_with(self.visual, |view, _| {
            let first = view.history.first().expect("something is in sight");
            (first, view.history.place.is_at_end())
        })
    }

    /// Keeps a session of the open project for each name and what was said in it; their ids.
    fn keeps(&mut self, sessions: &[(&str, &str)]) -> Vec<String> {
        let home = self
            .view
            .read_with(self.visual, |view, _| view.home.clone());
        let project = home.real().expect("a scratch home");
        let ids = sessions.iter().map(|(title, says)| {
            let mut session = Session::new(&project, "p", "m");
            session.title = (*title).into();
            session.conversation = vec![Message::user(*says)];
            session.save(&home).expect("kept");
            // A little apart: the newest is the last saved.
            std::thread::sleep(std::time::Duration::from_millis(5));
            session.id
        });
        let ids = ids.collect();
        self.view.update(self.visual, |view, cx| {
            let panel = view.panel.clone();
            panel.update(cx, |panel, cx| panel.of(Some(project), cx));
        });
        self.visual.run_until_parked();
        ids
    }

    fn writes_in_the_field(&mut self) -> bool {
        self.view.update_in(self.visual, |view, window, cx| {
            view.input.focus_handle(cx).is_focused(window)
        })
    }
}

#[gpui_kit::test]
fn the_search_begins_at_the_newest_place_and_unfolds_those_folded_away(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_long();
    let end = opened.reads();
    assert!(end.0 > 20 && end.1, "it stands at its end: {end:?}");
    opened.finds("NEEDLE");
    assert_eq!(opened.at(), "3 of 3");
    assert_eq!(opened.turned(), 0);
    // Up into the step's result, which unfolds and comes into sight.
    opened.enter();
    assert_eq!((opened.at(), opened.turned()), ("2 of 3".into(), 1));
    let up = opened.reads();
    assert!(up.0 <= 1 && !up.1, "it scrolled up to it: {up:?}");
    // And on: the step folds again.
    opened.strikes_all("up");
    assert_eq!((opened.at(), opened.turned()), ("1 of 3".into(), 0));
    // Round and round.
    settle();
    opened.enter();
    assert_eq!(opened.at(), "3 of 3");
    let back = opened.reads();
    assert!(back.0 >= end.0 && back.1, "back at the end: {back:?}");
    opened.strikes_all("shift-enter down");
    assert_eq!((opened.at(), opened.turned()), ("2 of 3".into(), 1));
    // Closed there it stays unfolded, and the keys are the message's again.
    opened.strikes_all("escape");
    assert_eq!((opened.at(), opened.turned()), ("closed".into(), 1));
    assert!(opened.writes_in_the_field());
}

#[gpui_kit::test]
fn a_step_the_owner_unfolded_stays_so_as_the_search_goes_on(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_long();
    let id = opened.live(|live| live.kept.id.clone());
    opened.view.update(opened.visual, |view, _| {
        view.turned.insert(format!("{id}/call/c1/1").into());
    });
    opened.finds("needle");
    opened.enter();
    assert_eq!((opened.at(), opened.turned()), ("2 of 3".into(), 1));
    opened.strikes_all("up");
    assert_eq!((opened.at(), opened.turned()), ("1 of 3".into(), 1));
}

#[gpui_kit::test]
fn the_owner_stays_at_their_place_while_the_conversation_goes_on(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_long();
    opened.finds("needle");
    opened.strikes_all("up up");
    assert_eq!(opened.at(), "1 of 3");
    opened.talks(|talk| talk.note("Another needle."));
    settle();
    opened.redrawn();
    assert_eq!(opened.at(), "1 of 4");
    // Other words begin anew at the newest, and what is not there is said.
    opened.strikes_all("backspace backspace backspace");
    assert_eq!(opened.at(), "4 of 4");
    opened.visual.simulate_input("x");
    opened.visual.run_until_parked();
    assert_eq!(opened.at(), "Nothing found");
    opened.enter();
    assert_eq!(opened.at(), "Nothing found");
}

#[gpui_kit::test]
fn whoever_read_further_up_sees_what_comes_of_their_words(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_long();
    opened.finds("needle");
    opened.strikes_all("up up escape");
    opened.redrawn();
    assert!(!opened.reads().1, "the owner reads further up");
    opened.talks(|talk| talk.note("Said meanwhile."));
    opened.redrawn();
    assert!(!opened.reads().1, "nothing said there moves them");
    opened.sends("Go on, please.");
    opened.redrawn();
    assert!(opened.reads().1, "their words are in sight");
}

#[gpui_kit::test]
fn what_is_typed_into_the_search_answers_no_card(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_long();
    let mut answer = opened.ask("cargo test");
    settle();
    opened.finds("y");
    settle();
    opened.strikes_all("y n enter 1");
    opened.enter();
    assert!(answer.try_recv().is_err(), "the letters are the search's");
    // Escape is the search's while the keys are in it; the card has its time to be read anew.
    opened.strikes_all("escape");
    assert_eq!(opened.at(), "closed");
    opened.strikes_all("y");
    assert!(answer.try_recv().is_err(), "too early after the search");
    settle();
    opened.strikes_all("y");
    assert!(answer.try_recv().is_ok());
}

#[gpui_kit::test]
fn a_session_found_by_its_words_opens_at_them(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_long();
    let (id, project) = opened.live(|live| (live.kept.id.clone(), live.kept.cwd.clone()));
    opened.view.update_in(opened.visual, |view, window, cx| {
        let asked = Asked::Open {
            id,
            project,
            find: Some("straw 7".into()),
        };
        view.asked_by_panel(asked, window, cx);
    });
    opened.visual.run_until_parked();
    assert_eq!(opened.at(), "1 of 1");
    // From another page the menu's keys lead back to the conversation.
    opened.view.update(opened.visual, |view, cx| {
        view.turn_to(PageKind::Settings, cx)
    });
    opened.visual.run_until_parked();
    opened
        .view
        .update(opened.visual, |view, cx| view.find_on(true, cx));
    opened.visual.run_until_parked();
    let page = opened.view.read_with(opened.visual, |view, _| view.page);
    assert_eq!(page, PageKind::Conversation);
    // It goes with its session.
    opened.view.update(opened.visual, |view, cx| {
        view.stage = Stage::Talking(Box::new(crate::live::tests::live()));
        cx.notify();
    });
    opened.visual.run_until_parked();
    assert_eq!(opened.at(), "closed");
}

#[gpui_kit::test]
fn every_text_that_is_found_is_drawn_under_its_id(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks(|talk| {
        talk.mine("needle", &[]);
        talk.event(&Event::ReasoningDelta {
            turn: 1,
            text: "needle".into(),
        });
        talk.event(&Event::AssistantText {
            turn: 1,
            text: "A **needle**.".into(),
        });
        let long = format!(r#"{{"command":"echo {} needle"}}"#, "straw ".repeat(80));
        talk.event(&Event::tool_call(1, "c1", "bash", &long));
        let output = format!("{}needle", "s\n".repeat(60));
        talk.event(&Event::tool_result(1, "c1", "bash", true, &output));
        let written = format!(
            r#"{{"path":"b.rs","content":"{}a needle\nand"}}"#,
            r"hay\n".repeat(300)
        );
        talk.event(&Event::tool_call(1, "c3", "write_file", &written));
        talk.event(&Event::tool_call(
            1,
            "c2",
            "read_file",
            r#"{"path":"needle.txt"}"#,
        ));
        talk.event(&Event::Permission {
            turn: 1,
            id: "c2".into(),
            tool: "read_file".into(),
            target: "needle.txt".into(),
            allowed: false,
            reason: "no needle".into(),
        });
        talk.note("needle");
    });
    opened.finds("needle");
    let count: usize = opened.live(|live| live.talk.said.len());
    assert!(count >= 4);
    let all = opened.view.read_with(opened.visual, |view, _| {
        let finding = view.finding.as_ref().expect("a search");
        finding.found.places.len()
    });
    assert_eq!(all, 9);
    for left in (0..all).rev() {
        let jumped = opened.view.read_with(opened.visual, |view, _| {
            let finding = view.finding.as_ref().expect("a search");
            // The text was drawn with the place in it: its jump is done.
            (finding.at, finding.jumps.get(), finding.place().cloned())
        });
        assert_eq!((jumped.0, jumped.1), (left, false), "{:?}", jumped.2);
        opened.strikes_all("up");
    }
    assert!(opened.live(|live| matches!(live.talk.said[0], Said::Mine { .. })));
}

#[gpui_kit::test]
fn escape_is_of_what_lies_over_the_search_first(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_long();
    let id = opened.keeps(&[("one", "one")]).remove(0);
    let dialog = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, cx| view.panel.read(cx).has_dialog())
    };
    // A session's name: Escape closes its dialog, the next one the search.
    opened.finds("needle");
    opened.view.update_in(opened.visual, |view, window, cx| {
        view.asked_by_panel(Asked::Rename(id), window, cx);
    });
    opened.visual.run_until_parked();
    assert!(dialog(&mut opened));
    opened.strikes_all("escape");
    assert!(!dialog(&mut opened));
    assert_eq!(opened.at(), "3 of 3");
    opened.strikes_all("escape");
    assert_eq!(opened.at(), "closed");
    // What the field suggests.
    opened.finds("needle");
    opened.writes("/mod");
    let suggests = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, cx| view.suggestions(cx).1.len())
    };
    assert!(suggests(&mut opened) > 0);
    opened.strikes_all("escape");
    assert_eq!(opened.at(), "3 of 3", "the list's");
    opened.strikes_all("escape");
    assert_eq!(opened.at(), "closed");
    // A menu over the panel.
    opened.finds("needle");
    let row = |view: &GlutWindow, cx: &App| view.panel.read(cx).own_row_for_tests();
    let row = opened.view.read_with(opened.visual, row).expect("a row");
    let row: &'static str = format!("shelf-row:{row}").leak();
    let row = opened.visual.debug_bounds(row).expect("its row");
    let right = MouseButton::Right;
    opened
        .visual
        .simulate_mouse_down(row.center(), right, Modifiers::default());
    opened
        .visual
        .simulate_mouse_up(row.center(), right, Modifiers::default());
    opened.visual.run_until_parked();
    opened.strikes_all("escape");
    assert_eq!(opened.at(), "3 of 3", "the menu's");
}

#[gpui_kit::test]
fn a_press_on_the_card_counts_while_the_keys_are_in_the_search(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_long();
    let mut answer = opened.ask("cargo test");
    settle();
    opened.finds("needle");
    opened.click_once();
    opened.visual.run_until_parked();
    assert!(matches!(answer.try_recv(), Ok(Answer::Allow)));
}

#[gpui_kit::test]
fn a_card_that_comes_while_the_owner_searches_hears_the_first_press(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_long();
    opened.finds("needle");
    let mut answer = opened.ask("cargo test");
    opened.click_once();
    opened.visual.run_until_parked();
    assert!(answer.try_recv().is_err(), "too early");
    // The keys stay the search's until the owner takes them away.
    let mut opened = Opened::talking(cx);
    opened.talks_long();
    opened.finds("needle");
    let mut answer = opened.ask("cargo test");
    settle();
    opened.visual.simulate_input("y");
    opened.visual.run_until_parked();
    assert!(answer.try_recv().is_err(), "typed into the search");
    opened.click_once();
    opened.visual.run_until_parked();
    assert!(matches!(answer.try_recv(), Ok(Answer::Allow)));
}

#[gpui_kit::test]
fn where_a_long_card_leaves_no_room_the_search_waits(cx: &mut TestAppContext) {
    for (width, height) in [(760., 600.), (1100., 600.), (480., 562.)] {
        let mut opened = Opened::talking(cx);
        opened.talks_long();
        opened.visual.simulate_resize(size(px(width), px(height)));
        opened.finds("needle");
        assert!(opened.visual.debug_bounds("find").is_some());
        let command = format!("cargo test {}", "--package glut-gui --lib ".repeat(80));
        let _answer = opened.ask(&command);
        opened.redrawn();
        let card = opened.visual.debug_bounds("ask-once").expect("a card");
        if let Some(bar) = opened.visual.debug_bounds("find") {
            assert!(bar.bottom() + px(80.) < card.top(), "{width}x{height}");
        }
        assert_eq!(
            opened.visual.debug_bounds("find").is_none(),
            opened
                .view
                .read_with(opened.visual, |view, cx| view.find_waits(cx))
        );
    }
}

#[gpui_kit::test]
fn what_a_step_was_called_with_stays_once_the_search_is_closed(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks(|talk| {
        let written = r#"{"path":"hay.txt","content":"straw\nneedle\nstraw"}"#;
        talk.event(&Event::tool_call(1, "c1", "write_file", written));
        talk.event(&Event::tool_result(1, "c1", "write_file", true, "ok"));
    });
    let left = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, _| view.left.clone())
    };
    opened.finds("needle");
    assert_eq!(opened.at(), "1 of 1");
    opened.strikes_all("escape");
    let stays = left(&mut opened).expect("it stays to be read");
    let place = opened.view.read_with(opened.visual, |view, _| {
        let step = view.turned.iter().next().expect("the step stays open");
        crate::steps::called_of(step)
    });
    assert!(stays.is_in(&place));
    let round = stays.round(&place, "straw\nneedle\nstraw");
    assert_eq!(round.as_deref(), Some("straw\nneedle\nstraw"));
    assert_eq!(stays.round(&place, "straw"), None, "it changed");
    opened.finds("straw");
    assert_eq!(left(&mut opened), None);
}

#[gpui_kit::test]
fn an_enter_held_down_goes_nowhere_in_the_search(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_long();
    opened.finds("needle");
    assert_eq!(opened.at(), "3 of 3");
    opened.strikes_all("enter");
    assert_eq!(opened.at(), "2 of 3");
    opened.strikes_all("enter enter");
    assert_eq!(opened.at(), "2 of 3", "held");
    opened.enter();
    opened.enter();
    assert_eq!(opened.at(), "1 of 3", "pressed anew, however soon");
}

#[gpui_kit::test]
fn what_found_the_session_but_is_not_shown_in_it_is_said_to_be_so(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_long();
    opened.view.update(opened.visual, |view, cx| {
        let session = view.shown_session().expect("a session").id.clone();
        view.to_find = Some((session, "haystack".into()));
        cx.notify();
    });
    opened.visual.run_until_parked();
    assert_eq!(opened.at(), "Not shown here");
    opened.finds("other");
    assert_eq!(opened.at(), "Nothing found");
}

#[gpui_kit::test]
fn where_nothing_is_found_the_owner_reads_on_where_they_were(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_long();
    opened.view.update(opened.visual, |view, cx| {
        view.history.place.go_to(8);
        cx.notify();
    });
    opened.visual.run_until_parked();
    assert_eq!(opened.reads(), (8, false));
    opened.finds("straw 5");
    assert!(opened.reads().0 > 20, "it went on to the newest");
    opened.visual.simulate_input("x");
    opened.visual.run_until_parked();
    assert_eq!(
        (opened.at().as_str(), opened.reads()),
        ("Nothing found", (8, false))
    );
    // The arrows are the places', and the page's keys scroll.
    opened.strikes_all("pagedown");
    assert!(opened.reads().0 > 12);
}

#[gpui_kit::test]
fn in_a_low_window_the_search_waits_for_the_card(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_long();
    opened.visual.simulate_resize(size(px(480.), px(360.)));
    opened.finds("needle");
    assert!(opened.visual.debug_bounds("find").is_some());
    let mut answer = opened.ask("cargo test");
    opened.redrawn();
    assert!(
        opened.visual.debug_bounds("find").is_none(),
        "no field out of sight"
    );
    settle();
    opened.read_the_card();
    settle();
    opened.strikes_all("n");
    assert!(
        matches!(answer.try_recv(), Ok(Answer::Deny)),
        "the keys are the card's"
    );
    opened.redrawn();
    assert!(
        opened.visual.debug_bounds("find").is_some(),
        "and there it is again"
    );
}

#[gpui_kit::test]
fn the_sessions_search_is_gone_through_and_opened_with_the_keys(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let mut kept = opened.keeps(&[("one", "a needle"), ("two", "the needle")]);
    let (newer, older) = (kept.remove(1), kept.remove(0));
    let search = if cfg!(target_os = "macos") {
        "shift-cmd-f"
    } else {
        "shift-ctrl-f"
    };
    opened.strikes_all(search);
    opened.visual.simulate_input("needle");
    opened.visual.run_until_parked();
    let lit = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, cx| view.panel.read(cx).lit().cloned())
    };
    assert_eq!(lit(&mut opened), Some(newer.clone()));
    opened.strikes_all("down down");
    assert_eq!(lit(&mut opened), Some(older.clone()));
    // What was said meanwhile is found as the search is called again, whose words the next ones replace.
    let later = opened.keeps(&[("three", "straw and hay")]).remove(0);
    opened.strikes_all(search);
    opened.visual.simulate_input("hay");
    opened.visual.run_until_parked();
    assert_eq!(lit(&mut opened), Some(later.clone()));
    let words = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, cx| view.panel.read(cx).words(cx))
    };
    assert_eq!(words(&mut opened), "hay");
    opened.enter();
    let next = opened.view.read_with(opened.visual, |view, _| {
        (view.loading.clone(), view.to_find.clone())
    });
    assert!(
        next.0 == Some(later.clone()) || next.1.as_ref().is_some_and(|(id, _)| *id == later),
        "{next:?}"
    );
    // Escape empties the field, then leaves it.
    opened.strikes_all(search);
    opened.strikes_all("escape");
    assert_eq!(words(&mut opened), "");
    opened.strikes_all("escape");
    let writes = opened.view.update_in(opened.visual, |view, window, cx| {
        view.panel.read(cx).searches(window, cx)
    });
    assert!(!writes);
}
