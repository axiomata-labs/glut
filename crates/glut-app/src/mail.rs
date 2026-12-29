//! What other agents write to one session (T36c, #142): taken at once, after the turn under way, or held for the
//! owner's word. Every surface keeps one [`Mail`] for each session and asks it what becomes of a message; what it
//! answers — a [`Step`] — the surface carries out its own way: a turn begun, a message shown as held.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use glut::paths::Real as _;
use glut::permissions::Mode;

use crate::ask;
use crate::requests::Unanswered;
use crate::tell::{self, Beyond, Mark, Sender};

/// The most messages of other models held in one session for the owner's word.
pub const MOST_HELD: usize = 5;
/// The most files a session remembers it changed.
const MOST_CHANGED: usize = 32;
/// How long a file an agent changed counts as fresh for an overlap.
const FRESH: Duration = Duration::from_secs(15 * 60);

/// When a message is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivered {
    /// At once: a turn started.
    Now,
    /// After the turn under way, if it ends answered.
    AfterTurn,
    /// Once the compaction, handoff or switch under way is done.
    WhenFree,
    /// On the owner's word there: something was open, or messages were waiting.
    OnEnter,
}

/// What a session does as a message comes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stands {
    /// A turn of its model runs: what waits follows it.
    pub turn: bool,
    /// Something runs at all, a turn included.
    pub works: bool,
    /// The owner has something open there: a list, or words of theirs that wait.
    pub open: bool,
}

/// Why a message waits for the owner's word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// The session can do more than the sender.
    Wider(Beyond),
    /// It became so since the message was written.
    WiderNow,
    /// The agents wrote to each other often without the owner.
    Often,
    /// The sender, in another window, works in another mode.
    Mode { theirs: String, ours: Mode },
    /// It answers a request of the session's own, which had something else open.
    Answer,
    /// It might have begun a turn, but something else was open or at work there, or waited before it.
    Open,
    /// The turn it was to follow did not finish.
    Unfinished,
}

/// What a surface does with a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// A turn begins on it.
    Send(String),
    /// It is shown, and waits for the owner's word ([`Mail::hold`]).
    Hold { message: String, why: Why },
}

/// A message held for the owner's word, and where the surface shows it — bound by place, never by its text, which is
/// a model's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub message: String,
    pub note: usize,
}

/// One session's messages from other agents, and what it owes them.
#[derive(Debug, Default)]
pub struct Mail {
    /// Those held for the owner's word, oldest first, and since when the last one stands there.
    held: Vec<Held>,
    held_since: Option<Instant>,
    /// Those that follow the turn under way, with what their sender could do then.
    waiting: Vec<(String, Sender)>,
    /// The request among them that follows the turn even where it does not finish ([`Self::follows_anyhow`]).
    onward: Option<u32>,
    /// The request the turn under way answers, by this window's number for it — or, that turn over, the one its
    /// subagents still work for (#135): the answer is what the session says last.
    pub answering: Option<u32>,
    /// The turn under way, or the last one, was about something else: its reply is no answer to that request.
    elsewhere: bool,
    /// Requests no turn here will answer, for the window's books.
    declined: Vec<(u32, Unanswered)>,
    /// How many messages the session's model sent.
    pub sent: u32,
    /// The files its model changed lately.
    pub files: Files,
}

impl Mail {
    /// A message of another agent's model, `may_start` a turn here: whether this session is no wider than the
    /// `sender`, and the owner was heard lately.
    ///
    /// # Errors
    ///
    /// Too many wait here for the owner already: what the sender is told.
    pub fn takes(
        &mut self,
        message: String,
        may_start: bool,
        sender: Sender,
        why: Why,
        stands: Stands,
    ) -> Result<(Delivered, Option<Step>), String> {
        if may_start && stands.turn {
            self.waiting.push((message, sender));
            return Ok((Delivered::AfterTurn, None));
        }
        let free = !stands.works && !stands.open && self.is_empty();
        if may_start && free {
            return Ok((Delivered::Now, Some(Step::Send(message))));
        }
        if self.held.len() >= MOST_HELD {
            return Err(format!(
                "{MOST_HELD} messages wait there for the owner already: tell the owner instead"
            ));
        }
        // Nothing but the moment kept it from beginning a turn.
        let why = if may_start { Why::Open } else { why };
        Ok((Delivered::OnEnter, Some(Step::Hold { message, why })))
    }

