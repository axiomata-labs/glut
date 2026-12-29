//! The providers in a real window of GPUI's: over a home of a test's own, whose keys lie in its file, and a server on
//! this machine that answers for a provider. No test opens a browser or reads the Keychain.

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use glut::FinishReason;
use glut::paths::Real as _;
use glut::providers::{Providers, change};
use glut_app::mcp::Step;
use glut_app::providers::Lacking;
use glut_app::session::Report;
use glut_app::text::Tone;
use gpui_kit::{Focusable as _, TestAppContext};
use tokio::sync::oneshot;

use super::ENDING_LOOK;
use super::card_tests::{Opened, settle};
use super::{PageKind, Stage};
use crate::live::{Hold, Wanted};
use crate::settings::Asked;
use crate::supply::{Handling, Signing, Supplying, Target};

/// A provider that lists two models — or refuses whatever key it is asked with.
struct Server {
    port: u16,
    refuses: Arc<Mutex<bool>>,
    /// The keys it was asked with.
    keys: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn new(refuses: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let server = Self {
            port,
            refuses: Arc::new(Mutex::new(refuses)),
            keys: Arc::default(),
        };
        let (refuses, keys) = (Arc::clone(&server.refuses), Arc::clone(&server.keys));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream);
                let mut key = String::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) < 3 {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':')
                        && name.eq_ignore_ascii_case("authorization")
                    {
                        value.trim().clone_into(&mut key);
                    }
                }
                keys.lock().expect("free").push(key);
                let (status, body) = if *refuses.lock().expect("free") {
                    ("401 Unauthorized", r#"{"error":{"message":"no such key"}}"#)
                } else {
                    ("200 OK", r#"{"data":[{"id":"alpha"},{"id":"beta"}]}"#)
                };
                let length = body.len();
                let answer = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {length}\r\n\
                     Connection: close\r\n\r\n{body}"
                );
                reader.into_inner().write_all(answer.as_bytes()).ok();
            }
        });
        server
    }

    fn root(&self) -> String {
        format!("http://127.0.0.1:{}/v1", self.port)
    }
}

/// Glut's home for one test; it goes with it.
pub(super) struct Home(PathBuf);

impl Home {
    pub(super) fn path(&self) -> &std::path::Path {
        &self.0
    }

