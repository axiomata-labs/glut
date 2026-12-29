//! What the owner does while another session is on its way into sight: nothing they wrote goes to the wrong one, and
//! none is lost without a word.

use std::path::PathBuf;
use std::time::Duration;

use glut::Mode;
use glut::paths::Real as _;
use glut_app::held::{By, Held};
use glut_app::session;
use glut_app::team::Helper;
use glut_app::worktree::testing::repo;
use gpui_kit::{ClipboardItem, ExternalPaths, FileDropEvent, Image, ImageFormat, TestAppContext};

use super::card_tests::{LOOKS, Opened};
use super::commands::Question;
use super::providers::Unmade;
use super::side::Where;
use super::side_tests::{BESIDE, Home, LEFT};
use super::team_tests::live_in;
use super::{PageKind, Stage};
use crate::live::tests::live;
use crate::panel::Asked;
use crate::pictures;

impl Opened<'_> {
    /// What stage the window is in, in a word.
    fn at_stage(&mut self) -> &'static str {
        self.view
            .read_with(self.visual, |view, _| match &view.stage {
                Stage::Talking(_) => "talking",
                Stage::Starting(_) => "starting",
                Stage::Closed => "closed",
                _ => "other",
            })
    }

    fn goes_there(&mut self, id: &str) {
        self.view
            .update(self.visual, |view, cx| view.go_there(id, cx));
        self.visual.run_until_parked();
    }

    /// The start of number `started` ended: with a session, or not.
    fn is_made(&mut self, started: u64, comes: bool) {
        self.view.update(self.visual, |view, cx| {
            let (reports, inbox) = tokio::sync::mpsc::unbounded_channel();
            let made = if comes {
                Ok(session::for_tests())
            } else {
                Err(Unmade::Why("no such model".into()))
            };
            view.built(started, made, reports, inbox, cx);
        });
        self.visual.run_until_parked();
    }

    /// The number of the start under way.
    fn start(&mut self) -> u64 {
        self.view.read_with(self.visual, |view, _| view.started)
    }

    /// A picture is given to the field, and `then` done before it was read.
    fn gives_a_picture(
        &mut self,
        then: impl FnOnce(&mut super::GlutWindow, &mut gpui_kit::Context<super::GlutWindow>) + 'static,
    ) {
        let bytes = pictures::tests::drawn(image::ImageFormat::Png);
        let picture = Image::from_bytes(ImageFormat::Png, bytes);
        let given = pictures::pasted(ClipboardItem::new_image(&picture), None).expect("a picture");
        self.view.update_in(self.visual, |view, window, cx| {
            view.given(given, window, cx);
            assert_eq!(view.being_read.len(), 1);
            then(view, cx);
        });
        self.visual.run_until_parked();
    }

    fn pictures(&mut self) -> usize {
        self.view
            .read_with(self.visual, |view, _| view.pictures.len())
    }

    /// Whether the panel's word `there` divides the window.
    fn opens_beside(&mut self, id: &str, project: PathBuf) {
        self.ask_window(Asked::There {
            id: id.to_owned(),
            project,
            way: Where::Beside,
        });
    }
}

/// A window on a repository, with `n` more sessions behind the one in it.
fn on_a_repository<'a>(
    name: &str,
    n: usize,
    cx: &'a mut TestAppContext,
) -> (Opened<'a>, Vec<String>, PathBuf) {
    let (home, project) = repo(name);
    std::fs::create_dir_all(&home).expect("a home");
    let root = home.parent().expect("a scratch folder").to_owned();
    let mut opened = Opened::with(home.real().expect("a home"), cx);
    let project = project.real().expect("a project");
    opened.view.update(opened.visual, |view, cx| {
        view.project = Some(project);
        view.leave(Stage::Talking(Box::new(live())), cx);
    });
    opened.visual.run_until_parked();
    let ids = opened.wide(n);
    (opened, ids, root)
}

