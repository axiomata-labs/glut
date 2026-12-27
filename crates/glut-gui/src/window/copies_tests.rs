//! The work of subagents that change files in copies of their own (#135), in a real window of GPUI's: seen over the
//! field and among the agents, taken over by the model, asked about before it would be lost.

use std::path::Path;
use std::time::Duration;

use glut::permissions::Mode;
use glut_app::beside::testing::{says, sends_to_edit, takes, writes};
use gpui_kit::TestAppContext;
use serde_json::Value;

use super::card_tests::LOOKS;
use super::commands::Question;
use super::subagents_tests::Scripted;
use crate::live::Live;
use crate::overview::Tab;

/// A lead that sends `A` to write "two" into `a.txt`, "one" before, and does `next` as it is back.
fn script(next: Vec<Value>) -> Vec<(&'static str, Vec<(u64, Value)>)> {
    let first = [sends_to_edit(&["A"]), says("Started.")];
    let lead = first.into_iter().chain(next).map(|reply| (0, reply));
    let works = [(0, writes("a.txt", "two\n")), (400, says("Written."))];
    vec![("go", lead.collect()), ("A", works.into())]
}

fn a_txt(repo: &Path) -> String {
    std::fs::read_to_string(repo.join("a.txt")).unwrap()
}

fn tidy(repo: &Path) {
    let _ = std::fs::remove_dir_all(repo.parent().unwrap());
}

/// What the owner reads of all copies together.
fn copies(scripted: &mut Scripted) -> Option<String> {
    scripted.session(Live::copies_said)
}

/// The owner's key on the card, once it may be given.
fn answers(scripted: &mut Scripted, key: &'static str) {
    scripted.until(|live| !live.asks.is_empty());
    scripted.lasts(Duration::from_millis(500));
    scripted.opened.read_the_card();
    scripted.lasts(Duration::from_millis(500));
    scripted.opened.strikes(key);
    assert!(scripted.session(|live| live.asks.is_empty()), "{key}");
}

#[gpui_kit::test]
fn what_a_subagent_changed_in_its_copy_comes_over_as_its_lead_takes_it(cx: &mut TestAppContext) {
    if !glut::sandbox::available() {
        return;
    }
    let script = script(vec![takes(1), says("Taken.")]);
    let (mut scripted, repo) = Scripted::leading("gui-takes", Mode::AcceptEdits, script, cx);
    scripted.says("go");
    scripted.until(|live| !live.busy());
    let said = copies(&mut scripted);
    assert_eq!(said.as_deref(), Some("in its own copy"));
    scripted.until(|live| live.subagents() == 0);
    let said = copies(&mut scripted);
    assert_eq!(said.as_deref(), Some("1 file, not taken yet"));
    assert!(scripted.draws("subagents"), "the line over the field stays");
    assert_eq!(a_txt(&repo), "one\n");
    scripted.until(Live::busy);
    scripted.until(|live| !live.busy());
    assert_eq!(a_txt(&repo), "two\n");
    assert_eq!(copies(&mut scripted), None);
    assert!(!scripted.draws("subagents"));
    let told = scripted.session(|live| format!("{:?}", live.talk));
    assert!(told.contains("its copy is gone"), "{told}");
    tidy(&repo);
}

/// The owner's no to the files is a no to all of them, and the work stays for a later yes.
#[gpui_kit::test]
fn a_refused_take_changes_nothing_and_loses_nothing(cx: &mut TestAppContext) {
    if !glut::sandbox::available() {
        return;
    }
    let next = vec![takes(1), says("Refused."), takes(1), says("Taken.")];
    let (mut scripted, repo) = Scripted::leading("gui-refused", Mode::Default, script(next), cx);
    scripted.says("go");
    let asked = |live: &Live| {
        let open = live.asks.first().and_then(|open| open.gate());
        open.map(|gate| (gate.request.tool.clone(), gate.request.from.clone()))
    };
    scripted.until(|live| !live.asks.is_empty());
    let request = scripted.session(asked);
    assert_eq!(request, Some(("write_file".into(), Some("do A".into()))));
    answers(&mut scripted, "y");
    scripted.until(|live| !live.asks.is_empty());
    assert_eq!(scripted.session(asked), Some(("take_work".into(), None)));
    answers(&mut scripted, "n");
    scripted.until(|live| !live.busy());
    assert_eq!(a_txt(&repo), "one\n");
    let said = copies(&mut scripted);
    assert_eq!(said.as_deref(), Some("1 file, not taken yet"));
    scripted.says("take it after all");
    answers(&mut scripted, "y");
    scripted.until(|live| !live.busy());
    assert_eq!(
        (a_txt(&repo).as_str(), copies(&mut scripted)),
        ("two\n", None)
    );
    tidy(&repo);
}

#[gpui_kit::test]
fn a_conflict_takes_nothing_over_and_the_work_is_asked_about_before_it_goes(
    cx: &mut TestAppContext,
) {
    if !glut::sandbox::available() {
        return;
    }
    let script = script(vec![takes(1), says("A conflict.")]);
    let (mut scripted, repo) = Scripted::leading("gui-conflict", Mode::AcceptEdits, script, cx);
    scripted.says("go");
    // Not while the copy is made: it begins as the folder stands then.
    scripted
        .until(|live| !live.busy() && live.copies_said().is_some_and(|said| said.contains('1')));
    std::fs::write(repo.join("a.txt"), "the owner's\n").unwrap();
    scripted.until(Live::busy);
    scripted.until(|live| !live.busy());
    assert_eq!(a_txt(&repo), "the owner's\n");
    let told = scripted.session(|live| format!("{:?}", live.talk));
    assert!(told.contains("send a subagent anew"), "{told}");

    let named = scripted.session(Live::subagents_named);
    assert_eq!(named.as_deref(), Some("do A (1 file, not taken yet)"));
    let view = scripted.opened.view.clone();
    let quits = view.update(scripted.opened.visual, |view, cx| view.may_quit(cx));
    assert!(!quits, "the end asks first");
    let own = scripted.id.clone();
    view.update(scripted.opened.visual, |view, cx| {
        view.quitting = false;
        view.close_or_ask(&own, true, cx);
    });
    let asks = scripted
        .window(|view, id| matches!(&view.asking, Some(Question::Close(asked)) if asked == id));
    assert!(asks);
    view.update(scripted.opened.visual, |view, cx| {
        view.asking = None;
        view.show_overview(Tab::Agents, cx);
        view.ask_rewind(0, "go".into(), cx);
    });
    assert!(scripted.draws("rewind-ends"), "said before it goes");
    view.update(scripted.opened.visual, |view, cx| {
        view.rewind_answer(true, cx)
    });
    assert_eq!(copies(&mut scripted), None);
    let places = repo.parent().unwrap().join("home/.glut/worktrees");
    let stays = || std::fs::read_dir(&places).into_iter().flatten().count() > 0;
    for _ in 0..LOOKS {
        if !stays() {
            break;
        }
        scripted.lasts(Duration::from_millis(20));
    }
    assert!(!stays(), "the copy went with the conversation");
    tidy(&repo);
}
