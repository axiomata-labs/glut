//! The owner's plugins as every surface manages them (glut-notes/plans/glut-plugins.md, step 5): opened beside the
//! sessions' own (`glut::plugins::owners`), so nothing here changes what a running session holds — the next one sees
//! it. What is done to one is `glut::cli::plugin`'s, the same for the shell; here is what a surface needs around it.
//! Everything that asks a plugin or its publisher blocks: it belongs on a thread that may wait ([`beside`]).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

pub use glut::plugins::{Installed, Offer, Plugins, root, ui};

use crate::text;

/// One plugin as a list shows it.
#[derive(Clone)]
pub struct Shown {
    pub installed: Installed,
    /// Its lasting allowances, as rules.
    pub allowed: Vec<String>,
}

/// The plugins under `root`, their log kept with the sessions' (`glut::plugins::log`).
pub fn open(root: PathBuf) -> Result<Arc<Plugins>, String> {
    let log: glut::plugins::LogSink = Arc::new(|id, level, line| {
        glut::plugins::note(&format!("{id}: {level:?}: {line}"));
    });
    glut::plugins::open(root, glut::lang::current().code(), log)
        .map(Arc::new)
        .map_err(glut::cli::plugin::in_words)
}

/// The plugins under `root` that are there and cannot be read, by id: `list` has the others.
pub fn unread(list: &[Shown], root: &Path) -> Vec<String> {
    let read = |id: &String| list.iter().any(|one| one.installed.manifest.id == *id);
    let there = std::fs::read_dir(root).into_iter().flatten().flatten();
    let mut unread: Vec<String> = there
        .filter(|entry| entry.path().join("state.json").exists())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|id| !read(id))
        .collect();
    unread.sort();
    unread
}

/// Every plugin installed, by name.
pub fn list(plugins: &Plugins, root: &Path) -> Vec<Shown> {
    let shown = |installed: Installed| Shown {
        allowed: glut::plugins::allowed(root, &installed.manifest.id),
        installed,
    };
    plugins.list().into_iter().map(shown).collect()
}

/// Plugin `id`'s page as it is now, or as it is after `event`; it runs with no session and reaches nothing through
/// Glut. One that breaks off is the page's fault.
pub fn page(plugins: &Plugins, id: &str, event: Option<&ui::Event>) -> Result<ui::Page, String> {
    catch_unwind(AssertUnwindSafe(|| match event {
        Some(event) => glut::plugins::handle(plugins, id, event),
        None => glut::plugins::page(plugins, id),
    }))
    .unwrap_or_else(|_| Err("it broke off".to_owned()))
}

/// What plugin `id` offers the model, a line each: nothing where it offers none.
pub fn tools(plugins: &Plugins, id: &str) -> Vec<String> {
    catch_unwind(AssertUnwindSafe(|| {
        glut::cli::plugin::tool_lines(plugins, id)
    }))
    .unwrap_or_default()
}

/// The latest `most` lines plugin `id` logged.
pub fn log_of(id: &str, most: usize) -> Vec<String> {
    let mut lines = glut::plugins::log();
    let its = format!("{id}:");
    lines.retain(|line| line.starts_with(&its));
    lines.split_off(lines.len().saturating_sub(most))
}

/// Whether it comes from a folder of this computer: such a one never updates itself.
pub fn from_folder(installed: &Installed) -> bool {
    matches!(installed.state.source, glut::plugins::Source::Folder { .. })
}

/// Whether the owner acts on a block of a page.
pub fn is_control(block: &ui::Block) -> bool {
    matches!(
        block,
        ui::Block::Button(_) | ui::Block::Switch(_) | ui::Block::Field(_) | ui::Block::Choice(_)
    )
}

/// Every field of `page` with its value as the owner sees it: what `typed` holds of it, else the page's.
pub fn fields_of(page: &ui::Page, typed: impl Fn(&str) -> Option<String>) -> Vec<(String, String)> {
    let fields = page.nodes.iter().filter_map(|node| match &node.block {
        ui::Block::Field(field) => Some(field),
        _ => None,
    });
    fields
        .map(|field| {
            let value = typed(&field.id).unwrap_or_else(|| field.value.clone());
            (field.id.clone(), value)
        })
        .collect()
}

