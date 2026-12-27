//! The programs Glut starts by their name for itself — `git` before every changing step, the editor, what opens a
//! link —, outside every sandbox: never one a command could have put there. A Glut started from an activated virtual
//! environment, or by `npm run`, has a folder of the project first on its `PATH`, and a command writes there
//! (security audit 2026-12-26). What a command itself starts is found as the owner has it: it runs in the sandbox.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::ambient;
use crate::paths::{self, Real as _};

/// Repositories that are installed programs, by where they lie: Homebrew's own places.
const INSTALLS: [&str; 3] = ["/opt/homebrew", "/usr/local", "/home/linuxbrew/.linuxbrew"];
/// The same in the home folder; `.pyenv` and all its likes beside them ([`is_install`]).
const HOME_INSTALLS: [&str; 7] = [
    ".asdf",
    ".fzf",
    ".homebrew",
    ".linuxbrew",
    ".nvm",
    ".sdkman",
    "homebrew",
];
/// Folders whose programs a command installs, by their names: a virtual environment, a package's own.
const INSTALLED: [&str; 3] = ["node_modules", ".venv", "venv"];

/// The folders the commands of this program's sessions write in, as far as any began.
static WORKED_IN: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// Remembers that commands write in `places`: no program of Glut's comes from there any more.
pub(crate) fn commands_write<'a>(places: impl IntoIterator<Item = &'a PathBuf>) {
    // `/` is where a program with a window begins: no folder anybody works in.
    let places = places.into_iter().filter(|place| place.parent().is_some());
    let mut known = WORKED_IN.lock().unwrap_or_else(PoisonError::into_inner);
    for place in places {
        if !known.contains(place) {
            known.insert(place.clone());
            known.extend(place.opened());
        }
    }
}

/// `name` to be started for Glut itself or for its owner, which works in `folder`: found, as are the programs it
/// starts, only where no command writes. One named by a path is that one, wherever it lies.
pub fn own(name: &str, folder: &Path) -> Command {
    let mut command = Command::new(named(name, folder));
    command.env("PATH", path(folder));
    if cfg!(windows) {
        command.env(ambient::NOT_FROM_HERE.0, ambient::NOT_FROM_HERE.1);
    }
    command
}

/// The program `name` as [`own`] starts it, by its full path.
pub fn named(name: &str, folder: &Path) -> PathBuf {
    if is_path(name) {
        return ambient::program(name);
    }
    find(name, folder).unwrap_or_else(|| nowhere().join(name))
}

/// Whether `name` says where the program lies.
fn is_path(name: &str) -> bool {
    name.contains('/') || cfg!(windows) && name.contains(['\\', ':'])
}

/// Where nothing lies: a program not found is named here, so that its start says there is none.
fn nowhere() -> PathBuf {
    if cfg!(windows) {
        ambient::system_program("glut-found-none")
    } else {
        "/var/empty".into()
    }
}

/// What is left where commands write every folder of the `PATH`: an empty one would mean the current folder.
fn systems() -> OsString {
    if cfg!(windows) {
        ambient::system_program("").into()
    } else {
        "/usr/bin:/bin".into()
    }
}

/// What opens a file or an address on this system.
#[cfg(unix)]
pub fn opener() -> Command {
    if cfg!(target_os = "macos") {
        return Command::new("/usr/bin/open");
    }
    own("xdg-open", &here())
}

/// The folder Glut runs in; `/` where that is gone.
pub fn here() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| "/".into())
}

/// Whether no command can have put `program` where it lies, nor a link that leads there: what Glut starts anew of its
/// own accord, itself among it, has to be such a one.
pub fn is_out_of_reach(program: &Path) -> bool {
    program.is_absolute() && !Written::by_commands(&here()).leads_there(program)
}

/// Where the program `name` lies outside every place a command writes, by itself and by what it is a link to; `None`
/// where there is none, or for a path.
pub fn find(name: &str, folder: &Path) -> Option<PathBuf> {
    if is_path(name) {
        return None;
    }
    let judged = judged(folder);
    let names = ambient::files_of(name);
    let files = judged.kept.iter();
    let mut files = files.flat_map(|dir| names.iter().map(move |name| dir.join(name)));
    files.find(|file| is_program(file) && !judged.written.leads_there(file))
}

