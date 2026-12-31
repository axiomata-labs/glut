//! What a command says (T64b): the commands whose answer is text, shared by the TUI and an editor's session — each
//! does what it does and hands back the line for the stream, `Err` for a fault.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::prefs::{self, Prefs};
use crate::session::{self, Engine, Parts};
use crate::store::Session;

/// A command's line for the stream, or why it failed.
pub type Said = Result<String, String>;

/// The command `text` is, where it is one: its name and what follows. A path (`/usr/bin`) is none.
pub fn typed(text: &str) -> Option<(&str, &str)> {
    let command = text.trim().strip_prefix('/')?;
    let (name, rest) = command
        .split_once(char::is_whitespace)
        .unwrap_or((command, ""));
    (!name.is_empty() && !name.contains('/')).then_some((name, rest.trim()))
}

/// What a session gives the commands whose answer is words alone ([`answer`]).
pub struct Asked<'a> {
    pub parts: &'a Parts,
    pub engine: &'a mut Engine,
    /// The owner's rules for the session (`/rule`).
    pub rules: &'a mut Vec<String>,
    /// The prompt tokens the context holds now.
    pub used: u64,
}

/// Runs command `name` on `rest` where words are all it comes to: the same in an editor's chat and in the window.
/// `None` for a command each surface does its own way. The words are the owner's: never call it with a model's.
pub fn answer(session: Asked, name: &str, rest: &str) -> Option<Said> {
    let Asked {
        parts,
        engine,
        rules,
        used,
    } = session;
    Some(match name {
        "classifier" => classifier(&parts.home, rest),
        "sandbox" => sandbox(parts, rest),
        "trust" => trust(parts, rest),
        "folder" => folder(parts, rest),
        "maxsteps" => maxsteps(parts, rest),
        "nudge" => nudge(parts, rest),
        "spending" => crate::spending::command(&parts.home, rest),
        "rule" => rule(rules, rest),
        "context" => context(parts, engine, used, rest),
        "gate" => Ok(gate(parts)),
        "memory" => memory(parts, rest),
        "keychain" => keychain(parts, rest).map(Word::text),
        "lsp" => lsp(parts, rest).map(Word::text),
        _ => return None,
    })
}

/// What a command answers, by whether it is there to be read or only says that something changed: the terminal shows
/// the latter in passing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Word {
    Read(String),
    Changed(String),
}

impl Word {
    pub fn text(self) -> String {
        match self {
            Self::Read(text) | Self::Changed(text) => text,
        }
    }
}

/// `/keychain`: whether the Keychain is open to the listed programs, `open|close` for this session, `add|remove
/// <program>` the list, kept.
pub fn keychain(parts: &Parts, rest: &str) -> Result<Word, String> {
    let keychain = parts.tools.keychain();
    let words: Vec<&str> = rest.split_whitespace().collect();
    Ok(match words.as_slice() {
        [] => {
            let programs = keychain.programs().join(", ");
            Word::Read(if !keychain.is_open() {
                tr!(keychain_shut, programs = programs).to_string()
            } else if keychain.kept_open() {
                tr!(keychain_open_kept, programs = programs).to_string()
            } else {
                tr!(keychain_open_session, programs = programs).to_string()
            })
        }
        ["open"] => {
            keychain.set_session_open(true);
            Word::Changed(tr!(keychain_opened).to_string())
        }
        ["close"] => {
            keychain.set_session_open(false);
            Word::Changed(tr!(keychain_closed).to_string())
        }
        [verb @ ("add" | "remove"), program @ ..] if !program.is_empty() => {
            let add = *verb == "add";
            let program = program.join(" ");
            let shown = glut::keychain::check_program(&program)?;
            match (keychain.change(&parts.home, &program, add)?, add) {
                (true, true) => Word::Changed(tr!(keychain_added, program = shown).to_string()),
                (true, false) => Word::Changed(tr!(keychain_removed, program = shown).to_string()),
                (false, true) => {
                    Word::Read(tr!(keychain_listed_already, program = shown).to_string())
                }
                (false, false) => Word::Read(tr!(keychain_not_listed, program = shown).to_string()),
            }
        }
        _ => Word::Read(tr!(keychain_usage).to_string()),
    })
}

/// Whether the language servers are asked after an edit: what `/lsp` kept, else the owner's settings.
pub fn lsp_on(parts: &Parts) -> bool {
    Prefs::load(&parts.home)
        .lsp
        .unwrap_or(parts.config.diagnostics)
}

/// `/lsp`: alone the servers and how each stands, `on|off` switches them, kept.
pub fn lsp(parts: &Parts, rest: &str) -> Result<Word, String> {
    if matches!(rest, "on" | "off") {
        prefs::set_lsp(&parts.home, rest == "on")?;
        return Ok(Word::Changed(if rest == "on" {
            tr!(lsp_on).to_string()
        } else {
            // Off ends the servers at once: their memory and their processes go with them.
            parts.config.servers.stop();
            tr!(lsp_off).to_string()
        }));
    }
    let switch = if lsp_on(parts) { "on" } else { "off" };
    let mut lines = vec![tr!(lsp_now, lsp = switch).to_string()];
    match parts.config.servers.status() {
        None => lines.push(tr!(lsp_busy).to_owned()),
        Some(servers) if servers.is_empty() => lines.push(tr!(lsp_none).to_owned()),
        Some(servers) => lines.extend(servers.into_iter().map(|(server, state)| {
            let state = match state {
                glut::ServerState::Ready => tr!(lsp_ready),
                glut::ServerState::Indexing => tr!(lsp_indexing),
                glut::ServerState::Off => tr!(lsp_given_up),
            };
            format!("  {server}: {state}")
        })),
    }
    Ok(Word::Read(lines.join("\n")))
}

