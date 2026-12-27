//! The search in the conversation (⌘F), as the terminal's ⌃F: it begins at the newest place, ⏎ and ↑ go on to older
//! ones, ⇧⏎ and ↓ back to newer ones, round and round. A place that lies folded away is unfolded, and folded again once
//! the owner goes on; what is open as the search is closed stays open.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName;
use gpui_kit::component::h_flex;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::*;
use schimmer::parts::{ChatPlace, Key, SearchField, grown, words};
use schimmer::shell::Palette;

use super::{GlutWindow, PageKind, Stage, talk_of};
use crate::find::{Found, Marked, Place, Sought};
use crate::look;
use crate::plain::Plains;
use crate::steps::{BAR_ROOM, Outline, READING_WIDTH};
use crate::texts::{fill, t};

/// How long the conversation is not gone through again at least, and how many times as long as that took.
const LOOK: Duration = Duration::from_millis(400);
const LOOK_SHARE: u32 = 20;
/// The room between the search's parts, and the least for how many places there are, px.
const GAP: f32 = 6.;
const COUNT_ROOM: f32 = 64.;
/// The least room for the bar and some lines of the conversation under it, px.
const LEAST_HISTORY: f32 = 120.;

/// A search's bar: its field, how many places there are, and the keys that go from one to the next and end it.
pub(super) struct Bar<'a> {
    /// What its parts are called for the window: each search has its own.
    pub(super) name: &'static str,
    pub(super) field: &'a Entity<InputState>,
    pub(super) title: &'static str,
    /// The place and how many there are, as it is shown, and the least room for it, px.
    pub(super) count: String,
    pub(super) room: f32,
    /// The same as a screen reader says it.
    pub(super) says: String,
    pub(super) none: bool,
}

impl Bar<'_> {
    /// The bar, whose keys go `up` and `down` and `close` it.
    pub(super) fn draw(
        self,
        up: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        down: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Div {
        let (texts, name) = (t(), self.name);
        let id = |part: &str| SharedString::from(format!("{name}-{part}"));
        let key = |part, icon, says| Key::icon_only(id(part), icon, says).quiet().small();
        h_flex()
            .debug_selector(move || name.to_owned())
            .w_full()
            .gap(grown(GAP))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(SearchField::new(self.field, self.title)),
            )
            .child(
                div()
                    .flex_none()
                    .min_w(grown(self.room))
                    .text_sm()
                    .text_right()
                    .text_color(Palette::of(cx).quiet)
                    .child(words(id("count"), self.count)),
            )
            .child(
                key("older", IconName::ChevronUp, texts.find_older)
                    .disabled(self.none)
                    .on_click(up),
            )
            .child(
                key("newer", IconName::ChevronDown, texts.find_newer)
                    .disabled(self.none)
                    .on_click(down),
            )
            .child(key("close", IconName::Close, texts.find_close).on_click(close))
            .child(
                LiveRegion::new(id("said"), self.says)
                    .absolute()
                    .size_0()
                    .overflow_hidden(),
            )
    }
}

/// The search under way.
pub(super) struct Finding {
    /// The session it looks through.
    session: String,
    field: Entity<InputState>,
    sought: Option<Sought>,
    pub(super) found: Found,
    plains: Plains,
    /// The place the owner is at, counted from the top.
    pub(super) at: usize,
    /// The rows it unfolded for that place, and whether each is open by itself.
    opened: Vec<(SharedString, bool)>,
    /// The place is yet to be brought into sight.
    pub(super) jumps: Rc<Cell<bool>>,
    /// Where the owner was reading before it led them away: back there, where nothing is found.
    read: Option<ChatPlace>,
    /// When the conversation is to be gone through again, for it goes on meanwhile.
    due: Instant,
    /// Wakes the window then.
    again: Option<Task<()>>,
    /// What the sessions' search found the session by: it is in it, also where the conversation does not show it.
    by: Option<Sought>,
    _typed: Subscription,
}

impl Finding {
    /// Where the owner writes what they look for.
    pub(super) fn field(&self) -> &Entity<InputState> {
        &self.field
    }

    pub(super) fn place(&self) -> Option<&Place> {
        self.found.places.get(self.at)
    }

    /// What the conversation is drawn with.
    pub(super) fn marked<'a>(&'a self, reader: &'a ChatPlace) -> Marked<'a> {
        Marked {
            found: &self.found,
            words: self
                .sought
                .as_ref()
                .map_or_else(SharedString::default, |sought| sought.words().into()),
            at: self.place(),
            jumps: &self.jumps,
            reader,
        }
    }

