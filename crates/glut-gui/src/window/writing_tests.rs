//! The message in the owner's own editor, in a real window of GPUI's: the editors here are little scripts, so nothing
//! of the owner's opens.

use std::os::unix::fs::PermissionsExt as _;
use std::time::Duration;

use glut_app::prefs;
use gpui_kit::{Focusable as _, TestAppContext, point, px};

use super::PageKind;
use super::card_tests::Opened;
use super::writing::LOOK;
use crate::panel::Asked;
use crate::settings::AskedWriting;

const WRITE: &str = if cfg!(target_os = "macos") {
    "cmd-shift-e"
} else {
    "alt-e"
};

/// Shell lines that wait for `go`, for a minute at most: a test that ends without it leaves no process behind.
fn waits_for(go: &std::path::Path) -> String {
    format!(
        "n=0\nwhile [ ! -e '{}' ]; do [ $n -lt 3000 ] || exit 1; n=$((n+1)); sleep 0.02; done",
        go.display()
    )
}

impl Opened<'_> {
    /// The owner's editor has a window of its own and `does` that with the file, `$2`, once `go` lies in the home.
    fn edits_with(&mut self, does: &str) {
        let home = self.home_of();
        let go = home.join("go");
        let path = home.join("code");
        let waits = waits_for(&go);
        std::fs::write(&path, format!("#!/bin/sh\n{waits}\n{does}\n")).expect("written");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).expect("runs");
        prefs::set_editor(&home, &path.display().to_string()).expect("kept");
    }

    /// The owner closes the editor; the window hears of it.
    fn closes_editor(&mut self) {
        std::fs::write(self.home_of().join("go"), "").expect("written");
        for _ in 0..500 {
            std::thread::sleep(Duration::from_millis(10));
            self.visual.executor().advance_clock(LOOK);
            self.visual.run_until_parked();
            if !self.view.read_with(self.visual, |view, _| view.out.looks()) {
                return;
            }
        }
        panic!("the editor never ends");
    }

    /// `given` is out in an editor that has saved `text` and is open still.
    fn saves_and_waits(&mut self, given: &str, text: &str) {
        let home = self.home_of();
        let (path, saved, go) = (home.join("code"), home.join("saved"), home.join("go"));
        let waits = waits_for(&go);
        let saves = format!("echo '{text}' > \"$2\"; touch '{}'", saved.display());
        std::fs::write(&path, format!("#!/bin/sh\n{saves}\n{waits}\n")).expect("written");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).expect("runs");
        prefs::set_editor(&home, &path.display().to_string()).expect("kept");
        self.writes(given);
        self.strikes(WRITE);
        for _ in 0..500 {
            if saved.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("nothing saved");
    }

    /// The owner saves `text` in the file of the one message there is; the window looks a while later.
    fn saves_late(&mut self, text: &str) {
        let file = self.first_page();
        std::fs::write(file, text).expect("saved");
        self.looks_a_while();
    }

    fn first_page(&mut self) -> std::path::PathBuf {
        let dir = self.home_of().join(".glut/tmp");
        let mut files = std::fs::read_dir(dir).expect("the folder").flatten();
        files.next().expect("the message").path()
    }

    fn looks_a_while(&mut self) {
        for _ in 0..12 {
            self.visual.executor().advance_clock(LOOK);
            self.visual.run_until_parked();
        }
    }

    fn is_out(&mut self) -> bool {
        self.visual.debug_bounds("written-out").is_some()
    }

    /// The files the messages stand in.
    fn pages(&mut self) -> usize {
        let dir = self.home_of().join(".glut/tmp");
        std::fs::read_dir(dir).map_or(0, Iterator::count)
    }
}

#[gpui_kit::test]
fn a_message_goes_to_the_editor_and_comes_back_into_the_field(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.edits_with("echo 'and more' >> \"$2\"");
    opened.writes("fix the test\n");
    opened.strikes(WRITE);
    assert!(opened.is_out());
    assert_eq!(opened.pages(), 1);
    assert_eq!(
        opened.typed(),
        "fix the test\n",
        "it stands here all the while"
    );
    // It is the owner's word like any in the field: Glut does not quit over it.
    let quits = opened
        .view
        .update(opened.visual, |view, cx| view.may_quit(cx));
    assert!(!quits);
    opened
        .view
        .update(opened.visual, |view, cx| view.quit_answer(false, cx));
    opened.closes_editor();
    assert_eq!(opened.typed(), "fix the test\nand more");
    assert!(!opened.is_out() && opened.pages() == 0);
    // The cursor stands at the end, and one step back brings what stood there before.
    opened.visual.simulate_input("!");
    assert_eq!(opened.typed(), "fix the test\nand more!");
}

