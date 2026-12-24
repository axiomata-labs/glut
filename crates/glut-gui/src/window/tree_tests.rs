//! Sessions in a git worktree of their own, in a real window of GPUI's over real repositories in a scratch folder.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use glut::Message;
use glut_app::looping::{Limits, Loop};
use glut_app::prefs::Prefs;
use glut_app::session;
use glut_app::worktree::testing::{commit, repo};
use glut_app::worktree::{self, Tree};
use gpui_kit::TestAppContext;
use tokio::sync::mpsc;

use super::card_tests::{Opened, settle};
use super::commands::Question;
use super::loops::Round;
use super::{ENDING_LOOK, GlutWindow, Stage};
use crate::live::{Inbox, Live, Wanted};
use crate::texts::t;

/// A window over a repository of its own.
struct Place<'a> {
    opened: Opened<'a>,
    home: PathBuf,
    project: PathBuf,
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.home.parent().expect("a scratch folder"));
    }
}

impl<'a> Place<'a> {
    fn of(name: &str, cx: &'a mut TestAppContext) -> Self {
        let (home, project) = repo(&format!("window-{name}"));
        std::fs::create_dir_all(&home).expect("a home");
        let home = home.canonicalize().expect("a real folder");
        Self {
            opened: Opened::with(home.clone(), cx),
            project: project.canonicalize().expect("a real folder"),
            home,
        }
    }

