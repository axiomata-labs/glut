//! The owner's team (`/team`) in the window: the dialog it is chosen in, its start and its end, and over the field
//! where its task stands and who does what. What a team is and does is `glut_app::squad`'s and `glut_app::team`'s.

use glut_app::mail::Delivered;
use glut_app::prefs::{self, Prefs};
use glut_app::squad::{
    self, Asks, Choice, Critic, MOST_BUILDERS, Part, Place, Row as Line, Runs, Squad, Stage as At,
    Station, View, Way, Word,
};
use glut_app::team::Agent as _;
use glut_app::text::{self, Tone};
use glut_app::tr;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{Choice as Pick, Dialog, Key, Notice, NoticeTone, SettingRow, Switch, grown};
use schimmer::shell::{Palette, text_scale};

use super::behind::state_of;
use super::commands::Question;
use super::{GlutWindow, PAD, abreast};
use crate::live::Live;
use crate::overview::{runs_on, stands_as};
use crate::panel::State;
use crate::row::{ROW_GAP, ROW_PAD_X as ROW_PAD, Row};
use crate::steps::{BAR_ROOM, READING_WIDTH, doing};
use crate::supply::{Supplying, Target};
use crate::texts::{fill, t};

/// The room between the stations, between the cards, and between the lines of the band, px.
const STATIONS_GAP: f32 = 12.;
const CARDS_GAP: f32 = 6.;
/// The least width of a member's card, px, and the most its model and cost take of it.
const CARD_LEAST: f32 = 210.;
const CARD_MODEL: f32 = 110.;
/// The corner of a card, px.
const CARD_CORNER: f32 = 10.;
/// The side of a station's dot, px, and how faint one is that this task passes over.
const DOT: f32 = 7.;
const PASSED_OVER: f32 = 0.5;
/// The most cells of the task in the dialog, and of what a member does on its card.
const TASK_CELLS: usize = 160;
const DOES_CELLS: usize = 80;

/// The team being chosen.
pub(super) struct Teaming {
    /// The session it is chosen in, by its seat.
    lead: u64,
    choice: Choice,
    /// What it begins with.
    task: Option<String>,
    /// Why it did not start, or could not be kept.
    pub(super) fault: Option<String>,
}

/// The team that is asked about before it ends with something to lose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Ending {
    lead: u64,
    /// Another one begins in its place.
    starts: bool,
}

impl GlutWindow {
    /// `/team`, and what followed it.
    pub(super) fn team_command(
        &mut self,
        rest: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(lead) = self.live().map(|live| live.seat.id) else {
            return Ok(());
        };
        match Asks::read(rest) {
            Asks::Choose(task) => self.choose_team(lead, task, cx),
            Asks::End => self.ask_team_end(self.team.lead_of(lead), cx),
            Asks::Word(word) => self.team_word(lead, word, cx),
        }
    }

    /// The team session `lead` leads.
    fn team_of(&self, lead: u64) -> Option<&Squad> {
        self.team.squad_of(lead).filter(|squad| squad.lead == lead)
    }

    /// The dialog — or, with a team there and nothing under way, the `task` for it at once.
    fn choose_team(
        &mut self,
        lead: u64,
        task: Option<String>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if let Some(task) = &task
            && self.team_of(lead).is_some()
        {
            if self.team.squad_at_work(lead) {
                return Err(tr!(squad_at_work).into());
            }
            self.team.gives_task(lead, task.clone());
            self.tasks_begin(cx);
            return Ok(());
        }
        self.teaming = Some(Teaming {
            lead,
            choice: Prefs::load(&self.home).team.unwrap_or_default().tidy(),
            task,
            fault: None,
        });
        self.supply(Supplying::Team, cx);
        Ok(())
    }

    /// Changes the choice, which is kept at once.
    pub(super) fn turn_team(&mut self, turns: impl FnOnce(&mut Choice), cx: &mut Context<Self>) {
        let Some(teaming) = &mut self.teaming else {
            return;
        };
        turns(&mut teaming.choice);
        teaming.fault = prefs::set_team(&self.home, &teaming.choice).err();
        cx.notify();
    }

    /// The model the owner picked for `part`.
    pub(super) fn take_part_model(
        &mut self,
        part: Part,
        (provider, model): (String, String),
        cx: &mut Context<Self>,
    ) {
        let on = Some(Runs { provider, model });
        self.turn_team(|choice| choice.set_runs(part, on), cx);
    }

