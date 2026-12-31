//! Which of macOS's services a command may ask. Seatbelt holds the command, not the service: what one does for it is
//! done outside the sandbox. So all are shut but a short list, each looked at by itself (how, and what was struck:
//! `docs/agents/sandbox.md`), and those the owner opens by name ([`super::choices::Choices::services`]).

use std::fmt::Write as _;

/// What every command reaches: services that tell it something or take a line for the log. None starts a program for
/// it, writes a place it may not write, or shows it what it may not read.
const OPEN: [&str; 15] = [
    // Users and groups by name: `id`, `whoami`, `ls -l`, Go's `os/user`.
    "com.apple.system.opendirectoryd.libinfo",
    "com.apple.system.opendirectoryd.membership",
    // The user's own temporary folder.
    "com.apple.bsd.dirhelper",
    // The log and the C library's notifications, which every program asks for as it starts.
    "com.apple.logd",
    "com.apple.system.logger",
    "com.apple.system.notification_center",
    // Settings, to read; writing them is an operation of its own (`user-preference-write`), shut.
    "com.apple.cfprefsd.daemon",
    "com.apple.cfprefsd.agent",
    // Which kinds of files and programs there are (`sips`, AppKit); what would change it is `lsd.modifydb`, shut.
    "com.apple.lsd.mapdb",
    // What changes below a folder, for a watcher (vite, jest): no name out of a folder the command may not read.
    "com.apple.FSEvents",
    // `caffeinate`, `pmset -g`.
    "com.apple.PowerManagement.control",
    // Name servers and proxies, to read.
    "com.apple.SystemConfiguration.configd",
    "com.apple.SystemConfiguration.DNSConfiguration",
    // Whether a certificate is good: without them curl, Go, uv and Swift reach nothing over TLS. They act on the
    // address in a certificate a command hands them, the one known way past the network gate, left open on purpose.
    "com.apple.trustd.agent",
    "com.apple.TrustEvaluationAgent",
];

/// The name Chromium's own processes find each other by, its process id at the end: a headless browser and Electron
/// under test start nothing without it. No other program's name is let through so: the owner's browser has one too.
const BROWSERS: &str =
    r"^(org\.chromium\.Chromium|com\.github\.Electron)\.MachPortRendezvousServer\.[0-9]+$";

/// What a program with a window needs, the window server first: one switch of the owner's opens both
/// (`/sandbox windows on`). Through the first a command also moves the mouse and draws over other windows.
pub(crate) const WINDOWS: [&str; 2] = [
    "com.apple.windowserver.active",
    "com.apple.coreservices.launchservicesd",
];

/// How the names begin that stay shut though the owner opened them: through these a command got outside, or looks at the
/// owner by a right their terminal was given. A begin, not a whole name: one service has several.
const STAYS_SHUT: [&str; 24] = [
    "com.apple.AddressBook",
    "com.apple.CalendarAgent",
    "com.apple.CoreSimulator",
    "com.apple.FolderActionsDispatcher",
    "com.apple.backgroundtaskmanagement",
    "com.apple.calaccessd",
    "com.apple.contactsd",
    "com.apple.coreservices.appleevents",
    "com.apple.coreservices.sharedfilelistd",
    "com.apple.coreservices.uasharedpasteboard",
    "com.apple.coreservices.uauseractivitypasteboardclient",
    "com.apple.dt.testmanagerd",
    "com.apple.homed",
    "com.apple.locationd",
    "com.apple.lsd.modifydb",
    "com.apple.nsurlsessiond",
    "com.apple.pasteboard",
    "com.apple.photos.service",
    "com.apple.pluginkit",
    "com.apple.remindd",
    "com.apple.replayd",
    "com.apple.testmanagerd",
    "com.apple.xpc.loginitemregisterd",
    "com.apple.xpc.smd",
];

/// How the names begin that programs ask for and do well without (measured with some forty developer commands and two
/// browsers that worked with all of these shut): never told as what a command may have failed by.
const DONE_WITHOUT: [&str; 29] = [
    "com.apple.AppSSO",
    "com.apple.CARenderServer",
    "com.apple.CoreLocation",
    "com.apple.CoreServices.coreservicesd",
    "com.apple.CoreSimulator",
    "com.apple.DiskArbitration",
    "com.apple.MenuBarAgent",
    "com.apple.SecurityServer",
    "com.apple.SetStoreUpdateService",
    "com.apple.analyticsd",
    "com.apple.backupd",
    "com.apple.diagnosticd",
    "com.apple.distributed_notifications",
    "com.apple.dnssd",
    "com.apple.dock",
    "com.apple.hiservices",
    "com.apple.logd.events",
    "com.apple.lsd.advertisingidentifiers",
    "com.apple.mobileassetd",
    "com.apple.pasteboard",
    "com.apple.pbs",
    "com.apple.powerlog",
    "com.apple.securityd",
    "com.apple.spotlight",
    "com.apple.storekitagent",
    "com.apple.tccd",
    "com.apple.touchbarserver",
    "com.apple.window_proxies",
    "com.apple.windowmanager",
];

