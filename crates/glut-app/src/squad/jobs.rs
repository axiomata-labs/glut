//! What Glut does itself for a guided team, beside the surface: its copies made, the reviewer's tests kept, the parts
//! put together, the checks run, the work brought over. Each ends in a [`Did`] that goes back with the session's
//! reports.

use std::fs::File;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use glut::masks::Masks;
use glut::permissions::settings::SandboxSettings;
use glut::permissions::{Access, Gate, Mode};
use glut::tools::shell::{ShellOptions, shell_tools};

use super::line::Checked;
use crate::arena::{Took, keep_what_goes};
use crate::helpers::{TAKE, listed};
use crate::own_copy::{Copy, Look};
use crate::worktree::{self, Kept};

/// Why no builder changes the reviewer's tests, as its model reads it.
pub const SHUT: &str = "the reviewer of your team wrote this test, and the work is measured by it: where it is wrong, \
                        say so in your answer";
/// How long one check may run.
const CHECK_SECS: u64 = 600;
/// The most of what a check printed that is kept: its end.
const MOST_PRINTED: usize = 64 * 1024;

/// A copy of the repository the team works in: gone once nobody holds it any more.
#[derive(Debug)]
pub struct Own {
    pub copy: Copy,
    /// Where the members stand in it: where the lead's folder is in the repository.
    pub cwd: PathBuf,
    /// What its commands may not read: the lead's repository.
    pub hidden: Vec<PathBuf>,
    /// Tells other programs that the copy is somebody's.
    held: Option<File>,
}

impl Own {
    /// `path`, one of the repository's, as an agent at [`Self::cwd`] names it.
    pub fn named(&self, path: &str) -> String {
        let within = self.cwd.strip_prefix(&self.copy.tree.place);
        let mut within = within.unwrap_or(Path::new("")).components().peekable();
        let mut path = Path::new(path).components().peekable();
        while within.peek().is_some() && within.peek() == path.peek() {
            within.next();
            path.next();
        }
        let up = within.map(|_| Component::ParentDir);
        glut::paths::text(&up.chain(path).collect::<PathBuf>())
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        // The lock lies beside the copy: Windows removes nothing that is open.
        self.held = None;
        let _ = worktree::remove(&self.copy.tree, true);
    }
}

/// Lets go of `copies` beside the surface: who holds one last removes its folder.
pub fn let_go(copies: Vec<Arc<Own>>) {
    if !copies.is_empty() {
        std::thread::spawn(move || drop(copies));
    }
}

/// The team's copies, made of the lead's folder as it stood then.
#[derive(Debug)]
pub struct Made {
    pub copies: Vec<Arc<Own>>,
    /// How that folder stood ([`worktree::stands_as`]).
    pub stood: String,
    /// What the copies leave out of it.
    pub left_out: Vec<String>,
}

/// What came of a job.
#[derive(Debug)]
pub enum Did {
    Copies(Result<Made, String>),
    /// How the lead's folder stands now.
    Stands(Result<String, String>),
    /// The tree id of the first copy before the reviewer writes its tests there.
    Marked(Result<String, String>),
    /// The reviewer's tests, and what each copy's work is measured from now that it has them.
    Kept(Result<(Vec<Kept>, Vec<String>), String>),
    /// The builders' parts in the first copy, or what stood in the way; what each copy's work is measured from now.
    Joined(Vec<String>, Result<(), String>),
    Checked(Vec<Checked>),
    Taken(Result<(Vec<String>, Took), String>),
    /// The owner answered the plan: the mode they said yes to, `None` for a no.
    Answered(Option<Mode>),
}

/// `builders` copies of the repository `cwd` lies in, below `home`. Blocks: git runs.
///
/// # Errors
///
/// Why they could not be made: nothing of them is left.
pub fn make(home: &Path, cwd: &Path, builders: u8) -> Result<Made, String> {
    let repo = worktree::repo_of(cwd)?.ok_or(tr!(squad_no_repo))?;
    // Before the copies: whatever changes meanwhile shows as a change afterwards.
    let stood = worktree::stands_as(&repo)?;
    let mut made = Made {
        copies: Vec::new(),
        stood,
        left_out: Vec::new(),
    };
    for _ in 0..builders {
        let own = Copy::make(home, cwd, "glut/team")?;
        let held = worktree::hold(&own.copy.tree);
        // From here on a refusal takes the folder with it.
        let mut place = Own {
            cwd: own.copy.tree.place.clone(),
            copy: own.copy,
            hidden: own.hidden,
            held,
        };
        place.cwd = place.copy.stands_in(cwd)?;
        made.left_out = own.left_out;
        made.copies.push(Arc::new(place));
    }
    Ok(made)
}

