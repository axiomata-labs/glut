//! The owner's goal (`/goal`) in a real window of GPUI's, on a model that answers by a script: from the card to what is
//! reached, over the field and behind the window.

use std::time::Duration;

use glut::permissions::Mode;
use glut_app::ask::SETTLE;
use glut_app::beside::testing::{says, writes};
use glut_app::team::Agent as _;
use glut_app::texts::t as words;
use glut_app::tr;
use gpui_kit::TestAppContext;
use serde_json::Value;

use super::Stage;
use super::subagents_tests::Scripted;
use crate::live::Live;
use crate::live::tests::live;
use crate::panel::State;

/// How the question for a command begins, and a round of the goal.
const PROPOSES: &str = "[Glut asks, not the owner.";
const ROUND: &str = "<goal_round number=";

/// How the critic is asked.
const JUDGES: &str = "The owner has set a goal, and a model works";

/// Passes once `done.txt` says yes.
fn says_yes() -> &'static str {
    match cfg!(windows) {
        true => "if ((Get-Content done.txt) -ne 'yes') { exit 1 }",
        false => "grep yes done.txt",
    }
}

/// The model proposes the command that shows the goal, and does `rounds`.
fn script(rounds: Vec<Value>) -> Vec<(&'static str, Vec<(u64, Value)>)> {
    let proposed = format!("COMMAND: {}\nSHOWS: goal", says_yes());
    let at_once = |replies: Vec<Value>| replies.into_iter().map(|reply| (0, reply)).collect();
    vec![
        (PROPOSES, at_once(vec![says(&proposed)])),
        (ROUND, at_once(rounds)),
    ]
}

impl Scripted<'_> {
    /// `/goal <text>`, and the owner's yes to its card as it stands.
    fn sets(&mut self, text: &str) {
        self.says(&format!("/goal {text}"));
        self.until(|live| !live.asks.is_empty());
        self.lasts(SETTLE + Duration::from_millis(100));
        self.opened.read_the_card();
        self.lasts(SETTLE + Duration::from_millis(100));
        // ⏎ in a field goes on to the key that sends.
        self.opened.strikes("tab");
        self.opened.strikes("enter");
        self.lasts(SETTLE + Duration::from_millis(100));
        self.opened.strikes("enter");
        assert!(self.session(|live| live.asks.is_empty()), "it is sent");
    }

    fn talk(&mut self) -> String {
        self.session(|live| format!("{:?}", live.talk.said))
    }
}

#[gpui_kit::test]
fn a_goal_goes_round_after_round_until_its_command_passes(cx: &mut TestAppContext) {
    if !glut::sandbox::available() {
        return;
    }
    let rounds = vec![
        says("I looked around."),
        writes("done.txt", "yes\n"),
        says("There."),
    ];
    let (mut scripted, _repo) = Scripted::leading("gui-goal", Mode::Auto, script(rounds), cx);
    scripted.sets("done.txt says yes");
    scripted.until(|live| live.kept.marks.len() == 1);
    assert!(scripted.draws("goal"), "it stands over the field");
    let title = scripted.session(|live| live.kept.title.clone());
    assert_eq!(title, "done.txt says yes");
    scripted.until(|live| live.goal.is_none());
    let talk = scripted.talk();
    assert!(talk.contains(&words().goal_reached.of(2)), "{talk}");
    let marks = scripted.session(|live| {
        let marks = live.kept.marks.iter().map(|mark| mark.prompt.clone());
        marks.collect::<Vec<_>>()
    });
    let round = |n: u32| tr!(goal_line_round, round = n, most = 20);
    assert_eq!(marks, [round(1), round(2)]);
    assert!(scripted.session(|live| live.kept.goal.is_none() && !live.busy()));
    assert!(!scripted.draws("goal"));
}

#[gpui_kit::test]
fn the_stop_key_pauses_a_look_and_what_was_written_meanwhile_goes_on(cx: &mut TestAppContext) {
    if !glut::sandbox::available() {
        return;
    }
    let answers = script(vec![says("Not yet."), says("It is fine.")]);
    let (mut scripted, repo) = Scripted::leading("gui-goal-stop", Mode::Auto, answers, cx);
    scripted.sets("done.txt says yes");
    scripted.until(|live| live.kept.marks.len() == 1 && live.is_looked_at());
    scripted.says("And the title?");
    assert_eq!(scripted.session(|live| live.waiting.len()), 1);
    let view = scripted.opened.view.clone();
    view.update(scripted.opened.visual, |view, cx| view.stop(cx));
    let held = |live: &Live| live.goal.is_some() && !live.follows_goal();
    assert!(scripted.session(held));
    scripted.until(|live| !live.busy() && live.waiting.is_empty());
    assert!(scripted.talk().contains("It is fine."));
    scripted.lasts(Duration::from_millis(200));
    assert!(scripted.session(|live| !live.busy()), "it stays so");
    // The key over the field lets it go on.
    std::fs::write(repo.join("done.txt"), "yes\n").unwrap();
    scripted.says("/goal resume");
    scripted.until(|live| live.goal.is_none());
}

