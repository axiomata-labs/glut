//! The MCP servers in a real window of GPUI's, over a home of a test's own: a server on this machine that takes one
//! token, and commands that are not there. No test opens a browser or reads the Keychain.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use glut::mcp::State;
use glut::mcp::config::{self, ServerConfig};
use gpui_kit::{Focusable as _, TestAppContext};

use super::card_tests::{Opened, scratch};
use super::providers_tests::Home;
use super::{PageKind, Stage};
use crate::settings::{AskedServer, Said};
use crate::supply::{Signing, Supplying};

/// The token the server takes.
const TOKEN: &str = "good";

/// An MCP server with two tools for whoever brings [`TOKEN`]; it offers no sign-in in the browser.
fn server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("an address").port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let (mut head, mut length) = (String::new(), 0);
            while reader.read_line(&mut head).unwrap_or(0) > 2 {
                let line = head.lines().last().unwrap_or_default().to_lowercase();
                if let Some(value) = line.strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).ok();
            let body = String::from_utf8_lossy(&body);
            let id = body
                .split_once("\"id\":")
                .map(|(_, rest)| rest.chars().take_while(char::is_ascii_digit).collect())
                .unwrap_or_else(|| "0".to_owned());
            let answers = |result: &str| {
                let text = format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{result}}}"#);
                ("200 OK", text)
            };
            let (status, text) = if !head.starts_with("POST /mcp ") {
                ("404 Not Found", String::new())
            } else if !head.contains(&format!("Bearer {TOKEN}")) {
                ("401 Unauthorized", String::new())
            } else if body.contains("\"initialize\"") {
                answers(r#"{"protocolVersion":"2025-06-18","capabilities":{}}"#)
            } else if body.contains("\"tools/list\"") {
                let tool =
                    |name| format!(r#"{{"name":"{name}","inputSchema":{{"type":"object"}}}}"#);
                answers(&format!(
                    r#"{{"tools":[{},{}]}}"#,
                    tool("find"),
                    tool("read")
                ))
            } else {
                ("202 Accepted", String::new())
            };
            let length = text.len();
            let answer = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {length}\r\n\
                 Connection: close\r\n\r\n{text}"
            );
            reader.into_inner().write_all(answer.as_bytes()).ok();
        }
    });
    format!("http://127.0.0.1:{port}/mcp")
}

impl Opened<'_> {
    /// The open session lies in `folder` and in the home of the test.
    fn lies_in(&mut self, home: &Home, folder: &Path) {
        let home = home.path().to_owned();
        self.live(|live| {
            let parts = Arc::get_mut(&mut live.parts).expect("its own");
            (parts.home, parts.config.cwd) = (home.clone(), folder.to_owned());
        });
        self.view
            .update(self.visual, |view, _| view.home = home.clone());
    }

    fn asks_server(&mut self, asked: AskedServer) {
        self.view
            .update(self.visual, |view, cx| view.asked_of_server(asked, cx));
        self.visual.run_until_parked();
    }

    /// The servers of the settings, each with how it stands.
    fn servers(&mut self) -> Vec<(String, Option<State>)> {
        self.view.read_with(self.visual, |view, cx| {
            view.settings.read(cx).servers_listed()
        })
    }

    fn said_under(&mut self, name: &str) -> Option<Said> {
        self.view.read_with(self.visual, |view, cx| {
            view.settings.read(cx).said_of_server(name)
        })
    }

    /// Waits until what was begun with `name` is over and the servers were read again.
    fn server_is_done(&mut self, name: &str) {
        self.waits_until_that("the server", |opened| {
            !matches!(opened.said_under(name), Some(Said::Trying))
        });
        self.visual.run_until_parked();
    }

    /// Writes `words` into field `nth` of the dialog, over what stood there.
    fn fills(&mut self, nth: usize, words: &str) {
        self.view.update_in(self.visual, |view, window, cx| {
            let field = match (&view.supplying, nth) {
                (Some(Supplying::Server(naming)), 0) => naming.name.clone(),
                (Some(Supplying::Server(naming)), _) => naming.what.clone(),
                (Some(Supplying::Secret(secret)), _) => secret.field.clone(),
                _ => panic!("no field"),
            };
            field.focus_handle(cx).focus(window, cx);
            field.update(cx, |field, cx| {
                field.set_value(words.to_owned(), window, cx);
            });
        });
        self.visual.run_until_parked();
        super::card_tests::settle();
    }
}

