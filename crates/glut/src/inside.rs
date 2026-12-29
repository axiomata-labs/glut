//! A full path into the working folder, said the way the file tools take one: relative to it.
//!
//! Many models name files by their full path, the way other harnesses ask for it. The file service refuses every full
//! path, so such a call failed and came again — a whole file written twice (`/app/server.py`, then `server.py`: seen in
//! four of six tasks on 2026-12-25). Rewritten here, before the screen, the hooks, the gate and the snapshots see it, the
//! call is exactly the one the model would have made the second time: every rule and every guard judges the relative
//! path, and nothing is reached that was not before. The conversation keeps the call as the model wrote it — a provider
//! may hold what it signed against it.

use std::borrow::Cow;
use std::path::Path;

use serde_json::Value;

use crate::documents;
use crate::model::ToolCall;
use crate::paths::{self, Real as _};
use crate::tools::files::SKILL_PREFIX;

/// The field of a tool's arguments that names a place in the working folder; `None` for a tool without one.
fn field(tool: &str) -> Option<&'static str> {
    match tool {
        "read_file" | "write_file" | "edit_file" | "list_dir" | crate::lsp::NAME => Some("path"),
        "glob" => Some("pattern"),
        "grep" => Some("include"),
        _ => None,
    }
}

/// `path` relative to `folder`, where it is a full path into it; `None` for every other. Read by its parts alone, and
/// one that steps up (`..`) is left as it is, for the guard to refuse: what it means depends on the links on its way.
/// So is one into a folder really named `~`, `skill:…` or `document:…`: made relative it would name a folder beside the
/// run, a skill's, or a document the session was given.
fn below(path: &str, folder: &Path) -> Option<String> {
    let path = path.trim_start();
    if !paths::is_full(path) || path.split('/').any(|part| part == "..") {
        return None;
    }
    let folder = paths::slashed(folder.to_str()?);
    let folder = folder.trim_end_matches('/');
    let rest = path
        .split_at_checked(folder.len())
        .filter(|(begins, rest)| {
            paths::is_same_name(begins, folder) && (rest.is_empty() || rest.starts_with('/'))
        })?
        .1
        .trim_start_matches('/');
    let named = rest.trim_start();
    let means_elsewhere = [SKILL_PREFIX, documents::PREFIX];
    if named.starts_with('~')
        || paths::is_full(named)
        || means_elsewhere
            .iter()
            .any(|prefix| named.starts_with(prefix))
    {
        return None;
    }
    Some(if rest.is_empty() { "." } else { rest }.to_owned())
}

/// `said` as the file tools take a path: with `/` between its parts, and relative to `cwd` where it is a full path into
/// it — also by the folder's real name.
pub fn path(said: &str, cwd: &Path) -> String {
    let said = paths::slashed(said).into_owned();
    let is_full = paths::is_full(said.trim_start());
    let inside = is_full.then(|| below(&said, cwd).or_else(|| below(&said, &cwd.real().ok()?)));
    inside.flatten().unwrap_or(said)
}

/// `arguments` of a call to `tool` with a full path into `cwd` made relative to it — also by the folder's real name,
/// which `pwd` tells a model where the run was started through a link. On Windows a path comes with `/` between its
/// parts from here on, however the model wrote it: the one form every rule and guard judges.
pub fn arguments<'a>(tool: &str, arguments: &'a str, cwd: &Path) -> Cow<'a, str> {
    let as_it_is = Cow::Borrowed(arguments);
    let Some(field) = field(tool) else {
        return as_it_is;
    };
    let Ok(mut parsed) = serde_json::from_str::<Value>(arguments) else {
        return as_it_is;
    };
    let Some(Value::String(said)) = parsed.get_mut(field) else {
        return as_it_is;
    };
    let meant = path(said, cwd);
    if meant == *said {
        return as_it_is;
    }
    *said = meant;
    Cow::Owned(parsed.to_string())
}