    /// The model the finder shows first for `part`: the one it runs on.
    pub(super) fn part_runs(&self, part: Part) -> Option<(String, String)> {
        let on = self.teaming.as_ref()?.choice.runs(part)?;
        Some((on.provider.clone(), on.model.clone()))
    }

    /// The dialog's yes: the team that is chosen begins; one that is here and has something to lose is asked about
    /// first.
    pub(super) fn begin_team(&mut self, cx: &mut Context<Self>) {
        let Some(lead) = self.teaming.as_ref().map(|teaming| teaming.lead) else {
            return self.drop_supply(cx);
        };
        if self.team.squad_at_work(lead) {
            return;
        }
        if self.team.squad_would_lose(lead) {
            self.supplying = None;
            self.ask_owner(Question::EndsTeam(Ending { lead, starts: true }));
            return cx.notify();
        }
        self.start_team(cx);
    }

    fn start_team(&mut self, cx: &mut Context<Self>) {
        let Some(Teaming { lead, choice, .. }) = &self.teaming else {
            return;
        };
        let (lead, choice) = (*lead, choice.clone());
        let started = self.with_team(cx, |team, agents, standing| {
            team.starts_squad(agents, lead, choice.clone(), standing)
        });
        if let Err(reason) = started {
            // The task stays with it, for another try.
            if let Some(teaming) = &mut self.teaming {
                teaming.fault = Some(tr!(squad_not_started, reason = reason));
            }
            if self.supplying.is_none() {
                self.supply(Supplying::Team, cx);
            }
            return cx.notify();
        }
        let task = self.teaming.take().and_then(|teaming| teaming.task);
        if matches!(self.supplying, Some(Supplying::Team)) {
            self.drop_supply(cx);
        }
        let mut said = choice.comes();
        if task.is_some() && choice.way == Way::Free {
            said = format!("{said}\n{}", tr!(squad_task_waits));
        }
        self.tell_lead(lead, said);
        if let Some(task) = task {
            self.team.gives_task(lead, task);
        }
        self.sync_team(cx);
        self.tasks_begin(cx);
        cx.notify();
    }

    /// The owner ends the team session `lead` leads: asked first where something goes with it.
    fn ask_team_end(&mut self, lead: u64, cx: &mut Context<Self>) -> Result<(), String> {
        if self.team_of(lead).is_none() {
            return Err(tr!(squad_none).into());
        }
        if self.team.squad_would_lose(lead) {
            self.ask_owner(Question::EndsTeam(Ending {
                lead,
                starts: false,
            }));
        } else {
            self.end_team(lead, cx);
        }
        cx.notify();
        Ok(())
    }

    pub(super) fn end_team(&mut self, lead: u64, cx: &mut Context<Self>) {
        if self.with_team(cx, |team, agents, _| team.ends_squad(agents, lead)) {
            self.tell_lead(lead, tr!(squad_ended).to_owned());
        }
        self.sync_team(cx);
        cx.notify();
    }

    pub(super) fn ends_team_answer(&mut self, ends: bool, cx: &mut Context<Self>) {
        let Some(Question::EndsTeam(ending)) = self.asking.take() else {
            return;
        };
        cx.notify();
        match (ends, ending.starts) {
            (true, true) => self.start_team(cx),
            (true, false) => self.end_team(ending.lead, cx),
            // Back to the choice, with the task in it.
            (false, true) if self.teaming.is_some() => self.supply(Supplying::Team, cx),
            (false, _) => {}
        }
    }

    pub(super) fn ends_team_dialog(cx: &mut Context<Self>) -> Dialog {
        Dialog::new("team-ends", tr!(squad_ends_title))
            .body(text::sentence(tr!(squad_ends_lost)))
            .key(
                Key::new("team-ends-no", tr!(squad_ends_no))
                    .on_click(cx.listener(|view, _, _, cx| view.ends_team_answer(false, cx))),
            )
            .key(
                Key::new("team-ends-yes", tr!(squad_ends_yes))
                    .grave()
                    .on_click(Self::on_yes(cx, |view, cx| view.ends_team_answer(true, cx))),
            )
    }

