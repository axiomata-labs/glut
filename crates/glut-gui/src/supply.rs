//! What the owner is doing with their providers (glut-gui G10): picking one of the catalog, naming an endpoint of their
//! own, giving a key, signing in, choosing a model — and with their MCP servers: naming one, signing in to it, allowing
//! a project's. Each stands over the page as a dialog or a finder; what it holds is here, what its keys do is the
//! window's (`window/providers.rs`, `window/servers.rs`).

use std::rc::Rc;

use glut::mcp::config::{self, ServerConfig};
use glut::mcp::line;
use glut::providers::catalog::{self, CATALOG, Known, Plan};
use glut::providers::{Entry, Providers};
use glut_app::mcp::{self, SecretFor};
use glut_app::models::{self, Offer, Sort};
use glut_app::plugins;
use glut_app::providers::{self, Way};
use glut_app::text;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::InputState;
use gpui_kit::{App, Entity, Subscription, Task};
use schimmer::parts::Found;
use tokio::sync::oneshot;
use tokio::task::AbortHandle;

use crate::asks;
use crate::texts::{fill, t};

/// The most models shown at once: another word finds the rest.
const MOST_MODELS: usize = 60;
/// The longest name of an endpoint of the owner's own, as an id has it.
const NAME_CHARS: usize = 32;

/// What is being done, over the page.
pub enum Supplying {
    /// The catalog, to pick one to add.
    Catalog(Catalog),
    /// An endpoint of the owner's own, named and addressed.
    Endpoint(Endpoint),
    /// A provider's key, given and checked.
    Key(Box<Keying>),
    /// A sign-in in the browser.
    SignIn(SigningIn),
    /// The models to pick from.
    Models(Box<Choosing>),
    /// Whether this provider goes: its id and name.
    Remove { id: String, name: String },
    /// Whether the owner signs out of it.
    SignOut { id: String, name: String },
    /// An MCP server, named and addressed: a new one, or one changed.
    Server(Box<Naming>),
    /// An MCP server's token, or the secret of the owner's client there.
    Secret(Box<Secreting>),
    /// Whether this very server of the project's may start.
    Allow(Box<mcp::Asking>),
    /// Whether this MCP server goes.
    RemoveServer(String),
    /// Whether the owner signs out of it.
    SignOutOfServer(String),
    /// A plugin: where one comes from, whether it is installed, set back or removed.
    Plugin(Handling),
}

/// What is asked about a plugin.
pub enum Handling {
    /// Where a new one comes from, as the owner writes it.
    Source(Sourcing),
    /// Whether what was fetched is installed: what it is and all it asks for.
    Offer {
        offer: Box<plugins::Offer>,
        update: bool,
    },
    /// Whether it goes back to the version before.
    Back {
        id: String,
        name: String,
        version: String,
    },
    /// Whether it goes, with all it kept.
    Remove { id: String, name: String },
}

/// Where a new plugin comes from.
pub struct Sourcing {
    pub field: Entity<InputState>,
    /// It is being fetched, by this number.
    pub fetching: Option<u64>,
    /// What is wrong with what was written, and what that was.
    pub wrong: Option<String>,
    pub read: String,
    pub _typed: Subscription,
}

impl Sourcing {
    pub fn written(&self, cx: &App) -> String {
        self.field.read(cx).value().trim().to_owned()
    }

    /// Something was typed: what was wrong with another is no longer said, and another is not what is being fetched.
    pub fn typed(&mut self, cx: &App) {
        if self.written(cx) != self.read {
            (self.wrong, self.fetching) = (None, None);
        }
    }
}

/// The catalog, narrowed by what was typed.
pub struct Catalog {
    pub field: Entity<InputState>,
    /// Those the owner has already, by their kind.
    has: Vec<String>,
    /// The rows shown.
    pub found: Rc<Vec<Pick>>,
}

/// A row of the catalog.
#[derive(Debug, Clone, Copy)]
pub enum Pick {
    Known(&'static Known),
    /// Any endpoint that speaks OpenAI's API.
    Own,
}

impl Catalog {
    pub fn new(field: Entity<InputState>, has: Vec<String>) -> Self {
        let mut catalog = Self {
            field,
            has,
            found: Rc::default(),
        };
        catalog.find("");
        catalog
    }

