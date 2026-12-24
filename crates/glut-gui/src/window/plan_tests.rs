//! The plans' page in a real window of GPUI's: a plan made, changed, run, let and deleted, and what is said of its
//! runs. Nothing of the system's is asked: the plans lie in a throwaway home and nothing starts them.

use std::path::PathBuf;
use std::sync::Mutex;

use chrono::{Duration, Utc};
use glut::Mode;
use glut_app::schedule::{self, Allows, News, Outcome, Plan, Record, Refusal, Schedules, When};
use gpui_kit::{Focusable as _, TestAppContext};

use super::PageKind;
use super::card_tests::{Opened, scratch, settle};
use super::commands::Question;
use super::plans::{Idea, runs_told};
use crate::plans::Field;

/// The plans the window had run, of every test.
static RUN: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn record(outcome: Outcome) -> Record {
    let started = Utc::now() - Duration::hours(1);
    Record {
        started,
        ended: started + Duration::seconds(130),
        by_hand: false,
        outcome,
        cost: Some(0.1),
        said: "done".into(),
        session: None,
        refused: Vec::new(),
        refusals: Vec::new(),
        unpriced: false,
    }
}

impl<'a> Opened<'a> {
    /// A window on the plans' page, `plans` kept in its home.
    fn planning(name: &str, plans: &[&str], cx: &'a mut TestAppContext) -> Self {
        let home = scratch(name);
        std::fs::remove_dir_all(&home).expect("nothing left of an earlier run");
        let folder = home.join("app");
        std::fs::create_dir_all(&folder).expect("a folder");
        let mut schedules = Schedules::default();
        for name in plans {
            let mut plan = schedule::sample(name);
            plan.folder.clone_from(&folder);
            schedules.put(plan);
        }
        schedules.save(&home).expect("kept");
        let opened = Self::with(home, cx);
        opened.view.update(opened.visual, |view, cx| {
            view.starts.now = |name| {
                RUN.lock().expect("no test failed").push(name.to_owned());
                Ok(())
            };
            view.turn_to(PageKind::Plans, cx);
        });
        opened.visual.run_until_parked();
        opened
    }

    pub(super) fn home_of(&mut self) -> PathBuf {
        self.view
            .read_with(self.visual, |view, _| view.home.clone())
    }

    fn plan_kept(&mut self, name: &str) -> Option<Plan> {
        let home = self.home_of();
        let kept = Schedules::load(&home).expect("they can be read");
        kept.get(name).cloned()
    }

    /// The name of the plan the page shows.
    fn plan_shown(&mut self) -> Option<String> {
        self.view.read_with(self.visual, |view, _| {
            view.plans.shown().map(|listed| listed.plan.name)
        })
    }

    /// Writes `task` as the form's, as its owner types it.
    fn writes_task(&mut self, task: &str) {
        self.view.update_in(self.visual, |view, window, cx| {
            let field = &view.plans.form().expect("a form").inputs.task;
            field.focus_handle(cx).focus(window, cx);
            field.clone().update(cx, |field, cx| {
                field.set_value("", window, cx);
                field.insert(task.to_owned(), window, cx);
            });
        });
        self.visual.run_until_parked();
    }

    /// What stands in the form's field for the name.
    fn plan_named(&mut self) -> String {
        self.view.read_with(self.visual, |view, cx| {
            let form = view.plans.form().expect("a form");
            form.inputs.name.read(cx).value().to_string()
        })
    }

    fn form_fault(&mut self) -> Option<Field> {
        self.view.read_with(self.visual, |view, _| {
            view.plans.form()?.fault.as_ref().map(|(at, _)| *at)
        })
    }

    fn has_plan_form(&mut self) -> bool {
        self.view
            .read_with(self.visual, |view, _| view.plans.form().is_some())
    }

    fn takes_model(&mut self) {
        self.view.update(self.visual, |view, cx| {
            view.take_plan_model(("local".into(), "qwen".into()), cx);
        });
        self.visual.run_until_parked();
    }

