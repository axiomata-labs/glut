//! A row of a list in a page or beside the conversation — an agent, a run of a plan, an idea for one —: its name, what
//! stands small under it, a sign before them and what stands after them; a stop for the Tab key that shows where the keys
//! are. What leads through a page beside it is Schimmer's `Shelf`.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::grown;
use schimmer::shell::Palette;

/// The room in and between a row's parts, its corner, and how faint the ground of the one under the pointer is.
pub const ROW_PAD_X: f32 = 10.;
pub const ROW_PAD_Y: f32 = 6.;
pub const ROW_GAP: f32 = 8.;
const ROW_CORNER: f32 = 10.;
const HOVER_INK: f32 = 0.05;
/// The height of its lines, of their size: the letters' tails need the room.
const ROW_LINE: f32 = 1.5;
/// The circle round a row's sign, as the rail draws its own, and the icon in it, px.
const RING: f32 = 26.;
const RING_ICON: f32 = 13.;

/// What a press on a row does.
type Act = Rc<dyn Fn(&mut App)>;

/// `sign` in the circle every row's sign has, so names under one another stay in line.
pub fn ring(sign: impl IntoElement, palette: &Palette) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(grown(RING))
        .rounded_full()
        .bg(palette.well)
        .child(sign)
}

/// The icon of what a row leads to, in its circle: full where it is the one shown, as in the rail.
pub fn emblem(icon: IconName, chosen: bool, palette: &Palette) -> Div {
    let ink = if chosen {
        palette.chosen_ink
    } else {
        palette.quiet
    };
    let icon = Icon::new(icon).size(grown(RING_ICON)).text_color(ink);
    ring(icon, palette).when(chosen, |ring| ring.bg(palette.chosen))
}

/// The row; its children stand at its end.
#[derive(IntoElement)]
pub struct Row {
    id: SharedString,
    name: SharedString,
    about: SharedString,
    facts: SharedString,
    spoken: SharedString,
    sign: Option<AnyElement>,
    act: Act,
    holds: Vec<AnyElement>,
}

impl Row {
    /// The row `name`, which does `act` in `view`: the window, or one of its pages.
    pub fn new<V: 'static>(
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        view: &WeakEntity<V>,
        act: impl Fn(&mut V, &mut Context<V>) + 'static,
    ) -> Self {
        let (name, view) = (name.into(), view.clone());
        Self {
            id: id.into(),
            spoken: name.clone(),
            name,
            about: SharedString::default(),
            facts: SharedString::default(),
            sign: None,
            act: Rc::new(move |cx| {
                view.update(cx, |view, cx| act(view, cx)).ok();
            }),
            holds: Vec::new(),
        }
    }

    /// What stands small under its name.
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = about.into();
        self
    }

    /// What stands small after that and is never cut for it.
    pub fn facts(mut self, facts: impl Into<SharedString>) -> Self {
        self.facts = facts.into();
        self
    }

    /// All of it in words, for a screen reader; its name alone, unless told otherwise.
    pub fn spoken(mut self, spoken: impl Into<SharedString>) -> Self {
        self.spoken = spoken.into();
        self
    }

    /// The sign before its name.
    pub fn sign(mut self, sign: impl IntoElement) -> Self {
        self.sign = Some(sign.into_any_element());
        self
    }
}

impl ParentElement for Row {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.holds.extend(elements);
    }
}

impl RenderOnce for Row {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = Palette::of(cx);
        let focus = window
            .use_keyed_state(
                SharedString::from(format!("{}/focus", self.id)),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let hover = palette.ink.opacity(HOVER_INK);
        let act = self.act;
        let selector = self.id.clone();
        let centred = self.sign.is_some() || self.about.is_empty();
        BaseButton::new(self.id)
            .accessibility_label(self.spoken)
            .debug_selector(move || selector.to_string())
            .track_focus(&focus)
            .cursor_pointer()
            .flex()
            .when(centred, |row| row.items_center())
            .when(!centred, |row| row.items_start())
            .justify_start()
            .gap(grown(ROW_GAP))
            .w_full()
            .px(grown(ROW_PAD_X))
            .py(grown(ROW_PAD_Y))
            .text_sm()
            .line_height(relative(ROW_LINE))
            .text_color(palette.ink)
            .border_1()
            .border_color(transparent_black())
            .rounded(grown(ROW_CORNER))
            .hover(move |style| style.bg(hover))
            .when(focused, |row| row.border_color(palette.ink))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                act(cx);
            })
            .children(self.sign)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().w_full().truncate().child(self.name))
                    .when(!(self.about.is_empty() && self.facts.is_empty()), |words| {
                        words.child(
                            h_flex()
                                .w_full()
                                .gap(grown(ROW_GAP))
                                .text_xs()
                                .text_color(palette.quiet)
                                .child(div().flex_1().min_w_0().truncate().child(self.about))
                                .children(
                                    (!self.facts.is_empty())
                                        .then(|| div().flex_none().child(self.facts)),
                                ),
                        )
                    }),
            )
            .children(self.holds)
    }
}
