//! The samples of the arena's page: its form, models at work, their comparison, one of them, the pick, and the bench.

use std::rc::Rc;
use std::time::{Duration, Instant};

use glut::FinishReason;
use glut_app::arena::{Arena, Asked, Check, Contender, State};
use glut_app::bench::{Failed, Model, Standing};
use glut_app::worktree::{self, Repo, Taking};

use super::*;
use crate::arena::{Changes, Comment, Contending, Fight, Lacks, Offered, Part, Sets, View};
use crate::live::aside::Aside;
use crate::window::commands::Question;

const TASK: &str =
    "Retry the upload when the connection drops, with a growing pause. Add a test that shows it.";
const DIFF: &str = "diff --git a/src/upload.rs b/src/upload.rs
index 1111111..2222222 100644
--- a/src/upload.rs
+++ b/src/upload.rs
@@ -40,5 +40,12 @@ use crate::client;
 
 pub async fn upload(file: &Path) -> Result<()> {
-    client.put(url).send().await?;
-    Ok(())
+    let mut pause = PAUSE;
+    for _ in 0..RETRIES {
+        match send(file).await {
+            Err(err) if err.is_connect() => sleep(pause).await,
+            done => return done,
+        }
+        pause *= 2;
+    }
+    send(file).await
 }
diff --git a/tests/upload.rs b/tests/upload.rs
new file mode 100644
index 0000000..3333333
--- /dev/null
+++ b/tests/upload.rs
@@ -0,0 +1,6 @@
+#[tokio::test]
+async fn retries_after_a_drop() {
+    let server = Dropping::times(2);
+    upload(&server.file()).await.expect(\"sent at last\");
+    assert_eq!(server.calls(), 3);
+}
";

fn contender(provider: &str, model: &str) -> Contender {
    Contender {
        provider: provider.into(),
        model: model.into(),
        local: provider == "ollama",
    }
}

fn contenders() -> Vec<Contender> {
    vec![
        contender("anthropic", "claude-opus-5-6"),
        contender("openrouter", "deepseek/deepseek-v4"),
        contender("ollama", "qwen3.6:35b"),
    ]
}

/// An arena whose models are as far as `states` says, each with the session it works in.
fn fight(project: &Path, states: &[State]) -> Fight {
    let asked = Asked {
        contenders: contenders(),
        task: TASK.into(),
    };
    let mut arena = Arena::new(asked, 0);
    arena.repo = Some(Repo {
        top: project.to_owned(),
        common: project.join(".git"),
    });
    arena.blind = true;
    let mut fight = Fight::new(arena, true);
    for (at, state) in states.iter().enumerate() {
        let member = &mut fight.arena.members[at];
        member.state = state.clone();
        if *state == State::Waiting {
            continue;
        }
        let mut live = live(project);
        talk(&mut live, "conversation");
        let nth = at as u64;
        live.kept.cost = (at < 2).then_some(if at == 0 { 0.3121 } else { 0.0418 });
        live.usage.input_tokens = 61_200 + 23_000 * nth;
        live.usage.output_tokens = 3_900 + 1_700 * nth;
        member.pane = Some(live.seat.id);
        member.began = Instant::now().checked_sub(Duration::from_secs(74));
        if state.over() {
            member.took = Some(Duration::from_secs(96 + 141 * nth));
        }
        fight.seats.push(Contending {
            live: Box::new(live),
            carry: None,
        });
    }
    fight
}

/// One whose models are all over and compared.
fn over(project: &Path) -> Fight {
    let done = State::Done(FinishReason::Answered);
    let mut fight = fight(
        project,
        &[done.clone(), done, State::Done(FinishReason::MaxTurns)],
    );
    fight.arena.compared = true;
    fight.arena.checks = vec![Check::Passed, Check::Failed, Check::None];
    fight.arena.check_said[1] =
        Some("test retries_after_a_drop ... FAILED: expected 3 calls, saw 1".into());
    let changed = |files, added, removed| {
        Ok(worktree::Changes {
            files,
            added,
            removed,
        })
    };
    let numbers = [changed(2, 15, 2), changed(1, 4, 2), changed(0, 0, 0)];
    fight.rows = glut_app::arena::rows(&fight.arena, &fight.spent(), &numbers);
    fight.changes = vec![
        Ok(Changes::of(DIFF)),
        Ok(Changes::of(
            DIFF.split("diff --git a/tests").next().unwrap_or_default(),
        )),
        Ok(Changes::of("")),
    ];
    fight
}

fn sets() -> Sets {
    let model = |name: &str, passed, runs, cost: &str| Model {
        name: name.into(),
        passed,
        runs,
        time: "2:14".into(),
        cost: cost.into(),
        tokens: "84.1k".into(),
        refusals: 1,
    };
    let tasks = ["parse-dates", "retry-upload", "split-module"];
    Sets {
        sets: vec![
            (
                "rust-small".into(),
                Ok(tasks.iter().map(|task| (*task).to_owned()).collect()),
            ),
            (
                "website".into(),
                Err("landing-page: check.sh is missing".into()),
            ),
        ],
        root: "~/.glut/arena/tasks".into(),
        standings: vec![
            Standing {
                set: "rust-small".into(),
                tasks: 3,
                models: vec![
                    model("anthropic/claude-opus-5-6", 9, 9, "$1.84"),
                    model("openrouter/deepseek/deepseek-v4", 7, 9, "$0.21"),
                    model("ollama/qwen3.6:35b", 4, 9, "—"),
                ],
                failed: vec![Failed {
                    task: "split-module".into(),
                    model: "ollama/qwen3.6:35b".into(),
                    why: "error[E0433]: failed to resolve: use of unresolved module `parts`".into(),
                }],
            },
            Standing {
                set: glut_app::bench::FREE.into(),
                tasks: 5,
                models: vec![
                    model("anthropic/claude-opus-5-6", 3, 5, "$1.12"),
                    model("openrouter/deepseek/deepseek-v4", 2, 4, "$0.18"),
                ],
                failed: Vec::new(),
            },
        ],
    }
}

/// Puts the arena's page as `page` wants it.
pub fn pose(view: &mut GlutWindow, page: &str, project: &Path, cx: &mut Context<GlutWindow>) {
    if page == "arena-closed" {
        view.stage = Stage::Closed;
    }
    // Not turned to: the page would read the sample's own home, which holds nothing.
    view.page = PageKind::Arena;
    let done = State::Done(FinishReason::Answered);
    match page {
        "arena-closed" => view.stand_arena(cx),
        "arena-new" | "arena-lacks" => {
            let full = page == "arena-new";
            view.stand_arena(cx);
            view.in_window(cx, move |view, window, cx| {
                let Some(form) = &mut view.arenas.form else {
                    return;
                };
                form.models = contenders();
                form.models.truncate(if full { 3 } else { 1 });
                form.fault = (!full).then_some(Lacks::Models);
                if full {
                    form.task
                        .update(cx, |task, cx| task.set_value(TASK, window, cx));
                }
                cx.notify();
            });
        }
        "arena-works" => {
            view.arenas.fight = Some(Box::new(fight(
                project,
                &[done, State::Working, State::Waiting],
            )));
        }
        "arena-over" | "arena-model" | "arena-diff" | "arena-take" | "arena-end" => {
            view.arenas.fight = Some(Box::new(over(project)));
            view.arenas.view = match page {
                "arena-model" | "arena-diff" => View::Model(0),
                _ => View::All,
            };
            if page == "arena-diff" {
                view.arenas.part = Part::Changes;
            }
            if page == "arena-end" {
                view.ask_end(cx).ok();
            }
            if page == "arena-take" {
                view.ask_owner(Question::TakeArena(Box::new(Offered {
                    at: 0,
                    name: "A".into(),
                    taking: Taking {
                        files: vec![
                            "src/upload.rs".into(),
                            "src/retry_once.rs".into(),
                            "tests/upload.rs".into(),
                        ],
                        deleted: vec!["src/retry_once.rs".into()],
                        executable: vec!["scripts/try.sh".into()],
                        now: "0".repeat(40),
                        unclean: false,
                        left_out: vec![("target".into(), 212)],
                    },
                })));
            }
        }
        "arena-taken" | "arena-back" => {
            let mut fight = over(project);
            fight.arena.taken = Some(0);
            fight.arena.blind = false;
            for (row, member) in fight.rows.iter_mut().zip(&fight.arena.members) {
                row.name = member.contender.named();
            }
            fight.comment = Some(Comment {
                answer: Aside::sample(
                    "**The first** covers the drop with a test and keeps the growing pause. **The second** retries, \
                     but never waits longer. The third ran out of steps before it wrote anything.",
                ),
                pays: 0,
                _carry: None,
            });
            fight.arena.before = Some("before".into());
            view.arenas.said = Some(Ok(fill(
                t().arena_taken,
                &[
                    ("name", &"anthropic/claude-opus-5-6"),
                    ("folder", &"~/Development/nordlicht"),
                    ("n", &2),
                ],
            )));
            view.arenas.fight = Some(Box::new(fight));
            if page == "arena-back" {
                view.ask_owner(Question::PutBackArena);
            }
        }
        "arena-bench" => {
            view.arenas.view = View::Bench;
            view.arenas.sets = Some(Rc::new(sets()));
        }
        "arena-bench-none" => {
            view.arenas.view = View::Bench;
            view.arenas.sets = Some(Rc::new(Sets {
                sets: Vec::new(),
                standings: Vec::new(),
                ..sets()
            }));
        }
        _ => {}
    }
}
