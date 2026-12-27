//! The Settings page in two panels, as IDEs have it and as Lohe does: the sections on a shelf of their own at the
//! left, the chosen section's settings on cards at the right: the window's theme and glass, and the typefaces and sizes
//! of the interface and of what is read, kept by the window itself ([`crate::look`]), Glut's language, the owner's
//! providers ([`providers`]), MCP servers ([`servers`]) and plugins ([`plugins`]), what Glut keeps on the disk
//! ([`storage`]), how a message is written ([`writing`]), and Glut itself ([`about`]).

mod about;
mod keys;
mod plugins;
mod providers;
mod servers;
mod storage;
mod writing;

use std::collections::BTreeMap;

use glut::lang::Lang;
use glut_app::providers::Listed;
use glut_app::warm::CacheMode;
use gpui_kit::assets::IconName;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use schimmer::font;
use schimmer::parts::{
    Card, Choice, Divider, FontPicker, Key, Markdown, Notice, NoticeTone, Picker, ScrollArea,
    SettingRow, Shelf, ShelfRow, Switch, grown,
};
use schimmer::shell::{MASKED_GLASS, Palette, SLAB_PADDING, Slab, text_scale};
use schimmer::theme::Appearance;

use crate::look::{self, Letters, Look, SIZES};
use crate::menus::TEXT_KEYS;
use crate::shelf;
use crate::texts::{Texts, fill, t};
use crate::window::foot_room;

pub use about::{AskedAbout, SITE};
pub use keys::first_keys;
pub use plugins::{Around, AskedPlugin, right_said};
pub use providers::{Asked, Said, cache_said};
pub use servers::{AskedServer, Server};
pub use storage::{AskedStorage, days_said, sized};
pub use writing::{AskedWriting, Writes};

/// The room around a panel's content and between its parts, px.
const PAD: f32 = 16.;
const GAP: f32 = 12.;
/// The widest a card of settings gets, px: the words and their control are read together.
const CARD_WIDTH: f32 = 640.;
/// The room for the scrollbar beside the cards, px.
const BAR_ROOM: f32 = 14.;
/// The room Schimmer keeps round a card's rows, and the width of its picker and the least we give one, px at 100 %.
const CARD_PAD: f32 = 18.;
const PICKER_WIDTH: f32 = 200.;
const PICKER_LEAST: f32 = 120.;
/// Narrower than this the page has no room for the themes beside one another, px at 100 %.
const TIGHT: f32 = 440.;
/// The corner of the sample's ground and the room in it, px.
const SAMPLE_CORNER: f32 = 14.;
const SAMPLE_PAD: f32 = 14.;
/// A line of code to judge a typeface by: letters and figures that look alike, and signs some join into one.
const SAMPLE_CODE: &str =
    "for attempt in 0..3 { // 0O 1lI\n    if send(&file)? != Reply::Busy { break; }\n}";

/// A section of the settings, a row of the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    /// The owner's providers.
    Providers,
    /// The MCP servers.
    Servers,
    /// The owner's plugins.
    Plugins,
    /// The window's theme and glass.
    Look,
    /// How a message is written.
    Writing,
    /// Every key of the window.
    Keys,
    /// What Glut keeps on the disk.
    Storage,
    /// Glut itself: its version and what is new in it.
    About,
}

