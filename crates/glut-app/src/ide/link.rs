//! A session's side of the owner's editor (T64c), the same for every surface: which editor it is connected to, the
//! gate's questions shown there as diffs, and what an answer there comes to. The surface keeps its own card: the first
//! answer counts, and an answer in the editor is only ever one to the question its diff was opened for.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use glut::editor::EditorFiles;
use glut::permissions::{Answer, AskRequest, OwnersText};
use serde_json::Value;
use tokio::sync::mpsc;

use super::{Bridge, Found, Outcome, fitting};
use crate::ask::{self, Proposed, Renamed};
use crate::session::{Parts, Report};
use crate::{projects, text};

/// The session's connection to an editor, and its questions that stand open there.
#[derive(Default)]
pub struct Link {
    bridge: Option<Arc<Bridge>>,
    /// The owner let go of the editor (`/ide off`): one still being connected to is not taken, none looked for.
    let_go: bool,
    /// The ports of the editors looked at so far: each is taken by itself, or offered, once.
    seen: Vec<u16>,
    /// How many diffs were opened, for their ids.
    diffs: u32,
    open: Vec<OpenDiff>,
    /// The editor's name where none is connected: for tests and pictures.
    #[cfg(any(test, feature = "testing"))]
    named: Option<String>,
}

/// A question of the gate as it stands in the editor.
struct OpenDiff {
    /// The surface's number of the question.
    question: u64,
    /// One per tab: an edit's one, a rename's one per file (T91) — an answer in any of them answers the question.
    ids: Vec<String>,
    opened: Instant,
    /// The very call the question was about as its diff opened, by the gate: the owner's own text is written for no
    /// other one, not even for the same file.
    arguments: Option<Value>,
    /// The file as the model's edit would leave it: what the owner's own text is told against (T91); `None` for a
    /// rename, whose files take no text of the owner's.
    proposed: Option<String>,
    /// The file the diff showed the change of, where there was one: the owner's text is written only over it.
    based_on: Option<String>,
}

/// What came of an answer in the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Word {
    /// Nothing: closed unanswered, or no question stands open under it.
    Nothing,
    /// The owner answered this question.
    Answers(u64, Answer),
    /// The owner changed lines where none of theirs are taken: that is no yes, the question stays.
    OwnLines,
}

/// The editors that fit a session which looked for one.
#[derive(Debug)]
pub enum Look {
    /// None that was not seen before.
    Nothing,
    One(Found),
    Several(Vec<Found>),
}

impl Link {
    /// The editor the session is connected to, by the name it gives itself; `None` once it answers no more.
    pub fn name(&self) -> Option<String> {
        #[cfg(any(test, feature = "testing"))]
        if let Some(name) = &self.named {
            return Some(name.clone());
        }
        let bridge = self.bridge.as_ref().filter(|bridge| !bridge.gone())?;
        Some(text::clean(&bridge.found.ide))
    }

    /// Looks for an editor to connect to unasked: none while one is connected or after the owner let go.
    pub fn look(&mut self, home: &Path, cwd: &Path) -> Look {
        if self.let_go || self.name().is_some() {
            return Look::Nothing;
        }
        let mut fits = fitting(home, cwd);
        let new = fits.iter().any(|found| !self.seen.contains(&found.port));
        self.seen.extend(fits.iter().map(|found| found.port));
        match fits.len() {
            _ if !new => Look::Nothing,
            1 => Look::One(fits.remove(0)),
            _ => Look::Several(fits),
        }
    }

    /// Connects to the editor `found` in the background: the outcome comes as [`Report::Ide`]. Inside a runtime.
    pub fn connect(&mut self, found: Found, reports: mpsc::UnboundedSender<Report>) {
        self.let_go = false;
        self.seen.push(found.port);
        let name = text::clean(&found.ide);
        tokio::spawn(async move {
            let made = Bridge::connect(found).await.map_err(|reason| {
                tr!(ide_failed, ide = name, reason = text::clean(&reason)).to_string()
            });
            let _ = reports.send(Report::Ide(made));
        });
    }

    /// The connection was made: the session's file tools and turns know of the editor from now on. Its name, or `None`
    /// where the owner let go meanwhile.
    pub fn made(&mut self, bridge: Arc<Bridge>, parts: &Parts) -> Option<String> {
        if self.let_go {
            return None;
        }
        self.close_all();
        parts
            .tools
            .editor()
            .set(Some(Arc::clone(&bridge) as Arc<dyn EditorFiles>));
        self.bridge = Some(bridge);
        self.name()
    }

