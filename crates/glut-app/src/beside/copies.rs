//! A subagent that changes files beside the turn works in a copy of the repository of its own (#135): made once it has
//! a place, with tools that reach the copy alone under the session's own gate, and kept after it until its model takes
//! the work over ([`crate::helpers::TAKE`]) or the conversation closes. The copy itself, its look and its take are
//! those of a lead's helper ([`crate::own_copy`]).

use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use glut::background::Ended;
use glut::paths::Real as _;
use glut::permissions::settings::SandboxSettings;
use glut::planning::unforged;
use glut::tools::search;
use glut::{Message, OwnCopy, Subagent, Toolbox, setup, skills};
use tokio::sync::mpsc;

use super::{Hands, NAME_COLUMNS, Told, name_of};
use crate::helpers::TAKE;
use crate::own_copy::{Copy, Look};
use crate::session::{self, Engine, Parts};
use crate::{text, texts, worktree};

/// The most files the model is told of by name.
const FILES_NAMED: usize = 12;
/// The most columns of a file's name there.
const FILE_COLUMNS: usize = 120;

/// What a subagent changed in its copy and nobody took over yet, as the owner sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Untaken {
    pub number: u64,
    /// What it did, in its model's words.
    pub label: String,
    /// In how many files; `None` where that could not be read.
    pub files: Option<usize>,
}

impl Untaken {
    /// How much there is to take, in the owner's words.
    pub fn said(&self) -> String {
        files_said(self.files)
    }

    /// Whose work it is, and how much.
    pub(super) fn named(&self) -> String {
        let name = text::cut(&text::clean(&self.label), NAME_COLUMNS);
        format!("{name} ({})", self.said())
    }
}

/// Work not taken yet, in `files` files where that is known.
pub(super) fn files_said(files: Option<usize>) -> String {
    match files {
        Some(files) => texts::t().beside_untaken.of(files as u64),
        None => tr!(beside_untaken_some).to_owned(),
    }
}

/// The copies of a conversation's subagents that ended, their work not taken yet.
pub(super) struct Copies {
    untaken: BTreeMap<u64, Left>,
    /// Each copy holds one until its folder is gone.
    stands: mpsc::Sender<()>,
    /// Ends once none is held any more.
    gone: mpsc::Receiver<()>,
}

struct Left {
    /// The `task` call that asked for it.
    task: String,
    shown: Untaken,
    place: Place,
}

impl Default for Copies {
    fn default() -> Self {
        let (stands, gone) = mpsc::channel(1);
        Copies {
            untaken: BTreeMap::new(),
            stands,
            gone,
        }
    }
}

impl Copies {
    pub(super) fn untaken(&self) -> impl Iterator<Item = &Untaken> {
        self.untaken.values().map(|left| &left.shown)
    }

    /// The copy subagent `number` left its work in.
    pub(super) fn of(&self, number: u64) -> Option<&Copy> {
        self.untaken.get(&number).map(|left| &left.place.copy)
    }

    /// Subagent `number`'s work is taken: its copy goes.
    pub(super) fn taken(&mut self, number: u64) {
        self.untaken.remove(&number);
    }

    /// Those a part of their conversation still speaks of, by the call that asked for each; the others go.
    pub(super) fn within(mut self, conversation: &[Message]) -> Self {
        let calls = || conversation.iter().flat_map(|message| &message.tool_calls);
        // One a script asked for carries the script's call and a number behind it.
        let is = |call: &str, task: &str| {
            let rest = task.strip_prefix(call);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        };
        self.untaken
            .retain(|_, left| calls().any(|call| is(&call.id, &left.task)));
        self
    }

    /// Every one goes; the future ends once those still at work took theirs along, and all folders are gone.
    pub(super) fn go(self) -> impl Future<Output = ()> + Send + use<> {
        let mut gone = self.gone;
        async move { while gone.recv().await.is_some() {} }
    }
}

