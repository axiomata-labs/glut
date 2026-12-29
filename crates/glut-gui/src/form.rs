//! What the owner fills in on a card: a server's form (T67), the note that goes back with a plan, the name of a model
//! to search for (T37c) — and the cards of the first and the last, with a server's page to open. What was typed for
//! the message as a card came up never lands in a field: the owner goes into one, with ⇥ or a click.

use glut::mcp::elicit::{self, Field, Format, Input, Kind, MAX_VALUE_CHARS, Problem};
use glut_app::{forms, models, text};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{
    Check, Form, FormField, Key, Notice, NoticeTone, Picker, Radio, Radios, SearchField, Switch,
    TextField, grown, words,
};

use crate::asks::{Open, What};
use crate::card::{Look, Sheet};
use crate::steps::pick_row;
use crate::talk::{Does, Entry};
use crate::texts::{fill, t};
use crate::window::GlutWindow;
use crate::window::asks::Press;

/// The most options of a choice that stand under one another; more of them wait in a menu.
const MOST_RADIOS: usize = 5;
/// The most characters of a text that surely stand in its field at once.
const ONE_LINE: usize = 40;
/// A menu's width, px.
const PICKER_WIDTH: f32 = 260.;
/// The most models listed at once; a part of a name narrows them.
const MOST_MODELS: usize = 7;
/// The room between the checks of a choice of several, px.
const CHECK_GAP: f32 = 6.;
/// How a date and a time are written, as a field that wants one shows it.
const DATE_LIKE: &str = "2026-10-29";
const TIME_LIKE: &str = "2026-10-29T14:00:00+01:00";

/// What one field of a form holds.
pub enum Control {
    Text(Entity<InputState>),
    Bool(bool),
    One(Option<usize>),
    Several(Vec<bool>),
}

/// What the owner has filled in on a card so far.
pub struct Draft {
    /// The question's number.
    pub of: u64,
    what: Filled,
    _heard: Vec<Subscription>,
}

enum Filled {
    Form {
        controls: Vec<Control>,
        /// Why it was not sent: the field and what is wrong with it.
        problem: Option<(usize, Problem)>,
    },
    Note(Entity<InputState>),
    Model {
        search: Entity<InputState>,
        /// Every model of every provider set up; `None` while they are read.
        known: Option<Vec<(String, String)>>,
        /// The row the arrows went to, and what was searched for then: other words begin at the first again.
        at: (usize, String),
    },
}

impl Draft {
    /// What `open` wants filled in, empty or as the server proposes it; `None` where it wants nothing.
    pub fn of(open: &Open, window: &mut Window, cx: &mut Context<GlutWindow>) -> Option<Self> {
        let mut heard = Vec::new();
        let what = match &open.what {
            What::Server(asked, _) => {
                let elicit::What::Form(form) = &asked.what else {
                    return None;
                };
                let controls = form
                    .fields
                    .iter()
                    .map(|field| control(field, &mut heard, window, cx))
                    .collect();
                Filled::Form {
                    controls,
                    problem: None,
                }
            }
            What::Gate(gate) if gate.is_plan() => {
                let note = cx.new(|cx| InputState::new(window, cx).placeholder(t().plan_note));
                Filled::Note(note)
            }
            What::Gate(_) | What::Waits(_) => return None,
            What::Model(_) => {
                let search = cx.new(|cx| InputState::new(window, cx).placeholder(t().model_search));
                heard.push(cx.observe(&search, |_, _, cx| cx.notify()));
                Filled::Model {
                    search,
                    known: None,
                    at: (0, String::new()),
                }
            }
        };
        Some(Self {
            of: open.number,
            what,
            _heard: heard,
        })
    }

