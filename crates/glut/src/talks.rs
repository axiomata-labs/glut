//! What a session's subagents said and did, kept once each is over ([`crate::RunConfig::talks`]): a run hands back a
//! subagent's answer alone, while whoever runs the session may go on with one as a session of its own.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::agents::Agent;
use crate::model::Message;

/// How many are kept, the newest.
const MOST: usize = 16;

/// A subagent's conversation as its run left it.
#[derive(Debug, Clone)]
pub struct Talk {
    /// The `task` call that asked for it; a provider may give its id again in a later turn, and the newest counts.
    pub id: String,
    /// Its number, where it worked beside the turns.
    pub number: Option<u64>,
    /// What it did, in its parent's model's words, and the task as that wrote it: neither is the owner's.
    pub label: String,
    pub prompt: String,
    /// The named agent it ran as, as the run knew it.
    pub agent: Option<Agent>,
    /// It worked in a copy of the folder: what it changed is not in the folder unless somebody took it over.
    pub in_copy: bool,
    /// Without the system prompt. Its first is the task, quoted ([`crate::planning::unforged`]), unless a compaction
    /// took its place.
    pub messages: Vec<Message>,
}

/// The newest of them, for one session. Shared: a clone is the same.
#[derive(Debug, Clone, Default)]
pub struct Talks(Arc<Mutex<VecDeque<Talk>>>);

impl Talks {
    /// Keeps `talk`, in place of an earlier one of that call.
    pub fn keep(&self, talk: Talk) {
        let mut talks = self.held();
        talks.retain(|kept| (&kept.id, kept.number) != (&talk.id, talk.number));
        talks.push_back(talk);
        while talks.len() > MOST {
            talks.pop_front();
        }
    }

    /// A call of this id is asked for anew: what the last one's subagent said is not this one's.
    pub(crate) fn asked_anew(&self, id: &str) {
        self.held().retain(|talk| !talk.is(id, None));
    }

    /// Whether the conversation of the subagent the call `id` asked for is still there; `number` where it worked
    /// beside the turns.
    pub fn has(&self, id: &str, number: Option<u64>) -> bool {
        self.held().iter().any(|talk| talk.is(id, number))
    }

    /// That conversation.
    pub fn of(&self, id: &str, number: Option<u64>) -> Option<Talk> {
        self.held().iter().find(|talk| talk.is(id, number)).cloned()
    }

    /// Another conversation takes this one's place: its calls may have the same ids.
    pub fn forget(&self) {
        self.held().clear();
    }

    fn held(&self) -> MutexGuard<'_, VecDeque<Talk>> {
        self.0.lock().unwrap_or_else(|poison| poison.into_inner())
    }
}

impl Talk {
    fn is(&self, id: &str, number: Option<u64>) -> bool {
        self.id == id && self.number == number
    }
}

#[cfg(test)]
mod tests {
    use super::{MOST, Talk, Talks};
    use crate::model::Message;

    fn talk(id: &str, number: Option<u64>, says: &str) -> Talk {
        Talk {
            id: id.to_owned(),
            number,
            label: "look".to_owned(),
            prompt: "Look.".to_owned(),
            agent: None,
            in_copy: false,
            messages: vec![Message::user(says)],
        }
    }

    #[test]
    fn the_newest_of_an_id_counts_and_only_the_last_few_are_kept() {
        let talks = Talks::default();
        talks.keep(talk("a", None, "first"));
        talks.keep(talk("a", Some(1), "beside"));
        talks.keep(talk("a", None, "again"));
        let says = |number| {
            let talk = talks.of("a", number)?;
            talk.messages[0].content.clone()
        };
        assert_eq!(says(None).as_deref(), Some("again"));
        assert_eq!(says(Some(1)).as_deref(), Some("beside"));
        assert!(!talks.has("a", Some(2)));
        talks.asked_anew("a");
        assert!(!talks.has("a", None) && talks.has("a", Some(1)));
        talks.keep(talk("a", None, "a third time"));
        for n in 0..MOST {
            talks.keep(talk(&format!("b{n}"), None, "more"));
        }
        assert!(!talks.has("a", None) && talks.has("b0", None));
        talks.forget();
        assert!(!talks.has("b0", None));
    }
}
