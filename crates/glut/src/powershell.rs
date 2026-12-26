//! PowerShell, in which a command runs on Windows: PowerShell 7 where it is installed, else the one that comes with
//! Windows (5.1).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

/// What is said before a command so that it prints in UTF-8, as Glut reads it: Windows' own takes the language's old
/// code page.
const IN_UTF8: &str = "[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false);";

/// The program, by its full path: nothing a folder of the project's could put in its place.
pub fn program() -> &'static Path {
    static PROGRAM: LazyLock<PathBuf> = LazyLock::new(|| {
        let installed = std::env::var_os("ProgramFiles").map(|programs| {
            PathBuf::from(programs)
                .join("PowerShell")
                .join("7")
                .join("pwsh.exe")
        });
        let path = std::env::var_os("PATH").unwrap_or_default();
        let on_path = std::env::split_paths(&path)
            .filter(|folder| folder.is_absolute())
            .map(|folder| folder.join("pwsh.exe"));
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        installed
            .into_iter()
            .chain(on_path)
            .find(|program| program.is_file())
            .unwrap_or_else(|| {
                PathBuf::from(windows).join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
            })
    });
    &PROGRAM
}

/// `text` as a command of its own, without the owner's profile and with nobody to ask, its words in UTF-8.
pub fn command(text: &str) -> Command {
    let mut command = Command::new(program());
    command
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!("{IN_UTF8}{text}"));
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_runs_as_it_was_written_and_prints_in_utf8() {
        let said = command(r#"Write-Output "ä 'b' $(1 + 1)"; Write-Output 'c "d" \'"#).output();
        let said = said.unwrap();
        assert_eq!(
            String::from_utf8(said.stdout)
                .unwrap()
                .lines()
                .collect::<Vec<_>>(),
            ["ä 'b' 2", r#"c "d" \"#]
        );
        assert!(
            !command("Get-Item nothing-here")
                .output()
                .unwrap()
                .status
                .success()
        );
    }
}
