//! What Glut changed, for the owner to go over (T17, the terminal's `/diff` and `/steps`): what the last turn, the
//! whole session or one step changed, file by file. A part goes back or gets a comment, which Glut reads with the
//! owner's next message; a file gone over is marked seen. This is what the page holds and how it is read from the
//! snapshots — `window::changes` draws it and does what its keys say.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use glut::Message;
use glut_app::review::{self, FileDiff, Hunk, Shown};
use glut_app::said::{self, Step};
use glut_app::session::{Parts, Scope};
use glut_app::store::Mark;
use gpui_kit::component::input::InputState;
use gpui_kit::{App, Entity, FocusHandle, Subscription};
use schimmer::parts::{DiffPlace, DiffRow};

use crate::diffs::{self, Unfolded};
use crate::texts::{fill, t};

/// Whose change the page shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Of {
    /// Since before the latest turn that changed a file.
    #[default]
    Turn,
    /// Since before the session's first.
    Session,
    /// What one step changed.
    Step(Step),
}

/// A file of the change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub diff: FileDiff,
    pub shown: Vec<Shown>,
}

/// A change as it was read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Found {
    /// The owner's message it began with.
    pub since: String,
    pub files: Vec<File>,
    /// It was too long: what is missing stands in its single steps.
    pub cut: bool,
}

/// How the change stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Reading,
    Found(Found),
    /// Why there is none to show.
    Nothing(String),
}

/// Which of the parts of a file that read alike one is, and how many there are: their lines alone do not tell them
/// apart.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Among {
    at: usize,
    of: usize,
}

impl Among {
    /// Part `hunk` of `diff`, among those like it.
    pub fn of(diff: &FileDiff, hunk: usize) -> Self {
        let alike = Self::alike(diff, diff.hunks.get(hunk));
        Self {
            at: alike.iter().position(|at| *at == hunk).unwrap_or_default(),
            of: alike.len(),
        }
    }

    /// Where it stands in `diff` as that reads now, by its lines `part`: nowhere, where one like it came or went —
    /// which one it was is no longer sure then.
    fn find(self, diff: &FileDiff, part: &Hunk) -> Option<usize> {
        let alike = Self::alike(diff, Some(part));
        alike
            .get(self.at)
            .filter(|_| alike.len() == self.of)
            .copied()
    }

    fn alike(diff: &FileDiff, part: Option<&Hunk>) -> Vec<usize> {
        let hunks = diff.hunks.iter().enumerate();
        hunks
            .filter(|(_, hunk)| part.is_some_and(|part| part.lines == hunk.lines))
            .map(|(at, _)| at)
            .collect()
    }
}

/// What the owner writes about a part of the change, or about a whole file.
pub struct Writing {
    pub path: String,
    /// The part as it stood when they began; `None` for the whole file.
    pub part: Option<Hunk>,
    /// Which one it is of the file's parts that read alike.
    pub among: Among,
    /// Where it stands in the change now; `None` for the whole file, or once the part reads otherwise.
    pub hunk: Option<usize>,
    /// The part goes back, and this is why; else a comment.
    pub back: bool,
    pub field: Entity<InputState>,
    /// It is yet to be brought into sight.
    pub unseen: Cell<bool>,
    pub _typed: Subscription,
}

impl Writing {
    /// What is written about: the file, the part, and whether it goes back.
    fn of(&self) -> Topic {
        let part = self.part.as_ref().map(|part| part.key(&self.path));
        (self.path.clone(), part, self.among.at, self.back)
    }

    /// What its field asks for: why a part goes `back`, or what there is to say about it.
    pub fn hint(back: bool) -> &'static str {
        let texts = t();
        if back {
            texts.changes_why
        } else {
            texts.changes_what
        }
    }

    /// Whether the part was changed since the owner began.
    pub fn overtaken(&self) -> bool {
        self.part.is_some() && self.hunk.is_none()
    }
}

type Topic = (String, Option<u64>, usize, bool);

