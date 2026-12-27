//! The question card (glut-gui G9) and the Details slab beside it: what is asked, cleaned, the answers it offers as
//! keys, and the change an edit would make or the plan — on the card itself where the window has no room beside it.
//! Which press answers is the window's word (`GlutWindow::clicked`, `on_key`), judged by `glut_app::ask`'s guard, and
//! no yes before what it covers was in view. A server's form and page and the choice of a model stand on the same card
//! ([`crate::form`]), and so does the word on a project's own settings.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use glut::permissions::Answer;
use glut_app::ask;
use glut_app::source::{self, Kind};
use glut_app::{session, text, tr};
use gpui_kit::base::{Scrollbar, ScrollbarMode};
use gpui_kit::component::input::InputState;
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{DiffRow, DiffView, Key, Notice, NoticeTone, TextField, grown, words};
use schimmer::shell::Palette;

use crate::asks::{Details, GateAsk, Open};
use crate::diffs::{self, SLAB_PAD};
use crate::live::seat::Waits;
use crate::steps::asked;
use crate::texts::{fill, t};
use crate::window::GlutWindow;
use crate::window::asks::Press;

/// How far an arrow key scrolls a question, px: about a row.
const SCROLL_ROW: f32 = 20.;
/// The least a card must show of itself to count as seen, px: a key and a little over it.
const LEAST_VIEW: f32 = 48.;
/// The least height of a card, px: that view, the hint under it on two lines, and the room round them.
const LEAST_CARD: f32 = 124.;
/// The least a scope's name on its key gets on a narrow page, in cells; the whole one stands over the keys.
const LEAST_SCOPE_CHARS: usize = 12;
/// What a key on the card leaves of the page's width beside its words, and a cell of them, px in words of the look's
/// own size.
const BESIDE_SCOPE: f32 = 190.;
const SCOPE_CELL: f32 = 7.5;
/// The cells a target's row is wrapped at before it is cut to its head and tail; the card wraps it again to its width.
const TARGET_WIDTH: usize = 100;
/// The most rows of its target a card shows.
const TARGET_ROWS: usize = 12;
/// The most cells of a scope on its key; a longer one stands in full above the keys, in at most [`SCOPE_ROWS`] rows.
const SCOPE_CHARS: usize = 60;
const SCOPE_ROWS: usize = 4;
/// The most cells of a name another party chose, and of a second model's note.
const NAME_CHARS: usize = 40;
const NOTE_CHARS: usize = 240;
/// A change on the card itself, until its height was measured: a line of it, a fold or a name between them, px, and how
/// many cells of code a line holds — a longer one is broken. Where that was too low, it grows by so much at a time.
const CHANGE_ROW: f32 = 20.;
const CHANGE_NOTE: f32 = 32.;
/// A file's name over its rows, with the room before it.
const CHANGE_FILE: f32 = 52.;
const CHANGE_CELLS: usize = 64;
const CHANGE_GROWS: f32 = 2.;
/// What stands over a field and belongs to it, its label: as much more comes into view with it, px.
const LABEL_ROOM: f32 = 28.;
/// The scrollbar of a card, at its edge, and how strongly it shows, px.
const BAR: f32 = 6.;
const BAR_ROOM: f32 = 10.;
const BAR_INK: f32 = 0.35;
/// An empty line of a plan, and how far its lists go in for each space, in words of its size.
const BLANK_LINE: f32 = 0.6;
const INDENT: f32 = 0.45;
/// The most of a line its indentation takes, and its mark: past it the words would stand outside a narrow card, where a
/// yes still covers them.
const MOST_BESIDE: f32 = 1. / 3.;
/// How strongly the ink shows in the signs of Markdown, behind code, and behind what the card holds.
const MARK_INK: f32 = 0.5;
const CODE_GROUND: f32 = 0.08;
const HELD_GROUND: f32 = 0.05;
/// The mode that runs commands without a question, as the gate names it.
const AUTO: &str = "auto";
/// The most scopes a card offers: one digit each.
const MOST_SCOPES: usize = 9;
/// The room inside the card and between its parts, px.
const CARD_PAD: f32 = 14.;
const CARD_GAP: f32 = 8.;

/// Where a key scrolls a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Up,
    Down,
    PageUp,
    PageDown,
}

/// A piece that scrolls, and how far down it was in view without a gap: scrolling back up takes nothing away, and what
/// ⇥ on its way to the keys, the wheel or the bar leaps over is not read.
#[derive(Default)]
struct Paged {
    scroll: ScrollHandle,
    seen: Cell<bool>,
    /// Down to where it was read, from its head, and how high all of it was then.
    read_to: Cell<Pixels>,
    whole: Cell<Pixels>,
    /// It stands further down than that, with a piece in between nobody saw.
    leapt: Cell<bool>,
    /// What of it the window really showed when it was drawn last, from its head: its top and its bottom. A piece the
    /// window cuts off is laid out as high as ever, and a scroll that was only asked for showed nothing yet.
    drawn: Cell<Option<(Pixels, Pixels)>>,
    /// It stood at its end, and how high it was in view there.
    ended: Cell<Option<Pixels>>,
}

