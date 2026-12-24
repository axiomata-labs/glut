//! The section of the MCP servers: a row for each — what it is, how it stands and what it is signed in with — with the
//! key for what it waits for and a menu of the rest. What is chosen here the window does ([`AskedServer`]).

use std::collections::BTreeMap;

use glut::mcp::config::{Origin, ServerConfig, ServerEntry};
use glut::mcp::{State, line};
use glut_app::mcp::Signs;
use glut_app::text;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use schimmer::parts::{
    Badge, BadgeTone, Card, Divider, DropdownKey, Key, MenuItem, Notice, NoticeTone, SettingRow,
    grown,
};

use super::{Said, Section, SettingsPage};
use crate::texts::{fill, t};

/// The longest command line or address a row shows, characters: the whole of it stands where it is changed.
const MOST_CHARS: usize = 90;

/// What the owner wants done with their MCP servers; the name is a server's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskedServer {
    /// The servers came in sight: they are read anew.
    Servers,
    Add,
    Change(String),
    SignIn(String),
    SignOut(String),
    /// The project's server may start.
    Allow(String),
    Restart(String),
    Remove(String),
}

impl EventEmitter<AskedServer> for SettingsPage {}

/// A server as the page lists it.
#[derive(Debug, Clone)]
pub struct Server {
    pub entry: ServerEntry,
    /// How it stands in the session in the window; `None`: it is in none.
    pub state: Option<State>,
    pub signs: Signs,
}

/// The servers, once read, and what came of what was done to one.
#[derive(Default)]
pub(super) struct Servers {
    list: Option<Result<Vec<Server>, String>>,
    /// Why the project's file cannot be read: the owner's servers stand all the same.
    project: Option<String>,
    /// By the server's name; `""` for what is said of one that is gone.
    said: BTreeMap<String, Said>,
}

impl SettingsPage {
    /// The servers as they were read, and why the project's could not be.
    pub fn know_servers(
        &mut self,
        read: Result<(Vec<Server>, Option<String>), String>,
        cx: &mut Context<Self>,
    ) {
        let (list, project) = match read {
            Ok((list, project)) => (Ok(list), project),
            Err(reason) => (Err(reason), None),
        };
        (self.servers.list, self.servers.project) = (Some(list), project);
        cx.notify();
    }

    /// Whether the servers are what the settings show.
    pub fn shows_servers(&self) -> bool {
        self.section == Section::Servers
    }

    /// What came of something done to server `name`; `None` takes it away. What is said of one that is not listed (any
    /// more) stands over the list.
    pub fn say_of_server(&mut self, name: &str, said: Option<Said>, cx: &mut Context<Self>) {
        match said {
            Some(said) => self.servers.said.insert(name.to_owned(), said),
            None => self.servers.said.remove(name),
        };
        cx.notify();
    }

    pub fn show_servers(&mut self, cx: &mut Context<Self>) {
        self.section = Section::Servers;
        cx.notify();
    }

    #[cfg(test)]
    pub fn said_of_server(&self, name: &str) -> Option<Said> {
        self.servers.said.get(name).cloned()
    }

    /// The servers listed, each with how it stands.
    #[cfg(test)]
    pub fn servers_listed(&self) -> Vec<(String, Option<State>)> {
        let listed = self.servers.list.iter().flatten().flatten();
        listed
            .map(|server| (server.entry.name.clone(), server.state.clone()))
            .collect()
    }

