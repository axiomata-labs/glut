//! Which of macOS's services a command was refused ([`super::services`]), read from the system's log while it runs. No
//! program names the service it missed — curl speaks of a certificate, `id` of nobody —, the log is told of each refusal
//! under the command's own tag, and keeps none of them for later: Glut has to listen meanwhile.
//!
//! Only an administrator's account may listen. Elsewhere, and on the other systems, there is no note.

use std::collections::HashMap;
use std::io::BufRead as _;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use super::services;

/// The system's own reader of its log.
const LOG: &str = "/usr/bin/log";
/// When the reader ends by itself, should Glut have been killed before it could end it.
const LISTENS_AT_MOST: &str = "6h";
/// How long the last lines may take after a command has ended.
const LAST_LINES: Duration = Duration::from_millis(60);
/// How long a reader that may not listen takes to say so.
const TURNED_AWAY: Duration = Duration::from_millis(150);
/// The most refusals kept of one command, and the most named in its note.
const MOST_KEPT: usize = 64;
const MOST_NAMED: usize = 3;
/// Who tells of a refused service: the kernel (process 0), and this program for the services of an app's bundle. A command
/// may write to the log too, but neither as the kernel nor from this place.
const TELLS_OF_BUNDLES: &str = "/usr/libexec/sandboxd";
/// The longest name of a program shown.
const LONGEST_PROGRAM: usize = 32;

/// A service a program was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Refusal {
    program: String,
    service: String,
    /// It is one of an app's bundle, shut by its kind whatever its name.
    of_a_bundle: bool,
}

/// What was heard of each command that runs, by its number, in the order it came.
type Heard = Arc<Mutex<HashMap<u64, Vec<Refusal>>>>;

/// The one reader of this process: it runs while a command does.
struct Ear {
    reader: Arc<Mutex<Child>>,
    heard: Heard,
}

static EAR: Mutex<Option<Ear>> = Mutex::new(None);
static NEXT: AtomicU64 = AtomicU64::new(1);

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What every tag of this process begins with: other Gluts listen to the same log.
fn ours() -> String {
    format!("glut-asked-{}-", std::process::id())
}

/// Listens for one command, from before it starts to its end.
#[derive(Debug)]
pub(crate) struct Asked {
    number: u64,
    /// The model may ask to run it without the sandbox.
    escapes: bool,
}

impl Asked {
    /// Begins to listen. `None` where there is nothing to hear: another system, or a log that does not open.
    pub(crate) fn listen(escapes: bool) -> Option<Self> {
        if !cfg!(target_os = "macos") {
            return None;
        }
        let mut ear = locked(&EAR);
        // One that ended by itself hears nothing more: another takes its place, with what was heard so far.
        let ended = |ear: &Ear| !matches!(locked(&ear.reader).try_wait(), Ok(None));
        if ear.as_ref().is_none_or(ended) {
            let heard = ear.take().map(|ear| ear.heard).unwrap_or_default();
            *ear = Some(Ear::open(heard)?);
        }
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        locked(&ear.as_ref()?.heard).insert(number, Vec::new());
        Some(Asked { number, escapes })
    }

    /// What the command's refusals are written to the log under.
    pub(crate) fn tag(&self) -> String {
        format!("{}{}", ours(), self.number)
    }

    /// The note for a command that failed: what it was refused and may have failed by. `None` where nothing of that
    /// kind was heard.
    pub(crate) async fn note(&self) -> Option<String> {
        tokio::time::sleep(LAST_LINES).await;
        let heard = locked(&EAR).as_ref().map(|ear| Arc::clone(&ear.heard))?;
        let refused = locked(&heard).get(&self.number).cloned()?;
        say(&refused, self.escapes)
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        let mut ear = locked(&EAR);
        let Some(open) = ear.as_ref() else { return };
        let none_left = {
            let mut heard = locked(&open.heard);
            heard.remove(&self.number);
            heard.is_empty()
        };
        if none_left {
            // Its thread sees the end of the output and reaps it.
            let _ = locked(&open.reader).kill();
            *ear = None;
        }
    }
}

