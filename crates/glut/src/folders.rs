//! Folders a run works in beside its own (T60c): the owner's word for one session or run — `glut run --folder`,
//! `/folder add` — never a skill's frontmatter or a project's `.glut/`. Inside such a folder everything holds as in
//! the working folder: the file tools reach it by its full path (`~/Vault/notes.md`), commands write there through the
//! gate and the sandbox, a snapshot records it before every change, and the masks apply.
//!
//! One [`Folders`] is shared by everything of a run that needs it — the file tools, the shell, the gate, the
//! snapshots — so a folder added while a session runs counts everywhere at its next call.

use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, RwLock};

use crate::paths::{self, Real as _, is_top};

/// Folders below the home folder no folder beside the run lies in: what runs as the owner outside every sandbox —
/// at the next login (`Library/LaunchAgents`), as an app loads (`Library`), as the shell or the editor starts
/// (`.config`, `.oh-my-zsh`), as a program on the `PATH` (`bin`, `.local/bin`), or as an app (`Applications`).
const HOME_RUNS: &[&str] = &[
    #[cfg(windows)]
    "AppData",
    // PowerShell runs what lies there each time it starts.
    #[cfg(windows)]
    "Documents/PowerShell",
    #[cfg(windows)]
    "Documents/WindowsPowerShell",
    #[cfg(windows)]
    "OneDrive/Documents/PowerShell",
    #[cfg(windows)]
    "OneDrive/Documents/WindowsPowerShell",
    #[cfg(windows)]
    "scoop",
    #[cfg(windows)]
    ".dotnet/tools",
    "Library",
    ".config",
    ".oh-my-zsh",
    "bin",
    ".local/bin",
    "Applications",
    // The language managers' programs, on the `PATH` of a shell even where Glut was started without it.
    ".cargo/bin",
    ".bun",
    ".deno",
    ".volta",
    ".nvm",
    ".pyenv",
    ".rbenv",
];

/// Where below [`HOME_RUNS`] a folder beside the run may lie all the same: the cloud drives' own folders (iCloud
/// Drive, where an Obsidian vault often is, and the file providers'), which hold documents, never what runs. On Windows
/// the folder for temporary files, which other systems keep elsewhere.
const HOME_DOCUMENTS: &[&str] = if cfg!(windows) {
    &["AppData/Local/Temp"]
} else {
    &["Library/Mobile Documents", "Library/CloudStorage"]
};

/// Folders no folder beside the run lies in anywhere: the system's and the programs' own.
#[cfg(not(windows))]
fn system_runs() -> Vec<PathBuf> {
    SYSTEM_RUNS.iter().map(PathBuf::from).collect()
}

/// Folders no folder beside the run lies in anywhere: the system's and the programs' own, where Windows usually has
/// them and where this one says it does.
#[cfg(windows)]
fn system_runs() -> Vec<PathBuf> {
    let usual = [
        r"C:\Windows",
        r"C:\Program Files",
        r"C:\Program Files (x86)",
        r"C:\ProgramData",
    ];
    let said = [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
    ];
    let said = said.iter().filter_map(std::env::var_os).map(PathBuf::from);
    usual.iter().map(PathBuf::from).chain(said).collect()
}

/// What [`system_runs`] names.
#[cfg(not(windows))]
const SYSTEM_RUNS: [&str; 10] = [
    "/System",
    "/Library",
    "/Applications",
    "/usr",
    "/bin",
    "/sbin",
    "/opt",
    "/etc",
    "/private/etc",
    "/cores",
];

/// One folder beside the run's own — made only by [`check`] outside this crate, so every one of them was checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    /// The folder, resolved.
    pub(crate) real: PathBuf,
    /// How the model, the rules and the owner see it: `~/…` below the home folder, else the full path.
    pub(crate) shown: String,
    /// Its repository's git folders, which a command may write except what makes git run code (as the working
    /// folder's, [`crate::sandbox::Policy`]).
    pub(crate) git_dirs: Vec<PathBuf>,
}

impl Folder {
    /// The folder, resolved.
    pub fn real(&self) -> &Path {
        &self.real
    }

