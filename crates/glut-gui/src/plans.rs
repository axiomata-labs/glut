//! The owner's plans (T60b) as the window has them: read from their files with their last runs, and a form in which one
//! is made or changed. What the page shows of them and what its keys do is the window's (`window/plans.rs`).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use chrono::{DateTime, Local, Utc};
use glut::Mode;
use glut::providers::Providers;
use glut_app::schedule::{self, Outcome, Plan, Record, Schedules, Seen, When};
use glut_app::{looping, projects, tr};
use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::{App, Entity, Subscription, Task};

use crate::texts::{fill, t};

/// How many of its last runs a plan shows.
const SHOWN_RUNS: usize = 10;
const MINUTES_OF_HOUR: u32 = 60;
const MINUTES_OF_DAY: u32 = 24 * MINUTES_OF_HOUR;
/// A new plan's time, unless the owner says another.
const MORNING: (u32, u32) = (8, 0);

/// A plan as the page shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub plan: Plan,
    /// Its last runs, the newest first.
    pub runs: Vec<Record>,
    /// Since when a run of it goes on now.
    pub going: Option<DateTime<Utc>>,
    pub next: Option<DateTime<Utc>>,
}

/// The owner's plans in `home`, by their names.
///
/// # Errors
///
/// Why their file cannot be read.
pub fn read(home: &Path, now: DateTime<Utc>) -> Result<Vec<Listed>, String> {
    let mut plans = Schedules::load(home)?.plans;
    plans.sort_by(|one, other| one.name.cmp(&other.name));
    let listed = plans.into_iter().map(|plan| {
        let runs = schedule::runs(home, &plan.name);
        let next = plan.next(schedule::last_timed(&runs), now);
        Listed {
            going: schedule::running(home, &plan.name),
            next,
            runs: runs.into_iter().rev().take(SHOWN_RUNS).collect(),
            plan,
        }
    });
    Ok(listed.collect())
}

/// How a plan stands, for its sign in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Going,
    Paused,
    /// Its last run did not do what it was there for.
    Failed,
    Well,
}

impl Listed {
    pub fn standing(&self) -> Standing {
        // One skipped says nothing of the plan: the run before still went on.
        let last = self.runs.iter().find(|run| run.outcome != Outcome::Skipped);
        if self.going.is_some() {
            Standing::Going
        } else if self.plan.paused {
            Standing::Paused
        } else if last.is_some_and(|run| !run.outcome.well()) {
            Standing::Failed
        } else {
            Standing::Well
        }
    }
}

/// When a plan runs, in words: "every day at 07:00", "Mon–Fri at 07:00", "every 2 hours".
pub fn when_said(when: &When) -> String {
    let texts = t();
    match when {
        When::At { hour, minute, days } => {
            let time = clock(*hour, *minute);
            if days.is_empty() || days.len() == 7 {
                fill(texts.plan_daily, &[("time", &time)])
            } else {
                fill(
                    texts.plan_on_days,
                    &[("days", &days_said(days)), ("time", &time)],
                )
            }
        }
        When::Every { minutes } => match *minutes {
            MINUTES_OF_HOUR => texts.plan_hourly.to_owned(),
            minutes if minutes > MINUTES_OF_DAY && minutes % MINUTES_OF_DAY == 0 => {
                fill(texts.plan_every_days, &[("n", &(minutes / MINUTES_OF_DAY))])
            }
            minutes if minutes % MINUTES_OF_HOUR == 0 => fill(
                texts.plan_every_hours,
                &[("n", &(minutes / MINUTES_OF_HOUR))],
            ),
            minutes => fill(texts.plan_every_minutes, &[("n", &minutes)]),
        },
    }
}

/// The days of the week, Monday first, short.
pub fn day_names() -> [&'static str; 7] {
    let mut names = t().plan_days.split(' ');
    std::array::from_fn(|_| names.next().unwrap_or_default())
}

