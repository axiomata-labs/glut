//! PowerShell, in which a command runs on Windows: PowerShell 7 where it is installed, else the one that comes with
//! Windows (5.1).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

/// What is said before a command so that it prints in UTF-8, as Glut reads it: Windows' own takes the language's old
/// code page.
const IN_UTF8: &str = "[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false);";

/// Where PowerShell 7 lies below the owner's home as Scoop and .NET install it.
const IN_HOME: [&str; 2] = [
    r"scoop\apps\pwsh\current\pwsh.exe",
    r".dotnet\tools\pwsh.exe",
];

/// The program, by its full path, and only where an installer puts it: a folder on the `PATH` may be a project's, or
/// one every user of the machine writes into (`C:\Tools`).
pub fn program() -> &'static Path {
    static PROGRAM: LazyLock<PathBuf> = LazyLock::new(|| {
        let installed = std::env::var_os("ProgramFiles")
            .map(|programs| PathBuf::from(programs).join(r"PowerShell\7\pwsh.exe"));
        let home = crate::ambient::home();
        let own = IN_HOME
            .iter()
            .filter_map(|program| Some(home.as_ref()?.join(program)));
        installed
            .into_iter()
            .chain(own)
            .filter(|program| program.is_absolute())
            .find(|program| program.is_file())
            .unwrap_or_else(|| {
                crate::ambient::system_program(r"WindowsPowerShell\v1.0\powershell.exe")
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
