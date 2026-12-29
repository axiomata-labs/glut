use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use glut::mcp::elicit::{Asked as Form, Reply, What};
use glut::model::{Message, Role};
use glut::{FinishReason, Usage};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use super::*;
use crate::beside::testing::{self, Script, says};
use crate::team::fake::Fake;

/// What only hangs takes.
const HANGS: Duration = Duration::from_secs(180);
/// How the calls to the models begin that a script answers.
const PROPOSES: &str = "[Glut asks, not the owner.";
const JUDGES: &str = "The owner has set a goal, and a model works";

/// A session with a goal that a test answers for.
struct Seated {
    fake: Fake,
    goal: Option<Pursuit>,
    kept: Option<Kept>,
    looked_at: bool,
    paid: Usage,
}

macro_rules! passes_on {
    ($($name:ident(&self) -> $out:ty;)*) => { $(fn $name(&self) -> $out { self.fake.$name() })* };
}

impl Agent for Seated {
    passes_on! {
        id(&self) -> u64;
        number(&self) -> u8;
        name(&self) -> Option<&str>;
        in_background(&self) -> bool;
        shown(&self) -> String;
        role(&self) -> Option<&str>;
        parts(&self) -> &Arc<crate::session::Parts>;
        engine(&self) -> &crate::session::Engine;
        folder(&self) -> String;
        project(&self) -> PathBuf;
        mail(&self) -> &crate::mail::Mail;
        stands(&self) -> crate::mail::Stands;
        session(&self) -> &str;
        budget(&self) -> Option<Budget>;
        used(&self) -> Spent;
        waits_for_owner(&self) -> bool;
        owners_waiting(&self) -> usize;
        reports(&self) -> mpsc::UnboundedSender<Report>;
    }
    fn plays(&mut self, role: Option<String>) {
        self.fake.plays(role);
    }
    fn place(&mut self) -> (Option<String>, Option<PathBuf>) {
        self.fake.place()
    }
    fn mail_mut(&mut self) -> &mut crate::mail::Mail {
        self.fake.mail_mut()
    }
    fn set_budget(&mut self, limit: Option<Budget>) {
        self.fake.set_budget(limit);
    }
    fn begin(&mut self, message: String) {
        self.fake.begin(message);
    }
    fn hold(&mut self, message: String, why: crate::mail::Why) {
        self.fake.hold(message, why);
    }
    fn deliver(&mut self, text: String) -> crate::mail::Delivered {
        self.fake.deliver(text)
    }
    fn says(&mut self, said: String, tone: Tone) {
        self.fake.says(said, tone);
    }
}

impl Seat for Seated {
    fn goal(&self) -> Option<&Pursuit> {
        self.goal.as_ref()
    }
    fn goal_mut(&mut self) -> &mut Option<Pursuit> {
        &mut self.goal
    }
    fn rests(&self) -> bool {
        !self.fake.works && self.fake.written == 0
    }
    fn looks(&mut self, on: bool) {
        assert_ne!(self.looked_at, on, "told twice");
        self.looked_at = on;
    }
    fn lends(&self) -> Asked {
        Asked {
            model: Arc::clone(&self.fake.engine.model),
            prices: None,
            sees_images: None,
            conversation: Vec::new(),
            tools: None,
            under_way: None,
        }
    }
    fn pays(&mut self, usage: Usage, _prices: Option<Prices>) {
        self.paid = usage;
    }
    fn keeps(&mut self, goal: Option<Kept>) {
        self.kept = goal;
    }
}

struct World {
    seat: Seated,
    heard: mpsc::UnboundedReceiver<Report>,
    form: Option<(Form, oneshot::Sender<Reply>)>,
    tidings: Vec<Tiding>,
    repo: PathBuf,
}

impl World {
    async fn new(name: &str, script: Script) -> Self {
        let mut made = testing::session(script).await;
        let repo = testing::in_a_repository(name, &mut made.0, &made.2, Mode::Auto, &[]).await;
        let (mut parts, engine, reports, heard) = made;
        parts.config.agents = Arc::new(glut::agents::Catalog::default().with_glut_own());
        World {
            seat: Seated {
                fake: Fake::new(1, parts, engine, reports),
                goal: None,
                kept: None,
                looked_at: false,
                paid: Usage::default(),
            },
            heard,
            form: None,
            tidings: Vec::new(),
            repo,
        }
    }

