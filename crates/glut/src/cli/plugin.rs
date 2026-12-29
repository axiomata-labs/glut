//! `glut plugin` (glut-notes/plans/glut-plugins.md P3): the owner's plugins in `~/.glut/plugins` — added from a
//! release after the rights it asks for were shown and the owner said yes, listed, updated, taken one step back,
//! switched, given or refused a right, removed. Only the owner changes them: a command Glut runs is refused every
//! change (and the sandbox keeps `~/.glut/plugins` from its writes besides). A session already running keeps the
//! plugins it began with, every later one sees the change, in windows already open, too; a right of Glut's taken back
//! (`tool`, `command`, `files`, `draw`) holds from the plugin's next call.

use std::io::{BufRead, IsTerminal, Write};
use std::path::Path;
use std::process::ExitCode;

use axiomata_plugin::{Error, Installed, LogSink, Offer, Plugins};
use clap::{Subcommand, ValueEnum};

use crate::permissions::printable;
use crate::plugins;
use crate::plugins::documents::{PICTURES, kind_read};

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
    /// Writes the interface a plugin for Glut is built against into a folder: glut.wit and
    /// deps/axiomata-plugin/plugin.wit, the newest this Glut speaks.
    Wit {
        /// The folder, made where it is missing.
        folder: std::path::PathBuf,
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

/// Writes Glut's world and the shared base it includes into `folder`, as `wit-bindgen` reads a folder of them. A link
/// on the way inside the folder is refused: in a project a model may have planted one to make this overwrite a file
/// elsewhere.
fn write_wit(folder: &std::path::Path) -> std::io::Result<()> {
    let deps = folder.join("deps");
    let base = deps.join("axiomata-plugin");
    let files = [
        (folder.join("glut.wit"), plugins::WIT),
        (base.join("plugin.wit"), axiomata_plugin::WIT),
    ];
    let linked = |path: &std::path::Path| {
        std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
    };
    for path in [&deps, &base]
        .into_iter()
        .chain(files.iter().map(|(path, _)| path))
    {
        if linked(path) {
            return Err(std::io::Error::other(format!(
                "{} is a link",
                path.display()
            )));
        }
    }
    std::fs::create_dir_all(&base)?;
    for (path, text) in files {
        std::fs::write(path, text)?;
    }
    Ok(())
}

/// `work` on a thread of its own, outside any async runtime; `None` if it panicked.
fn off_runtime<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    std::thread::spawn(work).join().ok()
}

fn run_here(command: PluginCommand) -> ExitCode {
    // The interface is Glut's own text: no plugin, no engine, nothing of the owner's is touched.
    if let PluginCommand::Wit { folder } = &command {
        return match write_wit(folder) {
            Ok(()) => {
                println!("{}", say!(plugin_wit_written, folder = folder.display()));
                ExitCode::SUCCESS
            }
            Err(err) => fail(&format!("{}: {err}", folder.display())),
        };
    }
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
        PluginCommand::Add { source, yes } => add(&plugins, &root, &source, yes),
        PluginCommand::Update { id, yes } => update(&plugins, &root, id.as_deref(), yes),
        PluginCommand::Back { id } => say_done(back(&plugins, &root, &id)),
        PluginCommand::Remove { id, yes } => remove(&plugins, &id, yes),
        PluginCommand::On { id } => say_done(switch(&plugins, &id, true)),
        PluginCommand::Off { id } => say_done(switch(&plugins, &id, false)),
        PluginCommand::Right { id, right, switch } => {
            say_done(set_right(&plugins, &id, &right, switch.on()))
        }
        PluginCommand::Auto { id, switch } => say_done(auto(&plugins, &id, switch.on())),
        PluginCommand::Wit { .. } => unreachable!("written before the plugins open"),
    });
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => fail(&message),
    }
}

/// What a change said, on stdout.
fn say_done(done: Result<String, String>) -> Result<(), String> {
    done.map(|said| println!("{said}"))
}

/// Goes back to the version before (`glut plugin back`, `/plugins`): what to say, or why not.
pub fn back(plugins: &Plugins, root: &Path, id: &str) -> Result<String, String> {
    owners_only()?;
    let back = plugins.roll_back(id).map_err(in_words)?;
    let said = say!(plugin_back, id = id, version = back.state.current);
    Ok(with_allowances_cleared(said, root, id))
}

