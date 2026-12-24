//! How the arena shows: a list beside the page — the comparison, a row for each model, the bench —, and what is picked
//! there: the models' numbers beside each other, one's session and changes, or the bench's sets and results.

use std::sync::Arc;

use glut_app::arena::{self, Check, Member, Row as Numbers, State};
use glut_app::bench::{self, Standing};
use glut_app::btw::State as Answer;
use glut_app::worktree::Taking;
use glut_app::{projects, text, tr};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{
    Badge, BadgeTone, Card, DiffView, EmptyState, Facts, Key, Notice, NoticeTone, ScrollArea,
    SectionHeading, Shelf, ShelfRow, Spinner, StepState, Tabs, TextArea, TextField, grown, words,
};
use schimmer::shell::{Palette, Slab, text_scale};

use crate::arena::{Fight, Part, View};
use crate::blank::blank;
use crate::diffs;
use crate::live::Live;
use crate::row::ROW_GAP;
use crate::shelf;
use crate::steps::Outline;
use crate::texts::{fill, t};
use crate::window::{GAP, GlutWindow, PAD, PILL_ROOM, foot_room};

/// The widest the page gets, px: a label and what stands by it are read together.
pub(super) const PAGE_WIDTH: f32 = 720.;
/// The same for the comparison: as many models beside each other as there is room for.
const COMPARE_WIDTH: f32 = 1240.;
/// The room for the scrollbar beside it, px.
const BAR_ROOM: f32 = 14.;
/// The room every sign takes, px: names under one another stay in line; and the dot of a model that works.
const SIGN: f32 = 14.;
const DOT: f32 = 7.;
/// The column of a number's terms, px.
const TERMS: f32 = 110.;
/// The narrowest a model's card gets before the next one stands under it, px.
const CARD_MIN: f32 = 270.;
/// The room between keys that stand together, px.
pub(super) const TOGETHER: f32 = 8.;
/// The rows the follow-up's field shows at least and at most.
pub(super) const MORE_ROWS: (usize, usize) = (2, 8);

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

fn icon(icon: IconName, ink: Hsla) -> Div {
    in_sign(Icon::new(icon).xsmall().text_color(ink))
}

/// How a model stands, by a sign: its form tells, not its colour alone.
fn state_sign(state: &State, palette: &Palette) -> Div {
    match state {
        State::Waiting | State::Building | State::Ready => icon(IconName::Hourglass, palette.quiet),
        State::Working => in_sign(div().size(px(DOT)).rounded_full().bg(palette.accent)),
        State::Done(glut::FinishReason::Answered) => icon(IconName::CircleCheck, palette.success),
        State::Done(_) | State::Aborted(_) => icon(IconName::CircleX, palette.danger),
    }
}

/// The same in words.
fn state_said(state: &State) -> String {
    let texts = t();
    match state {
        State::Waiting | State::Ready => texts.arena_waits.to_owned(),
        State::Building => texts.arena_making.to_owned(),
        State::Working => texts.arena_works.to_owned(),
        State::Done(glut::FinishReason::Answered) => tr!(arena_done).to_owned(),
        State::Done(reason) => glut_app::session::reason(*reason).to_owned(),
        State::Aborted(why) => text::clean(why),
    }
}

/// How long `member` worked, or works by now.
fn time_of(member: &Member) -> Option<String> {
    let going = || {
        Some(
            member
                .began
                .filter(|_| member.state == State::Working)?
                .elapsed(),
        )
    };
    member.took.or_else(going).map(arena::clock)
}

/// `palette` with a card's own ink: what stands on one reads by it.
pub(super) fn on_card(mut palette: Palette) -> Palette {
    (palette.ink, palette.quiet) = (palette.card_ink, palette.card_quiet);
    palette
}

/// Words beside what matters: small and quiet.
pub(super) fn quietly(says: impl Into<SharedString>, palette: &Palette) -> Div {
    div().text_sm().text_color(palette.quiet).child(says.into())
}

/// The key of what leads to `view` in the shelf beside the page.
fn view_key(view: View) -> SharedString {
    match view {
        View::All => "arena-all".into(),
        View::Model(at) => format!("arena-model-{at}").into(),
        View::Bench => "arena-bench".into(),
    }
}