    /// An answer to this session's own request, or Glut's word that none comes: it begins a turn on this session's
    /// own rights (`mine`) — it asked —, after the turn under way, never refused for a full list nor held behind
    /// other models' messages: it is owed. Only something open there, or Glut's own work, has it wait for the owner.
    pub fn takes_answer(&mut self, message: String, mine: Sender, stands: Stands) -> Option<Step> {
        if stands.turn {
            self.waiting.push((message, mine));
            return None;
        }
        Some(if stands.works || stands.open {
            Step::Hold {
                message,
                why: Why::Answer,
            }
        } else {
            Step::Send(message)
        })
    }

    /// The request `token`, which waits for the turn under way, tells the session to go on where that stops at a limit.
    pub(crate) fn follows_anyhow(&mut self, token: u32) {
        self.onward = Some(token);
    }

    /// What follows a turn that ended, `answered` or not, in a session that can do what `mine` says: what is held now,
    /// then the one message the next turn begins on, if any. Nothing yet while a request is still being answered.
    pub fn after_turn(&mut self, answered: bool, mine: &Sender) -> Vec<Step> {
        let mut steps = Vec::new();
        if self.answering.is_some() {
            return steps;
        }
        let onward = self.onward.take();
        if answered {
            while !self.waiting.is_empty() {
                // An answer goes first, whatever the session was granted meanwhile: it asked.
                let answer = self
                    .waiting
                    .iter()
                    .position(|(message, _)| is_answer(message));
                let (message, sender) = self.waiting.remove(answer.unwrap_or(0));
                if answer.is_some() || mine.no_wider_than(&sender) {
                    steps.push(Step::Send(message));
                    break;
                }
                steps.push(Step::Hold {
                    message,
                    why: Why::WiderNow,
                });
            }
            return steps;
        }
        // Behind a turn that did not finish nobody begins the next: the asker of a request hears so and asks again if
        // it still needs it, anything else waits for the owner, shown.
        let mut next = None;
        for (message, _) in std::mem::take(&mut self.waiting) {
            if let Some(token) = tell::request_of(&message) {
                if onward == Some(token) {
                    next = Some(Step::Send(message));
                    continue;
                }
                self.declined.push((token, Unanswered::Unfinished));
                continue;
            }
            let why = if is_answer(&message) {
                Why::Answer
            } else {
                Why::Unfinished
            };
            steps.push(Step::Hold { message, why });
        }
        steps.extend(next);
        steps
    }

    /// Keeps `message` for the owner's word, shown at `note`.
    pub fn hold(&mut self, message: String, note: usize) {
        self.held.push(Held { message, note });
        self.held_since = Some(Instant::now());
    }

    /// The messages held, oldest first.
    pub fn held(&self) -> &[Held] {
        &self.held
    }

    /// Whether the last one stands there long enough to have been read: a key meant for something else lets nothing in.
    pub fn is_settled(&self) -> bool {
        self.held_since
            .is_none_or(|since| since.elapsed() >= ask::SETTLE)
    }

    /// The last one counts as read, for the surfaces' tests.
    #[cfg(any(test, feature = "testing"))]
    #[doc(hidden)]
    pub fn settles(&mut self) {
        self.held_since = None;
    }

    /// `message` follows the turn under way whatever its sender could do, for the surfaces' tests.
    #[cfg(any(test, feature = "testing"))]
    #[doc(hidden)]
    pub fn waits(&mut self, message: String, sender: Sender) {
        self.waiting.push((message, sender));
    }

