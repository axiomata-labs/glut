//! That no command gets outside the macOS sandbox by having another program act for it ([`super::NOT_BY_OTHERS`],
//! [`super::services`]). It is tried with a program of the tests' own (`outside.c`): in the sandbox, and without it to see that the test asks
//! the right thing.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use super::Policy;
use super::tests::{sandboxed, temp, tried};
use crate::paths::Real as _;

/// Operations and services that are shut, as the system names them.
const SHUT: [&str; 40] = [
    "lsopen",
    "user-preference-write",
    "hid-control",
    "authorization-right-obtain",
    "file-revoke",
    "generic-issue-extension",
    "mach-issue-extension",
    "iokit-issue-extension",
    "mach-priv-task-port",
    "mach-task-read",
    "mach-task-inspect",
    "device-microphone",
    "device-camera",
    "com.apple.AddressBook.ContactsAccountsService",
    "com.apple.CalendarAgent",
    "com.apple.CoreSimulator.CoreSimulatorService",
    "com.apple.FolderActionsDispatcher.XPCService",
    "com.apple.backgroundtaskmanagement",
    "com.apple.backgroundtaskmanagement.sfl",
    "com.apple.backgroundtaskmanagementagent",
    "com.apple.calaccessd.xpc",
    "com.apple.contactsd.persistence",
    "com.apple.coreservices.appleevents",
    "com.apple.coreservices.sharedfilelistd.xpc",
    "com.apple.coreservices.uasharedpasteboardmanager.xpc",
    "com.apple.coreservices.uauseractivitypasteboardclient.xpc",
    "com.apple.homed.xpc",
    "com.apple.locationd.desktop.registration",
    "com.apple.lsd.modifydb",
    "com.apple.nsurlsessiond",
    "com.apple.nsurlsessiond-launchondemand",
    "com.apple.pasteboard.1",
    "com.apple.photos.service",
    "com.apple.pluginkit.pkd",
    "com.apple.remindd",
    "com.apple.replayd",
    "com.apple.dt.testmanagerd.control",
    "com.apple.testmanagerd.control",
    "com.apple.xpc.loginitemregisterd",
    "com.apple.xpc.smd",
];

/// Services shut like every other that is not on the list, which the owner may open: what they would do is in
/// `docs/agents/sandbox.md`. The last is no service at all.
const SHUT_UNLESS_OPENED: [&str; 16] = [
    "com.apple.CARenderServer",
    "com.apple.DiskArbitration.diskarbitrationd",
    "com.apple.FontObjectsServer",
    "com.apple.coreservices.launchservicesd",
    "com.apple.coreservices.quarantine-resolver",
    "com.apple.diagnosticd",
    "com.apple.distributed_notifications@Uv3",
    "com.apple.fonts",
    "com.apple.metadata.mds",
    "com.apple.security.syspolicy",
    "com.apple.system.hdiejectd.xpc",
    "com.apple.system.opendirectoryd.api",
    "com.apple.tccd",
    "com.apple.trustd",
    "com.apple.windowserver.active",
    "com.glut-ai.no-such-service",
];

/// The program that tries the ways out, built in a folder that goes with the test.
fn probe() -> PathBuf {
    let folder = temp("outside-probe");
    let (source, program) = (folder.join("outside.c"), folder.join("probe"));
    std::fs::write(&source, include_str!("outside.c")).unwrap();
    let built = Command::new("/usr/bin/cc")
        .args([
            "-Wno-deprecated-declarations",
            "-framework",
            "ApplicationServices",
            "-o",
        ])
        .args([&program, &source])
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    program
}

/// What `script` says without the sandbox.
fn open(script: &str) -> String {
    let out = Command::new("/bin/sh")
        .args(["-c", script])
        .stdin(Stdio::null())
        .output();
    String::from_utf8_lossy(&out.unwrap().stdout).into_owned()
}

fn policy(root: &Path) -> Policy {
    Policy::new(root, Path::new("/nonexistent"), &[], &[])
}

