//! Several sessions in sight in a real window of GPUI's: where each stands, how the window goes from one to another,
//! and what stays with whom.

use std::path::PathBuf;

use glut::Mode;
use glut::paths::Real as _;
use glut_app::own_copy::Copy;
use glut_app::session::{self, Report};
use glut_app::store::Session;
use glut_app::team::Helper;
use glut_app::worktree::testing::repo;
use glut_app::worktree::{Repo, Tree};
use gpui_kit::{Bounds, Modifiers, MouseButton, Pixels, TestAppContext, px, size};

use super::behind::MOST_LOOKS;
use super::card_tests::{LOOKS, Opened, scratch};
use super::side::{To, Where};
use super::team_tests::live_in;
use super::{PageKind, Stage};
use crate::live::tests::{full, live};
use crate::live::{Live, Wanted};
use crate::look;
use crate::panel::Asked;
use crate::stood::{Seat, Stood};

const MAC: bool = cfg!(target_os = "macos");
pub(super) const BESIDE: &str = if MAC { "cmd-d" } else { "alt-d" };
const UNDER: &str = if MAC { "cmd-shift-d" } else { "alt-shift-d" };
pub(super) const LEFT: &str = if MAC { "cmd-alt-left" } else { "alt-h" };
const UP: &str = if MAC { "cmd-alt-up" } else { "alt-k" };

impl Opened<'_> {
    /// The window `w` by `h` px large.
    pub(super) fn measures(&mut self, w: f32, h: f32) {
        self.visual.simulate_resize(size(px(w), px(h)));
        self.visual.run_until_parked();
    }

    /// The sessions as they stand, each by its number in `ids`, the window's own as `_`.
    pub(super) fn grid(&mut self, ids: &[String]) -> String {
        let said = self
            .view
            .read_with(self.visual, |view, _| view.sides.said());
        let numbered = ids.iter().enumerate();
        numbered.fold(said, |said, (n, id)| said.replace(id, &n.to_string()))
    }

    /// Whether the session `id` is seen beside the window's own.
    fn sees(&mut self, id: &str) -> bool {
        self.view
            .read_with(self.visual, |view, _| view.in_sight(id))
    }

    pub(super) fn clicks_at(&mut self, at: gpui_kit::Point<Pixels>) {
        self.visual.simulate_click(at, Modifiers::default());
        self.visual.run_until_parked();
    }

    /// Drags what lies at `from` by `x` and `y` px.
    fn drags(&mut self, from: gpui_kit::Point<Pixels>, x: f32, y: f32) {
        let none = Modifiers::default();
        self.visual.simulate_mouse_move(from, None, none);
        self.visual
            .simulate_mouse_down(from, MouseButton::Left, none);
        for part in [0.2, 0.6, 1.] {
            let to = from + gpui_kit::point(px(x * part), px(y * part));
            self.visual.simulate_mouse_move(to, MouseButton::Left, none);
            self.visual.run_until_parked();
        }
        let to = from + gpui_kit::point(px(x), px(y));
        self.visual.simulate_mouse_up(to, MouseButton::Left, none);
        self.visual.run_until_parked();
    }

    /// The session `id` opened from the panel.
    pub(super) fn opens(&mut self, id: &str) {
        self.ask_window(Asked::Open {
            id: id.to_owned(),
            project: full("/tmp"),
            find: None,
        });
    }

    /// A window with room for several, `n` more sessions behind the one in it; their ids, that one's first.
    pub(super) fn wide(&mut self, n: usize) -> Vec<String> {
        self.visual.simulate_resize(size(px(2400.), px(1400.)));
        let mut ids = vec![self.shown()];
        for _ in 0..n {
            let mut other = live();
            other.wrote = true;
            ids.push(other.kept.id.clone());
            self.view.update(self.visual, |view, _| {
                view.put_behind(Box::new(other), None, None);
            });
        }
        self.live(|live| live.wrote = true);
        self.visual.run_until_parked();
        ids
    }

    /// Where the session `id` stands, or — the window's own — its field.
    pub(super) fn place_of(&mut self, id: &str) -> Option<Bounds<Pixels>> {
        let selector: &'static str = Box::leak(format!("side-{id}").into_boxed_str());
        self.visual.debug_bounds(selector)
    }

    pub(super) fn splits(&mut self, words: &str) -> Result<(), String> {
        let said = self
            .view
            .update(self.visual, |view, cx| view.split(words, cx));
        self.visual.run_until_parked();
        said
    }
}

