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
- **The window shows the work, not only the words**: every step stands under its answer as a row that says what it did
  and to what — read, edit, run, search, an MCP server's tool by the server's name — and unfolds to the whole command
  and what came back, both to copy. The model's thinking folds away; a subagent's own steps, model calls and answer lie
  inside its step; a host a command was kept from, a refusal's reason and secrets Glut hid are said beside it. Over the
  field stand the task list and what the turn does right now, for how long and with how many tokens. Everything
  unfolds by the keyboard and speaks to a screen reader.
- **The window takes commands**: `/` in the field lists them with what each does, `@` the project's files, and what a
  command still wants stands pale behind it. `/help`, `/model`, `/provider`, `/effort`, `/theme` and the like answer
  with a list to click; `/compact`, `/handoff`, `/init`, `/skill`, `/export`, `/memory`, `/gate`, `/secrets`,
  `/sandbox`, `/trust` and more work as in the terminal, and one the window does not have yet says that the terminal
  does. While Glut works, ⏎ gives a message to the turn under way and ⇥ queues it for after; what waits stands over the
  field, to take back or drop, and after a stop it goes on only by your word (⏎ in the empty field, or its key); what
  waits behind another model, or a list to pick one from, waits until it is there. ↑ and ↓ bring back what you sent. A
  message that looks like it holds a secret is asked about first: send it masked (⏎), as it is, or edit it; one a hook
  refuses stands in the field again. Quitting asks first while an agent works or something you wrote was not sent. A
  turn that ends while the window is not in front says so (`/notify`).
- **The window asks before Glut acts**: a question of the gate stands on a card over the input — the tool, its target
  (head and tail of a long one), why Glut asks, and the answers as keys to click or press, as in the terminal — with the
  change an edit would make, or the whole plan, in Details beside it, or on the card itself in a narrow window. Nothing
  answers in the card's first 400 ms, nor a held key, nor words typed on without looking, nor the click that brings the
  window forward; a yes counts only once the question and what it is about were seen to their end; a question in a
  window behind others says so by a system notification (as `/notify` has it), which names the project and the kind of
  question, never the command. A change of line ends, tabs or characters that draw as nothing is marked in the change, a
  long line goes on below, what did not change unfolds, a rename shows every file it touches, and where no change can be
  shown the card says so. A command with the Keychain open or outside the sandbox stands whole under a warning. A plan
  is carried out in the mode you pick, or goes back with a note; a server's form is filled in on the card, its page
  opened by a key of its own; the model for an agent or a skill is searched for. A project whose own `.glut/` brings
  rules, skills or commands is asked about before its session starts: trust it, open it without, or go back.
- **Pictures and your own commands in the window**: the plus, ⌘V or a drop onto the window puts pictures over the field,
  each with a small view and a key to take it off; other files go in as their path. `!cargo test` runs a command of
  yours outside the sandbox and Glut reads what came back; `!!` keeps it to yourself. What it
  printed stands under its line, where a key stops it while it runs.
- **The changes on a page of their own** (⌘2, `/diff`, `/steps`): what the last turn or the whole session changed, file
  by file, each with its lines that came and went. A part, or a whole file, goes back with a key and a word why; a
  comment stands under the change it is about; Glut reads both with your next message, or at once by the key below. What
  went back can be undone, part after part, and undoing it loses nothing you did since. A file you went over is marked
  seen until it changes again. The single steps stand under the files: what each changed, and the files back to before
  it, asked first. While Glut or a command of yours works nothing goes back, nor where a file is no longer what the page
  shows.
- **Going back in the window** (`/rewind`, ⎋⎋, or the key at your message): the conversation and the files, one of the
  two, or a new session from there. The message stands in the field again with its pictures; what is cut off stays as a
  session of its own, which asks for its files when you open it.
- **A side question in the window** (`/btw <question>`, `/btw <name> <question>` for another session): answered in a
  card over the field from what the session knows, with no tool, while what runs goes on undisturbed. One that would need a
  tool can be asked as a message with one key.
- **The arena in the window** (⌘4, `/arena`): two to four models do one task, each in a copy of the repository that
  only it can write. Their work goes on side by side with what each costs; your check runs over all of them; you read
  their changes, take one over checked, or none, and may have a model judge them after. One key puts your folder back
  to how it was before, and another may be taken. The test bench's tasks are listed, run and tallied there too.
- **The editor beside the window** (`/ide`): VS Code, Cursor, a JetBrains IDE or Neovim with Glut's plugin tells the
  session you look at which file and lines you have before you, and an edit Glut asks about opens there as a diff that
  answers that one question — as in the terminal.
