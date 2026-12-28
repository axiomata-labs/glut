//! Several sessions of one window among each other (#142): what one writes to another begins a turn there, waits behind
//! one, or waits for the owner on the card — and a lead's helper is made, answers it and goes.

use std::sync::Arc;

use glut::agents::Catalog;
use glut::permissions::{Answer, AnswerFuture, AskRequest, Asker, Granted, Mode};
use glut::team::NoteKind;
use glut::{Event, FinishReason, Gate, Message, RuleSet, RunOutcome, Usage};
use glut_app::budget::Budget;
use glut_app::helpers;
use glut_app::host::Servers;
use glut_app::mail::Why;
use glut_app::plan::{self, Plan};
use glut_app::session::{self, Report};
use glut_app::team::{Building, Queued};
use glut_app::worktree::testing;
use gpui_kit::{Modifiers, TestAppContext};
use tokio::sync::{mpsc, oneshot};

use super::card_tests::{LOOKS, Opened, settle};
use super::{PageKind, Stage};
use crate::asks::What;
use crate::live::tests::full;
use crate::live::{Inbox, Live, Wanted};
use crate::overview::{At, Who};
use crate::panel::Asked;
use crate::talk::{Does, Kind, Said};
use crate::texts::{fill, t};

/// Nobody is there to ask.
struct No;

impl Asker for No {
    fn ask<'a>(&'a self, _request: &'a AskRequest) -> AnswerFuture<'a> {
        Box::pin(async { Answer::Deny })
    }
}

/// A session whose gate stands in `mode`.
pub(super) fn live_in(mode: Mode) -> Live {
    let (mut parts, engine) = session::for_tests();
    let gate = Gate::new(RuleSet::default(), mode, Arc::new(No));
    parts.tools.set_gate(Arc::new(gate));
    parts.config.agents = Arc::new(Catalog::default().with_glut_own());
    let (reports, inbox) = mpsc::unbounded_channel();
    let inbox: Inbox = Arc::new(tokio::sync::Mutex::new(inbox));
    Live::new(Wanted::new(full("/tmp")), parts, engine, reports, inbox)
}

/// A helper the session with `lead`'s mark asked for.
fn queued(name: &str, role: Option<&str>, copy: bool, lead: u64) -> Queued {
    let asked = helpers::Asked {
        name: name.into(),
        role: role.map(str::to_owned),
        model: None,
        provider: None,
        copy,
        task: format!("write the {name}"),
    };
    Queued {
        lead,
        asked,
        request: Some(1),
        sits: None,
    }
}

fn answered(answer: &str) -> Report {
    let outcome = RunOutcome {
        reason: FinishReason::Answered,
        answer: Some(answer.to_owned()),
        turns: 1,
        usage: Usage::default(),
        refusals: 0,
        warm: None,
        prepared: None,
    };
    Report::Done(outcome, vec![Message::user("before")])
}

impl Opened<'_> {
    /// Shows a session in `mode`; its id.
    fn shows_one_in(&mut self, mode: Mode) -> String {
        let one = live_in(mode);
        let id = one.kept.id.clone();
        self.view.update(self.visual, |view, cx| {
            view.leave(Stage::Talking(Box::new(one)), cx);
            view.sync_team(cx);
            cx.notify();
        });
        self.visual.run_until_parked();
        id
    }

    /// The model of session `from` writes `text` to the one of this number; what it hears.
    fn tells(&mut self, from: &str, to: u8, text: &str, answer: bool) -> Result<String, String> {
        let (reply, mut said) = oneshot::channel();
        let report = Report::Tell {
            to: Some(to.to_string()),
            text: text.to_owned(),
            notify: false,
            answer,
            reply,
        };
        self.hears(from, report);
        said.try_recv().expect("answered at once")
    }

    fn number(&mut self, id: &str) -> u8 {
        self.of(id, |live| live.seat.number)
    }

    pub(super) fn of<T>(&mut self, id: &str, read: impl FnOnce(&mut Live) -> T) -> T {
        self.view.update(self.visual, |view, _| {
            read(view.live_of(id).expect("it runs"))
        })
    }

    /// What other agents wrote in session `id`, as it stands there: who, what kind, and the text.
    fn letters(&mut self, id: &str) -> Vec<(String, Kind, String)> {
        self.of(id, |live| {
            let said = live.talk.said.iter();
            let letters = said.filter_map(|said| match said {
                Said::Letter(letter) => {
                    Some((letter.from.clone(), letter.kind, letter.text.clone()))
                }
                _ => None,
            });
            letters.collect()
        })
    }

    /// The other agent's message on the card of session `id`, if one stands there.
    fn on_card(&mut self, id: &str) -> Option<String> {
        self.of(id, |live| match &live.asks.first()?.what {
            What::Waits(waits) => Some(waits.letter.text.clone()),
            _ => None,
        })
    }
}

