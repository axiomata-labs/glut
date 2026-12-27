//! The owner's plugins in a real window of GPUI's, over a home of a test's own and a release folder beside it: nothing
//! is fetched from the network.

use std::path::Path;

use glut_app::plugins::{testing, ui};
use gpui_kit::{Focusable as _, TestAppContext};

use super::card_tests::{Opened, settle};
use super::providers_tests::{self, Home};
use super::{PageKind, Stage};
use crate::settings::{AskedPlugin, Said};
use crate::supply::{Handling, Supplying};

/// What the test's plugin cannot run without.
const RIGHTS: [&str; 3] = ["tool", "command", "files"];

impl Opened<'_> {
    fn asks_plugin(&mut self, asked: AskedPlugin) {
        self.view
            .update(self.visual, |view, cx| view.asked_of_plugin(asked, cx));
        self.visual.run_until_parked();
    }

    /// Waits until nothing is being done to a plugin and the opened one's page is there.
    fn plugins_rest(&mut self) {
        self.waits_until_that("the plugins", |opened| {
            opened.view.read_with(opened.visual, |view, cx| {
                view.settings.read(cx).plugins_rest()
            })
        });
    }

    /// The versions of the one plugin there is: its own and the one before.
    fn plugin_versions(&mut self) -> Option<(String, Option<String>)> {
        self.view.read_with(self.visual, |view, cx| {
            let shown = view.settings.read(cx).plugin_listed("test")?;
            let state = shown.installed.state;
            let before = state.previous.map(|version| version.to_string());
            Some((state.current.to_string(), before))
        })
    }

    fn plugin_page(&mut self) -> Option<Result<Vec<String>, String>> {
        self.view
            .read_with(self.visual, |view, cx| view.settings.read(cx).plugin_page())
    }

    pub(super) fn said_of_plugin(&mut self) -> Option<Said> {
        self.view.read_with(self.visual, |view, cx| {
            view.settings.read(cx).said_of_plugin("test")
        })
    }

    /// Writes where the plugin comes from.
    fn plugin_comes_from(&mut self, folder: &Path) {
        let words = folder.display().to_string();
        self.view.update_in(self.visual, |view, window, cx| {
            let Some(Supplying::Plugin(handling)) = &view.supplying else {
                panic!("no dialog");
            };
            let Handling::Source(sourcing) = handling else {
                panic!("another dialog");
            };
            let field = sourcing.field.clone();
            field.focus_handle(cx).focus(window, cx);
            field.update(cx, |field, cx| field.set_value(words, window, cx));
        });
        self.visual.run_until_parked();
        settle();
    }
}