    /// How the model, the rules and the owner see it.
    pub fn shown(&self) -> &str {
        &self.shown
    }
}

/// Why [`Folders::add`] did not add a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotAdded {
    /// It is one of them already.
    Known,
    /// It lies in one of them or holds one (shown): a command in the outer one could put a link where the inner one
    /// is, and the file tools would follow it.
    Overlaps(String),
}

/// The folders beside a run's own, shared by its tools (see the module).
#[derive(Debug, Clone, Default)]
pub struct Folders(Arc<RwLock<Vec<Folder>>>);

impl Folders {
    /// The folders as they stand now.
    pub fn list(&self) -> Vec<Folder> {
        self.0
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }

    /// Whether the run has no folder beside its own.
    pub fn is_empty(&self) -> bool {
        self.0
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .is_empty()
    }

    /// Adds `folder`.
    ///
    /// # Errors
    ///
    /// [`NotAdded`]: the folder is there already, or lies in one of them or holds one.
    pub fn add(&self, folder: Folder) -> Result<(), NotAdded> {
        let mut folders = self.0.write().unwrap_or_else(|poison| poison.into_inner());
        if folders.iter().any(|known| known.real == folder.real) {
            return Err(NotAdded::Known);
        }
        if let Some(known) = folders.iter().find(|known| {
            known.real.starts_with(&folder.real) || folder.real.starts_with(&known.real)
        }) {
            return Err(NotAdded::Overlaps(known.shown.clone()));
        }
        crate::programs::commands_write([&folder.real]);
        folders.push(folder);
        Ok(())
    }

    /// Takes away the folder `named` — as shown, by its full path, or as `/folder add` took it (`~/…`, or relative
    /// to `cwd`); the one taken, if there was one.
    pub fn remove(&self, named: &str, cwd: &Path, home: &Path) -> Option<Folder> {
        let named = paths::slashed(named.trim());
        let named = named.trim_end_matches('/');
        let home = &crate::permissions::settings::user_home_beside(home);
        let real = typed_path(named, cwd, home).opened().ok();
        let mut folders = self.0.write().unwrap_or_else(|poison| poison.into_inner());
        let at = folders.iter().position(|folder| {
            folder.shown == named
                || paths::text(&folder.real) == named
                || real.as_ref().is_some_and(|real| *real == folder.real)
        })?;
        Some(folders.remove(at))
    }

    /// The folder `path` lies in and the path inside it (empty for the folder itself), when `path` names one of
    /// them by its shown form or its full path — read by the names of its parts, `..` included; a link inside is
    /// left to the folder's guard. `None` for any other path.
    pub fn place(&self, path: &str) -> Option<(Folder, String)> {
        let folders = self.0.read().unwrap_or_else(|poison| poison.into_inner());
        place_in(&folders, path)
    }

    /// The path a command or a rule names, as the rules see it when it lies in one of the folders (`~/Vault/a.md`),
    /// else `None`.
    pub fn rule_path(&self, path: &str) -> Option<String> {
        self.place(path)
            .map(|(folder, inside)| joined(&folder.shown, &inside))
    }

    /// Where `path` (as the rules see it) is on disk, when it lies in one of the folders.
    pub fn full_path(&self, path: &str) -> Option<PathBuf> {
        self.place(path).map(|(folder, inside)| {
            if inside.is_empty() {
                folder.real
            } else {
                folder.real.join(inside)
            }
        })
    }

    /// The lines a prompt tells the model about the folders; empty without any.
    pub fn prompt(&self) -> String {
        let folders = self.list();
        if folders.is_empty() {
            return String::new();
        }
        let names: Vec<&str> = folders.iter().map(|folder| folder.shown.as_str()).collect();
        format!(
            "Extra folders (the owner gave them to this session; the file tools reach them by their full path as \
             written here, commands may write there too): {}",
            names.join(", ")
        )
    }
}

/// `inside` below `shown`, or `shown` alone.
fn joined(shown: &str, inside: &str) -> String {
    if inside.is_empty() {
        shown.to_owned()
    } else {
        format!("{shown}/{inside}")
    }
}

