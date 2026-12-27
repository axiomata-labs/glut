//! `glut-gui look`: the window with an invented conversation, drawn into a picture without a screen (glut-gui G15) —
//! for looking at a page while it is built, and for the site's pictures. It reads and writes a home of its own in the
//! system's temporary folder, never the owner's, starts no session and asks no model.
//!
//! ```sh
//! cargo run -p glut-gui --features shots -- look --page conversation --shot page.png [--dark] [--glass]
//!     [--window 1280x860] [--scale 2] [--lang de] [--font Avenir] [--size 125] [--reading-font Charter]
//!     [--reading-size 125] [--code-font Menlo]
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use chrono::{Duration, Utc};
use glut::permissions::AskRequest;
use glut::planning::{TodoItem, TodoStatus};
use glut::providers::Providers;
use glut::{Event, Message};
use glut_app::marks::Marks;
use glut_app::session::Report;
use glut_app::store::{Mark, Session};
use schimmer::parts::{Mark as Stroke, MarkColour, MarkShape};
use serde_json::json;

use super::*;
use crate::pictures::Drawn;

mod arena;
mod aside;
mod behind;
mod changes;
mod house;
mod loops;
mod overview;
mod plans;
mod plugins;
mod providers;
mod questions;
mod servers;
mod subagents;
mod team;
mod trees;

/// The size a picture is drawn at where none is named, px.
const SIZE: (f32, f32) = (1280., 860.);
/// The pages that pose a question of [`questions`].
const QUESTIONS: [&str; 8] = [
    "keychain", "bare", "edit", "rename", "plan", "form", "page", "model",
];
/// Providers and the model each runs, for the card that asks for one.
const MODELS: [(&str, &str); 4] = [
    ("anthropic", "claude-opus-5-6"),
    ("deepseek", "deepseek-v4"),
    ("ollama", "qwen3.6:35b"),
    ("openrouter", "anthropic/claude-sonnet-5.6"),
];
/// What was answered in some of the kept sessions, for the search through them.
const SAID: [(&str, &str); 2] = [
    (
        "Read the settings from one place",
        "Three places read them on their own: the tray, the upload and the updater. The upload even falls back to a \
         limit of its own, which nobody set. I would have all three ask `settings.rs`.",
    ),
    (
        "Dark colours for the charts",
        "The chart of the uploads per hour keeps its light grid; the other two are done.",
    ),
];
/// What the answer of the page `diagram` draws.
const DIAGRAM: &str = "flowchart LR\n  send[Send the file] --> ok{Did it arrive?}\n  ok -->|yes| done[Done]\n  \
     ok -->|refused| up[Say why]\n  ok -->|dropped| tries{Third try?}\n  tries -->|no| wait[Wait, twice as long]\n  \
     wait --> send\n  tries -->|yes| up";
/// The project the samples are about.
const PROJECT: &str = "nordlicht";

/// What to draw, as the command line says it.
struct Sight {
    page: String,
    shot: PathBuf,
    size: (f32, f32),
    /// The picture's pixels to one of the window.
    scale: f32,
    /// The look, as `gui.json` has it.
    look: serde_json::Map<String, serde_json::Value>,
    /// A plugin's folder, as `glut plugin install` takes one: it draws the page `diagram`.
    plugin: Option<PathBuf>,
}

/// Draws the page the command line names.
pub fn look() -> ExitCode {
    let sight = match Sight::read(std::env::args().skip(2)) {
        Ok(sight) => sight,
        Err(usage) => {
            eprintln!("{usage}");
            return ExitCode::FAILURE;
        }
    };
    let home = std::env::temp_dir().join(format!("glut-gui-look-{}", std::process::id()));
    let drawn = draw(&sight, &home);
    std::fs::remove_dir_all(&home).ok();
    match drawn {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("glut-gui: no picture was taken: {err}");
            ExitCode::FAILURE
        }
    }
}

