//! `glut-gui`: Glut in a window of its own (glut-notes/plans/glut-gui.md) — the same sessions, gate, sandbox and
//! store as the terminal's (`glut_app`), drawn by Schimmer on GPUI.
//!
//! ```sh
//! glut-gui            # the project picker
//! glut-gui <folder>   # straight into a session of that folder
//! ```

mod live;
mod pill;
mod talk;
mod texts;
mod window;

use std::path::PathBuf;
use std::process::ExitCode;

use gpui_kit::assets::Assets;
use gpui_kit::*;
use schimmer::shell::{self, Colours, OwnColours};
use schimmer::theme::{self, Appearance, Glass};

/// Glut's ember, the one accent (the site's `--ember`), on the dark ground and — deeper, to stand out — on the light.
const EMBER_DARK: u32 = 0xff7a1a;
const EMBER_LIGHT: u32 = 0xc4570a;

fn main() -> ExitCode {
    let home = match glut::permissions::settings::home_dir() {
        Ok(home) => home,
        Err(err) => {
            eprintln!("glut-gui: {err}");
            return ExitCode::FAILURE;
        }
    };
    // The language `/language` kept, else the system's; Schimmer's own parts speak German or English.
    let kept = glut_app::prefs::Prefs::load(&home).language;
    glut_app::texts::apply(kept.as_deref(), None);
    schimmer::lang::set(match glut::lang::current() {
        glut::lang::Lang::De => schimmer::lang::Lang::De,
        _ => schimmer::lang::Lang::En,
    });
    let folder = match folder_named() {
        Ok(folder) => folder,
        Err(usage) => {
            eprintln!("{usage}");
            return ExitCode::FAILURE;
        }
    };
    // The sessions run on tokio, as long as the process does: GPUI's run never hands it back on every system.
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("glut-gui")
        .build()
    {
        Ok(runtime) => &*Box::leak(Box::new(runtime)),
        Err(err) => {
            eprintln!("glut-gui: {err}");
            return ExitCode::FAILURE;
        }
    };
    application().with_assets(Assets).run(move |cx| {
        gpui_kit::init(cx);
        theme::install(cx);
        shell::bind_keys(cx);
        shell::colours(ember(), cx);
        shell::dress(Appearance::System, Glass::default(), None, cx);
        window::open(home, runtime.handle().clone(), folder, cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
    ExitCode::SUCCESS
}

/// The folder named on the command line, if one is; more than one, or an option, is no way to start.
fn folder_named() -> Result<Option<PathBuf>, String> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if args.next().is_some()
        || first
            .as_ref()
            .is_some_and(|arg| arg.to_string_lossy().starts_with('-'))
    {
        return Err("usage: glut-gui [folder]".into());
    }
    // A folder named relative to where `glut-gui` was started, and through no link: the session's folder is a real one.
    first
        .map(|folder| {
            std::fs::canonicalize(&folder)
                .map_err(|err| format!("glut-gui: {}: {err}", PathBuf::from(folder).display()))
        })
        .transpose()
}

/// Schimmer's grounds left as they are, its accent Glut's ember.
fn ember() -> OwnColours {
    OwnColours {
        dark: Colours {
            accent: Some(rgb(EMBER_DARK).into()),
            ..Colours::default()
        },
        light: Colours {
            accent: Some(rgb(EMBER_LIGHT).into()),
            ..Colours::default()
        },
    }
}