/// The Changes page of a session.
pub struct Changes {
    /// The session it is of: another's begins anew.
    pub session: String,
    pub of: Of,
    pub state: State,
    /// The session's steps that changed files, newest first.
    pub steps: Vec<Step>,
    chosen: usize,
    pub writing: Option<Writing>,
    /// What was begun about other parts, until the owner comes back to them.
    drafts: HashMap<Topic, String>,
    /// The keys of the field drawn last for it: gone with it, they are nobody's.
    pub note_keys: Option<FocusHandle>,
    /// What came of the last key: said, and whether it went wrong.
    pub said: Option<(String, bool)>,
    /// The comments by their part's key, and the files gone over by theirs: they stand while the change stays the same.
    comments: HashMap<(u64, usize), Vec<String>>,
    seen: HashSet<u64>,
    /// Moves the change that is drawn.
    pub place: DiffPlace,
    /// The row at its top when the owner left the page.
    read_to: Option<usize>,
    /// How far each file's folded stretches are open, by its path.
    unfolded: HashMap<String, Unfolded>,
    /// The rows drawn last, and of which file.
    rows: Option<(usize, Arc<[DiffRow]>)>,
    /// The change is being read; something changed meanwhile, so it is read again.
    pub reading: bool,
    pub stale: bool,
    /// The files' slab, folded or opened by the owner.
    pub folded: Option<bool>,
}

impl Changes {
    pub fn of(session: String) -> Self {
        Self {
            session,
            of: Of::default(),
            state: State::Reading,
            steps: Vec::new(),
            chosen: 0,
            writing: None,
            drafts: HashMap::new(),
            note_keys: None,
            said: None,
            place: DiffPlace::new(),
            read_to: None,
            comments: HashMap::new(),
            seen: HashSet::new(),
            unfolded: HashMap::new(),
            rows: None,
            reading: false,
            stale: false,
            folded: None,
        }
    }

    /// The files of the change, none while there is no change to show.
    pub fn files(&self) -> &[File] {
        match &self.state {
            State::Found(found) => &found.files,
            _ => &[],
        }
    }

    pub fn chosen(&self) -> Option<(usize, &File)> {
        self.files()
            .get(self.chosen)
            .map(|file| (self.chosen, file))
    }

    /// The field the owner writes in, and what it asks for.
    pub fn hinted(&self) -> Option<(&Entity<InputState>, &'static str)> {
        let writing = self.writing.as_ref()?;
        Some((&writing.field, Writing::hint(writing.back)))
    }

    /// What is written about the chosen file, where the page shows it.
    pub fn writing_here(&self) -> Option<&Writing> {
        let (_, file) = self.chosen()?;
        self.writing
            .as_ref()
            .filter(|writing| writing.path == file.diff.path && !matches!(self.of, Of::Step(_)))
    }

    /// The page is left: where the owner read is kept.
    pub fn left(&mut self) {
        self.read_to = self.place.top();
    }

    /// The page is there again: the owner stands where they were, or at the part they write about.
    pub fn comes_back(&mut self) {
        if let Some(row) = self.read_to.take() {
            self.place.go_to(row);
        }
        if let Some(writing) = &self.writing {
            writing.unseen.set(true);
        }
    }

    /// Sets what is being written aside, for the owner to go on with when they come back to it.
    pub fn set_aside(&mut self, cx: &App) {
        if let Some(writing) = self.writing.take() {
            let words = writing.field.read(cx).value().to_string();
            if !words.trim().is_empty() {
                self.drafts.insert(writing.of(), words);
            }
        }
    }

    /// `words` begun about the file `path` and set aside.
    #[cfg(test)]
    pub fn set_aside_for_tests(&mut self, path: &str, words: &str) {
        let topic = (path.to_owned(), None, 0, false);
        self.drafts.insert(topic, words.to_owned());
    }

    /// Whether something was begun about a part that nobody read yet.
    pub fn holds_words(&self, cx: &App) -> bool {
        let writes = |writing: &Writing| !writing.field.read(cx).value().trim().is_empty();
        !self.drafts.is_empty() || self.writing.as_ref().is_some_and(writes)
    }

