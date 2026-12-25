//! The subagents beside the turns of the window's sessions (#135): the turn that begins on what they answered, the line
//! over the field while some work, and the keys that stop them.

use std::time::Instant;

use glut_app::text::Tone;
use glut_app::tr;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{Key, grown};
use schimmer::shell::Palette;

use super::{GlutWindow, Stage};
use crate::live::Live;
use crate::overview::Tab;
use crate::steps::{ROW_GAP, ROW_PAD};
use crate::texts::t;

impl GlutWindow {
    /// The sessions a turn is due in on what subagents answered, and when — but for the one in the window while a dialog
    /// stands over its page: what the owner does there goes first.
    fn answers_due(&self, cx: &App) -> Vec<(String, Instant)> {
        let held = self.own_id().filter(|_| self.behind_dialog(cx));
        self.each_live()
            .filter(|live| held.as_ref() != Some(&live.kept.id))
            .filter_map(|live| Some((live.kept.id.clone(), live.answers_due()?)))
            .collect()
    }

    /// Wakes for the next of them.
    pub(super) fn watch_subagents(&mut self, cx: &mut Context<Self>) {
        let due = self.answers_due(cx).into_iter().map(|(_, due)| due).min();
        if self.answers_watch.as_ref().map(|(at, _)| *at) == due {
            return;
        }
        self.answers_watch = due.map(|due| {
            let left = due.saturating_duration_since(Instant::now());
            let wakes = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(left).await;
                this.update(cx, |view, cx| view.step_subagents(cx)).ok();
            });
            (due, wakes)
        });
    }

    /// Begins the turns that are due.
    pub(super) fn step_subagents(&mut self, cx: &mut Context<Self>) {
        self.answers_watch = None;
        let now = Instant::now();
        let due = self.answers_due(cx);
        if due.iter().any(|(_, due)| *due <= now) {
            // They know of the others as they stand now — which may begin a turn in one of them.
            self.sync_team(cx);
        }
        let runtime = self.runtime.clone();
        for (id, _) in due {
            let Some(live) = self.live_of(&id) else {
                continue;
            };
            if live.answers_due().is_some_and(|due| due <= now) {
                live.go_on_with_answers(&runtime);
                self.began(&id, cx);
            }
        }
        self.watch_subagents(cx);
    }

    /// A subagent of the running session `id` ended: what it spent is kept — while a turn runs, its end does that —,
    /// and where nothing follows it, what other agents wrote meanwhile goes on.
    pub(super) fn subagent_ended(&mut self, id: &str, cx: &mut Context<Self>) {
        let runtime = self.runtime.clone();
        let Some(live) = self.live_of(id).filter(|live| !live.busy()) else {
            return cx.notify();
        };
        let asked = live.asked;
        live.heeds_late_mail(&runtime);
        let (begins, asks) = (live.busy(), live.asked > asked);
        if begins {
            self.began(id, cx);
        } else {
            self.save_of(id, cx);
        }
        if asks {
            match self.behind.iter().position(|one| one.live.kept.id == id) {
                Some(at) => self.behind_asks(at, true, cx),
                None => self.ask_came(cx),
            }
        }
        cx.notify();
    }

    /// `/agents stop`, and the key over them: all beside the turns stop, the turn goes on.
    pub(crate) fn stop_agents(&mut self, cx: &mut Context<Self>) {
        let Stage::Talking(live) = &self.stage else {
            return;
        };
        let said = match live.stop_subagents() {
            0 => tr!(beside_none).to_owned(),
            n => glut_app::texts::t().beside_stopping.of(n as u64),
        };
        self.say(said, Tone::Quiet);
        self.pressed_overview(cx);
        cx.notify();
    }

    /// Over the field while subagents work beside the turns: how many, which of them in copies and what is still to be
    /// taken from those, whether one needs the owner, and the key that shows them — not where they stand in sight
    /// already.
    pub(super) fn subagents_over(&self, live: &Live, cx: &mut Context<Self>) -> Option<AnyElement> {
        let count = live.subagents();
        let at_work = (count > 0).then(|| glut_app::texts::t().beside_count.of(count as u64));
        let says: Vec<String> = at_work.into_iter().chain(live.copies_said()).collect();
        if says.is_empty() || self.shows_agents(cx) {
            return None;
        }
        let Palette { quiet, warning, .. } = Palette::of(cx);
        let asks = live.asks.first().and_then(|open| open.gate());
        let needs = asks.is_some_and(|gate| gate.request.from.is_some());
        let shows = Key::new("subagents-show", t().subagents_show)
            .quiet()
            .small()
            .on_click(cx.listener(|view, _, _, cx| view.show_overview(Tab::Agents, cx)));
        Some(
            h_flex()
                .debug_selector(|| "subagents".into())
                .flex_none()
                .w_full()
                .gap(grown(ROW_GAP))
                .px(grown(ROW_PAD))
                .text_xs()
                .text_color(quiet)
                .child(Icon::new(IconName::Bot).small())
                .child(SharedString::from(says.join(" · ")))
                .when(needs, |line| {
                    line.child(div().text_color(warning).child(tr!(beside_needs)))
                })
                .child(div().flex_1())
                .child(
                    div()
                        .debug_selector(|| "subagents-show".into())
                        .child(shows),
                )
                .into_any_element(),
        )
    }
}
