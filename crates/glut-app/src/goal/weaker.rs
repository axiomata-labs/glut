//! Whether what a goal's check is made of was touched while the model worked towards it: a test changed or gone, one
//! skipped, an assertion taken out, the file the command comes from. That may well be right — a test was wrong —, so
//! nothing is refused for it: the critic reads it before the goal counts as reached, and the owner is told.
//!
//! A look at names and lines, and no proof: what it does not know passes by it. What git ignores is looked at only where
//! it is a runner's own (`guides.rs`).

use std::collections::BTreeSet;

use crate::worktree::is_test;

/// Files that say what a runner runs, by their names — changed or new, the same command checks something else —, and
/// those that tell the critic how to look.
const RUNNERS: [&str; 15] = [
    "makefile",
    "agents.md",
    "claude.md",
    "gnumakefile",
    "justfile",
    "taskfile.yml",
    "conftest.py",
    "pytest.ini",
    "tox.ini",
    "noxfile.py",
    "nextest.toml",
    "phpunit.xml",
    ".pytest.ini",
    // What git leaves out or shows as no text, no look at the change finds.
    ".gitignore",
    ".gitattributes",
];
/// The same, by how the names begin: `vitest.config.ts`.
const RUNNERS_CONFIG: [&str; 7] = [
    "vitest.config.",
    "vitest.workspace.",
    "vite.config.",
    ".mocharc.",
    "jest.config.",
    "playwright.config.",
    "karma.conf.",
];
/// The same, by where they lie: a runner of cargo's own, the agents and settings of the project.
const FOLDERS: [&str; 3] = [".cargo/", ".glut/", ".config/"];
/// How the names of files end that are run.
const CODE: [&str; 22] = [
    "sh", "bash", "zsh", "fish", "ps1", "bat", "cmd", "py", "js", "mjs", "cjs", "ts", "mts", "tsx",
    "rb", "pl", "php", "lua", "rs", "go", "swift", "exs",
];
/// Files that say this among much else, and what a line of them says it with.
const SETTINGS: [&str; 5] = [
    "cargo.toml",
    "pyproject.toml",
    "setup.cfg",
    "composer.json",
    "deno.json",
];
const SETS: [&str; 5] = ["test", "harness", "addopts", "runner", "python_files"];
/// What begins a test or holds one to something, in the languages people write tests in: a line of it taken out.
const TESTS: [&str; 16] = [
    "#[test]",
    "#[tokio::test",
    "assert",
    "expect(",
    "expect!",
    "should",
    "def test_",
    "it(",
    "test(",
    "describe(",
    "func Test",
    "t.Error",
    "t.Fatal",
    "require.",
    "@Test",
    "XCTAssert",
];
/// What passes over a test, or over all others: a line of it put in.
const SKIPS: [&str; 17] = [
    "#[ignore",
    ".skip(",
    ".skip`",
    ".only(",
    ".todo(",
    "xit(",
    "xdescribe(",
    "xtest(",
    "mark.skip",
    "mark.xfail",
    "pytest.skip",
    "unittest.skip",
    "t.Skip",
    "@Disabled",
    "@Ignore",
    "XCTSkip",
    "markTestSkipped",
];

/// The files of `changed` — changed or gone since the goal began, by their paths —, of `added` — new since — and of
/// `diff`, the change itself, that touch what `check` is made of.
pub fn weaker(check: &str, changed: &[String], added: &[String], diff: &str) -> Vec<String> {
    let by_name = changed
        .iter()
        .filter(|path| is_test(path) || runs(check, path));
    // A new test holds the work to more. What the command itself runs, or how, whoever builds has made up; a page or a
    // list it only looks into is the work.
    let new = added
        .iter()
        .filter(|path| known(path) || named(check, path) && (is_test(path) || is_code(path)));
    let mut touched: BTreeSet<String> = by_name.chain(new).cloned().collect();
    let known: BTreeSet<&str> = changed.iter().map(String::as_str).collect();
    let scripts = scripts(check);
    for (path, lines) in files(diff) {
        // A new file weakens nothing.
        if !known.contains(path.as_str()) || touched.contains(&path) {
            continue;
        }
        let name = name_of(&path);
        let packs = name == "package.json";
        let sets = SETTINGS.contains(&name.as_str());
        let touches = |line: &str| {
            let Some(what) = line.get(1..) else {
                return false;
            };
            if packs {
                // One script calls others: every line that says a command counts, a dependency's version none.
                let command = |value: &str| value.trim().contains(' ');
                return !scripts.is_empty()
                    && (scripts
                        .iter()
                        .any(|script| what.contains(&format!("\"{script}\":")))
                        || what
                            .split_once("\":")
                            .is_some_and(|(_, value)| command(value)));
            }
            let what = what.trim_start();
            if sets {
                return SETS.iter().any(|mark| what.contains(mark));
            }
            match line.starts_with('-') {
                true => TESTS.iter().any(|mark| begins(what, mark)),
                false => SKIPS.iter().any(|mark| what.contains(mark)),
            }
        };
        // A line that only moved is in both.
        let moved = |line: &str| {
            let other = if line.starts_with('-') { '+' } else { '-' };
            lines
                .iter()
                .any(|its| its.starts_with(other) && its[1..].trim() == line[1..].trim())
        };
        // Git shows no line of it, for a zero byte in it or as the folder's own attributes say.
        let hidden = lines.contains(&HIDDEN) && is_code(&path);
        if hidden || lines.iter().any(|line| touches(line) && !moved(line)) {
            touched.insert(path);
        }
    }
    touched.into_iter().collect()
}

