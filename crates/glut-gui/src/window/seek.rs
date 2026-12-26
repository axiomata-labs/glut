//! The search in the file beside the conversation: ⌘F while the file has the keys, or the key over it. It begins where
//! the owner reads; ⏎ and ↓ go on to the next place, ⇧⏎ and ↑ back to the one before, round and round.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;

use super::find::Bar;
use super::overview::Stands;
use super::{GlutWindow, PageKind};
use crate::file::OpenFile;
use crate::seek::Seek;
use crate::texts::t;

impl GlutWindow {
    /// Whether what is looked for now is looked for in the file: it has the keys, or stands alone.
    pub(super) fn file_has_keys(&self, cx: &App) -> bool {
        self.page == PageKind::Conversation
            && self.overview.file.is_some()
            && match self.overview_stands(cx) {
                Stands::Not => false,
                Stands::Beside => self.overview.had_keys,
                Stands::Over => true,
            }
    }

    /// The search in the file, its field ready to be written in.
    pub(super) fn seek(&mut self, cx: &mut Context<Self>) {
        self.in_window(cx, |view, window, cx| {
            let Some(open) = &mut view.overview.file else {
                return;
            };
            let seek = open.seek.get_or_insert_with(|| {
                let field = cx.new(|cx| InputState::new(window, cx).placeholder(t().file_find));
                let typed = cx.subscribe(&field, |view: &mut Self, _, event: &InputEvent, cx| {
                    if let InputEvent::Change = event {
                        view.seek_typed(cx);
                    }
                });
                let top = open.place.top().unwrap_or(1);
                Seek::new(field, typed, &open.read.shown, top)
            });
            seek.field.update(cx, |field, cx| {
                let all = 0..field.value().len();
                field.set_selected_range(all, cx);
                field.focus_handle(cx).focus(window, cx);
            });
            cx.notify();
        });
    }

    /// The search for `words`, for the pictures of `glut-gui look`.
    #[cfg(feature = "shots")]
    pub(super) fn seek_for(&mut self, words: &'static str, cx: &mut Context<Self>) {
        self.seek(cx);
        self.in_window(cx, move |view, window, cx| {
            let open = view.overview.file.as_ref();
            if let Some(seek) = open.and_then(|open| open.seek.as_ref()) {
                let field = seek.field.clone();
                field.update(cx, |field, cx| field.insert(words, window, cx));
            }
        });
    }

    fn seek_typed(&mut self, cx: &mut Context<Self>) {
        let Some(OpenFile { read, seek, .. }) = &mut self.overview.file else {
            return;
        };
        let Some(seek) = seek else { return };
        if seek.typed(seek.field.read(cx).value(), &read.shown) {
            cx.notify();
        }
    }

    /// On to the next place, or `back` to the one before.
    pub(super) fn seek_on(&mut self, back: bool, cx: &mut Context<Self>) {
        let seek = self
            .overview
            .file
            .as_mut()
            .and_then(|open| open.seek.as_mut());
        let Some(seek) = seek else {
            return self.seek(cx);
        };
        seek.on(back);
        cx.notify();
    }

    /// The search closed: the file has the keys again, where it was led to.
    fn close_seek(&mut self, cx: &mut Context<Self>) {
        let seek = self
            .overview
            .file
            .as_mut()
            .and_then(|open| open.seek.take());
        if seek.is_some() {
            self.in_window(cx, |view, window, cx| {
                view.overview.focus.focus(window, cx);
            });
            cx.notify();
        }
    }

    /// Whether the keys are in the field of the file's search, and it is there to be seen: a question of Glut's takes
    /// the file's place in a narrow window, and the keys with it.
    pub(super) fn seeks(&self, window: &Window, cx: &App) -> bool {
        let open = self.overview.file.as_ref();
        let seek = open.and_then(|open| open.seek.as_ref());
        self.overview_stands(cx) != Stands::Not
            && seek.is_some_and(|seek| seek.field.focus_handle(cx).is_focused(window))
    }

    /// A key while the file is searched, and whether it was the search's.
    pub(super) fn key_of_seek(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let shift = key.modifiers == Modifiers::shift();
        if key.modifiers.modified() && !shift || self.behind_dialog(cx) {
            return false;
        }
        let within = self.overview.focus.contains_focused(window, cx);
        let Some(OpenFile {
            seek: Some(_),
            place,
            ..
        }) = self.overview.file.as_ref().filter(|_| within)
        else {
            return false;
        };
        let writes = self.seeks(window, cx);
        match key.key.as_str() {
            // One held down goes nowhere, and does but one thing.
            "escape" if !shift && self.escape.held => {}
            "escape" if !shift => self.close_seek(cx),
            "enter" if writes && self.enter.held => {}
            "enter" if writes => self.seek_on(shift, cx),
            way @ ("up" | "down") if writes && !shift => self.seek_on(way == "up", cx),
            way @ ("pageup" | "pagedown") if writes && !shift => {
                place.scroll_pages(if way == "pageup" { -1. } else { 1. });
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    /// The search's bar over the file `open`.
    pub(super) fn seek_bar(&self, open: &OpenFile, cx: &mut Context<Self>) -> Option<AnyElement> {
        let seek = open.seek.as_ref()?;
        let says = seek.says();
        let bar = Bar {
            name: "seek",
            field: &seek.field,
            title: t().file_find,
            count: says.clone(),
            room: 0.,
            says,
            none: seek.places.is_empty(),
        };
        let step = |up| cx.listener(move |view, _, _, cx| view.seek_on(up, cx));
        let close = cx.listener(|view, _, _, cx| view.close_seek(cx));
        Some(
            bar.draw(step(true), step(false), close, cx)
                .into_any_element(),
        )
    }
}
