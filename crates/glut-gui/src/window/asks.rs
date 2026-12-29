//! The open question on the window (glut-gui G9): its card before the owner, the presses and keys that answer it by
//! the terminal's rules — plain ones, once the card stood a moment without a key that says nothing to it, a yes only
//! after all it covers was read —, what is filled in on it, and the Details beside it. The word on a project's own
//! settings (`Stage::Trusting`) is asked and answered on the same card.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use glut::mcp::elicit::{self, Reply};
use glut::permissions::Answer;
use glut_app::ask::{self, Settle};
use glut_app::notify;
use glut_app::{forms, text, tr};
use gpui_kit::*;
use schimmer::parts::{DiffRow, Unfold};
use schimmer::shell::Palette;

use super::{ASK_NOTIFICATION, GlutWindow, PageKind, Stage, mono_of, project_name};
use crate::asks::{Details, Open, What};
use crate::card::{self, Beside, Look};
use crate::diffs::{self, Unfolded};
use crate::form::{self, Control, Draft};
use crate::live::Live;
use crate::look;
use crate::texts::t;

/// What the owner presses on a card, with a key of the card's or the keyboard's.
#[derive(Debug, Clone, PartialEq)]
pub enum Press {
    /// An answer to the gate; a plan's yes, into one of its modes, is one too.
    Gate(Answer),
    /// The plan goes back, with what stands in its note.
    SendBack,
    /// The form as it is filled in.
    Send,
    /// The page, opened in the owner's browser.
    Open,
    /// No to a server: it should not ask this again.
    Decline,
    /// A server's question closed without an answer.
    Close,
    /// The provider and the model for an agent or a skill, or none.
    Model(Option<(String, String)>),
    /// Another agent's message begins a turn, or goes unread.
    LetIn(bool),
    /// The project's own settings count, or it is opened without them.
    Trust(bool),
    /// Back to the projects, with none opened.
    Projects,
}

impl Press {
    /// Whether it lets something happen: not before the card was read to its end.
    fn allows(&self) -> bool {
        match self {
            Self::Gate(answer) => !matches!(answer, Answer::Deny),
            Self::Send | Self::Open => true,
            Self::Trust(yes) | Self::LetIn(yes) => *yes,
            Self::SendBack | Self::Decline | Self::Close | Self::Model(_) | Self::Projects => false,
        }
    }
}

/// What lies before a card.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Covered {
    #[default]
    Not,
    /// Nothing, but the owner writes in a field beside it.
    Keys,
    /// A dialog.
    Whole,
}

/// How a question is answered from the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Keyed {
    /// With letters and digits: how many scopes it offers.
    Gate(usize),
    /// Likewise: how many modes a plan offers.
    Plan(usize),
    Page,
    /// Its fields and choices have the keys.
    Form,
    Model,
    /// Another agent's message.
    Waits,
    /// The word on a project's own settings.
    Trust,
}

impl Keyed {
    fn of(open: &Open) -> Self {
        match &open.what {
            What::Gate(gate) if gate.is_plan() => Self::Plan(gate.request.scopes.len()),
            What::Gate(gate) => Self::Gate(gate.request.scopes.len()),
            What::Server(asked, _) => match asked.what {
                elicit::What::Page { .. } => Self::Page,
                _ => Self::Form,
            },
            What::Model(_) => Self::Model,
            What::Waits(_) => Self::Waits,
        }
    }

    /// What `key` presses, if anything.
    fn press(self, key: ask::Key) -> Option<Press> {
        use ask::Key::{Char, Escape};
        match (self, key) {
            // The terminal's `a` for always stands on no key of the card, and begins too many words.
            (Self::Gate(_), Char('a')) => None,
            (Self::Gate(scopes), key) => ask::answer_of(key, scopes).map(Press::Gate),
            (Self::Plan(_), Char('y' | 'j' | '1')) => Some(Press::Gate(Answer::Allow)),
            (Self::Plan(modes), Char(digit @ '2'..='9')) => {
                let at = digit as usize - '1' as usize;
                (at < modes).then_some(Press::Gate(Answer::AllowWithin(at as u8)))
            }
            (Self::Plan(_), Escape) => Some(Press::SendBack),
            (Self::Page, Char('o')) => Some(Press::Open),
            (Self::Page, Char('n')) => Some(Press::Decline),
            (Self::Page | Self::Form, Escape) => Some(Press::Close),
            (Self::Model, Escape) => Some(Press::Model(None)),
            (Self::Waits, Char('y' | 'j')) => Some(Press::LetIn(true)),
            (Self::Waits, Char('n')) => Some(Press::LetIn(false)),
            (Self::Trust, Char('y' | 'j')) => Some(Press::Trust(true)),
            (Self::Trust, Char('n')) => Some(Press::Trust(false)),
            (Self::Trust, Escape) => Some(Press::Projects),
            _ => None,
        }
    }

