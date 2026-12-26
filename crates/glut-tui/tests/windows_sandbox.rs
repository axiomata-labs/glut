//! The Windows sandbox as a command meets it, with this build's `glut` as the starter and the helper. Windows only.

#![cfg(windows)]

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpListener;
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use glut::paths::Real as _;
use glut::sandbox::Policy;
use glut::sandbox::scan::search;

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
    let ran = Command::new(env!("CARGO_BIN_EXE_glut"))
        .arg("--glut-sandbox-start")
        .arg(&plan)
        .arg("--")
        .raw_arg(line)
        .env(
            "http_proxy",
            format!("http://127.0.0.1:{}", port.unwrap_or_default()),
        )
        .env("A_WORD", "as it is")
        .output()
        .unwrap();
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

    /// The command running `script` with Windows' own PowerShell in the sandbox of `policy`.
    fn command(&self, policy: &Policy, script: &str) -> Command {
        let shell = glut::ambient::system_program("WindowsPowerShell\\v1.0\\powershell.exe");
        let found = search(&policy.root, &policy.beside, &policy.git_dirs);
        let mut command = policy.command(&shell, &self.root, &found, None).unwrap();
        command
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
            .arg("[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); . ([scriptblock]::Create($env:TRIED))")
            .env("TRIED", script)
            .current_dir(&self.root);
        command
    }

    /// All it says.
    fn run(&self, script: &str) -> String {
        let ran = self.command(&self.policy(), script).output().unwrap();
        format!("{}\n{}", text(&ran.stdout), text(&ran.stderr))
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

/// `tries`, each of which says `<its number> refused` or `<its number> went`.
fn each(tries: &[&str]) -> String {
    tries
        .iter()
        .enumerate()
        .map(|(at, script)| {
            format!(
                "$ErrorActionPreference='Stop'; try {{ {script} | Out-String; '{at} went' }} \
                 catch {{ '{at} refused' }}\n"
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
        let line = r#"cmd /d /s /c "echo "a  b" %A_WORD%& echo wrong>&2& exit 7""#;
        let ran = through_the_starter(
            if port.is_some() { "whole" } else { "direct" },
            port,
            &[],
            line,
        );
        assert_eq!(text(&ran.stdout), r#""a  b" as it is"#);
        assert_eq!(text(&ran.stderr), "wrong");
        assert_eq!(ran.status.code(), Some(7));
    }
    let ran = through_the_starter("none", None, &[], "glut-no-such-program");
    assert_eq!(ran.status.code(), Some(125));
    assert!(text(&ran.stderr).contains("cannot start glut-no-such-program"));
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
    let said = place.run(&each(&went));
    assert_eq!(others(&said, &went, "went"), [""; 0], "{said}");
    assert!(said.contains("the owner's"), "{said}");
    let said = place.run(&each(&refused));
    assert_eq!(others(&said, &refused, "refused"), [""; 0], "{said}");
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
    let said = place.run(&each(&tries));
    assert_eq!(others(&said, &tries, "refused"), [""; 0], "{said}");
    for secret in ["secret", "deeper", "PRIVATE"] {
        assert!(!said.contains(secret), "{said}");
    }
    assert_eq!(place.holds("project/.env"), "TOKEN=secret");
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
    let said = place.run(&each(&tries));
    assert_eq!(others(&said, &tries, "refused"), [""; 0], "{said}");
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
    let said = place.run(&each(&tries));
    assert_eq!(others(&said, &tries, "refused"), [""; 0], "{said}");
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
    let mut command = place.command(&place.policy(), lives);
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