/// A change of a plugin only the owner makes: refused inside Glut's sandbox, whose write-deny on `~/.glut` is the
/// barrier — the variable a second word, as for `glut plugin`.
fn owners_only() -> Result<(), String> {
    if std::env::var_os(crate::tools::shell::SANDBOXED_ENV).is_some() {
        return Err(say!(plugin_owners_only).to_owned());
    }
    Ok(())
}

/// What a change of a plugin's code said, and that its lasting allowances went with the code they were given for.
fn with_allowances_cleared(said: String, root: &Path, id: &str) -> String {
    match plugins::clear_allowed(root, id) {
        Ok(true) => format!("{said} {}", say!(plugin_allowances_cleared)),
        Ok(false) => said,
        Err(err) => format!("{said} ({})", printable(&err)),
    }
}

/// Switches a plugin on or off (`glut plugin on|off`, `/plugins`).
pub fn switch(plugins: &Plugins, id: &str, on: bool) -> Result<String, String> {
    owners_only()?;
    plugins.set_enabled(id, on).map_err(in_words)?;
    Ok(if on {
        say!(plugin_switched_on, id = id)
    } else {
        say!(plugin_switched_off, id = id)
    })
}

/// Grants or takes back one of a plugin's rights (`glut plugin right`, `/plugins`).
pub fn set_right(plugins: &Plugins, id: &str, right: &str, on: bool) -> Result<String, String> {
    owners_only()?;
    plugins.set_right(id, right, on).map_err(in_words)?;
    let shown = printable(right);
    // A grant reaches a plugin as it is loaded; a right of Glut's taken back is read at every call, the storage when
    // the plugin is loaded.
    Ok(if on {
        say!(plugin_right_granted, id = id, right = shown)
    } else if right == axiomata_plugin::manifest::STORAGE {
        say!(plugin_right_taken_later, id = id, right = shown)
    } else {
        say!(plugin_right_taken, id = id, right = shown)
    })
}

/// Lets a plugin update itself, or not (`glut plugin auto`, `/plugins`).
pub fn auto(plugins: &Plugins, id: &str, on: bool) -> Result<String, String> {
    owners_only()?;
    plugins.set_auto_update(id, on).map_err(in_words)?;
    Ok(if on {
        say!(plugin_auto_on, id = id)
    } else {
        say!(plugin_auto_off, id = id)
    })
}

/// Removes a plugin with everything it stored, the owner's yes given (`glut plugin remove`, `/plugins`).
pub fn remove_now(plugins: &Plugins, id: &str) -> Result<String, String> {
    owners_only()?;
    plugins.remove(id).map_err(in_words)?;
    Ok(say!(plugin_removed, id = id))
}

/// What went wrong with a plugin, in the owner's words; what only its maker can mend keeps the library's.
pub fn in_words(err: Error) -> String {
    match &err {
        Error::Fetch { what, why } if why.contains("404") => {
            say!(plugin_not_there, what = printable(what))
        }
        Error::Fetch { what, why } if why.contains("error sending request") => {
            say!(plugin_unreached, what = printable(what))
        }
        Error::Fetch { what, why } => {
            say!(
                plugin_unfetched,
                what = printable(what),
                why = printable(why)
            )
        }
        Error::Checksum => say!(plugin_checksum).to_owned(),
        Error::WrongApp(app) => say!(plugin_wrong_app, app = printable(app)),
        Error::NewerApp(version) => say!(plugin_newer_app, version = version),
        Error::Missing(id) => say!(plugin_not_installed, id = printable(id)),
        Error::Off(id) => say!(plugin_switched_off, id = printable(id)),
        Error::Manifest(why) => say!(plugin_manifest_wrong, why = printable(why)),
        Error::Component(why) => say!(plugin_cannot_run, why = printable(why)),
        Error::Run { id, why } => say!(plugin_run_failed, id = printable(id), why = printable(why)),
        Error::Source(_) | Error::Conflict(_) | Error::Io(_) => err.to_string(),
    }
}

