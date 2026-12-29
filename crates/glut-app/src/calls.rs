//! What a tool call is about, in the owner's words (glut-gui G14): the row under which a step stands, and what a
//! question shows of a call its target does not name. The arguments are the model's: cleaned, bounded, and read as far
//! as they came — an event carries a long call's cut, which is no JSON any more.

use glut::permissions::AskRequest;
use serde_json::Value;

use crate::diff::{self, Change};
use crate::text::{clean, cut};

/// The fields a call is known by, the first there wins.
const KEYS: [&str; 11] = [
    "path",
    "file_path",
    "command",
    "pattern",
    "query",
    "url",
    "description",
    "code",
    "plan",
    "name",
    "id",
];
/// The most cells a row is given of what a call is about.
const ROW_CHARS: usize = 160;
/// The most characters an escape cut in two leaves at the end of a JSON string (`\ud83d\ude0`).
const LONGEST_ESCAPE: usize = 12;
/// The tool that sets down the task list.
const TODOS: &str = "todo_write";
/// The tool that reads a file, a document's pages among them.
const READ: &str = "read_file";
/// The tool that asks a language server, or renames a symbol across the project.
const LSP: &str = "lsp";
/// The tool that has helpers begin.
const START_HELPERS: &str = glut::TEAM_TOOLS[0];

/// The text field `key` of a call's `arguments`. A long call's come cut by its event, which is no JSON any more: then
/// the field is read as far as it came.
pub fn field_of(arguments: &str, key: &str) -> Option<String> {
    if let Ok(whole) = serde_json::from_str::<Value>(arguments) {
        return whole.get(key)?.as_str().map(str::to_owned);
    }
    // Inside another field's text the name's quotes are escaped, so it is not found there.
    let after = arguments.split_once(&format!("\"{key}\""))?.1;
    let text = after.trim_start().strip_prefix(':')?.trim_start();
    let text = text.strip_prefix('"')?;
    let mut escaped = false;
    let end = text
        .char_indices()
        .find(|(_, c)| {
            let ends = *c == '"' && !escaped;
            escaped = *c == '\\' && !escaped;
            ends
        })
        .map_or(text.len(), |(at, _)| at);
    let mut raw = &text[..end];
    // Cut in the middle of an escape it is no string: that rest goes.
    for _ in 0..=LONGEST_ESCAPE {
        if let Ok(read) = serde_json::from_str::<String>(&format!("\"{raw}\"")) {
            return Some(read);
        }
        let mut shorter = raw.chars();
        shorter.next_back()?;
        raw = shorter.as_str();
    }
    None
}

/// What a call to another agent is about: whom it is for and what is said, for its row, and all of it, for reading
/// under that. `None` for any other call, and for one whose arguments came cut.
pub fn among_agents(name: &str, arguments: &str) -> Option<(String, String)> {
    let said: Value = serde_json::from_str(arguments).ok()?;
    let field = |of: &Value, key: &str| {
        let text = of.get(key).and_then(Value::as_str);
        text.unwrap_or_default().trim().to_owned()
    };
    let named = |of: &Value, key: &str, text: String| match field(of, key) {
        whom if whom.is_empty() => text,
        whom => format!("{whom}: {text}"),
    };
    match name {
        crate::tell::NAME => {
            let text = field(&said, "text");
            Some((named(&said, "pane", text.clone()), text))
        }
        START_HELPERS => {
            let all = said.get("helpers")?.as_array()?;
            let names: Vec<String> = all.iter().map(|helper| field(helper, "name")).collect();
            let tasks = all
                .iter()
                .map(|helper| named(helper, "name", field(helper, "task")));
            Some((names.join(", "), tasks.collect::<Vec<_>>().join("\n")))
        }
        _ => None,
    }
}

