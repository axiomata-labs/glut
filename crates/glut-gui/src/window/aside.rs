//! The side question (`/btw`): asked beside the work of the session in the window, about it or another one that runs,
//! and its answer in a card over the field.

use glut_app::btw::{Asking, State};
use glut_app::team;
use glut_app::{text, tr};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{Key, ScrollArea, Spinner, grown, words};
use schimmer::shell::Palette;

use super::send::SHOWN;
use super::{GlutWindow, PageKind, Stage};
use crate::live::Live;
use crate::live::aside::{About, Aside};
use crate::scroll::scrolled_by;
use crate::steps::{BAR_ROOM, ROW_GAP, ROW_PAD};
use crate::texts::{fill, t};

/// How high the answer stands at most before it scrolls, px — and in a low window.
const MOST_ANSWER: f32 = 240.;
const MOST_ANSWER_LOW: f32 = 110.;
/// The same where a key stands under it.
const MOST_ANSWER_LEFT: f32 = 48.;

/// How far the owner scrolled in the answer of a side question, by its number.
#[derive(Default)]
pub(super) struct Reading {
    of: Option<u64>,
    scroll: ScrollHandle,
}

impl GlutWindow {
    /// Before the page is drawn: another question's answer is read from its beginning.
    pub(super) fn stand_aside(&mut self) {
        let of = self.aside_in_sight().map(|aside| aside.id);
        if of.is_some() && of != self.aside.of {
            self.aside = Reading {
                of,
                scroll: ScrollHandle::new(),
            };
        }
    }

    /// `/btw [name] <question>`: asked beside what works, of the session the first word names, else of the one in the
    /// window. Alone it brings the last answer back.
    pub(super) fn btw(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let usage = || t().aside_usage.to_owned();
        let Some(asking) = Asking::read(rest) else {
            let shown = self.live().is_some_and(Live::show_aside);
            return if shown { Ok(()) } else { Err(usage()) };
        };
        let named = asking.to.as_deref().unwrap_or(&asking.whole);
        let named = self.with_team(cx, |_, agents, _| {
            let agent = &mut agents[team::resolve(agents, named, SHOWN)?];
            Some((agent.id(), (agent.shown(), agent.number())))
        });
        // Someone's name alone is no question.
        if asking.to.is_none() && named.is_some() {
            return Err(usage());
        }
        let (about, question) = match named {
            Some((session, (name, number))) => {
                let about = About {
                    session,
                    name,
                    number,
                };
                (Some(about), asking.question)
            }
            None => (None, asking.whole),
        };
        self.asks_aside(about, question)
    }

    /// Asks `question` of the session it is about, never of another one in its place.
    fn asks_aside(&mut self, about: Option<About>, question: String) -> Result<(), String> {
        let lent = match &about {
            Some(about) => self.still_open(about)?.lends(),
            None => match self.live() {
                Some(live) => live.lends(),
                None => return Err(t().aside_usage.to_owned()),
            },
        };
        if let Some(spent) = self.live().and_then(|live| live.budget_spent()) {
            return Err(spent);
        }
        let runtime = self.runtime.clone();
        let _inside = runtime.enter();
        if let Some(live) = self.live() {
            live.ask_aside(&lent, about, question);
        }
        Ok(())
    }

    /// The session a side question is about, or that it ended.
    fn still_open(&self, about: &About) -> Result<&Live, String> {
        self.each_live()
            .find(|live| live.seat.id == about.session)
            .ok_or_else(|| fill(t().behind_closed, &[("name", &text::clean(&about.name))]))
    }

    /// The card of the side question in sight: an open question of Glut's has the room first in a low window.
    fn aside_in_sight(&self) -> Option<&Aside> {
        let Stage::Talking(live) = &self.stage else {
            return None;
        };
        live.open_aside()
            .filter(|_| self.page == PageKind::Conversation && !(self.low && !live.asks.is_empty()))
    }

    /// Puts the card away; the keys go to the message.
    fn close_aside(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self.live() {
            live.close_aside();
        }
        self.keys_to_message(cx);
    }

    /// What was asked aside goes into the field as a message, to whom it was asked: the owner sends it.
    pub(super) fn aside_as_message(&mut self, cx: &mut Context<Self>) {
        let Some(aside) = self.aside_in_sight() else {
            return;
        };
        // Its number may be another one's by now.
        let gone = aside
            .about
            .as_ref()
            .and_then(|about| self.still_open(about).err());
        let message = match &aside.about {
            Some(about) => format!("/send {} {}", about.number, aside.question),
            None => aside.question.clone(),
        };
        if let Some(gone) = gone {
            return self.say(gone, text::Tone::Fault);
        }
        self.close_aside(cx);
        self.give_back(message, cx);
    }