/// `days`, those of a run of three or more by its ends: "Mon–Fri, Sun".
fn days_said(days: &[u32]) -> String {
    let names = day_names();
    let name = |day: u32| names[(day as usize + 6) % 7];
    let mut parts = Vec::new();
    for run in days.chunk_by(|day, next| *next == day + 1) {
        match run {
            [first, _, .., last] => parts.push(format!("{}–{}", name(*first), name(*last))),
            few => parts.extend(few.iter().map(|day| name(*day).to_owned())),
        }
    }
    parts.join(", ")
}

/// A time of day as the owner's system writes it.
fn clock(hour: u32, minute: u32) -> String {
    schimmer::formats::current().time(hour, minute)
}

/// A time near `now`: "today, 07:00", "tomorrow, 07:00", "Mon 28/12, 07:00".
pub fn time_said(then: DateTime<Utc>, now: DateTime<Utc>) -> String {
    use chrono::{Datelike as _, Timelike as _};
    let texts = t();
    let (then, today) = (
        then.with_timezone(&Local),
        now.with_timezone(&Local).date_naive(),
    );
    let day = then.date_naive();
    let time = clock(then.hour(), then.minute());
    let day = match (day - today).num_days() {
        0 => texts.plan_today.to_owned(),
        1 => texts.plan_tomorrow.to_owned(),
        -1 => texts.plan_yesterday.to_owned(),
        _ => {
            let name = day_names()[day.weekday().num_days_from_monday() as usize];
            format!("{name} {}", schimmer::formats::current().date(day))
        }
    };
    format!("{day}, {time}")
}

/// What a form is about: the plan of this name, or a new one.
pub type About = Option<String>;

/// The plans' page.
pub struct Plans {
    /// `None` until they were read once.
    pub list: Option<Result<Rc<Vec<Listed>>, String>>,
    /// The plan the owner chose; the first one until they do, or once it is gone.
    chosen: Option<String>,
    /// A new plan's form is chosen, not a plan.
    pub making: bool,
    /// Every form begun: a plan looked at meanwhile takes nothing written away.
    forms: Vec<PlanForm>,
    /// The plans something is being done to, launchd asked for it.
    busy: Vec<String>,
    /// What came of something done to a plan, by its name.
    pub said: Option<(String, Result<String, String>)>,
    /// The run whose details are open: `None` until the owner opened or closed one.
    opened: Option<(String, Option<DateTime<Utc>>)>,
    /// The owner folded the list's slab, or opened it; until then the window's width says.
    pub folded: Option<bool>,
    /// What was told of the runs so far.
    pub seen: Option<Seen>,
    /// Reads them anew while their page shows.
    pub watch: Option<Task<()>>,
    /// Looks for runs that ended, as long as the window is open.
    pub news: Option<Task<()>>,
}

impl Plans {
    pub fn new() -> Self {
        Self {
            list: None,
            chosen: None,
            making: false,
            forms: Vec::new(),
            busy: Vec::new(),
            said: None,
            opened: None,
            folded: None,
            seen: None,
            watch: None,
            news: None,
        }
    }

    /// Those that were read.
    pub fn listed(&self) -> Rc<Vec<Listed>> {
        match &self.list {
            Some(Ok(list)) => Rc::clone(list),
            _ => Rc::default(),
        }
    }

    pub fn get(&self, name: &str) -> Option<Listed> {
        self.listed()
            .iter()
            .find(|listed| listed.plan.name == name)
            .cloned()
    }

    /// The plan the page shows; `None` while a new one is made, and where there is none.
    pub fn shown(&self) -> Option<Listed> {
        if self.making {
            return None;
        }
        let chosen = self.chosen.as_deref().and_then(|name| self.get(name));
        chosen.or_else(|| self.listed().first().cloned())
    }

    /// Shows the plan `name`; what came of something done to another is said no more.
    pub fn show(&mut self, name: &str) {
        self.making = false;
        self.chosen = Some(name.to_owned());
        self.said.take_if(|(about, _)| about != name);
    }

