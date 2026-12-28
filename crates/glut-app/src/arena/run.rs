//! An arena as it runs (T61), the same for every surface: whose turn it is and what stops a model, the copy it works
//! in and what holds it there, its check, and the winner's way into the owner's folder. The surface holds the models'
//! sessions and draws them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use glut::Event;
use glut::masks::Masks;
use glut::permissions::{Gate, Mode, Nobody, RuleSet};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use super::{Arena, Check, Contender, JUDGE_SYSTEM, Row, Spent, State, check_reason, past_limit};
use crate::bench::Record;
use crate::host::{EngineChoice, Launch, Servers};
use crate::prefs::Prefs;
use crate::session::{self, Parts, Report};
use crate::shell::Ran;
use crate::text::{clean, cut};
use crate::worktree::{self, Changes, Taking, Tree};

/// How the id of a check begins: a [`Report::Shell`] that is no command of the owner's own.
pub const CHECK: &str = "arena-check-";
/// The longest a check may run: a fresh copy builds from nothing.
const CHECK_SECS: u64 = 600;
/// The most characters of a task kept with a win.
const KEPT_TASK: usize = 80;

/// A session a model of the arena works in, as its surface holds it.
pub trait Seat {
    /// Its mark, as [`super::Member::pane`] keeps it.
    fn id(&self) -> u64;
    /// A turn runs there, or still ends.
    fn working(&self) -> bool;
    /// A message given now begins a turn at once: the model's clock starts with it.
    fn takes_now(&self) -> bool;
    /// Begins a turn on `prompt`.
    fn give(&mut self, prompt: String);
    /// Calls its turn off; the owner reads there `why`.
    fn stop(&mut self, why: &str);
    /// What it spent since it began.
    fn spent(&self) -> Spent;
}

/// What the surface does after a [`Arena::step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    /// The model whose copy and session are made next, where nothing else is being made.
    pub starts: Option<usize>,
    /// Every model is over and nothing writes any more: the copies are read now, once ([`Arena::read_copies`]).
    pub over: bool,
}

/// A model's copy of the owner's folder as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copied {
    pub tree: Tree,
    /// The state it starts from (git's tree id).
    pub start: String,
    /// What was left out of it: keys, protected names.
    pub left_out: Vec<String>,
}

/// What a take did to the owner's folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Took {
    /// How many files it wrote, and how many it deleted.
    pub files: usize,
    pub deleted: usize,
    /// The run the folder was kept as before (`glut undo --run`); `None` where it is too large for that and all that
    /// goes stands in the last commit.
    pub kept: Option<String>,
}

impl Took {
    /// What the owner is told after the first sentence: what is gone, and how the folder before comes back.
    pub fn told(&self) -> String {
        let deleted = (self.deleted > 0).then(|| tr!(arena_deleted, n = self.deleted));
        let kept = self.kept.as_ref().map(|run| tr!(arena_kept, run = run));
        let told: Vec<String> = deleted.into_iter().chain(kept).collect();
        told.join(" ")
    }
}

/// Keeps the owner's folder in the snapshots of `home` before `taking` is written into it.
///
/// # Errors
///
/// It cannot be kept, or a snapshot leaves out a file that goes and stands in no commit.
pub(crate) fn keep_what_goes(
    home: &Path,
    tree: &Tree,
    taking: &Taking,
) -> Result<Option<String>, String> {
    let repo = &tree.repo;
    let own = worktree::uncommitted(repo, &taking.files)?;
    let store = home.join(".glut").join("snapshots");
    match crate::review::keep_before(&store, &repo.top) {
        Ok(run) => {
            // Asked of the snapshot itself: it leaves out more than what is large (`target/`, what is ignored).
            let held = if own.is_empty() {
                Default::default()
            } else {
                glut::snapshot::recorded(&store, &repo.top, &run)?
            };
            let left_out = own.into_iter().filter(|file| {
                let there = std::fs::symlink_metadata(repo.top.join(file)).is_ok();
                there && !held.contains(file)
            });
            let left_out: Vec<String> = left_out.collect();
            if left_out.is_empty() {
                return Ok(Some(run));
            }
            Err(tr!(arena_not_kept, files = clean(&left_out.join(", "))))
        }
        Err(_) if own.is_empty() => Ok(None),
        Err(reason) => Err(reason),
    }
}

impl Arena {
    /// An arena of `asked` on `repo`, begun from the session `home`: its `HEAD` written down, for a winner is taken
    /// only while that stands. `limits`: a bench task's time and cost, else the free arena's. `blind`: the models go by
    /// letters, in an order drawn — the one they were named in would tell them. Blocking.
    ///
    /// # Errors
    ///
    /// The repository has no commit yet, or git cannot read it.
    pub fn on(
        repo: worktree::Repo,
        asked: super::Asked,
        home: u64,
        limits: Option<(Duration, f64)>,
        blind: bool,
    ) -> Result<Self, String> {
        let head = worktree::head(&repo)?;
        let mut arena = Self::new(asked, home);
        (arena.repo, arena.head) = (Some(repo), head);
        if let Some((time, cost)) = limits {
            (arena.time_limit, arena.cost_limit) = (time, cost);
        }
        arena.blind = blind;
        if blind {
            super::shuffle(&mut arena.members);
        }
        Ok(arena)
    }

