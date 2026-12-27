//! The Changes page and going back, in a real window of GPUI's, over a folder with snapshots of its own.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use glut::Message;
use glut::images::Image;
use glut::paths::Real as _;
use glut::snapshot::Snapshots;
use glut_app::store::{Mark, Session};
use gpui_kit::{Focusable as _, Modifiers, TestAppContext, px};

use super::card_tests::{Opened, settle};
use super::commands::Question;
use super::{PageKind, Stage};
use crate::changes::{Of, State};
use crate::live::Work;
use crate::talk::Talk;
use crate::texts::t;

/// The run whose snapshot is the folder as it was before.
const RUN: &str = "run-one";
const ASKED: &str = "Fix both lines";
/// The row of its one step beside the page.
const STEP_ROW: &str = "shelf-row:changed-step-run-one-1";

/// A folder of a test's own, and Glut's home beside it; both go with it.
struct Folder {
    root: PathBuf,
}

impl Folder {
    fn new() -> Self {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let nth = MADE.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("glut-gui-changes-{}-{nth}", std::process::id()));
        glut::own::goes_with_the_test(&root);
        for part in ["project", "home"] {
            std::fs::create_dir_all(root.join(part)).expect("a folder");
        }
        Self {
            root: root.real().expect("a real folder"),
        }
    }

    fn project(&self) -> PathBuf {
        self.root.join("project")
    }

    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    fn file(&self) -> PathBuf {
        self.project().join("a.txt")
    }

    fn read(&self) -> String {
        std::fs::read_to_string(self.file()).expect("the file")
    }

    /// The snapshots are listed still, and nothing can be taken from them any more.
    fn breaks_the_store(&self) {
        let snapshots = self.home().join("snapshots");
        let store = glut::snapshot::store_of(&snapshots, &self.project());
        std::fs::remove_dir_all(store.join("objects")).expect("a store");
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).ok();
    }
}

fn lines(second: &str, late: &str) -> String {
    let line = |n: usize| match n {
        2 => second.to_owned(),
        25 => late.to_owned(),
        n => format!("line {n}"),
    };
    (1..=30).map(|n| line(n) + "\n").collect()
}

/// A session of one turn that changed two places of `a.txt` and made `b.txt`.
fn changed(cx: &mut TestAppContext) -> (Opened<'_>, Folder) {
    let folder = Folder::new();
    std::fs::write(folder.file(), lines("line 2", "line 25")).expect("written");
    let snapshots = folder.home().join("snapshots");
    Snapshots::open(&snapshots, &folder.project(), RUN)
        .and_then(|mut run| run.take(1))
        .expect("a snapshot");
    std::fs::write(folder.file(), lines("two", "twenty-five")).expect("written");
    std::fs::write(folder.project().join("b.txt"), "new\n").expect("written");
    let mut opened = Opened::talking(cx);
    let (home, project) = (folder.home(), folder.project());
    opened.live(|live| {
        let parts = live.parts_alone();
        parts.home = home;
        parts.keep_sessions = true;
        parts.config.snapshots = Some(snapshots);
        parts.config.cwd.clone_from(&project);
        live.kept.cwd.clone_from(&project);
        live.kept.title = ASKED.into();
        live.kept.conversation = vec![Message::user(ASKED), Message::user("(and then)")];
        live.kept.conversation[1].role = glut::model::Role::Assistant;
        live.kept.marks = vec![Mark {
            at: Some(0),
            prompt: ASKED.into(),
            run: Some(RUN.into()),
        }];
        live.talk = Talk::of(&live.kept);
    });
    opened.view.update(opened.visual, |view, cx| {
        view.home = folder.home();
        view.project = Some(project);
        cx.notify();
    });
    opened.visual.run_until_parked();
    (opened, folder)
}