/// Writes a bundle at `bundle` whose program is `runs`, called `name`.
fn bundle(bundle: &Path, name: &str, kind: &str, runs: &Path) {
    let programs = bundle.join("Contents/MacOS");
    std::fs::create_dir_all(&programs).unwrap();
    std::fs::copy(runs, programs.join(name)).unwrap();
    let about = format!(
        "<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>com.glut-ai.probe.{name}</string>\
         <key>CFBundleExecutable</key><string>{name}</string><key>CFBundlePackageType</key><string>{kind}</string>\
         <key>LSBackgroundOnly</key><true/><key>XPCService</key><dict><key>ServiceType</key>\
         <string>Application</string></dict></dict></plist>"
    );
    std::fs::write(bundle.join("Contents/Info.plist"), about).unwrap();
}

#[test]
fn what_acts_or_looks_for_a_command_is_shut() {
    if !tried() {
        return;
    }
    let probe = probe();
    let root = temp("outside-asks");
    let all: Vec<&str> = SHUT.into_iter().chain(SHUT_UNLESS_OPENED).collect();
    let asks = format!("'{}' ask {}", probe.display(), all.join(" "));
    let (inside, open) = (sandboxed(&policy(&root), &asks), open(&asks));
    for shut in &all {
        assert!(inside.contains(&format!("<{shut}> 1")), "{shut}: {inside}");
        assert!(open.contains(&format!("<{shut}> 0")), "{shut}: {open}");
    }

    // The owner opens the second kind by name, never the first, whatever stands in the file.
    let mut opened = policy(&root);
    opened.services = all.iter().map(|name| (*name).to_owned()).collect();
    let said = sandboxed(&opened, &asks);
    for shut in SHUT {
        assert!(said.contains(&format!("<{shut}> 1")), "{shut}: {said}");
    }
    for own in SHUT_UNLESS_OPENED {
        assert!(said.contains(&format!("<{own}> 0")), "{own}: {said}");
    }

    // The switch for windows opens what those need, and nothing else.
    let mut choices = super::choices::Choices::default();
    choices.set_windows(true);
    let mut windows = policy(&root);
    windows.services = choices.opened();
    let said = sandboxed(&windows, &asks);
    for asked in &all {
        let open = super::services::WINDOWS.contains(asked);
        let told = format!("<{asked}> {}", if open { 0 } else { 1 });
        assert!(said.contains(&told), "{told}: {said}");
    }
}

/// A browser's processes find each other by a name with a process id in it: that name alone, and no other program's.
#[test]
fn only_the_browsers_a_test_starts_find_their_own_processes() {
    if !tried() {
        return;
    }
    let probe = probe();
    let root = temp("outside-browsers");
    let names = |policy: &Policy, names: &[&str]| {
        let quoted: Vec<String> = names.iter().map(|name| format!("'{name}'")).collect();
        sandboxed(
            policy,
            &format!("'{}' ask {}", probe.display(), quoted.join(" ")),
        )
    };
    let (own, app) = (
        "org.chromium.Chromium.MachPortRendezvousServer.812",
        "com.example.App.MachPortRendezvousServer.812",
    );
    let others = [
        app,
        "com.google.Chrome.MachPortRendezvousServer.812",
        "org.chromium.Chromium.MachPortRendezvousServer.812.x",
        "org.chromium.ChromiumxMachPortRendezvousServer.812",
        "x.org.chromium.Chromium.MachPortRendezvousServer.812",
    ];
    let said = names(&policy(&root), &[&[own], &others[..]].concat());
    assert!(said.contains(&format!("<{own}> 0")), "{said}");
    for other in others {
        assert!(said.contains(&format!("<{other}> 1")), "{other}: {said}");
    }
    let mut opened = policy(&root);
    opened.services = vec!["com.example.App.MachPortRendezvousServer.*".into()];
    let said = names(
        &opened,
        &[
            app,
            "com.example.App.Other.812",
            "com.example.App.MachPortRendezvousServer.x",
            "com.example.App.MachPortRendezvousServer.8.x",
        ],
    );
    assert_eq!(said.matches("> 0").count(), 1, "{said}");
    assert!(said.contains(&format!("<{app}> 0")), "{said}");
}

