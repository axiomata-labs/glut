//! The places a command may write beside the working folder, taken as they are written: a command that may write a
//! folder may also put a link in its place, and a session that followed it would open what it names — the owner's
//! `~/Documents`, or `~/.zshrc` in the place of cargo's lock (security audit 2026-12-26). So no link that lies in the
//! home folder, or that a user made, opens anything. The system's own (`/var`, `/tmp`) are followed. On Windows a
//! junction is a link too, and none is told for the system's own.

use super::{HOME_WRITABLE, HOME_WRITABLE_FILES};
use std::ffi::OsString;
use std::fmt::{Display, Formatter};
use std::path::{Component, Path, PathBuf};

use crate::ambient;
use crate::paths::{self, Real as _};

/// A place commands do not write, for the link on its way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    /// The place, as the settings or Glut name it.
    pub named: PathBuf,
    /// The link on the way to it, or itself.
    pub link: PathBuf,
    /// Where it all leads, if anywhere.
    pub leads: Option<PathBuf>,
}

impl Display for LeftOut {
    fn fmt(&self, out: &mut Formatter<'_>) -> std::fmt::Result {
        let (named, link) = (self.named.display(), self.link.display());
        write!(out, "commands do not write to {named}: {link} is a link")?;
        match &self.leads {
            Some(leads) => write!(
                out,
                ", and a command could have made it. If it is yours, name the folder it leads to in sandbox.allowWrite \
                 in ~/.glut/settings.json: {}",
                leads.display()
            ),
            None => write!(out, " that leads nowhere"),
        }
    }
}

/// Where `path` lies, for the owner whose home is `home`; refused where a link of a user's is on the way.
pub(super) fn opened(path: &Path, home: &Path) -> Result<PathBuf, LeftOut> {
    let own = home.opened().unwrap_or_else(|_| home.to_path_buf());
    // The home folder itself lies where it lies: no command puts another there.
    let (mut real, rest) = match path.strip_prefix(home) {
        Ok(rest) => (own.clone(), rest),
        Err(_) => (super::links::top_of(path), path),
    };
    for part in rest.components() {
        match part {
            Component::Normal(name) => real.push(name),
            Component::ParentDir => {
                real.pop();
                continue;
            }
            Component::CurDir | Component::RootDir | Component::Prefix(_) => continue,
        }
        // What is not there yet has no link on its way.
        let Ok(meta) = real.symlink_metadata() else {
            continue;
        };
        if !meta.is_symlink() {
            continue;
        }
        let systems = is_the_systems(&meta) && !real.starts_with(&own);
        match real.real() {
            Ok(leads) if systems => real = leads,
            _ => {
                let elsewhere = || paths::leads_elsewhere(path).then(|| real.read_link().ok());
                return Err(LeftOut {
                    named: path.to_path_buf(),
                    leads: path.real().ok().or_else(|| elsewhere().flatten()),
                    link: real,
                });
            }
        }
    }
    if cfg!(windows) {
        // Its folders by their full names: the temporary one comes as `C:\Users\RUNNER~1\…`.
        return Ok(real.opened().unwrap_or(real));
    }
    Ok(real)
}

/// Whether what `meta` tells of was made by the system, and no user could.
#[cfg(unix)]
fn is_the_systems(meta: &std::fs::Metadata) -> bool {
    std::os::unix::fs::MetadataExt::uid(meta) == 0
}

#[cfg(windows)]
fn is_the_systems(_meta: &std::fs::Metadata) -> bool {
    false
}

/// The user's own folder above the temporary one `temporary` (`/private/var/folders/xx/yyy/`) on macOS, which also
/// holds the user's cache (`C`).
pub(super) fn user_folder(temporary: &Path) -> Option<PathBuf> {
    let above = temporary.parent()?;
    above
        .starts_with("/private/var/folders")
        .then(|| above.to_path_buf())
}

/// Where commands write whatever folder they work in, resolved: the temporary folders, and the caches below `home`
/// (resolved) also where one is a link now.
pub(crate) fn always(home: Option<&Path>) -> Vec<PathBuf> {
    let systems: &[&str] = if cfg!(windows) {
        &[]
    } else {
        &["/tmp", "/var/tmp"]
    };
    let temporary = systems.iter().map(PathBuf::from);
    let temporary = temporary.chain([std::env::temp_dir()]);
    let temporary = temporary.filter_map(|dir| dir.real().ok());
    let temporary = temporary.flat_map(|dir| [user_folder(&dir), Some(dir)]);
    let caches = home.into_iter().flat_map(|home| {
        let caches = HOME_WRITABLE.iter().map(move |rel| home.join(rel));
        caches.flat_map(|cache| [cache.real().ok(), Some(cache)])
    });
    temporary.chain(caches).flatten().collect()
}

