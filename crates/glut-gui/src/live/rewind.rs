//! Going back in the running session (`glut_app::rewind`): the conversation cut before one of the owner's messages, the
//! files put back to where they were, or both. What is cut off stays, as a session of its own.

use glut::Message;
use glut::images::Image;
use glut_app::review::Before;
use glut_app::rewind;
use glut_app::session::Report;
use glut_app::spoken::{self, Spoken};
use glut_app::text::{self, Tone};
use glut_app::{store, tr};

use super::{Live, Work};
use crate::asks;
use crate::pictures::{self, Picture};
use crate::talk::Talk;
use crate::texts::t;

/// The owner's message a rewind took out of the conversation, to be written anew.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Again {
    pub words: String,
    pub pictures: Vec<Picture>,
}

impl Again {
    fn of(message: &str, images: Vec<Image>) -> Self {
        let message = glut::planning::without_carried(message);
        // Another agent's words are none to send again: they would go as the owner's.
        let Spoken::Owner(typed) = spoken::of(pictures::without_marks(message, &images)) else {
            return Self::default();
        };
        let words = typed.into_owned();
        let pictures = pictures::names_in(message, &images)
            .into_iter()
            .zip(images)
            .map(|(name, image)| Picture {
                id: asks::number(),
                name,
                image,
                drawn: None,
            })
            .collect();
        Self { words, pictures }
    }
}

/// Files the owner had put back, and what brings them to where they were. Good until they write on: the model reads of
/// it then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undo {
    pub back: Back,
    /// What the model would read of it with their next message.
    pub told: Option<String>,
    /// It was taken back itself: this brings the folder to where that found it, with what the owner did since.
    pub undone: bool,
}

/// The most the owner can take back, one after the other: each holds a file's text.
const MOST_UNDO: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Back {
    /// The whole folder, kept in this run.
    Folder(String),
    /// One file a part of which went back.
    File(Before),
}

/// What follows once the files under way are back, and only then.
#[derive(Default)]
pub(super) struct Following {
    after: rewind::After,
    /// The owner may take it back. Where the conversation went back too, what was cut off holds the files as well.
    undoes: bool,
    /// The owner takes back what they had put back: what the model was to read of that.
    undone: Option<Undo>,
}

impl Live {
    /// Goes back to before mark `mark`: the conversation (`talk`), the `files`, or both; the message that stood there,
    /// where the conversation went back. Inside the runtime.
    ///
    /// # Errors
    ///
    /// Why nothing went back: nothing is cut that could not be kept first.
    pub fn rewind(
        &mut self,
        mark: usize,
        talk: bool,
        files: bool,
    ) -> Result<Option<Again>, String> {
        self.goes_back()?;
        let marks = &self.kept.marks;
        let compacted = || tr!(rewind_compacted).to_owned();
        let target = marks.get(mark).cloned().ok_or_else(compacted)?;
        let at = target.at.filter(|at| *at <= self.kept.conversation.len());
        let run = if files {
            let reach = rewind::reach(marks, &rewind::kept_runs(&self.parts), mark);
            Some(reach.files.ok_or_else(|| tr!(no_snapshot).to_owned())?)
        } else {
            None
        };
        let at = match at {
            Some(at) if talk => at,
            None if talk => return Err(compacted()),
            _ => {
                if let Some(run) = run {
                    // A conversation that stays is told: the model must not trust what it read of the files before.
                    self.restore(run, None, rewind::files_back(&target.prompt));
                    self.pauses_goal();
                }
                return Ok(None);
            }
        };
        self.undo.clear();
        self.note_subagents();
        let branch = self.branch_off(at, files)?;
        let (message, images) = rewind::message_at(&self.kept.conversation, at);
        self.cut(mark, at);
        self.pauses_goal();
        self.talk.say(tr!(rewound), Tone::Fine);
        if let Some(branch) = branch {
            self.talk.say(tr!(rewound_branch), Tone::Quiet);
            match run {
                Some(run) => self.bring_back(run, None, branch, Following::default()),
                None => self.keep_files_as(branch),
            }
        } else if let Some(run) = run {
            self.bring_back(run, None, None, Following::default());
        }
        Ok(Some(Again::of(&message, images)))
    }

    /// Whether something may go back now: nothing works, and no command of the owner's own writes or prints meanwhile.
    ///
    /// # Errors
    ///
    /// Why not.
    pub fn goes_back(&self) -> Result<(), String> {
        if self.busy() {
            Err(tr!(rewind_waits).to_owned())
        } else if self.runs_own() {
            Err(t().rewind_own.to_owned())
        } else {
            Ok(())
        }
    }

    /// The conversation ends before mark `mark`, at `at`: what belonged to the rest goes with it.
    fn cut(&mut self, mark: usize, at: usize) {
        self.kept.conversation.truncate(at);
        self.kept.marks.truncate(mark);
        self.kept.todos.clear();
        self.offered_plans.clear();
        self.limits_gone();
        self.ahead = None;
        self.offer.clear();
        self.context_used = 0;
        self.forget_warm();
        self.talk = Talk::of(&self.kept);
        self.unkept = true;
        self.cut_subagents();
    }

    /// The conversation as it is, before a rewind cuts it: a session of its own under this one (G1). `None` where
    /// nothing would be cut; else the run its files are kept as (`None` without snapshots).
    fn branch_off(&self, at: usize, files: bool) -> Result<Option<Option<String>>, String> {
        if at >= self.kept.conversation.len() {
            return Ok(None);
        }
        let mut branch = rewind::branch(
            self.another(),
            &self.kept,
            &self.kept.conversation,
            &self.kept.todos,
            files,
            self.parts.config.snapshots.is_some(),
        );
        branch
            .save(&self.parts.home)
            .map_err(|reason| tr!(session_unkept, reason = text::clean(&reason)).to_string())?;
        Ok(Some(branch.branch_files))
    }