/// `call` with its [`arguments`] — how a surface that shows a kept conversation again says what ran.
pub fn call(mut call: ToolCall, cwd: &Path) -> ToolCall {
    if let Cow::Owned(inside) = arguments(&call.function.name, &call.function.arguments, cwd) {
        call.function.arguments = inside;
    }
    call
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_path_into_the_folder_becomes_relative_and_no_other_changes() {
        let cwd = Path::new("/w/app");
        for (given, meant) in [
            ("/w/app/src/a.rs", "src/a.rs"),
            ("/w/app//src/a.rs", "src/a.rs"),
            ("/w/app", "."),
            ("/w/app/", "."),
            (" /w/app/a.txt", "a.txt"),
        ] {
            assert_eq!(below(given, cwd).as_deref(), Some(meant), "{given}");
        }
        for other in [
            "src/a.rs",
            "/w/application/a.rs",
            "/w/other/a.rs",
            "/w/app/../other/a.rs",
            "/w/app/src/../a.rs",
            "~/a.rs",
            "/etc/passwd",
            "/w/app/~/Vault/a.md",
            "/w/app// ~/Vault/a.md",
            "/w/app/ /etc/passwd",
            "/w/app/skill:demo/a.md",
            "/w/app/document:a.pdf",
            "",
        ] {
            assert_eq!(below(other, cwd), None, "{other}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn on_windows_a_path_is_known_by_its_drive_and_in_any_case() {
        let cwd = Path::new(r"C:\w\App");
        let said = |given: &str| {
            let given = serde_json::json!({ "path": given }).to_string();
            let said: Value = serde_json::from_str(&arguments("read_file", &given, cwd)).unwrap();
            said["path"].as_str().unwrap().to_owned()
        };
        for (given, meant) in [
            (r"C:\w\App\src\a.rs", "src/a.rs"),
            ("c:/W/app/src/a.rs", "src/a.rs"),
            (r"C:\w\App", "."),
            (r"src\a.rs", "src/a.rs"),
            // Left for the guard to refuse.
            (r"D:\w\App\a.rs", "D:/w/App/a.rs"),
            (r"C:\w\Apple\a.rs", "C:/w/Apple/a.rs"),
            (r"\\server\share\a.rs", "//server/share/a.rs"),
            (r"C:\w\App\C:\x", "C:/w/App/C:/x"),
        ] {
            assert_eq!(said(given), meant, "{given}");
        }
    }

    #[test]
    fn only_the_field_that_names_the_place_is_touched() {
        let cwd = Path::new("/w");
        let said = |tool: &str, given: &str| arguments(tool, given, cwd).into_owned();
        assert_eq!(
            said(
                "write_file",
                r#"{"content":"see /w/b.txt","path":"/w/a.txt"}"#
            ),
            r#"{"content":"see /w/b.txt","path":"a.txt"}"#
        );
        assert_eq!(
            said("glob", r#"{"pattern":"/w/src/**/*.rs"}"#),
            r#"{"pattern":"src/**/*.rs"}"#
        );
        assert_eq!(
            said("grep", r#"{"pattern":"/w/x","include":"/w/src/*.rs"}"#),
            r#"{"pattern":"/w/x","include":"src/*.rs"}"#
        );
        for (tool, same) in [
            ("bash", r#"{"command":"cat /w/a.txt"}"#),
            ("read_file", r#"{"path":"/v/a.txt"}"#),
            ("read_file", r#"{"path": "a.txt"}"#),
            ("read_file", r#"{"path":7}"#),
            ("read_file", r#"{"path":"/w/a"#),
        ] {
            assert_eq!(said(tool, same), same);
        }
    }

    #[test]
    fn the_folders_real_name_counts_where_the_run_was_started_through_a_link() {
        let dir = crate::plugins::testing::scratch("inside-link")
            .real()
            .unwrap();
        std::fs::create_dir(dir.join("real")).unwrap();
        crate::own::link(dir.join("real"), dir.join("link")).unwrap();
        for by in ["real", "link"] {
            let given = serde_json::json!({"path": dir.join(by).join("a.txt")}).to_string();
            assert_eq!(
                arguments("read_file", &given, &dir.join("link")),
                r#"{"path":"a.txt"}"#,
                "{by}"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
