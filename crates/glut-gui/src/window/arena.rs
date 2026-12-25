//! The arena's page (T61): two to four models at the same task, each in a copy of the owner's folder that its commands
//! alone may write; compared once all are over, and one's changes taken by the owner's word. The rules are
//! `glut_app::arena`'s; here its sessions are made, told and ended, and whatever asks git does so beside the window.

mod bench;
mod form;
mod page;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use glut_app::arena::{self, Arena, Asked, Check, Command, Copied, Took};
use glut_app::host::{Launch, Screen};
use glut_app::session::{self, Engine, Parts, Report};
use glut_app::text::{self, Tone};
use glut_app::worktree::{self, Taking};
use glut_app::{projects, tr};
use gpui_kit::{AppContext as _, Context};
use schimmer::parts::{Dialog, Key};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};

use super::commands::Question;
use super::{GLUT, GlutWindow, PageKind, WindowHost};
use crate::arena::{Changes, Comment, Contending, Doing, Fight, Offered, View};
use crate::asks;
use crate::live::{Inbox, Live, Wanted};
use crate::texts::{fill, t};

/// How often the arena is looked after while it runs: its clocks go on, a model past a limit is stopped.
const LOOKS_EVERY: Duration = Duration::from_secs(1);
/// The tag of the notification that it is over.
const NOTIFICATION: &str = "glut-arena";
/// How long the window's end waits for git's work of an arena: a large repository takes its time to copy.
const WAITS_AT_THE_END: Duration = Duration::from_secs(60);
/// The most files left out of a copy that are named.
const MOST_LEFT_OUT: usize = 4;

impl GlutWindow {
    /// `/arena …`: alone its page; else as in the terminal, what comes of it shown there.
    pub(super) fn arena_command(
        &mut self,
        rest: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        match Command::read(rest, &self.home)? {
            Command::Pick | Command::Card => self.show_arena(View::All, cx),
            Command::Start(asked) => self.begin_arena(asked, None, cx)?,
            Command::Take(at) => self.ask_take(at, cx)?,
            Command::End => self.ask_end(cx)?,
            Command::Blind(set) => {
                let blind = arena::blind(&self.home, set)?;
                if let Some(form) = &mut self.arenas.form {
                    form.blind = blind;
                }
                let said = if blind {
                    tr!(arena_blind_on)
                } else {
                    tr!(arena_blind_off)
                };
                self.say(said, Tone::Quiet);
            }
            Command::Say(words) => self.follow_up(&words, cx)?,
            Command::Judge => self.judge(cx)?,
            Command::Check(command) => {
                self.check_all(command, cx)?;
                self.show_arena(View::All, cx);
            }
            Command::Results | Command::Tasks => self.show_arena(View::Bench, cx),
            Command::Bench(asked) => self.begin_bench(asked, cx)?,
        }
        Ok(())
    }

    /// The arena's page, showing `view` of it.
    pub(super) fn show_arena(&mut self, view: View, cx: &mut Context<Self>) {
        self.arenas.view = view;
        self.turn_to(PageKind::Arena, cx);
        cx.notify();
    }

    /// Begins an arena of `asked` in the folder of the session in the window; `blind` as the owner set it, where they
    /// did not say.
    ///
    /// # Errors
    ///
    /// One stands already, or no session runs here.
    pub(super) fn begin_arena(
        &mut self,
        asked: Asked,
        blind: Option<bool>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.may_begin()?;
        let blind = blind.or_else(|| arena::blind(&self.home, None).ok());
        let live = self.live().ok_or(t().arena_needs_session)?;
        let (cwd, sandboxed) = (
            live.parts.config.cwd.clone(),
            session::sandboxed(&live.parts),
        );
        let home = live.seat.id;
        self.arenas.said = None;
        self.sets_up(
            move || {
                let repo = worktree::repo_of(&cwd)?.ok_or(tr!(arena_no_repository))?;
                Arena::on(repo, asked, home, None, blind.unwrap_or(true))
            },
            sandboxed,
            cx,
        );
        self.show_arena(View::All, cx);
        Ok(())
    }

    fn may_begin(&self) -> Result<(), String> {
        let over = |fight: &Fight| fight.arena.over();
        match &self.arenas.fight {
            Some(fight) if over(fight) => Err(t().arena_stands.to_owned()),
            None if self.arenas.begins.is_none() && self.arenas.bench.is_none() => Ok(()),
            _ => Err(t().arena_goes.to_owned()),
        }
    }

