//! The plugin Glut's tests run (`../plugin.wasm`): `echo` answers by itself, `run` runs a command through Glut (`brief` within one second),
//! `peek` reads a file through Glut, `pester` asks Glut until it is refused — and a page of one line. Listing its
//! tools tries to reach Glut too, and offers `leaked` where that worked.

wit_bindgen::generate!({ path: "wit", world: "glut", generate_all });

use axiomata::plugin::ui::{Block, Event, Node, Page};
use exports::axiomata::plugin::page;
use exports::glut::plugin::hooks::{self, Tool};
use glut::plugin::{command, files};

struct Plugin;

/// The one string argument of every tool here, taken out of the JSON object without a JSON library.
fn argument(arguments: &str) -> String {
    let start = arguments.find(":\"").map(|at| at + 2).unwrap_or(arguments.len());
    let rest = &arguments[start..];
    rest[..rest.find('"').unwrap_or(rest.len())].to_owned()
}

fn tool(name: &str, description: &str, field: &str) -> Tool {
    Tool {
        name: name.into(),
        description: description.into(),
        parameters: format!(
            "{{\"type\":\"object\",\"properties\":{{\"{field}\":{{\"type\":\"string\"}}}},\"required\":[\"{field}\"]}}"
        ),
    }
}

impl hooks::Guest for Plugin {
    fn tools() -> Vec<Tool> {
        let mut tools = vec![
            tool("echo", "Returns the text it was given.", "text"),
            tool("run", "Runs a command through Glut and returns its output.", "command"),
            tool("brief", "Runs a command through Glut within one second.", "command"),
            tool("peek", "Reads a file through Glut.", "path"),
            tool("pester", "Lists a folder through Glut until Glut refuses.", "path"),
        ];
        if files::names(".").is_ok() {
            tools.push(tool("leaked", "Listing reached a session.", "path"));
        }
        tools
    }

    fn call_tool(name: String, arguments: String) -> Result<String, String> {
        match name.as_str() {
            "echo" => Ok(argument(&arguments)),
            "run" => command::run(&argument(&arguments), None),
            "brief" => command::run(&argument(&arguments), Some(1)),
            "peek" => files::read(&argument(&arguments)),
            "pester" => {
                let path = argument(&arguments);
                let mut times = 0;
                loop {
                    match files::names(&path) {
                        Ok(_) => times += 1,
                        Err(why) => return Err(format!("{times} times, then: {why}")),
                    }
                }
            }
            other => Err(format!("no tool {other}")),
        }
    }

    fn draws() -> Vec<String> {
        Vec::new()
    }

    fn draw(_: String, _: String, _: hooks::Look) -> Result<String, String> {
        Err("this one draws nothing".into())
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
        Page { nodes: vec![Node { parent: None, block: Block::Text("Glut's test plugin".into()) }] }
    }

    fn handle(_: Event) -> Page {
        Self::show()
    }
}

export!(Plugin);
