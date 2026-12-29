//! The section of the owner's plugins: a row for each, and one opened — what it is, its own page, what it may do, what
//! it was allowed for good, its tools and its log. What is chosen here the window does ([`AskedPlugin`]), through the
//! same functions as `glut plugin` and the terminal's tab. A plugin's words are a stranger's: they are cleaned, and its
//! page stands in a frame that says whose it is.

mod page;

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use glut::cli::plugin;
use glut::plugins::documents::{PICTURES, kind_read};
use glut::plugins::{COMMAND, DRAW, FILES, TOOL};
use glut_app::plugins::{self, Shown, one_line, ui};
use glut_app::{text, tr};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use schimmer::parts::{
    Badge, BadgeTone, Card, Disclosure, Divider, Key, Notice, NoticeTone, SettingRow, Switch, grown,
};

use super::{Said, Section, SettingsPage};
use crate::texts::{fill, t};
use crate::window::mono_of;

/// The right to a folder of its own, which every app's plugins may ask for.
const STORAGE: &str = "storage";
/// Between a right's name and what it means, as `glut plugin` writes it.
const DASH: &str = " — ";

/// What the owner wants done with their plugins; the first word is a plugin's id.
#[derive(Debug, Clone)]
pub enum AskedPlugin {
    /// The plugins came in sight: they are read anew.
    Plugins,
    Add,
    Open(String),
    Switch(String, bool),
    Right(String, String, bool),
    Auto(String, bool),
    /// A newer release is looked for, and installed where it asks for nothing more.
    Update(String),
    Back(String),
    Remove(String),
    /// A lasting allowance goes.
    TakeBack(String, String),
    /// Its page is asked for once more.
    Again,
    /// The owner did something on the opened one's page.
    Acted(ui::Action),
}

impl EventEmitter<AskedPlugin> for SettingsPage {}

/// The plugins, once read, what came of what was done to one, and the one that is opened.
#[derive(Default)]
pub(super) struct Shelf {
    list: Option<Result<Vec<Shown>, String>>,
    /// The folders of those that are there and cannot be read, each with its id.
    broken: Vec<(PathBuf, String)>,
    /// By the plugin's id; `""` for what is said of one that is not there.
    said: BTreeMap<String, Said>,
    /// Those something is being done to: another press waits for it.
    busy: HashSet<String>,
    opened: Option<Opened>,
    /// How often a page was asked for: an answer to an earlier question is none any more.
    asked: u64,
}

/// The plugin whose own view is shown.
struct Opened {
    id: String,
    /// The number of the last question to its page.
    asked: u64,
    /// The answer to it has not come yet.
    waits: bool,
    page: Option<page::Drawn>,
    /// Why its page could not be shown, or did not take what was done on it.
    fault: Option<String>,
    around: Around,
    shows_tools: bool,
    shows_log: bool,
}

/// What is read of a plugin with its page: the tools it offers the model, and its latest lines in the log.
#[derive(Debug, Clone, Default)]
pub struct Around {
    pub tools: Vec<String>,
    pub log: Vec<String>,
}

impl SettingsPage {
    /// The plugins as they were read, and the folders of those that could not be. One opened that is gone closes.
    pub fn know_plugins(
        &mut self,
        list: Result<Vec<Shown>, String>,
        broken: Vec<(PathBuf, String)>,
        cx: &mut Context<Self>,
    ) {
        (self.shelf.list, self.shelf.broken) = (Some(list), broken);
        let gone = |opened: &Opened| self.plugin(&opened.id).is_none();
        if self.shelf.opened.as_ref().is_some_and(gone) {
            self.shelf.opened = None;
        }
        cx.notify();
    }

    /// What came of something done to plugin `id`; `None` takes it away.
    pub fn say_of_plugin(&mut self, id: &str, said: Option<Said>, cx: &mut Context<Self>) {
        match said {
            Some(said) => self.shelf.said.insert(id.to_owned(), said),
            None => self.shelf.said.remove(id),
        };
        cx.notify();
    }

