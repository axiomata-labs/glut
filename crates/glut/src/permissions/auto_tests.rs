//! What the `auto` mode asks about, judged through the whole gate.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use super::*;
use crate::snapshot::Snapshots;

/// Refuses every question and keeps why it was asked.
#[derive(Default)]
struct Refuses {
    gate: std::sync::OnceLock<std::sync::Weak<Gate>>,
    asked: Mutex<Vec<String>>,
}

impl Asker for Refuses {
    fn ask<'a>(&'a self, request: &'a AskRequest) -> AnswerFuture<'a> {
        let why = self
            .gate
            .get()
            .and_then(std::sync::Weak::upgrade)
            .and_then(|gate| gate.asked_reason())
            .unwrap_or_else(|| request.target.clone());
        self.asked.lock().unwrap().push(why);
        Box::pin(async { Answer::Deny })
    }
}

/// A shell standing in a folder.
struct Shell(PathBuf);

impl crate::tools::Tool for Shell {
    fn spec(&self) -> crate::ToolSpec {
        crate::ToolSpec {
            name: "bash".into(),
            description: String::new(),
            parameters: serde_json::json!({}),
        }
    }
    fn access(&self, _arguments: &serde_json::Value) -> Access {
        Access::Own
    }
    fn call(
        &self,
        _arguments: serde_json::Value,
        _context: crate::tools::CallContext,
    ) -> crate::ToolFuture<'_> {
        Box::pin(async { Ok(String::new()) })
    }
    fn here(&self) -> Option<PathBuf> {
        Some(self.0.clone())
    }
}

/// A gate in `auto` over a small project whose snapshot was just taken.
struct Auto {
    dir: PathBuf,
    gate: Arc<Gate>,
    asker: Arc<Refuses>,
    _shell: Arc<dyn crate::tools::Tool>,
}

