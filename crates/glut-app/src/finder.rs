//! The search across kept sessions (T55): `/resume`'s filter finds in the conversations
//! too, and `glut search` prints what it finds. What is searched is the owner's messages, the model's answers and what
//! its tools were called with — never a tool's result (a file read would answer every search), the thinking, nor what
//! Glut told the model alone.
//! There is no index: the sessions are read when the list opens, kept as their searchable text alone while it is
//! open, and let go with it.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use glut::Message;
use glut::model::{Role, ToolCall};
use glut::paths::Real as _;
use icu_normalizer::ComposingNormalizerBorrowed;
use icu_normalizer::properties::CanonicalCompositionBorrowed;
use serde_json::Value;

use crate::spoken::{self, Spoken};
use crate::store::Session;

/// How many characters a query needs before the conversations are searched: one letter would find every session.
const CONTENT_FROM: usize = 2;
/// What stands between a tool server's name and its tool's, and in no name of Glut's own tools.
const FOREIGN: &str = "__";
/// The tool that writes the task list.
const TODOS: &str = "todo_write";
/// How many characters of a hit's message stand before the word in its snippet, and how many in all.
const SNIPPET_BEFORE: usize = 24;
const SNIPPET_CHARS: usize = 80;

/// The kept sessions as the search needs them, newest first.
#[derive(Debug, Default)]
pub struct Corpus {
    sessions: Vec<Kept>,
}

/// One kept session: where and when it worked, and its messages' searchable text.
#[derive(Debug)]
struct Kept {
    id: String,
    cwd: PathBuf,
    title: String,
    updated: DateTime<Utc>,
    /// Each searchable message after the part a fork shares with its parent (that part is the parent's to find): its
    /// place in the conversation, its text, and the text lowered character for character — a place in the one is the
    /// same place in the other.
    texts: Vec<(usize, String, String)>,
}

/// A session the search found.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub id: String,
    pub cwd: PathBuf,
    pub title: String,
    pub updated: DateTime<Utc>,
    /// The newest message that holds every word, a short part of it around the first; `None` for a title's hit.
    pub snippet: Option<String>,
    /// How many more messages hold every word.
    pub more: usize,
    /// What the stream's search (⌃F) looks for once the session is open: the query where the newest hit holds it as
    /// typed, else its longest word — the stream's search finds one run of characters.
    pub find: String,
}

impl Corpus {
    /// Every kept session in `home`, read one after the other and kept as its searchable text alone.
    pub fn read(home: &Path) -> Self {
        let mut read: Vec<(Kept, Option<String>, Vec<u64>)> = Vec::new();
        Session::each(home, |session| {
            let prints = session.conversation.iter().map(print_of).collect();
            let texts = session
                .conversation
                .iter()
                .enumerate()
                .filter_map(|(at, message)| Some((at, searchable(message)?)))
                .map(|(at, text)| {
                    let text = composed(&text).into_owned();
                    let lowered = text.chars().map(lower).collect();
                    (at, text, lowered)
                })
                .collect();
            let kept = Kept {
                id: session.id,
                cwd: session.cwd,
                title: session.title,
                updated: session.updated,
                texts,
            };
            read.push((kept, session.parent, prints));
        });
        // What a fork took over from its parent is the parent's to find.
        let shares: Vec<usize> = read
            .iter()
            .map(|(_, parent, prints)| {
                parent
                    .as_ref()
                    .and_then(|parent| read.iter().find(|(other, _, _)| &other.id == parent))
                    .map_or(0, |(_, _, theirs)| shared(theirs, prints))
            })
            .collect();
        let mut sessions: Vec<Kept> = read
            .into_iter()
            .zip(shares)
            .map(|((mut kept, _, _), shared)| {
                kept.texts.retain(|(at, _, _)| *at >= shared);
                kept
            })
            .collect();
        sessions.sort_by_key(|kept| std::cmp::Reverse(kept.updated));
        Corpus { sessions }
    }

