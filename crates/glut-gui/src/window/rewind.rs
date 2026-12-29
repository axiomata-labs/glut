//! Going back to before one of the owner's messages (T11): `/rewind`, ⎋⎋ or the key at the message, then what goes back
//! — the conversation, the files, both, or a new session from there. What it does to the session is `live::rewind`'s.

use std::sync::Arc;
use std::time::{Duration, Instant};

use glut_app::held::{By, Held};
use glut_app::text::Tone;
use glut_app::{rewind, text, tr};
use gpui_kit::component::{WindowExt as _, v_flex};
use gpui_kit::*;
use schimmer::parts::{Dialog, Key, Radio, Radios, grown};
use schimmer::shell::Palette;

use super::commands::Question;
use super::{GlutWindow, PageKind, Stage};
use crate::live::{Again, Wanted};
use crate::talk::{Does, Entry, List, Part};
use crate::texts::{fill, t};

/// Two Escapes within this go back, as in the terminal.
const DOUBLE_ESC: Duration = Duration::from_millis(600);
/// The most cells of the owner's message the question names it by.
const PROMPT_CELLS: usize = 240;
/// The same as the title of a low window's dialog.
const LOW_CELLS: usize = 24;
const DIALOG_GAP: f32 = 12.;

/// What goes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    Both,
    Talk,
    Files,
    /// Nothing: a new session begins there.
    Fork,
}

impl Way {
    /// Those there are for a message `reach` says this of.
    fn of(reach: &rewind::Reach) -> Vec<Self> {
        match (reach.talk, reach.files.is_some()) {
            (true, true) => vec![Self::Both, Self::Talk, Self::Files, Self::Fork],
            (true, false) => vec![Self::Talk, Self::Fork],
            (false, true) => vec![Self::Files],
            (false, false) => Vec::new(),
        }
    }

    /// Its name, and what comes of it.
    fn said(self) -> (&'static str, &'static str) {
        let texts = t();
        match self {
            Self::Both => (texts.rewind_both, texts.rewind_both_about),
            Self::Talk => (texts.rewind_talk, texts.rewind_talk_about),
            Self::Files => (texts.rewind_files, texts.rewind_files_about),
            Self::Fork => (texts.rewind_new, texts.rewind_new_about),
        }
    }
}

/// The question before going back: to before which message, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Rewinding {
    mark: usize,
    prompt: String,
    ways: Vec<Way>,
    chosen: usize,
}

impl Rewinding {
    /// To the way after the chosen one, or before it.
    pub(super) fn step(&mut self, forward: bool) {
        self.chosen = if forward {
            (self.chosen + 1).min(self.ways.len().saturating_sub(1))
        } else {
            self.chosen.saturating_sub(1)
        };
    }
}

impl GlutWindow {
    /// Whether Glut works on the session shown and nothing lies over it: then Escape stops it.
    fn works_in_sight(&self, cx: &App) -> bool {
        let runs = matches!(&self.stage, Stage::Talking(live) if live.cancel.is_some() && live.asks.is_empty());
        runs && self.page == PageKind::Conversation && !self.behind_dialog(cx)
    }

    /// Escape that nothing which has the keys wanted — a row of the conversation, a key somewhere —: it stops Glut as
    /// one in the field does. A field of another kind keeps its own. Says whether it did.
    pub(super) fn stop_left(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let stops = self.is_escape(key)
            && !self.escape.held
            && self.works_in_sight(cx)
            && !window.has_focused_input(cx);
        if stops {
            self.stop_here(cx);
        }
        stops
    }

    fn stop_here(&mut self, cx: &mut Context<Self>) {
        (self.list_left, self.escaped) = (None, None);
        self.stop(cx);
    }

    /// Escape while Glut works on the session shown stops it, as in the terminal; and whether it did. A list open over
    /// the field goes first, the next one stops.
    pub(super) fn stops(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let writes = [&self.input, &self.resting]
            .into_iter()
            .any(|field| field.focus_handle(cx).is_focused(window));
        if !self.works_in_sight(cx) || !(writes || self.focus.is_focused(window)) {
            return false;
        }
        let written = self.input.read(cx).value();
        if writes && !self.suggestions(cx).1.is_empty() && self.list_left.as_ref() != Some(&written)
        {
            self.list_left = Some(written);
            return false;
        }
        self.stop_here(cx);
        true
    }

    /// Escape with nothing to stop and nothing written: the second in a moment asks how far to go back.
    pub(super) fn escaped(&mut self, cx: &mut Context<Self>) -> bool {
        let Stage::Talking(live) = &self.stage else {
            return false;
        };
        let idle = self.page == PageKind::Conversation
            && !live.busy()
            && live.asks.is_empty()
            && self.pictures.is_empty()
            && self.input.read(cx).value().is_empty();
        let twice = self
            .escaped
            .take()
            .is_some_and(|pressed| pressed.elapsed() < DOUBLE_ESC);
        if idle && twice {
            if let Err(reason) = self.list_rewinds(cx) {
                self.say(reason, Tone::Quiet);
                cx.notify();
            }
            return true;
        }
        self.escaped = idle.then(Instant::now);
        false
    }