#[gpui_kit::test]
fn another_stands_beside_and_a_third_under_it_and_a_click_goes_there(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(2);
    opened.strikes(BESIDE);
    // The one left last came, at the right of the one the window had.
    assert_eq!(opened.shown(), ids[2]);
    let first = opened.place_of(&ids[0]).expect("it stays in sight");
    let field = opened.visual.debug_bounds("field").expect("the field");
    assert!(first.right() <= field.left(), "{first:?} {field:?}");

    opened.strikes(UNDER);
    assert_eq!(opened.shown(), ids[1]);
    let above = opened.place_of(&ids[2]).expect("the second stays too");
    let field = opened.visual.debug_bounds("field").expect("the field");
    assert!(above.bottom() <= field.top(), "{above:?} {field:?}");
    assert!(above.left() >= first.right());

    // A click into one makes it the window's: the others stand where they stood.
    let at = first.center();
    opened.visual.simulate_click(at, Modifiers::default());
    opened.visual.run_until_parked();
    assert_eq!(opened.shown(), ids[0]);
    // The keys go there with it.
    opened.visual.simulate_input("on");
    assert_eq!(opened.typed(), "on");
    let field = opened.visual.debug_bounds("field").expect("the field");
    assert!(field.right() <= above.left());
    let still = opened.place_of(&ids[2]).expect("where it stood");
    // The widths are shared out anew, to a rounded pixel.
    assert!((still.left() - above.left()).abs() < px(2.));
    assert!((still.right() - above.right()).abs() < px(2.));
    let under = opened.place_of(&ids[1]).expect("under it");
    assert!(under.top() >= above.bottom());

    // The keys go the same ways.
    opened
        .view
        .update(opened.visual, |view, cx| view.go_to_side(To::Right, cx));
    opened.visual.run_until_parked();
    assert_eq!(opened.shown(), ids[2]);
    opened.strikes(LEFT);
    assert_eq!(opened.shown(), ids[0]);
    opened.strikes(UP);
    assert_eq!(opened.shown(), ids[0], "nothing stands above it");
}

#[gpui_kit::test]
fn words_marked_in_another_leave_the_window_where_it_is(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.strikes(BESIDE);
    let other = opened.place_of(&ids[0]).expect("beside");
    let (from, to) = (
        other.center(),
        other.center() + gpui_kit::point(px(60.), px(0.)),
    );
    let none = Modifiers::default();
    opened
        .visual
        .simulate_mouse_down(from, MouseButton::Left, none);
    opened
        .visual
        .simulate_mouse_move(to, MouseButton::Left, none);
    opened.visual.simulate_mouse_up(to, MouseButton::Left, none);
    opened.visual.run_until_parked();
    assert_eq!(opened.shown(), ids[1]);
}

#[gpui_kit::test]
fn what_is_being_written_stays_with_its_session(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.writes("for the first");
    opened.strikes(BESIDE);
    assert_eq!(opened.typed(), "");
    opened.writes("for the second");
    opened.brings(&ids[0]);
    assert_eq!(opened.typed(), "for the first");
    opened.brings(&ids[1]);
    assert_eq!(opened.typed(), "for the second");

    // Taken away it keeps its words, and does not end by itself for them.
    opened.view.update(opened.visual, |view, cx| {
        view.put_away(&ids[0], cx);
        view.live_of(&ids[0]).expect("it runs").wrote = false;
        for _ in 0..=MOST_LOOKS {
            view.look_behind(cx);
        }
        assert!(view.goes(&ids[0], cx).waits);
    });
    assert!(opened.place_of(&ids[0]).is_none());
    assert!(opened.runs(&ids[0]));
}

#[gpui_kit::test]
fn one_in_sight_rests_as_long_as_it_is_seen_and_asks_without_a_word_over_the_page(
    cx: &mut TestAppContext,
) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.strikes(BESIDE);
    opened.view.update(opened.visual, |view, cx| {
        for _ in 0..=MOST_LOOKS {
            view.look_behind(cx);
        }
    });
    assert!(opened.runs(&ids[0]));
    let _answer = opened.asks_of(&ids[0], "cargo test");
    opened.view.read_with(opened.visual, |view, _| {
        assert!(view.asked_again.is_none(), "it is seen to wait");
        assert!(view.in_sight(&ids[0]));
        assert_eq!(view.runs().beside, [ids[0].clone()]);
    });
    // The pill counts only those nobody sees.
    opened
        .view
        .update(opened.visual, |view, cx| assert!(view.rest(cx).is_none()));
    // On another page it is not.
    opened.view.update(opened.visual, |view, cx| {
        view.go_page(super::PageKind::Changes, cx);
        assert!(!view.in_sight(&ids[0]));
        assert_eq!(view.rest(cx).map(|rest| rest.count), Some(1));
    });
}

#[gpui_kit::test]
fn the_window_goes_on_with_the_neighbour_where_its_own_session_ends(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(2);
    opened.strikes(BESIDE);
    let own = opened.shown();
    assert_eq!(own, ids[2]);
    opened
        .view
        .update(opened.visual, |view, cx| view.end_running(&own, cx));
    opened.visual.run_until_parked();
    assert_eq!(opened.shown(), ids[0], "not the one nobody saw");
    opened
        .view
        .read_with(opened.visual, |view, _| assert!(!view.is_split()));
}