/// The most rules `/rule` keeps for a session, and the most characters of one: a few lines the model reads at
/// every turn, not a second guide.
pub const MOST_RULES: usize = 20;
pub const MOST_RULE_CHARS: usize = 500;

/// `/classifier`: which model judges a command only the mode would ask about (T52), kept in
/// `~/.glut/classifier.json` for every session from its next turn.
pub fn classifier(home: &Path, rest: &str) -> Said {
    use glut::classifier::Choice;
    let shown = |choice: &Choice| match choice {
        Choice::Session => tr!(classifier_session).to_owned(),
        other => other.text(),
    };
    if rest.trim().is_empty() {
        return match Choice::load(home) {
            Ok(Choice::Off) => Ok(tr!(classifier_off_now).to_string()),
            Ok(choice) => Ok(tr!(classifier_now, choice = shown(&choice)).to_string()),
            Err(err) => Err(err.to_string()),
        };
    }
    let choice = Choice::parse(rest).map_err(|_| tr!(classifier_usage).to_string())?;
    choice.save(home).map_err(|err| err.to_string())?;
    Ok(match choice {
        Choice::Off => tr!(classifier_off_now).to_string(),
        choice => tr!(classifier_set, choice = shown(&choice)).to_string(),
    })
}

/// `/sandbox`: how the commands Glut runs are held — the sandbox here, whether git folders are read-only to them
/// (T59), whether none runs without a sandbox (T94), whether they open windows and which other of macOS's services they
/// reach: the owner's switches, kept in `~/.glut/sandbox.json` for every session from its next command.
pub fn sandbox(parts: &Parts, rest: &str) -> Said {
    use glut::cli::sandbox::{ServiceChange, keep, service, services_shown, windows};
    use glut::sandbox::choices::Choices;
    const HOW: &str = "/sandbox";
    let words: Vec<&str> = rest.split_whitespace().collect();
    match words.as_slice() {
        ["service", "allow", name] => {
            return service(&parts.home, HOW, ServiceChange::Allow, name);
        }
        ["service", "remove", name] => {
            return service(&parts.home, HOW, ServiceChange::Remove, name);
        }
        ["windows", "on"] => return windows(&parts.home, HOW, true),
        ["windows", "off"] => return windows(&parts.home, HOW, false),
        _ => {}
    }
    // A switch changed keeps the other as it stands; an unreadable file starts from what it holds in force.
    let mut choices = Choices::to_change(&parts.home);
    let said = match words.as_slice() {
        [] => None,
        ["git", "read-only"] => {
            choices.git_read_only = true;
            Some(tr!(sandbox_git_now_read_only))
        }
        ["git", "writable"] => {
            choices.git_read_only = false;
            Some(tr!(sandbox_git_now_writable))
        }
        ["required", "on"] => {
            choices.required = true;
            Some(tr!(sandbox_required_now_on))
        }
        ["required", "off"] => {
            choices.required = false;
            Some(tr!(sandbox_required_now_off))
        }
        _ => return Err(tr!(sandbox_usage).to_string()),
    };
    if let Some(said) = said {
        return keep(&parts.home, &choices, said);
    }
    let enabled = parts
        .config
        .sandbox
        .as_ref()
        .is_some_and(|sandbox| sandbox.enabled);
    let held = match glut::sandbox::unavailable() {
        _ if !enabled => tr!(sandbox_cmd_off).to_string(),
        Some(why) => tr!(sandbox_cmd_missing, why = why).to_string(),
        None => tr!(sandbox_cmd_on, kind = glut::sandbox::mechanism()).to_string(),
    };
    let mut text = match Choices::load(&parts.home) {
        Ok(choices) if choices.git_read_only => format!("{held}\n{}", tr!(sandbox_git_read_only)),
        Ok(_) => format!("{held}\n{}", tr!(sandbox_git_writable)),
        Err(err) => format!(
            "{held}\n{}",
            tr!(sandbox_unreadable, reason = err.to_string())
        ),
    };
    if Choices::in_force(&parts.home).required {
        text.push('\n');
        text.push_str(tr!(sandbox_required_shown));
    }
    if let Some(services) = services_shown(&parts.home, HOW).filter(|_| enabled) {
        text.push('\n');
        text.push_str(&services);
    }
    Ok(text)
}