impl Paged {
    fn read(&self) -> bool {
        let scroll = &self.scroll;
        let high = scroll.bounds().size.height;
        let whole = high + scroll.max_offset().y;
        // Laid out anew, wider or in smaller words: what stands at a height now stood further down before, and how
        // much further no one knows. It is read from its head again.
        let before = self.whole.replace(whole);
        if whole < before - px(0.5) {
            self.read_to.set(px(0.));
        }
        let top = -scroll.offset().y;
        let past = top > self.read_to.get() + px(1.);
        if !past {
            self.leapt.set(false);
        }
        let Some((from, to)) = self.drawn.get() else {
            return self.seen.get();
        };
        // As it stands now, and not covered by anything round it.
        let shows = high >= px(LEAST_VIEW) - px(1.)
            && to - from >= high - px(1.)
            && (from - top).abs() <= px(1.);
        if shows && past {
            // A turn of the wheel or a pull at the bar goes over a piece as ⇥ does.
            self.leapt.set(true);
        } else if shows {
            self.read_to.set(self.read_to.get().max(to));
        }
        let at_end = shows && self.read_to.get() >= whole - px(1.);
        self.seen.set(self.seen.get() || at_end);
        self.seen.get()
    }

    /// Keeps the end in view where only the room for it got smaller (a longer line under it); whether it moved.
    fn stays_at_end(&self) -> bool {
        let scroll = &self.scroll;
        let (high, last) = (scroll.bounds().size.height, scroll.max_offset().y);
        let same = (self.whole.get() - high - last).abs() <= px(1.);
        let shrank = self.ended.get().is_some_and(|before| high < before);
        let moves = same && shrank && -scroll.offset().y < last - px(0.5);
        if moves {
            scroll.set_offset(point(scroll.offset().x, -last));
        }
        let at_end = -scroll.offset().y >= last - px(1.);
        self.ended.set(at_end.then_some(high));
        moves
    }

    /// Brings what lies `to` into view for the keys: what is leapt over stays unread.
    fn leap(&self, to: Pixels) {
        self.read();
        let scroll = &self.scroll;
        let to = to.clamp(-scroll.max_offset().y, px(0.));
        self.leapt.set(self.leapt.get() || -to > self.read_to.get());
        scroll.set_offset(point(scroll.offset().x, to));
    }