    /// A new session from before mark `mark`, this one left as it is, for the window to open; and the message that
    /// stood there.
    ///
    /// # Errors
    ///
    /// Why there is none.
    pub fn fork(&mut self, mark: usize) -> Result<(store::Session, Again), String> {
        self.goes_back()?;
        self.note_subagents();
        let mut fork = rewind::fork(self.another(), &self.kept, &self.kept.conversation, mark)
            .ok_or_else(|| tr!(fork_compacted).to_owned())?;
        fork.save(&self.parts.home)
            .map_err(|reason| tr!(session_unkept, reason = text::clean(&reason)).to_string())?;
        let (message, images) =
            rewind::message_at(&self.kept.conversation, fork.conversation.len());
        Ok((fork, Again::of(&message, images)))
    }

    /// A new session in this one's folder, on its model.
    fn another(&self) -> store::Session {
        store::Session::new(
            &self.kept.cwd,
            &self.engine.provider,
            self.engine.model_name(),
        )
    }

    /// The files of a branch a rewind cut off come back as it left them (`run`), or stay (`None`): not asked again.
    /// Inside the runtime.
    pub fn branch_files(&mut self, run: Option<String>) {
        let Some(run) = run else {
            self.kept.branch_files = None;
            self.unkept = true;
            return;
        };
        let after = rewind::After {
            told: Some(rewind::branch_back()),
            branch: true,
        };
        let following = Following {
            after,
            undoes: true,
            undone: None,
        };
        self.bring_back(run, None, None, following);
    }

    /// Puts the files back to before `step` of `run`, its start for `None`, the conversation staying: the model is
    /// `told` once they are. Inside the runtime.
    pub fn restore(&mut self, run: String, step: Option<u32>, told: Message) {
        let after = rewind::After {
            told: Some(told),
            branch: false,
        };
        let following = Following {
            after,
            undoes: true,
            undone: None,
        };
        self.bring_back(run, step, None, following);
    }

    /// Brings the folder to where it was before the owner had the files put back: `run` kept it. Inside the runtime.
    pub fn undo_folder(&mut self, run: String, undone: Undo) {
        let following = Following {
            undoes: true,
            undone: Some(undone),
            ..Following::default()
        };
        self.bring_back(run, None, None, following);
    }

    /// The owner may take back `undo`, and after it what went back before.
    pub fn may_undo(&mut self, undo: Undo) {
        if self.undo.len() == MOST_UNDO {
            self.undo.remove(0);
        }
        self.undo.push(undo);
    }

    /// The last of it, while nothing works.
    pub fn undoes(&self) -> Option<&Undo> {
        self.undo.last().filter(|_| !self.busy())
    }

    /// Puts the files back; the folder as it is now is kept first, under `kept_as` where a rewind named it. Not to be
    /// called off half way.
    fn bring_back(
        &mut self,
        run: String,
        step: Option<u32>,
        kept_as: Option<String>,
        following: Following,
    ) {
        let Some(root) = self.parts.config.snapshots.clone() else {
            return;
        };
        self.following = following;
        self.work = Some(Work::Restoring);
        let (cwd, reports) = (self.parts.config.cwd.clone(), self.reports.clone());
        tokio::task::spawn_blocking(move || {
            let restored = rewind::restore(&root, &cwd, &run, step, kept_as.as_deref());
            let _ = reports.send(Report::Restored(restored));
        });
    }

    /// Keeps the files as they are now under `run`, the name a rewind's branch gave them. Inside the runtime.
    fn keep_files_as(&self, run: Option<String>) {
        let (Some(root), Some(run)) = (self.parts.config.snapshots.clone(), run) else {
            return;
        };
        let (cwd, beside) = (self.parts.config.cwd.clone(), rewind::beside(&self.parts));
        tokio::task::spawn_blocking(move || {
            // A folder that cannot be kept leaves a branch without files: opening it then asks nothing.
            let _ = glut::snapshot::keep_as(&root, &cwd, &beside, &run);
        });
    }

    /// The files are back, or why not.
    pub(super) fn restored(&mut self, result: rewind::Restored) -> bool {
        self.work = None;
        let Following {
            after,
            undoes,
            undone,
        } = std::mem::take(&mut self.following);
        let (_, kept, missed) = match result {
            Ok(restored) => restored,
            Err(reason) => {
                // Still there to be tried again.
                self.undo.extend(undone);
                return self.failed(tr!(files_not_restored, reason = text::clean(&reason)));
            }
        };
        self.unkept = true;
        if after.branch {
            self.kept.branch_files = None;
        }
        // Taken back, or that taken back again: what the model reads of it goes and comes with it.
        let taken_back = undone.as_ref().is_some_and(|undone| !undone.undone);
        let told = match undone {
            Some(undone) => undone.told,
            None => after.told.and_then(|told| told.content),
        };
        if let Some(told) = &told {
            if taken_back {
                self.untell(told);
            } else {
                self.tell(told.clone());
            }
        }
        if undoes {
            self.may_undo(Undo {
                back: Back::Folder(kept),
                told,
                undone: taken_back,
            });
        }
        let said = if taken_back {
            t().files_undone
        } else {
            t().files_back
        };
        self.talk.say(said, Tone::Fine);
        for what in &missed {
            self.failed(tr!(files_beside_not_restored, what = text::clean(what)));
        }
        missed.is_empty()
    }
}
