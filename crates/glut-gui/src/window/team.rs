//! The window's sessions among each other (#142): what one asks of the others goes through the rules every surface
//! shares (`glut_app::team`), and what comes of it — a turn begun, a message that waits for the owner, a helper made —
//! is done here, whether the window shows that session or not.

use std::sync::Arc;
use std::time::Duration;

use glut_app::beside;
use glut_app::helpers::Preview;
use glut_app::host::{Screen, Servers};
use glut_app::session::{self, Report};
use glut_app::team::{Agent, Agents, Building, More, Queued, Standing, Take, Team};
use glut_app::text;
use gpui_kit::*;
use schimmer::parts::{Toast, show_toast};
use tokio::sync::{mpsc, oneshot};

use super::behind::{Behind, Made};
use super::{GlutWindow, PageKind, Stage, WindowHost, came};
use crate::asks::What;
use crate::live::{Inbox, Live, Wanted};
use crate::overview::{At, Crew, Mate, about};
use crate::panel::State;
use crate::pill;
use crate::texts::{fill, t};

/// How often the sessions hear anew of each other while one of them works.
const TEAM_LOOK: Duration = Duration::from_secs(2);
/// The most cells of what a session is called where another one names it.
const CALLED_CELLS: usize = 40;

/// How a session stood before the others had their say.
struct Stood {
    id: u64,
    asked: u64,
    waited: bool,
    busy: bool,
}

/// A helper made, its session with it, or the one that never came and why.
type Helped = Result<(Made, Building), (Box<Queued>, String)>;

/// Every session of the window as the others reach it, the one it shows first.
fn agents<'a>(stage: &'a mut Stage, behind: &'a mut [Behind]) -> Vec<&'a mut dyn Agent> {
    let shown = match stage {
        Stage::Talking(live) => Some(&mut **live as &mut dyn Agent),
        _ => None,
    };
    let behind = behind
        .iter_mut()
        .map(|one| &mut *one.live as &mut dyn Agent);
    shown.into_iter().chain(behind).collect()
}

