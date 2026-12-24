//! The Changes page (T17): the files a change touched beside it, one file's change with what the owner can do to each
//! part of it — put it back, or comment on it, both read by Glut with their next message —, and the single steps below.
//! What it holds is `crate::changes`'.

use std::cell::Cell;
use std::ops::Range;
use std::sync::Arc;

use glut_app::rewind;
use glut_app::said::Step;
use glut_app::text::Tone;
use glut_app::{review, text, tr};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{
    Change, Check, DiffRow, DiffView, DiffWords, HunkAction, Key, Notice, NoticeTone, ScrollArea,
    Tabs, TabsLook, TextField, grown,
};
use schimmer::shell::{Palette, Slab, text_scale};

use super::commands::{How, Question};
use super::{GAP, GlutWindow, PAD, PILL_ROOM, PageKind, Stage, centred, mono_of};
use crate::changes::{self, Among, Changes, File, Of, State, Writing};
use crate::live::{Back, Live, Putting, Undo, Work};
use crate::row::{ROW_GAP, ROW_PAD_X, Row};
use crate::texts::{fill, t};
use crate::{diffs, look};

/// The files' slab: its narrowest and its usual width, px.
const SIDE_MIN: f32 = 200.;
const SIDE_WIDTH: f32 = 280.;
/// The room of the sign before a file's name, px.
const SIGN: f32 = 14.;
/// The most cells of the owner's message a line names a change by.
const SINCE_CELLS: usize = 60;
/// What is said of a part stands under its first change, where that ends within so many rows; else under its first row,
/// by the key that was pressed.
const NEAR: usize = 14;
/// The room round what stands under a part, and its corner, px.
const NOTE_PAD: f32 = 10.;
const NOTE_CORNER: f32 = 12.;
/// The width of the window's field for a word about a part, px.
const NOTE_WIDTH: f32 = 520.;
/// The most files, or steps, the list draws at once.
const MOST_ROWS: usize = 200;
/// How much sooner a file's folder gives way than its name does.
const FOLDER_SHRINK: f32 = 1000.;
/// The keys that go from file to file.
const NEXT_KEYS: &str = "alt-right";
const PREVIOUS_KEYS: &str = "alt-left";

/// `+12 −3`, the lines that came and went, in their colours; the signs say it without them.
fn counted((added, removed): (usize, usize), palette: &Palette) -> Div {
    let one = |sign: &str, count: usize, ink: Hsla| {
        (count > 0).then(|| div().text_color(ink).child(format!("{sign}{count}")))
    };
    h_flex()
        .flex_none()
        .gap(grown(4.))
        .text_xs()
        .line_height(relative(1.8))
        .children(one("+", added, palette.success))
        .children(one("−", removed, palette.danger))
}

/// A file's name, and the folder it lies in.
fn parted(path: &str) -> (String, String) {
    let path = text::clean(path);
    match path.rsplit_once('/') {
        Some((folder, name)) => (name.to_owned(), folder.to_owned()),
        None => (path, String::new()),
    }
}

/// The owner's message as a line names it.
fn since(prompt: &str) -> String {
    text::cut(&text::clean(prompt).replace('\n', " "), SINCE_CELLS)
}

impl GlutWindow {
    /// The session's changes, for its page; another session's begin anew.
    fn changes_of(&mut self) -> Option<&mut Changes> {
        let Stage::Talking(live) = &self.stage else {
            return None;
        };
        if self.changes.session != live.kept.id {
            self.changes = Changes::of(live.kept.id.clone());
        }
        Some(&mut self.changes)
    }