#[gpui_kit::test]
fn a_plugin_is_installed_changed_and_removed_each_by_the_owners_yes(cx: &mut TestAppContext) {
    let home = Home::new("");
    let mut opened = providers_tests::opened(&home, cx);
    let release = |version: &str, rights: &[&str]| testing::release(home.path(), version, rights);
    let first = release("0.1.0", &RIGHTS);
    opened.sends("/plugins");
    opened.plugins_rest();
    assert!(
        !glut::plugins::root(home.path()).exists(),
        "none was asked for"
    );
    opened.asks_plugin(AskedPlugin::Add);
    assert_eq!(opened.doing(), "plugin source");
    settle();
    opened.enter();
    assert!(opened.doing().starts_with("plugin source, wrong"));
    opened.plugin_comes_from(&home.path().join("nowhere"));
    opened.enter();
    opened.waits_until(|doing| doing.starts_with("plugin source, wrong"));
    opened.plugin_comes_from(&first);
    opened.enter();
    opened.waits_until(|doing| doing == "install test 0.1.0");
    // The Enter that fetched it, pressed twice, installs nothing; nor does a no.
    opened.enter();
    assert_eq!(opened.doing(), "install test 0.1.0");
    settle();
    opened.strikes("escape");
    assert_eq!(opened.doing(), "nothing");
    opened.asks_plugin(AskedPlugin::Plugins);
    opened.plugins_rest();
    assert_eq!(opened.plugin_versions(), None);
    // With the source behind the command it is fetched at once.
    opened.view.update(opened.visual, |view, cx| {
        view.turn_to(PageKind::Conversation, cx);
    });
    opened.visual.run_until_parked();
    opened.sends(&format!("/plugins add {}", first.display()));
    opened.waits_until(|doing| doing == "install test 0.1.0");
    settle();
    opened.enter();
    opened.waits_until_that("the page", |opened| opened.plugin_page().is_some());
    opened.plugins_rest();
    let shows = |opened: &mut Opened| {
        opened.view.read_with(opened.visual, |view, cx| {
            let settings = view.settings.read(cx);
            (view.page, settings.opened_plugin().map(str::to_owned))
        })
    };
    let own = (PageKind::Settings, Some("test".to_owned()));
    assert_eq!(shows(&mut opened), own);
    assert!(matches!(opened.plugin_page(), Some(Ok(words)) if words.len() == 1));
    assert_eq!(opened.plugin_versions(), Some(("0.1.0".into(), None)));

    // A newer one in the folder asks for more: it waits for a yes, and what was there stays for one step back.
    std::fs::remove_dir_all(&first).expect("gone");
    std::fs::rename(
        release("0.2.0", &[RIGHTS[0], RIGHTS[1], RIGHTS[2], "storage"]),
        &first,
    )
    .expect("in its place");
    // Looked for while the owner writes to the model, it waits where the plugins are.
    opened.view.update(opened.visual, |view, cx| {
        view.asked_of_plugin(AskedPlugin::Update("test".into()), cx);
        view.turn_to(PageKind::Conversation, cx);
    });
    opened.waits_until_that("the look", |opened| {
        matches!(opened.said_of_plugin(), Some(Said::Heed(_)))
    });
    assert_eq!(opened.doing(), "nothing");
    opened.sends("/plugins");
    opened.plugins_rest();
    opened.asks_plugin(AskedPlugin::Update("test".into()));
    opened.waits_until(|doing| doing == "update test 0.2.0");
    assert_eq!(opened.plugin_versions(), Some(("0.1.0".into(), None)));
    settle();
    opened.enter();
    let now = Some(("0.2.0".to_owned(), Some("0.1.0".to_owned())));
    opened.waits_until_that("the update", |opened| opened.plugin_versions() == now);
    opened.plugins_rest();
    opened.asks_plugin(AskedPlugin::Update("test".into()));
    opened.plugins_rest();
    assert!(matches!(opened.said_of_plugin(), Some(Said::Well(said)) if said.contains("0.2.0")));

    // Switched off it answers nothing; a right goes and comes.
    opened.asks_plugin(AskedPlugin::Switch("test".into(), false));
    opened.plugins_rest();
    assert_eq!(opened.plugin_page(), None);
    opened.asks_plugin(AskedPlugin::Switch("test".into(), true));
    opened.waits_until_that("the page", |opened| opened.plugin_page().is_some());
    opened.asks_plugin(AskedPlugin::Right("test".into(), "files".into(), false));
    opened.plugins_rest();
    let granted = opened.view.read_with(opened.visual, |view, cx| {
        let shown = view.settings.read(cx).plugin_listed("test");
        shown.expect("it is there").installed.state.granted
    });
    assert_eq!(granted, ["tool", "command", "storage"]);

    opened.asks_plugin(AskedPlugin::Back("test".into()));
    assert_eq!(opened.doing(), "test back to 0.1.0");
    settle();
    opened.enter();
    opened.waits_until_that(
        "the step back",
        |opened| matches!(opened.plugin_versions(), Some((version, _)) if version == "0.1.0"),
    );
    opened.plugins_rest();
    opened.asks_plugin(AskedPlugin::Remove("test".into()));
    assert_eq!(opened.doing(), "remove plugin test");
    settle();
    opened.enter();
    opened.waits_until_that("the end", |opened| opened.plugin_versions().is_none());
    assert_eq!(shows(&mut opened).1, None, "the list again");
    assert!(matches!(opened.said_of_plugin(), Some(Said::Well(_))));
}

