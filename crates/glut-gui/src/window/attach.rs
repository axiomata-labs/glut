//! What the owner gives the field beside words: pictures from the clipboard, dropped on the conversation or picked in
//! the system's dialog wait over the field for the next message; a document goes in by its name once Glut looked at it
//! (`glut_app::given`), any other file by its path, as `@` names it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use glut::documents::Documents;
use glut::images::Image;
use glut_app::given::{self, READING_MOST, Taken};
use glut_app::session::Parts;
use glut_app::text::{self, Tone};
use glut_app::{pasted, tr};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Paste;
use gpui_kit::*;
use schimmer::files::{self, Pick};
use schimmer::parts::{ChatAttachment, grown};
use schimmer::shell::Palette;

use super::overview::Stands;
use super::{GlutWindow, PageKind, Stage};
use crate::pictures::{self, Drawn, Given, Picture, Source};
use crate::steps::READING_WIDTH;
use crate::texts::{fill, t};
use crate::{asks, look, panel};

/// The width of the edge round the conversation while files are held over it, px, and its corner.
const DROP_EDGE: f32 = 2.;
const DROP_CORNER: f32 = 18.;
/// How strongly that edge shows.
const DROP_INK: f32 = 0.5;
/// The room a picture takes over the field, with that round it, px.
const PICTURE_HIGH: f32 = 50.;
const PICTURE_WIDE: f32 = 230.;
/// The most cells of what is written that a resting field shows.
const RESTING_CELLS: usize = 60;

/// A picture or a document being read, or a picture painted with what the owner drew on it; dropped, it is not waited
/// for any more.
pub(super) struct Coming {
    pub id: u64,
    pub name: Option<String>,
    pub drawn: Option<Drawn>,
    pub _task: Task<()>,
}

impl GlutWindow {
    /// Pictures over the field again, for the next message.
    pub(super) fn take_in(&mut self, mut pictures: Vec<Picture>) {
        pictures.append(&mut self.pictures);
        self.pictures = pictures;
    }

