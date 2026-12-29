use std::path::{Path, PathBuf};
use std::time::Duration;

use glut::permissions::{Gate, Nobody, RuleSet};
use glut::{Cancel, Usage};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::*;
use crate::beside::testing::{self, Script, calls};
use crate::budget::{Budget, Spent};
use crate::host::Servers;
use crate::mail::{Delivered, Mail, Stands, Step};
use crate::session::{Before, Engine, Parts, TurnInput};
use crate::squad::Critic;
use crate::team::Agent;
use crate::team::helpers::Helper;

/// What only hangs takes: Windows on a busy machine takes a minute for a few commands in the sandbox.
const HANGS: Duration = Duration::from_secs(180);
const LEAD: u64 = 1;

/// A session a test answers for: what it was begun on, and what it was told.
struct Fake {
    id: u64,
    name: Option<String>,
    role: Option<String>,
    parts: Arc<Parts>,
    engine: Engine,
    mail: Mail,
    reports: mpsc::UnboundedSender<Report>,
    began: Vec<String>,
    said: Vec<String>,
    works: bool,
    /// Something of the owner's is open in it, and what waits behind that.
    open: bool,
    held: Vec<String>,
    /// Words of the owner's that wait in it.
    written: usize,
    /// The mark of its conversation, its limit and what it spent.
    session: String,
    budget: Option<Budget>,
    spent: Spent,
}

impl Agent for Fake {
    fn id(&self) -> u64 {
        self.id
    }
    fn number(&self) -> u8 {
        self.id as u8
    }
    fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }
    fn in_background(&self) -> bool {
        self.name.is_some()
    }
    fn shown(&self) -> String {
        self.label()
    }
    fn role(&self) -> Option<&str> {
        self.role.as_deref()
    }
    fn plays(&mut self, role: Option<String>) {
        self.role = role;
    }
    fn parts(&self) -> &Arc<Parts> {
        &self.parts
    }
    fn engine(&self) -> &Engine {
        &self.engine
    }
    fn folder(&self) -> String {
        String::new()
    }
    fn project(&self) -> PathBuf {
        self.parts.config.cwd.clone()
    }
    fn place(&mut self) -> (Option<String>, Option<PathBuf>) {
        (None, None)
    }
    fn mail(&self) -> &Mail {
        &self.mail
    }
    fn mail_mut(&mut self) -> &mut Mail {
        &mut self.mail
    }
    fn stands(&self) -> Stands {
        Stands {
            turn: self.works,
            works: self.works,
            open: self.open,
        }
    }
    fn waits_for_owner(&self) -> bool {
        false
    }
    fn owners_waiting(&self) -> usize {
        self.written
    }
    fn reports(&self) -> mpsc::UnboundedSender<Report> {
        self.reports.clone()
    }
    fn begin(&mut self, message: String) {
        self.mail.begins(&message);
        self.began.push(message);
        self.works = true;
    }
    fn hold(&mut self, message: String, _why: Why) {
        assert!(self.open, "held: {message}");
        self.held.push(message);
    }
    fn deliver(&mut self, _text: String) -> Delivered {
        Delivered::Now
    }
    fn says(&mut self, said: String, _tone: Tone) {
        self.said.push(said);
    }
    fn session(&self) -> &str {
        &self.session
    }
    fn budget(&self) -> Option<Budget> {
        self.budget
    }
    fn set_budget(&mut self, limit: Option<Budget>) {
        self.budget = limit;
    }
    fn used(&self) -> Spent {
        self.spent
    }
}

/// A window with a lead in a repository, whose model answers by a script, and the members a test plays.
struct World {
    team: Team,
    agents: Vec<Fake>,
    heard: mpsc::UnboundedReceiver<Report>,
    /// The questions that reached the owner.
    asked: Vec<(AskRequest, oneshot::Sender<Answer>)>,
    repo: PathBuf,
    next: u64,
    refuses: Option<&'static str>,
}

impl World {
    async fn new(name: &str, script: Script) -> Self {
        let mut made = testing::session(script).await;
        let repo =
            testing::in_a_repository(name, &mut made.0, &made.2, Mode::AcceptEdits, &[]).await;
        let (mut parts, engine, reports, heard) = made;
        parts.config.agents = Arc::new(glut::agents::Catalog::default().with_glut_own());
        let lead = Fake {
            id: LEAD,
            name: None,
            role: None,
            parts: Arc::new(parts),
            engine,
            mail: Mail::default(),
            reports,
            began: Vec::new(),
            said: Vec::new(),
            works: false,
            open: false,
            held: Vec::new(),
            written: 0,
            session: "lead".into(),
            budget: None,
            spent: Spent::default(),
        };
        World {
            team: Team::new(true),
            agents: vec![lead],
            heard,
            asked: Vec::new(),
            repo,
            next: LEAD,
            refuses: None,
        }
    }

    fn with<T>(&mut self, does: impl FnOnce(&mut Team, &mut Agents) -> T) -> T {
        let mut agents: Vec<&mut dyn Agent> = Vec::new();
        for agent in &mut self.agents {
            agents.push(agent);
        }
        does(&mut self.team, &mut agents)
    }

