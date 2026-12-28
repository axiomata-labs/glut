//! The owner's providers from the window (glut-gui G10): one added from the catalog or by its address, its key given
//! and checked, a sign-in in the browser, the model to go on or to start with — and what a session still lacks before
//! it can begin. What each step holds is [`crate::supply`]'s, what is kept is `glut::providers::change`'s.

use std::path::PathBuf;

use glut::providers::catalog::{self, Known};
use glut::providers::{self as kept, Entry, KeyChange, Providers, change};
use glut_app::mcp;
use glut_app::providers::{self, Lacking, Way};
use glut_app::session::Report;
use glut_app::text::{self, Tone};
use glut_app::{key, login, models, tr};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use tokio::sync::mpsc;

use super::{GlutWindow, PageKind, Stage};
use crate::asks;
use crate::live::{Hold, Live, Wanted};
use crate::settings::{Asked, Said};
use crate::supply::{
    Catalog, Checked, Choosing, Endpoint, Handling, Keying, Model, Pick, Signing, SigningIn,
    Supplying, Target, Whose, endpoint, moved,
};
use crate::texts::{fill, t};

mod pages;

pub(super) use pages::whole_lines;

/// Why a session was not made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Unmade {
    /// A provider, its key or its model is missing.
    Lacks(Lacking),
    /// Something else: why.
    Why(String),
}

impl Unmade {
    /// Why no session came of it, `reason` as the start said it: something of the provider's missing — of `on`, or the
    /// one Glut starts with —, or else that.
    pub(super) async fn of(reason: String, home: PathBuf, on: Option<String>) -> Self {
        // It reads the secret store.
        let lacking =
            tokio::task::spawn_blocking(move || providers::lacking(&home, on.as_deref())).await;
        match lacking {
            Ok(Some(lacking)) => Self::Lacks(lacking),
            _ => Self::Why(reason),
        }
    }
}

impl GlutWindow {
    /// Reads the owner's providers anew, for the settings and for what the field suggests.
    pub(super) fn list_providers(&mut self, cx: &mut Context<Self>) {
        for live in self.lives() {
            live.know_providers();
        }
        self.tell_cache(cx);
        let home = self.home.clone();
        let list = cx.background_spawn(async move { providers::list(&home) });
        cx.spawn(async move |this, cx| {
            let list = list.await;
            this.update(cx, |view, cx| {
                view.settings
                    .update(cx, |settings, cx| settings.know(list, cx));
            })
            .ok();
        })
        .detach();
    }

    /// The settings, with the providers in sight.
    pub(super) fn show_providers(&mut self, cx: &mut Context<Self>) {
        self.settings
            .update(cx, |settings, cx| settings.show_providers(cx));
        self.turn_to(PageKind::Settings, cx);
        self.list_providers(cx);
    }

    /// What the owner chose in the settings.
    pub(super) fn asked_by_settings(&mut self, asked: Asked, cx: &mut Context<Self>) {
        match asked {
            Asked::Providers => self.list_providers(cx),
            Asked::Add => self.add_provider(cx),
            Asked::Model(id) => self.choose_model_for(Target::Provider(id), cx),
            Asked::Default(id) => {
                let done = change::make_default(&self.home, &id);
                let fine = done.is_ok();
                self.tell_settings(&id, done.map(|()| None), cx);
                if fine {
                    self.begin_with(&id, cx);
                }
            }
            Asked::Key(id) => {
                if let Err(reason) = self.ask_key(&id, cx) {
                    self.tell_settings(&id, Err(reason), cx);
                }
            }
            Asked::Address(id) => self.change_address(id, cx),
            Asked::SignIn(id) => self.sign_in(id, cx),
            Asked::SignOut(id) => self.ask_sign_out(id, cx),
            Asked::Remove(id) => self.supply(
                Supplying::Remove {
                    name: named(&self.home, &id),
                    id,
                },
                cx,
            ),
            Asked::Test(id) => self.try_provider(id, cx),
            Asked::Speak(lang) => {
                let unkept = self.speak(lang, cx).err();
                self.settings
                    .update(cx, |settings, cx| settings.not_kept(unkept, cx));
            }
            Asked::Cache(mode) => {
                let unkept = self.keep_cache(mode, cx).err();
                self.settings
                    .update(cx, |settings, cx| settings.not_kept(unkept, cx));
            }
            Asked::CacheCompacts(on) => {
                let unkept = glut_app::warm::set_compacts(&self.home, on).err();
                self.tell_cache(cx);
                self.settings
                    .update(cx, |settings, cx| settings.not_kept(unkept, cx));
            }
        }
    }

    /// Whether the owner signs out of `id`.
    pub(super) fn ask_sign_out(&mut self, id: String, cx: &mut Context<Self>) {
        let name = named(&self.home, &id);
        self.supply(Supplying::SignOut { id, name }, cx);
    }

    /// Says under the provider's row what came of it; `Ok(None)` takes away what stood there.
    fn tell_settings(
        &mut self,
        id: &str,
        came: Result<Option<String>, String>,
        cx: &mut Context<Self>,
    ) {
        let said = match came {
            Ok(None) => None,
            Ok(Some(words)) => Some(Said::Well(words)),
            Err(reason) => Some(Said::Wrong(text::clean(&reason))),
        };
        self.settings
            .update(cx, |settings, cx| settings.say(id, said, cx));
    }

