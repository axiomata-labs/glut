//! The sessions that go on while the window shows another (S9): one left at work stays alive here, its reports taken as
//! they come and what waits in it sent on, until the owner comes back to it. None of it touches the page: that one asks
//! or is done is a mark at its row and in the pill — never laid over the session in the window (G8).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use glut::permissions::{Granted, Mode};
use glut::{Effort, FinishReason};
use glut_app::budget::Budget;
use glut_app::goes_on::Rights;
use glut_app::looping::Ended as LoopEnded;
use glut_app::session::{Engine, Parts, Report};
use glut_app::team::{BACKGROUND_ASKED, Team, Told, told};
use glut_app::tell;
use glut_app::text::{self, Tone};
use glut_app::{projects, said, tr, worktree};
use gpui_kit::component::input::InputState;
use gpui_kit::*;
use schimmer::parts::{Dialog, Key, Notice, NoticeTone, Toast, show_toast};
use tokio::sync::mpsc;

use super::commands::Question;
use super::loops::Round;
use super::{ASK_NOTIFICATION, Branch, END_NOTIFICATION, GlutWindow, Next, PageKind, Stage, keys};
use crate::asks;
use crate::changes::Changes;
use crate::commands::{self, Known};
use crate::form::Draft;
use crate::live::{After, Hold, Inbox, Live, Wanted, Work};
use crate::panel::{Ended, Runs, Shown, State};
use crate::pictures::Picture;
use crate::pill::Rest;
use crate::talk::{Does, Entry, List};
use crate::texts::{fill, t};

/// How many sessions that are done stay ready to go on behind the window, the last ones: an older one ends, as a
/// resting one does when the window leaves it.
const MOST_RESTING: usize = 4;
/// The most cells of a message that name the session still being made for it.
const BEGUN_CELLS: usize = 48;
/// How long the window has said that a session waits before it says so of others.
const ASKED_AGAIN: Duration = Duration::from_secs(8);
/// The commands that show another session, or none.
const LEAVING: [&str; 8] = [
    "clear", "close", "show", "split", "resume", "search", "projects", "quit",
];
/// How often the window looks after the sessions it left: whether a command still runs in one, and how long one rests.
const LOOKS_EVERY: Duration = Duration::from_secs(5);
/// After so many looks at rest one ends, ten minutes: another Glut can go on with it then, and here it is opened again.
pub(super) const MOST_LOOKS: u32 = 120;

/// A session behind the one in the window.
pub(super) struct Behind {
    pub(super) live: Box<Live>,
    /// The task that carries its reports; dropped, it stops.
    carry: Option<Task<()>>,
    /// The project it belongs to.
    project: PathBuf,
    /// What the owner began to fill in on its open question's card.
    draft: Option<Draft>,
    /// Its page of changes, with what the owner began to write there.
    changes: Option<Changes>,
    /// The provider it was to go on with, which names no model: the owner picks one once they look.
    choose: Option<String>,
    /// How often the window saw it with nothing to do since it last had something.
    rested: u32,
}

impl Behind {
    /// The fields the owner began to write in there, and what each asks for.
    pub(super) fn hinted(&self) -> impl Iterator<Item = (&Entity<InputState>, &'static str)> {
        let card = self.draft.as_ref().and_then(Draft::hinted);
        let changes = self.changes.as_ref().and_then(Changes::hinted);
        card.into_iter().chain(changes)
    }
}

/// What goes on in the running sessions.
#[derive(Debug, Clone, Default)]
pub(super) struct AtWork {
    /// How many are at work.
    pub(super) busy: usize,
    /// The subagents beside their turns, by name ([`Live::subagents_named`]).
    pub(super) beside: Option<String>,
    /// One of them runs a command of the owner's own.
    pub(super) own: bool,
    /// An agent left a command running.
    pub(super) job: bool,
    /// A loop runs, or its next round is being made.
    pub(super) looping: bool,
    /// Something the owner wrote waits in one behind the window, or for one that is being made.
    pub(super) unread: bool,
    /// A helper has a copy of its own, with work in it that may not have been taken.
    pub(super) copies: bool,
    /// An arena's models work, or wait for the owner's pick.
    pub(super) arena: bool,
}

/// What would go with a running session if it ended now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Goes {
    /// It is at work, or runs a command of the owner's own.
    pub(super) works: bool,
    /// Its subagents beside the turns, by name, and what they answered that no turn read yet.
    pub(super) beside: Option<String>,
    /// A command its agent left running.
    pub(super) job: bool,
    /// A message of the owner's that waits in it.
    pub(super) waits: bool,
    /// What the owner began to write on its changes.
    pub(super) notes: bool,
    /// The loop it runs.
    pub(super) looping: bool,
    /// The helpers it leads.
    pub(super) helpers: bool,
    /// What it or a helper of it changed in a copy of its own, where nobody took it.
    pub(super) copy: bool,
}

impl Goes {
    fn any(&self) -> bool {
        *self != Self::default()
    }

    /// For the owner who is asked whether it is to end.
    pub(super) fn says(&self) -> String {
        let texts = t();
        let beside = self.beside.as_ref();
        let beside = beside.map(|who| fill(texts.ends_subagents, &[("who", who)]));
        let beside = beside.as_deref().unwrap_or_default();
        let says = [
            (self.works, texts.close_works),
            (self.beside.is_some(), beside),
            (self.job, texts.close_job),
            (self.looping, texts.close_loop),
            (self.waits, texts.close_waits),
            (self.notes, texts.close_notes),
            (self.helpers, texts.close_helpers),
            (self.copy, texts.close_copy),
        ];
        let says: Vec<&str> = says
            .iter()
            .filter(|(goes, _)| *goes)
            .map(|(_, says)| *says)
            .collect();
        if says.is_empty() {
            texts.close_rests.to_owned()
        } else {
            says.join("\n\n")
        }
    }

    /// Why it is not deleted now.
    pub(super) fn keeps(&self) -> Option<&'static str> {
        let texts = t();
        let keeps = [
            (
                self.works || self.beside.is_some(),
                texts.session_busy_delete,
            ),
            (self.waits, texts.session_waits_delete),
            (self.notes, texts.session_notes_delete),
            (self.job, texts.session_job_delete),
            (self.looping, texts.session_loop_delete),
            (self.helpers || self.copy, texts.session_team_delete),
        ];
        keeps
            .into_iter()
            .find(|(goes, _)| *goes)
            .map(|(_, why)| why)
    }
}

/// A running session the owner named.
pub(super) struct Named {
    pub(super) id: String,
    /// By its whole name, not by a part of it.
    whole: bool,
}

impl Named {
    pub(super) fn is_whole(&self) -> bool {
        self.whole
    }
}

impl Behind {
    /// One posed for a picture: nothing carries its reports.
    #[cfg(feature = "shots")]
    pub(super) fn posed(live: Live, project: PathBuf) -> Self {
        Self {
            live: Box::new(live),
            carry: None,
            project,
            draft: None,
            changes: None,
            choose: None,
            rested: 0,
        }
    }

    pub(super) fn project(&self) -> &Path {
        &self.project
    }

    /// Whether words of the owner's are begun in its changes.
    pub(super) fn holds_notes(&self, cx: &App) -> bool {
        let changes = self.changes.as_ref();
        changes.is_some_and(|changes| changes.holds_words(cx))
    }

