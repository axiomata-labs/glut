//! A file beside the conversation, in a real window of GPUI's: opened by its step's path and by a link, read again as it
//! changes, closed again, and never one outside the session's folders.

use std::time::Duration;

use glut::Event;
use glut::permissions::Answer;
use glut_app::prefs;
use gpui_kit::{App, KeyDownEvent, Keystroke, Modifiers, TestAppContext, point, px, size};

use super::PageKind;
use super::card_tests::{LOOKS, Opened, settle};
use super::file::NAMES_WAIT;
use super::overview::{Stands, TODOS_EVERY};
use super::overview_tests::{Work, opened};
use crate::editors::tests::runnable;
use crate::overview::Tab;
use crate::texts::t;

const CODE: &str = "fn one() {}\nfn two() {}\nfn three() {}\n";

/// A window with room for both, whose session has `src/a.rs`.
fn with_code<'a>(name: &str, cx: &'a mut TestAppContext) -> (Opened<'a>, Work) {
    let (opened, work) = opened(name, None, cx);
    work.writes("src/a.rs", CODE);
    (opened, work)
}

impl Opened<'_> {
    fn follows(&mut self, address: &str) {
        self.view.update(self.visual, |view, cx| {
            let own = view.own_id().expect("a session");
            view.follow_link(&own, address, cx);
        });
        self.visual.run_until_parked();
    }

    /// The path of the file that is shown, and the lines that are meant.
    fn file_shown(&mut self) -> Option<(String, Option<(u32, u32)>)> {
        self.view.read_with(self.visual, |view, _| {
            let open = view.overview.file.as_ref()?;
            Some((open.read.page.path.clone(), open.read.lines))
        })
    }

    fn edits_a_file(&mut self) -> bool {
        self.view
            .read_with(self.visual, |view, _| view.out.holds_a_file())
    }

    fn overview_stands(&mut self) -> Stands {
        self.view
            .read_with(self.visual, |view, cx| view.overview_stands(cx))
    }
}

#[gpui_kit::test]
fn a_steps_path_shows_its_file_and_a_press_on_it_unfolds_nothing(cx: &mut TestAppContext) {
    let (mut opened, _work) = with_code("file-step", cx);
    opened.live(|live| {
        let reads = r#"{"path":"src/a.rs","offset":2,"limit":1}"#;
        live.talk
            .event(&Event::tool_call(1, "r1", "read_file", reads));
    });
    opened.view.update(opened.visual, |_, cx| cx.notify());
    opened.visual.run_until_parked();
    assert_eq!(opened.overview_stands(), Stands::Not);
    opened.clicks("step-file");
    let shown = opened.file_shown().expect("it is open");
    assert_eq!(shown, ("src/a.rs".to_owned(), Some((2, 2))));
    assert_eq!(opened.overview_stands(), Stands::Beside);
    assert!(opened.visual.debug_bounds("file").is_some());
    // The overview was folded away, and is again.
    opened.strikes_keys("escape");
    assert_eq!(opened.file_shown(), None);
    assert_eq!(opened.overview_stands(), Stands::Not);
    // While Glut asks something Escape is its answer, and the file stays.
    opened.clicks("step-file");
    let mut answer = opened.ask("cargo test");
    settle();
    opened.strikes_keys("escape");
    assert_eq!(answer.try_recv().ok(), Some(Answer::Deny));
    assert!(opened.file_shown().is_some());
}

#[gpui_kit::test]
fn a_link_opens_a_file_of_the_project_alone(cx: &mut TestAppContext) {
    let (mut opened, work) = with_code("file-link", cx);
    std::fs::write(work.project.join("../secret.txt"), "no").expect("written");
    for away in ["../secret.txt", "/etc/hosts", "src/none.rs"] {
        opened.follows(away);
        assert_eq!(opened.file_shown(), None, "{away}");
    }
    opened.follows("src/a.rs#L3");
    assert_eq!(opened.file_shown(), Some(("src/a.rs".into(), Some((3, 3)))));
    // Another one takes its place, and what the overview showed is there again after both.
    opened.turns_to(Tab::Usage);
    assert_eq!(opened.file_shown(), None, "a tab goes before it");
    work.writes("b.md", "# b\n");
    opened.follows("src/a.rs");
    opened.follows("./b.md");
    assert_eq!(opened.file_shown(), Some(("b.md".into(), None)));
    opened.clicks("file-close");
    assert_eq!(opened.file_shown(), None);
    assert_eq!(opened.overview_stands(), Stands::Beside);
}