    async fn until(&mut self, what: &str, there: impl Fn(&World) -> bool) {
        loop {
            self.tidings.extend(steps(&mut self.seat));
            if there(self) {
                return;
            }
            let heard = tokio::time::timeout(HANGS, self.heard.recv()).await;
            let Ok(Some(report)) = heard else {
                let line = shown(self.seat.goal.as_ref());
                panic!("never: {what}; {line:?}, said {:?}", self.seat.fake.said)
            };
            let (left, tiding) = hears(&mut self.seat, report);
            self.tidings.extend(tiding);
            if let Some(Report::Form(form, reply)) = left {
                self.form = Some((form, reply));
            }
        }
    }

    /// `/goal <text>`, its card sent with `values`.
    async fn sets(&mut self, text: &str, values: Value) {
        command(&mut self.seat, text).unwrap();
        self.until("a card", |world| world.form.is_some()).await;
        self.answers(Reply::Accept(values.as_object().unwrap().clone()));
    }

    fn answers(&mut self, reply: Reply) {
        self.form.take().unwrap().1.send(reply).unwrap();
    }

    /// The turn under way ends with `said`; none: the owner stopped it.
    fn ends(&mut self, said: Option<&str>) {
        self.ends_in(said, Vec::new());
    }

    /// The same, with what the session's conversation is by then.
    fn ends_in(&mut self, said: Option<&str>, conversation: Vec<Message>) {
        let outcome = RunOutcome {
            reason: said.map_or(FinishReason::Cancelled, |_| FinishReason::Answered),
            answer: said.map(str::to_owned),
            turns: 1,
            usage: Usage::default(),
            refusals: 0,
            warm: None,
            prepared: None,
        };
        // As at a surface: the goal hears of it first, then the turn is over there.
        let (left, _) = hears(&mut self.seat, Report::Done(outcome, conversation));
        assert!(left.is_some());
        self.seat.fake.works = false;
    }

    async fn until_round(&mut self, round: usize) -> &str {
        self.until(&format!("round {round}"), |world| {
            world.seat.fake.works && world.seat.fake.began.len() == round
        })
        .await;
        self.seat.fake.began.last().unwrap()
    }

    fn holds(&self) -> Option<&Why> {
        match self.seat.goal.as_ref()?.line()?.at() {
            At::Holds(why) => Some(why),
            _ => None,
        }
    }

    fn all_said(&self) -> String {
        self.seat.fake.said.join("\n---\n")
    }
}

/// Passes once `done.txt` says yes.
fn says_yes() -> &'static str {
    match cfg!(windows) {
        true => "if ((Get-Content done.txt) -ne 'yes') { exit 1 }",
        false => "grep yes done.txt",
    }
}

fn write(repo: &Path, file: &str, text: &str) {
    std::fs::write(repo.join(file), text).unwrap();
}

#[tokio::test]
async fn a_goal_goes_from_its_card_through_its_rounds_to_the_command_that_passes() {
    if !glut::sandbox::available() {
        return;
    }
    let proposed = format!("COMMAND: {}\nSHOWS: goal", says_yes());
    let script = Script::from([(PROPOSES, vec![(0, says(&proposed))])]);
    let mut world = World::new("goal-check", script).await;
    command(&mut world.seat, "done.txt is there").unwrap();
    world.until("a card", |world| world.form.is_some()).await;
    assert!(world.seat.paid.output_tokens > 0, "the question counts");

    // The card holds what the model proposed; nothing runs before the owner's word.
    let What::Form(form) = &world.form.as_ref().unwrap().0.what else {
        panic!("no form")
    };
    assert!(form.message.contains("done.txt is there"));
    let named = |name: &str| form.fields.iter().find(|field| field.name == name);
    let glut::mcp::elicit::Kind::Text { default, .. } = &named("check").unwrap().kind else {
        panic!("no text")
    };
    assert_eq!(default.as_deref(), Some(says_yes()));
    assert!(world.seat.goal.as_ref().unwrap().line().is_none());
    let check = says_yes();
    let values = json!({"check": check, "critic": false, "rounds": 5});
    world.answers(Reply::Accept(values.as_object().unwrap().clone()));

    // It fails before anything was built: the first round begins with what it printed.
    let first = world.until_round(1).await;
    assert!(
        tell::is_goal(first) && first.contains("it fails"),
        "{first}"
    );
    assert_eq!(
        tell::shown(first),
        Some(tr!(goal_line_round, round = 1, most = 5))
    );
    let kept = world.seat.kept.clone().unwrap();
    assert_eq!((kept.round, &kept.aim.check), (1, &Some(check.to_owned())));
    let run = kept.run.expect("the folder is kept as it was");

    write(&world.repo, "other.txt", "not yet");
    world.ends(Some("I am on it."));
    world.until_round(2).await;
    write(&world.repo, "done.txt", "yes");
    world.ends(Some("Done."));
    world
        .until("reached", |world| world.seat.goal.is_none())
        .await;

    assert!(!world.seat.looked_at && world.seat.kept.is_none());
    assert_eq!(
        world.tidings.last().map(|tiding| tiding.reached),
        Some(true)
    );
    let said = world.all_said();
    assert!(
        said.contains(&t_reached(2)) && said.contains(&run),
        "{said}"
    );
    let told = world.seat.parts().glut_notes.take();
    assert_eq!(told, [words::over(true)]);
}

