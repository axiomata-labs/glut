use super::*;

/// Presses `keys` one by one, `⎋` for Esc, `⏎`, `⌫` and `⌦` as they are drawn and `⌃` for Ctrl+R; what the vi mode
/// passes on is typed.
fn press(vi: &mut Vi, text: &mut Text, keys: &str) {
    for c in keys.chars() {
        let press = match c {
            '⎋' => Press::of(Key::Esc),
            '⌃' => Press {
                ctrl: true,
                held: true,
                ..Press::of(Key::Char('r'))
            },
            '⏎' => Press::of(Key::Enter),
            '⌫' => Press::of(Key::Backspace),
            '⌦' => Press::of(Key::Delete),
            c => Press::of(Key::Char(c)),
        };
        if vi.key(text, press) == Outcome::Pass && vi.mode == Mode::Insert && c != '⎋' {
            let c = if c == '⏎' { '\n' } else { c };
            let end = text.put_text(text.place(), &c.to_string());
            text.go(end.0, end.1);
        }
    }
}

/// `text` with the cursor in Normal mode on its first character.
fn normal(text: &str) -> (Vi, Text) {
    let mut written = Text::default();
    written.reads(text, 0);
    let mut vi = Vi::default();
    press(&mut vi, &mut written, "⎋");
    (vi, written)
}

/// What `keys` make of `text`: the text, and the cursor.
fn after(text: &str, keys: &str) -> (String, (usize, usize)) {
    let (mut vi, mut written) = normal(text);
    press(&mut vi, &mut written, keys);
    (written.text(), written.place())
}