    /// Every form that was begun, whatever the page shows.
    pub fn forms(&self) -> &[PlanForm] {
        &self.forms
    }

    /// The form of what the page shows, if one was begun.
    pub fn form(&self) -> Option<&PlanForm> {
        let about = self.about()?;
        self.forms.iter().find(|form| form.about == about)
    }

    pub fn form_mut(&mut self) -> Option<&mut PlanForm> {
        let about = self.about()?;
        self.forms.iter_mut().find(|form| form.about == about)
    }

    fn about(&self) -> Option<About> {
        if self.making {
            return Some(None);
        }
        self.shown().map(|listed| Some(listed.plan.name))
    }

    /// Begins `form`, in the place of one about the same.
    pub fn begin(&mut self, form: PlanForm) {
        self.forms.retain(|other| other.about != form.about);
        self.making = form.about.is_none();
        if let Some(name) = &form.about {
            self.chosen = Some(name.clone());
        }
        self.forms.push(form);
    }

    /// The form about `about` is done with; a new plan's gives way to the plans.
    pub fn done(&mut self, about: &About) {
        self.forms.retain(|form| form.about != *about);
        if about.is_none() {
            self.making = false;
        }
    }

    /// Whether the page shows what `about` is about.
    pub fn is_about(&self, about: &About) -> bool {
        self.about().as_ref() == Some(about)
    }

    /// The form about `about` could not be kept: why.
    pub fn fail(&mut self, about: &About, reason: String) {
        if let Some(form) = self.forms.iter_mut().find(|form| form.about == *about) {
            (form.keeping, form.fault) = (false, Some((Field::All, reason)));
        }
    }

    /// Whether the owner wrote something in a form that was not kept yet.
    pub fn holds_words(&self, cx: &App) -> bool {
        self.forms.iter().any(|form| form.is_written(cx))
    }

    /// The forms of plans that are not there any more, deleted elsewhere while they were changed: one something was
    /// written in becomes a new plan's — its old name is handed back —, another goes. Where a new plan is being
    /// written already, it waits until that one is done.
    pub fn orphans(&mut self, cx: &App) -> Option<String> {
        let Some(Ok(list)) = self.list.clone() else {
            return None;
        };
        let there = |about: &About| {
            let known = |name: &String| list.iter().any(|listed| listed.plan.name == *name);
            about.as_ref().is_none_or(known)
        };
        self.forms
            .retain(|form| there(&form.about) || form.keeping || form.is_written(cx));
        if self.has_form(&None) {
            return None;
        }
        let form = self
            .forms
            .iter_mut()
            .find(|form| !there(&form.about) && !form.keeping)?;
        form.fields = form.read(cx);
        form.named = true;
        let name = form.about.take()?;
        self.making |= self.chosen.as_ref() == Some(&name);
        Some(name)
    }

    pub fn has_form(&self, about: &About) -> bool {
        self.forms.iter().any(|form| form.about == *about)
    }

    pub fn is_busy(&self, name: &str) -> bool {
        self.busy.iter().any(|busy| busy == name)
    }

    /// Something is done to the plan `name` from now on, or no longer.
    pub fn work_on(&mut self, name: &str, works: bool) {
        self.busy.retain(|busy| busy != name);
        if works {
            self.busy.push(name.to_owned());
        }
    }

    /// Whether the details of `run` of the plan `listed` are open: the newest run's that did not go well, until the
    /// owner says otherwise.
    pub fn is_open(&self, listed: &Listed, run: &Record) -> bool {
        match &self.opened {
            Some((name, opened)) if *name == listed.plan.name => *opened == Some(run.started),
            _ => {
                let newest = listed.runs.first();
                let tells = |run: &Record| !run.outcome.well() || !run.refusals.is_empty();
                newest.is_some_and(|newest| newest.started == run.started && tells(run))
            }
        }
    }

    pub fn open_run(&mut self, name: &str, run: Option<DateTime<Utc>>) {
        self.opened = Some((name.to_owned(), run));
    }
}

