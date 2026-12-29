# The gate: what runs, what is asked, what is refused

For whoever changes this code; the rules in short stand in [`AGENTS.md`](../../AGENTS.md).

## What a command *is* decides beside the rules

*TUI1e, `crates/glut/src/permissions/kinds.rs`*

A command whose every part is a listed reader (`ls`, `grep`, `sed -n 1,9p`, `git status`, …) runs like `read_file` where
the sandbox holds it, in every mode but `dontAsk`, where a rule has to allow it; what `auto` still asks about stands
below. A new reader needs every option that writes or runs something refused (`find -exec`, `rg --pre`, `sort -o`, `git
diff --output`).

`xargs` (#169) runs only `XARGS_READERS` — programs no handed word can make write — behind options that only split its
input, and only after parts that list names out of paths they show (`kinds::names_shown`: no file's contents, no typed
words, no `<`), never where a Read rule exists — the names it opens pass no folder check and no rule. Never widen either
list by a program with a writing option or one that prints what it read.

"Always" is the owner's pick of a scope (`Answer::AllowWithin`: exact, `prog sub *`, `prog *`), never a widening Glut
chooses; reading parts ride along without a rule, except under an `allowed-tools` narrowing.

## `auto` asks only what leaves the machine or nobody brings back

*`permissions/{seen,loss}.rs`*

The sandbox and the snapshots are the fence, the question is for what they do not hold. `seen` finds the commands a text
runs (what it cannot read is searched for `kinds::heavy` words, as before) and `seen/values` puts in every value the
text itself gives a variable — one it cannot tell stays opaque, never guessed; `loss::weigh` sorts each into `Asks` (a
push, a publish, `sudo`, history rewritten for good), `Loses` and `Takes` (single files: `rm`, `cp`, a `>`) — asked only
where `loss::first_loss` finds something that neither the step's snapshot nor a build brings back and that cannot be set
aside; what a `Loses` cannot tell counts as lost; a change to the repository's own store, a text read only in part and a
path that may name another machine are asked whatever is found — and `Never` (refused with what to do instead, since the
sandbox stops it whatever the owner answers).

What no snapshot holds is **set aside before it goes** (`snapshot/aside.rs`, `<store>/aside/<run>/<step>/`) and comes
back with the undo: Glut copies and restores outside the sandbox in a folder the model writes, so every folder there is
opened by `scan::open_without_links` and named from its descriptor — never by a path joined and opened. A `.env` file or
a protected name a command names itself is set aside like any file; below a folder it names they are never copied. A
repository is never set aside but asked about.

`Gate::cover` says what the snapshot holds: set by the run alone, before every changing step, `None` until that step's
is taken.

A new command that deletes or reaches out gets its line in `weigh` with a test in `auto_tests.rs` for both ways — never
a list of paths a yes was given for once.

An arena's model stays with the words alone (`contained_kind`): nobody is there to ask, and its confinement, not a
snapshot, holds it. Without a sandbox none of this holds: every command no rule allows is asked.

## On Windows commands run in PowerShell, and the gate reads them as such

*`permissions/powershell.rs`, `powershell/cmdlets.rs`*

A reader of its own, held against the answers of the real parsers of 5.1 and 7 (`powershell/fixtures`; a new cmdlet or
parameter in `cmdlets.rs` needs a sample, a new sample its answer from the workflow `powershell-parser.yml`). What it
does not surely know is `UNREADABLE` and is asked, in Auto too; a cmdlet counts as a reader by its entry alone, with
every parameter that writes, runs or reaches another machine left out.

The POSIX reader stays for `bash -c`. The tool keeps the name `bash`; hooks run through `cmd`. A test with a command
writes it for both shells (`tools::shell::testing`).

## Hooks veto, they never permit

*HS7*

The `hooks` of `~/.glut/settings.json` (Claude's shape) may only *block* a call, what came of it or the answer, and add
to the context where a session starts — `allow`/`ask` parse and are no-ops (the gate stays the only decider), a
crash/timeout/odd exit is a fail-open `Event::Hook` note, and only the owner's file counts: a project's `.glut/` hooks
are parsed (`project_hooks_skipped`) and printed/folded into `stderr` as a note, never executed.

## A second model may only say a reader reads

*T52, `crates/glut/src/classifier.rs`, `permissions::Judge`*

The gate asks it only about a sandboxed command a fixed filter lets through (`kinds::judgeable`: listed readers a loop
kept off the list, `$` only the loop's own variable, nothing written, nested or protected, no Read rule) and only where
the mode alone would ask — never past a rule, a heavy kind, the Keychain or plan mode. Widen that filter only with an
audit: the judge sees text the model wrote and can be talked round.

## A full path into the working folder is made relative once, before anything judges it

*`crates/glut/src/inside.rs`*

As the call leaves the model's reply, a resumed run's journal or a script — so the screen, the hooks, the gate, the
masks and the snapshots all see the relative one, and the conversation alone keeps what the model wrote. By the path's
parts, never one with `..`. A new tool with a path field gets its line in `field`.

`skill:…` and `document:…` name what lies in no folder: below the working folder such a path stays as it was written
(`below`), for relative it would mean the other thing. `read_file` alone opens a `document:`; every other file tool
refuses it by that name.

## Folders beside the working one are the owner's word alone

*T60c, `crates/glut/src/folders.rs`*

Only `glut run --folder`, `/folder add` and an editor's workspace folders the owner said yes to in its dialog (T64b) add
one, after `folders::check`; a plan keeps those the owner gave it, a loop and a helper have their pane's — never a
model, a skill or a project. One `Folders` per toolbox is shared by the file tools, the gate, the shell's sandbox and
the snapshots: a new place that resolves a run's file path must ask it too (`Folders::place`/`full_path`), or it treats
such a path as outside.

## `lsp` asks the safe language servers, and a rename is one change

*T62, `crates/glut/src/lsp.rs`, `diagnostics.rs` `LanguageServers`*

The same `SAFE_PROGRAMS` as an edit's errors, in the sandbox, started only where the gate allows the command line
(`Diagnostics::allow`; nothing else starts one) — a new server needs its own audit (it must never run the project's
code). Each only reads the project (`Policy::reading`, no build folder either): the program may be the project's own
(`.venv/bin`), and no watch stands over one that runs for a whole session.

Every path is judged where it really leads (`lsp::inside`, links followed), every question as a read of its file first;
what an answer names outside the folder, or in a file the rules hold back, shows by path alone, and a hover only where
its definition may be read.

A rename goes through `Gate::judge_all` (every file weighed as an edit, one ask, all or none) and
`files::open_for_change`, never a write of its own, and only where every replaced piece is the old name; one that would
create, move or delete a file, or reach one through a link, is not done.
