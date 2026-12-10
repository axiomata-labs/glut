//! `glut plugin` (glut-notes/plans/glut-plugins.md P3): the owner's plugins in `~/.glut/plugins` — added from a
//! release after the rights it asks for were shown and the owner said yes, listed, updated, taken one step back,
//! switched, given or refused a right, removed. Only the owner changes them: a command Glut runs is refused every
//! change (and the sandbox keeps `~/.glut/plugins` from its writes besides). A Glut window already open sees a change
//! at its next start; a right of Glut's taken back (`tool`, `command`, `files`) holds from the plugin's next tool call.

use std::io::{BufRead, IsTerminal, Write};
use std::path::Path;
use std::process::ExitCode;

use axiomata_plugin::{Installed, LogSink, Offer, Plugins};
use clap::{Subcommand, ValueEnum};

use crate::permissions::printable;
use crate::plugins;

#[derive(Subcommand)]
pub enum PluginCommand {
    /// Shows the installed plugins: version, on or off, the rights they hold, an update waiting.
    List,
    /// Installs a plugin from a release — owner/repo on GitHub, the address of a release's plugin.json, or a folder —
    /// after showing what it is and the rights it asks for.
    Add {
        /// owner/repo, an address, or a folder.
        source: String,
        /// Say yes in the command instead of being asked.
        #[arg(long)]
        yes: bool,
    },
    /// Looks for a newer release of one plugin, or of every one, and installs it — asking first where it wants more
    /// than the installed version.
    Update {
        /// The plugin's id; every plugin when left out.
        id: Option<String>,
        /// Say yes in the command instead of being asked.
        #[arg(long)]
        yes: bool,
    },
    /// Goes back to the version before, and forward again with a second call.
    Back {
        /// The plugin's id.
        id: String,
    },
    /// Removes a plugin with everything it stored.
    Remove {
        /// The plugin's id.
        id: String,
        /// Say yes in the command instead of being asked.
        #[arg(long)]
        yes: bool,
    },
    /// Switches a plugin on: its tools are offered from the next session on.
    On {
        /// The plugin's id.
        id: String,
    },
    /// Switches a plugin off: nothing of it runs.
    Off {
        /// The plugin's id.
        id: String,
    },
    /// Grants or takes back one of the rights a plugin asks for.
    Right {
        /// The plugin's id.
        id: String,
        /// tool, command, files or storage.
        right: String,
        /// on or off.
        switch: Switch,
    },
    /// Lets a plugin install an update by itself where the update asks for nothing more — or not.
    Auto {
        /// The plugin's id.
        id: String,
        /// on or off.
        switch: Switch,
    },
}

/// A switch's word.
#[derive(Clone, Copy, ValueEnum)]
pub enum Switch {
    On,
    Off,
}

impl Switch {
    fn on(self) -> bool {
        matches!(self, Switch::On)
    }
}

/// Runs one `glut plugin` command, on a thread of its own: the shared host fetches with a blocking client, which
/// must not run inside Glut's async runtime.
pub fn run(command: PluginCommand) -> ExitCode {
    off_runtime(move || run_here(command)).unwrap_or_else(|| ExitCode::from(1))
}

/// `work` on a thread of its own, outside any async runtime; `None` if it panicked.
fn off_runtime<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    std::thread::spawn(work).join().ok()
}