impl Opened<'_> {
    fn page(&mut self) -> PageKind {
        self.view.read_with(self.visual, |view, _| view.page)
    }

    fn paths(&mut self) -> Vec<String> {
        self.view.read_with(self.visual, |view, _| {
            let files = view.changes.files().iter();
            files.map(|file| file.diff.path.clone()).collect()
        })
    }

    fn parts_shown(&mut self) -> usize {
        self.view.read_with(self.visual, |view, _| {
            let chosen = view.changes.chosen();
            chosen.map_or(0, |(_, file)| file.diff.hunks.len())
        })
    }

    /// Opens the field about part `hunk`, or all of the file, and writes `words` there.
    fn writes_about(&mut self, hunk: Option<usize>, back: bool, words: &str) {
        self.view.update_in(self.visual, |view, window, cx| {
            view.write_about(hunk, back, window, cx);
        });
        self.visual.run_until_parked();
        // No words would come as a key without a name.
        if !words.is_empty() {
            self.visual.simulate_input(words);
        }
        settle();
    }

    fn told_waiting(&mut self) -> usize {
        self.live(|live| live.told_waiting())
    }

    /// Glut's own work reports from the runtime's threads: it is taken in here, as the window's task would.
    pub(super) fn work_ends(&mut self) {
        let inbox = self.live(|live| Arc::clone(&live.inbox));
        let until = Instant::now() + Duration::from_secs(20);
        while self.live(|live| live.busy()) {
            assert!(Instant::now() < until, "the work never ended");
            let report = inbox.try_lock().expect("free").try_recv();
            match report {
                Ok(report) => self.view.update(self.visual, |view, cx| {
                    view.report(report, cx);
                }),
                Err(_) => self.drive(Duration::from_millis(10)),
            }
        }
        self.visual.run_until_parked();
    }

    fn undoes(&mut self) {
        self.view
            .update(self.visual, |view, cx| view.undo_files(cx));
        self.visual.run_until_parked();
        self.work_ends();
    }

    /// What the page says of the last key, and whether it went wrong.
    fn said(&mut self) -> Option<(String, bool)> {
        self.view
            .read_with(self.visual, |view, _| view.changes.said.clone())
    }

    fn asks_to_go_back(&mut self) -> bool {
        self.view.read_with(self.visual, |view, _| {
            matches!(view.asking, Some(Question::Rewind(_)))
        })
    }

    fn presses_the_key(&mut self, selector: &'static str) {
        let key = self.visual.debug_bounds(selector).expect("the key");
        self.visual
            .simulate_click(key.center(), Modifiers::default());
        self.visual.run_until_parked();
    }
}

/// ↑ and ↓ in a list longer than the window, and the keys that go to the next file, take the list along.
#[gpui_kit::test]
fn a_long_list_goes_along_with_the_keys(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sized(1100., 420.);
    opened.view.update(opened.visual, |view, cx| {
        view.page = PageKind::Settings;
        cx.notify();
    });
    opened.visual.run_until_parked();
    let in_sight = |opened: &mut Opened, row: &'static str| {
        // What is out of sight is not drawn.
        let at = opened.visual.debug_bounds(row);
        at.is_some_and(|at| at.top() >= px(0.) && at.bottom() <= px(420.))
    };
    assert!(
        !in_sight(&mut opened, "shelf-row:settings-about"),
        "a low window"
    );
    opened.clicks("shelf-row:settings-providers");
    for _ in 0..7 {
        opened.strikes("down");
    }
    assert!(in_sight(&mut opened, "shelf-row:settings-about"));
    for _ in 0..7 {
        opened.strikes("up");
    }
    assert!(in_sight(&mut opened, "shelf-row:settings-providers"));

    let of = |name: usize| {
        let name = format!("{name:02}.rs");
        format!(
            "diff --git a/{name} b/{name}\n--- a/{name}\n+++ b/{name}\n@@ -1 +1 @@\n-one\n+two\n"
        )
    };
    let diffs = glut_app::review::parse(&(0..30).map(of).collect::<String>());
    let files = diffs.into_iter().map(|diff| crate::changes::File {
        shown: glut_app::review::pieces(&diff, None),
        diff,
    });
    let found = crate::changes::Found {
        since: "fix it".into(),
        files: files.collect(),
        cut: false,
    };
    opened.view.update(opened.visual, |view, cx| {
        view.turn_to(PageKind::Changes, cx)
    });
    opened.visual.run_until_parked();
    opened.view.update(opened.visual, |view, cx| {
        view.changes.state = crate::changes::State::Found(found);
        cx.notify();
    });
    opened.visual.run_until_parked();
    assert!(!in_sight(&mut opened, "shelf-row:changed-file-20"));
    for _ in 0..20 {
        opened
            .view
            .update(opened.visual, |view, cx| view.go_file(true, cx));
        opened.visual.run_until_parked();
    }
    assert!(in_sight(&mut opened, "shelf-row:changed-file-20"));
}

#[gpui_kit::test]
fn a_part_goes_back_and_glut_is_told_why(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    opened.sends("/diff");
    assert_eq!(opened.page(), PageKind::Changes);
    assert_eq!(opened.paths(), ["a.txt", "b.txt"]);
    assert_eq!(opened.parts_shown(), 2);
    opened.writes_about(Some(0), true, "keep line 2");
    assert!(opened.visual.debug_bounds("change-note").is_some());
    opened.enter();
    assert_eq!(folder.read(), lines("line 2", "twenty-five"));
    assert_eq!(opened.parts_shown(), 1, "read again");
    assert_eq!(opened.told_waiting(), 1);
    let told = opened.live(|live| {
        let conversation = live.begin("go on", Vec::new()).expect("a turn").before;
        format!("{:?}", conversation.conversation)
    });
    assert!(told.contains("keep line 2"), "{told}");
}

#[gpui_kit::test]
fn a_whole_file_goes_back_one_that_was_made_is_gone(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    opened.sends("/diff session");
    opened.writes_about(None, true, "");
    opened.enter();
    assert_eq!(folder.read(), lines("line 2", "line 25"));
    assert_eq!(opened.paths(), ["b.txt"]);
    opened.writes_about(None, true, "");
    opened.enter();
    assert!(!folder.project().join("b.txt").exists());
    assert!(opened.view.read_with(opened.visual, |view, _| matches!(
        view.changes.state,
        State::Nothing(_)
    )));
    assert_eq!(opened.told_waiting(), 2);
}

