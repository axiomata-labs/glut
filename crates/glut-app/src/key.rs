//! `/provider key [id]` (T70): a provider's key changed alone — asked for without echo in
//! the screen's hidden entry (as `/mcp`'s sign-in), checked against the provider's model list before the old one is
//! replaced, kept or not as the owner says. Only the key under `<id>@<host>` changes; what the work beside the screen
//! comes to arrives as [`Step`]s, as `/mcp`'s does.

use std::path::Path;

use glut::ModelEndpoint;
use glut::providers::{self, Entry, Kept, Providers, models};
use tokio::sync::{mpsc, oneshot};

use crate::session::Report;
use crate::text::Tone;

/// What the key's change came to, for the screen.
pub enum Step {
    /// A note for the stream, in the owner's words already.
    Note(String, Tone),
    /// The new key does not prove itself: why — said before this comes —, and where the owner's word on keeping it
    /// anyway goes back. The task holds the key until then; no word at all keeps the old one.
    Ask {
        reason: String,
        answer: oneshot::Sender<bool>,
    },
    /// The new key was kept (`kept`), or the old one stays: the provider whose key it was.
    Kept { id: String, kept: bool },
}

fn note(reports: &mpsc::UnboundedSender<Report>, text: String, tone: Tone) {
    let _ = reports.send(Report::Key(Step::Note(text, tone)));
}

/// The key the owner typed, as it is sent and kept: the same as a key the terminal reads — nothing empty, nothing
/// pasted as a whole line (T56).
///
/// # Errors
///
/// What is wrong with it, and how grave that is.
pub fn typed(words: &str) -> Result<String, (String, Tone)> {
    let key = words.trim();
    if key.chars().any(|c| c.is_control() || c == ' ') {
        return Err((tr!(secret_odd).to_owned(), Tone::Fault));
    }
    if key.is_empty() {
        return Err((tr!(secret_none).to_owned(), Tone::Quiet));
    }
    if key.len() > providers::MAX_KEY_BYTES as usize {
        let said = tr!(key_too_long, max = providers::MAX_KEY_BYTES);
        return Err((said, Tone::Fault));
    }
    Ok(key.to_owned())
}

/// Whether provider `id`, as `entry` has it, takes `key` — or, without one, answers at all. Nothing of it is kept, and
/// the provider need not be added yet.
///
/// # Errors
///
/// Why not, never holding the key.
pub async fn proves(id: &str, entry: &Entry, key: Option<&str>) -> Result<(), String> {
    // Before anything goes out: a key only to where one may go.
    entry.check()?;
    let mut providers = Providers::default();
    providers.providers.insert(id.to_owned(), entry.clone());
    if let Some(key) = key {
        return providers::proves(&providers, id, key).await;
    }
    let endpoint = ModelEndpoint {
        base_url: entry.root().trim_end_matches('/').to_owned(),
        api_key: None,
        model: String::new(),
        effort: None,
        versioned: true,
    };
    models::fetch(&endpoint, entry.protocol()).await.map(|_| ())
}

/// The key a run on provider `id` is sent with now; `None` where it takes none. Blocks on the secret store.
///
/// # Errors
///
/// Why there is none: it is nowhere, or the store cannot be read.
pub fn held(home: &Path, id: &str) -> Result<Option<String>, String> {
    let said = |err: glut::HarnessError| err.to_string();
    let providers = Providers::load(home).map_err(said)?;
    let store = providers.store(home).map_err(said)?;
    // It is asked for no model's sake.
    let resolved = providers::resolve(&providers, store.as_ref(), Some(id), Some(""), |name| {
        std::env::var(name).ok()
    })?;
    Ok(resolved.endpoint.api_key)
}

