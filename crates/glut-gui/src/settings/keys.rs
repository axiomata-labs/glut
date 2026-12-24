//! The section that shows every key of the window (⌘/, the terminal's `⌃K`): those the menu binds, read from their
//! bindings, and those that are heard where one writes or reads.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use schimmer::menus::keys_of;
use schimmer::parts::{Card, Kbd, grown, words};
use schimmer::shell::Palette;

use super::{Section, SettingsPage};
use crate::menus::*;
use crate::overview::Tab;
use crate::texts::{Texts, t};

/// A row's least height, the room between its name and its keys, and between keys that do not go together, px.
const ROW_HEIGHT: f32 = 30.;
const ROW_GAP: f32 = 16.;
const KEYS_GAP: f32 = 10.;

/// How keys are told: bound to an action, or heard as they are.
enum Pressed {
    Bound(Vec<Box<dyn Action>>),
    Heard(&'static [&'static str]),
}

/// What keys do, and which.
type Row = (&'static str, Pressed);

fn bound(name: &'static str, action: impl Action) -> Row {
    (name, Pressed::Bound(vec![Box::new(action)]))
}

/// The keys by what one is at, with the name of each part.
fn parts(texts: &'static Texts) -> Vec<(&'static str, Vec<Row>)> {
    let heard = |name, keys| (name, Pressed::Heard(keys));
    let writing = vec![
        heard(texts.keys_send, &["enter"]),
        heard(texts.keys_line, &["shift-enter"]),
        heard(texts.keys_commands, &["/"]),
        heard(texts.keys_files, &["@"]),
        heard(texts.keys_own, &["!"]),
        heard(texts.keys_picture, &["secondary-v"]),
        heard(texts.keys_older, &["up"]),
        bound(texts.menu_write, WriteInEditor),
    ];
    let working = vec![
        heard(texts.keys_stop, &["escape"]),
        heard(texts.keys_steer, &["enter"]),
        heard(texts.keys_queue, &["tab"]),
        heard(texts.keys_back, &["alt-up"]),
    ];
    let talk = vec![
        heard(texts.keys_mode, &["shift-tab"]),
        bound(texts.menu_read, ReadBlocks),
        heard(texts.keys_reading, &["j", "k", "g", "shift-g", "c", "/"]),
        bound(texts.menu_steps, TurnSteps),
        bound(texts.menu_thoughts, TurnThoughts),
        heard(texts.keys_scroll, &["pageup", "pagedown"]),
        heard(
            texts.keys_ends,
            &["home", "end", "secondary-up", "secondary-down"],
        ),
        bound(texts.menu_find, Find),
        bound(texts.menu_find_older, FindOlder),
        bound(texts.menu_find_newer, FindNewer),
        heard(texts.keys_rewind, &["escape", "escape"]),
    ];
    let sides: Vec<Box<dyn Action>> = vec![
        Box::new(SideLeft),
        Box::new(SideRight),
        Box::new(SideUp),
        Box::new(SideDown),
    ];
    let mut sessions = vec![
        bound(texts.project_new, OpenProject),
        bound(texts.session_new, NewSession),
        bound(texts.tree_new, NewTree),
        bound(texts.menu_find_sessions, FindSessions),
        bound(texts.menu_next_running, NextRunning),
        bound(texts.menu_previous_running, PreviousRunning),
        bound(texts.menu_beside, SplitBeside),
        bound(texts.menu_under, SplitUnder),
        (texts.keys_sides, Pressed::Bound(sides)),
        bound(texts.menu_put_away, CloseSide),
        bound(texts.session_delete, DeleteSession),
    ];
    if cfg!(target_os = "macos") {
        // ⌘W does it there, as it closes a window's tab everywhere.
        sessions.retain(|(name, _)| *name != texts.menu_put_away);
        sessions.push(bound(texts.menu_put_away, CloseWindow));
    }
    let mut view = vec![
        bound(texts.page_conversation, GoConversation),
        bound(texts.page_changes, GoChanges),
        bound(texts.page_plans, GoPlans),
        bound(texts.page_arena, GoArena),
        bound(texts.page_settings, GoSettings),
        heard(texts.keys_files_step, &["alt-right", "alt-left"]),
        bound(texts.menu_sessions, ToggleSessions),
        bound(texts.menu_overview, ToggleOverview),
    ];
    view.extend(Tab::ALL.map(|tab| bound(tab.name(texts), ShowTab(tab))));
    view.extend([
        bound(texts.menu_larger, TextLarger),
        bound(texts.menu_smaller, TextSmaller),
        bound(texts.menu_normal, TextNormal),
        bound(texts.keys_title, ShowKeys),
    ]);
    vec![
        (texts.keys_writing, writing),
        (texts.keys_working, working),
        (texts.page_conversation, talk),
        (texts.page_sessions, sessions),
        (texts.menu_view, view),
    ]
}

impl SettingsPage {
    /// Shows the section; whether it was in sight already.
    pub fn show_keys(&mut self, cx: &mut Context<Self>) -> bool {
        let stood = std::mem::replace(&mut self.section, Section::Keys) == Section::Keys;
        cx.notify();
        stood
    }

    pub(super) fn key_cards(&self, cx: &mut Context<Self>) -> Vec<Card> {
        let texts = t();
        let mut cards: Vec<Card> = parts(texts)
            .into_iter()
            .map(|(title, rows)| {
                let rows = rows.into_iter().map(|row| key_row(row, cx));
                Card::new()
                    .title(title)
                    .child(v_flex().w_full().children(rows))
            })
            .collect();
        if self.writes.vim {
            let quiet = Palette::of(cx).quiet;
            let said = words("keys-vim", glut_app::texts::t().help_vim);
            let said = div().text_sm().text_color(quiet).child(said);
            cards.insert(1, Card::new().title(texts.keys_vim).child(said));
        }
        cards
    }
}

/// The keys whoever begins looks for, as rows, and the one that shows them all.
pub fn first_keys(cx: &App) -> Vec<AnyElement> {
    let texts = t();
    [
        (texts.keys_commands, Pressed::Heard(&["/"])),
        (texts.keys_files, Pressed::Heard(&["@"])),
        (texts.keys_own, Pressed::Heard(&["!"])),
        (texts.keys_mode, Pressed::Heard(&["shift-tab"])),
        bound(texts.keys_title, ShowKeys),
    ]
    .into_iter()
    .map(|row| key_row(row, cx))
    .collect()
}

/// A row of the section: what the keys do, and the keys.
fn key_row((name, pressed): Row, cx: &App) -> AnyElement {
    let keys: Vec<SharedString> = match pressed {
        Pressed::Bound(actions) => {
            let keys = actions.iter().filter_map(|action| keys_of(&**action, cx));
            keys.collect()
        }
        Pressed::Heard(keys) => keys.iter().map(|key| SharedString::from(*key)).collect(),
    };
    h_flex()
        .w_full()
        .min_h(grown(ROW_HEIGHT))
        .gap(grown(ROW_GAP))
        .items_center()
        .text_sm()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(words(SharedString::from(format!("keys-{name}")), name)),
        )
        .child(
            h_flex()
                .flex_none()
                .gap(grown(KEYS_GAP))
                .children(keys.into_iter().map(Kbd::new)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Action, TestAppContext};
    use schimmer::menus::keys_of;

    use super::{Pressed, parts};
    use crate::menus::{Hide, Minimize, Quit, bind_keys};
    use crate::texts::t;

    /// Every key the menu binds stands in the section, and every key in it is bound.
    #[gpui_kit::test]
    fn the_section_shows_every_key_that_is_bound(cx: &mut TestAppContext) {
        cx.update(|cx| {
            bind_keys(cx);
            let mut shown = Vec::new();
            for (name, pressed) in parts(t()).into_iter().flat_map(|(_, rows)| rows) {
                if let Pressed::Bound(actions) = pressed {
                    for action in actions {
                        assert!(keys_of(&*action, cx).is_some(), "{name}: no key");
                        shown.push(action);
                    }
                }
            }
            let system: [Box<dyn Action>; 3] = [Box::new(Hide), Box::new(Quit), Box::new(Minimize)];
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            for binding in keymap.bindings() {
                let mut all = shown.iter().chain(&system);
                assert!(
                    all.any(|action| action.partial_eq(binding.action())),
                    "{} is not shown",
                    binding.action().name()
                );
            }
        });
    }
}
