//! A server as one line, the way the owner names it (`/mcp add`, `glut mcp add`, the window's settings): its address
//! with the options after it, or the command that starts it with its variables before it, as a shell takes them.

use std::collections::BTreeMap;

use super::config::{OAuthClient, ServerConfig};

/// What stands in the line for a value nobody is to read over the owner's shoulder ([`shown`]); [`read`] puts the kept
/// one back.
pub const KEPT: &str = "••••••••";
/// The options after an address, spelled as Claude Code spells them.
const HEADER: [&str; 2] = ["--header", "-H"];
const CLIENT: &str = "--client-id";
const PORT: &str = "--callback-port";

/// The words of `line` as a shell splits them: by spaces, but for quotes and a `\`; nothing is expanded. A `\` at the
/// end of a line goes on in the next one, also where a field put both in one. `None`: a quote stays open, or the line
/// goes on and nothing follows.
pub fn words(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (Some('\''), _) => word.get_or_insert_default().push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, '\\')
                if word.is_none() && chars.clone().next().is_some_and(char::is_whitespace) => {}
            (_, '\\') => match chars.next()? {
                '\n' => {}
                c => word.get_or_insert_default().push(c),
            },
            (None, _) if c.is_whitespace() => words.extend(word.take()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    quote.is_none().then_some(words)
}

/// The server `words` name; `None`: they name neither an address nor a command. `kept` is the server as it stands
/// where one is changed: what [`shown`] left unsaid is taken from it.
pub fn read(words: &[String], kept: Option<&ServerConfig>) -> Option<ServerConfig> {
    if let Some((_, words)) = copied(words) {
        return read(&words, kept);
    }
    if for_another(words) {
        return None;
    }
    let words = typed(words);
    if let Some(command) = words.strip_prefix(&["--".to_owned()]) {
        return started(command, kept);
    }
    let first = words.first()?;
    let letters = |scheme: &str| scheme.chars().all(|c| c.is_ascii_alphanumeric());
    if let Some((scheme, rest)) = first
        .split_once("://")
        .filter(|(scheme, _)| letters(scheme))
    {
        let scheme = scheme.to_ascii_lowercase();
        let web = matches!(scheme.as_str(), "http" | "https") && !rest.is_empty();
        return web
            .then(|| address(format!("{scheme}://{rest}"), &words[1..], kept))
            .flatten();
    }
    // A host alone, copied without its scheme.
    if words.len() == 1
        && let Some(scheme) = scheme_of(first)
    {
        return address(format!("{scheme}://{first}"), &[], kept);
    }
    started(words, kept)
}

/// The options that say what Glut's own line says without them, each with a value.
const UNSAID: [&str; 4] = ["--transport", "-t", "--scope", "-s"];
const VARIABLE: [&str; 2] = ["--env", "-e"];
/// Codex names an address by an option, and the variable its token stands in by another.
const ADDRESS: &str = "--url";
const BEARER: &str = "--bearer-token-env-var";

/// The programs whose line for a new server is read here: they share Claude Code's shape.
const ALIKE: [&str; 4] = ["claude", "codex", "gemini", "glut"];
/// What stands before a line copied together with the shell's prompt.
const PROMPTS: [&str; 4] = ["$", "%", "❯", ">"];

/// `words` without the prompt copied along.
fn typed(words: &[String]) -> &[String] {
    match words.split_first() {
        Some((first, rest)) if PROMPTS.contains(&first.as_str()) => rest,
        _ => words,
    }
}

/// Whether `words` are a line that adds a server to another program (`claude mcp add-json …`): one that [`copied`]
/// does not read is no server's command.
pub fn for_another(words: &[String]) -> bool {
    let adds = |word: &str| word == "add" || word.starts_with("add-");
    matches!(typed(words), [_, mcp, add, ..] if mcp == "mcp" && adds(add))
}