/// `/trust`: whether the working folder's own `.glut` settings count in full — shown with what they add, trusted
/// (never the home folder or the root) or taken back, or every trusted folder listed. The owner's word alone, as
/// `glut trust`; it counts from the folder's next session, which builds its gate, skills and agents anew.
pub fn trust(parts: &Parts, rest: &str) -> Said {
    use glut::cli::trust::{Refused, may_trust, offered};
    use glut::permissions::settings::Trust;
    let folder = &parts.config.cwd;
    let mut trust = Trust::load(&parts.home).map_err(|err| err.to_string())?;
    match rest.trim() {
        "" => {
            let mut text = if trust.contains(folder) {
                tr!(trust_cmd_is).to_string()
            } else {
                tr!(trust_cmd_is_not).to_string()
            };
            let lines = offered(folder)?;
            if !lines.is_empty() && !trust.contains(folder) {
                text.push('\n');
                text.push_str(tr!(trust_cmd_adds));
                for line in lines {
                    text.push_str("\n  ");
                    text.push_str(&line);
                }
            }
            Ok(text)
        }
        "on" => {
            match may_trust(folder, &parts.home) {
                Err(Refused::Home) => return Err(tr!(trust_cmd_not_home).to_string()),
                Err(Refused::Root) => return Err(tr!(trust_cmd_not_root).to_string()),
                Err(Refused::Shared) => return Err(tr!(trust_cmd_not_shared).to_string()),
                Ok(()) => {}
            }
            trust
                .add(&parts.home, folder)
                .map_err(|err| err.to_string())?;
            Ok(tr!(trust_cmd_on).to_string())
        }
        "off" => match trust
            .remove(&parts.home, folder)
            .map_err(|err| err.to_string())?
        {
            true => Ok(tr!(trust_cmd_off).to_string()),
            false => Ok(tr!(trust_cmd_was_not).to_string()),
        },
        "list" if trust.folders().is_empty() => Ok(tr!(trust_cmd_none).to_string()),
        "list" => {
            let mut text = tr!(trust_cmd_list_head).to_string();
            for known in trust.folders() {
                text.push_str("\n  ");
                text.push_str(&known.display().to_string());
            }
            Ok(text)
        }
        _ => Err(tr!(trust_usage).to_string()),
    }
}

/// `/folder`: the folders beside the working one (T60c), the owner's word for this session alone — listed alone,
/// one added (checked: never the home folder, one holding the project or a secret) or taken away. What is added
/// counts from the next call on: the file tools, the commands' sandbox, the gate and the snapshots share it.
pub fn folder(parts: &Parts, rest: &str) -> Said {
    let folders = parts.tools.folders().clone();
    let rest = rest.trim();
    let (word, path) = rest.split_once(' ').unwrap_or((rest, ""));
    let path = path.trim();
    match word {
        "" => {
            let listed = folders.list();
            if listed.is_empty() {
                return Ok(tr!(folders_none).to_string());
            }
            let mut text = tr!(folders_heading).to_string();
            for folder in listed {
                text.push_str("\n  ");
                text.push_str(folder.shown());
            }
            Ok(text)
        }
        "add" if !path.is_empty() => add_folder(parts, path),
        "remove" if !path.is_empty() => {
            match folders.remove(path, &parts.config.cwd, &parts.home) {
                Some(folder) => Ok(tr!(folder_removed, folder = folder.shown()).to_string()),
                None => Err(tr!(folder_unknown, folder = path).to_string()),
            }
        }
        _ => Err(tr!(folder_usage).to_string()),
    }
}

/// One folder beside the working one, after the same check `/folder add` makes; one known already is no fault.
pub fn add_folder(parts: &Parts, path: &str) -> Said {
    let deny = parts
        .config
        .sandbox
        .as_ref()
        .map(|sandbox| sandbox.deny_read.clone())
        .unwrap_or_default();
    let folder =
        glut::folders::check(path, &parts.config.cwd, &parts.home, &deny).map_err(|reason| {
            tr!(folder_refused, reason = crate::reasons::told(&reason)).to_string()
        })?;
    let shown = folder.shown().to_owned();
    match parts.tools.folders().add(folder) {
        Ok(()) => Ok(tr!(folder_added, folder = shown).to_string()),
        Err(glut::folders::NotAdded::Known) => Ok(tr!(folder_known, folder = shown).to_string()),
        Err(glut::folders::NotAdded::Overlaps(other)) => {
            Err(tr!(folder_overlaps, folder = shown, other = other).to_string())
        }
    }
}

/// `/rule` (T73b): `<text>` adds a rule for this session, alone it lists them, `remove <n>` takes one back.
pub fn rule(rules: &mut Vec<String>, rest: &str) -> Said {
    if rest.is_empty() {
        if rules.is_empty() {
            return Ok(tr!(rule_none).to_string());
        }
        let listed: Vec<String> = rules
            .iter()
            .enumerate()
            .map(|(at, rule)| format!("{}. {}", at + 1, crate::text::clean(rule)))
            .collect();
        return Ok(format!("{}\n{}", tr!(rule_list), listed.join("\n")));
    }
    if rest == "remove" {
        return Err(tr!(rule_bad).to_string());
    }
    if let Some(number) = rest.strip_prefix("remove ") {
        return match number
            .trim()
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=rules.len()).contains(n))
        {
            Some(n) => {
                rules.remove(n - 1);
                Ok(tr!(rule_removed, n = n).to_string())
            }
            None => Err(tr!(rule_bad).to_string()),
        };
    }
    if rules.len() >= MOST_RULES {
        return Err(tr!(rule_full, most = MOST_RULES).to_string());
    }
    // One line a rule: a pasted heading of its own would stand as a section of the instructions.
    let rule: String = rest
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MOST_RULE_CHARS)
        .collect();
    rules.push(rule);
    Ok(tr!(rule_added, n = rules.len()).to_string())
}

/// The most steps a turn takes (T73b): what `/maxsteps` kept, else the owner's `maxTurns`, else 100.
pub fn steps_now(parts: &Parts) -> u32 {
    Prefs::load(&parts.home)
        .steps
        .filter(|steps| (1..=glut::config::MOST_TURNS).contains(steps))
        .unwrap_or(parts.config.max_turns)
}