    /// Lets go of the editor: the file tools and the turns are the disk's and the owner's words alone again.
    pub fn let_go(&mut self, parts: &Parts) {
        self.let_go = true;
        self.close_all();
        parts.tools.editor().set(None);
        self.bridge = None;
    }

    /// Glut wrote `path`: the editor reads it again.
    pub fn wrote(&self, path: PathBuf) {
        if let Some(bridge) = &self.bridge {
            let bridge = Arc::clone(bridge);
            let runtime = bridge.runtime.clone();
            runtime.spawn(async move { bridge.changed(&[path]).await });
        }
    }

    /// Shows the question just opened, the surface's number `question` in `session`, as the editor's diff — where it is
    /// about a change the editor can show ([`ask::proposed`], [`ask::renamed`]; `earlier` as there). The answer comes
    /// as [`Report::EditorDiff`].
    pub fn show(
        &mut self,
        parts: &Parts,
        session: &str,
        question: u64,
        request: &AskRequest,
        earlier: impl IntoIterator<Item = Value>,
        reports: &mpsc::UnboundedSender<Report>,
    ) {
        let Some(bridge) = self.bridge.clone() else {
            return;
        };
        match ask::renamed(parts, request) {
            Some(Renamed::Files(files)) => {
                return self.show_rename(parts, session, question, files, reports);
            }
            Some(Renamed::TooMany) => {
                let said = tr!(ide_rename_here).to_string();
                let runtime = bridge.runtime.clone();
                runtime.spawn(async move { bridge.notify(&said).await });
                return;
            }
            None => {}
        }
        let Some(Proposed { old, new }) = ask::proposed(parts, request, earlier) else {
            return;
        };
        let id = self.next_id(session);
        self.open.push(OpenDiff {
            question,
            ids: vec![id.clone()],
            opened: Instant::now(),
            arguments: asked(parts),
            proposed: Some(new.clone()),
            based_on: old.clone(),
        });
        let title = match &request.from {
            Some(from) => format!("{} · {}", text::clean(from), text::clean(&request.target)),
            None => text::clean(&request.target),
        };
        let full = ask::folder(parts).join(&request.target);
        let (reports, runtime) = (reports.clone(), bridge.runtime.clone());
        runtime.spawn(async move {
            let outcome = bridge
                .open_diff(&id, &full, old.as_deref(), &new, &title, true)
                .await;
            let _ = reports.send(Report::EditorDiff(id, outcome));
        });
    }

    /// T91: each of `files` a rename changes as a diff of its own, as the rename would leave it: its path, its text and
    /// the new one, read through the folder's guard before the question.
    fn show_rename(
        &mut self,
        parts: &Parts,
        session: &str,
        question: u64,
        files: Vec<(String, String, String)>,
        reports: &mpsc::UnboundedSender<Report>,
    ) {
        let Some(bridge) = self.bridge.clone() else {
            return;
        };
        let base = self.next_id(session);
        let ids: Vec<String> = (1..=files.len()).map(|at| format!("{base}-{at}")).collect();
        let folder = ask::folder(parts);
        self.open.push(OpenDiff {
            question,
            ids: ids.clone(),
            opened: Instant::now(),
            arguments: asked(parts),
            proposed: None,
            based_on: None,
        });
        for (id, (path, old, new)) in ids.into_iter().zip(files) {
            let title = format!("rename · {}", text::clean(&path));
            let full = folder.join(&path);
            let (bridge, reports) = (Arc::clone(&bridge), reports.clone());
            let runtime = bridge.runtime.clone();
            runtime.spawn(async move {
                let outcome = bridge
                    .open_diff(&id, &full, Some(&old), &new, &title, false)
                    .await;
                let _ = reports.send(Report::EditorDiff(id, outcome));
            });
        }
    }

    /// Unique across sessions and windows: two of Glut's may share one editor.
    fn next_id(&mut self, session: &str) -> String {
        self.diffs += 1;
        format!("{}-{session}-{}", std::process::id(), self.diffs)
    }