    /// The owner's word where the team session `lead` leads waits for it.
    fn team_word(&mut self, lead: u64, word: Word, cx: &mut Context<Self>) -> Result<(), String> {
        let said = self.with_team(cx, |team, agents, _| team.squad_word(agents, lead, word));
        cx.notify();
        said.map_err(|reason| text::sentence(&reason))
    }

    fn tell_lead(&mut self, lead: u64, said: String) {
        if let Some(live) = self.lives().find(|live| live.seat.id == lead) {
            live.talk.say(said, Tone::Quiet);
        }
    }

    /// The tasks whose team is here begin, as the owner's words. Those a lead at its limit cannot begin with stand in
    /// its field again.
    pub(super) fn tasks_begin(&mut self, cx: &mut Context<Self>) {
        for (lead, task) in self.team.take_tasks() {
            let runtime = self.runtime.clone();
            let own = self.own_id();
            let Some(live) = self.lives().find(|live| live.seat.id == lead) else {
                continue;
            };
            let id = live.kept.id.clone();
            if !live.busy() && live.budget_stops() {
                if own.as_ref() == Some(&id) {
                    self.give_back(task, cx);
                } else {
                    self.sides.adds_draft(&id, "", task);
                }
                continue;
            }
            let delivered = {
                let _inside = runtime.enter();
                live.deliver(task)
            };
            self.team.owner_spoke();
            if delivered == Delivered::Now {
                self.began(&id, cx);
            }
        }
    }

    /// The dialog the team is chosen in.
    pub(super) fn team_dialog(&self, cx: &mut Context<Self>) -> Option<Dialog> {
        let teaming = self.teaming.as_ref()?;
        let now = self.team_of(teaming.lead);
        let lead = self
            .each_live()
            .find(|live| live.seat.id == teaming.lead)
            .map(|live| live.engine.model_name().to_owned())
            .unwrap_or_default();
        let rows = squad::rows(now, &teaming.choice);
        let task = teaming.task.as_ref().map(|task| {
            let task = text::cut(&text::clean(task).replace('\n', " "), TASK_CELLS);
            fill(t().quoted, &[("words", &task)])
        });
        let fault = teaming.fault.as_ref();
        let fault = fault.map(|fault| {
            Notice::new("team-fault", NoticeTone::Danger, text::clean(fault)).into_any_element()
        });
        let lines = rows
            .iter()
            .filter_map(|row| self.team_row(*row, teaming, &lead, cx));
        let lines: Vec<AnyElement> = lines.collect();
        let body = v_flex()
            .w_full()
            .text_color(Palette::of(cx).card_ink)
            .children(task.map(|task| div().pb(grown(ROW_GAP)).child(task)))
            .children(fault)
            .when(!rows.contains(&Line::Start), |body| {
                body.child(text::sentence(tr!(squad_at_work)))
            })
            .children(lines);
        let mut dialog = Dialog::new("team", tr!(squad_title)).body(body).key(
            Key::new("team-cancel", t().cancel)
                .on_click(cx.listener(|view, _, _, cx| view.drop_supply(cx))),
        );
        if now.is_some() {
            let lead = teaming.lead;
            dialog = dialog.key(
                Key::new("team-end", tr!(squad_row_end)).on_click(Self::on_yes(
                    cx,
                    move |view, cx| {
                        view.drop_supply(cx);
                        view.ask_team_end(lead, cx).ok();
                    },
                )),
            );
        }
        if rows.contains(&Line::Start) {
            dialog = dialog.key(
                Key::new("team-start", tr!(squad_row_start))
                    .primary()
                    .on_click(Self::on_yes(cx, |view, cx| view.begin_team(cx))),
            );
        }
        Some(dialog)
    }