- **Folders beside the project, picked in the window** (`/folder`): a list with a key to add one through the system's
  own dialog and one to take each off again.
- **The provider's cache in the window** (`/cache`, and a card on the providers' page): whether a resting session is
  read now and then so that the next turn stays cheap, for how long and what that costs.
- **Storage and *About Glut* in the window's settings**: what Glut keeps in `~/.glut`, kind by kind with its size and
  how long it stays; clean at once, with the number of sessions named before any goes. *About Glut* says whether there
  is a newer one and how to get it, what is new in this one, and whether Glut looks at all.
- **Search in the window**: the field over the sessions finds what was said in them, not only their names, in every
  project, and shows the words where they stand; a click opens the session at them. ⌘F searches the conversation: it
  begins at the newest place, ⏎ goes on up and ⇧⏎ back down, ⌘G and ⇧⌘G do so from anywhere, a step or thought that
  holds the place unfolds for it and folds again as you go on, and the search goes along while Glut works. ⇧⌘F searches
  all sessions.
- **The overview beside the conversation** (⌥⌘B, `/panel`): five tabs for what a session holds besides its words.
  *Plan*: the plan with whether you took it, and the task list. *To-dos*: the project's `TODO.md`, to tick, to add to
  and to clear of what is done; a file changed meanwhile is never written over. *Agents*: every subagent of the session
  with what it does right now — a click shows its order, its steps and its answer, a key stops it alone. *Permissions*:
  the mode, the sandbox, how near the refusals are to ending the turn, what you allowed from now on — each to take back
  —, the hosts reached and refused, and the last judgements with their reasons. *Usage*: how full the context is and
  where Glut will compact it, tokens, cost, what short outputs spared, the turns and the tools. `/plan`, `/todo`,
  `/agents`, `/gate` and `/meter` open their tab, a click on the context or the cost in the pill the last. In a narrow
  window it stands in the conversation's place, until you leave it or Glut asks something. A to-do you tick stays where
  it is until you go on; a question that comes while you write one leaves the field under your hands.
- **Several sessions at once in the window**: leave a session at work for another, and its agent goes on. A sign at its
  name — and at its project's, where that is folded — says whether it works, waits for you, is done or stopped early;
  the pill counts them, and a click on it goes to the one that wants you most. A question of a session you do not see is
  never put over the one you do: a short notice leads there, and its card stands anew once you look. ⌃⇥ and ⇧⌃⇥ go
  through the running sessions, *Stop* in a session's menu calls its work off. `/bg <message>` begins a new session
  behind the window, `/show` lists those there or goes to one by name. *End* in a session's menu, `/close` for the one
  you see or `/close <name>` ends one: at once where nothing goes with it, else asked first — a turn, a command its
  agent left running, a message that waits, a note you began. One that rests for ten minutes ends by itself and stays in
  the list. Quitting says how many are still at work.
- **Several sessions in sight in the window** (`/split`, ⌘D beside, ⇧⌘D below): up to seven stand side by side and under
  one another, each under its name with how it stands, and go on where you see them. A click into one, or ⌥⌘ and an
  arrow, gives it the keys; every one stays in its place, the widths and heights you gave too, and what you were writing
  stays with the session it was for. *Open beside* and *Open below* in a session's menu, `/split <name>`, `/split here`
  or `/split tree [branch]`, each `as <role>`, say which one comes, `/swap` trades places, the × takes one away — it
  goes on behind the window — and `/split off` leaves only the one with the keys. One that only starts goes on starting
  while you write in its neighbour, and a file let go over one is given to that one. What stood together when you closed
  the window is offered at the next start, and comes back to where it stood.
- **The window by its keys**: ⌘R reads the conversation block by block — ↑ and ↓ go on, ⏎ folds a step, a thought or a
  list, `c` copies the block, `/` searches, ⎋ is back at the message —, ⌘U folds or unfolds every step and ⌘T every
  thought at once, ⇧⇥ takes the next mode, Page Up and Page Down scroll while you write, ⌥⌘1 to ⌥⌘5 open a tab of the
  overview, go into it at the second press and fold it at the third, and ⌘O opens another project. ⌘W closes another
  page first, then takes the session with the keys out of sight where several stand together, and closes the window
  last. A letter typed after a click anywhere in the conversation goes on in the message. ⌘/ shows every key there is
  (Settings → *Keys*, or the new *Help* menu). On Linux they lie on `Alt` and `Ctrl`, as that page says.
