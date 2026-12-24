//! The arena's page in a real window of GPUI's, over a real repository and real copies in a scratch folder. No model is
//! asked: what a session would write is written into its copy here, and its end is told as its report.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use glut::{FinishReason, Message, Mode, RunOutcome, Usage};
use glut_app::arena::{Arena, Asked, Benched, Contender, State};
use glut_app::prefs::Prefs;
use glut_app::session::Report;
use glut_app::worktree::{self, testing::repo};
use gpui_kit::TestAppContext;
use tokio::sync::mpsc;

use super::card_tests::{Opened, settle};
use super::commands::Question;
use super::team_tests::live_in;
use super::{ENDING_LOOK, GlutWindow, PageKind, Stage};
use crate::arena::{Contending, Doing, Fight, Lacks, View};
use crate::live::{Inbox, Live};
use crate::texts::t;

fn contender(model: &str) -> Contender {
    Contender {
        provider: "local".into(),
        model: model.into(),
        local: false,
    }
}

fn asked() -> Asked {
    Asked {
        contenders: vec![contender("first"), contender("second")],
        task: "Say two".into(),
    }
}

fn over(reason: FinishReason) -> Report {
    let outcome = RunOutcome {
        reason,
        answer: Some("Done.".into()),
        turns: 1,
        usage: Usage::default(),
        refusals: 0,
        warm: None,
        prepared: None,
    };
    Report::Done(outcome, vec![Message::user("Say two")])
}

/// A window over a repository of its own, a session of its folder in it.
struct Ring<'a> {
    opened: Opened<'a>,
    home: PathBuf,
    project: PathBuf,
}

impl Drop for Ring<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.home.parent().expect("a scratch folder"));
    }
}

impl<'a> Ring<'a> {
    fn of(name: &str, cx: &'a mut TestAppContext) -> Self {
        let (home, project) = repo(&format!("ring-{name}"));
        std::fs::create_dir_all(&home).expect("a home");
        let home = home.canonicalize().expect("a real folder");
        let project = project.canonicalize().expect("a real folder");
        let mut ring = Self {
            opened: Opened::with(home.clone(), cx),
            home: home.clone(),
            project: project.clone(),
        };
        let mut live = live_in(Mode::Default);
        let parts = Arc::get_mut(&mut live.parts).expect("held by nobody else yet");
        parts.config.cwd.clone_from(&project);
        parts.home = home;
        ring.view(|view, cx| {
            view.project = Some(project);
            view.leave(Stage::Talking(Box::new(live)), cx);
        });
        ring
    }

    fn view<T>(
        &mut self,
        act: impl FnOnce(&mut GlutWindow, &mut gpui_kit::Context<GlutWindow>) -> T,
    ) -> T {
        let opened = &mut self.opened;
        let made = opened.view.update(opened.visual, act);
        opened.visual.run_until_parked();
        made
    }

