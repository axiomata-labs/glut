//! Pictures and files given to the field, and the owner's own commands (`!`), in a real window of GPUI's.

use std::path::PathBuf;

use glut::FinishReason;
use glut::images::Image;
use glut_app::plugins::testing::reads;
use glut_app::session::{Report, outside_for_tests};
use glut_app::shell::Ran;
use gpui_kit::{
    ClipboardItem, ExternalPaths, FileDropEvent, ImageFormat, Modifiers, TestAppContext, point, px,
};

use super::Stage;
use super::card_tests::Opened;
use crate::live::Work;
use crate::pictures::Given;
use crate::pictures::tests::drawn;
use crate::talk::{CallState, Said};

impl Opened<'_> {
    /// A picture in the clipboard, pasted into the field and read.
    fn pastes_a_picture(&mut self) {
        let bytes = drawn(image::ImageFormat::Png);
        let picture = gpui_kit::Image::from_bytes(ImageFormat::Png, bytes);
        self.visual
            .write_to_clipboard(ClipboardItem::new_image(&picture));
        self.writes("");
        self.visual.simulate_keystrokes("secondary-v");
        self.visual.run_until_parked();
    }

    pub(super) fn drops(&mut self, paths: &[PathBuf]) {
        let field = self.visual.debug_bounds("field").expect("the field");
        let position = field.center() - point(px(0.), px(80.));
        self.visual.simulate_event(FileDropEvent::Entered {
            position,
            paths: ExternalPaths(paths.iter().cloned().collect()),
        });
        self.visual.run_until_parked();
        self.visual
            .simulate_event(FileDropEvent::Submit { position });
        self.visual.run_until_parked();
    }

    fn over_the_field(&mut self) -> usize {
        self.view
            .read_with(self.visual, |view, _| view.pictures.len())
    }

    /// The owner's last message, as the conversation shows it.
    fn sent(&mut self) -> (String, Vec<Image>) {
        self.live(|live| {
            let mut said = live.talk.said.iter().rev();
            said.find_map(|said| match said {
                Said::Mine { text, images, .. } => Some((text.clone(), images.clone())),
                _ => None,
            })
            .expect("a message")
        })
    }
}

#[gpui_kit::test]
fn a_pasted_picture_goes_with_the_next_message_even_without_words(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.pastes_a_picture();
    assert_eq!((opened.over_the_field(), opened.typed().as_str()), (1, ""));
    opened.enter();
    assert_eq!(opened.over_the_field(), 0);
    let (words, images) = opened.sent();
    assert_eq!((words.as_str(), images.len()), ("", 1));
    assert_eq!(images[0].number, 1);
    assert_eq!(opened.live(|live| live.kept.title.clone()), "Picture 1");
    // The next one's number goes on, though the conversation no longer holds the first.
    opened.ends(FinishReason::Answered);
    opened.pastes_a_picture();
    opened.sends("And this?");
    let (words, images) = opened.sent();
    assert_eq!((words.as_str(), images[0].number), ("And this?", 2));
}

#[gpui_kit::test]
fn text_is_pasted_as_ever_and_a_file_goes_in_by_its_path(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened
        .visual
        .write_to_clipboard(ClipboardItem::new_string("some words".into()));
    opened.writes("");
    opened.visual.simulate_keystrokes("secondary-v");
    assert_eq!(opened.typed(), "some words");
    let folder = opened.live(|live| live.folder.clone());
    opened.drops(&[folder.join("src/a.rs"), PathBuf::from("/elsewhere/b.txt")]);
    assert_eq!(opened.typed(), "some words @src/a.rs /elsewhere/b.txt ");
    assert_eq!(opened.over_the_field(), 0);
}