#[gpui_kit::test]
fn the_enter_that_opened_the_field_puts_nothing_back_while_held(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    opened.sends("/diff");
    opened.visual.simulate_keystrokes("enter");
    opened.writes_about(Some(0), true, "");
    settle();
    opened.visual.simulate_keystrokes("enter enter");
    assert_eq!(folder.read(), lines("two", "twenty-five"));
    settle();
    opened.visual.simulate_event(gpui_kit::KeyUpEvent {
        keystroke: gpui_kit::Keystroke::parse("enter").expect("a key"),
    });
    opened.enter();
    assert_eq!(folder.read(), lines("line 2", "twenty-five"));
}

/// The owner may change the language while they write there, and come back to it.
#[gpui_kit::test]
fn the_field_about_a_part_is_among_those_that_change_their_language(cx: &mut TestAppContext) {
    let (mut opened, _folder) = changed(cx);
    opened.sends("/diff");
    for (back, wanted) in [(true, t().changes_why), (false, t().changes_what)] {
        opened.writes_about(Some(0), back, "");
        let stand = opened
            .view
            .update(opened.visual, |view, cx| view.lines_that_stand(cx));
        assert!(stand.iter().any(|(_, words)| *words == wanted), "{wanted}");
    }
}

#[gpui_kit::test]
fn a_comment_changes_nothing_and_an_empty_one_is_none(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    opened.sends("/diff");
    opened.writes_about(Some(1), false, "");
    opened.enter();
    assert_eq!(opened.told_waiting(), 0);
    opened.visual.simulate_input("why in words?");
    opened.enter();
    assert_eq!(opened.told_waiting(), 1);
    assert_eq!(folder.read(), lines("two", "twenty-five"));
    let shown = opened.view.read_with(opened.visual, |view, _| {
        let (_, file) = view.changes.chosen().expect("a file");
        view.changes.comments_on(file, 1).to_vec()
    });
    assert_eq!(shown, ["why in words?"]);
    // Escape gives up what is being written.
    opened.writes_about(Some(0), true, "no");
    opened.visual.simulate_keystrokes("escape");
    assert_eq!(folder.read(), lines("two", "twenty-five"));
    assert!(
        opened
            .view
            .read_with(opened.visual, |view, _| view.changes.writing.is_none())
    );
}

#[gpui_kit::test]
fn nothing_goes_back_under_a_turn_nor_over_a_file_changed_meanwhile(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    opened.sends("/diff");
    opened.live(|live| live.work = Some(Work::Restoring));
    opened.writes_about(Some(0), true, "back");
    opened.enter();
    assert_eq!(folder.read(), lines("two", "twenty-five"), "Glut works");
    opened.live(|live| live.work = None);
    let elsewhere = lines("TWO, by hand", "twenty-five");
    std::fs::write(folder.file(), &elsewhere).expect("written");
    opened.enter();
    assert_eq!(folder.read(), elsewhere, "it is no longer what was shown");
    assert_eq!(opened.told_waiting(), 0);
}

#[gpui_kit::test]
fn what_is_written_about_a_part_is_in_sight_in_a_low_window(cx: &mut TestAppContext) {
    let (mut opened, _folder) = changed(cx);
    opened
        .visual
        .simulate_resize(gpui_kit::size(gpui_kit::px(900.), gpui_kit::px(460.)));
    opened.sends("/diff");
    for hunk in [1, 0] {
        opened.writes_about(Some(hunk), true, "why");
        opened.visual.run_until_parked();
        let page = opened
            .visual
            .debug_bounds("change-page")
            .expect("the change");
        let note = opened
            .visual
            .debug_bounds("change-note")
            .expect("the field");
        assert!(
            note.top() > gpui_kit::px(0.) && note.bottom() <= page.top(),
            "part {hunk}: {note:?} over {page:?}"
        );
        assert!(page.size.height > note.size.height, "{page:?}");
    }
}

/// The rows stay where they are as a step is looked at, and its files lead to it.
#[gpui_kit::test]
fn a_step_is_looked_at_beside_the_page_without_the_rows_moving(cx: &mut TestAppContext) {
    const FILE: &str = "shelf-row:changed-file-1";
    let (mut opened, _folder) = changed(cx);
    opened.sends("/steps");
    let of = |opened: &mut Opened<'_>| {
        opened
            .view
            .read_with(opened.visual, |view, _| view.changes.of.clone())
    };
    let place = |opened: &mut Opened<'_>, row: &'static str| {
        opened.visual.debug_bounds(row).expect("a row").origin
    };
    assert_eq!(of(&mut opened), Of::Turn);
    let (file, step) = (place(&mut opened, FILE), place(&mut opened, STEP_ROW));
    assert!(file.y < step.y, "the files stand over the steps");
    opened.clicks(STEP_ROW);
    assert!(matches!(of(&mut opened), Of::Step(_)));
    assert_eq!(opened.paths(), ["a.txt", "b.txt"]);
    let after = (place(&mut opened, FILE), place(&mut opened, STEP_ROW));
    assert_eq!(after, (file, step), "nothing goes away under the pointer");
    opened.clicks(FILE);
    let chosen = opened.view.read_with(opened.visual, |view, _| {
        view.changes
            .chosen()
            .map(|(_, file)| file.diff.path.clone())
    });
    assert_eq!(chosen.as_deref(), Some("b.txt"));
    assert!(matches!(of(&mut opened), Of::Step(_)), "a file of the step");
    // A step that the conversation holds no more, as after going back, takes no file with it.
    opened.view.update(opened.visual, |view, cx| {
        view.changes.steps.clear();
        cx.notify();
    });
    opened.visual.run_until_parked();
    assert!(opened.visual.debug_bounds(STEP_ROW).is_none());
    assert!(opened.visual.debug_bounds(FILE).is_some());
}

