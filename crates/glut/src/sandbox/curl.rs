//! What Windows' own curl needs in the sandbox.
//!
//! It asks Windows whether a server's certificate was called back, and ends (`CRYPT_E_REVOCATION_OFFLINE`) where nobody
//! can tell. Some servers hand the answer along (crates.io, mostly), others never do (registry.npmjs.org,
//! proxy.golang.org: none of five tries went on 2026-12-27): for those Windows asks past every proxy, unless it knows
//! from before, and past the run's there is no network in the sandbox. So curl is told what Git for Windows does by
//! itself: a certificate known as called back is refused, one nobody can tell of is not. curl has no variable for it,
//! only its settings file.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use crate::paths::Real as _;
use crate::{ambient, own};

/// Where curl is told to look for its settings first.
const HOME: &str = "CURL_HOME";
/// Where else it looks for them in a home folder. An older one knows the second name alone.
const NAMES: [&str; 3] = [".curlrc", "_curlrc", ".config/curlrc"];
const HOMES: [&str; 3] = ["HOME", "USERPROFILE", "APPDATA"];
const SETTINGS: &str = "# Glut's, for commands in its sandbox.\nssl-revoke-best-effort\n";

/// Writes the settings below `scratch`, a session's folder no command writes; the folder curl finds them in.
///
/// # Errors
///
/// What the system says.
pub(crate) fn make(scratch: &Path) -> io::Result<PathBuf> {
    let folder = scratch.join("curl");
    own::make_dir_all(&folder)?;
    std::fs::write(folder.join(NAMES[1]), SETTINGS)?;
    Ok(folder)
}

/// Whether the owner's `env` leads curl to settings of their own: it reads one file alone, and that one is theirs.
pub(crate) fn has_own(env: &[(OsString, OsString)]) -> bool {
    let said = |name: &str| {
        let mut named = env.iter().filter(|(key, _)| ambient::is(key, name));
        named.next().map(|(_, folder)| PathBuf::from(folder))
    };
    let lies = |file: PathBuf| file.look().is_some_and(|meta| meta.is_file());
    said(HOME).is_some()
        || said("XDG_CONFIG_HOME").is_some_and(|folder| {
            ["curlrc", NAMES[0], NAMES[1]]
                .iter()
                .any(|name| lies(folder.join(name)))
        })
        || HOMES
            .into_iter()
            .filter_map(said)
            .any(|home| NAMES.iter().any(|name| lies(home.join(name))))
}

/// What a sandboxed command is told of curl, its settings lying in `folder`.
pub(crate) fn told(folder: &Path) -> (OsString, OsString) {
    (HOME.into(), folder.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curl_gets_settings_of_the_sandboxes_only_where_the_owner_has_none() {
        let dir = std::env::temp_dir().join(format!("glut-curl-{}", std::process::id()));
        own::goes_with_the_test(&dir);
        let home = dir.join("home");
        std::fs::create_dir_all(home.join(".config")).unwrap();
        // As a command gets it, not as the owner has it: what is left out there nobody finds.
        let env = |name: &str| ambient::for_tools(vec![(name.into(), home.clone().into())]);
        assert!(has_own(&env("CURL_HOME")));
        for (name, files) in [
            ("XDG_CONFIG_HOME", &["curlrc", ".curlrc", "_curlrc"][..]),
            ("HOME", &NAMES[..]),
        ] {
            assert!(!has_own(&env(name)), "{name}");
            for file in files {
                std::fs::write(home.join(file), "silent\n").unwrap();
                assert!(has_own(&env(name)), "{name}: {file}");
                std::fs::remove_file(home.join(file)).unwrap();
            }
        }

        let (name, folder) = told(&make(&dir).unwrap());
        assert_eq!(name, "CURL_HOME");
        let said = std::fs::read_to_string(Path::new(&folder).join("_curlrc")).unwrap();
        assert!(said.ends_with("\nssl-revoke-best-effort\n"));
    }
}