    /// What `outcome` of the diff `id` comes to. The owner's own text is handed to the gate here, before the answer the
    /// surface gives it.
    pub fn answered(&mut self, id: &str, outcome: Outcome, parts: &Parts) -> Word {
        let holds = |diff: &OpenDiff| diff.ids.iter().any(|own| own == id);
        let Some(at) = self.open.iter().position(holds) else {
            return Word::Nothing;
        };
        // One tab of a rename's closed unanswered: the others still ask.
        if outcome == Outcome::Closed && self.open[at].ids.len() > 1 {
            self.open[at].ids.retain(|own| own != id);
            return Word::Nothing;
        }
        let mut diff = self.open.remove(at);
        // The question is answered by this tab: a rename's other tabs close.
        diff.ids.retain(|own| own != id);
        self.close(diff.ids);
        match outcome {
            Outcome::Closed => Word::Nothing,
            Outcome::Rejected => Word::Answers(diff.question, Answer::Deny),
            // An accept sooner than a person reads is no person's.
            Outcome::Accepted(_) if diff.opened.elapsed() < ask::SETTLE => {
                Word::Answers(diff.question, Answer::Deny)
            }
            Outcome::Accepted(None) => Word::Answers(diff.question, Answer::Allow),
            // T91: the owner changed the right side — their text is written, and the model told so. A rename replaces
            // the old name or nothing, and a gate that holds this call no more would write the model's text: neither
            // is what the owner said yes to.
            Outcome::Accepted(Some(text)) => match (diff.proposed, parts.tools.gate()) {
                (Some(proposed), Some(gate))
                    if diff.arguments.is_some() && gate.asked_arguments() == diff.arguments =>
                {
                    gate.answer_with_text(OwnersText {
                        text,
                        proposed,
                        based_on: diff.based_on,
                    });
                    Word::Answers(diff.question, Answer::Allow)
                }
                _ => Word::OwnLines,
            },
        }
    }

    /// Closes the diffs whose question stands open no more, by the surface's word: it was answered there, or went.
    pub fn keep(&mut self, stands: impl Fn(u64) -> bool) {
        let gone = self.open.extract_if(.., |diff| !stands(diff.question));
        let ids: Vec<String> = gone.flat_map(|diff| diff.ids).collect();
        self.close(ids);
    }

    fn close_all(&mut self) {
        self.keep(|_| false);
    }

    /// Closes the editor's tabs `ids`.
    fn close(&self, ids: Vec<String>) {
        let Some(bridge) = self.bridge.clone().filter(|_| !ids.is_empty()) else {
            return;
        };
        let runtime = bridge.runtime.clone();
        runtime.spawn(async move {
            for id in ids {
                bridge.close_diff(&id).await;
            }
        });
    }

    /// Stands in for a diff the editor shows, for a surface's own tests: one of `question`, `ids` its tabs, open long
    /// enough to be answered.
    #[cfg(any(test, feature = "testing"))]
    pub fn stands_for_tests(&mut self, question: u64, ids: &[&str], proposed: Option<&str>) {
        self.open.push(OpenDiff {
            question,
            ids: ids.iter().map(|id| (*id).to_owned()).collect(),
            opened: Instant::now()
                .checked_sub(ask::SETTLE)
                .unwrap_or_else(Instant::now),
            arguments: None,
            proposed: proposed.map(str::to_owned),
            based_on: None,
        });
    }

    /// Reads as connected to the editor `name`.
    #[cfg(any(test, feature = "testing"))]
    pub fn named_for_tests(&mut self, name: &str) {
        self.named = Some(name.to_owned());
    }
}

/// The arguments of the call the gate asks about now.
fn asked(parts: &Parts) -> Option<Value> {
    parts.tools.gate()?.asked_arguments()
}

/// An editor as the owner picks it among several: its name, and the folders it has open.
pub fn told_apart(found: &Found, home: &Path) -> (String, String) {
    let folders: Vec<String> = found
        .folders
        .iter()
        .map(|folder| text::clean(&projects::shown_path(folder, home)))
        .collect();
    let name = format!("{} :{}", text::clean(&found.ide), found.port);
    (name, folders.join(", "))
}

#[cfg(test)]
mod link_tests {
    use serde_json::json;

    use super::super::tests;
    use super::*;
    use crate::session;
    use glut::paths::Real as _;

    fn link(question: u64, ids: &[&str], proposed: Option<&str>) -> Link {
        let mut link = Link::default();
        link.stands_for_tests(question, ids, proposed);
        link
    }

    #[test]
    fn an_answer_is_one_to_the_question_its_diff_was_opened_for_and_only_once() {
        let (parts, _) = session::for_tests();
        let mut link = link(7, &["a"], Some("new"));
        link.stands_for_tests(8, &["b"], Some("other"));
        let yes = Outcome::Accepted(None);
        assert_eq!(link.answered("c", yes.clone(), &parts), Word::Nothing);
        let answer = Word::Answers(8, Answer::Allow);
        assert_eq!(link.answered("b", yes.clone(), &parts), answer);
        assert_eq!(link.answered("b", yes.clone(), &parts), Word::Nothing);
        link.keep(|question| question != 7);
        assert_eq!(link.answered("a", yes, &parts), Word::Nothing, "it went");
    }