    /// Puts `next` up in place of what stood there.
    pub(super) fn supply(&mut self, next: Supplying, cx: &mut Context<Self>) {
        self.unread = matches!(
            next,
            Supplying::Allow(_) | Supplying::Plugin(Handling::Offer { .. })
        );
        self.supplying = Some(next);
        self.supply_keys = self
            .supply_fields()
            .first()
            .map(|field| field.focus_handle(cx));
        self.dialog.restart();
        self.dialog_tabbed = false;
        cx.notify();
    }

    /// Takes what stands there away, the keys back to the page.
    pub(super) fn drop_supply(&mut self, cx: &mut Context<Self>) {
        match self.supplying.take() {
            None => return,
            // Back to the team it was picked for.
            Some(Supplying::Models(choosing)) if matches!(choosing.target, Target::Part(_)) => {
                return self.supply(Supplying::Team, cx);
            }
            Some(Supplying::Team) => self.teaming = None,
            Some(Supplying::SignIn(sign_in)) if sign_in.whose != Whose::Provider => {
                self.list_servers(cx);
            }
            // It is kept: left unread, what the sign-in means still holds.
            Some(Supplying::SignIn(sign_in)) if matches!(sign_in.signing, Signing::Done(_)) => {
                let id = sign_in.id.clone();
                self.renews(&id, cx);
                self.list_providers(cx);
            }
            Some(_) => {}
        }
        // What waited for the model to be picked waits for the owner's word now.
        if let Some(live) = self.live()
            && live.hold == Hold::Pick
        {
            live.hold = Hold::Word;
        }
        self.keys_back(cx);
        // A step further than it was, it may lack something else now.
        self.look_again(cx);
        cx.notify();
    }

    /// The keys go back to the page that was under what stood there.
    pub(super) fn keys_back(&self, cx: &mut Context<Self>) {
        self.in_window(cx, |view, window, cx| {
            if view.supplying.is_some() {
                return;
            }
            if view.page == PageKind::Conversation {
                view.input.focus_handle(cx).focus(window, cx);
            } else {
                view.focus.focus(window, cx);
            }
        });
    }

    /// The key of provider `id` changed: the sessions that run on it go on with the new one.
    pub(super) fn renews(&mut self, id: &str, cx: &mut Context<Self>) {
        let runtime = self.runtime.clone();
        for live in self.lives().filter(|live| live.engine.provider == id) {
            live.renews = true;
            live.renew(&runtime);
        }
        if self.occupied() {
            self.run_clock(cx);
        }
    }

    /// The lists are read anew, and a session that waits for a provider begins on `id`: the one just set up is the one
    /// the owner means, whatever a kept session ran on.
    pub(super) fn begin_with(&mut self, id: &str, cx: &mut Context<Self>) {
        self.list_providers(cx);
        if let Stage::Lacking { wanted, .. } = &mut self.stage {
            wanted.on = Some(id.to_owned());
            self.look_again(cx);
        }
        cx.notify();
    }

