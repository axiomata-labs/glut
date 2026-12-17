//! How the window looked when the owner last used it: its theme, its glass and its rail, in `~/.glut/gui.json`, written
//! by Glut alone. Read before the window opens, so nothing jumps at the start. Until the owner chooses otherwise the
//! window opens on Papier, solid, its rail folded to its signs (owner, 2026-12-15). After Lohe's module of the same
//! name.

use std::path::{Path, PathBuf};

use gpui_kit::{App, Global, Window, WindowAppearance};
use schimmer::shell;
use schimmer::theme::{Appearance, Glass};
use serde_json::{Map, Value, json};

/// The file in `~/.glut`, and its values. Others in it (the window's place, a later
/// Glut's) are kept as they are.
const FILE: &str = "gui.json";
const THEME: &str = "theme";
const GLASS: &str = "glass";
const RAIL_FOLDED: &str = "railFolded";
const PANEL_FOLDED: &str = "panelFolded";

/// What is kept from one start to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// Papier, Graphit, or whichever the system's appearance asks for.
    pub appearance: Appearance,
    /// The desktop shows through, blurred; off, every surface is solid.
    pub glass: bool,
    /// The rail shows its signs alone.
    pub rail_folded: bool,
    /// The sessions' panel is folded away.
    pub panel_folded: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            appearance: Appearance::Light,
            glass: false,
            rail_folded: true,
            panel_folded: false,
        }
    }
}

impl Look {
    /// The look kept below `home`; the default for what the file does not say, and where it cannot be read.
    pub fn read(home: &Path) -> Self {
        let kept = values(home);
        let default = Self::default();
        let switch =
            |name: &str, default| kept.get(name).and_then(Value::as_bool).unwrap_or(default);
        Self {
            appearance: match kept.get(THEME).and_then(Value::as_str) {
                Some("papier") => Appearance::Light,
                Some("graphit") => Appearance::Dark,
                Some("system") => Appearance::System,
                _ => default.appearance,
            },
            glass: switch(GLASS, default.glass),
            rail_folded: switch(RAIL_FOLDED, default.rail_folded),
            panel_folded: switch(PANEL_FOLDED, default.panel_folded),
        }
    }

    /// Writes what differs from `kept`, the look as this window last read or wrote it: another window may have kept a
    /// choice of its own since, which this one knows nothing of.
    fn save(self, kept: Self, home: &Path) -> Result<(), String> {
        let theme = match self.appearance {
            Appearance::Light => "papier",
            Appearance::Dark => "graphit",
            Appearance::System => "system",
        };
        let mut values = values(home);
        if self.appearance != kept.appearance {
            values.insert(THEME.into(), json!(theme));
        }
        if self.glass != kept.glass {
            values.insert(GLASS.into(), json!(self.glass));
        }
        if self.rail_folded != kept.rail_folded {
            values.insert(RAIL_FOLDED.into(), json!(self.rail_folded));
        }
        if self.panel_folded != kept.panel_folded {
            values.insert(PANEL_FOLDED.into(), json!(self.panel_folded));
        }
        write(home, values)
    }
}

/// Writes `values` as the whole file below `home`.
pub(crate) fn write(home: &Path, values: Map<String, Value>) -> Result<(), String> {
    let text = format!("{:#}\n", Value::Object(values));
    let dir = home.join(glut::providers::DIR);
    let path = dir.join(FILE);
    glut::providers::make_private_dir(&dir)
        .and_then(|()| glut::providers::write_replacing(&dir, &path, text.as_bytes(), 0o644))
        .map_err(|err| format!("{}: {err}", path.display()))
}