/// Keeps `key` for provider `id`, which stands in the file already: under `account` alone, where it was asked for — an
/// entry moved since then is not that one. Returns where it lies. Blocks on the secret store.
///
/// # Errors
///
/// Why it is not kept.
pub fn keep(home: &Path, id: &str, account: &str, key: &str) -> Result<String, String> {
    let said = |err: glut::HarnessError| err.to_string();
    // Nothing typed takes the place of no key.
    let key = typed(key).map_err(|(said, _)| said)?;
    let providers = Providers::load(home).map_err(said)?;
    let store = providers.store(home).map_err(said)?;
    let same = providers
        .providers
        .get(id)
        .is_some_and(|entry| providers::account(id, entry) == account);
    if !same {
        return Err(tr!(key_moved, id = crate::text::clean(id)));
    }
    store.set(account, &key).map_err(said)?;
    Ok(store.place())
}

/// `/provider key [id]`, after the owner typed the new key hidden: the key checked against the provider's model list
/// before it replaces the old one, and kept only then — or as the owner says when the check fails (Q1).
pub fn change(
    home: &Path,
    id: String,
    account: String,
    words: String,
    reports: mpsc::UnboundedSender<Report>,
) {
    let typed = match typed(&words) {
        Ok(typed) => typed,
        Err((said, tone)) => return note(&reports, said, tone),
    };
    let home = home.to_path_buf();
    tokio::spawn(async move {
        let providers = match Providers::load(&home) {
            Ok(providers) => providers,
            Err(err) => {
                return note(
                    &reports,
                    tr!(key_error, reason = err.to_string()),
                    Tone::Fault,
                );
            }
        };
        let store = match providers.store(&home) {
            Ok(store) => store,
            Err(err) => {
                return note(
                    &reports,
                    tr!(key_error, reason = err.to_string()),
                    Tone::Fault,
                );
            }
        };
        // The key goes where the entry points now: an entry moved since the owner was asked is not the one asked for.
        let same = providers
            .providers
            .get(&id)
            .is_some_and(|entry| providers::account(&id, entry) == account);
        if !same {
            return note(
                &reports,
                tr!(key_moved, id = crate::text::clean(&id)),
                Tone::Fault,
            );
        }
        note(
            &reports,
            tr!(key_checking, id = crate::text::clean(&id)),
            Tone::Quiet,
        );
        let ask = |reason: &str| {
            let reason = reason.to_owned();
            let (answer, kept) = oneshot::channel();
            let _ = reports.send(Report::Key(Step::Ask { reason, answer }));
            async move { kept.await.unwrap_or(false) }
        };
        let checked = providers::proves(&providers, &id, &typed).await;
        let kept =
            providers::change_key(store.as_ref(), &account, &typed, async { checked }, ask).await;
        match kept {
            Ok(Kept::New) => {
                let _ = reports.send(Report::Key(Step::Kept { id, kept: true }));
            }
            Ok(Kept::Old) => {
                let _ = reports.send(Report::Key(Step::Kept { id, kept: false }));
            }
            Err(err) => note(
                &reports,
                tr!(key_error, reason = err.to_string()),
                Tone::Fault,
            ),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> std::path::PathBuf {
        crate::session::for_tests().0.home
    }

    /// What the next report is, when it is a step of the key's change.
    fn step(reports: &mut mpsc::UnboundedReceiver<Report>) -> Step {
        match reports.try_recv() {
            Ok(Report::Key(step)) => step,
            _ => panic!("a step of the key's change was expected"),
        }
    }

    #[test]
    fn a_key_with_spaces_nothing_or_too_long_is_refused_before_anything_is_checked() {
        let (reports, mut got) = mpsc::unbounded_channel();
        let long = "k".repeat(providers::MAX_KEY_BYTES as usize + 1);
        for typed in ["two words", "  ", long.as_str()] {
            change(
                &home(),
                "openrouter".into(),
                "openrouter@openrouter.ai".into(),
                typed.into(),
                reports.clone(),
            );
        }
        for wanted in ["spaces or control", "nothing kept", "bytes"] {
            match step(&mut got) {
                Step::Note(text, _) => assert!(text.contains(wanted), "{text}"),
                _ => panic!("a note was expected"),
            }
        }
        assert!(got.try_recv().is_err(), "nothing else was started");
    }

    /// T70 (Q1) end to end, with no server: the provider cannot be reached, so the new key does not check out — the
    /// owner's word decides, the old key stays until it is "keep it anyway", and no message holds a key.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_key_that_does_not_check_out_is_asked_about_and_the_old_one_stays_unless_kept() {
        let home = home();
        std::fs::create_dir_all(home.join(".glut")).unwrap();
        // The file store, so the test never reads the Keychain; a provider that nothing listens at.
        std::fs::write(
            home.join(".glut/providers.json"),
            r#"{"credentialStore":"file","providers":{"box":{"kind":"openai-compatible",
                "root":"http://localhost:9/v1","model":"m"}}}"#,
        )
        .unwrap();
        let list = Providers::load(&home).unwrap();
        let store = list.store(&home).unwrap();
        store.set("box@localhost:9", "sk-old").unwrap();
        let (reports, mut got) = mpsc::unbounded_channel();
        let mut said = Vec::new();
        for (word, kept) in [(false, "sk-old"), (true, "sk-new-key")] {
            change(
                &home,
                "box".into(),
                "box@localhost:9".into(),
                "sk-new-key".into(),
                reports.clone(),
            );
            let mut asked = false;
            loop {
                let next = tokio::time::timeout(std::time::Duration::from_secs(30), got.recv())
                    .await
                    .expect("the change comes to an end")
                    .expect("the channel stays open");
                let Report::Key(next) = next else {
                    panic!("only the key's steps are sent")
                };
                match next {
                    Step::Note(text, _) => said.push(text),
                    Step::Ask { reason, answer } => {
                        said.push(reason);
                        assert!(
                            store.get("box@localhost:9").unwrap().as_deref() == Some("sk-old")
                                || asked,
                            "the old key is there while the question is open"
                        );
                        asked = true;
                        answer.send(word).unwrap();
                    }
                    Step::Kept { id, kept } => {
                        assert_eq!((id.as_str(), kept), ("box", word));
                        break;
                    }
                }
            }
            assert!(asked, "the check failed, so the owner was asked");
            assert_eq!(store.get("box@localhost:9").unwrap().as_deref(), Some(kept));
        }
        assert!(
            said.iter().all(|text| !text.contains("sk-new-key")),
            "no message holds the key: {said:?}"
        );
        // Nothing else of the entry changed: the file is as the owner left it.
        assert!(
            std::fs::read_to_string(home.join(".glut/providers.json"))
                .unwrap()
                .contains(r#""model":"m""#)
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn no_key_takes_the_place_of_one_and_none_goes_to_an_entry_that_moved() {
        let home = home();
        let entry = |root: &str| {
            let root = Some(root.to_owned());
            crate::providers::entry("openai-compatible", root, false)
        };
        let first = entry("https://one.example.org/v1");
        let account = providers::account("box", &first);
        std::fs::create_dir_all(home.join(".glut")).unwrap();
        std::fs::write(
            Providers::path(&home),
            r#"{"credentialStore":"file","providers":{}}"#,
        )
        .unwrap();
        providers::change::add(&home, "box", first, Some("sk-first"), false).unwrap();
        let store = || {
            let list = Providers::load(&home).unwrap();
            list.store(&home).unwrap().get(&account).unwrap()
        };
        for nothing in ["", "  \n"] {
            assert!(keep(&home, "box", &account, nothing).is_err());
        }
        assert_eq!(store().as_deref(), Some("sk-first"));
        keep(&home, "box", &account, "sk-second").unwrap();
        assert_eq!(store().as_deref(), Some("sk-second"));
        assert!(keep(&home, "box", "box@two.example.org", "sk-third").is_err());
        assert_eq!(store().as_deref(), Some("sk-second"));
    }
}
