# AGENTS.md

Guidance for coding agents working in this repository — Claude Code reads it through `CLAUDE.md`. Short and
pointer-heavy: it is loaded on every turn.

## What this is

**Glut**, an agent harness: a lean tool-calling loop over an OpenAI-compatible model API (OpenRouter, Ollama), with
guarded file tools, an OS sandbox for every command (macOS Seatbelt, Linux bubblewrap plus seccomp) and a network gate, refusal limits, compaction of
its own, snapshots before every changing step, LSP errors after an edit, code mode (QuickJS), MCP, skills, hooks,
subagents and journals that let a lost run resume.

- `crates/glut` — the harness as a library, with its headless commands (`glut::cli`: `glut run` writes JSON lines on
  stdout, `glut resume|undo|gain|providers|models`).
- `crates/glut-tui` — the program `glut`: the terminal UI, and the headless commands as its subcommands (T43: `axh`
  is gone, and so is `~/.axh` — everything is `~/.glut` / `.glut`).
- `crates/glut-app` — what every surface shares (glut-notes/plans/glut-gui.md G14): a session's turns and questions
  (`session.rs`, `host.rs`), the store, the text commands (`said.rs`), messages between agents and windows, the
  catalog of words (`texts/`). Nothing of the terminal goes in here: what a screen draws stays in its own crate.
- `crates/glut-gui` — the program `glut-gui`, Glut's window on Schimmer (GPUI): the same sessions through `glut-app`,
  drawn instead of printed (glut-notes/plans/glut-gui.md; in each release, not on crates.io). `live.rs` is one
  session, `window.rs` and `window/` what is shown of them, one file per page or part; its commands are named in
  `window/commands.rs` (`HERE`, `SAID_FOR_THE_TERMINAL`), its keys go through `window/keys.rs`, its pictures without a
  screen come from `window/sample.rs` (feature `shots`).
- `crates/xtask` — the website, the recordings and the deploy (`cargo run -p xtask -- site build|check|serve|deploy`).

Glut grew inside a larger project, Axiomata, which still builds Glut as a library: keep public items stable, and say
so in the changelog when one changes.

## Rules

- **Glut depends on nothing of Axiomata's** but `axiomata-files` (`../Axiomata-Foundation`, the guarded file service),
  `axiomata-plugin` (the plugin host the Axiomata apps share) and `axiomata-projects` (the repository a folder belongs
  to): no `axiomata-core`, no Tauri. The manifest names
  them by their GitHub repository; the local `.cargo/config.toml` (not checked in) patches that to
  `../Axiomata-Foundation`, and Axiomata's root manifest does the same — one copy of their types in either tree. What Axiomata adds comes in as plain values or a trait the caller implements.
- **A new Glut setting starts here** — `~/.glut/settings.json` (the owner's only; a project's `.glut/` is read with
  care), a `glut run` flag or frontmatter; Axiomata's settings only pass a value on top.
- Runtime data: `~/.glut/` (settings, mcp.json, runs, snapshots, lean.jsonl).

## Commands

```sh
cargo build                      # the library and glut (the TUI and the headless commands, crates/glut-tui)
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                       # live tests are #[ignore]d (tests/live.rs: GLUT_LIVE_* variables)
cargo run --bin glut -- run --base-url https://openrouter.ai/api --model <id> "prompt"   # key in GLUT_API_KEY
cargo run --bin glut -- providers add openrouter --model <id>   # once: a provider, its key in the Keychain
cargo run --release --bin glut   # the TUI in the current folder, on the default provider
scripts/install-dev.sh           # glut for every terminal: ~/.cargo/bin, linked once into /usr/local/bin (asks, sudo)
scripts/build-app.sh --install   # the window as /Applications/Glut.app (macOS; quit a running one first)
```

## Traps worth knowing before you touch things

- **Glut's code mode has no regular expressions** (`crates/glut/src/codemode.rs` `Intrinsics`): the bundled
  quickjs-ng has an open heap-write advisory in its regex compiler (GHSA-rxpx-wj25-jhqq) — do not add `RegExp` back
  until rquickjs bundles a fixed engine; `cargo audit` cannot see GitHub advisories. A script's tool calls go through
  `run.rs` `perform` like direct ones — never call the toolbox from `codemode.rs`. Language servers asked after an
  edit (`diagnostics.rs` `SAFE_PROGRAMS`) must never run the project's code: an agent writes the files they read.
