//! The Windows sandbox as a command meets it, with this build's `glut` as the starter and the helper. Windows only.

#![cfg(windows)]

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpListener;
use std::os::windows::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Command, Output};

use glut::paths::Real as _;

/// Runs `line` as a command through the starter — and the helper, where there is a proxy at `port` — while `held` stay
/// where they are.
fn through_the_starter(name: &str, port: Option<u16>, held: &[PathBuf], line: &str) -> Output {
    let plan = std::env::temp_dir().join(format!("glut-plan-{name}-{}", std::process::id()));
    glut::own::goes_with_the_test(&plan);
    let told = serde_json::json!({ "proxy": port, "held": held });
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