    /// Those that hold every one of `words`, in the catalog's order; the owner's own endpoint is always the last.
    pub fn find(&mut self, words: &str) {
        let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
        let known = CATALOG.iter().filter(|known| {
            let text = format!("{} {} {}", known.id, known.name, way_said(known)).to_lowercase();
            words.iter().all(|word| text.contains(word.as_str()))
        });
        self.found = Rc::new(known.map(Pick::Known).chain([Pick::Own]).collect());
    }

    pub fn rows(&self) -> impl Iterator<Item = Found> + '_ {
        self.found.iter().map(|pick| match pick {
            Pick::Known(known) => {
                let row = Found::new(name_of(known)).place(way_said(known));
                if self.has.iter().any(|kind| kind == known.id) {
                    row.icon(IconName::Check)
                } else {
                    row
                }
            }
            Pick::Own => Found::new(t().provider_own).place(t().provider_own_about),
        })
    }
}

/// The name of `known`, without where it runs: that is said beside it, in the owner's language.
pub fn name_of(known: &Known) -> &'static str {
    known.name.split(" (").next().unwrap_or(known.name)
}

/// How the owner gets on with `known`, in words.
pub fn way_said(known: &Known) -> &'static str {
    let texts = t();
    match providers::way(known) {
        Way::Key(_) if known.plan != Plan::None => texts.way_plan_key,
        Way::Key(true) => texts.way_key_or_sign_in,
        Way::Key(false) => texts.way_key,
        Way::SignIn => texts.way_sign_in,
        Way::Here => texts.way_here,
    }
}

/// An endpoint of the owner's own.
pub struct Endpoint {
    /// The one it changes, which keeps its name; `None` for a new one.
    pub of: Option<(String, Entry)>,
    pub name: Entity<InputState>,
    pub address: Entity<InputState>,
    /// Why it cannot be taken so.
    pub wrong: Option<String>,
    pub _typed: [Subscription; 2],
}

/// The id and the entry of an endpoint called `name` at `address`, which `there` must not hold yet.
///
/// # Errors
///
/// What is wrong with them, in the owner's words.
pub fn endpoint(name: &str, address: &str, there: &Providers) -> Result<(String, Entry), String> {
    let texts = t();
    let id = id_of(name);
    if id.is_empty() {
        return Err(texts.endpoint_no_name.to_owned());
    }
    if there.providers.contains_key(&id) || catalog::known(&id).is_some() {
        return Err(fill(texts.endpoint_taken, &[("name", &id)]));
    }
    let address = address.trim().trim_end_matches('/');
    if !(address.starts_with("https://") || address.starts_with("http://")) {
        return Err(texts.endpoint_no_address.to_owned());
    }
    // Whether a key may go there is judged once one is given.
    let own = |keyless| providers::entry(catalog::CUSTOM, Some(address.to_owned()), keyless);
    own(true).check()?;
    Ok((id, own(false)))
}

/// The id a name the owner typed comes to: small letters, digits and hyphens.
fn id_of(name: &str) -> String {
    let mut id = String::new();
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        match c {
            'ä' => id.push_str("ae"),
            'ö' => id.push_str("oe"),
            'ü' => id.push_str("ue"),
            'ß' => id.push_str("ss"),
            c if c.is_ascii_alphanumeric() => id.push(c),
            _ if !id.is_empty() && !id.ends_with('-') => id.push('-'),
            _ => {}
        }
    }
    let id: String = id.chars().take(NAME_CHARS).collect();
    id.trim_end_matches('-').to_owned()
}

/// An MCP server as the owner names it.
pub struct Naming {
    /// The one that is changed: its name and what it is.
    pub of: Option<(String, ServerConfig)>,
    pub name: Entity<InputState>,
    /// Its address or the command that starts it.
    pub what: Entity<InputState>,
    /// What is wrong with what was written, and what that was: it goes once something else is.
    pub wrong: Option<String>,
    pub read: String,
    pub _typed: [Subscription; 2],
}

