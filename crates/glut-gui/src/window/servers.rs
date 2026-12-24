//! The MCP servers from the window: listed in the settings, added by an address or a command, signed in to, allowed
//! where they are a project's, started anew. What is done to one is done by `glut_app::mcp`, in every running session
//! it belongs to; what each step holds is [`crate::supply`]'s.

use glut::mcp::State;
use glut::mcp::config::{self, ServerConfig};
use glut::mcp::line;
use glut_app::mcp::{self, Reach, SecretFor, Signs, Step};
use glut_app::session::Report;
use glut_app::text::{self, Tone};
use glut_app::tr;
use gpui_kit::component::input::InputState;
use gpui_kit::*;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use super::{GlutWindow, PageKind, Stage};
use crate::settings::{AskedServer, Said, Server};
use crate::supply::{self, Naming, Secreting, Signing, SigningIn, Supplying, Whose};
use crate::texts::{fill, t};

type Reports = mpsc::UnboundedSender<Report>;

impl GlutWindow {
    /// What a command about a server reaches: every running session that was given the owner's servers, the one in the
    /// window first.
    fn reach(&self) -> Reach {
        let folder = match &self.stage {
            Stage::Talking(live) => Some(live.parts.config.cwd.clone()),
            _ => None,
        };
        let sessions = self
            .each_live()
            // A helper with a copy of its own was given none.
            .filter(|live| !self.team.in_copy(live.seat.id))
            .map(|live| {
                let servers = live.parts.tools.servers().clone();
                (live.parts.config.cwd.clone(), servers)
            })
            .collect();
        Reach {
            home: self.home.clone(),
            folder,
            sessions,
        }
    }

    /// Reads the servers anew, for the settings.
    pub(super) fn list_servers(&mut self, cx: &mut Context<Self>) {
        let reach = self.reach();
        let list = cx.background_spawn(async move {
            let known = mcp::known(&reach)?;
            let project = mcp::project_unread(&reach);
            // It may take its time: the secret store is asked.
            let keys = glut::mcp::Keys::owner(&reach.home).unwrap_or_default();
            let servers = known.into_iter().map(|known| Server {
                signs: match known.state {
                    // Not the owner's to use yet: nothing is looked up for it.
                    Some(State::Refused) => Signs::Nothing,
                    _ => mcp::signs(&keys, &known.entry),
                },
                entry: known.entry,
                state: known.state,
            });
            Ok((servers.collect(), project))
        });
        cx.spawn(async move |this, cx| {
            let list = list.await;
            this.update(cx, |view, cx| {
                view.settings
                    .update(cx, |settings, cx| settings.know_servers(list, cx));
            })
            .ok();
        })
        .detach();
    }

    /// The settings, with the servers in sight.
    fn show_servers(&mut self, cx: &mut Context<Self>) {
        self.settings
            .update(cx, |settings, cx| settings.show_servers(cx));
        self.turn_to(PageKind::Settings, cx);
        self.list_servers(cx);
    }

    /// `/mcp`: the servers in the settings; a word after it does what the terminal's does.
    pub(super) fn mcp(&mut self, rest: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let (verb, rest) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let rest = rest.trim();
        let name = || {
            rest.split_whitespace()
                .next()
                .unwrap_or_default()
                .to_owned()
        };
        let asked: fn(String) -> AskedServer = match verb {
            "" | "list" => {
                self.show_servers(cx);
                return Ok(());
            }
            "add" if rest.is_empty() => {
                self.name_server(None, cx);
                return Ok(());
            }
            "add" => {
                let (name, what) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                let server = mcp::read(what, None).ok_or_else(|| tr!(mcp_usage).to_owned())?;
                return self.begin_server(name, &server, cx);
            }
            "login" => AskedServer::SignIn,
            "logout" => AskedServer::SignOut,
            "allow" => AskedServer::Allow,
            "restart" => AskedServer::Restart,
            "remove" => AskedServer::Remove,
            _ => return Err(tr!(mcp_usage).to_owned()),
        };
        if rest.is_empty() {
            // Which one is picked where they stand.
            self.show_servers(cx);
            return Ok(());
        }
        let name = name();
        let known = mcp::known(&self.reach())?;
        if !known.iter().any(|known| known.entry.name == name) {
            return Err(tr!(mcp_no_server, name = name));
        }
        self.do_server(asked(name), cx)
    }