impl Sight {
    fn read(args: impl Iterator<Item = String>) -> std::result::Result<Self, String> {
        let usage = "usage: glut-gui look --page <page> --shot <file.png> [--dark] [--glass] [--window WxH] \
                     [--scale <times>] [--lang <code>] [--font|--reading-font|--code-font <name>] \
                     [--size|--reading-size <percent>] [--plugin <folder>]";
        let mut sight = Self {
            page: "conversation".into(),
            shot: PathBuf::new(),
            size: SIZE,
            scale: 1.,
            look: serde_json::Map::new(),
            plugin: None,
        };
        let percent = |size: &str| size.parse::<u16>().map_err(|_| usage);
        let mut lang = "en".to_owned();
        let mut args = args;
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or(usage);
            match arg.as_str() {
                "--page" => sight.page = value()?,
                "--shot" => sight.shot = value()?.into(),
                "--lang" => lang = value()?,
                "--window" => {
                    let size = value()?;
                    let (width, height) = size.split_once('x').ok_or(usage)?;
                    let side = |side: &str| side.parse::<f32>().map_err(|_| usage);
                    sight.size = (side(width)?, side(height)?);
                }
                "--plugin" => sight.plugin = Some(value()?.into()),
                "--scale" => sight.scale = value()?.parse().map_err(|_| usage)?,
                "--dark" => sight.wears("theme", "graphit"),
                "--glass" => sight.wears("glass", true),
                "--font" => sight.wears("font", value()?),
                "--reading-font" => sight.wears("readingFont", value()?),
                "--code-font" => sight.wears("codeFont", value()?),
                "--size" => sight.wears("fontSize", percent(&value()?)?),
                "--reading-size" => sight.wears("readingSize", percent(&value()?)?),
                _ => return Err(usage.into()),
            }
        }
        if sight.shot.as_os_str().is_empty() {
            return Err(usage.into());
        }
        glut_app::texts::apply(Some(&lang), None);
        crate::texts::tell_schimmer();
        Ok(sight)
    }

    fn wears(&mut self, name: &str, value: impl Into<serde_json::Value>) {
        self.look.insert(name.into(), value.into());
    }
}

fn draw(sight: &Sight, home: &Path) -> std::result::Result<(), String> {
    let project = home.join(PROJECT);
    std::fs::create_dir_all(&project).map_err(|err| err.to_string())?;
    keep_samples(home)?;
    if sight.page == "sessions" {
        keep_more(home)?;
    }
    if ["model", "setup-key", "remove"].contains(&sight.page.as_str()) {
        // The card lists the models the providers are known to have.
        let entries = MODELS.map(|(id, model)| (id, json!({"kind": id, "model": model})));
        let text = json!({"providers": BTreeMap::from(entries)}).to_string();
        std::fs::write(Providers::path(home), text).map_err(|err| err.to_string())?;
    }
    look::write(home, sight.look.clone())?;
    if sight.page == "unreadable" {
        // One comma too many, as a hand leaves it.
        let path = home.join(glut::providers::DIR).join(look::FILE);
        std::fs::write(path, "{\"theme\": \"graphit\",}\n").map_err(|err| err.to_string())?;
    }
    // Never driven past what the page itself reads: a session is only posed here.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .map_err(|err| err.to_string())?;
    let handle = runtime.handle().clone();
    let draws = sight.plugin.as_deref().map(|plugin| install(home, plugin));
    let draws = draws.transpose()?;
    let (home, page, size) = (home.to_owned(), sight.page.clone(), sight.size);
    schimmer::look::render_scaled(
        crate::GlutAssets,
        move |cx| {
            crate::dress(home.clone(), cx);
            if let Some(plugins) = draws {
                crate::diagram::Diagrams::pose(plugins, "mermaid", DIAGRAM, cx);
            }
            let opened = open_with(home, handle, size, cx, move |view, window, cx| {
                pose(view, &page, &project, window, cx);
            });
            cx.spawn(async move |_| opened.await.map(|(window, _)| window))
        },
        &sight.shot,
        sight.scale,
    )
    .map_err(|err| err.to_string())
}

/// The plugins of a home, the one from the folder `plugin` alone.
fn install(
    home: &Path,
    plugin: &Path,
) -> std::result::Result<Arc<glut_app::plugins::Plugins>, String> {
    let plugins = glut_app::plugins::open(home.join("plugins"))?;
    let offer = plugins.fetch(&plugin.display().to_string());
    let installed = offer.and_then(|offer| plugins.install(offer));
    installed.map_err(|err| err.to_string())?;
    Ok(plugins)
}

/// An answer that draws what it explains.
fn diagram(live: &mut Live) {
    live.kept.title = "How the upload tells errors apart".into();
    live.begin(
        "When does the upload try again, and when does it give up?",
        Vec::new(),
    );
    let mut turn = Turn { live, calls: 0 };
    turn.says(&format!(
        "It tries again only where the connection dropped. A refusal ends it at once, and after three tries the \
         last error goes up:\n\n```mermaid\n{DIAGRAM}\n```\n\nThe pause doubles each time: 200, 400 and 800 ms."
    ));
    live.ended(None, Vec::new());
}

