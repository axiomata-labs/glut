//! The providers' pages with samples: the settings' list, each dialog, and the page of a session that lacks one.

use std::path::Path;

use glut::providers::catalog;
use glut_app::models::{Facts, Offer};
use glut_app::providers::{self, Key as Holds, Lacking, Listed};
use gpui_kit::component::input::InputState;
use gpui_kit::*;

use super::super::{GlutWindow, PageKind, Stage};
use crate::live::Wanted;
use crate::settings::Said;
use crate::supply::{
    Catalog, Checked, Choosing, Endpoint, Keying, Signing, SigningIn, Supplying, Target, name_of,
};

/// The pages of this file.
pub(super) const PAGES: [&str; 15] = [
    "providers",
    "no-providers",
    "catalog",
    "endpoint",
    "key",
    "key-refused",
    "key-wrong",
    "silent",
    "sign-in",
    "sign-in-waits",
    "sign-in-done",
    "models",
    "remove",
    "setup",
    "setup-key",
];

pub(super) fn pose(
    view: &mut GlutWindow,
    page: &str,
    project: &Path,
    window: &mut Window,
    cx: &mut Context<GlutWindow>,
) {
    let mut field = |placeholder: &str, words: &str, masked: bool, cx: &mut Context<GlutWindow>| {
        let field = cx.new(|cx| {
            let field = InputState::new(window, cx).placeholder(placeholder.to_owned());
            field.masked(masked)
        });
        field.update(cx, |field, cx| {
            field.set_value(words.to_owned(), window, cx);
        });
        field.focus_handle(cx).focus(window, cx);
        field
    };
    let texts = crate::texts::t();
    let refused = "HTTP 401: No auth credentials found";
    let supplying = match page {
        "providers" | "remove" | "no-providers" => {
            view.page = PageKind::Settings;
            let list = if page == "no-providers" {
                Vec::new()
            } else {
                listed()
            };
            view.settings.update(cx, |settings, cx| {
                settings.know(Ok(list), cx);
                let took = glut::lang::decimal(0.9, 1);
                let values: [(&str, &dyn std::fmt::Display); 2] =
                    [("model", &"claude-opus-5-6"), ("seconds", &took)];
                let answers = crate::texts::fill(texts.provider_answers, &values);
                settings.say("anthropic", Some(Said::Well(answers)), cx);
                settings.say("office", Some(Said::Wrong(refused.into())), cx);
            });
            (page == "remove").then(|| Supplying::Remove {
                id: "openrouter".into(),
                name: "OpenRouter".into(),
            })
        }
        "catalog" => {
            let field = field(texts.provider_search, "", false, cx);
            let has = vec!["openrouter".into(), "anthropic".into()];
            Some(Supplying::Catalog(Catalog::new(field, has)))
        }
        "endpoint" => {
            let address = field("https://…/v1", "llm.example.org/v1", false, cx);
            Some(Supplying::Endpoint(Endpoint {
                of: None,
                name: field("", "Office", false, cx),
                wrong: Some(texts.endpoint_no_address.to_owned()),
                _typed: [&address, &address].map(|field| cx.observe(field, |_, _, _| {})),
                address,
            }))
        }
        "key" | "key-refused" | "key-wrong" | "silent" => {
            let kind = if page == "silent" {
                "ollama"
            } else {
                "openrouter"
            };
            let known = catalog::known(kind);
            let typed = if page == "key" {
                ""
            } else {
                "sk-or-v1-a1b2c3d4"
            };
            let checked = match page {
                "key" => Checked::Typing,
                "key-wrong" => Checked::Wrong(
                    glut_app::key::typed("two words")
                        .err()
                        .map_or_else(String::new, |(said, _)| said),
                ),
                "key-refused" => Checked::Refused(refused.into()),
                _ => Checked::Refused("http://localhost:11434: connection refused".into()),
            };
            Some(Supplying::Key(Box::new(Keying {
                id: kind.into(),
                name: known.map_or_else(String::new, |known| name_of(known).to_owned()),
                entry: providers::entry(kind, None, false),
                new: true,
                account: String::new(),
                by_sign_in: kind == "openrouter",
                env: None,
                stays: false,
                optional: false,
                field: (kind == "openrouter").then(|| field(texts.key_field, typed, true, cx)),
                checked,
                number: 0,
                _typed: None,
            })))
        }
        "sign-in" | "sign-in-waits" | "sign-in-done" => {
            let field = field("http://localhost:…", "", false, cx);
            let address = "https://auth.openai.com/oauth/authorize?response_type=code&client_id=app_sample\
                           &redirect_uri=http%3A%2F%2Flocalhost%3A1455%2Fauth%2Fcallback&scope=openid%20profile";
            let done = page == "sign-in-done";
            Some(Supplying::SignIn(SigningIn {
                id: "chatgpt".into(),
                name: "ChatGPT".into(),
                whose: crate::supply::Whose::Provider,
                tokens: None,
                signing: if done {
                    Signing::Done("chatgpt is signed in as mia@example.org.".into())
                } else {
                    Signing::At {
                        address: address.into(),
                        opened: page == "sign-in-waits",
                    }
                },
                welcome: done
                    .then(|| glut_app::tr!(login_welcome, page = "chatgpt.com/usage").to_owned()),
                paste: None,
                _typed: cx.observe(&field, |_, _, _| {}),
                field,
                task: None,
                _carry: Task::ready(()),
            }))
        }
        "models" => {
            let field = field("", "", false, cx);
            let at_hand = [
                ("openrouter", "anthropic/claude-sonnet-5.6"),
                ("anthropic", "claude-opus-5-6"),
            ];
            let at_hand = at_hand.map(|(id, model)| (id.to_owned(), model.to_owned()));
            let mut choosing = Choosing::new(Target::Session, field, at_hand.into());
            choosing.know(offers());
            let hint = choosing.hint();
            let field = choosing.field.clone();
            field.update(cx, |field, cx| field.set_placeholder(hint, window, cx));
            Some(Supplying::Models(Box::new(choosing)))
        }
        "setup" | "setup-key" => {
            let lacking = if page == "setup" {
                Lacking::Provider
            } else {
                Lacking::Key("openrouter".into())
            };
            view.stage = Stage::Lacking {
                wanted: Wanted::new(project.to_owned()),
                lacking,
            };
            None
        }
        _ => None,
    };
    view.supplying = supplying;
}

