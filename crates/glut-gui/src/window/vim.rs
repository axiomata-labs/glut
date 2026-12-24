//! The vi mode of the message's field (`/vim`, Settings → Writing): `glut-app`'s ([`glut_app::vi`]), the same as in the
//! terminal. The field stays the kit's own: before a key the text is read from it, after it written back, and what
//! stands under Normal mode's cursor is marked there, as a block cursor is drawn.

use std::ops::Range;

use glut_app::prefs;
use glut_app::text::Tone;
use glut_app::tr;
use glut_app::vi::{self, Buffer, Key, Mode, Outcome, Press, Sent, Text, Vi};
use gpui_kit::{App, Context, Focusable as _, Keystroke, Window};

use super::GlutWindow;

/// What GPUI calls a key pressed and let go that is only held for others: nothing a command waits for.
const ONLY_HELD: [&str; 6] = ["", "shift", "control", "alt", "platform", "function"];

/// The vi mode of the field, while the owner has it on.
#[derive(Default)]
pub(super) struct Vim {
    vi: Vi,
    text: Text,
    /// What was last written into the field, and the bytes marked in it: anything else there now is the owner's doing.
    shown: Option<(String, Range<usize>)>,
    /// The system puts a sign together in the field (`^` and `~` are dead keys on many keyboards): what it comes to is
    /// a command.
    composes: bool,
}

impl Vim {
    pub(super) fn mode(&self) -> Mode {
        self.vi.mode
    }

    /// Whether more than a cursor is marked: what comes takes its place.
    fn marks_words(&self) -> bool {
        matches!(self.vi.mode, Mode::Visual { .. })
    }

    /// What was put into the field, which now holds `value`, in the place of the character Normal mode's cursor stands
    /// on — a sign out of the system's palette, a sentence spoken —: the text with that character after it, and the
    /// place after what came.
    fn slipped_in(&self, value: &str) -> Option<(String, usize)> {
        let (before, at) = self.shown.as_ref()?;
        if self.vi.mode != Mode::Normal || at.is_empty() || self.text.stood_so(value) {
            return None;
        }
        let (head, tail) = (&before[..at.start], &before[at.end..]);
        let came = value.strip_prefix(head)?.strip_suffix(tail)?;
        let kept = &before[at.clone()];
        let end = at.start + came.len();
        (!came.is_empty() && came != kept).then(|| (format!("{head}{came}{kept}{tail}"), end))
    }

    /// The bytes to mark in the field, and whether the cursor stands at their beginning.
    fn marks(&mut self) -> (Range<usize>, bool) {
        let text = &mut self.text;
        if let Some((from, to)) = self.vi.marked(text) {
            let back = text.place() == from;
            return (text.byte(from)..text.byte(to), back);
        }
        // What is typed over goes on after the line's last character.
        if self.vi.commands() && self.vi.mode != Mode::Replace {
            vi::stands(text);
        }
        let (row, col) = text.place();
        let at = text.byte((row, col));
        let end = text.byte((row, col + usize::from(self.vi.commands())));
        (at..end, false)
    }
}

impl GlutWindow {
    /// The vi mode as the owner left it.
    pub(super) fn vim_of(home: &std::path::Path) -> Option<Vim> {
        let on = prefs::Prefs::load(home).vi.unwrap_or(false);
        on.then(Vim::default)
    }

    /// `/vim on|off`, alone the other of the two: here at once, and kept for the next start.
    pub(super) fn vim_word(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let on = match rest {
            "" => self.vim.is_none(),
            "on" => true,
            "off" => false,
            word => {
                let word = glut_app::text::clean(word);
                return Err(tr!(vim_unknown, word = word).to_string());
            }
        };
        self.set_vim(on, cx)?;
        let said = if on { tr!(vim_on) } else { tr!(vim_off) };
        self.say(said, Tone::Fine);
        Ok(())
    }

    /// The field is edited the vi way from now on, or no more.
    pub(super) fn set_vim(&mut self, on: bool, cx: &mut Context<Self>) -> Result<(), String> {
        self.block_goes(cx);
        self.vim = on.then(Vim::default);
        cx.notify();
        let kept = prefs::set_vi(&self.home, on);
        self.know_writing(cx);
        kept
    }

    /// Another message begins, or another session's stands in the field: Insert mode, and nothing of the one before to
    /// undo.
    pub(super) fn vim_anew(&mut self) {
        if let Some(vim) = &mut self.vim {
            vim.vi.starts();
            vim.text = Text::default();
            (vim.shown, vim.composes) = (None, false);
        }
    }

