//! The other Glut windows of the machine (T83): what this one's agents write to them, what they write to this one's,
//! and what each says of itself.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use glut::paths::Real as _;
use glut::permissions::{Mode, printable};
use glut::team::{Note, NoteKind, Profile, State};
use tokio::sync::{mpsc, oneshot};

use super::{
    Agent, Agents, MOST_CHAIN, Silence, Team, at, beyond, deliver_answer, deliver_model, resolve,
    sent_request, who_line,
};
use crate::host::Signal;
use crate::mail::{Delivered, MOST_HELD, Why};
use crate::requests::Back;
use crate::session::{Report, mode_label_of};
use crate::sessions::{self, Ask, By, Card, Incoming, Letter, Place, Reply, Rights, Seat};
use crate::tell::{self, Beyond, MOST_BYTES, Mark, Sender};
use crate::text;

/// The most askers waiting to hear that a turn ended (Q8).
const MOST_NOTIFY: usize = 16;
/// The most of a sender's address, and of what a seat says of itself, that is shown.
const MOST_FROM: usize = 60;
const MOST_SAID: usize = 80;

impl Team {
    /// Whether `word`, naming no agent here, is meant for another window: one seen, or an address of a window's form
    /// (`name-xy`, `name/2`) — a window started since the last look is reached too, and one that is none says so.
    pub fn reaches_window(&self, word: &str) -> bool {
        self.link.as_ref().is_some_and(|link| {
            link.names_other(word)
                || (sessions::check_address(word).is_ok()
                    && (word.contains('/') || word.contains('-')))
        })
    }

    /// Whether `word` is another window's name, or an agent of one, as last seen.
    pub fn names_window(&self, word: &str) -> bool {
        self.link
            .as_ref()
            .is_some_and(|link| link.names_other(word))
    }

    /// How another window reaches the agent at `at`: this window's name for its main one, else that and its number, or
    /// its name in the background.
    pub fn address(&self, agents: &Agents, at: usize) -> String {
        let window = self
            .link
            .as_ref()
            .map_or_else(String::new, |link| link.name());
        let agent = &agents[at];
        match agent.name() {
            Some(name) if agent.in_background() => format!("{window}/{name}"),
            _ if at == 0 && self.main => window,
            _ => format!("{window}/{}", agent.number()),
        }
    }

    /// A letter of the agent at `from`, its text still to come.
    pub(super) fn letter(&self, agents: &Agents, from: usize, by: By) -> Letter {
        let agent = &agents[from];
        Letter {
            from: self.address(agents, from),
            by,
            mode: agent.mode().name().to_owned(),
            chain: self.chain,
            rights: Some(Rights {
                sender: agent.sender(),
                folder: agent.cwd().to_path_buf(),
            }),
            ..Letter::default()
        }
    }

    /// The model of the agent at `source` writes to another window: counted with its messages to the agents here, sent
    /// beside the surface, its answer to the model once the other window gave it.
    #[allow(clippy::too_many_arguments)] // What a `tell` call holds, handed on.
    pub(super) fn tell_window(
        &mut self,
        agents: &mut Agents,
        source: usize,
        address: String,
        text: String,
        notify: bool,
        answer: bool,
        reply: oneshot::Sender<Result<String, String>>,
    ) {
        let Some(link) = self.link.clone() else {
            let _ = reply.send(Err("this window talks to no other".into()));
            return;
        };
        if self.is_apart(agents[source].id()) {
            let _ = reply.send(Err(super::FROM_APART.into()));
            return;
        }
        if let Err(reason) = self.counts(&mut *agents[source], "messages", answer) {
            let _ = reply.send(Err(reason));
            return;
        }
        let mut letter = Letter {
            text,
            notify,
            ..self.letter(agents, source, By::Model)
        };
        let request = answer.then(|| self.requests.number());
        let from = agents[source].label();
        let kind = request.map_or(NoteKind::Message, NoteKind::Request);
        self.note(&from, &address, kind, &letter.text);
        // A request travels by a random number: no window answers what it was not sent.
        let nonce = request.map(|request| {
            self.requests
                .asked(request, agents[source].id(), address.clone())
        });
        letter.request = nonce;
        let (late, failed) = (self.late.0.clone(), self.requests.failed());
        tokio::spawn(async move {
            let said = link.send(&address, letter).await;
            if let Err(reason) = &said {
                if let Some(nonce) = nonce {
                    let _ = failed.send(nonce);
                }
                let kind = NoteKind::Unanswered(request.unwrap_or(0));
                let said = format!("did not get there: {reason}");
                let _ = late.send(Note::now(&from, &address, kind, &said));
            }
            let _ = reply.send(match request {
                Some(request) => said.map(|said| sent_request(request, &said)),
                None => said,
            });
        });
    }

