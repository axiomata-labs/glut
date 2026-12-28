//! Keys the window answers before a field or a dialog hears them: ↑ and ↓ bring back what was sent before, as in the
//! terminal; Enter in an empty field lets go what waits; and Enter in one of the window's dialogs presses its one
//! orange key. A key bound to the field's own actions never reaches a listener, so they are heard here, before.

use std::time::{Duration, Instant};

use glut_app::ask::SETTLE;
use gpui_kit::*;
use schimmer::parts::Key;

use super::commands::Question;
use super::{GlutWindow, PageKind, Stage};
use crate::live::Live;
use crate::texts::t;

/// The most messages ↑ goes back through.
const MOST_SENT: usize = 200;
/// The longest a system waits before a held key repeats: a second Enter after more was pressed anew, even where the
/// window never heard the first one let go.
const LONGEST_HOLD: Duration = Duration::from_secs(3);

/// How Enter, or Escape, was pressed last. What hears a key before the field cannot tell a held one from a new one —
/// GPUI says it only to those after —, so the window keeps it.
#[derive(Debug, Default)]
pub(super) struct HeldKey {
    down: bool,
    /// It came again only because it is held down.
    pub(super) held: bool,
    last: Option<Instant>,
}

impl HeldKey {
    /// It came: whether it was pressed anew, and not twice in a moment.
    fn pressed(&mut self) -> bool {
        let since = self.last.replace(Instant::now()).map(|last| last.elapsed());
        let held = std::mem::replace(&mut self.down, true);
        self.held = held && since.is_some_and(|since| since < LONGEST_HOLD);
        !self.held && since.is_none_or(|since| since >= SETTLE)
    }

    pub(super) fn let_go(&mut self) {
        self.down = false;
    }
}

/// What the owner sent, oldest first, and how far back in it they are.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Sent {
    words: Vec<String>,
    /// The one that stands in the field, and what stood there before the first.
    at: Option<usize>,
    draft: String,
}

impl Sent {
    /// Those of a kept session: its owner goes on where they were.
    pub(super) fn of(words: Vec<String>) -> Self {
        let skipped = words.len().saturating_sub(MOST_SENT);
        Self {
            words: words.into_iter().skip(skipped).collect(),
            ..Self::default()
        }
    }

    /// `words` were sent. What was being written before the arrows brought them back is handed out: it goes back into
    /// the field.
    pub(super) fn keep(&mut self, words: &str) -> Option<String> {
        let left = self.at.take().map(|_| std::mem::take(&mut self.draft));
        if self.words.last().is_none_or(|last| last != words) {
            self.words.push(words.to_owned());
        }
        if self.words.len() > MOST_SENT {
            self.words.remove(0);
        }
        left.filter(|left| !left.trim().is_empty() && left != words)
    }

    /// Whether `written` is one of them brought back and left as it was.
    fn stands(&self, written: &str) -> bool {
        self.at
            .is_some_and(|at| self.words.get(at).is_some_and(|words| words == written))
    }

    /// The one before `written`: from a new message to the last, then on to older ones.
    pub(super) fn older(&mut self, written: &str) -> Option<&str> {
        let at = if self.stands(written) {
            self.at?.checked_sub(1)?
        } else {
            let last = self.words.len().checked_sub(1)?;
            self.draft = written.to_owned();
            last
        };
        self.at = Some(at);
        self.words.get(at).map(String::as_str)
    }

    /// The one after `written`; after the last, what was being written.
    pub(super) fn newer(&mut self, written: &str) -> Option<&str> {
        let at = self.at.filter(|_| self.stands(written))? + 1;
        self.at = (at < self.words.len()).then_some(at);
        Some(self.words.get(at).unwrap_or(&self.draft))
    }
}