    /// Whether something is being done to plugin `id`: until it is over nothing else is.
    pub fn plugin_is_busy(&mut self, id: &str, busy: bool, cx: &mut Context<Self>) {
        if busy {
            self.shelf.busy.insert(id.to_owned());
        } else {
            self.shelf.busy.remove(id);
        }
        cx.notify();
    }

    /// Shows the list of the plugins.
    /// Whether the plugins are what the settings show.
    pub fn shows_plugins(&self) -> bool {
        self.section == Section::Plugins
    }

    pub fn show_plugins(&mut self, cx: &mut Context<Self>) {
        self.section = Section::Plugins;
        self.shelf.opened = None;
        cx.notify();
    }

    /// Opens plugin `id`, or shows its page anew where it is open. The number of the question its page answers; none
    /// where it is not there, or switched off: such a one answers nothing.
    pub fn open_plugin(&mut self, id: &str, cx: &mut Context<Self>) -> Option<u64> {
        let on = self.plugin(id)?.installed.state.enabled;
        self.section = Section::Plugins;
        self.shelf.asked += 1;
        let asked = self.shelf.asked;
        if self.shelf.opened.as_ref().is_none_or(|open| open.id != id) {
            self.shelf.opened = Some(Opened {
                id: id.to_owned(),
                asked,
                waits: on,
                page: None,
                fault: None,
                around: Around::default(),
                shows_tools: false,
                shows_log: false,
            });
        }
        let opened = self.shelf.opened.as_mut()?;
        (opened.asked, opened.waits) = (asked, on);
        if !on {
            (opened.page, opened.fault) = (None, None);
            opened.around = Around::default();
        }
        cx.notify();
        on.then_some(asked)
    }

    /// The plugin that is opened.
    pub fn opened_plugin(&self) -> Option<&str> {
        self.shelf.opened.as_ref().map(|opened| opened.id.as_str())
    }

    /// What the owner did on the opened plugin's page, as the plugin hears it, with the number of the question; none
    /// while it has not answered the last one.
    pub fn plugin_hears(
        &mut self,
        action: ui::Action,
        cx: &mut Context<Self>,
    ) -> Option<(String, u64, ui::Event)> {
        let opened = self.shelf.opened.as_mut().filter(|open| !open.waits)?;
        let fields = opened.page.as_mut()?.told(cx);
        self.shelf.asked += 1;
        (opened.asked, opened.waits) = (self.shelf.asked, true);
        cx.notify();
        Some((
            opened.id.clone(),
            opened.asked,
            ui::Event { action, fields },
        ))
    }

    /// The answer to question `asked`: the page as it is now, or why there is none. What stood there stays then.
    pub fn plugin_answers(
        &mut self,
        asked: u64,
        answer: Result<ui::Page, String>,
        around: Option<Around>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let opened = self.shelf.opened.as_mut();
        let Some(opened) = opened.filter(|opened| opened.asked == asked) else {
            return;
        };
        opened.waits = false;
        opened.around = around.unwrap_or_else(|| std::mem::take(&mut opened.around));
        match answer {
            Ok(next) => {
                let stood = opened.page.take();
                opened.page = Some(page::Drawn::of(next, stood, window, cx));
                opened.fault = None;
            }
            Err(reason) => opened.fault = Some(reason),
        }
        cx.notify();
    }

    fn plugin(&self, id: &str) -> Option<&Shown> {
        let mut listed = self.shelf.list.iter().flatten().flatten();
        listed.find(|shown| shown.installed.manifest.id == id)
    }

    /// The plugin as it is listed.
    pub fn plugin_listed(&self, id: &str) -> Option<Shown> {
        self.plugin(id).cloned()
    }

    #[cfg(test)]
    pub fn said_of_plugin(&self, id: &str) -> Option<Said> {
        self.shelf.said.get(id).cloned()
    }

    /// Whether nothing is being done to a plugin and no page is waited for.
    #[cfg(test)]
    pub fn plugins_rest(&self) -> bool {
        let waits = self.shelf.opened.as_ref().is_some_and(|open| open.waits);
        self.shelf.list.is_some() && self.shelf.busy.is_empty() && !waits
    }

