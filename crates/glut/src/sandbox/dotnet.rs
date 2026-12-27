//! What .NET's program writes in a home folder that no command writes.
//!
//! An SDK that runs for a user for the first time notes that in `~/.dotnet`, `dotnet new` keeps what it knows of its
//! templates in `~/.templateengine`, and refused either, it ends. Neither is opened: `~/.dotnet` holds programs that
//! lie on the `PATH`. So the commands of a session get a folder of their own for all that (`DOTNET_CLI_HOME`), made
//! with the first and gone with the session; NuGet's packages stay where they always are, for every project. On Linux
//! .NET 11 keeps the locks its processes share in the user's runtime folder, else in `~/.dotnet`: that one is the
//! session's too, for every program. Nothing of the owner's is lost with it — sockets, which no command may open.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use crate::paths::Real as _;
use crate::permissions::command::{analyze, strip_wrappers};
use crate::{ambient, own};

/// Where .NET is told to keep its own files.
const HOME: &str = "DOTNET_CLI_HOME";

/// Where NuGet is told to keep the packages it fetched.
const PACKAGES: &str = "NUGET_PACKAGES";

/// The packages' own place below the home folder, a cache commands write.
pub(super) const PACKAGES_PLACE: &str = ".nuget/packages";

/// The user's folder for what ends with their session, on Linux.
pub(crate) const RUNTIME: &str = "XDG_RUNTIME_DIR";

/// What a `dotnet` that is new somewhere does unasked and no command may do for the owner — greet them, change their
/// `PATH`, make a certificate, tell its maker of its use before they read that it does —, and the servers a build would
/// leave behind for the next one: they end with the command, and the next would wait for them. (Not
/// `MSBUILDENABLEMULTITHREADED`, a build's threads in place of its processes: 11.0.101 then hands NuGet's tasks to
/// another process, and no package is added. Tried on 2026-12-27.)
const FLAGS: [(&str, &str); 6] = [
    ("DOTNET_CLI_TELEMETRY_OPTOUT", "1"),
    ("DOTNET_NOLOGO", "1"),
    ("DOTNET_ADD_GLOBAL_TOOLS_TO_PATH", "0"),
    ("DOTNET_GENERATE_ASPNET_CERTIFICATE", "0"),
    ("DOTNET_CLI_USE_MSBUILD_SERVER", "0"),
    ("MSBUILDDISABLENODEREUSE", "1"),
];

/// NuGet's first settings, as it writes them itself.
#[cfg(any(windows, test))]
const FIRST_SETTINGS: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<configuration>
  <packageSources>
    <add key="nuget.org" value="https://api.nuget.org/v3/index.json" protocolVersion="3" />
  </packageSources>
</configuration>
"#;

/// Writes NuGet's first settings into `roaming` (`%APPDATA%`) where the owner has none: NuGet does so before anything
/// else, and ends where it cannot. Only Windows needs it, elsewhere they lie in [`DotnetHome`]. A link there or on the
/// way below `home`, the owner's, is not followed: a command may have made it.
#[cfg(any(windows, test))]
pub(crate) fn make_settings(roaming: &Path, home: &Path) {
    let folder = roaming.join("NuGet");
    let file = folder.join("NuGet.Config");
    let is_free = super::places::opened(&file, home).is_ok() && file.symlink_metadata().is_err();
    if is_free && std::fs::create_dir_all(&folder).is_ok() {
        let new = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(file);
        // Without them NuGet says itself what it could not write.
        let _ = new.and_then(|mut file| io::Write::write_all(&mut file, FIRST_SETTINGS.as_bytes()));
    }
}

/// A session's own folder for .NET, removed when dropped. Other sessions' commands write there too, as in all of the
/// temporary folder: only commands in the sandbox are told of it, and Glut reads nothing there.
#[derive(Debug)]
pub(crate) struct DotnetHome(PathBuf);

