//! What Glut does itself for a guided team, beside the surface: its copies made, the reviewer's tests kept, the parts
//! put together, the checks run, the work brought over. Each ends in a [`Did`] that goes back with the session's
//! reports.

use std::fs::File;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use glut::masks::Masks;
use glut::permissions::settings::SandboxSettings;
use glut::permissions::{Access, Answer, AskRequest, Gate, Mode};
use glut::tools::shell::{ShellOptions, shell_tools};
use tokio::sync::oneshot;

use super::line::{Checked, Clash, Stuck};
use crate::arena::{Took, keep_what_goes};
use crate::helpers::{TAKE, listed};
use crate::own_copy::{self, Copy, Look};
use crate::worktree::{self, Kept, Tree};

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
    /// The copy `made`, whose members stand where `cwd` is in the lead's repository.
    fn of(made: own_copy::Made, cwd: &Path) -> Result<Self, String> {
        // From here on a refusal takes the folder with it.
        let mut own = Own {
            cwd: made.copy.tree.place.clone(),
            held: worktree::hold(&made.copy.tree),
            copy: made.copy,
            hidden: made.hidden,
        };
        own.cwd = own.copy.stands_in(cwd)?;
        Ok(own)
    }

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

/// A copy held by something that may be called off anywhere: it is let go of beside whoever drops it.
pub struct Hold(Option<Arc<Own>>);

impl Hold {
    pub fn new(own: Arc<Own>) -> Self {
        Hold(Some(own))
    }

    fn own(&self) -> Arc<Own> {
        Arc::clone(self.0.as_ref().expect("held until it is dropped"))
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        let_go(self.0.take().into_iter().collect());
    }
}

/// The team's copies, made of the lead's folder as it stood then: the first is for the reviewer and the critic, who
/// read there what Glut lays into it, and each builder has one. What the team has made so far lies in none of them: it
/// is a tree in Glut's own store beside the first, which no command writes.
#[derive(Debug)]
pub struct Made {
    pub copies: Vec<Arc<Own>>,
    /// How that folder stood ([`worktree::stands_as`]).
    pub stood: String,
    /// What the copies leave out of it.
    pub left_out: Vec<String>,
}

/// The team's work as it was put together.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Work {
    /// Its tree, in the store of the first copy.
    pub tree: String,
    /// The tree each builder's own changes are measured from, in the store of its copy.
    pub bases: Vec<String>,
    /// The reviewer's tests: they stand in it as they were written.
    pub tests: Vec<Kept>,
}

/// What came of a job.
#[derive(Debug)]
pub enum Did {
    Copies(Result<Made, String>),
    /// How the lead's folder stands now.
    Stands(Result<String, String>),
    /// The work lies in the first copy, whose tree this is: whoever looks at it can be asked.
    Laid(Result<String, String>),
    /// The reviewer's tests are part of the work, and every builder of this round has them.
    Kept(Result<Work, String>),
    /// What the builders of this round made is part of the work, or what of it stood in the way; and the files the
    /// work changes by now.
    Joined(Work, Result<Vec<String>, Clash>),
    /// Glut's checks ran, or could not.
    Checked(Result<Vec<Checked>, String>),
    Taken(Result<(Vec<String>, Took), String>),
    /// The lead's question about its plan, which the owner reads now.
    Offered(AskRequest, oneshot::Sender<Answer>),
    /// The owner answered the plan: the mode they said yes to, `None` for a no.
    Answered(Option<Mode>),
}

/// The copies of a team of `builders` builders of the repository `cwd` lies in, below `home`. Blocks: git runs.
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
    for _ in 0..=builders {
        let mut copy = Copy::make(home, cwd, BRANCH)?;
        made.left_out = std::mem::take(&mut copy.left_out);
        made.copies.push(Arc::new(Own::of(copy, cwd)?));
    }
    Ok(made)
}

/// What the branch of a team's copy is called.
const BRANCH: &str = "glut/team";