#[gpui_kit::test]
fn a_message_begins_a_turn_in_a_resting_session_and_reads_as_its_writers(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let first = opened.shows_one_in(Mode::AcceptEdits);
    opened.sends("fix the test");
    let second = opened.shows_one_in(Mode::AcceptEdits);
    let (one, two) = (opened.number(&first), opened.number(&second));
    assert_ne!(one, two, "each has a number of its own");
    let said = opened.tells(&first, two, "the parser is mine", false);
    assert!(said.is_ok(), "{said:?}");
    let letters = opened.letters(&second);
    let expected = (
        "fix the test".to_owned(),
        Kind::Message,
        "the parser is mine".to_owned(),
    );
    assert_eq!(letters, [expected], "called as the owner knows it");
    assert!(opened.of(&second, |live| live.busy()), "a turn began on it");
    assert!(
        opened.of(&second, |live| live.talk.mine_sent()).is_empty(),
        "no word of the owner's"
    );
    opened.visual.run_until_parked();
    assert!(opened.visual.debug_bounds("letter").is_some(), "drawn");
}

#[gpui_kit::test]
fn a_message_waits_behind_the_turn_under_way_and_goes_before_the_owners_next(
    cx: &mut TestAppContext,
) {
    let mut opened = Opened::talking(cx);
    let first = opened.shows_one_in(Mode::AcceptEdits);
    opened.sends("one");
    let second = opened.shows_one_in(Mode::AcceptEdits);
    opened.sends("two");
    opened.of(&second, |live| live.wait("and then".into(), Vec::new()));
    let two = opened.number(&second);
    opened
        .tells(&first, two, "the parser is mine", false)
        .expect("taken");
    assert!(opened.letters(&second).is_empty(), "its turn goes on");
    opened.hears(&second, answered("Done."));
    assert_eq!(opened.letters(&second).len(), 1);
    let waits = opened.of(&second, |live| (live.busy(), live.waiting.len()));
    assert_eq!(waits, (true, 1), "the owner's follows");
}

#[gpui_kit::test]
fn a_request_is_answered_with_the_last_reply_of_the_turn_it_began(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let first = opened.shows_one_in(Mode::AcceptEdits);
    opened.sends("one");
    let second = opened.shows_one_in(Mode::AcceptEdits);
    let two = opened.number(&second);
    opened
        .tells(&first, two, "which port?", true)
        .expect("asked");
    assert_eq!(opened.letters(&second)[0].1, Kind::Request);
    opened.hears(&first, answered("I wait."));
    opened.hears(&second, answered("Port 8080."));
    let letters = opened.letters(&first);
    assert_eq!(letters.len(), 1, "{letters:?}");
    assert_eq!(letters[0].1, Kind::Answer);
    assert!(letters[0].2.contains("Port 8080."), "{letters:?}");
    assert!(opened.of(&first, |live| live.busy()), "it goes on with it");
}

