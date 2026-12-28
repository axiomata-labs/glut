//! A lead and its helpers (#142, Q9–Q16) as the window that runs them keeps them: who may lead, a helper made with its
//! lead's rights and no more, its work taken from its copy. What reads and writes files — a copy made, looked over,
//! taken from — is handed out as a value to run beside the surface.

use std::path::PathBuf;
use std::sync::Arc;

use glut::agents::Agent as Role;
use glut::folders::Folder;
use glut::permissions::Mode;
use glut::team::NoteKind;

use super::{
    Agents, BACKGROUND_ASKED, MOST_CHAIN, More, Silence, Standing, Team, at, deliver_model,
};
use crate::beside;
use crate::helpers::Asked;
use crate::host::{EngineChoice, Launch, Servers};
use crate::mail::Why;
use crate::own_copy::{Copy, Look};
use crate::requests::Back;
use crate::roles;
use crate::session::{self, Parts};
use crate::squad::{self, Own, Sits};
use crate::tell::{self, Mark, WAIT_FOR_ANSWER};
use crate::worktree::{self, Tree};

/// The most helpers one window holds, whatever the owner said yes to for agents in the background.
pub(super) const MOST_HELPERS: usize = 12;

/// A helper a lead asked for, or a member of the owner's team, waiting to be made: its lead, what is asked, and the
/// request its first task is — a member has none.
#[derive(Debug, Clone)]
pub struct Queued {
    pub lead: u64,
    pub asked: Asked,
    pub request: Option<u32>,
    /// Its place in the owner's team.
    pub sits: Option<Sits>,
}

/// A helper there is: its session, its lead's, and — in a copy of its own — the tree id its work is measured from,
/// moved on at each take.
#[derive(Debug, Clone)]
pub struct Helper {
    pub id: u64,
    pub lead: u64,
    pub copy: Option<Copy>,
    /// Its place in the owner's team.
    pub sits: Option<Sits>,
}

impl Helper {
    /// The copy of a guided team it works in: what is done there is Glut's to bring over.
    fn shares(&self) -> Option<&Arc<Own>> {
        self.sits.as_ref()?.own.as_ref()
    }
}

/// What stays of a helper that ended, to be let go of ([`Leaves::go`]) once its session wrote its last.
pub enum Leaves {
    /// Its own copy.
    Copy(Tree),
    /// Its hold of a team's: the folder goes with the last who has one.
    Team(Arc<Own>),
}

impl Leaves {
    /// Blocks: git runs, and a folder is removed.
    ///
    /// # Errors
    ///
    /// The copy could not be removed.
    pub fn go(self) -> Result<(), String> {
        match self {
            Leaves::Copy(tree) => worktree::remove(&tree, true),
            Leaves::Team(own) => {
                drop(own);
                Ok(())
            }
        }
    }
}

/// A helper to be made, all read from its lead: [`Making::make`] does the slow part.
pub struct Making {
    queued: Queued,
    /// The role it plays, as its lead has it: a copy is no trusted folder, and knows none of the project's.
    role: Option<Role>,
    launch: Launch,
    folders: Vec<Folder>,
    keychain_open: bool,
    /// The lead's project, which the helper's sessions belong to.
    project: PathBuf,
    /// The lead's home and folder, for a copy.
    home: PathBuf,
    cwd: PathBuf,
}

/// A helper whose session is being built.
pub struct Building {
    pub queued: Queued,
    pub project: PathBuf,
    pub copy: Option<Copy>,
    role: Option<Role>,
    folders: Vec<Folder>,
    keychain_open: bool,
    /// What its commands may not read: its lead's repository, for a copy.
    hidden: Vec<PathBuf>,
    /// What the copy leaves out, for the lead to know.
    left_out: Vec<String>,
}

impl Making {
    /// What its lead asked for.
    pub fn queued(&self) -> &Queued {
        &self.queued
    }

