//! What the owner writes in the window's field, from Enter on: a message begins a turn, joins the one under way or
//! waits for its end; a `/` command does what the terminal's does ([`crate::commands`] says which ones the window has).
//! A list a command answers with is there to be clicked, and nothing written is lost: what could not be done comes back
//! into the field.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use glut::Message;
use glut::lang::Lang;
use glut_app::finder::{self, Corpus};
use glut_app::notify::{self, Choice};
use glut_app::prefs::{self, Prefs};
use glut_app::reading::Spot;
use glut_app::session;
use glut_app::text::{Thinking, Tone};
use glut_app::warm::{self, CacheMode};
use glut_app::{export, login, models, projects, roster, said, shell, text, tr};
use gpui_kit::*;
use schimmer::files::{self, Pick};
use schimmer::parts::{
    ChatAsk, ChatQueued, ChatSuggestion, Dialog, Key, Notice, NoticeTone, Toast, show_toast,
};
use schimmer::theme::Appearance;
use tokio::runtime::Handle;

use super::overview::Stands;
use super::rewind::Rewinding;
use super::side::Due;
use super::{CLOCK, GlutWindow, Next, PageKind, Stage};
use crate::changes::Of;
use crate::commands::{self, Known, Names, Skills, THEMES};
use crate::live::{Hold, Live, Stopped, Waiting};
use crate::look::{self, Look};
use crate::menus::{self, SHEET_KEYS};
use crate::overview::Tab;
use crate::panel;
use crate::pictures::Picture;
use crate::settings::cache_said;
use crate::supply::Target;
use crate::talk::{Does, Entry, List, Part, Talk};
use crate::texts::{self, fill, t};

/// How long the folder's files, once listed, are offered as they are.
const FILES_FRESH: Duration = Duration::from_secs(60);
/// The most models and sessions a list holds: nobody reads on, and another word finds the rest.
const MOST_LISTED: usize = 40;

/// How the owner sent what they wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum How {
    /// ⏎: at once — a turn under way takes it in before its next step.
    Now,
    /// ⇥: once the work under way is done.
    After,
}

/// What Glut asks before something the owner wrote goes on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Question {
    /// `/init`: whether this `CLAUDE.md` moves into an `AGENTS.md`.
    Init(String),
    /// The message holds what looks like a secret, of these kinds.
    Secrets {
        words: String,
        kinds: Vec<String>,
        how: How,
    },
    /// A link of the model's was clicked: whether this address is opened.
    Link(String),
    /// The files go back to before this step.
    Step(glut_app::said::Step),
    /// What goes back to before one of the owner's messages.
    Rewind(Rewinding),
    /// Whether the files of a branch come back as it left them, kept as this run.
    BranchFiles(String),
    /// Whether the ticked to-dos go from their file.
    DropTodos,
    /// Whether what was drawn on a picture is lost.
    DropMarks,
    /// Whether this running session ends, though it would take something with it.
    Close(String),
    /// Whether one more session begins on these words behind the window, where many work already.
    More(String),
    /// What becomes of a session's worktree.
    Tree(Box<super::trees::Leaves>),
    /// Whether the plan of this name goes, with the record of its runs.
    DropPlan(String),
    /// Whether a plan may do from now on what its run was refused.
    AllowInPlan(Box<super::plans::Allowing>),
    /// Whether what a model of the arena changed goes into the owner's folder.
    TakeArena(Box<crate::arena::Offered>),
    /// Whether what was taken of the arena goes out of the owner's folder again.
    PutBackArena,
    /// Whether the arena ends, with its sessions and copies.
    EndArena,
    /// Whether sessions go for good: by a pass, or by a shorter term.
    Clears(super::house::Clears),
    /// Whether a team ends that has something to lose.
    EndsTeam(super::squad::Ending),
}

/// Whether pictures go with `words`: with a message and with a skill's, not with a command of Glut's or the owner's.
fn takes_pictures(words: &str, skills: &Skills) -> bool {
    match said::typed(words) {
        Some((name, _)) => {
            matches!(name, "skill" | "bg") || commands::known(name, skills) == Known::Skill
        }
        None => shell::owners_command(words).is_none(),
    }
}

/// What waits as its row says it: its words, and how many pictures go with them — pictures alone the row names itself.
fn shown_waiting(waiting: &Waiting, live: Option<&Live>) -> String {
    let letter = live.and_then(|live| live.letter_of(&waiting.words));
    let words = match letter {
        Some(letter) => format!("{}: {}", letter.title(), letter.text),
        None => text::clean(&waiting.words),
    };
    match waiting.pictures.len() {
        0 => words,
        _ if words.is_empty() => words,
        n => {
            let pictures = fill(t().queue_pictures, &[("n", &n.to_string())]);
            format!("{words} ({pictures})")
        }
    }
}

/// The files of a folder, as listed for a mention after `@`.
pub(super) struct Files {
    folder: PathBuf,
    listed: Instant,
    names: Arc<Vec<String>>,
}

impl GlutWindow {
    /// What the owner wrote, sent. Something like a secret in it is asked about first (T58).
    pub(super) fn send(&mut self, words: String, how: How, cx: &mut Context<Self>) {
        // The window goes from one session to the next by itself: which of them the owner means nobody can tell.
        if self.sides.come_back() {
            show_toast(Toast::new(t().stood_wait, t().dismiss), cx);
            return self.give_back(words, cx);
        }
        if !matches!(self.stage, Stage::Talking(_)) {
            return self.give_back(words, cx);
        }
        let words = self.takes_along(words);
        let Some(live) = self.live() else { return };
        // `/secrets add` names a format, not a secret; what a command of the owner's own prints is masked for the
        // model as it comes.
        let own = shell::owners_command(&words).is_some();
        let asked = !own && said::typed(&words).is_none_or(|(name, _)| name != "secrets");
        let kinds = live
            .parts
            .config
            .masks
            .as_ref()
            .filter(|_| asked)
            .map(|masks| masks.kinds_in(&words))
            .unwrap_or_default();
        if kinds.is_empty() {
            self.hand_on(words, how, cx);
        } else {
            self.ask_owner(Question::Secrets { words, kinds, how });
        }
        cx.notify();
    }

    /// The owner's words go out; what they were writing before ↑ brought these back stands in the field again.
    fn hand_on(&mut self, words: String, how: How, cx: &mut Context<Self>) {
        let takes = match &self.stage {
            Stage::Talking(live) => takes_pictures(&words, &live.parts.skills),
            _ => false,
        };
        // Read in a moment, they would come too late for the message they are meant for.
        if takes && !self.being_read.is_empty() {
            self.say(tr!(attachment_reading), Tone::Heed);
            self.give_back(words, cx);
            return cx.notify();
        }
        self.vim_anew();
        let left = self.sent.keep(&words);
        let pictures = if takes {
            std::mem::take(&mut self.pictures)
        } else {
            Vec::new()
        };
        let (stood, of) = (self.said_so_far(), self.own_id());
        self.deliver(words, pictures, how, cx);
        // Whoever read further up looks for what comes of their words at the end.
        if self.said_so_far() > stood {
            self.history.place.go_to_end();
        }
        let Some(left) = left else { return };
        // Where the command led to another session, what was begun for the one it was written in stays there.
        match of.filter(|of| self.sides.apart() && self.own_id().as_ref() != Some(of)) {
            Some(of) if self.live_of(&of).is_some() => self.sides.adds_draft(&of, "", left),
            _ => self.give_back(left, cx),
        }
    }

    /// How much the conversation in the window holds.
    fn said_so_far(&self) -> usize {
        match &self.stage {
            Stage::Talking(live) => live.talk.said.len(),
            _ => 0,
        }
    }