    /// What the owner chose in the settings.
    pub(super) fn asked_of_server(&mut self, asked: AskedServer, cx: &mut Context<Self>) {
        let name = match &asked {
            AskedServer::Servers => return self.list_servers(cx),
            AskedServer::Add => String::new(),
            AskedServer::Change(name)
            | AskedServer::SignIn(name)
            | AskedServer::SignOut(name)
            | AskedServer::Allow(name)
            | AskedServer::Restart(name)
            | AskedServer::Remove(name) => name.clone(),
        };
        if let Err(reason) = self.do_server(asked, cx) {
            self.tell_server(&name, Some(Said::Wrong(text::clean(&reason))), cx);
        }
    }

    fn do_server(&mut self, asked: AskedServer, cx: &mut Context<Self>) -> Result<(), String> {
        match asked {
            AskedServer::Servers => self.list_servers(cx),
            AskedServer::Add => self.name_server(None, cx),
            AskedServer::Change(name) => {
                let servers = config::owner(&self.home).map_err(|err| err.to_string())?;
                let server = servers.into_iter().find(|entry| entry.name == name);
                let server = server.ok_or_else(|| tr!(mcp_not_owners, name = name))?;
                self.name_server(Some((name, server.config)), cx);
            }
            AskedServer::SignIn(name) => {
                mcp::signs_in(&self.reach(), &name)?;
                self.sign_in_to_server(name, cx);
            }
            AskedServer::SignOut(name) => {
                mcp::signs_in(&self.reach(), &name)?;
                self.supply(Supplying::SignOutOfServer(name), cx);
            }
            AskedServer::Allow(name) => {
                let asked = mcp::asking(&self.reach(), &name)?;
                self.supply(Supplying::Allow(Box::new(asked)), cx);
            }
            AskedServer::Restart(name) => {
                let again = name.clone();
                self.server_does(&name, cx, move |reach, reports| {
                    mcp::restart(reach, &again, reports);
                });
            }
            AskedServer::Remove(name) => self.supply(Supplying::RemoveServer(name), cx),
        }
        Ok(())
    }

    /// Says under the server's row what came of it.
    fn tell_server(&mut self, name: &str, said: Option<Said>, cx: &mut Context<Self>) {
        self.settings
            .update(cx, |settings, cx| settings.say_of_server(name, said, cx));
    }