/// The first copy, and those of the first `hands` builders with what their work is measured from.
type Hands<'a> = (&'a Tree, Vec<(&'a Tree, &'a mut String)>);

fn hands<'a>(
    copies: &'a [Arc<Own>],
    bases: &'a mut [String],
    hands: u8,
) -> Result<Hands<'a>, String> {
    let (first, others) = copies.split_first().ok_or("the team has no copy")?;
    let others = others.iter().map(|own| &own.copy.tree).zip(bases);
    Ok((&first.copy.tree, others.take(usize::from(hands)).collect()))
}

/// Makes what the reviewer wrote into the first copy since its tree was `before` part of `work`, and lays it into the
/// copies of the first `builders` builders. The first time that is all it wrote: a test may need a line elsewhere that
/// names it. Looking at its tests again it stands beside what was built, and by a builder's word: tests alone, then.
/// Blocks: git runs.
pub fn keep(
    copies: &[Arc<Own>],
    mut work: Work,
    before: &str,
    builders: u8,
) -> Result<Work, String> {
    let (first, others) = hands(copies, &mut work.bases, builders)?;
    let now = worktree::snapshot(first)?;
    let had = work.tests.clone();
    work.tests = worktree::tests_among(first, before, &now, work.tests)?;
    work.tree = match had.is_empty() {
        // Nobody else wrote there: all of it fits.
        true => worktree::gather(first, (before, &now), first, &work.tree, &work.tests)?.0,
        false => {
            let still = |test: &Kept| work.tests.iter().any(|now| now.path == test.path);
            let gone: Vec<Kept> = had.into_iter().filter(|test| !still(test)).collect();
            worktree::hold_in(first, &work.tree, &work.tests, &gone)?
        }
    };
    for (copy, base) in others {
        *base = worktree::lay(first, &work.tree, copy)?;
    }
    Ok(work)
}

/// Makes what the first `builders` builders changed part of `work`, and lays all of it into the copy of the first,
/// who goes on with it if it comes back. What went in is not brought again: another try begins with what did not. With
/// it the files the work changes, or what of whose part did not go in, no secret in it as `masks` know them. Blocks:
/// git runs.
pub fn join(
    copies: &[Arc<Own>],
    mut work: Work,
    builders: u8,
    masks: Option<&Masks>,
) -> (Work, Result<Vec<String>, Clash>) {
    let mut clash = Clash::default();
    // What is not one builder's fault the first hears of: it is whom the work comes back to.
    let went = join_into(copies, &mut work, builders, &mut clash).map_err(|why| {
        clash.0.push((0, Stuck::Whole(why)));
    });
    if let Some(masks) = masks {
        let stuck = clash.0.iter_mut().filter_map(|(_, stuck)| match stuck {
            Stuck::Files(files) => Some(files),
            Stuck::Whole(_) => None,
        });
        for left in stuck.flatten() {
            left.change = masks.mask(&left.change, "team part").text;
        }
    }
    match went {
        Ok(files) if clash.0.is_empty() => (work, Ok(files)),
        _ => (work, Err(clash)),
    }
}

fn join_into(
    copies: &[Arc<Own>],
    work: &mut Work,
    builders: u8,
    clash: &mut Clash,
) -> Result<Vec<String>, String> {
    let (first, mut others) = hands(copies, &mut work.bases, builders)?;
    for (at, (copy, base)) in (0_u8..).zip(others.iter_mut()) {
        let went = worktree::snapshot(copy).and_then(|now| {
            let made = (base.as_str(), now.as_str());
            stays_in(&copies[0], copy, made)?;
            let went = worktree::gather(copy, made, first, &work.tree, &work.tests)?;
            Ok((went, now))
        });
        match went {
            Ok(((tree, left), now)) => {
                (work.tree, **base) = (tree, now);
                if !left.is_empty() {
                    clash.0.push((at, Stuck::Files(left)));
                }
            }
            Err(why) => clash.0.push((at, Stuck::Whole(why))),
        }
    }
    // Where its own did not go in, that is nowhere else yet: the first keeps its folder as it is.
    if !clash.is_the_firsts()
        && let Some((copy, base)) = others.into_iter().next()
    {
        *base = worktree::lay(first, &work.tree, copy)?;
    }
    worktree::changed_between(first, &copies[0].copy.start, &work.tree)
}