impl Naming {
    /// The name and the line as they are written.
    pub fn written(&self, cx: &App) -> [String; 2] {
        [&self.name, &self.what].map(|field| field.read(cx).value().trim().to_owned())
    }

    /// Something was typed.
    pub fn typed(&mut self, cx: &mut App) {
        if self.wrong.is_some() && self.written(cx).concat() != self.read {
            self.wrong = None;
        }
    }

    /// What was written does not do: why.
    pub fn refuse(&mut self, why: String, cx: &App) {
        self.read = self.written(cx).concat();
        self.wrong = Some(why);
    }
}

/// The name and the server the owner wrote, `of` the one they change.
///
/// # Errors
///
/// What is wrong with it, in the owner's words.
pub fn server(
    of: &Option<(String, ServerConfig)>,
    [name, what]: &[String; 2],
) -> Result<(String, ServerConfig), String> {
    let texts = t();
    let name = match of {
        Some((name, _)) => name.clone(),
        None if config::valid_name(name) => name.clone(),
        // A line copied for Claude Code brings the name.
        None if name.is_empty() => {
            let copied = mcp::copied_name(what).unwrap_or_default();
            if config::valid_name(&copied) {
                copied
            } else {
                id_of(&copied)
            }
        }
        None => id_of(name),
    };
    if name.is_empty() {
        return Err(texts.endpoint_no_name.to_owned());
    }
    let kept = of.as_ref().map(|(_, server)| server);
    match mcp::read(what, kept) {
        Some(server) => Ok((name, server)),
        // The dots of a value that is not told stand for the one kept, for its own host alone.
        None if what.contains(line::KEPT) => Err(texts.server_dots.to_owned()),
        None => Err(texts.server_unread.to_owned()),
    }
}

/// An MCP server's token as it is typed, or the secret of the owner's client there.
pub struct Secreting {
    pub purpose: SecretFor,
    /// What it is and where it goes.
    pub about: String,
    pub field: Entity<InputState>,
    pub wrong: Option<String>,
    pub _typed: Subscription,
}

impl Secreting {
    /// What the dialog is called.
    pub fn title(&self) -> String {
        let (words, name) = match &self.purpose {
            SecretFor::Token { name } | SecretFor::Key { id: name, .. } => {
                (t().server_token_title, name)
            }
            SecretFor::ClientSecret { name } => (t().sign_in_title, name),
        };
        fill(words, &[("name", name)])
    }

    /// What its field takes.
    pub fn field_name(&self) -> &'static str {
        match self.purpose {
            SecretFor::ClientSecret { .. } => t().server_client_field,
            _ => t().server_token_field,
        }
    }
}

/// Whose sign-in it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whose {
    Provider,
    /// An MCP server's; `joins`: it is signed in, and only being connected.
    Server {
        joins: bool,
    },
}

/// `entry`, an endpoint of the owner's own, at another address.
///
/// # Errors
///
/// What is wrong with the address.
pub fn moved(entry: &Entry, address: &str) -> Result<Entry, String> {
    let address = address.trim().trim_end_matches('/');
    if !(address.starts_with("https://") || address.starts_with("http://")) {
        return Err(t().endpoint_no_address.to_owned());
    }
    let entry = Entry {
        root: Some(address.to_owned()),
        ..entry.clone()
    };
    // Whether a key may go there is judged once one is given: it may do without there.
    let keyless = Entry {
        key: Some(false),
        ..entry.clone()
    };
    keyless.check()?;
    Ok(entry)
}

/// Where a key for `root` goes, as the owner reads it: the host with its port, and `http` where nothing hides it on its
/// way.
pub fn goes_to(root: &str) -> String {
    let (scheme, rest) = root.split_once("://").unwrap_or(("https", root));
    let host = rest.split('/').next().unwrap_or_default();
    text::revealed(&if scheme == "https" {
        host.to_owned()
    } else {
        format!("{scheme}://{host}")
    })
}