#[gpui_kit::test]
fn a_dialogs_yes_waits_for_the_owner_to_read_it_however_it_is_pressed(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    let changed = lines("two", "twenty-five");
    opened.sends("/steps");
    let step = opened
        .view
        .read_with(opened.visual, |view, _| view.changes.steps.first().cloned())
        .expect("a step");
    opened.view.update(opened.visual, |view, cx| {
        view.show_changes(Of::Step(step), cx);
    });
    opened.visual.run_until_parked();
    opened.presses_the_key("step-back");
    let presses = |opened: &mut Opened<'_>, key: &'static str| {
        let keystroke = gpui_kit::Keystroke::parse(key).expect("a key");
        opened.visual.simulate_event(gpui_kit::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        });
        opened
            .visual
            .simulate_event(gpui_kit::KeyUpEvent { keystroke });
        opened.visual.run_until_parked();
    };
    for key in ["tab", "tab", "space"] {
        presses(&mut opened, key);
    }
    assert!(!opened.live(|live| live.busy()), "pressed through");
    assert_eq!(folder.read(), changed);
    settle();
    presses(&mut opened, "space");
    opened.work_ends();
    assert_eq!(folder.read(), lines("line 2", "line 25"));
}

#[gpui_kit::test]
fn the_files_go_back_to_before_a_step_only_after_a_yes(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    opened.sends("/steps");
    let step = opened
        .view
        .read_with(opened.visual, |view, _| view.changes.steps.first().cloned())
        .expect("a step");
    opened.view.update(opened.visual, |view, cx| {
        view.show_changes(Of::Step(step), cx);
    });
    opened.visual.run_until_parked();
    assert_eq!(opened.paths(), ["a.txt", "b.txt"]);
    opened.presses_the_key("step-back");
    opened.enter();
    assert_eq!(
        folder.read(),
        lines("two", "twenty-five"),
        "the press's own Enter"
    );
    settle();
    opened.enter();
    opened.work_ends();
    assert_eq!(folder.read(), lines("line 2", "line 25"));
    assert_eq!(opened.told_waiting(), 1);
}

#[gpui_kit::test]
fn escape_twice_goes_back_and_what_is_cut_off_stays(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    opened.writes("");
    opened.strikes("escape");
    opened.strikes("escape");
    assert_eq!(opened.told(), "list Rewind to before which message?");
    opened.presses_the_key("entry");
    assert!(opened.asks_to_go_back());
    settle();
    opened.enter();
    opened.work_ends();
    assert_eq!(folder.read(), lines("line 2", "line 25"));
    assert_eq!(opened.typed(), ASKED);
    let (talked, marks) = opened.live(|live| (live.kept.conversation.len(), live.kept.marks.len()));
    assert_eq!((talked, marks), (0, 0));
    let kept = kept_beside(&folder.home(), &mut opened);
    assert_eq!(kept.conversation.len(), 2);
    let run = kept.branch_files.clone().expect("its files");
    // The branch, opened, asks for its files; Enter leaves them.
    opened.live(|live| live.kept = kept.clone());
    for (key, back) in [("enter", false), ("tab enter", true)] {
        opened.live(|live| live.kept.branch_files = Some(run.clone()));
        opened
            .view
            .update(opened.visual, |view, cx| view.ask_branch_files(cx));
        opened.visual.run_until_parked();
        settle();
        opened.visual.simulate_keystrokes(key);
        if back {
            opened.view.update(opened.visual, |view, cx| {
                view.branch_answer(Some(true), cx);
            });
        }
        opened.work_ends();
        let now = if back {
            lines("two", "twenty-five")
        } else {
            lines("line 2", "line 25")
        };
        assert_eq!(folder.read(), now);
        assert!(opened.live(|live| live.kept.branch_files.is_none()));
    }
}

/// The session a rewind or a fork left in `home` under the one shown.
fn kept_beside(home: &Path, opened: &mut Opened<'_>) -> Session {
    let of = opened.live(|live| live.kept.id.clone());
    let kept = Session::list(home, &opened.live(|live| live.kept.cwd.clone()));
    let beside = kept
        .iter()
        .find(|kept| kept.parent.as_deref() == Some(of.as_str()));
    let id = beside.expect("a session beside it").id.clone();
    Session::load(home, &id).expect("read")
}

