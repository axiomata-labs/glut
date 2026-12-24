//! The samples of the plans' page: plans that ran well and not, one that runs, none at all, and the form.

use std::rc::Rc;

use chrono::{DateTime, Duration, Utc};
use glut::permissions::Mode;
use glut_app::schedule::{Allows, Outcome, Plan, Record, Refusal, When};

use super::*;
use crate::plans::Listed;
use crate::window::plans::Idea;

fn plan(name: &str, task: &str, when: When, mode: Mode, project: &Path) -> Plan {
    Plan {
        name: name.into(),
        folder: project.to_owned(),
        task: task.into(),
        when,
        provider: "openrouter".into(),
        model: "anthropic/claude-sonnet-5.6".into(),
        mode,
        allow: Vec::new(),
        deny: Vec::new(),
        folders: Vec::new(),
        max_usd: 1.,
        max_minutes: 30,
        max_tokens: None,
        paused: false,
        path: String::new(),
        changed: Utc::now(),
    }
}

/// A run that began `ago` hours ago.
fn run(ago: i64, outcome: Outcome, cost: f64, said: &str) -> Record {
    let started = Utc::now() - Duration::hours(ago);
    Record {
        started,
        ended: started + Duration::seconds(130),
        by_hand: false,
        outcome,
        cost: Some(cost),
        said: said.into(),
        session: Some("sample".into()),
        refused: Vec::new(),
        refusals: Vec::new(),
        unpriced: false,
    }
}

fn listed(plan: Plan, runs: Vec<Record>, going: Option<DateTime<Utc>>) -> Listed {
    Listed {
        next: plan.next(None, Utc::now()),
        plan,
        runs,
        going,
    }
}

fn samples(project: &Path) -> Vec<Listed> {
    let weekdays = vec![1, 2, 3, 4, 5];
    let morning = When::At {
        hour: 8,
        minute: 0,
        days: weekdays,
    };
    let nightly = When::At {
        hour: 2,
        minute: 0,
        days: Vec::new(),
    };
    let task = "Run the tests. If one fails, find out why and write down what you would change, but change nothing.";
    let mut tests = plan("nightly-tests", task, nightly, Mode::Auto, project);
    tests.allow = vec!["Bash(cargo test:*)".into()];
    let mut refused = run(
        9,
        Outcome::Refused,
        0.2141,
        "upload::retries_after_a_drop fails: the mock server closes too early. I wanted to look at the CI's log and could not.",
    );
    let allows = |label: &str, rule: &str| Allows {
        label: label.into(),
        rules: vec![rule.into()],
    };
    refused.refusals = vec![
        Refusal {
            asked: "bash: gh run view --log-failed".into(),
            allows: vec![
                allows("gh run view --log-failed", "Bash(gh run view --log-failed)"),
                allows("gh run *", "Bash(gh run:*)"),
            ],
        },
        Refusal {
            asked: format!(
                "bash: gh run download --name {} --dir target/logs && git push --force origin main",
                "integration-logs-of-the-nightly-run"
            ),
            allows: vec![
                Allows {
                    label: "gh run download --name … && git push --force origin main".into(),
                    rules: vec![
                        "Bash(gh run download --name integration-logs-of-the-nightly-run --dir target/logs)"
                            .into(),
                        "Bash(git push --force origin main)".into(),
                    ],
                },
                Allows {
                    label: "gh run *, git push *".into(),
                    rules: vec!["Bash(gh run:*)".into(), "Bash(git push:*)".into()],
                },
            ],
        },
        Refusal {
            asked: "bash: cargo test -p upload".into(),
            allows: vec![allows("cargo test *", "Bash(cargo test:*)")],
        },
    ];
    let runs = vec![
        refused,
        run(33, Outcome::Answered, 0.1187, "All 214 tests pass."),
        run(57, Outcome::Answered, 0.1203, "All 211 tests pass."),
    ];
    let mut links = plan(
        "links",
        "Check that every link in docs/ still leads somewhere.",
        When::Every { minutes: 360 },
        Mode::Default,
        project,
    );
    links.paused = true;
    vec![
        listed(links, Vec::new(), None),
        listed(
            plan(
                "morning-summary",
                "Sum up yesterday's commits.",
                morning,
                Mode::Plan,
                project,
            ),
            vec![run(26, Outcome::Answered, 0.0312, "Three commits.")],
            Some(Utc::now() - Duration::minutes(2)),
        ),
        listed(tests, runs, None),
    ]
}

pub fn pose(view: &mut GlutWindow, page: &str, project: &Path, cx: &mut Context<GlutWindow>) {
    view.page = PageKind::Plans;
    let list = if page == "plans-none" {
        Vec::new()
    } else {
        samples(project)
    };
    view.plans.list = Some(Ok(Rc::new(list)));
    match page {
        "plans" => view.plans.show("nightly-tests"),
        "plans-goes" => view.plans.show("morning-summary"),
        "plans-form" => view.new_plan(Some(Idea::Night), cx),
        "plans-change" => {
            view.plans.show("nightly-tests");
            view.change_plan("nightly-tests", cx);
        }
        "plans-allow" => {
            view.plans.show("nightly-tests");
            let refusal = view
                .plans
                .get("nightly-tests")
                .and_then(|plan| plan.runs[0].refusals.get(1).cloned());
            if let Some(refusal) = refusal {
                view.ask_allow_in_plan("nightly-tests", refusal, cx);
            }
        }
        "plans-drop" => {
            view.plans.show("nightly-tests");
            view.ask_drop_plan("nightly-tests", cx);
        }
        _ => {}
    }
    cx.notify();
}
