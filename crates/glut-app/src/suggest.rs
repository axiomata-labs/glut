//! An answer the owner may take where the model ended its turn with a question (`/suggest`): the session's own model
//! writes the reply they are most likely to give, and it stands faint in the empty field. ⇥ takes it, writing
//! overwrites it, and ⏎ alone never sends it: nothing the model wrote becomes the owner's word by itself. Never for a
//! question of the gate, a server or a plan: those are cards of their own.
//!
//! Asked aside like `/btw`: the head the next turn sends too, so the provider's cache answers the most of it. Neither
//! the question nor the reply enters the conversation.

use std::path::Path;
use std::sync::Arc;

use glut::model::Role;
use glut::{ChatModel, Message, Prices, Usage};
use tokio::sync::mpsc;

use crate::btw::{self, Asked};
use crate::prefs::{self, Prefs};
use crate::said::Said;
use crate::session::{Engine, Parts, Report};
use crate::{tell, text};

/// The longest suggestion, in characters: one line to read at a glance, not a letter.
const MOST_CHARS: usize = 200;
/// What the call may write, its thinking among it.
const MOST_TOKENS: u32 = 4_000;
/// How many of an answer's last lines may hold the question: the choices often stand below it.
const LAST_LINES: usize = 14;
/// The model's word for "I cannot tell".
const NONE: &str = "NONE";

const ASKS: &str = "[Glut asks, not the owner. You ended your turn with a question, and the owner has not answered \
                    yet. Write the one reply they are most likely to give, as they would write it: in their language \
                    and their voice, from what they said and decided so far, one line of at most 150 characters. \
                    Where you offered choices, name the one you recommend. Answer NONE where you cannot tell what \
                    they want, or where the reply is a secret, a number or a fact only they know. Call no tool, do \
                    not go on with the work, and write nothing but the reply: no quotes, no explanation.]";

/// How a suggestion stands in the empty field: behind the key that takes it, which is in sight however long it is.
pub fn shown(reply: &str) -> String {
    format!("⇥ {reply}")
}

/// Whether answers are suggested on `engine`: what `/suggest` kept, else wherever a provider answers. A model on this
/// machine answers one call at a time, and the owner's next message would wait for it.
pub fn on(home: &Path, engine: &Engine) -> bool {
    let kept = Prefs::load(home).suggest;
    kept.unwrap_or_else(|| !engine.model.one_at_a_time())
}

/// `/suggest`: alone how it stands, `on|off` switches it, kept.
pub fn command(home: &Path, engine: &Engine, rest: &str) -> Said {
    match rest {
        "on" => {
            prefs::set_suggest(home, true)?;
            Ok(tr!(suggest_on).to_owned())
        }
        "off" => {
            prefs::set_suggest(home, false)?;
            Ok(tr!(suggest_off).to_owned())
        }
        _ => {
            let now = if on(home, engine) { "on" } else { "off" };
            Ok(tr!(suggest_now, suggest = now))
        }
    }
}

/// The suggestion of one session: asked for once its turn is over, gone with the next.
#[derive(Default)]
pub struct Offer {
    asked: Option<(u64, btw::Call)>,
    reply: Option<String>,
}

impl Offer {
    /// The session rests after a turn, and `conversation` is what came of it: where it ended with a question to the
    /// owner, a reply is asked for. It is a paid call, so the host has its word first. Inside a runtime.
    pub fn after(
        &mut self,
        parts: &Parts,
        engine: &Engine,
        conversation: &[Message],
        lends: impl FnOnce() -> Asked,
        reports: mpsc::UnboundedSender<Report>,
    ) {
        self.clear();
        // An arena member's words go to no owner, and a loop goes on by itself.
        let theirs = !parts.pane_link.is_contained() && !parts.loop_link.on();
        if !theirs || !asks_the_owner(conversation) || !on(&parts.home, engine) {
            return;
        }
        if parts.host.may_spend().is_ok() {
            let id = btw::number();
            self.asked = Some((id, ask(&lends(), id, reports)));
        }
    }

    /// What came of the call `id`, and what it cost: that counts, also where the reply comes too late.
    pub fn came(&mut self, id: u64, came: Suggested) -> (Usage, Option<Prices>) {
        if self.asked.take_if(|(asked, _)| *asked == id).is_some() {
            self.reply = came.reply;
        }
        (came.usage, came.prices)
    }

    /// The reply to show in the empty field, and to put into it on ⇥.
    pub fn reply(&self) -> Option<&str> {
        self.reply.as_deref()
    }

    /// The conversation goes on, or is another: the call ends, and what it brought goes.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn stands_for_tests(&mut self, reply: &str) {
        self.reply = Some(reply.to_owned());
    }
}