#[gpui_kit::test]
fn the_conversation_alone_goes_back_from_the_key_at_the_message(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    opened.presses_the_key("back-0");
    assert!(opened.asks_to_go_back());
    opened.visual.simulate_keystrokes("down");
    settle();
    opened.enter();
    assert_eq!(folder.read(), lines("two", "twenty-five"));
    assert_eq!(opened.typed(), ASKED);
    assert_eq!(opened.live(|live| live.kept.conversation.len()), 0);
    assert!(
        kept_beside(&folder.home(), &mut opened)
            .branch_files
            .is_some()
    );
}

#[gpui_kit::test]
fn the_files_alone_go_back_and_the_model_is_told(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    opened.presses_the_key("back-0");
    opened.visual.simulate_keystrokes("down down");
    settle();
    opened.enter();
    opened.work_ends();
    assert_eq!(folder.read(), lines("line 2", "line 25"));
    assert_eq!(opened.typed(), "");
    assert_eq!(opened.live(|live| live.kept.conversation.len()), 2);
    assert_eq!(opened.told_waiting(), 1);
}

#[gpui_kit::test]
fn a_fork_opens_beside_the_session_with_the_message_to_write_anew(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    let picture = Image {
        number: 1,
        path: "/p/before.png".into(),
        media: "image/png".into(),
        width: 4,
        height: 4,
        bytes: 9,
    };
    opened.live(|live| {
        let mut message = Message::user(format!("{ASKED}\n\n[image #1] (before.png)"));
        message.images = vec![picture];
        live.kept.conversation[0] = message;
    });
    opened.presses_the_key("back-0");
    opened.visual.simulate_keystrokes("down down down down");
    settle();
    opened.enter();
    assert_eq!(folder.read(), lines("two", "twenty-five"));
    let stage = opened.view.read_with(opened.visual, |view, _| {
        matches!(view.stage, Stage::Starting(_) | Stage::Trusting { .. })
    });
    assert!(stage, "the fork opens");
    assert_eq!(opened.typed(), ASKED);
    let names = opened.view.read_with(opened.visual, |view, _| {
        let names = view.pictures.iter().map(|picture| picture.name.clone());
        names.collect::<Vec<_>>()
    });
    assert_eq!(names, [Some("before.png".to_owned())]);
}

#[gpui_kit::test]
fn nothing_is_cut_that_cannot_be_kept(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    // A file where the sessions' folder would be.
    let sessions = Session::dir(&folder.home());
    std::fs::remove_dir_all(&sessions).ok();
    std::fs::create_dir_all(sessions.parent().expect("a folder")).expect("made");
    std::fs::write(&sessions, "").expect("written");
    opened.presses_the_key("back-0");
    settle();
    opened.enter();
    assert_eq!(opened.live(|live| live.kept.conversation.len()), 2);
    assert_eq!(folder.read(), lines("two", "twenty-five"));
    assert_eq!(opened.typed(), "");
}

#[gpui_kit::test]
fn files_that_could_not_go_back_are_told_to_nobody(cx: &mut TestAppContext) {
    // The files alone.
    let (mut opened, folder) = changed(cx);
    folder.breaks_the_store();
    opened.presses_the_key("back-0");
    opened.visual.simulate_keystrokes("down down");
    settle();
    opened.enter();
    opened.work_ends();
    assert_eq!(folder.read(), lines("two", "twenty-five"));
    assert_eq!(opened.told_waiting(), 0);
    // A branch's: they are asked about again.
    opened.live(|live| live.kept.branch_files = Some(RUN.into()));
    opened.view.update(opened.visual, |view, cx| {
        view.ask_owner(Question::BranchFiles(RUN.into()));
        view.branch_answer(Some(true), cx);
    });
    opened.work_ends();
    assert_eq!(opened.told_waiting(), 0);
    assert!(opened.live(|live| live.kept.branch_files.is_some() && live.undo.is_empty()));
}

#[gpui_kit::test]
fn a_step_that_could_not_go_back_says_so_on_its_page(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    opened.sends("/steps");
    let step = opened
        .view
        .read_with(opened.visual, |view, _| view.changes.steps.first().cloned())
        .expect("a step");
    opened.view.update(opened.visual, |view, cx| {
        view.show_changes(Of::Step(step), cx);
    });
    opened.visual.run_until_parked();
    folder.breaks_the_store();
    opened.presses_the_key("step-back");
    settle();
    opened.enter();
    opened.work_ends();
    assert_eq!(folder.read(), lines("two", "twenty-five"));
    assert_eq!(opened.told_waiting(), 0);
    assert!(opened.said().is_some_and(|(_, wrong)| wrong));
}