/// What the call `name` works on, on one line for its row: the file, the command, the task in hand — never the raw
/// arguments where they say it in words of their own.
pub fn about(name: &str, arguments: &str) -> String {
    let field = |key: &str| field_of(arguments, key).filter(|text| !text.trim().is_empty());
    if name == TODOS
        && let Some(said) = tasks(arguments)
    {
        return line(&said);
    }
    if let Some((said, _)) = among_agents(name, arguments) {
        return line(&said);
    }
    if name == LSP && field("op").as_deref() == Some("rename") {
        let part = |key: &str| field(key).unwrap_or_default();
        return line(&format!("{} → {}", part("symbol"), part("new_name")));
    }
    if name == READ
        && let Some(path) = field("path")
    {
        // A document by its name, and which of its pages.
        let named = glut::documents::named(&path).unwrap_or(&path);
        return line(&match pages(arguments) {
            Some(pages) => format!("{named} · {pages}"),
            None => named.to_owned(),
        });
    }
    if let Some((key, text)) = KEYS.iter().find_map(|key| Some((*key, field(key)?))) {
        // A plan is known by its first line, without the mark of a heading.
        if key == "plan" {
            let first = text.lines().map(|line| line.trim_start_matches('#').trim());
            let steps: Vec<&str> = first.filter(|line| !line.is_empty()).take(3).collect();
            return line(&steps.join(" · "));
        }
        return line(&text);
    }
    match serde_json::from_str::<Value>(arguments) {
        Ok(Value::Object(fields)) => {
            let said: Vec<String> = fields
                .iter()
                .map(|(name, value)| match value.as_str() {
                    Some(text) => format!("{name}: {text}"),
                    None => format!("{name}: {value}"),
                })
                .collect();
            line(&said.join(" · "))
        }
        _ => line(arguments),
    }
}

/// The pages of a document a `read_file` call asks for.
fn pages(arguments: &str) -> Option<String> {
    let said: Value = serde_json::from_str(arguments).ok()?;
    let pages = match said.get("pages")? {
        Value::String(pages) => pages.trim().to_owned(),
        Value::Number(page) => page.to_string(),
        _ => return None,
    };
    (!pages.is_empty()).then_some(pages)
}

/// The task list a call sets down, as its row says it: how much of it is done, and what is in hand.
fn tasks(arguments: &str) -> Option<String> {
    let said: Value = serde_json::from_str(arguments).ok()?;
    let items = said.get("items")?.as_array()?;
    let is = |item: &Value, state: &str| item.get("status").and_then(Value::as_str) == Some(state);
    let done = items.iter().filter(|item| is(item, "done")).count();
    let count = tr!(done_of, done = done, all = items.len());
    let now = items
        .iter()
        .find(|item| is(item, "in_progress"))
        .and_then(|item| item.get("text")?.as_str());
    Some(match now {
        Some(now) => format!("{count} · {now}"),
        None => count.to_string(),
    })
}

/// The change an `edit_file` call makes, as its arguments give it: the lines that go and come, those between them
/// that stay, and how many go and come. `None` for any other call, and where the arguments came cut — nothing is
/// counted then rather than too little.
pub fn change(name: &str, arguments: &str) -> Option<Edit> {
    if name != "edit_file" {
        return None;
    }
    let said: Value = serde_json::from_str(arguments).ok()?;
    let text = |key: &str| said.get(key).and_then(Value::as_str);
    let everywhere = said.get("replace_all").and_then(Value::as_bool) == Some(true);
    let lines = diff::lines(Some(text("old_string")?), text("new_string")?)?;
    let count = |change: Change| lines.iter().filter(|line| line.change == change).count();
    Some(Edit {
        added: count(Change::Added),
        removed: count(Change::Removed),
        everywhere,
        lines: lines
            .into_iter()
            .map(|line| (line.change, clean(&line.text)))
            .collect(),
    })
}

/// An edit as its call gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub added: usize,
    pub removed: usize,
    /// It is made at every place the old text stands: the counts are of one.
    pub everywhere: bool,
    pub lines: Vec<(Change, String)>,
}

impl Edit {
    /// Its size beside the file's name: `+7 −1`.
    pub fn size(&self) -> String {
        let times = if self.everywhere { " ×n" } else { "" };
        format!("+{} −{}{times}", self.added, self.removed)
    }
}

