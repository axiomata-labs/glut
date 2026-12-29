//! The owner's goal (`/goal`) in the terminal, on a model that answers by a script: from the card to what is reached, and
//! what the owner does in between.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use glut::permissions::Mode;
use serde_json::Value;

use super::copies_tests::{Lead, Script};
use super::*;
use crate::beside::testing::{says, writes};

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
fn script(rounds: Vec<Value>) -> Script {
    let proposed = format!("COMMAND: {}\nSHOWS: goal", says_yes());
    let at_once = |replies: Vec<Value>| replies.into_iter().map(|reply| (0, reply)).collect();
    vec![
        (PROPOSES, at_once(vec![says(&proposed)])),
        (ROUND, at_once(rounds)),
    ]
}

async fn settled() {
    tokio::time::sleep(glut_app::ask::SETTLE + Duration::from_millis(50)).await;
}

impl Lead {
    /// `words` typed and sent.
    fn types(&mut self, words: &str) {
        for c in words.chars() {
            self.press(KeyCode::Char(c));
        }
        self.press(KeyCode::Enter);
    }

    /// `/goal <text>`, and the owner's yes to its card as it stands.
    async fn sets(&mut self, text: &str) {
        self.types(&format!("/goal {text}"));
        self.until(|app| app.form.is_some()).await;
        self.draws();
        settled().await;
        while !self.app().form.as_ref().unwrap().on_send() {
            self.press(KeyCode::Tab);
        }
        settled().await;
        self.press(KeyCode::Enter);
        assert!(self.app().form.is_none(), "it is sent");
    }

    fn said(&mut self) -> String {
        let blocks = self.app().transcript.blocks.iter();
        let notes = blocks.filter_map(|block| match &block.kind {
            crate::transcript::Kind::Note { text, .. } => Some(text.as_str()),
            _ => None,
        });
        notes.collect::<Vec<_>>().join("\n---\n")
    }

    fn stands(&mut self) -> String {
        glut_app::goal::shown(self.app().goal.as_ref()).unwrap_or_default()
    }
}

#[tokio::test]
async fn a_goal_goes_round_after_round_until_its_command_passes() {
    if !glut::sandbox::available() {
        return;
    }
    let rounds = vec![
        says("I looked around."),
        writes("done.txt", "yes\n"),
        says("There."),
    ];
    let mut lead = Lead::new("tui-goal", Mode::Auto, script(rounds)).await;
    lead.sets("done.txt says yes").await;
    lead.until(|app| app.turn_runs()).await;
    let screen = lead.draws();
    assert!(screen.contains("◎ Goal · round 1 of 20"), "{screen}");
    assert_eq!(lead.app().session.title, "done.txt says yes");
    let kept = lead.app().session.goal.clone();
    assert_eq!(kept.map(|kept| kept.round), Some(1), "kept as it begins");
    lead.until(|app| app.goal.is_none()).await;
    let said = lead.said();
    assert!(said.contains("◎ Goal · round 2 of 20"), "{said}");
    assert!(
        said.contains(&crate::texts::t().goal_reached.of(2)),
        "{said}"
    );
    let app = lead.app();
    assert!(!app.working() && app.session.goal.is_none() && app.input.is_empty());
    // Rounds are no words of the owner's, and the rewind names them.
    let marks: Vec<&str> = (app.session.marks.iter())
        .map(|mark| mark.prompt.as_str())
        .collect();
    assert_eq!(marks, ["◎ Goal · round 1 of 20", "◎ Goal · round 2 of 20"]);
    assert!(lead.panes.tiles.list.is_empty(), "they looked at it");
    lead.tidy();
}

#[tokio::test]
async fn escape_pauses_a_look_and_what_was_written_meanwhile_goes_on() {
    if !glut::sandbox::available() {
        return;
    }
    let answers = script(vec![says("Not yet."), says("It is fine.")]);
    let mut lead = Lead::new("tui-goal-esc", Mode::Auto, answers).await;
    lead.sets("done.txt says yes").await;
    lead.until(|app| app.session.marks.len() == 1 && app.is_looked_at())
        .await;
    assert!(lead.app().working(), "the owner's words wait");
    lead.types("And the title?");
    lead.press(KeyCode::Esc);
    let host: Arc<dyn Host> = Arc::new(crate::Standalone);
    lead.panes.settle(&host);
    assert!(lead.stands().contains("paused"), "{}", lead.stands());
    let calls = lead.app().transcript.blocks.iter();
    let runs = calls.filter(|block| {
        matches!(&block.kind, crate::transcript::Kind::Tool { state, .. }
            if matches!(state, crate::transcript::ToolState::Running))
    });
    assert_eq!(runs.count(), 0, "what was called off is not at work");
    lead.until(|app| !app.working() && app.queue.is_empty())
        .await;
    let answered = lead.app().session.conversation.last();
    let answered = answered.and_then(|message| message.content.clone());
    assert_eq!(answered.as_deref(), Some("It is fine."));
    // It stays so, whatever the owner writes, until they say otherwise.
    lead.panes.settle(&host);
    assert!(!lead.app().working());
    std::fs::write(lead.repo.join("done.txt"), "yes\n").unwrap();
    lead.types("/goal resume");
    lead.until(|app| app.goal.is_none()).await;
    assert!(lead.said().contains(tr!(goal_resumed)));
    lead.tidy();
}