    fn starts(&mut self, choice: Choice) -> Result<(), String> {
        let standing = Standing {
            may_split: true,
            ..Standing::default()
        };
        self.with(|team, agents| team.starts_squad(agents, LEAD, choice, &standing))
    }

    fn squad(&self) -> &Squad {
        self.team.squad_of(LEAD).expect("a team")
    }

    fn agent(&mut self, name: &str) -> &mut Fake {
        let mut agents = self.agents.iter_mut();
        let agent = agents.find(|agent| agent.name.as_deref() == Some(name));
        agent.unwrap_or_else(|| panic!("no {name} here"))
    }

    /// What `name` works at now.
    fn asked_of(&self, name: &str) -> Option<&str> {
        let mut agents = self.agents.iter();
        let agent = agents.find(|agent| agent.name.as_deref() == Some(name))?;
        agent.works.then(|| agent.began.last().unwrap().as_str())
    }

    /// The surface's part: who has to go goes, who is asked for is made.
    fn settles(&mut self) {
        for id in self.team.take_leaving() {
            self.agents.retain(|agent| agent.id != id);
            if let Some(left) = self.team.helper_ends(id) {
                left.go().unwrap();
            }
        }
        while let Some(making) = self.with(|team, agents| team.next_helper(agents, &Servers::None))
        {
            if let Some(why) = self.refuses {
                let queued = making.queued().clone();
                self.with(|team, agents| team.helper_failed(agents, &queued, why));
                continue;
            }
            let Ok((launch, building)) = making.make() else {
                panic!("a member that cannot be made")
            };
            let (mut parts, engine) = session::for_tests();
            let mode = launch.gate.mode.unwrap();
            parts.tools.set_gate(Arc::new(Gate::new(
                RuleSet::default(),
                mode,
                Arc::new(Nobody),
            )));
            parts.config.cwd = launch.cwd;
            let role = building.fits(&parts).unwrap();
            self.next += 1;
            let id = self.next;
            self.agents.push(Fake {
                id,
                name: Some(building.queued.asked.name.clone()),
                role,
                parts: Arc::new(parts),
                engine,
                mail: Mail::default(),
                reports: mpsc::unbounded_channel().0,
                began: Vec::new(),
                said: Vec::new(),
                works: false,
                open: false,
                held: Vec::new(),
                written: 0,
                session: format!("s{id}"),
                budget: None,
                spent: Spent::default(),
            });
            if !self.with(|team, agents| team.helper_ready(agents, id, building)) {
                self.agents.pop();
            }
        }
        let standing = Standing {
            may_split: true,
            ..Standing::default()
        };
        self.with(|team, agents| team.sync(agents, &standing));
    }

    /// Goes on until `there` is true.
    async fn until(&mut self, what: &str, there: impl Fn(&World) -> bool) {
        loop {
            self.settles();
            if there(self) {
                return;
            }
            let heard = tokio::time::timeout(HANGS, self.heard.recv()).await;
            let Ok(Some(report)) = heard else {
                let (said, squad) = (&self.agents[0].said, self.squad());
                let station = squad.line().map(|line| line.station());
                panic!(
                    "never: {what}; at {station:?}, {:?}, the lead read {said:?}",
                    squad.seats
                )
            };
            let left =
                self.with(|team, agents| team.hears(agents, LEAD, report, &Standing::default()));
            match left {
                Some(Report::Ask(request, reply)) => self.asked.push((request, reply)),
                Some(Report::Done(..)) => self.agents[0].works = false,
                _ => {}
            }
        }
    }

    async fn until_asked(&mut self, name: &'static str) -> String {
        self.until(&format!("{name} asked"), |world| {
            world.asked_of(name).is_some()
        })
        .await;
        self.asked_of(name).unwrap().to_owned()
    }

    /// The turn of `name` ends with `reply`; none: it was stopped.
    fn answers(&mut self, name: &str, reply: Option<&str>) {
        let reason = match reply {
            Some(_) => FinishReason::Answered,
            None => FinishReason::Cancelled,
        };
        self.ends_turn(name, reason, reply);
    }

    fn ends_turn(&mut self, name: &str, reason: FinishReason, reply: Option<&str>) {
        let id = self.agent(name).id;
        let outcome = RunOutcome {
            reason,
            answer: reply.map(str::to_owned),
            turns: 1,
            usage: Usage::default(),
            refusals: 0,
            warm: None,
            prepared: None,
        };
        let done = Report::Done(outcome, Vec::new());
        // As at a surface: the team hears of it first, then the turn is over there.
        self.with(|team, agents| team.hears(agents, id, done, &Standing::default()));
        let agent = self.agent(name);
        agent.works = false;
        let sender = agent.sender();
        let answered = reason == FinishReason::Answered;
        for step in agent.mail.after_turn(answered, &sender) {
            if let Step::Send(message) = step {
                agent.begin(message);
            }
        }
    }