/// Each: a text, the keys, and what stands there then. The same as Neovim makes of them.
const CASES: &[(&str, &str, &str, (usize, usize))] = &[
    // Motions with operators.
    (
        "fix the parser tests now",
        "wdw",
        "fix parser tests now",
        (0, 4),
    ),
    ("fix the parser tests now", "w2dw", "fix tests now", (0, 4)),
    ("a b c d e f g h", "2d3w", "g h", (0, 0)),
    ("fix the parser", "wcwlexer⎋", "fix lexer parser", (0, 8)),
    ("fix the", "ecwZ⎋", "fiZ the", (0, 2)),
    ("one two three", "$db", "one two e", (0, 8)),
    ("one\ntwo", "jdb", "two", (0, 0)),
    ("one two\nthree", "wdw", "one \nthree", (0, 3)),
    ("one two\nthree", "w2dw", "one ", (0, 3)),
    ("one two three", "wD", "one ", (0, 3)),
    ("a-b c-d e", "dWx", "-d e", (0, 0)),
    ("a-b c-d e", "WcWx⎋", "a-b x e", (0, 4)),
    ("a-b c-d e", "EdB", "b c-d e", (0, 0)),
    ("one two", "wde", "one ", (0, 3)),
    ("one two\nthree four", "wee", "one two\nthree four", (1, 4)),
    // `gj` and `gk` go by the character, unlike `j` and `k`.
    (
        "one two three\nfour five six\nseven eight",
        "wdgj",
        "one  five six\nseven eight",
        (0, 4),
    ),
    (
        "one two three\nfour five six\nseven eight",
        "jwdgk",
        "one tfive six\nseven eight",
        (0, 5),
    ),
    // What is marked becomes one line, a space where they met or none.
    ("one\n two\nthree", "VjgJ", "one two\nthree", (0, 3)),
    ("one\n two\nthree", "vjJ", "one two\nthree", (0, 3)),
    ("one\ntwo\nthree", "vjgJ", "onetwo\nthree", (0, 3)),
    // `"_` keeps what was taken before.
    ("one two three four", "dww\"_dwP", "two one four", (0, 7)),
    ("one two three four", "dw\"_dw.P", "one four", (0, 3)),
    ("one\ntwo\nthree", "dd\"_ddp", "three\none", (1, 0)),
    // From an empty line on: that line and the next word.
    ("a\n\nb c", "jdaw", "a\n c", (1, 0)),
    ("a\n\n\n\nb c", "jdaw", "a\n\nb c", (1, 0)),
    ("a\n\n\n\nb c", "jvawd", "a\n\nb c", (1, 0)),
    ("a\n\n  \nb c", "jdaw", "a\n c", (1, 0)),
    ("a\n\n", "jdaw", "a", (0, 0)),
    ("a\n\nb  \nc", "jdaw", "a\nc", (1, 0)),
    ("q\n  {\na\n}  \nr", "jjda{", "q\nr", (1, 0)),
    ("q\nx {\na\n}\nr", "jjda{", "q\nx \nr", (1, 1)),
    ("q\n{\na\n}\nr", "jjva{d", "q\n\nr", (1, 0)),
    ("a\n\nb c", "jdiw", "a\n\nb c", (1, 0)),
    // A part of the text there is none of goes nowhere.
    (
        "one\ntwo\nthree\nfour",
        "50%x",
        "one\nwo\nthree\nfour",
        (1, 0),
    ),
    (
        "one\ntwo\nthree\nfour",
        "j150%x",
        "one\nwo\nthree\nfour",
        (1, 0),
    ),
    // Over what stands there, past the line's end too.
    ("abcdef", "Rxy⎋", "xycdef", (0, 1)),
    ("abc", "$Rxyz⎋", "abxyz", (0, 4)),
    // To a character.
    ("path/to/file.rs", "f/x", "pathto/file.rs", (0, 4)),
    ("path/to/file.rs", "2f/D", "path/to", (0, 6)),
    ("path/to/file.rs", "dt.", ".rs", (0, 0)),
    ("path/to/file.rs", "df/", "to/file.rs", (0, 0)),
    ("path/to/file.rs", "$F/x", "path/tofile.rs", (0, 7)),
    ("path/to/file.rs", "$dT/", "path/to/s", (0, 8)),
    ("a,b,c,d", "f,;x", "a,bc,d", (0, 3)),
    ("a,b,c,d", "t,;x", "a,,c,d", (0, 2)),
    ("a,b,c,d", "$F,;,x", "a,b,cd", (0, 5)),
    ("a b c", "fzx", " b c", (0, 0)),
    // Objects.
    ("fix the parser", "wwhhdiw", "fix  parser", (0, 4)),
    ("fix the parser", "wdaw", "fix parser", (0, 4)),
    ("fix the parser", "$daw", "fix the", (0, 6)),
    (
        "say \"hello there\" now",
        "ci\"bye⎋",
        "say \"bye\" now",
        (0, 7),
    ),
    ("say \"hello there\" now", "wwda\"", "say now", (0, 4)),
    ("f(a, g(b), c)", "fbci(x⎋", "f(a, g(x), c)", (0, 7)),
    ("f(a, g(b), c)", "fcdi(", "f()", (0, 2)),
    ("f(a, g(b), c)", "fcda(", "f", (0, 0)),
    ("a [b] c", "wlda[", "a  c", (0, 2)),
    ("f(a, g(b))", "fad%", "f()", (0, 2)),
    ("f(a, g(b))", "ld%", "f", (0, 0)),
    ("f(a, g(b))", "$%x", "fa, g(b))", (0, 1)),
    // Lines.
    ("one\ntwo\nthree", "yyjp", "one\ntwo\none\nthree", (2, 0)),
    ("one\ntwo\nthree", "ddp", "two\none\nthree", (1, 0)),
    ("one\ntwo\nthree", "2ddP", "one\ntwo\nthree", (0, 0)),
    ("one\ntwo\nthree", "dj", "three", (0, 0)),
    ("one\ntwo\nthree", "jdG", "one", (0, 0)),
    ("one\ntwo\nthree", "Gdgg", "", (0, 0)),
    ("one\ntwo\nthree", "jccx⎋", "one\nx\nthree", (1, 0)),
    ("one\n  two\nthree", "J", "one two\nthree", (0, 3)),
    ("one\ntwo\nthree\nfour", "3J", "one two three\nfour", (0, 7)),
    ("one", "onew⎋", "one\nnew", (1, 2)),
    ("one", "Onew⎋", "new\none", (0, 2)),
    ("one\ntwo", "yyjP", "one\none\ntwo", (1, 0)),
    // Characters.
    ("hello", "~~x", "HElo", (0, 2)),
    ("hello", "3rx", "xxxlo", (0, 2)),
    ("hello", "9rx", "hello", (0, 0)),
    ("hello", "xp", "ehllo", (0, 1)),
    ("hello", "2x3p", "lhehehelo", (0, 6)),
    ("hello", "llsXY⎋", "heXYlo", (0, 3)),
    ("hello", "$X", "helo", (0, 3)),
    ("straße", "$h~", "straẞe", (0, 5)),
    ("one two", "ywwP", "one one two", (0, 7)),
    // Again.
    ("a b c d", "dw..", "d", (0, 0)),
    ("one two three", "cwx⎋w.", "x x three", (0, 2)),
    ("one two three", "ciwx⎋w.w.", "x x x", (0, 4)),
    ("one\ntwo", "A;⎋j.", "one;\ntwo;", (1, 3)),
    ("a\nb", "ox⎋.", "a\nx\nx\nb", (2, 0)),
    ("a b c d e", "dw3.", "e", (0, 0)),
    ("a,b,c,d", "dt,x.", ",c,d", (0, 0)),
    ("one two three", "xu.", "ne two three", (0, 0)),
    // Undone and done again.
    ("one two", "dwu", "one two", (0, 0)),
    ("one two", "dwu⌃", "two", (0, 0)),
    ("one two", "cwab⎋u", "one two", (0, 0)),
    // Marked.
    ("one two three", "wved", "one  three", (0, 4)),
    ("one two three", "wviwcX⎋", "one X three", (0, 4)),
    ("one two three", "wvb~", "ONE Two three", (0, 0)),
    ("one\ntwo\nthree", "Vjd", "three", (0, 0)),
    ("one\ntwo\nthree", "jVyP", "one\ntwo\ntwo\nthree", (1, 0)),
    ("one\ntwo", "lvjd", "oo", (0, 1)),
    ("one two three", "veywviwp", "one one three", (0, 6)),
    ("one two", "veoly", "one two", (0, 1)),
    ("one two", "vllrx", "xxx two", (0, 0)),
    ("one\ntwo\nthree", "vjJ", "one two\nthree", (0, 3)),
    ("f(a, b)", "f(vi(d", "f()", (0, 2)),
    ("one two", "v⎋x", "ne two", (0, 0)),
    ("one\ntwo\nthree", "yyjVp", "one\none\nthree", (1, 0)),
    // Marked, counted and done again.
    ("one two three four", "vecx⎋w.", "x x three four", (0, 2)),
    ("ab", "3ix⎋", "xxxab", (0, 2)),
    ("one\ntwo", "2ox⎋", "one\nx\nx\ntwo", (2, 0)),
    ("a\nb", "ix⎋j2.", "xa\nxxb", (1, 1)),
    ("one\n\ntwo", "vjd", "two", (0, 0)),
    ("one\ntwo", "v$d", "two", (0, 0)),
    ("one two three four", "d3iw", " three four", (0, 0)),
    ("one two three four", "vawawd", "three four", (0, 0)),
    (
        "call(\n    a,\n    b\n)",
        "jci(x⎋",
        "call(\n    x\n)",
        (1, 4),
    ),
    ("call(\n    a,\n    b\n)", "jdi(", "call(\n)", (1, 0)),
    ("say it, then f(a)", "ci(b⎋", "say it, then f(b)", (0, 15)),
    ("a\nb\nc\nd", "50%x", "a\n\nc\nd", (1, 0)),
    ("one two", "wciwx⎋u⌃", "one x", (0, 4)),
    ("\n", "ciwab⎋", "ab\n", (0, 1)),
    ("one\ntwo\nthree\nfour", "Vjd.", "", (0, 0)),
    ("one two", "vlrx.", "xxe two", (0, 0)),
    // Whatever key a change ends with.
    ("a.b.c.d", "xdf..", "d", (0, 0)),
    ("abcd", "xru.", "ucd", (0, 0)),
    ("abcd", "xr.l.", "..d", (0, 1)),
    ("ONE TWO\nTHREE", "xguuj.", "ne two\nthree", (1, 0)),
    (
        "one two. three. four",
        "ciwx⎋wct.y⎋w.",
        "x yy. four",
        (0, 3),
    ),
    ("one\ntwo", "ddp.", "two\none\none", (2, 0)),
    ("a (b) c", "f(vf)y$p", "a (b) c(b)", (0, 9)),
    ("one two three", "w2~.", "one TWO three", (0, 8)),
    ("  x", "Iy⎋", "  yx", (0, 2)),
    ("  ", "Ax⎋0I-⎋", "  -x", (0, 2)),
    ("one two", "2yyP", "one two", (0, 0)),
    ("one", "5l3h", "one", (0, 0)),
    ("let x = \"a\\\"b\";", "ci\"z⎋", "let x = \"z\";", (0, 9)),
    (
        "one two\n\nthree four",
        "$jjx",
        "one two\n\nthree fou",
        (2, 8),
    ),
    (
        "one two\n\nthree four",
        "wjjx",
        "one two\n\nthre four",
        (2, 4),
    ),
    ("abc\nx\nabc", "$jkx", "ab\nx\nabc", (0, 1)),
    ("a b\n\nc", "vwJ", "a b\nc", (0, 2)),
    // Typed over what stands there.
    ("one two", "Rxy⎋", "xye two", (0, 1)),
    ("one two", "2Rab⎋", "ababtwo", (0, 3)),
    ("one", "Rabcde⎋", "abcde", (0, 4)),
    ("one two", "Rxyz⌫⌫⎋", "xne two", (0, 0)),
    ("one two\nthree", "Rab⎋j0.", "abe two\nabree", (1, 1)),
    ("one two", "Rab⎋u", "one two", (0, 0)),
    // Small and large.
    ("One two", "g~~", "oNE TWO", (0, 0)),
    ("one two", "gUiw", "ONE two", (0, 0)),
    ("ONE TWO", "wguw", "ONE two", (0, 4)),
    ("one two", "wgUU", "ONE TWO", (0, 0)),
    ("one two three", "wvegU", "one TWO three", (0, 4)),
    ("ONE two", "vU~", "oNE two", (0, 1)),
    ("one\ntwo\nthree", "gUj", "ONE\nTWO\nthree", (0, 0)),
    ("one two", "gUw.w.", "ONE TWO", (0, 4)),
    ("one two", "veu", "one two", (0, 0)),
    ("one two", "veUu", "one two", (0, 0)),
    // In and out, and as far in as the line before.
    (
        "one\ntwo\n\nthree",
        ">G",
        "    one\n    two\n\n    three",
        (0, 0),
    ),
    ("one\ntwo", ">>.", "        one\ntwo", (0, 0)),
    ("    one\n  two", "<j", "one\ntwo", (0, 0)),
    ("one\ntwo", "Vj>", "    one\n    two", (0, 0)),
    ("one\ntwo", "Vj2>", "        one\n        two", (0, 0)),
    (
        "  one\n    two\nend",
        "jo-⎋",
        "  one\n    two\n    -\nend",
        (2, 4),
    ),
    ("  one\nend", "cctwo⎋", "  two\nend", (0, 4)),
    ("  one\nend", "o⎋", "  one\n\nend", (1, 0)),
    ("  one", "Stwo⎋", "  two", (0, 4)),
    // Back, to a line's first letter, by paragraphs.
    ("one two three", "$gex", "one tw three", (0, 6)),
    ("a-b c-d", "$gEx", "a- c-d", (0, 2)),
    ("one\n  two\n  three", "+x", "one\n  wo\n  three", (1, 2)),
    ("one\n  two\n  three", "G-x", "one\n  wo\n  three", (1, 2)),
    ("  one two", "$_x", "  ne two", (0, 2)),
    ("one two", "5|x", "one wo", (0, 4)),
    ("one two  ", "g_x", "one tw  ", (0, 6)),
    (
        "one\n\ntwo\nthree\n\nfour",
        "}x}x",
        "one\n\ntwo\nthree\n\nfour",
        (4, 0),
    ),
    ("one\n\ntwo\nthree", "G{dd", "one\ntwo\nthree", (1, 0)),
    ("one two\n\nthree", "wd}", "one \n\nthree", (0, 3)),
    ("one\n   two", "gjx", "one\n  two", (1, 0)),
    (
        "one\ntwo\n\nthree\n\nfour",
        "dip",
        "\nthree\n\nfour",
        (0, 0),
    ),
    ("one\ntwo\n\nthree\n\nfour", "dap", "three\n\nfour", (0, 0)),
    (
        "one\ntwo\n\nthree",
        "yipP",
        "one\ntwo\none\ntwo\n\nthree",
        (0, 0),
    ),
    ("f(a, g(b), c)", "fbd2i(", "f()", (0, 2)),
    ("f(a, g(b), c)", "fbc2a(x⎋", "fx", (0, 1)),
    // Where it was last, and marked again.
    ("one two", "wihi ⎋0giX⎋", "one hi Xtwo", (0, 7)),
    ("  one", "$gIx⎋", "x  one", (0, 0)),
    ("one\n  two", "gJ", "one  two", (0, 3)),
    ("one two", "wvey$gvd", "one ", (0, 3)),
    // Whole lines of what is marked, and what `p` and `P` take for it.
    ("one two\nthree", "wvD", "three", (0, 4)),
    ("one two\nthree", "wvCx⎋", "x\nthree", (0, 0)),
    ("one two", "wvsx⎋", "one xwo", (0, 4)),
    ("one two\nthree", "wvYP", "one two\none two\nthree", (0, 0)),
    ("one\ntwo", "Vp", "\ntwo", (0, 0)),
    ("one two three", "yiwwviwP$p", "one one threeone", (0, 15)),
    ("one two", "ywVp", "one ", (0, 0)),
    ("one\ntwo\nthree", "vjX", "three", (0, 0)),
    // At the edges, and what is let go.
    ("one two\nthree", "wYp", "one ttwowo\nthree", (0, 7)),
    ("", "ddihi⎋", "hi", (0, 1)),
    ("a(\n)", "J", "a()", (0, 2)),
    ("one  \ntwo", "J", "one  two", (0, 5)),
    ("one\ntwo\nthree", "jddk.", "three", (0, 0)),
    ("one two", "\"ayiwP", "oneone two", (0, 2)),
    ("one two", "\"add", "", (0, 0)),
    ("one two", "x⌦", "e two", (0, 0)),
    ("one two", "$⌫x", "one to", (0, 5)),
    ("one two", "2d⎋x", "ne two", (0, 0)),
    ("one two", "dg⎋x", "ne two", (0, 0)),
    ("one", "xu⌃", "ne", (0, 0)),
];

