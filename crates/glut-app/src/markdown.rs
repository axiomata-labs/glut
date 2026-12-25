//! A piece of Markdown read without drawing it (the terminal's `/copy code`): the last block of code an answer
//! holds, as the model fenced it. The window takes it too, once it has a `/copy` of its own.
//!
//! What counts as a fence is Markdown's: three backticks or more, `~~~` as well, one never closed — it runs to the
//! text's end, as the stream shows it —, and one indented inside a list. A block indented by four spaces is code
//! Markdown knows without a fence, and is no block here: `/copy code` takes what a fence holds, and the fence lines
//! never go along.

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

/// The last fenced code block of `text`, its fence lines taken off; `None` where there is none, or where it holds
/// nothing but whitespace.
pub fn last_code_block(text: &str) -> Option<String> {
    let mut last: Option<String> = None;
    // `Some` while a fenced block is read, its lines gathering; nested or indented blocks are none.
    let mut open: Option<String> = None;
    for event in Parser::new_ext(text, Options::empty()) {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_))) => open = Some(String::new()),
            Event::Start(Tag::CodeBlock(CodeBlockKind::Indented)) => open = None,
            Event::Text(code) => {
                if let Some(block) = &mut open {
                    block.push_str(&code);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(block) = open.take() {
                    let block = block.trim_end_matches('\n');
                    if !block.trim().is_empty() {
                        last = Some(block.to_owned());
                    }
                }
            }
            _ => {}
        }
    }
    // A fence never closed runs to the text's end.
    if let Some(block) = open {
        let block = block.trim_end_matches('\n');
        if !block.trim().is_empty() {
            last = Some(block.to_owned());
        }
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_fence_of_an_answer_comes_without_its_fence_lines() {
        let answer = "Here it is:\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\nAnd that is all.";
        assert_eq!(
            last_code_block(answer).as_deref(),
            Some("fn main() {\n    println!(\"hi\");\n}")
        );
        // A fence's info string stays with the fence, and a blank line inside the code stays in it.
        assert_eq!(
            last_code_block("```sh title=x\nset -e\n\ncargo test\n```").as_deref(),
            Some("set -e\n\ncargo test")
        );
        // The last of several, never the first.
        assert_eq!(
            last_code_block("```\nfirst\n```\ntext\n```\nsecond\n```").as_deref(),
            Some("second")
        );
    }

    #[test]
    fn tildes_and_more_than_three_backticks_fence_as_well() {
        assert_eq!(
            last_code_block("~~~python\nprint(1)\n~~~").as_deref(),
            Some("print(1)")
        );
        // A fence of four backticks holds a line of three of them.
        assert_eq!(
            last_code_block("````\n```\ninner\n```\n````").as_deref(),
            Some("```\ninner\n```")
        );
        // A shorter fence never closes a longer one, so this block runs to the end.
        assert_eq!(
            last_code_block("````\ncode\n```\nmore\n````").as_deref(),
            Some("code\n```\nmore")
        );
    }

    #[test]
    fn a_fence_never_closed_runs_to_the_end_as_the_stream_shows_it() {
        assert_eq!(
            last_code_block("Try this:\n\n```py\nprint(1)\nprint(2)").as_deref(),
            Some("print(1)\nprint(2)")
        );
    }

    #[test]
    fn a_fence_indented_inside_a_list_is_a_block_and_its_indent_comes_off() {
        let answer = "Steps:\n\n- first\n\n  ```sh\n  cargo test\n  ```\n\n- second";
        assert_eq!(last_code_block(answer).as_deref(), Some("cargo test"));
        // Doubly indented under a nested item.
        assert_eq!(
            last_code_block("- outer\n  - inner\n\n    ```\n    let x = 1;\n    ```").as_deref(),
            Some("let x = 1;")
        );
    }

    #[test]
    fn no_block_means_none_never_a_span_or_four_spaces_of_code() {
        assert_eq!(last_code_block("no code here, only `inline` words"), None);
        assert_eq!(
            last_code_block("    let x = 1;\n    let y = 2;"),
            None,
            "four spaces are code without a fence"
        );
        assert_eq!(last_code_block("```\n```"), None, "an empty block");
        assert_eq!(last_code_block("```\n \n\t\n```"), None, "a blank one");
        assert_eq!(last_code_block(""), None);
    }
}