    /// `/rewind`: the owner's messages of this session, newest first, to go back to before one.
    pub(super) fn list_rewinds(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let Stage::Talking(live) = &self.stage else {
            return Ok(());
        };
        live.goes_back()?;
        let (parts, marks) = (Arc::clone(&live.parts), live.kept.marks.clone());
        let list = cx.background_spawn(async move {
            let kept = rewind::kept_runs(&parts);
            let entries: Vec<Entry> = marks
                .iter()
                .enumerate()
                .rev()
                .filter_map(|(at, mark)| {
                    let reach = rewind::reach(&marks, &kept, at);
                    let about = match (reach.talk, reach.files.is_some()) {
                        (true, true) => tr!(rewind_files_changed),
                        (true, false) if reach.lost => tr!(rewind_files_lost),
                        (true, false) => tr!(rewind_no_file_changed),
                        (false, true) => tr!(rewind_compacted_files),
                        // Nothing can go back to there.
                        (false, false) => return None,
                    };
                    Some(Entry {
                        name: text::clean(&mark.prompt).replace('\n', " "),
                        about: about.to_owned(),
                        now: false,
                        does: Does::Rewinds {
                            mark: at,
                            prompt: mark.prompt.clone(),
                        },
                    })
                })
                .collect();
            let title = if entries.is_empty() {
                tr!(rewind_none)
            } else {
                tr!(rewind_title)
            };
            List {
                title: title.to_owned(),
                parts: vec![Part {
                    name: String::new(),
                    entries,
                }],
                foot: None,
            }
        });
        self.offer_later(list, cx);
        Ok(())
    }