/// The `PATH` for Glut's own programs: without the folders a command may write as it works in `folder`.
pub fn path(folder: &Path) -> OsString {
    std::env::join_paths(&judged(folder).kept)
        .ok()
        .filter(|path| !path.is_empty())
        .unwrap_or_else(systems)
}

/// How a server of the owner's starts that they named `command`, working beside `folder` with `path`: `None` as it is
/// named. By its name it is the first on the `path`, as ever, but not one a command could have put there: refused, and
/// why. One that lies outside of what commands write finds what it starts itself (`node` for `npx`) there as well.
pub(crate) fn server(command: &str, path: &OsStr, folder: &Path) -> Result<Option<Found>, String> {
    server_beside(command, path, &Written::by_commands(folder))
}

fn server_beside(command: &str, path: &OsStr, written: &Written) -> Result<Option<Found>, String> {
    let program = if is_path(command) {
        ambient::program(command)
    } else {
        let names = ambient::files_of(command);
        let dirs = std::env::split_paths(path);
        let dirs = dirs.filter(|dir| is_here(dir) && !paths::leads_elsewhere(dir));
        let mut files = dirs.flat_map(|dir| names.iter().map(move |name| dir.join(name)));
        match files.find(|file| is_program(file)) {
            Some(file) => file,
            None => return Ok(None),
        }
    };
    if program.is_absolute() && !written.leads_there(&program) {
        let kept = std::env::join_paths(written.kept(path)).unwrap_or_default();
        return Ok(Some(Found {
            program,
            path: if kept.is_empty() { systems() } else { kept },
        }));
    }
    if is_path(command) {
        return Ok(None);
    }
    Err(format!(
        "{command} is {} here, where commands write, and it would run outside the sandbox: name the program by its \
         full path if it is the one you mean",
        program.display()
    ))
}

/// A server's program, and the `PATH` it starts others from.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Found {
    pub program: PathBuf,
    pub path: OsString,
}

/// Each folder that stands in for one of a `PATH`, with that one.
#[cfg(unix)]
type HeldOut = Vec<(PathBuf, PathBuf)>;

/// `path` with an empty folder of `stand_ins` in the place of each that a command may write as it works in `folder`,
/// and which stands for which: for the owner's profile, which may put more around them. (On Windows Glut reads none.)
#[cfg(unix)]
pub(crate) fn held_out(
    path: &OsStr,
    folder: &Path,
    stand_ins: &Path,
) -> std::io::Result<(OsString, HeldOut)> {
    held_out_by(&Written::by_commands(folder), path, stand_ins)
}

#[cfg(unix)]
fn held_out_by(
    written: &Written,
    path: &OsStr,
    stand_ins: &Path,
) -> std::io::Result<(OsString, HeldOut)> {
    let mut held = Vec::new();
    let mut dirs = Vec::new();
    for dir in std::env::split_paths(path) {
        if dir.is_absolute() && written.leads(&dir).is_some() {
            dirs.push(dir);
            continue;
        }
        let stand_in = stand_ins.join(format!("path-{}", held.len()));
        std::fs::create_dir_all(&stand_in)?;
        dirs.push(stand_in.clone());
        held.push((stand_in, dir));
    }
    let path = std::env::join_paths(dirs).map_err(std::io::Error::other)?;
    Ok((path, held))
}

/// [`held_out`]'s folders back in their places.
#[cfg(unix)]
pub(crate) fn put_back(path: &OsStr, held: &[(PathBuf, PathBuf)]) -> OsString {
    let dirs = std::env::split_paths(path).map(|dir| {
        let own = held.iter().find(|(stand_in, _)| *stand_in == dir);
        own.map_or(dir, |(_, own)| own.clone())
    });
    std::env::join_paths(dirs).unwrap_or_else(|_| path.to_owned())
}

fn ambient_path() -> OsString {
    std::env::var_os("PATH").unwrap_or_default()
}