    /// Whether the owner writes in a field of the card.
    pub fn writes(&self, window: &Window, cx: &App) -> bool {
        let held = |state: &Entity<InputState>| state.focus_handle(cx).is_focused(window);
        match &self.what {
            Filled::Form { controls, .. } => controls
                .iter()
                .any(|control| matches!(control, Control::Text(state) if held(state))),
            Filled::Note(state) | Filled::Model { search: state, .. } => held(state),
        }
    }

    /// How many fields the card has the keys can be in.
    pub fn fields(&self) -> usize {
        match &self.what {
            Filled::Form { controls, .. } => controls.len(),
            Filled::Note(_) | Filled::Model { .. } => 1,
        }
    }

    /// The field that asks for something in Glut's own words, and those.
    pub fn hinted(&self) -> Option<(&Entity<InputState>, &'static str)> {
        match &self.what {
            Filled::Note(note) => Some((note, t().plan_note)),
            Filled::Model { search, .. } => Some((search, t().model_search)),
            Filled::Form { .. } => None,
        }
    }

    /// The field of the plan's note.
    pub fn note(&self) -> Option<&Entity<InputState>> {
        match &self.what {
            Filled::Note(note) => Some(note),
            _ => None,
        }
    }

    /// Whether the card still waits for the models to pick from.
    pub fn wants_models(&self) -> bool {
        matches!(self.what, Filled::Model { known: None, .. })
    }

    pub fn know_models(&mut self, models: Vec<(String, String)>) {
        if let Filled::Model { known, .. } = &mut self.what {
            *known = Some(models);
        }
    }

    /// The models whose provider and name hold every word searched for, and how many there are of them.
    pub fn models(&self, cx: &App) -> (Vec<(String, String)>, usize) {
        let Filled::Model {
            search,
            known: Some(known),
            ..
        } = &self.what
        else {
            return (Vec::new(), 0);
        };
        let wanted = search.read(cx).value().to_lowercase();
        let wanted: Vec<&str> = wanted.split_whitespace().collect();
        let mut fits = known.iter().filter(|(provider, model)| {
            let name = format!("{provider} {model}").to_lowercase();
            wanted.iter().all(|word| name.contains(word))
        });
        let shown: Vec<_> = fits.by_ref().take(MOST_MODELS).cloned().collect();
        let count = shown.len() + fits.count();
        (shown, count)
    }

    /// Whether the owner searches in it for a model.
    pub fn searches(&self) -> bool {
        matches!(self.what, Filled::Model { .. })
    }

    /// The row Enter takes: the first, until the arrows go to another.
    fn row(&self, cx: &App) -> usize {
        match &self.what {
            Filled::Model { search, at, .. } if search.read(cx).value() == at.1.as_str() => at.0,
            _ => 0,
        }
    }

    /// The model Enter takes.
    pub fn picked(&self, cx: &App) -> Option<(String, String)> {
        self.models(cx).0.into_iter().nth(self.row(cx))
    }

    /// The row below, or above.
    pub fn step(&mut self, down: bool, cx: &App) {
        let last = self.models(cx).0.len().saturating_sub(1);
        let row = self.row(cx);
        if let Filled::Model { search, at, .. } = &mut self.what {
            let row = if down {
                (row + 1).min(last)
            } else {
                row.saturating_sub(1)
            };
            *at = (row, search.read(cx).value().to_string());
        }
    }

    /// Sets field `at` of a form.
    pub fn set(&mut self, at: usize, value: Control) {
        let Filled::Form { controls, problem } = &mut self.what else {
            return;
        };
        if let Some(control) = controls.get_mut(at) {
            *control = value;
        }
        if problem.as_ref().is_some_and(|(wrong, _)| *wrong == at) {
            *problem = None;
        }
    }

    /// The words of a field changed: what was wrong may be right.
    fn changed(&mut self) {
        if let Filled::Form { problem, .. } = &mut self.what {
            *problem = None;
        }
    }

