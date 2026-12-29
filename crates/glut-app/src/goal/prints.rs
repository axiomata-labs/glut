//! Whether a check printed something it never printed before: how Glut sees that the rounds of a goal move, without a
//! model that says so.
//!
//! Two runs of the same tests never print the same: times, places in a file, names made up for the occasion differ. A
//! [`Print`] leaves out what differs by itself and keeps what tells — which tests, which errors, how many of them.

use std::collections::BTreeMap;

/// What a check printed, as far as it tells how the work stands.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Print(BTreeMap<String, u32>);

/// An output of so few lines says what it says in its numbers: `p95: 340 ms`.
const FEW_LINES: usize = 3;
/// Words that count something: the number beside one tells.
const COUNTS: [&str; 20] = [
    "passed",
    "passing",
    "pass",
    "failed",
    "failing",
    "fail",
    "failure",
    "failures",
    "error",
    "errors",
    "warning",
    "warnings",
    "problem",
    "problems",
    "skipped",
    "ignored",
    "pending",
    "todo",
    "issues",
    "violations",
];
/// How the lines begin a build tool says its progress in: which of them come depends on what was built before.
const PROGRESS: [&str; 14] = [
    "Compiling",
    "Checking",
    "Building",
    "Finished",
    "Fresh",
    "Running",
    "Blocking",
    "Downloading",
    "Downloaded",
    "Updating",
    "Locking",
    "Adding",
    "Installing",
    "Resolving",
];

impl Print {
    pub fn of(output: &str) -> Self {
        let output = unstyled(output);
        let lines = output.lines().map(str::trim).filter(|line| {
            let first = line.split_whitespace().next();
            first.is_some_and(|word| !PROGRESS.contains(&word))
        });
        let lines: Vec<&str> = lines.collect();
        let few = lines.len() <= FEW_LINES;
        let mut print = BTreeMap::new();
        for line in lines {
            let line = match few {
                true => line.to_owned(),
                false => told(line),
            };
            *print.entry(line).or_insert(0) += 1;
        }
        Print(print)
    }
}

/// `text` without the codes that colour it.
fn unstyled(text: &str) -> String {
    let mut parts = text.split("\u{1b}[");
    let mut plain = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let ends = part.find(|c: char| ('@'..='~').contains(&c));
        plain.push_str(ends.map_or("", |at| &part[at + 1..]));
    }
    plain
}

/// `line` without what differs from run to run by itself.
fn told(line: &str) -> String {
    let words: Vec<&str> = line.split_whitespace().collect();
    let counts = |at: Option<usize>| {
        let word = at.and_then(|at| words.get(at))?;
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        Some(COUNTS.contains(&word.to_ascii_lowercase().as_str()))
    };
    let mut told = Vec::with_capacity(words.len());
    for (at, word) in words.iter().enumerate() {
        let beside = [at.checked_sub(1), Some(at + 1), Some(at + 2)];
        let counted = word.starts_with(|c: char| c.is_ascii_digit() || c == '(')
            && beside.into_iter().any(|at| counts(at) == Some(true));
        // `failures=2`, `errors:1`, `71%` say it in one word.
        let own = word.contains('%')
            || word
                .split(['=', ':', '('])
                .any(|part| COUNTS.contains(&part.to_ascii_lowercase().as_str()));
        told.push(match counted || own {
            true => (*word).to_owned(),
            false if is_temporary(word) => "~".to_owned(),
            false => bare(word),
        });
    }
    told.join(" ")
}

/// Whether `word` names something in a temporary folder: the next run has another.
fn is_temporary(word: &str) -> bool {
    ["/tmp/", "/var/folders/", "/temp/", "\\temp\\"]
        .iter()
        .any(|part| word.to_ascii_lowercase().contains(part))
}

/// `word` with a `#` for each number and each name made up of digits: a line, a time, a port, a hash.
fn bare(word: &str) -> String {
    let mut bare = String::with_capacity(word.len());
    let mut rest = word;
    while let Some(first) = rest.chars().next() {
        if !first.is_alphanumeric() {
            // Of `12:34`, `1.24` and `1,204` one is left.
            if !(matches!(first, '.' | ':' | ',') && bare.ends_with('#')) {
                bare.push(first);
            }
            rest = &rest[first.len_utf8()..];
            continue;
        }
        let end = rest
            .find(|c: char| !c.is_alphanumeric())
            .unwrap_or(rest.len());
        let (part, more) = rest.split_at(end);
        match differs(part) {
            true if bare.ends_with('#') => {}
            true => bare.push('#'),
            false => {
                // What was swallowed between a number and a word stands there again: `a.rs:12:error`.
                if bare.ends_with('#') {
                    bare.push(':');
                }
                bare.push_str(part);
            }
        }
        rest = more;
    }
    bare
}

/// Whether `part`, letters and digits alone, is a number or a hash: an error's own name, `E0308` or `TS2322`, is none.
fn differs(part: &str) -> bool {
    if part.starts_with(|c: char| c.is_ascii_digit()) {
        return true;
    }
    let digits = part.chars().filter(char::is_ascii_digit).count();
    let hex = part
        .chars()
        .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
    hex && digits >= 2 && part.len() >= 4
}

