//! The section about writing a message: whether the field takes vi's keys (`/vim`), and the owner's own editor for it
//! (`/editor`), with the terminal it opens in where it has no window of its own.

use glut_app::editing;
use gpui_kit::*;
use schimmer::parts::{Card, Picker, SettingRow, Switch};

use super::{Section, SettingsPage};
use crate::menus::WRITE_KEYS;
use crate::texts::{fill, t};

/// What the owner wants done about how they write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskedWriting {
    /// The field is edited the vi way, or it is not.
    Vim(bool),
    /// Their editor, by its command.
    Editor(String),
    /// The terminal it opens in, by its name.
    Terminal(&'static str),
}

/// How the owner writes, and what there is to choose from.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Writes {
    pub vim: bool,
    /// Their editor's command, and the editors that are installed: the name and the command of each.
    pub editor: Option<String>,
    pub editors: Vec<(&'static str, &'static str)>,
    /// The terminal in use, and those that are installed.
    pub terminal: Option<&'static str>,
    pub terminals: Vec<&'static str>,
}

impl EventEmitter<AskedWriting> for SettingsPage {}

impl SettingsPage {
    pub fn know_writing(&mut self, writes: Writes, cx: &mut Context<Self>) {
        self.writes = writes;
        cx.notify();
    }

    /// The command of the owner's editor.
    pub fn editor(&self) -> Option<&str> {
        self.writes.editor.as_deref()
    }

    /// Shows the section, for a picture or a test.
    #[cfg(any(test, feature = "shots"))]
    pub fn show_writing(&mut self) -> &Writes {
        self.section = Section::Writing;
        &self.writes
    }

    pub(super) fn writing_cards(&self, cx: &mut Context<Self>) -> Vec<Card> {
        let (texts, writes) = (t(), &self.writes);
        let vim = Switch::new("writing-vim", texts.writing_vim)
            .on(writes.vim)
            .on_click(cx.listener(|_, on: &bool, _, cx| cx.emit(AskedWriting::Vim(*on))));
        let message = Card::new().title(Section::Writing.name()).child(
            SettingRow::new(texts.writing_vim)
                .detail(texts.writing_vim_about)
                .control(vim),
        );
        let editor = Card::new()
            .title(texts.writing_editor)
            .child(self.editor_row(cx))
            .children(self.terminal_row(cx));
        vec![message, editor]
    }

    fn editor_row(&self, cx: &mut Context<Self>) -> SettingRow {
        let (texts, writes) = (t(), &self.writes);
        let editors = writes.editors.clone();
        let chosen = writes.editor.as_deref();
        let at = editors
            .iter()
            .position(|(_, command)| Some(*command) == chosen);
        // Any other command is the owner's own, with `/editor`.
        let other = chosen.unwrap_or(texts.writing_editor_none).to_owned();
        let page = cx.entity().downgrade();
        let names = editors.iter().map(|(name, _)| SharedString::from(*name));
        let picker = Picker::new("writing-editor", texts.writing_editor_which, names)
            .placeholder(other)
            .width(self.control_width(cx))
            .chosen(at)
            .on_pick(move |index, _, cx| {
                if let Some((_, command)) = editors.get(index) {
                    let asked = AskedWriting::Editor((*command).to_owned());
                    page.update(cx, |_, cx| cx.emit(asked)).ok();
                }
            });
        SettingRow::new(texts.writing_editor_which)
            .detail(fill(texts.writing_editor_about, &[("keys", &WRITE_KEYS)]))
            .control(picker)
    }

    /// Where the editor opens in a terminal and there is a choice of them.
    fn terminal_row(&self, cx: &mut Context<Self>) -> Option<SettingRow> {
        let (texts, writes) = (t(), &self.writes);
        let editor = writes.editor.as_deref()?;
        if editing::has_window(editor) || writes.terminals.len() < 2 {
            return None;
        }
        let terminals = writes.terminals.clone();
        let at = terminals
            .iter()
            .position(|name| Some(*name) == writes.terminal);
        let page = cx.entity().downgrade();
        let names = terminals.iter().map(|name| SharedString::from(*name));
        let picker = Picker::new("writing-terminal", texts.writing_terminal, names)
            .width(self.control_width(cx))
            .chosen(at)
            .on_pick(move |index, _, cx| {
                if let Some(name) = terminals.get(index) {
                    let asked = AskedWriting::Terminal(name);
                    page.update(cx, |_, cx| cx.emit(asked)).ok();
                }
            });
        let name = editing::name(editor);
        let row = SettingRow::new(texts.writing_terminal)
            .detail(fill(texts.writing_terminal_about, &[("name", &name)]))
            .control(picker);
        Some(row)
    }
}
