//! The Settings page in two panels, as IDEs have it and as Lohe does: the tree of sections on a slab of its own at the
//! left, the chosen section's settings on a card at the right. So far it holds the window's theme and glass, kept by
//! the window itself ([`crate::look`]); the provider, the model and the language join it (glut-gui G10).

use gpui_kit::component::v_flex;
use gpui_kit::*;
use schimmer::parts::{
    Card, Choice, Divider, Notice, NoticeTone, SettingRow, Switch, Tree, TreeItem,
};
use schimmer::shell::{MASKED_GLASS, Palette, Slab};
use schimmer::theme::Appearance;

use crate::look::{self, Look};
use crate::texts::{Texts, fill, t};

/// The room around a panel's content and between its parts, px.
const PAD: f32 = 16.;
const GAP: f32 = 12.;
/// The tree's slab: its narrowest, and its width until the owner pulls it, px.
const SIDE_MIN: f32 = 180.;
const SIDE_WIDTH: f32 = 220.;
/// The widest a card of settings gets, px: the words and their control are read together.
const CARD_WIDTH: f32 = 640.;

/// A section of the settings, a row of the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    /// The window's theme and glass.
    Look,
}

impl Section {
    /// In the tree's order.
    const ALL: [Self; 1] = [Self::Look];

    fn name(self) -> &'static str {
        match self {
            Self::Look => t().settings_look,
        }
    }

    /// The section of the row at `path`.
    fn at(path: &[usize]) -> Option<Self> {
        Self::ALL.get(*path.first()?).copied()
    }

    fn path(self) -> Option<Vec<usize>> {
        let row = Self::ALL.iter().position(|section| *section == self)?;
        Some(vec![row])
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
    /// The tree's slab is folded away.
    folded: bool,
    /// Why the last choice could not be kept.
    failed: Option<String>,
}

impl SettingsPage {
    pub fn new() -> Self {
        Self {
            section: Section::Look,
            folded: false,
            failed: None,
        }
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

    fn theme(cx: &mut Context<Self>) -> Choice {
        let shown = look::now(cx).appearance;
        let page = cx.entity().downgrade();
        Choice::new("settings-theme", THEMES.map(|(_, name)| name(t())))
            .name(t().settings_theme)
            .chosen(
                THEMES
                    .iter()
                    .position(|(appearance, _)| *appearance == shown)
                    .unwrap_or_default(),
            )
            .on_pick(move |index, window, cx| {
                let Some((appearance, _)) = THEMES.get(index) else {
                    return;
                };
                let look = Look {
                    appearance: *appearance,
                    ..look::now(cx)
                };
                page.update(cx, |page, cx| page.show(look, window, cx)).ok();
            })
    }

    /// The chosen section's settings.
    fn card(&self, cx: &mut Context<Self>) -> Card {
        let card = Card::new().title(self.section.name());
        match self.section {
            Section::Look => {
                let card = card.child(
                    SettingRow::new(t().settings_theme)
                        .detail(t().settings_theme_about)
                        .control(Self::theme(cx)),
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
        }
    }

    /// The slab of the tree, beside the page: it folds away by the tab Schimmer hangs on the page's edge.
    pub fn side(page: &Entity<Self>, cx: &App) -> Slab {
        let this = page.read(cx);
        let (picking, folding) = (page.downgrade(), page.downgrade());
        let tree = Tree::new(
            "settings-tree",
            t().page_settings,
            Section::ALL.map(|section| TreeItem::new(section.name()).leaf()),
        )
        .chosen(this.section.path())
        .on_pick(move |path, _, cx| {
            if let Some(section) = Section::at(path) {
                picking
                    .update(cx, |page, cx| {
                        page.section = section;
                        cx.notify();
                    })
                    .ok();
            }
        });
        let content = v_flex()
            .size_full()
            .gap(px(GAP))
            .p(px(PAD))
            .child(div().flex_1().min_h_0().child(tree))
            .child(
                div()
                    .text_xs()
                    .text_color(Palette::of(cx).quiet)
                    .child(t().settings_later),
            );
        Slab::new("settings-side", content)
            .min(SIDE_MIN)
            .grow(0.)
            .width(Some(SIDE_WIDTH))
            .folds(t().page_settings)
            .folded(this.folded)
            .on_fold(move |folded, _, cx| {
                folding
                    .update(cx, |page, cx| {
                        page.folded = folded;
                        cx.notify();
                    })
                    .ok();
            })
    }
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let failed = self.failed.as_ref().map(|reason| {
            let said = fill(t().settings_not_kept, &[("reason", reason)]);
            Notice::new("settings-failed", NoticeTone::Danger, said)
        });
        v_flex().size_full().p(px(PAD)).child(
            v_flex()
                .w_full()
                .max_w(px(CARD_WIDTH))
                .gap(px(GAP))
                .child(self.card(cx))
                .children(failed),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext};
    use schimmer::shell::Palette;
    use schimmer::theme::Appearance;

    use super::{Section, SettingsPage};
    use crate::look::{self, Look};

    #[test]
    fn a_row_of_the_tree_picks_its_section() {
        for section in Section::ALL {
            let path = section.path().expect("a row");
            assert_eq!(Section::at(&path), Some(section));
        }
        assert_eq!(Section::at(&[7]), None);
        assert_eq!(Section::at(&[]), None);
    }

    #[gpui_kit::test]
    fn a_picked_look_shows_at_once_and_is_kept_and_one_not_kept_is_said(cx: &mut TestAppContext) {
        let home = std::env::temp_dir().join(format!("glut-gui-settings-{}", std::process::id()));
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
        // A folder in the file's place: nothing can be written there.
        let file = home.join(".glut/gui.json");
        std::fs::remove_file(&file).expect("kept before");
        std::fs::create_dir_all(file.join("in-the-way")).expect("a folder");
        assert_eq!(pick(dark, true, cx), (light, false, false), "as it was");
        assert!(page.read_with(cx, |page, _| page.failed.is_some()));
        std::fs::remove_dir_all(&home).ok();
    }
}
