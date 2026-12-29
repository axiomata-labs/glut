//! The owner's team in the window: chosen in its dialog, begun on its task, seen over the field, and ended.

use std::sync::Arc;

use glut::permissions::Mode;
use glut::planning::TeamPlan;
use glut_app::helpers;
use glut_app::host::Servers;
use glut_app::prefs::Prefs;
use glut_app::squad::line::Came;
use glut_app::squad::{Choice, Critic, Part, Row as Line, Runs, Way};
use glut_app::team::Queued;
use glut_app::tr;
use gpui_kit::TestAppContext;
use tokio::sync::mpsc;

use super::Stage;
use super::card_tests::{Opened, settle};
use super::commands::Question;
use super::team_tests::live_in;
use crate::live::Inbox;
use crate::supply::Target;

/// No session: it holds the place of the one being made, so that no member is made by the window itself.
fn nobody() -> Queued {
    Queued {
        lead: 0,
        asked: helpers::Asked {
            name: "nobody".into(),
            role: None,
            model: None,
            provider: None,
            copy: false,
            task: String::new(),
        },
        request: None,
        sits: None,
    }
}

impl Opened<'_> {
    /// A session shown that may lead a team; its id.
    fn leads(&mut self) -> String {
        let one = live_in(Mode::AcceptEdits);
        let id = one.kept.id.clone();
        self.view.update(self.visual, |view, cx| {
            view.leave(Stage::Talking(Box::new(one)), cx);
            view.coming = Some(nobody());
            view.sync_team(cx);
            cx.notify();
        });
        self.visual.run_until_parked();
        id
    }

    fn turns(&mut self, row: Line) {
        self.view.update(self.visual, |view, cx| {
            view.turn_team(|choice| choice.turns(row), cx);
        });
        self.visual.run_until_parked();
    }

    /// The dialog's yes, once it stood.
    fn says_yes(&mut self) {
        settle();
        self.enter();
    }

    /// Every member asked for stands, on no model a test could reach.
    fn seats(&mut self) {
        loop {
            let making = self.view.update(self.visual, |view, cx| {
                view.with_team(cx, |team, agents, _| {
                    team.next_helper(agents, &Servers::Owner)
                })
            });
            let Some(making) = making else { return };
            let (_, building) = making.make().map_err(|(_, reason)| reason).expect("made");
            self.view.update(self.visual, |view, cx| {
                let (parts, engine) = {
                    let live = live_in(Mode::AcceptEdits);
                    (live.parts, live.engine)
                };
                let parts = Arc::into_inner(parts).expect("its own");
                let (reports, inbox) = mpsc::unbounded_channel();
                let inbox: Inbox = Arc::new(tokio::sync::Mutex::new(inbox));
                // The next one asked for is made here too.
                let queue = std::mem::take(&mut view.team.queue);
                view.helper_made(Some(Ok(((parts, engine), building))), reports, inbox, cx);
                view.coming = Some(nobody());
                view.team.queue.extend(queue);
            });
            self.visual.run_until_parked();
        }
    }

    /// The session of the member called `name`.
    fn member(&mut self, name: &str) -> String {
        self.view.read_with(self.visual, |view, _| {
            let mut lives = view.each_live();
            let live = lives.find(|live| live.seat.name.as_deref() == Some(name));
            live.expect("it stands").kept.id.clone()
        })
    }

    /// Whether the dialog asks before a team ends.
    fn asks_to_end(&mut self) -> bool {
        self.view.read_with(self.visual, |view, _| {
            matches!(view.asking, Some(Question::EndsTeam(_)))
        })
    }

    /// A free team stands, its lead shown; the lead's id.
    fn free_team(&mut self) -> String {
        let lead = self.leads();
        self.sends("/team");
        self.turns(Line::Way);
        self.says_yes();
        self.seats();
        assert_eq!(self.behind().len(), 3);
        // Called what they are in the list of sessions, for nobody asked them anything yet.
        let called = self.view.read_with(self.visual, |view, _| {
            let members = view.each_live().filter(|live| live.seat.name.is_some());
            let called: Vec<String> = members.map(|live| live.kept.title.clone()).collect();
            called
        });
        for part in [Part::Builder(0), Part::Reviewer, Part::Critic] {
            assert!(called.contains(&part.shown()), "{called:?}");
        }
        lead
    }

    /// The field, with `words` written into it.
    fn begins(&mut self, words: &str) {
        self.visual.simulate_input(words);
        self.visual.run_until_parked();
    }
}

