//! `glut-gui`: Glut in a window of its own (glut-notes/plans/glut-gui.md) — the same sessions, gate, sandbox and
//! store as the terminal's (`glut_app`), drawn by Schimmer on GPUI.
//!
//! ```sh
//! glut-gui            # the project open last, the panel listing every project
//! glut-gui <folder>   # straight into a session of that folder
//! ```

mod card;
mod folds;
mod live;
mod login_path;
mod look;
mod menus;
mod panel;
mod pill;
mod place;
mod settings;
mod talk;
mod texts;
mod window;

use std::path::PathBuf;
use std::process::ExitCode;

use std::borrow::Cow;

use gpui_kit::assets::Assets;
use gpui_kit::*;
use schimmer::shell::{self, Colours, OwnColours};
use schimmer::theme;

// The icons the window shows beyond the ones gpui-kit embeds by default: one that is missing here draws as nothing.
gpui_kit::assets::icon_assets!(
    ExtraIcons,
    [
        MessageSquare,
        List,
        FileDiff,
        GitBranch,
        Pencil,
        Pin,
        PinOff,
        Trash,
        FolderPlus,
        FolderX,
    ]
);

/// gpui-kit's icons and the window's extra ones.
struct GlutAssets;

impl AssetSource for GlutAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match ExtraIcons.load(path)? {
            Some(bytes) => Ok(Some(bytes)),
            None => Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

/// Glut's ember, the one accent (the site's `--ember`), on the dark ground and — deeper, to stand out — on the light.
const EMBER_DARK: u32 = 0xff7a1a;
const EMBER_LIGHT: u32 = 0xc4570a;

fn main() -> ExitCode {
    login_path::adopt();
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
    application().with_assets(GlutAssets).run(move |cx| {
        gpui_kit::init(cx);
        window::identify(cx);
        theme::install(cx);
        shell::bind_keys(cx);
        shell::colours(ember(), cx);
        look::start(home.clone(), cx);
        menus::install(cx);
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use gpui_kit::AssetSource as _;

    use super::GlutAssets;

    /// Every `IconName::…` named in the sources under `folder`, as the path its picture is loaded from.
    fn icons_named(folder: &Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(folder).expect("the sources") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                icons_named(&path, found);
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("a source file");
            for named in text.split("IconName::").skip(1) {
                let name: String = named
                    .chars()
                    .take_while(char::is_ascii_alphanumeric)
                    .collect();
                if name.is_empty() {
                    continue;
                }
                let mut file = String::new();
                for letter in name.chars() {
                    if letter.is_ascii_uppercase() && !file.is_empty() {
                        file.push('-');
                    }
                    file.push(letter.to_ascii_lowercase());
                }
                found.push(format!("icons/{file}.svg"));
            }
        }
    }

    #[test]
    fn every_icon_the_window_names_is_embedded() {
        let mut named = Vec::new();
        icons_named(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut named,
        );
        assert!(named.contains(&"icons/folder-x.svg".to_owned()));
        named.retain(|path| GlutAssets.load(path).expect("a source of icons").is_none());
        assert_eq!(named, Vec::<String>::new(), "drawn as nothing");
    }
}
