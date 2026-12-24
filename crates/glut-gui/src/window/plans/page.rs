//! How the plans show: a list beside the page — the plans, and the loops of this window under them —, and one plan with
//! what it does, what it may, and its last runs.

use std::path::Path;

use chrono::{DateTime, Local, Timelike as _, Utc};
use glut_app::schedule::{self, Record, Refusal};
use glut_app::session::mode_label;
use glut_app::{looping, projects, scheduled, text};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{
    Badge, BadgeTone, Card, EmptyState, Facts, Key, Notice, NoticeTone, Radio, Radios, ScrollArea,
    SectionHeading, grown, words,
};
use schimmer::shell::{Palette, Slab, text_scale};

use super::Idea;
use crate::plans::{self, Listed, Standing};
use crate::row::{ROW_GAP, ROW_PAD_X, Row};
use crate::texts::{fill, t};
use crate::window::commands::Question;
use crate::window::providers::whole_lines;
use crate::window::{GAP, GlutWindow, PAD, PILL_ROOM, mono_of};

/// The list's slab: its narrowest and its usual width, px.
const SIDE_MIN: f32 = 200.;
const SIDE_WIDTH: f32 = 280.;
/// The widest a plan and its form get, px: a label and what stands by it are read together.
const PAGE_WIDTH: f32 = 680.;
/// The room for the scrollbar beside them, px.
const BAR_ROOM: f32 = 14.;
/// The room every sign takes, px: names under one another stay in line; and the dot of a run that goes on.
const SIGN: f32 = 14.;
const DOT: f32 = 7.;
/// The column of a plan's terms, px, and the least beside which they stand.
const TERMS: f32 = 120.;
/// The room between keys that stand together, px.
const TOGETHER: f32 = 8.;
/// How far a run's details stand in, px: under its words, not its sign.
const RUN_INSET: f32 = 32.;
/// What a badge beside a heading is pushed down by, px: a heading has more room over its words than under them.
const BADGE_DROP: f32 = 6.;
/// The most cells of what a run asked that its row shows; the dialog shows it whole. And those of how far a yes goes.
const ASKED_CELLS: usize = 300;
const REACH_CELLS: usize = 60;

/// `sign` in the room every sign takes.
fn in_sign(sign: impl IntoElement) -> Div {
    div()
        .flex_none()
        .size(grown(SIGN))
        .mt(grown(3.))
        .flex()
        .items_center()
        .justify_center()
        .child(sign)
}

/// How a plan stands, by a sign; its form tells, not its colour alone.
fn standing_sign(standing: Standing, palette: &Palette) -> Div {
    let icon = |icon: IconName, ink: Hsla| in_sign(Icon::new(icon).xsmall().text_color(ink));
    match standing {
        Standing::Going => in_sign(div().size(px(DOT)).rounded_full().bg(palette.accent)),
        Standing::Paused => icon(IconName::Pause, palette.quiet),
        Standing::Failed => icon(IconName::CircleX, palette.danger),
        Standing::Well => icon(IconName::CalendarClock, palette.quiet),
    }
}

/// The same in words, for a screen reader.
fn standing_said(standing: Standing) -> Option<&'static str> {
    let texts = t();
    match standing {
        Standing::Going => Some(texts.plan_goes_short),
        Standing::Paused => Some(texts.plan_paused),
        Standing::Failed => Some(texts.plan_failed),
        Standing::Well => None,
    }
}

fn heading(words: &'static str, palette: &Palette) -> Div {
    div()
        .px(grown(ROW_PAD_X))
        .pt(grown(ROW_GAP))
        .text_xs()
        .text_color(palette.quiet)
        .child(words)
}

/// A time of day as the owner's system writes it.
fn clock(then: DateTime<Utc>) -> String {
    let then = then.with_timezone(&Local);
    schimmer::formats::current().time(then.hour(), then.minute())
}

/// What a run took and cost: "2m 10s · $0.12".
fn run_said(run: &Record) -> String {
    let took = (run.ended - run.started).to_std().unwrap_or_default();
    let mut parts = vec![text::elapsed(took)];
    if run.cost.is_some() {
        parts.push(scheduled::cost_shown(run.cost));
    }
    if run.by_hand {
        parts.push(t().run_by_hand.to_owned());
    }
    parts.join(" · ")
}