/// Commands of the owner's own, a picture sent and answered, and two over the field.
fn pictures(live: &mut Live, view: &mut GlutWindow) {
    let drawn = |name: &str, (width, height): (u32, u32), hue: u8| {
        let image = image::RgbImage::from_fn(width, height, |x, y| {
            let bar = (x / (width / 9)) % 2 == 1 && height - y < (x * 7919 / width + 80) % height;
            image::Rgb(if bar { [hue, 120, 90] } else { [236, 236, 240] })
        });
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).ok()?;
        let image = glut::images::keep(&view.home, &bytes.into_inner(), 0).ok()?;
        Some(Picture {
            id: crate::asks::number(),
            name: Some(name.to_owned()),
            image,
            drawn: None,
        })
    };
    let sent = drawn("retries.png", (1280, 800), 210);
    live.talk.own("own-1", "git status --short", false);
    let changed = " M src/upload.rs\n?? tests/upload.rs\n";
    live.talk.own_over("own-1", true, changed, 0);
    let words = "This is the upload’s error rate since Monday. Which change fits the jump?";
    live.begin(words, sent.into_iter().collect());
    live.cancel = None;
    live.talk.event(&Event::AssistantText {
        turn: 1,
        text: "The jump starts right after the pause between two tries went from 2 s to 200 ms."
            .into(),
    });
    live.talk.own("own-2", "cargo test -p upload", true);
    view.pictures = [
        ("Screenshot at 14.02.11.png", (900, 1200), 90),
        ("before.png", (640, 480), 40),
    ]
    .into_iter()
    .filter_map(|(name, size, hue)| drawn(name, size, hue))
    .collect();
    view.reading_pictures.push(super::attach::Coming {
        id: 0,
        name: Some("after.png".to_owned()),
        drawn: None,
        _task: Task::ready(()),
    });
}

impl GlutWindow {
    /// An arrow, a frame and a few words on the first picture over the field: painted into it, or — `open` — in the
    /// room they are drawn in.
    fn pose_drawn(&mut self, open: bool, cx: &mut Context<Self>) {
        let Some(picture) = self.pictures.first_mut() else {
            return;
        };
        let words = "This bar".to_owned();
        let shapes = [
            MarkShape::Rectangle {
                from: point(290., 420.),
                to: point(410., 1180.),
            },
            MarkShape::Arrow {
                from: point(560., 300.),
                to: point(430., 410.),
            },
            MarkShape::Words {
                at: point(570., 250.),
                words,
            },
        ];
        let drawn = Drawn {
            under: picture.image.clone(),
            name: picture.name.clone(),
            markup: shapes
                .map(|shape| Stroke::new(shape, MarkColour::Red))
                .into_iter()
                .collect(),
        };
        if let Ok(image) = drawn.keep(&self.home) {
            (picture.image, picture.name) = (image, Some(drawn.called()));
        }
        picture.drawn = Some(drawn);
        let id = picture.id;
        if open {
            self.draw_on_waiting(id, cx);
        }
    }
}

