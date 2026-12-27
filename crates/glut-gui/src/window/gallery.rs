//! The pictures of a conversation large over the window: opened from one of them, gone through from the first to the
//! last. Schimmer's light box zooms and moves them; which there are, and when it closes, is the window's word.

use std::sync::Arc;

use glut::images::Image;
use gpui_kit::assets::IconName;
use gpui_kit::*;
use schimmer::parts::LightBox;
use schimmer::shell::Palette;

use super::{GlutWindow, PageKind, Stage, talk_of};
use crate::diagram::{self, Diagrams, Dress};
use crate::pictures;
use crate::talk::Talk;
use crate::texts::{fill, t};

/// What stands large: a picture Glut keeps, or a code block a plugin draws.
enum Shows {
    Kept(Image),
    Drawn {
        language: SharedString,
        source: SharedString,
        /// As it was last drawn: it stays while it is drawn anew, in other colours or larger.
        image: Arc<RenderImage>,
    },
}

/// A picture as the owner knows it.
struct Large {
    shows: Shows,
    /// What a screen reader calls it.
    says: SharedString,
    /// What stands under it: its name, where it has one, its size, and how large its file is.
    caption: SharedString,
    /// Its file's name; one from the clipboard has none.
    name: Option<String>,
    /// The picture over the field that it is.
    waits: Option<u64>,
}

impl Large {
    /// A picture of the conversation, by the number the model knows it by.
    fn of_talk(image: &Image, name: Option<&str>) -> Self {
        let number = fill(t().picture, &[("n", &image.number)]);
        let says = match name {
            Some(name) => format!("{number}, {name}"),
            None => number.clone(),
        };
        Self {
            name: name.map(str::to_owned),
            ..Self::new(image, says, name.unwrap_or(&number))
        }
    }

    fn new(image: &Image, says: impl Into<SharedString>, name: &str) -> Self {
        Self {
            shows: Shows::Kept(image.clone()),
            says: says.into(),
            caption: format!("{name} · {}", pictures::detail(image)).into(),
            name: None,
            waits: None,
        }
    }

    /// The code block `source` as it is drawn; `None` where it is not.
    fn drawing(language: SharedString, source: SharedString, cx: &App) -> Option<Self> {
        let image = drawn(&language, &source, cx)?;
        Some(Self {
            says: fill(t().drawing, &[("language", &language)]).into(),
            caption: language.clone(),
            name: None,
            waits: None,
            shows: Shows::Drawn {
                language,
                source,
                image,
            },
        })
    }

    /// A drawing as it is now, where it was drawn anew.
    fn renew(&mut self, cx: &App) {
        if let Shows::Drawn {
            language,
            source,
            image,
        } = &mut self.shows
            && let Some(now) = drawn(language, source, cx)
        {
            *image = now;
        }
    }

    fn kept(&self) -> Option<&Image> {
        match &self.shows {
            Shows::Kept(image) => Some(image),
            Shows::Drawn { .. } => None,
        }
    }

    fn source(&self) -> ImageSource {
        match &self.shows {
            Shows::Kept(image) => image.path.clone().into(),
            Shows::Drawn { image, .. } => Arc::clone(image).into(),
        }
    }

    /// The picture as the clipboard takes it, or why not.
    fn to_copy(&self) -> Result<gpui_kit::Image, String> {
        match &self.shows {
            Shows::Kept(image) => pictures::to_copy(image),
            Shows::Drawn { image, .. } => diagram::png(image)
                .map(|png| gpui_kit::Image::from_bytes(ImageFormat::Png, png))
                .ok_or_else(|| t().drawing_gone.to_owned()),
        }
    }
}

/// The code block `source` drawn to go into, in the window's colours now.
fn drawn(language: &str, source: &str, cx: &App) -> Option<Arc<RenderImage>> {
    Diagrams::of(cx)?.large(language, source, Dress::of(&Palette::of(cx)))
}

/// What the light box holds. Closed it keeps its pictures, for it fades out.
#[derive(Default)]
pub(super) struct Gallery {
    pictures: Vec<Large>,
    at: usize,
    open: bool,
    /// Whether what is drawn on one of them can go with the next message.
    draws: bool,
    /// The session in the window as it opened: it closes as another one comes there.
    over: Option<String>,
    /// The picture shown went to the clipboard.
    copied: bool,
}

impl Gallery {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    /// What stands under the picture that is shown.
    #[cfg(test)]
    pub(super) fn shown(&self) -> Option<&str> {
        let shown = self.pictures.get(self.at).filter(|_| self.open)?;
        Some(&shown.caption)
    }
}

impl GlutWindow {
    /// Shows `image`, a picture in the conversation `of` a session, large among all of that conversation.
    pub(crate) fn show_picture(&mut self, of: &str, image: &Image, cx: &mut Context<Self>) {
        let mut all: Vec<Large> = self
            .talk_in(of)
            .map(Talk::pictures)
            .unwrap_or_default()
            .into_iter()
            .filter(|(image, _)| pictures::kept(image))
            .map(|(image, name)| Large::of_talk(image, name))
            .collect();
        let at = all.iter().position(|large| large.kept() == Some(image));
        let at = at.unwrap_or_else(|| {
            // One that stands nowhere else, in a subagent's own steps, is looked at by itself.
            all = vec![Large::of_talk(image, None)];
            0
        });
        // Another session's stands beside the field, or on a page without one.
        let draws = self.page == PageKind::Conversation && self.own_id().as_deref() == Some(of);
        self.open_gallery(all, at, draws, cx);
    }

