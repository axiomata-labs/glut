//! The owner's plugins from the window: listed in the settings, fetched, installed once the owner read what one asks
//! for, switched, set back, removed, and each one's own page. Every change is `glut::cli::plugin`'s, the same for the
//! shell and the terminal's tab. The window has plugins of its own, opened beside the sessions': one that runs keeps
//! those it began with, the next one sees the change. Whatever asks a plugin or its publisher runs on a thread of its
//! own; what a dialog holds meanwhile is [`crate::supply`]'s.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use glut::cli::plugin;
use glut::lang::Lang;
use glut::plugins::Source;
use glut_app::plugins::{self, Offer, Plugins, one_line, ui};
use glut_app::{text, tr};
use gpui_kit::component::input::InputState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use schimmer::parts::{
    Badge, BadgeTone, Dialog, FormField, Key, Notice, NoticeTone, TextField, grown,
};
use schimmer::shell::Palette;

use super::{GlutWindow, PageKind, came};
use crate::diagram::Diagrams;
use crate::settings::{Around, AskedPlugin, Said, right_said};
use crate::supply::{Handling, Sourcing, Supplying};
use crate::texts::{fill, t};

/// The most lines of a plugin's log its view shows.
const LOG_LINES: usize = 20;
/// Between the lines of what an offer asks for, px at 100 %.
const LINE_GAP: f32 = 6.;

/// The owner's plugins, opened once something is done with them.
#[derive(Clone, Default)]
pub(super) struct Shelf {
    plugins: Arc<Mutex<Option<Arc<Plugins>>>>,
    /// How often one was fetched: what came of an earlier one is not what the owner waits for.
    fetched: u64,
}

impl Shelf {
    /// The plugins below `root`: opened the first time, which another thread that comes meanwhile waits for.
    fn opened(&self, root: &Path) -> Result<Arc<Plugins>, String> {
        let mut plugins = self.plugins.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(plugins) = &*plugins {
            return Ok(Arc::clone(plugins));
        }
        Ok(Arc::clone(plugins.insert(plugins::open(root.to_owned())?)))
    }

    /// The plugins are told that the owner reads `lang` now.
    pub(super) fn speak(&self, lang: Lang) {
        // One that opens this moment does so in some language: the next page is in the new one.
        if let Ok(plugins) = self.plugins.try_lock()
            && let Some(plugins) = &*plugins
        {
            plugins.set_language(lang.code());
        }
    }
}

