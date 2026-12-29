//! The plugin Glut's tests read documents with (`../reader.wasm`). Its documents are text: pages parted by form feeds,
//! before them lines on the whole (`title: …`, `contents: name@page@level;…`), and on each page first what is true of
//! it (`!scan`, `!drawn`, `!hidden 12`, `!name Sheet`). What goes wrong is asked for the same way: `!never` on a page
//! that is never done, `!crowd` on one that is not done where more than four are asked for at once, and as the whole
//! document `locked`, `broken`, `unknown`, `backwards`, `too much`, `flat`.

wit_bindgen::generate!({ path: "wit", world: "glut", generate_all });

use axiomata::plugin::log::{Level, log};
use axiomata::plugin::ui::{Block, Event, Node, Page};
use exports::axiomata::plugin::page;
use exports::glut::plugin::hooks::{
    self, Document, Entry, Look, PartKind, Picture, Piece, Place, Stretch, Tool, Unreadable,
};

struct Plugin;

/// A test document taken apart.
struct Read<'a> {
    title: &'a str,
    contents: Vec<Entry>,
    pages: Vec<&'a str>,
}

fn read(bytes: &[u8]) -> Result<Read<'_>, Unreadable> {
    let text = std::str::from_utf8(bytes).map_err(|err| Unreadable::Broken(err.to_string()))?;
    match text {
        "locked" => return Err(Unreadable::Locked),
        "broken" => return Err(Unreadable::Broken("no end\nin sight".into())),
        "unknown" => return Err(Unreadable::Unknown("version 9".into())),
        _ => {}
    }
    let mut rest = text;
    let mut said = |name: &str| {
        let line = rest.strip_prefix(name)?;
        let (line, after) = line.split_once('\n')?;
        rest = after;
        Some(line.trim())
    };
    let title = said("title:").unwrap_or_default();
    let contents = said("contents:").unwrap_or_default();
    let contents = contents.split(';').filter_map(|entry| {
        let mut fields = entry.split('@');
        Some(Entry {
            name: fields.next()?.into(),
            part: fields.next()?.parse().ok()?,
            level: fields.next()?.parse().ok()?,
        })
    });
    Ok(Read {
        title,
        contents: contents.collect(),
        pages: rest.split('\u{c}').collect(),
    })
}

/// The page `part` as a whole piece.
fn piece(pages: &[&str], part: u32) -> Piece {
    let mut text = pages[part as usize - 1];
    let mut piece = Piece {
        part,
        name: String::new(),
        text: String::new(),
        scanned: false,
        drawn: false,
        hidden: 0,
    };
    while let Some((said, rest)) = text.strip_prefix('!').and_then(|text| text.split_once('\n')) {
        match said.split_once(' ').unwrap_or((said, "")) {
            ("scan", _) => piece.scanned = true,
            ("drawn", _) => piece.drawn = true,
            ("hidden", many) => piece.hidden = many.parse().unwrap(),
            ("name", name) => piece.name = name.into(),
            _ => {}
        }
        text = rest;
    }
    piece.text = text.into();
    piece
}

fn never_done() -> ! {
    loop {
        std::hint::black_box(());
    }
}

impl hooks::Guest for Plugin {
    fn tools() -> Vec<Tool> {
        Vec::new()
    }

    fn call_tool(name: String, _: String) -> Result<String, String> {
        Err(format!("no tool {name}"))
    }

    fn draws() -> Vec<String> {
        Vec::new()
    }

    fn draw(_: String, _: String, _: Look) -> Result<String, String> {
        Err("nothing is drawn".into())
    }

    fn open_document(_: String, bytes: Vec<u8>) -> Result<Document, Unreadable> {
        log(Level::Info, &String::from_utf8_lossy(&bytes));
        let read = read(&bytes)?;
        Ok(Document {
            title: read.title.into(),
            kind: PartKind::Page,
            parts: read.pages.len() as u32,
            contents: read.contents,
        })
    }

    fn read_document(_: String, bytes: Vec<u8>, at: Place, last: u32, most: u32) -> Result<Stretch, Unreadable> {
        let read = read(&bytes)?;
        let parts = read.pages.len() as u32;
        let last = last.min(parts);
        let mut left = most as usize;
        let mut pieces = Vec::new();
        for part in at.part..=last {
            let page = read.pages[part as usize - 1];
            if page.contains("!never") || (page.contains("!crowd") && last - at.part >= 4) {
                never_done();
            }
            let mut whole = piece(&read.pages, part);
            let after = if part == at.part { at.after as usize } else { 0 };
            whole.text = whole.text.chars().skip(after).collect();
            match page {
                "backwards" => whole.part += 1,
                "too much" => whole.text = "x".repeat(most as usize + 1),
                _ => {}
            }
            let long = whole.text.chars().count();
            if page != "too much" && long > left {
                if pieces.is_empty() {
                    whole.text = whole.text.chars().take(left).collect();
                    pieces.push(whole);
                    return Ok(Stretch { pieces, next: Some(Place { part, after: (after + left) as u32 }) });
                }
                return Ok(Stretch { pieces, next: Some(Place { part, after: 0 }) });
            }
            left = left.saturating_sub(long);
            pieces.push(whole);
        }
        let next = (last < parts).then_some(Place { part: last + 1, after: 0 });
        Ok(Stretch { pieces, next })
    }

    fn show_part(_: String, bytes: Vec<u8>, part: u32, side: u32) -> Result<Picture, Unreadable> {
        let read = read(&bytes)?;
        let (width, height) = (side / 2, side);
        let points = if read.pages[0] == "flat" { 7 } else { width * height * 3 };
        Ok(Picture { width, height, points: vec![part as u8; points as usize] })
    }
}

impl page::Guest for Plugin {
    fn show() -> Page {
        Page { nodes: vec![Node { parent: None, block: Block::Text("Glut's reading test plugin".into()) }] }
    }

    fn handle(_: Event) -> Page {
        Self::show()
    }
}

export!(Plugin);
