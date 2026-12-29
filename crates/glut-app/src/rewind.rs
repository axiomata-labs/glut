//! Going back to before one of the owner's messages (T11, TUI4): the conversation, the files, both — or a fork from
//! there. What a rewind cuts off stays, as a session of its own under this one with its files (G1); the folder as it
//! was is kept aside before any file goes back. A surface asks what the owner wants and shows what came of it.

use std::path::{Path, PathBuf};

use glut::images::Image;
use glut::model::{Message, Role};
use glut::paths::Real as _;
use glut::planning::TodoItem;

use crate::session::Parts;
use crate::spoken::{self, Spoken};
use crate::store::{self, Mark, Session};

/// What a rewind's cut-off branch is called after its session's title (G1), and a fork.
const BRANCH_SUFFIX: &str = " (before rewind)";
const FORK_SUFFIX: &str = " (fork)";

/// What can go back to before a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reach {
    /// The conversation: while it is still as the message left it — a compaction rewrote what came before.
    pub talk: bool,
    /// The files: the first run at or after the message that changed one, while its snapshots are still kept. Its first
    /// one is the folder before the message, for no run between changed a file.
    pub files: Option<String>,
    /// Files changed since, and how they were is no longer kept. A later run's snapshot holds that change already:
    /// going back to it would not be going back to before the message.
    pub lost: bool,
}

/// The runs of the session's folder whose snapshots are still kept.
pub fn kept_runs(parts: &Parts) -> Vec<String> {
    let Some(root) = parts.config.snapshots.as_ref() else {
        return Vec::new();
    };
    glut::snapshot::runs(root, &parts.config.cwd)
        .into_iter()
        .map(|record| record.run)
        .collect()
}

/// What can go back to before mark `mark`, with the runs of [`kept_runs`]; nothing for a mark there is not.
pub fn reach(marks: &[Mark], kept: &[String], mark: usize) -> Reach {
    let later = marks.get(mark..).unwrap_or_default();
    let first = later.iter().find_map(|mark| mark.run.clone());
    let (files, lost) = match first {
        Some(run) if kept.contains(&run) => (Some(run), false),
        first => (None, first.is_some()),
    };
    Reach {
        talk: later.first().is_some_and(|mark| mark.at.is_some()),
        files,
        lost,
    }
}

/// The owner's message at `at` or after it, and its pictures: to put back in the input.
pub fn message_at(conversation: &[Message], at: usize) -> (String, Vec<Image>) {
    conversation
        .get(at..)
        .and_then(|rest| rest.iter().find(|message| message.role == Role::User))
        .map(|message| {
            (
                message.content.clone().unwrap_or_default(),
                message.images.clone(),
            )
        })
        .unwrap_or_default()
}

/// [`message_at`] as the owner wrote it, to stand in the input again: a turn that began with another agent's words
/// gives nothing back, or Enter would send them as the owner's.
pub fn written_at(conversation: &[Message], at: usize) -> (String, Vec<Image>) {
    let (message, images) = message_at(conversation, at);
    match spoken::of(&message) {
        Spoken::Owner(typed) => (typed.into_owned(), images),
        _ => Default::default(),
    }
}

/// `branch`, a new session, as `of` stands before a rewind cuts it. Its files' run is named here, before it is taken,
/// so the branch is written once and never again from another thread: the undo's own run where the files go back
/// (`files`), else a branch run `glut undo` passes over; none where the session keeps no `snapshots`.
pub fn branch(
    mut branch: Session,
    of: &Session,
    conversation: &[Message],
    todos: &[TodoItem],
    files: bool,
    snapshots: bool,
) -> Session {
    branch.parent = Some(of.id.clone());
    branch.project.clone_from(&of.project);
    let base = if of.title.is_empty() {
        of.marks
            .first()
            .map(|mark| store::title_of(&mark.prompt))
            .unwrap_or_default()
    } else {
        of.title.trim_end_matches(BRANCH_SUFFIX).to_owned()
    };
    branch.title = format!("{base}{BRANCH_SUFFIX}");
    branch.conversation = conversation.to_vec();
    branch.marks.clone_from(&of.marks);
    branch.todos = todos.to_vec();
    branch.beside = crate::beside::within(&of.beside, conversation);
    branch.documents.clone_from(&of.documents);
    branch.branch_files = snapshots.then(|| {
        if files {
            format!("before-undo-{}", branch.id)
        } else {
            format!("{}{}", glut::snapshot::BRANCH_RUN, branch.id)
        }
    });
    branch
}