    /// Hands the owner's words on, and the pictures with them; `false` where they came to nothing, said why.
    pub(super) fn deliver(
        &mut self,
        words: String,
        pictures: Vec<Picture>,
        how: How,
        cx: &mut Context<Self>,
    ) -> bool {
        let runtime = self.runtime.clone();
        let Stage::Talking(live) = &mut self.stage else {
            self.take_in(pictures);
            self.give_back(words, cx);
            return false;
        };
        if !pictures.is_empty() && live.engine.images == Some(false) {
            let model = text::clean(live.engine.model_name());
            live.talk
                .say(tr!(model_no_images, model = model), Tone::Fault);
            self.take_in(pictures);
            self.give_back(words, cx);
            return false;
        }
        if let Some((alone, command)) = shell::owners_command(&words) {
            if live.busy() && how == How::After {
                live.wait(words, pictures);
            } else {
                // It runs beside whatever works.
                let _inside = runtime.enter();
                live.run_own(command, alone);
                self.run_clock(cx);
            }
            return true;
        }
        if let Some((name, rest)) = said::typed(&words) {
            let does = matches!(
                commands::known(name, &live.parts.skills),
                Known::Here | Known::Skill
            );
            let later = how == How::After || commands::waits(name, rest);
            if live.busy() && does && later {
                live.wait(words, pictures);
                return true;
            }
            let (name, rest) = (name.to_owned(), rest.to_owned());
            // A skill's turn takes them; what the owner put over the field meanwhile is another message's.
            let others = std::mem::replace(&mut self.pictures, pictures);
            let went = self.command(words, &name, &rest, cx);
            self.pictures.extend(others);
            return went;
        }
        // The agents may write to each other as often again.
        self.team.owner_spoke();
        // With the key its provider has now: it waits until the session has it.
        self.renew(cx);
        let Some(live) = self.live() else {
            return false;
        };
        // It goes without what a command still prints, and the owner may not think of that.
        if live.awaits_output() {
            live.talk.say(t().own_still_runs, Tone::Quiet);
        }
        // It would end before the model's first call: the words stay the owner's.
        if !live.busy() && live.budget_stops() {
            self.take_in(pictures);
            self.give_back(words, cx);
            return false;
        }
        if live.busy() {
            // A turn takes it in — words alone; Glut's own work (a summary, another model) has no ear for it.
            if how == How::After || !pictures.is_empty() || !live.interject(&words) {
                live.wait(words, pictures);
            }
            return true;
        }
        self.begin_turn(words, pictures, None, cx);
        true
    }

    /// What waits goes on, one after another, until something works again, asks, came to nothing, or shows a list the
    /// rest depends on.
    pub(super) fn go_on(&mut self, cx: &mut Context<Self>) {
        self.catch_up(cx);
        while self.asking.is_none()
            && let Stage::Talking(live) = &mut self.stage
            && !live.busy()
            && live.hold == Hold::Free
            && !live.waiting.is_empty()
            && !live.waits_for_budget()
        {
            let next = live.waiting.remove(0);
            let picks = commands::picks_model(&next.words);
            let read = shell::owners_command(&next.words).is_some_and(|(alone, _)| !alone);
            let went = self.deliver(next.words, next.pictures, How::Now, cx);
            if let Some(live) = self.live() {
                if !went {
                    live.hold = Hold::Word;
                } else if picks {
                    live.hold_for_pick();
                } else if read {
                    live.hold_for_own();
                }
            }
        }
    }

    /// Stops the owner's own command `id` in the session `of`.
    pub(crate) fn stop_own(&mut self, of: &str, id: &str, cx: &mut Context<Self>) {
        self.stop_check(id, cx);
        if let Some(live) = self.live_of(of) {
            live.stop_own(id);
            cx.notify();
        }
    }

    /// The owner's word for what stands still: it goes.
    pub(super) fn let_go(&mut self, cx: &mut Context<Self>) {
        if let Some(live) = self.live() {
            live.hold = Hold::Free;
        }
        self.go_on(cx);
        cx.notify();
    }

    /// The turn Glut ended before the model was done goes on, by the owner's word; at a spent budget it says so.
    pub(super) fn go_on_stopped(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(live) = self.live() else { return };
        if live.stopped().is_none() || live.budget_stops() {
            return;
        }
        self.deliver(session::GO_ON.to_owned(), Vec::new(), How::Now, cx);
        self.history.place.go_to_end();
    }

    /// Over the field, where Glut ended a turn before the model was done: what the owner may do about it.
    pub(super) fn stopped_over(&self, live: &Live, cx: &mut Context<Self>) -> Option<AnyElement> {
        let texts = t();
        let notice = |says| Notice::new("stopped", NoticeTone::Info, says);
        let notice = match live.stopped()? {
            Stopped::GoesOn => notice(texts.stopped_says).action(
                texts.go_on,
                cx.listener(|view, _, _, cx| view.go_on_stopped(cx)),
            ),
            Stopped::Spent => notice(texts.stopped_spent).action(
                texts.stopped_raise,
                cx.listener(|view, _, _, cx| view.write("/budget ".to_owned(), cx)),
            ),
        };
        let over = div().debug_selector(|| "stopped".into()).child(notice);
        Some(over.into_any_element())
    }

    /// Whether a turn may begin that costs something.
    ///
    /// # Errors
    ///
    /// That the session's budget is spent.
    fn may_spend(&mut self) -> Result<(), String> {
        let spent = self.live().and_then(|live| live.budget_spent());
        spent.map_or(Ok(()), Err)
    }

    /// A turn on `prompt` and its `pictures`, an `/init`'s about `guide`.
    fn begin_turn(
        &mut self,
        prompt: String,
        pictures: Vec<Picture>,
        guide: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        // It knows of the others as they stand now.
        self.sync_team(cx);
        let runtime = self.runtime.clone();
        let Some(live) = self.live() else { return };
        if !live.go(&runtime, &prompt, pictures, guide) {
            return;
        }
        // A kept session still being read is not opened over this.
        self.drop_load();
        self.run_clock(cx);
    }