fn place_in(folders: &[Folder], path: &str) -> Option<(Folder, String)> {
    let path = path.trim();
    if !path.starts_with('~') && !paths::is_full(path) {
        return None;
    }
    let parts = lexical_parts(path)?;
    folders.iter().find_map(|folder| {
        let real = paths::text(&folder.real);
        [folder.shown.as_str(), real.as_str()]
            .into_iter()
            .find_map(|form| {
                let base = lexical_parts(form)?;
                let (begins, rest) = parts.split_at_checked(base.len())?;
                let is_in = begins
                    .iter()
                    .zip(&base)
                    .all(|(one, other)| paths::is_same_name(one, other));
                is_in.then(|| (folder.clone(), rest.join("/")))
            })
    })
}

/// The parts of a full path (`/`, its drive or `~` first) by their names, `.` and `..` resolved; `None` when it climbs
/// above its start, or leads to wherever a drive stands (`C:notes`).
fn lexical_parts(path: &str) -> Option<Vec<String>> {
    let path = paths::slashed(path);
    let (lead, rest) = match path.strip_prefix('~') {
        Some(rest) => ("~".into(), rest),
        None => paths::drive(&path),
    };
    if !rest.is_empty() && !rest.starts_with('/') {
        return None;
    }
    let mut parts = vec![lead];
    for name in rest.split('/') {
        match name {
            "" | "." => {}
            ".." if parts.len() == 1 => return None,
            ".." => {
                parts.pop();
            }
            name => parts.push(name.to_owned()),
        }
    }
    Some(parts)
}

/// What the owner typed as a path: `~` the home folder, a relative path below `cwd`.
fn typed_path(typed: &str, cwd: &Path, home: &Path) -> PathBuf {
    match paths::slashed(typed).strip_prefix('~') {
        Some("") => home.to_path_buf(),
        Some(rest) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        _ => cwd.join(typed),
    }
}

/// `typed` as a folder beside the run in `cwd`, or why it cannot be one: it must exist and be a folder; refused are
/// `/`, the home folder and every folder above it, a folder holding the working folder or inside it, one inside or
/// holding a place no command reads ([`crate::sandbox::secrets`] and the owner's `deny_read`), one inside a protected
/// folder (`.git`, `.glut`, …), one reaching a place whose files run as programs ([`HOME_RUNS`] but the cloud drives,
/// [`system_runs`], the `PATH`), and a name with a control character. `~/…` is below `home`, a relative path below
/// `cwd`.
///
/// # Errors
///
/// Why the folder is refused, for the owner to read.
pub fn check(
    typed: &str,
    cwd: &Path,
    home: &Path,
    deny_read: &[PathBuf],
) -> Result<Folder, String> {
    // `~` and the places whose files run are the user's, also where Glut's own home is moved.
    let home = &crate::permissions::settings::user_home_beside(home);
    // A blank at its end belongs to a name only where such a folder is there.
    let typed = match typed_path(typed, cwd, home).is_dir() {
        true => typed,
        false => typed.trim(),
    };
    if typed.trim().is_empty() {
        return Err("name a folder".into());
    }
    let real = typed_path(typed, cwd, home)
        .opened()
        .map_err(|err| not_there(typed, &err))?;
    if !real.is_dir() {
        return Err(format!("{typed} is no folder"));
    }
    let home = home.opened().unwrap_or_else(|_| home.to_path_buf());
    let cwd = cwd.opened().unwrap_or_else(|_| cwd.to_path_buf());
    if is_top(&real) || home.starts_with(&real) {
        return Err(format!(
            "{typed} holds the home folder: name a folder inside it"
        ));
    }
    if cwd.starts_with(&real) {
        return Err(format!("{typed} holds the working folder"));
    }
    // Said with where the run already reaches it: a Glut started in the home folder has every folder of it.
    if let Ok(inside) = real.strip_prefix(&cwd) {
        return Err(format!(
            "{typed} lies in the working folder {} already: the run reaches it as {}/…",
            paths::short(&cwd, Some(&home)),
            paths::text(inside)
        ));
    }
    refuse_reached(typed, &real, &home, deny_read)?;
    let shown = paths::short(&real, Some(&home));
    // Its name goes into the model's prompt and onto the screen as it is.
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
    };
    if shown.chars().any(hidden) {
        return Err(format!(
            "{typed}: a folder whose name holds a control, bidi or zero-width character"
        ));
    }
    Ok(Folder {
        git_dirs: crate::sandbox::git_dirs(&real),
        real,
        shown,
    })
}

