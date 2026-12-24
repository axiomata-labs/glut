//! Loops in the window (T60a): `/loop <interval> <task>` begins a session behind the window that does the task again
//! and again, the interval counted from a round's end, as long as Glut is open. Between the rounds it rests and stays;
//! what a round may do is what the session it was begun from could.

use std::sync::Arc;
use std::time::Instant;

use chrono::Local;
use glut::Mode;
use glut::folders::Folder;
use glut_app::looping::{self, Asked, Command, Ended, Limits, Loop};
use glut_app::prefs::Prefs;
use glut_app::team::BACKGROUND_ASKED;
use glut_app::text::{self, Tone};
use glut_app::tr;
use gpui_kit::{AnyElement, Context, IntoElement as _};
use schimmer::parts::{Notice, NoticeTone, Toast, show_toast};

use super::behind::{Begin, On};
use super::{END_NOTIFICATION, GLUT, GlutWindow, Stage, panel};
use crate::live::round::Step;
use crate::live::{Live, Wanted};
use crate::talk::{Does, Entry, List, Part};
use crate::texts::{fill, t};

/// The most characters of a loop's name where the window speaks of it.
const NAME_CELLS: usize = 40;

/// A loop whose session is being made.
pub(super) struct Round {
    pub(super) asked: Asked,
    /// The loop of the session it was begun from goes on there: a fresh round has a session of its own. Until that is
    /// made the loop stays where it is, to be seen and stopped.
    pub(super) goes_on: bool,
    /// The folders beside the working one it may use.
    folders: Vec<Folder>,
}

#[cfg(test)]
impl Round {
    /// A loop's first, begun as `/loop` with `words` begins it.
    pub(super) fn first(words: &str) -> Self {
        let Ok(Command::Start(asked)) = looping::parse(words) else {
            panic!("{words} begins no loop");
        };
        Self {
            asked,
            goes_on: false,
            folders: Vec::new(),
        }
    }
}

/// How a loop stands: "every 10m · round 2 of 50 · next at 14:32 · $0.12".
pub(super) fn standing(looping: &Loop) -> String {
    let texts = t();
    // A round that runs is counted with those done.
    let round = looping.rounds + u32::from(looping.running());
    let when = match looping.next {
        None => texts.loop_now.to_owned(),
        Some(next) => fill(texts.loop_next, &[("time", &by_the_clock(next))]),
    };
    let every = looping::shown(looping.asked.every);
    let parts = [
        fill(texts.loop_every, &[("every", &every)]),
        fill(
            texts.loop_round,
            &[("n", &round), ("most", &looping.limits.rounds)],
        ),
        when,
        looping.spent_shown(),
    ];
    parts.join(" · ")
}

/// The same where there is little room: "Loop 2/50 · next at 14:32".
fn briefly(looping: &Loop) -> String {
    let round = looping.rounds + u32::from(looping.running());
    let next = looping.next.map_or_else(String::new, |next| {
        let next = fill(t().loop_next, &[("time", &by_the_clock(next))]);
        format!(" · {next}")
    });
    let most = looping.limits.rounds;
    fill(
        t().loop_short,
        &[("n", &round), ("most", &most), ("next", &next)],
    )
}

fn by_the_clock(then: Instant) -> String {
    let left = then.saturating_duration_since(Instant::now());
    (Local::now() + left).format("%H:%M").to_string()
}

impl GlutWindow {
    /// `/loop`: begins one, ends one, lists them, or says and keeps their limits.
    pub(super) fn loop_command(
        &mut self,
        rest: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let command = looping::parse(rest)?;
        let Stage::Talking(live) = &self.stage else {
            return Ok(());
        };
        let on_plan = live.engine.plan.is_some();
        if let Some(said) = looping::limit(&command, &self.home, live.parts.loops, on_plan) {
            let (said, _) = said?;
            self.say(text::sentence(&said), Tone::Quiet);
            return Ok(());
        }
        match command {
            Command::Start(asked) => self.start_loop(asked, rest, cx),
            Command::Stop(name) => self.stop_loop(name.as_deref(), cx),
            _ => {
                self.list_loops(cx);
                Ok(())
            }
        }
    }

