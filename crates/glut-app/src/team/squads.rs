//! The owner's team (`/team`, [`crate::squad`]) as the window that runs it keeps it: its members seated beside the
//! lead, each step of the line done — a member asked, a job run beside the surface, the owner told —, and what came of
//! it handed back to the line.
//!
//! A member is a helper of the session the team was started in: it gets that session's rights and no more, and leads
//! none itself. What it is asked is a request on the window's books, whose answer goes to the line rather than to a
//! model. In a guided team nobody else writes to a member, nor it to anybody: whoever builds has no word with whoever
//! judges.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use glut::permissions::{Answer, AskRequest, Mode};
use glut::planning::EXIT_PLAN;
use glut::team::NoteKind;
use glut::{FinishReason, RunOutcome};
use tokio::sync::oneshot;

use super::helpers::MOST_HELPERS;
use super::purse::Pot;
use super::{Agents, Queued, Standing, Team, at, deliver_model};
use crate::helpers::Asked;
use crate::mail::{Delivered, Why};
use crate::requests::{Back, Owed};
use crate::session::{self, Report};
use crate::squad::line::{Came, Do};
use crate::squad::{
    self, Brings, Checks, Choice, Did, Held, Hold, Made, Part, Place, SHUT, Sits, Squad, Station,
    Way, Word, Work,
};
use crate::text::Tone;
use crate::{roles, tell};

/// How often in a row a member whose turn ended at its time or its steps goes on by itself. The brake of a team's work
/// is its budget; this one is for a model that does not get anywhere.
const MOST_GOING_ON: u8 = 5;

impl Team {
    /// The team session `id` leads or sits in.
    pub fn squad_of(&self, id: u64) -> Option<&Squad> {
        self.squads.iter().find(|squad| squad.part_of(id).is_some())
    }

    /// The session that leads the team of session `id`; `id` itself where it sits in none. The owner speaks to a team
    /// from any session of it.
    pub fn lead_of(&self, id: u64) -> u64 {
        self.squad_of(id).map_or(id, |squad| squad.lead)
    }

    fn squad(&mut self, mark: u64) -> Option<&mut Squad> {
        self.squads.iter_mut().find(|squad| squad.mark == mark)
    }

    fn led_by(&mut self, lead: u64) -> Option<&mut Squad> {
        self.squads.iter_mut().find(|squad| squad.lead == lead)
    }

    /// Whether session `id` sits in a guided team it does not lead: only Glut and the owner write to it.
    pub(super) fn is_apart(&self, id: u64) -> bool {
        let of = |squad: &Squad| squad.is_guided() && squad.members().any(|member| member == id);
        self.squads.iter().any(of)
    }