    /// Whether `key` is Escape, by its other name too where the owner writes the vi way.
    pub(super) fn is_escape(&self, key: &Keystroke) -> bool {
        key.key == "escape" && !key.modifiers.modified()
            || self.vim.is_some() && is_control_bracket(key)
    }

    /// Whether letters are commands in the field now, not text.
    pub(super) fn vim_commands(&self) -> bool {
        self.vim.as_ref().is_some_and(|vim| vim.vi.commands())
    }

    /// A key while the owner writes; whether it was the vi mode's.
    pub(super) fn key_of_vim(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.vim.is_none()
            || ONLY_HELD.contains(&key.key.as_str())
            || !self.input.focus_handle(cx).is_focused(window)
        {
            return false;
        }
        let press = press_of(key);
        // While they write, only Escape is a command.
        if !self.vim_commands() && press.key != Key::Esc {
            return false;
        }
        let held = &key.modifiers;
        if held.secondary(cx) && !held.alt && key.key == "z" {
            // The menu's undo and redo are the mode's own: the field's would know nothing of the cursor. No `u` though,
            // which means something else where words are marked or typed over.
            self.vim_reads(cx);
            if let Some(vim) = &mut self.vim {
                vim.vi.takes_back(&mut vim.text, held.shift);
            }
            self.vim_shows(window, cx);
            return true;
        }
        if self.vim_press(press, window, cx) {
            return true;
        }
        // The Mac's own ⌃D and ⌃K take characters out of a field: no command of vi's does.
        if cfg!(target_os = "macos")
            && held.control
            && !held.platform
            && matches!(key.key.as_str(), "d" | "k")
        {
            return true;
        }
        let acts = matches!(
            key.key.as_str(),
            "enter" | "backspace" | "delete" | "v" | "c" | "x"
        );
        if acts && held.modified() && !self.vim.as_ref().is_some_and(Vim::marks_words) {
            // A line, a paste, a word taken back: at the cursor, not over what is marked for it; and that is nothing to
            // copy either.
            self.block_goes(cx);
        }
        false
    }

    /// A character meant for the message, though something else has the keys: a command where letters are commands.
    pub(super) fn vim_hears(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.vim_commands() && {
            self.key_of_vim(key, window, cx);
            true
        }
    }

    /// Glut wrote the beginning of a command into the field, or brought words back into it: the owner writes on.
    pub(super) fn vim_writes_on(&mut self) {
        if let Some(vim) = &mut self.vim {
            vim.vi.starts();
            vim.shown = None;
        }
    }

    fn vim_press(&mut self, press: Press, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.vim_reads(cx);
        let Some(vim) = &mut self.vim else {
            return false;
        };
        match vim.vi.key(&mut vim.text, press) {
            Outcome::Pass => return false,
            Outcome::NoLine => self.say(tr!(vim_no_line), Tone::Quiet),
            Outcome::Done => {}
        }
        let Some(vim) = &mut self.vim else {
            return false;
        };
        if let Some(way) = vim.text.sent.take() {
            let written = vim.text.text();
            let words = match way {
                Sent::Older => self.sent.older(&written),
                Sent::Newer => self.sent.newer(&written),
            };
            if let Some(words) = words {
                vim.text.reads(words, words.len());
            }
        }
        self.vim_shows(window, cx);
        true
    }

    /// Takes over what stands in the field, where the owner changed it or marked something in it themselves.
    fn vim_reads(&mut self, cx: &App) {
        let Some(vim) = &mut self.vim else {
            return;
        };
        let field = self.input.read(cx);
        let now = (field.value().to_string(), field.selected_range());
        if vim.vi.commands() && vim.shown.as_ref() == Some(&now) {
            return;
        }
        let (value, marked) = now;
        let cursor = if marked.is_empty() {
            field.cursor()
        } else {
            marked.start
        };
        if !vim.vi.commands() {
            return vim.text.reads(&value, cursor);
        }
        if value != vim.text.text() {
            // A paste, a word taken back, a file dropped: `u` brings back what stood there.
            vim.text.snapshot();
        }
        vim.text.reads(&value, cursor);
        vim.vi.takes(&mut vim.text, (marked.start, marked.end));
        vim.shown = Some((value, marked));
    }