/// Whether the folder `dir` of a `PATH` may be looked for: not one that hangs on the folder Glut runs in, nor one of
/// another machine, where even that signs the user in. (A link to one is [`paths::Real::real`]'s to refuse.)
fn is_here(dir: &Path) -> bool {
    dir.is_absolute() && !paths::is_remote(&dir.to_string_lossy())
}

/// Whether `dir` is the top of a repository that is not another's (`/etc` of `root`'s): no command writes one of those.
#[cfg(unix)]
fn is_repository_of_the_users(dir: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let users = rustix::process::getuid().as_raw();
    dir.join(".git").exists() && dir.metadata().is_ok_and(|meta| meta.uid() == users)
}

/// The same: whose a folder is says little there, an administrator's are all the group's.
#[cfg(windows)]
fn is_repository_of_the_users(dir: &Path) -> bool {
    dir.join(".git").look().is_some()
}

#[cfg(unix)]
fn is_program(file: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::metadata(file)
        .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

/// Not followed: what the Store puts on the `PATH` (`wt.exe`) is a link only the system can follow.
#[cfg(windows)]
fn is_program(file: &Path) -> bool {
    file.symlink_metadata().is_ok_and(|meta| !meta.is_dir())
}

/// Where `path` really lies; one of the Store's programs ([`is_program`]) where its folder does.
fn lies(path: &Path) -> Option<PathBuf> {
    let real = path.real();
    if cfg!(windows)
        && real.is_err()
        && path.symlink_metadata().is_ok_and(|meta| !meta.is_symlink())
    {
        return Some(path.parent()?.real().ok()?.join(path.file_name()?));
    }
    real.ok()
}

/// How long what was found of the folders of the `PATH` stands. To look at each of them takes longer on Windows than
/// git itself, and one step asks git many times. A folder kept stays one meanwhile: no command writes there, nor where a
/// link on the way to it lies, and where one begins to the question is another ([`Asked`]). What the owner installs is
/// found that much later.
const STANDS: Duration = Duration::from_secs(10);

/// What was last found, for as long as it [stands](STANDS).
static JUDGED: Mutex<Vec<Arc<Judged>>> = Mutex::new(Vec::new());

/// All that says which folders are kept.
#[derive(PartialEq, Eq)]
struct Asked {
    folder: PathBuf,
    home: Option<PathBuf>,
    known: BTreeSet<PathBuf>,
    path: OsString,
}

struct Judged {
    asked: Asked,
    at: Instant,
    written: Written,
    kept: Vec<PathBuf>,
}

/// The folders of the `PATH` as commands that work in `folder` leave them.
fn judged(folder: &Path) -> Arc<Judged> {
    let asked = Asked {
        folder: folder.to_path_buf(),
        home: ambient::home(),
        known: known(),
        path: ambient_path(),
    };
    let stand = || JUDGED.lock().unwrap_or_else(PoisonError::into_inner);
    let mut before = stand();
    before.retain(|one| one.at.elapsed() < STANDS);
    if let Some(same) = before.iter().find(|one| one.asked == asked) {
        return Arc::clone(same);
    }
    drop(before);
    let at = Instant::now();
    let places = asked.known.iter().cloned().collect();
    let written = Written::over(folder, asked.home.as_deref(), places);
    let judged = Arc::new(Judged {
        kept: written.kept(&asked.path),
        written,
        at,
        asked,
    });
    stand().push(Arc::clone(&judged));
    judged
}

/// The folders the commands of this program's sessions write in by now.
fn known() -> BTreeSet<PathBuf> {
    let known = WORKED_IN.lock().unwrap_or_else(PoisonError::into_inner);
    known.clone()
}

/// Where commands write, or may have in a session before this one.
struct Written {
    /// Every place in which all is written, resolved.
    places: Vec<PathBuf>,
    /// The user's home, resolved.
    home: Option<PathBuf>,
    /// Repositories nobody works in, but for the home folder's.
    installs: Vec<PathBuf>,
}

impl Written {
    /// By commands that work in `folder`, and all that this program's sessions ran.
    fn by_commands(folder: &Path) -> Self {
        let known = known().into_iter().collect();
        Self::over(folder, ambient::home().as_deref(), known)
    }

    fn over(folder: &Path, home: Option<&Path>, mut places: Vec<PathBuf>) -> Self {
        let real = |path: &Path| path.opened().unwrap_or_else(|_| path.to_path_buf());
        let home = home.map(real);
        places.extend(crate::sandbox::places::always(home.as_deref()));
        if folder.parent().is_some() {
            places.push(real(folder));
        }
        Written {
            places,
            home,
            installs: INSTALLS.map(PathBuf::from).to_vec(),
        }
    }

    /// Whether a command may write at `path` (resolved): in one of the places, or in a project of the user's, by the
    /// repository around it — a session before this one may have worked there. The home folder itself is none.
    fn holds(&self, path: &Path) -> bool {
        let around = path.ancestors();
        let mut around = around.take_while(|dir| Some(*dir) != self.home.as_deref());
        self.places
            .iter()
            .any(|place| paths::is_within(path, place))
            || around.any(|dir| is_repository_of_the_users(dir) && !self.is_install(dir))
    }

    /// Whether the repository `top` is a tool the user installed, full of programs, and no project of theirs.
    fn is_install(&self, top: &Path) -> bool {
        let below = self.home.as_deref().map(|home| top.strip_prefix(home));
        let name = below.and_then(Result::ok).and_then(Path::to_str);
        let versions = |name: &str| {
            name.starts_with('.') && name.ends_with("env") && !is_path(name) && name != ".env"
        };
        name.is_some_and(|name| HOME_INSTALLS.contains(&name) || versions(name))
            || self.installs.iter().any(|install| install == top)
    }

    /// Whether `path` lies where a command writes, or leads there, or a link on its way does: what such a one names is
    /// the command's choice. So does what leads nowhere: a command may be the one to make it.
    fn leads_there(&self, path: &Path) -> bool {
        lies(path).is_none_or(|real| self.holds(&real)) || self.hangs_there(path)
    }

    /// Whether a link on the way along `path` lies where a command writes.
    fn hangs_there(&self, path: &Path) -> bool {
        let links = crate::sandbox::links::on_the_way(path);
        links.iter().any(|link| self.holds(link))
    }

    /// Where the folder `dir` of a `PATH` leads, where no command writes it nor installs its programs.
    fn leads(&self, dir: &Path) -> Option<PathBuf> {
        let real = dir.real().ok()?;
        let installed = real.components().any(|part| {
            let name = part.as_os_str().to_string_lossy();
            INSTALLED
                .iter()
                .any(|installed| paths::is_same_name(&name, installed))
        });
        let environment = real
            .parent()
            .is_some_and(|top| top.join("pyvenv.cfg").exists());
        let theirs = installed || environment || self.holds(&real) || self.hangs_there(dir);
        (!theirs).then_some(real)
    }

    /// The folders of `path` no command writes, each where it really lies: a link could be another's by the time a
    /// program is started from there.
    fn kept(&self, path: &OsStr) -> Vec<PathBuf> {
        let dirs = std::env::split_paths(path).filter(|dir| is_here(dir));
        let mut kept: Vec<PathBuf> = Vec::new();
        for real in dirs.filter_map(|dir| self.leads(&dir)) {
            if !kept.contains(&real) {
                kept.push(real);
            }
        }
        kept
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::own::link;
    use std::env::consts::EXE_SUFFIX;

    /// A folder for a test, not in the temporary one, which no program is taken from.
    fn top(name: &str) -> PathBuf {
        let top = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target")
            .join(format!("{name}-{}", std::process::id()));
        std::fs::create_dir_all(&top).unwrap();
        top.real().unwrap()
    }

    /// Makes a program at `at`, whose file is called as they are here, and says where it lies.
    fn program(at: PathBuf) -> PathBuf {
        let at = with_end(at);
        let system = if cfg!(windows) {
            ambient::system_program("where.exe")
        } else {
            "/bin/sh".into()
        };
        std::fs::copy(system, &at).unwrap();
        at
    }

    fn with_end(at: PathBuf) -> PathBuf {
        let mut at = at.into_os_string();
        at.push(EXE_SUFFIX);
        at.into()
    }

    /// [`Written::over`], where the repository these tests lie in is none.
    fn over(folder: &Path, home: Option<&Path>, places: Vec<PathBuf>) -> Written {
        let mut written = Written::over(folder, home, places);
        let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        written.installs.push(own.real().unwrap());
        written
    }

    fn joined(dirs: &[PathBuf]) -> OsString {
        std::env::join_paths(dirs).unwrap()
    }

    #[test]
    fn a_folder_a_command_writes_gives_glut_no_program() {
        let top = top("programs");
        let home = top.join("home");
        for dir in [
            ".local/bin",
            ".pyenv/.git",
            ".pyenv/bin",
            ".dotfiles/.git",
            ".dotfiles/bin",
            ".fzf/.git",
            ".fzf/bin",
            "site/.git",
            "site/env/bin",
            "plain/bin",
            "plain/venv/bin",
            "tools/node_modules/.bin",
            "env/bin",
            ".npm",
            ".cache/x/bin",
            "beside/bin",
        ] {
            std::fs::create_dir_all(home.join(dir)).unwrap();
        }
        let (system, disk) = (top.join("system/bin"), top.join("disk/site"));
        for dir in [&system, &disk.join(".git"), &disk.join("bin")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(home.join("env/pyvenv.cfg"), "").unwrap();
        let at =
            |dirs: &[&str]| -> Vec<PathBuf> { dirs.iter().map(|dir| home.join(dir)).collect() };
        let listed = at(&[
            "site/env/bin",
            "plain/bin",
            "plain/venv/bin",
            "tools/node_modules/.bin",
            "env/bin",
            "gone",
            ".npm",
            ".cache/x/bin",
            ".dotfiles/bin",
            "beside/bin",
            ".pyenv/bin",
            ".fzf/bin",
            ".local/bin",
        ]);
        // A project may lie on another disk.
        let disks = disk.join("bin");
        let around = ["bin".into(), PathBuf::new(), std::env::temp_dir(), disks];
        let listed: Vec<PathBuf> = listed
            .into_iter()
            .chain(around)
            .chain([system.clone(), system.clone()])
            .collect();
        let path = joined(&listed);
        let found =
            |folder: &Path| over(folder, Some(&home), vec![home.join("beside")]).kept(&path);
        let own = at(&[".pyenv/bin", ".fzf/bin", ".local/bin"]);
        let all = |more: &[PathBuf]| [more, &own, std::slice::from_ref(&system)].concat();
        assert_eq!(found(&home.join("plain")), all(&[]));
        // Whoever works in the home folder lets commands write it.
        assert_eq!(found(&home), std::slice::from_ref(&system));
        assert_eq!(found(Path::new("/")), all(&at(&["plain/bin"])));
        std::fs::remove_dir_all(top).unwrap();
    }

    /// A command puts a link in the place of a folder of the project that lies on the `PATH`: it leads out of the
    /// project, to where it wrote a program before.
    #[test]
    fn no_link_leads_glut_to_a_program_of_a_commands() {
        let top = top("programs-links");
        let home = top.join("home");
        let own = home.join(".local/bin");
        for dir in [
            ".npm",
            ".cache",
            "site/.venv",
            ".local/bin",
            "old/bin",
            "plain",
        ] {
            std::fs::create_dir_all(home.join(dir)).unwrap();
        }
        for at in [".npm/git", ".cache/git", "old/bin/git", "plain/git"] {
            program(home.join(at));
        }
        let written = over(&home.join("site"), Some(&home), vec![home.join("plain")]);
        for (at, to) in [("npm", ".npm"), ("cache", ".cache"), ("old", "old/bin")] {
            let there = home.join("site/.venv").join(at);
            link(home.join(to), &there).unwrap();
            assert_eq!(
                written.kept(there.as_os_str()),
                Vec::<PathBuf>::new(),
                "{at}"
            );
        }
        // One of the owner's leads on, and is named where it leads.
        link(&own, home.join("bin")).unwrap();
        assert_eq!(
            written.kept(home.join("bin").as_os_str()),
            std::slice::from_ref(&own)
        );
        // A program there that is a link to one a command writes is none either.
        for (name, to, theirs) in [
            ("a", "plain/git", true),
            ("b", "old/bin/git", false),
            ("c", "nowhere", true),
        ] {
            link(with_end(home.join(to)), own.join(name)).unwrap();
            assert_eq!(written.leads_there(&own.join(name)), theirs, "{name}");
        }
        std::fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn a_servers_program_is_the_first_of_its_name_and_none_of_a_commands() {
        let top = top("programs-servers");
        let (site, bin) = (top.join("site"), top.join("bin"));
        for dir in [&site.join(".venv/bin"), &bin] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let theirs = with_end(site.join(".venv").join("bin").join("npx"));
        for name in ["npx", "uvx"] {
            program(bin.join(name));
        }
        let path = joined(&[site.join(".venv").join("bin"), bin.clone()]);
        let own = |name: &str| Found {
            program: with_end(bin.join(name)),
            path: bin.clone().into(),
        };
        let written = over(&site, None, Vec::new());
        let start = |command: &str| server_beside(command, &path, &written);
        // What cannot be run stands in nobody's way; on Windows the name alone says whether it can.
        if cfg!(unix) {
            std::fs::write(&theirs, "").unwrap();
        }
        assert_eq!(start("npx"), Ok(Some(own("npx"))));
        program(site.join(".venv/bin/npx"));
        let why = start("npx").unwrap_err();
        assert!(why.contains(&*theirs.to_string_lossy()), "{why}");
        assert_eq!(start("uvx"), Ok(Some(own("uvx"))));
        // By a path it is the owner's word.
        assert_eq!(start(&theirs.to_string_lossy()), Ok(None));
        assert_eq!(start("./.venv/bin/npx"), Ok(None));
        assert_eq!(
            start(&bin.join("npx").to_string_lossy()),
            Ok(Some(own("npx")))
        );
        assert_eq!(start("no-such-program"), Ok(None));
        std::fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn what_was_found_stands_until_a_command_writes_elsewhere() {
        let top = top("programs-stand");
        let first = judged(&top);
        assert!(!Arc::ptr_eq(&first, &judged(&top.join("below"))));
        commands_write([&top.join("beside")]);
        assert!(!Arc::ptr_eq(&first, &judged(&top)));
        std::fs::remove_dir_all(top).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn what_was_held_out_of_a_path_comes_back_in_its_place() {
        let top = top("programs-held");
        let (site, bin) = (top.join("site"), top.join("bin"));
        for dir in [&site.join("a b/bin"), &bin] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let path = joined(&[site.join("a b/bin"), bin.clone(), site.join("gone")]);
        let written = over(&site, None, Vec::new());
        let (without, held) = held_out_by(&written, &path, &top.join("stand-ins")).unwrap();
        let dirs: Vec<PathBuf> = std::env::split_paths(&without).collect();
        assert!(
            dirs.iter()
                .all(|dir| dir.is_dir() && !dir.starts_with(&site))
        );
        assert_eq!(dirs[1], bin);
        // A profile puts its own before and behind.
        let more = joined(&[&[PathBuf::from("/x")], &dirs[..], &[PathBuf::from("/y")]].concat());
        let back: Vec<PathBuf> = std::env::split_paths(&put_back(&more, &held)).collect();
        assert_eq!(
            back,
            [
                "/x".into(),
                site.join("a b/bin"),
                bin,
                site.join("gone"),
                "/y".into()
            ]
        );
        std::fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn git_is_found() {
        let here = std::env::current_dir().unwrap();
        assert!(find("git", &here).is_some_and(|git| git.is_absolute()));
        assert!(own("git", &here).arg("--version").output().is_ok());
        let gone = own("no-such-program-of-anybodys", &here).output();
        assert_eq!(gone.unwrap_err().kind(), std::io::ErrorKind::NotFound);
        // One named by its path is that one, wherever it lies.
        assert_eq!(find("/bin/sh", &here), None);
        assert_eq!(own("./edit", &here).get_program(), "./edit");
        let told = |(key, _): (&OsStr, _)| ambient::is(key, ambient::NOT_FROM_HERE.0);
        assert_eq!(own("git", &here).get_envs().any(told), cfg!(windows));
        // As the owner calls it, though its file has another name.
        let system = if cfg!(windows) { "cmd" } else { "sh" };
        assert!(find(system, &here).is_some_and(|system| is_program(&system)));
    }
}
