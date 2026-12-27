//! What Glut takes from the environment it was started in, each system's names behind one.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::paths::leads_elsewhere;

/// The variable that names the user's home folder.
pub const HOME: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };

/// What a program on Windows does not start, or finds none of its folders, without. Unix has no such thing.
const NEEDED: &[&str] = if cfg!(windows) {
    &[
        "SystemRoot",
        "SystemDrive",
        "windir",
        "ComSpec",
        "PATHEXT",
        "TEMP",
        "TMP",
        "APPDATA",
        "LOCALAPPDATA",
        "ProgramData",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "PROCESSOR_ARCHITECTURE",
        "NUMBER_OF_PROCESSORS",
        "USERNAME",
    ]
} else {
    &["TMPDIR"]
};

/// What keeps Windows from starting a program out of the folder it is asked in: `cmd`, and every `.cmd` with it, looks
/// there before it looks anywhere else, so a `node.cmd` in a project would run in the place of the user's own.
pub const NOT_FROM_HERE: (&str, &str) = ("NoDefaultCurrentDirectoryInExePath", "1");

/// Where the user moved what a tool keeps in their home folder, beside what `axiomata-files` knows: a tool that is not
/// told looks where nothing is.
const MOVED: [&str; 4] = [
    "GOMODCACHE",
    "NUGET_PACKAGES",
    "DOTNET_CLI_HOME",
    "CURL_HOME",
];