- **The Linux sandbox holds what Seatbelt holds, by mounts** (T59, `crates/glut/src/sandbox/{bwrap,linux,scan}.rs`):
  every sandboxed start goes through `Policy::command` (the shell, hooks, jobs, language servers) — never spawn
  `sandbox-exec` or `bwrap` yourself. bubblewrap runs this build's `glut` as its helper (`sandbox::serve_helper`, first
  thing in `main`) as the namespace's PID 1, not dumpable (`--as-pid-1`: no unfiltered process a command could write
  into): it checks inside that every `.env` is closed, relays `127.0.0.1:<port>` to the proxy's `Bridge` socket and
  starts the command under seccomp (Glut's own BPF, `sandbox/seccomp.rs`, tested through an interpreter: no socket but
  IPv4/IPv6/netlink, no namespace, mount, `io_uring`, keyring, other process's memory, no x32 call; every capability
  dropped) — a helper a command may write is refused. Mounts cover only
  what exists, so `scan::search` runs before every command (the `.env` files to cover, the guarded paths; a search
  past `MAX_ENTRIES` runs no command) and `scan::Watch::settle` after it, even when the run is dropped, moving what it
  made that a Seatbelt pattern refuses (`.envrc`, `.git`, a protected name, a git folder's `config`/`hooks`/
  `commondir`…) to `~/.glut/quarantine` through folders opened without links — keep both around any new way a command
  runs. While the command runs, `sandbox/watcher.rs` (inotify, `scan::Rules` — keep it equal to the search's guarded
  set, a test compares them) moves such a name the moment it appears; **left open** is that moment — a tool of the
  owner's that runs it then (an editor's git, a prompt's `git status`) runs the command's code. The owner's switch
  `/sandbox git read-only` (`~/.glut/sandbox.json`, `sandbox::choices`, read before every command, an unreadable file
  counts as on) keeps every git folder read-only on both systems and closes it for them — on Linux the ones the
  search found (not inside a build folder it skips). What was there at the start was mounted as it was, so a change to
  it came from outside (the owner's `git config` renames a new `config` in): neither the watch nor the check after
  moves it. On macOS too the search runs before every command and the check after it (a folder moved in whole passes
  Seatbelt's path rules; it skips git folders' own parts, which only an outside tool changes there). A protected
  name (`sandbox::PROTECTED_IN_ROOT`) is
  refused at any depth of the working folder on both systems, in any case and through APFS's Unicode folds (`ſ`, `K`, `ﬁ` …: `sandbox::folded`, the one way
  to compare a name with a protected one, in the file tools too),
  but a package's `.vscode` inside `node_modules` (`PACKAGES`/`PACKAGED`) — never widen that exemption: a folder made
  elsewhere and moved into place whole passes every path rule (security audit 2026-11-04). Where `GLUT_HOME` is moved (what is the user's — a `~`, the
  caches, the folder checks — is `settings::user_home_beside`, the real `$HOME`), its `.glut` is read- and write-denied as the real one
  (`sandbox::secrets`, `glut_state`), and the `/sandbox` switches hold as the stricter of both files. A covered secret is a
  mode-000 placeholder from `~/.glut/sandbox`, so a read is refused rather than empty; a secret made after a job started stays
  open to that job. Every session's scratch folder lies in one `glut-shells-<uid>` no command writes (macOS too). Seatbelt judges by path, so on macOS `Policy::hold` keeps
  what is held where it lies (security audit 2026-12-24): each `.env`, protected name and git folder with every folder
  on its way (`stays`, from the search before each command), no folder cloned whole (`file-clone`: the copy would lie
  where no rule holds), no image mounted but in `/Volumes`, no disk snapshot. A new place a command may not read or
  change goes through `read_denied`, `write_denied` or the search, never through a path rule of its own, or a moved
  folder leaves it behind. A folder git takes for a repository by its shape (`HEAD`, `objects`, `refs`) counts as a git
  folder whatever its name (`scan::is_git_folder`); a folder a tool fills is searched for repositories whole, for
  `.env` files two levels down, a new one whole for both (`look_for_repositories`, `scan::Kept`: a folder is read anew
  only once its `ctime` changed). A link among the held names is held where it leads, with every
  link on the way (`sandbox/links.rs`, `Policy::linked_names`, `linked_secrets`): path rules judge the real path, and
  bubblewrap mounts over no link — it starts nothing at all. Seatbelt keeps each link in its place; on Linux a changed
  one is put back after the command (`links::put_back`; every folder on the way to it and to where it leads is bound,
  so none can be moved), and what it led to holds for a command started meanwhile (`UnderWay`). A link known before,
  or to a command under way, is the owner's by its name and what it names (`links::hops`) — never by its inode, which
  putting it back changes. Where they differ, the earliest command under way is right: what a later one's search saw may
  be what the first made of the link (security audit 2026-12-25). `links::Book` keeps what the commands beside each other
  did: a link of a command's own is none of the owner's to one that found it there (`Found::doubted`: none is put back,
  its maker answers for it), nor is one Glut moved away (`takes`, before it moves), and one Glut put back is
  (`Book::stands`). A new `.env` link goes to the quarantine wherever it leads (it would close a source, or the owner's
  `~/.gitconfig`, to every later command) but to another secret `.env` that lies there, where no command writes, nor on
  the way to it: that one stays, told of. Nothing is moved away for a link where the command could not write, and none
  is put back that was gone before the command began. A git folder's link is written as one. A folder a command closed
  (`chmod 600`) gets its owner's rights back and is searched. More to cover than bubblewrap takes arguments
  (`bwrap::MOST_ARGUMENTS`) runs no command, said so.
  `allowLocalBinding` means nothing there (a command's localhost is its own). Tested in Docker only (`--security-opt
  seccomp=unconfined --security-opt systempaths=unconfined`); the library's own tests reach the helper through
  `GLUT_TEST_HELPER`.
- **What the systems do differently has one place each** (`crates/glut/src/{paths,folder,own,lock,processes,group,wire,
  ambient,desktop,win}.rs`): never `canonicalize`, `File::lock`, a socket, a signal or `HOME` beside them
  (`clippy.toml` refuses some). Paths stand with `/` wherever they are shown, judged or kept (`paths::text`,
  `Real::real`), are compared by `is_same_name`/`is_within`, a folder is asked for by `paths::folder`. A path from a
  model, a project or git goes through `paths::is_elsewhere`/`named_in` before anything touches it: on Windows a look
  at `\\server\share` signs the owner in there, and so does one at a link that leads there. `Real::real` and `look` (in
  place of `exists`, `is_dir`, `is_file` for what lies in a project), `own::open` and `open_to_look` follow no such
  link; `opened` does, for the owner's home and a folder they named alone. A name taken from a branch or a copy goes
  through `is_read_otherwise` (`GIT~1`, `.git::…`, a dot at the end). A Windows call with a path takes
  `win::wide_path`. A program of Windows' own is started by `ambient::system_program`, never by its name, and
  everything Glut starts there gets `ambient::NOT_FROM_HERE`. A `~/.glut` other users may write into is closed at the
  start (`settings::home_dir`).
- **On Windows commands run in PowerShell, and the gate reads them as such** (`permissions/powershell.rs`,
  `powershell/cmdlets.rs`): a reader of its own, held against the answers of the real parsers of 5.1 and 7
  (`powershell/fixtures`; a new sample needs its answer from the workflow `powershell-parser.yml`). What it does not
  know it asks about; a cmdlet counts as a reader by its entry alone, with every parameter that writes, runs or reaches
  another machine left out. The POSIX reader stays for `bash -c`. The tool keeps the name `bash`; hooks run through
  `cmd`. A test with a command writes it for both shells (`tools::shell::testing`).
- **Windows' sandbox holds paths, and Glut closes the three things it does not** (glut-notes/plans/windows-probe): a
  folder on the way to a held name is kept open without the right to delete (`Dir::hold_in_place`), every other name of
  a held file is held (`held::names_of`), a link to another machine goes to the quarantine (`scan::names_a_machine`).
  DPAPI opens inside the box: a program's key file counts as a secret (`sandbox/app_keys.rs`). A program started in it
  finds a `TEMP` and `LOCALAPPDATA` of Windows' own: the helper gives the run's back (`windows.rs` `NAMED_ANEW`). No
  sandbox on Windows 10 and Windows Server: every command no rule allows is asked there.
- **Git on Windows takes a junction for a folder** (security audit 2026-12-26, `crates/glut/src/junctions.rs`): anybody
  makes one, a sandboxed command too, and git records, writes and deletes what lies behind it. Glut's own git runs
  outside the sandbox: a new call of it over a folder a command writes looks for them first (`below`, `on_the_way`) and
  leaves out what they lead to, or takes the junction away before git writes there (`remove`: it alone, never what it
  leads to).
- **The Windows sandbox is the system's own, and Glut stands on both sides of it** (`crates/glut/src/sandbox/windows/`):
  Windows 11 alone has it (`environment::ready`), Windows Server and 10 have none — a test that is meant to meet it calls
  `sandboxed()`, and on GitHub's `windows-11-arm` its absence is a failure (`GLUT_EXPECT_SANDBOX`). The format of what
  the system is told is written by hand (`spec.rs`, from Microsoft's mxc 1.3.0): a right is only ever left out of it. The
  *starter* outside holds what is held (`Policy::stays`: rules go by path, as Seatbelt's), hands the command this
  program's variables by hand (else Windows gives it the owner's usual ones) and lets it run only once its job has it;
  the *helper* inside is the only way to the proxy. An exit code is 32 bits wide there: hand it on whole. Paths of
  another machine are never opened (`paths::Real`, `is_remote`): the system would sign the owner in there.
- **PowerShell is read by a reader of its own** (`permissions/powershell.rs`): what it does not surely know is
  `UNREADABLE` and is asked in Auto too. A new cmdlet or parameter goes into `cmdlets.rs` with a sample that PowerShell's
  own parser has answered (`powershell/fixtures/`).
- **What a later session opens, a command may have changed** (security audit 2026-12-26): a place commands write is taken
  as written, never through a link a user made (`sandbox/places.rs` `opened`; `left_out` tells the owner; on Linux
  looked at again before every mount, `bwrap.rs` `place`). A folder kept from before (a session's, a plan's, a
  journal's; `session::build` asks for every session) is opened only through `folders::still`/`check_kept`: no link has
  come on its way — what the owner names just now is resolved first. What Glut starts by its
  name for itself goes through `programs.rs` (`own`, `find`, `opener`) or a full path — never `Command::new("git")`: a
  project's `.venv/bin` may lie first on the `PATH`, or be a link to a cache. Both where a link lies and where it leads
  are judged (`Written::leads_there`); a new place commands write is told to it (`programs::commands_write`). The
  owner's profile runs outside the sandbox with such folders held out of its `PATH` and put back for the commands, and an
  MCP server found in one does not start.
- **Git looks into every repository an index names** (security audit 2026-12-25): where an entry of mode 160000 has a
  `.git` beside it, `status`, `diff`, `describe --dirty` and the second `add --all` start `git status` in it, which runs
  the filters its `config` names — and a command may have put both there. So Glut's own git never does: every `status`
  and `diff` over a folder takes `worktree.rs` `NOT_INSIDE`, an `add` over a copy goes through `add_all`, one of the
  snapshots after `snapshot.rs` `forget_repositories`. `-c diff.ignoreSubmodules` does not reach `add`. A new call of
  git over a folder needs one of these, and a case in `no_call_of_gluts_looks_into_a_repository_the_index_names`. Where
  a search gave up (`Found::complete`), what each index in the folders names is looked at all the same: a new one is
  moved away where the search before the command was whole (`scan::named_in`), else — and from then on for as long as
  Glut runs (`scan::PAST`) — only taken out of the index (`Watch::settle_named`): it may be the owner's, whom nobody saw
  add it.
- **What a copy hides** (`Confinement`): its commands and language servers neither read nor write there, the owner's
  hooks (`for_hooks`) read all but the secrets and git's folders — a guard script of theirs may lie there, and one that
  cannot start lets every call pass. On Linux nothing is mounted below a cover (`bwrap::cover_once`), or no command
  starts at all; what the sandbox says then is shown (`shell.rs` `SANDBOX_SAYS`).
- **`glut run --container` takes a container for the fence** (`sandbox/container.rs` `check`, `Gate::set_in_container`):
  a flag of `glut run` alone, never a setting, a surface's switch or a guess of Glut's; `check` comes before anything
  else and refuses the machine itself, Toolbx/Distrobox and a reachable engine. Only commands and file changes run
  unasked by it, and it picks no mode (`auto` would let MCP and the web through) — never widen either.
- **A command reads no other program's environment** (`Policy::profile`, macOS): three rules only together close it
  (`process-info-pidinfo` denied but for the same sandbox, `kern.procargs` denied) — without the exception programs abort
  asking about themselves. A place that holds a sign-in goes into `HOME_SECRETS`, unless a usual build ends where it
  cannot read it (bundler's, composer's, yarn's settings: said in `docs/security.md`).
- **Glut ends what refusals keep repeating, and compacts itself** (Glut robust): `refusals.rs` counts per tool and
  target *once per call* (the network proxy judges every connection) — keep that when feeding it from a new place;
  `FinishReason::Refused` must still answer every call of the last reply. A compaction keeps the system prompt, the
  latest user message and whole steps (a call never parted from its result); what it replaces goes into the result
  store, never away. Its limits and window are Glut's own (`~/.glut/settings.json` `refusals`, `compact`,
  `contextWindow`); Axiomata only passes its catalog's window below them.
- **Glut keeps a task list its model leaves behind** (`run.rs` `follow_the_list`, `planning.rs` `standing_question`,
  `as_it_stands`): beside the run it asks the same conversation how the list stands — neither the question nor the
  answer ever enters the conversation, and the run waits for neither. The question names no item as under way: told so,
  a model only says it again. The answer never closes the last open item (the question at a run's end hangs on it) and
  is dropped where the model wrote its list since (`todo_step`).
- **Glut never cuts a tool result** (Glut lean): the toolbox hands back the whole text, the loop bounds it once as it
  enters the conversation (`results::bounded`: head + tail, the whole in the run's `ResultStore`) — never cap inside a
  tool. A compact-output filter (`tools/output.rs`) rewrites only the *output* of a simple command, keeps Glut's own
  `[…]` notes and the `error: ` prefix, and puts the raw output in the store; a new filter needs a real output as a
  test fixture (`tools/output/fixtures/`, anonymised) and must leave the model's own format flags alone. A chain
  (`a && b; c`) runs with a random mark printed before each part (`output::marked`/`unmark` in `shell.rs`) — the only
  place Glut touches a command: the gate, the hooks and the events see the command and the output as written, never
  the marks; keep it that way when changing either side.
- **Hooks veto, they never permit** (HS7): the `hooks` of
  `~/.glut/settings.json` (Claude's shape) may only *block* a call or the answer — `allow`/`ask` parse and
  are no-ops (the gate stays the only decider), a crash/timeout/odd exit is a fail-open `Event::Hook` note,
  and only the owner's file counts: a project's `.glut/` hooks are parsed (`project_hooks_skipped`) and
  printed/folded into `stderr` as a note, never executed.
- **Subagents: offering `task` and judging `task` are two layers** (HS8): the
  tool is *offered* when the run configures it (`RunConfig.subagents`, default on; in the core set only
  when the skill's `allowed_tools` names `task` — one reading of the frontmatter feeds both the gate and
  the tool list), but whether a call *runs* is the gate's word like any change (`Access::Other` under
  `task`, rules then mode; headless an unanswered ask refuses it). A declaration alone never allows, the
  subagent gets the parent's toolbox minus `task` (one level only), and its events arrive wrapped as
  `Event::Sub { depth, event }` — sinks must recurse (`Notes`, `Readable`) or they drop them.
- **A subagent beside the turn only reads, or writes in a copy of its own** (#135, `background.rs` `apart`, `hold`,
  `refusal`, `withholds`): two would else write in one folder at once, and no snapshot tells their changes apart. That
  it runs beside the turn (`apart`) and what holds it (`hold`: `Reads` or `Copy`) are two things; ask for the one meant.
  One that only reads is held four times, keep all: the tools that change files are not offered (`Toolbox::offers`), the
  gate refuses them before any rule (`weigh`), a toolbox without a gate too (`call_reporting`, `rename`), and its
  commands run under `Policy::reading` (`Sandboxing::On { reads }`), never outside the sandbox nor as a direct program.
  What a build fills is `sandbox/built.rs`, never where a held name leads. Where commands run in no sandbox
  (`Toolbox::sandboxes_commands`) none works beside the turn, and one with `edits` runs within it. Its loss check sees
  the last snapshot, sets nothing aside, and asks nothing about a file its sandbox keeps from it
  (`Tool::keeps_from_readers`). An MCP server is a program outside the sandbox, so none is called there whatever it says
  of itself (`readOnlyHint`), and an agent whose file names one runs within the turn. It sees and stops its own
  background jobs alone (`Job::is_ours`). Left as they are: the owner's hooks, a language server's own files, and a
  host's own tool judged as `Access::Other`.
- **A subagent's copy gives it no right its session has not** (#135, `crates/glut-app/src/beside/copies.rs`, the copy
  itself a helper's: `own_copy.rs`): only where `SubagentHost::copies` says so — a session that may lead, in a git
  repository Glut copies, its commands in the sandbox, no loop —, else one with `edits` runs within the turn; the folder
  is looked at once per conversation, since `task`'s description hangs on it and the provider's cache with that. Its
  gate is the session's own (`Gate::for_copy`: mode, rules, "always", role and the row of questions shared, never
  copied), its toolbox is built for the copy alone: no server, plugin, Keychain, folder beside, memory or screen's tool,
  and `Hold::Copy` refuses the sandbox's escape and direct programs. The session's repository is hidden from its
  commands for reads and writes (`Toolbox::hide`), from what else runs there by `deny_read`. What an open question shows
  is read in the copy (`ask::folder`), never by the same path in the session's folder; the paths it writes are none of
  the session's (`Step::Did`'s `in_copy`). Its work comes over by `take_work` alone, as `subagent-<number>` (a name no
  helper may have), once: then the copy goes. What is not taken is named wherever the conversation could go
  (`Beside::named`) — a new way to drop a conversation goes through `close` or `rewound`. File names it chose reach the
  model through `plain` (cleaned, cut, unforged). A copy is held by a lock (`worktree::hold`); one nobody holds was left
  by a Glut that ended at once, and `glut clean` removes it after a week — a helper's has no such file and is never
  removed so.
- **A turn on what subagents brought is no word of the owner's** (#135, `crates/glut-app/src/beside.rs`,
  `TurnInput::Returned`): only a surface whose `Host::beside` says so has a `Beside` per conversation, and it begins
  that turn where `Beside::due_at` says when and nothing goes before it (`App::beside_due`, the window's
  `Live::answers_due`: a question, a queue, a loop, a spent budget, a dialog over the page) — after a turn that went
  wrong not until the owner speaks or another is back, or a failing provider is asked for ever. `Beside::close` ends
  them; dropping it does not. A question outlives the turn where its reply is still awaited: it may be a subagent's. A
  request (#142) stays open until the subagents of whoever answers it are done (`team::Agent::goes_on`), and the owner's
  next word there is no answer to it (`Mail::answered`). In an editor (`acp/mod.rs` `with_what_comes_back`, `v1 only`)
  no turn begins outside a prompt, so the prompt stays open until they are back; none works on past `GOES_ON` once it
  was answered. A background job that ended by itself comes the same way (`Background::ended_jobs`, `JOB_ENDED`): told
  once, by its id and its end alone — what it wrote the model reads with `bash_output`, never put into a line of
  Glut's, nor what the sandbox says of it: both hold names the command chose —, only in the conversation that started
  it (`jobs_after`), at most `MOST_BY_JOBS` turns in a row, and none in an arena or for a loop's. Never two books: a
  surface counts what they use from their `Event::Usage`, at the prices `paid::SubPrices` tells. A subagent is known by its number, never its call's id, which a provider gives again; what
  `Report::Beside` tells of a closed conversation (`Beside::talk`) is dropped. Whatever takes the conversation from
  under them asks first (`App::asks_to_stop_beside`; the window's `Goes` and its dialogs name them). In the library
  every limit in time goes through `background::{time_is_up,is_time_up,time_left}`: a subagent's stands still while a
  card of its own waits.
- **A provider's key is bound to its host and never comes from `GLUT_API_KEY`** (`crates/glut/src/providers/`): providers live in `~/.glut/providers.json` (a file of their own — Glut rewrites it,
  never the owner's `settings.json`), keys in the Keychain or `~/.glut/credentials.json` (0600 from the first byte,
  `write_replacing`) under the account `<id>@<host>`, so a root changed in the file finds no key instead of sending
  the old one elsewhere. `GLUT_API_KEY` belongs to a one-off `--base-url` (and to hosts like Axiomata) only. On macOS
  the file store is read only by a build with the feature `dev-keys` (T87, `secrets::FILE_ALLOWED`;
  `scripts/install-dev.sh` sets it, `glut providers store file|keychain` moves the keys): a build for others keeps the Keychain alone. Every
  provider key variable — the catalog's and the owner's `keyEnv` — is kept out of MCP headers' `${…}`
  (`mcp::client::header_value`); a new catalog entry gets a variable of its own (a coding plan's key is not its
  pay-as-you-go key). `ModelEndpoint.versioned`: a provider's root already holds its version.
- **A subscription's tokens live in the secret store and renew under a lock** (PV4, `crates/glut/src/subscription/`):
  a sign-in (ChatGPT's plan) keeps a `Record` under `<id>@<host>` like a key; a run's model asks a `Credential` for
  the bearer at every call — never put it in `ModelEndpoint::api_key` beyond fetching a model list. Its refresh
  token rotates: renew only under `Lock::take` after reading the store again, or two windows sign each other out.
  The ID token is verified in full (`chatgpt::verify`); Glut never borrows another tool's client or tokens, and never
  drives another harness for a subscription (owner, PV4 Q3). OpenRouter's sign-in (PV4b) hands out a plain key:
  keep it through `providers::keep_signed_key`, which refuses an entry whose root left OpenRouter's host. A loop or a
  plan's run on a plan (`catalog::Plan`) counts tokens, since its use has no price.
- **Secrets are masked where a result enters the conversation, and go back only into a file that holds them**
  (T58, `crates/glut/src/masks.rs`): `perform_after` masks before the result event, the hooks, the store and the
  model — a new path of tool text into the conversation must go through it too. `Loop::unmasked` puts a placeholder's
  value back only into `write_file`/`edit_file`'s text fields (`masks::WRITTEN_FIELDS`, never a path), for a file
  inside the folder that already holds it. It guards against a key shown by accident (`cat`, logs, `env`), not
  against a model set on it: a transformed value (`base64`, `rev`) passes — the sandbox's read-deny list and the
  network gate stay the barriers.
- **Only Glut speaks as `[glut]`** (T89, `planning::unforged`): the model follows those lines, so every `[glut]`
  in text Glut did not write — a tool's result, a project's guide, a skill, a hook's words, an MCP description, the
  compaction summary, a message from another pane or window, a task item — is quoted `[quoted glut]` wherever it
  stands, reversibly (one `quoted ` more per mark), once on each way; Glut's own notes are added after. A new path
  of such text to the model goes through it too; a write takes the quote off again (`planning::written_marks`,
  beside the masks). The owner's own words stay.
- **A second model may only say a reader reads** (T52, `crates/glut/src/classifier.rs`, `permissions::Judge`): the
  gate asks it only about a sandboxed command a fixed filter lets through (`kinds::judgeable`: listed readers a loop
  kept off the list, `$` only the loop's own variable, nothing written, nested or protected, no Read rule) and only where
  the mode alone would ask — never past a rule, a heavy kind, the Keychain or plan mode. Widen that filter only with
  an audit: the judge sees text the model wrote and can be talked round.
- **An editor shows Glut's questions, it never decides them** (T64, `crates/glut-tui/src/acp/`, `glut acp`): the Agent
  Client Protocol's permission answer is only Glut's ask answered elsewhere — anything but allow refuses, and "always"
  is the narrowest scope; Glut never writes through the editor's `fs/*` nor runs its `terminal/*` (they would run past
  the sandbox, the gate and the snapshots), nor uses the MCP servers it names. It reads an open tab through
  `fs/read_text_file` (`glut::editor`) only for a path `Root::resolve` itself takes, with no link on any level, after
  the gate and the guard — never widen that: the containment check lives in `axiomata-files`, and the editor opens any
  path it is handed. A file whose tab holds unsaved changes is not changed. A new kind of update must not carry anything
  the transcript would not show. Its pickers (`acp/options.rs`) take only values they offered; its slash commands
  (`acp/commands.rs`) run only from a lone text block of the editor's prompt — never from an attachment, a tool result
  or the model — and share their logic with the TUI through `glut-app`'s `said.rs`: change a command there, not twice.
  Glut speaks each editor's protocol version whole (v1 or, once built, v2), never a mix; what v1 alone has is marked `v1
  only`.
- **An editor plugin tells, Glut decides** (T64c, `crates/glut-app/src/ide.rs`, `ide/link.rs`,
  `docs/editor-protocol.md`, `glut.nvim`): both surfaces ask an editor through `ide::Link` alone — the window links
  whichever session is looked at, never an arena's —; the plugin listens on loopback behind a token in `~/.glut/ide/<port>.json`; Glut sends the token only
  after `lsof` shows the file's own process listening, and never through a proxy. What the editor says goes into the
  owner's message only for a file in the run's folders no read rule or read-deny path holds back (judged on the real
  path), masked, quoted (T89) and framed as data — and never into a `/loop` round. A diff in the editor answers only
  the one question it was opened for (one exact call, never sooner than 400 ms), read through the folder's guard;
  an answer about a file the editor did not echo is no answer. Keep every new editor path behind these checks.
  The owner's own text from a diff's right side (T91) is written only for the one question it answered, with an
  allowing answer, as the gate's `owners_answer` keyed by that call's exact arguments — taken once by the toolbox,
  as an edit of the whole file the diff showed (so a file changed meanwhile is not overwritten) and only through a
  tool the run offers; the model's note about it is masked and quoted. The gate's `asked_arguments` (a call's whole
  arguments, for the screen), `asked_reason` (why it asks, in its own words, for the card) and `asked_rename` (set
  only by `judge_all_showing`, never from a model's call) live while their question is open and never reach an
  event, a journal or the model.
- **The TUI never lets a key answer a question it did not show** (`crates/glut-tui/src/app.rs` `on_ask_key`): plain keys
  only, no repeat, nothing in the first 400 ms, and a key that comes early, is held or says nothing to the card starts
  them anew — whoever types on without looking answers nothing (every other timed card too); a turn that ends drops its
  open card; an ask shows the head and the tail of a long target. The window's cards keep the same rules
  (`crates/glut-gui/src/window/asks.rs` `on_key`, `clicked`; both judge by `glut_app::ask`): a click counts only where
  its press began on the settled card in a window already in front, no key answers while another page hides the card, a
  yes only once the end of the card *and* of what it asks about (a change, a plan, a whole command — in Details beside
  it, or on the card where the window has no room for them) was seen — also for a server's form and page (T67), a model
  to pick and a project to trust; the terminal's plan too (`plan.rs` `Dialog::read`). A plan the owner is asked about
  stands as the model wrote it (`glut_app::source::rows`, every character, what draws as nothing named), never rendered:
  a renderer leaves out link definitions and addresses, and they would be carried out unseen. A letter, ⏎ or space on a
  key of a card counts from its press on the settled card, as a click does; ⇥ starts the time anew for an answer, not
  for a field. A link in the model's words opens only after its whole address was shown (`Question::Link`), and only
  `http`/`https`. What the window's interceptor takes (`window/keys.rs`) still reaches GPUI's first listener:
  `GlutWindow::taken` stops it. Model and tool text goes through `text::wrap`/`clean` (`glut-app`; control characters as
  spaces, bidi and zero-width characters out) before it reaches the terminal.
- **Anthropic's thinking blocks are signed** (PV3, `crates/glut/src/anthropic.rs`): they travel in
  `Message::reasoning_details` exactly as the API sent them and go back unchanged — a block edited, cut or merged is
  refused. The newest models also bind a block to the history it was made in; Glut's compaction changes that history,
  so every adaptive-thinking request sends `prefix_mismatch_behavior: "drop_block"` (beta
  `thinking-binding-controls-2026-08-01`). Never send `budget_tokens` or `thinking: disabled` to them, nor
  `temperature`.
- **A gateway's model is routed before its client is made** (PV3b, OpenCode Zen/Go, `Protocol::Gateway`): one root,
  each model on the part that speaks its API, told by the model list (models.dev). Every `Model::new` from a resolved
  provider goes through `providers::route` with the list — `Model::new` refuses `Gateway`. Anthropic's betas and
  fallbacks are only sent to Anthropic itself, never through the gateway.
- **A full path into the working folder is made relative once, before anything judges it** (`crates/glut/src/inside.rs`):
  as the call leaves the model's reply, a resumed run's journal or a script — so the screen, the hooks, the gate, the
  masks and the snapshots all see the relative one, and the conversation alone keeps what the model wrote. By the path's
  parts, never one with `..`. A new tool with a path field gets its line in `field`.
- **Folders beside the working one are the owner's word alone** (T60c, `crates/glut/src/folders.rs`): only
  `glut run --folder`, `/folder add` and an editor's workspace folders the owner said yes to in its dialog (T64b) add
  one, after `folders::check` — never a model, a skill or a project. One `Folders` per toolbox is shared by the file tools, the gate, the shell's sandbox and the snapshots: a new place that
  resolves a run's file path must ask it too (`Folders::place`/`full_path`), or it treats such a path as outside.
- **A question to the owner in the window is one of `Question`'s** (`crates/glut-gui/src/window/commands.rs`, asked
  through `ask_owner`, taken in `window/keys.rs` `take_dialog`): none opens by itself between the owner and what they
  write, and a yes that covers everything a dialog shows is there only once its end was in sight (`yes_once_read`,
  `end_mark`). A change on a card stands in its measured height (`card.rs` `Fit`): what it leaves out is said there, and
  its size stands beside the target. What another thread worked out comes in through `came`/`when_there` only.
- **A loop repeats the owner's words, never more** (T60a, `crates/glut-app/src/looping.rs`): a round sends the task
  `/loop` was given, a command only of `looping::COMMANDS`; its agent takes the pane's mode, granted rules and folders,
  and its asks wait for the owner like any. `end_loop` is a screen tool like `tell`: offered by `RunConfig::loop_tool`
  at depth 0 only, never from a script.
- **A plan runs with its own rights alone, and only the owner makes one** (T60b, `crates/glut-app/src/schedule.rs`,
  `scheduled.rs`): a plan's run is the owner's session with nobody there — the plan's mode and rules, the folder
  never trusted, `~/.glut/mcp.json` alone, every ask refused (`Unattended`), its budget and time limit always. Plans
  come only from `glut schedule add` and `/schedule add` (the owner's words; a loop's task never), and the sandbox
  keeps `~/.glut` out of a command's writes and refuses to start `launchctl` — keep both. What launchd starts (the
  program, every `PATH` folder) never lies where a plan's commands write, or a run would leave the next one a
  program outside the sandbox. A plan's name is a file's and a launchd label's part: `check_name` before it reaches
  a path. launchd starts the program the plan was made with: the window answers `run_asked` and `serve_helper` first in
  its `main` too. A plan is kept through `Plan::over` (what another window wrote meanwhile is not written over), widened
  after a refusal only by the dialog that shows every rule whole, and a run is stopped by its process only while its
  lock is held. On Linux (T94) a plan is a systemd timer and service of the user (`schedule::Systemd`, behind the same
  `Agents` as launchd — pick it through `schedule::system()`, never by name): every value written into a unit goes
  through `unit_value`/`exec_quoted` (no line break, `%%`, `$$`), and the sandbox covers `systemctl`, `systemd-run`,
  `crontab` and `at` as macOS refuses `launchctl`. On Windows (`schedule/tasks.rs`) a plan is a task that starts `glut
  schedule begin`, which hands on no variable but the plan's `PATH`; every value goes through `xml` and `ascii`, and a
  run is told to end by an event of the owner's (`processes::ask_to_end`). `/sandbox required on` (`sandbox::choices`,
  a broken file or an unknown home counting as on) refuses every shell command and hook where there is no sandbox, the
  escape too — not a declared direct program nor the owner's MCP servers, which never ran in it.
- **`lsp` asks the safe language servers, and a rename is one change** (T62, `crates/glut/src/lsp.rs`,
  `diagnostics.rs` `LanguageServers`): the same `SAFE_PROGRAMS` as an edit's errors, in the sandbox, started only
  where the gate allows the command line (`Diagnostics::allow`; nothing else starts one) — a new server needs its own
  audit (it must never run the project's code). Each only reads the project (`Policy::reading`, no build folder
  either): the program may be the project's own (`.venv/bin`), and no watch stands over one that runs for a whole
  session. Every path is judged where it really leads (`lsp::inside`, links followed), every question as a read of its
  file first; what an answer names outside the folder, or in a file the rules hold back, shows by path alone, and a
  hover only where its definition may be read. A rename goes through `Gate::judge_all` (every file weighed as an edit,
  one ask, all or none) and `files::open_for_change`, never a write of its own, and only where every replaced piece is
  the old name; one that would create, move or delete a file, or reach one through a link, is not done.
- **A server's question is the owner's alone** (T67, `crates/glut/src/mcp/elicit.rs`, `client.rs` `Asks`,
  `glut-tui/src/form.rs`): an `elicitation/create` goes through the call's `Gate::fill` to the asker — never to the
  model, declined where nobody is there; a form whose field reads like a secret is declined unshown. A server's own
  request is never an answer, whatever its id; keep the `method` check first on every transport path.
- **An MCP server counts as the owner last said** (`crates/glut/src/mcp/mod.rs` `Joined::word`, `glut_app::mcp`): both
  surfaces change servers through `mcp::change` with the `Reach` of every open session, so one switched off does not
  come back by a reconnect under way; a yes to a project's server holds for exactly the entry that was shown, and what a
  header or option hides goes back only into an entry for the same host or program. A pasted `claude mcp add` line
  (`mcp::line::copied`) is read, never run: one with a sign only a shell acts on is refused.
- **A plugin is a WebAssembly component that reaches Glut only through its gate** (`crates/glut/src/plugins.rs`,
  `wit/glut.wit`, glut-notes/plans/glut-plugins.md): the shared host `axiomata-plugin` runs it fresh per call with no
  file, network or variable of its own; Glut adds tools for the model (right `tool`) and calls into Glut (`command`,
  `files`, each needing the right named like its interface, checked again at every call). A call into Glut reaches
  only the session whose tool call runs the plugin (`plugins::CALL`, set by `call_tool` and emptied by `tools`), is
  bounded per tool call (`MAX_CALLS_INTO_GLUT`, `MAX_TIME_IN_GLUT`, sizes in and out — refused whole, never cut) and
  runs off the plugin's clock. Everything a plugin says — descriptions, every string and key of a schema, results —
  is its own words: cleaned, quoted (T89) after parsing, masked like any tool's result. Only the owner installs;
  `~/.glut/plugins` holds machine code Glut loads into its own process, so no command writes it
  (`sandbox::GLUT_STATE`). A plugin's tool is `Access::Plugin`, allowed in every mode (plan too) unless a rule
  `plugin__<id>[__<tool>]` denies or asks; a plan's run gets the owner's plugins too (P1: every mode) — safe only while
  everything it does goes through Glut's own judgement: never give a plugin a way to act that a `plugins::Host` call
  does not judge. The toolbox gets the owner's plugins only through `setup::add_plugins` (`plugins::owners`, one
  engine per process, opened only where `~/.glut/plugins` exists), never in an arena (the contained gate refuses them
  too) or a helper's copy (`Launch::plugins`). A plugin's log and what was left out go to `plugins::log`, never to
  the terminal the UI owns. Its calls into Glut go back to the run (`plugins::serving`, `run.rs` `run_plugin`) and
  run there one by one as the model's `bash`/`read_file`/`list_dir` through `perform` — hooks (`"plugin"` in their
  payload), gate, events under `<call>.<n>`, refusals, snapshots, masks — inside `permissions::as_plugin`: the card
  names the plugin (`AskRequest::plugin`; a connection the proxy asks about meanwhile through `Gate::running_plugin`)
  and its "always" is kept for that plugin alone (`plugins::keep_allowed`, `<id>/glut-allowed.json`, read from disk
  at each of its calls, matched only inside `as_plugin` — a connection the proxy judges while a plugin runs is named
  after it but neither keeps nor weighs one, it may be the model's) — never put into the session's rules, where it
  would hold for the model's calls too. Its scope is never wider than `prog sub *` and never for a heavy command
  (`plugin_scopes`: the words may be the model's); it holds only in a session the owner sits at
  (`setup::weigh_plugin_allowances`, never `glut run` or a plan: without it the card offers no scope), and they are
  bound to the code they were given for (the manifest's SHA-256 in the file: other code, however it came, finds none;
  `clear_allowed` after an update only tidies) —, no second model judges its command, the shell starts it in the
  run's folder with the time limit the plugin asked for (clamped as the model's `timeout_secs`, and to what the call's
  time in Glut has left) and carries no `cd` over, a read gets the whole text and a listing bare names; its rights are
  read again from the owner's state before each call into Glut. Never answer a plugin's call
  anywhere else; outside a serving run (a library's own toolbox call) every one is refused, and a call whose future
  is dropped is ended (`EndsWith`). Only the owner manages them: `glut plugin` (`cli/plugin.rs`) refuses every change
  under `GLUT_SANDBOXED` (the sandbox's write-deny on `~/.glut` is the barrier, the variable a second word; `wit`
  only writes the interface's fixed text into the folder named, through no link inside it, and runs there too), shows every
  reason an update asks for more before the owner's yes (one from a folder always waits for it: a project's command
  may have written it) — typed on a terminal or `--yes`, never piped input — and runs
  on a thread of its own (the shared host's client blocks). The TUI looks for updates once a day beside Glut's own
  (`version::plugins_auto`, the same `/update` word) on an engine and a thread of its own, the manifest alone until one
  is newer; one from a folder never updates itself (anything may write there). `glut clean` counts `plugins` and never
  removes one. A right of Glut's (`tool`, `command`, `files`, `draw`) is read again from disk at every tool call
  (`Call.granted`), so one another Glut took back holds from the next call; a grant and `storage` count from the next
  start. The Plugins tab (`crates/glut-tui/src/plugin_tab.rs`, ⌃X P, `/plugins`) manages them through the same
  functions as `glut plugin` (`cli::plugin`), on plugins of its own (never `plugins::owners`, which opens them anew
  after a change for the next session alone: a running session's plugin never changes) and on threads of its own; a plugin's page runs with no session (`plugins::page`/`handle`:
  it reaches nothing through Glut) and is drawn only through `text::clean`/`cut` (`glut-app`) — keep both.
- **A plugin's drawing is a stranger's file** (right `draw`, `crates/glut/src/plugins/drawing.rs`,
  `crates/glut-gui/src/diagram.rs`, `diagram/{painter,bounds,svg}.rs`): the plugin gets a code block's text and the
  window's colours, always with `Session::nobody()`, and its right is read again before each drawing. usvg and resvg
  were not made for a file that means harm (security audit 2026-12-27: a few hundred bytes hang them, fill the memory
  or abort the process, and no reckoning beforehand finds every way), so never call them in the window's process: the
  painter — this program once more, `diagram::serve_painter` right after `serve_helper` in `main` — reads and paints,
  within its time, its memory (`Bounded`, the program's allocator, a bound for the painter alone) and its stack, and
  shut in before the first drawing (`glut::sandbox::alone`: Seatbelt or a seccomp filter for the process itself; a
  library that needs another call there gets it by name, never a wider rule). What it answers is measured as a
  stranger's (`painted`), the window has a clock of its own (`stand_by`), and the program is started only where
  `programs::is_out_of_reach` says so. Only the elements in `DRAWN` are painted: no picture, no entity, no file or
  address. The model is told of the languages only in the window and only while a plugin draws them
  (`say_what_is_drawn`).
- **A suggested answer is never the owner's word** (`crates/glut-app/src/suggest.rs`, `/suggest`): it stands as a hint in
  the empty field and gets into it by `⇥` alone; no key sends it from there. It is asked for only after a turn that ended
  with a question to the owner, never for a card (a question of the gate, a plan, a form), and only one plain line is
  shown (`read`): nothing Glut would run once sent, nothing in Glut's name. It goes as the next turn begins.
- **What an answer cost is written down in one place** (`crates/glut/src/spending.rs`, `Model::set_books`): the
  `Model` itself counts each reply and each warm-up into `~/.glut/spending/<month>.jsonl`, whoever asked for it — never
  a surface, or a call is counted twice or not at all. A new place that builds a `Model` for the owner's runs gives it
  its `Books` (a plan's without prices); a host's fixed engine keeps its own. The books only tell and warn
  (`glut_app::spending`): nothing a run may do hangs on them.
- **Glut windows talk through Glut alone** (T83, `crates/glut-app/src/sessions.rs`): a socket per window under
  `~/.glut/sessions.d/`, the owner's user only; a sandboxed command must never reach it (`(deny network*)` — keep any
  new network allowance off Unix sockets). A message brings no rights: a model's waits for the owner unless it comes
  from the receiving pane's mode, and every one is wrapped (`tell::wrapped_session`) as no word of this window's owner.
- **Glut keeps the books of requests, never a model** (#142, `crates/glut-app/src/{requests,mail,roles,team,who}.rs`;
  the window's side in `glut-gui/src/window/{team,send}.rs`):
  `tell` with `answer` marks the message `request="<token>"` in the wrapping's opening tag (only Glut writes it; `<` in
  the text is escaped); the turn that starts from it sets `App::answering`, and `Panes::on_report` takes that token
  *before* the app handles `Done` (which may start the next request) and sends `outcome.answer` back — only the token's
  own pane (`Requests::take(token, pane)`). An answer may start a turn in the asker whatever its mode (the asker asked,
  as a subagent's result returns; the turn runs on the asker's rights), outside `MOST_CHAIN` and whatever the asker was
  granted since (each request is answered once; the requests count) — keep the request itself under the "no wider" rule
  of `tell`. Between windows a request travels by a random `nonce`, never the asker's count; an `answers` letter is
  taken only for an open nonce. Every way a request can end unanswered (Esc, `/clear`, a hook's refusal, an unfinished
  turn before it, a closed pane, a window whose process ended, an hour) must answer the asker through `Unanswered` — a
  new path that drops a request must too. `who`'s facts are Glut's; a model's `doing` line is bounded
  (`who::doing_line`) and shown as its words; an arena's member is `contain`ed (neither tool offered). Overlaps
  (`team::tell_overlaps`) reach the model only through `RunConfig::notes` (`Parts::glut_notes`), which the run takes as
  `[glut]` lines with the rest unforged — never through the owner's inbox; a card's `tree` and `changed` paths are
  compared, never shown to a model. Only `write_file`/`edit_file` count as a change of a file (a command's writes,
  `glut_file`, an `lsp` rename do not yet): the tree-and-branch hint covers those. A lead's helpers
  (`crates/glut-app/src/{helpers,team/helpers}.rs`, `ask_helpers`/`start_helper`/`take_work`) get the lead's mode,
  granted rules (`Launch::granted`, through `Gate::hand_on` — never `Gate::allow`, which would show them nowhere) and
  folders, narrower by their role — never more; only a pane the owner started leads (`tell::Link::may_lead`: no
  helper, no arena member), never in plan or ask mode, past `BACKGROUND_ASKED` only with the owner's word, and none past
  `MOST_CHAIN` (the answers are never held, so the chain ends a lead and its helpers starting each other). A helper's
  copy is an arena clone (`clone_for_arena` + `mirror`), its work taken only through `worktree::apply` — never a merge
  of the model's branch, never reading its git folder — on the base pinned when the copy was made, every file first
  judged by the gate as an `Edit` of the lead's folder (`take_preview`, then `judge_all`, a snapshot before), none
  outside that folder; the copy's commands never read the lead's repository (`Toolbox::hide`, the read-deny of a
  confinement without the rest). A lead that plays a role has helpers playing it as the lead knows it, and one that cannot be narrowed so does
  not start; a loop's pane leads none. No session begins from a copy (a helper's, an arena's).
- **Glut looks for a newer Glut, it never updates itself** (#158/#159, `crates/glut-app/src/version.rs`, `news.rs`):
  only `glut` on its own, the window among them (`version::on_its_own`, never a host embedding it), at most once a day
  (the attempt kept before it is made) from `glut-ai.com/latest.txt` — only an `x.y.z` from there reaches the screen —, never in a plan,
  a loop's round, `glut run`, `glut acp` or the arena, and not where the owner said no (`/update off`,
  `updateCheck`). The site's deploy writes `latest.txt` only for a release GitHub holds whole. Every release from
  0.1.1 on has its highlights in `news.rs` in all eight languages (a test reads the changelog).
- **A project is a git repository, a session is held by whoever has it open** (glut-gui S1/S13, `crates/glut-app/src/
  {projects,branch,marks,held,roster}.rs`): subfolders and worktrees belong to the repository's main folder, read from
  git's files alone, never by running git (`axiomata-projects`); a worktree's `.git` file counts only where the
  repository's own record points back at it (anyone can write that file). A folder without git is a project of its own.
  A session holds the project it was made in (`Session::project`) and is never asked again; whoever starts one in a copy
  gives it (`App::work_for`, a helper's) — an arena's stay the copy's, on no list. A session's file is written whole
  after every turn, so every surface that opens a kept one takes `held::Held` first, or one of two loses its turns. The
  owner's names and pins are in `~/.glut/session-marks.json`, never in the session's file, which an open window writes
  over; a pinned session is never cleaned, and none is while that file cannot be read.
- **A session's own worktree goes only when nothing of anybody's is in it** (`crates/glut-app/src/worktree.rs` `look`,
  `mark`, `remove`, `remove_unused`): looked at with `--untracked-files=all` right before, ignored files counted; only
  the branch Glut made (the file `glut-branch` names it) goes along; `glut clean` leaves a session alone whose worktree
  still stands. `take_over` merges its branch only after judging what the branch holds, never what lies in the worktree
  (a command commits through the index alone what no folder ever showed): `sandbox::keeps_out` and `MORE_NAMES` at any
  depth, links that lead out, a folder that becomes a repository with what lies there already, a file of the owner's
  git ignores and would overwrite — a new way into the owner's folder goes through `kept_out` and `overwritten` too.
- **Glut cleans its own `~/.glut`** (T82, `crates/glut-app/src/clean.rs`, `glut::clean`): once a day at the start, by
  the owner's terms in `~/.glut/clean.json` (written only by `glut clean keep` / `/clean keep`). A new kind of data
  Glut keeps there gets its line in the report (`clean::ITEMS`, `--json` is read by Axiomata — add, never rename) and
  a rule for when it goes; a dry run removes nothing; in the window sessions go only after a yes that names their
  number; what a session's JSON names is never a path to delete.
- **An arena's winner is checked as the bytes git applies** (T61, `crates/glut-app/src/worktree.rs` `arena_patch`,
  `arena/run.rs` `launch`/`hold`/`check`/`check_in`): both surfaces only keep the sessions (`Seat`) and confine, start
  and check them through that file; every git call over a model's worktree goes through `git_alone` (no global or system
  config, no attributes file — a model's `.gitattributes` then names no filter that exists); the patch is made once
  from a written tree id, listed by `git apply --numstat/--summary` and its own header lines, refused for any link or
  submodule mode (an edited link keeps its mode: the `index` line says it), a protected, tool or key name at any
  depth, any `….git` part or a git folder's shape, then applied from the same bytes on stdin — the yes is bound to the
  tree the owner was shown, and the owner's folder is in the snapshots first (`arena/run.rs` `keep_what_goes`). A member works in a full copy of its own (`worktree::clone_for_arena`: no hard links, no
  `origin`, no borrowed objects), never a worktree — a worktree's git folder is the owner's, which the sandbox lets a
  worktree's command write. Glut's own git over the copy (snapshot, diff, take, check copy) runs in a store of its own
  beside it (`<place>.store` in `~/.glut`: its index follows the copy's files, its objects borrow the owner's) and
  never reads the copy's git folder, where a model plants links and objects. It runs in `auto` only where
  `session::sandboxed`, with no MCP server, `tell` denied, the Keychain shut (never given per command either) and its
  toolbox contained (`Toolbox::contain`): its commands write the copy alone and read nothing of the owner's
  repository, their temporary files and caches in the copy's private home (`sandbox::Confinement`, resolved once —
  `Confined::intact` before every command, the home itself never moved —, `Policy::confined`, no localhost), its gate
  asks no one — what would be asked is refused —, reaches the package registries alone on the web's ports
  (`ARENA_HOSTS`), and runs a heavy command only where the confinement holds it (`kinds::reaches_out`: never `sudo`, a
  system program, a publish, GitHub or `git push`). Never let a heavy command through by its words alone: a link made
  earlier, an option or a moved `HEAD` hides where it lands. Its check (`/arena check`) runs through the member's own
  `bash` tool from the worktree's top — never the owner's `!!`, which runs outside the sandbox: what it builds is a
  model's code. The test bench's tasks live in `~/.glut/arena/tasks`, their start folders in
  `~/.glut/arena/starts` (no sandboxed command reads or writes `~/.glut`; never a temporary folder: the daily clean goes
  over them), and a
  task's check runs only in `worktree::check_copy`'s folder in `~/.glut/arena/checks` through a shell of its own
  (`arena::run::check_in`), confined and contained as the model was, never in the worktree a model left (its jobs may
  outlive its turn and Glut writes the copy outside the sandbox).
  A bench's `--background` builds its models through the same path (no shortcut past
  the confinement, the shut Keychain or the denied `tell`); `/arena judge` sends the diffs masked, then through
  `planning::unforged`, with no tool, and only after a take.
- **What a command *is* decides beside the rules** (TUI1e, `crates/glut/src/permissions/kinds.rs`): a command whose
  every part is a listed reader (`ls`, `grep`, `sed -n 1,9p`, `git status`, …) runs in every mode like `read_file`;
  what `auto` still asks about is the next point's. A new reader needs
  every option that writes or runs something refused (`find -exec`, `rg --pre`, `sort -o`, `git diff --output`). `xargs`
  (#169) runs only `XARGS_READERS` — programs no handed word can make write — behind options that only split its
  input, and only after parts that list names out of paths they show (`kinds::names_shown`: no file's contents, no
  typed words, no `<`), never where a Read rule exists — the names it opens pass no folder check and no rule. Never
  widen either list by a program with a writing option or one that prints what it read.
  "Always" is the owner's pick of a scope (`Answer::AllowWithin`: exact, `prog sub *`, `prog *`), never a widening
  Glut chooses; reading parts ride along without a rule, except under an `allowed-tools` narrowing.
- **`auto` asks only what leaves the machine or nobody brings back** (`permissions/{seen,loss}.rs`): the sandbox and the
  snapshots are the fence, the question is for what they do not hold. `seen` finds the commands a text runs (what it
  cannot read is searched for `kinds::heavy` words, as before) and `seen/values` puts in every value the text itself
  gives a variable — one it cannot tell stays opaque, never guessed; `loss::weigh` sorts each into `Asks` (a push, a
  publish, `sudo`, history rewritten for good), `Loses` and `Takes` (single files: `rm`, `cp`, a `>`) — asked only
  where `loss::first_loss` finds something that neither the step's snapshot nor a build brings back and that cannot be
  set aside; what a `Loses` cannot tell counts as lost — and `Never` (refused with what to do instead, since the
  sandbox stops it whatever the owner answers). What no snapshot holds is **set aside before it goes**
  (`snapshot/aside.rs`, `<store>/aside/<run>/<step>/`) and comes back with the undo: Glut copies and restores outside
  the sandbox in a folder the model writes, so every folder there is opened by `scan::open_without_links` and named
  from its descriptor — never by a path joined and opened. `.env` files and protected names are never copied, a
  repository never set aside but asked about. `Gate::cover` says what the snapshot holds: set by
  the run alone, before every changing step, `None` until that step's is taken. A new command that deletes or reaches
  out gets its line in `weigh` with a test in `auto_tests.rs` for both ways — never a list of paths a yes was given for
  once. An arena's model stays with the words alone (`contained_kind`): nobody is there to ask, and its confinement, not
  a snapshot, holds it. Without a sandbox none of this holds: every command no rule allows is asked.

## Folders, worktrees and probes

The owner's rules for every agent in the family's repositories (2026-12-19; the same stands in Claude Code's global
`~/.claude/CLAUDE.md`, the plan behind it is Axiomata-Foundation `docs/plans/projects.md`):

- **One folder per repository**, `~/Development/<Repo>`: work and build there, and run a session in the repository
  it works on — tools file sessions and memory by folder. Never keep a lasting clone or copy of a repository.
- **Sibling repositories** named by relative path (`../other`) are the real neighbours in `~/Development`, at their
  current state. A change that would break a neighbour's build is agreed with that repository's session first.
- **A worktree** only for work that must run beside another session's on the same repository: under
  `~/Worktrees/<project>/<name>/`, removed with its folder once its branch is merged. The worktrees an app makes for
  its card agents are the app's own and stay.
- **Probes and tests** only in the session's scratch or temp folder, with a throwaway home for every app they start
  (`GLUT_HOME`, `LOHE_HOME`, `AXIOMATA_HOME`, else `HOME`): never the owner's real `~/.glut`, `~/.lohe`,
  `~/.axiomata` …, never a test folder under `~` or `~/Worktrees`. A probe in a real home leaves projects and sessions
  in the owner's apps (289 of Glut's 341 sessions were such leftovers).
- **Each session cleans up after itself**: what it made and no longer needs, it removes; what is not its own, it asks
  about.