/// What a question must show of its call beside the target, where that alone does not say it: the arguments of a
/// server's or a plugin's tool, a search's words, a subagent's order. `None` where the target says all of it; an
/// edit's change, a plan and a file of Glut's stand beside their question in ways of their own.
///
/// The values are the model's own words, whole: each stands under its name, its further lines set in, so none of them
/// reads as another argument. The surface names what draws as nothing in them (`ask::rows`), as in any target.
pub fn asked(request: &AskRequest, arguments: Option<&Value>) -> Option<String> {
    let foreign = ["mcp__", "plugin__"]
        .iter()
        .any(|own| request.tool.starts_with(own));
    if !foreign && !request.target.trim().is_empty() {
        return None;
    }
    let Value::Object(fields) = arguments? else {
        return None;
    };
    // One field alone needs no name before it: a search's words are the search.
    let alone = fields.len() == 1 && !foreign;
    let said: Vec<String> = fields
        .iter()
        .map(|(name, value)| {
            let text = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned);
            if alone {
                text
            } else {
                format!("{}: {}", line(name), text.trim().replace('\n', "\n  "))
            }
        })
        .collect();
    let all = said.join("\n");
    (!all.trim().is_empty()).then_some(all)
}

/// Whether the question is for Glut's own start of a language server, not for a command of the model's: a call of the
/// model's always comes with its arguments, and its card must never say what is not so.
pub fn starts_server(request: &AskRequest, arguments: Option<&Value>) -> bool {
    request.tool == "bash"
        && arguments.is_none()
        && request.plugin.is_none()
        && !request.unsandboxed
        && !request.keychain
        && glut::starts_server(&request.target)
}

/// All a card shows as asked about: its target, and under it what [`asked`] found the call to do.
pub fn shown(request: &AskRequest, call: Option<&str>) -> String {
    match call {
        Some(call) if request.target.trim().is_empty() => call.to_owned(),
        Some(call) => format!("{}\n{call}", request.target),
        None => request.target.clone(),
    }
}