/// Puts the window where `page` wants it.
fn pose(
    view: &mut GlutWindow,
    page: &str,
    project: &Path,
    window: &mut Window,
    cx: &mut Context<GlutWindow>,
) {
    view.active = true;
    if page == "empty" {
        return;
    }
    view.project = Some(project.to_owned());
    view.panel
        .update(cx, |panel, cx| panel.of(Some(project.to_owned()), cx));
    let mut live = Box::new(live(project));
    overview::prepare(&mut live, page, project);
    match page {
        "new" | "folders" | "overview-empty" => {}
        "heavy" | "crowded" => heavy(&mut live, page == "crowded"),
        "lists" => lists(&mut live),
        "editor" => live.editor.named_for_tests("VS Code"),
        "queued" => {
            talk(&mut live, "working");
            live.interject("Use the pause the server suggests, if it sends one.");
            live.wait(
                "Then bump the version and write the changelog.".into(),
                Vec::new(),
            );
            live.wait("/compact".into(), Vec::new());
        }
        "held" => {
            talk(&mut live, page);
            live.wait(
                "Then bump the version and write the changelog.".into(),
                Vec::new(),
            );
        }
        "stopped" | "spent" => {
            talk(&mut live, "working");
            let spent = page == "spent";
            // The sample's model has no price: its budget counts tokens.
            let most = if spent { 100_000 } else { 1_000_000 };
            live.kept.budget = Some(glut_app::budget::Budget::Tokens(most));
            live.kept.used_tokens = Some(100_000);
            live.pose_stopped(spent);
        }
        "suggested" => {
            talk(&mut live, "conversation");
            let reply = "Yes, use the pause the server suggests, and cap it at 30 seconds.";
            live.offer.stands_for_tests(reply);
        }
        "diagram" | "diagram-large" => diagram(&mut live),
        "pictures" | "picture" | "picture-drawn" | "picture-drawing" => pictures(&mut live, view),
        page if page.starts_with("subagents") => {
            *live = subagents::live(project, page, &view.runtime);
            view.quitting = page == "subagents-quit";
        }
        "compacting" => {
            talk(&mut live, page);
            live.work = Some(crate::live::Work::Compacting);
            live.cancel = Some(glut::Cancel::new());
            live.talk.begin();
        }
        _ => talk(&mut live, page),
    }
    questions::pose(&mut live, page);
    if page == "steps" {
        // The thought and every step, unfolded.
        let id = live.kept.id.clone();
        let rows = ["1", "2", "3", "4"].map(|call| format!("{id}/call/call-{call}/1"));
        view.turned.extend(
            rows.into_iter()
                .chain([format!("{id}/1")])
                .map(SharedString::from),
        );
    }
    if page == "heavy" {
        let id = live.kept.id.clone();
        let rows =
            ["1", "2", "5"].map(|call| SharedString::from(format!("{id}/call/call-{call}/1")));
        view.turned.extend(rows);
    }
    view.stage = if page == "trust" {
        let tests = (1..=24).map(|n| format!("allow bash: cargo test --test part-{n} *"));
        Stage::Trusting {
            number: crate::asks::number(),
            wanted: Wanted::new(project.to_owned()),
            offered: [
                "allow bash: npm run *",
                "mcp server: tickets (npx tickets-mcp)",
            ]
            .map(str::to_owned)
            .into_iter()
            .chain(tests)
            .collect(),
            settle: Settle::default(),
        }
    } else {
        Stage::Talking(live)
    };
    let written = match page {
        "commands" => "/",
        "command" => "/mo",
        "hint" => "/provider ",
        "pictures" => "!cargo test -p upload",
        "files" => "Look at @upl",
        _ => "",
    };
    if page == "files" {
        let names = ["src/upload.rs", "tests/upload.rs", "docs/uploading.md"];
        view.know_files(names.map(str::to_owned).into());
    }
    if page == "secret" {
        let secret = format!("The key is sk-or-v1-{}", "a1b2c3d4".repeat(8));
        view.asking = Some(commands::Question::Secrets {
            words: secret,
            kinds: vec!["OpenRouter key".into()],
            how: How::Now,
        });
    }
    if page == "link" {
        view.ask_link("https://docs.example.org/upload/retry?from=glut#pauses", cx);
    }
    if !written.is_empty() {
        view.input.update(cx, |field, cx| {
            field.insert(written, window, cx);
            field.focus_handle(cx).focus(window, cx);
        });
    }
    match page {
        "changes" | "comment" | "step" | "rewind" => {
            changes::pose(view, page, project, window, cx);
        }
        "folders" => folders(view, project, cx),
        "find" => view.look_for("connection", cx),
        "find-step" => {
            view.look_for("upload::re", cx);
            view.find_on(true, cx);
        }
        "find-none" => view.look_for("camel", cx),
        page if page.starts_with("aside") => aside::pose(view, page),
        "search" | "search-none" => {
            let words = if page == "search" { "upload" } else { "camel" };
            view.panel.update(cx, |panel, cx| {
                panel.focus_search(window, cx);
                panel.search_for(words, window, cx);
            });
        }
        "sessions" => {
            let other = project.with_file_name("atelier");
            view.panel.update(cx, |panel, _| panel.peek(other));
        }
        "settings" | "unreadable" => {
            view.page = PageKind::Settings;
            view.settings.update(cx, |settings, _| settings.show_look());
        }
        "vim" | "vim-visual" | "vim-insert" => view.pose_vim(page, window, cx),
        "written-out" => view.pose_out(),
        "blocks" => view.read_blocks(cx),
        "picture" => {
            if let Some(picture) = view.pictures.first() {
                view.show_waiting(picture.id, cx);
            }
        }
        "diagram-large" => view.show_drawing("mermaid", DIAGRAM, cx),
        "picture-drawn" => view.pose_drawn(false, cx),
        "picture-drawing" => view.pose_drawn(true, cx),
        "settings-keys" => {
            view.page = PageKind::Settings;
            view.settings.update(cx, |settings, cx| {
                settings.show_keys(cx);
            });
        }
        "settings-writing" => {
            view.page = PageKind::Settings;
            let writes = crate::settings::Writes {
                vim: true,
                editor: Some("nvim +{line} {file}".into()),
                editors: glut_app::prefs::EDITORS.to_vec(),
                terminal: Some("Ghostty"),
                terminals: vec!["Ghostty", "Terminal"],
            };
            view.settings.update(cx, |page, cx| {
                page.know_writing(writes, cx);
                page.show_writing();
            });
        }
        "failed" => {
            view.stage = Stage::Failed {
                reason: "the folder holds a .glut/settings.json that cannot be read".into(),
                wanted: Some(Box::new(Wanted::new(project.to_owned()))),
            };
        }
        page if page.starts_with("behind") => behind::pose(view, page, project, window, cx),
        page if page.starts_with("team") => team::pose(view, page, project, cx),
        page if page.starts_with("loop") => loops::pose(view, page, project, cx),
        page if page.starts_with("plans") => plans::pose(view, page, project, cx),
        page if page.starts_with("arena") => arena::pose(view, page, project, cx),
        page if page.starts_with("tree") => trees::pose(view, page, project, cx),
        page if page.starts_with("overview-") => overview::pose(view, page, cx),
        page if page.starts_with("plugin") => plugins::pose(view, page, window, cx),
        page if house::PAGES.contains(&page) => house::pose(view, page, cx),
        page if servers::PAGES.contains(&page) => {
            servers::pose(view, page, project, window, cx);
        }
        page if providers::PAGES.contains(&page) => {
            providers::pose(view, page, project, window, cx);
        }
        _ => {}
    }
    cx.notify();
}