fn run_here(command: PluginCommand) -> ExitCode {
    let home = match crate::permissions::settings::home_dir() {
        Ok(home) => home,
        Err(err) => return fail(&err.to_string()),
    };
    if !matches!(command, PluginCommand::List)
        && std::env::var_os(crate::tools::shell::SANDBOXED_ENV).is_some()
    {
        return fail(say!(plugin_owners_only));
    }
    let root = plugins::root(&home);
    // Listing an owner's plugins starts no engine where there are none.
    if matches!(command, PluginCommand::List) && !root.is_dir() {
        println!("{}", say!(plugins_none));
        return ExitCode::SUCCESS;
    }
    let outcome = open(&root).and_then(|plugins| match command {
        PluginCommand::List => {
            list(&plugins);
            Ok(())
        }
        PluginCommand::Add { source, yes } => add(&plugins, &source, yes),
        PluginCommand::Update { id, yes } => update(&plugins, id.as_deref(), yes),
        PluginCommand::Back { id } => plugins
            .roll_back(&id)
            .map(|back| {
                println!(
                    "{}",
                    say!(plugin_back, id = id, version = back.state.current)
                );
            })
            .map_err(|err| err.to_string()),
        PluginCommand::Remove { id, yes } => remove(&plugins, &id, yes),
        PluginCommand::On { id } => plugins
            .set_enabled(&id, true)
            .map(|()| println!("{}", say!(plugin_switched_on, id = id)))
            .map_err(|err| err.to_string()),
        PluginCommand::Off { id } => plugins
            .set_enabled(&id, false)
            .map(|()| println!("{}", say!(plugin_switched_off, id = id)))
            .map_err(|err| err.to_string()),
        PluginCommand::Right { id, right, switch } => plugins
            .set_right(&id, &right, switch.on())
            .map(|()| {
                let shown = printable(&right);
                // A grant reaches a plugin as it is loaded; a right of Glut's taken back is read at every call, the
                // storage when the plugin is loaded.
                println!(
                    "{}",
                    if switch.on() {
                        say!(plugin_right_granted, id = id, right = shown)
                    } else if right == axiomata_plugin::manifest::STORAGE {
                        say!(plugin_right_taken_later, id = id, right = shown)
                    } else {
                        say!(plugin_right_taken, id = id, right = shown)
                    }
                );
            })
            .map_err(|err| err.to_string()),
        PluginCommand::Auto { id, switch } => plugins
            .set_auto_update(&id, switch.on())
            .map(|()| {
                println!(
                    "{}",
                    if switch.on() {
                        say!(plugin_auto_on, id = id)
                    } else {
                        say!(plugin_auto_off, id = id)
                    }
                );
            })
            .map_err(|err| err.to_string()),
    });
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => fail(&message),
    }
}

fn fail(message: &str) -> ExitCode {
    eprintln!("glut plugin: {}", printable(message));
    ExitCode::from(1)
}

/// The owner's plugins, a plugin's log lines on stderr: this terminal is the command's own.
fn open(root: &Path) -> Result<Plugins, String> {
    let log: LogSink = std::sync::Arc::new(|id, level, line| {
        eprintln!("{}: {level:?}: {}", printable(id), printable(line));
    });
    plugins::open(root.to_owned(), crate::lang::current().code(), log)
        .map_err(|err| err.to_string())
}

/// A line each, with its rights and what waits below it.
fn list(plugins: &Plugins) {
    let installed = plugins.list();
    if installed.is_empty() {
        println!("{}", say!(plugins_none));
        return;
    }
    for plugin in installed {
        let state = &plugin.state;
        println!(
            "{}",
            say!(
                plugin_line,
                name = printable(&plugin.manifest.name),
                id = plugin.manifest.id,
                version = state.current,
                switch = if state.enabled {
                    say!(plugin_is_on)
                } else {
                    say!(plugin_is_off)
                },
                publisher = publisher(&plugin)
            )
        );
        let rights = if state.granted.is_empty() {
            say!(plugin_no_rights).to_owned()
        } else {
            state.granted.join(", ")
        };
        println!("{}", say!(plugin_rights_held, rights = rights));
        if state.auto_update {
            println!("{}", say!(plugin_updates_itself));
        }
        if let Some(version) = &state.available {
            println!(
                "{}",
                say!(
                    plugin_update_waits,
                    version = version,
                    id = plugin.manifest.id
                )
            );
        }
        if let Some(version) = &state.previous {
            println!(
                "{}",
                say!(plugin_step_back, version = version, id = plugin.manifest.id)
            );
        }
    }
}

/// Who publishes it, as the owner reads it: "Axiomata" for ours, a folder on this computer with its path, else where
/// it came from.
fn publisher(plugin: &Installed) -> String {
    shown_publisher(&plugin.state.source)
}