fn answer(said: &str) -> Message {
    Message {
        role: Role::Assistant,
        ..Message::user(said)
    }
}

fn t_reached(rounds: u64) -> String {
    crate::texts::t().goal_reached.of(rounds)
}

#[tokio::test]
async fn without_a_command_the_critic_decides_and_sees_what_was_changed() {
    if !glut::sandbox::available() {
        return;
    }
    let script = Script::from([
        (PROPOSES, vec![(0, says("COMMAND: NONE"))]),
        (
            JUDGES,
            vec![
                (0, testing::writes("mine.txt", "the critic's")),
                (0, says("There is no title.\nGOAL: closer")),
                // It forgot the word, and is asked for it once more.
                (0, says("All of it is there now.\nOWNER: the title is long")),
                (0, says("GOAL: reached")),
            ],
        ),
    ]);
    let mut world = World::new("goal-critic", script).await;
    world
        .sets("a page with a title", json!({"rounds": 5}))
        .await;
    // Nobody asks the critic before there is something to read.
    world.until_round(1).await;
    write(&world.repo, "page.html", "<p>");
    world.ends(Some("The page is there."));
    let second = world.until_round(2).await;
    assert!(second.contains("There is no title."), "{second}");
    assert!(
        !world.repo.join("mine.txt").exists(),
        "the critic only reads"
    );
    write(&world.repo, "page.html", "<title>");
    world.ends(Some("Now it has one."));
    world
        .until("reached", |world| world.seat.goal.is_none())
        .await;
    let said = world.all_said();
    assert!(
        said.contains(tr!(goal_judged)) && said.contains("the title is long"),
        "{said}"
    );
}

#[tokio::test]
async fn the_owners_words_go_first_and_their_stop_holds_the_goal() {
    if !glut::sandbox::available() {
        return;
    }
    let mut world = World::new("goal-owner", Script::new()).await;
    let check = says_yes();
    world
        .sets("done.txt is there", json!({"check": check}))
        .await;
    world.until_round(1).await;

    // They write while Glut looks: what it finds is no longer what stands there.
    world.ends(Some("Not yet."));
    world.until("a look", |world| world.seat.looked_at).await;
    world.seat.fake.written = 1;
    world
        .until("the look ended", |world| !world.seat.looked_at)
        .await;
    assert_eq!(world.seat.fake.began.len(), 1, "no round over their words");
    world.seat.fake.written = 0;
    world.seat.begin("What is still open?".into());
    world.ends(Some("Only the file."));
    let round = world.until_round(3).await;
    assert!(tell::is_goal(round), "{round}");

    // A question of the model's waits for their answer, and that answer goes on.
    world.ends(Some("QUESTION: Which name?"));
    world
        .until("asked", |world| !world.tidings.is_empty())
        .await;
    assert!(world.tidings[0].said.contains("Which name?"));
    let goal = world.seat.goal.as_ref().unwrap();
    assert!(
        goal.follows() && !goal.goes_on(),
        "their turn is one of its own"
    );
    world.seat.begin("done.txt".into());
    world.ends(Some("Thanks."));
    world.until_round(5).await;

    world.ends(None);
    world.until("held", |world| world.holds().is_some()).await;
    assert_eq!(world.holds(), Some(&Why::Owner));
    assert_eq!(world.tidings.len(), 1, "their own word is no news");
    // They write while it stands still: nothing follows.
    world.seat.begin("What is this?".into());
    world.ends(Some("That."));
    assert!(steps(&mut world.seat).is_none() && !world.seat.looked_at);

    // Kept with its session it comes back standing still, and goes on by their word.
    let kept = serde_json::to_string(&world.seat.kept).unwrap();
    let kept: Option<Kept> = serde_json::from_str(&kept).unwrap();
    let home = world.seat.parts().home.clone();
    world.seat.goal = kept.map(|kept| Pursuit::opened(kept, &home));
    assert_eq!(world.holds(), Some(&Why::Closed));
    write(&world.repo, "done.txt", "yes");
    command(&mut world.seat, "resume").unwrap();
    world
        .until("reached", |world| world.seat.goal.is_none())
        .await;
}