#[gpui_kit::test]
fn nothing_comes_where_there_is_no_room_and_what_was_there_comes_back(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    let texts = crate::texts::t();
    for (w, h, words, reason) in [
        (700., 1400., "", texts.split_narrow),
        (2400., 500., "below", texts.split_low),
        // Where neither way is any, nobody is sent from one to the other.
        (700., 500., "", texts.split_full),
        (700., 500., "below", texts.split_full),
    ] {
        opened.measures(w, h);
        assert_eq!(opened.splits(words), Err(reason.into()), "{w}×{h}");
    }
    assert_eq!(opened.shown(), ids[0]);

    opened.visual.simulate_resize(size(px(2400.), px(1400.)));
    opened.visual.run_until_parked();
    opened.splits("below").unwrap();
    assert!(opened.place_of(&ids[0]).is_some());
    opened.visual.simulate_resize(size(px(700.), px(500.)));
    opened.visual.run_until_parked();
    assert!(opened.place_of(&ids[0]).is_none());
    opened.visual.simulate_resize(size(px(2400.), px(1400.)));
    opened.visual.run_until_parked();
    assert!(opened.place_of(&ids[0]).is_some());
    opened.splits("off").unwrap();
    assert!(opened.place_of(&ids[0]).is_none() && opened.runs(&ids[0]));
}

#[gpui_kit::test]
fn a_new_one_comes_beside_and_two_trade_places(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    let unknown = opened.splits("nobody").unwrap_err();
    assert!(unknown.contains("nobody"), "{unknown}");
    opened.view.update(opened.visual, |view, cx| {
        assert!(view.swap_sides("", cx).is_err(), "it stands alone");
        view.project = Some(std::env::temp_dir());
    });
    opened.splits("new").unwrap();
    opened.view.read_with(opened.visual, |view, _| {
        assert!(
            !matches!(&view.stage, Stage::Talking(_)),
            "a new one begins"
        );
        assert!(view.in_sight(&ids[0]));
    });
    // The panel's word on one that runs.
    let there = |way| Asked::There {
        id: ids[1].clone(),
        project: "/tmp".into(),
        way,
    };
    opened.ask_window(there(Where::Under));
    assert_eq!(opened.shown(), ids[1]);
    opened.view.update(opened.visual, |view, cx| {
        assert!(view.swap_sides("9", cx).is_err());
        view.swap_sides("1", cx).unwrap();
        view.go_to_side(To::Right, cx);
    });
    opened.visual.run_until_parked();
    assert_eq!(opened.shown(), ids[0]);
}

#[gpui_kit::test]
fn what_one_in_sight_says_is_drawn_as_it_comes(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.strikes(BESIDE);
    let id = ids[0].clone();
    opened.view.update(opened.visual, |view, _| {
        view.live_of(&id).expect("it runs").begin("go", Vec::new());
    });
    opened.hears(
        &id,
        Report::Event(glut::Event::TextDelta {
            turn: 1,
            text: "Hello".into(),
        }),
    );
    opened.view.read_with(opened.visual, |view, _| {
        assert!(view.works_beside());
        assert!(view.clock.is_some(), "its time goes on");
    });
}

#[gpui_kit::test]
fn a_click_into_one_that_asks_gives_the_keys_to_its_card(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.strikes(BESIDE);
    let _answer = opened.asks_of(&ids[0], "cargo test");
    let at = opened.place_of(&ids[0]).expect("beside").center();
    opened.visual.simulate_click(at, Modifiers::default());
    opened.visual.run_until_parked();
    assert_eq!(opened.shown(), ids[0]);
    // The click answers nothing, and the field takes no letter meant for the card.
    opened.visual.simulate_input("x");
    assert_eq!(opened.typed(), "");
    opened.live(|live| assert!(live.asks.first().is_some()));
}

#[gpui_kit::test]
fn what_stood_together_is_offered_at_the_next_start_and_comes_back_as_it_was(
    cx: &mut TestAppContext,
) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(3);
    for keys in [BESIDE, BESIDE, UNDER] {
        opened.strikes(keys);
    }
    let stood = opened.view.update(opened.visual, |view, cx| {
        // Where the sessions work, as the panel names it; Windows has no such folder.
        let project = full("/tmp");
        view.project = Some(project.real().unwrap_or(project));
        view.keep_sides();
        assert!(view.all_in_sight().len() == 3, "all but its own");
        // The next start: a new session, and the others where nobody sees them.
        view.stand_alone(cx);
        Stood::read(&view.home).expect("kept as it closed")
    });
    let at = |stood: &Stood| -> Vec<Vec<String>> {
        let column = |column: &Vec<_>| column.iter().map(id_of).collect();
        stood.columns.iter().map(column).collect()
    };
    let columns = [
        vec![ids[0].clone()],
        vec![ids[3].clone()],
        vec![ids[2].clone(), ids[1].clone()],
    ];
    assert_eq!(at(&stood), columns);
    assert_eq!(stood.own, ids[1]);

    opened.view.update(opened.visual, |view, cx| {
        let own = live();
        let now = std::mem::replace(&mut view.stage, Stage::Talking(Box::new(own)));
        let Stage::Talking(before) = now else {
            panic!("one ran");
        };
        view.put_behind(before, None, None);
        view.offers_again(stood.clone());
        cx.notify();
    });
    opened.visual.run_until_parked();
    assert!(opened.visual.debug_bounds("stood-together").is_some());
    opened
        .view
        .update(opened.visual, |view, cx| view.stand_again(cx));
    opened.visual.run_until_parked();
    assert_eq!(opened.shown(), ids[1]);
    assert!(opened.visual.debug_bounds("stood-together").is_none());
    opened.view.update(opened.visual, |view, cx| {
        view.keep_sides();
        assert_eq!(Stood::read(&view.home), Some(stood));
        // Closed alone, nothing is offered.
        view.stand_alone(cx);
        view.keep_sides();
        assert_eq!(Stood::read(&view.home), None);
    });
}