#[cfg(test)]
mod tests {
    use super::*;

    fn same(one: &str, other: &str) -> bool {
        Print::of(one) == Print::of(other)
    }

    const CARGO: &str = "   Compiling textkit v0.1.0 (/Users/x/textkit)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.52s
     Running unittests src/lib.rs (target/debug/deps/textkit-1f2e3d4c5b6a7988)

running 3 tests
test tests::splits ... ok
test tests::joins ... FAILED
test tests::trims ... FAILED

failures:

---- tests::joins stdout ----

thread 'tests::joins' (81234) panicked at src/lib.rs:42:9:
assertion `left == right` failed

failures:
    tests::joins
    tests::trims

test result: FAILED. 1 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s

error: test failed, to rerun pass `--lib`
[exit code 101]";

    #[test]
    fn the_same_tests_failing_the_same_way_print_the_same() {
        // Another line, another thread, another time, another order, and this time nothing to compile.
        let again = CARGO
            .replace("   Compiling textkit v0.1.0 (/Users/x/textkit)\n", "")
            .replace("0.52s", "1.20s")
            .replace("0.03s", "1.11s")
            .replace("81234", "9")
            .replace("lib.rs:42:9", "lib.rs:57:13")
            .replace("1f2e3d4c5b6a7988", "aa01bb02cc03dd04")
            .replace(
                "test tests::joins ... FAILED\ntest tests::trims ... FAILED",
                "test tests::trims ... FAILED\ntest tests::joins ... FAILED",
            );
        assert!(
            same(CARGO, &again),
            "{:?}\n{:?}",
            Print::of(CARGO),
            Print::of(&again)
        );
    }

    #[test]
    fn a_test_more_that_passes_or_another_error_prints_something_new() {
        let one_less = CARGO
            .replace("test tests::trims ... FAILED", "test tests::trims ... ok")
            .replace("1 passed; 2 failed", "2 passed; 1 failed");
        assert!(!same(CARGO, &one_less));
        for (one, other) in [
            // pytest
            (
                "FAILED tests/test_a.py::test_x - assert 1 == 2\nFAILED tests/test_a.py::test_y\ncollected 9 items\n\
                 ========= 2 failed, 7 passed in 0.12s =========",
                "FAILED tests/test_a.py::test_x - assert 1 == 2\ncollected 9 items\nplatform darwin\n\
                 ========= 1 failed, 8 passed in 0.12s =========",
            ),
            // vitest
            (
                "a\nb\nc\n Tests  2 failed | 10 passed (12)\n Duration  1.21s",
                "a\nb\nc\n Tests  1 failed | 11 passed (12)\n Duration  1.21s",
            ),
            // tsc
            (
                "src/a.ts(12,5): error TS2322: no\nsrc/a.ts(14,5): error TS2322: no\nx\ny",
                "src/a.ts(12,5): error TS2322: no\nx\ny\nz",
            ),
            (
                "src/a.ts(12,5): error TS2322: no\nx\ny\nz",
                "src/a.ts(12,5): error TS2345: no\nx\ny\nz",
            ),
            // unittest, go, a coverage
            (
                "a\nb\nc\nd\nFAILED (failures=2, errors=1)",
                "a\nb\nc\nd\nFAILED (failures=1, errors=1)",
            ),
            (
                "a\nb\nc\nd\n--- FAIL: TestA (0.00s)\n--- FAIL: TestB (0.00s)",
                "a\nb\nc\nd\n--- FAIL: TestA (0.00s)",
            ),
            ("a\nb\nc\nd\nTOTAL 71%", "a\nb\nc\nd\nTOTAL 74%"),
        ] {
            assert!(!same(one, other), "{:?}", Print::of(one));
        }
    }

    #[test]
    fn what_differs_by_itself_is_nothing_new() {
        for (one, other) in [
            ("FAIL a/b 0.012s\n1\n2\n3", "FAIL a/b 1.250s\n1\n2\n3"),
            (
                "src/a.ts(12,5): error TS2322: no\nx\ny\nz",
                "src/a.ts(17,9): error TS2322: no\nx\ny\nz",
            ),
            (
                "at /private/var/folders/x1/T/tmp.aBcD/a.txt\nx\ny\nz",
                "at /private/var/folders/x1/T/tmp.zYxW/a.txt\nx\ny\nz",
            ),
            (
                "listening on 127.0.0.1:51234\nx\ny\nz",
                "listening on 127.0.0.1:60001\nx\ny\nz",
            ),
            (
                "id 7c9e6679-7425-40de-944b-e07fc1f90ae7\nx\ny\nz",
                "id 1b4e28ba-2fa1-11d2-883f-0016d3cca427\nx\ny\nz",
            ),
        ] {
            assert!(
                same(one, other),
                "{:?}\n{:?}",
                Print::of(one),
                Print::of(other)
            );
        }
    }

    #[test]
    fn a_short_output_says_it_in_its_numbers() {
        assert!(!same(
            "p95: 340 ms\n[exit code 1]",
            "p95: 280 ms\n[exit code 1]"
        ));
        assert!(same("\u{1b}[31mbad\u{1b}[0m", "bad"));
    }
}
