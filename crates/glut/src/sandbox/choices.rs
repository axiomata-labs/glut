//! The owner's choices about the sandbox (T59, 2026-11-01): `~/.glut/sandbox.json`, written only by `/sandbox` and
//! `glut sandbox` — never `settings.json`, a project's `.glut/` or a model — and read again before every command.
//!
//! Every git folder read-only to a command. Then no command commits, and none makes a git
//! folder's runnable part (`commondir`, `config.worktree`) either — the gap Linux's sandbox leaves while a command
//! runs, closed for every repository the search finds. No command without a sandbox. And what of macOS's services the
//! owner opened to commands: what windows need, and others by name ([`super::services`]).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::services;
use crate::error::HarnessError;

/// The file's name in `~/.glut`.
pub const FILE: &str = "sandbox.json";
/// The most the file may hold: a switch or two and some names.
const MAX_FILE_BYTES: u64 = 16 * 1024;

/// What the owner chose.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Choices {
    /// Every git folder read-only to a command: no commit from the sandbox.
    pub git_read_only: bool,
    /// Without a sandbox here, no command runs at all (T94): rather none than one only the rules hold.
    pub required: bool,
    /// Commands may open windows on macOS: what those need of its services is open to every command. Off until the owner
    /// says so, for the same service moves their mouse and draws over their windows.
    pub windows: bool,
    /// The services of macOS the owner opened to every command, beside those all reach ([`super::services`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<String>,
}

impl Choices {
    /// The file under `home` (`~`).
    pub fn path(home: &Path) -> PathBuf {
        home.join(crate::providers::DIR).join(FILE)
    }