impl GlutWindow {
    /// The list beside the page; none where there is nothing to list.
    pub(in crate::window) fn plans_side(&self, cx: &mut Context<Self>) -> Option<Slab> {
        let (texts, palette) = (t(), Palette::of(cx));
        let view = cx.entity().downgrade();
        let shown = self.plans.shown().map(|listed| listed.plan.name);
        let now = Utc::now();
        let listed = self.plans.listed();
        let rows = listed.iter().map(|listed| {
            let plan = &listed.plan;
            let standing = listed.standing();
            let when = plans::when_said(&plan.when);
            let state = standing_said(standing);
            let next = listed.next.map(|next| plans::time_said(next, now));
            let about = match (standing, &next) {
                (Standing::Going | Standing::Paused, _) => {
                    [state.unwrap_or_default(), &when].join(" · ")
                }
                (_, Some(next)) => next.clone(),
                (_, None) => when.clone(),
            };
            let spoken = [
                Some(plan.name.clone()),
                state.map(str::to_owned),
                Some(when),
                next,
            ];
            let name = plan.name.clone();
            Row::new(
                format!("plan-{}", plan.name),
                plan.name.clone(),
                &view,
                move |view, cx| {
                    view.plans.show(&name);
                    cx.notify();
                },
            )
            .sign(standing_sign(standing, &palette))
            .about(about)
            .spoken(spoken.into_iter().flatten().collect::<Vec<_>>().join(", "))
            .chosen(shown.as_ref() == Some(&plan.name))
        });
        let making = self.plans.has_form(&None).then(|| {
            Row::new("plan-draft", texts.plan_draft, &view, |view, cx| {
                view.new_plan(None, cx);
            })
            .sign(in_sign(
                Icon::new(IconName::Pencil)
                    .xsmall()
                    .text_color(palette.quiet),
            ))
            .chosen(self.plans.making)
        });
        let loops = self.loops_here(cx);
        let some_loops = !loops.is_empty();
        if listed.is_empty() && !some_loops && making.is_none() {
            return None;
        }
        let loops = loops.into_iter().map(|(id, name, standing)| {
            let shown = text::cut(&text::clean(&name).replace('\n', " "), 80);
            let spoken = format!("{shown}, {standing}");
            Row::new(format!("plans-loop-{id}"), shown, &view, {
                move |view: &mut Self, cx: &mut Context<Self>| {
                    if view.shown_session().is_some_and(|kept| kept.id == id) {
                        view.turn_to(crate::window::PageKind::Conversation, cx);
                    } else {
                        view.go_to(&id, cx);
                    }
                }
            })
            .sign(in_sign(
                Icon::new(IconName::Repeat)
                    .xsmall()
                    .text_color(palette.quiet),
            ))
            .about(standing)
            .spoken(spoken)
        });
        let list = v_flex()
            .w_full()
            .gap(grown(2.))
            .children(making)
            .children(rows)
            .when(some_loops, |list| {
                list.child(heading(texts.plans_loops, &palette))
            })
            .children(loops);
        let add = Key::new("plan-add", texts.plan_new)
            .icon(IconName::Plus)
            .on_click(cx.listener(|view, _, _, cx| view.new_plan(None, cx)));
        let content = v_flex()
            .size_full()
            .gap(px(GAP))
            .py(px(PAD))
            .child(div().child(add))
            .child(div().flex_1().min_h_0().child(ScrollArea::new(
                "plans-list",
                texts.page_plans,
                list,
            )));
        let scale = text_scale(cx);
        let folding = view.clone();
        let side = Slab::new("plans-side", content)
            .min(SIDE_MIN * scale)
            .grow(0.)
            .width(Some(SIDE_WIDTH * scale))
            .folds(texts.page_plans)
            .folded(self.plans.folded.unwrap_or(self.narrow))
            .on_fold(move |folded, _, cx| {
                folding
                    .update(cx, |view, cx| {
                        view.plans.folded = Some(folded);
                        cx.notify();
                    })
                    .ok();
            });
        Some(side)
    }

