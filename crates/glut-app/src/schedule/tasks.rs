//! Plans on Windows: each a task of the Task Scheduler's, in its folder `Glut`, made from a file beside the plan's
//! record. A command in the sandbox reaches neither (measured 2026-12-26).
//!
//! The Task Scheduler gives what it starts the environment of the owner's sign-in and shows a console program in a
//! window of its own. So it starts `glut schedule begin <name>` without one, and that starts the plan's run as launchd
//! would: with the plan's `PATH`, its output in the plan's log.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use chrono::{DateTime, Local, SecondsFormat, Utc};

use super::{Agents, LABEL, Plan, When, dir, xml};

/// The folder of Glut's tasks, one for all users of the machine.
const FOLDER: &str = r"\Glut";
/// The program that shows no window, as a task names it.
const CONHOST: &str = r"%SystemRoot%\System32\conhost.exe";
/// The days as the Task Scheduler names them, Monday first (ISO's 1 to 7).
const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// The Task Scheduler, for the owner's own account.
pub struct Tasks;

impl Tasks {
    fn schtasks(args: &[&str]) -> Result<(), String> {
        let mut command = Command::new(glut::ambient::system_program("schtasks.exe"));
        glut::group::apart(&mut command);
        let out = command
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|err| err.to_string())?;
        if out.status.success() {
            return Ok(());
        }
        let said = String::from_utf8_lossy(&out.stderr);
        Err(crate::text::clean(said.trim()))
    }

    /// The task of the plan of `label` (`local.glut.schedule.<name>`), with the owner's own number: another user of the
    /// machine may have a plan of that name.
    fn task(label: &str) -> Result<String, String> {
        let name = label.strip_prefix(LABEL).unwrap_or(label);
        #[cfg(windows)]
        let whose = glut::own::user().map_err(|err| err.to_string())?;
        #[cfg(not(windows))]
        let whose = "S-1-5-21";
        Ok(format!("{FOLDER}\\{name}-{whose}"))
    }
}

