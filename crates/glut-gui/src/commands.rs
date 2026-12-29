//! The `/` commands as the window has them, of the catalogue every surface shares (`glut_app::commands`): which of them
//! it does, what the field suggests while one is written, and what is still expected after its name. What each one does
//! is the window's (`window/commands.rs`).

use glut_app::commands::{self, COMMANDS, Command, Source};
use glut_app::{models, text};
use gpui_kit::assets::IconName;
use schimmer::parts::ChatSuggestion;
use schimmer::theme::Appearance;

use crate::talk::{Does, Entry, List, Part};
use crate::texts::{fill, t};

/// The commands of the catalogue the window does; the rest the terminal alone has so far.
pub const HERE: [&str; 69] = [
    "panel",
    "meter",
    "agents",
    "plan",
    "todo",
    "clear",
    "resume",
    "search",
    "btw",
    "arena",
    "team",
    "goal",
    "projects",
    "folder",
    "compact",
    "diff",
    "rewind",
    "steps",
    "handoff",
    "export",
    "copy",
    "budget",
    "spending",
    "quit",
    "model",
    "provider",
    "login",
    "mcp",
    "plugins",
    "clean",
    "update",
    "news",
    "effort",
    "route",
    "context",
    "cache",
    "thinking",
    "vim",
    "editor",
    "memory",
    "skill",
    "init",
    "gate",
    "notify",
    "secrets",
    "keychain",
    "sandbox",
    "trust",
    "classifier",
    "rule",
    "maxsteps",
    "nudge",
    "suggest",
    "lsp",
    "ide",
    "language",
    "theme",
    "bg",
    "loop",
    "schedule",
    "show",
    "split",
    "swap",
    "close",
    "send",
    "role",
    "sessions",
    "name",
    "help",
];
/// Those that show what there is to choose from when nothing follows them, though what they take does not stand in
/// brackets: Enter on such a suggestion runs it, as on every one that needs nothing more.
const CHOOSERS: [&str; 7] = [
    "handoff", "thinking", "notify", "nudge", "suggest", "send", "cache",
];
/// What some of them take here, where that is less or else than in the terminal.
const ARGS_HERE: [(&str, &str); 10] = [
    (
        "arena",
        "[<model>, <model>: <task>|tasks [<set> [<xN>]]|results|say <text>|take <n>|judge|check [command]|\
         blind [on|off]|end]",
    ),
    ("provider", "[id | add | key [id]]"),
    ("notify", "on|asks|off|after <s>"),
    ("memory", "[name]"),
    ("bg", "[--tree] <message> [as <role>]"),
    ("show", "[name]"),
    (
        "split",
        "[off | [below] [<name>|here|tree [branch]] [as <role>]]",
    ),
    ("close", "[name]"),
    ("send", "[n|name] <text>|plan"),
    ("role", "[name|none]"),
];
/// Those whose whole description speaks of the terminal's keys and lists: `/help <name>` leaves it out.
const SAID_FOR_THE_TERMINAL: [&str; 23] = [
    "resume", "search", "gate", "memory", "notify", "provider", "theme", "panel", "meter",
    "agents", "todo", "bg", "loop", "schedule", "show", "close", "send", "role", "sessions",
    "name", "update", "btw", "arena",
];
/// The themes, as `/theme` takes them.
pub const THEMES: [(&str, Appearance); 3] = [
    ("papier", Appearance::Light),
    ("graphit", Appearance::Dark),
    ("system", Appearance::System),
];

/// What a word after a `/` is to the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Known {
    /// A command it does.
    Here,
    /// The name of one of the session's skills.
    Skill,
    /// A command only the terminal has so far.
    Elsewhere,
    Nothing,
}

/// The skills a session has: their names, and what each is for.
pub type Skills = [(String, String)];

/// The command `name` stands for: some have a second name, as in the terminal.
pub fn own(name: &str) -> &str {
    match name {
        "?" => "help",
        "exit" | "q" => "quit",
        "review" => "diff",
        "peek" => "show",
        // Whatever works here goes on in the background.
        "hide" => "clear",
        name => name,
    }
}

/// What `name` is, in a session with `skills`.
pub fn known(name: &str, skills: &Skills) -> Known {
    let of = |name: &str| {
        if HERE.contains(&name) {
            Some(Known::Here)
        } else {
            let listed = COMMANDS.iter().any(|command| command.name == name);
            listed.then_some(Known::Elsewhere)
        }
    };
    // A skill goes before a command's second name, never before a command.
    let own_name = own(name);
    let first = if own_name == name || own_name == "quit" {
        of(own_name)
    } else {
        None
    };
    first
        .or_else(|| {
            let skill = skills.iter().any(|(skill, _)| skill == name);
            skill.then_some(Known::Skill)
        })
        .or_else(|| of(own_name))
        .unwrap_or(Known::Nothing)
}

