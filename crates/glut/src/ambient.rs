//! What Glut takes from the environment it was started in, each system's names behind one.

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;
use std::process::Command;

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
    let search: Vec<PathBuf> = ambient
        .iter()
        .find(|(key, _)| is(key, "PATH"))
        .map(|(_, value)| std::env::split_paths(value).collect())
        .unwrap_or_default();
    let mut env = axiomata_files::toolenv::tool_env_from(ambient, &search);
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
        assert!(home().is_some_and(|home| home.is_absolute()));
        assert!(!is(OsStr::new("PATHS"), "PATH"));
        assert_eq!(is(OsStr::new("Path"), "PATH"), cfg!(windows));
    }
}