/// A session of samples: no model behind it, nothing it could run.
fn live(project: &Path) -> Live {
    let (parts, mut engine) = session::for_tests();
    engine.provider = "openrouter".into();
    engine.endpoint.model = "anthropic/claude-sonnet-5.6".into();
    engine.window = Some((200_000, "openrouter"));
    let (reports, inbox) = mpsc::unbounded_channel();
    let inbox = Arc::new(tokio::sync::Mutex::new(inbox));
    let mut live = Live::new(
        Wanted::new(project.to_owned()),
        parts,
        engine,
        reports,
        inbox,
    );
    live.kept.cost = Some(0.0842);
    live
}

/// The invented conversation, as far as `page` wants it.
fn talk(live: &mut Live, page: &str) {
    live.kept.title = "Retry the upload when the connection drops".into();
    live.begin(
        "The upload gives up when the wifi drops for a second. Can you make it retry, and add a test?",
        Vec::new(),
    );
    let mut turn = Turn { live, calls: 0 };
    turn.thinks(
        "The upload lives in src/upload.rs. I should read it and see how errors are told apart.",
    );
    turn.says("I'll look at how the upload handles errors first.");
    turn.call(
        "read_file",
        r#"{"path":"src/upload.rs"}"#,
        "pub async fn upload(file: &Path) -> Result<()> {\n    client.put(url).send().await?;\n    Ok(())\n}",
        true,
    );
    turn.call(
        "bash",
        r#"{"command":"rg -n 'upload\\(' src tests"}"#,
        "src/main.rs:41:    upload(&file).await?;\ntests/upload.rs:9:    upload(&sample).await.unwrap();",
        true,
    );
    turn.todo(&[
        ("Tell a dropped connection from a refusal", TodoStatus::Done),
        ("Retry with a growing pause", TodoStatus::InProgress),
        ("A test with a server that drops twice", TodoStatus::Pending),
    ]);
    turn.says(
        "A dropped connection and a refused upload end the same way now: `send()` fails and the error goes up. I'll \
         retry only the first kind, three times, with a growing pause:\n\n```rust\nlet mut pause = \
         Duration::from_millis(200);\nfor _ in 0..RETRIES {\n    match send(file).await {\n        Err(err) if \
         err.is_connect() => sleep(pause).await,\n        done => return done,\n    }\n    pause *= 2;\n}\n```",
    );
    turn.call(
        "edit_file",
        r#"{"path":"src/upload.rs","old":"client.put(url).send().await?;","new":"let mut pause = Duration::from_millis(200);"}"#,
        "edited src/upload.rs (+11 -1)",
        true,
    );
    turn.call(
        "bash",
        r#"{"command":"cargo test upload"}"#,
        "running 3 tests\ntest upload::sends ... ok\ntest upload::refused_is_final ... ok\ntest upload::retries ... FAILED\n\nassertion failed: left 1, right 3",
        false,
    );
    if page == "ask" {
        turn.ask(
            "bash",
            "cargo test upload -- --nocapture --test-threads=1",
            &["cargo test *", "cargo *"],
        );
        return;
    }
    if page == "working" || QUESTIONS.contains(&page) {
        turn.says("The test server closes the socket too early. ");
        return;
    }
    turn.says(
        "The upload now retries **three times** when the connection drops, waiting 200, 400 and 800 ms. A refusal \
         still ends at once.\n\n| Case | Before | Now |\n|---|---|---|\n| Connection drops | fails | retries |\n| \
         Server refuses | fails | fails at once |\n\nThe new test in `tests/upload.rs` drops the first two \
         connections and passes.",
    );
    live.ended(None, vec![Message::user("sample")]);
}