    /// Whether what stands on its card hears the keys itself, wherever they are on it.
    fn hears_itself(self) -> bool {
        matches!(self, Self::Form | Self::Model)
    }
}

impl GlutWindow {
    /// The question on the card, where the page shows it.
    fn standing(&self) -> Option<&Open> {
        match &self.stage {
            Stage::Talking(live) if self.page == PageKind::Conversation => live.asks.first(),
            _ => None,
        }
    }

    /// Whether what stands on the card is another agent's message: nothing waits for the word on it, and the owner
    /// writes on beside it.
    pub(super) fn letter_stands(&self) -> bool {
        self.standing().is_some_and(Open::waits)
    }

    /// Enter in the empty field lets the other agent's message on the card in, once it stood a moment and was read;
    /// whether there is one.
    pub(super) fn enter_lets_in(&mut self, anew: bool, cx: &mut Context<Self>) -> bool {
        let Some((Keyed::Waits, settle)) = self.asked_now() else {
            return false;
        };
        if !anew || !settle.settled() {
            self.typed_on(cx);
        } else if self.reading.done() {
            self.answer_held(true, cx);
        } else {
            self.reading.call(look::reading_scale(cx));
            self.typed_on(cx);
        }
        true
    }

    /// The arrows and the page keys move another agent's message on the card, though the empty field has them, as the
    /// card says; whether it moved. At its ends they are the field's again: ↑ there brings back what was sent.
    pub(super) fn scrolls_letter(&mut self, key: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(way) = scrolls(&key.key).filter(|_| self.letter_stands()) else {
            return false;
        };
        let moved = self.reading.scroll(way, look::reading_scale(cx));
        if moved {
            cx.notify();
        }
        moved
    }

    /// How what stands before the owner is answered, and since when it stands: the question, or the word on a project.
    fn asked_now(&self) -> Option<(Keyed, Settle)> {
        match &self.stage {
            Stage::Trusting { settle, .. } => Some((Keyed::Trust, *settle)),
            _ => self.standing().map(|open| (Keyed::of(open), open.settle)),
        }
    }

    /// Whether something stands before the owner that waits for an answer.
    pub(super) fn asks_now(&self) -> bool {
        self.asked_now().is_some()
    }

    /// A press of the mouse began on the card: whether it `counts`, the window being in front already.
    pub(crate) fn press_began(&mut self, counts: bool) {
        self.pressed = counts.then(Instant::now);
        self.struck = None;
    }

    /// A question came up: its page is brought up, and the system says so where the owner looks elsewhere.
    pub(super) fn ask_came(&mut self, cx: &mut Context<Self>) {
        let letter = matches!(&self.stage, Stage::Talking(live)
            if live.asks.last().is_some_and(crate::asks::Open::waits));
        if !letter {
            // The turn stands still until it is answered.
            self.close_gallery(cx);
        }
        if letter && self.page != PageKind::Conversation {
            self.say_letter(cx);
        } else if self.page != PageKind::Conversation {
            // A card nobody sees would leave the turn waiting.
            self.page = PageKind::Conversation;
            self.pressed = None;
        }
        let Stage::Talking(live) = &self.stage else {
            return;
        };
        self.tell_asked(live, ASK_NOTIFICATION, cx);
    }