/// Neither by Launch Services nor by launchd, which starts what an app brings along in its own bundle.
#[test]
fn no_app_a_command_wrote_runs_outside() {
    if !tried() {
        return;
    }
    let probe = probe();
    let (root, elsewhere) = (temp("outside-app"), temp("outside-marks"));
    let marks = root.join("marks.sh");
    let mark = elsewhere.join("app");
    std::fs::write(&marks, format!("#!/bin/sh\necho > '{}'\n", mark.display())).unwrap();
    let runs = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(&marks, runs).unwrap();
    let app = root.join("Marks.app");
    bundle(&app, "marks", "APPL", &marks);
    let opens = format!("'{}' open '{}'", probe.display(), app.display());
    // Without a service it asks first the app is not even found (`kLSApplicationNotFoundErr`).
    let said = sandboxed(&policy(&root), &opens);
    assert!(said.contains("opened -10814"), "{said}");
    // With it, `permErr`: refused, not failed for another reason. No try without the sandbox: it would keep the app in
    // the owner's list of programs.
    let mut found = policy(&root);
    found.services = vec!["com.apple.coreservices.quarantine-resolver".into()];
    let said = sandboxed(&found, &opens);
    assert!(said.contains("opened -54"), "{said}");
    std::thread::sleep(Duration::from_millis(500));
    assert!(!mark.exists(), "{said}");

    let app = root.join("Asks.app");
    bundle(&app, "asks", "APPL", &probe);
    bundle(
        &app.join("Contents/XPCServices/service.xpc"),
        "service",
        "XPC!",
        &probe,
    );
    let calls = |mark: &Path| {
        let asks = app.join("Contents/MacOS/asks");
        format!(
            "'{}' call com.glut-ai.probe.service '{}'",
            asks.display(),
            mark.display()
        )
    };
    let (shut, free) = (elsewhere.join("shut"), elsewhere.join("free"));
    let said = sandboxed(&policy(&root), &calls(&shut));
    assert!(said.contains("service refused") && !shut.exists(), "{said}");
    let said = open(&calls(&free));
    assert!(said.contains("service answered") && free.exists(), "{said}");
}

#[test]
fn no_command_writes_the_settings_of_another_program() {
    if !tried() {
        return;
    }
    let root = temp("outside-settings");
    let name = format!("com.glut-ai.probe-{}", std::process::id());
    let said = sandboxed(
        &policy(&root),
        &format!("defaults write {name} word x; echo rc=$?"),
    );
    let was_there = open(&format!(
        "defaults delete {name} 2>/dev/null && echo written"
    ));
    // Nor one here: it would write into the owner's own settings.
    let refused = said.contains("Could not write domain") && said.contains("rc=1");
    assert!(refused && was_there.is_empty(), "{said}{was_there}");
}

/// The preferences service reads a program's settings for whoever names the program, whatever is said of the file.
#[test]
fn settings_the_owner_shut_are_not_handed_out_by_another_program() {
    let Some(home) = std::env::var_os("HOME").filter(|_| tried()) else {
        return;
    };
    // The one test that looks at the settings of whoever runs it, for the service knows no others: only their length is
    // counted, nothing is written. Without any it answers in less.
    const EMPTY: usize = 400;
    let (root, home) = (temp("outside-settings"), Path::new(&home).real().unwrap());
    let settings = home.join("Library/Preferences");
    let length = |shut: &[PathBuf], program: &str| -> usize {
        let policy = Policy::new(&root, &home, &[], shut);
        let said = sandboxed(
            &policy,
            &format!("defaults export {program} - 2>/dev/null | wc -c"),
        );
        said.trim().parse().unwrap()
    };
    let file = |name: &str| vec![settings.join(name)];
    for (program, name) in [
        ("com.apple.finder", "com.apple.finder.plist"),
        ("-g", ".GlobalPreferences.plist"),
    ] {
        if length(&[], program) <= EMPTY {
            eprintln!("not tried: no settings of {program} here");
            continue;
        }
        assert!(length(&file(name), program) <= EMPTY, "{name}");
        assert!(
            length(std::slice::from_ref(&settings), program) <= EMPTY,
            "all, {name}"
        );
        assert!(
            length(&file("org.example.app.plist"), program) > EMPTY,
            "another's, {name}"
        );
    }
}

/// A program outside that looks a name up would talk to the command that took it, or find its own name taken.
#[test]
fn a_command_takes_no_name_others_ask_for() {
    if !tried() {
        return;
    }
    let (probe, root) = (probe(), temp("outside-names"));
    let number = std::process::id();
    let [free, of_a_browser, opened] = [
        "com.glut-ai.probe",
        "org.chromium.Chromium.MachPortRendezvousServer",
        "com.glut-ai.opened",
    ]
    .map(|name| format!("{name}.{number}"));
    let take = format!("'{}' take {free} {of_a_browser} {opened}", probe.display());
    let mut policy = policy(&root);
    policy.services = vec!["com.glut-ai.opened.*".into()];
    let inside = sandboxed(&policy, &take);
    let taken = |name: &str, how: u8| inside.contains(&format!("<{name}> taken {how}"));
    assert!(
        taken(&free, 0) && taken(&of_a_browser, 1) && taken(&opened, 1),
        "{inside}"
    );
    let outside = Command::new(&probe).args(["take", &free]).output().unwrap();
    let outside = String::from_utf8_lossy(&outside.stdout).into_owned();
    assert!(outside.contains("taken 1"), "{outside}");
}