/// What commands answer with: a list to pick from, a long one, what changed, what failed.
fn lists(live: &mut Live) {
    use crate::talk::{Does, Entry, List, Part};

    live.engine.endpoint.effort = Some(glut::Effort::High);
    let entry = |name: &str, about: &str, now| Entry {
        name: name.into(),
        about: about.into(),
        now,
        does: Does::Runs(name.into()),
    };
    if let Some(help) =
        crate::commands::help("", &[("deploy".into(), "Puts the site online".into())])
    {
        live.talk.offer(help);
    }
    live.talk.offer(List {
        title: tr!(model_title).into(),
        parts: vec![
            Part {
                name: "openrouter".into(),
                entries: vec![
                    entry("anthropic/claude-sonnet-5.6", "", true),
                    entry("deepseek/deepseek-v4", "", false),
                ],
            },
            Part {
                name: "ollama".into(),
                entries: vec![entry("qwen3.6:35b", "", false)],
            },
        ],
        foot: Some(t().models_foot.into()),
    });
    let model = "anthropic/claude-sonnet-5.6";
    let said = tr!(model_now, provider = "openrouter", model = model);
    live.talk.say(said, text::Tone::Fine);
    live.talk
        .say(tr!(no_command, name = "cmopact"), text::Tone::Fault);
    live.talk.say(
        fill(t().command_elsewhere, &[("name", &"vim")]),
        text::Tone::Heed,
    );
}

/// `/folder` with three folders beside the working one, one of them taken away since, and one that was refused.
fn folders(view: &mut GlutWindow, project: &Path, cx: &mut Context<GlutWindow>) {
    let home = view.home.clone();
    let Some(live) = view.live() else { return };
    let folders = live.parts.tools.folders().clone();
    let beside = [
        "Development/Axiomata-Foundation",
        "Development/Customers/A company with a rather long name/2026/raw data",
        "Documents/Notes",
    ];
    for name in beside.map(|below| home.join(below)) {
        let _ = std::fs::create_dir_all(&name);
        let checked = glut::folders::check(&name.to_string_lossy(), project, &home, &[]);
        let _ = checked.map(|folder| folders.add(folder));
    }
    view.pick(None, crate::talk::Does::Runs("folder".into()), cx);
    let Some(live) = view.live() else { return };
    let _ = folders.remove("~/Documents/Notes", project, &home);
    if let Err(refused) = glut_app::said::add_folder(&live.parts, "~/Development/axiomata-files") {
        live.talk.say(text::clean(&refused), text::Tone::Fault);
    }
}

