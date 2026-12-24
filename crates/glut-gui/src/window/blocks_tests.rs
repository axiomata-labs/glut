//! The conversation read with the keys alone, and the keys of the conversation that write nothing, in a real window of
//! GPUI's.

use glut::Event;
use glut::permissions::{Answer, Mode};
use glut_app::prefs::Prefs;
use glut_app::text::Thinking;
use gpui_kit::{TestAppContext, point, px};

use super::card_tests::{Opened, scratch, settle};
use super::team_tests::live_in;
use super::{LEAST, PageKind, Stage};
use crate::look;
use crate::overview::Tab;

/// The modifier of the conversation's own keys.
const TALK: &str = if cfg!(target_os = "macos") {
    "cmd"
} else {
    "alt"
};

impl Opened<'_> {
    /// A message, a thought, an answer, two steps — one with nothing to unfold — and a note.
    fn talks_of_all(&mut self) {
        self.live(|live| {
            let talk = &mut live.talk;
            talk.mine("What is here?", &[]);
            talk.event(&Event::ReasoningDelta {
                turn: 1,
                text: "I look.".to_owned(),
            });
            talk.event(&Event::AssistantText {
                turn: 1,
                text: "Let me see.".to_owned(),
            });
            for (id, back) in [("c1", "straw"), ("c2", "")] {
                let asked = r#"{"path":"hay"}"#;
                talk.event(&Event::tool_call(1, id, "list_dir", asked));
                talk.event(&Event::tool_result(1, id, "list_dir", true, back));
            }
            talk.note("That was it.");
        });
        self.view.update(self.visual, |_, cx| cx.notify());
        self.visual.run_until_parked();
    }

    fn strikes_with(&mut self, key: &str) {
        self.visual.simulate_keystrokes(&format!("{TALK}-{key}"));
        self.visual.run_until_parked();
    }

    /// What the block being read holds, as it is copied.
    fn at_block(&mut self) -> Option<String> {
        self.view.read_with(self.visual, |view, _| {
            let at = view.chosen_block()?.id.to_owned();
            let blocks = view.blocks();
            let block = blocks.iter().find(|block| *block.id == *at)?;
            Some(block.copied())
        })
    }

    fn drawn(&mut self, what: &'static str) -> bool {
        self.visual.debug_bounds(what).is_some()
    }

    /// Which steps stand open.
    fn open_steps(&mut self) -> Vec<bool> {
        self.view.read_with(self.visual, |view, _| {
            let blocks = view.blocks().into_iter();
            let open = blocks.filter_map(|block| block.step_open(view.turned.contains(&block.id)));
            open.collect()
        })
    }

    fn mode(&mut self) -> Mode {
        self.view
            .read_with(self.visual, |view, _| match &view.stage {
                Stage::Talking(live) => live.parts.tools.gate().expect("a gate").mode(),
                _ => panic!("no session"),
            })
    }

    fn thinking(&mut self) -> Thinking {
        self.view.read_with(self.visual, |view, _| view.thinking)
    }
}

#[gpui_kit::test]
fn the_arrows_go_from_block_to_block_and_escape_back_to_the_message(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_of_all();
    opened.strikes_with("r");
    assert_eq!(opened.at_block().as_deref(), Some("That was it."));
    assert!(opened.drawn("reader") && opened.drawn("read"));

    opened.strikes("up");
    assert_eq!(
        opened.at_block().as_deref(),
        Some("hay"),
        "nothing came back"
    );
    opened.strikes("k");
    assert_eq!(opened.at_block().as_deref(), Some("straw"));
    for block in ["Let me see.", "I look.", "What is here?", "What is here?"] {
        opened.strikes("up");
        assert_eq!(opened.at_block().as_deref(), Some(block));
    }
    opened.strikes("end");
    opened.strikes("down");
    assert_eq!(opened.at_block().as_deref(), Some("That was it."));
    opened.strikes("home");
    opened.strikes("j");
    assert_eq!(opened.at_block().as_deref(), Some("I look."));

    opened.strikes("x");
    assert_eq!(opened.typed(), "", "no letter types");
    opened.strikes("escape");
    assert!(opened.at_block().is_none() && !opened.drawn("reader"));
    opened.strikes("x");
    assert_eq!(opened.typed(), "x");
}