/// Whether an update waits for the owner's yes: it asks for more, or it comes from a folder — where a project's
/// commands, a model's among them, may have written the new code.
pub fn needs_yes(offer: &Offer) -> bool {
    offer.asks_more() || matches!(offer.source, axiomata_plugin::Source::Folder { .. })
}

/// Installs an update the owner said yes to (`yes`), or one that needs none ([`needs_yes`]; `glut plugin update`,
/// `/plugins`); the plugin's lasting allowances go with the code they were given for.
pub fn update_now(
    plugins: &Plugins,
    root: &Path,
    offer: Offer,
    yes: bool,
) -> Result<String, String> {
    owners_only()?;
    if needs_yes(&offer) && !yes {
        return Err(why_yes(&offer).to_owned());
    }
    let id = offer.manifest.id.clone();
    let installed = plugins.install(offer).map_err(in_words)?;
    let said = say!(plugin_updated, id = id, version = installed.state.current);
    Ok(with_allowances_cleared(said, root, &id))
}

/// Installs a plugin the owner said yes to, with the rights it asks for (`glut plugin add`, `/plugins add`); where it
/// replaces one that is there, the lasting allowances go with the code they were given for.
pub fn install_now(plugins: &Plugins, root: &Path, offer: Offer) -> Result<String, String> {
    owners_only()?;
    let installed = plugins.install(offer).map_err(in_words)?;
    let said = say!(
        plugin_installed,
        name = printable(&installed.manifest.name),
        version = installed.state.current
    );
    Ok(with_allowances_cleared(said, root, &installed.manifest.id))
}

/// The tools a plugin offers the model, as the model reads them, and those left out with why, a line each (Q11: shown
/// at the install). Nothing where it offers none.
pub fn tool_lines(plugins: &Plugins, id: &str) -> Vec<String> {
    match plugins::tools(plugins, id) {
        Ok((tools, left_out)) => {
            let tools = tools
                .iter()
                .map(|tool| format!("  · {}: {}", tool.name, printable(&tool.description)));
            let left_out = left_out
                .iter()
                .map(|line| say!(plugin_tool_left_out, line = printable(line)));
            tools.chain(left_out).collect()
        }
        Err(err) => vec![say!(plugin_tools_unlisted, reason = printable(&err))],
    }
}

/// That a plugin has no newer release (`glut plugin update`, `/plugins`).
pub fn up_to_date(id: &str, version: &impl std::fmt::Display) -> String {
    say!(plugin_up_to_date, id = id, version = version)
}

/// That an update asks for more than the installed version.
pub fn asks_more() -> &'static str {
    say!(plugin_asks_more)
}

/// Why an update waits for the owner's yes ([`needs_yes`]).
pub fn why_yes(offer: &Offer) -> &'static str {
    if offer.asks_more() {
        asks_more()
    } else {
        say!(plugin_folder_update)
    }
}

