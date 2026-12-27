//! The plugins' pages with samples: the settings' list, one opened with a page of every block, and the dialogs.

use glut::plugins::Source;
use glut_app::plugins::{self, Installed, Shown, testing, ui};
use gpui_kit::component::input::InputState;
use gpui_kit::*;

use super::super::{GlutWindow, PageKind};
use crate::settings::{Around, Said};
use crate::supply::{Handling, Sourcing, Supplying};

pub(super) fn pose(
    view: &mut GlutWindow,
    page: &str,
    window: &mut Window,
    cx: &mut Context<GlutWindow>,
) {
    let texts = crate::texts::t();
    view.page = PageKind::Settings;
    let list = if page == "plugins-none" {
        Vec::new()
    } else {
        listed()
    };
    view.settings.update(cx, |settings, cx| {
        settings.show_plugins(cx);
        settings.know_plugins(Ok(list), Vec::new(), cx);
        match page {
            "plugin" | "plugin-fault" => {
                let asked = settings.open_plugin("tickets", cx).unwrap_or_default();
                settings.plugin_answers(asked, Ok(own()), Some(around()), window, cx);
                if page == "plugin-fault" {
                    let asked = settings.open_plugin("tickets", cx).unwrap_or_default();
                    let fault = Err("the plugin trapped: out of fuel".to_owned());
                    settings.plugin_answers(asked, fault, None, window, cx);
                }
            }
            "plugins" => {
                let said = glut::cli::plugin::up_to_date("diagrams", &"0.4.0");
                settings.say_of_plugin("diagrams", Some(Said::Well(said)), cx);
            }
            _ => {}
        }
    });
    let handling = match page {
        "plugin-add" | "plugin-wrong" | "plugin-fetch" => {
            let written = match page {
                "plugin-wrong" => "tickets",
                "plugin-fetch" => "axiomata-labs/glut-tickets",
                _ => "",
            };
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("owner/repo")
                    .default_value(written)
            });
            field.focus_handle(cx).focus(window, cx);
            Handling::Source(Sourcing {
                fetching: (page == "plugin-fetch").then_some(1),
                wrong: (page == "plugin-wrong").then(|| texts.plugin_source_wrong.to_owned()),
                read: written.to_owned(),
                _typed: cx.observe(&field, |_, _, _| {}),
                field,
            })
        }
        "plugin-offer" => Handling::Offer {
            offer: Box::new(offer()),
            update: false,
        },
        "plugin-back" => Handling::Back {
            id: "tickets".into(),
            name: "Tickets".into(),
            version: "1.1.2".into(),
        },
        "plugin-remove" => Handling::Remove {
            id: "tickets".into(),
            name: "Tickets".into(),
        },
        _ => return,
    };
    view.supply(Supplying::Plugin(handling), cx);
}

/// A real offer: only the host makes one, from a release.
fn offer() -> plugins::Offer {
    let dir = std::env::temp_dir().join(format!("glut-gui-look-plugin-{}", std::process::id()));
    let release = testing::release(&dir, "1.0.0", &["tool", "command", "files", "storage"]);
    let host = plugins::open(dir.join("plugins")).expect("the plugins");
    let offer = host.fetch(&release.display().to_string());
    std::fs::remove_dir_all(dir).ok();
    offer.expect("an offer")
}

fn listed() -> Vec<Shown> {
    let ours = |repo: &str| Source::GitHub {
        owner: "axiomata-labs".into(),
        repo: repo.into(),
    };
    let one = |id: &str, name: &str, about: &str, rights: &[&str], source, version: &str| {
        let manifest = serde_json::json!({
            "id": id, "name": name, "version": version, "app": "glut", "interface": "0.1.0",
            "description": about, "rights": rights, "sha256": "",
        });
        let state = serde_json::json!({
            "source": source, "current": version, "enabled": true, "granted": rights,
        });
        Shown {
            installed: Installed {
                manifest: serde_json::from_value(manifest).expect("a manifest"),
                state: serde_json::from_value(state).expect("a state"),
            },
            allowed: Vec::new(),
        }
    };
    let own = Source::Folder {
        path: "/Users/mia/glut-diagrams".into(),
    };
    let mut diagrams = one(
        "diagrams",
        "Diagrams",
        "Draws what the agent describes as a diagram.",
        &["storage"],
        own,
        "0.4.0",
    );
    diagrams.installed.state.enabled = false;
    let mut tickets = one(
        "tickets",
        "Tickets",
        "Reads and writes the tickets of your tracker.",
        &["tool", "command", "storage"],
        ours("glut-tickets"),
        "1.2.0",
    );
    let state = &mut tickets.installed.state;
    state.previous = Some("1.1.2".parse().expect("a version"));
    state.available = Some("1.3.0".parse().expect("a version"));
    state.auto_update = true;
    state.granted.retain(|right| right != "command");
    tickets.allowed = vec!["Bash(gh issue *)".into(), "Bash(gh pr view *)".into()];
    vec![diagrams, tickets]
}

fn around() -> Around {
    let tool = |name: &str, about: &str| format!("  · plugin__tickets__{name}: {about}");
    Around {
        tools: vec![
            tool("find", "Finds tickets by their words"),
            tool("write", "Writes a new ticket"),
        ],
        log: vec!["tickets: Info: 14 tickets read".into()],
    }
}

/// A page with every block there is.
fn own() -> ui::Page {
    let node = |parent, block| ui::Node { parent, block };
    let button = |id: &str, label: &str, primary| {
        ui::Block::Button(ui::Button {
            id: id.into(),
            label: label.into(),
            primary,
        })
    };
    let text = |words: &str| ui::Block::Text(words.into());
    let field = |id: &str, label: &str, value: &str| {
        ui::Block::Field(ui::Field {
            id: id.into(),
            label: label.into(),
            value: value.into(),
            placeholder: "https://tickets.example.com".into(),
        })
    };
    ui::Page {
        nodes: vec![
            node(None, ui::Block::Card("Your tracker".into())),
            node(Some(0), field("address", "Address", "")),
            node(
                Some(0),
                ui::Block::Choice(ui::Choice {
                    id: "project".into(),
                    label: "Project".into(),
                    options: vec!["Nordlicht".into(), "Website".into()],
                    chosen: Some(0),
                }),
            ),
            node(
                Some(0),
                ui::Block::Switch(ui::Switch {
                    id: "closed".into(),
                    label: "Closed tickets too".into(),
                    on: true,
                }),
            ),
            node(Some(0), ui::Block::Row),
            node(Some(4), button("keep", "Keep", true)),
            node(Some(4), button("try", "Try it", false)),
            node(None, ui::Block::Card("Read last".into())),
            node(Some(7), ui::Block::List),
            node(Some(8), text("NL-214  The upload breaks off")),
            node(Some(8), text("NL-209  Sort the list by date")),
            node(Some(7), ui::Block::Note("14 tickets, a minute ago".into())),
        ],
    }
}
