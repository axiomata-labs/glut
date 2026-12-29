//! The plugin Glut's tests draw with (`../drawer.wasm`): the language `boxes`, whose SVG says what the plugin was
//! handed. `fail`, `big`, `forever` and `peek` are sources that go wrong: an error of its own, an SVG over the limit, a
//! drawing that never ends, a file asked for through Glut.

wit_bindgen::generate!({ path: "wit", world: "glut", generate_all });

use axiomata::plugin::ui::{Block, Event, Node, Page};
use exports::axiomata::plugin::page;
use exports::glut::plugin::hooks::{self, Look, Tool};
use glut::plugin::files;

struct Plugin;

impl hooks::Guest for Plugin {
    fn tools() -> Vec<Tool> {
        Vec::new()
    }

    fn call_tool(name: String, _: String) -> Result<String, String> {
        Err(format!("no tool {name}"))
    }

    fn draws() -> Vec<String> {
        vec!["boxes".into(), "Not a name".into(), "boxes".into()]
    }

    fn draw(language: String, source: String, look: Look) -> Result<String, String> {
        match source.as_str() {
            "fail" => Err("no box\nin line 1".into()),
            "big" => Ok("x".repeat(3 * 1024 * 1024)),
            "forever" => loop {
                std::hint::black_box(&look);
            },
            "peek" => files::read("README.md"),
            _ => Ok(format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 40 20\"><title>{language}: {source}</title>\
                 <desc>{} {} {} {} {} {} {} {} {} {} {} {}</desc>\
                 <rect width=\"40\" height=\"20\" fill=\"{1}\"/></svg>",
                look.dark,
                look.paper,
                look.surface,
                look.raised,
                look.ink,
                look.quiet,
                look.line,
                look.accent,
                look.soft,
                look.series.join(","),
                look.width,
                look.text_size,
            )),
        }
    }

    fn open_document(_: String, _: Vec<u8>) -> Result<hooks::Document, hooks::Unreadable> {
        Err(hooks::Unreadable::Unknown("this one reads no documents".into()))
    }

    fn read_document(
        _: String,
        _: Vec<u8>,
        _: hooks::Place,
        _: u32,
        _: u32,
    ) -> Result<hooks::Stretch, hooks::Unreadable> {
        Err(hooks::Unreadable::Unknown("this one reads no documents".into()))
    }

    fn show_part(_: String, _: Vec<u8>, _: u32, _: u32) -> Result<hooks::Picture, hooks::Unreadable> {
        Err(hooks::Unreadable::Unknown("this one reads no documents".into()))
    }
}

impl page::Guest for Plugin {
    fn show() -> Page {
        Page { nodes: vec![Node { parent: None, block: Block::Text("Glut's drawing test plugin".into()) }] }
    }

    fn handle(_: Event) -> Page {
        Self::show()
    }
}

export!(Plugin);
