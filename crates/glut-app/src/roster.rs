//! A project's sessions as a list shows them (glut-gui S1–S6): the ones of its main folder, its subfolders and its
//! worktrees, newest first, each with what the owner marked and who has it open. The arena's and the bench's are none of
//! them: they worked in copies of their own, which belong to no project.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, TimeZone, Utc};

use crate::held::{self, Holder};
use crate::marks::Marks;
use crate::projects::{Belonging, Belongs};
use crate::store::{self, Session};
use crate::text;

/// How many days back "this week" reaches, today among them.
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
    let marks = Marks::load(home);
    let mut belonging = Belonging::new(home);
    let line = |words: Option<String>| text::clean(&words.unwrap_or_default()).replace('\n', " ");
    let mut entries: Vec<Entry> = Session::heads(home)
        .into_iter()
        .filter_map(|head| {
            let (
                Belongs {
                    project: of,
                    branch,
                },
                there,
            ) = belonging.of(&head);
            if of != project {
                return None;
            }
            let id = head.id.filter(|id| store::is_id(id))?;
            Some(Entry {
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
            })
        })
        .collect();
    entries.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id)));
    // A copy beside a session's file holds the same id: listed once.
    let mut seen = HashSet::new();
    entries.retain(|entry| seen.insert(entry.id.clone()));
    entries
}

/// The part of the list a session stands in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Pinned,
    Today,
    Yesterday,
    Week,
    Older,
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
    match (day(now) - day(updated)).num_days() {
        // A clock set back meanwhile: still the newest.
        ..=0 => Part::Today,
        1 => Part::Yesterday,
        2..WEEK_DAYS => Part::Week,
        _ => Part::Older,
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

    #[test]
    fn a_day_begins_at_the_owners_midnight() {
        let zone = FixedOffset::east_opt(2 * 3600).unwrap();
        let at = |text: &str| text.parse::<DateTime<Utc>>().unwrap();
        let now = at("2026-12-16T09:00:00Z");
        let of = |text| part_in(&zone, false, at(text), now);
        assert_eq!(of("2026-12-15T22:30:00Z"), Part::Today);
        assert_eq!(of("2026-12-15T21:30:00Z"), Part::Yesterday);
        assert_eq!(of("2026-12-10T12:00:00Z"), Part::Week);
        assert_eq!(of("2026-12-09T12:00:00Z"), Part::Older);
        assert_eq!(of("2026-12-17T12:00:00Z"), Part::Today);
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
        let repo = repo.canonicalize().unwrap();
        let inner = inner.canonicalize().unwrap();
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