    pub(super) fn new(providers: &str) -> Self {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let nth = MADE.fetch_add(1, Ordering::Relaxed);
        let home =
            std::env::temp_dir().join(format!("glut-gui-providers-{}-{nth}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        let path = Providers::path(&home);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a home");
        let text = format!(r#"{{"credentialStore":"file","providers":{{{providers}}}}}"#);
        std::fs::write(path, text).expect("written");
        Self(home.real().expect("a real folder"))
    }

    fn kept(&self) -> Providers {
        Providers::load(&self.0).expect("the providers")
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

pub(super) fn opened<'a>(home: &Home, cx: &'a mut TestAppContext) -> Opened<'a> {
    let mut opened = Opened::talking(cx);
    let path = home.0.clone();
    opened.live(|live| live.parts_alone().home = path.clone());
    opened
        .view
        .update(opened.visual, |view, _| view.home = path);
    opened
}

/// Two endpoints on `server`: "box" the open session runs on, "work" Glut starts with.
fn two(server: &Server) -> Home {
    let root = server.root();
    let one = |id: &str, model: &str| {
        format!(
            r#""{id}":{{"kind":"openai-compatible","key":false,"root":"{root}","model":"{model}"}}"#
        )
    };
    let home = Home::new(&[one("box", "alpha"), one("work", "beta")].join(","));
    change::make_default(&home.0, "work").expect("there");
    home
}

impl Opened<'_> {
    /// The open session runs on `model` of provider `id`.
    fn runs_on(&mut self, id: &str, model: &str) {
        let (id, model) = (id.to_owned(), model.to_owned());
        self.live(|live| {
            live.engine.provider = id;
            live.engine.endpoint.model = model;
        });
    }

    fn wants(&mut self, asked: Asked) {
        self.view
            .update(self.visual, |view, cx| view.asked_by_settings(asked, cx));
        self.visual.run_until_parked();
    }

    /// What is being done, in a word.
    pub(super) fn doing(&mut self) -> String {
        self.view
            .read_with(self.visual, |view, _| match &view.supplying {
                None => "nothing".into(),
                Some(Supplying::Catalog(_)) => "catalog".into(),
                Some(Supplying::Team) => "team".into(),
                Some(Supplying::Endpoint(own)) => match &own.wrong {
                    None => "endpoint".into(),
                    Some(_) => "endpoint, wrong".into(),
                },
                Some(Supplying::Key(keying)) => format!("key {:?}", keying.checked),
                Some(Supplying::SignIn(sign_in)) => format!("sign-in {:?}", sign_in.signing),
                Some(Supplying::Models(choosing)) => {
                    let names = choosing.found.iter().map(|model| model.model.as_str());
                    format!("models {}", names.collect::<Vec<_>>().join(" "))
                }
                Some(Supplying::Remove { id, .. }) => format!("remove {id}"),
                Some(Supplying::SignOut { id, .. }) => format!("sign-out {id}"),
                Some(Supplying::Server(naming)) => match &naming.wrong {
                    None => "server".into(),
                    Some(_) => "server, wrong".into(),
                },
                Some(Supplying::Secret(secret)) => match &secret.wrong {
                    None => "secret".into(),
                    Some(_) => "secret, wrong".into(),
                },
                Some(Supplying::Allow(asked)) => format!("allow {}", asked.lines().join(" | ")),
                Some(Supplying::RemoveServer(name)) => format!("remove server {name}"),
                Some(Supplying::Plugin(handling)) => match handling {
                    Handling::Source(sourcing) => match (&sourcing.wrong, sourcing.fetching) {
                        (Some(why), _) => format!("plugin source, wrong: {why}"),
                        (None, Some(_)) => "plugin source, fetching".into(),
                        (None, None) => "plugin source".into(),
                    },
                    Handling::Offer { offer, update } => {
                        let way = if *update { "update" } else { "install" };
                        format!("{way} {} {}", offer.manifest.id, offer.manifest.version)
                    }
                    Handling::Back { id, version, .. } => format!("{id} back to {version}"),
                    Handling::Remove { id, .. } => format!("remove plugin {id}"),
                },
                Some(Supplying::SignOutOfServer(name)) => format!("sign-out of server {name}"),
            })
    }

    /// Lets what was asked of a server come back, until `done`.
    pub(super) fn waits_until(&mut self, done: impl Fn(&str) -> bool) {
        self.waits_until_that("what is being done", |opened| done(&opened.doing()));
    }

    pub(super) fn waits_until_that(&mut self, what: &str, done: impl Fn(&mut Self) -> bool) {
        // By the clock on the wall: a plugin's code is compiled meanwhile, which takes a busy machine its time.
        let began = std::time::Instant::now();
        while began.elapsed() < Duration::from_secs(30) {
            self.drive(Duration::from_millis(20));
            // The window looks for what a thread of its own sends by its clock, which a test moves.
            self.visual.executor().advance_clock(ENDING_LOOK);
            self.visual.run_until_parked();
            if done(self) {
                return;
            }
        }
        let said = self.said_of_plugin();
        panic!(
            "waited for {what}; it stayed at: {}, {said:?}",
            self.doing()
        );
    }

    fn types(&mut self, words: &str) {
        self.visual.simulate_input(words);
        self.visual.run_until_parked();
        settle();
    }
}

#[gpui_kit::test]
fn a_server_of_ones_own_is_added_checked_and_given_a_model(cx: &mut TestAppContext) {
    let (home, server) = (Home::new(""), Server::new(false));
    let mut opened = opened(&home, cx);
    opened.sends("/provider add");
    assert_eq!(opened.doing(), "catalog");
    // The Enter that sent the command, still held, takes no row.
    opened.types("no provider is called so");
    opened.enter();
    assert_eq!(opened.doing(), "endpoint");
    settle();
    opened.enter();
    assert_eq!(opened.doing(), "endpoint, wrong", "no name");
    opened.types("My Box");
    assert_eq!(opened.doing(), "endpoint");
    opened.visual.simulate_keystrokes("tab");
    opened.visual.run_until_parked();
    let root = server.root();
    opened.types(&root);
    opened.enter();
    assert_eq!(opened.doing(), "key Typing");
    // It may do without a key; the server says whether it is there.
    settle();
    opened.enter();
    opened.waits_until(|doing| doing == "models alpha beta");
    let kept = home.kept();
    let entry = &kept.providers["my-box"];
    assert_eq!((entry.root(), entry.key), (root.as_str(), Some(false)));
    assert_eq!(kept.default.as_deref(), Some("my-box"), "the first one");
    opened.types("bet");
    opened.enter();
    assert_eq!(opened.doing(), "nothing");
    assert_eq!(
        home.kept().providers["my-box"].model.as_deref(),
        Some("beta")
    );
    assert!(
        server
            .keys
            .lock()
            .expect("free")
            .iter()
            .all(String::is_empty),
        "no key was sent"
    );
}

#[gpui_kit::test]
fn a_key_that_was_refused_is_kept_on_the_owners_word_alone(cx: &mut TestAppContext) {
    let server = Server::new(true);
    let entry = format!(
        r#""box":{{"kind":"openai-compatible","root":"{}","model":"alpha"}}"#,
        server.root()
    );
    let home = Home::new(&entry);
    let mut opened = opened(&home, cx);
    opened.sends("/provider key box");
    assert_eq!(opened.doing(), "key Typing");
    opened.types("sk-one two");
    opened.enter();
    assert!(
        opened.doing().starts_with("key Wrong"),
        "{}",
        opened.doing()
    );
    for _ in 0..4 {
        opened.visual.simulate_keystrokes("backspace");
    }
    opened.visual.run_until_parked();
    assert_eq!(opened.doing(), "key Typing");
    settle();
    opened.enter();
    opened.waits_until(|doing| doing.starts_with("key Refused"));
    let credentials = home.0.join(".glut/credentials.json");
    assert!(!credentials.exists(), "nothing is kept yet");
    // Another key is another question.
    opened.types("x");
    assert_eq!(opened.doing(), "key Typing");
    opened.enter();
    opened.waits_until(|doing| doing.starts_with("key Refused"));
    opened
        .view
        .update(opened.visual, |view, cx| view.keep_all_the_same(cx));
    opened.waits_until(|doing| doing == "nothing");
    let kept = std::fs::read_to_string(&credentials).expect("kept");
    assert!(kept.contains("sk-onex"), "the key as it was typed last");
    let text = std::fs::read_to_string(Providers::path(&home.0)).expect("the providers");
    assert!(!text.contains("sk-one"), "never beside its provider");
    assert_eq!(
        *server.keys.lock().expect("free"),
        ["Bearer sk-one", "Bearer sk-onex"]
    );
}

#[gpui_kit::test]
fn a_dialog_that_was_closed_keeps_nothing(cx: &mut TestAppContext) {
    let (home, server) = (Home::new(""), Server::new(false));
    let mut opened = opened(&home, cx);
    let entry = glut_app::providers::entry("openai-compatible", Some(server.root()), false);
    opened.view.update(opened.visual, |view, cx| {
        view.ask_key_of("box".into(), entry, true, cx);
    });
    opened.visual.run_until_parked();
    opened.types("sk-secret");
    opened.enter();
    assert_eq!(opened.doing(), "key Checking");
    opened.visual.simulate_keystrokes("escape");
    opened.visual.run_until_parked();
    assert_eq!(opened.doing(), "nothing");
    for _ in 0..20 {
        opened.drive(Duration::from_millis(20));
        opened.visual.run_until_parked();
    }
    assert_eq!(opened.doing(), "nothing");
    assert!(home.kept().providers.is_empty());
    // The keys are the message's again.
    opened.visual.simulate_input("on");
    assert_eq!(opened.typed(), "on");
}

#[gpui_kit::test]
fn a_sign_in_opens_nothing_by_itself_and_says_how_it_ended(cx: &mut TestAppContext) {
    let home = Home::new("");
    let mut opened = opened(&home, cx);
    opened.sends("/login chatgpt");
    assert_eq!(opened.doing(), "sign-in Preparing");
    let step = |opened: &mut Opened<'_>, step: Step| {
        opened
            .view
            .update(opened.visual, |view, cx| view.signing(step, cx));
        opened.visual.run_until_parked();
    };
    let address = "https://auth.example.org/authorize".to_owned();
    step(&mut opened, Step::Open { address });
    let (paste, mut pasted) = oneshot::channel();
    step(
        &mut opened,
        Step::Waiting {
            name: "chatgpt".into(),
            id: 1,
            address: String::new(),
            tokens: None,
            paste,
        },
    );
    assert!(
        opened.doing().contains("opened: false"),
        "{}",
        opened.doing()
    );
    // What the browser ended on, brought back by hand.
    opened.view.update_in(opened.visual, |view, window, cx| {
        let Some(Supplying::SignIn(sign_in)) = &mut view.supplying else {
            panic!("no sign-in");
        };
        let Signing::At { opened, .. } = &mut sign_in.signing else {
            panic!("no address");
        };
        *opened = true;
        sign_in.field.focus_handle(cx).focus(window, cx);
        cx.notify();
    });
    opened.visual.run_until_parked();
    opened.types("http://localhost:1455/callback?code=1");
    opened.enter();
    assert_eq!(
        pasted.try_recv().ok().as_deref(),
        Some("http://localhost:1455/callback?code=1")
    );
    step(
        &mut opened,
        Step::Note("the code was used".into(), Tone::Fault),
    );
    opened
        .view
        .update(opened.visual, |view, cx| view.signed(cx));
    assert_eq!(opened.doing(), "sign-in Failed(\"the code was used\")");
    // The field the keys were in is gone; Escape is heard all the same.
    opened.visual.simulate_keystrokes("escape");
    opened.visual.run_until_parked();
    assert_eq!(opened.doing(), "nothing");
}

