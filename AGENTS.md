# AGENTS.md

Guidance for coding agents working in this repository — Claude Code reads it through `CLAUDE.md`. Short and
pointer-heavy: it is loaded on every turn. What stands behind the rules is in `docs/agents/`, read when it is needed.

## What this is

**Glut**, an agent harness: a lean tool-calling loop over a model's API (OpenAI-compatible, OpenAI Responses or
Anthropic's), with guarded file tools, an OS sandbox for every command (macOS Seatbelt, Linux bubblewrap plus seccomp,
Windows 11's own) and a network gate, refusal limits, compaction of its own, snapshots before every changing step, LSP
errors after an edit, code mode (QuickJS), MCP, plugins (WebAssembly), skills, hooks, subagents and journals that let a
lost run resume.

- `crates/glut` — the harness as a library, with its headless commands (`glut::cli`: `glut run` writes JSON lines on
  stdout; `resume`, `undo`, `gain`, `providers`, `models`, `mcp`, `plugin`, `sandbox`, `trust`, …).
- `crates/glut-tui` — the program `glut`: the terminal UI, and the headless commands as its subcommands.
- `crates/glut-app` — what every surface shares: a session's turns and questions (`session.rs`, `host.rs`), the store,
  the text commands (`said.rs`), messages between agents and windows, the catalog of words (`texts/`). Nothing of the
  terminal goes in here: what a screen draws stays in its own crate.
- `crates/glut-gui` — the program `glut-gui`, Glut's window on Schimmer (GPUI): the same sessions through `glut-app`,
  drawn instead of printed (in each release, not on crates.io). `live.rs` is one session, `window.rs` and `window/` what
  is shown of them, one file per page or part; its commands are named in `commands.rs` (`HERE`,
  `SAID_FOR_THE_TERMINAL`), its keys go through `window/keys.rs`, its pictures without a screen come from
  `window/sample.rs` (feature `shots`).
- `crates/glut-probe` — asks a terminal what it can do.
- `crates/xtask` — the website, the recordings and the deploy (`cargo run -p xtask -- site build|check|serve|deploy`).

Everything Glut keeps is in `~/.glut` and a project's `.glut`. Glut grew inside a larger project, Axiomata, which still
builds Glut as a library: keep public items stable, and say so in the changelog when one changes.

## Rules

- **Glut depends on nothing of Axiomata's** but `axiomata-files` (`../Axiomata-Foundation`, the guarded file service),
  `axiomata-plugin` (the plugin host the Axiomata apps share) and `axiomata-projects` (the repository a folder belongs
  to): no `axiomata-core`, no Tauri. The manifest names them by their GitHub repository; the local `.cargo/config.toml`
  (not checked in) patches `axiomata-files` to `../Axiomata-Foundation`, and Axiomata's root manifest does the same —
  one copy of their types in either tree. What Axiomata adds comes in as plain values or a trait the caller implements.
- **A new Glut setting starts here** — `~/.glut/settings.json` (the owner's only; a project's `.glut/` is read with
  care), a `glut run` flag or frontmatter; Axiomata's settings only pass a value on top.
- Runtime data: `~/.glut/` (settings, mcp.json, runs, snapshots, lean.jsonl).

## Commands

```sh
cargo build                      # every crate, the window too; `-p glut-tui` for the program glut alone
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                       # live tests are #[ignore]d (tests/live.rs: GLUT_LIVE_* variables)
cargo run --bin glut -- run --base-url https://openrouter.ai/api --model <id> "prompt"   # key in GLUT_API_KEY
cargo run --bin glut -- providers add openrouter --model <id>   # once: a provider, its key in the Keychain
cargo run --release --bin glut   # the TUI in the current folder, on the default provider
scripts/install-dev.sh           # glut for every terminal: ~/.cargo/bin, linked once into /usr/local/bin (asks, sudo)
scripts/build-app.sh --install   # the window as /Applications/Glut.app (macOS; quit a running one first)
```

## Before you change something

The rules below are one line each. What stands behind them — how it is built, which functions hold it, what an audit
found, what is left open on purpose — is in `docs/agents/`. **Read the file of an area before you change code in it**,
and write there what you learn; a line here only where a rule is new.