/// Whether the command `name` has to wait until the work under way is done: it needs the conversation, or the model
/// that reads it.
pub fn waits(name: &str, rest: &str) -> bool {
    match own(name) {
        "compact" | "handoff" | "init" => true,
        "skill" | "model" | "provider" | "effort" | "context" => !rest.is_empty(),
        name => !HERE.contains(&name),
    }
}

/// Whether `words` only show the models, the providers or the thinking levels to pick from: what was written after them
/// is meant for the one picked.
pub fn picks_model(words: &str) -> bool {
    glut_app::said::typed(words).is_some_and(|(name, rest)| {
        matches!(own(name), "model" | "provider" | "effort") && rest.is_empty()
    })
}

/// The window's commands in the catalogue's order.
fn here() -> impl Iterator<Item = &'static Command> {
    COMMANDS
        .iter()
        .filter(|command| HERE.contains(&command.name))
}

/// What `command` does in a few words, where that is another thing here than in the terminal too.
fn short(command: &Command) -> &'static str {
    match command.name {
        "bg" => t().about_bg,
        "loop" => t().about_loop,
        "schedule" => t().about_schedule,
        "show" => t().about_show,
        "split" => t().about_split,
        "swap" => t().about_swap,
        "close" => t().about_close,
        "send" => t().about_send,
        "role" => t().about_role,
        "sessions" => t().about_sessions,
        "name" => t().about_name,
        "arena" => t().about_arena,
        _ => command.short(),
    }
}

fn args(command: &Command) -> &'static str {
    ARGS_HERE
        .iter()
        .find(|(name, _)| *name == command.name)
        .map_or(command.args, |(_, args)| args)
}

/// Whether a command that takes `args` does without them: all of it stands in brackets. Alone it shows how things
/// stand, or does the usual.
fn optional(args: &str) -> bool {
    let mut open = 0_u32;
    args.chars().all(|c| {
        match c {
            '[' => open += 1,
            ']' => open = open.saturating_sub(1),
            _ => return open > 0 || c.is_whitespace(),
        }
        true
    })
}

/// What fits the `word` written after a `/` at the beginning of the field: the commands by their name first, then by
/// what they do, then the skills.
pub fn suggestions(word: &str, skills: &Skills) -> Vec<ChatSuggestion> {
    let named = |name: &str| name.to_lowercase().starts_with(&word.to_lowercase());
    let commands = commands::fitting(word)
        .into_iter()
        .filter(|command| HERE.contains(&command.name))
        .map(|command| {
            let suggestion =
                ChatSuggestion::new(format!("/{}", command.name)).detail(short(command));
            // Nothing written yet, all of them stand there, by topic.
            let suggestion = if word.is_empty() {
                suggestion.group(command.topic.label())
            } else {
                suggestion
            };
            // One found by what it does is only put in: the owner may have meant another.
            let whole = optional(args(command)) || CHOOSERS.contains(&command.name);
            // Nor does Enter on a bare `/` begin a new session, the first of them.
            if whole && !word.is_empty() && named(command.name) {
                suggestion.runs()
            } else {
                suggestion
            }
        });
    let skills = skills
        .iter()
        .filter(|(name, _)| {
            named(name) && !COMMANDS.iter().any(|command| command.name == name.as_str())
        })
        .map(|(name, about)| {
            ChatSuggestion::new(format!("/{name}"))
                .detail(one_line(about))
                .group(t().commands_skills)
                .icon(IconName::BookOpen)
        });
    commands.chain(skills).collect()
}

/// The files that fit the `word` written after an `@`, best first: those whose name begins with it, whose name holds
/// it, whose path does.
pub fn files(word: &str, files: &[String]) -> Vec<String> {
    /// As many as anyone reads through.
    const MOST: usize = 50;
    let word = word.to_lowercase();
    let mut fits: Vec<(u8, usize, &String)> = files
        .iter()
        // A name that hides what it is, or that a screen would act on, is left out.
        .filter(|path| text::clean(path) == **path)
        .filter_map(|path| {
            let lowered = path.to_lowercase();
            let name = lowered.rsplit('/').next().unwrap_or(&lowered);
            let rank = if name.starts_with(&word) {
                0
            } else if name.contains(&word) {
                1
            } else if lowered.contains(&word) {
                2
            } else {
                return None;
            };
            Some((rank, path.matches('/').count(), path))
        })
        .collect();
    fits.sort_by(|a, b| (a.0, a.1, a.2).cmp(&(b.0, b.1, b.2)));
    fits.into_iter()
        .take(MOST)
        .map(|(_, _, path)| path.clone())
        .collect()
}