#[gpui_kit::test]
fn a_session_that_waits_for_a_provider_begins_once_it_has_one(cx: &mut TestAppContext) {
    let home = Home::new("");
    let mut opened = opened(&home, cx);
    let folder = home.0.clone();
    opened.view.update(opened.visual, |view, cx| {
        view.stage = Stage::Lacking {
            wanted: Wanted::new(folder),
            lacking: Lacking::Provider,
        };
        cx.notify();
    });
    opened.visual.run_until_parked();
    let stage = |opened: &mut Opened<'_>| {
        opened
            .view
            .read_with(opened.visual, |view, _| match &view.stage {
                Stage::Lacking { lacking, .. } => format!("{lacking:?}"),
                Stage::Starting(wanted) => format!("starting on {:?}", wanted.on),
                _ => "something else".into(),
            })
    };
    // Given a provider in the settings, it waits there for the owner to come back.
    let turns = |opened: &mut Opened<'_>, page| {
        opened
            .view
            .update(opened.visual, |view, cx| view.turn_to(page, cx));
        opened.visual.run_until_parked();
    };
    turns(&mut opened, PageKind::Settings);
    let entry = glut_app::providers::entry(
        "openai-compatible",
        Some("http://127.0.0.1:9/v1".into()),
        true,
    );
    change::add(&home.0, "box", entry, None, true).expect("added");
    turns(&mut opened, PageKind::Conversation);
    assert_eq!(stage(&mut opened), "Model(\"box\")", "one step further");
    turns(&mut opened, PageKind::Settings);
    change::keep_model(&home.0, "box", "alpha").expect("kept");
    opened
        .view
        .update(opened.visual, |view, cx| view.begin_with("box", cx));
    opened.visual.run_until_parked();
    assert_eq!(
        stage(&mut opened),
        "Model(\"box\")",
        "the owner is elsewhere"
    );
    assert_eq!(
        opened.view.read_with(opened.visual, |view, _| view.page),
        PageKind::Settings
    );
    turns(&mut opened, PageKind::Conversation);
    assert_eq!(stage(&mut opened), "starting on Some(\"box\")");
}

