//! The MCP servers' pages with samples: the settings' list and each dialog.

use std::path::Path;

use glut::mcp::State;
use glut::mcp::config::{Origin, ServerEntry};
use glut_app::mcp::{self, Asking, SecretFor, Signs};
use glut_app::tr;
use gpui_kit::component::input::InputState;
use gpui_kit::*;

use super::super::{GlutWindow, PageKind};
use crate::settings::{Said, Server};
use crate::supply::{Naming, Secreting, Signing, SigningIn, Supplying, Whose};
use crate::texts::fill;

/// The pages of this file.
pub(super) const PAGES: [&str; 9] = [
    "servers",
    "no-servers",
    "server-add",
    "server-wrong",
    "server-change",
    "server-allow",
    "server-token",
    "server-sign-in",
    "server-done",
];

pub(super) fn pose(
    view: &mut GlutWindow,
    page: &str,
    project: &Path,
    window: &mut Window,
    cx: &mut Context<GlutWindow>,
) {
    let texts = crate::texts::t();
    let mut field = |words: &str, masked: bool, cx: &mut Context<GlutWindow>| {
        let field = cx.new(|cx| {
            let hint = if masked {
                ""
            } else {
                "https://mcp.notion.com/mcp"
            };
            let field = InputState::new(window, cx).placeholder(hint);
            field.masked(masked).default_value(words.to_owned())
        });
        field.focus_handle(cx).focus(window, cx);
        field
    };
    view.page = PageKind::Settings;
    let list = if page == "no-servers" {
        Vec::new()
    } else {
        listed()
    };
    view.settings.update(cx, |settings, cx| {
        settings.show_servers(cx);
        settings.know_servers(Ok((list, None)), cx);
        let up = fill(texts.server_connected, &[("n", &14)]);
        settings.say_of_server("notion", (page == "servers").then_some(Said::Well(up)), cx);
    });
    let supplying = match page {
        "server-add" | "server-wrong" | "server-change" => {
            let change = page == "server-change";
            let line = "GITHUB_TOKEN=secret npx -y @modelcontextprotocol/server-github";
            let server = mcp::read(line, None).expect("a server");
            let what = match page {
                "server-change" => glut::mcp::line::shown(&server),
                "server-wrong" => "TOKEN=1".to_owned(),
                _ => String::new(),
            };
            let name = field(if change { "" } else { "notion" }, false, cx);
            let what = field(&what, false, cx);
            Some(Supplying::Server(Box::new(Naming {
                of: change.then(|| ("github".to_owned(), server)),
                _typed: [&name, &what].map(|field| cx.observe(field, |_, _, _| {})),
                name,
                what,
                wrong: (page == "server-wrong").then(|| texts.server_unread.to_owned()),
                read: String::new(),
            })))
        }
        "server-allow" => Some(Supplying::Allow(Box::new(Asking {
            folder: project.to_owned(),
            entry: entry(
                "database",
                "DATABASE_URL=postgres://localhost/nordlicht LOG_LEVEL=warn npx -y some-database-server --read-only",
                Origin::Project,
            ),
        }))),
        "server-token" => {
            let field = field("", true, cx);
            let of = [("name", &"linear"), ("host", &"mcp.linear.app")];
            let about = of.map(|(name, value)| (name, value as &dyn std::fmt::Display));
            Some(Supplying::Secret(Box::new(Secreting {
                purpose: SecretFor::Token {
                    name: "linear".into(),
                },
                about: fill(texts.server_token_about, &about),
                _typed: cx.observe(&field, |_, _, _| {}),
                field,
                wrong: None,
            })))
        }
        "server-sign-in" | "server-done" => {
            let field = field("", false, cx);
            Some(Supplying::SignIn(SigningIn {
                id: "notion".into(),
                name: "notion".into(),
                whose: Whose::Server { joins: false },
                signing: if page == "server-done" {
                    Signing::Done(fill(texts.server_connected, &[("n", &14)]))
                } else {
                    Signing::At {
                        address:
                            "https://mcp.notion.com/authorize?response_type=code&client_id=sample"
                                .into(),
                        opened: false,
                    }
                },
                welcome: None,
                tokens: Some("api.notion.com".into()),
                paste: None,
                _typed: cx.observe(&field, |_, _, _| {}),
                field,
                task: None,
                _carry: Task::ready(()),
            }))
        }
        _ => None,
    };
    if let Some(supplying) = supplying {
        view.supply(supplying, cx);
    }
}

fn entry(name: &str, line: &str, origin: Origin) -> ServerEntry {
    ServerEntry {
        name: name.into(),
        origin,
        config: mcp::read(line, None).expect("a server"),
    }
}

fn listed() -> Vec<Server> {
    let one = |name, line, origin, state, signs| Server {
        entry: entry(name, line, origin),
        state,
        signs,
    };
    let up = |tools| Some(State::Connected { tools });
    let (own, theirs) = (Origin::Owner, Origin::Project);
    vec![
        one(
            "database",
            "npx -y some-database-server --read-only",
            theirs,
            Some(State::Refused),
            Signs::Never,
        ),
        one(
            "files",
            "uvx mcp-server-files /Users/mia/Documents",
            own,
            Some(State::Failed(tr!(mcp_no_program, program = "uvx"))),
            Signs::Never,
        ),
        one(
            "linear",
            "https://mcp.linear.app/mcp",
            own,
            Some(State::SignIn),
            Signs::Nothing,
        ),
        one(
            "notion",
            "https://mcp.notion.com/mcp",
            own,
            up(14),
            Signs::Browser,
        ),
    ]
}