    /// The owner's own words to another window: they go in at once there; what became of them is said in the
    /// conversation of the agent at `from`.
    pub fn send_window(&self, agents: &Agents, from: usize, address: String, text: String) {
        let Some(link) = self.link.clone() else {
            return;
        };
        let letter = Letter {
            text,
            rights: None,
            chain: 0,
            ..self.letter(agents, from, By::Owner)
        };
        let reports = agents[from].reports();
        tokio::spawn(async move {
            let said = match link.send(&address, letter).await {
                Ok(how) => tr!(sent_window, address = address, how = how),
                Err(reason) => tr!(sent_window_failed, address = address, reason = reason),
            };
            let _ = reports.send(Report::Host(Signal::Note(said)));
        });
    }

    /// An answer to `address`, beside the surface; one that does not get there is said through `reports` — the asker's
    /// window ended or refused it.
    pub(super) fn send_answer(
        &self,
        reports: mpsc::UnboundedSender<Report>,
        address: String,
        letter: Letter,
    ) {
        let Some(link) = self.link.clone() else {
            return;
        };
        tokio::spawn(async move {
            if let Err(reason) = link.send(&address, letter).await {
                let said = tr!(sent_window_failed, address = address, reason = reason);
                let _ = reports.send(Report::Host(Signal::Note(said)));
            }
        });
    }

    /// Session `id` ended a turn: whoever asked to hear of it in another window hears it now (Q8).
    pub(super) fn notify_done(&mut self, agents: &Agents, id: u64) {
        let (Some(link), Some(at)) = (self.link.clone(), at(agents, id)) else {
            return;
        };
        let (asked, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.notify_back)
            .into_iter()
            .partition(|(asked, _)| *asked == id);
        self.notify_back = rest;
        for (_, address) in asked {
            let letter = self.letter(agents, at, By::Notice);
            let letter = Letter {
                text: format!("{} ended the turn your message started.", letter.from),
                ..letter
            };
            let link = Arc::clone(&link);
            tokio::spawn(async move {
                let _ = link.send(&address, letter).await;
            });
        }
    }

    /// What another window asks: who this one is, or to take a message — the owner's in at once, a model's only from
    /// the same mode and within the chain, else held for the owner's word (Q6, Q7).
    pub fn answers(&mut self, agents: &mut Agents, incoming: Incoming) {
        let reply = match incoming.ask {
            Ask::Who => Reply {
                card: Some(self.card(agents)),
                sent: None,
            },
            Ask::Send(letter) => Reply {
                card: None,
                sent: Some(self.take_letter(agents, *letter)),
            },
        };
        let _ = incoming.reply.send(reply);
    }

    /// This window as another reads it: one that takes nothing from outside tells nothing of its agents either.
    fn card(&self, agents: &mut Agents) -> Card {
        let seats = if self.off { 0 } else { agents.len() };
        Card {
            name: self
                .link
                .as_ref()
                .map_or_else(String::new, |link| link.name()),
            off: self.off,
            seats: (0..seats)
                .map(|at| {
                    let address = self.address(agents, at);
                    seat_of(&mut *agents[at], address)
                })
                .collect(),
            places: agents
                .iter()
                .map(|agent| Place {
                    folder: agent.cwd().to_path_buf(),
                    works: super::at_work(&**agent),
                })
                .collect(),
        }
    }