fn id_of(seat: &crate::stood::Seat) -> String {
    seat.id.clone()
}

#[gpui_kit::test]
fn an_entry_of_a_neighbours_list_is_meant_for_the_neighbour(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.sends("/cache");
    opened.strikes(BESIDE);
    assert_eq!(opened.shown(), ids[1]);
    let said = |opened: &mut Opened, id: &str| {
        let live = opened.view.update(opened.visual, |view, _| {
            view.live_of(id).map(|live| live.talk.said.len())
        });
        live.expect("it runs")
    };
    let before = (said(&mut opened, &ids[0]), said(&mut opened, &ids[1]));
    let entry = opened
        .visual
        .debug_bounds("entry")
        .expect("the neighbour's list");
    opened.clicks_at(entry.center());
    // The window is there now, and the other one heard nothing of it.
    assert_eq!(opened.shown(), ids[0]);
    assert!(said(&mut opened, &ids[0]) > before.0);
    assert_eq!(said(&mut opened, &ids[1]), before.1);
}

/// An entry of the neighbour's list that goes on to another session: the window is in three of them in one go, and
/// what was begun in each stays there.
#[gpui_kit::test]
fn an_entry_that_leads_on_from_the_neighbour_mixes_no_drafts(cx: &mut TestAppContext) {
    for here in ["for one", ""] {
        let mut opened = Opened::talking(cx);
        let ids = opened.wide(2);
        opened.writes("for zero");
        opened.strikes(BESIDE);
        let one = opened.shown();
        let third = ids.iter().find(|id| **id != one && **id != ids[0]);
        let third = third.expect("one nobody sees").clone();
        opened.writes(here);
        let project = std::path::PathBuf::from("/nowhere");
        let does = crate::talk::Does::Opens {
            id: third.clone(),
            project,
            find: None,
        };
        opened
            .view
            .update(opened.visual, |view, cx| view.pick(Some(&ids[0]), does, cx));
        opened.visual.run_until_parked();
        let stands = |opened: &mut Opened| (opened.shown(), opened.typed());
        assert_eq!(stands(&mut opened), (third, String::new()));
        opened.brings(&ids[0]);
        assert_eq!(opened.typed(), "for zero");
        opened.brings(&one);
        assert_eq!(opened.typed(), here);
    }
}

#[gpui_kit::test]
fn a_command_that_runs_in_a_neighbour_is_stopped_there(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.sends("!sleep 60");
    opened.strikes(BESIDE);
    let stop = opened.visual.debug_bounds("own-stop").expect("its key");
    opened.clicks_at(stop.center());
    let runs = opened.view.update(opened.visual, |view, _| {
        view.live_of(&ids[0]).map(|live| live.runs_own())
    });
    assert_eq!((runs, opened.shown()), (Some(false), ids[1].clone()));
}

#[gpui_kit::test]
fn there_is_room_beside_wherever_the_panel_may_fold_for_it(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    let home = scratch("room-beside");
    opened.visual.update(|_, cx| look::start(home, cx));
    for (width, overview) in [(860., false), (1100., false), (1100., true), (1440., true)] {
        opened.measures(width, 760.);
        let size = size(px(width), px(760.));
        opened.visual.update(|_, cx| look::fit(size, cx));
        opened
            .view
            .update(opened.visual, |view, cx| view.fold_overview(!overview, cx));
        opened.visual.run_until_parked();
        let before = opened.shown();
        assert_eq!(opened.splits(""), Ok(()), "{width} {overview}");
        assert!(opened.sees(&before), "{width} {overview}");
        // The overview called for meanwhile, or a question about a change, leaves the neighbour where it is.
        opened
            .view
            .update(opened.visual, |view, cx| view.toggle_overview(cx));
        opened.visual.run_until_parked();
        assert!(opened.sees(&before), "{width} {overview}");
        opened
            .view
            .update(opened.visual, |view, cx| view.toggle_overview(cx));
        opened.splits("off").expect("alone again");
        opened.brings(&ids[0]);
    }
}

#[gpui_kit::test]
fn seven_are_the_most(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.wide(7);
    for words in ["", "", "", "below", "below"] {
        assert_eq!(opened.splits(words), Ok(()), "{words:?}");
    }
    opened.strikes(LEFT);
    assert_eq!(opened.splits("below"), Ok(()));
    let more = opened.splits("below").expect_err("seven stand there");
    assert_eq!(more, crate::texts::t().split_most);
}

