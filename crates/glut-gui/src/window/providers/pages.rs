//! What the providers' steps look like: the dialogs and finders over the page, and the page of a session that lacks
//! one.

use std::collections::BTreeMap;
use std::rc::Rc;

use glut::providers::catalog::{self, Known};
use glut::providers::{Entry, Providers};
use glut_app::mcp::Asking;
use glut_app::providers::Lacking;
use glut_app::{text, tr};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;
use schimmer::parts::{
    Card, Dialog, Divider, Finder, FormField, Key, Notice, NoticeTone, PasswordField, SettingRow,
    TextField, grown,
};
use schimmer::shell::Palette;

use super::super::{GAP, GlutWindow, PAD, Stage, mono_of};
use super::named;
use crate::live::Hold;
use crate::supply::{
    Catalog, Checked, Choosing, Endpoint, Keying, Naming, Secreting, Signing, SigningIn, Supplying,
    Target, Whose, goes_to, name_of, way_said,
};
use crate::texts::{fill, t};

/// The ways a first provider is offered by, before the whole catalog.
const FIRST: [&str; 4] = ["chatgpt", "openrouter", "anthropic", "ollama"];
/// The widest the page gets that asks for a provider, px at 100 %.
const SETUP_WIDTH: f32 = 560.;

/// What the key of a row does.
type Act = Box<dyn Fn(&mut GlutWindow, &mut Context<GlutWindow>)>;

