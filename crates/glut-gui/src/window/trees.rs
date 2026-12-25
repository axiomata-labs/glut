//! Sessions that work in a worktree of their own (S7, S9): the files on a branch of their own, below `~/.glut`, so that
//! what one session changes is in nobody's way. The window makes one for a new session, and at the owner's word takes
//! its work over into the project's folder or removes it — the session ends first, its conversation stays.

use std::path::{Path, PathBuf};
use std::time::Duration;

use glut_app::held::{By, Held, Taken};
use glut_app::worktree::{self, Look, Standing, Stopped, Tree};
use glut_app::{projects, text, tr};
use gpui_kit::{AppContext as _, Context};
use schimmer::parts::{Dialog, Key, Toast, show_toast};

use super::commands::Question;
use super::{ENDING_LOOK, ENDING_WAIT, GlutWindow, Next, PageKind, ReadOnly, Stage, came, panel};
use crate::live::{Live, Wanted};
use crate::texts::{fill, t};

/// A worktree that takes longer than this to make is spoken of.
const MAKING_SHOWS: Duration = Duration::from_millis(700);
/// The most characters of a session's name a dialog's title shows.
const NAME_CELLS: usize = 40;

/// A session's worktree the owner is asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Leaves {
    id: String,
    name: String,
    project: PathBuf,
    tree: Tree,
    look: Look,
    asks: Asks,
}

impl Leaves {
    /// What to ask about the worktree of the session called `name`: whether to take its work over, where `takes`.
    ///
    /// # Errors
    ///
    /// The project's folder is on no branch the work could go into.
    pub(super) fn of(
        id: String,
        name: &str,
        project: PathBuf,
        tree: Tree,
        look: Look,
        takes: bool,
    ) -> Result<Self, &'static str> {
        let asks = match (takes, look.standing.uncommitted, look.standing.ahead) {
            (false, _, _) | (true, 0, 0) => Asks::Drop,
            _ if look.strayed.is_some() => Asks::Return,
            (true, 0, _) if tree.into.is_none() => return Err(tr!(repo_no_branch)),
            (true, 0, _) => Asks::Take,
            (true, _, _) => Asks::Commit,
        };
        Ok(Self {
            id,
            name: text::cut(&text::clean(name).replace('\n', " "), NAME_CELLS),
            project,
            tree,
            look,
            asks,
        })
    }

    /// The same worktree, something else `asks` about it.
    #[must_use]
    pub(super) fn asking(self, asks: Asks) -> Self {
        Self { asks, ..self }
    }

    /// `text` with what is known of the worktree in it.
    fn fill(&self, text: &str) -> String {
        let clean = |branch: Option<&str>| text::clean(branch.unwrap_or_default());
        let (branch, into) = (
            clean(Some(&self.tree.branch)),
            clean(self.tree.into.as_deref()),
        );
        let now = clean(self.look.strayed.as_deref());
        let held = match self.asks {
            Asks::Drop | Asks::Delete => self.look.lost,
            _ => self.look.standing,
        };
        let files = match &self.asks {
            Asks::Merge(files) => worktree::first_of(files),
            _ => worktree::first_of(&self.look.ignored),
        };
        let known: [(&str, &dyn std::fmt::Display); 6] = [
            ("name", &self.name),
            ("branch", &branch),
            ("into", &into),
            ("now", &now),
            ("held", &held.said()),
            ("files", &files),
        ];
        fill(text, &known)
    }

    /// The question, what there is to know before it is answered, and what a yes does.
    fn says(&self) -> (String, String, &'static str) {
        let texts = t();
        let own = self.tree.has_own_branch();
        let lost = self.look.lost.loses_work();
        let (title, about, yes) = match &self.asks {
            Asks::Take => {
                let about = if own {
                    texts.tree_take_about
                } else {
                    texts.tree_keeps_take
                };
                (texts.tree_take_title, about, texts.tree_take_yes)
            }
            Asks::Commit => (
                texts.tree_commit_title,
                texts.tree_commit_about,
                texts.tree_commit_yes,
            ),
            Asks::Return => (
                texts.tree_stray_title,
                texts.tree_stray_about,
                texts.tree_commit_yes,
            ),
            Asks::Merge(_) => (
                texts.tree_merge_title,
                texts.tree_merge_about,
                texts.tree_commit_yes,
            ),
            Asks::Drop => {
                let about = if lost {
                    texts.tree_drop_loses
                } else if self.look.standing.loses_work() {
                    texts.tree_drop_keeps
                } else {
                    texts.tree_drop_empty
                };
                (texts.tree_drop_title, about, texts.tree_drop_yes)
            }
            Asks::Delete => {
                let about = if lost {
                    texts.tree_delete_loses
                } else {
                    texts.tree_delete_files
                };
                (texts.tree_delete_title, about, texts.tree_delete_yes)
            }
        };
        let mut about = self.fill(about);
        let goes = matches!(self.asks, Asks::Take | Asks::Drop | Asks::Delete);
        if goes && !self.look.ignored.is_empty() {
            about = format!("{about}\n\n{}", self.fill(texts.tree_ignored));
        }
        (self.fill(title), about, yes)
    }

    /// The owner's words that have its agent do what a take-over waits for.
    fn request(&self) -> Option<String> {
        let texts = t();
        let words = match self.asks {
            Asks::Commit => texts.tree_commit_words,
            Asks::Return => texts.tree_stray_words,
            Asks::Merge(_) => texts.tree_merge_words,
            Asks::Take | Asks::Drop | Asks::Delete => return None,
        };
        Some(self.fill(words))
    }
}

