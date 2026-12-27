//! The sessions that stood in sight together when the window closed, beside its look in `~/.glut/gui.json`
//! ([`crate::look`]): offered again at the next start, as the terminal offers its panes. It names sessions, found among
//! the owner's own by their ids; anything odd in it makes it nothing at all.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::look;

/// Its name in the file.
const SIDES: &str = "sides";
/// The most of them the file may hold, and the longest name of one.
const MOST: usize = 16;
const MOST_NAME: usize = 128;

/// One of them: its session, and the project it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seat {
    pub id: String,
    pub project: PathBuf,
}

/// Where each stood, in columns from the left, each from the top; and which had the keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stood {
    pub columns: Vec<Vec<Seat>>,
    pub own: String,
}

impl Stood {
    /// How many there are.
    pub fn count(&self) -> usize {
        self.columns.iter().map(Vec::len).sum()
    }

    /// Those kept below `home`, where two or more are.
    pub fn read(home: &Path) -> Option<Self> {
        let values = look::values(home).ok()?;
        let kept = values.get(SIDES)?;
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let seat = |value: &Value| {
            Some(Seat {
                id: value.get("session").and_then(text)?,
                project: value.get("project").and_then(text)?.into(),
            })
        };
        let column = |value: &Value| value.as_array()?.iter().map(seat).collect();
        let columns = kept.get("columns")?.as_array()?;
        let stood = Self {
            columns: columns.iter().map(column).collect::<Option<_>>()?,
            own: kept.get("own").and_then(text)?,
        };
        stood.sound().then_some(stood)
    }

    /// Keeps `stood` below `home`, or that nothing stood there; the file's other values stay as they are, and it is
    /// not touched where nothing changes.
    ///
    /// # Errors
    ///
    /// Why it could not be written.
    pub fn save(stood: Option<&Self>, home: &Path) -> Result<(), String> {
        let mut values = look::values(home)?;
        let Some(stood) = stood else {
            return match values.remove(SIDES) {
                Some(_) => look::write(home, values),
                None => Ok(()),
            };
        };
        let seat = |seat: &Seat| json!({"session": seat.id, "project": seat.project.display().to_string()});
        let columns = stood.columns.iter();
        let columns: Vec<Vec<Value>> = columns
            .map(|column| column.iter().map(seat).collect())
            .collect();
        let kept = json!({"columns": columns, "own": stood.own});
        values.insert(SIDES.to_owned(), kept);
        look::write(home, values)
    }

    /// Whether the window could have written it: two or more, no column empty, none twice, plain ids.
    fn sound(&self) -> bool {
        let plain = |id: &str| {
            !id.is_empty()
                && id.len() <= MOST_NAME
                && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        };
        let mut seen = HashSet::new();
        let seats = self.columns.iter().flatten();
        (2..=MOST).contains(&self.count())
            && self.columns.iter().all(|column| !column.is_empty())
            && seats
                .clone()
                .all(|seat| plain(&seat.id) && seat.project.is_absolute() && seen.insert(&seat.id))
            && seats.clone().any(|seat| seat.id == self.own)
    }
}

#[cfg(test)]
mod tests {
    use super::{Seat, Stood};
    use crate::look;

    fn stood(columns: &[&[&str]], own: &str) -> Stood {
        let seat = |id: &&str| Seat {
            id: (*id).to_owned(),
            project: crate::live::tests::full("/work"),
        };
        let column = |ids: &&[&str]| ids.iter().map(seat).collect();
        Stood {
            columns: columns.iter().map(column).collect(),
            own: own.to_owned(),
        }
    }

    #[test]
    fn what_stood_together_comes_back_and_anything_odd_is_nothing() {
        let home = std::env::temp_dir().join(format!("glut-gui-stood-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        Stood::save(None, &home).expect("nothing to write");
        assert_eq!(Stood::read(&home), None);
        let two = stood(&[&["a"], &["b", "c"]], "b");
        Stood::save(Some(&two), &home).expect("kept");
        assert_eq!(Stood::read(&home), Some(two.clone()));
        for odd in [
            stood(&[&["a"]], "a"),
            stood(&[&["a"], &["a"]], "a"),
            stood(&[&["a"], &["b"]], "c"),
            stood(&[&["a"], &["../b"]], "a"),
            stood(&[&["a", "b"], &[]], "a"),
        ] {
            Stood::save(Some(&odd), &home).expect("kept");
            assert_eq!(Stood::read(&home), None, "{odd:?}");
        }
        Stood::save(None, &home).expect("gone");
        assert!(look::values(&home).expect("readable").is_empty());
        std::fs::remove_dir_all(&home).ok();
    }
}
