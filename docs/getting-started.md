# Getting started

This walks through a first session: a provider, a folder, a task, and the few keys that matter on the first day.
Everything else is in the [manual](../crates/glut-tui/manual/en/) — and in Glut itself, behind `/help`.

## 1. A provider

Glut talks to a model through a provider. Add one; the key is asked without echo and kept in the macOS Keychain (on
Linux in `~/.glut/credentials.json`, readable only by you), bound to the provider's host:

```sh
glut providers add openrouter --model anthropic/claude-sonnet-5-5
```

Other ways in:

```sh
glut providers catalog                 # every provider Glut knows by name
glut providers login chatgpt           # your ChatGPT Plus or Pro plan, signed in in the browser
glut providers login openrouter        # an OpenRouter key without copying it
glut providers add ollama              # models on this machine, no key
glut providers add openai-compatible --root http://box:8080/v1 --keyless
glut providers test openrouter         # one tiny call: endpoint, key and model work
```

The first provider added is the default; `glut providers default <id>` changes it, and `/model` in Glut picks another
model or provider for the session.

## 2. A folder

```sh
cd your-project
glut
```

Glut works in the folder it was started in. It reads the project's guide — `AGENTS.md` (or `CLAUDE.md`) — into its
prompt; `/init` writes one for you from what it finds in the folder. A git repository helps: Glut shows the branch,
and every change it makes can be seen as a diff.

A project may bring settings of its own in `.glut/settings.json`. Its deny and ask rules always count; if it brings
allow rules or a mode, those count only in a folder you trust and are left out everywhere else: `/trust` shows what
they would add, `/trust on` trusts the folder from its next session on. A project's hooks never run — only yours, from
`~/.glut/settings.json`, do.

## 3. A task

Type what you want, as you would tell a colleague:

```
the tests in parser.rs fail since yesterday's change — find out why and fix it
```

Glut plans its steps (the task list stands in the side panel), reads, edits and runs commands. Each edit appears as a
diff in the stream; `⌃O` unfolds every tool's result, `⌃T` every thought.

While it works:

| key | |
|---|---|
| `⏎` | steer it: your words are taken in before its next step |
| `⇥` | queue a message for when it is done |
| `⌥↑` | take the last waiting message back |
| `⎋` | stop it |

When it asks — before a change, a command, a new host on the network — a card says exactly what it wants to do.
Answer with a key; "always" offers the scope, and you pick it: this exact command, `cargo test *`, or `cargo *`.

## 4. Modes

`⇧⇥` goes round the modes; the footer shows the one in force.

| mode | reads | edits files | runs commands |
|---|---|---|---|
| **plan** | yes | no — it writes a plan and asks you to approve it | readers only |
| **ask** | yes | asks | readers run, everything else asks |
| **build** | yes | yes | readers run, everything else asks |
| **auto** | yes | yes | everything sandboxed runs; only what leaves the folder (`git push`, `sudo` …) or cannot be brought back asks |

Every command runs in the sandbox, in every mode: it writes your project and the usual caches, reads no `.env` file,
leaves git's hooks and the like alone, and reaches the network only through Glut's proxy. See
[the security model](security.md).

## 5. When something went wrong

- `/steps` — Glut snapshots your files before every change; this lists the steps that changed files, and puts them
  back as they were before one of them (`glut undo` does the same outside Glut, for a whole run or one step).
- `/rewind` or `⎋ ⎋` — back to before one of your messages: the conversation, the files or both, or a fork. What a
  rewind cuts off stays as a session of its own (`/resume`, "(before rewind)"), and opening it offers its files back.
- `/diff` — what changed in this session, file by file; a hunk can go back alone.
- `glut -c` — the newest session of this folder, as you left it; `glut -r` picks an older one, `/search` finds one by
  what was said.

## 6. The screen

- **The header**: the folder, the branch, the session.
- **The stream**: your messages, Glut's answers, its tool calls and results.
- **The side panel** (`⌃B`): the plan's task list, which Glut ticks off while the model works; `⌃G` the gate's judgements
  live, `⌃N` the meter (context, tokens, cost per turn and tool), `⌃X A` every agent: who waits for you, who works,
  who is done. `⏎` opens one, `c` on a subagent that is done goes on with it in a session of its own.