| You touch | Read first |
|---|---|
| `sandbox/`, `paths.rs`, `folder.rs`, `own.rs`, `programs.rs`, `junctions.rs`, how a command starts, any new call of git, Windows | [`sandbox.md`](docs/agents/sandbox.md) |
| `permissions/`, `classifier.rs`, `inside.rs`, `folders.rs`, `lsp.rs`, `snapshot/aside.rs`, hooks, what Auto asks | [`gate.md`](docs/agents/gate.md) |
| `run.rs`, `planning.rs`, `results.rs`, `tools/output`, `masks.rs`, `codemode.rs`, `suggest.rs`, compaction | [`conversation.md`](docs/agents/conversation.md) |
| `background.rs`, `beside`, `team`, `squad`, `sessions.rs`, `mail.rs`, `requests.rs`, `looping.rs`, `schedule`, `arena`, copies and worktrees | [`agents.md`](docs/agents/agents.md) |
| `providers/`, `subscription/`, `anthropic.rs`, `spending.rs` | [`providers.md`](docs/agents/providers.md) |
| `plugins`, `wit/`, `drawings/`, `diagram(s).rs`, `mcp/` | [`plugins.md`](docs/agents/plugins.md) |
| cards, keys, dialogs, `acp/`, `ide`, `version.rs`, `projects.rs`, `held.rs`, `clean.rs` | [`surfaces.md`](docs/agents/surfaces.md) |

## Rules that keep Glut safe

**The sandbox** ([details](docs/agents/sandbox.md))

- Every sandboxed start goes through `Policy::command`; never spawn `sandbox-exec` or `bwrap` yourself.
- Keep `scan::search` before and `scan::Watch::settle` after every command, on every system and around any new way a
  command runs.
- A new place a command may not read or change goes through `read_denied`, `write_denied` or the search, never through a
  path rule of its own.
- Compare a name with a protected one by `sandbox::folded` alone. Never widen the exemption for packages in
  `node_modules`.
- What the systems do differently has one place each (`paths.rs`, `folder.rs`, `own.rs`, `lock.rs`, `processes.rs`,
  `group.rs`, `wire.rs`, `ambient.rs`, `desktop.rs`, `win.rs`): never `canonicalize`, `File::lock`, a socket, a signal
  or `HOME` beside them.
- A path from a model, a project or git goes through `paths::is_elsewhere`/`named_in` before anything touches it: on
  Windows a mere look at `\\server\share` signs the owner in there.
- On Windows a right is only ever left out of what the system is told, never added (`sandbox/windows/spec.rs`).
- A folder kept from before is opened only through `folders::still`/`check_kept`, a place commands write only as
  written: a command may have put a link there.
- What Glut starts by its name goes through `programs.rs`, never `Command::new("git")`.
- Glut's own git never looks into a repository an index names (`NOT_INSIDE`, `add_all`, `forget_repositories`) and never
  through a junction (`junctions.rs`).
- `glut run --container` stays a flag of `glut run` alone and picks no mode; only commands and file changes run unasked
  by it.
- A place that holds a sign-in goes into `HOME_SECRETS`. A command reads no other program's environment: the three
  profile rules that close it hold only together.
- macOS's services act outside the sandbox: a command reaches those in `services.rs` and the owner's own alone. A new
  one there needs an audit of what it would do for a command, and a line in `outside_tests.rs` for what it must not.
  Allow no XPC service by its name, not even one of Apple's.