/// A plan being written.
pub struct PlanForm {
    pub about: About,
    pub fields: Fields,
    /// As they were when it was opened.
    pub begun: Fields,
    pub inputs: Inputs,
    /// The name is the owner's own; until then it follows the task.
    pub named: bool,
    /// What is wrong, and where.
    pub fault: Option<(Field, String)>,
    /// Rules and further folders are shown.
    pub more: bool,
    /// It is being kept: launchd is asked.
    pub keeping: bool,
    /// The folders of the owner's projects, to pick from.
    pub projects: Vec<PathBuf>,
    /// The subscription its provider is, if it is one: its runs count tokens.
    pub plan: Option<&'static glut::providers::catalog::Known>,
    pub _written: Vec<Subscription>,
}

impl PlanForm {
    /// Its fields with what is typed in them now.
    pub fn read(&self, cx: &App) -> Fields {
        let inputs = &self.inputs;
        let line = |field: &Entity<InputState>| field.read(cx).value().to_string();
        let lines = |field: &Entity<TextareaState>| field.read(cx).value().to_string();
        let mut fields = self.fields.clone();
        if self.about.is_none() {
            fields.name = line(&inputs.name);
        }
        fields.task = lines(&inputs.task);
        fields.every = line(&inputs.every);
        fields.usd = line(&inputs.usd);
        fields.minutes = line(&inputs.minutes);
        fields.tokens = line(&inputs.tokens);
        fields.allow = lines(&inputs.allow);
        fields.deny = lines(&inputs.deny);
        let time = inputs.time.read(cx).time();
        fields.time = (
            u32::from(time.hour().unsigned_abs()),
            u32::from(time.minute().unsigned_abs()),
        );
        fields
    }

    /// Whether anything in it is other than it was when it was opened.
    pub fn is_written(&self, cx: &App) -> bool {
        let mut fields = self.read(cx);
        if !self.named {
            // A new plan's name follows its task.
            fields.name.clone_from(&self.begun.name);
        }
        fields != self.begun
    }
}

/// The fields of a form that are typed in.
pub struct Inputs {
    pub task: Entity<TextareaState>,
    pub name: Entity<InputState>,
    pub time: Entity<gpui_kit::base::TimeFieldState>,
    pub every: Entity<InputState>,
    pub usd: Entity<InputState>,
    pub minutes: Entity<InputState>,
    pub tokens: Entity<InputState>,
    pub allow: Entity<TextareaState>,
    pub deny: Entity<TextareaState>,
}

/// A part of the form something can be wrong with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Task,
    Name,
    When,
    Folder,
    Model,
    Usd,
    Minutes,
    Tokens,
    Allow,
    Deny,
    /// The plan as a whole, or the system that would start it.
    All,
}

/// The unit of an interval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Minutes,
    Hours,
    Days,
}

impl Unit {
    pub const ALL: [Self; 3] = [Self::Minutes, Self::Hours, Self::Days];

    pub fn name(self) -> &'static str {
        match self {
            Self::Minutes => t().unit_minutes,
            Self::Hours => t().unit_hours,
            Self::Days => t().unit_days,
        }
    }

    fn minutes(self) -> u32 {
        match self {
            Self::Minutes => 1,
            Self::Hours => MINUTES_OF_HOUR,
            Self::Days => MINUTES_OF_DAY,
        }
    }
}

/// What a form says, as the owner wrote and chose it.
#[derive(Debug, Clone, PartialEq)]
pub struct Fields {
    pub name: String,
    pub task: String,
    /// At a time of day; else every so often.
    pub timed: bool,
    pub time: (u32, u32),
    /// Monday first.
    pub days: [bool; 7],
    pub every: String,
    pub unit: Unit,
    pub folder: Option<PathBuf>,
    /// The provider and the model.
    pub engine: Option<(String, String)>,
    pub mode: Mode,
    pub usd: String,
    pub minutes: String,
    pub tokens: String,
    /// The rules, one a line.
    pub allow: String,
    pub deny: String,
    /// The folders beside its own.
    pub folders: Vec<String>,
}