    /// Lets what runs beside the window come to its end, until `there`.
    fn until(&mut self, what: &str, there: impl Fn(&GlutWindow) -> bool) {
        for _ in 0..500 {
            if self.view(|view, _| there(view)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
            self.opened.visual.executor().advance_clock(ENDING_LOOK);
            self.opened.visual.run_until_parked();
        }
        panic!("never: {what}");
    }

    /// An arena whose two models work, each in a copy of its own.
    fn fights(&mut self) {
        let repo = worktree::repo_of(&self.project).expect("git reads it");
        let repo = repo.expect("a repository");
        let mut arena = Arena::on(repo, asked(), 0, None, false).expect("it has a commit");
        let mut seats = Vec::new();
        for at in 0..2 {
            let copied = arena.copies(&self.home, at).expect("a copy");
            arena.builds(at, &copied);
            let live = live_in(Mode::Auto);
            let member = &mut arena.members[at];
            (member.pane, member.state) = (Some(live.seat.id), State::Working);
            member.began = Some(Instant::now());
            seats.push(Contending {
                live: Box::new(live),
                carry: None,
            });
        }
        self.view(|view, cx| {
            let mut fight = Fight::new(arena, true);
            fight.seats = seats;
            view.arenas.fight = Some(Box::new(fight));
            view.show_arena(View::All, cx);
        });
    }

    fn fight<T>(&mut self, read: impl FnOnce(&Fight) -> T) -> T {
        self.view(|view, _| read(view.arenas.fight.as_ref().expect("an arena")))
    }

    /// The copy the model at `at` works in.
    fn copy(&mut self, at: usize) -> PathBuf {
        self.fight(|fight| {
            let tree = fight.arena.members[at].tree.as_ref();
            tree.expect("a copy").place.clone()
        })
    }

    /// The turn of the model at `at` ends.
    fn ends(&mut self, at: usize, reason: FinishReason) {
        self.view(|view, cx| {
            let fight = view.arenas.fight.as_ref().expect("an arena");
            let id = fight.arena.members[at].pane.expect("a session");
            view.contender_says(id, over(reason), cx);
        });
    }

    /// Both are over, the first with a change, and compared.
    fn compared(&mut self) {
        self.fights();
        let copy = self.copy(0);
        std::fs::write(copy.join("a.txt"), "two\n").expect("written");
        std::fs::write(copy.join("new.txt"), "more\n").expect("written");
        self.ends(0, FinishReason::Answered);
        self.ends(1, FinishReason::Answered);
        self.until("the comparison", |view| {
            let fight = view.arenas.fight.as_ref();
            fight.is_some_and(|fight| fight.arena.compared && fight.doing.is_none())
        });
    }

    /// Asks to take the changes of the model at `at`, and waits for the window's question.
    fn asks_to_take(&mut self, at: usize) {
        self.view(|view, cx| view.ask_take(at, cx)).expect("it may");
        self.until("the question", |view| {
            matches!(view.asking, Some(Question::TakeArena(_)))
        });
        settle();
    }

    fn said(&mut self) -> Option<Result<String, String>> {
        self.view(|view, _| view.arenas.said.clone())
    }

    fn reads(&self, file: &str) -> Option<String> {
        std::fs::read_to_string(self.project.join(file)).ok()
    }
}

fn copies_in(home: &Path) -> usize {
    let there = std::fs::read_dir(home.join(".glut/worktrees"));
    let Ok(there) = there else { return 0 };
    there
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| std::fs::read_dir(entry.path()).map_or(0, Iterator::count))
        .sum()
}

#[gpui_kit::test]
fn the_models_are_compared_once_all_are_over(cx: &mut TestAppContext) {
    let mut ring = Ring::of("compared", cx);
    ring.fights();
    let copy = ring.copy(0);
    std::fs::write(copy.join("a.txt"), "two\n").expect("written");
    ring.ends(0, FinishReason::Answered);
    assert!(
        ring.fight(|fight| fight.doing.is_none() && fight.rows.is_empty()),
        "the second still works"
    );
    ring.ends(1, FinishReason::MaxTurns);
    ring.until("the comparison", |view| {
        let fight = view.arenas.fight.as_ref();
        fight.is_some_and(|fight| fight.arena.compared)
    });
    let changed = ring.fight(|fight| {
        let files = fight.changes.iter();
        let files = files.map(|changes| changes.as_ref().map_or(99, |changes| changes.files));
        files.collect::<Vec<_>>()
    });
    assert_eq!(changed, [1, 0]);
    assert!(ring.fight(|fight| fight.may_be_taken(0)));
    assert!(
        !ring.fight(|fight| fight.may_be_taken(1)),
        "nothing of it is there to take"
    );
    assert_eq!(ring.reads("a.txt").as_deref(), Some("one\n"), "untouched");
}

#[gpui_kit::test]
fn a_row_beside_the_arena_leads_to_what_it_names(cx: &mut TestAppContext) {
    let mut ring = Ring::of("rows", cx);
    ring.fights();
    ring.view(|view, cx| view.show_arena(View::All, cx));
    for (row, view) in [
        ("shelf-row:arena-model-1", View::Model(1)),
        ("shelf-row:arena-bench", View::Bench),
        ("shelf-row:arena-model-0", View::Model(0)),
        ("shelf-row:arena-all", View::All),
    ] {
        ring.opened.clicks(row);
        assert_eq!(ring.view(|at, _| at.arenas.view), view, "{row}");
    }
}