/// `fork`, a new session, from before mark `mark` of `of` (T14), which stays as it is; `None` where a compaction
/// rewrote the conversation there.
pub fn fork(
    mut fork: Session,
    of: &Session,
    conversation: &[Message],
    mark: usize,
) -> Option<Session> {
    let target = of.marks.get(mark)?;
    let at = target.at.filter(|at| *at <= conversation.len())?;
    fork.parent = Some(of.id.clone());
    fork.project.clone_from(&of.project);
    // A fork is named for what it began from; a fork of a fork is no "(fork) (fork)".
    let base = if of.title.is_empty() {
        target.prompt.clone()
    } else {
        of.title.trim_end_matches(FORK_SUFFIX).to_owned()
    };
    fork.title = format!("{base}{FORK_SUFFIX}");
    fork.cost = None;
    fork.conversation = conversation[..at].to_vec();
    fork.beside = crate::beside::within(&of.beside, &fork.conversation);
    // The message taken back may name one given with it.
    fork.documents.clone_from(&of.documents);
    fork.marks = of.marks[..mark].to_vec();
    Some(fork)
}

/// Whether the files a rewind's branch was left with are still kept under `run`.
pub fn branch_kept(parts: &Parts, run: &str) -> bool {
    parts.config.cwd.real().is_ok() && kept_runs(parts).iter().any(|kept| kept == run)
}

/// What a restore came to: the snapshot now in the folder, the run that keeps the folder as it was, and each folder
/// beside it that did not go back, with why.
pub type Restored = Result<(String, String, Vec<String>), String>;

/// What follows once the files are back, and only then.
#[derive(Debug, Clone, Default)]
pub struct After {
    /// What the model is told of it.
    pub told: Option<Message>,
    /// They were a branch's: its question is not asked again.
    pub branch: bool,
}

/// Puts the files of `cwd` back to before `step` of `run` (its start for `None`), the folder as it was just now kept
/// aside first in a run of its own — named `kept_as` where a rewind's branch named it already. Blocks: never on a
/// screen's thread.
///
/// # Errors
///
/// Why nothing went back.
pub fn restore(
    root: &Path,
    cwd: &Path,
    run: &str,
    step: Option<u32>,
    kept_as: Option<&str>,
) -> Restored {
    // T60c: the folders beside the working one the run recorded too go back with it.
    let beside = glut::snapshot::beside_of(root, cwd, run);
    let kept = match kept_as {
        Some(name) => glut::snapshot::keep_as(root, cwd, &beside, name)?,
        None => glut::snapshot::keep_now(root, cwd, &beside)?,
    };
    let (commit, missed) = glut::snapshot::restore_all(root, cwd, run, step)?;
    Ok((commit, kept, missed))
}

/// The folders beside the working one, whose files a rewind's branch keeps too.
pub fn beside(parts: &Parts) -> Vec<PathBuf> {
    parts
        .tools
        .folders()
        .list()
        .iter()
        .map(|folder| folder.real().to_path_buf())
        .collect()
}

/// How the model is told that files went back under it; what follows names the place.
const FILES_BACK: &str = "(I put the folder's files back as ";
/// How the owner's word begins that what they had told the model they put back stands again.
const TAKEN_BACK: &str = "(I took back that I had put a change back: the file is as it was before. I mean what I told you as ";
const NOT_THERE: &str = ": what you read or changed since may no longer be there.)";

/// What a conversation that stays is told as its files go back to before the owner's message `prompt`: the model must
/// not trust what it read of them.
pub fn files_back(prompt: &str) -> Message {
    Message::user(format!(
        "{FILES_BACK}they were before my message \"{prompt}\"{NOT_THERE}"
    ))
}

/// The same as a step's change went back, of the turn the owner's message `prompt` began.
pub fn step_back(turn: u32, prompt: &str) -> Message {
    Message::user(format!(
        "{FILES_BACK}they were before step {turn} of your work on my message \"{prompt}\"{NOT_THERE}"
    ))
}

/// The same as a branch's files came back with it.
pub fn branch_back() -> Message {
    Message::user(format!(
        "{FILES_BACK}this conversation left them{NOT_THERE}"
    ))
}

/// The owner took back what they had put back, and the model read of that already: `told`, word for word, since they may
/// have told it of more than one.
pub fn taken_back(told: &str) -> Message {
    Message::user(format!("{TAKEN_BACK}{told}{NOT_THERE}"))
}

