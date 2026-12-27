//! How the window looked when the owner last used it: its theme, its glass, its rail, and the typefaces and sizes its
//! words stand in, in `~/.glut/gui.json`, written by Glut alone. Read before the window opens, so nothing jumps at the
//! start. Until the owner chooses otherwise the window opens on Papier, solid, its rail folded to its signs (owner,
//! 2026-12-15). A file that cannot be read is never written over: the settings say so, and set it aside at the owner's
//! word. After Lohe's module of the same name.

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use gpui_kit::{App, Global, IntoElement, Pixels, SharedString, Size, Window, WindowAppearance};
use schimmer::parts::Reading;
use schimmer::theme::{Appearance, Glass};
use schimmer::{font, shell};
use serde_json::{Map, Value, json};

use crate::overview::Tab;

/// The file in `~/.glut`, and its values. Others in it (the window's place, a later
/// Glut's) are kept as they are.
pub(crate) const FILE: &str = "gui.json";
const THEME: &str = "theme";
const GLASS: &str = "glass";
const RAIL_FOLDED: &str = "railFolded";
const PANEL_FOLDED: &str = "panelFolded";
const OVERVIEW_FOLDED: &str = "overviewFolded";
const OVERVIEW_TAB: &str = "overviewTab";
const WINDOW_NAME: &str = "windowName";
const WINDOW_ALONE: &str = "windowAlone";
const FONT: &str = "font";
const FONT_SIZE: &str = "fontSize";
const READING_FONT: &str = "readingFont";
const READING_SIZE: &str = "readingSize";
const CODE_FONT: &str = "codeFont";

/// The sizes the words can have, in percent of the look's own.
pub const SIZES: [u16; 9] = [75, 80, 90, 100, 110, 125, 150, 175, 200];
/// The longest name of a typeface taken from the file: more is none.
const MOST_NAME: usize = 100;
/// What an editor may have put before the file's text.
const BYTE_ORDER_MARK: char = '\u{feff}';
/// How many unreadable files are set aside beside each other.
const MOST_ASIDE: usize = 99;
/// The window that just holds words of the look's own size, px, and how much more of either side they need to stand
/// twice as large: smaller, a card's keys and the field would lie outside it.
const ROOM: (f32, f32) = (480., 360.);
const ROOM_TWICE: f32 = 280.;
/// The steps the words shrink by in a window too small for them: one per pixel would draw every line anew.
const ROOM_STEPS: f32 = 20.;

/// The typefaces and the sizes (in percent) the owner chose; `None` for what was never chosen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Letters {
    /// The interface: the rail, the lists, the menus and the settings.
    pub interface: Option<SharedString>,
    pub interface_size: Option<u16>,
    /// What is read and written: the conversation, a change, the field. `None` is as the interface.
    pub reading: Option<SharedString>,
    pub reading_size: Option<u16>,
    /// Code, wherever it stands.
    pub code: Option<SharedString>,
}

impl Letters {
    fn read(kept: &Map<String, Value>) -> Self {
        let name = |key: &str| {
            let name = kept.get(key)?.as_str()?.trim();
            (!name.is_empty() && name.len() <= MOST_NAME).then(|| name.to_owned().into())
        };
        let size = |key: &str| {
            let size = kept.get(key)?.as_u64()?;
            let (least, most) = (SIZES[0].into(), SIZES[SIZES.len() - 1].into());
            u16::try_from(size.clamp(least, most)).ok()
        };
        Self {
            interface: name(FONT),
            interface_size: size(FONT_SIZE),
            reading: name(READING_FONT),
            reading_size: size(READING_SIZE),
            code: name(CODE_FONT),
        }
    }