    /// The system says that `live` asks something, where the owner looks elsewhere: the project and the kind of
    /// question, never the model's or a command's words — a lock screen shows them.
    pub(super) fn tell_asked(
        &self,
        live: &Live,
        tag: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        if let Some(open) = live.asks.last()
            && self.told(live).tells_asks()
        {
            let kind = match &open.what {
                What::Gate(gate) => notify::ask_kind(&gate.request.tool),
                What::Server(..) => tr!(notify_ask_server).to_owned(),
                What::Model(_) => tr!(notify_ask_model).to_owned(),
                What::Waits(_) => t().letter_waits.to_owned(),
            };
            self.notify_system(tag, t().notify_title, &live.folder, &kind, cx);
        }
    }

    /// The card of `open`.
    pub(super) fn question_card(
        &self,
        open: &Open,
        view: WeakEntity<Self>,
        cx: &App,
    ) -> AnyElement {
        let held = open
            .details()
            .filter(|_| !self.details_fit())
            .map(|details| {
                let rows = match &self.diff_rows {
                    Some((number, rows)) if *number == open.number => {
                        diffs::shortened(Arc::clone(rows), &self.unfolded.1)
                    }
                    _ => Arc::new([]),
                };
                (details, rows)
            });
        let look = self.look(view, held, cx);
        let draft = self.draft.as_ref().filter(|draft| draft.of == open.number);
        match &open.what {
            What::Gate(gate) if gate.is_plan() => {
                card::plan(gate, draft.and_then(Draft::note), &look)
            }
            What::Gate(gate) => card::gate(gate, &look),
            What::Server(asked, _) => form::server(asked, draft, &look, cx),
            What::Model(_) => form::model(draft, &look, cx),
            What::Waits(waits) => card::waits(waits, &look),
        }
    }