#[gpui_kit::test]
fn the_dialog_keeps_each_turn_and_starts_a_free_team_on_its_task(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let lead = opened.leads();
    opened.sends("/team tidy the docs");
    assert_eq!(opened.doing(), "team");
    opened.turns(Line::Way);
    opened.turns(Line::Critic);
    // A model picked, the owner is back in the dialog.
    opened.view.update(opened.visual, |view, cx| {
        view.choose_model_for(Target::Part(Part::Reviewer), cx);
    });
    opened.visual.run_until_parked();
    assert!(opened.doing().starts_with("models"), "{}", opened.doing());
    opened.view.update(opened.visual, |view, cx| {
        view.take_part_model(Part::Reviewer, ("p".into(), "big".into()), cx);
        view.drop_supply(cx);
    });
    assert_eq!(opened.doing(), "team");
    let kept = opened.view.read_with(opened.visual, |view, _| {
        Prefs::load(&view.home).team.expect("kept")
    });
    let on = Some(Runs {
        provider: "p".into(),
        model: "big".into(),
    });
    assert_eq!(
        (kept.way, kept.critic, kept.reviewer_on),
        (Way::Free, Critic::Never, on)
    );
    // No member of this test's runs on a model there is.
    opened.view.update(opened.visual, |view, cx| {
        view.turn_team(|choice| choice.set_runs(Part::Reviewer, None), cx);
    });
    opened.says_yes();
    assert_eq!(opened.doing(), "nothing");
    assert!(opened.told().contains(tr!(squad_task_waits)));
    assert!(!opened.live(|live| live.busy()));
    opened.seats();
    assert!(
        opened.live(|live| live.busy()),
        "the task began once everybody was here"
    );
    // The others stand over the field, and a press on one opens it; the lead stands there then.
    let reviewer = opened.member("reviewer");
    opened.clicks("team-reviewer");
    assert_eq!(opened.shown(), reviewer);
    opened.clicks("team-lead");
    assert_eq!(opened.shown(), lead);
}

#[gpui_kit::test]
fn a_team_with_something_to_lose_ends_on_a_yes_and_what_was_written_there_is_kept(
    cx: &mut TestAppContext,
) {
    let mut opened = Opened::talking(cx);
    opened.leads();
    opened.sends("/team stop");
    assert!(opened.told().contains("/team"), "{}", opened.told());
    opened.writes("");
    let lead = opened.free_team();
    let member = opened.member("builder");
    opened.of(&member, |live| {
        live.wait("look at a.rs, too".into(), Vec::new());
    });
    assert_eq!(opened.shown(), lead);
    opened.sends("/team stop");
    assert!(opened.asks_to_end());
    opened.visual.simulate_keystrokes("escape");
    // A press right after it came answers nothing.
    assert!(opened.asks_to_end());
    settle();
    opened.visual.simulate_keystrokes("escape");
    assert!(!opened.asks_to_end());
    assert_eq!(opened.behind().len(), 3, "it stays");
    opened.sends("/team stop");
    opened.says_yes();
    assert_eq!(opened.told(), tr!(squad_ended));
    assert_eq!(opened.behind().len(), 0);
    assert_eq!(opened.typed(), "look at a.rs, too");
    opened.sends("/team take");
    assert!(opened.told().contains("/team"), "{}", opened.told());
}

#[gpui_kit::test]
fn the_window_goes_to_the_lead_where_a_member_goes_under_it(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let lead = opened.free_team();
    let member = opened.member("critic");
    opened.brings(&member);
    opened.writes("");
    opened.begins("and b.rs");
    // No team starts in an agent's session: the dialog says so, and stays.
    opened.view.update(opened.visual, |view, cx| {
        view.team_command("", cx).expect("a dialog");
    });
    opened.visual.run_until_parked();
    opened.says_yes();
    assert_eq!(opened.doing(), "team");
    opened.view.update(opened.visual, |view, cx| {
        let fault = view
            .teaming
            .as_ref()
            .and_then(|teaming| teaming.fault.clone());
        assert!(fault.is_some_and(|fault| fault.contains(tr!(squad_not_here))));
        view.drop_supply(cx);
        let seat = view.live_of(&lead).expect("it leads").seat.id;
        view.end_team(seat, cx);
    });
    opened.visual.run_until_parked();
    assert_eq!(opened.shown(), lead);
    assert_eq!(opened.typed(), "and b.rs");
    assert!(!opened.runs(&member));
}

#[gpui_kit::test]
fn a_waiting_teams_word_is_taken_once_its_keys_stood(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.leads();
    let plan = TeamPlan {
        plan: "p".into(),
        ..TeamPlan::default()
    };
    opened.view.update(opened.visual, |view, cx| {
        let lead = view.live().expect("shown").seat.id;
        let choice = Choice {
            critic: Critic::Never,
            ..Choice::default()
        };
        let came = [
            Came::Plan(Box::new(plan)),
            Came::Approved,
            Came::Ready(Err("no room".into())),
        ];
        view.team.poses_squad(lead, choice, [], came);
        cx.notify();
    });
    opened.visual.run_until_parked();
    let stands = |opened: &mut Opened<'_>| {
        opened.view.read_with(opened.visual, |view, _| {
            let Stage::Talking(live) = &view.stage else {
                return false;
            };
            let squad = view.team.squad_of(live.seat.id);
            squad
                .and_then(|squad| squad.line())
                .is_some_and(|line| line.stands())
        })
    };
    assert!(stands(&mut opened));
    // Its members never came: their cards say so, and are no keys.
    assert!(opened.visual.debug_bounds("team-builder-0").is_none());
    // With nothing built there is nothing to bring over.
    assert!(opened.visual.debug_bounds("team-take").is_none());
    assert!(opened.visual.debug_bounds("team-again").is_some());
    opened.clicks("team-drop");
    assert!(stands(&mut opened), "too soon after it stood there");
    settle();
    opened.clicks("team-drop");
    assert!(!stands(&mut opened));
}

#[gpui_kit::test]
fn a_session_in_no_team_shows_none(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    opened.leads();
    assert!(opened.visual.debug_bounds("team").is_none());
    opened.sends("/team take");
    assert_eq!(opened.told().to_lowercase(), tr!(squad_none).to_lowercase());
}