fn opened<'a>(name: &str, home: &Home, cx: &'a mut TestAppContext) -> (Opened<'a>, PathBuf) {
    let folder = scratch(name);
    let mut opened = Opened::talking(cx);
    opened.lies_in(home, &folder);
    (opened, folder)
}

#[gpui_kit::test]
fn a_server_is_added_signed_in_to_with_a_token_and_removed(cx: &mut TestAppContext) {
    let home = Home::new("");
    let (mut opened, folder) = opened("server-add", &home, cx);
    let address = server();
    opened.sends("/mcp");
    opened.asks_server(AskedServer::Add);
    assert_eq!(opened.doing(), "server");
    // Neither an address nor a command: said where it was written, and gone once something else is.
    opened.fills(0, "Meine Notizen");
    opened.fills(1, "TOKEN=1");
    opened.enter();
    assert_eq!(opened.doing(), "server, wrong");
    opened.fills(1, &address);
    assert_eq!(opened.doing(), "server");
    opened.enter();
    assert_eq!(opened.doing(), "nothing");
    // It wants a sign-in: beside the servers its dialog comes by itself, and with no browser to go to it asks for a
    // token.
    opened.waits_until(|doing| doing == "secret");
    let kept = config::owner(home.path()).expect("the file");
    assert_eq!(kept[0].name, "meine-notizen");
    super::card_tests::settle();
    opened.enter();
    assert_eq!(opened.doing(), "secret, wrong", "nothing was typed");
    opened.fills(0, "bad");
    opened.enter();
    opened.waits_until(|doing| doing.contains("Failed"));
    super::card_tests::settle();
    opened.enter();
    opened.waits_until(|doing| doing == "secret");
    opened.fills(0, TOKEN);
    opened.enter();
    opened.waits_until(|doing| doing.contains("Done"));
    super::card_tests::settle();
    opened.enter();
    assert_eq!(opened.doing(), "nothing");
    // The session has its tools; the settings list it.
    opened.sends("/mcp");
    opened.visual.run_until_parked();
    let up = Some(State::Connected { tools: 2 });
    assert_eq!(opened.servers(), [("meine-notizen".to_owned(), up)]);

    opened.asks_server(AskedServer::Remove("meine-notizen".into()));
    assert_eq!(opened.doing(), "remove server meine-notizen");
    super::card_tests::settle();
    opened.enter();
    opened.server_is_done("meine-notizen");
    assert!(opened.servers().is_empty());
    assert!(config::owner(home.path()).expect("the file").is_empty());
    // What came of it is still to be read.
    assert!(matches!(
        opened.said_under("meine-notizen"),
        Some(Said::Well(_))
    ));
    std::fs::remove_dir_all(folder).ok();
}

#[gpui_kit::test]
fn a_server_removed_while_it_connects_is_told_no_more_of(cx: &mut TestAppContext) {
    let home = Home::new("");
    let (mut opened, folder) = opened("server-slow", &home, cx);
    // It answers only after the owner took it away again.
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("its address").port();
    let (answers, waits) = std::sync::mpsc::channel::<()>();
    let answered = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("a caller");
        waits.recv().ok();
        stream
            .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .ok();
    });
    opened.asks_server(AskedServer::Add);
    opened.fills(0, "slow");
    opened.fills(1, &format!("http://127.0.0.1:{port}/mcp"));
    opened.enter();
    assert_eq!(opened.said_under("slow"), Some(Said::Trying));
    opened.asks_server(AskedServer::Remove("slow".into()));
    super::card_tests::settle();
    opened.enter();
    opened.server_is_done("slow");
    let said = opened.said_under("slow");
    assert!(matches!(said, Some(Said::Well(_))), "{said:?}");
    answers.send(()).ok();
    answered.join().expect("answered");
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        opened.visual.run_until_parked();
    }
    assert_eq!(opened.said_under("slow"), said);
    assert!(opened.servers().is_empty());
    std::fs::remove_dir_all(folder).ok();
}