/// The user's home folder, as the environment names it.
pub fn home() -> Option<PathBuf> {
    std::env::var_os(HOME)
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

/// Windows' own program `name` (`schtasks.exe`, or one in a folder below) by its full path: one of that name in a
/// project or on the `PATH` is another.
pub fn system_program(name: &str) -> PathBuf {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(windows).join("System32").join(name)
}

/// What the files of programs end in that Windows starts by a name without it, in the order it looks for them.
const PROGRAM_ENDS: [&str; 4] = [".com", ".exe", ".bat", ".cmd"];

/// The program the owner calls `name`, to be started. Unix finds it by its name; Windows would find an `.exe` alone,
/// and there npm's programs (`npx`) and an editor's command (`code`) are a `.cmd`.
pub fn program(name: &str) -> PathBuf {
    program_on(name, std::env::var_os("PATH").as_deref())
}

/// [`program`] for one that starts with a `PATH` of its own, which says where it lies.
pub fn program_on(name: &str, path: Option<&OsStr>) -> PathBuf {
    let found = cfg!(windows).then(|| find_on(name, path)).flatten();
    found.unwrap_or_else(|| name.into())
}

/// Where the program the owner calls `name` lies, on the `PATH` or by a path of its own; `None` where there is none.
pub fn find_program(name: &str) -> Option<PathBuf> {
    find_on(name, std::env::var_os("PATH").as_deref())
}

fn find_on(name: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    let folders: Vec<PathBuf> = std::env::split_paths(path.unwrap_or_default()).collect();
    let ends: &[&str] = if cfg!(windows) { &PROGRAM_ENDS } else { &[] };
    program_in(&folders, name, ends)
}

/// What the file of the program the owner calls `name` may be called here, in the order the system looks for them.
pub(crate) fn files_of(name: &str) -> Vec<String> {
    files_ending(name, if cfg!(windows) { &PROGRAM_ENDS } else { &[] })
}

fn files_ending(name: &str, ends: &[&str]) -> Vec<String> {
    let lower = name.to_ascii_lowercase();
    if ends.is_empty() || ends.iter().any(|end| lower.ends_with(end)) {
        return vec![name.to_owned()];
    }
    ends.iter().map(|end| format!("{name}{end}")).collect()
}

/// The first program called `name` in `folders`, its file ending in one of `ends` where there are any. No folder is
/// looked at that hangs on the one Glut runs in, or lies on another machine, by its name or by a link on the way.
fn program_in(folders: &[PathBuf], name: &str, ends: &[&str]) -> Option<PathBuf> {
    let names = files_ending(name, ends);
    let named_by_path = Path::new(name).components().count() > 1;
    let here = [PathBuf::new()];
    if named_by_path && Path::new(name).parent().is_some_and(leads_elsewhere) {
        return None;
    }
    let folders = if named_by_path { &here } else { folders };
    folders
        .iter()
        .filter(|folder| named_by_path || folder.is_absolute() && !leads_elsewhere(folder))
        .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
        .filter(|file| !crate::paths::is_remote(&file.to_string_lossy()))
        .find(|file| {
            if cfg!(windows) {
                // Not followed: what the Store puts there (`python.exe`) is a link only the system can follow.
                file.symlink_metadata().is_ok_and(|meta| !meta.is_dir())
            } else {
                file.is_file()
            }
        })
}

/// Whether `key` is the variable `name`: Windows tells two apart by more than their case.
pub fn is(key: &OsStr, name: &str) -> bool {
    if cfg!(windows) {
        key.eq_ignore_ascii_case(name)
    } else {
        key == name
    }
}

/// What of the environment `ambient` a command, a server or a tool gets: no key of Glut's or the owner's.
pub(crate) fn for_tools(ambient: Vec<(OsString, OsString)>) -> Vec<(OsString, OsString)> {
    let moved = ambient
        .iter()
        .filter(|(key, _)| MOVED.iter().any(|name| is(key, name)));
    let moved: Vec<_> = moved.cloned().collect();
    let search: Vec<PathBuf> = ambient
        .iter()
        .find(|(key, _)| is(key, "PATH"))
        .map(|(_, value)| std::env::split_paths(value).collect())
        .unwrap_or_default();
    let mut env = axiomata_files::toolenv::tool_env_from(ambient, &search);
    env.extend(moved);
    if cfg!(windows) {
        let (name, on) = NOT_FROM_HERE;
        env.retain(|(key, _)| !is(key, name));
        env.push((name.into(), on.into()));
    }
    env
}

/// The home folder `env` names, where that is a full path.
pub(crate) fn home_in(env: &[(OsString, OsString)]) -> Option<PathBuf> {
    env.iter()
        .find(|(key, _)| is(key, HOME))
        .map(|(_, value)| PathBuf::from(value))
        .filter(|home| home.is_absolute())
}

/// Clears the environment of `command` but for where programs and the user's folders are.
pub(crate) fn clear(command: &mut Command) {
    command.env_clear();
    for name in ["PATH", HOME].iter().chain(NEEDED) {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    if cfg!(windows) {
        command.env(NOT_FROM_HERE.0, NOT_FROM_HERE.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_found_by_the_name_the_owner_calls_it() {
        let dir = std::env::temp_dir().join(format!("glut-program-{}", std::process::id()));
        crate::own::goes_with_the_test(&dir);
        let (one, two) = (dir.join("one"), dir.join("two"));
        std::fs::create_dir_all(one.join("npx.exe")).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        // VS Code puts a script for Unix beside its own for Windows.
        for file in ["code", "code.cmd", "npx.cmd", "node.exe", "node.cmd"] {
            std::fs::write(two.join(file), "").unwrap();
        }
        let folders = ["".into(), "two".into(), one, two.clone()];
        let found = |name: &str| program_in(&folders, name, &PROGRAM_ENDS);
        assert_eq!(found("code"), Some(two.join("code.cmd")));
        assert_eq!(found("npx"), Some(two.join("npx.cmd")));
        assert_eq!(found("node"), Some(two.join("node.exe")));
        assert_eq!(found("node.cmd"), Some(two.join("node.cmd")));
        assert_eq!(found("vim"), None);
        let by_path = two.join("npx");
        assert_eq!(found(&by_path.to_string_lossy()), Some(two.join("npx.cmd")));
        assert_eq!(program_in(&folders, "code", &[]), Some(two.join("code")));
        std::fs::remove_dir_all(dir).unwrap();

        assert_eq!(program("no-such-program"), PathBuf::from("no-such-program"));
        let system = if cfg!(windows) { "cmd" } else { "sh" };
        assert!(find_program(system).is_some_and(|program| program.is_absolute()));
    }

    #[test]
    fn a_cleared_environment_still_says_where_things_are() {
        let mut command = Command::new("x");
        command.env("GLUT_TEST_KEY", "1");
        clear(&mut command);
        let kept: Vec<_> = command.get_envs().map(|(key, _)| key.to_owned()).collect();
        assert!(kept.iter().any(|key| is(key, "PATH")) && kept.iter().any(|key| is(key, HOME)));
        assert!(!kept.iter().any(|key| is(key, "GLUT_TEST_KEY")));
        assert_eq!(
            kept.iter().any(|key| is(key, NOT_FROM_HERE.0)),
            cfg!(windows)
        );
        let off = (
            OsString::from("nodefaultcurrentdirectoryinexepath"),
            "".into(),
        );
        let told: Vec<_> = for_tools(vec![off])
            .into_iter()
            .filter(|(key, _)| cfg!(windows) && is(key, NOT_FROM_HERE.0))
            .map(|(_, value)| value)
            .collect();
        assert_eq!(
            told.first().is_some_and(|value| value == "1"),
            cfg!(windows)
        );
        assert!(told.len() < 2);
        let moved = [("NUGET_PACKAGES", "feeds"), ("NUGET_API_KEY", "secret")];
        let told = for_tools(
            moved
                .map(|(name, value)| (name.into(), value.into()))
                .into(),
        );
        let has = |name: &str| told.iter().any(|(key, _)| is(key, name));
        assert!(has("NUGET_PACKAGES") && !has("NUGET_API_KEY"));
        assert!(home().is_some_and(|home| home.is_absolute()));
        assert!(!is(OsStr::new("PATHS"), "PATH"));
        assert_eq!(is(OsStr::new("Path"), "PATH"), cfg!(windows));
    }
}