    /// A session called `title` in the worktree `tree`, in the window; its id. Without a title nothing was said in it.
    fn shows(&mut self, tree: Tree, title: &str) -> String {
        let (mut parts, engine) = session::for_tests();
        parts.home = self.home.clone();
        let (reports, inbox) = mpsc::unbounded_channel();
        let inbox: Inbox = Arc::new(tokio::sync::Mutex::new(inbox));
        let mut wanted = Wanted::new(tree.place.clone());
        wanted.tree = Some(tree);
        let mut live = Live::new(wanted, parts, engine, reports, inbox);
        live.kept.project = Some(self.project.clone());
        live.kept.title = title.to_owned();
        if !title.is_empty() {
            live.kept.conversation = vec![Message::user(title)];
            live.kept.save(&self.home).expect("the session is kept");
        }
        let id = live.kept.id.clone();
        let project = self.project.clone();
        self.view(|view, cx| {
            view.project = Some(project);
            view.leave(Stage::Talking(Box::new(live)), cx);
        });
        id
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

    /// The panel lists the sessions `ids`.
    fn lists(&mut self, ids: &[&str]) {
        let project = self.project.clone();
        self.view(|view, cx| {
            view.panel
                .update(cx, |panel, cx| panel.of(Some(project), cx))
        });
        for id in ids {
            let id = (*id).to_owned();
            for _ in 0..500 {
                let there = self.view(|view, cx| view.panel.read(cx).place_of(&id).is_some());
                if there {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    /// Asks for the worktree of `id`, and answers what the window asks.
    fn asks(&mut self, id: &str, takes: bool) {
        self.view(|view, cx| view.ask_tree(id, takes, cx));
        self.until("the question", |view| {
            matches!(view.asking, Some(Question::Tree(_)))
        });
        settle();
    }

    fn begin(&self, words: &str) -> Tree {
        worktree::begin(&self.home, &self.project, words).expect("a worktree")
    }

    fn ended(&mut self) {
        self.until("the end", |view| {
            view.ending.iter().all(|ending| ending.is_finished())
        });
    }
}

fn starts_in(view: &GlutWindow, folder: &Path) -> bool {
    matches!(&view.stage, Stage::Starting(wanted) if wanted.folder == folder)
}

#[gpui_kit::test]
fn a_sessions_work_comes_over_and_it_goes_on_in_the_projects_folder(cx: &mut TestAppContext) {
    let mut place = Place::of("take", cx);
    let tree = place.begin("Fix the test");
    let folder = tree.place.clone();
    commit(&folder, "b.txt", "two\n");
    let id = place.shows(tree, "fix the test");
    place.asks(&id, true);
    place.opened.strikes("enter");
    let project = place.project.clone();
    place.until("the session goes on", |view| starts_in(view, &project));
    assert!(project.join("b.txt").exists(), "its work is there");
    assert!(!folder.exists(), "and the worktree is gone");
}

#[gpui_kit::test]
fn what_nobody_committed_is_not_taken_over_the_agent_is_asked_to_commit(cx: &mut TestAppContext) {
    let mut place = Place::of("commit", cx);
    let tree = place.begin("Fix the test");
    let folder = tree.place.clone();
    std::fs::write(folder.join("b.txt"), "two\n").expect("written");
    let id = place.shows(tree, "fix the test");
    place.asks(&id, true);
    place.opened.strikes("enter");
    assert_eq!(place.opened.typed(), t().tree_commit_words);
    assert!(place.opened.runs(&id) && folder.join("b.txt").exists());
}

#[gpui_kit::test]
fn a_worktree_with_work_in_it_goes_only_with_a_yes(cx: &mut TestAppContext) {
    let mut place = Place::of("drop", cx);
    let tree = place.begin("Fix the test");
    let folder = tree.place.clone();
    std::fs::write(folder.join("b.txt"), "two\n").expect("written");
    let id = place.shows(tree, "fix the test");
    place.asks(&id, false);
    place.opened.strikes("escape");
    assert!(place.opened.runs(&id) && folder.exists(), "a no");
    place.asks(&id, false);
    // Written to after the question: that is not what the owner said yes to.
    std::fs::write(folder.join("c.txt"), "three\n").expect("written");
    place.view(|view, cx| view.tree_answer(true, cx));
    place.until("it is back", |view| starts_in(view, &folder));
    assert!(folder.join("b.txt").exists() && folder.join("c.txt").exists());
}

#[gpui_kit::test]
fn a_session_deleted_takes_its_worktree_with_it_work_in_it_only_at_a_yes(cx: &mut TestAppContext) {
    let mut place = Place::of("delete", cx);
    let (empty, worked) = (place.begin("Look at it"), place.begin("Fix the test"));
    let (empty_at, worked_at) = (empty.place.clone(), worked.place.clone());
    std::fs::write(worked_at.join("b.txt"), "two\n").expect("written");
    let nothing = place.shows(empty, "look at it");
    let work = place.shows(worked, "fix the test");
    place.lists(&[&nothing, &work]);
    // Of several, the one with work in its worktree stays.
    place.view(|view, cx| view.delete(vec![nothing.clone(), work.clone()], cx));
    let going = nothing.clone();
    place.until("it goes", |view| {
        view.each_live().all(|live| live.kept.id != going)
    });
    place.view(|view, cx| {
        let panel = view.panel.read(cx);
        assert!(panel.is_going(&nothing) && !panel.is_going(&work));
    });
    assert!(empty_at.exists(), "as long as it can be undone");
    // Alone, the owner is asked.
    place.view(|view, cx| view.delete(vec![work.clone()], cx));
    place.until("the question", |view| {
        matches!(view.asking, Some(Question::Tree(_)))
    });
    settle();
    place.opened.strikes("escape");
    assert!(place.opened.runs(&work), "a no");
    place.view(|view, cx| view.delete(vec![work.clone()], cx));
    place.until("the question", |view| {
        matches!(view.asking, Some(Question::Tree(_)))
    });
    place.view(|view, cx| view.tree_answer(true, cx));
    place.ended();
    place.view(|view, cx| {
        assert!(view.panel.read(cx).is_going(&work));
        // For good, as when the window goes.
        view.panel.update(cx, |panel, _| panel.delete_now());
    });
    assert!(!empty_at.exists() && !worked_at.exists());
    let kept = glut_app::store::Session::load(&place.home, &work);
    assert!(kept.is_err());
}

#[gpui_kit::test]
fn the_last_of_two_sessions_in_a_worktree_takes_it_along(cx: &mut TestAppContext) {
    let mut place = Place::of("two", cx);
    let tree = place.begin("Fix the test");
    let folder = tree.place.clone();
    let one = place.shows(tree.clone(), "fix the test");
    let other = place.shows(tree, "look at the test");
    place.lists(&[&one, &other]);
    for id in [&one, &other] {
        place.view(|view, cx| view.delete(vec![id.clone()], cx));
        let going = id.clone();
        place.until("it goes", |view| {
            view.each_live().all(|live| live.kept.id != going)
        });
    }
    place.ended();
    assert!(folder.exists(), "as long as it can be undone");
    place.view(|view, cx| view.panel.update(cx, |panel, _| panel.delete_now()));
    assert!(!folder.exists());
}

#[gpui_kit::test]
fn a_conflict_is_told_with_its_files_and_the_agent_asked_to_settle_it(cx: &mut TestAppContext) {
    let mut place = Place::of("conflict", cx);
    let tree = place.begin("Fix the test");
    let folder = tree.place.clone();
    commit(&folder, "a.txt", "theirs\n");
    commit(&place.project, "a.txt", "ours\n");
    let id = place.shows(tree, "fix the test");
    place.asks(&id, true);
    place.opened.strikes("enter");
    place.until("the conflict is told", |view| {
        matches!(&view.asking, Some(Question::Tree(leaves)) if format!("{leaves:?}").contains("Merge([\"a.txt\"])"))
    });
    assert!(folder.exists(), "nothing is lost");
    settle();
    place.opened.strikes("enter");
    let asked = place.opened.typed();
    assert!(asked.contains("a.txt") && asked.contains("main"), "{asked}");
}

#[gpui_kit::test]
fn a_session_stands_as_it_did_after_its_work_was_taken_over(cx: &mut TestAppContext) {
    let mut place = Place::of("stands", cx);
    let tree = place.begin("Fix the test");
    commit(&tree.place, "b.txt", "two\n");
    let id = place.shows(tree, "fix the test");
    place.asks(&id, true);
    place.opened.strikes("enter");
    assert!(place.view(|view, _| view.stood.contains_key(&id)));
}

#[gpui_kit::test]
fn a_worktree_stays_while_words_on_its_changes_or_a_loop_would_go(cx: &mut TestAppContext) {
    let mut place = Place::of("holds", cx);
    let tree = place.begin("Fix the test");
    let id = place.shows(tree, "fix the test");
    place.view(|view, _| {
        let prefs = Prefs::load(&view.home);
        let live = view.live_of(&id).expect("it runs");
        let limits = Limits::of(&prefs, live.parts.loops, false);
        let link = Arc::clone(&live.parts.loop_link);
        let asked = Round::first("10m run the tests").asked;
        live.looping = Some(Box::new(Loop::new(asked, limits, link)));
    });
    place.view(|view, cx| view.ask_tree(&id, true, cx));
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(10));
        assert!(place.view(|view, _| view.asking.is_none()));
    }
}

#[gpui_kit::test]
fn a_session_at_work_or_beside_another_keeps_its_worktree(cx: &mut TestAppContext) {
    let mut place = Place::of("busy", cx);
    let tree = place.begin("Fix the test");
    let first = place.shows(tree.clone(), "fix the test");
    place.view(|view, _| view.live_of(&first).expect("it runs").wrote = true);
    let second = place.shows(tree, "");
    let folder = place.view(|view, _| view.live_of(&second).expect("it runs").folder.clone());
    for id in [&first, &second] {
        assert!(place.opened.runs(id));
        place.view(|view, cx| view.ask_tree(id, false, cx));
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(10));
            assert!(
                place.view(|view, _| view.asking.is_none()),
                "another is there"
            );
        }
    }
    // The empty one goes, and leaves the worktree to the other.
    place.view(|view, cx| view.end_running(&second, cx));
    place.ended();
    assert!(folder.exists());
}

#[gpui_kit::test]
fn a_new_session_nobody_wrote_in_takes_its_worktree_with_it(cx: &mut TestAppContext) {
    let mut place = Place::of("empty", cx);
    let (empty, worked) = (place.begin(""), place.begin(""));
    let (gone, stays) = (empty.place.clone(), worked.place.clone());
    std::fs::write(stays.join("b.txt"), "two\n").expect("written");
    place.shows(empty, "");
    place.shows(worked, "");
    place.ended();
    assert!(!gone.exists());
    let kept = place.begin("Fix the test");
    let kept_at = kept.place.clone();
    place.shows(kept, "fix the test");
    place.ended();
    assert!(stays.join("b.txt").exists(), "something lies in it");
    let last = place.begin("");
    place.shows(last, "");
    place.ended();
    assert!(kept_at.exists(), "somebody worked in it");
}

#[gpui_kit::test]
fn a_new_session_gets_a_worktree_and_leaves_none_behind_unmade(cx: &mut TestAppContext) {
    let mut place = Place::of("new", cx);
    let project = place.project.clone();
    place.view(|view, cx| view.new_in_tree(Some(project), String::new(), None, cx));
    let trees = place
        .home
        .canonicalize()
        .expect("a home")
        .join(".glut/worktrees");
    place.until(
        "it is made",
        |view| matches!(&view.stage, Stage::Starting(wanted) if wanted.folder.starts_with(&trees)),
    );
    let folder = place.view(|view, _| match &view.stage {
        Stage::Starting(wanted) => wanted.folder.clone(),
        _ => unreachable!("it starts"),
    });
    assert!(folder.join("a.txt").exists());
    let project = place.project.clone();
    place.view(|view, cx| view.open(Wanted::new(project), cx));
    place.ended();
    assert!(!folder.exists());
}