#[gpui_kit::test]
fn what_is_begun_for_one_never_mixes_with_anothers(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(2);
    opened.writes("for zero");
    opened.strikes(BESIDE);
    opened.writes("for two");
    // Taken from sight and opened again from the panel: its own words come, the others stay.
    opened
        .view
        .update(opened.visual, |view, cx| view.put_away(&ids[0], cx));
    opened.opens(&ids[0]);
    assert_eq!(
        (opened.shown(), opened.typed().as_str()),
        (ids[0].clone(), "for zero")
    );
    opened.opens(&ids[2]);
    assert_eq!(opened.typed(), "for two");
    // A third from the panel, while one stands beside.
    opened.splits("").expect("room");
    let own = opened.shown();
    opened.writes("for the one here");
    let third = ids
        .iter()
        .find(|id| **id != own && !opened.sees(id))
        .cloned();
    let third = third.expect("one nobody sees");
    opened.opens(&third);
    assert!(!opened.typed().contains("for the one here"));
    opened.opens(&own);
    assert_eq!(opened.typed(), "for the one here");
}

#[gpui_kit::test]
fn one_that_ends_takes_what_was_begun_for_it_along_once_the_owner_said_so(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.writes("for zero");
    opened.strikes(BESIDE);
    opened.writes("for one");
    opened.ask_window(Asked::Close(ids[1].clone()));
    assert!(opened.runs(&ids[1]), "asked first");
    opened
        .view
        .update(opened.visual, |view, cx| view.close_answer(true, cx));
    opened.visual.run_until_parked();
    assert_eq!(
        (opened.shown(), opened.typed().as_str()),
        (ids[0].clone(), "for zero")
    );
}

#[gpui_kit::test]
fn a_draft_keeps_its_pictures_and_their_files(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    let bytes = crate::pictures::tests::drawn(image::ImageFormat::Png);
    let picture = gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Png, bytes);
    let copied = gpui_kit::ClipboardItem::new_image(&picture);
    opened.visual.write_to_clipboard(copied);
    opened.writes("");
    opened.visual.simulate_keystrokes("secondary-v");
    opened.visual.run_until_parked();
    let pictures = |opened: &mut Opened| {
        opened.view.read_with(opened.visual, |view, _| {
            (view.pictures.len(), view.held_pictures().len())
        })
    };
    assert_eq!(pictures(&mut opened), (1, 1));
    opened.strikes(BESIDE);
    assert_eq!(pictures(&mut opened), (0, 1), "no file of it may go");
    opened.brings(&ids[0]);
    assert_eq!(pictures(&mut opened), (1, 1));
}

#[gpui_kit::test]
fn a_split_that_came_to_nothing_divides_nothing_later(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    let bare = scratch("no-repository");
    opened
        .view
        .update(opened.visual, |view, _| view.project = Some(bare.clone()));
    opened.splits("tree").expect("on its way");
    let makes = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, _| view.treeing.is_some())
    };
    for _ in 0..LOOKS {
        if !makes(&mut opened) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        opened.visual.run_until_parked();
    }
    assert!(!makes(&mut opened));
    opened.strikes("ctrl-tab");
    assert_eq!(opened.shown(), ids[1]);
    assert_eq!(opened.grid(&ids), "_");
    // Nor does a new one where no project is open, or a role nobody plays.
    opened
        .view
        .update(opened.visual, |view, _| view.project = None);
    opened.splits("here").expect("nothing to say");
    let unknown = opened.splits("as nobody").expect_err("no such role");
    assert!(unknown.contains("nobody"));
    opened.strikes("ctrl-tab");
    assert_eq!(opened.grid(&ids), "_");
    std::fs::remove_dir_all(&bare).ok();
}

#[gpui_kit::test]
fn a_width_and_a_seam_the_owner_moved_stay_where_they_are(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(3);
    opened.strikes(UNDER);
    opened.strikes(BESIDE);
    opened.strikes(UNDER);
    // Two columns of two: the first holds 0 over 3, the second 2 over the window's own.
    assert_eq!(opened.grid(&ids), "0 3|2 _");
    let near = |a: Pixels, b: Pixels| (a - b).abs() < px(3.);
    let left = opened.place_of(&ids[0]).expect("top left");
    let right = opened.place_of(&ids[2]).expect("top right");
    let seam = gpui_kit::point(left.center().x, left.bottom() + px(3.));
    opened.drags(seam, 0., -200.);
    let moved = opened.place_of(&ids[0]).expect("top left");
    assert!(near(moved.bottom(), left.bottom() - px(200.)), "{moved:?}");
    // The other column's seam is another.
    assert_eq!(opened.place_of(&ids[2]), Some(right));

    let between = left.right() + (right.left() - left.right()) / 2.;
    opened.drags(gpui_kit::point(between, left.center().y), -200., 0.);
    let narrow = opened.place_of(&ids[0]).expect("top left");
    assert!(narrow.size.width < left.size.width - px(150.), "{narrow:?}");
    // The window goes there: the place is as wide and as high as before.
    opened.clicks_at(narrow.center());
    assert_eq!(opened.shown(), ids[0]);
    let under = opened.place_of(&ids[3]).expect("bottom left");
    assert!(near(under.left(), narrow.left()) && near(under.right(), narrow.right()));
    let field = opened.visual.debug_bounds("field").expect("the field");
    assert!(field.bottom() < under.top());
    opened.clicks_at(under.center());
    let back = opened.place_of(&ids[0]).expect("top left");
    assert!(near(back.right(), narrow.right()) && near(back.bottom(), narrow.bottom()));
}