/// How far the check of a key is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checked {
    /// The owner types.
    Typing,
    /// The provider is asked.
    Checking,
    /// It does not take the key, or does not answer: why. The owner may keep it all the same.
    Refused(String),
    /// It is no key, or could not be kept: why.
    Wrong(String),
}

/// A provider's key as it is given.
pub struct Keying {
    pub id: String,
    pub name: String,
    /// The provider: as it will be added, or as it stands.
    pub entry: Entry,
    /// Not added yet.
    pub new: bool,
    /// Where the key goes.
    pub account: String,
    /// A sign-in in the browser hands one out, too.
    pub by_sign_in: bool,
    /// It may do without: a new endpoint of the owner's own.
    pub optional: bool,
    /// The variable of the environment that holds its key already: a run takes that one first, so none is typed.
    pub env: Option<String>,
    /// It answers at another address of the same host: the key it has goes with it, and is what the check asks with.
    pub stays: bool,
    /// `None` for a provider that takes none and is only asked whether it answers.
    pub field: Option<Entity<InputState>>,
    pub checked: Checked,
    /// The check under way, by its number: an older one's answer counts for nothing.
    pub number: u64,
    pub _typed: Option<Subscription>,
}

impl Keying {
    /// The entry as it is kept with `key`, or without one.
    pub fn entry_with(&self, key: Option<&str>) -> Entry {
        let mut entry = self.entry.clone();
        // One the environment holds is a key, too.
        if self.optional && self.env.is_none() {
            entry.key = key.is_none().then_some(false);
        }
        entry
    }
}

/// How a sign-in stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signing {
    /// The address is being made.
    Preparing,
    /// The browser has to open this address; whether Glut opened it.
    At { address: String, opened: bool },
    /// It came to this.
    Done(String),
    /// It came to nothing: why.
    Failed(String),
}

/// A sign-in in the browser.
pub struct SigningIn {
    pub id: String,
    pub name: String,
    pub whose: Whose,
    pub signing: Signing,
    /// The host it gets its tokens from, where that is another than the one signed in at.
    pub tokens: Option<String>,
    /// What the provider's first sign-in has to tell the owner.
    pub welcome: Option<String>,
    /// Where the address goes that the browser ended on, where it could not come back by itself.
    pub paste: Option<oneshot::Sender<String>>,
    pub field: Entity<InputState>,
    pub _typed: Subscription,
    pub task: Option<AbortHandle>,
    pub _carry: Task<()>,
}

impl Drop for SigningIn {
    fn drop(&mut self) {
        // Closed is called off: no browser's answer is waited for any more.
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

/// Whom a model is chosen for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// The session in the window goes on with it.
    Session,
    /// This provider starts with it.
    Provider(String),
    /// The plan being written runs on it.
    Plan,
    /// It takes part in the arena.
    Arena,
}

/// A model to pick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub provider: String,
    pub model: String,
    about: String,
    /// The provider says the account may not use it.
    barred: bool,
    /// In use now.
    now: bool,
    /// No list names it: taken as the owner wrote it.
    written: bool,
}

/// The models to pick from.
pub struct Choosing {
    /// Which opening of it this is: what an earlier one asked for counts for nothing.
    pub number: u64,
    pub target: Target,
    pub field: Entity<InputState>,
    words: String,
    sort: Sort,
    free: bool,
    offers: Vec<Offer>,
    /// The provider and the model in use, and those used lately, in the order they are offered before anything is
    /// typed.
    at_hand: Vec<(String, String)>,
    /// The rows shown, and how many more fit.
    pub found: Rc<Vec<Model>>,
    more: usize,
    /// How many lists are still being asked for, and why the last one did not come.
    pub asking: usize,
    pub failed: Option<String>,
}

impl Choosing {
    /// Models for `target`; `at_hand` begins with the one in use.
    pub fn new(target: Target, field: Entity<InputState>, at_hand: Vec<(String, String)>) -> Self {
        Self {
            number: asks::number(),
            target,
            field,
            words: String::new(),
            sort: Sort::Name,
            free: false,
            offers: Vec::new(),
            at_hand,
            found: Rc::default(),
            more: 0,
            asking: 0,
            failed: None,
        }
    }