/// The caches package managers fill, each with the programs whose it is.
const CACHES: &[(&str, &[&str])] = if cfg!(windows) {
    &[
        (".cargo/registry", &["cargo"]),
        (".cargo/git", &["cargo"]),
        ("AppData/Local/npm-cache", &["npm"]),
        ("AppData/Local/pip/Cache", &["python", "py"]),
        ("AppData/Local/uv/cache", &["uv"]),
        ("AppData/Local/Yarn/Cache", &["yarn"]),
        ("AppData/Local/pnpm-cache", &["pnpm"]),
        ("AppData/Local/pnpm/store", &["pnpm"]),
        ("AppData/Local/go-build", &["go"]),
        ("go/pkg/mod", &["go"]),
        ("go/pkg/sumdb", &["go"]),
        (super::dotnet::PACKAGES_PLACE, &["dotnet"]),
    ]
} else if cfg!(target_os = "macos") {
    // The rules go by the path alone there, but no command makes the folder above one of these.
    &[
        ("go/pkg/mod", &["go"]),
        ("go/pkg/sumdb", &["go"]),
        (super::dotnet::PACKAGES_PLACE, &["dotnet"]),
    ]
} else {
    &[
        (".cargo/registry", &["cargo"]),
        (".cargo/git", &["cargo"]),
        (".npm", &["npm"]),
        (".cache", &["python3", "uv", "yarn", "pnpm", "go"]),
        ("go/pkg/mod", &["go"]),
        ("go/pkg/sumdb", &["go"]),
        (super::dotnet::PACKAGES_PLACE, &["dotnet"]),
    ]
};

/// Makes the caches below `home` that the package managers here (`has`) have not filled yet: a sandbox that takes a list
/// of places opens only what is there, and no command makes a folder in the home folder — the first `npm install` would
/// fail.
pub(crate) fn make_caches(home: &Path, env: &[(OsString, OsString)], has: impl Fn(&str) -> bool) {
    for (cache, programs) in CACHES
        .iter()
        .filter(|(cache, _)| !is_moved(cache, home, env))
    {
        let Ok(place) = opened(&home.join(cache), home) else {
            continue;
        };
        if place.look().is_none() && programs.iter().any(|program| has(program)) {
            // One that cannot be made is none, as before.
            let _ = std::fs::create_dir_all(place);
        }
    }
}

/// Whether the owner's `env` has what `cache` is for somewhere else: who moved it wants none in their home.
fn is_moved(cache: &str, home: &Path, env: &[(OsString, OsString)]) -> bool {
    let said = |name: &str| {
        let said = env.iter().find(|(key, _)| ambient::is(key, name));
        said.map(|(_, place)| Path::new(place))
            .filter(|place| !place.as_os_str().is_empty())
    };
    let gos = || said("GOPATH").is_some_and(|place| place != home.join("go"));
    match cache {
        "go/pkg/mod" => said("GOMODCACHE").is_some() || gos(),
        "go/pkg/sumdb" => gos(),
        super::dotnet::PACKAGES_PLACE => said("NUGET_PACKAGES").is_some(),
        _ => false,
    }
}