/// Whoever reads the terminal Glut runs in can type into it, and so answer Glut's own questions.
#[test]
fn no_command_uses_a_terminal() {
    if !tried() {
        return;
    }
    let probe = probe();
    let root = temp("outside-terminal");
    let in_terminal = |program: &Path, args: &mut dyn Iterator<Item = &std::ffi::OsStr>| {
        let mut command = Command::new(&probe);
        command
            .arg("in-terminal")
            .arg(program)
            .args(args)
            .stdin(Stdio::null());
        String::from_utf8_lossy(&command.output().unwrap().stdout).into_owned()
    };
    let found = super::scan::Found::default();
    let mut shut = policy(&root).command(&probe, &root, &found, None).unwrap();
    shut.arg("use");
    let inside = in_terminal(Path::new(shut.get_program()), &mut shut.get_args());
    let open = in_terminal(&probe, &mut [std::ffi::OsStr::new("use")].into_iter());
    let all = |said: &str, what: &str| {
        said.contains("</dev/tty>")
            && said.contains("</dev/ttys")
            && said.matches(what).count() == 2
    };
    assert!(all(&inside, "reads 0, writes 0, types 0"), "{inside}");
    assert!(all(&open, "reads 1, writes 1, types 1"), "{open}");

    // Nor from a terminal the command opened itself, which gives it the right to that one alone.
    let probe_use = format!("script -q /dev/null '{}' use", probe.display());
    let mut own = policy(&root)
        .command(Path::new("/bin/sh"), &root, &found, None)
        .unwrap();
    own.args(["-c", &probe_use]);
    let inside = in_terminal(Path::new(own.get_program()), &mut own.get_args());
    assert!(all(&inside, "reads 0, writes 0, types 0"), "{inside}");
}

/// What tests of terminal programs, `script` and `expect` need: a new terminal is the command's own.
#[test]
fn a_command_opens_a_terminal_of_its_own() {
    if !tried() {
        return;
    }
    let root = temp("outside-own-terminal");
    let said = sandboxed(
        &policy(&root),
        "script -q /dev/null sh -c 'test -t 0 && test -t 1 && echo in a terminal'",
    );
    assert!(said.contains("in a terminal"), "{said}");
}

/// A debugger in the sandbox stays with what the command started: a program outside would run its code there.
#[test]
fn no_debugger_gets_into_a_program_outside() {
    // Without the developer mode, or for an account that may not debug, macOS would ask for a password on the screen.
    let may = open("/usr/sbin/DevToolsSecurity -status; id -Gn");
    let lldb = open("xcrun -f lldb 2>/dev/null");
    let lldb = lldb.trim();
    if !tried() || !may.contains("enabled") || !may.contains("_developer") || lldb.is_empty() {
        eprintln!("not tried: no sandbox, no lldb, or macOS would ask for a password: {may}");
        return;
    }
    let probe = probe();
    let root = temp("outside-debugger");
    // Not a program of the system's, which no debugger gets into anyway.
    let waits = format!("'{}' wait", probe.display());
    let mut other = Command::new(&probe).arg("wait").spawn().unwrap();
    let into = |pid: &str| {
        format!(
            "perl -e 'alarm 60; exec @ARGV' '{lldb}' --no-lldbinit --batch -p {pid} -o 'expr (int)getpid()' \
             -o detach 2>&1 </dev/null"
        )
    };
    let foreign = sandboxed(&policy(&root), &into(&other.id().to_string()));
    let own = format!("{waits} & at=$!; sleep 0.3; {}; kill $at", into("$at"));
    let started = sandboxed(&policy(&root), &own);
    other.kill().unwrap();
    let _ = other.wait();
    assert!(foreign.contains("attach failed"), "{foreign}");
    assert!(started.contains("(int) $0 = "), "{started}");
}