fn listed() -> Vec<Listed> {
    let one = |id: &str, name: &str, model: Option<&str>, key: Holds| Listed {
        own: false,
        id: id.into(),
        name: name.into(),
        root: String::new(),
        model: model.map(str::to_owned),
        default: id == "openrouter",
        signs_in: matches!(key, Holds::SignedIn(_)),
        key,
        key_by_sign_in: id == "openrouter",
        plan: false,
    };
    let who = Holds::SignedIn(Some("mia@example.org".into()));
    let env = Holds::Env("ANTHROPIC_API_KEY".into());
    let mut listed = vec![
        one(
            "openrouter",
            "OpenRouter",
            Some("anthropic/claude-sonnet-5.6"),
            Holds::Kept,
        ),
        one("anthropic", "Anthropic", Some("claude-opus-5-6"), env),
        one("chatgpt", "ChatGPT", None, who),
        one("ollama", "Ollama", Some("qwen3.6:35b"), Holds::NotNeeded),
        one("office", "office", Some("llama-4-70b"), Holds::Missing),
    ];
    // A server of the owner's own, by its address.
    if let Some(office) = listed.last_mut() {
        office.own = true;
        office.root = "https://llm.nordlicht.example/v1".into();
    }
    listed
}

fn offers() -> Vec<Offer> {
    let offer = |provider: &str, model: &str, about: &str, usable: bool| Offer {
        provider: provider.into(),
        model: model.into(),
        about: about.into(),
        facts: Facts::default(),
        usable,
    };
    let mut offers = vec![
        offer("anthropic", "claude-opus-5-6", "200k · $5/$25", true),
        offer("anthropic", "claude-sonnet-5-6", "200k · $3/$15", true),
        offer(
            "openrouter",
            "anthropic/claude-sonnet-5.6",
            "200k · $3/$15",
            true,
        ),
        offer(
            "openrouter",
            "deepseek/deepseek-v4",
            "128k · $0.27/$1.10",
            true,
        ),
        offer("openrouter", "openai/gpt-5.5-pro", "400k · $15/$120", false),
        offer("ollama", "qwen3.6:35b", "24 GB", true),
    ];
    offers.extend((1..=80).map(|n| {
        offer(
            "openrouter",
            &format!("qwen/qwen3-{n}b"),
            "128k · $0.10/$0.40",
            true,
        )
    }));
    offers
}