/// Out a second time, the message is the second editor's: what the first one saves by then is told, and is no message.
#[gpui_kit::test]
fn of_two_editors_with_the_same_message_the_last_one_brings_it_back(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.edits_with(":");
    opened.writes("before");
    opened.strikes(WRITE);
    let first = opened.first_page();
    opened.closes_editor();
    std::fs::remove_file(opened.home_of().join("go")).expect("open again");
    opened.edits_with("echo second > \"$2\"");
    opened.strikes(WRITE);
    std::fs::write(&first, "first").expect("saved");
    opened.looks_a_while();
    assert_eq!(opened.typed(), "before");
    let name = first.file_name().expect("a name").to_string_lossy();
    assert!(opened.told().contains(&*name), "{}", opened.told());
    opened.closes_editor();
    assert_eq!(opened.typed(), "second");
}

#[gpui_kit::test]
fn a_terminal_that_keeps_the_editor_waiting_is_named(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.edits_with(":");
    opened.writes("before");
    opened.strikes(WRITE);
    let mut says = |unbegun| {
        opened
            .view
            .update(opened.visual, |view, _| view.out.says_with(unbegun))
    };
    assert!(!says(None).contains("kitty"));
    assert!(says(Some("kitty")).contains("kitty"));
    opened.closes_editor();
}

#[gpui_kit::test]
fn who_goes_on_here_with_nothing_saved_there_writes_in_the_field(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.edits_with(":");
    opened.writes("before");
    opened.strikes(WRITE);
    let notice = opened.visual.debug_bounds("written-out").expect("out");
    opened.clicks_at(point(notice.right() - px(40.), notice.center().y));
    assert!(!opened.is_out());
    opened.visual.simulate_input("!");
    assert_eq!(opened.typed(), "before!");
    opened.closes_editor();
}

#[gpui_kit::test]
fn what_was_written_here_meanwhile_stays(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.edits_with("echo 'from there' > \"$2\"");
    opened.writes("before");
    opened.strikes(WRITE);
    opened.writes("written here");
    opened.closes_editor();
    assert_eq!(opened.typed(), "from there\nwritten here");
}

#[gpui_kit::test]
fn a_message_nobody_changed_does_not_come_twice(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.edits_with(":");
    opened.writes("before");
    opened.strikes(WRITE);
    // Sent from here, the editor still open.
    opened.writes("");
    opened.closes_editor();
    assert_eq!(opened.typed(), "");
}

/// A program that handed the file to another and returned: what the owner saves there comes all the same, as long as
/// the message stands here as it went out; after that they hear where it is.
#[gpui_kit::test]
fn what_is_saved_once_the_program_returned_is_the_message_too(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.edits_with(":");
    opened.writes("before");
    opened.strikes(WRITE);
    opened.closes_editor();
    assert!(!opened.is_out());
    for text in ["saved late", "saved late, twice"] {
        opened.saves_late(text);
        assert_eq!(opened.typed(), text);
    }
    opened.writes("written on");
    opened.saves_late("saved too late");
    assert_eq!(opened.typed(), "written on");
    assert!(opened.told().contains(".glut/tmp/message-"));
    assert_eq!(opened.pages(), 1);
}

#[gpui_kit::test]
fn glut_asks_before_it_quits_with_nothing_but_a_message_out(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.edits_with(":");
    opened.writes("");
    opened.strikes(WRITE);
    let quits = opened
        .view
        .update(opened.visual, |view, cx| view.may_quit(cx));
    assert!(!quits);
    opened
        .view
        .update(opened.visual, |view, cx| view.quit_answer(false, cx));
    opened.closes_editor();
}

/// The session that alone is in sight ends: its field goes on to the next one, with what the owner saved.
#[gpui_kit::test]
fn a_session_that_ends_leaves_the_field_what_was_saved_of_its_message(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.saves_and_waits("before", "a long text");
    opened.ask_window(Asked::Close(ids[0].clone()));
    opened
        .view
        .update(opened.visual, |view, cx| view.close_answer(true, cx));
    opened.visual.run_until_parked();
    assert!(!opened.runs(&ids[0]) && !opened.is_out());
    assert_eq!(opened.typed(), "a long text");
    let waits = |view: &super::GlutWindow| view.out.holds_words();
    assert!(!opened.view.read_with(opened.visual, |view, _| waits(view)));
    opened.closes_editor();
    assert_eq!(opened.typed(), "a long text");
}

