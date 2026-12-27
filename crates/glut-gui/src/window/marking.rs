//! Drawing on a picture before the model sees it: an arrow, a frame, a few words, to show what is meant. It begins at
//! a picture shown large — one that waits over the field, or one of the conversation — and what comes of it waits over
//! the field for the next message. Schimmer's room has the tools; what is drawn on, and what becomes of it, is the
//! window's word.

use glut::images::Image;
use glut_app::text;
use gpui_kit::*;
use schimmer::parts::{Dialog, ImageMarkup, Key, Markup, MarkupNames};

use super::GlutWindow;
use super::commands::Question;
use crate::asks;
use crate::pictures::Drawn;
use crate::texts::t;

/// The picture being drawn on. Closed it stays, for the room fades out.
#[derive(Default)]
pub(super) struct Marking {
    on: Option<On>,
    open: bool,
}

struct On {
    /// The picture over the field this is; `None`: one of the conversation's, which comes there anew.
    waits: Option<u64>,
    /// What is drawn on, and what was drawn there before.
    begun: Drawn,
    /// The session in the window as it opened: what is drawn is meant for its next message.
    of: Option<String>,
}

impl Marking {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }
}

impl GlutWindow {
    /// Opens the room to draw on `image`, a picture of the conversation called `name`.
    pub(super) fn draw_on(&mut self, image: &Image, name: Option<String>, cx: &mut Context<Self>) {
        let begun = Drawn {
            under: image.clone(),
            name,
            markup: Markup::default(),
        };
        self.open_marking(None, begun, cx);
    }

    /// Opens it on the picture `id` over the field, with what was drawn there before to go on with.
    pub(super) fn draw_on_waiting(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(picture) = self.pictures.iter().find(|picture| picture.id == id) else {
            return;
        };
        let begun = picture.drawn.clone().unwrap_or_else(|| Drawn {
            under: picture.image.clone(),
            name: picture.name.clone(),
            markup: Markup::default(),
        });
        self.open_marking(Some(id), begun, cx);
    }

    fn open_marking(&mut self, waits: Option<u64>, begun: Drawn, cx: &mut Context<Self>) {
        self.close_gallery(cx);
        if self.behind_dialog(cx) || !crate::pictures::kept(&begun.under) {
            return;
        }
        let of = self.own_id();
        self.marking = Marking {
            on: Some(On { waits, begun, of }),
            open: true,
        };
        cx.notify();
    }

    /// Before the page is drawn: what is drawn for one session does not land in another.
    pub(super) fn stand_marking(&mut self, cx: &mut Context<Self>) {
        let of = self.marking.on.as_ref().map(|on| &on.of);
        if self.marking.open && of != Some(&self.own_id()) {
            self.close_marking(cx);
        }
    }

    /// The room, once something was drawn on: it shows itself while it is open.
    pub(super) fn marking_room(&self, cx: &mut Context<Self>) -> Option<ImageMarkup> {
        let on = self.marking.on.as_ref()?;
        let name = on.begun.name.as_deref().unwrap_or(t().picture_pasted);
        let (done, cancel) = (cx.entity().downgrade(), cx.entity().downgrade());
        let room = ImageMarkup::new("marking", on.begun.under.path.clone(), text::clean(name))
            .open(self.marking.open)
            .markup(on.begun.markup.clone())
            .names(names())
            .on_done(move |markup, _, cx| {
                done.update(cx, |view, cx| view.marked(markup, cx)).ok();
            })
            .on_cancel(move |lost, _, cx| {
                cancel.update(cx, |view, cx| view.unmarked(lost, cx)).ok();
            });
        Some(room)
    }

    /// The owner is done: the picture with `markup` in it waits over the field.
    pub(super) fn marked(&mut self, markup: Markup, cx: &mut Context<Self>) {
        self.close_marking(cx);
        // The picture goes with a message: it is written next.
        self.in_window(cx, |view, window, cx| {
            view.input.focus_handle(cx).focus(window, cx);
        });
        let Some(on) = &self.marking.on else {
            return;
        };
        let at = on
            .waits
            .and_then(|id| self.pictures.iter().position(|picture| picture.id == id));
        // What could not be painted before is tried again, changed or not.
        let lacks = at.is_some_and(|at| self.pictures[at].lacks_marks());
        if markup == on.begun.markup && !lacks {
            return;
        }
        let drawn = Drawn {
            markup,
            ..on.begun.clone()
        };
        let Some(at) = at else {
            if !drawn.markup.is_empty() {
                self.read_marked(asks::number(), drawn, cx);
            }
            return;
        };
        if drawn.markup.is_empty() {
            // All of it was taken away: the picture is what it was.
            let picture = &mut self.pictures[at];
            (picture.image, picture.name, picture.drawn) = (drawn.under, drawn.name, None);
            return;
        }
        // Off the field until it is painted: a message sent meanwhile would go without what was drawn.
        let before = self.pictures.remove(at);
        self.read_marked(before.id, drawn, cx);
    }

    /// The room asks to close without what was drawn since it opened; `lost`: whether there is any.
    fn unmarked(&mut self, lost: bool, cx: &mut Context<Self>) {
        if self.asking.is_some() || self.quitting {
            return;
        }
        if lost {
            self.ask_owner(Question::DropMarks);
            return cx.notify();
        }
        self.close_marking(cx);
    }

    fn close_marking(&mut self, cx: &mut Context<Self>) {
        self.marking.open = false;
        // Before the page is drawn again without its keys: the reading would end.
        self.in_window(cx, |view, window, cx| view.keys_to_reader(window, cx));
        cx.notify();
    }

    pub(super) fn drop_marks_dialog(cx: &mut Context<Self>) -> Dialog {
        let texts = t();
        Dialog::new("marks-drop", texts.marks_drop_title)
            .body(texts.marks_drop_about)
            .key(
                Key::new("marks-drop-no", texts.marks_drop_no)
                    .on_click(cx.listener(|view, _, _, cx| view.drop_marks_answer(false, cx))),
            )
            .key(
                Key::new("marks-drop-yes", texts.marks_drop)
                    .primary()
                    .on_click(Self::on_yes(cx, |view, cx| {
                        view.drop_marks_answer(true, cx);
                    })),
            )
    }

    /// The owner's answer to it: without a yes they draw on.
    pub(super) fn drop_marks_answer(&mut self, drop: bool, cx: &mut Context<Self>) {
        self.asking = None;
        if drop {
            self.close_marking(cx);
        }
        // A message that waited for the question goes.
        self.go_on(cx);
        cx.notify();
    }
}

/// What the room calls its keys, in Glut's language: Schimmer's own words are German or English.
fn names() -> MarkupNames {
    let texts = t();
    MarkupNames {
        tools: texts.marks_tools.into(),
        pen: texts.marks_pen.into(),
        arrow: texts.marks_arrow.into(),
        rectangle: texts.marks_rectangle.into(),
        text: texts.marks_text.into(),
        write_text: texts.marks_write.into(),
        colours: texts.marks_colours.into(),
        red: texts.marks_red.into(),
        yellow: texts.marks_yellow.into(),
        green: texts.marks_green.into(),
        blue: texts.marks_blue.into(),
        undo: texts.menu_undo.into(),
        redo: texts.menu_redo.into(),
        clear: texts.marks_clear.into(),
        done: texts.marks_done.into(),
        cancel: texts.cancel.into(),
    }
}