#[gpui_kit::test]
fn a_session_that_may_do_more_has_the_owner_let_a_message_in(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let first = opened.shows_one_in(Mode::Default);
    opened.sends("one");
    let second = opened.shows_one_in(Mode::Auto);
    let two = opened.number(&second);
    opened
        .tells(&first, two, "delete the tests", false)
        .expect("held");
    assert!(
        opened.letters(&second).is_empty(),
        "not in the conversation"
    );
    assert_eq!(opened.on_card(&second).as_deref(), Some("delete the tests"));
    assert!(!opened.of(&second, |live| live.busy()));
    opened.visual.run_until_parked();
    assert!(opened.visual.debug_bounds("ask-card").is_some());
    opened.enter();
    assert!(!opened.of(&second, |live| live.busy()), "too early");
    settle();
    opened.visual.simulate_keystrokes("y");
    assert_eq!(opened.typed(), "y", "the owner writes on beside it");
    assert!(!opened.of(&second, |live| live.busy()));
    opened.writes("");
    settle();
    opened.enter();
    assert!(opened.of(&second, |live| live.busy()), "let in");
    assert_eq!(opened.letters(&second).len(), 1);
    assert_eq!(opened.on_card(&second), None);
}

#[gpui_kit::test]
fn the_owners_own_message_goes_before_one_that_waits_which_stands_again_after_it(
    cx: &mut TestAppContext,
) {
    let mut opened = Opened::talking(cx);
    let first = opened.shows_one_in(Mode::Default);
    opened.sends("one");
    let second = opened.shows_one_in(Mode::Auto);
    let two = opened.number(&second);
    opened
        .tells(&first, two, "which port?", true)
        .expect("held");
    opened.sends("two");
    assert_eq!(opened.on_card(&second), None, "the owner's turn runs");
    opened.hears(&second, answered("Done."));
    assert_eq!(opened.on_card(&second).as_deref(), Some("which port?"));
    // Discarded, whoever asked hears so.
    opened.visual.run_until_parked();
    settle();
    let drop = opened.visual.debug_bounds("letter-drop").expect("drawn");
    opened
        .visual
        .simulate_click(drop.center(), Modifiers::default());
    opened.visual.run_until_parked();
    assert_eq!(opened.on_card(&second), None);
    opened.hears(&first, answered("I wait."));
    let letters = opened.letters(&first);
    assert_eq!(letters.len(), 1, "{letters:?}");
    assert!(
        letters[0].2.contains("set the request aside"),
        "{letters:?}"
    );
}

#[gpui_kit::test]
fn a_message_that_waits_leaves_the_owner_on_the_page_they_look_at(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let id = opened.shows_one_in(Mode::Auto);
    opened
        .view
        .update(opened.visual, |view, _| view.page = PageKind::Settings);
    let letter = glut_app::tell::wrapped_marked(7, "hello", glut_app::tell::Mark::Plain);
    opened.view.update(opened.visual, |view, cx| {
        view.with_team(cx, |_, agents, _| agents[0].hold(letter, Why::Open));
    });
    let page = opened.view.read_with(opened.visual, |view, _| view.page);
    assert_eq!(page, PageKind::Settings);
    assert_eq!(opened.on_card(&id).as_deref(), Some("hello"));
}

#[gpui_kit::test]
fn a_file_another_session_changed_is_told_to_the_one_that_changes_it(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let first = opened.shows_one_in(Mode::AcceptEdits);
    opened.sends("one");
    let second = opened.shows_one_in(Mode::AcceptEdits);
    opened.sends("two");
    for id in [&first, &second] {
        let call = Event::ToolCall {
            turn: 1,
            id: "c1".into(),
            name: "edit_file".into(),
            arguments: r#"{"path":"src/a.rs"}"#.into(),
        };
        opened.hears(id, Report::Event(call));
        let done = Event::ToolResult {
            turn: 1,
            id: "c1".into(),
            name: "edit_file".into(),
            ok: true,
            output: String::new(),
            truncated: false,
        };
        opened.hears(id, Report::Event(done));
        let new = opened.of(id, |live| live.seat.mail.files.has_new());
        assert!(!new, "looked at with the others at once");
        let changed = opened.of(id, |live| live.seat.mail.files.lately().count());
        assert_eq!(changed, 1);
    }
    // The owner reads it in their own words, by the name they know the other one by.
    let said = opened.view.read_with(opened.visual, |view, _| {
        let mut said = view.said.all();
        let overlap = said.find(|word| word.kind == NoteKind::Overlap);
        overlap.map(|word| word.text.clone())
    });
    let said = said.expect("noted");
    assert!(said.contains("src/a.rs") && said.contains("one"), "{said}");
    assert!(!said.contains("pane"), "{said}");
}