    /// Has a session made behind the window that runs the loop `asked`, written as `words`.
    fn start_loop(
        &mut self,
        mut asked: Asked,
        words: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let loops = self
            .each_live()
            .filter(|live| live.looping.is_some())
            .count();
        // Loops spend with nobody there: they have a cap of their own, whatever the owner allowed for `/bg`.
        let works = self.behind_work();
        if (works >= BACKGROUND_ASKED && !self.more_sure) || loops >= BACKGROUND_ASKED {
            return Err(text::sentence(&tr!(loop_too_many, n = works.max(loops))));
        }
        let Stage::Talking(live) = &self.stage else {
            return Ok(());
        };
        if self.team.in_copy(live.seat.id) {
            return Err(text::sentence(tr!(copy_begins_none)));
        }
        asked.role = looping::role_of(asked.role.take(), live.seat.role.clone())?;
        if let Some(role) = &asked.role
            && live.parts.config.agents.get(role).is_none()
        {
            let known = live.parts.config.agents.known();
            return Err(tr!(no_role, name = text::clean(role), known = known).to_string());
        }
        let number = self.begins_on(words);
        self.make_round(number, asked, None, cx);
        Ok(())
    }

    /// Has the session made for a round, with what the session in the window — or the one its loop runs in, `from` —
    /// may do.
    fn make_round(
        &mut self,
        number: u64,
        asked: Asked,
        from: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let id = from.map(str::to_owned);
        let id = id.or_else(|| self.shown_session().map(|kept| kept.id.clone()));
        let Some(live) = id.and_then(|id| self.live_of(&id)) else {
            return;
        };
        let on = On::of(live);
        let mode = live.parts.tools.gate().map(|gate| gate.mode());
        let folders = live.parts.tools.folders().list();
        let wanted = Wanted::new(live.folder.clone());
        if let Some(begin) = self.begins.iter_mut().find(|begin| begin.number == number) {
            begin.round = Some(Round {
                asked,
                goes_on: from.is_some(),
                folders,
            });
        }
        self.make_behind(number, wanted, None, on, mode, cx);
    }

    /// The session of a loop's round is made, or could not be.
    pub(super) fn round_made(
        &mut self,
        round: Round,
        made: Result<Live, String>,
        mode: Option<Mode>,
        (words, from): (String, String),
        cx: &mut Context<Self>,
    ) {
        let Round {
            asked,
            goes_on,
            folders,
        } = round;
        // Its loop was stopped meanwhile, or the session it ran in closed: no round is due any more.
        let over = goes_on
            && self
                .live_of(&from)
                .is_none_or(|live| live.looping.is_none());
        let made = made.and_then(|mut live| match live.play(asked.role.as_deref()) {
            Ok(()) if !over => Ok(live),
            played => {
                self.end(Box::new(live), cx);
                Err(played.err().unwrap_or_default())
            }
        });
        if over {
            return;
        }
        let mut live = match made {
            Ok(live) => Box::new(live),
            // Nobody wrote anything that could come back: where the loop ran, its end is told.
            Err(reason) if goes_on => {
                let why = Ended::Failed(text::clean(&reason));
                return self.end_loop(&from, &why, cx);
            }
            Err(reason) => {
                return self.not_begun(format!("/loop {words}"), Vec::new(), &reason, &from, cx);
            }
        };
        let link = Arc::clone(&live.parts.loop_link);
        live.looping = if goes_on {
            self.live_of(&from).and_then(|before| {
                before.talk.say(t().loop_moved, Tone::Quiet);
                let mut looping = before.looping.take()?;
                looping.moves(link);
                Some(looping)
            })
        } else {
            let prefs = Prefs::load(&self.home);
            let limits = Limits::of(&prefs, live.parts.loops, live.engine.plan.is_some());
            self.say_loop_starts(&asked, limits, &live, &from);
            self.team.owner_spoke();
            Some(Box::new(Loop::new(asked, limits, link)))
        };
        if let (Some(mode), Some(gate)) = (mode, live.parts.tools.gate())
            && !live.parts.mode_locked
        {
            gate.set_mode(mode);
        }
        for folder in folders {
            // Checked when the owner gave them; the session's tools check each again as they reach it.
            let _ = live.parts.tools.folders().add(folder);
        }
        live.looped = None;
        let carry = Self::carries(live.kept.id.clone(), Arc::clone(&live.inbox), cx);
        self.put_behind(live, Some(carry), None);
        self.step_loops(cx);
    }

    /// Whether the session for the next round of the loop in `id` is being made.
    fn moves_on(&self, id: &str) -> bool {
        self.begins.iter().any(|begin| begin.moves_on(id))
    }

    /// Says in the session the loop was begun from that it starts, and where it ends by itself.
    fn say_loop_starts(&mut self, asked: &Asked, limits: Limits, live: &Live, from: &str) {
        let task = text::cut(&text::clean(&asked.task).replace('\n', " "), NAME_CELLS * 2);
        let every = looping::shown(asked.every);
        let said = fill(t().loop_begun, &[("every", &every), ("task", &task)]);
        let priced = live.engine.prices.is_some();
        let said = looping::starts(said, limits, live.engine.plan, priced);
        if let Some(live) = self.live_of(from) {
            live.talk.say(said, Tone::Quiet);
        }
    }