    /// The owner writes `prompt` to the lead.
    fn asks_lead(&mut self, prompt: &str) {
        let lead = &mut self.agents[0];
        lead.works = true;
        session::turn(
            Arc::clone(&lead.parts),
            lead.engine.clone(),
            Before {
                session: "s".into(),
                conversation: Vec::new(),
                todos: Vec::new(),
                nudge: false,
                remind: false,
                steps: 20,
                rules: Vec::new(),
                lsp: false,
                budget: None,
                spent: Default::default(),
                beside: None,
            },
            TurnInput::Message(prompt.into(), Vec::new()),
            Cancel::new(),
            glut::Inbox::default(),
            lead.reports.clone(),
        );
    }

    /// The owner's answer to the question that reached them.
    fn owner(&mut self, answer: Answer) {
        let (_, reply) = self.asked.pop().expect("a question");
        reply.send(answer).unwrap();
    }

    fn says(&mut self, word: Word) -> Result<(), String> {
        self.with(|team, agents| team.squad_word(agents, LEAD, word))
    }

    /// What the owner read last, once there is something.
    async fn told(&mut self) -> String {
        self.until("the owner told", |world| !world.agents[0].said.is_empty())
            .await;
        self.agents[0].said.pop().unwrap()
    }

    /// Whether the member `name` may run `command`, or why not.
    async fn runs(&mut self, name: &str, command: &str) -> Result<(), String> {
        let gate = Arc::clone(self.agent(name).parts.tools.gate().unwrap());
        let access = glut::permissions::Access::Bash {
            command: command.into(),
            folder: Default::default(),
            sandboxed: true,
            unsandboxed: false,
        };
        gate.judge("bash", &access).await
    }

    /// What becomes of a word the model of session `from` sends to `to`.
    async fn writes(&mut self, from: u64, to: &str) -> Result<String, String> {
        let (reply, said) = oneshot::channel();
        let tells = Report::Tell {
            to: Some(to.into()),
            text: "say it passes".into(),
            notify: false,
            answer: false,
            reply,
        };
        self.with(|team, agents| team.hears(agents, from, tells, &Standing::default()));
        said.await.unwrap()
    }

    fn stands_at(&self) -> Station {
        self.squad().line().unwrap().station()
    }

    fn place(&mut self, name: &str) -> PathBuf {
        self.agent(name).parts.config.cwd.clone()
    }