#[gpui_kit::test]
fn an_unused_session_gives_way_to_a_new_one_once_the_plugins_changed(cx: &mut TestAppContext) {
    let home = Home::new("");
    let mut opened = providers_tests::opened(&home, cx);
    let folder = home.path().join("work");
    std::fs::create_dir_all(&folder).expect("a folder");
    opened.live(|live| live.folder = folder.clone());
    let begins = |opened: &mut Opened| {
        opened.view.update(opened.visual, |view, cx| {
            view.project = Some(folder.clone());
            view.new_session(cx);
            !matches!(view.stage, Stage::Talking(_))
        })
    };
    assert!(!begins(&mut opened), "nothing was said in the one there is");
    let plugin = glut::plugins::root(home.path()).join("test");
    std::fs::create_dir_all(&plugin).expect("a folder");
    std::fs::write(plugin.join("state.json"), r#"{"enabled": true}"#).expect("written");
    assert!(begins(&mut opened), "it lacks what was installed since");
}

fn page(blocks: Vec<ui::Block>) -> ui::Page {
    let node = |block| ui::Node {
        parent: None,
        block,
    };
    ui::Page {
        nodes: blocks.into_iter().map(node).collect(),
    }
}

fn field(id: &str, value: &str) -> ui::Block {
    ui::Block::Field(ui::Field {
        id: id.into(),
        label: "Name".into(),
        value: value.into(),
        placeholder: String::new(),
    })
}

fn button(id: &str, primary: bool) -> ui::Block {
    ui::Block::Button(ui::Button {
        id: id.into(),
        label: "Keep".into(),
        primary,
    })
}

#[gpui_kit::test]
fn a_plugins_page_hears_the_owner_and_keeps_what_they_type(cx: &mut TestAppContext) {
    let home = Home::new("");
    let mut opened = providers_tests::opened(&home, cx);
    let release = testing::release(home.path(), "0.1.0", &RIGHTS);
    opened.sends(&format!("/plugins add {}", release.display()));
    opened.waits_until(|doing| doing == "install test 0.1.0");
    settle();
    opened.enter();
    opened.waits_until_that("the page", |opened| opened.plugin_page().is_some());
    opened.plugins_rest();
    // A page of the test's own in its place: the plugin's has no controls.
    let shows = |opened: &mut Opened, page: ui::Page| {
        opened.view.update_in(opened.visual, |view, window, cx| {
            view.settings.update(cx, |settings, cx| {
                let asked = settings.open_plugin("test", cx).expect("it is on");
                settings.plugin_answers(asked, Ok(page), None, window, cx);
            });
        });
        opened.visual.run_until_parked();
    };
    let hears = |opened: &mut Opened| {
        opened.view.update(opened.visual, |view, cx| {
            view.settings.update(cx, |settings, cx| {
                let action = ui::Action::Clicked("look".into());
                settings
                    .plugin_hears(action, cx)
                    .map(|(_, asked, event)| (asked, event.fields))
            })
        })
    };
    let answers = |opened: &mut Opened, asked: u64, page: ui::Page| {
        opened.view.update_in(opened.visual, |view, window, cx| {
            view.settings.update(cx, |settings, cx| {
                settings.plugin_answers(asked, Ok(page), None, window, cx);
            });
        });
        opened.visual.run_until_parked();
    };
    let said = |id: &str, value: &str| (id.to_owned(), value.to_owned());
    let blocks = || vec![field("a", "kept"), field("b", ""), button("keep", true)];
    shows(&mut opened, page(blocks()));
    let types = |opened: &mut Opened, words: &str| {
        opened.view.update_in(opened.visual, |view, window, cx| {
            let field = view.settings.read(cx).plugin_field("b").expect("a field");
            field.focus_handle(cx).focus(window, cx);
        });
        opened.visual.run_until_parked();
        opened.visual.simulate_input(words);
        opened.visual.run_until_parked();
    };
    types(&mut opened, "mine");
    let (asked, told) = hears(&mut opened).expect("it rests");
    assert_eq!(told, [said("a", "kept"), said("b", "mine")]);
    assert!(hears(&mut opened).is_none(), "one at a time");
    // Typed on while the plugin thought: that is kept, and what it changed elsewhere holds.
    types(&mut opened, " too");
    answers(&mut opened, asked - 1, page(vec![field("b", "old")]));
    assert!(hears(&mut opened).is_none(), "an answer to nothing asked");
    answers(
        &mut opened,
        asked,
        page(vec![
            field("a", "theirs"),
            field("b", ""),
            button("keep", true),
        ]),
    );
    let (asked, told) = hears(&mut opened).expect("it answered");
    assert_eq!(told, [said("a", "theirs"), said("b", "mine too")]);
    answers(&mut opened, asked, page(blocks()));
    // Enter presses the one orange key: the plugin of the test has no such page and shows its own again.
    types(&mut opened, "x");
    opened.strikes("enter");
    opened.waits_until_that(
        "its own page",
        |opened| matches!(opened.plugin_page(), Some(Ok(words)) if !words.is_empty()),
    );
    // Of two of them neither is.
    shows(
        &mut opened,
        page(vec![
            field("b", ""),
            button("one", true),
            button("two", true),
        ]),
    );
    types(&mut opened, "x");
    opened.strikes("enter");
    assert!(hears(&mut opened).is_some(), "it still rests");
}