    /// The same question once more.
    pub(super) fn aside_again(&mut self, cx: &mut Context<Self>) {
        let again = self
            .aside_in_sight()
            .map(|aside| (aside.about.clone(), aside.question.clone()));
        if let Some(Err(reason)) = again.map(|(about, question)| self.asks_aside(about, question)) {
            self.say(reason, text::Tone::Fault);
        }
        cx.notify();
    }

    /// Escape puts the card away before it stops anything; Page Up and Page Down scroll a long answer.
    pub(super) fn key_of_aside(
        &mut self,
        key: &Keystroke,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.aside_in_sight().is_none()
            || key.modifiers.modified()
            || !self.keys_rest(window, cx)
        {
            return false;
        }
        match key.key.as_str() {
            "escape" => self.close_aside(cx),
            way @ ("pageup" | "pagedown") if self.aside.scroll.max_offset().y > px(1.) => {
                scrolled_by(&self.aside.scroll, way);
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    /// The card over the field: what was asked, the answer as it comes, and what can be done where there is none.
    pub(super) fn aside_over(&self, live: &Live, cx: &mut Context<Self>) -> Option<AnyElement> {
        let aside = self.aside_in_sight()?;
        let (texts, palette) = (t(), Palette::of(cx));
        let drawing = self.drawing(live.busy(), cx.entity().downgrade(), cx);
        let title = match &aside.about {
            Some(about) => fill(texts.aside_title_of, &[("name", &text::clean(&about.name))]),
            None => texts.aside_title.to_owned(),
        };
        let id = SharedString::from("aside");
        let head = h_flex()
            .flex_none()
            .items_center()
            .gap(grown(ROW_GAP))
            .pl(grown(ROW_PAD))
            .pr(grown(ROW_GAP))
            .pt(grown(ROW_GAP / 2.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(palette.quiet)
                    .child(words("aside-title", title.clone())),
            )
            .when(!aside.answer.is_empty(), |head| {
                head.child(drawing.copy(&id, &aside.answer))
            })
            .child(
                Key::icon_only("aside-close", IconName::Close, texts.close)
                    .quiet()
                    .small()
                    .on_click(cx.listener(|view, _, _, cx| view.close_aside(cx))),
            );
        let answer = v_flex()
            .w_full()
            .gap(grown(ROW_GAP))
            .px(grown(ROW_PAD))
            .pb(grown(ROW_PAD))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(words("aside-question", text::clean(&aside.question))),
            )
            .when(!aside.answer.is_empty(), |card| {
                card.child(drawing.markdown("aside-answer".into(), &aside.answer))
            })
            .when(
                aside.state == State::Asking && aside.answer.is_empty(),
                |card| {
                    card.child(
                        h_flex()
                            .gap(grown(ROW_GAP))
                            .text_color(palette.quiet)
                            .child(Spinner::new("aside-sign", tr!(btw_waiting)))
                            .child(words("aside-waits", tr!(btw_waiting))),
                    )
                },
            );
        let left = self.aside_left(aside, &palette, cx);
        let most = match (self.low, &left) {
            (true, Some(_)) => MOST_ANSWER_LEFT,
            (true, None) => MOST_ANSWER_LOW,
            (false, _) => MOST_ANSWER,
        };
        let answer = ScrollArea::new("aside-area", title, answer.pr(grown(BAR_ROOM)))
            .max_height(most)
            .track(&self.aside.scroll);
        Some(
            drawing
                .block()
                .flex_none()
                .debug_selector(|| "aside".into())
                // From one of its own keys.
                .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                        view.close_aside(cx);
                        cx.stop_propagation();
                    }
                }))
                .child(head)
                .child(answer)
                // Under what scrolls: the way on is never out of sight.
                .children(left)
                .into_any_element(),
        )
    }

    /// Why there is no answer, and the way on: as a message, which may look things up, or once more.
    fn aside_left(
        &self,
        aside: &Aside,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let texts = t();
        let again = |cx: &mut Context<Self>| {
            Key::new("aside-again", texts.aside_again)
                .on_click(cx.listener(|view, _, _, cx| view.aside_again(cx)))
        };
        let (says, ink, key) = match aside.state {
            State::Answered if aside.answer.trim().is_empty() => {
                (texts.aside_no_answer.to_owned(), palette.quiet, again(cx))
            }
            State::Asking | State::Answered => return None,
            State::WantedTools => {
                let key = Key::new("aside-message", texts.aside_as_message)
                    .on_click(cx.listener(|view, _, _, cx| view.aside_as_message(cx)));
                (texts.aside_looks_up.to_owned(), palette.quiet, key)
            }
            State::Failed => {
                let says = text::sentence(&tr!(btw_failed, reason = aside.why));
                (says, palette.danger, again(cx))
            }
        };
        Some(
            v_flex()
                .flex_none()
                .items_start()
                .gap(grown(ROW_GAP))
                .px(grown(ROW_PAD))
                .pb(grown(ROW_PAD))
                .child(div().text_color(ink).child(words("aside-left", says)))
                .child(key.small())
                .into_any_element(),
        )
    }
}
