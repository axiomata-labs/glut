//! A file beside the conversation (`crate::file`): opened from a link of the model's or one of its steps, in the place
//! of the overview, read again as it changes, and handed to the owner's editor.

use std::sync::Arc;
use std::time::Duration;

use glut_app::reading::{self, Unread};
use glut_app::text;
use glut_app::tr;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{CopyKey, FileView, Key, Notice, NoticeTone, grown};
use schimmer::shell::Palette;

use super::changes::{FOLDER_SHRINK, parted};
use super::overview::Stands;
use super::{GlutWindow, PageKind, Stage, foot_room, mono_of};
use crate::blank::blank;
use crate::file::{Named, OpenFile, Read};
use crate::look;
use crate::panel;
use crate::seek::Seek;
use crate::steps::ROW_GAP;
use crate::texts::{fill, t};

/// The room between the file's name and its lines, px.
const GAP: f32 = 10.;
/// The files an answer names wait so long to be looked up, all of them at once.
pub(super) const NAMES_WAIT: Duration = Duration::from_millis(50);
/// The most cells of a path in a line of Glut's.
const PATH_CELLS: usize = 200;

impl GlutWindow {
    /// Shows the file that is `named` in the session `of` beside its conversation.
    pub(crate) fn open_file(&mut self, of: &str, named: Named, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) {
            return;
        }
        if self.own_id().as_deref() != Some(of) {
            self.go_to(of, cx);
        }
        let path = named.path.clone();
        let Some(reads) = self.reads_file(named, cx) else {
            return;
        };
        // What the last session left there is not what this one opens.
        self.overview.of(of);
        self.overview.reads = Some(cx.spawn(async move |this, cx| {
            let read = reads.await;
            this.update(cx, |view, cx| view.file_came(&path, read, cx))
                .ok();
        }));
    }

    /// The files that the answers name in their code are looked up a moment after they were drawn, away from the
    /// window: those that are there lead to themselves.
    pub(super) fn know_names(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.names_due, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NAMES_WAIT).await;
            this.update(cx, |view, cx| view.look_up_names(cx)).ok();
        })
        .detach();
    }

    fn look_up_names(&mut self, cx: &mut Context<Self>) {
        self.names_due = false;
        for live in self.lives() {
            let Some(wanted) = live.named.take_wanted() else {
                continue;
            };
            let named = Arc::clone(&live.named);
            let folders = live.parts.tools.folders().clone();
            let cwd = live.parts.config.cwd.clone();
            let looked = cx.background_spawn(async move {
                let there = |path: String| {
                    let is = reading::is_there(&path, &cwd, &folders);
                    (path, is)
                };
                wanted.into_iter().map(there).collect::<Vec<_>>()
            });
            cx.spawn(async move |this, cx| {
                let files = looked.await;
                this.update(cx, |_, cx| {
                    if named.found(files) {
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// Reads what is `named` in the session's folders, away from the window.
    fn reads_file(
        &self,
        named: Named,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<Read, Unread>>> {
        let Stage::Talking(live) = &self.stage else {
            return None;
        };
        let cwd = live.parts.config.cwd.clone();
        let folders = live.parts.tools.folders().clone();
        Some(cx.background_spawn(async move { Read::new(named, &cwd, &folders) }))
    }

    fn file_came(&mut self, path: &str, read: Result<Read, Unread>, cx: &mut Context<Self>) {
        self.overview.reads = None;
        cx.notify();
        let read = match read {
            Ok(read) => read,
            // Where they clicked may be far from the conversation's end.
            Err(why) => return panel::light(unread(path, &why), cx),
        };
        let alone = match &self.overview.file {
            Some(open) => open.alone,
            None => self.overview_stands(cx) == Stands::Not,
        };
        // An overview over the conversation would go for it, and with it what it shows: the file comes after.
        self.turn_to(PageKind::Conversation, cx);
        self.overview.file = Some(OpenFile::new(read, alone));
        if !self.beside {
            self.overview.called = true;
        }
        self.in_window(cx, |view, window, cx| {
            // Opened with the keys, it is read with them.
            if window.last_input_was_keyboard() && view.overview_stands(cx) != Stands::Not {
                view.overview.focus.focus(window, cx);
            }
        });
    }

    /// Takes in what changed in the file that is open, as an agent or the owner writes in it.
    pub(super) fn look_at_file(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &self.overview.file else {
            return;
        };
        if self.overview.reads.is_some() || !open.read.page.is_old() {
            return;
        }
        let Some(reads) = self.reads_file(open.read.named().clone(), cx) else {
            return;
        };
        self.overview.reads = Some(cx.spawn(async move |this, cx| {
            let read = reads.await;
            this.update(cx, |view, cx| {
                view.overview.reads = None;
                if let Some(open) = &mut view.overview.file {
                    open.renew(read);
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// The owner is done with the file: what stood in its place before is there again.
    pub(crate) fn close_file(&mut self, cx: &mut Context<Self>) {
        let over = self.overview_stands(cx) == Stands::Over;
        let Some(open) = self.overview.file.take() else {
            return;
        };
        if open.alone && over {
            self.overview.called = false;
        }
        self.in_window(cx, move |view, window, cx| {
            let gone = view.overview_stands(cx) == Stands::Not;
            if gone && (over || view.overview.had_keys) {
                view.keys_to_message(cx);
            } else if view.overview.had_keys {
                view.overview.focus.focus(window, cx);
            }
        });
        cx.notify();
    }

    /// Escape closes the file before it stops anything, also while the message has the keys: a press of the mouse, which
    /// leaves them there, opened it.
    pub(super) fn key_of_file(
        &mut self,
        key: &Keystroke,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.keys_rest(window, cx) && self.escape_closes_file(key, cx)
    }

    /// Whether `key` closed the file: a question of Glut's hears Escape before it.
    pub(super) fn escape_closes_file(&mut self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        let closes = key.key == "escape"
            && !key.modifiers.modified()
            // Held down since it closed the search or a picture, that was all of it.
            && !self.escape.held
            && self.overview.file.is_some()
            && self.overview_stands(cx) != Stands::Not
            && !self.asks_now()
            && !self.behind_dialog(cx);
        if closes {
            self.close_file(cx);
        }
        closes
    }

    fn file_in_editor(&mut self, cx: &mut Context<Self>) {
        let (Some(open), Stage::Talking(live)) = (&self.overview.file, &self.stage) else {
            return;
        };
        let page = &open.read.page;
        match page.find(&live.parts.config.cwd, live.parts.tools.folders()) {
            Ok(file) => self.open_in_editor(&file, open.line(), cx),
            Err(why) => panel::light(unread(&page.path, &why), cx),
        }
    }

    /// The file that is `open`, which in a narrow window `covers` the conversation.
    pub(super) fn file_sheet(
        &self,
        open: &OpenFile,
        covers: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let texts = t();
        let path = text::revealed(&open.read.page.path);
        let shown = if open.read.text.is_empty() {
            blank(IconName::FileText, texts.file_empty)
        } else {
            let id = SharedString::from(format!("file-{}", open.number));
            FileView::new(id, path.clone(), open.read.shown.clone())
                .wraps(true)
                .track(&open.place)
                .when_some(open.read.words.clone(), FileView::spans)
                .when_some(open.seek.as_ref().and_then(Seek::sought), FileView::found)
                .when_some(open.read.lines, |file, (from, to)| file.marks(from..=to))
                .into_any_element()
        };
        let fault = open.fault.as_ref().map(|why| {
            let says = match why {
                Unread::Gone => texts.file_was.to_owned(),
                other => unread(&open.read.page.path, other),
            };
            Notice::new("file-fault", NoticeTone::Warning, says)
        });
        let asked = (covers && self.overview.held).then(|| {
            Notice::new("overview-asked", NoticeTone::Warning, texts.overview_asked).action(
                texts.behind_look,
                cx.listener(|view, _, _, cx| view.fold_overview(true, cx)),
            )
        });
        let sheet = v_flex()
            .debug_selector(|| "file".into())
            .track_focus(&self.overview.focus)
            .capture_any_mouse_down(cx.listener(|view, _, window, cx| view.presses(window, cx)))
            .size_full()
            .when(covers, |sheet| sheet.pb(px(foot_room(true))))
            .pl(px(Self::overview_inset(cx)))
            .gap(grown(GAP))
            .children(asked)
            .child(self.open_head(open, &path, cx))
            .children(self.seek_bar(open, cx))
            .children(fault)
            .child(
                div()
                    .debug_selector(|| "file-text".into())
                    .flex_1()
                    .min_h_0()
                    // The text itself has the keys after a press on a line of it; a key in the head above presses its own.
                    .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                        let key = &event.keystroke;
                        if key.key == "enter" && !key.modifiers.modified() && !event.is_held {
                            cx.stop_propagation();
                            view.file_in_editor(cx);
                        }
                    }))
                    .child(shown),
            );
        look::reading(sheet, cx).into_any_element()
    }

    /// The file's name, the lines that are meant, and what can be done with it.
    fn open_head(&self, open: &OpenFile, path: &str, cx: &mut Context<Self>) -> AnyElement {
        let (texts, palette) = (t(), Palette::of(cx));
        let (name, folder) = parted(path);
        let lines = open.read.lines.map(|(from, to)| {
            if from == to {
                fill(texts.file_line, &[("n", &from)])
            } else {
                fill(texts.file_lines, &[("from", &from), ("to", &to)])
            }
        });
        let named = h_flex()
            .flex_1()
            .min_w_0()
            .font_family(mono_of(cx))
            .text_sm()
            .children((!folder.is_empty()).then(|| {
                // The folder gives way before the name does.
                div()
                    .min_w_0()
                    .flex_shrink(FOLDER_SHRINK)
                    .truncate()
                    .text_color(palette.quiet)
                    .child(format!("{folder}/"))
            }))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .debug_selector(|| "file-name".into())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            );
        let copy = CopyKey::new(
            "file-copy",
            open.read.text.clone(),
            texts.menu_copy,
            texts.copied,
        );
        let find = Key::icon_only("file-find", IconName::Search, texts.file_find)
            .quiet()
            .small()
            .on_click(cx.listener(|view, _, _, cx| view.seek(cx)));
        let editor = Key::icon_only("file-editor", IconName::PenLine, texts.file_in_editor)
            .quiet()
            .small()
            .on_click(cx.listener(|view, _, _, cx| view.file_in_editor(cx)));
        let close = Key::icon_only("file-close", IconName::Close, texts.close)
            .quiet()
            .small()
            .on_click(cx.listener(|view, _, _, cx| view.close_file(cx)));
        h_flex()
            .flex_none()
            .w_full()
            .gap(grown(ROW_GAP))
            .child(named)
            .children(lines.map(|lines| {
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(palette.quiet)
                    .child(lines)
            }))
            .child(
                h_flex()
                    .flex_none()
                    .child(div().debug_selector(|| "file-find".into()).child(find))
                    .child(copy)
                    .child(div().debug_selector(|| "file-editor".into()).child(editor))
                    .child(div().debug_selector(|| "file-close".into()).child(close)),
            )
            .into_any_element()
    }
}

/// Why the file `path` is not shown.
fn unread(path: &str, why: &Unread) -> String {
    let texts = t();
    let path = text::cut(&text::revealed(path), PATH_CELLS);
    let says = match why {
        Unread::Gone => texts.file_missing,
        Unread::Outside => texts.file_outside,
        Unread::NoText => texts.file_no_text,
        Unread::Large => texts.file_large,
        Unread::Failed(reason) => {
            let reason = text::clean(reason);
            return tr!(cannot_read_path, path = path, reason = reason).to_string();
        }
    };
    fill(says, &[("path", &path)])
}