    /// Notes what of it is drawn; the first thing in what scrolls. Where that changes what was read, `view` is drawn
    /// again.
    fn measure(self: &Rc<Self>, view: WeakEntity<GlutWindow>) -> impl IntoElement + use<> {
        let paged = Rc::clone(self);
        canvas(
            move |head, window, cx| {
                let shown = window.content_mask().bounds;
                let drawn = (shown.top() - head.top(), shown.bottom() - head.top());
                let high = paged.scroll.bounds().size.height;
                if paged.drawn.replace(Some(drawn)) == Some(drawn)
                    && paged.ended.get().is_none_or(|before| before == high)
                {
                    return;
                }
                // After this frame: only then all of it is laid out.
                cx.defer(move |cx| {
                    let before = paged.seen.get();
                    let moved = paged.stays_at_end();
                    if paged.read() != before || moved {
                        view.update(cx, |_, cx| cx.notify()).ok();
                    }
                });
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_0()
    }

    /// Scrolls by a row of words in `scale`, or by as much as is in view, no further than its ends; whether it moved.
    fn by(&self, way: Way, scale: f32) -> bool {
        let scroll = &self.scroll;
        let row = px(SCROLL_ROW * scale);
        self.read();
        if self.leapt.get() && matches!(way, Way::Down | Way::PageDown) {
            // Reading goes on where it stopped, with the last row of that above it.
            let from = (self.read_to.get() - row).max(px(0.));
            scroll.set_offset(point(scroll.offset().x, -from));
            return true;
        }
        let page = (scroll.bounds().size.height - row).max(row);
        let by = match way {
            Way::Up => row,
            Way::Down => -row,
            Way::PageUp => page,
            Way::PageDown => -page,
        };
        let now = scroll.offset();
        let to = (now.y + by).clamp(-scroll.max_offset().y, px(0.));
        scroll.set_offset(point(now.x, to));
        (to - now.y).abs() > px(0.5)
    }
}

/// What a yes wants of Details, beside the card.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Beside {
    /// Nothing stands there, or it stands on the card itself.
    #[default]
    Nothing,
    /// It was before the owner: a change, whose size the card tells.
    Shown,
    /// It was read to its end: a plan, or a text whole.
    Read,
}

/// How far the owner has read the open question: its card, where the window is too low for all of it, and what stands
/// beside it.
#[derive(Default)]
pub struct Reading {
    /// The question's number.
    of: u64,
    card: Rc<Paged>,
    beside: Beside,
    whole: Rc<Paged>,
    /// Details was drawn, with this question's text in it.
    drawn: Rc<Cell<bool>>,
    /// The change on the card, as high as all of it is.
    change: Rc<Fit>,
    /// A yes came before all of it was read: the card says so aloud.
    called: bool,
    /// The parts of the card the keys can be in, and the one that was brought into view for them.
    parts: Vec<FocusHandle>,
    followed: Rc<Cell<Option<usize>>>,
}

/// How high a change on the card is: laid out as high as all of it, no line of it is cut off unseen. Known only once it
/// was laid out as wide as the card is.
#[derive(Default)]
struct Fit {
    high: Cell<Option<Pixels>>,
    /// Where it begins, and where its last row ended when it was laid out last.
    top: Cell<Pixels>,
    end: Cell<Option<Pixels>>,
    /// It stands as high as it is.
    fits: Cell<bool>,
}

impl Fit {
    /// Notes where the change begins, before its rows are laid out.
    fn begins(self: &Rc<Self>) -> impl IntoElement + use<> {
        let fit = Rc::clone(self);
        canvas(
            move |bounds, _, _| {
                fit.top.set(bounds.top());
                fit.end.set(None);
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
    }

    /// Notes where its last row ends; stands under it.
    fn ends(self: &Rc<Self>) -> impl IntoElement + use<> {
        let fit = Rc::clone(self);
        let ends = canvas(
            move |bounds, _, _| fit.end.set(Some(bounds.bottom())),
            |_, (), _, _| {},
        );
        div()
            .debug_selector(|| "ask-change-end".into())
            .w_full()
            .h(px(0.))
            .child(ends.size_full())
    }

    /// Compares the two with the height it stands in, after its rows were laid out; another one is drawn anew.
    fn settles(self: &Rc<Self>, view: WeakEntity<GlutWindow>) -> impl IntoElement + use<> {
        let fit = Rc::clone(self);
        canvas(
            move |bounds, window, cx| {
                let stands = bounds.size.height;
                let needs = match fit.end.get() {
                    Some(end) => end - fit.top.get(),
                    // Its last row is not even laid out.
                    None => stands * CHANGE_GROWS + px(CHANGE_ROW),
                };
                let fits = (needs - stands).abs() <= px(1.);
                fit.fits.set(fits);
                if !fits {
                    fit.high.set(Some(needs));
                    window.defer(cx, move |_, cx| {
                        view.update(cx, |_, cx| cx.notify()).ok();
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0()
    }
}

impl Reading {
    /// Takes up the question `number`, whose keys can be in `parts` places; whether it is another than before, which
    /// starts unread at its head.
    pub fn begins(&mut self, number: u64, parts: usize, cx: &mut App) -> bool {
        let another = self.of != number;
        if another {
            *self = Self {
                of: number,
                parts: (0..parts).map(|_| cx.focus_handle()).collect(),
                ..Self::default()
            };
        }
        another
    }

    /// What a yes wants of Details as the window stands now. A text that moves from beside the card onto it, or back,
    /// is to be read where it stands now: what was read of the card before was another card.
    pub fn wants(&mut self, beside: Beside) {
        if self.beside != beside {
            *self = Self {
                of: self.of,
                beside,
                parts: std::mem::take(&mut self.parts),
                ..Self::default()
            };
        }
    }

    /// The keys under the question get the focus, the first of them.
    pub fn to_keys(&self, window: &mut Window, cx: &mut App) {
        if let Some(keys) = self.parts.first() {
            keys.focus(window, cx);
            window.focus_next(cx);
        }
    }

    /// Whether the end of the card was in view, its keys under the question, and what stands beside it as far as a yes
    /// covers it: until then only a no is taken — no yes to what was not shown.
    pub fn done(&self) -> bool {
        self.card_read() && self.beside_done()
    }

    /// Whether the end of the card was in view, with all of a change on it.
    fn card_read(&self) -> bool {
        self.change.fits.get() && self.card.read()
    }

    fn beside_done(&self) -> bool {
        match self.beside {
            Beside::Nothing => true,
            Beside::Shown => self.drawn.get(),
            Beside::Read => self.drawn.get() && self.whole.read(),
        }
    }

    /// Scrolls the card, and once that goes no further what stands beside it; whether anything moved.
    pub fn scroll(&self, way: Way, scale: f32) -> bool {
        self.card.by(way, scale) || self.beside == Beside::Read && self.whole.by(way, scale)
    }

    /// A yes came too soon: a page on, and the card says why nothing happened.
    pub fn call(&mut self, scale: f32) {
        self.called = true;
        self.scroll(Way::PageDown, scale);
    }

    /// Where the card stands: the top and the bottom of what is in view, and how high all of it is.
    #[cfg(test)]
    pub fn stands(&self) -> (Pixels, Pixels, Pixels) {
        let scroll = &self.card.scroll;
        let (top, high) = (-scroll.offset().y, scroll.bounds().size.height);
        (top, top + high, high + scroll.max_offset().y)
    }

    /// Marks Details as drawn, from where it is painted.
    pub fn drawn(&self) -> Rc<Cell<bool>> {
        Rc::clone(&self.drawn)
    }
}

/// What a card is drawn with.
pub struct Look<'a> {
    pub view: WeakEntity<GlutWindow>,
    /// What of its question stands on the card for want of room beside it, with the rows of a change.
    pub held: Option<(&'a Details, Arc<[DiffRow]>)>,
    /// How far it was read.
    pub reading: &'a Reading,
    /// The card's own focus: from it ⇥ goes to its first field or key.
    pub focus: &'a FocusHandle,
    /// The page's width, px in words of the look's own size, and whether its keys must be short.
    pub room: f32,
    pub narrow: bool,
    pub palette: Palette,
    /// The theme's monospaced family: a command reads as the terminal shows it.
    pub mono: SharedString,
}

/// What stands on a card, from its head down.
pub struct Sheet {
    pub title: String,
    /// What a screen reader hears after the title, the moment the card comes up.
    pub said: String,
    pub body: Vec<AnyElement>,
    pub keys: Vec<AnyElement>,
    /// Which of the keyboard's keys answer it, and what stands there until it was read to its end.
    pub hint: String,
    pub unread: &'static str,
    /// Why what was filled in was not sent.
    pub fault: Option<String>,
}

impl Look<'_> {
    /// `key`, pressing `press` where it is clicked.
    pub fn key(&self, key: Key, press: Press) -> AnyElement {
        let view = self.view.clone();
        key.on_click(move |event, window, cx| {
            let typed = event.is_keyboard();
            view.update(cx, |view, cx| {
                view.clicked(press.clone(), typed, window, cx)
            })
            .ok();
        })
        .into_any_element()
    }

    /// `line` in small letters, quiet where it is Glut's aside.
    pub fn small(&self, id: &'static str, line: String, quiet: bool) -> AnyElement {
        div()
            .text_xs()
            .when(quiet, |small| small.text_color(self.palette.card_quiet))
            .child(words(id, line))
            .into_any_element()
    }

    /// `line` as a command or a path is written.
    pub fn code(&self, id: &'static str, line: String) -> AnyElement {
        div()
            .text_sm()
            .font_family(self.mono.clone())
            .font_weight(FontWeight::BOLD)
            .child(words(id, line))
            .into_any_element()
    }

    /// `held`, the part `at` of the card: it comes into view as ⇥ goes into it.
    pub fn part(&self, at: usize, held: impl IntoElement) -> AnyElement {
        let Some(focus) = self.reading.parts.get(at).cloned() else {
            return held.into_any_element();
        };
        let (view, card) = (self.view.clone(), Rc::clone(&self.reading.card));
        let (keys, followed) = (focus.clone(), Rc::clone(&self.reading.followed));
        let follow = canvas(
            move |part, window, cx| {
                // A press of the mouse is where it wants to be: nothing moves away under it.
                if !keys.contains_focused(window, cx) || !window.last_input_was_keyboard() {
                    if followed.get() == Some(at) {
                        followed.set(None);
                    }
                    return;
                }
                if followed.replace(Some(at)) == Some(at) {
                    return;
                }
                let (seen, now) = (card.scroll.bounds(), card.scroll.offset());
                let top = part.top() - grown_px(LABEL_ROOM, window);
                let to = if top < seen.top() || part.size.height > seen.size.height {
                    now.y + seen.top() - top
                } else if part.bottom() > seen.bottom() {
                    now.y - (part.bottom() - seen.bottom())
                } else {
                    return;
                };
                card.leap(to);
                // After this frame: a change told while it is drawn would be lost.
                cx.defer(move |cx| {
                    view.update(cx, |_, cx| cx.notify()).ok();
                });
            },
            |_, (), _, _| {},
        );
        div()
            .relative()
            .debug_selector(move || {
                at.checked_sub(1)
                    .map_or_else(|| "ask-keys".into(), |field| format!("form-field-{field}"))
            })
            .track_focus(&focus)
            .child(held)
            .child(follow.absolute().inset_0())
            .into_any_element()
    }

    /// The card with `sheet` on it.
    pub fn card(&self, sheet: Sheet) -> AnyElement {
        let p = &self.palette;
        let pressing = self.view.clone();
        let typing = self.view.clone();
        let said = format!("{}. {}", sheet.title, sheet.said);
        if !matches!(self.held, Some((Details::Change { .. }, _))) {
            self.reading.change.fits.set(true);
        }
        let (hint, ink) = match sheet.fault {
            Some(fault) => (fault, p.danger),
            None if self.reading.done() => (sheet.hint, p.card_quiet),
            None => {
                let unread = if self.reading.card_read() {
                    t().details_scroll
                } else {
                    sheet.unread
                };
                let ink = if self.reading.called {
                    p.card_ink
                } else {
                    p.card_quiet
                };
                (unread.to_owned(), ink)
            }
        };
        let scroll = &self.reading.card.scroll;
        let keys = h_flex()
            .flex_wrap()
            .gap(grown(CARD_GAP))
            .children(sheet.keys);
        // Its own name for every question: what had the keys on one card has them on no other.
        v_flex()
            .id(("ask-card", self.reading.of))
            .debug_selector(|| "ask-card".into())
            .track_focus(self.focus)
            .gap(grown(CARD_GAP))
            .p(grown(CARD_PAD))
            .rounded(px(schimmer::parts::CARD_CORNER))
            .bg(p.card)
            .border_1()
            .border_color(p.accent.opacity(0.5))
            .text_color(p.card_ink)
            // Where a press began decides whether its click counts: only on the card, after it settled, in a window
            // already in front (the click that brings it forward answers nothing).
            .capture_any_mouse_down(move |event, window, cx| {
                let counts = !event.first_mouse && window.is_window_active();
                pressing.update(cx, |view, _| view.press_began(counts)).ok();
            })
            // After whatever has the keys in it: an open menu takes Escape for itself.
            .on_key_down(move |event, window, cx| {
                typing
                    .update(cx, |view, cx| view.key_on_card(event, window, cx))
                    .ok();
            })
            // What else the page holds gives way before this does.
            .min_h(grown(LEAST_CARD))
            .child(
                // All of it scrolls where the window is too low, its keys at the end: seeing them is having seen it.
                v_flex()
                    .relative()
                    .min_h(px(LEAST_VIEW))
                    // The bar stands in the card's own edge, beside what it scrolls.
                    .mr(grown(-BAR_ROOM))
                    .child(
                        v_flex()
                            .id("ask-question")
                            .debug_selector(|| "ask-question".into())
                            .min_h(px(LEAST_VIEW))
                            .overflow_y_scroll()
                            .track_scroll(scroll)
                            .pr(grown(BAR_ROOM))
                            .gap(grown(CARD_GAP))
                            .child(self.reading.card.measure(self.view.clone()))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(words("ask-title", sheet.title)),
                            )
                            .children(sheet.body)
                            .child(self.part(0, keys)),
                    )
                    .child(self.bar("ask-bar", scroll)),
            )
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(ink)
                    .child(words("ask-hint", hint)),
            )
            // Said the moment it comes up: whoever does not see the card would not know that Glut waits.
            .child(
                LiveRegion::new("ask-said", said)
                    .assertive()
                    .absolute()
                    .size_0()
                    .overflow_hidden(),
            )
            .into_any_element()
    }

    /// The bar beside what `scroll` scrolls, in the room round it: it shows that there is more.
    fn bar(&self, id: &'static str, scroll: &ScrollHandle) -> Scrollbar {
        bar(id, scroll, self.palette.card_ink)
    }

    /// The change or the text the question is about, on the card: all of a text, a change as high as it is.
    fn held(&self) -> Option<AnyElement> {
        let fit = &self.reading.change;
        let Some((Details::Change { title, .. }, rows)) = &self.held else {
            return self.held_text();
        };
        let Some(last) = rows.len().checked_sub(1) else {
            fit.fits.set(true);
            return None;
        };
        let under = Rc::clone(fit);
        let change = change(
            self.reading.of,
            title.clone(),
            Arc::clone(rows),
            self.view.clone(),
        )
        .insert(last, move |_, _| under.ends().into_any_element());
        let high = fit.high.get();
        let shown = div()
            .relative()
            .map(|change| match high {
                Some(high) => change.h(high),
                None => change.h(grown(about_high(rows))),
            })
            .child(fit.begins())
            .child(change)
            .child(fit.settles(self.view.clone()));
        Some(self.well(shown.into_any_element()))
    }

    /// The text the question is about, on the card.
    fn held_text(&self) -> Option<AnyElement> {
        let (details, _) = self.held.as_ref()?;
        let shown = match details {
            Details::Change { .. } => return None,
            Details::Plan(plan) => plan_rows(plan, self.palette.card_ink, &self.mono),
            Details::Whole { text, .. } => whole(text, self.palette.card_ink, &self.mono),
        };
        Some(self.well(shown))
    }

    /// What a card holds beside its words.
    fn well(&self, shown: AnyElement) -> AnyElement {
        div()
            .debug_selector(|| "ask-held".into())
            .w_full()
            .p(grown(CARD_GAP))
            .rounded(grown(CARD_GAP))
            .bg(self.palette.card_ink.opacity(HELD_GROUND))
            .child(shown)
            .into_any_element()
    }
}

/// The bar beside what `scroll` scrolls, as long as there is more than is in view.
fn bar(id: &'static str, scroll: &ScrollHandle, ink: Hsla) -> Scrollbar {
    Scrollbar::vertical(scroll)
        .id(id)
        .mode(ScrollbarMode::Always)
        .styles(move |styles| {
            styles
                .track(|track| track.bg(transparent_black()).width(px(BAR)))
                .thumb(|thumb| {
                    thumb
                        .bg(ink.opacity(BAR_INK))
                        .width(px(BAR))
                        .inset(px(0.))
                        .radius(px(BAR / 2.))
                })
        })
}

/// `size` of the look's own as large as the words round it are now.
fn grown_px(size: f32, window: &Window) -> Pixels {
    grown(size).to_pixels(window.rem_size())
}

/// Whether a card shows only the head and the tail of `about`.
pub fn cut_short(about: &str) -> bool {
    text::wrap(&text::revealed_lines(about), TARGET_WIDTH).len() > TARGET_ROWS
}

/// The card of a question of the gate.
pub fn gate(open: &GateAsk, look: &Look<'_>) -> AnyElement {
    let request = &open.request;
    let name = |name: &str| ask::one_line(name, NAME_CHARS);
    let tool = name(&asked(&request.tool, &request.target, t()));
    let title = match (&request.plugin, &request.from) {
        (Some(plugin), _) => tr!(plugin_asks_tool, name = name(plugin), tool = tool),
        (None, Some(from)) => tr!(agent_asks_tool, name = name(from), tool = tool),
        (None, None) => tr!(glut_asks_tool, tool = tool),
    };
    // What the sandbox does not hold, or not all of, is read to its last word before it may run.
    let whole = request.keychain || request.unsandboxed;
    let about = open.about();
    let target = if whole {
        text::revealed_lines(&about)
    } else {
        ask::rows(&about, TARGET_WIDTH, TARGET_ROWS).join("\n")
    };
    let mut body = Vec::new();
    if request.unsandboxed {
        body.push(warning(
            NoticeTone::Danger,
            t().ask_bare,
            t().ask_bare_about,
        ));
    }
    if request.keychain {
        body.push(warning(
            NoticeTone::Warning,
            t().ask_keys_open,
            t().ask_keys_open_about,
        ));
    }
    body.push(look.code("ask-target", target.clone()));
    if let Some(note) = &request.note {
        let said = tr!(ask_judged, note = ask::one_line(note, NOTE_CHARS));
        body.push(look.small("ask-under", said, true));
    }
    if let Some(why) = &open.why {
        body.push(look.small("ask-why", tr!(ask_why, reason = why), true));
    }
    if let Some(beside) = beside(open, look.held.is_some()) {
        body.push(look.small("ask-beside", beside, false));
    }
    body.extend(look.held());
    let (scopes, in_full) = scope_keys(open, look);
    if !in_full.is_empty() {
        body.push(
            div()
                .text_xs()
                .font_family(look.mono.clone())
                .child(words("ask-scopes", in_full.join("\n")))
                .into_any_element(),
        );
    }
    // The line under the keys says that it is for once.
    let once = if look.narrow {
        t().allow_short.to_owned()
    } else {
        text::sentence(tr!(allow_once))
    };
    let once = look.key(
        Key::new("ask-once", once).primary(),
        Press::Gate(Answer::Allow),
    );
    let refuse = look.key(
        Key::new("ask-refuse", text::sentence(tr!(refuse))).grave(),
        Press::Gate(Answer::Deny),
    );
    let hint = keys_hint(scopes.len(), request.plugin.is_some());
    let mut keys = vec![
        div()
            .debug_selector(|| "ask-once".into())
            .child(once)
            .into_any_element(),
    ];
    keys.extend(scopes);
    keys.push(refuse);
    look.card(Sheet {
        title,
        said: target,
        body,
        keys,
        hint,
        unread: t().ask_scroll,
        fault: None,
    })
}

/// The plan's card: carried out in one of the modes the run may go on in, or back to the model with what the owner
/// writes in `note`. The plan itself stands in Details.
pub fn plan(open: &GateAsk, note: Option<&Entity<InputState>>, look: &Look<'_>) -> AnyElement {
    let texts = t();
    let modes: Vec<String> = open
        .request
        .scopes
        .iter()
        .take(MOST_SCOPES)
        .map(|mode| {
            let label = session::mode_label_of(mode);
            if open.bare_auto && mode == AUTO {
                tr!(plan_no_sandbox, mode = label)
            } else {
                label
            }
        })
        .collect();
    let mut body = Vec::new();
    if let Some(held) = look.held() {
        body.push(held);
    } else if open.details.is_some() {
        body.push(look.small("plan-beside", texts.plan_in_details.to_owned(), false));
    } else {
        // Its event did not carry all of it, or two of the turn's begin alike: what the question itself holds.
        let head = ask::rows(&open.request.target, TARGET_WIDTH, TARGET_ROWS);
        body.push(look.code("plan-head", head.join("\n")));
        body.push(look.small("plan-beside", tr!(plan_head_only).to_owned(), true));
    }
    if let Some(note) = note {
        body.push(look.part(1, TextField::new(note).name(texts.plan_note)));
    }
    let mut keys = Vec::new();
    match modes.split_first() {
        Some((first, others)) => {
            let label = fill(texts.plan_build, &[("mode", first)]);
            let key = Key::new("plan-build", label).primary();
            let key = look.key(key, Press::Gate(Answer::Allow));
            keys.push(
                div()
                    .debug_selector(|| "plan-build".into())
                    .child(key)
                    .into_any_element(),
            );
            for (at, mode) in others.iter().enumerate() {
                let label = format!("{} · {mode}", at + 2);
                keys.push(look.key(
                    Key::new(("plan-mode", at), label),
                    Press::Gate(Answer::AllowWithin(at as u8 + 1)),
                ));
            }
        }
        None => keys.push(look.key(
            Key::new("plan-build", text::sentence(tr!(plan_approve))).primary(),
            Press::Gate(Answer::Allow),
        )),
    }
    let others = match modes.len() {
        0..=2 => "2".to_owned(),
        many => format!("2–{many}"),
    };
    let hint = fill(texts.plan_keys, &[("keys", &others)]);
    keys.push(look.key(
        Key::new("plan-back", texts.plan_back).grave(),
        Press::SendBack,
    ));
    look.card(Sheet {
        title: tr!(plan_asking_title).to_owned(),
        said: String::new(),
        body,
        keys,
        hint,
        unread: texts.ask_scroll,
        fault: None,
    })
}

fn warning(tone: NoticeTone, title: &'static str, about: &'static str) -> AnyElement {
    Notice::new(("ask-warning", tone as usize), tone, title)
        .text(about)
        .into_any_element()
}

/// The keys of the scopes offered, and those of them too long for a key, whole.
fn scope_keys(open: &GateAsk, look: &Look<'_>) -> (Vec<AnyElement>, Vec<String>) {
    let request = &open.request;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a page is some hundred cells wide, and never less than none"
    )]
    let most = ((look.room - BESIDE_SCOPE) / SCOPE_CELL).max(0.) as usize;
    let most = most.clamp(LEAST_SCOPE_CHARS, SCOPE_CHARS);
    let mut in_full = Vec::new();
    let mut keys = Vec::new();
    for (at, scope) in request.scopes.iter().take(MOST_SCOPES).enumerate() {
        let scope = text::revealed(&scope.replace(['\n', '\r', '\t'], " "));
        if text::text_width(&scope) > most {
            let rows = ask::rows(&scope, TARGET_WIDTH, SCOPE_ROWS).join("\n");
            in_full.push(format!("{} · {rows}", at + 1));
        }
        // Its end stays: ` *` there is how far it goes.
        let scope = text::cut_middle(&scope, most);
        // The line under the keys says how long it holds.
        let label = if look.narrow {
            scope
        } else if request.plugin.is_some() {
            tr!(allow_scope_plugin, scope = scope)
        } else {
            tr!(allow_scope, scope = scope)
        };
        let label = format!("{} · {label}", at + 1);
        keys.push(look.key(
            Key::new(("ask-scope", at), label),
            Press::Gate(Answer::AllowWithin(at as u8)),
        ));
    }
    (keys, in_full)
}

/// Which keys answer a question with `scopes` scopes; a plugin's hold from now on.
fn keys_hint(scopes: usize, plugin: bool) -> String {
    let with_scopes = if plugin {
        t().ask_keys_plugin
    } else {
        t().ask_keys_scopes
    };
    match scopes {
        0 => t().ask_keys.to_owned(),
        1 => fill(with_scopes, &[("keys", &"1")]),
        many => fill(with_scopes, &[("keys", &format!("1–{many}"))]),
    }
}

/// What the card says of the change or the text it is about: that it stands in Details, how large a change is, or that
/// an edit's cannot be shown. `held`: it stands on the card.
fn beside(open: &GateAsk, held: bool) -> Option<String> {
    match &open.details {
        Some(Details::Change { files, .. }) => {
            let (added, removed) = files
                .iter()
                .map(|file| file.counts())
                .fold((0, 0), |sum, file| (sum.0 + file.0, sum.1 + file.1));
            let says = if held {
                t().change_here
            } else {
                t().in_details_change
            };
            Some(fill(says, &[("added", &added), ("removed", &removed)]))
        }
        Some(Details::Whole { .. } | Details::Plan(_)) => {
            (!held).then(|| t().in_details.to_owned())
        }
        None => {
            let changes = matches!(open.request.tool.as_str(), "edit_file" | "write_file")
                || open.is_rename();
            changes.then(|| t().no_preview.to_owned())
        }
    }
}

/// The card of another agent's message that waits for the owner: whose it is, all it says, and why it did not go on by
/// itself. Let in, a turn begins on it.
pub fn waits(waits: &Waits, look: &Look<'_>) -> AnyElement {
    let texts = t();
    let letter = &waits.letter;
    // Read whole before it is let in, with what draws as nothing named: another model wrote it.
    let text = text::revealed_lines(&letter.text);
    let said = div()
        .w_full()
        .p(grown(CARD_GAP))
        .rounded(grown(CARD_GAP))
        .bg(look.palette.card_ink.opacity(HELD_GROUND))
        .text_sm()
        .child(words("letter-text", text.clone()));
    look.card(Sheet {
        title: fill(
            texts.letter_title,
            &[("name", &ask::one_line(&letter.from, NAME_CHARS))],
        ),
        said: text,
        body: vec![
            said.into_any_element(),
            look.small("letter-why", waits.why.clone(), true),
        ],
        keys: vec![
            look.key(
                Key::new("letter-in", texts.letter_in).primary(),
                Press::LetIn(true),
            ),
            div()
                .debug_selector(|| "letter-drop".into())
                .child(look.key(
                    Key::new("letter-drop", texts.letter_drop).grave(),
                    Press::LetIn(false),
                ))
                .into_any_element(),
        ],
        hint: texts.letter_keys.to_owned(),
        unread: texts.ask_scroll,
        fault: None,
    })
}

/// The trust card: the project's own `.glut/` would add `offered` once trusted — the terminal's words for it —, and
/// the owner trusts it, opens it without, or goes back to the projects.
pub fn trust(project: &str, folder: &str, offered: &[String], look: &Look<'_>) -> AnyElement {
    let texts = t();
    let mono = |id: &'static str, line: String| {
        div()
            .text_xs()
            .font_family(look.mono.clone())
            .child(words(id, line))
            .into_any_element()
    };
    look.card(Sheet {
        title: fill(texts.trust_title, &[("project", &project)]),
        said: format!("{} {}", texts.trust_about, offered.join("\n")),
        body: vec![
            mono("trust-folder", folder.to_owned()),
            look.small("trust-about", texts.trust_about.to_owned(), true),
            look.small("trust-adds", tr!(trust_cmd_adds).to_owned(), false),
            mono("trust-offered", offered.join("\n")),
        ],
        keys: vec![
            look.key(
                Key::new("trust-yes", texts.trust_yes).primary(),
                Press::Trust(true),
            ),
            look.key(Key::new("trust-no", texts.trust_no), Press::Trust(false)),
            look.key(
                Key::new("trust-back", texts.projects_key).quiet(),
                Press::Projects,
            ),
        ],
        hint: texts.trust_keys.to_owned(),
        unread: texts.ask_scroll,
        fault: None,
    })
}

/// What a yes to `open` wants of Details, where it stands beside the card.
pub fn wanted_beside(open: &Open) -> Beside {
    match open.details() {
        None => Beside::Nothing,
        Some(Details::Change { .. }) => Beside::Shown,
        Some(Details::Plan(_) | Details::Whole { .. }) => Beside::Read,
    }
}

/// How high `rows` are on the card, about, px in words of the look's own size.
fn about_high(rows: &[DiffRow]) -> f32 {
    let high = rows.iter().map(|row| match row {
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        DiffRow::Line(line) => {
            let lines = text::text_width(&line.text).div_ceil(CHANGE_CELLS).max(1);
            lines as f32 * CHANGE_ROW
        }
        DiffRow::File(_) => CHANGE_FILE,
        DiffRow::Note(_) | DiffRow::Fold(_) => CHANGE_NOTE,
    });
    high.sum()
}

/// The change of question `number` as `rows`, made by [`crate::diffs::rows`]; `view` hears where the owner unfolds a
/// gap. Its long lines are broken: no end of one lies unseen past the edge.
fn change(
    number: u64,
    title: String,
    rows: Arc<[DiffRow]>,
    view: WeakEntity<GlutWindow>,
) -> DiffView {
    DiffView::new(("ask-diff", number), title, rows)
        .wraps(true)
        .words(diffs::words())
        .on_unfold(move |gap, way, _, cx| {
            view.update(cx, |view, cx| view.unfold(number, gap, way, cx))
                .ok();
        })
}

/// The plan as the model wrote it, every character of it: a yes covers what a drawn Markdown leaves out.
fn plan_rows(plan: &str, ink: Hsla, mono: &SharedString) -> AnyElement {
    let quiet = ink.opacity(MARK_INK);
    let rows = source::rows(plan);
    let rows = rows.into_iter().enumerate().map(|(at, row)| {
        let looks = row.looks.into_iter().map(|(range, look)| {
            let style = HighlightStyle {
                fade_out: look.mark.then_some(1. - MARK_INK),
                font_weight: look.strong.then_some(FontWeight::BOLD),
                background_color: look.code.then(|| ink.opacity(CODE_GROUND)),
                ..HighlightStyle::default()
            };
            (range, style)
        });
        let heard = format!("{}{}", row.mark, row.words);
        let said = StyledText::new(row.words).with_highlights(looks);
        let line = h_flex()
            .id(("plan-row", at))
            .role(Role::Label)
            .aria_label(heard)
            .w_full()
            .items_start()
            .when(row.indent > 0, |line| {
                let deep = rems(row.indent as f32 * INDENT);
                line.child(div().flex_none().w(deep).max_w(relative(MOST_BESIDE)))
            });
        // A long number wraps too: where the card is narrow, the words beside it still have a third of the line.
        let mark = |mark: String| div().flex_none().max_w(relative(MOST_BESIDE)).child(mark);
        match row.kind {
            Kind::Blank => line.h(rems(BLANK_LINE)),
            Kind::Code => line
                .text_xs()
                .font_family(mono.clone())
                .bg(ink.opacity(CODE_GROUND))
                .child(div().flex_1().min_w_0().child(said)),
            Kind::Table => line
                .text_xs()
                .font_family(mono.clone())
                .child(div().flex_1().min_w_0().child(said)),
            Kind::Head => line
                .pt(rems(BLANK_LINE / 2.))
                .font_weight(FontWeight::BOLD)
                .child(mark(row.mark).text_color(quiet))
                .child(div().flex_1().min_w_0().child(said)),
            Kind::Item | Kind::Words => line.child(mark(row.mark)).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .debug_selector(move || format!("plan-words-{at}"))
                    .child(said),
            ),
        }
    });
    v_flex()
        .w_full()
        .text_sm()
        .text_color(ink)
        .gap(grown(2.))
        .children(rows)
        .into_any_element()
}

fn whole(text: &str, ink: Hsla, mono: &SharedString) -> AnyElement {
    div()
        .w_full()
        .text_sm()
        .font_family(mono.clone())
        .text_color(ink)
        .child(words("ask-text", text.to_owned()))
        .into_any_element()
}

/// What the Details slab shows of question `number`; `rows` are its change's. What it holds of a text scrolls with the
/// card's keys too, and counts as read once its end was in view.
pub fn details(
    number: u64,
    details: &Details,
    rows: Arc<[DiffRow]>,
    view: WeakEntity<GlutWindow>,
    reading: &Reading,
    p: &Palette,
    mono: &SharedString,
) -> AnyElement {
    let paged = |text: AnyElement| {
        let scroll = &reading.whole.scroll;
        div()
            .relative()
            .size_full()
            .child(
                div()
                    .id(("ask-whole", number))
                    .debug_selector(|| "ask-whole".into())
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .pr(px(2. * BAR))
                    .child(reading.whole.measure(view.clone()))
                    .child(text),
            )
            .child(bar("ask-whole-bar", scroll, p.ink))
            .into_any_element()
    };
    let (title, shown) = match details {
        Details::Change { title, .. } => {
            let change = change(number, title.clone(), rows, view.clone());
            (title.clone(), change.into_any_element())
        }
        Details::Plan(plan) => (
            tr!(plan_title).to_owned(),
            paged(plan_rows(plan, p.ink, mono)),
        ),
        Details::Whole { title, text } => (title.clone(), paged(whole(text, p.ink, mono))),
    };
    let drawn = reading.drawn();
    let seen = canvas(|_, _, _| {}, move |_, (), _, _| drawn.set(true));
    v_flex()
        .relative()
        .size_full()
        .gap(grown(CARD_GAP))
        .p(px(SLAB_PAD))
        .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(title))
        .child(div().flex_1().min_h_0().child(shown))
        .child(seen.absolute().inset_0())
        .into_any_element()
}