impl GlutWindow {
    /// What the window's sessions share, with all of them and how they stand; what came of it is seen to.
    pub(super) fn with_team<T>(
        &mut self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Team, &mut Agents, &Standing) -> T,
    ) -> T {
        self.seat_all(cx);
        let stood = self.lives().map(|live| Stood {
            id: live.seat.id,
            asked: live.asked,
            waited: !live.asks.is_empty(),
            busy: live.busy(),
        });
        let stood: Vec<Stood> = stood.collect();
        let runtime = self.runtime.clone();
        let coming = self.coming.as_ref();
        let coming = coming.map(|queued| queued.asked.name.as_str());
        let loops = self.loop_seats();
        let standing = Standing {
            may_split: true,
            coming: coming.as_slice(),
            more: if self.more_sure {
                More::Yes
            } else {
                More::Never
            },
            brief: true,
            leads_none: &loops,
            ..Standing::default()
        };
        let done = {
            // What it sends to other windows, and the turns it begins, start their tasks on the runtime.
            let _inside = runtime.enter();
            let mut agents = agents(&mut self.stage, &mut self.behind);
            act(&mut self.team, &mut agents, &standing)
        };
        self.keep_said();
        self.see_to(&stood, cx);
        done
    }

    /// What just went between the agents, by the names the owner knows them by now.
    fn keep_said(&mut self) {
        let notes = std::mem::take(&mut self.team.log);
        if notes.is_empty() {
            return;
        }
        let called = self
            .each_live()
            .next()
            .map(|live| Arc::clone(&live.seat.called));
        let called = called.unwrap_or_default();
        let name = |number: u8| {
            let mut called = called.iter();
            called
                .find(|(of, _)| *of == number)
                .map(|(_, name)| name.clone())
        };
        for note in notes.iter() {
            self.said.keep(note.clone(), name);
        }
    }

    /// Everyone beside the session in the window, for the overview.
    pub(super) fn crew(&self, cx: &App) -> Crew {
        let here = self.behind.iter().enumerate().map(|(at, one)| {
            let (live, state) = (&one.live, self.state_at(at));
            let model = pill::model_shown(live.engine.model_name());
            let looping = live.looping.as_deref().map(super::loops::standing);
            let facts = [
                live.seat.role.as_deref().map(text::clean),
                looping.or_else(|| live.looped.clone()),
                live.parts
                    .pane_link
                    .doing()
                    .map(|doing| said_of_itself(&doing)),
                Some(text::clean(model)),
            ];
            let name = text::clean(&self.name_of(live, cx)).replace('\n', " ");
            Mate {
                at: At::Session(live.kept.id.clone()),
                address: live
                    .seat
                    .name
                    .clone()
                    .unwrap_or_else(|| live.seat.number.to_string()),
                name: format!("{} · {name}", live.seat.number),
                about: about(state, facts),
                state,
            }
        });
        let elsewhere = self.team.others().into_iter().map(|seat| {
            let state = if seat.works {
                State::Working
            } else {
                State::Resting
            };
            let facts = [
                seat.role.as_deref().map(text::clean),
                Some(text::clean(&seat.project)),
                seat.doing.as_deref().map(said_of_itself),
                Some(text::clean(pill::model_shown(&seat.model))),
            ];
            let address = text::clean(&seat.address);
            Mate {
                at: At::Window,
                name: address.clone(),
                address,
                about: about(state, facts),
                state,
            }
        });
        Crew {
            here: here.collect(),
            elsewhere: elsewhere.collect(),
        }
    }

    /// Each session has a number, and knows what the owner calls the others.
    fn seat_all(&mut self, cx: &App) {
        let shown = matches!(self.stage, Stage::Talking(_));
        let mut taken: Vec<u8> = self.lives().map(|live| live.seat.number).collect();
        for (at, live) in self.lives().enumerate() {
            live.seat.on_screen = shown && at == 0;
            if live.seat.number == 0 {
                let free = (1..=u8::MAX).find(|number| !taken.contains(number));
                live.seat.number = free.unwrap_or(u8::MAX);
                taken.push(live.seat.number);
            }
        }
        let called = self.each_live().map(|live| {
            let name = match &live.seat.name {
                Some(name) => name.clone(),
                None => text::clean(&self.name_of(live, cx)).replace('\n', " "),
            };
            (live.seat.number, text::cut(&name, CALLED_CELLS))
        });
        let called: Vec<(u8, String)> = called.collect();
        if self.each_live().any(|live| *live.seat.called != *called) {
            let called: Arc<[_]> = called.into();
            for live in self.lives() {
                live.seat.called = Arc::clone(&called);
            }
        }
    }

    /// What the others began in a session, or what waits there now, as the owner is to see it.
    fn see_to(&mut self, stood: &[Stood], cx: &mut Context<Self>) {
        let (mut began, mut asks) = (Vec::new(), Vec::new());
        for live in self.lives() {
            let Some(stood) = stood.iter().find(|stood| stood.id == live.seat.id) else {
                continue;
            };
            if live.busy() && !stood.busy {
                began.push(live.kept.id.clone());
            }
            if live.asked > stood.asked {
                asks.push((live.kept.id.clone(), !stood.waited));
            }
        }
        for id in &began {
            self.began(id, cx);
        }
        for (id, anew) in asks {
            match self.behind.iter().position(|one| one.live.kept.id == id) {
                Some(at) => self.behind_asks(at, anew, cx),
                None => self.ask_came(cx),
            }
            cx.notify();
        }
        self.start_helper(cx);
        self.watch_team(cx);
    }

    /// A turn began in the running session `id` without the owner.
    pub(super) fn began(&mut self, id: &str, cx: &mut Context<Self>) {
        if matches!(&self.stage, Stage::Talking(live) if live.kept.id == id) {
            // A kept session still being read is not opened over this.
            self.drop_load();
            self.run_clock(cx);
        } else {
            self.ended.remove(id);
        }
        cx.notify();
    }

    /// A report of the running session `id`, before it takes it: what asks for the others is answered. `None`: nothing
    /// is left of it.
    pub(super) fn heard(
        &mut self,
        id: &str,
        report: Report,
        cx: &mut Context<Self>,
    ) -> Option<Report> {
        // What a turn streams concerns nobody else.
        if Self::streams(&report) {
            return Some(report);
        }
        let seat = self.live_of(id)?.seat.id;
        match report {
            Report::TakePreview { helper, reply } => {
                self.look_over(seat, &helper, reply);
                None
            }
            Report::TakeWork {
                helper,
                close,
                now,
                start,
                reply,
            } => {
                let agents = agents(&mut self.stage, &mut self.behind);
                let take = self
                    .team
                    .takes(&agents, seat, &helper, close, now, start.as_deref());
                drop(agents);
                self.take_work(take, reply, cx);
                None
            }
            other => self.with_team(cx, |team, agents, standing| {
                team.hears(agents, seat, other, standing)
            }),
        }
    }

    /// What a report of session `id` changed, told to the others: not each word that streams, but every file changed.
    pub(super) fn told_others(&mut self, id: &str, streams: bool, cx: &mut Context<Self>) {
        let changed = |live: &mut Live| live.seat.mail.files.has_new();
        if !streams || self.live_of(id).is_some_and(changed) {
            self.sync_team(cx);
        }
    }

    /// Whether `report` is one of the many of a turn under way.
    pub(super) fn streams(report: &Report) -> bool {
        matches!(
            report,
            Report::Event(_) | Report::Beside(_, beside::Step::Did { .. })
        )
    }

    /// What the sessions share, told to each of them.
    pub(super) fn sync_team(&mut self, cx: &mut Context<Self>) {
        self.with_team(cx, |team, agents, standing| {
            team.sync(agents, standing);
        });
    }

    /// Whether the sessions have something to hear of each other while nobody does anything.
    fn team_goes(&self) -> bool {
        let mut lives = self.each_live();
        let several = lives.by_ref().nth(1).is_some();
        let awaits = |live: &Live| self.team.requests.awaits(live.seat.id);
        self.coming.is_some()
            || several && self.each_live().any(Live::busy)
            || self.each_live().any(awaits)
    }

    /// Tells the sessions of each other every few moments, as long as there is something to tell.
    fn watch_team(&mut self, cx: &mut Context<Self>) {
        if self.team_watch.is_some() || !self.team_goes() {
            return;
        }
        self.team_watch = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TEAM_LOOK).await;
                let goes = this.update(cx, |view, cx| {
                    view.sync_team(cx);
                    let goes = view.team_goes();
                    if !goes {
                        view.team_watch = None;
                    }
                    goes
                });
                if !goes.unwrap_or_default() {
                    return;
                }
            }
        }));
    }

    /// The owner's word on another agent's message that stands on the card.
    pub(super) fn answer_held(&mut self, lets_in: bool, cx: &mut Context<Self>) {
        let runtime = self.runtime.clone();
        let Some(live) = self.live() else { return };
        let Some(What::Waits(waits)) = live.asks.first().map(|open| &open.what) else {
            return;
        };
        let note = waits.note;
        live.answer_held(note, lets_in, &runtime);
        let (id, begins) = (live.kept.id.clone(), live.busy());
        if lets_in {
            self.team.owner_spoke();
        }
        if begins {
            self.began(&id, cx);
        }
        // Whoever asked for something that goes unread hears so.
        self.sync_team(cx);
        cx.notify();
    }

    /// Says that another agent's message waits, where the owner is on another page: nothing stands still for it.
    pub(super) fn say_letter(&self, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        let toast = Toast::new(t().letter_waits, t().dismiss).key(t().behind_look, move |_, cx| {
            view.update(cx, |view, cx| {
                view.page = PageKind::Conversation;
                view.pressed = None;
                cx.notify();
            })
            .ok();
        });
        show_toast(toast, cx);
    }

    /// Makes the next helper a lead asked for, one after another.
    fn start_helper(&mut self, cx: &mut Context<Self>) {
        while self.coming.is_none() && !self.team.queue.is_empty() {
            let agents = agents(&mut self.stage, &mut self.behind);
            // One whose lead went meanwhile is nobody's.
            let Some(making) = self.team.next_helper(&agents, &Servers::Owner) else {
                continue;
            };
            drop(agents);
            self.coming = Some(making.queued().clone());
            let (reports, inbox) = mpsc::unbounded_channel();
            let (done, waits) = oneshot::channel();
            let to = reports.clone();
            self.runtime.spawn(async move {
                let made = tokio::task::spawn_blocking(move || making.make()).await;
                let made: Helped = match made {
                    Ok(Ok((mut launch, building))) => {
                        launch.projects = false;
                        launch.screen = Screen::Window;
                        match session::build(launch, Arc::new(WindowHost), to).await {
                            Ok(made) => Ok((made, building)),
                            Err(reason) => Err((Box::new(gone(building).await), reason)),
                        }
                    }
                    Ok(Err(failed)) => Err(failed),
                    // Its task panicked: the window hears by the closed channel.
                    Err(_) => return,
                };
                // The window is gone: the helper's copy goes too.
                if let Err(Ok((_, building))) = done.send(made) {
                    gone(building).await;
                }
            });
            self.when_there(waits, cx, move |view, made, cx| {
                let inbox: Inbox = Arc::new(tokio::sync::Mutex::new(inbox));
                view.helper_made(made, reports, inbox, cx);
            });
        }
    }

    /// Has `act` take what the runtime sends once it is there. It is looked for, not awaited: the runtime's threads
    /// wake nothing of the window's.
    pub(super) fn when_there<T: 'static>(
        &self,
        waits: oneshot::Receiver<T>,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, Option<T>, &mut Context<Self>) + 'static,
    ) {
        cx.spawn(async move |this, cx| {
            let came = came(waits, cx).await;
            this.update(cx, |view, cx| act(view, came, cx)).ok();
        })
        .detach();
    }

    /// The helper being made stands, or never came: its lead hears so.
    pub(super) fn helper_made(
        &mut self,
        made: Option<Helped>,
        reports: mpsc::UnboundedSender<Report>,
        inbox: Inbox,
        cx: &mut Context<Self>,
    ) {
        let coming = self.coming.take();
        let ((parts, engine), building) = match made {
            Some(Ok(made)) => made,
            Some(Err((queued, reason))) => return self.helper_failed(&queued, &reason, cx),
            None => {
                // What made it broke off without a word.
                return match coming {
                    Some(queued) => self.helper_failed(&queued, "Glut broke off making it", cx),
                    None => self.see_to(&[], cx),
                };
            }
        };
        let plays = match building.fits(&parts) {
            Ok(plays) => plays,
            // Without the role that narrows it, it could do more than its lead: it does not start.
            Err(reason) => {
                let queued = building.queued.clone();
                self.hand_back((parts, engine));
                drop(self.runtime.spawn_blocking(move || building.drop_copy()));
                return self.helper_failed(&queued, &reason, cx);
            }
        };
        let lead = building.queued.lead;
        let lead = self.each_live().find(|live| live.seat.id == lead);
        let budget = lead.and_then(|lead| lead.kept.budget_left());
        let asked = &building.queued.asked;
        let folder = parts.config.cwd.clone();
        let mut live = Live::new(
            Wanted::new(folder),
            parts,
            engine,
            reports,
            Arc::clone(&inbox),
        );
        live.seat.role = plays;
        live.seat.name = Some(asked.name.clone());
        live.seat.tree = building.copy.as_ref().map(|copy| copy.tree.clone());
        live.kept.title = titled(&asked.name, &asked.task);
        live.kept.project = Some(building.project.clone());
        live.kept.budget = budget;
        let (seat, id) = (live.seat.id, live.kept.id.clone());
        let carry = Self::carries(id.clone(), inbox, cx);
        self.put_behind(Box::new(live), Some(carry), None);
        let stands = self.with_team(cx, |team, agents, _| {
            team.helper_ready(agents, seat, building)
        });
        if stands {
            self.sync_team(cx);
        } else {
            // Its copy went already.
            self.end_behind(&id, cx);
        }
        cx.notify();
    }

    fn helper_failed(&mut self, queued: &Queued, reason: &str, cx: &mut Context<Self>) {
        let reason = text::clean(reason);
        self.with_team(cx, |team, agents, _| {
            team.helper_failed(agents, queued, &reason)
        });
    }

    /// What taking `helper`'s work would bring session `lead`: read beside the window.
    fn look_over(
        &mut self,
        lead: u64,
        helper: &str,
        reply: oneshot::Sender<Result<Preview, String>>,
    ) {
        let agents = agents(&mut self.stage, &mut self.behind);
        match self.team.looks(&agents, lead, helper) {
            Ok(look) => drop(self.runtime.spawn_blocking(move || {
                let _ = reply.send(look.run());
            })),
            Err(reason) => drop(reply.send(Err(reason))),
        }
    }

    /// Takes a helper's work beside the window; then, if its lead asked for that, the helper ends.
    fn take_work(
        &mut self,
        take: Result<Take, String>,
        reply: oneshot::Sender<Result<String, String>>,
        cx: &mut Context<Self>,
    ) {
        let take = match take {
            Ok(take) => take,
            Err(reason) => return drop(reply.send(Err(reason))),
        };
        let (done, waits) = oneshot::channel();
        drop(self.runtime.spawn_blocking(move || {
            let _ = done.send(take.run());
        }));
        self.when_there(waits, cx, move |view, taken, cx| {
            let taken = match taken {
                Some(Ok(taken)) => taken,
                Some(Err(reason)) => return drop(reply.send(Err(reason))),
                // The lead hears that nobody answers.
                None => return,
            };
            // Notes the owner began on its changes would go with it.
            let begun = view.behind.iter().filter(|one| one.holds_notes(cx));
            let begun: Vec<u64> = begun.map(|one| one.live.seat.id).collect();
            let (said, ends) =
                view.with_team(cx, |team, agents, _| team.taken(agents, taken, &begun));
            let _ = reply.send(said);
            let ends = ends.and_then(|seat| {
                let ending = view.behind.iter().find(|one| one.live.seat.id == seat);
                ending.map(|one| one.live.kept.id.clone())
            });
            if let Some(id) = ends {
                view.end_behind(&id, cx);
                view.sync_team(cx);
            }
            cx.notify();
        });
    }
}

/// The helper of `building` does not come after all: its copy goes.
async fn gone(building: Building) -> Queued {
    let queued = building.queued.clone();
    let _ = tokio::task::spawn_blocking(move || building.drop_copy()).await;
    queued
}

/// What an agent said it works on: its own words, marked as such.
fn said_of_itself(doing: &str) -> String {
    fill(t().crew_doing, &[("doing", &text::clean(doing))])
}

/// What a helper's session is called: its name, and what it does.
fn titled(name: &str, task: &str) -> String {
    let title = glut_app::store::title_of(task);
    format!("{} · {title}", text::clean(name))
}