/// What was written on in the draft of a session out of sight stays, and its editor's end is not told in another.
#[gpui_kit::test]
fn a_neighbours_draft_keeps_what_was_written_on_in_it(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.edits_with("echo 'from there' > \"$2\"; exit 129");
    opened.writes("before");
    opened.strikes(WRITE);
    opened.writes("written here");
    opened.brings(&ids[1]);
    opened.closes_editor();
    assert!(!opened.told().contains("129"), "{}", opened.told());
    opened.brings(&ids[0]);
    assert_eq!(opened.typed(), "from there\nwritten here");
}

#[gpui_kit::test]
fn an_editor_that_fails_leaves_the_message_as_it_was(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.edits_with("exit 3");
    opened.writes("before");
    opened.strikes(WRITE);
    opened.closes_editor();
    assert_eq!(opened.typed(), "before");
    assert!(opened.told().contains('3'), "{}", opened.told());
    assert!(!opened.is_out() && opened.pages() == 0);
}

#[gpui_kit::test]
fn what_was_saved_comes_back_from_an_editor_that_ended_badly(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.edits_with("echo saved > \"$2\"; exit 129");
    opened.writes("before");
    opened.strikes(WRITE);
    opened.closes_editor();
    assert_eq!(opened.typed(), "saved");
    assert!(opened.told().contains("129"), "{}", opened.told());
    assert_eq!(opened.pages(), 0);
}

#[gpui_kit::test]
fn the_owner_may_go_on_here_and_what_the_editor_says_is_not_taken(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.edits_with("echo late > \"$2\"");
    opened.writes("before");
    opened.strikes(WRITE);
    // Once more says that it is out, and starts no second one.
    opened.strikes(WRITE);
    assert_eq!(opened.pages(), 1);
    opened
        .view
        .update(opened.visual, |view, cx| view.let_editor_go(cx));
    opened.visual.run_until_parked();
    assert!(!opened.is_out());
    assert_eq!(opened.pages(), 1, "the editor has it open");
    opened.closes_editor();
    // Saved once more after the owner went on here: not between their words, and not lost.
    assert_eq!((opened.typed().as_str(), opened.pages()), ("before", 1));
    assert!(opened.told().contains(".glut/tmp/message-"));
}

#[gpui_kit::test]
fn who_goes_on_here_has_what_they_saved_there(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.saves_and_waits("before", "a long text");
    opened
        .view
        .update(opened.visual, |view, cx| view.let_editor_go(cx));
    opened.visual.run_until_parked();
    assert_eq!(opened.typed(), "a long text");
    opened.closes_editor();
    assert_eq!(
        (opened.typed().as_str(), opened.pages()),
        ("a long text", 0)
    );
}

/// An editor that saves by itself, long after its program returned, is heard while the owner writes something else.
#[gpui_kit::test]
fn what_is_saved_late_takes_no_keys_and_finds_its_session(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.has_room();
    let ids = opened.wide(1);
    opened.edits_with(":");
    opened.writes("before");
    opened.strikes(WRITE);
    opened.closes_editor();
    opened.sends_todo_words("buy ");
    opened.saves_late("saved late");
    opened.visual.simulate_input("milk");
    let todo = opened
        .view
        .read_with(opened.visual, |view, cx| view.todo_begun(cx));
    assert_eq!(todo, "buy milk");
    assert_eq!(opened.typed(), "saved late");
    // Nor from anything else that has them, though it is no field.
    let holds = |opened: &mut Opened<'_>| {
        opened.view.update_in(opened.visual, |view, window, cx| {
            view.input.focus_handle(cx).is_focused(window)
        })
    };
    opened.view.update_in(opened.visual, |view, window, cx| {
        view.overview.focus.focus(window, cx);
    });
    opened.saves_late("saved late, again");
    assert_eq!(opened.typed(), "saved late, again");
    assert!(!holds(&mut opened));

    // Another session has the window: the draft is replaced all the same, as often as it is saved.
    opened.splits("").expect("beside it");
    assert_eq!(opened.shown(), ids[1]);
    assert_eq!(opened.typed(), "");
    for text in ["saved later", "saved last"] {
        opened.saves_late(text);
        assert_eq!(opened.typed(), "");
        opened.brings(&ids[0]);
        assert_eq!(opened.typed(), text);
        opened.brings(&ids[1]);
    }
}