    /// A line of the choice with the control that turns it; what its keys say has none.
    fn team_row(
        &self,
        row: Line,
        teaming: &Teaming,
        lead: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let texts = t();
        let choice = &teaming.choice;
        let says = choice.says(row, lead);
        let view = cx.entity().downgrade();
        let picks = move |turn: fn(&mut Choice, usize)| {
            let view = view.clone();
            move |at: usize, _: &mut Window, cx: &mut App| {
                view.update(cx, |view, cx| {
                    view.turn_team(|choice| turn(choice, at), cx);
                })
                .ok();
            }
        };
        let control = match row {
            Line::Way => Pick::new("team-way", [texts.team_guided, texts.team_free])
                .name(row.label())
                .chosen(usize::from(choice.way == Way::Free))
                .on_pick(picks(|choice, at| {
                    choice.way = if at == 0 { Way::Guided } else { Way::Free };
                }))
                .into_any_element(),
            Line::Builders => {
                let counts = (1..=MOST_BUILDERS).map(|n| SharedString::from(n.to_string()));
                Pick::new("team-builders", counts)
                    .name(row.label())
                    .chosen(usize::from(choice.builders.saturating_sub(1)))
                    .on_pick(picks(|choice, at| {
                        choice.builders = u8::try_from(at + 1).unwrap_or(MOST_BUILDERS);
                    }))
                    .into_any_element()
            }
            // In a free team it is there or not: nobody but the owner and the lead asks it.
            Line::Critic if choice.way == Way::Free => {
                let turn = picks(|choice, on| {
                    choice.critic = if on == 1 {
                        Critic::Large
                    } else {
                        Critic::Never
                    };
                });
                Switch::new("team-critic-there", row.label())
                    .on(choice.critic != Critic::Never)
                    .on_click(move |on, window, cx| turn(usize::from(*on), window, cx))
                    .into_any_element()
            }
            Line::Critic => {
                const LOOKS: [Critic; 3] = [Critic::Never, Critic::Large, Critic::Always];
                let names = [
                    texts.team_critic_never,
                    texts.team_critic_large,
                    texts.team_critic_always,
                ];
                let chosen = LOOKS.iter().position(|looks| *looks == choice.critic);
                Pick::new("team-critic", names)
                    .name(row.label())
                    .chosen(chosen.unwrap_or_default())
                    .on_pick(picks(|choice, at| {
                        choice.critic = LOOKS.get(at).copied().unwrap_or_default();
                    }))
                    .into_any_element()
            }
            Line::On(part) => self.part_control(part, choice.runs(part).is_some(), cx),
            Line::Word(_) | Line::Start | Line::End => return None,
        };
        let setting = SettingRow::new(row.label()).control(control);
        // The number says itself.
        let setting = if row == Line::Builders && choice.builders == 1 {
            setting
        } else {
            setting.detail(text::sentence(&says))
        };
        Some(setting.into_any_element())
    }