impl Fields {
    /// A new plan's: in `folder`, on the model new sessions begin with.
    pub fn new(home: &Path, folder: Option<PathBuf>) -> Self {
        let engine = Providers::load(home).ok().and_then(|list| {
            let (id, entry) = list.pick(None).ok()?;
            Some((id.to_owned(), entry.model.clone()?))
        });
        Self {
            name: String::new(),
            task: String::new(),
            timed: true,
            time: MORNING,
            days: [true; 7],
            every: "1".into(),
            unit: Unit::Hours,
            folder,
            engine,
            mode: Mode::Default,
            usd: number_said(schedule::DEFAULT_MAX_USD),
            minutes: schedule::DEFAULT_MAX_MINUTES.to_string(),
            tokens: tokens_said(schedule::DEFAULT_MAX_TOKENS),
            allow: String::new(),
            deny: String::new(),
            folders: Vec::new(),
        }
    }

    /// What `plan` says.
    pub fn of(plan: &Plan) -> Self {
        let mut fields = Self {
            name: plan.name.clone(),
            task: plan.task.clone(),
            timed: true,
            time: MORNING,
            days: [true; 7],
            every: "1".into(),
            unit: Unit::Hours,
            folder: Some(plan.folder.clone()),
            engine: Some((plan.provider.clone(), plan.model.clone())),
            mode: plan.mode,
            usd: number_said(plan.max_usd),
            minutes: plan.max_minutes.to_string(),
            tokens: tokens_said(plan.max_tokens.unwrap_or(schedule::DEFAULT_MAX_TOKENS)),
            allow: plan.allow.join("\n"),
            deny: plan.deny.join("\n"),
            folders: plan.folders.clone(),
        };
        match &plan.when {
            When::At { hour, minute, days } => {
                fields.time = (*hour, *minute);
                if !days.is_empty() {
                    fields.days = std::array::from_fn(|at| days.contains(&(at as u32 + 1)));
                }
            }
            When::Every { minutes } => {
                fields.timed = false;
                let fits = |unit: &Unit| minutes % unit.minutes() == 0;
                fields.unit = Unit::ALL
                    .into_iter()
                    .rev()
                    .find(fits)
                    .unwrap_or(Unit::Minutes);
                fields.every = (minutes / fields.unit.minutes()).to_string();
            }
        }
        fields
    }

    /// When it runs.
    ///
    /// # Errors
    ///
    /// No day, or an interval no plan has.
    pub fn when(&self) -> Result<When, String> {
        if self.timed {
            let (hour, minute) = self.time;
            let days: Vec<u32> = (1..=7).filter(|day| self.days[*day as usize - 1]).collect();
            return match days.len() {
                0 => Err(t().plan_no_day.to_owned()),
                7 => Ok(When::At {
                    hour,
                    minute,
                    days: Vec::new(),
                }),
                _ => Ok(When::At { hour, minute, days }),
            };
        }
        let every = self.every.trim().parse::<u32>().ok();
        every
            .and_then(|every| every.checked_mul(self.unit.minutes()))
            .filter(|minutes| schedule::usable_every(*minutes))
            .map(|minutes| When::Every { minutes })
            .ok_or_else(|| t().plan_every_bad.to_owned())
    }

