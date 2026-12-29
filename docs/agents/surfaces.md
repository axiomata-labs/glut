# What the owner sees: the terminal, the window, the editors

For whoever changes this code; the rules in short stand in [`AGENTS.md`](../../AGENTS.md).

## The TUI never lets a key answer a question it did not show

*`crates/glut-tui/src/app.rs` `on_ask_key`*

Plain keys only, no repeat, nothing in the first 400 ms, and a key that comes early, is held or says nothing to the card
starts them anew — whoever types on without looking answers nothing (every other timed card too); a turn that ends drops
its own open card (a subagent's beside it stays); an ask shows the head and the tail of a long target.

What a hidden session asks may be answered over another pane (`panes.rs` `on_peek_key`, from the Agents tab or `/peek`):
its keys go to that session's own `App`, whose card judges them as ever, and the look counts as the card shown anew
(`App::looked_at`). There is no second place that answers; ⌃C leaves the question open, the wheel and a paste answer
nothing, and no tile lies over it (`view.rs` `draw_tiles`). However a look ends, it ends through `close_peek`: what the
pane under it asks counts as shown from then. What another Glut window asks is answered in that window alone.

The window has no such look: a press on a waiting session in the Agents tab shows that session itself
(`window/behind.rs` `visit`), its card stands there as for whoever comes any other way, and only what brings the owner
back afterwards (`after_answer`) is new. Wherever else they go meanwhile ends the visit (`leave`), so no answer moves
the page under them later.

The window's cards keep the same rules (`crates/glut-gui/src/window/asks.rs` `on_key`, `clicked`; both judge by
`glut_app::ask`): a click counts only where its press began on the settled card in a window already in front, no key
answers while another page hides the card, a yes only once the end of the card *and* of what it asks about (a change, a
plan, a whole command — in Details beside it, or on the card where the window has no room for them) was seen — also for
a server's form and page (T67), a model to pick and a project to trust; the terminal's plan too (`plan.rs`
`Dialog::read`).

A plan the owner is asked about stands as the model wrote it (`glut_app::source::rows`, every character, what draws as
nothing named), never rendered: a renderer leaves out link definitions and addresses, and they would be carried out
unseen.

A letter, ⏎ or space on a key of a card counts from its press on the settled card, as a click does; ⇥ starts the time
anew for an answer, not for a field.

A link in the model's words opens only after its whole address was shown (`Question::Link`), and only `http`/`https`.

What the window's interceptor takes (`window/keys.rs`) still reaches GPUI's first listener: `GlutWindow::taken` stops
it.

Model and tool text goes through `text::wrap`/`clean` (`glut-app`; control characters as spaces, bidi and zero-width
characters out) before it reaches the terminal.

## A question to the owner in the window is one of `Question`'s

*`crates/glut-gui/src/window/commands.rs`, asked through `ask_owner`, taken in `window/keys.rs` `take_dialog`*

For a provider, a server or a plugin it is one of `Supplying`'s (`supply.rs`), by the same rules. None opens by itself
between the owner and what they write, and a yes that covers everything a dialog shows is there only once its end was in
sight (`yes_once_read`, `end_mark`). A change on a card stands in its measured height (`card.rs` `Fit`): what it leaves
out is said there, and its size stands beside the target. What a thread that is none of GPUI's worked out comes in
through `came`/`when_there`: it wakes nothing of the window's.

## An editor shows Glut's questions, it never decides them

*T64, `crates/glut-tui/src/acp/`, `glut acp`*

The Agent Client Protocol's permission answer is only Glut's ask answered elsewhere — anything but allow refuses, and
"always" is the narrowest scope; Glut never writes through the editor's `fs/*` nor runs its `terminal/*` (they would run
past the sandbox, the gate and the snapshots), nor uses the MCP servers it names.

It reads an open tab through `fs/read_text_file` (`glut::editor`) only for a path `Root::resolve` itself takes, with no
link on any level, after the gate and the guard — never widen that: the containment check lives in `axiomata-files`, and
the editor opens any path it is handed. A file whose tab holds unsaved changes is not changed.