#[gpui_kit::test]
fn an_arrow_brings_one_there_is_no_room_for(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.strikes(BESIDE);
    opened.measures(600., 700.);
    assert!(!opened.sees(&ids[0]));
    opened.strikes(LEFT);
    assert_eq!(opened.shown(), ids[0]);
}

#[gpui_kit::test]
fn one_that_ended_leaves_no_place_and_another_page_shows_none(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(2);
    opened.strikes(BESIDE);
    opened.strikes(BESIDE);
    assert_eq!(opened.grid(&ids), "0|2|_");
    opened
        .view
        .update(opened.visual, |view, cx| view.end_behind(&ids[2], cx));
    opened.visual.run_until_parked();
    assert_eq!(opened.grid(&ids), "0|_");
    opened.view.update(opened.visual, |view, cx| {
        view.go_page(PageKind::Changes, cx)
    });
    opened.visual.run_until_parked();
    assert!(!opened.sees(&ids[0]) && opened.place_of(&ids[0]).is_none());
}

/// A home whose project has the kept sessions A, B and C, in a window of its own.
pub(super) struct Home<'a> {
    pub(super) opened: Opened<'a>,
    home: PathBuf,
    pub(super) project: PathBuf,
    /// The three, then every one the window began.
    pub(super) ids: Vec<String>,
}

impl Drop for Home<'_> {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.home).ok();
    }
}

impl<'a> Home<'a> {
    /// `lost` can only be read any more: the folder it worked in is gone.
    pub(super) fn of(lost: Option<usize>, cx: &'a mut TestAppContext) -> Self {
        let home = scratch("stood-home").real().expect("a home");
        let project = home.join("project");
        let inner = project.join("inner");
        std::fs::create_dir_all(project.join(".git")).expect("a project");
        std::fs::create_dir_all(&inner).expect("a folder in it");
        let kept = |(n, title): (usize, &str)| {
            let folder = if lost == Some(n) { &inner } else { &project };
            let mut session = Session::new(folder, "p", "m");
            session.title = title.to_owned();
            session.conversation = vec![glut::Message::user(title)];
            session.save(&home).expect("kept");
            session.id
        };
        let ids = ["A", "B", "C"].into_iter().enumerate().map(kept).collect();
        std::fs::remove_dir_all(&inner).expect("gone");
        let mut opened = Opened::with(home.clone(), cx);
        opened.measures(2400., 1400.);
        let mut home = Self {
            opened,
            home,
            project,
            ids,
        };
        home.begins(|view, project, cx| view.open(Wanted::new(project), cx));
        home
    }

    /// The window begins a session as `begin` has it, and it stands.
    pub(super) fn begins(
        &mut self,
        begin: impl FnOnce(&mut super::GlutWindow, PathBuf, &mut gpui_kit::Context<super::GlutWindow>),
    ) {
        let project = self.project.clone();
        self.opened.view.update(self.opened.visual, |view, cx| {
            view.project = Some(project.clone());
            begin(view, project, cx);
        });
        self.stands_there();
        let new = self.opened.shown();
        self.ids.push(new);
    }

    /// What was starting runs: the real start is not made in a test.
    pub(super) fn stands_there(&mut self) -> bool {
        self.opened.visual.run_until_parked();
        let stood = self.opened.view.update(self.opened.visual, |view, cx| {
            let Stage::Starting(wanted) = &view.stage else {
                return false;
            };
            view.stage = Stage::Talking(Box::new(made(wanted)));
            cx.notify();
            true
        });
        self.opened.visual.run_until_parked();
        stood
    }

    pub(super) fn opened_home(&self) -> PathBuf {
        self.home.clone()
    }

    pub(super) fn seat(&self, id: &str) -> Seat {
        Seat {
            id: id.to_owned(),
            project: self.project.clone(),
        }
    }

    /// A beside B over C, C with the keys, is offered and taken.
    pub(super) fn stands_again(&mut self, ids: [&str; 3]) {
        let [a, b, c] = ids.map(|id| self.seat(id));
        let own = c.id.clone();
        let columns = vec![vec![a], vec![b, c]];
        self.opened.view.update(self.opened.visual, |view, cx| {
            view.offers_again(Stood { columns, own });
            view.stand_again(cx);
        });
    }