/// The line a server's own pages give for Claude Code or a program like it (`claude mcp add notion --transport http
/// https://…`), copied from there: the name it gives the server, and its words as [`read`] takes them. `None`: it is
/// no such line, or says what Glut cannot take over.
pub fn copied(words: &[String]) -> Option<(String, Vec<String>)> {
    let [program, mcp, add, rest @ ..] = typed(words) else {
        return None;
    };
    if !ALIKE.contains(&program.as_str()) || mcp != "mcp" {
        return None;
    }
    match add.as_str() {
        "add" => added(rest),
        "add-json" => added_as_json(rest),
        _ => None,
    }
}

fn added(words: &[String]) -> Option<(String, Vec<String>)> {
    let mut words = words.iter().peekable();
    let (mut name, mut before, mut target, mut after) = (None, Vec::new(), None, Vec::new());
    while let Some(word) = words.next() {
        // `--transport=http` as well as `--transport http`.
        let (option, inline) = match word.split_once('=') {
            Some((option, value)) if option.starts_with("--") => (option, Some(value.to_owned())),
            _ => (word.as_str(), None),
        };
        let mut value = || inline.clone().or_else(|| words.next().cloned());
        if option == "--" {
            target = Some(words.next().filter(|_| target.is_none())?.clone());
            after.extend(words.by_ref().cloned());
        } else if UNSAID.contains(&option) {
            value()?;
        } else if VARIABLE.contains(&option) {
            before.push(value().filter(|value| variable(value).is_some())?);
            // It takes every one that follows.
            while let Some(more) = words.next_if(|word| variable(word).is_some()) {
                before.push(more.clone());
            }
        } else if HEADER.contains(&option) || option == CLIENT || option == PORT {
            after.extend([option.to_owned(), value()?]);
        } else if option == BEARER {
            let header = format!("Authorization: Bearer ${{{}}}", value()?);
            after.extend([HEADER[0].to_owned(), header]);
        } else if option == ADDRESS {
            target = Some(value().filter(|_| target.is_none())?);
        } else if name.is_none() {
            name = Some(word.clone()).filter(|name| !name.starts_with('-'));
            name.as_ref()?;
        } else if target.is_some() {
            return None;
        } else {
            target = Some(word.clone());
            if !word.contains("://") {
                // A command: what follows is its own.
                after.extend(words.by_ref().cloned());
            }
        }
    }
    before.push(target?);
    before.extend(after);
    Some((name?, before))
}

/// A server as the settings files write it, as far as Glut's own line can say it.
#[derive(serde::Deserialize)]
struct Written {
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    url: Option<String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    oauth: Option<OAuthClient>,
}

/// `<name> '{"command": …}'`.
fn added_as_json(words: &[String]) -> Option<(String, Vec<String>)> {
    let mut plain = Vec::new();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        let option = word
            .split_once('=')
            .map_or(word.as_str(), |(option, _)| option);
        if !word.starts_with('-') {
            plain.push(word);
        } else if !UNSAID.contains(&option) {
            return None;
        } else if option == word {
            words.next()?;
        }
    }
    let [name, json] = plain[..] else {
        return None;
    };
    let written: Written = serde_json::from_str(json).ok()?;
    let mut line = Vec::new();
    match (written.command, written.url) {
        (Some(command), None) => {
            // Said to be a command, whatever it looks like.
            line.push("--".to_owned());
            for (name, value) in written.env {
                line.push(format!("{name}={value}"));
                variable(line.last()?)?;
            }
            line.push(command);
            line.extend(written.args);
        }
        (None, Some(url)) => {
            line.push(url);
            for (name, value) in written.headers {
                line.extend([HEADER[0].to_owned(), format!("{name}: {value}")]);
            }
            if let Some(client) = written.oauth {
                line.extend([CLIENT.to_owned(), client.client_id]);
                let port = client.callback_port.map(|port| port.to_string());
                line.extend(port.into_iter().flat_map(|port| [PORT.to_owned(), port]));
            }
        }
        _ => return None,
    }
    Some((name.clone(), line))
}