impl GlutWindow {
    /// The list beside the page.
    pub(in crate::window) fn arena_side(&self, cx: &mut Context<Self>) -> Slab {
        let (texts, view) = (t(), cx.entity().downgrade());
        let fight = self.arenas.fight.as_deref();
        let progress = fight.map(|fight| self.progress_said(fight));
        let name = if self.arenas.runs() {
            texts.arena_compare
        } else {
            texts.arena_new
        };
        let all = ShelfRow::new(view_key(View::All), name)
            .icon(IconName::Swords)
            .when_some(progress, ShelfRow::about);
        let members = fight.into_iter().flat_map(|fight| {
            fight.arena.members.iter().enumerate().map(|(at, member)| {
                let name = fight.arena.shown_name(at);
                let said = [Some(state_said(&member.state)), time_of(member)];
                let said: Vec<String> = said.into_iter().flatten().collect();
                let said = said.join(" · ");
                let row = ShelfRow::new(view_key(View::Model(at)), name.clone())
                    .spoken(format!("{name}, {said}"))
                    .tip(format!("{name}\n{said}"))
                    .about(said);
                match &member.state {
                    State::Waiting | State::Building | State::Ready => {
                        row.icon(IconName::Hourglass)
                    }
                    State::Working => row.state(StepState::Running),
                    State::Done(glut::FinishReason::Answered) => row.state(StepState::Done),
                    State::Done(_) | State::Aborted(_) => row.state(StepState::Failed),
                }
            })
        });
        let models = fight.map_or(0, |fight| fight.arena.members.len());
        let bench = self.arenas.bench.as_ref().map(bench_said);
        let bench = ShelfRow::new(view_key(View::Bench), texts.bench)
            .icon(IconName::ListChecks)
            .when_some(bench, ShelfRow::about);
        let (picking, folding) = (view.clone(), view);
        let on_pick = move |key: &SharedString, _: &mut Window, cx: &mut App| {
            let mut views = [View::All, View::Bench]
                .into_iter()
                .chain((0..models).map(View::Model));
            if let Some(there) = views.find(|there| view_key(*there) == *key) {
                picking
                    .update(cx, |view, cx| view.show_arena(there, cx))
                    .ok();
            }
        };
        let on_fold = move |folded, _: &mut Window, cx: &mut App| {
            folding
                .update(cx, |view, cx| {
                    view.arenas.folded = Some(folded);
                    cx.notify();
                })
                .ok();
        };
        let side = Shelf::new("arena-side", texts.page_arena)
            .rows([all])
            .rows(members)
            .rows([bench])
            .chosen(Some(view_key(self.arena_view())))
            .on_pick(on_pick);
        let folded = self.arenas.folded.unwrap_or(self.narrow);
        shelf::beside("arena-side", texts.page_arena, side, folded, on_fold, cx)
    }

    /// What the page shows: a model's only while there is that model.
    fn arena_view(&self) -> View {
        let models = self.arenas.fight.as_ref();
        let models = models.map_or(0, |fight| fight.arena.members.len());
        match self.arenas.view {
            View::Model(at) if at >= models => View::All,
            view => view,
        }
    }

    /// "2 of 3 done", or what is read once they are.
    fn progress_said(&self, fight: &Fight) -> String {
        let texts = t();
        if fight.arena.compared {
            return match fight.arena.taken {
                Some(_) => texts.arena_was_taken.to_owned(),
                None => tr!(arena_done).to_owned(),
            };
        }
        let of = fight.arena.members.len();
        fill(texts.arena_progress, &[("n", &fight.done()), ("of", &of)])
    }