    /// Its copy made, if it works in one; what its session is built from. Blocks: git runs.
    ///
    /// # Errors
    ///
    /// Why it could not be made: nothing of it is left.
    pub fn make(mut self) -> Result<(Launch, Building), (Box<Queued>, String)> {
        if self.queued.asked.role.is_some() && self.role.is_none() {
            let reason = "its lead knows the role it was to play no more".to_owned();
            return Err((Box::new(self.queued), reason));
        }
        // A guided team's copies are there already.
        let shared = self.queued.sits.as_ref().and_then(|sits| sits.own.clone());
        if let Some(own) = &shared {
            self.launch.cwd.clone_from(&own.cwd);
        }
        let made = if self.queued.asked.copy {
            let branch = format!("glut/helper-{}", self.queued.asked.name);
            Copy::make(&self.home, &self.cwd, &branch).map(Some)
        } else {
            Ok(None)
        };
        let (copy, hidden, left_out) = match made {
            Ok(Some(made)) => (Some(made.copy), made.hidden, made.left_out),
            Ok(None) => {
                let hidden = shared.map_or(Vec::new(), |own| own.hidden.clone());
                (None, hidden, Vec::new())
            }
            Err(reason) => return Err((Box::new(self.queued), reason)),
        };
        if let Some(copy) = &copy {
            self.launch.cwd.clone_from(&copy.tree.place);
        }
        let building = Building {
            queued: self.queued,
            project: self.project,
            copy,
            role: self.role,
            folders: self.folders,
            keychain_open: self.keychain_open,
            hidden,
            left_out,
        };
        Ok((self.launch, building))
    }
}

impl Building {
    /// The helper's session gets what its lead has, and no more: its role, the Keychain as it is there, the folders
    /// beside the working one; a copy's commands never read the lead's repository. The name of the role it plays.
    ///
    /// # Errors
    ///
    /// The role that narrows it cannot: it must not start.
    pub fn fits(&self, parts: &Parts) -> Result<Option<String>, String> {
        let plays = roles::play_as(parts, self.role.as_ref())?;
        parts.tools.keychain().set_session_open(self.keychain_open);
        if !self.hidden.is_empty() {
            parts.tools.hide(self.hidden.clone());
        }
        for folder in &self.folders {
            let _ = parts.tools.folders().add(folder.clone());
        }
        Ok(plays)
    }

    /// The helper does not come after all: its copy goes.
    pub fn drop_copy(&mut self) {
        if let Some(copy) = self.copy.take() {
            let _ = worktree::remove(&copy.tree, true);
        }
        let shared = self.queued.sits.as_mut().and_then(|sits| sits.own.take());
        squad::let_go(shared.into_iter().collect());
    }

    /// The working tree it works in, where that is a copy.
    pub fn tree(&self) -> Option<&Tree> {
        let shared = self.queued.sits.as_ref().and_then(|sits| sits.own.as_ref());
        let own = self.copy.as_ref().or(shared.map(|own| &own.copy));
        own.map(|copy| &copy.tree)
    }
}

/// Whose work is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Whose {
    /// A helper's, by its session.
    Helper(u64),
    /// One of the lead's own subagents', by its number (#135): it works no further, so its copy goes with the take.
    Subagent(u64),
}

/// A helper's work, or a subagent's, to be taken past the gate's judgement of every file, beside the surface.
pub struct Take {
    lead: u64,
    whose: Whose,
    name: String,
    close: bool,
    /// Its copy, and the tree id the gate was shown.
    from: Option<(Copy, String)>,
}

/// What became of it.
pub struct Taken {
    lead: u64,
    whose: Whose,
    name: String,
    close: bool,
    /// The tree id its work is measured from now on.
    start: Option<String>,
    took: bool,
    /// It changed more since.
    more: bool,
    said: String,
}

impl Take {
    /// The work into the lead's folder, uncommitted, as an arena's winner is taken: the bytes checked are the
    /// bytes applied; a conflict or a moved base takes nothing. Blocks: git runs.
    ///
    /// # Errors
    ///
    /// Why nothing was taken.
    pub fn run(self) -> Result<Taken, String> {
        let Take {
            lead,
            whose,
            name,
            close,
            from,
        } = self;
        let mut taken = Taken {
            lead,
            whose,
            close,
            start: None,
            took: false,
            more: false,
            said: format!("{name} works in your folder: its changes are there already"),
            name,
        };
        let Some((copy, now)) = from else {
            return Ok(taken);
        };
        if now == copy.start {
            taken.said = format!("{} changed nothing since the last take", taken.name);
        } else {
            let taking = worktree::apply(&copy.tree, &copy.start, &now, &copy.head);
            let taking = taking.map_err(|reason| match whose {
                Whose::Helper(_) => reason,
                Whose::Subagent(_) => format!(
                    "{reason} — {} works no further: send a subagent anew from the files as they are now, or make \
                     its changes yourself",
                    taken.name
                ),
            })?;
            taken.took = true;
            taken.said = format!(
                "took {} changed file(s) of {} into your folder, not committed — look at them with `git diff`",
                taking.files.len(),
                taken.name
            );
            if !taking.left_out.is_empty() {
                taken.said.push_str(&format!(
                    "; left in its copy, as a build's leftovers your repository keeps none of: {}",
                    taking.left_out_line()
                ));
            }
        }
        taken.more = close && worktree::snapshot(&copy.tree).ok().as_deref() != Some(now.as_str());
        taken.start = Some(now);
        Ok(taken)
    }
}

