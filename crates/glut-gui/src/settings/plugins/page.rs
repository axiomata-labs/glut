//! A plugin's page as the window draws it: the plugin names the blocks, Glut draws them in its own look. The host has
//! checked its size, its depth and its pictures; the words are a stranger's and are cleaned here.

use std::collections::HashMap;
use std::sync::Arc;

use glut_app::plugins::{self, ui};
use glut_app::text;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{Divider, Key, Picker, SettingRow, Switch, TextField, grown};
use schimmer::shell::Palette;

use super::{AskedPlugin, SettingsPage};

/// Between two blocks, and beside one another in a row, px at 100 %.
const APART: f32 = 12.;
const BESIDE: f32 = 8.;
/// The widest a field gets, and the tallest a picture, px at 100 %.
const FIELD_WIDTH: f32 = 420.;
const PICTURE_HEIGHT: f32 = 320.;

/// A page with what drawing it needs.
pub(super) struct Drawn {
    page: ui::Page,
    roots: Vec<usize>,
    children: Vec<Vec<usize>>,
    /// Its fields, by the id the plugin gave them.
    fields: HashMap<String, Typing>,
    /// Its pictures, by their block's place.
    pictures: HashMap<usize, Arc<Image>>,
    /// The one key of the owner's orange, and what Enter in a field presses: none where the page has two of them.
    main: Option<String>,
}

/// A field of a page as it is typed into.
struct Typing {
    state: Entity<InputState>,
    /// What stood there as the plugin last heard of it.
    told: String,
    _heard: Subscription,
}

impl Drawn {
    /// `page`, in place of the one that `stood` there: a field that stays keeps the keys, and what was typed into it
    /// since the plugin was last told; else it holds what the plugin says.
    pub(super) fn of(
        page: ui::Page,
        stood: Option<Self>,
        window: &mut Window,
        cx: &mut Context<SettingsPage>,
    ) -> Self {
        let (roots, children) = plugins::tree_of(&page);
        let mut before = stood.map(|stood| stood.fields).unwrap_or_default();
        let mut fields = HashMap::new();
        let mut pictures = HashMap::new();
        let mut mains = Vec::new();
        for (at, node) in page.nodes.iter().enumerate() {
            match &node.block {
                ui::Block::Field(field) => {
                    let typing = Typing::of(field, before.remove(&field.id), window, cx);
                    fields.insert(field.id.clone(), typing);
                }
                ui::Block::Picture(picture) => {
                    let format = if picture.bytes.starts_with(b"\x89PNG") {
                        ImageFormat::Png
                    } else {
                        ImageFormat::Jpeg
                    };
                    let image = Image::from_bytes(format, picture.bytes.clone());
                    pictures.insert(at, Arc::new(image));
                }
                ui::Block::Button(button) if button.primary => mains.push(button.id.clone()),
                _ => {}
            }
        }
        let main = mains.pop().filter(|_| mains.is_empty());
        Self {
            page,
            roots,
            children,
            fields,
            pictures,
            main,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.page.nodes.is_empty()
    }

    /// Every field with what stands in it, as the plugin is told now.
    pub(super) fn told(&mut self, cx: &App) -> Vec<(String, String)> {
        for typing in self.fields.values_mut() {
            typing.told = typing.state.read(cx).value().to_string();
        }
        plugins::fields_of(&self.page, |id| {
            self.fields.get(id).map(|typing| typing.told.clone())
        })
    }

    #[cfg(test)]
    pub(super) fn field_of(&self, id: &str) -> Option<Entity<InputState>> {
        self.fields.get(id).map(|typing| typing.state.clone())
    }

    /// Its words, block by block.
    #[cfg(test)]
    pub(super) fn words(&self) -> Vec<String> {
        let words = self.page.nodes.iter().filter_map(|node| match &node.block {
            ui::Block::Card(words) | ui::Block::Text(words) | ui::Block::Note(words) => {
                Some(words.clone())
            }
            _ => None,
        });
        words.collect()
    }

    /// The page; while it `waits` for the plugin its controls rest. A list to pick from is `width` wide.
    pub(super) fn shows(
        &self,
        waits: bool,
        width: f32,
        cx: &mut Context<SettingsPage>,
    ) -> AnyElement {
        let blocks = self.roots.iter();
        let blocks: Vec<_> = blocks
            .map(|at| self.block(*at, waits, width, false, cx))
            .collect();
        v_flex()
            .w_full()
            .gap(grown(APART))
            .children(blocks)
            .into_any_element()
    }

    /// The block `at` with all in it; `beside` others in a row it takes no more room than it needs.
    fn block(
        &self,
        at: usize,
        waits: bool,
        width: f32,
        beside: bool,
        cx: &mut Context<SettingsPage>,
    ) -> AnyElement {
        let id = SharedString::from(format!("plugin-block-{at}"));
        let in_row = matches!(self.page.nodes[at].block, ui::Block::Row);
        let children = self.children[at].iter();
        let children: Vec<AnyElement> = children
            .map(|child| self.block(*child, waits, width, in_row, cx))
            .collect();
        match &self.page.nodes[at].block {
            ui::Block::Card(title) => v_flex()
                .w_full()
                .gap(grown(APART))
                // Not as near to what stands over it as to its own.
                .when(at > 0, |card| card.pt(grown(BESIDE)))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(text::clean(title)),
                )
                .children(children)
                .into_any_element(),
            ui::Block::Row => h_flex()
                .w_full()
                .flex_wrap()
                .items_center()
                .gap(grown(BESIDE))
                .children(children)
                .into_any_element(),
            ui::Block::List => {
                let rows = children.into_iter().enumerate().map(|(nth, row)| {
                    v_flex()
                        .w_full()
                        .gap(grown(BESIDE))
                        .children((nth > 0).then(Divider::new))
                        .child(row)
                });
                v_flex()
                    .w_full()
                    .gap(grown(BESIDE))
                    .children(rows)
                    .into_any_element()
            }
            ui::Block::Text(words) => div()
                .min_w_0()
                .text_sm()
                .when(!beside, Styled::w_full)
                .child(text::clean(words))
                .into_any_element(),
            ui::Block::Note(words) => quiet(text::clean(words), cx),
            ui::Block::Picture(picture) => self.picture(at, &picture.description, cx),
            ui::Block::Button(button) => {
                let key = Key::new(id, text::clean(&button.label)).disabled(waits);
                let key = if self.main.as_ref() == Some(&button.id) {
                    key.primary()
                } else {
                    key
                };
                let pressed = button.id.clone();
                let key = key.on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(AskedPlugin::Acted(ui::Action::Clicked(pressed.clone())));
                }));
                h_flex().child(key).into_any_element()
            }
            ui::Block::Switch(switch) => {
                let label = text::clean(&switch.label);
                let switched = switch.id.clone();
                let control = Switch::new(id, label.clone())
                    .on(switch.on)
                    .disabled(waits)
                    .on_click(cx.listener(move |_, on: &bool, _, cx| {
                        let action = ui::Action::Switched((switched.clone(), *on));
                        cx.emit(AskedPlugin::Acted(action));
                    }));
                if beside {
                    let row = h_flex().items_center().gap(grown(BESIDE));
                    return row.child(control).child(label).into_any_element();
                }
                SettingRow::new(label).control(control).into_any_element()
            }
            ui::Block::Field(field) => self.field(field),
            ui::Block::Choice(choice) => {
                let label = text::clean(&choice.label);
                let options = choice.options.iter();
                let options: Vec<String> = options.map(|option| text::clean(option)).collect();
                let page = cx.entity().downgrade();
                let chosen = choice.id.clone();
                let control = Picker::new(id, label.clone(), options)
                    .chosen(choice.chosen.map(|at| at as usize))
                    .width(width)
                    .on_pick(move |at, _, cx| {
                        // It has no resting state of its own: a pick meanwhile is none.
                        let Some(at) = u32::try_from(at).ok().filter(|_| !waits) else {
                            return;
                        };
                        let action = ui::Action::Chosen((chosen.clone(), at));
                        page.update(cx, |_, cx| cx.emit(AskedPlugin::Acted(action)))
                            .ok();
                    });
                SettingRow::new(label).control(control).into_any_element()
            }
        }
    }

    fn field(&self, field: &ui::Field) -> AnyElement {
        let label = text::clean(&field.label);
        let Some(typing) = self.fields.get(&field.id) else {
            return Empty.into_any_element();
        };
        v_flex()
            .w_full()
            .max_w(grown(FIELD_WIDTH))
            .gap(grown(4.))
            .child(div().text_sm().child(label.clone()))
            .child(TextField::new(&typing.state).name(label))
            .into_any_element()
    }

    fn picture(&self, at: usize, shows: &str, cx: &App) -> AnyElement {
        let shows = SharedString::from(text::clean(shows));
        let Some(image) = self.pictures.get(&at) else {
            return Empty.into_any_element();
        };
        let ink = Palette::of(cx).quiet;
        let instead = shows.clone();
        div()
            .id(SharedString::from(format!("plugin-picture-{at}")))
            .role(Role::Image)
            .aria_label(shows)
            .w_full()
            .child(
                img(Arc::clone(image))
                    .max_w_full()
                    .max_h(grown(PICTURE_HEIGHT))
                    .object_fit(ObjectFit::ScaleDown)
                    .with_fallback(move || {
                        h_flex()
                            .gap(grown(BESIDE))
                            .text_color(ink)
                            .child(Icon::new(IconName::Image))
                            .child(instead.clone())
                            .into_any_element()
                    }),
            )
            .into_any_element()
    }
}