    pub(super) fn server_cards(&self, cx: &mut Context<Self>) -> Vec<Card> {
        let texts = t();
        let card = Card::new().title(Section::Servers.name());
        let list = match &self.servers.list {
            // It takes a moment: nothing is said that would only flash up.
            None => return vec![card],
            Some(Err(reason)) => {
                let said = Notice::new("servers-unread", NoticeTone::Danger, texts.servers_unread)
                    .text(text::clean(reason));
                return vec![card.child(said)];
            }
            Some(Ok(list)) => list,
        };
        let listed = |name: &str| list.iter().any(|server| server.entry.name == name);
        let mut card = card;
        for (name, said) in &self.servers.said {
            if !listed(name) {
                card = card.child(self.server_said(name, said, cx));
            }
        }
        if let Some(reason) = &self.servers.project {
            let title = texts.servers_project_unread;
            card = card.child(
                Notice::new("servers-project-unread", NoticeTone::Warning, title)
                    .text(text::clean(reason)),
            );
        }
        for server in list {
            card = card
                .child(self.server_row(server, cx))
                .child(Divider::new());
        }
        let add = Key::new("server-add", texts.server_add)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(AskedServer::Add)));
        let (title, about) = if list.is_empty() {
            (texts.servers_none, texts.servers_about)
        } else {
            (texts.server_more, texts.server_add_about)
        };
        vec![card.child(SettingRow::new(title).detail(about).control(add))]
    }

    fn server_row(&self, server: &Server, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let texts = t();
        let name = &server.entry.name;
        let (menu, does): (Vec<MenuItem>, Vec<AskedServer>) = choices(server).into_iter().unzip();
        let page = cx.entity().downgrade();
        let menu = (!menu.is_empty()).then(|| {
            DropdownKey::new(SharedString::from(format!("server-{name}")), "", menu)
                .icon(IconName::Ellipsis)
                .bare()
                .wordless(fill(texts.provider_menu, &[("name", name)]))
                .quiet()
                .small()
                .on_take(move |at, _, cx| {
                    if let Some(asked) = does.get(at).cloned() {
                        page.update(cx, |_, cx| cx.emit(asked)).ok();
                    }
                })
        });
        // What it waits for, one press away.
        let next = waits_for(server).map(|(label, asked)| {
            Key::new(SharedString::from(format!("server-next-{name}")), label)
                .small()
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(asked.clone())))
        });
        let badge = match server.state {
            Some(State::Failed(_)) => Some((texts.server_failed, BadgeTone::Grave)),
            Some(State::SignIn) => Some((texts.server_signs_in, BadgeTone::Warn)),
            Some(State::Refused) => Some((texts.server_not_allowed, BadgeTone::Warn)),
            _ => None,
        };
        let badge = badge.map(|(label, tone)| Badge::new(label).tone(tone));
        let row = SettingRow::new(name.clone()).detail(about(server)).control(
            h_flex()
                .items_center()
                .gap(grown(8.))
                .children(badge)
                .children(next)
                .children(menu),
        );
        let said = self.servers.said.get(name);
        let said = said.map(|said| self.server_said(name, said, cx).into_any_element());
        let why = match &server.state {
            Some(State::Failed(reason)) if said.is_none() => Some(
                Notice::new(
                    SharedString::from(format!("server-failed-{name}")),
                    NoticeTone::Danger,
                    text::sentence(&text::clean(reason)),
                )
                .into_any_element(),
            ),
            _ => None,
        };
        v_flex()
            .w_full()
            .gap(grown(8.))
            .child(row)
            .children(said.or(why))
    }

    /// What came of what was done to server `name`, to be closed once it is read.
    fn server_said(&self, name: &str, said: &Said, cx: &mut Context<Self>) -> Notice {
        let id = SharedString::from(format!("server-said-{name}"));
        let (tone, words) = match said {
            Said::Trying => return Notice::new(id, NoticeTone::Info, t().server_connects),
            Said::Well(words) => (NoticeTone::Success, words),
            Said::Heed(words) => (NoticeTone::Warning, words),
            Said::Wrong(words) => (NoticeTone::Danger, words),
        };
        let name = name.to_owned();
        let close =
            cx.listener(move |page, _: &ClickEvent, _, cx| page.say_of_server(&name, None, cx));
        Notice::new(id, tone, words.clone()).closable(t().close, close)
    }
}

/// The lines under a server's name: what it is, then how it stands.
fn about(server: &Server) -> String {
    let texts = t();
    let what = text::clean(&line::named(&server.entry.config));
    let what = if what.chars().count() > MOST_CHARS {
        let head: String = what.chars().take(MOST_CHARS).collect();
        format!("{} …", head.trim_end())
    } else {
        what
    };
    let stands = match &server.state {
        Some(State::Starting) => texts.server_connects.to_owned(),
        Some(State::Connected { tools }) => fill(texts.server_tools, &[("n", tools)]),
        // Its badge and its notice say it.
        Some(State::SignIn | State::Failed(_) | State::Refused) => String::new(),
        None => texts.server_next.to_owned(),
    };
    let signed = match server.signs {
        Signs::Browser => texts.signed_in,
        Signs::Token => texts.server_token,
        Signs::Header => texts.server_header,
        Signs::Never | Signs::Nothing => "",
    };
    let origin = match server.entry.origin {
        Origin::Project => texts.server_project,
        Origin::Owner => "",
    };
    let said = [origin, &stands, signed].map(str::to_owned);
    let said: Vec<String> = said.into_iter().filter(|part| !part.is_empty()).collect();
    if said.is_empty() {
        return what;
    }
    format!("{what}\n{}", said.join(" · "))
}