#[tokio::test]
#[expect(
    clippy::await_holding_lock,
    reason = "each test has a runtime of its own"
)]
async fn a_goal_behind_tells_with_a_tile_and_a_new_conversation_has_none() {
    if !glut::sandbox::available() {
        return;
    }
    let _serial = crate::tiles::serial();
    let mut lead = Lead::new(
        "tui-goal-tile",
        Mode::Auto,
        script(vec![says("QUESTION: Which?")]),
    )
    .await;
    lead.sets("done.txt says yes").await;
    // The owner looks at another session.
    lead.panes.building = Some(Building {
        goes_on: None,
        budget: None,
        looping: None,
        id: 2,
        number: 2,
        resume: false,
        tree: None,
        role: None,
        background: None,
        restore: None,
        reports: mpsc::unbounded_channel().0,
        arena: None,
        task: None,
    });
    lead.panes.on_built(Ok(session::for_tests()));
    lead.panes.active = 1;
    let waits = |app: &App| {
        let goal = app.goal.as_ref();
        goal.is_some_and(|goal| goal.follows() && !goal.goes_on())
    };
    lead.until(waits).await;
    let tiles = &lead.panes.tiles.list;
    assert_eq!(tiles.len(), 1, "one for the question, none for the turn");
    assert_eq!(tiles[0].stand, crate::tiles::Stand::Asks);
    lead.panes.active = 0;
    let limit = Some(glut_app::budget::Budget::Tokens(1_000_000));
    lead.app().session.budget = limit;
    lead.types("/clear");
    let app = lead.app();
    assert!(app.goal.is_none() && app.session.goal.is_none() && !app.working());
    lead.tidy();
}

#[tokio::test]
async fn without_a_command_the_critic_decides_and_what_it_costs_counts() {
    let mut answers = script(vec![says("There."), says("With a title now.")]);
    answers[0].1 = vec![(0, says("COMMAND: none"))];
    answers.push((
        JUDGES,
        vec![
            (0, says("There is no title.\nGOAL: closer")),
            (0, says("All of it is there.\nGOAL: reached")),
        ],
    ));
    let mut lead = Lead::new("tui-goal-critic", Mode::Auto, answers).await;
    let before = lead.panes.list[0].used().tokens;
    lead.sets("the README has a title").await;
    lead.until(|app| app.goal.is_none()).await;
    let said = lead.said();
    assert!(
        said.contains(&crate::texts::t().goal_reached.of(2)),
        "{said}"
    );
    assert!(!said.contains(glut_app::goal::ASKER), "{said}");
    // The proposal, two rounds and two looks of the critic's, four tokens each.
    assert_eq!(lead.panes.list[0].used().tokens - before, 20);
    lead.tidy();
}

/// While Glut looks at the work, everything that stops a session stops that too.
#[tokio::test]
async fn ctrl_c_and_the_end_of_all_work_hold_a_goal_that_is_looked_at() {
    if !glut::sandbox::available() {
        return;
    }
    let host: Arc<dyn Host> = Arc::new(crate::Standalone);
    for all in [false, true] {
        let name = format!("tui-goal-stop-{all}");
        let mut lead = Lead::new(&name, Mode::Auto, script(vec![says("Not yet.")])).await;
        lead.sets("done.txt says yes").await;
        lead.until(|app| app.session.marks.len() == 1 && app.is_looked_at())
            .await;
        if all {
            lead.app().stop_all();
        } else {
            let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
            lead.app().on_terminal(crossterm::event::Event::Key(ctrl_c));
            lead.panes.settle(&host);
        }
        let app = lead.app();
        assert!(!app.working() && !app.quit, "{all}");
        assert!(app.goal.as_ref().is_some_and(|goal| !goal.follows()));
        assert!(app.session.goal.is_some(), "kept as it stands");
        lead.panes.settle(&host);
        assert!(!lead.app().working(), "it stays so");
        lead.tidy();
    }
}
