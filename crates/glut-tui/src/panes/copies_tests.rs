//! The work of subagents that change files in copies of their own (#135), in the terminal's session: seen under the
//! input and in the Agents tab, taken over by the model, asked about before it would be lost.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use glut::permissions::Mode;
use serde_json::Value;

use super::*;
use crate::beside::testing::{self, says, sends_to_edit, takes, writes};

const YES: KeyCode = KeyCode::Char('y');
const NO: KeyCode = KeyCode::Char('n');

/// A pane whose session leads in a repository of its own, its model and its subagents on a script.
pub(super) struct Lead {
    pub(super) panes: Panes,
    inlets: Inlets,
    pub(super) repo: PathBuf,
}

/// The lead sends `A` to edit and says so, then does `next` as it is back; `A` does `works`.
pub(super) type Script = Vec<(&'static str, Vec<(u64, Value)>)>;

fn script(next: Vec<Value>, works: Vec<Value>) -> Script {
    let first = [sends_to_edit(&["A"]), says("Started.")];
    let at_once = |replies: Vec<Value>| replies.into_iter().map(|reply| (0, reply)).collect();
    vec![
        ("go", at_once(first.into_iter().chain(next).collect())),
        ("A", at_once(works)),
    ]
}

/// The work that all of these tests are about: `a.txt`, "one" before, says "two".
fn writes_two() -> Vec<Value> {
    vec![writes("a.txt", "two\n"), says("Written.")]
}

/// Longer than what is waited for takes on the slowest machine: only what hangs takes it.
const HANGS: Duration = Duration::from_secs(180);

/// Its tile tells of its end, and the turn on it is yet to begin.
fn is_back(app: &App) -> bool {
    let agents = app.transcript.agents();
    let runs = |state| state == crate::transcript::ToolState::Running;
    !agents.iter().any(|(_, agent)| runs(agent.state)) && app.beside_due().is_some()
}

impl Lead {
    pub(super) async fn new(name: &str, mode: Mode, script: Script) -> Self {
        let made = testing::session(script.into_iter().collect()).await;
        let (mut parts, engine, send, reports) = made;
        let repo = testing::in_a_repository(name, &mut parts, &send, mode, &["task"]).await;
        let app = App::new(Arc::new(parts), engine, send);
        let (mut panes, inlets) = Panes::new(app, reports, true, Servers::Owner);
        panes.sync();
        Lead {
            panes,
            inlets,
            repo,
        }
    }

    pub(super) fn app(&mut self) -> &mut App {
        &mut self.panes.list[0].app
    }

    /// Lets the session go on until `done`, as the screen's loop does: what is due begins.
    pub(super) async fn until(&mut self, done: impl Fn(&App) -> bool) {
        let host: Arc<dyn Host> = Arc::new(crate::Standalone);
        let began = Instant::now();
        while !done(self.app()) {
            if began.elapsed() > HANGS {
                panic!("nothing came:\n{}", self.draws());
            }
            while let Ok((id, report)) = self.inlets.reports.try_recv() {
                self.panes.on_report(id, report);
            }
            self.panes.settle(&host);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// Until the turn the owner began is over and the subagent is back, before anything follows it.
    async fn back(&mut self) {
        self.app().send("go".into());
        self.until(is_back).await;
    }

    /// Until the turn that begins on it is over.
    async fn goes_on(&mut self) {
        self.until(App::working).await;
        self.until(|app| !app.working()).await;
    }

    /// The owner's answer to the card that is open, once it may be given.
    async fn answers(&mut self, answer: KeyCode) {
        self.until(|app| app.ask.is_some()).await;
        self.draws();
        tokio::time::sleep(glut_app::ask::SETTLE + Duration::from_millis(50)).await;
        self.press(answer);
        assert!(self.app().ask.is_none());
    }

    pub(super) fn press(&mut self, code: KeyCode) {
        let key = KeyEvent::new(code, KeyModifiers::NONE);
        self.app().on_terminal(crossterm::event::Event::Key(key));
    }

    pub(super) fn draws(&mut self) -> String {
        let backend = ratatui::backend::TestBackend::new(140, 40);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        let app = self.app();
        terminal
            .draw(|frame| crate::view::draw(frame, app))
            .unwrap();
        let buffer = terminal.backend().buffer();
        let rows = buffer.content.chunks(usize::from(buffer.area.width));
        let rows = rows.map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>());
        rows.collect::<Vec<_>>().join("\n")
    }

    fn untaken(&mut self) -> Vec<Option<usize>> {
        let beside = self.app().beside.as_ref();
        let untaken = beside.map(|beside| beside.untaken()).unwrap_or_default();
        untaken.into_iter().map(|left| left.files).collect()
    }

    /// How many copies there are.
    fn copies(&mut self) -> usize {
        let places = self.app().parts.home.join(".glut/worktrees");
        let places = std::fs::read_dir(places).into_iter().flatten().flatten();
        places
            .filter(|place| place.path().extension().is_none())
            .count()
    }

    async fn no_copy_stays(&mut self) {
        let began = Instant::now();
        while self.copies() > 0 {
            assert!(began.elapsed() < Duration::from_secs(10), "it stays");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    fn a_txt(&self) -> String {
        std::fs::read_to_string(self.repo.join("a.txt")).unwrap()
    }

    /// What the model read of its last take.
    fn took(&mut self) -> String {
        let messages = self.app().session.conversation.iter();
        let mut results = messages.filter(|message| message.tool_call_id.is_some());
        let last = results
            .next_back()
            .and_then(|message| message.content.clone());
        last.unwrap_or_default()
    }

    pub(super) fn tidy(mut self) {
        let _ = std::fs::remove_dir_all(self.app().parts.home.parent().unwrap());
    }
}

#[tokio::test]
async fn what_a_subagent_changed_in_its_copy_comes_over_as_its_lead_takes_it() {
    if !glut::sandbox::available() {
        return;
    }
    let works = vec![(0, writes("a.txt", "two\n")), (400, says("Written."))];
    let mut taking = script(vec![takes(1), says("Taken.")], Vec::new());
    taking[1].1 = works;
    let mut lead = Lead::new("tui-takes", Mode::AcceptEdits, taking).await;
    lead.app().send("go".into());
    lead.until(|app| !app.working()).await;
    let screen = lead.draws();
    assert!(
        screen.contains("1 agent at work · in its own copy"),
        "{screen}"
    );
    lead.until(is_back).await;
    assert_eq!(
        (lead.a_txt().as_str(), lead.untaken()),
        ("one\n", vec![Some(1)])
    );
    let screen = lead.draws();
    assert!(screen.contains("⬡ 1 file, not taken yet"), "{screen}");
    lead.app().open_agents(crate::agents::Row::Sub(Vec::new()));
    let screen = lead.draws();
    assert!(screen.contains("· 1 file, not taken yet ·"), "{screen}");
    lead.goes_on().await;
    assert_eq!(lead.a_txt(), "two\n");
    let took = lead.took();
    assert!(
        took.starts_with("took 1 changed file(s) of subagent-1")
            && took.contains("its copy is gone"),
        "{took}"
    );
    assert!(lead.untaken().is_empty() && !lead.app().would_lose());
    lead.no_copy_stays().await;
    assert!(!lead.draws().contains("not taken yet"));
    lead.tidy();
}

/// The owner's no to the files is a no to all of them, and the work stays for a later yes.
#[tokio::test]
async fn a_refused_take_changes_nothing_and_loses_nothing() {
    if !glut::sandbox::available() {
        return;
    }
    let next = vec![takes(1), says("Refused."), takes(1), says("Taken.")];
    let mut lead = Lead::new("tui-refused", Mode::Default, script(next, writes_two())).await;
    lead.app().send("go".into());
    // Under the session's own mode the subagent is asked about as the session is, by its name.
    lead.until(|app| app.ask.is_some()).await;
    let request = lead.app().ask.as_ref().unwrap().request.clone();
    assert_eq!(request.from.as_deref(), Some("do A"));
    lead.answers(YES).await;
    lead.until(|app| app.ask.is_some()).await;
    let request = lead.app().ask.as_ref().unwrap().request.clone();
    assert_eq!((request.tool.as_str(), request.from), ("take_work", None));
    assert!(
        request.target.contains("subagent-1's work: a.txt"),
        "{}",
        request.target
    );
    lead.answers(NO).await;
    lead.until(|app| !app.working()).await;
    assert_eq!(
        (lead.a_txt().as_str(), lead.untaken()),
        ("one\n", vec![Some(1)])
    );
    lead.app().send("take it after all".into());
    lead.answers(YES).await;
    lead.until(|app| !app.working()).await;
    assert_eq!((lead.a_txt().as_str(), lead.untaken()), ("two\n", vec![]));
    lead.tidy();
}

#[tokio::test]
async fn a_conflict_takes_nothing_over_and_says_what_to_do() {
    if !glut::sandbox::available() {
        return;
    }
    let next = vec![takes(1), says("A conflict.")];
    let mut lead = Lead::new(
        "tui-conflict",
        Mode::AcceptEdits,
        script(next, writes_two()),
    )
    .await;
    lead.back().await;
    std::fs::write(lead.repo.join("a.txt"), "the owner's\n").unwrap();
    lead.goes_on().await;
    assert_eq!(lead.a_txt(), "the owner's\n");
    let took = lead.took();
    assert!(took.contains("send a subagent anew"), "{took}");
    assert_eq!((lead.untaken(), lead.copies()), (vec![Some(1)], 1));
    lead.tidy();
}

/// What was not taken is named before `/clear`, a rewind or the end take it along — and stays where the owner stays.
#[tokio::test]
async fn work_not_taken_is_asked_about_before_its_conversation_goes() {
    if !glut::sandbox::available() {
        return;
    }
    for goes in ["clear", "rewind"] {
        let name = format!("tui-{goes}");
        let script = script(vec![says("I see.")], writes_two());
        let mut lead = Lead::new(&name, Mode::AcceptEdits, script).await;
        lead.back().await;
        lead.goes_on().await;
        lead.panes.list[0].app.quit = true;
        assert!(!lead.panes.quitting(), "the end asks too");
        for (steps, stays) in [(0, true), (1, false)] {
            lead.app().command(goes);
            if goes == "rewind" {
                // To before the only message, then the conversation alone.
                lead.press(KeyCode::Enter);
                lead.picks(crate::picker::Pick::Rewind {
                    mark: 0,
                    conversation: true,
                    files: false,
                });
            }
            let picker = lead.app().picker.as_ref().expect("the owner is asked");
            assert!(
                picker.guarded && picker.title.contains("do A (1 file, not taken yet)"),
                "{}",
                picker.title
            );
            tokio::time::sleep(glut_app::ask::SETTLE + Duration::from_millis(50)).await;
            (0..steps).for_each(|_| lead.press(KeyCode::Down));
            lead.press(KeyCode::Enter);
            assert_eq!(lead.untaken().len(), usize::from(stays), "{goes}");
        }
        lead.no_copy_stays().await;
        assert_eq!(lead.a_txt(), "one\n");
        lead.tidy();
    }
}

impl Lead {
    /// Chooses `pick` in the open list.
    fn picks(&mut self, pick: crate::picker::Pick) {
        let chosen = |lead: &mut Lead| lead.app().picker.as_ref().and_then(|it| it.chosen());
        for _ in 0..8 {
            if chosen(self).as_ref() == Some(&pick) {
                return self.press(KeyCode::Enter);
            }
            self.press(KeyCode::Down);
        }
        panic!("no such choice");
    }
}