/// Keys Neovim has and this mode has not: they take what belongs to them along, and the text and the mode stay.
const NOT_HERE: &[&str] = &[
    ":w⏎", ":dd⎋", "/two⏎", "?x⏎", "d/two⏎", "ma", "'a", "`a", "zz", "zt", "ZZ", "qaq", "@a", "[[",
    "]p", "gqip", "gqq", "gwap", "gcc", "gcip", "==", "=ip", "!!", "!ip", "g?w", "g@w", "n", "N",
    "*", "#", "K", "Q", "&", "(", ")", "gx", "g;", "\"a⎋",
];

#[test]
fn a_message_is_edited_as_in_neovim() {
    for (text, keys, wanted, place) in CASES {
        let (now, at) = after(text, keys);
        assert_eq!(
            (now.as_str(), at),
            (*wanted, *place),
            "{keys:?} on {text:?}"
        );
    }
}

#[test]
fn a_key_it_has_not_takes_its_own_along_and_changes_nothing() {
    for keys in NOT_HERE {
        let (mut vi, mut text) = normal("one two\nthree");
        press(&mut vi, &mut text, keys);
        assert_eq!(
            (text.text().as_str(), vi.mode),
            ("one two\nthree", Mode::Normal),
            "{keys:?}"
        );
        // Nothing waits any more either.
        press(&mut vi, &mut text, "0ggx");
        assert_eq!(text.text(), "ne two\nthree", "after {keys:?}");
    }
}