/// The longest name of a service taken.
const LONGEST: usize = 128;
/// The most services an owner opens: beyond that the sandbox is better left for one command.
pub const MOST: usize = 32;

/// Why a service is not opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfit {
    /// No name of a service.
    NoName,
    /// Every command reaches it already.
    Open,
    /// It stays shut whoever asks: a command would get outside through it.
    StaysShut,
    /// The Keychain's, which has a list of its own (`/keychain`).
    Keychain,
}

/// Whether `name` is made as a service's name is: nothing in it that means something in a profile or on the screen.
pub(crate) fn is_name(name: &str) -> bool {
    let parts = || name.split('.');
    name.len() <= LONGEST
        && parts().count() >= 2
        && parts().all(|part| !part.is_empty())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-_@".contains(c))
}

/// Whether `name` stays shut though the owner opened it.
pub(crate) fn stays_shut(name: &str) -> bool {
    begins(&STAYS_SHUT, name)
}

/// Whether `program` asks for `name` and does well without it.
pub(crate) fn is_done_without(program: &str, name: &str) -> bool {
    // Disks are its whole business; Swift's compiler asks for the same service and needs nothing of it.
    let needs_disks = program == "diskutil" && name.starts_with("com.apple.DiskArbitration");
    begins(&DONE_WITHOUT, name) && !needs_disks
}

fn begins(names: &[&str], name: &str) -> bool {
    names.iter().any(|begin| name.starts_with(begin))
}

/// The part before `.*`, where `name` ends so: a program that names its service by its process id has another one each
/// time. Three parts at least, and none of Apple's: never a whole family of the system's services.
fn family(name: &str) -> Option<&str> {
    let family = name.strip_suffix(".*")?;
    (family.split('.').count() >= 3 && !is_apples(family)).then_some(family)
}

fn is_apples(name: &str) -> bool {
    name.starts_with("com.apple.")
}

/// `name` as it can be opened for more than once: with `.*` for the asking program's own number at its end.
pub(crate) fn lasting(name: &str) -> String {
    let numbered = name
        .rsplit_once('.')
        .filter(|(_, number)| number.chars().all(|c| c.is_ascii_digit()));
    let lasting = numbered.map(|(family, _)| format!("{family}.*"));
    lasting
        .filter(|lasting| family(lasting).is_some())
        .unwrap_or_else(|| name.to_owned())
}

/// Whether the owner may open `name` to every command.
///
/// # Errors
///
/// Why not.
pub fn check(name: &str) -> Result<(), Unfit> {
    if !is_name(
        name.strip_suffix(".*")
            .map_or(name, |_| family(name).unwrap_or("")),
    ) {
        return Err(Unfit::NoName);
    }
    if OPEN.contains(&name) {
        return Err(Unfit::Open);
    }
    if crate::keychain::MACH_SERVICES.contains(&name) {
        return Err(Unfit::Keychain);
    }
    match stays_shut(name) {
        true => Err(Unfit::StaysShut),
        false => Ok(()),
    }
}

/// Those of `opened` that open something: what [`check`] turns down does not, whatever a file says.
pub(crate) fn counted(opened: &[String]) -> impl Iterator<Item = &str> {
    let named = opened.iter().map(String::as_str);
    named.filter(|name| check(name).is_ok())
}

