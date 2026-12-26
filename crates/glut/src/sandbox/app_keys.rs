//! Where Windows' apps keep the key to what they lock (a browser's cookies, an editor's sign-ins), whatever their name.
//! macOS keeps such keys in the Keychain, which asks who wants one; Windows opens them for every program of the user
//! (DPAPI), one in the sandbox too (measured 2026-12-26). So the file with the key is closed to every command.

use std::path::{Path, PathBuf};

/// The file every app built on Chromium (Electron, WebView2) keeps its key in.
const KEY: &str = "Local State";
/// Where it lies in an app's own folder.
const BELOW_AN_APP: [&str; 3] = ["", "User Data", "EBWebView"];
/// A Linux distribution's whole disk, the home folder in it and its keys too.
const LINUX_DISK: &str = "LocalState/ext4.vhdx";

/// The files with keys, and the disks of WSL's distributions, that lie in the home folder `home` now.
pub(super) fn in_home(home: &Path) -> Vec<PathBuf> {
    let [roaming, local] = ["Roaming", "Local"].map(|part| home.join("AppData").join(part));
    let packages = below(&local.join("Packages"));
    // A Store app has folders of its own in the place of the two.
    let of_packages = packages
        .iter()
        .flat_map(|package| ["Roaming", "Local"].map(|part| package.join("LocalCache").join(part)));
    // Microsoft's own apps lie one folder deeper.
    let homes = [roaming, local.join("Microsoft"), local];
    let keys = homes
        .into_iter()
        .chain(of_packages)
        .flat_map(|place| below(&place))
        .flat_map(|app| BELOW_AN_APP.map(|part| app.join(part).join(KEY)));
    let disks = packages.iter().map(|package| package.join(LINUX_DISK));
    keys.chain(disks).filter(|file| file.is_file()).collect()
}

/// The folders in `dir`; a link is none.
fn below(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_of_an_app_nobody_listed_is_found() {
        let home = std::env::temp_dir().join(format!("glut-app-keys-{}", std::process::id()));
        crate::own::goes_with_the_test(&home);
        let _ = std::fs::remove_dir_all(&home);
        let mut keys = [
            "AppData/Roaming/Code/Local State",
            "AppData/Roaming/Some Chat/Local State",
            "AppData/Local/Some Browser/User Data/Local State",
            "AppData/Local/Some App/EBWebView/Local State",
            "AppData/Local/Microsoft/Olk/EBWebView/Local State",
            "AppData/Local/Packages/Notes_8we/LocalCache/Roaming/Notes/Local State",
            "AppData/Local/Packages/Ubuntu_79r/LocalState/ext4.vhdx",
        ]
        .map(|file| home.join(file));
        let others = [
            "AppData/Roaming/Code/User/settings.json",
            "AppData/Local/Packages/Python_qbz/LocalCache/local-packages/a.py",
        ];
        for file in keys
            .iter()
            .cloned()
            .chain(others.map(|file| home.join(file)))
        {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
        }
        let mut found = in_home(&home);
        found.sort();
        keys.sort();
        assert_eq!(found, keys);
        std::fs::remove_dir_all(&home).unwrap();
        assert!(in_home(&home).is_empty());
    }
}
