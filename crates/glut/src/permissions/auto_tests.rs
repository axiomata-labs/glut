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
        let work = dir.join("work").canonicalize().unwrap();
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
    assert!(
        session
            > std::fs::metadata(work.join("data"))
                .unwrap()
                .created()
                .unwrap()
    );
    let later = Gate {
        began: session,
        ..Gate::new(RuleSet::default(), Mode::Auto, auto.asker.clone())
    };
    let shell: Arc<dyn crate::tools::Tool> = Arc::new(Shell(work.canonicalize().unwrap()));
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

/// #135: a subagent the run goes on beside deletes unasked what the last snapshot holds, but nothing is set aside for it
/// — the run's step would let go of that — and nothing made since is taken for its own.
#[tokio::test]
async fn beside_the_turn_only_what_a_snapshot_holds_goes_unasked() {
    let auto = Auto::new("beside", &[]);
    let judge = async |command: &str, loose: bool| {
        let apart = crate::background::Apart::known_by("t#1", loose);
        crate::background::speaking_for(apart, auto.judge(command)).await
    };
    for loose in [false, true] {
        assert_eq!(judge("rm src/a.rs", loose).await, Ok(()), "{loose}");
        assert_eq!(judge("rm -rf target", loose).await, Ok(()), "{loose}");
    }
    let work = auto.dir.join("work");
    std::fs::write(work.join("new.rs"), "the owner's").unwrap();
    for command in ["rm data/results.csv", "rm new.rs"] {
        assert!(judge(command, true).await.is_err(), "{command}");
        assert!(auto.asked().is_some(), "{command}");
        assert_eq!(judge(command, false).await, Ok(()), "waited for: {command}");
    }
    // While the run takes its next snapshot the last one still holds.
    auto.gate.set_cover(None);
    assert!(judge("rm data/results.csv", true).await.is_err());
    assert_eq!(judge("rm -r src", true).await, Ok(()));
    // Where there was none it knows of nothing that comes back — nor, as a run without snapshots does, that what was
    // made since is its own.
    let asker = Arc::new(Refuses::default());
    let bare = Arc::new(Gate::new(RuleSet::default(), Mode::Auto, asker.clone()));
    let _ = asker.gate.set(Arc::downgrade(&bare));
    let apart = crate::background::Apart::known_by("t#1", true);
    let deletes = async { bare.judge("bash", &bash("rm -r src")).await };
    assert!(
        crate::background::speaking_for(apart, deletes)
            .await
            .is_err()
    );
    assert!(Cover::default().is_none() && !Cover::default().only_looked_at().is_none());
}

/// #135: whatever let its edit through — `auto`, a mode that edits free, a rule —, a subagent the run goes on beside
/// writes over nothing unasked that only setting aside would bring back; a run's own edits are as ever.
#[tokio::test]
async fn beside_the_turn_an_edit_of_what_no_snapshot_holds_is_asked() {
    let edit = |path: &str| Access::Edit { path: path.into() };
    let auto = Auto::new("edits", &[]);
    let ruled = Auto::new("edits-ruled", &["Edit(data/**)"]);
    let modes = [
        (&auto, Mode::Auto),
        (&auto, Mode::AcceptEdits),
        (&ruled, Mode::Default),
        (&ruled, Mode::DontAsk),
    ];
    for (at, mode) in modes {
        at.gate.set_mode(mode);
        let apart = crate::background::Apart::known_by("t#1", true);
        let judge = async |path: &str| {
            let judged = at.gate.judge("write_file", &edit(path)).await;
            (judged.is_ok(), at.asked())
        };
        let beside = async |path: &str| {
            crate::background::speaking_for(Arc::clone(&apart), judge(path)).await
        };
        // The run's own, and those of one its call waits for: let through, the file set aside.
        assert_eq!(judge("data/results.csv").await, (true, None), "{mode:?}");
        let waited = crate::background::Apart::known_by("t#2", false);
        let judged = crate::background::speaking_for(waited, judge("data/results.csv")).await;
        assert_eq!(judged, (true, None), "{mode:?}");

        let (allowed, asked) = beside("data/results.csv").await;
        assert!(!allowed, "{mode:?}");
        match mode {
            Mode::DontAsk => assert_eq!(asked, None, "refused: that mode asks nothing"),
            _ => assert!(asked.unwrap().contains("it writes over files"), "{mode:?}"),
        }
        // While the run takes its next snapshot too.
        at.gate.set_cover(None);
        assert!(!beside("data/results.csv").await.0, "{mode:?}");
        // A file it makes there is its own from then on; one the snapshot holds comes back.
        assert_eq!(beside("data/made.csv").await, (true, None), "{mode:?}");
        std::fs::write(at.dir.join("work/data/made.csv"), "its own").unwrap();
        assert_eq!(beside("data/made.csv").await, (true, None), "{mode:?}");
        std::fs::remove_file(at.dir.join("work/data/made.csv")).unwrap();
        if std::ptr::eq(at, &auto) {
            assert_eq!(beside("src/a.rs").await, (true, None), "{mode:?}");
        }
        // Several files as one change: one question, or none.
        let both = [edit("data/made.csv"), edit("data/results.csv")];
        let all = async {
            let judged = at.gate.judge_all("lsp", &both, "a to b").await;
            (
                judged.is_ok(),
                at.asker.asked.lock().unwrap().drain(..).count(),
            )
        };
        let judged = crate::background::speaking_for(Arc::clone(&apart), all).await;
        assert_eq!(
            judged,
            (false, usize::from(mode != Mode::DontAsk)),
            "{mode:?}"
        );
        let last = at.gate.last_cover.lock().unwrap().clone();
        at.gate.set_cover(last);
    }
}
