//! A team in the owner's words: its stations, who is who, why it waits, what became of a task.

use super::line::{Clash, Open, Part, Report, Stand, Station, Stuck};
use super::words;
use crate::arena::Took;
use crate::text::{clean, cut, revealed};
use crate::texts::t;

/// The most of a member's words, or a check's last ones, the owner reads in Glut's: the whole stands in its session.
const MOST_SAID: usize = 1_200;
/// The most characters of what a judge of the work wrote for the owner.
const MOST_NOTED: usize = 500;
/// The most files named one by one.
const MOST_FILES: usize = 12;

/// The name a member is reached by.
pub(super) fn name(part: Part) -> String {
    match part {
        Part::Lead => "lead".to_owned(),
        Part::Builder(0) => "builder".to_owned(),
        Part::Builder(at) => format!("builder-{}", at + 1),
        Part::Reviewer => "reviewer".to_owned(),
        Part::Critic => "critic".to_owned(),
    }
}

impl Part {
    /// What it is, for the owner.
    pub fn shown(self) -> String {
        match self {
            Part::Lead => tr!(squad_lead).to_owned(),
            Part::Builder(0) => tr!(squad_builder).to_owned(),
            Part::Builder(at) => format!("{} {}", tr!(squad_builder), at + 1),
            Part::Reviewer => tr!(squad_reviewer).to_owned(),
            Part::Critic => tr!(squad_critic).to_owned(),
        }
    }
}

impl Station {
    pub fn shown(self) -> &'static str {
        match self {
            Station::Plan => tr!(squad_station_plan),
            Station::Tests => tr!(squad_station_tests),
            Station::Build => tr!(squad_station_build),
            Station::Check => tr!(squad_station_check),
            Station::Review => tr!(squad_station_review),
            Station::Take => tr!(squad_station_take),
        }
    }
}

/// The end of a model's or a program's words.
fn end_of(said: &str) -> String {
    let said = clean(said.trim());
    let from = said.ceil_char_boundary(said.len().saturating_sub(MOST_SAID));
    match from {
        0 => said,
        from => format!("… {}", &said[from..]),
    }
}

impl Open {
    fn said(&self) -> String {
        match self {
            Open::Checks(checks) => {
                let failed = checks
                    .iter()
                    .filter(|check| !check.ok)
                    .map(|check| format!("$ {}\n{}", clean(&check.command), end_of(&check.output)));
                let failed: Vec<String> = failed.collect();
                tr!(squad_open_checks, checks = failed.join("\n\n"))
            }
            Open::Found(part, said) => {
                tr!(squad_open_found, name = part.shown(), said = end_of(said))
            }
            Open::Conflict(Clash(parts)) => {
                let parts = parts.iter().map(|(at, stuck)| {
                    let what = match stuck {
                        Stuck::Whole(why) => end_of(why),
                        Stuck::Files(left) => {
                            let paths = left
                                .iter()
                                .take(MOST_FILES)
                                .map(|left| revealed(&left.path));
                            let mut paths: Vec<String> = paths.collect();
                            if left.len() > MOST_FILES {
                                paths.push("…".to_owned());
                            }
                            paths.join(", ")
                        }
                    };
                    format!("{}: {what}", Part::Builder(*at).shown())
                });
                let parts: Vec<String> = parts.collect();
                tr!(squad_open_conflict, why = parts.join("\n\n"))
            }
            Open::NoVerdict(part, said) => {
                tr!(
                    squad_open_no_verdict,
                    name = part.shown(),
                    said = end_of(said)
                )
            }
        }
    }
}

impl Stand {
    /// Why the team waits, and what the owner can say; `built`: there is something to bring over.
    pub fn said(&self, built: bool) -> String {
        let why = match self {
            Stand::Rounds(open) => open.said(),
            Stand::Silent(part, why) => {
                tr!(squad_silent, name = part.shown(), why = end_of(why))
            }
            Stand::Failed(why) => tr!(squad_step_failed, why = end_of(why)),
        };
        let words = match built {
            true => tr!(squad_words),
            false => tr!(squad_words_unbuilt),
        };
        format!("{}\n\n{why}\n\n{words}", tr!(squad_waits))
    }
}