/// What a shell does with a line beyond starting one program: Glut starts the program itself, without one.
const SHELL: [&str; 4] = ["&&", "||", "|", ";"];

/// The endings of files a program is started from: such a name alone is a command, though it reads as a host.
const PROGRAMS: [&str; 12] = [
    "py", "js", "mjs", "cjs", "ts", "sh", "bash", "rb", "pl", "php", "jar", "exe",
];

/// How to reach `word` where it reads as a host, with or without a path: `mcp.example.com/mcp`, `localhost:3000/mcp`.
fn scheme_of(word: &str) -> Option<&'static str> {
    let (host, path) = match word.split_once('/') {
        Some((host, path)) => (host, Some(path)),
        None => (word, None),
    };
    let (name, port) = match host.rsplit_once(':') {
        Some((name, port)) => (name, Some(port.parse::<u16>().ok()?)),
        None => (host, None),
    };
    if name == "localhost" || name == "127.0.0.1" {
        return (port.is_some() || path.is_some()).then_some("http");
    }
    let ending = name.rsplit('.').next().unwrap_or_default();
    let file = port.is_none() && path.is_none() && PROGRAMS.contains(&ending);
    let labels = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-');
    let host = name.contains('.') && !name.starts_with('.') && name.chars().all(labels);
    (host && !file).then_some("https")
}

fn address(url: String, options: &[String], kept: Option<&ServerConfig>) -> Option<ServerConfig> {
    // A header's value belongs to its host, and to how it is reached: another one, or one without the encryption, never
    // gets it unsaid.
    let origin = |url: &str| reqwest::Url::parse(url).ok().map(|url| url.origin());
    let old = match kept {
        Some(ServerConfig::Http {
            url: old, headers, ..
        }) if *old == url || origin(old).is_some_and(|old| origin(&url) == Some(old)) => {
            Some(headers)
        }
        _ => None,
    };
    let (mut headers, mut id, mut port) = (BTreeMap::new(), None, None);
    let mut options = options.iter();
    while let Some(option) = options.next() {
        let value = options.next()?;
        if HEADER.contains(&option.as_str()) {
            let (name, value) = value.split_once(':')?;
            let value = value_of(name.trim(), value.trim(), old)?;
            headers.insert(name.trim().to_owned(), value);
        } else if option == CLIENT {
            id = Some(value.clone());
        } else if option == PORT {
            port = Some(value.parse().ok()?);
        } else {
            return None;
        }
    }
    let oauth = match id {
        Some(client_id) => Some(OAuthClient {
            client_id,
            callback_port: port,
        }),
        None if port.is_some() => return None,
        None => None,
    };
    Some(ServerConfig::Http {
        url,
        headers,
        oauth,
    })
}

fn started(words: &[String], kept: Option<&ServerConfig>) -> Option<ServerConfig> {
    let old = match kept {
        Some(ServerConfig::Stdio { env, .. }) => Some(env),
        _ => None,
    };
    let mut env = BTreeMap::new();
    let mut words = words.iter();
    let command = loop {
        let word = words.next()?;
        match variable(word) {
            Some((name, value)) => {
                env.insert(name.to_owned(), value_of(name, value, old)?);
            }
            None => break word,
        }
    };
    let for_shell = |word: &str| SHELL.contains(&word) || command == "export";
    // A `{` is a block out of a settings file, not a program.
    if command.trim().is_empty()
        || command.starts_with(['-', '{'])
        || command.ends_with(';')
        || env.values().any(|value| value.ends_with(';'))
        || words.clone().any(|word| for_shell(word))
    {
        return None;
    }
    let args = kept_args(words.map(String::as_str).collect(), kept)?;
    Some(ServerConfig::Stdio {
        command: at_home(command),
        args: args.iter().map(|word| at_home(word)).collect(),
        env,
    })
}

/// What an option's name holds whose value nobody is to read.
const SECRETS: [&str; 6] = ["key", "token", "secret", "password", "passwd", "credential"];