#[gpui_kit::test]
fn an_answers_changes_go_into_the_folder_by_the_owners_yes_alone(cx: &mut TestAppContext) {
    let mut ring = Ring::of("take", cx);
    ring.compared();
    ring.asks_to_take(0);
    ring.opened.strikes("escape");
    assert!(ring.view(|view, _| view.asking.is_none()));
    assert_eq!(ring.reads("a.txt").as_deref(), Some("one\n"));
    assert!(ring.fight(|fight| fight.arena.taken.is_none() && fight.doing.is_none()));

    ring.asks_to_take(0);
    ring.opened.strikes("enter");
    ring.until("the changes in the folder", |view| {
        let fight = view.arenas.fight.as_ref();
        fight.is_some_and(|fight| fight.arena.taken == Some(0))
    });
    assert_eq!(ring.reads("a.txt").as_deref(), Some("two\n"));
    assert_eq!(ring.reads("new.txt").as_deref(), Some("more\n"));
    assert!(matches!(ring.said(), Some(Ok(_))));
    assert!(
        !ring.fight(|fight| fight.may_be_taken(0)),
        "one is taken once"
    );

    let store = ring.project.join("since.txt");
    std::fs::write(&store, "the owner's since\n").expect("written");
    ring.view(|view, cx| view.ask_put_back(cx))
        .expect("nothing works there");
    settle();
    ring.opened.strikes("escape");
    assert_eq!(ring.reads("a.txt").as_deref(), Some("two\n"), "a no");
    ring.view(|view, cx| view.ask_put_back(cx))
        .expect("nothing works there");
    settle();
    ring.opened.strikes("enter");
    ring.until("the folder as before", |view| {
        let fight = view.arenas.fight.as_ref();
        fight.is_some_and(|fight| fight.arena.taken.is_none() && fight.doing.is_none())
    });
    assert_eq!(ring.reads("a.txt").as_deref(), Some("one\n"));
    assert_eq!(
        (ring.reads("new.txt"), ring.reads("since.txt")),
        (None, None)
    );
    let said = ring.said().expect("told").expect("back");
    assert!(said.starts_with(t().files_back), "{said}");
    assert!(
        ring.fight(|fight| fight.may_be_taken(0)),
        "another may be taken, or the same again"
    );
}

#[gpui_kit::test]
fn a_yes_writes_what_was_shown_not_what_came_after(cx: &mut TestAppContext) {
    let mut ring = Ring::of("changed", cx);
    ring.compared();
    ring.asks_to_take(0);
    let copy = ring.copy(0);
    std::fs::write(copy.join("a.txt"), "three\n").expect("written");
    std::fs::write(copy.join("later.txt"), "unseen\n").expect("written");
    ring.opened.strikes("enter");
    ring.until("the changes in the folder", |view| {
        let fight = view.arenas.fight.as_ref();
        fight.is_some_and(|fight| fight.arena.taken == Some(0))
    });
    assert_eq!(ring.reads("a.txt").as_deref(), Some("two\n"));
    assert_eq!(ring.reads("later.txt"), None);
}

#[gpui_kit::test]
fn its_copies_go_with_the_arena(cx: &mut TestAppContext) {
    let mut ring = Ring::of("end", cx);
    ring.compared();
    let copies = [ring.copy(0), ring.copy(1)];
    assert!(copies.iter().all(|copy| copy.exists()));
    ring.view(|view, cx| view.ask_end(cx)).expect("one stands");
    settle();
    ring.opened.strikes("escape");
    assert!(ring.view(|view, _| view.arenas.fight.is_some()));

    ring.view(|view, cx| view.ask_end(cx)).expect("one stands");
    settle();
    ring.opened.strikes("enter");
    ring.until("its end", |view| {
        view.arenas.fight.is_none() && view.arenas.said.is_some()
    });
    assert_eq!(ring.said(), Some(Ok(t().arena_ended.to_owned())));
    assert!(copies.iter().all(|copy| !copy.exists()));
    assert_eq!(copies_in(&ring.home), 0);
    assert_eq!(ring.reads("a.txt").as_deref(), Some("one\n"));
}

#[gpui_kit::test]
fn a_copy_the_window_never_heard_of_goes_with_it(cx: &mut TestAppContext) {
    let mut ring = Ring::of("unheard", cx);
    ring.fights();
    let made = ring.view(|view, _| {
        let made = view.arenas.works.keeps();
        let fight = view.arenas.fight.as_ref().expect("an arena");
        made.put(fight.arena.copies(&view.home, 2).expect("a third copy"));
        made
    });
    assert!(copies_in(&ring.home) > 0);
    ring.view(|view, _| view.close());
    drop(made);
    assert_eq!(copies_in(&ring.home), 0);
}