/// The worktree on its way is made, or was called off.
fn tree_is_through(opened: &mut Opened) {
    for _ in 0..LOOKS {
        let makes = opened
            .view
            .read_with(opened.visual, |view, _| view.treeing.is_some());
        if !makes {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
        opened.visual.run_until_parked();
    }
    panic!("the worktree was never made");
}

#[gpui_kit::test]
fn a_worktree_on_its_way_divides_nothing_where_the_owner_goes_elsewhere(cx: &mut TestAppContext) {
    let (mut opened, ids, root) = on_a_repository("window-tree-elsewhere", 2, cx);
    // Alone, to one that runs behind the window.
    opened.view.update(opened.visual, |view, cx| {
        view.split("tree", cx).expect("on its way");
        view.go_there(&ids[1], cx);
    });
    opened.visual.run_until_parked();
    assert_eq!(opened.grid(&ids), "_");
    tree_is_through(&mut opened);
    assert_eq!(
        (opened.grid(&ids), opened.shown()),
        ("_".into(), ids[1].clone())
    );
    // Beside another, to that one: both stay where they are.
    opened.brings(&ids[0]);
    opened.strikes(BESIDE);
    let own = opened.shown();
    opened.view.update(opened.visual, |view, cx| {
        view.split("tree", cx).expect("on its way");
        assert!(view.tree_comes());
        view.go_there(&ids[0], cx);
        assert!(!view.tree_comes());
    });
    opened.visual.run_until_parked();
    let beside = if own == ids[1] { "_|1" } else { "_|2" };
    assert_eq!(opened.grid(&ids), beside);
    tree_is_through(&mut opened);
    assert_eq!(
        (opened.grid(&ids), opened.at_stage()),
        (beside.into(), "talking")
    );
    std::fs::remove_dir_all(root).ok();
}

#[gpui_kit::test]
fn nothing_is_sent_while_they_come_back(cx: &mut TestAppContext) {
    let mut home = Home::of(None, cx);
    let ids = home.ids.clone();
    // The third is still held where it ran last: the second stands in the window until it may be read.
    let held = Held::take(&home.opened_home(), &ids[2], By::Window);
    assert!(matches!(held, Ok(Some(_))));
    home.stands_again([&ids[0], &ids[1], &ids[2]]);
    assert!(home.stands_there());
    home.opened
        .view
        .update(home.opened.visual, |view, cx| view.go_there(&ids[0], cx));
    home.opened.writes("only for A");
    assert!(home.stands_there());
    assert_eq!(
        (home.opened.at_stage(), home.opened.shown()),
        ("talking", ids[1].clone())
    );
    home.opened.enter();
    assert_eq!(home.opened.typed(), "only for A");
    drop(held);
    let executor = home.opened.visual.executor();
    executor.advance_clock(Duration::from_secs(1));
    home.all_come();
    let sent = home.opened.view.read_with(home.opened.visual, |view, _| {
        let each = view.each_live().map(|live| live.talk.mine_sent().len());
        each.sum::<usize>()
    });
    assert_eq!(sent, 0);
    // They are through: it stands in the field of the one the owner went to, and goes there.
    assert_eq!(home.opened.shown(), ids[0]);
    assert_eq!(home.opened.typed(), "only for A");
    assert_eq!(home.grid(), "_|1 2");
    home.opened.enter();
    let sent = home.opened.live(|live| live.talk.mine_sent());
    assert_eq!(sent, ["only for A"]);
}

#[gpui_kit::test]
fn a_picture_still_being_read_stays_with_the_session_it_was_given_to(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.writes("look at this");
    opened.gives_a_picture(|view, cx| view.split_key(Where::Beside, cx));
    assert_eq!((opened.shown(), opened.pictures()), (ids[1].clone(), 0));
    opened.brings(&ids[0]);
    assert_eq!(
        (opened.typed(), opened.pictures()),
        ("look at this".into(), 1)
    );
    // One given to a session that ends before it was read is nobody's.
    opened.brings(&ids[1]);
    let own = ids[1].clone();
    opened.gives_a_picture(move |view, cx| view.close_or_ask(&own, true, cx));
    opened.view.update(opened.visual, |view, cx| {
        // It is all that was begun there, and enough to ask.
        assert!(matches!(view.asking, Some(Question::Close(_))));
        view.close_answer(true, cx);
    });
    opened.visual.run_until_parked();
    assert_eq!((opened.shown(), opened.pictures()), (ids[0].clone(), 1));
}

#[gpui_kit::test]
fn a_document_still_being_read_stays_with_the_session_it_was_given_to(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.writes("look at");
    let downloads = glut_app::session::outside_for_tests();
    std::fs::create_dir_all(&downloads).unwrap();
    let bill = downloads.join("left.pdf");
    std::fs::write(&bill, "one").unwrap();
    let given = pictures::Given::of(std::slice::from_ref(&bill));
    opened.view.update_in(opened.visual, |view, window, cx| {
        view.given(given, window, cx);
        assert_eq!(view.being_read.len(), 1);
        view.split_key(Where::Beside, cx);
    });
    opened.visual.run_until_parked();
    assert_eq!(opened.shown(), ids[1]);
    assert!(!opened.told().contains("/plugins add"), "{}", opened.told());
    assert_eq!(opened.typed(), "");
    opened.brings(&ids[0]);
    assert_eq!(opened.typed(), format!("look at {} ", bill.display()));
    assert!(opened.told().contains("/plugins add"), "{}", opened.told());
}

#[gpui_kit::test]
fn what_was_begun_before_an_earlier_message_came_back_stays_with_its_session(
    cx: &mut TestAppContext,
) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.sends("/split");
    opened.splits("off").expect("alone again");
    opened.brings(&ids[0]);
    opened.writes("begun for the first");
    opened.strikes("home");
    opened.strikes("up");
    assert_eq!(opened.typed(), "/split");
    opened.enter();
    assert_eq!(
        (opened.shown(), opened.typed()),
        (ids[1].clone(), String::new())
    );
    opened.brings(&ids[0]);
    assert_eq!(opened.typed(), "begun for the first");
}