impl DotnetHome {
    /// Makes it in the temporary folder for the owner whose home is `home`. It is put together in `scratch`, which no
    /// command writes, and moved in whole: a command that puts a link where it is to be has nothing made behind it.
    ///
    /// # Errors
    ///
    /// What the system says, also where something lies in its place.
    pub(crate) fn make(scratch: &Path, home: &Path) -> io::Result<Self> {
        let made = scratch.join("dotnet");
        own::make_dir_all(&made.join(".nuget"))?;
        own::make_dir_all(&made.join("runtime"))?;
        #[cfg(unix)]
        lead_to_settings(&home.join(".nuget"), &made.join(".nuget"));
        #[cfg(windows)]
        let _ = home;
        let mut name = scratch.file_name().unwrap_or_default().to_os_string();
        name.push("-dotnet");
        let place = std::env::temp_dir().real()?.join(name);
        std::fs::rename(&made, &place)?;
        Ok(DotnetHome(place))
    }
}

impl Drop for DotnetHome {
    fn drop(&mut self) {
        // Of a link put in its place the link alone goes.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Links from `its` to what the owner's `.nuget` holds beside the packages: the feeds they set up and the programs that
/// sign in there, which NuGet looks for in .NET's folder. (On Windows the feeds lie elsewhere.) Where there are no
/// settings yet NuGet writes its own first ones, and cannot in the owner's.
#[cfg(unix)]
fn lead_to_settings(owners: &Path, its: &Path) {
    for entry in std::fs::read_dir(owners).into_iter().flatten().flatten() {
        let (name, path) = (entry.file_name(), entry.path());
        let none_yet = name == "NuGet" && !path.join("NuGet.Config").is_file();
        if name != "packages" && !none_yet {
            // One that is missing is a feed NuGet does not find, and it says so.
            let _ = std::os::unix::fs::symlink(path, its.join(name));
        }
    }
}

/// What a sandboxed command is told of .NET, its own folder being `own`: never over what the owner's `env` says of the
/// folders.
pub(crate) fn environment(
    own: Option<&DotnetHome>,
    home: Option<&Path>,
    env: &[(OsString, OsString)],
) -> Vec<(OsString, OsString)> {
    let is_said = |name: &str| env.iter().any(|(key, _)| ambient::is(key, name));
    let mut told: Vec<(OsString, OsString)> =
        FLAGS.map(|(name, on)| (name.into(), on.into())).into();
    if cfg!(target_os = "macos") {
        // It asks for the proxy at `::ffff:127.0.0.1`, which Seatbelt does not take for this machine.
        told.push(("DOTNET_SYSTEM_NET_DISABLEIPV6".into(), "1".into()));
    }
    let Some(DotnetHome(own)) = own else {
        return told;
    };
    if cfg!(target_os = "linux") {
        told.push((RUNTIME.into(), own.join("runtime").into()));
    }
    // What a feed answered lately, on Windows beside the caches in `AppData`: of no use to the next session.
    told.push(("NUGET_HTTP_CACHE_PATH".into(), own.join("feeds").into()));
    if is_said(HOME) {
        return told;
    }
    told.push((HOME.into(), own.into()));
    // Not told, NuGet would keep them in that folder too, and fetch each one anew in every session. Behind a link of
    // the owner's as well: what lies there is found, and whether a command may add to it the sandbox says.
    let packages = home.map(|home| home.join(PACKAGES_PLACE));
    let is_there = |place: &PathBuf| place.look().is_some_and(|meta| meta.is_dir());
    if let Some(packages) = packages.filter(|place| is_there(place) && !is_said(PACKAGES)) {
        told.push((PACKAGES.into(), packages.into()));
    }
    told
}

/// Glut's note under a failed `command` that said `output`, where a build shared itself out among several processes:
/// the sandbox lets none of them talk to another. On macOS and Linux the build waits for them without a word, on
/// Windows it only fails.
pub(crate) fn alone_note(command: &str, output: &str) -> Option<&'static str> {
    const BUILDS: [&str; 7] = [
        "build", "clean", "msbuild", "pack", "publish", "run", "test",
    ];
    let parts = analyze(command).parts;
    let builds = parts
        .iter()
        .map(|part| strip_wrappers(&part.words))
        .any(|words| {
            let is_build = words
                .get(1)
                .is_some_and(|verb| BUILDS.contains(&verb.as_str()));
            let is_alone =
                |word: &String| ["-m:1", "/m:1", "-maxcpucount:1"].contains(&word.as_str());
            words.first().is_some_and(|name| name == "dotnet")
                && is_build
                && !words.iter().any(is_alone)
        });
    let is_lost = ["MSB4166", "MSB4218"]
        .iter()
        .any(|code| output.contains(code));
    // The two lines a build ends with, in any language: so many warnings, no error.
    let failed_for_nothing = || {
        let counts = |line: &str| {
            line.starts_with("    ") && line.trim().starts_with(|c: char| c.is_ascii_digit())
        };
        let lines: Vec<&str> = output.lines().collect();
        lines
            .windows(2)
            .any(|two| counts(two[0]) && two[1].starts_with("    0 "))
    };
    let stuck = || output.contains("[timed out after ") || failed_for_nothing();
    (is_lost || (builds && stuck())).then_some(
        "[glut: in the sandbox a .NET build cannot share its work among several processes: run it with -m:1]",
    )
}

#[cfg(test)]
mod tests {
    use super::super::tests::temp;
    use super::*;