    /// Looks at every loop: a round over is counted, one that is due begins, and a loop at its end ends.
    pub(super) fn step_loops(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let looping = |live: &&Live| live.looping.is_some();
        let ids: Vec<String> = self
            .each_live()
            .filter(looping)
            .map(|live| live.kept.id.clone())
            .collect();
        if ids.is_empty() {
            self.loop_watch = None;
            return;
        }
        let runtime = self.runtime.clone();
        for id in ids {
            if self.moves_on(&id) {
                continue;
            }
            let step = self.live_of(&id).map(|live| live.look_at_loop(now));
            match step {
                Some(Step::Over(why)) => self.end_loop(&id, &why, cx),
                Some(Step::Done) => self.tell_round(&id, cx),
                Some(Step::Due { fresh: true }) => self.renew_round(&id, cx),
                Some(Step::Due { fresh: false }) => {
                    // It knows of the others as they stand now.
                    self.sync_team(cx);
                    let begun = self.live_of(&id).map(|live| live.begin_round(&runtime));
                    match begun {
                        Some(Err(why)) => self.end_loop(&id, &why, cx),
                        _ => self.began(&id, cx),
                    }
                }
                Some(Step::Nothing) | None => {}
            }
        }
        self.watch_loops(cx);
        cx.notify();
    }