    /// The next steps: a model past a limit stopped, the task given to each whose turn it is. Every few moments.
    pub fn step(&mut self, seats: &mut [&mut dyn Seat]) -> Step {
        self.stop_past_limits(seats);
        for (at, member) in self.members.iter().enumerate() {
            // A check whose session is gone never reports.
            if self.checks[at] == Check::Running
                && !seats.iter().any(|seat| Some(seat.id()) == member.pane)
            {
                self.checks[at] = Check::None;
            }
        }
        self.give_turns(seats);
        let resting = self.members.iter().all(|member| {
            let mut seats = seats.iter();
            seats
                .find(|seat| Some(seat.id()) == member.pane)
                .is_none_or(|seat| !seat.working())
        });
        let mut members = self.members.iter();
        Step {
            starts: members.position(|member| member.state == State::Waiting),
            over: self.over() && !self.compared && resting,
        }
    }

    fn stop_past_limits(&mut self, seats: &mut [&mut dyn Seat]) {
        let limits = (self.time_limit, self.cost_limit);
        for member in &mut self.members {
            if member.state != State::Working {
                continue;
            }
            let mut found = seats.iter_mut();
            let Some(seat) = found.find(|seat| Some(seat.id()) == member.pane) else {
                member.state = State::Aborted(tr!(arena_closed).into());
                continue;
            };
            let began = member.began.unwrap_or_else(Instant::now);
            if let Some(why) = past_limit(limits.0, limits.1, began, seat.spent().cost) {
                seat.stop(&tr!(arena_stopped, why = why.clone()));
                member.took = Some(began.elapsed());
                member.state = State::Aborted(why);
            }
        }
    }

    fn give_turns(&mut self, seats: &mut [&mut dyn Seat]) {
        while let Some(due) = self.next_due() {
            let member = &mut self.members[due];
            let mut found = seats.iter_mut();
            match found.find(|seat| Some(seat.id()) == member.pane) {
                // A session busy otherwise gets it once free: its clock starts then.
                Some(seat) if !seat.takes_now() => break,
                Some(seat) => {
                    seat.give(self.prompt.clone());
                    member.state = State::Working;
                    // A later round goes on from the time the earlier ones took: the clock and its limit add up.
                    let now = Instant::now();
                    let before = member.took.unwrap_or_default();
                    member.began = Some(now.checked_sub(before).unwrap_or(now));
                }
                None => member.state = State::Aborted(tr!(arena_closed).into()),
            }
        }
    }

    /// A report of the session `id`, before its surface takes it: how a model's turn or its check ended. `masks`: that
    /// session's, for what a check printed is a model's code speaking. While the arena is blind, a provider's refusal
    /// in it names the model no more.
    pub fn hears(&mut self, id: u64, report: &mut Report, masks: Option<&Masks>) {
        let mut members = self.members.iter();
        let Some(at) = members.position(|member| member.pane == Some(id)) else {
            return;
        };
        match report {
            Report::Event(Event::Error { message }) => *message = self.unnamed(at, message),
            Report::Refused { reason, .. } => *reason = self.unnamed(at, reason),
            _ => {}
        }
        let member = &mut self.members[at];
        match &*report {
            // One a limit stopped stays aborted; its refusals count either way.
            Report::Done(outcome, _) => {
                member.refusals += outcome.refusals;
                if member.state == State::Working {
                    member.state = State::Done(outcome.reason);
                    member.took = member.began.map(|began| began.elapsed());
                }
            }
            // A turn a hook refused before it began never ends with a `Done`.
            Report::Refused { reason, .. } if member.state == State::Working => {
                member.state = State::Aborted(clean(reason));
                member.took = member.began.map(|began| began.elapsed());
            }
            // Only the check last started there: a slower earlier one ends unheard.
            Report::Shell { id: check, ran, .. } if self.check_ids[at].as_ref() == Some(check) => {
                self.check_ids[at] = None;
                self.check_said[at] = (!ran.ok).then(|| {
                    let reason = check_reason(&ran.output);
                    match masks {
                        Some(masks) => masks.mask(&reason, "arena check").text,
                        None => reason,
                    }
                });
                self.checks[at] = if ran.ok { Check::Passed } else { Check::Failed };
            }
            _ => {}
        }
    }

    /// Member `at`'s own copy of the owner's folder as it is, in `home`. Blocking: git writes it.
    ///
    /// # Errors
    ///
    /// No repository, or the copy could not be made; nothing of it is left then.
    pub fn copies(&self, home: &Path, at: usize) -> Result<Copied, String> {
        let repo = self.repo.as_ref().ok_or(tr!(arena_no_repository))?;
        let tree = worktree::clone_for_arena(home, repo, &self.branch(at))?;
        match worktree::mirror(&tree) {
            Ok(mirrored) => Ok(Copied {
                tree,
                start: mirrored.start,
                left_out: mirrored.left_out,
            }),
            Err(reason) => {
                let _ = worktree::remove(&tree, true);
                Err(reason)
            }
        }
    }

    /// Member `at` has its copy, and its session is being built.
    pub fn builds(&mut self, at: usize, copied: &Copied) {
        let member = &mut self.members[at];
        member.tree = Some(copied.tree.clone());
        member.start = Some(copied.start.clone());
        member.state = State::Building;
    }

    /// Hides the model of member `at` behind its letter while the arena is blind: no note of its session names it.
    pub fn disguises(&self, at: usize, parts: &mut Parts) -> Option<String> {
        let contender = &self.members.get(at).filter(|_| self.blind)?.contender;
        parts
            .notes
            .retain(|note| !note.contains(&contender.model) && !note.contains(&contender.provider));
        Some(self.shown_name(at))
    }

    /// Every model's copy written down as git's tree id, once: what its numbers, its diff and a take read. Blocking.
    pub fn read_copies(&mut self) {
        self.compared = true;
        for member in &mut self.members {
            if member.snapshot.is_none()
                && let Some(tree) = &member.tree
            {
                member.snapshot = worktree::snapshot(tree).ok();
            }
        }
    }