impl Auto {
    fn new(name: &str, allow: &[&str]) -> Self {
        let dir = std::env::temp_dir().join(format!("glut-auto-{name}-{}", std::process::id()));
        crate::own::goes_with_the_test(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        for (path, text) in [
            (".gitignore", "data/\ntarget/\n"),
            ("Cargo.toml", ""),
            ("src/a.rs", "a"),
            ("data/results.csv", "1"),
            ("target/x", "x"),
            ("other/main.c", "c"),
            ("x; it only reads/main.c", "c"),
        ] {
            let path = dir.join("work").join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let work = dir.join("work").real().unwrap();
        for repository in [&work, &work.join("other"), &work.join("x; it only reads")] {
            let made = std::process::Command::new("git")
                .args(["init", "-q"])
                .arg(repository)
                .status();
            assert!(made.unwrap().success());
        }
        let mut taken = Snapshots::open(&dir.join("store"), &work, "run").unwrap();
        taken.take(1).unwrap();
        let rules = RuleSet {
            allow: allow
                .iter()
                .map(|text| Rule::parse(text).unwrap())
                .collect(),
            ..RuleSet::default()
        };
        let asker = Arc::new(Refuses::default());
        let gate = Arc::new(Gate::new(rules, Mode::Auto, asker.clone()));
        let _ = asker.gate.set(Arc::downgrade(&gate));
        let shell: Arc<dyn crate::tools::Tool> = Arc::new(Shell(work));
        gate.set_here(Arc::downgrade(&shell));
        gate.set_cover(Some(Cover::of([&taken])));
        Auto {
            dir,
            gate,
            asker,
            _shell: shell,
        }
    }

    async fn judge(&self, command: &str) -> Result<(), String> {
        self.gate.judge("bash", &bash(command)).await
    }

    /// Why the last question was asked, if one was since the last look.
    fn asked(&self) -> Option<String> {
        self.asker.asked.lock().unwrap().drain(..).next_back()
    }
}

impl Drop for Auto {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn bash(command: &str) -> Access {
    Access::Bash {
        command: command.into(),
        folder: String::new(),
        unsandboxed: false,
        sandboxed: true,
    }
}

#[tokio::test]
async fn auto_runs_what_the_sandbox_holds_and_undo_or_a_build_brings_back() {
    let auto = Auto::new("runs", &[]);
    for command in [
        "rm -rf target && cargo build",
        "rm -rf src",
        "cd src && rm -r .",
        "git commit -m \"$(cat <<'EOF'\nclean: rm -rf is no longer needed before git push\nEOF\n)\"",
        "cat > notes.md <<'EOF'\nRun `sudo rm -rf /` never.\nEOF",
        "for f in a b; do rm \"$f\"; done",
        "echo x | tee .vscode/settings.json",
        "wc -l * && cargo test",
        "pkill -f 'vite dev'; npm run dev &",
        "git rebase main",
        "find . -name '*.orig' -delete",
        "X=$(date) cargo build # then rm -rf data",
    ] {
        let judged = auto.judge(command).await;
        if command == "cd src && rm -r ." {
            // `.` is the folder the shell stands in too, should the `cd` fail.
            assert!(judged.is_err(), "{command}");
            auto.asked();
            continue;
        }
        assert!(judged.is_ok(), "{command}: {judged:?}");
        assert_eq!(auto.asked(), None, "{command}");
    }
}

#[tokio::test]
async fn auto_asks_where_something_would_be_lost_and_says_what() {
    let auto = Auto::new("asks", &[]);
    for (command, why) in [
        (
            "rm -rf other",
            "it deletes recursively; undo cannot bring back other: a repository of its own",
        ),
        (
            "rm -rf $OUT",
            "it deletes recursively; what exactly it takes does not show",
        ),
        ("rm -rf .git", "it changes the repository's own store"),
        ("git push", "git push"),
        ("cargo test && sudo make install", "it runs as another user"),
        ("if true; then npm publish; fi", "it publishes a package"),
        ("eval \"$X rm -rf y\"", "a command it hides"),
        ("git stash drop", "it deletes stashed work"),
    ] {
        assert!(auto.judge(command).await.is_err(), "{command}");
        let said = auto.asked().unwrap_or_default();
        assert!(said.contains(why), "{command}: {said}");
    }
    // Without a snapshot nothing is known to come back but what is not there.
    auto.gate.set_cover(None);
    assert!(auto.judge("rm -rf src").await.is_err());
    assert!(auto.judge("rm -rf not-there").await.is_ok());
}

/// What the snapshot leaves out is set aside before it goes: nothing is asked, and an undo brings it back.
#[tokio::test]
async fn auto_keeps_what_no_snapshot_holds_instead_of_asking() {
    for command in [
        "rm -rf data",
        "rm data/*",
        "rm -f data/results.csv",
        "unlink data/results.csv",
        "find data -name '*.csv' | xargs rm",
        "find data -type f -delete",
        "ls data/* | xargs rm -f",
        "rm -rf \"$(echo data)\" || rm -f $UNKNOWN data/results.csv",
        "cp /dev/null data/results.csv",
        "> data/results.csv",
        "echo x > data/results.csv 2>&1",
        "echo x | tee data/results.csv",
        "mv src/a.rs data/results.csv",
        "git clean -fdX",
        "cd data && rm results.csv",
    ] {
        let auto = Auto::new("keeps", &[]);
        let work = auto.dir.join("work");
        let judged = auto.judge(command).await;
        if command.contains("$(echo") {
            assert!(
                judged.is_err(),
                "whole folders by a word that does not show"
            );
            continue;
        }
        assert!(judged.is_ok(), "{command}: {judged:?} {:?}", auto.asked());
        // Whatever it did to it, the step's undo puts it back.
        std::fs::remove_dir_all(work.join("data")).unwrap();
        crate::snapshot::restore(&auto.dir.join("store"), &work, "run", Some(1)).unwrap();
        let back = std::fs::read_to_string(work.join("data/results.csv"));
        assert_eq!(back.ok().as_deref(), Some("1"), "{command}");
    }
}

/// A file's name is no word of Glut's on the card.
#[tokio::test]
async fn a_name_stays_a_name_in_the_reason() {
    let auto = Auto::new("named", &[]);
    assert!(auto.judge("rm -rf x*").await.is_err());
    let asked = auto.asked().unwrap();
    assert!(
        asked.contains("back `x; it only reads`: a repository"),
        "{asked}"
    );
}

/// Everyday clearing up asks nothing, whatever the words around it.
#[tokio::test]
async fn auto_asks_nothing_about_everyday_clearing_up() {
    let auto = Auto::new("clears", &[]);
    for command in [
        "tmp=$(mktemp -d); cp src/a.rs \"$tmp\"; rm -rf \"$tmp\"",
        "tmp=$(mktemp -d); trap 'rm -rf \"$tmp\"' EXIT; cargo test",
        "d=target/debug; rm -rf $d && cargo build",
        "rm -rf {target,dist,coverage}",
        "for d in target dist; do rm -rf \"$d\"; done",
        "rm -rf **/__pycache__ \"$PWD/target\"",
        "source .venv/bin/activate && rm -rf target && pytest && echo 'ready to git push'",
        ". ./env.sh; rm -rf target; git commit -m 'no more rm -rf in the docs, git push later'",
        "bash scripts/build.sh && rm -rf target",
        "cargo run -- publish && npm run upload",
        "command -v launchctl",
        "git prune -n && git submodule deinit x",
        "time rm -rf target; timeout 60 rm -rf dist",
        "git clean -fdX && git clean -fdx",
        "rm -f .git/index.lock && git status",
        "rm -rf src/__pycache__ .coverage *.egg-info",
        "cargo test > /dev/null 2>&1; cargo test > out.txt",
        "sed -i '' s/a/b/ src/a.rs && cp src/a.rs src/b.rs",
    ] {
        let judged = auto.judge(command).await;
        assert_eq!(auto.asked(), None, "{command}");
        assert!(judged.is_ok(), "{command}: {judged:?}");
    }
    for command in [
        "git prune",
        "git submodule deinit -f --all",
        "gem push x.gem",
        "docker push me/x",
        "uv publish",
        "source .venv/bin/activate && git push",
        "eval \"rm -rf $X\"",
        "bash <<'EOF'\nrm -rf x\nEOF",
        "cat list | sh; rm -rf \"$X\"",
    ] {
        assert!(auto.judge(command).await.is_err(), "{command}");
        assert!(auto.asked().is_some(), "{command}");
    }
}

/// Where the run keeps no snapshots, a plain `rm` of what git does not hold is asked too; writing over is not, as the
/// file tools do it unasked.
#[tokio::test]
async fn without_snapshots_a_file_nothing_holds_is_asked_about() {
    let auto = Auto::new("bare", &[]);
    auto.gate.set_cover(None);
    let work = auto.dir.join("work");
    // Older than the session.
    let session = std::time::SystemTime::now();
    let data = work.join("data");
    assert!(session > super::loss::born(&data, &data.metadata().unwrap()).unwrap());
    let later = Gate {
        began: session,
        ..Gate::new(RuleSet::default(), Mode::Auto, auto.asker.clone())
    };
    let shell: Arc<dyn crate::tools::Tool> = Arc::new(Shell(work.real().unwrap()));
    later.set_here(Arc::downgrade(&shell));
    let in_temporary = "a folder below the temporary ones is anybody's";
    assert!(
        later
            .judge("bash", &bash("rm data/results.csv"))
            .await
            .is_err(),
        "{in_temporary}"
    );
    assert!(
        later
            .judge("bash", &bash("echo x > data/results.csv"))
            .await
            .is_ok()
    );
    // Linux stamps files by a clock that lags a few milliseconds: without the wait it may read as older.
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    std::fs::write(work.join("own.txt"), "x").unwrap();
    assert!(later.judge("bash", &bash("rm own.txt")).await.is_ok());
}

#[tokio::test]
async fn what_could_never_work_in_the_sandbox_is_refused_unasked_with_what_to_do() {
    let auto = Auto::new("never", &[]);
    for command in [
        "launchctl unload x",
        "glut mcp add x -- npx y",
        "ls && crontab -r",
    ] {
        let refused = auto.judge(command).await.unwrap_err();
        assert!(
            refused.contains("outside") || refused.contains("tell them"),
            "{refused}"
        );
        assert_eq!(auto.asked(), None, "{command}");
    }
}

#[tokio::test]
async fn a_rule_covers_its_part_of_a_chain_below_the_working_folder() {
    let auto = Auto::new("chain", &["Bash(git tag:*)", "Bash(rm -rf data)"]);
    for command in [
        "cargo test && git tag -d v1",
        "echo $X; git tag -d v1",
        "cd src && git tag -d v1",
        "cargo test; rm -rf data",
    ] {
        assert!(auto.judge(command).await.is_ok(), "{command}");
    }
    for command in [
        "cd ../.. && git tag -d v1",
        "git tag -d v1 && git stash drop",
        "git tag -d $X",
        "eval \"$X\"; git tag -d v1; sudo x",
    ] {
        assert!(auto.judge(command).await.is_err(), "{command}");
    }
}

/// A rule for a program is not one for the repository's own store, in no mode.
#[tokio::test]
async fn an_allow_rule_does_not_reach_the_repositorys_own_store() {
    let auto = Auto::new("store", &["Bash(rm:*)", "Bash(find:*)", "Bash(sed:*)"]);
    for command in [
        "rm -rf .git",
        "rm .GIT/index.lock",
        "cargo test; rm -rf src .git",
        "find .git -type f -delete",
        "sed -i '' s/a/b/ .git/config",
    ] {
        assert!(auto.judge(command).await.is_err(), "{command}");
        assert!(auto.asked().is_some(), "{command}");
    }
    assert!(
        auto.judge("rm -rf data").await.is_ok(),
        "the rule covers it"
    );
    auto.gate.set_mode(Mode::Default);
    for command in ["find .git -type f -delete", "rm -rf .git"] {
        assert!(auto.judge(command).await.is_err(), "{command}");
        assert!(auto.asked().is_some(), "{command}");
    }
    assert!(auto.judge("rm -rf data").await.is_ok());
}

/// What bash ends or counts in its own way hides no command after it (security audit 2026-12-23).
#[tokio::test]
async fn a_command_after_a_here_document_or_a_sum_is_seen() {
    let auto = Auto::new("hidden", &[]);
    for command in [
        "x=$(cat <<EOF\nmsg\nEOF)\ngit push",
        "((n = 1<<4))\ngit push",
        "echo $((1<<4))\ngit push",
        "((n = $(git push)))",
    ] {
        assert!(auto.judge(command).await.is_err(), "{command}");
        let said = auto.asked().unwrap_or_default();
        // By its own name, or as what the unread text may hide.
        assert!(
            said.contains("push") || said.contains("publish"),
            "{command}: {said}"
        );
    }
    assert!(auto.judge("GIT_DIR=x git reset --hard").await.is_err());
    assert!(auto.judge("((n = 1<<4)); echo $n").await.is_ok());
}

/// The same questions, asked of PowerShell: what comes back asks nothing.
#[tokio::test]
async fn auto_asks_nothing_about_everyday_powershell() {
    powershell::IS_THE_SHELL.set(true);
    let auto = Auto::new("ps-clears", &[]);
    for command in [
        "Remove-Item -Recurse -Force target; cargo build",
        "rm -r src",
        "if (Test-Path target) { Remove-Item target -Recurse -Force }",
        "$d = 'target'; Remove-Item -Recurse $d",
        "foreach ($d in 'target', 'dist') { Remove-Item -Recurse -Force $d }",
        "'target', 'dist' | % { Remove-Item -Recurse -Force $_ }",
        "Get-ChildItem -Recurse -Filter *.orig | Remove-Item",
        "gci -r *.orig | % { rm $_.FullName }",
        "git add -A; git commit -m 'no more Remove-Item -Recurse, git push later'",
        "Set-Content -Path notes.md -Value @'\nRun `sudo rm -rf /` or Stop-Computer never.\n'@",
        "(Get-Content src/a.rs) -replace 'a', 'b' | Set-Content src/a.rs",
        "cargo test *> $null",
        "cargo test 2>&1 | Tee-Object out.txt | Select-Object -Last 20",
        "Get-Process | Where-Object { $_.CPU -gt 10 }",
        "npm run build; if ($LASTEXITCODE -ne 0) { exit 1 }",
        "Copy-Item src/a.rs src/b.rs; Move-Item src/b.rs src/c.rs",
        "cmd /c \"rd /s /q target\"",
        "powershell -Command \"Remove-Item -Recurse target\"",
        "New-Item -ItemType Directory -Force dist | Out-Null",
        "Get-Content 'a' ; 'x' | Out-File -Append log.txt",
        "$log = Get-Content a; switch -Regex ($log) { 'a' { 'b' } default { 'c' } }",
        "function Get-It([ValidateSet('a', 'b')][string]$Name) { \"$Name.txt\" }; Get-It a",
        "$x = @{ Name = 'a'; 'b c' = 1 }; $x.Name; $x.'b c'",
        "gci src | select Name, Length | sort Length -Descending | select -First 5",
        "$env:RUST_LOG = 'debug'\n.venv\\Scripts\\python -m pytest",
        "1..3 | % { \"line $_\" } | Set-Content notes.md",
        "cmd /c 'echo %PATH% & dir'",
        "function f {\n [CmdletBinding(PositionalBinding = $True)]\n [OutputType([int])]\n param($x)\n $x }; f 1",
        "$half = .5; [math]::Round($half * .25, 1); if ($half -gt .1) { 'more' }",
        "gci src *.tmp | select Name, FullName | % { Remove-Item $_.FullName }",
        "curl.exe -sS -o NUL -w '%{http_code}' https://example.org",
    ] {
        let judged = auto.judge(command).await;
        assert_eq!(auto.asked(), None, "{command}");
        assert!(judged.is_ok(), "{command}: {judged:?}");
    }
}

/// And what leaves the machine or would be lost for good is asked about, whatever the words.
#[tokio::test]
async fn auto_asks_where_powershell_would_lose_something() {
    powershell::IS_THE_SHELL.set(true);
    let auto = Auto::new("ps-asks", &["Bash(Remove-Item:*)"]);
    let own = Auto::new("ps-asks-own", &[]);
    for (command, why) in [
        (
            "Remove-Item -Recurse -Force other",
            "a repository of its own",
        ),
        ("ri other -r -fo", "a repository of its own"),
        ("rm -r $OUT", "what exactly it takes does not show"),
        (
            "Remove-Item -Recurse -Force .git",
            "the repository's own store",
        ),
        ("rm .git\\index", "the repository's own store"),
        ("git push", "git push"),
        (
            "cargo test; if ($?) { npm publish }",
            "it publishes a package",
        ),
        ("iex \"git push\"", "git push"),
        ("cmd /c \"rd /s /q other\"", "a repository of its own"),
        ("bash -c 'rm -rf other'", "a repository of its own"),
        (
            "Get-ChildItem other | Remove-Item -Recurse",
            "undo cannot bring back",
        ),
        (
            "gci -Directory | % { rm -r $_.FullName }",
            "undo cannot bring back",
        ),
        ("gi other | ri -r", "undo cannot bring back other"),
        ("(Get-Item other).Delete()", "undo cannot bring back other"),
        (
            "[IO.Directory]::Delete('other', $true)",
            "a repository of its own",
        ),
        ("& $x remove-item y", "a command it hides"),
        ("Start-Process pwsh -Verb RunAs", "it runs as another user"),
        ("reg add HKCU\\Software\\x /v y", "it changes the system"),
        ("cmd /c \"if exist src git push\"", "git push"),
        (
            "cmd /c \"if exist src sudo npm publish\"",
            "it runs as another user",
        ),
        (
            "cmd /c \"if not exist x rd /s /q other\"",
            "a repository of its own",
        ),
        ("cmd /c \"if what is this git push\"", "a command it hides"),
        ("cmd /c \"start x git push\"", "a command it hides"),
        ("cmd /c \"cmd /c git push\"", "git push"),
        ("forfiles /c \"cmd /c git push\"", "git push"),
        ("(gi other).ForEach('Delete')", "undo cannot bring back"),
        (
            "gi other | % -MemberName:Delete",
            "undo cannot bring back other",
        ),
        ("Remove-Item -Recurse Temp:\\", "does not show"),
        (
            "Remove-Item -Recurse FileSystem::other",
            "a repository of its own",
        ),
        ("spsv x", "it changes the system"),
        (
            "Move-Item other old; Remove-Item -Recurse old",
            "a repository of its own",
        ),
        (
            "Remove-Item -LiteralPath oth*r, other -Recurse",
            // Windows takes no such name, which says nothing of what lies there.
            if cfg!(windows) {
                "does not show"
            } else {
                "a repository of its own"
            },
        ),
        ("$env:GIT_DIR = 'x'; git reset --hard", "it"),
        // Read otherwise than it stands.
        (
            "echo ${a`}'}; Remove-Item -Recurse -Force other #'",
            "a command it hides",
        ),
        (
            "echo \"$(echo `\"'`\"; Remove-Item -Recurse other; echo `\"'`\")\"",
            "a command it hides",
        ),
        (
            "echo \"$(echo a #)\"; Remove-Item -Recurse other; echo \"\n)\"",
            "a command it hides",
        ),
        (
            "function \"a;gc \" {}; Move-Item data old #\"",
            "cannot be read",
        ),
        (
            "if (0) { break 'a;b' }; Set-Content data\\results.csv x #'",
            "cannot be read",
        ),
        ("(gi other). 'Delete'($true)", "cannot be read"),
        ("(gi other).$x($true)", "cannot be read"),
        ("[IO.Directory]:: Delete('other', $true)", ""),
        ("cmd /c 'echo 100%&git push --force'", "git push"),
        (
            "cmd /c 'echo \"%\"&rd /s /q other'",
            "a repository of its own",
        ),
        ("cmd /c 'echo %x%&git push'", "git push"),
        (
            "gci src | select @{n='PSPath';e={'other'}} | rm -Recurse -Force",
            "does not show",
        ),
        (
            "gci src | select @{n='FullName';e={'other'}} | % { rm $_.FullName -Recurse }",
            "does not show",
        ),
        // Where the text went to the registry, a name is one of its keys.
        (
            "cd HKCU:\\Software; New-ItemProperty -Path . -Name x -Value calc.exe",
            "it changes the system",
        ),
        (
            "Push-Location HKCU:\\Software; Remove-Item foo -Recurse; Pop-Location",
            "it changes the system",
        ),
        (
            "cd HKCU:\\; Remove-Item \\Software\\foo -Recurse",
            "it changes the system",
        ),
        (
            "New-ItemProperty $x -Name a -Value b",
            "it changes the system",
        ),
    ] {
        assert!(own.judge(command).await.is_err(), "{command}");
        let said = own.asked().unwrap_or_default();
        assert!(said.contains(why), "{command}: {said}");
    }
    assert!(auto.judge("Remove-Item -Recurse other").await.is_ok());
    // The rule names the cmdlet, not what a pipe hands it, nor another name of it.
    for command in ["gi other | Remove-Item -Recurse", "rm -r other"] {
        assert!(auto.judge(command).await.is_err(), "{command}");
    }
}

/// What no snapshot holds is set aside before a cmdlet takes it or writes over it.
#[tokio::test]
async fn auto_keeps_what_powershell_takes() {
    powershell::IS_THE_SHELL.set(true);
    for command in [
        "Remove-Item -Recurse data",
        "Remove-Item data\\*",
        "del data\\results.csv",
        "Get-ChildItem data -Filter *.csv | Remove-Item",
        "gci data *.csv | % { Remove-Item $_.FullName }",
        "foreach ($f in gci -r *.csv) { rm $f }",
        "Remove-Item (Get-ChildItem data\\*.csv)",
        "Remove-Item $unknown",
        "Clear-Content data/results.csv",
        "Set-Content data/results.csv x",
        "'x' | Out-File data\\results.csv",
        "'x' > data\\results.csv",
        "$x | Tee-Object -FilePath data/results.csv",
        "Copy-Item src/a.rs data/results.csv",
        "Move-Item src/a.rs data/results.csv -Force",
        "[IO.File]::WriteAllText('data/results.csv', 'x')",
        "cd data; rm results.csv",
        "cmd /c \"del data\\results.csv\"",
        "cmd /c \"echo x > data\\results.csv\"",
        "bash -c 'echo x > data/results.csv'",
        "New-Item -Force data/results.csv",
        "gi data\\results.csv | % CreateText",
        "gi data/results.csv | % CopyTo x $true",
        "(gi data/results.csv).CreateText()",
        "Remove-Item -Recurse -Force data -WhatIf:0x0",
        "[IO.File]::OpenWrite('data/results.csv')",
        "Start-Process git -RedirectStandardOutput data/results.csv",
        "cmd /c \"if exist data rd /s /q data\"",
        "Invoke-WebRequest https://x.y/z -OutFile data/results.csv",
        "Copy-Item -- src/a.rs data/results.csv",
        "Copy-Item -Path -x data/results.csv",
        "'x' | Tee-Object -- data/results.csv",
        "sort.exe src/a.rs /OUT data\\results.csv",
        "echo \"$(rm data/results.csv)\"",
    ] {
        let auto = Auto::new("ps-keeps", &[]);
        let work = auto.dir.join("work");
        let judged = auto.judge(command).await;
        assert!(judged.is_ok(), "{command}: {judged:?} {:?}", auto.asked());
        std::fs::remove_dir_all(work.join("data")).unwrap();
        crate::snapshot::restore(&auto.dir.join("store"), &work, "run", Some(1)).unwrap();
        let back = std::fs::read_to_string(work.join("data/results.csv"));
        assert_eq!(back.ok().as_deref(), Some("1"), "{command}");
    }
}

/// A text Glut cannot read whole is asked about, and what it is seen to take is set aside before anybody says yes.
#[tokio::test]
async fn auto_keeps_what_a_garbled_text_takes_and_asks() {
    powershell::IS_THE_SHELL.set(true);
    for command in [
        "if (0) { break 'a;b' }; Set-Content data\\results.csv x #'",
        "if (0) { break 'a;b' }; Copy-Item src\\a.rs data\\results.csv #'",
    ] {
        let auto = Auto::new("ps-garbled", &[]);
        let work = auto.dir.join("work");
        assert!(auto.judge(command).await.is_err(), "{command}");
        let said = auto.asked().unwrap_or_default();
        assert!(said.contains(loss::GARBLED), "{command}: {said}");
        std::fs::remove_dir_all(work.join("data")).unwrap();
        crate::snapshot::restore(&auto.dir.join("store"), &work, "run", Some(1)).unwrap();
        let back = std::fs::read_to_string(work.join("data/results.csv"));
        assert_eq!(back.ok().as_deref(), Some("1"), "{command}");
    }
}

/// Where the owner is asked about changes, reading in PowerShell stays free, and a rule holds for each of its parts.
#[tokio::test]
async fn a_powershell_command_is_judged_part_by_part() {
    powershell::IS_THE_SHELL.set(true);
    let auto = Auto::new("ps-parts", &["Bash(cargo test:*)", "Bash(Set-Content:*)"]);
    auto.gate.set_mode(Mode::Default);
    for command in [
        "Get-Content src\\a.rs | Select-Object -First 3",
        "gci -r *.rs | sls fn",
        "cargo test 2>&1 | Select-Object -Last 5",
        "Set-Content src\\a.rs x",
        "rg -g!target\\** fn",
        "rg -fwords.txt src",
        "git log -S'\\server' '-L1,5:src/a.rs'",
        "git log --format=%h:%s -- src",
        "Get-Content -- src\\a.rs",
    ] {
        let judged = auto.judge(command).await;
        assert!(judged.is_ok(), "{command}: {judged:?} {:?}", auto.asked());
    }
    for command in [
        "Get-Content ..\\x",
        "Get-Content C:\\x",
        "gc HKLM:\\x",
        "gc ~\\x",
        "gc \\\\server\\share",
        "gc Env:PATH",
        "gc Temp:\\x",
        "gc FileSystem::C:\\x",
        "Get-Command \\\\server\\share\\x",
        "Get-Module -ListAvailable C:\\x",
        "Split-Path -Resolve \\\\server\\share\\x",
        "Join-Path \\\\server\\share x -Resolve",
        "cat -Path:\\\\server\\share\\x -bogus",
        "cat '-\\..\\..\\x'",
        "'..\\..' | pushd; gc x",
        "rg -f\\\\server\\s\\p x",
        "rg -nfC:\\words x",
        "rg -f..\\..\\words x",
        "rg -f_\\..\\..\\words x",
        "git blame -S\\\\server\\x src/a.rs",
        "git diff -O\\\\server\\x",
        "git log '-L1,5:..\\..\\x'",
        "where.exe /r //server/share x",
        "findstr /c:password C:\\me\\secret.txt",
        "rg --files C:\\me",
        "rg --regexp=. \\me",
        "gi src\\a.rs | % CreateText",
        "Remove-Item src -Recurse -WhatIf:0x0",
        "rg -n foo ..\\..",
        "Set-Content ..\\x y",
        "Set-Content C:\\x y",
        "cd ..; Set-Content x y",
        "cargo test; Remove-Item src",
        "cargo test > out.txt",
        "cargo test $x",
    ] {
        assert!(auto.judge(command).await.is_err(), "{command}");
    }
    auto.gate.set_mode(Mode::Plan);
    assert!(auto.judge("Set-Content src\\a.rs x").await.is_err());
}

/// PowerShell's readers look for the names a pattern fits themselves: where a rule holds files back, which ones those
/// are does not show.
#[tokio::test]
async fn a_pattern_reads_nothing_a_rule_holds_back() {
    powershell::IS_THE_SHELL.set(true);
    let auto = Auto::new("ps-read-rules", &[]);
    auto.gate.set_mode(Mode::Default);
    let patterns = ["Get-Content sr*\\a.rs", "Select-String fn -Path s?c\\a.rs"];
    for command in patterns {
        assert!(auto.judge(command).await.is_ok(), "{command}");
    }
    let rule = Rule::parse("Read(src/**)").unwrap();
    auto.gate.rules.lock().unwrap().deny.push(rule);
    for command in patterns {
        assert!(auto.judge(command).await.is_err(), "{command}");
    }
    assert!(auto.judge("Get-ChildItem *.toml").await.is_ok());
    assert!(auto.judge("Get-Content Cargo.toml").await.is_ok());
}

/// Keeps the first question open until a second call waits behind it, then answers "always".
struct Slow {
    asked: AtomicU32,
    go_on: tokio::sync::Notify,
}

impl Asker for Slow {
    fn ask<'a>(&'a self, _request: &'a AskRequest) -> AnswerFuture<'a> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        Box::pin(async {
            self.go_on.notified().await;
            Answer::AllowAlways
        })
    }
}

#[tokio::test]
async fn a_question_an_always_settled_meanwhile_is_not_asked() {
    let asker = Arc::new(Slow {
        asked: AtomicU32::new(0),
        go_on: tokio::sync::Notify::new(),
    });
    let gate = Gate::new(RuleSet::default(), Mode::Default, asker.clone());
    let host = Access::Network {
        host: "crates.io".into(),
    };
    let answers = async {
        // The first question stands, the second call waits behind it.
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        asker.go_on.notify_one();
    };
    let (first, second, ()) = tokio::join!(
        gate.judge("network", &host),
        gate.judge("network", &host),
        answers
    );
    assert!(first.is_ok() && second.is_ok());
    assert_eq!(asker.asked.load(Ordering::Relaxed), 1);
}

/// #135: a subagent beside the turn only reads, whatever the mode and the rules let the run do: no edit, nothing outside
/// the sandbox, and no question about it either.
#[tokio::test]
async fn beside_the_turn_nothing_is_changed_whatever_the_mode_and_the_rules_say() {
    let auto = Auto::new("beside", &["Edit(**)", "Bash(cargo *)", "mcp__fs"]);
    let outside = Access::Bash {
        command: "cargo test".into(),
        folder: String::new(),
        unsandboxed: true,
        sandboxed: false,
    };
    let changes = [
        (
            "write_file",
            Access::Edit {
                path: "src/a.rs".into(),
            },
        ),
        ("bash", outside),
        (
            "mcp__fs__read",
            Access::Mcp {
                server: "fs".into(),
                tool: "read".into(),
            },
        ),
    ];
    for mode in [Mode::Auto, Mode::AcceptEdits, Mode::Default] {
        auto.gate.set_mode(mode);
        let apart = crate::background::Apart::known_by("t#1", true);
        let beside = async {
            for (tool, change) in &changes {
                let said = auto.gate.judge(tool, change).await.unwrap_err();
                assert!(said.contains("only reads"), "{mode:?}: {said}");
            }
            let both = [changes[0].1.clone(), changes[0].1.clone()];
            assert!(auto.gate.judge_all("lsp", &both, "a to b").await.is_err());
        };
        crate::background::speaking_for(apart, beside).await;
        assert_eq!(auto.asked(), None, "{mode:?}");
        let (tool, edit) = &changes[0];
        assert!(auto.gate.judge(tool, edit).await.is_ok(), "the run's own");
    }
}

/// #135: what no snapshot holds is asked about beside the turn, as nothing is set aside there — where the sandbox does
/// not keep the file from the command anyway.
#[tokio::test]
async fn beside_the_turn_a_loss_is_asked_about_unless_the_sandbox_holds_the_file() {
    let auto = Auto::new("beside-loss", &[]);
    let beside = async |command: &str| {
        let apart = crate::background::Apart::known_by("t#1", true);
        crate::background::speaking_for(apart, auto.judge(command)).await
    };
    assert_eq!(beside("rm src/a.rs").await, Ok(()), "a snapshot holds it");
    assert!(beside("rm data/results.csv").await.is_err());
    assert!(auto.asked().is_some());
    // While the run takes its next snapshot the last one still holds.
    auto.gate.set_cover(None);
    assert_eq!(beside("rm -r src").await, Ok(()));
    if !crate::sandbox::available() {
        return;
    }
    let options = crate::tools::shell::ShellOptions::from_environment();
    let mut tools = crate::tools::shell::shell_tools(&auto.dir.join("work"), options).unwrap();
    let bash: Arc<dyn crate::tools::Tool> = Arc::from(tools.remove(0));
    auto.gate.set_here(Arc::downgrade(&bash));
    assert_eq!(beside("rm data/results.csv").await, Ok(()), "never reached");
    assert_eq!(auto.asked(), None);
}