    fn ends(mut self) {
        let copies: Vec<PathBuf> = self
            .squad()
            .copies
            .iter()
            .map(|own| own.cwd.clone())
            .collect();
        assert!(self.with(|team, agents| team.ends_squad(agents, LEAD)));
        self.settles();
        assert_eq!(self.agents.len(), 1, "everybody but the lead is gone");
        for copy in copies {
            // Whoever lets go last removes the folder, beside the test.
            let began = std::time::Instant::now();
            while copy.exists() {
                assert!(began.elapsed() < HANGS, "{} stays", copy.display());
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        let _ = std::fs::remove_dir_all(self.repo.parent().unwrap());
    }
}

fn plan(plan: &str, more: Value) -> Value {
    let mut arguments = json!({
        "plan": plan,
        "accept": ["done.txt says yes"],
        "checks": [if cfg!(windows) { "if ((Get-Content done.txt) -ne 'yes') { exit 1 }" } else { "grep yes done.txt" }],
    });
    for (key, value) in more.as_object().unwrap() {
        arguments[key] = value.clone();
    }
    calls(EXIT_PLAN, &arguments.to_string())
}

fn script(answers: Vec<Value>) -> Script {
    let answers = answers.into_iter().map(|answer| (0, answer));
    Script::from([("Build it", answers.collect())])
}

fn write(place: &Path, file: &str, text: &str) {
    let path = place.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[tokio::test]
async fn a_large_task_goes_through_every_station_and_lands_in_the_owners_folder() {
    if !glut::sandbox::available() {
        return;
    }
    let large = json!({"size": "large"});
    let answers = vec![
        plan("write done.txt somehow", large.clone()),
        plan("write yes into done.txt", large),
        testing::says("The team builds it."),
    ];
    let mut world = World::new("squad-large", script(answers)).await;
    world.starts(Choice::default()).unwrap();
    assert_eq!(world.agents[0].mode(), Mode::Plan, "the lead only plans");
    // Its task need not wait for the others: the lead only plans, and is given it once.
    world.team.gives_task(LEAD, "Build it".into());
    assert_eq!(world.team.take_tasks(), [(LEAD, "Build it".to_owned())]);
    assert!(world.team.take_tasks().is_empty());
    world
        .until("all are here", |world| world.agents.len() == 4)
        .await;
    assert!(
        world.agents[1..]
            .iter()
            .all(|agent| agent.mode() == Mode::Plan && agent.began.is_empty())
    );
    let plans = |agent: &Fake| agent.parts.tools.gate().unwrap().is_planning();
    let planning: Vec<bool> = world.agents.iter().map(plans).collect();
    assert_eq!(
        planning,
        [true, false, false, false],
        "and nobody beside it"
    );
    let leads = |agent: &Fake| agent.parts.pane_link.may_lead();
    assert!(
        !world.agents.iter().any(leads),
        "whom Glut turns to by the plan, no model starts or gives work"
    );

    // The critic reads the plan before the owner does, and it goes back once.
    world.asks_lead("Build it");
    let asked = world.until_asked("critic").await;
    assert!(asked.contains("write done.txt somehow"), "{asked}");
    world.answers("critic", Some("How? Say what it holds.\nRATING: 40"));
    let asked = world.until_asked("critic").await;
    assert!(asked.contains("write yes into done.txt"), "{asked}");
    assert!(world.asked.is_empty(), "the owner saw nothing yet");
    world.answers("critic", Some("Good now.\nRATING: 90"));
    world
        .until("the owner asked", |world| !world.asked.is_empty())
        .await;
    let request = &world.asked[0].0;
    assert!(request.note.as_ref().unwrap().contains("Good now."));
    // What the surface draws of the open question is the plan a yes carries out, the critic's word with it.
    let shown = crate::plan::Plan::of_team(&world.agents[0].parts, request).unwrap();
    assert_eq!(
        shown.team.as_ref(),
        Some(world.squad().line().unwrap().plan())
    );
    assert!(shown.critic.as_ref().unwrap().contains("Good now."));
    let auto = request
        .scopes
        .iter()
        .position(|mode| mode == "auto")
        .unwrap();
    world.owner(Answer::AllowWithin(auto as u8));

    // The tests first; whoever writes them plays the tester, and no builder changes them.
    let asked = world.until_asked("reviewer").await;
    assert!(asked.contains("first you write the tests"), "{asked}");
    assert_eq!(world.stands_at(), Station::Tests);
    assert_eq!(world.agent("reviewer").role.as_deref(), Some("tester"));
    assert_eq!(world.runs("reviewer", "make test").await, Ok(()));
    let (desk, place) = (world.place("reviewer"), world.place("builder"));
    assert_ne!(
        desk, place,
        "nobody who builds writes where the work is judged"
    );
    assert_eq!(world.place("critic"), desk);
    write(&desk, "tests/done_test.txt", "yes\n");
    world.answers("reviewer", Some("wrote tests/done_test.txt"));
    let asked = world.until_asked("builder").await;
    assert!(asked.contains("tests/done_test.txt"), "{asked}");
    assert_eq!(world.agent("builder").mode(), Mode::Auto);
    let edit = json!({"path": "tests/done_test.txt", "content": "no"}).to_string();
    let access = glut::permissions::Access::Edit {
        path: "tests/done_test.txt".into(),
    };
    let gate = Arc::clone(world.agent("builder").parts.tools.gate().unwrap());
    let refused = gate.judge("write_file", &access).await.unwrap_err();
    assert!(
        refused.contains("the reviewer of your team"),
        "{refused} {edit}"
    );

    // Whoever builds has no word with whoever judges, nor has the lead.
    let builder = world.agent("builder").id;
    let theirs = world.agent("builder").parts.pane_link.clone();
    assert!(!theirs.offered() && world.agents[0].parts.pane_link.offered());
    for to in ["reviewer", "critic", "1"] {
        let said = world.writes(builder, to).await;
        assert_eq!(said, Err(crate::team::FROM_APART.to_owned()), "{to}");
    }
    let said = world.writes(LEAD, "reviewer").await;
    assert_eq!(said, Err(crate::team::TO_APART.to_owned()));

    // What git would not show helps nothing to pass: the checks run where only the work is.
    write(&place, ".gitignore", "done.txt\n");
    write(&place, "done.txt", "yes\n");
    world.answers("builder", Some("passes here"));
    let asked = world.until_asked("builder").await;
    assert!(
        asked.contains("Glut ran the checks, and not all pass"),
        "{asked}"
    );
    // What only looks done comes back with what the check said, and the test as it was.
    std::fs::remove_file(place.join(".gitignore")).unwrap();
    write(&place, "done.txt", "no\n");
    write(&place, "tests/done_test.txt", "no\n");
    world.answers("builder", Some("done"));
    let asked = world.until_asked("builder").await;
    assert!(asked.contains("not all pass"), "{asked}");
    let test = std::fs::read_to_string(place.join("tests/done_test.txt")).unwrap();
    assert_eq!(test, "yes\n");
    write(&place, "done.txt", "yes\n");
    world.answers("builder", Some("now it is"));

    let asked = world.until_asked("reviewer").await;
    assert!(asked.contains("now it is"), "{asked}");
    assert!(asked.contains("- done.txt"), "Glut's own list: {asked}");
    assert_eq!(world.agent("reviewer").role.as_deref(), Some("reviewer"));
    // What was built is read there, not run.
    assert_eq!(
        std::fs::read_to_string(desk.join("done.txt")).unwrap(),
        "yes\n"
    );
    let refused = world.runs("reviewer", "make test").await;
    assert!(refused.unwrap_err().contains("only reads"));
    assert_eq!(world.runs("reviewer", "git diff").await, Ok(()));
    // Whatever is written now, wherever: what was checked is what comes over.
    write(&place, "done.txt", "something else\n");
    write(&desk, "done.txt", "something else\n");
    write(&desk, "late.txt", "late\n");
    world.answers("reviewer", Some("VERDICT: pass"));
    world.until_asked("critic").await;
    let file = world.repo.join("done.txt");
    assert!(!file.exists(), "nothing comes over before it passed");
    world.answers("critic", Some("RATING: 80"));
    world
        .until("the task is over", |world| !world.agents[0].said.is_empty())
        .await;
    let said = world.agents[0].said.pop().unwrap();
    assert!(said.contains("done.txt") && said.contains("80"), "{said}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "yes\n");
    assert!(world.repo.join("tests/done_test.txt").exists());
    assert!(!world.repo.join("late.txt").exists());
    assert_eq!(world.agent("builder").mode(), Mode::Plan, "its yes is over");
    assert_eq!(
        world.agents[0].mode(),
        Mode::Plan,
        "ready for the next task"
    );
    world.ends();
}

#[tokio::test]
async fn two_builders_work_apart_and_the_owner_decides_where_nothing_goes_on() {
    if !glut::sandbox::available() {
        return;
    }
    let parts = json!({"size": "small", "parts": [
        {"name": "text", "task": "done.txt"}, {"name": "docs", "task": "docs.md"},
    ]});
    let answers = vec![plan("both", parts), testing::says("They build.")];
    let mut world = World::new("squad-two", script(answers)).await;
    let choice = Choice {
        builders: 2,
        critic: Critic::Never,
        ..Choice::default()
    };
    world.starts(choice).unwrap();
    world.asks_lead("Build it");
    // Without a critic, and small: the owner is asked at once, then it is built.
    world
        .until("the owner asked", |world| !world.asked.is_empty())
        .await;
    assert_eq!(world.asked[0].0.note, None);
    world.owner(Answer::Allow);
    world.until_asked("builder").await;
    world.until_asked("builder-2").await;
    let (first, second) = (world.place("builder"), world.place("builder-2"));
    assert_ne!(first, second);
    write(&first, "done.txt", "yes\n");
    write(&second, "docs.md", "docs\n");
    // Whose turn ends at its time goes on by itself, but not for ever.
    for _ in 0..MOST_GOING_ON {
        world.ends_turn("builder", FinishReason::Timeout, Some("so far"));
        let asked = world.until_asked("builder").await;
        assert!(asked.contains("go on where you stopped"), "{asked}");
        assert!(
            world.agents[0].said.is_empty(),
            "the owner hears nothing of it"
        );
    }
    world.answers("builder", Some("text"));
    // One that stopped is waited for by nobody but the owner, who has it tried again.
    world.answers("builder-2", None);
    world
        .until("the owner told", |world| !world.agents[0].said.is_empty())
        .await;
    let said = world.agents[0].said.pop().unwrap();
    assert!(
        said.contains(tr!(squad_words)) && said.contains(tr!(stopped)),
        "{said}"
    );
    let refused = world.with(|team, agents| team.squad_word(agents, 99, Word::Again));
    assert_eq!(refused, Err(tr!(squad_none).to_owned()));
    // The owner may be reading at a member when they say it.
    let said = world.with(|team, agents| team.squad_word(agents, 2, Word::Again));
    assert!(said.is_ok());
    world.until_asked("builder-2").await;
    for _ in 0..MOST_GOING_ON {
        world.ends_turn("builder-2", FinishReason::MaxTurns, None);
        world.until_asked("builder-2").await;
    }
    world.ends_turn("builder-2", FinishReason::MaxTurns, None);
    world
        .until("the owner told", |world| !world.agents[0].said.is_empty())
        .await;
    let said = world.agents[0].said.pop().unwrap();
    assert!(
        said.contains(session::reason(FinishReason::MaxTurns)),
        "{said}"
    );
    let again = world.with(|team, agents| team.squad_word(agents, LEAD, Word::Again));
    assert!(again.is_ok());
    world.until_asked("builder-2").await;
    world.answers("builder-2", Some("docs"));
    world.until_asked("reviewer").await;
    // Whoever it comes back to goes on with all of it, and whoever judges it reads all of it.
    for place in [&first, &world.place("reviewer")] {
        for (file, text) in [("done.txt", "yes\n"), ("docs.md", "docs\n")] {
            assert_eq!(std::fs::read_to_string(place.join(file)).unwrap(), text);
        }
    }
    // The reviewer is closed under its work, and the owner takes the work as it is.
    let id = world.agent("reviewer").id;
    world.agents.retain(|agent| agent.id != id);
    world
        .until("the owner told", |world| !world.agents[0].said.is_empty())
        .await;
    let again = world.with(|team, agents| {
        team.starts_squad(
            agents,
            LEAD,
            Choice::default(),
            &Standing {
                may_split: true,
                ..Standing::default()
            },
        )
    });
    assert_eq!(again, Err(tr!(squad_at_work).to_owned()));
    world.agents[0].said.clear();
    world
        .with(|team, agents| team.squad_word(agents, LEAD, Word::Take))
        .unwrap();
    // Approved into the mode that asks: one question about all it writes into the owner's folder.
    world
        .until("the owner asked", |world| !world.asked.is_empty())
        .await;
    let target = &world.asked[0].0.target;
    assert!(
        target.contains("done.txt, docs.md") || target.contains("docs.md, done.txt"),
        "{target}"
    );
    world.owner(Answer::Allow);
    world
        .until("the task is over", |world| !world.agents[0].said.is_empty())
        .await;
    assert!(world.agents[0].said[0].contains(tr!(squad_not_passed)));
    for file in ["done.txt", "docs.md"] {
        assert!(world.repo.join(file).exists(), "{file}");
    }
    world.ends();
}

#[tokio::test]
async fn every_task_begins_on_the_folder_as_it_is_then_and_with_members_who_know_nothing_yet() {
    if !glut::sandbox::available() {
        return;
    }
    let small = || json!({"size": "small"});
    let answers = vec![
        plan("first try", small()),
        plan("second try", small()),
        testing::says("They build."),
        plan("another task", small()),
        testing::says("Waiting for you."),
    ];
    let mut world = World::new("squad-again", script(answers)).await;
    let choice = Choice {
        critic: Critic::Always,
        ..Choice::default()
    };
    world.starts(choice).unwrap();
    world
        .until("all are here", |world| world.agents.len() == 4)
        .await;
    // The owner goes on in their folder: the copies are made anew, and whoever knew the old ones goes.
    let first = world.agent("critic").id;
    write(&world.repo.clone(), "a.txt", "the owner's own\n");
    world.asks_lead("Build it");
    world.until_asked("critic").await;
    let critic = world.agent("critic").id;
    assert_ne!(critic, first);
    let place = world.place("critic");
    assert_eq!(
        std::fs::read_to_string(place.join("a.txt")).unwrap(),
        "the owner's own\n"
    );
    world.answers("critic", Some("RATING: 80"));
    world
        .until("the owner asked", |world| !world.asked.is_empty())
        .await;
    // Sent back by the owner, the lead plans again; the folder is as it was, so everybody stays.
    world.owner(Answer::Deny);
    let asked = world.until_asked("critic").await;
    assert!(asked.contains("second try"), "{asked}");
    assert_eq!(world.agent("critic").id, critic);
    world.answers("critic", Some("RATING: 80"));
    world
        .until("the owner asked", |world| !world.asked.is_empty())
        .await;
    world.owner(Answer::Allow);
    world.until_asked("builder").await;
    // Nothing is taken from a member by the lead's model: Glut brings it over.
    let looks = world.with(|team, agents| team.looks(agents, LEAD, "builder").err());
    assert!(looks.unwrap().contains("sits in the owner's team"));
    write(&world.place("builder"), "done.txt", "yes\n");
    world.answers("builder", Some("done"));
    world.until_asked("reviewer").await;
    world.answers("reviewer", Some("VERDICT: pass"));
    world.until_asked("critic").await;
    world.answers("critic", Some("RATING: 95"));
    world
        .until("the owner asked", |world| !world.asked.is_empty())
        .await;
    world.owner(Answer::Deny);
    world
        .until("the owner told", |world| !world.agents[0].said.is_empty())
        .await;
    let said = world.agents[0].said.pop().unwrap();
    assert!(said.contains(tr!(squad_waits)), "{said}");
    world
        .with(|team, agents| team.squad_word(agents, LEAD, Word::Drop))
        .unwrap();
    assert_eq!(world.agents[0].said.pop().unwrap(), tr!(squad_dropped));
    assert!(!world.repo.join("done.txt").exists());

    // The next task would close a member the owner still writes to: they decide, and read why no critic did.
    world
        .until("the turn over", |world| !world.agents[0].works)
        .await;
    world.agent("builder").written = 1;
    world.asks_lead("Build it");
    world
        .until("the owner asked", |world| !world.asked.is_empty())
        .await;
    let note = world.asked[0].0.note.clone().unwrap();
    assert_eq!(note, tr!(squad_words_wait, name = Part::Builder(0).shown()));
    world.owner(Answer::Deny);
    world.agent("builder").written = 0;
    world.ends();
}

#[tokio::test]
async fn what_was_written_before_a_stop_counts_and_nothing_is_written_after_the_teams_end() {
    if !glut::sandbox::available() {
        return;
    }
    let answers = vec![
        plan("write yes into done.txt", json!({"size": "large"})),
        testing::says("They build."),
    ];
    let mut world = World::new("squad-stop", script(answers)).await;
    let choice = Choice {
        critic: Critic::Never,
        ..Choice::default()
    };
    world.starts(choice).unwrap();
    world.asks_lead("Build it");
    world
        .until("the owner asked", |world| !world.asked.is_empty())
        .await;
    // What the owner says with their yes reaches whoever builds it, not the lead alone.
    let parts = Arc::clone(world.agents[0].parts());
    world.team.owner_adds(LEAD, &parts, "and no other file");
    world.owner(Answer::Allow);

    let asked = world.until_asked("reviewer").await;
    assert!(asked.contains("and no other file"), "{asked}");
    let desk = world.place("reviewer");
    write(&desk, "tests/one_test.txt", "one\n");
    world.answers("reviewer", None);
    let said = world.told().await;
    assert!(said.contains(tr!(squad_words_unbuilt)), "{said}");
    assert_eq!(
        world.says(Word::Take),
        Err(tr!(squad_words_unbuilt).to_owned())
    );
    // Asked once more it goes on where it was: both files are its tests.
    world.says(Word::Again).unwrap();
    world.until_asked("reviewer").await;
    write(&desk, "tests/two_test.txt", "two\n");
    // The builder has something of the owner's open: the team waits there, and says so.
    world.agent("builder").open = true;
    world.answers("reviewer", Some("wrote two"));
    let said = world.told().await;
    let name = Part::Builder(0).shown();
    assert_eq!(said, tr!(squad_held_there, name = name));
    let builder = world.agent("builder");
    let asks = builder.held.pop().unwrap();
    for test in ["tests/one_test.txt", "tests/two_test.txt"] {
        assert!(asks.contains(test), "{asks}");
    }
    builder.open = false;
    builder.begin(asks);
    write(&world.place("builder"), "done.txt", "yes\n");
    world.answers("builder", Some("done"));
    world.until_asked("reviewer").await;
    world.answers("reviewer", Some("VERDICT: pass"));
    world
        .until("the owner asked", |world| !world.asked.is_empty())
        .await;
    // Ended while its question is open: the question goes, and nothing comes over.
    let (_, mut reply) = world.asked.pop().unwrap();
    let repo = world.repo.clone();
    let over = Arc::clone(&world.squad().over);
    assert!(world.with(|team, agents| team.ends_squad(agents, LEAD)));
    assert!(over.load(Ordering::SeqCst));
    tokio::time::timeout(HANGS, reply.closed()).await.unwrap();
    assert!(!repo.join("done.txt").exists());
    let _ = std::fs::remove_dir_all(repo.parent().unwrap());
}

#[tokio::test]
async fn nobody_in_a_team_has_a_name_another_agent_has() {
    let mut world = World::new("squad-named", Script::new()).await;
    let choice = Choice {
        way: Way::Free,
        builders: 3,
        ..Choice::default()
    };
    let standing = Standing {
        may_split: true,
        coming: &["builder", "critic"],
        ..Standing::default()
    };
    world
        .with(|team, agents| team.starts_squad(agents, LEAD, choice, &standing))
        .unwrap();
    let names: Vec<&str> = world.squad().seats.iter().map(|seat| &*seat.name).collect();
    assert_eq!(
        names,
        [
            "builder-4",
            "builder-2",
            "builder-3",
            "reviewer",
            "critic-2"
        ]
    );
    world.ends();
}

#[tokio::test]
async fn a_free_team_waits_for_its_lead_and_stays_until_the_owner_ends_it() {
    let mut world = World::new("squad-free", Script::new()).await;
    let choice = Choice {
        way: Way::Free,
        ..Choice::default()
    };
    world.starts(choice).unwrap();
    assert_eq!(
        world.agents[0].mode(),
        Mode::AcceptEdits,
        "the lead works as before"
    );
    // The lead may turn to the others at once: its task waits until they are here.
    world.team.gives_task(LEAD, "tidy up".into());
    assert!(world.team.take_tasks().is_empty());
    world.settles();
    assert_eq!(world.team.take_tasks(), [(LEAD, "tidy up".to_owned())]);
    assert_eq!(world.agents.len(), 4);
    assert!(
        world.agents[1..]
            .iter()
            .all(|agent| agent.mode() == Mode::AcceptEdits)
    );
    let notes = world.agents[0].parts.glut_notes.take();
    assert!(
        notes
            .iter()
            .any(|note| note.contains("builder (builds), reviewer")),
        "{notes:?}"
    );
    assert!(world.squad().line().is_none());
    let word = world.with(|team, agents| team.squad_word(agents, LEAD, Word::Take));
    assert_eq!(word, Err(tr!(squad_waits_not).to_owned()));
    // The builder has a copy of its own where a sandbox keeps it apart; the others read beside the lead.
    let apart = glut::sandbox::available();
    let repo = world.repo.clone();
    assert_eq!(world.place("builder") != repo, apart);
    assert_eq!(world.place("critic"), repo);
    world.ends();
}

#[tokio::test]
async fn a_team_begins_only_where_one_may_and_says_why_not() {
    let mut world = World::new("squad-none", Script::new()).await;
    let elsewhere = world.with(|team, agents| {
        team.starts_squad(agents, LEAD, Choice::default(), &Standing::default())
    });
    assert_eq!(elsewhere, Err(tr!(squad_not_here).to_owned()));
    world.agents[0].role = Some("reviewer".into());
    assert_eq!(
        world.starts(Choice::default()),
        Err(tr!(squad_narrowed).to_owned())
    );
    world.agents[0].role = None;
    // A member that cannot be made is told to the owner; the others stand there.
    world.refuses = Some("no such model");
    let choice = Choice {
        way: Way::Free,
        ..Choice::default()
    };
    world.starts(choice).unwrap();
    world.settles();
    assert_eq!(world.agents[0].said.len(), 3);
    assert!(world.agents[0].said[0].contains("no such model"));
    world.ends();
}

fn tokens(tokens: u64) -> Spent {
    Spent { usd: None, tokens }
}

#[tokio::test]
async fn a_team_has_one_limit_whoever_it_is_set_in() {
    let mut world = World::new("squad-limit", Script::new()).await;
    world.agents[0].budget = Some(Budget::Tokens(1_000));
    world.agents[0].spent = tokens(100);
    let choice = Choice {
        way: Way::Free,
        ..Choice::default()
    };
    world.starts(choice.clone()).unwrap();
    world.settles();
    let limits =
        |world: &World| -> Vec<_> { world.agents.iter().map(|agent| agent.budget).collect() };
    assert_eq!(limits(&world), [Some(Budget::Tokens(1_000)); 4]);
    let purse = |world: &mut World, name: &str| world.agent(name).parts.pane_link.purse().unwrap();
    world.agent("builder").spent = tokens(300);
    world.agent("reviewer").spent = tokens(400);
    let before = world.agents[0].said.len();
    world.settles();
    world.settles();
    let near = tr!(squad_budget_near, used = "800", limit = "1k");
    assert_eq!(world.agents[0].said[before..], [near], "said once");
    assert_eq!(purse(&mut world, "builder").others, tokens(500));
    assert!(!purse(&mut world, "critic").is_spent());
    world.agent("builder").spent = tokens(500);
    world.settles();
    assert!(purse(&mut world, "critic").is_spent());
    let said = world.agents[0].said.last().unwrap();
    assert!(said.contains("/team again"), "{said}");
    // Whoever the lead started itself is on the limit too, until the team is over.
    let own = Helper {
        id: 50,
        lead: LEAD,
        copy: None,
        sits: None,
    };
    let (parts, engine) = session::for_tests();
    let (reports, _) = mpsc::unbounded_channel();
    world.agents.push(Fake {
        id: own.id,
        name: Some("scout".into()),
        role: None,
        parts: Arc::new(parts),
        engine,
        mail: Mail::default(),
        reports,
        began: Vec::new(),
        said: Vec::new(),
        works: false,
        open: false,
        held: Vec::new(),
        written: 0,
        session: "scout".into(),
        budget: None,
        spent: Spent::default(),
    });
    world.team.helpers.push(own);
    world.settles();
    assert!(purse(&mut world, "scout").is_spent());
    world.agent("scout").spent = tokens(50);
    world.settles();
    assert_eq!(purse(&mut world, "critic").others, tokens(1_050));
    world.agents.retain(|agent| agent.id != 50);
    world.settles();
    // Raised in a member's session, it is raised for all of them.
    world.agent("builder").budget = Some(Budget::Tokens(2_000));
    world.settles();
    assert_eq!(limits(&world), [Some(Budget::Tokens(2_000)); 4]);
    assert!(!purse(&mut world, "critic").is_spent());
    // The lead's `/clear` takes neither the limit away nor what was spent back.
    world.agents[0].session = "another".into();
    world.agents[0].budget = None;
    world.agents[0].spent = Spent::default();
    world.settles();
    assert_eq!(limits(&world), [Some(Budget::Tokens(2_000)); 4]);
    assert_eq!(purse(&mut world, "critic").others, tokens(1_050));
    // Nor does another team begin from nothing.
    world.starts(choice).unwrap();
    world.settles();
    assert_eq!(purse(&mut world, "critic").others, tokens(1_050));
    world.ends();
}

#[tokio::test]
async fn at_its_limit_a_guided_team_stands_and_goes_on_once_the_owner_raised_it() {
    if !glut::sandbox::available() {
        return;
    }
    let answers = vec![plan("write yes into done.txt", json!({"size": "small"}))];
    let mut world = World::new("squad-limit-guided", script(answers)).await;
    let choice = Choice {
        critic: Critic::Never,
        ..Choice::default()
    };
    world.agents[0].budget = Some(Budget::Tokens(1_000));
    world.starts(choice).unwrap();
    world.asks_lead("Build it");
    world
        .until("the plan was asked about", |world| !world.asked.is_empty())
        .await;
    world.agents[0].spent = tokens(1_000);
    world.settles();
    world.owner(Answer::Allow);
    world
        .until("the team stands", |world| {
            world.squad().line().unwrap().stands()
        })
        .await;
    assert_eq!(world.asked_of("builder"), None);
    let said = world.agents[0].said.last().unwrap();
    assert!(said.contains(tr!(ended_budget)), "{said}");
    world.agents[0].budget = Some(Budget::Tokens(5_000));
    world.settles();
    world
        .with(|team, agents| team.squad_word(agents, LEAD, Word::Again))
        .unwrap();
    world.until_asked("builder").await;
    world.ends();
}
