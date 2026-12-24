//! The plans' page (T60b): what the owner has Glut do while no window is open. A plan is made and changed in a form,
//! run, stopped, held or deleted by a key, and what a run was refused is let from its record. Whatever asks launchd or
//! systemd, or reads the records, does so off the window's thread; a run is a process of its own.

mod form;
mod page;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use chrono::Utc;
use glut::Mode;
use glut_app::schedule::{self, Agents, News, Plan, Record, Refusal};
use glut_app::scheduled::{self, Making};
use glut_app::text::{self, Tone};
use glut_app::{projects, tr};
use gpui_kit::{AppContext as _, Context};
use schimmer::parts::{Dialog, Key, Toast, show_toast};

use super::commands::Question;
use super::{GlutWindow, PageKind};
use crate::panel::{self, Asked};
use crate::plans::{self, About, Fields};
use crate::texts::{fill, t};

/// How often the page reads the plans while it shows, and how often an open window looks for runs that ended.
const READS_EVERY: Duration = Duration::from_secs(2);
const NEWS_EVERY: Duration = Duration::from_secs(15);
/// The most runs that are told one by one when they end together.
const MOST_TOLD: usize = 3;
/// How much of a name that is no plan's is said back, in cells.
const NAME_CELLS: usize = 60;

/// What a plan was refused, and how far the owner is about to let it go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Allowing {
    pub plan: String,
    pub refusal: Refusal,
    /// Which of the refusal's allowances: the narrowest first.
    pub reach: usize,
}

/// What starts plans for a window nobody looks at — a test's, a picture's —: nothing.
struct Nothing;

impl Agents for Nothing {
    fn start(&self, _label: &str, _file: &Path) -> Result<(), String> {
        Ok(())
    }

    fn stop(&self, _label: &str) {}
}

/// How plans are started: by the system at their times, and by the owner now.
#[derive(Clone, Copy)]
pub struct Starts {
    pub agents: &'static (dyn Agents + Sync),
    pub now: fn(&str) -> Result<(), String>,
}

impl Starts {
    /// Nothing starts.
    pub fn nothing() -> Self {
        Self {
            agents: &Nothing,
            now: |_| Ok(()),
        }
    }

    /// As this system does it.
    pub fn system() -> Self {
        Self {
            agents: schedule::system(),
            now: scheduled::run_beside,
        }
    }
}

/// A plan somebody might want, to begin with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Idea {
    Morning,
    Night,
    Week,
}

impl Idea {
    pub(super) const ALL: [Self; 3] = [Self::Morning, Self::Night, Self::Week];

    /// Its title, and the task it writes.
    pub(super) fn said(self) -> (&'static str, &'static str) {
        let texts = t();
        match self {
            Self::Morning => (texts.idea_morning, texts.idea_morning_task),
            Self::Night => (texts.idea_night, texts.idea_night_task),
            Self::Week => (texts.idea_week, texts.idea_week_task),
        }
    }

    fn fill(self, fields: &mut Fields) {
        fields.task = self.said().1.to_owned();
        let weekdays = std::array::from_fn(|day| day < 5);
        (fields.time, fields.days, fields.mode) = match self {
            Self::Morning => ((8, 0), weekdays, Mode::Plan),
            // Tests run in the sandbox: nothing else would let them.
            Self::Night => ((2, 0), [true; 7], Mode::Auto),
            Self::Week => ((9, 0), std::array::from_fn(|day| day == 0), Mode::Plan),
        };
    }
}