- **The footer**: the mode, the model, the context used, the cost, the branch.

Where the model ends with a question, an answer may stand grey in the empty field: `⇥` takes it, `/suggest off` ends it.

`/copy` puts the last answer on the clipboard, `/copy code` its last code block. `/budget 2` stops the session before it
costs more than that, `/budget 500k` before it uses more tokens. `/spending` shows what all sessions of the month cost
together, and `/spending warn 20` tells you before it is more than that.

`⌃X` alone shows what may follow it: a letter for each tab of the panel, and the keys for panes and the editor.
`⌃K` lists every key, `/` every command, `/help <command>` opens its page. `/language` switches among the eight
languages; `--reader` (or `/reader`) is a mode for screen readers.

## 7. A plugin

Plugins add tools for the model. They are WebAssembly and reach your project only through Glut: what one runs or
reads goes through the gate and the sandbox like the model's own commands. The first one runs your tests and hands the
model only what failed:

```sh
glut plugin add axiomata-labs/glut-test-summary
```

Before it installs, Glut shows what the plugin is and the rights it asks for — here `tool`, `files`, `command` and
`storage` — and waits for your yes. The next session offers its tool. When it runs the tests, the card names the
plugin; "always" there holds for that plugin alone. `⌃X P` (or `/plugins`) opens the Plugins tab: each plugin's
rights, its updates, its allowances and its own page.

## 8. Your editor

Glut runs beside your editor: in its terminal, or in any terminal in the same folder. A plugin tells Glut the file and
the selection you work on and shows Glut's edits as the editor's own diffs, which you may change before you answer.

- **VS Code** and its forks (VSCodium, Cursor, Windsurf): install *Glut* by Axiomata Labs from the
  [Visual Studio Marketplace](https://marketplace.visualstudio.com/items?itemName=axiomata-labs.glut) or
  [Open VSX](https://open-vsx.org/extension/axiomata-labs/glut), or `code --install-extension axiomata-labs.glut`.
  `⌥⌘G` (`Ctrl+Alt+G`) opens Glut and goes back to your file.
- **JetBrains IDEs** (IntelliJ IDEA, PyCharm, … from 2026.1):
  Settings ▸ Plugins ▸ Marketplace, search *Glut* by Axiomata Labs, or from the
  [JetBrains Marketplace](https://plugins.jetbrains.com/plugin/37327-glut).
  `⌥⌘G` (`Ctrl+Alt+G`) as in VS Code.
  Set Settings ▸ Tools ▸ Terminal ▸ Line height to 1.0, or Glut's frames show gaps.
- **Neovim** (0.11 or later): [glut.nvim](https://github.com/axiomata-labs/glut.nvim), with lazy.nvim:

  ```lua
  { "axiomata-labs/glut.nvim", config = function() require("glut").setup() end }
  ```

Glut connects by itself where one editor fits, as it starts and whenever you come back to it; `/ide` shows which, and
"⧉" in the footer says it is connected. The plugins collect nothing and talk only to Glut, on your own machine. Zed and
other editors with the Agent Client Protocol start Glut as `glut acp`.

## Where next

- More agents: `⌃X 2` splits a second pane, `/bg` starts an agent in the background, `/send` writes to another pane.
- `/team` puts a team on a task: this session leads, others build, review and doubt, and Glut takes the work from the
  plan you approve to your folder.
- `/goal` works round after round until a goal is reached, which a command Glut runs or the critic decides.
- `/arena` gives one task to several models and lets you take the best result.
- `/loop` repeats a task until it is done; `/schedule` runs one while Glut is closed.
- `/mcp`, `/skill`, `/role` and [configuration](configuration.md) for tools, skills and agents of your own.
- `glut plugin` and the Plugins tab for [plugins](configuration.md#plugins), and how the
  [security model](security.md#plugins) holds them.
- The [editor protocol](editor-protocol.md), for a plugin of your own.
