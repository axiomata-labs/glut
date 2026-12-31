# Changelog

All notable changes to Glut. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions
follow [Semantic Versioning](https://semver.org/) — while Glut is at 0.x, a minor version may change what it does.

## [0.7.0] — 2026-12-31

A team for a task, a goal to work towards, and documents the model can read. On macOS a command reaches a short list of
the system's services alone, so some programs no longer run in the sandbox: see *Changed*.

### Added

- **Glut names the service a failed command was refused**, below its output and in your language. `/sandbox service
  allow <name>` opens one for every command, `/sandbox service remove <name>` shuts it again, and `glut sandbox service`
  does the same outside Glut. What got a command out of the sandbox stays shut even so.
- **`/sandbox windows on`** lets commands on macOS open windows, for tests of a program with a window or of Electron;
  `glut sandbox windows on` does the same outside Glut. It is off as it comes: such a command can also move your mouse,
  draw over other windows, Glut's questions too, and take pictures of the screen if your terminal may record it.
- **Commands open terminals of their own on macOS**: `script`, `expect` and tests of terminal programs work in the
  sandbox. Yours stay shut to them, and so does `/dev/tty`.
- **Diagrams in the terminal too**: a plugin that draws code blocks, as Mermaid's does, draws them in the terminal as it
  does in the window, in the theme's colours, light and dark. It takes a terminal that draws images: Ghostty, kitty,
  WezTerm or iTerm2. A click on the drawing shows its source and back, and so does ⏎ in the reading view. Elsewhere, in
  tmux and with `/images off` the source stands as before. The picture is painted in a process of its own with the same
  bounds as the window's.
- **All agents on one page**, in the terminal (⌃X A) and in the window (the overview's Agents tab): every session with
  its subagents under it — who waits for you first, then who works, then who is done or free, each with what it does
  now, its model and what it cost, and the sum at the end. In the terminal ⏎ on an agent in the background that asks
  shows its question right there, whole, and your keys answer it; in the window a click shows its session with the
  question, and your answer takes you back to where you were. A subagent leads to its steps, an agent of another Glut
  window to a message to it. What passed between them stands below. The terminal's Team tab is part of it now; ⌃X T
  still opens it.
- **Go on with a subagent yourself.** One that is done can go on as a session of its own, with everything it read and
  said: `c` on it in the terminal's Agents tab, or the key on its page in the window. You write to it directly from
  there, on the model it ran on. It may do what the session that sent it may do and never more: the same mode, the same
  "always" answers, its rules and what is left of its budget, narrowed by its agent's tools or by the role that session
  plays. Glut knows what the last sixteen of a session said, for as long as the session is open.
- **Teams.** `/team` puts a team on your task: the session you write in leads, one to three others build, one reviews
  and one doubts, each on the model you pick. Everybody has a card over the field, with what it does now and what it
  cost; whoever waits uses no tokens. *Guided*, Glut itself takes the task from station to station: a plan with a list
  in plain words of how you see that it is done, which the critic looks at before you do; the tests, written before the
  work by the reviewer and closed to the builders; the building, in copies of your repository; the plan's checks, run by
  Glut in a fresh copy; the review, in a folder no builder writes to. After at most two rounds of putting right you
  decide, and exactly what was checked comes into your folder, only at the end. A small task takes the short way,
  without the tests first and the critic. Your word on a team — `/team again`, `take`, `drop`, `stop` — counts in every
  session of it. *Free*, the same agents stand ready, the session gives out the work, and you write to each. `/budget`
  is one limit for the whole team.
- **A goal.** `/goal <what is to be reached>` lets the model work round after round until it is reached, in the terminal
  and in the window. The model proposes a command that shows it; you see it on a card, change it or leave it out, and say
  yes once. Glut runs it itself before the first round and after each, and the goal is reached once it passes. Without a
  command the critic reads the work and decides, with both it reads once the command passes: never the model that built
  it. Where tests or their settings were changed on the way, or Glut cannot tell, the critic always has to agree. A
  command that cannot run here brings another card. You can write in between, `Esc` pauses, and a question of the
  model's waits for you. It stops after 20 rounds, at the limit on the card or your `/budget`, and after three rounds
  that brought nothing new. `/goal` shows how it stands; `/goal pause`, `resume` and `stop` are yours.
- **Documents, by plugin.** A plugin can read PDFs and other documents for the model now, on every model and on your own
  machine. `read_file` gives their words page by page; of a long document the model first sees how many pages and which
  headings it has, then reads what it needs, and a scanned page goes to it as a picture where it sees pictures. Name
  one with `@`, paste or drag it into the terminal or the window: Glut says what it is, and one from outside your
  project is copied for the session, so the model can read it and never change it. Subagents, helpers, teams, loops and
  a goal's critic can read it too. What a plugin may read stands in its rights (`read-pdf`, `pictures`) before you
  install it, and one that reads documents can neither keep them nor pass them on. Words nobody sees on a page are
  counted and told as such: what a stranger hid in a file does not pass for what stands in it.
- **Local models that see pictures get them.** In the terminal and the window Glut asks Ollama and LM Studio which of
  your models see pictures, so an image or a scanned page the model opens is shown to it. Until now only pictures you
  attached yourself reached a local model.
- **A critic.** Glut brings a fourth role beside `reviewer`, `tester` and `docs`: the reviewer says whether something is
  built right, the critic whether it is the right thing and good enough — at most five points, the weightiest first, and
  a rating. It only reads. `/split as critic` starts one beside you, `/bg as critic` one in the background, best on
  another model than the one that builds.
- **A command that takes longer than its time goes on in the background** instead of being stopped: a long build or test
  run is no longer lost after two minutes. The model reads on with `bash_output`, which can wait for the end now
  (`wait_secs`), and is told when it ends. Stopped as before is a command you let out of the sandbox or at the Keychain,
  one in an arena, one a plugin, a script or a subagent beside the conversation runs, a .NET build that hangs in the
  sandbox, and one for which eight others already run in the background.
- **For those who build on the library**: `sandbox::choices::Choices` holds the services the owner opened and is no
  longer `Copy`; `sandbox::Policy` has two new fields, `services` and `asks`. A run tells of a refused service by a new
  event, `services_missed`, and `tools::Called` and `tools::EndedJob` have the field `missed`.
- **For those who build on the library**: `glut::images::png` and `part_of_png` make a PNG of pixels and of a part of
  one; what draws a code block is `glut_app::drawings` now, shared by every surface, and `Screen::DrawingTerminal` is a
  terminal in which drawings stand. `RunConfig::talks` keeps what a run's subagents said, once each is done
  (`glut::talks`). `RunConfig::shared_budget_spent` ends a run after its step once others spent the limit they share.
  `Gate::for_checks` judges commands the owner said yes to beforehand, `Gate::set_only_reading_commands` holds a session
  to commands that read, `Gate::set_plans` says whether what works in Plan mode has a plan of its own to send, and
  `own::remove_below` removes a file under a folder through no link. `RunConfig::counts_waiting` says whether the time a
  run waits for the owner counts towards its `timeout`; it does unless you say otherwise. `glut::snapshot::since` and
  `diff_to` tell what changed since a run kept the folder, and `glut_app::goal` is the whole of `/goal` but for the
  drawing: a surface implements `goal::Seat`. Documents are `glut::documents`, `glut::plugins::documents` and
  `Toolbox::documents`; the plugin interface is `glut:plugin@0.1.2`, and plugins built against an earlier one run on.

### Changed

- **On macOS a command reaches a short list of the system's services alone.** Until now those known as a way out were
  shut and the rest of some two thousand open. Now every service is shut but fifteen Glut looked at one by one, and the
  ports by which the processes of a Chromium under test find each other; what a new macOS brings along is shut too. Shut
  with it: a command could move your mouse, switch off the system's keyboard shortcuts, change your screen's resolution
  and draw over it, have a disk of yours ejected, add a font for all your programs, and send them notifications of any
  content. Windows of a program under test, Electron, `mdfind`, `mdls`, `dscl`, `spctl`, `diskutil` and `fdesetup` no
  longer work in the sandbox, nor do fonts you installed yourself ([what it costs, and how you open
  them](docs/security.md#known-limits-and-remaining-risks)).
- **On macOS a command takes no service's name of its own any more**, but for the browsers' and those you open that are
  not Apple's: a program of yours that asked for one would have talked to the command.

### Fixed

- **`sandbox.denyRead` holds for the settings of programs too** on macOS: with a file in `~/Library/Preferences` shut,
  `defaults` still read it to a command.
- **A question may wait as long as you like.** A turn that had asked you something ended at its time limit when you came
  back after twenty minutes, and what it was at was lost. In a session the clock stands still now while Glut waits for
  you; `glut run` counts that time as before.
- **A plugin installed, switched or removed in a shell** changes what Glut's window draws as soon as you come back to
  it, not first in the next session.
- **A key's body in a diff is masked too**: three lines or more of it were hidden from a model only where they began a
  line, not behind a diff's sign.
- **On Windows no key gets lost** when two of Glut's sessions or windows turn to the Credential Manager at the same
  moment: it could forget what one had just written, or bring back what one had deleted. They take turns now.
- **A task file changed twice in a moment** shows its last state: Glut went by the file's time alone, and two changes
  can fall into one tick of the clock.
- **On Windows a program that is not there** ends a command with exit code 127, as in every other shell, and no longer
  with the 1 of a program that ran and failed.

## [0.6.2] — 2026-12-30

A security release for macOS: a set of ways a command could act or reach outside the sandbox through the system's
services, found by audit, are closed. Not every service of macOS was tried ([what is
left](docs/security.md#known-limits-and-remaining-risks)). Linux and Windows had these ways shut
already. The window on Linux takes a fixed library besides.

### Fixed

- **On macOS a command no longer has an app, its services or a debugger act for it.** The tools that do so (`open`,
  `osascript`) were refused, but a program a command had built, or a script, could ask the system's services itself. So
  it could have an app it had just written started outside the sandbox, or a service such an app brings along; write the
  settings of any other program (`defaults write`); and get into a running program of yours with a debugger, where
  macOS's developer mode is on. All of it is shut, and with it login items, the choice of the app a file opens with,
  Apple events and made-up key presses. A debugger works as before on what the command itself started.
- **On macOS no command uses your terminal.** It could read and write the one Glut runs in and type into it, and so
  answer a question of Glut's, read what you typed in another, or close one of yours.
- **On macOS a command no longer hands a download or an upload to the system's download daemon.** Glut's network gate
  is a proxy on localhost, and a command connects to nothing else; but that daemon (`nsurlsessiond`) fetched from or
  sent to any host for it, past the gate. It is shut to commands now.
- **On macOS most of your terminal's rights no longer pass to a command.** Whoever had let their terminal use the
  microphone, the camera or the clipboard had let every command of a model's use them too. Microphone, camera,
  clipboard, the services for screen recording, calendars, reminders, contacts, photos, location and home are shut to
  commands now, and the folders of calendars, reminders, notes, photos, voice memos and calls with them. [What stays
  open](docs/security.md) if your terminal may record the screen or control the computer is said there.

### Changed

- **`pbcopy`, `pbpaste` and `screencapture` run only outside the sandbox** on macOS, where you are asked. So do tests
  that show a page in WebKit, compile Metal code while they run, or drive a simulator or another app's window. A run
  without a screen has nobody to ask: there they fail. Code that uses a background `URLSession` fails in the sandbox. A
  hook runs in the sandbox too: one that used the clipboard, or rang the bell through `/dev/tty`, no longer does.
  Video coded by the graphics hardware (`h264_videotoolbox` in `ffmpeg`) fails too, which was not said here at first.
- **The window on Linux takes zbus 5.19.2 and 6.11.0**: with the ones before, a single message could cut a program
  off from the desktop's message bus ([RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724)).

## [0.6.1] — 2026-12-28

A security release: two ways past the sandbox to a `.env` are closed.

### Fixed

- **The sandbox keeps a `.env` closed in what a tool fills.** `target/`, `node_modules/` and a virtualenv are hardly
  searched for such files, so a command could move one in there, or make the folder it lies in look like one of these,
  and the next command could read it. Glut now knows such a file again for as long as it runs. And one in a repository
  pip installed (`.venv/src/<name>/.env`) was left out, though the documentation said otherwise: commands could read it
  on Linux and Windows, and move it out to read it on macOS.
- **The terminal names the files git ignores before a worktree goes**, and asks once more before it discards one that
  holds nothing else, as the window does.

## [0.6.0] — 2026-12-28

Glut has a window: `glut-gui`, for macOS, Linux and Windows 11, with everything the terminal does.

### Added

- **Glut's window** (`glut-gui [folder]`), a native program on GPUI, with no browser inside. It works on the same
  `~/.glut` as the terminal: the same sessions, providers, settings, rules, sandbox and gate. A session begun in one
  goes on in the other; only one of them has it open at a time. On macOS it is `Glut.app` and takes the login shell's
  `PATH`, so it finds what your terminal finds. On Windows it is a preview, as the terminal is.
  [How to install it](docs/install.md).
- **Projects and sessions**: a panel lists every project and under it its sessions, by day, with a sign for each that
  works, waits for you, is done or stopped early. Pin, rename, search, delete with Undo. A session goes on when you
  leave it for another, and one that waits for you is a click away. Up to seven stand side by side (`/split`, ⌘D, ⇧⌘D),
  each with what you were writing in it. A session may work in a git worktree of its own (⇧⌘N), whose commits a menu
  takes over.
- **The conversation**: answers are drawn as they stream; every step is a row that says what it did and to what, and
  unfolds to the whole command and what came back. Thinking folds away, a subagent's steps lie inside its own. What you
  read keeps its place while Glut writes on. ⌘R reads it block by block from the keyboard, ⌘F searches in it, and the
  field over the sessions finds what was said in any of them.
- **Questions on a card**: the tool, its target, why Glut asks, and the change or plan it is about, to be read whole. A
  yes counts only once the end was in sight; nothing answers in the first 400 ms, nor a held key, nor the click that
  brings the window forward. A question in a window behind others comes as a system notification that never names the
  command. Dialogs that show more than fits hold their *Yes* back in the same way.
- **The changes on a page of their own** (⌘2, `/diff`): what the last turn or the session changed, file by file. A part
  or a whole file goes back with a key; a comment under a change goes to Glut with your next message. `/rewind` takes
  the conversation, the files or both back to a message.
- **The overview beside the conversation** (⌥⌘B): the plan and the task list, the project's `TODO.md`, every agent with
  what it does now, the permissions with each host reached or refused, and the use of tokens, cost and context.
- **Files and pictures**: a path in a step or an answer opens the file beside the conversation, with its colours, at the
  lines that are meant, and follows what changes in it. Pictures come in by the plus, ⌘V or a drop; a click shows one
  large, ← and → go through all of the session. The pencil there draws on it — an arrow, a frame, a few words — to show
  the model what you mean: a picture that waits takes it along, one of the conversation goes with your next message.
  `/ide` connects VS Code, Cursor, a JetBrains IDE or Neovim, ⇧⌘E writes the message in your own editor.
- **Agents together**: sessions write to each other, ask and answer, begin helpers in copies of the repository, play
  roles — within the window and with other Glut windows. The arena (⌘4) lets two to four models do one task, each in a
  copy only it can write, and takes the winner over checked. Loops (`/loop`) and schedules (⌘3) have their own places.
- **Settings for all of it**: providers with a key or a sign-in, MCP servers, plugins with each right given or taken
  back by itself, the sandbox's switches, storage, the language, the theme (Paper, Graphite or the system's), glass on
  macOS, typefaces and sizes. What you do in the terminal by command works in the window too; `/` lists the commands,
  ⌘/ the keys.
- **Diagrams in an answer, by a plugin**: a plugin may hold the new right `draw` and turns the code blocks of a
  language into pictures, in the window's colours, light and dark. It gets the block's text and those colours and
  nothing else of the conversation. Glut paints what comes back in a process of its own, which has bounds on time and
  memory and on macOS and Linux neither the network nor a file to write, and refuses a drawing that holds a picture or
  a script. The model is told which languages are drawn, in the window and with such a plugin alone. The first one
  draws Mermaid.
- **For those who build on the library**: `glut::sandbox::alone::shut_in` has a process give up its rights for good;
  `glut::programs::is_out_of_reach` says whether a command could have put a program where it lies.

### Fixed

- **"Yesterday" is the day before today** in the lists of projects, sessions and plans: it was said of anything up to 48
  hours old, also of what lay two days back in the calendar.
- **`curl` on Windows reaches every server from the sandbox**: with those that do not hand along whether their
  certificate was called back, registry.npmjs.org among them, it ended with `CRYPT_E_REVOCATION_OFFLINE`, since Windows
  asks for that past every proxy and the sandbox lets nobody. curl now does what Git for Windows does there: it refuses
  a certificate Windows knows as called back, and goes on where nobody can tell. Settings of your own go first, and a
  `CURL_HOME` you set reaches a command now, on every system.

## [0.5.0] — 2026-12-27

Glut runs on Windows 11, as a preview.

### Added

- **Glut on Windows 11**, as a preview: the terminal and `glut run`, on x86_64 and arm64. Every command runs in the
  sandbox Windows itself has since 24H2 and its updates of September 2026, with the same rules as on macOS and Linux: it
  writes your project and the usual caches, reads no `.env` and none of your keys, and goes online through Glut's proxy
  alone. Commands run in PowerShell, which Glut reads as closely as a POSIX shell: what only reads runs unasked, and in
  `auto` a question comes only for what leaves the machine or could not be brought back. Provider keys lie in the
  Credential Manager, plans in the Task Scheduler, and undo, subagents with a copy of their own, the arena, language
  servers and MCP work as elsewhere. `irm https://glut-ai.com/install.ps1 | iex` installs it, with no administrator, or
  [Scoop](docs/install.md#scoop). Windows 10 and Windows Server have no such sandbox: use WSL2 there. See
  [what it holds and what it does not](docs/security.md#on-windows).
- **Page through the pictures in the terminal**: where one is shown large (a click on it, or ⏎ while reading), ← and →
  go to the one before and the next, and the frame says which of how many it is.
- **What you save in your own editor counts, however it ends** — its terminal closed, an error. Before, only a clean end
  did.

### Security

- **A language server changes nothing in your project.** It runs for a whole session, and nobody looked at what it left
  there: on Linux, one that a project brings along itself (`.venv/bin`) could have made a repository whose settings your
  own git runs. It never had to write: now it only reads.

### Fixed

- **The first error in a Rust file is told.** rust-analyzer says "no errors" while it still loads a project and often
  never takes that back, so the model heard nothing of what its first edits broke. Glut now asks it for the errors once
  the project is loaded, and tells those of files edited before that with the next edit.
- **Go and .NET work inside the sandbox.** `go get` and `dotnet add package` could not write where they keep what they
  fetch, and a `dotnet` that was new on the machine, or just updated, did not start at all. Commands now fill
  `~/go/pkg/mod` and `~/.nuget/packages` like the other package caches — not `~/go/bin` or `~/.dotnet`, whose programs
  you run yourself. See [what a command may write](docs/security.md#the-os-sandbox). A .NET build of several projects
  runs with `-m:1`, as Glut says where one hangs, and on macOS .NET fetches packages only with the Keychain open
  (`/keychain open`) or by your own `!dotnet restore`.
- **The first `npm install` on a fresh machine goes on Linux too.** Commands write the package caches, but no command
  could make one that was not there yet. Glut makes the empty folder for the package managers you have.
- **An edit over several lines finds its place in a file with Windows' line ends** (`\r\n`), where it never did, and
  neither an edit nor a file written anew changes how the lines of a file end.
- **A subagent's, a helper's or an arena's copy has the line ends of your folder.** Where git turns them for you
  (`core.autocrlf`, `core.eol` — Git for Windows sets the first), a copy had others: every line of a file you had
  changed stood as another, and what was done there did not go back in.
- **A path stuck to an option is a path too**: `rg -f/etc/x` or `git diff -O../x` counted as a read in the project
  folder, and `grep -f.env x` got past a `Read(.env)` rule. Now they are asked about, or refused, as
  `--file=/etc/x` was.
- **rust-analyzer starts from no toolchain a project brings along.** Under rustup, a `rust-toolchain.toml` that names a
  folder decides which program runs in its place: Glut reads the file first, does not start the server then, and says
  so where the model asks it.

### For hosts that build on the library

- `permissions::command::Part` has `forms` (and `means()`), `Analysis` has `writes_by_name`: what a command does where
  its words say it otherwise, and the files it writes by naming them. Both are empty for a POSIX shell's commands.
- `glut::edits` holds the one rule by which an edit is made, for a surface that shows the change before.
- `glut::paths` writes and compares paths in one form on every system: `text`, `slashed`, `short`, `leads_away`,
  `is_same_name`, `is_within`, `folder` in place of a `Root`'s own `path`, and the trait `Real` for what lies in a
  project: `real` in place of `canonicalize`, `look` in place of `exists`, `is_dir` and `is_file` — neither follows a
  link to another machine on Windows; `opened` does, for a folder the owner named. `is_remote`, `is_elsewhere`,
  `named_in`, `stays_here` and `leads_elsewhere` tell a path or a link to another machine (`\\server\share`) before
  anything touches it, `is_read_otherwise` a name Windows opens as another (`GIT~1`, `.git::…`).
- `glut::inside::path` makes a full path into a run's folder relative, as a call's arguments are made.
- `glut::repository` reads a repository's folders, and its small files (`small`), from git's own files.
- What the systems do each in their own way has one place each: `ambient` (the owner's home and temporary folder), `own`
  (files and folders of the owner alone), `lock`, `group` (a command with all it started), `processes`, `wire` (the
  socket or pipe between Glut's windows) and, on Windows alone, `desktop` and `powershell`. A provider's key lies in
  Windows' Credential Manager there (`providers::secrets`).

## [0.4.1] — 2026-12-26

Security fixes for 0.4.0 and nothing else. The gaps are in every version before this one. Please update.

### Security

- **A command could open a folder of yours to the next session.** Commands write the package caches (`~/.npm`,
  `~/.cache`, `~/Library/Caches`, cargo's and rustup's), and on macOS one could put a link in the place of such a folder,
  or of cargo's lock beside them. The next session followed it: its commands wrote wherever it led, into your
  `~/Documents` or a start-up file of your shell. On Linux this took a folder of `sandbox.allowWrite` that lies in one a
  command writes. A place that is a link, or has one on its way, is no longer written, and Glut says so as the session
  begins; if the link is yours, name the folder it leads to in `sandbox.allowWrite`. To see whether one lies there:
  `ls -ld ~/.npm ~/.cache ~/Library/Caches ~/.cargo/registry ~/.cargo/git ~/.cargo/.package-cache ~/.rustup/tmp | grep ^l`
  names the links, and only those you made should be there.
- **A command could have Glut run a program of its choice** where a folder of the project lies on your `PATH`: with Glut
  started from an activated `.venv`, or by `npm run`. A `git` put there ran outside the sandbox before Glut's next
  change, and so could an editor you opened from Glut, a program your shell's start-up files call, or an MCP server named
  without a path. Glut takes none of these from a folder commands write any more, nor through a link into one. Your
  commands find their programs as before.
- **A folder Glut remembers is opened only as the folder it was.** A command could put a link in the place of a plan's
  folder, or of a kept session's, a loop's or a resumed run's, and whoever went on there worked where it led. Glut
  now says where it leads, and does not start.
- **A `.env` is one in any case**: `.ENV` and `prod.Env` were open to commands.

### Changed

- An MCP server named without a path does not start where the first program of that name lies in a folder commands
  write, such as the project's `.venv`: name it by its full path if it is the one you mean.
- A plan with a folder beside it that is reached through a link of your own says so and does not run: add the folder
  by where it really lies.

## [0.4.0] — 2026-12-26

This version closes gaps in the sandbox that every version before it has. Please update.

### Security

- **A command could have your own git run a program of its choice.** A repository made elsewhere and moved deep into
  `target/`, `node_modules/` or a virtualenv was not found by the check after the command; named in the index as a
  submodule is, it ran what its `config` says at the next `git status` in your project — yours, your editor's or Glut's
  own, outside the sandbox. In a helper's or an arena's copy, Glut's own git ran it as soon as it looked at what had
  changed. These folders are now searched whole, what the index names is looked at however full the folders are, and
  Glut's git looks into no repository the index names. This is in every version before this one. To see whether one lies
  in a project: `git ls-files --stage | grep ^160000` names the submodules, and only those you know should stand there.
- **A linked `.env` keeps its keys from commands.** Where `.env` is a link to a file of another name, macOS let a
  command read that file, and so did Linux where it lies outside the project. What such a link leads to is now closed as
  the `.env` itself, in the project and in your home folder; and no command writes what a linked `.claude`, `.vscode` or
  another protected name leads to.
- **What works in a copy writes nothing into your repository**, whatever `sandbox.allowWrite` opens: not a helper's
  commands, and now not your hooks and the language servers either, which run beside them. Your hooks there read your
  repository, but for its `.env` files and its git folder.
- **A card says when what it asks about happens in a subagent's own copy**, not in your folder.

### Added

- **Subagents work in the background.** Glut gives a subagent its task and goes on with you: you can write, ask or let
  it work meanwhile. What a subagent finds comes back by itself — into the answer under way, or, where none runs, Glut
  goes on with it on its own, those that come back together in one go. A quiet line under the input says how many are at
  work and whether one of them needs you; the Agents tab (⌃X A) shows them, `x` stops one, `X` or `/agents stop` all. ⎋
  stops the answer alone. Up to three work at once, more wait their turn; a question of theirs names who asks, and only
  that one waits for it. Whoever has nothing else to do still waits for the answer, until you write. What they use
  counts to the session and its `/budget`. A subagent's time stands still while it waits for your answer. Before Glut or
  a pane closes, or `/clear`, another session or a rewind ends one, Glut says who still works and what nobody read yet,
  and asks; a session opened again tells its model whom it lost. Such a subagent only reads: it runs tests and builds,
  but changes no file of yours. In an editor (`glut acp`) the answer stays open until they are back and Glut went on
  with what they found; the step that sent one shows its answer, and a stop ends them, unless your next message follows
  at once. `glut run`, plans, loops, the arena and models on your own machine wait for their subagents as they did.
- **Subagents that change files work in the background too**, each in a copy of the repository of its own, so several
  write at once and none gets in your way. Glut hears which files one changed and takes them over with `take_work`, as
  it does a helper's: your mode and your rules judge every file, a snapshot is taken before, and a conflict takes
  nothing. Its commands run in the sandbox alone, in the copy, and never read your repository; it has your mode and your
  "always" rules, but no MCP servers, no Keychain and no folders beside. The line under the input and the Agents tab say
  "in its own copy", and afterwards how many files are not taken yet; `/clear`, another session, a rewind and quitting
  name such work and ask before it goes. Without a git repository or a sandbox, in `glut run`, plans, loops, an editor
  and with models on your own machine such a subagent works within the turn, as before. What a Glut that ended all at
  once left behind goes after seven days with `glut clean`.
- **An answer suggested to the model's question.** Where the model ends its turn with a question, a reply stands grey in
  the empty field: `⇥` takes it, writing overwrites it, and `⏎` alone never sends it. The session's own model writes it
  beside the conversation, which holds nothing of it; it counts in the session's cost. Never for a card that asks for
  your approval. On with a provider; `/suggest off` ends it, `/suggest on` switches it on for a model on your machine.
- **`/cache compact on`: a long conversation is summarised in a pause.** Once the provider's cache ran out, the next
  message would read the whole conversation anew at full price. Glut then summarises its older part beforehand, from
  100,000 tokens or half the point where it compacts itself. The conversation stays whole until your next message. Off
  by default: it costs a call you may never use, and a summary keeps less than the whole.
- **`/spending`: what the month cost, every session together.** Glut writes down what each answer of a model costs — a
  turn's, a subagent's, a summary's, `glut run`'s, a plan's at night — and `/spending` shows the month's sum, the models
  it went to and the month before; `/spending 2026-11` shows another month. `/spending warn 20` tells you at 80 % of
  that sum and once it is reached, whichever window finds it first; it stops nothing, that is `/budget`'s. In the
  terminal and an editor, in the meter, and in the shell as `glut spending`. What a subscription pays stands there in
  tokens; models on this machine are not counted. It stays on this machine, in `~/.glut/spending`, and begins with this
  version.
- **Glut hears when a background command ends.** A build or a test run it left running (`run_in_background`) says so by
  itself: a quiet line for you — which command, and how it ended — and Glut goes on with it, before its next step or,
  where nothing runs, in a turn of its own. Before, it had to ask again and again, or you had to. Not after you stopped
  it: then it waits for your next message, as it does after ten such turns in a row. In an editor it learns of it with
  your next message.
- **Glut's model is told when a subagent is worth it**, where they work in the background: for what takes much reading
  for a short answer, a search over many files or a long check. Small things it does itself.
- **A file named by its full path works at once.** Many models write `/home/me/app/src/a.rs` where Glut's file tools
  take `src/a.rs`; Glut refused, and the call came again, a whole new file sometimes written twice. A full path into the
  working folder now counts as the relative one. Rules, questions and snapshots see that one, and outside the folder
  nothing changed.
- **`glut run --trajectory <file>`** writes the run as an ATIF trajectory, the format benchmarks on Harbor and their
  viewers read: every step with its thinking, calls, results and tokens, a subagent's inside its parent's. The file is
  kept up to date while the run works, so one ended by a time limit still has its steps.
- **`glut run --container`**: in a throwaway Linux container — a CI job, a benchmark's task — the container is the
  fence. Commands run without Glut's sandbox, and what would be asked about a command or a changed file runs unasked;
  web pages, servers' tools and subagents stay refused unless the mode or a rule allows them. Glut starts nothing by it
  on the machine itself, in Toolbx or Distrobox, or where a container engine can be reached. The model is told that
  nobody answers there and how to start a service that must outlive the run. What the flag gives up is in
  [docs/security.md](docs/security.md#a-container-as-the-fence).
- **For library users: `glut::spending`** keeps the books of what models cost by month: a `Model` given its `Books`
  (`Model::set_books`) writes every answer down; without them nothing is written.
- **For library users: `Toolbox::on_job_end` and `Toolbox::ended_jobs`** tell of background jobs that ended by
  themselves; a run tells its model of them before its next call, and `background::JOB_ENDED` begins a turn for one.
- **For library users: subagents can run beside the turn.** `RunConfig::background` takes a `glut::Background`, made
  with a `SubagentHost` of the host's: every `task` call the hooks and the gate let through then becomes a `Subagent`
  the host runs on a task of its own (`Subagent::run`), and the model goes on. Its answer joins the conversation before
  the next model call, past the owner's hooks and with its secrets masked; with `wait` the call returns with it, but
  lets go as soon as the owner writes. The host tells when the owner's own turn begins (`Background::owners_turn`: how
  many may start counts from there), asks what subagents spent that no `background::Ended` told yet
  (`Background::outstanding`, a `background::Spent`), and keeps `Background::kept` (`background::{Kept, Started}`) with
  the conversation, so that `Background::reopened` goes on with it. New beside them: `background::RETURNED` and
  `Inbox::arrived`; `background::told_in` and `runs_on_in` read a kept conversation back. Without it — `glut run`,
  plans, loops, local models — nothing changes. Such a subagent only reads in the folder: it is offered no tool that
  changes a file and none of an MCP server's, and its commands run in a sandbox that keeps the project as it is but for
  what a build fills (`target`, `node_modules/.cache` …), so tests and builds work. One that has to change files or call
  an MCP server gets `edits` and runs within the turn, unless the host has a copy for it (below), as does every one
  where commands run in no sandbox.
  `Tool::keeps_from_readers` is new, with an answer of its own for every tool there is.
- **For library users: a host may give a subagent that changes files a copy of the folder.** `SubagentHost::copies` says
  so (`false` unless a host says otherwise: nothing changes). Such a `Subagent` says `edits`, waits for its place with
  `placed`, runs with `run_in` in an `OwnCopy` (its folder, its sandbox, its own toolbox) and ends as `Worked::end` with
  the host's word on what it left; `fail` ends one no copy could be made for. `Gate::for_copy` is the gate for the copy:
  the session's rules, mode and "always" answers as they stand at each call; `Gate::asked_copy` tells a screen which
  copy an open question is about. `Toolbox::hide` now keeps a place from a command's writes too. In `glut_app`:
  `own_copy`, `beside::Untaken`, and `team::Agent::beside` for a surface whose sessions have subagents.
- **The word that a folder is gone reaches the model again**: a command whose folder was deleted runs in the project's,
  and the note on it was lost wherever a gate judged the command first.

### Fixed

- **A command that writes several files is held against your edit rules file by file**: a write Glut could not place
  (`> /tmp/a > src/x`) hid the ones behind it, a full path into the working folder was not compared at all, and in
  `auto` such a command could pass one of your ask rules. Deny and ask rules now hold for each.
- **Linux: commands start again in a project where `.env` or a protected name is a link**, and on systems where
  `crontab` is one (Alpine). bubblewrap mounts over no link, so Glut's sandbox started nothing there.
- **A folder a command closed (`chmod`) is opened again and looked into**, where Glut moved it away whole before. And on
  Linux a project with thousands of `.env` files says so instead of failing on every command.
- **Linux: `auto` knows Glut's own temporary files** and deletes them unasked, as on macOS: the released program could
  not tell when a file was made, and asked.
- **In an editor, the message after a stop is answered.** Whoever stopped an answer and wrote on got the next one
  stopped as well, before it began.
- **In an editor, what subagents use counts**: to the session's cost and its budget, as in the terminal.
- **`glut run` keeps to a moved home.** With `GLUT_HOME` set, it still read the settings, MCP servers, skills and rules
  of your own `~/.glut` and wrote its runs and snapshots there; `glut resume` and `glut undo` looked there too.
- **`glut run --base-url` takes an address that ends with its version** (`https://openrouter.ai/api/v1`), as providers
  write theirs, and one without, as before.
- **A message that begins with a path is a message**: `/app/data.csv holds …` was refused as an unknown command.
- **The undo brings back the whole folder, wherever Glut was started.** Started further down in it (`glut run --cwd ..`),
  Glut brought back only what lay below that place.
- **Linux: commands run in a helper's and in an arena model's copy.** None did: bubblewrap refused to cover the
  repository and its git folder both, and Glut showed an empty error. Where the sandbox starts no command, Glut now says
  what it said.
- **A copy that a command locked (`chflags uchg`) goes with its helper** or its arena on macOS, and `glut clean` no
  longer counts what it could not remove.

## [0.3.0] — 2026-12-25

### Added

- **vi's keys, far more of them** (`/vim`): text objects (`ciw`, `di"`, `ya(`, `dap`), `f F t T` with `;` and `,`, `%`,
  `gg G`, `W B E ge`, counts, `.` to do it again, `x r R ~ J D C Y s S`, `gu gU > <`, Visual mode by character and by
  line (`v V gv`), and undo and redo step by step — each checked against Neovim's own answer. What it has not, `:w`,
  `/word` or a macro, writes nothing into the message: Glut says that there is no command line. What is marked shows,
  and the mode stands in the footer. A paste, ⌥⌫ and a new line in Normal mode can be undone now, and ⇥ writes no space
  there.
- **`/mcp restart` and `/mcp allow`** in the terminal: a server started anew without a new session, and a project's
  server allowed from the prompt once its whole command was shown. `/mcp add` and `glut mcp add` take variables before
  the command (`KEY=value npx …`) and headers.
- **`/plugins add <owner/repo>`** in the terminal fetches a plugin and shows its offer; the Plugins tab lists the tools
  each plugin offers the model.
- **`glut schedule stop`**, `/schedule stop` and `s` in the Runs tab end a plan's run under way.
- **`/copy` in the terminal** puts the model's last answer on the clipboard as Markdown, as it wrote it — never the
  thinking, a tool's output or a note of Glut's; `/copy code` takes only its last code block, the fence lines off. A
  fence may be `~~~`, more than three backticks or one indented in a list, and one never closed runs to the answer's
  end. With no answer yet, or no code block in the last one, Glut says so and the clipboard stays as it was, and it
  copies while a turn runs.
- **`/budget` in the terminal** sets a limit for what a session may cost — `/budget 2` (or `$2`, `2.50`, `2,50`; a
  comma before exactly three digits such as `0,500` is refused) in money, `/budget 500k` or `/budget 5M` in tokens on
  a subscription or a model without a price, `/budget off` removes it. The limit counts the session's cost from its
  start (the footer shows it beside the cost, `$0.84 / $2`); reached, Glut stops before the model's next call (the
  last call may go a little over), says how much it was, answers a waiting request as unfinished and holds any other
  message for the owner, and goes on after `/budget <more>` and ⏎; without a higher limit the next message stays in
  the input. A limit set while a turn runs applies from the next message, and a turn the limit ended goes on with ⏎
  even once the limit is raised or gone; a spent budget keeps the cache from being kept warm. The smallest of the
  session's, a loop's and the owner's settings' holds; subagents, `/compact` and `/btw` count as far as they are in
  the session's cost; the limit is kept with the session and survives `/resume`, also in Glut's window and in
  an editor, while `/clear` and a fork from `/rewind` start without one. A loop, a helper or a background agent the
  session starts gets what is left of the limit as its own.

### Changed

- **The task list keeps up with the work.** A model deep in its work often ticked nothing off, whatever Glut reminded it
  of, and the plan beside the conversation stood still. Now Glut asks it beside the run how the list stands — the same
  conversation with one question at its end, so a provider that caches charges little — and ticks it off itself, eight
  steps after the last change and then every six, sooner when many files change, until the model writes its list again.
  A model that works on several items at once shows them all as under way. The work goes on undisturbed, and neither the
  question nor the answer enters the conversation. A model on your own machine answers one call at a time and would be
  held up, so there Glut asks once in a message, as before. What cannot be kept up says so: "not updated for 18 steps".
  `/nudge off` leaves the list to the model alone. (`ChatModel` has a new method with a default, `one_at_a_time`.)
- **`/vim` alone** offers on and off; it used to switch on only.
- **`auto` asks only what is worth a question.** It asked before every `rm -rf`, `git restore` or `git reset --hard`;
  now it looks at what would really go. What the snapshot taken just before holds, what a build makes again (`target/`,
  `node_modules/`, an ignored `dist/`) and what the session itself put into a temporary folder goes unasked. What no
  snapshot holds — a file `.gitignore` names, a large one — **is set aside first and comes back with the undo**, also
  where a plain `rm`, `cp`, `tee`, `>`, `>>` or `sed -i` over many files takes it, behind `find -exec` and `grep -rl … |
  xargs` as well, which nobody was asked about before, and what a `mv` takes from its place. What the command then left
  as it was is let go of again, so an undo leaves it alone. Glut's own `write_file` and `edit_file` do the same in every
  mode, and a `.env` that is written over comes back too. Still asked about is what cannot be set aside: a nested
  repository, more than there is room for, a file outside the folders, a `rm -r` whose path the words do not show; the
  card says what would be lost. Variables the command sets itself, `$(mktemp -d)`, `trap`, loops, `{a,b}` and `**` are
  read for what they are. Naming a protected path is no question any more, as the sandbox writes none of them whatever a
  command says — but for a repository's own `.git`, where only git itself goes unasked. A commit message, a
  here-document or a comment that merely mentions `rm -rf` or `git push` is read as the text it is. `pkill`, `chmod -R`,
  `git rebase`, `git branch -d` and a `git branch -D` whose commits another branch knows go unasked: the sandbox holds
  the first two, git's own log the others. `gem push`, `docker push`, `uv publish` and their like are asked as `npm
  publish` is, and so is `git prune`. `launchctl`, `crontab` and Glut's own owner commands are refused at once with what
  to do instead, since a yes could never have made them work in the sandbox. `git push`, publishing, GitHub, `sudo`,
  leaving the sandbox and the Keychain are asked as before. An allow rule of yours now covers its part of a chain
  (`cargo test && git tag -d v1`), and a question an "always" settled while it waited is not asked again.
- **A card says why Glut asks in your language**, in the terminal and in an editor, and so does the reason a folder is
  refused; before, both were English.
- **The terminal says what a step is about**: a row names the file, the search or the order in words, never as raw
  JSON, and under an edit stand its changed lines in colour. A card for a call without a target of its own — a task for
  a subagent, a tool of an MCP server or a plugin — shows what it would be given.
- **`⌃X` shows what may follow it** in the terminal, on a card over the input: every tab of the panel by its letter —
  now also the plan (L), the gate (G), the meter (M), the to-dos (D) and the keys (K) — and the keys for panes. The
  panel's tabs stand there with their whole names, on as many lines as that takes.
- **The terminal's panel opens in a narrow terminal too**: below 100 columns a tab lies over the conversation for as
  long as it has the keys. Before, Glut only said that there was too little room.
- **A sign-in's address opens only while you can read it** in the terminal: under a list, the help or a view `⏎` belongs
  to those, and the question waits until they are gone.
- **Commands that set something open a list** in the terminal when they are given without a word, the way it is now
  marked: `/thinking`, `/footer`, `/cache`, `/motion`, `/links`, `/images`, `/nudge`, `/reader`, `/notify` and `/vim`.
  `/theme light` offers the light ones. A list explains the chosen entry whole and is no taller than it has to be.
- **The terminal's help is sorted by topic** as long as nothing is searched for in it.
- **The terminal's welcome shows the newest version's highlights alone**, set in a block that is read with ease; `/news`
  shows those of every version. In a low window the news come before the figure, and count as seen only once they
  stood there. Its first start speaks your language to the last line.
- **Running text ends at 120 columns** in a very wide terminal; code and tables have the whole width.
- **`/resume` opens at once** with many long sessions: it reads the head of each file, and whole only those it lists.
- **The question before a language server starts says what it is for**.
- A step that failed has a mark of its own in the terminal (`✗`), and one at work a ring (`○`) that fills when it is
  done; before, only the colour told them apart.
- **The terminal's first start tries the key before it keeps it**, and says why a provider did not take it; a slip in
  the provider's name is asked about again instead of ending the program.
- An editor opened after Glut is found as you come back to the terminal, not only as Glut starts.
- What you save while your message is in your own editor (`⌃X E`) counts, however the editor ends; before, only a
  clean end did. What you typed there and did not save stays where Vim or Neovim laid it, and Glut says how to have it
  back. An editor that returns at once instead of waiting is said to be one, and its file stays for a week.
- `u` in the terminal's review takes the last rejection back.
- `/arena end` stops the models at work and closes the arena by itself once they rest; it had to be called twice.
- **A session deleted in the terminal takes its worktree along** where nothing lies in it and no other session works
  there; one that holds work stays, and Glut says where.
- **Where the sandbox keeps a folder in place, the model hears what holds it**: `web` cannot be moved while `web/.env`
  lies in it, and what to do instead. The system's own words were only `Operation not permitted`.
- **The terminal's plan stands as the model wrote it while Glut asks about it**, every character of it — a rendered one
  leaves out link addresses and definitions — and `y`, ⏎ and the numbers carry it out only once its end was on the
  screen; before, they turn the page.
- **Whoever types on without looking answers no card**: a key that says nothing to a card starts its 400 ms anew, in the
  terminal's cards of a server's form, a sign-in and the arena too. Characters that draw as nothing are named where Glut
  asks (`⟨U+200B⟩`).
- **⏎ in a field of a server's form sends nothing any more** but goes on to a line *Send* of its own, which takes it
  once it stood a moment: words typed on for Glut never leave for a server. What looks like a secret in your note on a
  plan is masked before the model reads it, and Glut says so.
- **The search through the sessions** (`/resume`, `/search`, `glut search`) finds what a conversation shows and nothing
  else: the texts Glut's tools were called with rather than their names and fields, no task lists, no summaries, no
  notes of Glut's to the model; an MCP server's tools are still found by name. `finder::CONTENT_FROM` is private now:
  ask `finder::enough`.
- In the terminal a rewind leaves the messages that wait, and its list names only those it can go back to; `/bg` starts
  its agent in the mode and the role of the pane it was asked in and takes its task at once (`/bg review the last commit
  as reviewer`); a pane whose role is gone only plans when it comes back, instead of doing more; `/quit` asks once more
  while the pane's own turn runs; another effort no longer empties the context's gauge.
- **A rewind cuts nothing it could not keep**: where the conversation as it was cannot be written down first, it stays
  whole and Glut says why; before, the rest was lost.
- **A kept session shows who said what**: another pane's or window's message stands as that one's, a command of yours as
  the command, what Glut told the model of your review as a note — in the terminal and an editor alike. For library
  users: `glut::compact::is_summary` is new, as are `glut_app::{spoken, review, rewind, pasted, source}`.
- **`/btw <name>`** with a session's name alone asks nothing any more but says what is missing.
- **Cleaning up leaves a session alone that has a worktree**, whatever its age, and a picture an open draft still needs.
- **`glut mcp add` takes a whole copied line** — `claude mcp add` and `add-json`, `codex mcp add … --url`, `gemini mcp
  add`, over several lines and with the prompt's `$` before it —, and refuses one with signs only a shell would act on
  or that Glut cannot take over whole. The last word on a server counts: one you switched off does not come back by a
  reconnect under way. A server whose program is not installed says which one is missing.
- **`/ide off`** closes the diffs Glut has open in the editor.
- **A long line of a change goes on after a blank or a sign**, not in the middle of a word.
- **In the terminal a skill runs by its own name** (`/deploy the site` for `/skill deploy the site`, where no command
  has the name), `/model <provider> <model>` switches both at once, a part of a model's name lists the models that hold
  it, and a command Glut does not know stays in the input to mend, where its text was lost.
- **A project is a git repository**: `/projects` gathers the sessions of a repository's subfolders and worktrees under
  its main folder, where each folder stood as a project of its own. A folder without git stays its own. A session keeps
  the project it was made in, also once its worktree or folder is gone; a helper's in a copy is its lead's project's.
  For library users: `glut_app::projects::Project` has the field `gone`, and `projects::listed` lists the projects
  whose folder is gone with the rest.
- **A session is open in one place at a time**: the terminal and an editor's session mark the one they have open, as two
  would write over each other's turns. Opened in a second terminal it goes on there as a copy, and an editor is told to
  close it there first; one that is open is neither deleted nor cleaned away. A session renamed or pinned keeps that in
  `~/.glut/session-marks.json`; a pinned one is never cleaned away. For library users: `glut_app::{held, marks, roster}`
  are new, and `glut_app::store`'s `Session` and `Head` have the fields `project` and `branch` (`Head` its `cost` too).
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
- **A change to a plugin counts from the next session on, in every open window**; before, from the next start of Glut.
  A running session keeps the plugins it began with.
- **Deleting a plan ends its run under way**, a run by hand (`glut schedule run`) takes the plan's own `PATH`, and a
  change of a plan's rules no longer puts off its next run. Two Gluts that write plans at the same time lose none.
- **`glut clean` counts `worktrees`**, the copies and worktrees below `~/.glut/worktrees`, as an item of its own; it
  removes none. `messages` is another: what was written in your editor and left behind, gone after a week.
- **For library users, new in this release**: `glut::permissions::Gate::hand_on`, `glut::starts_server`,
  `glut::providers::{change, signing_account}`, `glut::mcp::{line, missing_program}` and `glut::mcp::config::{add_whole,
  change, valid_name}`, `glut::planning::without_carried`, `glut::cli::plugin::{install_now, tool_lines, offered,
  in_words}`, `glut::plugins::{Stand, stand}`, `glut::hooks::{held_back, is_held_back}`, `glut::images::renew`,
  `glut::snapshot::recorded` and `glut::tools::Toolbox::running_jobs` (a tool of your own may answer `Tool::jobs`); in
  `glut_app` the modules `arena`, `bench`, `btw`, `clean`, `guides`, `key`, `login`, `mail`, `mcp`, `news`, `plan`,
  `plugins`, `requests`, `roles`, `schedule`, `scheduled`, `team`, `todos`, `version`, `watch` and `worktree`, most of
  them from the terminal UI, and the field `Launch::granted`. The arena runs through `glut_app::arena::run` and an
  editor is spoken to through `glut_app::ide::Link`, in every surface alike. `glut_app::reasons` says the
  gate's reasons in the owner's language. `glut::snapshot::restore_all` names in its second value what was set aside and
  did not come back, beside the folders.
- **A long command in an editor's question shows its tail too** (`glut acp`): head and tail, as the terminal's card cuts
  it, so nothing hides behind the cut. What a question shows and which press answers it is shared now: `glut_app::ask`
  (with `SETTLE`, the 400 ms), `glut_app::diff`, a line diff, and `glut_app::notify` are new, and so is
  `glut::planning::asked_as`. A permission too long for its key is cut in its middle now: its end
  says how far it goes.

### Fixed

- **An edit whose language server you refused no longer reads as refused**: it was made, and its step says so now, with
  the server beside it. The same for a command that was kept from one host.
- "Always" on a command that names a protected path (`cp x .cargo/config.toml`) was kept and then asked again each
  time; inside the sandbox, which writes no such path, it now holds.
- From a run's second step on, a snapshot recorded files over 2 MB and nested repositories it had rightly left out at
  the first, and a nested repository without a commit ended the snapshots of the run.
- The words for `auto` without a sandbox said only heavy commands are asked there; every command no rule allows is.
- **A helper in a copy of its own plays its lead's role**: the copy is no trusted folder and did not know a role of the
  project's, so the helper went on with every tool its mode gives. The role now goes along as the lead has it; where it
  cannot narrow the helper, the helper does not start and the lead hears so.
- **A lead closes no helper that holds words of yours**: `take_work` with `close` leaves it open and says so.
- **A message between agents that waits says why it does**: that something else was open there, instead of that the
  agents wrote to each other too often. One that waited behind a turn you stopped is shown at once. What Glut says of
  two agents changing the same file, or of a request nobody answers, reads in your language in the Team tab.
- **What you allowed for good can be taken back where it went along**: a helper, a loop or a session begun from another
  has its "always" too, but did not show it among what you allowed.
- **A worktree's branch of your own stays** when Glut removes the worktree, and one with files git ignores is not
  removed as unused. Taking work over names the files in conflict.
- **A session that ends lets go of what it started**: its background commands and MCP servers.
- **A plan's name keeps its umlauts readable** (`Prüfe Löhne` → `pruefe-loehne`).
- **A read-only `TODO.md` is not replaced** by a tick, and the terminal shows a kept session's plan once it is opened
  again.
- **A copy a helper left behind** — Glut ended all at once — no longer keeps the next one of its name from starting.
- **A message typed on while a question comes up answers nothing**: a key pressed before the question stood for 400 ms,
  held down, or saying nothing to it starts that time anew, so a letter in the middle of a word allows no command.
  Whoever reads the conversation block by block keeps the keys as well, where `j` goes on and would be a yes on the
  card: ⎋ ends the reading and leads to it.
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

### Security

- A stored MCP header no longer follows its server from `https` to `http`.
- **The arena keeps your folder before it takes a winner's changes**, says first what they delete, and stops where a
  file of yours stands in no commit and in no snapshot.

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
- **A script can no longer end Glut's process** by setting `Error.stackTraceLimit`; it and `prepareStackTrace` are
  fixed.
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

- **Plugins**: the tools of WebAssembly plugins in `~/.glut/plugins` are offered to the model as `plugin__<id>__<tool>`,
  called without a question in every mode — a rule `plugin__<id>` (or one tool) denies or asks. What a plugin does
  through Glut — a command, reading a file or a folder — goes the way of the model's own: the gate judges it (its
  question names the plugin), the sandbox holds it, hooks see it, the refusals count it, a snapshot comes first. `glut
  plugin add owner/repo` installs one after showing what it is and the rights it asks for; `list`, `update`, `back`,
  `remove`, `on`/`off`, `right` and `auto` manage them. Glut looks for their updates once a day as it does for its own
  (`/update off` stops both); one that asks for nothing more installs itself where you allowed it, the footer shows
  those that wait. `glut clean` counts them. The Plugins tab (⌃X P, `/plugins`) shows each plugin with its rights,
  updating by itself, one step back, its lasting allowances and its own page; an "always" on a plugin's card holds for
  that plugin alone, in the sessions you sit at, until the tab takes it back or the plugin's code changes — never wider
  than `prog sub *`, never for a heavy command. For library users: `permissions::Access` has a new variant, `Plugin` —
  an exhaustive `match` on it needs an arm; `permissions::AskRequest` has a new field, `plugin` (a struct literal needs
  it, `None` for every ask but a plugin's); the module `glut::plugins`, `permissions::as_plugin`/`plugin` and
  `setup::owner_plugins`/`add_plugins` are new. `cli::Command` has a new variant, `Plugin` (a `match` over it needs the
  arm); `plugins::root`, `FOLDER`, `note` and the shared host's `Plugins`, `Installed`, `Offer`, `Checked`, `LogSink`
  re-exported there are new. `glut clean --json` has a new item, `plugins`, before `other`.
  `permissions::Gate::with_plugin_allowances`, `setup::weigh_plugin_allowances`, `plugins::{ALLOWED, MAX_ALLOWED,
  allowed, keep_allowed, take_back_allowed, clear_allowed, page, handle}`, the re-exports `plugins::{Source, ui}` and
  the module `cli::plugin` (the functions `glut plugin` and the tab share) are new. `glut_tui::Launch` has two new
  fields, `plugins` and `plugin_allowances` (a struct literal needs them; `false` for both keeps a host as it was,
  `true` for the second only in a session its owner sits at). A plugin's command may name its time limit
  (`command.run(command, timeout-secs)`, 120 s where none, at most 600 s, as the model's); `glut plugin wit <folder>`
  writes the interface a plugin is built against. The first plugin, `axiomata-labs/glut-test-summary`, runs a project's
  tests through Glut and hands the model only what failed; the template `axiomata-labs/axiomata-plugin-template` has a
  folder `glut/`. `plugins::Host::run` and `plugins::Asked::Run` carry the time limit (`Option<u32>`); a plugin built
  against the interface before it must be built again. `plugins::call_tool` takes the plugins as `&Arc<Plugins>` (it
  reads a plugin's rights again before each call into Glut). Lasting allowances are bound to the plugin's code: a file
  an earlier build wrote holds none. An update from a folder always asks first.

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
- **A lead and its helpers**: a session the owner started can lead — `start_helpers` starts helpers in the background,
  each with a role, a model, its first task (a request whose answer comes back), in the lead's folder or in a copy of
  the repository of its own (which reads nothing of the lead's repository); `take_work` brings a helper's work over from
  its copy, checked as an arena's winner is, every file judged as an edit of the lead's folder with a snapshot before,
  uncommitted, and closes it. A helper has its lead's mode and "always" rules, plays its lead's role if it has one, and
  starts no helpers; one in a copy gets no MCP server, no folder beside it and no Keychain, and runs only where the
  sandbox does. Build mode asks once for the whole team, auto starts it, ask and plan mode only propose; past six agents
  in the background the owner decides.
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

[0.7.0]: https://github.com/axiomata-labs/glut/releases/tag/v0.7.0
[0.6.2]: https://github.com/axiomata-labs/glut/releases/tag/v0.6.2
[0.6.1]: https://github.com/axiomata-labs/glut/releases/tag/v0.6.1
[0.6.0]: https://github.com/axiomata-labs/glut/releases/tag/v0.6.0
[0.5.0]: https://github.com/axiomata-labs/glut/releases/tag/v0.5.0
[0.4.1]: https://github.com/axiomata-labs/glut/releases/tag/v0.4.1
[0.4.0]: https://github.com/axiomata-labs/glut/releases/tag/v0.4.0
[0.3.0]: https://github.com/axiomata-labs/glut/releases/tag/v0.3.0
[0.2.2]: https://github.com/axiomata-labs/glut/releases/tag/v0.2.2
[0.2.1]: https://github.com/axiomata-labs/glut/releases/tag/v0.2.1
[0.2.0]: https://github.com/axiomata-labs/glut/releases/tag/v0.2.0
[0.1.2]: https://github.com/axiomata-labs/glut/releases/tag/v0.1.2
[0.1.1]: https://github.com/axiomata-labs/glut/releases/tag/v0.1.1
[0.1.0]: https://github.com/axiomata-labs/glut/releases/tag/v0.1.0