impl Typing {
    fn of(
        field: &ui::Field,
        stood: Option<Self>,
        window: &mut Window,
        cx: &mut Context<SettingsPage>,
    ) -> Self {
        let value = text::clean(&field.value);
        let mut typing = stood.unwrap_or_else(|| {
            let hint = text::clean(&field.placeholder);
            let state = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hint)
                    .default_value(value.clone())
            });
            let _heard = cx.subscribe(&state, |page, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    page.press_main(cx);
                }
            });
            Self {
                state,
                told: value.clone(),
                _heard,
            }
        });
        let stands = typing.state.read(cx).value();
        // What was typed since is the owner's.
        if stands == typing.told && stands != value {
            let set = value.clone();
            typing
                .state
                .update(cx, |state, cx| state.set_value(set, window, cx));
        }
        typing.told = value;
        typing
    }
}

impl SettingsPage {
    /// Enter in a field of a plugin's page: its orange key.
    fn press_main(&mut self, cx: &mut Context<Self>) {
        let opened = self.shelf.opened.as_ref().filter(|open| !open.waits);
        let main = opened.and_then(|open| open.page.as_ref()?.main.clone());
        if let Some(main) = main {
            cx.emit(AskedPlugin::Acted(ui::Action::Clicked(main)));
        }
    }
}

/// A quiet line.
pub(super) fn quiet(words: String, cx: &App) -> AnyElement {
    div()
        .min_w_0()
        .text_sm()
        .text_color(Palette::of(cx).card_quiet)
        .child(words)
        .into_any_element()
}
