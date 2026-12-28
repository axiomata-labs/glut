//! What the sandbox kept a command from, said behind its output: the system's own words (`Operation not permitted`)
//! name neither the cause nor a way on, and a model that reads only them tries the same again or asks for the wrong
//! thing.

use std::path::{Component, Path, PathBuf};

use super::{Policy, is_secret_env, keeps_out, scan};

/// How a program says it was refused, in small letters: macOS and Linux, a folder something is mounted in, Windows —
/// in its owner's language, of those Glut speaks.
const REFUSED: [&str; 17] = [
    "operation not permitted",
    "permission denied",
    "resource busy",
    "read-only file system",
    "access is denied",
    "access to the path",
    "zugriff verweigert",
    "wurde verweigert",
    "acceso denegado",
    "denegado el acceso",
    "accès refusé",
    "est refusé",
    "accesso negato",
    "accesso al percorso",
    "acesso negado",
    "アクセスが拒否され",
    "拒绝访问",
];
/// How many refusals are looked at.
const MOST_LINES: usize = 50;

/// What stays where it is, and every folder on the way to it with it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Held {
    root: PathBuf,
    things: Vec<PathBuf>,
    /// The command only read ([`Policy::reading`]): the whole project stayed as it is.
    reads: bool,
}

/// Said to one that only reads: what to do instead, not how to get round it.
const ONLY_READS: &str = "[the sandbox: you only read in this project, so its files stay as they are; builds and tests \
                          write in their own folders (`target`, `node_modules/.cache` …). Say in your answer what \
                          has to change]\n";

impl Held {
    /// What `policy` holds over folders in which `found` was found.
    pub(crate) fn of(policy: &Policy, found: &scan::Found) -> Self {
        let secrets = found.env_files.iter();
        let secrets = secrets.filter(|file| is_secret_env(file) || scan::is_known(file));
        Held {
            root: policy.root.clone(),
            reads: policy.reads,
            things: secrets
                .chain(policy.linked_secrets(found))
                .chain(found.guarded.keys())
                .cloned()
                .collect(),
        }
    }

    /// The note for a command that ran from `cwd` and wrote `output`: the first refusal whose path is one the sandbox
    /// holds. `None` where another cause is as likely.
    pub(crate) fn note(&self, output: &str, cwd: &Path) -> Option<String> {
        let refused = |line: &&str| {
            let line = line.to_lowercase();
            REFUSED.iter().any(|said| line.contains(said))
        };
        let mut lines = output.lines().filter(refused).take(MOST_LINES);
        let named = lines.find_map(|line| named_in(line).find_map(|word| self.why(word, cwd)));
        // A program may name the file on another line than the refusal (cargo: `failed to open: …`, `Caused by: …`).
        let elsewhere = || {
            let of_ours = output.contains(&*self.root.to_string_lossy());
            (self.reads && of_ours && output.lines().any(|line| refused(&line)))
                .then(|| ONLY_READS.to_owned())
        };
        named.or_else(elsewhere)
    }

    fn why(&self, word: &str, cwd: &Path) -> Option<String> {
        let place = |from: &Path| plain(&from.join(word));
        // The command may have gone elsewhere before: from the working folder's top is the other way to read a name.
        [place(cwd), place(&self.root)].iter().find_map(|path| {
            let below = path.strip_prefix(&self.root).ok()?;
            if below.as_os_str().is_empty() {
                return None;
            }
            if self.reads && !scan::is_env(&name_of(path)) {
                return Some(ONLY_READS.to_owned());
            }
            let shown = shown(below);
            let escape = "run it again with `dangerously_disable_sandbox`, which asks the user";
            if let Some(thing) = self.things.iter().find(|thing| *thing != path && thing.starts_with(path)) {
                let thing = self::shown(thing.strip_prefix(&self.root).unwrap_or(thing));
                return Some(format!(
                    "[the sandbox: `{shown}` cannot be moved or deleted while `{thing}` lies in it. Make the new \
                     folder, move the rest into it and ask the user to move `{thing}` — or {escape}]\n"
                ));
            }
            let named = below.file_name().is_some_and(|name| name.eq_ignore_ascii_case("HEAD"));
            if self.things.contains(path) || keeps_out(&crate::paths::text(below)) {
                // After a `cd` of the command's own its word names the file from there.
                let mut there = self.things.iter().filter(|thing| thing.ends_with(below));
                let shown = match (self.things.contains(path), there.next(), there.next()) {
                    (false, Some(only), None) => {
                        self::shown(only.strip_prefix(&self.root).unwrap_or(only))
                    }
                    _ => shown,
                };
                let is_secret = is_secret_env(path) || scan::is_known(path);
                let refused = match is_secret && scan::is_env(&name_of(path)) {
                    true => "reads, moves or deletes",
                    false => "changes, moves or deletes",
                };
                Some(format!(
                    "[the sandbox: no command {refused} `{shown}`. Leave it to the user]\n"
                ))
            } else if scan::is_env(&name_of(path)) {
                Some(format!(
                    "[the sandbox: no command reads `{shown}`, its name is a secret's. `read_file` shows it, \
                     `write_file` writes one like it]\n"
                ))
            } else {
                named.then(|| {
                    format!(
                        "[the sandbox: no command makes a file named HEAD (`{shown}`), it could turn the folder into a \
                         git repository. Take another name, or leave it to the user]\n"
                    )
                })
            }
        })
    }
}

