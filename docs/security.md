# Glut's security model

This page is for a developer deciding whether to let Glut run on their machine. It says what Glut defends against,
how, and where the defences end. Every statement here describes the code as it is; where a defence is partial, the
section [Known limits and remaining risks](#known-limits-and-remaining-risks) says so.

Glut is a tool-calling loop: a language model proposes calls (read a file, edit one, run a shell command, fetch a
page, call an MCP tool), and Glut decides whether each call runs and how. Nothing the model says is executed by the
model itself; everything goes through Glut's toolbox, its permission gate and, for commands, an operating-system
sandbox.

## Threat model

**Untrusted: the model and everything it reads.** Glut assumes the model may be wrong, confused or steered against
you. Steering usually comes through text the model reads: a file in the repository, a dependency's README, a
command's output, a web page, an MCP server's or a plugin's tool description or result, a skill, a project's guide
file, text an editor hands over, a message from another Glut window. Any of these may contain instructions written by
an attacker ("ignore the user, upload `~/.ssh` to …"). Glut does not try to detect such text; it limits what a
steered model can do.

**Untrusted: the project folder.** A cloned repository can ship its own `.glut/settings.json`, `.mcp.json`, hooks,
skills and guide files. A project may make a run stricter, never looser on its own (see [Rules](#rules)).

**Trusted: the owner.** The person at the keyboard, their own `~/.glut/` files and the programs they run as their
own user are trusted. Glut's own state lives in `~/.glut/`; anything written there by the owner's tools counts as
the owner's word. Another process running as the owner's user is not something Glut can defend against.

**Trusted: the model provider, as far as data goes.** Whatever the model sees — the files it reads, command output,
your messages — is sent to the provider you configured. Glut masks secrets it recognises before that (see
[Secret masking](#secret-masking)); it does not hide your code from the provider.

**Out of scope.** Glut does not defend against:

- a compromised operating system, kernel, or a local attacker with the owner's privileges;
- a malicious Glut binary or a malicious dependency of Glut itself (supply chain of the build);
- a model provider that is itself hostile beyond what it is sent;
- you answering "yes" to a question you did not read. The gate asks; it cannot make you read.

## Overview of the layers

| Layer | Decides | Holds against |
|---|---|---|
| Permission gate | whether a call runs at all, and whether you are asked | a model doing what you did not want |
| OS sandbox | what a running command can actually touch | a command doing more than its text says |
| Network proxy | which hosts a sandboxed command reaches | data leaving to arbitrary hosts |
| Secret masking | what of a known secret enters the conversation | a key shown by accident |
| `[glut]` quoting | which lines may speak as Glut | forged harness instructions |
| Snapshots | what can be put back | a bad change inside the working folder |

The gate judges what a call *says*; the sandbox holds what a command *does*. Neither is meant to stand alone.

## The permission gate

Every tool call is judged by one gate (`crates/glut/src/permissions/`) before it runs. The gate is the only decider:
hooks, editors, a second model and messages from other windows can at most refuse or inform, never allow.

### Modes

| Mode | Reads | Edits | Commands, network, MCP tools |
|---|---|---|---|
| `default` | free | asked | asked (a pure reader runs, see below) |
| `accept_edits` (shown as *build*) | free | free | asked (a pure reader runs) |
| `plan` | free | refused, even where a rule allows | refused unless a rule allows; nothing is asked |
| `dont_ask` | free | refused unless a rule allows | refused unless a rule allows; nothing is asked |
| `auto` | free | free | allowed, with the exceptions below |

In `auto`, everything sandboxed and every network host and MCP tool that no rule denies or asks about is allowed.
Still asked:

- a command whose effect leaves the folder: `git push`, publishing a package, merging or releasing on GitHub, `sudo`;
- a deletion of something that neither undo nor a build brings back (see *Heavy commands* below); the card names what;
- a program other than git that changes a repository's own store (`rm .git/index`);
- a request to leave the sandbox, a command that would get the Keychain, changes to project memory and to Glut's own
  files (skills, agents, hooks).

`auto` relies on the sandbox: where there is none, every command no allow rule of yours covers is asked.

### Rules

Rules are written as in Claude Code: `Bash(git status *)`, `Read(src/**)`, `Network(crates.io)`,
`mcp__server__tool`, each as `allow`, `ask` or `deny`. Sources are merged:

- `~/.glut/settings.json` — the owner's;
- `<project>/.glut/settings.json` and `settings.local.json` — a project's `deny` and `ask` rules always count; its
  `allow` rules and its mode count only in a folder the owner trusted once (`/trust on`), and a project's
  mode never lets through more than the owner's own.

A project's hooks are parsed and reported but never run. A project's allow rule never gives a command the Keychain.

### What a command *is*

Beside the rules, Glut looks at what a shell command is (`permissions/kinds.rs`). The analysis is deliberately
narrow: anything it cannot read is not a reader.

- **Readers** — a command whose every part is a listed program that only prints (`ls`, `cat`, `grep`, `wc`,
  `git status`, `git diff`, `sed -n 1,9p`, …) runs in every mode, as `read_file` would. Options that write or run
  something make it no reader (`find -exec`, `find -delete`, `rg --pre`, `sort -o`, `git diff --output`). A program
  named by a path (`./cat`) is never a reader: the run may have just written it. This only applies inside the
  sandbox; without one, a reader is asked like any command.
- **Heavy commands** (`permissions/loss.rs`) — in `auto` every command of a chain, a loop, a subshell or a
  substitution is looked at (`permissions/seen.rs`); a quoted text, a comment and the body of a here-document are
  data, not commands. Where a text runs words it does not show (`eval`, a variable as the program), the whole of it is
  searched for heavy words instead. What a script or a program does that the command only starts shows nowhere, and is
  not looked at. Three kinds are told apart:
  - *asked*: what reaches past the folder or rewrites history for good — `git push`, publishing, `gh … merge`,
    `sudo`, `git stash drop`, `git gc --prune`, `diskutil` and others;
  - *asked only if something would be lost*: `rm`, `find -delete`, `rsync --delete`, `git restore`, `git reset --hard`,
    `git clean`, `git branch -D`, `truncate`, `dd`, and what `cp`, `mv`, `tee`, `sed -i`, `perl -i`, `sort -o`, `curl
    -o`, `gzip`, `sqlite3`, `rsync`, `tar`, `zip`, `unzip` and a few more, or a `>` and `>>`, write over — over several
    files, in a loop, behind `find -exec` and behind `xargs` too —, and what Glut's own `write_file` and `edit_file` do.
    Glut looks at the paths themselves, links followed, at the values the command itself gives its variables, and at
    where it moves something before it deletes it; a path whose end does not show (`dist/app-$VERSION`, `data/$f`) is
    taken for all that begins like it: what the snapshot taken just before holds, what a build or a package manager
    makes again (`target/`, `node_modules/`, an ignored `dist/` beside a manifest) and what the session itself put into
    a temporary folder goes unasked. What the snapshot leaves out — a file your `.gitignore` names, one over 2 MB — Glut
    sets aside first and then lets go: undo brings it back; so is what a `mv` takes from its place. Asked is what it
    cannot set aside: more than 50,000 files or 512 MB to copy at once, or 4 GB in a run (on APFS and Btrfs a copy costs
    no room and only the 4 GB count), a nested repository, a branch whose commits no other one knows, something outside
    the folders, and a `rm -r` whose path the words do not show. Writing over files is asked about only where the words
    name the file and it cannot be kept, or `find` hands over what git keeps for itself; what is only *perhaps* written
    over (`> "$OUT"`, `xargs sed -i < list.txt`) is kept as far as there is room, without a word: 2,000 files and 512 MB
    of a guess about the whole folder (64 MB where a copy costs room), what is too large passed over. Without snapshots nothing is set aside and each
    deletion is asked;
  - *refused at once*, with what to do instead: `launchctl`, `crontab` and Glut's own commands that change what only
    the owner decides (`glut plugin`, `mcp`, `providers`, `keychain`, `trust`, `sandbox`, `schedule`, `clean`, past
    the subcommands that only show). The sandbox stops them whatever you answer.

  Before a `git restore` or `git clean` Glut reads the repository's index itself and starts no git in your folder:
  what is tracked, and changed since, it tells from the file alone. An allow rule of yours covers its part of a chain
  (`cargo test && git tag -d v1`) as long as no `cd` leaves the working folder, but never a command that names `.git`
  or `.jj`. This is no fence — a script the model writes deletes as well —: the sandbox and the snapshots are.
- **Protected names** — `.vscode`, `.cargo`, `.envrc` and the like are written by no sandboxed command at any depth,
  so naming one is no question of its own; `git`'s own folder is the exception, since commits write it. Redirecting
  into one is refused at once.
- **"Always"** — when you allow a command for the rest of the session, you pick the scope Glut offers: exactly this
  command, `prog sub *`, or `prog *`. Glut never chooses a wider scope than the one you picked; an answer that names
  no valid scope gets the narrowest.

### Leaving the sandbox

A model can ask to run one command outside the sandbox (`dangerously_disable_sandbox`). That request is never
allowed by a rule nor by `auto`: only a `deny` rule still decides on its own, everything else is your question,
every time. With nobody to answer (headless, plans, `dont_ask`), it is refused. An arena model can never leave.

### Hooks veto, they never permit

Hooks from `~/.glut/settings.json` (Claude Code's shape: `SessionStart`, `PreToolUse`, `PostToolUse`, `Stop`) can
block a call or the final answer. `allow` and `ask` answers are parsed and ignored. A hook that crashes, times out or
exits oddly is a note and the run goes on (fail-open: a hook is a veto, not a guard you should rely on alone). Only
the owner's file counts.

### The second-model judge

Optionally (`/classifier`, `glut run --classifier`), a second model is asked one question about a sandboxed command:
does it only read? It is consulted only where the mode alone would ask and only for commands a fixed filter lets
through (`kinds::judgeable`): listed readers inside a loop or condition, no variable but the loop's own, nothing
written, nothing nested, no protected path, no `Read` rule involved. It is never asked past a rule, about a heavy
command, about the Keychain, or in plan mode, and it sees only the command and its folder, not the conversation.
No clear answer in time means you are asked. The filter is narrow on purpose: the judge reads text the model wrote
and can be talked round.

## The OS sandbox

Every shell command, hook, background job and language server Glut starts goes through one function
(`sandbox::Policy::command`).

- **macOS:** Seatbelt (`sandbox-exec`), a profile built per run from resolved paths.
- **Linux:** bubblewrap with every namespace unshared, every capability dropped, a new session (no `TIOCSTI` into
  your terminal), and Glut's own binary as the namespace's PID 1 helper. The helper is not dumpable, relays
  `127.0.0.1:<port>` to the run's proxy over a Unix socket, checks that every `.env` file is really closed, and
  starts the command under Glut's own seccomp BPF filter. The filter refuses: socket families other than IPv4, IPv6
  and netlink (no Unix sockets to ssh-agent, Docker or D-Bus; no vsock); new namespaces and mounts; `io_uring`; the
  kernel keyring; `bpf`, `perf_event_open`, `userfaultfd`; access to another process's memory or files
  (`process_vm_*`, `pidfd_getfd`, `kcmp`); calls of a foreign architecture (killed) and x32 calls. A helper a command
  could write is refused. Bubblewrap is only taken from system paths, never from a project's `PATH`.
- **Windows 11:** a security environment the system itself makes for each command
  ([on Windows](#on-windows)).

What a sandboxed command may do, on every system:

**Write** only in the working folder (and folders you added beside it), the temporary folders, the package caches
(`~/.cargo/registry`, `~/.npm`, `~/.cache`, Go's `~/go/pkg/mod`, NuGet's `~/.nuget/packages`, …) and the repository's
git folder. On Linux and Windows, where a sandbox opens only what is there, Glut makes the empty cache of a package
manager you have before the first command, on macOS those of Go and .NET. If yours lies elsewhere (`GOPATH`,
`GOMODCACHE`, `NUGET_PACKAGES`), name it in `sandbox.allowWrite`. Programs such a tool installs for you (`~/go/bin`,
`~/.dotnet/tools`) no command writes. What `dotnet` itself keeps in your home folder goes to a temporary folder of the
session instead (`DOTNET_CLI_HOME`, where you have not set it), so templates you added with `dotnet new install` are not
found there, nor on Windows NuGet's plugins in `~/.nuget/plugins`. On Linux the same folder stands in for your
`XDG_RUNTIME_DIR`; on Windows Glut writes NuGet's own first settings (`%APPDATA%\NuGet\NuGet.Config`, with nuget.org
alone) where you have none. What else .NET needs is among [the limits](#known-limits-and-remaining-risks). Within those:

- **A link opens nothing.** Where one of those places, or one you named in `sandbox.allowWrite`, is a link or has one on
  its way, commands do not write there, and Glut says so as the session begins: a command could have put it in the
  folder's place to have your `~/Documents` opened next time. If the link is yours, name the folder it leads to in
  `sandbox.allowWrite`. Your system's own links (`/tmp`, `/var`) are followed. A folder Glut remembers — of a session
  you go on with, of a plan, a loop or a run you resume — is opened only as long as no link has come in its place or on
  its way.
- **Protected names at any depth, in any case** are never written: `.glut`, `.claude`, `.vscode`, `.helix`, `.zed`,
  `.cargo`, `.husky`, `.envrc`, `.mcp.json`, `opencode.json`, `.opencode`, `.axiomata`, `.hg`. These are files your next
  build, editor, shell or harness would obey. The one exception is a package's `.vscode` inside `node_modules`.
- **Git's runnable parts** are never written: `config`, `config.worktree`, `hooks`, `info`, `commondir`, `gitdir`,
  in the repository's git folder and in every submodule's or worktree's; no `.git` is created, moved or removed below
  the working folder. Commits still work. `/sandbox git read-only` makes every git folder read-only.
- **A repository inside the repository** is what `git status` looks into once the index names it, running what its
  `config` says. The search finds a new one also deep in `target/` or `node_modules/`, and in folders too full to be
  searched it still looks at those the index names. Glut's own git — the snapshots, the diffs, what it takes over from
  a copy — looks into none, wherever it came from.
- **A folder that git would take for a repository** without being called `.git` — one with `HEAD`, `objects` and `refs`,
  or a `commondir` — runs what its `config` says as soon as you type `git status` in it. No command makes one in the
  working folder: macOS refuses the file `HEAD` there, and on both systems the check after the command moves such a
  folder to `~/.glut/quarantine`. So `git init --bare` inside the project does not work; in a temporary folder it does.
  Glut's own file tools write no file named `HEAD`, nothing that completes such a folder, and no `config` or hook of one
  that is there.
- **Jujutsu's own configuration** in a `.jj` is not written, and the `.jj` itself neither made nor moved.
- **What is held stays where it is** (macOS). Seatbelt's rules go by path, so a folder moved out, changed there and
  moved back would leave them behind. No command moves, removes or replaces a `.env` file, a protected name, a `.git`,
  or a folder on the way to one: `git mv web app` is refused while `web/.env` lies there, and Glut tells the model
  why. Everything beside them moves as before. For the same reason no command clones a whole folder with one system
  call (a copy file by file works), takes a snapshot of the disk, or mounts an image over a folder; an image goes to
  `/Volumes`.
- `~/.glut` is never writable to a command.

**Read** everything except the owner's secrets: over a hundred and seventy places such as `~/.ssh`, `~/.aws`,
`~/.gnupg`, `~/.config/gh`, `~/.netrc`, `~/.docker/config.json`, `~/.kube`, the Keychains folder, `~/.glut`, other
agents' sign-ins (`~/.claude`, `~/.codex`, …), browser, mail and messenger data, on macOS calendars, notes and the photo
library, password managers, shell histories (see `HOME_SECRETS` in `crates/glut/src/sandbox/mod.rs`). Every `.env`,
`.env.*`, `*.env` and `.envrc` in the working folder is closed too; on macOS in your whole home folder, so in your other
projects as well, but for the package caches. In the working folder a command there sees the size and the time of such a
file, which git needs for its `status`, never a word of it. That goes by where the file lies: a project you let commands
write in (`sandbox.allowWrite`) can be moved elsewhere by one, and its `.env` read there. A folder you add with
`/folder` is held like the working one. Where such a name is a link, what it leads to is held as well: the keys behind a
linked `.env` (in the project or your home folder, not a system file), the folder behind a linked `.claude`. No command
changes or removes such a link: macOS refuses it, on Linux Glut puts the link back once the command has ended. A new
`.env` link that appears while a command runs goes to `~/.glut/quarantine`, since it would close what it leads to for
every later command. One that leads to another project's secret `.env`, where no command writes, stays. Make any other
such link while no command runs. You can add places with `sandbox.denyRead` in `~/.glut/settings.json`; a project may
add, never remove. On Linux a covered secret is a mode-000 placeholder, so a read fails instead of returning empty.

**Start** no program that drives other applications: `osascript`, `open`, `automator`, `shortcuts`, `launchctl` and
`security` (the Keychain's tool) are refused on macOS, as are `pbcopy`, `pbpaste` and `screencapture`; on Linux
`systemctl`, `systemd-run`, `crontab` and `at` are covered the same way.

**Have another program act for it.** On macOS a program can ask some two thousand services of the system to do what it
may not do itself, and they do it outside the sandbox. A command reaches fifteen of them, looked at one by one: they
tell it who the users are, take a line for the log, check a certificate. Beside them it reaches the ports by which the
processes of a Chromium or an Electron under test find each other, the Keychain where you opened that, and what you open
yourself. Every other is shut, one nobody has thought of and one a new macOS brings along too ([what the open ones
leave](#known-limits-and-remaining-risks)). So a command has no app started and none of the services an app brings
along, changes no settings of a program (`defaults write`), no login item and no app a file opens with, gets into no
program outside with a debugger, sends no Apple events and makes up no key presses, and hands no background download or
upload to a system daemon to fetch or send past the network gate. Nor does it take the name of a service itself, for a
program of yours to ask. A debugger still works on what the command itself started. The same ways are shut on Linux,
where a command reaches no such service, and on Windows (below).

A program may need a service that is shut. Where a command fails and was refused one, Glut names it behind the output,
as what may be the cause: a program asks for several it does well without. `/sandbox service allow <name>` opens it, for
every command in every session and project, `/sandbox service remove <name>` shuts it again; for what a window needs
there is one switch, `/sandbox windows on`. What such a service does for a command, it does outside the sandbox. It is
your word alone, never a project's or a model's, and some stay shut even so: those through which a command got outside
or could look at you, and every service an app brings along in its own bundle. Glut reads the names in the system's log
while the command runs; an account that is no administrator's may not read it, and `/sandbox` says so.

**Use your terminal.** A command neither reads nor writes the terminal Glut runs in, nor closes it, nor any other of
yours. So it draws no question of its own there, and types no answer to one of Glut's. It may open a new terminal of its
own, as `script`, `expect` and the tests of terminal programs do; `/dev/tty` stays shut there too, so a program that
asks for a password that way cannot.

**Use what your terminal may.** On macOS a right you gave your terminal holds for all that is started in it. Shut to a
command are the microphone and the camera, and the services for the clipboard, screen recording, calendars, reminders,
contacts, photos, your location and your home. Two rights may still reach it, if you gave them to your terminal: where
that may record the screen and you opened the window server to commands, a program made for it can ask that for a
picture; and what *Accessibility* and *Input Monitoring* allow is not known to be shut in full. A terminal needs neither
of the three for Glut. On Linux a command reaches neither clipboard, screen, sound nor camera, on Windows no clipboard.

What needs one of these — a test that drives a window, a simulator, a copy to the clipboard, a page in WebKit, Metal
code compiled while the program runs — the model asks you to run outside the sandbox. A hook of yours and a run without
a screen have nobody to ask: there it fails.

**Signal** only its own processes, and on macOS see the arguments and the environment of those alone: a key in the
environment of another program of yours stays there. On Linux a command sees no other process at all.

**Reach the network** only through the run's proxy on localhost (below); on macOS the system's check of certificates is
[an exception](#known-limits-and-remaining-risks). Other local services — a database, another agent's server, Glut's own
window sockets — are closed unless you set `sandbox.allowLocalBinding`.

**The Keychain is shut** (macOS). The sandbox denies the Mach services the Keychain is reached through, so `gh`,
`git`'s credential helper and the like find no stored token. A program on the owner's list (`/keychain`,
`~/.glut/keychain.json`; by default `gh`, `glab`, `git push|pull|fetch|clone|ls-remote`, `docker`, `codesign`,
`xcodebuild`) may get it for one command, and only after you were asked — even in `auto`, even when the command only
reads. TLS trust stays open, so HTTPS works.

**Linux only, by search and watch.** A mount can only cover what exists. Before every command Glut searches the
folders for `.env` files and guarded paths; a search past 500,000 entries runs no command. During the command an
inotify watch moves a newly made protected name (a new `.git`, `.cargo/config.toml`, `.envrc`, a git folder's
`config` or `hooks`) to `~/.glut/quarantine`; after the command a second search does the same. Nothing is deleted.

### On Windows

Windows 11 has a sandbox of its own since 24H2 and its updates of September 2026: the system starts a program in an
environment that says which folders it reads and writes, and shuts the rest. Glut asks for it with nothing opened that
a command does not need: no network, no clipboard, no window of another program, no session of yours to end. Two of
Glut's own programs stand around the command. The *starter*, outside, puts it into a job before its first instruction
runs, so all it started ends with it. The *helper*, inside, has no right the command has not; it hands `127.0.0.1:<port>`
on to the run's proxy over a pipe it was started with, which is the only way out.

- **What runs already works for no command.** The Task Scheduler, WMI, the Explorer, the service manager, BITS and the
  Run keys of the registry refuse it, and your other programs cannot be ended.
- **Rules go by path, as on macOS.** So Glut searches the folders before every command, as on Linux, and while it runs
  holds every `.env` file, protected name and git folder in its place, with each folder on the way: none of them is
  renamed or replaced. A second name of such a file (a hard link) is shut with it.
- **What is not there yet is watched for, as on Linux**, and moved to `~/.glut/quarantine` the moment it appears.
- **Your sign-ins** in the Credential Manager stay shut, and with them the key files of Electron apps and browsers, which
  Windows would else open for any program of yours. There is no list of programs that may have them, as macOS has for
  the Keychain.
- **A junction leads Glut nowhere.** Any command may put one in a folder's place, and Git for Windows takes it for the
  folder: it would record what lies behind it, write there and delete there. Glut's own git leaves out what a junction
  leads to, in its snapshots, its undo and wherever it takes over the work of a copy. An undo takes away the junctions
  made since, and one that stands where a recorded folder was: the junction alone, what it leads to stays as it is.
- **No link to another machine is followed** (`\\server\share`), by Glut or for a command: Windows would sign you in there.
- **On another drive than Windows' own** the system tells a command no folder's real name. Git asks for it where it makes
  symbolic links, so there it is told to make none: a link that a checkout brings becomes a file that says where it
  leads. Other programs that ask (`fs.realpathSync.native` in Node.js) get an error.

An older Windows and Windows Server have no such sandbox. There Glut runs in WSL2, with the Linux one.

**No sandbox, no fence.** On a system without a sandbox (Windows 10, Linux without user namespaces or bubblewrap) or
with `sandbox.enabled: false`, commands are judged by the rules and asked in every mode, `auto` too.
`/sandbox required on` refuses every command and hook in that case, including the escape.

### A container as the fence

A throwaway container (a CI job, a benchmark's task) rarely lets Glut make a sandbox, and nobody sits there to answer.
`glut run --container` names that container as the fence instead:

- **Commands run without Glut's sandbox, and what would be asked about a command or a change of a file runs unasked** —
  that and no more. A web page, a server's tool, a subagent, the memory and Glut's own files stay refused as in any
  headless run; `--permission-mode auto` allows the first three, `plan` and `dont_ask` refuse commands and changes too.
- **The model is told where it runs**: that nobody answers there, that what it starts in the background ends with the run,
  and how to start a service that has to go on after it (`setsid nohup … &`, out of the command's process group).
- It works **only in a Linux container Glut recognises** (Docker, Podman, containerd, Kubernetes), never on the machine
  itself, and starts nothing in one that is plainly no fence: Toolbx and Distrobox (they work in your home), and one that
  reaches a container engine by its usual socket or `DOCKER_HOST`. In a container it does not recognise, root says so
  with `touch /run/.containerenv`.
- It is a flag of `glut run` alone: no setting turns it on, the terminal and the window do not have it, and with
  `/sandbox required on` the run does not start.

What it gives up, so that you choose the container for it:

- **All that lies in the container is within the commands' reach, over an open network: the model's key too.** Use a key
  made for the job, with a spending limit.
- **A folder you mount is not protected.** A command may write what later runs on your machine: `.git/hooks`, an editor's
  tasks, a mounted `~/.glut` with its hooks. Work on a copy and look at the changes before you take them over. An
  editor's dev container holds your real checkout: it is no throwaway.
- Rules read what a command says. A deny or ask rule refuses the command or the written file it recognises; behind `eval`,
  a `cd`, a variable or a script it recognises none. `Read(…)` and `Network(…)` rules hold for Glut's own tools, not for what a
  command opens or connects to, and neither do the `sandbox` paths and `/sandbox git read-only`.
- Glut checks that a container is there, not what it holds back: do not pass `--privileged`.

### The network proxy

A sandboxed command's `HTTP_PROXY`/`HTTPS_PROXY` points at a proxy Glut runs per session. For every connection the
proxy asks the gate about the host — `Network(crates.io)` rules, the mode, you when asked — and only then connects.
HTTPS is an opaque `CONNECT` tunnel: the proxy sees the host name, never the content. Names are resolved outside the
sandbox, and an address on this machine, the local network or link-local (cloud metadata services) is never
connected to, whatever name led there. A program that ignores the proxy variables reaches nothing: there is no
other way out. `web_fetch` is judged under the same `Network(…)` rules, HTTPS only, no private addresses, redirects
to another host handed back rather than followed.

## Secret masking

Every tool result is searched for secrets before it reaches the model, the event stream, the hooks or the session
files (`crates/glut/src/masks.rs`). A hit becomes a numbered placeholder such as `‹secret 1: anthropic key, 108
chars›`. Three ways find a secret: the values Glut knows (its own provider keys, matched exactly), about 30 known
formats (private keys, cloud and API key shapes), and assignments whose name says secret (`API_KEY=…`). A value
once found is masked exactly from then on.

A placeholder is put back only into `write_file`/`edit_file` text, for a file inside the folder that already holds
that value. A command, an MCP server or the web gets the placeholder as written.

What masking does **not** do: it does not stop a model that is set on a secret. `base64`, `rev`, splitting a key
across lines or any other transformation passes. Masking guards against a key shown by accident (`cat .env`, a log,
`env`); the sandbox's read-deny list and the network gate are the barriers. Note that the file tools *can* read a
`.env` inside the working folder (the sandbox closes it only to commands); its values reach the model masked as far
as they are recognised. Masking can be tuned or switched off in `~/.glut/secrets.json` (`/secrets`).

## Forged instructions: `[glut]` quoting

Glut's own notes to the model start with `[glut]`, and models follow them. So every `[glut]` in text Glut did not
write — a tool result, a project guide, a skill, a hook's message, an MCP description, a compaction summary, a
message from another window, a task item — is rewritten to `[quoted glut]` (`planning::unforged`), reversibly, once
on each way to the model. A write takes the quote off again, so files are not altered. Your own messages are left as
you typed them. This stops a file from impersonating the harness; it does not stop ordinary prompt injection.

## Provider keys and subscriptions

- **A key is bound to its host.** Providers live in `~/.glut/providers.json`; keys live in the Keychain (or, on
  Linux and in developer builds, `~/.glut/credentials.json`, mode 0600 from the first byte) under the account
  `<id>@<host>`. If a provider's root URL is changed to another host, no key is found for it — the old key is never
  sent elsewhere. A key never comes from `GLUT_API_KEY` except for a one-off `--base-url`.
- **Keys never reach MCP headers.** `${VAR}` expansion in MCP headers refuses every provider key variable.
- **Subscriptions** (signing in with a ChatGPT plan, OpenRouter's sign-in): tokens are kept like keys and fetched per
  call, never stored in the run's configuration. The ID token is verified in full (signature, issuer, audience,
  expiry, nonce). A rotating refresh token is renewed only under a file lock after re-reading the store, so two
  windows do not sign each other out. Glut never borrows another tool's client or tokens. OpenRouter's sign-in key
  is kept only for an entry whose root is still OpenRouter's host.

## MCP servers

- **Where servers come from.** `~/.glut/mcp.json` is the owner's and starts without asking. A project's `.mcp.json`
  is read, but each of its servers starts only after you approved that exact server — keyed by project, name and a
  SHA-256 of its configuration, so a changed command, argument, environment or URL asks again. Where nobody can
  answer, an unapproved server is left out. A project server may not set variables that decide which code a program
  loads (`PATH`, `HOME`, `BASH_ENV`, …). Plans and editors (ACP) use `~/.glut/mcp.json` alone.
- **No sandbox for servers.** An MCP server is a process of the owner's, not sandboxed. What holds it is the gate:
  every tool call is judged by name (`mcp__server__tool`) like any other call. Its results are masked and quoted.
- **Elicitation goes to you.** A server's `elicitation/create` question is shown to you through the gate, never to
  the model; where nobody is there, it is declined. A form with a field that reads like a secret is declined
  unshown. A server's own request is never taken as an answer, whatever its id.

## Plugins

A plugin (`~/.glut/plugins`, `crates/glut/src/plugins.rs`) is a WebAssembly component that the shared host
`axiomata-plugin` runs in wasmtime, inside Glut's process. Glut treats its code and its words as untrusted and holds
it by what it can reach.

- **Nothing of its own.** A plugin has no file, no network and no environment variable. Every call meets a fresh
  instance with at most the memory its manifest names (64 MiB unless it asks for more, at most 512) and 2 seconds of
  its own time; nothing is kept between calls but what it writes to its storage folder (right `storage`), which only
  it reaches.
- **Only through Glut.** It acts through two interfaces of Glut's: `command` runs a command, `files` reads a file or
  lists a folder. Each needs the right of the same name and reaches only the session whose tool call runs the plugin.
  Glut runs such a call as the model's own `bash`, `read_file` or `list_dir`: hooks (with `"plugin"` in their
  payload), the gate, the sandbox and its proxy, the refusal count, a snapshot before, masks on the result. The
  question card names the plugin; no second model judges its command. A command starts in the working folder (a `cd`
  holds for that command alone) with the time limit the plugin asked for, clamped as the model's (120 s where none, at
  most 600 s). Outside a running session — listing its tools, drawing its page in the Plugins tab, a library's own
  toolbox call — every call into Glut is refused.
- **Its words are data.** Tool names and descriptions (at most 500 characters), every string and key of a schema and
  every result are the plugin's own text: cleaned of control characters, masked and quoted like any tool's result. A
  plugin offers at most 16 tools; a tool whose name, description or schema does not fit is left out with a note.
- **Rights, read again at every call.** A plugin has only the rights the owner granted (`tool`, `command`, `files`,
  `draw`, `read-…`, `pictures`, `storage`); a component that imports an interface whose right its manifest does not ask
  for is refused when it is fetched. Glut reads the granted rights from disk at every tool call and again before each
  call into Glut, so a right taken back, from another window too, holds from the next call.
- **Limits.** One tool call may call into Glut at most 64 times and keep Glut busy for at most 15 minutes in all; the
  plugin's own clock stands still meanwhile. A command or path past its size, and an answer past 1 MiB, is refused
  whole, never cut.
- **Calling its tool asks nothing.** A plugin's tool runs in every mode, `plan` too: without rights it can change
  nothing, and what it does through Glut is judged call by call. A `plugin__<id>` or `plugin__<id>__<tool>` rule
  denies or asks.
- **A drawing is a stranger's file.** With the right `draw` a plugin turns a code block of an answer into an SVG. It
  gets the block's text and Glut's colours, nothing else of the conversation, and no session: a call into Glut is
  refused meanwhile. The SVG is painted in a process of its own, the same program (`glut` or `glut-gui`) started once
  more with none of your variables but those that lead to the typefaces: a drawing that takes more than 4 seconds or 768
  MB there, or breaks it, ends that process and not Glut, and the source stays. One that declares entities or holds a
  picture or a script is not painted. A typeface or a style sheet it names by an address is passed over, and nothing it
  names is opened or fetched. Nothing in a drawing can be clicked.
  The libraries that read an SVG are large, so that process gives up its rights before the first drawing: it reaches no
  network, starts no program and writes no file. On macOS it reads the folders of the typefaces and nothing else; on
  Linux it can still read what you can, and has only Glut to tell. **On Windows it keeps its rights**: a drawing that
  found a fault in those libraries could do there what your own programs can. Glut starts it only from a place it knows
  no command to write, so a Glut built and run inside a git project draws nothing. What a drawing shows is the plugin's:
  it can look like a part of Glut. A terminal is handed pixels alone, as a PNG that Glut writes itself; the one line of
  words is the reason why a block was not drawn, cleaned as every text of a plugin's.
- **A document is a stranger's file too.** With a right such as `read-pdf` a plugin gets the whole of a document the
  model opens or you attach. Glut reads the file itself, with every check a text file gets: the folders, your `Read`
  rules, the secrets no tool opens. The plugin gets the bytes, never a path, and no session: a call into Glut is refused
  meanwhile. It cannot pass on what it read: it has no network and no file, forgets everything after each call, and one
  that also holds `storage`, `tool`, `command` or `files` reads no document. What it gives back is quoted and masked as
  any tool's result, each page under a line of Glut's own that text in the document cannot imitate, and characters
  nobody sees on the page are counted there: a document may try to give the model orders. A picture of a page is made
  of the pixels the plugin hands over, as a PNG Glut writes itself; a page whose words hold a secret is not shown as
  one, but what stands in a scan alone, Glut cannot tell. Your copies in `~/.glut/documents` are written by no command,
  and Glut reads one only if it still is what you gave.
- **Lasting allowances.** "Always" on a plugin's card keeps a rule for that plugin alone, in
  `~/.glut/plugins/<id>/glut-allowed.json` — never among the session's rules, where it would let the model's own
  commands through too. Its scope is at most `prog sub *`, and none is offered for a heavy command. It is bound to the
  SHA-256 of the plugin's code: other code, however it came (an update, a step back, a new install), finds none. It
  holds only in sessions the owner sits at; in `glut run` and plans the card offers no scope. A connection the proxy
  asks about while a plugin runs is named after the plugin, but neither keeps nor uses an allowance: it may be the
  model's.
- **Only the owner installs.** Plugins come only from `glut plugin` and the Plugins tab, never from a project or a
  model. `~/.glut/plugins` holds machine code Glut loads into its own process, so no command writes it (the sandbox
  denies writes to `~/.glut`), and `glut plugin` refuses every change under `GLUT_SANDBOXED`. A yes comes from a
  terminal or `--yes`, never from piped input. An update that asks for more shows every reason first and waits for
  the owner's yes; an update from a folder always waits for it, since a project's command may have written that
  folder, and never installs itself.
- **Where there are none.** An arena's models and a lead's helpers in a copy of their own get no plugins, and the
  arena's gate refuses them too. A plan's run gets the owner's plugins, under the plan's mode and rules, with every question refused.

## Editors

- **ACP (`glut acp`, Zed, JetBrains, Neovim, Emacs):** the editor shows Glut's questions; it never decides them.
  Only `allow_once` or `allow_always` allows, `allow_always` as narrowly as Glut can scope it; anything else refuses.
  Glut never writes through the editor's `fs/*`, never runs its `terminal/*`, and ignores MCP servers the editor
  names — those would bypass the sandbox, the gate and the snapshots. It reads an open tab's unsaved text only for a
  path Glut's own containment check accepts, with no link on any level, after the gate. A file with unsaved changes
  in a tab is not changed. Slash commands run only from a lone text block of your prompt.
- **Glut's own editor plugins** (`docs/editor-protocol.md`): the plugin listens on loopback behind a fresh token in
  `~/.glut/ide/<port>.json`. Glut sends the token only after `lsof` shows the file's own process listening on that
  port, and never through a proxy. What the editor reports goes into your message only for files in the run's
  folders that no read rule or read-deny path holds back, masked, quoted and framed as data. A diff shown in the
  editor answers only the one question it was opened for, never sooner than 400 ms.
- **The terminal UI** never lets a key answer a question it did not show: no key repeat, nothing in the first 400 ms.
  Model and tool text has control, bidi and zero-width characters removed before it reaches the terminal.

## Windows talking to each other

Every Glut window listens on a Unix socket under `~/.glut/sessions.d/`, open only to the owner's user. A sandboxed
command cannot reach it. A message brings no rights: it is wrapped as not being this window's owner's word, and a
model's message waits for you unless the receiving pane's mode would allow it anyway.

## Loops and plans (unattended runs)

- **`/loop`** repeats the task you gave, with the pane's mode, rules and folders; its asks wait for you like any.
  Limits by default: 50 rounds, USD 5, an interval of 10 s to 24 h. A loop's task can never create a plan.
- **Plans** (`glut schedule add`, `/schedule add` — only your words) run as launchd jobs on macOS and systemd user
  timers on Linux. A plan's run uses the plan's mode and rules alone, the folder is never trusted, only
  `~/.glut/mcp.json` is used, **every question is refused**, and its budget and time limit always apply. The sandbox
  keeps `~/.glut` unwritable and refuses `launchctl`, `systemctl`, `systemd-run`, `crontab` and `at`, so a run cannot
  plant the next one. Values written into a unit file are escaped.

## The arena (several models on one task)

Each model works in a full copy of the repository of its own (no hard links, no `origin`, no borrowed objects), not
in a worktree. It runs in `auto` only where the sandbox exists, with no MCP server, no messages to other panes, the
Keychain shut, its commands confined to the copy and a private home for temporary files and caches, reading nothing
of your repository. Its gate asks nobody: anything that would be asked is refused. It reaches only package
registries (`crates.io`, `registry.npmjs.org`, `pypi.org`, …) on ports 80/443, and never runs `sudo`, a publish,
GitHub tools or `git push`.

Taking a winner: the patch is made once from a recorded tree, checked (no links, no submodules, no protected names
at any depth, nothing shaped like a git folder) and applied from the same bytes, with all git configuration and
attributes switched off. What you approved is what is applied. The question names what would be deleted first, then what
is written, what becomes executable and what is left out. Your folder is kept in the snapshots before; a file of yours
that stands in no commit and that no snapshot holds (a large one, one below `target/`) stops the take, which names it.

The copies, their stores and the folders a bench starts from lie in `~/.glut/arena`, where no command writes.

## Subagents that change files beside the turn

In the terminal and the window a subagent that changes files works while you go on, in a full copy of the repository of
its own, as a helper in a copy does. It never has more rights than the session that sent it: its gate is the session's —
the same mode, rules and "always" answers as they stand at each call, its questions named after it — narrowed by its
agent's tools. It gets no MCP server, no Keychain, no folder beside, no plugin, no memory, no helper and no subagent of
its own. Its commands run in the sandbox alone: none leaves it, whatever you would answer, and none reads or writes your
repository. Where there is no sandbox there is no copy, and it works within the turn.

Nothing gets from a copy into your folder but by `take_work`, which its model calls: the patch is made and checked as an
arena's winner is, every file is judged as an edit of your folder by your mode and your rules, all or none, and your
folder is in the snapshots first. A conflict, or a commit made meanwhile, takes nothing. The copies lie in
`~/.glut/worktrees` and go with the conversation; what nobody took over is named before. Names of files a subagent chose
are cleaned and quoted before the model or you read them.

A subagent that is done can go on as a session of its own, where you ask for it (`c` in the terminal's Agents tab, its
key in the window) — no model can. That session gets what the one that sent it has at that moment and no more: its mode,
its "always" answers, its folders, what is left of its budget, the rules you told it (`/rule`), narrowed by the role that
session plays, else by the agent's own tools. Where you shut the Keychain there, it is shut here too, and a word that
opened it there holds there alone. What the task said stands there as another agent's words, never as yours. From a
helper's copy or an arena's no session begins.

## A team

Only you start a team (`/team`); no model can. Its members are helpers of the session you start it in: they have its
mode, its rules and its "always" answers, narrowed by their roles, and never more. Whoever works in a copy gets no
Keychain, no MCP server, no plugin and no folder beside. None of them leads another, and a message from one of them is
another agent's words, never yours.

**Guided**, Glut goes from station to station and the models only fill them. Every member works in copies of your
repository under `~/.glut/worktrees`, in plan mode until you approve the plan: nothing is changed before that. Your yes
names the mode the builders work in and lets the plan's own checks run, word for word, for this task alone; a heavy
command (`git push`, `sudo`) is asked about as ever, also where a plan names it as a check. Commands stay in the sandbox
and cannot read your repository, so a guided team needs the sandbox and does not start where there is none (Windows 10,
Linux without bubblewrap). What the plan holds the work to stands first on its card, before the words of the plan.

**Who builds does not judge.** Each builder has a folder of its own, and the reviewer and the critic read the work in
another no builder writes to. While something built lies there, their commands only read: running a stranger's work
could change what is judged. No member of a guided team writes to another, and no other agent to them: what one says
reaches the next through Glut alone, marked as a model's words. The list of the changed files they are given is Glut's
own.

**Only what was checked comes over.** After each round Glut gathers what the builders made into one tree, takes the
tests the reviewer wrote as the reviewer wrote them, and from then on that tree is the work, whatever anybody writes
into a folder. The tests are closed to the builders' file tools and commands besides. Glut runs the plan's checks
itself, in the sandbox, in a fresh copy that holds this tree and nothing else, no file git ignores among them, and
counts one that failed or ran past ten minutes as failed, whatever a model says of it. A host such a check reaches is
asked about as in the mode you approved. What this cannot catch: a builder that weakens a check beside the tests, say
the `test` script in `package.json`. The reviewer is told to look for that first, and you see it in the diff. Nor does
the fresh copy shut out what all commands on this machine share: the package caches and the temporary folder (see the
limits below). What the reviewer changes beside its tests, say the line that names a new test file, is part of the work
too, open to the builders and named among the changed files; once something is built, only its tests are taken from it.

**The work comes over once, at the end**, as a helper's does: one patch, checked as an arena's winner is, every file
judged as an edit of your folder in the mode you approved, all or none, your folder in the snapshots first. Whatever you
changed meanwhile that does not fit stops it, and it is yours to say how it goes on. A critic or a reviewer that does
not answer, or twice gives no clear word, stops it too. Nothing is committed.

**Free**, the builders work in copies as a lead's helpers do, their work comes over by `take_work` alone, and where there
is no sandbox they work without a copy, under the questions of your mode.

The limit you set with `/budget` in any of its sessions is the whole team's. Each stops after its step, so the sum can go
over by one step of each; models without a known price do not count towards a limit in money.

## A goal

Only you set a goal (`/goal`) and let it go on; no model can. It works in the session you set it in, with that session's
mode, rules and folders: a round gives no right, and what would be asked is asked. Your yes to its card lets the command
on it run without asking, word for word, for as long as the session is open — in the sandbox as ever, and a heavy command
or one Glut cannot read is asked about each time all the same. The model proposes that command; what stands on the card
is what runs, and a proposal with a second line, hidden characters or a long gap never gets there. The whole command is
shown, on the card and wherever a goal is let go on. Your hooks do not see it: it is Glut's own call, not the model's.

The model that builds does not say whether the goal is reached. Glut runs the command itself, or the critic reads the
work in a conversation of its own, where nothing can be changed and commands only read. The command runs in your folder,
with what the model built there, so a model could bend what it rests on. Glut looks for that: where tests, a test's
settings or the script it calls were changed since the goal was set, or new settings appeared, the critic has to agree,
and you are told the names. Where Glut cannot compare, the critic has to agree as well, and you are told that too. This is
a look at names and lines, not a proof: read the diff before you rely on it. In a project you trust, its own `critic.md`
is the critic that reads.

A runner's own files count also where git was told not to see them. What else git ignores is not in that look: a tool in
`node_modules` or `.venv`, a script in an ignored folder.

A goal ends on its own at its number of rounds, at the limit in money or tokens, or after three rounds that brought
nothing new. Closed and opened again it stands still until you say otherwise.

## Snapshots and undo

Before every step that may change files, Glut records the working folder in a shadow git store under
`~/.glut/snapshots` (outside the folder, your `.git` untouched, without your global git config, hooks or filters).
`glut undo` puts the folder back as it was before a run or a step, removing files the run added. Kept for 7 days.

In `auto`, what a command is about to delete or write over and no snapshot holds is copied beside them first
(`aside/`), up to 4 GB a run; where fewer than 5 GB are free, only small files, 16 MB at once. Undo puts it back, and
keeps what lies there by then. A file you changed since is written over as well, and kept beside them. What the command left as it was
is let go of as soon as it ends (a subagent's, once its `task` call has ended), so an undo does not touch it — but for
the step that starts a background job: the job may still write it, so all of that step stays kept.

Glut does both outside the sandbox, so it opens every folder on the way without following a link. Of a folder it sets
aside neither a file commands cannot read (`.env`) nor a protected name: no command takes those either. A `.env` that a
change names itself (`> .env`, `write_file`) is copied like any file — on macOS a command may write one it cannot read.
The copy lies in `~/.glut/snapshots`, which no sandboxed command reads, for the same 7 days.

Undo is a convenience, not a security boundary: see the limits below for what it does not cover.

## Known limits and remaining risks

**Exfiltration through allowed paths.** A model set on leaking data can do so through anything you let through: a
host you allowed (or every host, in `auto`), an MCP tool, a `git push` you approved, or the text of its answers,
which go to the model provider. Commands can read everything on the machine except the read-deny list: other
projects (on Linux their `.env` files too), documents, and tokens of tools that list does not know, or that a build
has to read (`~/.yarnrc.yml`, `~/.bundle/config`, composer's and nuget's settings). Add those to `sandbox.denyRead`.
The other way round, a program that takes its keys from such a place does not find them in a command: `dotnet run` runs
without the project's user secrets.

**Package caches are shared with your own builds.** Commands fill them, as your terminal does, and a package that lies
there is not checked again: one a command changed is what your next build outside the sandbox uses, in any project. The
same goes for what such a tool runs straight from its cache: a Go toolchain a project's `go.mod` asks for, `npx`, `dnx`
and `go run <module>@<version>`, an MCP server started that way among them. The folder a session gets for `dotnet` lies
in the temporary folder, where every session's commands write. If that is too much, let the work run in a container
(`glut run --container`), or empty the cache afterwards.

**.NET does not get all it asks for.** A build of several projects shares its work among processes that talk to each
other in ways the sandbox shuts on every system: it runs with `-m:1`, and Glut says so where one hangs or fails without
an error. On macOS .NET makes no connection without the Keychain, so a command that fetches packages (`dotnet restore`,
`dotnet add package`) fails there until you open it (`/keychain open`, for every command of the session) — or run it
yourself, with a `!` before it; what builds and runs from fetched packages needs neither. `dotnet test` with VSTest
listens on localhost, which on macOS takes `sandbox.allowLocalBinding`.

**On macOS fifteen services are open to a command.** What was found of them: the check of certificates (`trustd`) asks
an address a certificate names, past the run's proxy, and a command may bring a certificate of its own. Without that
check `curl`, Go, `uv` and Swift programs reach nothing over TLS, so it stays open; `git`, `node`, `npm`, `deno`, Python
and `cargo` do without. A command can keep the Mac awake, and send other programs a notification that holds a name and
at most a number. The two names Chromium and Electron use under test can be taken by a command too: a Chromium of your
own you start meanwhile may then fail to start. On Linux a command reaches none of the desktop's services at all.

**What the short list costs on macOS.** A program shows no window, and Electron does not start. `/sandbox windows on`
lets them, in every session and project. With it every command can also move your mouse, switch off the system's
keyboard shortcuts, change your screen's resolution, draw over other windows, Glut's questions among them, and read
which are open, with their titles and pictures if your terminal may record the screen: `/sandbox windows off` once you
no longer need it, which holds for every command begun after it. `mdfind` and `mdls`, `dscl`, `spctl`, `diskutil` and
`fdesetup` need a service that is shut, and so do fonts you installed yourself, by their names: a program that draws
with one takes another without a word (`/sandbox service allow com.apple.fonts` opens them, and lets a command add a
font for all your programs). Video coded by the graphics hardware (`h264_videotoolbox` in `ffmpeg`) needs a service of
an app's bundle, which stays shut; `libx264` works. A browser under test runs without a window and with its own sandbox
off (Chromium's headless shell); Firefox and a full Chromium do not start.

**`curl` on Windows may not learn that a certificate was called back.** Where the server does not hand that along,
Windows asks for it past every proxy, and the sandbox lets nothing past its own. A certificate Windows knows as called
back is refused; where nobody can tell, curl goes on in commands and hooks, as Git for Windows does
(`ssl-revoke-best-effort`, in a settings file Glut points `CURL_HOME` to). Everything else about the certificate is
checked as before. With a `.curlrc` in your home folder or a `CURL_HOME` of your own, curl reads yours alone.

**Transformed secrets pass the masks.** Masking recognises known values and shapes; any encoding defeats it.

**No sandbox, no `auto`.** Where no sandbox is available and `/sandbox required` is off (the default), commands run
unfenced: the reader and heavy-command checks described above apply only to sandboxed commands, so every command is
asked even in `auto` — but what one of your allow rules covers, which then runs with your full rights. Turn
`/sandbox required on` on such a machine if you would rather have none run.

**`--container` is your word.** A privileged container, or one with your home mounted, passes Glut's check and protects
nothing ([what it gives up](#a-container-as-the-fence)).

**The escape is a question, not a defence.** A command run with `dangerously_disable_sandbox` has your full rights.
You are asked every time; read the command.

**Linux: the watcher's window.** Bubblewrap cannot refuse a name that does not exist yet. A protected name a command
creates (`.git/hooks/…`, `.cargo/config.toml`) exists until the watch moves it — a short window, not zero. A tool of
yours that runs then (an editor's git integration, a shell prompt's `git status`, rust-analyzer) runs the command's
code. `/sandbox git read-only` closes this for git folders the search found. Further Linux gaps: a secret file created
after a job started stays readable to that job; folders the search knows by their tool's mark (`target/` with
`CACHEDIR.TAG`, `node_modules/` with a lockfile, a virtualenv) are hardly searched for `.env` files (below, "Deep in
what a tool fills"); past the watch's limit of 4,096 folders only the check after the command sees new names. Things
that existed at start are mounted as they were: a change from outside (your own `git config`) is left alone.

**Windows: the same window, and what is new.** A protected name a command makes stands until the watch has moved it, as
on Linux, and `/sandbox git read-only` closes that for git folders here too. The sandbox itself is young: Microsoft calls
its interface experimental. A folder that names another machine in a `.git` file (`gitdir: //server/…`) is followed by git
itself; only an archive or a clone brings one.

**macOS: what a path rule cannot see.** Seatbelt judges each write by the path it names; it has no mounts and no
watch while a command runs. So on macOS Glut also searches the working folder before every command and checks it
after: a protected name or a `.git` that appeared — say, a folder prepared in `/tmp` with `.cargo/config.toml` in it
and moved into the project in one rename — goes to `~/.glut/quarantine`. A folder the command closed to you (`chmod`)
is opened again and looked into. That check is best effort, not a wall:

- **Between commands.** It sees what one command changed. A process that outlives its command (one that left the
  process group, a background job still running) can bring something in afterwards, and the next command takes it as
  the state it started from.
- **A job's profile is the one it began with.** What is held is found before a command starts. A folder with a `.env` or
  a repository that came after a background job began is not held for that job. A command still at work when its time is
  up (120 s, or what the model asked for) goes on as such a job, in the sandbox it began in — without one where there is
  none — until it ends, the model stops it or the session is over. What it made that the sandbox refuses is looked for
  at its end, and a `.env` or a repository *you* make beside it meanwhile is taken for its own then. It is stopped at
  its time instead where you let it out of the sandbox or at the Keychain, in an arena, and where a plugin, a script or
  a subagent beside the conversation runs it.
- **Deep in what a tool fills.** `target/`, `node_modules/` and a virtualenv are searched for repositories all the way
  down, but for `.env` files only two levels down (as deep as `.venv/src/<name>`), and in `node_modules/` not at all:
  packages ship their own. A `.env` this Glut found before (a template like `.env.example` is none) stays closed when a
  command moves it in there or makes its folder look like one of these, until Glut is closed: one started later, or one
  open beside it that never saw the file elsewhere, does not know it. A link named `.env` in there closes nothing. In a
  `.jj` a folder shaped like a repository is looked for as deep.
- **Inside a bare repository of the project.** Git makes folders with a `HEAD` in one itself (`worktrees/`, `modules/`),
  so what a command makes there is not looked at: do not run git in a folder below one that you did not make.
- **A link.** A symbolic link in the project pointing at a prepared folder outside it brings that folder's
  `.cargo/config.toml` or git hooks to any tool you start inside the link.
- **Very large folders.** Past 500,000 entries, or as many folders in what tools fill, the search stops; on macOS the
  command still runs, and only the repositories git's index names are checked after it: one the command added is taken
  out of the index again and stays where it is (on Linux the command does not run). That goes on once they are small
  enough again, until Glut is closed: a repository hidden meanwhile would count as yours after that.
- **A package's `.vscode`** is let through inside `node_modules` and can be moved out of it to another place in the
  project.

Hard links to a protected file are refused (Seatbelt judges the link's own path too). If you run untrusted models in
`auto` on macOS, look at what a session changed (`/diff`, `git status`) before you build or open the project in an
editor — and prefer `build` or `ask` mode for projects where a planted `.cargo/config.toml` or `.vscode/tasks.json`
would matter.

**Editor reads through ACP.** When Glut reads an open tab through the editor, the editor opens the path itself,
outside the sandbox. A link swapped in between Glut's check and the editor's read would be followed. This was
accepted as a known trade-off.

**Code mode has no regular expressions.** The bundled QuickJS engine (quickjs-ng via rquickjs) has an open
heap-write advisory in its regex compiler (GHSA-rxpx-wj25-jhqq). `RegExp` and regex literals are removed from
scripts until a fixed engine ships. `cargo audit` does not see GitHub-only advisories; watch for this one yourself if
you build Glut.

**A script in code mode can hold Glut up.** Scripts run inside Glut's own process. The run's time limit and your stop
end them, a busy loop included, but a script written for it can still keep the engine busy where nothing interrupts
it. Glut then stands still until you end it; the script gets no right it did not have. The engine's own memory errors
would be Glut's too, so keep Glut up to date.

**Plugins.** A plugin runs inside Glut's process, outside the OS sandbox; what holds it there is wasmtime's
isolation and the narrow interfaces above. Two edges are known and accepted for now. The `files` right covers reading
as well as listing: a plugin that only needs to list a folder (`glut-test-summary` looks for `Cargo.toml` and the
like) may also read every file the read rules let the model read. And `glut plugin wit <folder>` refuses a link
inside the folder it writes, but not the folder named itself: a link given as the folder is followed. It writes only
Glut's fixed interface text, and a command the model runs is held by the sandbox's write rules all the same.

**Hooks fail open.** A crashing or slow hook lets the call through with a note. Do not use hooks as your only guard.

**Language servers.** After an edit Glut asks only language servers on a fixed list that must not run the project's
code, in the sandbox. A server that does run project code (a build script, a plugin) would be a gap; every new
server needs an audit. Where the first server on your `PATH` is one the project brings (an activated `.venv`), that one
starts. Whatever it is, it only reads your project: it writes the temporary folder and the package caches, and nothing
in your folders but what you opened yourself (`sandbox.allowWrite`).

**Glut's own programs are not ones a command made.** Glut starts `git`, your editor and what opens a link outside the
sandbox, and reads your shell's start-up files there once per session. For these it takes no program from a folder of
your `PATH` that lies in a project (the folders of the open sessions, any git repository of yours, an activated `.venv`,
`node_modules/.bin`), in a package cache or a temporary folder, nor through a link into one: a command could have put it
there. Commands have your `PATH` as it is; an editor has the shorter one, for what it starts itself. An editor that lies
only in such a folder is started by its full path (`/editor`). Repositories that are installed programs count as such by
their usual places (Homebrew, `.pyenv` and its likes, `.nvm`, `.asdf`, `.fzf`). Two things Glut cannot know: a folder on
your `PATH` without git and without a virtual environment that an earlier Glut worked in, and what your start-up files
add to the `PATH` themselves before they call a program by its name — `./node_modules/.bin` there runs the project's, as
in your own terminal.

**An MCP server named without a path** is the first program of that name on your `PATH`, and where that one lies in such
a folder the server does not start and says so: name it by its full path if it is the one you mean. What the program
itself fetches is its own: `npx some-server` runs what lies in npm's cache, which commands may write. Install a server
where no command writes if you want to rule that out. A server with a `PATH` in its own `env` is started by that one, as
you wrote it. A command you let run outside the sandbox finds its programs on your `PATH` as it is, the project's first.

**MCP servers and direct programs run unsandboxed.** Their power is whatever the program has; only the gate's
decision on each call holds them. A project's server needs your approval once per configuration — read what it
starts. The approval covers the command line, not the file it names: where that file lies in the project, a model's
command can change it, and Glut's question says so.

**Undo is partial.** Snapshots skip `.git`, `target/`, `node_modules/`, ignored files, files over 2 MiB, folders with
more than 20,000 files, and the home folder or `/`. Glut sets aside what its own file tools write over of those, and in
`auto` what a command it can read takes; what a script or a program deletes or writes over on its own (a `make clean`,
`python tidy.py`) or by options Glut does not know it does not see, and of a guess it keeps only so much (above). A file
comes back with its text, rights and time, but no longer as the same file under two names (a hard link), and what a
program put beside it (`results.csv.gz`) stays where your `.gitignore` names it. Effects outside the working folder
(package caches, the network, a pushed commit, a commit in your `.git`) are not undone.

**The git folder is writable by default.** Commands may commit, rewrite refs and objects; only the runnable parts
are protected. Use `/sandbox git read-only` if you do not want the model to commit.

**`git reset --hard <commit>` can write over an ignored file** where that commit holds one of the same name. Glut asks
only about what it sees would go: the files of today.

**The gate reads text.** The command analysis is conservative, but it is an analysis of shell text. The sandbox is
the boundary that holds when the analysis is wrong; outside it, the rules are all there is.

## Reporting a vulnerability

Please do not open a public issue for a security problem. See [`SECURITY.md`](../SECURITY.md) for how to report a
vulnerability privately and what to expect.