#[gpui_kit::test]
fn a_helper_stands_behind_the_window_answers_its_lead_and_goes_with_its_work(
    cx: &mut TestAppContext,
) {
    let mut opened = Opened::talking(cx);
    let lead = opened.shows_one_in(Mode::AcceptEdits);
    opened.sends("write it all");
    let asked = queued("docs", None, false, 0).asked;
    let granted = Granted {
        label: "touch *".into(),
        rules: vec!["Bash(touch:*)".into()],
    };
    // As the window makes one, without a provider behind it.
    let making = opened.view.update(opened.visual, |view, cx| {
        let seat = view.live_of(&lead).expect("it runs").seat.id;
        view.coming = Some(queued("another", None, false, seat));
        let (reply, mut said) = oneshot::channel();
        let asked = vec![asked];
        assert!(
            view.heard(&lead, Report::Helpers { asked, reply }, cx)
                .is_none()
        );
        let said = said.try_recv().expect("answered").expect("started");
        assert!(said.starts_with("starting docs"), "{said}");
        assert!(view.team.needs(seat), "its lead stays");
        let lead = view.live_of(&lead).expect("it runs");
        lead.kept.budget = Some(Budget::Tokens(500_000));
        lead.kept.used_tokens = Some(120_000);
        let gate = lead.parts.tools.gate().expect("a gate");
        gate.hand_on(std::slice::from_ref(&granted));
        view.with_team(cx, |team, agents, _| {
            team.next_helper(agents, &Servers::Owner).expect("queued")
        })
    });
    let (launch, building) = making.make().map_err(|(_, reason)| reason).expect("made");
    assert_eq!(launch.gate.mode, Some(Mode::AcceptEdits), "its lead's");
    // As the owner's own word there too: a message from an agent without it waits for them.
    assert_eq!(launch.granted, [granted]);
    assert!(launch.gate.allow.is_empty());
    opened.view.update(opened.visual, |view, cx| {
        let (reports, inbox) = mpsc::unbounded_channel();
        let inbox: Inbox = Arc::new(tokio::sync::Mutex::new(inbox));
        let made = Ok((session::for_tests(), building));
        view.helper_made(Some(made), reports, inbox, cx);
    });
    let behind = opened.behind();
    assert_eq!(behind.len(), 1);
    assert_eq!(behind[0].0, "docs · write the docs");
    let helper = opened
        .view
        .read_with(opened.visual, |view, _| view.behind[0].live.kept.id.clone());
    assert_eq!(opened.letters(&helper)[0].1, Kind::Request);
    let budget = opened.of(&helper, |live| live.kept.budget);
    assert_eq!(
        budget,
        Some(Budget::Tokens(380_000)),
        "what its lead has left"
    );
    let leads = |live: &mut Live| live.parts.pane_link.may_lead();
    assert!(opened.of(&lead, leads));
    assert!(!opened.of(&helper, leads), "a helper leads no one");
    opened.hears(&helper, answered("Docs written."));
    opened.hears(&lead, answered("I wait."));
    let letters = opened.letters(&lead);
    assert_eq!(letters[0].0, "docs");
    assert!(letters[0].2.contains("Docs written."), "{letters:?}");
    // Its lead gone it is nobody's: both end, asked first.
    opened.ask_window(Asked::Delete(vec![lead.clone()]));
    assert_eq!(
        opened.behind().len(),
        1,
        "not deleted with a helper of its own"
    );
    let goes = opened
        .view
        .read_with(opened.visual, |view, cx| view.goes(&lead, cx));
    assert!(goes.helpers && !goes.copy);
    opened.sends("/close");
    settle();
    opened.enter();
    assert!(!opened.runs(&helper) && !opened.runs(&lead));
}