/// A subagent's own copy: dropped, it is removed.
pub(super) struct Place {
    copy: Copy,
    /// Where the subagent stands in it: where the session's folder is in the repository.
    cwd: PathBuf,
    /// What its commands may not read: the session's repository.
    hidden: Vec<PathBuf>,
    /// The snapshots of its steps, which nobody goes back to after it.
    snapshots: Option<PathBuf>,
    /// Tells other programs that the copy is somebody's.
    held: Option<File>,
    stands: Option<mpsc::Sender<()>>,
}

impl Place {
    /// The copy for subagent `number` of the session of `parts`. Blocks: git runs.
    fn make(parts: &Parts, number: u64, stands: mpsc::Sender<()>) -> Result<Self, String> {
        let lead = &parts.config.cwd;
        let made = Copy::make(&parts.home, lead, &format!("glut/{}", name_of(number)))?;
        let mut place = Place {
            held: worktree::hold(&made.copy.tree),
            cwd: made.copy.tree.place.clone(),
            copy: made.copy,
            hidden: made.hidden,
            snapshots: None,
            stands: Some(stands),
        };
        let within = place.within(lead).unwrap_or(Path::new("")).to_owned();
        place.cwd = place.copy.tree.place.join(within);
        place.cwd = place.cwd.real().map_err(
            |_| "git keeps nothing of this folder, so a copy of the repository has none of it",
        )?;
        // Git may keep a link there where the session has a folder by now.
        if !place.cwd.starts_with(&place.copy.tree.place) {
            return Err(
                "this folder is a link in the repository, which a copy does not follow".into(),
            );
        }
        let store = |root| glut::snapshot::store_of(root, &place.cwd);
        place.snapshots = parts.config.snapshots.as_deref().map(store);
        if !made.left_out.is_empty() {
            let note = format!(
                "the copy of {} leaves out: {}",
                name_of(number),
                named(&made.left_out)
            );
            parts.glut_notes.send(note);
        }
        Ok(place)
    }

    /// `path` below the repository's top, where it lies in it.
    fn within<'a>(&self, path: &'a Path) -> Option<&'a Path> {
        path.strip_prefix(&self.copy.tree.repo.top).ok()
    }

    /// The session's `settings` as they hold here: what they name in the repository is meant in the copy. The
    /// repository itself is kept from what runs here by its tools ([`Self::tools`]).
    fn settings(&self, settings: &SandboxSettings) -> SandboxSettings {
        let mine = |path: &PathBuf| match self.within(path) {
            Some(within) => self.copy.tree.place.join(within),
            None => path.clone(),
        };
        SandboxSettings {
            allow_write: settings.allow_write.iter().map(mine).collect(),
            deny_read: settings.deny_read.iter().map(mine).collect(),
            ..settings.clone()
        }
    }

    /// Its tools: the files, the shell, the web and the owner's skills, all in the copy, judged by the session's gate
    /// as it stands — no server, no Keychain, no folder beside, nothing of the session's own (its agents, its memory).
    async fn tools(&self, parts: &Parts, sandbox: SandboxSettings) -> Result<Toolbox, String> {
        let gate = parts.tools.gate().ok_or("no gate judges its calls")?;
        let dirs = &parts.config.skill_dirs;
        // A copy is no folder the owner trusted.
        let (catalog, _) = skills::Catalog::load(&parts.home, &self.cwd, false, dirs);
        let searches = parts.tools.names().iter().any(|name| name == search::NAME);
        let extras = setup::Extras {
            search: searches.then(session::web_search),
            ..setup::Extras::default()
        };
        let tools = setup::toolbox(
            &self.cwd,
            &Arc::new(catalog),
            gate.for_copy(&self.cwd),
            Vec::new(),
            sandbox,
            extras,
            &mut parts.sink.clone(),
        )
        .await
        .map_err(|err| err.to_string())?;
        tools.keychain().set_session_open(false);
        tools.hide(self.hidden.clone());
        Ok(tools)
    }

    /// What subagent `number` left here for the session in `lead`: in how many files, and Glut's words on it for the
    /// model; `None` with them where there is nothing to take. Blocks: git runs.
    fn left(&self, number: u64, lead: &Path) -> (Option<Option<usize>>, String) {
        let name = name_of(number);
        let look = Look {
            name: name.clone(),
            copy: Some(self.copy.clone()),
            cwd: lead.to_path_buf(),
        };
        match look.run() {
            Ok(preview) if preview.files.is_empty() => {
                let said = "it changed no file that git keeps: there is nothing to take over, and its copy is gone \
                            with whatever it wrote where git ignores it";
                (None, said.to_owned())
            }
            Ok(preview) => {
                let count = preview.files.len();
                let said = format!(
                    "it changed {count} file(s) in its copy, none of them is in your folder yet: {files}. Take them \
                     over with `{TAKE}` and `helper` \"{name}\" before you commit: they go in only on the commit the \
                     copy was made from",
                    files = named(&preview.files)
                );
                (Some(Some(count)), said)
            }
            Err(why) => {
                let said = format!(
                    "what it changed in its copy cannot be taken over: {}. Do it yourself, or send a subagent anew",
                    plain(&why)
                );
                (Some(self.changed()), said)
            }
        }
    }

    /// In how many files the copy differs from what it began as.
    fn changed(&self) -> Option<usize> {
        let (tree, start) = (&self.copy.tree, &self.copy.start);
        let now = worktree::snapshot(tree).ok()?;
        let changes = worktree::changes(tree, start, &now).ok()?;
        Some(changes.files)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let (tree, snapshots) = (self.copy.tree.clone(), self.snapshots.take());
        let (held, stands) = (self.held.take(), self.stands.take());
        // On a thread of its own: whoever lets go may be the screen.
        std::thread::spawn(move || {
            let _ = worktree::remove(&tree, true);
            if let Some(snapshots) = snapshots {
                let _ = std::fs::remove_dir_all(snapshots);
            }
            drop((held, stands));
        });
    }
}