/// `/maxsteps`: alone how many steps a turn takes, with a number that many from the next turn on, kept.
pub fn maxsteps(parts: &Parts, rest: &str) -> Said {
    if rest.is_empty() {
        return Ok(tr!(steps_now, n = steps_now(parts)).to_string());
    }
    let steps = rest
        .parse::<u32>()
        .ok()
        .filter(|steps| (1..=glut::config::MOST_TURNS).contains(steps))
        .ok_or_else(|| tr!(steps_bad, most = glut::config::MOST_TURNS).to_string())?;
    prefs::set_steps(&parts.home, steps)?;
    Ok(tr!(steps_set, n = steps).to_string())
}

/// Whether Glut asks the model once to go on (T73): what `/nudge` kept, else the owner's settings.
pub fn nudges(parts: &Parts) -> bool {
    Prefs::load(&parts.home).nudge.unwrap_or(parts.config.nudge)
}

/// `/nudge`: alone whether Glut asks the model once to go on, `on|off` switches it, kept.
pub fn nudge(parts: &Parts, rest: &str) -> Said {
    match rest {
        "on" | "off" => {
            prefs::set_nudge(&parts.home, rest == "on")?;
            Ok(if rest == "on" {
                tr!(nudge_on)
            } else {
                tr!(nudge_off)
            }
            .to_string())
        }
        _ => Ok(tr!(nudge_now, nudge = if nudges(parts) { "on" } else { "off" }).to_string()),
    }
}

/// `/context`: how full the window is, with what the guides cost; `/context <tokens>` sets it for this model and
/// keeps it.
pub fn context(parts: &Parts, engine: &mut Engine, used: u64, rest: &str) -> Said {
    if rest.is_empty() {
        let mut text = match engine.window {
            Some((window, from)) => tr!(
                context_known,
                used = used,
                window = window,
                share = used * 100 / u64::from(window.max(1)),
                from = match from {
                    session::WINDOW_SET_HERE => tr!(window_set_here),
                    session::WINDOW_FROM_LIST => tr!(window_from_list),
                    other => other,
                }
            )
            .to_string(),
            None => tr!(context_unknown, used = used, model = engine.model_name()).to_string(),
        };
        // T35: the guides ride along on every turn — what they cost, so a growing one is seen.
        if parts.guide_chars > 0 {
            text.push('\n');
            text.push_str(&tr!(guides_cost, tokens = parts.guide_chars / 4));
        }
        return Ok(text);
    }
    let tokens =
        parse_tokens(rest).ok_or_else(|| tr!(context_unknown_word, word = rest).to_string())?;
    session::keep_window(&parts.home, engine, tokens)?;
    engine.window = Some((tokens, session::WINDOW_SET_HERE));
    Ok(tr!(context_set, model = engine.model_name(), tokens = tokens).to_string())
}

/// `/export` into a file (T54): the session as it was saved after its last turn; `masking` names the hidden
/// secrets' note.
pub fn export_to_file(
    session: &Session,
    parts: &Parts,
    asked: &crate::export::Asked,
    masking: bool,
) -> Said {
    let home = &parts.home;
    let text = crate::export::render(
        &crate::export::of_session(session, asked.full, home),
        asked.format,
    );
    let path = match &asked.path {
        Some(typed) => crate::export::named_path(typed, home, &parts.config.cwd),
        None => crate::export::default_path(home, &session.cwd, asked.format, chrono::Local::now()),
    };
    crate::export::write(&path, &text, home)?;
    Ok(exported(&path, home, masking))
}

/// What an export became, said where it stays.
pub fn exported(path: &Path, home: &Path, masking: bool) -> String {
    let shown = crate::projects::shown_path(path, home);
    if masking {
        tr!(export_written_masked, path = shown).to_string()
    } else {
        tr!(export_written, path = shown).to_string()
    }
}

/// `/gate`: the mode and every rule it judges by.
fn gate(parts: &Parts) -> String {
    let Some(gate) = parts.tools.gate() else {
        return tr!(no_gate).to_string();
    };
    let (granted, settings) = gate_rules(gate);
    let mut lines = vec![
        tr!(
            gate_title,
            mode = session::mode_label(gate.mode()),
            always = if granted.is_empty() {
                tr!(gate_no_always).to_owned()
            } else {
                tr!(gate_always_given, n = granted.len()).to_string()
            }
        )
        .to_string(),
    ];
    lines.extend(granted.iter().map(|rules| {
        format!(
            "allow {} — {}",
            crate::text::clean(&rules.join(", ")),
            tr!(gate_always_detail)
        )
    }));
    lines.extend(settings.into_iter().map(|(verdict, text)| {
        format!(
            "{verdict} {} — {}",
            crate::text::clean(&text),
            tr!(gate_from_settings)
        )
    }));
    lines.join("\n")
}

/// `/memory` the facts the project's memory keeps, `/memory <name>` one of them whole.
fn memory(parts: &Parts, rest: &str) -> Said {
    let Some(dir) = &parts.memory else {
        return Ok(tr!(no_memory).to_string());
    };
    if !rest.is_empty() {
        // Only a name such a fact has: nothing outside the folder.
        let named = rest
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'));
        return named
            .then(|| crate::memory::read(&dir.join(format!("{rest}.md"))))
            .flatten()
            .map(|text| format!("{rest}:\n{}", crate::text::clean(&text)))
            .ok_or_else(|| tr!(cannot_read, name = crate::text::clean(rest)).to_string());
    }
    let facts = crate::memory::facts(dir);
    if facts.is_empty() {
        return Ok(tr!(memory_empty, folder = dir.display()).to_string());
    }
    let mut lines = vec![tr!(memory_title, folder = dir.display()).to_string()];
    lines.extend(
        facts
            .into_iter()
            .map(|(name, about)| format!("{name} — {}", crate::text::clean(&about))),
    );
    Ok(lines.join("\n"))
}