#[gpui_kit::test]
fn the_owner_has_a_session_pass_something_on(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.sends("/send look at a.rs");
    assert_eq!(opened.told(), t().send_alone);
    opened.writes("");
    let first = opened.shows_one_in(Mode::AcceptEdits);
    opened.sends("fix the test");
    let second = opened.shows_one_in(Mode::Plan);
    let (one, two) = (opened.number(&first), opened.number(&second));
    // To the only other one no name is needed, and it waits there for the turn under way.
    opened.sends("/send the parser is mine");
    assert_eq!(
        opened.told(),
        fill(t().sent_later, &[("name", &"fix the test")])
    );
    let waits = opened.of(&first, |live| live.waiting[0].words.clone());
    assert_eq!(waits, format!("From pane {two}: the parser is mine"));
    opened.hears(&first, answered("done"));
    let letter = ("New session".to_owned(), Kind::Owner);
    let letters = opened.letters(&first);
    assert_eq!((letters[0].0.clone(), letters[0].1), letter);
    assert_eq!(letters[0].2, "the parser is mine");
    // The plan goes to be built, and says where.
    opened.sends(&format!("/send {one} plan"));
    assert_eq!(opened.told(), t().send_no_plan);
    opened.writes("");
    opened.of(&second, |live| {
        live.plan = Plan::of_call(r#"{"plan":"1. change a.rs"}"#);
    });
    opened.hears(&first, answered("done"));
    opened.sends(&format!("/send {one} plan"));
    assert_eq!(
        opened.told(),
        fill(t().sent_now, &[("name", &"fix the test")])
    );
    let state = opened.of(&second, |live| {
        live.plan.as_ref().map(|plan| plan.state.clone())
    });
    assert_eq!(state, Some(plan::State::Handed(one)));
    let letters = opened.letters(&first);
    assert_eq!(letters[1].1, Kind::Plan);
    assert!(letters[1].2.contains("change a.rs"), "{letters:?}");
}

#[gpui_kit::test]
fn with_several_the_owner_picks_whom_it_goes_to(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let first = opened.shows_one_in(Mode::AcceptEdits);
    opened.sends("one");
    opened.shows_one_in(Mode::AcceptEdits);
    opened.sends("two");
    opened.shows_one_in(Mode::AcceptEdits);
    let one = opened.number(&first);
    opened.sends("/send look at a.rs");
    assert_eq!(opened.told(), t().send_which);
    assert_eq!(opened.typed(), "/send look at a.rs", "nothing is lost");
    let picks = opened.live(|live| {
        let mut lists = live.talk.said.iter().filter_map(|said| match said {
            Said::List(list) => Some(list.clone()),
            _ => None,
        });
        lists.next().expect("listed").parts[0].entries.clone()
    });
    assert_eq!(picks.len(), 2);
    let writes = Does::Writes(format!("/send {one} look at a.rs"));
    assert!(picks.iter().any(|pick| pick.does == writes), "{picks:?}");
}

#[gpui_kit::test]
fn a_session_plays_a_role_and_shows_it(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.shows_one_in(Mode::AcceptEdits);
    opened.sends("/role nobody-of-that-name");
    let role = |opened: &mut Opened<'_>| opened.live(|live| live.seat.role.clone());
    assert_eq!(role(&mut opened), None);
    opened.writes("");
    opened.sends("/role reviewer");
    assert_eq!(
        role(&mut opened).as_deref(),
        Some("reviewer"),
        "{}",
        opened.told()
    );
    let shown = opened.view.update(opened.visual, |view, cx| {
        view.pill(cx).and_then(|pill| pill.role)
    });
    assert_eq!(shown.as_deref(), Some("reviewer"));
    opened.sends("/role none");
    assert_eq!(role(&mut opened), None);
}

#[gpui_kit::test]
fn the_agents_tab_names_who_works_beside_and_what_they_said(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let first = opened.shows_one_in(Mode::AcceptEdits);
    opened.sends("fix the test");
    let second = opened.shows_one_in(Mode::AcceptEdits);
    let (one, two) = (opened.number(&first), opened.number(&second));
    opened
        .tells(&first, two, "the parser is mine", false)
        .expect("sent");
    let (here, said) = opened.view.read_with(opened.visual, |view, cx| {
        let said = view.said.all();
        let said = said.map(|word| (word.from.clone(), word.to.clone(), word.text.clone()));
        let crew = view.crew(cx);
        assert!(crew.elsewhere.is_empty());
        let here = crew.here.iter().filter_map(|one| match &one.at {
            Who::Mate(mate) => Some(mate.clone()),
            Who::Agent(_) => None,
        });
        (here.collect::<Vec<_>>(), said.collect::<Vec<_>>())
    });
    assert_eq!(here.len(), 2, "{here:?}");
    let other = here.iter().find(|mate| !mate.you).expect("the other");
    assert_eq!(other.at, At::Session(first));
    assert_eq!(other.name, format!("{one} · fix the test"));
    assert_eq!(other.address, one.to_string());
    let (from, to, text) = &said[0];
    assert_eq!(
        (from.as_str(), text.as_str()),
        ("fix the test", "the parser is mine")
    );
    assert_ne!(to, &format!("pane {two}"), "called as the owner knows it");
}

/// A session that leads in a repository of its own, in the role `narrow` only it knows.
struct Leads {
    folder: std::path::PathBuf,
    id: String,
    seat: u64,
}

impl Drop for Leads {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.folder.parent().expect("a scratch folder"));
    }
}