    /// The words begun about this before.
    pub fn draft(
        &mut self,
        path: &str,
        part: Option<&Hunk>,
        among: Among,
        back: bool,
    ) -> Option<String> {
        let part = part.map(|part| part.key(path));
        self.drafts.remove(&(path.to_owned(), part, among.at, back))
    }

    /// Takes in a change as read anew: the owner stays at the file they were at, and what they are writing at its part.
    pub fn take(&mut self, state: State, steps: Vec<Step>) {
        let at = self.chosen().map(|(_, file)| file.diff.path.clone());
        self.steps = steps;
        if self.state == state {
            return;
        }
        self.state = state;
        if let Some(mut writing) = self.writing.take() {
            let file = self
                .files()
                .iter()
                .find(|file| file.diff.path == writing.path);
            let part = writing.part.as_ref();
            writing.hunk = part.and_then(|part| writing.among.find(&file?.diff, part));
            self.writing = Some(writing);
        }
        let files = self.files();
        self.chosen = at
            .and_then(|path| files.iter().position(|file| file.diff.path == path))
            // A binary file or a mere mode shows nothing: the page opens on what there is to read.
            .or_else(|| files.iter().position(|file| !file.diff.hunks.is_empty()))
            .unwrap_or(0);
        self.rows = None;
    }

    /// Turns to the changes `of`, which are still to be read; what the owner went over and wrote stays theirs.
    pub fn turn(&mut self, of: Of) {
        self.of = of;
        self.state = State::Reading;
        self.said = None;
    }

    /// Goes to file `at`.
    pub fn choose(&mut self, at: usize) {
        if at < self.files().len() && at != self.chosen {
            self.chosen = at;
            self.rows = None;
            self.said = None;
        }
    }

    /// The file after the chosen one, or before it.
    pub fn beside(&self, forward: bool) -> Option<usize> {
        let at = if forward {
            self.chosen + 1
        } else {
            self.chosen.checked_sub(1)?
        };
        (at < self.files().len()).then_some(at)
    }

    pub fn is_seen(&self, file: &File) -> bool {
        self.seen.contains(&file.diff.key())
    }

    /// How many files were gone over.
    pub fn seen(&self) -> usize {
        self.files()
            .iter()
            .filter(|file| self.is_seen(file))
            .count()
    }

    /// Marks the chosen file seen, or not. One seen gives way to the next that is not.
    pub fn see(&mut self, seen: bool) {
        let Some((at, file)) = self.chosen() else {
            return;
        };
        let key = file.diff.key();
        if !seen {
            self.seen.remove(&key);
            return;
        }
        self.seen.insert(key);
        let files = self.files();
        let around = (at + 1..files.len()).chain(0..at);
        if let Some(next) = around.into_iter().find(|next| !self.is_seen(&files[*next])) {
            self.choose(next);
        }
    }

    /// Keeps a comment on part `hunk` of the chosen file, for the page to show it there.
    pub fn commented(&mut self, hunk: usize, words: &str) {
        let key = self
            .chosen()
            .and_then(|(_, file)| comment_key(&file.diff, hunk));
        if let Some(key) = key {
            self.comments.entry(key).or_default().push(words.to_owned());
        }
    }

    pub fn comments_on(&self, file: &File, hunk: usize) -> &[String] {
        let key = comment_key(&file.diff, hunk);
        key.and_then(|key| self.comments.get(&key))
            .map_or(&[], Vec::as_slice)
    }

    pub fn unfold(&mut self, gap: usize, way: schimmer::parts::Unfold) {
        let Some(path) = self.chosen().map(|(_, file)| file.diff.path.clone()) else {
            return;
        };
        self.unfolded.entry(path).or_default().unfold(gap, way);
        self.rows = None;
    }

