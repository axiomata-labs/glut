//! The form a plan is made and changed in: its task first, for the rest has a value already. What is wrong stands at
//! its field; rules and further folders are behind a fold, as most plans need none.

use std::path::PathBuf;

use glut::Mode;
use glut::providers::catalog;
use glut_app::schedule;
use glut_app::session::mode_label;
use glut_app::{projects, scheduled, text, tr};
use gpui_kit::base::TimeFieldState;
use gpui_kit::component::input::{InputEvent, InputState, MaskPattern, Position, TextareaState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::files::{self, Pick};
use schimmer::parts::{
    Card, Chip, Choice, Disclosure, DropdownKey, Form, FormField, Key, MenuItem, Notice,
    NoticeTone, NumberField, Picker, SectionHeading, TextArea, TextField, TimeField, grown,
};

use crate::panel;
use crate::plans::{self, About, Field, Fields, Inputs, PlanForm, Unit};
use crate::supply::Target;
use crate::texts::{fill, t};
use crate::window::{GAP, GlutWindow};

/// The rows the task's field shows at least and at most, and those of the rules'.
const TASK_ROWS: (usize, usize) = (3, 10);
const RULE_ROWS: (usize, usize) = (2, 6);
/// The room between controls that stand together, px.
const TOGETHER: f32 = 8.;
/// The modes a plan's run can have; "don't ask" only where a plan has it already.
const MODES: [Mode; 4] = [Mode::Plan, Mode::Default, Mode::AcceptEdits, Mode::Auto];
/// The width of the unit beside an interval's number, px.
const UNIT_WIDTH: f32 = 130.;

impl GlutWindow {
    /// Opens a form about `about`, filled with `fields`.
    pub(super) fn begin_plan(&mut self, about: About, fields: Fields, cx: &mut Context<Self>) {
        self.in_window(cx, move |view, window, cx| {
            let inputs = inputs(&fields, window, cx);
            let written = vec![
                cx.subscribe(&inputs.task, |view, _, event: &InputEvent, cx| {
                    if let InputEvent::Change = event {
                        view.name_plan(cx);
                    }
                }),
                cx.subscribe(&inputs.name, |view, name, event: &InputEvent, cx| {
                    let InputEvent::Change = event else { return };
                    let written = name.read(cx).value();
                    if let Some(form) = view.plans.form_mut() {
                        // The one that follows the task was written by Glut.
                        form.named = !written.is_empty() && *written != form.fields.name;
                    }
                }),
                // When it runs next is said under it.
                cx.observe(&inputs.time, |_, _, cx| cx.notify()),
                cx.observe(&inputs.every, |_, _, cx| cx.notify()),
                cx.subscribe_in(&inputs.usd, window, points_in),
                cx.subscribe_in(&inputs.every, window, points_in),
                cx.subscribe_in(&inputs.minutes, window, points_in),
            ];
            let task = inputs.task.focus_handle(cx);
            let plan = subscription(view, fields.engine.as_ref());
            view.plans.begin(PlanForm {
                about,
                named: false,
                fault: None,
                more: !(fields.allow.is_empty()
                    && fields.deny.is_empty()
                    && fields.folders.is_empty()),
                keeping: false,
                projects: Vec::new(),
                plan,
                begun: fields.clone(),
                fields,
                inputs,
                _written: written,
            });
            view.name_plan(cx);
            task.focus(window, cx);
            view.list_folders(cx);
            cx.notify();
        });
    }

    /// Reads the folders of the owner's projects, to pick from.
    fn list_folders(&mut self, cx: &mut Context<Self>) {
        let home = self.home.clone();
        let read = cx.background_spawn(async move { plans::folders(&home) });
        cx.spawn(async move |this, cx| {
            let folders = read.await;
            this.update(cx, |view, cx| {
                if let Some(form) = view.plans.form_mut() {
                    form.projects = folders;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// A new plan is named by its task until the owner names it.
    fn name_plan(&mut self, cx: &mut Context<Self>) {
        let listed = self.plans.listed();
        let Some(form) = self
            .plans
            .form_mut()
            .filter(|form| form.about.is_none() && !form.named)
        else {
            return;
        };
        let task = form.inputs.task.read(cx).value();
        let name = if task.trim().is_empty() {
            String::new()
        } else {
            let taken = |name: &str| listed.iter().any(|listed| listed.plan.name == name);
            schedule::name_for(&task, taken)
        };
        if name == form.fields.name {
            return;
        }
        form.fields.name.clone_from(&name);
        let field = form.inputs.name.clone();
        self.in_window(cx, move |_, window, cx| {
            field.update(cx, |field, cx| field.set_value(name, window, cx));
        });
    }

    /// What is typed in the form the page shows, into its fields.
    pub(super) fn read_form(&mut self, cx: &App) {
        if let Some(form) = self.plans.form_mut() {
            form.fields = form.read(cx);
        }
    }

    /// Changes what the form the page shows says; what was wrong there is said no more.
    fn change_form(&mut self, change: impl FnOnce(&mut Fields), cx: &mut Context<Self>) {
        if let Some(form) = self.plans.form_mut() {
            change(&mut form.fields);
            form.fault = None;
            cx.notify();
        }
    }

    /// The model the owner picked for the plan being written.
    pub(in crate::window) fn take_plan_model(
        &mut self,
        engine: (String, String),
        cx: &mut Context<Self>,
    ) {
        let plan = subscription(self, Some(&engine));
        self.change_form(|fields| fields.engine = Some(engine), cx);
        if let Some(form) = self.plans.form_mut() {
            form.plan = plan;
        }
    }

    /// The system's dialog for a folder: the one the plan works in, or one `beside` it.
    fn pick_plan_folder(&mut self, beside: bool, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        files::open(
            &Pick::folder().prompt(t().plan_folder_prompt),
            cx,
            move |answer, cx| match answer {
                Ok(paths) => {
                    let Some(folder) = paths.into_iter().flatten().next() else {
                        return;
                    };
                    let add = move |view: &mut Self, cx: &mut Context<Self>| {
                        view.change_form(|fields| take_folder(fields, folder, beside), cx);
                    };
                    this.update(cx, add).ok();
                }
                Err(err) => panel::grave(text::clean(&err.to_string()), cx),
            },
        );
    }

    pub(super) fn plan_form(&self, form: &PlanForm, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let title = match &form.about {
            None => texts.plan_new.to_owned(),
            Some(name) => fill(texts.plan_change_title, &[("name", name)]),
        };
        let fault = |field: Field| {
            let wrong = form.fault.as_ref().filter(|(at, _)| *at == field);
            wrong.map(|(_, reason)| reason.clone())
        };
        let field =
            |field: Field, label: &'static str, control: AnyElement, help: Option<String>| {
                FormField::new(label, control)
                    .when_some(help, FormField::help)
                    .when_some(fault(field), FormField::fault)
            };
        let inputs = &form.inputs;
        let task = TextArea::new(&inputs.task)
            .name(texts.plan_task)
            .invalid(fault(Field::Task).is_some());
        let mut fields = vec![
            field(
                Field::Task,
                texts.plan_task,
                task.into_any_element(),
                Some(texts.plan_task_help.to_owned()),
            )
            .required(true),
        ];
        if form.about.is_none() {
            let name = TextField::new(&inputs.name)
                .name(texts.plan_name)
                .invalid(fault(Field::Name).is_some());
            let help = Some(texts.plan_name_help.to_owned());
            fields.push(field(
                Field::Name,
                texts.plan_name,
                name.into_any_element(),
                help,
            ));
        }
        fields.push(field(
            Field::When,
            texts.plan_when,
            self.when_controls(form, cx),
            self.next_said(form, cx),
        ));
        fields.push(field(
            Field::Folder,
            texts.plan_folder,
            self.folder_control(form, cx),
            None,
        ));
        let model = form.fields.engine.as_ref().map_or_else(
            || texts.model_choose.to_owned(),
            |(provider, model)| {
                let model = crate::pill::model_shown(model);
                format!("{} · {}", text::clean(model), text::clean(provider))
            },
        );
        let model = Key::new("plan-model", model)
            .on_click(cx.listener(|view, _, _, cx| view.choose_model_for(Target::Plan, cx)));
        // Its terms allow interactive use only: the owner's decision, said where the plan is made (PV4 Q8).
        let interactive = form
            .plan
            .filter(|known| known.plan == catalog::Plan::InteractiveOnly)
            .map(|known| text::sentence(&tr!(plan_interactive_only, name = known.name)));
        fields.push(field(
            Field::Model,
            texts.plan_model,
            div().child(model).into_any_element(),
            interactive,
        ));
        let means = text::sentence(scheduled::means(form.fields.mode));
        let means = fill(texts.plan_nobody, &[("means", &means)]);
        fields.push(FormField::new(texts.plan_may, self.mode_control(form, cx)).help(means));
        fields.extend(self.limit_fields(form, &fault));
        let more = v_flex()
            .pt(grown(GAP))
            .child(self.more_fields(form, &fault, cx));
        let more = Disclosure::new("plan-more", texts.plan_more, more)
            .open(form.more)
            .on_toggle(cx.listener(|view, open: &bool, _, cx| {
                if let Some(form) = view.plans.form_mut() {
                    form.more = *open;
                    cx.notify();
                }
            }));
        let wrong =
            fault(Field::All).map(|reason| Notice::new("plan-fault", NoticeTone::Danger, reason));
        v_flex()
            .w_full()
            .gap(px(GAP))
            .child(SectionHeading::new("plan-form-title", title))
            .child(Card::new().child(Form::new("plan-form").fields(fields).labels_beside(None)))
            .child(Card::new().child(more))
            .children(wrong)
            // A menu open over the form hears Escape itself, and it ends there.
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                let key = &event.keystroke;
                if key.key == "escape" && !key.modifiers.modified() {
                    view.leave_form(cx);
                }
            }))
            .into_any_element()
    }

    /// What keeps the form or drops it.
    pub(super) fn form_keys(&self, form: &PlanForm, cx: &mut Context<Self>) -> Div {
        let texts = t();
        let keep = match (&form.about, form.keeping) {
            (_, true) => texts.plan_keeping,
            (None, _) => texts.plan_make,
            (Some(_), _) => texts.plan_keep,
        };
        h_flex()
            .flex_wrap()
            .gap(grown(TOGETHER))
            .child(
                Key::new("plan-keep", keep)
                    .primary()
                    .disabled(form.keeping)
                    .on_click(cx.listener(|view, _, _, cx| view.keep_plan(cx))),
            )
            .child(
                Key::new("plan-cancel", texts.cancel)
                    .disabled(form.keeping)
                    .on_click(cx.listener(|view, _, _, cx| view.drop_form(cx))),
            )
    }

    /// Escape leaves a form nothing was changed in: what somebody wrote goes by a key that says so alone.
    fn leave_form(&mut self, cx: &mut Context<Self>) {
        let same = |form: &PlanForm| !form.keeping && !form.is_written(cx);
        if self.plans.form().is_some_and(same) {
            self.drop_form(cx);
        }
    }

    /// At a time on days, or every so often.
    fn when_controls(&self, form: &PlanForm, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let fields = &form.fields;
        let view = cx.entity().downgrade();
        let picking = view.clone();
        let kind = Choice::new("plan-timed", [texts.plan_at_time, texts.plan_often])
            .name(texts.plan_when)
            .chosen(usize::from(!fields.timed))
            .on_pick(move |at, _, cx| {
                picking
                    .update(cx, |view, cx| {
                        view.change_form(|fields| fields.timed = at == 0, cx)
                    })
                    .ok();
            });
        let kind = div().child(kind);
        if !fields.timed {
            let unit = Unit::ALL.iter().position(|unit| *unit == fields.unit);
            let unit = Picker::new("plan-unit", texts.plan_unit, Unit::ALL.map(Unit::name))
                .chosen(unit)
                .width(UNIT_WIDTH)
                .on_pick(move |at, _, cx| {
                    let Some(unit) = Unit::ALL.get(at).copied() else {
                        return;
                    };
                    view.update(cx, |view, cx| {
                        view.change_form(|fields| fields.unit = unit, cx)
                    })
                    .ok();
                });
            let every = NumberField::new(&form.inputs.every, texts.plan_often)
                .steps(texts.number_less, texts.number_more);
            let every = h_flex()
                .flex_wrap()
                .gap(grown(TOGETHER))
                .child(every)
                .child(unit);
            return v_flex()
                .gap(grown(TOGETHER))
                .child(kind)
                .child(every)
                .into_any_element();
        }
        let days = plans::day_names()
            .into_iter()
            .enumerate()
            .map(|(at, name)| {
                Chip::new(("plan-day", at), name)
                    .chosen(fields.days[at])
                    .on_click(cx.listener(move |view, on: &bool, _, cx| {
                        let on = *on;
                        view.change_form(|fields| fields.days[at] = on, cx);
                    }))
            });
        let time = TimeField::new("plan-time", &form.inputs.time, texts.plan_at_time);
        v_flex()
            .gap(grown(TOGETHER))
            .child(kind)
            .child(div().child(time))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(grown(TOGETHER / 2.))
                    .children(days),
            )
            .into_any_element()
    }

    /// When the plan would run for the first time.
    fn next_said(&self, form: &PlanForm, cx: &App) -> Option<String> {
        let mut fields = form.fields.clone();
        let time = form.inputs.time.read(cx).time();
        fields.time = (
            u32::from(time.hour().unsigned_abs()),
            u32::from(time.minute().unsigned_abs()),
        );
        fields.every = form.inputs.every.read(cx).value().to_string();
        let now = chrono::Utc::now();
        let next = fields.when().ok()?.next(now, now)?;
        let time = plans::time_said(next, now);
        let said = match form.about {
            None => t().plan_first,
            Some(_) => t().plan_then,
        };
        Some(fill(said, &[("time", &time)]))
    }

    fn folder_control(&self, form: &PlanForm, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let shown = |folder: &PathBuf| text::clean(&projects::shown_path(folder, &self.home));
        let label = form
            .fields
            .folder
            .as_ref()
            .map_or_else(|| texts.plan_folder_pick.to_owned(), shown);
        let known = form.projects.clone();
        let mut items: Vec<MenuItem> = known
            .iter()
            .map(|folder| {
                MenuItem::new(shown(folder)).checked(form.fields.folder.as_ref() == Some(folder))
            })
            .collect();
        let other = MenuItem::new(texts.plan_folder_other);
        items.push(if known.is_empty() {
            other
        } else {
            other.divided()
        });
        let view = cx.entity().downgrade();
        let menu = DropdownKey::new("plan-folder", label, items).on_take(move |at, _, cx| {
            let folder = known.get(at).cloned();
            view.update(cx, |view, cx| match folder {
                Some(folder) => {
                    view.change_form(|fields| take_folder(fields, folder, false), cx);
                }
                None => view.pick_plan_folder(false, cx),
            })
            .ok();
        });
        div().child(menu).into_any_element()
    }

    fn mode_control(&self, form: &PlanForm, cx: &mut Context<Self>) -> AnyElement {
        let mode = form.fields.mode;
        let mut modes = MODES.to_vec();
        if !modes.contains(&mode) {
            modes.push(mode);
        }
        let view = cx.entity().downgrade();
        let names: Vec<&str> = modes.iter().map(|mode| mode_label(*mode)).collect();
        let chosen = modes.iter().position(|one| *one == mode).unwrap_or(1);
        let pick = move |at: usize, _: &mut Window, cx: &mut App| {
            let Some(mode) = modes.get(at).copied() else {
                return;
            };
            view.update(cx, |view, cx| {
                view.change_form(|fields| fields.mode = mode, cx)
            })
            .ok();
        };
        let control = if self.tight {
            Picker::new("plan-mode", t().plan_may, names)
                .chosen(Some(chosen))
                .on_pick(pick)
                .into_any_element()
        } else {
            Choice::new("plan-mode", names)
                .name(t().plan_may)
                .chosen(chosen)
                .on_pick(pick)
                .into_any_element()
        };
        div().child(control).into_any_element()
    }

    /// How much a run may cost, last and, on a subscription, use.
    fn limit_fields(
        &self,
        form: &PlanForm,
        fault: &impl Fn(Field) -> Option<String>,
    ) -> Vec<FormField> {
        let texts = t();
        let inputs = &form.inputs;
        let number = |of: Field, label: &'static str, field: &Entity<InputState>, help: &str| {
            let control =
                NumberField::new(field, label).steps(texts.number_less, texts.number_more);
            FormField::new(label, div().child(control))
                .help(help.to_owned())
                .when_some(fault(of), FormField::fault)
        };
        let mut fields = Vec::new();
        if let Some(known) = form.plan {
            let help = fill(texts.plan_tokens_help, &[("name", &known.name)]);
            fields.push(tokens_field(form, fault, help));
        }
        fields.push(number(
            Field::Usd,
            texts.plan_usd,
            &inputs.usd,
            texts.plan_usd_help,
        ));
        fields.push(number(
            Field::Minutes,
            texts.plan_minutes,
            &inputs.minutes,
            texts.plan_minutes_help,
        ));
        fields
    }

    /// The rules and the folders beside its own.
    fn more_fields(
        &self,
        form: &PlanForm,
        fault: &impl Fn(Field) -> Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let texts = t();
        let rules = |of: Field, label: &'static str, field: &Entity<TextareaState>, help: &str| {
            let area = TextArea::new(field)
                .name(label)
                .invalid(fault(of).is_some());
            FormField::new(label, area)
                .help(help.to_owned())
                .when_some(fault(of), FormField::fault)
        };
        let folders = form.fields.folders.iter().enumerate().map(|(at, folder)| {
            let shown = projects::shown_path(&PathBuf::from(folder), &self.home);
            Chip::new(("plan-beside", at), text::clean(&shown)).on_remove(
                fill(texts.plan_folder_drop, &[("name", &shown)]),
                {
                    let view = cx.entity().downgrade();
                    move |_, cx| {
                        let drop = |fields: &mut Fields| {
                            fields.folders.remove(at);
                        };
                        view.update(cx, |view, cx| view.change_form(drop, cx)).ok();
                    }
                },
            )
        });
        let folders = h_flex()
            .flex_wrap()
            .gap(grown(TOGETHER))
            .children(folders)
            .child(
                Key::new("plan-beside-add", texts.plan_folder_add)
                    .small()
                    .on_click(cx.listener(|view, _, _, cx| view.pick_plan_folder(true, cx))),
            );
        // On a subscription the tokens are the limit, and stand among the first.
        let unpriced = form
            .plan
            .is_none()
            .then(|| tokens_field(form, fault, texts.plan_tokens_unpriced.to_owned()));
        Form::new("plan-form-more")
            .fields(unpriced)
            .field(rules(
                Field::Allow,
                texts.plan_allow,
                &form.inputs.allow,
                texts.plan_allow_help,
            ))
            .field(rules(
                Field::Deny,
                texts.plan_deny,
                &form.inputs.deny,
                texts.plan_deny_help,
            ))
            .field(FormField::new(texts.plan_beside, folders).help(texts.plan_beside_help))
            .labels_beside(None)
            .into_any_element()
    }
}