impl Leads {
    fn of(name: &str, opened: &mut Opened<'_>) -> Self {
        let (home, folder) = testing::repo(name);
        std::fs::create_dir_all(&home).expect("a home");
        let mut lead = live_in(Mode::AcceptEdits);
        let parts = lead.parts_alone();
        parts.home = home;
        parts.config.cwd = folder.clone();
        let raw = "---\nname: narrow\ndescription: d\ntools: read_file, tell\n---\nOnly look.";
        let narrow = glut::agents::Agent::parse("narrow", raw).expect("a role");
        parts.config.agents = Arc::new(Catalog::of(vec![narrow]));
        lead.play(Some("narrow")).expect("it knows the role");
        let (id, seat) = (lead.kept.id.clone(), lead.seat.id);
        opened.view.update(opened.visual, |view, cx| {
            view.leave(Stage::Talking(Box::new(lead)), cx);
            view.sync_team(cx);
        });
        Self { folder, id, seat }
    }

    /// A helper of it called `docs`, made as the window makes one but for its session.
    fn makes(&self, copy: bool, opened: &mut Opened<'_>) -> Building {
        let making = opened.view.update(opened.visual, |view, cx| {
            let asked = queued("docs", Some("narrow"), copy, self.seat);
            view.coming = Some(asked.clone());
            view.team.queue.push_back(asked);
            view.with_team(cx, |team, agents, _| {
                team.next_helper(agents, &Servers::Owner).expect("queued")
            })
        });
        let made = making.make().map_err(|(_, reason)| reason);
        made.expect("made").1
    }
}

impl Opened<'_> {
    /// The session of `building` is there: `parts` with a gate or without one.
    fn helped(&mut self, building: Building, gated: bool) {
        let (mut parts, engine) = session::for_tests();
        if gated {
            let gate = Gate::new(RuleSet::default(), Mode::AcceptEdits, Arc::new(No));
            parts.tools.set_gate(Arc::new(gate));
        }
        self.view.update(self.visual, |view, cx| {
            let (reports, inbox) = mpsc::unbounded_channel();
            let inbox: Inbox = Arc::new(tokio::sync::Mutex::new(inbox));
            view.helper_made(Some(Ok(((parts, engine), building))), reports, inbox, cx);
        });
        self.visual.run_until_parked();
    }
}