fn shown_publisher(source: &axiomata_plugin::Source) -> String {
    match source {
        _ if source.is_ours() => "Axiomata".to_owned(),
        axiomata_plugin::Source::Folder { path } => {
            say!(
                plugin_from_folder,
                path = printable(&path.display().to_string())
            )
        }
        _ => printable(&source.publisher()),
    }
}

/// What the offer is and asks for, before the owner's word.
fn show_offer(offer: &Offer) {
    let manifest = &offer.manifest;
    let publisher = shown_publisher(&offer.source);
    println!(
        "{}",
        say!(
            plugin_offer,
            name = printable(&manifest.name),
            id = manifest.id,
            version = manifest.version,
            publisher = publisher
        )
    );
    if let Some(replaces) = &offer.replaces {
        println!("{}", say!(plugin_offer_replaces, version = replaces));
        if &manifest.version <= replaces {
            println!("{}", say!(plugin_not_newer, version = replaces));
        }
    }
    let description = manifest.description_in(crate::lang::current().code());
    if !description.trim().is_empty() {
        println!("  {}", printable(description));
    }
    if manifest.rights.is_empty() {
        println!("{}", say!(plugin_asks_nothing));
    } else {
        println!("{}", say!(plugin_asks));
        for right in &manifest.rights {
            let new = offer.replaces.is_some() && offer.new_rights.contains(right);
            let line = right_line(right);
            if new {
                println!("{}", say!(plugin_right_new, line = line));
            } else {
                println!("  · {line}");
            }
        }
    }
    // Every reason an update asks for more is shown: the owner's yes is to what they read.
    for hook in &offer.new_hooks {
        if offer.replaces.is_some() {
            println!("{}", say!(plugin_hook_new, hook = printable(hook)));
        }
    }
    let memory = manifest.memory_bytes() / (1024 * 1024);
    if offer.more_memory || memory > axiomata_plugin::manifest::DEFAULT_MEMORY_MIB as usize {
        println!("{}", say!(plugin_memory, mib = memory));
    }
}

/// One right in the owner's words.
fn right_line(right: &str) -> String {
    match right {
        plugins::TOOL => say!(right_tool).to_owned(),
        plugins::COMMAND => say!(right_command).to_owned(),
        plugins::FILES => say!(right_files).to_owned(),
        axiomata_plugin::manifest::STORAGE => say!(right_storage).to_owned(),
        other => printable(other),
    }
}

/// The owner's yes: asked on the terminal, or given with `--yes`. Piped input is no one's word; a no changes nothing
/// and ends the command with an error, so a script tells it from a done change.
fn agreed(question: &str, yes: bool) -> Result<(), String> {
    // A test never waits on whoever runs it.
    let terminal = !cfg!(test) && std::io::stdin().is_terminal();
    agreed_from(question, yes, terminal, &mut std::io::stdin().lock())
}

fn agreed_from(
    question: &str,
    yes: bool,
    terminal: bool,
    input: &mut dyn BufRead,
) -> Result<(), String> {
    if yes {
        return Ok(());
    }
    if !terminal {
        return Err(say!(plugin_needs_yes).to_owned());
    }
    eprint!("{question}");
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    let read = input.read_line(&mut line);
    if read.is_ok() && matches!(line.trim().chars().next(), Some('y' | 'Y')) {
        Ok(())
    } else {
        Err(say!(plugin_nothing_changed).to_owned())
    }
}

fn add(plugins: &Plugins, source: &str, yes: bool) -> Result<(), String> {
    eprintln!("{}", say!(plugin_fetching, source = printable(source)));
    let offer = plugins.fetch(source).map_err(|err| err.to_string())?;
    show_offer(&offer);
    agreed(say!(plugin_install_ask), yes)?;
    let installed = plugins.install(offer).map_err(|err| err.to_string())?;
    println!(
        "{}",
        say!(
            plugin_installed,
            name = printable(&installed.manifest.name),
            version = installed.state.current
        )
    );
    show_tools(plugins, &installed.manifest.id);
    Ok(())
}