/// What a conversation holds beside its plain steps: a subagent, a refusal, a host kept away, hidden secrets, an MCP
/// server's tool, a result and a command too long for their rows, a note. `crowded` ends it with a question over a full
/// task list.
fn heavy(live: &mut Live, crowded: bool) {
    live.kept.title = "Everything at once".into();
    live.begin(
        "Check the *whole* release:\n1. the tests\n2. what the server says",
        Vec::new(),
    );
    let mut turn = Turn { live, calls: 0 };
    turn.says("I'll have the tests looked at while I check the server.");
    turn.agent();
    turn.call(
        "bash",
        r#"{"command":"for name in staging production; do\n  curl --silent --fail \"https://$name.nordlicht.example/health\" --max-time 5 | jq '.status, .version, .started'\ndone"}"#,
        &(1..=60).map(|n| format!("health line {n}: ok, version 1.4.{n}\n")).collect::<String>(),
        true,
    );
    let named = turn.starts("bash", r#"{"command":"npm install"}"#);
    turn.judged(&named, "network", "stats.example", false, "not on the list");
    turn.event(Event::tool_result(
        1,
        &named,
        "bash",
        true,
        "added 212 packages",
    ));
    let named = turn.starts("bash", r#"{"command":"git push origin main"}"#);
    turn.judged(&named, "bash", "git push origin main", false, "you said no");
    turn.event(Event::tool_result(
        1,
        &named,
        "bash",
        false,
        "error: refused",
    ));
    turn.call(
        "mcp__sentry__search_issues",
        r#"{"query":"is:unresolved release:1.4"}"#,
        "[]",
        true,
    );
    let text = "a line of the changelog, quite like the one before it\n".repeat(120);
    let whole = serde_json::json!({ "path": "docs/CHANGELOG.md", "content": text });
    turn.call(
        "write_file",
        &whole.to_string(),
        "wrote docs/CHANGELOG.md",
        true,
    );
    turn.call("todo_write", r#"{"items":[]}"#, "ok", true);
    let named = turn.starts("read_file", r#"{"path":"deploy/config.toml"}"#);
    turn.event(Event::Masked {
        turn: 1,
        id: named.clone(),
        hidden: vec!["token".into(), "key".into()],
    });
    turn.event(Event::tool_result(
        1,
        &named,
        "read_file",
        true,
        "token = \"[hidden]\"",
    ));
    turn.live
        .talk
        .note("The provider was busy; asked again after 4 s.");
    if crowded {
        let long = "Compare what the release notes say with what the change really does, file by file, and write down \
                    every place where they differ";
        let tasks: Vec<(&str, TodoStatus)> = (0..50)
            .map(|at| {
                (
                    long,
                    if at < 3 {
                        TodoStatus::Done
                    } else {
                        TodoStatus::Pending
                    },
                )
            })
            .collect();
        turn.todo(&tasks);
        turn.ask(
            "bash",
            &format!(
                "cargo publish --dry-run {}",
                "--exclude nordlicht-tools ".repeat(30)
            ),
            &["cargo publish --dry-run *", "cargo publish *", "cargo *"],
        );
    }
}

/// The turn under way, told event by event as a run tells it.
struct Turn<'a> {
    live: &'a mut Live,
    calls: usize,
}

impl Turn<'_> {
    fn event(&mut self, event: Event) {
        self.live.take(Report::Event(event));
    }

    fn thinks(&mut self, text: &str) {
        self.event(Event::ReasoningDelta {
            turn: 1,
            text: text.into(),
        });
    }

    fn says(&mut self, text: &str) {
        self.event(Event::AssistantText {
            turn: 1,
            text: text.into(),
        });
        self.event(Event::Usage {
            turn: 1,
            input_tokens: 41_200,
            cached_input_tokens: 38_000,
            output_tokens: 320,
        });
    }

    fn call(&mut self, name: &str, arguments: &str, output: &str, ok: bool) {
        self.calls += 1;
        let id = format!("call-{}", self.calls);
        self.event(Event::tool_call(1, &id, name, arguments));
        self.event(Event::tool_result(1, &id, name, ok, output));
    }

    /// A call still running; its id.
    fn starts(&mut self, name: &str, arguments: &str) -> String {
        self.calls += 1;
        let id = format!("call-{}", self.calls);
        self.event(Event::tool_call(1, &id, name, arguments));
        id
    }

    fn judged(&mut self, id: &str, tool: &str, target: &str, allowed: bool, reason: &str) {
        self.event(Event::Permission {
            turn: 1,
            id: id.into(),
            tool: tool.into(),
            target: target.into(),
            allowed,
            reason: reason.into(),
        });
    }

    /// A subagent that took two steps and answered.
    fn agent(&mut self) {
        let id = self.starts(
            "task",
            r#"{"agent":"reviewer","description":"Look at the tests","prompt":"Which tests are missing?"}"#,
        );
        let told = [
            Event::tool_call(1, "a1", "grep", r#"{"pattern":"fn retries"}"#),
            Event::tool_result(1, "a1", "grep", true, "tests/upload.rs:41"),
            Event::tool_call(1, "a2", "read_file", r#"{"path":"tests/upload.rs"}"#),
            Event::tool_result(1, "a2", "read_file", true, "#[tokio::test]"),
            Event::Usage {
                turn: 1,
                input_tokens: 9_000,
                cached_input_tokens: 0,
                output_tokens: 1_840,
            },
        ];
        for event in told {
            self.event(Event::Sub {
                depth: 1,
                task: Some(id.clone()),
                event: Box::new(event),
            });
        }
        let answer = "Two cases are **not tested**:\n\n- the server closes in the middle\n- `RETRIES` is zero";
        self.event(Event::tool_result(1, &id, "task", true, answer));
    }

    fn todo(&mut self, items: &[(&str, TodoStatus)]) {
        self.event(Event::Todo {
            turn: 1,
            items: items
                .iter()
                .map(|(text, status)| TodoItem {
                    text: (*text).into(),
                    status: *status,
                })
                .collect(),
        });
    }

    fn ask(&mut self, tool: &str, target: &str, scopes: &[&str]) {
        self.calls += 1;
        self.event(Event::tool_call(
            1,
            &format!("call-{}", self.calls),
            tool,
            &serde_json::json!({ "command": target }).to_string(),
        ));
        let (reply, answer) = tokio::sync::oneshot::channel();
        // Held for the picture: a question nobody waits for would be dropped.
        std::mem::forget(answer);
        let request = AskRequest {
            tool: tool.into(),
            target: target.into(),
            scopes: scopes.iter().map(|scope| (*scope).to_owned()).collect(),
            from: None,
            plugin: None,
            keychain: false,
            unsandboxed: false,
            note: None,
        };
        self.live.take(Report::Ask(request, reply));
    }
}

/// Kept sessions for the panel, of this project and two others.
fn keep_samples(home: &Path) -> std::result::Result<(), String> {
    let samples: [(&str, &str, i64); 9] = [
        (PROJECT, "Why the tray icon blinks twice", 2),
        (PROJECT, "Read the settings from one place", 5),
        (PROJECT, "Release notes for 1.4", 26),
        (PROJECT, "The login page on a small screen", 30),
        (PROJECT, "Move the cache out of the database", 24 * 6),
        (PROJECT, "First look at the code", 24 * 20),
        ("atelier", "A table that sorts by two columns", 28),
        ("atelier", "Dark colours for the charts", 24 * 9),
        ("notes", "Turn the drafts into one page", 24 * 3),
    ];
    for (project, title, hours) in samples {
        keep(home, project, title, hours, None)?;
    }
    Ok(())
}

/// What a list of sessions holds besides: one pinned, one in a worktree, and a project whose folder is gone.
fn keep_more(home: &Path) -> std::result::Result<(), String> {
    let pinned = keep(home, PROJECT, "What we agreed on", 24 * 40, None)?;
    Marks::pin(home, &pinned, true)?;
    let branch = Some("glut/translate-the-help-texts");
    keep(home, PROJECT, "Translate the help texts", 1, branch)?;
    keep(home, "sketches", "A first sketch of the map", 24 * 12, None)?;
    std::fs::remove_dir(home.join("sketches")).map_err(|err| err.to_string())
}

/// Keeps a session of `project` called `title`, last worked in `hours` ago, and returns its id.
fn keep(
    home: &Path,
    project: &str,
    title: &str,
    hours: i64,
    branch: Option<&str>,
) -> std::result::Result<String, String> {
    let folder = home.join(project);
    std::fs::create_dir_all(&folder).map_err(|err| err.to_string())?;
    let mut kept = Session::new(&folder, "openrouter", "anthropic/claude-sonnet-5.6");
    kept.branch = branch.map(str::to_owned);
    kept.title = title.into();
    kept.project = Some(folder);
    kept.updated = Utc::now() - Duration::hours(hours);
    kept.created = kept.updated;
    kept.cost = Some(0.12);
    kept.conversation = vec![Message::user(title)];
    if let Some((_, says)) = SAID.iter().find(|(of, _)| *of == title) {
        kept.conversation.push(Message {
            role: glut::model::Role::Assistant,
            ..Message::user(*says)
        });
    }
    kept.marks = vec![Mark {
        at: Some(0),
        prompt: title.into(),
        run: None,
    }];
    let dir = Session::dir(home);
    std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
    let text = serde_json::to_string(&kept).map_err(|err| err.to_string())?;
    std::fs::write(dir.join(format!("{}.json", kept.id)), text).map_err(|err| err.to_string())?;
    Ok(kept.id)
}
