//! Go and .NET on a machine that never ran either: through Glut's own `bash`, in its sandbox and out by its proxy to
//! the real servers. To be run by hand or on GitHub (`--ignored`), where the tools and the network are there.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use glut::keychain::Keychain;
use glut::paths::Real as _;
use glut::permissions::settings::SandboxSettings;
use glut::permissions::{Gate, Mode, Nobody, RuleSet};
use glut::tools::Toolbox;
use glut::tools::shell::{ShellOptions, shell_tools};

/// A project in a home that is new, and Glut's tools for it.
struct Fresh {
    top: PathBuf,
    root: PathBuf,
    home: PathBuf,
    tools: Toolbox,
    keychain: Keychain,
    runtime: tokio::runtime::Runtime,
}

impl Fresh {
    fn new(name: &str) -> Self {
        let helper = PathBuf::from(env!("CARGO_BIN_EXE_glut"));
        #[cfg(target_os = "linux")]
        glut::sandbox::linux::use_helper(helper);
        #[cfg(windows)]
        glut::sandbox::windows::use_helper(helper);
        #[cfg(target_os = "macos")]
        drop(helper);
        assert_eq!(glut::sandbox::unavailable(), None);
        // Not below the temporary folder, which commands write whole.
        let top = std::env::current_dir()
            .unwrap()
            .join("target")
            .join(format!("packages-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        let (root, home) = (top.join("project"), top.join("home"));
        // What a home folder has before anything is installed.
        for made in [
            &root,
            &home.join("Library/Caches"),
            &home.join("AppData/Roaming"),
            &home.join("AppData/Local"),
        ] {
            std::fs::create_dir_all(made).unwrap();
        }
        let (root, home) = (root.real().unwrap(), home.real().unwrap());
        let keychain = Keychain::default();
        let tools = tools(&root, &home, &keychain, false);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        Fresh {
            top,
            root,
            home,
            tools,
            keychain,
            runtime,
        }
    }

    /// Runs each of `commands`, in the folder the one before ended in; each has to go.
    fn run(&self, commands: &[&str]) {
        for command in commands {
            let (went, said) = self.try_one(command, 300);
            assert!(went && !said.contains("[exit code"), "{command}: {said}");
        }
    }

    /// Whether `command` went, and what it said.
    fn try_one(&self, command: &str, seconds: u32) -> (bool, String) {
        let began = Instant::now();
        let arguments = serde_json::json!({ "command": command, "timeout_secs": seconds });
        let arguments = arguments.to_string();
        let called = self.tools.call("bash", &arguments);
        let (went, said) = self.runtime.block_on(called);
        println!("=== {command}\n{went} in {:?}\n{said}", began.elapsed());
        (went, said)
    }

    /// The names in the folder `rel` of the home folder.
    fn names(&self, rel: &str) -> Vec<String> {
        let found = std::fs::read_dir(self.home.join(rel));
        let names = found.into_iter().flatten().flatten();
        let mut names: Vec<_> = names
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

/// Glut's tools for commands in `root`, for an owner who lives in `home` — and opened localhost to them, if so.
fn tools(root: &Path, home: &Path, keychain: &Keychain, local_binding: bool) -> Toolbox {
    let mut options = ShellOptions::from_environment();
    options.profile = false;
    options.ambient = as_in(options.ambient, home);
    options.keychain = keychain.clone();
    options.sandbox = Some(SandboxSettings {
        allow_local_binding: local_binding,
        ..Default::default()
    });
    let mut tools = Toolbox::new();
    tools.extend(shell_tools(root, options).unwrap());
    tools.set_gate(Arc::new(Gate::new(
        RuleSet::default(),
        Mode::Auto,
        Arc::new(Nobody),
    )));
    tools
}

impl Drop for Fresh {
    fn drop(&mut self) {
        // Go's modules are written to be read alone.
        #[cfg(unix)]
        let _ = std::process::Command::new("chmod")
            .args(["-R", "u+w"])
            .arg(&self.top)
            .status();
        let _ = std::fs::remove_dir_all(&self.top);
    }
}

/// `ambient` with the user's folders below `home`, and nothing that moves a package manager's.
fn as_in(ambient: Vec<(OsString, OsString)>, home: &Path) -> Vec<(OsString, OsString)> {
    let own = [
        ("HOME", home.to_path_buf()),
        ("USERPROFILE", home.to_path_buf()),
        ("APPDATA", home.join("AppData").join("Roaming")),
        ("LOCALAPPDATA", home.join("AppData").join("Local")),
    ];
    let moved = |name: &str| {
        let name = name.to_ascii_uppercase();
        own.iter().any(|(own, _)| name == *own)
            || ["GO", "NUGET_", "DOTNET_", "XDG_"]
                .iter()
                .any(|start| name.starts_with(start) && name != "DOTNET_ROOT")
    };
    let mut kept = ambient;
    kept.retain(|(name, _)| !moved(&name.to_string_lossy()));
    kept.extend(own.map(|(name, folder)| (name.into(), folder.into_os_string())));
    kept
}

#[test]
#[ignore = "needs the network and Go"]
fn go_fetches_its_modules_on_a_machine_that_never_did() {
    let fresh = Fresh::new("go");
    let program = "package main\n\nimport (\n\t\"fmt\"\n\n\t\"golang.org/x/text/language\"\n)\n\n\
                   func main() { fmt.Println(\"told\", language.German) }\n";
    std::fs::write(fresh.root.join("main.go"), program).unwrap();
    fresh.run(&[
        "go version",
        "go mod init example.com/gopher",
        "go get golang.org/x/text@v0.14.0",
        "go run .",
        "go vet ./...",
    ]);
    let modules = fresh.names("go/pkg/mod/golang.org/x");
    assert_eq!(modules, ["text@v0.14.0"]);
    // The programs Go installs stay the owner's to put there.
    assert_eq!(fresh.names("go"), ["pkg"]);
}

#[test]
#[ignore = "needs the network and .NET"]
fn dotnet_starts_and_fetches_its_packages_on_a_machine_that_never_ran_it() {
    let mut fresh = Fresh::new("dotnet");
    fresh.run(&["dotnet --version", "dotnet new console -o sharp"]);
    // .NET on macOS makes no connection without the Keychain, which is the owner's to open. (Nor over Apple's Network
    // framework, tried on 2026-12-27 with 11.0.101.)
    if cfg!(target_os = "macos") {
        let (went, said) = fresh.try_one("dotnet add sharp package Newtonsoft.Json", 120);
        assert!(!went && said.contains("(/keychain)"), "{said}");
    }
    fresh.keychain.set_session_open(cfg!(target_os = "macos"));
    fresh.run(&["dotnet add sharp package Newtonsoft.Json"]);
    fresh.keychain.set_session_open(false);
    fresh.run(&[
        "dotnet run --project sharp",
        "dotnet new list console",
        // Several projects, which a build shares out among its processes.
        "dotnet new classlib -o one",
        "dotnet new classlib -o two",
        "dotnet new sln -n all",
        "dotnet sln add sharp one two",
        "dotnet add sharp reference one two",
    ]);
    let (went, said) = fresh.try_one("dotnet build", 120);
    assert!(went || said.contains("run it with -m:1"), "{said}");
    // To be read: a build that uses threads instead, the next .NET's own way.
    fresh.try_one(
        if cfg!(windows) {
            "$env:MSBUILDENABLEMULTITHREADED = '1'; dotnet build"
        } else {
            "MSBUILDENABLEMULTITHREADED=1 dotnet build"
        },
        120,
    );
    fresh.run(&["dotnet build -m:1 --no-incremental"]);
    fresh.keychain.set_session_open(cfg!(target_os = "macos"));
    fresh.run(&["dotnet new xunit -o tests"]);
    fresh.keychain.set_session_open(false);
    if cfg!(target_os = "macos") {
        // Two processes of a test talk over localhost, which is this machine's there: the owner's to open.
        let (went, said) = fresh.try_one("dotnet test tests -m:1", 120);
        assert!(!went && !said.contains("(/keychain)"), "{said}");
        fresh.tools = tools(&fresh.root, &fresh.home, &fresh.keychain, true);
    }
    fresh.run(&["dotnet test tests -m:1"]);
    let packages = fresh.names(".nuget/packages");
    assert!(packages.contains(&"newtonsoft.json".into()), "{packages:?}");
    assert_eq!(fresh.names(".nuget"), ["packages"]);
    // Nothing of it in the home folder itself.
    let home = fresh.names("");
    let dots: Vec<_> = home.iter().filter(|name| name.contains("dotnet")).collect();
    assert!(
        dots.is_empty() && !home.contains(&".templateengine".into()),
        "{home:?}"
    );
}
