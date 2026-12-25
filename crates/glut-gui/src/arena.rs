//! The arena (T61) as the window holds it: several models at the same task, each in a session of its own that stands on
//! no list, and what was read of their work; the form one is begun in; the bench's task sets and results. How it runs —
//! whose turn it is, what stops and holds a model — is `glut_app::arena`'s, the same as in the terminal.

use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use glut_app::arena::{self, Arena, Contender, Copied, Row, Seat, Spent, State};
use glut_app::bench::{self, Bench, Standing};
use glut_app::budget::Budget;
use glut_app::prefs::Prefs;
use glut_app::review::{self, FileDiff};
use glut_app::text::Tone;
use glut_app::worktree::Taking;
use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::{App, Entity, Subscription, Task};
use schimmer::parts::{ChatPlace, DiffPlace, DiffRow};
use tokio::runtime::Handle;

use crate::diffs;
use crate::live::Live;
use crate::live::aside::Aside;

/// What the page shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    /// The models beside each other; where no arena stands, the form.
    #[default]
    All,
    /// One of them, by its place.
    Model(usize),
    /// The bench: its task sets and the results.
    Bench,
}

/// What the page shows of a model.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Part {
    /// What it did, as any session reads.
    #[default]
    Talk,
    /// What it changed.
    Changes,
}

/// The arena's page.
#[derive(Default)]
pub struct Arenas {
    pub fight: Option<Box<Fight>>,
    pub bench: Option<Bench>,
    pub form: Option<Form>,
    pub view: View,
    pub part: Part,
    /// An arena is being set up, by its number: git reads the repository, or makes a task's. One called off meanwhile
    /// comes to nothing.
    pub begins: Option<u64>,
    /// What was left of the budget of the session it was begun in: each of its models may spend no more.
    pub budget: Option<Budget>,
    /// What came of the last thing done, or why it was not.
    pub said: Option<Result<String, String>>,
    pub sets: Option<Rc<Sets>>,
    pub folded: Option<bool>,
    /// Looks after the arena while it runs.
    pub watch: Option<Task<()>>,
    pub works: Works,
}

/// What is done beside the window for the arena: its end waits for it.
pub struct Works {
    /// Held by each while it is under way.
    begins: mpsc::Sender<()>,
    ended: mpsc::Receiver<()>,
    under_way: Arc<()>,
    /// The copies made that the window has not heard of yet.
    copies: Vec<Making>,
}

/// One thing under way, until it is dropped.
pub struct UnderWay {
    _ends: mpsc::Sender<()>,
    _counted: Arc<()>,
}

/// A copy being made for a model.
#[derive(Clone, Default)]
pub struct Making(Arc<Mutex<Option<Copied>>>);

impl Making {
    pub fn put(&self, copied: Copied) {
        *self.held() = Some(copied);
    }

    pub fn take(&self) -> Option<Copied> {
        self.held().take()
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Option<Copied>> {
        self.0.lock().unwrap_or_else(|poison| poison.into_inner())
    }
}

impl Default for Works {
    fn default() -> Self {
        let (begins, ended) = mpsc::channel();
        Self {
            begins,
            ended,
            under_way: Arc::default(),
            copies: Vec::new(),
        }
    }
}

impl Works {
    pub fn begins(&self) -> UnderWay {
        UnderWay {
            _ends: self.begins.clone(),
            _counted: Arc::clone(&self.under_way),
        }
    }

    /// Where a copy about to be made is kept until the window takes it.
    pub fn keeps(&mut self) -> Making {
        self.copies
            .retain(|making| Arc::strong_count(&making.0) > 1);
        let making = Making::default();
        self.copies.push(making.clone());
        making
    }

    /// Whether anything is under way, or stands that the window has not taken.
    pub fn under_way(&self) -> bool {
        Arc::strong_count(&self.under_way) > 1
            || self.copies.iter().any(|making| making.held().is_some())
    }

    /// Waits until all of it is done, `most` at the longest; the copies nobody took. Blocks.
    pub fn ends(self, most: Duration) -> Vec<Copied> {
        drop(self.begins);
        // Nothing is ever sent: it ends when the last one lets go.
        let _ = self.ended.recv_timeout(most);
        self.copies.iter().filter_map(Making::take).collect()
    }
}

impl Arenas {
    /// Whether models work, or are about to: leaving now would lose what they do.
    pub fn runs(&self) -> bool {
        self.begins.is_some() || self.fight.is_some()
    }