impl Team {
    /// Whether session `id` is a helper.
    pub fn is_helper(&self, id: u64) -> bool {
        self.helpers.iter().any(|helper| helper.id == id)
    }

    /// The helper of session `id`.
    pub fn helper(&self, id: u64) -> Option<&Helper> {
        self.helpers.iter().find(|helper| helper.id == id)
    }

    /// Whether session `id` is a helper in a copy of its own. No other session is begun there: it would be free of what
    /// closes the copy, and the copy goes with its helper.
    pub fn in_copy(&self, id: u64) -> bool {
        let helper = self.helper(id);
        helper.is_some_and(|helper| helper.copy.is_some() || helper.shares().is_some())
    }

    /// The sessions of the helpers `lead` has.
    pub fn helpers_of(&self, lead: u64) -> impl Iterator<Item = &Helper> {
        self.helpers
            .iter()
            .filter(move |helper| helper.lead == lead)
    }

    /// Whether a helper works in a copy of its own: what was not taken from it goes with it.
    pub fn has_copies(&self) -> bool {
        let mut helpers = self.helpers.iter();
        helpers.any(|helper| helper.copy.is_some() || helper.shares().is_some())
    }

    /// A lead's `start_helpers` (Q2, Q14, Q16): judged here past the gate — only a session the owner started leads, not
    /// in plan mode nor in ask mode (they propose a team, the owner starts it), a helper plays its lead's role if it
    /// has one, and past the window's count of agents only with the owner's word — then queued, each with its first
    /// task as a request whose answer comes back to the lead.
    pub(super) fn ask_helpers(
        &mut self,
        agents: &mut Agents,
        lead: u64,
        mut asked: Vec<Asked>,
        standing: &Standing,
    ) -> Result<String, String> {
        let at = at(agents, lead).ok_or("this pane is closed")?;
        if self.is_helper(lead) {
            return Err("a helper starts no helpers: ask your lead with `tell`".into());
        }
        if !agents[at].parts().pane_link.may_lead() {
            return Err("this session leads no helpers here".into());
        }
        match agents[at].mode() {
            Mode::Plan => {
                return Err(
                    "in plan mode a team is proposed, not started: put it in your plan for the owner"
                        .into(),
                );
            }
            Mode::Default | Mode::DontAsk => {
                return Err(
                    "in this mode a team is proposed, not started: tell the owner which helpers you would start"
                        .into(),
                );
            }
            _ => {}
        }
        // A role narrows: a lead that plays one has helpers that play it too, never another (as a loop's agent).
        let role = agents[at].role().map(str::to_owned);
        for helper in &mut asked {
            match (&role, &helper.role) {
                (Some(ours), Some(theirs)) if ours != theirs => {
                    return Err(format!(
                        "you play the role {ours}: your helpers play it too, not {theirs}"
                    ));
                }
                (Some(ours), _) => helper.role = Some(ours.clone()),
                _ => {}
            }
        }
        let roles = &agents[at].parts().config.agents;
        for helper in &asked {
            if let Some(role) = &helper.role
                && roles.get(role).is_none()
            {
                return Err(format!(
                    "there is no role {role} — the roles: {}",
                    roles.known()
                ));
            }
            let name = helper.name.as_str();
            let taken = agents
                .iter()
                .any(|agent| agent.name() == Some(name) || agent.role() == Some(name))
                || standing.coming.contains(&name)
                || self.queue.iter().any(|queued| queued.asked.name == name);
            if taken {
                return Err(format!("an agent or a role is called {name} already"));
            }
        }
        if asked.iter().any(|helper| helper.copy) && !session::sandboxed(agents[at].parts()) {
            return Err("a helper's copy needs the sandbox, which keeps the lead's repository from it: there is none \
                        here — use place `here`"
                .into());
        }
        // However often the owner said yes to more, a lead's team stays a team.
        let coming = self.queue.len() + standing.coming.len();
        if self.helpers.len() + coming + asked.len() > MOST_HELPERS {
            return Err(format!(
                "at most {MOST_HELPERS} helpers run in one window: close some first"
            ));
        }
        let behind = agents
            .iter()
            .filter(|agent| agent.in_background() && !standing.contained.contains(&agent.id()))
            .count();
        let running = behind + coming + asked.len();
        if running > BACKGROUND_ASKED {
            let why = match standing.more {
                More::Yes => None,
                More::Asks => {
                    Some("past them the owner decides — ask them, or close a helper first")
                }
                More::Never => Some("no more than those run here — close a helper first"),
            };
            if let Some(why) = why {
                return Err(format!(
                    "{running} agents would run in the background, {BACKGROUND_ASKED} may: {why}"
                ));
            }
        }
        // Starting a team is a message between models too, and the one that ends a lead and its helpers starting each
        // other again and again: their answers are owed and never held, so the chain is kept here.
        if self.chain >= MOST_CHAIN {
            return Err(
                "the agents have written to each other often without the owner: ask the owner before starting more \
                 helpers"
                    .into(),
            );
        }
        self.requests.room_for(asked.len())?;
        self.chain += 1;
        let label = agents[at].label();
        let mut said = Vec::new();
        for helper in asked {
            let request = self.requests.number();
            let place = if helper.copy {
                "in a copy of its own"
            } else {
                "in your folder"
            };
            said.push(format!("{} (request r{request}, {place})", helper.name));
            let kind = NoteKind::Request(request);
            self.note(&label, &helper.name, kind, &helper.task);
            self.queue.push_back(Queued {
                lead,
                asked: helper,
                request: Some(request),
                sits: None,
            });
        }
        Ok(format!(
            "starting {}: each one's answer to its first task comes back to you as a message marked \
             answers=\"r<n>\"; {WAIT_FOR_ANSWER}",
            said.join(", ")
        ))
    }