    fn look<'a>(
        &'a self,
        view: WeakEntity<Self>,
        held: Option<(&'a Details, Arc<[DiffRow]>)>,
        cx: &App,
    ) -> Look<'a> {
        Look {
            view,
            held,
            reading: &self.reading,
            focus: &self.ask_focus,
            room: self.page_width / look::reading_scale(cx),
            narrow: self.tight,
            palette: Palette::of(cx),
            mono: mono_of(cx),
        }
    }

    /// The card that asks for the word on what the project in `folder` brings along.
    pub(super) fn trust_card(
        &self,
        folder: &Path,
        offered: &[String],
        cx: &Context<Self>,
    ) -> AnyElement {
        let look = self.look(cx.entity().downgrade(), None, cx);
        let folder_shown = text::revealed(&folder.display().to_string());
        card::trust(
            &text::clean(&project_name(folder)),
            &folder_shown,
            offered,
            &look,
        )
    }

    /// A key of the card was clicked: it answers only where the press began on the card after the card had settled, in
    /// a window already in front. `typed`: the keyboard pressed it where it has the focus, by the same rules.
    pub(crate) fn clicked(
        &mut self,
        press: Press,
        typed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (began, struck) = (self.pressed.take(), self.struck.take());
        let at = if typed {
            struck.filter(|at| window.is_window_active() && self.keys_settled(*at))
        } else {
            began
        };
        match at {
            Some(at) => self.press_at(press, at, window, cx),
            None if typed => self.typed_on(cx),
            None => {}
        }
    }

    /// Presses `press`, begun at `at`: where the card had stood long enough by then, and was read as far as it wants. A
    /// yes that comes too soon for that turns a page on instead, and the card says what it waits for.
    fn press_at(&mut self, press: Press, at: Instant, window: &mut Window, cx: &mut Context<Self>) {
        let stood = self
            .asked_now()
            .is_some_and(|(_, settle)| settle.settled_at(at));
        if stood && (self.reading.done() || !press.allows()) {
            self.press(press, window, cx);
            self.after_answer(cx);
        } else {
            if stood {
                self.reading.call(look::reading_scale(cx));
            }
            self.typed_on(cx);
        }
        cx.notify();
    }

    fn press(&mut self, press: Press, window: &mut Window, cx: &mut Context<Self>) {
        match press {
            Press::Trust(trusted) => return self.trust_answer(trusted, cx),
            Press::Projects => return self.back_to_projects(cx),
            Press::LetIn(yes) => return self.answer_held(yes, cx),
            _ => {}
        }
        // What was written about a plan goes with either answer.
        let note = self
            .draft
            .as_ref()
            .and_then(Draft::note)
            .map(|note| note.read(cx).value().to_string())
            .unwrap_or_default();
        let Stage::Talking(live) = &mut self.stage else {
            return;
        };
        match press {
            Press::Gate(answer) => {
                // The owner's words about a team's plan reach whoever builds it too.
                if answer != Answer::Deny && live.asks_plan() {
                    self.team.owner_adds(live.seat.id, &live.parts, &note);
                }
                live.about_plan(&note);
                live.answer(answer);
            }
            Press::SendBack => {
                live.about_plan(&note);
                live.answer(Answer::Deny);
            }
            Press::Send => {
                let values = match (live.asks.first().map(|open| &open.what), &mut self.draft) {
                    (Some(What::Server(asked, _)), Some(draft)) => match &asked.what {
                        elicit::What::Form(form) => draft.values(form, window, cx),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(values) = values {
                    live.answer_server(Reply::Accept(values));
                }
            }
            Press::Open => Self::open_page(live, cx),
            Press::Decline => live.answer_server(Reply::Decline),
            Press::Close => live.answer_server(Reply::Cancel),
            Press::Model(model) => live.answer_model(model),
            Press::Trust(_) | Press::Projects | Press::LetIn(_) => {}
        }
    }

    /// Opens the page a server asks the owner to visit; the server hears yes once that is under way.
    fn open_page(live: &mut Live, cx: &mut Context<Self>) {
        let Some((asked, reply)) = live.take_server() else {
            return;
        };
        let elicit::What::Page { url, .. } = asked.what else {
            return;
        };
        let session = live.kept.id.clone();
        let opened = cx.background_spawn(async move { forms::open_page(&asked.server, &url) });
        cx.spawn(async move |view, cx| {
            let (said, tone) = opened.await;
            let _ = reply.send(Reply::Accept(Default::default()));
            view.update(cx, |view, cx| {
                if let Some(live) = view.live_of(&session) {
                    live.talk.say(said, tone);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The owner chose something for field `at` of the form — once its card had settled, as with every press.
    pub(crate) fn fill(&mut self, at: usize, value: Control, cx: &mut Context<Self>) {
        // Going from field to field with ⇥ starts the time anew for an answer, not for what is filled in.
        let settled = self.tabbing || self.standing().is_some_and(|open| open.settle.settled());
        if let Some(draft) = self.draft.as_mut().filter(|_| settled) {
            draft.set(at, value);
        }
        cx.notify();
    }

    /// The owner picked a model of the card's list.
    pub(super) fn give_model(&mut self, provider: String, model: String, cx: &mut Context<Self>) {
        // Without a press, the keyboard picked it.
        let at = self.pressed.take().unwrap_or_else(Instant::now);
        self.in_window(cx, move |view, window, cx| {
            view.press_at(Press::Model(Some((provider, model))), at, window, cx);
        });
    }

    /// Unfolds gap `gap` of question `number`'s change.
    pub(crate) fn unfold(&mut self, number: u64, gap: usize, way: Unfold, cx: &mut Context<Self>) {
        if self.unfolded.0 != number {
            self.unfolded = (number, Unfolded::default());
        }
        self.unfolded.1.unfold(gap, way);
        self.diff_rows = None;
        cx.notify();
    }

    /// A key while a card is on the page: plain keys are the card's — none reaches the input meanwhile —, and one
    /// answers only by the terminal's rules ([`card_key`]), in a window in front, once the card settled. On another
    /// page the question's card is not seen, so no key answers it. What the owner fills in has the keys while it is
    /// there.
    pub(super) fn on_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // GPUI hands a key that was stopped on to the first that listens, all the same.
        if std::mem::take(&mut self.taken) {
            cx.stop_propagation();
            return;
        }
        if self.card_covered(window, cx) != Covered::Not {
            return;
        }
        let Some((keyed, settle)) = self.asked_now() else {
            return;
        };
        let on_the_card = self.ask_focus.is_focused(window) || self.focus.is_focused(window);
        if self.fills(window, cx) || (keyed.hears_itself() && !on_the_card) {
            return;
        }
        // A key of the card that has the focus is pressed with these: it hears them itself.
        if presses(&event.keystroke) && self.on_a_key(window, cx) {
            return;
        }
        let pressed = card_key(event);
        if pressed == CardKey::Passes {
            return;
        }
        cx.stop_propagation();
        if let CardKey::Scrolls(way) = pressed {
            self.reading.scroll(way, look::reading_scale(cx));
            cx.notify();
            return;
        }
        let CardKey::Plain(key) = pressed else {
            self.typed_on(cx);
            return;
        };
        if !settle.settled() || !self.keys_settled(Instant::now()) || !window.is_window_active() {
            self.typed_on(cx);
            return;
        }
        if matches!(keyed, Keyed::Plan(_)) && key == ask::Key::Char('n') {
            if let Some(note) = self.draft.as_ref().and_then(Draft::note) {
                note.focus_handle(cx).focus(window, cx);
            }
            return;
        }
        match keyed.press(key) {
            Some(press) => self.press_at(press, Instant::now(), window, cx),
            None => self.typed_on(cx),
        }
    }

    /// Whether a key or a choice of the card has the keys, not the card itself.
    fn on_a_key(&self, window: &Window, cx: &App) -> bool {
        self.ask_focus.contains_focused(window, cx) && !self.ask_focus.is_focused(window)
    }

    /// A key while the card stands, before anything on it hears it; whether the window took it. ⇥ goes from one of its
    /// keys to the next, and Enter and the space bar press the one they are on: for them the owner's rule holds as for
    /// a letter — nothing answers that came in the middle of a message typed on, or before the card had stood a moment.
    pub(super) fn key_of_card(
        &mut self,
        key: &Keystroke,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let held = &key.modifiers;
        if held.control || held.alt || held.platform || held.function || self.fills(window, cx) {
            return false;
        }
        let Some((keyed, settle)) = self.asked_now() else {
            return false;
        };
        if !self.ask_focus.contains_focused(window, cx) {
            return false;
        }
        let moves = [
            "up", "down", "left", "right", "pageup", "pagedown", "home", "end", "escape",
        ];
        let name = key.key.as_str();
        if moves.contains(&name) {
            return false;
        }
        let ready = settle.settled() && self.keys_settled(Instant::now()) || self.tabbing;
        if name == "tab" {
            self.typed_on(cx);
            self.tabbing = ready;
            return !ready;
        }
        if presses(key) && self.on_a_key(window, cx) {
            if !ready {
                self.typed_on(cx);
                return true;
            }
            // Held down it comes again: it began with the first.
            self.struck.get_or_insert_with(Instant::now);
            return false;
        }
        (self.tabbing, self.struck) = (false, None);
        if keyed.hears_itself() && self.on_a_key(window, cx) {
            self.typed_on(cx);
            return !ready;
        }
        false
    }

    /// A key came that answers nothing: too early, held, or one of a message typed on without looking. The card's time
    /// starts anew, so an answer always follows a moment without typing.
    pub(super) fn typed_on(&mut self, cx: &mut Context<Self>) {
        match &mut self.stage {
            Stage::Trusting { settle, .. } => settle.restart(),
            Stage::Talking(live) => live.asks.restart(),
            _ => {}
        }
        cx.notify();
    }

    /// Whether the owner writes in a field of the card.
    fn fills(&self, window: &Window, cx: &App) -> bool {
        let writes = |draft: &Draft| draft.writes(window, cx);
        self.standing().is_some() && self.draft.as_ref().is_some_and(writes)
    }

    /// Enter and Escape in a field of the card, before the field hears them: the one takes what is filled in — a
    /// server's form it only brings to its Send —, the other goes back to the card, where it closes it.
    pub(super) fn key_of_field(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if key.modifiers.modified() || !self.fills(window, cx) {
            return false;
        }
        match key.key.as_str() {
            "escape" => self.ask_focus.focus(window, cx),
            way @ ("up" | "down") => {
                let Some(draft) = self.draft.as_mut().filter(|draft| draft.searches()) else {
                    return false;
                };
                draft.step(way == "down", cx);
            }
            "enter" => {
                let press = match self.standing().map(Keyed::of) {
                    Some(Keyed::Form) => {
                        self.go_to_send(window, cx);
                        None
                    }
                    Some(Keyed::Plan(_)) => Some(Press::SendBack),
                    Some(Keyed::Model) => self
                        .draft
                        .as_ref()
                        .and_then(|draft| draft.picked(cx))
                        .map(|model| Press::Model(Some(model))),
                    _ => None,
                };
                if let Some(press) = press.filter(|_| window.is_window_active()) {
                    self.press_at(press, Instant::now(), window, cx);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// Enter in a field of a server's form sends nothing — ⇥ in the input means "after this turn", so what the owner
    /// went on writing may be a message to Glut —: it goes on to Send, or to the field that is not right yet.
    fn go_to_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.reading.done() {
            // More of it is to be seen first, as before any yes.
            return self.reading.call(look::reading_scale(cx));
        }
        let Stage::Talking(live) = &self.stage else {
            return;
        };
        let fits = match (live.asks.first().map(|open| &open.what), &mut self.draft) {
            (Some(What::Server(asked, _)), Some(draft)) => match &asked.what {
                elicit::What::Form(form) => draft.values(form, window, cx).is_some(),
                _ => false,
            },
            _ => false,
        };
        if fits {
            self.tabbing = false;
            self.typed_on(cx);
            self.reading.to_keys(window, cx);
        }
    }

    /// Escape on a choice or a key of the card, which did not want it itself: it closes the card.
    pub(crate) fn key_on_card(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(keyed) = self
            .standing()
            .map(Keyed::of)
            .filter(|keyed| keyed.hears_itself())
        else {
            return;
        };
        if card_key(event) == CardKey::Plain(ask::Key::Escape)
            && window.is_window_active()
            && self.keys_settled(Instant::now())
            && let Some(press) = keyed.press(ask::Key::Escape)
        {
            cx.stop_propagation();
            self.press_at(press, Instant::now(), window, cx);
        }
    }

    /// What keeps the keys from the card: a dialog lies over it, or the overview the owner writes a to-do in, or the
    /// owner writes in a field of the panel's, the search's or the overview's. Once they are the card's again its time
    /// starts anew: the key that closed the dialog, pressed twice, answers nothing. Beside a field the card is in sight
    /// all along: there it does so for the keys alone, and a press on it — which takes the keys from the field as it
    /// begins — counts.
    fn card_covered(&mut self, window: &Window, cx: &mut Context<Self>) -> Covered {
        let covered = if self.behind_dialog(cx) || self.overview_hides_card(cx) {
            Covered::Whole
        } else if self.finds(window, cx) && !self.find_waits(cx)
            || self.panel.read(cx).takes_keys(window, cx)
            || self.writes_todo(window, cx)
            || self.seeks(window, cx)
            || self.letter_stands() && !self.ask_focus.contains_focused(window, cx)
        {
            Covered::Keys
        } else {
            Covered::Not
        };
        let before = std::mem::replace(&mut self.covered, covered);
        if covered == Covered::Not {
            match before {
                Covered::Whole => {
                    self.uncovered = true;
                    match &mut self.stage {
                        Stage::Trusting { settle, .. } => settle.restart(),
                        Stage::Talking(live) => live.asks.restart(),
                        _ => {}
                    }
                }
                Covered::Keys => self.keys_back = Some(Instant::now()),
                Covered::Not => return covered,
            }
            cx.notify();
        }
        covered
    }

    /// Whether a key pressed at `at` may answer: not right after the owner wrote in a field beside the card.
    fn keys_settled(&self, at: Instant) -> bool {
        self.keys_back.is_none_or(|back| at >= back + ask::SETTLE)
    }

    /// Before a card is drawn: its time starts, what it wants filled in is laid out, and it takes the keys where
    /// nothing on it has them — but not from a field beside it that the owner writes in. With no card left they go
    /// back to the input.
    pub(super) fn stand_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let covered = self.card_covered(window, cx);
        if covered == Covered::Whole {
            return;
        }
        self.lay_out_draft(window, cx);
        self.lay_out_change();
        // Which it is, the places the keys can be in on it — its keys, and each field —, and what stands beside it.
        let asked = match &self.stage {
            Stage::Trusting { number, .. } => Some((*number, 1, Beside::Nothing)),
            Stage::Talking(live) => live.asks.first().map(|open| {
                let fields = self.draft.as_ref().map_or(0, Draft::fields);
                (open.number, 1 + fields, card::wanted_beside(open))
            }),
            _ => None,
        };
        if let Some((number, parts, wanted)) = asked {
            if self.reading.begins(number, parts, cx) {
                (self.struck, self.tabbing) = (None, false);
                // How much of it is in view is known only once it was laid out: the card says so in the next frame.
                cx.on_next_frame(window, |_, _, cx| cx.notify());
            }
            let wanted = if self.details_fit() {
                wanted
            } else {
                Beside::Nothing
            };
            self.reading.wants(wanted);
        }
        let reads = self.reads_blocks(window);
        let standing = match &mut self.stage {
            Stage::Trusting { settle, .. } => Some(settle),
            Stage::Talking(live) if self.page == PageKind::Conversation => {
                live.asks.first_mut().map(|open| &mut open.settle)
            }
            _ => None,
        };
        let carded = std::mem::replace(&mut self.carded, standing.is_some());
        if std::mem::take(&mut self.uncovered) {
            // What had the keys goes with the dialog, once this frame is drawn without it.
            cx.defer_in(window, |view, window, cx| {
                let talks = matches!(view.stage, Stage::Talking(_)) && !view.behind_dialog(cx);
                if talks && !view.focus.contains_focused(window, cx) {
                    view.focus.focus(window, cx);
                    cx.notify();
                }
            });
        }
        // What had the keys went with the card before, or never was in this window. Whoever reads the conversation with
        // them keeps them: the next `j` there would be a yes here. ⎋ goes on to the card.
        let lost = !self.focus.contains_focused(window, cx) && !reads;
        if let Some(settle) = standing {
            settle.shown();
            if covered == Covered::Keys {
                if self.letter_stands() && (lost || self.focus.is_focused(window)) {
                    self.input.focus_handle(cx).focus(window, cx);
                }
                return;
            }
            // The field gives them up: a key bound to one of its actions would be heard there, not by the card.
            if lost
                || self.focus.is_focused(window)
                || self.overview_left_keys(window, cx)
                || self.finds(window, cx)
                || self.input.focus_handle(cx).is_focused(window)
                || self.resting.focus_handle(cx).is_focused(window)
            {
                self.ask_focus.focus(window, cx);
            }
        } else if covered == Covered::Not
            && matches!(self.stage, Stage::Talking(_))
            && self.page == PageKind::Conversation
            && (self.focus.is_focused(window)
                || carded && (lost || self.ask_focus.contains_focused(window, cx)))
        {
            self.input.focus_handle(cx).focus(window, cx);
        }
    }

    /// The open question's draft: made as its card first stands, gone with it.
    fn lay_out_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = match &self.stage {
            Stage::Talking(live) => live.asks.first(),
            _ => None,
        };
        let Some(open) = open else {
            self.draft = None;
            return;
        };
        if self
            .draft
            .as_ref()
            .is_some_and(|draft| draft.of == open.number)
        {
            return;
        }
        self.draft = Draft::of(open, window, cx);
        if let Some(draft) = self.draft.as_ref().filter(|draft| draft.wants_models()) {
            form::read_models(self.home.clone(), draft.of, cx);
        }
    }

    /// The rows of the first open question's change.
    fn lay_out_change(&mut self) {
        let Stage::Talking(live) = &self.stage else {
            return;
        };
        let Some(open) = live.asks.first() else {
            return;
        };
        let Some(Details::Change { files, .. }) = open.details() else {
            return;
        };
        if matches!(&self.diff_rows, Some((number, _)) if *number == open.number) {
            return;
        }
        if self.unfolded.0 != open.number {
            self.unfolded = (open.number, Unfolded::default());
        }
        let rows = diffs::rows(files, &self.unfolded.1);
        self.diff_rows = Some((open.number, rows));
    }

    /// The Details slab of the first open question, where it shows something and the window has the room: an edit's
    /// change, a rename's, the plan, Glut's own file. Elsewhere it stands on the card.
    pub(super) fn details(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.page != PageKind::Conversation || !self.details_fit() {
            return None;
        }
        let Stage::Talking(live) = &self.stage else {
            return None;
        };
        let open = live.asks.first()?;
        let shown = open.details()?;
        let rows = match &self.diff_rows {
            Some((number, rows)) if *number == open.number => Arc::clone(rows),
            _ => Arc::new([]),
        };
        let view = cx.entity().downgrade();
        let p = Palette::of(cx);
        let mono = mono_of(cx);
        let content = card::details(open.number, shown, rows, view, &self.reading, &p, &mono);
        Some(look::reading(content, cx).into_any_element())
    }
}

/// Whether `key` presses what has the focus.
fn presses(key: &Keystroke) -> bool {
    !key.modifiers.modified() && matches!(key.key.as_str(), "enter" | "space")
}

/// What a key is to an open question's card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CardKey {
    /// One of the window's own shortcuts (⌘, ⌃, ⌥, fn): not the card's.
    Passes,
    /// Kept from the input, answering nothing: held down, shifted, or no key of a letter's kind.
    Kept,
    /// Scrolls the card.
    Scrolls(card::Way),
    /// A plain press that may answer.
    Plain(ask::Key),
}

/// Which way the `key` scrolls, if it does.
fn scrolls(key: &str) -> Option<card::Way> {
    Some(match key {
        "up" => card::Way::Up,
        "down" => card::Way::Down,
        "pageup" => card::Way::PageUp,
        "pagedown" => card::Way::PageDown,
        _ => return None,
    })
}

/// Reads a key for the card by the terminal's rules: plain keys only, no key held down.
fn card_key(event: &KeyDownEvent) -> CardKey {
    let held = &event.keystroke.modifiers;
    if held.control || held.alt || held.platform || held.function {
        return CardKey::Passes;
    }
    // Scrolling answers nothing, so a held key may.
    if let Some(way) = scrolls(&event.keystroke.key) {
        return CardKey::Scrolls(way);
    }
    if event.is_held || held.shift {
        return CardKey::Kept;
    }
    let key = event.keystroke.key.as_str();
    let mut chars = key.chars();
    match (key, chars.next(), chars.next()) {
        ("escape", _, _) => CardKey::Plain(ask::Key::Escape),
        (_, Some(c), None) => CardKey::Plain(ask::Key::Char(c)),
        _ => CardKey::Kept,
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: GPUI's own `test` attribute would come with it.
    use glut::permissions::Answer;
    use glut_app::ask;
    use gpui_kit::{KeyDownEvent, Keystroke};

    use super::{CardKey, Keyed, Press, card_key};

    fn press(keys: &'static str, is_held: bool) -> CardKey {
        card_key(&KeyDownEvent {
            keystroke: Keystroke::parse(keys).expect("a keystroke"),
            is_held,
            prefer_character_input: false,
        })
    }

    #[test]
    fn only_a_plain_single_press_may_answer_the_card() {
        assert_eq!(press("y", false), CardKey::Plain(ask::Key::Char('y')));
        assert_eq!(press("escape", false), CardKey::Plain(ask::Key::Escape));
        assert_eq!(press("y", true), CardKey::Kept, "held down");
        assert_eq!(press("shift-y", false), CardKey::Kept);
        assert_eq!(press("enter", false), CardKey::Kept);
        assert_eq!(press("cmd-y", false), CardKey::Passes);
        assert_eq!(press("ctrl-n", false), CardKey::Passes);
    }

    #[test]
    fn a_plans_digits_are_its_modes_and_its_escape_sends_it_back() {
        let plan = Keyed::Plan(3);
        let digit = |digit| plan.press(ask::Key::Char(digit));
        assert_eq!(digit('1'), Some(Press::Gate(Answer::Allow)));
        assert_eq!(digit('3'), Some(Press::Gate(Answer::AllowWithin(2))));
        assert_eq!(digit('4'), None);
        assert_eq!(digit('a'), None, "a plan is approved once");
        assert_eq!(plan.press(ask::Key::Escape), Some(Press::SendBack));
    }

    #[test]
    fn only_what_lets_something_happen_waits_for_the_cards_end() {
        assert!(Press::Send.allows() && Press::Open.allows());
        assert!(Press::Gate(Answer::AllowWithin(1)).allows());
        for press in [Press::Gate(Answer::Deny), Press::SendBack, Press::Close] {
            assert!(!press.allows(), "{press:?}");
        }
    }
}