/// How many tokens a run may use.
fn tokens_field(
    form: &PlanForm,
    fault: &impl Fn(Field) -> Option<String>,
    help: String,
) -> FormField {
    let label = t().plan_tokens;
    let tokens = TextField::new(&form.inputs.tokens)
        .name(label)
        .invalid(fault(Field::Tokens).is_some());
    FormField::new(label, tokens)
        .help(help)
        .when_some(fault(Field::Tokens), FormField::fault)
}

/// A comma typed or pasted in a field for a number is its point: dropped, as the field would, "2,5" were 25.
fn points_in(
    _: &mut GlutWindow,
    field: &Entity<InputState>,
    event: &InputEvent,
    window: &mut Window,
    cx: &mut Context<GlutWindow>,
) {
    let InputEvent::Change = event else { return };
    field.update(cx, |field, cx| {
        let written = field.value();
        let typed = plans::number_typed(&written);
        if *written == *typed {
            return;
        }
        let before = written.get(..field.cursor()).unwrap_or(&written);
        let column = before.chars().count() as u32;
        field.set_value(typed, window, cx);
        field.set_cursor_position(Position::new(0, column), window, cx);
    });
}

/// `folder` as the one the plan works in, or as one more beside it.
fn take_folder(fields: &mut Fields, folder: PathBuf, beside: bool) {
    if !beside {
        fields.folder = Some(folder);
        return;
    }
    let folder = folder.to_string_lossy().into_owned();
    if !fields.folders.contains(&folder) {
        fields.folders.push(folder);
    }
}