    /// What picks the model of `part`, and the way back to the lead's where one was `picked`.
    fn part_control(&self, part: Part, picked: bool, cx: &mut Context<Self>) -> AnyElement {
        let id = part_id(part);
        let key = Key::new(
            SharedString::from(format!("team-model-{id}")),
            t().server_change,
        )
        .small()
        .on_click(cx.listener(move |view, _, _, cx| {
            view.choose_model_for(Target::Part(part), cx);
        }));
        let back = picked.then(|| {
            let id = SharedString::from(format!("team-model-{id}-back"));
            Key::icon_only(id, IconName::Undo2, t().team_model_back)
                .quiet()
                .small()
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.turn_team(|choice| choice.set_runs(part, None), cx);
                }))
        });
        h_flex()
            .gap(grown(CARDS_GAP))
            .children(back)
            .child(key)
            .into_any_element()
    }

    /// Before the page is drawn: the keys of a waiting team's word count from when they stand.
    pub(super) fn stand_team(&mut self) {
        let waits = match &self.stage {
            super::Stage::Talking(live) => self.team.squad_of(live.seat.id).is_some_and(waits),
            _ => false,
        };
        if waits && self.asking.is_none() && self.supplying.is_none() {
            self.team_settle.shown();
        } else {
            self.team_settle.restart();
        }
    }

    /// Over the field of a session that leads a team or sits in one: the stations of the task under way, what waits
    /// for the owner's word, and the others of it, each with what it does and cost; a press on one opens it.
    pub(super) fn team_over(
        &self,
        live: &Live,
        brief: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let squad = self.team.squad_of(live.seat.id)?;
        let lead = self.each_live().find(|live| live.seat.id == squad.lead);
        let view = squad.view(lead.is_some_and(Live::busy));
        let words = waits(squad).then(|| self.word_keys(squad, cx));
        let cards = (!brief).then(|| self.team_cards(live, squad.lead, &view, cx));
        Some(
            v_flex()
                .debug_selector(|| "team".into())
                .flex_none()
                .w_full()
                .gap(grown(CARDS_GAP))
                .child(self.team_head(squad.lead, &view, brief, cx))
                .children(words)
                .children(cards)
                .into_any_element(),
        )
    }

    /// The team's name, its stations, what it cost together and the way to its choice; `brief` in a low window.
    fn team_head(&self, lead: u64, view: &View, brief: bool, cx: &mut Context<Self>) -> AnyElement {
        let palette = &Palette::of(cx);
        let seated = |id: u64| {
            let mut members = view.members.iter();
            id == lead || members.any(|member| member.place == Place::Here(id))
        };
        let costs = self.each_live().filter(|live| seated(live.seat.id));
        let cost: f64 = costs.filter_map(|live| live.kept.cost).sum();
        let choose = Key::icon_only("team-choose", IconName::Settings2, t().team_choose)
            .quiet()
            .small()
            .on_click(cx.listener(move |view, _, _, cx| {
                if !view.behind_dialog(cx) {
                    view.choose_team(lead, None, cx).ok();
                }
            }));
        // In a low window the one the task is at.
        let stations = view
            .stations
            .iter()
            .filter(|(_, stage)| !brief || matches!(stage, At::Now | At::Waits));
        let stations = stations.map(|(station, stage)| station_mark(*station, *stage, palette));
        let stations: Vec<AnyElement> = stations.collect();
        h_flex()
            .w_full()
            .gap(grown(ROW_GAP))
            .px(grown(ROW_PAD))
            .text_xs()
            .text_color(palette.quiet)
            .child(Icon::new(IconName::Users).small())
            .child(div().text_color(palette.ink).child(tr!(squad_title)))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .flex_wrap()
                    .gap_x(grown(STATIONS_GAP))
                    .children(stations),
            )
            .when(cost > 0., |head| {
                head.child(div().flex_none().child(crate::pill::cost(cost)))
            })
            .child(div().debug_selector(|| "team-choose".into()).child(choose))
            .into_any_element()
    }

    /// What a waiting team is told.
    fn word_keys(&self, squad: &Squad, cx: &mut Context<Self>) -> AnyElement {
        let lead = squad.lead;
        let words = squad::words_for(Some(squad)).into_iter().map(|word| {
            let id = match word {
                Word::Again => "team-again",
                Word::Take => "team-take",
                Word::Drop => "team-drop",
            };
            let key = Key::new(id, Line::Word(word).label())
                .small()
                .on_click(cx.listener(move |view, _, _, cx| {
                    if !view.team_settle.settled() || view.behind_dialog(cx) {
                        return;
                    }
                    if let Err(reason) = view.team_word(lead, word, cx) {
                        view.say(reason, Tone::Quiet);
                    }
                }));
            div().debug_selector(move || id.into()).child(key)
        });
        let words: Vec<_> = words.collect();
        h_flex()
            .w_full()
            .flex_wrap()
            .gap(grown(ROW_GAP))
            .px(grown(ROW_PAD))
            .children(words)
            .into_any_element()
    }

    /// Everybody of the team but the session `shown`.
    fn team_cards(
        &self,
        shown: &Live,
        lead: u64,
        view: &View,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let everybody = std::iter::once((Part::Lead, Place::Here(lead))).chain(
            view.members
                .iter()
                .map(|member| (member.part, member.place)),
        );
        let cards: Vec<AnyElement> = everybody
            .filter(|(_, place)| *place != Place::Here(shown.seat.id))
            .map(|(part, place)| self.team_card(part, place, cx))
            .collect();
        let scale = text_scale(cx);
        let room = (self.page_width - 2. * PAD - BAR_ROOM).min(READING_WIDTH * scale);
        let across = abreast(cards.len(), room, CARD_LEAST * scale, CARDS_GAP * scale);
        div()
            .w_full()
            .grid()
            .grid_cols(across)
            .gap(grown(CARDS_GAP))
            .children(cards)
            .into_any_element()
    }

    fn team_card(&self, part: Part, place: Place, cx: &mut Context<Self>) -> AnyElement {
        let palette = Palette::of(cx);
        let card = div().min_w_0().rounded(grown(CARD_CORNER)).bg(palette.card);
        let live = match place {
            Place::Here(id) => self.each_live().find(|live| live.seat.id == id),
            _ => None,
        };
        let name = part.shown();
        let Some(live) = live else {
            let says = match place {
                Place::Empty => tr!(squad_seat_empty),
                Place::Coming | Place::Here(_) => tr!(squad_seat_coming),
            };
            return card
                .px(grown(ROW_PAD))
                .py(grown(CARDS_GAP))
                .text_sm()
                .text_color(palette.card_quiet)
                .child(name)
                .child(div().text_xs().child(says))
                .into_any_element();
        };
        let at = self
            .behind
            .iter()
            .position(|one| one.live.seat.id == live.seat.id);
        let state = at.map_or_else(|| state_of(live), |at| self.state_at(at));
        let does = if live.asks.first().is_some() {
            Some(tr!(squad_seat_asks).to_owned())
        } else {
            doing(&live.talk, t()).filter(|_| live.busy())
        };
        let does = does.map(|does| text::cut(&does.replace('\n', " "), DOES_CELLS));
        let rests = match state {
            State::Resting => tr!(squad_seat_waits),
            state => stands_as(state),
        };
        let does = does.unwrap_or_else(|| rests.to_owned());
        let model = runs_on(Some(live.engine.model_name()), None);
        let cost = live.kept.cost.filter(|cost| *cost > 0.);
        let cost = cost.map(crate::pill::cost);
        let facts = [Some(name.clone()), Some(does.clone()), Some(model.clone())];
        let spoken = crate::overview::about(facts.into_iter().chain([cost.clone()]));
        let id = live.kept.id.clone();
        let row = Row::new(
            format!("team-{}", part_id(part)),
            name,
            &cx.entity().downgrade(),
            move |view: &mut Self, cx| {
                if !view.behind_dialog(cx) {
                    view.bring(&id, cx);
                }
            },
        )
        .about(does)
        .spoken(spoken)
        .when_some(state.sign(&palette), Row::sign)
        .child(
            v_flex()
                .flex_none()
                .max_w(grown(CARD_MODEL))
                .items_end()
                .text_xs()
                .text_color(palette.card_quiet)
                .child(div().max_w_full().truncate().child(model))
                .children(cost),
        );
        card.child(row).into_any_element()
    }
}