/// Whatever ends the reading, the next letter is the message's.
#[gpui_kit::test]
fn the_keys_go_on_to_the_message_however_the_reading_ends(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sized(1400., 900.);
    let ids = opened.wide(1);
    opened.talks_of_all();
    opened.writes("");
    opened.strikes_with("r");
    let bar = opened.visual.debug_bounds("reader").expect("the bar");
    // Its own key, pressed.
    let key = point(bar.right() - px(30.), bar.center().y);
    opened.clicks_at(key);
    assert!(opened.at_block().is_none());
    opened.visual.simulate_input("abc");
    assert_eq!(opened.typed(), "abc");

    opened.writes("");
    opened.strikes_with("r");
    let own = opened.shown();
    let other = ids.iter().find(|id| **id != own).expect("a second").clone();
    opened.opens(&other);
    opened.visual.simulate_input("xyz");
    assert_eq!(opened.typed(), "xyz");
}

/// A click into the conversation takes the keys from the field: ⇧⇥ and letters go where they went before. Gone on to
/// with ⇥, what lies there keeps ⇧⇥ for the way back.
#[gpui_kit::test]
fn after_a_click_into_the_conversation_the_keys_do_what_they_did(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.has_room();
    opened.view.update(opened.visual, |view, _| {
        view.stage = Stage::Talking(Box::new(live_in(Mode::Default)));
    });
    opened.talks_of_all();
    opened.writes("");
    let talk = point(px(600.), px(250.));
    opened.clicks_at(talk);
    let before = opened.mode();
    opened.strikes("shift-tab");
    let next = opened.mode();
    assert_ne!(next, before);
    opened.strikes("tab");
    opened.strikes("shift-tab");
    assert_eq!(opened.mode(), next, "back with the keys");

    // Nor once the keys went on by themselves, into the overview or to the reading.
    opened.clicks_at(talk);
    opened.turns_to(Tab::Todos);
    opened.turns_to(Tab::Todos);
    opened.strikes("shift-tab");
    assert_eq!(opened.mode(), next, "it leads back from there");
    opened.turns_to(Tab::Todos);
    opened.turns_to(Tab::Todos);
    opened.clicks_at(talk);
    opened.strikes_with("r");
    opened.strikes("shift-tab");
    assert_eq!(opened.mode(), next);
    opened.strikes("escape");

    opened.clicks_at(talk);
    opened.strikes("shift-h");
    opened.visual.simulate_input("ello");
    assert_eq!(opened.typed().to_lowercase(), "hello");

    // So does a sign that takes ⌥ on the owner's keyboard; elsewhere Alt writes nothing.
    opened.clicks_at(talk);
    opened.strikes("alt-l->@");
    let after = if cfg!(target_os = "macos") {
        "hello@"
    } else {
        "hello"
    };
    assert_eq!(opened.typed().to_lowercase(), after);
    opened.writes("hello");

    // The space bar goes on with the words begun, and begins none.
    opened.clicks_at(talk);
    opened.strikes("space");
    assert_eq!(opened.typed(), "hello ");
    opened.writes("");
    opened.clicks_at(talk);
    opened.strikes("space");
    assert_eq!(opened.typed(), "");
    opened.writes("hello");

    // A key held down since before is no letter.
    opened.clicks_at(talk);
    let y = gpui_kit::Keystroke {
        key_char: Some("y".into()),
        ..gpui_kit::Keystroke::parse("y").expect("a key")
    };
    opened.visual.simulate_event(gpui_kit::KeyDownEvent {
        keystroke: y,
        is_held: true,
        prefer_character_input: false,
    });
    opened.visual.run_until_parked();
    assert_eq!(opened.typed(), "hello");

    // What stands under a dialog hears nothing.
    opened.clicks_at(talk);
    opened.view.update(opened.visual, |view, cx| {
        view.quitting = true;
        cx.notify();
    });
    opened.strikes("x");
    let closes = |view: &mut super::GlutWindow, cx: &mut gpui_kit::Context<_>| view.close_side(cx);
    assert!(
        opened.view.update(opened.visual, closes),
        "nor does Glut quit under it"
    );
    opened
        .view
        .update(opened.visual, |view, _| view.quitting = false);
    assert_eq!(opened.typed(), "hello");

    // While a question stands its letters are its own, and none is the message's.
    let session = opened.shown();
    let mut answer = opened.asks_of(&session, "touch here");
    opened.clicks_at(talk);
    for key in ["x", "alt-l->@"] {
        opened.strikes(key);
        assert_eq!(opened.typed().to_lowercase(), "hello", "{key}");
    }
    opened.clicks_at(talk);
    opened.strikes("shift-tab");
    assert_eq!(opened.mode(), next, "nor does the mode change under it");
    assert!(answer.try_recv().is_err());
}