    /// Field `id` of the opened plugin's page.
    #[cfg(test)]
    pub fn plugin_field(&self, id: &str) -> Option<Entity<component::input::InputState>> {
        self.shelf.opened.as_ref()?.page.as_ref()?.field_of(id)
    }

    /// The texts of the opened plugin's page, or why there is none.
    #[cfg(test)]
    pub fn plugin_page(&self) -> Option<Result<Vec<String>, String>> {
        let opened = self.shelf.opened.as_ref()?;
        match &opened.fault {
            Some(reason) => Some(Err(reason.clone())),
            None => opened.page.as_ref().map(|page| Ok(page.words())),
        }
    }

    pub(super) fn plugin_cards(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let opened = self.shelf.opened.as_ref();
        if let Some(opened) = opened
            && let Some(shown) = self.plugin(&opened.id)
        {
            return self.opened_cards(shown, opened, cx);
        }
        vec![self.plugin_list(cx).into_any_element()]
    }

    fn plugin_list(&self, cx: &mut Context<Self>) -> Card {
        let texts = t();
        let mut card = Card::new().title(Section::Plugins.name());
        let list = match &self.shelf.list {
            // It takes a moment: nothing is said that would only flash up.
            None => return card,
            Some(Err(reason)) => {
                let said = Notice::new("plugins-unread", NoticeTone::Danger, texts.plugins_unread)
                    .text(text::clean(reason));
                return card.child(said);
            }
            Some(Ok(list)) => list,
        };
        for (id, said) in &self.shelf.said {
            if self.plugin(id).is_none() {
                card = card.child(self.plugin_said(id, said, cx));
            }
        }
        for (path, id) in &self.shelf.broken {
            let path = text::revealed(&path.display().to_string());
            let says = fill(texts.plugin_unread, &[("id", id), ("path", &path)]);
            let id = SharedString::from(format!("plugin-unread-{id}"));
            card = card.child(Notice::new(id, NoticeTone::Warning, says));
        }
        for shown in list {
            card = card.child(self.plugin_row(shown, cx)).child(Divider::new());
        }
        let add = Key::new("plugin-add", texts.plugin_add)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(AskedPlugin::Add)));
        let (title, about) = if list.is_empty() {
            (texts.plugins_none, texts.plugins_about)
        } else {
            (texts.plugin_more, texts.plugin_add_about)
        };
        card.child(SettingRow::new(title).detail(about).control(add))
    }

    fn plugin_row(&self, shown: &Shown, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let texts = t();
        let id = &shown.installed.manifest.id;
        let name = one_line(&shown.installed.manifest.name);
        let state = &shown.installed.state;
        let newer = state.available.is_some();
        let open = id.clone();
        let opens = Key::new(
            SharedString::from(format!("plugin-open-{id}")),
            texts.plugin_open,
        )
        .small()
        .tooltip(fill(texts.plugin_open_named, &[("name", &name)]))
        .on_click(cx.listener(move |_, _, _, cx| cx.emit(AskedPlugin::Open(open.clone()))));
        let row = SettingRow::new(name).detail(about(shown)).control(
            h_flex()
                .items_center()
                .gap(grown(8.))
                .children(newer.then(|| Badge::new(texts.plugin_newer_mark).tone(BadgeTone::Quiet)))
                .child(self.plugin_switch(shown, cx))
                .child(opens),
        );
        let said = self.shelf.said.get(id);
        v_flex()
            .w_full()
            .gap(grown(8.))
            .child(row)
            .children(said.map(|said| self.plugin_said(id, said, cx)))
    }

    /// Whether it is switched on.
    fn plugin_switch(&self, shown: &Shown, cx: &mut Context<Self>) -> Switch {
        let id = shown.installed.manifest.id.clone();
        let name = one_line(&shown.installed.manifest.name);
        let named = fill(t().plugin_on_named, &[("name", &name)]);
        Switch::new(SharedString::from(format!("plugin-on-{id}")), named)
            .on(shown.installed.state.enabled)
            .disabled(self.shelf.busy.contains(&id))
            .on_click(cx.listener(move |_, on: &bool, _, cx| {
                cx.emit(AskedPlugin::Switch(id.clone(), *on));
            }))
    }

    /// What came of what was done to plugin `id`, to be closed once it is read.
    fn plugin_said(&self, id: &str, said: &Said, cx: &mut Context<Self>) -> Notice {
        let at = SharedString::from(format!("plugin-said-{id}"));
        let (tone, words) = match said {
            Said::Trying => return Notice::new(at, NoticeTone::Info, t().plugin_works),
            Said::Well(words) => (NoticeTone::Success, words),
            Said::Heed(words) => (NoticeTone::Warning, words),
            Said::Wrong(words) => (NoticeTone::Danger, words),
        };
        let id = id.to_owned();
        let close =
            cx.listener(move |page, _: &ClickEvent, _, cx| page.say_of_plugin(&id, None, cx));
        Notice::new(at, tone, words.clone()).closable(t().close, close)
    }

    /// One plugin's own view: first what it is and its page, then what it may and what it did.
    fn opened_cards(
        &self,
        shown: &Shown,
        opened: &Opened,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let texts = t();
        let back = Key::new("plugins-all", texts.plugins_all)
            .icon(IconName::ChevronLeft)
            .quiet()
            .small()
            .on_click(cx.listener(|page, _, _, cx| page.show_plugins(cx)));
        let id = shown.installed.manifest.id.clone();
        let remove = Key::new("plugin-remove", texts.plugin_remove)
            .grave()
            .small()
            .disabled(self.shelf.busy.contains(&id))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(AskedPlugin::Remove(id.clone()))));
        let removes = Card::new().child(
            SettingRow::new(texts.plugin_remove_row)
                .detail(texts.plugin_remove_about)
                .control(remove),
        );
        let cards = [
            Some(self.plugin_facts(shown, cx)),
            self.plugin_own(shown, opened, cx),
            Some(self.plugin_rights(shown, cx)),
            self.plugin_allowed(shown, cx),
            Self::plugin_around(opened, cx),
            Some(removes),
        ];
        let cards = cards.into_iter().flatten().map(Card::into_any_element);
        std::iter::once(div().child(back).into_any_element())
            .chain(cards)
            .collect()
    }

    /// What it is, whether it is on, its version and how it gets a newer one.
    fn plugin_facts(&self, shown: &Shown, cx: &mut Context<Self>) -> Card {
        let texts = t();
        let state = &shown.installed.state;
        let id = shown.installed.manifest.id.clone();
        let busy = self.shelf.busy.contains(&id);
        let (looks, waits) = match &state.available {
            Some(version) => (
                texts.plugin_update,
                Some(fill(texts.plugin_newer, &[("version", version)])),
            ),
            None => (texts.plugin_look, None),
        };
        let update = {
            let id = id.clone();
            Key::new("plugin-update", looks)
                .small()
                .disabled(busy)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(AskedPlugin::Update(id.clone()))))
        };
        let back = state.previous.as_ref().map(|version| {
            let id = id.clone();
            Key::new(
                "plugin-back",
                fill(texts.plugin_back, &[("version", version)]),
            )
            .quiet()
            .small()
            .disabled(busy)
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(AskedPlugin::Back(id.clone()))))
        });
        let keys = h_flex()
            .flex_wrap()
            .gap(grown(8.))
            .children(back)
            .child(update);
        let version = fill(texts.plugin_version, &[("version", &state.current)]);
        let mut version = SettingRow::new(version).control(keys);
        if let Some(waits) = waits {
            version = version.detail(waits);
        }
        let folder = plugins::from_folder(&shown.installed);
        let auto = Switch::new("plugin-auto", texts.plugin_auto)
            .on(state.auto_update)
            // Taken back it may always be.
            .disabled(busy || (folder && !state.auto_update))
            .on_click(cx.listener(move |_, on: &bool, _, cx| {
                cx.emit(AskedPlugin::Auto(id.clone(), *on));
            }));
        let auto_about = if folder {
            texts.plugin_auto_folder
        } else {
            texts.plugin_auto_about
        };
        let said = self.shelf.said.get(&shown.installed.manifest.id);
        let said = said.map(|said| self.plugin_said(&shown.installed.manifest.id, said, cx));
        let card = Card::new()
            .title(one_line(&shown.installed.manifest.name))
            .child(
                SettingRow::new(texts.plugin_on)
                    .detail(origin(shown))
                    .control(self.plugin_switch(shown, cx)),
            )
            .child(Divider::new())
            .child(version)
            .child(Divider::new())
            .child(
                SettingRow::new(texts.plugin_auto)
                    .detail(auto_about)
                    .control(auto),
            );
        match said {
            Some(said) => card.child(said),
            None => card,
        }
    }

    /// Its own page, in a frame that says whose words these are.
    fn plugin_own(&self, shown: &Shown, opened: &Opened, cx: &mut Context<Self>) -> Option<Card> {
        let texts = t();
        let drawn = opened.page.as_ref().filter(|page| !page.is_empty());
        if drawn.is_none() && opened.fault.is_none() {
            return None;
        }
        let name = one_line(&shown.installed.manifest.name);
        let whose = fill(texts.plugin_page_about, &[("name", &name)]);
        let mut card = Card::new()
            .title(tr!(plugins_page))
            .child(page::quiet(whose, cx));
        if let Some(reason) = &opened.fault {
            let again = cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(AskedPlugin::Again));
            card = card.child(
                Notice::new(
                    "plugin-fault",
                    NoticeTone::Danger,
                    text::sentence(&tr!(plugins_page_fault, reason = text::clean(reason))),
                )
                .action(texts.again, again),
            );
        }
        Some(match drawn {
            Some(page) => card.child(page.shows(opened.waits, self.control_width(cx), cx)),
            None => card,
        })
    }

    /// What it asks for, each a switch.
    fn plugin_rights(&self, shown: &Shown, cx: &mut Context<Self>) -> Card {
        let texts = t();
        let manifest = &shown.installed.manifest;
        let busy = self.shelf.busy.contains(&manifest.id);
        let mut card = Card::new().title(texts.plugin_rights);
        if manifest.rights.is_empty() {
            return card.child(page::quiet(tr!(plugins_no_rights).to_owned(), cx));
        }
        for (at, right) in manifest.rights.iter().enumerate() {
            let (name, means) = right_said(right);
            let (id, asked) = (manifest.id.clone(), right.clone());
            let held = Switch::new(
                SharedString::from(format!("plugin-right-{at}")),
                name.clone(),
            )
            .on(shown.installed.state.granted.contains(right))
            .disabled(busy)
            .on_click(cx.listener(move |_, on: &bool, _, cx| {
                cx.emit(AskedPlugin::Right(id.clone(), asked.clone(), *on));
            }));
            if at > 0 {
                card = card.child(Divider::new());
            }
            card = card.child(SettingRow::new(name).detail(means).control(held));
        }
        card
    }

    /// What it may for good because the owner said so on a card, each to be taken back.
    fn plugin_allowed(&self, shown: &Shown, cx: &mut Context<Self>) -> Option<Card> {
        let id = &shown.installed.manifest.id;
        let busy = self.shelf.busy.contains(id);
        let mut allowed = shown.allowed.iter().enumerate().peekable();
        allowed.peek()?;
        let mut card = Card::new().title(tr!(plugins_allowed));
        for (at, rule) in allowed {
            let (id, taken) = (id.clone(), rule.clone());
            let take_back = Key::new(
                SharedString::from(format!("plugin-allowed-{at}")),
                t().plugin_take_back,
            )
            .small()
            .disabled(busy)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(AskedPlugin::TakeBack(id.clone(), taken.clone()));
            }));
            card = card.child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(grown(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(mono_of(cx))
                            .text_xs()
                            .child(text::revealed(rule)),
                    )
                    .child(take_back),
            );
        }
        Some(card)
    }

    /// Its tools and its log, folded: for whoever wants to know.
    fn plugin_around(opened: &Opened, cx: &mut Context<Self>) -> Option<Card> {
        let Around { tools, log } = &opened.around;
        if tools.is_empty() && log.is_empty() {
            return None;
        }
        let lines = |lines: &[String], cx: &App| {
            let lines = lines.iter().map(|line| {
                let line = text::clean(line.trim_start().trim_start_matches("· "));
                div().w_full().child(line)
            });
            v_flex()
                .w_full()
                .gap(grown(4.))
                .font_family(mono_of(cx))
                .text_xs()
                .children(lines)
        };
        let mut card = Card::new();
        if !tools.is_empty() {
            card = card.child(
                Disclosure::new("plugin-tools", tr!(plugins_tools), lines(tools, cx))
                    .open(opened.shows_tools)
                    .on_toggle(cx.listener(|page, open: &bool, _, cx| {
                        if let Some(opened) = &mut page.shelf.opened {
                            opened.shows_tools = *open;
                        }
                        cx.notify();
                    })),
            );
        }
        if !log.is_empty() {
            card = card.child(
                Disclosure::new("plugin-log", tr!(plugins_log), lines(log, cx))
                    .open(opened.shows_log)
                    .on_toggle(cx.listener(|page, open: &bool, _, cx| {
                        if let Some(opened) = &mut page.shelf.opened {
                            opened.shows_log = *open;
                        }
                        cx.notify();
                    })),
            );
        }
        Some(card)
    }
}