/// Whether all that was changed in `copy` between two trees lies in the folder the team works in, which is the lead's:
/// nothing else could be brought over in the end.
fn stays_in(own: &Own, copy: &Tree, (start, now): (&str, &str)) -> Result<(), String> {
    if own.cwd == own.copy.tree.place {
        return Ok(());
    }
    let changed = worktree::changed_between(copy, start, now)?;
    let outside = |path: &&String| own.named(path).starts_with("../");
    match changed.iter().find(outside) {
        Some(path) => Err(format!(
            "{} lies outside the folder your team works in: put it back as it was",
            own.named(path)
        )),
        None => Ok(()),
    }
}

/// How Glut runs a team's checks.
pub struct Checks {
    /// The first copy, whose store holds the work.
    pub own: Hold,
    pub work: Work,
    pub commands: Vec<String>,
    /// The lead's folder, and the home the copy they run in is made below.
    pub cwd: PathBuf,
    pub home: PathBuf,
    /// The gate of the session the owner started the team in, and the mode they approved the plan into.
    pub gate: Arc<Gate>,
    pub mode: Mode,
    pub sandbox: Option<SandboxSettings>,
    pub masks: Option<Masks>,
}

impl Checks {
    /// Every command, one after the other, each in a shell of its own, held as a builder's is — in a copy made afresh
    /// of the work alone, where no builder ever wrote: a program one left where git looks at nothing is not there. The
    /// owner approved them with the plan: only what `auto` asks about is asked again, and each host as in their mode.
    ///
    /// # Errors
    ///
    /// No such copy could be made: nothing was checked.
    pub async fn run(self) -> Result<Vec<Checked>, String> {
        let (home, cwd) = (self.home.clone(), self.cwd.clone());
        let (own, tree) = (self.own.own(), self.work.tree.clone());
        let fresh = tokio::task::spawn_blocking(move || {
            let made = Copy::afresh(&home, &own.copy.tree, &tree, BRANCH);
            // Not on the runtime's threads: whoever lets go last removes the folder.
            drop(own);
            Own::of(made?, &cwd).map(|own| Hold::new(Arc::new(own)))
        });
        let fresh = fresh.await.map_err(|err| err.to_string())??;
        let mut checked = Vec::new();
        for command in &self.commands {
            checked.push(match self.one(&fresh.own(), command).await {
                Ok((ok, output)) => Checked {
                    command: command.clone(),
                    ok,
                    output: self.shown(output),
                },
                Err(why) => Checked {
                    command: command.clone(),
                    ok: false,
                    output: why,
                },
            });
        }
        Ok(checked)
    }