/// A few file names on one line, the rest counted, as Glut's own sentences may hold them: each in quotes, or one that
/// reads like a sentence would go on Glut's.
fn named(files: &[String]) -> String {
    let shown = files.iter().take(FILES_NAMED);
    let shown = shown.map(|file| format!("{:?}", plain(file)));
    let mut shown: Vec<String> = shown.collect();
    if files.len() > FILES_NAMED {
        shown.push(format!("and {} more", files.len() - FILES_NAMED));
    }
    shown.join(", ")
}

/// Words that may hold a name a model chose, in a sentence of Glut's.
fn plain(words: &str) -> String {
    let words = text::clean(words).replace('\n', " ");
    unforged(text::cut(&words, FILE_COLUMNS))
}

/// Whether the session of `parts` can give its subagents copies: a repository Glut copies as its folder stands now, and
/// Glut's own data outside it — what hides the one from a command would hide the copy too. Blocks: git runs.
pub(super) fn can_be_copied(parts: &Parts) -> bool {
    let cwd = &parts.config.cwd;
    let repo = worktree::repo_of(cwd).ok().flatten();
    let home = parts.home.opened();
    repo.is_some_and(|repo| {
        worktree::mirrors(&repo, cwd) && home.is_ok_and(|home| !home.starts_with(&repo.top))
    })
}

/// What a session's folder is, looked at once for the whole conversation: the `task` tool's description hangs on it,
/// and with it the provider's cache.
#[derive(Clone, Default)]
pub(super) struct Folder(Arc<OnceLock<bool>>);

impl Folder {
    /// Looks at it, away from the threads that run the turns.
    pub(super) async fn look(&self, parts: &Arc<Parts>) {
        if self.0.get().is_some() {
            return;
        }
        let (known, parts) = (Arc::clone(&self.0), Arc::clone(parts));
        let _ = tokio::task::spawn_blocking(move || {
            known.get_or_init(|| can_be_copied(&parts));
        })
        .await;
    }