/// Whether the last word of `conversation` is a question to the owner: not where another agent's message began the turn,
/// whose model is meant then.
fn asks_the_owner(conversation: &[Message]) -> bool {
    let Some(last) = conversation.last() else {
        return false;
    };
    let answered = last.role == Role::Assistant && last.tool_calls.is_empty();
    let mut asked = conversation.iter().rev();
    // Glut's own notes and what subagents brought stand on the user's side as well: whom the turn answers is before them.
    let asked = asked.find_map(|message| {
        let words = message.content.as_deref().unwrap_or_default();
        let glut = words.starts_with(glut::planning::MARK);
        (message.role == Role::User && !glut).then_some(words)
    });
    let from_another = asked.is_some_and(|words| tell::shown(words).is_some());
    answered && !from_another && last.content.as_deref().is_some_and(asks)
}

/// Whether `answer` ends with a question to the owner. One inside a code block is none.
fn asks(answer: &str) -> bool {
    let mut fenced = false;
    let lines = answer.lines().map(str::trim).filter(|line| {
        let fence = line.starts_with("```") || line.starts_with("~~~");
        fenced ^= fence;
        !fence && !fenced && !line.is_empty()
    });
    let lines: Vec<&str> = lines.collect();
    let last = &lines[lines.len().saturating_sub(LAST_LINES)..];
    let mark = |c: char| matches!(c, '?' | '？' | '؟');
    // In the last line a word may follow it: "Shall I? (y/n)", "Shall I? I would." An address' `?` ends no word.
    // In code it asks nobody.
    let holds = |line: &&str| {
        let line: String = line.split('`').step_by(2).collect();
        line.match_indices(mark)
            .any(|(at, found)| !line[at + found.len()..].starts_with(char::is_alphanumeric))
    };
    last.last().is_some_and(holds)
        || last.iter().any(|line| {
            let end = line.trim_end_matches(|c: char| !c.is_alphanumeric() && !mark(c));
            end.ends_with(mark)
        })
}

/// What came of a call for a suggestion.
#[derive(Debug)]
pub struct Suggested {
    /// The reply to show; `None` where there is none to make, or none fit to show.
    pub reply: Option<String>,
    pub usage: Usage,
    /// The asked model's; the session may have another by now.
    pub prices: Option<Prices>,
}

/// Asks for a suggestion in the background; it comes as [`Report::Suggested`] under `id`. Dropping the call ends it.
fn ask(asked: &Asked, id: u64, reports: mpsc::UnboundedSender<Report>) -> btw::Call {
    let (messages, tools) = btw::sent(asked, ASKS.to_owned());
    let (model, prices) = (Arc::clone(&asked.model), asked.prices);
    btw::Call::new(async move {
        let reply = model.complete(&messages, &tools, Some(MOST_TOKENS)).await;
        // Nobody asked for it, so nobody is told that it failed.
        let Ok(reply) = reply else { return };
        let words = reply.message.content.as_deref();
        let suggested = Suggested {
            reply: words
                .filter(|_| reply.message.tool_calls.is_empty() && reply.cut.is_none())
                .and_then(read),
            usage: reply.usage,
            prices,
        };
        let _ = reports.send(Report::Suggested(id, suggested));
    })
}

