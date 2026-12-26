//! The words of code told apart (T7): tree-sitter's highlighter with the grammars of the owner's languages, built into
//! the binary — nothing is downloaded. What a kind looks like is each surface's own; a language Glut has no grammar for
//! is shown plain.

use std::ops::Range;
use std::sync::OnceLock;

use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};

/// What a word of code is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Attribute,
    Comment,
    Constant,
    Function,
    Keyword,
    Number,
    Operator,
    Property,
    Punctuation,
    String,
    Tag,
    Type,
}

/// The capture names Glut tells apart, and what each is: a query's capture takes the one of these that matches most of
/// its dotted parts (`function.macro.rust` → `function.macro`).
const NAMES: [(&str, Kind); 24] = [
    ("attribute", Kind::Attribute),
    ("boolean", Kind::Number),
    ("comment", Kind::Comment),
    ("constant.builtin", Kind::Constant),
    ("constant", Kind::Constant),
    ("constructor", Kind::Function),
    ("embedded", Kind::Operator),
    ("escape", Kind::String),
    ("function.builtin", Kind::Function),
    ("function.macro", Kind::Function),
    ("function.method", Kind::Function),
    ("function", Kind::Function),
    ("keyword", Kind::Keyword),
    ("label", Kind::Property),
    ("module", Kind::Type),
    ("number", Kind::Number),
    ("operator", Kind::Operator),
    ("property", Kind::Property),
    ("punctuation", Kind::Punctuation),
    ("string.special", Kind::String),
    ("string", Kind::String),
    ("tag", Kind::Tag),
    ("type", Kind::Type),
    ("variable.builtin", Kind::Punctuation),
];

/// Where in its line a word of a kind stands, in bytes; what lies between them has none.
pub type Word = (Range<usize>, Kind);

/// The words of each line of `code`, split at `\n`, for the language a fence names (`rust`, `ts`, `sh` …) or a file's
/// name ends with; `None` where Glut has no grammar for it, or the grammar fails on it. It takes about 2 ms for each KB:
/// how much of that is worth it, the caller knows.
pub fn lines(code: &str, language: &str) -> Option<Vec<Vec<Word>>> {
    let config = config(language)?;
    let mut highlighter = Highlighter::new();
    let events = highlighter
        .highlight(config, code.as_bytes(), None, None, |_| None)
        .ok()?;
    let mut lines: Vec<Vec<Word>> = vec![Vec::new()];
    let mut kinds: Vec<Kind> = Vec::new();
    // Where the line under way begins.
    let mut from = 0;
    for event in events {
        match event.ok()? {
            HighlightEvent::HighlightStart(highlight) => kinds.push(NAMES[highlight.0].1),
            HighlightEvent::HighlightEnd => {
                kinds.pop();
            }
            HighlightEvent::Source { start, end } => {
                let mut at = start;
                for (nth, piece) in code.get(start..end)?.split('\n').enumerate() {
                    if nth > 0 {
                        at += 1;
                        from = at;
                        lines.push(Vec::new());
                    }
                    let word = at - from..at - from + piece.len();
                    at += piece.len();
                    if let (Some(line), Some(kind)) = (lines.last_mut(), kinds.last())
                        && !word.is_empty()
                    {
                        line.push((word, *kind));
                    }
                }
            }
        }
    }
    Some(lines)
}

/// The language of the file `path`, as [`lines`] takes it: what its name ends with, but for the ones that say it
/// otherwise.
pub fn language_of(path: &str) -> &str {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match name {
        "Cargo.lock" | "poetry.lock" | "uv.lock" => "toml",
        ".bash_profile" | ".bashrc" | ".profile" | ".zprofile" | ".zshenv" | ".zshrc" => "sh",
        _ => name.rsplit_once('.').map_or("", |(_, ending)| ending),
    }
}