/// How a skill's prompt goes, round its name.
const SKILL_PROMPT: (&str, &str) = (
    "Run the skill ",
    ": load it with the `skill` tool first, then follow it.",
);

/// The command the owner gave, where `prompt` is what Glut made of it for the model: a conversation shows their own
/// words. `None` for a message of theirs.
pub fn as_typed(prompt: &str) -> Option<String> {
    if [INIT_NEW, INIT_MOVE, INIT_CHECK]
        .iter()
        .any(|init| prompt.starts_with(init))
    {
        return Some("/init".to_owned());
    }
    let (before, after) = SKILL_PROMPT;
    let (name, rest) = prompt.strip_prefix(before)?.split_once(after)?;
    let named = !name.is_empty() && !name.contains(char::is_whitespace);
    let text = rest.trim();
    let space = if text.is_empty() { "" } else { " " };
    named.then(|| format!("/skill {name}{space}{text}"))
}

/// What a skill's command sends the model: to load it and follow it, with the owner's words after.
pub fn skill_prompt(name: &str, text: &str) -> String {
    let text = text.trim();
    let (before, after) = SKILL_PROMPT;
    let mut prompt = format!("{before}{name}{after}");
    if !text.is_empty() {
        prompt.push_str("\n\n");
        prompt.push_str(text);
    }
    prompt
}

/// `/secrets` (T58): what is masked in this session, `on|off` whether it is, `allow <n> [always]` one shown to the
/// model again, `add <name> <regex>` and `remove <name>` a format of the owner's. With it the note the model gets
/// beside the owner's next message: it would else go on with the masked text it read before and never look again.
pub fn secrets(parts: &Parts, rest: &str) -> (Result<Word, String>, Option<String>) {
    let mut note = None;
    (change_secrets(parts, rest, &mut note), note)
}

fn change_secrets(parts: &Parts, rest: &str, note: &mut Option<String>) -> Result<Word, String> {
    let Some(masks) = &parts.config.masks else {
        return Ok(Word::Read(tr!(secrets_hosted).to_string()));
    };
    let (word, rest) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
    let rest = rest.trim();
    if word.is_empty() {
        return Ok(Word::Read(hidden_secrets(masks)));
    }
    let usage = || tr!(secrets_usage).to_string();
    let mut owner = glut::masks::Owner::load(&parts.home).map_err(|err| err.to_string())?;
    let said = match word {
        "on" | "off" => {
            let on = word == "on";
            if masks.is_on() != on {
                *note = Some(for_the_model(if on { Told::On } else { Told::Off }));
            }
            masks.set_on(on);
            owner.mask = (!on).then_some(false);
            if on {
                tr!(secrets_on)
            } else {
                tr!(secrets_off)
            }
            .to_string()
        }
        "allow" => {
            let (number, always) = rest.split_once(' ').unwrap_or((rest, ""));
            let always = match always.trim() {
                "" => false,
                "always" => true,
                _ => return Err(usage()),
            };
            let number = number.parse::<u32>().map_err(|_| usage())?;
            let print = masks
                .allow(number)
                .ok_or_else(|| tr!(secrets_no_such, n = number).to_string())?;
            *note = Some(for_the_model(Told::Allowed(number)));
            if !always {
                return Ok(Word::Changed(format!(
                    "{} · {}",
                    tr!(secrets_allowed, n = number),
                    tr!(secrets_next_read)
                )));
            }
            masks.allow_always(&print);
            if !owner.allowed.contains(&print) {
                owner.allowed.push(print);
            }
            tr!(secrets_allowed_always, n = number).to_string()
        }
        "add" => {
            let (name, regex) = rest.split_once(' ').ok_or_else(usage)?;
            let regex = regex.trim();
            let compiled = glut::masks::compile(regex)
                .map_err(|reason| tr!(secrets_bad_regex, reason = reason).to_string())?;
            owner.patterns.retain(|own| own.name != name);
            owner.patterns.push(glut::masks::OwnPattern {
                name: name.to_owned(),
                regex: regex.to_owned(),
            });
            masks.remove_format(name);
            masks.add_format(name, compiled);
            tr!(secrets_added, name = name).to_string()
        }
        "remove" if !rest.is_empty() => {
            let before = owner.patterns.len();
            owner.patterns.retain(|own| own.name != rest);
            let dropped = masks.remove_format(rest);
            if owner.patterns.len() == before && !dropped {
                return Err(tr!(secrets_no_format, name = rest).to_string());
            }
            tr!(secrets_removed, name = rest).to_string()
        }
        _ => return Err(usage()),
    };
    // The change holds for the session even when the file cannot keep it, so the model hears of it either way.
    owner.save(&parts.home).map_err(|err| err.to_string())?;
    Ok(Word::Changed(if note.is_some() {
        format!("{said} · {}", tr!(secrets_next_read))
    } else {
        said
    }))
}