/// Whether `word` is an option that takes a secret: `--api-key`.
fn takes_secret(word: &str) -> bool {
    let name = word.to_ascii_lowercase();
    name.starts_with('-') && SECRETS.iter().any(|secret| name.contains(secret))
}

/// `args` as the screen shows them: the value of an option that takes a secret stands as [`KEPT`], but for one that
/// only names a variable.
fn args_shown(args: &[String]) -> Vec<String> {
    let mut after_option = false;
    let shown = args.iter().map(|word| {
        let is_value = std::mem::take(&mut after_option) && !word.starts_with('-');
        if is_value {
            return told(word);
        }
        match word.split_once('=') {
            Some((option, value)) if takes_secret(option) => format!("{option}={}", told(value)),
            _ => {
                after_option = takes_secret(word);
                word.clone()
            }
        }
    });
    shown.collect()
}

/// `value` where it may be read, else that there is one.
fn told(value: &str) -> String {
    if names_variable(value) {
        value.to_owned()
    } else {
        KEPT.to_owned()
    }
}

/// `args` with the kept values back where [`args_shown`] left them unsaid: each after the same option, the first such
/// one first. `None`: nothing is kept for one of them.
fn kept_args(args: Vec<&str>, kept: Option<&ServerConfig>) -> Option<Vec<String>> {
    let old = match kept {
        Some(ServerConfig::Stdio { args, .. }) => args.as_slice(),
        _ => &[],
    };
    // Every secret there is, by the option it is given to.
    let mut values: Vec<(&str, &str)> = Vec::new();
    let mut option = None;
    for word in old {
        match (option.take(), word.split_once('=')) {
            (Some(name), _) if !word.starts_with('-') => values.push((name, word)),
            (_, Some((name, value))) if takes_secret(name) => values.push((name, value)),
            _ if takes_secret(word) => option = Some(word.as_str()),
            _ => {}
        }
    }
    let mut back = |option: &str| {
        let at = values.iter().position(|(name, _)| *name == option)?;
        Some(values.remove(at).1.to_owned())
    };
    let mut option = "";
    let mut whole = Vec::with_capacity(args.len());
    for word in args {
        whole.push(match word.split_once('=') {
            _ if word == KEPT => back(option)?,
            Some((name, KEPT)) => format!("{name}={}", back(name)?),
            _ => word.to_owned(),
        });
        option = word;
    }
    Some(whole)
}