#[gpui_kit::test]
fn one_that_starts_beside_goes_on_as_the_owner_goes_to_its_neighbour(cx: &mut TestAppContext) {
    let mut home = Home::of(None, cx);
    let (first, kept, project) = (
        home.ids[3].clone(),
        home.ids[1].clone(),
        home.project.clone(),
    );
    home.opened.live(|live| live.wrote = true);
    // A new one, and one that is kept.
    home.opened.splits("here").expect("begun");
    assert_eq!((home.opened.at_stage(), &*home.grid()), ("starting", "3|_"));
    let started = home.opened.start();
    home.opened.strikes(LEFT);
    assert_eq!(
        (home.opened.shown(), home.opened.at_stage()),
        (first.clone(), "talking")
    );
    let place = home.grid();
    assert!(place.starts_with("_|starting"), "{place}");
    // Going there does nothing yet, nor does its neighbour's end take the window away.
    home.opened.writes("for the first");
    home.opened.is_made(started, true);
    let new = home.opened.view.read_with(home.opened.visual, |view, _| {
        let mut new = view.each_live().map(|live| live.kept.id.clone());
        new.find(|id| *id != first).expect("it runs")
    });
    home.ids.push(new.clone());
    assert_eq!(home.grid(), "_|4");
    assert_eq!(
        (home.opened.shown(), home.opened.typed()),
        (first.clone(), "for the first".into())
    );
    home.opened.goes_there(&new);
    assert_eq!(
        (home.opened.shown(), home.opened.typed()),
        (new.clone(), String::new())
    );
    home.opened.opens_beside(&kept, project);
    assert_eq!(
        (home.opened.at_stage(), &*home.grid()),
        ("starting", "3|4|_")
    );
    let started = home.opened.start();
    home.opened.goes_there(&first);
    assert_eq!(home.grid(), "_|4|1");
    // One that does not come leaves no place behind.
    home.opened.is_made(started, false);
    assert_eq!((&*home.grid(), home.opened.shown()), ("_|4", first));
}

#[gpui_kit::test]
fn one_put_out_of_sight_while_it_starts_does_not_come(cx: &mut TestAppContext) {
    let mut home = Home::of(None, cx);
    let first = home.ids[3].clone();
    home.opened.live(|live| live.wrote = true);
    home.opened.splits("here").expect("begun");
    let started = home.opened.start();
    home.opened.goes_there(&first);
    home.opened.splits("off").expect("alone");
    home.opened.is_made(started, true);
    let run = home
        .opened
        .view
        .read_with(home.opened.visual, |view, _| view.each_live().count());
    assert_eq!((run, &*home.grid()), (1, "_"));
}

#[gpui_kit::test]
fn the_window_never_stands_empty_where_its_neighbour_only_starts(cx: &mut TestAppContext) {
    let mut home = Home::of(None, cx);
    let first = home.ids[3].clone();
    home.opened.live(|live| live.wrote = true);
    home.opened.splits("here").expect("begun");
    home.opened.goes_there(&first);
    home.opened.view.update(home.opened.visual, |view, cx| {
        view.project = Some(home.project.clone());
        view.close_or_ask(&first, true, cx);
    });
    home.opened.visual.run_until_parked();
    assert_eq!(
        home.opened.at_stage(),
        "starting",
        "a new one, for none runs"
    );
}