    /// Each model's numbers: what its session spent, and what its copy changed. Blocking.
    pub fn numbers(&self, spent: &[Spent]) -> Vec<Row> {
        let changes: Vec<Result<Changes, String>> = self.of_copies(worktree::changes);
        super::rows(self, spent, &changes)
    }

    /// Each model's diff, or why there is none. Blocking.
    pub fn diffs(&self) -> Vec<Result<String, String>> {
        self.of_copies(worktree::diff_text)
    }

    fn of_copies<T>(
        &self,
        read: impl Fn(&Tree, &str, &str) -> Result<T, String>,
    ) -> Vec<Result<T, String>> {
        let members = self.members.iter();
        members
            .map(
                |member| match (&member.tree, &member.start, &member.snapshot) {
                    (Some(tree), Some(start), Some(now)) => read(tree, start, now),
                    _ => Err(tr!(arena_no_tree).into()),
                },
            )
            .collect()
    }

    /// Where member `at`'s check of a bench's task runs: a folder of Glut's own in `home`, by its copy's branch.
    pub fn check_place(&self, home: &Path, at: usize) -> PathBuf {
        crate::bench::checks_dir(home).join(self.branch(at).replace('/', "-"))
    }

    /// The folder for that check, made of the task's start, what member `at` changed and the task's own check files in
    /// `folder` ([`worktree::check_copy`]); `None` where it answered nothing to check. Blocking.
    pub fn check_copy(
        &self,
        home: &Path,
        at: usize,
        folder: &Path,
    ) -> Option<Result<PathBuf, String>> {
        let member = &self.members[at];
        if member.state != State::Done(glut::FinishReason::Answered) {
            return None;
        }
        let (tree, start) = (member.tree.as_ref()?, member.start.as_ref()?);
        let (now, place) = (member.snapshot.as_ref()?, self.check_place(home, at));
        Some(worktree::check_copy(tree, start, now, folder, &place).map(|()| place))
    }

    /// Member `at`'s check runs under `id`, or could not begin.
    pub fn checks_on(&mut self, at: usize, id: Option<String>) {
        self.checks[at] = match id {
            Some(_) => Check::Running,
            None => Check::None,
        };
        self.check_ids[at] = id;
    }

    /// Member `at`'s changes cannot be checked, `why`: that counts as failed.
    pub fn check_refused(&mut self, at: usize, why: &str) {
        (self.checks[at], self.check_ids[at]) = (Check::Failed, None);
        self.check_said[at] = Some(clean(why));
    }

    /// What a bench keeps of `task` of `set`, a line for each model. A check that never ran is said so, not counted as
    /// the model's failure alone.
    pub fn records(&self, set: &str, task: &str, rows: &[Row]) -> Vec<Record> {
        let date = today();
        let members = self.members.iter().zip(rows).enumerate();
        members
            .map(|(at, (member, row))| {
                let check = self.checks[at];
                let ended = match check {
                    _ if !row.answered => Some(row.state.clone()),
                    Check::None => Some(tr!(bench_unchecked).to_owned()),
                    Check::Failed => self.check_said[at].clone(),
                    _ => None,
                };
                Record {
                    date: date.clone(),
                    set: set.to_owned(),
                    task: task.to_owned(),
                    model: member.contender.named(),
                    passed: row.answered && check == Check::Passed,
                    seconds: row.seconds,
                    dollars: row.dollars,
                    tokens: row.token_count,
                    refusals: member.refusals,
                    ended,
                    withdrawn: false,
                }
            })
            .collect()
    }

    /// What each session spent, in the members' order.
    pub fn spent(&self, seats: &[&dyn Seat]) -> Vec<Spent> {
        let of = |pane: Option<u64>| seats.iter().find(|seat| Some(seat.id()) == pane);
        let members = self.members.iter();
        members
            .map(|member| of(member.pane).map_or_else(Spent::default, |seat| seat.spent()))
            .collect()
    }

    /// Whether member `at`'s changes may go into the owner's folder now; `writes`: something still runs in its copy.
    ///
    /// # Errors
    ///
    /// Why not, in the owner's words.
    pub fn may_take(&self, at: usize, writes: bool) -> Result<(), String> {
        if !self.over() {
            return Err(tr!(arena_running).into());
        }
        if let Some(taken) = self.taken {
            return Err(tr!(arena_taken_already, n = taken + 1));
        }
        let member = self.members.get(at);
        let member = member.ok_or_else(|| tr!(arena_no_member, n = at + 1))?;
        if member.tree.is_none() || member.start.is_none() {
            return Err(tr!(arena_no_tree).into());
        }
        if writes {
            return Err(tr!(arena_still_writing, n = at + 1));
        }
        Ok(())
    }

    /// What taking member `at`'s changes would write, for the owner to see before they say yes: keep what it holds
    /// as [`Arena::offered`]. Blocking.
    ///
    /// # Errors
    ///
    /// Its patch is refused (a link, a protected name, a git folder), a name in it holds what no screen shows as
    /// written, or nothing but a build's leftovers is there to take.
    pub fn offers(&self, at: usize) -> Result<Taking, String> {
        let member = &self.members[at];
        let (Some(tree), Some(start)) = (&member.tree, &member.start) else {
            return Err(tr!(arena_no_tree).into());
        };
        let taking = worktree::taking(tree, start, member.snapshot.as_deref())?;
        if taking.unclean {
            return Err(tr!(arena_unclean, n = at + 1));
        }
        if taking.files.is_empty() {
            return Err(tr!(
                arena_only_left,
                n = at + 1,
                files = taking.left_out_line()
            ));
        }
        Ok(taking)
    }

