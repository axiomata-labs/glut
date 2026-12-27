//! Plugins that draw a code block of an answer (glut-notes/plans/glut-mermaid.md): a Mermaid diagram stands in the
//! owner's window as a picture. The plugin gets the block's text and the look it should have, and hands back an SVG —
//! nothing else of the conversation, no file, and no session it could call into Glut through. What it hands back is a
//! stranger's text: whoever turns it into pixels follows no address in it and bounds its size.

use std::sync::Arc;

use axiomata_plugin::wasmtime::component::{ComponentType, Lower};

use super::{Plugins, Session, fits, granted_if, plain, short};

/// The right to draw a code block of an answer.
pub const DRAW: &str = "draw";
/// The hook that lists the languages a plugin draws, and the one that draws.
pub const DRAWS_HOOK: &str = "draws";
pub const DRAW_HOOK: &str = "draw";

/// The most languages one plugin draws, and the longest name of one.
const MAX_LANGUAGES: usize = 8;
const MAX_LANGUAGE: usize = 16;
/// The largest code block a plugin is asked to draw, and the largest SVG it may hand back: past it the source is shown.
const MAX_SOURCE_BYTES: usize = 64 * 1024;
const MAX_DRAWING_BYTES: usize = 2 * 1024 * 1024;

/// How a drawing should look, as `wit/glut.wit` hands it over: every colour as `#rrggbb`.
#[derive(Debug, Clone, PartialEq, ComponentType, Lower)]
#[component(record)]
#[component(wasmtime_crate = axiomata_plugin::wasmtime)]
pub struct Look {
    /// Whether it stands on a dark ground.
    pub dark: bool,
    /// The ground it stands on.
    pub paper: String,
    /// The ground of a box.
    pub surface: String,
    /// The ground of a part that stands out from its box.
    pub raised: String,
    /// Words.
    pub ink: String,
    /// Words that matter less.
    pub quiet: String,
    /// Lines and edges.
    pub line: String,
    /// The one colour that calls.
    pub accent: String,
    /// The accent's pale ground.
    pub soft: String,
    /// Colours for what is told apart by colour alone.
    pub series: Vec<String>,
    /// The room it has, in points.
    pub width: u32,
    /// The size of the words around it, in points.
    #[component(name = "text-size")]
    pub text_size: f32,
}

/// Who draws the code blocks of one language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawer {
    /// The language as it stands behind the fence, in lower case.
    pub language: String,
    /// The plugin's id.
    pub plugin: String,
}

/// Every language an enabled plugin draws, and a line for each one left out and why: of two plugins that draw the same,
/// the first by its id does. Blocks while each plugin lists its languages: call it where a thread may wait.
pub fn drawers(plugins: &Plugins) -> (Vec<Drawer>, Vec<String>) {
    let mut drawers: Vec<Drawer> = Vec::new();
    let mut left_out = Vec::new();
    for id in plugins.providing(DRAWS_HOOK) {
        let languages = match languages(plugins, &id) {
            Ok(languages) => languages,
            Err(err) => {
                left_out.push(format!(
                    "{id}: what it draws could not be listed: {}",
                    short(&err)
                ));
                continue;
            }
        };
        if languages.len() > MAX_LANGUAGES {
            left_out.push(format!(
                "{id}: it draws more than {MAX_LANGUAGES} languages"
            ));
        }
        for language in languages.into_iter().take(MAX_LANGUAGES) {
            if !is_language(&language) {
                left_out.push(format!("{id}: {} is no language's name", short(&language)));
            } else if let Some(other) = drawers.iter().find(|had| had.language == language) {
                if other.plugin != id {
                    left_out.push(format!("{id}: {language} is drawn by {}", other.plugin));
                }
            } else {
                drawers.push(Drawer {
                    language,
                    plugin: id.clone(),
                });
            }
        }
    }
    (drawers, left_out)
}

/// The languages `id` says it draws, or none where it may not draw. Listing reaches no session.
fn languages(plugins: &Plugins, id: &str) -> Result<Vec<String>, String> {
    if granted_if(plugins, id, DRAW, [DRAWS_HOOK, DRAW_HOOK])?.is_none() {
        return Ok(Vec::new());
    }
    let _nobody = Session::nobody();
    let (languages,) = plugins
        .call::<(), (Vec<String>,)>(id, DRAWS_HOOK, ())
        .map_err(|err| err.to_string())?;
    Ok(languages)
}

/// Whether `name` can stand behind a fence and be matched there.
fn is_language(name: &str) -> bool {
    (1..=MAX_LANGUAGE).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+#-".contains(&b))
}

/// The code block `source` drawn by `drawer` as SVG, or why it is not, in one line for the owner. The right is read
/// anew from the owner's state, so one taken back holds from the next drawing. Blocks for up to the plugin's time
/// limit: call it where a thread may wait.
pub fn draw(
    plugins: &Arc<Plugins>,
    drawer: &Drawer,
    source: &str,
    look: &Look,
) -> Result<String, String> {
    fits(source, MAX_SOURCE_BYTES, "code block")?;
    let id = &drawer.plugin;
    if granted_if(plugins, id, DRAW, [DRAWS_HOOK, DRAW_HOOK])?.is_none() {
        return Err(format!("the plugin {id} draws nothing now"));
    }
    let _nobody = Session::nobody();
    // Without what the owner would not see in the source either.
    let (drawn,) = plugins
        .call::<(String, String, Look), (Result<String, String>,)>(
            id,
            DRAW_HOOK,
            (drawer.language.clone(), plain(source), look.clone()),
        )
        .map_err(|err| short(&err.to_string()))?;
    let svg = drawn.map_err(|err| short(&err))?;
    fits(&svg, MAX_DRAWING_BYTES, "drawing")?;
    Ok(svg)
}