/// The lines under a plugin's name in the list: its version and who publishes it, then what it does.
fn about(shown: &Shown) -> String {
    format!("{} · {}", shown.installed.state.current, origin(shown))
}

/// Who publishes it, and on the next line what it does.
fn origin(shown: &Shown) -> String {
    let publisher = plugin::shown_publisher(&shown.installed.state.source);
    let publisher = tr!(plugins_from, publisher = publisher);
    let manifest = &shown.installed.manifest;
    let does = one_line(manifest.description_in(glut::lang::current().code()));
    if does.trim().is_empty() {
        publisher
    } else {
        format!("{publisher}\n{does}")
    }
}

/// A right's name in the owner's words, and what it means.
pub fn right_said(right: &str) -> (String, String) {
    let texts = t();
    let line = plugin::right_line(right);
    let means = line
        .split_once(DASH)
        .map_or(line.as_str(), |(_, means)| means);
    let name = match right {
        TOOL => texts.plugin_right_tool,
        COMMAND => texts.plugin_right_command,
        FILES => texts.plugin_right_files,
        DRAW => texts.plugin_right_draw,
        STORAGE => texts.plugin_right_storage,
        PICTURES => texts.plugin_right_pictures,
        other => match kind_read(other) {
            Some(kind) => {
                let name = fill(texts.plugin_right_read, &[("kind", &kind.to_uppercase())]);
                return (name, text::sentence(means));
            }
            // One Glut knows no words for.
            None => return (line.clone(), String::new()),
        },
    };
    (name.to_owned(), text::sentence(means))
}

#[cfg(test)]
mod tests {
    use super::{COMMAND, DRAW, FILES, PICTURES, STORAGE, TOOL, right_said};

    #[test]
    fn a_right_has_a_name_and_a_meaning_in_every_language() {
        for lang in glut::lang::Lang::ALL {
            glut::lang::set_for_thread(Some(lang));
            for right in [TOOL, COMMAND, FILES, DRAW, STORAGE, "read-pdf", PICTURES] {
                let (name, means) = right_said(right);
                assert!(!name.is_empty() && !means.is_empty(), "{lang:?} {right}");
                assert!(!means.starts_with(right), "{lang:?}: {means}");
            }
        }
        glut::lang::set_for_thread(None);
        assert_eq!(right_said("teleport").0, "teleport");
    }
}
