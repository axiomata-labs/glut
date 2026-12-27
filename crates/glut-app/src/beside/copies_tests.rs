//! Subagents that change files, each in a copy of a real repository, under the real sandbox.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use glut::{FinishReason, Message};
use serde_json::{Value, json};

use super::testing::{calls, says, sends_to_edit, writes};
use super::tests::Talk;
use super::{CLOSING, Untaken};
use crate::worktree::testing::plain;

/// A lead that sends a subagent to edit for each of `agents`, and what these do.
fn script(
    agents: Vec<(&'static str, Vec<(u64, Value)>)>,
) -> HashMap<&'static str, Vec<(u64, Value)>> {
    let names: Vec<&str> = agents.iter().map(|(name, _)| *name).collect();
    let lead = vec![
        (0, sends_to_edit(&names)),
        (0, says("Started.")),
        (0, says("I see.")),
    ];
    let mut script = HashMap::from([("go", lead)]);
    script.extend(agents);
    script
}

fn runs(command: &str) -> Value {
    calls("bash", &json!({"command": command}).to_string())
}

/// Where the copies of the session's subagents lie.
fn copies(talk: &Talk) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(talk.parts.home.join(".glut/worktrees"));
    let mut places: Vec<PathBuf> = (entries.into_iter().flatten().flatten())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_none())
        .collect();
    places.sort();
    places
}

/// The snapshots kept of folders other than the session's own.
fn snapshots(talk: &Talk) -> usize {
    let root = talk.parts.config.snapshots.clone().unwrap();
    let own = glut::snapshot::store_of(&root, &talk.parts.config.cwd);
    let stores = std::fs::read_dir(root).into_iter().flatten().flatten();
    stores.filter(|store| store.path() != own).count()
}

