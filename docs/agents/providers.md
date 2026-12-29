# Providers, keys and what an answer costs

For whoever changes this code; the rules in short stand in [`AGENTS.md`](../../AGENTS.md).

## A provider's key is bound to its host and never comes from `GLUT_API_KEY`

*`crates/glut/src/providers/`*

Providers live in `~/.glut/providers.json` (a file of their own — Glut rewrites it, never the owner's `settings.json`),
keys in the Keychain or `~/.glut/credentials.json` (0600 from the first byte, `write_replacing`) under the account
`<id>@<host>`, so a root changed in the file finds no key instead of sending the old one elsewhere. `GLUT_API_KEY`
belongs to a one-off `--base-url` (and to hosts like Axiomata) only.

Windows' Credential Manager is not safe from two that use it at once: what one deletes comes back with what the other
writes, and what one just wrote may go (measured on Windows 11). Every call of Glut's there waits for its turn
(`vault::Turn`, a mutex all of the owner's Gluts share by its name); another program's may still get in between.
On macOS the file store is read only by a build with the feature `dev-keys` (T87, `secrets::FILE_ALLOWED`;
`scripts/install-dev.sh` sets it, `glut providers store file|keychain` moves the keys): a build for others keeps the
Keychain alone.

Every provider key variable — the catalog's and the owner's `keyEnv` — is kept out of MCP headers' `${…}`
(`mcp::client::header_value`); a new catalog entry gets a variable of its own (a coding plan's key is not its
pay-as-you-go key). `ModelEndpoint.versioned`: a provider's root already holds its version.

## A subscription's tokens live in the secret store and renew under a lock

*PV4, `crates/glut/src/subscription/`*

A sign-in (ChatGPT's plan) keeps a `Record` under `<id>@<host>` like a key; a run's model asks a `Credential` for the
bearer at every call — never put it in `ModelEndpoint::api_key` beyond fetching a model list. Its refresh token rotates:
renew only under `Lock::take` after reading the store again, or two windows sign each other out. The ID token is
verified in full (`chatgpt::verify`); Glut never borrows another tool's client or tokens, and never drives another
harness for a subscription (owner, PV4 Q3). OpenRouter's sign-in (PV4b) hands out a plain key: keep it through
`providers::keep_signed_key`, which refuses an entry whose root left OpenRouter's host. A loop or a plan's run on a plan
(`catalog::Plan`) counts tokens, since its use has no price.

## A gateway's model is routed before its client is made

*PV3b, OpenCode Zen/Go, `Protocol::Gateway`*

One root, each model on the part that speaks its API, told by the model list (models.dev). Every client (`Model::new`,
`Model::signed`) from a resolved provider goes through `providers::route` with the list — `Model::new` refuses
`Gateway`. Anthropic's betas and fallbacks are never sent through the gateway (`is_opencode`).

## Anthropic's thinking blocks are signed

*PV3, `crates/glut/src/anthropic.rs`*

They travel in `Message::reasoning_details` exactly as the API sent them and go back unchanged — a block edited, cut or
merged is refused. The newest models also bind a block to the history it was made in; Glut's compaction changes that
history, so every adaptive-thinking request but one through OpenCode's gateway sends `prefix_mismatch_behavior:
"drop_block"` (beta `thinking-binding-controls-2026-08-01`). Never send `budget_tokens` or `thinking: disabled` to them,
nor `temperature`.

## A server at home is asked more than its list

*`models::seeing_at_home`*

Pictures a model asks for are shown only to one known to see them (`Config::sees_images`), and `/v1/models` of Ollama
and LM Studio says nothing of it. So a server without a key is asked on its own addresses: `/api/tags` (Ollama 0.40
tells it there, though its documentation does not say so; an older one at `/api/show`, model by model), LM Studio's
`/api/v1/models`, then `/api/v0/models`. No answer leaves it unknown, and so does llama.cpp's `multimodal`: said to be
blind, a model would be refused the pictures the owner attaches, too. The context windows told there are the largest a
model could have, not the one it runs with: never take them.

## What an answer cost is written down in one place

*`crates/glut/src/spending.rs`, `Model::set_books`*

The `Model` itself counts each reply and each warm-up into `~/.glut/spending/<month>.jsonl`, whoever asked for it —
never a surface, or a call is counted twice or not at all. A new place that builds a `Model` for the owner's runs gives
it its `Books` (a plan's without prices); a host's fixed engine keeps its own. The books only tell and warn
(`glut_app::spending`): nothing a run may do hangs on them.