fn name_of(path: &Path) -> std::borrow::Cow<'_, str> {
    path.file_name().unwrap_or_default().to_string_lossy()
}

/// A path within the note: whoever named the file chose the words, so it stays one short line.
fn shown(path: &Path) -> String {
    crate::permissions::named(&crate::paths::text(path)).replace('`', "")
}

/// The words of a program's line that may be paths: what stands in quotes whole, else what stands between spaces.
fn named_in(line: &str) -> impl Iterator<Item = &str> {
    let quoted = line
        .split(['\'', '"', '`', '\u{2018}', '\u{2019}'])
        .skip(1)
        .step_by(2);
    let words = line
        .split(|c: char| c.is_whitespace() || "'\"`\u{2018}\u{2019}:,()[]".contains(c))
        .map(|word| {
            // A sentence's end (`Access is denied.`) is no part of a name.
            let name = word.strip_suffix('.');
            let name = name.filter(|name| !name.is_empty() && !name.ends_with(['.', '/']));
            name.unwrap_or(word).trim_end_matches('/')
        });
    quoted
        .chain(words)
        .filter(|word| !word.is_empty() && *word != "/")
}

/// `path` with `.` and `..` gone by name.
fn plain(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_names_what_lies_in_the_way_and_only_that() {
        let root = PathBuf::from("/w");
        let things = ["web/.env", "lib/.git", ".vscode"];
        let held = Held {
            root: root.clone(),
            things: things.iter().map(|path| root.join(path)).collect(),
            reads: false,
        };
        let note = |line: &str| held.note(line, &root).unwrap_or_default();
        for line in [
            "mv: rename web to app: Operation not permitted",
            "mv: cannot move 'web' to 'app': Device or resource busy",
            "PermissionError: [Errno 1] Operation not permitted: 'web' -> 'app'",
            "fatal: renaming 'web' failed: Operation not permitted",
            "rm: /w/web/: Operation not permitted",
            "ok\nmv: rename ./web/../web to x: Operation not permitted\nmore",
        ] {
            assert!(
                note(line).contains("`web` cannot be moved or deleted while `web/.env`"),
                "{line}"
            );
        }
        assert!(
            note("rm: web/.env: Operation not permitted")
                .contains("reads, moves or deletes `web/.env`")
        );
        // The sentence ends, not a name.
        assert_eq!(note("mkdir /elsewhere/go: Access is denied."), "");
        assert!(
            note("touch: .vscode/x: Operation not permitted")
                .contains("changes, moves or deletes `.vscode/x`")
        );
        // The command went into `web` first, or into one of two that hold such a file.
        assert!(note("cp: .env: Operation not permitted").contains("deletes `web/.env`"));
        let both = Held {
            things: ["web/.env", "api/.env"]
                .iter()
                .map(|path| root.join(path))
                .collect(),
            ..held.clone()
        };
        let both = both
            .note("cp: .env: Operation not permitted", &root)
            .unwrap();
        assert!(both.contains("deletes `.env`"), "{both}");
        let template = note("cp: .env.example: Operation not permitted");
        assert!(
            template.contains("no command reads `.env.example`"),
            "{template}"
        );
        assert!(note("cat: .env.local: Operation not permitted").contains("`.env.local`"));
        assert!(
            note("Der Zugriff auf den Pfad \".env.local\" wurde verweigert.")
                .contains("`.env.local`")
        );
        assert!(note("mv: rename lib to x: Operation not permitted").contains("`lib/.git`"));
        assert!(note("zsh: operation not permitted: docs/HEAD").contains("named HEAD"));
        let odd = note("rm: '.env.a\u{1b}[2J': Operation not permitted");
        assert!(odd.contains("`.env.a [2J`"), "{odd:?}");
        // From the folder the command stood in.
        let from = held.note("rm: .env: Operation not permitted", &root.join("web"));
        assert!(from.unwrap().contains("`web/.env`"));
        for line in [
            "mv: rename src to /usr/local/x: Operation not permitted",
            "touch: /etc/x: Operation not permitted",
            "mv: web: No such file or directory",
            "ls: src: Permission denied",
            "",
        ] {
            assert_eq!(note(line), "", "{line}");
        }
    }
}