    /// Asks what goes back to before mark `mark`, the owner's message `prompt`.
    pub(crate) fn ask_rewind(&mut self, mark: usize, prompt: String, cx: &mut Context<Self>) {
        let Stage::Talking(live) = &self.stage else {
            return;
        };
        if let Err(reason) = live.goes_back() {
            self.say(reason, Tone::Quiet);
            return cx.notify();
        }
        let (parts, marks) = (Arc::clone(&live.parts), live.kept.marks.clone());
        let session = live.kept.id.clone();
        let reach =
            cx.background_spawn(
                async move { rewind::reach(&marks, &rewind::kept_runs(&parts), mark) },
            );
        cx.spawn(async move |view, cx| {
            let reach = reach.await;
            view.update(cx, |view, cx| {
                let Stage::Talking(live) = &view.stage else {
                    return;
                };
                let same = live.kept.id == session
                    && live
                        .kept
                        .marks
                        .get(mark)
                        .is_some_and(|mark| mark.prompt == prompt);
                if !same || live.busy() || view.asking.is_some() || view.quitting {
                    return;
                }
                let ways = Way::of(&reach);
                if ways.is_empty() {
                    view.say(tr!(rewind_compacted_nothing), Tone::Quiet);
                } else {
                    view.ask_owner(Question::Rewind(Rewinding {
                        mark,
                        prompt,
                        ways,
                        chosen: 0,
                    }));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The owner's answer to it.
    pub(super) fn rewind_answer(&mut self, back: bool, cx: &mut Context<Self>) {
        let Some(Question::Rewind(asked)) = self.asking.take() else {
            return;
        };
        cx.notify();
        let Some(way) = asked.ways.get(asked.chosen).filter(|_| back) else {
            return;
        };
        if *way == Way::Fork {
            return self.fork(asked.mark, cx);
        }
        let runtime = self.runtime.clone();
        let Stage::Talking(live) = &mut self.stage else {
            return;
        };
        let (talk, files) = (*way != Way::Files, *way != Way::Talk);
        let _inside = runtime.enter();
        match live.rewind(asked.mark, talk, files) {
            Ok(again) => {
                self.write_again(again.unwrap_or_default(), cx);
                self.save(cx);
            }
            Err(reason) => self.say(reason, Tone::Fault),
        }
    }

    /// A new session from before mark `mark`; the one left stays as it is.
    fn fork(&mut self, mark: usize, cx: &mut Context<Self>) {
        let Stage::Talking(live) = &mut self.stage else {
            return;
        };
        match live.fork(mark) {
            Ok((fork, again)) => {
                self.write_again(again, cx);
                let held = Held::take(&self.home, &fork.id, By::Window).ok().flatten();
                self.open(Wanted::kept(fork, held), cx);
            }
            Err(reason) => self.say(reason, Tone::Fault),
        }
    }

    /// The message stands in the field again, to be written anew.
    fn write_again(&mut self, again: Again, cx: &mut Context<Self>) {
        self.take_in(again.pictures);
        if !again.words.is_empty() {
            self.give_back(again.words, cx);
        }
    }

    /// Asks, as a session a rewind cut off opens, whether its files come back as it left them.
    pub(super) fn ask_branch_files(&mut self, cx: &mut Context<Self>) {
        let Stage::Talking(live) = &self.stage else {
            return;
        };
        let Some(run) = live.kept.branch_files.clone() else {
            return;
        };
        if live.parts.config.snapshots.is_none() {
            return;
        }
        let (parts, session) = (Arc::clone(&live.parts), live.kept.id.clone());
        let named = run.clone();
        let kept = cx.background_spawn(async move { rewind::branch_kept(&parts, &named) });
        cx.spawn(async move |view, cx| {
            let kept = kept.await;
            view.update(cx, |view, cx| {
                let Stage::Talking(live) = &mut view.stage else {
                    return;
                };
                if live.kept.id != session || live.kept.branch_files.as_ref() != Some(&run) {
                    return;
                }
                if !kept {
                    // Cleaned away since, or never taken: nothing left to ask about.
                    live.kept.branch_files = None;
                    view.save(cx);
                } else if !live.busy() && view.asking.is_none() && !view.quitting {
                    view.ask_owner(Question::BranchFiles(run));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The owner's answer to it; `None` asks again at the next opening.
    pub(super) fn branch_answer(&mut self, back: Option<bool>, cx: &mut Context<Self>) {
        let Some(Question::BranchFiles(run)) = self.asking.take() else {
            return;
        };
        cx.notify();
        let runtime = self.runtime.clone();
        let (Some(back), Stage::Talking(live)) = (back, &mut self.stage) else {
            return;
        };
        // Work that began meanwhile: asked again next time rather than lost.
        if live.busy() {
            return self.say(tr!(rewind_waits), Tone::Quiet);
        }
        let _inside = runtime.enter();
        live.branch_files(back.then_some(run));
        self.save(cx);
    }

    /// A question of the window's stands: what was pressed before is no answer to it.
    pub(super) fn ask_owner(&mut self, question: Question) {
        self.unread = matches!(question, Question::AllowInPlan(_) | Question::TakeArena(_));
        self.asking = Some(question);
        self.dialog.restart();
        self.dialog_tabbed = false;
    }

    pub(super) fn rewind_dialog(&self, asked: &Rewinding, cx: &mut Context<Self>) -> Dialog {
        let Palette { quiet, ink, .. } = Palette::of(cx);
        let view = cx.entity().downgrade();
        let picking = view.clone();
        let title = if asked.ways == [Way::Files] {
            tr!(rewind_how_files)
        } else {
            tr!(rewind_how)
        };
        let cells = if self.low { LOW_CELLS } else { PROMPT_CELLS };
        let prompt = text::cut(&text::clean(&asked.prompt).replace('\n', " "), cells);
        let prompt = fill(t().quoted, &[("words", &prompt)]);
        // A low window has one line for both.
        let (title, prompt) = if self.low {
            (fill(t().rewind_before, &[("words", &prompt)]), None)
        } else {
            (title.to_owned(), Some(prompt))
        };
        let about = asked.ways.get(asked.chosen).map_or("", |way| way.said().1);
        // The conversation goes from under them.
        let cuts = matches!(asked.ways.get(asked.chosen), Some(Way::Talk | Way::Both));
        let ends = match &self.stage {
            Stage::Talking(live) if cuts => live.subagents_named(),
            _ => None,
        };
        let ways = asked.ways.iter().map(|way| Radio::new(way.said().0));
        let body = v_flex()
            .gap(grown(DIALOG_GAP))
            .children(prompt.map(|prompt| div().text_color(quiet).child(prompt)))
            .child(
                div().text_color(ink).child(
                    Radios::new("rewind-ways", title.clone(), ways)
                        .chosen(asked.chosen)
                        .on_pick(move |at, _, cx| {
                            picking
                                .update(cx, |view, cx| {
                                    if let Some(Question::Rewind(asked)) = &mut view.asking {
                                        asked.chosen = at;
                                        cx.notify();
                                    }
                                })
                                .ok();
                        }),
                ),
            )
            .child(div().text_sm().text_color(quiet).child(about))
            .children(ends.map(|who| {
                let says = fill(t().ends_subagents, &[("who", &who)]);
                div().debug_selector(|| "rewind-ends".into()).child(says)
            }));
        let yes = if asked.ways.get(asked.chosen) == Some(&Way::Fork) {
            t().rewind_fork
        } else {
            t().rewind_go
        };
        Dialog::new("rewind", title)
            .body(body)
            .key(
                Key::new("rewind-no", t().cancel)
                    .on_click(cx.listener(|view, _, _, cx| view.rewind_answer(false, cx))),
            )
            .key(
                Key::new("rewind-yes", yes)
                    .primary()
                    .on_click(Self::on_yes(cx, |view, cx| view.rewind_answer(true, cx))),
            )
    }

    pub(super) fn branch_dialog(cx: &mut Context<Self>) -> Dialog {
        // It came with the session, not from a key of the owner's: Enter leaves the files as they are.
        Dialog::new("branch-files", tr!(branch_files_title))
            .body(t().branch_about)
            .key(
                Key::new("branch-yes", tr!(branch_files_yes))
                    .on_click(Self::on_yes(cx, |view, cx| {
                        view.branch_answer(Some(true), cx)
                    })),
            )
            .key(
                Key::new("branch-no", tr!(branch_files_no))
                    .primary()
                    .on_click(cx.listener(|view, _, _, cx| view.branch_answer(Some(false), cx))),
            )
    }
}