/// What the owner is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Asks {
    /// Whether its work goes into the project's folder.
    Take,
    /// Whether its agent is told to commit first: a take-over brings what is committed.
    Commit,
    /// Whether its agent is told to bring it back to its own branch first: another is checked out there.
    Return,
    /// Whether its agent is told to settle what both sides changed, in these files.
    Merge(Vec<String>),
    /// Whether it goes, with what it holds.
    Drop,
    /// Whether it goes with its session, which is deleted.
    Delete,
}

/// The lock of the session `id`, once its end is over where it ends right now.
fn held_after_end(home: &Path, id: &str) -> Result<Option<Held>, String> {
    let until = std::time::Instant::now() + ENDING_WAIT;
    loop {
        match Held::take(home, id, By::Window) {
            Ok(held) => return Ok(held),
            Err(taken) if taken.is_ours() && std::time::Instant::now() < until => {
                std::thread::sleep(ENDING_LOOK);
            }
            Err(Taken(_)) => return Err(t().session_open_delete.to_owned()),
        }
    }
}

impl GlutWindow {
    /// A new session in a worktree of its own: of `project`, or of the open one, its branch `named` so where a name is
    /// given, playing `role`.
    pub(crate) fn new_in_tree(
        &mut self,
        project: Option<PathBuf>,
        named: String,
        role: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = project.or_else(|| self.project.clone()) else {
            return;
        };
        if self.behind_dialog(cx) || self.treeing.is_some() {
            return;
        }
        self.panel_done(cx);
        // Nothing was said yet in the one the owner has: that is the new one.
        let empty = |live: &Live| live.kept.title.is_empty() && live.tree.is_some();
        if self.project.as_ref() == Some(&project)
            && matches!(&self.stage, Stage::Talking(live) if empty(live))
        {
            return self.turn_to(PageKind::Conversation, cx);
        }
        self.drop_load();
        // Else the next of them would come first, and the worktree go again.
        self.sides.goes_alone();
        let load = self.loads;
        self.treeing = Some(load);
        let home = self.home.clone();
        let made = cx.background_spawn(async move {
            let tree = worktree::begin(&home, &project, &named)?;
            let beside = worktree::uncommitted_beside(&tree).unwrap_or_default();
            Ok::<_, String>((tree, beside))
        });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            this.update(cx, |view, cx| {
                view.treeing = None;
                match made {
                    Ok((tree, beside)) if view.loads == load => {
                        Self::tell_beside(beside, cx);
                        let mut wanted = Wanted::new(tree.place.clone());
                        wanted.tree = Some(tree);
                        wanted.role = role;
                        view.open(wanted, cx);
                    }
                    // The owner went elsewhere meanwhile.
                    Ok((tree, _)) => {
                        view.drop_tree(tree, cx);
                        show_toast(Toast::new(t().tree_called_off, t().dismiss), cx);
                    }
                    Err(reason) => {
                        view.sides.goes_on();
                        panel::grave(text::sentence(&text::clean(&reason)), cx);
                    }
                }
            })
            .ok();
        })
        .detach();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MAKING_SHOWS).await;
            this.update(cx, |view, cx| {
                if view.tree_comes() {
                    show_toast(Toast::new(t().tree_making, t().dismiss), cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Whether a worktree is being made that the window goes to: the owner went nowhere else since.
    pub(super) fn tree_comes(&self) -> bool {
        self.treeing == Some(self.loads)
    }

    /// Says that a new worktree lacks the `files` nobody committed in the project's folder.
    pub(super) fn tell_beside(files: usize, cx: &mut Context<Self>) {
        if files > 0 {
            let lacks = Standing {
                uncommitted: files,
                ahead: 0,
            };
            let said = fill(t().tree_begins, &[("n", &lacks.said())]);
            show_toast(Toast::new(said, t().dismiss), cx);
        }
    }

    /// A new session in the worktree `folder`, beside the one that works there.
    pub(super) fn new_here(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.panel_done(cx);
        let empty = |live: &Live| live.kept.title.is_empty() && live.folder == folder;
        if matches!(&self.stage, Stage::Talking(live) if empty(live)) {
            self.turn_to(PageKind::Conversation, cx);
        } else if !self.behind_dialog(cx) {
            self.drop_load();
            self.open(Wanted::new(folder), cx);
        }
    }

    /// Whether a session of the window works in `folder` or below it, or is about to.
    fn works_in(&self, folder: &Path) -> bool {
        let begins = match &self.stage {
            Stage::Starting(wanted)
            | Stage::Trusting { wanted, .. }
            | Stage::Lacking { wanted, .. } => wanted.folder.starts_with(folder),
            _ => false,
        };
        begins
            || self.each_live().any(|live| live.folder.starts_with(folder))
            || self.team.elsewhere_in(folder)
    }

    /// `live`, which the window has let go of, does not take its worktree with it where another session is there.
    pub(super) fn leave_shared_tree(&self, live: &mut Live) {
        if self.works_in(&live.folder) {
            live.tree = None;
        }
    }

    /// Before all sessions end at once: a worktree two of them work in is nobody's to take with them.
    pub(super) fn keep_shared_trees(&mut self) {
        let folders: Vec<PathBuf> = self.each_live().map(|live| live.folder.clone()).collect();
        let shared = |folder: &Path| folders.iter().filter(|other| *other == folder).count() > 1;
        let shown = match &mut self.stage {
            Stage::Talking(live) => Some(live),
            _ => None,
        };
        let behind = self.behind.iter_mut().map(|one| &mut one.live);
        for live in shown.into_iter().chain(behind) {
            if shared(&live.folder) {
                live.tree = None;
            }
        }
    }

    /// A worktree nobody worked in goes again; one that holds something stays, and the owner is told where.
    pub(super) fn drops(&mut self, tree: Option<Tree>, cx: &mut Context<Self>) {
        if let Some(tree) = tree {
            self.drop_tree(tree, cx);
        }
    }

    /// Removes a worktree made for a session that never came to be, where nothing of anybody's is in it.
    pub(super) fn drop_tree(&mut self, tree: Tree, cx: &mut Context<Self>) {
        let (told, waits) = tokio::sync::oneshot::channel();
        let ending = self.runtime.spawn_blocking(move || {
            let _ = told.send(worktree::remove_unused(&tree));
        });
        self.ending.push(ending);
        cx.spawn(async move |_, cx| {
            let Some(gone) = came(waits, cx).await else {
                return;
            };
            if let Err(reason) = gone {
                let said = text::sentence(&text::clean(&reason));
                cx.update(|cx| panel::grave(said, cx));
            }
        })
        .detach();
    }

    /// Whether the session `id` works in a worktree of Glut's: its folder and its project.
    fn tree_of(&self, id: &str, cx: &gpui_kit::App) -> Option<(PathBuf, PathBuf)> {
        let live = self.each_live().find(|live| live.kept.id == id);
        let (folder, project) = match live {
            Some(live) => {
                let project = live.kept.project.clone();
                let of = || projects::of(&live.folder, &self.home).project;
                (live.folder.clone(), project.unwrap_or_else(of))
            }
            None => self.panel.read(cx).place_of(id)?,
        };
        (worktree::is_ours(&self.home, &folder) && folder != project).then_some((folder, project))
    }

    /// Asks the owner about the worktree of the session `id`: whether its work goes into the project's folder, or —
    /// not to `take` it — whether the worktree goes with what it holds.
    pub(crate) fn ask_tree(&mut self, id: &str, takes: bool, cx: &mut Context<Self>) {
        let Some((folder, project)) = self.tree_of(id, cx) else {
            return;
        };
        if self.behind_dialog(cx) {
            return;
        }
        let goes = self.goes(id, cx);
        let stays = [
            (goes.looping, t().tree_loops),
            (
                goes.works || goes.beside.is_some() || goes.job || goes.waits || goes.helpers,
                t().tree_busy,
            ),
            (goes.notes, t().tree_notes),
        ];
        if let Some((_, why)) = stays.into_iter().find(|(stays, _)| *stays) {
            return panel::grave(why, cx);
        }
        if self.shares(&folder, id, cx) {
            return panel::grave(t().tree_shared, cx);
        }
        let name = self.called(id, cx);
        let (id, home, of) = (id.to_owned(), self.home.clone(), project.clone());
        let read = cx.background_spawn(async move {
            let tree = worktree::found(&home, &of, &folder)?;
            let look = worktree::look(&tree)?;
            Ok::<_, String>((tree, look))
        });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            this.update(cx, |view, cx| {
                if view.behind_dialog(cx) {
                    return;
                }
                let (tree, look) = match read {
                    Ok(read) => read,
                    Err(reason) => return panel::grave(text::sentence(&text::clean(&reason)), cx),
                };
                match Leaves::of(id, &name, project, tree, look, takes) {
                    Ok(leaves) => view.ask_owner(Question::Tree(Box::new(leaves))),
                    Err(reason) => panel::grave(text::sentence(reason), cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// What the session `id` is called, running or kept.
    fn called(&self, id: &str, cx: &gpui_kit::App) -> String {
        let live = self.each_live().find(|live| live.kept.id == id);
        let name = live.map(|live| self.name_of(live, cx));
        name.unwrap_or_else(|| self.panel.read(cx).title_of(id))
    }

    /// Whether another session works in `folder` than `id`: here, or in another Glut.
    fn shares(&self, folder: &Path, id: &str, cx: &gpui_kit::App) -> bool {
        let here = self
            .each_live()
            .any(|live| live.kept.id != id && live.folder == folder);
        here || self.panel.read(cx).open_in(folder, id)
    }

    pub(super) fn tree_dialog(&self, leaves: &Leaves, cx: &mut Context<Self>) -> Dialog {
        let (title, about, yes) = leaves.says();
        let yes = Key::new("tree-yes", yes)
            .on_click(Self::on_yes(cx, |view, cx| view.tree_answer(true, cx)));
        Dialog::new("tree", title)
            .body(about)
            .key(
                Key::new("tree-no", t().cancel)
                    .on_click(cx.listener(|view, _, _, cx| view.tree_answer(false, cx))),
            )
            .key(match leaves.asks {
                Asks::Drop | Asks::Delete => yes.grave(),
                _ => yes.primary(),
            })
    }

    pub(super) fn tree_answer(&mut self, yes: bool, cx: &mut Context<Self>) {
        if let Some(Question::Tree(leaves)) = self.asking.take()
            && yes
        {
            match (leaves.request(), &leaves.asks) {
                (Some(words), _) => self.ask_agent(*leaves, words, cx),
                (None, Asks::Delete) => {
                    let Leaves { id, tree, look, .. } = *leaves;
                    self.delete_all(vec![id.clone()], vec![(id, tree, look.mark)], cx);
                }
                (None, _) => self.leave_tree(*leaves, cx),
            }
        }
        cx.notify();
    }

    /// Goes to the session and puts `words` to its agent into the field: the owner sends them.
    fn ask_agent(&mut self, leaves: Leaves, words: String, cx: &mut Context<Self>) {
        let shown = self
            .shown_session()
            .is_some_and(|kept| kept.id == leaves.id);
        if !shown {
            self.go(
                Next::Session {
                    id: leaves.id,
                    project: leaves.project,
                    find: None,
                },
                cx,
            );
        }
        self.give_back(words, cx);
        self.keys_to_message(cx);
    }

    /// Ends the session, then takes its work over or removes its worktree. The one the window showed is there again
    /// after: it goes on in the project's folder once that has its work.
    fn leave_tree(&mut self, leaves: Leaves, cx: &mut Context<Self>) {
        let Leaves {
            id,
            project,
            tree,
            look,
            asks,
            ..
        } = leaves.clone();
        // Another agent may have written to it since, or a loop begun.
        let goes = self.goes(&id, cx);
        let works = goes.works || goes.beside.is_some() || goes.looping;
        if works || self.shares(&tree.place, &id, cx) {
            return panel::grave(t().tree_busy, cx);
        }
        // Whatever comes of it, the session goes on as the owner set it up.
        self.remember(&id);
        let shown = self.shown_session().is_some_and(|kept| kept.id == id);
        if shown {
            self.end_shown(cx);
        } else {
            self.end_behind(&id, cx);
        }
        self.sync_team(cx);
        self.drop_load();
        let load = self.loads;
        let takes = asks == Asks::Take;
        let (home, of) = (self.home.clone(), id.clone());
        let (done, waits) = tokio::sync::oneshot::channel();
        let ending = self.runtime.spawn_blocking(move || {
            let held = held_after_end(&home, &of).map_err(Stopped::from);
            let left = held.and_then(|_held| {
                // What the owner said yes to is what they were shown.
                if worktree::look(&tree)?.mark != look.mark {
                    return Err(t().tree_changed.into());
                }
                if takes {
                    return worktree::take_over(&tree);
                }
                worktree::remove(&tree, true)?;
                Ok(tr!(worktree_gone, branch = tree.branch))
            });
            let _ = done.send(left);
        });
        self.ending.push(ending);
        cx.spawn(async move |this, cx| {
            let Some(left) = came(waits, cx).await else {
                return;
            };
            this.update(cx, |view, cx| {
                let on = (takes && left.is_ok()).then_some(ReadOnly::Gone);
                match left {
                    Ok(said) => {
                        let said = text::sentence(&text::clean(&said));
                        show_toast(Toast::new(said, t().dismiss), cx);
                    }
                    // Its agent can settle that, at the owner's word.
                    Err(stopped) if !stopped.conflicts.is_empty() && !view.behind_dialog(cx) => {
                        let leaves = leaves.asking(Asks::Merge(stopped.conflicts));
                        view.ask_owner(Question::Tree(Box::new(leaves)));
                    }
                    Err(stopped) => {
                        panel::grave(text::sentence(&text::clean(&stopped.says)), cx);
                    }
                }
                if shown && view.loads == load && matches!(view.stage, Stage::Closed) {
                    view.load(id, Some(project), on, cx);
                }
                view.panel.update(cx, |panel, cx| panel.refresh(cx));
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

/// A session to delete whose worktree goes with it: its id, the worktree, and the mark of what the owner was shown.
pub(super) type WithTree = (String, Tree, u64);
/// A session to delete, its project, and what its worktree holds — or why that cannot be read.
type Looked = (String, PathBuf, Result<(Look, Tree), String>);

/// Deleting sessions: one alone in a worktree of its own takes that with it.
impl GlutWindow {
    /// Deletes the sessions `ids` that may go now. Where a worktree that goes with one holds work, the owner is asked
    /// first — of several at once such a one stays.
    pub(super) fn delete(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        let ids = self.deletable(ids, cx);
        let mut trees: Vec<(String, PathBuf, PathBuf)> = Vec::new();
        for id in &ids {
            if let Some((folder, project)) = self.tree_of(id, cx)
                && !trees.iter().any(|(_, known, _)| *known == folder)
                && !self.others_in(&folder, &ids, cx)
            {
                trees.push((id.clone(), folder, project));
            }
        }
        if trees.is_empty() {
            return self.delete_all(ids, Vec::new(), cx);
        }
        let home = self.home.clone();
        let read = cx.background_spawn(async move {
            let look = |(id, folder, project): (String, PathBuf, PathBuf)| {
                let tree = worktree::found(&home, &project, &folder);
                let look = tree.and_then(|tree| Ok((worktree::look(&tree)?, tree)));
                (id, project, look)
            };
            trees.into_iter().map(look).collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            this.update(cx, |view, cx| view.delete_looked(ids, read, cx))
                .ok();
        })
        .detach();
    }

    /// Those of `ids` that hold nothing that keeps them from being deleted; the owner is told why another stays.
    fn deletable(&self, ids: Vec<String>, cx: &mut Context<Self>) -> Vec<String> {
        let mut kept_back = None;
        let mut going = Vec::new();
        for id in ids {
            if self.panel.read(cx).elsewhere(&id) {
                kept_back = Some(t().session_open_delete);
            } else if let Some(why) = self.goes(&id, cx).keeps() {
                kept_back = Some(why);
            } else {
                going.push(id);
            }
        }
        if let Some(why) = kept_back {
            panel::grave(why, cx);
        }
        going
    }

    /// Whether a session works in `folder`, or is kept there, that is none of `ids`.
    fn others_in(&self, folder: &Path, ids: &[String], cx: &gpui_kit::App) -> bool {
        let mut live = self.each_live();
        live.any(|live| live.folder == folder && !ids.contains(&live.kept.id))
            || self.panel.read(cx).others_in(folder, ids)
    }

    /// The worktrees that go with some of `ids` were looked at.
    fn delete_looked(&mut self, ids: Vec<String>, read: Vec<Looked>, cx: &mut Context<Self>) {
        // Something may have begun in one meanwhile.
        let mut ids = self.deletable(ids, cx);
        let alone = ids.len() == 1;
        let mut trees = Vec::new();
        for (id, project, look) in read {
            if !ids.contains(&id) {
                continue;
            }
            match look {
                Ok((look, tree)) if !look.loses() => trees.push((id, tree, look.mark)),
                Ok((look, tree)) => {
                    let name = self.called(&id, cx);
                    if !alone {
                        ids.retain(|other| *other != id);
                        let name = text::cut(&text::clean(&name), NAME_CELLS);
                        panel::grave(fill(t().tree_delete_alone, &[("name", &name)]), cx);
                    } else if !self.behind_dialog(cx)
                        && let Ok(leaves) = Leaves::of(id, &name, project, tree, look, false)
                    {
                        let leaves = leaves.asking(Asks::Delete);
                        self.ask_owner(Question::Tree(Box::new(leaves)));
                        return cx.notify();
                    } else {
                        return;
                    }
                }
                // What cannot be read is not removed: the session goes alone.
                Err(reason) => panel::grave(text::sentence(&text::clean(&reason)), cx),
            }
        }
        self.delete_all(ids, trees, cx);
    }

    /// Deletes the sessions `ids`, and with them the worktrees `trees`: for good once the hint that takes it back is
    /// gone.
    fn delete_all(&mut self, ids: Vec<String>, trees: Vec<WithTree>, cx: &mut Context<Self>) {
        let going = self.deletable(ids, cx);
        if going.is_empty() {
            return;
        }
        if self.loading.as_ref().is_some_and(|id| going.contains(id)) {
            self.drop_load();
        }
        let shown = self.shown_session().map(|kept| kept.id.clone());
        if shown.is_some_and(|id| going.contains(&id)) {
            self.open_new(None, cx);
        }
        // One left with a job running goes on behind the window: not when it is deleted.
        for id in &going {
            self.end_behind(id, cx);
        }
        self.panel
            .update(cx, |panel, cx| panel.delete(going, trees, cx));
    }
}

#[cfg(test)]
mod tests {
    use glut_app::team::apart;

    #[test]
    fn a_worktree_is_asked_for_by_a_word_of_its_own() {
        for (words, message, tree) in [
            ("--tree fix the test", "fix the test", true),
            ("fix the test --tree", "fix the test", true),
            ("--tree", "", true),
            ("tree view is broken", "tree view is broken", false),
            ("explain --trees", "explain --trees", false),
            ("--treeline", "--treeline", false),
            (
                "why does git --tree fail",
                "why does git --tree fail",
                false,
            ),
        ] {
            assert_eq!(apart(words), (message, tree), "{words}");
        }
    }
}