/// The file at `path` as a suggestion: its name, and the folder it lies in.
pub fn file(path: &str) -> ChatSuggestion {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let suggestion = ChatSuggestion::new(name.to_owned())
        .icon(IconName::File)
        .insert(format!("@{path} "));
    if folder.is_empty() {
        suggestion
    } else {
        suggestion.detail(folder.to_owned())
    }
}

/// What the owner can name in a command, beside its own words.
#[derive(Default)]
pub struct Names<'a> {
    pub providers: &'a [String],
    pub roles: Vec<String>,
    /// How the other sessions are reached.
    pub agents: Vec<String>,
    pub plans: Vec<String>,
    pub servers: Vec<String>,
}

/// What the words of a command still expect, faint after the cursor.
pub fn hint(words: &str, skills: &Skills, known_here: &Names) -> Option<String> {
    let (name, rest) = words.strip_prefix('/')?.split_once(' ')?;
    if known(name, skills) != Known::Here {
        return None;
    }
    if let Some((_, args)) = ARGS_HERE.iter().find(|(own, _)| *own == name)
        && rest.is_empty()
    {
        return Some((*args).to_owned());
    }
    commands::ghost(words, |source| match source {
        Source::Themes => THEMES.iter().map(|(name, _)| (*name).to_owned()).collect(),
        Source::Languages => glut::lang::Lang::ALL
            .iter()
            .map(|lang| lang.code().to_owned())
            .collect(),
        Source::Efforts => levels(),
        Source::Providers => known_here.providers.to_vec(),
        Source::Roles => known_here.roles.clone(),
        Source::Agents => known_here.agents.clone(),
        Source::Plans => known_here.plans.clone(),
        Source::Skills => skills.iter().map(|(name, _)| name.clone()).collect(),
        Source::Servers => known_here.servers.clone(),
        Source::Subscriptions => Vec::new(),
    })
}

/// The thinking levels as `/effort` takes them.
pub fn levels() -> Vec<String> {
    std::iter::once(models::DEFAULT_EFFORT.to_owned())
        .chain(glut::Effort::ALL.iter().map(ToString::to_string))
        .collect()
}

/// `/help`: what the window does, by topic, and what only the terminal has; `/help <name>` one command, by any of its
/// names, or one skill.
pub fn help(about: &str, skills: &Skills) -> Option<List> {
    let entry = |command: &Command| {
        let args = args(command);
        let space = if args.is_empty() { "" } else { " " };
        Entry {
            name: format!("/{}{space}{args}", command.name),
            about: short(command).to_owned(),
            now: false,
            does: Does::Writes(format!("/{} ", command.name)),
        }
    };
    let about = about.trim_start_matches('/');
    if !about.is_empty() {
        let kind = known(about, skills);
        if kind == Known::Skill {
            let mut part = skills_part(skills)?;
            let name = format!("/{}", text::clean(about));
            part.entries.retain(|entry| entry.name == name);
            return Some(List {
                title: t().commands_title.to_owned(),
                parts: vec![part],
                foot: None,
            });
        }
        let command = COMMANDS.iter().find(|command| command.name == own(about))?;
        if kind == Known::Elsewhere {
            let there = fill(t().command_elsewhere, &[("name", &command.name)]);
            return Some(List {
                title: t().commands_title.to_owned(),
                parts: Vec::new(),
                foot: Some(format!("{there}\n\n{}", command.what())),
            });
        }
        return Some(List {
            title: t().commands_title.to_owned(),
            parts: vec![Part {
                name: command.topic.label().to_owned(),
                entries: vec![entry(command)],
            }],
            foot: (!SAID_FOR_THE_TERMINAL.contains(&command.name))
                .then(|| command.what().to_owned()),
        });
    }
    let mut parts: Vec<Part> = Vec::new();
    for command in here() {
        let topic = command.topic.label();
        match parts.last_mut().filter(|part| part.name == topic) {
            Some(part) => part.entries.push(entry(command)),
            None => parts.push(Part {
                name: topic.to_owned(),
                entries: vec![entry(command)],
            }),
        }
    }
    parts.extend(skills_part(skills));
    let elsewhere: Vec<&str> = COMMANDS
        .iter()
        .filter(|command| known(command.name, &[]) == Known::Elsewhere)
        .map(|command| command.name)
        .collect();
    Some(List {
        title: t().commands_title.to_owned(),
        parts,
        foot: Some(fill(
            t().commands_elsewhere,
            &[("names", &elsewhere.join(", "))],
        )),
    })
}

/// The session's skills, each written into the field for what it is to do; `None` without any.
pub fn skills_part(skills: &Skills) -> Option<Part> {
    (!skills.is_empty()).then(|| Part {
        name: t().commands_skills.to_owned(),
        entries: skills
            .iter()
            .map(|(name, about)| Entry {
                name: format!("/{}", text::clean(name)),
                about: one_line(about),
                now: false,
                does: Does::Writes(format!("/skill {name} ")),
            })
            .collect(),
    })
}