    /// The value `name` has in `told`.
    fn value(told: &[(OsString, OsString)], name: &str) -> Option<PathBuf> {
        let said = told.iter().find(|(key, _)| key == name);
        said.map(|(_, value)| value.into())
    }

    #[test]
    fn a_session_has_a_folder_for_dotnet_and_the_packages_stay_the_owners() {
        let top = temp("dotnet");
        let scratch = top.join(format!("glut-shell-test-home-{}", std::process::id()));
        let home = top.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&scratch).unwrap();
        let own = DotnetHome::make(&scratch, &home).unwrap();
        let place = own.0.clone();
        assert!(place.join(".nuget").is_dir() && !place.starts_with(&scratch));
        // No packages yet: they lie in the session's folder.
        let told = environment(Some(&own), Some(&home), &[]);
        assert_eq!(value(&told, HOME), Some(place.clone()));
        assert_eq!(value(&told, PACKAGES), None);
        // Where they lie behind a link of the owner's, too.
        std::fs::create_dir_all(top.join("feeds")).unwrap();
        std::fs::create_dir_all(home.join(".nuget")).unwrap();
        own::link(top.join("feeds"), home.join(PACKAGES_PLACE)).unwrap();
        let told = environment(Some(&own), Some(&home), &[]);
        assert_eq!(value(&told, PACKAGES), Some(home.join(PACKAGES_PLACE)));
        // What the owner says of either stands.
        let theirs = [(PACKAGES.into(), "elsewhere".into())];
        let told = environment(Some(&own), Some(&home), &theirs);
        assert_eq!(value(&told, PACKAGES), None);
        assert_eq!(value(&told, HOME), Some(place.clone()));
        let theirs = [(HOME.into(), "elsewhere".into())];
        let told = environment(Some(&own), Some(&home), &theirs);
        assert_eq!(value(&told, HOME), None);
        // The owner's own is there on Linux, and no command writes in it.
        let theirs = [(RUNTIME.into(), "/run/user/1000".into())];
        let told = environment(Some(&own), Some(&home), &theirs);
        let runtime = cfg!(target_os = "linux").then(|| place.join("runtime"));
        assert_eq!(value(&told, RUNTIME), runtime);
        assert!(own::is_closed(place.join("runtime")));
        assert_eq!(
            value(&told, "NUGET_HTTP_CACHE_PATH"),
            Some(place.join("feeds"))
        );
        let told = environment(None, Some(&home), &[]);
        assert!(
            [HOME, PACKAGES, RUNTIME]
                .iter()
                .all(|name| value(&told, name).is_none())
        );
        let by_ipv4 = value(&told, "DOTNET_SYSTEM_NET_DISABLEIPV6");
        assert_eq!(by_ipv4.is_some(), cfg!(target_os = "macos"));
        drop(own);
        assert!(!place.exists());
        std::fs::remove_dir_all(top).unwrap();
    }