#[test]
fn a_line_of_commands_says_that_there_is_none() {
    let (mut vi, mut text) = normal("one");
    for keys in [":wq", "/on"] {
        press(&mut vi, &mut text, keys);
        assert_eq!(
            vi.key(&mut text, Press::of(Key::Enter)),
            Outcome::NoLine,
            "{keys:?}"
        );
        assert_eq!(vi.key(&mut text, Press::of(Key::Enter)), Outcome::Pass);
    }
    // Taken back as far as its sign, it is none.
    press(&mut vi, &mut text, ":w⌫⌫");
    assert_eq!(vi.key(&mut text, Press::of(Key::Enter)), Outcome::Pass);
}

#[test]
fn text_changed_from_outside_while_marked_or_typed_over_breaks_nothing() {
    for keys in ["Gv", "GV", "$Rabc"] {
        for next in ["d", ">", "J", "⌫", "x⎋", "p", "⎋.", "iw", "o", "gv"] {
            let (mut vi, mut text) = normal("one\ntwo\nthree four");
            press(&mut vi, &mut text, keys);
            text.snapshot();
            text.reads("é", 0);
            press(&mut vi, &mut text, next);
            let (row, col) = text.place();
            assert!(
                row < text.lines().len() && col <= text.chars(row).len(),
                "{keys} {next}"
            );
        }
    }
}