#[gpui_kit::test]
fn the_thinking_is_told_where_none_is_in_sight(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.strikes_with("t");
    assert_eq!(opened.thinking(), Thinking::Open);
    let told = opened.told();
    let title = crate::texts::t().thinking_open;
    assert!(told.contains(title), "{told}");
    opened.talks_of_all();
    opened.strikes_with("t");
    assert_eq!(opened.told(), "That was it.", "the thought itself shows it");
}

/// The bar over the conversation shows its keys whole, with their words only where they fit.
#[gpui_kit::test]
fn the_bar_of_the_reading_leaves_out_its_words_before_its_keys(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_of_all();
    for (width, words) in [(1600., true), (700., false), (LEAST.0, false)] {
        opened.sized(width, 760.);
        opened.strikes_with("r");
        let bar = opened.visual.debug_bounds("reader").expect("the bar");
        let copy = opened.visual.debug_bounds("reader-c").expect("the key");
        let end = opened.visual.debug_bounds("reader-end").expect("the end");
        assert!(bar.left() < copy.left() && copy.right() <= end.left());
        assert!(end.right() <= bar.right(), "{width}");
        assert_eq!(copy.size.width > px(40.), words, "{width}");
        opened.strikes("escape");
    }
}

#[gpui_kit::test]
fn a_block_unfolds_and_is_copied(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_of_all();
    opened.strikes_with("r");
    for _ in 0..2 {
        opened.strikes("up");
    }
    assert_eq!(opened.open_steps(), [false]);
    opened.strikes("enter");
    assert_eq!(opened.open_steps(), [true]);
    opened.strikes("c");
    let copied = opened.visual.read_from_clipboard();
    assert_eq!(
        copied.and_then(|item| item.text()).as_deref(),
        Some("straw")
    );
    opened.strikes("space");
    assert_eq!(opened.open_steps(), [false]);
    opened.strikes("home");
    opened.strikes(if cfg!(target_os = "macos") {
        "cmd-c"
    } else {
        "ctrl-c"
    });
    let copied = opened.visual.read_from_clipboard();
    let copied = copied.and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("What is here?"));
    assert!(opened.at_block().is_some(), "read on");
}

/// Whatever takes the keys ends the reading: the field, the search, another page.
#[gpui_kit::test]
fn the_reading_ends_with_the_keys(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_of_all();
    opened.strikes_with("r");
    opened.clicks("field");
    assert!(opened.at_block().is_none());

    opened.strikes_with("r");
    opened.strikes("/");
    assert!(opened.at_block().is_none() && opened.drawn("find"));
    opened.strikes("escape");

    opened.strikes_with("r");
    assert!(opened.at_block().is_some());
    opened
        .view
        .update(opened.visual, |view, cx| view.go_page(PageKind::Plans, cx));
    opened.visual.run_until_parked();
    assert!(opened.at_block().is_none());
    opened.strikes_with("r");
    assert!(
        opened.at_block().is_some(),
        "it leads back to the conversation"
    );
    opened.strikes_with("r");
    assert!(opened.at_block().is_none(), "and ends as it began");
}

#[gpui_kit::test]
fn a_question_leaves_the_keys_to_the_reading_until_it_ends(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_of_all();
    opened.strikes_with("r");
    let id = opened.shown();
    let mut answer = opened.asks_of(&id, "touch here");
    assert!(opened.at_block().is_some() && opened.drawn("ask-card"));

    // Read on as before: none of the keys answers, however long the card stands.
    settle();
    opened.read_the_card();
    for key in ["j", "enter", "y"] {
        opened.strikes(key);
    }
    assert!(opened.at_block().is_some() && answer.try_recv().is_err());
    opened.strikes("escape");
    opened.strikes("y");
    assert!(answer.try_recv().is_err(), "the card stands anew");
    settle();
    opened.read_the_card();
    opened.strikes("y");
    assert!(matches!(answer.try_recv(), Ok(Answer::Allow)));
}

#[gpui_kit::test]
fn every_step_and_every_thought_unfolds_at_once(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.talks_of_all();
    opened.strikes_with("u");
    assert_eq!(opened.open_steps(), [true]);
    opened.strikes_with("u");
    assert_eq!(opened.open_steps(), [false]);

    assert_eq!(opened.thinking(), Thinking::Folded);
    opened.strikes_with("t");
    assert_eq!(opened.thinking(), Thinking::Open);
    let home = opened
        .view
        .read_with(opened.visual, |view, _| view.home.clone());
    assert_eq!(Prefs::load(&home).thinking, Some(Thinking::Open));
    opened.strikes_with("t");
    assert_eq!(opened.thinking(), Thinking::Folded);
}