/// The tools the plugin now offers the model, as the model will read them (Q11: shown at install).
fn show_tools(plugins: &Plugins, id: &str) {
    match plugins::tools(plugins, id) {
        Ok((tools, left_out)) => {
            if !tools.is_empty() {
                println!("{}", say!(plugin_tools));
                for tool in tools {
                    println!("  · {}: {}", tool.name, printable(&tool.description));
                }
            }
            for line in left_out {
                println!("{}", say!(plugin_tool_left_out, line = printable(&line)));
            }
        }
        Err(err) => println!("{}", say!(plugin_tools_unlisted, reason = printable(&err))),
    }
}

fn update(plugins: &Plugins, id: Option<&str>, yes: bool) -> Result<(), String> {
    let ids: Vec<String> = match id {
        Some(id) => vec![id.to_owned()],
        None => plugins
            .list()
            .into_iter()
            .map(|installed| installed.manifest.id)
            .collect(),
    };
    match ids.as_slice() {
        [] => {
            println!("{}", say!(plugins_none));
            Ok(())
        }
        [id] => update_one(plugins, id, yes),
        _ => {
            let mut failed = 0;
            for id in &ids {
                if let Err(err) = update_one(plugins, id, yes) {
                    eprintln!("glut plugin: {id}: {}", printable(&err));
                    failed += 1;
                }
            }
            if failed == 0 {
                Ok(())
            } else {
                Err(say!(plugin_updates_failed, n = failed))
            }
        }
    }
}

/// One plugin's update: installed at once where it asks for nothing more, after the owner's yes otherwise.
fn update_one(plugins: &Plugins, id: &str, yes: bool) -> Result<(), String> {
    let Some(offer) = plugins.check(id).map_err(|err| err.to_string())? else {
        let current = plugins.installed(id).map_err(|err| err.to_string())?;
        println!(
            "{}",
            say!(plugin_up_to_date, id = id, version = current.state.current)
        );
        return Ok(());
    };
    if offer.asks_more() {
        show_offer(&offer);
        println!("{}", say!(plugin_asks_more));
        agreed(say!(plugin_update_ask), yes)?;
    }
    let installed = plugins.install(offer).map_err(|err| err.to_string())?;
    println!(
        "{}",
        say!(plugin_updated, id = id, version = installed.state.current)
    );
    show_tools(plugins, id);
    Ok(())
}