    #[test]
    fn a_build_that_waited_for_its_other_processes_is_told_to_go_alone() {
        let waited =
            "Determining projects to restore...\n[timed out after 120 s; the command was stopped]";
        for command in [
            "dotnet build",
            "cd app && dotnet test --no-restore",
            "env A=1 dotnet publish",
        ] {
            assert!(alone_note(command, waited).is_some(), "{command}");
        }
        for command in [
            "dotnet build -m:1",
            "dotnet --info",
            "cargo build",
            "echo dotnet build",
        ] {
            assert!(alone_note(command, waited).is_none(), "{command}");
        }
        assert!(alone_note("dotnet build", "error CS1002: ; expected").is_none());
        assert!(alone_note("./build.sh", "error MSB4218: no node").is_some());
        // A task that wants a process of its own gets none alone either.
        assert!(alone_note("dotnet build", "error MSB4216: no task host").is_none());
        // What `dotnet` says on Windows, in English and in German.
        for (counted, is_told) in [
            (
                "Build FAILED.\r\n    0 Warning(s)\r\n    0 Error(s)\r\n",
                true,
            ),
            (
                "Fehler beim Buildvorgang.\n    12 Warnung(en)\n    0 Fehler\n",
                true,
            ),
            ("Build FAILED.\n    0 Warning(s)\n    1 Error(s)\n", false),
        ] {
            assert_eq!(
                alone_note("dotnet build", counted).is_some(),
                is_told,
                "{counted}"
            );
        }
    }

    #[test]
    fn nugets_first_settings_are_written_once_and_never_over_the_owners() {
        let home = temp("dotnet-first");
        let roaming = home.join("Roaming");
        let file = roaming.join("NuGet/NuGet.Config");
        make_settings(&roaming, &home);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), FIRST_SETTINGS);
        std::fs::write(&file, "the owner's").unwrap();
        make_settings(&roaming, &home);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "the owner's");
        // Nothing is written where a link leads.
        let (led, elsewhere) = (home.join("Led"), home.join("elsewhere"));
        std::fs::create_dir_all(&led).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        own::link(&elsewhere, led.join("NuGet")).unwrap();
        make_settings(&led, &home);
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn what_lies_in_its_place_is_not_followed() {
        let top = temp("dotnet-link");
        let scratch = top.join(format!("glut-shell-test-link-{}", std::process::id()));
        let elsewhere = top.join("Documents");
        std::fs::create_dir_all(&scratch).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        let mut name = scratch.file_name().unwrap().to_os_string();
        name.push("-dotnet");
        let place = std::env::temp_dir().real().unwrap().join(name);
        own::link(&elsewhere, &place).unwrap();
        assert!(DotnetHome::make(&scratch, &top).is_err());
        // Nor by the end of a session whose folder a command put a link for.
        drop(DotnetHome(place.clone()));
        assert!(place.symlink_metadata().is_err());
        assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
        assert!(elsewhere.is_dir());
        std::fs::remove_dir_all(top).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn nuget_finds_the_owners_feeds_but_not_where_there_are_none_yet() {
        let top = temp("dotnet-feeds");
        let (owners, its) = (top.join("home/.nuget"), top.join("its"));
        std::fs::create_dir_all(owners.join("NuGet")).unwrap();
        std::fs::create_dir_all(owners.join("packages")).unwrap();
        std::fs::create_dir_all(owners.join("plugins")).unwrap();
        std::fs::create_dir_all(&its).unwrap();
        let names = || {
            let found = std::fs::read_dir(&its).unwrap().flatten();
            let mut names: Vec<_> = found.map(|entry| entry.file_name()).collect();
            names.sort();
            names
        };
        lead_to_settings(&owners, &its);
        assert_eq!(names(), ["plugins"]);
        std::fs::write(owners.join("NuGet/NuGet.Config"), "<configuration/>").unwrap();
        lead_to_settings(&owners, &its);
        assert_eq!(names(), ["NuGet", "plugins"]);
        assert!(its.join("NuGet/NuGet.Config").is_file());
        std::fs::remove_dir_all(top).unwrap();
    }
}