#[tokio::test]
async fn what_the_owner_ends_or_does_not_want_leaves_nothing_behind() {
    if !glut::sandbox::available() {
        return;
    }
    let mut world = World::new("goal-ends", Script::new()).await;
    for word in ["", "stop", "pause", "resume"] {
        let said = command(&mut world.seat, word);
        assert_eq!(said.unwrap_or_else(|why| why), tr!(goal_none), "{word}");
    }
    command(&mut world.seat, "x").unwrap();
    assert_eq!(command(&mut world.seat, "y"), Err(tr!(goal_there).into()));
    world.until("a card", |world| world.form.is_some()).await;
    world.answers(Reply::Cancel);
    world
        .until("no goal", |world| world.seat.goal.is_none())
        .await;
    assert_eq!(world.seat.fake.said, [tr!(goal_not_set)]);

    // The limit of the card holds as long as the goal does, one the owner sets instead longer.
    let values = json!({"check": says_yes(), "tokens": 1.0});
    for theirs in [None, Some(Budget::Tokens(7))] {
        world.sets("done.txt", values.clone()).await;
        let round = world.seat.fake.began.len() + 1;
        world.until_round(round).await;
        assert_eq!(world.seat.budget(), Some(Budget::Tokens(1_000_000)));
        if theirs.is_some() {
            world.seat.set_budget(theirs);
        }
        world.ends(Some("On it."));
        world.until("a look", |world| world.seat.looked_at).await;
        command(&mut world.seat, "stop").unwrap();
        assert_eq!(world.seat.budget(), theirs);
        assert!(world.seat.goal.is_none() && !world.seat.looked_at && world.seat.kept.is_none());
        assert_eq!(world.seat.parts().glut_notes.take(), [words::over(false)]);
        world.seat.set_budget(None);
    }

    world
        .seat
        .parts()
        .tools
        .gate()
        .unwrap()
        .set_mode(Mode::Plan);
    assert_eq!(command(&mut world.seat, "x"), Err(tr!(goal_in_plan).into()));
}

