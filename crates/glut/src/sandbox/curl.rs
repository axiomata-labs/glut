//! What Windows' own curl needs in the sandbox.
//!
//! It asks Windows whether a server's certificate was called back, and ends (`CRYPT_E_REVOCATION_OFFLINE`) where the
//! list of those cannot be fetched. Windows fetches it past every proxy, and past the run's there is no network in the
//! sandbox: a download went or failed by whether some other program had fetched the list before. So curl is told what
//! Git for Windows does by itself: a certificate on a list that is there is refused, a list out of reach is passed
//! over. curl has no variable for it, only its settings file.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use crate::paths::Real as _;
use crate::{ambient, own};

/// Where curl is told to look for its settings first.
const HOME: &str = "CURL_HOME";
/// What the file is called; an older curl knows the second name alone.
const NAMES: [&str; 2] = [".curlrc", "_curlrc"];
/// Where else curl looks for them.
const PLACES: [&str; 4] = ["XDG_CONFIG_HOME", "HOME", "USERPROFILE", "APPDATA"];
const SETTINGS: &str = "# Glut's, for commands in its sandbox.\nssl-revoke-best-effort\n";

/// What a sandboxed command is told of curl, the settings written below `scratch`, which no command writes. Nothing
/// where the owner's `env` leads curl to settings of their own: it reads one file alone.
pub(crate) fn environment(
    scratch: &Path,
    env: &[(OsString, OsString)],
) -> Option<(OsString, OsString)> {
    let said = |name: &str| env.iter().find(|(key, _)| ambient::is(key, name));
    let is_there = |folder: &Path| {
        let is_file = |name| folder.join(name).look().is_some_and(|meta| meta.is_file());
        NAMES.into_iter().any(is_file) || folder.join("curlrc").look().is_some()
    };
    let mut places = PLACES.into_iter().filter_map(said);
    if said(HOME).is_some() || places.any(|(_, folder)| is_there(Path::new(folder))) {
        return None;
    }
    // Without it curl says itself what it could not find out.
    let folder = make(scratch).ok()?;
    Some((HOME.into(), folder.into()))
}

/// The folder with the settings, made once.
fn make(scratch: &Path) -> io::Result<PathBuf> {
    let folder = scratch.join("curl");
    let file = folder.join(NAMES[1]);
    if file.look().is_none() {
        own::make_dir_all(&folder)?;
        std::fs::write(file, SETTINGS)?;
    }
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curl_gets_settings_of_the_sandboxes_only_where_the_owner_has_none() {
        let dir = std::env::temp_dir().join(format!("glut-curl-{}", std::process::id()));
        own::goes_with_the_test(&dir);
        let (scratch, home) = (dir.join("scratch"), dir.join("home"));
        for folder in [&scratch, &home] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let env = [(OsString::from("USERPROFILE"), home.clone().into_os_string())];
        for _ in 0..2 {
            let (name, folder) = environment(&scratch, &env).expect("the owner has none");
            assert_eq!(name, "CURL_HOME");
            let said = std::fs::read_to_string(Path::new(&folder).join("_curlrc")).unwrap();
            assert!(said.ends_with("\nssl-revoke-best-effort\n"));
        }

        let theirs = [env[0].clone(), ("CURL_HOME".into(), home.clone().into())];
        assert_eq!(environment(&scratch, &theirs), None);
        for name in NAMES {
            std::fs::write(home.join(name), "silent\n").unwrap();
            assert_eq!(environment(&scratch, &env), None, "{name}");
            std::fs::remove_file(home.join(name)).unwrap();
        }
        assert!(environment(&scratch, &env).is_some());
    }
}