- No sandboxed command reaches a Unix socket (Glut's windows talk over them): keep every new network allowance off them.

**The gate** ([details](docs/agents/gate.md))

- What a command *is* decides beside the rules (`permissions/kinds.rs`). A new reader needs every option that writes or
  runs something refused; never add to `XARGS_READERS` a program that can write or that prints what it read.
- `auto` asks only what leaves the machine or nobody brings back (`permissions/{seen,loss}.rs`). A new command that
  deletes or reaches out gets its line in `weigh`, with a test in `auto_tests.rs` for both ways.
- PowerShell is read by a reader of its own (`permissions/powershell.rs`): what it does not surely know is asked. A new
  cmdlet needs a sample that PowerShell's own parser has answered.
- "Always" is the scope the owner picks, never a widening Glut chooses.
- Hooks may block, never permit; a project's hooks never run.
- A second model may only say that a reader reads. Widen that filter only with an audit.
- A full path into the working folder is made relative once, before anything judges it (`inside.rs`): a new tool with a
  path field gets its line in `field`.
- Folders beside the working one are the owner's word alone (`folders.rs`): a new place that resolves a run's path asks
  `Folders`.
- A language server is started only through `Diagnostics::allow`, and a new one in `SAFE_PROGRAMS` needs its own audit:
  it must never run the project's code.

**The conversation** ([details](docs/agents/conversation.md))

- Glut never cuts a tool result: the loop bounds it once and keeps the whole in the `ResultStore`. Never cap inside a
  tool for the model's sake.
- Every new path of tool text into the conversation goes through the masks (`masks.rs`) and through
  `planning::unforged`: only Glut speaks as `[glut]`.
- A masked value goes back only into a file that already holds it (`Loop::unmasked`).
- A run's own compaction keeps the system prompt, the latest user message and whole steps, never a call without its
  result.
- `refusals.rs` counts once per call. What asks a model about the task list never enters the conversation.
- Code mode has no `RegExp` (an open advisory in the bundled engine), and a script's tool calls go through `perform`.
- A suggested answer gets into the field by `⇥` alone and is never sent from there.

**Agents, copies, loops, schedules, the arena** ([details](docs/agents/agents.md))

- A subagent beside the turn only reads, or writes in a copy of its own. No subagent, helper or loop ever has a right
  its session has not; a plan has those the owner gave it, and no others.
- A subagent's work comes over by `take_work` alone, a helper's by a patch the gate judged, an arena winner's by a
  checked patch the owner said yes to: never by a merge of a model's branch.
- What subagents, other sessions or jobs bring is no word of the owner's, is wrapped as such and brings no rights.
- Every way a request can end unanswered must answer the asker (`Unanswered`, `Team::unanswered`).
- A team's task goes through its stations by `squad/line.rs` alone, never by a model's word; who builds never writes the
  tests or runs the checks it is measured by, and nothing changes before the owner's yes to the plan.
- A loop repeats the owner's words, never more. Only the owner makes a plan, and it runs with its own rights alone.
- An arena's model is contained (`Toolbox::contain`): asked nothing, refused what would be asked. Never let a heavy
  command through by its words alone.
- A session's own worktree goes only when nothing of anybody's is in it, what git ignores counted. A new way into the
  owner's folder goes through `kept_out` and `overwritten`.

**Providers and keys** ([details](docs/agents/providers.md))

- A provider's key is bound to its host, and never comes from `GLUT_API_KEY`. Never put a subscription's token into
  `ModelEndpoint::api_key`; it is renewed under its lock alone.
- A new catalog entry gets a key variable of its own, and every provider's key variable stays out of MCP headers'
  `${…}`.
- Every `Model::new` from a resolved provider goes through `providers::route`, and gets the owner's `Books`: the `Model`
  alone counts what an answer cost.
- Anthropic's thinking blocks go back exactly as they came.

**Plugins and MCP** ([details](docs/agents/plugins.md))

- A plugin reaches Glut only through its gate: never give it a way to act that a `plugins::Host` call does not judge,
  and never answer its calls outside a serving run.
- Only the owner installs a plugin or changes a server. A plugin's "always" holds for that plugin's code alone.
- A plugin's drawing is a stranger's file: never call usvg or resvg in the window's process.
- A server's question goes to the owner, never to the model; one that asks for a secret is declined unshown.

**What the owner sees** ([details](docs/agents/surfaces.md))

- No key and no click answers a question that was not shown to its end: plain keys, no repeat, nothing in the first 400
  ms. A new card or dialog keeps these rules in the terminal and in the window.
- An editor shows Glut's questions and tells what is open; it never decides. Glut never writes through an editor.
- Model and tool text reaches the screen only through `text::wrap`/`clean`.
- A plan the owner is asked about stands as it was written, never rendered.
- Every surface that opens a kept session takes `held::Held` first, or one of two loses its turns.
- Glut looks for a newer Glut, it never updates itself. A new kind of data in `~/.glut` gets its line in `clean::ITEMS`
  and a rule for when it goes.

## Folders, worktrees and probes

The owner's rules for every agent in the family's repositories:

- **One folder per repository**, `~/Development/<Repo>`: work and build there, and run a session in the repository
  it works on — tools file sessions and memory by folder. Never keep a lasting clone or copy of a repository.
- **Sibling repositories** named by relative path (`../other`) are the real neighbours in `~/Development`, at their
  current state. A change that would break a neighbour's build is agreed with that repository's session first.
- **A worktree** only for work that must run beside another session's on the same repository: under
  `~/Worktrees/<project>/<name>/`, removed with its folder once its branch is merged. The worktrees an app makes for
  its card agents are the app's own and stay.
- **Probes and tests** only in the session's scratch or temp folder, with a throwaway home for every app they start
  (`GLUT_HOME`, `LOHE_HOME`, `AXIOMATA_HOME`, else `HOME`): never the owner's real `~/.glut`, `~/.lohe`,
  `~/.axiomata` …, never a test folder under `~` or `~/Worktrees`: it leaves projects and sessions in the owner's apps.
- **Each session cleans up after itself**: what it made and no longer needs, it removes; what is not its own, it asks
  about.