    /// The plans are read anew now, not at their next turn.
    fn reads_plans(&mut self) {
        self.view
            .update(self.visual, |view, cx| view.watch_plans(cx));
        self.visual.run_until_parked();
    }
}

/// The keys that save a form.
const SAVES: &str = if cfg!(target_os = "macos") {
    "cmd-enter"
} else {
    "ctrl-enter"
};

#[gpui_kit::test]
fn a_plan_is_made_in_a_form_and_named_by_its_task(cx: &mut TestAppContext) {
    let mut opened = Opened::planning("plan-new", &["tests"], cx);
    let folder = opened.home_of().join("app");
    opened.view.update(opened.visual, |view, cx| {
        view.project = Some(folder.clone());
        view.new_plan(None, cx);
    });
    opened.visual.run_until_parked();
    opened.strikes(SAVES);
    assert_eq!(opened.form_fault(), Some(Field::Task), "nothing to do yet");
    opened.writes_task("Tests");
    assert_eq!(opened.plan_named(), "tests-2", "one is called so already");
    opened.writes_task("Check every link in the docs");
    assert_eq!(opened.plan_named(), "check-every-link-in");
    settle();
    opened.strikes(SAVES);
    assert_eq!(opened.form_fault(), Some(Field::Model));
    opened.takes_model();
    assert_eq!(opened.form_fault(), None, "it was put right");
    settle();
    opened.strikes(SAVES);
    let plan = opened
        .plan_kept("check-every-link-in")
        .expect("it was kept");
    assert_eq!(plan.task, "Check every link in the docs");
    assert_eq!(plan.folder, folder);
    assert_eq!(
        (plan.provider.as_str(), plan.model.as_str()),
        ("local", "qwen")
    );
    assert_eq!(
        plan.mode,
        Mode::Default,
        "the narrowest that does something"
    );
    assert!(!opened.has_plan_form());
    assert_eq!(opened.plan_shown().as_deref(), Some("check-every-link-in"));
}

#[gpui_kit::test]
fn a_name_the_owner_wrote_stays_and_none_is_taken_twice(cx: &mut TestAppContext) {
    let mut opened = Opened::planning("plan-name", &["tests"], cx);
    let folder = opened.home_of().join("app");
    opened.view.update(opened.visual, |view, cx| {
        view.project = Some(folder);
        view.new_plan(Some(Idea::Night), cx);
    });
    opened.visual.run_until_parked();
    assert!(!opened.plan_named().is_empty(), "an idea has a task");
    opened.view.update_in(opened.visual, |view, window, cx| {
        let field = view.plans.form().expect("a form").inputs.name.clone();
        field.update(cx, |field, cx| {
            field.set_value("", window, cx);
            field.insert("tests", window, cx);
        });
    });
    opened.visual.run_until_parked();
    opened.writes_task("Something else");
    assert_eq!(opened.plan_named(), "tests", "the owner's own");
    opened.takes_model();
    opened
        .view
        .update(opened.visual, |view, cx| view.keep_plan(cx));
    opened.visual.run_until_parked();
    assert_eq!(opened.form_fault(), Some(Field::Name));
    let kept = opened.plan_kept("tests").expect("the one there was");
    assert_eq!(kept.task, "run the tests", "not written over");
}

#[gpui_kit::test]
fn a_plan_is_changed_and_a_paused_one_stays_paused(cx: &mut TestAppContext) {
    let mut opened = Opened::planning("plan-change", &["links", "tests"], cx);
    assert_eq!(opened.plan_shown().as_deref(), Some("links"));
    opened
        .view
        .update(opened.visual, |view, cx| view.hold_plan("tests", true, cx));
    opened.visual.run_until_parked();
    assert!(opened.plan_kept("tests").expect("it is there").paused);
    opened
        .view
        .update(opened.visual, |view, cx| view.change_plan("tests", cx));
    opened.visual.run_until_parked();
    opened.writes_task("run the tests twice");
    // Another plan is looked at meanwhile: what was written waits.
    opened.view.update(opened.visual, |view, cx| {
        view.plans.show("links");
        cx.notify();
    });
    opened.visual.run_until_parked();
    assert!(!opened.has_plan_form());
    opened.view.update(opened.visual, |view, cx| {
        view.plans.show("tests");
        view.keep_plan(cx);
    });
    opened.visual.run_until_parked();
    let plan = opened.plan_kept("tests").expect("it is there");
    assert_eq!(plan.task, "run the tests twice");
    assert!(plan.paused, "held by its owner until they say otherwise");
    assert_eq!(plan.when, When::Every { minutes: 60 });
}