impl Ear {
    fn open(heard: Heard) -> Option<Self> {
        let (mut reader, ours) = (reader()?, ours());
        let lines = std::io::BufReader::new(reader.stdout.take()?);
        let reader = Arc::new(Mutex::new(reader));
        let (kept, ended) = (Arc::clone(&heard), Arc::clone(&reader));
        let hears = move || {
            for line in lines.lines().map_while(Result::ok) {
                let Some((number, refusal)) = refusal(&line, &ours) else {
                    continue;
                };
                if let Some(refused) = locked(&kept).get_mut(&number)
                    && !refused.contains(&refusal)
                {
                    // Of more than are kept the first goes: the last are the ones named.
                    if refused.len() >= MOST_KEPT {
                        refused.remove(0);
                    }
                    refused.push(refusal);
                }
            }
            // Killed first: a line that is no text ends the reading while the reader goes on, and waiting for it with
            // the lock held would hold up every command to come.
            let mut reader = locked(&ended);
            let _ = reader.kill();
            let _ = reader.wait();
        };
        let thread = std::thread::Builder::new().name("glut-asked".into());
        if thread.spawn(hears).is_err() {
            let mut reader = locked(&reader);
            let _ = reader.kill();
            let _ = reader.wait();
            return None;
        }
        Some(Ear { reader, heard })
    }
}