#[test]
fn what_cannot_be_done_does_nothing_and_nothing_panics_at_the_edges() {
    let all = "hjklwbeWBE0^$gG%;,xXrRDCYsSJpPuU.~vVodcyiaIAO1239fFtT\"()[]{}<>'`_|+-=q:mz/é⎋⌃⌫⌦⏎";
    for text in ["", "a", "é ü", "one (two\n\n  three) \"four\"\n", "\n\n"] {
        // Every pair and triple of keys, from the text's start and its end.
        for first in all.chars() {
            for second in all.chars() {
                for (start, third) in [("", 'x'), ("G$", 'w'), ("G$", '"'), ("jl", '⎋')] {
                    let keys = format!("{start}{first}{second}{third}⎋u.p");
                    let (now, (row, col)) = after(text, &keys);
                    let line = now.split('\n').nth(row).expect("a line");
                    assert!(
                        col <= line.chars().count(),
                        "{keys:?} on {text:?}: {now:?} {row} {col}"
                    );
                }
            }
        }
    }
}

#[test]
fn keys_without_a_vi_meaning_are_the_surfaces() {
    let (mut vi, mut text) = normal("text");
    let held = |key| Press {
        alt: true,
        held: true,
        ..Press::of(key)
    };
    for press in [
        Press::of(Key::Other),
        held(Key::Up),
        held(Key::Char('b')),
        Press::of(Key::Enter),
        Press::of(Key::Esc),
        Press {
            ctrl: true,
            held: true,
            ..Press::of(Key::Char('c'))
        },
    ] {
        assert_eq!(vi.key(&mut text, press), Outcome::Pass, "{press:?}");
    }
    // An operator that waits hears none of them, and forgets that it waited.
    for wait in ["d", "r", "2d", "f", "di"] {
        press(&mut vi, &mut text, wait);
        assert_eq!(vi.key(&mut text, Press::of(Key::Other)), Outcome::Pass);
        press(&mut vi, &mut text, "l");
        assert_eq!(text.text(), "text", "after {wait}");
        press(&mut vi, &mut text, wait);
        press(&mut vi, &mut text, "⎋");
        assert_eq!(vi.key(&mut text, Press::of(Key::Esc)), Outcome::Pass);
    }
}

