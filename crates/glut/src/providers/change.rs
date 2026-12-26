//! `providers.json` changed as the owner says — a provider added, taken away, made the one Glut starts with, tried
//! out: one logic for `glut providers`, the terminal's setup and the window. Nothing in here asks or prints.

use std::path::Path;
use std::time::{Duration, Instant};

use super::catalog::Protocol;
use super::{Entry, Providers, account, check_id, models, resolve, route};
use crate::model::{Message, Model, Usage};
use crate::subscription::Lock;
use crate::{ChatModel, HarnessError};

/// What [`try_out`] gives the model to answer.
const TEST_PROMPT: &str = "Answer with the single word OK.";
/// Its output limit: room for a reasoning model's few thoughts before its word.
const TEST_MAX_TOKENS: u32 = 1024;
/// The most of the answer that is handed on, characters.
const TEST_SHOWN: usize = 80;

/// What adding a provider came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added {
    /// Where its new key is kept, if one was given.
    pub place: Option<String>,
    /// Whether it is the one Glut starts with now.
    pub default: bool,
}

/// Adds provider `id`, or changes the one there is: `entry` takes the place of the old one, whose windows and routing
/// the owner set stay. `key` is kept under the entry's account; without one, a key kept before stays as it is. A key
/// kept for the entry's old host is dropped, never carried to a new one. The first provider is the default, and one
/// added while there is no default; `default` makes any so.
///
/// # Errors
///
/// A message when the id or the entry is no good, or the file or the secret store cannot be read or written.
pub fn add(
    home: &Path,
    id: &str,
    mut entry: Entry,
    key: Option<&str>,
    default: bool,
) -> Result<Added, String> {
    let said = |err: HarnessError| err.to_string();
    check_id(id)?;
    let mut providers = Providers::load(home).map_err(said)?;
    let old = providers.providers.get(id).cloned();
    if let Some(old) = &old {
        entry.windows.clone_from(&old.windows);
        entry.routing.clone_from(&old.routing);
    }
    entry.check()?;
    let store = providers.store(home).map_err(said)?;
    let kept_as = account(id, &entry);
    if let Some(old) = old.map(|old| account(id, &old))
        && old != kept_as
    {
        store.delete(&old).map_err(said)?;
    }
    let needs_key = entry.needs_key();
    let key = key.map(str::trim).filter(|key| !key.is_empty());
    let first = providers.providers.is_empty();
    providers.providers.insert(id.to_owned(), entry);
    if default || first || providers.default.is_none() {
        providers.default = Some(id.to_owned());
    }
    // The file first: a key stored for an entry that never got written would wait for nothing.
    providers.save(home).map_err(said)?;
    match key {
        Some(key) if needs_key => store.set(&kept_as, key).map_err(said)?,
        None if needs_key => {}
        _ => store.delete(&kept_as).map_err(said)?,
    }
    Ok(Added {
        place: (needs_key && key.is_some()).then(|| store.place()),
        default: providers.default.as_deref() == Some(id),
    })
}

/// Takes provider `id` out of the file, its key or its sign-in's tokens out of the store. Returns the providers left;
/// where it was the default there is none after it, unless the owner says so. Blocks on the secret store.
///
/// # Errors
///
/// A message when there is no such provider, or the file or the secret store cannot be read or written: then the
/// provider stands as it did, for what it kept may still be there.
pub fn remove(home: &Path, id: &str) -> Result<Providers, String> {
    let said = |err: HarnessError| err.to_string();
    let mut providers = Providers::load(home).map_err(said)?;
    let removed = providers.providers.remove(id).ok_or_else(|| unknown(id))?;
    let store = providers.store(home).map_err(said)?;
    let kept_as = account(id, &removed);
    // Another window that renews the sign-in just now would write its tokens back.
    let _lock = removed
        .signs_in()
        .then(|| Lock::wait(home, &kept_as))
        .transpose()
        .map_err(said)?;
    // The secret first: a provider gone from the file with its key left behind is one nobody finds again.
    store.delete(&kept_as).map_err(said)?;
    if providers.default.as_deref() == Some(id) {
        providers.default = None;
    }
    providers.save(home).map_err(said)?;
    Ok(providers)
}

