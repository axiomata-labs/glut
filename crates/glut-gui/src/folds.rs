//! What the sessions' panel keeps from one start to the next, beside the window's look in `~/.glut/gui.json`
//! ([`crate::look`]): the project open last, which the window opens again (P8), and per project the parts of time the
//! owner folded or opened against their default (P3).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use glut_app::roster::Part;
use serde_json::{Map, Value, json};

use crate::look;

/// The panel's name in the file, and its values.
const PANEL: &str = "sessionsPanel";
const LAST: &str = "lastProject";
const PARTS: &str = "parts";
/// The most projects whose folds are read: more is no file Glut wrote.
const MOST_PROJECTS: usize = 200;

/// The panel's memory.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Folds {
    last: Option<PathBuf>,
    /// Per project's main folder, per part's key: open or not, where the owner said so.
    parts: HashMap<PathBuf, HashMap<String, bool>>,
}

impl Folds {
    /// What the file below `home` keeps; nothing where it cannot be read.
    pub fn read(home: &Path) -> Self {
        let values = look::values(home).unwrap_or_default();
        let Some(panel) = values.get(PANEL).and_then(Value::as_object) else {
            return Self::default();
        };
        let last = panel.get(LAST).and_then(Value::as_str).map(PathBuf::from);
        let parts = panel
            .get(PARTS)
            .and_then(Value::as_object)
            .map(|projects| {
                projects
                    .iter()
                    .take(MOST_PROJECTS)
                    .filter_map(|(project, parts)| {
                        let parts = parts
                            .as_object()?
                            .iter()
                            .filter_map(|(part, open)| Some((part.clone(), open.as_bool()?)))
                            .collect();
                        Some((PathBuf::from(project), parts))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self { last, parts }
    }

    /// The project open last, if one was.
    pub fn last(&self) -> Option<&Path> {
        self.last.as_deref()
    }

    /// Whether `part` of `project` stands open: as the owner left it, else open where it is near or the `newest` part.
    pub fn is_open(&self, project: &Path, part: Part, newest: bool) -> bool {
        self.parts
            .get(project)
            .and_then(|parts| parts.get(&part.key()))
            .copied()
            .unwrap_or(newest || part.open_at_first())
    }

    /// `part` of `project` folded or opened by the owner, kept below `home`.
    ///
    /// # Errors
    ///
    /// A message when it cannot be kept: it holds for this start all the same.
    pub fn set_open(
        &mut self,
        home: &Path,
        project: &Path,
        part: Part,
        open: bool,
    ) -> Result<(), String> {
        let mark = |folds: &mut Self| {
            folds
                .parts
                .entry(project.to_path_buf())
                .or_default()
                .insert(part.key(), open);
        };
        mark(self);
        // Onto what the file holds now: another window may have kept folds of its own meanwhile.
        let mut kept = Self::read(home);
        mark(&mut kept);
        kept.write(home)
    }

    /// `part` of `project` opened where it stands folded — by the owner, or as a part folded at first —, kept below
    /// `home`; otherwise nothing changes.
    ///
    /// # Errors
    ///
    /// A message when it cannot be kept.
    pub fn unfold(&mut self, home: &Path, project: &Path, part: Part) -> Result<(), String> {
        if !self.is_open(project, part, false) {
            self.set_open(home, project, part, true)?;
        }
        Ok(())
    }

    /// `project` the one open last, kept below `home`.
    ///
    /// # Errors
    ///
    /// A message when it cannot be kept.
    pub fn set_last(&mut self, home: &Path, project: &Path) -> Result<(), String> {
        if self.last.as_deref() == Some(project) {
            return Ok(());
        }
        self.last = Some(project.to_path_buf());
        let mut kept = Self::read(home);
        kept.last = self.last.clone();
        kept.write(home)
    }

    /// Writes the panel's memory into the file, the rest of it as it stands there now.
    fn write(&self, home: &Path) -> Result<(), String> {
        let mut values = look::values(home)?;
        let parts: Map<String, Value> = self
            .parts
            .iter()
            .map(|(project, parts)| (project.display().to_string(), json!(parts)))
            .collect();
        let mut panel = Map::new();
        if let Some(last) = &self.last {
            panel.insert(LAST.into(), json!(last.display().to_string()));
        }
        panel.insert(PARTS.into(), Value::Object(parts));
        values.insert(PANEL.into(), Value::Object(panel));
        look::write(home, values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folds_and_the_last_project_come_back_and_leave_the_rest_of_the_file() {
        let home = std::env::temp_dir().join(format!("glut-gui-folds-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        std::fs::remove_dir_all(&home).ok();
        std::fs::create_dir_all(home.join(".glut")).expect("a scratch home");
        std::fs::write(home.join(".glut/gui.json"), r#"{"theme":"graphit"}"#).expect("a look");
        let project = Path::new("/work/app");
        let october = Part::Month {
            year: 2026,
            month: 10,
        };
        let mut folds = Folds::read(&home);
        assert!(folds.is_open(project, Part::Today, false));
        assert!(!folds.is_open(project, october, false));
        assert!(
            folds.is_open(project, october, true),
            "the newest part stands open"
        );
        folds.set_open(&home, project, october, true).expect("kept");
        folds
            .set_open(&home, project, Part::Today, false)
            .expect("kept");
        folds.set_last(&home, project).expect("kept");
        let again = Folds::read(&home);
        assert_eq!(again, folds);
        assert!(again.is_open(project, october, false));
        assert!(!again.is_open(project, Part::Today, true));
        assert_eq!(again.last(), Some(project));
        assert!(!again.is_open(Path::new("/work/other"), october, false));
        let kept = look::values(&home).expect("readable");
        assert_eq!(kept.get("theme"), Some(&json!("graphit")));
        // Another window's fold stays when this one keeps its own; a folded part opens for the window's session.
        let mut other = Folds::read(&home);
        other
            .set_open(&home, Path::new("/work/other"), october, true)
            .expect("kept");
        folds.unfold(&home, project, Part::Today).expect("kept");
        let both = Folds::read(&home);
        assert!(both.is_open(Path::new("/work/other"), october, false));
        assert!(both.is_open(project, Part::Today, false));
        std::fs::remove_dir_all(&home).ok();
    }
}