    /// The plan it says.
    ///
    /// # Errors
    ///
    /// The first thing wrong, and where: the form shows it there.
    pub fn plan(&self) -> Result<Plan, (Field, String)> {
        let task = self.task.trim().to_owned();
        if task.is_empty() {
            return Err((Field::Task, t().plan_no_task.to_owned()));
        }
        schedule::check_task(&task).map_err(|reason| (Field::Task, reason))?;
        let name = self.name.trim().to_owned();
        schedule::check_name(&name).map_err(|reason| (Field::Name, reason))?;
        let when = self.when().map_err(|reason| (Field::When, reason))?;
        let folder = self
            .folder
            .clone()
            .ok_or_else(|| (Field::Folder, t().plan_no_folder.to_owned()))?;
        let (provider, model) = self
            .engine
            .clone()
            .ok_or_else(|| (Field::Model, t().plan_no_model.to_owned()))?;
        let rules = |written: &str, field: Field| -> Result<Vec<String>, (Field, String)> {
            let mut rules: Vec<String> = Vec::new();
            for rule in written
                .lines()
                .map(str::trim)
                .filter(|rule| !rule.is_empty())
            {
                glut::Rule::parse(rule).map_err(|reason| {
                    let said = tr!(schedule_rule_bad, rule = rule, reason = reason);
                    (field, said.to_string())
                })?;
                if !rules.iter().any(|known| known == rule) {
                    rules.push(rule.to_owned());
                }
            }
            Ok(rules)
        };
        let max_usd = sum_read(&self.usd).map_err(|reason| (Field::Usd, reason.to_owned()))?;
        let max_minutes = self.minutes.trim().parse::<u32>().ok();
        let max_minutes = max_minutes
            .filter(|minutes| schedule::usable_minutes(*minutes))
            .ok_or_else(|| (Field::Minutes, t().plan_minutes_bad.to_owned()))?;
        let max_tokens = looping::count(self.tokens.trim())
            .ok_or_else(|| (Field::Tokens, t().plan_tokens_bad.to_owned()))?;
        let plan = Plan {
            name,
            folder,
            task,
            when,
            provider,
            model,
            mode: self.mode,
            allow: rules(&self.allow, Field::Allow)?,
            deny: rules(&self.deny, Field::Deny)?,
            folders: self.folders.clone(),
            max_usd,
            max_minutes,
            max_tokens: Some(max_tokens).filter(|tokens| *tokens != schedule::DEFAULT_MAX_TOKENS),
            paused: false,
            path: String::new(),
            changed: Utc::now(),
        };
        plan.check().map_err(|reason| (Field::All, reason))?;
        Ok(plan)
    }
}

/// A sum as it is written to be read back: `1`, `2.5`.
fn number_said(number: f64) -> String {
    let said = format!("{number}");
    if may_be_thousands(&said) {
        said + "0"
    } else {
        said
    }
}

/// Whether `written` is a thousand to one reader and one to another: `1.000`, `12.500`.
fn may_be_thousands(written: &str) -> bool {
    written
        .split_once('.')
        .is_some_and(|(whole, part)| part.len() == 3 && !matches!(whole, "" | "0"))
}

/// `written` with a point where the owner's keyboard has a comma or a full-width sign, and plain digits: what a field
/// for a number holds.
pub fn number_typed(written: &str) -> String {
    written
        .chars()
        .map(|sign| match sign {
            ',' | '，' | '．' | '。' => '.',
            '０'..='９' => {
                char::from_digit(u32::from(sign) - u32::from('０'), 10).unwrap_or(sign)
            }
            sign => sign,
        })
        .collect()
}

/// A sum as the owner wrote it, with a comma or a point.
fn sum_read(written: &str) -> Result<f64, &'static str> {
    let written = number_typed(written.trim());
    if may_be_thousands(&written) {
        return Err(t().plan_usd_unclear);
    }
    let sum = written.parse().ok();
    sum.filter(|usd| schedule::usable_usd(*usd))
        .ok_or(t().plan_usd_bad)
}

/// A count of tokens, short only where nothing of it is lost: `1M`, `1234567`.
fn tokens_said(tokens: u64) -> String {
    let short = looping::tokens_shown(tokens);
    if looping::count(&short) == Some(tokens) {
        short
    } else {
        tokens.to_string()
    }
}