/// ⇧⇥ in the field, whatever stands in it, and in no other place.
#[gpui_kit::test]
fn the_next_mode_has_the_key_it_has_in_the_terminal(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.view.update(opened.visual, |view, _| {
        view.stage = Stage::Talking(Box::new(live_in(Mode::Default)));
    });
    let was = opened.mode();
    opened.writes("a thought");
    opened.strikes("shift-tab");
    assert_ne!(opened.mode(), was);
    assert_eq!(opened.typed(), "a thought");
    for _ in 0..3 {
        opened.strikes("shift-tab");
    }
    assert_eq!(opened.mode(), was);

    let id = opened.shown();
    opened.asks_of(&id, "touch here");
    opened.strikes("shift-tab");
    assert_eq!(opened.mode(), was, "a question has its own keys");
}

#[gpui_kit::test]
fn the_page_keys_scroll_the_conversation_from_the_field(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.live(|live| {
        for nth in 0..60 {
            live.talk.note(format!("straw {nth}"));
        }
    });
    opened.writes("");
    let first = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, _| view.history.first())
    };
    let at_end = first(&mut opened);
    opened.strikes("pageup");
    assert!(first(&mut opened) < at_end);
    opened.strikes("home");
    assert_eq!(first(&mut opened), Some(0));
    opened.strikes("end");
    assert_eq!(first(&mut opened), at_end);

    opened.writes("some words");
    opened.strikes("home");
    assert_eq!(first(&mut opened), at_end, "it is the text's own");
    opened.strikes("pageup");
    assert!(first(&mut opened) < at_end);
}

#[gpui_kit::test]
fn a_tab_of_the_overview_comes_and_goes_by_its_key(cx: &mut TestAppContext) {
    let home = scratch("blocks-tabs");
    let mut opened = Opened::talking(cx);
    opened.sized(1600., 900.);
    opened.visual.update(|window, cx| {
        look::start(home, cx);
        look::fit(window.viewport_size(), cx);
    });
    let keys = |nth: usize| {
        if cfg!(target_os = "macos") {
            format!("cmd-alt-{nth}")
        } else {
            format!("ctrl-alt-{nth}")
        }
    };
    let tab = |opened: &mut Opened| {
        opened.view.read_with(opened.visual, |view, cx| {
            (view.overview_stands(cx) != super::overview::Stands::Not)
                .then(|| look::now(cx).overview_tab)
        })
    };
    opened.visual.simulate_keystrokes(&keys(4));
    opened.visual.run_until_parked();
    assert_eq!(tab(&mut opened), Some(Tab::Gate));
    opened.visual.simulate_keystrokes(&keys(5));
    opened.visual.run_until_parked();
    assert_eq!(tab(&mut opened), Some(Tab::Usage));
    // Once more goes into it, and from there it folds: the keys are the message's again.
    let within = |opened: &mut Opened| {
        opened.view.update_in(opened.visual, |view, window, cx| {
            view.overview.focus.contains_focused(window, cx)
        })
    };
    assert!(!within(&mut opened));
    opened.visual.simulate_keystrokes(&keys(5));
    opened.visual.run_until_parked();
    assert_eq!(tab(&mut opened), Some(Tab::Usage));
    assert!(within(&mut opened));
    opened.visual.simulate_keystrokes(&keys(5));
    opened.visual.run_until_parked();
    assert_eq!(tab(&mut opened), None);
    opened.writes("");
    opened.visual.simulate_input("on");
    assert_eq!(opened.typed(), "on");
}

/// ⌘/ shows the keys and leads back to the page it was pressed on.
#[gpui_kit::test]
fn the_keys_are_shown_and_left_by_one_key(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let page = |opened: &mut Opened| opened.view.read_with(opened.visual, |view, _| view.page);
    opened
        .view
        .update(opened.visual, |view, cx| view.go_page(PageKind::Plans, cx));
    let key = if cfg!(target_os = "macos") {
        "cmd-/"
    } else {
        "ctrl-/"
    };
    opened.strikes(key);
    assert_eq!(page(&mut opened), PageKind::Settings);
    opened.strikes(key);
    assert_eq!(page(&mut opened), PageKind::Plans);
}