#[gpui_kit::test]
fn escape_leaves_a_form_only_where_nothing_was_written(cx: &mut TestAppContext) {
    let mut opened = Opened::planning("plan-escape", &["tests"], cx);
    let begins = |opened: &mut Opened| {
        opened
            .view
            .update(opened.visual, |view, cx| view.change_plan("tests", cx));
        opened.visual.run_until_parked();
        assert!(opened.has_plan_form());
    };
    begins(&mut opened);
    opened.visual.simulate_keystrokes("escape");
    opened.visual.run_until_parked();
    assert!(!opened.has_plan_form());
    begins(&mut opened);
    opened.writes_task("something new");
    opened.visual.simulate_keystrokes("escape");
    opened.visual.run_until_parked();
    assert!(opened.has_plan_form(), "what was written stays");
}

#[gpui_kit::test]
fn what_a_run_was_refused_is_let_from_its_record(cx: &mut TestAppContext) {
    let mut opened = Opened::planning("plan-allow", &["tests"], cx);
    let home = opened.home_of();
    let mut refused = record(Outcome::Refused);
    let rule = "Bash(cargo test:*)".to_owned();
    refused.refusals = vec![Refusal {
        asked: "bash: cargo test".into(),
        allows: vec![Allows {
            label: "cargo test *".into(),
            rules: vec![rule.clone()],
        }],
    }];
    schedule::keep_run(&home, "tests", &refused).expect("a record");
    opened.reads_plans();
    let open = opened.view.read_with(opened.visual, |view, _| {
        let listed = view.plans.shown().expect("it is shown");
        view.plans.is_open(&listed, &listed.runs[0])
    });
    assert!(open, "what went wrong is not looked for");
    // Asked first, the rules before the owner; the narrowest unless they go further.
    let wider = "Bash(cargo:*)".to_owned();
    refused.refusals[0].allows.push(Allows {
        label: "cargo *".into(),
        rules: vec![wider.clone()],
    });
    for (reach, key, lets) in [
        (0, "escape", None),
        (0, "enter", Some(&rule)),
        (1, "enter", Some(&wider)),
    ] {
        let refusal = refused.refusals[0].clone();
        opened.view.update(opened.visual, |view, cx| {
            view.ask_allow_in_plan("tests", refusal, cx);
        });
        opened.visual.run_until_parked();
        settle();
        opened
            .view
            .update(opened.visual, |view, cx| view.allow_as_far_as(reach, cx));
        opened.visual.run_until_parked();
        opened.strikes(key);
        let asked = |opened: &mut Opened| {
            opened
                .view
                .read_with(opened.visual, |view, _| view.asking.is_some())
        };
        assert!(asked(&mut opened), "how far it goes was just changed");
        settle();
        opened.strikes(key);
        assert!(!asked(&mut opened), "{reach} {key}");
        let allowed = opened.plan_kept("tests").expect("it is there").allow;
        assert_eq!(allowed.last(), lets, "{key}");
    }
}

