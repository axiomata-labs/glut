# The sandbox, and what the systems do differently

For whoever changes this code; the rules in short stand in [`AGENTS.md`](../../AGENTS.md).

## The Linux sandbox holds what Seatbelt holds, by mounts

*T59, `crates/glut/src/sandbox/{bwrap,linux,scan}.rs`*

Every sandboxed start goes through `Policy::command` (the shell, hooks, jobs, language servers) — never spawn
`sandbox-exec` or `bwrap` yourself. bubblewrap runs this build's `glut` as its helper (`sandbox::serve_helper`, first
thing in `main`) as the namespace's PID 1, not dumpable (`--as-pid-1`: no unfiltered process a command could write
into): it checks inside that every `.env` is closed, relays `127.0.0.1:<port>` to the proxy's `Bridge` socket and starts
the command under seccomp (Glut's own BPF, `sandbox/seccomp.rs`, tested through an interpreter: no socket but
IPv4/IPv6/netlink, no namespace, mount, `io_uring`, keyring, other process's memory, no x32 call; every capability
dropped) — a helper a command may write is refused.

Mounts cover only what exists, so `scan::search` runs before every command (the `.env` files to cover, the guarded
paths; a search past `MAX_ENTRIES` runs no command) and `scan::Watch::settle` after it, even when the run is dropped,
moving what it made that a Seatbelt pattern refuses (`.envrc`, `.git`, a protected name, a git folder's
`config`/`hooks`/`commondir`…) to `~/.glut/quarantine` through folders opened without links — keep both around any new
way a command runs.

While the command runs, `sandbox/watcher.rs` (inotify, `scan::Rules` — keep it equal to the search's guarded set, a test
compares them) moves such a name the moment it appears; **left open** is that moment — a tool of the owner's that runs
it then (an editor's git, a prompt's `git status`) runs the command's code.