    pub fn know(&mut self, offers: Vec<Offer>) {
        self.offers = offers;
        self.find();
    }

    /// A list is being asked for.
    pub fn asks(&mut self) {
        self.asking += 1;
        self.find();
    }

    /// One that was asked for came, or will not.
    pub fn came(&mut self) {
        self.asking -= 1;
        self.find();
    }

    pub fn typed(&mut self, words: &str) {
        words.clone_into(&mut self.words);
        self.find();
    }

    pub fn sort_next(&mut self) {
        self.sort = self.sort.next();
        self.find();
    }

    pub fn free_alone(&mut self) {
        self.free = !self.free;
        self.find();
    }

    fn in_use(&self, provider: &str, model: &str) -> bool {
        let first = self.at_hand.first();
        first.is_some_and(|(own, now)| own == provider && now == model)
    }

    fn find(&mut self) {
        let row = |offer: &Offer| Model {
            provider: offer.provider.clone(),
            model: offer.model.clone(),
            about: offer.about.clone(),
            barred: !offer.usable,
            now: self.in_use(&offer.provider, &offer.model),
            written: false,
        };
        // Before anything is said of what is wanted, what was used lately is the likeliest.
        let plain = self.words.trim().is_empty() && self.sort == Sort::Name && !self.free;
        let mut found: Vec<Model> = Vec::new();
        if plain {
            found.extend(self.at_hand.iter().map(|(provider, model)| {
                let offer = self
                    .offers
                    .iter()
                    .find(|offer| offer.provider == *provider && offer.model == *model);
                offer.map_or_else(|| self.written(provider, model, false), row)
            }));
        }
        let near = found.len();
        let picked = models::picked_out(&self.offers, &self.words, self.sort, self.free);
        for offer in picked {
            let there = found[..near]
                .iter()
                .any(|model| model.provider == offer.provider && model.model == offer.model);
            if !there {
                found.push(row(offer));
            }
        }
        self.more = found.len().saturating_sub(MOST_MODELS);
        found.truncate(MOST_MODELS);
        found.extend(self.as_written());
        self.found = Rc::new(found);
    }

    fn written(&self, provider: &str, model: &str, written: bool) -> Model {
        Model {
            provider: provider.to_owned(),
            model: model.to_owned(),
            about: String::new(),
            barred: false,
            now: self.in_use(provider, model),
            written,
        }
    }

    /// What was typed taken as a model's name, where no list has it: a list may be old, or there is none.
    fn as_written(&self) -> Option<Model> {
        // One still being asked for may have it: half a name is not to be taken for a whole one.
        if self.asking > 0 {
            return None;
        }
        let words = self.words.trim();
        let known = |id: &str| self.offers.iter().any(|offer| offer.provider == id);
        let (provider, model) = match (&self.target, words.split_once(char::is_whitespace)) {
            (Target::Provider(id), None) => (id.as_str(), words),
            (_, Some((id, model))) if known(id) => (id, model.trim()),
            (_, None) => (self.at_hand.first()?.0.as_str(), words),
            _ => return None,
        };
        let listed = self
            .offers
            .iter()
            .any(|offer| offer.provider == provider && offer.model == model);
        let one = !model.is_empty() && !model.contains(char::is_whitespace);
        (one && !listed).then(|| self.written(provider, model, true))
    }