    /// Wakes for the round that is due next.
    fn watch_loops(&mut self, cx: &mut Context<Self>) {
        let resting = self
            .each_live()
            .filter(|live| !self.moves_on(&live.kept.id));
        let due = resting.filter_map(Live::round_due).min();
        self.loop_watch = due.map(|due| {
            let left = due.saturating_duration_since(Instant::now());
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(left).await;
                this.update(cx, |view, cx| view.step_loops(cx)).ok();
            })
        });
    }

    /// The next round has a conversation of its own: once its session is made the loop goes on there, and the one it
    /// ran in rests.
    fn renew_round(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(live) = self.live_of(id) else { return };
        // As the owner has it by now, not as the loop began.
        let role = live.seat.role.clone();
        let Some(looping) = &mut live.looping else {
            return;
        };
        looping.asked.role = role;
        let asked = looping.asked.clone();
        let number = self.begins_for(&asked.task, id);
        self.make_round(number, asked, Some(id), cx);
    }

    /// The loop of the session `id` ends, `why` told where the owner sees it. The session stays, to be read.
    pub(super) fn end_loop(&mut self, id: &str, why: &Ended, cx: &mut Context<Self>) {
        let Some(live) = self.live_of(id) else { return };
        let Some(looping) = live.looping.take() else {
            return;
        };
        looping.link.stop();
        if live.busy() {
            live.stop_all();
        }
        // The session of a next round under way is not wanted any more.
        self.begins.retain(|begin| !begin.moves_on(id));
        self.tell_loop_over(&looping, why, id, cx);
        self.sync_team(cx);
        cx.notify();
    }

    fn tell_loop_over(&mut self, looping: &Loop, why: &Ended, id: &str, cx: &mut Context<Self>) {
        let name = text::cut(
            &text::clean(&looping.asked.task).replace('\n', " "),
            NAME_CELLS,
        );
        let said = fill(
            t().loop_over,
            &[
                ("name", &name),
                ("why", &why.said()),
                ("rounds", &looping.rounds),
                ("cost", &looping.spent_shown()),
            ],
        );
        let shown = self.shown_session().is_some_and(|kept| kept.id == id);
        let project = self
            .behind
            .iter()
            .find(|one| one.live.kept.id == id)
            .map(|one| one.project().to_owned());
        let tone = if why.well() { Tone::Quiet } else { Tone::Fault };
        if let Some(live) = self.live_of(id) {
            live.looped = Some(tr!(
                loop_card_ended,
                rounds = looping.rounds,
                most = looping.limits.rounds
            ));
            live.talk.say(said.clone(), tone);
        }
        // The owner's own stop is no news to them.
        if *why == Ended::Stopped {
            return;
        }
        if let Some(project) = project {
            let well = why.well();
            self.ended
                .insert(id.to_owned(), panel::Ended { project, well });
        }
        if !self.active {
            let live = self.each_live().find(|live| live.kept.id == id);
            if let Some(live) = live.filter(|live| self.tells_end(live, looping.began.elapsed())) {
                let tag = format!("{END_NOTIFICATION}-{id}");
                self.notify_system(tag, GLUT, &live.folder, &said, cx);
            }
        } else if !shown {
            let toast = Toast::new(said, t().dismiss);
            let toast = if why.well() { toast } else { toast.grave() };
            let (view, id) = (cx.entity().downgrade(), id.to_owned());
            let toast = toast.key(t().behind_look, move |_, cx| {
                view.update(cx, |view, cx| view.go_to(&id, cx)).ok();
            });
            show_toast(toast, cx);
        }
    }

    /// A round ended, and the owner asked to be told of each.
    fn tell_round(&self, id: &str, cx: &mut Context<Self>) {
        // Behind others the system says it; what the owner looks at needs no telling.
        if !self.active || self.shown_session().is_some_and(|kept| kept.id == id) {
            return;
        }
        let Some(live) = self.each_live().find(|live| live.kept.id == id) else {
            return;
        };
        let Some(looping) = live.looping.as_ref().filter(|looping| looping.asked.notify) else {
            return;
        };
        let name = text::cut(&self.name_of(live, cx).replace('\n', " "), NAME_CELLS);
        let said = fill(
            t().loop_round_done,
            &[("n", &looping.rounds), ("name", &name)],
        );
        let (view, id) = (cx.entity().downgrade(), id.to_owned());
        let toast = Toast::new(said, t().dismiss).key(t().behind_look, move |_, cx| {
            view.update(cx, |view, cx| view.go_to(&id, cx)).ok();
        });
        show_toast(toast, cx);
    }

    /// `/loop stop [name]`: that loop, or the only one.
    fn stop_loop(&mut self, name: Option<&str>, cx: &mut Context<Self>) -> Result<(), String> {
        let wanted = name.unwrap_or_default().trim().to_lowercase();
        let loops = self.each_live().filter(|live| live.looping.is_some());
        let loops: Vec<(String, String)> = loops
            .map(|live| (live.kept.id.clone(), self.name_of(live, cx).to_lowercase()))
            .collect();
        // One whose first session is still being made runs nowhere yet, and is a loop as the others are.
        let begins = |begin: &Begin| begin.begins_loop(&wanted);
        let beginning = self.begins.iter().filter(|begin| begins(begin)).count();
        let mut fitting = loops.iter().filter(|(_, name)| name.contains(&wanted));
        match (fitting.next(), fitting.next(), beginning) {
            (None, _, 1) => {
                self.begins.retain(|begin| !begins(begin));
                self.say(t().loop_stopped, Tone::Quiet);
                Ok(())
            }
            (Some((id, _)), None, 0) => {
                let id = id.clone();
                let shown = self.shown_session().is_some_and(|kept| kept.id == id);
                self.end_loop(&id, &Ended::Stopped, cx);
                if !shown {
                    self.say(t().loop_stopped, Tone::Quiet);
                }
                Ok(())
            }
            _ if loops.is_empty() && beginning == 0 => Err(text::sentence(tr!(loop_none))),
            _ => {
                self.list_loops(cx);
                Err(t().loop_which.to_owned())
            }
        }
    }

    /// The loops of the window, to go to one by a click.
    fn list_loops(&mut self, cx: &mut Context<Self>) {
        let entries: Vec<Entry> = self
            .each_live()
            .filter_map(|live| {
                let looping = live.looping.as_ref()?;
                let project = live.kept.project.clone();
                Some(Entry {
                    name: self.name_of(live, cx),
                    about: standing(looping),
                    now: false,
                    does: Does::Opens {
                        id: live.kept.id.clone(),
                        project: project.unwrap_or_else(|| live.folder.clone()),
                        find: None,
                    },
                })
            })
            .collect();
        if entries.is_empty() {
            return self.say(text::sentence(tr!(loop_none)), Tone::Quiet);
        }
        if let Some(live) = self.live() {
            live.talk.offer(List {
                title: t().loop_title.to_owned(),
                parts: vec![Part {
                    name: String::new(),
                    entries,
                }],
                foot: None,
            });
        }
    }

    /// Over the field of a session that runs a loop: how it stands, and the key that ends it.
    pub(super) fn loop_over_field(
        &self,
        live: &Live,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let looping = live.looping.as_ref()?;
        let id = live.kept.id.clone();
        let (says, ends) = if self.low || self.tight {
            (briefly(looping), t().loop_end_short)
        } else {
            (standing(looping), t().loop_end)
        };
        let notice = Notice::new("loop", NoticeTone::Info, says).action(
            ends,
            cx.listener(move |view, _, _, cx| view.end_loop(&id, &Ended::Stopped, cx)),
        );
        Some(notice.into_any_element())
    }

    /// The numbers of the sessions that run a loop: they lead no helpers.
    pub(super) fn loop_seats(&self) -> Vec<u64> {
        let loops = self.each_live().filter(|live| live.looping.is_some());
        loops.map(|live| live.seat.id).collect()
    }
}