    /// Whether words of the owner's stand in it unsent.
    pub fn holds_words(&self, cx: &App) -> bool {
        let written = |field: &Entity<TextareaState>| !field.read(cx).value().trim().is_empty();
        let more = self.fight.as_ref().and_then(|fight| fight.more.as_ref());
        self.form.as_ref().is_some_and(|form| written(&form.task)) || more.is_some_and(written)
    }
}

/// The form an arena is begun in; the bench runs on its models too.
pub struct Form {
    pub models: Vec<Contender>,
    pub task: Entity<TextareaState>,
    pub blind: bool,
    /// How often a set's tasks run each.
    pub times: usize,
    /// What is still missing, once the owner tried to begin.
    pub fault: Option<Lacks>,
    pub _written: Subscription,
}

/// What an arena cannot begin without.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lacks {
    Models,
    Task,
}

impl Form {
    /// The models the last arena ran on, as far as they are there still; else the one in use, `now`.
    pub fn models_of(home: &Path, now: Option<(&str, &str)>) -> Vec<Contender> {
        let listed = arena::listed(home);
        let kept = Prefs::load(home).arena;
        let known = kept
            .iter()
            .filter_map(|name| arena::resolve(&listed, name).ok());
        let mut models: Vec<Contender> = known.take(arena::MOST).collect();
        if models.is_empty()
            && let Some((provider, model)) = now
        {
            models.extend(contender(&listed, provider, model));
        }
        models
    }
}

/// `model` of `provider` as it takes part.
pub fn contender(listed: &[arena::Listed], provider: &str, model: &str) -> Option<Contender> {
    let listed = listed.iter().find(|listed| listed.provider == provider)?;
    Some(Contender {
        provider: provider.to_owned(),
        model: model.to_owned(),
        local: listed.local,
    })
}

/// An arena under way, or over and waiting for the owner's pick.
pub struct Fight {
    pub arena: Arena,
    /// The sessions of its models, each found by its mark.
    pub seats: Vec<Contending>,
    pub doing: Option<Doing>,
    pub rows: Vec<Row>,
    pub changes: Vec<Result<Changes, String>>,
    /// Where the owner stands in each model's session, and in its changes.
    pub places: Vec<(ChatPlace, DiffPlace)>,
    /// The follow-up being written, and the check's command.
    pub more: Option<Entity<TextareaState>>,
    pub check: Option<Entity<InputState>>,
    /// A sandbox holds commands here.
    pub sandboxed: bool,
    pub comment: Option<Comment>,
}

/// What a model says of the solutions, once the owner took one.
pub struct Comment {
    pub answer: Aside,
    /// The mark of the session whose model speaks: it pays.
    pub pays: u64,
    pub _carry: Option<Task<()>>,
}

/// The session of one of its models, and the task that carries its reports.
pub struct Contending {
    pub live: Box<Live>,
    pub carry: Option<Task<()>>,
}

/// What is under way beside the window for an arena, one thing at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doing {
    /// The copy and the session of the model at this place.
    Making(usize),
    /// What the models changed is read, or the folders for a task's checks are made.
    Reading,
    /// What would be taken is read, or it is written.
    Taking,
}

/// What a model changed.
pub struct Changes {
    pub files: usize,
    pub rows: Arc<[DiffRow]>,
}

impl Changes {
    /// Of a diff git wrote.
    pub fn of(diff: &str) -> Self {
        let files: Vec<FileDiff> = review::parse(diff);
        Self {
            files: files.len(),
            rows: diffs::whole(&files),
        }
    }
}

/// What the owner is asked to take: the changes of the model at `at`, called `name`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    pub at: usize,
    pub name: String,
    pub taking: Taking,
}

impl Fight {
    pub fn new(arena: Arena, sandboxed: bool) -> Self {
        let places = arena.members.iter().map(|_| Default::default()).collect();
        Self {
            arena,
            seats: Vec::new(),
            doing: None,
            rows: Vec::new(),
            changes: Vec::new(),
            places,
            more: None,
            check: None,
            sandboxed,
            comment: None,
        }
    }

    /// The session of the model at `at`, once it stands.
    pub fn live(&self, at: usize) -> Option<&Live> {
        let id = self.arena.members.get(at)?.pane?;
        let seats = self.seats.iter().map(|seat| &*seat.live);
        seats.into_iter().find(|live| live.seat.id == id)
    }

    pub fn live_mut(&mut self, at: usize) -> Option<&mut Live> {
        let id = self.arena.members.get(at)?.pane?;
        let mut seats = self.seats.iter_mut().map(|seat| &mut *seat.live);
        seats.find(|live| live.seat.id == id)
    }