#[gpui_kit::test]
fn what_went_back_is_undone_with_what_the_model_was_to_read_of_it(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    // The files alone, from the conversation.
    opened.presses_the_key("back-0");
    opened.visual.simulate_keystrokes("down down");
    settle();
    opened.enter();
    opened.work_ends();
    assert_eq!(folder.read(), lines("line 2", "line 25"));
    opened.undoes();
    assert_eq!(folder.read(), lines("two", "twenty-five"));
    assert_eq!(opened.told_waiting(), 0);
    // One part, and a file the owner may have made: the folder with it is kept besides.
    opened.sends("/diff");
    opened.writes_about(Some(0), true, "no");
    opened.enter();
    assert_eq!(folder.read(), lines("line 2", "twenty-five"));
    opened.undoes();
    assert_eq!(folder.read(), lines("two", "twenty-five"));
    opened
        .view
        .update(opened.visual, |view, cx| view.go_file(true, cx));
    let made = folder.project().join("b.txt");
    opened.writes_about(None, true, "");
    opened.enter();
    assert!(!made.exists());
    let runs = glut::snapshot::runs(&folder.home().join("snapshots"), &folder.project());
    assert!(runs.iter().any(|run| run.run.contains("before-put-back")));
    opened.undoes();
    assert!(made.exists());
    assert_eq!(opened.told_waiting(), 0);
    // Changed meanwhile, it stays as it is.
    opened
        .view
        .update(opened.visual, |view, cx| view.go_file(true, cx));
    opened.writes_about(None, true, "");
    opened.enter();
    std::fs::write(&made, "another").expect("written");
    opened.undoes();
    assert_eq!(std::fs::read_to_string(&made).expect("there"), "another");
    assert!(opened.said().is_some_and(|(_, wrong)| wrong));
}

#[gpui_kit::test]
fn nothing_goes_back_while_a_command_of_the_owners_runs(cx: &mut TestAppContext) {
    let (mut opened, _folder) = changed(cx);
    opened.sends("!sleep 5");
    assert!(opened.live(|live| live.runs_own()));
    opened.presses_the_key("back-0");
    assert!(!opened.asks_to_go_back());
    assert!(opened.live(|live| live.fork(0)).is_err());
    assert!(opened.live(|live| live.rewind(0, true, false)).is_err());
    assert_eq!(opened.live(|live| live.kept.conversation.len()), 2);
}

#[gpui_kit::test]
fn the_tab_key_goes_on_from_the_page_and_the_letters_come_back_with_it(cx: &mut TestAppContext) {
    let (mut opened, _folder) = changed(cx);
    opened.sends("/diff");
    opened.visual.simulate_keystrokes("tab");
    let somewhere = opened.view.update_in(opened.visual, |view, window, cx| {
        let field = view.input.focus_handle(cx).is_focused(window);
        let root = view.focus.is_focused(window);
        !field && !root && window.focused(cx).is_some()
    });
    assert!(somewhere, "a key of the page");
    opened.view.update(opened.visual, |view, cx| {
        view.go_page(PageKind::Conversation, cx);
    });
    opened.visual.run_until_parked();
    opened.visual.simulate_input("go on");
    assert_eq!(opened.typed(), "go on");
}

#[gpui_kit::test]
fn what_is_begun_about_a_part_waits_for_the_owner_to_come_back(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    opened.sends("/diff");
    opened.writes_about(Some(1), false, "half a tho");
    let words = |opened: &mut Opened<'_>| {
        opened.view.read_with(opened.visual, |view, cx| {
            let writing = view.changes.writing_here();
            writing.map(|writing| writing.field.read(cx).value().to_string())
        })
    };
    // To another file and back.
    for (forward, there) in [(true, None), (false, Some("half a tho"))] {
        opened
            .view
            .update(opened.visual, |view, cx| view.go_file(forward, cx));
        assert_eq!(words(&mut opened).as_deref(), there);
    }
    // Something about another part first.
    opened.writes_about(Some(0), false, "why?");
    opened.enter();
    opened.writes_about(Some(1), false, "ught");
    assert_eq!(words(&mut opened).as_deref(), Some("half a thought"));
    // The part before it goes: the words stay with theirs, wherever it stands now.
    std::fs::write(folder.file(), lines("line 2", "twenty-five")).expect("written");
    opened
        .view
        .update(opened.visual, |view, cx| view.read_changes(cx));
    opened.visual.run_until_parked();
    assert_eq!(opened.parts_shown(), 1);
    assert_eq!(words(&mut opened).as_deref(), Some("half a thought"));
    opened.enter();
    assert_eq!(opened.told_waiting(), 2);
}