impl Section {
    /// As they stand on the shelf, in their groups: what works for Glut, how the window is used, Glut itself.
    const GROUPS: [&[Self]; 3] = [
        &[Self::Providers, Self::Servers, Self::Plugins],
        &[Self::Look, Self::Writing, Self::Keys],
        &[Self::Storage, Self::About],
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Providers => t().providers_title,
            Self::Servers => t().servers_title,
            Self::Plugins => t().plugins_title,
            Self::Look => t().settings_look,
            Self::Writing => t().writing_title,
            Self::Keys => t().keys_title,
            Self::Storage => t().storage_title,
            Self::About => t().about_title,
        }
    }

    /// What is found there, in a few words.
    fn about(self) -> &'static str {
        let texts = t();
        match self {
            Self::Providers => texts.providers_in,
            Self::Servers => texts.servers_in,
            Self::Plugins => texts.plugins_in,
            Self::Look => texts.look_in,
            Self::Writing => texts.writing_in,
            Self::Keys => texts.keys_in,
            Self::Storage => texts.storage_in,
            Self::About => texts.about_in,
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Providers => IconName::Bot,
            Self::Servers => IconName::Server,
            Self::Plugins => IconName::Puzzle,
            Self::Look => IconName::Palette,
            Self::Writing => IconName::PenLine,
            Self::Keys => IconName::Keyboard,
            Self::Storage => IconName::HardDrive,
            Self::About => IconName::Info,
        }
    }

    /// Its row's id.
    fn key(self) -> &'static str {
        match self {
            Self::Providers => "settings-providers",
            Self::Servers => "settings-servers",
            Self::Plugins => "settings-plugins",
            Self::Look => "settings-look",
            Self::Writing => "settings-writing",
            Self::Keys => "settings-keys",
            Self::Storage => "settings-storage",
            Self::About => "settings-about",
        }
    }
}

/// A name in the language read now.
type Name = fn(&Texts) -> &'static str;

/// The themes in the order the page offers them, each with its name.
const THEMES: [(Appearance, Name); 3] = [
    (Appearance::Light, |texts| texts.theme_papier),
    (Appearance::Dark, |texts| texts.theme_graphit),
    (Appearance::System, |texts| texts.theme_system),
];

/// The Settings page.
pub struct SettingsPage {
    section: Section,
    /// The owner folded the tree's slab, or opened it; until then the window's width says.
    folded: Option<bool>,
    /// Why the last choice could not be kept.
    failed: Option<String>,
    /// Where the file that could not be read lies now.
    aside: Option<String>,
    /// The page's width as last drawn, px.
    width: f32,
    /// The owner's providers, once read, and what came of what was done to one.
    providers: Option<Result<Vec<Listed>, String>>,
    said: BTreeMap<String, Said>,
    cache: CacheMode,
    /// Whether a long conversation is summarised once its cache ran out.
    cache_compacts: bool,
    servers: servers::Servers,
    shelf: plugins::Shelf,
    kept: storage::Kept,
    itself: about::Itself,
    writes: writing::Writes,
}

impl SettingsPage {
    pub fn new() -> Self {
        Self {
            section: Section::Providers,
            folded: None,
            failed: None,
            aside: None,
            width: f32::MAX,
            providers: None,
            said: BTreeMap::new(),
            cache: CacheMode::default(),
            cache_compacts: false,
            servers: servers::Servers::default(),
            shelf: plugins::Shelf::default(),
            kept: storage::Kept::default(),
            itself: about::Itself::default(),
            writes: writing::Writes::default(),
        }
    }

    /// Shows how the window looks, not the providers.
    #[cfg(feature = "shots")]
    pub fn show_look(&mut self) {
        self.section = Section::Look;
    }

    /// Lays the page out for `width`.
    pub fn fit(&mut self, width: f32, cx: &mut Context<Self>) {
        self.width = width;
        cx.notify();
    }

    /// The width of a picker, px at 100 %: Schimmer's own, or what the card leaves it.
    fn control_width(&self, cx: &App) -> f32 {
        let card = self.width - 2. * (SLAB_PADDING + PAD) - BAR_ROOM;
        (card / text_scale(cx) - 2. * CARD_PAD).clamp(PICKER_LEAST, PICKER_WIDTH)
    }

    /// Shows `look` at once, or says why it could not be kept and leaves the window as it is.
    fn show(&mut self, look: Look, window: &mut Window, cx: &mut Context<Self>) {
        self.failed = look::show(look, window, cx).err();
        cx.notify();
    }

    /// Whether the desktop shows through the window.
    fn glass(cx: &mut Context<Self>) -> Switch {
        Switch::new("settings-glass", t().settings_glass)
            .on(look::now(cx).glass)
            .on_click(cx.listener(|page, glass: &bool, window, cx| {
                let look = Look {
                    glass: *glass,
                    ..look::now(cx)
                };
                page.show(look, window, cx);
            }))
    }