    /// The held message shown at `note`, let in by the owner — the oldest without one.
    pub fn let_in(&mut self, note: Option<usize>) -> Option<Held> {
        let at = match note {
            Some(note) => self.held.iter().position(|held| held.note == note)?,
            None => 0,
        };
        (at < self.held.len()).then(|| self.held.remove(at))
    }

    /// The held message shown at `note` — the oldest without one — dropped by the owner: the asker of a request hears
    /// so.
    pub fn drop_held(&mut self, note: Option<usize>) -> Option<Held> {
        let dropped = self.let_in(note)?;
        self.declines(&dropped.message, Unanswered::SetAside);
        Some(dropped)
    }

    /// How many messages wait for the turn under way to end.
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// Whether nothing of another agent's waits here.
    pub fn is_empty(&self) -> bool {
        self.held.is_empty() && self.waiting.is_empty()
    }

    /// The turn begins on `prompt`: a request's turn answers its asker once it ends. The owner's own words leave one
    /// open that subagents still work for.
    pub fn begins(&mut self, prompt: &str) {
        let request = tell::request_of(prompt);
        self.elsewhere = request.is_none();
        if let Some(token) = request {
            self.gives_up(Unanswered::Elsewhere);
            self.answering = Some(token);
        }
    }

    /// A turn begins on what the session's subagents answered (#135): it goes on with the request they work for.
    pub fn goes_on(&mut self) {
        self.elsewhere = false;
    }

    /// The request the turn that ended answered, where no other follows; one it was not about is given up.
    pub fn answered(&mut self) -> Option<u32> {
        if self.elsewhere {
            self.gives_up(Unanswered::Elsewhere);
        }
        self.answering.take()
    }

    /// No turn here will answer the request under way, and `why`: its asker hears so.
    pub fn gives_up(&mut self, why: Unanswered) {
        if let Some(token) = self.answering.take() {
            self.declined.push((token, why));
        }
    }

    /// The messages go with the conversation they were shown in; the asker of a request among them hears so.
    pub fn forget(&mut self) {
        let held = std::mem::take(&mut self.held);
        let waiting = std::mem::take(&mut self.waiting);
        self.held_since = None;
        self.gives_up(Unanswered::SetAside);
        for message in held
            .iter()
            .map(|held| &held.message)
            .chain(waiting.iter().map(|(message, _)| message))
        {
            self.declines(message, Unanswered::SetAside);
        }
    }

    /// The requests nothing here will answer, taken by the window that keeps the books.
    pub fn take_declined(&mut self) -> Vec<(u32, Unanswered)> {
        std::mem::take(&mut self.declined)
    }

    fn declines(&mut self, message: &str, why: Unanswered) {
        self.declined
            .extend(tell::request_of(message).map(|token| (token, why)));
    }
}

/// Whether `message` is an answer to a request of the session's own, or Glut's word that none comes: only Glut writes
/// that mark.
fn is_answer(message: &str) -> bool {
    matches!(tell::mark_of(message), Mark::Answer(_))
}

/// What a session's model changed lately, for the others to hear of an overlap.
#[derive(Debug, Default)]
pub struct Files {
    changed: Vec<(PathBuf, Instant)>,
    /// Those changed since the overlaps were last looked for.
    new: Vec<PathBuf>,
    /// The overlaps its model was told of, each once.
    told: HashSet<String>,
}

impl Files {
    /// The model changed `path`, read from its folder `cwd`: the whole path, spelled one way only (`./a.rs`,
    /// `src/../a.rs`, a link in the folder's path) — two agents' changes of one file are compared as one path.
    pub fn wrote(&mut self, cwd: &Path, path: &str) -> PathBuf {
        let joined = lexical(&cwd.join(path));
        let full = joined.real().unwrap_or(joined);
        self.changed.retain(|(old, _)| *old != full);
        self.changed.push((full.clone(), Instant::now()));
        let excess = self.changed.len().saturating_sub(MOST_CHANGED);
        self.changed.drain(..excess);
        self.new.push(full.clone());
        full
    }

