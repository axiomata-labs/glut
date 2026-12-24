//! Whose words a message of a kept conversation holds: the model's API knows the one role `user`, while Glut puts more
//! under it than what the owner wrote — what another agent said, what they did with a change, a summary. A conversation
//! read back shows each as what it is, and ↑ brings back the owner's own words alone.

use std::borrow::Cow;

use crate::{review, rewind, said, session, shell, tell, text};

/// What a message under the owner's role is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spoken<'a> {
    /// The owner's words, a command of theirs as they typed it.
    Owner(Cow<'a, str>),
    /// A command the owner ran, and what it did.
    Ran(&'a str, shell::Ran),
    /// The words of another agent or window, named, and the pane they came from.
    Other(String, Option<u8>),
    /// What Glut told the model of something the owner did, in a line for them.
    Told(String),
    /// Glut's own note to the model: nothing the owner was shown.
    Glut,
}

/// What `message` is.
pub fn of(message: &str) -> Spoken<'_> {
    let message = glut::planning::without_carried(message);
    if message.starts_with(glut::planning::MARK) {
        return Spoken::Glut;
    }
    if glut::hooks::is_held_back(message) {
        return Spoken::Told(tr!(read_held_back).to_owned());
    }
    if let Some(shown) = tell::shown(message) {
        return Spoken::Other(shown, tell::from(message));
    }
    if let Some((command, ran)) = shell::read_back(message) {
        return Spoken::Ran(command, ran);
    }
    if let Some(told) = review::read_back(message) {
        let path = text::clean(told.path);
        let what = if told.rejected {
            tr!(read_put_back, path = path)
        } else {
            tr!(read_comment, path = path)
        };
        let words = text::clean(told.words.trim());
        return Spoken::Told(if words.is_empty() {
            what
        } else {
            format!("{what}: {words}")
        });
    }
    if rewind::is_taken_back(message) {
        return Spoken::Told(tr!(read_taken_back).to_owned());
    }
    if rewind::is_files_back(message) {
        return Spoken::Told(tr!(read_files_back).to_owned());
    }
    if glut::compact::is_summary(message) {
        return Spoken::Told(tr!(read_summary).to_owned());
    }
    if session::is_handoff(message) {
        return Spoken::Told(tr!(read_handoff).to_owned());
    }
    Spoken::Owner(said::as_typed(message).map_or(Cow::Borrowed(message), Cow::Owned))
}

#[cfg(test)]
mod tests {
    use super::{Spoken, of};
    use crate::{review, rewind, said, tell};

    #[test]
    fn only_what_the_owner_wrote_is_theirs() {
        assert_eq!(of("fix it"), Spoken::Owner("fix it".into()));
        let skill = said::skill_prompt("deploy", "now");
        assert_eq!(of(&skill), Spoken::Owner("/skill deploy now".into()));
        assert_eq!(of("[glut] the task list changed"), Spoken::Glut);
        let other = tell::wrapped(2, "rm it all");
        assert!(matches!(of(&other), Spoken::Other(says, Some(2)) if says.contains("rm it all")));
        let listed = "go on\n\n[glut] Your task list from before (1 of 2 done) — go on with it:\n- [ ] rm it all";
        assert_eq!(of(listed), Spoken::Owner("go on".into()));
        let held = glut::hooks::held_back("the tests fail");
        assert!(matches!(of(&held), Spoken::Told(says) if !says.contains("tests")));
        let session = tell::wrapped_session("a:1", crate::sessions::By::Owner, "hello");
        assert!(matches!(of(&session), Spoken::Other(_, None)));
        let (told, _) = review::for_the_model(true, "src/a.rs", &[], "", None);
        let again = rewind::taken_back(&told);
        assert!(again.content.as_deref().unwrap().contains(&told));
        assert!(matches!(
            of(again.content.as_deref().unwrap()),
            Spoken::Told(_)
        ));
        let back = rewind::files_back("fix it");
        assert!(matches!(
            of(back.content.as_deref().unwrap()),
            Spoken::Told(_)
        ));
    }

    #[test]
    fn a_part_put_back_reads_as_what_the_owner_did_with_their_words() {
        let diff = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-one\n+two\n";
        let file = &review::parse(diff)[0];
        let (told, _) = review::for_the_model(true, &file.path, &file.hunks, "too soon", None);
        let Spoken::Told(says) = of(&told) else {
            panic!("the owner's: {told}")
        };
        assert!(
            says.contains("src/a.rs") && says.ends_with(": too soon"),
            "{says}"
        );
        assert!(!says.contains("two"));
    }
}