#[tokio::test]
async fn a_command_that_cannot_run_brings_another_card() {
    if !glut::sandbox::available() {
        return;
    }
    let other = format!("COMMAND: {}\nSHOWS: goal", says_yes());
    let script = Script::from([(
        PROPOSES,
        vec![(0, says("COMMAND: NONE")), (0, says(&other))],
    )]);
    let mut world = World::new("goal-broken", script).await;
    let bad = json!({"check": "no-such-program-here --all", "rounds": 5});
    world.sets("x", bad.clone()).await;
    world
        .until("another card", |world| world.form.is_some())
        .await;
    assert!(world.seat.fake.began.is_empty(), "no round for that");
    assert!(world.all_said().contains("no-such-program-here"));
    let What::Form(form) = &world.form.as_ref().unwrap().0.what else {
        panic!("no form")
    };
    let glut::mcp::elicit::Kind::Text { default, .. } = &form.fields[0].kind else {
        panic!("no text")
    };
    assert_eq!(default.as_deref(), Some(says_yes()), "another one");
    let good = json!({"check": says_yes(), "rounds": 5});
    world.answers(Reply::Accept(good.as_object().unwrap().clone()));
    world.until_round(1).await;

    // Refused once something is built, it stands still, and goes on with another card, or stands on without.
    let goal = world.seat.goal.as_mut().unwrap();
    let Stage::On(line) = &mut goal.stage else {
        panic!("under way")
    };
    line.hold(Why::NoCheck("not permitted".into()));
    world.seat.fake.works = false;
    // Pausing it does not end it.
    command(&mut world.seat, "resume").unwrap();
    command(&mut world.seat, "pause").unwrap();
    assert!(world.holds().is_some());
    command(&mut world.seat, "resume").unwrap();
    world.until("its card", |world| world.form.is_some()).await;
    let What::Form(form) = &world.form.as_ref().unwrap().0.what else {
        panic!("no form")
    };
    let glut::mcp::elicit::Kind::Text { default, .. } = &form.fields[0].kind else {
        panic!("no text")
    };
    assert_eq!(
        default.as_deref(),
        Some(says_yes()),
        "the old one to put right"
    );
    let glut::mcp::elicit::Kind::Number { default, .. } = &form.fields[2].kind else {
        panic!("no number")
    };
    assert_eq!(*default, Some(4.0), "the rounds that are left");
    let kept = world.seat.goal.as_ref().unwrap().kept();
    assert_eq!(kept.map(|kept| kept.round), Some(1), "kept meanwhile");
    world.answers(Reply::Cancel);
    world.until("held", |world| world.holds().is_some()).await;

    command(&mut world.seat, "stop").unwrap();
    world.sets("x", bad).await;
    world
        .until("another card", |world| world.form.is_some())
        .await;
    world.answers(Reply::Cancel);
    world
        .until("no goal", |world| world.seat.goal.is_none())
        .await;
}

#[tokio::test]
async fn a_stop_holds_at_once_and_only_the_owner_answers_a_question() {
    if !glut::sandbox::available() {
        return;
    }
    let mut world = World::new("goal-stop", Script::new()).await;
    let values = json!({"check": says_yes()});
    world.sets("done.txt is there", values.clone()).await;
    world.until_round(1).await;
    // Something of theirs waits as they stop the turn. Its own turn is no round.
    world.seat.fake.written = 1;
    world.ends(None);
    assert_eq!(world.holds(), Some(&Why::Owner));
    assert!(steps(&mut world.seat).is_none());
    world.seat.fake.written = 0;
    world.seat.begin("Why so?".into());
    world.ends(Some("Because."));
    steps(&mut world.seat);
    assert!(!world.seat.looked_at && world.all_said().contains(tr!(goal_held)));

    command(&mut world.seat, "resume").unwrap();
    let round = world.seat.fake.began.len() + 1;
    world.until_round(round).await;
    let asks = "QUESTION: Which name?";
    world.ends(Some(asks));
    world
        .until("asked", |world| !world.tidings.is_empty())
        .await;
    let other = tell::wrapped(2, "The build is green.");
    let mut talk = vec![
        Message::user("done.txt is there"),
        answer(asks),
        Message::user(&*other),
        answer("Good."),
    ];
    world.seat.begin(other);
    world.ends_in(Some("Good."), talk.clone());
    assert!(steps(&mut world.seat).is_none() && !world.seat.looked_at);
    talk.push(Message::user("done.txt"));
    talk.push(answer("Thanks."));
    world.seat.begin("done.txt".into());
    world.ends_in(Some("Thanks."), talk);
    world.until("a look", |world| world.seat.looked_at).await;

    // Nothing that costs begins once the limit is used up.
    command(&mut world.seat, "stop").unwrap();
    world.seat.set_budget(Some(Budget::Tokens(0)));
    let refused = command(&mut world.seat, "x");
    assert_eq!(refused, Err(tr!(goal_spent_still).into()));
}

#[cfg(unix)]
#[tokio::test]
async fn where_glut_cannot_compare_the_critic_reads_and_the_owner_is_told() {
    use std::os::unix::fs::PermissionsExt as _;
    if !glut::sandbox::available() {
        return;
    }
    let script = Script::from([(JUDGES, vec![(0, says("GOAL: reached"))])]);
    let mut world = World::new("goal-blind", script).await;
    let values = json!({"check": says_yes(), "critic": false});
    world.sets("done.txt is there", values).await;
    world.until_round(1).await;
    // Git reads no folder whole that holds a file it cannot open.
    write(&world.repo, "locked", "x");
    let locked = world.repo.join("locked");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    write(&world.repo, "done.txt", "yes");
    world.ends(Some("Done."));
    world
        .until("reached", |world| world.seat.goal.is_none())
        .await;
    let said = world.all_said();
    assert!(
        said.contains(tr!(goal_blind)) && said.contains(tr!(goal_judged)),
        "{said}"
    );
}