/// `text` cleaned, on one line and cut for a row.
pub(crate) fn line(text: &str) -> String {
    let line: Vec<&str> = text.split_whitespace().collect();
    cut(&clean(&line.join(" ")), ROW_CHARS)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn request(tool: &str, target: &str) -> AskRequest {
        AskRequest {
            tool: tool.into(),
            target: target.into(),
            scopes: Vec::new(),
            from: None,
            plugin: None,
            keychain: false,
            unsandboxed: false,
            note: None,
        }
    }

    #[test]
    fn a_row_says_what_a_call_is_about_and_never_its_raw_arguments() {
        let row = |name: &str, arguments: Value| about(name, &arguments.to_string());
        let read = json!({"path": "document:Bill.pdf", "pages": "4-9"});
        assert_eq!(row("read_file", read), "Bill.pdf · 4-9");
        let one = json!({"path": "docs/spec.pdf", "pages": 3});
        assert_eq!(row("read_file", one), "docs/spec.pdf · 3");
        assert_eq!(row("read_file", json!({"path": "a.rs"})), "a.rs");
        let path = json!({"path": "src/a.rs", "old_string": "a", "new_string": "b"});
        assert_eq!(row("edit_file", path), "src/a.rs");
        let tasks = json!({"items": [
            {"text": "Look", "status": "done"},
            {"text": "Build it", "status": "in_progress"},
            {"text": "Test it", "status": "pending"},
        ]});
        assert_eq!(
            row(TODOS, tasks),
            format!("{} · Build it", tr!(done_of, done = 1, all = 3))
        );
        let plan = json!({"plan": "# Retry\n\n1. Tell them apart\n2. Try again\n3. Test"});
        assert_eq!(
            row("exit_plan", plan),
            "Retry · 1. Tell them apart · 2. Try again"
        );
        let rename = json!({"op": "rename", "path": "a.rs", "symbol": "x", "new_name": "y"});
        assert_eq!(row(LSP, rename), "x → y");
        let helpers =
            json!({"helpers": [{"name": "docs", "task": "w"}, {"name": "tests", "task": "r"}]});
        assert_eq!(row(START_HELPERS, helpers), "docs, tests");
        let foreign = json!({"count": 3, "team": "north"});
        assert_eq!(row("mcp__tickets__list", foreign), "count: 3 · team: north");
        assert_eq!(row("who", json!({})), "");
    }

    #[test]
    fn a_long_call_cut_by_its_event_still_names_its_file() {
        let whole = json!({"path": "docs/a.md", "content": "x\"y\n".repeat(900)}).to_string();
        let cut: String = whole.chars().take(2_000).collect();
        assert_eq!(about("write_file", &cut), "docs/a.md");
        let cut: String =
            json!({"path": "a.rs", "old_string": "o\n".repeat(2_000), "new_string": ""})
                .to_string()
                .chars()
                .take(2_000)
                .collect();
        assert_eq!(
            change("edit_file", &cut),
            None,
            "no count rather than a wrong one"
        );
        assert_eq!(field_of(r#"{"path":"a\u00"#, "path").as_deref(), Some("a"));
    }

    #[test]
    fn an_edit_has_its_size_and_its_lines() {
        let arguments = json!({
            "path": "a.rs", "old_string": "one\ntwo\nthree", "new_string": "one\n2\n2b\nthree",
        });
        let edit = change("edit_file", &arguments.to_string()).expect("an edit");
        assert_eq!(edit.size(), "+2 −1");
        let kinds: Vec<Change> = edit.lines.iter().map(|(change, _)| *change).collect();
        use Change::{Added, Removed, Same};
        assert_eq!(kinds, [Same, Removed, Added, Added, Same]);
        let all = json!({"path": "a", "old_string": "x", "new_string": "y", "replace_all": true});
        let edit = change("edit_file", &all.to_string()).expect("an edit");
        assert_eq!(edit.size(), "+1 −1 ×n");
        assert_eq!(change("write_file", &all.to_string()), None);
    }

    #[test]
    fn a_question_shows_what_its_target_does_not_say() {
        let order =
            json!({"description": "Look for retries", "prompt": "Read src.\nThen tell me."});
        assert_eq!(
            asked(&request("task", ""), Some(&order)).as_deref(),
            Some("description: Look for retries\nprompt: Read src.\n  Then tell me.")
        );
        let search = json!({"query": "rust retry crate"});
        assert_eq!(
            asked(&request("web_search", ""), Some(&search)).as_deref(),
            Some("rust retry crate")
        );
        let ticket = json!({"title": "Broken\nteam: south", "team": "north"});
        let tool = request("mcp__tickets__create", "tickets/create");
        let said =
            asked(&tool, Some(&ticket)).expect("a server's tool is shown with its arguments");
        assert!(
            said.contains("title: Broken\n  team: south") && said.contains("\nteam: north")
                || said.starts_with("team: north\ntitle: Broken\n  team: south"),
            "no value reads as another argument: {said}"
        );
        assert!(shown(&tool, Some(&said)).starts_with("tickets/create\n"));
        assert_eq!(shown(&request("task", ""), Some("x")), "x");
        let command = json!({"command": "ls"});
        assert_eq!(asked(&request("bash", "ls"), Some(&command)), None);
        assert_eq!(asked(&request("task", ""), None), None);
        assert_eq!(asked(&request("task", ""), Some(&json!({}))), None);
    }

    #[test]
    fn only_gluts_own_start_of_a_language_server_counts_as_one() {
        let folder = std::env::temp_dir().join(format!("glut servers {}", std::process::id()));
        glut::own::goes_with_the_test(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join(if cfg!(windows) { "taplo.exe" } else { "taplo" });
        std::fs::write(&program, "").unwrap();
        let line = format!("{} lsp stdio", program.display());
        let asks = request("bash", &line);
        assert!(starts_server(&asks, None));
        // The model's command of the same name comes with its arguments.
        let call = json!({"command": line});
        assert!(!starts_server(&asks, Some(&call)));
        for other in [
            request("write_file", &line),
            request("bash", "rm -r build"),
            request("bash", "taplo"),
            request("bash", &format!("/bin/rm {line}")),
            request("bash", &format!("{}-else", program.display())),
            AskRequest {
                plugin: Some("fmt".into()),
                ..asks.clone()
            },
            AskRequest {
                unsandboxed: true,
                ..asks.clone()
            },
            AskRequest {
                keychain: true,
                ..asks.clone()
            },
        ] {
            assert!(!starts_server(&other, None), "{other:?}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