    /// Writes member `at`'s changes into the owner's folder: only what they were shown, the yes names that list's
    /// tree. The folder as it is now is kept first in the snapshots of `home`: what goes may be the owner's own, in no
    /// commit. Blocking.
    ///
    /// # Errors
    ///
    /// Nothing was offered, the folder could not be kept, or the patch does not go in; it stays as it was then.
    pub fn takes(&self, at: usize, home: &Path) -> Result<Took, String> {
        let offered = self.offered.as_ref().filter(|(offered, _)| *offered == at);
        let (_, now) = offered.ok_or(tr!(arena_take_usage))?;
        let member = &self.members[at];
        let (Some(tree), Some(start)) = (&member.tree, &member.start) else {
            return Err(tr!(arena_no_tree).into());
        };
        let mut kept = None;
        let taking = worktree::apply_after(tree, start, now, &self.head, |taking| {
            kept = keep_what_goes(home, tree, taking)?;
            Ok(())
        })?;
        Ok(Took {
            files: taking.files.len() - taking.deleted.len(),
            deleted: taking.deleted.len(),
            kept,
        })
    }

    /// Member `at` won: kept in `home` beside the bench's results. `kept`: the run that holds the folder before.
    pub fn took(&mut self, home: &Path, at: usize, kept: Option<String>) {
        self.taken = Some(at);
        self.before = kept;
        let _ = crate::bench::keep(home, &[self.win(at)]);
    }

    /// Puts the owner's folder back to how it was before a winner's changes went in: the run it is kept as now, and
    /// what could not go back. What changed there since goes too. Blocking.
    ///
    /// # Errors
    ///
    /// Nothing was taken or kept, or the files do not go back.
    pub fn puts_back(&self, home: &Path) -> Result<(String, Vec<String>), String> {
        let (Some(run), Some(repo)) = (&self.before, &self.repo) else {
            return Err(tr!(arena_none).into());
        };
        let store = home.join(".glut").join("snapshots");
        let (_, kept, missed) = crate::rewind::restore(&store, &repo.top, run, None, None)?;
        Ok((kept, missed))
    }

    /// The winner's changes are out of the folder again: another may be taken, and the win counts no more.
    pub fn put_back(&mut self, home: &Path) {
        let Some(at) = self.taken.take() else { return };
        (self.before, self.offered) = (None, None);
        let withdrawn = Record {
            withdrawn: true,
            passed: false,
            ..self.win(at)
        };
        let _ = crate::bench::keep(home, &[withdrawn]);
    }

    fn win(&self, at: usize) -> Record {
        let member = &self.members[at];
        Record {
            date: today(),
            set: crate::bench::FREE.to_owned(),
            task: cut(&self.task, KEPT_TASK),
            model: member.contender.named(),
            passed: true,
            seconds: member.took.map(|took| took.as_secs()),
            dollars: None,
            tokens: 0,
            refusals: member.refusals,
            ended: None,
            withdrawn: false,
        }
    }

    /// Whether a follow-up may go out now, to every model that answered.
    ///
    /// # Errors
    ///
    /// Why not, in the owner's words.
    pub fn may_follow_up(&self) -> Result<(), String> {
        if self.taken.is_some() {
            return Err(tr!(arena_say_taken).into());
        }
        if !self.over() || !self.compared || self.checks.contains(&Check::Running) {
            return Err(tr!(arena_say_wait).into());
        }
        Ok(())
    }

    /// The check command kept for the arena's repository.
    pub fn check_command(&self, home: &Path) -> Option<String> {
        Prefs::load(home)
            .arena_checks
            .get(&self.repo_key()?)
            .cloned()
    }

    /// Keeps `command` as the check of the arena's repository.
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    pub fn keep_check(&self, home: &Path, command: &str) -> Result<(), String> {
        let Some(key) = self.repo_key() else {
            return Ok(());
        };
        let mut prefs = Prefs::load(home);
        prefs.arena_checks.insert(key, command.to_owned());
        prefs.save(home)
    }

    fn repo_key(&self) -> Option<String> {
        let repo = self.repo.as_ref()?;
        Some(repo.top.to_string_lossy().into_owned())
    }