    /// Each with its name in the file; null where none was chosen.
    fn values(&self) -> [(&'static str, Value); 5] {
        let name = |name: &Option<SharedString>| json!(name.as_ref().map(ToString::to_string));
        [
            (FONT, name(&self.interface)),
            (FONT_SIZE, json!(self.interface_size)),
            (READING_FONT, name(&self.reading)),
            (READING_SIZE, json!(self.reading_size)),
            (CODE_FONT, name(&self.code)),
        ]
    }

    /// The next size of what is read, from `now` percent; the last one stays.
    fn next(now: u16, larger: bool) -> u16 {
        let next = if larger {
            SIZES.iter().find(|size| **size > now)
        } else {
            SIZES.iter().rev().find(|size| **size < now)
        };
        next.copied().unwrap_or(now)
    }
}

/// What is kept from one start to the next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    /// Papier, Graphit, or whichever the system's appearance asks for.
    pub appearance: Appearance,
    /// The desktop shows through, blurred; off, every surface is solid.
    pub glass: bool,
    /// The rail shows its signs alone.
    pub rail_folded: bool,
    /// The sessions' panel is folded away.
    pub panel_folded: bool,
    /// The overview beside the conversation is folded away, and the tab it showed last.
    pub overview_folded: bool,
    pub overview_tab: Tab,
    /// What the words stand in.
    pub letters: Letters,
    /// What the owner calls this window among the Glut windows of the machine; `None`: Glut names it.
    pub window_name: Option<String>,
    /// It takes no message from them.
    pub window_alone: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            appearance: Appearance::Light,
            glass: false,
            rail_folded: true,
            panel_folded: false,
            overview_folded: true,
            overview_tab: Tab::Plan,
            letters: Letters::default(),
            window_name: None,
            window_alone: false,
        }
    }
}

