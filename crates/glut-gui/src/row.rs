//! A row of a list beside the page — a file that changed, a step, an agent, a part of the settings —: its name, what
//! stands small under it, a sign before them and what stands after them. A stop for the Tab key that shows where the
//! keys are, and in one [`Line`] ↑ and ↓ go from row to row; the chosen one lies as a card on the list's ground.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::Button as BaseButton;
use gpui_kit::component::{Icon, v_flex};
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
/// How dark the shadow under the chosen one is.
const PICKED_SHADE: f32 = 0.1;
/// The height of its lines, of their size: the letters' tails need the room.
const ROW_LINE: f32 = 1.5;
/// The circle round a row's sign, as the rail draws its own, and the icon in it, px.
const RING: f32 = 26.;
const RING_ICON: f32 = 13.;
/// How faint one is that was gone over.
const SEEN_INK: f32 = 0.55;

/// What a press on a row does.
type Act = Rc<dyn Fn(&mut App)>;

/// How far a list is scrolled, kept by its page from one drawing to the next.
#[derive(Clone, Default)]
pub struct Place {
    scroll: ScrollHandle,
    /// The chosen row comes into sight as the list is drawn next.
    seeks: Rc<Cell<bool>>,
}

impl Place {
    /// The rows of the list, made anew with every drawing of it.
    pub fn line(&self) -> Line {
        Line {
            rows: Rc::default(),
            place: self.clone(),
        }
    }

    /// Something else than a press on it chose a row: the list goes along.
    pub fn follow(&self) {
        self.seeks.set(true);
    }

    pub fn scroll(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// Scrolls as far as it takes to see all of what lies at `row`, given in the window, and a little beyond it.
    fn show(&self, row: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let (area, now) = (self.scroll.bounds(), self.scroll.offset());
        let beyond =
            (row.size.height / 2.).min((area.size.height - row.size.height).max(px(0.)) / 2.);
        let over = area.top() + beyond - row.top();
        let under = row.bottom() + beyond - area.bottom();
        let by = if over > px(0.) {
            over
        } else if under > px(0.) {
            -under
        } else {
            return;
        };
        let most = self.scroll.max_offset().y.max(px(0.));
        let to = (now.y + by).clamp(-most, px(0.));
        if to != now.y {
            self.scroll.set_offset(point(now.x, to));
            window.defer(cx, |window, _| window.refresh());
        }
    }
}

/// A row, and where it was drawn in the window.
type Stood = (FocusHandle, Bounds<Pixels>);

/// Rows that stand under one another: ↑ and ↓ lead from one to the next, and the list goes along.
#[derive(Clone)]
pub struct Line {
    rows: Rc<RefCell<Vec<Stood>>>,
    place: Place,
}

impl Line {
    /// Takes the next row in, and says where it stands.
    fn take(&self, row: FocusHandle) -> usize {
        let mut rows = self.rows.borrow_mut();
        rows.push((row, Bounds::default()));
        rows.len() - 1
    }

    /// The row at `at` was drawn at `bounds`.
    fn drawn(
        &self,
        at: usize,
        bounds: Bounds<Pixels>,
        chosen: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(row) = self.rows.borrow_mut().get_mut(at) {
            row.1 = bounds;
        }
        if chosen && self.place.seeks.take() {
            self.place.show(bounds, window, cx);
        }
    }

    /// `key` leads from the row at `at` to another one, which has the keys then; whether it did. None is past either
    /// end.
    fn goes(&self, at: usize, key: &str, window: &mut Window, cx: &mut App) -> bool {
        let to = match key {
            "up" => at.checked_sub(1),
            "down" => Some(at + 1),
            _ => None,
        };
        let row = to.and_then(|to| self.rows.borrow().get(to).cloned());
        let Some((row, bounds)) = row else {
            return false;
        };
        row.focus(window, cx);
        self.place.show(bounds, window, cx);
        true
    }
}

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

/// The ground of the chosen one in a list, for a row whose edge is there already: a card, which the page beside it
/// belongs to.
pub fn picked<E: Styled>(row: E, palette: &Palette) -> E {
    row.bg(palette.card)
        .border_color(palette.ink.opacity(palette.edge))
        .shadow(vec![
            BoxShadow::new(px(0.), px(1.), black().opacity(PICKED_SHADE)).blur_radius(px(3.)),
        ])
}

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
    line: Option<Line>,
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
            sign: None,
            chosen: false,
            seen: false,
            act: Rc::new(move |cx| {
                view.update(cx, |view, cx| act(view, cx)).ok();
            }),
            line: None,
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

    /// The rows it stands among: ↑ and ↓ go on to the next.
    pub fn within(mut self, line: &Line) -> Self {
        self.line = Some(line.clone());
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
        let act = self.act;
        let selector = self.id.clone();
        let place = self.line.map(|line| (line.take(focus.clone()), line));
        let (chosen, drawn) = (self.chosen, place.clone());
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
            .text_color(ink)
            .border_1()
            .border_color(transparent_black())
            .rounded(grown(ROW_CORNER))
            .map(|row| match self.chosen {
                true => picked(row, &palette),
                false => row.hover(move |style| style.bg(hover)),
            })
            .when(focused, |row| row.border_color(palette.ink))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                act(cx);
            })
            .when_some(place, |row, (at, line)| {
                row.on_key_down(move |event, window, cx| {
                    let key = &event.keystroke;
                    if !key.modifiers.modified() && line.goes(at, &key.key, window, cx) {
                        cx.stop_propagation();
                    }
                })
            })
            .when_some(drawn, |row, (at, line)| {
                let told = canvas(
                    move |bounds, window, cx| line.drawn(at, bounds, chosen, window, cx),
                    |_, (), _, _| {},
                );
                row.relative().child(told.absolute().inset_0())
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
