//! The conversation read with the keys alone (⌘R, the terminal's `⌃X ↑`): one block of it is marked, the arrows go from
//! one to the next, ⏎ folds it, `c` copies it, Escape gives the keys back to the message. It ends as soon as something
//! else takes the keys: a question, a click, another page.

use std::cell::Cell;
use std::rc::Rc;

use glut::images::Image;
use glut_app::text::text_width;
use gpui_kit::assets::IconName;
use gpui_kit::component::h_flex;
use gpui_kit::*;
use schimmer::parts::{Kbd, Key, grown, words};
use schimmer::shell::Palette;

use super::{GlutWindow, PageKind, talk_of};
use crate::blocks::{Block, Holds};
use crate::look;
use crate::steps::{self, BAR_ROOM, Outline, READING_WIDTH};
use crate::texts::{fill, t};

/// The room between the bar's keys, and between a key and its word, px.
const KEYS_GAP: f32 = 16.;
const WORD_GAP: f32 = 6.;
/// At most as wide are a letter of its words and a key's sign with the room beside it, px.
const CELL: f32 = 7.5;
const SIGN: f32 = 32.;

/// The owner reads block by block.
pub(super) struct Reader {
    focus: FocusHandle,
    /// The block they are at.
    at: SharedString,
    /// It is to be brought into sight, once.
    jumps: Rc<Cell<bool>>,
    /// It went to the clipboard.
    copied: bool,
}

