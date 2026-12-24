# Changelog

All notable changes to Glut. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions
follow [Semantic Versioning](https://semver.org/) — while Glut is at 0.x, a minor version may change what it does.

## [Unreleased]

## [0.2.2] — 2026-12-24

Security fixes for 0.2.1 and nothing else. Please update.

### Security

The first three are macOS's alone: Linux's sandbox holds files by mounts.

- macOS: a command could read what the sandbox keeps from it by cloning the folder around it: the copy lay where no
  rule holds (`~/.config` with its sign-ins, another project's `.env`). No folder is cloned whole any more; a copy file
  by file works.
- macOS: a command could move a folder out of the project, read its `.env` or change its `.git/config` or
  `.vscode/tasks.json` there, and move it back. What is held stays where it is now, and so does each folder on the way
  to it: `git mv web app` is refused while `web/.env` lies there.
- macOS: a disk image mounted over a folder of the project brought a `.git/config` of its own. Images go to `/Volumes`
  alone.
- A folder shaped like a repository under another name (`HEAD`, `objects`, `refs`) ran a command's code at your next
  `git status` in it. No command makes one in the project any more (`git init --bare` there fails), also inside a
  `node_modules/` or `target/` that was made to hide one, and in submodules whose name holds a `/`; nor do Glut's own
  file tools, which write no file named `HEAD` and change no `config` or hook of such a folder. What is moved deep into
  a `node_modules/` or `target/` that was there before is not found ([docs/security.md](docs/security.md)).
- Jujutsu's configuration inside a `.jj` is not written by a command.
- The settings of Helix and Zed in the project (`.helix`, `.zed`) are written by no command and no tool, as VS Code's
  are not: Helix starts the programs its `languages.toml` names there as soon as a file is opened, your message too.
- Glut's own `git` calls for worktrees and the arena, and `git` in a command that was given the Keychain, run with
  `safe.bareRepository=explicit`.
- **Taking over a worktree's branch is judged by all it brings**, on every system: a protected name at any depth
  (`sub/.vscode`, `sub/.cargo`; before, only at the top), a folder shaped like a repository, a `.env`, a link that leads
  out of the folder. A command could commit them through git's index alone, where they lay in no folder to be seen. It
  also stops where the merge would overwrite a file of yours that git ignores.
- The question about a project's MCP server shows a line's end in a name as such, and says when the server runs a file
  of the project.
- In the arena, a model's commands reach the package registries on the ports 80 and 443 alone.
- **Cleaning up follows no link**, on every system: the daily `glut clean` looked for a bench's old folders in the
  temporary folder, under a name any command could make first. A link there, to a folder of yours, had every folder
  in it that was older than a day deleted. They lie in `~/.glut/arena/starts` now, where no command writes.
- **Protected names are compared as the disk reads them** by Glut's own file tools too: `.vſcode/tasks.json` opened
  `.vscode/tasks.json` on APFS and passed as another name. The sandbox knew two such letters, and now all of them.
- The text you type into an editor's diff goes with the one call it was shown for, and with no other of the same file.
- macOS: a sandboxed command could read the environment and the arguments of any other program of yours — the shell
  Glut was started from, with the keys exported there. The sandbox now answers only for what the command started
  itself.
- macOS: the `.env` files of your other projects in your home folder are closed to commands. Where you let commands
  write there as well (`sandbox.allowWrite`), one can still be moved with its folder and read.
- Forty more places no command reads: the sign-ins of Codex, Gemini, Cursor and Copilot, `~/.claude.json`, `~/.pgpass`,
  Vercel's, Netlify's, Cloudflare's, Fly's, Railway's, Supabase's, Stripe's and ngrok's, and the histories of vim, node,
  sqlite and redis.
- A model server on this machine is spoken to directly: a proxy named in the environment got its key and all that was
  said.
- `auto` asks before `uv`, `poetry`, `pdm`, `bun`, `deno`, `vsce` and others publish a package, and before an image is
  pushed with `docker`, `podman` or `helm`, as it did for `npm` and `cargo`.

### Added

- For programs that build on the crate: `glut::sandbox::keeps_out`, `glut::sandbox::folded` and
  `mcp::config::ServerEntry::files_of` are public.

## [0.2.1] — 2026-12-22

Security fixes for 0.2.0 and nothing else. Please update.

### Security

- **Code mode's JavaScript engine is rquickjs 0.15.0** (RUSTSEC-2026-0709): the snapshot of quickjs-ng in 0.14.0 had
  six memory-safety bugs, two of them within reach of a short ordinary script — and code mode runs what a model wrote,
  in Glut's own process.
- **A script ends at its deadline and at your stop in the cases known to have held Glut up**: a loop inside a promise's
  executor or a `then`, and a walk over an array of absurd length (arrays past 5,000,000 entries are refused now). One
  written for it may still find a way ([docs/security.md](docs/security.md)).
- **A script can no longer end Glut's process** by setting `Error.stackTraceLimit`; it and `prepareStackTrace` are fixed.
- An interrupted script counts as failed even if it returned all the same, and what it stored is dropped. A thrown value
  that is no `Error` no longer shows its address in Glut's memory.
- **A plugin's update is only ever that plugin**: a source whose newest release carried another plugin's id could bring
  that one in, and where updates install themselves and it asked for no right, without a question. Such a release is
  refused now (`axiomata-plugin` 0.1.1).
- **The plugins' runtime is wasmtime 50.0.5** (RUSTSEC-2026-0691, RUSTSEC-2026-0692, RUSTSEC-2026-0693). tokio 1.53.3
  and rustix 1.1.6 come with it, for two advisories about functions that are unsound when misused.

### Changed

- A script stopped by its deadline or by you after its first `await` now says so as one stopped before it does. An error
  thrown in a `queueMicrotask` or `FinalizationRegistry` callback while the script still waits now ends it with that
  error; before, it was lost.

## [0.2.0] — 2026-12-14

### Added

- **Plugins**: the tools of WebAssembly plugins in `~/.glut/plugins` are offered to the model as
  `plugin__<id>__<tool>`, called without a question in every mode — a rule `plugin__<id>` (or one tool) denies or
  asks. What a plugin does through Glut — a command, reading a file or a folder — goes the way of the model's own: the
  gate judges it (its question names the plugin), the sandbox holds it, hooks see it, the refusals count it, a
  snapshot comes first. `glut plugin add owner/repo` installs one after showing what it is and the rights it asks
  for; `list`, `update`, `back`, `remove`, `on`/`off`, `right` and `auto` manage them. Glut looks for their updates
  once a day as it does for its own (`/update off` stops both); one that asks for nothing more installs itself
  where you allowed it, the footer shows those that wait. `glut clean` counts them. The Plugins tab (⌃X P,
  `/plugins`) shows each plugin with its rights, updating by itself, one step back, its lasting allowances and its own
  page; an "always" on a plugin's card holds for that plugin alone, in the sessions you sit at, until the tab takes
  it back or the plugin's code changes — never wider than `prog sub *`, never for a heavy command.
  For library users: `permissions::Access` has a new variant, `Plugin` — an exhaustive `match` on it needs an arm;
  `permissions::AskRequest` has a new field, `plugin` (a struct literal needs it, `None` for every ask but a plugin's);
  the module `glut::plugins`, `permissions::as_plugin`/`plugin` and `setup::owner_plugins`/`add_plugins` are new.
  `cli::Command` has a new variant, `Plugin` (a `match` over it needs the arm); `plugins::root`, `FOLDER`, `note` and
  the shared host's `Plugins`, `Installed`, `Offer`, `Checked`, `LogSink` re-exported there are new. `glut clean --json`
  has a new item, `plugins`, before `other`. `permissions::Gate::with_plugin_allowances`, `setup::weigh_plugin_allowances`,
  `plugins::{ALLOWED, MAX_ALLOWED, allowed, keep_allowed, take_back_allowed, clear_allowed, page, handle}`, the re-exports
  `plugins::{Source, ui}` and the module `cli::plugin` (the functions `glut plugin` and the tab share) are new.
  A plugin's command may name its time limit (`command.run(command, timeout-secs)`, 120 s where none, at most 600 s,
  as the model's); `glut plugin wit <folder>` writes the interface a plugin is built against. The first plugin,
  `axiomata-labs/glut-test-summary`, runs a project's tests through Glut and hands the model only what failed; the
  template `axiomata-labs/axiomata-plugin-template` has a folder `glut/`. `plugins::Host::run` and `plugins::Asked::Run`
  carry the time limit (`Option<u32>`); a plugin built against the interface before it must be built again.
  `plugins::call_tool` takes the plugins as `&Arc<Plugins>` (it reads a plugin's rights again before each call into
  Glut). Lasting allowances are bound to the plugin's code: a file an earlier build wrote holds none. An update from
  a folder always asks first.

### Changed

- Glut's own commands that change what only the owner decides — `glut plugin`, `mcp`, `providers`, `keychain`,
  `trust`, `sandbox`, `schedule` and `clean` past their readers (`list`, `show`, `wit`, help, `clean --dry-run`) — are
  heavy: asked in `auto` too, and a plugin's "always" never reaches them.
- Commands never read `~/.lohe` (where Lohe keeps its keys), and nothing writes a project's `.lohe/` — the file tools,
  the shell's guard and the sandbox refuse it as they refuse `.axiomata/`.
- The release binary grew from under 50 to about 52 MB with the WebAssembly runtime inside; a release now takes a
  program under 60 MB.

## [0.1.2] — 2026-11-11

### Changed

- **A question reads at a glance**: what Glut asks about stands apart and in bold, with why it asks under it ("it
  deletes recursively", a rule of yours) and the mode in the card's title; the scopes for the session stand under
  each other (`this session: git push *`), after one "allow this once". For library users: `Gate::asked_reason()`
  and `permissions::ASKED_IN_AUTO` are new; nothing else changed.
- **Ubuntu's AppArmor step is spelled out**: Ubuntu 23.10 and later refuse the namespaces bubblewrap needs, so Glut
  starts there without a sandbox (and asks before every command). The install guide now holds the profile for `bwrap`
  to copy, tested on Ubuntu 24.04, and the install script prints it where AppArmor refuses the sandbox.

## [0.1.1] — 2026-11-10

### Added

- **What is new, and when a newer Glut is out**: after an update the welcome shows once what is new since the
  version you saw last (`/news` shows it again), in your language; once a day the terminal UI reads the newest
  version's number from `glut-ai.com/latest.txt` and shows a newer one quietly in the footer (`↑ 0.1.2`) — `/update`
  says the command that updates this Glut by how it was installed, `/update off` or `"updateCheck": false` stops the
  look. Never in a plan, a loop's round, `glut run`, `glut acp` or the arena; Glut never updates itself.
- **The install script on glut-ai.com**: `curl -fsSL https://glut-ai.com/install.sh | sh`; the binaries still come
  from GitHub's releases, and the script beside each release stays as the second way.
- **Who is here**: the models get a tool `who` beside `tell` — every other agent of this window and of the other Glut
  windows, with its role, model, mode, folder, branch, whether it is busy, and the line it set for what it works on
  (its own words). A model sets its own line with `who {"doing": …}`.
- **Requests with answers**: `tell` with `answer` asks another agent for something, in this window or another; the
  turn it starts there answers — its last reply comes back to the asker as a message marked as that request's
  answer, while the asker works on. A busy agent takes it after its turn, and the asker hears where it stands in line;
  one that cannot do it says so. Where nobody will answer (set aside with Esc, a turn refused or one before it
  unfinished, the pane closed, the window ended, an hour gone) Glut tells the asker. Between windows a request
  travels by a random number, so no window answers what it was not asked.

- **The Team tab** (⌃X T): every agent of this window and of the other Glut windows — busy, free or waiting for
  you, its branch and its own line — and what passed between them: messages, requests, answers, Glut's word that
  none comes, who came and went. Its shapes are the library's (`glut::team::Profile`, `Note`), for any screen.

- **Overlaps told**: an agent at work in the same working tree and branch as another at work there, or one that
  changes a file another changed in the last quarter hour, hears it once before its next step as Glut's own note; the
  owner sees it in the stream and the Team tab.
- **A lead and its helpers**: a session the owner started can lead — `start_helpers` starts helpers in the
  background, each with a role, a model, its first task (a request whose answer comes back), in the lead's folder or
  in a copy of the repository of its own (which reads nothing of the lead's repository); `take_work` brings a
  helper's work over from its copy, checked as an arena's winner is, every file judged as an edit of the lead's
  folder with a snapshot before, uncommitted, and closes it. A helper has its lead's mode and "always" rules, plays
  its lead's role if it has one, and starts no helpers; one in a copy gets no MCP server, no folder beside it and no
  Keychain, and runs only where the sandbox does. Build mode asks once for the whole team, auto starts it, ask and plan mode only
  propose; past six agents in the background the owner decides.
- `RunConfig::notes`: an inbox for the host's own `[glut]` notes, taken before the run's next model call beside the
  owner's steering, never shown as the owner's word.

### Changed

- **An answer always gets through** (agents that work together): an answer, or Glut's word that none comes, starts
  the asker's next turn even after a long exchange without the owner, and even when the owner allowed the asker
  something "always" while it waited — it asked. A model that asked another agent, or started helpers, is no longer
  urged to go on by its open task list, and is told to end its turn rather than wait, sleep or check on the answer.
  A lead starts no more helpers on its own after a long exchange without the owner.
- **Fewer questions when agents work together**: `xargs` running a plain reader (`find … -print0 | xargs -0 wc -l`,
  `… | xargs cat`) counts as reading, like the reader itself; a helper's work taken with `take_work` leaves out what a
  build left (`__pycache__`, `*.pyc`, `node_modules`, `target`, `.pytest_cache`, `dist`) where the repository keeps
  nothing of that kind, and says so; and two agents on the same branch of one working tree hear of each other only
  once one of them changed a file there.
- New public fields a host building these structs must fill: `Settings::update_check`, `Loaded::update_check` and
  `BuiltGate::update_check` (the owner's `updateCheck`); `glut clean --json` lists a new item `version`.
- New public items a host matching or building them exhaustively must add: `RunConfig::notes`,
  `RunConfig::team_tools` and `glut::TEAM_TOOLS`, and
  `glut::team::NoteKind::Overlap` in the new `glut::team`.
- `glut::PANE_TOOLS` holds two names now, `tell` and `who` (`[&str; 2]`): a host that adds the screen's tools adds
  both.

## [0.1.0] — 2026-11-08

The first public release. Glut grew for about a month inside a larger project before it became an application of
its own; this release brings together:

- **The loop**: a tool-calling loop over OpenAI-compatible, Anthropic and Responses APIs, with two dozen providers in
  its catalog, keys in the Keychain bound to their host, ChatGPT and OpenRouter sign-in, prices, budgets and
  per-provider routing; compaction ahead of time, refusal limits, results kept whole in a store, compact command
  output, journals that let a lost run resume, snapshots before every change and `glut undo`, `/rewind` of the
  conversation with the files, what it cuts off kept as a branch.
- **The tools**: guarded file tools, a shell whose every command runs in an OS sandbox (macOS Seatbelt; Linux
  bubblewrap with Glut's own seccomp filter) behind a network proxy, code mode (QuickJS), language-server errors after
  an edit and an `lsp` tool, MCP (stdio and HTTP, OAuth, forms), skills, hooks that can veto, subagents.
- **The gate**: modes (plan, ask, build, auto), rules, commands judged by what they are, scopes for "always", a second
  model that may only say a reader reads, secrets masked where results enter the conversation.
- **The terminal UI**: up to seven panes, agents in the background and messages between them and across windows,
  loops, plans that run while Glut is closed (launchd, systemd), the arena and its test bench, side questions, search
  over sessions, images, export, eight languages, a screen-reader mode.
- **Editors**: plugins for Neovim, VS Code and JetBrains, and the Agent Client Protocol.

[0.2.2]: https://github.com/axiomata-labs/glut/releases/tag/v0.2.2
[0.2.1]: https://github.com/axiomata-labs/glut/releases/tag/v0.2.1
[0.2.0]: https://github.com/axiomata-labs/glut/releases/tag/v0.2.0
[0.1.2]: https://github.com/axiomata-labs/glut/releases/tag/v0.1.2
[0.1.1]: https://github.com/axiomata-labs/glut/releases/tag/v0.1.1
[0.1.0]: https://github.com/axiomata-labs/glut/releases/tag/v0.1.0