    /// Shows the picture `id`, which waits over the field, large among those that wait with it.
    pub(super) fn show_waiting(&mut self, id: u64, cx: &mut Context<Self>) {
        let names = pictures::names(&self.pictures).into_iter();
        let all = self.pictures.iter().zip(names).map(|(picture, name)| {
            let name = name.unwrap_or_else(|| t().picture_pasted.to_owned());
            Large {
                waits: Some(picture.id),
                ..Large::new(&picture.image, name.clone(), &name)
            }
        });
        let all = all.collect();
        if let Some(at) = self.pictures.iter().position(|picture| picture.id == id) {
            self.open_gallery(all, at, true, cx);
        }
    }

    /// Shows the code block `source` in `language`, which a plugin draws, large by itself.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Schimmer's place for a drawing in an answer opens it"
        )
    )]
    pub(crate) fn show_drawing(
        &mut self,
        language: &SharedString,
        source: &SharedString,
        cx: &mut Context<Self>,
    ) {
        if let Some(drawing) = Large::drawing(language.clone(), source.clone(), cx) {
            self.open_gallery(vec![drawing], 0, false, cx);
        }
    }

    fn open_gallery(
        &mut self,
        pictures: Vec<Large>,
        at: usize,
        draws: bool,
        cx: &mut Context<Self>,
    ) {
        // A session's file names them: nothing but what Glut keeps is ever read.
        let mut files = pictures.iter().filter_map(Large::kept);
        if self.behind_dialog(cx) || files.any(|image| !pictures::kept(image)) {
            return;
        }
        self.gallery = Gallery {
            pictures,
            at,
            open: true,
            draws: draws && matches!(self.stage, Stage::Talking(_)),
            over: self.shown_session().map(|kept| kept.id.clone()),
            copied: false,
        };
        cx.notify();
    }

    /// The conversation of the session `of`, in the window or behind.
    fn talk_in(&self, of: &str) -> Option<&Talk> {
        if self.shown_session().is_some_and(|kept| kept.id == of) {
            return talk_of(&self.stage);
        }
        let behind = self.behind.iter().find(|one| one.live.kept.id == of)?;
        Some(&behind.live.talk)
    }

    /// The light box closes: a question came up, or something else took the window.
    pub(super) fn close_gallery(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.gallery.open) {
            cx.notify();
        }
    }

    /// Before the page is drawn: a dialog, or another session, is not looked at through a picture.
    pub(super) fn stand_gallery(&mut self, cx: &mut Context<Self>) {
        if !self.gallery.open {
            return;
        }
        let elsewhere = self.shown_session().map(|kept| &kept.id) != self.gallery.over.as_ref();
        if elsewhere || self.has_dialog(cx) {
            self.gallery.open = false;
            return;
        }
        for large in &mut self.gallery.pictures {
            large.renew(cx);
        }
    }

    /// The light box: drawn always, it shows itself while it is open.
    pub(super) fn light_box(&self, cx: &mut Context<Self>) -> LightBox {
        let (texts, gallery) = (t(), &self.gallery);
        let (sign, copy) = if gallery.copied {
            (IconName::Check, texts.copied)
        } else {
            (IconName::Copy, texts.menu_copy)
        };
        let view = cx.entity().downgrade();
        let on = |act: fn(&mut Self, usize, &mut Context<Self>)| {
            let view = view.clone();
            move |at: usize, _: &mut Window, cx: &mut App| {
                view.update(cx, |view, cx| act(view, at, cx)).ok();
            }
        };
        let elsewhere = on(|view, at, cx| {
            if let Some(image) = view.gallery.pictures.get(at).and_then(Large::kept) {
                pictures::open(&image.path, cx);
            }
        });
        let light_box = gallery
            .pictures
            .iter()
            .fold(LightBox::new("gallery"), |light_box, large| {
                let caption = Some(large.caption.clone());
                light_box.picture(large.source(), large.says.clone(), caption)
            })
            .open(gallery.open)
            .at(gallery.at)
            .tool(sign, copy, on(Self::copy_picture));
        let light_box = if gallery.draws {
            light_box.tool(
                IconName::Pencil,
                texts.picture_draw,
                on(Self::draw_on_large),
            )
        } else {
            light_box
        };
        // A drawing is no file: there is nothing for another program to open.
        let light_box = if gallery.pictures.iter().any(|large| large.kept().is_some()) {
            light_box.tool(IconName::ExternalLink, texts.picture_elsewhere, elsewhere)
        } else {
            light_box
        };
        light_box
            .on_move(on(|view, to, cx| {
                (view.gallery.at, view.gallery.copied) = (to, false);
                cx.notify();
            }))
            .on_close(move |window, cx| {
                view.update(cx, |view, cx| {
                    // Before the page is drawn again without its keys: the reading would end.
                    view.keys_to_reader(window, cx);
                    view.close_gallery(cx);
                })
                .ok();
            })
    }

    /// The picture shown gives way to the room to draw on it.
    pub(super) fn draw_on_large(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(large) = self.gallery.pictures.get(at) else {
            return;
        };
        match (large.waits, large.kept().cloned()) {
            (Some(id), _) => self.draw_on_waiting(id, cx),
            (None, Some(image)) => self.draw_on(&image, large.name.clone(), cx),
            (None, None) => {}
        }
    }

    pub(super) fn copy_picture(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(large) = self.gallery.pictures.get(at) else {
            return;
        };
        match large.to_copy() {
            Ok(picture) => {
                cx.write_to_clipboard(ClipboardItem::new_image(&picture));
                self.gallery.copied = true;
            }
            Err(reason) => crate::panel::light(reason, cx),
        }
        cx.notify();
    }
}