    /// The sessions the surface has to end now: members whose place another takes, or whose team is over.
    pub fn take_leaving(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.leaving)
    }

    /// The owner starts the team of `choice` in session `lead`. Its members come one after the other, as helpers do; a
    /// guided one's lead plans from now on, and what the owner writes to it next is the task.
    ///
    /// # Errors
    ///
    /// Why there can be none here, for the owner.
    pub fn starts_squad(
        &mut self,
        agents: &mut Agents,
        lead: u64,
        choice: Choice,
        standing: &Standing,
    ) -> Result<(), String> {
        let choice = choice.tidy();
        let here = at(agents, lead).ok_or(tr!(squad_not_here))?;
        if !standing.may_split
            || self.is_helper(lead)
            || standing.contained.contains(&lead)
            || standing.leads_none.contains(&lead)
        {
            return Err(tr!(squad_not_here).into());
        }
        let parts = Arc::clone(agents[here].parts());
        let role = agents[here].role();
        let role = role.and_then(|name| parts.config.agents.get(name));
        if role.is_some_and(|role| role.tools.is_some()) {
            return Err(tr!(squad_narrowed).into());
        }
        if self.squad_at_work(lead) {
            return Err(tr!(squad_at_work).into());
        }
        // What it does now would go on under other rules.
        if agents[here].stands().turn {
            return Err(tr!(squad_lead_works).into());
        }
        let guided = choice.way == Way::Guided;
        let gate = parts.tools.gate();
        if guided && (gate.is_none() || !session::sandboxed(&parts)) {
            return Err(tr!(squad_no_sandbox).into());
        }
        if guided && parts.mode_locked && agents[here].mode() != Mode::Plan {
            return Err(tr!(mode_locked).into());
        }
        let theirs = self.led_by(lead).map_or(0, |squad| squad.seats.len());
        let others = self.helpers.len() + self.queue.len() + standing.coming.len() - theirs;
        if others + choice.parts().len() > MOST_HELPERS {
            return Err(tr!(squad_no_room, n = MOST_HELPERS));
        }
        self.ends_squad(agents, lead);
        self.squads_made += 1;
        let mark = self.squads_made;
        let mut squad = Squad::new(mark, lead, choice);
        squad.pot = Pot::of(&*agents[here]);
        // Known by a name no other agent has, nor plays a role of.
        let taken = |name: &str| {
            let named = |agent: &&mut (dyn super::Agent + '_)| {
                agent.name() == Some(name) || agent.role() == Some(name)
            };
            let leaves = |id: u64| self.leaving.contains(&id);
            agents
                .iter()
                .any(|agent| named(agent) && !leaves(agent.id()))
                || standing.coming.contains(&name)
                || self.queue.iter().any(|queued| queued.asked.name == name)
        };
        for at in 0..squad.seats.len() {
            let own = squad.seats[at].name.clone();
            if taken(&own) {
                let given = |name: &str| squad.seats.iter().any(|seat| seat.name == name);
                let free = (2..).map(|n| format!("{own}-{n}"));
                let free = free.into_iter().find(|name| !taken(name) && !given(name));
                squad.seats[at].name = free.unwrap_or_default();
            }
        }
        if guided {
            if let Some(gate) = gate {
                squad.mode_before = Some(gate.mode());
                gate.set_mode(Mode::Plan);
            }
            parts.pane_link.set_team_plan(Some(squad.choice.builders));
        }
        self.squads.push(squad);
        self.counts_squads(agents);
        match guided {
            true => self.makes_copies(agents, mark),
            false => self.seats_all(agents, mark),
        }
        Ok(())
    }

    /// Whether the team session `lead` leads has something under way: a task, or a question about its plan.
    pub fn squad_at_work(&self, lead: u64) -> bool {
        let squad = self.squads.iter().find(|squad| squad.lead == lead);
        squad.is_some_and(|squad| squad.is_guided() && squad.line.is_under_way())
    }

    /// Whether something goes with the team session `lead` leads, should it end now: a task under way — or, in a free
    /// one, what its builders changed and nobody took, which only their copies tell.
    pub fn squad_would_lose(&self, lead: u64) -> bool {
        let squad = self.squads.iter().find(|squad| squad.lead == lead);
        squad.is_some_and(|squad| !squad.is_guided() && squad.members().next().is_some())
            || self.squad_at_work(lead)
    }

    /// The task `/team` was given, for the lead of the team that begins ([`Team::take_tasks`]).
    pub fn gives_task(&mut self, lead: u64, task: String) {
        if let Some(squad) = self.led_by(lead) {
            squad.task = Some(task);
        }
    }

    /// The tasks that can begin, each with its lead's session: a guided team's at once, for its lead only plans; a
    /// free one's when everybody is here, for the lead may turn to them at once. The surface sends them as the owner's
    /// words.
    pub fn take_tasks(&mut self) -> Vec<(u64, String)> {
        let ready = self.squads.iter_mut().filter(|squad| {
            let coming = |seat: &squad::Seat| seat.place == Place::Coming;
            squad.is_guided() || !squad.seats.iter().any(coming)
        });
        ready
            .filter_map(|squad| Some((squad.lead, squad.task.take()?)))
            .collect()
    }

    /// The team session `lead` leads ends: its members go ([`Team::take_leaving`]), and what they made with them. The
    /// lead stays as it was before.
    pub fn ends_squad(&mut self, agents: &mut Agents, lead: u64) -> bool {
        let Some(place) = self.squads.iter().position(|squad| squad.lead == lead) else {
            return false;
        };
        let mut squad = self.squads.remove(place);
        self.requests.forget_squad(squad.mark);
        // What it is about to bring over stays where it is, its question to the owner with it.
        squad.over.store(true, Ordering::SeqCst);
        squad.runs.drain(..).for_each(|run| run.abort());
        self.dismisses(&mut squad);
        if let Some(held) = squad.held.take() {
            let _ = held.reply.send(Answer::Deny);
        }
        if let Some(here) = at(agents, lead) {
            Self::leaves_pot(&*agents[here], &squad.pot);
            let parts = agents[here].parts();
            parts.pane_link.set_team_plan(None);
            if let (Some(gate), Some(before)) = (parts.tools.gate(), squad.mode_before)
                && gate.mode() == Mode::Plan
            {
                gate.set_mode(before);
            }
        }
        // The lead's own helpers, who were on the team's limit too, stay without it.
        for helper in self.helpers.iter().filter(|helper| helper.is_own_of(lead)) {
            if let Some(at) = at(agents, helper.id) {
                agents[at].parts().pane_link.set_purse(None);
            }
        }
        true
    }

    /// Everybody but the lead goes, and the copies they worked in.
    fn dismisses(&mut self, squad: &mut Squad) {
        let mark = squad.mark;
        self.queue
            .retain(|queued| queued.sits.as_ref().is_none_or(|sits| sits.squad != mark));
        for seat in &mut squad.seats {
            if let Place::Here(id) = seat.place {
                self.leaving.push(id);
            }
            seat.place = Place::Empty;
            seat.asked = None;
        }
        squad::let_go(std::mem::take(&mut squad.copies));
    }

    /// A team of session `lead` whose members are the sessions `seated`, one after the other, and whose task went
    /// through `came`: for a picture, or a surface's own test. Nothing of it is asked or made.
    #[doc(hidden)]
    pub fn poses_squad(
        &mut self,
        lead: u64,
        choice: Choice,
        seated: impl IntoIterator<Item = u64>,
        came: impl IntoIterator<Item = Came>,
    ) {
        self.squads_made += 1;
        let mut squad = Squad::new(self.squads_made, lead, choice.tidy());
        for (seat, id) in squad.seats.iter_mut().zip(seated) {
            seat.place = Place::Here(id);
        }
        for came in came {
            squad.line.takes(came);
        }
        self.squads.push(squad);
    }

    /// The owner's word, said in session `id`, where the team of that waits for it.
    ///
    /// # Errors
    ///
    /// It waits for none, for the owner.
    pub fn squad_word(&mut self, agents: &mut Agents, id: u64, word: Word) -> Result<(), String> {
        let lead = self.lead_of(id);
        let squad = self.led_by(lead).ok_or(tr!(squad_none))?;
        if !squad.is_guided() || !squad.line.stands() {
            return Err(tr!(squad_waits_not).into());
        }
        if word == Word::Take && !squad.line.may_take() {
            return Err(tr!(squad_words_unbuilt).into());
        }
        squad.forced = word == Word::Take;
        let mark = squad.mark;
        self.squad_goes(agents, mark, Came::Owner(word));
        Ok(())
    }

    /// The owner says `more` with their yes to the plan of the team session `lead` leads, before that answer goes out:
    /// whoever builds it reads that too, not the lead alone — with what looks like a secret masked, as the `parts` of
    /// the lead's session mask all the owner writes.
    pub fn owner_adds(&mut self, lead: u64, parts: &session::Parts, more: &str) {
        if let Some(squad) = self.led_by(lead).filter(|squad| squad.is_guided()) {
            let (more, _) = session::masked(parts.config.masks.as_ref(), more);
            squad.line.owner_adds(&more);
        }
    }

    /// Makes the copies for the team `mark` beside the surface.
    fn makes_copies(&mut self, agents: &mut Agents, mark: u64) {
        let Some(squad) = self.squad(mark) else {
            return;
        };
        squad.makes = true;
        squad.worn = false;
        let (lead, builders) = (squad.lead, squad.choice.builders);
        let Some(lead) = at(agents, lead).map(|at| &agents[at]) else {
            return;
        };
        let (home, cwd) = (lead.parts().home.clone(), lead.cwd().to_path_buf());
        self.job(agents, mark, move || {
            Did::Copies(squad::make(&home, &cwd, builders))
        });
    }

    /// Runs `job`, which reads and writes files, beside the surface; what it did comes back as a report of the lead's.
    fn job(&self, agents: &Agents, mark: u64, job: impl FnOnce() -> Did + Send + 'static) {
        let lead = self.squads.iter().find(|squad| squad.mark == mark);
        let Some(lead) = lead.and_then(|squad| at(agents, squad.lead)) else {
            return;
        };
        let reports = agents[lead].reports();
        tokio::task::spawn_blocking(move || {
            let _ = reports.send(Report::Squad(mark, Box::new(job())));
        });
    }

    /// Queues every member of the team `mark` that is not here.
    fn seats_all(&mut self, agents: &mut Agents, mark: u64) {
        let parts: Vec<Part> = self.squad(mark).map_or(Vec::new(), |squad| {
            squad.seats.iter().map(|seat| seat.part).collect()
        });
        for part in parts {
            self.queues(agents, mark, part);
        }
    }

    /// Queues a session for `part`, where nobody has the place.
    fn queues(&mut self, agents: &Agents, mark: u64, part: Part) {
        let lead = self.squad(mark).map(|squad| squad.lead);
        let Some(here) = lead.and_then(|lead| at(agents, lead)) else {
            return;
        };
        let lead = &agents[here];
        let apart = session::sandboxed(lead.parts());
        let mode = lead.mode();
        let Some(squad) = self.squad(mark) else {
            return;
        };
        let guided = squad.is_guided();
        let sits = Sits {
            squad: mark,
            part,
            // A guided team changes nothing before the owner's yes.
            mode: match guided {
                true if squad.line.is_under_way() => squad.mode,
                true => Mode::Plan,
                false => mode,
            },
            own: squad.copy_of(part).cloned(),
        };
        let runs = squad.choice.runs(part).cloned();
        let lead = squad.lead;
        let Some(seat) = squad.seat(part).filter(|seat| seat.place == Place::Empty) else {
            return;
        };
        seat.place = Place::Coming;
        let asked = Asked {
            name: seat.name.clone(),
            role: role_of(part, Station::Plan).map(str::to_owned),
            provider: runs.as_ref().map(|runs| runs.provider.clone()),
            model: runs.map(|runs| runs.model),
            // In a free team each builder has a copy of its own, as a helper asked for with one; the others read.
            copy: !guided && apart && matches!(part, Part::Builder(_)),
            task: String::new(),
        };
        self.queue.push_back(Queued {
            lead,
            asked,
            request: None,
            sits: Some(sits),
        });
    }

    /// The place a session is made for as `sits` says, where it still waits for that one: not for one with new copies.
    fn awaited(&mut self, sits: &Sits) -> Option<&mut squad::Seat> {
        let squad = self.squad(sits.squad)?;
        let same = match (&sits.own, squad.copy_of(sits.part)) {
            (Some(theirs), Some(ours)) => Arc::ptr_eq(theirs, ours),
            (None, None) => true,
            _ => false,
        };
        let seat = squad.seat(sits.part)?;
        (same && seat.place == Place::Coming).then_some(seat)
    }

    /// The session `id` was made for a place in a team. `false`: the place is no more, and the session goes again.
    pub(super) fn seated(&mut self, agents: &mut Agents, id: u64, sits: &Sits) -> bool {
        let Some(seat) = self.awaited(sits) else {
            return false;
        };
        seat.place = Place::Here(id);
        let due = seat.due.take();
        // Before anything is asked of it: it begins on the team's limit.
        self.counts_squads(agents);
        self.fits_seat(agents, sits.squad, sits.part);
        if let Some(text) = due
            && let Some(came) = self.asks(agents, sits.squad, sits.part, text)
        {
            self.squad_goes(agents, sits.squad, came);
        }
        self.tells_lead(agents, sits.squad);
        true
    }

    /// A free team is complete, or as complete as it gets: its lead hears once who is there.
    fn tells_lead(&mut self, agents: &Agents, mark: u64) {
        let Some(squad) = self.squad(mark) else {
            return;
        };
        let coming = |seat: &squad::Seat| seat.place == Place::Coming;
        if squad.is_guided() || squad.told || squad.seats.iter().any(coming) {
            return;
        }
        if squad.members().next().is_none() {
            return;
        }
        squad.told = true;
        let (lead, note) = (squad.lead, squad::words::everybody_is_here(&squad.seats));
        if let Some(at) = at(agents, lead) {
            agents[at].parts().glut_notes.send(note);
        }
    }

    /// The session for the place `sits` could not be made.
    pub(super) fn not_seated(&mut self, agents: &mut Agents, sits: &Sits, reason: &str) {
        let Some(seat) = self.awaited(sits) else {
            return;
        };
        seat.place = Place::Empty;
        let due = seat.due.take().is_some();
        let Some(lead) = self.squad(sits.squad).map(|squad| squad.lead) else {
            return;
        };
        let said = tr!(squad_seat_failed, name = sits.part.shown(), reason = reason);
        match due {
            true => {
                let came = Came::Silent(sits.part, said);
                self.squad_goes(agents, sits.squad, came);
            }
            false => says(agents, lead, said, Tone::Fault),
        }
        self.tells_lead(agents, sits.squad);
    }

    /// What a member of a guided team may do now: nothing before the owner's yes; then what they said yes to. A builder
    /// has the mode and the plan's own commands, and changes none of the reviewer's tests. Whoever judges the work runs
    /// only commands that read where it lies: what was built is run by Glut alone, in a copy that goes.
    fn fits_seat(&mut self, agents: &Agents, mark: u64, part: Part) {
        let Some(squad) = self.squad(mark).filter(|squad| squad.is_guided()) else {
            return;
        };
        let Some(own) = squad.copy_of(part).cloned() else {
            return;
        };
        let (approved, built) = (squad.line.is_under_way(), squad.line.is_built());
        let mode = if approved { squad.mode } else { Mode::Plan };
        let builds = matches!(part, Part::Builder(_));
        let checks = match approved && builds {
            true => squad.line.plan().checks.clone(),
            false => Vec::new(),
        };
        let tests = squad.work.tests.iter().filter(|_| builds);
        let shut: Vec<String> = tests.map(|test| own.named(&test.path)).collect();
        let Some(Place::Here(id)) = squad.seat(part).map(|seat| seat.place) else {
            return;
        };
        let Some(member) = at(agents, id) else {
            return;
        };
        let tools = &agents[member].parts().tools;
        if let Some(gate) = tools.gate() {
            gate.set_mode(mode);
            // The plan is the lead's: a member that sent one would ask the owner to let it build beside the team.
            gate.set_plans(false);
            gate.set_only_reading_commands(!builds && built);
            for command in &checks {
                gate.allow_exactly(command);
            }
        }
        tools.keep_shut(&own.cwd, &shut, SHUT);
    }

    fn fits_all(&mut self, agents: &Agents, mark: u64) {
        let parts: Vec<Part> = self.squad(mark).map_or(Vec::new(), |squad| {
            squad.seats.iter().map(|seat| seat.part).collect()
        });
        for part in parts {
            self.fits_seat(agents, mark, part);
        }
    }

    /// `came` goes to the line of the team `mark`, and what follows from it is done.
    fn squad_goes(&mut self, agents: &mut Agents, mark: u64, came: Came) {
        let mut next = VecDeque::from([came]);
        while let Some(came) = next.pop_front() {
            let Some(squad) = self.squad(mark) else {
                return;
            };
            if came == Came::SentBack {
                // What the critic still says of that plan is about none any more.
                squad.waits = false;
                squad.due = None;
                let critic = squad.seat(Part::Critic);
                critic.into_iter().for_each(|seat| {
                    seat.asked = None;
                    seat.due = None;
                });
            }
            for step in squad.line.takes(came) {
                next.extend(self.does(agents, mark, step));
            }
        }
    }

    /// Does a step of the line's; what came of it, where that is known at once.
    fn does(&mut self, agents: &mut Agents, mark: u64, step: Do) -> Option<Came> {
        let squad = self.squad(mark)?;
        let lead = squad.lead;
        let here = at(agents, lead)?;
        match step {
            Do::Ready => self.readies(agents, mark),
            Do::Ask(part @ (Part::Reviewer | Part::Critic), text) if squad.before.is_none() => {
                // First the work goes where they read it.
                squad.due = Some((part, text));
                let (own, tree) = (Arc::clone(squad.copies.first()?), squad.work.tree.clone());
                self.job(agents, mark, move || {
                    let laid = crate::worktree::lay(&own.copy.tree, &tree, &own.copy.tree);
                    drop(own);
                    Did::Laid(laid)
                });
                None
            }
            Do::Ask(part, text) => self.asks(agents, mark, part, text),
            Do::Rework(said) => {
                let held = squad.held.take()?;
                let note = squad::words::plan_again(&said);
                agents[here].parts().glut_notes.send(note);
                let _ = held.reply.send(Answer::Deny);
                None
            }
            Do::Offer(said) => {
                let held = squad.held.take()?;
                offers(agents[here].reports(), mark, held, said);
                None
            }
            Do::Keep(builders) => {
                let (copies, work) = (squad.copies.clone(), squad.work.clone());
                let before = squad.before.clone().unwrap_or_else(|| work.tree.clone());
                self.rests_all(agents, mark);
                self.job(agents, mark, move || {
                    let kept = squad::keep(&copies, work, &before, builders);
                    drop(copies);
                    Did::Kept(kept)
                });
                None
            }
            Do::Join(builders) => {
                let (copies, work) = (squad.copies.clone(), squad.work.clone());
                let masks = self.masks_of_hands(agents, mark);
                self.rests_all(agents, mark);
                self.job(agents, mark, move || {
                    let (work, went) = squad::join(&copies, work, builders, masks.as_ref());
                    drop(copies);
                    Did::Joined(work, went)
                });
                None
            }
            Do::Check(commands) => {
                let masks = self.masks_of_hands(agents, mark);
                let squad = self.squad(mark)?;
                let parts = agents[here].parts();
                let checks = Checks {
                    own: Hold::new(Arc::clone(squad.copies.first()?)),
                    work: squad.work.clone(),
                    commands,
                    cwd: parts.config.cwd.clone(),
                    home: parts.home.clone(),
                    gate: Arc::clone(parts.tools.gate()?),
                    mode: squad.mode,
                    sandbox: parts.config.sandbox.clone(),
                    masks,
                };
                self.runs(agents, mark, async { Did::Checked(checks.run().await) });
                None
            }
            Do::Take => {
                let parts = agents[here].parts();
                let brings = Brings {
                    own: Hold::new(Arc::clone(squad.copies.first()?)),
                    tree: squad.work.tree.clone(),
                    cwd: parts.config.cwd.clone(),
                    home: parts.home.clone(),
                    gate: Arc::clone(parts.tools.gate()?),
                    mode: squad.mode,
                    forced: std::mem::take(&mut squad.forced),
                    over: Arc::clone(&squad.over),
                };
                self.runs(agents, mark, async { Did::Taken(brings.run().await) });
                None
            }
            Do::Stand(why) => {
                let said = why.said(squad.line.may_take());
                says(agents, lead, said, Tone::Heed);
                None
            }
            Do::End(report) => {
                squad.worn = true;
                let took = squad.took.take();
                let tone = match report.files {
                    Some(_) => Tone::Fine,
                    None => Tone::Quiet,
                };
                agents[here]
                    .parts()
                    .glut_notes
                    .send(squad::words::over(&report));
                says(agents, lead, report.said(took.as_ref()), tone);
                // What the owner said yes to is over with it.
                self.fits_all(agents, mark);
                None
            }
        }
    }

    /// Runs `did`, which may ask the owner, beside the surface: it ends with the team.
    fn runs(
        &mut self,
        agents: &Agents,
        mark: u64,
        did: impl Future<Output = Did> + Send + 'static,
    ) {
        let lead = self.squad(mark).and_then(|squad| at(agents, squad.lead));
        let (Some(lead), Some(squad)) = (lead, self.squad(mark)) else {
            return;
        };
        let reports = agents[lead].reports();
        let run = tokio::spawn(async move {
            let _ = reports.send(Report::Squad(mark, Box::new(did.await)));
        });
        squad.runs.retain(|run| !run.is_finished());
        squad.runs.push(run.abort_handle());
    }

    /// What the members' commands left running ends before Glut puts together what they made.
    fn rests_all(&mut self, agents: &Agents, mark: u64) {
        let Some(squad) = self.squad(mark) else {
            return;
        };
        for seat in &squad.seats {
            if let Place::Here(id) = seat.place
                && let Some(at) = at(agents, id)
            {
                agents[at].parts().tools.end_jobs();
            }
        }
    }

    /// The copies are to hold the lead's folder as it is now: they do, are made anew, or it is looked at first.
    fn readies(&mut self, agents: &mut Agents, mark: u64) -> Option<Came> {
        let squad = self.squad(mark)?;
        squad.waits = true;
        if squad.makes {
            return None;
        }
        let Some(own) = squad.copies.first().filter(|_| !squad.worn).map(Arc::clone) else {
            return self.renews(agents, mark);
        };
        self.job(agents, mark, move || {
            let stands = crate::worktree::stands_as(&own.copy.tree.repo);
            drop(own);
            Did::Stands(stands)
        });
        None
    }

    /// New copies, and new members in them: the old ones know a folder that is no more.
    fn renews(&mut self, agents: &mut Agents, mark: u64) -> Option<Came> {
        let squad = self.squad(mark)?;
        let written = squad.seats.iter().find(|seat| match seat.place {
            Place::Here(id) => at(agents, id).is_some_and(|at| agents[at].owners_waiting() > 0),
            _ => false,
        });
        if let Some(seat) = written {
            let why = tr!(squad_words_wait, name = seat.part.shown());
            squad.waits = false;
            return Some(Came::Ready(Err(why)));
        }
        let place = self.squads.iter().position(|squad| squad.mark == mark)?;
        let mut squad = self.squads.remove(place);
        self.requests.forget_squad(mark);
        self.dismisses(&mut squad);
        (squad.work, squad.before) = (Work::default(), None);
        self.squads.insert(place, squad);
        self.makes_copies(agents, mark);
        None
    }

    /// The masks for what goes to whoever the work comes back to: each session numbers what it hides itself, and what
    /// another's stands for would be another value there. The lead's, where nobody has that place now.
    fn masks_of_hands(&mut self, agents: &Agents, mark: u64) -> Option<glut::masks::Masks> {
        let squad = self.squad(mark)?;
        let first = match squad.seat(Part::Builder(0)).map(|seat| seat.place) {
            Some(Place::Here(id)) => at(agents, id),
            _ => None,
        };
        let whose = first.or_else(|| at(agents, squad.lead))?;
        agents[whose].parts().config.masks.clone()
    }

    /// Asks `part` for `text`: at once, or as soon as somebody has its place.
    fn asks(&mut self, agents: &mut Agents, mark: u64, part: Part, text: String) -> Option<Came> {
        // The owner's yes, or what lies there by now, may have changed what it may do.
        self.fits_seat(agents, mark, part);
        let squad = self.squad(mark)?;
        let (lead, station) = (squad.lead, squad.line.station());
        // Who is yet to come knows nothing of what was asked before.
        let whole = squad.line.asked(part).map(str::to_owned);
        let seat = squad.seat(part)?;
        let id = match seat.place {
            Place::Here(id) => id,
            place => {
                seat.due = Some(whole.unwrap_or(text));
                if place == Place::Empty {
                    self.queues(agents, mark, part);
                }
                return None;
            }
        };
        if squad.pot.is_spent() {
            return Some(Came::Silent(part, tr!(ended_budget).to_owned()));
        }
        let role = role_of(part, station);
        let role = role.and_then(|name| {
            let lead = at(agents, lead)?;
            agents[lead].parts().config.agents.get(name).cloned()
        });
        let silent = |why: String| Some(Came::Silent(part, why));
        let Some(here) = at(agents, id) else {
            return silent(tr!(squad_gone_member, name = part.shown()));
        };
        let member = &mut *agents[here];
        match roles::play_as(member.parts(), role.as_ref()) {
            Ok(name) => member.plays(name),
            Err(why) => return silent(why),
        }
        let token = self.requests.number();
        let message = tell::asked_in_team(&text, token);
        let (label, shown, sender) = (member.label(), member.shown(), member.sender());
        let delivered = match deliver_model(member, message, true, sender, Why::Open) {
            Ok(delivered) => delivered,
            Err(why) => return silent(why),
        };
        let first = text.lines().next().unwrap_or_default();
        self.note("glut", &label, NoteKind::Request(token), first);
        let back = Back::Squad { squad: mark, part };
        self.requests.owe(token, id, label, shown, back);
        self.squad(mark)?.seat(part)?.asked = Some(token);
        if delivered == Delivered::OnEnter {
            // The team stands still until then, and only the member's own session shows why.
            let said = tr!(squad_held_there, name = part.shown());
            says(agents, lead, said, Tone::Heed);
        }
        None
    }

    /// A member's turn that Glut asked for ended: what it said last is its answer.
    pub(super) fn squad_answered(
        &mut self,
        agents: &mut Agents,
        owed: &Owed,
        outcome: &RunOutcome,
    ) {
        let Back::Squad { squad: mark, part } = owed.back else {
            return;
        };
        let at_a_limit = matches!(
            outcome.reason,
            FinishReason::Timeout | FinishReason::MaxTurns
        );
        if at_a_limit && self.may_go_on(mark, part, owed.token) {
            if let Some(came) = self.asks(agents, mark, part, squad::words::go_on()) {
                self.squad_hears(agents, owed, came);
                return;
            }
            // That turn is still ending: what waits behind one that did not finish would be declined.
            let asked = self.squad(mark).and_then(|squad| squad.seat(part)?.asked);
            if let (Some(token), Some(here)) = (asked, at(agents, owed.pane)) {
                agents[here].mail_mut().follows_anyhow(token);
            }
            return;
        }
        let reply = outcome.answer.as_deref().map(str::trim);
        let came = match (outcome.reason, reply) {
            (FinishReason::Answered, Some(reply)) if !reply.is_empty() => {
                Came::Answer(part, reply.to_owned())
            }
            (reason, _) => Came::Silent(part, session::reason(reason).to_owned()),
        };
        if let Came::Answer(_, said) = &came {
            self.note(&owed.label, "glut", NoteKind::Answer(owed.token), said);
        }
        self.squad_hears(agents, owed, came);
    }

    /// Whether `part`, asked by `token`, goes on by itself once more; it is counted.
    fn may_go_on(&mut self, mark: u64, part: Part, token: u32) -> bool {
        // The owner may have had the work brought over meanwhile, without what this one still does.
        let squad = self.squad(mark).filter(|squad| squad.line.awaits(part));
        let seat = squad.and_then(|squad| squad.seat(part));
        let Some(seat) = seat.filter(|seat| seat.asked == Some(token)) else {
            return false;
        };
        let more = seat.went_on < MOST_GOING_ON;
        seat.went_on += u8::from(more);
        more
    }

    /// No answer will come of what a member was asked: `why`, for the owner.
    pub(super) fn squad_unanswered(&mut self, agents: &mut Agents, owed: &Owed, why: &str) {
        if let Back::Squad { part, .. } = owed.back {
            self.squad_hears(agents, owed, Came::Silent(part, why.to_owned()));
        }
    }

    fn squad_hears(&mut self, agents: &mut Agents, owed: &Owed, came: Came) {
        let Back::Squad { squad: mark, part } = owed.back else {
            return;
        };
        let seat = self.squad(mark).and_then(|squad| squad.seat(part));
        // One asked something else since answers that alone.
        if let Some(seat) = seat.filter(|seat| seat.asked == Some(owed.token)) {
            (seat.asked, seat.went_on) = (None, 0);
            self.squad_goes(agents, mark, came);
        }
    }

    /// What Glut did beside the surface for the team `mark` is done. What is left for the owner now comes back.
    pub(super) fn squad_did(&mut self, agents: &mut Agents, mark: u64, did: Did) -> Option<Report> {
        let Some(squad) = self.squad(mark) else {
            if let Did::Copies(Ok(made)) = did {
                squad::let_go(made.copies);
            }
            return None;
        };
        let came = match did {
            Did::Copies(made) => self.copies_made(agents, mark, made),
            // Looked at for a plan that went back meanwhile.
            Did::Stands(_) if !squad.waits => None,
            Did::Stands(Ok(stands)) if stands == squad.stood => {
                squad.waits = false;
                Some(Came::Ready(Ok(())))
            }
            Did::Stands(Ok(_)) => self.renews(agents, mark),
            Did::Stands(Err(why)) => {
                squad.waits = false;
                Some(Came::Ready(Err(why)))
            }
            Did::Laid(laid) => {
                let (part, text) = squad.due.take()?;
                match laid {
                    Ok(tree) => {
                        // What is there before the reviewer writes is none of its tests.
                        if squad.line.station() == Station::Tests {
                            squad.before = Some(tree);
                        }
                        self.asks(agents, mark, part, text)
                    }
                    Err(why) => Some(Came::Silent(part, why)),
                }
            }
            Did::Kept(Ok(work)) => {
                let named = work.tests.iter().map(|test| test.path.clone()).collect();
                (squad.work, squad.before) = (work, None);
                self.fits_all(agents, mark);
                Some(Came::Kept(Ok(named)))
            }
            Did::Kept(Err(why)) => Some(Came::Kept(Err(why))),
            Did::Joined(work, went) => {
                squad.work = work;
                Some(Came::Joined(went))
            }
            Did::Checked(checks) => Some(Came::Checked(checks)),
            Did::Taken(Ok((files, took))) => {
                squad.took = Some(took);
                Some(Came::Taken(Ok(files)))
            }
            Did::Taken(Err(why)) => Some(Came::Taken(Err(why))),
            // The turn it was asked in may be over by now.
            Did::Offered(request, reply) => {
                return squad.line.is_asked().then_some(Report::Ask(request, reply));
            }
            Did::Answered(None) => Some(Came::SentBack),
            Did::Answered(Some(mode)) => {
                squad.mode = mode;
                self.squad_goes(agents, mark, Came::Approved);
                self.fits_all(agents, mark);
                None
            }
        };
        if let Some(came) = came {
            self.squad_goes(agents, mark, came);
        }
        None
    }

    fn copies_made(
        &mut self,
        agents: &mut Agents,
        mark: u64,
        made: Result<Made, String>,
    ) -> Option<Came> {
        let squad = self.squad(mark)?;
        squad.makes = false;
        let waits = std::mem::take(&mut squad.waits);
        let lead = squad.lead;
        match made {
            Ok(made) => {
                let starts = made.copies.iter().map(|own| own.copy.start.clone());
                let mut starts: VecDeque<String> = starts.collect();
                squad.work = Work {
                    tree: starts.pop_front().unwrap_or_default(),
                    bases: starts.into(),
                    tests: Vec::new(),
                };
                squad.stood = made.stood;
                squad.copies = made.copies;
                if !made.left_out.is_empty() {
                    let said = tr!(squad_left_out, files = made.left_out.join(", "));
                    says(agents, lead, said, Tone::Quiet);
                }
                self.seats_all(agents, mark);
                waits.then_some(Came::Ready(Ok(())))
            }
            Err(why) if waits => Some(Came::Ready(Err(why))),
            Err(why) => {
                self.ends_squad(agents, lead);
                let said = tr!(squad_not_started, reason = why);
                says(agents, lead, said, Tone::Fault);
                None
            }
        }
    }

    /// The question `request` of session `id`: about a guided team's plan it is held until the critic has seen it.
    /// What is left for the owner now comes back.
    pub(super) fn squad_asked(
        &mut self,
        agents: &mut Agents,
        id: u64,
        request: AskRequest,
        reply: oneshot::Sender<Answer>,
    ) -> Option<Report> {
        let plan = at(agents, id)
            .filter(|_| request.tool == EXIT_PLAN && request.from.is_none())
            .and_then(|at| agents[at].parts().tools.gate()?.asked_plan());
        let squad = self.led_by(id).filter(|squad| squad.is_guided());
        let (Some(plan), Some(squad)) = (plan, squad) else {
            return Some(Report::Ask(request, reply));
        };
        let mark = squad.mark;
        if squad.line.is_under_way() {
            if let Some(at) = at(agents, id) {
                let note = squad::words::still_at_work();
                agents[at].parts().glut_notes.send(note);
            }
            let _ = reply.send(Answer::Deny);
            return None;
        }
        // An earlier question went with its turn.
        if squad.line.is_asking() {
            squad.held = None;
            self.squad_goes(agents, mark, Came::SentBack);
        }
        self.squad(mark)?.held = Some(Held { request, reply });
        self.squad_goes(agents, mark, Came::Plan(Box::new(plan)));
        None
    }

    /// Who left meanwhile: a team whose lead is gone ends, a place whose member is gone is empty, and a question whose
    /// turn is over asks nothing.
    pub(super) fn settles_squads(&mut self, agents: &mut Agents) {
        let gone: Vec<u64> = self
            .squads
            .iter()
            .filter(|squad| at(agents, squad.lead).is_none())
            .map(|squad| squad.lead)
            .collect();
        for lead in gone {
            self.ends_squad(agents, lead);
        }
        let mut sent_back = Vec::new();
        for squad in &mut self.squads {
            for seat in &mut squad.seats {
                if let Place::Here(id) = seat.place
                    && at(agents, id).is_none()
                {
                    seat.place = Place::Empty;
                }
            }
            if squad
                .held
                .as_ref()
                .is_some_and(|held| held.reply.is_closed())
            {
                squad.held = None;
                sent_back.push(squad.mark);
            }
        }
        for mark in sent_back {
            self.squad_goes(agents, mark, Came::SentBack);
        }
    }
}