/// Whether `squad` waits for the owner's word.
fn waits(squad: &Squad) -> bool {
    squad.line().is_some_and(|line| line.stands())
}

/// A name for `part` among the ids of the page.
fn part_id(part: Part) -> String {
    match part {
        Part::Lead => "lead".into(),
        Part::Builder(at) => format!("builder-{at}"),
        Part::Reviewer => "reviewer".into(),
        Part::Critic => "critic".into(),
    }
}

/// A station, and how it stands.
fn station_mark(station: Station, stage: At, palette: &Palette) -> AnyElement {
    let texts = t();
    let dot = |ground: Hsla| div().flex_none().size(grown(DOT)).rounded_full().bg(ground);
    let (sign, ink, stands) = match stage {
        At::Done => (
            Icon::new(IconName::Check)
                .xsmall()
                .text_color(palette.success)
                .into_any_element(),
            palette.quiet,
            texts.session_done,
        ),
        At::Now => (
            dot(palette.accent).into_any_element(),
            palette.ink,
            texts.session_working,
        ),
        At::Waits => (
            Icon::new(IconName::CircleQuestionMark)
                .xsmall()
                .text_color(palette.warning)
                .into_any_element(),
            palette.ink,
            tr!(squad_your_word),
        ),
        At::Skipped => (
            Icon::new(IconName::Minus).xsmall().into_any_element(),
            palette.quiet.opacity(PASSED_OVER),
            texts.team_skipped,
        ),
        At::Ahead => (
            dot(palette.quiet.opacity(PASSED_OVER)).into_any_element(),
            palette.quiet,
            texts.team_ahead,
        ),
    };
    let name = station.shown();
    // What it waits for is said, not only shown: it is what the owner is to do.
    let says = match stage {
        At::Waits => format!("{name} ({stands})"),
        _ => name.to_string(),
    };
    h_flex()
        .id(SharedString::from(format!("team-station-{station:?}")))
        .role(Role::Label)
        .aria_label(format!("{name}: {stands}"))
        .flex_none()
        .gap(grown(CARDS_GAP / 2.))
        .text_color(ink)
        .child(sign)
        .child(says)
        .into_any_element()
}
