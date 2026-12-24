//! The form an arena is begun in — the models, the task —, the bench's own choice of them, and the fields written in
//! while one stands: a follow-up, the command its copies are checked with.

use glut_app::arena::{self, Asked, Benched};
use glut_app::bench;
use glut_app::{projects, text};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{
    Badge, Card, Form as Fields, FormField, Key, Notice, NoticeTone, Picker, SectionHeading,
    SettingRow, Switch, TextArea, grown,
};
use schimmer::shell::Palette;

use super::page::{MORE_ROWS, TOGETHER, on_card, quietly};
use crate::arena::{Form, Lacks, contender};
use crate::supply::Target;
use crate::texts::{fill, t};
use crate::window::{GAP, GlutWindow, PageKind};

/// The rows the task's field shows at least and at most.
const TASK_ROWS: (usize, usize) = (3, 12);
/// The width of the choice how often a task runs, px.
const TIMES_WIDTH: f32 = 130.;

impl GlutWindow {
    /// Before the arena's page shows first: the form stands, with the models of the last one.
    pub(in crate::window) fn stand_arena(&mut self, cx: &mut Context<Self>) {
        self.read_sets(cx);
        if self.arenas.form.is_some() {
            return;
        }
        let now = self.live_shown().map(|live| {
            let engine = &live.engine;
            (engine.provider.clone(), engine.model_name().to_owned())
        });
        let now = now
            .as_ref()
            .map(|(provider, model)| (&**provider, &**model));
        let models = Form::models_of(&self.home, now);
        let blind = arena::blind(&self.home, None).unwrap_or(true);
        self.in_window(cx, move |view, window, cx| {
            let task = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(TASK_ROWS.0, TASK_ROWS.1)
                    .placeholder(t().arena_task_hint)
            });
            let written = cx.subscribe(&task, |view, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    view.lacks_no_more(Lacks::Task, cx);
                }
            });
            view.arenas.form = Some(Form {
                models,
                task,
                blind,
                times: 1,
                fault: None,
                _written: written,
            });
            cx.notify();
        });
    }

    /// What was missing is there now: it is said no more.
    fn lacks_no_more(&mut self, what: Lacks, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.arenas.form
            && form.fault == Some(what)
        {
            form.fault = None;
            cx.notify();
        }
    }

    /// The model the owner picked takes part.
    pub(in crate::window) fn take_contender(
        &mut self,
        (provider, model): (String, String),
        cx: &mut Context<Self>,
    ) {
        let picked = contender(&arena::listed(&self.home), &provider, &model);
        if let (Some(form), Some(picked)) = (&mut self.arenas.form, picked)
            && form.models.len() < arena::MOST
        {
            form.models.push(picked);
        }
        self.lacks_no_more(Lacks::Models, cx);
        cx.notify();
    }

    /// Begins what the form says, or says there what is missing.
    pub(in crate::window) fn start_arena(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &mut self.arenas.form else {
            return;
        };
        let task = form.task.read(cx).value().trim().to_owned();
        form.fault = if form.models.len() < arena::FEWEST {
            Some(Lacks::Models)
        } else if task.is_empty() {
            Some(Lacks::Task)
        } else {
            None
        };
        cx.notify();
        if form.fault.is_some() {
            return;
        }
        let asked = Asked {
            contenders: form.models.clone(),
            task,
        };
        let blind = form.blind;
        arena::keep_models(&self.home, &asked.contenders);
        // Where it cannot be kept, this one is as the owner set it all the same.
        arena::blind(&self.home, Some(blind)).ok();
        if let Err(reason) = self.begin_arena(asked, Some(blind), cx) {
            self.arenas.said = Some(Err(text::sentence(&reason)));
        }
    }

    /// Runs the bench's set `name` on the models picked.
    pub(super) fn start_bench(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(form) = &mut self.arenas.form else {
            return;
        };
        if form.models.len() < arena::FEWEST {
            form.fault = Some(Lacks::Models);
            return cx.notify();
        }
        let asked = Benched {
            set: name.to_owned(),
            contenders: form.models.clone(),
            times: form.times,
            background: true,
        };
        arena::keep_models(&self.home, &asked.contenders);
        if let Err(reason) = self.begin_bench(asked, cx) {
            self.arenas.said = Some(Err(text::sentence(&reason)));
        }
        cx.notify();
    }

    /// The form.
    pub(super) fn arena_form(&self, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let Some(form) = &self.arenas.form else {
            return div().into_any_element();
        };
        let palette = Palette::of(cx);
        let live = self.live_shown();
        // The repository's whole folder is what each copy holds, wherever in it the session works.
        let folder = live.map(|live| {
            let cwd = &live.parts.config.cwd;
            let whole = self
                .project
                .as_ref()
                .filter(|project| cwd.starts_with(project));
            projects::shown_path(whole.unwrap_or(cwd), &self.home)
        });
        let lead = match &folder {
            Some(folder) => fill(texts.arena_lead, &[("folder", &text::clean(folder))]),
            None => texts.arena_needs_session.to_owned(),
        };
        let open = live.is_none_or(|live| glut_app::session::sandboxed(&live.parts));
        let task = TextArea::new(&form.task)
            .name(texts.arena_task)
            .invalid(form.fault == Some(Lacks::Task));
        let task = FormField::new(texts.arena_task, task)
            .required(true)
            .when(form.fault == Some(Lacks::Task), |field| {
                field.fault(texts.arena_needs_task)
            });
        let view = cx.entity().downgrade();
        let blind = Switch::new("arena-blind", texts.arena_blind)
            .on(form.blind)
            .on_click(move |on, _, cx| {
                let on = *on;
                view.update(cx, |view, cx| {
                    if let Some(form) = &mut view.arenas.form {
                        form.blind = on;
                    }
                    cx.notify();
                })
                .ok();
            });
        let minutes = arena::TIME_LIMIT.as_secs() / 60;
        let usd = glut::lang::usd(arena::COST_LIMIT, 2);
        let limits = fill(texts.arena_limits, &[("minutes", &minutes), ("usd", &usd)]);
        v_flex()
            .w_full()
            .gap(px(GAP))
            .child(SectionHeading::new("arena-new", texts.arena_new))
            .child(quietly(lead, &palette))
            .when(!open, |page| {
                page.child(
                    Notice::new("arena-open", NoticeTone::Warning, texts.arena_no_box)
                        .text(texts.arena_no_box_about),
                )
            })
            .child(
                Fields::new("arena-form")
                    .field(self.models_field(form, cx))
                    .field(task),
            )
            .child(
                Card::new().child(
                    SettingRow::new(texts.arena_blind)
                        .detail(texts.arena_blind_help)
                        .control(blind),
                ),
            )
            .child(quietly(limits, &palette))
            .into_any_element()
    }

    /// The models that take part, each to be taken out again, and the way to one more.
    fn models_field(&self, form: &Form, cx: &mut Context<Self>) -> FormField {
        let (texts, palette) = (t(), on_card(Palette::of(cx)));
        let rows = form.models.iter().enumerate().map(|(at, model)| {
            let name = text::clean(&model.named());
            let drop = fill(texts.arena_drop_model, &[("name", &name)]);
            h_flex()
                .w_full()
                .gap(grown(TOGETHER))
                .child(div().flex_1().min_w_0().child(name))
                .when(model.local, |row| row.child(Badge::new(texts.arena_local)))
                .child(
                    Key::icon_only(("arena-model-drop", at), IconName::Close, drop)
                        .quiet()
                        .small()
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(form) = &mut view.arenas.form
                                && at < form.models.len()
                            {
                                form.models.remove(at);
                            }
                            cx.notify();
                        })),
                )
        });
        let rows: Vec<Div> = rows.collect();
        let add = Key::new("arena-model-add", texts.arena_add_model)
            .icon(IconName::Plus)
            .small()
            .disabled(form.models.len() >= arena::MOST)
            .on_click(cx.listener(|view, _, _, cx| view.choose_model_for(Target::Arena, cx)));
        let list = Card::new()
            .w_full()
            .when(rows.is_empty(), |card| {
                card.child(quietly(texts.arena_no_models, &palette))
            })
            .children(rows)
            .child(h_flex().child(add));
        FormField::new(texts.arena_models, list)
            .required(true)
            .when(form.fault == Some(Lacks::Models), |field| {
                field.fault(texts.arena_needs_models)
            })
    }

    /// The form's own key, in sight below it.
    pub(super) fn arena_form_keys(&self, cx: &mut Context<Self>) -> Div {
        let texts = t();
        let start = Key::new("arena-start", texts.arena_start)
            .primary()
            .disabled(self.live_shown().is_none())
            .on_click(cx.listener(|view, _, _, cx| view.start_arena(cx)));
        // Here too: the field that lacks something may be scrolled out of sight.
        let fault = self.arenas.form.as_ref().and_then(|form| form.fault);
        let fault = fault.map(|lacks| match lacks {
            Lacks::Models => texts.arena_needs_models,
            Lacks::Task => texts.arena_needs_task,
        });
        let danger = Palette::of(cx).danger;
        h_flex()
            .flex_wrap()
            .items_center()
            .gap(grown(TOGETHER))
            .child(start)
            .children(fault.map(|fault| div().text_color(danger).child(fault)))
    }

    /// What the bench runs on: the same models, and how often each task.
    pub(super) fn bench_picks(&self, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let Some(form) = &self.arenas.form else {
            return div().into_any_element();
        };
        let view = cx.entity().downgrade();
        let times = (1..=bench::MOST_TIMES).map(|n| fill(texts.bench_times_n, &[("n", &n)]));
        let times = Picker::new("bench-times", texts.bench_times, times)
            .chosen(Some(form.times.saturating_sub(1)))
            .width(TIMES_WIDTH)
            .on_pick(move |at, _, cx| {
                view.update(cx, |view, cx| {
                    if let Some(form) = &mut view.arenas.form {
                        form.times = at + 1;
                    }
                    cx.notify();
                })
                .ok();
            });
        Fields::new("bench-form")
            .field(self.models_field(form, cx))
            .field(FormField::new(texts.bench_times, times).help(texts.bench_times_help))
            .into_any_element()
    }

    /// Opens the field for a follow-up to every model that answered.
    pub(super) fn write_more(&mut self, cx: &mut Context<Self>) {
        self.in_window(cx, |view, window, cx| {
            let Some(fight) = &mut view.arenas.fight else {
                return;
            };
            let field = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(MORE_ROWS.0, MORE_ROWS.1)
                    .placeholder(t().arena_more_hint)
            });
            field.focus_handle(cx).focus(window, cx);
            (fight.more, fight.check) = (Some(field), None);
            cx.notify();
        });
    }

    /// What was written goes to the models; it stays where it cannot.
    pub(super) fn send_more(&mut self, cx: &mut Context<Self>) {
        let field = self
            .arenas
            .fight
            .as_ref()
            .and_then(|fight| fight.more.clone());
        let Some(words) = field.map(|field| field.read(cx).value().trim().to_owned()) else {
            return;
        };
        if !words.is_empty()
            && let Err(reason) = self.follow_up(&words, cx)
        {
            self.arenas.said = Some(Err(text::sentence(&reason)));
        }
        cx.notify();
    }

    /// Opens the field for the command the copies are checked with, the kept one in it.
    pub(super) fn write_check(&mut self, cx: &mut Context<Self>) {
        let home = self.home.clone();
        self.in_window(cx, move |view, window, cx| {
            let Some(fight) = &mut view.arenas.fight else {
                return;
            };
            let kept = fight.arena.check_command(&home).unwrap_or_default();
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("cargo test")
                    .default_value(kept)
            });
            field.focus_handle(cx).focus(window, cx);
            (fight.check, fight.more) = (Some(field), None);
            cx.notify();
        });
    }

    /// Checks the copies with the command written, kept for the repository from now on.
    pub(super) fn run_check(&mut self, cx: &mut Context<Self>) {
        let field = self
            .arenas
            .fight
            .as_ref()
            .and_then(|fight| fight.check.clone());
        let Some(command) = field.map(|field| field.read(cx).value().trim().to_owned()) else {
            return;
        };
        if command.is_empty() {
            return;
        }
        match self.check_all(Some(command), cx) {
            Ok(()) => self.drop_arena_fields(cx),
            Err(reason) => self.arenas.said = Some(Err(text::sentence(&reason))),
        }
        cx.notify();
    }

    /// Closes the field written in while an arena stands.
    pub(super) fn drop_arena_fields(&mut self, cx: &mut Context<Self>) {
        if let Some(fight) = &mut self.arenas.fight {
            (fight.more, fight.check) = (None, None);
        }
        cx.notify();
    }

    /// On the arena: ⌘Enter begins what the form says, or sends the follow-up — Ctrl+Enter elsewhere —, Enter runs the
    /// check written, Escape closes the field.
    pub(in crate::window) fn key_of_arena(
        &mut self,
        key: &Keystroke,
        anew: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.page != PageKind::Arena {
            return false;
        }
        let sends = key.key == "enter" && key.modifiers.secondary(cx);
        let plain = !key.modifiers.modified();
        let Some(fight) = &self.arenas.fight else {
            let writes = self.arenas.form.as_ref();
            let writes = writes.is_some_and(|form| form.task.focus_handle(cx).is_focused(window));
            if !sends || !writes || self.arenas.runs() {
                return false;
            }
            if anew {
                self.start_arena(cx);
            }
            return true;
        };
        let checks = fight.check.as_ref();
        let checks = checks.is_some_and(|field| field.focus_handle(cx).is_focused(window));
        match key.key.as_str() {
            "escape" if plain && (fight.more.is_some() || fight.check.is_some()) => {
                self.drop_arena_fields(cx);
            }
            "enter" if sends && fight.more.is_some() => {
                if anew {
                    self.send_more(cx);
                }
            }
            "enter" if plain && checks => {
                if anew {
                    self.run_check(cx);
                }
            }
            _ => return false,
        }
        true
    }
}