/// Which blocks of `page` stand at its top, and which in each block, in the page's order.
pub fn tree_of(page: &ui::Page) -> (Vec<usize>, Vec<Vec<usize>>) {
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); page.nodes.len()];
    let mut roots = Vec::new();
    for (at, node) in page.nodes.iter().enumerate() {
        match node.parent.map(|parent| parent as usize) {
            Some(parent) if parent < at => children[parent].push(at),
            _ => roots.push(at),
        }
    }
    (roots, children)
}

/// A stranger's text on one line: cleaned, and its line breaks spaces.
pub fn one_line(text: &str) -> String {
    text::clean(text).replace(['\n', '\r'], " ")
}

/// `work` on a thread of its own — no task of the runtime's, so closing a window waits for no plugin and no
/// publisher —, then what it came to handed to `came`. Work that breaks off or never starts still comes back, as an
/// error.
pub fn beside<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    came: impl FnOnce(Result<T, String>) + Send + 'static,
) {
    let came = Arc::new(Mutex::new(Some(came)));
    let theirs = Arc::clone(&came);
    let started = std::thread::Builder::new()
        .name("glut-plugins".into())
        .spawn(move || {
            let done = catch_unwind(AssertUnwindSafe(work))
                .map_err(|_| "the plugins' work broke off".to_owned());
            if let Some(came) = taken(&theirs) {
                came(done);
            }
        });
    if let Err(err) = started
        && let Some(came) = taken(&came)
    {
        came(Err(format!("the plugins' work did not start: {err}")));
    }
}

fn taken<T>(slot: &Mutex<Option<T>>) -> Option<T> {
    slot.lock().unwrap_or_else(PoisonError::into_inner).take()
}

/// The plugin of Glut's own tests, for every surface's: `tools` and `call-tool`, and a page of one line.
#[cfg(any(test, feature = "testing"))]
pub mod testing {
    use std::path::{Path, PathBuf};

    /// A release folder of it in `dir`, at `version`, asking for `rights`.
    pub fn release(dir: &Path, version: &str, rights: &[&str]) -> PathBuf {
        use sha2::Digest as _;
        let wasm: &[u8] = include_bytes!("../../glut/tests/plugin.wasm");
        let release = dir.join(format!("release-{version}"));
        std::fs::create_dir_all(&release).expect("a folder");
        let manifest = serde_json::json!({
            "id": "test", "name": "Test", "version": version, "app": "glut", "interface": "0.1.0",
            "description": "Glut's test plugin", "author": "Axiomata", "rights": rights,
            "provides": [glut::plugins::TOOLS_HOOK, glut::plugins::CALL_HOOK],
            "sha256": format!("{:x}", sha2::Sha256::digest(wasm)),
        });
        std::fs::write(release.join("plugin.json"), manifest.to_string()).expect("written");
        std::fs::write(release.join("plugin.wasm"), wasm).expect("written");
        release
    }

    /// The plugin of the tests that reads documents, in `dir`, with `rights`: a "PDF" is text for it, its pages parted
    /// by form feeds. `!scan` on a page makes it one, `locked` as the whole of it asks for a password.
    pub fn reader(dir: &Path, rights: &[&str]) -> PathBuf {
        use glut::plugins::documents::{OPEN_HOOK, READ_HOOK, SHOW_HOOK};
        use sha2::Digest as _;
        let wasm: &[u8] = include_bytes!("../../glut/tests/reader.wasm");
        let release = dir.join("release-reader");
        std::fs::create_dir_all(&release).expect("a folder");
        let manifest = serde_json::json!({
            "id": "reader", "name": "Reader", "version": "0.1.0", "app": "glut", "interface": "0.1.2",
            "description": "Reads for Glut's tests", "author": "Axiomata", "rights": rights,
            "provides": [OPEN_HOOK, READ_HOOK, SHOW_HOOK],
            "sha256": format!("{:x}", sha2::Sha256::digest(wasm)),
        });
        std::fs::write(release.join("plugin.json"), manifest.to_string()).expect("written");
        std::fs::write(release.join("plugin.wasm"), wasm).expect("written");
        release
    }