    pub fn rows(&self) -> impl Iterator<Item = Found> + '_ {
        let texts = t();
        self.found.iter().map(move |model| {
            let label = text::clean(&model.model);
            let matched = lit(&label, &self.words);
            let provider =
                (!matches!(self.target, Target::Provider(_))).then(|| text::clean(&model.provider));
            let place = [
                provider.as_deref(),
                Some(model.about.as_str()).filter(|about| !about.is_empty()),
                model.barred.then_some(texts.model_barred),
                model.written.then_some(texts.model_written),
            ];
            let place: Vec<&str> = place.into_iter().flatten().collect();
            let row = Found::new(label).matched(matched).place(place.join(" · "));
            if model.now {
                row.icon(IconName::Check)
            } else {
                row
            }
        })
    }

    /// How the models are ordered, whether only the free ones are shown, and the keys that change that.
    fn shown_how(&self) -> String {
        let texts = t();
        let free = if self.free {
            texts.models_all
        } else {
            texts.models_free
        };
        let order = fill(texts.models_order, &[("order", &self.sort.label())]);
        format!("{order} · {free}")
    }

    /// What the empty field says: what it is for and [`Self::shown_how`], for the line under a long list is out of
    /// sight.
    pub fn hint(&self) -> String {
        format!("{} · {}", t().model_search, self.shown_how())
    }

    /// The line under the rows: how many more there are, and [`Self::shown_how`] — the field's hint is gone once
    /// something is typed.
    pub fn foot(&self) -> String {
        let more = (self.more > 0).then(|| fill(t().changes_more, &[("n", &self.more)]));
        let parts = [more, Some(self.shown_how())];
        parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }

    /// What stands there where nothing was found.
    pub fn empty(&self) -> String {
        let texts = t();
        match &self.failed {
            Some(reason) if self.offers.is_empty() => {
                fill(texts.models_unlisted, &[("reason", reason)])
            }
            _ => texts.models_none.to_owned(),
        }
    }
}

/// The places of the letters in `label` that hold one of `words`, in any case.
fn lit(label: &str, words: &str) -> Vec<usize> {
    let low = |c: char| c.to_lowercase().next().unwrap_or(c);
    let letters: Vec<char> = label.chars().map(low).collect();
    let mut places = Vec::new();
    for word in words.split_whitespace() {
        let word: Vec<char> = word.chars().map(low).collect();
        if let Some(at) = letters.windows(word.len()).position(|part| part == word) {
            places.extend(at..at + word.len());
        }
    }
    places.sort_unstable();
    places.dedup();
    places
}

#[cfg(test)]
mod tests {
    use glut::providers::Providers;
    use glut_app::models::{Facts, Offer};
    use gpui_kit::component::input::InputState;
    use gpui_kit::{AppContext as _, TestAppContext};

    use super::{Catalog, Choosing, MOST_MODELS, Pick, Target, endpoint, goes_to, lit};

    fn offer(provider: &str, model: &str, price: f64) -> Offer {
        Offer {
            provider: provider.into(),
            model: model.into(),
            about: String::new(),
            facts: Facts {
                price: Some(price),
                free: price == 0.,
                ..Facts::default()
            },
            usable: true,
        }
    }

    fn field(cx: &mut TestAppContext) -> gpui_kit::Entity<InputState> {
        cx.update(gpui_kit::init);
        let cx = cx.add_empty_window();
        cx.update(|window, cx| cx.new(|cx| InputState::new(window, cx)))
    }

    #[test]
    fn a_line_copied_for_claude_code_brings_the_servers_name() {
        let line = "claude mcp add --transport http Notion https://mcp.notion.com/mcp";
        let named = |name: &str| {
            let read = super::server(&None, &[name.to_owned(), line.to_owned()]);
            read.expect("a server").0
        };
        assert_eq!(named(""), "Notion");
        assert_eq!(named("mine"), "mine", "the owner's own name comes first");
        let lacking = [String::new(), "https://mcp.notion.com/mcp".to_owned()];
        assert!(super::server(&None, &lacking).is_err());
    }