#[gpui_kit::test]
fn a_provider_goes_only_after_the_owner_was_asked(cx: &mut TestAppContext) {
    let home = Home::new(
        r#""one":{"kind":"openai-compatible","root":"http://127.0.0.1:9/v1","model":"a","key":false},
           "two":{"kind":"openai-compatible","root":"http://127.0.0.1:9/v1","model":"b","key":false}"#,
    );
    let mut opened = opened(&home, cx);
    let asks = |opened: &mut Opened<'_>, asked: Asked| {
        opened
            .view
            .update(opened.visual, |view, cx| view.asked_by_settings(asked, cx));
        opened.visual.run_until_parked();
    };
    asks(&mut opened, Asked::Default("two".into()));
    assert_eq!(home.kept().default.as_deref(), Some("two"));
    asks(&mut opened, Asked::Remove("one".into()));
    assert_eq!(opened.doing(), "remove one");
    opened.enter();
    assert_eq!(home.kept().providers.len(), 2, "too early");
    settle();
    opened.enter();
    assert_eq!(opened.doing(), "nothing");
    assert_eq!(home.kept().providers.len(), 1);
}

#[gpui_kit::test]
fn a_model_is_picked_by_typing_and_what_waited_for_it_goes_on(cx: &mut TestAppContext) {
    let home = Home::new("");
    let mut opened = opened(&home, cx);
    opened.sends("/model");
    let provider = opened.live(|live| live.engine.provider.clone());
    assert!(opened.doing().starts_with("models"), "{}", opened.doing());
    opened.live(|live| live.hold = Hold::Pick);
    opened.types("brand-new");
    // A control key orders the list and writes nothing.
    opened.visual.simulate_keystrokes("ctrl-s");
    let words = opened.view.read_with(opened.visual, |view, cx| {
        let Some(Supplying::Models(choosing)) = &view.supplying else {
            panic!("no models");
        };
        assert_eq!(choosing.target, Target::Session);
        assert_eq!(choosing.found[0].provider, provider);
        choosing.field.read(cx).value().to_string()
    });
    assert_eq!(words, "brand-new");
    opened.enter();
    assert_eq!(opened.doing(), "nothing");
    assert_eq!(
        opened.live(|live| live.hold),
        Hold::Pick,
        "until it answers"
    );
    // Closed without a pick, what waited waits for the owner's word.
    opened.live(|live| live.hold = Hold::Pick);
    opened.view.update(opened.visual, |view, cx| {
        view.choose_model_for(Target::Session, cx);
    });
    opened.visual.run_until_parked();
    opened.visual.simulate_keystrokes("escape");
    opened.visual.run_until_parked();
    assert_eq!(opened.doing(), "nothing");
    assert_eq!(opened.live(|live| live.hold), Hold::Word);
}

