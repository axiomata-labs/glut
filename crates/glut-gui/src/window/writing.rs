//! The owner's message in their own editor (⇧⌘E, `/editor`, Settings → Writing): it goes out to it and is in the field
//! again once the editor is closed ([`crate::editors`]). It belongs to the session it was begun for, wherever the
//! window is by then, and what was written into the field meanwhile stays.

use std::fmt::Display;
use std::path::Path;
use std::time::{Duration, Instant};

use glut_app::prefs::{self, Prefs};
use glut_app::text::Tone;
use glut_app::tr;
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, Context, Focusable as _, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Styled as _, px,
};
use schimmer::parts::{Key, Notice, NoticeTone};

use super::commands::of_one;
use super::{GlutWindow, PageKind, Stage};
use crate::editors::{Opened, Terminal, Writing, terminals};
use crate::live::Live;
use crate::panel;
use crate::settings::{AskedWriting, Writes};
use crate::talk::{Does, Entry};
use crate::texts::{fill, t};

/// How often the window looks whether the editor ended.
pub(super) const LOOK: Duration = Duration::from_millis(250);
/// One that came back as it went out is looked after so much longer, and so often: a program may only have handed the
/// file on, and the owner writes in it still.
const LINGERS: Duration = Duration::from_secs(15 * 60);
const SELDOM: Duration = Duration::from_secs(2);
/// The most cells of a session's title in a sentence.
const TITLE_CELLS: usize = 48;

/// The message that is out, and those the owner no longer waits for.
#[derive(Default)]
pub(super) struct Out {
    now: Option<One>,
    /// Their editors may still have the file open: it goes once they end — unless more was saved in it by then.
    let_go: Vec<Writing>,
    /// Those that came back as they went out, and until when they are looked after.
    lingers: Vec<(One, Instant)>,
    /// The files that are open in the owner's editor, until each ended.
    opened: Vec<Opened>,
    /// Somebody looks after them.
    looked_after: bool,
}

struct One {
    writing: Writing,
    /// The session it is for, and what the owner knows it by.
    session: String,
    title: String,
    /// The words as they went out.
    given: String,
    /// The terminal that has not begun with it.
    unbegun: Option<&'static str>,
}

impl One {
    /// Where the message is — or that a terminal keeps its editor waiting.
    fn says(&self) -> String {
        let name = &self.writing.name;
        match &self.unbegun {
            Some(terminal) => fill(
                t().written_unbegun,
                &[("terminal", terminal as &dyn Display), ("name", name)],
            ),
            None => fill(t().written_out, &[("name", name)]),
        }
    }
}

impl Out {
    #[cfg(test)]
    pub(super) fn holds_a_file(&self) -> bool {
        !self.opened.is_empty()
    }

    #[cfg(test)]
    pub(super) fn says_with(&mut self, unbegun: Option<&'static str>) -> String {
        let one = self.now.as_mut().expect("a message that is out");
        one.unbegun = unbegun;
        one.says()
    }

    /// The session `id` ends: nobody waits for its message any more.
    pub(super) fn lets_go(&mut self, id: &str) {
        if let Some(one) = self.now.take_if(|one| one.session == id) {
            self.let_go.push(one.writing);
        }
    }

    /// Whether the message of the session `id` is out.
    pub(super) fn is_for(&self, id: &str) -> bool {
        self.now.as_ref().is_some_and(|one| one.session == id)
    }

    pub(super) fn holds_words(&self) -> bool {
        self.now.is_some()
    }

    /// Whether an editor is still to end.
    pub(super) fn looks(&self) -> bool {
        self.now.is_some() || !self.let_go.is_empty()
    }
}