#[gpui_kit::test]
fn what_changes_in_the_file_shows_and_what_goes_is_told(cx: &mut TestAppContext) {
    let (mut opened, work) = with_code("file-change", cx);
    opened.follows("src/a.rs:3");
    work.writes("src/a.rs", "fn one() {}\n");
    let looks = |opened: &mut Opened<'_>| {
        opened.visual.executor().advance_clock(TODOS_EVERY);
        opened.visual.run_until_parked();
    };
    looks(&mut opened);
    assert_eq!(opened.file_shown(), Some(("src/a.rs".into(), None)));
    std::fs::remove_file(work.project.join("src/a.rs")).expect("gone");
    looks(&mut opened);
    let (rows, fault) = opened.view.read_with(opened.visual, |view, _| {
        let open = view.overview.file.as_ref().expect("still there");
        (open.read.text.lines().count(), open.fault.is_some())
    });
    assert_eq!((rows, fault), (1, true));
}

#[gpui_kit::test]
fn in_a_narrow_window_it_covers_the_conversation_and_gives_it_back(cx: &mut TestAppContext) {
    let (mut opened, _work) = with_code("file-narrow", cx);
    opened.visual.simulate_resize(size(px(700.), px(620.)));
    opened.visual.run_until_parked();
    opened.follows("src/a.rs");
    assert_eq!(opened.overview_stands(), Stands::Over);
    assert!(opened.visual.debug_bounds("file").is_some());
    opened.strikes_keys("escape");
    assert_eq!(opened.overview_stands(), Stands::Not);
    // Out of the overview, which covers the conversation too, it comes in its place and leaves it there.
    opened.turns_to(Tab::Agents);
    assert_eq!(opened.overview_stands(), Stands::Over);
    opened.follows("src/a.rs");
    assert!(opened.file_shown().is_some());
    assert_eq!(opened.overview_stands(), Stands::Over);
    opened.strikes_keys("escape");
    assert_eq!(opened.file_shown(), None);
    assert_eq!(opened.overview_stands(), Stands::Over);
    opened.strikes_keys("escape");
    assert_eq!(opened.overview_stands(), Stands::Not);
    // The next word is the message's again.
    opened.visual.simulate_input("go on");
    assert_eq!(opened.typed(), "go on");
}