#[gpui_kit::test]
fn an_empty_field_takes_no_key_away(cx: &mut TestAppContext) {
    let server = Server::new(false);
    let entry = format!(
        r#""box":{{"kind":"openai-compatible","root":"{}","model":"alpha"}}"#,
        server.root()
    );
    let home = Home::new(&entry);
    let mut opened = opened(&home, cx);
    opened.sends("/provider key box");
    assert_eq!(opened.doing(), "key Typing");
    settle();
    opened.enter();
    assert!(
        opened.doing().starts_with("key Wrong"),
        "{}",
        opened.doing()
    );
    assert!(
        server.keys.lock().expect("free").is_empty(),
        "nothing asked"
    );
    assert!(!home.0.join(".glut/credentials.json").exists());
}

#[gpui_kit::test]
fn what_an_earlier_list_of_models_asked_for_counts_for_nothing(cx: &mut TestAppContext) {
    let server = Server::new(false);
    let entry = format!(
        r#""box":{{"kind":"openai-compatible","key":false,"root":"{}","model":"alpha"}}"#,
        server.root()
    );
    let home = Home::new(&entry);
    let mut opened = opened(&home, cx);
    let choose = |opened: &mut Opened<'_>| {
        opened.view.update(opened.visual, |view, cx| {
            view.choose_model_for(Target::Provider("box".into()), cx);
        });
    };
    // Closed and opened again before the first one's answer is in.
    for _ in 0..3 {
        choose(&mut opened);
        opened.visual.run_until_parked();
        opened
            .view
            .update(opened.visual, |view, cx| view.drop_supply(cx));
    }
    choose(&mut opened);
    opened.visual.run_until_parked();
    opened.waits_until(|doing| doing == "models alpha beta");
    let asking = |opened: &mut Opened<'_>| {
        opened
            .view
            .read_with(opened.visual, |view, _| match &view.supplying {
                Some(Supplying::Models(choosing)) => choosing.asking,
                _ => usize::MAX,
            })
    };
    for _ in 0..50 {
        opened.drive(Duration::from_millis(20));
        opened.visual.run_until_parked();
    }
    assert_eq!(asking(&mut opened), 0, "nothing is still being read");
}

