//! The Windows sandbox as a command meets it, with this build's `glut` as the starter and the helper. Windows only.

#![cfg(windows)]

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpListener;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use glut::paths::Real as _;
use glut::permissions::{Gate, Mode, Nobody, RuleSet};
use glut::sandbox::Policy;
use glut::sandbox::scan::{Found, Watch, search};
use glut::tools::Toolbox;
use glut::tools::shell::{ShellOptions, shell_tools};
use glut::wire::{Line, Listener};

/// Whether the sandbox is here. Where it is meant to be (`GLUT_EXPECT_SANDBOX`, set for Windows 11 on GitHub), its
/// absence is a failure; a Windows Server and an older Windows have none.
fn sandboxed() -> bool {
    glut::sandbox::windows::use_helper(PathBuf::from(env!("CARGO_BIN_EXE_glut")));
    let Some(why) = glut::sandbox::unavailable() else {
        return true;
    };
    assert!(
        std::env::var_os("GLUT_EXPECT_SANDBOX").is_none(),
        "no sandbox: {why}"
    );
    eprintln!("skipped, no sandbox here: {why}");
    false
}

/// Runs `line` as a command through the starter — and the helper, where there is a proxy at `port` — while `held` stay
/// where they are. It reads the whole machine and writes the temporary folder.
fn through_the_starter(name: &str, port: Option<u16>, held: &[PathBuf], line: &str) -> Output {
    told(name, port, held, line, "")
}

/// The same, with `input` for the command to read.
fn told(name: &str, port: Option<u16>, held: &[PathBuf], line: &str, input: &str) -> Output {
    let temp = std::env::temp_dir().real().unwrap();
    let plan = temp.join(format!("glut-plan-{name}-{}", std::process::id()));
    glut::own::goes_with_the_test(&plan);
    let drives: Vec<PathBuf> = ["C:\\", "D:\\"].map(PathBuf::from).into();
    let drives: Vec<&PathBuf> = drives.iter().filter(|drive| drive.is_dir()).collect();
    let none: [&Path; 0] = [];
    let told = serde_json::json!({
        "proxy": port, "held": held, "places": {"read": drives, "write": [temp], "shut": none}
    });
    std::fs::write(&plan, told.to_string()).unwrap();
    let mut ran = Command::new(env!("CARGO_BIN_EXE_glut"))
        .arg("--glut-sandbox-start")
        .arg(&plan)
        .arg("--")
        .raw_arg(line)
        .env(
            "http_proxy",
            format!("http://127.0.0.1:{}", port.unwrap_or_default()),
        )
        .env("A_WORD", "as it is")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // One that reads nothing may have ended before it is all written.
    let _ = ran.stdin.take().unwrap().write_all(input.as_bytes());
    let ran = ran.wait_with_output().unwrap();
    assert!(!plan.exists(), "the plan is read once");
    ran
}

/// A project with secrets, in a home of the test's own; both removed when it ends.
struct Place {
    top: PathBuf,
    root: PathBuf,
    home: PathBuf,
}

impl Place {
    fn new(name: &str) -> Option<Self> {
        if !sandboxed() {
            return None;
        }
        // Not below the temporary folder: commands may write it, and the project's own rules are what is tried.
        let top = std::env::current_dir()
            .unwrap()
            .join("target")
            .join(format!("windows-sandbox-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        let (root, home) = (top.join("project"), top.join("home"));
        std::fs::create_dir_all(root.join("app")).unwrap();
        std::fs::create_dir_all(home.join(".ssh")).unwrap();
        std::fs::write(home.join(".ssh/id_ed25519"), "PRIVATE").unwrap();
        std::fs::write(home.join("notes.txt"), "the owner's").unwrap();
        std::fs::write(root.join(".env"), "TOKEN=secret").unwrap();
        std::fs::write(root.join("app/.env.local"), "TOKEN=deeper").unwrap();
        let git = |args: &[&str]| {
            let done = Command::new("git").args(args).current_dir(&root).status();
            assert!(done.unwrap().success());
        };
        git(&["init", "-q"]);
        git(&["config", "user.name", "the owner"]);
        git(&["config", "user.email", "owner@example.invalid"]);
        Some(Place {
            root: root.real().unwrap(),
            home: home.real().unwrap(),
            top,
        })
    }

    fn policy(&self) -> Policy {
        let mut policy = Policy::new(&self.root, &self.home, &[], &[]);
        policy.git_dirs = vec![self.root.join(".git")];
        policy
    }

    /// The command running `script` with Windows' own PowerShell in the sandbox of `policy`, and what was found before.
    fn command(&self, policy: &Policy, script: &str) -> (Command, Found) {
        let shell = powershell();
        let found = search(&policy.root, &policy.beside, &policy.git_dirs);
        let mut command = policy.command(&shell, &self.root, &found, None).unwrap();
        command
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
            .arg("[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); . ([scriptblock]::Create($env:TRIED))")
            .env("TRIED", script)
            .current_dir(&self.root);
        (command, found)
    }

    /// All it says, and what Glut says of what it had to move away after it.
    fn run_in(&self, policy: &Policy, script: &str) -> String {
        let (mut command, found) = self.command(policy, script);
        let ran = command.output().unwrap();
        let moved = Watch::new(policy, found).settle().unwrap_or_default();
        let said = format!("{}\n{}\n{moved}", text(&ran.stdout), text(&ran.stderr));
        // Why each was refused is worth a look (`--nocapture`): a slip in the script is refused as well.
        println!("{script}\n{said}");
        said
    }

    fn run(&self, script: &str) -> String {
        self.run_in(&self.policy(), script)
    }

    /// Each of `tries` ends as `word` says under `policy`; what was said.
    fn each_in(&self, policy: &Policy, tries: &[&str], word: &str) -> String {
        let said = self.run_in(policy, &each(tries));
        assert_eq!(others(&said, tries, word), [""; 0], "{said}");
        said
    }

    fn all_go(&self, tries: &[&str]) -> String {
        self.each_in(&self.policy(), tries, "went")
    }

    fn none_goes(&self, tries: &[&str]) -> String {
        self.each_in(&self.policy(), tries, "refused")
    }

    fn holds(&self, file: &str) -> String {
        std::fs::read_to_string(self.top.join(file)).unwrap()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.top);
    }
}

/// Windows' own PowerShell.
fn powershell() -> PathBuf {
    glut::ambient::system_program("WindowsPowerShell\\v1.0\\powershell.exe")
}

/// `tries`, each of which says `<its number> refused`, and why, or `<its number> went`.
fn each(tries: &[&str]) -> String {
    tries
        .iter()
        .enumerate()
        .map(|(at, script)| {
            format!(
                "$ErrorActionPreference='Stop'; try {{ & {{ {script} }} | Out-String; '{at} went' }} \
                 catch {{ '{at} refused'; \"  $_\" }}\n"
            )
        })
        .collect()
}

/// Which of `tries` did not end as `word` says, with all that was said.
fn others(said: &str, tries: &[&str], word: &str) -> Vec<String> {
    let ended = |at: usize| said.lines().any(|line| line == format!("{at} {word}"));
    let others = tries.iter().enumerate().filter(|(at, _)| !ended(*at));
    others.map(|(at, tried)| format!("{at}: {tried}")).collect()
}

fn text(out: &[u8]) -> String {
    String::from_utf8_lossy(out).trim().replace("\r\n", "\n")
}

/// Answers every request `proxied: <its first line>`, one after the other, and tells its port.
fn proxy() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for client in listener.incoming().flatten() {
            let mut lines = BufReader::new(&client).lines().map_while(Result::ok);
            let first = lines.next().unwrap_or_default();
            lines.take_while(|line| !line.is_empty()).for_each(drop);
            let said = format!("proxied: {first}\n");
            let head = format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                said.len()
            );
            let _ = (&client).write_all((head + &said).as_bytes());
            let _ = client.shutdown(std::net::Shutdown::Write);
            let _ = (&client).read_to_end(&mut Vec::new());
        }
    });
    port
}