    /// The next helper to make: an agent in the background with its lead's mode, "always" rules, folders and Keychain,
    /// its role narrowing them, on the model asked for, beside the window's `servers` — or in a copy of the repository
    /// of its own, which reaches nothing of the lead's.
    pub fn next_helper(&mut self, agents: &Agents, servers: &Servers) -> Option<Making> {
        let queued = self.queue.pop_front()?;
        let lead = &agents[at(agents, queued.lead)?];
        let (parts, engine) = (lead.parts(), lead.engine());
        let sits = queued.sits.as_ref();
        let copy = queued.asked.copy || sits.is_some_and(|sits| sits.own.is_some());
        let cwd = parts.config.cwd.clone();
        let mut launch = Launch::owner(
            cwd.clone(),
            Some(engine.provider.clone()),
            Some(engine.model_name().to_owned()),
        );
        // A copy of its own holds nothing of the lead's repository, and reaches none of it: no MCP server (they run
        // outside the sandbox), no folder beside it, no Keychain — nor a plugin: what it runs through Glut would run
        // on the copy's word, outside the lead's view.
        launch.servers = if copy { Servers::None } else { servers.clone() };
        launch.plugins = !copy;
        launch.gate.mode = Some(sits.map_or(lead.mode(), |sits| sits.mode));
        launch.granted = tell::granted(parts);
        if queued.asked.model.is_some() || queued.asked.provider.is_some() {
            let provider = queued.asked.provider.clone();
            launch.engine = EngineChoice::Providers {
                provider: Some(provider.unwrap_or_else(|| engine.provider.clone())),
                model: queued.asked.model.clone(),
            };
        }
        let folders = parts.tools.folders().list();
        let role = queued.asked.role.as_deref();
        let role = role.and_then(|name| parts.config.agents.get(name)).cloned();
        Some(Making {
            role,
            launch,
            folders: if copy { Vec::new() } else { folders },
            keychain_open: !copy && parts.tools.keychain().is_open(),
            project: lead.project(),
            home: parts.home.clone(),
            cwd,
            queued,
        })
    }