The owner's switch `/sandbox git read-only` (`~/.glut/sandbox.json`, `sandbox::choices`, read before every command, an
unreadable file counts as on) keeps every git folder read-only on every system and closes it for them — on Linux and
Windows the ones the search found, those in a build folder too. What was there at the start was mounted as it was, so a
change to it came from outside (the owner's `git config` renames a new `config` in): neither the watch nor the check
after moves it.

On macOS too the search runs before every command and the check after it (a folder moved in whole passes Seatbelt's path
rules; it skips git folders' own parts, which only an outside tool changes there).

A protected name (`sandbox::PROTECTED_IN_ROOT`) is refused at any depth of the working folder on every system, in any
case and through APFS's Unicode folds (`ſ`, `K`, `ﬁ` …: `sandbox::folded`, the one way to compare a name with a
protected one, in the file tools too), but a package's `.vscode` inside `node_modules` (`PACKAGES`/`PACKAGED`) — never
widen that exemption: a folder made elsewhere and moved into place whole passes every path rule (security audit
2026-11-04).

Where `GLUT_HOME` is moved (what is the user's — a `~`, the caches, the folder checks — is `settings::user_home_beside`,
the real `$HOME`), its `.glut` is read- and write-denied as the real one (`sandbox::secrets`, `glut_state`), and the
`/sandbox` switches hold as the stricter of both files. A covered secret is a mode-000 placeholder from
`~/.glut/sandbox`, so a read is refused rather than empty; a secret made after a job started stays open to that job.
Every session's scratch folder lies in one `glut-shells-<uid>` no command writes (macOS too).

Seatbelt judges by path, so on macOS `Policy::hold` keeps what is held where it lies (security audit 2026-12-24): each
`.env` that may hold a secret (`is_secret_env`: no template, none a package ships), protected name and git folder with
every folder on its way (`stays`, from the search before each command), no folder cloned whole (`file-clone`: the copy
would lie where no rule holds), no image mounted but in `/Volumes`, no disk snapshot.

A new place a command may not read or change goes through `read_denied`, `write_denied` or the search, never through a
path rule of its own, or a moved folder leaves it behind.

A folder git takes for a repository by its shape (`HEAD` with `objects` and `refs`, or with `commondir`) counts as a git
folder whatever its name (`scan::is_git_folder`); a folder a tool fills is searched for repositories whole, for `.env`
files as deep as a tool puts one (`REPOSITORY_DEPTH`; none in `node_modules`) (`look_for_repositories`, `scan::Kept`: a
folder is read anew only once its `ctime` changed).

The secret `.env` files a search of this Glut found are known in there at any depth (`scan::SECRETS`, by what the file
is and by where it was: a command moves one in, or puts the tool's mark beside it, for the next command to read; an
editor's save makes another file of it; security audit 2026-12-28). A place that asks whether a file is secret by its
name (`is_secret_env`, which says no to all in `node_modules`) asks `scan::is_known` too. Linux' helper is a program
of its own that found none before: it is told them by their numbers (`--known`), or its check would miss one moved as
the command starts.

A link among the held names is held where it leads, with every link on the way (`sandbox/links.rs`,
`Policy::linked_names`, `linked_secrets`): path rules judge the real path, and bubblewrap mounts over no link — it
starts nothing at all. Seatbelt keeps each link in its place; on Linux a changed one is put back after the command
(`links::put_back`; every folder on the way to it and to where it leads is bound, so none can be moved), and what it led
to holds for a command started meanwhile (`UnderWay`). A link known before, or to a command under way, is the owner's by
its name and what it names (`links::hops`) — never by its inode, which putting it back changes. Where they differ, the
earliest command under way is right: what a later one's search saw may be what the first made of the link (security
audit 2026-12-25).

`links::Book` keeps what the commands beside each other did: a link of a command's own is none of the owner's to one
that found it there (`Found::doubted`: none is put back, its maker answers for it), nor is one Glut moved away (`takes`,
before it moves), and one Glut put back is (`Book::stands`).

A new `.env` link goes to the quarantine wherever it leads (it would close a source, or the owner's `~/.gitconfig`, to
every later command) but to another secret `.env` that lies there, where no command writes, nor on the way to it, or
where a held link of the owner's leads already: that one stays, told of where it lies in the owner's home. Nothing is
moved away for a link where the command could not write, and none is put back that was gone before the command began. A
git folder's link is written as one.

A folder a command closed (`chmod 600`) gets its owner's rights back and is searched. More to cover than bubblewrap
takes arguments (`bwrap::MOST_ARGUMENTS`) runs no command, said so. `allowLocalBinding` means nothing there (a command's
localhost is its own).

Tested on the CI's Ubuntu machines, and from a Mac in Docker (`--security-opt seccomp=unconfined --security-opt
systempaths=unconfined`); the library's own tests reach the helper through `GLUT_TEST_HELPER`.

## What the systems do differently has one place each

*`crates/glut/src/{paths,folder,own,lock,processes,group,wire,ambient,desktop,win}.rs`*

Never `canonicalize`, `File::lock`, a socket between Glut's own programs, a signal or `HOME` beside them (`clippy.toml`
refuses some). Paths stand with `/` wherever they are shown, judged or kept (`paths::text`, `Real::real`), are compared
by `is_same_name`/`is_within`, a folder is asked for by `paths::folder`.

A path from a model, a project or git goes through `paths::is_elsewhere`/`named_in` before anything touches it: on
Windows a look at `\\server\share` signs the owner in there, and so does one at a link that leads there. `Real::real`
and `look` (in place of `exists`, `is_dir`, `is_file` for what lies in a project), `own::open` and `open_to_look` follow
no such link; `opened` does, for the owner's home and a folder they named alone. A name taken from a branch or a copy
goes through `is_read_otherwise` (`GIT~1`, `.git::…`, a dot at the end).

A Windows call with a path takes `win::wide_path`. A program of Windows' own is started by `ambient::system_program`,
never by its name, and everything Glut starts there gets `ambient::NOT_FROM_HERE`. On Windows a `~/.glut` other users
may write into is closed at the start (`settings::home_dir`).

## The Windows sandbox is the system's own, and Glut stands on both sides of it

*`crates/glut/src/sandbox/windows/`*

Windows 11 alone has it, from 24H2 on and with the updates of September 2026 (`environment::ready`); on Windows 10 and
Windows Server every command no rule allows is asked. A test that is meant to meet it calls `sandboxed()`, and on
GitHub's `windows-11-arm` its absence is a failure (`GLUT_EXPECT_SANDBOX`). The format of what the system is told is
written by hand (`spec.rs`, from Microsoft's mxc 1.3.0): a right is only ever left out of it. The *starter* outside
holds what is held (`Policy::stays`: rules go by path, as Seatbelt's), hands the command this program's variables by
hand (else Windows gives it the owner's usual ones) and lets it run only once its job has it; the *helper* inside is the
only way to the proxy. An exit code is 32 bits wide there: hand it on whole.

It holds paths, and Glut closes the three things it does not (glut-notes/plans/windows-probe): a folder on the way to a
held name is kept open without the right to delete (`Dir::hold_in_place`), every other name of a held file is held
(`held::names_of`), a link to another machine goes to the quarantine (`scan::names_a_machine`). DPAPI opens inside the
box: a program's key file counts as a secret (`sandbox/app_keys.rs`). A program started in it finds a `TEMP` and
`LOCALAPPDATA` of Windows' own: the helper gives the run's back (`windows.rs` `NAMED_ANEW`).

## Git on Windows takes a junction for a folder

*security audit 2026-12-26, `crates/glut/src/junctions.rs`*

Anybody makes one, a sandboxed command too, and git records, writes and deletes what lies behind it. Glut's own git runs
outside the sandbox: a new call of it over a folder a command writes looks for them first (`below`, `on_the_way`) and
leaves out what they lead to, or takes the junction away before git writes there (`remove`: it alone, never what it
leads to).

## Git looks into every repository an index names

*security audit 2026-12-25*

Where an entry of mode 160000 has a `.git` beside it, `status`, `diff`, `describe --dirty` and the second `add --all`
start `git status` in it, which runs the filters its `config` names — and a command may have put both there. So Glut's
own git never does: every `status` and `diff` over a folder takes `NOT_INSIDE` (`crates/glut-app/src/worktree.rs`), an
`add` over a copy goes through `add_all`, one of the snapshots after `snapshot.rs` `forget_repositories`. `-c
diff.ignoreSubmodules` does not reach `add`. A new call of git over a folder needs one of these, and a case in
`no_call_of_gluts_looks_into_a_repository_the_index_names`.

Where a search gave up (`Found::complete`), what each index in the folders names is looked at all the same: a new one is
moved away where the search before the command was whole (`scan::named_in`), else — and from then on for as long as Glut
runs (`scan::PAST`) — only taken out of the index (`Watch::settle_named`): it may be the owner's, whom nobody saw add
it.

## What a later session opens, a command may have changed

*security audit 2026-12-26*

A place commands write is taken as written, never through a link a user made (`sandbox/places.rs` `opened`; `left_out`
tells the owner; looked at again before every mount, `rules.rs` `place`). A folder kept from before (a session's, a
plan's, a journal's; `session::build` asks for every session) is opened only through `folders::still`/`check_kept`: no
link has come on its way — what the owner names just now is resolved first.

What Glut starts by its name for itself goes through `programs.rs` (`own`, `find`, `opener`) or a full path — never
`Command::new("git")`: a project's `.venv/bin` may lie first on the `PATH`, or be a link to a cache. Both where a link
lies and where it leads are judged (`Written::leads_there`); a new place commands write is told to it
(`programs::commands_write`). The owner's profile runs outside the sandbox with such folders held out of its `PATH` and
put back for the commands, and an MCP server found in one does not start.

## What a copy hides

*`Confinement`*

Its commands and language servers neither read nor write there, the owner's hooks (`for_hooks`) read all but the secrets
and git's folders — a guard script of theirs may lie there, and one that cannot start lets every call pass. On Linux
nothing is mounted below a cover (`rules::cover_once`), or no command starts at all; what the sandbox says then is shown
(`shell.rs` `SANDBOX_SAYS`).

## `glut run --container` takes a container for the fence

*`sandbox/container.rs` `check`, `Gate::set_in_container`*

A flag of `glut run` alone, never a setting, a surface's switch or a guess of Glut's; `check` comes before anything else
and refuses the machine itself, Toolbx/Distrobox and a reachable engine. Only commands and file changes run unasked by
it, and it picks no mode (`auto` would let MCP and the web through) — never widen either.

## No other program acts or looks for a command

*`services.rs`, `asked.rs`, `NOT_BY_OTHERS`, `OUTSIDE_TOOLS`, `outside_tests.rs`, macOS*

Seatbelt holds the command, not the service it asks. Until 0.6.1 only Apple's tools were refused (`open`, `osascript`),
and a program built or a script run in the sandbox could ask the same services itself. These ways led outside with the
profile as it was (tried 2026-12-29 on 27.2.1, each with the tests' own program, `outside.c`):

- **Launch Services**: `LSOpenCFURLRef` on an app the command had written ran it without a sandbox (`lsopen`).
- **An app's own XPC service**: a bundle with one in `Contents/XPCServices`, its program started plainly, and
  `xpc_connection_create` had launchd start the service, no sandbox around it. Closed for every name: the asking bundle
  is looked through first, so with `com.apple.…` allowed the command's own service took such a name and was out again.
  What it costs: WebKit's views and Metal code compiled at run time; `swiftc`, `actool`, `xcodebuild build`, headless
  pictures of a GPUI window and the usual interpreters were tried and work.
- **`cfprefsd`** wrote any program's settings for `defaults write` (`user-preference-write`); within one process
  `UserDefaults` works as before.
- **`lldb -p`** attached to a program outside and ran code in it, where the developer mode is on (the task ports).
- **The terminal**: a command is in the session of the terminal Glut runs in, and `/dev/tty` was open to it, so
  `TIOCSTI` typed there: it could answer Glut's own card. Any other terminal of the owner's could be read, and `revoke`
  on one closed it under the owner. Both device names are shut now, `revoke` by `file-revoke`. `(deny hid-control)`
  alone refused the typing as well, in the security audit's tries. A session of its own (`setsid`, bubblewrap's
  `--new-session`) would need `fork` in place of `posix_spawn` in a window's process of many threads, and would not stop
  `revoke`: left out.
- **A background `URLSession`** had `nsurlsessiond` fetch from and send to any host, past the run's network gate (the
  gate is a proxy on localhost; everything else is `(deny network*)`, but the daemon is not the command). The lookup is
  shut; an in-process `URLSession` goes through the gate as before. **Left open: `trustd`.** It acts on the
  `caIssuers` address in a certificate the command hands it (the audit of 0.6.2 saw it take one up, and turn down
  localhost). Shut, curl, Go, uv and Swift reach nothing over TLS; git, node, npm, deno, Python and cargo do. So never
  write that nothing gets past the gate.

Beside them, in `services::STAYS_SHUT` though no way out was tried: login items and agents, which app opens
what, simulators, `testmanagerd`. **Apple events** are stopped by the lookup of `com.apple.coreservices.appleevents`;
`(deny appleevent-send)` alone let them through to the receiver, where only the owner's consent stood. **launchd** takes
no job from a sandbox and no set-uid program starts in one: Seatbelt's own doing, under `(allow default)` too
(`job-creation`, `forbidden-exec-sugid`).

**The list** (`services::OPEN`, since 0.7.0; the owner's choice of 2026-12-30: what could act for a command is struck).
0.6.2 shut some twenty services by name and left the rest of two thousand. Measured on 27.2 with 44 developer commands,
on the real profile and on one that is open but for the services: they ask for 52, need 33 to end as before, and 15 to
do so but for `dscl`, `mdls`/`mdfind`, `spctl`, `hdiutil` (which the sandbox refuses anyway) and Electron. Of 37 more of
macOS's tools `diskutil` and `fdesetup` fail. What was struck, and why:

| Service | What it did for a command |
|---|---|
| `DiskArbitration`, `hdiejectd` | unmounted a disk image mounted outside; `hdiutil attach` was refused already |
| `fonts`, `FontObjectsServer` | registered a font for the whole login session (`CTFontManagerRegisterFontsForURL`, `.session`) |
| `distributed_notifications@Uv3` | sent any program a notification with content |
| `metadata.mds` | reads files for the index, by an importer an app may bring; it shows only what the command may read |
| `opendirectoryd.api` | writes what a user may change of their own account; not tried |
| `windowserver.active` | tried in a virtual machine: moved the mouse, switched off a system shortcut (`CGSSetSymbolicHotKeyEnabled`), changed the resolution for the session; draws over any window |
| `launchservicesd` | nothing found (it neither hides nor ends another program), but only a program with a window needs it |
| `diagnosticd`, `CARenderServer`, `coreservicesd`, `syspolicy`, `systemsoundserver`, `trustd` | nothing found; nothing needs it but `spctl` |

Of those that stay, tried: `FSEvents` names nothing out of a folder the command may not read; `configd` refuses a write;
`notification_center` carries a name and a number to any program: left open, every program asks for it as it starts.

**A program's own service** is under no name of Apple's. Chromium's processes find each other by
`<bundle>.MachPortRendezvousServer.<pid>`, so with a list of Apple's names alone no browser test runs. Let through are
the two bundles a test starts (`services::BROWSERS`), not the suffix for all: the owner's own browser has such a name.
Others the owner opens, with `.*` for the number. **Taking a name** (`mach-register`) is shut but for those and the
owner's own: a command took any name nobody held, and a program outside that looked it up talked to it.

**Naming what was refused** (`asked.rs`): programs do not name the service, and `log show` keeps no refusal; `log
stream` hears each while it happens, before the command has ended. A rule's `(with message …)` puts the command's tag
behind it. The kernel tells of global names, `/usr/libexec/sandboxd` of a bundle's (with ` (xpc)` behind the name): both
are taken by who wrote the line, for a command may write to the log too. A refusal is no cause: `ld` asks for
`analyticsd`, curl for `diagnosticd`, and end well, so `DONE_WITHOUT` is never named, nor anything after a command that
succeeded. One reader per process, only while a command runs. The last three asked for are named, for a command gives up
after what it lacked. A program with a window asks for `services::WINDOWS` first and for much behind them: those are
named as one, whatever came after, with their one switch. The model reads English lines in the answer; the owner is told
by `Event::ServicesMissed`, in their language, with what opening it costs, and a surface takes the model's lines out of
what it shows (`without_lines`): only those that are Glut's word for word, or a command could write to the model what
the owner does not see. It comes from what Glut heard, never from the text of an answer, which a command writes. So a
session read back shows the English lines alone: nothing in a kept answer proves them Glut's. Of a job's end the first
to tell takes it: the news of the end (`EndedJob::missed`), or `bash_output`. A confined command gets no note: nobody
could open anything for it.

**The switch for windows** (`Choices::windows`, `/sandbox windows on`): what a program with a window needs, both
services at once, for nobody knows their names. Off as it comes (Codex, Claude Code's and Gemini's sandboxes shut the
window server too): what a command does through it, nobody sees, while a program that lacks it says so. `windows off`
also takes the two names the owner opened by themselves, or it would not be true.

**Whose file counts** (`Choices::of_homes`): with `GLUT_HOME` set there are two. A switch holds as the stricter of both;
a service, and the switch for windows, is open by the file `/sandbox` writes alone, or one would be open that it neither
shows nor shuts.

**A terminal of a command's own** needs `file-read-data` by that name: a rule for `file-read*` loses against the denial
of `file-read-data`, the more special operation, though it comes later. The extension `com.apple.sandbox.pty` is what
`grantpt` gives whoever opened the other end, and it goes as that is closed: the same number given out again is shut.
**A program can make out such an extension for itself** and so hold what a rule takes by one: the audit read what was
typed into another terminal. There are kinds: one for a file (`sandbox_extension_issue_file`), and a generic one that
needs no path and is good for every terminal, also in another run it is handed to. So `file-`, `generic-`, `mach-` and
`iokit-issue-extension` are all denied but for `com.apple.cfprefsd.read` and `.read-write`, with which `defaults` names
a file to the preferences service (one the command may not read or write stays so: tried). Taking one (`consume`) cannot
be denied: a token a program outside these rules made, a command of 0.6.2 running beside it, would still count. Never
write a rule with `(extension …)` for a class a command can make out.

**Settings** come from the preferences service by the program's name, to whoever may read the file *or* the domain
(`user-preference-read`): `Policy::settings_denied` shuts the second beside the first.

**Rights of the terminal** are inherited by all it starts: the two devices are shut by operation, the services with all
others. Open, and said in `docs/security.md`: a picture from the window server itself where the owner opened that, and
what Accessibility and Input Monitoring give, which no Mac at hand could try. `posix_spawn` could disclaim the
responsible process (`responsibility_spawnattrs_setdisclaim`, private) and so all of these at once, but the system would
then ask for every command in a project under `~/Documents`.

**`(if (defined? …))`** stands around the newer operations: one the system does not know refuses the whole profile. It
also hides a misspelt name, so each goes into the tests' `SHUT`, which asks `sandbox_check` and opens nothing. When a
rule here changes, run its test once without it: it must fail.

## A command reads no other program's environment

*`Policy::profile`, macOS*

Three rules only together close it (`process-info-pidinfo` denied but for the same sandbox, `kern.procargs` denied) —
without the exception programs abort asking about themselves. A place that holds a sign-in goes into `HOME_SECRETS`,
unless a usual build ends where it cannot read it (bundler's, composer's, nuget's and yarn's settings: said in
`docs/security.md`).