#[test]
fn the_first_and_the_last_line_lead_through_what_was_sent() {
    let (mut vi, mut text) = normal("one\ntwo");
    press(&mut vi, &mut text, "k");
    assert_eq!(text.sent, Some(Sent::Older));
    text.reads("one\ntwo", 0);
    press(&mut vi, &mut text, "j");
    assert_eq!(text.sent, None);
    press(&mut vi, &mut text, "j");
    assert_eq!(text.sent, Some(Sent::Newer));
    // An operator's motion and a marking's never do.
    text.reads("one\ntwo", 0);
    press(&mut vi, &mut text, "vk⎋yk");
    assert_eq!((text.sent, text.text().as_str()), (None, "one\ntwo"));
}

#[test]
fn a_field_is_read_and_written_by_bytes() {
    let mut text = Text::default();
    text.reads("grün\nblau", 6);
    assert_eq!(text.place(), (1, 0));
    text.reads("grün\nblau", 4);
    assert_eq!(text.place(), (0, 3));
    assert_eq!(text.byte((0, 3)), 4);
    assert_eq!(text.byte((1, 4)), 10);
    text.reads("grün", 99);
    assert_eq!(text.place(), (0, 4));
}

#[test]
fn what_is_marked_covers_the_character_under_the_cursor() {
    let (mut vi, mut text) = normal("one two\nthree");
    press(&mut vi, &mut text, "wv");
    assert_eq!(vi.marked(&text), Some(((0, 4), (0, 5))));
    press(&mut vi, &mut text, "b");
    assert_eq!(vi.marked(&text), Some(((0, 0), (0, 5))));
    press(&mut vi, &mut text, "Vj");
    assert_eq!(vi.marked(&text), Some(((0, 0), (1, 5))));
    // Text changed from outside meanwhile.
    text.reads("x", 0);
    assert_eq!(vi.marked(&text), Some(((0, 0), (0, 1))));
}