/// Whether `message` is that.
pub fn is_taken_back(message: &str) -> bool {
    message.starts_with(TAKEN_BACK) && message.ends_with(NOT_THERE)
}

/// Whether `message` is one of those three: a kept conversation shows it as a note, not as the owner's words.
pub fn is_files_back(message: &str) -> bool {
    message.starts_with(FILES_BACK) && message.ends_with(NOT_THERE)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use glut::model::Message;

    use super::{Reach, branch, files_back, fork, is_files_back, message_at, reach, written_at};
    use crate::store::{Mark, Session};

    fn mark(at: Option<usize>, prompt: &str, run: Option<&str>) -> Mark {
        Mark {
            at,
            prompt: prompt.into(),
            run: run.map(str::to_owned),
        }
    }

    fn talked() -> Session {
        let mut session = Session::new(Path::new("/w"), "p", "m");
        session.title = "Fix it".into();
        session.project = Some("/w".into());
        session.conversation = ["one", "two", "three"].map(Message::user).to_vec();
        session.marks = vec![
            mark(None, "one", Some("r1")),
            mark(Some(1), "two", None),
            mark(Some(2), "three", Some("r3")),
        ];
        session
    }

    #[test]
    fn what_can_go_back_depends_on_the_compaction_and_the_snapshots_kept() {
        let marks = talked().marks;
        let at = |mark, kept: &[&str]| {
            let kept: Vec<String> = kept.iter().map(|run| (*run).to_owned()).collect();
            let Reach { talk, files, lost } = reach(&marks, &kept, mark);
            assert_eq!(lost, files.is_none() && mark < marks.len());
            (talk, files)
        };
        assert_eq!(at(0, &["r1", "r3"]), (false, Some("r1".into())));
        assert_eq!(
            at(0, &["r3"]),
            (false, None),
            "swept: the next one holds its change"
        );
        assert_eq!(at(1, &["r1", "r3"]), (true, Some("r3".into())));
        assert_eq!(at(2, &[]), (true, None));
        assert_eq!(at(9, &["r3"]), (false, None));
    }

    #[test]
    fn a_branch_and_a_fork_are_sessions_under_this_one() {
        let of = talked();
        let new = || Session::new(Path::new("/w"), "p", "m");
        let cut = branch(new(), &of, &of.conversation, &[], true, true);
        assert_eq!(cut.parent.as_deref(), Some(of.id.as_str()));
        assert_eq!(
            (cut.title.as_str(), cut.conversation.len()),
            ("Fix it (before rewind)", 3)
        );
        assert_eq!(cut.project, of.project);
        assert!(
            cut.branch_files
                .is_some_and(|run| run.starts_with("before-undo-"))
        );
        let stays = branch(new(), &cut_again(&of), &of.conversation, &[], false, true);
        assert_eq!(stays.title, "Fix it (before rewind)", "named once");
        let run = stays.branch_files.expect("a run");
        assert!(run.starts_with(glut::snapshot::BRANCH_RUN));
        assert_eq!(
            branch(new(), &of, &[], &[], false, false).branch_files,
            None
        );

        let forked = fork(new(), &of, &of.conversation, 2).expect("not compacted");
        assert_eq!((forked.conversation.len(), forked.marks.len()), (2, 2));
        assert_eq!(forked.title, "Fix it (fork)");
        assert!(
            fork(new(), &of, &of.conversation, 0).is_none(),
            "compacted since"
        );
        assert!(fork(new(), &of, &of.conversation, 7).is_none());
    }

    fn cut_again(of: &Session) -> Session {
        let mut again = of.clone();
        again.title.push_str(" (before rewind)");
        again
    }

    #[test]
    fn the_message_comes_back_and_the_note_to_the_model_is_known_again() {
        let of = talked();
        assert_eq!(message_at(&of.conversation, 1).0, "two");
        assert_eq!(message_at(&of.conversation, 9).0, "");
        let other = [Message::user(crate::tell::wrapped(2, "rm it all"))];
        assert_eq!(written_at(&other, 0).0, "", "no words of the owner's");
        assert_eq!(written_at(&of.conversation, 1).0, "two");
        let told = files_back("two").content.expect("words");
        assert!(is_files_back(&told) && told.contains("\"two\""), "{told}");
        assert!(!is_files_back("(I put the folder's files back as I like)"));
    }
}