/// Makes provider `id` the one Glut starts with.
///
/// # Errors
///
/// A message when there is no such provider, or the file cannot be read or written.
pub fn make_default(home: &Path, id: &str) -> Result<(), String> {
    let mut providers = Providers::load(home).map_err(|err| err.to_string())?;
    if !providers.providers.contains_key(id) {
        return Err(unknown(id));
    }
    providers.default = Some(id.to_owned());
    providers.save(home).map_err(|err| err.to_string())
}

/// Keeps `model` as the one provider `id` starts with.
///
/// # Errors
///
/// A message when there is no such provider, or the file cannot be read or written.
pub fn keep_model(home: &Path, id: &str, model: &str) -> Result<(), String> {
    let mut providers = Providers::load(home).map_err(|err| err.to_string())?;
    let entry = providers.providers.get_mut(id).ok_or_else(|| unknown(id))?;
    entry.model = Some(model.to_owned());
    providers.save(home).map_err(|err| err.to_string())
}

fn unknown(id: &str) -> String {
    format!("no provider {id} (glut providers list shows them)")
}

/// What a provider answered to a word sent to it.
#[derive(Debug, Clone)]
pub struct Answered {
    /// The provider's id and the model that answered.
    pub id: String,
    pub model: String,
    pub took: Duration,
    /// The first words of the answer; `None` where it held none.
    pub text: Option<String>,
    pub usage: Usage,
}