    /// What a judge is asked: models wrote the diffs, so they are masked as any tool's text is, and no `[glut]` of
    /// theirs speaks as Glut (T89). Only after the owner's pick, so a comment never colours it.
    pub fn judged(
        &self,
        rows: &[Row],
        diffs: &[Result<String, String>],
        masks: Option<&Masks>,
    ) -> Vec<glut::Message> {
        let prompt = super::judge_prompt(self, rows, diffs);
        let prompt = match masks {
            Some(masks) => masks.mask(&prompt, "arena judge").text,
            None => prompt,
        };
        vec![
            glut::Message::system(JUDGE_SYSTEM),
            glut::Message::user(glut::planning::unforged(prompt)),
        ]
    }
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// `base` as a model of the arena starts: unattended, so without the owner's servers, which run outside the sandbox,
/// without their plugins (an arena compares models on Glut's own tools) and with no word to another session; in `auto`
/// only where a sandbox holds its commands, else in build, whose questions are refused.
pub fn launch(mut base: Launch, contender: &Contender, tree: &Tree, sandboxed: bool) -> Launch {
    base.servers = Servers::None;
    base.plugins = false;
    base.gate.deny.push("tell".to_owned());
    base.cwd = tree.place.clone();
    base.engine = EngineChoice::Providers {
        provider: Some(contender.provider.clone()),
        model: Some(contender.model.clone()),
    };
    base.gate.mode = Some(if sandboxed {
        Mode::Auto
    } else {
        Mode::AcceptEdits
    });
    base
}

/// Holds a model's session in its copy: nobody watches it, so the Keychain the owner keeps open for sessions stays
/// shut to it, and its gate asks no one — what it would ask is refused. Its commands write the copy alone and read
/// nothing of the owner's repository, a linked worktree's main checkout included; it hears of no other session.
///
/// # Errors
///
/// Its settings, read anew for it, run its commands outside a sandbox in `auto`: it must not start.
pub fn hold(parts: &Parts, tree: Option<&Tree>) -> Result<(), String> {
    let auto = parts
        .tools
        .gate()
        .is_some_and(|gate| gate.mode() == Mode::Auto);
    if auto && !session::sandboxed(parts) {
        return Err(tr!(arena_no_sandbox).into());
    }
    parts.tools.keychain().set_session_open(false);
    parts.pane_link.contain();
    let hidden = tree.map_or_else(Vec::new, |tree| {
        let common = &tree.repo.common;
        let main = common.parent().filter(|_| common.ends_with(".git"));
        [tree.repo.top.clone(), common.clone()]
            .into_iter()
            .chain(main.map(Path::to_path_buf))
            .collect()
    });
    parts.tools.contain(tree.map(Tree::private_home), hidden);
    Ok(())
}

/// The arena's check `command` in a model's copy, through its session's own shell tool and so in its sandbox — never
/// as the owner's `!!`, which runs outside it: what it builds and tests is a model's code. It ends as a
/// [`Report::Shell`] of `id` on `reports`, unless it is called off by its handle: all it started ends then. Inside a
/// runtime.
///
/// # Errors
///
/// No sandbox holds it.
pub fn check(
    parts: &Arc<Parts>,
    command: &str,
    id: String,
    reports: mpsc::UnboundedSender<Report>,
) -> Result<AbortHandle, String> {
    if !session::sandboxed(parts) {
        return Err(tr!(arena_no_sandbox).into());
    }
    // From the copy's top, whichever folder the model's last `cd` left the shell in — without naming its path, which
    // lies in `~/.glut` and would be asked about.
    parts.tools.back_to_top();
    let (parts, command) = (Arc::clone(parts), command.to_owned());
    let checks = tokio::spawn(async move {
        let (ok, output) = parts.tools.call("bash", &arguments(&command)).await;
        let _ = reports.send(ended(id, command, ok, output));
    });
    Ok(checks.abort_handle())
}

/// A bench task's check (T61 step 2) in `folder` — Glut's own check copy in `~/.glut`, never the copy a model left —
/// through a shell of its own rooted there: no model's command reaches the folder, nothing of the model's runs beside
/// it, and the shell with its jobs ends with the check. As [`check`] otherwise.
///
/// # Errors
///
/// No sandbox holds it.
pub fn check_in(
    parts: &Parts,
    folder: PathBuf,
    command: &str,
    id: String,
    reports: mpsc::UnboundedSender<Report>,
) -> Result<AbortHandle, String> {
    if !session::sandboxed(parts) {
        return Err(tr!(arena_no_sandbox).into());
    }
    let mut options = glut::tools::shell::ShellOptions::from_environment();
    options.sandbox = parts.config.sandbox.clone();
    let command = command.to_owned();
    let checks = tokio::spawn(async move {
        // The check runs the model's code (its tests, a build script): confined as the model was — its copy alone
        // written, a private home for its temporary files and caches, the package registries alone reached, nobody
        // asked.
        let mut toolbox = glut::Toolbox::new();
        toolbox.set_gate(Arc::new(Gate::new(
            RuleSet::default(),
            Mode::Auto,
            Arc::new(Nobody),
        )));
        options.confinement = toolbox.confinement().clone();
        toolbox.contain(Some(folder.join(".git").join("glut-home")), Vec::new());
        let (ok, output) = match glut::tools::shell::shell_tools(&folder, options) {
            Ok(tools) => {
                toolbox.extend(tools);
                toolbox.call("bash", &arguments(&command)).await
            }
            Err(err) => (false, err.to_string()),
        };
        let _ = reports.send(ended(id, command, ok, output));
    });
    Ok(checks.abort_handle())
}

fn arguments(command: &str) -> String {
    serde_json::json!({ "command": command, "timeout_secs": CHECK_SECS }).to_string()
}

fn ended(id: String, command: String, ok: bool, output: String) -> Report {
    Report::Shell {
        id,
        command,
        ran: Ran { ok, output },
        to_model: false,
    }
}

/// What follows `/arena`, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Nothing: the models are picked.
    Pick,
    Start(super::Asked),
    /// The changes of this model, counted from 0.
    Take(usize),
    End,
    /// The comparison again.
    Card,
    /// Whether the models' names stay hidden until the pick; `None` asks how it stands.
    Blind(Option<bool>),
    Say(String),
    Judge,
    /// The check command to keep, and run; `None` runs the kept one.
    Check(Option<String>),
    Results,
    Tasks,
    Bench(Benched),
}

/// `/arena tasks <set> …`, its models looked up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Benched {
    pub set: String,
    pub contenders: Vec<Contender>,
    pub times: usize,
    pub background: bool,
}