impl GlutWindow {
    /// Hears every key before anything bound to it does.
    pub(super) fn hear_keys(cx: &mut Context<Self>) -> Subscription {
        let view = cx.entity().downgrade();
        cx.intercept_keystrokes(move |event, window, cx| {
            let took = view.update(cx, |view, cx| {
                view.taken = window.window_handle() == view.window
                    && view.key_first(&event.keystroke, window, cx);
                view.taken
            });
            if took.unwrap_or_default() {
                window.prevent_default();
                cx.stop_propagation();
            }
        })
    }

    /// Whether the window took `key`.
    fn key_first(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let anew = if key.key == "enter" {
            self.enter.pressed()
        } else {
            // Another key ends the repeats of one held down: the next Enter is a new one.
            self.enter = HeldKey::default();
            true
        };
        let escape = self.is_escape(key);
        if escape {
            self.escape.pressed();
        } else {
            self.escape = HeldKey::default();
        }
        if self.quitting || self.asking.is_some() {
            return self.key_of_dialog(key, anew, window, cx);
        }
        // The light box hears its keys itself, and so does the room to draw in.
        if self.behind_picture() {
            return false;
        }
        if let Some(taken) = self.key_of_supply(key, anew, window, cx) {
            return taken;
        }
        if self.key_of_changes(key, anew, cx)
            || self.key_of_plans(key, anew, cx)
            || self.key_of_arena(key, anew, window, cx)
            || self.key_of_reader(key, anew, window, cx)
            || self.key_of_sessions(key, window, cx)
            || self.key_of_seek(key, window, cx)
            || self.key_of_overview(key, window, cx)
            // Out of what is being written first: then the search and the side question go.
            || escape && self.key_of_vim(key, window, cx)
            || self.key_of_find(key, window, cx)
            || self.key_of_aside(key, window, cx)
            || self.key_of_file(key, window, cx)
        {
            return true;
        }
        if self.key_of_field(key, window, cx)
            || self.key_of_card(key, window, cx)
            || self.pastes(key, window, cx)
            || self.key_of_talk(key, window, cx)
            || self.key_of_vim(key, window, cx)
        {
            return true;
        }
        if escape {
            // Held down it comes again and again: what it did first — a list closed, Insert mode left — was all of it.
            return !self.escape.held && (self.stops(window, cx) || self.escaped(cx));
        }
        if key.modifiers.modified() || !self.input.focus_handle(cx).is_focused(window) {
            return false;
        }
        let (written, cursor) = {
            let field = self.input.read(cx);
            (field.value().to_string(), field.cursor())
        };
        if written.is_empty() && self.scrolls_letter(key, cx) {
            return true;
        }
        let brought = match key.key.as_str() {
            // Pictures go without words too: the field sends them.
            "enter" if written.trim().is_empty() && self.pictures.is_empty() => {
                if self.enter_lets_in(anew, cx) {
                    return true;
                }
                let waits =
                    |live: &Live| !live.busy() && !live.waiting.is_empty() && live.asks.is_empty();
                let Stage::Talking(live) = &self.stage else {
                    return false;
                };
                let (waits, stopped) = (waits(live), live.stopped().is_some());
                // The second of a double press sent something else already.
                match (waits, stopped) {
                    (false, false) => return false,
                    (true, _) if anew => self.let_go(cx),
                    (false, true) if anew => self.go_on_stopped(cx),
                    _ => {}
                }
                return true;
            }
            // Anywhere else in a message of several lines the arrows move in it.
            "up" if cursor == 0 || self.sent.stands(&written) => self.sent.older(&written),
            "down" => self.sent.newer(&written),
            _ => return false,
        };
        let Some(words) = brought.map(str::to_owned) else {
            // At the oldest: it stays, and the cursor with it.
            return self.sent.stands(&written);
        };
        self.input.update(cx, |field, cx| {
            field.set_value(words.clone(), window, cx);
            field.set_selected_range(words.len()..words.len(), cx);
        });
        self.typed(cx);
        cx.notify();
        true
    }