impl GlutWindow {
    /// ⇧⌘E: the message in the field goes to the owner's editor; the list of editors where they chose none.
    pub(crate) fn write_in_editor(&mut self, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) || !matches!(self.stage, Stage::Talking(_)) {
            return;
        }
        if self.page != PageKind::Conversation {
            self.turn_to(PageKind::Conversation, cx);
        }
        if let Some(one) = &self.out.now {
            let known = [
                ("name", &one.writing.name as &dyn Display),
                ("session", &one.title),
            ];
            let says = if self.own_id().as_ref() == Some(&one.session) || one.title.is_empty() {
                fill(t().written_still, &known)
            } else {
                fill(t().written_still_for, &known)
            };
            return panel::grave(says, cx);
        }
        let prefs = Prefs::load(&self.home);
        let Some(template) = prefs.editor() else {
            self.offer_own_editors();
            return cx.notify();
        };
        let all = terminals();
        self.write_with(&template, chosen(&all, prefs.terminal.as_deref()), cx);
    }

    /// Hands the message to the editor of `template`, in `terminal` where it needs one.
    pub(super) fn write_with(
        &mut self,
        template: &str,
        terminal: Option<&Terminal>,
        cx: &mut Context<Self>,
    ) {
        let given = self.input.read(cx).value().to_string();
        let Stage::Talking(live) = &self.stage else {
            return;
        };
        let folder = &live.parts.config.cwd;
        match Writing::start(&self.home, &given, template, terminal, folder) {
            Ok(writing) => {
                let session = live.kept.id.clone();
                let title = glut_app::ask::one_line(&live.kept.title, TITLE_CELLS);
                self.out.now = Some(One {
                    writing,
                    session,
                    title,
                    given,
                    unbegun: None,
                });
                self.look_after_editors(cx);
                cx.notify();
            }
            Err(reason) => panel::grave(glut_app::text::clean(&reason), cx),
        }
    }

    /// Opens `file` at `line` in the owner's editor, to go on with there; the list of editors where they chose none.
    pub(super) fn open_in_editor(&mut self, file: &Path, line: u32, cx: &mut Context<Self>) {
        let Stage::Talking(live) = &self.stage else {
            return;
        };
        let folder = live.parts.config.cwd.clone();
        let prefs = Prefs::load(&self.home);
        let Some(template) = prefs.editor() else {
            // It stands in the conversation.
            self.overview_gives_way(cx);
            self.offer_own_editors();
            return cx.notify();
        };
        let all = terminals();
        let terminal = chosen(&all, prefs.terminal.as_deref());
        let at = (file, usize::try_from(line).unwrap_or(1));
        match Opened::start(&self.home, at, &template, terminal, &folder) {
            Ok(opened) => {
                self.out.opened.push(opened);
                self.look_after_editors(cx);
            }
            Err(reason) => panel::grave(glut_app::text::clean(&reason), cx),
        }
    }

    fn look_after_editors(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.out.looked_after, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let mut every = LOOK;
            loop {
                cx.background_executor().timer(every).await;
                let more = this.update(cx, |view, cx| {
                    view.look_at_editors(cx);
                    view.look_at_lingering(cx);
                    view.out.opened.retain_mut(|one| !one.is_over());
                    let looks = view.out.looks();
                    let waits = !view.out.lingers.is_empty() || !view.out.opened.is_empty();
                    view.out.looked_after = looks || waits;
                    (view.out.looked_after, if looks { LOOK } else { SELDOM })
                });
                let Ok((true, next)) = more else { break };
                every = next;
            }
        })
        .detach();
    }

    fn look_at_editors(&mut self, cx: &mut Context<Self>) {
        let mut later = Vec::new();
        self.out.let_go.retain_mut(|one| {
            let over = one.over();
            if matches!(&over, Some(Ok(back)) if back.text.is_some()) {
                // The owner went on here, and saved there once more: not put between their words, nor lost.
                let known = (one.name.clone(), one.stays().display().to_string());
                later.push(tr!(editor_saved_later, program = known.0, path = known.1));
            }
            // Nor does one end that never began.
            over.is_none() && one.unbegun().is_none()
        });
        for said in later {
            self.say(said, Tone::Heed);
            cx.notify();
        }
        let over = self.out.now.as_mut().and_then(|one| one.writing.over());
        let Some(over) = over else {
            if let Some(one) = &mut self.out.now
                && one.unbegun != one.writing.unbegun()
            {
                one.unbegun = one.writing.unbegun();
                cx.notify();
            }
            return;
        };
        let Some(one) = self.out.now.take() else {
            return;
        };
        match over {
            Ok(back) => {
                if let Some(note) = back.note {
                    self.says_of(&one.session, &note, Tone::Heed, cx);
                }
                match back.text {
                    Some(text) => self.is_back(&one.session, &one.given, text, true, cx),
                    // Unchanged, it is wherever the owner left it, or sent.
                    None => self.out.lingers.push((one, Instant::now() + LINGERS)),
                }
            }
            Err(reason) => self.says_of(&one.session, &reason, Tone::Fault, cx),
        }
        // The owner closed the editor to go on here.
        cx.activate(true);
        cx.notify();
    }

    /// Whether one that came back as it went out was saved since: it is the message, where that still stands in the
    /// field as it was; else the owner hears where it lies.
    fn look_at_lingering(&mut self, cx: &mut Context<Self>) {
        for (mut one, until) in std::mem::take(&mut self.out.lingers) {
            let Some(text) = one.writing.saved() else {
                if Instant::now() < until {
                    self.out.lingers.push((one, until));
                }
                continue;
            };
            let begun = if self.own_id().as_ref() == Some(&one.session) {
                self.input.read(cx).value().to_string()
            } else {
                self.sides.draft_of(&one.session).to_owned()
            };
            // Out in an editor once more, it is that one's to bring back.
            let rests = !self.out.is_for(&one.session);
            if rests && begun.trim_end() == one.given.trim_end() {
                let given = std::mem::replace(&mut one.given, text.clone());
                // Not what the owner waits for: they go on with something else by now.
                self.is_back(&one.session, &given, text, false, cx);
                self.out.lingers.push((one, until));
            } else {
                let path = one.writing.stays().display().to_string();
                let said = tr!(editor_saved_later, program = one.writing.name, path = path);
                self.says_of(&one.session, &said, Tone::Heed, cx);
            }
            cx.notify();
        }
    }

    /// How the editor of a message of `session` ended: in its conversation, where it stays to be read, or over whatever
    /// else the owner looks at.
    fn says_of(&mut self, session: &str, said: &str, tone: Tone, cx: &mut Context<Self>) {
        let said = glut_app::text::clean(said);
        if self.page == PageKind::Conversation && self.own_id().as_deref() == Some(session) {
            self.say(said, tone);
        } else {
            panel::grave(said, cx);
        }
    }

    /// What was `given` out for `session` came back as `text`; the field has the keys then, where the owner `goes_on`
    /// with it.
    fn is_back(
        &mut self,
        session: &str,
        given: &str,
        text: String,
        goes_on: bool,
        cx: &mut Context<Self>,
    ) {
        let runs = self.behind.iter().any(|one| one.live.kept.id == session);
        if runs {
            return self.sides.adds_draft(session, given, text);
        }
        if self.own_id().as_deref() != Some(session) {
            // It ended meanwhile: the words are the owner's all the same.
            return self.give_back(text, cx);
        }
        let given = given.trim_end().to_owned();
        self.in_window(cx, move |view, window, cx| {
            if view.input.read(cx).value().trim_end() == given {
                view.input.update(cx, |field, cx| {
                    let end = text.len();
                    field.replace_all(text, window, cx);
                    field.set_selected_range(end..end, cx);
                });
            } else if !text.is_empty() {
                view.put(&text, "\n", window, cx);
            }
            // Not out of a question, words begun elsewhere or another page: what is typed on there is none of it.
            let rests = goes_on
                && view.page == PageKind::Conversation
                && !window.has_focused_input(cx)
                && !view.behind_dialog(cx)
                && view.finding.is_none()
                && !view.asks_now();
            if rests {
                view.input.focus_handle(cx).focus(window, cx);
            }
        });
    }

    /// The owner goes on in the field, with what they saved so far.
    pub(super) fn let_editor_go(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.own_id() else { return };
        if let Some(one) = self.out.now.as_mut().filter(|one| one.session == id)
            && let Some(text) = one.writing.saved()
        {
            let given = one.given.clone();
            self.is_back(&id, &given, text, true, cx);
        }
        self.out.lets_go(&id);
        cx.notify();
    }

    /// Over the field while its message is out.
    pub(super) fn out_over(&self, live: &Live, cx: &mut Context<Self>) -> Option<AnyElement> {
        let one = self.out.now.as_ref()?;
        if one.session != live.kept.id {
            return None;
        }
        let says = one.says();
        let close = cx.listener(|view, _, _, cx| view.let_editor_go(cx));
        let notice = Notice::new("written-out", NoticeTone::Info, says);
        let shown = v_flex()
            .w_full()
            .gap(px(8.))
            .debug_selector(|| "written-out".into());
        // Beside its words the key would leave them no room in a narrow window: it stands below them there.
        let shown = if self.tight {
            let key = Key::new("written-here", t().written_here).on_click(close);
            shown.child(notice).child(h_flex().justify_end().child(key))
        } else {
            shown.child(notice.action(t().written_here, close))
        };
        Some(shown.into_any_element())
    }

    /// A message out in an editor, for a picture.
    #[cfg(feature = "shots")]
    pub(super) fn pose_out(&mut self) {
        let writing = Writing::pose(&self.home, "nvim").ok();
        let session = self.own_id().unwrap_or_default();
        self.out.now = writing.map(|writing| One {
            writing,
            session,
            title: String::new(),
            given: String::new(),
            unbegun: None,
        });
    }

    /// `/editor`: the editors there are, to pick the owner's; with a command, that one from now on.
    pub(super) fn own_editor(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if rest.is_empty() {
            self.offer_own_editors();
            return Ok(());
        }
        let command = prefs::set_editor(&self.home, rest)?;
        self.know_writing(cx);
        self.say(tr!(editor_set, command = command), Tone::Fine);
        Ok(())
    }

    fn offer_own_editors(&mut self) {
        let entries = prefs::installed_editors()
            .into_iter()
            .map(|(name, template)| Entry {
                name: name.to_owned(),
                about: template.to_owned(),
                now: false,
                does: Does::Runs(format!("editor {template}")),
            });
        let entries: Vec<Entry> = entries.collect();
        if entries.is_empty() {
            return self.say(t().editors_none, Tone::Quiet);
        }
        let list = of_one(tr!(ide_title), entries);
        if let Some(live) = self.live() {
            live.talk.offer(list);
        }
    }

    /// Tells the settings how the owner writes.
    pub(super) fn know_writing(&mut self, cx: &mut Context<Self>) {
        let prefs = Prefs::load(&self.home);
        let all = terminals();
        let writes = Writes {
            vim: self.vim.is_some(),
            editor: prefs.editor(),
            editors: prefs::installed_editors(),
            terminal: chosen(&all, prefs.terminal.as_deref()).map(|terminal| terminal.name),
            terminals: all.iter().map(|terminal| terminal.name).collect(),
        };
        self.settings
            .update(cx, |page, cx| page.know_writing(writes, cx));
    }

    /// What the owner chose in the settings about writing.
    pub(super) fn asked_of_writing(&mut self, asked: &AskedWriting, cx: &mut Context<Self>) {
        let kept = match asked {
            AskedWriting::Vim(on) => self.set_vim(*on, cx),
            AskedWriting::Editor(template) => {
                prefs::set_editor(&self.home, template).map(|_| self.know_writing(cx))
            }
            AskedWriting::Terminal(name) => {
                prefs::set_terminal(&self.home, name).map(|()| self.know_writing(cx))
            }
        };
        let unkept = kept.err();
        self.settings
            .update(cx, |settings, cx| settings.not_kept(unkept, cx));
    }
}

/// The terminal called `name` of `all`, or the first.
fn chosen<'a>(all: &'a [Terminal], name: Option<&str>) -> Option<&'a Terminal> {
    let named = all.iter().find(|terminal| Some(terminal.name) == name);
    named.or(all.first())
}