    /// The chosen file's rows.
    pub fn lay_out(&mut self) -> Arc<[DiffRow]> {
        let Some((at, file)) = self.chosen() else {
            return Arc::new([]);
        };
        if let Some((of, rows)) = &self.rows
            && *of == at
        {
            return Arc::clone(rows);
        }
        let none = Unfolded::default();
        let unfolded = self.unfolded.get(&file.diff.path).unwrap_or(&none);
        let hunks = &file.diff.hunks;
        let rows = diffs::review_rows(&file.shown, unfolded, |hunk| lines(&hunks[hunk]));
        self.rows = Some((at, Arc::clone(&rows)));
        rows
    }
}

/// What a comment on part `hunk` of `diff` is kept under: the part's own key, and which one of those like it.
fn comment_key(diff: &FileDiff, hunk: usize) -> Option<(u64, usize)> {
    let part = diff.hunks.get(hunk)?;
    Some((part.key(&diff.path), Among::of(diff, hunk).at))
}

/// Which lines of the file as it is now a part covers: "Lines 12–18".
pub fn lines(hunk: &review::Hunk) -> String {
    let from = hunk.new_start.max(1);
    let to = hunk.new_start + hunk.new_count.saturating_sub(1);
    let texts = t();
    if to <= from {
        fill(texts.changes_line, &[("from", &from.to_string())])
    } else {
        let said = [("from", from.to_string()), ("to", to.to_string())];
        fill(
            texts.changes_lines,
            &[(said[0].0, &said[0].1), (said[1].0, &said[1].1)],
        )
    }
}

/// Whether the model changed a file in `conversation` with a tool that writes one: a session without a snapshot changed
/// some then. A call refused or failed wrote nothing.
pub fn wrote(conversation: &[Message]) -> bool {
    let failed = |id: &str| {
        conversation.iter().any(|message| {
            message.tool_call_id.as_deref() == Some(id)
                && (message.content.as_deref()).is_some_and(|said| said.starts_with("error: "))
        })
    };
    conversation
        .iter()
        .flat_map(|message| &message.tool_calls)
        .filter(|call| matches!(call.function.name.as_str(), "write_file" | "edit_file"))
        .any(|call| !failed(&call.id))
}

/// Reads the change `of` the session of `parts` with these `marks`, and its steps, from the snapshots; `wrote` says
/// that it changed files ([`wrote`]). Blocks: never on the window's thread.
pub fn read(parts: &Parts, marks: &[Mark], of: &Of, wrote: bool) -> (State, Vec<Step>) {
    let texts = t();
    let Some(root) = parts.config.snapshots.as_ref() else {
        return (
            State::Nothing(texts.changes_no_snapshots.to_owned()),
            Vec::new(),
        );
    };
    let cwd = &parts.config.cwd;
    let steps = said::steps(root, cwd, marks);
    let since = |scope| said::review_run(parts, marks, scope);
    let (diff, since, now) = match of {
        Of::Step(step) => (
            glut::snapshot::diff(root, cwd, &step.run, step.turn),
            step.prompt.clone(),
            false,
        ),
        Of::Turn | Of::Session => {
            let scope = if *of == Of::Turn {
                Scope::Turn
            } else {
                Scope::Session
            };
            let Some((run, prompt)) = since(scope) else {
                let lost = wrote || marks.iter().any(|mark| mark.run.is_some());
                let why = if lost {
                    texts.changes_lost
                } else {
                    texts.changes_none
                };
                return (State::Nothing(why.to_owned()), steps);
            };
            (
                glut::snapshot::diff_to_now(root, cwd, &run, None),
                prompt,
                true,
            )
        }
    };
    let diff = match diff {
        Ok(diff) => diff,
        Err(reason) => {
            let reason = glut_app::text::clean(&reason);
            let said = fill(texts.changes_failed, &[("reason", &reason)]);
            return (State::Nothing(said), steps);
        }
    };
    let files: Vec<File> = review::parse(&diff)
        .into_iter()
        .map(|diff| {
            // Of a step gone by the file may read otherwise by now: its parts alone are sure.
            let now = now.then(|| review::now(cwd, &diff.path)).flatten();
            let shown = review::pieces(&diff, now.as_deref());
            File { diff, shown }
        })
        .collect();
    if files.is_empty() {
        return (State::Nothing(texts.changes_same.to_owned()), steps);
    }
    let cut = review::is_cut(&diff);
    (State::Found(Found { since, files, cut }), steps)
}