/// A skill's word about itself, on one line.
fn one_line(about: &str) -> String {
    text::clean(about).replace('\n', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skills() -> Vec<(String, String)> {
        vec![("review".into(), "goes over\nthe change".into())]
    }

    #[test]
    fn every_name_here_is_one_of_the_catalogues_and_the_others_are_the_terminals() {
        for name in HERE {
            assert!(
                COMMANDS.iter().any(|command| command.name == name),
                "/{name}"
            );
            assert_eq!(known(name, &[]), Known::Here);
        }
        assert_eq!(known("footer", &[]), Known::Elsewhere);
        assert_eq!(known("usr", &skills()), Known::Nothing);
        for name in CHOOSERS
            .iter()
            .chain(ARGS_HERE.iter().map(|(name, _)| name))
        {
            assert!(HERE.contains(name), "/{name}");
        }
    }

    #[test]
    fn enter_runs_what_needs_nothing_more_and_only_puts_in_the_rest() {
        for args in [
            "",
            "[name]",
            "[id | add | key [id]]",
            "[md|html] [full] [path]",
        ] {
            assert!(optional(args), "{args}");
        }
        for args in [
            "[--tree] <message> [as <role>]",
            "[n|name] <text>",
            "on|off",
        ] {
            assert!(!optional(args), "{args}");
        }
        let puts_in: Vec<&str> = COMMANDS
            .iter()
            .filter(|command| HERE.contains(&command.name))
            .filter(|command| !optional(args(command)) && !CHOOSERS.contains(&command.name))
            .map(|command| command.name)
            .collect();
        assert_eq!(puts_in, ["search", "btw", "bg", "loop"], "these want words");
        for name in CHOOSERS {
            let command = COMMANDS.iter().find(|command| command.name == name);
            assert!(
                !command.is_some_and(|command| optional(args(command))),
                "/{name}"
            );
        }
    }

    #[test]
    fn a_skill_is_a_command_of_its_own_unless_a_command_has_its_name() {
        assert_eq!(known("review", &skills()), Known::Skill);
        assert_eq!(known("review", &[]), Known::Here, "/diff's other name");
        let taken = [("compact".to_owned(), String::new())];
        assert_eq!(known("compact", &taken), Known::Here);
        let own = [("deploy".to_owned(), String::new())];
        assert_eq!(known("deploy", &own), Known::Skill);
        assert_eq!(suggestions("dep", &own).len(), 1);
        assert!(waits("deploy", ""), "a skill starts a turn");
    }

    #[test]
    fn what_changes_the_conversation_or_its_model_waits_for_the_work_under_way() {
        assert!(waits("compact", "") && waits("model", "a/b") && waits("context", "100k"));
        assert!(!waits("model", "") && !waits("context", "") && !waits("theme", "system"));
        assert!(
            !waits("clear", ""),
            "the window asks before it leaves a turn"
        );
        assert!(!waits("?", "") && !waits("q", ""), "nor by another name");
    }

    #[test]
    fn files_are_found_by_their_name_before_their_folder_and_never_one_that_hides_its_name() {
        let found = [
            "docs/talk/readme.md",
            "src/talk.rs",
            "src/small_talk.rs",
            "src/evil\u{202e}talk.rs",
        ]
        .map(str::to_owned);
        assert_eq!(
            files("talk", &found),
            ["src/talk.rs", "src/small_talk.rs", "docs/talk/readme.md"]
        );
        assert!(files("nothing", &found).is_empty());
    }

    #[test]
    fn a_command_says_what_it_still_expects_as_the_window_takes_it() {
        let providers = ["ollama".to_owned()];
        let names = Names {
            providers: &providers,
            ..Names::default()
        };
        let hint = |words: &str| super::hint(words, &skills(), &names);
        assert_eq!(hint("/provider ").as_deref(), Some("[id | add | key [id]]"));
        assert_eq!(hint("/provider ol").as_deref(), Some("lama"));
        assert_eq!(hint("/theme gr").as_deref(), Some("aphit"));
        assert_eq!(hint("/footer "), None);
        assert_eq!(hint("a message"), None);
    }

    #[test]
    fn help_names_every_command_once_here_or_in_the_terminal() {
        let list = help("", &[]).expect("the list");
        let entries: usize = list.parts.iter().map(|part| part.entries.len()).sum();
        assert_eq!(entries, HERE.len());
        let foot = list.foot.expect("the terminal's");
        assert!(foot.contains("footer") && !foot.contains("model") && !foot.contains("exit"));
        assert!(help("/model", &[]).is_some_and(|list| list.parts.len() == 1));
        let footer = help("footer", &[]).expect("the terminal has it");
        assert!(footer.parts.is_empty() && footer.foot.is_some());
        assert!(help("nothing-such", &[]).is_none());
    }
}