/// `NAME=value`, as a shell reads it before a command.
fn variable(word: &str) -> Option<(&str, &str)> {
    let (name, value) = word.split_once('=')?;
    let mut chars = name.chars();
    let begins = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    (begins && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')).then_some((name, value))
}

/// The value given for `name`, or the kept one where the line only says that there is one.
fn value_of(name: &str, value: &str, old: Option<&BTreeMap<String, String>>) -> Option<String> {
    if value == KEPT {
        return old?.get(name).cloned();
    }
    (!name.is_empty()).then(|| value.to_owned())
}

/// A leading `~/` as a shell takes it: the server is started without one.
fn at_home(word: &str) -> String {
    let home = word
        .strip_prefix("~/")
        .and_then(|rest| Some(crate::ambient::home()?.join(rest)));
    home.map_or_else(|| word.to_owned(), |path| path.display().to_string())
}

/// `config` as the line that names it, to be changed there: the values of its variables, its headers and the options
/// that take a secret stand as [`KEPT`], but for one that only names a variable (`${NAME}`, `Bearer ${NAME}`).
pub fn shown(config: &ServerConfig) -> String {
    let mut words = Vec::new();
    match config {
        ServerConfig::Stdio { command, args, env } => {
            words.extend(
                env.iter()
                    .map(|(name, kept)| format!("{name}={}", told(kept))),
            );
            words.push(command.clone());
            words.extend(args_shown(args));
        }
        ServerConfig::Http {
            url,
            headers,
            oauth,
        } => {
            words.push(url.clone());
            for (name, kept) in headers {
                words.extend([HEADER[0].to_owned(), format!("{name}: {}", told(kept))]);
            }
            if let Some(client) = oauth {
                words.extend([CLIENT.to_owned(), client.client_id.clone()]);
                let port = client.callback_port.map(|port| port.to_string());
                words.extend(port.into_iter().flat_map(|port| [PORT.to_owned(), port]));
            }
        }
    }
    let words = words.iter().map(|word| quoted(word));
    words.collect::<Vec<_>>().join(" ")
}

/// Whether `value` is a variable's name and nothing typed beside it.
fn names_variable(value: &str) -> bool {
    let value = value.strip_prefix("Bearer ").unwrap_or(value);
    let name = value
        .strip_prefix("${")
        .and_then(|rest| rest.strip_suffix('}'));
    name.is_some_and(|name| !name.contains(['$', '{', '}']))
}

/// What `config` is, in a list: its address alone, or its command line with no secret in it.
pub fn named(config: &ServerConfig) -> String {
    match config {
        ServerConfig::Http { url, .. } => url.clone(),
        ServerConfig::Stdio { command, args, .. } => {
            let args = args_shown(args);
            let words = std::iter::once(command).chain(&args);
            words.map(|word| quoted(word)).collect::<Vec<_>>().join(" ")
        }
    }
}

/// `word` so that [`words`] reads it as one.
fn quoted(word: &str) -> String {
    let plain = |c: char| !c.is_whitespace() && !matches!(c, '\'' | '"' | '\\');
    if !word.is_empty() && word.chars().all(plain) {
        return word.to_owned();
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(line: &str) -> Option<ServerConfig> {
        read(&words(line)?, None)
    }

    fn started(command: &str, args: &[&str], env: &[(&str, &str)]) -> Option<ServerConfig> {
        let owned = |(name, value): &(&str, &str)| ((*name).to_owned(), (*value).to_owned());
        Some(ServerConfig::Stdio {
            command: command.to_owned(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            env: env.iter().map(owned).collect(),
        })
    }

    #[test]
    fn a_line_splits_as_a_shell_splits_it() {
        let read = words(r#"npx  -y 'a b' "c \"d\"" e\ f '' "#).unwrap();
        assert_eq!(read, ["npx", "-y", "a b", r#"c "d""#, "e f", ""]);
        assert_eq!(words("  "), Some(Vec::new()));
        for lines in [
            "npx \\\n  -y one",
            "npx \\   -y one",
            "npx -y \\\r\n one",
            "npx -\\\ny one",
        ] {
            assert_eq!(words(lines).unwrap(), ["npx", "-y", "one"], "{lines:?}");
        }
        for open in ["npx 'a", "npx \"a", "npx \\"] {
            assert_eq!(words(open), None, "{open}");
        }
    }

    #[test]
    fn a_line_copied_for_claude_code_reads_as_glut_s_own() {
        let same = |theirs: &str, name: &str, ours: &str| {
            let words = words(theirs).unwrap();
            assert_eq!(
                copied(&words).map(|(name, _)| name).as_deref(),
                Some(name),
                "{theirs}"
            );
            let read = read(&words, None);
            assert!(read.is_some(), "{theirs}");
            assert_eq!(read, server(ours), "{theirs}");
        };
        same(
            "claude mcp add --transport http notion https://mcp.notion.com/mcp",
            "notion",
            "https://mcp.notion.com/mcp",
        );
        same(
            "claude mcp add api -t http https://one.example/mcp --header 'X-Key: a b' -s user",
            "api",
            "https://one.example/mcp --header 'X-Key: a b'",
        );
        same(
            "claude mcp add --scope user airtable --env KEY=1 -- npx -y airtable-mcp --env x",
            "airtable",
            "KEY=1 npx -y airtable-mcp --env x",
        );
        same("claude mcp add one npx -y one", "one", "npx -y one");
        same("> claude mcp add one npx -y one", "one", "npx -y one");
        same(
            "$ claude mcp add --transport=http --scope=user one https://one.example/mcp --header='X-Key: a b'",
            "one",
            "https://one.example/mcp --header 'X-Key: a b'",
        );
        same(
            "claude mcp add --env A=1 B=2 air -- npx -y air",
            "air",
            "A=1 B=2 npx -y air",
        );
        same(
            "codex mcp add docs --url https://docs.example/mcp --bearer-token-env-var DOCS_KEY",
            "docs",
            "https://docs.example/mcp --header 'Authorization: Bearer ${DOCS_KEY}'",
        );
        same(
            "codex mcp add one --env A=1 -- npx one",
            "one",
            "A=1 npx one",
        );
        same("gemini mcp add one npx -y one", "one", "npx -y one");
        same("glut mcp add one -- npx -y one", "one", "npx -y one");
        same(
            r#"claude mcp add-json -s user one '{"type":"stdio","command":"npx","args":["-y","a b"],"env":{"A":"1 2"}}'"#,
            "one",
            "A='1 2' npx -y 'a b'",
        );
        same(
            r#"claude mcp add-json one '{"type":"http","url":"https://one.example/mcp","headers":{"X-Key":"a:b"}}'"#,
            "one",
            "https://one.example/mcp --header X-Key:a:b",
        );
        // What cannot be taken over is no server of that name.
        for none in [
            "claude mcp add-json one '{\"command\": 1}'",
            "claude mcp add-json one '{}'",
            "claude mcp add-json one '{\"command\":\"x\",\"env\":{\"A-B\":\"1\"}}'",
            "claude mcp add-from-claude-desktop",
            "claude mcp add --what one npx",
            "claude mcp add one https://one.example/mcp more",
            "claude mcp add one --env nothing -- npx one",
            "other mcp add one npx one",
            "% claude mcp add one",
        ] {
            assert_eq!(server(none), None, "{none}");
        }
        assert_eq!(server("$ npx -y one"), server("npx -y one"));
        // Claude Code as a server is one.
        assert!(server("claude mcp serve").is_some());
        for none in [
            "claude",
            "claude mcp add",
            "claude mcp add one",
            "claude mcp add --what one npx",
            "claude mcp add one --",
        ] {
            assert_eq!(copied(&words(none).unwrap()), None, "{none}");
        }
        assert_eq!(copied(&words("npx claude mcp add").unwrap()), None);
    }

    #[test]
    fn a_command_comes_with_its_variables_before_it() {
        assert_eq!(
            server("TOKEN='a b' npx -y some-server X=1"),
            started("npx", &["-y", "some-server", "X=1"], &[("TOKEN", "a b")])
        );
        assert_eq!(
            server("DATABASE_URL=postgres://localhost/one npx one"),
            started(
                "npx",
                &["one"],
                &[("DATABASE_URL", "postgres://localhost/one")]
            )
        );
        assert_eq!(server("-- my-server"), started("my-server", &[], &[]));
        assert_eq!(server("my-server"), started("my-server", &[], &[]));
        assert_eq!(server("server.py"), started("server.py", &[], &[]));
        assert_eq!(
            server("run.sh --at 1"),
            started("run.sh", &["--at", "1"], &[])
        );
        for none in [
            "export TOKEN=1 && npx one",
            "TOKEN=1; npx one",
            "cd one && npx one",
            "npx one | tee log",
            "",
            "--",
            "TOKEN=1",
            "--flag",
            "''",
            r#"{"mcpServers": {"one": {"command": "npx"}}}"#,
        ] {
            assert_eq!(server(none), None, "{none}");
        }
        let home = crate::ambient::home().unwrap();
        let Some(ServerConfig::Stdio { command, args, .. }) = server("~/bin/one ~/data --at=~/x")
        else {
            panic!("a command");
        };
        assert_eq!(std::path::Path::new(&command), home.join("bin/one"));
        assert_eq!(std::path::Path::new(&args[0]), home.join("data"));
        assert_eq!(args[1], "--at=~/x");
    }

    #[test]
    fn an_address_comes_with_its_options_after_it() {
        let Some(ServerConfig::Http {
            url,
            headers,
            oauth,
        }) = server(
            "https://mcp.example.com/mcp --header 'X-Key: a:b' -H Other:c --client-id me --callback-port 7000",
        )
        else {
            panic!("an address");
        };
        assert_eq!(url, "https://mcp.example.com/mcp");
        assert_eq!(headers["X-Key"], "a:b");
        assert_eq!(headers["Other"], "c");
        let client = oauth.unwrap();
        assert_eq!(
            (client.client_id.as_str(), client.callback_port),
            ("me", Some(7000))
        );
        // Copied without its scheme, or with a loud one.
        for (line, at) in [
            ("mcp.example.com/mcp", "https://mcp.example.com/mcp"),
            ("mcp.example.sh/mcp", "https://mcp.example.sh/mcp"),
            ("mcp.example.com:8443", "https://mcp.example.com:8443"),
            ("localhost:3000/mcp", "http://localhost:3000/mcp"),
            ("127.0.0.1:3000", "http://127.0.0.1:3000"),
            ("HTTPS://x.example/Mcp", "https://x.example/Mcp"),
        ] {
            assert!(
                matches!(server(line), Some(ServerConfig::Http { url, .. }) if url == at),
                "{line}"
            );
        }
        for none in [
            "ftp://x.example",
            "https://",
            "https://x.example --header",
            "https://x.example --header nothing",
            "https://x.example --callback-port 7000",
            "https://x.example --client-id me --callback-port high",
            "https://x.example what else",
        ] {
            assert_eq!(server(none), None, "{none}");
        }
    }

    #[test]
    fn a_server_changed_shows_no_value_and_keeps_the_ones_left_alone() {
        for line in [
            "KEY=secret OTHER='${FROM_ENV}' npx -y 'a b' ''",
            "npx one --api-key secret --at x --token=secret --token=secret2 --verbose",
            "https://x.example/mcp --header 'X-Key: secret' --client-id me --callback-port 7000",
        ] {
            let kept = server(line).unwrap();
            let said = shown(&kept);
            assert!(!said.contains("secret") && said.contains(KEPT), "{said}");
            assert_eq!(
                read(&words(&said).unwrap(), Some(&kept)),
                Some(kept),
                "{said}"
            );
            // The dots alone are no value.
            assert_eq!(read(&words(&said).unwrap(), None), None, "{said}");
        }
        assert!(shown(&server("A=${B} x").unwrap()).contains("${B}"));
        // Nor does a list tell an option's secret; what follows a flag that takes none is no value.
        let kept = server("K=secret npx one --api-key secret --use-token --at 'a b'").unwrap();
        assert_eq!(
            named(&kept),
            format!("npx one --api-key {KEPT} --use-token --at 'a b'")
        );
        let more = shown(&kept).replace("--at", "--password •••••••• --at");
        assert_eq!(read(&words(&more).unwrap(), Some(&kept)), None);
        let beside = server("https://x.example -H 'Authorization: Bearer typed ${B}'").unwrap();
        assert!(!shown(&beside).contains("typed"));
        // Another host gets no value of the old one's.
        let kept = server("https://x.example/mcp -H 'X-Key: secret'").unwrap();
        let elsewhere = shown(&kept).replace("x.example", "y.example");
        assert_eq!(read(&words(&elsewhere).unwrap(), Some(&kept)), None);
        let kept = server("KEY=secret npx one").unwrap();
        let new = read(
            &words(&shown(&kept).replace(KEPT, "new")).unwrap(),
            Some(&kept),
        );
        assert_eq!(new, started("npx", &["one"], &[("KEY", "new")]));
        // An option taken out of the line goes.
        let kept = server("https://x.example --client-id me").unwrap();
        let without = read(&words("https://x.example").unwrap(), Some(&kept));
        assert!(matches!(
            without,
            Some(ServerConfig::Http { oauth: None, .. })
        ));
    }
}