impl GlutWindow {
    /// Does `work` with the plugins on a thread of its own, `then` goes on in the window with what it came to.
    fn beside_plugins<T: Send + 'static>(
        &self,
        cx: &mut Context<Self>,
        work: impl FnOnce(&Plugins, &Path) -> Result<T, String> + Send + 'static,
        then: impl FnOnce(&mut Self, Result<T, String>, &mut Context<Self>) + 'static,
    ) {
        let (shelf, root) = (self.shelf.clone(), plugins::root(&self.home));
        let (send, waits) = tokio::sync::oneshot::channel();
        plugins::beside(
            move || work(&*shelf.opened(&root)?, &root),
            move |done| drop(send.send(done.flatten())),
        );
        cx.spawn(async move |this, cx| {
            if let Some(done) = came(waits, cx).await {
                this.update(cx, |view, cx| then(view, done, cx)).ok();
            }
        })
        .detach();
    }

    /// Reads the plugins anew, for the settings.
    pub(super) fn list_plugins(&mut self, cx: &mut Context<Self>) {
        // Nothing is opened, nor its folder made, for whoever has none.
        if !plugins::root(&self.home).is_dir() {
            return self.know_plugins(Ok(Vec::new()), cx);
        }
        self.beside_plugins(
            cx,
            |plugins, root| Ok(plugins::list(plugins, root)),
            Self::know_plugins,
        );
    }

    fn know_plugins(&mut self, list: Result<Vec<plugins::Shown>, String>, cx: &mut Context<Self>) {
        if let Some(diagrams) = Diagrams::of(cx) {
            diagrams.plugins_changed();
        }
        let root = plugins::root(&self.home);
        let broken = list.iter().flat_map(|list| plugins::unread(list, &root));
        let broken = broken.map(|id| (root.join(&id), id)).collect();
        self.settings
            .update(cx, |settings, cx| settings.know_plugins(list, broken, cx));
    }

    /// `/plugins`: the plugins in the settings; `add` and where from begins to install one.
    pub(super) fn plugins(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let (verb, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let source = match verb {
            "" => None,
            "add" => Some(rest.trim().to_owned()),
            _ => return Err(tr!(plugins_usage).to_owned()),
        };
        self.settings
            .update(cx, |settings, cx| settings.show_plugins(cx));
        self.turn_to(PageKind::Settings, cx);
        self.list_plugins(cx);
        if let Some(source) = source {
            self.source_plugin(source, cx);
        }
        Ok(())
    }

    /// What the owner chose in the settings.
    pub(super) fn asked_of_plugin(&mut self, asked: AskedPlugin, cx: &mut Context<Self>) {
        match asked {
            AskedPlugin::Plugins => self.list_plugins(cx),
            AskedPlugin::Add => self.source_plugin(String::new(), cx),
            AskedPlugin::Open(id) => self.open_plugin(&id, cx),
            AskedPlugin::Again => {
                let opened = self.settings.read(cx).opened_plugin().map(str::to_owned);
                if let Some(id) = opened {
                    self.open_plugin(&id, cx);
                }
            }
            AskedPlugin::Switch(id, on) => self.plugin_does(&id, cx, {
                let id = id.clone();
                move |plugins, _| plugin::switch(plugins, &id, on)
            }),
            AskedPlugin::Right(id, right, on) => self.plugin_does(&id, cx, {
                let id = id.clone();
                move |plugins, _| plugin::set_right(plugins, &id, &right, on)
            }),
            AskedPlugin::Auto(id, on) => self.plugin_does(&id, cx, {
                let id = id.clone();
                move |plugins, _| plugin::auto(plugins, &id, on)
            }),
            AskedPlugin::TakeBack(id, rule) => self.plugin_does(&id, cx, {
                let id = id.clone();
                move |_, root| plugin::take_back_allowance(root, &id, &rule)
            }),
            AskedPlugin::Update(id) => self.look_for_update(id, cx),
            AskedPlugin::Back(id) => {
                let shown = self.settings.read(cx).plugin_listed(&id);
                if let Some(shown) = shown
                    && let Some(version) = &shown.installed.state.previous
                {
                    let handling = Handling::Back {
                        id,
                        name: one_line(&shown.installed.manifest.name),
                        version: version.to_string(),
                    };
                    self.supply(Supplying::Plugin(handling), cx);
                }
            }
            AskedPlugin::Remove(id) => {
                if let Some(shown) = self.settings.read(cx).plugin_listed(&id) {
                    let name = one_line(&shown.installed.manifest.name);
                    let handling = Handling::Remove { id, name };
                    self.supply(Supplying::Plugin(handling), cx);
                }
            }
            AskedPlugin::Acted(action) => self.plugin_acts(action, cx),
        }
    }

    /// Opens plugin `id` in the settings, and asks it for its page.
    fn open_plugin(&mut self, id: &str, cx: &mut Context<Self>) {
        let asked = self
            .settings
            .update(cx, |settings, cx| settings.open_plugin(id, cx));
        let Some(asked) = asked else { return };
        let id = id.to_owned();
        let reads = move |plugins: &Plugins, _: &Path| {
            let page = plugins::page(plugins, &id, None);
            let around = Around {
                tools: plugins::tools(plugins, &id),
                log: plugins::log_of(&id, LOG_LINES),
            };
            Ok((page, around))
        };
        self.beside_plugins(cx, reads, move |view, done, cx| match done {
            Ok((page, around)) => view.plugin_answers(asked, page, Some(around), cx),
            Err(reason) => view.plugin_answers(asked, Err(reason), None, cx),
        });
    }

    /// The owner did something on the opened plugin's page: it hears of it, and says how the page is now.
    fn plugin_acts(&mut self, action: ui::Action, cx: &mut Context<Self>) {
        let heard = self
            .settings
            .update(cx, |settings, cx| settings.plugin_hears(action, cx));
        let Some((id, asked, event)) = heard else {
            return;
        };
        let hears = move |plugins: &Plugins, _: &Path| plugins::page(plugins, &id, Some(&event));
        self.beside_plugins(cx, hears, move |view, page, cx| {
            view.plugin_answers(asked, page, None, cx);
        });
    }

    fn plugin_answers(
        &mut self,
        asked: u64,
        page: Result<ui::Page, String>,
        around: Option<Around>,
        cx: &mut Context<Self>,
    ) {
        self.in_window(cx, move |view, window, cx| {
            view.settings.update(cx, |settings, cx| {
                settings.plugin_answers(asked, page, around, window, cx);
            });
        });
    }

    fn tell_plugin(&mut self, id: &str, said: Option<Said>, cx: &mut Context<Self>) {
        self.settings
            .update(cx, |settings, cx| settings.say_of_plugin(id, said, cx));
    }

    /// Something is being done to plugin `id`, or no longer.
    fn plugin_is_busy(&mut self, id: &str, busy: bool, cx: &mut Context<Self>) {
        self.settings
            .update(cx, |settings, cx| settings.plugin_is_busy(id, busy, cx));
    }

    /// Changes plugin `id` beside the window, and says under it what came of that.
    fn plugin_does(
        &mut self,
        id: &str,
        cx: &mut Context<Self>,
        work: impl FnOnce(&Plugins, &Path) -> Result<String, String> + Send + 'static,
    ) {
        self.plugin_is_busy(id, true, cx);
        let id = id.to_owned();
        self.beside_plugins(cx, work, move |view, done, cx| {
            view.plugin_did(&id, done, cx);
        });
    }

    /// It is done, or why not: said, and the plugins read again — the opened one's page too, which may be another now.
    /// Only then is the plugin no longer busy: until it is read, what is shown of it is what it was.
    fn plugin_did(&mut self, id: &str, done: Result<String, String>, cx: &mut Context<Self>) {
        let said = match done {
            Ok(said) => Said::Well(text::clean(&said)),
            Err(reason) => Said::Wrong(text::sentence(&text::clean(&reason))),
        };
        self.tell_plugin(id, Some(said), cx);
        let id = id.to_owned();
        self.beside_plugins(
            cx,
            |plugins, root| Ok(plugins::list(plugins, root)),
            move |view, list, cx| {
                view.know_plugins(list, cx);
                view.plugin_is_busy(&id, false, cx);
                if view.settings.read(cx).opened_plugin() == Some(&id) {
                    view.open_plugin(&id, cx);
                }
            },
        );
    }

    /// Looks where plugin `id` came from for a newer release: one that asks for nothing more is installed at once, for
    /// that is what the owner pressed; any other is shown first.
    fn look_for_update(&mut self, id: String, cx: &mut Context<Self>) {
        self.plugin_is_busy(&id, true, cx);
        self.tell_plugin(&id, Some(Said::Trying), cx);
        let looked = id.clone();
        let looks = move |plugins: &Plugins, root: &Path| {
            let offer = plugins.check(&looked).map_err(plugin::in_words)?;
            match offer {
                None => {
                    let installed = plugins.installed(&looked).map_err(plugin::in_words)?;
                    let version = installed.state.current;
                    Ok(Looked::Said(plugin::up_to_date(&looked, &version)))
                }
                Some(offer) if plugin::needs_yes(&offer) => Ok(Looked::Asks(Box::new(offer))),
                Some(offer) => plugin::update_now(plugins, root, offer, false).map(Looked::Said),
            }
        };
        self.beside_plugins(cx, looks, move |view, looked, cx| {
            let done = match looked {
                Ok(Looked::Said(said)) => Ok(said),
                Err(reason) => Err(reason),
                Ok(Looked::Asks(offer)) => {
                    view.plugin_is_busy(&id, false, cx);
                    // Asked only where the owner looks at the plugins and does nothing else: a dialog never comes
                    // between them and what they write, nor swaps what stands there already.
                    let watched = view.page == PageKind::Settings
                        && view.settings.read(cx).shows_plugins()
                        && !view.behind_dialog(cx);
                    if !watched {
                        let why = plugin::why_yes(&offer).to_owned();
                        view.tell_plugin(&id, Some(Said::Heed(why)), cx);
                        let name = one_line(&offer.manifest.name);
                        let says = fill(t().plugin_update_waits, &[("name", &name)]);
                        let shows = move |view: &mut Self, cx: &mut Context<Self>| {
                            if !view.behind_dialog(cx) {
                                view.plugins("", cx).ok();
                                view.open_plugin(&id, cx);
                            }
                        };
                        view.tell_passing(says, t().plugin_update_look, shows, cx);
                        return view.list_plugins(cx);
                    }
                    view.tell_plugin(&id, None, cx);
                    let handling = Handling::Offer {
                        offer,
                        update: true,
                    };
                    view.supply(Supplying::Plugin(handling), cx);
                    return view.list_plugins(cx);
                }
            };
            view.plugin_did(&id, done, cx);
        });
    }

    /// Asks where a new plugin comes from; with a `source` it is fetched at once.
    fn source_plugin(&mut self, source: String, cx: &mut Context<Self>) {
        self.in_window(cx, move |view, window, cx| {
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("owner/repo")
                    .default_value(source.clone())
            });
            let _typed = cx.observe(&field, |view: &mut Self, _, cx| {
                if let Some(sourcing) = view.sourcing() {
                    sourcing.typed(cx);
                    cx.notify();
                }
            });
            let sourcing = Sourcing {
                field,
                fetching: None,
                wrong: None,
                read: String::new(),
                _typed,
            };
            let handling = Handling::Source(sourcing);
            view.supply(Supplying::Plugin(handling), cx);
            if !source.is_empty() {
                view.fetch_plugin(cx);
            }
        });
    }

    /// The dialog that asks where a plugin comes from, where it stands.
    fn sourcing(&mut self) -> Option<&mut Sourcing> {
        match &mut self.supplying {
            Some(Supplying::Plugin(Handling::Source(sourcing))) => Some(sourcing),
            _ => None,
        }
    }

    /// Fetches what the owner named and checks it; nothing is installed before they read what it is.
    fn fetch_plugin(&mut self, cx: &mut Context<Self>) {
        self.shelf.fetched += 1;
        let number = self.shelf.fetched;
        let Some(sourcing) = self.sourcing().filter(|one| one.fetching.is_none()) else {
            return;
        };
        let source = sourcing.written(cx);
        sourcing.read.clone_from(&source);
        if Source::parse(&source).is_err() {
            sourcing.wrong = Some(t().plugin_source_wrong.to_owned());
            return cx.notify();
        }
        (sourcing.wrong, sourcing.fetching) = (None, Some(number));
        cx.notify();
        let fetches =
            move |plugins: &Plugins, _: &Path| plugins.fetch(&source).map_err(plugin::in_words);
        self.beside_plugins(cx, fetches, move |view, offer, cx| {
            // Called off, or another one was written meanwhile: nobody asked for this one any more.
            let waits = |sourcing: &&mut Sourcing| sourcing.fetching == Some(number);
            let Some(sourcing) = view.sourcing().filter(waits) else {
                return;
            };
            sourcing.fetching = None;
            match offer {
                Ok(offer) => {
                    let handling = Handling::Offer {
                        offer: Box::new(offer),
                        update: false,
                    };
                    view.supply(Supplying::Plugin(handling), cx);
                }
                Err(reason) => sourcing.wrong = Some(text::sentence(&text::clean(&reason))),
            }
            cx.notify();
        });
    }

    /// The owner's yes to what the dialog asks about a plugin.
    pub(super) fn take_plugin(&mut self, cx: &mut Context<Self>) {
        if self.sourcing().is_some() {
            return self.fetch_plugin(cx);
        }
        let handling = match self.supplying.take() {
            Some(Supplying::Plugin(handling)) => handling,
            other => {
                self.supplying = other;
                return;
            }
        };
        self.keys_back(cx);
        cx.notify();
        match handling {
            Handling::Source(_) => {}
            Handling::Offer { offer, update } => self.install_plugin(*offer, update, cx),
            Handling::Back { id, .. } => self.plugin_does(&id, cx, {
                let id = id.clone();
                move |plugins, root| plugin::back(plugins, root, &id)
            }),
            Handling::Remove { id, .. } => self.plugin_does(&id, cx, {
                let id = id.clone();
                move |plugins, _| plugin::remove_now(plugins, &id)
            }),
        }
    }

    /// Installs what the owner read and said yes to: this very one. A new one is shown opened then.
    fn install_plugin(&mut self, offer: Offer, update: bool, cx: &mut Context<Self>) {
        let id = offer.manifest.id.clone();
        self.plugin_is_busy(&id, true, cx);
        self.tell_plugin(&id, Some(Said::Trying), cx);
        let installs = move |plugins: &Plugins, root: &Path| {
            let said = if update {
                plugin::update_now(plugins, root, offer, true)?
            } else {
                plugin::install_now(plugins, root, offer)?
            };
            Ok((said, plugins::list(plugins, root)))
        };
        self.beside_plugins(cx, installs, move |view, done, cx| {
            view.plugin_is_busy(&id, false, cx);
            match done {
                Ok((said, list)) => {
                    view.tell_plugin(&id, Some(Said::Well(text::clean(&said))), cx);
                    view.know_plugins(Ok(list), cx);
                    view.open_plugin(&id, cx);
                }
                Err(reason) => view.plugin_did(&id, Err(reason), cx),
            }
        });
    }

    /// The dialog of what is asked about a plugin.
    pub(super) fn plugin_dialog(&self, handling: &Handling, cx: &mut Context<Self>) -> Dialog {
        let texts = t();
        let (id, title, body) = match handling {
            Handling::Source(sourcing) => (
                "plugin-source",
                texts.plugin_add_title.to_owned(),
                Self::source_body(sourcing, cx),
            ),
            Handling::Offer { offer, update } => {
                let title = if *update {
                    texts.plugin_update_title
                } else {
                    texts.plugin_install_title
                };
                let name = one_line(&offer.manifest.name);
                (
                    "plugin-offer",
                    fill(title, &[("name", &name)]),
                    Self::offer_body(offer, *update, cx),
                )
            }
            Handling::Back { name, version, .. } => (
                "plugin-goes-back",
                fill(
                    texts.plugin_back_title,
                    &[("name", name), ("version", version)],
                ),
                texts.plugin_back_about.into_any_element(),
            ),
            Handling::Remove { name, .. } => (
                "plugin-goes",
                fill(texts.provider_remove_title, &[("name", name)]),
                texts.plugin_remove_about.into_any_element(),
            ),
        };
        let install = |label, cx: &mut Context<Self>| {
            self.yes_once_read("plugin-take", label, cx, |view, cx| view.take_plugin(cx))
        };
        let cancel = Key::new("plugin-cancel", texts.cancel)
            .on_click(cx.listener(|view, _, _, cx| view.drop_supply(cx)));
        let yes = |label, cx: &mut Context<Self>| {
            Key::new("plugin-take", label)
                .on_click(Self::on_yes(cx, |view, cx| view.take_plugin(cx)))
        };
        let take = match handling {
            Handling::Source(sourcing) => yes(texts.go_on, cx)
                .primary()
                .disabled(sourcing.fetching.is_some()),
            Handling::Offer { update: true, .. } => install(texts.plugin_update, cx),
            Handling::Offer { .. } => install(texts.plugin_install, cx),
            Handling::Back { .. } => yes(texts.plugin_back_take, cx).primary(),
            Handling::Remove { .. } => yes(texts.plugin_remove, cx).grave(),
        };
        Dialog::new(id, title).body(body).key(cancel).key(take)
    }

    fn source_body(sourcing: &Sourcing, cx: &App) -> AnyElement {
        let texts = t();
        let field = TextField::new(&sourcing.field)
            .name(texts.plugin_source)
            .invalid(sourcing.wrong.is_some());
        let mut field = FormField::new(texts.plugin_source, field);
        // Read once, it gives its room to what is wrong.
        if sourcing.wrong.is_none() {
            field = field.help(texts.plugin_source_help);
        }
        let wrong = sourcing.wrong.clone();
        let wrong = wrong.map(|wrong| Notice::new("plugin-wrong", NoticeTone::Danger, wrong));
        let fetches = sourcing.fetching.map(|_| {
            div()
                .text_color(Palette::of(cx).card_quiet)
                .child(texts.plugin_fetches)
        });
        v_flex()
            .w_full()
            .gap(grown(LINE_GAP * 2.))
            .child(field)
            .children(wrong)
            .children(fetches)
            .into_any_element()
    }

    /// What the plugin is and everything it asks for, by the words `glut plugin` has for it — of an update also why it
    /// is asked about.
    fn offer_body(offer: &Offer, update: bool, cx: &mut Context<Self>) -> AnyElement {
        let palette = Palette::of(cx);
        let said = plugin::offered(offer);
        let why = update.then(|| {
            let why = plugin::why_yes(offer).to_owned();
            Notice::new("plugin-why", NoticeTone::Warning, why)
        });
        let line = |words: String| div().w_full().child(words);
        let quiet = |words: String| line(words).text_color(palette.card_quiet);
        let rights = said.rights.iter().map(|(right, new)| {
            let (name, means) = right_said(right);
            let new = new.then(|| Badge::new(t().plugin_right_new).tone(BadgeTone::Warn));
            v_flex()
                .w_full()
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap(grown(LINE_GAP))
                        .child(div().font_weight(FontWeight::MEDIUM).child(name))
                        .children(new),
                )
                .when(!means.is_empty(), |right| right.child(quiet(means)))
        });
        v_flex()
            .w_full()
            .gap(grown(LINE_GAP))
            .text_color(palette.ink)
            .children(why)
            .children(said.is.into_iter().map(line))
            .children(said.about.map(quiet))
            .child(line(said.asks.to_owned()).pt(grown(LINE_GAP)))
            .children(rights)
            .children(said.more.into_iter().map(line))
            .child(Self::end_mark(cx))
            .into_any_element()
    }
}

/// What a look for an update came to.
enum Looked {
    /// It asks for more, or comes from a folder: the owner reads it first.
    Asks(Box<Offer>),
    Said(String),
}