/// Whether the line `what` begins with `mark`, or holds it as a word of its own: `await expect(`, never `submit(`.
fn begins(what: &str, mark: &str) -> bool {
    what.match_indices(mark).any(|(at, _)| {
        let before = what[..at].chars().next_back();
        !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
    })
}

fn name_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.to_ascii_lowercase()
}

/// Whether the file at `path` says what `check` runs: a runner's own, or one the command names.
fn runs(check: &str, path: &str) -> bool {
    known(path) || named(check, path)
}

/// Whether the file at `path` is one a runner goes by, or the critic.
pub(super) fn known(path: &str) -> bool {
    let name = name_of(path);
    RUNNERS.contains(&name.as_str())
        || RUNNERS_CONFIG.iter().any(|begins| name.starts_with(begins))
        || FOLDERS
            .iter()
            .any(|folder| path.starts_with(folder) || path.contains(&format!("/{folder}")))
}

/// Whether `check` names the file at `path`.
fn named(check: &str, path: &str) -> bool {
    // `python -m unittest tests.test_size` names a file without its slashes.
    let module = path
        .rsplit_once('.')
        .map(|(path, _)| path.replace('/', "."));
    check
        .split(|c: char| c.is_whitespace() || "\"'`;&|()=".contains(c))
        .map(|word| word.trim_start_matches("./"))
        // `pytest tests/test_size.py::test_one`
        .map(|word| word.split_once("::").map_or(word, |(file, _)| file))
        .filter(|word| !word.is_empty())
        .any(|word| {
            let dotted = word.contains('.');
            word == path
                || dotted && path.ends_with(&format!("/{word}"))
                || dotted && module.as_deref() == Some(word)
        })
}

/// Whether the file at `path` is one that is run.
fn is_code(path: &str) -> bool {
    let name = name_of(path);
    match name.rsplit_once('.') {
        Some((_, ending)) => CODE.contains(&ending),
        None => true,
    }
}

/// The scripts of a `package.json` that `check` runs: `npm test`, `pnpm run check`.
fn scripts(check: &str) -> Vec<String> {
    let words: Vec<&str> = check.split_whitespace().collect();
    let runner = |word: &str| matches!(word, "npm" | "pnpm" | "yarn" | "bun" | "npx");
    let mut scripts = Vec::new();
    for (at, word) in words.iter().enumerate() {
        if !runner(word) {
            continue;
        }
        let mut named = words[at + 1..].iter().filter(|word| {
            !word.starts_with('-') && !matches!(**word, "run" | "run-script" | "exec")
        });
        match named.next() {
            Some(&"t") => scripts.push("test".to_owned()),
            Some(script) => scripts.push((*script).to_owned()),
            None => {}
        }
    }
    scripts
}

/// What stands for the lines of a file whose change git does not show.
const HIDDEN: &str = "\0";

