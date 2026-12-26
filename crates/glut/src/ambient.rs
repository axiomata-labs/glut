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

/// The user's home folder, as the environment names it.
pub fn home() -> Option<PathBuf> {
    std::env::var_os(HOME)
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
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
    axiomata_files::toolenv::tool_env_from(ambient, &search)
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
        assert!(home().is_some_and(|home| home.is_absolute()));
        assert!(!is(OsStr::new("PATHS"), "PATH"));
        assert_eq!(is(OsStr::new("Path"), "PATH"), cfg!(windows));
    }
}