impl Agents for Tasks {
    fn files(&self, home: &Path, plan: &Plan, program: &Path) -> Vec<(PathBuf, String)> {
        let file = dir(home).join(format!("{}.xml", plan.name));
        let glut_home = std::env::var_os("GLUT_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from);
        let text = task_text(plan, program, glut_home.as_deref(), &dir(home));
        vec![(file, text)]
    }

    fn start(&self, label: &str, file: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(file).map_err(|err| err.to_string())?;
        if names_a_variable(&text) {
            return Err(
                "the Task Scheduler takes a % in a path for a variable: Glut and its folder must lie in \
                 folders without one"
                    .into(),
            );
        }
        let (task, file) = (Self::task(label)?, file.to_string_lossy());
        Self::schtasks(&["/create", "/f", "/tn", &task, "/xml", &file])
    }

    fn stop(&self, label: &str) {
        if let Ok(task) = Self::task(label) {
            let _ = Self::schtasks(&["/delete", "/f", "/tn", &task]);
        }
    }
}

/// Whether something else than [`CONHOST`] in a task's `text` stands between `%`: there is no way to write one there
/// that the Task Scheduler leaves as it is.
fn names_a_variable(text: &str) -> bool {
    text.replace(CONHOST, "").contains('%')
}

/// `path` as one word of a command line: a `\` at its end would else take the quote for a sign of its own.
fn quoted(path: &Path) -> String {
    let path = path.display().to_string();
    let more = if path.ends_with('\\') { "\\" } else { "" };
    format!("\"{path}{more}\"")
}

/// The plan's task: `program schedule begin <name>` at its times while the owner is signed in, a time missed made up
/// once, never two at once. `glut_home`: where Glut keeps its own, if that is moved. It starts in `folder`, which no
/// command of a plan's writes: the plan's own may hold a library a program would load from where it stands.
pub fn task_text(plan: &Plan, program: &Path, glut_home: Option<&Path>, folder: &Path) -> String {
    // The first time it is due, as of when it was made: with one gone by it would run at once.
    let first = plan.when.next(plan.changed, plan.changed);
    let from = format!(
        "<StartBoundary>{}</StartBoundary>",
        local(first.unwrap_or(plan.changed))
    );
    let trigger = match &plan.when {
        When::At { days, .. } => {
            let days: String = days
                .iter()
                .filter_map(|day| DAYS.get(usize::try_from(*day).ok()?.checked_sub(1)?))
                .map(|day| format!("<{day} />"))
                .collect();
            let schedule = if days.is_empty() {
                "<ScheduleByDay><DaysInterval>1</DaysInterval></ScheduleByDay>".to_owned()
            } else {
                format!(
                    "<ScheduleByWeek><DaysOfWeek>{days}</DaysOfWeek>\
                     <WeeksInterval>1</WeeksInterval></ScheduleByWeek>"
                )
            };
            format!("<CalendarTrigger>{from}{schedule}</CalendarTrigger>")
        }
        When::Every { minutes } => format!(
            "<TimeTrigger><Repetition><Interval>PT{minutes}M</Interval></Repetition>{from}</TimeTrigger>"
        ),
    };
    // Its own words quoted for the program that starts it: a path holds no quote, a plan's name neither.
    let mut arguments = format!("--headless {} schedule begin ", quoted(program));
    if let Some(glut_home) = glut_home {
        arguments.push_str(&format!("--glut-home {} ", quoted(glut_home)));
    }
    arguments.push_str(&plan.name);
    ascii(&format!(
        "<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\n\
         \x20 <RegistrationInfo><Description>{description}</Description></RegistrationInfo>\n\
         \x20 <Triggers>{trigger}</Triggers>\n\
         \x20 <Principals><Principal id=\"Author\"><LogonType>InteractiveToken</LogonType>\
         <RunLevel>LeastPrivilege</RunLevel></Principal></Principals>\n\
         \x20 <Settings>\n\
         \x20   <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\n\
         \x20   <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\n\
         \x20   <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\n\
         \x20   <StartWhenAvailable>true</StartWhenAvailable>\n\
         \x20   <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>\n\
         \x20 </Settings>\n\
         \x20 <Actions Context=\"Author\"><Exec>\
         <Command>{CONHOST}</Command>\
         <Arguments>{arguments}</Arguments>\
         <WorkingDirectory>{folder}</WorkingDirectory></Exec></Actions>\n\
         </Task>\n",
        description = xml(&format!("Glut's plan {}", plan.name)),
        arguments = xml(&arguments),
        folder = xml(&folder.display().to_string()),
    ))
}

/// `at` by the owner's clock, without its zone: so the Task Scheduler goes with summer time.
fn local(at: DateTime<Utc>) -> String {
    let at = at.with_timezone(&Local);
    let text = at.to_rfc3339_opts(SecondsFormat::Secs, false);
    text.chars().take("2026-12-26T07:00:00".len()).collect()
}

/// `text`, an XML one, with every other sign than ASCII's by its number: `schtasks` guesses a file's encoding.
fn ascii(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            c if c.is_ascii() => c.to_string(),
            c => format!("&#{};", u32::from(c)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone as _;

    use super::*;

    fn plan(when: When) -> Plan {
        let mut plan = crate::schedule::sample("tests");
        plan.folder = PathBuf::from(r"C:\Users\Jörg & Co\app");
        // Saturday, by the machine's own clock.
        let noon = Local.with_ymd_and_hms(2026, 12, 26, 12, 0, 0).unwrap();
        plan.changed = noon.with_timezone(&Utc);
        plan.when = when;
        plan
    }

    #[test]
    fn a_task_says_when_and_what_and_begins_at_no_time_gone_by() {
        let program = Path::new(r"C:\Tools\glut.exe");
        let daily = When::At {
            hour: 7,
            minute: 0,
            days: Vec::new(),
        };
        let folder = Path::new(r"C:\Users\Jörg & Co\.glut\schedules");
        let text = task_text(&plan(daily), program, None, folder);
        assert!(text.is_ascii());
        for part in [
            "<StartBoundary>2026-12-27T07:00:00</StartBoundary><ScheduleByDay>",
            "<WorkingDirectory>C:\\Users\\J&#246;rg &amp; Co\\.glut\\schedules</WorkingDirectory>",
            "<Arguments>--headless \"C:\\Tools\\glut.exe\" schedule begin tests</Arguments>",
        ] {
            assert!(text.contains(part), "{part} in {text}");
        }
        let weekly = When::At {
            hour: 13,
            minute: 5,
            days: vec![1, 7],
        };
        assert!(!names_a_variable(&text));
        let moved = Path::new(r"D:\glut home");
        let text = task_text(&plan(weekly), program, Some(moved), folder);
        for part in [
            "<StartBoundary>2026-12-27T13:05:00</StartBoundary><ScheduleByWeek>",
            "<DaysOfWeek><Monday /><Sunday /></DaysOfWeek>",
            "schedule begin --glut-home \"D:\\glut home\" tests</Arguments>",
        ] {
            assert!(text.contains(part), "{part} in {text}");
        }
        let (hourly, top) = (plan(When::Every { minutes: 90 }), Path::new(r"D:\"));
        let often = task_text(&hourly, program, Some(top), folder);
        let ends = "schedule begin --glut-home \"D:\\\\\" tests</Arguments>";
        assert!(often.contains(ends), "{often}");
        let odd = Path::new(r"C:\100%\TEMP%");
        assert!(names_a_variable(&task_text(
            &hourly,
            program,
            Some(odd),
            folder
        )));
        let trigger = "<TimeTrigger><Repetition><Interval>PT90M</Interval></Repetition>\
                       <StartBoundary>2026-12-26T13:30:00</StartBoundary></TimeTrigger>";
        assert!(often.contains(trigger), "{often}");
    }

    /// The system's own word on what [`task_text`] writes: a task of a name nobody has, taken and let go again.
    #[cfg(windows)]
    #[test]
    fn the_task_scheduler_takes_a_plan_and_lets_it_go() {
        let home = std::env::temp_dir().join(format!("glut-tasks-ä-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        std::fs::create_dir_all(&home).unwrap();
        let mut plan = plan(When::Every { minutes: 60 });
        plan.name = format!("probe-{}", std::process::id());
        let program = std::env::current_exe().unwrap();
        for when in [
            When::Every { minutes: 60 },
            When::At {
                hour: 3,
                minute: 0,
                days: vec![2, 6],
            },
        ] {
            plan.when = when;
            crate::schedule::install(&home, &plan, &program, &Tasks).unwrap();
            let task = Tasks::task(&plan.label()).unwrap();
            Tasks::schtasks(&["/query", "/tn", &task]).unwrap();
        }
        crate::schedule::uninstall(&home, &plan, &Tasks);
        let task = Tasks::task(&plan.label()).unwrap();
        assert!(Tasks::schtasks(&["/query", "/tn", &task]).is_err());
        std::fs::remove_dir_all(&home).unwrap();
    }
}