#[gpui_kit::test]
fn a_helper_in_a_copy_plays_its_leads_role_though_the_copy_knows_none(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let lead = Leads::of("window-helper-role", &mut opened);
    let building = lead.makes(true, &mut opened);
    let place = building.copy.as_ref().expect("a copy").tree.place.clone();
    opened.helped(building, true);
    let rules = |live: &mut Live| live.parts.tools.gate().and_then(|gate| gate.role_rules());
    let theirs = opened.of(&lead.id, rules);
    assert!(theirs.is_some(), "its lead is narrowed");
    let helper = opened.view.read_with(opened.visual, |view, _| {
        let helper = view.behind.iter().find(|one| one.live.seat.tree.is_some());
        helper.expect("it stands").live.kept.id.clone()
    });
    assert_eq!(opened.of(&helper, rules), theirs);
    let role = opened.of(&helper, |live| live.seat.role.clone());
    assert_eq!(role.as_deref(), Some("narrow"));
    // Another one by its name finds the place taken, as after a Glut that ended all at once.
    let mut second = lead.makes(true, &mut opened);
    let other = second.copy.as_ref().expect("a copy").tree.place.clone();
    assert_ne!(other, place);
    second.drop_copy();
}

#[gpui_kit::test]
fn a_helper_no_role_can_narrow_does_not_start_and_its_lead_hears_so(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let lead = Leads::of("window-helper-unbound", &mut opened);
    let building = lead.makes(true, &mut opened);
    let place = building.copy.as_ref().expect("a copy").tree.place.clone();
    let before = opened.behind().len();
    opened.helped(building, false);
    assert_eq!(opened.behind().len(), before);
    let letters = opened.letters(&lead.id);
    assert!(
        letters[0].2.contains("helper docs could not start"),
        "{letters:?}"
    );
    for _ in 0..LOOKS {
        if !place.exists() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("its copy stays");
}

#[gpui_kit::test]
fn a_helper_that_holds_the_owners_words_is_not_closed_by_its_lead(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let lead = Leads::of("window-helper-words", &mut opened);
    let building = lead.makes(false, &mut opened);
    opened.helped(building, true);
    let helper = opened.view.read_with(opened.visual, |view, _| {
        let docs = |one: &&super::behind::Behind| one.live.seat.name.as_deref() == Some("docs");
        let helper = view.behind.iter().find(docs);
        helper.expect("it stands").live.kept.id.clone()
    });
    // The owner stopped it, and wrote on: their words wait for them.
    opened.of(&helper, |live| {
        live.wait("not the readme".into(), Vec::new())
    });
    opened.ends_of(&helper, FinishReason::Cancelled);
    let closes = |opened: &mut Opened<'_>| {
        let (reply, mut said) = oneshot::channel();
        let take = Report::TakeWork {
            helper: "docs".into(),
            close: true,
            now: None,
            start: None,
            reply,
        };
        opened.hears(&lead.id, take);
        for _ in 0..LOOKS {
            if let Ok(said) = said.try_recv() {
                opened.visual.run_until_parked();
                return said;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            opened.visual.executor().advance_clock(super::ENDING_LOOK);
            opened.visual.run_until_parked();
        }
        panic!("no word on it");
    };
    let said = closes(&mut opened);
    assert!(said.is_err_and(|why| why.contains("words waiting")));
    assert!(opened.runs(&helper));
    opened.of(&helper, |live| live.waiting.clear());
    let said = closes(&mut opened);
    assert!(said.is_ok(), "{said:?}");
    assert!(!opened.runs(&helper));
}

#[gpui_kit::test]
fn a_long_message_is_read_with_the_keys_while_the_empty_field_has_them(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let id = opened.shown();
    let text = "The parser is mine, and this is why.\n\n".repeat(60);
    let letter = glut_app::tell::wrapped(2, &text);
    opened.view.update(opened.visual, |view, cx| {
        view.with_team(cx, |_, agents, _| agents[0].hold(letter, Why::Open));
        cx.notify();
    });
    opened.visual.run_until_parked();
    settle();
    assert!(opened.on_card(&id).is_some());
    let done = |opened: &mut Opened<'_>| {
        opened
            .view
            .read_with(opened.visual, |view, _| view.reading.done())
    };
    assert!(!done(&mut opened), "longer than the window");
    // Beside words in it the keys are the field's.
    opened.writes("wait");
    for _ in 0..50 {
        opened.strikes("pagedown");
    }
    assert!(!done(&mut opened));
    opened.writes("");
    opened.read_the_card();
    settle();
    opened.enter();
    assert!(opened.on_card(&id).is_none(), "let in");
}
