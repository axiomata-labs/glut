//! A project's sessions as a list shows them (glut-gui S1–S6): the ones of its main folder, its subfolders and its
//! worktrees, newest first, each with what the owner marked and who has it open — and the parts of time they stand in
//! (P2). The arena's and the bench's are none of them: they worked in copies of their own, which belong to no project.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike as _, Local, TimeZone, Utc};

use crate::held::{self, Holder};
use crate::marks::Marks;
use crate::projects::{Belonging, Belongs};
use crate::store::{self, Session};
use crate::text;

/// How many days back "this week" reaches, today among them; "last week" the same again before it.
const WEEK_DAYS: i64 = 7;

/// A kept session of a project.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    /// Its name: the owner's, or the first line of its first message. Cleaned; empty where it has none.
    pub title: String,
    pub cwd: PathBuf,
    /// Whether the folder it worked in is still there.
    pub there: bool,
    /// The branch, where it worked in a worktree of the project's.
    pub branch: Option<String>,
    pub updated: DateTime<Utc>,
    pub provider: String,
    pub model: String,
    pub cost: Option<f64>,
    pub pinned: bool,
    /// Who has it open — this program too.
    pub open: Option<Holder>,
}

/// The sessions of `project`, newest first.
pub fn of(home: &Path, project: &Path) -> Vec<Entry> {
    by_project(home).remove(project).unwrap_or_default()
}

/// The sessions of every project, each project's newest first: every session is read once.
pub fn by_project(home: &Path) -> HashMap<PathBuf, Vec<Entry>> {
    let marks = Marks::load(home);
    let mut belonging = Belonging::new(home);
    let line = |words: Option<String>| text::clean(&words.unwrap_or_default()).replace('\n', " ");
    let mut projects: HashMap<PathBuf, Vec<Entry>> = HashMap::new();
    for head in Session::heads(home) {
        let (Belongs { project, branch }, there) = belonging.of(&head);
        let Some(id) = head.id.filter(|id| store::is_id(id)) else {
            continue;
        };
        projects.entry(project).or_default().push(Entry {
            title: line(head.title),
            cwd: head.cwd,
            there,
            branch: branch.map(|branch| line(Some(branch))),
            updated: head.updated,
            provider: line(head.provider),
            model: line(head.model),
            cost: head.cost,
            pinned: marks.is_pinned(&id),
            open: held::holder(home, &id),
            id,
        });
    }
    for entries in projects.values_mut() {
        entries.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id)));
        // A copy beside a session's file holds the same id: listed once.
        let mut seen = HashSet::new();
        entries.retain(|entry| seen.insert(entry.id.clone()));
    }
    projects
}

/// The part of the list a session stands in: the near days one by one, then the calendar's months.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Pinned,
    Today,
    Yesterday,
    Week,
    LastWeek,
    /// A month of the calendar, by the owner's days: its year and its number, 1 to 12.
    Month {
        year: i32,
        month: u32,
    },
}

impl Part {
    /// Where it stands in the list: the near ones first, then the months, the newest first.
    fn rank(self) -> (u8, i64) {
        match self {
            Part::Pinned => (0, 0),
            Part::Today => (1, 0),
            Part::Yesterday => (2, 0),
            Part::Week => (3, 0),
            Part::LastWeek => (4, 0),
            Part::Month { year, month } => (5, -(i64::from(year) * 12 + i64::from(month))),
        }
    }

    /// Its name in the owner's file of folds: the same month is the same part from one year's view to the next.
    pub fn key(self) -> String {
        match self {
            Part::Pinned => "pinned".into(),
            Part::Today => "today".into(),
            Part::Yesterday => "yesterday".into(),
            Part::Week => "week".into(),
            Part::LastWeek => "lastWeek".into(),
            Part::Month { year, month } => format!("{year:04}-{month:02}"),
        }
    }

    /// Whether it stands open until the owner folds it: the near ones; a month is folded (P3).
    pub fn open_at_first(self) -> bool {
        !matches!(self, Part::Month { .. })
    }
}