    /// The page.
    pub(in crate::window) fn arena_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let shown = self.arena_view();
        let fight = self.arenas.fight.as_deref();
        if let (View::Model(at), Some(fight)) = (shown, fight) {
            return self.model_page(fight, at, cx);
        }
        let mut keys = None;
        let content = match (shown, fight) {
            (View::Bench, _) => self.bench_page(cx),
            (_, Some(fight)) => self.compare_page(fight, cx),
            _ if self.arenas.runs() || self.arenas.bench.is_some() => self.arena_begins(cx),
            _ => {
                keys = Some(self.arena_form_keys(cx));
                self.arena_form(cx)
            }
        };
        let below = if self.low { keys.take() } else { None };
        let content = v_flex()
            .w_full()
            .max_w(grown(if shown == View::All && fight.is_some() {
                COMPARE_WIDTH
            } else {
                PAGE_WIDTH
            }))
            .p(px(PAD))
            .pr(px(PAD + BAR_ROOM))
            .gap(px(GAP))
            .children(self.arena_said(cx))
            .child(content)
            .children(below);
        // What is shown says how far it is scrolled: another view begins at its top.
        let about = SharedString::from(format!("arena-{shown:?}-{}", fight.is_some()));
        let content = ScrollArea::new(about, texts.page_arena, content);
        v_flex()
            .size_full()
            .pb(px(foot_room(keys.is_some())))
            .child(div().flex_1().min_h_0().child(content))
            // In sight however far the form is scrolled; a low window has no room to give them.
            .children(keys.map(|keys| keys.px(px(PAD)).pt(px(GAP))))
            .into_any_element()
    }

    /// What came of the last thing done.
    fn arena_said(&self, cx: &mut Context<Self>) -> Option<Notice> {
        let (tone, says) = match self.arenas.said.as_ref()? {
            Ok(says) => (NoticeTone::Success, says),
            Err(says) => (NoticeTone::Danger, says),
        };
        let gone = cx.listener(|view, _: &ClickEvent, _, cx| {
            view.arenas.said = None;
            cx.notify();
        });
        Some(Notice::new("arena-said", tone, says.clone()).closable(t().dismiss, gone))
    }

    /// Git makes what it begins with.
    fn arena_begins(&self, cx: &mut Context<Self>) -> AnyElement {
        let (texts, palette) = (t(), Palette::of(cx));
        let bench = self.arenas.bench.as_ref().map(bench_said);
        v_flex()
            .gap(px(GAP))
            .child(
                h_flex()
                    .gap(grown(TOGETHER))
                    .child(Spinner::new("arena-begins", texts.arena_begins))
                    .child(quietly(texts.arena_begins, &palette)),
            )
            .children(bench.map(|said| quietly(said, &palette)))
            .when(self.arenas.bench.is_some(), |page| {
                page.child(h_flex().child(self.end_key(cx)))
            })
            .into_any_element()
    }

    /// Ends the arena, asked first.
    fn end_key(&self, cx: &mut Context<Self>) -> Key {
        let label = if self.arenas.bench.is_some() {
            t().bench_end
        } else {
            t().arena_end
        };
        Key::new("arena-end-key", label)
            .quiet()
            .on_click(cx.listener(|view, _, _, cx| {
                // Nothing to end is nothing to ask about.
                view.ask_end(cx).ok();
            }))
    }

    /// The models beside each other.
    fn compare_page(&self, fight: &Fight, cx: &mut Context<Self>) -> AnyElement {
        let (texts, palette) = (t(), on_card(Palette::of(cx)));
        let arena = &fight.arena;
        let (rows, running) = if fight.rows.is_empty() {
            (arena::rows(arena, &fight.spent(), &[]), true)
        } else {
            (fight.rows.clone(), false)
        };
        let best = arena::best(&rows);
        let cards = rows.iter().enumerate();
        let cards = cards.map(|(at, row)| self.model_card(fight, at, row, best, running, cx));
        let cards: Vec<AnyElement> = cards.collect();
        let minutes = arena.time_limit.as_secs() / 60;
        let usd = glut::lang::usd(arena.cost_limit, 2);
        let limits = fill(texts.arena_limits, &[("minutes", &minutes), ("usd", &usd)]);
        let task = v_flex()
            .w_full()
            .gap(grown(TOGETHER))
            .child(words("arena-task-words", text::clean(&arena.task)))
            .when(arena.rounds > 1, |task| {
                task.child(quietly(texts.arena_followed, &palette))
                    .child(words("arena-more-words", text::clean(&arena.prompt)))
            })
            .child(quietly(limits, &palette));
        let title = match &self.arenas.bench {
            Some(bench) => bench_said(bench),
            None => texts.arena_compare.to_owned(),
        };
        let badge =
            (!arena.compared).then(|| Badge::new(self.progress_said(fight)).tone(BadgeTone::Live));
        v_flex()
            .w_full()
            .gap(px(GAP))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(grown(TOGETHER))
                    .child(SectionHeading::new("arena-title", title))
                    .children(badge),
            )
            .child(self.compare_keys(fight, cx))
            .children(self.more_card(fight, cx))
            .children(self.check_card(fight, cx))
            .children(self.comment_card(fight, cx))
            .child(
                div()
                    .w_full()
                    .grid()
                    .grid_cols(self.cards_beside(rows.len(), cx))
                    .gap(px(GAP))
                    .children(cards),
            )
            .child(Card::new().title(texts.arena_task).child(task))
            .into_any_element()
    }

    /// How many of `count` cards stand beside each other in the page's room: four as two and two, not three and one.
    fn cards_beside(&self, count: usize, cx: &App) -> u16 {
        let scale = text_scale(cx);
        let room = (self.page_width - 2. * PAD - BAR_ROOM).min(COMPARE_WIDTH * scale);
        let fits = ((room + GAP) / (CARD_MIN * scale + GAP)) as usize;
        match fits.clamp(1, count.max(1)) {
            3 if count == 4 => 2,
            beside => beside as u16,
        }
    }

    /// What can be done with all of them.
    fn compare_keys(&self, fight: &Fight, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let arena = &fight.arena;
        let free = self.arenas.bench.is_none() && arena.compared;
        let busy = fight.doing.is_some();
        let checks = arena.checks.contains(&Check::Running);
        let more = Key::new("arena-more", texts.arena_more)
            .disabled(busy || checks)
            .on_click(cx.listener(|view, _, _, cx| view.write_more(cx)));
        let check = Key::new("arena-check", texts.arena_check)
            .disabled(busy || checks)
            .on_click(cx.listener(|view, _, _, cx| view.write_check(cx)));
        let judge = Key::new("arena-judge", texts.arena_judge)
            .disabled(self.live_shown().is_none())
            .on_click(cx.listener(|view, _, _, cx| {
                if let Err(reason) = view.judge(cx) {
                    view.arenas.said = Some(Err(reason));
                }
                cx.notify();
            }));
        h_flex()
            .flex_wrap()
            .gap(grown(TOGETHER))
            .when(free && arena.taken.is_none(), |keys| keys.child(more))
            .when(free, |keys| keys.child(check))
            .when(
                free && arena.taken.is_some() && fight.comment.is_none(),
                |keys| keys.child(judge),
            )
            .child(self.end_key(cx))
            .into_any_element()
    }

    /// One model: how it stands, its numbers, the way to its session and its changes.
    fn model_card(
        &self,
        fight: &Fight,
        at: usize,
        row: &Numbers,
        best: [Option<usize>; 3],
        running: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (texts, palette) = (t(), on_card(Palette::of(cx)));
        let member = &fight.arena.members[at];
        let over = member.state.over();
        let taken = fight.arena.taken == Some(at);
        let head = h_flex()
            .w_full()
            .items_start()
            .gap(grown(ROW_GAP))
            .child(state_sign(&member.state, &palette))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(words(("arena-name", at), row.name.clone())),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap(grown(TOGETHER))
                            .child(quietly(state_said(&member.state), &palette))
                            .when(taken, |said| {
                                said.child(Badge::new(texts.arena_was_taken).tone(BadgeTone::Quiet))
                            }),
                    ),
            );
        // The best of a number is told once all have theirs.
        let value = |said: String, wins: bool| {
            h_flex()
                .flex_wrap()
                .min_w_0()
                .w_full()
                .gap(grown(TOGETHER))
                .child(div().min_w_0().child(said))
                .when(wins && !running, |value| {
                    value.child(Badge::new(texts.arena_best))
                })
        };
        let wins = |of: usize| best[of] == Some(at);
        let cost = row
            .dollars
            .map_or_else(|| "—".to_owned(), |usd| glut::lang::usd(usd, 2));
        let time = time_of(member).unwrap_or_else(|| "—".to_owned());
        let used = text::tokens(row.token_count);
        let began = member.began.is_some();
        let mut facts = Facts::new(("arena-facts", at)).column(TERMS);
        if began {
            facts = facts
                .fact(texts.arena_time, value(time, wins(0)))
                .fact(texts.arena_cost, value(cost, wins(1)))
                .fact(texts.arena_used, value(used, wins(2)))
                .fact(texts.arena_calls, value(row.calls.clone(), false));
        }
        if !running && !row.changed.is_empty() {
            facts = facts.fact(texts.arena_changes, value(row.changed.clone(), false));
        }
        if let Some(check) = check_value(fight, at, &palette) {
            facts = facts.fact(texts.arena_check, check);
        }
        Card::new()
            .min_w_0()
            .child(
                v_flex()
                    .w_full()
                    .flex_1()
                    .gap(px(GAP))
                    .child(head)
                    .when(began || over, |card| card.child(facts))
                    .child(div().flex_1())
                    .child(self.model_keys(fight, at, cx)),
            )
            .into_any_element()
    }

    /// The way to a model's session and changes, and the owner's pick.
    fn model_keys(&self, fight: &Fight, at: usize, cx: &mut Context<Self>) -> Div {
        let texts = t();
        let to = |part: Part| {
            cx.listener(move |view: &mut Self, _: &ClickEvent, _, cx| {
                view.arenas.part = part;
                view.show_arena(View::Model(at), cx);
            })
        };
        let (talk, changes) = (to(Part::Talk), to(Part::Changes));
        let key = |of: &'static str, label: &'static str| Key::new((of, at), label).small();
        h_flex()
            .flex_wrap()
            .gap(grown(TOGETHER))
            .when(fight.live(at).is_some(), |keys| {
                keys.child(key("arena-look", texts.arena_talk).on_click(talk))
            })
            .when(!fight.changes.is_empty(), |keys| {
                keys.child(key("arena-changes", texts.arena_changes).on_click(changes))
            })
            .children(self.take_key(fight, at, cx).map(Key::small))
            .children(Self::back_key(fight, at, cx).map(Key::small))
    }

    /// Puts the folder back to how it was before the changes of the model at `at` went in, asked first.
    fn back_key(fight: &Fight, at: usize, cx: &mut Context<Self>) -> Option<Key> {
        let may = fight.arena.taken == Some(at) && fight.arena.before.is_some();
        may.then(|| {
            Key::new(("arena-back", at), t().undo)
                .disabled(fight.doing.is_some())
                .on_click(cx.listener(|view, _, _, cx| {
                    if let Err(reason) = view.ask_put_back(cx) {
                        view.arenas.said = Some(Err(text::sentence(&reason)));
                    }
                    cx.notify();
                }))
        })
    }

    /// Takes the changes of the model at `at`, asked first.
    fn take_key(&self, fight: &Fight, at: usize, cx: &mut Context<Self>) -> Option<Key> {
        let may = self.arenas.bench.is_none() && fight.may_be_taken(at);
        may.then(|| {
            Key::new(("arena-take", at), t().arena_take)
                .disabled(fight.doing.is_some())
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Err(reason) = view.ask_take(at, cx) {
                        view.arenas.said = Some(Err(text::sentence(&reason)));
                    }
                    cx.notify();
                }))
        })
    }

    /// The follow-up being written.
    fn more_card(&self, fight: &Fight, cx: &mut Context<Self>) -> Option<Card> {
        let (texts, palette) = (t(), on_card(Palette::of(cx)));
        let field = fight.more.as_ref()?;
        let sends = Key::new("arena-more-send", texts.arena_send)
            .primary()
            .on_click(cx.listener(|view, _, _, cx| view.send_more(cx)));
        Some(
            Card::new()
                .title(texts.arena_more)
                .child(TextArea::new(field).name(texts.arena_more))
                .child(quietly(texts.arena_more_help, &palette))
                .child(self.field_keys(sends, "arena-more-no", cx)),
        )
    }

    /// The command the copies are checked with.
    fn check_card(&self, fight: &Fight, cx: &mut Context<Self>) -> Option<Card> {
        let (texts, palette) = (t(), on_card(Palette::of(cx)));
        let field = fight.check.as_ref()?;
        let runs = Key::new("arena-check-run", texts.arena_check_run)
            .primary()
            .on_click(cx.listener(|view, _, _, cx| view.run_check(cx)));
        Some(
            Card::new()
                .title(texts.arena_check)
                .child(TextField::new(field).name(texts.arena_check))
                .child(quietly(texts.arena_check_help, &palette))
                .child(self.field_keys(runs, "arena-check-no", cx)),
        )
    }

    fn field_keys(&self, does: Key, cancel: &'static str, cx: &mut Context<Self>) -> Div {
        h_flex().flex_wrap().gap(grown(TOGETHER)).child(does).child(
            Key::new(cancel, t().cancel)
                .on_click(cx.listener(|view, _, _, cx| view.drop_arena_fields(cx))),
        )
    }

    /// What the model of the owner's session says of the solutions.
    fn comment_card(&self, fight: &Fight, cx: &mut Context<Self>) -> Option<Card> {
        let (texts, palette) = (t(), on_card(Palette::of(cx)));
        let comment = &fight.comment.as_ref()?.answer;
        let drawing = self.drawing(false, cx.entity().downgrade(), cx);
        let content = match comment.state {
            Answer::Failed => {
                let says = text::sentence(&tr!(btw_failed, reason = comment.why));
                div()
                    .text_color(palette.danger)
                    .child(words("arena-comment-why", says))
            }
            Answer::Asking if comment.answer.is_empty() => h_flex()
                .gap(grown(TOGETHER))
                .child(Spinner::new("arena-comment-sign", tr!(btw_waiting)))
                .child(quietly(tr!(btw_waiting), &palette)),
            _ => div().child(drawing.markdown("arena-comment".into(), &comment.answer)),
        };
        Some(
            Card::new()
                .title(texts.arena_judge_title)
                .child(content.w_full()),
        )
    }

    /// One model's session, or what it changed.
    fn model_page(&self, fight: &Fight, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let (texts, palette) = (t(), Palette::of(cx));
        let member = &fight.arena.members[at];
        let part = self.arenas.part;
        let picking = cx.entity().downgrade();
        let mut tabs = Tabs::new("arena-part", [texts.arena_talk, texts.arena_changes])
            .name(texts.arena_part)
            .chosen(usize::from(part == Part::Changes))
            .on_pick(move |at, _, cx| {
                let part = if at == 0 { Part::Talk } else { Part::Changes };
                picking
                    .update(cx, |view, cx| {
                        view.arenas.part = part;
                        cx.notify();
                    })
                    .ok();
            });
        if let Some(Ok(changes)) = fight.changes.get(at) {
            tabs = tabs.count(1, changes.files.to_string());
        }
        let said = [Some(state_said(&member.state)), time_of(member)];
        let said: Vec<String> = said.into_iter().flatten().collect();
        let head = h_flex()
            .flex_wrap()
            .items_center()
            .gap(grown(TOGETHER))
            .child(state_sign(&member.state, &palette).mt_0())
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(words("arena-model-name", fight.arena.shown_name(at))),
            )
            .child(quietly(said.join(" · "), &palette))
            .child(div().flex_1())
            .children(self.take_key(fight, at, cx).map(Key::small));
        let content = match part {
            Part::Talk => self.model_talk(fight, at, cx),
            Part::Changes => self.model_changes(fight, at),
        };
        let page = v_flex()
            .size_full()
            .p(px(PAD))
            .pb(px(PILL_ROOM))
            .gap(px(GAP))
            .child(head)
            .children(self.arena_said(cx))
            .child(tabs)
            .child(div().flex_1().min_h_0().child(content));
        crate::look::reading(page, cx).into_any_element()
    }

    /// What the model at `at` did, as any session reads.
    fn model_talk(&self, fight: &Fight, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(live) = fight.live(at) else {
            let said = match &fight.arena.members[at].state {
                State::Aborted(why) => text::sentence(&text::clean(why)),
                _ => t().arena_talk_later.to_owned(),
            };
            return blank(IconName::MessageSquare, said);
        };
        let outline = Outline::of(&live.talk, self.thinking);
        let drawing = self.drawing_model(live, cx.entity().downgrade(), cx);
        let keys = outline.keys().collect();
        let says = drawing.says(&live.talk);
        let log = self.chat_log(
            format!("arena-{}-{at}", fight.arena.stamp),
            keys,
            says,
            &fight.places[at].0,
            move |shown, entry, view, cx| {
                let live = shown.arenas.fight.as_ref()?.live(at)?;
                let drawing = shown.drawing_model(live, view, cx);
                Some(drawing.entry(&live.talk, &outline, entry))
            },
            cx,
        );
        div().size_full().child(log).into_any_element()
    }

    fn model_changes(&self, fight: &Fight, at: usize) -> AnyElement {
        let texts = t();
        match fight.changes.get(at) {
            None => blank(IconName::FileDiff, texts.arena_changes_later),
            Some(Err(reason)) => blank(IconName::CircleX, text::sentence(&text::clean(reason))),
            Some(Ok(changes)) if changes.files == 0 => {
                blank(IconName::FileDiff, texts.arena_no_changes)
            }
            Some(Ok(changes)) => {
                let id = format!(
                    "arena-diff-{}-{}-{at}",
                    fight.arena.stamp, fight.arena.rounds
                );
                let rows = Arc::clone(&changes.rows);
                DiffView::new(SharedString::from(id), texts.arena_changes, rows)
                    .wraps(true)
                    .track(&fight.places[at].1)
                    .words(diffs::words())
                    .into_any_element()
            }
        }
    }

    /// Every file that would be written, its name whole: the owner's yes covers what stands here.
    pub(super) fn taken_files(
        &self,
        taking: &Taking,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (texts, palette) = (t(), Palette::of(cx));
        let folder = self.arenas.fight.as_ref();
        let folder = folder.and_then(|fight| fight.arena.repo.as_ref());
        let folder = folder.map(|repo| projects::shown_path(&repo.top, &self.home));
        let folder = text::clean(&folder.unwrap_or_default());
        let named = |of: &'static str, files: &[String]| {
            let files: Vec<String> = files.iter().map(|file| text::revealed(file)).collect();
            div()
                .w_full()
                .font_family(crate::window::mono_of(cx))
                .child(words(of, files.join("\n")))
        };
        let (written, gone, runs) = (taking.written(), &taking.deleted, &taking.executable);
        let left = taking.left_out_line();
        v_flex()
            .w_full()
            .gap(grown(TOGETHER))
            // First: it may be the owner's own.
            .when(!gone.is_empty(), |body| {
                body.child(texts.arena_take_deletes)
                    .child(named("arena-take-deletes", gone).text_color(palette.danger))
            })
            .when(!written.is_empty(), |body| {
                body.child(fill(texts.arena_take_about, &[("folder", &folder)]))
                    .child(named("arena-take-files", &written))
            })
            .when(!runs.is_empty(), |body| {
                body.child(quietly(texts.arena_take_runs, &palette))
                    .child(named("arena-take-runs", runs))
            })
            .when(!left.is_empty(), |body| {
                body.child(quietly(
                    fill(texts.arena_take_leaves, &[("files", &left)]),
                    &palette,
                ))
            })
            .child(quietly(texts.arena_take_kept, &palette))
            .child(Self::end_mark(cx))
    }

    /// The bench: its sets, each to be run on the models picked, and how the models did so far.
    fn bench_page(&self, cx: &mut Context<Self>) -> AnyElement {
        let (texts, palette) = (t(), Palette::of(cx));
        // It takes a moment: nothing is said that would only flash up.
        let Some(sets) = self.arenas.sets.as_deref() else {
            return div().into_any_element();
        };
        if sets.sets.is_empty() && sets.standings.is_empty() {
            let lead = fill(texts.bench_none_lead, &[("root", &sets.root)]);
            let state = EmptyState::new(IconName::ListChecks, texts.bench_none)
                .lead(format!("{}\n\n{lead}", texts.bench_lead));
            return Card::new().child(state).into_any_element();
        }
        let running = self.arenas.bench.as_ref().map(|bench| {
            h_flex()
                .flex_wrap()
                .gap(grown(TOGETHER))
                .child(Badge::new(bench_said(bench)).tone(BadgeTone::Live))
                .child(self.end_key(cx))
        });
        let picks = self.arenas.bench.is_none() && !sets.sets.is_empty();
        let picks = picks.then(|| self.bench_picks(cx));
        let shown = sets.sets.iter().enumerate();
        let shown = shown.map(|(at, (name, tasks))| {
            let (says, ink) = match tasks {
                Ok(tasks) => (text::clean(&tasks.join(", ")), palette.card_quiet),
                // Its first word is a task's name: it stays as it is written.
                Err(reason) => (text::clean(reason), palette.danger),
            };
            let set = name.clone();
            let start = Key::new(("bench-start", at), texts.bench_start)
                .small()
                .disabled(tasks.is_err() || self.arenas.runs() || self.arenas.bench.is_some())
                .on_click(cx.listener(move |view, _, _, cx| view.start_bench(&set, cx)));
            h_flex()
                .w_full()
                .items_start()
                .gap(grown(TOGETHER))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(text::clean(name))
                        .child(div().text_sm().text_color(ink).child(says)),
                )
                .child(start)
        });
        let shown: Vec<Div> = shown.collect();
        let results = sets.standings.iter().enumerate();
        let results = results.map(|(at, standing)| standing_card(at, standing, &on_card(palette)));
        v_flex()
            .w_full()
            .gap(px(GAP))
            .child(SectionHeading::new("bench-title", texts.bench))
            .child(quietly(texts.bench_lead, &palette))
            .children(running)
            .children(picks)
            .when(!shown.is_empty(), |page| {
                page.child(Card::new().title(texts.bench_sets).children(shown))
            })
            .child(SectionHeading::new("bench-results", texts.bench_results))
            .when(sets.standings.is_empty(), |page| {
                page.child(quietly(texts.bench_no_results, &palette))
            })
            .children(results)
            .into_any_element()
    }

    /// The running session in the window, if there is one.
    pub(in crate::window) fn live_shown(&self) -> Option<&Live> {
        match &self.stage {
            crate::window::Stage::Talking(live) => Some(live),
            _ => None,
        }
    }
}