#[gpui_kit::test]
fn a_file_of_the_owners_that_goes_is_named_and_kept(cx: &mut TestAppContext) {
    let mut ring = Ring::of("deletes", cx);
    std::fs::write(ring.project.join("mine.txt"), "in no commit\n").expect("written");
    ring.fights();
    std::fs::remove_file(ring.copy(0).join("mine.txt")).expect("gone there");
    ring.ends(0, FinishReason::Answered);
    ring.ends(1, FinishReason::Answered);
    ring.until("the comparison", |view| {
        let fight = view.arenas.fight.as_ref();
        fight.is_some_and(|fight| fight.arena.compared && fight.doing.is_none())
    });
    ring.asks_to_take(0);
    let asked = ring.view(|view, _| match &view.asking {
        Some(Question::TakeArena(offered)) => offered.taking.clone(),
        _ => panic!("no question"),
    });
    assert_eq!(asked.deleted, ["mine.txt"]);
    assert!(asked.written().is_empty());
    ring.opened.strikes("enter");
    ring.until("what came of it", |view| view.arenas.said.is_some());
    let said = ring.said().expect("told").expect("taken");
    assert!(said.contains("glut undo --run"), "{said}");
    assert_eq!(ring.reads("mine.txt"), None);
}

#[gpui_kit::test]
fn a_follow_up_goes_to_those_that_answered_and_all_is_compared_anew(cx: &mut TestAppContext) {
    let mut ring = Ring::of("again", cx);
    ring.compared();
    ring.view(|view, cx| view.follow_up("Now say three", cx))
        .expect("they hear it");
    let (rows, compared, prompt) = ring.fight(|fight| {
        let arena = &fight.arena;
        (fight.rows.len(), arena.compared, arena.prompt.clone())
    });
    assert_eq!((rows, compared), (0, false));
    assert_eq!(prompt, "Now say three");
    assert!(
        ring.view(|view, cx| view.ask_take(0, cx)).is_err(),
        "they work again"
    );
}

#[gpui_kit::test]
fn a_model_that_cannot_begin_is_told_and_holds_up_no_other(cx: &mut TestAppContext) {
    let mut ring = Ring::of("lacking", cx);
    ring.view(|view, cx| view.begin_arena(asked(), Some(true), cx))
        .expect("it begins");
    for at in 0..2 {
        ring.until("its copy", |view| {
            let fight = view.arenas.fight.as_ref();
            fight.is_some_and(|fight| fight.arena.members[at].state == State::Building)
        });
        ring.view(|view, cx| {
            let fight = view.arenas.fight.as_ref().expect("an arena");
            let stamp = fight.arena.stamp.clone();
            let (reports, inbox) = mpsc::unbounded_channel();
            let inbox: Inbox = Arc::new(tokio::sync::Mutex::new(inbox));
            let never = Err("no key for it".to_owned());
            view.contender_made(&stamp, at, never, (reports, inbox), None, cx);
        });
    }
    ring.until("the end of both", |view| {
        let fight = view.arenas.fight.as_ref();
        fight.is_some_and(|fight| fight.arena.compared && fight.doing.is_none())
    });
    ring.fight(|fight| {
        for member in &fight.arena.members {
            assert_eq!(member.state, State::Aborted("no key for it".into()));
        }
        assert!(fight.seats.is_empty());
        assert!(!fight.may_be_taken(0) && !fight.may_be_taken(1));
    });
}

#[gpui_kit::test]
fn one_called_off_while_git_reads_comes_to_nothing(cx: &mut TestAppContext) {
    let mut ring = Ring::of("off", cx);
    let opened = &mut ring.opened;
    opened.view.update(opened.visual, |view, cx| {
        view.begin_arena(asked(), None, cx).expect("it begins");
        assert!(view.arenas.begins.is_some());
        assert!(
            view.begin_arena(asked(), None, cx).is_err(),
            "one at a time"
        );
        view.asking = Some(Question::EndArena);
        view.end_answer(true, cx);
    });
    ring.opened.visual.run_until_parked();
    assert!(ring.view(|view, _| view.arenas.fight.is_none() && !view.arenas.runs()));
    assert_eq!(copies_in(&ring.home), 0);
}