    /// A message from another window, delivered to the agent it names.
    fn take_letter(&mut self, agents: &mut Agents, letter: Letter) -> Result<String, String> {
        if self.off {
            return Err("this Glut takes no messages from other windows".into());
        }
        if letter.text.trim().is_empty() || letter.text.len() > MOST_BYTES {
            return Err("an empty message, or one too long".into());
        }
        if sessions::check_address(&letter.from).is_err() {
            return Err("a sender of no Glut window's address".into());
        }
        let from = text::cut(&text::clean(&letter.from), MOST_FROM);
        if let Some(nonce) = letter.answers {
            return self.take_answer(agents, nonce, &from, &letter);
        }
        let target = if letter.to.is_empty() {
            (!agents.is_empty()).then_some(0)
        } else {
            resolve(agents, &letter.to, usize::MAX)
        }
        .ok_or_else(|| format!("there is no pane {}", text::clean(&letter.to)))?;
        if letter.by != By::Owner && self.is_apart(agents[target].id()) {
            return Err(super::TO_APART.into());
        }
        // A model's request: the turn it starts here answers its sender, by a number of this window's.
        let token = match letter.request {
            Some(_) if letter.by == By::Model => {
                self.requests.room()?;
                Some(self.requests.number())
            }
            _ => None,
        };
        let mark = token.map_or(Mark::Plain, Mark::Request);
        let message = tell::wrapped_session_marked(&from, letter.by, &letter.text, mark);
        let delivered = if letter.by == By::Owner {
            // The owner's own word in another window goes in at once (Q6).
            if agents[target].owners_waiting() >= MOST_HELD {
                return Err("messages wait there already: try again later".into());
            }
            agents[target].deliver(message)
        } else {
            let delivered = self.deliver_letter(&mut *agents[target], &letter, message)?;
            // Only a turn the message started is told of (Q8), and only a few askers are kept.
            if letter.notify
                && letter.by == By::Model
                && delivered == Delivered::Now
                && self.notify_back.len() < MOST_NOTIFY
            {
                let id = agents[target].id();
                self.notify_back.push((id, letter.from.clone()));
            }
            delivered
        };
        let label = self.address(agents, target);
        if let (Some(token), Some(nonce)) = (token, letter.request) {
            let back = Back::Window {
                address: letter.from.clone(),
                nonce,
            };
            let id = agents[target].id();
            let shown = agents[target].shown();
            self.requests.owe(token, id, label.clone(), shown, back);
        }
        if letter.by != By::Notice {
            let kind = token.map_or(NoteKind::Message, |_| NoteKind::Request(0));
            self.note(&from, &agents[target].label(), kind, &letter.text);
        }
        Ok(match delivered {
            Delivered::Now => format!("delivered: {label} starts on it now"),
            Delivered::AfterTurn => format!("delivered: {label} reads it after its current turn"),
            Delivered::WhenFree => format!("delivered: {label} reads it once it is free"),
            Delivered::OnEnter => {
                format!("waits for approval: {label} reads it once its owner says so")
            }
        })
    }

    /// An answer to a request one of the agents here sent there: to that one, whatever the letter names; one nobody
    /// here asked for is refused. Owed to an open request and taken once: outside the chain, as an answer here is.
    fn take_answer(
        &mut self,
        agents: &mut Agents,
        nonce: u64,
        from: &str,
        letter: &Letter,
    ) -> Result<String, String> {
        if letter.by == By::Owner {
            return Err("an answer comes from a model or from Glut".into());
        }
        let (id, request) = self
            .requests
            .answered(nonce)
            .ok_or_else(|| format!("no request here waits for an answer from {from}"))?;
        let mark = Mark::Answer(request);
        let message = tell::wrapped_session_marked(from, letter.by, &letter.text, mark);
        if let Some(asker) = at(agents, id) {
            let kind = if letter.by == By::Notice {
                NoteKind::Unanswered(request)
            } else {
                NoteKind::Answer(request)
            };
            self.note(from, &agents[asker].label(), kind, &letter.text);
            deliver_answer(&mut *agents[asker], message);
        }
        Ok("delivered: the answer reached its asker".into())
    }