    /// The page: a form, a plan, or what plans are where there is none.
    pub(in crate::window) fn plans_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let form = self.plans.form();
        let keys = form.map(|form| self.form_keys(form, cx));
        let content = if let Some(form) = form {
            let below = self.low.then(|| self.form_keys(form, cx));
            let form = self.plan_form(form, cx);
            v_flex()
                .gap(px(GAP))
                .child(form)
                .children(below)
                .into_any_element()
        } else {
            match &self.plans.list {
                // It takes a moment: nothing is said that would only flash up.
                None => return div().size_full().into_any_element(),
                Some(Err(reason)) => {
                    let said = fill(texts.plans_unread, &[("reason", &text::clean(reason))]);
                    Notice::new("plans-unread", NoticeTone::Danger, said).into_any_element()
                }
                Some(Ok(_)) => match self.plans.shown() {
                    Some(listed) => self.plan_shown(&listed, cx),
                    None => self.no_plans(cx),
                },
            }
        };
        let content = v_flex()
            .w_full()
            .max_w(grown(PAGE_WIDTH))
            .p(px(PAD))
            .pr(px(PAD + BAR_ROOM))
            .child(content);
        // What is shown says how far it is scrolled: another plan begins at its top.
        let about = match self.plans.form() {
            Some(form) => format!("plans-form-{}", form.about.as_deref().unwrap_or_default()),
            None => {
                let shown = self.plans.shown().map(|listed| listed.plan.name);
                format!("plans-shown-{}", shown.unwrap_or_default())
            }
        };
        let content = ScrollArea::new(SharedString::from(about), texts.page_plans, content);
        v_flex()
            .size_full()
            .pb(px(PILL_ROOM))
            .child(div().flex_1().min_h_0().child(content))
            // In sight however far the form is scrolled; a low window has no room to give them.
            .children(
                keys.filter(|_| !self.low)
                    .map(|keys| keys.px(px(PAD)).pt(px(GAP))),
            )
            .into_any_element()
    }

    /// What plans are for, and some to begin with.
    fn no_plans(&self, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let view = cx.entity().downgrade();
        let ideas = Idea::ALL.into_iter().enumerate().map(|(at, idea)| {
            let (title, task) = idea.said();
            Row::new(format!("plan-idea-{at}"), title, &view, move |view, cx| {
                view.new_plan(Some(idea), cx);
            })
            .about(task)
            .spoken(format!("{title}, {task}"))
        });
        v_flex()
            .w_full()
            .gap(px(GAP))
            .child(
                EmptyState::new(IconName::CalendarClock, texts.plans_none)
                    .lead(texts.plans_none_lead)
                    .key(
                        Key::new("plan-first", texts.plan_new)
                            .primary()
                            .on_click(cx.listener(|view, _, _, cx| view.new_plan(None, cx))),
                    ),
            )
            .child(Card::new().title(texts.plans_ideas).children(ideas))
            .into_any_element()
    }

    /// One plan: what can be done to it, what it does and may, its last runs.
    fn plan_shown(&self, listed: &Listed, cx: &mut Context<Self>) -> AnyElement {
        let (texts, palette) = (t(), Palette::of(cx));
        let plan = &listed.plan;
        let said = self
            .plans
            .said
            .as_ref()
            .filter(|(name, _)| *name == plan.name);
        let said = said.map(|(_, said)| {
            let (tone, words) = match said {
                Ok(words) => (NoticeTone::Info, words),
                Err(words) => (NoticeTone::Danger, words),
            };
            Notice::new("plan-said", tone, words.clone()).closable(
                texts.dismiss,
                cx.listener(|view, _: &ClickEvent, _, cx| {
                    view.plans.said = None;
                    cx.notify();
                }),
            )
        });
        let task = words("plan-task-words", text::clean(&plan.task));
        let runs = if listed.runs.is_empty() {
            div()
                .text_sm()
                .text_color(palette.quiet)
                .child(texts.plan_no_runs)
                .into_any_element()
        } else {
            let rows = listed.runs.iter().map(|run| self.run_row(listed, run, cx));
            v_flex()
                .w_full()
                .gap(grown(2.))
                .children(rows)
                .into_any_element()
        };
        v_flex()
            .w_full()
            .gap(px(GAP))
            .child(self.plan_head(listed, cx))
            .children(said)
            .child(Card::new().title(texts.plan_task).child(task))
            .child(Card::new().child(self.plan_facts(listed, &palette)))
            .child(SectionHeading::new("plan-runs", texts.plan_runs))
            .child(runs)
            .into_any_element()
    }

    /// Its name, how it stands, and its keys.
    fn plan_head(&self, listed: &Listed, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let plan = &listed.plan;
        let badge = match (listed.going, plan.paused) {
            (Some(since), _) => {
                let said = fill(texts.plan_goes, &[("time", &clock(since))]);
                Some(Badge::new(said).tone(BadgeTone::Live))
            }
            (None, true) => Some(Badge::new(texts.plan_paused)),
            (None, false) => None,
        };
        let busy = self.plans.is_busy(&plan.name);
        let view = cx.entity().downgrade();
        let act = |act: fn(&mut Self, &str, &mut Context<Self>)| {
            let (view, name) = (view.clone(), plan.name.clone());
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                view.update(cx, |view, cx| act(view, &name, cx)).ok();
            }
        };
        let run = if listed.going.is_some() {
            Key::new("plan-stop", texts.plan_stop)
                .on_click(act(|view, name, cx| view.stop_plan(name, cx)))
        } else {
            Key::new("plan-run", texts.plan_run)
                .on_click(act(|view, name, cx| view.run_plan(name, cx)))
        };
        let hold = if plan.paused {
            Key::new("plan-resume", texts.plan_resume)
                .on_click(act(|view, name, cx| view.hold_plan(name, false, cx)))
        } else {
            Key::new("plan-pause", texts.plan_pause)
                .on_click(act(|view, name, cx| view.hold_plan(name, true, cx)))
        };
        let change = Key::new("plan-change", texts.plan_change)
            .on_click(act(|view, name, cx| view.change_plan(name, cx)));
        let drop = Key::new("plan-delete", texts.plan_drop)
            .quiet()
            .on_click(act(|view, name, cx| view.ask_drop_plan(name, cx)));
        v_flex()
            .gap(grown(TOGETHER))
            .child(
                h_flex()
                    .flex_wrap()
                    .items_center()
                    .gap(grown(TOGETHER))
                    .child(SectionHeading::new("plan-name", plan.name.clone()))
                    .children(badge.map(|badge| div().mt(grown(BADGE_DROP)).child(badge))),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(grown(TOGETHER))
                    .child(run.disabled(busy))
                    .child(hold.disabled(busy))
                    .child(change.disabled(busy))
                    .child(drop.disabled(busy)),
            )
            .into_any_element()
    }

    /// When, where, with what and how far.
    fn plan_facts(&self, listed: &Listed, palette: &Palette) -> AnyElement {
        // A value that is only words does not break in Schimmer's list: it stands in an element that lets it.
        let value = |words: String| div().min_w_0().w_full().child(words);
        let facts = self.facts_of(listed).into_iter();
        if self.tight {
            // Beside its term a value would have room for a word a line.
            let facts = facts.map(|(term, said)| {
                let term = div().text_xs().text_color(palette.quiet).child(term);
                v_flex().w_full().child(term).child(value(said))
            });
            return v_flex()
                .w_full()
                .gap(grown(TOGETHER))
                .children(facts)
                .into_any_element();
        }
        let list = Facts::new("plan-facts").column(TERMS);
        facts
            .fold(list, |list, (term, said)| list.fact(term, value(said)))
            .into_any_element()
    }

    /// Each with its term.
    fn facts_of(&self, listed: &Listed) -> Vec<(&'static str, String)> {
        let texts = t();
        let plan = &listed.plan;
        let mut facts = vec![(texts.plan_when, plans::when_said(&plan.when))];
        if let Some(next) = listed.next {
            facts.push((texts.plan_next, plans::time_said(next, Utc::now())));
        }
        let folder = |folder: &Path| text::clean(&projects::shown_path(folder, &self.home));
        let engine = format!(
            "{} · {}",
            text::clean(crate::pill::model_shown(&plan.model)),
            text::clean(&plan.provider)
        );
        let may = format!(
            "{} — {}",
            mode_label(plan.mode),
            scheduled::means(plan.mode)
        );
        facts.push((texts.plan_folder, folder(&plan.folder)));
        facts.push((texts.plan_model, engine));
        facts.push((texts.plan_may, may));
        let rules = |rules: &[String]| text::clean(&rules.join(", "));
        if !plan.allow.is_empty() {
            facts.push((texts.plan_allow_short, rules(&plan.allow)));
        }
        if !plan.deny.is_empty() {
            facts.push((texts.plan_deny_short, rules(&plan.deny)));
        }
        if !plan.folders.is_empty() {
            let beside: Vec<String> = plan
                .folders
                .iter()
                .map(|beside| folder(Path::new(beside)))
                .collect();
            facts.push((texts.plan_beside, beside.join(", ")));
        }
        let usd = glut::lang::usd(plan.max_usd, 2);
        let limits = fill(
            texts.plan_limits_said,
            &[("usd", &usd), ("minutes", &plan.max_minutes)],
        );
        let tokens = plan.max_tokens.unwrap_or(schedule::DEFAULT_MAX_TOKENS);
        let tokens = looping::tokens_shown(tokens);
        let tokens = fill(texts.plan_limits_tokens, &[("tokens", &tokens)]);
        facts.push((texts.plan_limits, format!("{limits}, {tokens}")));
        facts
    }

    /// A run: how it ended and what it said; opened, what it was refused and the way to its session.
    fn run_row(&self, listed: &Listed, run: &Record, cx: &mut Context<Self>) -> AnyElement {
        let palette = Palette::of(cx);
        let view = cx.entity().downgrade();
        let open = self.plans.is_open(listed, run);
        let started = run.started;
        let id = format!("plan-run-{}", started.timestamp_millis());
        let sign = if run.outcome.well() {
            in_sign(
                Icon::new(IconName::CircleCheck)
                    .xsmall()
                    .text_color(palette.success),
            )
        } else {
            in_sign(
                Icon::new(IconName::CircleX)
                    .xsmall()
                    .text_color(palette.danger),
            )
        };
        let when = plans::time_said(started, Utc::now());
        let title = if run.outcome.well() {
            when
        } else {
            format!("{when} · {}", run.outcome.said())
        };
        let said = text::clean(&run.said).replace('\n', " ");
        let about = if open || said.is_empty() {
            run_said(run)
        } else {
            said
        };
        let spoken = format!("{title}, {}, {about}", run.outcome.said());
        let name = listed.plan.name.clone();
        let chevron = if open {
            IconName::ChevronDown
        } else {
            IconName::ChevronRight
        };
        let row = Row::new(id.clone(), title, &view, move |view, cx| {
            view.plans.open_run(&name, (!open).then_some(started));
            cx.notify();
        })
        .sign(sign)
        .about(about)
        .spoken(spoken)
        .child(in_sign(
            Icon::new(chevron).xsmall().text_color(palette.quiet),
        ));
        v_flex()
            .w_full()
            .child(row)
            .when(open, |row| {
                row.child(self.run_details(listed, run, &id, cx))
            })
            .into_any_element()
    }

    fn run_details(
        &self,
        listed: &Listed,
        run: &Record,
        id: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (texts, palette) = (t(), Palette::of(cx));
        let said = (!run.said.is_empty()).then(|| {
            words(
                SharedString::from(format!("{id}-said")),
                text::clean(&run.said),
            )
        });
        let unpriced = run.unpriced.then(|| {
            div()
                .text_xs()
                .text_color(palette.quiet)
                .child(texts.run_unpriced)
        });
        // An older Glut's record has the questions without what would let them.
        let refusals: Vec<Refusal> = if run.refusals.is_empty() {
            let asked = run.refused.iter().cloned();
            asked
                .map(|asked| Refusal {
                    asked,
                    allows: Vec::new(),
                })
                .collect()
        } else {
            run.refusals.clone()
        };
        let refused = (!refusals.is_empty()).then(|| {
            let rows = refusals
                .iter()
                .enumerate()
                .map(|(at, refusal)| self.refusal_row(listed, refusal, &format!("{id}-{at}"), cx));
            v_flex()
                .w_full()
                .gap(grown(TOGETHER))
                .child(
                    div()
                        .text_xs()
                        .text_color(palette.quiet)
                        .child(texts.run_refused),
                )
                .children(rows)
        });
        let session = run.session.clone().map(|session| {
            let plan = listed.plan.clone();
            let key = Key::new(SharedString::from(format!("{id}-open")), texts.run_open)
                .small()
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.open_run(&plan, session.clone(), cx);
                }));
            div().child(key)
        });
        v_flex()
            .w_full()
            .pl(grown(RUN_INSET))
            .pr(grown(ROW_PAD_X))
            .pb(grown(ROW_GAP))
            .gap(grown(TOGETHER))
            .text_sm()
            .children(said)
            .children(unpriced)
            .children(refused)
            .children(session)
            .into_any_element()
    }

    /// What a run asked and was refused, with the key that lets the next ones do it.
    fn refusal_row(
        &self,
        listed: &Listed,
        refusal: &Refusal,
        id: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (texts, palette) = (t(), Palette::of(cx));
        let plan = &listed.plan;
        let asked = text::cut(&text::clean(&refusal.asked).replace('\n', " "), ASKED_CELLS);
        let allowed = refusal
            .allows
            .iter()
            .any(|allows| allows.rules.iter().all(|rule| plan.allow.contains(rule)));
        let name = plan.name.clone();
        let id = SharedString::from(id.to_owned());
        let quiet = |sign: Option<IconName>, words: &'static str| {
            h_flex()
                .flex_none()
                .gap(grown(4.))
                .text_xs()
                .text_color(palette.quiet)
                .children(sign.map(|sign| Icon::new(sign).xsmall()))
                .child(words)
                .into_any_element()
        };
        let key = if allowed {
            quiet(Some(IconName::Check), texts.run_allowed)
        } else if refusal.allows.is_empty() {
            quiet(None, texts.run_no_rule)
        } else {
            let refusal = refusal.clone();
            Key::new(id, texts.run_allow)
                .small()
                .disabled(self.plans.is_busy(&plan.name))
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.ask_allow_in_plan(&name, refusal.clone(), cx);
                }))
                .into_any_element()
        };
        let asked = div()
            .min_w_0()
            .font_family(mono_of(cx))
            .text_xs()
            .child(asked);
        if self.tight {
            return v_flex()
                .w_full()
                .items_start()
                .gap(grown(4.))
                .child(asked.w_full())
                .child(key)
                .into_any_element();
        }
        h_flex()
            .w_full()
            .items_start()
            .gap(grown(TOGETHER))
            .child(asked.flex_1())
            .child(key)
            .into_any_element()
    }

    /// Everything a yes lets, rule by rule and whole: the command is the model's, and what stands at its end counts as
    /// what stands at its beginning. First what counts, for a low window shows no more at once.
    pub(super) fn allow_in_plan_body(
        &self,
        asked: &super::Allowing,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let texts = t();
        let quiet = Palette::of(cx).card_quiet;
        let allows = &asked.refusal.allows;
        let rules = allows.get(asked.reach).map(|allows| allows.rules.clone());
        let rules = rules.unwrap_or_default();
        let heavy = rules.iter().any(|rule| scheduled::is_heavy(rule));
        let view = cx.entity().downgrade();
        let reach = (allows.len() > 1).then(|| {
            let name = |(at, allows): (usize, &schedule::Allows)| match at {
                0 => Radio::new(texts.run_allow_exact),
                _ => Radio::new(text::cut(&text::revealed(&allows.label), REACH_CELLS)),
            };
            Radios::new(
                "plan-allow-reach",
                texts.run_allow_reach,
                allows.iter().enumerate().map(name),
            )
            .chosen(asked.reach)
            .on_pick(move |at, _, cx| {
                view.update(cx, |view, cx| view.allow_as_far_as(at, cx))
                    .ok();
            })
        });
        let revealed = |rule: &String| text::revealed(rule);
        let rules = rules.iter().map(revealed).collect();
        v_flex()
            .gap(px(GAP))
            // How far first: it says which rules follow.
            .children(reach)
            .child(div().text_color(quiet).child(texts.run_allow_rules))
            .child(whole_lines(rules, cx))
            .children(heavy.then(|| {
                Notice::new(
                    "plan-allow-heavy",
                    NoticeTone::Warning,
                    texts.run_allow_heavy,
                )
            }))
            .child(Self::end_mark(cx))
            .into_any_element()
    }

    /// How far the yes goes that is being asked for.
    pub(in crate::window) fn allow_as_far_as(&mut self, reach: usize, cx: &mut Context<Self>) {
        if let Some(Question::AllowInPlan(asked)) = &mut self.asking {
            asked.reach = reach;
            self.unread = true;
            // Another yes than the one that was read.
            self.dialog.restart();
            cx.notify();
        }
    }
}