#[gpui_kit::test]
fn the_owners_editor_opens_it_at_the_line_that_is_meant(cx: &mut TestAppContext) {
    let (mut opened, work) = with_code("file-editor", cx);
    let home = opened.home_of();
    let path = home.join("code");
    let said = home.join("said");
    runnable(&path, &format!("echo \"$@\" > '{}'", said.display()));
    prefs::set_editor(&home, &format!("{} {{file}}:{{line}}", path.display())).expect("kept");
    opened.follows("src/a.rs:2");
    let file = work.project.join("src/a.rs");
    // What became a link out of the project since is not handed on.
    #[cfg(unix)]
    {
        std::fs::remove_file(&file).expect("gone");
        std::os::unix::fs::symlink("/etc/hosts", &file).expect("a link");
        opened.clicks("file-editor");
        assert!(!opened.edits_a_file());
        std::fs::remove_file(&file).expect("gone");
        work.writes("src/a.rs", CODE);
    }
    let started = || {
        for _ in 0..LOOKS {
            if std::fs::read_to_string(&said).is_ok_and(|said| !said.is_empty()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let text = std::fs::read_to_string(&said).expect("it was started");
        std::fs::remove_file(&said).expect("read");
        text
    };
    opened.clicks("file-editor");
    assert!(file.exists() && opened.edits_a_file());
    let first = started();
    assert!(first.contains("a.rs:2"), "{first}");
    // A line that was pressed since is where the owner is, and ⏎ on it does the same.
    let text = opened.visual.debug_bounds("file-text").expect("drawn");
    let row = text.origin + point(text.size.width / 2., px(6.));
    opened.visual.simulate_click(row, Modifiers::none());
    opened.visual.run_until_parked();
    opened.strikes_keys("enter");
    let second = started();
    assert!(second.contains("a.rs:1"), "{second}");
}

#[gpui_kit::test]
fn code_that_names_a_file_leads_to_it(cx: &mut TestAppContext) {
    let (mut opened, work) = with_code("file-code", cx);
    let named = opened.live(|live| {
        live.talk.event(&Event::AssistantText {
            turn: 1,
            text: "See `src/a.rs:2` and `src/gone.rs`, run `cargo test`.".into(),
        });
        std::sync::Arc::clone(&live.named)
    });
    // Drawn once, and then looked up.
    opened.view.update(opened.visual, |_, cx| cx.notify());
    opened.visual.run_until_parked();
    opened.visual.executor().advance_clock(NAMES_WAIT);
    opened.visual.run_until_parked();
    assert!(named.leads("src/a.rs:2") && !named.leads("src/gone.rs"));
    assert!(!named.leads("cargo test"));
    opened.follows("src/a.rs:2");
    assert_eq!(
        opened.file_shown(),
        Some(("src/a.rs".to_owned(), Some((2, 2))))
    );
    drop(work);
}

#[gpui_kit::test]
fn the_search_looks_through_the_file_that_has_the_keys(cx: &mut TestAppContext) {
    let (mut opened, work) = with_code("file-seek", cx);
    let at = |opened: &mut Opened<'_>| {
        opened.view.read_with(opened.visual, |view, _| {
            let seek = view.overview.file.as_ref()?.seek.as_ref()?;
            Some((seek.at, seek.places.len()))
        })
    };
    opened.follows("src/a.rs");
    // The message has the keys: the conversation is searched.
    opened.view.update(opened.visual, |view, cx| view.find(cx));
    opened.visual.run_until_parked();
    assert!(
        opened
            .view
            .read_with(opened.visual, |view, _| view.finding.is_some())
    );
    opened.strikes_keys("escape");
    assert_eq!(at(&mut opened), None);
    // The key over the file, and then its own.
    opened.clicks("file-find");
    opened.visual.simulate_input("FN");
    opened.visual.run_until_parked();
    assert_eq!(at(&mut opened), Some((0, 3)));
    opened.enter();
    assert_eq!(at(&mut opened), Some((1, 3)));
    opened.strikes_keys("down");
    assert_eq!(at(&mut opened), Some((2, 3)));
    opened.enter();
    assert_eq!(at(&mut opened), Some((0, 3)), "round and round");
    opened.strikes("shift-enter");
    assert_eq!(at(&mut opened), Some((2, 3)));
    // What an agent writes above it moves the place, not the owner from it.
    work.writes("src/a.rs", &format!("fn zero() {{}}\n{CODE}"));
    opened.visual.executor().advance_clock(TODOS_EVERY);
    opened.visual.run_until_parked();
    assert_eq!(at(&mut opened), Some((3, 4)));
    // While Glut asks something, what is typed there answers nothing.
    let mut answer = opened.ask("cargo test");
    settle();
    opened.visual.simulate_input("y");
    opened.visual.run_until_parked();
    assert!(answer.try_recv().is_err());
    // Held down, Escape closes the search and not the file behind it.
    let escape = |opened: &mut Opened<'_>, is_held| {
        opened.visual.simulate_event(KeyDownEvent {
            keystroke: Keystroke::parse("escape").expect("a key"),
            is_held,
            prefer_character_input: false,
        });
        opened.visual.run_until_parked();
    };
    for is_held in [false, true, true] {
        escape(&mut opened, is_held);
        assert_eq!(at(&mut opened), None);
        assert!(opened.file_shown().is_some(), "the file stays");
    }
}