    pub(super) fn state(&self) -> State {
        match state_of(&self.live) {
            _ if self.choose.is_some() => State::Waiting,
            state => state,
        }
    }

    /// Whether something would be lost, or stopped, if it ended now.
    fn is_needed(&self, team: &Team, cx: &App) -> bool {
        self.state() != State::Resting
            || team.needs(self.live.seat.id)
            || holds(&self.live, self.changes.as_ref(), cx)
    }
}

/// The most cells of the name of the session a visit leads back to.
const VISIT_CELLS: usize = 40;

/// A session shown for what it asks alone ([`GlutWindow::visit`]), and the one the owner came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Visit {
    pub(super) to: String,
    from: String,
}

/// How the owner has set `live` up, by its id.
fn set_up(live: &Live) -> (String, Rights) {
    let rights = Rights::of(&live.parts, live.seat.role.as_deref(), &live.rules);
    (live.kept.id.clone(), rights)
}

/// Sets `live` up with `rights`: the same session opened again, or one that goes on from another.
pub(super) fn set_up_as(live: &mut Live, rights: Rights) {
    live.rules.clone_from(&rights.rules);
    match rights.give(&live.parts) {
        Ok(role) => live.seat.role = role,
        Err(reason) => live.talk.say(text::clean(&reason), Tone::Fault),
    }
}

/// How `live` stands by itself.
pub(super) fn state_of(live: &Live) -> State {
    let held = !live.busy() && live.hold == Hold::Word && !live.waiting.is_empty();
    let goal = live.goal.as_ref();
    let asked = goal.is_some_and(|goal| goal.follows() && !goal.goes_on());
    if !live.asks.is_empty() || held || live.waits_for_window() || asked && !live.busy() {
        State::Waiting
    } else if live.busy() || live.runs_own() || live.subagents() > 0 || live.awaits() {
        State::Working
    } else if live.looping.is_some() {
        State::Looping
    } else {
        State::Resting
    }
}

/// Whether `live` holds what must not end with it: its turn, subagents beside it or what they answered, a question of
/// it, a command of the owner's own, a job the agent left running — or words of the owner's that nobody read yet, waiting there or begun in its `changes`.
fn holds(live: &Live, changes: Option<&Changes>, cx: &App) -> bool {
    live.busy()
        || live.runs_own()
        || live.subagents_named().is_some()
        || !live.asks.is_empty()
        || !live.waiting.is_empty()
        || !live.seat.mail.is_empty()
        || live.parts.tools.running_jobs() > 0
        || live.looping.is_some()
        || live.follows_goal()
        || changes.is_some_and(|changes| changes.holds_words(cx))
}

/// `names` one after another, where there are any.
fn listed(names: impl Iterator<Item = String>) -> Option<String> {
    let names: Vec<String> = names.collect();
    (!names.is_empty()).then(|| names.join(" · "))
}

/// Whether `words`, once their turn comes, take the window away from the session they wait in.
pub(super) fn leaves(words: &str) -> bool {
    said::typed(words).is_some_and(|(name, _)| LEAVING.contains(&commands::own(name)))
}

/// `/bg`'s words on their way: the session they are for is still being made.
pub(super) struct Begin {
    pub(super) number: u64,
    words: String,
    pub(super) pictures: Vec<Picture>,
    /// The session they were written in.
    from: String,
    /// The role that session plays, theirs too where they name none: a role narrows.
    role: Option<String>,
    /// They are a loop's: what its session needs.
    pub(super) round: Option<Round>,
}

impl Begin {
    /// Whether it is for the next round of the loop that runs in the session `id`.
    pub(super) fn moves_on(&self, id: &str) -> bool {
        self.from == id && self.round.as_ref().is_some_and(|round| round.goes_on)
    }

    /// Whether it is for the first round of a loop whose words hold `wanted`.
    pub(super) fn begins_loop(&self, wanted: &str) -> bool {
        let first = self.round.as_ref().is_some_and(|round| !round.goes_on);
        first && self.words.to_lowercase().contains(wanted)
    }
}

impl GlutWindow {
    /// The running session `id`, in the window or behind it.
    pub(super) fn live_of(&mut self, id: &str) -> Option<&mut Live> {
        if let Stage::Talking(live) = &mut self.stage
            && live.kept.id == id
        {
            return Some(live);
        }
        let behind = self.behind.iter_mut().find(|one| one.live.kept.id == id)?;
        Some(&mut behind.live)
    }

    /// Every running session, the one in the window first.
    pub(super) fn lives(&mut self) -> impl Iterator<Item = &mut Live> {
        let shown = match &mut self.stage {
            Stage::Talking(live) => Some(&mut **live),
            _ => None,
        };
        let behind = self.behind.iter_mut().map(|one| &mut *one.live);
        shown.into_iter().chain(behind)
    }

    /// Every running session, the one in the window first, to look at.
    pub(super) fn each_live(&self) -> impl Iterator<Item = &Live> {
        let shown = match &self.stage {
            Stage::Talking(live) => Some(&**live),
            _ => None,
        };
        shown
            .into_iter()
            .chain(self.behind.iter().map(|one| &*one.live))
    }