    /// Has `set_up` made beside the window; the arena begins with it.
    fn sets_up(
        &mut self,
        set_up: impl FnOnce() -> Result<Arena, String> + Send + 'static,
        sandboxed: bool,
        cx: &mut Context<Self>,
    ) {
        let number = asks::number();
        self.arenas.begins = Some(number);
        self.arenas.budget = self.live().and_then(|live| live.kept.budget_left());
        self.beside(cx, set_up, move |view, came, cx| {
            if view.arenas.begins == Some(number) {
                view.arena_set_up(came, sandboxed, cx);
            }
        });
    }

    pub(super) fn arena_set_up(
        &mut self,
        came: Result<Arena, String>,
        sandboxed: bool,
        cx: &mut Context<Self>,
    ) {
        self.arenas.begins = None;
        match came {
            Ok(arena) => {
                self.arenas.fight = Some(Box::new(Fight::new(arena, sandboxed)));
                self.arenas.part = Default::default();
                self.step_arena(cx);
                self.watch_arena(cx);
            }
            Err(reason) => self.arenas.said = Some(Err(text::sentence(&text::clean(&reason)))),
        }
        cx.notify();
    }

    /// Has `work` done on a thread of its own, then `act` take what came of it. The window's end waits for it: git may
    /// be writing the owner's folder, or a copy that goes with the arena.
    fn beside<T: Send + 'static>(
        &self,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> T + Send + 'static,
        act: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        let under_way = self.arenas.works.begins();
        let done = cx.background_spawn(async move {
            let came = work();
            drop(under_way);
            came
        });
        cx.spawn(async move |this, cx| {
            let came = done.await;
            this.update(cx, |view, cx| act(view, came, cx)).ok();
        })
        .detach();
    }

    /// Looks after the arena every moment, as long as something moves in it.
    pub(super) fn watch_arena(&mut self, cx: &mut Context<Self>) {
        if self.arenas.watch.is_some() {
            return;
        }
        self.arenas.watch = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOKS_EVERY).await;
                let goes = this.update(cx, |view, cx| {
                    view.step_arena(cx);
                    if view.page == PageKind::Arena {
                        cx.notify();
                    }
                    let goes = view
                        .arenas
                        .fight
                        .as_ref()
                        .is_some_and(|fight| fight.moves());
                    if !goes {
                        view.arenas.watch = None;
                    }
                    goes
                });
                if !goes.unwrap_or_default() {
                    return;
                }
            }
        }));
    }

    /// The arena's next steps: a limit kept, the task given to whose turn it is, the next model's session begun — and
    /// once all are over, what they changed read.
    pub(super) fn step_arena(&mut self, cx: &mut Context<Self>) {
        let runtime = self.runtime.clone();
        let Some(fight) = &mut self.arenas.fight else {
            return self.next_task(cx);
        };
        let step = fight.step(&runtime);
        if fight.doing.is_none() {
            if let Some(at) = step.starts {
                self.make_contender(at, cx);
            } else if step.over {
                self.read_changes_of_all(cx);
            }
        }
        self.end_task(cx);
    }

    /// The arena under way, where it is still the one of `stamp`.
    fn fight_of(&mut self, stamp: &str) -> Option<&mut Fight> {
        let fight = self.arenas.fight.as_deref_mut();
        fight.filter(|fight| fight.arena.stamp == stamp)
    }

    /// Makes the copy of the model at `at`.
    fn make_contender(&mut self, at: usize, cx: &mut Context<Self>) {
        let home = self.home.clone();
        let Some(fight) = &mut self.arenas.fight else {
            return;
        };
        fight.doing = Some(Doing::Making(at));
        let arena = fight.arena.clone();
        let stamp = arena.stamp.clone();
        // Held where the window's end finds it, should it come before the window hears of the copy.
        let made = self.arenas.works.keeps();
        let kept = made.clone();
        let copies = move || {
            let copied = arena.copies(&home, at)?;
            made.put(copied);
            Ok(())
        };
        self.beside(cx, copies, move |view, came: Result<(), String>, cx| {
            let came = came.and_then(|()| kept.take().ok_or_else(|| tr!(arena_closed).into()));
            view.contender_copied(stamp, at, came, cx);
        });
    }

    /// The copy stands: the model's session is made in it.
    fn contender_copied(
        &mut self,
        stamp: String,
        at: usize,
        came: Result<Copied, String>,
        cx: &mut Context<Self>,
    ) {
        let Some(fight) = self.fight_of(&stamp) else {
            // It ended meanwhile.
            if let Ok(copied) = came {
                self.beside(
                    cx,
                    move || worktree::remove(&copied.tree, true),
                    |_, _, _| {},
                );
            }
            return;
        };
        let copied = match came {
            Ok(copied) => copied,
            Err(reason) => return self.contender_failed(at, &reason, cx),
        };
        fight.arena.builds(at, &copied);
        let contender = &fight.arena.members[at].contender;
        let mut base = Launch::owner(copied.tree.place.clone(), None, None);
        base.projects = false;
        base.screen = Screen::Window;
        let launch = arena::launch(base, contender, &copied.tree, fight.sandboxed);
        let left_out = self.left_out(at, &copied.left_out);
        let (reports, inbox) = mpsc::unbounded_channel();
        let (done, waits) = oneshot::channel();
        let to = reports.clone();
        self.runtime.spawn(async move {
            let _ = done.send(session::build(launch, Arc::new(WindowHost), to).await);
        });
        self.when_there(waits, cx, move |view, made, cx| {
            let made = made.unwrap_or_else(|| Err(tr!(arena_closed).to_owned()));
            let inbox: Inbox = Arc::new(tokio::sync::Mutex::new(inbox));
            view.contender_made(&stamp, at, made, (reports, inbox), left_out, cx);
        });
    }

    /// What is told of the files a copy goes without.
    fn left_out(&self, at: usize, files: &[String]) -> Option<String> {
        let named: Vec<String> = files.iter().take(MOST_LEFT_OUT).cloned().collect();
        let named = text::clean(&named.join(", "));
        (!files.is_empty()).then(|| tr!(arena_left_out, n = at + 1, files = named))
    }

    /// The session of the model at `at` stands, or never came to be.
    pub(super) fn contender_made(
        &mut self,
        stamp: &str,
        at: usize,
        made: Result<(Parts, Engine), String>,
        (reports, inbox): (mpsc::UnboundedSender<Report>, Inbox),
        note: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let budget = self.arenas.budget;
        let Some(fight) = self.fight_of(stamp) else {
            if let Ok(made) = made {
                self.hand_back(made);
            }
            return;
        };
        let (mut parts, engine) = match made {
            Ok(made) => made,
            Err(reason) => return self.contender_failed(at, &reason, cx),
        };
        let member = &mut fight.arena.members[at];
        let tree = member.tree.clone();
        if let Err(reason) = arena::hold(&parts, tree.as_ref()) {
            self.hand_back((parts, engine));
            return self.contender_failed(at, &reason, cx);
        }
        let name = fight.arena.shown_name(at);
        fight.arena.disguises(at, &mut parts);
        let folder = parts.config.cwd.clone();
        let mut live = Live::new(
            Wanted::new(folder),
            parts,
            engine,
            reports,
            Arc::clone(&inbox),
        );
        live.kept.budget = budget;
        live.kept.title = text::cut(&fight.arena.task.replace('\n', " "), 80);
        live.seat.name = Some(name);
        live.passes = true;
        if let Some(note) = note {
            live.talk.say(note, Tone::Quiet);
        }
        let id = live.seat.id;
        let carry = cx.spawn(async move |this, cx| {
            loop {
                let report = inbox.lock().await.recv().await;
                let Some(report) = report else { return };
                let told = this.update(cx, |view, cx| view.contender_says(id, report, cx));
                if told.is_err() {
                    return;
                }
            }
        });
        let member = &mut fight.arena.members[at];
        (member.pane, member.state) = (Some(id), arena::State::Ready);
        fight.seats.push(Contending {
            live: Box::new(live),
            carry: Some(carry),
        });
        fight.doing = None;
        self.step_arena(cx);
        cx.notify();
    }

    fn contender_failed(&mut self, at: usize, reason: &str, cx: &mut Context<Self>) {
        if let Some(fight) = &mut self.arenas.fight {
            let reason = fight.arena.unnamed(at, &text::clean(reason));
            fight.arena.members[at].state = arena::State::Aborted(reason);
            fight.doing = None;
        }
        self.step_arena(cx);
        cx.notify();
    }

    /// A report of the arena's session with the mark `id`.
    pub(super) fn contender_says(&mut self, id: u64, mut report: Report, cx: &mut Context<Self>) {
        let Some(fight) = &mut self.arenas.fight else {
            return;
        };
        let Some(at) = fight.place_of(id) else { return };
        let Some(live) = fight.live(at) else { return };
        let masks = live.parts.config.masks.clone();
        fight.arena.hears(id, &mut report, masks.as_ref());
        let streams = matches!(report, Report::Event(_));
        if let Some(live) = fight.live_mut(at) {
            live.take(report);
        }
        if !streams {
            self.step_arena(cx);
        }
        if !streams || self.arenas.view == View::Model(at) {
            cx.notify();
        }
    }

    /// Every model is over: what each changed is read once, and told.
    fn read_changes_of_all(&mut self, cx: &mut Context<Self>) {
        let Some(fight) = &mut self.arenas.fight else {
            return;
        };
        fight.doing = Some(Doing::Reading);
        let (mut arena, spent) = (fight.arena.clone(), fight.spent());
        let stamp = arena.stamp.clone();
        let read = move || {
            arena.read_copies();
            let rows = arena.numbers(&spent);
            let diffs = arena.diffs();
            let changes = diffs
                .into_iter()
                .map(|diff| diff.map(|diff| Changes::of(&diff)));
            (arena, rows, changes.collect::<Vec<_>>())
        };
        self.beside(cx, read, move |view, (read, rows, changes), cx| {
            let Some(fight) = view.fight_of(&stamp) else {
                return;
            };
            for (member, read) in fight.arena.members.iter_mut().zip(read.members) {
                member.snapshot = read.snapshot;
            }
            fight.arena.compared = true;
            (fight.rows, fight.changes, fight.doing) = (rows, changes, None);
            view.arena_over(cx);
        });
    }

    /// All models are over and their changes read: the checks begin, and the owner hears of it.
    fn arena_over(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if self.arenas.bench.is_some() {
            return self.check_task(cx);
        }
        let kept = |fight: &Fight| fight.arena.check_command(&self.home);
        if self.arenas.fight.as_deref().and_then(kept).is_some() {
            // Said on the page where one cannot begin.
            if let Err(reason) = self.check_all(None, cx) {
                self.arenas.said = Some(Err(reason));
            }
        }
        self.tell_arena(t().arena_over.to_owned(), View::All, cx);
    }

    /// Tells the owner `said` of the arena, where they look elsewhere: a key brings them there.
    fn tell_arena(&mut self, said: String, there: View, cx: &mut Context<Self>) {
        let folder = self.project.clone().unwrap_or_default();
        self.notify_system(NOTIFICATION, GLUT, &folder, &said, cx);
        if self.page != PageKind::Arena {
            self.tell_passing(
                said,
                t().behind_look,
                move |view, cx| {
                    if !view.behind_dialog(cx) {
                        view.show_arena(there, cx);
                    }
                },
                cx,
            );
        }
    }

    /// Runs the check in every model's copy: `command`, kept for the repository from now on, or the kept one.
    ///
    /// # Errors
    ///
    /// Nothing is there to check, or no command is known.
    pub(super) fn check_all(
        &mut self,
        command: Option<String>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.arenas.bench.is_some() {
            return Err(tr!(bench_no_check).into());
        }
        let (home, runtime) = (self.home.clone(), self.runtime.clone());
        let fight = self.arenas.fight.as_mut().ok_or(tr!(arena_none))?;
        if let Some(command) = &command {
            fight.arena.keep_check(&home, command)?;
        }
        let command = fight.arena.check_command(&home);
        let command = command.ok_or(t().arena_check_which)?;
        if !fight.arena.compared {
            return Err(t().arena_goes.to_owned());
        }
        let _inside = runtime.enter();
        for at in 0..fight.arena.members.len() {
            // One check at a time in a copy, and none where a stopped turn still writes.
            let copied = fight.arena.members[at].tree.is_some();
            if fight.arena.checks[at] == Check::Running || !copied || fight.writes(at) {
                continue;
            }
            let Some(live) = fight.live_mut(at) else {
                continue;
            };
            let id = format!("{}{}", arena::CHECK, asks::number());
            let begun = arena::check(&live.parts, &command, id.clone(), live.reports());
            begun.map(|checks| live.checks(&id, &command, checks))?;
            fight.arena.checks_on(at, Some(id));
        }
        self.watch_arena(cx);
        cx.notify();
        Ok(())
    }

    /// Reads what taking the changes of the model at `at` would write, and asks the owner.
    ///
    /// # Errors
    ///
    /// They may not be taken now: why.
    pub(super) fn ask_take(&mut self, at: usize, cx: &mut Context<Self>) -> Result<(), String> {
        if self.arenas.bench.is_some() {
            return Err(tr!(bench_no_take).into());
        }
        let fight = self.arenas.fight.as_mut().ok_or(tr!(arena_none))?;
        fight.arena.may_take(at, fight.writes(at))?;
        if fight.doing.is_some() {
            return Err(t().arena_goes.to_owned());
        }
        fight.doing = Some(Doing::Taking);
        let arena = fight.arena.clone();
        let stamp = arena.stamp.clone();
        self.beside(
            cx,
            move || arena.offers(at),
            move |view, came, cx| view.offer_came(&stamp, at, came, cx),
        );
        cx.notify();
        Ok(())
    }

    pub(super) fn offer_came(
        &mut self,
        stamp: &str,
        at: usize,
        came: Result<Taking, String>,
        cx: &mut Context<Self>,
    ) {
        let free = !self.behind_dialog(cx);
        let Some(fight) = self.fight_of(stamp) else {
            return;
        };
        fight.doing = None;
        cx.notify();
        match came {
            Ok(taking) if free => {
                fight.arena.offered = Some((at, taking.now.clone()));
                let name = fight.arena.shown_name(at);
                self.show_arena(View::All, cx);
                self.ask_owner(Question::TakeArena(Box::new(Offered { at, name, taking })));
            }
            // Another question stands: the owner asks again after it.
            Ok(_) => {}
            Err(reason) => self.arenas.said = Some(Err(text::sentence(&text::clean(&reason)))),
        }
    }

    /// The owner's answer: the changes they were shown go into their folder, or nothing does.
    pub(super) fn take_answer(&mut self, takes: bool, cx: &mut Context<Self>) {
        let Some(Question::TakeArena(offered)) = self.asking.take() else {
            return;
        };
        cx.notify();
        let Some(fight) = self.arenas.fight.as_mut().filter(|_| takes) else {
            return;
        };
        fight.doing = Some(Doing::Taking);
        let (arena, at) = (fight.arena.clone(), offered.at);
        let (stamp, home) = (arena.stamp.clone(), self.home.clone());
        self.beside(
            cx,
            move || arena.takes(at, &home),
            move |view, came, cx| view.arena_taken(&stamp, &offered, came, cx),
        );
    }

    fn arena_taken(
        &mut self,
        stamp: &str,
        offered: &Offered,
        came: Result<Took, String>,
        cx: &mut Context<Self>,
    ) {
        let home = self.home.clone();
        let Some(fight) = self.fight_of(stamp) else {
            return;
        };
        fight.doing = None;
        let said = match came {
            Ok(took) => {
                fight.arena.took(&home, offered.at, took.kept.clone());
                let names = fight.arena.reveal();
                let repo = fight.arena.repo.as_ref();
                let folder = repo.map(|repo| projects::shown_path(&repo.top, &home));
                let taken = fill(
                    t().arena_taken,
                    &[
                        ("name", &offered.name),
                        ("n", &took.files),
                        ("folder", &text::clean(&folder.unwrap_or_default())),
                    ],
                );
                let taken = format!("{taken} {}", took.told());
                let taken = taken.trim_end().to_owned();
                self.name_contenders();
                self.changes.stale = true;
                Ok(match names {
                    Some(names) => format!("{taken} {}", text::sentence(&names)),
                    None => taken,
                })
            }
            Err(reason) => Err(text::sentence(&text::clean(&reason))),
        };
        self.arenas.said = Some(said);
        // A win was kept: the results are others.
        self.read_sets(cx);
        cx.notify();
    }

    /// Whether the winner's changes may go out of the folder again now.
    ///
    /// # Errors
    ///
    /// None is there to go, or something works in that folder: why.
    fn may_put_back(&self) -> Result<(), String> {
        let fight = self.arenas.fight.as_ref().ok_or(tr!(arena_none))?;
        if fight.doing.is_some() {
            return Err(t().arena_goes.to_owned());
        }
        let repo = fight.arena.repo.as_ref().ok_or(tr!(arena_none))?;
        // Below it, above it, or with it as a folder beside its own.
        let touches = |place: &Path| place.starts_with(&repo.top) || repo.top.starts_with(place);
        let there = |live: &&Live| {
            let cwd = live.parts.config.cwd.as_path();
            let beside = live.parts.tools.folders().list();
            let mut all = beside.iter().map(|folder| folder.real()).chain([cwd]);
            all.any(touches)
        };
        self.each_live()
            .filter(there)
            .try_for_each(Live::goes_back)?;
        // And in another window of Glut's.
        let elsewhere = self.team.places_elsewhere();
        if elsewhere
            .iter()
            .any(|place| place.works && touches(&place.folder))
        {
            return Err(tr!(rewind_waits).to_owned());
        }
        Ok(())
    }

    /// Asks whether the winner's changes go out of the folder again.
    ///
    /// # Errors
    ///
    /// Not now: why.
    pub(super) fn ask_put_back(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        self.may_put_back()?;
        self.ask_owner(Question::PutBackArena);
        cx.notify();
        Ok(())
    }

    /// The owner's answer: the folder goes back to how it was before the pick, and another may be taken.
    pub(super) fn put_back_answer(&mut self, goes: bool, cx: &mut Context<Self>) {
        if !matches!(self.asking.take(), Some(Question::PutBackArena)) {
            return;
        }
        cx.notify();
        if !goes {
            return;
        }
        // A session may have begun to work there while the question stood.
        if let Err(reason) = self.may_put_back() {
            self.arenas.said = Some(Err(text::sentence(&reason)));
            return;
        }
        let Some(fight) = self.arenas.fight.as_mut() else {
            return;
        };
        fight.doing = Some(Doing::Taking);
        let (arena, home) = (fight.arena.clone(), self.home.clone());
        let stamp = arena.stamp.clone();
        self.beside(
            cx,
            move || arena.puts_back(&home),
            move |view, came, cx| view.arena_put_back(&stamp, came, cx),
        );
    }

    fn arena_put_back(
        &mut self,
        stamp: &str,
        came: Result<(String, Vec<String>), String>,
        cx: &mut Context<Self>,
    ) {
        let home = self.home.clone();
        let Some(fight) = self.fight_of(stamp) else {
            return;
        };
        fight.doing = None;
        let said = match came {
            Ok((kept, missed)) => {
                fight.arena.put_back(&home);
                self.changes.stale = true;
                let missed = missed
                    .iter()
                    .map(|what| tr!(files_beside_not_restored, what = text::clean(what)));
                let mut said = vec![t().files_back.to_owned(), tr!(arena_kept, run = kept)];
                said.extend(missed.map(|missed| text::sentence(&missed)));
                Ok(said.join(" "))
            }
            Err(reason) => Err(text::sentence(&text::clean(&reason))),
        };
        self.arenas.said = Some(said);
        self.read_sets(cx);
        cx.notify();
    }

    pub(super) fn put_back_dialog(&self, cx: &mut Context<Self>) -> Dialog {
        let texts = t();
        let fight = self.arenas.fight.as_ref();
        let name = fight.and_then(|fight| Some(fight.arena.shown_name(fight.arena.taken?)));
        let title = fill(
            texts.arena_back_title,
            &[("name", &name.unwrap_or_default())],
        );
        Dialog::new("arena-back", title)
            .body(texts.arena_back_about)
            .key(
                Key::new("arena-back-no", texts.cancel)
                    .on_click(cx.listener(|view, _, _, cx| view.put_back_answer(false, cx))),
            )
            .key(
                Key::new("arena-back-yes", texts.changes_restore_yes)
                    .primary()
                    .on_click(Self::on_yes(cx, |view, cx| view.put_back_answer(true, cx))),
            )
    }

    /// The models' names as they may be read now, over their sessions and in their numbers.
    fn name_contenders(&mut self) {
        let Some(fight) = &mut self.arenas.fight else {
            return;
        };
        for at in 0..fight.arena.members.len() {
            let name = fight.arena.shown_name(at);
            if let Some(row) = fight.rows.get_mut(at) {
                row.name.clone_from(&name);
            }
            if let Some(live) = fight.live_mut(at) {
                live.seat.name = Some(name);
            }
        }
    }

    /// `words` for every model that answered, as its next round.
    ///
    /// # Errors
    ///
    /// Not now, or nobody is there to hear it.
    pub(super) fn follow_up(&mut self, words: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if self.arenas.bench.is_some() {
            return Err(tr!(arena_say_bench).into());
        }
        let fight = self.arenas.fight.as_mut().ok_or(tr!(arena_none))?;
        fight.arena.may_follow_up()?;
        if fight.doing.is_some() {
            return Err(tr!(arena_say_wait).into());
        }
        if fight.arena.follow_up(words.trim()).is_empty() {
            return Err(tr!(arena_say_none).into());
        }
        (fight.rows, fight.changes) = (Vec::new(), Vec::new());
        (fight.more, self.arenas.said) = (None, None);
        self.step_arena(cx);
        self.watch_arena(cx);
        self.show_arena(View::All, cx);
        Ok(())
    }

    /// The model of the session in the window says in a few sentences what sets the solutions apart: only after the
    /// owner's pick, so that it never colours it.
    ///
    /// # Errors
    ///
    /// Nothing was taken yet, or no session runs in the window.
    pub(super) fn judge(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let fight = self.arenas.fight.as_ref().ok_or(tr!(arena_none))?;
        if fight.arena.taken.is_none() || !fight.arena.compared {
            return Err(t().arena_judge_after.to_owned());
        }
        let (arena, rows) = (fight.arena.clone(), fight.rows.clone());
        let stamp = arena.stamp.clone();
        let live = self.live().ok_or(t().arena_needs_session)?;
        if let Some(spent) = live.budget_spent() {
            return Err(spent);
        }
        let (masks, pays) = (live.parts.config.masks.clone(), live.seat.id);
        self.beside(
            cx,
            move || arena.judged(&rows, &arena.diffs(), masks.as_ref()),
            move |view, messages, cx| view.asks_comment(&stamp, pays, messages, cx),
        );
        self.show_arena(View::All, cx);
        Ok(())
    }

    /// The model of the session with the mark `pays` is asked for its comment.
    fn asks_comment(
        &mut self,
        stamp: &str,
        pays: u64,
        messages: Vec<glut::Message>,
        cx: &mut Context<Self>,
    ) {
        let runtime = self.runtime.clone();
        let _inside = runtime.enter();
        let (reports, mut came) = mpsc::unbounded_channel();
        let Some(live) = self.lives().find(|live| live.seat.id == pays) else {
            return;
        };
        let answer = live.comments(messages, reports);
        let Some(fight) = self.fight_of(stamp) else {
            return;
        };
        let carry = cx.spawn(async move |this, cx| {
            while let Some(report) = came.recv().await {
                let told = this.update(cx, |view, cx| view.comment_came(report, cx));
                if told.is_err() {
                    return;
                }
            }
        });
        fight.comment = Some(Comment {
            answer,
            pays,
            _carry: Some(carry),
        });
        cx.notify();
    }

    /// A piece of the comment, or its end: the session whose model spoke pays for it.
    pub(super) fn comment_came(&mut self, report: Report, cx: &mut Context<Self>) {
        let fight = self.arenas.fight.as_mut();
        let comment = fight.and_then(|fight| fight.comment.as_mut());
        let (Some(comment), Report::Side(id, came)) = (comment, report) else {
            return;
        };
        let (used, pays) = (comment.answer.take(id, came), comment.pays);
        if let Some((usage, prices)) = used
            && let Some(live) = self.lives().find(|live| live.seat.id == pays)
        {
            live.pays(usage, prices);
        }
        cx.notify();
    }

    /// The check `id` of a copy was stopped by the owner.
    pub(super) fn stop_check(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(fight) = &mut self.arenas.fight else {
            return;
        };
        let checks = fight.arena.check_ids.iter();
        let mut checks = checks.enumerate();
        let Some((at, _)) = checks.find(|(_, check)| check.as_deref() == Some(id)) else {
            return;
        };
        fight.arena.check_refused(at, t().own_stopped);
        if let Some(live) = fight.live_mut(at) {
            live.stop_own(id);
        }
        self.step_arena(cx);
        cx.notify();
    }

    /// Asks whether the arena ends: its sessions and copies go.
    ///
    /// # Errors
    ///
    /// None stands.
    pub(super) fn ask_end(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        if !self.arenas.runs() && self.arenas.bench.is_none() {
            return Err(tr!(arena_none).into());
        }
        self.ask_owner(Question::EndArena);
        cx.notify();
        Ok(())
    }

    pub(super) fn end_answer(&mut self, ends: bool, cx: &mut Context<Self>) {
        if !matches!(self.asking.take(), Some(Question::EndArena)) {
            return;
        }
        cx.notify();
        if ends {
            // Its bench ends with it; what that kept so far stays.
            let bench = self.arenas.bench.take();
            let stopped = bench.is_some();
            let place = bench.and_then(|bench| Some(bench.current?.1));
            self.end_arena(place, cx, move |view, said, cx| {
                let ended = if stopped {
                    t().bench_stopped
                } else {
                    t().arena_ended
                };
                view.arenas.said = Some(said.map(|()| ended.to_owned()));
                view.read_sets(cx);
            });
        }
    }

    /// Ends the arena: its turns and checks called off, its sessions ended, its copies removed — and `place`, the
    /// folder a bench's task began in —, all beside the window; then `act` hears what could not be.
    fn end_arena(
        &mut self,
        place: Option<PathBuf>,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, Result<(), String>, &mut Context<Self>) + 'static,
    ) {
        (self.arenas.watch, self.arenas.begins) = (None, None);
        self.arenas.view = View::All;
        let Some(fight) = self.arenas.fight.take() else {
            return act(self, Ok(()), cx);
        };
        let (home, runtime) = (self.home.clone(), self.runtime.clone());
        let (ended, waits) = oneshot::channel();
        let ends = Ends::of(*fight, place, home);
        let ending = self.runtime.spawn_blocking(move || {
            let _ = ended.send(ends.run(&runtime));
        });
        self.ending.retain(|ending| !ending.is_finished());
        self.ending.push(ending);
        self.when_there(waits, cx, |view, came, cx| {
            act(view, came.unwrap_or(Ok(())), cx);
            cx.notify();
        });
    }

    /// The window goes: the arena ends with it, once what git still does for it is done.
    pub(super) fn drop_arena(&mut self) {
        let place = self.arenas.bench.take();
        let place = place.and_then(|bench| Some(bench.current?.1));
        self.arenas.watch = None;
        let works = std::mem::take(&mut self.arenas.works);
        let fight = self.arenas.fight.take();
        let ends = fight.map(|fight| Ends::of(*fight, place, self.home.clone()));
        if ends.is_none() && !works.under_way() {
            return;
        }
        let runtime = self.runtime.clone();
        self.ending.push(self.runtime.spawn_blocking(move || {
            let left = works.ends(WAITS_AT_THE_END).into_iter();
            let removed = left.map(|copied| worktree::remove(&copied.tree, true));
            let ended = ends.map(|ends| ends.run(&runtime));
            for reason in removed.chain(ended).filter_map(Result::err) {
                eprintln!("glut-gui: {reason}");
            }
        }));
    }

    /// What taking the changes writes, all of it: the yes covers what stands here.
    pub(super) fn take_dialog_of(&self, offered: &Offered, cx: &mut Context<Self>) -> Dialog {
        let texts = t();
        let title = fill(texts.arena_take_title, &[("name", &offered.name)]);
        let no = Key::new("arena-take-no", texts.cancel)
            .on_click(cx.listener(|view, _, _, cx| view.take_answer(false, cx)));
        let yes = self.yes_once_read("arena-take-yes", texts.arena_take, cx, |view, cx| {
            view.take_answer(true, cx);
        });
        let body = self.taken_files(&offered.taking, cx);
        Dialog::new("arena-take", title).body(body).key(no).key(yes)
    }

    pub(super) fn end_arena_dialog(&self, cx: &mut Context<Self>) -> Dialog {
        let texts = t();
        let taken = self.arenas.fight.as_ref();
        let taken = taken.and_then(|fight| Some((fight, fight.arena.taken?)));
        let about = match taken {
            _ if self.arenas.bench.is_some() => texts.bench_end_about.to_owned(),
            Some((fight, taken)) => fill(
                texts.arena_end_taken,
                &[("name", &fight.arena.shown_name(taken))],
            ),
            None => texts.arena_end_about.to_owned(),
        };
        let title = if self.arenas.bench.is_some() {
            texts.bench_end_title
        } else {
            texts.arena_end_title
        };
        Dialog::new("arena-end", title)
            .body(about)
            .key(
                Key::new("arena-end-no", texts.cancel)
                    .on_click(cx.listener(|view, _, _, cx| view.end_answer(false, cx))),
            )
            .key(
                Key::new("arena-end-yes", texts.arena_end)
                    .primary()
                    .on_click(Self::on_yes(cx, |view, cx| view.end_answer(true, cx))),
            )
    }
}