    pub(super) fn all_come(&mut self) {
        for _ in 0..6 {
            if !self.stands_there() {
                break;
            }
        }
    }

    pub(super) fn grid(&mut self) -> String {
        let ids = self.ids.clone();
        self.opened.grid(&ids)
    }
}

/// The session `wanted` asks for.
pub(super) fn made(wanted: &Wanted) -> Live {
    let mut made = live();
    if let Some(kept) = &wanted.kept {
        made.kept = (**kept).clone();
        made.wrote = true;
    }
    made
}

#[gpui_kit::test]
fn each_comes_back_to_its_place_and_one_that_cannot_leaves_none(cx: &mut TestAppContext) {
    // Which is gone altogether, which can only be read, and what stands there then.
    for (gone, lost, grid) in [
        (None, None, "0|1 _"),
        (Some(0), None, "1 _"),
        (Some(1), None, "0|_"),
        (Some(2), None, "0|_"),
        (None, Some(0), "1 _"),
        (None, Some(1), "0|_"),
    ] {
        let mut home = Home::of(lost, cx);
        let ids = home.ids.clone();
        let mut names = [&*ids[0], &*ids[1], &*ids[2]];
        if let Some(gone) = gone {
            names[gone] = "no-such-one";
        }
        home.stands_again(names);
        home.all_come();
        assert_eq!(home.grid(), grid, "{gone:?} {lost:?}");
        let keys = if gone == Some(2) { &ids[1] } else { &ids[2] };
        assert_eq!(home.opened.shown(), *keys, "{gone:?} {lost:?}");
        // The new session the window began with is none of them, and nothing was done in it.
        assert!(!home.opened.runs(&ids[3]));
        let still = home
            .opened
            .view
            .read_with(home.opened.visual, |view, _| view.sides.apart());
        assert!(still, "they are through");
    }
}

#[gpui_kit::test]
fn what_the_owner_does_while_they_come_back_goes_first(cx: &mut TestAppContext) {
    // A page of another session's, opened from the panel: the rest stays away.
    let mut home = Home::of(None, cx);
    let ids = home.ids.clone();
    home.stands_again([&ids[0], &ids[1], &ids[2]]);
    assert!(home.stands_there());
    // Closed now, the next start offers all three again.
    let kept = home.opened.view.update(home.opened.visual, |view, _| {
        view.keep_sides();
        Stood::read(&view.home).map(|stood| (stood.count(), stood.own))
    });
    assert_eq!(kept, Some((3, ids[2].clone())));
    home.begins(|view, project, cx| view.open(Wanted::new(project), cx));
    home.all_come();
    assert_eq!(
        home.opened.shown(),
        home.ids[4],
        "it went where the owner went"
    );
    // A worktree on its way is not overtaken either.
    home.stands_again([&ids[1], &ids[0], &ids[2]]);
    home.opened.view.update(home.opened.visual, |view, cx| {
        assert!(view.sides.come_back());
        view.new_in_tree(None, String::new(), None, cx);
        assert!(!view.sides.come_back());
    });
}

#[gpui_kit::test]
fn a_click_into_one_that_is_back_already_loses_none_on_its_way(cx: &mut TestAppContext) {
    // While the third is still being read, and while it starts.
    for starts in [false, true] {
        let mut home = Home::of(None, cx);
        let ids = home.ids.clone();
        home.stands_again([&ids[0], &ids[1], &ids[2]]);
        assert!(home.stands_there());
        if starts {
            assert!(home.stands_there());
        }
        home.opened.view.update(home.opened.visual, |view, cx| {
            if !starts && let Stage::Starting(wanted) = &view.stage {
                view.stage = Stage::Talking(Box::new(made(wanted)));
                view.next_comes(cx);
            }
            assert_eq!(view.loading.is_some(), !starts);
            view.go_to(&ids[0], cx);
        });
        home.all_come();
        assert_eq!(home.grid(), "_|1 2", "starting: {starts}");
        assert_eq!(home.opened.shown(), ids[0], "it stays with the owner");
    }
}

#[gpui_kit::test]
fn an_offer_waits_until_it_is_taken_or_refused(cx: &mut TestAppContext) {
    let mut home = Home::of(None, cx);
    let ids = home.ids.clone();
    let stood = Stood {
        columns: vec![vec![home.seat(&ids[0])], vec![home.seat(&ids[1])]],
        own: ids[0].clone(),
    };
    let offered = |home: &mut Home| {
        home.opened.visual.run_until_parked();
        home.opened.visual.debug_bounds("stood-together").is_some()
    };
    home.opened.view.update(home.opened.visual, |view, cx| {
        view.offers_again(stood.clone());
        cx.notify();
        // Closed without a word on it, it comes once more.
        view.keep_sides();
    });
    assert!(offered(&mut home));
    // Small as the window may get, it is one key.
    home.opened.measures(480., 390.);
    let small = home.opened.visual.debug_bounds("stood-together");
    assert!(small.expect("there").size.height < px(60.));
    // It stands over an empty page alone.
    home.opened.live(|live| live.wrote = true);
    home.opened.measures(1100., 760.);
    assert!(!offered(&mut home));
}