    /// Has the session of `tools` read documents with that plugin, installed in `dir` with `rights`.
    pub fn reads(tools: &glut::Toolbox, dir: &Path, rights: &[&str]) {
        let root = dir.join("plugins");
        let release = reader(dir, rights);
        let plugins = super::open(root.clone()).expect("the plugins");
        let offer = plugins
            .fetch(&release.display().to_string())
            .expect("fetched");
        glut::cli::plugin::install_now(&plugins, &root, offer).expect("installed");
        let (readers, _) = glut::plugins::documents::Readers::of(plugins);
        let readers = readers.expect("it reads documents");
        tools.documents().read_by(std::sync::Arc::new(readers));
    }

    /// The plugin of the tests that draws, in `dir`: the language `boxes`, as a box of the ground's colour. `fail` it
    /// cannot draw.
    pub fn drawer(dir: &Path) -> PathBuf {
        use sha2::Digest as _;
        let wasm: &[u8] = include_bytes!("../../glut/tests/drawer.wasm");
        let release = dir.join("release-drawer");
        std::fs::create_dir_all(&release).expect("a folder");
        let manifest = serde_json::json!({
            "id": "drawer", "name": "Drawer", "version": "0.1.0", "app": "glut", "interface": "0.1.1",
            "description": "Draws for Glut's tests", "author": "Axiomata",
            "rights": [glut::plugins::DRAW, glut::plugins::FILES],
            "provides": [glut::plugins::DRAWS_HOOK, glut::plugins::DRAW_HOOK],
            "sha256": format!("{:x}", sha2::Sha256::digest(wasm)),
        });
        std::fs::write(release.join("plugin.json"), manifest.to_string()).expect("written");
        std::fs::write(release.join("plugin.wasm"), wasm).expect("written");
        release
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn a_plugin_is_listed_with_its_page_and_tools_and_work_that_breaks_off_comes_back() {
        let dir = std::env::temp_dir().join(format!("glut-app-plugins-{}", std::process::id()));
        glut::own::goes_with_the_test(&dir);
        let root = dir.join("plugins");
        let release = testing::release(&dir, "0.1.0", &["tool", "command", "files"]);
        let plugins = open(root.clone()).unwrap();
        assert!(list(&plugins, &root).is_empty());
        let offer = plugins.fetch(&release.display().to_string()).unwrap();
        glut::cli::plugin::install_now(&plugins, &root, offer).unwrap();
        glut::plugins::keep_allowed(&root, "test", &["Bash(make *)".to_owned()]).unwrap();
        let shown = list(&plugins, &root).remove(0);
        assert_eq!(shown.allowed, ["Bash(make *)"]);
        assert!(from_folder(&shown.installed));
        assert_eq!(page(&plugins, "test", None).unwrap().nodes.len(), 1);
        assert!(tools(&plugins, "test")[0].contains("plugin__test__echo: Returns the text"));
        std::fs::remove_dir_all(dir).ok();

        let (send, came) = mpsc::channel();
        let sent = send.clone();
        beside(|| 7, move |done| sent.send(done).unwrap());
        assert_eq!(came.recv().unwrap(), Ok(7));
        beside(|| panic!("broken"), move |done| send.send(done).unwrap());
        assert!(came.recv().unwrap().is_err());
    }

    #[test]
    fn a_page_keeps_its_order_and_what_was_typed() {
        let field = |id: &str| {
            ui::Block::Field(ui::Field {
                id: id.into(),
                label: "Name".into(),
                value: "kept".into(),
                placeholder: String::new(),
            })
        };
        let node = |parent, block| ui::Node { parent, block };
        let page = ui::Page {
            nodes: vec![
                node(None, ui::Block::Card("One".into())),
                node(Some(0), field("a")),
                node(None, ui::Block::Note("under it".into())),
                node(Some(0), field("b")),
            ],
        };
        let (roots, children) = tree_of(&page);
        assert_eq!((roots, children[0].clone()), (vec![0, 2], vec![1, 3]));
        let typed = |id: &str| (id == "b").then(|| "typed".to_owned());
        let fields = fields_of(&page, typed);
        let said = |id: &str, value: &str| (id.to_owned(), value.to_owned());
        assert_eq!(fields, [said("a", "kept"), said("b", "typed")]);
    }
}