/// The highlighter's setup for a language, made once for each and kept for the process.
fn config(language: &str) -> Option<&'static HighlightConfiguration> {
    macro_rules! once {
        ($name:literal, $language:expr, $highlights:expr) => {{
            static MADE: OnceLock<Option<HighlightConfiguration>> = OnceLock::new();
            MADE.get_or_init(|| make($language.into(), $name, $highlights))
                .as_ref()
        }};
    }
    match language.trim().to_ascii_lowercase().as_str() {
        "rust" | "rs" => once!(
            "rust",
            tree_sitter_rust::LANGUAGE,
            tree_sitter_rust::HIGHLIGHTS_QUERY
        ),
        // TypeScript's query adds to JavaScript's, as its grammar does to JavaScript's.
        "typescript" | "ts" | "mts" | "cts" => once!(
            "typescript",
            tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
            &format!(
                "{}\n{}",
                tree_sitter_javascript::HIGHLIGHT_QUERY,
                tree_sitter_typescript::HIGHLIGHTS_QUERY
            )
        ),
        "tsx" => once!(
            "tsx",
            tree_sitter_typescript::LANGUAGE_TSX,
            &format!(
                "{}\n{}\n{}",
                tree_sitter_javascript::HIGHLIGHT_QUERY,
                tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
                tree_sitter_typescript::HIGHLIGHTS_QUERY
            )
        ),
        "javascript" | "js" | "jsx" | "mjs" | "cjs" => once!(
            "javascript",
            tree_sitter_javascript::LANGUAGE,
            &format!(
                "{}\n{}",
                tree_sitter_javascript::HIGHLIGHT_QUERY,
                tree_sitter_javascript::JSX_HIGHLIGHT_QUERY
            )
        ),
        "python" | "py" | "pyi" => once!(
            "python",
            tree_sitter_python::LANGUAGE,
            tree_sitter_python::HIGHLIGHTS_QUERY
        ),
        "swift" => once!(
            "swift",
            tree_sitter_swift::LANGUAGE,
            tree_sitter_swift::HIGHLIGHTS_QUERY
        ),
        "toml" => once!(
            "toml",
            tree_sitter_toml_ng::LANGUAGE,
            tree_sitter_toml_ng::HIGHLIGHTS_QUERY
        ),
        "json" | "jsonc" | "json5" => once!(
            "json",
            tree_sitter_json::LANGUAGE,
            tree_sitter_json::HIGHLIGHTS_QUERY
        ),
        "sh" | "bash" | "zsh" | "shell" | "console" => {
            once!(
                "bash",
                tree_sitter_bash::LANGUAGE,
                tree_sitter_bash::HIGHLIGHT_QUERY
            )
        }
        "css" => once!(
            "css",
            tree_sitter_css::LANGUAGE,
            tree_sitter_css::HIGHLIGHTS_QUERY
        ),
        "html" | "htm" | "xml" | "svg" | "plist" => once!(
            "html",
            tree_sitter_html::LANGUAGE,
            tree_sitter_html::HIGHLIGHTS_QUERY
        ),
        "yaml" | "yml" => once!(
            "yaml",
            tree_sitter_yaml::LANGUAGE,
            tree_sitter_yaml::HIGHLIGHTS_QUERY
        ),
        // Svelte's query inherits HTML's: both, HTML's first.
        "svelte" => once!(
            "svelte",
            tree_sitter_svelte_ng::LANGUAGE,
            &format!(
                "{}\n{}",
                tree_sitter_html::HIGHLIGHTS_QUERY,
                tree_sitter_svelte_ng::HIGHLIGHTS_QUERY
            )
        ),
        _ => None,
    }
}

/// A language's setup; `None` when its query does not fit the grammar (a grammar update that broke it): plain text
/// then, never a failed answer.
fn make(
    language: tree_sitter::Language,
    name: &str,
    highlights: &str,
) -> Option<HighlightConfiguration> {
    let mut config = HighlightConfiguration::new(language, name, highlights, "", "").ok()?;
    config.configure(&NAMES.map(|(name, _)| name));
    Some(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_grammar_loads_and_colours_its_code() {
        let samples = [
            ("rust", "fn main() { let x = 1; }"),
            ("ts", "const x: number = 1;"),
            ("tsx", "const a = <div>{x}</div>;"),
            ("js", "function f() { return 'a'; }"),
            ("python", "def f():\n    return 1"),
            ("swift", "let x = 1"),
            ("toml", "[a]\nb = 1"),
            ("json", "{\"a\": 1}"),
            ("bash", "echo \"hi\" | wc -l"),
            ("css", "a { color: red; }"),
            ("html", "<p class=\"a\">x</p>"),
            ("yaml", "a: 1"),
            ("svelte", "<script>let a = 1;</script>"),
        ];
        for (language, code) in samples {
            let lines = lines(code, language).unwrap_or_else(|| panic!("{language}: no grammar"));
            let words = lines.iter().flatten().count();
            assert!(words > 0, "{language}: something is told apart");
            assert_eq!(lines.len(), code.split('\n').count(), "{language}");
            for (line, words) in code.split('\n').zip(&lines) {
                let mut end = 0;
                for (word, _) in words {
                    assert!(word.start >= end && line.get(word.clone()).is_some());
                    end = word.end;
                }
            }
        }
        assert!(lines("x", "cobol").is_none());
    }

    #[test]
    fn a_word_is_told_where_it_stands_in_its_line() {
        let code = "let a = \"ü\n1\";\n// so\n";
        let words: Vec<Vec<(&str, Kind)>> = code
            .split('\n')
            .zip(lines(code, "rs").expect("a grammar"))
            .map(|(line, words)| {
                let said = words.into_iter().map(|(word, kind)| (&line[word], kind));
                said.filter(|(_, kind)| *kind != Kind::Punctuation)
                    .collect()
            })
            .collect();
        assert_eq!(words.len(), 4);
        assert_eq!(words[0][0], ("let", Kind::Keyword));
        assert!(words[0].contains(&("\"ü", Kind::String)), "{words:?}");
        assert!(words[1].contains(&("1\"", Kind::String)), "{words:?}");
        assert_eq!(words[2], [("// so", Kind::Comment)]);
        assert!(words[3].is_empty());
    }

    #[test]
    fn a_files_name_says_its_language() {
        for (path, language) in [
            ("src/main.rs", "rs"),
            (r"C:\me\a.TS", "TS"),
            ("Cargo.lock", "toml"),
            (".zshrc", "sh"),
            ("Makefile", ""),
        ] {
            assert_eq!(language_of(path), language);
        }
        assert!(lines("const a = 1;", "TS").is_some());
    }
}
