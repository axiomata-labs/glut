//! The input's vi mode (T9, TUI3c; `/vim on`): what it does is `glut-app`'s ([`glut_app::vi`]), the same as in the
//! window; here are the terminal's keys and the input it works on.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use glut_app::vi::{Buffer, Key, Press};
pub use glut_app::vi::{Outcome, Vi};

use crate::input::Input;

impl Buffer for Input {
    fn lines(&self) -> &[String] {
        &self.lines
    }

    fn lines_mut(&mut self) -> &mut Vec<String> {
        &mut self.lines
    }

    fn place(&self) -> (usize, usize) {
        (self.row, self.col)
    }

    fn go(&mut self, row: usize, col: usize) {
        (self.row, self.col) = (row, col);
    }

    fn snapshot(&mut self) {
        Input::snapshot(self);
    }

    fn undo(&mut self) -> bool {
        Input::undo(self)
    }

    fn redo(&mut self) -> bool {
        Input::redo(self)
    }

    fn older(&mut self) {
        self.up();
    }

    fn newer(&mut self) {
        self.down();
    }
}

/// `key` while the vi mode is on.
pub fn key(vi: &mut Vi, input: &mut Input, key: KeyEvent) -> Outcome {
    vi.key(input, press(key))
}

/// Whether `key`, no command of the vi mode's, changes the input all the same.
pub fn changes(key: KeyEvent) -> bool {
    let held = |with| key.modifiers.contains(with);
    match key.code {
        KeyCode::Backspace | KeyCode::Delete => true,
        KeyCode::Enter => held(KeyModifiers::SHIFT) || held(KeyModifiers::ALT),
        KeyCode::Char('j') => held(KeyModifiers::CONTROL),
        _ => false,
    }
}

/// Whether `key` would type something where letters are commands: ⇥ a space, ⌥ with a letter that letter.
pub fn types(key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Tab => true,
        KeyCode::Char('b' | 'f') if key.modifiers == KeyModifiers::ALT => false,
        KeyCode::Char(_) => !key.modifiers.contains(KeyModifiers::CONTROL),
        _ => false,
    }
}

/// The terminal's key as the vi mode knows it.
fn press(key: KeyEvent) -> Press {
    let named = match key.code {
        KeyCode::Char(c) => {
            return Press {
                key: Key::Char(c),
                ctrl: key.modifiers.contains(KeyModifiers::CONTROL),
                alt: key.modifiers.contains(KeyModifiers::ALT),
                held: !(key.modifiers - KeyModifiers::SHIFT).is_empty(),
            };
        }
        KeyCode::Enter => Key::Enter,
        KeyCode::Esc => Key::Esc,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Delete => Key::Delete,
        _ => Key::Other,
    };
    Press {
        key: named,
        ctrl: key.modifiers.contains(KeyModifiers::CONTROL),
        alt: key.modifiers.contains(KeyModifiers::ALT),
        held: !key.modifiers.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn presses(vi: &mut Vi, input: &mut Input, keys: &str) {
        for c in keys.chars() {
            let code = match c {
                '⎋' => KeyCode::Esc,
                c => KeyCode::Char(c),
            };
            if key(vi, input, KeyEvent::new(code, KeyModifiers::NONE)) == Outcome::Pass {
                input.insert(c);
            }
        }
    }

    #[test]
    fn the_input_is_edited_and_its_history_walked() {
        let (mut vi, mut input) = (Vi::default(), Input::new());
        input.insert_text("hi");
        input.take();
        input.insert_text("fix the parser");
        presses(&mut vi, &mut input, "⎋bciwlexer⎋");
        assert_eq!(input.text(), "fix the lexer");
        presses(&mut vi, &mut input, "u");
        assert_eq!(input.text(), "fix the parser");
        let redo = KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL);
        assert_eq!(key(&mut vi, &mut input, redo), Outcome::Done);
        assert_eq!(input.text(), "fix the lexer");
        presses(&mut vi, &mut input, "ka");
        assert_eq!(input.text(), "hi", "k brought the last message back");
        presses(&mut vi, &mut input, "⎋j");
        assert_eq!(input.text(), "fix the lexer", "j the one begun");
    }

    #[test]
    fn a_paste_taken_and_undone_still_stands_for_its_text() {
        let (mut vi, mut input) = (Vi::default(), Input::new());
        let pasted = "line\n".repeat(40);
        input.paste(&pasted);
        presses(&mut vi, &mut input, "⎋dd");
        assert!(input.is_empty());
        presses(&mut vi, &mut input, "u");
        assert_eq!(input.expanded().trim_end(), pasted.trim_end());
        // Taken and put elsewhere it does too.
        presses(&mut vi, &mut input, "ddP");
        assert_eq!(input.expanded().trim_end(), pasted.trim_end());
    }

    #[test]
    fn keys_without_a_vi_meaning_are_the_apps() {
        let (mut vi, mut input) = (Vi::default(), Input::new());
        input.insert_text("text");
        presses(&mut vi, &mut input, "⎋");
        for (code, held) in [
            (KeyCode::Tab, KeyModifiers::NONE),
            (KeyCode::BackTab, KeyModifiers::SHIFT),
            (KeyCode::PageUp, KeyModifiers::NONE),
            (KeyCode::Up, KeyModifiers::ALT),
            (KeyCode::Left, KeyModifiers::SHIFT),
            (KeyCode::Char('b'), KeyModifiers::ALT),
            (KeyCode::Char('x'), KeyModifiers::CONTROL),
            (KeyCode::Enter, KeyModifiers::NONE),
            (KeyCode::F(3), KeyModifiers::NONE),
        ] {
            let pressed = KeyEvent::new(code, held);
            assert_eq!(
                key(&mut vi, &mut input, pressed),
                Outcome::Pass,
                "{pressed:?}"
            );
        }
        // A capital is typed with ⇧ held.
        let capital = KeyEvent::new(KeyCode::Char('D'), KeyModifiers::SHIFT);
        input.home();
        assert_eq!(key(&mut vi, &mut input, capital), Outcome::Done);
        assert!(input.is_empty());
    }
}