    async fn one(&self, own: &Own, command: &str) -> Result<(bool, String), String> {
        let mut toolbox = glut::Toolbox::new();
        let gate = self.gate.for_copy(&own.cwd).for_checks(self.mode);
        toolbox.set_gate(Arc::new(gate));
        let mut options = ShellOptions::from_environment();
        options.sandbox.clone_from(&self.sandbox);
        options.confinement = toolbox.confinement().clone();
        toolbox.hide(own.hidden.clone());
        let tests = self.work.tests.iter().map(|test| own.named(&test.path));
        toolbox.keep_shut(&own.cwd, &tests.collect::<Vec<_>>(), SHUT);
        let shell = shell_tools(&own.cwd, options).map_err(|err| err.to_string())?;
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
    /// The first copy, whose store holds the work.
    pub own: Hold,
    /// The tree that is brought over: the one that was checked and read, whatever lies in a folder by now.
    pub tree: String,
    /// The lead's folder, and the home the folder before is kept in.
    pub cwd: PathBuf,
    pub home: PathBuf,
    pub gate: Arc<Gate>,
    /// The mode the owner approved the plan into: each file is judged as an edit in it.
    pub mode: Mode,
    /// The owner said to bring it over as it is: onto whatever is committed there by now.
    pub forced: bool,
    /// Set once the owner ended the team: nothing is written from then on.
    pub over: Arc<AtomicBool>,
}

impl Brings {
    /// The files brought over, uncommitted, and how the folder before comes back.
    ///
    /// # Errors
    ///
    /// Why nothing was: the folder is as it was.
    pub async fn run(self) -> Result<(Vec<String>, Took), String> {
        let (own, cwd, forced) = (self.own.own(), self.cwd.clone(), self.forced);
        let tree = self.tree.clone();
        let looks = tokio::task::spawn_blocking(move || {
            let mut copy = own.copy.clone();
            if forced {
                copy.head = worktree::head(&copy.tree.repo)?;
            }
            let look = Look {
                name: "the team".to_owned(),
                copy: Some(copy.clone()),
                cwd,
                now: Some(tree),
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
        let (home, own, files) = (self.home.clone(), self.own.own(), preview.files);
        let over = self.over;
        let applied = tokio::task::spawn_blocking(move || {
            let mut kept = None;
            let taking =
                worktree::apply_after(&copy.tree, &copy.start, &now, &copy.head, |taking| {
                    kept = keep_what_goes(&home, &copy.tree, taking)?;
                    match over.load(Ordering::SeqCst) {
                        true => Err("the team was ended".into()),
                        false => Ok(()),
                    }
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
        assert_eq!(
            made.copies.len(),
            3,
            "one for each builder, one to look at it"
        );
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
        // Only what lies in the lead's folder can come over: more is said while somebody can still change it.
        let work = Work {
            tree: own.copy.start.clone(),
            bases: vec![own.copy.start.clone(); 2],
            tests: Vec::new(),
        };
        std::fs::write(own.cwd.join("src/b.txt"), "b").unwrap();
        let (work, went) = join(&made.copies, work, 2, None);
        assert_eq!(went.unwrap(), ["app/src/b.txt"]);
        let top = &made.copies[2].copy.tree.place;
        std::fs::write(top.join("beside.txt"), "b").unwrap();
        let (work, went) = join(&made.copies, work, 2, None);
        let Clash(stood) = went.unwrap_err();
        assert!(
            matches!(&stood[..], [(1, Stuck::Whole(why))] if why.contains("../beside.txt")),
            "{stood:?}"
        );
        // Both write the same file: the second's change of it is told, no secret in it, and what else it made is in.
        std::fs::remove_file(top.join("beside.txt")).unwrap();
        let key = format!("ghp_{}", "a1B2c3D4e5F6".repeat(3));
        for (at, own) in made.copies[1..].iter().enumerate() {
            std::fs::write(own.cwd.join("src/list.txt"), format!("{at} {key}\n")).unwrap();
            std::fs::write(own.cwd.join(format!("src/{at}.txt")), "own\n").unwrap();
        }
        let masks = Masks::default();
        let (work, went) = join(&made.copies, work, 2, Some(&masks));
        let Clash(stood) = went.unwrap_err();
        let [(1, Stuck::Files(left))] = &stood[..] else {
            panic!("{stood:?}");
        };
        let [left] = &left[..] else {
            panic!("{left:?}");
        };
        assert_eq!(left.path, "app/src/list.txt");
        assert!(left.change.contains("+1 ") && !left.change.contains(&key));
        // The first goes on with all that is in, the second's too.
        let first = &made.copies[1].cwd;
        assert!(first.join("src/1.txt").exists());
        let list = std::fs::read_to_string(first.join("src/list.txt")).unwrap();
        assert!(list.starts_with("0 "));
        let (_, went) = join(&made.copies, work, 1, None);
        assert_eq!(went.unwrap().len(), 4);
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