    /// A model's letter for `target`. As `tell` between the agents of one window (Q6b): one that can do more than the
    /// sender — a looser mode, an "always" it lacked, a wider role, another folder unless it only plans — starts
    /// nothing on its word. A letter without the sender's rights is taken for one from an agent that may do nothing.
    fn deliver_letter(
        &mut self,
        target: &mut dyn Agent,
        letter: &Letter,
        message: String,
    ) -> Result<Delivered, String> {
        // The sender counted this message already (Q7): the chain is the longer of the two.
        self.chain = self.chain.max(letter.chain);
        // Read as a mode, not compared as words: another window may write one by an alias (`acceptEdits`).
        let mode = target.mode();
        let same_mode = Mode::parse(&letter.mode) == Some(mode);
        // The sender's own rights go with a message waiting for a turn's end, checked again then.
        let rights = letter.rights.as_ref();
        let sender = rights.map_or_else(Sender::nothing, |rights| rights.sender.clone());
        let same_folder = rights.is_some_and(|rights| target.cwd() == rights.folder);
        let reaches = same_folder || mode == Mode::Plan;
        let wider = match rights {
            Some(_) => beyond(&target.sender(), &sender, reaches),
            None => Some(Beyond::Unknown),
        };
        let why = if !same_mode {
            Why::Mode {
                theirs: letter.mode.clone(),
                ours: mode,
            }
        } else {
            wider.map_or(Why::Often, Why::Wider)
        };
        let may_start = same_mode && wider.is_none() && self.chain <= MOST_CHAIN;
        deliver_model(target, message, may_start, sender, why)
    }

    /// The other windows as last seen, told to every agent's `tell` and `who`; a request to one that ended is never
    /// answered, which its asker hears.
    pub(super) fn sync_windows(&mut self, agents: &mut Agents) {
        let Some(link) = self.link.clone() else {
            return;
        };
        // Who asked about a session that closed hears nothing more.
        self.notify_back.retain(|(id, _)| at(agents, *id).is_some());
        let cards = link.seen();
        self.seats = cards
            .iter()
            .filter(|card| !card.off)
            .flat_map(|card| card.seats.iter().cloned())
            .collect();
        // Nothing that changes from turn to turn: the description stays as the cache keeps it.
        let lines: Vec<String> = self
            .seats
            .iter()
            .map(|seat| {
                let role = seat.role.as_deref();
                format!(
                    "{}: {}, {}, {} mode, folder {}",
                    printable(&seat.address),
                    role.map_or("all-rounder".to_owned(), printable),
                    printable(&seat.model),
                    printable(&seat.mode),
                    printable(&seat.project)
                )
            })
            .collect();
        let team: Vec<String> = self
            .seats
            .iter()
            .zip(&lines)
            .map(|(seat, line)| {
                let (branch, doing) = (seat.branch.as_deref(), seat.doing.as_deref());
                who_line(line, branch, state_of(seat), doing)
            })
            .collect();
        let ended = link.take_ended();
        if link.looked() {
            let names: Vec<String> = cards.into_iter().map(|card| card.name).collect();
            self.note_windows(&names, &ended);
        }
        for (asker, request, address) in self.requests.left(&ended) {
            let why = Silence {
                model: format!("{address} will not answer: its Glut window ended"),
                owner: tr!(silent, name = address, why = tr!(silent_window)),
            };
            self.notice_asker(agents, asker, request, &why);
        }
        for agent in agents.iter() {
            let pane = &agent.parts().pane_link;
            pane.set_sessions(Some(link.name()), lines.clone());
            pane.set_team_elsewhere(team.clone());
        }
    }

    /// The name the owner gave this window, coming back with a kept session — tried once.
    pub fn keep_name(&mut self, kept: Option<&str>) {
        if let (Some(link), Some(kept)) = (&self.link, kept)
            && kept != link.name()
            && self.tried.as_deref() != Some(kept)
        {
            let _ = link.rename(kept);
            self.tried = Some(kept.to_owned());
        }
    }