    /// The values to send, checked against `form`. Where one does not fit it is said beside its field, which gets the
    /// keys.
    pub fn values(
        &mut self,
        form: &elicit::Form,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<serde_json::Map<String, serde_json::Value>> {
        let Filled::Form { controls, problem } = &mut self.what else {
            return None;
        };
        let inputs: Vec<Input> = controls.iter().map(|control| input(control, cx)).collect();
        let too_long = inputs.iter().position(
            |input| matches!(input, Input::Text(text) if text.chars().count() > MAX_VALUE_CHARS),
        );
        let checked = match too_long {
            Some(at) => Err((at, Problem::TooLong(MAX_VALUE_CHARS))),
            None => form.answer(&inputs),
        };
        match checked {
            Ok(values) => Some(values),
            Err((at, wrong)) => {
                *problem = Some((at, wrong));
                if let Some(Control::Text(state)) = controls.get(at) {
                    state.focus_handle(cx).focus(window, cx);
                }
                None
            }
        }
    }
}

/// The control of `field`, holding what the server proposes.
fn control(
    field: &Field,
    heard: &mut Vec<Subscription>,
    window: &mut Window,
    cx: &mut Context<GlutWindow>,
) -> Control {
    match field.start() {
        Input::Text(start) => {
            let like = match &field.kind {
                Kind::Text { format, .. } => match format {
                    Some(Format::Date) => DATE_LIKE,
                    Some(Format::DateTime) => TIME_LIKE,
                    Some(Format::Uri) => "https://",
                    Some(Format::Email) => "name@example.com",
                    None => "",
                },
                _ => "",
            };
            let state = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(like)
                    .default_value(plain(&start))
            });
            heard.push(cx.subscribe(&state, |view, _, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    if let Some(draft) = &mut view.draft {
                        draft.changed();
                    }
                    cx.notify();
                }
            }));
            Control::Text(state)
        }
        Input::Bool(on) => Control::Bool(on),
        Input::Choice(picked) => Control::One(picked),
        Input::Choices(picked) => Control::Several(picked),
    }
}

/// What the field shows goes to the server, and nothing beside it: a break or a character that draws as nothing is a
/// space.
fn plain(words: &str) -> String {
    text::clean(words).replace(['\n', '\t'], " ")
}

fn input(control: &Control, cx: &App) -> Input {
    match control {
        Control::Text(state) => Input::Text(plain(&state.read(cx).value())),
        Control::Bool(on) => Input::Bool(*on),
        Control::One(picked) => Input::Choice(*picked),
        Control::Several(picked) => Input::Choices(picked.clone()),
    }
}

/// The card of a server's form or page.
pub fn server(
    asked: &elicit::Asked,
    draft: Option<&Draft>,
    look: &Look<'_>,
    cx: &App,
) -> AnyElement {
    let title = forms::title(asked);
    let about = fill(
        t().form_about,
        &[("server", &text::clean(&asked.server).replace('\n', " "))],
    );
    match &asked.what {
        elicit::What::Page { message, url } => page(title, about, message, url, look),
        elicit::What::Form(form) => fields(title, about, form, draft, look, cx),
        // Declined before it gets a card.
        elicit::What::Secret { .. } => div().into_any_element(),
    }
}

fn page(title: String, about: String, message: &str, url: &str, look: &Look<'_>) -> AnyElement {
    let texts = t();
    let host = text::clean(&elicit::host_of(url));
    let message = text::clean(message);
    let mut body = Vec::new();
    // The host first and apart, where no message can push it away or stand above it in its form.
    body.push(look.code("page-host", host.clone()));
    if !url.starts_with("https://") {
        body.push(
            Notice::new("page-bare", NoticeTone::Warning, texts.page_bare)
                .text(texts.page_bare_about)
                .into_any_element(),
        );
    }
    body.push(
        div()
            .text_xs()
            .font_family(look.mono.clone())
            .text_color(look.palette.card_quiet)
            .child(words("page-url", text::clean(url)))
            .into_any_element(),
    );
    if !message.trim().is_empty() {
        body.push(message_of(message.clone()));
    }
    body.push(look.small("form-about", about, true));
    look.card(Sheet {
        title,
        said: format!("{host}. {message}"),
        body,
        keys: vec![
            look.key(
                Key::new("page-open", texts.page_open).primary(),
                Press::Open,
            ),
            look.key(
                Key::new("form-decline", texts.form_decline).grave(),
                Press::Decline,
            ),
        ],
        hint: texts.page_keys.to_owned(),
        unread: texts.form_scroll,
        fault: None,
    })
}