    /// What came of it, in words; nothing before anything is looked for.
    pub(super) fn says(&self) -> String {
        match self.found.places.len() {
            0 if self.sought.is_none() => String::new(),
            0 if self.sought == self.by => t().find_unseen.to_owned(),
            0 => t().find_none.to_owned(),
            count => fill(t().find_count, &[("at", &(self.at + 1)), ("count", &count)]),
        }
    }
}

impl GlutWindow {
    /// ⌘F: the search in the conversation — in the file beside it, where that has the keys —, its field ready to be
    /// written in.
    pub(crate) fn find(&mut self, cx: &mut Context<Self>) {
        if self.file_has_keys(cx) && !self.behind_dialog(cx) {
            return self.seek(cx);
        }
        self.find_words(None, cx);
    }

    /// The search for `words`, for the pictures of `glut-gui look`.
    #[cfg(feature = "shots")]
    pub(super) fn look_for(&mut self, words: &str, cx: &mut Context<Self>) {
        self.find_words(Some(words.to_owned()), cx);
    }

    /// Opens the search, for `words` where they are known already.
    fn find_words(&mut self, words: Option<String>, cx: &mut Context<Self>) {
        let talks = matches!(self.stage, Stage::Talking(_) | Stage::Reading(_));
        if self.behind_dialog(cx) || !talks {
            return;
        }
        self.turn_to(PageKind::Conversation, cx);
        self.in_window(cx, move |view, window, cx| {
            view.reader = None;
            let Some(session) = view.shown_session().map(|kept| kept.id.clone()) else {
                return;
            };
            if view
                .finding
                .as_ref()
                .is_none_or(|finding| finding.session != session)
            {
                let field = cx.new(|cx| InputState::new(window, cx).placeholder(t().find_title));
                let _typed = cx.subscribe(&field, |view: &mut Self, _, event: &InputEvent, cx| {
                    if let InputEvent::Change = event {
                        view.find_typed(cx);
                    }
                });
                view.finding = Some(Finding {
                    session,
                    field,
                    sought: None,
                    found: Found::default(),
                    plains: Plains::default(),
                    at: 0,
                    opened: Vec::new(),
                    jumps: Rc::default(),
                    read: None,
                    due: Instant::now(),
                    again: None,
                    by: None,
                    _typed,
                });
            }
            let Some(finding) = &mut view.finding else {
                return;
            };
            if let Some(words) = &words {
                finding.by = Sought::new(words);
            }
            view.left = None;
            finding.field.update(cx, |field, cx| {
                if let Some(words) = words {
                    field.set_value(words, window, cx);
                }
                let all = 0..field.value().len();
                field.set_selected_range(all, cx);
                field.focus_handle(cx).focus(window, cx);
            });
            view.find_typed(cx);
            cx.notify();
        });
    }

    /// Other words stand in the search's field: it begins anew at the newest place.
    fn find_typed(&mut self, cx: &mut Context<Self>) {
        let Some(finding) = &mut self.finding else {
            return;
        };
        let sought = Sought::new(&finding.field.read(cx).value());
        if sought == finding.sought {
            return;
        }
        let before = std::mem::replace(&mut finding.sought, sought);
        // Typed on, it stands only where the words before did: a long conversation is not gone through for each letter.
        let narrows =
            matches!((&finding.sought, &before), (Some(now), Some(before)) if now.narrows(before));
        self.look_through(narrows);
        if let Some(finding) = &mut self.finding {
            finding.at = finding.found.places.len().saturating_sub(1);
            let none = finding.found.places.is_empty();
            if let Some(read) = finding.read.take_if(|_| none) {
                self.history.place = read;
            }
        }
        self.stand_at_place();
        cx.notify();
    }

    /// Goes through the conversation for what is looked for — `narrows`: only through what held the words before. The
    /// owner stays at their place, however many came before or after it.
    fn look_through(&mut self, narrows: bool) {
        let Some(talk) = talk_of(&self.stage) else {
            return;
        };
        let Some(finding) = &mut self.finding else {
            return;
        };
        let began = Instant::now();
        let was = finding.place().cloned();
        let before = std::mem::take(&mut finding.found);
        if let Some(sought) = &finding.sought {
            let within = narrows.then_some(&before);
            let (path, plains) = (&finding.session, &mut finding.plains);
            finding.found = Found::in_talk(sought, talk, path, self.thinking, within, plains);
        }
        let same = |place: &Place| {
            was.as_ref()
                .is_some_and(|was| was.text == place.text && was.nth == place.nth)
        };
        let places = &finding.found.places;
        finding.at = places
            .iter()
            .position(same)
            .unwrap_or_else(|| finding.at.min(places.len().saturating_sub(1)));
        finding.due = Instant::now() + LOOK.max(began.elapsed() * LOOK_SHARE);
        finding.again = None;
    }