#[cfg(test)]
mod tests {
    use super::super::testing::{installed, opened, scratch, sha256};
    use super::super::{COMMAND, FILES, TOOL};
    use super::*;

    /// The plugin that draws (`tests/drawer.wasm`, built by `tests/drawer/build.sh`).
    const DRAWER: &[u8] = include_bytes!("../../tests/drawer.wasm");

    fn look() -> Look {
        let colour = |c: &str| c.to_owned();
        Look {
            dark: true,
            paper: colour("#101010"),
            surface: colour("#202020"),
            raised: colour("#303030"),
            ink: colour("#f0f0f0"),
            quiet: colour("#a0a0a0"),
            line: colour("#808080"),
            accent: colour("#e8743b"),
            soft: colour("#402010"),
            series: vec![colour("#111111"), colour("#222222")],
            width: 640,
            text_size: 14.5,
        }
    }

    /// The drawing plugin installed as each of `ids`, with the right to draw.
    fn drawing(tag: &str, ids: &[&str]) -> Arc<Plugins> {
        let dir = scratch(tag);
        let plugins = opened(&dir);
        for id in ids {
            let release = dir.join(format!("release-{id}"));
            std::fs::create_dir_all(&release).unwrap();
            let manifest = serde_json::json!({
                "id": id, "name": id, "version": "0.1.0", "app": "glut", "interface": "0.1.1",
                "description": "Draws for Glut's tests", "author": "Axiomata",
                "rights": [DRAW, FILES], "provides": [DRAWS_HOOK, DRAW_HOOK], "sha256": sha256(DRAWER),
            });
            std::fs::write(release.join("plugin.json"), manifest.to_string()).unwrap();
            std::fs::write(release.join("plugin.wasm"), DRAWER).unwrap();
            let offer = plugins
                .fetch(&release.display().to_string())
                .expect("fetched");
            plugins.install(offer).expect("installed");
        }
        Arc::new(plugins)
    }

    fn boxes(plugin: &str) -> Drawer {
        Drawer {
            language: "boxes".into(),
            plugin: plugin.into(),
        }
    }

    #[test]
    fn a_plugin_draws_a_block_in_the_look_it_is_given() {
        let plugins = drawing("draw", &["first"]);
        let (drawers, left_out) = drawers(&plugins);
        assert_eq!(drawers, [boxes("first")]);
        assert_eq!(left_out, ["first: Not a name is no language's name"]);
        let svg = draw(&plugins, &drawers[0], "a \u{202e}box", &look()).unwrap();
        // The look arrives whole and in its order; what nobody sees in the source is out of it.
        assert_eq!(
            svg,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 40 20\"><title>boxes: a box</title><desc>true \
             #101010 #202020 #303030 #f0f0f0 #a0a0a0 #808080 #e8743b #402010 #111111,#222222 640 14.5</desc><rect \
             width=\"40\" height=\"20\" fill=\"#101010\"/></svg>"
        );
    }

    #[test]
    fn of_two_that_draw_the_same_the_first_does() {
        let plugins = drawing("two", &["zeta", "alpha"]);
        let (drawers, left_out) = drawers(&plugins);
        assert_eq!(drawers, [boxes("alpha")]);
        assert!(
            left_out.contains(&"zeta: boxes is drawn by alpha".to_owned()),
            "{left_out:?}"
        );
    }

    #[test]
    fn a_drawing_that_fails_or_does_not_fit_is_said() {
        let plugins = drawing("fails", &["first"]);
        let asked = |source: &str| draw(&plugins, &boxes("first"), source, &look());
        assert_eq!(asked("fail"), Err("no box in line 1".into()));
        assert_eq!(
            asked("big"),
            Err(format!("the drawing is over {MAX_DRAWING_BYTES} bytes"))
        );
        assert_eq!(
            asked(&"x".repeat(MAX_SOURCE_BYTES + 1)),
            Err(format!("the code block is over {MAX_SOURCE_BYTES} bytes"))
        );
        let forever = asked("forever").unwrap_err();
        assert!(!forever.is_empty() && !forever.contains('\n'), "{forever}");
    }

    #[test]
    fn drawing_reaches_no_file_whatever_the_plugin_may() {
        let plugins = drawing("reach", &["first"]);
        let why = draw(&plugins, &boxes("first"), "peek", &look()).unwrap_err();
        assert!(why.contains("session") || why.contains("call"), "{why}");
    }

    #[test]
    fn without_the_right_nothing_is_drawn() {
        let plugins = drawing("right", &["first"]);
        plugins.set_right("first", DRAW, false).unwrap();
        assert_eq!(drawers(&plugins), (Vec::new(), Vec::new()));
        assert_eq!(
            draw(&plugins, &boxes("first"), "a box", &look()),
            Err("the plugin first draws nothing now".into())
        );
        // One made before there was a right to draw goes on as it did.
        let older = installed("older", &[TOOL, COMMAND, FILES]);
        assert_eq!(drawers(&older), (Vec::new(), Vec::new()));
    }
}