impl PartialOrd for Part {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Part {
    fn cmp(&self, other: &Self) -> Ordering {
        self.rank().cmp(&other.rank())
    }
}

/// Where a session last worked in at `updated` stands at `now`, by the owner's days.
pub fn part(pinned: bool, updated: DateTime<Utc>, now: DateTime<Utc>) -> Part {
    part_in(&Local, pinned, updated, now)
}

fn part_in<Z: TimeZone>(
    zone: &Z,
    pinned: bool,
    updated: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Part {
    if pinned {
        return Part::Pinned;
    }
    let day = |at: DateTime<Utc>| at.with_timezone(zone).date_naive();
    let then = day(updated);
    match (day(now) - then).num_days() {
        // A clock set back meanwhile: still the newest.
        ..=0 => Part::Today,
        1 => Part::Yesterday,
        2..WEEK_DAYS => Part::Week,
        WEEK_DAYS..14 => Part::LastWeek,
        _ => Part::Month {
            year: then.year(),
            month: then.month(),
        },
    }
}

/// Whether `title` holds every word of `query`, whatever their case.
pub fn finds(title: &str, query: &str) -> bool {
    let title = title.to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| title.contains(word))
}

#[cfg(test)]
mod tests {
    use chrono::FixedOffset;

    use super::*;
    use glut::paths::Real as _;

    #[test]
    fn a_day_begins_at_the_owners_midnight() {
        let zone = FixedOffset::east_opt(2 * 3600).unwrap();
        let at = |text: &str| text.parse::<DateTime<Utc>>().unwrap();
        let now = at("2026-12-16T09:00:00Z");
        let of = |text| part_in(&zone, false, at(text), now);
        assert_eq!(of("2026-12-15T22:30:00Z"), Part::Today);
        assert_eq!(of("2026-12-15T21:30:00Z"), Part::Yesterday);
        assert_eq!(of("2026-12-10T12:00:00Z"), Part::Week);
        assert_eq!(of("2026-12-09T12:00:00Z"), Part::LastWeek);
        assert_eq!(of("2026-12-03T12:00:00Z"), Part::LastWeek);
        let december = Part::Month {
            year: 2026,
            month: 12,
        };
        assert_eq!(of("2026-12-02T12:00:00Z"), december);
        // The owner's day decides the month too.
        assert_eq!(
            of("2026-11-30T22:30:00Z"),
            december,
            "past midnight where the owner lives"
        );
        let october = of("2026-10-05T12:00:00Z");
        assert_eq!(october.key(), "2026-10");
        assert_eq!(of("2026-12-17T12:00:00Z"), Part::Today);
        let mut parts = vec![october, Part::Today, december, Part::Pinned, Part::LastWeek];
        parts.sort();
        assert_eq!(
            parts,
            [Part::Pinned, Part::Today, Part::LastWeek, december, october]
        );
        assert!(Part::LastWeek.open_at_first() && !october.open_at_first());
        assert_eq!(
            part_in(&zone, true, at("2020-01-01T00:00:00Z"), now),
            Part::Pinned
        );
    }

    #[test]
    fn a_search_finds_every_word_in_any_order() {
        assert!(finds("Die Pille im Fenster", "fenster PILLE"));
        assert!(finds("anything", "  "));
        assert!(!finds("Die Pille", "pille fenster"));
    }

    #[test]
    fn a_session_stays_with_its_project_when_its_folder_is_gone() {
        let home = std::env::temp_dir().join(format!("glut-roster-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        let _ = std::fs::remove_dir_all(&home);
        let repo = home.join("repo");
        let inner = repo.join("inner");
        let git = repo.join(".git");
        for folder in [
            &git.join("objects"),
            &git.join("refs"),
            &inner,
            &home.join("other"),
        ] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let repo = repo.real().unwrap();
        let inner = inner.real().unwrap();
        for (cwd, title) in [(&repo, "a"), (&inner, "b"), (&home.join("other"), "c")] {
            let mut session = Session::new(cwd, "p", "m");
            session.title = title.into();
            session.cost = Some(0.25);
            session.conversation = vec![glut::Message::user(title)];
            session.save(&home).unwrap();
        }
        std::fs::remove_dir_all(&inner).unwrap();
        let listed: Vec<_> = of(&home, &repo)
            .into_iter()
            .map(|entry| (entry.title, entry.there, entry.cost))
            .collect();
        assert_eq!(
            listed,
            [
                ("b".to_owned(), false, Some(0.25)),
                ("a".to_owned(), true, Some(0.25))
            ]
        );
        let _ = std::fs::remove_dir_all(&home);
    }
}