/// The secrets masked in this session, by the number their placeholder has.
fn hidden_secrets(masks: &glut::masks::Masks) -> String {
    if !masks.is_on() {
        return tr!(secrets_off_now).to_string();
    }
    let hidden = masks.hidden();
    if hidden.is_empty() {
        return tr!(secrets_none).to_string();
    }
    let mut lines = vec![tr!(secrets_heading).to_string()];
    lines.extend(hidden.iter().map(|value| {
        tr!(
            secrets_row,
            n = value.number,
            kind = value.kind,
            chars = value.chars,
            seen = value.seen.join(", ")
        )
        .to_string()
    }));
    lines.join("\n")
}

/// What `/secrets` changed, as the model is told it with the owner's next message (T58).
#[derive(Debug, Clone, Copy)]
enum Told {
    On,
    Off,
    Allowed(u32),
}

/// The note to the model for `told`: in English like every word Glut adds to the conversation.
fn for_the_model(told: Told) -> String {
    match told {
        Told::On => "Glut hides secrets from you again: what tools answer from now on comes masked.".to_owned(),
        Told::Off => "Glut no longer hides secrets from you. What you read masked before stays masked in this \
                      conversation: read a file again to see its values."
            .to_owned(),
        Told::Allowed(n) => format!(
            "Secret {n} is no longer hidden from you. Where you read it before, it stays masked in this \
             conversation: read the file again to see its value."
        ),
    }
}

/// The gate's rules as `/gate` lists them: what an "always" answer granted in this session (each with its rules),
/// then the settings' own as verdict and rule — an "always" rule shown once, among the granted.
pub fn gate_rules(
    gate: &glut::permissions::Gate,
) -> (Vec<Vec<String>>, Vec<(&'static str, String)>) {
    let granted: Vec<Vec<String>> = gate
        .granted()
        .iter()
        .map(|given| given.rules.clone())
        .collect();
    let mut given: Vec<&str> = granted.iter().flatten().map(String::as_str).collect();
    let rules = gate.rules();
    let mut settings = Vec::new();
    for rule in rules.allow.iter().rev() {
        if let Some(at) = given.iter().position(|text| *text == rule.text()) {
            given.remove(at);
        } else {
            settings.push(("allow", rule.text().to_owned()));
        }
    }
    settings.reverse();
    settings.extend(rules.ask.iter().map(|rule| ("ask", rule.text().to_owned())));
    settings.extend(
        rules
            .deny
            .iter()
            .map(|rule| ("deny", rule.text().to_owned())),
    );
    (granted, settings)
}

/// One step of the session that changed files, as `/steps` lists them, the newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub run: String,
    pub turn: u32,
    /// The owner's message whose turn it was.
    pub prompt: String,
    pub commit: String,
}

/// Where `/steps` reads the session's steps: the snapshots' root, the working folder and the session's marks — what
/// [`steps`] needs, taken out so it can run off the screen's thread. `None` when the session keeps no snapshots.
pub fn steps_source(
    parts: &Parts,
    marks: &[crate::store::Mark],
) -> Option<(PathBuf, PathBuf, Vec<crate::store::Mark>)> {
    let root = parts.config.snapshots.clone()?;
    Some((root, parts.config.cwd.clone(), marks.to_vec()))
}

/// The steps of the session's turns whose snapshots are still kept and that changed a file, the newest first. Reads
/// the store and, for each run's last step, the folder as it is now: blocking work, never on the screen's thread.
pub fn steps(root: &Path, cwd: &Path, marks: &[crate::store::Mark]) -> Vec<Step> {
    let runs = glut::snapshot::runs(root, cwd);
    let mut idle: HashMap<&str, Vec<u32>> = HashMap::new();
    let mut steps = Vec::new();
    for mark in marks.iter().rev() {
        let Some(run) = &mark.run else { continue };
        let Some(record) = runs.iter().find(|record| &record.run == run) else {
            continue;
        };
        // A step whose change was refused changed no file: the list is of steps that did.
        let unchanged = idle
            .entry(run)
            .or_insert_with(|| glut::snapshot::unchanged_steps(root, cwd, run));
        steps.extend(
            record
                .steps
                .iter()
                .rev()
                .filter(|step| !unchanged.contains(&step.turn))
                .map(|step| Step {
                    run: run.clone(),
                    turn: step.turn,
                    prompt: mark.prompt.clone(),
                    commit: step.commit[..step.commit.len().min(8)].to_owned(),
                }),
        );
    }
    steps
}

/// The run the review of `scope` starts from: the latest turn that changed files, or the session's first — and its
/// prompt; `None` when no kept turn changed one.
pub fn review_run(
    parts: &Parts,
    marks: &[crate::store::Mark],
    scope: crate::session::Scope,
) -> Option<(String, String)> {
    let root = parts.config.snapshots.as_ref()?;
    let kept = glut::snapshot::runs(root, &parts.config.cwd);
    let changed = |mark: &&crate::store::Mark| {
        mark.run
            .as_ref()
            .is_some_and(|run| kept.iter().any(|record| &record.run == run))
    };
    let mark = match scope {
        crate::session::Scope::Turn => marks.iter().rev().find(changed),
        crate::session::Scope::Session => marks.iter().find(changed),
    }?;
    Some((mark.run.clone()?, mark.prompt.clone()))
}