    /// Whether the session that waits for a provider still lacks something, off the window's thread: the secret store
    /// is read. Where nothing is missing any more it begins — with the owner on its page: whoever is in the settings
    /// stays there.
    pub(super) fn look_again(&mut self, cx: &mut Context<Self>) {
        let Stage::Lacking { wanted, .. } = &self.stage else {
            return;
        };
        if self.page != PageKind::Conversation {
            return;
        }
        let (home, started) = (self.home.clone(), self.started);
        let (on, model) = begins_on(wanted, &home);
        let looks = cx.background_spawn(async move {
            // A kept session brings its model along.
            providers::lacking(&home, on.as_deref())
                .filter(|lacking| model.is_none() || !matches!(lacking, Lacking::Model(_)))
        });
        cx.spawn(async move |this, cx| {
            let found = looks.await;
            this.update(cx, |view, cx| {
                let waits = matches!(view.stage, Stage::Lacking { .. })
                    && view.started == started
                    && view.page == PageKind::Conversation
                    && view.supplying.is_none();
                if !waits {
                    return;
                }
                let Stage::Lacking { wanted, .. } =
                    std::mem::replace(&mut view.stage, Stage::Closed)
                else {
                    return;
                };
                match found {
                    Some(lacking) => view.stage = Stage::Lacking { wanted, lacking },
                    // What else stands in the way the start says.
                    None => view.start(wanted, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The session goes on with the key its provider has now, once nothing works any more.
    pub(super) fn renew(&mut self, cx: &mut Context<Self>) {
        self.goes_on_with(cx, Live::renew);
    }

    /// What the owner chose while something worked comes now: another model, or the same one with another key.
    pub(super) fn catch_up(&mut self, cx: &mut Context<Self>) {
        self.goes_on_with(cx, Live::catch_up);
    }

    /// The model the owner chose while something worked, once nothing does any more.
    pub(super) fn switch_late(&mut self, cx: &mut Context<Self>) {
        self.goes_on_with(cx, Live::switch_late);
    }

    /// `/provider add`, the settings' key: the catalog.
    pub(super) fn add_provider(&mut self, cx: &mut Context<Self>) {
        let has = Providers::load(&self.home)
            .map(|list| {
                list.providers
                    .into_values()
                    .map(|entry| entry.kind)
                    .collect()
            })
            .unwrap_or_default();
        self.in_window(cx, |view, window, cx| {
            let field = cx.new(|cx| InputState::new(window, cx).placeholder(t().provider_search));
            view.supply(Supplying::Catalog(Catalog::new(field, has)), cx);
        });
    }

    /// The owner takes `pick` of the catalog.
    fn take_pick(&mut self, pick: Pick, cx: &mut Context<Self>) {
        match pick {
            Pick::Known(known) => self.take_known(known, cx),
            Pick::Own => self.ask_address(None, cx),
        }
    }

    /// Another address for endpoint `id`.
    fn change_address(&mut self, id: String, cx: &mut Context<Self>) {
        let there = Providers::load(&self.home);
        match there.map(|list| list.providers.get(&id).cloned()) {
            Ok(Some(entry)) => self.ask_address(Some((id, entry)), cx),
            Ok(None) => self.list_providers(cx),
            Err(err) => self.refuse(&id, err.to_string(), cx),
        }
    }

    /// An endpoint of the owner's own by its name and address: a new one, or `of` with another address.
    fn ask_address(&mut self, of: Option<(String, Entry)>, cx: &mut Context<Self>) {
        self.in_window(cx, |view, window, cx| {
            let name = cx.new(|cx| InputState::new(window, cx));
            let address = cx.new(|cx| InputState::new(window, cx).placeholder("https://…/v1"));
            if let Some((_, entry)) = &of {
                let root = entry.root().to_owned();
                address.update(cx, |field, cx| field.set_value(root, window, cx));
            }
            let _typed = [&name, &address].map(|field| {
                cx.subscribe(field, |view: &mut Self, _, event: &InputEvent, cx| {
                    if let (InputEvent::Change, Some(Supplying::Endpoint(own))) =
                        (event, &mut view.supplying)
                    {
                        own.wrong = None;
                        cx.notify();
                    }
                })
            });
            let own = Endpoint {
                of,
                name,
                address,
                wrong: None,
                _typed,
            };
            view.supply(Supplying::Endpoint(own), cx);
        });
    }

    /// The way to `known`: its key, a sign-in, or nothing but whether it answers. One the owner has already is not
    /// written over: its key or its sign-in is renewed.
    fn take_known(&mut self, known: &'static Known, cx: &mut Context<Self>) {
        let there =
            Providers::load(&self.home).is_ok_and(|list| list.providers.contains_key(known.id));
        let entry = providers::entry(known.id, None, false);
        match providers::way(known) {
            Way::SignIn => self.sign_in(known.id.to_owned(), cx),
            Way::Here if there => self.choose_model_for(Target::Provider(known.id.into()), cx),
            Way::Key(_) if there => {
                if let Err(reason) = self.ask_key(known.id, cx) {
                    self.supplying = None;
                    self.refuse(known.id, reason, cx);
                }
            }
            Way::Key(_) | Way::Here => self.ask_key_of(known.id.into(), entry, true, cx),
        }
    }

    /// Says where the owner is what stands in the way: under the provider's row, or in the conversation.
    fn refuse(&mut self, id: &str, reason: String, cx: &mut Context<Self>) {
        if self.page == PageKind::Settings {
            self.tell_settings(id, Err(reason), cx);
        } else {
            self.say(text::clean(&reason), Tone::Fault);
            cx.notify();
        }
    }

    /// The endpoint named and addressed: on to its key.
    fn take_endpoint(&mut self, cx: &mut Context<Self>) {
        let there = Providers::load(&self.home);
        let Some(Supplying::Endpoint(own)) = &mut self.supplying else {
            return;
        };
        let (name, address) = (own.name.read(cx).value(), own.address.read(cx).value());
        let taken = match &own.of {
            Some((id, entry)) => moved(entry, &address).map(|entry| (id.clone(), entry)),
            None => there
                .map_err(|err| err.to_string())
                .and_then(|there| endpoint(&name, &address, &there)),
        };
        // On the same host its key goes with it: only another one is asked about anew.
        let stays = |id: &str, entry: &Entry| {
            let was = own.of.as_ref().map(|(_, was)| kept::account(id, was));
            was.is_some_and(|was| was == kept::account(id, entry))
        };
        match taken {
            // The address it has: nothing to do.
            Ok((_, entry)) if own.of.as_ref().is_some_and(|(_, was)| *was == entry) => {
                self.drop_supply(cx);
            }
            Ok((id, entry)) if stays(&id, &entry) => {
                // Not where its key would go unhidden.
                match entry.check() {
                    Ok(()) => self.ask_with(id, entry, true, true, cx),
                    Err(reason) => self.refuse_address(&reason, cx),
                }
            }
            Ok((id, entry)) => {
                let entry = Entry { key: None, ..entry };
                self.ask_key_of(id, entry, true, cx);
            }
            Err(reason) => self.refuse_address(&reason, cx),
        }
    }

    fn refuse_address(&mut self, reason: &str, cx: &mut Context<Self>) {
        if let Some(Supplying::Endpoint(own)) = &mut self.supplying {
            own.wrong = Some(text::clean(reason));
        }
        cx.notify();
    }

    /// `/provider key [id]`, the settings' "change key": the key of a provider the owner has.
    ///
    /// # Errors
    ///
    /// Why it takes none: there is no such provider, it signs in, needs none, or the environment holds it.
    pub(super) fn ask_key(&mut self, id: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let list = Providers::load(&self.home).map_err(|err| err.to_string())?;
        let asked = (!id.is_empty()).then_some(id);
        match kept::key_change(&list, asked, |name| std::env::var(name).ok())? {
            KeyChange::Asked { id, .. } => {
                let entry = list.providers[&id].clone();
                self.ask_key_of(id, entry, false, cx);
                Ok(())
            }
            KeyChange::SignedIn(id) => {
                self.sign_in(id, cx);
                Ok(())
            }
            // A server of the owner's own may ask for one by now.
            KeyChange::NotNeeded(id) if list.providers[&id].kind == catalog::CUSTOM => {
                let entry = Entry {
                    key: None,
                    ..list.providers[&id].clone()
                };
                self.ask_key_of(id, entry, true, cx);
                Ok(())
            }
            KeyChange::NotNeeded(id) => Err(tr!(key_no_key_needed, id = id)),
            KeyChange::Env { id, name } => Err(tr!(key_env_now, id = id, name = name)),
        }
    }

    pub(super) fn ask_key_of(
        &mut self,
        id: String,
        entry: Entry,
        new: bool,
        cx: &mut Context<Self>,
    ) {
        self.ask_with(id, entry, new, false, cx);
    }

    /// The key of provider `id`, asked for as `entry` needs it — or, where the provider only `stays` on its host,
    /// checked with the one it has.
    fn ask_with(
        &mut self,
        id: String,
        entry: Entry,
        new: bool,
        stays: bool,
        cx: &mut Context<Self>,
    ) {
        self.in_window(cx, move |view, window, cx| {
            let own = entry.kind == catalog::CUSTOM;
            let env = entry.key_env().filter(|name| {
                let set = std::env::var(name);
                entry.needs_key() && set.is_ok_and(|value| !value.trim().is_empty())
            });
            let env = env.map(str::to_owned);
            let takes_key = !stays && env.is_none() && (own || entry.needs_key());
            // The variable's key goes to another host than it was meant for: not without the owner's word.
            let waits = takes_key || (own && env.is_some() && !stays);
            let field = takes_key.then(|| {
                cx.new(|cx| {
                    InputState::new(window, cx)
                        .masked(true)
                        .placeholder(t().key_field)
                })
            });
            let _typed = field.as_ref().map(|field| {
                cx.subscribe(field, |view: &mut Self, _, event: &InputEvent, cx| {
                    // Another key than the one that was asked about.
                    if let (InputEvent::Change, Some(Supplying::Key(keying))) =
                        (event, &mut view.supplying)
                        && keying.checked != Checked::Typing
                    {
                        keying.checked = Checked::Typing;
                        keying.number = asks::number();
                        cx.notify();
                    }
                })
            });
            let keying = Keying {
                account: kept::account(&id, &entry),
                name: providers::name_of(&id, &entry.kind),
                by_sign_in: env.is_none() && kept::check_key_sign_in(&view.home, &id).is_ok(),
                optional: own && new && !stays,
                env,
                stays,
                new,
                field,
                checked: Checked::Typing,
                number: 0,
                _typed,
                id,
                entry,
            };
            view.supply(Supplying::Key(Box::new(keying)), cx);
            if !waits {
                view.check_key(cx);
            }
        });
    }

    /// The key as it was typed goes to its provider, which says whether it takes it; one it takes is kept.
    fn check_key(&mut self, cx: &mut Context<Self>) {
        let Some((id, entry, key, number)) = self.typed_key(cx) else {
            return cx.notify();
        };
        let stays = matches!(&self.supplying, Some(Supplying::Key(keying)) if keying.stays);
        let asked = {
            let key = key.clone().or_else(|| self.key_of_environment());
            let (home, asked) = (self.home.clone(), id.clone());
            self.runtime.spawn(async move {
                let key = if stays {
                    tokio::task::spawn_blocking(move || key::held(&home, &asked))
                        .await
                        .map_err(|err| err.to_string())
                        .flatten()?
                } else {
                    key
                };
                key::proves(&id, &entry, key.as_deref()).await
            })
        };
        cx.spawn(async move |this, cx| {
            let proved = asked.await.map_err(|err| err.to_string()).flatten();
            this.update(cx, |view, cx| {
                let Some(Supplying::Key(keying)) = &mut view.supplying else {
                    return;
                };
                if keying.number != number {
                    return;
                }
                match proved {
                    Ok(()) => view.keep_key(key, cx),
                    Err(reason) => {
                        keying.checked = Checked::Refused(text::clean(&reason));
                        // The key beside it says "all the same" now: it is to be read first.
                        view.dialog.restart();
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The key the environment holds for the provider at hand.
    fn key_of_environment(&self) -> Option<String> {
        let Some(Supplying::Key(keying)) = &self.supplying else {
            return None;
        };
        let value = std::env::var(keying.env.as_ref()?).ok()?;
        Some(value.trim().to_owned())
    }

    /// What is typed as a key now, taken for a check of its own; `None` where it is none, which the dialog then says.
    fn typed_key(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(String, Entry, Option<String>, u64)> {
        let Some(Supplying::Key(keying)) = &mut self.supplying else {
            return None;
        };
        if keying.checked == Checked::Checking {
            return None;
        }
        let words = keying.field.as_ref().map(|field| field.read(cx).value());
        let key = match words {
            Some(words) if !(keying.optional && words.trim().is_empty()) => {
                match key::typed(&words) {
                    Ok(key) => Some(key),
                    Err((said, _)) => {
                        keying.checked = Checked::Wrong(said);
                        return None;
                    }
                }
            }
            _ => None,
        };
        keying.number = asks::number();
        keying.checked = Checked::Checking;
        let entry = keying.entry_with(key.as_deref());
        Some((keying.id.clone(), entry, key, keying.number))
    }

    /// Keeps the key though its provider did not take it: the owner's word.
    pub(super) fn keep_all_the_same(&mut self, cx: &mut Context<Self>) {
        if !matches!(&self.supplying, Some(Supplying::Key(keying))
            if matches!(keying.checked, Checked::Refused(_)))
        {
            return;
        }
        if let Some((_, _, key, _)) = self.typed_key(cx) {
            self.keep_key(key, cx);
        }
        cx.notify();
    }

    /// Keeps the provider with `key`, off the window's thread: the secret store may take its time.
    fn keep_key(&mut self, key: Option<String>, cx: &mut Context<Self>) {
        let first = matches!(self.stage, Stage::Lacking { .. });
        let Some(Supplying::Key(keying)) = &mut self.supplying else {
            return;
        };
        keying.number = asks::number();
        let number = keying.number;
        let (id, new, account) = (keying.id.clone(), keying.new, keying.account.clone());
        let entry = keying.entry_with(key.as_deref());
        let (home, asked) = (self.home.clone(), id.clone());
        let done = cx.background_spawn(async move {
            if new {
                // What a waiting session is set up with is what Glut starts with.
                change::add(&home, &asked, entry, key.as_deref(), first).map(|_| ())
            } else {
                let key = key.unwrap_or_default();
                key::keep(&home, &asked, &account, &key).map(|_| ())
            }
        });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            this.update(cx, |view, cx| {
                let asked = match &mut view.supplying {
                    Some(Supplying::Key(keying)) if keying.number == number => Some(keying),
                    _ => None,
                };
                match (asked, done) {
                    (Some(_), Ok(())) => view.has_provider_now(id, cx),
                    (Some(keying), Err(reason)) => {
                        keying.checked = Checked::Wrong(text::clean(&reason));
                    }
                    // The dialog was closed meanwhile: it is kept, but nothing goes on by it.
                    (None, Ok(())) => {
                        view.tell_settings(&id, Ok(None), cx);
                        view.renews(&id, cx);
                        view.list_providers(cx);
                    }
                    (None, Err(reason)) => view.refuse(&id, reason, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Provider `id` can be used: on to its model, where it has none.
    fn has_provider_now(&mut self, id: String, cx: &mut Context<Self>) {
        let chosen = Providers::load(&self.home).is_ok_and(|list| {
            list.providers
                .get(&id)
                .is_some_and(|entry| entry.model.is_some())
        });
        self.tell_settings(&id, Ok(None), cx);
        self.renews(&id, cx);
        if chosen {
            self.supplying = None;
            self.keys_back(cx);
            return self.begin_with(&id, cx);
        }
        self.list_providers(cx);
        self.choose_model_for(Target::Provider(id), cx);
    }

    /// `/login [id]`, the settings' "sign in": prepared at once, the browser opened on the owner's word alone.
    pub(super) fn sign_in(&mut self, id: String, cx: &mut Context<Self>) {
        self.in_window(cx, move |view, window, cx| {
            let field = cx.new(|cx| InputState::new(window, cx).placeholder("http://localhost:…"));
            let _typed = cx.observe(&field, |_, _, cx| cx.notify());
            let (reports, mut came) = mpsc::unbounded_channel();
            let task = {
                let _inside = view.runtime.enter();
                Some(login::sign_in(&view.home, id.clone(), reports))
            };
            let _carry = cx.spawn(async move |this, cx| {
                while let Some(report) = came.recv().await {
                    let Report::Mcp(step) = report else { continue };
                    if this.update(cx, |view, cx| view.signing(step, cx)).is_err() {
                        return;
                    }
                }
                this.update(cx, |view, cx| view.signed(cx)).ok();
            });
            let signing = SigningIn {
                name: named(&view.home, &id),
                id,
                whose: Whose::Provider,
                signing: Signing::Preparing,
                tokens: None,
                welcome: None,
                paste: None,
                field,
                _typed,
                task,
                _carry,
            };
            view.supply(Supplying::SignIn(signing), cx);
        });
    }

    /// The sign-in goes on.
    pub(super) fn signing(&mut self, step: mcp::Step, cx: &mut Context<Self>) {
        let Some(Supplying::SignIn(sign_in)) = &mut self.supplying else {
            return;
        };
        match step {
            mcp::Step::Open { address } => {
                sign_in.signing = Signing::At {
                    address,
                    opened: false,
                };
                // Its key is another one now.
                self.dialog.restart();
            }
            mcp::Step::Waiting {
                address,
                paste,
                tokens,
                ..
            } => {
                sign_in.paste = Some(paste);
                sign_in.tokens = tokens;
                // Glut would open no browser where it runs, over SSH: the owner does, by the address.
                if sign_in.signing == Signing::Preparing {
                    sign_in.signing = Signing::At {
                        address,
                        opened: false,
                    };
                    self.dialog.restart();
                }
            }
            mcp::Step::Ended { .. } => {
                sign_in.paste = None;
                if let Whose::Server { joins } = &mut sign_in.whose {
                    *joins = true;
                }
            }
            step if sign_in.whose != Whose::Provider => self.server_signing(step, cx),
            mcp::Step::Note(words, Tone::Fault) => sign_in.signing = Signing::Failed(words),
            mcp::Step::Note(words, Tone::Fine) => sign_in.signing = Signing::Done(words),
            // Before it is done, the notes say what the dialog does itself.
            mcp::Step::Note(words, _) if matches!(sign_in.signing, Signing::Done(_)) => {
                sign_in.welcome = Some(words);
            }
            _ => {}
        }
        cx.notify();
    }

    /// The sign-in ended, one way or the other.
    pub(super) fn signed(&mut self, cx: &mut Context<Self>) {
        let Some(Supplying::SignIn(sign_in)) = &mut self.supplying else {
            return;
        };
        if sign_in.whose != Whose::Provider {
            Self::server_signed(sign_in);
            self.dialog.restart();
            return cx.notify();
        }
        match &sign_in.signing {
            // What it means is read first.
            Signing::Done(_) if sign_in.welcome.is_some() => self.dialog.restart(),
            Signing::Done(_) => self.after_sign_in(cx),
            Signing::Failed(_) => self.dialog.restart(),
            // It ended without a word.
            Signing::Preparing | Signing::At { .. } => {
                sign_in.signing = Signing::Failed(t().sign_in_ended.to_owned());
            }
        }
        cx.notify();
    }

    fn after_sign_in(&mut self, cx: &mut Context<Self>) {
        let Some(Supplying::SignIn(sign_in)) = &self.supplying else {
            return;
        };
        if sign_in.whose != Whose::Provider {
            let said = match &sign_in.signing {
                Signing::Done(said) => Some(said.clone()),
                _ => None,
            };
            return self.after_server(said, cx);
        }
        let id = sign_in.id.clone();
        if matches!(self.stage, Stage::Lacking { .. })
            && let Err(reason) = change::make_default(&self.home, &id)
        {
            self.say(text::clean(&reason), Tone::Fault);
        }
        self.has_provider_now(id, cx);
    }

    /// Opens the browser on the sign-in's page: only ever the owner's press.
    fn open_sign_in(&mut self, cx: &mut Context<Self>) {
        if let Some(Supplying::SignIn(sign_in)) = &mut self.supplying
            && let Signing::At { address, opened } = &mut sign_in.signing
        {
            *opened = true;
            cx.open_url(address);
            // Where the browser's last page is pasted, if it comes to that.
            self.supply_keys = Some(sign_in.field.focus_handle(cx));
            cx.notify();
        }
    }

    /// The address the browser ended on, pasted back.
    fn paste_sign_in(&mut self, cx: &mut Context<Self>) {
        if let Some(Supplying::SignIn(sign_in)) = &mut self.supplying {
            let pasted = sign_in.field.read(cx).value().trim().to_owned();
            if !pasted.is_empty()
                && let Some(paste) = sign_in.paste.take()
            {
                paste.send(pasted).ok();
            }
            cx.notify();
        }
    }

    fn sign_out(&mut self, id: String, cx: &mut Context<Self>) {
        self.drop_supply(cx);
        let (reports, mut came) = mpsc::unbounded_channel();
        {
            let _inside = self.runtime.enter();
            login::sign_out(&self.home, id.clone(), reports);
        }
        cx.spawn(async move |this, cx| {
            let mut last = None;
            while let Some(report) = came.recv().await {
                if let Report::Mcp(mcp::Step::Note(words, tone)) = report {
                    last = Some((words, tone));
                }
            }
            this.update(cx, |view, cx| {
                if let Some((words, tone)) = last {
                    if view.page != PageKind::Settings {
                        view.say(text::clean(&words), tone);
                    }
                    // Under its row it is found again, wherever the owner is now.
                    let said = match tone {
                        Tone::Fault => Said::Wrong(text::clean(&words)),
                        Tone::Heed => Said::Heed(text::clean(&words)),
                        _ => Said::Well(text::clean(&words)),
                    };
                    view.settings
                        .update(cx, |settings, cx| settings.say(&id, Some(said), cx));
                }
                view.list_providers(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn remove_provider(&mut self, id: &str, cx: &mut Context<Self>) {
        self.drop_supply(cx);
        let (home, gone) = (self.home.clone(), id.to_owned());
        let done = cx.background_spawn(async move { change::remove(&home, &gone).map(|_| ()) });
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            let done = done.await;
            this.update(cx, |view, cx| {
                view.tell_settings(&id, done.map(|()| None), cx);
                view.list_providers(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Sends the provider one word, and says under its row what came back: a tiny call, but one that may cost.
    fn try_provider(&mut self, id: String, cx: &mut Context<Self>) {
        self.settings
            .update(cx, |settings, cx| settings.say(&id, Some(Said::Trying), cx));
        let (home, asked) = (self.home.clone(), id.clone());
        let tried = self
            .runtime
            .spawn(async move { change::try_out(&home, Some(&asked), None).await });
        cx.spawn(async move |this, cx| {
            let tried = tried.await.map_err(|err| err.to_string()).flatten();
            this.update(cx, |view, cx| {
                let came = tried.map(|answered| {
                    let took = glut::lang::decimal(answered.took.as_secs_f64(), 1);
                    let model = text::clean(&answered.model);
                    let said = t().provider_answers;
                    Some(fill(said, &[("model", &model), ("seconds", &took)]))
                });
                view.tell_settings(&id, came, cx);
            })
            .ok();
        })
        .detach();
    }

    /// `/model`, the pill, the settings: every model there is, to pick by typing.
    pub(super) fn choose_model_for(&mut self, target: Target, cx: &mut Context<Self>) {
        let chosen = match &target {
            Target::Part(part) => self.part_runs(*part),
            _ => None,
        };
        let at_hand = match (&target, self.live()) {
            (Target::Session | Target::Arena | Target::Part(_), Some(live)) => {
                let engine = live.engine.clone();
                let own = (engine.provider.clone(), engine.model_name().to_owned());
                let others = models::at_hand(&self.home, &engine)
                    .into_iter()
                    .flat_map(|(id, names)| names.into_iter().map(move |name| (id.clone(), name)))
                    .filter(|model| *model != own)
                    .collect::<Vec<_>>();
                let others = others
                    .into_iter()
                    .filter(|model| Some(model) != chosen.as_ref());
                let chosen = chosen.iter().filter(|chosen| **chosen != own).cloned();
                chosen.chain([own.clone()]).chain(others).collect()
            }
            (Target::Session, None) => return,
            (Target::Arena | Target::Part(_), None) => Vec::new(),
            (Target::Plan, _) => {
                let form = self.plans.form();
                let engine = form.and_then(|form| form.fields.engine.clone());
                engine.into_iter().collect()
            }
            (Target::Provider(id), _) => {
                let model = Providers::load(&self.home)
                    .ok()
                    .and_then(|list| list.providers.get(id)?.model.clone());
                model.map(|model| (id.clone(), model)).into_iter().collect()
            }
        };
        self.in_window(cx, move |view, window, cx| {
            let field = cx.new(|cx| InputState::new(window, cx));
            let choosing = Choosing::new(target, field, at_hand);
            let hint = choosing.hint();
            choosing
                .field
                .update(cx, |field, cx| field.set_placeholder(hint, window, cx));
            view.supply(Supplying::Models(Box::new(choosing)), cx);
            view.list_models(true, cx);
        });
    }

    /// Reads the lists kept of the models; with `ask`, those that are missing are asked for — and the one provider's
    /// the choice is about, for it may have new ones.
    fn list_models(&mut self, ask: bool, cx: &mut Context<Self>) {
        let Some(Supplying::Models(choosing)) = &mut self.supplying else {
            return;
        };
        let (number, target) = (choosing.number, choosing.target.clone());
        choosing.asks();
        let (home, of) = (self.home.clone(), target.clone());
        let read = cx.background_spawn(async move {
            match &of {
                Target::Provider(id) => models::offers(&home, Some(id)),
                _ => models::offers(&home, None),
            }
        });
        cx.spawn(async move |this, cx| {
            let (offers, missing) = read.await;
            this.update(cx, |view, cx| {
                let Some(Supplying::Models(choosing)) = &mut view.supplying else {
                    return;
                };
                if choosing.number != number {
                    return;
                }
                choosing.came();
                choosing.know(offers);
                if ask {
                    let wanted = match &target {
                        Target::Provider(id) => vec![id.clone()],
                        _ => missing,
                    };
                    for id in wanted {
                        view.fetch_models(id, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Asks provider `id` for its models; the list shown is read anew once they came.
    fn fetch_models(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(Supplying::Models(choosing)) = &mut self.supplying else {
            return;
        };
        choosing.asks();
        let number = choosing.number;
        let home = self.home.clone();
        let asked = self
            .runtime
            .spawn(async move { providers::models(&home, &id).await.map(|_| ()) });
        cx.spawn(async move |this, cx| {
            let came = asked.await.map_err(|err| err.to_string()).flatten();
            this.update(cx, |view, cx| {
                let Some(Supplying::Models(choosing)) = &mut view.supplying else {
                    return;
                };
                if choosing.number != number {
                    return;
                }
                choosing.came();
                match came {
                    Ok(()) => view.list_models(false, cx),
                    Err(reason) => choosing.failed = Some(text::clean(&reason)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The owner takes `model`; `held`: something waits for the pick.
    fn take_model(&mut self, target: Target, model: Model, held: bool, cx: &mut Context<Self>) {
        match target {
            Target::Session => {
                let Some(live) = self.live() else { return };
                if held {
                    live.hold = Hold::Pick;
                }
                let effort = live.engine.endpoint.effort;
                self.switch(Some(model.provider), Some(model.model), effort, cx);
            }
            Target::Plan => self.take_plan_model((model.provider, model.model), cx),
            Target::Arena => self.take_contender((model.provider, model.model), cx),
            Target::Part(part) => self.take_part_model(part, (model.provider, model.model), cx),
            Target::Provider(id) => {
                let done = change::keep_model(&self.home, &id, &model.model);
                let fine = done.is_ok();
                // The session that is open keeps its own.
                let first = Providers::load(&self.home)
                    .is_ok_and(|list| list.pick(None).is_ok_and(|(first, _)| first == id));
                let name = named(&self.home, &id);
                let says = self.live().is_some().then(|| {
                    let model = text::clean(&model.model);
                    // What a new session begins with is the default provider's.
                    let said = if first {
                        t().model_for_new
                    } else {
                        t().model_for_one
                    };
                    fill(said, &[("model", &model), ("name", &name)])
                });
                self.tell_settings(&id, done.map(|()| says), cx);
                if fine {
                    self.begin_with(&id, cx);
                }
            }
        }
        cx.notify();
    }

    /// A key while something of the providers is being done; `Some`: whether it was taken here.
    pub(super) fn key_of_supply(
        &mut self,
        key: &Keystroke,
        anew: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<bool> {
        let finds = match self.supplying.as_mut()? {
            Supplying::Models(choosing) if key.modifiers == Modifiers::control() => {
                match key.key.as_str() {
                    "s" => choosing.sort_next(),
                    "f" => choosing.free_alone(),
                    _ => return Some(false),
                }
                let hint = choosing.hint();
                choosing
                    .field
                    .update(cx, |field, cx| field.set_placeholder(hint, window, cx));
                cx.notify();
                return Some(true);
            }
            Supplying::Models(_) | Supplying::Catalog(_) => true,
            _ => false,
        };
        if finds {
            // The Enter that opened it, held down, takes no row.
            return Some(key.key == "enter" && !anew);
        }
        match key.key.as_str() {
            // Wherever the keys are: a field that just went took them with it.
            "escape" if !key.modifiers.modified() => {
                self.drop_supply(cx);
                return Some(true);
            }
            "tab" => {
                self.dialog_tabbed = true;
                self.dialog.restart();
                cx.notify();
            }
            "enter" if !key.modifiers.modified() => {
                if self.dialog_tabbed && !self.types_supply(window, cx) {
                    // A key of the dialog has it.
                    return Some(false);
                }
                if anew && self.dialog.settled() && window.is_window_active() {
                    self.take_supply(cx);
                } else {
                    self.dialog.restart();
                    cx.notify();
                }
                return Some(true);
            }
            _ => {}
        }
        Some(false)
    }

    /// The fields of the dialog of what is being done, the first of them where the owner begins.
    fn supply_fields(&self) -> Vec<&Entity<InputState>> {
        match &self.supplying {
            Some(Supplying::Endpoint(own)) if own.of.is_some() => vec![&own.address],
            Some(Supplying::Endpoint(own)) => vec![&own.name, &own.address],
            Some(Supplying::Server(naming)) if naming.of.is_some() => vec![&naming.what],
            Some(Supplying::Server(naming)) => vec![&naming.name, &naming.what],
            Some(Supplying::Secret(secret)) => vec![&secret.field],
            Some(Supplying::Plugin(Handling::Source(sourcing))) => vec![&sourcing.field],
            Some(Supplying::Key(keying)) => keying.field.iter().collect(),
            Some(Supplying::SignIn(SigningIn {
                signing: Signing::At { opened: true, .. },
                field,
                ..
            })) => vec![field],
            _ => Vec::new(),
        }
    }

    /// Whether the keys are in one of them.
    fn types_supply(&self, window: &Window, cx: &App) -> bool {
        let fields = self.supply_fields();
        let mut fields = fields.into_iter();
        fields.any(|field| field.focus_handle(cx).is_focused(window))
    }

    /// Gives the keys to the field the owner begins in: a dialog that opens takes them itself once it is drawn, so this
    /// comes after that.
    pub(super) fn supply_takes_keys(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(keys) = self.supply_keys.take() {
            window.defer(cx, move |window, cx| {
                window.defer(cx, move |window, cx| keys.focus(window, cx));
            });
        }
    }

    /// Enter: the dialog's orange key.
    fn take_supply(&mut self, cx: &mut Context<Self>) {
        if self.unread {
            return self.read_further(cx);
        }
        match &self.supplying {
            Some(Supplying::Endpoint(_)) => self.take_endpoint(cx),
            Some(Supplying::Key(_)) => self.check_key(cx),
            Some(Supplying::SignIn(sign_in)) => match &sign_in.signing {
                Signing::Preparing => {}
                Signing::At { .. } if !sign_in.field.read(cx).value().trim().is_empty() => {
                    self.paste_sign_in(cx);
                }
                Signing::At { .. } => self.open_sign_in(cx),
                Signing::Done(_) => self.after_sign_in(cx),
                Signing::Failed(_) if sign_in.whose == Whose::Provider => {
                    self.sign_in(sign_in.id.clone(), cx);
                }
                Signing::Failed(_) => self.sign_in_to_server(sign_in.id.clone(), cx),
            },
            Some(Supplying::Server(_)) => self.take_server(cx),
            Some(Supplying::Secret(_)) => self.take_secret(cx),
            Some(Supplying::Allow(_)) => self.take_allowed(cx),
            Some(Supplying::Team) => self.begin_team(cx),
            Some(Supplying::Plugin(_)) => self.take_plugin(cx),
            Some(Supplying::RemoveServer(name)) => self.remove_server(name.clone(), cx),
            Some(Supplying::SignOutOfServer(name)) => self.sign_out_of_server(name.clone(), cx),
            Some(Supplying::Remove { id, .. }) => {
                let id = id.clone();
                self.remove_provider(&id, cx);
            }
            Some(Supplying::SignOut { id, .. }) => self.sign_out(id.clone(), cx),
            Some(Supplying::Models(_) | Supplying::Catalog(_)) | None => {}
        }
    }

    /// The waiting session begins on provider `id`, which Glut starts with from now on.
    fn start_on(&mut self, id: &str, cx: &mut Context<Self>) {
        match change::make_default(&self.home, id) {
            Ok(()) => self.begin_with(id, cx),
            Err(reason) => self.stage_says(reason, cx),
        }
    }

    /// Why nothing goes on, where the waiting session stood.
    fn stage_says(&mut self, reason: String, cx: &mut Context<Self>) {
        let wanted = match std::mem::replace(&mut self.stage, Stage::Closed) {
            Stage::Lacking { wanted, .. } => Some(Box::new(wanted)),
            other => {
                self.stage = other;
                return;
            }
        };
        self.stage = Stage::Failed { reason, wanted };
        cx.notify();
    }

    /// The session that could not be made is tried once more.
    pub(super) fn start_again(&mut self, cx: &mut Context<Self>) {
        if let Stage::Failed { wanted, .. } = &mut self.stage
            && let Some(wanted) = wanted.take()
        {
            self.start(*wanted, cx);
        }
    }
}

/// The provider and the model a session that is wanted starts on: the one the owner just set up, or the one the kept
/// session ended on, where that is still the owner's.
pub(super) fn begins_on(
    wanted: &Wanted,
    home: &std::path::Path,
) -> (Option<String>, Option<String>) {
    let there = Providers::load(home).unwrap_or_default().providers;
    if let Some(on) = wanted.on.as_ref().filter(|on| there.contains_key(*on)) {
        return (Some(on.clone()), None);
    }
    let kept = wanted.kept.as_ref();
    kept.filter(|kept| there.contains_key(&kept.provider))
        .map(|kept| (kept.provider.clone(), kept.model.clone()))
        .unzip()
}

/// The provider `id` as the owner reads it.
fn named(home: &std::path::Path, id: &str) -> String {
    let kind = Providers::load(home)
        .ok()
        .and_then(|list| list.providers.get(id).map(|entry| entry.kind.clone()));
    providers::name_of(id, kind.as_deref().unwrap_or(id))
}
