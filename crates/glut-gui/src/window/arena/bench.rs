//! The bench: a set of tasks, each an arena of its own on the same models, checked by the check it brings and ended by
//! itself. Its results stay whatever comes after them.

use std::rc::Rc;

use glut_app::arena::{self, Arena, Asked, Benched, Check};
use glut_app::bench::{self, Bench};
use glut_app::{session, text, tr, worktree};
use gpui_kit::Context;

use crate::arena::{Doing, Sets, View};
use crate::asks;
use crate::texts::{fill, t};
use crate::window::GlutWindow;

/// What a task is checked by, in the folder made for it.
const TASK_CHECK: &str = "sh .arena/check.sh";

impl GlutWindow {
    /// Runs a task set on its models, one task after another.
    ///
    /// # Errors
    ///
    /// Something else runs, no sandbox holds the models, or the set does not read.
    pub(in crate::window) fn begin_bench(
        &mut self,
        asked: Benched,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.may_begin()?;
        let live = self.live().ok_or(t().arena_needs_session)?;
        if !session::sandboxed(&live.parts) {
            return Err(tr!(arena_no_sandbox).into());
        }
        let home_pane = live.seat.id;
        let tasks = bench::tasks(&bench::root(&self.home), &asked.set)?;
        let left = bench::queue(tasks, asked.times);
        self.arenas.said = None;
        self.arenas.bench = Some(Bench {
            home: self.home.clone(),
            home_pane,
            set: asked.set,
            contenders: asked.contenders,
            total: left.len(),
            times: asked.times,
            background: true,
            left,
            current: None,
            kept: Vec::new(),
        });
        self.next_task(cx);
        self.show_arena(View::All, cx);
        Ok(())
    }

    /// The bench's next task, once nothing of the last one stands; after the last its results.
    pub(super) fn next_task(&mut self, cx: &mut Context<Self>) {
        let runs = self.arenas.runs();
        let Some(bench) = &mut self.arenas.bench else {
            return;
        };
        if runs || bench.current.is_some() {
            return;
        }
        let Some(task) = bench.left.pop_front() else {
            let said = fill(t().bench_done, &[("set", &text::clean(&bench.set))]);
            self.arenas.bench = None;
            // A task that could not begin is still told.
            if !matches!(self.arenas.said, Some(Err(_))) {
                self.arenas.said = Some(Ok(said.clone()));
            }
            self.arenas.view = View::Bench;
            self.read_sets(cx);
            return self.tell_arena(said, View::Bench, cx);
        };
        let number = asks::number();
        self.arenas.begins = Some(number);
        let (set, home) = (bench.set.clone(), bench.home_pane);
        let asked = Asked {
            contenders: bench.contenders.clone(),
            task: task.text.clone(),
        };
        let limits = Some((task.time_limit, task.cost_limit));
        let folder = self.home.clone();
        let set_up = move || {
            let place = bench::prepare(&folder, &set, &task)?;
            let begun = worktree::repo_of(&place)
                .and_then(|repo| repo.ok_or_else(|| tr!(arena_no_repository).to_owned()))
                .and_then(|repo| Arena::on(repo, asked, home, limits, false));
            if begun.is_err() {
                bench::forget(&folder, &place);
            }
            begun.map(|arena| (arena, place, task))
        };
        self.beside(cx, set_up, move |view, came, cx| match came {
            // The owner stopped it meanwhile.
            _ if view.arenas.begins != Some(number) => {
                if let Ok((_, place, _)) = came {
                    let folder = view.home.clone();
                    view.beside(cx, move || bench::forget(&folder, &place), |_, (), _| {});
                }
            }
            Ok((arena, place, task)) => {
                if let Some(bench) = &mut view.arenas.bench {
                    bench.current = Some((task, place));
                }
                view.arena_set_up(Ok(arena), true, cx);
            }
            // A task that cannot begin is passed by no model: said, and the next one comes.
            Err(reason) => {
                view.arena_set_up(Err(reason), true, cx);
                view.next_task(cx);
            }
        });
    }

    /// The checks of a bench's task, each in a folder of Glut's own.
    pub(super) fn check_task(&mut self, cx: &mut Context<Self>) {
        let current = self.arenas.bench.as_ref().and_then(|bench| {
            let (task, _) = bench.current.as_ref()?;
            Some(task.folder.clone())
        });
        let (Some(folder), Some(fight)) = (current, &mut self.arenas.fight) else {
            return;
        };
        fight.doing = Some(Doing::Reading);
        let (arena, home) = (fight.arena.clone(), self.home.clone());
        let stamp = arena.stamp.clone();
        let copies = move || {
            let members = 0..arena.members.len();
            members
                .map(|at| arena.check_copy(&home, at, &folder))
                .collect::<Vec<_>>()
        };
        self.beside(cx, copies, move |view, copies, cx| {
            let runtime = view.runtime.clone();
            let _inside = runtime.enter();
            let Some(fight) = view.fight_of(&stamp) else {
                return;
            };
            (fight.doing, fight.arena.checking) = (None, true);
            for (at, copy) in copies.into_iter().enumerate() {
                let begun = match copy {
                    None => continue,
                    Some(copy) => copy.and_then(|place| {
                        let live = fight.live_mut(at).ok_or(tr!(arena_closed))?;
                        let id = format!("{}{}", arena::CHECK, asks::number());
                        let checks = (id.clone(), live.reports());
                        let (parts, command) = (&live.parts, TASK_CHECK);
                        let checks = arena::check_in(parts, place, command, checks.0, checks.1)?;
                        live.checks(&id, command, checks);
                        Ok(id)
                    }),
                };
                match begun {
                    Ok(id) => fight.arena.checks_on(at, Some(id)),
                    Err(reason) => fight.arena.check_refused(at, &reason),
                }
            }
            view.step_arena(cx);
            view.watch_arena(cx);
            cx.notify();
        });
    }

    /// Once the checks of a bench's task are over: its results kept, its arena ended, the next task begun.
    pub(super) fn end_task(&mut self, cx: &mut Context<Self>) {
        let (Some(bench), Some(fight)) = (&mut self.arenas.bench, &self.arenas.fight) else {
            return;
        };
        let checks = fight.arena.checks.contains(&Check::Running);
        if !fight.arena.checking || checks || fight.doing.is_some() {
            return;
        }
        let Some((task, place)) = bench.current.take() else {
            return;
        };
        let records = fight.arena.records(&bench.set, &task.name, &fight.rows);
        let kept = bench::keep(&bench.home, &records);
        bench.kept.extend(records);
        self.end_arena(Some(place), cx, move |view, ended, cx| {
            if let Err(reason) = kept.and(ended) {
                view.arenas.said = Some(Err(text::sentence(&text::clean(&reason))));
            }
            view.read_sets(cx);
            view.next_task(cx);
        });
    }

    /// Reads the bench's task sets and results.
    pub(super) fn read_sets(&mut self, cx: &mut Context<Self>) {
        let home = self.home.clone();
        self.beside(
            cx,
            move || Sets::read(&home),
            |view, sets, cx| {
                if view.arenas.sets.as_deref() != Some(&sets) {
                    view.arenas.sets = Some(Rc::new(sets));
                    cx.notify();
                }
            },
        );
    }
}