#[gpui_kit::test]
fn alone_again_none_comes_back_any_more(cx: &mut TestAppContext) {
    let mut home = Home::of(None, cx);
    let ids = home.ids.clone();
    home.stands_again([&ids[0], &ids[1], &ids[2]]);
    assert!(home.stands_there());
    home.opened
        .view
        .update(home.opened.visual, |view, cx| view.stand_alone(cx));
    home.all_come();
    assert_eq!(home.grid(), "_");
    assert!(!home.opened.runs(&ids[2]));
}

#[gpui_kit::test]
fn whoever_looks_something_up_while_they_come_back_stays_there(cx: &mut TestAppContext) {
    let mut home = Home::of(None, cx);
    let ids = home.ids.clone();
    home.stands_again([&ids[0], &ids[1], &ids[2]]);
    assert!(home.stands_there());
    home.opened.view.update(home.opened.visual, |view, cx| {
        view.go_page(PageKind::Settings, cx);
    });
    home.all_come();
    let page = home
        .opened
        .view
        .read_with(home.opened.visual, |view, _| view.page);
    assert!(page == PageKind::Settings);
    assert_eq!(home.grid(), "0|1 _");
    // A session the owner opens themselves does show itself.
    home.opened.brings(&ids[0]);
    let page = home
        .opened
        .view
        .read_with(home.opened.visual, |view, _| view.page);
    assert!(page == PageKind::Conversation);
}

#[gpui_kit::test]
fn what_is_begun_for_a_helper_is_named_before_it_ends_with_its_lead(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.view.update(opened.visual, |view, _| {
        let id = view.live_of(&ids[1]).expect("it runs").seat.id;
        let lead = view.live_of(&ids[0]).expect("it runs").seat.id;
        let copy = None;
        view.team.helpers.push(Helper {
            id,
            lead,
            copy,
            sits: None,
        });
    });
    let named = |opened: &mut Opened| {
        opened.view.read_with(opened.visual, |view, cx| {
            let begun = view.goes(&ids[0], cx).says();
            begun.contains(crate::texts::t().close_waits)
        })
    };
    opened.strikes(BESIDE);
    assert!(!named(&mut opened));
    // In the field, and while the window is elsewhere.
    opened.writes("begun for the helper");
    assert!(named(&mut opened));
    opened.brings(&ids[0]);
    assert!(named(&mut opened));
}

#[gpui_kit::test]
fn a_file_let_go_over_a_neighbour_is_given_to_it(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.strikes(BESIDE);
    opened.writes("mine");
    let position = opened.place_of(&ids[0]).expect("in sight").center();
    let paths = ExternalPaths([PathBuf::from("/elsewhere/b.txt")].into_iter().collect());
    let enters = FileDropEvent::Entered { position, paths };
    opened.visual.simulate_event(enters);
    opened.visual.run_until_parked();
    let falls = FileDropEvent::Submit { position };
    opened.visual.simulate_event(falls);
    opened.visual.run_until_parked();
    assert_eq!(opened.shown(), ids[0]);
    assert!(
        opened.typed().contains("/elsewhere/b.txt"),
        "{}",
        opened.typed()
    );
    opened.brings(&ids[1]);
    assert_eq!(opened.typed(), "mine");
}

#[gpui_kit::test]
fn a_new_one_in_the_same_folder_plays_the_role_it_was_asked_in(cx: &mut TestAppContext) {
    let mut home = Home::of(None, cx);
    let project = home.project.clone();
    home.opened.view.update(home.opened.visual, |view, cx| {
        let mut first = live_in(Mode::AcceptEdits);
        first.wrote = true;
        // Its own too: the window's is the shown session's after going there and back.
        first.kept.cwd.clone_from(&project);
        first.kept.project = Some(project.clone());
        view.leave(Stage::Talking(Box::new(first)), cx);
        view.project = Some(project);
    });
    for words in ["here as reviewer", "as reviewer", "new as reviewer"] {
        home.opened.splits(words).expect("begun");
        let role = home
            .opened
            .view
            .read_with(home.opened.visual, |view, _| match &view.stage {
                Stage::Starting(wanted) => wanted.role.clone(),
                _ => None,
            });
        assert_eq!(role.as_deref(), Some("reviewer"), "{words}");
        let first = home.opened.view.read_with(home.opened.visual, |view, _| {
            view.behind.last().map(|one| one.live.kept.id.clone())
        });
        home.opened.goes_there(&first.expect("beside it"));
        home.opened.splits("off").expect("alone");
    }
}