- **The message in your own editor, from the window too** (⇧⌘E, `Alt+E` on Linux, *Edit* menu): it opens in the editor
  picked under Settings → *Writing* or with `/editor` — nvim and the like in the terminal you pick there — and stands in
  the field again once you save and close it, in the session it was for, wherever the window is by then. Until then a
  line over the field says where it is, with a key to go on without it. What you save there counts, however the editor
  ends — its terminal closed, an error. What you typed there and
  did not save stays where Vim or Neovim laid it, and Glut says how to have it back. An editor that returns at once
  instead of waiting is said to be one, and its file stays for a week; one saved a little after its program returned
  comes into the field all the same.
- **Escape stops Glut in the window**, as in the terminal: first it closes what lies over the message — a list, the
  search, a side question —, the next one stops the turn, wherever the keys are. Held down it does but one thing.
- **The window's sessions work together**: their agents write to each other, ask and answer, as in the terminal, and
  with those of other Glut windows. What another agent writes stands in the conversation under its session's name, never
  as yours, in an export too. A message from a session that may less than the one it goes to waits on a card for you:
  let it in, or drop it. An agent may begin helpers, each behind the window, in a copy of the repository if it wants,
  whose work it takes over checked; a session ends with its helpers, asked first. `/send` has the session you see pass
  on a message or its plan, `/role` gives it a role, `/bg <message> as <role>` a new one, `/name` and `/sessions` say
  what this window is called for others and whether they may reach it. The overview's Agents tab lists who works beside,
  with a key to write to each, and what went between them.
- **A session in a git worktree of its own, in the window**: *New session in its own worktree* (⇧⌘N, or a project's
  menu) and `/bg --tree <message>` begin one on a branch of its own, below `~/.glut`, so that what it changes is in
  nobody's way. A session's menu takes its commits over into the project's folder, begins another session beside it, or
  deletes the worktree — saying first what lies in it, and asking the agent to commit where something is not. Ending a
  session keeps its worktree; a new one nobody wrote in takes it along.
- **Loops in the window** (`/loop 10m run the tests`): a session behind the window does the task again and again, the
  interval counted from a round's end, with what the session it was begun from may do. A sign at its name and a line
  over its field say which round it is, when the next begins and what it cost; *End loop* stands beside it, `/loop` lists
  them all, `/loop rounds|budget|tokens` sets where one ends. With `fresh` every round has a session of its own, with
  `notify` each one is told. Quitting asks first.
- **Schedules in the window** (⌘3): what `glut schedule` and the terminal's Runs tab do, on a page of its own. A plan
  is written or changed in a form — the task, the folder, when, the mode, the model, the budget and the time limit —
  and says when it runs next; paused, run now, stopped and deleted from there, `/schedule add <when> <task>` begins one
  with what you typed. Its runs stand under it with what each cost and what it was refused; *Allow from now on …* on
  such a refusal shows every rule whole before it becomes the plan's. A plan changed elsewhere meanwhile is never
  written over, and quitting asks about one half written.
- **MCP servers in the window's settings**: every server with how it stands and how many tools it has; added by its
  address or its command line — with its variables and headers —, changed, tried again, signed in to in the browser or
  with a token, signed out of, removed. A project's own server starts only once you read its whole command and said
  yes, and a change of it asks again. What you change reaches every open session. `/mcp` opens it.