/// What ends with an arena.
struct Ends {
    lives: Vec<Live>,
    arena: Arena,
    /// The folder a bench's task began in.
    place: Option<PathBuf>,
    home: PathBuf,
}

impl Ends {
    /// Of `fight`: all its turns and checks are called off at once, each has its grace beside the others.
    fn of(fight: Fight, place: Option<PathBuf>, home: PathBuf) -> Self {
        let mut lives = Vec::new();
        for Contending { mut live, carry } in fight.seats {
            // What is left of its reports is taken as it ends.
            drop(carry);
            live.stop_all();
            lives.push(*live);
        }
        Self {
            lives,
            arena: fight.arena,
            place,
            home,
        }
    }

    /// Ends the sessions, then removes what was theirs: nothing writes there any more. Blocks.
    fn run(self, runtime: &Handle) -> Result<(), String> {
        let mut failed = Vec::new();
        for live in self.lives {
            failed.extend(live.wind_down(runtime).err());
        }
        for (at, member) in self.arena.members.iter().enumerate() {
            if let Some(tree) = &member.tree {
                failed.extend(worktree::remove(tree, true).err());
            }
            if self.place.is_some() {
                let _ = std::fs::remove_dir_all(self.arena.check_place(&self.home, at));
            }
        }
        if let Some(place) = &self.place {
            glut_app::bench::forget(&self.home, place);
        }
        if failed.is_empty() {
            Ok(())
        } else {
            Err(text::clean(&failed.join(" · ")))
        }
    }
}
