# The conversation: what reaches the model

For whoever changes this code; the rules in short stand in [`AGENTS.md`](../../AGENTS.md).

## Glut never cuts a tool result

*Glut lean*

The toolbox hands back the whole text, the loop bounds it once as it enters the conversation (`results::bounded`: head +
tail, the whole in the run's `ResultStore`) — never cap inside a tool for the model's sake (the bounds there are, such
as 256 KiB of a command's output, only keep a runaway from filling the memory).

A compact-output filter (`tools/output.rs`) rewrites only the *output* of a simple command, keeps Glut's own `[…]` notes
and the `error: ` prefix, and puts the raw output in the store; a new filter needs a real output as a test fixture
(`tools/output/fixtures/`, anonymised) and must leave the model's own format flags alone.

A chain (`a && b; c`) runs with a random mark printed before each part (`output::marked`/`unmark` in `shell.rs`) — the
only place Glut touches a command: the gate, the hooks and the events see the command and the output as written, never
the marks; keep it that way when changing either side.

## A run's time

A run's time is a `background::Deadline`, never a bare `Instant`: where `RunConfig::counts_waiting` is off (every
session of `glut-app`), it moves by as long as a question to the owner stood, which the gate counts (`Gate::waited`; a
subagent beside the turn counts its own). A new way to ask the owner goes through `Gate::waits_for_owner`. `glut run`
leaves it on: there nobody may ever answer, and `--timeout-secs` has to hold.

## Glut ends what refusals keep repeating, and compacts itself

*Glut robust*

`refusals.rs` counts per tool and target *once per call* (the network proxy judges every connection) — keep that when
feeding it from a new place; `FinishReason::Refused` must still answer every call of the last reply. A run's own
compaction keeps the system prompt, the latest user message and whole steps (a call never parted from its result); what
it replaces goes into the result store, never away. `/compact`, and the summary made ready while the owner types, put
the summary in the place of the whole conversation and fill no store. Its limits and window are Glut's own
(`~/.glut/settings.json` `refusals`, `compact`, `contextWindow`); Axiomata only passes its catalog's window below them.

## Glut keeps a task list its model leaves behind

*`run.rs` `follow_the_list`, `planning.rs` `standing_question`, `as_it_stands`*

Beside the run it asks the same conversation how the list stands — neither the question nor the answer ever enters the
conversation, and the run waits for neither. Where it cannot ask beside the run (a subagent's, a model that takes one
call at a time, two answers it could not read), it says it once in the conversation (`press_for_list`). The question
names no item as under way: told so, a model only says it again. The answer never closes the last open item (the
question at a run's end hangs on it) and is dropped where the model wrote its list since (`todo_step`).

## Secrets are masked where a result enters the conversation, and go back only into a file that holds them

*T58, `crates/glut/src/masks.rs`*

`perform_after` masks before the result event, the hooks, the store and the model — a new path of tool text into the
conversation must go through it too. `Loop::unmasked` puts a placeholder's value back only into
`write_file`/`edit_file`'s text fields (`masks::WRITTEN_FIELDS`, never a path), for a file inside the folder that
already holds it. It guards against a key shown by accident (`cat`, logs, `env`), not against a model set on it: a
transformed value (`base64`, `rev`) passes — the sandbox's read-deny list and the network gate stay the barriers.

## Only Glut speaks as `[glut]`

*T89, `planning::unforged`*

The model follows those lines, so every `[glut]` in text Glut did not write — a tool's result, a project's guide, a
skill, a hook's words, an MCP description, the compaction summary, a message from another pane or window, a task item —
is quoted `[quoted glut]` wherever it stands, reversibly (one `quoted ` more per mark), once on each way; Glut's own
notes are added after. A new path of such text to the model goes through it too; a write takes the quote off again
(`planning::written_marks`, beside the masks). The owner's own words stay.

## Glut's code mode has no regular expressions

*`crates/glut/src/codemode.rs` `Intrinsics`*

The bundled quickjs-ng has an open heap-write advisory in its regex compiler (GHSA-rxpx-wj25-jhqq) — do not add `RegExp`
back until rquickjs bundles a fixed engine; `cargo audit` cannot see GitHub advisories. A script's tool calls go through
`run.rs` `perform` like direct ones — never call the toolbox from `codemode.rs`. Language servers asked after an edit
(`diagnostics.rs` `SAFE_PROGRAMS`) must never run the project's code: an agent writes the files they read.

## A suggested answer is never the owner's word

*`crates/glut-app/src/suggest.rs`, `/suggest`*

It stands as a hint in the empty field and gets into it by `⇥` alone; no key sends it from there. It is asked for only
after a turn that ended with a question to the owner, never for a card (a question of the gate, a plan, a form), and
only one plain line is shown (`read`): nothing Glut would run once sent, nothing in Glut's name. It goes as the next
turn begins.