    /// The place of the model whose session has the mark `id`.
    pub fn place_of(&self, id: u64) -> Option<usize> {
        let mut members = self.arena.members.iter();
        members.position(|member| member.pane == Some(id))
    }

    /// Whether something runs in the copy of the model at `at`: its turn, or one still ending.
    pub fn writes(&self, at: usize) -> bool {
        self.live(at).is_some_and(Live::busy)
    }

    /// What each session spent, in the models' order.
    pub fn spent(&self) -> Vec<Spent> {
        let members = 0..self.arena.members.len();
        members
            .map(|at| self.live(at).map(spent).unwrap_or_default())
            .collect()
    }

    /// The next steps of the arena, its sessions told on `runtime`.
    pub fn step(&mut self, runtime: &Handle) -> arena::Step {
        let mut seats: Vec<Sits> = self
            .seats
            .iter_mut()
            .map(|seat| Sits {
                live: &mut seat.live,
                runtime,
            })
            .collect();
        let mut held: Vec<&mut dyn Seat> = Vec::new();
        for seat in &mut seats {
            held.push(seat);
        }
        self.arena.step(&mut held)
    }

    /// How many of its models are over.
    pub fn done(&self) -> usize {
        let members = self.arena.members.iter();
        members.filter(|member| member.state.over()).count()
    }

    /// Whether a model works, or something is still read or checked: the page moves by itself.
    pub fn moves(&self) -> bool {
        self.doing.is_some()
            || !self.arena.compared
            || self.arena.checks.contains(&arena::Check::Running)
    }

    /// Whether the model at `at` answered, and nothing was taken yet.
    pub fn may_be_taken(&self, at: usize) -> bool {
        let answered = State::Done(glut::FinishReason::Answered);
        let changed = matches!(self.changes.get(at), Some(Ok(changes)) if changes.files > 0);
        self.arena.taken.is_none() && self.arena.members[at].state == answered && changed
    }
}

/// What `live` spent since it began.
fn spent(live: &Live) -> Spent {
    let turns = &live.meter.turns;
    Spent {
        cost: live.kept.cost,
        tokens: live.usage.input_tokens + live.usage.output_tokens,
        calls: turns.iter().map(|turn| turn.calls).sum(),
        tools: turns.iter().map(|turn| turn.tools).sum(),
    }
}

/// A session as the arena drives it.
struct Sits<'a> {
    live: &'a mut Live,
    runtime: &'a Handle,
}

impl Seat for Sits<'_> {
    fn id(&self) -> u64 {
        self.live.seat.id
    }

    fn working(&self) -> bool {
        self.live.busy()
    }

    fn takes_now(&self) -> bool {
        !self.live.busy()
    }

    fn give(&mut self, prompt: String) {
        self.live.go(self.runtime, &prompt, Vec::new(), None);
    }

    fn stop(&mut self, why: &str) {
        self.live.talk.say(why.to_owned(), Tone::Heed);
        self.live.stop_all();
    }

    fn spent(&self) -> Spent {
        spent(self.live)
    }
}

/// The bench's task sets — each by its name, with its tasks or what is wrong with it — and how the models stand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sets {
    pub sets: Vec<(String, Result<Vec<String>, String>)>,
    /// Where a set is put.
    pub root: String,
    pub standings: Vec<Standing>,
}

impl Sets {
    pub fn read(home: &Path) -> Self {
        let root = bench::root(home);
        let sets = bench::sets(&root).into_iter().map(|set| {
            let tasks = bench::tasks(&root, &set);
            let names = tasks.map(|tasks| tasks.into_iter().map(|task| task.name).collect());
            (set, names)
        });
        Self {
            sets: sets.collect(),
            standings: bench::standings(&bench::results(home)),
            root: glut_app::projects::shown_path(&root.join("sets"), home),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_waits_for_what_is_under_way_and_no_longer() {
        let works = Works::default();
        assert!(!works.under_way());
        let one = works.begins();
        assert!(works.under_way());
        let other = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            drop(one);
        });
        let began = std::time::Instant::now();
        assert!(works.ends(Duration::from_secs(20)).is_empty());
        let waited = began.elapsed();
        assert!(waited >= Duration::from_millis(40) && waited < Duration::from_secs(10));
        other.join().expect("it ends");

        let works = Works::default();
        let _never = works.begins();
        works.ends(Duration::from_millis(10));
    }
}