/// What the reviewer wrote into the first copy since `before`, beside the tests kept already, and laid into the other
/// copies too. Blocks: git runs.
pub fn keep(
    copies: &[Arc<Own>],
    mut bases: Vec<String>,
    before: &str,
    kept: Vec<Kept>,
) -> Result<(Vec<Kept>, Vec<String>), String> {
    let (first, others) = copies.split_first().ok_or("the team has no copy")?;
    let first = &first.copy.tree;
    let now = worktree::snapshot(first)?;
    let tests = worktree::tests_among(first, before, &now, kept)?;
    for (own, base) in others.iter().zip(bases.iter_mut().skip(1)) {
        worktree::carry(first, before, &now, &own.copy.tree)?;
        *base = worktree::snapshot(&own.copy.tree)?;
    }
    Ok((tests, bases))
}

/// What the other builders made since `bases`, laid into the first copy. What went in is not carried again: another try
/// begins with what did not. Blocks: git runs.
pub fn join(copies: &[Arc<Own>], mut bases: Vec<String>) -> (Vec<String>, Result<(), String>) {
    let Some((first, others)) = copies.split_first() else {
        return (bases, Ok(()));
    };
    let mut stood = Vec::new();
    for (own, base) in others.iter().zip(bases.iter_mut().skip(1)) {
        let went = worktree::snapshot(&own.copy.tree).and_then(|now| {
            worktree::carry(&own.copy.tree, base, &now, &first.copy.tree)?;
            Ok(now)
        });
        match went {
            Ok(now) => *base = now,
            Err(why) => stood.push(why),
        }
    }
    let went = match stood.is_empty() {
        true => Ok(()),
        false => Err(stood.join("\n")),
    };
    (bases, went)
}

/// How Glut runs a team's checks.
pub struct Checks {
    pub own: Arc<Own>,
    /// The reviewer's tests, which come back as they were first.
    pub tests: Vec<Kept>,
    pub commands: Vec<String>,
    /// The gate of the session the owner started the team in.
    pub gate: Arc<Gate>,
    pub sandbox: Option<SandboxSettings>,
    pub masks: Option<Masks>,
}

impl Checks {
    /// Every command, one after the other, in a shell of its own that stands where the builder's does and is held as
    /// the builder's is. The owner approved them with the plan: only what `auto` asks about is asked again.
    pub async fn run(self) -> Vec<Checked> {
        let failed = |command: &str, why: String| Checked {
            command: command.to_owned(),
            ok: false,
            output: why,
        };
        let (own, tests) = (Arc::clone(&self.own), self.tests.clone());
        let back = tokio::task::spawn_blocking(move || {
            worktree::put_back(&own.copy.tree, &tests)?;
            // Not on the runtime's threads: whoever lets go last removes the folder.
            drop(own);
            Ok(())
        });
        if let Err(why) = back.await.unwrap_or_else(|err| Err(err.to_string())) {
            return self
                .commands
                .iter()
                .take(1)
                .map(|c| failed(c, why.clone()))
                .collect();
        }
        let mut checked = Vec::new();
        for command in &self.commands {
            checked.push(match self.one(command).await {
                Ok((ok, output)) => Checked {
                    command: command.clone(),
                    ok,
                    output: self.shown(output),
                },
                Err(why) => failed(command, why),
            });
        }
        checked
    }

    async fn one(&self, command: &str) -> Result<(bool, String), String> {
        let mut toolbox = glut::Toolbox::new();
        let gate = self.gate.for_copy(&self.own.cwd).in_mode(Mode::Auto);
        toolbox.set_gate(Arc::new(gate));
        let mut options = ShellOptions::from_environment();
        options.sandbox.clone_from(&self.sandbox);
        options.confinement = toolbox.confinement().clone();
        toolbox.hide(self.own.hidden.clone());
        let tests: Vec<String> = self
            .tests
            .iter()
            .map(|test| self.own.named(&test.path))
            .collect();
        toolbox.keep_shut(&self.own.cwd, &tests, SHUT);
        let shell = shell_tools(&self.own.cwd, options).map_err(|err| err.to_string())?;
        toolbox.extend(shell);
        let arguments = serde_json::json!({ "command": command, "timeout_secs": CHECK_SECS });
        let (ok, mut output) = toolbox.call("bash", &arguments.to_string()).await;
        // At its limit a command goes on in the background, and its call went well: a check has not passed by that.
        let ended = toolbox.running_jobs() == 0;
        if !ended {
            toolbox.end_jobs();
            output.push_str(&format!("\nstopped: it had not ended after {CHECK_SECS} s"));
        }
        Ok((ok && ended, output))
    }

