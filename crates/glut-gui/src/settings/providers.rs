//! The section of the owner's providers: a row for each — the model it starts with, where its key comes from — with a
//! menu of what can be done to it. What is chosen here the window does ([`Asked`]).

use glut::lang::Lang;
use glut_app::providers::{Key as Holds, Listed};
use glut_app::text;
use glut_app::warm::CacheMode;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use schimmer::parts::{
    Badge, Card, Divider, DropdownKey, Key, MenuItem, Notice, NoticeTone, Picker, SettingRow,
    Switch, grown,
};

use super::{Section, SettingsPage};
use crate::supply::goes_to;
use crate::texts::{fill, t};

/// What the owner wants done; the id is a provider's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// The providers came in sight: they are read anew.
    Providers,
    Add,
    Model(String),
    Default(String),
    Key(String),
    /// Another address for this endpoint of the owner's own.
    Address(String),
    SignIn(String),
    SignOut(String),
    Test(String),
    Remove(String),
    /// Glut speaks another language.
    Speak(Lang),
    /// How a resting session's cache is kept.
    Cache(CacheMode),
    /// Whether a long conversation is summarised once its cache ran out.
    CacheCompacts(bool),
}

impl EventEmitter<Asked> for SettingsPage {}

/// How a resting session's cache is kept, by name, and what that comes to.
pub fn cache_said(mode: CacheMode) -> (&'static str, &'static str) {
    let texts = t();
    match mode {
        CacheMode::Ping => (texts.cache_ping, texts.cache_ping_about),
        CacheMode::Hour => (texts.cache_hour, texts.cache_hour_about),
        CacheMode::Off => (texts.cache_off, texts.cache_off_about),
    }
}

/// What stands under a provider's row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// It is being tried out.
    Trying,
    Well(String),
    /// It is done, but something of it is to be known.
    Heed(String),
    Wrong(String),
}

impl SettingsPage {
    /// The owner's providers as they were read.
    pub fn know(&mut self, list: Result<Vec<Listed>, String>, cx: &mut Context<Self>) {
        self.providers = Some(list);
        cx.notify();
    }

    /// What came of something done to provider `id`; `None` takes it away.
    #[cfg(test)]
    pub fn said_of(&self, id: &str) -> Option<&str> {
        match self.said.get(id)? {
            Said::Well(words) | Said::Heed(words) | Said::Wrong(words) => Some(words),
            Said::Trying => None,
        }
    }

    pub fn say(&mut self, id: &str, said: Option<Said>, cx: &mut Context<Self>) {
        match said {
            Some(said) => self.said.insert(id.to_owned(), said),
            None => self.said.remove(id),
        };
        cx.notify();
    }

    pub fn know_cache(&mut self, mode: CacheMode, compacts: bool, cx: &mut Context<Self>) {
        (self.cache, self.cache_compacts) = (mode, compacts);
        cx.notify();
    }

    /// How a resting session's cache is kept.
    fn cache_card(&self, cx: &mut Context<Self>) -> Card {
        let texts = t();
        let page = cx.entity().downgrade();
        let names = CacheMode::ALL.map(|mode| cache_said(mode).0);
        let modes = Picker::new("settings-cache", texts.cache_title, names)
            .width(self.control_width(cx))
            .chosen(CacheMode::ALL.iter().position(|mode| *mode == self.cache))
            .on_pick(move |at, _, cx| {
                if let Some(mode) = CacheMode::ALL.get(at).copied() {
                    page.update(cx, |_, cx| cx.emit(Asked::Cache(mode))).ok();
                }
            });
        let about = format!("{}\n{}", texts.cache_about, cache_said(self.cache).1);
        let compacts = Switch::new("settings-cache-compact", texts.cache_compact)
            .on(self.cache_compacts)
            .on_click(cx.listener(|_, on: &bool, _, cx| cx.emit(Asked::CacheCompacts(*on))));
        let modes = SettingRow::new(texts.cache_title)
            .detail(about)
            .control(modes);
        let compacts = SettingRow::new(texts.cache_compact)
            .detail(texts.cache_compact_about)
            .control(compacts);
        Card::new().child(modes).child(compacts)
    }