    /// Draws the page every second while Glut works, or a command of the owner's.
    pub(super) fn run_clock(&mut self, cx: &mut Context<Self>) {
        self.clock = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(CLOCK).await;
                let runs = this.update(cx, |view, cx| {
                    cx.notify();
                    let runs = view.occupied() || view.works_beside();
                    if !runs {
                        view.clock = None;
                    }
                    runs
                });
                if !runs.unwrap_or_default() {
                    return;
                }
            }
        }));
        cx.notify();
    }

    pub(super) fn live(&mut self) -> Option<&mut Live> {
        match &mut self.stage {
            Stage::Talking(live) => Some(live),
            _ => None,
        }
    }

    /// A line of Glut's own in the conversation.
    pub(super) fn say(&mut self, words: impl Into<String>, tone: Tone) {
        if let Some(live) = self.live() {
            live.talk.say(words, tone);
        }
    }

    /// Runs the command `name` on `rest`, written as `words`; `false` where it came to nothing — said why, and what
    /// was written stands in the field again.
    fn command(&mut self, words: String, name: &str, rest: &str, cx: &mut Context<Self>) -> bool {
        cx.notify();
        let Some(live) = self.live() else {
            return false;
        };
        let known = commands::known(name, &live.parts.skills);
        let done = match known {
            Known::Here => self.run(commands::own(name), rest, cx),
            Known::Skill => self.skill(name, rest, cx),
            Known::Elsewhere => {
                let said = fill(t().command_elsewhere, &[("name", &name)]);
                self.say(said, Tone::Heed);
                self.give_back(words, cx);
                return false;
            }
            Known::Nothing => Err(tr!(no_command, name = text::clean(name)).to_string()),
        };
        let Err(reason) = done else { return true };
        self.say(text::clean(&reason), Tone::Fault);
        self.give_back(words, cx);
        false
    }

    fn run(&mut self, name: &str, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        match name {
            "help" => self.help(rest),
            "quit" => {
                self.quit(cx);
                Ok(())
            }
            "clear" => {
                self.clear(cx);
                Ok(())
            }
            "resume" => {
                self.show_sessions(cx);
                Ok(())
            }
            "search" => {
                self.search(rest, cx);
                Ok(())
            }
            "projects" => self.projects(rest, cx),
            "model" => {
                self.model(rest, cx);
                Ok(())
            }
            "provider" => self.provider(rest, cx),
            "login" => self.login(rest, cx),
            "mcp" => self.mcp(rest, cx),
            "plugins" => self.plugins(rest, cx),
            "clean" => self.clean(rest, cx),
            "update" => self.update(rest, cx),
            "news" => {
                self.show_about(cx);
                Ok(())
            }
            "effort" => self.effort(rest, cx),
            "route" => self.route(rest),
            "compact" | "handoff" => self.work_on(name, rest, cx),
            "init" => self.init(rest, cx),
            "skill" => self.skill_command(rest, cx),
            "secrets" => self.secrets(rest),
            "export" => self.export(rest, cx),
            "copy" => self.copy_answer(rest, cx),
            "budget" => self.budget(rest, cx),
            "theme" => self.theme(rest, cx),
            "language" => self.language(rest, cx),
            "thinking" => self.think(rest),
            "vim" => self.vim_word(rest, cx),
            "editor" => self.own_editor(rest, cx),
            "cache" => self.cache(rest, cx),
            "suggest" => self.suggest(rest),
            "ide" => self.editor_command(rest),
            "folder" if matches!(rest, "" | "add") => {
                self.folders(rest, cx);
                Ok(())
            }
            "diff" => {
                let of = match rest {
                    "" => Of::Turn,
                    "session" => Of::Session,
                    _ => return Err(tr!(no_command, name = format!("diff {rest}")).to_string()),
                };
                self.show_changes(of, cx);
                Ok(())
            }
            "rewind" => self.list_rewinds(cx),
            "steps" => {
                self.changes.folded = Some(false);
                self.show_changes(self.changes.of.clone(), cx);
                Ok(())
            }
            "notify" => self.notify(rest),
            "panel" => {
                let plan = self.overview_tab(cx) == Some(Tab::Plan);
                if plan && self.overview_stands(cx) != Stands::Not {
                    self.fold_overview(true, cx);
                } else {
                    self.show_overview(Tab::Plan, cx);
                }
                Ok(())
            }
            "agents" if rest == "stop" => {
                self.stop_agents(cx);
                Ok(())
            }
            "plan" | "agents" | "gate" | "meter" => {
                let tab = match name {
                    "plan" => Tab::Plan,
                    "agents" => Tab::Agents,
                    "gate" => Tab::Gate,
                    _ => Tab::Usage,
                };
                self.show_overview(tab, cx);
                Ok(())
            }
            "todo" => self.todo(rest, cx),
            "btw" => self.btw(rest, cx),
            "arena" => self.arena_command(rest, cx),
            "team" => self.team_command(rest, cx),
            "goal" => self.goal_command(rest, cx),
            "bg" => self.begin_behind(rest, false, cx),
            "loop" => self.loop_command(rest, cx),
            "schedule" => self.schedule_command(rest, cx),
            "show" => self.show_running(rest, cx),
            "split" => self.split(rest, cx),
            "swap" => self.swap_sides(rest, cx),
            "close" => {
                self.close_running(rest, cx);
                Ok(())
            }
            "send" => self.pass_on(rest, cx),
            "role" => self.role(rest, cx),
            "sessions" => self.windows(rest, cx),
            "name" => self.window_name(rest, cx),
            name => {
                let answer = self.live().and_then(|live| live.answer_to(name, rest));
                let said =
                    answer.unwrap_or_else(|| Err(tr!(no_command, name = name).to_string()))?;
                self.say(text::clean(&said), Tone::Quiet);
                Ok(())
            }
        }
    }

    /// `/help`, `/help <name>`.
    fn help(&mut self, about: &str) -> Result<(), String> {
        let Some(live) = self.live() else {
            return Ok(());
        };
        let mut list = commands::help(about, &live.parts.skills)
            .ok_or_else(|| tr!(help_unknown, name = text::clean(about)).to_string())?;
        if about.is_empty() {
            let keys = fill(t().help_keys, &[("keys", &SHEET_KEYS)]);
            let foot = list.foot.into_iter().chain([keys]);
            list.foot = Some(foot.collect::<Vec<_>>().join("\n\n"));
        }
        live.talk.offer(list);
        Ok(())
    }

    /// `/clear`: a new session — where nothing was sent yet, only what Glut said goes. The goal of the one left ends: it
    /// would work on where nobody looks.
    fn clear(&mut self, cx: &mut Context<Self>) {
        match self.live() {
            Some(live) if live.kept.title.is_empty() && !live.busy() => {
                live.talk = Talk::default();
                live.goal = None;
                live.kept.conversation.clear();
                live.parts.tools.documents().set(Vec::new());
                live.pending.clear();
            }
            Some(live) => {
                if live.goal.is_some() {
                    let _ = self.goal_command("stop", cx);
                }
                self.new_session(cx);
            }
            None => self.new_session(cx),
        }
    }

    /// `/resume`: the panel of the sessions, its search ready to be written in.
    pub(super) fn show_sessions(&mut self, cx: &mut Context<Self>) {
        self.page = PageKind::Conversation;
        self.fold_panel(false, cx);
        self.in_window(cx, |view, window, cx| {
            view.panel
                .update(cx, |panel, cx| panel.focus_search(window, cx));
        });
    }

    /// `/search <text>`: the kept sessions whose name or messages hold the words, newest first.
    fn search(&mut self, words: &str, cx: &mut Context<Self>) {
        if words.is_empty() {
            return self.show_sessions(cx);
        }
        let (home, words) = (self.home.clone(), words.to_owned());
        let list = cx.background_spawn(async move {
            let mut hits = Corpus::read(&home).find(&words, None, &[], &[]);
            hits.sort_by_key(|hit| std::cmp::Reverse(hit.updated));
            let of: HashMap<String, PathBuf> = roster::by_project(&home)
                .into_iter()
                .flat_map(|(project, kept)| {
                    kept.into_iter().map(move |kept| (kept.id, project.clone()))
                })
                .collect();
            let mut parts: Vec<Part> = Vec::new();
            let shown = hits
                .into_iter()
                .filter_map(|hit| Some((of.get(&hit.id)?.clone(), hit)));
            for (project, hit) in shown.take(MOST_LISTED) {
                let entry = Entry {
                    name: one_line(&hit.title),
                    about: hit.snippet.as_deref().map(one_line).unwrap_or_default(),
                    now: false,
                    does: Does::Opens {
                        find: hit.snippet.is_some().then_some(hit.find),
                        id: hit.id,
                        project: project.clone(),
                    },
                };
                let name = super::project_name(&project);
                match parts.iter_mut().find(|part| part.name == name) {
                    Some(part) => part.entries.push(entry),
                    None => parts.push(Part {
                        name,
                        entries: vec![entry],
                    }),
                }
            }
            let words = text::clean(&words);
            let title = if parts.is_empty() {
                t().search_none
            } else {
                t().search_found
            };
            List {
                title: fill(title, &[("words", &words)]),
                parts,
                foot: None,
            }
        });
        self.offer_later(list, cx);
    }

    /// `/projects`, `/projects <folder>`.
    fn projects(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let home = self.home.clone();
        let Some(live) = self.live() else {
            return Ok(());
        };
        if !rest.is_empty() {
            let folder = projects::folder_of(rest, &home, &live.parts.config.cwd)?;
            self.go(Next::Project(folder), cx);
            return Ok(());
        }
        let open = self.project.clone();
        let list = cx.background_spawn(async move {
            let entries = projects::listed(&home)
                .into_iter()
                .map(|project| Entry {
                    name: text::clean(&project.name()),
                    about: text::clean(&projects::shown_path(&project.folder, &home)),
                    now: open.as_ref() == Some(&project.folder),
                    does: Does::Runs(format!("projects {}", project.folder.display())),
                })
                .collect();
            of_one(t().projects_title, entries)
        });
        self.offer_later(list, cx);
        Ok(())
    }

    /// `/model`: every model there is, to pick by typing; `/model [<provider>] <name>`: on with that one, or with one
    /// of those whose name holds the word.
    fn model(&mut self, rest: &str, cx: &mut Context<Self>) {
        let home = self.home.clone();
        let Some(live) = self.live() else { return };
        let (engine, words) = (live.engine.clone(), rest.to_owned());
        if words.is_empty() {
            return self.choose_model_for(Target::Session, cx);
        }
        let session = live.kept.id.clone();
        let cancel = live.look_for_model();
        let found = cx.background_spawn(async move {
            let (provider, model) = models::named(&home, &engine.provider, &words);
            let fits = models::fitting(&home, &provider, &model, MOST_LISTED);
            let list = (!fits.is_empty()).then(|| List {
                title: fill(t().models_found, &[("words", &text::clean(&model))]),
                parts: vec![Part {
                    entries: model_entries(&provider, fits),
                    name: text::clean(&provider),
                }],
                foot: None,
            });
            (provider, model, list)
        });
        cx.spawn(async move |this, cx| {
            let (provider, model, list) = found.await;
            this.update(cx, |view, cx| {
                let runtime = view.runtime.clone();
                let Some(live) = view.live_of(&session) else {
                    return;
                };
                live.looked_for_model();
                match list {
                    _ if cancel.is_cancelled() => {
                        live.talk.say(tr!(stopped), Tone::Quiet);
                        live.hold = Hold::Word;
                    }
                    Some(list) => {
                        live.talk.offer(list);
                        live.hold_for_pick();
                    }
                    None => {
                        let effort = live.engine.endpoint.effort;
                        live.switch_to(&runtime, Some(provider), Some(model), effort);
                    }
                }
                if view.occupied() {
                    view.run_clock(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The models of `provider`, which names none by itself, to pick from.
    pub(super) fn choose_model(&mut self, provider: String, cx: &mut Context<Self>) {
        let home = self.home.clone();
        let list = cx.background_spawn(async move {
            let names = models::fitting(&home, &provider, "", MOST_LISTED);
            let foot = if names.is_empty() {
                tr!(models_missing, providers = text::clean(&provider)).to_string()
            } else {
                t().models_foot.to_owned()
            };
            List {
                title: tr!(provider_no_model, provider = text::clean(&provider)).to_string(),
                parts: vec![Part {
                    entries: model_entries(&provider, names),
                    name: text::clean(&provider),
                }],
                foot: Some(foot),
            }
        });
        self.offer_later(list, cx);
    }

    /// Goes on with another provider, model or thinking level.
    pub(super) fn switch(
        &mut self,
        provider: Option<String>,
        model: Option<String>,
        effort: Option<glut::Effort>,
        cx: &mut Context<Self>,
    ) {
        self.goes_on_with(cx, |live, runtime| {
            live.switch_to(runtime, provider, model, effort);
        });
    }

    /// Has the session in the window do something of its own, and draws what begins with it.
    pub(super) fn goes_on_with(
        &mut self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Live, &Handle),
    ) {
        let runtime = self.runtime.clone();
        let Some(live) = self.live() else { return };
        act(live, &runtime);
        if live.busy() {
            self.run_clock(cx);
        }
    }

    /// `/provider`, `/provider <id>`; `/provider add` and `/provider key [id]`: a new one, and another key.
    fn provider(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let (word, id) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        match word {
            "add" => {
                self.add_provider(cx);
                return Ok(());
            }
            "key" => return self.ask_key(id.trim(), cx),
            _ => {}
        }
        let Some(live) = self.live() else {
            return Ok(());
        };
        if rest.is_empty() {
            let runs = |command: String, name: String| Entry {
                name,
                about: String::new(),
                now: false,
                does: Does::Runs(command),
            };
            let mut entries: Vec<Entry> = live
                .providers
                .iter()
                .map(|id| Entry {
                    now: *id == live.engine.provider,
                    ..runs(format!("provider {id}"), text::clean(id))
                })
                .collect();
            entries.push(runs("provider add".into(), t().provider_add.to_owned()));
            live.talk.offer(List {
                foot: Some(t().providers_foot.to_owned()),
                ..of_one(t().providers_title, entries)
            });
            return Ok(());
        }
        let effort = live.engine.endpoint.effort;
        self.switch(Some(rest.to_owned()), None, effort, cx);
        Ok(())
    }

    /// `/login`: whom the owner can sign in to; `/login <id>`: signs in, or asks about signing out where they are.
    fn login(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let home = self.home.clone();
        if !rest.is_empty() {
            let id = rest.split_whitespace().next().unwrap_or_default();
            let known = login::standings(&home)
                .into_iter()
                .find(|standing| standing.id == id)
                .ok_or_else(|| fill(t().login_unknown, &[("name", &text::clean(id))]))?;
            if known.who.is_some() {
                self.ask_sign_out(known.id, cx);
            } else {
                self.sign_in(known.id, cx);
            }
            return Ok(());
        }
        let list = cx.background_spawn(async move {
            let texts = t();
            let entries = login::standings(&home)
                .into_iter()
                .map(|standing| Entry {
                    about: match (&standing.who, standing.key) {
                        (Some(who), _) => fill(texts.signed_in_as, &[("who", &text::clean(who))]),
                        (None, Some(true)) => texts.key_kept.to_owned(),
                        (None, Some(false)) => texts.key_missing.to_owned(),
                        (None, None) => texts.signed_out.to_owned(),
                    },
                    name: text::clean(&standing.id),
                    now: false,
                    does: Does::Runs(format!("login {}", standing.id)),
                })
                .collect();
            of_one(tr!(login_title), entries)
        });
        self.offer_later(list, cx);
        Ok(())
    }

    /// `/effort`, `/effort <level>`.
    fn effort(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(live) = self.live() else {
            return Ok(());
        };
        if rest.is_empty() {
            let entries = commands::levels()
                .into_iter()
                .map(|level| Entry {
                    now: false,
                    about: if level == models::DEFAULT_EFFORT {
                        tr!(effort_default_detail).to_owned()
                    } else {
                        String::new()
                    },
                    does: Does::Runs(format!("effort {level}")),
                    name: level,
                })
                .collect();
            live.talk.offer(of_one(tr!(effort_title), entries));
            return Ok(());
        }
        let level = models::level(rest)?;
        let model = live.engine.model_name().to_owned();
        self.switch(None, Some(model), level, cx);
        Ok(())
    }

    /// `/route`: from the next message on, by the new pins.
    fn route(&mut self, rest: &str) -> Result<(), String> {
        let home = self.home.clone();
        let Some(live) = self.live() else {
            return Ok(());
        };
        let engine = &mut live.engine;
        let (said, changed) = said::route(&home, &engine.provider, &engine.endpoint, rest)?;
        if changed {
            engine
                .model
                .set_routing(glut::providers::routing::kept_for_endpoint(
                    &home,
                    &engine.provider,
                    &engine.endpoint,
                ));
        }
        self.say(text::clean(&said), Tone::Quiet);
        Ok(())
    }

    /// `/compact`, `/handoff write|read`.
    fn work_on(&mut self, name: &str, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let runtime = self.runtime.clone();
        let Some(live) = self.live() else {
            return Ok(());
        };
        let _inside = runtime.enter();
        match (name, rest) {
            ("compact", _) => live.compact(),
            ("handoff", "write") => live.write_handoff(),
            ("handoff", "read") => {
                live.read_handoff()?;
                self.save(cx);
                return Ok(());
            }
            ("handoff", "") => {
                let texts = t();
                let entry = |word: &str, about: &str| Entry {
                    name: word.to_owned(),
                    about: about.to_owned(),
                    now: false,
                    does: Does::Runs(format!("handoff {word}")),
                };
                let entries = vec![
                    entry("write", texts.handoff_write_about),
                    entry("read", texts.handoff_read_about),
                ];
                live.talk.offer(of_one(texts.handoff_title, entries));
                return Ok(());
            }
            (_, word) => return Err(tr!(handoff_unknown, word = word).to_string()),
        }
        self.run_clock(cx);
        Ok(())
    }

    /// `/init`: where the folder's guide is a `CLAUDE.md` the owner is asked first.
    fn init(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        self.may_spend()?;
        let Some(live) = self.live() else {
            return Ok(());
        };
        match said::init(&live.parts, rest)? {
            said::Init::AskClaude(claude) => self.ask_owner(Question::Init(claude)),
            said::Init::Turn(prompt, guide) => {
                self.begin_turn(prompt, Vec::new(), Some(guide), cx);
            }
        }
        Ok(())
    }

    /// `/skill`, `/skill <name> <what for>`.
    fn skill_command(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let (name, words) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        if !name.is_empty() {
            return self.skill(name, words, cx);
        }
        let Some(live) = self.live() else {
            return Ok(());
        };
        match commands::skills_part(&live.parts.skills) {
            Some(part) => live.talk.offer(of_one(t().commands_skills, part.entries)),
            None => live.talk.say(tr!(no_skills), Tone::Quiet),
        }
        Ok(())
    }

    fn skill(&mut self, name: &str, words: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(live) = self.live() else {
            return Ok(());
        };
        let skills = &live.parts.skills;
        if !skills.iter().any(|(known, _)| known == name) {
            let known: Vec<&str> = skills.iter().map(|(known, _)| known.as_str()).collect();
            let known = if known.is_empty() {
                tr!(there_are_none).to_owned()
            } else {
                known.join(", ")
            };
            return Err(tr!(no_skill, name = name, known = known).to_string());
        }
        self.may_spend()?;
        let pictures = std::mem::take(&mut self.pictures);
        self.begin_turn(said::skill_prompt(name, words), pictures, None, cx);
        Ok(())
    }

    /// `/secrets`: what the model must know of a change goes with the owner's next message.
    fn secrets(&mut self, rest: &str) -> Result<(), String> {
        let Some(live) = self.live() else {
            return Ok(());
        };
        let (said, note) = said::secrets(&live.parts, rest);
        live.pending.extend(note.map(Message::user));
        let said = said?.text();
        self.say(text::clean(&said), Tone::Quiet);
        Ok(())
    }

    /// `/export`: into a file, or to the clipboard.
    fn export(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let home = self.home.clone();
        let Some(live) = self.live() else {
            return Ok(());
        };
        if live.kept.conversation.is_empty() {
            return Err(tr!(export_empty).to_string());
        }
        let asked = export::parse(rest);
        let masks = live.parts.config.masks.as_ref();
        let masking = masks.is_some_and(glut::masks::Masks::is_on);
        let said = if asked.copy {
            let whole = export::render(
                &export::of_session(&live.kept, asked.full, &home),
                export::Format::Markdown,
            );
            cx.write_to_clipboard(ClipboardItem::new_string(whole));
            if masking {
                tr!(export_copied_masked).to_owned()
            } else {
                tr!(export_copied).to_owned()
            }
        } else {
            said::export_to_file(&live.kept, &live.parts, &asked, masking)?
        };
        self.say(text::clean(&said), Tone::Fine);
        Ok(())
    }

    /// `/copy`, `/copy code`: the model's last answer onto the clipboard as it wrote it, or its last code block alone.
    fn copy_answer(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(live) = self.live() else {
            return Ok(());
        };
        let answer = live.talk.last_answer();
        let copied = match (rest, answer) {
            ("" | "code", None) => Err(tr!(copy_no_answer)),
            ("", Some(answer)) => Ok(answer.to_owned()),
            ("code", Some(answer)) => {
                glut_app::markdown::last_code_block(answer).ok_or(tr!(copy_no_code))
            }
            _ => return Err(tr!(copy_usage).to_owned()),
        };
        match copied {
            Ok(words) => {
                let count = words.chars().count();
                cx.write_to_clipboard(ClipboardItem::new_string(words));
                self.say(glut_app::texts::t().copied.of(count as u64), Tone::Fine);
            }
            Err(nothing) => self.say(nothing, Tone::Quiet),
        }
        Ok(())
    }

    /// `/budget`: what this session may spend and has, `/budget <usd|tokens>|off` sets or removes the limit.
    fn budget(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(live) = self.live() else {
            return Ok(());
        };
        let (said, changed) = live.limit(rest)?;
        // A turn's end writes it down: until then the session's file would hold neither the turn nor that it lacks it.
        let now = changed && !live.busy();
        self.say(said, if changed { Tone::Fine } else { Tone::Quiet });
        if now {
            self.save(cx);
        }
        Ok(())
    }

    /// `/theme`, `/theme papier|graphit|system`.
    fn theme(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let texts = t();
        let name = |appearance| match appearance {
            Appearance::Light => texts.theme_papier,
            Appearance::Dark => texts.theme_graphit,
            Appearance::System => texts.theme_system,
        };
        if rest.is_empty() {
            let entries = THEMES
                .iter()
                .map(|(word, appearance)| Entry {
                    name: name(*appearance).to_owned(),
                    about: String::new(),
                    now: false,
                    does: Does::Runs(format!("theme {word}")),
                })
                .collect();
            if let Some(live) = self.live() {
                live.talk.offer(of_one(tr!(theme_title), entries));
            }
            return Ok(());
        }
        let (_, appearance) = THEMES
            .iter()
            .find(|(word, _)| word.eq_ignore_ascii_case(rest))
            .ok_or_else(|| fill(texts.theme_unknown, &[("name", &text::clean(rest))]))?;
        let (appearance, said) = (*appearance, name(*appearance));
        self.in_window(cx, move |view, window, cx| {
            let look = Look {
                appearance,
                ..look::now(cx)
            };
            match look::show(look, window, cx) {
                Ok(()) => view.say(tr!(theme_set, name = said), Tone::Fine),
                Err(reason) => view.say(text::clean(&reason), Tone::Fault),
            }
            cx.notify();
        });
        Ok(())
    }

    /// `/language`, `/language <code>`: read from now on, in the menus too.
    fn language(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if rest.is_empty() {
            let entries = Lang::ALL
                .iter()
                .map(|lang| Entry {
                    name: lang.name().to_owned(),
                    about: lang.code().to_owned(),
                    now: false,
                    does: Does::Runs(format!("language {}", lang.code())),
                })
                .collect();
            if let Some(live) = self.live() {
                live.talk.offer(of_one(t().languages_title, entries));
            }
            return Ok(());
        }
        let Some(lang) = Lang::parse(rest) else {
            let known: Vec<&str> = Lang::ALL.iter().map(|lang| lang.code()).collect();
            let name = text::clean(rest);
            return Err(tr!(language_unknown, name = name, known = known.join(" ")).to_string());
        };
        match self.speak(lang, cx) {
            Ok(()) => self.say(tr!(language_set, name = lang.name()), Tone::Fine),
            Err(reason) => {
                let name = lang.name();
                self.say(
                    tr!(language_unkept, name = name, reason = reason),
                    Tone::Heed,
                );
            }
        }
        Ok(())
    }

    /// Glut speaks `lang` from now on, here at once; an error is why that is not kept for the next start.
    pub(super) fn speak(&mut self, lang: Lang, cx: &mut Context<Self>) -> Result<(), String> {
        glut_app::texts::force(lang);
        texts::tell_schimmer();
        self.shelf.speak(lang);
        menus::install(cx);
        self.in_window(cx, |view, window, cx| {
            view.offered = None;
            view.name_fields(window, cx);
            cx.refresh_windows();
        });
        prefs::set_language(&self.home, lang).map_err(|err| err.to_string())
    }

    /// `/thinking`, `/thinking off|folded|open`: how the model's thinking stands in the conversation.
    fn think(&mut self, rest: &str) -> Result<(), String> {
        let texts = t();
        let thinking = match rest {
            "" => {
                let entries = [
                    ("off", texts.thinking_off),
                    ("folded", texts.thinking_folded),
                    ("open", texts.thinking_open),
                ]
                .map(|(word, about)| Entry {
                    name: word.to_owned(),
                    about: about.to_owned(),
                    now: false,
                    does: Does::Runs(format!("thinking {word}")),
                });
                if let Some(live) = self.live() {
                    live.talk
                        .offer(of_one(texts.thinking_title, entries.into()));
                }
                return Ok(());
            }
            "off" => Thinking::Off,
            "folded" | "fold" => Thinking::Folded,
            "open" | "on" => Thinking::Open,
            word => return Err(tr!(thinking_unknown, word = text::clean(word)).to_string()),
        };
        prefs::set_thinking(&self.home, thinking)?;
        self.thinking = thinking;
        self.says_thinking();
        Ok(())
    }

    /// How the model's thinking stands from now on.
    pub(super) fn says_thinking(&mut self) {
        let texts = t();
        let said = match self.thinking {
            Thinking::Off => texts.thinking_off,
            Thinking::Folded => texts.thinking_folded,
            Thinking::Open => texts.thinking_open,
        };
        self.say(format!("{}: {said}", texts.thinking_title), Tone::Fine);
    }

    /// `/folder`: the folders beside the working one, each to be taken away, and the way to another; `/folder add`
    /// alone has the system's dialog ask which.
    fn folders(&mut self, rest: &str, cx: &mut Context<Self>) {
        let texts = t();
        let Some(live) = self.live() else { return };
        if rest.is_empty() {
            let listed = live.parts.tools.folders().list();
            let entries = listed.iter().map(|folder| Entry {
                name: text::clean(folder.shown()),
                about: texts.folder_take_away.to_owned(),
                now: false,
                does: Does::Lifts(format!("folder remove {}", folder.shown())),
            });
            let more = Entry {
                name: texts.folder_more.to_owned(),
                about: texts.folder_more_about.to_owned(),
                now: false,
                does: Does::Runs("folder add".to_owned()),
            };
            let entries = entries.chain([more]).collect();
            live.talk.offer(of_one(texts.folders_title, entries));
            return;
        }
        let (this, session) = (cx.entity().downgrade(), live.kept.id.clone());
        let pick = Pick::folder().prompt(texts.folder_add_prompt);
        files::open(&pick, cx, move |answer, cx| {
            let picked = match answer {
                Ok(paths) => paths.into_iter().flatten().next(),
                Err(err) => return panel::grave(text::clean(&err.to_string()), cx),
            };
            let Some(folder) = picked else { return };
            this.update(cx, |view, cx| view.add_folder(&session, &folder, cx))
                .ok();
        });
    }

    /// The owner chose `folder` for `session`: checked as one they typed.
    pub(super) fn add_folder(&mut self, session: &str, folder: &Path, cx: &mut Context<Self>) {
        let Some(live) = self.live_of(session) else {
            return;
        };
        let (said, tone) = match said::add_folder(&live.parts, &folder.to_string_lossy()) {
            Ok(said) => (said, Tone::Fine),
            Err(reason) => (reason, Tone::Fault),
        };
        live.talk.say(text::clean(&said), tone);
        cx.notify();
    }

    /// `/cache ping|1h|off`: how a resting session's cache is kept; alone, what there is to choose from.
    fn cache(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        if rest.is_empty() {
            let now = Prefs::load(&self.home).cache.unwrap_or_default();
            let modes = CacheMode::ALL.map(|mode| {
                let (name, about) = cache_said(mode);
                Entry {
                    name: name.to_owned(),
                    about: about.to_owned(),
                    now: mode == now,
                    does: Does::Runs(format!("cache {}", mode.label())),
                }
            });
            let compacts = warm::compacts(&self.home);
            let mut entries = Vec::from(modes);
            entries.push(Entry {
                name: t().cache_compact.to_owned(),
                about: t().cache_compact_about.to_owned(),
                now: compacts,
                does: Does::Runs(format!(
                    "cache compact {}",
                    if compacts { "off" } else { "on" }
                )),
            });
            if let Some(live) = self.live() {
                live.talk.offer(of_one(t().cache_title, entries));
            }
            return Ok(());
        }
        if let Some(on) = match rest {
            "compact on" => Some(true),
            "compact off" => Some(false),
            _ => None,
        } {
            let said = warm::set_compacts(&self.home, on)?;
            self.tell_cache(cx);
            self.say(said, Tone::Fine);
            return Ok(());
        }
        let mode = CacheMode::parse(rest)
            .ok_or_else(|| tr!(cache_now, cache = text::clean(rest)).to_string())?;
        self.keep_cache(mode, cx)?;
        let (name, about) = cache_said(mode);
        self.say(format!("{}: {name}. {about}", t().cache_title), Tone::Fine);
        Ok(())
    }

    /// `/suggest`: whether an answer is suggested after a question of the model's; one that stands goes with a change.
    fn suggest(&mut self, rest: &str) -> Result<(), String> {
        let Some(live) = self.live() else {
            return Ok(());
        };
        let said = glut_app::suggest::command(&live.parts.home, &live.engine, rest)?;
        if !rest.is_empty() {
            live.offer.clear();
        }
        self.say(said, Tone::Fine);
        Ok(())
    }

    /// Every session's cache is kept as `mode` says from now on.
    pub(super) fn keep_cache(
        &mut self,
        mode: CacheMode,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        prefs::set_cache(&self.home, mode)?;
        for live in self.lives() {
            live.cache_changed();
        }
        self.tell_cache(cx);
        Ok(())
    }

    /// How the cache is kept, for the settings.
    pub(super) fn tell_cache(&mut self, cx: &mut Context<Self>) {
        let mode = Prefs::load(&self.home).cache.unwrap_or_default();
        let compacts = warm::compacts(&self.home);
        self.settings
            .update(cx, |settings, cx| settings.know_cache(mode, compacts, cx));
    }

    /// `/notify`, `/notify on|asks|off`, `/notify after <s>`: what the system tells the owner while they look
    /// elsewhere.
    fn notify(&mut self, rest: &str) -> Result<(), String> {
        let texts = t();
        let home = self.home.clone();
        let Some(live) = self.live() else {
            return Ok(());
        };
        let kept = Prefs::load(&home);
        let choice = Choice::of(kept.notify, kept.notify_after, live.parts.notify);
        // The window's notifications are the system's: `system`, the terminal's word for those, is no other choice.
        let ways = [
            ("on", texts.notify_on_about),
            ("asks", texts.notify_asks_about),
            ("off", texts.notify_off_about),
        ];
        if rest.is_empty() {
            self.notify = Some(match notify::word(choice.when) {
                "system" => "on",
                word => word,
            });
            let entries = ways.map(|(word, about)| Entry {
                name: word.to_owned(),
                about: about.to_owned(),
                now: false,
                does: Does::Runs(format!("notify {word}")),
            });
            let list = List {
                foot: Some(fill(texts.notify_foot, &[("n", &choice.after)])),
                ..of_one(texts.notify_heading, entries.into())
            };
            if let Some(live) = self.live() {
                live.talk.offer(list);
            }
            return Ok(());
        }
        if let Some(secs) = rest.strip_prefix("after") {
            let secs: u32 = secs
                .trim()
                .parse()
                .ok()
                .filter(|secs| *secs <= notify::MAX_AFTER)
                .ok_or_else(|| tr!(notify_after_bad, most = notify::MAX_AFTER).to_string())?;
            prefs::set_notify_after(&home, secs)?;
            self.say(tr!(notify_after_set, n = secs), Tone::Fine);
            return Ok(());
        }
        let about = ways.iter().find(|(word, _)| *word == rest);
        let (Some((word, about)), Some(when)) = (about, notify::parse(rest)) else {
            return Err(fill(texts.notify_unknown, &[("word", &text::clean(rest))]));
        };
        prefs::set_notify(&home, when)?;
        self.notify = Some(word);
        self.say(format!("{}: {about}", texts.notify_heading), Tone::Fine);
        Ok(())
    }

    /// The commands that would choose what is in use already: their entries wear the mark, in an older list too.
    pub(super) fn in_use(&self, live: &Live, cx: &App) -> Vec<String> {
        let engine = &live.engine;
        let effort = engine.endpoint.effort;
        let effort = effort.map_or(models::DEFAULT_EFFORT.to_owned(), |level| level.to_string());
        let appearance = look::now(cx).appearance;
        let theme = THEMES.iter().find(|(_, theme)| *theme == appearance);
        let thinking = match self.thinking {
            Thinking::Off => "off",
            Thinking::Folded => "folded",
            Thinking::Open => "open",
        };
        [
            Some(format!("model {} {}", engine.provider, engine.model_name())),
            Some(format!("provider {}", engine.provider)),
            Some(format!("effort {effort}")),
            theme.map(|(word, _)| format!("theme {word}")),
            Some(format!("language {}", glut::lang::current().code())),
            Some(format!("thinking {thinking}")),
            self.settings
                .read(cx)
                .editor()
                .map(|editor| format!("editor {editor}")),
            self.notify.map(|word| format!("notify {word}")),
        ]
        .into_iter()
        .flatten()
        .chain(
            live.parts
                .tools
                .folders()
                .list()
                .iter()
                .map(|folder| format!("folder remove {}", folder.shown())),
        )
        .collect()
    }

    /// Puts a list into the conversation once it is made — into this session's alone.
    pub(super) fn offer_later(&mut self, list: Task<List>, cx: &mut Context<Self>) {
        let Some(session) = self.live().map(|live| live.kept.id.clone()) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let list = list.await;
            this.update(cx, |view, cx| {
                if let Some(live) = view.live_of(&session) {
                    live.talk.offer(list);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The owner picked an entry of a list in the session `of`: what it does is meant for that one, so the window goes
    /// there first.
    pub(crate) fn pick(&mut self, of: Option<&str>, does: Does, cx: &mut Context<Self>) {
        if let Some(of) = of.filter(|of| self.shown_session().is_none_or(|kept| kept.id != *of)) {
            self.go_there(of, cx);
            if self.shown_session().is_none_or(|kept| kept.id != of) {
                return;
            }
        }
        match does {
            Does::Runs(line) | Does::Lifts(line) => {
                self.deliver(format!("/{line}"), Vec::new(), How::Now, cx);
                cx.notify();
            }
            Does::Writes(words) => self.write(words, cx),
            Does::Opens { id, project, find } => self.go(Next::Session { id, project, find }, cx),
            Does::Gives { provider, model } => self.give_model(provider, model, cx),
            Does::Rewinds { mark, prompt } => self.ask_rewind(mark, prompt, cx),
        }
    }

    /// Does `act` with the window, once what is under way with it is done.
    pub(super) fn in_window(
        &self,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let (this, window) = (cx.entity().downgrade(), self.window);
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, cx| {
                    this.update(cx, |view, cx| act(view, window, cx)).ok();
                })
                .ok();
        });
    }

    /// `words` stand in the field again, before what is written there meanwhile.
    pub(super) fn give_back(&mut self, words: String, cx: &mut Context<Self>) {
        self.changes_field(Due::Gives(words), cx);
    }

    /// Writes the beginning of a command into the field: in place of one that stands there, before a message.
    pub(super) fn write(&mut self, words: String, cx: &mut Context<Self>) {
        self.in_window(cx, move |view, window, cx| {
            let written = view.input.read(cx).value();
            if said::typed(&written).is_some() || written.trim() == "/" {
                view.input
                    .update(cx, |field, cx| field.set_value("", window, cx));
            }
            view.put(&words, "", window, cx);
            view.vim_writes_on();
        });
    }

    /// Puts `words` before what stands in the field, `joint` between them, the cursor after them.
    pub(super) fn put(
        &mut self,
        words: &str,
        joint: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input.update(cx, |field, cx| {
            let joint = if field.value().trim().is_empty() {
                ""
            } else {
                joint
            };
            field.set_selected_range(0..0, cx);
            field.insert(format!("{words}{joint}"), window, cx);
            field.set_selected_range(words.len()..words.len(), cx);
        });
        // A picture over the page keeps the keys: the field is out of sight.
        if !self.behind_picture() {
            self.input.focus_handle(cx).focus(window, cx);
        }
    }

    /// A word that begins with `/` or `@` is being written in the field, or none any more.
    pub(super) fn asked_for(&mut self, ask: Option<ChatAsk>, cx: &mut Context<Self>) {
        if ask.is_none()
            && let Some((_, files)) = &self.found
        {
            let field = self.input.read(cx);
            let written = &field.value()[..field.cursor()];
            let chosen = files.iter().find(|path| {
                let before = written.strip_suffix(' ');
                let before = before.and_then(|written| written.strip_suffix(path.as_str()));
                before.is_some_and(|written| written.ends_with('@'))
            });
            if let Some(path) = chosen.cloned() {
                self.chose_file(&path, cx);
            }
        }
        // A command stands at the very beginning; anywhere else a `/` is one of a path.
        self.ask = ask.filter(|ask| ask.sign != '/' || ask.at == 0);
        self.fit_files();
        if self.ask.as_ref().is_some_and(|ask| ask.sign == '@') {
            self.list_files(cx);
        }
        cx.notify();
    }

    /// Finds the files the word after `@` may mean, of those listed.
    fn fit_files(&mut self) {
        let folder = match &self.stage {
            Stage::Talking(live) => Some(&live.parts.config.cwd),
            _ => None,
        };
        let files = self
            .files
            .as_ref()
            .filter(|files| Some(&files.folder) == folder);
        if let (Some(ask), Some(files)) = (&self.ask, files)
            && ask.sign == '@'
        {
            self.found = Some((ask.clone(), commands::files(&ask.word, &files.names)));
        } else if self.ask.is_none() {
            self.found = None;
        }
    }

    /// The files of the session's folder, for a picture.
    #[cfg(feature = "shots")]
    pub(super) fn know_files(&mut self, names: Vec<String>) {
        let folder = self.live().map(|live| live.parts.config.cwd.clone());
        self.files = folder.map(|folder| Files {
            folder,
            listed: Instant::now(),
            names: Arc::new(names),
        });
    }

    /// Lists the session's folder for `@`, unless that was done a moment ago or is under way.
    fn list_files(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.live().map(|live| live.parts.config.cwd.clone()) else {
            return;
        };
        let fresh = self
            .files
            .as_ref()
            .is_some_and(|files| files.folder == folder && files.listed.elapsed() < FILES_FRESH);
        if fresh || self.listing.as_ref() == Some(&folder) {
            return;
        }
        self.listing = Some(folder.clone());
        let listed = cx.background_spawn({
            let folder = folder.clone();
            async move { finder::files(&folder) }
        });
        cx.spawn(async move |this, cx| {
            let (names, more) = listed.await;
            let names = Arc::new(names);
            this.update(cx, |view, cx| {
                // Said once for a folder, or a file that is there would seem not to be.
                let first = view
                    .files
                    .as_ref()
                    .is_none_or(|files| files.folder != folder);
                if more && first {
                    let said = fill(t().files_more, &[("n", &names.len())]);
                    view.say(said, Tone::Heed);
                }
                if view.listing.as_ref() == Some(&folder) {
                    view.listing = None;
                }
                view.files = Some(Files {
                    folder,
                    listed: Instant::now(),
                    names,
                });
                view.fit_files();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// What the field suggests now, and for what it was found.
    pub(super) fn suggestions(&self, cx: &App) -> (Option<ChatAsk>, Vec<ChatSuggestion>) {
        match (&self.ask, &self.stage) {
            // What the arrows brought back is not being written: they go on, not through a list. Nor is anything while
            // letters are commands.
            _ if self.brought_back(cx) || self.vim_commands() => (None, Vec::new()),
            (Some(ask), Stage::Talking(live)) if ask.sign == '/' => (
                Some(ask.clone()),
                commands::suggestions(&ask.word, &live.parts.skills),
            ),
            (Some(_), _) => match &self.found {
                Some((ask, files)) => (
                    Some(ask.clone()),
                    files.iter().map(|path| commands::file(path)).collect(),
                ),
                None => (None, Vec::new()),
            },
            (None, _) => (None, Vec::new()),
        }
    }

    /// What is written in the field changed: what it still expects is worked out anew.
    pub(super) fn typed(&mut self, cx: &mut Context<Self>) {
        let written = self.input.read(cx).value();
        if self.list_left.as_ref().is_some_and(|left| *left != written) {
            // The list over the field is another one now: Escape closes that first too.
            self.list_left = None;
        }
        self.still_along(cx);
        let hint = match &self.stage {
            Stage::Talking(live) => {
                let roles = live.parts.config.agents.list().iter();
                let names = Names {
                    providers: &live.providers,
                    roles: roles.map(|role| role.name.clone()).collect(),
                    agents: self.receivers(),
                    plans: super::plans::plan_names(&self.home),
                    servers: {
                        let servers = live.parts.tools.servers().list().into_iter();
                        servers.map(|server| server.entry.name).collect()
                    },
                };
                commands::hint(&written, &live.parts.skills, &names)
            }
            _ => None,
        };
        let own = shell::owners_command(&written).map(|(alone, _)| alone);
        if (&hint, own) != (&self.hint, self.own) {
            (self.hint, self.own) = (hint, own);
            cx.notify();
        }
    }

    /// What waits until the work under way is done, over the field.
    pub(super) fn waiting(&self, live: &Live, cx: &mut Context<Self>) -> Vec<ChatQueued> {
        let texts = t();
        live.waiting
            .iter()
            .map(|waiting| {
                let number = waiting.number;
                let (back, away) = (cx.entity().downgrade(), cx.entity().downgrade());
                ChatQueued::new(("waiting", number), shown_waiting(waiting, Some(live)))
                    .on_take_back(texts.take_back, move |window, cx| {
                        back.update(cx, |view, cx| view.taken_back(number, window, cx))
                            .ok();
                    })
                    .on_remove(texts.queue_drop, move |_, cx| {
                        away.update(cx, |view, cx| {
                            view.unwait(number);
                            cx.notify();
                        })
                        .ok();
                    })
            })
            .collect()
    }

    fn unwait(&mut self, number: u64) -> Option<Waiting> {
        let waiting = &mut self.live()?.waiting;
        let at = waiting
            .iter()
            .position(|waiting| waiting.number == number)?;
        Some(waiting.remove(at))
    }

    /// What waited as `number` stands in the field again, as the row said it: its own words take that place, and its
    /// pictures stand over the field.
    fn taken_back(&mut self, number: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(waiting) = self.unwait(number) else {
            return;
        };
        let shown = match &self.stage {
            Stage::Talking(live) => Some(&**live),
            _ => None,
        };
        let said = shown_waiting(&waiting, shown);
        if said != waiting.words {
            self.input.update(cx, |field, cx| {
                let written = field.value();
                if let Some(rest) = written.strip_prefix(said.as_str()) {
                    let words = format!("{}{rest}", waiting.words);
                    let end = waiting.words.len();
                    field.set_value(words, window, cx);
                    field.set_selected_range(end..end, cx);
                }
            });
        }
        self.take_in(waiting.pictures);
        self.typed(cx);
        cx.notify();
    }

    /// The owner's answer to `/init`'s question: `Some(true)` moves the `CLAUDE.md`, `Some(false)` keeps it, `None`
    /// does nothing now.
    pub(super) fn init_answer(&mut self, moves: Option<bool>, cx: &mut Context<Self>) {
        let Some(Question::Init(claude)) = self.asking.take() else {
            return;
        };
        if let Some(moves) = moves
            && let Some(live) = self.live()
        {
            match said::init_with(&live.parts, &claude, moves) {
                Ok((prompt, guide)) => self.begin_turn(prompt, Vec::new(), Some(guide), cx),
                Err(reason) => self.say(text::clean(&reason), Tone::Fault),
            }
        }
        self.go_on(cx);
        cx.notify();
    }

    /// The owner's answer to what looks like a secret in their message: `Some(true)` sends it masked, `Some(false)` as
    /// it is, `None` puts it back into the field.
    pub(super) fn secrets_answer(&mut self, masked: Option<bool>, cx: &mut Context<Self>) {
        let Some(Question::Secrets { words, how, .. }) = self.asking.take() else {
            return;
        };
        let masks = self
            .live()
            .and_then(|live| live.parts.config.masks.clone())
            .filter(|_| masked == Some(true));
        let words = match (masked, masks) {
            (None, _) => {
                self.give_back(words, cx);
                None
            }
            (Some(_), Some(masks)) => Some(masks.mask(&words, session::YOUR_MESSAGE).text),
            (Some(_), None) => Some(words),
        };
        if let Some(words) = words {
            self.hand_on(words, how, cx);
        }
        self.go_on(cx);
        cx.notify();
    }

    /// Esc, or a press beside the question: no answer — but the second press of a double click on the key that sent the
    /// message is none.
    fn wave_away(&mut self, cx: &mut Context<Self>) {
        if !self.dialog.settled() {
            return;
        }
        match &self.asking {
            Some(Question::Init(_)) => self.init_answer(None, cx),
            Some(Question::Secrets { .. }) => self.secrets_answer(None, cx),
            Some(Question::Link(_)) => self.link_answer(false, cx),
            Some(Question::Step(_)) => self.step_answer(false, cx),
            Some(Question::Rewind(_)) => self.rewind_answer(false, cx),
            Some(Question::BranchFiles(_)) => self.branch_answer(None, cx),
            Some(Question::DropTodos) => self.drop_todos_answer(false, cx),
            Some(Question::DropMarks) => self.drop_marks_answer(false, cx),
            Some(Question::Close(_)) => self.close_answer(false, cx),
            Some(Question::More(_)) => self.more_answer(false, cx),
            Some(Question::Tree(_)) => self.tree_answer(false, cx),
            Some(Question::DropPlan(_)) => self.drop_plan_answer(false, cx),
            Some(Question::AllowInPlan(_)) => self.allow_in_plan_answer(false, cx),
            Some(Question::TakeArena(_)) => self.take_answer(false, cx),
            Some(Question::PutBackArena) => self.put_back_answer(false, cx),
            Some(Question::EndArena) => self.end_answer(false, cx),
            Some(Question::Clears(_)) => self.clears_answer(false, cx),
            Some(Question::EndsTeam(_)) => self.ends_team_answer(false, cx),
            None => {}
        }
    }

    /// A link of the session `of` was clicked: a file in its folders opens beside the conversation.
    pub(crate) fn follow_link(&mut self, of: &str, address: &str, cx: &mut Context<Self>) {
        match Spot::read(address) {
            Some(spot) => self.open_file(of, spot.into(), cx),
            None => self.ask_link(address, cx),
        }
    }

    /// A link the model wrote was clicked. What it says and where it leads are the model's words both: the owner sees
    /// the whole address before a page of it opens, and nothing else but a page of the web does.
    pub(crate) fn ask_link(&mut self, address: &str, cx: &mut Context<Self>) {
        let shown = text::revealed(address.trim());
        let scheme = address
            .trim()
            .split_once("://")
            .map(|(scheme, _)| scheme.to_ascii_lowercase());
        if !matches!(scheme.as_deref(), Some("http" | "https")) {
            panel::light(fill(t().link_not_web, &[("address", &shown)]), cx);
        } else if self.asking.is_none() && !self.quitting {
            self.ask_owner(Question::Link(address.trim().to_owned()));
        }
        cx.notify();
    }

    pub(super) fn link_answer(&mut self, open: bool, cx: &mut Context<Self>) {
        let Some(Question::Link(address)) = self.asking.take() else {
            return;
        };
        if open {
            cx.open_url(&address);
        }
        cx.notify();
    }

    /// The question Glut asks before something the owner wrote goes on.
    pub(super) fn question_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let texts = t();
        let view = cx.entity().downgrade();
        let dialog = match self.asking.as_ref()? {
            Question::Init(claude) => {
                let about = format!(
                    "{}\n\n{}",
                    fill(texts.init_about, &[("name", &text::clean(claude))]),
                    tr!(init_claude_yes_detail)
                );
                Dialog::new("init", texts.init_title)
                    .body(about)
                    .key(
                        Key::new("init-no", texts.init_no)
                            .on_click(Self::on_yes(cx, |view, cx| {
                                view.init_answer(Some(false), cx)
                            })),
                    )
                    .key(
                        Key::new("init-yes", texts.init_yes)
                            .primary()
                            .on_click(Self::on_yes(cx, |view, cx| {
                                view.init_answer(Some(true), cx)
                            })),
                    )
                    .open(true)
                    .on_close(move |_, cx| {
                        view.update(cx, |view, cx| view.wave_away(cx)).ok();
                    })
            }
            Question::Secrets { kinds, .. } => Dialog::new("secrets", texts.secrets_title)
                .body(fill(texts.secrets_about, &[("kinds", &kinds.join(", "))]))
                .key(
                    Key::new("secrets-back", texts.secrets_back)
                        .on_click(cx.listener(|view, _, _, cx| view.secrets_answer(None, cx))),
                )
                .key(
                    Key::new("secrets-as-is", texts.secrets_as_is)
                        .on_click(Self::on_yes(cx, |view, cx| {
                            view.secrets_answer(Some(false), cx)
                        })),
                )
                .key(
                    Key::new("secrets-masked", texts.secrets_masked)
                        .primary()
                        .on_click(Self::on_yes(cx, |view, cx| {
                            view.secrets_answer(Some(true), cx)
                        })),
                )
                .open(true)
                .on_close(move |_, cx| {
                    view.update(cx, |view, cx| view.wave_away(cx)).ok();
                }),
            Question::Rewind(asked) => {
                self.rewind_dialog(asked, cx)
                    .open(true)
                    .on_close(move |_, cx| {
                        view.update(cx, |view, cx| view.wave_away(cx)).ok();
                    })
            }
            Question::BranchFiles(_) => {
                Self::branch_dialog(cx).open(true).on_close(move |_, cx| {
                    view.update(cx, |view, cx| view.wave_away(cx)).ok();
                })
            }
            Question::DropMarks => Self::drop_marks_dialog(cx)
                .open(true)
                .on_close(move |_, cx| {
                    view.update(cx, |view, cx| view.wave_away(cx)).ok();
                }),
            Question::DropTodos => self
                .drop_todos_dialog(cx)
                .open(true)
                .on_close(move |_, cx| {
                    view.update(cx, |view, cx| view.wave_away(cx)).ok();
                }),
            Question::Close(id) => self.close_dialog(id, cx).open(true).on_close(move |_, cx| {
                view.update(cx, |view, cx| view.wave_away(cx)).ok();
            }),
            Question::More(_) => self.more_dialog(cx).open(true).on_close(move |_, cx| {
                view.update(cx, |view, cx| view.wave_away(cx)).ok();
            }),
            Question::DropPlan(name) => {
                let dialog = self.drop_plan_dialog(name, cx);
                dialog.open(true).on_close(move |_, cx| {
                    view.update(cx, |view, cx| view.wave_away(cx)).ok();
                })
            }
            Question::AllowInPlan(asked) => {
                let dialog = self.allow_in_plan_dialog(asked, cx);
                dialog.open(true).on_close(move |_, cx| {
                    view.update(cx, |view, cx| view.wave_away(cx)).ok();
                })
            }
            Question::TakeArena(offered) => {
                let dialog = self.take_dialog_of(offered, cx);
                dialog.open(true).on_close(move |_, cx| {
                    view.update(cx, |view, cx| view.wave_away(cx)).ok();
                })
            }
            Question::Clears(clears) => {
                let dialog = self.clears_dialog(clears, cx);
                dialog.open(true).on_close(move |_, cx| {
                    view.update(cx, |view, cx| view.wave_away(cx)).ok();
                })
            }
            Question::EndsTeam(_) => {
                Self::ends_team_dialog(cx)
                    .open(true)
                    .on_close(move |_, cx| {
                        view.update(cx, |view, cx| view.wave_away(cx)).ok();
                    })
            }
            Question::PutBackArena => self.put_back_dialog(cx).open(true).on_close(move |_, cx| {
                view.update(cx, |view, cx| view.wave_away(cx)).ok();
            }),
            Question::EndArena => self.end_arena_dialog(cx).open(true).on_close(move |_, cx| {
                view.update(cx, |view, cx| view.wave_away(cx)).ok();
            }),
            Question::Tree(leaves) => {
                let dialog = self.tree_dialog(leaves, cx);
                dialog.open(true).on_close(move |_, cx| {
                    view.update(cx, |view, cx| view.wave_away(cx)).ok();
                })
            }
            Question::Step(step) => Dialog::new(
                "step",
                fill(texts.changes_restore_title, &[("n", &step.turn)]),
            )
            .body(texts.changes_restore_about)
            .key(
                Key::new("step-no", texts.cancel)
                    .on_click(cx.listener(|view, _, _, cx| view.step_answer(false, cx))),
            )
            .key(
                Key::new("step-yes", texts.changes_restore_yes)
                    .primary()
                    .on_click(Self::on_yes(cx, |view, cx| view.step_answer(true, cx))),
            )
            .open(true)
            .on_close(move |_, cx| {
                view.update(cx, |view, cx| view.wave_away(cx)).ok();
            }),
            Question::Link(address) => {
                // The host first and apart: a long address hides where it leads.
                let host = glut::mcp::elicit::host_of(address);
                let about = format!("{}\n\n{}", text::revealed(&host), text::revealed(address));
                Dialog::new("link", texts.link_title)
                    .body(about)
                    .key(
                        Key::new("link-stay", texts.link_stay)
                            .on_click(cx.listener(|view, _, _, cx| view.link_answer(false, cx))),
                    )
                    .key(
                        Key::new("link-open", texts.link_open)
                            .primary()
                            .on_click(Self::on_yes(cx, |view, cx| view.link_answer(true, cx))),
                    )
                    .open(true)
                    .on_close(move |_, cx| {
                        view.update(cx, |view, cx| view.wave_away(cx)).ok();
                    })
            }
        };
        Some(dialog.into_any_element())
    }
}

/// A list whose entries need no names over them.
pub(super) fn of_one(title: &str, entries: Vec<Entry>) -> List {
    List {
        title: title.to_owned(),
        parts: vec![Part {
            name: String::new(),
            entries,
        }],
        foot: None,
    }
}

fn model_entries(provider: &str, names: Vec<String>) -> Vec<Entry> {
    names
        .into_iter()
        .map(|model| Entry {
            now: false,
            about: String::new(),
            does: Does::Runs(format!("model {provider} {model}")),
            name: text::clean(&model),
        })
        .collect()
}

fn one_line(words: &str) -> String {
    text::clean(words).replace('\n', " ")
}