/// Whether one can sign in to it, as far as its entry tells.
fn hosted(server: &Server) -> bool {
    matches!(server.entry.config, ServerConfig::Http { .. }) && server.signs != Signs::Header
}

/// What the server waits for, and the word of its key.
fn waits_for(server: &Server) -> Option<(&'static str, AskedServer)> {
    let (texts, name) = (t(), server.entry.name.clone());
    match server.state {
        Some(State::Refused) => Some((texts.server_allow, AskedServer::Allow(name))),
        Some(State::SignIn) if hosted(server) => Some((texts.sign_in, AskedServer::SignIn(name))),
        Some(State::Failed(_)) => Some((texts.server_restart, AskedServer::Restart(name))),
        _ => None,
    }
}

/// The rest that can be done to it, as its menu names it.
fn choices(server: &Server) -> Vec<(MenuItem, AskedServer)> {
    let texts = t();
    let name = || server.entry.name.clone();
    let mut items = Vec::new();
    let next = waits_for(server).map(|(_, asked)| asked);
    let mut offer = |label: &'static str, asked: AskedServer| {
        if next.as_ref() != Some(&asked) {
            items.push((MenuItem::new(label), asked));
        }
    };
    // Not the owner's to use before they allowed it.
    if server.state != Some(State::Refused) {
        if hosted(server) {
            offer(texts.sign_in, AskedServer::SignIn(name()));
            if matches!(server.signs, Signs::Browser | Signs::Token) {
                offer(texts.sign_out, AskedServer::SignOut(name()));
            }
        }
        let again = if server.state.is_some() {
            texts.server_restart
        } else {
            texts.server_try
        };
        offer(again, AskedServer::Restart(name()));
    }
    if server.entry.origin == Origin::Owner {
        offer(texts.server_change, AskedServer::Change(name()));
        let remove = MenuItem::new(texts.server_remove).grave().divided();
        items.push((remove, AskedServer::Remove(name())));
    }
    items
}

#[cfg(test)]
mod tests {
    use glut::mcp::State;
    use glut::mcp::config::{Origin, ServerEntry};
    use glut_app::mcp::{self, Signs};

    use super::{AskedServer, Server, about, choices, waits_for};

    fn server(line: &str, origin: Origin, state: Option<State>, signs: Signs) -> Server {
        Server {
            entry: ServerEntry {
                name: "one".into(),
                origin,
                config: mcp::read(line, None).expect("a server"),
            },
            state,
            signs,
        }
    }

    fn asked(server: &Server) -> Vec<AskedServer> {
        choices(server)
            .into_iter()
            .map(|(_, asked)| asked)
            .collect()
    }

    #[test]
    fn a_menu_offers_what_the_server_takes_and_the_key_what_it_waits_for() {
        let name = || "one".to_owned();
        let up = Some(State::Connected { tools: 3 });
        let local = server(
            "KEY=secret npx one",
            Origin::Owner,
            up.clone(),
            Signs::Never,
        );
        assert_eq!(
            asked(&local),
            [
                AskedServer::Restart(name()),
                AskedServer::Change(name()),
                AskedServer::Remove(name()),
            ]
        );
        assert!(waits_for(&local).is_none());
        // Never what a variable holds.
        assert!(about(&local).contains("npx one") && !about(&local).contains("secret"));

        let web = "https://one.example/mcp";
        let wants = server(web, Origin::Owner, Some(State::SignIn), Signs::Browser);
        assert_eq!(waits_for(&wants).unwrap().1, AskedServer::SignIn(name()));
        assert!(!asked(&wants).contains(&AskedServer::SignIn(name())));
        assert!(asked(&wants).contains(&AskedServer::SignOut(name())));

        // The project's is the owner's to allow, to use, never to change.
        let theirs = server(web, Origin::Project, Some(State::Refused), Signs::Nothing);
        assert_eq!(waits_for(&theirs).unwrap().1, AskedServer::Allow(name()));
        assert!(asked(&theirs).is_empty());
        let theirs = server(web, Origin::Project, up, Signs::Nothing);
        assert_eq!(
            asked(&theirs),
            [AskedServer::SignIn(name()), AskedServer::Restart(name())]
        );
        let long = format!("npx {}", "a".repeat(300));
        assert!(
            about(&server(&long, Origin::Owner, None, Signs::Never))
                .chars()
                .count()
                < 200
        );
    }
}