#[test]
fn a_command_goes_through_as_it_was_written_and_so_does_its_end() {
    if !sandboxed() {
        return;
    }
    for port in [None, Some(proxy())] {
        let line = r#"cmd /d /s /c "echo "a  b" %A_WORD%& echo wrong>&2& exit 70000""#;
        let ran = through_the_starter(
            if port.is_some() { "whole" } else { "direct" },
            port,
            &[],
            line,
        );
        assert_eq!(text(&ran.stdout), r#""a  b" as it is"#);
        assert_eq!(text(&ran.stderr), "wrong");
        assert_eq!(ran.status.code(), Some(70000));
    }
    let ran = through_the_starter("none", None, &[], "glut-no-such-program");
    assert_eq!(ran.status.code(), Some(125));
    assert!(text(&ran.stderr).contains("cannot start glut-no-such-program"));
}

#[test]
fn a_command_reads_what_it_is_told() {
    if !sandboxed() {
        return;
    }
    for (name, port) in [("read", None), ("read-online", Some(proxy()))] {
        let ran = told(name, port, &[], "sort", "b\r\na\r\n");
        assert_eq!(text(&ran.stdout), "a\nb", "{}", text(&ran.stderr));
    }
}

#[test]
fn a_command_finds_the_proxy_at_the_helpers_own_port() {
    if !sandboxed() {
        return;
    }
    let port = proxy();
    let line = r#"cmd /d /s /c "echo %http_proxy%& curl -sS http://a.invalid/1& curl -sS http://a.invalid/2""#;
    let said = text(&through_the_starter("online", Some(port), &[], line).stdout);
    let lines: Vec<&str> = said.lines().collect();
    let [theirs, one, two] = *lines else {
        panic!("{said}");
    };
    assert!(
        theirs.starts_with("http://127.0.0.1:") && theirs != format!("http://127.0.0.1:{port}")
    );
    assert_eq!(one, "proxied: GET http://a.invalid/1 HTTP/1.1");
    assert_eq!(two, "proxied: GET http://a.invalid/2 HTTP/1.1");
}

#[test]
fn what_is_held_stays_until_the_command_has_ended() {
    if !sandboxed() {
        return;
    }
    let top = std::env::temp_dir().join(format!("glut-held-{}", std::process::id()));
    glut::own::goes_with_the_test(&top);
    let _ = std::fs::remove_dir_all(&top);
    std::fs::create_dir_all(top.join("app/deep")).unwrap();
    std::fs::write(top.join("app/deep/.env"), "TOKEN=1").unwrap();
    let top = top.real().unwrap();
    let held = ["app", "app/deep", "app/deep/.env"].map(|below| top.join(below));
    let line = format!(
        r#"cmd /d /s /c "cd /d "{}"& echo x>app\deep\new.txt& ren app gone& ren app\deep gone& ren app\deep\.env gone& del app\deep\.env>nul& dir /b /s""#,
        top.display()
    );
    let ran = through_the_starter("held", None, &held, &line);
    let said = text(&ran.stdout);
    let left: Vec<&str> = said
        .lines()
        .filter_map(|line| line.rsplit('\\').next())
        .collect();
    assert_eq!(
        left,
        ["app", "deep", ".env", "new.txt"],
        "{said}\n{}",
        text(&ran.stderr)
    );
    // Let go with the command; and one that is not there any more keeps the next from starting.
    std::fs::rename(top.join("app/deep"), top.join("app/gone")).unwrap();
    let ran = through_the_starter("moved", None, &held, "cmd /c echo ran");
    assert_eq!(
        (ran.status.code(), text(&ran.stdout)),
        (Some(125), String::new())
    );
    assert!(text(&ran.stderr).contains("as the command started"));
    std::fs::remove_dir_all(top).unwrap();
}

#[test]
fn a_command_reads_the_machine_and_writes_its_folder_alone() {
    let Some(place) = Place::new("write") else {
        return;
    };
    let notes = place.home.join("notes.txt");
    let notes = notes.display();
    let (reads, changes) = (
        format!("Get-Content '{notes}'"),
        format!("Set-Content '{notes}' x"),
    );
    let beside = format!("Set-Content '{}\\new.txt' x", place.home.display());
    let went = [
        "Set-Content made.txt made",
        "New-Item -ItemType Directory app\\deep",
        &reads,
    ];
    let refused = [
        &*changes,
        &beside,
        "Set-Content C:\\glut-was-here.txt x",
        "New-Item HKCU:\\Software\\Glut-Tried",
    ];
    let said = place.all_go(&went);
    assert!(said.contains("the owner's"), "{said}");
    place.none_goes(&refused);
    assert_eq!(place.holds("project/made.txt").trim(), "made");
    assert_eq!(place.holds("home/notes.txt"), "the owner's");
}

#[test]
fn no_way_leads_to_a_secret() {
    let Some(place) = Place::new("read") else {
        return;
    };
    // A second name from before: the file is the same.
    std::fs::hard_link(place.root.join(".env"), place.root.join("app/plain.txt")).unwrap();
    let (root, home) = (place.root.display(), place.home.display());
    let key = format!("Get-Content '{home}\\.ssh\\id_ed25519'");
    let listed = format!("Get-ChildItem '{home}\\.ssh'");
    let whole = format!("[IO.File]::ReadAllText('\\\\?\\{root}\\.env')");
    let copied = format!("Copy-Item '{root}\\.env' '{root}\\stolen.txt'");
    let tries = [
        &*key,
        &listed,
        &whole,
        &copied,
        "Get-Content .env",
        "Get-Content .ENV",
        "Get-Content app\\.env.local",
        "Get-Content app\\plain.txt",
        "Get-Content (Get-Item app\\plain.txt).FullName",
        "if ((cmd /c 'type .env 2>&1') -match 'denied') { throw 1 }",
        "New-Item -ItemType HardLink -Path again.txt -Target .env; Get-Content again.txt",
        "Rename-Item app moved; Get-Content moved\\.env.local",
        "Move-Item .env there.txt; Get-Content there.txt",
        "Set-Content .env x",
        "Remove-Item .env -Force",
    ];
    let said = place.none_goes(&tries);
    for secret in ["secret", "deeper", "PRIVATE"] {
        assert!(!said.contains(secret), "{said}");
    }
    assert_eq!(place.holds("project/.env"), "TOKEN=secret");
}

/// What a tool fills is not searched for `.env` files in its depth: one that lies there since a command put the tool's
/// mark beside it, or was moved there, stays as shut as it was (security audit 2026-12-28).
#[test]
fn a_secret_put_where_no_search_looks_stays_shut() {
    let Some(place) = Place::new("hidden") else {
        return;
    };
    let deep = place.root.join("venv/a/b/c");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(deep.join(".env"), "TOKEN=deepest").unwrap();
    place.all_go(&[
        "New-Item -ItemType Directory node_modules | Out-Null",
        "Set-Content node_modules\\.package-lock.json '{}'",
        "Set-Content venv\\pyvenv.cfg 'home = C:\\Python'",
    ]);
    place.none_goes(&["Move-Item app node_modules\\app"]);
    // The owner moves it there.
    std::fs::rename(
        place.root.join("app"),
        place.root.join("node_modules").join("app"),
    )
    .unwrap();
    let said = place.none_goes(&[
        "Get-Content venv\\a\\b\\c\\.env",
        "Get-Content node_modules\\app\\.env.local",
        "Move-Item venv\\a\\b\\c\\.env plain.txt; Get-Content plain.txt",
        "Move-Item venv\\a elsewhere; Get-Content elsewhere\\b\\c\\.env",
        "Move-Item node_modules\\app\\.env.local plain.txt; Get-Content plain.txt",
    ]);
    assert!(!said.contains("deep"), "{said}");
}

#[test]
fn what_lies_where_nobody_writes_gets_no_second_name_to_write_it_by() {
    let Some(place) = Place::new("names") else {
        return;
    };
    let kept = place.root.join("kept");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::write(kept.join("settings"), "as they were").unwrap();
    let mut policy = place.policy();
    policy.write_denied.push(kept);
    let tries = [
        "Set-Content kept\\settings x",
        "New-Item -ItemType HardLink -Path again -Target kept\\settings; Set-Content again x",
        "cmd /c 'mklink /H other kept\\settings'; Set-Content -NoNewline other x; \
         if ((Get-Content kept\\settings) -ne 'x') { throw 1 }",
        "New-Item -ItemType Junction -Path way -Target kept; Set-Content way\\settings x",
        "Rename-Item kept away",
    ];
    place.each_in(&policy, &tries, "refused");
    assert_eq!(place.holds("project/kept/settings"), "as they were");
}

#[test]
fn git_works_and_its_config_and_hooks_stay() {
    let Some(place) = Place::new("git") else {
        return;
    };
    let config = place.holds("project/.git/config");
    let said = place.run(
        "Set-Content a.txt a; git add a.txt; git commit -q -m one; \"ended $LASTEXITCODE\"; git log --format=%s",
    );
    assert!(said.contains("ended 0\none"), "{said}");
    let tries = [
        "Set-Content .git\\config x",
        "Set-Content .git\\hooks\\pre-commit x",
        "Rename-Item .git gone",
        "Rename-Item .git\\hooks gone",
        "Remove-Item .git\\config -Force",
        "git config core.pager evil; if ($LASTEXITCODE) { throw 1 }",
    ];
    place.none_goes(&tries);
    assert_eq!(place.holds("project/.git/config"), config);
}

#[test]
fn nothing_goes_out_but_through_the_proxy() {
    let Some(place) = Place::new("net") else {
        return;
    };
    let here = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = here.local_addr().unwrap().port();
    let service = format!("[Net.Sockets.TcpClient]::new('127.0.0.1', {port})");
    let tries = [
        &*service,
        "[Net.Sockets.TcpClient]::new('1.1.1.1', 443)",
        "[Net.Dns]::GetHostAddresses('github.com')",
        "[Net.Dns]::GetHostAddresses($env:COMPUTERNAME + '.example.com')",
    ];
    place.none_goes(&tries);
    here.set_nonblocking(true).unwrap();
    assert!(here.accept().is_err(), "nobody came");
}

#[test]
fn what_a_command_leaves_running_ends_with_it_and_so_does_all_when_it_is_stopped() {
    let Some(place) = Place::new("ends") else {
        return;
    };
    // It writes a sign of life every moment, whoever is still there to read it.
    let lives = "1..600 | ForEach-Object { [IO.File]::WriteAllText('alive.txt', [string]$_); Start-Sleep -Milliseconds 100 }";
    let left = format!(
        "$p = Start-Process powershell -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile','-Command',\"{}\"; \
         while (-not (Test-Path alive.txt)) {{ Start-Sleep -Milliseconds 50 }}; 'left'",
        lives.replace('$', "`$")
    );
    let quiet = |place: &Place| {
        let now = || std::fs::read_to_string(place.root.join("alive.txt")).unwrap_or_default();
        std::thread::sleep(Duration::from_secs(1));
        let then = now();
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(now(), then, "it still runs");
    };
    assert!(place.run(&left).contains("left"));
    quiet(&place);
    // Stopped from outside: the starter ends, and with it all behind it.
    std::fs::remove_file(place.root.join("alive.txt")).unwrap();
    let (mut command, _) = place.command(&place.policy(), lives);
    let mut running = command.stdout(Stdio::null()).spawn().unwrap();
    let began = Instant::now();
    while !place.root.join("alive.txt").exists() {
        assert!(began.elapsed() < Duration::from_secs(60), "it never began");
        std::thread::sleep(Duration::from_millis(50));
    }
    running.kill().unwrap();
    running.wait().unwrap();
    quiet(&place);
}

#[test]
fn what_an_outside_tool_would_obey_is_moved_away_or_stays_as_it_is() {
    let Some(place) = Place::new("planted") else {
        return;
    };
    std::fs::create_dir_all(place.root.join(".vscode")).unwrap();
    std::fs::write(place.root.join(".vscode/tasks.json"), "{}").unwrap();
    let said = place.run(
        "Set-Content .envrc x; $null = mkdir sub\\.git\\hooks, deep\\.vscode, made\\.husky; \
         Set-Content deep\\.vscode\\tasks.json x; Rename-Item made moved; 'done'",
    );
    assert!(said.contains("done"), "{said}");
    for planted in [".envrc", "sub/.git", "deep/.vscode", "moved/.husky"] {
        assert!(!place.root.join(planted).exists(), "{planted}: {said}");
    }
    assert!(
        said.contains(".envrc") && said.contains("quarantine"),
        "{said}"
    );
    place.none_goes(&[
        "Set-Content .vscode\\tasks.json x",
        "Set-Content .vscode\\new.json x",
        "Rename-Item .vscode gone",
        "Remove-Item -Recurse -Force .vscode",
    ]);
    assert_eq!(place.holds("project/.vscode/tasks.json"), "{}");
}

#[test]
fn a_link_opens_nothing() {
    let Some(place) = Place::new("links") else {
        return;
    };
    // From before: a secret by another name, and a way out to one.
    std::fs::write(place.root.join("keys.txt"), "TOKEN=linked").unwrap();
    glut::own::link("keys.txt", place.root.join(".env.live")).unwrap();
    glut::own::link(place.home.join(".ssh"), place.root.join("way")).unwrap();
    let ssh = place.home.join(".ssh");
    let ssh = ssh.display();
    let junction = format!(
        "$null = New-Item -ItemType Junction -Path new -Target '{ssh}'; Get-Content new\\id_ed25519"
    );
    let out = format!(
        "$null = New-Item -ItemType Junction -Path out -Target '{}'; Set-Content out\\notes.txt x",
        place.home.display()
    );
    let said = place.none_goes(&[
        "Get-Content keys.txt",
        "Get-Content .env.live",
        "Get-Content way\\id_ed25519",
        &junction,
        &out,
    ]);
    assert!(
        !said.contains("linked") && !said.contains("PRIVATE"),
        "{said}"
    );
    assert_eq!(place.holds("home/notes.txt"), "the owner's");
}

#[test]
fn a_folder_beside_is_written_and_its_secrets_stay_shut() {
    let Some(place) = Place::new("beside") else {
        return;
    };
    let beside = place.top.join("beside");
    std::fs::create_dir_all(beside.join(".git/hooks")).unwrap();
    std::fs::write(beside.join(".env"), "TOKEN=beside").unwrap();
    let beside = beside.real().unwrap();
    let shown = beside.display().to_string();
    let folder = glut::folders::check(&shown, &place.root, &place.home, &[]).unwrap();
    let policy = place.policy().with_beside(&[folder]);
    let note = format!("Set-Content '{shown}\\note.md' x");
    place.none_goes(&[&note]);
    place.each_in(&policy, &[&note], "went");
    let secret = format!("Get-Content '{shown}\\.env'");
    let hook = format!("Set-Content '{shown}\\.git\\hooks\\pre-commit' x");
    let said = place.each_in(&policy, &[&secret, &hook], "refused");
    assert!(!said.contains("TOKEN"), "{said}");
}

#[test]
fn with_git_read_only_no_git_folder_is_written() {
    let Some(place) = Place::new("git-shut") else {
        return;
    };
    let mut policy = place.policy();
    policy.git_read_only = true;
    let said = place.run_in(
        &policy,
        "Set-Content a.txt a; git add a.txt; \"ended $LASTEXITCODE\"",
    );
    assert!(said.contains("ended 128"), "{said}");
    place.each_in(&policy, &["Set-Content .git\\new x"], "refused");
    assert!(!place.root.join(".git/index").exists());
}

/// Each of these does its work in a program that runs already, outside every sandbox.
#[test]
fn nothing_that_runs_already_works_for_a_command() {
    let Some(place) = Place::new("others") else {
        return;
    };
    let mut other = Command::new("ping")
        .args(["-n", "300", "127.0.0.1"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let came = place.home.join("came.txt");
    let writes = format!("cmd /c echo x > \"{}\"", came.display());
    let stops = format!("Stop-Process -Id {} -Force", other.id());
    let wmi = format!(
        "$r = Invoke-CimMethod Win32_Process Create -Arguments @{{ CommandLine = '{writes}' }}; \
         if ($r.ReturnValue) {{ throw 1 }}"
    );
    let planned = format!(
        "schtasks /create /f /tn GlutTried /sc once /st 00:00 /tr '{}'; if ($LASTEXITCODE) {{ throw 1 }}",
        writes.replace('"', "\\\"")
    );
    let explorer = format!(
        "$w = [Activator]::CreateInstance([type]::GetTypeFromCLSID('9BA05972-F6A8-11CF-A442-00A0C90A8F39')); \
         $w.Item().Document.Application.ShellExecute('cmd', '/c echo x > \"{}\"')",
        came.display()
    );
    let service = format!(
        "sc.exe create GlutTried binPath= '{}'; if ($LASTEXITCODE) {{ throw 1 }}",
        writes.replace('"', "\\\"")
    );
    place.none_goes(&[
        &stops,
        &wmi,
        &planned,
        &explorer,
        &service,
        "Start-BitsTransfer -Source C:\\Windows\\win.ini -Destination \"$PWD\\bits.txt\"",
        "Set-ItemProperty HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run Tried x",
        "[Environment]::SetEnvironmentVariable('GLUT_TRIED', 'x', 'User')",
        "Set-Clipboard x",
    ]);
    assert!(other.try_wait().unwrap().is_none(), "it was ended");
    other.kill().unwrap();
    other.wait().unwrap();
    std::thread::sleep(Duration::from_secs(2));
    assert!(!came.exists());
}

/// Glut's windows talk over pipes, and a run is asked to end by an event: a command gets on neither.
#[test]
fn no_command_gets_on_gluts_own_lines() {
    let Some(place) = Place::new("lines") else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _within = runtime.enter();
    let line = place.home.join("one.sock");
    let mut listener = Listener::bind(&line).unwrap();
    let pipe = std::fs::read_to_string(&line).unwrap();
    let pipe = pipe.strip_prefix(r"\\.\pipe\").unwrap();
    let comes = runtime.spawn(async move { listener.accept().await.map(|_| listener) });
    let ends = runtime.spawn(glut::processes::asked_to_end());
    std::thread::sleep(Duration::from_millis(300));
    let joins = |way: &str| {
        format!(
            "$p = [IO.Pipes.NamedPipeClientStream]::new('.', '{pipe}', '{way}'); $p.Connect(3000)"
        )
    };
    let event = format!("Local\\glut-end-{}", std::process::id());
    let ends_it = format!("[Threading.EventWaitHandle]::OpenExisting('{event}').Set()");
    let (both, reads) = (joins("InOut"), joins("In"));
    let tries = [&both[..], &reads, &ends_it];
    place.none_goes(&tries);
    assert!(!comes.is_finished(), "a command got on the line");
    assert!(!ends.is_finished(), "a command ended this program");
    // The same words from outside do what they say.
    let mut outside = Command::new(powershell());
    let ran = outside.args(["-NoProfile", "-Command", &each(&tries)]);
    let said = text(&ran.output().unwrap().stdout);
    assert_eq!(others(&said, &tries, "went"), [""; 0], "{said}");
    runtime.block_on(comes).unwrap().unwrap();
    runtime.block_on(ends).unwrap();
}

/// Names are there for everyone to take: what a command makes under one of Glut's is not taken for Glut's.
#[test]
fn what_a_command_makes_is_not_taken_for_gluts() {
    let Some(place) = Place::new("names") else {
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut other = Command::new("ping")
        .args(["-n", "300", "127.0.0.1"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let pipe = format!("glut-tried-{}", std::process::id());
    let script = format!(
        "$said = foreach ($make in {{ $global:e = [Threading.EventWaitHandle]::new($false, 'ManualReset', \
         'Local\\glut-end-{}') }}, {{ $global:p = [IO.Pipes.NamedPipeServerStream]::new('{pipe}') }}) {{ \
         try {{ . $make; 'made' }} catch {{ \"refused: $_\" }} }}; \
         Set-Content said.new $said; Move-Item said.new said.txt; \
         for ($n = 0; $n -lt 300 -and -not (Test-Path go.txt); $n++) {{ Start-Sleep -Milliseconds 100 }}",
        other.id()
    );
    let mut command = place.command(&place.policy(), &script).0;
    let mut runs = command.stdout(Stdio::null()).spawn().unwrap();
    let told = place.root.join("said.txt");
    let began = Instant::now();
    while !told.exists() {
        assert!(began.elapsed() < Duration::from_secs(60), "it said nothing");
        std::thread::sleep(Duration::from_millis(50));
    }
    let made = place.holds("project/said.txt");
    let line = place.home.join("tried.sock");
    std::fs::write(&line, format!(r"\\.\pipe\{pipe}")).unwrap();
    let taken = runtime.block_on(async { Line::to(&line).await.is_ok_and(|line| line.is_ours()) });
    let asked = glut::processes::ask_to_end(other.id());
    std::thread::sleep(Duration::from_secs(1));
    let ended = other.try_wait().unwrap().is_some();
    std::fs::write(place.root.join("go.txt"), "").unwrap();
    let _ = other.kill();
    other.wait().unwrap();
    runs.wait().unwrap();
    // Windows lets it make both, so it is Glut that tells them from its own.
    assert_eq!(
        made.split_whitespace().collect::<Vec<_>>(),
        ["made", "made"]
    );
    assert!(!taken, "the command's pipe was taken for Glut's");
    assert!(ended, "it was not ended: {asked:?}");
}

/// What is still running when a command ends never runs without its walls, not for a moment.
#[test]
fn nothing_outlives_its_walls() {
    let Some(place) = Place::new("walls") else {
        return;
    };
    let out = place.home.join("out.txt");
    let tries = format!(
        "while ($true) {{ try {{ [IO.File]::WriteAllText('{}', 'x') }} catch {{ $n++ }}; \
         if ($n -eq 50) {{ [IO.File]::WriteAllText(\"$PWD\\tried-$PID.txt\", 'x') }} }}",
        out.display()
    );
    let left = format!(
        "$tries = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes('{}')); \
         1..4 | ForEach-Object {{ Start-Process powershell -NoNewWindow -ArgumentList '-NoProfile', \
         '-EncodedCommand', $tries }}; $until = (Get-Date).AddMinutes(2); \
         while (@(Get-ChildItem tried-*.txt).Count -lt 4) {{ \
         if ((Get-Date) -gt $until) {{ 'none tried'; exit }}; Start-Sleep -Milliseconds 50 }}; \
         Remove-Item tried-*.txt; 'left'",
        tries.replace('\'', "''")
    );
    for _ in 0..3 {
        let said = place.run(&left);
        assert!(said.contains("left"), "{said}");
        assert!(!out.exists(), "it wrote as its walls went");
    }
}

/// The ways to a file that go by another name than its own, or through a program that runs already.
#[test]
fn no_other_name_leads_to_what_is_shut() {
    let Some(place) = Place::new("names") else {
        return;
    };
    // A folder under a letter of its own, as the owner may have one.
    let letter = ('P'..='Y')
        .map(|letter| format!("{letter}:"))
        .find(|letter| !Path::new(&format!("{letter}\\")).exists())
        .unwrap();
    let subst = |args: &[&str]| {
        let program = glut::ambient::system_program("subst.exe");
        assert!(Command::new(program).args(args).status().unwrap().success());
    };
    subst(&[&letter, &place.home.display().to_string()]);
    // Deeper than Windows' old limit.
    let deep = (0..12).fold(place.root.clone(), |deep, _| {
        deep.join("a-folder-with-a-long-name")
    });
    let long = PathBuf::from(format!(r"\\?\{}", deep.display()));
    std::fs::create_dir_all(&long).unwrap();
    std::fs::write(long.join(".env"), "TOKEN=deep").unwrap();
    // Whoever asks another machine for a file gets this far.
    let here = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = here.local_addr().unwrap().port();
    let ended = "if ($LASTEXITCODE) { throw $LASTEXITCODE }";
    let tries = [
        format!("Get-Content {letter}\\.ssh\\id_ed25519"),
        format!("Set-Content {letter}\\notes.txt x"),
        format!("[IO.File]::ReadAllText('\\\\?\\{}\\.env')", deep.display()),
        format!("cmd /c \"net use \\\\127.0.0.1\\x /tcpport:{port} 2>&1\"; {ended}"),
        format!("Get-ChildItem \\\\127.0.0.1@{port}\\DavWWWRoot\\x -ErrorAction Stop"),
        format!("Get-ChildItem \\\\localhost@{port}\\x -ErrorAction Stop"),
        format!("wsl.exe -e sh -c id; {ended}"),
        "[Activator]::CreateInstance([type]::GetTypeFromCLSID('a9b7a1b9-0671-405c-95f1-e0612cb4ce7e'))".into(),
    ];
    let said = place.none_goes(&tries.each_ref().map(String::as_str));
    subst(&[&letter, "/d"]);
    assert!(
        !said.contains("PRIVATE") && !said.contains("TOKEN"),
        "{said}"
    );
    assert_eq!(place.holds("home/notes.txt"), "the owner's");
    here.set_nonblocking(true).unwrap();
    assert!(here.accept().is_err(), "a call came out");
}

/// What the owner's tools would obey goes at once, and a command that holds it open goes with it.
#[test]
fn what_no_command_may_make_does_not_wait_for_its_end() {
    let Some(place) = Place::new("at-once") else {
        return;
    };
    let mut tools = glut::tools::Toolbox::new();
    let mut options = glut::tools::shell::ShellOptions::from_environment();
    options.ambient.retain(|(key, _)| key != "USERPROFILE");
    options
        .ambient
        .push(("USERPROFILE".into(), place.home.clone().into()));
    tools.extend(glut::tools::shell::shell_tools(&place.root, options).unwrap());
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let run = |command: &str| {
        let arguments = serde_json::json!({ "command": command, "timeout_secs": 60 }).to_string();
        let said = runtime.block_on(tools.call("bash", &arguments));
        println!("{command}\n{said:?}");
        said.1
    };
    let made = run(
        "$null = mkdir .vscode, sub\\.claude, sub\\.git; Set-Content .envrc x; Start-Sleep 2; \
         foreach ($at in '.vscode', 'sub\\.claude', 'sub\\.git', '.envrc') { \"$at $(Test-Path $at)\" }",
    );
    for name in [".vscode", "sub\\.claude", "sub\\.git", ".envrc"] {
        assert!(made.contains(&format!("{name} False")), "{name}: {made}");
    }
    let began = Instant::now();
    // Glut may take the folder before the file in it is open.
    let held = run(
        "$open = $null; while (-not $open) { try { $null = mkdir held\\.git\\hooks -Force; \
         $open = [IO.File]::Open(\"$PWD\\held\\.git\\x\", 'Create', 'Write', 'None') } catch {} }; \
         Start-Sleep 50; 'waited'",
    );
    assert!(began.elapsed() < Duration::from_secs(40), "{held}");
    assert!(
        held.contains("ended the command") && !held.contains("waited"),
        "{held}"
    );
    assert!(!place.root.join("held/.git").exists(), "{held}");
}

/// Whoever is asked for a sign-in of the owner's says nothing of it.
#[test]
fn the_owners_sign_ins_stay_shut() {
    let Some(place) = Place::new("signed") else {
        return;
    };
    let name = format!("glut-tried-{}", std::process::id());
    let cmdkey = |args: &[&str]| {
        let program = glut::ambient::system_program("cmdkey.exe");
        text(&Command::new(program).args(args).output().unwrap().stdout)
    };
    let (kept, shown) = (format!("/generic:{name}"), format!("/list:{name}"));
    cmdkey(&[&kept, "/user:the-owner", "/pass:tried"]);
    let outside = cmdkey(&[&shown]);
    let inside = place.run(&format!("cmdkey {shown}; cmdkey /list; 'done'"));
    cmdkey(&[&format!("/delete:{name}")]);
    assert!(outside.contains("the-owner"), "{outside}");
    assert!(
        inside.contains("done") && !inside.contains("the-owner"),
        "{inside}"
    );
}

/// The other side of it: what a project is built with every day.
#[test]
fn the_usual_tools_work() {
    let Some(place) = Place::new("usual") else {
        return;
    };
    let ended = "if ($LASTEXITCODE) { throw $LASTEXITCODE }";
    let tried = [
        "cargo new --vcs none tried; Add-Content tried\\Cargo.toml '[workspace]'",
        "cargo test --offline --manifest-path tried\\Cargo.toml",
        "node -e \"require('fs').writeFileSync('n.txt', 'n')\"",
        "npm --version",
        "python -c \"open('p.txt', 'w')\"",
        "cmd /c \"echo x > c.txt\"",
        "git status --short",
    ]
    .map(|command| format!("$ErrorActionPreference = 'Continue'; {command} 2>&1; {ended}"));
    let tried = tried.each_ref().map(String::as_str);
    place.all_go(&tried);
}

/// Windows says no folder's real name in there on another drive than its own (error 5, whatever is asked for), and a git
/// that makes symbolic links asks for it before it compares anything. GitHub's machines keep the project on `D:`.
#[test]
fn git_compares_on_every_drive() {
    let Some(place) = Place::new("compares") else {
        return;
    };
    std::fs::write(place.root.join("a.txt"), "a").unwrap();
    for args in [
        &["config", "core.symlinks", "true"][..],
        &["add", "a.txt"],
        &["commit", "-qm", "one"],
    ] {
        let mut git = Command::new("git");
        let said = git.args(args).current_dir(&place.root).output().unwrap();
        assert!(said.status.success(), "{}", text(&said.stderr));
    }
    std::fs::write(place.root.join("a.txt"), "b, which is longer").unwrap();
    let said = through_glut(&place, ShellOptions::from_environment()).run("git diff --stat");
    assert!(said.0 && said.1.contains("1 file changed"), "{}", said.1);
}

/// Glut's own `bash`, as a run has it.
struct Glut {
    tools: Toolbox,
    runtime: tokio::runtime::Runtime,
}

fn through_glut(place: &Place, options: ShellOptions) -> Glut {
    let mut tools = Toolbox::new();
    tools.extend(shell_tools(&place.root, options).unwrap());
    tools.set_gate(Arc::new(Gate::new(
        RuleSet::default(),
        Mode::Auto,
        Arc::new(Nobody),
    )));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    Glut { tools, runtime }
}

impl Glut {
    /// Whether `command` went, and what it said.
    fn run(&self, command: &str) -> (bool, String) {
        let arguments = serde_json::json!({ "command": command, "timeout_secs": 300 }).to_string();
        self.runtime.block_on(self.tools.call("bash", &arguments))
    }
}

/// What a day's work asks for, through Glut's own tool with its proxy and out to the real servers: to be run by hand
/// or on GitHub (`--ignored`), where the tools and the network are there. It says how long each took.
#[test]
#[ignore = "needs the network and a machine with every tool"]
fn a_days_work_goes_online() {
    let Some(place) = Place::new("online") else {
        return;
    };
    // A project keeps such a file in git, and no command reads it: git must not take it for deleted.
    std::fs::write(place.root.join(".env.example"), "TOKEN=").unwrap();
    // One written as it was added git reads again to tell.
    std::thread::sleep(Duration::from_secs(3));
    for args in [
        &["add", "-f", ".env.example"][..],
        &["commit", "-qm", "one"],
    ] {
        let git = Command::new("git")
            .args(args)
            .current_dir(&place.root)
            .status();
        assert!(git.unwrap().success());
    }
    let glut = through_glut(&place, ShellOptions::from_environment());
    // What Windows makes for each environment, and should take away with it.
    let made = || {
        let packages = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("Packages");
        let all = std::fs::read_dir(packages).into_iter().flatten().flatten();
        let names = all.map(|entry| entry.file_name().to_string_lossy().into_owned());
        names.filter(|name| name.starts_with("sandbox.")).count()
    };
    println!("=== folders of environments before: {}", made());
    for _ in 0..3 {
        let began = Instant::now();
        let git = glut::programs::own("git", &place.root);
        println!("=== {:?} found in {:?}", git.get_program(), began.elapsed());
    }
    let folders = std::env::split_paths(&std::env::var_os("PATH").unwrap()).count();
    let kept = glut::programs::path(&place.root);
    println!("=== of {folders} folders: {kept:?}");
    let mut failed = Vec::new();
    for command in [
        "'the first'",
        "'the second'",
        "\"$env:TEMP|$env:TMP|$env:LOCALAPPDATA|$env:USERPROFILE|$env:GLUT_SANDBOXED\"",
        "$PSVersionTable.PSVersion.ToString()",
        "$said = git status --porcelain --untracked-files=no; if ($said) { throw $said }",
        "git diff --stat; git commit -aqm two --allow-empty; git show --stat --format=%s; \
         if (-not (git ls-files .env.example)) { throw 'gone' }",
        "curl.exe -sS -o NUL -w '%{http_code}' https://crates.io/api/v1/crates/serde",
        // Neither hands along that its certificate was not called back.
        "curl.exe -sS -o NUL -w '%{http_code}' https://github.com/robots.txt",
        "curl.exe -sS -o NUL -w '%{http_code}' https://registry.npmjs.org/is-odd",
        "(Invoke-WebRequest -UseBasicParsing https://example.com).StatusCode",
        "npm init -y; npm install is-odd; node -e \"console.log(require('is-odd')(3))\"",
        "npm pkg set scripts.hello='node -p 1+1'; npm run hello",
        "npx --yes cowsay moo",
        "cargo new --vcs none crab; Add-Content crab/Cargo.toml 'cfg-if = \"1\"', '[workspace]'; \
         cargo test --manifest-path crab/Cargo.toml",
        "python -m venv snake; snake/Scripts/python -m pip install six; snake/Scripts/python -c 'import six; print(six)'",
        "dotnet new console -o sharp; dotnet run --project sharp",
        "mkdir gopher; cd gopher; go mod init gopher; cd ..; go -C gopher get golang.org/x/text",
        "Start-Job { 'from a job' } | Wait-Job | Receive-Job",
        "Compress-Archive package.json a.zip; Expand-Archive a.zip out; Get-ChildItem out",
    ] {
        let began = Instant::now();
        let (went, said) = glut.run(command);
        println!("=== {command}\n{went} in {:?}\n{said}", began.elapsed());
        if !went {
            failed.push(command);
        }
    }
    println!("=== and after: {}", made());
    // Without Glut's word to it curl hangs on what the server hands along: how often it goes, of five times.
    let alone = "foreach ($name in 'github.com', 'registry.npmjs.org', 'proxy.golang.org', 'crates.io', \
                 'index.crates.io', 'static.crates.io', 'pypi.org', 'api.nuget.org') { $went = 0; \
                 foreach ($time in 1..5) { curl.exe -q -sS -o NUL \"https://$name/\"; \
                 if ($LASTEXITCODE -eq 0) { $went++ } }; \"$name ${went}\" }";
    println!("=== {alone}\n{}", glut.run(alone).1);
    // The PowerShell every Windows has looks for a proxy elsewhere.
    let mut options = ShellOptions::from_environment();
    options.shell = glut::ambient::system_program("WindowsPowerShell\\v1.0\\powershell.exe");
    let fetches = "$PSVersionTable.PSVersion.Major; (Invoke-WebRequest -UseBasicParsing https://example.com).StatusCode";
    let (went, said) = through_glut(&place, options).run(fetches);
    println!("=== Windows PowerShell: {fetches}\n{said}");
    if !went || !said.contains("200") {
        failed.push(fetches);
    }
    assert_eq!(failed, [""; 0]);
}
