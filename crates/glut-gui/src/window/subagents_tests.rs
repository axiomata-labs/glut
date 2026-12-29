//! Subagents beside the turns in a real window of GPUI's, on a model that answers by a script: they outlive the turn,
//! what they bring begins one by itself — in the window and behind it —, and the owner stops one, or all.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use glut::permissions::{Answer, Mode};
use glut_app::beside::testing::{
    Made, in_a_repository, leaves_running, pays, says, sends, session, with_shell,
};
use glut_app::session::{Parts, Report};
use gpui_kit::{TestAppContext, px, size};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::oneshot::error::TryRecvError;

use super::card_tests::Opened;
use super::commands::{How, Question};
use super::{GlutWindow, Stage};
use crate::live::tests::asked;
use crate::live::{Live, Wanted};
use crate::look;
use crate::overview::Tab;
use crate::panel::State;
use crate::talk::{CallState, Talk};

/// The window's session on a script, and what it reports.
pub(super) struct Scripted<'a> {
    pub(super) opened: Opened<'a>,
    pub(super) id: String,
    heard: UnboundedReceiver<Report>,
}

impl<'a> Scripted<'a> {
    fn new(
        script: Vec<(&'static str, Vec<(u64, Value)>)>,
        cx: &'a mut TestAppContext,
    ) -> Scripted<'a> {
        Self::with(script, |_| {}, cx)
    }

    fn with(
        script: Vec<(&'static str, Vec<(u64, Value)>)>,
        change: impl FnOnce(&mut Parts),
        cx: &'a mut TestAppContext,
    ) -> Scripted<'a> {
        let opened = Opened::talking(cx);
        let script = script.into_iter().collect();
        let mut made = opened.makes(session(script));
        change(&mut made.0);
        Self::of(opened, made)
    }