/// What the file below `home` holds; nothing where it is missing or no object.
pub(crate) fn values(home: &Path) -> Map<String, Value> {
    std::fs::read_to_string(home.join(glut::providers::DIR).join(FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// The look shown now, the one the file is known to hold, and the home it is kept in.
struct Shown {
    look: Look,
    kept: Look,
    home: PathBuf,
}

impl Global for Shown {}

/// Shows the look kept below `home` from now on, and keeps its changes there. Call before the window opens.
pub fn start(home: PathBuf, cx: &mut App) {
    let look = Look::read(&home);
    cx.set_global(Shown {
        look,
        kept: look,
        home,
    });
    dress(None, cx);
}

/// The look shown now.
pub fn now(cx: &App) -> Look {
    cx.try_global::<Shown>()
        .map_or_else(Look::default, |shown| shown.look)
}

/// Shows `look` in `window` and keeps it for the next start.
///
/// # Errors
///
/// A message when it cannot be kept: then the window stays as it is.
pub fn show(look: Look, window: &mut Window, cx: &mut App) -> Result<(), String> {
    keep(look, cx)?;
    dress(Some(window), cx);
    Ok(())
}

/// Keeps how the owner left the rail.
pub fn set_rail_folded(rail_folded: bool, cx: &mut App) {
    let look = now(cx);
    fold(
        Look {
            rail_folded,
            ..look
        },
        cx,
    );
}

/// Keeps how the owner left the sessions' panel.
pub fn set_panel_folded(panel_folded: bool, cx: &mut App) {
    let look = now(cx);
    fold(
        Look {
            panel_folded,
            ..look
        },
        cx,
    );
}

/// Keeps a fold. It shows already, so it counts even where it cannot be kept now: the next change that can be takes it
/// along.
fn fold(look: Look, cx: &mut App) {
    let kept = keep(look, cx);
    if cx.has_global::<Shown>() {
        cx.global_mut::<Shown>().look = look;
    }
    if let Err(reason) = kept {
        eprintln!("glut-gui: {reason}");
    }
}

/// The system turned light or dark: a window that follows it is dressed anew.
pub fn system_changed(window: &mut Window, cx: &mut App) {
    if now(cx).appearance == Appearance::System {
        dress(Some(window), cx);
    }
}

fn keep(look: Look, cx: &mut App) -> Result<(), String> {
    if cx.has_global::<Shown>() {
        let shown = cx.global_mut::<Shown>();
        look.save(shown.kept, &shown.home)?;
        shown.look = look;
        shown.kept = look;
    }
    Ok(())
}

/// Puts the look on. The system is told too: the blur behind the glass, the menus and the dialogs are its own, and on a
/// dark system they would lie dark under Papier. Glass turned on or off needs the `window`, whose ground it is.
fn dress(window: Option<&mut Window>, cx: &mut App) {
    let Look {
        appearance, glass, ..
    } = now(cx);
    cx.set_window_appearance(match appearance {
        Appearance::System => None,
        Appearance::Light => Some(WindowAppearance::Light),
        Appearance::Dark => Some(WindowAppearance::Dark),
    });
    let glass = Glass {
        on: glass,
        ..Glass::default()
    };
    shell::dress(appearance, glass, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_owner_chose_is_there_at_the_next_start_and_the_rest_of_the_file_stays() {
        let home = std::env::temp_dir().join(format!("glut-gui-look-{}", std::process::id()));
        let file = home.join(".glut").join(FILE);
        assert_eq!(Look::read(&home), Look::default(), "nothing kept yet");
        std::fs::create_dir_all(home.join(".glut")).expect("a scratch home");
        std::fs::write(
            &file,
            r#"{"theme":"pink","glass":1,"railFolded":false,"later":7}"#,
        )
        .expect("a file");
        let half = Look::read(&home);
        assert_eq!(half.appearance, Appearance::Light, "an unknown theme");
        assert!(!half.glass && !half.rail_folded);
        let mut kept = half;
        for appearance in Appearance::ALL {
            for (glass, rail_folded) in [(true, true), (true, false), (false, true)] {
                let look = Look {
                    appearance,
                    glass,
                    rail_folded,
                    panel_folded: glass,
                };
                look.save(kept, &home).expect("kept");
                assert_eq!(Look::read(&home), look);
                kept = look;
            }
        }
        // Another window, opened before all this, folds its rail: the theme chosen meanwhile stays.
        let other = Look {
            rail_folded: !kept.rail_folded,
            ..half
        };
        let opened = Look {
            rail_folded: kept.rail_folded,
            ..half
        };
        other.save(opened, &home).expect("kept");
        let both = Look {
            rail_folded: other.rail_folded,
            ..kept
        };
        assert_eq!(Look::read(&home), both);
        assert_eq!(values(&home).get("later"), Some(&json!(7)));
        std::fs::remove_dir_all(&home).ok();
    }
}