#[gpui_kit::test]
fn another_model_picked_while_glut_works_waits_for_the_turns_end(cx: &mut TestAppContext) {
    let server = Server::new(false);
    let home = two(&server);
    let mut opened = opened(&home, cx);
    opened.runs_on("box", "alpha");
    let turn = opened.live(|live| live.begin("go on", Vec::new()).expect("a turn"));
    opened.live(|live| live.wait("and then".into(), Vec::new()));
    opened.view.update(opened.visual, |view, cx| {
        view.choose_model_for(Target::Session, cx);
    });
    opened.visual.run_until_parked();
    opened.types("beta");
    opened.waits_until(|doing| doing == "models beta beta");
    opened.enter();
    assert_eq!(opened.doing(), "nothing");
    let beta = (Some("box".into()), Some("beta".into()));
    let chosen = opened.live(|live| live.switch_after.clone().map(|(id, model, _)| (id, model)));
    assert_eq!(chosen, Some(beta));
    assert_eq!(
        opened.live(|live| live.waiting.len()),
        1,
        "not begun beside it"
    );
    // The key that stops still stops the turn.
    opened.view.update(opened.visual, |view, cx| view.stop(cx));
    assert!(turn.cancel.is_cancelled());
    opened.ends(FinishReason::Cancelled);
    opened.work_ends();
    assert_eq!(
        opened.live(|live| live.engine.model_name().to_owned()),
        "beta"
    );
    assert_eq!(opened.live(|live| live.waiting.len()), 1);
    assert_eq!(opened.live(|live| live.hold), Hold::Word, "it was stopped");
}

#[gpui_kit::test]
fn another_key_changes_neither_the_default_nor_a_model(cx: &mut TestAppContext) {
    let server = Server::new(false);
    let home = two(&server);
    let mut opened = opened(&home, cx);
    opened.runs_on("box", "alpha");
    change::keep_model(&home.0, "box", "beta").expect("kept");
    opened
        .view
        .update(opened.visual, |view, cx| view.renews("box", cx));
    assert!(opened.live(|live| live.busy()));
    opened.work_ends();
    let kept = home.kept();
    assert_eq!(kept.default.as_deref(), Some("work"));
    assert_eq!(kept.providers["box"].model.as_deref(), Some("beta"));
    assert_eq!(
        opened.live(|live| live.engine.model_name().to_owned()),
        "alpha"
    );
    // The owner's own switch is kept, as ever.
    opened.sends("/provider box");
    opened.work_ends();
    assert_eq!(home.kept().default.as_deref(), Some("box"));
}

#[gpui_kit::test]
fn half_a_name_is_no_model_while_the_list_is_still_coming(cx: &mut TestAppContext) {
    let server = Server::new(false);
    let home = two(&server);
    let mut opened = opened(&home, cx);
    opened.wants(Asked::Model("box".into()));
    opened.types("bet");
    opened.enter();
    assert_eq!(
        home.kept().providers["box"].model.as_deref(),
        Some("alpha"),
        "half a name was kept"
    );
    opened.waits_until(|doing| doing == "models beta bet");
    settle();
    opened.enter();
    assert_eq!(home.kept().providers["box"].model.as_deref(), Some("beta"));
}

#[gpui_kit::test]
fn no_page_turns_under_a_dialog(cx: &mut TestAppContext) {
    let server = Server::new(false);
    let home = Home::new(&format!(
        r#""box":{{"kind":"openai-compatible","root":"{}","model":"alpha"}}"#,
        server.root()
    ));
    let mut opened = opened(&home, cx);
    opened.view.update(opened.visual, |view, cx| {
        view.turn_to(PageKind::Settings, cx);
    });
    opened.wants(Asked::Key("box".into()));
    opened.types("sk-");
    opened.view.update(opened.visual, |view, cx| {
        view.go_page(PageKind::Conversation, cx);
    });
    opened.visual.run_until_parked();
    opened.types("one");
    assert_eq!(opened.typed(), "", "no part of a key in the message");
    assert_eq!(
        opened.view.read_with(opened.visual, |view, _| view.page),
        PageKind::Settings
    );
}