#[gpui_kit::test]
fn a_comma_typed_in_a_number_is_its_point(cx: &mut TestAppContext) {
    let opened = Opened::planning("plan-comma", &["tests"], cx);
    opened
        .view
        .update(opened.visual, |view, cx| view.change_plan("tests", cx));
    opened.visual.run_until_parked();
    for (typed, stands, wrong) in [
        ("2,5", "2.5", None),
        ("0,50", "0.50", None),
        ("1,000", "1.000", Some(Field::Usd)),
        ("a", "", Some(Field::Usd)),
        ("２．５", "2.5", None),
    ] {
        opened.view.update_in(opened.visual, |view, window, cx| {
            let field = view.plans.form().expect("a form").inputs.usd.clone();
            field.focus_handle(cx).focus(window, cx);
            field.update(cx, |field, cx| field.set_value("", window, cx));
        });
        opened.visual.run_until_parked();
        opened.visual.simulate_input(typed);
        opened.visual.run_until_parked();
        let (stood, said) = opened.view.read_with(opened.visual, |view, cx| {
            let form = view.plans.form().expect("a form");
            let said = form.read(cx).plan().err().map(|(field, _)| field);
            (form.inputs.usd.read(cx).value().to_string(), said)
        });
        assert_eq!((stood.as_str(), said), (stands, wrong), "{typed}");
    }
}

#[gpui_kit::test]
fn a_form_keeps_what_was_changed_elsewhere_and_outlives_its_plan(cx: &mut TestAppContext) {
    let mut opened = Opened::planning("plan-beside", &["links", "tests"], cx);
    let home = opened.home_of();
    let mut limited = opened.plan_kept("tests").expect("it is there");
    limited.max_tokens = Some(200_000);
    let mut schedules = Schedules::load(&home).expect("they can be read");
    schedules.put(limited);
    schedules.save(&home).expect("kept");
    opened.reads_plans();
    opened
        .view
        .update(opened.visual, |view, cx| view.change_plan("tests", cx));
    opened.visual.run_until_parked();
    let holds = |opened: &mut Opened| {
        opened
            .view
            .read_with(opened.visual, |view, cx| view.plans.holds_words(cx))
    };
    assert!(!holds(&mut opened));
    opened.writes_task("run them twice");
    assert!(holds(&mut opened), "the window asks before it closes");
    let rule = "Bash(gh run view:*)".to_owned();
    glut_app::scheduled::allow(&home, "tests", std::slice::from_ref(&rule)).expect("let");
    opened
        .view
        .update(opened.visual, |view, cx| view.keep_plan(cx));
    opened.visual.run_until_parked();
    let plan = opened.plan_kept("tests").expect("it is there");
    assert_eq!(plan.task, "run them twice");
    assert_eq!((plan.allow, plan.max_tokens), (vec![rule], Some(200_000)));
    assert!(!opened.has_plan_form());
    // Deleted elsewhere while it is being changed: what was written becomes a new one's.
    opened
        .view
        .update(opened.visual, |view, cx| view.change_plan("tests", cx));
    opened.visual.run_until_parked();
    opened.writes_task("run them three times");
    let mut schedules = Schedules::load(&home).expect("they can be read");
    schedules.take("tests");
    schedules.save(&home).expect("kept");
    opened.reads_plans();
    assert!(opened.has_plan_form() && opened.plan_shown().is_none());
    assert_eq!(opened.plan_named(), "tests");
    opened
        .view
        .update(opened.visual, |view, cx| view.keep_plan(cx));
    opened.visual.run_until_parked();
    let again = opened.plan_kept("tests").expect("a new one");
    assert_eq!(again.task, "run them three times");
}

#[gpui_kit::test]
fn a_plan_runs_at_once_and_goes_only_after_a_yes(cx: &mut TestAppContext) {
    let mut opened = Opened::planning("plan-drop", &["dropped"], cx);
    opened
        .view
        .update(opened.visual, |view, cx| view.run_plan("dropped", cx));
    opened.visual.run_until_parked();
    let ran = RUN.lock().expect("no test failed").clone();
    assert!(ran.iter().any(|name| name == "dropped"), "{ran:?}");
    for (key, stays) in [("escape", true), ("enter", false)] {
        opened
            .view
            .update(opened.visual, |view, cx| view.ask_drop_plan("dropped", cx));
        opened.visual.run_until_parked();
        let asks = opened.view.read_with(opened.visual, |view, _| {
            view.asking == Some(Question::DropPlan("dropped".into()))
        });
        assert!(asks);
        settle();
        opened.visual.simulate_keystrokes(key);
        opened.visual.run_until_parked();
        assert_eq!(opened.plan_kept("dropped").is_some(), stays, "{key}");
    }
    assert_eq!(opened.plan_shown(), None);
}