#[gpui_kit::test]
fn a_folder_without_git_holds_no_arena(cx: &mut TestAppContext) {
    let mut ring = Ring::of("bare", cx);
    let bare = ring.home.join("bare");
    std::fs::create_dir_all(&bare).expect("a folder");
    ring.view(|view, _| {
        let live = view.live().expect("a session");
        Arc::get_mut(&mut live.parts)
            .expect("held by nobody else")
            .config
            .cwd = bare;
    });
    ring.view(|view, cx| view.begin_arena(asked(), None, cx))
        .expect("asked for");
    ring.until("a word on it", |view| view.arenas.said.is_some());
    assert!(matches!(ring.said(), Some(Err(_))));
    assert!(!ring.view(|view, _| view.arenas.runs()));
}

#[gpui_kit::test]
fn the_form_says_what_is_missing_and_keeps_the_models(cx: &mut TestAppContext) {
    let mut ring = Ring::of("form", cx);
    ring.view(|view, cx| view.turn_to(PageKind::Arena, cx));
    let fault = |ring: &mut Ring| {
        ring.view(|view, _| view.arenas.form.as_ref().expect("the form stands").fault)
    };
    ring.view(|view, cx| view.start_arena(cx));
    assert_eq!(fault(&mut ring), Some(Lacks::Models));
    ring.view(|view, _| {
        let form = view.arenas.form.as_mut().expect("the form stands");
        form.models = asked().contenders;
    });
    ring.view(|view, cx| view.start_arena(cx));
    assert_eq!(fault(&mut ring), Some(Lacks::Task));
    assert!(!ring.view(|view, _| view.arenas.runs()));
    ring.view(|view, cx| {
        view.in_window(cx, |view, window, cx| {
            let form = view.arenas.form.as_ref().expect("the form stands");
            let task = form.task.clone();
            task.update(cx, |task, cx| task.insert("Say two", window, cx));
        });
    });
    assert_eq!(fault(&mut ring), None, "said no more once it is there");
    ring.view(|view, cx| view.start_arena(cx));
    assert!(ring.view(|view, _| view.arenas.runs()));
    assert_eq!(
        Prefs::load(&ring.home).arena,
        ["local/first", "local/second"]
    );
}

#[gpui_kit::test]
fn a_bench_runs_only_a_set_that_reads(cx: &mut TestAppContext) {
    let mut ring = Ring::of("bench", cx);
    let benched = |set: &str| Benched {
        set: set.into(),
        contenders: asked().contenders,
        times: 1,
        background: true,
    };
    assert!(
        ring.view(|view, cx| view.begin_bench(benched("none"), cx))
            .is_err()
    );
    let folder = ring.home.join(".glut/arena/tasks/sets/small/lone");
    std::fs::create_dir_all(&folder).expect("a task");
    std::fs::write(folder.join("task.md"), "Say two").expect("written");
    ring.view(|view, cx| view.show_arena(View::Bench, cx));
    ring.until("the sets", |view| {
        let sets = view.arenas.sets.as_ref();
        sets.is_some_and(|sets| sets.sets.len() == 1)
    });
    let said = ring.view(|view, _| view.arenas.sets.as_ref().expect("read").sets[0].1.clone());
    assert!(
        said.is_err_and(|why| why.starts_with("lone/start")),
        "what is missing is named"
    );
    assert!(!ring.view(|view, _| view.arenas.runs() || view.arenas.bench.is_some()));
}

#[gpui_kit::test]
fn a_model_reads_as_any_session_and_none_of_it_is_kept(cx: &mut TestAppContext) {
    let mut ring = Ring::of("reads", cx);
    ring.compared();
    ring.view(|view, cx| view.show_arena(View::Model(0), cx));
    let kept = ring.fight(|fight| fight.live(0).map(|live: &Live| live.kept.id.clone()));
    let kept = kept.expect("a session");
    let file = ring.home.join(format!(".glut/sessions/{kept}.json"));
    assert!(!file.exists(), "an arena's session is on no list");
    ring.view(|view, _| {
        let fight = view.arenas.fight.as_mut().expect("an arena");
        fight.doing = Some(Doing::Reading);
    });
    assert!(ring.view(|view, cx| view.ask_take(0, cx)).is_err());
}