#[gpui_kit::test]
fn a_sign_in_that_is_done_counts_however_its_dialog_goes(cx: &mut TestAppContext) {
    let home = Home::new("");
    let mut opened = opened(&home, cx);
    opened.runs_on("chatgpt", "gpt");
    opened.sends("/login chatgpt");
    opened.view.update(opened.visual, |view, cx| {
        let Some(Supplying::SignIn(sign_in)) = &mut view.supplying else {
            panic!("no sign-in");
        };
        sign_in.signing = Signing::Done("signed in".into());
        cx.notify();
    });
    opened.visual.run_until_parked();
    opened.visual.simulate_keystrokes("escape");
    opened.visual.run_until_parked();
    assert_eq!(opened.doing(), "nothing");
    assert!(opened.live(|live| live.busy()), "the session is made anew");
}

#[gpui_kit::test]
fn an_endpoint_moves_with_its_key_on_the_same_host_alone(cx: &mut TestAppContext) {
    let server = Server::new(false);
    let other = format!("{}/more", server.root());
    let home = Home::new(&format!(
        r#""box":{{"kind":"openai-compatible","root":"{}","model":"alpha"}}"#,
        server.root()
    ));
    let entry = home.kept().providers["box"].clone();
    change::add(&home.0, "box", entry, Some("sk-kept"), false).expect("kept");
    let credentials = home.0.join(".glut/credentials.json");
    let holds_key = || {
        let kept = std::fs::read_to_string(&credentials).expect("the store");
        kept.contains("sk-kept")
    };
    let mut opened = opened(&home, cx);
    let moves = |opened: &mut Opened<'_>, address: String| {
        opened.wants(Asked::Address("box".into()));
        assert_eq!(opened.doing(), "endpoint");
        opened.view.update_in(opened.visual, |view, window, cx| {
            let Some(Supplying::Endpoint(own)) = &view.supplying else {
                panic!("no address");
            };
            assert!(!own.address.read(cx).value().is_empty(), "the old one");
            let field = own.address.clone();
            field.update(cx, |field, cx| field.set_value(address, window, cx));
        });
        opened.visual.run_until_parked();
        settle();
        opened.enter();
    };
    // Its own address again changes nothing and asks no one.
    moves(&mut opened, server.root());
    assert_eq!(opened.doing(), "nothing");
    assert!(server.keys.lock().expect("free").is_empty());
    // One that does not answer there is said, before anything is kept.
    *server.refuses.lock().expect("free") = true;
    moves(&mut opened, other.clone());
    opened.waits_until(|doing| doing.starts_with("key Refused"));
    assert_eq!(home.kept().providers["box"].root(), server.root());
    opened.visual.simulate_keystrokes("escape");
    opened.visual.run_until_parked();
    *server.refuses.lock().expect("free") = false;
    moves(&mut opened, format!(" {other}/ "));
    opened.waits_until(|doing| doing == "nothing");
    assert_eq!(home.kept().providers["box"].root(), other);
    let asked = server.keys.lock().expect("free").clone();
    assert_eq!(asked, ["Bearer sk-kept"; 2], "with the key it has");
    assert!(holds_key(), "the same machine");
    assert_eq!(opened.doing(), "nothing", "it has its model");
    // Another host is asked about first, and until then all stays as it is.
    moves(&mut opened, "https://llm.example.org/v1/".into());
    assert_eq!(opened.doing(), "key Typing");
    opened.visual.simulate_keystrokes("escape");
    opened.visual.run_until_parked();
    assert_eq!(home.kept().providers["box"].root(), other);
    assert!(holds_key());
    // One at home may do without a key, which would not go there unhidden.
    moves(&mut opened, "http://192.168.1.20:11434/v1".into());
    assert_eq!(opened.doing(), "key Typing");
    opened.visual.simulate_keystrokes("escape");
    opened.visual.run_until_parked();
    moves(&mut opened, "llm.example.org".into());
    assert_eq!(opened.doing(), "endpoint, wrong");
}