A new kind of update must not carry anything the transcript would not show. Its pickers (`acp/options.rs`) take only
values they offered; its slash commands (`acp/commands.rs`) run only from a lone text block of the editor's prompt —
never from an attachment, a tool result or the model — and share their logic with the TUI through `glut-app`'s
`said.rs`: change a command there, not twice.

A document from outside the editor's folders it does not take: what an editor sends is a path, and only the owner's own
hand on Glut's surface (a paste, a drop) copies one into the session (`glut_app::given`).

Glut speaks each editor's protocol version whole (v1 or, once built, v2), never a mix; what v1 alone has is marked `v1
only`.

## An editor plugin tells, Glut decides

*T64c, `crates/glut-app/src/ide.rs`, `ide/link.rs`, `docs/editor-protocol.md`; `glut.nvim`, `glut-vscode`,
`glut-jetbrains`*

Both surfaces ask an editor through `ide::Link` alone — the window links whichever session is looked at, never an
arena's —; the plugin listens on loopback behind a token in `~/.glut/ide/<port>.json`; Glut sends the token only after
the system shows the file's own process listening (`holders_of`), and never through a proxy.

What the editor says goes into the owner's message only for a file in the run's folders no read rule or read-deny path
holds back (judged on the real path), masked, quoted (T89) and framed as data — and never into a `/loop` round.

A diff in the editor answers only the one question it was opened for (one exact call, never sooner than 400 ms), read
through the folder's guard; an answer about a file the editor did not echo is no answer. Keep every new editor path
behind these checks.

The owner's own text from a diff's right side (T91) is written only for the one question it answered, with an allowing
answer, as the gate's `owners_answer` keyed by that call's exact arguments — taken once by the toolbox, as an edit of
the whole file the diff showed (so a file changed meanwhile is not overwritten) and only through a tool the run offers;
the model's note about it is masked and quoted.

The gate's `asked_arguments` (a call's whole arguments, for the screen), `asked_reason` (why it asks, in its own words,
for the card) and `asked_rename` (set only by `judge_all_showing`, never from a model's call) live while their question
is open and never reach an event, a journal or the model.

## A project is a git repository, a session is held by whoever has it open

*glut-gui S1/S13, `crates/glut-app/src/{projects,branch,marks,held,roster}.rs`*

Subfolders and worktrees belong to the repository's main folder, read from git's files alone, never by running git
(`axiomata-projects`); a worktree's `.git` file counts only where the repository's own record points back at it (anyone
can write that file). A folder without git is a project of its own. A session holds the project it was made in
(`Session::project`) and is never asked again; whoever starts one in a copy gives it (`App::work_for` in the terminal,
`kept.project` in the window) — an arena's stay the copy's, on no list. A session's file is written whole after every
turn, so every surface that opens a kept one takes `held::Held` first, or one of two loses its turns. The owner's names
and pins are in `~/.glut/session-marks.json`, never in the session's file, which an open window writes over; a pinned
session is never cleaned, and none is while that file cannot be read.

## Glut looks for a newer Glut, it never updates itself

*#158/#159, `crates/glut-app/src/version.rs`, `news.rs`*

Only `glut` on its own, the window among them (`version::on_its_own`, never a host embedding it), at most once a day
(the attempt kept before it is made) from `glut-ai.com/latest.txt` — only an `x.y.z` from there reaches the screen —,
never in a plan, a loop's round, `glut run`, `glut acp` or the arena, and not where the owner said no (`/update off`,
`updateCheck`). The site's deploy writes `latest.txt` only for a release GitHub holds whole. Every release from 0.1.1 on
has its highlights in `news.rs` in all eight languages (a test reads the changelog).

## Glut cleans its own `~/.glut`

*T82, `crates/glut-app/src/clean.rs`, `glut::clean`*

Once a day at the start, by the owner's terms in `~/.glut/clean.json` (written only by the owner's word: `glut clean
keep`, `/clean keep`, the window's Storage settings). A new kind of data Glut keeps there gets its line in the report
(`clean::ITEMS`, `--json` is read by Axiomata — add, never rename) and a rule for when it goes; a dry run removes
nothing; what sessions name (`images/`, `documents/`) goes once none names it any more, a day after it was made at the
earliest; in the window, cleaning up now or a shorter term takes sessions only after a yes that names their number (the
daily pass follows the terms and asks nothing); what a session's JSON names is never a path to delete.