#[cfg(test)]
mod tests {
    use schimmer::parts::DiffRow;

    use super::{Changes, File, Found, State};
    use glut_app::review;

    fn found(diff: &str) -> State {
        let files = review::parse(diff)
            .into_iter()
            .map(|diff| File {
                shown: review::pieces(&diff, None),
                diff,
            })
            .collect();
        State::Found(Found {
            since: "fix it".into(),
            files,
            cut: false,
        })
    }

    fn change(name: &str, to: &str) -> String {
        format!(
            "diff --git a/{name} b/{name}\n--- a/{name}\n+++ b/{name}\n@@ -1 +1 @@\n-one\n+{to}\n"
        )
    }

    #[test]
    fn a_file_seen_gives_way_to_the_next_and_stays_seen_until_it_changes() {
        let three = ["a", "b", "c"].map(|name| change(name, "two")).concat();
        let mut changes = Changes::of("s".into());
        changes.take(found(&three), Vec::new());
        changes.choose(1);
        changes.see(true);
        assert_eq!(changes.chosen().map(|(at, _)| at), Some(2));
        changes.see(true);
        assert_eq!(
            changes.chosen().map(|(at, _)| at),
            Some(0),
            "round to the first"
        );
        changes.see(true);
        assert_eq!(
            (changes.seen(), changes.chosen().map(|(at, _)| at)),
            (3, Some(0))
        );
        // Another change of one of them is to be seen anew; the place in the list stays.
        changes.choose(2);
        let again = [change("a", "three"), change("b", "two"), change("c", "two")].concat();
        changes.take(found(&again), Vec::new());
        assert_eq!(
            (changes.seen(), changes.chosen().map(|(at, _)| at)),
            (2, Some(2))
        );
        assert_eq!(
            (changes.beside(true), changes.beside(false)),
            (None, Some(1))
        );
        changes.take(State::Nothing("gone".into()), Vec::new());
        assert!(changes.chosen().is_none() && changes.beside(true).is_none());
    }

    #[test]
    fn the_page_opens_on_the_first_file_there_is_something_to_read_in() {
        let binary = "diff --git a/a.pyc b/a.pyc\nindex 1111111..2222222 100644\n\
                      Binary files a/a.pyc and b/a.pyc differ\n";
        let mut changes = Changes::of("s".into());
        changes.take(found(&[binary, &change("b", "two")].concat()), Vec::new());
        assert_eq!(changes.chosen().map(|(at, _)| at), Some(1));
        // Picked by the owner, it stays.
        changes.choose(0);
        changes.take(found(&[binary, &change("b", "three")].concat()), Vec::new());
        assert_eq!(changes.chosen().map(|(at, _)| at), Some(0));
        changes.take(State::Reading, Vec::new());
        changes.take(found(binary), Vec::new());
        assert_eq!(changes.chosen().map(|(at, _)| at), Some(0));
    }

    #[test]
    fn a_comment_stays_with_its_part() {
        let mut changes = Changes::of("s".into());
        changes.take(found(&change("a", "two")), Vec::new());
        changes.commented(0, "why two?");
        changes.commented(7, "no such part");
        let two = [change("a", "two"), change("b", "two")].concat();
        changes.take(found(&two), Vec::new());
        let files = changes.files();
        assert_eq!(changes.comments_on(&files[0], 0), ["why two?"]);
        assert!(changes.comments_on(&files[1], 0).is_empty());
        let rows = changes.lay_out();
        assert!(matches!(&rows[0], DiffRow::Line(line) if line.head.is_some()));
    }
}