    /// Reads what changed anew, off the window's thread, where the page shows it; once more where something changes
    /// while it is read.
    pub(super) fn read_changes(&mut self, cx: &mut Context<Self>) {
        if self.page != PageKind::Changes || self.changes_of().is_none() {
            return;
        }
        let Stage::Talking(live) = &self.stage else {
            return;
        };
        if std::mem::replace(&mut self.changes.reading, true) {
            self.changes.stale = true;
            return;
        }
        let (parts, marks) = (Arc::clone(&live.parts), live.kept.marks.clone());
        let wrote = changes::wrote(&live.kept.conversation);
        let (session, of) = (live.kept.id.clone(), self.changes.of.clone());
        cx.spawn(async move |view, cx| {
            let asked = of.clone();
            let read = cx
                .background_spawn(async move { changes::read(&parts, &marks, &asked, wrote) })
                .await;
            view.update(cx, |view, cx| {
                if view.changes.session != session {
                    return;
                }
                view.changes.reading = false;
                let current = view.changes.of == of;
                if current {
                    view.changes.take(read.0, read.1);
                }
                if std::mem::take(&mut view.changes.stale) || !current {
                    view.read_changes(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Turns to the changes, showing those `of`.
    pub(super) fn show_changes(&mut self, of: Of, cx: &mut Context<Self>) {
        let Some(changes) = self.changes_of() else {
            return;
        };
        if changes.of != of {
            changes.turn(of);
        }
        if self.page == PageKind::Changes {
            self.read_changes(cx);
        } else {
            self.turn_to(PageKind::Changes, cx);
        }
        cx.notify();
    }

    /// The files' slab beside the page.
    pub(super) fn changes_side(&self, cx: &mut Context<Self>) -> Slab {
        let (texts, palette) = (t(), Palette::of(cx));
        let view = cx.entity().downgrade();
        let changes = &self.changes;
        let (picking, folding) = (view.clone(), view.clone());
        let chosen = match changes.of {
            Of::Turn => 0,
            Of::Session => 1,
            // A single step is neither: its row below is the chosen one.
            Of::Step(_) => 2,
        };
        let whose = [texts.changes_turn, texts.changes_session];
        let scope = Tabs::new("changes-scope", whose)
            .name(texts.changes_scope)
            .look(TabsLook::Pills)
            .chosen(chosen)
            .on_pick(move |at, _, cx| {
                let of = if at == 0 { Of::Turn } else { Of::Session };
                picking
                    .update(cx, |view, cx| view.show_changes(of, cx))
                    .ok();
            });
        let more = |count: usize| {
            (count > 0).then(|| {
                div()
                    .px(grown(ROW_PAD_X))
                    .text_xs()
                    .text_color(palette.quiet)
                    .child(fill(texts.changes_more, &[("n", &count)]))
            })
        };
        let all = changes.files().len();
        let shown = near(all, changes.chosen().map_or(0, |(at, _)| at));
        let (over, under) = (more(shown.start), more(all - shown.end));
        let files = changes.files()[shown.clone()]
            .iter()
            .zip(shown)
            .map(|(file, at)| {
                let (name, about) = parted(&file.diff.path);
                let counts = file.diff.added_removed();
                let state = if file.diff.created {
                    Some(texts.changes_new)
                } else if file.diff.deleted {
                    Some(texts.changes_gone)
                } else {
                    None
                };
                let seen = changes.is_seen(file);
                let spoken = [
                    Some(text::clean(&file.diff.path)),
                    state.map(str::to_owned),
                    Some(format!("+{} −{}", counts.0, counts.1)),
                    seen.then(|| texts.changes_seen.to_owned()),
                ];
                let about = [state.unwrap_or_default().to_owned(), about]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
                Row::new(
                    format!("changed-file-{at}"),
                    name,
                    &view,
                    move |view, cx| {
                        view.changes.choose(at);
                        cx.notify();
                    },
                )
                .about(about)
                .spoken(spoken.into_iter().flatten().collect::<Vec<_>>().join(", "))
                .seen(seen)
                .chosen(changes.chosen().is_some_and(|(chosen, _)| chosen == at))
                .child(counted(counts, &palette))
                .children(seen.then(|| {
                    svg()
                        .flex_none()
                        .size(grown(SIGN))
                        .mt(grown(2.))
                        .path(IconName::Check.path())
                        .text_color(palette.quiet)
                }))
            });
        let chosen_step = changes.steps.iter().position(|step| match &changes.of {
            Of::Step(of) => of == step,
            _ => false,
        });
        let shown = near(changes.steps.len(), chosen_step.unwrap_or_default());
        let (newer, older) = (more(shown.start), more(changes.steps.len() - shown.end));
        let steps = changes.steps[shown].iter().map(|step| {
            let name = fill(texts.changes_step, &[("n", &step.turn)]);
            let about = since(&step.prompt);
            let of = Of::Step(step.clone());
            let chosen = changes.of == of;
            Row::new(
                format!("changed-step-{}-{}", step.run, step.turn),
                name.clone(),
                &view,
                move |view, cx| view.show_changes(of.clone(), cx),
            )
            .spoken(format!("{name}, {about}"))
            .about(about)
            .chosen(chosen)
        });
        let heading = |words: &'static str| {
            div()
                .px(grown(ROW_PAD_X))
                .pt(grown(ROW_GAP))
                .text_xs()
                .text_color(palette.quiet)
                .child(words)
        };
        let list = v_flex()
            .w_full()
            .gap(grown(2.))
            .when(!changes.files().is_empty(), |list| {
                list.child(heading(texts.changes_files))
            })
            .children(over)
            .children(files)
            .children(under)
            .when(!changes.steps.is_empty(), |list| {
                list.child(heading(texts.changes_steps))
            })
            .children(newer)
            .children(steps)
            .children(older);
        let content = v_flex()
            .size_full()
            .gap(px(GAP))
            .py(px(PAD))
            .child(scope)
            .child(div().flex_1().min_h_0().child(ScrollArea::new(
                "changes-list",
                texts.changes_files,
                list,
            )));
        let scale = text_scale(cx);
        Slab::new("changes-side", content)
            .min(SIDE_MIN * scale)
            .grow(0.)
            .width(Some(SIDE_WIDTH * scale))
            .folds(texts.changes_files)
            .folded(changes.folded.unwrap_or(self.narrow))
            .on_fold(move |folded, _, cx| {
                folding
                    .update(cx, |view, cx| {
                        view.changes.folded = Some(folded);
                        cx.notify();
                    })
                    .ok();
            })
    }

    /// The page: the chosen file's change.
    pub(super) fn changes_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        if self.changes_of().is_none() {
            return centred(texts.changes_no_session);
        }
        let rows = self.changes.lay_out();
        let shown = match &self.changes.state {
            State::Reading => centred(texts.changes_reading),
            State::Nothing(why) => centred(why.clone()),
            State::Found(_) => match self.changes.chosen() {
                Some((at, file)) => v_flex()
                    .size_full()
                    .gap(px(GAP))
                    .child(self.file_head(file, cx))
                    .children(self.of_the_file(file, cx))
                    .child(
                        div()
                            .debug_selector(|| "change-page".into())
                            .flex_1()
                            .min_h_0()
                            .child(self.file_change(at, file, rows, cx)),
                    )
                    .into_any_element(),
                None => centred(texts.changes_same),
            },
        };
        // The slab has its own edge, and the pill lies on it: a low window has no more to give away.
        let (pad, room) = if self.low {
            (0., PILL_ROOM / 2.)
        } else {
            (PAD, PILL_ROOM)
        };
        let page = v_flex()
            .size_full()
            .px(px(PAD))
            .pt(px(pad))
            .pb(px(room))
            .gap(px(GAP))
            .child(div().flex_1().min_h_0().child(shown))
            .children(self.changes_foot(cx));
        look::reading(page, cx).into_any_element()
    }

    /// The file's name, where it stands in the change, and what can be done to all of it.
    fn file_head(&self, file: &File, cx: &mut Context<Self>) -> AnyElement {
        let (texts, palette) = (t(), Palette::of(cx));
        let changes = &self.changes;
        let (name, folder) = parted(&file.diff.path);
        let state = if file.diff.created {
            Some(texts.changes_new)
        } else if file.diff.deleted {
            Some(texts.changes_gone)
        } else {
            None
        };
        let path = h_flex()
            .min_w_0()
            .max_w_full()
            .flex_shrink(1.)
            .gap(grown(ROW_GAP))
            .child(
                h_flex()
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
                            .debug_selector(|| "change-name".into())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    ),
            )
            .children(state.map(|state| {
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(palette.quiet)
                    .child(state)
            }))
            .child(counted(file.diff.added_removed(), &palette));
        let go = |forward: bool| {
            let to = changes.beside(forward);
            let (id, icon, label, keys) = if forward {
                (
                    "next-file",
                    IconName::ChevronRight,
                    texts.changes_next,
                    NEXT_KEYS,
                )
            } else {
                (
                    "previous-file",
                    IconName::ChevronLeft,
                    texts.changes_previous,
                    PREVIOUS_KEYS,
                )
            };
            Key::icon_only(id, icon, label)
                .quiet()
                .small()
                .tooltip_keys(keys)
                .disabled(to.is_none())
                .on_click(cx.listener(move |view, _, _, cx| view.go_file(forward, cx)))
        };
        let (previous, next) = (go(false), go(true));
        let of_step = matches!(changes.of, Of::Step(_));
        let seen = (!of_step).then(|| {
            let view = cx.entity().downgrade();
            Check::new("file-seen", texts.changes_seen)
                .ticked(changes.is_seen(file))
                .on_click(move |seen, _, cx| {
                    view.update(cx, |view, cx| view.see_file(*seen, cx)).ok();
                })
        });
        // A change cut in this file is not all there: its parts go back one by one.
        let whole = !file.diff.hunks.is_empty() && file.diff.note.is_none();
        let back = (!of_step && whole).then(|| {
            Key::new("file-back", texts.changes_back_file)
                .quiet()
                .small()
                .on_click(
                    cx.listener(|view, _, window, cx| view.write_about(None, true, window, cx)),
                )
        });
        let restore = match &changes.of {
            Of::Step(step) => {
                let step = step.clone();
                let key = Key::new("step-back", texts.changes_restore)
                    .small()
                    .on_click(cx.listener(move |view, _, _, cx| view.ask_step(step.clone(), cx)));
                Some(div().debug_selector(|| "step-back".into()).child(key))
            }
            _ => None,
        };
        let State::Found(found) = &changes.state else {
            return div().into_any_element();
        };
        let named = since(&found.since);
        let mut line = match &changes.of {
            Of::Step(step) => fill(
                texts.changes_step_of,
                &[("n", &step.turn), ("since", &named)],
            ),
            _ => fill(texts.changes_since, &[("since", &named)]),
        };
        if !of_step {
            let progress = fill(
                texts.changes_progress,
                &[("done", &changes.seen()), ("all", &changes.files().len())],
            );
            line = format!("{line} · {progress}");
        }
        // A low window has the room for the change itself, and for what is written about it.
        if self.low && changes.writing_here().is_some() {
            return h_flex().w_full().child(path).into_any_element();
        }
        let go = h_flex().flex_none().child(previous).child(next);
        if self.low {
            let keys = h_flex().w_full().flex_wrap().gap(grown(ROW_GAP));
            return v_flex()
                .w_full()
                .child(h_flex().w_full().justify_between().child(path).child(go))
                .child(keys.children(seen).children(back).children(restore))
                .into_any_element();
        }
        v_flex()
            .w_full()
            .gap(grown(4.))
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .justify_between()
                    .gap(grown(ROW_GAP))
                    .child(path)
                    .child(
                        h_flex()
                            .max_w_full()
                            .flex_wrap()
                            .gap(grown(ROW_GAP))
                            .children(seen)
                            .children(back)
                            .children(restore)
                            .child(go),
                    ),
            )
            .child(div().text_xs().text_color(palette.quiet).child(line))
            .into_any_element()
    }

    /// What stands between the file's name and its change: that a change was cut, the word asked for before all of the
    /// file goes back.
    fn of_the_file(&self, file: &File, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let texts = t();
        let changes = &self.changes;
        let mut over = Vec::new();
        if matches!(&changes.state, State::Found(found) if found.cut) {
            over.push(
                Notice::new("changes-cut", NoticeTone::Warning, texts.changes_cut)
                    .into_any_element(),
            );
        }
        // In a low window a field under its part would be drawn over the page's edge.
        if let Some(writing) = changes.writing_here()
            && (writing.hunk.is_none() || self.low)
        {
            let about = if writing.overtaken() {
                Some(texts.changes_overtaken)
            } else if writing.part.is_some() || !writing.back {
                None
            } else if file.diff.created {
                Some(texts.changes_back_made)
            } else {
                Some(texts.changes_back_all)
            };
            over.push(note(
                &[],
                Some(Field {
                    low: self.low,
                    ..Field::of(writing, about)
                }),
                &cx.entity().downgrade(),
                &Palette::of(cx),
            ));
        }
        over
    }

    /// The change of `file`, number `at`, as `rows`.
    fn file_change(
        &self,
        at: usize,
        file: &File,
        rows: Arc<[DiffRow]>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let texts = t();
        if let Some(why) = file
            .diff
            .note
            .as_ref()
            .filter(|_| file.diff.hunks.is_empty())
        {
            return centred(text::clean(why));
        }
        let changes = &self.changes;
        let view = cx.entity().downgrade();
        let palette = Palette::of(cx);
        let name = fill(texts.changes_of, &[("path", &text::clean(&file.diff.path))]);
        let id = SharedString::from(format!("change-{}-{at}", changes.session));
        let words = diffs::words();
        let mut diff = DiffView::new(id, name, Arc::clone(&rows))
            .words(words.clone())
            .on_unfold({
                let view = view.clone();
                move |gap, way, _, cx| {
                    view.update(cx, |view, cx| {
                        view.changes.unfold(gap, way);
                        cx.notify();
                    })
                    .ok();
                }
            });
        if !matches!(changes.of, Of::Step(_)) {
            let told = view.clone();
            diff = diff
                .hunk_actions([HunkAction::Discard, HunkAction::Stage])
                .words(DiffWords {
                    discard: texts.changes_back.into(),
                    stage: texts.changes_comment.into(),
                    ..words
                })
                .on_hunk(move |hunk, action, window, cx| {
                    let back = action == HunkAction::Discard;
                    told.update(cx, |view, cx| {
                        view.write_about(Some(hunk), back, window, cx)
                    })
                    .ok();
                });
        }
        for hunk in 0..file.diff.hunks.len() {
            let comments = changes.comments_on(file, hunk).to_vec();
            let about_it = changes
                .writing_here()
                .filter(|writing| writing.hunk == Some(hunk));
            let writing = about_it
                .filter(|_| !self.low)
                .map(|writing| Field::of(writing, None));
            if let Some(writing) = about_it.filter(|_| self.low) {
                // Its field stands over the change: the part itself is to be seen.
                let row = under(&rows, hunk);
                diff = diff.current(row);
                if let Some(row) = row.filter(|_| writing.unseen.replace(false)) {
                    changes.place.reach(row);
                }
            }
            if comments.is_empty() && writing.is_none() {
                continue;
            }
            let Some(row) = under(&rows, hunk) else {
                continue;
            };
            if about_it.is_some_and(|writing| writing.unseen.replace(false)) {
                changes.place.reach(row);
            }
            let view = view.clone();
            diff = diff.insert(row, move |_, _| {
                note(&comments, writing.clone(), &view, &palette)
            });
        }
        diff.wraps(true).track(&changes.place).into_any_element()
    }

    /// What came of the last key, with the way back; and what Glut reads with the owner's next message, with the key
    /// that sends it now. A low window has one line for it all — and none while the owner writes about a part.
    fn changes_foot(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let texts = t();
        let Stage::Talking(live) = &self.stage else {
            return Vec::new();
        };
        let said = self.changes.said.as_ref().map(|(said, wrong)| {
            let tone = if *wrong {
                NoticeTone::Danger
            } else {
                NoticeTone::Info
            };
            (tone, said.clone())
        });
        let undo = live.undoes();
        let undo_key = undo.map(undo_key);
        let undo = undo.map(undone);
        let told = match live.told_waiting() {
            0 => None,
            told => Some(fill(texts.changes_told, &[("n", &told)])),
        };
        if !self.low {
            let said =
                said.map(|(tone, said)| Notice::new("changes-said", tone, said).into_any_element());
            let undo = live.undoes().map(|undo| self.undo_notice(undo, cx));
            let told = told.map(|told| {
                Notice::new("changes-told", NoticeTone::Info, told)
                    .action(
                        texts.changes_send,
                        cx.listener(|view, _, _, cx| view.send_told(cx)),
                    )
                    .into_any_element()
            });
            return [said, undo, told].into_iter().flatten().collect();
        }
        if self.changes.writing_here().is_some() && said.is_none() {
            return Vec::new();
        }
        let palette = Palette::of(cx);
        let ink = match said {
            Some((NoticeTone::Danger, _)) => palette.danger,
            _ => palette.quiet,
        };
        let back = undo_key.map(|key| {
            Key::new("changes-undo", key)
                .small()
                .on_click(cx.listener(|view, _, _, cx| view.undo_files(cx)))
        });
        let send = told.is_some().then(|| {
            Key::new("changes-send", texts.changes_send_short)
                .small()
                .on_click(cx.listener(|view, _, _, cx| view.send_told(cx)))
        });
        let line = said.map(|(_, said)| said).or(undo).or(told);
        line.map(|line| {
            h_flex()
                .debug_selector(|| "changes-line".into())
                .w_full()
                .gap(grown(ROW_GAP))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_xs()
                        .text_color(ink)
                        .child(line),
                )
                .children(back)
                .children(send)
                .into_any_element()
        })
        .into_iter()
        .collect()
    }

    /// That files went back, and the key that brings them to where they were.
    fn undo_notice(&self, undo: &Undo, cx: &mut Context<Self>) -> AnyElement {
        Notice::new("files-back", NoticeTone::Info, undone(undo))
            .action(
                undo_key(undo),
                cx.listener(|view, _, _, cx| view.undo_files(cx)),
            )
            // Put away, what went back before it can come back.
            .closable(
                t().close,
                cx.listener(|view, _, _, cx| {
                    if let Some(live) = view.live() {
                        live.undo.pop();
                    }
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    /// The same over the conversation's field, until the owner writes on.
    pub(super) fn undo_over(&self, live: &Live, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(self.undo_notice(live.undoes()?, cx))
    }

    /// Brings the files the owner had put back last to where they were before that.
    pub(super) fn undo_files(&mut self, cx: &mut Context<Self>) {
        let runtime = self.runtime.clone();
        let Stage::Talking(live) = &mut self.stage else {
            return;
        };
        cx.notify();
        if let Err(reason) = live.goes_back() {
            return self.not_now(reason);
        }
        let Some(undo) = live.undo.pop() else {
            return;
        };
        self.changes.said = None;
        match undo.back.clone() {
            Back::Folder(run) => {
                let _inside = runtime.enter();
                live.undo_folder(run, undo);
            }
            Back::File(before) => {
                let cwd = live.parts.config.cwd.clone();
                self.on_files(
                    cx,
                    None,
                    move || before.back(&cwd),
                    move |view, back, _| {
                        let Stage::Talking(live) = &mut view.stage else {
                            return;
                        };
                        match back {
                            Ok(()) => {
                                if let Some(told) = &undo.told {
                                    live.untell(told);
                                }
                                view.changes.said = Some((t().files_undone.to_owned(), false));
                            }
                            Err(reason) => {
                                let reason = text::clean(&reason);
                                live.talk.say(reason.clone(), Tone::Fault);
                                // Somebody's work since stays, and what went back before it can still come back.
                                if reason != tr!(review_changed_since) {
                                    live.may_undo(undo);
                                }
                                view.changes.said = Some((reason, true));
                            }
                        }
                    },
                );
            }
        }
    }

    /// Says why nothing goes back now, on the page the owner is on.
    fn not_now(&mut self, reason: String) {
        if self.page == PageKind::Conversation {
            self.say(reason, Tone::Fault);
        } else {
            self.changes.said = Some((reason, true));
        }
    }

    /// Does `work` with the session's files off the window's thread, nothing else beginning meanwhile, then takes in
    /// what `came` of it; where the window goes meanwhile, the model is `told` when the session goes on.
    fn on_files<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        told: Option<String>,
        work: impl FnOnce() -> Result<T, String> + Send + 'static,
        came: impl FnOnce(&mut Self, Result<T, String>, &mut Context<Self>) + 'static,
    ) {
        let Stage::Talking(live) = &mut self.stage else {
            return;
        };
        live.work = Some(Work::Restoring);
        let (ends, done) = std::sync::mpsc::channel();
        live.putting = Some(Putting { done, told });
        let session = live.kept.id.clone();
        let done = cx.background_spawn(async move {
            let done = work();
            ends.send(done.is_ok()).ok();
            done
        });
        cx.spawn(async move |view, cx| {
            let done = done.await;
            view.update(cx, |view, cx| {
                let runtime = view.runtime.clone();
                let Some(live) = view.live_of(&session) else {
                    return;
                };
                live.work = None;
                let putting = live.putting.take();
                let well = done.is_ok();
                live.frees(Some(Work::Restoring), well);
                // Behind the window the page has no part in it: only the model hears, and what waits goes on.
                if view.shown_session().is_none_or(|kept| kept.id != session) {
                    let Some(live) = view.live_of(&session) else {
                        return;
                    };
                    if let Some(told) = putting.and_then(|putting| putting.told).filter(|_| well) {
                        live.tell(told);
                    }
                    if well {
                        live.go_on_unseen(&runtime);
                    }
                    view.save_of(&session, cx);
                    return cx.notify();
                }
                came(view, done, cx);
                view.save(cx);
                view.read_changes(cx);
                if well {
                    view.go_on(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Sends what the owner did to the change, with a line of its own; while Glut works it waits for the turn's end.
    fn send_told(&mut self, cx: &mut Context<Self>) {
        self.turn_to(PageKind::Conversation, cx);
        // Without the pictures over the field: they wait for a message of their own.
        let words = t().changes_send_words.to_owned();
        self.deliver(words, Vec::new(), How::After, cx);
        cx.notify();
    }

    /// To the file after the chosen one, or the one before.
    pub(super) fn go_file(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(to) = self.changes.beside(forward) {
            self.changes.choose(to);
            cx.notify();
        }
    }

    fn see_file(&mut self, seen: bool, cx: &mut Context<Self>) {
        self.changes.see(seen);
        cx.notify();
    }

    /// Opens the field for a word about part `hunk` of the chosen file, or about all of it: why it goes `back`, or a
    /// comment.
    pub(super) fn write_about(
        &mut self,
        hunk: Option<usize>,
        back: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((path, part, among)) = self.changes.chosen().map(|(_, file)| {
            let part = hunk.and_then(|hunk| file.diff.hunks.get(hunk).cloned());
            let among = hunk.map(|hunk| Among::of(&file.diff, hunk));
            (file.diff.path.clone(), part, among.unwrap_or_default())
        }) else {
            return;
        };
        let texts = t();
        self.changes.set_aside(cx);
        let draft = self.changes.draft(&path, part.as_ref(), among, back);
        let asks = if back {
            texts.changes_why
        } else {
            texts.changes_what
        };
        let field = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(asks)
                .default_value(draft.unwrap_or_default())
        });
        let typed = cx.subscribe(&field, |view, _, event: &InputEvent, cx| {
            if let InputEvent::PressEnter { .. } = event {
                view.written(cx);
            }
        });
        field.focus_handle(cx).focus(window, cx);
        self.changes.note_keys = Some(field.focus_handle(cx));
        // After what was begun before.
        field.update(cx, |field, cx| {
            let end = field.value().len();
            field.set_selected_range(end..end, cx);
        });
        self.changes.said = None;
        self.changes.writing = Some(Writing {
            path,
            part,
            among,
            hunk,
            back,
            field,
            unseen: Cell::new(true),
            _typed: typed,
        });
        cx.notify();
    }

    /// Escape, or the key beside: nothing is done to the part. Whether something was being written.
    pub(super) fn drop_writing(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        let here = self.changes.writing_here().is_some();
        here && self.changes.writing.take().is_some()
    }

    /// The word about a part is written: the part goes back, or the comment is kept — for Glut to read with the owner's
    /// next message.
    pub(super) fn written(&mut self, cx: &mut Context<Self>) {
        let Some(writing) = self.changes.writing.take() else {
            return;
        };
        cx.notify();
        let words = writing.field.read(cx).value().trim().to_owned();
        if !writing.back && words.is_empty() {
            self.changes.writing = Some(writing);
            return;
        }
        let Stage::Talking(live) = &mut self.stage else {
            return;
        };
        let Some(file) = self
            .changes
            .files()
            .iter()
            .find(|file| file.diff.path == writing.path)
        else {
            return;
        };
        // The part as it was written about: where it reads otherwise by now, or nobody knows any more which of several
        // alike it was, nothing goes back.
        if writing.back && writing.overtaken() {
            self.changes.said = Some((tr!(review_changed_since).to_owned(), true));
            self.changes.writing = Some(writing);
            return;
        }
        let hunks = match &writing.part {
            Some(part) => writing
                .hunk
                .and_then(|hunk| file.diff.hunks.get(hunk).cloned())
                .map_or_else(|| vec![part.clone()], |hunk| vec![hunk]),
            None => file.diff.hunks.clone(),
        };
        let masks = live.parts.config.masks.as_ref();
        let (told, masked) =
            review::for_the_model(writing.back, &writing.path, &hunks, &words, masks);
        if !writing.back {
            live.tell(told);
            self.changes.said = masked.map(|said| (said, false));
            if let Some(hunk) = writing.hunk {
                self.changes.commented(hunk, &words);
            }
            return;
        }
        // The agent's own next write would meet a file that changed under it, and so would the owner's command.
        let waits = if live.busy() {
            Some(tr!(hunk_waits).to_owned())
        } else {
            live.goes_back().err()
        };
        if let Some(waits) = waits {
            self.changes.said = Some((waits, true));
            self.changes.writing = Some(writing);
            return;
        }
        let (path, fate) = (writing.path.clone(), file.diff.fate());
        let cwd = live.parts.config.cwd.clone();
        let store = live.parts.config.snapshots.clone();
        self.changes.said = None;
        let work = move || {
            // What goes may be the owner's own: the folder is kept as it is, for as long as snapshots are.
            if let Some(store) = store {
                review::keep_before(&store, &cwd)?;
            }
            review::put_back_in(&cwd, &path, &hunks, fate)
        };
        self.on_files(cx, Some(told.clone()), work, move |view, put, _| {
            let Stage::Talking(live) = &mut view.stage else {
                return;
            };
            match put {
                Ok(before) => {
                    live.tell(told.clone());
                    live.may_undo(Undo {
                        back: Back::File(before),
                        told: Some(told),
                        undone: false,
                    });
                    view.changes.said = masked.map(|said| (said, false));
                }
                Err(reason) => {
                    view.changes.said = Some((text::clean(&reason), true));
                    // The words stay, unless the owner began others meanwhile.
                    view.changes.writing.get_or_insert(writing);
                }
            }
        });
    }

    /// Asks before the files go back to before `step`: the owner's own edits since go with them.
    fn ask_step(&mut self, step: Step, cx: &mut Context<Self>) {
        let Stage::Talking(live) = &self.stage else {
            return;
        };
        let waits = if live.busy() {
            Some(tr!(files_wait).to_owned())
        } else {
            live.goes_back().err()
        };
        if let Some(waits) = waits {
            self.changes.said = Some((waits, true));
        } else if self.asking.is_none() && !self.quitting {
            self.ask_owner(Question::Step(step));
        }
        cx.notify();
    }

    /// The owner's answer to it.
    pub(super) fn step_answer(&mut self, back: bool, cx: &mut Context<Self>) {
        let Some(Question::Step(step)) = self.asking.take() else {
            return;
        };
        cx.notify();
        let runtime = self.runtime.clone();
        let Stage::Talking(live) = &mut self.stage else {
            return;
        };
        if !back {
            return;
        }
        if let Err(reason) = live.goes_back() {
            self.changes.said = Some((reason, true));
        } else {
            let told = rewind::step_back(step.turn, &step.prompt);
            let _inside = runtime.enter();
            live.restore(step.run, Some(step.turn), told);
        }
    }
}

/// The rows of a long list that are drawn: those round the chosen one, `at`.
fn near(count: usize, at: usize) -> Range<usize> {
    let from = at
        .saturating_sub(MOST_ROWS / 2)
        .min(count.saturating_sub(MOST_ROWS));
    from..(from + MOST_ROWS).min(count)
}

/// What is said of files that went back.
fn undone(undo: &Undo) -> String {
    match &undo.back {
        Back::Folder(_) if undo.undone => t().files_undone_since.to_owned(),
        Back::Folder(_) => t().files_back.to_owned(),
        Back::File(before) => fill(t().file_back, &[("path", &text::clean(before.path()))]),
    }
}

/// The key that takes `undo` back.
fn undo_key(undo: &Undo) -> &'static str {
    if undo.undone {
        t().files_since
    } else {
        t().undo
    }
}

/// The field for a word about a part, or about a whole file.
#[derive(Clone)]
struct Field {
    state: Entity<InputState>,
    back: bool,
    /// What the owner has to know before they answer.
    about: Option<&'static str>,
    /// All in one row, over the change.
    low: bool,
}

impl Field {
    fn of(writing: &Writing, about: Option<&'static str>) -> Self {
        Self {
            state: writing.field.clone(),
            back: writing.back,
            about,
            low: false,
        }
    }
}

/// The row under which stands what is said of part `hunk`: the last of its first change.
fn under(rows: &[DiffRow], hunk: usize) -> Option<usize> {
    let of_it = |row: &DiffRow| match row {
        DiffRow::Line(line) => (line.hunk == Some(hunk)).then_some(line.change),
        _ => None,
    };
    let first = rows.iter().position(|row| of_it(row).is_some())?;
    let part = rows[first..].iter().map_while(of_it).take(NEAR);
    let changed: Vec<bool> = part.map(|change| change != Change::Same).collect();
    let end = changed
        .iter()
        .position(|changed| *changed)
        .and_then(|from| Some(from + changed[from..].iter().position(|changed| !changed)?));
    Some(end.map_or(first, |end| first + end - 1))
}

/// What the owner said of a part, and the field where they write about it: why it goes back, or a comment.
fn note(
    comments: &[String],
    writing: Option<Field>,
    view: &WeakEntity<GlutWindow>,
    palette: &Palette,
) -> AnyElement {
    let texts = t();
    let quiet = palette.card_quiet;
    let low = writing.as_ref().is_some_and(|field| field.low);
    let field = writing.map(|field| {
        let (name, yes) = if field.back {
            (texts.changes_why, texts.changes_back)
        } else {
            (texts.changes_what, texts.changes_add)
        };
        let (dropping, doing) = (view.clone(), view.clone());
        let done = Key::new("note-done", yes)
            .small()
            .primary()
            .on_click(move |_, _, cx| {
                doing.update(cx, |view, cx| view.written(cx)).ok();
            });
        let cancel = if field.low {
            Key::icon_only("note-cancel", IconName::Close, texts.cancel)
        } else {
            Key::new("note-cancel", texts.cancel)
        };
        let cancel = cancel.small().quiet().on_click(move |_, _, cx| {
            dropping.update(cx, |view, cx| view.drop_writing(cx)).ok();
        });
        let words = TextField::new(&field.state).name(name);
        let about = field
            .about
            .map(|about| div().text_xs().text_color(quiet).child(about));
        let keys = h_flex().flex_none().justify_end().gap(grown(ROW_GAP));
        let keys = keys.child(cancel).child(done);
        let field = v_flex().gap(grown(ROW_GAP)).children(about);
        if low {
            let words = div().flex_1().min_w_0().child(words);
            return field.child(h_flex().gap(grown(ROW_GAP)).child(words).child(keys));
        }
        field.child(words).child(keys)
    });
    div()
        .w_full()
        .when(!low, |note| note.p(grown(NOTE_PAD)))
        .debug_selector(|| "change-note".into())
        .child(
            v_flex()
                .w_full()
                .max_w(grown(NOTE_WIDTH))
                .gap(grown(ROW_GAP))
                .p(grown(NOTE_PAD))
                .rounded(grown(NOTE_CORNER))
                .bg(palette.card)
                .text_color(palette.card_ink)
                .text_sm()
                .when(!comments.is_empty(), |note| {
                    note.child(
                        div()
                            .text_xs()
                            .text_color(palette.card_quiet)
                            .child(texts.changes_yours),
                    )
                })
                .children(comments.iter().map(|words| div().child(text::clean(words))))
                .children(field),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use schimmer::parts::{Change, DiffLine, DiffRow};

    use super::{NEAR, under};

    fn rows(changes: &str, hunk: usize) -> Vec<DiffRow> {
        let change = |sign| match sign {
            '+' => Change::Added,
            '-' => Change::Removed,
            _ => Change::Same,
        };
        let line = |sign| DiffLine::new(change(sign), None, None, "code").hunk(hunk);
        changes
            .chars()
            .map(|sign| DiffRow::Line(line(sign)))
            .collect()
    }

    #[test]
    fn what_is_said_of_a_part_stands_under_its_first_change() {
        assert_eq!(under(&rows("   -+   +   ", 0), 0), Some(4));
        let two = [rows("  +  ", 0), rows("  ++  ", 1)].concat();
        assert_eq!((under(&two, 0), under(&two, 1)), (Some(2), Some(8)));
        assert_eq!(under(&two, 2), None);
        // One that ends far below, or with the file, has it by its head.
        assert_eq!(
            under(&rows(&format!("  {}  ", "+".repeat(NEAR)), 0), 0),
            Some(0)
        );
        assert_eq!(under(&rows("   ++", 0), 0), Some(0));
    }
}
