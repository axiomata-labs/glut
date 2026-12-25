//! The keys of the conversation that write nothing, heard while the message has the keys: the next mode (⇧⇥), the
//! conversation scrolled — and those the menu names: every step unfolded (⌘U), every thought (⌘T). As in the terminal,
//! but for the letters.

use std::collections::HashSet;

use glut_app::text::Thinking;
use glut_app::{prefs, suggest};
use gpui_kit::component::WindowExt as _;
use gpui_kit::*;

use super::overview::Stands;
use super::{GlutWindow, PageKind, Stage};
use crate::blocks::Holds;
use crate::panel;
use crate::texts::t;

/// How an open menu is called among what hears keys.
const MENU: &str = "PopupMenu";

impl GlutWindow {
    pub(super) fn key_of_talk(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let field = self.input.read(cx);
        let writes = field.focus_handle(cx).is_focused(window) && !field.is_composing();
        // Gone on from there — with ⇥, into the overview, to read block by block —, ⇧⇥ is what it is there.
        let on = key.key == "tab" && !key.modifiers.shift;
        self.talk_pressed.take_if(|pressed| {
            let still = pressed.upgrade();
            on || still.is_none() || still != window.focused(cx)
        });
        if self.page != PageKind::Conversation {
            return false;
        }
        if !writes {
            let mode = self.talk_pressed.is_some()
                && key.key == "tab"
                && key.modifiers == Modifiers::shift()
                && self.no_card()
                && !window.has_focused_input(cx);
            if mode {
                self.cycle_mode(cx);
            }
            return mode;
        }
        let (empty, held) = (field.value().is_empty(), key.modifiers);
        // Another agent's message on the card is read first.
        if empty && !held.modified() && self.scrolls_letter(key, cx) {
            return true;
        }
        let listed = !self.suggestions(cx).1.is_empty();
        // On an empty line the keys of the text's ends have none to go to.
        let ends = empty && (!held.modified() || held == Modifiers::secondary_key(cx));
        match key.key.as_str() {
            "tab" if empty && !held.modified() && self.take_reply(window, cx) => {}
            // With a question over the field it goes back to its keys.
            "tab" if held == Modifiers::shift() && self.no_card() => self.cycle_mode(cx),
            "pageup" if !held.modified() && !listed => self.history.scroll_pages(-1., window, cx),
            "pagedown" if !held.modified() && !listed => self.history.scroll_pages(1., window, cx),
            "home" if ends => self.scroll_to_end(false, cx),
            "end" if ends => self.scroll_to_end(true, cx),
            "up" if ends && held.modified() => self.scroll_to_end(false, cx),
            "down" if ends && held.modified() => self.scroll_to_end(true, cx),
            _ => return false,
        }
        true
    }

    /// A character that nothing which has the keys wanted — the conversation, a row of it, a key somewhere —: it is the
    /// message's, which goes on with it; and whether it was one. While a question stands the letters are its own.
    pub(super) fn types_left(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let here = matches!(self.stage, Stage::Talking(_))
            && self.page == PageKind::Conversation
            && self.overview_stands(cx) != Stands::Over
            && !self.asks_now()
            && !self.behind_dialog(cx)
            && !window.has_focused_input(cx)
            && !window
                .context_stack()
                .iter()
                .any(|part| part.contains(MENU));
        let held = key.modifiers;
        if !here || held.control || held.platform {
            return false;
        }
        // The space bar presses what ⇥ led to; after a mere click, as where nothing has the keys, it goes on with words
        // begun.
        let clicked = self.talk_pressed.is_some() || self.focus.is_focused(window);
        let spaces = clicked && !self.input.read(cx).value().is_empty();
        let Some(written) = key.key_char.clone().filter(|text| {
            let written = |c: char| !c.is_control() && (!c.is_whitespace() || spaces);
            !text.is_empty() && text.chars().all(written)
        }) else {
            return false;
        };
        self.input.focus_handle(cx).focus(window, cx);
        if !self.vim_hears(key, window, cx) {
            self.input
                .update(cx, |field, cx| field.insert(written, window, cx));
        }
        true
    }

    /// Whether no question waits for a word of the owner's.
    /// The suggested answer of the session in the window stands faint in the empty field, or the usual hint does.
    pub(super) fn stand_offer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let offered = match &self.stage {
            Stage::Talking(live) => live.offer.reply().map(suggest::shown),
            _ => None,
        };
        if offered == self.offered {
            return;
        }
        let hint = offered.clone().unwrap_or_else(|| t().placeholder.into());
        self.input
            .update(cx, |field, cx| field.set_placeholder(hint, window, cx));
        self.offered = offered;
    }

    /// Puts the suggested answer into the field, where the owner may change it: only their ⏎ sends it.
    fn take_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let reply = match &self.stage {
            Stage::Talking(live) if self.no_card() => live.offer.reply().map(str::to_owned),
            _ => None,
        };
        let Some(reply) = reply else {
            return false;
        };
        self.input
            .update(cx, |field, cx| field.insert(reply, window, cx));
        true
    }

    fn no_card(&self) -> bool {
        matches!(&self.stage, Stage::Talking(live) if live.asks.is_empty()) || self.letter_stands()
    }

    fn scroll_to_end(&mut self, last: bool, cx: &mut Context<Self>) {
        if last {
            self.history.place.go_to_end();
        } else {
            self.history.place.go_to(0);
        }
        cx.notify();
    }

    /// ⌘U: every step of the conversation unfolds; once all of them are open, they fold.
    pub(crate) fn turn_steps(&mut self, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) {
            return;
        }
        self.turn_to(PageKind::Conversation, cx);
        let steps: Vec<(SharedString, bool)> = {
            let blocks = self.blocks().into_iter();
            let steps = blocks.filter_map(|block| {
                let open = block.step_open(self.turned.contains(&block.id))?;
                Some((block.id, open))
            });
            steps.collect()
        };
        let opens = steps.iter().any(|(_, open)| !open);
        self.history.place.hold();
        for (id, _) in steps.into_iter().filter(|(_, open)| *open != opens) {
            if !self.turned.remove(&id) {
                self.turned.insert(id);
            }
        }
        cx.notify();
    }

    /// ⌘T: every thought stands open, or folded; it is kept, as `/thinking` keeps it.
    pub(crate) fn turn_thoughts(&mut self, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) {
            return;
        }
        self.turn_to(PageKind::Conversation, cx);
        let thinking = match self.thinking {
            Thinking::Open => Thinking::Folded,
            Thinking::Off | Thinking::Folded => Thinking::Open,
        };
        if let Err(reason) = prefs::set_thinking(&self.home, thinking) {
            return panel::grave(glut_app::text::clean(&reason), cx);
        }
        self.history.place.hold();
        // The ones the owner turned by hand go with the others.
        let thoughts: HashSet<SharedString> = {
            let blocks = self.blocks().into_iter();
            let thoughts = blocks.filter(|block| matches!(block.holds, Holds::Thought(_)));
            thoughts.map(|block| block.id).collect()
        };
        self.turned.retain(|id| !thoughts.contains(id));
        self.thinking = thinking;
        if thoughts.is_empty() {
            // Nothing in sight shows it.
            self.says_thinking();
        }
        cx.notify();
    }
}
