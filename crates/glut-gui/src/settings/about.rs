//! The section about Glut itself (#158, #159; the terminal's `/news` and `/update`): which version it is, whether a
//! newer one is out, whether Glut looks for one, and what each version brought.

use glut_app::news::{self, NEWS};
use glut_app::version::{self, CURRENT};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use schimmer::parts::{
    Card, CopyKey, Disclosure, Divider, Key, Markdown, Notice, NoticeTone, SettingRow, Switch,
    grown,
};

use super::{Section, SettingsPage};
use crate::texts::{fill, t};
use crate::window::mono_of;

/// Where a newer Glut is.
pub const SITE: &str = "https://glut-ai.com";

/// What the owner wants done about Glut itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskedAbout {
    /// It came in sight.
    About,
    /// Glut looks for newer versions, or it does not.
    Look(bool),
    /// The site is opened in the browser.
    Site,
}

/// The room between a notice and its key, px.
const NOTICE_GAP: f32 = 8.;

impl EventEmitter<AskedAbout> for SettingsPage {}

/// What the page knows of Glut itself.
#[derive(Debug, Default)]
pub(super) struct Itself {
    looks: bool,
    /// The newer version there is.
    newer: Option<String>,
    /// What brings it, typed in a terminal: one line, or one for each way this Glut may have come.
    brought_by: Vec<&'static str>,
    /// The earlier versions whose news stand open.
    open: Vec<&'static str>,
}

impl SettingsPage {
    /// Whether Glut looks for newer versions, and which it heard of.
    pub fn know_itself(&mut self, looks: bool, newer: Option<String>, cx: &mut Context<Self>) {
        self.itself.looks = looks;
        self.itself.brought_by = match newer {
            Some(_) => version::update_commands(version::running_exe().as_deref()),
            None => Vec::new(),
        };
        self.itself.newer = newer;
        cx.notify();
    }

    pub fn show_about(&mut self, cx: &mut Context<Self>) {
        self.section = Section::About;
        cx.notify();
    }

    /// Whether the section is in sight, and whether Glut looks for newer versions by it.
    #[cfg(test)]
    pub fn about(&self) -> (bool, bool) {
        (self.section == Section::About, self.itself.looks)
    }

    pub(super) fn about_cards(&self, cx: &mut Context<Self>) -> Vec<Card> {
        let texts = t();
        let version = SettingRow::new(format!("Glut {CURRENT}"));
        // Where Glut does not look, it cannot know.
        let version = match &self.itself.newer {
            None if self.itself.looks => version.detail(texts.about_newest),
            _ => version,
        };
        let newer = self.itself.newer.as_ref().map(|newer| {
            let title = fill(texts.about_newer, &[("version", newer)]);
            let notice = Notice::new("about-newer", NoticeTone::Info, title);
            let site = Key::new("about-site", texts.about_open)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(AskedAbout::Site)));
            let commands = self.itself.brought_by.iter().enumerate();
            let commands = commands.map(|(nth, command)| command_line(nth, command, cx));
            // Under its words, not beside them: a small window leaves both no room there.
            v_flex()
                .gap(grown(NOTICE_GAP))
                .child(notice.text(texts.about_newer_how))
                .children(commands)
                .child(div().child(site))
        });
        let looks = Switch::new("about-look", texts.about_look)
            .on(self.itself.looks)
            .on_click(cx.listener(|_, on: &bool, _, cx| cx.emit(AskedAbout::Look(*on))));
        let mut cards = vec![
            Card::new()
                .title(Section::About.name())
                .child(version)
                .children(newer)
                .child(Divider::new())
                .child(
                    SettingRow::new(texts.about_look)
                        .detail(texts.about_look_about)
                        .control(looks),
                ),
        ];
        let (now, earlier): (Vec<_>, Vec<_>) =
            NEWS.iter().partition(|entry| entry.version == CURRENT);
        cards.extend(now.into_iter().map(|entry| {
            let title = fill(texts.about_news, &[("version", &entry.version)]);
            Card::new().title(title).child(highlights(entry))
        }));
        if !earlier.is_empty() {
            let versions = earlier.into_iter().map(|entry| {
                let version = entry.version;
                Disclosure::new(
                    SharedString::from(format!("about-{version}")),
                    version,
                    highlights(entry),
                )
                .open(self.itself.open.contains(&version))
                .on_toggle(cx.listener(move |page, open: &bool, _, cx| {
                    page.itself.open.retain(|shown| *shown != version);
                    if *open {
                        page.itself.open.push(version);
                    }
                    cx.notify();
                }))
            });
            let versions = v_flex().w_full().gap(grown(4.)).children(versions);
            cards.push(Card::new().title(texts.about_earlier).child(versions));
        }
        cards
    }
}

/// A line to type in a terminal, whole, with a key that copies it.
fn command_line(nth: usize, command: &'static str, cx: &App) -> Div {
    let texts = t();
    let copy = CopyKey::new(("about-copy", nth), command, texts.menu_copy, texts.copied);
    // Typed as it stands: JetBrains Mono would draw `--` as one long stroke.
    let mut letters = font(mono_of(cx));
    letters.features = FontFeatures::disable_ligatures();
    h_flex()
        .w_full()
        .gap(grown(NOTICE_GAP))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font(letters)
                .text_sm()
                .debug_selector(move || format!("about-command-{nth}"))
                .child(command),
        )
        .child(copy)
}

/// What a version brought, a line each.
fn highlights(entry: &news::Entry) -> Markdown {
    let lines = news::lines(entry, glut::lang::current());
    let list: Vec<String> = lines.iter().map(|line| format!("- {line}")).collect();
    let id = SharedString::from(format!("news-{}", entry.version));
    Markdown::new(id, list.join("\n"))
}
