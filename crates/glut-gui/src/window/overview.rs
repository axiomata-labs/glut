//! What the overview does in the window: where it stands — beside the conversation, or in its place where there is no
//! room for both —, its tabs, the to-dos ticked and added, an agent looked into or stopped, an allowance taken back.
//! How it is drawn is [`crate::overview`]'s.

use std::path::PathBuf;
use std::time::Duration;

use glut_app::held::{By, Held};
use glut_app::prefs::Prefs;
use glut_app::text::{self, Tone};
use glut_app::todos::Failure;
use glut_app::{guides, tr};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use schimmer::parts::{Dialog, Key};
use schimmer::shell::{Ground, SLAB_PADDING, Slab, text_scale};

use super::commands::Question;
use super::{DETAILS_MIN, GAPS, GlutWindow, PAGE_MIN, PageKind, RAIL, SIDES, Stage};
use crate::live::Wanted;
use crate::look;
use crate::overview::{Crew, Overview, Sheet, Tab};
use crate::scroll::scrolled_by;
use crate::talk::{Call, Place};
use crate::texts::{fill, t};

/// How wide it stands beside the conversation, px in words of the look's own size: its tabs in one line, in every
/// language.
pub(super) const OVERVIEW_WIDTH: f32 = 460.;
/// The widest a file stands in its place, px in words of the look's own size.
const FILE_WIDTH: f32 = 820.;
/// How wide the tab is that folds a slab, at the edge of the next one, px in words of the look's own size; and how far
/// words stand clear of it.
const FOLD_TAB: f32 = 16.;
const FOLD_CLEAR: f32 = 6.;
/// How often the to-dos' file is looked at while they are to be seen: an editor or the agent changes it too.
pub(super) const TODOS_EVERY: Duration = Duration::from_secs(2);

/// Where the overview stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stands {
    /// Nowhere: folded away, or something else has its room.
    Not,
    /// Beside the conversation.
    Beside,
    /// In its place, in a window too narrow for both.
    Over,
}