    /// Carries the reports of session `id` into the window as long as the task is held.
    pub(super) fn carries(id: String, inbox: Inbox, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                // The lock is held only while waiting here: the window's end takes what is left once this is gone.
                let report = inbox.lock().await.recv().await;
                let Some(report) = report else { break };
                let told = this.update(cx, |view, cx| view.report_of(&id, report, cx));
                if told.is_err() {
                    break;
                }
            }
        })
    }

    /// A report of the running session `id`; one that ended has nothing to say any more.
    pub(super) fn report_of(&mut self, id: &str, report: Report, cx: &mut Context<Self>) {
        let Some(report) = self.goal_hears(id, report, cx) else {
            return;
        };
        let Some(report) = self.heard(id, report, cx) else {
            return;
        };
        let streams = Self::streams(&report);
        if let Some(at) = self.behind.iter().position(|one| one.live.kept.id == id) {
            self.report_behind(at, report, cx);
        } else if matches!(&self.stage, Stage::Talking(live) if live.kept.id == id) {
            self.report(report, cx);
        }
        self.told_others(id, streams, cx);
        if !streams {
            self.step_loops(cx);
            self.watch_subagents(cx);
        }
    }

    /// Whether the window keeps `live` as it leaves it: what holds something, and what the owner wrote in here or began
    /// to — for them to come back to as they left it.
    pub(super) fn stays(&self, live: &Live, cx: &App) -> bool {
        let changes = Some(&self.changes).filter(|changes| changes.session == live.kept.id);
        live.wrote
            || self.is_awaited(&live.kept.id)
            || self.begins_from(&live.kept.id)
            || self.sides.holds(&live.kept.id)
            || self.sides.drafted(&live.kept.id)
            || self.out.is_for(&live.kept.id)
            || self.team.needs(live.seat.id)
            || holds(live, changes, cx)
    }

    /// Whether `/bg` was written in the session `id` and what it began is still being made: that may come back to it.
    fn begins_from(&self, id: &str) -> bool {
        self.begins.iter().any(|begin| begin.from == id)
    }

    /// Whether `one` may end without a word: it rests, and nothing would be lost.
    fn is_needless(&self, one: &Behind, cx: &App) -> bool {
        let id = &one.live.kept.id;
        !one.is_needed(&self.team, cx)
            && !self.is_awaited(id)
            && !self.begins_from(id)
            && !self.sides.holds(id)
            && !self.sides.drafted(id)
            && !self.out.is_for(id)
    }

    /// The window leaves `live`: it goes on behind it.
    pub(super) fn put_behind(
        &mut self,
        mut live: Box<Live>,
        carry: Option<Task<()>>,
        draft: Option<Draft>,
    ) {
        // Its card stands for the owner anew once they are back.
        live.asks.restart();
        let changes = (self.changes.session == live.kept.id).then(|| {
            let mut changes = std::mem::replace(&mut self.changes, Changes::of(String::new()));
            // Read anew when it is shown again: what is read now finds nobody.
            (changes.reading, changes.stale) = (false, false);
            changes
        });
        let kept = live.kept.project.clone();
        let project = kept.unwrap_or_else(|| projects::of(&live.folder, &live.parts.home).project);
        self.behind.push(Behind {
            live,
            carry,
            project,
            draft,
            changes,
            choose: None,
            rested: 0,
        });
    }

    /// Shows the session `id`, which went on behind the window; `false` where none of them is it.
    pub(super) fn bring(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let Some(at) = self.behind.iter().position(|one| one.live.kept.id == id) else {
            return false;
        };
        let Behind {
            live,
            carry,
            project,
            draft,
            changes,
            choose,
            rested: _,
        } = self.behind.remove(at);
        self.trade_sides(id);
        self.leave(Stage::Closed, cx);
        self.ended.remove(id);
        if let Some(changes) = changes {
            self.changes = changes;
        }
        self.branch = Branch::default();
        self.takes_sent(live.talk.mine_sent());
        (self.carry, self.draft) = (carry, draft);
        let mut live = live;
        // What leads away from here waits until the owner saw what came of the rest.
        if live.hold == Hold::Free && !live.busy() {
            let next = live.waiting.first();
            if next.is_some_and(|next| leaves(&next.words)) {
                live.hold = Hold::Word;
            }
        }
        self.stage = Stage::Talking(live);
        self.draft_back(id, cx);
        self.page = PageKind::Conversation;
        self.pressed = None;
        if self.project.as_ref() != Some(&project) {
            self.project = Some(project.clone());
            self.panel
                .update(cx, |panel, cx| panel.of(Some(project), cx));
        }
        self.watch_cache(cx);
        self.meet_editor(cx);
        if self.occupied() || self.works_beside() {
            self.run_clock(cx);
        }
        match choose {
            Some(provider) => self.choose_model(provider, cx),
            // What needed the window goes now.
            None => self.go_on(cx),
        }
        cx.notify();
        true
    }

    /// What was sent in a session is there again for ↑.
    pub(super) fn takes_sent(&mut self, mine: Vec<String>) {
        if !mine.is_empty() {
            self.sent = keys::Sent::of(mine);
        }
    }

    /// One report of a session behind the window, taken into its state; what waits in it goes on where it ended well.
    fn report_behind(&mut self, at: usize, report: Report, cx: &mut Context<Self>) {
        let runtime = self.runtime.clone();
        let one = &mut self.behind[at];
        let before = one.state();
        let live = &mut one.live;
        let id = live.kept.id.clone();
        let (asked, ran, work) = (live.asked, live.talk.running(), live.work);
        let mut stopped = matches!(&report, Report::Done(outcome, _)
            if outcome.reason == FinishReason::Cancelled);
        let mut picks = false;
        // What was paid beside a turn is kept at once: none may follow.
        let paid = matches!(
            report,
            Report::Warmed(_) | Report::Rested(..) | Report::Suggested(..)
        );
        let ended = match live.take(report) {
            After::Nothing => None,
            After::Goes => {
                live.hold = Hold::Free;
                live.go_on_unseen(&runtime);
                None
            }
            After::Beside { stopped: by_owner } => {
                stopped = by_owner;
                self.subagent_ended(&id, cx);
                None
            }
            After::Ended { well } => {
                live.frees(work, well);
                Some(well)
            }
            // The window's field is another session's: it waits in its own.
            After::Refused(words, pictures) => {
                live.put_back(words, pictures);
                Some(false)
            }
            After::Choose(provider) => {
                live.hold_for_pick();
                picks = true;
                one.choose = Some(provider);
                Some(false)
            }
        };
        if paid {
            self.save_of(&id, cx);
        }
        if let Some(well) = ended {
            self.hear_of_month(cx);
            self.save_of(&id, cx);
            let live = &mut self.behind[at].live;
            if work == Some(Work::Switching) && !well {
                // A key that could not be renewed is not asked for again before the next message.
                live.switch_late(&runtime);
            } else if !picks {
                live.catch_up(&runtime);
            }
            // What another agent wrote meanwhile goes before what the owner has waiting, as in the terminal.
            live.heeds_mail(work.is_none().then_some(well), &runtime);
            if well {
                live.go_on_unseen(&runtime);
            }
            live.keep_warm(&runtime);
            if well && work.is_none() {
                live.suggest_reply(&runtime);
            }
            if work.is_none() && !live.still_works() && !stopped {
                let tag = format!("{END_NOTIFICATION}-{id}");
                self.tell_end(
                    &self.behind[at].live,
                    tag,
                    well,
                    ran.unwrap_or_default(),
                    cx,
                );
            }
        }
        let one = &self.behind[at];
        let asks = one.live.asked > asked;
        let now = one.state();
        // One the owner stopped themselves is no news to them.
        if now == State::Resting && before != State::Resting && !stopped {
            let ended = Ended {
                project: one.project.clone(),
                well: ended.unwrap_or(true),
            };
            self.ended.insert(id.clone(), ended);
        }
        let told = id;
        if asks {
            self.behind_asks(at, before != State::Waiting, cx);
        }
        if now != before {
            self.end_rested(cx);
            cx.notify();
        } else if self.in_sight(&told) {
            cx.notify();
        }
    }

    /// The session at `at` asks something: said over the window, once, or by the system where the window is behind
    /// others.
    pub(super) fn behind_asks(&mut self, at: usize, anew: bool, cx: &mut Context<Self>) {
        let live = &self.behind[at].live;
        if !self.active {
            let tag = format!("{ASK_NOTIFICATION}-{}", live.kept.id);
            return self.tell_asked(live, tag, cx);
        }
        // The owner sees it wait.
        if self.in_sight(&live.kept.id) {
            return;
        }
        // One at a time: several would lie over the page, and over the card of the session in the window.
        if anew && self.asked_again.is_some() {
            self.asked_meanwhile = true;
        } else if anew {
            self.say_waiting(cx);
        }
    }

    /// Says over the window who waits behind it — but not over a card in a small one: there the pill says it.
    fn say_waiting(&mut self, cx: &mut Context<Self>) {
        self.asked_meanwhile = false;
        let waiting = self
            .behind
            .iter()
            .filter(|one| one.state() == State::Waiting)
            .filter(|one| !(self.active && self.in_sight(&one.live.kept.id)));
        let waiting: Vec<&Live> = waiting.map(|one| &*one.live).collect();
        // The window went from before the owner meanwhile: the system says it.
        if !self.active {
            for live in waiting {
                let tag = format!("{ASK_NOTIFICATION}-{}", live.kept.id);
                self.tell_asked(live, tag, cx);
            }
            return;
        }
        let card = matches!(&self.stage, Stage::Talking(live) if !live.asks.is_empty());
        if card && (self.low || self.tight) {
            return;
        }
        let says = match waiting[..] {
            [] => return,
            [one] => fill(t().behind_asks, &[("name", &self.name_of(one, cx))]),
            _ => fill(t().behind_ask, &[("n", &waiting.len())]),
        };
        let view = cx.entity().downgrade();
        let toast = Toast::new(says, t().dismiss).key(t().behind_look, move |_, cx| {
            view.update(cx, |view, cx| view.go_to_wanting(None, cx))
                .ok();
        });
        show_toast(toast, cx);
        self.asked_again = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ASKED_AGAIN).await;
            this.update(cx, |view, cx| {
                view.asked_again = None;
                if view.asked_meanwhile {
                    view.say_waiting(cx);
                }
            })
            .ok();
        }));
    }

    /// The window is before the owner again: its marks say what the system said of the sessions behind it.
    pub(super) fn behind_seen(&self, cx: &mut Context<Self>) {
        let running = self.behind.iter().map(|one| &one.live.kept.id);
        for id in running.chain(self.ended.keys()) {
            for told in [ASK_NOTIFICATION, END_NOTIFICATION] {
                cx.dismiss_system_notification(&format!("{told}-{id}"))
                    .detach();
            }
        }
    }

    /// The owner pressed what the system said, by its `tag`: the window comes before them, with the session it was
    /// about.
    pub(super) fn notice_pressed(&mut self, tag: &str, cx: &mut Context<Self>) {
        self.in_window(cx, |_, window, cx| {
            cx.activate(true);
            window.activate_window();
        });
        let of = |told: &str| tag.strip_prefix(told)?.strip_prefix('-');
        let Some(id) = of(ASK_NOTIFICATION).or_else(|| of(END_NOTIFICATION)) else {
            return;
        };
        if self.behind.iter().any(|one| one.live.kept.id == id) {
            self.go_to(id, cx);
        } else if let Some(ended) = self.ended.get(id)
            && !self.behind_dialog(cx)
        {
            // Ended since, to leave room for others: it is opened again.
            let project = ended.project.clone();
            let id = id.to_owned();
            self.go(
                Next::Session {
                    id,
                    project,
                    find: None,
                },
                cx,
            );
        }
    }

    /// What a running session is called: by the owner, else after its first message; before one it is a new one.
    pub(super) fn name_of(&self, live: &Live, cx: &App) -> String {
        let panel = self.panel.read(cx);
        panel.named(&live.kept.id, titled(&live.kept.title))
    }

    /// To the running session `id`, where nothing stands over the page.
    pub(crate) fn go_to(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.behind_dialog(cx) {
            self.sides.keys_go_to(id);
            self.bring(id, cx);
        }
    }

    /// A press on the session `id` in the overview's list that waits for the owner: it is shown for its answer, after
    /// which the owner is back where they were. Its own card stands before them and judges what they press, as ever.
    pub(crate) fn visit(&mut self, id: &str, cx: &mut Context<Self>) {
        let from = self.shown_session().map(|kept| kept.id.clone());
        let visit = from.map(|from| Visit {
            to: id.to_owned(),
            from,
        });
        // One in sight beside this one only gets the keys.
        let visit = visit.filter(|_| !self.in_sight(id));
        self.visit.clone_from(&visit);
        self.go_to(id, cx);
        self.visit = visit.filter(|_| self.shows(id));
    }

    /// Whether the owner comes back to the session `id` from a visit.
    fn is_awaited(&self, id: &str) -> bool {
        self.visit.as_ref().is_some_and(|visit| visit.from == id)
    }

    fn shows(&self, id: &str) -> bool {
        self.shown_session().is_some_and(|kept| kept.id == id)
    }

    /// The owner answered what stood before them: back from a visit, unless the session asks on.
    pub(super) fn after_answer(&mut self, cx: &mut Context<Self>) {
        let there = |visit: &Visit| self.shows(&visit.to);
        if self.visit.as_ref().is_some_and(there) && !self.asks_now() {
            self.end_visit(cx);
        }
    }

    /// Back from a visit now, answered or not.
    pub(super) fn end_visit(&mut self, cx: &mut Context<Self>) {
        if let Some(visit) = self.visit.take() {
            self.go_to(&visit.from, cx);
        }
    }

    /// Over the field while the owner visits: where the answer leads, the way back now, and a key to stay.
    pub(super) fn visit_over(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let visit = self.visit.as_ref().filter(|visit| self.shows(&visit.to))?;
        let from = self
            .behind
            .iter()
            .find(|one| one.live.kept.id == visit.from)?;
        let name = text::clean(&self.name_of(&from.live, cx)).replace('\n', " ");
        let name = text::cut(&name, VISIT_CELLS);
        let view = cx.entity().downgrade();
        let stays = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            view.update(cx, |view, cx| {
                view.visit = None;
                cx.notify();
            })
            .ok();
        };
        let notice = Notice::new(
            "visit",
            NoticeTone::Info,
            fill(t().visit_back, &[("name", &name)]),
        )
        .action(
            t().visit_now,
            cx.listener(|view, _, _, cx| view.end_visit(cx)),
        )
        .closable(t().visit_stay, stays);
        Some(notice.into_any_element())
    }

    /// Ends the sessions done longest ago but the last few; how they ended stays marked until the owner looks.
    pub(super) fn end_rested(&mut self, cx: &mut Context<Self>) {
        let rested = self.behind.iter();
        let rested = rested.filter(|one| self.is_needless(one, cx)).count();
        for _ in MOST_RESTING..rested {
            self.end_unasked(|view, one, cx| view.is_needless(one, cx), cx);
        }
    }

    /// Ends the first session behind the window that `ends` says so of; whether there was one.
    fn end_first(
        &mut self,
        ends: impl Fn(&Self, &Behind, &App) -> bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let at = self.behind.iter().position(|one| ends(self, one, cx));
        if let Some(at) = at {
            let one = self.behind.remove(at);
            drop(one.carry);
            self.end(one.live, cx);
        }
        at.is_some()
    }

    /// As [`Self::end_first`], where nobody asked for it: opened again, the session stands as the owner left it.
    fn end_unasked(
        &mut self,
        ends: impl Fn(&Self, &Behind, &App) -> bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let first = self.behind.iter().find(|one| ends(self, one, cx));
        let Some((id, stood)) = first.map(|one| set_up(&one.live)) else {
            return false;
        };
        self.stood.insert(id, stood);
        self.end_first(ends, cx)
    }

    /// The window ends `live` by itself, for nothing was written in it: how the owner set it up stays known.
    pub(super) fn keep_in_mind(&mut self, live: &Live) {
        // One without a title is on no list to be opened from.
        if !live.kept.title.is_empty() {
            let (id, stood) = set_up(live);
            self.stood.insert(id, stood);
        }
    }

    /// As [`Self::keep_in_mind`], for the running session `id`.
    pub(super) fn remember(&mut self, id: &str) {
        let stood = self
            .each_live()
            .find(|live| live.kept.id == id && !live.kept.title.is_empty())
            .map(set_up);
        self.stood.extend(stood);
    }

    /// Looks after the sessions every few moments, as long as one is behind the window or a command runs in one: nobody
    /// tells of a command that ends, nor of a session that has nothing to do.
    pub(super) fn watch_behind(&mut self, cx: &mut Context<Self>) {
        self.jobs = self.running_jobs();
        if self.behind_watch.is_some() || !self.behind_goes() {
            return;
        }
        self.behind_watch = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOKS_EVERY).await;
                let goes = this.update(cx, |view, cx| view.look_behind(cx));
                if !goes.unwrap_or_default() {
                    return;
                }
            }
        }));
    }

    fn behind_goes(&self) -> bool {
        self.jobs > 0 || !self.behind.is_empty()
    }

    fn running_jobs(&self) -> usize {
        let jobs = self.each_live();
        jobs.map(|live| live.parts.tools.running_jobs()).sum()
    }

    /// One look; whether to look again.
    pub(super) fn look_behind(&mut self, cx: &mut Context<Self>) -> bool {
        for at in 0..self.behind.len() {
            let needless = self.is_needless(&self.behind[at], cx);
            let one = &mut self.behind[at];
            one.rested = if needless { one.rested + 1 } else { 0 };
        }
        while self.end_unasked(|_, one, _| one.rested >= MOST_LOOKS, cx) {}
        let jobs = self.running_jobs();
        if jobs != self.jobs {
            self.jobs = jobs;
            cx.notify();
        }
        let goes = self.behind_goes();
        if !goes {
            self.behind_watch = None;
        }
        goes
    }

    /// Ends the session `id` behind the window.
    pub(super) fn end_behind(&mut self, id: &str, cx: &mut Context<Self>) {
        self.ended.remove(id);
        self.end_first(|_, one, _| one.live.kept.id == id, cx);
    }

    /// Ends the session `id` behind the window, a member of the team `lead` has: the owner's words there become begun
    /// ones for the lead.
    pub(super) fn end_member(&mut self, id: &str, lead: Option<&str>, cx: &mut Context<Self>) {
        self.ended.remove(id);
        let Some(at) = self.behind.iter().position(|one| one.live.kept.id == id) else {
            return;
        };
        let one = self.behind.remove(at);
        drop(one.carry);
        if let Some(lead) = lead {
            self.sides.hands_draft(id, lead);
        }
        let (words, pictures) = self.end(one.live, cx);
        let Some(lead) = lead else { return };
        if !words.is_empty() {
            self.sides.adds_draft(lead, "", words.join("\n"));
        }
        for picture in pictures {
            self.sides.picture_for(lead, Some(picture));
        }
        if self.own_id().as_deref() == Some(lead) {
            self.draft_back(lead, cx);
        }
    }

    /// What would go with the running session `id`; nothing with one that does not run.
    pub(super) fn goes(&self, id: &str, cx: &App) -> Goes {
        let shown = match &self.stage {
            Stage::Talking(live) if live.kept.id == id => {
                let changes = Some(&self.changes).filter(|changes| changes.session == id);
                Some((&**live, changes))
            }
            _ => None,
        };
        // What is begun for the helpers that end with it, too.
        let begun = |id: &str| {
            self.sides.drafted(id)
                || self.out.is_for(id)
                || self.own_id().as_deref() == Some(id) && self.begun_here(cx)
        };
        let helped = |live: &Live| {
            let led = |one: &&Live| {
                let mut helpers = self.team.helpers_of(live.seat.id);
                helpers.any(|helper| helper.id == one.seat.id)
            };
            self.each_live()
                .filter(led)
                .any(|one| begun(&one.kept.id) || !one.waiting.is_empty())
        };
        let mut behind = self.behind.iter().filter(|one| one.live.kept.id == id);
        let behind = || behind.next().map(|one| (&*one.live, one.changes.as_ref()));
        shown
            .or_else(behind)
            .map_or_else(Goes::default, |(live, changes)| Goes {
                works: live.busy() || live.runs_own(),
                beside: live.subagents_named(),
                job: live.parts.tools.running_jobs() > 0,
                looping: live.looping.is_some(),
                waits: !live.waiting.is_empty() || begun(id) || helped(live),
                notes: changes.is_some_and(|changes| changes.holds_words(cx)),
                helpers: self.team.helpers_of(live.seat.id).next().is_some(),
                copy: self
                    .team
                    .helpers_of(live.seat.id)
                    .chain(self.team.helper(live.seat.id))
                    .any(|helper| helper.copy.is_some())
                    || self.team.squad_would_lose(live.seat.id),
            })
    }

    /// Calls off what the running session `id` does, the owner's own commands in it too.
    pub(super) fn stop_of(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(live) = self.live_of(id) else { return };
        live.stop_subagents();
        if live.looping.is_some() && !live.busy() {
            return self.end_loop(id, &LoopEnded::Stopped, cx);
        }
        live.stop_all();
        // Its next step may wait for a subagent alone, and it would go on once that is stopped.
        if live.follows_goal() {
            self.pauses_goal(id, cx);
        }
        cx.notify();
    }

    /// What goes on in the running sessions now.
    pub(super) fn at_work(&self, cx: &App) -> AtWork {
        let unread = |one: &Behind| {
            let changes = one.changes.as_ref();
            !one.live.waiting.is_empty()
                || !one.live.interjected().is_empty()
                || changes.is_some_and(|changes| changes.holds_words(cx))
        };
        AtWork {
            busy: self.each_live().filter(|live| live.busy()).count(),
            beside: listed(self.each_live().filter_map(Live::subagents_named)),
            own: self.each_live().any(Live::runs_own),
            job: self.running_jobs() > 0,
            looping: self.each_live().any(|live| live.looping.is_some())
                || self.begins.iter().any(|begin| begin.round.is_some()),
            unread: !self.begins.is_empty() || self.behind.iter().any(unread),
            copies: self.team.has_copies()
                || self
                    .each_live()
                    .any(|live| self.team.squad_would_lose(live.seat.id)),
            arena: self.arenas.runs(),
        }
    }

    /// The sessions for the panel: the one in the window, those behind it, and how those ended that the owner has not
    /// looked at since.
    pub(super) fn runs(&self) -> Runs {
        let live = match &self.stage {
            Stage::Talking(live) => Some(&**live),
            _ => None,
        };
        let stops = |live: &Live| {
            live.busy() || live.runs_own() || live.looping.is_some() || live.subagents() > 0
        };
        let job = |live: &Live| live.parts.tools.running_jobs() > 0;
        let shown = self.shown_session().map(|kept| Shown {
            id: kept.id.clone(),
            title: kept.title.clone(),
            project: self.project.clone(),
            cwd: kept.cwd.clone(),
            updated: kept.updated,
            state: live.map_or(State::Resting, state_of),
            job: live.is_some_and(job),
            stops: live.is_some_and(stops),
            closes: live.is_some(),
        });
        let behind = self.behind.iter().map(|one| Shown {
            id: one.live.kept.id.clone(),
            title: titled(&one.live.kept.title).to_owned(),
            project: Some(one.project.clone()),
            cwd: one.live.kept.cwd.clone(),
            updated: one.live.kept.updated,
            state: one.state(),
            job: job(&one.live),
            stops: stops(&one.live),
            closes: true,
        });
        Runs {
            shown,
            behind: behind.collect(),
            beside: self.all_in_sight(),
            ended: self.ended.clone(),
        }
    }

    /// How the session at `at` stands for the owner: one at rest they have not looked at since is done.
    pub(super) fn state_at(&self, at: usize) -> State {
        let one = &self.behind[at];
        let ended = self.ended.get(&one.live.kept.id);
        match (one.state(), ended) {
            (State::Resting, Some(ended)) => State::Done { well: ended.well },
            (State::Resting, None) if one.live.parts.tools.running_jobs() > 0 => State::Serving,
            (state, _) => state,
        }
    }

    /// The sessions behind the window that say something, the one that wants the owner most first.
    fn wanting(&self) -> Vec<(State, usize)> {
        let mut wanting: Vec<_> = (0..self.behind.len())
            .map(|at| (self.state_at(at), at))
            .filter(|(state, _)| *state != State::Resting)
            .collect();
        wanting.sort_by_key(|(state, _)| state.rank());
        wanting
    }

    /// What the pill says of the sessions behind the window.
    pub(super) fn rest(&self, cx: &App) -> Option<Rest> {
        let mut wanting = self.wanting();
        wanting.retain(|(_, at)| !self.in_sight(&self.behind[*at].live.kept.id));
        let lines = wanting.iter().map(|(state, at)| {
            let name = self.name_of(&self.behind[*at].live, cx);
            format!("{name} · {}", state.says().unwrap_or_default())
        });
        let begins = self.begins.iter().map(|begin| {
            let words = text::cut(&text::clean(&begin.words).replace('\n', " "), BEGUN_CELLS);
            format!("{words} · {}", t().session_begins)
        });
        let first = wanting.first().map(|(state, _)| *state);
        Some(Rest {
            state: first.or((!self.begins.is_empty()).then_some(State::Working))?,
            count: wanting.len() + self.begins.len(),
            lines: lines.chain(begins).collect(),
        })
    }

    /// To the session behind the window that wants the owner most, of `project` alone where one is named, else of those
    /// nobody sees; whether there was one.
    pub(super) fn go_to_wanting(&mut self, project: Option<&Path>, cx: &mut Context<Self>) -> bool {
        let of = |at: usize| {
            let one = &self.behind[at];
            project.map_or_else(
                || !self.in_sight(&one.live.kept.id),
                |project| one.project == project,
            )
        };
        let Some((_, at)) = self.wanting().into_iter().find(|(_, at)| of(*at)) else {
            return false;
        };
        let id = self.behind[at].live.kept.id.clone();
        self.go_to(&id, cx);
        true
    }

    /// ⌃⇥, ⇧⌃⇥: to the next running session, or the one before, in the order they were begun.
    pub(crate) fn next_running(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.behind.is_empty() || self.behind_dialog(cx) {
            return;
        }
        let shown = self
            .shown_session()
            .map(|kept| (kept.created, kept.id.clone()));
        let mut all: Vec<_> = self
            .behind
            .iter()
            .map(|one| (one.live.kept.created, one.live.kept.id.clone()))
            .chain(shown.clone())
            .collect();
        all.sort();
        let count = all.len();
        let at = shown.and_then(|shown| all.iter().position(|one| *one == shown));
        let next = match (at, forward) {
            (Some(at), true) => (at + 1) % count,
            (Some(at), false) => (at + count - 1) % count,
            (None, true) => 0,
            (None, false) => count - 1,
        };
        let (_, id) = all.swap_remove(next);
        self.bring(&id, cx);
    }

    /// `/show`: the sessions behind the window to pick from; `/show <name>` the one called so.
    pub(super) fn show_running(
        &mut self,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        match self.running_named(name, cx) {
            Some(Named { id, .. }) => {
                self.bring(&id, cx);
            }
            None => self.list_running(name, cx),
        }
        Ok(())
    }

    /// The running session that `name` alone fits, wholly or in part: one still being made may be the one that is
    /// meant.
    pub(super) fn running_named(&self, name: &str, cx: &App) -> Option<Named> {
        let wanted = name.to_lowercase();
        if wanted.is_empty() {
            return None;
        }
        let made = self
            .begins
            .iter()
            .map(|begin| (begin.words.to_lowercase(), None));
        let all: Vec<(String, Option<&str>)> = self
            .each_live()
            .map(|live| (self.name_of(live, cx).to_lowercase(), Some(&*live.kept.id)))
            .chain(made)
            .collect();
        let one = |whole: bool| {
            let mut fitting = all.iter().filter(|(name, _)| {
                if whole {
                    *name == wanted
                } else {
                    name.contains(&wanted)
                }
            });
            let (_, id) = fitting.next().filter(|_| fitting.next().is_none())?;
            let id = (*id)?.to_owned();
            Some(Named { id, whole })
        };
        one(true).or_else(|| one(false))
    }

    /// Lists the sessions behind the window in the conversation, to go to one by a click — `name` fitted none of them,
    /// or several.
    fn list_running(&mut self, name: &str, cx: &mut Context<Self>) {
        let entries = self.behind.iter().enumerate().map(|(at, one)| {
            let says = self.state_at(at).says();
            let elsewhere = self.project.as_ref() != Some(&one.project);
            let project = elsewhere.then(|| super::project_name(&one.project));
            let about = says.map(str::to_owned).into_iter().chain(project);
            Entry {
                name: self.name_of(&one.live, cx),
                about: about.collect::<Vec<_>>().join(" · "),
                now: false,
                does: Does::Opens {
                    id: one.live.kept.id.clone(),
                    project: one.project.clone(),
                    find: None,
                },
            }
        });
        let entries: Vec<Entry> = entries.collect();
        let Some(live) = self.live() else {
            return;
        };
        if !name.is_empty() {
            let said = fill(t().behind_unknown, &[("name", &text::clean(name))]);
            live.talk.say(said, Tone::Heed);
        }
        if entries.is_empty() {
            return live.talk.say(t().behind_none, Tone::Quiet);
        }
        live.talk.offer(List {
            title: t().behind_title.to_owned(),
            parts: vec![crate::talk::Part {
                name: String::new(),
                entries,
            }],
            foot: None,
        });
    }

    /// `/close`: ends the session in the window, `/close <name>` the one called so — asked first where a part of its
    /// name is all that was written.
    pub(super) fn close_running(&mut self, name: &str, cx: &mut Context<Self>) {
        let named = if name.is_empty() {
            let shown = self.shown_session();
            shown.map(|kept| Named {
                id: kept.id.clone(),
                whole: true,
            })
        } else {
            self.running_named(name, cx)
        };
        match named {
            Some(named) => self.close_or_ask(&named.id, named.whole, cx),
            None => self.list_running(name, cx),
        }
    }

    /// Ends the running session `id`: at once where the owner is `sure` to mean it and nothing goes with it, else they
    /// are asked first.
    pub(super) fn close_or_ask(&mut self, id: &str, sure: bool, cx: &mut Context<Self>) {
        let mut goes = self.goes(id, cx);
        // What waits in the one in the window comes back into its field — where that is not another's then.
        goes.waits &= self.sides.apart() || self.shown_session().is_none_or(|kept| kept.id != id);
        if sure && !goes.any() {
            self.close_session(id, cx);
        } else {
            self.ask_owner(Question::Close(id.to_owned()));
            cx.notify();
        }
    }

    pub(super) fn close_dialog(&self, id: &str, cx: &mut Context<Self>) -> Dialog {
        let texts = t();
        let live = self.each_live().find(|live| live.kept.id == id);
        let name = live.map(|live| self.name_of(live, cx)).unwrap_or_default();
        let name = text::cut(&name, BEGUN_CELLS);
        Dialog::new("close", fill(texts.close_title, &[("name", &name)]))
            .body(self.goes(id, cx).says())
            .key(
                Key::new("close-no", texts.cancel)
                    .on_click(cx.listener(|view, _, _, cx| view.close_answer(false, cx))),
            )
            .key(
                Key::new("close-yes", texts.close_yes)
                    .primary()
                    .on_click(Self::on_yes(cx, |view, cx| view.close_answer(true, cx))),
            )
    }

    pub(super) fn close_answer(&mut self, closes: bool, cx: &mut Context<Self>) {
        if let Some(Question::Close(id)) = self.asking.take()
            && closes
        {
            self.close_session(&id, cx);
        }
        cx.notify();
    }

    /// Ends the running session `id`, whatever it does. Where the window showed it, one that runs behind it comes, or a
    /// new one.
    fn close_session(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(live) = self.each_live().find(|live| live.kept.id == id) else {
            return;
        };
        let title = live.kept.title.clone();
        let name = self.panel.read(cx).named(id, titled(&title));
        let copied = self.team.helper(live.seat.id).is_some();
        let tree = !copied && worktree::is_ours(&self.home, &live.folder);
        // Its helpers are nobody's without it: they end before it, and none tells it so.
        let led: Vec<u64> = self
            .team
            .helpers_of(live.seat.id)
            .map(|helper| helper.id)
            .collect();
        // Its message in the owner's editor goes too: where one was out, they were asked — but for the field that goes
        // on to the next session, with what they saved.
        if !self.sides.apart() && self.own_id().as_deref() == Some(id) {
            self.let_editor_go(cx);
        } else {
            self.out.lets_go(id);
        }
        let helpers = self.each_live().filter(|one| led.contains(&one.seat.id));
        let helpers: Vec<String> = helpers.map(|one| one.kept.id.clone()).collect();
        for helper in &helpers {
            self.end_running(helper, cx);
        }
        self.end_running(id, cx);
        // An empty one is gone without a word: nobody would miss it.
        if !title.is_empty() {
            let name = text::cut(&name, BEGUN_CELLS);
            let toast = if tree {
                let (view, id) = (cx.entity().downgrade(), id.to_owned());
                let said = fill(t().behind_closed_tree, &[("name", &name)]);
                Toast::new(said, t().dismiss).key(t().tree_take, move |_, cx| {
                    view.update(cx, |view, cx| view.ask_tree(&id, true, cx))
                        .ok();
                })
            } else {
                Toast::new(fill(t().behind_closed, &[("name", &name)]), t().dismiss)
            };
            show_toast(toast, cx);
        }
        // Whoever asked it for something hears that no answer comes.
        self.sync_team(cx);
        cx.notify();
    }

    /// Ends the running session `id`, in the window or behind it.
    pub(super) fn end_running(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.behind.iter().any(|one| one.live.kept.id == id) {
            self.end_behind(id, cx);
        } else {
            self.close_shown(cx);
        }
    }

    /// Ends the session in the window; nothing stands there after.
    pub(super) fn end_shown(&mut self, cx: &mut Context<Self>) {
        self.carry = None;
        if let Stage::Talking(live) = std::mem::replace(&mut self.stage, Stage::Closed) {
            // What was begun for it goes with it, the owner said so: the field is its neighbour's now.
            let apart = self.sides.apart();
            let (words, pictures) = self.end(live, cx);
            if apart {
                self.pictures.clear();
                self.reading_pictures.clear();
                return self.empty_field(cx);
            }
            self.take_in(pictures);
            if !words.is_empty() {
                self.give_back(words.join("\n"), cx);
            }
        }
    }

    fn close_shown(&mut self, cx: &mut Context<Self>) {
        self.end_shown(cx);
        let next = self.wanting().first().map(|(_, at)| *at);
        let next = next.or(self.behind.len().checked_sub(1));
        let next = next.map(|at| self.behind[at].live.kept.id.clone());
        // One in sight comes first: the window goes on where the owner sees it.
        let next = self.neighbour_running().or(next);
        if !next.is_some_and(|id| self.bring(&id, cx)) {
            self.go(Next::New, cx);
        }
    }

    /// `/bg <message>`: a new session in the same folder, on the same model, thinking as long and in the same mode,
    /// begins on `words` behind the window. `sure`: the owner said yes to one more than [`BACKGROUND_ASKED`].
    pub(super) fn begin_behind(
        &mut self,
        words: &str,
        sure: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Stage::Talking(live) = &self.stage else {
            return Ok(());
        };
        if self.team.in_copy(live.seat.id) {
            return Err(text::sentence(tr!(copy_begins_none)));
        }
        let Told { message, tree, .. } = told(words, &live.parts.config.agents);
        if message.is_empty() && self.pictures.is_empty() {
            return Err(t().behind_usage.to_owned());
        }
        if let Some((name, _)) = said::typed(message)
            && commands::known(name, &live.parts.skills) != Known::Skill
        {
            return Err(t().behind_no_command.to_owned());
        }
        if !tree && (message == "tree" || message == "here") {
            return Err(t().behind_no_place.to_owned());
        }
        if !sure && !self.more_sure && self.behind_work() >= BACKGROUND_ASKED {
            self.ask_owner(Question::More(words.to_owned()));
            cx.notify();
            return Ok(());
        }
        let mode = live.parts.tools.gate().map(|gate| gate.mode());
        let on = On {
            granted: Vec::new(),
            ..On::of(live)
        };
        let wanted = Wanted::new(live.folder.clone());
        let project = live.kept.project.clone();
        let named = tree.then(|| (project, message.to_owned()));
        let number = self.begins_on(words);
        self.make_behind(number, wanted, named, on, mode, cx);
        cx.notify();
        Ok(())
    }

    /// Has the session made for the words `number`: in a worktree of its own, `named` after what is written there and
    /// of that project, where there is one.
    pub(super) fn make_behind(
        &mut self,
        number: u64,
        mut wanted: Wanted,
        named: Option<(Option<PathBuf>, String)>,
        on: On,
        mode: Option<Mode>,
        cx: &mut Context<Self>,
    ) {
        let (reports, inbox) = mpsc::unbounded_channel();
        let (home, on_reports) = (self.home.clone(), reports.clone());
        let budget = on.budget;
        let made = self.runtime.spawn(async move {
            let mut beside = 0;
            if let Some((project, named)) = named {
                let tree = tokio::task::spawn_blocking(move || {
                    let of = || projects::of(&wanted.folder, &home).project;
                    let tree = worktree::begin(&home, &project.unwrap_or_else(of), &named)?;
                    let beside = worktree::uncommitted_beside(&tree).unwrap_or_default();
                    Ok::<_, String>((tree, beside))
                });
                let made = tree.await.map_err(|err| err.to_string()).flatten()?;
                let tree;
                (tree, beside) = made;
                wanted = Wanted::new(tree.place.clone());
                wanted.tree = Some(tree);
            }
            match super::make(wanted.folder.clone(), on, on_reports).await {
                Ok((parts, engine)) => Ok((parts, engine, wanted, beside)),
                Err(reason) => {
                    if let Some(tree) = wanted.tree {
                        let gone = move || drop(worktree::remove_unused(&tree));
                        drop(tokio::task::spawn_blocking(gone).await);
                    }
                    Err(reason)
                }
            }
        });
        cx.spawn(async move |this, cx| {
            let made = made.await.map_err(|err| err.to_string()).flatten();
            this.update(cx, |view, cx| {
                let made = made.map(|(parts, engine, wanted, beside)| {
                    Self::tell_beside(beside, cx);
                    let inbox: Inbox = Arc::new(tokio::sync::Mutex::new(inbox));
                    let mut live = Live::new(wanted, parts, engine, reports, inbox);
                    live.kept.budget = budget;
                    live
                });
                view.made_behind(number, made, mode, cx);
            })
            .ok();
        })
        .detach();
    }

    /// How many work behind the window, those still being made among them.
    pub(super) fn behind_work(&self) -> usize {
        let works = |one: &&Behind| one.live.busy() || one.live.runs_own();
        self.behind.iter().filter(works).count() + self.begins.len()
    }

    /// `words` and the pictures over the field go to a session that is being made: until then the window keeps them, by
    /// the number it answers.
    pub(super) fn begins_on(&mut self, words: &str) -> u64 {
        let from = self.shown_session().map(|kept| kept.id.clone());
        let role = self.live_shown().and_then(|live| live.seat.role.clone());
        let number = self.begins_for(words, &from.unwrap_or_default());
        if let Some(begin) = self.begins.last_mut() {
            begin.role = role;
            begin.pictures = std::mem::take(&mut self.pictures);
        }
        number
    }

    /// As [`Self::begins_on`], with no pictures, for the session `from`.
    pub(super) fn begins_for(&mut self, words: &str, from: &str) -> u64 {
        let number = asks::number();
        self.begins.push(Begin {
            number,
            words: words.to_owned(),
            from: from.to_owned(),
            role: None,
            pictures: Vec::new(),
            round: None,
        });
        number
    }

    /// The session for `/bg`'s words `number` is made, or could not be: then they wait in the one they were written in,
    /// which says why.
    pub(super) fn made_behind(
        &mut self,
        number: u64,
        made: Result<Live, String>,
        mode: Option<Mode>,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self.begins.iter().position(|begin| begin.number == number) else {
            // Called off meanwhile.
            if let Ok(live) = made {
                self.end(Box::new(live), cx);
            }
            return;
        };
        let mut begin = self.begins.remove(at);
        if let Some(round) = begin.round.take() {
            return self.round_made(round, made, mode, (begin.words, begin.from), cx);
        }
        let reason = match made {
            Ok(mut live) => {
                let role = told(&begin.words, &live.parts.config.agents).role;
                let role = role.map(str::to_owned).or(begin.role);
                match live.play(role.as_deref()) {
                    Ok(()) => {
                        let words = (begin.words, begin.pictures);
                        return self.begun_behind(live, mode, words, &begin.from, cx);
                    }
                    // Without the role it would be free to do more than the owner meant.
                    Err(reason) => {
                        self.end(Box::new(live), cx);
                        reason
                    }
                }
            }
            Err(reason) => reason,
        };
        let words = format!("/bg {}", begin.words);
        self.not_begun(words, begin.pictures, &reason, &begin.from, cx);
    }

    /// No session could be made for the command `words`, written in the session `from`: they wait there again, which
    /// says why.
    pub(super) fn not_begun(
        &mut self,
        words: String,
        pictures: Vec<Picture>,
        reason: &str,
        from: &str,
        cx: &mut Context<Self>,
    ) {
        let reason = text::clean(reason);
        let shown = matches!(&self.stage, Stage::Talking(live) if live.kept.id == from);
        if let Some(live) = self.live_of(from) {
            live.talk.say(reason, Tone::Fault);
            if !shown {
                live.put_back(words, pictures);
                return cx.notify();
            }
        } else {
            let said = fill(t().behind_failed, &[("reason", &reason)]);
            super::panel::grave(said, cx);
        }
        self.take_in(pictures);
        self.give_back(words, cx);
        cx.notify();
    }

    pub(super) fn more_dialog(&self, cx: &mut Context<Self>) -> Dialog {
        let texts = t();
        let n = self.behind_work();
        Dialog::new("more", fill(texts.more_title, &[("n", &n)]))
            .body(texts.more_about)
            .key(
                Key::new("more-no", texts.cancel)
                    .on_click(cx.listener(|view, _, _, cx| view.more_answer(false, cx))),
            )
            .key(
                Key::new("more-yes", texts.more_yes)
                    .primary()
                    .on_click(Self::on_yes(cx, |view, cx| view.more_answer(true, cx))),
            )
    }

    pub(super) fn more_answer(&mut self, begins: bool, cx: &mut Context<Self>) {
        let Some(Question::More(words)) = self.asking.take() else {
            return;
        };
        self.more_sure |= begins;
        let begun = begins.then(|| self.begin_behind(&words, true, cx));
        if !matches!(begun, Some(Ok(()))) {
            self.give_back(format!("/bg {words}"), cx);
        }
        if let Some(Err(reason)) = begun {
            self.say(reason, Tone::Fault);
        }
        cx.notify();
    }

    /// The session `live` was made to work behind the window: it begins on what the owner wrote, and the one they wrote
    /// it in, `from`, says so.
    pub(super) fn begun_behind(
        &mut self,
        live: Live,
        mode: Option<Mode>,
        (words, pictures): (String, Vec<Picture>),
        from: &str,
        cx: &mut Context<Self>,
    ) {
        let mut live = Box::new(live);
        if let (Some(mode), Some(gate)) = (mode, live.parts.tools.gate())
            && !live.parts.mode_locked
        {
            gate.set_mode(mode);
        }
        let message = told(&words, &live.parts.config.agents).message.to_owned();
        live.wait(message, pictures);
        let branch = live.tree.as_ref().map(|tree| text::clean(&tree.branch));
        let id = live.kept.id.clone();
        let carry = Self::carries(live.kept.id.clone(), Arc::clone(&live.inbox), cx);
        self.put_behind(live, Some(carry), None);
        // It knows of the others from its first turn on.
        self.sync_team(cx);
        self.team.owner_spoke();
        let runtime = self.runtime.clone();
        let title = self.live_of(&id).map(|live| {
            live.go_on_unseen(&runtime);
            text::clean(&live.kept.title)
        });
        let title = title.unwrap_or_default();
        let said = match branch {
            Some(branch) => fill(
                t().behind_begun_tree,
                &[("name", &title), ("branch", &branch)],
            ),
            None => fill(t().behind_begun, &[("name", &title)]),
        };
        if let Some(live) = self.live_of(from) {
            live.talk.say(said, Tone::Quiet);
        }
        cx.notify();
    }
}

/// What a session is called, by its `title`.
fn titled(title: &str) -> &str {
    if title.is_empty() {
        t().session_new
    } else {
        title
    }
}

/// What a session is made on; what is not named is Glut's own to choose.
#[derive(Default)]
pub(super) struct On {
    pub(super) provider: Option<String>,
    pub(super) model: Option<String>,
    /// How long its model thinks: `Some(None)` leaves it to the provider.
    pub(super) effort: Option<Option<Effort>>,
    /// What the owner allowed for good in the session it goes on from.
    pub(super) granted: Vec<Granted>,
    /// What is left of that session's budget: this one may spend no more.
    pub(super) budget: Option<Budget>,
}

impl On {
    /// What `live` runs on, with what its owner allowed there for good.
    pub(super) fn of(live: &Live) -> Self {
        Self {
            provider: Some(live.engine.provider.clone()),
            model: Some(live.engine.model_name().to_owned()),
            effort: Some(live.engine.endpoint.effort),
            granted: tell::granted(&live.parts),
            budget: live.budget_left(),
        }
    }
}

/// The parts and the engine of a session, once they are made.
pub(super) type Made = (Parts, Engine);