#[gpui_kit::test]
fn the_owner_comes_back_to_where_they_read_and_to_the_part_they_write_about(
    cx: &mut TestAppContext,
) {
    let (mut opened, _folder) = changed(cx);
    opened
        .visual
        .simulate_resize(gpui_kit::size(gpui_kit::px(480.), gpui_kit::px(390.)));
    opened.sends("/diff");
    let top = |opened: &mut Opened<'_>| {
        opened
            .view
            .read_with(opened.visual, |view, _| view.changes.place.top())
    };
    let away_and_back = |opened: &mut Opened<'_>| {
        for page in [PageKind::Conversation, PageKind::Changes] {
            opened
                .view
                .update(opened.visual, |view, cx| view.turn_to(page, cx));
            opened.visual.run_until_parked();
        }
    };
    opened.view.update(opened.visual, |view, cx| {
        view.changes.place.go_to(3);
        cx.notify();
    });
    opened.visual.run_until_parked();
    let read = top(&mut opened);
    assert!(read > Some(0), "{read:?}");
    away_and_back(&mut opened);
    assert_eq!(top(&mut opened), read);
    opened.writes_about(Some(1), false, "why?");
    opened.visual.run_until_parked();
    let about = top(&mut opened);
    assert!(about > read, "{about:?} after {read:?}");
    opened.view.update(opened.visual, |view, cx| {
        view.changes.place.go_to(0);
        cx.notify();
    });
    away_and_back(&mut opened);
    let back = top(&mut opened);
    assert!(back > read, "{back:?}: its part is in sight again");
}

#[gpui_kit::test]
fn a_state_no_longer_kept_is_no_session_without_changes(cx: &mut TestAppContext) {
    let (mut opened, _folder) = changed(cx);
    opened.live(|live| live.kept.marks[0].run = Some("swept".into()));
    opened.sends("/diff");
    let why = opened
        .view
        .read_with(opened.visual, |view, _| view.changes.state.clone());
    assert_eq!(why, State::Nothing(crate::texts::t().changes_lost.into()));
}

#[gpui_kit::test]
fn a_low_window_shows_the_change_and_what_is_written_about_it(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    opened
        .visual
        .simulate_resize(gpui_kit::size(gpui_kit::px(480.), gpui_kit::px(360.)));
    opened.sends("/diff");
    opened.writes_about(Some(1), false, "why?");
    opened.enter();
    let height = |opened: &mut Opened<'_>, part: &'static str| {
        let bounds = opened.visual.debug_bounds(part);
        bounds.map(|bounds| f32::from(bounds.size.height))
    };
    assert!(height(&mut opened, "changes-line").is_some());
    let change = height(&mut opened, "change-page").expect("the change");
    assert!(change > 90., "{change}");
    opened.writes_about(Some(0), true, "back");
    let (note, change) = (
        opened
            .visual
            .debug_bounds("change-note")
            .expect("the field"),
        opened
            .visual
            .debug_bounds("change-page")
            .expect("the change"),
    );
    assert!(note.top() > gpui_kit::px(0.) && note.bottom() <= change.top());
    assert!(change.size.height > gpui_kit::px(50.), "{change:?}");
    opened.enter();
    assert_eq!(folder.read(), lines("line 2", "twenty-five"));
}

#[gpui_kit::test]
fn the_keys_that_take_a_line_or_a_part_back_delete_no_session(cx: &mut TestAppContext) {
    let (mut opened, _folder) = changed(cx);
    let title = |opened: &mut Opened<'_>| opened.live(|live| live.kept.title.clone());
    let (line, session) = if cfg!(target_os = "macos") {
        ("cmd-backspace", "cmd-shift-backspace")
    } else {
        ("ctrl-delete", "ctrl-shift-delete")
    };
    opened.writes("a line");
    opened.visual.simulate_keystrokes(line);
    opened.visual.simulate_keystrokes(line);
    assert_eq!(title(&mut opened), ASKED, "in the message");
    opened.sends("/diff");
    opened.writes_about(Some(0), false, "a word");
    opened.visual.simulate_keystrokes(line);
    opened.visual.simulate_keystrokes(line);
    opened.visual.simulate_keystrokes("escape");
    opened.visual.simulate_keystrokes(line);
    opened.visual.run_until_parked();
    assert_eq!(title(&mut opened), ASKED, "nor on the change");
    opened.visual.simulate_keystrokes(session);
    opened.visual.run_until_parked();
    let shown = opened.view.read_with(opened.visual, |view, _| {
        view.shown_session().map(|kept| kept.title.clone())
    });
    assert_ne!(shown.as_deref(), Some(ASKED), "its own keys do");
}

#[gpui_kit::test]
fn what_the_owner_did_after_the_files_went_back_is_not_lost_to_the_undo(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    opened.sends("/diff");
    let goes_back = |opened: &mut Opened<'_>| {
        let runtime = opened
            .view
            .read_with(opened.visual, |view, _| view.runtime.clone());
        let _inside = runtime.enter();
        opened.live(|live| live.restore(RUN.into(), None, Message::user("(files back)")));
    };
    goes_back(&mut opened);
    opened.work_ends();
    let waiting = opened.live(|live| live.pending.len());
    // By hand since: a line, and a file.
    let own = lines("line 2", "by hand");
    std::fs::write(folder.file(), &own).expect("written");
    std::fs::write(folder.project().join("own.txt"), "mine\n").expect("written");
    opened.undoes();
    assert_eq!(folder.read(), lines("two", "twenty-five"));
    assert!(!folder.project().join("own.txt").exists());
    assert_eq!(opened.live(|live| live.pending.len()), waiting - 1);
    // And that is taken back as well, the model told again.
    opened.undoes();
    assert_eq!(folder.read(), own);
    assert!(folder.project().join("own.txt").exists());
    assert_eq!(opened.live(|live| live.pending.len()), waiting);
    opened.undoes();
    assert_eq!(folder.read(), lines("two", "twenty-five"));
}