    /// The rows round the owner's place are unfolded, those round the last one folded again, and it is brought into
    /// sight.
    fn stand_at_place(&mut self) {
        let Some(finding) = &mut self.finding else {
            return;
        };
        let opens = finding
            .place()
            .map(|place| place.opens.clone())
            .unwrap_or_default();
        let turned = &mut self.turned;
        // A row is turned from how it stands by itself, or it is not.
        let turn = |turned: &mut std::collections::HashSet<SharedString>, id: &SharedString| {
            if !turned.remove(id) {
                turned.insert(id.clone());
            }
        };
        let mut opened = Vec::new();
        for row in std::mem::take(&mut finding.opened) {
            if opens.contains(&row) {
                opened.push(row);
            } else if turned.contains(&row.0) != row.1 {
                turn(turned, &row.0);
            }
        }
        for row in opens {
            if turned.contains(&row.0) == row.1 {
                turn(turned, &row.0);
                opened.push(row);
            }
        }
        finding.opened = opened;
        let said = finding.place().map(|place| place.said);
        finding.jumps.set(said.is_some());
        let entry = said.zip(talk_of(&self.stage)).and_then(|(said, talk)| {
            let outline = Outline::of(talk, self.thinking);
            outline.place_of(said)
        });
        let Some(entry) = entry else { return };
        if !self.history.shows(entry) && finding.read.is_none() {
            let there = std::mem::take(&mut self.history.place);
            finding.read = Some(there);
        }
        self.history.place.reach(entry);
    }