    /// Whether what stands in the field was sent before and only brought back: nothing is suggested for it, for the
    /// arrows go on through what was sent.
    pub(super) fn brought_back(&self, cx: &App) -> bool {
        self.sent.stands(&self.input.read(cx).value())
    }

    /// Enter, pressed `anew`, presses a dialog's orange key — unless the owner went to another with ⇥, which hears it
    /// itself.
    fn key_of_dialog(
        &mut self,
        key: &Keystroke,
        anew: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match key.key.as_str() {
            "tab" => {
                self.dialog_tabbed = true;
                // On to another key: its time to be read begins.
                self.dialog.restart();
                cx.notify();
            }
            way @ ("up" | "down") if !key.modifiers.modified() && !self.dialog_tabbed => {
                let Some(Question::Rewind(asked)) = &mut self.asking else {
                    return false;
                };
                asked.step(way == "down");
                cx.notify();
                return true;
            }
            "enter" if !key.modifiers.modified() && !self.dialog_tabbed => {
                if anew && self.dialog.settled() && window.is_window_active() {
                    self.take_dialog(cx);
                } else {
                    // The Enter that sent the message, held down or pressed twice, is no answer.
                    self.dialog.restart();
                    cx.notify();
                }
                return true;
            }
            _ => {}
        }
        false
    }

    /// On the changes: Escape gives up the word being written about a part, ⌥→ and ⌥← go from file to file.
    fn key_of_changes(&mut self, key: &Keystroke, anew: bool, cx: &mut Context<Self>) -> bool {
        if self.page != PageKind::Changes {
            return false;
        }
        match key.key.as_str() {
            // The Enter that opened the field, held down, puts nothing back.
            "enter" if !anew && self.changes.writing_here().is_some() => true,
            "escape" if !key.modifiers.modified() => self.drop_writing(cx),
            way @ ("left" | "right")
                if key.modifiers == Modifiers::alt() && self.changes.writing_here().is_none() =>
            {
                self.go_file(way == "right", cx);
                true
            }
            _ => false,
        }
    }

    /// On the plans: ⌘Enter keeps the plan being written — Ctrl+Enter elsewhere —, from any of its fields.
    fn key_of_plans(&mut self, key: &Keystroke, anew: bool, cx: &mut Context<Self>) -> bool {
        let writes = self.page == PageKind::Plans && self.plans.form().is_some();
        if !writes || key.key != "enter" || !key.modifiers.secondary(cx) {
            return false;
        }
        if anew {
            self.keep_plan(cx);
        }
        true
    }