/// Takes back one of a plugin's lasting allowances (`/plugins`): from its next call into Glut on, in every window.
pub fn take_back_allowance(root: &Path, id: &str, rule: &str) -> Result<String, String> {
    owners_only()?;
    if plugins::take_back_allowed(root, id, rule)? {
        Ok(say!(
            plugin_allowance_taken,
            id = id,
            rule = printable(rule)
        ))
    } else {
        Err(say!(plugin_allowance_none, id = id, rule = printable(rule)))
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
    plugins::open(root.to_owned(), crate::lang::current().code(), log).map_err(in_words)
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

/// Who publishes a plugin from `source`, as the owner reads it (`glut plugin`, `/plugins`).
pub fn shown_publisher(source: &axiomata_plugin::Source) -> String {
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

/// What an offer is and asks for, before the owner's word: every reason an update asks for more is in it, for the
/// owner's yes is to what they read.
pub struct Offered {
    /// What it is, whose, and what it replaces.
    pub is: Vec<String>,
    /// What the plugin says it does.
    pub about: Option<String>,
    /// Over the rights: it asks for these, or for none.
    pub asks: &'static str,
    /// The rights it asks for, each with whether the one it replaces did not.
    pub rights: Vec<(String, bool)>,
    /// What it asks for beside them.
    pub more: Vec<String>,
}

/// The offer in the owner's words.
pub fn offered(offer: &Offer) -> Offered {
    let mut is = Vec::new();
    let manifest = &offer.manifest;
    let publisher = shown_publisher(&offer.source);
    is.push(say!(
        plugin_offer,
        name = printable(&manifest.name),
        id = manifest.id,
        version = manifest.version,
        publisher = publisher
    ));
    if let Some(replaces) = &offer.replaces {
        is.push(say!(plugin_offer_replaces, version = replaces));
        if &manifest.version <= replaces {
            is.push(say!(plugin_not_newer, version = replaces));
        }
    }
    let description = manifest.description_in(crate::lang::current().code());
    let about = (!description.trim().is_empty()).then(|| printable(description));
    let asks = if manifest.rights.is_empty() {
        say!(plugin_asks_nothing)
    } else {
        say!(plugin_asks)
    };
    let new = |right: &String| offer.replaces.is_some() && offer.new_rights.contains(right);
    let rights = manifest.rights.iter();
    let rights = rights.map(|right| (right.clone(), new(right))).collect();
    let mut more = Vec::new();
    for hook in &offer.new_hooks {
        if offer.replaces.is_some() {
            more.push(say!(plugin_hook_new, hook = printable(hook)));
        }
    }
    let memory = manifest.memory_bytes() / (1024 * 1024);
    if offer.more_memory || memory > axiomata_plugin::manifest::DEFAULT_MEMORY_MIB as usize {
        more.push(say!(plugin_memory, mib = memory));
    }
    Offered {
        is,
        about,
        asks,
        rights,
        more,
    }
}

/// [`offered`] a line each (`glut plugin`, the terminal's `/plugins`).
pub fn offer_lines(offer: &Offer) -> Vec<String> {
    let said = offered(offer);
    let mut lines = said.is;
    lines.extend(said.about.map(|about| format!("  {about}")));
    lines.push(said.asks.to_owned());
    lines.extend(said.rights.iter().map(|(right, new)| {
        let line = right_line(right);
        if *new {
            say!(plugin_right_new, line = line)
        } else {
            format!("  · {line}")
        }
    }));
    lines.extend(said.more);
    lines
}

/// [`offer_lines`] on stdout.
fn show_offer(offer: &Offer) {
    for line in offer_lines(offer) {
        println!("{line}");
    }
}

/// One right in the owner's words.
pub fn right_line(right: &str) -> String {
    match right {
        plugins::TOOL => say!(right_tool).to_owned(),
        plugins::COMMAND => say!(right_command).to_owned(),
        plugins::FILES => say!(right_files).to_owned(),
        plugins::DRAW => say!(right_draw).to_owned(),
        PICTURES => say!(right_pictures).to_owned(),
        axiomata_plugin::manifest::STORAGE => say!(right_storage).to_owned(),
        other => match kind_read(other) {
            Some(kind) => say!(right_read, right = other, kind = kind.to_uppercase()),
            None => printable(other),
        },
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

fn add(plugins: &Plugins, root: &Path, source: &str, yes: bool) -> Result<(), String> {
    eprintln!("{}", say!(plugin_fetching, source = printable(source)));
    let offer = plugins.fetch(source).map_err(in_words)?;
    show_offer(&offer);
    agreed(say!(plugin_install_ask), yes)?;
    let id = offer.manifest.id.clone();
    println!("{}", install_now(plugins, root, offer)?);
    show_tools(plugins, &id);
    Ok(())
}

/// [`tool_lines`] on stdout.
fn show_tools(plugins: &Plugins, id: &str) {
    let lines = tool_lines(plugins, id);
    if !lines.is_empty() {
        println!("{}", say!(plugin_tools));
    }
    for line in lines {
        println!("{line}");
    }
}

fn update(plugins: &Plugins, root: &Path, id: Option<&str>, yes: bool) -> Result<(), String> {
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
        [id] => update_one(plugins, root, id, yes),
        _ => {
            let mut failed = 0;
            for id in &ids {
                if let Err(err) = update_one(plugins, root, id, yes) {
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
fn update_one(plugins: &Plugins, root: &Path, id: &str, yes: bool) -> Result<(), String> {
    let Some(offer) = plugins.check(id).map_err(in_words)? else {
        let current = plugins.installed(id).map_err(in_words)?;
        println!("{}", up_to_date(id, &current.state.current));
        return Ok(());
    };
    if needs_yes(&offer) {
        show_offer(&offer);
        println!("{}", why_yes(&offer));
        agreed(say!(plugin_update_ask), yes)?;
    }
    println!("{}", update_now(plugins, root, offer, true)?);
    show_tools(plugins, id);
    Ok(())
}

/// Removes it after the owner's yes — also one whose manifest no longer reads, which `list` leaves out.
fn remove(plugins: &Plugins, id: &str, yes: bool) -> Result<(), String> {
    if !plugins.is_installed(id) {
        return Err(say!(plugin_not_installed, id = printable(id)));
    }
    agreed(&say!(plugin_remove_ask, id = id), yes)?;
    println!("{}", remove_now(plugins, id)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::testing::{opened, release, scratch};

    /// What the test plugin imports, and so must ask for.
    const ALL: &[&str] = &[plugins::TOOL, plugins::COMMAND, plugins::FILES];

    #[test]
    fn the_interface_is_written_as_wit_bindgen_reads_it() {
        let dir = scratch("wit").join("wit");
        write_wit(&dir).unwrap();
        // Writing again over an older copy replaces it.
        write_wit(&dir).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("glut.wit")).unwrap(),
            plugins::WIT
        );
        let base = std::fs::read_to_string(dir.join("deps/axiomata-plugin/plugin.wit")).unwrap();
        assert_eq!(base, axiomata_plugin::WIT);
        assert!(
            plugins::WIT.contains("include axiomata:plugin/base@0.1.0")
                && base.contains("package axiomata:plugin@0.1.0")
        );
        // A link planted where a file goes is never written through.
        #[cfg(unix)]
        {
            let elsewhere = dir.parent().unwrap().join("elsewhere.txt");
            std::fs::write(&elsewhere, "mine").unwrap();
            std::fs::remove_file(dir.join("glut.wit")).unwrap();
            crate::own::link(&elsewhere, dir.join("glut.wit")).unwrap();
            assert!(write_wit(&dir).is_err());
            assert_eq!(std::fs::read_to_string(&elsewhere).unwrap(), "mine");
        }
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn the_owner_adds_updates_takes_back_and_removes_a_plugin() {
        let dir = scratch("cli");
        let plugins = opened(&dir);
        let first = release(&dir, "0.1.0", ALL);
        add(
            &plugins,
            &dir.join("plugins"),
            &first.display().to_string(),
            true,
        )
        .unwrap();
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
        let root = dir.join("plugins");
        plugins::keep_allowed(&root, "test", &["Bash(make test *)".to_owned()]).unwrap();
        // From a folder: never without the owner's yes, even where it asks for nothing more.
        assert_eq!(
            update_one(&plugins, &root, "test", false),
            Err(say!(plugin_needs_yes).to_owned())
        );
        update_one(&plugins, &root, "test", true).unwrap();
        assert!(
            plugins::allowed(&root, "test").is_empty(),
            "what the old code was allowed goes with it"
        );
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
        add(
            &plugins,
            &dir.join("plugins"),
            &first.display().to_string(),
            true,
        )
        .unwrap();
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
        let root = dir.join("plugins");
        assert_eq!(
            update_one(&plugins, &root, "test", false),
            Err(say!(plugin_needs_yes).to_owned())
        );
        // Nor where the TUI would install it without the owner's yes.
        let offer = plugins.check("test").unwrap().expect("an update");
        assert_eq!(
            update_now(&plugins, &root, offer, false),
            Err(asks_more().to_owned())
        );
        assert_eq!(
            plugins.installed("test").unwrap().state.current.to_string(),
            "0.1.0"
        );
        update_one(&plugins, &root, "test", true).unwrap();
        assert_eq!(
            plugins.installed("test").unwrap().state.current.to_string(),
            "0.2.0"
        );
    }

    #[test]
    fn a_right_and_a_folder_are_said_in_the_owner_s_words() {
        crate::lang::set_for_thread(Some(crate::lang::Lang::En));
        assert!(right_line(plugins::COMMAND).starts_with("command — "));
        assert!(right_line("read-pdf").starts_with("read-pdf — reads PDF files"));
        assert!(right_line(PICTURES).starts_with("pictures — "));
        assert_eq!(right_line("read-exe"), "read-exe");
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
            &dir.join("plugins"),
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