/// The folders of the owner's projects that are there, the last used first.
pub fn folders(home: &Path) -> Vec<PathBuf> {
    projects::listed(home)
        .into_iter()
        .filter(|project| !project.gone)
        .map(|project| project.folder)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use glut_app::schedule::{self, When};

    use super::{Field, Fields, Unit, days_said, when_said};

    fn fields() -> Fields {
        let folder = crate::live::tests::full("/projects/app");
        let mut fields = Fields::new(Path::new("/nowhere"), Some(folder));
        fields.engine = Some(("local".into(), "qwen".into()));
        fields.task = "run the tests".into();
        fields.name = "tests".into();
        fields
    }

    #[test]
    fn a_form_says_the_plan_it_was_filled_from() {
        let mut plan = schedule::sample("tests");
        for when in [
            When::At {
                hour: 7,
                minute: 5,
                days: vec![1, 2, 5],
            },
            When::At {
                hour: 0,
                minute: 0,
                days: Vec::new(),
            },
            When::Every { minutes: 90 },
            When::Every { minutes: 120 },
            When::Every { minutes: 2 * 1440 },
        ] {
            plan.when = when;
            plan.allow = vec!["Bash(cargo test:*)".into()];
            plan.max_usd = 2.125;
            plan.max_tokens = Some(1_234_567);
            let said = Fields::of(&plan).plan().expect("it is a plan");
            assert_eq!(said.when, plan.when);
            assert_eq!(
                (&said.name, &said.task, &said.folder, said.mode),
                (&plan.name, &plan.task, &plan.folder, plan.mode)
            );
            assert_eq!((said.allow, said.max_usd), (plan.allow.clone(), 2.125));
            assert_eq!(said.max_tokens, plan.max_tokens);
        }
        let hours = Fields::of(&schedule::Plan {
            when: When::Every { minutes: 120 },
            ..plan
        });
        assert_eq!((hours.every.as_str(), hours.unit), ("2", Unit::Hours));
    }

    #[test]
    fn what_is_wrong_is_said_where_it_stands() {
        type Change = fn(&mut Fields);
        let wrong: [(Change, Field); 10] = [
            (|fields| fields.task = " ".into(), Field::Task),
            (|fields| fields.task = "/clear".into(), Field::Task),
            (|fields| fields.name = "Über alles".into(), Field::Name),
            (|fields| fields.days = [false; 7], Field::When),
            (|fields| fields.folder = None, Field::Folder),
            (|fields| fields.engine = None, Field::Model),
            (|fields| fields.usd = "0".into(), Field::Usd),
            (|fields| fields.minutes = "a while".into(), Field::Minutes),
            (|fields| fields.allow = "Bash(".into(), Field::Allow),
            (|fields| fields.deny = "Bash(".into(), Field::Deny),
        ];
        assert!(fields().plan().is_ok());
        for (change, field) in wrong {
            let mut fields = fields();
            change(&mut fields);
            let said = fields.plan().expect_err("it is wrong");
            assert_eq!(said.0, field, "{}", said.1);
            assert!(!said.1.is_empty());
        }
        for (written, sum) in [("2,5", Some(2.5)), ("0.125", Some(0.125)), ("1.000", None)] {
            let mut comma = fields();
            comma.usd = written.into();
            let plan = comma.plan().ok();
            assert_eq!(plan.map(|plan| plan.max_usd), sum, "{written}");
        }
        let mut often = fields();
        (often.timed, often.every, often.unit) = (false, "5".into(), Unit::Minutes);
        assert_eq!(often.plan().expect_err("too often").0, Field::When);
        let mut counted = fields();
        counted.tokens = "many".into();
        assert_eq!(counted.plan().expect_err("no count").0, Field::Tokens);
    }

    #[test]
    fn times_are_said_in_words() {
        let every = |minutes| when_said(&When::Every { minutes });
        let said = [30, 60, 90, 120, 1440, 2 * 1440].map(every);
        for (at, one) in said.iter().enumerate() {
            assert!(!one.contains('{'), "{one}");
            assert!(!said[..at].contains(one), "{one}");
        }
        assert_eq!(days_said(&[1, 2, 3, 4, 5, 7]).matches('–').count(), 1);
        assert_eq!(days_said(&[1, 3]).matches('–').count(), 0);
    }
}