    /// Writes the text back into the field, the cursor or what is marked with it.
    fn vim_shows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(vim) = &mut self.vim else {
            return;
        };
        let (marked, back) = vim.marks();
        let text = vim.text.text();
        self.input.update(cx, |field, cx| {
            if field.value() != text {
                field.replace_all(text.clone(), window, cx);
            }
            if field.selected_range() != marked {
                field.set_selected_range_with_direction(marked.clone(), back, cx);
            }
        });
        vim.shown = Some((text, marked));
        cx.notify();
    }

    /// The field changed by something else than a key of the vi mode's: a press of the mouse, a paste, ⌘Z, or the words
    /// were sent.
    pub(super) fn vim_sees(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(vim) = self.vim.as_mut().filter(|vim| vim.vi.commands()) else {
            return;
        };
        let field = self.input.read(cx);
        if field.is_composing() {
            vim.composes = true;
            return;
        }
        let (value, marked) = (field.value().to_string(), field.selected_range());
        if std::mem::take(&mut vim.composes) {
            let signs = vim.shown.as_ref().and_then(|(before, at)| {
                let rest = value.strip_prefix(&before[..at.start])?;
                Some(rest.strip_suffix(&before[at.end..])?.to_owned())
            });
            self.vim_shows(window, cx);
            for sign in signs.unwrap_or_default().chars() {
                self.vim_press(Press::of(Key::Char(sign)), window, cx);
            }
            return;
        }
        if let Some((words, after)) = vim.slipped_in(&value) {
            vim.text.snapshot();
            vim.text.reads(&words, after);
            return self.vim_shows(window, cx);
        }
        if vim.shown.as_ref() == Some(&(value, marked.clone())) {
            return;
        }
        self.vim_reads(cx);
        if marked.is_empty() {
            self.vim_shows(window, cx);
        } else {
            // It stays as the owner marked it.
            cx.notify();
        }
    }

    /// A message half edited, for a picture.
    #[cfg(feature = "shots")]
    pub(super) fn pose_vim(&mut self, page: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.vim = Some(Vim::default());
        // A field shows its cursor and what is marked only in a window in front.
        window.activate_window();
        let words =
            "Rename the parser's errors, and\nkeep the old names as aliases for one release";
        self.input.update(cx, |field, cx| {
            field.set_value(words, window, cx);
            field.set_selected_range(21..21, cx);
        });
        self.input.focus_handle(cx).focus(window, cx);
        let mut keys = vec![Key::Esc];
        match page {
            "vim-visual" => keys.extend(['v', 'j', 'e'].map(Key::Char)),
            "vim-insert" => keys.push(Key::Char('i')),
            _ => {}
        }
        for key in keys {
            self.vim_press(Press::of(key), window, cx);
        }
    }

    /// What is marked for Normal mode's cursor is let go: something is put into the field there.
    pub(super) fn block_goes(&mut self, cx: &mut Context<Self>) {
        if !self.vim_commands() {
            return;
        }
        self.input.update(cx, |field, cx| {
            let at = field.selected_range().start;
            field.set_selected_range(at..at, cx);
        });
        if let Some(vim) = &mut self.vim {
            vim.shown = None;
        }
    }
}

/// ⌃[, Escape by its other name for whoever writes the vi way.
fn is_control_bracket(key: &Keystroke) -> bool {
    let held = &key.modifiers;
    key.key == "[" && held.control && !held.platform && !held.alt && !held.shift
}

/// The window's key as the vi mode knows it: a sign by what it writes, whatever is held for it (⌥8 is `{` on a German
/// keyboard).
fn press_of(key: &Keystroke) -> Press {
    let held = &key.modifiers;
    // Elsewhere than on a Mac, Alt makes a shortcut of a letter, not another sign.
    let writes = !held.control && !held.platform && (cfg!(target_os = "macos") || !held.alt);
    let sign = |text: &str| {
        let mut signs = text.chars();
        let first = signs.next().filter(|sign| !sign.is_control())?;
        signs.next().is_none().then_some(first)
    };
    let named = match key.key.as_str() {
        _ if is_control_bracket(key) => return Press::of(Key::Esc),
        "enter" => Key::Enter,
        "escape" => Key::Esc,
        "left" => Key::Left,
        "right" => Key::Right,
        "up" => Key::Up,
        "down" => Key::Down,
        "home" => Key::Home,
        "end" => Key::End,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "tab" => Key::Other,
        name => {
            let written = key.key_char.as_deref().filter(|_| writes);
            if let Some(sign) = written.and_then(sign) {
                return Press::of(Key::Char(sign));
            }
            let name = sign(name).filter(|_| held.control);
            name.map_or(Key::Other, Key::Char)
        }
    };
    Press {
        key: named,
        ctrl: held.control,
        alt: held.alt,
        held: held.modified(),
    }
}