/// The subscription the plan's provider is, if it is one.
fn subscription(
    view: &GlutWindow,
    engine: Option<&(String, String)>,
) -> Option<&'static catalog::Known> {
    scheduled::subscription(&view.home, &engine?.0)
}

/// The fields one types in, filled from `fields`.
fn inputs(fields: &Fields, window: &mut Window, cx: &mut Context<GlutWindow>) -> Inputs {
    let texts = t();
    let area = |value: &str, hint: &'static str, (least, most): (usize, usize)| {
        let value = value.to_owned();
        move |window: &mut Window, cx: &mut Context<TextareaState>| {
            TextareaState::new(window, cx)
                .auto_grow(least, most)
                .placeholder(hint)
                .default_value(value)
        }
    };
    let line = |value: &str, hint: &'static str| {
        let value = value.to_owned();
        move |window: &mut Window, cx: &mut Context<InputState>| {
            InputState::new(window, cx)
                .placeholder(hint)
                .default_value(value)
        }
    };
    let task = area(&fields.task, texts.plan_task_hint, TASK_ROWS);
    let allow = area(&fields.allow, "Bash(cargo test:*)", RULE_ROWS);
    let deny = area(&fields.deny, "Bash(git push:*)", RULE_ROWS);
    let name = line(&fields.name, "");
    // The field's own rule for a number would drop a comma without a word.
    let number = |value: &str| {
        let field = line(value, "");
        move |window: &mut Window, cx: &mut Context<InputState>| {
            field(window, cx)
                .mask_pattern(MaskPattern::None)
                .validate(|written, _| {
                    let typed = plans::number_typed(written);
                    typed
                        .chars()
                        .all(|sign| sign.is_ascii_digit() || sign == '.')
                })
        }
    };
    let every = number(&fields.every);
    let usd = number(&fields.usd);
    let minutes = number(&fields.minutes);
    let tokens = line(&fields.tokens, "1M");
    let (hour, minute) = fields.time;
    Inputs {
        task: cx.new(|cx| task(window, cx)),
        name: cx.new(|cx| name(window, cx)),
        time: cx.new(|cx| {
            let mut field = TimeFieldState::new(window, cx);
            let hour = i8::try_from(hour).unwrap_or_default();
            let minute = i8::try_from(minute).unwrap_or_default();
            if let Ok(time) = field.time().with().hour(hour).minute(minute).build() {
                field.set_time(time, window, cx);
            }
            field
        }),
        every: cx.new(|cx| every(window, cx).min(1.)),
        usd: cx.new(|cx| usd(window, cx).min(0.)),
        minutes: cx.new(|cx| minutes(window, cx).min(1.).step(5.)),
        tokens: cx.new(|cx| tokens(window, cx)),
        allow: cx.new(|cx| allow(window, cx)),
        deny: cx.new(|cx| deny(window, cx)),
    }
}