    #[test]
    fn a_yes_sooner_than_a_person_reads_is_a_no() {
        let (parts, _) = session::for_tests();
        let mut link = link(1, &["a"], Some("new"));
        link.open[0].opened = Instant::now();
        assert_eq!(
            link.answered("a", Outcome::Accepted(None), &parts),
            Word::Answers(1, Answer::Deny)
        );
    }

    /// T91: a rename's diffs answer together — a closed one leaves the others asking, an accept in any answers it, and
    /// one with the owner's own lines is no yes.
    #[test]
    fn a_renames_tabs_answer_together_and_own_lines_are_no_yes() {
        let (parts, _) = session::for_tests();
        let mut link = link(1, &["r-1", "r-2", "r-3"], None);
        assert_eq!(link.answered("r-1", Outcome::Closed, &parts), Word::Nothing);
        assert_eq!(link.open[0].ids, ["r-2", "r-3"]);
        let own = Outcome::Accepted(Some("changed".into()));
        assert_eq!(link.answered("r-2", own.clone(), &parts), Word::OwnLines);
        assert!(link.open.is_empty());
        link.stands_for_tests(1, &["r-4", "r-5"], None);
        assert_eq!(
            link.answered("r-5", Outcome::Accepted(None), &parts),
            Word::Answers(1, Answer::Allow)
        );
        // The gate holds no such call any more: it would write the model's text, not the owner's.
        link.stands_for_tests(2, &["e"], Some("new"));
        assert_eq!(link.answered("e", own, &parts), Word::OwnLines);
    }

    /// From the connection to the answer, against an editor that says yes to a new text `b` a while later and gives its
    /// own lines back to any other.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_question_stands_in_the_editor_and_its_answer_comes_back() {
        const TOKEN: &str = "0123456789abcdef0123";
        let (mut parts, _) = session::for_tests();
        let folder = parts.home.join("work");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("a.rs"), "a").unwrap();
        parts.config.cwd = folder.real().unwrap();
        let port = tests::editor(TOKEN).await;
        let (reports, mut inbox) = mpsc::unbounded_channel();
        let mut link = Link::default();
        link.connect(tests::found(port, TOKEN), reports.clone());
        let Some(Report::Ide(Ok(bridge))) = inbox.recv().await else {
            panic!("connected");
        };
        assert_eq!(link.made(bridge, &parts).as_deref(), Some("Neovim"));
        assert!(
            parts.tools.editor().get().is_some(),
            "the file tools ask it"
        );
        let request = AskRequest {
            tool: "edit_file".into(),
            target: "a.rs".into(),
            scopes: Vec::new(),
            from: None,
            plugin: None,
            keychain: false,
            unsandboxed: false,
            note: None,
        };
        for (new, wants) in [
            ("b", Word::Answers(1, Answer::Allow)),
            ("c", Word::OwnLines),
        ] {
            let args = json!({"path": "a.rs", "old_string": "a", "new_string": new});
            link.show(&parts, "s", 1, &request, [args], &reports);
            assert_eq!(link.open.len(), 1);
            let Some(Report::EditorDiff(id, outcome)) = inbox.recv().await else {
                panic!("answered");
            };
            assert_eq!(link.answered(&id, outcome, &parts), wants);
        }
        // Nothing the editor could show: no diff.
        link.show(&parts, "s", 2, &request, [], &reports);
        assert!(link.open.is_empty());
        link.let_go(&parts);
        assert!(link.name().is_none() && parts.tools.editor().get().is_none());
        // One still being made as the owner let go is not taken.
        let bridge = Bridge::connect(tests::found(port, TOKEN)).await.unwrap();
        assert!(link.made(bridge, &parts).is_none());
        let _ = std::fs::remove_dir_all(&parts.home);
    }

    #[test]
    fn an_editor_is_looked_at_once_and_none_after_the_owner_let_go() {
        let (parts, _) = session::for_tests();
        let mut link = Link::default();
        assert!(matches!(
            link.look(&parts.home, &parts.config.cwd),
            Look::Nothing
        ));
        link.let_go(&parts);
        assert!(link.let_go && link.name().is_none());
    }
}