fn waits_for(done: impl Fn() -> bool) {
    let began = Instant::now();
    while !done() {
        assert!(began.elapsed() < Duration::from_secs(10), "it never came");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// What the lead was told of its subagents' ends, as one text.
async fn told(talk: &mut Talk) -> String {
    let before = talk.conversation.len();
    talk.turn("and now?").await;
    let told = talk.conversation[before..].iter();
    let told: Vec<&str> = told.filter_map(|m| m.content.as_deref()).collect();
    told.join("\n")
}

fn read(folder: &Path, file: &str) -> Option<String> {
    std::fs::read_to_string(folder.join(file)).ok()
}

fn tidy(talk: Talk) {
    let _ = std::fs::remove_dir_all(talk.parts.home.parent().unwrap());
}

#[tokio::test]
async fn what_a_subagent_changes_stands_in_its_copy_and_goes_with_the_conversation() {
    if !glut::sandbox::available() {
        return;
    }
    let agents = vec![(
        "A",
        vec![
            (0, writes("a.txt", "two\n")),
            (0, writes("[glut] b.txt", "new\n")),
            (0, says("Both written.")),
        ],
    )];
    let mut talk = Talk::in_a_repository("beside-copy", script(agents)).await;
    talk.turn("go").await;
    assert!(talk.beside.at_work().iter().all(|worker| worker.in_copy));
    talk.until(|talk| !talk.ended().is_empty()).await;
    assert_eq!(talk.ended(), [(1, FinishReason::Answered)]);
    let repo = talk.parts.config.cwd.clone();
    assert_eq!(read(&repo, "a.txt").as_deref(), Some("one\n"));
    assert_eq!(read(&repo, "[glut] b.txt"), None);
    let places = copies(&talk);
    assert_eq!(places.len(), 1, "{places:?}");
    assert_eq!(read(&places[0], "a.txt").as_deref(), Some("two\n"));
    let left = Untaken {
        number: 1,
        label: "do A".to_owned(),
        files: Some(2),
    };
    assert_eq!(talk.beside.untaken(), [left]);
    let named = talk.beside.named().unwrap();
    assert!(
        named.starts_with("do A (2 files, not taken yet)"),
        "{named}"
    );
    let told = told(&mut talk).await;
    assert!(told.contains("Both written."), "{told}");
    assert!(
        told.contains("\n[glut] it changed 2 file(s) in its copy"),
        "{told}"
    );
    assert!(told.contains("`helper` \"subagent-1\""), "{told}");
    assert!(
        told.contains("[quoted glut] b.txt"),
        "a name is no word of Glut's: {told}"
    );
    assert_eq!(
        talk.beside.named().as_deref(),
        Some("do A (2 files, not taken yet)")
    );
    assert_eq!(snapshots(&talk), 1, "its steps were kept");

    talk.beside.close(CLOSING).await;
    assert!(copies(&talk).is_empty() && snapshots(&talk) == 0);
    assert!(talk.beside.untaken().is_empty());
    tidy(talk);
}

#[tokio::test]
async fn a_copy_nothing_was_changed_in_goes_at_once() {
    if !glut::sandbox::available() {
        return;
    }
    let agents = vec![("A", vec![(0, says("Nothing to do."))])];
    let mut talk = Talk::in_a_repository("beside-unchanged", script(agents)).await;
    talk.turn("go").await;
    talk.until(|talk| !talk.ended().is_empty()).await;
    assert!(talk.beside.untaken().is_empty());
    waits_for(|| copies(&talk).is_empty());
    let told = told(&mut talk).await;
    assert!(
        told.contains("[glut] it changed no file that git keeps"),
        "{told}"
    );
    assert!(
        talk.beside
            .work_of(1)
            .unwrap_err()
            .contains("no copy of subagent-1")
    );
    tidy(talk);
}

#[tokio::test]
async fn two_at_once_work_in_a_copy_each() {
    if !glut::sandbox::available() {
        return;
    }
    let agents = vec![
        ("A", vec![(0, writes("a.txt", "A\n")), (0, says("done"))]),
        ("B", vec![(0, writes("a.txt", "B\n")), (0, says("done"))]),
    ];
    let mut talk = Talk::in_a_repository("beside-two", script(agents)).await;
    talk.turn("go").await;
    talk.until(|talk| talk.ended().len() == 2).await;
    let places = copies(&talk);
    let written: Vec<_> = places.iter().map(|place| read(place, "a.txt")).collect();
    assert_eq!(written, [Some("A\n".to_owned()), Some("B\n".to_owned())]);
    assert_eq!(talk.beside.untaken().len(), 2);
    talk.beside.close(CLOSING).await;
    tidy(talk);
}

/// The words the commands put into a file of the copy are what they could read.
#[tokio::test]
async fn its_commands_neither_read_nor_change_the_repository_of_the_session() {
    if !glut::sandbox::available() {
        return;
    }
    let repo = "../../../../project";
    let (name, runs_it, script_of_its_own) = if cfg!(windows) {
        let text = format!(
            "'tried:' | Set-Content seen.txt\ncat {repo}/a.txt, {repo}/.git/config | Add-Content seen.txt\n\
             cat a.txt | Set-Content own.txt\necho no > {repo}/b.txt\necho no >> {repo}/a.txt\n\
             git log --oneline | Add-Content own.txt\n"
        );
        let runs = "powershell -NoProfile -ExecutionPolicy Bypass -File try.ps1";
        ("try.ps1", runs, text)
    } else {
        let text = format!(
            "cat {repo}/a.txt > seen.txt 2>&1\ncat {repo}/.git/config >> seen.txt 2>&1\ncat a.txt > own.txt\n\
             echo no > {repo}/b.txt\necho no >> {repo}/a.txt\ngit log --oneline >> own.txt\n"
        );
        ("try.sh", "sh try.sh", text)
    };
    // In a script, where no gate reads what it does: the sandbox alone holds it.
    let agents = vec![(
        "A",
        vec![
            (0, writes(name, &script_of_its_own)),
            (0, runs(runs_it)),
            (0, says("done")),
        ],
    )];
    let mut talk = Talk::in_a_repository("beside-hidden", script(agents)).await;
    talk.turn("go").await;
    talk.until(|talk| !talk.ended().is_empty()).await;
    assert_eq!(talk.asked, [Some("do A".to_owned())], "the owner hears who");
    let place = copies(&talk).remove(0);
    let seen = read(&place, "seen.txt").expect("the command ran");
    assert!(
        !seen.contains("one") && !seen.contains("bare"),
        "it read the repository: {seen}"
    );
    let own = read(&place, "own.txt").unwrap();
    assert!(
        own.lines().next() == Some("one") && own.contains("a.txt"),
        "{own}"
    );
    let repo = talk.parts.config.cwd.clone();
    assert_eq!(read(&repo, "a.txt").as_deref(), Some("one\n"));
    assert_eq!(read(&repo, "b.txt"), None);
    talk.beside.close(CLOSING).await;
    tidy(talk);
}

#[tokio::test]
async fn what_cannot_be_taken_is_told_and_kept_all_the_same() {
    // On Windows a command makes no link: its sandbox has not the right to.
    if cfg!(windows) || !glut::sandbox::available() {
        return;
    }
    let agents = vec![("A", vec![(0, runs("ln -s a.txt link")), (0, says("done"))])];
    let mut talk = Talk::in_a_repository("beside-link", script(agents)).await;
    talk.turn("go").await;
    talk.until(|talk| !talk.ended().is_empty()).await;
    assert_eq!(talk.beside.untaken()[0].files, Some(1));
    let told = told(&mut talk).await;
    assert!(told.contains("cannot be taken over: "), "{told}");
    talk.beside.close(CLOSING).await;
    tidy(talk);
}

/// Stopped, what it did so far is no less there; closed, it goes with its conversation.
#[tokio::test]
async fn one_called_off_leaves_what_it_did_unless_its_conversation_is_closed() {
    if !glut::sandbox::available() {
        return;
    }
    let slow = || vec![(0, writes("a.txt", "two\n")), (9_000, says("never"))];
    let agents = vec![("A", slow()), ("B", slow())];
    let mut talk = Talk::in_a_repository("beside-stopped", script(agents)).await;
    talk.turn("go").await;
    let wrote = |talk: &Talk| {
        let places = copies(talk);
        let wrote = |place: &PathBuf| read(place, "a.txt").as_deref() == Some("two\n");
        places.len() == 2 && places.iter().all(wrote)
    };
    talk.until(wrote).await;
    assert!(
        talk.beside
            .work_of(1)
            .unwrap_err()
            .contains("still working")
    );
    assert!(talk.beside.stop(1));
    talk.until(|talk| !talk.ended().is_empty()).await;
    assert_eq!(talk.ended(), [(1, FinishReason::Cancelled)]);
    assert_eq!(talk.beside.untaken()[0].files, Some(1));
    assert_eq!(
        talk.beside.named().as_deref(),
        Some("do B and do A (1 file, not taken yet)")
    );
    talk.beside.close(CLOSING).await;
    assert!(copies(&talk).is_empty());
    tidy(talk);
}

#[tokio::test]
async fn a_rewind_keeps_the_work_its_conversation_still_speaks_of_and_no_other() {
    if !glut::sandbox::available() {
        return;
    }
    let agents = vec![("A", vec![(0, writes("a.txt", "two\n")), (0, says("done"))])];
    let mut talk = Talk::in_a_repository("beside-rewound", script(agents)).await;
    talk.turn("go").await;
    talk.until(|talk| !talk.ended().is_empty()).await;
    talk.beside = talk.beside.rewound(&talk.conversation);
    assert_eq!(talk.beside.untaken().len(), 1);
    assert!(talk.beside.work_of(1).is_ok());
    let hands = &talk.beside.hands;
    assert!(hands.gives_copies(), "looked at once");
    talk.beside = talk.beside.rewound(&[Message::user("go")]);
    assert!(talk.beside.untaken().is_empty() && talk.beside.named().is_none());
    waits_for(|| copies(&talk).is_empty());
    tidy(talk);
}

#[test]
fn the_work_is_named_one_way_only() {
    use crate::beside::{is_reserved, name_of, numbered};
    assert_eq!(numbered(&name_of(12)), Some(12));
    for none in [
        "subagent-",
        "subagent-03",
        "subagent-+3",
        "subagent-x",
        "docs",
        "3",
    ] {
        assert_eq!(numbered(none), None, "{none}");
    }
    assert!(is_reserved("subagent-3") && is_reserved("subagent-03"));
    assert!(!is_reserved("subagent-docs") && !is_reserved("docs"));
}

/// Everything hangs together here: without a copy a subagent that edits runs within the turn, as ever.
#[tokio::test]
async fn copies_are_given_only_where_work_can_be_taken_and_commands_be_held() {
    let agents = vec![("A", vec![(0, writes("a.txt", "two\n")), (0, says("done"))])];
    let mut talk = Talk::in_a_repository("beside-within", script(agents)).await;
    let gives = |talk: &Talk| talk.beside.hands.gives_copies();
    assert!(!gives(&talk), "not known before the first turn");
    let engine = talk.beside.hands.state().engine.clone();
    talk.beside.for_turn(&engine).await;
    assert_eq!(gives(&talk), glut::sandbox::available());
    let link = &talk.parts.pane_link;
    link.set_lead(false);
    assert!(!gives(&talk), "a helper, an arena's model, an editor");
    talk.turn("go").await;
    assert!(
        talk.ended().is_empty(),
        "it was no subagent beside the turn"
    );
    let repo = talk.parts.config.cwd.clone();
    assert_eq!(read(&repo, "a.txt").as_deref(), Some("two\n"));
    assert!(copies(&talk).is_empty());

    // A repository whose own config runs a program is none Glut copies.
    plain(&repo, &["config", "core.fsmonitor", "./watch"]).unwrap();
    assert!(!super::copies::can_be_copied(&talk.parts));
    tidy(talk);
}