    /// The end of what a check printed, no secret in it.
    fn shown(&self, output: String) -> String {
        let output = match &self.masks {
            Some(masks) => masks.mask(&output, "team check").text,
            None => output,
        };
        let from = output.ceil_char_boundary(output.len().saturating_sub(MOST_PRINTED));
        output[from..].to_owned()
    }
}

/// How the team's work is brought into the lead's folder.
pub struct Brings {
    pub own: Arc<Own>,
    /// The lead's folder, and the home the folder before is kept in.
    pub cwd: PathBuf,
    pub home: PathBuf,
    pub gate: Arc<Gate>,
    /// The mode the owner approved the plan into: each file is judged as an edit in it.
    pub mode: Mode,
    /// The owner said to bring it over as it is: onto whatever is committed there by now.
    pub forced: bool,
}

impl Brings {
    /// The files brought over, uncommitted, and how the folder before comes back.
    ///
    /// # Errors
    ///
    /// Why nothing was: the folder is as it was.
    pub async fn run(self) -> Result<(Vec<String>, Took), String> {
        let (own, cwd, forced) = (Arc::clone(&self.own), self.cwd.clone(), self.forced);
        let looks = tokio::task::spawn_blocking(move || {
            let mut copy = own.copy.clone();
            if forced {
                copy.head = worktree::head(&copy.tree.repo)?;
            }
            let look = Look {
                name: "the team".to_owned(),
                copy: Some(copy.clone()),
                cwd,
            };
            look.run().map(|preview| (copy, preview))
        });
        let (copy, preview) = looks.await.map_err(|err| err.to_string())??;
        let Some(now) = preview.now.filter(|_| !preview.files.is_empty()) else {
            return Ok(Default::default());
        };
        let edits = preview
            .files
            .iter()
            .map(|path| Access::Edit { path: path.clone() });
        let edits: Vec<Access> = edits.collect();
        let mut what = format!("bring the team's work over: {}", listed(&preview.files));
        if !preview.executable.is_empty() {
            what.push_str(&format!(
                " — made executable: {}",
                listed(&preview.executable)
            ));
        }
        self.gate
            .in_mode(self.mode)
            .judge_all(TAKE, &edits, &what)
            .await?;
        let (home, own, files) = (self.home, self.own, preview.files);
        let applied = tokio::task::spawn_blocking(move || {
            let mut kept = None;
            let taking =
                worktree::apply_after(&copy.tree, &copy.start, &now, &copy.head, |taking| {
                    kept = keep_what_goes(&home, &copy.tree, taking)?;
                    Ok(())
                })?;
            drop(own);
            let deleted = taking.deleted.len();
            let took = Took {
                files: taking.files.len() - deleted,
                deleted,
                kept,
            };
            Ok((files, took))
        });
        applied.await.map_err(|err| err.to_string())?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_named_as_an_agent_in_a_folder_of_the_copy_sees_it() {
        let (home, repo) = worktree::testing::repo("squad-names");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(repo.join("app/src")).unwrap();
        std::fs::write(repo.join("app/src/a.txt"), "a").unwrap();
        let made = make(&home, &repo.join("app"), 2).unwrap();
        assert_eq!(made.copies.len(), 2);
        let own = &made.copies[1];
        assert!(own.cwd.ends_with("app") && own.cwd.is_dir());
        for (path, named) in [
            ("app/tests/a.rs", "tests/a.rs"),
            ("app", ""),
            ("tests/a.rs", "../tests/a.rs"),
            ("application/a.rs", "../application/a.rs"),
        ] {
            assert_eq!(own.named(path), named, "{path}");
        }
        // Without a repository there is no team, and nothing is left of the try.
        let folder = home.join("folder");
        std::fs::create_dir(&folder).unwrap();
        assert_eq!(make(&home, &folder, 1).unwrap_err(), tr!(squad_no_repo));
        let copies: Vec<PathBuf> = made
            .copies
            .iter()
            .map(|own| own.copy.tree.place.clone())
            .collect();
        drop(made);
        assert!(copies.iter().all(|copy| !copy.exists()));
        let _ = std::fs::remove_dir_all(home.parent().unwrap());
    }
}
