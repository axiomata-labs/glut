//! A row of a list beside the page — a file that changed, a step, an agent —: its name, what stands small under it, a
//! sign before them and what stands after them. A stop for the Tab key that shows where the keys are; the chosen one
//! lies on a neutral ground.

use std::rc::Rc;

use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::grown;
use schimmer::shell::Palette;

use crate::window::GlutWindow;

/// The room in and between a row's parts, its corner, and how faint the ground of the chosen one and of the one under
/// the pointer are.
pub const ROW_PAD_X: f32 = 10.;
pub const ROW_PAD_Y: f32 = 6.;
pub const ROW_GAP: f32 = 8.;
const ROW_CORNER: f32 = 10.;
const CHOSEN_INK: f32 = 0.1;
const HOVER_INK: f32 = 0.05;
/// The height of its lines, of their size: the letters' tails need the room.
const ROW_LINE: f32 = 1.5;
/// How faint one is that was gone over.
const SEEN_INK: f32 = 0.55;

/// What a press on a row does.
type Act = Rc<dyn Fn(&mut GlutWindow, &mut Context<GlutWindow>)>;

/// The row; its children stand at its end.
#[derive(IntoElement)]
pub struct Row {
    id: SharedString,
    name: SharedString,
    about: SharedString,
    spoken: SharedString,
    sign: Option<AnyElement>,
    chosen: bool,
    seen: bool,
    act: Act,
    view: WeakEntity<GlutWindow>,
    holds: Vec<AnyElement>,
}

impl Row {
    /// The row `name`, which does `act` in the window `view`.
    pub fn new(
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        view: &WeakEntity<GlutWindow>,
        act: impl Fn(&mut GlutWindow, &mut Context<GlutWindow>) + 'static,
    ) -> Self {
        let name = name.into();
        Self {
            id: id.into(),
            spoken: name.clone(),
            name,
            about: SharedString::default(),
            sign: None,
            chosen: false,
            seen: false,
            act: Rc::new(act),
            view: view.clone(),
            holds: Vec::new(),
        }
    }

    /// What stands small under its name.
    pub fn about(mut self, about: impl Into<SharedString>) -> Self {
        self.about = about.into();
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

    /// Whether it is the one shown.
    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }

    /// Whether the owner went over it: it stands fainter.
    pub fn seen(mut self, seen: bool) -> Self {
        self.seen = seen;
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
        let ink = if self.seen {
            palette.ink.opacity(SEEN_INK)
        } else {
            palette.ink
        };
        let (act, view) = (self.act, self.view);
        let selector = self.id.clone();
        BaseButton::new(self.id)
            .accessibility_label(self.spoken)
            .debug_selector(move || selector.to_string())
            .track_focus(&focus)
            .cursor_pointer()
            .flex()
            .items_start()
            .justify_start()
            .gap(grown(ROW_GAP))
            .w_full()
            .px(grown(ROW_PAD_X))
            .py(grown(ROW_PAD_Y))
            .text_sm()
            .line_height(relative(ROW_LINE))
            .text_color(ink)
            .border_1()
            .border_color(if focused {
                palette.ink
            } else {
                transparent_black()
            })
            .rounded(grown(ROW_CORNER))
            .when(self.chosen, |row| row.bg(palette.ink.opacity(CHOSEN_INK)))
            .hover(move |style| style.bg(hover))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                view.update(cx, |view, cx| act(view, cx)).ok();
            })
            .children(self.sign)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().w_full().truncate().child(self.name))
                    .when(!self.about.is_empty(), |words| {
                        words.child(
                            div()
                                .w_full()
                                .truncate()
                                .text_xs()
                                .text_color(palette.quiet)
                                .child(self.about),
                        )
                    }),
            )
            .children(self.holds)
    }
}