impl Report {
    /// What became of the task; `took`: how it lies in the lead's folder.
    pub fn said(&self, took: Option<&Took>) -> String {
        let Some(files) = &self.files else {
            return tr!(squad_dropped).to_owned();
        };
        if files.is_empty() {
            return tr!(squad_nothing).to_owned();
        }
        let mut lines = vec![t().squad_done.of(files.len() as u64)];
        let mut named: Vec<String> = files
            .iter()
            .take(MOST_FILES)
            .map(|file| format!("- {}", revealed(file)))
            .collect();
        if files.len() > MOST_FILES {
            named.push("- …".to_owned());
        }
        lines.push(named.join("\n"));
        if self.not_passed {
            lines.push(tr!(squad_not_passed).to_owned());
        } else if !self.checks.is_empty() {
            let checks = self
                .checks
                .iter()
                .map(|check| cut(&clean(&check.command), 80));
            let checks: Vec<String> = checks.collect();
            lines.push(tr!(squad_checks_passed, checks = checks.join(", ")));
        }
        if !self.tests.is_empty() {
            lines.push(t().squad_tests_first.of(self.tests.len() as u64));
        }
        if self.rounds > 0 {
            lines.push(t().squad_rounds.of(u64::from(self.rounds)));
        }
        if let Some(rating) = self.rating {
            lines.push(tr!(squad_rating, rating = rating));
        }
        let judges = [
            (Part::Critic, &self.weighed),
            (Part::Reviewer, &self.reviewed),
        ];
        let noted = |(part, said): (Part, &String)| Some((part, words::noted(said)?.to_owned()));
        if let Some((part, said)) = judges.into_iter().find_map(noted) {
            let said = cut(&clean(&said), MOST_NOTED);
            lines.push(tr!(squad_remarks, name = part.shown(), said = said));
        }
        let told = took.map(Took::told).unwrap_or_default();
        if !told.is_empty() {
            lines.push(told);
        }
        lines.join("\n\n")
    }
}

#[cfg(test)]
mod tests {
    use super::super::line::Checked;
    use super::*;

    #[test]
    fn the_owner_reads_why_the_team_waits_and_what_they_can_say() {
        let failed = Checked {
            command: "make test".into(),
            ok: false,
            output: format!("{}the end\u{1b}[31m", "x".repeat(5_000)),
        };
        let passed = Checked {
            command: "make lint".into(),
            ok: true,
            output: String::new(),
        };
        let said = Stand::Rounds(Open::Checks(vec![passed, failed])).said(true);
        assert!(
            said.contains("$ make test\n… x") && said.contains("the end"),
            "{said}"
        );
        assert!(
            !said.contains("make lint") && !said.contains('\u{1b}'),
            "{said}"
        );
        assert!(said.ends_with(tr!(squad_words)));
        let said = Stand::Silent(Part::Builder(1), "stopped".into()).said(false);
        assert!(said.contains("2") && said.contains("stopped"), "{said}");
        assert!(!said.contains("/team take"), "nothing is built yet: {said}");
    }

    #[test]
    fn a_task_is_told_by_what_came_of_it() {
        assert_eq!(Report::default().said(None), tr!(squad_dropped));
        let mut report = Report {
            files: Some(Vec::new()),
            ..Report::default()
        };
        assert_eq!(report.said(None), tr!(squad_nothing));
        report.files = Some((0..20).map(|n| format!("src/{n}.rs")).collect());
        report.rating = Some(82);
        report.rounds = 1;
        let took = Took {
            files: 20,
            deleted: 0,
            kept: Some("run-7".into()),
        };
        let said = report.said(Some(&took));
        assert!(
            said.contains("20") && said.contains("- src/11.rs\n- …"),
            "{said}"
        );
        assert!(said.contains("82") && said.contains("run-7"), "{said}");
        // Of what let it through the owner reads the line written for them, the critic's before the reviewer's.
        report.reviewed = "Fine.\nOWNER: It needs Python 3.12.\n**VERDICT: pass**".into();
        report.weighed = "Good.\nRATING: 82".into();
        let told = report.said(None);
        let line = |part: Part, said: &str| tr!(squad_remarks, name = part.shown(), said = said);
        assert!(told.contains(&line(Part::Reviewer, "It needs Python 3.12.")));
        assert!(!told.contains("Fine.") && !told.contains("Good."), "{told}");
        report.weighed = "Good.\n**OWNER:** A name is shadowed.\nRATING: 82".into();
        let told = report.said(None);
        assert!(told.contains(&line(Part::Critic, "A name is shadowed.")));
        assert!(!told.contains("3.12"), "{told}");
        report.not_passed = true;
        assert!(report.said(None).contains(tr!(squad_not_passed)));
    }
}
