//! The owner's goal (`/goal`) in the window: its steps in every session that has one, how it stands over the field, and
//! what the owner hears of it while they look elsewhere. What a goal is and does is `glut_app::goal`'s.

use glut_app::goal::{self, Tiding};
use glut_app::session::Report;
use glut_app::text::{self, Tone};
use gpui_kit::*;
use schimmer::parts::{Notice, NoticeTone, Toast, show_toast};

use super::{END_NOTIFICATION, GLUT, GlutWindow, Stage};
use crate::live::Live;
use crate::panel;
use crate::texts::t;

/// The most cells of a session's name in what is said of its goal.
const NAME_CELLS: usize = 40;

impl GlutWindow {
    /// `/goal`, and what followed it.
    pub(super) fn goal_command(
        &mut self,
        rest: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(id) = self.live().map(|live| live.kept.id.clone()) else {
            return Ok(());
        };
        // The agents may write to each other as often again.
        self.team.owner_spoke();
        self.goal_said(&id, rest, cx)
    }

    /// The goal of session `id` stands still from now on, by the owner's word.
    pub(super) fn pauses_goal(&mut self, id: &str, cx: &mut Context<Self>) {
        let _ = self.goal_said(id, "pause", cx);
    }

    fn goal_said(&mut self, id: &str, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let said = self.with_goal(id, cx, |live| {
            // Before what waited for it goes on.
            let said = goal::command(live, rest)?;
            live.talk.say(said, Tone::Quiet);
            Ok(())
        });
        cx.notify();
        said.unwrap_or(Ok(()))
    }

    /// Does `with` something for the goal of session `id`. What was written there while Glut looked at the work goes on
    /// once it does not any more, and a goal that changed is kept.
    fn with_goal<T>(
        &mut self,
        id: &str,
        cx: &mut Context<Self>,
        with: impl FnOnce(&mut Live) -> T,
    ) -> Option<T> {
        let runtime = self.runtime.clone();
        let _inside = runtime.enter();
        let live = self.live_of(id)?;
        let (before, worked, looked) = (live.kept.goal.clone(), live.busy(), live.is_looked_at());
        let asked = live.goal.as_ref().map(goal::Pursuit::asks);
        let did = with(live);
        // Its card goes with what it was for.
        if asked == Some(true) && !live.goal.as_ref().is_some_and(goal::Pursuit::asks) {
            live.asks.withdraw(goal::ASKER);
        }
        let (changed, works) = (live.kept.goal != before, live.busy());
        if looked && !works {
            live.catch_up(&runtime);
            live.heeds_mail(Some(true), &runtime);
            if matches!(&self.stage, Stage::Talking(live) if live.kept.id == id) {
                self.go_on(cx);
            } else if let Some(live) = self.live_of(id) {
                live.go_on_unseen(&runtime);
            }
        }
        if changed {
            self.save_of(id, cx);
        }
        if works && !worked {
            self.began(id, cx);
        }
        if changed || works != worked {
            cx.notify();
        }
        Some(did)
    }

    /// A report of session `id` before anything else takes it: `None` where it was the goal's alone.
    pub(super) fn goal_hears(
        &mut self,
        id: &str,
        report: Report,
        cx: &mut Context<Self>,
    ) -> Option<Report> {
        let runtime = self.runtime.clone();
        let live = self.live_of(id)?;
        if live.goal.is_none() && !matches!(report, Report::Goal(..)) {
            return Some(report);
        }
        if Self::streams(&report) {
            let _inside = runtime.enter();
            return goal::hears(live, report).0;
        }
        let (report, tiding) = self.with_goal(id, cx, |live| goal::hears(live, report))?;
        if let Some(tiding) = tiding {
            self.goal_told(id, &tiding, cx);
        }
        if report.is_none() {
            cx.notify();
        }
        report
    }

    /// Every goal takes its next step where its session rests.
    pub(super) fn step_goals(&mut self, cx: &mut Context<Self>) {
        let rests = |live: &&Live| live.goal.is_some() && !live.busy();
        let ids: Vec<String> = self
            .each_live()
            .filter(rests)
            .map(|live| live.kept.id.clone())
            .collect();
        for id in ids {
            let tiding = self.with_goal(&id, cx, |live| goal::steps(live));
            if let Some(tiding) = tiding.flatten() {
                self.goal_told(&id, &tiding, cx);
            }
        }
    }

    /// The goal of session `id` is reached, stands still or waits for an answer: said where the owner looks now, unless
    /// they look at it.
    fn goal_told(&mut self, id: &str, tiding: &Tiding, cx: &mut Context<Self>) {
        let shown = self.shown_session().is_some_and(|kept| kept.id == id);
        let behind = self.behind.iter().find(|one| one.live.kept.id == id);
        if let Some(project) = behind.map(|one| one.project().to_owned())
            && self.live_of(id).is_some_and(|live| !live.busy())
        {
            let well = tiding.reached;
            self.ended
                .insert(id.to_owned(), panel::Ended { project, well });
        }
        let Some(live) = self.each_live().find(|live| live.kept.id == id) else {
            return;
        };
        let said = tiding.said.lines().next().unwrap_or_default().to_owned();
        if !self.active {
            // Every round ended long ago: what they wait for is this.
            if self.tells_end(live, std::time::Duration::MAX) {
                let tag = match shown {
                    true => END_NOTIFICATION.to_owned(),
                    false => format!("{END_NOTIFICATION}-{id}"),
                };
                self.notify_system(tag, GLUT, &live.folder, &said, cx);
            }
        } else if !shown {
            let name = text::cut(&self.name_of(live, cx).replace('\n', " "), NAME_CELLS);
            let toast = Toast::new(format!("{name}: {said}"), t().dismiss);
            let (view, id) = (cx.entity().downgrade(), id.to_owned());
            let toast = toast.key(t().behind_look, move |_, cx| {
                view.update(cx, |view, cx| view.go_to(&id, cx)).ok();
            });
            show_toast(toast, cx);
        }
    }

    /// Over the field of a session with a goal: how it stands, and the key that pauses it or lets it go on.
    pub(super) fn goal_over(&self, live: &Live, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pursuit = live.goal.as_ref()?;
        let notice = Notice::new("goal", NoticeTone::Info, goal::shown(Some(pursuit))?);
        let (key, word) = if pursuit.line().is_none() {
            return Some(named(notice));
        } else if pursuit.follows() {
            (t().goal_pause, "pause")
        } else {
            (t().go_on, "resume")
        };
        let notice = notice.action(
            key,
            cx.listener(move |view, _, _, cx| {
                if let Err(why) = view.goal_command(word, cx) {
                    view.say(why, Tone::Fault);
                }
                cx.notify();
            }),
        );
        Some(named(notice))
    }
}

/// `notice` where the tests find it.
fn named(notice: Notice) -> AnyElement {
    let bar = div().debug_selector(|| "goal".into());
    bar.flex_none().w_full().child(notice).into_any_element()
}