    /// A helper that never came: its lead hears so, as the answer to its first task.
    pub fn helper_failed(&mut self, agents: &mut Agents, queued: &Queued, reason: &str) {
        if let Some(sits) = &queued.sits {
            return self.not_seated(agents, sits, reason);
        }
        let name = &queued.asked.name;
        let why = Silence {
            model: format!("helper {name} could not start: {reason}"),
            owner: tr!(helper_not_started, name = name, reason = reason),
        };
        if let Some(request) = queued.request {
            self.notice_asker(agents, queued.lead, request, &why);
        }
    }

    /// The helper `building` stands as session `id`: its first task goes in as its lead's request, its answer owed to
    /// the lead; a member of the owner's team takes its place. `false`: the lead went meanwhile, or the place — the
    /// helper goes again, its copy with it ([`Building::drop_copy`]).
    pub fn helper_ready(&mut self, agents: &mut Agents, id: u64, mut building: Building) -> bool {
        let queued = &building.queued;
        let (Some(here), Some(lead)) = (at(agents, id), at(agents, queued.lead)) else {
            building.drop_copy();
            return false;
        };
        let name = &queued.asked.name;
        if !building.left_out.is_empty() {
            let left_out = building.left_out.join(", ");
            let note = format!("the copy of helper {name} leaves out: {left_out}");
            agents[lead].parts().glut_notes.send(note);
        }
        self.helpers.push(Helper {
            id,
            lead: queued.lead,
            copy: building.copy.clone(),
            sits: queued.sits.clone(),
        });
        if let Some(sits) = queued.sits.clone() {
            let seated = self.seated(agents, id, &sits);
            if !seated {
                self.helpers.retain(|helper| helper.id != id);
                building.drop_copy();
            }
            return seated;
        }
        let Some(request) = queued.request else {
            return true;
        };
        let mark = Mark::Request(request);
        let message = tell::wrapped_marked(agents[lead].number(), &queued.asked.task, mark);
        let sender = agents[lead].sender();
        let (label, shown) = (agents[here].label(), agents[here].shown());
        match deliver_model(&mut *agents[here], message, true, sender, Why::Open) {
            Ok(_) => {
                let back = Back::Pane {
                    id: queued.lead,
                    request,
                };
                self.requests.owe(request, id, label, shown, back);
            }
            Err(reason) => {
                let why = Silence {
                    model: format!("helper {name} could not take its task: {reason}"),
                    owner: tr!(helper_no_task, name = name, reason = reason),
                };
                self.notice_asker(agents, queued.lead, request, &why);
            }
        }
        true
    }

    /// The helper `name` of the lead of session `lead` — not one at work.
    fn helper_of(&self, agents: &Agents, lead: u64, name: &str) -> Result<&Helper, String> {
        let agent = agents.iter().find(|agent| agent.name() == Some(name));
        let agent = agent.ok_or_else(|| format!("{name} is no helper of yours"))?;
        let helper = self
            .helper(agent.id())
            .filter(|helper| helper.lead == lead)
            .ok_or_else(|| format!("{name} is no helper of yours"))?;
        if helper.shares().is_some() {
            return Err(format!(
                "{name} sits in the owner's team: Glut brings its work over once it passed"
            ));
        }
        if agent.stands().works || agent.goes_on() {
            return Err(format!(
                "{name} is still working: take its work once it has answered"
            ));
        }
        Ok(helper)
    }

    /// Whose work `name` is, of the lead of session `lead`, and the copy it is in: a helper's, or one of the lead's own
    /// subagents'.
    fn work_of(
        &self,
        agents: &Agents,
        lead: u64,
        name: &str,
    ) -> Result<(Whose, Option<Copy>), String> {
        let Some(number) = beside::numbered(name) else {
            let helper = self.helper_of(agents, lead, name)?;
            return Ok((Whose::Helper(helper.id), helper.copy.clone()));
        };
        let lead = &agents[at(agents, lead).ok_or("this pane is closed")?];
        let subagents = lead.beside().ok_or("this session has no subagents")?;
        Ok((Whose::Subagent(number), Some(subagents.work_of(number)?)))
    }