/// Where `typed` lies, from `cwd` and for the owner of `home`, to be kept and opened again ([`check_kept`]); `None`
/// where nothing does, or for a name that is no text.
pub(crate) fn resolved(typed: &str, cwd: &Path, home: &Path) -> Option<String> {
    let home = crate::permissions::settings::user_home_beside(home);
    let real = typed_path(typed.trim(), cwd, &home).opened().ok()?;
    real.to_str().map(str::to_owned)
}

/// Whether the folder at `kept`, a full path Glut wrote down once it was resolved, is still the one it was. A command
/// of another session may have put a link in its place or in that of a folder around it, and whoever went on there
/// would open what the link names to commands. The system's own links (`/tmp`, a `/home` elsewhere) are none of theirs.
/// One that is gone is for whoever opens it to say.
///
/// # Errors
///
/// Where it leads now, for the owner to read.
pub fn still(kept: &Path) -> Result<(), String> {
    let links = crate::sandbox::links::on_the_way(kept);
    if links.iter().all(|link| is_the_systems(link)) {
        return Ok(());
    }
    let there = || paths::leads_elsewhere(kept).then_some("another machine");
    let leads = kept
        .real()
        .unwrap_or_else(|_| there().unwrap_or("nowhere").into());
    Err(format!(
        "{} leads to {} by now, and a command could have made that link: if it is yours, open the folder it leads to",
        kept.display(),
        leads.display()
    ))
}

/// Whether the system made the link at `link`, and no command could.
#[cfg(unix)]
fn is_the_systems(link: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let users = rustix::process::getuid().as_raw();
    users != 0 && link.symlink_metadata().is_ok_and(|meta| meta.uid() == 0)
}

/// None is told for the system's there: a folder is kept by where it really lies, past its own.
#[cfg(windows)]
fn is_the_systems(_link: &Path) -> bool {
    false
}

/// [`check`] for a folder kept from before, by the form [`Folder::shown`] gave it: refused too where it is not the
/// folder it was ([`still`]).
///
/// # Errors
///
/// Why the folder is refused, for the owner to read.
pub fn check_kept(
    kept: &str,
    cwd: &Path,
    home: &Path,
    deny_read: &[PathBuf],
) -> Result<Folder, String> {
    let users = crate::permissions::settings::user_home_beside(home);
    // The home folder itself may be reached through a link.
    let users = users.opened().unwrap_or(users);
    still(&typed_path(kept, cwd, &users))?;
    check(kept, cwd, home, deny_read)
}

/// `typed` as the folder an unattended run works in (T60b, a plan's own): it must exist and be a folder; refused are
/// `/`, the home folder and every folder above it, and — as for a folder beside a run — one inside or holding a place
/// no command reads, one inside a protected folder, and one reaching a place whose files run as programs: what its
/// commands write there would run later outside the sandbox, with nobody there to see it.
///
/// # Errors
///
/// Why the folder is refused, for the owner to read.
pub fn check_working(typed: &Path, home: &Path, deny_read: &[PathBuf]) -> Result<PathBuf, String> {
    let shown = typed.display().to_string();
    let home = &crate::permissions::settings::user_home_beside(home);
    let real = typed.opened().map_err(|err| not_there(&shown, &err))?;
    if !real.is_dir() {
        return Err(format!("{shown} is no folder"));
    }
    let home = home.opened().unwrap_or_else(|_| home.to_path_buf());
    if is_top(&real) || home.starts_with(&real) {
        return Err(format!(
            "{shown} holds the home folder: name a folder inside it"
        ));
    }
    refuse_reached(&shown, &real, &home, deny_read)?;
    Ok(real)
}