    pub fn show_providers(&mut self, cx: &mut Context<Self>) {
        self.section = Section::Providers;
        cx.notify();
    }

    pub(super) fn provider_cards(&self, cx: &mut Context<Self>) -> Vec<Card> {
        let texts = t();
        let add = Key::new("provider-add", texts.provider_add)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Asked::Add)));
        let card = Card::new().title(Section::Providers.name());
        let list = match &self.providers {
            // It takes a moment: nothing is said that would only flash up.
            None => return vec![card],
            Some(Err(reason)) => {
                let said = fill(texts.providers_unread, &[("reason", &text::clean(reason))]);
                return vec![card.child(Notice::new("providers-unread", NoticeTone::Danger, said))];
            }
            Some(Ok(list)) => list,
        };
        let mut card = card;
        if !list.is_empty() && !list.iter().any(|provider| provider.default) {
            card = card.child(Notice::new(
                "providers-no-default",
                NoticeTone::Warning,
                texts.providers_no_default,
            ));
        }
        for provider in list {
            card = card
                .child(self.provider_row(provider, cx))
                .child(Divider::new());
        }
        let (title, about) = if list.is_empty() {
            (texts.setup_title, texts.setup_about)
        } else {
            (texts.provider_more, texts.provider_add_about)
        };
        let mut cards = vec![card.child(SettingRow::new(title).detail(about).control(add))];
        if !list.is_empty() {
            cards.push(self.cache_card(cx));
        }
        cards
    }

    fn provider_row(&self, provider: &Listed, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let texts = t();
        let (menu, does): (Vec<MenuItem>, Vec<Asked>) = choices(provider).into_iter().unzip();
        let page = cx.entity().downgrade();
        let menu = DropdownKey::new(
            SharedString::from(format!("provider-{}", provider.id)),
            "",
            menu,
        )
        .icon(IconName::Ellipsis)
        .bare()
        .wordless(fill(texts.provider_menu, &[("name", &provider.name)]))
        .quiet()
        .small()
        .on_take(move |at, _, cx| {
            if let Some(asked) = does.get(at).cloned() {
                page.update(cx, |_, cx| cx.emit(asked)).ok();
            }
        });
        let badge = provider.default.then(|| Badge::new(texts.provider_default));
        let row = SettingRow::new(provider.name.clone())
            .detail(about(provider))
            .control(
                h_flex()
                    .items_center()
                    .gap(grown(8.))
                    .children(badge)
                    .child(menu),
            );
        let said = self.said.get(&provider.id).map(|said| {
            let (tone, words) = match said {
                Said::Trying => (NoticeTone::Info, texts.provider_trying.to_owned()),
                Said::Well(words) => (NoticeTone::Success, words.clone()),
                Said::Heed(words) => (NoticeTone::Warning, words.clone()),
                Said::Wrong(words) => (NoticeTone::Danger, words.clone()),
            };
            let id = provider.id.clone();
            let close = cx.listener(move |page, _: &ClickEvent, _, cx| page.say(&id, None, cx));
            let notice = Notice::new(
                SharedString::from(format!("said-{}", provider.id)),
                tone,
                words,
            );
            if *said == Said::Trying {
                notice
            } else {
                notice.closable(texts.close, close)
            }
        });
        v_flex().w_full().gap(grown(8.)).child(row).children(said)
    }
}

/// The line under a provider's name: its model, and where its key comes from.
fn about(provider: &Listed) -> String {
    let texts = t();
    let model = provider
        .model
        .as_deref()
        .map_or_else(|| texts.provider_no_model.to_owned(), text::clean);
    let key = match &provider.key {
        Holds::Env(name) => fill(texts.key_from_env, &[("name", name)]),
        Holds::Kept => texts.key_kept.to_owned(),
        Holds::SignedIn(Some(who)) => fill(texts.signed_in_as, &[("who", &text::clean(who))]),
        Holds::SignedIn(None) => texts.signed_in.to_owned(),
        Holds::NotNeeded => texts.key_not_needed.to_owned(),
        Holds::Missing => texts.key_missing.to_owned(),
        Holds::SignedOut => texts.signed_out.to_owned(),
        Holds::Unreadable(why) => fill(texts.key_unreadable, &[("reason", &text::clean(why))]),
    };
    if provider.own {
        return format!("{model} · {} · {key}", goes_to(&provider.root));
    }
    format!("{model} · {key}")
}

