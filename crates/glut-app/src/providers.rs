//! The owner's providers as every surface shows them — each with its model and where its key comes from —, what a start
//! still lacks of them, and the models one offers. What changes them is `glut::providers::change`'s.

use std::path::Path;

use glut::providers::catalog::{self, Plan, SignIn};
use glut::providers::models::{self, ModelList};
use glut::providers::{self, Entry, KEY_SIGN_INS, KeyFrom, Providers};

/// Where the key of a provider comes from, or what is missing of it. Never the key itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    /// This environment variable holds it: it is changed there.
    Env(String),
    /// It lies in the secret store.
    Kept,
    /// The owner is signed in, as whom where the provider said it.
    SignedIn(Option<String>),
    /// The provider asks for none.
    NotNeeded,
    /// There is none.
    Missing,
    /// Nobody is signed in.
    SignedOut,
    /// The secret store cannot be read: why.
    Unreadable(String),
}

impl Key {
    /// Whether a run gets on with it.
    pub fn serves(&self) -> bool {
        !matches!(self, Key::Missing | Key::SignedOut | Key::Unreadable(_))
    }
}

/// One of the owner's providers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    /// As the owner reads it ([`name_of`]).
    pub name: String,
    /// An endpoint of the owner's own, with an address they gave.
    pub own: bool,
    pub root: String,
    /// The model it starts with.
    pub model: Option<String>,
    /// Whether Glut starts with it.
    pub default: bool,
    pub key: Key,
    /// Whether the owner signs in to it with an account: there is no key to type.
    pub signs_in: bool,
    /// Whether a sign-in in the browser hands Glut its key.
    pub key_by_sign_in: bool,
    /// Whether its use is a subscription's: no price per call.
    pub plan: bool,
}

/// What the owner reads provider `id` of `kind` as: the catalog's name of it, without where it runs, and the id where
/// the owner has another of the kind — a second account is not to be taken for the first.
pub fn name_of(id: &str, kind: &str) -> String {
    let Some(known) = catalog::known(kind) else {
        return crate::text::clean(id);
    };
    let name = known.name.split(" (").next().unwrap_or(known.name);
    if known.id == id {
        name.to_owned()
    } else {
        format!("{name} ({})", crate::text::clean(id))
    }
}

/// The owner's providers, the one Glut starts with first. Reads the secret store: not for a thread that draws.
///
/// # Errors
///
/// A message when `providers.json` or the store's choice cannot be read.
pub fn list(home: &Path) -> Result<Vec<Listed>, String> {
    let providers = Providers::load(home).map_err(|err| err.to_string())?;
    let default = providers.pick(None).ok().map(|(id, _)| id.to_owned());
    let mut listed: Vec<Listed> = providers
        .providers
        .iter()
        .map(|(id, entry)| {
            let known = catalog::known(&entry.kind);
            Listed {
                name: name_of(id, &entry.kind),
                own: entry.kind == catalog::CUSTOM,
                root: entry.root().to_owned(),
                model: entry.model.clone(),
                default: default.as_ref() == Some(id),
                key: key_of(home, &providers, id, entry),
                signs_in: entry.signs_in(),
                key_by_sign_in: KEY_SIGN_INS.contains(&entry.kind.as_str()),
                plan: known.is_some_and(|known| known.plan != Plan::None),
                id: id.clone(),
            }
        })
        .collect();
    listed.sort_by_key(|provider| !provider.default);
    Ok(listed)
}