    /// A session that may lead, in a repository of its own ([`in_a_repository`]), and that repository.
    pub(super) fn leading(
        name: &str,
        mode: Mode,
        script: Vec<(&'static str, Vec<(u64, Value)>)>,
        cx: &'a mut TestAppContext,
    ) -> (Scripted<'a>, PathBuf) {
        let opened = Opened::talking(cx);
        let script = script.into_iter().collect();
        let (made, repo) = opened.makes(async {
            let mut made = session(script).await;
            let repo = in_a_repository(name, &mut made.0, &made.2, mode, &["task"]).await;
            (made, repo)
        });
        (Self::of(opened, made), repo)
    }

    fn of(opened: Opened<'a>, (parts, engine, reports, heard): Made) -> Scripted<'a> {
        let (_unused, inbox) = tokio::sync::mpsc::unbounded_channel();
        let inbox = std::sync::Arc::new(tokio::sync::Mutex::new(inbox));
        let folder = parts.config.cwd.clone();
        let live = Live::new(Wanted::new(folder), parts, engine, reports, inbox);
        let (id, home) = (live.kept.id.clone(), live.parts.home.clone());
        // Room for the overview beside the conversation.
        opened.visual.simulate_resize(size(px(1280.), px(860.)));
        opened.visual.update(|window, cx| {
            look::start(home, cx);
            look::fit(window.viewport_size(), cx);
        });
        opened.view.update(opened.visual, |view, cx| {
            view.stage = Stage::Talking(Box::new(live));
            cx.notify();
        });
        opened.visual.run_until_parked();
        Scripted { opened, id, heard }
    }

    pub(super) fn says(&mut self, words: &str) {
        self.opened.view.update(self.opened.visual, |view, cx| {
            view.deliver(words.into(), Vec::new(), How::Now, cx);
        });
        self.opened.visual.run_until_parked();
    }

    /// Lets time pass, for the model's server and for the window.
    fn passes(&mut self) {
        let step = Duration::from_millis(10);
        self.opened.drive(step);
        while let Ok(report) = self.heard.try_recv() {
            self.opened.hears(&self.id, report);
        }
        self.opened.visual.executor().advance_clock(step);
        self.opened.visual.run_until_parked();
    }

    /// Lets time pass until `done` holds of the session, for a minute at most: a subagent's copy takes a while on a
    /// machine busy with every other test.
    #[track_caller]
    pub(super) fn until(&mut self, done: impl Fn(&Live) -> bool) {
        let began = Instant::now();
        while !self.session(&done) {
            assert!(began.elapsed() < Duration::from_secs(60), "nothing came");
            self.passes();
        }
    }

    pub(super) fn lasts(&mut self, time: Duration) {
        let began = Instant::now();
        while began.elapsed() < time {
            self.passes();
        }
    }

    /// The session, in the window or behind it.
    pub(super) fn session<T>(&mut self, asks: impl FnOnce(&Live) -> T) -> T {
        self.window(|view, id| {
            let live = view.each_live().find(|live| live.kept.id == id);
            asks(live.expect("it runs"))
        })
    }

    pub(super) fn window<T>(&mut self, asks: impl FnOnce(&GlutWindow, &str) -> T) -> T {
        let id = &self.id;
        self.opened
            .view
            .read_with(self.opened.visual, |view, _| asks(view, id))
    }

    pub(super) fn draws(&mut self, what: &'static str) -> bool {
        self.opened.visual.run_until_parked();
        self.opened.visual.debug_bounds(what).is_some()
    }
}

/// How each subagent stands, and its answer.
fn agents(talk: &Talk) -> Vec<(CallState, String)> {
    let agents = talk.agents().into_iter();
    let mut agents: Vec<_> = agents
        .map(|(_, call)| (call.target.clone(), call.state, call.output.clone()))
        .collect();
    agents.sort_by(|one, other| one.0.cmp(&other.0));
    agents
        .into_iter()
        .map(|(_, state, answer)| (state, answer))
        .collect()
}

fn done(answer: &str) -> (CallState, String) {
    (CallState::Done, answer.to_owned())
}

/// The folder of the session's own home, gone with the test.
fn tidy(mut scripted: Scripted) {
    let home = scripted.session(|live| live.parts.home.clone());
    std::fs::remove_dir_all(home).ok();
}

fn two_that_answer() -> Vec<(&'static str, Vec<(u64, Value)>)> {
    vec![
        (
            "go",
            vec![
                (0, sends(&["A", "B"])),
                (0, says("Started.")),
                (0, says("Both are back.")),
            ],
        ),
        ("A", vec![(300, says("answer A"))]),
        ("B", vec![(400, says("answer B"))]),
    ]
}

#[gpui_kit::test]
fn what_subagents_bring_begins_a_turn_by_itself_after_what_the_owner_is_at(
    cx: &mut TestAppContext,
) {
    let mut scripted = Scripted::new(two_that_answer(), cx);
    scripted
        .opened
        .visual
        .update(|_, cx| look::set_overview(true, Tab::Plan, cx));
    scripted.says("go");
    scripted.until(|live| !live.busy());
    assert_eq!(
        scripted.session(Live::subagents),
        2,
        "they outlive the turn"
    );
    let stand = scripted.session(|live| agents(&live.talk));
    assert!(stand.iter().all(|(state, _)| *state == CallState::Running));
    assert!(scripted.draws("subagents"), "the line over the field");
    assert!(scripted.session(Live::still_works));

    // Quitting would end them, which the owner hears first; nothing begins under a question that stands.
    let view = scripted.opened.view.clone();
    let quits = view.update(scripted.opened.visual, |view, cx| view.may_quit(cx));
    assert!(!quits);
    scripted.until(|live| live.subagents() == 0);
    scripted.lasts(Duration::from_millis(800));
    assert!(!scripted.session(Live::busy), "the dialog stands");
    view.update(scripted.opened.visual, |view, cx| {
        view.quitting = false;
        cx.notify();
    });
    scripted.until(Live::busy);
    scripted.until(|live| !live.busy());
    assert!(!scripted.session(Live::still_works));
    assert!(!scripted.draws("subagents"));
    let answers = [done("answer A"), done("answer B")];
    assert_eq!(scripted.session(|live| agents(&live.talk)), answers);

    // It was no word of the owner's, and opened again it reads the same.
    let kept = scripted.session(|live| live.kept.clone());
    assert_eq!((kept.marks.len(), kept.title.as_str()), (1, "go"));
    let again = Talk::of(&kept);
    assert_eq!(agents(&again), answers);
    for talk in [&again, &scripted.session(|live| live.talk.clone())] {
        let said = format!("{talk:?}");
        assert!(said.contains("Both are back."));
        assert!(!said.contains("[glut]"), "{said}");
    }
    tidy(scripted);
}

#[gpui_kit::test]
fn the_owner_is_told_after_a_turn_that_the_month_comes_near_their_sum(cx: &mut TestAppContext) {
    let go = vec![(0, says("One.")), (0, says("Two."))];
    let mut scripted = Scripted::new(vec![("go", go)], cx);
    let home = scripted.session(|live| live.parts.home.clone());
    scripted.says("/spending warn 10");
    pays(&home, 9);
    let told = |live: &Live| format!("{:?}", live.talk).matches("cost $9").count();
    for words in ["go", "on"] {
        scripted.says(words);
        scripted.until(|live| !live.busy());
        assert_eq!(scripted.session(told), 1, "{words}");
    }
    tidy(scripted);
}

#[gpui_kit::test]
fn an_answer_to_the_models_question_waits_in_the_empty_field_and_only_enter_sends_it(
    cx: &mut TestAppContext,
) {
    let go = ["Push it?", "Yes, push it.", "Pushed."].map(|text| (0, says(text)));
    let mut scripted = Scripted::new(vec![("go", go.into())], cx);
    scripted.says("go");
    scripted.until(|live| live.offer.reply().is_some());
    let opened = &mut scripted.opened;
    opened.view.update(opened.visual, |view, cx| {
        view.keys_to_message(cx);
        cx.notify();
    });
    opened.visual.run_until_parked();
    let hint = |opened: &mut Opened| {
        let offered = |view: &GlutWindow, _: &gpui_kit::App| view.offered.clone();
        opened.view.read_with(opened.visual, offered)
    };
    assert_eq!(hint(opened).as_deref(), Some("⇥ Yes, push it."));
    opened.strikes("enter");
    assert_eq!(opened.typed(), "", "⏎ alone sends nothing");
    opened.strikes("tab");
    assert_eq!(opened.typed(), "Yes, push it.");
    assert!(!scripted.session(|live| live.busy()));
    scripted.opened.strikes("enter");
    assert!(scripted.session(|live| live.busy() && live.offer.reply().is_none()));
    scripted.until(|live| !live.busy());
    assert_eq!(hint(&mut scripted.opened), None, "no question, no answer");
    assert_eq!(scripted.session(|live| live.usage.output_tokens), 3);
    tidy(scripted);
}

#[gpui_kit::test]
fn a_background_job_that_ends_is_said_and_begins_a_turn(cx: &mut TestAppContext) {
    let go = vec![
        (0, leaves_running("sleep 0.3; exit 3")),
        (0, says("Started.")),
        (0, says("It failed.")),
    ];
    let mut scripted = Scripted::with(vec![("go", go)], with_shell, cx);
    let said = |live: &Live, words: &str| format!("{:?}", live.talk).contains(words);
    scripted.says("go");
    scripted.until(|live| !live.busy());
    scripted.until(|live| said(live, "It failed.") && !live.busy());
    let line = "background job bg1 ended, exit code 3: sleep 0.3; exit 3";
    assert!(scripted.session(|live| said(live, line)));
    assert!(!scripted.session(Live::still_works));
    tidy(scripted);
}

#[gpui_kit::test]
fn a_session_behind_the_window_goes_on_with_what_its_subagents_bring(cx: &mut TestAppContext) {
    let mut scripted = Scripted::new(two_that_answer(), cx);
    scripted.says("go");
    scripted.until(|live| !live.busy());
    scripted.opened.shows_another();
    let stands = |scripted: &mut Scripted| scripted.window(|view, id| view.runs().state_of(id));
    assert_eq!(
        stands(&mut scripted),
        State::Working,
        "kept, though its turn is over"
    );
    assert!(!scripted.window(|view, id| view.ended.contains_key(id)));
    scripted.until(|live| format!("{:?}", live.talk).contains("Both are back."));
    scripted.until(|live| !live.busy());
    let news = State::Done { well: true };
    assert_eq!(stands(&mut scripted), news, "once, at the end of all");
    tidy(scripted);
}

#[gpui_kit::test]
fn the_owner_stops_one_subagent_or_all_and_closing_the_session_asks_first(cx: &mut TestAppContext) {
    let never = |words| (words, vec![(9_000, says("never"))]);
    let mut scripted = Scripted::new(
        vec![
            (
                "go",
                vec![(0, sends(&["A", "B", "C"])), (0, says("Started."))],
            ),
            never("A"),
            never("B"),
            never("C"),
        ],
        cx,
    );
    scripted.says("go");
    scripted.until(|live| !live.busy());
    let all = scripted.session(|live| live.talk.agents().len());
    assert_eq!(all, 3);
    let (id, number) = scripted.session(|live| {
        let calls = live.talk.calls();
        let first = calls.into_iter().find(|call| call.target == "do A");
        let first = first.expect("its call");
        (first.id.clone(), first.beside)
    });
    assert!(number.is_some());
    let view = scripted.opened.view.clone();
    view.update(scripted.opened.visual, |view, cx| {
        view.stop_agent(&id, number, cx)
    });
    scripted.until(|live| live.subagents() == 2);
    assert!(!scripted.session(Live::busy));

    // The session would take them along.
    let own = scripted.id.clone();
    view.update(scripted.opened.visual, |view, cx| {
        view.close_or_ask(&own, true, cx)
    });
    let asks = scripted
        .window(|view, id| matches!(&view.asking, Some(Question::Close(asked)) if asked == id));
    assert!(asks);
    view.update(scripted.opened.visual, |view, cx| {
        view.asking = None;
        cx.notify();
    });

    view.update(scripted.opened.visual, |view, cx| {
        view.show_overview(Tab::Agents, cx)
    });
    assert!(!scripted.draws("subagents"), "they stand in sight");
    scripted.opened.clicks("agents-stop");
    scripted.until(|live| live.subagents() == 0);
    scripted.lasts(Duration::from_millis(800));
    assert!(
        !scripted.session(Live::busy),
        "nothing begins on what the owner stopped"
    );
    let stand = scripted.session(|live| agents(&live.talk));
    assert!(
        stand.iter().all(|(state, _)| *state == CallState::Failed),
        "{stand:?}"
    );
    tidy(scripted);
}

#[gpui_kit::test]
fn the_panels_stop_stops_a_sessions_subagents_too(cx: &mut TestAppContext) {
    let never = |words| (words, vec![(9_000, says("never"))]);
    let turn = vec![(0, sends(&["A", "B"])), (9_000, says("never"))];
    let mut scripted = Scripted::new(vec![("go", turn), never("A"), never("B")], cx);
    scripted.says("go");
    scripted.until(|live| live.subagents() == 2);
    let (view, id) = (scripted.opened.view.clone(), scripted.id.clone());
    view.update(scripted.opened.visual, |view, cx| view.stop_of(&id, cx));
    scripted.until(|live| !live.busy() && live.subagents() == 0);
    scripted.lasts(Duration::from_millis(800));
    assert!(
        !scripted.session(Live::still_works),
        "nothing goes on after it"
    );
    tidy(scripted);
}

#[gpui_kit::test]
fn a_subagents_question_outlives_the_turn_and_goes_before_what_the_others_bring(
    cx: &mut TestAppContext,
) {
    let mut scripted = Scripted::new(two_that_answer(), cx);
    let ask = |scripted: &mut Scripted, target: &str, from: Option<&str>| {
        let (mut request, answer, reply) = asked("bash", target);
        request.from = from.map(str::to_owned);
        let id = scripted.id.clone();
        scripted.opened.hears(&id, Report::Ask(request, reply));
        answer
    };
    scripted.says("go");
    // Before time passes: the turn's end is not heard yet, however slow the machine. It takes its own question along,
    // which nobody waits for by then, and is no answer to what a subagent asks.
    let own = ask(&mut scripted, "cargo build", None);
    assert_eq!(scripted.session(|live| live.asks.all().len()), 1);
    drop(own);
    scripted.until(|live| live.subagents() == 2);
    let mut theirs = ask(&mut scripted, "cargo test", Some("do A"));
    scripted.until(|live| !live.busy());
    assert_eq!(scripted.session(|live| live.asks.all().len()), 1);
    assert!(matches!(theirs.try_recv(), Err(TryRecvError::Empty)));
    assert_eq!(
        scripted.window(|view, id| view.runs().state_of(id)),
        State::Waiting
    );
    scripted.until(|live| live.subagents() == 0);
    scripted.lasts(Duration::from_millis(800));
    assert!(!scripted.session(Live::busy), "the question stands");
    scripted.opened.visual.simulate_keystrokes("n");
    assert_eq!(theirs.try_recv().ok(), Some(Answer::Deny));
    scripted.until(Live::busy);
    scripted.until(|live| !live.busy());
    tidy(scripted);
}

#[gpui_kit::test]
fn a_conversation_cut_before_them_ends_its_subagents(cx: &mut TestAppContext) {
    let never = |words| (words, vec![(9_000, says("never"))]);
    let mut scripted = Scripted::new(
        vec![
            (
                "first",
                vec![
                    (0, says("Hello.")),
                    (0, sends(&["A"])),
                    (0, says("Started.")),
                ],
            ),
            never("A"),
        ],
        cx,
    );
    scripted.says("first");
    scripted.until(|live| !live.busy());
    scripted.says("second");
    scripted.until(|live| !live.busy() && live.subagents() == 1);
    let view = scripted.opened.view.clone();
    let named = scripted.session(Live::subagents_named);
    assert!(named.is_some_and(|who| who.contains("do A")));
    view.update(scripted.opened.visual, |view, cx| {
        view.ask_rewind(1, "second".into(), cx);
    });
    assert!(scripted.draws("rewind-ends"), "said before they go");
    view.update(scripted.opened.visual, |view, cx| {
        view.rewind_answer(true, cx)
    });
    assert_eq!(scripted.session(Live::subagents), 0);
    scripted.lasts(Duration::from_millis(200));
    assert!(!scripted.session(Live::still_works));
    tidy(scripted);
}