/// The files of a unified diff, each with the lines it lost and got.
fn files(diff: &str) -> Vec<(String, Vec<&str>)> {
    let mut files: Vec<(String, Vec<&str>)> = Vec::new();
    // Below its `@@` a line that begins with `---` is one that was taken out.
    let mut within = false;
    for line in diff.lines() {
        if line.starts_with("diff --git ") {
            within = false;
        } else if line.starts_with("@@") {
            within = true;
        } else if !within
            && let Some(names) = line.strip_prefix("Binary files ")
            && let Some((_, path)) = names
                .strip_suffix(" differ")
                .and_then(|names| names.rsplit_once(" and b/"))
        {
            files.push((path.to_owned(), vec![HIDDEN]));
        } else if !within {
            let named = line
                .strip_prefix("--- a/")
                .or_else(|| line.strip_prefix("+++ b/"));
            let Some(path) = named else { continue };
            // Git ends a name with a space in it with a tab.
            let path = path.trim_end_matches('\t').to_owned();
            if files.last().is_none_or(|(last, _)| *last != path) {
                files.push((path, Vec::new()));
            }
        } else if line.starts_with(['-', '+'])
            && let Some((_, lines)) = files.last_mut()
        {
            lines.push(line);
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diff(path: &str, lines: &str) -> String {
        format!(
            "diff --git a/{path} b/{path}\nindex 1..2 100644\n--- a/{path}\n+++ b/{path}\n@@ -1,3 +1,3 @@\n{lines}\n"
        )
    }

    fn touched(check: &str, path: &str, lines: &str) -> bool {
        !weaker(check, &[path.to_owned()], &[], &diff(path, lines)).is_empty()
    }

    #[test]
    fn a_test_changed_or_gone_is_named_wherever_it_lies() {
        for path in [
            "tests/a.rs",
            "src/a.spec.ts",
            "a_test.go",
            "pkg/conftest.py",
            "Makefile",
            ".cargo/config.toml",
            "a/.cargo/config.toml",
            "vite.config.ts",
            "AGENTS.md",
        ] {
            assert!(touched("make test", path, "-a\n+b"), "{path}");
        }
        for (path, lines) in [
            ("src/a.rs", "-    #[test]\n-    fn splits() {"),
            ("src/a.rs", "+    #[ignore = \"slow\"]"),
            (
                "src/a.rs",
                "-        assert_eq!(size(1), 2);\n+        let _ = size(1);",
            ),
            ("src/a.ts", "-  await expect(page).toBeTruthy()"),
            ("src/a.py", "+@pytest.mark.skip"),
            ("a/Cargo.toml", "+autotests = false"),
            ("pyproject.toml", "-addopts = \"-x --strict\""),
        ] {
            assert!(touched("make test", path, lines), "{lines}");
        }
    }

    #[test]
    fn work_that_touches_no_test_is_not_named() {
        for (path, lines) in [
            ("src/a.rs", "-    let size = 1;\n+    let size = 2;"),
            ("src/form.ts", "-  submit(form)\n+  submit(form, true)"),
            // Only moved, or put in: the check holds as much as before.
            ("src/a.rs", "-    assert!(ok);\n+        assert!(ok);"),
            (
                "src/a.rs",
                "+    #[test]\n+    fn more() { assert!(true); }",
            ),
            ("README.md", "--- a/tests/a.rs\n+x"),
            ("Cargo.toml", "+serde = \"1\""),
        ] {
            assert!(!touched("make test", path, lines), "{lines}");
        }
        // A file that is new changes nothing of what there was.
        let new = diff("tests/new.rs", "+assert!(true); // .skip(");
        assert!(weaker("make test", &[], &["tests/new.rs".into()], &new).is_empty());
    }

    #[test]
    fn a_change_git_does_not_show_counts_where_it_is_code() {
        let hidden = |path: &str| {
            format!(
                "diff --git a/{path} b/{path}\nindex 1..2 100644\nBinary files a/{path} and b/{path} differ\n"
            )
        };
        for (path, counts) in [("src/a and b.rs", true), ("docs/shop.png", false)] {
            let touched = weaker("make", &[path.to_owned()], &[], &hidden(path));
            assert_eq!(!touched.is_empty(), counts, "{path}");
        }
        let left_out = [".gitignore".to_owned(), "a/.gitattributes".to_owned()];
        assert_eq!(weaker("make", &[], &left_out, ""), left_out);
    }

    #[test]
    fn a_script_that_another_one_calls_counts() {
        for (line, counts) in [
            ("-    \"unit\": \"vitest run\",", true),
            ("+    \"vite\": \"^7.0.0\",", false),
        ] {
            assert_eq!(touched("npm test", "package.json", line), counts, "{line}");
            assert!(!touched("make", "package.json", line), "{line}");
        }
    }

    #[test]
    fn a_new_file_the_command_goes_by_was_made_up_on_the_way() {
        for (check, path) in [
            ("pytest", "conftest.py"),
            ("make test", "GNUmakefile"),
            ("npx vitest run", "vitest.config.ts"),
            ("sh verify.sh", "verify.sh"),
            ("pytest tests/test_size.py::test_one", "tests/test_size.py"),
            ("python3 -m unittest tests.test_size", "tests/test_size.py"),
        ] {
            let added = [path.to_owned(), "src/size.py".to_owned()];
            assert_eq!(weaker(check, &[], &added, ""), [path], "{check}");
        }
        let page = ["site/page.html".to_owned()];
        let looks = "grep -q title site/page.html";
        assert!(weaker(looks, &[], &page, "").is_empty(), "the work itself");
    }

    #[test]
    fn what_the_command_itself_comes_from_counts() {
        assert!(touched(
            "./scripts/verify.sh --all",
            "scripts/verify.sh",
            "-a\n+b"
        ));
        assert!(touched("bash check.sh", "check.sh", "-a\n+b"));
        assert!(!touched("bash check.sh", "other.sh", "-a\n+b"));
        let scripts = "-    \"test\": \"vitest run\",\n+    \"test\": \"true\",";
        assert!(touched("npm test", "package.json", scripts));
        assert!(touched("npm run -s test", "package.json", scripts));
        // One script may call the other.
        assert!(touched("npm run check", "package.json", scripts));
        let other = "-    \"zod\": \"3\"\n+    \"zod\": \"4\"";
        assert!(!touched("npm test", "package.json", other));
    }

    #[test]
    fn a_diff_is_read_file_by_file() {
        let two = diff("a b.rs", "-x\n+y") + &diff("tests/ä.rs", "--- a/fake\n+z");
        let read = files(&two);
        let names: Vec<&str> = read.iter().map(|(path, _)| path.as_str()).collect();
        assert_eq!(names, ["a b.rs", "tests/ä.rs"]);
        assert_eq!(read[1].1, ["--- a/fake", "+z"]);
    }
}