#[gpui_kit::test]
fn a_session_is_found_by_its_name_whatever_the_words_of_the_command(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(2);
    opened.view.update(opened.visual, |view, _| {
        for (id, title) in [(&ids[1], "tree house"), (&ids[2], "as nobody")] {
            view.live_of(id).expect("it runs").kept.title = title.to_owned();
        }
    });
    opened.splits("tree house").expect("the one called so");
    assert_eq!(opened.shown(), ids[1]);
    opened.splits("as nobody").expect("the one called so");
    assert_eq!(opened.shown(), ids[2]);
}

#[gpui_kit::test]
fn what_glut_asked_about_a_secret_stays_with_its_session(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.strikes(BESIDE);
    opened.view.update(opened.visual, |view, cx| {
        view.ask_owner(Question::Secrets {
            words: "my key is s3cret".into(),
            kinds: vec!["a key".to_owned()],
            how: super::commands::How::Now,
        });
        // What leads elsewhere while the question stands.
        view.bring(&ids[0], cx);
    });
    opened.visual.run_until_parked();
    assert_eq!(
        (opened.shown(), opened.typed()),
        (ids[0].clone(), String::new())
    );
    opened.brings(&ids[1]);
    assert_eq!(opened.typed(), "my key is s3cret");
}

/// Two stand together, and the window grows too narrow for both: ⌘W and `/swap` mean what the owner sees.
#[gpui_kit::test]
fn one_there_is_no_room_for_is_neither_closed_to_nor_swapped_with(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.measures(1700., 900.);
    let ids = opened.wide(1);
    opened.strikes(BESIDE);
    let own = opened.shown();
    let sees_both = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, _| view.is_split())
    };
    assert!(sees_both(&mut opened));
    opened.measures(620., 900.);
    assert!(!sees_both(&mut opened));
    opened.view.update(opened.visual, |view, cx| {
        for which in ["", "1", "2"] {
            assert!(view.swap_sides(which, cx).is_err(), "{which:?}");
        }
        assert!(!view.close_side(cx), "the window goes");
    });
    assert_eq!(opened.shown(), own);

    // One that could not be made is no session to put away: its neighbour has the window.
    opened.measures(1700., 900.);
    opened.view.update(opened.visual, |view, cx| {
        view.stage = Stage::Failed {
            reason: "no such model".into(),
            wanted: None,
        };
        assert!(view.close_side(cx));
    });
    opened.visual.run_until_parked();
    assert_eq!(opened.shown(), ids[0]);
    assert!(!sees_both(&mut opened));
}

#[gpui_kit::test]
fn closing_puts_the_one_with_the_keys_out_of_sight_and_the_window_last(cx: &mut TestAppContext) {
    let mut home = Home::of(None, cx);
    let first = home.ids[3].clone();
    home.opened.live(|live| live.wrote = true);
    let closes = |home: &mut Home| {
        let one = home
            .opened
            .view
            .update(home.opened.visual, |view, cx| view.close_side(cx));
        home.opened.visual.run_until_parked();
        one
    };
    assert!(!closes(&mut home), "alone, the window goes");
    home.opened.splits("here").expect("begun");
    let started = home.opened.start();
    home.opened.goes_there(&first);
    assert!(closes(&mut home), "its neighbour only starts");
    assert_eq!(home.opened.shown(), first);
    home.opened.is_made(started, true);
    home.opened.writes("begun");
    assert!(closes(&mut home));
    assert_ne!(home.opened.shown(), first);
    assert_eq!(home.grid(), "_");
    assert!(home.opened.runs(&first), "it goes on out of sight");
    assert_eq!(home.opened.typed(), "");
    home.opened.brings(&first);
    assert_eq!(home.opened.typed(), "begun");
    // Another page goes first, however many sessions are in sight behind it.
    home.opened.view.update(home.opened.visual, |view, cx| {
        view.go_page(PageKind::Settings, cx)
    });
    assert!(closes(&mut home), "back to the conversation");
    let page = |view: &super::GlutWindow| view.page == PageKind::Conversation;
    assert!(
        home.opened
            .view
            .read_with(home.opened.visual, |view, _| page(view))
    );
    assert_eq!(home.opened.shown(), first);
    assert!(!closes(&mut home));
}