fn fields(
    title: String,
    about: String,
    form: &elicit::Form,
    draft: Option<&Draft>,
    look: &Look<'_>,
    cx: &App,
) -> AnyElement {
    let texts = t();
    let (controls, problem): (&[Control], _) = match draft.map(|draft| &draft.what) {
        Some(Filled::Form { controls, problem }) => (controls, problem.as_ref()),
        _ => (&[], None),
    };
    let label = |field: &Field| text::clean(field.label()).replace('\n', " ");
    let fault = problem.and_then(|(at, problem)| {
        let field = form.fields.get(*at)?;
        Some(forms::problem(&label(field), problem))
    });
    let shown = form
        .fields
        .iter()
        .zip(controls)
        .enumerate()
        .map(|(at, (field, control))| {
            let wrong = problem.is_some_and(|(wrong, _)| *wrong == at);
            let name = label(field);
            let drawn = look.part(at + 1, drawn(at, &name, field, control, wrong, look, cx));
            FormField::new(name, drawn)
                .required(field.required)
                .when_some(field.description.as_ref(), |shown, about| {
                    shown.help(text::clean(about))
                })
                .when_some(fault.clone().filter(|_| wrong), FormField::fault)
        });
    let message = text::clean(&form.message);
    let mut body = Vec::new();
    if !message.trim().is_empty() {
        body.push(message_of(message.clone()));
    }
    if !form.fields.is_empty() {
        body.push(Form::new("ask-form").fields(shown).into_any_element());
    }
    body.push(look.small("form-about", about, true));
    look.card(Sheet {
        title,
        said: message,
        body,
        keys: vec![
            div()
                .debug_selector(|| "form-send".into())
                .child(look.key(
                    Key::new("form-send", texts.form_send).primary(),
                    Press::Send,
                ))
                .into_any_element(),
            look.key(
                Key::new("form-decline", texts.form_decline).grave(),
                Press::Decline,
            ),
        ],
        hint: texts.form_keys.to_owned(),
        unread: texts.form_scroll,
        // Under the keys too: its field may be out of sight.
        fault,
    })
}

fn message_of(message: String) -> AnyElement {
    div()
        .text_sm()
        .child(words("form-message", message))
        .into_any_element()
}