    /// A dialog's key that does something: heard once the dialog stood long enough, clicked or pressed with Space.
    pub(super) fn on_yes(
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |view, _, _, cx| {
            if view.dialog.settled() {
                act(view, cx);
            }
        })
    }

    /// The primary key of a dialog whose yes covers all it shows: before the end of that was in sight, it goes on
    /// reading instead.
    pub(super) fn yes_once_read(
        &self,
        id: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Key {
        let label = if self.unread { t().read_on } else { label };
        let answers = Self::on_yes(cx, move |view, cx| {
            if view.unread {
                view.read_further(cx);
            } else {
                act(view, cx);
            }
        });
        Key::new(id, label).primary().on_click(answers)
    }

    /// Stands after the last of what such a dialog shows, and tells once it was in sight.
    pub(super) fn end_mark(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        let tells = move |end: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
            let shown = window.content_mask().bounds;
            if end.top() < shown.top() || end.bottom() > shown.bottom() {
                return;
            }
            let view = view.clone();
            window.defer(cx, move |_, cx| {
                view.update(cx, |view, cx| {
                    if std::mem::take(&mut view.unread) {
                        // What was pressed to get here is no yes.
                        view.dialog.restart();
                        cx.notify();
                    }
                })
                .ok();
            });
        };
        canvas(|_, _, _| (), tells).w_full().h(px(1.)).flex_none()
    }

    /// On to what the dialog shows further down.
    pub(super) fn read_further(&mut self, cx: &mut Context<Self>) {
        self.in_window(cx, |_, window, cx| {
            window.defer(cx, |window, cx| {
                // The dialog scrolls by its keys, wherever in it they are.
                if let Ok(page) = Keystroke::parse("pagedown") {
                    window.dispatch_keystroke(page, cx);
                }
            });
        });
    }

    fn take_dialog(&mut self, cx: &mut Context<Self>) {
        if self.quitting {
            self.quit_answer(true, cx);
            return;
        }
        if self.unread {
            return self.read_further(cx);
        }
        match &self.asking {
            Some(Question::Init(_)) => self.init_answer(Some(true), cx),
            Some(Question::Secrets { .. }) => self.secrets_answer(Some(true), cx),
            Some(Question::Link(_)) => self.link_answer(true, cx),
            Some(Question::Step(_)) => self.step_answer(true, cx),
            Some(Question::Rewind(_)) => self.rewind_answer(true, cx),
            Some(Question::BranchFiles(_)) => self.branch_answer(Some(false), cx),
            Some(Question::DropTodos) => self.drop_todos_answer(true, cx),
            Some(Question::DropMarks) => self.drop_marks_answer(true, cx),
            Some(Question::Close(_)) => self.close_answer(true, cx),
            Some(Question::More(_)) => self.more_answer(true, cx),
            Some(Question::Tree(_)) => self.tree_answer(true, cx),
            Some(Question::DropPlan(_)) => self.drop_plan_answer(true, cx),
            Some(Question::AllowInPlan(_)) => self.allow_in_plan_answer(true, cx),
            Some(Question::TakeArena(_)) => self.take_answer(true, cx),
            Some(Question::PutBackArena) => self.put_back_answer(true, cx),
            Some(Question::EndArena) => self.end_answer(true, cx),
            Some(Question::Clears(_)) => self.clears_answer(true, cx),
            Some(Question::EndsTeam(_)) => self.ends_team_answer(true, cx),
            None => {}
        }
    }

    /// Before the page is drawn: a dialog's time starts with it, and the keys go back where they were once it is gone —
    /// else they stay with a key of its that is not there any more, and nobody hears one let go.
    pub(super) fn stand_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quitting || self.asking.is_some() || self.supplying.is_some() {
            self.dialog.shown();
            if self.under_dialog.is_none() {
                let keys = window.focused(cx);
                self.under_dialog = Some(keys.unwrap_or_else(|| self.focus.clone()));
            }
            return;
        }
        self.dialog.restart();
        self.dialog_tabbed = false;
        if let Some(keys) = self.under_dialog.take() {
            let all = self.focus.clone();
            // Once this frame is drawn: the answer may have given them to something there.
            window.defer(cx, move |window, cx| {
                if !all.contains_focused(window, cx) {
                    keys.focus(window, cx);
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Sent;

    #[test]
    fn the_arrows_go_back_through_what_was_sent_and_return_to_what_was_written() {
        let mut sent = Sent::default();
        assert_eq!(sent.older(""), None);
        for words in ["first", "second", "second"] {
            sent.keep(words);
        }
        assert_eq!(sent.newer("half"), None, "nothing is newer than a new one");
        assert_eq!(sent.older("half"), Some("second"));
        assert_eq!(sent.older("second"), Some("first"));
        assert_eq!(sent.older("first"), None);
        assert_eq!(sent.newer("first"), Some("second"));
        assert_eq!(sent.newer("second"), Some("half"));
        assert_eq!(sent.newer("half"), None);
        // One changed is a new message: from it the way begins anew.
        assert_eq!(sent.older("half"), Some("second"));
        assert_eq!(sent.older("second, but better"), Some("second"));
        assert_eq!(sent.newer("second"), Some("second, but better"));
    }
}