#[gpui_kit::test]
fn a_helpers_copy_and_one_nobody_wrote_in_are_offered_never(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(2);
    opened.strikes(BESIDE);
    opened.strikes(BESIDE);
    let count = |opened: &mut Opened| {
        opened.view.update(opened.visual, |view, _| {
            view.project = Some(full("/tmp"));
            view.keep_sides();
            Stood::read(&view.home).map(|stood| stood.count())
        })
    };
    assert_eq!(count(&mut opened), Some(3));
    opened.view.update(opened.visual, |view, _| {
        view.live_of(&ids[0]).expect("it runs").wrote = false;
    });
    assert_eq!(count(&mut opened), Some(2));
    opened.view.update(opened.visual, |view, _| {
        let id = view.live_of(&ids[2]).expect("it runs").seat.id;
        let place = PathBuf::from("/tmp/copy");
        let tree = Tree {
            git_dir: place.join(".git"),
            repo: Repo {
                top: "/tmp".into(),
                common: "/tmp/.git".into(),
            },
            place,
            branch: "main".into(),
            into: None,
            cloned: true,
        };
        let (start, head) = (String::new(), String::new());
        let copy = Some(Copy { tree, start, head });
        view.team.helpers.push(Helper {
            id,
            lead: 0,
            copy,
            sits: None,
        });
    });
    assert_eq!(count(&mut opened), None, "one alone is no company");
}

#[gpui_kit::test]
fn one_nobody_wrote_in_stays_while_it_is_in_sight_and_goes_with_it(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let ids = opened.wide(1);
    opened.live(|live| live.wrote = false);
    opened.strikes(BESIDE);
    assert_eq!(opened.shown(), ids[1]);
    assert!(opened.runs(&ids[0]), "it stands beside");
    opened
        .view
        .update(opened.visual, |view, cx| view.put_away(&ids[0], cx));
    opened.visual.run_until_parked();
    assert!(!opened.sees(&ids[0]));
}

#[gpui_kit::test]
fn one_that_cannot_be_opened_beside_divides_nothing_later(cx: &mut TestAppContext) {
    let mut home = Home::of(None, cx);
    home.opened.live(|live| live.wrote = true);
    let project = home.project.clone();
    let there = |id: &str| Asked::There {
        id: id.to_owned(),
        project: project.clone(),
        way: Where::Beside,
    };
    home.opened.ask_window(there("no-such-one"));
    let next = |home: &mut Home| {
        home.opened
            .view
            .update(home.opened.visual, |view, _| view.sides.goes_on())
    };
    assert_eq!(next(&mut home), None);
    // One that can comes there.
    let ids = home.ids.clone();
    home.opened.ask_window(there(&ids[1]));
    home.all_come();
    assert_eq!(home.grid(), "3|_");
    assert_eq!(home.opened.shown(), ids[1]);
}

#[gpui_kit::test]
fn a_new_one_comes_beside_in_a_worktree_named_and_in_its_role(cx: &mut TestAppContext) {
    let (home, project) = repo("window-split-tree");
    std::fs::create_dir_all(&home).expect("a home");
    let root = home.parent().expect("a scratch folder").to_owned();
    let mut opened = Opened::with(home.real().expect("a home"), cx);
    opened.measures(2400., 1400.);
    let project = project.real().expect("a project");
    opened.view.update(opened.visual, |view, cx| {
        view.project = Some(project);
        let mut first = live_in(Mode::AcceptEdits);
        first.wrote = true;
        view.leave(Stage::Talking(Box::new(first)), cx);
    });
    opened.visual.run_until_parked();
    let first = opened.shown();
    opened.splits("tree feature as reviewer").expect("begun");
    let mut wanted = None;
    for _ in 0..LOOKS {
        std::thread::sleep(std::time::Duration::from_millis(10));
        opened.visual.run_until_parked();
        wanted = opened
            .view
            .read_with(opened.visual, |view, _| match &view.stage {
                Stage::Starting(wanted) => Some((wanted.tree.clone(), wanted.role.clone())),
                _ => None,
            });
        if wanted.is_some() {
            break;
        }
    }
    let (tree, role) = wanted.expect("it starts");
    let tree = tree.expect("a worktree of its own");
    assert!(tree.branch.contains("feature"), "{}", tree.branch);
    assert_eq!(role.as_deref(), Some("reviewer"));
    assert_eq!(opened.grid(&[first]), "0|_");
    // One that cannot be narrowed to its role does not start at all.
    opened.view.update(opened.visual, |view, cx| {
        let (reports, inbox) = tokio::sync::mpsc::unbounded_channel();
        let mut made = session::for_tests();
        made.0.home = view.home.clone();
        assert!(made.0.tools.gate().is_none());
        view.built(view.started, Ok(made), reports, inbox, cx);
        assert!(matches!(view.stage, Stage::Failed { .. }));
    });
    opened.visual.run_until_parked();
    std::fs::remove_dir_all(root).ok();
}