    pub(super) fn can_be_copied(&self) -> bool {
        self.0.get() == Some(&true)
    }
}

impl Hands {
    /// Whether the session may have copies, whatever its folder is: it may take work over, from helpers as from
    /// subagents, and a sandbox holds its commands — nothing else keeps those in a copy from the repository.
    pub(super) fn may_give_copies(&self) -> bool {
        let parts = &self.parts;
        parts.pane_link.may_lead()
            && !parts.loop_link.on()
            && parts.tools.gate().is_some()
            && session::sandboxed(parts)
    }

    /// Whether a subagent that changes files gets a copy.
    pub(super) fn gives_copies(&self) -> bool {
        self.may_give_copies() && self.folder.can_be_copied()
    }

    /// Runs `subagent`, which changes files, in a copy made for it, and keeps the copy where there is work in it.
    pub(super) async fn run_in_a_copy(
        &self,
        mut subagent: Subagent,
        engine: &Engine,
        told: &mut Told,
    ) -> Ended {
        let model = engine.model.as_ref();
        let (place, tools, sandbox) = match self.place_if_wanted(&mut subagent).await {
            Some(Ok(made)) => made,
            Some(Err(why)) => {
                return subagent.fail(&format!(
                    "no copy of the project could be made for it, so it did not start: {}. Make the changes yourself",
                    plain(&why)
                ));
            }
            None => return subagent.run(model, &self.parts.tools, told).await,
        };
        let shown = Untaken {
            number: subagent.number(),
            label: subagent.label().to_owned(),
            files: None,
        };
        let task = subagent.id().to_owned();
        let own = OwnCopy {
            cwd: place.cwd.clone(),
            sandbox: Some(sandbox),
            tools: &tools,
        };
        let worked = subagent.run_in(own, model, told).await;
        // What it left running ends with its tools: nothing changes the copy any more.
        drop(tools);
        worked.end(Some(&self.keeps(place, task, shown).await))
    }

    /// The copy for `subagent` once it has a place: one that waits needs none yet, and one called off none at all.
    async fn place_if_wanted(
        &self,
        subagent: &mut Subagent,
    ) -> Option<Result<(Place, Toolbox, SandboxSettings), String>> {
        if !subagent.placed().await {
            return None;
        }
        let cancel = subagent.cancel();
        tokio::select! {
            made = self.place_for(subagent.number()) => Some(made),
            () = cancel.cancelled() => None,
        }
    }

    /// Keeps `place` where the subagent of the call `task` left work in it; Glut's words on that for the model.
    async fn keeps(&self, place: Place, task: String, mut shown: Untaken) -> String {
        let (number, lead) = (shown.number, self.parts.config.cwd.clone());
        let look = move || {
            let (left, said) = place.left(number, &lead);
            (place, left, said)
        };
        let Ok((place, left, said)) = tokio::task::spawn_blocking(look).await else {
            return "its copy could not be read and is gone".to_owned();
        };
        if let Some(files) = left {
            shown.files = files;
            let mut state = self.state();
            // Closed meanwhile, the copy goes at once: nobody is there to take from it.
            if !state.over {
                let left = Left { task, shown, place };
                state.copies.untaken.insert(number, left);
            }
        }
        said
    }

    /// The copy for subagent `number`, its tools and how what else runs there is held.
    async fn place_for(&self, number: u64) -> Result<(Place, Toolbox, SandboxSettings), String> {
        let parts = Arc::clone(&self.parts);
        let stands = self.state().copies.stands.clone();
        let made = tokio::task::spawn_blocking(move || Place::make(&parts, number, stands));
        let place = made.await.map_err(|err| err.to_string())??;
        let settings = self.parts.config.sandbox.as_ref();
        let sandbox = place.settings(settings.ok_or("its commands would run in no sandbox")?);
        let tools = place.tools(&self.parts, sandbox.clone()).await?;
        Ok((place, tools, sandbox))
    }
}