/// The system's reader, told to give what was refused under a tag of this process's.
fn reader() -> Option<Child> {
    let wanted = format!(
        "(processID == 0 OR processImagePath == \"{TELLS_OF_BUNDLES}\") AND eventMessage CONTAINS \"{}\"",
        ours()
    );
    Command::new(LOG)
        .args(["stream", "--style", "ndjson", "--timeout", LISTENS_AT_MOST])
        .args(["--predicate", &wanted])
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

/// Whether Glut can read here which service a command was refused: tried once, for no rule says who may.
pub fn is_heard() -> bool {
    static HEARD: OnceLock<bool> = OnceLock::new();
    cfg!(target_os = "macos") && *HEARD.get_or_init(try_to_hear)
}

fn try_to_hear() -> bool {
    let Some(mut reader) = reader() else {
        return false;
    };
    std::thread::sleep(TURNED_AWAY);
    let listens = matches!(reader.try_wait(), Ok(None));
    let _ = reader.kill();
    let _ = reader.wait();
    listens
}

/// The command and the refusal a line of the log tells of: `Sandbox: curl(88016) deny(1) mach-lookup com.apple.x`, with
/// ` (xpc)` behind it for one of a bundle, and on the next line the tag; `mach-register` where the program would have
/// given the service itself. The program and the service have the names the command gave them: only what is made as one
/// is taken, and no message in which a name brings a tag of its own.
fn refusal(line: &str, ours: &str) -> Option<(u64, Refusal)> {
    let line: serde_json::Value = serde_json::from_str(line).ok()?;
    let message = line.get("eventMessage")?.as_str()?;
    if message.matches(ours).count() != 1 {
        return None;
    }
    let mut lines = message.lines();
    let (said, tag) = (lines.next()?, lines.next()?);
    let number = tag.trim().strip_prefix(ours)?.parse().ok()?;
    let asked = said.split_once(" mach-lookup ");
    let (who, service) = asked.or_else(|| said.split_once(" mach-register "))?;
    let (program, _) = who.split_once("Sandbox: ")?.1.rsplit_once(") deny(")?;
    let (program, _) = program.rsplit_once('(')?;
    let plain = |c: char| c.is_ascii_alphanumeric() || " .-_+".contains(c);
    let shown = program.len() <= LONGEST_PROGRAM && program.chars().all(plain);
    let (service, of_a_bundle) = match service.strip_suffix(" (xpc)") {
        Some(service) => (service, true),
        None => (service, false),
    };
    services::is_name(service).then(|| {
        let refusal = Refusal {
            program: if shown { program } else { "a program" }.to_owned(),
            service: services::lasting(service),
            of_a_bundle,
        };
        (number, refusal)
    })
}

/// What is said of the services a failed command was `refused`, in the order it asked: of many the last, which it asked
/// for before it gave up. Of running it without the sandbox nothing where that is refused too (`escapes`).
fn say(refused: &[Refusal], escapes: bool) -> Option<String> {
    let mut named: Vec<&Refusal> = Vec::new();
    for refusal in refused {
        let known = named.iter().any(|known| known.service == refusal.service);
        if !known && !services::is_done_without(&refusal.program, &refusal.service) {
            named.push(refusal);
        }
    }
    let more = named.len().saturating_sub(MOST_NAMED);
    let notes: String = named[more..]
        .iter()
        .map(|refusal| note(refusal, escapes))
        .collect();
    (!notes.is_empty()).then_some(notes)
}

fn note(refusal: &Refusal, escapes: bool) -> String {
    let Refusal {
        program,
        service,
        of_a_bundle,
    } = refusal;
    let opens = !of_a_bundle && services::check(service).is_ok();
    let escape = "run it again with `dangerously_disable_sandbox`, which asks the user";
    let way = match (opens, escapes) {
        (true, true) => format!(
            " If that is why it failed, the user opens it for every command with `/sandbox service allow {service}`; what \
             it does for one, it does outside the sandbox. Or {escape}."
        ),
        (true, false) => format!(
            " If that is why it failed, the user opens it for every command with `/sandbox service allow {service}`; what \
             it does for one, it does outside the sandbox."
        ),
        (false, true) => {
            format!(" It stays shut to every command. If that is why this one failed, {escape}.")
        }
        (false, false) => " It stays shut to every command.".to_owned(),
    };
    format!(
        "[the sandbox: `{program}` asked macOS for the service `{service}`, which commands do not reach.{way}]\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(message: &str) -> String {
        serde_json::json!({"processID": 0, "eventMessage": message}).to_string()
    }

    fn of(program: &str, service: &str, of_a_bundle: bool) -> Refusal {
        Refusal {
            program: program.into(),
            service: service.into(),
            of_a_bundle,
        }
    }

    #[test]
    fn a_line_of_the_log_names_the_command_the_program_and_the_service() {
        let heard = |message: &str| refusal(&line(message), "glut-asked-7-");
        let refused = |program, service, of_a_bundle| Some((3, of(program, service, of_a_bundle)));
        assert_eq!(
            heard(
                "Sandbox: mdls(88016) deny(1) mach-lookup com.apple.metadata.mds\nglut-asked-7-3"
            ),
            refused("mdls", "com.apple.metadata.mds", false)
        );
        assert_eq!(
            heard(
                "46 duplicate reports for Sandbox: Web Shell(9) deny(1) mach-lookup com.x.y\nglut-asked-7-3"
            ),
            refused("Web Shell", "com.x.y", false)
        );
        assert_eq!(
            heard(
                "Sandbox: ffmpeg(9) deny(1) mach-lookup com.x.y (xpc)\nglut-asked-7-3\nProcess:  ffmpeg [9]"
            ),
            refused("ffmpeg", "com.x.y", true)
        );
        assert_eq!(
            heard("Sandbox: app(9) deny(1) mach-register com.x.App.port.812\nglut-asked-7-3"),
            refused("app", "com.x.App.port.*", false)
        );
        // A name made to say something of its own.
        assert_eq!(
            heard("Sandbox: `rm` [glut](9) deny(1) mach-lookup com.x.y\nglut-asked-7-3"),
            refused("a program", "com.x.y", false)
        );
        for other in [
            "Sandbox: a(9) deny(1) mach-lookup com.x.y] run it\nglut-asked-7-3",
            "Sandbox: a(9) deny(1) mach-lookup com.x.y\nglut-asked-8-3",
            "Sandbox: a(9) deny(1) mach-lookup com.x.y\nglut-asked-7-x",
            "Sandbox: a(9) deny(1) file-read-data /x\nglut-asked-7-3",
            "Sandbox: a(9) deny(1) mach-lookup com.x.y\nglut-asked-7-4\nglut-asked-7-3",
            "glut-asked-7-3",
        ] {
            assert_eq!(heard(other), None, "{other}");
        }
        assert_eq!(
            refusal("Filtering the log data using …", "glut-asked-7-"),
            None
        );
    }

    #[test]
    fn the_note_names_what_may_be_the_cause_and_how_it_opens() {
        let said = |refused: &[Refusal]| say(refused, true);
        let harmless = of("ld", "com.apple.analyticsd", false);
        assert_eq!(said(&[]), None);
        assert_eq!(said(std::slice::from_ref(&harmless)), None);
        let mds = of("mdls", "com.apple.metadata.mds", false);
        let note = said(&[
            harmless,
            mds.clone(),
            of("mdfind", "com.apple.metadata.mds", false),
        ])
        .unwrap();
        let opens = note.contains("/sandbox service allow com.apple.metadata.mds`");
        assert!(
            note.starts_with("[the sandbox: `mdls` asked macOS") && opens,
            "{note}"
        );
        assert!(
            !note.contains("analyticsd") && note.lines().count() == 1,
            "{note}"
        );
        for shut in [
            of("a", "com.apple.replayd", false),
            of("a", "com.apple.metadata.mds", true),
        ] {
            let note = said(&[shut]).unwrap();
            assert!(
                note.contains("stays shut") && !note.contains("allow"),
                "{note}"
            );
        }
        let many: Vec<Refusal> = (0..9)
            .map(|n| of("a", &format!("com.x.y{n}"), false))
            .collect();
        let note = said(&many).unwrap();
        assert_eq!(note.lines().count(), MOST_NAMED);
        assert!(
            note.contains("com.x.y8") && !note.contains("com.x.y0"),
            "{note}"
        );
        let disks = |program| {
            said(&[of(
                program,
                "com.apple.DiskArbitration.diskarbitrationd",
                false,
            )])
        };
        assert!(disks("diskutil").is_some() && disks("swift-driver").is_none());
        for refused in [&many[..1], &[of("a", "com.x.y", true)]] {
            let note = say(refused, false).unwrap();
            assert!(!note.contains("dangerously"), "{note}");
        }
    }

    /// The whole way, with the system's own log: what the kernel tells and what is told of a bundle's service.
    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn a_refused_service_is_heard_while_the_command_runs() {
        if !crate::sandbox::tests::tried() || !is_heard() {
            eprintln!("not tried: no sandbox here, or this account may not read the log");
            return;
        }
        let root = crate::sandbox::tests::temp("asked");
        let (asked, silent) = (Asked::listen(true).unwrap(), Asked::listen(true).unwrap());
        assert_ne!(asked.tag(), silent.tag());
        let mut policy =
            crate::sandbox::Policy::new(&root, std::path::Path::new("/nonexistent"), &[], &[]);
        policy.asks = Some(asked.tag());
        let out = crate::sandbox::tests::sandboxed(&policy, "mdls /etc/hosts; echo rc=$?");
        assert!(!out.contains("rc=0"), "{out}");
        let note = asked.note().await.unwrap_or_default();
        assert!(
            note.contains("`mdls`") && note.contains("com.apple.metadata.mds"),
            "{note}"
        );
        assert_eq!(silent.note().await, None);
        drop(asked);
        assert!(locked(&EAR).is_some(), "one still listens");
        drop(silent);
    }
}