impl GlutWindow {
    /// Reads the plans now, and anew as long as their page shows.
    pub(super) fn watch_plans(&mut self, cx: &mut Context<Self>) {
        self.plans.watch = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok(home) = this.read_with(cx, |view, _| view.home.clone()) else {
                    return;
                };
                let read = cx.background_spawn(async move { plans::read(&home, Utc::now()) });
                let list = read.await.map(Rc::new);
                let goes = this.update(cx, |view, cx| view.know_plans(list, cx));
                if !goes.unwrap_or_default() {
                    return;
                }
                cx.background_executor().timer(READS_EVERY).await;
            }
        }));
    }

    /// The plans as they were just read; whether to read them again.
    pub(super) fn know_plans(
        &mut self,
        list: Result<Rc<Vec<plans::Listed>>, String>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.plans.list.as_ref() != Some(&list) {
            self.plans.list = Some(list);
            if let Some(name) = self.plans.orphans(cx) {
                panel::grave(fill(t().plan_gone, &[("name", &name)]), cx);
            }
            cx.notify();
        }
        self.page == PageKind::Plans
    }

    /// Looks for runs that ended, for as long as the window is open.
    pub(super) fn watch_runs(&mut self, cx: &mut Context<Self>) {
        self.plans.news = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok((home, mut seen)) =
                    this.update(cx, |view, _| (view.home.clone(), view.plans.seen.take()))
                else {
                    return;
                };
                let look = cx.background_spawn(async move {
                    let news = schedule::news(&mut seen, &home, Utc::now());
                    (seen, news)
                });
                let (seen, news) = look.await;
                let told = this.update(cx, |view, cx| {
                    view.plans.seen = seen;
                    if let Some(news) = news {
                        view.tell_runs(news, cx);
                    }
                });
                if told.is_err() {
                    return;
                }
                cx.background_executor().timer(NEWS_EVERY).await;
            }
        }));
    }

    /// Says what ran while no window was open, or a run that ended just now — where its page does not show it anyway.
    pub(super) fn tell_runs(&mut self, news: News, cx: &mut Context<Self>) {
        let mut seen = None;
        if self.page == PageKind::Plans {
            self.watch_plans(cx);
            seen = self.plans.shown().map(|listed| listed.plan.name);
        }
        for told in runs_told(&news) {
            if seen.as_ref() != Some(&told.name) {
                self.say_run(told, cx);
            }
        }
    }

    fn say_run(&self, told: Told, cx: &mut Context<Self>) {
        let Told { said, grave, name } = told;
        let view = cx.entity().downgrade();
        let toast = Toast::new(said, t().dismiss).key(t().behind_look, move |_, cx| {
            view.update(cx, |view, cx| view.show_plan(&name, cx)).ok();
        });
        show_toast(if grave { toast.grave() } else { toast }, cx);
    }

    /// The plan `name` on its page.
    pub(super) fn show_plan(&mut self, name: &str, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) {
            return;
        }
        self.plans.show(name);
        self.turn_to(PageKind::Plans, cx);
    }

    /// The form of a new plan — the one begun, if there is one —, `idea` written in it.
    pub(super) fn new_plan(&mut self, idea: Option<Idea>, cx: &mut Context<Self>) {
        if idea.is_none() && self.plans.has_form(&None) {
            self.plans.making = true;
            cx.notify();
            return;
        }
        let mut fields = Fields::new(&self.home, self.project.clone());
        if let Some(idea) = idea {
            idea.fill(&mut fields);
        }
        self.begin_plan(None, fields, cx);
    }

    /// The form in which the plan `name` is changed.
    pub(super) fn change_plan(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(listed) = self.plans.get(name) {
            let fields = Fields::of(&listed.plan);
            self.begin_plan(Some(name.to_owned()), fields, cx);
        }
    }

    /// The form's plan is kept, where nothing in it is wrong; the system is asked beside the window.
    pub(super) fn keep_plan(&mut self, cx: &mut Context<Self>) {
        let taken = |view: &Self, name: &str| view.plans.get(name).is_some();
        self.read_form(cx);
        let Some(form) = self.plans.form().filter(|form| !form.keeping) else {
            return;
        };
        let about = form.about.clone();
        // What the plan was when its form was opened, as the form says it: only what differs from it is the owner's.
        let began = form.begun.plan().ok().or_else(|| {
            let kept = self.plans.get(about.as_deref()?)?;
            Some(kept.plan)
        });
        let counts = form.plan.is_some();
        let plan = match form.fields.plan() {
            Ok(plan) if about.is_none() && taken(self, &plan.name) => {
                let said = fill(t().plan_name_taken, &[("name", &plan.name)]);
                Err((plans::Field::Name, said))
            }
            said => said,
        };
        let plan = match plan {
            Ok(plan) => plan,
            Err(fault) => {
                let hidden = match fault.0 {
                    plans::Field::Allow | plans::Field::Deny => true,
                    plans::Field::Tokens => !counts,
                    _ => false,
                };
                if let Some(form) = self.plans.form_mut() {
                    form.more |= hidden;
                    form.fault = Some(fault);
                }
                return cx.notify();
            }
        };
        if let Some(form) = self.plans.form_mut() {
            (form.keeping, form.fault) = (true, None);
        }
        let making = match (&about, began) {
            (Some(_), Some(began)) => Making::Change(Box::new(began)),
            (Some(_), None) => Making::Change(Box::new(plan.clone())),
            (None, _) => Making::New,
        };
        let (home, agents) = (self.home.clone(), self.starts.agents);
        let kept = cx.background_spawn(async move { scheduled::keep(&home, plan, making, agents) });
        cx.spawn(async move |this, cx| {
            let kept = kept.await;
            this.update(cx, |view, cx| view.plan_kept(&about, kept, cx))
                .ok();
        })
        .detach();
        cx.notify();
    }

    /// The system took the plan, or did not.
    fn plan_kept(
        &mut self,
        about: &About,
        kept: Result<scheduled::Kept, String>,
        cx: &mut Context<Self>,
    ) {
        match kept {
            Ok(kept) => {
                // The owner may have gone to another meanwhile: it is not taken from them.
                let here = self.plans.is_about(about);
                self.plans.done(about);
                if here {
                    self.plans.show(&kept.plan.name);
                }
                if let Some(note) = kept.note {
                    self.plans.said = Some((kept.plan.name, Ok(note)));
                }
            }
            Err(reason) => self.plans.fail(about, text::clean(&reason)),
        }
        self.watch_plans(cx);
        cx.notify();
    }

    /// The form the page shows goes, and what was written in it.
    pub(super) fn drop_form(&mut self, cx: &mut Context<Self>) {
        if let Some(about) = self.plans.form().map(|form| form.about.clone()) {
            self.plans.done(&about);
            // The field that had the keys goes with it.
            self.in_window(cx, |view, window, cx| view.focus.focus(window, cx));
            cx.notify();
        }
    }

    /// Has something done to the plan `name` beside the window; what comes of it is said at the plan.
    fn do_to_plan(
        &mut self,
        name: &str,
        act: impl FnOnce(PathBuf, &str) -> Result<Option<String>, String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.plans.is_busy(name) {
            return;
        }
        self.plans.work_on(name, true);
        self.plans.said = None;
        let (home, of) = (self.home.clone(), name.to_owned());
        let done = cx.background_spawn(async move { act(home, &of) });
        let name = name.to_owned();
        cx.spawn(async move |this, cx| {
            let done = done.await;
            this.update(cx, |view, cx| {
                view.plans.work_on(&name, false);
                view.plans.said = match done {
                    Ok(said) => said.map(|said| (name, Ok(said))),
                    Err(reason) => Some((name, Err(text::clean(&reason)))),
                };
                view.watch_plans(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The plan `name` runs now, beside Glut.
    pub(super) fn run_plan(&mut self, name: &str, cx: &mut Context<Self>) {
        let now = self.starts.now;
        let act = move |_, name: &str| now(name).map(|()| Some(t().plan_begins.to_owned()));
        self.do_to_plan(name, act, cx);
    }

    pub(super) fn stop_plan(&mut self, name: &str, cx: &mut Context<Self>) {
        let act = |home: PathBuf, name: &str| {
            schedule::stop(&home, name).map(|goes| goes.then(|| t().plan_stops.to_owned()))
        };
        self.do_to_plan(name, act, cx);
    }

    pub(super) fn hold_plan(&mut self, name: &str, paused: bool, cx: &mut Context<Self>) {
        let agents = self.starts.agents;
        let act = move |home: PathBuf, name: &str| {
            scheduled::hold(&home, name, paused, agents).map(|_| None)
        };
        self.do_to_plan(name, act, cx);
    }

    /// What the owner lets the plan `name` do from now on, by a refusal of its record.
    pub(super) fn allow_in_plan(&mut self, name: &str, rules: Vec<String>, cx: &mut Context<Self>) {
        let act = move |home: PathBuf, name: &str| {
            scheduled::allow(&home, name, &rules)?;
            let rules = text::clean(&rules.join(", "));
            Ok(Some(fill(t().plan_allows_now, &[("rules", &rules)])))
        };
        self.do_to_plan(name, act, cx);
    }

    /// Asks what a refusal of the plan `name` lets from now on: the owner sees every rule before the yes.
    pub(super) fn ask_allow_in_plan(
        &mut self,
        name: &str,
        refusal: Refusal,
        cx: &mut Context<Self>,
    ) {
        if refusal.allows.is_empty() || self.behind_dialog(cx) {
            return;
        }
        self.ask_owner(Question::AllowInPlan(Box::new(Allowing {
            plan: name.to_owned(),
            refusal,
            reach: 0,
        })));
        cx.notify();
    }

    pub(super) fn allow_in_plan_dialog(&self, asked: &Allowing, cx: &mut Context<Self>) -> Dialog {
        let texts = t();
        Dialog::new(
            "plan-allow",
            fill(texts.run_allow_title, &[("name", &asked.plan)]),
        )
        .body(self.allow_in_plan_body(asked, cx))
        .key(
            Key::new("plan-allow-no", texts.cancel)
                .on_click(cx.listener(|view, _, _, cx| view.allow_in_plan_answer(false, cx))),
        )
        .key(
            self.yes_once_read("plan-allow-yes", texts.run_allow_yes, cx, |view, cx| {
                view.allow_in_plan_answer(true, cx)
            }),
        )
    }

    pub(super) fn allow_in_plan_answer(&mut self, allow: bool, cx: &mut Context<Self>) {
        let Some(Question::AllowInPlan(asked)) = self.asking.take() else {
            return;
        };
        if let Some(allows) = asked.refusal.allows.get(asked.reach).filter(|_| allow) {
            self.allow_in_plan(&asked.plan, allows.rules.clone(), cx);
        }
        cx.notify();
    }

    pub(super) fn ask_drop_plan(&mut self, name: &str, cx: &mut Context<Self>) {
        if !self.behind_dialog(cx) {
            self.ask_owner(Question::DropPlan(name.to_owned()));
            cx.notify();
        }
    }

    pub(super) fn drop_plan_dialog(&self, name: &str, cx: &mut Context<Self>) -> Dialog {
        let texts = t();
        let goes = self
            .plans
            .get(name)
            .is_some_and(|plan| plan.going.is_some());
        let about = match goes {
            true => format!("{}\n\n{}", texts.plan_drop_about, texts.plan_drop_goes),
            false => texts.plan_drop_about.to_owned(),
        };
        Dialog::new("plan-drop", fill(texts.plan_drop_title, &[("name", &name)]))
            .body(about)
            .key(
                Key::new("plan-drop-no", texts.cancel)
                    .on_click(cx.listener(|view, _, _, cx| view.drop_plan_answer(false, cx))),
            )
            .key(
                Key::new("plan-drop-yes", texts.plan_drop)
                    .grave()
                    .on_click(Self::on_yes(cx, |view, cx| view.drop_plan_answer(true, cx))),
            )
    }

    pub(super) fn drop_plan_answer(&mut self, drop: bool, cx: &mut Context<Self>) {
        let Some(Question::DropPlan(name)) = self.asking.take() else {
            return;
        };
        if drop {
            self.plans.done(&Some(name.clone()));
            let agents = self.starts.agents;
            let act = move |home: PathBuf, name: &str| {
                scheduled::remove(&home, name, agents).map(|_| None)
            };
            self.do_to_plan(&name, act, cx);
        }
        cx.notify();
    }

    /// The session a run kept, in the window.
    fn open_run(&mut self, plan: &Plan, session: String, cx: &mut Context<Self>) {
        if self.behind_dialog(cx) {
            return;
        }
        let project = projects::of(&plan.folder, &self.home).project;
        let asked = Asked::Open {
            id: session,
            project,
            find: None,
        };
        self.in_window(cx, move |view, window, cx| {
            view.asked_by_panel(asked, window, cx);
        });
    }

    /// The loops of this window, by their sessions' ids: their names, and how each stands.
    fn loops_here(&self, cx: &Context<Self>) -> Vec<(String, String, String)> {
        let loops = self
            .each_live()
            .filter_map(|live| Some((live, live.looping.as_ref()?)));
        loops
            .map(|(live, looping)| {
                let name = self.name_of(live, cx);
                (live.kept.id.clone(), name, super::loops::standing(looping))
            })
            .collect()
    }

    /// `/schedule`: the page alone; `list`, `add …`, and `run|stop|pause|resume|remove <name>` as in the terminal.
    pub(super) fn schedule_command(
        &mut self,
        rest: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let (what, words) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let words = words.trim();
        let known = |view: &Self| -> Result<String, String> {
            let plans = schedule::Schedules::load(&view.home)?;
            let plan = plans.get(words).ok_or_else(|| {
                let name = text::cut(&text::clean(words), NAME_CELLS);
                fill(t().plan_unknown, &[("name", &name)])
            })?;
            Ok(plan.name.clone())
        };
        match (what, words) {
            ("", _) => self.turn_to(PageKind::Plans, cx),
            ("list", "") => {
                let said = scheduled::list(&self.home)?;
                self.say(said, Tone::Quiet);
            }
            ("add", words) if !words.is_empty() => self.add_plan(words.to_owned(), cx),
            ("run", name) if !name.is_empty() => {
                let name = known(self)?;
                self.show_plan(&name, cx);
                self.run_plan(&name, cx);
            }
            ("stop", name) if !name.is_empty() => {
                let said = scheduled::stop(&self.home, &known(self)?)?;
                self.say(text::sentence(&said), Tone::Quiet);
            }
            ("pause" | "resume", name) if !name.is_empty() => {
                let name = known(self)?;
                self.show_plan(&name, cx);
                self.hold_plan(&name, what == "pause", cx);
            }
            ("remove", name) if !name.is_empty() => {
                let name = known(self)?;
                self.show_plan(&name, cx);
                self.ask_drop_plan(&name, cx);
            }
            _ => return Err(t().schedule_how.to_owned()),
        }
        Ok(())
    }

    /// `/schedule add`: made beside the window, in the session's folder; what came of it stands in the conversation.
    fn add_plan(&mut self, words: String, cx: &mut Context<Self>) {
        let super::Stage::Talking(live) = &self.stage else {
            return;
        };
        let (id, here) = (live.kept.id.clone(), live.folder.clone());
        let (home, agents) = (self.home.clone(), self.starts.agents);
        let line = words.clone();
        let made =
            cx.background_spawn(async move { scheduled::add_line(&home, &line, &here, agents) });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            this.update(cx, |view, cx| {
                let failed = made.is_err();
                let (said, tone) = match made {
                    Ok(said) => (said, Tone::Quiet),
                    Err(reason) => (text::sentence(&reason), Tone::Fault),
                };
                match view.live_of(&id) {
                    Some(live) => live.talk.say(said, tone),
                    None if failed => panel::grave(said, cx),
                    None => {}
                }
                if failed && view.shown_session().is_some_and(|kept| kept.id == id) {
                    view.give_back(format!("/schedule add {words}"), cx);
                }
                view.watch_plans(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// What the owner is told of runs, and the plan to look at.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Told {
    pub said: String,
    /// One of them did not go well.
    pub grave: bool,
    pub name: String,
}

/// `news` in words: those of a closed window in one, as those that end together where they are many.
pub(super) fn runs_told(news: &News) -> Vec<Told> {
    let texts = t();
    match news {
        News::Since(told) => {
            // The one to look at first is one that did not go well.
            let wanted = told.iter().find(|(.., outcome)| !outcome.well());
            let grave = wanted.is_some();
            let Some((name, ..)) = wanted.or(told.first()) else {
                return Vec::new();
            };
            let runs: Vec<String> = told
                .iter()
                .map(|(name, n, outcome)| {
                    tr!(runs_since_one, name = name, n = n, outcome = outcome.said())
                })
                .collect();
            vec![Told {
                said: fill(texts.plans_since, &[("runs", &runs.join(", "))]),
                grave,
                name: name.clone(),
            }]
        }
        News::Ended(ended) if ended.len() > MOST_TOLD => {
            let wanted = ended.iter().find(|(_, run)| !run.outcome.well());
            let grave = wanted.is_some();
            let name = wanted.or(ended.last()).map(|(name, _)| name.clone());
            vec![Told {
                said: fill(texts.plans_ended, &[("n", &ended.len())]),
                grave,
                name: name.unwrap_or_default(),
            }]
        }
        News::Ended(ended) => {
            let one = |(name, run): &(String, Record)| {
                let how = run.outcome.said();
                Told {
                    said: fill(texts.plan_ended, &[("name", name), ("how", &how)]),
                    grave: !run.outcome.well(),
                    name: name.clone(),
                }
            };
            ended.iter().map(one).collect()
        }
    }
}

/// The names of the owner's plans, for the words after `/schedule run` and its like.
pub(super) fn plan_names(home: &Path) -> Vec<String> {
    let plans = schedule::Schedules::load(home).map(|schedules| schedules.plans);
    let plans = plans.unwrap_or_default().into_iter();
    plans.map(|plan| plan.name).collect()
}