/// "Task 2 of 6: parse the date".
fn bench_said(bench: &bench::Bench) -> String {
    let n = bench.total - bench.left.len();
    let task = bench
        .current
        .as_ref()
        .map(|(task, _)| text::clean(&task.name));
    fill(
        t().bench_progress,
        &[
            ("n", &n.max(1)),
            ("of", &bench.total),
            ("task", &task.unwrap_or_else(|| text::clean(&bench.set))),
        ],
    )
}

/// What the check said of the copy at `at`; `None` where none ran.
fn check_value(fight: &Fight, at: usize, palette: &Palette) -> Option<Div> {
    let texts = t();
    let (sign, says) = match fight.arena.checks[at] {
        Check::None => return None,
        Check::Running => {
            let dot = in_sign(div().size(px(DOT)).rounded_full().bg(palette.accent));
            (dot, texts.arena_checks)
        }
        Check::Passed => (
            icon(IconName::CircleCheck, palette.success),
            texts.arena_passed,
        ),
        Check::Failed => (icon(IconName::CircleX, palette.danger), texts.arena_failed),
    };
    let why = fight.arena.check_said[at].as_deref();
    Some(
        v_flex()
            .w_full()
            .min_w_0()
            .child(h_flex().gap(grown(ROW_GAP)).child(sign.mt_0()).child(says))
            .children(why.map(|why| quietly(text::clean(why), palette))),
    )
}