/// What can be done to `provider`, as its menu names it.
fn choices(provider: &Listed) -> Vec<(MenuItem, Asked)> {
    let texts = t();
    let id = || provider.id.clone();
    let serves = provider.key.serves();
    let mut items = vec![(
        MenuItem::new(texts.model_choose).disabled(!serves),
        Asked::Model(id()),
    )];
    if !provider.default {
        items.push((
            MenuItem::new(texts.provider_make_default),
            Asked::Default(id()),
        ));
    }
    match &provider.key {
        Holds::SignedIn(_) => {
            items.push((MenuItem::new(texts.sign_out), Asked::SignOut(id())));
        }
        _ if provider.signs_in => {
            items.push((MenuItem::new(texts.sign_in), Asked::SignIn(id())));
        }
        // Its server may ask for one by now.
        Holds::NotNeeded if provider.own => {
            items.push((MenuItem::new(texts.key_give), Asked::Key(id())));
        }
        Holds::NotNeeded => {}
        held => {
            let label = if *held == Holds::Missing {
                texts.key_give
            } else {
                texts.key_change
            };
            // A variable's is changed where it is set.
            let item = MenuItem::new(label).disabled(matches!(held, Holds::Env(_)));
            items.push((item, Asked::Key(id())));
            if provider.key_by_sign_in && !matches!(held, Holds::Env(_)) {
                items.push((MenuItem::new(texts.key_by_sign_in), Asked::SignIn(id())));
            }
        }
    }
    if provider.own {
        items.push((MenuItem::new(texts.endpoint_change), Asked::Address(id())));
    }
    items.push((
        MenuItem::new(texts.provider_test).disabled(!serves || provider.model.is_none()),
        Asked::Test(id()),
    ));
    items.push((
        MenuItem::new(texts.provider_remove).grave().divided(),
        Asked::Remove(id()),
    ));
    items
}

#[cfg(test)]
mod tests {
    use glut_app::providers::{Key as Holds, Listed};

    use super::{Asked, about, choices};

    fn listed(key: Holds, model: Option<&str>) -> Listed {
        Listed {
            id: "one".into(),
            own: false,
            name: "One".into(),
            root: "https://one.example/v1".into(),
            model: model.map(str::to_owned),
            default: false,
            key,
            signs_in: false,
            key_by_sign_in: false,
            plan: false,
        }
    }

    fn asked(provider: &Listed) -> Vec<Asked> {
        choices(provider)
            .into_iter()
            .map(|(_, asked)| asked)
            .collect()
    }

    #[test]
    fn a_menu_offers_what_the_provider_takes() {
        let id = || "one".to_owned();
        let kept = listed(Holds::Kept, Some("m"));
        assert_eq!(
            asked(&kept),
            [
                Asked::Model(id()),
                Asked::Default(id()),
                Asked::Key(id()),
                Asked::Test(id()),
                Asked::Remove(id()),
            ]
        );
        let mut plan = listed(Holds::SignedIn(Some("me@example.org".into())), None);
        (plan.signs_in, plan.default) = (true, true);
        assert_eq!(
            asked(&plan),
            [
                Asked::Model(id()),
                Asked::SignOut(id()),
                Asked::Test(id()),
                Asked::Remove(id()),
            ]
        );
        plan.key = Holds::SignedOut;
        assert!(asked(&plan).contains(&Asked::SignIn(id())));
        assert!(!asked(&listed(Holds::NotNeeded, None)).contains(&Asked::Key(id())));
        // Never the key, only where it is.
        assert!(about(&listed(Holds::Env("ONE_KEY".into()), None)).contains("ONE_KEY"));
    }
}
