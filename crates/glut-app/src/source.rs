//! A text the owner says yes to — a plan — with every character it holds: its Markdown dressed, never rendered. A
//! renderer leaves things out (a link's address, a definition such as `[//]: # "…"`, an extra cell of a table), and a
//! yes would cover them unseen.

use std::ops::Range;

use crate::text;

/// What a tab is worth.
const TAB: &str = "    ";
/// The deepest a line stands in, and the longest number an entry of a list has: more would push its words out of sight,
/// where a yes still covers them. What is past it is said (`⟨U+0020 ×268⟩`), or stands among the words, which wrap.
const MOST_INDENT: usize = 32;
const MOST_DIGITS: usize = 6;

/// What a line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Blank,
    Head,
    /// An entry of a list, or a quote: its words stand beside its mark.
    Item,
    Words,
    /// A line of a code block, its fences with it.
    Code,
    /// A row of a table: its columns stand under one another where every character is as wide.
    Table,
}

/// How a piece of a line's words is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Look {
    pub strong: bool,
    pub code: bool,
    /// The signs that make it so.
    pub mark: bool,
}

/// A line of the text: `indent` spaces, its `mark` and its `words` are all of it, spaces past the deepest indent said
/// in the words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub kind: Kind,
    pub indent: usize,
    /// `- `, `2. `, `> `, `## `; empty where the words stand alone.
    pub mark: String,
    pub words: String,
    /// The looks of parts of the words, by their bytes, in order.
    pub looks: Vec<(Range<usize>, Look)>,
}

/// `text` line by line; what draws as nothing is named (`⟨U+200B⟩`).
pub fn rows(text: &str) -> Vec<Row> {
    let mut fence: Option<char> = None;
    text::revealed_lines(&text.replace('\t', TAB))
        .split('\n')
        .map(|line| {
            let words = line.trim_start_matches(' ');
            let deep = line.len() - words.len();
            let indent = deep.min(MOST_INDENT);
            let opens = ['`', '~']
                .into_iter()
                .find(|sign| words.starts_with(&sign.to_string().repeat(3)));
            let code = fence.is_some() || opens.is_some();
            match (fence, opens) {
                (None, Some(sign)) => fence = Some(sign),
                (Some(open), Some(sign)) if open == sign => fence = None,
                _ => {}
            }
            let (kind, mark) = match words {
                "" => (Kind::Blank, 0),
                _ if code => (Kind::Code, 0),
                _ if words.starts_with('|') => (Kind::Table, 0),
                _ => mark_of(words),
            };
            let (mark, words) = words.split_at(mark);
            let words = if deep > indent && kind != Kind::Blank {
                format!("⟨U+0020 ×{}⟩ {words}", deep - indent)
            } else {
                words.to_owned()
            };
            let looks = match kind {
                Kind::Blank | Kind::Code => Vec::new(),
                Kind::Head | Kind::Item | Kind::Words | Kind::Table => looks(&words),
            };
            Row {
                kind,
                indent,
                mark: mark.to_owned(),
                words,
                looks,
            }
        })
        .collect()
}

/// What `words` begin with, and how many bytes of them that is.
fn mark_of(words: &str) -> (Kind, usize) {
    let heads = words.bytes().take_while(|byte| *byte == b'#').count();
    if (1..=6).contains(&heads) && words[heads..].starts_with(' ') {
        return (Kind::Head, heads + 1);
    }
    let digits = words.bytes().take_while(u8::is_ascii_digit).count();
    let after = &words[digits..];
    let sign = match digits {
        0 => after.starts_with(['-', '*', '+', '>']),
        1..=MOST_DIGITS => after.starts_with(['.', ')']),
        _ => false,
    };
    if sign && after[1..].starts_with(' ') {
        (Kind::Item, digits + 2)
    } else {
        (Kind::Words, 0)
    }
}