    /// What taking the work of `name`, a helper or a subagent, would bring its lead; plan mode takes none.
    ///
    /// # Errors
    ///
    /// Why nothing may be taken now.
    pub fn looks(&self, agents: &Agents, lead: u64, name: &str) -> Result<Look, String> {
        let (_, copy) = self.work_of(agents, lead, name)?;
        let lead = &agents[at(agents, lead).ok_or("this pane is closed")?];
        if lead.mode() == Mode::Plan {
            return Err(
                "plan mode changes nothing: take the work once the plan is approved".into(),
            );
        }
        Ok(Look {
            name: name.to_owned(),
            copy,
            cwd: lead.cwd().to_path_buf(),
        })
    }

    /// A lead's `take_work` (Q15) of the work of `name`: exactly the span `shown`..`now` the gate was shown; then, if
    /// asked, the helper ends (`close`).
    ///
    /// # Errors
    ///
    /// Why nothing is taken.
    pub fn takes(
        &self,
        agents: &Agents,
        lead: u64,
        name: &str,
        close: bool,
        now: Option<String>,
        shown: Option<&str>,
    ) -> Result<Take, String> {
        let (whose, copy) = self.work_of(agents, lead, name)?;
        let from = match copy {
            None => None,
            Some(copy) => {
                let now = now.ok_or("nothing was shown to take")?;
                if shown != Some(copy.start.as_str()) {
                    return Err(format!(
                        "{name}'s work was taken meanwhile: call take_work again"
                    ));
                }
                Some((copy, now))
            }
        };
        Ok(Take {
            lead,
            whose,
            name: name.to_owned(),
            // A subagent's copy goes with its work, whatever was asked.
            close: close && matches!(whose, Whose::Helper(_)),
            from,
        })
    }

    /// The work is taken, or was there already: what the lead reads of it, and the session that ends now, if it asked
    /// for that — unless it wrote more since, which would go unjudged, the owner has it on the screen, or words of
    /// theirs stand there: sent, or begun in one of `written`.
    pub fn taken(
        &mut self,
        agents: &Agents,
        taken: Taken,
        written: &[u64],
    ) -> (Result<String, String>, Option<u64>) {
        let Taken {
            lead,
            whose,
            name,
            close,
            start,
            took,
            more,
            mut said,
        } = taken;
        let id = match whose {
            Whose::Helper(id) => id,
            Whose::Subagent(number) => {
                let lead = at(agents, lead).and_then(|at| agents[at].beside());
                lead.inspect(|subagents| subagents.taken(number));
                return (Ok(format!("{said}; its copy is gone")), None);
            }
        };
        let helper = self.helpers.iter_mut().find(|helper| helper.id == id);
        if let (Some(start), Some(copy)) = (start, helper.and_then(|helper| helper.copy.as_mut())) {
            copy.start = start;
        }
        if took {
            let to = at(agents, lead).map_or_else(String::new, |at| agents[at].label());
            self.note(&name, &to, NoteKind::Message, &said);
        }
        if !close {
            return (Ok(said), None);
        }
        let sits = self.helper(id).is_some_and(|helper| helper.sits.is_some());
        let stays = |why: &str| (Err(format!("{said}; {name} stays open: {why}")), None);
        if sits {
            return stays("it sits in the owner's team");
        }
        if more {
            return stays("it changed more since — take that first");
        }
        match at(agents, id) {
            Some(at) if agents[at].on_screen() => stays("the owner has it on the screen"),
            Some(at) if agents[at].stands().works || agents[at].goes_on() => {
                stays("it works again")
            }
            Some(at) if agents[at].owners_waiting() > 0 || written.contains(&id) => {
                stays("the owner has words waiting there")
            }
            _ => {
                said.push_str(&format!("; {name} is closed"));
                (Ok(said), Some(id))
            }
        }
    }

    /// Helper `id` ended: it is nobody's any more. What it leaves comes back, to be let go of beside the surface.
    pub fn helper_ends(&mut self, id: u64) -> Option<Leaves> {
        let at = self.helpers.iter().position(|helper| helper.id == id)?;
        let helper = self.helpers.remove(at);
        let shared = helper.sits.and_then(|sits| sits.own);
        let copy = helper.copy.map(|copy| Leaves::Copy(copy.tree));
        copy.or(shared.map(Leaves::Team))
    }
}