#[gpui_kit::test]
fn a_key_of_the_environment_goes_to_another_host_by_the_owners_word_and_stays_one(
    cx: &mut TestAppContext,
) {
    let (old, new) = (Server::new(false), Server::new(false));
    let home = Home::new(&format!(
        r#""box":{{"kind":"openai-compatible","root":"{}","model":"alpha","keyEnv":"HOME"}}"#,
        old.root()
    ));
    let mut opened = opened(&home, cx);
    opened.wants(Asked::Address("box".into()));
    let address = new.root();
    opened.view.update_in(opened.visual, |view, window, cx| {
        let Some(Supplying::Endpoint(own)) = &view.supplying else {
            panic!("no address");
        };
        let field = own.address.clone();
        field.update(cx, |field, cx| field.set_value(address, window, cx));
    });
    opened.visual.run_until_parked();
    settle();
    opened.enter();
    opened.drive(Duration::from_millis(60));
    opened.visual.run_until_parked();
    assert_eq!(opened.doing(), "key Typing");
    assert!(
        new.keys.lock().expect("free").is_empty(),
        "nothing went out"
    );
    settle();
    opened.enter();
    opened.waits_until(|doing| doing == "nothing");
    let kept = &home.kept().providers["box"];
    assert_eq!(kept.root(), new.root());
    assert!(kept.needs_key() && kept.key_env() == Some("HOME"));
}

#[gpui_kit::test]
fn a_model_is_said_to_be_the_new_sessions_only_where_it_is(cx: &mut TestAppContext) {
    let server = Server::new(false);
    let home = two(&server);
    let mut opened = opened(&home, cx);
    let said = |opened: &mut Opened<'_>, id: &str| {
        opened.view.read_with(opened.visual, |view, cx| {
            view.settings.read(cx).said_of(id).map(str::to_owned)
        })
    };
    for (id, says) in [
        (
            "box",
            "“box” starts with beta from now on. The open session keeps its model.",
        ),
        (
            "work",
            "New sessions start with beta. The open one keeps its model.",
        ),
    ] {
        opened.wants(Asked::Model(id.into()));
        opened.types("beta");
        opened.waits_until(|doing| doing == "models beta beta" || doing == "models beta");
        settle();
        opened.enter();
        assert_eq!(said(&mut opened, id).as_deref(), Some(says));
    }
}

#[gpui_kit::test]
fn a_new_key_that_was_stopped_on_its_way_comes_with_the_next_message(cx: &mut TestAppContext) {
    let server = Server::new(false);
    let home = two(&server);
    let mut opened = opened(&home, cx);
    opened.runs_on("box", "alpha");
    opened
        .view
        .update(opened.visual, |view, cx| view.renews("box", cx));
    assert!(opened.live(|live| live.busy() && live.renewing));
    opened.view.update(opened.visual, |view, cx| {
        view.report(Report::Switched(Err("stopped".into())), cx);
    });
    opened.visual.run_until_parked();
    assert!(
        opened.live(|live| !live.busy() && live.renews),
        "not again by itself"
    );
    opened.sends("go on");
    assert!(opened.live(|live| live.renewing && live.waiting.len() == 1));
}

#[gpui_kit::test]
fn a_key_the_environment_holds_is_neither_asked_for_nor_kept(cx: &mut TestAppContext) {
    let (home, server) = (Home::new(""), Server::new(false));
    let mut opened = opened(&home, cx);
    let entry = glut::providers::Entry {
        key_env: Some("HOME".into()),
        ..glut_app::providers::entry("openai-compatible", Some(server.root()), false)
    };
    opened.view.update(opened.visual, |view, cx| {
        view.ask_key_of("box".into(), entry, true, cx);
    });
    opened.visual.run_until_parked();
    let field = opened.view.read_with(opened.visual, |view, _| {
        let Some(Supplying::Key(keying)) = &view.supplying else {
            panic!("no key");
        };
        keying.field.is_some()
    });
    assert!(!field, "nothing to type");
    settle();
    opened.enter();
    opened.waits_until(|doing| doing == "models alpha beta");
    let held = std::env::var("HOME").expect("a home");
    let asked = server.keys.lock().expect("free").clone();
    assert_eq!(asked[0], format!("Bearer {held}"));
    assert_eq!(home.kept().providers["box"].key_env(), Some("HOME"));
    let store = std::fs::read_to_string(home.0.join(".glut/credentials.json"));
    assert!(!store.unwrap_or_default().contains(&held), "it stays there");
}