impl Command {
    /// Reads `rest`; the models it names are kept in `home` for the next time.
    ///
    /// # Errors
    ///
    /// What it lacks, or a model no list knows.
    pub fn read(rest: &str, home: &Path) -> Result<Self, String> {
        let rest = rest.trim();
        let (word, more) = rest.split_once(' ').unwrap_or((rest, ""));
        Ok(match (word, more.trim()) {
            ("", _) => Self::Pick,
            ("take", number) => match number.parse::<usize>() {
                Ok(number) if number >= 1 => Self::Take(number - 1),
                _ => return Err(tr!(arena_take_usage).into()),
            },
            ("end", "") => Self::End,
            ("card", "") => Self::Card,
            ("judge", "") => Self::Judge,
            ("blind", word) => Self::Blind(match word {
                "" => None,
                "on" => Some(true),
                "off" => Some(false),
                _ => return Err(tr!(arena_blind_usage).into()),
            }),
            ("say", "") => return Err(tr!(arena_say_usage).into()),
            ("say", text) => Self::Say(text.to_owned()),
            ("results", "") => Self::Results,
            ("tasks", "") => Self::Tasks,
            ("tasks", rest) => Self::Bench(benched(rest, home)?),
            ("check", "") => Self::Check(None),
            ("check", command) => Self::Check(Some(command.to_owned())),
            _ => {
                let asked = super::parse(&super::listed(home), rest)?;
                keep_models(home, &asked.contenders);
                Self::Start(asked)
            }
        })
    }
}

/// `/arena tasks <set>[: <model>, <model>]`: the bench on the models named, else on the last arena's.
fn benched(rest: &str, home: &Path) -> Result<Benched, String> {
    let asked = crate::bench::asked(rest)?;
    let words = if asked.named.is_empty() {
        Prefs::load(home).arena
    } else {
        asked.named
    };
    if !(super::FEWEST..=super::MOST).contains(&words.len()) {
        return Err(tr!(arena_count, fewest = super::FEWEST, most = super::MOST));
    }
    let lists = super::listed(home);
    let contenders = words
        .iter()
        .map(|word| super::resolve(&lists, word))
        .collect::<Result<Vec<_>, _>>()?;
    keep_models(home, &contenders);
    Ok(Benched {
        set: asked.set,
        contenders,
        times: asked.times,
        background: asked.background,
    })
}

/// The models of the arena begun last, marked again in the next one's list.
pub fn keep_models(home: &Path, contenders: &[Contender]) {
    let mut prefs = Prefs::load(home);
    prefs.arena = contenders.iter().map(Contender::named).collect();
    // A list not kept only costs the marks next time.
    let _ = prefs.save(home);
}