#[gpui_kit::test]
fn a_message_that_comes_back_takes_the_keys_from_nothing_else(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let has_keys = |opened: &mut Opened<'_>| {
        opened.view.update_in(opened.visual, |view, window, cx| {
            view.input.focus_handle(cx).is_focused(window)
        })
    };
    opened.edits_with("echo changed > \"$2\"");
    opened.has_room();
    let find = if cfg!(target_os = "macos") {
        "cmd-f"
    } else {
        "ctrl-f"
    };
    // Nor from words begun elsewhere.
    opened.writes("early");
    opened.strikes(WRITE);
    opened.sends_todo_words("buy ");
    opened.closes_editor();
    assert_eq!(opened.typed(), "changed");
    assert!(!has_keys(&mut opened), "the to-do has them");

    std::fs::remove_file(opened.home_of().join("go")).expect("open again");
    opened.edits_with("echo changed > \"$2\"");
    opened.writes("before");
    opened.strikes(WRITE);
    opened.strikes(find);
    opened.closes_editor();
    assert_eq!(opened.typed(), "changed");
    assert!(!has_keys(&mut opened), "the search has them");
    opened.strikes("escape");

    // On another page what is typed on is no message.
    std::fs::remove_file(opened.home_of().join("go")).expect("open again");
    opened.edits_with("echo again > \"$2\"");
    opened.strikes(WRITE);
    opened.view.update_in(opened.visual, |view, window, cx| {
        view.page = PageKind::Settings;
        view.focus.focus(window, cx);
    });
    opened.closes_editor();
    assert_eq!(opened.typed(), "again");
    assert!(!has_keys(&mut opened));
}

#[gpui_kit::test]
fn from_another_page_it_goes_out_at_once_and_another_sessions_is_named(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.edits_with(":");
    opened.writes("before");
    opened.view.update(opened.visual, |view, cx| {
        view.page = PageKind::Settings;
        cx.notify();
    });
    opened.strikes(WRITE);
    assert!(opened.is_out() && opened.pages() == 1);
    opened.brings(&ids[1]);
    opened.strikes(WRITE);
    assert_eq!(opened.pages(), 1, "one at a time");
    opened.closes_editor();
}

#[gpui_kit::test]
fn the_message_belongs_to_the_session_it_was_begun_for(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.edits_with("echo changed > \"$2\"");
    opened.writes("for zero");
    opened.strikes(WRITE);
    opened.brings(&ids[1]);
    assert_eq!(opened.typed(), "");
    assert!(!opened.is_out(), "it is said where it belongs");
    opened.closes_editor();
    assert_eq!(opened.typed(), "");
    opened.brings(&ids[0]);
    assert_eq!(opened.typed(), "changed");

    // Its session ended meanwhile: asked first, then the words are let go with it.
    std::fs::remove_file(opened.home_of().join("go")).expect("open again");
    opened.strikes(WRITE);
    opened.brings(&ids[1]);
    opened.ask_window(Asked::Close(ids[0].clone()));
    assert!(opened.runs(&ids[0]), "asked first");
    opened
        .view
        .update(opened.visual, |view, cx| view.close_answer(true, cx));
    opened.visual.run_until_parked();
    assert!(!opened.runs(&ids[0]));
    opened.closes_editor();
    assert_eq!(opened.typed(), "");
}

#[gpui_kit::test]
fn the_editor_is_picked_in_the_settings_and_by_its_command(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("/editor hx {file}:{line}");
    let home = opened.home_of();
    let kept = |home: &std::path::Path| {
        let prefs = prefs::Prefs::load(home);
        (prefs.editor, prefs.terminal)
    };
    assert_eq!(kept(&home).0.as_deref(), Some("hx {file}:{line}"));
    assert!(opened.told().contains("hx"));
    opened.view.update(opened.visual, |view, cx| {
        assert_eq!(view.settings.read(cx).editor(), Some("hx {file}:{line}"));
        let template = "nvim +{line} {file}";
        view.asked_of_writing(&AskedWriting::Editor(template.into()), cx);
        view.asked_of_writing(&AskedWriting::Terminal("Terminal"), cx);
        assert_eq!(view.settings.read(cx).editor(), Some(template));
    });
    let both = (
        Some("nvim +{line} {file}".to_owned()),
        Some("Terminal".to_owned()),
    );
    assert_eq!(kept(&home), both);
}