    /// The sessions of `cwd` (every folder's for `None`) that hold every word of `query`, newest first: those whose
    /// title holds them, then those whose conversation does — each session once. The titles of `listed` are not
    /// looked at (the list shows those itself), nor anything of `shown`.
    pub fn find(
        &self,
        query: &str,
        cwd: Option<&Path>,
        listed: &[&str],
        shown: &[&str],
    ) -> Vec<Hit> {
        let query = &*composed(query);
        let words: Vec<String> = query
            .split_whitespace()
            .map(|word| word.chars().map(lower).collect())
            .collect();
        let phrase: String = query.trim().chars().map(lower).collect();
        let longest = query
            .split_whitespace()
            .max_by_key(|word| word.chars().count())
            .unwrap_or_default();
        let holds = |text: &str| words.iter().all(|word| text.contains(word.as_str()));
        let candidates = || {
            self.sessions
                .iter()
                .filter(|kept| cwd.is_none_or(|cwd| kept.cwd == cwd))
                .filter(|kept| !shown.contains(&kept.id.as_str()))
        };
        let hit = |kept: &Kept, snippet, more, find: &str| Hit {
            id: kept.id.clone(),
            cwd: kept.cwd.clone(),
            title: kept.title.clone(),
            updated: kept.updated,
            snippet,
            more,
            find: find.to_owned(),
        };
        // Nothing typed lists every project's sessions (⌃A), the folder's being the list's own.
        if words.is_empty() {
            return match cwd {
                Some(_) => Vec::new(),
                None => candidates().map(|kept| hit(kept, None, 0, "")).collect(),
            };
        }
        let mut hits: Vec<Hit> = Vec::new();
        hits.extend(
            candidates()
                .filter(|kept| !listed.contains(&kept.id.as_str()))
                .filter(|kept| holds(&composed(&kept.title).chars().map(lower).collect::<String>()))
                .map(|kept| hit(kept, None, 0, query.trim())),
        );
        if !enough(query) {
            return hits;
        }
        for kept in candidates() {
            if hits.iter().any(|found| found.id == kept.id) {
                continue;
            }
            let mut found = kept.texts.iter().filter(|(_, _, lowered)| holds(lowered));
            let Some(newest) = found.next_back() else {
                continue;
            };
            let more = found.count();
            let find = if newest.2.contains(&phrase) {
                query.trim()
            } else {
                longest
            };
            hits.push(hit(
                kept,
                Some(snippet(&newest.1, &newest.2, &words[0])),
                more,
                find,
            ));
        }
        hits
    }
}

/// How many messages a fork shares with its parent from the start, by their prints.
fn shared(parent: &[u64], fork: &[u64]) -> usize {
    parent.iter().zip(fork).take_while(|(a, b)| a == b).count()
}

/// A message's print: what it said and called, to tell a fork's taken-over messages from its own without keeping
/// them whole.
fn print_of(message: &Message) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (message.role as u8).hash(&mut hasher);
    message.content.hash(&mut hasher);
    message.tool_call_id.hash(&mut hasher);
    for call in &message.tool_calls {
        (&call.id, &call.function.name, &call.function.arguments).hash(&mut hasher);
    }
    hasher.finish()
}

/// The text of `message` the search looks in: the owner's and the model's words and what its tools were called with;
/// `None` for a tool's result, the system prompt, and what Glut told the model alone — a summary, its notes —: no
/// conversation shows it.
fn searchable(message: &Message) -> Option<String> {
    let said = message.content.as_deref().unwrap_or_default();
    let mut text = match message.role {
        Role::Assistant => said.to_owned(),
        Role::User => match spoken::of(said) {
            Spoken::Glut => return None,
            Spoken::Owner(words) => words.into_owned(),
            Spoken::Other(words, _) | Spoken::Told(words) => words,
            Spoken::Ran(..) => said.to_owned(),
        },
        _ => return None,
    };
    // The task list stands over the field as it is now; how it came about is not shown.
    let shown = |call: &&ToolCall| call.function.name != TODOS;
    for call in message.tool_calls.iter().filter(shown) {
        // Glut's own tools are called all the time: their names would find every session.
        if call.function.name.contains(FOREIGN) {
            text.push('\n');
            text.push_str(&call.function.name);
        }
        text.push('\n');
        match serde_json::from_str(&call.function.arguments) {
            Ok(arguments) => {
                let mut texts = Vec::new();
                texts_in(&arguments, &mut texts);
                text.push_str(&texts.join("\n"));
            }
            Err(_) => text.push_str(&call.function.arguments),
        }
    }
    (!text.trim().is_empty()).then_some(text)
}