impl GlutWindow {
    /// ⌘R: reads the conversation with the keys alone, from the last block in sight on, or gives them back.
    pub(crate) fn read_blocks(&mut self, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) {
            return;
        }
        if self.reader.is_some() {
            return self.end_reading(cx);
        }
        self.turn_to(PageKind::Conversation, cx);
        let at = {
            let blocks = self.blocks();
            let seen = blocks.iter().rfind(|block| self.history.shows(block.entry));
            seen.or(blocks.last()).map(|block| block.id.clone())
        };
        let Some(at) = at else { return };
        // After the page's own word on who has the keys.
        self.in_window(cx, |view, window, cx| {
            view.finding = None;
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            view.reader = Some(Reader {
                focus,
                at,
                jumps: Rc::new(Cell::new(true)),
                copied: false,
            });
            cx.notify();
        });
    }

    /// The blocks of the conversation that shows.
    pub(super) fn blocks(&self) -> Vec<Block<'_>> {
        let (Some(talk), Some(kept)) = (talk_of(&self.stage), self.shown_session()) else {
            return Vec::new();
        };
        Outline::of(talk, self.thinking).blocks(talk, &kept.id)
    }

    /// Whether the keys are the reading's.
    pub(super) fn reads_blocks(&self, window: &Window) -> bool {
        let reader = self.reader.as_ref();
        reader.is_some_and(|reader| reader.focus.is_focused(window))
    }

    /// Gives the reading its keys back, where the owner reads block by block.
    pub(super) fn keys_to_reader(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(reader) = &self.reader {
            reader.focus.focus(window, cx);
        }
    }

    /// The reading ends with whatever took the keys from it, and with the block it was at.
    pub(super) fn stand_reader(&mut self, window: &Window) {
        let ends = self.reader.as_ref().is_some_and(|reader| {
            self.page != PageKind::Conversation
                // A picture shown large gives them back.
                || !reader.focus.is_focused(window) && !self.gallery.is_open()
                || !self.blocks().iter().any(|block| block.id == reader.at)
        });
        if ends {
            self.reader = None;
        }
    }

    /// The block being read, for the conversation's drawing.
    pub(super) fn chosen_block(&self) -> Option<steps::Chosen<'_>> {
        self.reader.as_ref().map(|reader| steps::Chosen {
            id: &reader.at,
            jumps: &reader.jumps,
            reader: &self.history.place,
        })
    }

    /// What a screen reader says of the block being read.
    pub(super) fn says_block(&self) -> Option<String> {
        let reader = self.reader.as_ref()?;
        let blocks = self.blocks();
        let block = blocks.iter().find(|block| block.id == reader.at)?;
        Some(block.says())
    }

    /// A key while the owner reads block by block: none of them types.
    pub(super) fn key_of_reader(
        &mut self,
        key: &Keystroke,
        anew: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let held = key.modifiers;
        if !self.reads_blocks(window) {
            return false;
        }
        if key.key == "c" && held == Modifiers::secondary_key(cx) {
            self.copy_block(cx);
            return true;
        }
        if held.modified() && held != Modifiers::shift() {
            return false;
        }
        match (key.key.as_str(), held.shift) {
            ("up" | "k", false) => self.read_step(|at, _| at.saturating_sub(1), cx),
            ("down" | "j", false) => self.read_step(|at, last| (at + 1).min(last), cx),
            ("home" | "g", false) => self.read_step(|_, _| 0, cx),
            ("end", false) | ("g", true) => self.read_step(|_, last| last, cx),
            ("pageup", false) => self.history.scroll_pages(-1., window, cx),
            ("pagedown", false) => self.history.scroll_pages(1., window, cx),
            // One held down folds once.
            ("enter", false) if !anew => {}
            ("enter" | "space", false) => self.open_block(cx),
            ("c", false) => self.copy_block(cx),
            ("/", _) => self.find(cx),
            ("escape", false) => self.end_reading(cx),
            // On to what else has keys here, and what no letter is.
            ("tab", _) => return false,
            (name, _) => return name.chars().count() == 1,
        }
        true
    }

    /// The keys go back to the message, or to the question that waits meanwhile: whose time starts anew.
    fn end_reading(&mut self, cx: &mut Context<Self>) {
        self.reader = None;
        self.typed_on(cx);
        self.keys_to_message(cx);
    }

    /// Goes to the block that `to` says of the one it is at and the last one.
    fn read_step(&mut self, to: impl Fn(usize, usize) -> usize, cx: &mut Context<Self>) {
        let next = {
            let blocks = self.blocks();
            let Some(last) = blocks.len().checked_sub(1) else {
                return;
            };
            let reads = |block: &Block| {
                self.reader
                    .as_ref()
                    .is_some_and(|reader| reader.at == block.id)
            };
            let at = blocks.iter().position(reads).unwrap_or(last);
            let next = &blocks[to(at, last).min(last)];
            (next.id.clone(), next.entry)
        };
        let Some(reader) = &mut self.reader else {
            return;
        };
        reader.at = next.0;
        reader.copied = false;
        reader.jumps.set(true);
        self.history.place.reach(next.1);
        cx.notify();
    }

    /// ⏎: the block unfolds, or folds again; a message's picture opens.
    fn open_block(&mut self, cx: &mut Context<Self>) {
        enum Opens {
            Row(SharedString),
            Picture(Image),
        }
        let opens = {
            let blocks = self.blocks();
            let at = self.reader.as_ref().map(|reader| &reader.at);
            let block = blocks.iter().find(|block| Some(&block.id) == at);
            block.and_then(|block| match block.holds {
                Holds::Mine(_, [image, ..]) => Some(Opens::Picture(image.clone())),
                _ => block.folds().then(|| Opens::Row(block.id.clone())),
            })
        };
        match opens {
            Some(Opens::Row(id)) => {
                self.turn_row(id, false, cx);
                if let Some(reader) = &self.reader {
                    reader.jumps.set(true);
                }
            }
            Some(Opens::Picture(image)) => {
                if let Some(of) = self.shown_session().map(|kept| kept.id.clone()) {
                    self.show_picture(&of, &image, cx);
                }
            }
            None => {}
        }
    }

    fn copy_block(&mut self, cx: &mut Context<Self>) {
        let copied = {
            let at = self.reader.as_ref().map(|reader| &reader.at);
            let blocks = self.blocks();
            let block = blocks.iter().find(|block| Some(&block.id) == at);
            block.map(Block::copied).filter(|text| !text.is_empty())
        };
        let (Some(text), Some(reader)) = (copied, &mut self.reader) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        reader.copied = true;
        cx.notify();
    }

    /// Over the conversation while it is read so: where the owner is, and the keys there are.
    pub(super) fn reader_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let reader = self.reader.as_ref()?;
        let (texts, quiet) = (t(), Palette::of(cx).quiet);
        let blocks = self.blocks();
        let at = blocks.iter().position(|block| block.id == reader.at)? + 1;
        let count = fill(texts.blocks_at, &[("n", &at), ("count", &blocks.len())]);
        let copy = if reader.copied {
            texts.copied
        } else {
            texts.blocks_copy
        };
        let keys: [(&[&'static str], &str); 3] = [
            (&["up", "down"], texts.blocks_step),
            (&["enter"], texts.blocks_fold),
            (&["c"], copy),
        ];
        // Where there is little room the keys say enough.
        let signs = keys.iter().map(|(keys, _)| keys.len()).sum::<usize>() + 1;
        let said: Vec<&str> = keys.iter().map(|(_, said)| *said).collect();
        let cells = text_width(&count) + text_width(&said.concat()) + text_width(texts.blocks_end);
        #[expect(clippy::cast_precision_loss, reason = "a line of words")]
        let wide = cells as f32 * CELL + signs as f32 * SIGN + 6. * KEYS_GAP;
        let fits = wide <= (self.page_width / look::reading_scale(cx)).min(READING_WIDTH);
        let word = |said: &str| fits.then(|| said.to_owned());
        let keys = keys.into_iter().map(|(keys, said)| {
            let name = format!("reader-{}", keys[0]);
            h_flex()
                .debug_selector(move || name)
                .flex_none()
                .gap(grown(WORD_GAP))
                .children(keys.iter().map(|key| Kbd::new(*key)))
                .children(word(said))
        });
        let close = match fits {
            true => Key::new("blocks-end", texts.blocks_end),
            false => Key::icon_only("blocks-end", IconName::Close, texts.blocks_end),
        };
        let close = close
            .quiet()
            .small()
            .on_click(cx.listener(|view, _, _, cx| view.read_blocks(cx)));
        let gap = if fits { KEYS_GAP } else { KEYS_GAP / 2. };
        let bar = h_flex()
            .debug_selector(|| "reader".into())
            .track_focus(&reader.focus)
            .w_full()
            .max_w(grown(READING_WIDTH))
            .gap(grown(gap))
            .text_sm()
            .text_color(quiet)
            // Narrower still, how far one is gives way: the keys stand whole.
            .child(div().min_w_0().truncate().child(words("blocks-at", count)))
            .child(h_flex().flex_none().gap(grown(gap)).children(keys))
            .child(
                h_flex()
                    .debug_selector(|| "reader-end".into())
                    .flex_none()
                    .ml_auto()
                    .gap(grown(WORD_GAP))
                    .child(Kbd::new("escape"))
                    .child(close),
            );
        let bar = h_flex()
            .flex_none()
            .w_full()
            .justify_center()
            .pr(grown(BAR_ROOM))
            .child(bar);
        Some(bar.into_any_element())
    }
}