    /// The conversation `page`, which takes files let go over it and pictures pasted into its field.
    pub(super) fn takes_files(&self, page: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let edge = Palette::of(cx).ink.opacity(DROP_INK);
        div()
            .id("takes-files")
            .size_full()
            .rounded(grown(DROP_CORNER))
            .border(px(DROP_EDGE))
            .border_color(transparent_black())
            .drag_over::<ExternalPaths>(move |page, _, _, _| {
                page.border_dashed().border_color(edge)
            })
            // After a key GPUI takes nothing for hovered until the mouse moves, and does not count a file held over the
            // window as that: dropped right after typing it would land nowhere.
            .on_drag_move::<ExternalPaths>(|held, window, cx| {
                if window.last_input_was_keyboard() {
                    let moved = held.event.clone();
                    window.defer(cx, move |window, cx| {
                        window.dispatch_event(PlatformInput::MouseMove(moved), cx);
                    });
                }
            })
            .on_drop(cx.listener(|view, paths: &ExternalPaths, window, cx| {
                view.given(Given::of(paths.paths()), window, cx);
            }))
            .capture_action(cx.listener(|view, _: &Paste, window, cx| {
                // Text goes the field's own way.
                if view.input.focus_handle(cx).is_focused(window)
                    && let Some(given) = cx
                        .read_from_clipboard()
                        .and_then(|held| pictures::pasted(held, view.user_home().as_deref()))
                {
                    view.given(given, window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(page)
            .into_any_element()
    }

    /// The system's dialog, to pick pictures or other files.
    pub(super) fn pick_files(&mut self, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        files::open(&Pick::file().many(), cx, move |answer, cx| match answer {
            Ok(Some(paths)) => {
                view.update(cx, |view, cx| {
                    view.in_window(cx, move |view, window, cx| {
                        view.given(Given::of(&paths), window, cx);
                    });
                })
                .ok();
            }
            Ok(None) => {}
            Err(err) => panel::grave(err.to_string(), cx),
        });
    }

    /// Takes what the owner gave the field.
    pub(super) fn given(&mut self, given: Given, window: &mut Window, cx: &mut Context<Self>) {
        let Stage::Talking(live) = &self.stage else {
            return;
        };
        let folder = live.folder.clone();
        let paths: String = given
            .paths
            .iter()
            .map(|path| text::clean(&pasted::mention(path, &folder)))
            .collect();
        if !paths.is_empty() {
            self.names_in_field(&paths, window, cx);
        }
        self.input.focus_handle(cx).focus(window, cx);
        self.read_pictures(given.pictures, cx);
        self.read_documents(given.documents, cx);
        cx.notify();
    }

    /// Puts `mention` into the message where the cursor stands, a word of its own.
    fn names_in_field(&mut self, mention: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.block_goes(cx);
        self.input.update(cx, |field, cx| {
            let (before, at) = (field.value(), field.cursor());
            let joined = before[..at].chars().last().is_none_or(char::is_whitespace);
            let joint = if joined { "" } else { " " };
            field.insert(format!("{joint}{mention}"), window, cx);
        });
        self.typed(cx);
    }

    /// Has Glut look at the documents off the window's thread: each is named in the message once it did.
    fn read_documents(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        for path in paths {
            let id = asks::number();
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned());
            let looked = self.look_at(path, given::take, cx);
            let task = cx.spawn(async move |this, cx| {
                if let Some(taken) = looked.await {
                    this.update(cx, |view, cx| view.document_read(id, taken, cx))
                        .ok();
                }
            });
            self.being_read.push(Coming {
                id,
                name: name.map(|name| text::clean(&name)),
                drawn: None,
                _task: task,
            });
        }
    }

    /// Has Glut look at the document at `path` for the session in the window, as `looks` does; `None` where there is
    /// none.
    fn look_at(
        &mut self,
        path: PathBuf,
        looks: fn(&Parts, Option<bool>, &Path) -> Taken,
        cx: &mut Context<Self>,
    ) -> Task<Option<Taken>> {
        let Some(live) = self.live() else {
            return Task::ready(None);
        };
        let (parts, images) = (Arc::clone(&live.parts), live.engine.images);
        let executor = cx.background_executor().clone();
        cx.background_spawn(async move {
            let of = Arc::clone(&parts);
            let at = path.clone();
            let looks = executor.spawn(async move { looks(&of, images, &at) });
            let looked = looks.with_timeout(READING_MOST, &executor).await;
            Some(looked.unwrap_or_else(|_| Taken::unread(&parts, &path, tr!(attachment_slow))))
        })
    }

    /// Glut looked at document `id`: its name goes into the message it was given to, and what it is stands in that
    /// session's conversation.
    fn document_read(&mut self, id: u64, taken: Taken, cx: &mut Context<Self>) {
        let Some((of, _)) = self.came(id) else {
            return;
        };
        let live = match &of {
            Some(of) => self.live_of(of),
            None => self.live(),
        };
        let Some(live) = live else { return };
        let taken = taken.given_to(&live.parts);
        self.says_what_it_is(of.as_deref(), &taken, cx);
        let mention = text::clean(&taken.mention);
        match of {
            Some(of) => self.sides.names_in(&of, &mention),
            None => self.in_window(cx, move |view, window, cx| {
                view.names_in_field(&mention, window, cx);
            }),
        }
    }

    /// Says in the session `of`, the window's own for `None`, what Glut found looking at a document.
    fn says_what_it_is(&mut self, of: Option<&str>, taken: &Taken, cx: &mut Context<Self>) {
        let live = match of {
            Some(of) => self.live_of(of),
            None => self.live(),
        };
        if let Some(live) = live {
            let (says, tone) = taken.said(live.engine.model_name());
            live.talk.say(says, tone);
        }
        cx.notify();
    }

    /// The owner chose the file `path` of the session's folder from the list of `@`: of a document Glut says at once
    /// what it is.
    pub(super) fn chose_file(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some(live) = self.live() else {
            return;
        };
        let path = live.parts.config.cwd.join(path);
        if !pasted::is_document(&path) {
            return;
        }
        let of = live.kept.id.clone();
        let looked = self.look_at(path, given::look_at, cx);
        cx.spawn(async move |this, cx| {
            if let Some(taken) = looked.await {
                this.update(cx, |view, cx| {
                    view.says_what_it_is(Some(&of), &taken, cx);
                })
                .ok();
            }
        })
        .detach();
    }

    /// Keeps those of `documents`, of the session left, that what stands in the field names.
    pub(super) fn names_along(&mut self, documents: &Documents, cx: &App) {
        self.along.splice(0..0, documents.list());
        self.still_along(cx);
    }

    /// Lets go of what the field no longer names: a document of the same name in the next message is another.
    pub(super) fn still_along(&mut self, cx: &App) {
        if !self.along.is_empty() {
            let words = self.field_words(cx);
            self.along.retain(|given| words.contains(&given.address()));
        }
    }

    /// `words` as the owner sends them to the session in the window, which has the documents they name from here on.
    pub(super) fn takes_along(&mut self, words: String) -> String {
        let along = std::mem::take(&mut self.along);
        let Some(live) = self.live() else {
            return words;
        };
        let names = given::comes_along(&words, along, live.parts.tools.documents());
        given::renamed(&words, &names)
    }

    /// Takes out what was being read as `id`, and the session it is for where the window left that meanwhile. `None`:
    /// the owner took it back.
    fn came(&mut self, id: u64) -> Option<(Option<String>, Coming)> {
        match self.being_read.iter().position(|one| one.id == id) {
            Some(at) => Some((None, self.being_read.remove(at))),
            // Given to a session the window left meanwhile, it stays that one's.
            None => {
                let (of, coming) = self.sides.read_for(id)?;
                Some((Some(of), coming))
            }
        }
    }

    /// Reads and keeps the pictures off the window's thread; each stands over the field as it comes, in the order they
    /// were given.
    fn read_pictures(&mut self, sources: Vec<Source>, cx: &mut Context<Self>) {
        for source in sources {
            let (id, name, home) = (asks::number(), source.name(), self.home.clone());
            let task = self.read_as(id, move || source.keep(&home), cx);
            self.being_read.push(Coming {
                id,
                name: name.map(|name| text::clean(&name)),
                drawn: None,
                _task: task,
            });
        }
    }

    /// Paints what the owner drew off the window's thread; the picture stands over the field as number `id` then.
    pub(super) fn read_marked(&mut self, id: u64, drawn: Drawn, cx: &mut Context<Self>) {
        let (paints, home) = (drawn.clone(), self.home.clone());
        let task = self.read_as(id, move || paints.keep(&home), cx);
        self.being_read.push(Coming {
            id,
            name: Some(drawn.called()),
            drawn: Some(drawn),
            _task: task,
        });
        cx.notify();
    }

    /// Has `keep` make picture `id` in the background.
    fn read_as(
        &self,
        id: u64,
        keep: impl FnOnce() -> Result<Image, String> + Send + 'static,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let executor = cx.background_executor().clone();
        let read = cx
            .background_spawn(async move { keep() })
            .with_timeout(READING_MOST, &executor);
        cx.spawn(async move |this, cx| {
            let kept = read
                .await
                .unwrap_or_else(|_| Err(tr!(attachment_slow).into()));
            this.update(cx, |view, cx| view.picture_read(id, kept, cx))
                .ok();
        })
    }

    /// Picture `id` was read, or why not.
    fn picture_read(&mut self, id: u64, kept: Result<Image, String>, cx: &mut Context<Self>) {
        let Some((of, Coming { name, drawn, .. })) = self.came(id) else {
            return;
        };
        cx.notify();
        let live = match &of {
            Some(of) => self.live_of(of),
            None => self.live(),
        };
        let called = name.as_deref().unwrap_or(t().picture_pasted);
        let image = match kept {
            Ok(image) => Some(image),
            Err(reason) => {
                if let Some(live) = live {
                    let reason = text::clean(&reason);
                    let says = match &drawn {
                        Some(_) => fill(
                            t().marks_unpainted,
                            &[("name", &called), ("reason", &reason)],
                        ),
                        None => format!("{called}: {reason}"),
                    };
                    live.talk.say(says, Tone::Fault);
                }
                None
            }
        };
        if image.is_some()
            && let Some(live) = match &of {
                Some(of) => self.live_of(of),
                None => self.live(),
            }
            && live.engine.images == Some(false)
        {
            let model = text::clean(live.engine.model_name());
            let says = tr!(image_unseen, image = called, model = model);
            live.talk.say(says, Tone::Heed);
        }
        let (name, image) = match (&drawn, image) {
            // What was drawn is not lost with it: it waits on the picture as it was.
            (Some(drawn), None) => (drawn.name.clone(), Some(drawn.under.clone())),
            (_, image) => (name, image),
        };
        let picture = image.map(|image| Picture {
            id,
            name,
            image,
            drawn,
        });
        match (of, picture) {
            (Some(of), picture) => self.sides.picture_for(&of, picture),
            (None, Some(picture)) => {
                let at = self.pictures.partition_point(|before| before.id < id);
                self.pictures.insert(at, picture);
            }
            (None, None) => {}
        }
    }

    /// The pictures over the field, and those still being read: as many as leave the field and the conversation their
    /// room, the rest a press away.
    pub(super) fn waiting_pictures(&self, cx: &mut Context<Self>) -> Vec<ChatAttachment> {
        let texts = t();
        let names = pictures::names(&self.pictures);
        let mut shown: Vec<ChatAttachment> = self
            .pictures
            .iter()
            .zip(names)
            .map(|(picture, name)| {
                let (id, view) = (picture.id, cx.entity().downgrade());
                let opens = view.clone();
                let name = name.unwrap_or_else(|| texts.picture_pasted.to_owned());
                ChatAttachment::new(("picture", id), name)
                    .detail(pictures::detail(&picture.image))
                    .picture(picture.image.path.clone())
                    .on_open(move |_, cx| {
                        opens.update(cx, |view, cx| view.show_waiting(id, cx)).ok();
                    })
                    .on_remove(texts.picture_remove, move |_, cx| {
                        view.update(cx, |view, cx| {
                            view.pictures.retain(|picture| picture.id != id);
                            cx.notify();
                        })
                        .ok();
                    })
            })
            .collect();
        shown.extend(self.being_read.iter().map(|coming| {
            let (id, view) = (coming.id, cx.entity().downgrade());
            let name = coming.name.clone();
            let name = name.unwrap_or_else(|| texts.picture_pasted.to_owned());
            ChatAttachment::new(("picture-reading", id), name)
                .detail(texts.picture_reading)
                .icon(IconName::File)
                .on_remove(texts.picture_remove, move |_, cx| {
                    view.update(cx, |view, cx| {
                        view.being_read.retain(|coming| coming.id != id);
                        cx.notify();
                    })
                    .ok();
                })
        }));
        let (all, most) = (shown.len(), self.most_pictures(cx));
        if all <= most {
            return shown;
        }
        let page = most - 1;
        let from = if self.pictures_from < all {
            self.pictures_from
        } else {
            0
        };
        let mut shown: Vec<_> = shown.into_iter().skip(from).take(page).collect();
        let view = cx.entity().downgrade();
        let others = all - shown.len();
        shown.push(
            ChatAttachment::new(
                "pictures-more",
                fill(texts.pictures_more, &[("n", &others)]),
            )
            .icon(IconName::ChevronRight)
            .on_open(move |_, cx| {
                view.update(cx, |view, cx| {
                    view.pictures_from = if from + page < all { from + page } else { 0 };
                    cx.notify();
                })
                .ok();
            }),
        );
        shown
    }

    /// How many of them have room over the field: a quarter of the window, never fewer than two.
    pub(super) fn most_pictures(&self, cx: &App) -> usize {
        let scale = look::reading_scale(cx);
        let wide = self.page_width.min(READING_WIDTH * scale);
        let times = |room: f32, one: f32| (room / (one * scale)).floor().max(1.);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a few, and never less than one"
        )]
        let most = (times(self.height / 4., PICTURE_HIGH) * times(wide, PICTURE_WIDE)) as usize;
        most.max(2)
    }

    /// While a question stands the field has no keys and is in nobody's way: what is written in it, and the pictures
    /// over it, stand in one line, so the question has the room to be read.
    pub(super) fn rest_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asks = !self.letter_stands()
            && matches!(&self.stage, Stage::Talking(live) if !live.asks.is_empty());
        let written = self.input.read(cx).value();
        let pictures = self.pictures.len() + self.being_read.len();
        let long = written.contains('\n') || text::text_width(&written) > RESTING_CELLS;
        self.rests = asks && (long || pictures > 0);
        if !self.rests {
            return;
        }
        let line = text::cut(
            &text::clean(written.trim()).replace('\n', " "),
            RESTING_CELLS,
        );
        let line = if pictures > 0 {
            let pictures = fill(t().pictures_rest, &[("n", &pictures)]);
            format!("{pictures}  {line}").trim_end().to_owned()
        } else {
            line
        };
        if self.resting.read(cx).value() != line {
            self.resting
                .update(cx, |field, cx| field.set_value(line, window, cx));
        }
    }

    /// Whether ⌘V is meant for the field though nothing has the keys: after a click on the conversation, say.
    pub(super) fn pastes(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let talks = self.page == PageKind::Conversation
            && (matches!(&self.stage, Stage::Talking(live) if live.asks.is_empty())
                || self.letter_stands());
        if key.key != "v"
            || key.modifiers != Modifiers::secondary_key(cx)
            || !talks
            || self.input.focus_handle(cx).is_focused(window)
            || self.finds(window, cx)
            || self.panel.read(cx).takes_keys(window, cx)
            || self.writes_todo(window, cx)
            || self.seeks(window, cx)
            || self.overview_stands(cx) == Stands::Over
        {
            return false;
        }
        let Some(clipboard) = cx.read_from_clipboard() else {
            return false;
        };
        let text = clipboard.text();
        if let Some(given) = pictures::pasted(clipboard, self.user_home().as_deref()) {
            self.given(given, window, cx);
        } else if let Some(text) = text {
            self.block_goes(cx);
            self.input.update(cx, |field, cx| {
                field.focus_handle(cx).focus(window, cx);
                field.insert(text, window, cx);
            });
            self.typed(cx);
        }
        true
    }

    /// The owner's own folder, which `~` in a pasted path means.
    fn user_home(&self) -> Option<std::path::PathBuf> {
        std::env::home_dir()
    }
}