#[gpui_kit::test]
fn a_dropped_document_goes_in_by_its_name_and_glut_says_what_it_is(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let dir = outside_for_tests();
    std::fs::create_dir_all(&dir).unwrap();
    opened.live(|live| reads(&live.parts.tools, &dir, &["read-pdf"]));
    let (bill, notes) = (dir.join("My bill.pdf"), dir.join("b.txt"));
    std::fs::write(&bill, "one\u{c}two").unwrap();
    opened.writes("What does");
    opened.drops(&[bill, notes.clone()]);
    let named = format!("What does {} \"document:My bill.pdf\" ", notes.display());
    assert_eq!(opened.typed(), named);
    assert_eq!(opened.told(), "My bill.pdf · 2 pages");
    assert!(
        opened
            .view
            .read_with(opened.visual, |view, _| view.being_read.is_empty())
    );

    // It is the session's, on the disk too, and no session deleted takes its copy along.
    let given = opened.live(|live| {
        live.keep();
        live.kept.documents.clone()
    });
    assert_eq!(given[0].name, "My bill.pdf");
    let held = opened
        .view
        .read_with(opened.visual, |view, _| view.held_files());
    assert!(held.contains(&given[0].path));
}

#[gpui_kit::test]
fn a_document_taken_back_while_it_is_read_is_nobodys(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let dir = outside_for_tests();
    std::fs::create_dir_all(&dir).unwrap();
    opened.live(|live| reads(&live.parts.tools, &dir, &["read-pdf"]));
    std::fs::write(dir.join("tax.pdf"), "one").unwrap();
    let given = Given::of(&[dir.join("tax.pdf")]);
    opened.view.update_in(opened.visual, |view, window, cx| {
        view.given(given, window, cx);
        view.being_read.clear();
    });
    opened.visual.run_until_parked();
    assert_eq!(opened.typed(), "");
    assert!(opened.live(|live| live.parts.tools.documents().list().is_empty()));
}

#[gpui_kit::test]
fn a_message_begun_takes_its_document_into_the_next_session(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let dir = outside_for_tests();
    std::fs::create_dir_all(&dir).unwrap();
    opened.live(|live| reads(&live.parts.tools, &dir, &["read-pdf"]));
    std::fs::write(dir.join("bill.pdf"), "one").unwrap();
    opened.drops(&[dir.join("bill.pdf")]);
    let had = opened.live(|live| live.parts.tools.documents().list());
    assert_eq!(had.len(), 1);
    let words = opened.view.update(opened.visual, |view, cx| {
        let Stage::Talking(live) = &view.stage else {
            panic!("no session");
        };
        let documents = live.parts.tools.documents().clone();
        view.names_along(&documents, cx);
        assert!(view.held_files().contains(&had[0].path));
        documents.set(Vec::new());
        view.takes_along("sum up document:bill.pdf".into())
    });
    assert_eq!(words, "sum up document:bill.pdf");
    assert_eq!(opened.live(|live| live.parts.tools.documents().list()), had);

    // Rubbed out before it is sent, nothing comes along any more.
    let left = |opened: &mut Opened| {
        opened
            .view
            .update(opened.visual, |view, _| view.along.len())
    };
    opened.view.update(opened.visual, |view, cx| {
        let Stage::Talking(live) = &view.stage else {
            panic!("no session");
        };
        let documents = live.parts.tools.documents().clone();
        view.names_along(&documents, cx);
    });
    assert_eq!(left(&mut opened), 1);
    opened.writes("something else");
    assert_eq!(left(&mut opened), 0);
}

#[gpui_kit::test]
fn a_document_chosen_with_at_is_told_of_too(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let dir = outside_for_tests();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("spec v2.pdf"), "one\u{c}two").unwrap();
    std::fs::write(dir.join("a.rs"), "fn a() {}").unwrap();
    opened.live(|live| {
        live.parts_alone().config.cwd = dir.clone();
        reads(&live.parts.tools, &dir, &["read-pdf"]);
    });
    opened.writes("@spec");
    opened.visual.run_until_parked();
    opened.enter();
    assert_eq!(opened.typed(), "@spec v2.pdf ");
    assert_eq!(opened.told(), "spec v2.pdf · 2 pages");
    let given = opened.live(|live| live.parts.tools.documents().list().len());
    assert_eq!(given, 0, "it stays where it is");
}