/// How the models did in a set, the best first.
fn standing_card(at: usize, standing: &Standing, palette: &Palette) -> Card {
    let texts = t();
    let free = standing.set == bench::FREE;
    let title = if free {
        texts.bench_free.to_owned()
    } else {
        text::clean(&standing.set)
    };
    let models = standing.models.iter().enumerate().map(|(place, model)| {
        let said = if free {
            fill(texts.bench_wins, &[("n", &model.passed)])
        } else {
            let passed = [
                ("passed", &model.passed as &dyn std::fmt::Display),
                ("runs", &model.runs),
            ];
            fill(texts.bench_passed, &passed)
        };
        let numbers = [&model.time, &model.cost, &model.tokens];
        let numbers = numbers.map(String::as_str).join(" · ");
        h_flex()
            .w_full()
            .items_start()
            .gap(grown(ROW_GAP))
            .child(
                quietly(format!("{}.", place + 1), palette)
                    .flex_none()
                    .w(grown(SIGN * 1.5)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(words(("bench-model", at * 100 + place), model.name.clone()))
                    .when(!free, |said| said.child(quietly(numbers, palette))),
            )
            .child(div().flex_none().text_sm().child(said))
    });
    let failed = standing.failed.iter().map(|failed| {
        quietly(
            format!("{} · {}: {}", failed.task, failed.model, failed.why),
            palette,
        )
    });
    let failed: Vec<Div> = failed.collect();
    Card::new()
        .title(title)
        .children(models)
        .when(!failed.is_empty(), |card| {
            card.child(quietly(texts.bench_failed, palette))
                .children(failed)
        })
}