/// How `/init`'s other prompts begin.
const INIT_MOVE: &str = "/init: move ";
const INIT_CHECK: &str = "/init: check the guide ";
/// `/init` in a folder without a guide (T35).
pub const INIT_NEW: &str = "/init: write a short AGENTS.md for this folder, the guide every coding agent reads here. \
    Look first — the build and test commands, how the code is laid out, what is easy to get wrong — reading only \
    what you need. Keep it under 4 KB: commands, a few lines of layout, the traps; nothing a reader finds in a \
    minute, nothing Glut's own conventions already say. Show the draft and ask before you write the file.";

/// `/init` moving the guide `claude` (a `CLAUDE.md`) into an `AGENTS.md` beside it (T35).
pub fn init_migrate(claude: &str) -> String {
    format!(
        "{INIT_MOVE}{claude} into an AGENTS.md beside it, so every harness reads one guide. Write AGENTS.md with its \
         text — shortened where it repeats itself or says what the code shows, under 4 KB if it can be —, then leave \
         {claude} as the single line `@AGENTS.md`, which Claude Code follows. Show both before you write them."
    )
}

/// `/init` checking the guide `name` there is (T35).
pub fn init_check(name: &str) -> String {
    format!(
        "{INIT_CHECK}{name}, which every turn carries. Is it still true (commands, layout, \
         traps)? Is anything in it that a reader finds in a minute, or that belongs in docs/ with a pointer left \
         behind? Propose a shorter version — under 4 KB if it can be, nothing important lost — and say what you would \
         drop or move. Show it and ask before you change the file."
    )
}

/// What `/init` comes to: the owner asked first whether a `CLAUDE.md` moves into `AGENTS.md`, or the turn's prompt
/// with the guide it is about.
pub enum Init {
    /// The `CLAUDE.md` (as the folder names it) the question is about.
    AskClaude(String),
    Turn(String, std::path::PathBuf),
}

/// `/init` (T35): a short guide for the folder. With only a `CLAUDE.md` the owner is asked once whether it moves into
/// `AGENTS.md` — a no is kept, and the guide checked is then `CLAUDE.md` itself; `--migrate` asks again.
pub fn init(parts: &Parts, rest: &str) -> Result<Init, String> {
    let migrate = rest.trim() == "--migrate";
    if !rest.trim().is_empty() && !migrate {
        return Err(tr!(init_usage).to_string());
    }
    // The nearest guide the session read decides: an `AGENTS.md` is checked, a `CLAUDE.md` (read only where its
    // folder has no `AGENTS.md`) is the question — none, and a new one is written in the working folder.
    let nearest = parts.guide_paths.last().cloned();
    let named = |path: &Path, name: &str| path.file_name().is_some_and(|file| file == name);
    let claude = nearest.as_ref().filter(|path| named(path, "CLAUDE.md"));
    let folder = claude
        .and_then(|path| path.parent())
        .unwrap_or(&parts.config.cwd)
        .display()
        .to_string();
    if migrate {
        prefs::set_keep_claude(&parts.home, &folder, false)?;
    }
    let kept = Prefs::load(&parts.home).keep_claude.contains(&folder);
    if let Some(claude) = claude
        && !kept
    {
        return Ok(Init::AskClaude(shown_in(parts, claude)));
    }
    Ok(match nearest {
        Some(path) => Init::Turn(init_check(&shown_in(parts, &path)), path),
        None => Init::Turn(INIT_NEW.to_owned(), parts.config.cwd.join("AGENTS.md")),
    })
}

/// The owner's answer to `/init`'s question about `claude`: moved into `AGENTS.md`, or kept (and remembered).
pub fn init_with(
    parts: &Parts,
    claude: &str,
    migrate: bool,
) -> Result<(String, std::path::PathBuf), String> {
    let claude_path = parts.config.cwd.join(claude);
    if migrate {
        return Ok((
            init_migrate(claude),
            claude_path.with_file_name("AGENTS.md"),
        ));
    }
    let folder = claude_path
        .parent()
        .map(|folder| folder.display().to_string())
        .unwrap_or_default();
    prefs::set_keep_claude(&parts.home, &folder, true)?;
    Ok((init_check(claude), claude_path))
}

/// A path as the working folder names it.
fn shown_in(parts: &Parts, path: &Path) -> String {
    path.strip_prefix(&parts.config.cwd)
        .map_or_else(|_| glut::paths::text(path), glut::paths::text)
}

/// `/route` (T90): which hosts serve the model on OpenRouter — alone the order Glut sends and why, with the owner's
/// rule and the model's pins; `prefer|avoid <hosts>`, `quant <levels>`, `strict on|off`, `off` pin the model;
/// `rule on|off`, `rule margin|uptime|speed|wait <n>` set the rule. Kept in `providers.json`; the caller sets the
/// model's routing anew after a change (`Ok((said, true))`).
pub fn route(
    home: &Path,
    provider: &str,
    endpoint: &glut::ModelEndpoint,
    rest: &str,
) -> Result<(String, bool), String> {
    use glut::providers::routing::{self, RouteError};
    let words: Vec<&str> = rest.split_whitespace().collect();
    let model = endpoint.model.as_str();
    let said = |error: RouteError| match error {
        RouteError::Usage => tr!(route_usage).to_string(),
        RouteError::Quant => format!(
            "{} ({})",
            tr!(route_usage),
            routing::QUANTIZATIONS.join(", ")
        ),
        RouteError::NotHere => tr!(route_not_here, provider = provider).to_string(),
        RouteError::NoProvider => tr!(no_provider_entry, provider = provider).to_string(),
        RouteError::File(error) => error,
    };
    match routing::parse(&words).map_err(said)? {
        Some(change) => {
            routing::apply(home, provider, &endpoint.base_url, model, change).map_err(said)?;
            Ok((tr!(route_set, model = model).to_string(), true))
        }
        None => {
            let shown = routing::show(home, provider, &endpoint.base_url, model).map_err(said)?;
            Ok((shown_route(&shown), false))
        }
    }
}