#[gpui_kit::test]
fn a_question_takes_the_keys_from_a_search_that_is_out_of_sight(cx: &mut TestAppContext) {
    let (mut opened, _work) = with_code("file-seek-narrow", cx);
    opened.visual.simulate_resize(size(px(700.), px(620.)));
    opened.visual.run_until_parked();
    opened.follows("src/a.rs");
    // On another page the conversation is what is searched.
    opened.view.update(opened.visual, |view, cx| {
        view.turn_to(PageKind::Changes, cx);
        view.find(cx);
    });
    opened.visual.run_until_parked();
    let seeks = |opened: &mut Opened<'_>| {
        opened.view.read_with(opened.visual, |view, _| {
            view.overview
                .file
                .as_ref()
                .is_some_and(|open| open.seek.is_some())
        })
    };
    assert!(!seeks(&mut opened));
    opened.strikes_keys("escape");
    opened.follows("src/a.rs");
    opened.clicks("file-find");
    opened.visual.simulate_input("fn");
    assert!(seeks(&mut opened));
    // The file covers the conversation until a question comes: then its card is what is seen, and hears the keys.
    let mut answer = opened.ask("cargo test");
    assert_eq!(opened.overview_stands(), Stands::Not);
    opened.visual.run_until_parked();
    settle();
    opened.strikes_keys("y");
    assert!(answer.try_recv().is_ok());
}

/// Each is made once and stands on: after `/language` it would else ask in the one before.
#[gpui_kit::test]
fn every_field_that_stands_takes_the_words_of_the_language_read_now(cx: &mut TestAppContext) {
    let (mut opened, _work) = with_code("file-named", cx);
    // The conversation's search first: once a file is open, the file has the keys.
    opened.view.update(opened.visual, |view, cx| {
        view.stand_arena(cx);
        view.new_plan(None, cx);
        view.find(cx);
    });
    opened.visual.run_until_parked();
    opened.follows("src/a.rs");
    opened.view.update(opened.visual, |view, cx| view.seek(cx));
    opened.visual.run_until_parked();
    let view = opened.view.clone();
    let hints = |cx: &mut App| {
        view.update(cx, |view, cx| {
            (view.lines_that_stand(cx), view.areas_that_stand())
        })
    };
    let (lines, areas) = opened.visual.update(|window, cx| {
        let (lines, areas) = hints(cx);
        // The language is every test's: the fields are given other words instead.
        for (field, _) in &lines {
            field.update(cx, |field, cx| field.set_placeholder("alt", window, cx));
        }
        for (field, _) in &areas {
            field.update(cx, |field, cx| field.set_placeholder("alt", window, cx));
        }
        (lines, areas)
    });
    view.update(opened.visual, |view, cx| {
        view.speak(glut::lang::current(), cx).expect("kept");
    });
    opened.visual.run_until_parked();
    let asked: Vec<_> = opened.visual.update(|_, cx| {
        let lines = lines.iter().map(|(field, words)| {
            let asks = field.read(cx).presentation().placeholder().to_string();
            (asks, *words)
        });
        let areas = areas.iter().map(|(field, words)| {
            let asks = field.read(cx).presentation().placeholder().to_string();
            (asks, *words)
        });
        lines.chain(areas).collect()
    });
    for (asks, words) in &asked {
        assert_eq!(asks, words);
    }
    let texts = t();
    let stand = [
        texts.todo_new,
        texts.sessions_search,
        texts.find_title,
        texts.file_find,
        texts.placeholder,
        texts.arena_task_hint,
        texts.plan_task_hint,
    ];
    let words: Vec<_> = asked.iter().map(|(_, words)| *words).collect();
    assert_eq!(words, stand);
}
