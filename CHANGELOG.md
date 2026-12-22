# Changelog

All notable changes to Glut. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions
follow [Semantic Versioning](https://semver.org/) — while Glut is at 0.x, a minor version may change what it does.

## [Unreleased]

### Added

- **The first frame of Glut's window** (`glut-gui`, built from source for now): pick a project, or name a folder
  (`glut-gui <folder>`), and talk to the same Glut as in the terminal — the answers drawn as they stream, each tool
  call under its answer with how it ended, and a pill at the window's foot with what the terminal's footer says for a
  session: the mode (click for the next), the Keychain left open, provider, model and effort, the context with the
  cache's warmth, the last turn's speed, the cost (a plan's name on a subscription) and the branch. In all eight
  languages.
- **The window asks before Glut acts**: a question of the gate stands on a card over the input — the tool, its target
  (head and tail of a long one), why Glut asks, and the answers as keys to click or press, as in the terminal — with the
  change an edit would make, or the whole plan, in Details beside it. Nothing answers in the card's first 400 ms, nor a
  held key, nor the click that brings the window forward; a question in a window behind others says so by a system
  notification (as `/notify` has it), which names the project and the kind of question, never the command. A change of
  line ends, tabs or characters that draw as nothing is marked in the change, a long line goes on below, and where no
  change can be shown the card says so. A project whose own `.glut/` brings rules, skills or commands is asked about
  before its session starts: trust it, open it without, or go back. Questions about the Keychain or a command outside
  the sandbox, and a server's forms, are still refused and said — answer those in the terminal.
- **The window's settings**, in two panels: the sections at the left, the chosen one's settings at the right. So far the
  theme — Paper, Graphite, or whichever your system shows — and, on macOS, the glass, through which the desktop shows
  blurred. Both hold at once. The window opens as it was closed: they, the folded rail and the window's size and place
  are kept in `~/.glut/gui.json`. Settings stand apart at the rail's foot.
- **The window as a macOS app, from the checkout**: `scripts/build-app.sh --install` puts `Glut.app` with its icon into
  `/Applications`. Started from there it takes the login shell's `PATH`, so Glut finds what your terminal finds.
- **Projects and their sessions in the window**: a panel beside the conversation lists every project — pinned ones
  first, then the one worked in last — and under the open one its sessions, pinned first, then today, yesterday, this
  week, last week and by month; each part folds, and the window keeps how you left it. A click on another project opens
  it with a new session, kept from its first message on; the window opens the project open last. *New project …* picks
  a folder; a project's menu starts a session, pins it, shows its folder or takes it off the list by Undo. The search
  looks through every project. Rename, pin or delete a session by its menu, the bin on its row or ⌘⌫, a whole part by
  its menu; a deleted one comes back by Undo, and none open elsewhere or pinned goes with a part. Changing the session
  while the agent works asks first. A project whose folder is gone says so quietly, its sessions can be read; a session
  whose worktree is gone goes on in the project's main folder, one open elsewhere can be read or gone on with as a
  copy. ⌘B folds the panel, which folds by itself in a narrow window.
- **The window has a menu bar and keys**: ⌘1 and ⌘2 for the pages, ⌘, for the settings, ⌘N for a new session, ⌘W, ⌘M,
  ⌘H and ⌘Q as everywhere (Ctrl for the window's own on Linux). The pill leaves out the less important on a narrow page,
  and a cut name stands whole in its tip.

### Changed

- **A project is a git repository**: `/projects` gathers the sessions of a repository's subfolders and worktrees under
  its main folder, where each folder stood as a project of its own. A folder without git stays its own. A session keeps
  the project it was made in, also once its worktree or folder is gone; a helper's in a copy is its lead's project's.
  For library users: `glut_app::projects::Project` has the field `gone`, and `projects::listed` lists the projects
  whose folder is gone with the rest.
- **A session is open in one place at a time**: the terminal, the window and an editor's session mark the one they have
  open, as two would write over each other's turns. Opened in a second terminal it goes on there as a copy, and an
  editor is told to close it there first; one that is open is neither deleted nor cleaned away. A session renamed or pinned keeps that in `~/.glut/session-marks.json`; a pinned one is never
  cleaned away. For library users: `glut_app::{held, marks, roster}` are new, and `glut_app::store`'s `Session` and
  `Head` have the fields `project` and `branch` (`Head` its `cost` too).
- **A crate of its own for what every surface shares**: `glut-app` holds what the terminal UI, an editor's session and
  the coming window have in common — a session's turns and questions, the store, the text commands, the messages between
  agents and windows, the catalog of words. Glut does nothing differently. For library users: `glut_tui::host` and
  `glut_tui::log` are `glut_app`'s modules now, re-exported under the same paths, so `glut_tui::Launch` and the rest
  stay where they were. `glut_app` is public API like `glut`'s: its items stay stable and a change is named here.
  Publishing order on crates.io: `glut`, `glut-app`, `glut-tui`. `glut_app::host::Screen` has a third place, `Window`,
  with its own note for the model (a `match` over it needs the arm); `glut_app::branch` and `glut_app::text::tokens`
  come from the terminal UI, and so does the meter's counting (`glut_app::meter`, with `near` for how close the context
  is to where the run compacts): `glut_tui::meter` re-exports it, and the Meter tab's lines are the trait method
  `glut_tui::meter::Lines::lines`.
- **A long command in an editor's question shows its tail too** (`glut acp`): head and tail, as the terminal's card cuts
  it, so nothing hides behind the cut. What a question shows and which press answers it is shared now: `glut_app::ask`
  (with `SETTLE`, the 400 ms), `glut_app::diff`, a line diff, and `glut_app::notify` are new, and so is
  `glut::planning::asked_as`. A permission too long for its key is cut in its middle now, in the terminal too: its end
  says how far it goes.

### Fixed

- **No hint over an open menu in the window**, and a long hint wraps inside its box (Schimmer 0.4.1).
- **The footer reads in a light terminal**: its fields were tinted from the theme's dark background while their text
  is the terminal's own colour, dark in a light terminal — dark on dark. They, and the reading mode's underlay, are now
  mixed into the background the terminal reports (OSC 11, asked once at the start, as Glimm's glow already is); a
  terminal that does not answer keeps the colours of before.
- **An answer cut off at the output limit no longer counts as finished**: when a model stops because it reached its
  token limit (`finish_reason: length`, Anthropic's `max_tokens`, an incomplete Responses answer) and calls no tool, the
  run ends as failed with an error that names the reason and the host that served it, instead of handing on half a text
  as its answer. Its words stay in the conversation, so the next message can go on from them. A tool call cut in two at
  the limit is never run, whatever the API, and a compaction whose summary broke off keeps the conversation as it was.
  Found when a model ended Axiomata's nightly runs mid-sentence and they still counted as successes. For library users:
  `model::Reply` has a new field, `cut` (a struct literal needs it, `None` for a finished answer), and
  `model::CUT_AT_LIMIT` is new.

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
  `glut_tui::Launch` has two new fields, `plugins` and `plugin_allowances` (a struct literal needs them; `false` for
  both keeps a host as it was, `true` for the second only in a session its owner sits at).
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

[0.2.0]: https://github.com/axiomata-labs/glut/releases/tag/v0.2.0
[0.1.2]: https://github.com/axiomata-labs/glut/releases/tag/v0.1.2
[0.1.1]: https://github.com/axiomata-labs/glut/releases/tag/v0.1.1
[0.1.0]: https://github.com/axiomata-labs/glut/releases/tag/v0.1.0