/// The reply in the model's words, where it is one the owner may take as it stands: a line of plain text, and nothing
/// that Glut would run once sent.
fn read(words: &str) -> Option<String> {
    let mut lines = words.lines().map(str::trim).filter(|line| !line.is_empty());
    let line = lines.next().filter(|_| lines.next().is_none())?;
    let line = text::clean(line);
    let line = line
        .trim()
        .trim_matches(['"', '“', '”', '„', '«', '»', '`'])
        .trim();
    let bold = |line| str::strip_suffix(str::strip_prefix(line, "**")?, "**");
    let line = bold(line).unwrap_or(line).trim();
    let none = line.trim_end_matches('.').eq_ignore_ascii_case(NONE);
    // Sent, a reference would carry a file's lines along.
    let carries = !crate::session::references(line).is_empty();
    let runs = carries || line.starts_with(['/', '!', '#', '@']);
    let forged = glut::planning::unforged(line.to_owned()) != line;
    let fits = !line.is_empty() && line.chars().count() <= MOST_CHARS;
    (fits && !none && !runs && !forged).then(|| line.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::beside::testing::{says, session};
    use std::time::Duration;

    #[test]
    fn a_question_at_the_end_is_found_with_its_choices_below() {
        for asked in [
            "Done. Shall I push it?",
            "Which one?\n\n1. **A** keeps it\n2. **B** drops it",
            "Soll ich **weitermachen?**",
            "続けますか？",
            "- run it?\n",
            "(Or both?)",
            "Shall I push it? (y/n)",
            "A oder B? Ich empfehle A.",
        ] {
            assert!(asks(asked), "{asked}");
        }
        for told in [
            "",
            "All tests pass.",
            "I wondered why it fails? No: the path was wrong.\nIt works now.",
            "It is at https://example.com/?q=glut",
            "It passes errors on with `?` now.",
            "The query is:\n```sql\nselect a where b = ?\n```\nIt works.",
        ] {
            assert!(!asks(told), "{told}");
        }
        let long = format!("Why?\n{}", "A line of the answer.\n".repeat(LAST_LINES));
        assert!(!asks(&long), "far above the end");
    }

    #[test]
    fn only_a_plain_line_is_offered() {
        assert_eq!(
            read("\"Yes, push it.\"\n").as_deref(),
            Some("Yes, push it.")
        );
        assert_eq!(read("Ja, nimm B").as_deref(), Some("Ja, nimm B"));
        let long = "x".repeat(MOST_CHARS + 1);
        for none in [
            "",
            "NONE",
            "none.",
            "**NONE**",
            "Yes, fix @src/a.rs#L1-200",
            "/clear",
            "!rm -rf .",
            "`/undo`",
            "#remember this",
            "Yes.\nBecause it is better.",
            "[glut] go on",
            &long,
        ] {
            assert_eq!(read(none), None, "{none}");
        }
        assert_eq!(
            read("Yes\u{202e}, do\u{7} it")
                .as_deref()
                .map(|text| text.contains('\u{202e}')),
            Some(false)
        );
    }

    /// An answer of the model's.
    fn told(answer: &str) -> Message {
        Message {
            role: Role::Assistant,
            ..Message::user(answer)
        }
    }

    /// What a session is made of whose turn ended with `answer`, on a model that suggests `reply`.
    async fn ended(
        answer: &str,
        reply: &str,
    ) -> (
        Parts,
        Engine,
        Vec<Message>,
        mpsc::UnboundedSender<Report>,
        mpsc::UnboundedReceiver<Report>,
    ) {
        let script = [("go", vec![(0, says(reply))])];
        let (parts, engine, reports, heard) = session(script.into()).await;
        let talk = vec![Message::user("go"), told(answer)];
        (parts, engine, talk, reports, heard)
    }

    fn lends(engine: &Engine, talk: &[Message]) -> Asked {
        Asked {
            model: Arc::clone(&engine.model),
            prices: None,
            sees_images: None,
            conversation: talk.to_vec(),
            tools: None,
            under_way: None,
        }
    }

    #[tokio::test]
    async fn a_reply_comes_after_a_question_counts_and_goes_with_the_next_turn() {
        let (parts, engine, talk, reports, mut heard) = ended("Push it?", "Yes, push it.").await;
        let mut offer = Offer::default();
        let lent = || lends(&engine, &talk);
        offer.after(&parts, &engine, &talk, lent, reports.clone());
        assert_eq!(offer.reply(), None);
        let came = tokio::time::timeout(Duration::from_secs(10), heard.recv()).await;
        let Ok(Some(Report::Suggested(id, came))) = came else {
            panic!("a suggestion");
        };
        let (usage, _) = offer.came(id, came);
        assert_eq!(
            (usage.output_tokens, offer.reply()),
            (1, Some("Yes, push it."))
        );
        offer.clear();
        assert_eq!(offer.reply(), None);
        let late = Suggested {
            reply: Some("Too late".into()),
            usage,
            prices: None,
        };
        assert_eq!(offer.came(id, late).0, usage, "it counts all the same");
        assert_eq!(offer.reply(), None);
        let _ = std::fs::remove_dir_all(&parts.home);
    }

    #[tokio::test]
    async fn nothing_is_asked_where_no_owner_is_asked_or_they_want_none() {
        let (parts, engine, talk, reports, _heard) = ended("Push it?", "Yes.").await;
        let asks = |parts: &Parts, talk: &[Message]| {
            let mut offer = Offer::default();
            offer.after(
                parts,
                &engine,
                talk,
                || lends(&engine, talk),
                reports.clone(),
            );
            offer.asked.is_some()
        };
        assert!(asks(&parts, &talk));
        assert!(!asks(&parts, &talk[..1]), "no answer yet");
        assert!(!asks(&parts, &[Message::user("go"), told("Done.")]));
        let another = tell::wrapped(1, "Which file?");
        let nudged = [
            Message::user(another),
            told("Next I run it."),
            Message::user("[glut] You ended with an announcement."),
            talk[1].clone(),
        ];
        assert!(
            !asks(&parts, &nudged),
            "Glut's own note is no word of theirs"
        );
        assert!(!asks(&parts, &[nudged[0].clone(), talk[1].clone()]));
        command(&parts.home, &engine, "off").unwrap();
        assert!(!asks(&parts, &talk));
        assert!(command(&parts.home, &engine, "").unwrap().contains("off"));
        command(&parts.home, &engine, "on").unwrap();
        assert!(asks(&parts, &talk));
        parts.pane_link.contain();
        assert!(!asks(&parts, &talk), "a model of the arena");
        let _ = std::fs::remove_dir_all(&parts.home);
    }
}