/// The places commands would write but for a link on the way, to tell the owner of: the temporary folder, the package
/// caches below `home`, and `extra`, the owner's `sandbox.allowWrite`.
pub fn left_out(home: &Path, extra: &[PathBuf]) -> Vec<LeftOut> {
    HOME_WRITABLE
        .iter()
        .chain(&HOME_WRITABLE_FILES)
        .map(|rel| home.join(rel))
        .chain([std::env::temp_dir()])
        .chain(extra.iter().cloned())
        .filter_map(|place| opened(&place, home).err())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::temp;
    use super::*;
    use crate::own::link;

    #[test]
    fn a_place_is_where_it_is_written_and_no_link_opens_another() {
        let home = temp("places");
        std::fs::create_dir_all(home.join("a/b")).unwrap();
        std::fs::create_dir_all(home.join("Documents")).unwrap();
        link(home.join("Documents"), home.join("a/out")).unwrap();
        link("nowhere", home.join("a/gone")).unwrap();
        let at = |rel: &str| opened(&home.join(rel), &home);
        assert_eq!(at("a/b"), Ok(home.join("a/b")));
        assert_eq!(at("a/not/yet"), Ok(home.join("a/not/yet")));
        assert_eq!(at("a/b/../b"), Ok(home.join("a/b")));
        for (rel, link) in [
            ("a/out", "a/out"),
            ("a/out/deep", "a/out"),
            ("a/b/../out", "a/out"),
            ("a/gone", "a/gone"),
        ] {
            assert_eq!(at(rel).unwrap_err().link, home.join(link), "{rel}");
        }
        let said = at("a/out").unwrap_err().to_string();
        let leads = home.join("Documents").display().to_string();
        assert!(
            said.contains("allowWrite") && said.ends_with(&leads),
            "{said}"
        );
        assert!(
            at("a/gone")
                .unwrap_err()
                .to_string()
                .ends_with("leads nowhere")
        );
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_cache_no_build_has_filled_yet_is_made_for_the_programs_there_are() {
        let home = temp("places-caches");
        let elsewhere = home.join("Documents");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::create_dir_all(home.join("go/pkg")).unwrap();
        link(&elsewhere, home.join("go/pkg/sumdb")).unwrap();
        make_caches(&home, &[], |program| program == "go");
        assert!(home.join("go/pkg/mod").is_dir());
        assert!(home.join("go/pkg/sumdb").is_symlink());
        assert!(!home.join(".nuget").exists() && !home.join("go/bin").exists());
        make_caches(&home, &[], |program| program == "dotnet");
        assert!(home.join(".nuget/packages").is_dir());
        let npm = home.join(if cfg!(windows) {
            "AppData/Local/npm-cache"
        } else {
            ".npm"
        });
        assert!(!npm.exists());
        make_caches(&home, &[], |program| program == "npm");
        // On macOS npm makes its own: it lies in the home folder itself, where the rules let it.
        assert_eq!(npm.is_dir(), !cfg!(target_os = "macos"));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_cache_the_owner_moved_is_not_made_in_the_home_folder() {
        let home = temp("places-moved");
        std::fs::create_dir_all(&home).unwrap();
        let made = |name: &str, place: &Path| {
            let _ = std::fs::remove_dir_all(home.join("go"));
            make_caches(&home, &[(name.into(), place.into())], |program| {
                program == "go"
            });
            ["go/pkg/mod", "go/pkg/sumdb"].map(|cache| home.join(cache).is_dir())
        };
        assert_eq!(made("GOPATH", &home.join("work/go")), [false, false]);
        assert_eq!(made("GOMODCACHE", &home.join("modules")), [false, true]);
        // Said, but where it lies anyway.
        assert_eq!(made("GOPATH", &home.join("go")), [true, true]);
        let packages = [("NUGET_PACKAGES".into(), home.join("feeds").into())];
        make_caches(&home, &packages, |program| program == "dotnet");
        assert!(!home.join(".nuget").exists());
        std::fs::remove_dir_all(home).unwrap();
    }

    /// The home folder may be reached through a link, and the system's folders are.
    #[test]
    fn the_systems_links_and_the_one_to_the_home_folder_are_followed() {
        let top = temp("places-home");
        let home = top.join("home");
        std::fs::create_dir_all(home.join(".npm")).unwrap();
        link(&home, top.join("me")).unwrap();
        let me = top.join("me");
        assert_eq!(opened(&me.join(".npm"), &me), Ok(home.join(".npm")));
        assert_eq!(left_out(&me, &[]), []);
        if cfg!(target_os = "macos") {
            let real = PathBuf::from("/private/tmp");
            assert_eq!(opened(Path::new("/tmp"), &home), Ok(real));
        }
        link(&home, home.join(".cache")).unwrap();
        let out = left_out(&me, &[me.join(".npm"), me.join(".cache/x")]);
        let named: Vec<_> = out.into_iter().map(|out| out.named).collect();
        assert_eq!(named, [me.join(".cache"), me.join(".cache/x")]);
        std::fs::remove_dir_all(top).unwrap();
    }
}