/// The profile's rules: everything shut, then the list, the owner's own (`opened`) and the Keychain where the command
/// was given it, and last what stays shut. With a `tag`, each refusal is written to the system's log under it
/// ([`super::asked`]).
///
/// A service of an app's own bundle (XPC) is shut by its kind, for every name: it is looked for in the bundle that asks
/// first, so one let through by its name would be the name to take.
///
/// A name is taken by the command itself (`mach-register`) only where it may be looked up too, and never one of the
/// system's: a program outside that asks for a name would talk to the command, or find its own taken.
pub(super) fn rules(opened: &[String], keychain: bool, tag: Option<&str>) -> String {
    let told = tag.map_or_else(String::new, |tag| format!(" (with message \"{tag}\")"));
    let mut out = format!("(deny mach-lookup{told})\n(allow mach-lookup\n");
    let given = crate::keychain::MACH_SERVICES;
    let given = given.iter().filter(|_| keychain);
    for name in OPEN.iter().chain(given) {
        let _ = writeln!(out, "  (global-name \"{name}\")");
    }
    let mut own = format!("  (global-name-regex #\"{BROWSERS}\")\n");
    for name in counted(opened).take(MOST + WINDOWS.len()) {
        let filter = match family(name) {
            Some(family) => format!(
                "  (global-name-regex #\"^{}\\.[0-9]+$\")\n",
                family.replace('.', "\\.")
            ),
            None => format!("  (global-name \"{name}\")\n"),
        };
        match is_apples(name) {
            true => out.push_str(&filter),
            false => own.push_str(&filter),
        }
    }
    out.push_str(&own);
    let shut = STAYS_SHUT.map(|begin| begin.replace('.', "\\.")).join("|");
    let _ = write!(
        out,
        ")\n(deny mach-lookup{told}\n  (xpc-service-name-regex #\".\")\n  (global-name-regex #\"^({shut})\"))\n\
         (deny mach-register{told})\n(allow mach-register\n{own})\n"
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owner_opens_what_is_a_name_and_no_way_out() {
        let good = [
            "com.apple.metadata.mds",
            "com.apple.distributed_notifications@Uv3",
            "org.example.server",
            "com.example.App.MachPortRendezvousServer.*",
        ];
        for name in good {
            assert_eq!(check(name), Ok(()), "{name}");
        }
        let no_names = [
            "",
            "*",
            "mds",
            ".*",
            "com..x",
            "com.apple.*",
            "com.apple.x.y.*",
            "com.example.*",
            "com.example.a*",
            "com.example.a.*.b",
            "com.example.\"))(allow default)",
            "com.example.a b",
            "com.example.ä",
        ];
        for name in no_names {
            assert_eq!(check(name), Err(Unfit::NoName), "{name}");
        }
        assert_eq!(
            check(&format!("com.{}", "x".repeat(LONGEST))),
            Err(Unfit::NoName)
        );
        assert_eq!(check("com.apple.FSEvents"), Err(Unfit::Open));
        assert_eq!(check("com.apple.SecurityServer"), Err(Unfit::Keychain));
        for name in ["com.apple.nsurlsessiond", "com.apple.pasteboard.1"] {
            assert_eq!(check(name), Err(Unfit::StaysShut), "{name}");
        }
    }

    #[test]
    fn what_windows_need_is_shut_and_can_be_opened() {
        for name in WINDOWS {
            assert_eq!(check(name), Ok(()), "{name}");
            assert!(!is_done_without("a", name), "{name}");
        }
    }

    #[test]
    fn a_name_with_a_number_of_its_own_opens_by_its_family() {
        assert_eq!(
            lasting("com.example.App.Port.812"),
            "com.example.App.Port.*"
        );
        for name in [
            "com.apple.pasteboard.1",
            "com.example.7",
            "com.apple.metadata.mds",
        ] {
            assert_eq!(lasting(name), name);
        }
    }

    #[test]
    fn nothing_open_stays_shut_and_what_stays_shut_comes_last() {
        for name in OPEN {
            assert!(
                is_name(name) && !stays_shut(name) && !is_done_without("a", name),
                "{name}"
            );
        }
        let by_hand = [
            "com.apple.replayd",
            "x\"",
            "org.example.server",
            "com.example.App.port.*",
        ];
        let rules = rules(&by_hand.map(str::to_owned), false, Some("glut-1"));
        assert!(
            rules.starts_with("(deny mach-lookup (with message \"glut-1\"))\n"),
            "{rules}"
        );
        assert!(
            rules.contains("(global-name \"org.example.server\")"),
            "{rules}"
        );
        assert!(
            rules.contains(r"^com\.example\.App\.port\.[0-9]+$"),
            "{rules}"
        );
        assert!(
            !rules.contains("(global-name \"com.apple.replayd\")") && !rules.contains("x\""),
            "{rules}"
        );
        assert!(!rules.contains("SecurityServer"), "{rules}");
        // Taken by a command are its own names, none of the system's.
        let (_, taken) = rules.split_once("(allow mach-register").unwrap();
        assert!(
            taken.contains("org.example.server") && !taken.contains("com.apple"),
            "{rules}"
        );
        let (allowed, last) = rules.rsplit_once("(deny mach-lookup").unwrap();
        assert!(
            allowed.contains("(allow mach-lookup") && !last.contains("(allow mach-lookup"),
            "{rules}"
        );
        assert!(super::rules(&[], true, None).contains("com.apple.SecurityServer"));
    }
}