#[test]
fn what_the_mouse_marks_is_marked() {
    let (mut vi, mut text) = normal("one two\nthree");
    vi.takes(&mut text, (4, 7));
    assert_eq!(vi.marked(&text), Some(((0, 4), (0, 7))));
    press(&mut vi, &mut text, "d");
    assert_eq!(
        (text.text().as_str(), vi.mode),
        ("one \nthree", Mode::Normal)
    );
    // Over the line's end, and one character alone, which is only the cursor's.
    vi.takes(&mut text, (2, 5));
    assert_eq!(vi.marked(&text), Some(((0, 2), (0, 4))));
    vi.takes(&mut text, (5, 6));
    assert_eq!((vi.mode, text.place()), (Mode::Normal, (1, 0)));
    text.reads("one", 3);
    vi.takes(&mut text, (3, 3));
    assert_eq!((vi.mode, text.place()), (Mode::Normal, (0, 2)));
}

#[test]
fn the_arrows_move_in_what_is_typed_over_and_it_goes_on() {
    let (mut vi, mut text) = normal("abcdef");
    press(&mut vi, &mut text, "2Rx");
    vi.key(&mut text, Press::of(Key::Right));
    assert_eq!(vi.mode, Mode::Replace);
    press(&mut vi, &mut text, "y⌫y⎋");
    // The count types nothing again, and Backspace brings back what stood there.
    assert_eq!((text.text().as_str(), text.place()), ("xbydef", (0, 2)));
    press(&mut vi, &mut text, "u");
    assert_eq!(text.text(), "xbcdef", "only what came after the arrow");
}

/// ⌃E and the like are the surface's, which goes elsewhere with them.
#[test]
fn what_is_typed_over_goes_on_where_a_key_of_the_surface_went() {
    let (mut vi, mut text) = normal("abcd");
    press(&mut vi, &mut text, "RX");
    let end = Press {
        ctrl: true,
        held: true,
        ..Press::of(Key::Char('e'))
    };
    assert_eq!(vi.key(&mut text, end), Outcome::Pass);
    text.go(0, 4);
    press(&mut vi, &mut text, "⌫");
    assert_eq!(text.text(), "Xbcd", "nothing of another place comes back");
}

#[test]
fn the_surfaces_undo_leaves_what_was_begun_first() {
    // What is marked, typed over or waited for: `u` would mean something else there.
    for begun in ["vl", "Rz", "r", "d", "3"] {
        let (mut vi, mut text) = normal("one Two");
        press(&mut vi, &mut text, "x");
        press(&mut vi, &mut text, begun);
        let typed = begun.starts_with('R');
        vi.takes_back(&mut text, false);
        let stood = if typed { "ne Two" } else { "one Two" };
        assert_eq!(
            (text.text().as_str(), vi.mode),
            (stood, Mode::Normal),
            "{begun}"
        );
        vi.takes_back(&mut text, true);
        let again = if typed { "ze Two" } else { "ne Two" };
        assert_eq!(text.text(), again, "{begun}");
    }
}

#[test]
fn a_press_of_the_mouse_leaves_what_is_typed_over_going_on() {
    let (mut vi, mut text) = normal("abcdef");
    press(&mut vi, &mut text, "Rx");
    vi.takes(&mut text, (3, 3));
    press(&mut vi, &mut text, "y⌫⌫");
    // Nothing from before the press comes back.
    assert_eq!((text.text().as_str(), text.place()), ("xbcdef", (0, 2)));
    assert_eq!(vi.mode, Mode::Replace);
}