/// Field `at` as the owner fills it in.
fn drawn(
    at: usize,
    name: &str,
    field: &Field,
    control: &Control,
    wrong: bool,
    look: &Look<'_>,
    cx: &App,
) -> AnyElement {
    let name = SharedString::from(name.to_owned());
    let id = |part: &str| SharedString::from(format!("form-{part}-{at}"));
    let set = {
        let view = look.view.clone();
        move |value: Control, cx: &mut App| {
            view.update(cx, |view, cx| view.fill(at, value, cx)).ok();
        }
    };
    let options = match &field.kind {
        Kind::Choice { options, .. } | Kind::Choices { options, .. } => options.as_slice(),
        _ => &[],
    };
    let labels = options
        .iter()
        .map(|option| text::clean(&option.label).replace('\n', " "));
    match control {
        Control::Text(state) => {
            let field = TextField::new(state).name(name).invalid(wrong);
            // A field is one line, and what is sent is what the owner saw: a long one stands whole under it.
            let whole = plain(&state.read(cx).value());
            let whole = (whole.chars().count() > ONE_LINE).then(|| {
                div()
                    .debug_selector(|| "form-whole".into())
                    .text_xs()
                    .font_family(look.mono.clone())
                    .child(words(id("whole"), whole))
            });
            v_flex()
                .gap_1()
                .child(field)
                .children(whole)
                .into_any_element()
        }
        Control::Bool(on) => div()
            .flex()
            .child(
                Switch::new(id("switch"), name)
                    .on(*on)
                    .on_click(move |on, _, cx| set(Control::Bool(*on), cx)),
            )
            .into_any_element(),
        Control::One(picked) if options.len() <= MOST_RADIOS => {
            let radios = Radios::new(id("radios"), name, labels.map(Radio::new));
            let radios = match picked {
                Some(at) => radios.chosen(*at),
                None => radios,
            };
            radios
                .on_pick(move |at, _, cx| set(Control::One(Some(at)), cx))
                .into_any_element()
        }
        Control::One(picked) => Picker::new(id("picker"), name, labels)
            .chosen(*picked)
            .placeholder("…")
            .width(PICKER_WIDTH)
            .on_pick(move |at, _, cx| set(Control::One(Some(at)), cx))
            .into_any_element(),
        Control::Several(picked) => v_flex()
            .gap(grown(CHECK_GAP))
            .children(labels.zip(picked).enumerate().map(|(option, (label, on))| {
                let (set, picked) = (set.clone(), picked.clone());
                Check::new(id(&format!("check-{option}")), label)
                    .ticked(*on)
                    .on_click(move |on, _, cx| {
                        let mut picked = picked.clone();
                        picked[option] = *on;
                        set(Control::Several(picked), cx);
                    })
            }))
            .into_any_element(),
    }
}

/// The card that asks which model an agent or a skill of Glut's own gets.
pub fn model(draft: Option<&Draft>, look: &Look<'_>, cx: &App) -> AnyElement {
    let texts = t();
    let mut body = Vec::new();
    if let Some(draft) = draft
        && let Filled::Model { search, known, .. } = &draft.what
    {
        body.push(look.part(1, SearchField::new(search, texts.model_search)));
        let (shown, count) = draft.models(cx);
        let taken = draft.row(cx);
        let more = count - shown.len();
        let rows = shown
            .into_iter()
            .enumerate()
            .map(|(at, (provider, model))| {
                let entry = Entry {
                    name: text::clean(&model),
                    about: text::clean(&provider),
                    now: false,
                    does: Does::Gives { provider, model },
                };
                let id = SharedString::from(format!("model-{at}"));
                pick_row(id, entry, at == taken, look.palette, look.view.clone())
            });
        body.push(v_flex().w_full().children(rows).into_any_element());
        if let Some(known) = known.as_ref().filter(|_| count == 0) {
            let none = if known.is_empty() {
                texts.model_unknown
            } else {
                texts.model_none
            };
            body.push(look.small("model-none", none.to_owned(), true));
        } else if more > 0 {
            let said = fill(texts.model_more, &[("n", &more)]);
            body.push(look.small("model-more", said, true));
        }
    }
    look.card(Sheet {
        title: texts.model_ask.to_owned(),
        said: String::new(),
        body,
        keys: vec![look.key(Key::new("model-skip", texts.model_skip), Press::Model(None))],
        hint: texts.model_keys.to_owned(),
        unread: texts.model_keys,
        fault: None,
    })
}

/// Has the models read that `view`'s card offers.
pub fn read_models(home: std::path::PathBuf, of: u64, cx: &mut Context<GlutWindow>) {
    let models = cx.background_spawn(async move { models::all(&home) });
    cx.spawn(async move |view, cx| {
        let models = models.await;
        view.update(cx, |view, cx| {
            if let Some(draft) = view.draft.as_mut().filter(|draft| draft.of == of) {
                draft.know_models(models);
                cx.notify();
            }
        })
        .ok();
    })
    .detach();
}