#[gpui_kit::test]
fn parts_that_went_back_one_after_the_other_come_back_in_turn(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    opened.sends("/diff");
    opened.writes_about(Some(1), true, "");
    opened.enter();
    opened.writes_about(Some(0), true, "");
    opened.enter();
    assert_eq!(folder.read(), lines("line 2", "line 25"));
    opened.undoes();
    assert_eq!(folder.read(), lines("two", "line 25"));
    opened.undoes();
    assert_eq!(folder.read(), lines("two", "twenty-five"));
    assert_eq!(opened.told_waiting(), 0);
    assert!(opened.live(|live| live.undoes().is_none()));
}

/// Two places of thirty lines each that read alike, `one` and `other` where they were changed.
fn alike(one: &str, other: &str) -> String {
    let place = |word: &str| {
        let line = |n: usize| match n {
            15 => word.to_owned(),
            n => format!("line {n}"),
        };
        (1..=30).map(|n| line(n) + "\n").collect::<String>()
    };
    place(one) + &place(other)
}

#[gpui_kit::test]
fn of_two_places_that_read_alike_the_one_meant_goes_back(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    std::fs::write(folder.file(), alike("old", "old")).expect("written");
    let snapshots = folder.home().join("snapshots");
    Snapshots::open(&snapshots, &folder.project(), "run-alike")
        .and_then(|mut run| run.take(1))
        .expect("a snapshot");
    opened.live(|live| live.kept.marks[0].run = Some("run-alike".into()));
    std::fs::write(folder.file(), alike("new", "new")).expect("written");
    opened.sends("/diff");
    assert_eq!(opened.parts_shown(), 2);
    // A word about the second stands at the second alone.
    opened.writes_about(Some(1), false, "this one");
    opened.enter();
    let comments = |opened: &mut Opened<'_>, hunk: usize| {
        opened.view.read_with(opened.visual, |view, _| {
            let (_, file) = view.changes.chosen().expect("a file");
            view.changes.comments_on(file, hunk).len()
        })
    };
    assert_eq!((comments(&mut opened, 0), comments(&mut opened, 1)), (0, 1));
    let reads_again = |opened: &mut Opened<'_>| {
        opened
            .view
            .update(opened.visual, |view, cx| view.read_changes(cx));
        opened.visual.run_until_parked();
    };
    opened.writes_about(Some(1), true, "");
    std::fs::write(folder.project().join("b.txt"), "another\n").expect("written");
    reads_again(&mut opened);
    opened.enter();
    assert_eq!(folder.read(), alike("new", "old"));
    // Where one of them went meanwhile, nobody knows which was meant: nothing goes back.
    std::fs::write(folder.file(), alike("new", "new")).expect("written");
    reads_again(&mut opened);
    opened.writes_about(Some(1), true, "");
    std::fs::write(folder.file(), alike("old", "new")).expect("written");
    reads_again(&mut opened);
    opened.enter();
    assert_eq!(folder.read(), alike("old", "new"));
    assert!(opened.said().is_some_and(|(_, wrong)| wrong));
}

#[gpui_kit::test]
fn a_window_that_ends_while_files_go_back_waits_for_them_alone(cx: &mut TestAppContext) {
    let (mut opened, folder) = changed(cx);
    let (ends, done) = std::sync::mpsc::channel();
    opened.live(|live| {
        live.work = Some(Work::Restoring);
        live.putting = Some(crate::live::Putting {
            done,
            told: Some("(a part went back)".into()),
        });
    });
    ends.send(true).expect("heard");
    let id = opened.live(|live| live.kept.id.clone());
    let begun = Instant::now();
    opened
        .view
        .update(opened.visual, |view, _| view.end_session());
    assert!(
        begun.elapsed() < Duration::from_secs(2),
        "{:?}",
        begun.elapsed()
    );
    let kept = Session::load(&folder.home(), &id).expect("kept");
    let last = kept
        .conversation
        .last()
        .and_then(|message| message.content.clone());
    assert_eq!(last.as_deref(), Some("(a part went back)"));
}

#[test]
fn a_write_that_was_refused_changed_no_file() {
    let call = |id: &str, name: &str| glut::model::ToolCall {
        id: id.into(),
        function: glut::model::FunctionCall {
            name: name.into(),
            arguments: "{}".into(),
        },
        kind: "function".into(),
    };
    let mut asked = Message::user("");
    asked.role = glut::model::Role::Assistant;
    asked.tool_calls = vec![call("one", "write_file"), call("two", "bash")];
    let answer = |said: &str| {
        let mut answer = Message::user(said);
        answer.role = glut::model::Role::Tool;
        answer.tool_call_id = Some("one".into());
        answer
    };
    let refused = [asked.clone(), answer("error: the owner said no")];
    assert!(!crate::changes::wrote(&refused));
    assert!(crate::changes::wrote(&[asked, answer("written")]));
}