    /// The owner's choices; the defaults when the file is missing.
    ///
    /// # Errors
    ///
    /// [`HarnessError::Settings`] when the file cannot be read, is too large or does not parse.
    pub fn load(home: &Path) -> Result<Self, HarnessError> {
        use std::io::Read as _;
        let path = Self::path(home);
        let fail = |reason: String| HarnessError::Settings {
            path: path.display().to_string(),
            reason,
        };
        let file = match std::fs::File::open(&path) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(fail(err.to_string())),
        };
        let mut text = String::new();
        file.take(MAX_FILE_BYTES + 1)
            .read_to_string(&mut text)
            .map_err(|err| fail(err.to_string()))?;
        if text.len() as u64 > MAX_FILE_BYTES {
            return Err(fail(format!("larger than {MAX_FILE_BYTES} bytes")));
        }
        serde_json::from_str(&text).map_err(|err| fail(err.to_string()))
    }

    /// The choices a command runs under: a file that cannot be read keeps both switches on — one the owner turned on
    /// is not lost to a broken file — and opens no service.
    pub fn in_force(home: &Path) -> Self {
        // A test's home stands alone: what the owner chose on this machine is none of its business.
        let glut = match cfg!(test) {
            true => None,
            false => crate::permissions::settings::home_dir().ok(),
        };
        Self::of_homes(home, glut.as_deref())
    }

    /// Where Glut keeps its own folder elsewhere (`glut`, by `GLUT_HOME`), `/sandbox` writes there while a command's
    /// policy is built from the user's home: each switch holds as the stricter of the two files. A service is open by
    /// the file `/sandbox` writes alone, or one could be open that it neither shows nor shuts.
    fn of_homes(home: &Path, glut: Option<&Path>) -> Self {
        let held = |home: &Path| Self::load(home).unwrap_or(Self::STRICT);
        let here = held(home);
        let Some(glut) = glut.filter(|glut| *glut != home) else {
            return here;
        };
        let theirs = held(glut);
        Choices {
            git_read_only: here.git_read_only || theirs.git_read_only,
            required: here.required || theirs.required,
            windows: theirs.windows,
            services: theirs.services,
        }
    }

    /// The choices to set a switch in and save under `home`: the switches as they are in force — a broken file is whole
    /// again with that —, the services as this home's own file has them.
    pub fn to_change(home: &Path) -> Self {
        let own = Self::load(home).unwrap_or(Self::STRICT);
        Choices {
            windows: own.windows,
            services: own.services,
            ..Self::in_force(home)
        }
    }

    /// The services the owner opened by name, as far as the file counts.
    pub(crate) fn named(&self) -> impl Iterator<Item = &str> {
        services::counted(&self.services).take(services::MOST)
    }

    /// Every service of macOS that is open to commands by these choices.
    pub(crate) fn opened(&self) -> Vec<String> {
        let of_windows = services::WINDOWS.iter().filter(|_| self.windows);
        let mut opened: Vec<String> = of_windows.map(|name| (*name).to_owned()).collect();
        opened.extend(self.named().map(str::to_owned));
        opened
    }

    /// Whether commands may open windows: by the switch, or because the owner opened the window server by its name.
    pub(crate) fn has_windows(&self) -> bool {
        self.windows
            || self
                .services
                .iter()
                .any(|open| open == services::WINDOWS[0])
    }

    /// Sets the switch for windows. Off, no name the owner opened by itself leaves them open.
    pub(crate) fn set_windows(&mut self, on: bool) {
        self.windows = on;
        if !on {
            self.services
                .retain(|open| !services::WINDOWS.contains(&open.as_str()));
        }
    }

    /// What a file that cannot be read counts as: every switch that shuts something on, no service opened.
    const STRICT: Choices = Choices {
        git_read_only: true,
        required: true,
        windows: false,
        services: Vec::new(),
    };

    /// Writes the choices under `home`, only the owner able to read them.
    ///
    /// # Errors
    ///
    /// [`HarnessError::Settings`] when the folder or the file cannot be written.
    pub fn save(&self, home: &Path) -> Result<(), HarnessError> {
        let path = Self::path(home);
        let fail = |reason: String| HarnessError::Settings {
            path: path.display().to_string(),
            reason,
        };
        let dir = path.parent().ok_or_else(|| fail("no folder".into()))?;
        crate::providers::make_private_dir(dir).map_err(|err| fail(err.to_string()))?;
        let text = serde_json::to_string_pretty(self).map_err(|err| fail(err.to_string()))?;
        crate::providers::write_replacing(dir, &path, text.as_bytes(), 0o600)
            .map_err(|err| fail(err.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_switch_holds_as_the_stricter_of_two_homes_and_services_are_those_glut_shows() {
        let base = std::env::temp_dir().join(format!("glut-sandbox-homes-{}", std::process::id()));
        crate::own::goes_with_the_test(&base);
        let (user, glut) = (base.join("user"), base.join("glut"));
        let chosen = |git_read_only, required, service: &str| Choices {
            git_read_only,
            required,
            windows: service == "org.example.glut",
            services: vec![service.to_owned()],
        };
        chosen(true, false, "org.example.user").save(&user).unwrap();
        chosen(false, false, "org.example.glut")
            .save(&glut)
            .unwrap();
        let of = |glut: Option<&Path>| Choices::of_homes(&user, glut);
        assert_eq!(of(None), chosen(true, false, "org.example.user"));
        assert_eq!(of(Some(&user)), of(None));
        assert_eq!(of(Some(&glut)), chosen(true, false, "org.example.glut"));
        std::fs::write(Choices::path(&glut), "{ not json").unwrap();
        assert_eq!(of(Some(&glut)), Choices::STRICT);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn the_choice_is_kept_and_a_broken_file_keeps_git_read_only() {
        let home =
            std::env::temp_dir().join(format!("glut-sandbox-choices-{}", std::process::id()));
        crate::own::goes_with_the_test(&home);
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(Choices::load(&home).unwrap(), Choices::default());
        let chosen = Choices {
            git_read_only: true,
            required: false,
            windows: true,
            services: vec!["com.apple.metadata.mds".into()],
        };
        chosen.save(&home).unwrap();
        assert_eq!(Choices::load(&home).unwrap(), chosen);
        std::fs::write(Choices::path(&home), "{ not json").unwrap();
        assert!(Choices::load(&home).is_err());
        assert!(Choices::in_force(&home).git_read_only);
        assert_eq!(Choices::to_change(&home), Choices::STRICT);
        std::fs::remove_dir_all(&home).unwrap();
    }
}