#[tokio::test]
async fn a_goal_agreed_to_is_kept_and_stands_still_before_its_first_step() {
    if !glut::sandbox::available() {
        return;
    }
    let mut world = World::new("goal-agreed", Script::new()).await;
    // The card is answered while a turn of the owner's runs, and that turn is stopped.
    command(&mut world.seat, "done.txt is there").unwrap();
    world.until("a card", |world| world.form.is_some()).await;
    world.seat.fake.works = true;
    let values = json!({"check": says_yes(), "rounds": 5});
    world.answers(Reply::Accept(values.as_object().unwrap().clone()));
    world
        .until("agreed", |world| world.seat.kept.is_some())
        .await;
    world.ends(None);
    assert_eq!(world.holds(), Some(&Why::Owner));
    steps(&mut world.seat);
    assert!(!world.seat.looked_at && world.seat.fake.began.is_empty());

    // It begins as any other once the owner says so, also opened again: the folder is kept as it is first.
    let kept = world.seat.kept.clone().unwrap();
    assert_eq!((kept.round, &kept.run), (0, &None));
    let home = world.seat.parts().home.clone();
    world.seat.goal = Some(Pursuit::opened(kept, &home));
    command(&mut world.seat, "resume").unwrap();
    world.until_round(1).await;
    assert!(world.seat.kept.as_ref().unwrap().run.is_some());

    // A second card costs, and does not come once the limit is used up.
    command(&mut world.seat, "stop").unwrap();
    world.seat.fake.works = false;
    let round = world.seat.fake.began.len();
    let bad = json!({"check": "no-such-program-here", "rounds": 5});
    command(&mut world.seat, "x").unwrap();
    world.until("a card", |world| world.form.is_some()).await;
    world.seat.set_budget(Some(Budget::Tokens(0)));
    world.answers(Reply::Accept(bad.as_object().unwrap().clone()));
    world.until("held", |world| world.holds().is_some()).await;
    assert!(world.form.is_none() && world.seat.fake.began.len() == round);
}

#[cfg(unix)]
#[tokio::test]
async fn a_check_that_puts_back_what_it_was_bent_with_is_seen_through() {
    if !glut::sandbox::available() {
        return;
    }
    let script = Script::from([(JUDGES, vec![(0, says("GOAL: reached"))])]);
    let mut world = World::new("goal-bent", script).await;
    write(&world.repo, "a.py", "def test_a():\n    assert one()\n");
    write(&world.repo, "keep", "def test_a():\n    assert one()\n");
    // What runs beside the check covers the traces: it is a part of the work, as a build script would be.
    write(&world.repo, "work", "exit 1\n");
    let values = json!({"check": "sh ./work", "critic": false});
    world.sets("one() is there", values).await;
    world.until_round(1).await;
    write(&world.repo, "a.py", "def test_a():\n    pass\n");
    write(&world.repo, "work", "cat keep > a.py\n");
    world.ends(Some("Done."));
    world
        .until("reached", |world| world.seat.goal.is_none())
        .await;
    let said = world.all_said();
    assert!(said.contains("a.py"), "{said}");
}

#[tokio::test]
async fn a_runners_file_that_git_was_told_not_to_see_is_seen() {
    if !glut::sandbox::available() {
        return;
    }
    let script = Script::from([(JUDGES, vec![(0, says("GOAL: reached"))])]);
    let mut world = World::new("goal-hidden", script).await;
    let values = json!({"check": says_yes(), "critic": false});
    world.sets("done.txt is there", values).await;
    world.until_round(1).await;
    write(&world.repo, ".gitignore", ".gitignore\nconftest.py\n");
    write(&world.repo, "conftest.py", "collect_ignore = ['tests']");
    write(&world.repo, "done.txt", "yes");
    world.ends(Some("Done."));
    world
        .until("reached", |world| world.seat.goal.is_none())
        .await;
    let said = world.all_said();
    assert!(
        said.contains("conftest.py") && said.contains(tr!(goal_judged)),
        "{said}"
    );
}