/// Whether the free arena hides its models' names until the owner's pick; `set` keeps it so.
///
/// # Errors
///
/// The file cannot be written.
pub fn blind(home: &Path, set: Option<bool>) -> Result<bool, String> {
    let mut prefs = Prefs::load(home);
    if let Some(on) = set {
        prefs.arena_blind = Some(on);
        prefs.save(home)?;
    }
    Ok(prefs.arena_blind.unwrap_or(true))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use glut::{FinishReason, RunOutcome, Usage};

    use super::*;
    use crate::arena::Asked;

    /// A session that does what it is told.
    #[derive(Default)]
    struct There {
        id: u64,
        works: bool,
        cost: Option<f64>,
        given: Vec<String>,
        stopped: Option<String>,
    }

    impl Seat for There {
        fn id(&self) -> u64 {
            self.id
        }
        fn working(&self) -> bool {
            self.works
        }
        fn takes_now(&self) -> bool {
            !self.works
        }
        fn give(&mut self, prompt: String) {
            self.given.push(prompt);
            self.works = true;
        }
        fn stop(&mut self, why: &str) {
            self.stopped = Some(why.to_owned());
        }
        fn spent(&self) -> Spent {
            Spent {
                cost: self.cost,
                ..Spent::default()
            }
        }
    }

    fn contender(model: &str, local: bool) -> Contender {
        Contender {
            provider: "openrouter".into(),
            model: model.into(),
            local,
        }
    }

    /// An arena whose sessions stand, `local` or not, and those sessions.
    fn ready(local: &[bool]) -> (Arena, Vec<There>) {
        let models = local.iter().enumerate();
        let mut arena = Arena::new(
            Asked {
                contenders: models
                    .map(|(at, local)| contender(&format!("m{at}"), *local))
                    .collect(),
                task: "Fix it".into(),
            },
            0,
        );
        let mut there = Vec::new();
        for (member, id) in arena.members.iter_mut().zip(10..) {
            (member.state, member.pane) = (State::Ready, Some(id));
            there.push(There {
                id,
                ..There::default()
            });
        }
        (arena, there)
    }

    fn step(arena: &mut Arena, there: &mut [There]) -> Step {
        let mut seats: Vec<&mut dyn Seat> = Vec::new();
        for seat in there {
            seats.push(seat);
        }
        arena.step(&mut seats)
    }

    fn done(arena: &mut Arena, there: &mut There, reason: FinishReason) {
        there.works = false;
        let outcome = RunOutcome {
            reason,
            answer: None,
            turns: 1,
            usage: Usage::default(),
            refusals: 2,
            warm: None,
            prepared: None,
        };
        arena.hears(there.id, &mut Report::Done(outcome, Vec::new()), None);
    }

    #[test]
    fn the_task_goes_to_all_at_once_but_to_a_local_model_alone() {
        let (mut arena, mut there) = ready(&[true, false, false]);
        assert!(!step(&mut arena, &mut there).over);
        assert_eq!(
            there
                .iter()
                .map(|seat| seat.given.len())
                .collect::<Vec<_>>(),
            [0, 1, 1]
        );
        done(&mut arena, &mut there[1], FinishReason::Answered);
        step(&mut arena, &mut there);
        assert!(there[0].given.is_empty(), "one still works");
        done(&mut arena, &mut there[2], FinishReason::Answered);
        step(&mut arena, &mut there);
        assert_eq!(there[0].given, ["Fix it"]);
        done(&mut arena, &mut there[0], FinishReason::MaxTurns);
        assert!(step(&mut arena, &mut there).over);
        assert_eq!(arena.members[1].refusals, 2);
        arena.compared = true;
        assert!(!step(&mut arena, &mut there).over, "told once");
    }

    #[test]
    fn a_limit_stops_a_model_and_what_its_turn_says_later_changes_nothing() {
        let (mut arena, mut there) = ready(&[false, false]);
        step(&mut arena, &mut there);
        there[0].cost = Some(arena.cost_limit);
        arena.members[1].began = Instant::now().checked_sub(Duration::from_secs(1));
        let step_now = step(&mut arena, &mut there);
        assert!(there[0].stopped.is_some() && there[1].stopped.is_none());
        assert!(matches!(arena.members[0].state, State::Aborted(_)));
        assert!(!step_now.over);
        // It still ends its turn: nothing is read from its copy before that.
        done(&mut arena, &mut there[1], FinishReason::Answered);
        assert!(!step(&mut arena, &mut there).over);
        assert!(
            arena.may_take(1, true).is_err(),
            "something writes there still"
        );
        done(&mut arena, &mut there[0], FinishReason::Cancelled);
        assert!(matches!(arena.members[0].state, State::Aborted(_)));
        assert!(step(&mut arena, &mut there).over);
        // A session that is gone ends its model's part.
        let (mut arena, mut there) = ready(&[false, false]);
        step(&mut arena, &mut there);
        there.remove(0);
        step(&mut arena, &mut there);
        assert!(matches!(arena.members[0].state, State::Aborted(_)));
    }

    #[test]
    fn only_the_check_begun_last_counts() {
        let (mut arena, there) = ready(&[false, false]);
        arena.checks[0] = Check::Running;
        arena.check_ids[0] = Some("two".into());
        let ended = |id: &str, ok, output: &str| ended(id.into(), "make".into(), ok, output.into());
        arena.hears(there[0].id, &mut ended("one", true, ""), None);
        assert_eq!(arena.checks[0], Check::Running);
        arena.hears(there[0].id, &mut ended("two", false, "1 test failed"), None);
        assert_eq!(arena.checks[0], Check::Failed);
        assert_eq!(arena.check_said[0].as_deref(), Some("1 test failed"));
        assert_eq!(arena.checks[1], Check::None);
    }

    /// An arena over a repository of its own, its first model's copy made.
    fn on_a_repository(name: &str) -> (PathBuf, PathBuf, Arena, Tree) {
        let (home, top) = worktree::testing::repo(name);
        std::fs::write(top.join("mine.txt"), "in no commit\n").unwrap();
        let repo = worktree::repo_of(&top).unwrap().unwrap();
        let asked = Asked {
            contenders: vec![contender("m0", false), contender("m1", false)],
            task: "Fix it".into(),
        };
        let mut arena = Arena::on(repo, asked, 0, None, true).unwrap();
        let copied = arena.copies(&home, 0).unwrap();
        arena.builds(0, &copied);
        (home, top, arena, copied.tree)
    }

    #[test]
    fn what_a_take_deletes_of_the_owners_own_comes_back() {
        let (home, top, mut arena, tree) = on_a_repository("arena-kept");
        std::fs::remove_file(tree.place.join("mine.txt")).unwrap();
        std::fs::write(tree.place.join("a.txt"), "two\n").unwrap();
        arena.read_copies();
        let taking = arena.offers(0).unwrap();
        assert_eq!(taking.deleted, ["mine.txt"]);
        assert_eq!(taking.written(), ["a.txt"]);
        arena.offered = Some((0, taking.now));
        let took = arena.takes(0, &home).unwrap();
        assert_eq!((took.files, took.deleted), (1, 1));
        assert!(!top.join("mine.txt").exists());
        let kept = took.kept.clone().expect("a small folder");
        assert!(took.told().contains(&kept));
        arena.took(&home, 0, took.kept);
        assert_eq!(crate::bench::results(&home).len(), 1);

        std::fs::write(top.join("a.txt"), "the owner's since\n").unwrap();
        let (since, missed) = arena.puts_back(&home).unwrap();
        assert!(missed.is_empty());
        arena.put_back(&home);
        assert_eq!((arena.taken, &arena.before), (None, &None));
        assert!(crate::bench::results(&home).is_empty(), "no win any more");
        for member in &mut arena.members {
            member.state = State::Done(FinishReason::Answered);
        }
        assert_eq!(arena.may_take(0, false), Ok(()), "another may be taken");
        let read = |file: &str| std::fs::read_to_string(top.join(file)).unwrap();
        assert_eq!(read("mine.txt"), "in no commit\n");
        assert_eq!(read("a.txt"), "one\n");
        let store = home.join(".glut/snapshots");
        glut::snapshot::restore(&store, &top, &since, None).unwrap();
        assert_eq!(read("a.txt"), "the owner's since\n", "kept first");
        worktree::remove(&tree, true).unwrap();
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn a_file_no_snapshot_holds_and_no_commit_stays() {
        let (home, top, mut arena, tree) = on_a_repository("arena-large");
        let large = vec![0u8; glut::snapshot::MAX_FILE_BYTES as usize + 1];
        for folder in [&top, &tree.place] {
            std::fs::write(folder.join("mine.txt"), &large).unwrap();
        }
        // As if it had been there from the start.
        arena.members[0].start = Some(worktree::snapshot(&tree).unwrap());
        std::fs::remove_file(tree.place.join("mine.txt")).unwrap();
        arena.read_copies();
        let taking = arena.offers(0).unwrap();
        assert_eq!(taking.deleted, ["mine.txt"]);
        arena.offered = Some((0, taking.now));
        let refused = arena.takes(0, &home).unwrap_err();
        assert!(refused.contains("mine.txt"), "{refused}");
        assert!(top.join("mine.txt").exists());

        // Nor what lies where none looks.
        std::fs::remove_file(top.join("mine.txt")).unwrap();
        for folder in [&top, &tree.place] {
            std::fs::create_dir_all(folder.join("src/target")).unwrap();
            std::fs::write(folder.join("src/target/mod.rs"), "mine").unwrap();
        }
        arena.members[0].start = Some(worktree::snapshot(&tree).unwrap());
        arena.members[0].snapshot = None;
        std::fs::remove_file(tree.place.join("src/target/mod.rs")).unwrap();
        arena.read_copies();
        let taking = arena.offers(0).unwrap();
        assert_eq!(taking.deleted, ["src/target/mod.rs"]);
        arena.offered = Some((0, taking.now));
        let refused = arena.takes(0, &home).unwrap_err();
        assert!(refused.contains("src/target/mod.rs"), "{refused}");
        assert!(top.join("src/target/mod.rs").exists());

        worktree::testing::commit(&top, "mine.txt", "x");
        assert!(
            worktree::uncommitted(&tree.repo, &["mine.txt".into()])
                .unwrap()
                .is_empty()
        );
        worktree::remove(&tree, true).unwrap();
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn leftovers_alone_and_a_name_no_screen_shows_are_not_offered() {
        let (_, top, mut arena, tree) = on_a_repository("arena-nothing");
        let cache = tree.place.join("node_modules/x");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("index.js"), "x").unwrap();
        arena.read_copies();
        let refused = arena.offers(0).unwrap_err();
        assert!(refused.contains("node_modules (1)"), "{refused}");

        std::fs::write(tree.place.join("a\u{202E}txt.sh"), "x").unwrap();
        arena.members[0].snapshot = None;
        arena.read_copies();
        assert_eq!(arena.offers(0), Err(tr!(arena_unclean, n = 1)));
        worktree::remove(&tree, true).unwrap();
        let _ = std::fs::remove_dir_all(top.parent().unwrap());
    }

    #[test]
    fn a_failure_names_no_model_while_the_arena_is_blind() {
        let (mut arena, there) = ready(&[false, false]);
        arena.members[0].contender = Contender {
            provider: "openrouter".into(),
            model: "anthropic/claude-x".into(),
            local: false,
        };
        arena.blind = true;
        let said = "OpenRouter: anthropic/claude-x is overloaded (claude-x, m1, claude-x2)";
        let mut report = Report::Event(glut::Event::Error {
            message: said.into(),
        });
        arena.hears(there[0].id, &mut report, None);
        let Report::Event(glut::Event::Error { message }) = &report else {
            panic!("another report");
        };
        let letter = arena.shown_name(0);
        assert_eq!(
            *message,
            format!("…: {letter} is overloaded ({letter}, m1, claude-x2)")
        );
        arena.fails(0, "no key for openrouter/anthropic/claude-x");
        assert_eq!(
            arena.members[0].state,
            State::Aborted(format!("no key for {letter}"))
        );
        arena.blind = false;
        assert_eq!(arena.unnamed(0, said), said);
    }

    #[test]
    fn a_model_starts_unattended_and_held() {
        let base = || Launch::owner("/tmp/project".into(), None, None);
        let tree = crate::worktree::Tree {
            place: "/tmp/copy".into(),
            branch: "glut/arena-1".into(),
            repo: crate::worktree::Repo {
                top: "/tmp/project".into(),
                common: "/tmp/project/.git".into(),
            },
            git_dir: "/tmp/copy/.git".into(),
            into: None,
            cloned: true,
        };
        let model = contender("m", false);
        let held = launch(base(), &model, &tree, true);
        assert!(matches!(held.servers, Servers::None));
        assert!(!held.plugins && held.gate.deny.contains(&"tell".to_owned()));
        assert_eq!(
            (held.cwd, held.gate.mode),
            (tree.place.clone(), Some(Mode::Auto))
        );
        let asking = launch(base(), &model, &tree, false);
        assert_eq!(asking.gate.mode, Some(Mode::AcceptEdits));
    }

    #[test]
    fn what_follows_the_command_is_read() {
        let home = std::env::temp_dir().join(format!("glut-arena-read-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        std::fs::create_dir_all(&home).unwrap();
        let read = |rest: &str| Command::read(rest, &home);
        assert_eq!(read("  "), Ok(Command::Pick));
        assert_eq!(read("take 2"), Ok(Command::Take(1)));
        assert!(read("take 0").is_err() && read("take").is_err());
        assert_eq!(read("end"), Ok(Command::End));
        assert_eq!(read("blind off"), Ok(Command::Blind(Some(false))));
        assert!(read("blind maybe").is_err());
        assert_eq!(
            read("say and the tests"),
            Ok(Command::Say("and the tests".into()))
        );
        assert_eq!(
            read("check cargo test"),
            Ok(Command::Check(Some("cargo test".into())))
        );
        assert_eq!(read("check"), Ok(Command::Check(None)));
        assert!(read("one, two: fix it").is_err(), "no provider knows them");
        assert_eq!(blind(&home, None), Ok(true));
        assert_eq!(blind(&home, Some(false)), Ok(false));
        assert_eq!(blind(&home, None), Ok(false));
        std::fs::remove_dir_all(&home).ok();
    }
}