impl GlutWindow {
    /// The overview's own things, as the window is made; its field takes a to-do with Enter.
    pub(super) fn make_overview(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Overview, [Subscription; 2]) {
        let item = cx.new(|cx| InputState::new(window, cx).placeholder(t().todo_new));
        let hears = cx.subscribe_in(&item, window, |view, _, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                view.add_todo(window, cx);
            }
        });
        let lost = cx.on_focus_lost(window, |view, window, cx| {
            // What had the keys is gone from it, with the owner still there.
            if view.overview.had_keys && view.overview_stands(cx) != Stands::Not {
                view.overview.focus.focus(window, cx);
            }
        });
        (Overview::new(item, cx.focus_handle()), [hears, lost])
    }

    /// Whether the page is one the overview belongs to: a session's conversation, also while it is being made.
    fn has_overview(&self) -> bool {
        self.page == PageKind::Conversation
            && matches!(self.stage, Stage::Talking(_) | Stage::Starting(_))
    }

    /// Whether the task list stands in it: then it need not stand over the field too.
    pub(super) fn shows_tasks(&self, cx: &App) -> bool {
        self.overview_stands(cx) == Stands::Beside && self.overview_tab(cx) == Some(Tab::Plan)
    }

    /// Whether the agents are in sight: then nothing needs to say over the field how many work.
    pub(super) fn shows_agents(&self, cx: &App) -> bool {
        self.overview_stands(cx) != Stands::Not && self.overview_tab(cx) == Some(Tab::Agents)
    }

    /// The tab that shows where it stands; none while a file has its place.
    pub(super) fn overview_tab(&self, cx: &App) -> Option<Tab> {
        let shows = self.overview.file.is_none();
        shows.then(|| look::now(cx).overview_tab)
    }

    /// Whether it wants room beside the conversation; what an open question is about goes before it.
    pub(super) fn wants_overview(&self, cx: &App) -> bool {
        let folded = look::now(cx).overview_folded && self.overview.file.is_none();
        self.has_overview() && !self.detailed() && !folded
    }

    pub(super) fn overview_stands(&self, cx: &App) -> Stands {
        if self.beside {
            return if self.wants_overview(cx) {
                Stands::Beside
            } else {
                Stands::Not
            };
        }
        match &self.stage {
            Stage::Talking(live)
                if self.has_overview()
                    && self.overview.called
                    && (live.asks.is_empty() || self.overview.held) =>
            {
                Stands::Over
            }
            _ => Stands::Not,
        }
    }

    /// Before a frame: whether the question that stands came while the owner wrote a to-do. Then the field stays under
    /// their hands, and what the question is about stands on its card; before the conversation only until they are
    /// done, for the card waits behind it.
    pub(super) fn hold_overview(&mut self, window: &Window, cx: &mut Context<Self>) {
        let asked = match &self.stage {
            Stage::Talking(live) => live.asks.first().map(|open| open.number),
            _ => None,
        };
        let writes = self.has_overview() && self.overview.item.focus_handle(cx).is_focused(window);
        if asked != self.overview.asked {
            self.overview.asked = asked;
            self.overview.held =
                asked.is_some() && writes && (self.overview.called || !self.overview_folded(cx));
        } else if self.overview.held && !self.beside && !writes {
            (self.overview.held, self.overview.called) = (false, false);
        }
    }

    fn overview_folded(&self, cx: &App) -> bool {
        look::now(cx).overview_folded
    }

    /// Whether it stands before the conversation with a question behind it.
    pub(super) fn overview_hides_card(&self, cx: &App) -> bool {
        self.overview.held && self.overview_stands(cx) == Stands::Over
    }

    /// Before the page is drawn: it is the session's in the window, and looks at the to-dos as long as it is seen.
    pub(super) fn stand_overview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Beside the conversation again, or a question came: that is what the owner is to see.
        let asked = matches!(&self.stage, Stage::Talking(live) if !live.asks.is_empty());
        if self.beside || asked && !self.overview.held {
            self.overview.called = false;
        }
        let Stage::Talking(live) = &self.stage else {
            return;
        };
        let anew = self.overview.session != live.kept.id;
        self.overview.of(&live.kept.id);
        self.overview.keep_agent(&live.talk);
        self.keep_todo_draft(window, cx);
        if self.overview_stands(cx) == Stands::Not {
            return;
        }
        if anew || self.overview_clock.is_none() {
            self.read_overview(cx);
        }
        if self.overview_clock.is_none() {
            self.overview_clock = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TODOS_EVERY).await;
                    let goes_on = this.update(cx, |view, cx| {
                        view.look_at_file(cx);
                        view.look_at_todos(cx)
                    });
                    if !goes_on.unwrap_or_default() {
                        break;
                    }
                }
            }));
        }
    }

    /// The field for a new to-do is that of the session's folder: what was written for another waits there.
    fn keep_todo_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = self.overview_folder();
        if folder == self.overview.folder {
            return;
        }
        let written = self.overview.item.read(cx).value().to_string();
        let before = std::mem::replace(&mut self.overview.folder, folder);
        let drafts = &mut self.overview.drafts;
        if let Some(before) = before.filter(|_| !written.is_empty()) {
            drafts.insert(before, written);
        }
        let now = self.overview.folder.as_ref();
        let draft = now.and_then(|folder| drafts.remove(folder));
        self.overview.item.update(cx, |field, cx| {
            field.set_value(draft.unwrap_or_default(), window, cx);
        });
    }

    /// A press of the mouse begins in it: whether the owner was writing a message.
    pub(crate) fn presses(&mut self, window: &Window, cx: &App) {
        self.overview.from_message = self.input.focus_handle(cx).is_focused(window);
    }

    /// Something in it was pressed and is done: with the mouse in the middle of a message, the message goes on.
    pub(super) fn pressed_overview(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.overview.from_message) {
            self.keys_to_message(cx);
        }
    }

    /// Looks whether the to-dos changed; `false` once nobody sees them any more.
    fn look_at_todos(&mut self, cx: &mut Context<Self>) -> bool {
        let seen = self.overview_stands(cx) != Stands::Not;
        match self.overview_folder().filter(|_| seen) {
            Some(folder) => {
                if self.overview.todos.refresh(&folder) {
                    // The file is another by now: what failed of the last one is no longer so.
                    self.overview.fault = None;
                    cx.notify();
                }
                true
            }
            None => {
                self.overview_clock = None;
                false
            }
        }
    }

    /// Reads what the chosen tab shows and no report brings.
    fn read_overview(&mut self, cx: &App) {
        let Stage::Talking(live) = &mut self.stage else {
            return;
        };
        self.overview.todos.search_again();
        self.overview.todos.refresh(&live.parts.config.cwd);
        if look::now(cx).overview_tab == Tab::Usage {
            let checked = Prefs::load(&self.home).guide_checked;
            self.overview.guides = guides::warnings(&live.parts, &checked);
            live.meter.read_month(&live.parts.home);
            if let Some(savings) = &live.parts.config.savings {
                live.meter.read_lean_all(savings);
            }
        }
    }

    /// A turn of any session ended: what the month cost is read anew where it stands, and said in the session the owner
    /// looks at where it came near their sum — between its turns, never amid an answer.
    pub(super) fn hear_of_month(&mut self, cx: &App) {
        let stands = self.overview_stands(cx) != Stands::Not;
        let Stage::Talking(live) = &mut self.stage else {
            return;
        };
        if stands && look::now(cx).overview_tab == Tab::Usage {
            live.meter.read_month(&live.parts.home);
        }
        if !live.busy()
            && let Some(news) = self.month.news(&live.parts.home)
        {
            live.talk.aside(news, Tone::Heed);
        }
    }

    /// The folder whose to-dos it shows.
    fn overview_folder(&self) -> Option<PathBuf> {
        match &self.stage {
            Stage::Talking(live) => Some(live.parts.config.cwd.clone()),
            _ => None,
        }
    }

    /// Its slab beside the conversation; folded, the tab that opens it stays. None where a question's details have its
    /// room, or it stands in the conversation's place.
    pub(super) fn overview_slab(&self, window: &Window, cx: &mut Context<Self>) -> Option<Slab> {
        let details = self.detailed() && self.beside;
        let stands = self.overview_stands(cx);
        if !self.has_overview() || details || stands == Stands::Over {
            return None;
        }
        let content = if stands == Stands::Beside {
            self.overview_sheet(false, cx)
        } else {
            None
        };
        let least = DETAILS_MIN * look::reading_scale(cx);
        let width = self.overview_width(window, cx).max(least);
        let view = cx.entity().downgrade();
        Some(
            Slab::new(
                "overview",
                content.unwrap_or_else(|| div().into_any_element()),
            )
            .min(least)
            .grow(0.)
            .width(Some(width))
            .ground(Ground::Deep)
            .folds(t().overview)
            .folded(stands != Stands::Beside)
            .on_fold(move |folded, _, cx| {
                view.update(cx, |view, cx| view.fold_overview(folded, cx))
                    .ok();
            }),
        )
    }

    /// How wide it stands, px: a file is given up to half of what there is beside the panel, for its lines are long.
    fn overview_width(&self, window: &Window, cx: &App) -> f32 {
        let (reading, interface) = (look::reading_scale(cx), text_scale(cx));
        let all = f32::from(window.viewport_size().width);
        let usual = OVERVIEW_WIDTH * reading;
        // What the page leaves it, in a window that just holds both.
        let left = all - RAIL * interface - 2. * GAPS - PAGE_MIN * reading.max(interface);
        if self.overview.file.is_none() || self.is_split() {
            return usual.min(left);
        }
        let panel = if self.panel_folded(cx) {
            RAIL * interface + GAPS
        } else {
            SIDES * interface
        };
        let half = (all - panel) / 2.;
        half.min(FILE_WIDTH * reading).max(usual).min(left)
    }

    /// How far what stands in it is clear of the tab at its edge, px.
    pub(super) fn overview_inset(cx: &App) -> f32 {
        (FOLD_TAB * text_scale(cx) + FOLD_CLEAR - SLAB_PADDING).max(0.)
    }

    /// Its content, which in a narrow window `covers` the conversation; none before the session is there.
    fn overview_sheet(&self, covers: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Stage::Talking(live) = &self.stage else {
            return None;
        };
        if let Some(open) = &self.overview.file {
            return Some(self.file_sheet(open, covers, cx));
        }
        let tab = look::now(cx).overview_tab;
        let crew = if tab == Tab::Agents {
            self.crew(cx)
        } else {
            Crew::default()
        };
        let mut drawing = self.drawing(live.busy(), cx.entity().downgrade(), cx);
        // Everything of it stands on cards.
        drawing.palette.ink = drawing.palette.card_ink;
        drawing.palette.quiet = drawing.palette.card_quiet;
        let sheet = Sheet {
            drawing: &drawing,
            live,
            state: &self.overview,
            crew: &crew,
            said: &self.said,
            tab,
            covers,
            inset: Self::overview_inset(cx),
        };
        let content = sheet.draw(cx);
        Some(look::reading(content, cx).into_any_element())
    }

    /// It in the conversation's place, where it stands there.
    pub(super) fn overview_over(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        (self.overview_stands(cx) == Stands::Over)
            .then(|| self.overview_sheet(true, cx))
            .flatten()
    }

    #[cfg(test)]
    pub(super) fn todo_begun(&self, cx: &App) -> String {
        self.overview.item.read(cx).value().to_string()
    }

    /// ⌥⌘B: opens it, or folds it away; from another page it is gone to.
    pub(crate) fn toggle_overview(&mut self, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) {
            return;
        }
        let tab = look::now(cx).overview_tab;
        if self.overview_stands(cx) == Stands::Not {
            self.show_overview(tab, cx);
        } else {
            self.fold_overview(true, cx);
        }
    }

    /// ⌥⌘1 to ⌥⌘5: it stands at `tab`; where that one stands already the keys go into it, and from there it folds.
    pub(crate) fn turn_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) {
            return;
        }
        let stands = self.page == PageKind::Conversation
            && self.overview_stands(cx) != Stands::Not
            && self.overview_tab(cx) == Some(tab);
        if !stands {
            return self.show_overview(tab, cx);
        }
        self.in_window(cx, |view, window, cx| {
            let over = view.overview_stands(cx) == Stands::Over;
            if over || view.overview.focus.contains_focused(window, cx) {
                view.fold_overview(true, cx);
            } else {
                view.overview.focus.focus(window, cx);
                cx.notify();
            }
        });
    }

    /// Opens it at `tab`.
    pub(super) fn show_overview(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.turn_to(PageKind::Conversation, cx);
        self.overview.file = None;
        look::set_overview(look::now(cx).overview_folded, tab, cx);
        self.fold_overview(false, cx);
    }

    /// Folds it as the owner asks. In a window too narrow for it beside the conversation, that holds only while the
    /// window stays so; and there a question that stands comes first.
    pub(crate) fn fold_overview(&mut self, folded: bool, cx: &mut Context<Self>) {
        let over = self.overview_stands(cx) == Stands::Over;
        if self.beside {
            look::set_overview(folded, look::now(cx).overview_tab, cx);
        } else {
            self.overview.called = !folded;
        }
        self.leave_todos();
        if !folded {
            self.read_overview(cx);
        } else {
            self.overview.file = None;
            self.in_window(cx, move |view, window, cx| {
                // What had the keys went with it.
                if over || view.overview.focus.contains_focused(window, cx) {
                    view.keys_to_message(cx);
                }
            });
        }
        cx.notify();
    }

    /// The owner picked a tab of it; the agents' again, while one of them is looked into: back to all of them.
    pub(crate) fn pick_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        let look = look::now(cx);
        if tab == look.overview_tab {
            self.overview.agent = None;
        }
        look::set_overview(look.overview_folded, tab, cx);
        self.leave_todos();
        self.read_overview(cx);
        cx.notify();
    }

    /// The owner goes from the to-dos: what they ticked there is among the done ones when they are back, and what
    /// failed is told no longer.
    fn leave_todos(&mut self) {
        self.overview.todos.fold_ticked();
        self.overview.fault = None;
    }

    /// The owner read why a change of the to-dos did not come about.
    pub(crate) fn close_todos_fault(&mut self, cx: &mut Context<Self>) {
        self.overview.fault = None;
        self.pressed_overview(cx);
        cx.notify();
    }

    /// The conversation is what the owner wants to see: where the overview stands in its place, it goes.
    pub(super) fn overview_gives_way(&mut self, cx: &mut Context<Self>) {
        if self.overview_stands(cx) == Stands::Over {
            self.fold_overview(true, cx);
        }
    }

    /// Shows the whole of a long list, or few of it again.
    pub(crate) fn show_whole(&mut self, list: &'static str, cx: &mut Context<Self>) {
        if !self.overview.whole.remove(list) {
            self.overview.whole.insert(list);
        }
        self.pressed_overview(cx);
        cx.notify();
    }

    /// Looks into the agent at `path`, of the session `of` where that is not the one shown: it is then.
    pub(crate) fn show_agent(
        &mut self,
        of: Option<&str>,
        path: Vec<Place>,
        cx: &mut Context<Self>,
    ) {
        if let Some(of) = of {
            self.go_to(of, cx);
        }
        let Stage::Talking(live) = &self.stage else {
            return;
        };
        let shown = live.kept.id.clone();
        // Kept back by a dialog: the path would name another's.
        if of.is_some_and(|of| of != shown) {
            return;
        }
        let id = live.talk.agent(&path).map(|call| call.id.clone());
        if self.overview.session != shown {
            self.overview.of(&shown);
            self.read_overview(cx);
        }
        self.overview.agent = id.map(|id| (path, id));
        // An agent at work is watched where it is, one that ended read from its order on.
        self.overview.steps = ScrollHandle::new();
        cx.notify();
    }

    /// Back to all agents.
    pub(crate) fn leave_agent(&mut self, cx: &mut Context<Self>) {
        self.overview.agent = None;
        cx.notify();
    }

    /// Stops the agent of the call `id` alone — `beside` the turns the one of that number —; the turn and the others go
    /// on.
    pub(crate) fn stop_agent(&mut self, id: &str, beside: Option<u64>, cx: &mut Context<Self>) {
        let Stage::Talking(live) = &mut self.stage else {
            return;
        };
        let stops = match beside {
            Some(number) => live.stop_subagent(number),
            None => live
                .cancel
                .as_ref()
                .is_some_and(|cancel| cancel.cancel_subagent(id)),
        };
        // The latest of that id: a provider gives one again in a later turn.
        let of_it = |call: &&Call| call.id == id && call.beside == beside;
        let task = live.talk.calls().rev().find(of_it);
        let task = task.filter(|_| stops).map(|call| call.target.clone());
        if let Some(task) = task {
            self.say(tr!(subagent_stopping, task = task), Tone::Quiet);
        }
        self.pressed_overview(cx);
        cx.notify();
    }

    /// The owner goes on with the agent of the call `id` — `beside` the turns the one of that number — in a session of
    /// its own, with what the one that sent it may do; that one goes on behind the window.
    pub(crate) fn go_on_with(&mut self, id: &str, beside: Option<u64>, cx: &mut Context<Self>) {
        let Stage::Talking(live) = &self.stage else {
            return;
        };
        let on = if self.team.in_copy(live.seat.id) {
            // Free of what closes the copy, it would work in a folder that goes under it.
            Err(text::sentence(tr!(copy_begins_none)))
        } else {
            live.goes_on_with(id, beside)
        };
        let on = match on {
            Ok(on) => on,
            Err(reason) => return self.say(reason, Tone::Fault),
        };
        let held = Held::take(&self.home, &on.session.id, By::Window)
            .ok()
            .flatten();
        self.stood.insert(on.session.id.clone(), on.rights);
        let mut wanted = Wanted::kept(on.session, held);
        // A provider alone: the model the owner last had there.
        wanted.on = on.model.is_none().then_some(on.provider);
        wanted.talk.say(tr!(subagent_goes_on), Tone::Heed);
        self.open(wanted, cx);
    }

    /// Takes back what the owner allowed from now on: the next such call is asked about again.
    pub(crate) fn take_back(&mut self, rules: &[String], cx: &mut Context<Self>) {
        let Stage::Talking(live) = &self.stage else {
            return;
        };
        let taken = live
            .parts
            .tools
            .gate()
            .is_some_and(|gate| gate.take_back(rules));
        if taken {
            let rule = text::clean(&rules.join(", "));
            self.say(tr!(taken_back, rule = rule), Tone::Quiet);
        }
        self.pressed_overview(cx);
        cx.notify();
    }

    /// Ticks or unticks the to-do on `line` of the file, as it is shown; it stays where it is until the owner goes.
    pub(crate) fn tick(&mut self, line: usize, cx: &mut Context<Self>) {
        if let Some(folder) = self.overview_folder() {
            let done = self.overview.todos.tick_in_place(&folder, line);
            self.todos_done(done, cx);
        }
        self.pressed_overview(cx);
    }

    /// Shows the ticked ones, or folds them away.
    pub(crate) fn unfold_done(&mut self, cx: &mut Context<Self>) {
        self.overview.todos.unfolded = !self.overview.todos.unfolded;
        self.overview.todos.fold_ticked();
        self.pressed_overview(cx);
        cx.notify();
    }

    /// Enter in the field: what is written there becomes a to-do; it stays where that failed.
    fn add_todo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let item = self.overview.item.read(cx).value().trim().to_owned();
        let Some(folder) = self.overview_folder().filter(|_| !item.is_empty()) else {
            return;
        };
        let done = self.overview.todos.add(&folder, &item);
        if done.is_ok() {
            self.overview
                .item
                .update(cx, |field, cx| field.set_value("", window, cx));
        }
        self.todos_done(done, cx);
    }

    /// A change of the to-dos came about, or not: then the overview says why, over the file as it is now.
    fn todos_done(&mut self, done: Result<(), Failure>, cx: &mut Context<Self>) {
        let name = text::clean(&self.overview.todos.name());
        self.overview.fault = done.err().map(|failure| failure.message(&name));
        if let Some(folder) = self.overview_folder() {
            self.overview.todos.refresh(&folder);
        }
        cx.notify();
    }

    /// The to-dos' file in the program the owner has for it.
    pub(crate) fn open_todos(&mut self, cx: &mut Context<Self>) {
        let path = self.overview.todos.path();
        // Never where a link leads, and nothing but the file the list was read from.
        let plain = path.filter(|path| {
            path.symlink_metadata()
                .is_ok_and(|meta| meta.file_type().is_file())
        });
        if let Some(path) = plain {
            cx.open_with_system(path);
        }
    }

    /// Asks whether the ticked ones go.
    pub(crate) fn ask_drop_todos(&mut self) {
        if self.asking.is_none() && !self.quitting {
            self.ask_owner(Question::DropTodos);
        }
    }

    /// The dialog that asks it.
    pub(super) fn drop_todos_dialog(&self, cx: &mut Context<Self>) -> Dialog {
        let (texts, todos) = (t(), &self.overview.todos);
        let name = text::clean(&todos.name());
        Dialog::new(
            "todos-drop",
            tr!(todos_drop_title, done = todos.done(), name = name),
        )
        .body(fill(texts.todos_drop_about, &[("name", &name)]))
        .key(
            Key::new("todos-drop-no", texts.cancel)
                .on_click(cx.listener(|view, _, _, cx| view.drop_todos_answer(false, cx))),
        )
        .key(
            Key::new("todos-drop-yes", texts.todos_drop)
                .primary()
                .on_click(Self::on_yes(cx, |view, cx| {
                    view.drop_todos_answer(true, cx)
                })),
        )
    }

    /// The owner's answer to it.
    pub(super) fn drop_todos_answer(&mut self, drop: bool, cx: &mut Context<Self>) {
        self.asking = None;
        if let Some(folder) = self.overview_folder().filter(|_| drop) {
            let done = self.overview.todos.clean(&folder).map(|_| ());
            self.todos_done(done, cx);
        }
        // A message that waited for the question goes.
        self.go_on(cx);
        cx.notify();
    }

    /// `/todo`: the list; `/todo open`, `/todo clean`; anything else is a new one.
    pub(super) fn todo(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(folder) = self.overview_folder() else {
            return Ok(());
        };
        let todos = &mut self.overview.todos;
        todos.search_again();
        todos.refresh(&folder);
        let name = text::clean(&todos.name());
        match rest {
            "" => self.show_overview(Tab::Todos, cx),
            "open" if todos.path().is_some() => self.open_todos(cx),
            "open" => return Err(fill(t().todos_no_file, &[("name", &name)])),
            "clean" if todos.done() == 0 => {
                self.say(tr!(todos_nothing_done, name = name), Tone::Quiet);
            }
            "clean" => self.ask_drop_todos(),
            item => {
                todos
                    .add(&folder, item)
                    .map_err(|failure| failure.message(&name))?;
                let said = tr!(todos_added, name = name, item = text::clean(item));
                self.say(said, Tone::Quiet);
            }
        }
        Ok(())
    }

    /// Whether the keys are in its field for a new to-do.
    pub(super) fn writes_todo(&self, window: &Window, cx: &App) -> bool {
        self.overview_stands(cx) != Stands::Not
            && self.overview.item.focus_handle(cx).is_focused(window)
    }

    /// A key while the owner is in the overview, and whether it was the overview's. Escape empties the field, goes back
    /// from an agent to all of them, then leaves the overview — which goes, where it stands in the conversation's
    /// place.
    pub(super) fn key_of_overview(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let stands = self.overview_stands(cx);
        let asked = matches!(&self.stage, Stage::Talking(live) if !live.asks.is_empty());
        let writes = self.writes_todo(window, cx);
        let seeks = self.seeks(window, cx);
        // Where it stands alone the keys are its, also after a click beside everything in it.
        let within = self.overview.focus.contains_focused(window, cx)
            || stands == Stands::Over && self.focus.is_focused(window);
        if stands == Stands::Not
            || !within
            || asked && !writes && !seeks
            || key.modifiers.modified()
            || self.behind_dialog(cx)
        {
            return false;
        }
        // A press of the mouse in it is over once a key comes.
        self.overview.from_message = false;
        let tab = look::now(cx).overview_tab;
        let own = self.overview.focus.is_focused(window) || self.focus.is_focused(window);
        if let Some(open) = &self.overview.file {
            match key.key.as_str() {
                "escape" => self.close_file(cx),
                way if own && open.scrolled_by(way) => cx.notify(),
                _ => return false,
            }
            return true;
        }
        match key.key.as_str() {
            "escape" if writes && !self.overview.item.read(cx).value().is_empty() => {
                self.overview
                    .item
                    .update(cx, |field, cx| field.set_value("", window, cx));
            }
            "escape" if !writes && tab == Tab::Agents && self.overview.agent.is_some() => {
                self.leave_agent(cx);
            }
            "escape" if stands == Stands::Over => self.fold_overview(true, cx),
            "escape" => self.keys_to_message(cx),
            "down" if !writes && !own && tab == Tab::Todos => window.focus_next(cx),
            // The field for a new one is the last of them: its one line has nothing above to go to.
            "up" if !own && tab == Tab::Todos => window.focus_prev(cx),
            way if !writes && own && scrolled_by(self.overview.scroll(tab), way) => cx.notify(),
            _ => return false,
        }
        true
    }

    /// Whether it went — a question has its room — and had the keys in the last frame: no one has them now.
    pub(super) fn overview_left_keys(&self, window: &Window, cx: &App) -> bool {
        self.overview_stands(cx) == Stands::Not && self.overview.focus.contains_focused(window, cx)
    }

    /// Where it stands in the conversation's place the keys are its own: the message's field is not there. Where it
    /// went without the owner's doing, as the window grew narrow, they are the message's again.
    pub(super) fn keep_overview_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overview.had_keys = self.overview.focus.contains_focused(window, cx);
        let asked = matches!(&self.stage, Stage::Talking(live) if !live.asks.is_empty());
        if self.overview_left_keys(window, cx) && !asked && self.page == PageKind::Conversation {
            self.keys_to_message(cx);
            return;
        }
        if self.overview_stands(cx) != Stands::Over
            || self.behind_dialog(cx)
            || self.overview.focus.contains_focused(window, cx)
            // A field of its own was given them before it was drawn.
            || self.writes_todo(window, cx)
            || self.seeks(window, cx)
            || self.panel.read(cx).takes_keys(window, cx)
        {
            return;
        }
        let keys = self.overview.focus.clone();
        // Once this frame is drawn: whoever opened it still has the keys on their way.
        window.defer(cx, move |window, cx| keys.focus(window, cx));
    }
}
