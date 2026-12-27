//! The pictures of a conversation large over the window: opened from one of them, gone through from the first to the
//! last. Schimmer's light box zooms and moves them; which there are, and when it closes, is the window's word.

use glut::images::Image;
use gpui_kit::assets::IconName;
use gpui_kit::*;
use schimmer::parts::LightBox;

use super::{GlutWindow, talk_of};
use crate::pictures;
use crate::talk::Talk;
use crate::texts::{fill, t};

/// A picture as the owner knows it.
struct Large {
    image: Image,
    /// What a screen reader calls it.
    says: SharedString,
    /// What stands under it: its name, where it has one, its size, and how large its file is.
    caption: SharedString,
}

impl Large {
    /// A picture of the conversation, by the number the model knows it by.
    fn of_talk(image: &Image, name: Option<&str>) -> Self {
        let number = fill(t().picture, &[("n", &image.number)]);
        let says = match name {
            Some(name) => format!("{number}, {name}"),
            None => number.clone(),
        };
        Self::new(image, says, name.unwrap_or(&number))
    }

    fn new(image: &Image, says: impl Into<SharedString>, name: &str) -> Self {
        Self {
            image: image.clone(),
            says: says.into(),
            caption: format!("{name} · {}", pictures::detail(image)).into(),
        }
    }
}

/// What the light box holds. Closed it keeps its pictures, for it fades out.
#[derive(Default)]
pub(super) struct Gallery {
    pictures: Vec<Large>,
    at: usize,
    open: bool,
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
        let at = all.iter().position(|large| large.image == *image);
        let at = at.unwrap_or_else(|| {
            // One that stands nowhere else, in a subagent's own steps, is looked at by itself.
            all = vec![Large::of_talk(image, None)];
            0
        });
        self.open_gallery(all, at, cx);
    }

    /// Shows the picture `id`, which waits over the field, large among those that wait with it.
    pub(super) fn show_waiting(&mut self, id: u64, cx: &mut Context<Self>) {
        let names = pictures::names(&self.pictures).into_iter();
        let all = self.pictures.iter().zip(names).map(|(picture, name)| {
            let name = name.unwrap_or_else(|| t().picture_pasted.to_owned());
            Large::new(&picture.image, name.clone(), &name)
        });
        let all = all.collect();
        if let Some(at) = self.pictures.iter().position(|picture| picture.id == id) {
            self.open_gallery(all, at, cx);
        }
    }

    fn open_gallery(&mut self, pictures: Vec<Large>, at: usize, cx: &mut Context<Self>) {
        // A session's file names them: nothing but what Glut keeps is ever read.
        if self.behind_dialog(cx) || pictures.iter().any(|large| !pictures::kept(&large.image)) {
            return;
        }
        self.gallery = Gallery {
            pictures,
            at,
            open: true,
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
        gallery
            .pictures
            .iter()
            .fold(LightBox::new("gallery"), |light_box, large| {
                let caption = Some(large.caption.clone());
                light_box.picture(large.image.path.clone(), large.says.clone(), caption)
            })
            .open(gallery.open)
            .at(gallery.at)
            .tool(sign, copy, on(Self::copy_picture))
            .tool(
                IconName::ExternalLink,
                texts.picture_elsewhere,
                on(|view, at, cx| {
                    if let Some(large) = view.gallery.pictures.get(at) {
                        pictures::open(&large.image.path, cx);
                    }
                }),
            )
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

    fn copy_picture(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(large) = self.gallery.pictures.get(at) else {
            return;
        };
        match pictures::to_copy(&large.image) {
            Ok(picture) => {
                cx.write_to_clipboard(ClipboardItem::new_image(&picture));
                self.gallery.copied = true;
            }
            Err(reason) => crate::panel::light(reason, cx),
        }
        cx.notify();
    }
}