/// The texts in a call's `arguments`, in their order: no names of fields, no numbers.
pub fn texts_in<'a>(arguments: &'a Value, into: &mut Vec<&'a str>) {
    match arguments {
        Value::String(text) => into.push(text),
        Value::Array(all) => all.iter().for_each(|one| texts_in(one, into)),
        Value::Object(fields) => fields.values().for_each(|one| texts_in(one, into)),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// Whether the conversations are looked through for `query`: not for a single letter — but a Chinese character is a
/// word by itself.
pub fn enough(query: &str) -> bool {
    let word = |c: char| {
        matches!(c, '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}'
            | '\u{20000}'..='\u{3FFFF}')
    };
    query.chars().filter(|c| !c.is_whitespace()).count() >= CONTENT_FROM || query.chars().any(word)
}

/// `text` with each letter and its marks as one character, where there is one: `ü` may be written as `u` and its dots —
/// macOS has file names so —, and either is found by the other.
pub fn composed(text: &str) -> Cow<'_, str> {
    ComposingNormalizerBorrowed::new_nfc().normalize(text)
}

/// The one character `letter` and the `mark` after it are, where there is one ([`composed`]).
pub fn compose(letter: char, mark: char) -> Option<char> {
    const PAIRS: CanonicalCompositionBorrowed<'static> = CanonicalCompositionBorrowed::new();
    PAIRS.compose(letter, mark)
}

/// A short part of a hit's message around `word`, on one line, cleaned for the terminal.
fn snippet(text: &str, lowered: &str, word: &str) -> String {
    let at = lowered
        .find(word)
        .map_or(0, |byte| lowered[..byte].chars().count());
    let mut start = at.saturating_sub(SNIPPET_BEFORE);
    if start > 0 {
        // Not in the middle of a word, where one begins before the hit.
        let mut before = text.chars().skip(start - 1).take(at - start + 1);
        start += before.position(char::is_whitespace).unwrap_or(0);
    }
    let total = text.chars().count();
    let part: String = text.chars().skip(start).take(SNIPPET_CHARS).collect();
    let part = crate::text::clean(&part)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let before = if start > 0 { "…" } else { "" };
    let after = if start + SNIPPET_CHARS < total {
        "…"
    } else {
        ""
    };
    format!("{before}{part}{after}")
}

/// The files of `cwd` as the file tools see them (`.gitignore` kept), for a mention after `@`, and whether there are
/// more than were listed. Walks the folder: not for a thread that draws.
pub fn files(cwd: &Path) -> (Vec<String>, bool) {
    axiomata_files::Root::dir(cwd, axiomata_files::LinkPolicy::Contained)
        .ok()
        .and_then(|root| axiomata_files::index_files(&root).ok())
        .map_or((Vec::new(), false), |index| (index.files, index.truncated))
}

/// `glut search`: the sessions of `cwd` (every project's when `all`) whose title or conversation holds every word
/// of `words`, newest first — a line each: its id, its title and the part of the conversation it was found in.
/// Ends with 1 when nothing was found, as `grep` does.
pub fn headless(words: &[String], all: bool, cwd: &Path) -> std::process::ExitCode {
    use std::io::Write as _;
    let home = match glut::permissions::settings::home_dir() {
        Ok(home) => home,
        Err(err) => {
            eprintln!("glut: {err}");
            return std::process::ExitCode::from(1);
        }
    };
    // Sessions are kept by their folder's full path, as a session started here names it.
    let cwd = cwd.real().unwrap_or_else(|_| cwd.to_path_buf());
    let hits =
        Corpus::read(&home).find(&words.join(" "), (!all).then_some(cwd.as_path()), &[], &[]);
    let mut out = std::io::stdout().lock();
    for hit in &hits {
        // The id as the file says it, not as its name: cleaned like the title.
        let mut line = format!(
            "{}\t{}",
            crate::text::clean(&hit.id),
            crate::text::clean(&hit.title)
        );
        if all {
            line.push_str(&format!(" · {}", project_of(&hit.cwd)));
        }
        if let Some(snippet) = &hit.snippet {
            line.push('\t');
            line.push_str(snippet);
            if hit.more > 0 {
                line.push_str(&format!("  {}", tr!(found_more, count = hit.more)));
            }
        }
        // A reader that stopped early (`| head`) took what it wanted.
        if writeln!(out, "{line}").is_err() {
            break;
        }
    }
    if hits.is_empty() {
        std::process::ExitCode::from(1)
    } else {
        std::process::ExitCode::SUCCESS
    }
}