    /// The files changed lately, oldest first, each with how long ago.
    pub fn lately(&self) -> impl Iterator<Item = (&Path, Duration)> {
        self.changed
            .iter()
            .map(|(path, at)| (path.as_path(), at.elapsed()))
            .filter(|(_, ago)| *ago < FRESH)
    }

    /// Whether a change was not looked at for overlaps yet.
    pub fn has_new(&self) -> bool {
        !self.new.is_empty()
    }

    /// The changes since the overlaps were last looked for.
    pub fn take_new(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.new)
    }

    /// Whether nothing was changed and nothing told, for the surfaces' tests.
    #[cfg(any(test, feature = "testing"))]
    #[doc(hidden)]
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.new.is_empty() && self.told.is_empty()
    }

    /// Whether the overlap `key` is told now for the first time.
    pub fn tells(&mut self, key: String) -> bool {
        self.told.insert(key)
    }
}

/// `path` without `.` and `..`, read as written.
fn lexical(path: &Path) -> PathBuf {
    let mut whole = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                whole.pop();
            }
            other => whole.push(other),
        }
    }
    whole
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tell::wrapped_marked;

    const FREE: Stands = Stands {
        turn: false,
        works: false,
        open: false,
    };
    const TURN: Stands = Stands {
        turn: true,
        works: true,
        open: false,
    };

    fn sender(granted: &[&str]) -> Sender {
        Sender {
            looseness: 1,
            granted: granted.iter().map(|rule| (*rule).to_owned()).collect(),
            role: None,
        }
    }

    fn takes(mail: &mut Mail, message: &str, may_start: bool, stands: Stands) -> Delivered {
        let taken = mail.takes(
            message.to_owned(),
            may_start,
            sender(&[]),
            Why::Wider(Beyond::Mode),
            stands,
        );
        let (delivered, step) = taken.unwrap();
        if let Some(Step::Hold { message, .. }) = step {
            let note = mail.held().len();
            mail.hold(message, note);
        }
        delivered
    }

    /// The turn that works on a request may end while its subagents work on; the owner's next word is no answer to it.
    #[test]
    fn a_reply_to_something_else_is_no_answer_to_a_request() {
        let ask = |token| wrapped_marked(2, "find it", crate::tell::Mark::Request(token));
        let mut mail = Mail::default();
        mail.begins(&ask(1));
        mail.goes_on();
        assert_eq!(mail.answered(), Some(1));
        assert!(mail.declined.is_empty());

        mail.begins(&ask(2));
        mail.begins("what is the time?");
        assert_eq!(
            mail.answering,
            Some(2),
            "its subagents may still bring the answer"
        );
        assert_eq!(mail.answered(), None);
        assert_eq!(
            std::mem::take(&mut mail.declined),
            [(2, Unanswered::Elsewhere)]
        );

        mail.begins(&ask(3));
        mail.begins("what is the time?");
        mail.goes_on();
        assert_eq!(mail.answered(), Some(3));
        mail.begins(&ask(4));
        mail.begins(&ask(5));
        assert_eq!(mail.declined, [(4, Unanswered::Elsewhere)]);
        assert_eq!(mail.answered(), Some(5));
    }

    #[test]
    fn a_message_begins_a_turn_only_where_it_may_and_nothing_waits_before_it() {
        let mut mail = Mail::default();
        assert_eq!(takes(&mut mail, "a", true, FREE), Delivered::Now);
        assert_eq!(takes(&mut mail, "b", true, TURN), Delivered::AfterTurn);
        assert_eq!(
            takes(&mut mail, "c", true, FREE),
            Delivered::OnEnter,
            "one waits before it"
        );
        for _ in 1..MOST_HELD {
            assert_eq!(takes(&mut mail, "d", false, FREE), Delivered::OnEnter);
        }
        let full = mail.takes("e".into(), false, sender(&[]), Why::Often, FREE);
        assert!(full.is_err(), "the owner has enough to read");
        let answer = mail.takes_answer("owed".into(), sender(&[]), FREE);
        assert_eq!(answer, Some(Step::Send("owed".into())), "never held by it");
    }

    #[test]
    fn a_message_that_might_begin_a_turn_waits_for_nothing_but_the_moment() {
        let busy = Stands { open: true, ..FREE };
        for (may_start, why) in [(true, Why::Open), (false, Why::Often)] {
            let taken = Mail::default().takes("a".into(), may_start, sender(&[]), Why::Often, busy);
            let message = "a".into();
            assert_eq!(
                taken,
                Ok((Delivered::OnEnter, Some(Step::Hold { message, why })))
            );
        }
    }

    #[test]
    fn after_an_answered_turn_an_answer_goes_first_and_a_wider_session_holds_the_rest() {
        let mut mail = Mail::default();
        let answer = wrapped_marked(2, "done", Mark::Answer(1));
        takes(&mut mail, "from a narrower one", true, TURN);
        assert_eq!(
            mail.takes_answer(answer.clone(), sender(&[]), TURN),
            None,
            "it follows the turn"
        );
        let now = sender(&["Bash(git *)"]);
        assert_eq!(mail.after_turn(true, &now), [Step::Send(answer)]);
        assert_eq!(
            mail.after_turn(true, &now),
            [Step::Hold {
                message: "from a narrower one".into(),
                why: Why::WiderNow
            }],
            "it was granted more meanwhile"
        );
        assert!(mail.is_empty());
    }

    #[test]
    fn a_request_nobody_answers_is_told_with_why() {
        let request = |token| wrapped_marked(2, "look", Mark::Request(token));
        let mut mail = Mail::default();
        takes(&mut mail, &request(1), true, TURN);
        takes(&mut mail, "by the way", true, TURN);
        let held = Step::Hold {
            message: "by the way".into(),
            why: Why::Unfinished,
        };
        assert_eq!(mail.after_turn(false, &sender(&[])), [held], "shown");
        takes(&mut mail, &request(2), false, FREE);
        assert!(!mail.is_settled(), "just shown");
        mail.drop_held(None).unwrap();
        mail.begins(&request(3));
        mail.gives_up(Unanswered::Refused);
        takes(&mut mail, &request(4), false, FREE);
        mail.forget();
        assert_eq!(
            mail.take_declined(),
            [
                (1, Unanswered::Unfinished),
                (2, Unanswered::SetAside),
                (3, Unanswered::Refused),
                (4, Unanswered::SetAside)
            ]
        );
        assert!(mail.is_empty() && mail.take_declined().is_empty());
        // But the one that says to go on is what follows such a turn, once.
        for (token, follows) in [(5, true), (6, false)] {
            takes(&mut mail, &request(token), true, TURN);
            if follows {
                mail.follows_anyhow(token);
            }
            let steps = mail.after_turn(false, &sender(&[]));
            let sent = follows.then(|| Step::Send(request(token)));
            assert_eq!(steps, sent.into_iter().collect::<Vec<_>>());
        }
        assert_eq!(mail.take_declined(), [(6, Unanswered::Unfinished)]);
    }

    #[test]
    fn a_held_message_is_let_in_by_where_it_stands() {
        let mut mail = Mail::default();
        takes(&mut mail, "a", false, FREE);
        takes(&mut mail, "b", false, FREE);
        assert_eq!(mail.let_in(Some(1)).unwrap().message, "b");
        assert!(mail.let_in(Some(7)).is_none(), "none stands there");
        assert_eq!(mail.let_in(None).unwrap().message, "a");
        assert!(mail.let_in(None).is_none());
    }

    #[test]
    fn a_changed_file_is_one_path_however_it_is_written() {
        let mut files = Files::default();
        let cwd = Path::new("/nowhere/project");
        files.wrote(cwd, "src/a.rs");
        files.wrote(cwd, "./src/../src/a.rs");
        let lately: Vec<&Path> = files.lately().map(|(path, _)| path).collect();
        assert_eq!(lately, [Path::new("/nowhere/project/src/a.rs")]);
        assert!(files.has_new() && files.take_new().len() == 2 && !files.has_new());
        assert!(files.tells("x".into()) && !files.tells("x".into()));
    }
}