impl Look {
    /// The look kept below `home`; the default for what the file does not say, and where it cannot be read.
    pub fn read(home: &Path) -> Self {
        let kept = values(home).unwrap_or_default();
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
            overview_folded: switch(OVERVIEW_FOLDED, default.overview_folded),
            overview_tab: kept
                .get(OVERVIEW_TAB)
                .and_then(Value::as_str)
                .and_then(Tab::kept_as)
                .unwrap_or(default.overview_tab),
            letters: Letters::read(&kept),
            window_name: kept
                .get(WINDOW_NAME)
                .and_then(Value::as_str)
                .map(str::to_owned),
            window_alone: switch(WINDOW_ALONE, default.window_alone),
        }
    }

    /// Writes what differs from `kept`, the look as this window last read or wrote it: another window may have kept a
    /// choice of its own since, which this one knows nothing of.
    fn save(&self, kept: &Self, home: &Path) -> Result<(), String> {
        let theme = match self.appearance {
            Appearance::Light => "papier",
            Appearance::Dark => "graphit",
            Appearance::System => "system",
        };
        let mut values = values(home)?;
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
        if self.overview_folded != kept.overview_folded {
            values.insert(OVERVIEW_FOLDED.into(), json!(self.overview_folded));
        }
        if self.overview_tab != kept.overview_tab {
            values.insert(OVERVIEW_TAB.into(), json!(self.overview_tab.key()));
        }
        if self.window_name != kept.window_name {
            values.insert(WINDOW_NAME.into(), json!(self.window_name));
        }
        if self.window_alone != kept.window_alone {
            values.insert(WINDOW_ALONE.into(), json!(self.window_alone));
        }
        for ((key, chosen), (_, before)) in
            self.letters.values().into_iter().zip(kept.letters.values())
        {
            if chosen == before {
                continue;
            }
            if chosen.is_null() {
                values.remove(key);
            } else {
                values.insert(key.into(), chosen);
            }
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

/// What the file below `home` holds; nothing where there is none.
///
/// # Errors
///
/// Why it cannot be read. Nothing is written over it then: one comma too many would cost the owner all of it.
pub(crate) fn values(home: &Path) -> Result<Map<String, Value>, String> {
    let path = home.join(glut::providers::DIR).join(FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Map::new()),
        Err(err) => return Err(format!("{}: {err}", path.display())),
    };
    let text = text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(&text);
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    serde_json::from_str(text).map_err(|err| format!("{}: {err}", path.display()))
}

/// Moves the file below `home` out of the way, beside those set aside before; where it lies now.
fn move_aside(home: &Path) -> Result<PathBuf, String> {
    let dir = home.join(glut::providers::DIR);
    let from = dir.join(FILE);
    let to = (1..=MOST_ASIDE)
        .map(|at| dir.join(format!("gui.unreadable-{at}.json")))
        .find(|path| path.symlink_metadata().is_err())
        .ok_or_else(|| format!("{}: {MOST_ASIDE}", dir.display()))?;
    std::fs::rename(&from, &to).map_err(|err| format!("{}: {err}", from.display()))?;
    Ok(to)
}

/// The look shown now, the one the file is known to hold, and the home it is kept in.
struct Shown {
    look: Look,
    kept: Look,
    home: PathBuf,
    /// Why the file cannot be read.
    unreadable: Option<String>,
    /// The largest scale of words the window has room for.
    room: f32,
}

impl Global for Shown {}

/// Shows the look kept below `home` from now on, and keeps its changes there. Call before the window opens.
pub fn start(home: PathBuf, cx: &mut App) {
    let look = Look::read(&home);
    cx.set_global(Shown {
        kept: look.clone(),
        look,
        unreadable: values(&home).err(),
        home,
        room: f32::MAX,
    });
    dress(None, cx);
}

/// The look shown now.
pub fn now(cx: &App) -> Look {
    cx.try_global::<Shown>()
        .map_or_else(Look::default, |shown| shown.look.clone())
}

/// Why the file cannot be read, as it was found last: until it can, nothing is kept in it.
pub fn unreadable(cx: &App) -> Option<&str> {
    cx.try_global::<Shown>()?.unreadable.as_deref()
}

/// Sets the file that cannot be read aside, and begins a new one with what is shown now; where the old one lies.
pub fn set_aside(cx: &mut App) -> Result<PathBuf, String> {
    let shown = cx.global_mut::<Shown>();
    let aside = move_aside(&shown.home)?;
    shown.unreadable = None;
    shown.kept = Look::default();
    keep(now(cx), cx)?;
    Ok(aside)
}

/// The largest scale of words a window of `size` has room for.
fn room_in(size: Size<Pixels>) -> f32 {
    let (width, height) = (f32::from(size.width), f32::from(size.height));
    let spare = (width - ROOM.0).min(height - ROOM.1).max(0.);
    1. + (spare / ROOM_TWICE * ROOM_STEPS).floor() / ROOM_STEPS
}

/// The window is `size` large now: words too large for it stand smaller until it is larger again, as the owner chose
/// them for a window that holds them.
pub fn fit(size: Size<Pixels>, cx: &mut App) {
    if !cx.has_global::<Shown>() {
        return;
    }
    let shown = cx.global_mut::<Shown>();
    let before = std::mem::replace(&mut shown.room, room_in(size));
    if shown.room != before {
        let letters = shown.look.letters.clone();
        scale(&letters, cx);
    }
}

fn room(cx: &App) -> f32 {
    cx.try_global::<Shown>()
        .map_or(f32::MAX, |shown| shown.room)
}

/// The percent the window holds at most, where `chosen` is more.
pub fn too_large(chosen: Option<u16>, cx: &App) -> Option<u16> {
    let room = room(cx);
    // Between a half and two, a whole number of steps.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    chosen
        .filter(|chosen| share(*chosen) > room)
        .map(|_| (room * 100.).round() as u16)
}

/// Scales the words of the whole interface, no larger than the window holds; every window is drawn anew.
fn scale(letters: &Letters, cx: &mut App) {
    let room = room(cx);
    let own = letters.interface_size.map(share);
    let wanted = own.unwrap_or_else(|| cx.text_scale_factor());
    shell::set_text_scale(if wanted > room { Some(room) } else { own }, cx);
}

/// The names of the typefaces there are, looked up once: only where the owner chose one.
struct Installed(HashSet<String>);

impl Global for Installed {}

/// Names the typefaces that are there: a test's window knows none of the system's.
#[cfg(test)]
pub fn install(names: &[&str], cx: &mut App) {
    cx.set_global(Installed(
        names.iter().map(|name| (*name).to_owned()).collect(),
    ));
}

/// Whether the typeface the owner chose is not there (any more): what it stood for then stands in Glut's own.
pub fn missing(family: Option<&SharedString>, cx: &mut App) -> bool {
    let Some(family) = family else {
        return false;
    };
    if !cx.has_global::<Installed>() {
        let names = cx.text_system().all_font_names();
        cx.set_global(Installed(names.into_iter().collect()));
    }
    !cx.global::<Installed>().0.contains(family.as_ref())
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

/// `content` in the typeface and the size the owner reads in: the conversation, a change, the field.
pub fn reading(content: impl IntoElement, cx: &App) -> Reading {
    let letters = now(cx).letters;
    let there = |family: &SharedString| {
        cx.try_global::<Installed>()
            .is_none_or(|installed| installed.0.contains(family.as_ref()))
    };
    Reading::new(content)
        .family(letters.reading.filter(there))
        .scale(letters.reading_size.map(|_| reading_scale(cx)))
}

/// How large what is read stands, of the look's own size.
pub fn reading_scale(cx: &App) -> f32 {
    let chosen = cx
        .try_global::<Shown>()
        .and_then(|shown| shown.look.letters.reading_size);
    chosen.map_or_else(|| shell::text_scale(cx), |size| share(size).min(room(cx)))
}

/// What is read a size larger or smaller; with `None` as large as the interface again.
pub fn size_reading(larger: Option<bool>, window: &mut Window, cx: &mut App) -> Result<(), String> {
    let mut look = now(cx);
    look.letters.reading_size = larger.map(|larger| {
        // Between a scale and its percent lies at most a rounding.
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let shown = (reading_scale(cx) * 100.).round() as u16;
        // In a window too small for the size chosen, larger goes on from that one, smaller from what is seen.
        let chosen = look.letters.reading_size.filter(|_| larger);
        Letters::next(chosen.unwrap_or(shown), larger)
    });
    show(look, window, cx)
}

fn share(percent: u16) -> f32 {
    f32::from(percent) / 100.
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

/// Keeps how the owner left the overview: folded away or not, and at which tab.
pub fn set_overview(overview_folded: bool, overview_tab: Tab, cx: &mut App) {
    let look = now(cx);
    if (look.overview_folded, look.overview_tab) == (overview_folded, overview_tab) {
        return;
    }
    fold(
        Look {
            overview_folded,
            overview_tab,
            ..look
        },
        cx,
    );
}

/// Keeps what this window is called among the Glut windows of the machine, and whether it keeps to itself.
pub fn set_window(name: Option<String>, alone: bool, cx: &mut App) -> Result<(), String> {
    let look = Look {
        window_name: name,
        window_alone: alone,
        ..now(cx)
    };
    keep(look, cx)
}

/// Keeps a fold. It shows already, so it counts even where it cannot be kept now: the next change that can be takes it
/// along.
fn fold(look: Look, cx: &mut App) {
    let kept = keep(look.clone(), cx);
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
        shown.unreadable = values(&shown.home).err();
        look.save(&shown.kept, &shown.home)?;
        shown.look = look.clone();
        shown.kept = look;
    }
    Ok(())
}

/// Puts the look on. The system is told too: the blur behind the glass, the menus and the dialogs are its own, and on a
/// dark system they would lie dark under Papier. Glass turned on or off needs the `window`, whose ground it is.
fn dress(window: Option<&mut Window>, cx: &mut App) {
    let Look {
        appearance,
        glass,
        letters,
        ..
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
    set_letters(&letters, cx);
}

/// Sets the words in `letters` — after the window was dressed, which loads Schimmer's own typefaces first: chosen
/// before, the owner's would keep them from being there to go back to. One that is gone from the system is not asked
/// for: code would stand in letters of any width, and GPUI ends a program that finds none at all.
fn set_letters(letters: &Letters, cx: &mut App) {
    // The one read in is asked here too, so [`reading`] knows without looking it up.
    missing(letters.reading.as_ref(), cx);
    let mut own = |chosen: &Option<SharedString>, own: &'static str| {
        let there = !missing(chosen.as_ref(), cx);
        chosen.clone().filter(|_| there).unwrap_or(own.into())
    };
    let (interface, code) = (
        own(&letters.interface, font::INTER),
        own(&letters.code, font::JETBRAINS_MONO),
    );
    // No file is loaded, so neither can fail.
    let set = font::choose(interface, Vec::new(), cx)
        .and_then(|()| font::choose_mono(code, Vec::new(), cx));
    if let Err(err) = set {
        eprintln!("glut-gui: {err}");
    }
    // Draws every window anew, too.
    scale(letters, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_owner_chose_is_there_at_the_next_start_and_the_rest_of_the_file_stays() {
        let home = std::env::temp_dir().join(format!("glut-gui-look-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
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
        let mut kept = half.clone();
        for appearance in Appearance::ALL {
            for (glass, rail_folded) in [(true, true), (true, false), (false, true)] {
                let look = Look {
                    appearance,
                    glass,
                    rail_folded,
                    panel_folded: glass,
                    overview_folded: rail_folded,
                    overview_tab: if glass { Tab::Usage } else { Tab::Plan },
                    letters: Letters {
                        interface: glass.then(|| "Avenir Next".into()),
                        reading_size: rail_folded.then_some(125),
                        ..Letters::default()
                    },
                    window_name: glass.then(|| "docs".to_owned()),
                    window_alone: rail_folded,
                };
                look.save(&kept, &home).expect("kept");
                assert_eq!(Look::read(&home), look);
                kept = look;
            }
        }
        // Another window, opened before all this, folds its rail: the theme chosen meanwhile stays.
        let other = Look {
            rail_folded: !kept.rail_folded,
            ..half.clone()
        };
        let opened = Look {
            rail_folded: kept.rail_folded,
            ..half
        };
        other.save(&opened, &home).expect("kept");
        let both = Look {
            rail_folded: other.rail_folded,
            ..kept
        };
        assert_eq!(Look::read(&home), both);
        let kept = values(&home).expect("readable");
        assert_eq!(kept.get("later"), Some(&json!(7)));
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_written_over() {
        let home =
            std::env::temp_dir().join(format!("glut-gui-look-broken-{}", std::process::id()));
        glut::own::goes_with_the_test(&home);
        let path = home.join(glut::providers::DIR).join(FILE);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a scratch home");
        let dark = Look {
            appearance: Appearance::Dark,
            ..Look::default()
        };
        for text in [
            r#"{"theme": "graphit",}"#,
            r#"{"fontSize": 1e999}"#,
            "[1]",
            "{",
        ] {
            std::fs::write(&path, text).expect("written");
            assert_eq!(Look::read(&home), Look::default());
            let refused = dark.save(&Look::default(), &home).expect_err("refused");
            assert!(refused.contains("gui.json"), "{refused}");
            let folder = home.join("project");
            assert!(
                crate::folds::Folds::default()
                    .set_last(&home, &folder)
                    .is_err()
            );
            assert_eq!(std::fs::read_to_string(&path).expect("there"), text);
            // Set aside, each keeps a place of its own, and what is chosen next is kept.
            let aside = move_aside(&home).expect("moved");
            assert_eq!(std::fs::read_to_string(aside).expect("there"), text);
            dark.save(&Look::default(), &home).expect("kept");
            assert_eq!(Look::read(&home), dark);
        }
        // A mark an editor put there is none of the text, and an empty file is no choice.
        std::fs::write(&path, "\u{feff}{\"theme\": \"graphit\"}").expect("written");
        assert_eq!(Look::read(&home), dark);
        std::fs::write(&path, "\n").expect("written");
        assert_eq!(Look::read(&home), Look::default());
        assert!(values(&home).is_ok());
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn a_window_holds_words_as_large_as_it_has_room_for() {
        let room =
            |width, height| room_in(gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height)));
        assert_eq!(room(480., 360.), 1.);
        assert_eq!(room(100., 100.), 1.);
        assert_eq!(room(2000., 360.), 1.);
        assert!((1.15..1.25).contains(&room(600., 420.)));
        assert!(room(760., 640.) >= 2. && room(1280., 860.) > 2.);
    }

    #[test]
    fn a_size_or_a_typeface_the_file_cannot_mean_is_none_or_the_nearest() {
        let Value::Object(kept) = json!({
            "font": "  ", "fontSize": "large", "readingFont": "Charter ", "readingSize": 900,
            "codeFont": "x".repeat(MOST_NAME + 1),
        }) else {
            unreachable!("an object")
        };
        let read = Letters {
            reading: Some("Charter".into()),
            reading_size: Some(200),
            ..Letters::default()
        };
        assert_eq!(Letters::read(&kept), read);
    }

    #[test]
    fn each_step_is_the_next_size_and_the_last_stays() {
        assert_eq!(Letters::next(100, true), 110);
        assert_eq!(Letters::next(100, false), 90);
        assert_eq!(Letters::next(200, true), 200);
        assert_eq!(Letters::next(75, false), 75);
        // The system's own scale may lie between two of them.
        assert_eq!(Letters::next(115, true), 125);
        assert_eq!(Letters::next(115, false), 110);
    }
}