#[gpui_kit::test]
fn behind_the_window_a_goal_works_on_and_asks_the_owner(cx: &mut TestAppContext) {
    if !glut::sandbox::available() {
        return;
    }
    let asks = script(vec![says("QUESTION: Which name?")]);
    let (mut scripted, _repo) = Scripted::leading("gui-goal-behind", Mode::Auto, asks, cx);
    scripted.sets("done.txt says yes");
    scripted.until(Live::follows_goal);
    let view = scripted.opened.view.clone();
    view.update(scripted.opened.visual, |view, cx| {
        let other = Stage::Talking(Box::new(live()));
        let Stage::Talking(before) = std::mem::replace(&mut view.stage, other) else {
            panic!("one ran");
        };
        view.put_behind(before, None, None);
        cx.notify();
    });
    let waits = |live: &Live| {
        let goal = live.goal.as_ref();
        goal.is_some_and(|goal| goal.follows() && !goal.goes_on()) && !live.busy()
    };
    scripted.until(waits);
    let behind = scripted.opened.behind();
    assert_eq!(behind, [("done.txt says yes".into(), State::Waiting)]);
    assert!(scripted.talk().contains("Which name?"));
}

#[gpui_kit::test]
fn without_a_command_the_critic_decides_and_what_it_costs_counts(cx: &mut TestAppContext) {
    let mut answers = script(vec![says("There."), says("With a title now.")]);
    answers[0].1 = vec![(0, says("COMMAND: none"))];
    answers.push((
        JUDGES,
        vec![
            (0, says("There is no title.\nGOAL: closer")),
            (0, says("All of it is there.\nGOAL: reached")),
        ],
    ));
    let (mut scripted, _repo) = Scripted::leading("gui-goal-critic", Mode::Auto, answers, cx);
    let before = scripted.session(|live| live.used().tokens);
    scripted.sets("the README has a title");
    scripted.until(|live| live.goal.is_none());
    let talk = scripted.talk();
    assert!(talk.contains(&words().goal_reached.of(2)), "{talk}");
    // The proposal, two rounds and two looks of the critic's, four tokens each.
    assert_eq!(scripted.session(|live| live.used().tokens) - before, 20);
}

#[gpui_kit::test]
fn a_new_conversation_ends_the_goal_and_a_stop_from_elsewhere_holds_it(cx: &mut TestAppContext) {
    if !glut::sandbox::available() {
        return;
    }
    let answers = script(vec![says("Not yet."), says("Not yet.")]);
    let (mut scripted, _repo) = Scripted::leading("gui-goal-clear", Mode::Auto, answers, cx);
    scripted.sets("done.txt says yes");
    scripted.until(|live| live.kept.marks.len() == 1 && live.is_looked_at());
    let (view, id) = (scripted.opened.view.clone(), scripted.id.clone());
    view.update(scripted.opened.visual, |view, cx| view.stop_of(&id, cx));
    assert!(scripted.session(|live| live.goal.is_some() && !live.follows_goal() && !live.busy()));
    scripted.says("/goal resume");
    scripted.until(Live::follows_goal);
    scripted.says("/clear");
    // This window has no project to begin the new one in; what counts is that nothing works on behind it.
    let over = scripted.window(|view, id| {
        let live = view.each_live().find(|live| live.kept.id == id);
        live.is_none_or(|live| live.goal.is_none() && live.kept.goal.is_none() && !live.busy())
    });
    assert!(over);
}

#[gpui_kit::test]
fn a_long_command_stands_whole_on_its_card(cx: &mut TestAppContext) {
    let proposed = says("COMMAND: git status\nSHOWS: goal");
    let asks = vec![(PROPOSES, vec![(0, proposed)])];
    let (mut scripted, _repo) = Scripted::leading("gui-goal-long", Mode::Auto, asks, cx);
    scripted.says("/goal done.txt says yes");
    scripted.until(|live| !live.asks.is_empty());
    assert!(!scripted.draws("form-whole"), "it stands in its field");
    scripted.lasts(SETTLE + Duration::from_millis(100));
    scripted.opened.strikes("tab");
    let more = " && cargo test --workspace --all-targets";
    scripted.opened.visual.simulate_input(more);
    assert!(scripted.draws("form-whole"));
}