/// Where the key of `entry` comes from, found the way a run finds it.
fn key_of(home: &Path, providers: &Providers, id: &str, entry: &Entry) -> Key {
    let store = match providers.store(home) {
        Ok(store) => store,
        Err(err) => return Key::Unreadable(err.to_string()),
    };
    let account = providers::account(id, entry);
    // The model only fills the endpoint.
    let env = |name: &str| std::env::var(name).ok();
    match providers::resolve(providers, store.as_ref(), Some(id), Some("-"), env) {
        Ok(resolved) => match resolved.key_from {
            KeyFrom::Env(name) => Key::Env(name),
            KeyFrom::Store => Key::Kept,
            KeyFrom::NotNeeded => Key::NotNeeded,
            KeyFrom::SignedIn => Key::SignedIn(
                glut::subscription::load(home, &account)
                    .ok()
                    .flatten()
                    .and_then(|record| record.email),
            ),
        },
        Err(_) => match store.get(&account) {
            Err(err) => Key::Unreadable(err.to_string()),
            Ok(_) if entry.signs_in() => Key::SignedOut,
            Ok(_) => Key::Missing,
        },
    }
}

/// What a session cannot start without.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lacking {
    /// There is no provider at all.
    Provider,
    /// There are some, and none is the one to start with.
    Default,
    /// This provider has no key, or nobody is signed in.
    Key(String),
    /// This provider has no model.
    Model(String),
}

/// What is missing before a session starts on `provider`, or on the one Glut starts with; `None` where nothing is, or
/// where the file cannot be read: the start says that itself. Reads the secret store: not for a thread that draws.
pub fn lacking(home: &Path, provider: Option<&str>) -> Option<Lacking> {
    let providers = Providers::load(home).ok()?;
    if providers.providers.is_empty() {
        return Some(Lacking::Provider);
    }
    let Ok((id, entry)) = providers.pick(provider) else {
        return Some(Lacking::Default);
    };
    if matches!(
        key_of(home, &providers, id, entry),
        Key::Missing | Key::SignedOut
    ) {
        return Some(Lacking::Key(id.to_owned()));
    }
    entry.model.is_none().then(|| Lacking::Model(id.to_owned()))
}

/// The entry of the catalog's provider `kind`, or of an endpoint of the owner's own at `root` — without a key where
/// `keyless`.
pub fn entry(kind: &str, root: Option<String>, keyless: bool) -> Entry {
    Entry {
        kind: kind.to_owned(),
        root,
        model: None,
        key_env: None,
        key: (kind == catalog::CUSTOM && keyless).then_some(false),
        windows: Default::default(),
        routing: Default::default(),
    }
}

/// How the owner gets on with a provider of the catalog, for a list to pick from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// By a key they type; `true`: or by a sign-in that hands one out.
    Key(bool),
    /// By signing in with their account.
    SignIn,
    /// Without: it runs on this machine.
    Here,
}

/// The way to `known`.
pub fn way(known: &catalog::Known) -> Way {
    match known.sign_in {
        SignIn::Key => Way::Key(KEY_SIGN_INS.contains(&known.id)),
        SignIn::ChatGpt => Way::SignIn,
        SignIn::None => Way::Here,
    }
}

/// The way to `known` in the owner's language, for a list to pick from.
pub fn way_said(known: &catalog::Known) -> &'static str {
    match way(known) {
        Way::Key(_) if known.plan != Plan::None => tr!(way_plan_key),
        Way::Key(true) => tr!(way_key_or_sign_in),
        Way::Key(false) => tr!(way_key),
        Way::SignIn => tr!(way_sign_in),
        Way::Here => tr!(way_here),
    }
}