#[gpui_kit::test]
fn a_row_beside_the_plans_leads_to_what_it_names(cx: &mut TestAppContext) {
    let mut opened = Opened::planning("plan-rows", &["links", "tests"], cx);
    for name in ["shelf-row:plan:tests", "shelf-row:plan:links"] {
        opened.clicks(name);
        let shown = opened.plan_shown().expect("a plan");
        assert!(name.ends_with(&shown), "{name} led to {shown}");
    }
}

#[gpui_kit::test]
fn what_is_told_of_runs_leads_to_the_one_to_look_at(cx: &mut TestAppContext) {
    let run = |name: &str, outcome| (name.to_owned(), record(outcome));
    let few = runs_told(&News::Ended(vec![
        run("links", Outcome::Answered),
        run("tests", Outcome::Failed),
    ]));
    let of: Vec<_> = few
        .iter()
        .map(|told| (told.name.as_str(), told.grave))
        .collect();
    assert_eq!(of, [("links", false), ("tests", true)]);
    let many = ["a", "b", "c", "d"].map(|name| {
        let failed = name == "b";
        run(
            name,
            if failed {
                Outcome::Failed
            } else {
                Outcome::Answered
            },
        )
    });
    let many = runs_told(&News::Ended(many.to_vec()));
    assert_eq!(many.len(), 1, "one word for many");
    assert!(many[0].grave && many[0].name == "b", "{many:?}");
    let since = runs_told(&News::Since(vec![
        ("links".into(), 2, Outcome::Answered),
        ("tests".into(), 1, Outcome::Refused),
    ]));
    assert!(
        since[0].said.contains("links") && since[0].name == "tests",
        "{since:?}"
    );
    assert!(runs_told(&News::Since(Vec::new())).is_empty());
    // Its key goes to the plan, from wherever the owner is.
    let mut opened = Opened::planning("plan-news", &["links", "tests"], cx);
    opened.view.update(opened.visual, |view, cx| {
        view.turn_to(PageKind::Conversation, cx);
        view.show_plan("tests", cx);
    });
    opened.visual.run_until_parked();
    assert_eq!(opened.plan_shown().as_deref(), Some("tests"));
    let page = opened.view.read_with(opened.visual, |view, _| view.page);
    assert_eq!(page, PageKind::Plans);
}

#[gpui_kit::test]
fn the_command_opens_the_page_and_does_what_the_terminals_does(cx: &mut TestAppContext) {
    let mut opened = Opened::talking(cx);
    let home = opened.home_of();
    let mut schedules = Schedules::default();
    schedules.put(schedule::sample("commanded"));
    schedules.save(&home).expect("kept");
    opened.sends("/schedule list");
    assert!(opened.told().contains("commanded"), "{}", opened.told());
    opened.sends("/schedule stop nothing");
    assert_eq!(opened.typed(), "/schedule stop nothing", "there is none");
    opened.sends("/schedule pause commanded");
    assert!(opened.plan_kept("commanded").expect("it is there").paused);
    assert_eq!(opened.plan_shown().as_deref(), Some("commanded"));
    let page = |opened: &mut Opened| opened.view.read_with(opened.visual, |view, _| view.page);
    assert_eq!(page(&mut opened), PageKind::Plans);
    opened.view.update(opened.visual, |view, cx| {
        view.turn_to(PageKind::Conversation, cx);
    });
    opened.visual.run_until_parked();
    settle();
    opened.sends("/schedule");
    assert_eq!(page(&mut opened), PageKind::Plans);
}