/// Sends provider `id` (the default one for `None`) a word, for `model` or the one it starts with: a paid call, if a
/// tiny one, that proves key, model and connection.
///
/// # Errors
///
/// Why it did not answer.
pub async fn try_out(
    home: &Path,
    id: Option<&str>,
    model: Option<&str>,
) -> Result<Answered, String> {
    // The store is let go before anything is sent: it is no thing to hold across a wait.
    let resolved = {
        let providers = Providers::load(home).map_err(|err| err.to_string())?;
        let store = providers.store(home).map_err(|err| err.to_string())?;
        resolve(&providers, store.as_ref(), id, model, |name| {
            std::env::var(name).ok()
        })?
    };
    let (id, model) = (resolved.id.clone(), resolved.endpoint.model.clone());
    // A gateway's model needs its list to be routed; without one its API is guessed from its id.
    let list = if resolved.protocol == Protocol::Gateway {
        models::current(home, &resolved.id, &resolved.endpoint, resolved.protocol)
            .await
            .ok()
    } else {
        None
    };
    let credential = resolved.credential(home);
    let (endpoint, protocol) = route(resolved.endpoint, resolved.protocol, list.as_ref())?;
    let client = Model::signed(endpoint, protocol, credential).map_err(|err| err.to_string())?;
    let started = Instant::now();
    let reply = client
        .complete(&[Message::user(TEST_PROMPT)], &[], Some(TEST_MAX_TOKENS))
        .await
        .map_err(|err| format!("{id} · {model}: {err}"))?;
    let text = reply.message.content.as_deref().map(str::trim);
    Ok(Answered {
        id,
        model,
        took: started.elapsed(),
        text: text
            .filter(|text| !text.is_empty())
            .map(|text| text.chars().take(TEST_SHOWN).collect()),
        usage: reply.usage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A home of its own whose keys lie in a file: no test reads the Keychain.
    fn home(name: &str) -> std::path::PathBuf {
        let home = std::env::temp_dir().join(format!("glut-change-{name}-{}", std::process::id()));
        crate::own::goes_with_the_test(&home);
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".glut")).unwrap();
        std::fs::write(
            home.join(".glut/providers.json"),
            r#"{"credentialStore":"file","providers":{}}"#,
        )
        .unwrap();
        home
    }

    fn entry(kind: &str, root: Option<&str>) -> Entry {
        Entry {
            kind: kind.into(),
            root: root.map(str::to_owned),
            model: None,
            key_env: None,
            key: None,
            windows: Default::default(),
            routing: Default::default(),
        }
    }

    fn kept(home: &Path, account: &str) -> Option<String> {
        let providers = Providers::load(home).unwrap();
        providers.store(home).unwrap().get(account).unwrap()
    }

    #[test]
    fn a_key_goes_with_its_host_and_what_the_owner_set_for_the_models_stays() {
        let home = home("host");
        let first = "http://localhost:9/v1";
        let added = add(
            &home,
            "box",
            entry("openai-compatible", Some(first)),
            Some(" sk-one "),
            false,
        );
        let added = added.unwrap();
        assert!(added.default && added.place.is_some());
        assert_eq!(kept(&home, "box@localhost:9").as_deref(), Some("sk-one"));
        keep_model(&home, "box", "qwen3").unwrap();
        let mut list = Providers::load(&home).unwrap();
        let entry_now = list.providers.get_mut("box").unwrap();
        entry_now.windows.insert("qwen3".into(), 32_768);
        list.save(&home).unwrap();
        // Moved to another host: the old key goes, never to the new host; the window the owner set stays.
        let moved = entry("openai-compatible", Some("http://localhost:10/v1"));
        let added = add(&home, "box", moved, None, false).unwrap();
        assert_eq!(added.place, None);
        assert_eq!(kept(&home, "box@localhost:9"), None);
        assert_eq!(kept(&home, "box@localhost:10"), None);
        let list = Providers::load(&home).unwrap();
        assert_eq!(list.providers["box"].windows["qwen3"], 32_768);
        // An id that is none, or an entry that is none, changes nothing.
        for (id, kind) in [("../box", "openai"), ("box", "openai-compatible")] {
            assert!(add(&home, id, entry(kind, None), None, true).is_err());
        }
        assert_eq!(Providers::load(&home).unwrap().providers.len(), 1);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_default_goes_with_the_provider_and_only_the_owner_names_another() {
        let home = home("default");
        for id in ["openrouter", "ollama"] {
            add(&home, id, entry(id, None), None, false).unwrap();
        }
        let default = |home: &Path| Providers::load(home).unwrap().default;
        assert_eq!(default(&home).as_deref(), Some("openrouter"));
        make_default(&home, "ollama").unwrap();
        assert_eq!(default(&home).as_deref(), Some("ollama"));
        let left = remove(&home, "ollama").unwrap();
        assert_eq!((left.providers.len(), left.default), (1, None));
        for gone in [
            remove(&home, "ollama").err(),
            make_default(&home, "ollama").err(),
            keep_model(&home, "ollama", "m").err(),
        ] {
            assert!(gone.is_some_and(|reason| reason.contains("ollama")));
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn a_provider_whose_key_cannot_be_deleted_stays() {
        use std::os::unix::fs::PermissionsExt as _;
        let home = home("stuck");
        add(
            &home,
            "openrouter",
            entry("openrouter", None),
            Some("sk-stuck-1"),
            false,
        )
        .unwrap();
        // A store anyone may read is refused as a whole.
        let kept = home.join(".glut/credentials.json");
        let mode = |mode| std::fs::set_permissions(&kept, std::fs::Permissions::from_mode(mode));
        mode(0o644).unwrap();
        assert!(remove(&home, "openrouter").is_err());
        let left = Providers::load(&home).unwrap();
        assert!(
            left.providers.contains_key("openrouter"),
            "to be tried again"
        );
        assert_eq!(left.default.as_deref(), Some("openrouter"));
        mode(0o600).unwrap();
        assert!(remove(&home, "openrouter").unwrap().providers.is_empty());
        assert!(!std::fs::read_to_string(&kept).unwrap().contains("sk-stuck"));
    }
}