/// A project's name as a hit across every folder says it: its folder's last part.
pub fn project_of(cwd: &Path) -> String {
    crate::text::clean(&cwd.file_name().map_or_else(
        || cwd.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    ))
}

/// A character in lower case, one for one.
pub fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glut::model::{FunctionCall, ToolCall};

    fn said(role: Role, text: &str) -> Message {
        Message {
            role,
            content: Some(text.into()),
            ..Message::user("")
        }
    }

    fn kept(
        home: &Path,
        id: &str,
        cwd: &str,
        title: &str,
        conversation: Vec<Message>,
        parent: Option<&str>,
    ) {
        let mut session = Session::new(Path::new(cwd), "p", "m");
        session.id = id.into();
        session.title = title.into();
        session.conversation = conversation;
        session.parent = parent.map(Into::into);
        session.save(home).unwrap();
        // A little apart: the newest is the last saved.
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    #[test]
    fn titles_first_then_conversations_every_word_a_fork_only_after_it_forked_never_a_result() {
        let home = std::env::temp_dir().join(format!("glut-finder-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        let _ = std::fs::remove_dir_all(&home);
        let early = vec![
            said(Role::System, "You are Glut; the sandbox is Seatbelt."),
            said(Role::User, "Explain the Sandbox to me"),
            said(
                Role::Assistant,
                "The sandbox wraps each command in Seatbelt's profile.",
            ),
        ];
        let mut asked = early.clone();
        asked.push(Message {
            role: Role::Assistant,
            content: None,
            tool_calls: vec![ToolCall {
                id: "c1".into(),
                kind: "function".into(),
                function: FunctionCall {
                    name: "read_file".into(),
                    arguments: r#"{"path":"sandbox.rs"}"#.into(),
                },
            }],
            ..Message::user("")
        });
        asked.push(Message::tool(
            "c1",
            "fn seatbelt_profile() — the whole file",
        ));
        kept(
            &home,
            "a",
            "/w/glut",
            "Sandbox questions",
            early.clone(),
            None,
        );
        kept(&home, "b", "/w/glut", "Other work", asked, Some("a"));
        kept(
            &home,
            "c",
            "/w/os",
            "Seatbelt in the OS",
            vec![said(Role::User, "seatbelt please")],
            None,
        );
        let corpus = Corpus::read(&home);
        let glut = Path::new("/w/glut");

        let found = corpus.find("sandbox", Some(glut), &[], &[]);
        let ids: Vec<&str> = found.iter().map(|hit| hit.id.as_str()).collect();
        assert_eq!(
            ids,
            ["a", "b"],
            "the title's hit first, then the fork's own call"
        );
        assert_eq!(found[0].snippet, None);
        assert_eq!(
            found[1].snippet.as_deref(),
            Some("sandbox.rs"),
            "its words, not how they came"
        );
        assert!(
            corpus.find("read_file", None, &[], &[]).is_empty(),
            "nor a tool of Glut's own by its name"
        );

        let found = corpus.find("seatbelt sandbox", Some(glut), &["a", "b"], &[]);
        assert_eq!(
            found.len(),
            1,
            "the fork shares the answer, which is the parent's"
        );
        assert_eq!((found[0].id.as_str(), found[0].more), ("a", 0));
        assert_eq!(found[0].find, "seatbelt", "not as typed: the longest word");
        assert!(
            corpus.find("whole file", None, &[], &[]).is_empty(),
            "a result is not searched"
        );
        assert!(
            corpus.find("glut", None, &[], &[]).is_empty(),
            "nor the system prompt"
        );

        let everywhere = corpus.find("seatbelt", None, &[], &["a"]);
        let ids: Vec<&str> = everywhere.iter().map(|hit| hit.id.as_str()).collect();
        assert_eq!(ids, ["c"], "every folder's, the one left out not");
        assert_eq!(
            corpus.find("s", None, &["a", "b", "c"], &[]),
            Vec::new(),
            "one letter searches titles alone"
        );
        assert_eq!(
            corpus.find(" ", None, &[], &[]).len(),
            3,
            "nothing typed lists every project's"
        );
        assert!(
            corpus.find("", Some(glut), &[], &[]).is_empty(),
            "the folder's are the list's own"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_letter_and_its_marks_are_one_however_they_are_written_and_a_chinese_character_is_a_word() {
        let home = std::env::temp_dir().join(format!("glut-finder-marks-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        let _ = std::fs::remove_dir_all(&home);
        let says = |text: &str| vec![said(Role::User, text)];
        kept(
            &home,
            "a",
            "/w",
            "Zu\u{308}rich",
            says("in Zu\u{308}rich"),
            None,
        );
        kept(&home, "b", "/w", "Tax", says("计算税额"), None);
        let corpus = Corpus::read(&home);
        let ids = |words: &str, listed: &[&str]| -> Vec<String> {
            let found = corpus.find(words, None, listed, &[]);
            found.into_iter().map(|hit| hit.id).collect()
        };
        for words in ["zürich", "Zu\u{308}rich"] {
            assert_eq!(ids(words, &[]), ["a"], "its name");
            assert_eq!(ids(words, &["a"]), ["a"], "its words");
        }
        assert_eq!(ids("税", &[]), ["b"]);
        assert!(ids("z", &["a"]).is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_calls_texts_are_those_of_its_fields() {
        let call = |name: &str, arguments: &str| {
            searchable(&Message {
                role: Role::Assistant,
                tool_calls: vec![ToolCall {
                    id: "c1".into(),
                    kind: "function".into(),
                    function: FunctionCall {
                        name: name.into(),
                        arguments: arguments.into(),
                    },
                }],
                ..Message::user("")
            })
            .unwrap_or_default()
        };
        let edit = r#"{"edits":[{"new":"let \"a\";\n"}],"path":"a.rs","all":true}"#;
        assert_eq!(call("edit_file", edit), "\nlet \"a\";\n\na.rs");
        assert_eq!(call("mcp__git__log", "{}"), "\nmcp__git__log\n");
        assert_eq!(call("bash", "cut {"), "\ncut {");
    }

    #[test]
    fn what_no_conversation_shows_finds_none() {
        let owner = |text: &str| searchable(&Message::user(text));
        assert_eq!(owner("find the needle").as_deref(), Some("find the needle"));
        assert_eq!(owner("[glut] the needle is on the list"), None);
        let listed = "go on\n\n[glut] Your task list from before (0 of 1 done) — go on with it:\n- [ ] the needle";
        assert_eq!(owner(listed).as_deref(), Some("go on"));
        let tasks = Message {
            role: Role::Assistant,
            tool_calls: vec![ToolCall {
                id: "c1".into(),
                kind: "function".into(),
                function: FunctionCall {
                    name: TODOS.into(),
                    arguments: r#"{"items":[{"text":"the needle","status":"pending"}]}"#.into(),
                },
            }],
            ..Message::user("")
        };
        assert_eq!(searchable(&tasks), None);
    }

    #[test]
    fn a_snippet_is_one_cleaned_line_around_the_word() {
        let text = format!(
            "{} needle\u{202e} in\nthe {}",
            "hay ".repeat(20),
            "stack ".repeat(20)
        );
        let lowered: String = text.chars().map(lower).collect();
        let shown = snippet(&text, &lowered, "needle");
        assert!(
            shown.starts_with("…hay hay") && shown.ends_with("…"),
            "it begins with a word: {shown}"
        );
        assert!(shown.contains("needle in the stack"), "{shown}");
        assert!(!shown.contains('\u{202e}'));
        // One long word before it stays as it is.
        let shown = snippet(
            &format!("{}needle", "x".repeat(40)),
            &format!("{}needle", "x".repeat(40)),
            "needle",
        );
        assert_eq!(shown, format!("…{}needle", "x".repeat(24)));
    }
}