#[gpui_kit::test]
fn a_dropped_picture_that_is_none_says_so(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let folder = std::env::temp_dir().join(format!("glut-gui-drop-{}", std::process::id()));
    glut::own::goes_with_the_test(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let (good, bad) = (folder.join("good.png"), folder.join("bad.png"));
    std::fs::write(&good, drawn(image::ImageFormat::Png)).unwrap();
    std::fs::write(&bad, "no picture").unwrap();
    opened.drops(&[bad, good]);
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(opened.over_the_field(), 1);
    assert!(opened.told().starts_with("bad.png: "), "{}", opened.told());
}

#[gpui_kit::test]
fn a_model_that_sees_none_gets_none_and_the_message_stays(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.pastes_a_picture();
    opened.live(|live| live.engine.images = Some(false));
    opened.sends("Look");
    assert_eq!(opened.typed(), "Look");
    assert_eq!(opened.over_the_field(), 1);
    assert!(!opened.live(|live| live.busy()));
}

#[gpui_kit::test]
fn a_message_with_a_picture_waits_for_the_turn_and_comes_back_whole(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("Begin");
    opened.pastes_a_picture();
    opened.sends("Look at this");
    assert_eq!(opened.over_the_field(), 0);
    assert_eq!(opened.live(|live| live.waiting[0].pictures.len()), 1);
    // ⌥↑ takes it back: its words alone in the field, its picture over it.
    opened.visual.simulate_keystrokes("alt-up");
    opened.visual.run_until_parked();
    assert_eq!(opened.typed(), "Look at this");
    assert_eq!(opened.over_the_field(), 1);
    // A command of Glut's takes none.
    opened.sends("/thinking open");
    assert_eq!(opened.over_the_field(), 1);
    // Sent again it goes once the turn is over.
    opened.sends("Look at this");
    opened.ends(FinishReason::Answered);
    let (words, images) = opened.sent();
    assert_eq!((words.as_str(), images.len()), ("Look at this", 1));
}

#[gpui_kit::test]
fn a_picture_not_sent_yet_goes_with_the_owner_to_the_next_session(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.pastes_a_picture();
    opened.view.update(opened.visual, |view, cx| {
        assert!(!view.may_quit(cx), "it would be lost");
        view.quit_answer(false, cx);
        view.leave(Stage::Closed, cx);
    });
    assert_eq!(opened.over_the_field(), 1);
}

#[gpui_kit::test]
fn an_own_command_runs_beside_the_turn_and_only_a_single_bang_reaches_the_model(
    cx: &mut TestAppContext,
) {
    let mut opened = Opened::talking(cx);
    opened.sends("Begin");
    for (typed, tells) in [("!echo hi", true), ("!!echo hi", false)] {
        opened.sends(typed);
        let (id, alone) = opened.live(|live| match live.talk.said.last() {
            Some(Said::Own { call, alone }) => (call.id.clone(), *alone),
            other => panic!("{other:?}"),
        });
        assert_eq!(alone, !tells);
        let ran = Ran {
            ok: true,
            output: "hi\n".into(),
        };
        let command = "echo hi".to_owned();
        let before = opened.live(|live| live.pending.len());
        opened.view.update(opened.visual, |view, cx| {
            let report = Report::Shell {
                id,
                command,
                ran,
                to_model: tells,
            };
            view.report(report, cx);
        });
        assert_eq!(
            opened.live(|live| live.pending.len()) - before,
            usize::from(tells)
        );
        assert!(opened.live(|live| live.busy()), "the turn goes on");
        assert!(!opened.live(|live| live.runs_own()));
    }
}

#[gpui_kit::test]
fn an_own_command_is_asked_about_before_glut_quits_and_can_be_stopped(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("!sleep 60");
    opened.view.update(opened.visual, |view, cx| {
        assert!(!view.may_quit(cx));
        view.quit_answer(false, cx);
    });
    opened.visual.run_until_parked();
    let stop = opened.visual.debug_bounds("own-stop").expect("its key");
    opened
        .visual
        .simulate_click(stop.center(), Modifiers::default());
    opened.visual.run_until_parked();
    let state = opened.live(|live| match live.talk.said.last() {
        Some(Said::Own { call, .. }) => call.state,
        other => panic!("{other:?}"),
    });
    assert_eq!(state, CallState::Failed);
    assert!(opened.live(|live| !live.runs_own() && live.pending.is_empty()));
}

#[gpui_kit::test]
fn a_picture_waits_while_glut_works_for_itself(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.pastes_a_picture();
    opened.live(|live| {
        live.work = Some(Work::Compacting);
        live.cancel = Some(glut::Cancel::new());
    });
    opened.sends("Look");
    assert_eq!(opened.live(|live| live.waiting.len()), 1);
}

#[gpui_kit::test]
fn a_picture_that_is_never_read_holds_no_message_for_ever(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let coming = |id| super::attach::Coming {
        id,
        name: Some("shot.png".into()),
        drawn: None,
        _task: gpui_kit::Task::ready(()),
    };
    opened.view.update(opened.visual, |view, cx| {
        view.being_read.push(coming(7));
        cx.notify();
    });
    opened.sends("Look");
    assert_eq!(opened.typed(), "Look", "it comes in a moment");
    // Taken away, the message goes.
    opened.view.update(opened.visual, |view, cx| {
        assert_eq!(view.waiting_pictures(cx).len(), 1);
        view.being_read.clear();
    });
    opened.enter();
    assert_eq!(opened.sent().0, "Look");
}

#[gpui_kit::test]
fn many_pictures_leave_the_field_its_room(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    for _ in 0..12 {
        opened.pastes_a_picture();
    }
    for (width, height) in [(480., 360.), (600., 420.), (1100., 760.)] {
        opened
            .visual
            .simulate_resize(gpui_kit::size(px(width), px(height)));
        opened.visual.run_until_parked();
        let field = opened.visual.debug_bounds("field").expect("the field");
        assert!(field.bottom() <= px(height), "{width}x{height}: {field:?}");
    }
    // Every one of them can be brought up, a page at a time.
    let pages = opened.view.update(opened.visual, |view, cx| {
        let first = view.waiting_pictures(cx).len();
        assert!(first < 12 && first == view.most_pictures(cx));
        view.pictures_from = 11;
        view.waiting_pictures(cx).len()
    });
    assert_eq!(pages, 2, "the last one, and the way to the others");
}

#[gpui_kit::test]
fn what_waits_behind_a_command_waits_for_its_output(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("Begin");
    opened.live(|live| {
        live.wait("!echo it failed".into(), Vec::new());
        live.wait("Fix what failed".into(), Vec::new());
    });
    opened.ends(FinishReason::Answered);
    opened.live(|live| {
        assert!(live.awaits_output() && !live.busy());
        assert_eq!(live.waiting.len(), 1);
        assert_eq!(live.hold, crate::live::Hold::Own);
    });
    let id = opened.live(|live| {
        let own = live.talk.said.iter().rev().find_map(|said| match said {
            Said::Own { call, .. } => Some(call.id.clone()),
            _ => None,
        });
        own.expect("the command")
    });
    opened.told_of(Report::Shell {
        id,
        command: "echo it failed".into(),
        ran: Ran {
            ok: true,
            output: "it failed".into(),
        },
        to_model: true,
    });
    assert_eq!(opened.sent().0, "Fix what failed");
    let read = opened.live(|live| format!("{:?}", live.kept.conversation));
    assert!(read.contains("it failed"), "{read}");
}

#[gpui_kit::test]
fn a_deleted_session_leaves_the_pictures_still_needed(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.pastes_a_picture();
    let (image, home) = opened.view.read_with(opened.visual, |view, _| {
        (view.pictures[0].image.clone(), view.home.clone())
    });
    // An older session holds the same picture.
    let mut older = glut_app::store::Session::new(&home, "p", "m");
    older.title = "older".into();
    let mut message = glut::Message::user("look");
    message.images = vec![image.clone()];
    older.conversation = vec![message];
    older.save(&home).unwrap();
    let held = opened
        .view
        .read_with(opened.visual, |view, _| view.held_files());
    assert_eq!(held, std::slice::from_ref(&image.path));
    opened.view.update(opened.visual, |view, cx| {
        view.panel.update(cx, |panel, cx| {
            panel.delete(vec![older.id.clone()], Vec::new(), cx);
            panel.delete_now();
        });
    });
    assert!(image.path.is_file(), "it waits over the field");
}

#[gpui_kit::test]
fn a_paste_after_a_click_beside_the_field_goes_into_it(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened
        .visual
        .write_to_clipboard(ClipboardItem::new_string("some words".into()));
    opened.visual.update(|window, cx| window.blur(cx));
    opened.visual.simulate_keystrokes("secondary-v");
    opened.visual.run_until_parked();
    assert_eq!(opened.typed(), "some words");
}