    /// The other windows' agents as last seen, as their profiles.
    pub(super) fn elsewhere(&self) -> impl Iterator<Item = Profile> {
        self.seats.iter().map(|seat| Profile {
            address: seat.address.clone(),
            window: Some(
                seat.address
                    .split_once('/')
                    .map_or(seat.address.as_str(), |(window, _)| window)
                    .to_owned(),
            ),
            you: false,
            role: seat.role.clone(),
            model: text::cut(&seat.model, MOST_SAID),
            mode: mode_label_of(&seat.mode).to_owned(),
            folder: text::cut(&seat.project, MOST_SAID),
            branch: seat.branch.clone(),
            state: state_of(seat),
            doing: seat.doing.clone(),
        })
    }

    /// Which other windows came since the last look, and which `ended`: noted once each. Those there at the first look
    /// were there before.
    fn note_windows(&mut self, seen: &[String], ended: &[String]) {
        let Some(known) = &mut self.windows else {
            self.windows = Some(seen.to_vec());
            return;
        };
        let came: Vec<String> = seen
            .iter()
            .filter(|name| !known.contains(name))
            .cloned()
            .collect();
        known.extend(came.iter().cloned());
        let went: Vec<String> = ended
            .iter()
            .filter(|name| known.contains(name) && !seen.contains(name))
            .cloned()
            .collect();
        known.retain(|name| !went.contains(name));
        for name in came {
            self.note(&name, "", NoteKind::Arrived, "");
        }
        for name in went {
            self.note(&name, "", NoteKind::Left, "");
        }
    }

    /// The other windows' agents to write to: how each is reached, and what it says of itself.
    pub fn others(&self) -> Vec<Seat> {
        let seen = self.link.iter().flat_map(|link| link.seen());
        seen.filter(|card| !card.off)
            .flat_map(|card| card.seats)
            .collect()
    }

    /// Where the other windows' agents work, resolved, as last seen — also those of a window that takes no messages.
    pub fn places_elsewhere(&self) -> Vec<Place> {
        let real = |path: PathBuf| path.real().unwrap_or(path);
        let seen = self.link.iter().flat_map(|link| link.seen());
        seen.flat_map(|card| {
            // An older Glut's window says it of its agents alone.
            let seats = card.seats.into_iter().filter_map(|seat| {
                let folder = seat.tree?.into();
                let works = seat.works;
                Some(Place { folder, works })
            });
            card.places.into_iter().chain(seats)
        })
        .map(|place| Place {
            folder: real(place.folder),
            ..place
        })
        .collect()
    }

    /// Whether one of them works in `folder` or below it.
    pub fn elsewhere_in(&self, folder: &Path) -> bool {
        let real = folder.real();
        let folder = real.as_deref().unwrap_or(folder);
        let there = self.places_elsewhere();
        there.iter().any(|place| place.folder.starts_with(folder))
    }
}

fn state_of(seat: &Seat) -> State {
    if seat.works { State::Busy } else { State::Free }
}

/// `agent` as another window reads it.
fn seat_of(agent: &mut dyn Agent, address: String) -> Seat {
    let (branch, tree) = agent.place();
    let changed: Vec<String> = agent
        .mail()
        .files
        .lately()
        .map(|(path, _)| path.display().to_string())
        .filter(|path| path.len() <= sessions::MOST_PATH)
        .collect();
    let excess = changed.len().saturating_sub(sessions::MOST_PATHS);
    Seat {
        address,
        project: agent.cwd().display().to_string(),
        model: agent.engine().model_name().to_owned(),
        mode: agent.mode().name().to_owned(),
        role: agent.role().map(str::to_owned),
        works: super::at_work(agent),
        branch: branch.as_deref().and_then(sessions::branch_field),
        doing: agent.parts().pane_link.doing(),
        tree: tree.map(|tree| tree.display().to_string()),
        changed: changed[excess..].to_vec(),
    }
}
