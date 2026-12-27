//! What the fields that stand ask for, in the language read now.
//!
//! A field keeps the words it was made with: one that stands for longer than a dialog gets a line here, or it goes on
//! asking in the language before.

use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::{Context, Entity, Window};

use super::GlutWindow;
use super::find::Finding;
use crate::form::Draft;
use crate::texts::t;

/// A field, and what it asks for.
type Hint<State> = (Entity<State>, &'static str);

impl GlutWindow {
    /// Has every field that stands ask in the language read now.
    pub(super) fn name_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (field, words) in self.lines_that_stand(cx) {
            field.update(cx, |field, cx| field.set_placeholder(words, window, cx));
        }
        for (field, words) in self.areas_that_stand() {
            field.update(cx, |field, cx| field.set_placeholder(words, window, cx));
        }
    }

    /// The fields of one line, those of the sessions behind among them.
    pub(super) fn lines_that_stand(&self, cx: &Context<Self>) -> Vec<Hint<InputState>> {
        let texts = t();
        let seek = self.overview.file.as_ref();
        let seek = seek.and_then(|open| open.seek.as_ref());
        let finding = self.finding.as_ref().map(Finding::field);
        let search = self.panel.read(cx).search();
        let standing = [
            Some((&self.overview.item, texts.todo_new)),
            Some((search, texts.sessions_search)),
            finding.map(|field| (field, texts.find_title)),
            seek.map(|seek| (&seek.field, texts.file_find)),
            self.changes.hinted(),
            self.draft.as_ref().and_then(Draft::hinted),
        ];
        let behind = self.behind.iter().flat_map(|behind| behind.hinted());
        let all = standing.into_iter().flatten().chain(behind);
        all.map(|(field, words)| (field.clone(), words)).collect()
    }

    /// The fields that grow with what is written in them.
    pub(super) fn areas_that_stand(&self) -> Vec<Hint<TextareaState>> {
        let texts = t();
        let task = self.arenas.form.as_ref().map(|form| &form.task);
        let more = self.arenas.fight.as_ref();
        let more = more.and_then(|fight| fight.more.as_ref());
        let plans = self.plans.forms().iter();
        [(&self.input, texts.placeholder)]
            .into_iter()
            .chain(task.map(|field| (field, texts.arena_task_hint)))
            .chain(more.map(|field| (field, texts.arena_more_hint)))
            .chain(plans.map(|form| (&form.inputs.task, texts.plan_task_hint)))
            .map(|(field, words)| (field.clone(), words))
            .collect()
    }
}