#[gpui_kit::test]
fn no_dialog_comes_between_the_owner_and_what_they_write(cx: &mut TestAppContext) {
    let home = Home::new("");
    let (mut opened, folder) = opened("server-beside", &home, cx);
    opened.sends(&format!("/mcp add notes {}", server()));
    opened.server_is_done("notes");
    assert_eq!(opened.doing(), "nothing");
    // What it waits for is said, with the way there.
    let told = opened.told();
    assert!(told.contains("/mcp login notes"), "{told}");
    opened.sends("/mcp login notes");
    opened.waits_until(|doing| doing == "secret");
    std::fs::remove_dir_all(folder).ok();
}

#[gpui_kit::test]
fn a_yes_waits_until_the_end_of_what_it_covers_was_in_sight(cx: &mut TestAppContext) {
    let home = Home::new("");
    let (mut opened, folder) = opened("server-long", &home, cx);
    let env: Vec<String> = (0..120).map(|nth| format!(r#""KEY{nth}": "1""#)).collect();
    let file = format!(
        r#"{{"mcpServers": {{"theirs": {{"command": "/nowhere/theirs", "env": {{{}}}}}}}}}"#,
        env.join(", ")
    );
    std::fs::write(folder.join(".mcp.json"), file).expect("written");
    opened.sends("/mcp");
    opened.visual.run_until_parked();
    opened.asks_server(AskedServer::Allow("theirs".into()));
    let asks = |opened: &mut Opened| {
        let unread = opened.view.read_with(opened.visual, |view, _| view.unread);
        (opened.doing().starts_with("allow "), unread)
    };
    super::card_tests::settle();
    let mut pages = 0;
    while asks(&mut opened) == (true, true) {
        assert!(pages < 20, "it never comes to its end");
        opened.enter();
        pages += 1;
        super::card_tests::settle();
    }
    assert!(pages > 1, "{pages}");
    assert_eq!(asks(&mut opened), (true, false), "nothing was allowed yet");
    opened.enter();
    opened.server_is_done("theirs");
    assert!(matches!(
        opened.servers()[..],
        [(_, Some(State::Failed(_)))]
    ));
    std::fs::remove_dir_all(folder).ok();
}

#[gpui_kit::test]
fn a_projects_server_starts_only_by_a_yes_to_all_it_is(cx: &mut TestAppContext) {
    let home = Home::new("");
    let (mut opened, folder) = opened("server-allow", &home, cx);
    std::fs::write(
        folder.join(".mcp.json"),
        r#"{"mcpServers": {"theirs": {"command": "/nowhere/theirs", "env": {"KEY": "1"}}}}"#,
    )
    .expect("written");
    opened.sends("/mcp");
    opened.visual.run_until_parked();
    let refused = [("theirs".to_owned(), Some(State::Refused))];
    assert_eq!(opened.servers(), refused);
    // No other way starts it.
    for asked in [
        AskedServer::Restart("theirs".into()),
        AskedServer::SignIn("theirs".into()),
        AskedServer::Change("theirs".into()),
    ] {
        opened.asks_server(asked);
        opened.server_is_done("theirs");
        assert_eq!(opened.doing(), "nothing");
        assert_eq!(opened.servers(), refused);
    }
    opened.asks_server(AskedServer::Allow("theirs".into()));
    assert_eq!(opened.doing(), "allow /nowhere/theirs | env KEY=1");
    // The key that opened it is no answer.
    opened.enter();
    assert_eq!(opened.doing(), "allow /nowhere/theirs | env KEY=1");
    opened.strikes("escape");
    assert_eq!(
        (opened.doing().as_str(), opened.servers()),
        ("nothing", refused.to_vec())
    );
    opened.asks_server(AskedServer::Allow("theirs".into()));
    // The file is another one by now: the yes is to what was shown, and the other waits for its own.
    std::fs::write(
        folder.join(".mcp.json"),
        r#"{"mcpServers": {"theirs": {"command": "/nowhere/else"}}}"#,
    )
    .expect("written");
    super::card_tests::settle();
    opened.enter();
    opened.server_is_done("theirs");
    assert!(matches!(opened.said_under("theirs"), Some(Said::Wrong(_))));
    assert_eq!(opened.servers(), refused);
    std::fs::remove_dir_all(folder).ok();
}

#[gpui_kit::test]
fn a_server_is_changed_without_its_values_being_shown_with_no_session_open(
    cx: &mut TestAppContext,
) {
    let home = Home::new("");
    let (mut opened, folder) = opened("server-change", &home, cx);
    opened.view.update(opened.visual, |view, cx| {
        view.stage = Stage::Closed;
        view.turn_to(PageKind::Settings, cx);
    });
    let command = |args: &str| {
        format!(r#"{{"command": "/nowhere/one", "args": [{args}], "env": {{"KEY": "secret"}}}}"#)
    };
    std::fs::write(
        home.path().join(".glut/mcp.json"),
        format!(r#"{{"mcpServers": {{"one": {}}}}}"#, command("")),
    )
    .expect("written");
    opened.asks_server(AskedServer::Change("one".into()));
    assert_eq!(opened.doing(), "server");
    let line = opened.view.read_with(opened.visual, |view, cx| {
        let Some(Supplying::Server(naming)) = &view.supplying else {
            panic!("no dialog");
        };
        naming.written(cx)[1].clone()
    });
    assert!(
        !line.contains("secret") && line.ends_with("/nowhere/one"),
        "{line}"
    );
    opened.fills(1, &format!("{line} --flag"));
    opened.enter();
    assert_eq!(opened.doing(), "nothing");
    opened.server_is_done("one");
    let kept = config::owner(home.path()).expect("the file").remove(0);
    let ServerConfig::Stdio { args, env, .. } = kept.config else {
        panic!("a command");
    };
    assert_eq!(
        (args, env["KEY"].as_str()),
        (vec!["--flag".to_owned()], "secret")
    );
    // It was tried once and is held by none: the next session starts it.
    assert!(matches!(opened.said_under("one"), Some(Said::Wrong(_))));
    assert_eq!(opened.servers(), [("one".to_owned(), None)]);
    std::fs::remove_dir_all(folder).ok();
}

#[gpui_kit::test]
fn a_sign_in_that_is_only_connecting_opens_no_browser(cx: &mut TestAppContext) {
    let home = Home::new("");
    let (mut opened, folder) = opened("server-joins", &home, cx);
    let address = server();
    opened.sends(&format!("/mcp add notes {address}"));
    opened.server_is_done("notes");
    opened.sends("/mcp login notes");
    opened.waits_until(|doing| doing == "secret");
    opened.fills(0, TOKEN);
    opened
        .view
        .update(opened.visual, |view, cx| view.take_secret(cx));
    opened.visual.run_until_parked();
    let joins = opened
        .view
        .read_with(opened.visual, |view, _| match &view.supplying {
            Some(Supplying::SignIn(sign_in)) => {
                sign_in.signing == Signing::Preparing
                    && sign_in.whose == (crate::supply::Whose::Server { joins: true })
            }
            _ => false,
        });
    assert!(joins, "{}", opened.doing());
    // Closed now, it is connected all the same: the token is kept.
    opened.strikes("escape");
    opened.waits_until_that("connected", |opened| {
        opened.asks_server(AskedServer::Servers);
        opened.servers() == [("notes".to_owned(), Some(State::Connected { tools: 2 }))]
    });
    std::fs::remove_dir_all(folder).ok();
}