- **Plugins in the window's settings**: installed from GitHub, an address or a folder once you read what one asks for,
  switched, updated, set back to the version before, removed, each right given or taken back by itself. A plugin's own
  page is drawn with the window's controls, inside a frame that says whose words these are. `/plugins`, `/plugins add
  <owner/repo>`.
- **The language in the window's settings**, as `/language` has it, for the open window at once.
- **A link in an answer opens after you saw where it leads**: the window shows the host and the whole address first, and
  opens web pages alone.
- **Your providers in the window**: the first time, it asks which model Glut should work with — your ChatGPT plan, a
  key, Ollama on this computer, or a server of your own — and your session begins once that is settled. The settings
  list your providers with the model each starts with and where its key comes from; from there, or by `/provider add`,
  `/provider key` and `/login`, you add one, change its key, sign in or out, try it out or remove it. A key is checked
  with its provider before it is kept, and one that is refused is kept only if you say so. A sign-in shows the address
  first and opens the browser on your key alone. The models are searched by typing (`/model`, or the model in the pill
  at the foot): with price and context, sorted by ⌃S, the free ones alone by ⌃F, and a name no list has is taken as
  you wrote it.
- **One look for what stands beside a page**: the sessions, the changed files, the schedules, the arena's models and the
  settings' sections stand on a ground of their own, in named groups, each with a round sign as in the rail; the one
  shown lies on it as a card, and ↑ and ↓ go from row to row. The overview's parts stand on cards too. A new session
  begins with a card that names its project, folder and branch and the first keys, and a page with nothing to show says
  so on one.
- **The window's settings**, in two panels: the sections at the left, the chosen one's settings at the right. The theme
  — Paper, Graphite, or whichever your system shows — and, on macOS, the glass, through which the desktop shows blurred;
  the typeface and the size of the interface, and apart from them those of what you read and write — the conversation, a
  change, the field — with a typeface for code, each picked from what your system has and shown in a sample. ⌘+, ⌘− and
  ⌘0 size what you read from any page. All of it holds at once; in a window too small for the size you chose the words
  stand as large as it holds, and a typeface no longer installed is named and stood in for. The window opens as it was
  closed: that, the folded rail and the window's size and place are kept in `~/.glut/gui.json`, which is never written
  over where it cannot be read — the settings say so and set it aside when you ask. Settings stand apart at the rail's
  foot.
- **The window as a macOS app, from the checkout**: `scripts/build-app.sh --install` puts `Glut.app` with its icon into
  `/Applications`. Started from there it takes the login shell's `PATH`, so Glut finds what your terminal finds.
- **Projects and their sessions in the window**: a panel beside the conversation lists every project — pinned ones
  first, then the one worked in last — and under the open one its sessions, pinned first, then today, yesterday, this
  week, last week and by month; each part folds, and the window keeps how you left it. The arrow before another project
  shows its sessions, a click on its name opens it with a new one, kept from its first message on; the window opens the
  project open last. *New project …* picks a folder; a project's menu starts a session, pins it, shows its folder or
  takes it off the list by Undo. The search looks through every project, and what it finds in one folds away by the same
  arrow. A project or part that is folded shows the sign of the session in it that wants you most. Rename, pin or delete
  a session by its menu, the bin on its row or ⇧⌘⌫, a whole part by its menu; a deleted one comes back by Undo, and none
  open elsewhere or pinned goes with a part. Changing the session leaves the agent at work: it goes on behind the
  window. A project whose folder is gone says so quietly, its sessions can be read; a session whose worktree is gone
  goes on in the project's main folder, one open elsewhere can be read or gone on with as a copy. ⌘B folds the panel,
  which folds by itself in a narrow window.
- **The window has a menu bar and keys**: ⌘1 and ⌘2 for the pages, ⌘, for the settings, ⌘N for a new session, ⌘W, ⌘M,
  ⌘H and ⌘Q as everywhere (Ctrl for the window's own on Linux). The pill leaves out the less important on a narrow page,
  and a cut name stands whole in its tip.
- **The conversation in the window keeps your place**: what you read stays where it is while Glut writes on, a key
  brings you to the end, and a message you send goes there by itself. Changes are shown with line numbers, the words
  that changed marked, unchanged lines folded; a change on a card is as tall as it is, up to what the window holds, and
  says what it leaves out.
- **What you agree to is read to its end first**: where a dialog shows more than fits — a plan's new rules, a server's
  command, a plugin's rights — its *Yes* reads *Read on* until the last line was in sight. On a card a jump by the wheel
  or the scrollbar over a piece leaves that piece unread; ↓ goes on where the reading stopped.
- **What 0.4.0 brought to the terminal, in the window too**: the line of subagents at work stands over the field and
  leads to the overview's Agents tab, which stops one or all, and a session you leave meanwhile goes on with what comes
  back; `/spending`, `/suggest` and `/cache compact on` work there too, the last also as a switch in the settings.
- **`/copy` and `/budget` in the window**, as in the terminal: the pill at its foot shows what is spent of the session's
  limit, the overview's Usage tab names it, and a message at a spent budget stays in the field. Where Glut ended a turn
  before the model was done — at the step limit, at the budget, or for a model that repeated itself — a line over the
  field says so, with *Go on*, or *Raise the limit* first; ⏎ in the empty field goes on too.
- **A file beside the conversation, in the window**: click the path in a step, or a link of the model's that names a
  file (`src/upload.rs:42`, `#L10-L20`), and it stands at the right with its line numbers and colours, at the lines that
  are meant — for an edit, where it wrote. It follows what an agent or you change in it; Escape closes it again. A key
  copies it, another opens it in your own editor at the line you are at, as ⏎ on a line does; ⌘F searches in it. A file
  an answer names in code (`src/upload.rs`) is there to click too. Only files in the session's folders are shown, up to
  2 MB, and nothing the system would start.
- **Pictures large in the window**: a click on one fills the window with it; ← and → go through all of the session, and
  it zooms in, out, and to its own size.

### Fixed

- **"Yesterday" is the day before today** in the lists of projects, sessions and plans: it was said of anything up to 48
  hours old, also of what lay two days back in the calendar.
- **No hint over an open menu in the window**, and a long hint wraps inside its box (Schimmer 0.4.1).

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
