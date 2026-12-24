//! What stands beside a page and leads through it — the parts of the settings, the files that changed, the plans, the
//! arena's models, the sessions —, drawn the same on every page: on a ground of its own a shade under the page's, with
//! its name and its keys at its head, and rows in groups under it. The one that is shown lies on it as a card.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{ScrollArea, grown};
use schimmer::shell::{Ground, Palette, Slab, text_scale};

use crate::row::{Place, ROW_GAP, ROW_PAD_X};

/// Its narrowest, and its width until the owner pulls it, px.
const MIN: f32 = 200.;
const WIDTH: f32 = 268.;
/// The room between its head, what stands under that and its list, px.
const GAP: f32 = 14.;
/// The room over a group's name and under it, px.
const GROUP_TOP: f32 = 14.;
const GROUP_FOOT: f32 = 4.;
/// The height of its head, px: with keys in it or without, the lists begin at the same place.
const HEAD: f32 = 32.;

/// A page's shelf.
pub struct Shelf {
    id: &'static str,
    name: SharedString,
    keys: Vec<AnyElement>,
    tools: Option<AnyElement>,
    list: Vec<AnyElement>,
    scroll: ScrollHandle,
}

impl Shelf {
    /// The shelf called `name`, its list scrolled as `place` keeps it.
    pub fn new(id: &'static str, name: impl Into<SharedString>, place: &Place) -> Self {
        Self {
            scroll: place.scroll().clone(),
            id,
            name: name.into(),
            keys: Vec::new(),
            tools: None,
            list: Vec::new(),
        }
    }

    /// A key at the end of its head.
    pub fn key(mut self, key: impl IntoElement) -> Self {
        self.keys.push(key.into_any_element());
        self
    }

    /// What stands under its head and does not scroll: a search, a choice.
    pub fn tools(mut self, tools: impl IntoElement) -> Self {
        self.tools = Some(tools.into_any_element());
        self
    }

    /// The group `name` of its list; one without rows is none.
    pub fn group(
        mut self,
        name: impl Into<SharedString>,
        rows: impl IntoIterator<Item = AnyElement>,
        palette: &Palette,
    ) -> Self {
        let mut rows = rows.into_iter().peekable();
        if rows.peek().is_some() {
            let first = self.list.is_empty();
            self.list
                .push(group_name(name, first, palette).into_any_element());
            self.list.extend(rows);
        }
        self
    }

    /// Rows that need no name over them.
    pub fn rows(mut self, rows: impl IntoIterator<Item = AnyElement>) -> Self {
        self.list.extend(rows);
        self
    }

    /// Its slab, `folded` or open; `on_fold` is told what its tab asks.
    pub fn slab(
        self,
        folded: bool,
        on_fold: impl Fn(bool, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Slab {
        let palette = Palette::of(cx);
        let list = v_flex().w_full().gap(grown(2.)).children(self.list);
        let content = v_flex()
            .size_full()
            .gap(grown(GAP))
            .child(head(&self.name, self.keys, &palette))
            .children(self.tools)
            .child(outset(
                ScrollArea::new(
                    SharedString::from(format!("{}-list", self.id)),
                    self.name.clone(),
                    list,
                )
                .track(&self.scroll),
            ));
        slab(self.id, self.name, content, folded, on_fold, cx)
    }
}

/// The slab of a shelf whose `content` draws itself.
pub fn slab(
    id: &'static str,
    name: impl Into<SharedString>,
    content: impl IntoElement,
    folded: bool,
    on_fold: impl Fn(bool, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Slab {
    // Larger names want more room.
    let scale = text_scale(cx);
    Slab::new(id, content)
        .ground(Ground::Deep)
        .min(MIN * scale)
        .grow(0.)
        .width(Some(WIDTH * scale))
        .folds(name)
        .folded(folded)
        .on_fold(on_fold)
}

/// A shelf's head: its name and its keys.
pub fn head(
    name: &SharedString,
    keys: Vec<AnyElement>,
    palette: &Palette,
) -> impl IntoElement + use<> {
    h_flex()
        .w_full()
        .flex_none()
        .min_h(grown(HEAD))
        .gap(grown(ROW_GAP))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.ink)
                .child(name.clone()),
        )
        .children(keys)
}

/// `list` as wide as its rows' cards: what is in them stands in line with the head over it.
pub fn outset(list: impl IntoElement) -> Div {
    div().flex_1().min_h_0().mx(grown(-ROW_PAD_X)).child(list)
}

/// The name of a group of rows.
pub fn group_name(name: impl Into<SharedString>, first: bool, palette: &Palette) -> Div {
    div()
        .px(grown(ROW_PAD_X))
        .when(!first, |name| name.pt(grown(GROUP_TOP)))
        .pb(grown(GROUP_FOOT))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(palette.quiet)
        .child(name.into())
}