/// Why a host stands where it does, with its quantization: `fp8, the tier the rule chose`.
fn standing(host: &glut::providers::routing::Ranked) -> String {
    use glut::providers::routing::Standing;
    let level = crate::text::clean(host.quantization.as_deref().unwrap_or("?"));
    match host.standing {
        Standing::Chosen => format!("{level}, {}", tr!(route_chosen)),
        Standing::Slow => format!("{level}, {}", tr!(route_slow)),
        Standing::Other => level,
    }
}

/// `/route`'s answer without words: the rule, the model's pins and the order Glut sends.
fn shown_route(shown: &glut::providers::routing::Shown) -> String {
    let (rule, pins) = (&shown.rule, &shown.pins);
    let mut lines = vec![
        tr!(
            route_rule_now,
            on = if rule.on { "on" } else { "off" },
            margin = (rule.margin * 100.0).round(),
            uptime = rule.uptime,
            speed = rule.tokens_per_second,
            wait = rule.first_token_seconds
        )
        .to_string(),
    ];
    if !pins.is_empty() {
        let mut said = Vec::new();
        if !pins.prefer.is_empty() {
            said.push(format!("prefer {}", pins.prefer.join(" ")));
        }
        if !pins.avoid.is_empty() {
            said.push(format!("avoid {}", pins.avoid.join(" ")));
        }
        if !pins.quant.is_empty() {
            said.push(format!("quant {}", pins.quant.join(" ")));
        }
        if pins.strict {
            said.push("strict".to_owned());
        }
        lines.push(tr!(route_pins, pins = said.join(" · ")).to_string());
    }
    let model = crate::text::clean(&shown.model);
    match &shown.hosts {
        Some(hosts) if !hosts.is_empty() => {
            lines.push(tr!(route_head, model = model).to_string());
            for (at, host) in hosts.iter().enumerate() {
                let price = host
                    .price
                    .map(|price| format!(" · ${price:.2}/M"))
                    .unwrap_or_default();
                let speed = host
                    .tokens_per_second
                    .map(|speed| format!(" · {speed:.0} tok/s"))
                    .unwrap_or_default();
                lines.push(format!(
                    "  {}. {} — {}{price}{speed}",
                    at + 1,
                    crate::text::clean(&host.tag),
                    standing(host)
                ));
            }
        }
        Some(_) => {}
        None => lines.push(tr!(route_none_read, model = model).to_string()),
    }
    lines.join("\n")
}

/// The largest window `/context` takes: far above any model's today, a stop for a slip of the finger.
const MAX_WINDOW: u32 = 64 * 1024 * 1024;

/// A token count as the owner types it: `65536`, `64k`, `1.5M` — digits and one point, a k or an M.
pub fn parse_tokens(text: &str) -> Option<u32> {
    let text = text.trim().to_lowercase();
    let (number, factor) = match text.strip_suffix('k') {
        Some(number) => (number, 1024.0),
        None => match text.strip_suffix('m') {
            Some(number) => (number, 1024.0 * 1024.0),
            None => (text.as_str(), 1.0),
        },
    };
    let plain = !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit() || c == '.')
        && number.chars().filter(|c| *c == '.').count() <= 1;
    if !plain {
        return None;
    }
    let tokens = (number.parse::<f64>().ok()? * factor).round();
    (tokens >= 1.0 && tokens <= f64::from(MAX_WINDOW)).then_some(tokens as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_count_reads_as_typed() {
        assert_eq!(parse_tokens("65536"), Some(65_536));
        assert_eq!(parse_tokens("64k"), Some(65_536));
        assert_eq!(parse_tokens("1M"), Some(1_048_576));
        assert_eq!(parse_tokens("1.5k"), Some(1_536));
        assert_eq!(parse_tokens("lots"), None);
        assert_eq!(parse_tokens("0"), None);
        for bad in ["inf", "nan", "-1", "1e3", "64 k", "4000m", "1.2.3"] {
            assert_eq!(parse_tokens(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_command_is_a_first_word_after_a_slash_and_a_path_is_none() {
        assert_eq!(typed(" /model a/b "), Some(("model", "a/b")));
        assert_eq!(typed("/compact"), Some(("compact", "")));
        assert_eq!(typed("/usr/bin is a folder"), None);
        assert_eq!(typed("/ no name"), None);
        assert_eq!(typed("what does /model do?"), None);
    }

    #[test]
    fn the_prompt_of_a_command_reads_as_the_owner_typed_it() {
        let skill = skill_prompt("review", "the last change");
        assert_eq!(
            as_typed(&skill).as_deref(),
            Some("/skill review the last change")
        );
        assert_eq!(
            as_typed(&skill_prompt("review", "")).as_deref(),
            Some("/skill review")
        );
        for init in [
            INIT_NEW.to_owned(),
            init_check("AGENTS.md"),
            init_migrate("CLAUDE.md"),
        ] {
            assert_eq!(as_typed(&init).as_deref(), Some("/init"));
        }
        assert_eq!(as_typed("Run the skill of the day: go"), None);
    }
}