impl GlutWindow {
    /// The dialog or the finder of what is being done.
    pub(in crate::window) fn supply_dialog(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let texts = t();
        let cancel = |id: &'static str, cx: &mut Context<Self>| {
            Key::new(id, texts.cancel).on_click(cx.listener(|view, _, _, cx| view.drop_supply(cx)))
        };
        let take = |id: &'static str, label: &'static str, cx: &mut Context<Self>| {
            Key::new(id, label)
                .primary()
                .on_click(Self::on_yes(cx, |view, cx| view.take_supply(cx)))
        };
        let dialog = match self.supplying.as_ref()? {
            Supplying::Catalog(catalog) => return Some(self.catalog_finder(catalog, cx)),
            Supplying::Models(choosing) => return Some(self.model_finder(choosing, cx)),
            Supplying::Team => self.team_dialog(cx)?,
            Supplying::Endpoint(own) => Dialog::new("endpoint", endpoint_title(own))
                .body(Self::endpoint_body(own, cx))
                .key(cancel("endpoint-cancel", cx))
                .key(take("endpoint-take", texts.go_on, cx)),
            Supplying::Key(keying) => {
                let title = if keying.field.is_some() {
                    fill(texts.key_title, &[("name", &keying.name)])
                } else {
                    keying.name.clone()
                };
                let checking = keying.checked == Checked::Checking;
                let yes = if matches!(keying.checked, Checked::Refused(_)) {
                    texts.again
                } else {
                    texts.key_check
                };
                Dialog::new("provider-key", title)
                    .body(Self::key_body(keying, cx))
                    .key(cancel("key-cancel", cx))
                    .key(take("key-take", yes, cx).disabled(checking))
            }
            Supplying::SignIn(sign_in) => {
                let title = fill(texts.sign_in_title, &[("name", &sign_in.name)]);
                // Another dialog once it ended: the keys go into it, the field that may have had them is gone.
                let id = match &sign_in.signing {
                    Signing::Preparing | Signing::At { .. } => "sign-in",
                    Signing::Done(_) => "sign-in-is-done",
                    Signing::Failed(_) => "sign-in-has-failed",
                };
                let mut dialog = Dialog::new(id, title).body(self.sign_in_body(sign_in, cx));
                // Done, there is nothing left to call off.
                if !matches!(sign_in.signing, Signing::Done(_)) {
                    dialog = dialog.key(cancel("sign-in-cancel", cx));
                }
                let pasted = !sign_in.field.read(cx).value().trim().is_empty();
                match &sign_in.signing {
                    Signing::Preparing => dialog,
                    // Signed in, it is only being connected: nothing is left to open.
                    Signing::At { .. } if sign_in.whose == (Whose::Server { joins: true }) => {
                        dialog
                    }
                    Signing::At { .. } if pasted => {
                        dialog.key(take("sign-in-pasted", texts.go_on, cx))
                    }
                    Signing::At { opened, .. } => {
                        let label = if *opened {
                            texts.sign_in_open_again
                        } else {
                            texts.sign_in_open
                        };
                        dialog.key(take("sign-in-open", label, cx))
                    }
                    Signing::Done(_) => dialog.key(take("sign-in-done", texts.go_on, cx)),
                    Signing::Failed(_) => dialog.key(take("sign-in-again", texts.again, cx)),
                }
            }
            Supplying::Remove { name, .. } => Dialog::new(
                "provider-remove",
                fill(texts.provider_remove_title, &[("name", name)]),
            )
            .body(texts.provider_remove_about)
            .key(cancel("remove-cancel", cx))
            .key(
                Key::new("remove-take", texts.provider_remove)
                    .grave()
                    .on_click(Self::on_yes(cx, |view, cx| view.take_supply(cx))),
            ),
            Supplying::SignOut { name, .. } => Dialog::new(
                "provider-sign-out",
                fill(texts.sign_out_title, &[("name", name)]),
            )
            .body(texts.sign_out_about)
            .key(cancel("sign-out-cancel", cx))
            .key(take("sign-out-take", texts.sign_out, cx)),
            Supplying::Plugin(handling) => self.plugin_dialog(handling, cx),
            Supplying::Server(naming) => {
                let (title, yes) = match &naming.of {
                    Some((name, _)) => (
                        fill(texts.server_change_title, &[("name", name)]),
                        texts.server_keep,
                    ),
                    None => (texts.server_add_title.to_owned(), texts.server_add_take),
                };
                Dialog::new("server", title)
                    .body(Self::server_body(naming, cx))
                    .key(cancel("server-cancel", cx))
                    .key(take("server-take", yes, cx))
            }
            Supplying::Secret(secret) => Dialog::new("server-secret", secret.title())
                .body(Self::secret_body(secret, cx))
                .key(cancel("secret-cancel", cx))
                .key(take("secret-take", texts.go_on, cx)),
            Supplying::Allow(asked) => Dialog::new(
                "server-allow",
                fill(texts.server_allow_title, &[("name", &asked.entry.name)]),
            )
            .body(Self::allow_body(asked, cx))
            .key(cancel("allow-cancel", cx))
            .key(self.yes_once_read(
                "allow-take",
                texts.allow_short,
                cx,
                |view, cx| view.take_supply(cx),
            )),
            Supplying::RemoveServer(name) => Dialog::new(
                "server-remove",
                fill(texts.provider_remove_title, &[("name", name)]),
            )
            .body(texts.server_remove_about)
            .key(cancel("server-remove-cancel", cx))
            .key(
                Key::new("server-remove-take", texts.server_remove)
                    .grave()
                    .on_click(Self::on_yes(cx, |view, cx| view.take_supply(cx))),
            ),
            Supplying::SignOutOfServer(name) => Dialog::new(
                "server-sign-out",
                fill(texts.sign_out_title, &[("name", name)]),
            )
            .body(texts.server_sign_out_about)
            .key(cancel("server-sign-out-cancel", cx))
            .key(take("server-sign-out-take", texts.sign_out, cx)),
        };
        let view = cx.entity().downgrade();
        let dialog = dialog.open(true).on_close(move |_, cx| {
            view.update(cx, |view, cx| {
                // The second press of a double click on the key that opened it closes nothing.
                if view.dialog.settled() {
                    view.drop_supply(cx);
                }
            })
            .ok();
        });
        Some(dialog.into_any_element())
    }

    fn catalog_finder(&self, catalog: &Catalog, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let [asks, runs, closes] = std::array::from_fn(|_| cx.entity().downgrade());
        let picks = Rc::clone(&catalog.found);
        Finder::new(
            "catalog",
            &catalog.field,
            texts.provider_add,
            catalog.rows(),
            "",
        )
        .open(true)
        .on_query(move |words, _, cx| {
            asks.update(cx, |view, cx| {
                if let Some(Supplying::Catalog(catalog)) = &mut view.supplying {
                    catalog.find(words);
                    cx.notify();
                }
            })
            .ok();
        })
        .on_run(move |at, _, cx| {
            if let Some(pick) = picks.get(at).copied() {
                runs.update(cx, |view, cx| view.take_pick(pick, cx)).ok();
            }
        })
        .on_close(move |_, cx| {
            closes.update(cx, |view, cx| view.drop_supply(cx)).ok();
        })
        .into_any_element()
    }

    fn model_finder(&self, choosing: &Choosing, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let [asks, runs, closes] = std::array::from_fn(|_| cx.entity().downgrade());
        let (picks, target) = (Rc::clone(&choosing.found), choosing.target.clone());
        let held = matches!(&self.stage, Stage::Talking(live) if live.hold == Hold::Pick);
        let name = match &choosing.target {
            Target::Provider(id) => {
                fill(texts.model_choose_for, &[("name", &named(&self.home, id))])
            }
            Target::Part(part) => tr!(squad_model_title, name = part.shown()),
            _ => texts.model_choose.to_owned(),
        };
        let finder = Finder::new(
            "models",
            &choosing.field,
            name,
            choosing.rows(),
            choosing.empty(),
        )
        .open(true)
        .reading(choosing.asking > 0, Some(texts.models_reading.into()))
        .cut(choosing.foot());
        finder
            .on_query(move |words, _, cx| {
                asks.update(cx, |view, cx| {
                    if let Some(Supplying::Models(choosing)) = &mut view.supplying {
                        choosing.typed(words);
                        cx.notify();
                    }
                })
                .ok();
            })
            .on_run(move |at, _, cx| {
                if let Some(model) = picks.get(at).cloned() {
                    let target = target.clone();
                    runs.update(cx, |view, cx| view.take_model(target, model, held, cx))
                        .ok();
                }
            })
            .on_close(move |_, cx| {
                closes.update(cx, |view, cx| view.drop_supply(cx)).ok();
            })
            .into_any_element()
    }

    fn endpoint_body(own: &Endpoint, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let quiet = Palette::of(cx).card_quiet;
        // One that is there keeps its name: its key and its sessions go by it.
        let name = own.of.is_none().then(|| {
            let field = TextField::new(&own.name).name(texts.endpoint_name);
            FormField::new(texts.endpoint_name, field)
        });
        let address = TextField::new(&own.address).name(texts.endpoint_address);
        v_flex()
            .gap(px(GAP))
            // Read once, it gives its room to what is wrong.
            .children(
                own.wrong
                    .is_none()
                    .then(|| div().text_color(quiet).child(texts.endpoint_about)),
            )
            .children(name)
            .child(FormField::new(texts.endpoint_address, address))
            .children(
                own.wrong
                    .clone()
                    .map(|reason| Notice::new("endpoint-wrong", NoticeTone::Danger, reason)),
            )
            .into_any_element()
    }

    fn server_body(naming: &Naming, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let quiet = Palette::of(cx).card_quiet;
        // One that is there keeps its name: the rules go by it.
        let name = naming.of.is_none().then(|| {
            let field = TextField::new(&naming.name).name(texts.endpoint_name);
            FormField::new(texts.endpoint_name, field)
        });
        let what = TextField::new(&naming.what).name(texts.server_what);
        let about = if naming.of.is_some() {
            texts.server_change_about
        } else {
            texts.server_name_about
        };
        v_flex()
            .gap(px(GAP))
            // Read once, it gives its room to what is wrong.
            .children(
                naming
                    .wrong
                    .is_none()
                    .then(|| div().text_color(quiet).child(about)),
            )
            .children(name)
            .child(FormField::new(texts.server_what, what))
            .children(
                naming
                    .wrong
                    .clone()
                    .map(|reason| Notice::new("server-wrong", NoticeTone::Danger, reason)),
            )
            .into_any_element()
    }

    fn secret_body(secret: &Secreting, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let field = PasswordField::new(
            "server-secret-field",
            &secret.field,
            secret.field_name(),
            texts.key_show,
            texts.key_hide,
        )
        .invalid(secret.wrong.is_some());
        v_flex()
            .gap(px(GAP))
            .child(
                div()
                    .text_color(Palette::of(cx).card_quiet)
                    .child(secret.about.clone()),
            )
            .child(field)
            .children(
                secret
                    .wrong
                    .clone()
                    .map(|reason| Notice::new("secret-wrong", NoticeTone::Danger, reason)),
            )
            .into_any_element()
    }

    /// Everything the yes covers, line by line, as it stands in the project's file.
    fn allow_body(asked: &Asking, cx: &mut Context<Self>) -> AnyElement {
        let quiet = Palette::of(cx).card_quiet;
        v_flex()
            .gap(px(GAP))
            .child(div().text_color(quiet).child(asked.says()))
            .child(whole_lines(asked.lines(), cx))
            .children(asked.warns())
            .child(Self::end_mark(cx))
            .into_any_element()
    }

    fn key_body(keying: &Keying, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let quiet = Palette::of(cx).card_quiet;
        let host = goes_to(keying.entry.root());
        let about = match (&keying.env, &keying.field, keying.optional) {
            (Some(_), ..) => texts.key_about_env,
            (None, Some(_), true) => texts.key_about_optional,
            (None, Some(_), false) => texts.key_about,
            (None, None, _) => texts.provider_asked,
        };
        let env = keying.env.as_deref().unwrap_or_default();
        let about = fill(about, &[("host", &host), ("name", &env)]);
        let (title, anyway) = if keying.stays {
            (texts.provider_silent, texts.key_anyway)
        } else if keying.field.is_some() || keying.env.is_some() {
            (texts.key_refused, texts.key_anyway)
        } else {
            (texts.provider_silent, texts.provider_anyway)
        };
        let said = match &keying.checked {
            Checked::Typing => None,
            Checked::Checking => Some(Notice::new(
                "key-checking",
                NoticeTone::Info,
                texts.key_checking,
            )),
            Checked::Refused(reason) => Some(
                Notice::new("key-refused", NoticeTone::Warning, title)
                    .text(reason.clone())
                    .action(
                        anyway,
                        Self::on_yes(cx, |view, cx| view.keep_all_the_same(cx)),
                    ),
            ),
            Checked::Wrong(reason) => Some(Notice::new(
                "key-wrong",
                NoticeTone::Danger,
                text::sentence(reason),
            )),
        };
        let by_sign_in = keying.by_sign_in && keying.checked != Checked::Checking;
        let by_sign_in = by_sign_in.then(|| {
            let id = keying.id.clone();
            Key::new("key-sign-in", texts.key_by_sign_in)
                .quiet()
                .small()
                .on_click(cx.listener(move |view, _, _, cx| view.sign_in(id.clone(), cx)))
        });
        v_flex()
            .gap(px(GAP))
            // To the end: where the key goes is what a key kept all the same depends on.
            .child(div().text_color(quiet).child(about))
            .children(keying.field.as_ref().map(|field| {
                PasswordField::new(
                    "provider-key-field",
                    field,
                    texts.key_field,
                    texts.key_show,
                    texts.key_hide,
                )
                .disabled(keying.checked == Checked::Checking)
                .invalid(matches!(keying.checked, Checked::Wrong(_)))
            }))
            .children(said)
            .children(by_sign_in.map(|key| h_flex().child(key)))
            .into_any_element()
    }

    fn sign_in_body(&self, sign_in: &SigningIn, cx: &mut Context<Self>) -> AnyElement {
        let texts = t();
        let quiet = Palette::of(cx).card_quiet;
        let body = v_flex().gap(px(GAP));
        let ended = matches!(sign_in.signing, Signing::Done(_) | Signing::Failed(_));
        if !ended && sign_in.whose == (Whose::Server { joins: true }) {
            return body
                .child(div().text_color(quiet).child(texts.server_connects))
                .into_any_element();
        }
        match &sign_in.signing {
            Signing::Preparing => body
                .child(div().text_color(quiet).child(texts.sign_in_prepares))
                .into_any_element(),
            Signing::At { address, opened } => {
                let host = text::revealed(&glut::mcp::elicit::host_of(address));
                let about = if *opened {
                    texts.sign_in_waits
                } else {
                    texts.sign_in_about
                };
                // The way back by hand: for a browser that could not reach this program.
                let back = opened.then(|| {
                    v_flex()
                        .gap(px(GAP / 2.))
                        .child(div().text_sm().text_color(quiet).child(texts.sign_in_paste))
                        .child(TextField::new(&sign_in.field).name(texts.sign_in_pasted))
                });
                let tokens = sign_in.tokens.as_ref().map(|host| {
                    let host = text::revealed(host);
                    let said = fill(texts.server_tokens_from, &[("host", &host)]);
                    Notice::new("sign-in-tokens", NoticeTone::Warning, said)
                });
                body.child(div().child(fill(about, &[("host", &host)])))
                    .children(tokens)
                    .children((!opened).then(|| {
                        // The whole address, for the owner to see where it leads: no more of it than a dialog holds.
                        div()
                            .id("sign-in-address")
                            .max_h(grown(96.))
                            .overflow_y_scroll()
                            .font_family(mono_of(cx))
                            .text_xs()
                            .text_color(quiet)
                            .child(text::revealed(address))
                    }))
                    .children(back)
                    .into_any_element()
            }
            Signing::Done(words) => body
                .child(Notice::new(
                    "sign-in-done",
                    NoticeTone::Success,
                    text::clean(words),
                ))
                .children(
                    sign_in
                        .welcome
                        .as_ref()
                        .map(|words| div().text_color(quiet).child(text::clean(words))),
                )
                .into_any_element(),
            Signing::Failed(reason) => body
                .child(Notice::new(
                    "sign-in-failed",
                    NoticeTone::Danger,
                    text::clean(reason),
                ))
                .into_any_element(),
        }
    }

    /// The page of a session that cannot begin yet: what is missing, and the ways to it.
    pub(in crate::window) fn lacking_page(
        &self,
        lacking: &Lacking,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let texts = t();
        let quiet = Palette::of(cx).quiet;
        let list = Providers::load(&self.home).unwrap_or_default();
        let (title, about) = match lacking {
            Lacking::Provider => (texts.setup_title.to_owned(), texts.setup_about.to_owned()),
            Lacking::Default => (texts.setup_default.to_owned(), String::new()),
            Lacking::Key(id) => {
                let signs = list.providers.get(id).is_some_and(Entry::signs_in);
                let title = if signs {
                    texts.setup_signed_out
                } else {
                    texts.setup_no_key
                };
                let name = named(&self.home, id);
                (fill(title, &[("name", &name)]), String::new())
            }
            Lacking::Model(id) => {
                let name = named(&self.home, id);
                (
                    fill(texts.setup_no_model, &[("name", &name)]),
                    String::new(),
                )
            }
        };
        let rows = self.ways(lacking, &list.providers, cx);
        let mut card = Card::new();
        for (at, row) in rows.into_iter().enumerate() {
            if at > 0 {
                card = card.child(Divider::new());
            }
            card = card.child(row);
        }
        let head = v_flex()
            .gap(px(GAP / 2.))
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .children((!about.is_empty()).then(|| div().text_color(quiet).child(about)));
        div()
            .id("setup")
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .min_h_full()
                    .items_center()
                    .justify_center()
                    .p(px(PAD))
                    .child(
                        v_flex()
                            .w_full()
                            .max_w(grown(SETUP_WIDTH))
                            .gap(px(GAP))
                            .child(head)
                            .child(card),
                    ),
            )
            .into_any_element()
    }

    /// The rows of that page: what is missing first, then the providers there are, then the ways to a new one.
    fn ways(
        &self,
        lacking: &Lacking,
        there: &BTreeMap<String, Entry>,
        cx: &mut Context<Self>,
    ) -> Vec<SettingRow> {
        let texts = t();
        let row = |id: String,
                   name: String,
                   about: String,
                   key: (&'static str, bool),
                   act: Act,
                   cx: &mut Context<Self>| {
            let (label, primary) = key;
            let press = Key::new(SharedString::from(id), label);
            let press = if primary { press.primary() } else { press };
            SettingRow::new(name)
                .detail(about)
                .control(press.on_click(cx.listener(move |view, _, _, cx| act(view, cx))))
        };
        let mut rows = Vec::new();
        let missing = match lacking {
            Lacking::Key(id) | Lacking::Model(id) => Some(id.as_str()),
            Lacking::Provider | Lacking::Default => None,
        };
        if let Some(id) = missing {
            let entry = there.get(id);
            let name = named(&self.home, id);
            let to = id.to_owned();
            let signs = entry.is_some_and(Entry::signs_in);
            rows.push(match lacking {
                Lacking::Model(_) => row(
                    format!("lacks-{id}"),
                    name,
                    texts.setup_model_about.to_owned(),
                    (texts.model_choose, true),
                    Box::new(move |view, cx| {
                        view.choose_model_for(Target::Provider(to.clone()), cx);
                    }),
                    cx,
                ),
                _ if signs => row(
                    format!("lacks-{id}"),
                    name,
                    glut_app::texts::t().way_sign_in.to_owned(),
                    (texts.sign_in, true),
                    Box::new(move |view, cx| view.sign_in(to.clone(), cx)),
                    cx,
                ),
                _ => row(
                    format!("lacks-{id}"),
                    name,
                    entry
                        .and_then(|entry| catalog::known(&entry.kind))
                        .map_or(glut_app::texts::t().way_key, way_said)
                        .to_owned(),
                    (texts.key_give, true),
                    Box::new(move |view, cx| {
                        if let Err(reason) = view.ask_key(&to, cx) {
                            view.stage_says(reason, cx);
                        }
                    }),
                    cx,
                ),
            });
        }
        for (id, entry) in there {
            if Some(id.as_str()) == missing {
                continue;
            }
            let to = id.clone();
            rows.push(row(
                format!("take-{id}"),
                named(&self.home, id),
                text::clean(entry.model.as_deref().unwrap_or_default()),
                (texts.provider_take, false),
                Box::new(move |view, cx| view.start_on(&to, cx)),
                cx,
            ));
        }
        let known = FIRST.into_iter().filter(|id| !there.contains_key(*id));
        // One missing thing has its own way first; the rest is for a first provider.
        let known = known.filter(|_| matches!(lacking, Lacking::Provider));
        for known in known.filter_map(catalog::known) {
            let primary = rows.is_empty();
            rows.push(row(
                format!("way-{}", known.id),
                name_of(known).to_owned(),
                format!("{} {}", way_said(known), first_said(known))
                    .trim()
                    .to_owned(),
                (texts.provider_take, primary),
                Box::new(move |view, cx| view.take_known(known, cx)),
                cx,
            ));
        }
        rows.push(row(
            "way-others".to_owned(),
            texts.setup_others.to_owned(),
            texts.setup_others_about.to_owned(),
            (texts.setup_others_key, false),
            Box::new(|view, cx| view.add_provider(cx)),
            cx,
        ));
        rows
    }
}

/// `lines` as they are, one under the other: what the owner judges before a yes. Where the dialog has not the room, it
/// scrolls, and its yes waits for the end ([`GlutWindow::yes_once_read`]).
pub(in crate::window) fn whole_lines(lines: Vec<String>, cx: &App) -> impl IntoElement + use<> {
    let lines = lines.into_iter().map(|line| div().w_full().child(line));
    v_flex()
        .w_full()
        .gap(px(GAP / 2.))
        .font_family(mono_of(cx))
        .text_xs()
        .text_color(Palette::of(cx).ink)
        .children(lines)
}

/// What a first provider is good for, beside the way to it.
fn first_said(known: &Known) -> &'static str {
    match known.id {
        "openrouter" => t().first_openrouter,
        "ollama" => t().first_ollama,
        _ => "",
    }
}

/// What the dialog of an endpoint is called: a new one, or the address of the one it changes.
fn endpoint_title(own: &Endpoint) -> String {
    match &own.of {
        Some((id, _)) => fill(t().endpoint_change_of, &[("name", &text::clean(id))]),
        None => t().provider_own.to_owned(),
    }
}