    /// Does something to server `name` beside the window, and says what came of it.
    fn server_does(
        &mut self,
        name: &str,
        cx: &mut Context<Self>,
        does: impl FnOnce(Reach, Reports),
    ) {
        let (reports, mut came) = mpsc::unbounded_channel();
        {
            let _inside = self.runtime.enter();
            does(self.reach(), reports);
        }
        self.tell_server(name, Some(Said::Trying), cx);
        self.list_servers(cx);
        let nth = crate::asks::number();
        self.server_acts.insert(name.to_owned(), nth);
        let name = name.to_owned();
        cx.spawn(async move |this, cx| {
            let (mut noted, mut stands) = (None, None);
            while let Some(report) = came.recv().await {
                match report {
                    Report::Mcp(Step::Note(words, tone)) => noted = Some((words, tone)),
                    Report::Mcp(Step::Stands { state, .. }) => stands = Some(state),
                    _ => {}
                }
            }
            this.update(cx, |view, cx| {
                // Something else was done to it meanwhile: the last word on it is that one's.
                if view.server_acts.get(&name) == Some(&nth) {
                    view.server_did(&name, stands, noted, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// It is done: the server `stands` like this now, or only this was `noted`.
    fn server_did(
        &mut self,
        name: &str,
        stands: Option<State>,
        noted: Option<(String, Tone)>,
        cx: &mut Context<Self>,
    ) {
        let texts = t();
        let wants = matches!(stands, Some(State::SignIn));
        let said = match (stands, noted) {
            (Some(State::Connected { tools }), _) => {
                Some(Said::Well(fill(texts.server_connected, &[("n", &tools)])))
            }
            (Some(State::Failed(reason)), _) => {
                Some(Said::Wrong(text::sentence(&text::clean(&reason))))
            }
            (Some(State::SignIn), _) => Some(Said::Heed(texts.server_wants.to_owned())),
            (_, Some((words, tone))) => {
                let words = text::sentence(&text::clean(&words));
                Some(match tone {
                    Tone::Fault => Said::Wrong(words),
                    Tone::Heed => Said::Heed(words),
                    _ => Said::Well(words),
                })
            }
            _ => None,
        };
        // Begun in the conversation, it is told there, too.
        if self.page != PageKind::Settings
            && let Some(said) = &said
        {
            let (words, tone) = match said {
                Said::Trying => (texts.server_connects, Tone::Quiet),
                Said::Well(words) => (words.as_str(), Tone::Fine),
                Said::Heed(words) => (words.as_str(), Tone::Heed),
                Said::Wrong(words) => (words.as_str(), Tone::Fault),
            };
            // Where to sign in from here.
            let words = match wants {
                true => text::sentence(&tr!(mcp_wants_note, name = name)),
                false => format!("{name}: {words}"),
            };
            self.say(words, tone);
        }
        self.tell_server(name, said, cx);
        self.list_servers(cx);
        // One just added goes on to its sign-in — where the owner sees the servers and does nothing else: a dialog
        // never comes between them and what they write. Nothing opens before their press there.
        let watched = self.page == PageKind::Settings
            && self.settings.read(cx).shows_servers()
            && !self.behind_dialog(cx);
        if wants && watched && mcp::signs_in(&self.reach(), name).is_ok() {
            self.sign_in_to_server(name.to_owned(), cx);
        }
        cx.notify();
    }

    /// Asks for a server's name and its address or command — or, `of` one that is there, for another of these.
    fn name_server(&mut self, of: Option<(String, ServerConfig)>, cx: &mut Context<Self>) {
        self.in_window(cx, move |view, window, cx| {
            let stands = of
                .as_ref()
                .map(|(_, server)| line::shown(server))
                .unwrap_or_default();
            let name = cx.new(|cx| InputState::new(window, cx).placeholder("notion"));
            let what = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("https://mcp.notion.com/mcp")
                    .default_value(stands)
            });
            let _typed = [&name, &what].map(|field| {
                cx.observe(field, |view: &mut Self, _, cx| {
                    if let Some(Supplying::Server(naming)) = &mut view.supplying {
                        naming.typed(cx);
                    }
                })
            });
            let naming = Naming {
                read: String::new(),
                of,
                name,
                what,
                wrong: None,
                _typed,
            };
            view.supply(Supplying::Server(Box::new(naming)), cx);
        });
    }

    /// The server as it was named and addressed: kept and connected, or what is wrong with it.
    pub(super) fn take_server(&mut self, cx: &mut Context<Self>) {
        let Some(Supplying::Server(naming)) = &self.supplying else {
            return;
        };
        let began = naming.of.as_ref().map(|(_, server)| server.clone());
        let named = supply::server(&naming.of, &naming.written(cx));
        let done = named.and_then(|(name, server)| {
            let Some(began) = began else {
                return self.begin_server(&name, &server, cx);
            };
            let (mut result, again) = (Ok(()), name.clone());
            self.server_does(&name, cx, |reach, reports| {
                result = mcp::change(reach, &again, &began, &server, reports);
            });
            if result.is_err() {
                self.tell_server(&name, None, cx);
            }
            result
        });
        match (done, &mut self.supplying) {
            (Ok(()), _) => self.drop_supply(cx),
            (Err(reason), Some(Supplying::Server(naming))) => {
                naming.refuse(text::clean(&reason), cx);
                cx.notify();
            }
            _ => {}
        }
    }

    /// Keeps a new server and connects it.
    fn begin_server(
        &mut self,
        name: &str,
        server: &ServerConfig,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let mut result = Ok(());
        self.server_does(name, cx, |reach, reports| {
            result = mcp::begin_with(reach, name, server, reports);
        });
        if result.is_err() {
            self.tell_server(name, None, cx);
        }
        result
    }

    /// The owner's yes to the project's server that is asked about: this very one.
    pub(super) fn take_allowed(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.supplying, Some(Supplying::Allow(_))) {
            return;
        }
        if let Some(Supplying::Allow(asked)) = self.supplying.take() {
            let name = asked.entry.name.clone();
            self.server_does(&name, cx, move |reach, reports| {
                mcp::allow(reach, *asked, reports);
            });
        }
        self.keys_back(cx);
        cx.notify();
    }

    pub(super) fn sign_out_of_server(&mut self, name: String, cx: &mut Context<Self>) {
        self.drop_supply(cx);
        let gone = name.clone();
        self.server_does(&name, cx, move |reach, reports| {
            mcp::logout(reach, &gone, reports);
        });
    }

    pub(super) fn remove_server(&mut self, name: String, cx: &mut Context<Self>) {
        self.drop_supply(cx);
        let gone = name.clone();
        self.server_does(&name, cx, move |reach, reports| {
            mcp::remove(reach, &gone, reports);
        });
    }

    /// Signs in to server `name`: prepared at once, the browser opened on the owner's word alone.
    pub(super) fn sign_in_to_server(&mut self, name: String, cx: &mut Context<Self>) {
        self.tell_server(&name, None, cx);
        let server = name.clone();
        self.server_steps(name, false, cx, move |reach, reports| {
            mcp::login(reach, &server, reports)
        });
    }

    /// The dialog of server `name`'s sign-in, which `begins` starts; `joins`: there is nothing left but to connect.
    fn server_steps(
        &mut self,
        name: String,
        joins: bool,
        cx: &mut Context<Self>,
        begins: impl FnOnce(Reach, Reports) -> Option<AbortHandle> + 'static,
    ) {
        self.in_window(cx, move |view, window, cx| {
            let field = cx.new(|cx| InputState::new(window, cx).placeholder("http://127.0.0.1:…"));
            let _typed = cx.observe(&field, |_, _, cx| cx.notify());
            let (reports, mut came) = mpsc::unbounded_channel();
            let task = {
                let _inside = view.runtime.enter();
                begins(view.reach(), reports)
            };
            let _carry = cx.spawn(async move |this, cx| {
                while let Some(report) = came.recv().await {
                    let Report::Mcp(step) = report else { continue };
                    if this.update(cx, |view, cx| view.signing(step, cx)).is_err() {
                        return;
                    }
                }
                this.update(cx, |view, cx| view.signed(cx)).ok();
            });
            let signing = SigningIn {
                id: name.clone(),
                name,
                whose: Whose::Server { joins },
                signing: Signing::Preparing,
                welcome: None,
                tokens: None,
                paste: None,
                field,
                _typed,
                task,
                _carry,
            };
            view.supply(Supplying::SignIn(signing), cx);
        });
    }

    /// The sign-in to a server goes on.
    pub(super) fn server_signing(&mut self, step: Step, cx: &mut Context<Self>) {
        let texts = t();
        let Some(Supplying::SignIn(sign_in)) = &mut self.supplying else {
            return;
        };
        match step {
            Step::AskToken {
                name,
                host,
                registered_only,
            } => {
                let about = if registered_only {
                    texts.server_token_registered
                } else {
                    texts.server_token_about
                };
                let about = fill(about, &[("name", &name), ("host", &host)]);
                self.ask_secret(SecretFor::Token { name }, about, cx);
            }
            Step::AskClientSecret { name, client } => {
                let client = text::clean(&client);
                let about = fill(texts.server_client_about, &[("client", &client)]);
                self.ask_secret(SecretFor::ClientSecret { name }, about, cx);
            }
            Step::Stands { state, .. } => {
                sign_in.signing = match state {
                    State::Connected { tools } => {
                        Signing::Done(fill(texts.server_connected, &[("n", &tools)]))
                    }
                    State::Failed(reason) => Signing::Failed(text::sentence(&reason)),
                    _ => Signing::Failed(texts.server_still_wants.to_owned()),
                };
            }
            // Before it is over, a note says what the dialog does itself; one that ends it stands for the end.
            Step::Note(words, _) => sign_in.welcome = Some(text::sentence(&words)),
            _ => {}
        }
    }

    /// The sign-in to a server ended without a word of how the server stands: what was noted last says why.
    pub(super) fn server_signed(sign_in: &mut SigningIn) {
        let last = sign_in.welcome.take();
        if matches!(sign_in.signing, Signing::Preparing | Signing::At { .. }) {
            let last = last.unwrap_or_else(|| t().sign_in_ended.to_owned());
            sign_in.signing = Signing::Failed(last);
        }
    }

    /// Asks for a server's token, or the secret of the owner's client, hidden.
    fn ask_secret(&mut self, purpose: SecretFor, about: String, cx: &mut Context<Self>) {
        self.in_window(cx, move |view, window, cx| {
            let field = cx.new(|cx| InputState::new(window, cx).masked(true));
            let _typed = cx.observe(&field, |view: &mut Self, _, cx| {
                if let Some(Supplying::Secret(secret)) = &mut view.supplying {
                    secret.wrong = None;
                }
                cx.notify();
            });
            let secret = Secreting {
                purpose,
                about,
                field,
                wrong: None,
                _typed,
            };
            view.supply(Supplying::Secret(Box::new(secret)), cx);
        });
    }

    /// The token or secret as it was typed: kept, and the server connected or its sign-in begun with it.
    pub(super) fn take_secret(&mut self, cx: &mut Context<Self>) {
        let Some(Supplying::Secret(secret)) = &mut self.supplying else {
            return;
        };
        let typed = secret.field.read(cx).value().trim().to_owned();
        let (name, token) = match &secret.purpose {
            SecretFor::Token { name } => (name.clone(), true),
            SecretFor::ClientSecret { name } => (name.clone(), false),
            SecretFor::Key { .. } => return,
        };
        let wrong = if typed.is_empty() && token {
            Some(t().server_token_missing.to_owned())
        } else if typed.chars().any(|c| c.is_control() || c.is_whitespace()) {
            Some(text::sentence(tr!(secret_odd)))
        } else {
            None
        };
        if wrong.is_some() {
            secret.wrong = wrong;
            return cx.notify();
        }
        let purpose = secret.purpose.clone();
        self.server_steps(name, token, cx, move |reach, reports| {
            mcp::secret_given(reach, purpose, typed, reports)
        });
    }

    /// The owner is done with server `name`'s sign-in.
    pub(super) fn after_server(&mut self, said: Option<String>, cx: &mut Context<Self>) {
        let Some(Supplying::SignIn(sign_in)) = &self.supplying else {
            return;
        };
        let name = sign_in.name.clone();
        self.supplying = None;
        self.keys_back(cx);
        if let Some(said) = said {
            if self.page != PageKind::Settings {
                self.say(format!("{name}: {said}"), Tone::Fine);
            }
            self.tell_server(&name, Some(Said::Well(said)), cx);
        }
        self.list_servers(cx);
        cx.notify();
    }
}
