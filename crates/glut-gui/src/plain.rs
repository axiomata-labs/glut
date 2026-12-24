//! The words of a Markdown text as the owner sees them drawn, for the search: without its marks, the addresses of its
//! links and what is not shown of it. It is read by the parser Schimmer draws it with, and gone through as Schimmer
//! does.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::rc::Rc;

use gpui_kit::SharedString;
use markdown::mdast::Node;
use markdown::{ParseOptions, to_mdast};

/// Stands between two paragraphs, cells or items: nothing typed holds it, so no words are found across it.
const APART: char = '\0';

/// The words of the Markdown `source`.
pub fn plain(source: &str) -> String {
    let mut words = String::new();
    // Only MDX fails to read, which is not asked for.
    match to_mdast(source, &ParseOptions::gfm()) {
        Ok(tree) => block(&tree, &mut words),
        Err(_) => words.push_str(source),
    }
    words
}

fn block(node: &Node, words: &mut String) {
    match node {
        Node::Paragraph(_) | Node::Heading(_) | Node::TableCell(_) => {
            inline(node, words);
            words.push(APART);
        }
        Node::Code(code) => {
            words.push_str(code.value.trim_end_matches('\n'));
            words.push(APART);
        }
        Node::Html(html) => {
            words.push_str(&html.value);
            words.push(APART);
        }
        Node::Table(table) => {
            // A cell beyond the head's is not shown.
            let rows = table.children.iter().filter_map(Node::children);
            for cell in rows.flat_map(|cells| cells.iter().take(table.align.len())) {
                block(cell, words);
            }
        }
        // Schimmer does not show them.
        Node::Yaml(_) | Node::Toml(_) | Node::Definition(_) | Node::ThematicBreak(_) => {}
        other => {
            for child in other.children().into_iter().flatten() {
                block(child, words);
            }
        }
    }
}

fn inline(node: &Node, words: &mut String) {
    for child in node.children().into_iter().flatten() {
        match child {
            Node::Text(text) => words.push_str(&text.value),
            Node::InlineCode(code) => words.push_str(&code.value),
            Node::Break(_) => words.push('\n'),
            Node::Image(image) => words.push_str(&image.alt),
            other if other.children().is_some() => inline(other, words),
            other => words.push_str(&other.to_string()),
        }
    }
}

/// The words of the texts drawn as Markdown, by the id each is drawn under: a text is read again once it changed.
#[derive(Default)]
pub struct Plains(HashMap<SharedString, (u64, Rc<str>)>);

impl Plains {
    /// Those of `source`, drawn under `id`.
    pub fn of(&mut self, id: &SharedString, source: &str) -> Rc<str> {
        let mut hasher = DefaultHasher::new();
        source.hash(&mut hasher);
        let print = hasher.finish();
        match self.0.get(id) {
            Some((of, words)) if *of == print => Rc::clone(words),
            _ => {
                let words: Rc<str> = plain(source).into();
                self.0.insert(id.clone(), (print, Rc::clone(&words)));
                words
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use schimmer::parts::{Markdown, hits_in};

    use super::{Plains, plain};

    #[test]
    fn the_words_are_those_that_are_drawn() {
        for (source, drawn) in [
            (
                "The **retry** count lies in `upload.rs`.",
                "The retry count lies in upload.rs.\0",
            ),
            (
                "# A *big* ~~head~~\n\nSee [the docs](https://example.com/secret).",
                "A big head\0See the docs.\0",
            ),
            (
                "- one\n- [x] two\n\n> three\n\n```rust\nlet four;\n```",
                "one\0two\0three\0let four;\0",
            ),
            ("| a | b |\n|---|---|\n| `c` | d |\n\n---\n", "a\0b\0c\0d\0"),
            ("![a needle](n.png) 1 \\* 2 &amp; 3", "a needle 1 * 2 & 3\0"),
        ] {
            assert_eq!(plain(source), drawn);
        }
    }

    #[test]
    fn as_many_places_are_counted_as_schimmer_marks() {
        for source in [
            "An **e**lement\\\nof the `tree`, see [here](https://e.example/e) and ![tee](e.png)",
            "# Tee\n\n- one\n  - e\n- [x] tree\n\n> three\n\n1. e\n2. ee",
            "```rust\nlet e = 1;\n\n\n```\n\n    e e\n",
            "| e | b |\n|---|---|\n| `e` | e | e |\n| e |\n",
            "<div>e</div>\n\n---\n\n[e]: https://e.example\n\nA line[^e].\n\n[^e]: A foote note.",
            "~~e~~ &amp; e\u{308} <b>e</b> *e **e** e*",
        ] {
            for words in ["e", "ee", "e e", "tree"] {
                let counted = hits_in(&plain(source), words).len();
                assert_eq!(
                    counted,
                    Markdown::hits_in(source, words),
                    "{words}: {source}"
                );
            }
        }
    }

    #[test]
    fn a_text_that_changed_is_read_again() {
        let mut plains = Plains::default();
        let id = "a".into();
        assert_eq!(&*plains.of(&id, "**a**"), "a\0");
        assert_eq!(&*plains.of(&id, "**a** b"), "a b\0");
    }
}