    /// ⌘G and ⇧⌘G, the bar's keys: on to the next `older` place, or to a newer one; opens the search where it is not.
    pub(crate) fn find_on(&mut self, older: bool, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) {
            return;
        }
        if self.file_has_keys(cx) {
            // From the top on: what is newest does not stand at a file's end.
            return self.seek_on(!older, cx);
        }
        if self.finding.is_none() {
            return self.find(cx);
        }
        self.turn_to(PageKind::Conversation, cx);
        self.look_through(false);
        let Some(finding) = &mut self.finding else {
            return;
        };
        let count = finding.found.places.len();
        if count > 0 {
            finding.at = (finding.at + if older { count - 1 } else { 1 }) % count;
        }
        self.stand_at_place();
        cx.notify();
    }

    /// The search closed: what it unfolded last stays, and the keys go back to the message.
    pub(super) fn close_find(&mut self, cx: &mut Context<Self>) {
        if let Some(finding) = self.finding.take() {
            self.left = finding
                .place()
                .and_then(|place| finding.found.left_at(place));
            self.keys_to_message(cx);
        }
    }

    /// The keys go to the message's field, where there is one.
    pub(super) fn keys_to_message(&mut self, cx: &mut Context<Self>) {
        self.in_window(cx, |view, window, cx| {
            let keys = if matches!(view.stage, Stage::Talking(_)) {
                view.input.focus_handle(cx)
            } else {
                view.focus.clone()
            };
            keys.focus(window, cx);
        });
        cx.notify();
    }

    /// A key in the sessions' search, and whether it was one of the list's under it. Escape empties the field, and
    /// leaves an empty one.
    pub(super) fn key_of_sessions(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if key.modifiers.modified()
            || self.behind_dialog(cx)
            || !self.panel.read(cx).searches(window, cx)
        {
            return false;
        }
        if key.key == "enter" && self.enter.held {
            return true;
        }
        let took = self
            .panel
            .update(cx, |panel, cx| panel.key_of_search(key, window, cx));
        if !took && key.key == "escape" {
            self.panel_done(cx);
            self.keys_to_message(cx);
            return true;
        }
        took
    }

    /// ⇧⌘F: the search through every session, in their panel.
    pub(crate) fn find_sessions(&mut self, cx: &mut Context<Self>) {
        if !self.behind_dialog(cx) {
            self.show_sessions(cx);
            cx.notify();
        }
    }

    /// Where a question's card leaves the search's bar no room, it has that, and the keys: the search waits.
    pub(super) fn find_waits(&self, cx: &App) -> bool {
        let close = self.low || self.history_height < LEAST_HISTORY * look::reading_scale(cx);
        close && matches!(&self.stage, Stage::Talking(live) if !live.asks.is_empty())
    }

    /// Whether the keys are in the search's field.
    pub(super) fn finds(&self, window: &Window, cx: &App) -> bool {
        let field = self.finding.as_ref().map(|finding| &finding.field);
        field.is_some_and(|field| field.focus_handle(cx).is_focused(window))
    }

    /// A key while the conversation is searched, and whether it was the search's.
    pub(super) fn key_of_find(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.page != PageKind::Conversation || self.finding.is_none() || self.find_waits(cx) {
            return false;
        }
        let writes = self.finds(window, cx);
        let shift = key.modifiers == Modifiers::shift();
        if key.modifiers.modified() && !shift {
            return false;
        }
        match key.key.as_str() {
            // Where something else has the keys — a menu, a dialog, a card, what the field suggests —, it is that
            // one's.
            "escape" if !shift && (writes || self.keys_rest(window, cx)) => self.close_find(cx),
            // One held down since it opened the session, say, goes nowhere.
            "enter" if writes && self.enter.held => {}
            "enter" if writes => self.find_on(!shift, cx),
            way @ ("up" | "down") if writes && !shift => self.find_on(way == "up", cx),
            way @ ("pageup" | "pagedown") if writes && !shift => {
                let pages = if way == "pageup" { -1. } else { 1. };
                self.history.scroll_pages(pages, window, cx);
            }
            _ => return false,
        }
        true
    }

    /// Whether the keys are the message's or no one's, and nothing lies over it that would hear Escape.
    pub(super) fn keys_rest(&self, window: &Window, cx: &App) -> bool {
        let writes = [&self.input, &self.resting]
            .into_iter()
            .any(|field| field.focus_handle(cx).is_focused(window));
        !self.behind_dialog(cx)
            && (writes && self.suggestions(cx).1.is_empty() || self.focus.is_focused(window))
    }

    /// Escape that nothing which has the keys wanted — a row of the conversation, a key of the search's bar —: it
    /// closes the search. Says whether it did.
    pub(super) fn escape_left(&mut self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        let closes = key.key == "escape"
            && !key.modifiers.modified()
            && self.page == PageKind::Conversation
            && self.finding.is_some()
            && !self.find_waits(cx)
            && !self.behind_dialog(cx);
        if closes {
            self.close_find(cx);
        }
        closes
    }

    /// Before the page is drawn: the search goes with its session, begins where a session was opened by what it holds,
    /// and goes on looking while the conversation goes on.
    pub(super) fn stand_find(&mut self, cx: &mut Context<Self>) {
        let session = self
            .shown_session()
            .map(|kept| kept.id.clone())
            .unwrap_or_default();
        self.history.of(&session);
        if self
            .finding
            .as_ref()
            .is_some_and(|finding| finding.session != session)
        {
            self.finding = None;
        }
        let talks = matches!(self.stage, Stage::Talking(_) | Stage::Reading(_));
        if talks
            && !self.behind_dialog(cx)
            && self.to_find.as_ref().is_some_and(|(of, _)| *of == session)
        {
            let words = self.to_find.take().map(|(_, words)| words);
            self.find_words(words, cx);
        }
        let Some(finding) = &mut self.finding else {
            return;
        };
        let left = finding.due.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.look_through(false);
        } else if finding.again.is_none() {
            finding.again = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(left).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            }));
        }
    }

    /// The search's bar over the conversation.
    pub(super) fn find_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let finding = self.finding.as_ref().filter(|_| !self.find_waits(cx))?;
        let texts = t();
        let none = finding.found.places.is_empty();
        let says = finding.says();
        // Where there is little room the field keeps it: the numbers alone say as much.
        let (count, room) = if self.tight {
            let count = finding.found.places.len();
            let at = if none { 0 } else { finding.at + 1 };
            let short = finding.sought.as_ref().map(|_| format!("{at}/{count}"));
            (short.unwrap_or_default(), 0.)
        } else {
            (says.clone(), COUNT_ROOM)
        };
        let bar = Bar {
            name: "find",
            field: &finding.field,
            title: texts.find_title,
            count,
            room,
            says,
            none,
        };
        let step = |older| cx.listener(move |view, _, _, cx| view.find_on(older, cx));
        let close = cx.listener(|view, _, _, cx| view.close_find(cx));
        let bar = bar
            .draw(step(true), step(false), close, cx)
            .max_w(grown(READING_WIDTH));
        // As wide as the conversation under it, whose scrollbar stands beside it.
        let bar = h_flex()
            .flex_none()
            .w_full()
            .justify_center()
            .pr(grown(BAR_ROOM))
            .child(bar);
        Some(bar.into_any_element())
    }
}