/// The models provider `id` offers, asked of it now and kept; where it does not answer, the list kept before.
///
/// # Errors
///
/// Why there is no list: no key, no answer.
pub async fn models(home: &Path, id: &str) -> Result<ModelList, String> {
    let resolved = {
        let list = Providers::load(home).map_err(|err| err.to_string())?;
        let store = list.store(home).map_err(|err| err.to_string())?;
        // `-` only stands in for the model to reach the endpoint: the list is what is asked for.
        providers::resolve(&list, store.as_ref(), Some(id), Some("-"), |name| {
            std::env::var(name).ok()
        })?
    };
    let mut endpoint = resolved.endpoint.clone();
    if let Some(credential) = resolved.credential(home) {
        endpoint.api_key = Some(credential.bearer().await.map_err(|err| err.to_string())?);
    }
    match models::fetch(&endpoint, resolved.protocol).await {
        Ok(found) => {
            // Not kept is not lost: this list serves now, the next one is asked for again.
            let _ = models::keep(home, id, &found);
            Ok(found)
        }
        Err(reason) => {
            models::cached(home, id, endpoint.base_url.trim_end_matches('/')).ok_or(reason)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glut::providers::change;

    /// A home of its own whose keys lie in a file: no test reads the Keychain.
    fn home(name: &str) -> std::path::PathBuf {
        let home =
            std::env::temp_dir().join(format!("glut-app-providers-{name}-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".glut")).unwrap();
        std::fs::write(
            home.join(".glut/providers.json"),
            r#"{"credentialStore":"file","providers":{}}"#,
        )
        .unwrap();
        home
    }

    /// An endpoint of the owner's own: no variable of the machine the tests run on holds its key.
    fn boxed(port: u16, keyless: bool) -> Entry {
        let root = format!("http://localhost:{port}/v1");
        entry(catalog::CUSTOM, Some(root), keyless)
    }

    #[test]
    fn what_a_start_lacks_is_named_one_after_the_other() {
        let home = home("lacking");
        assert_eq!(lacking(&home, None), Some(Lacking::Provider));
        change::add(&home, "box", boxed(9, false), None, false).unwrap();
        assert_eq!(lacking(&home, None), Some(Lacking::Key("box".into())));
        change::add(&home, "box", boxed(9, false), Some("sk-one"), false).unwrap();
        assert_eq!(lacking(&home, None), Some(Lacking::Model("box".into())));
        change::keep_model(&home, "box", "m").unwrap();
        assert_eq!(lacking(&home, None), None);
        // Two and no default: neither is Glut's to choose.
        for port in [10, 11] {
            change::add(
                &home,
                &format!("box-{port}"),
                boxed(port, true),
                None,
                false,
            )
            .unwrap();
        }
        change::remove(&home, "box").unwrap();
        assert_eq!(lacking(&home, None), Some(Lacking::Default));
        assert_eq!(
            lacking(&home, Some("box-10")),
            Some(Lacking::Model("box-10".into()))
        );
        // A file that cannot be read is no missing provider.
        std::fs::write(home.join(".glut/providers.json"), "{,}").unwrap();
        assert_eq!(lacking(&home, None), None);
        assert!(list(&home).is_err());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_providers_say_where_their_keys_come_from_and_never_the_key() {
        let home = home("list");
        change::add(&home, "own", boxed(9, false), Some("sk-secret"), false).unwrap();
        change::add(&home, "bare", boxed(10, true), None, true).unwrap();
        change::add(&home, "keyless", boxed(11, false), None, false).unwrap();
        change::add(&home, "chatgpt", entry("chatgpt", None, false), None, false).unwrap();
        let listed = list(&home).unwrap();
        let state: Vec<_> = listed
            .iter()
            .map(|provider| (provider.id.as_str(), provider.default, provider.key.clone()))
            .collect();
        assert_eq!(
            state,
            [
                ("bare", true, Key::NotNeeded),
                ("chatgpt", false, Key::SignedOut),
                ("keyless", false, Key::Missing),
                ("own", false, Key::Kept),
            ]
        );
        assert!(listed[1].signs_in && listed[1].plan && listed[1].name == "ChatGPT");
        assert!(!format!("{listed:?}").contains("sk-secret"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_second_account_is_told_from_the_first() {
        assert_eq!(name_of("openrouter", "openrouter"), "OpenRouter");
        assert_eq!(name_of("work", "openrouter"), "OpenRouter (work)");
        assert_eq!(
            name_of("ollama", "ollama"),
            "Ollama",
            "without where it runs"
        );
        assert_eq!(name_of("my-box", catalog::CUSTOM), "my-box");
    }
}