/// The strong words and the code in `words`, one in the other too, with the signs round them. A sign without its pair
/// is a character like any.
fn looks(words: &str) -> Vec<(Range<usize>, Look)> {
    let mut looks: Vec<(Range<usize>, Look)> = Vec::new();
    let mut now = Look::default();
    let mut at = 0;
    while at < words.len() {
        let rest = &words[at..];
        let sign = if rest.starts_with('`') {
            "`"
        } else if rest.starts_with("**") && !now.code {
            "**"
        } else {
            ""
        };
        let open = if sign == "`" { now.code } else { now.strong };
        let paired = open
            || rest[sign.len()..]
                .find(sign)
                .is_some_and(|length| length > 0);
        let (length, look) = if !sign.is_empty() && paired {
            let on = !open;
            if sign == "`" {
                now.code = on;
            } else {
                now.strong = on;
            }
            (
                sign.len(),
                Look {
                    mark: true,
                    ..Look::default()
                },
            )
        } else {
            (rest.chars().next().map_or(1, char::len_utf8), now)
        };
        let range = at..at + length;
        at = range.end;
        match looks.last_mut() {
            _ if look == Look::default() => {}
            Some((last, same)) if last.end == range.start && *same == look => last.end = range.end,
            _ => looks.push((range, look)),
        }
    }
    looks
}

#[cfg(test)]
mod tests {
    use super::{Kind, MOST_INDENT, rows};

    #[test]
    fn nothing_before_the_words_pushes_them_out_of_sight() {
        let digits = "1".repeat(400);
        let text = format!(
            "{}then push\n{digits}. then publish\n123456. fine",
            " ".repeat(300)
        );
        let rows = rows(&text);
        assert_eq!((rows[0].indent, rows[0].mark.as_str()), (MOST_INDENT, ""));
        assert_eq!(rows[0].words, "⟨U+0020 ×268⟩ then push");
        // So long a number is no entry's: it stands among the words, which wrap.
        assert_eq!((rows[1].kind, rows[1].mark.as_str()), (Kind::Words, ""));
        assert!(rows[1].words.ends_with(". then publish"));
        assert_eq!(
            (rows[2].kind, rows[2].mark.as_str()),
            (Kind::Item, "123456. ")
        );
    }

    #[test]
    fn every_character_of_the_text_is_there() {
        let text = "# Plan\n\n1. change **`a.rs`** and `b.rs`\n  - then *look*, 2 ** 3\n[//]: # \"then push to the \
                    public remote\"\n| a | b |\n|---|\n| 1 | 2 | rm -rf |\n<!-- hidden -->\n```sh\n# not a head\n- x\n\
                    ```\n[a](https://b.example \"c\")\n> said\n#tag\n12) twelve";
        let whole: Vec<String> = rows(text)
            .iter()
            .map(|row| format!("{}{}{}", " ".repeat(row.indent), row.mark, row.words))
            .collect();
        assert_eq!(whole.join("\n"), text);
        let kinds: Vec<Kind> = rows(text).iter().map(|row| row.kind).collect();
        use Kind::{Blank, Code, Head, Item, Table, Words};
        assert_eq!(
            kinds,
            [
                Head, Blank, Item, Item, Words, Table, Table, Table, Words, Code, Code, Code, Code,
                Words, Item, Words, Item
            ]
        );
    }

    #[test]
    fn strong_words_and_code_have_their_look_and_a_sign_without_its_pair_none() {
        // Each piece with a letter for its look: strong, code, both, a sign.
        let looks = |text: &str| -> String {
            let row = rows(text).remove(0);
            let pieces = row.looks.iter().map(|(range, look)| {
                let sign = match (look.strong, look.code) {
                    _ if look.mark => "m",
                    (true, true) => "b",
                    (true, false) => "s",
                    _ => "c",
                };
                format!("{sign}:{}", &row.words[range.clone()])
            });
            pieces.collect::<Vec<_>>().join(" ")
        };
        assert_eq!(looks("a **b** `c`"), "m:** s:b m:** m:` c:c m:`");
        assert_eq!(looks("**x `y**` z**"), "m:** s:x  m:` b:y** m:` s: z m:**");
        for plain in ["2 ** 3 and a ` alone", "größe * 日本 *", "****", "``"] {
            assert_eq!(looks(plain), "", "{plain}");
        }
    }

    #[test]
    fn what_draws_as_nothing_is_named() {
        assert_eq!(rows("a\u{200b}b\u{8}")[0].words, "a⟨U+200B⟩b⟨U+0008⟩");
        assert_eq!(rows("\tx")[0].indent, 4);
    }
}