/// The role `part` plays at `station`; a builder is an all-rounder.
fn role_of(part: Part, station: Station) -> Option<&'static str> {
    match (part, station) {
        (Part::Lead | Part::Builder(_), _) => None,
        (Part::Reviewer, Station::Tests) => Some("tester"),
        (Part::Reviewer, _) => Some("reviewer"),
        (Part::Critic, _) => Some("critic"),
    }
}

fn says(agents: &mut Agents, lead: u64, said: String, tone: Tone) {
    if let Some(at) = at(agents, lead) {
        agents[at].says(said, tone);
    }
}

/// The lead's question goes to the owner with what the critic said, and their answer back to the lead's turn; the
/// line hears it too.
fn offers(
    reports: tokio::sync::mpsc::UnboundedSender<Report>,
    mark: u64,
    held: Held,
    said: Option<String>,
) {
    let Held {
        mut request,
        mut reply,
    } = held;
    request.note = said;
    let modes = request.scopes.clone();
    let (ours, answer) = oneshot::channel();
    // Past the line, which would hold a question about a plan as it came.
    let offered = Did::Offered(request, ours);
    if reports
        .send(Report::Squad(mark, Box::new(offered)))
        .is_err()
    {
        return;
    }
    tokio::spawn(async move {
        let answer = tokio::select! {
            answer = answer => answer.unwrap_or(Answer::Deny),
            // The turn went, and its question with it.
            () = reply.closed() => Answer::Deny,
        };
        let chosen = match answer {
            Answer::AllowWithin(at) => modes.get(usize::from(at)),
            Answer::Allow | Answer::AllowAlways => modes.first(),
            Answer::Deny => None,
        };
        let mode = chosen.and_then(|mode| Mode::parse(mode));
        let mode = mode.filter(|_| reply.send(answer).is_ok());
        let _ = reports.send(Report::Squad(mark, Box::new(Did::Answered(mode))));
    });
}

#[cfg(test)]
mod tests;