/// Removes it after the owner's yes — also one whose manifest no longer reads, which `list` leaves out.
fn remove(plugins: &Plugins, id: &str, yes: bool) -> Result<(), String> {
    if !plugins.is_installed(id) {
        return Err(say!(plugin_not_installed, id = printable(id)));
    }
    agreed(&say!(plugin_remove_ask, id = id), yes)?;
    plugins.remove(id).map_err(|err| err.to_string())?;
    println!("{}", say!(plugin_removed, id = id));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::testing::{opened, release, scratch};

    /// What the test plugin imports, and so must ask for.
    const ALL: &[&str] = &[plugins::TOOL, plugins::COMMAND, plugins::FILES];

    #[test]
    fn the_owner_adds_updates_takes_back_and_removes_a_plugin() {
        let dir = scratch("cli");
        let plugins = opened(&dir);
        let first = release(&dir, "0.1.0", ALL);
        add(&plugins, &first.display().to_string(), true).unwrap();
        let installed = plugins.installed("test").unwrap();
        assert_eq!(installed.state.current.to_string(), "0.1.0");
        assert!(
            installed
                .state
                .granted
                .contains(&plugins::COMMAND.to_owned())
        );

        // A newer release beside it: the plugin's source is the first folder, so it is put there.
        let newer = release(&dir, "0.2.0", ALL);
        for name in ["plugin.json", "plugin.wasm"] {
            std::fs::copy(newer.join(name), first.join(name)).unwrap();
        }
        update_one(&plugins, "test", false).unwrap();
        assert_eq!(
            plugins.installed("test").unwrap().state.current.to_string(),
            "0.2.0",
            "an update asking for nothing more needs no word"
        );
        plugins.roll_back("test").unwrap();
        assert_eq!(
            plugins.installed("test").unwrap().state.current.to_string(),
            "0.1.0"
        );

        remove(&plugins, "test", true).unwrap();
        assert!(plugins.installed("test").is_err());
        assert!(plugins.list().is_empty());
    }

    #[test]
    fn an_update_that_asks_for_more_waits_for_the_owner_s_word() {
        let dir = scratch("cli-more");
        let plugins = opened(&dir);
        let first = release(&dir, "0.1.0", ALL);
        add(&plugins, &first.display().to_string(), true).unwrap();
        let newer = release(
            &dir,
            "0.2.0",
            &[
                plugins::TOOL,
                plugins::COMMAND,
                plugins::FILES,
                axiomata_plugin::manifest::STORAGE,
            ],
        );
        for name in ["plugin.json", "plugin.wasm"] {
            std::fs::copy(newer.join(name), first.join(name)).unwrap();
        }
        // No terminal in a test and no --yes: nobody said yes, nothing changes.
        assert_eq!(
            update_one(&plugins, "test", false),
            Err(say!(plugin_needs_yes).to_owned())
        );
        assert_eq!(
            plugins.installed("test").unwrap().state.current.to_string(),
            "0.1.0"
        );
        update_one(&plugins, "test", true).unwrap();
        assert_eq!(
            plugins.installed("test").unwrap().state.current.to_string(),
            "0.2.0"
        );
    }

    #[test]
    fn a_right_and_a_folder_are_said_in_the_owner_s_words() {
        crate::lang::set_for_thread(Some(crate::lang::Lang::En));
        assert!(right_line(plugins::COMMAND).starts_with("command — "));
        assert_eq!(
            right_line("x\u{1b}[2J"),
            "x [2J",
            "a stranger's word is made printable"
        );
        let folder = axiomata_plugin::Source::Folder {
            path: std::path::PathBuf::from("/tmp/x"),
        };
        assert_eq!(shown_publisher(&folder), "the folder /tmp/x");
        crate::lang::set_for_thread(None);
    }

    #[test]
    fn only_a_yes_typed_on_a_terminal_or_given_in_the_command_counts() {
        crate::lang::set_for_thread(Some(crate::lang::Lang::En));
        let ask =
            |yes, terminal, typed: &str| agreed_from("?", yes, terminal, &mut typed.as_bytes());
        assert_eq!(ask(true, false, ""), Ok(()), "--yes");
        assert_eq!(ask(false, true, "y\n"), Ok(()));
        assert_eq!(ask(false, true, "Yes\n"), Ok(()));
        let nothing = Err(say!(plugin_nothing_changed).to_owned());
        for typed in ["n\n", "\n", "", "  no", "ja\n"] {
            assert_eq!(ask(false, true, typed), nothing, "{typed:?}");
        }
        assert_eq!(
            ask(false, false, "y\n"),
            Err(say!(plugin_needs_yes).to_owned()),
            "piped input is no one's word"
        );
        crate::lang::set_for_thread(None);
    }

    #[test]
    fn a_plugin_whose_manifest_no_longer_reads_is_still_removed() {
        let dir = scratch("cli-broken");
        let plugins = opened(&dir);
        add(
            &plugins,
            &release(&dir, "0.1.0", ALL).display().to_string(),
            true,
        )
        .unwrap();
        let versions = dir
            .join("plugins")
            .join("test")
            .join("versions")
            .join("0.1.0");
        std::fs::write(versions.join("plugin.json"), "{").unwrap();
        let fresh = opened(&dir);
        assert!(fresh.installed("test").is_err());
        assert!(remove(&fresh, "nope", true).is_err());
        remove(&fresh, "test", true).unwrap();
        assert!(!fresh.is_installed("test"));
    }

    #[test]
    fn a_fetch_over_the_network_runs_even_where_glut_dispatches_it_in_its_runtime() {
        let dir = scratch("cli-net");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let refused = runtime.block_on(async move {
            // Nothing listens on port 1: the fetch fails as an answer, never as a panic of the blocking client.
            off_runtime(move || {
                opened(&dir)
                    .fetch("https://127.0.0.1:1/x/plugin.json")
                    .is_err()
            })
        });
        assert_eq!(refused, Some(true));
    }
}