    #[gpui_kit::test]
    fn the_models_used_lately_come_first_until_something_is_typed(cx: &mut TestAppContext) {
        let at_hand = [("router", "zeta"), ("box", "own")];
        let at_hand = at_hand.map(|(id, model)| (id.to_owned(), model.to_owned()));
        let mut choosing = Choosing::new(Target::Session, field(cx), at_hand.into());
        choosing.know(vec![
            offer("router", "alpha", 3.),
            offer("router", "zeta", 1.),
            offer("router", "beta-free", 0.),
        ]);
        let names = |choosing: &Choosing| -> Vec<String> {
            choosing
                .found
                .iter()
                .map(|found| found.model.clone())
                .collect()
        };
        assert_eq!(names(&choosing), ["zeta", "own", "alpha", "beta-free"]);
        assert!(choosing.found[0].now && !choosing.found[1].now);
        choosing.sort_next();
        choosing.sort_next();
        assert_eq!(names(&choosing), ["beta-free", "zeta", "alpha"], "by price");
        choosing.free_alone();
        assert_eq!(names(&choosing), ["beta-free"]);
        choosing.free_alone();
        // What no list has is taken as it was written: of the provider in use, or of the one named before it.
        choosing.typed("al");
        assert_eq!(names(&choosing), ["alpha", "al"]);
        assert!(choosing.found[1].written && choosing.found[1].provider == "router");
        choosing.typed("alpha");
        assert_eq!(names(&choosing), ["alpha"]);
        choosing.typed("router brand-new");
        assert_eq!(names(&choosing), ["brand-new"]);
        choosing.typed("two words here");
        assert!(names(&choosing).is_empty());
    }

    #[gpui_kit::test]
    fn a_long_list_is_cut_and_says_how_much_is_left(cx: &mut TestAppContext) {
        let mut choosing = Choosing::new(Target::Provider("box".into()), field(cx), Vec::new());
        assert!(choosing.foot().contains("⌃S") && !choosing.foot().contains("12"));
        let many = (0..MOST_MODELS + 12).map(|n| offer("box", &format!("m{n:03}"), 1.));
        choosing.know(many.collect());
        assert_eq!(choosing.found.len(), MOST_MODELS);
        assert!(choosing.foot().contains("12"));
    }

    #[gpui_kit::test]
    fn the_catalog_ends_with_an_endpoint_of_ones_own(cx: &mut TestAppContext) {
        let mut catalog = Catalog::new(field(cx), vec!["openrouter".into()]);
        assert!(matches!(catalog.found.last(), Some(Pick::Own)));
        catalog.find("OPENROUTER");
        let found: Vec<_> = catalog.found.iter().collect();
        assert!(matches!(found[..], [Pick::Known(known), Pick::Own] if known.id == "openrouter"));
        catalog.find("nothing like it");
        assert!(matches!(catalog.found[..], [Pick::Own]));
    }

    #[test]
    fn an_endpoint_is_named_and_addressed_or_it_says_what_is_missing() {
        let there = Providers::default();
        let (id, entry) =
            endpoint(" Büro Server! ", "http://localhost:8080/v1/", &there).expect("fine");
        assert_eq!(id, "buero-server");
        assert_eq!(entry.root(), "http://localhost:8080/v1");
        for (name, address) in [
            ("", "http://localhost:1/v1"),
            ("!!", "http://localhost:1/v1"),
            ("openrouter", "http://localhost:1/v1"),
            ("box", ""),
            ("box", "localhost:1/v1"),
            ("box", "https://me:secret@example.org/v1"),
        ] {
            assert!(endpoint(name, address, &there).is_err(), "{name} {address}");
        }
        // On another machine without https it does without a key: one would go there in the clear.
        let (_, entry) = endpoint("box", "http://192.168.1.5:1/v1", &there).expect("fine");
        assert!(entry.check().is_err());
    }

    #[test]
    fn the_letters_typed_are_lit_wherever_they_stand() {
        assert_eq!(lit("anthropic/Claude", "CLAU"), [10, 11, 12, 13]);
        assert_eq!(lit("abc", "c a"), [0, 2]);
        assert!(lit("abc", "abcd").is_empty());
        assert!(lit("abc", "").is_empty());
    }

    #[test]
    fn a_key_says_which_port_it_goes_to_and_that_nothing_hides_it() {
        assert_eq!(goes_to("https://openrouter.ai/api/v1"), "openrouter.ai");
        assert_eq!(
            goes_to("https://llm.example.org:8443/v1"),
            "llm.example.org:8443"
        );
        assert_eq!(goes_to("http://localhost:8080"), "http://localhost:8080");
    }
}