/// Why the folder typed as `typed` could not be found.
fn not_there(typed: &str, err: &std::io::Error) -> String {
    match err.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory => {
            format!("there is no folder {typed}")
        }
        _ => format!("{typed}: {err}"),
    }
}

/// Why `real` (typed as `typed`) reaches a place no run's folder may: a secret, a place whose files run as programs, a
/// protected folder.
fn refuse_reached(
    typed: &str,
    real: &Path,
    home: &Path,
    deny_read: &[PathBuf],
) -> Result<(), String> {
    let secrets = crate::sandbox::secrets(home, deny_read);
    if let Some(secret) = secrets
        .iter()
        .find(|secret| real.starts_with(secret) || secret.starts_with(real))
    {
        return Err(format!(
            "{typed} reaches {}, which no command reads",
            secret.display()
        ));
    }
    let resolved = |path: PathBuf| path.opened().unwrap_or(path);
    // The places whose files run, below the user's home and below Glut's where that is moved: a plan's launchd and
    // systemd files lie in Glut's.
    let homes: Vec<PathBuf> = std::iter::once(home.to_path_buf())
        .chain(crate::sandbox::moved_glut_home(home))
        .collect();
    let runs: Vec<PathBuf> = homes
        .iter()
        .filter(|home| {
            !HOME_DOCUMENTS
                .iter()
                .any(|rel| real.starts_with(resolved(home.join(rel))))
        })
        .flat_map(|home| HOME_RUNS.iter().map(move |rel| home.join(rel)))
        .collect();
    let runs = runs.into_iter().chain(system_runs()).map(resolved);
    // A folder on the `PATH`, or one holding a folder on it: what is written there runs as a command.
    let on_path = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter(|dir| dir.is_absolute())
        .map(resolved)
        .filter(|dir| real.starts_with(dir) || dir.starts_with(real));
    if let Some(place) = runs
        .filter(|place| real.starts_with(place) || place.starts_with(real))
        .chain(on_path)
        .next()
    {
        return Err(format!(
            "{typed} reaches {}, whose files run as programs: never a folder beside the run",
            place.display()
        ));
    }
    let protected = real.components().any(|component| match component {
        Component::Normal(name) => {
            let name = crate::sandbox::folded(&name.to_string_lossy());
            crate::tools::files::PROTECTED_DIRS.contains(&name.as_str())
        }
        _ => false,
    });
    if protected {
        return Err(format!(
            "{typed} lies in a protected folder (.git, .glut, …), which the run never writes"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder for a test, resolved.
    fn temp(name: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "glut-folders-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        crate::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.real().unwrap()
    }

    #[test]
    fn a_folder_is_checked_against_the_places_it_must_not_reach() {
        let home = temp("home");
        let cwd = home.join("work");
        let vault = home.join("Vault");
        for dir in [&cwd, &vault, &home.join(".ssh"), &home.join("Vault/.git")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::create_dir_all(cwd.join("inner")).unwrap();
        // An iCloud Drive folder holds documents, the rest of the Library what runs; so does the temporary one below
        // what Windows' programs keep.
        let notes = Path::new(HOME_DOCUMENTS[0]).join("iCloud~md~obsidian/Notes");
        let notes = notes.to_str().unwrap();
        for dir in [
            "Library/LaunchAgents",
            notes,
            ".config/nvim",
            "Projects/app",
            "Vault/.glut",
        ] {
            std::fs::create_dir_all(home.join(dir)).unwrap();
        }
        let folder = check("~/Vault", &cwd, &home, &[]).unwrap();
        assert_eq!(folder.shown, "~/Vault");
        assert_eq!(folder.real, vault);
        assert_eq!(check("../Vault/", &cwd, &home, &[]).unwrap().real, vault);
        assert!(check(&format!("~/{notes}"), &cwd, &home, &[]).is_ok());
        for refused in [
            "/",
            "~",
            "~/.ssh",
            "~/Vault/.git",
            "~/Library/LaunchAgents",
            "~/Library",
            "~/.config/nvim",
            "~/Vault/.glut",
            "..",
            "/usr/local",
            "/Library",
            "/private/etc",
            "inner",
            "~/missing",
            "",
        ] {
            assert!(check(refused, &cwd, &home, &[]).is_err(), "{refused}");
        }
        // The owner's own secrets count like Glut's: inside one, or one inside.
        assert!(check("~/Vault", &cwd, &home, &[vault.join("keys")]).is_err());
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Kept from an earlier session, a folder is opened again only as the one it was.
    #[test]
    fn a_folder_kept_from_before_is_no_link_by_now() {
        let base = temp("kept").real().unwrap();
        let home = base.join("home");
        let work = home.join("work");
        for made in ["work/sub", "Documents/sub", "beside"] {
            std::fs::create_dir_all(home.join(made)).unwrap();
        }
        let kept = work.join("sub");
        assert_eq!(still(&kept), Ok(()));
        assert_eq!(still(&home.join("gone")), Ok(()));
        // The home folder itself may be reached through a link.
        crate::own::link(&home, base.join("me")).unwrap();
        let me = base.join("me");
        let shown = |dir: &str| check(dir, &work, &me, &[]).unwrap().shown().to_owned();
        assert_eq!(shown("~/beside"), "~/beside");
        assert!(check_kept("~/beside", &work, &me, &[]).is_ok());
        assert_eq!(
            resolved("sub", &work, &home).as_deref(),
            Some(&*kept.to_string_lossy())
        );
        std::fs::rename(home.join("beside"), home.join("moved")).unwrap();
        std::fs::remove_dir_all(&work).unwrap();
        for (at, to) in [("beside", "Documents"), ("work", "Documents")] {
            crate::own::link(home.join(to), home.join(at)).unwrap();
        }
        let why = still(&kept).unwrap_err();
        assert!(paths::slashed(&why).contains("Documents/sub"), "{why}");
        assert!(check_kept("~/beside", &home.join("moved"), &me, &[]).is_err());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn a_folder_is_taken_away_as_it_was_added() {
        let home = temp("away");
        let cwd = home.join("work");
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::create_dir_all(home.join("Vault")).unwrap();
        let folders = Folders::default();
        folders
            .add(check("../Vault", &cwd, &home, &[]).unwrap())
            .unwrap();
        assert!(folders.remove("../Vault", &cwd, &home).is_some());
        assert!(folders.is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_path_is_placed_by_its_shown_form_or_its_full_path() {
        let folders = Folders::default();
        let folder = |real: &str| Folder {
            real: PathBuf::from(real),
            shown: real.replace("/Users/o", "~"),
            git_dirs: Vec::new(),
        };
        assert_eq!(folders.add(folder("/Users/o/Vault")), Ok(()));
        assert_eq!(folders.add(folder("/Users/o/Vault")), Err(NotAdded::Known));
        for nested in ["/Users/o/Vault/sub", "/Users/o"] {
            assert_eq!(
                folders.add(folder(nested)),
                Err(NotAdded::Overlaps("~/Vault".into())),
                "{nested}"
            );
        }
        let place = |path: &str| folders.place(path).map(|(_, inside)| inside);
        assert_eq!(place("~/Vault/notes/a.md").as_deref(), Some("notes/a.md"));
        assert_eq!(place("/Users/o/Vault/./a.md").as_deref(), Some("a.md"));
        assert_eq!(place("~/Vault").as_deref(), Some(""));
        assert_eq!(
            folders.rule_path("/Users/o/Vault/b").as_deref(),
            Some("~/Vault/b")
        );
        for outside in [
            "~/Vault/../.ssh/id",
            "~/Vaults/a",
            "Vault/a",
            "~x/Vault",
            "/Users/o",
        ] {
            assert_eq!(place(outside), None, "{outside}");
        }
        assert!(folders.prompt().contains("~/Vault"));
        assert_eq!(
            folders
                .remove("~/Vault/", Path::new("/w"), Path::new("/Users/o"))
                .map(|folder| folder.shown)
                .as_deref(),
            Some("~/Vault")
        );
        assert!(folders.is_empty() && folders.prompt().is_empty());
    }
}