    /// The themes beside one another, or in a list where the page is too narrow for that.
    fn theme(&self, cx: &mut Context<Self>) -> AnyElement {
        let shown = look::now(cx).appearance;
        let page = cx.entity().downgrade();
        let at = THEMES
            .iter()
            .position(|(appearance, _)| *appearance == shown)
            .unwrap_or_default();
        let pick = move |index: usize, window: &mut Window, cx: &mut App| {
            let Some((appearance, _)) = THEMES.get(index) else {
                return;
            };
            let look = Look {
                appearance: *appearance,
                ..look::now(cx)
            };
            page.update(cx, |page, cx| page.show(look, window, cx)).ok();
        };
        let names = THEMES.map(|(_, name)| name(t()));
        if self.width < TIGHT * text_scale(cx) {
            return Picker::new("settings-theme", t().settings_theme, names)
                .chosen(Some(at))
                .width(self.control_width(cx))
                .on_pick(pick)
                .into_any_element();
        }
        Choice::new("settings-theme", names)
            .name(t().settings_theme)
            .chosen(at)
            .on_pick(pick)
            .into_any_element()
    }

    /// Tells a control's choice to the letters, by `set`.
    fn choose<T: 'static>(
        cx: &mut Context<Self>,
        set: impl Fn(&mut Letters, T) + 'static,
    ) -> impl Fn(T, &mut Window, &mut App) + 'static {
        let page = cx.entity().downgrade();
        move |chosen, window, cx| {
            let mut look = look::now(cx);
            set(&mut look.letters, chosen);
            page.update(cx, |page, cx| page.show(look, window, cx)).ok();
        }
    }

    /// What stands over the settings: that they cannot be read, with the way to begin anew; where the old ones lie; why
    /// the last choice was not kept.
    fn notices(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let texts = t();
        if let Some(reason) = look::unreadable(cx) {
            let about = fill(texts.look_unreadable_about, &[("reason", &reason)]);
            let anew = cx.listener(|page, _, _, cx| {
                match look::set_aside(cx) {
                    Ok(path) => {
                        page.failed = None;
                        page.aside = Some(path.display().to_string());
                    }
                    Err(reason) => page.failed = Some(reason),
                }
                cx.notify();
            });
            let notice = Notice::new(
                "settings-unreadable",
                NoticeTone::Danger,
                texts.look_unreadable,
            )
            .text(about);
            // Under its words, not beside them: a small window leaves both no room there.
            let anew = Key::new("settings-anew", texts.look_anew).on_click(anew);
            return vec![
                notice.into_any_element(),
                div().child(anew).into_any_element(),
            ];
        }
        let aside = self.aside.as_ref().map(|path| {
            let said = fill(texts.look_aside, &[("path", path)]);
            Notice::new("settings-aside", NoticeTone::Info, said)
        });
        let failed = self.failed.as_ref().map(|reason| {
            let said = fill(texts.settings_not_kept, &[("reason", reason)]);
            Notice::new("settings-failed", NoticeTone::Danger, said)
        });
        let notices = aside.into_iter().chain(failed);
        notices.map(Notice::into_any_element).collect()
    }

    /// What a typeface's row says: `about`, or that the one chosen is not there.
    fn family_about(
        chosen: Option<&SharedString>,
        about: &'static str,
        cx: &mut Context<Self>,
    ) -> SharedString {
        match chosen {
            Some(name) if look::missing(Some(name), cx) => {
                fill(t().font_missing, &[("name", name)]).into()
            }
            _ => about.into(),
        }
    }

    /// The row of a size, saying so where the window is too small for the one `chosen`.
    fn size_row(chosen: Option<u16>, about: Option<String>, size: Picker, cx: &App) -> SettingRow {
        let row = SettingRow::new(t().settings_size);
        let about = look::too_large(chosen, cx)
            .map(|most| fill(t().size_too_large, &[("size", &most)]))
            .or(about);
        match about {
            Some(about) => row.detail(about),
            None => row,
        }
        .control(size)
    }

    /// The sizes, `first` before them for no choice of the owner's.
    fn size(
        id: &'static str,
        name: &'static str,
        first: &'static str,
        chosen: Option<u16>,
        pick: impl Fn(Option<u16>, &mut Window, &mut App) + 'static,
    ) -> Picker {
        let sizes = SIZES.map(|size| SharedString::from(format!("{size} %")));
        let options = std::iter::once(first.into()).chain(sizes);
        let at = chosen.map(|chosen| SIZES.iter().position(|size| *size == chosen));
        // A size written into the file by hand need not be one of these.
        let other = chosen.map_or_else(String::new, |size| format!("{size} %"));
        Picker::new(id, name, options)
            .placeholder(other)
            .chosen(at.map_or(Some(0), |at| at.map(|at| at + 1)))
            .on_pick(move |index, window, cx| {
                let size = index.checked_sub(1).and_then(|at| SIZES.get(at));
                pick(size.copied(), window, cx);
            })
    }

    /// The language Glut speaks, in the window and the terminal.
    fn language_card(&self, cx: &mut Context<Self>) -> Card {
        let texts = t();
        let speaks = glut::lang::current();
        let page = cx.entity().downgrade();
        let languages = Picker::new(
            "settings-language",
            texts.languages_title,
            Lang::ALL.map(Lang::name),
        )
        .width(self.control_width(cx))
        .chosen(Lang::ALL.iter().position(|lang| *lang == speaks))
        .on_pick(move |index, _, cx| {
            if let Some(lang) = Lang::ALL.get(index).copied() {
                page.update(cx, |_, cx| cx.emit(Asked::Speak(lang))).ok();
            }
        });
        Card::new().title(texts.languages_title).child(
            SettingRow::new(texts.settings_language)
                .detail(texts.settings_language_about)
                .control(languages),
        )
    }

    /// Why the last choice could not be kept, where it could not.
    pub fn not_kept(&mut self, reason: Option<String>, cx: &mut Context<Self>) {
        self.failed = reason;
        cx.notify();
    }

    /// The window's theme and, where the system can, its glass.
    fn theme_card(&self, cx: &mut Context<Self>) -> Card {
        let card = Card::new().title(Section::Look.name()).child(
            SettingRow::new(t().settings_theme)
                .detail(t().settings_theme_about)
                .control(self.theme(cx)),
        );
        // Where the system blurs no part of a window alone the surfaces stay solid: nothing to switch.
        if !MASKED_GLASS {
            return card;
        }
        card.child(Divider::new()).child(
            SettingRow::new(t().settings_glass)
                .detail(t().settings_glass_about)
                .control(Self::glass(cx)),
        )
    }

    /// The interface's typeface and size.
    fn interface_card(&self, letters: &Letters, cx: &mut Context<Self>) -> Card {
        let texts = t();
        let family = FontPicker::new("settings-font", texts.settings_font)
            .own(fill(texts.font_standard, &[("name", &font::INTER)]))
            .width(self.control_width(cx))
            .chosen(letters.interface.clone())
            .on_pick(Self::choose(cx, |letters, family| {
                letters.interface = family;
            }));
        let size = Self::size(
            "settings-size",
            texts.settings_size,
            texts.size_normal,
            letters.interface_size,
            Self::choose(cx, |letters, size| letters.interface_size = size),
        )
        .width(self.control_width(cx));
        Card::new()
            .title(texts.settings_interface)
            .child(
                SettingRow::new(texts.settings_font)
                    .detail(Self::family_about(
                        letters.interface.as_ref(),
                        texts.settings_font_about,
                        cx,
                    ))
                    .control(family),
            )
            .child(Divider::new())
            .child(Self::size_row(letters.interface_size, None, size, cx))
    }

    /// The typefaces and the size of what is read, and how they look.
    fn reading_card(&self, letters: &Letters, cx: &mut Context<Self>) -> Card {
        let texts = t();
        let family = FontPicker::new("settings-reading-font", texts.settings_font)
            .own(texts.as_interface)
            .width(self.control_width(cx))
            .chosen(letters.reading.clone())
            .on_pick(Self::choose(cx, |letters, family| letters.reading = family));
        let size = Self::size(
            "settings-reading-size",
            texts.settings_size,
            texts.as_interface,
            letters.reading_size,
            Self::choose(cx, |letters, size| letters.reading_size = size),
        )
        .width(self.control_width(cx));
        let code = FontPicker::new("settings-code-font", texts.settings_code_font)
            .own(fill(
                texts.font_standard,
                &[("name", &font::JETBRAINS_MONO)],
            ))
            .monospaced()
            .width(self.control_width(cx))
            .chosen(letters.code.clone())
            .on_pick(Self::choose(cx, |letters, family| letters.code = family));
        let [larger, smaller, normal] = TEXT_KEYS;
        let keys = fill(
            texts.settings_reading_size_about,
            &[
                ("larger", &larger),
                ("smaller", &smaller),
                ("normal", &normal),
            ],
        );
        Card::new()
            .title(texts.settings_reading)
            // First, to be in sight while they are chosen.
            .child(Self::sample(cx))
            .child(
                SettingRow::new(texts.settings_font)
                    .detail(Self::family_about(
                        letters.reading.as_ref(),
                        texts.settings_reading_font_about,
                        cx,
                    ))
                    .control(family),
            )
            .child(Divider::new())
            .child(
                SettingRow::new(texts.settings_code_font)
                    .detail(Self::family_about(
                        letters.code.as_ref(),
                        texts.settings_code_font_about,
                        cx,
                    ))
                    .control(code),
            )
            .child(Divider::new())
            .child(Self::size_row(letters.reading_size, Some(keys), size, cx))
    }

    /// Words and code as the conversation shows them now.
    fn sample(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let texts = t();
        let words = format!(
            "{}\n\n```rust\n{SAMPLE_CODE}\n```",
            texts.settings_sample_words
        );
        let sample = Markdown::new("settings-sample-words", words);
        let palette = Palette::of(cx);
        v_flex()
            .id("settings-sample")
            .role(Role::Group)
            .aria_label(texts.settings_sample)
            .w_full()
            .p(px(SAMPLE_PAD))
            .rounded(px(SAMPLE_CORNER))
            .border_1()
            .border_color(palette.ink.opacity(palette.edge))
            .child(look::reading(sample, cx))
    }

    /// The chosen section's settings.
    fn cards(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let cards = match self.section {
            Section::Providers => self.provider_cards(cx),
            Section::Servers => self.server_cards(cx),
            Section::Plugins => return self.plugin_cards(cx),
            Section::Storage => self.storage_cards(cx),
            Section::About => self.about_cards(cx),
            Section::Writing => self.writing_cards(cx),
            Section::Keys => self.key_cards(cx),
            Section::Look => {
                let letters = look::now(cx).letters;
                // The language first: whoever cannot read the rest looks for it.
                vec![
                    self.language_card(cx),
                    self.theme_card(cx),
                    self.interface_card(&letters, cx),
                    self.reading_card(&letters, cx),
                ]
            }
        };
        cards.into_iter().map(Card::into_any_element).collect()
    }

    /// The shelf of the sections, beside the page: it folds away by the tab Schimmer hangs on the page's edge.
    pub fn side(page: &Entity<Self>, narrow: bool, cx: &App) -> Slab {
        let texts = t();
        let this = page.read(cx);
        let row = |section: &Section| {
            ShelfRow::new(section.key(), section.name())
                .icon(section.icon())
                .about(section.about())
        };
        let groups = [
            texts.settings_of_models,
            texts.settings_of_window,
            texts.settings_of_glut,
        ];
        let picking = page.downgrade();
        let mut side = Shelf::new("settings-side", texts.page_settings)
            .chosen(Some(this.section.key().into()))
            .on_pick(move |key, _, cx| {
                let mut sections = Section::GROUPS.iter().copied().flatten();
                if let Some(section) = sections.find(|section| section.key() == key.as_ref()) {
                    picking
                        .update(cx, |page, cx| page.turn_to(*section, cx))
                        .ok();
                }
            });
        for (name, sections) in groups.into_iter().zip(Section::GROUPS) {
            side = side.group(name, sections.iter().map(&row));
        }
        let folding = page.downgrade();
        let on_fold = move |folded, _: &mut Window, cx: &mut App| {
            folding
                .update(cx, |page, cx| {
                    page.folded = Some(folded);
                    cx.notify();
                })
                .ok();
        };
        let folded = this.folded.unwrap_or(narrow);
        shelf::beside(
            "settings-side",
            texts.page_settings,
            side,
            folded,
            on_fold,
            cx,
        )
    }

    #[cfg(test)]
    pub fn section(&self) -> &'static str {
        self.section.key()
    }

    /// Shows `section`, and has read what it says.
    fn turn_to(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        match section {
            Section::Providers => cx.emit(Asked::Providers),
            Section::Servers => cx.emit(AskedServer::Servers),
            Section::Plugins => {
                // A press on the row leads back to all of them.
                self.show_plugins(cx);
                cx.emit(AskedPlugin::Plugins);
            }
            Section::Storage => cx.emit(AskedStorage::Storage),
            Section::About => cx.emit(AskedAbout::About),
            Section::Look | Section::Writing | Section::Keys => {}
        }
        cx.notify();
    }
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let notices = self.notices(cx);
        let cards = v_flex()
            .w_full()
            .max_w(grown(CARD_WIDTH))
            .gap(px(GAP))
            .p(px(PAD))
            .pr(px(PAD + BAR_ROOM))
            .children(notices)
            .children(self.cards(cx));
        let room = px(foot_room(false));
        div().size_full().pb(room).child(ScrollArea::new(
            "settings-cards",
            self.section.name(),
            cards,
        ))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::ActiveTheme as _;
    use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext};
    use schimmer::font::{INTER, JETBRAINS_MONO};
    use schimmer::shell::{Palette, text_scale};
    use schimmer::theme::Appearance;

    use super::{Section, SettingsPage};
    use crate::look::{self, Letters, Look};

    #[test]
    fn every_section_stands_on_the_shelf_once() {
        let mut keys: Vec<_> = Section::GROUPS.concat().iter().map(|s| s.key()).collect();
        assert_eq!(keys.len(), 8);
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), 8);
    }

    #[gpui_kit::test]
    fn a_typeface_and_a_size_hold_at_once_and_can_be_taken_back(cx: &mut TestAppContext) {
        let home = std::env::temp_dir().join(format!("glut-gui-letters-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        std::fs::create_dir_all(&home).expect("a scratch home");
        let page = cx.update(|cx| {
            gpui_kit::init(cx);
            schimmer::theme::install(cx);
            look::install(&["Avenir Next", "Charter", "Monaco"], cx);
            look::start(home.clone(), cx);
            cx.new(|_| SettingsPage::new())
        });
        let cx = cx.add_empty_window();
        let own = Letters {
            interface: Some("Avenir Next".into()),
            interface_size: Some(125),
            reading: Some("Charter".into()),
            reading_size: Some(150),
            code: Some("Monaco".into()),
        };
        for (letters, families, scales) in [
            (own, ["Avenir Next", "Monaco"], [1.25, 1.5]),
            (Letters::default(), [INTER, JETBRAINS_MONO], [1., 1.]),
        ] {
            cx.update(|window, cx| {
                let look = Look {
                    letters: letters.clone(),
                    ..look::now(cx)
                };
                page.update(cx, |page, cx| page.show(look, window, cx));
                let theme = cx.theme();
                assert_eq!([&*theme.font_family, &*theme.mono_font_family], families);
                assert_eq!([text_scale(cx), look::reading_scale(cx)], scales);
            });
            assert_eq!(Look::read(&home).letters, letters);
        }
        // What is read follows the interface until it has a size of its own; a step starts from what is seen.
        cx.update(|window, cx| {
            let mut look = look::now(cx);
            look.letters.interface_size = Some(150);
            look::show(look, window, cx).expect("kept");
            assert_eq!(look::reading_scale(cx), 1.5);
            look::size_reading(Some(false), window, cx).expect("kept");
            assert_eq!(look::now(cx).letters.reading_size, Some(125));
            look::size_reading(None, window, cx).expect("kept");
            assert_eq!(look::reading_scale(cx), 1.5);
        });
        // One gone from the system: Glut's own stands in for it, and the owner's choice stays kept.
        cx.update(|window, cx| {
            let mut look = look::now(cx);
            look.letters.code = Some("Berkeley Mono".into());
            look::show(look, window, cx).expect("kept");
            assert_eq!(&*cx.theme().mono_font_family, JETBRAINS_MONO);
            let code = look::now(cx).letters.code;
            assert!(look::missing(code.as_ref(), cx));
            let said = page.update(cx, |_, cx| {
                SettingsPage::family_about(code.as_ref(), "about", cx)
            });
            assert!(said.contains("Berkeley Mono"), "{said}");
        });
        assert!(Look::read(&home).letters.code.is_some());
        // A window too small for the size chosen: what is seen is smaller, what was chosen stays, and larger or smaller
        // goes on from there.
        cx.update(|window, cx| {
            let mut look = look::now(cx);
            look.letters.reading_size = Some(175);
            look::show(look, window, cx).expect("kept");
            look::fit(gpui_kit::size(gpui_kit::px(600.), gpui_kit::px(420.)), cx);
            let (seen, interface) = (look::reading_scale(cx), text_scale(cx));
            assert!(seen == interface && (1.15..1.25).contains(&seen), "{seen}");
            assert_eq!(look::too_large(Some(175), cx), Some(120));
            assert_eq!(look::too_large(Some(110), cx), None);
            look::size_reading(Some(true), window, cx).expect("kept");
            assert_eq!(look::now(cx).letters.reading_size, Some(200));
            look::size_reading(Some(false), window, cx).expect("kept");
            assert_eq!(look::now(cx).letters.reading_size, Some(110));
            look::fit(gpui_kit::size(gpui_kit::px(1280.), gpui_kit::px(860.)), cx);
            assert_eq!([text_scale(cx), look::reading_scale(cx)], [1.5, 1.1]);
        });
        std::fs::remove_dir_all(&home).ok();
    }

    #[gpui_kit::test]
    fn a_picked_look_shows_at_once_and_is_kept_and_one_not_kept_is_said(cx: &mut TestAppContext) {
        let home = std::env::temp_dir().join(format!("glut-gui-settings-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        std::fs::create_dir_all(&home).expect("a scratch home");
        let page = cx.update(|cx| {
            gpui_kit::init(cx);
            schimmer::theme::install(cx);
            look::start(home.clone(), cx);
            cx.new(|_| SettingsPage::new())
        });
        let cx = cx.add_empty_window();
        let pick = |appearance, glass, cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                let look = Look {
                    appearance,
                    glass,
                    ..look::now(cx)
                };
                page.update(cx, |page, cx| page.show(look, window, cx));
                let shown = look::now(cx);
                (shown.appearance, shown.glass, Palette::of(cx).dark)
            })
        };
        let (light, dark) = (Appearance::Light, Appearance::Dark);
        assert_eq!(pick(dark, true, cx), (dark, true, true));
        let kept = Look::read(&home);
        assert_eq!((kept.appearance, kept.glass), (dark, true));
        assert_eq!(pick(light, false, cx), (light, false, false));
        // One comma too many: said, nothing kept, and with the owner's word begun anew.
        let file = home.join(".glut/gui.json");
        std::fs::write(&file, "{\"theme\": \"graphit\",}").expect("written");
        assert_eq!(pick(dark, false, cx), (light, false, false));
        cx.update(|_, cx| {
            assert!(look::unreadable(cx).is_some_and(|reason| reason.contains("gui.json")));
            let aside = look::set_aside(cx).expect("moved");
            assert!(aside.exists() && look::unreadable(cx).is_none());
        });
        assert_eq!(pick(light, true, cx), (light, true, false));
        assert!(Look::read(&home).glass);
        assert_eq!(pick(light, false, cx), (light, false, false));
        // A folder in the file's place: nothing can be written there.
        let file = home.join(".glut/gui.json");
        std::fs::remove_file(&file).expect("kept before");
        std::fs::create_dir_all(file.join("in-the-way")).expect("a folder");
        assert_eq!(pick(dark, true, cx), (light, false, false), "as it was");
        assert!(page.read_with(cx, |page, _| page.failed.is_some()));
        std::fs::remove_dir_all(&home).ok();
    }
}
