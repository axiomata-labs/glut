//! Code mode (Glut 2, A, G2–G9): the model writes a short JavaScript that calls the run's tools as functions, and only
//! what the script prints or returns comes back — a large result is filtered inside the script instead of riding along
//! in every later step. After Pi's `codemode` (pi.dev/docs/latest/codemode), not a copy of it.
//!
//! * **QuickJS through `rquickjs`** (G2): an async function body, so `await` and `return` work at the top. No Node, no
//!   `fetch`, no `require`, no file system, no timers — the only way out is `tools.<name>(args)`.
//! * **Every call from a script is a call of the run** (`run.rs`): the script's `tools.x(args)` sends a request over a
//!   channel, and the loop answers it on the same path as a direct call — the gate, the hooks, the events, the cap.
//!   Nothing here can call a tool on its own.
//! * **A script that waits for nothing** — a promise no call will ever settle — is ended at once: the loop sees the
//!   script pending with no request open (there are no timers that could still settle it).
//! * **Limits (G9)**: 256 MB per script, two scripts at a time per process, no time or call limit of its own — the run's
//!   deadline and its cancel interrupt a script, a busy loop included.
//! * **The engine is no wall**: its memory errors (RUSTSEC-2026-0709, 2026-12) are this process's. Keep `rquickjs` at
//!   the newest release. Nor can Glut end every script for certain: the engine goes on after an interrupt in places. The
//!   ways a script takes by accident are closed ([`Engine`], [`level`], the prelude), not every one written on purpose — a `length`
//!   that changes after the guard read it, `concat` with an endless argument. Only a patched engine or a process of
//!   its own would close those.

use std::collections::HashMap;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rquickjs::context::intrinsic;
use rquickjs::prelude::Async;
use rquickjs::{
    AsyncContext, AsyncRuntime, CatchResultExt, CaughtError, Ctx, Function, JobError, Promise,
    Value as JsValue, qjs,
};
use serde_json::{Value, json};
use tokio::sync::{Semaphore, mpsc, oneshot};

use crate::model::ToolSpec;
use crate::results::ResultStore;

/// The tool's name.
pub(crate) const NAME: &str = "codemode";

tokio::task_local! {
    /// The current future runs a call of a script's ([`as_script`]).
    static SCRIPT: ();
}

/// Runs `future` as a call a script waits for.
pub(crate) async fn as_script<F: Future>(future: F) -> F::Output {
    SCRIPT.scope((), future).await
}

/// Whether the current future runs a call of a script's: its next line takes what a call answers for done.
pub(crate) fn is_script() -> bool {
    SCRIPT.try_with(|()| ()).is_ok()
}

/// Memory one script may use (G9, as Pi).
const MEMORY_LIMIT_BYTES: usize = 256 * 1024 * 1024;
/// What a script's memory limit grows by with each interrupt ([`Engine::end`]).
const INTERRUPT_BYTES: usize = 64 * 1024;
/// The most the interrupts add to it together: a script that goes on all the same must not take the machine's memory.
const MAX_INTERRUPT_BYTES: usize = 16 * 1024 * 1024;
/// Scripts running at once in this process (G9, as Pi): each holds a whole JavaScript runtime.
const MAX_SCRIPTS: usize = 2;
/// What a script's output may hand back, in characters (~10k tokens, G9); beyond it head and tail stay, the whole goes
/// into the run's result store.
pub(crate) const MAX_OUTPUT_CHARS: usize = 40_000;
/// What the tool's description may spend on the tools' declarations, in characters (~3k tokens, as Pi's budget).
const DECLARATION_BUDGET_CHARS: usize = 12_000;
/// Most hits `searchTools` returns.
const MAX_SEARCH_HITS: usize = 20;
/// Up to this many tools behind code are declared in full; more are summed up per server and found by search.
const DECLARE_BEHIND_MAX: usize = 10;
/// `store()`: one value, and all values of a run together, in characters (as Pi).
const MAX_STORED_VALUE_CHARS: usize = 262_144;
const MAX_STORED_TOTAL_CHARS: usize = 1_048_576;
/// `store()`: a key's length and how many keys a run keeps.
const MAX_STORED_KEY_CHARS: usize = 200;
const MAX_STORED_KEYS: usize = 1_000;
/// Largest arguments of one tool call from a script: a call's arguments are text the loop holds while it works.
const MAX_ARGUMENT_BYTES: usize = 1_048_576;

static SCRIPTS: Semaphore = Semaphore::const_new(MAX_SCRIPTS);

/// The JavaScript a script gets: everything QuickJS offers **but regular expressions** (neither `RegExp` nor the
/// compiler regex literals need). The bundled quickjs-ng has an open advisory, GHSA-rxpx-wj25-jhqq (2026-07): compiling
/// a regex after an out-of-memory writes past its buffer — in this process, from a script a prompt can steer. Whether
/// rquickjs 0.15.0's snapshot holds its fix is not checked; bring them back only once it is. A script uses the string
/// methods instead.
type Intrinsics = (
    intrinsic::Date,
    intrinsic::Eval,
    intrinsic::Json,
    intrinsic::Proxy,
    intrinsic::MapSet,
    intrinsic::TypedArrays,
    intrinsic::Promise,
    intrinsic::WeakRef,
    intrinsic::DOMException,
);

/// One of the [`MAX_SCRIPTS`] places to run a script, held while it runs. Taken by the caller before [`run`] starts:
/// a script waiting for a place is no script waiting on nothing (the loop's stuck check).
pub(crate) async fn slot() -> Option<tokio::sync::SemaphorePermit<'static>> {
    SCRIPTS.acquire().await.ok()
}

/// The line that stands for the output dropped past [`MAX_BUFFERED_CHARS`].
const DROPPED: &str = "[… more output dropped: the script printed too much]";

/// What a script's lines may add up to before the rest is dropped, in characters: the model gets at most
/// [`MAX_OUTPUT_CHARS`] anyway, and a loop printing forever must not fill the memory outside QuickJS's limit.
const MAX_BUFFERED_CHARS: usize = 10 * MAX_OUTPUT_CHARS;

/// One call a script makes: the tool, its arguments as JSON text, and where the answer goes.
pub(crate) struct Request {
    pub name: String,
    pub arguments: String,
    pub reply: oneshot::Sender<(bool, String)>,
}

/// What the script can find: every tool the run offers it, with its spec.
#[derive(Debug, Clone, Default)]
pub(crate) struct Catalog {
    pub specs: Vec<ToolSpec>,
}

impl Catalog {
    fn search(&self, query: &str) -> Value {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let hits: Vec<Value> = self
            .specs
            .iter()
            .filter(|spec| {
                let text = format!("{} {}", spec.name, spec.description).to_lowercase();
                words.iter().all(|w| text.contains(w))
            })
            .take(MAX_SEARCH_HITS)
            .map(|spec| json!({ "name": spec.name, "description": first_sentence(&spec.description) }))
            .collect();
        Value::Array(hits)
    }

    fn describe(&self, name: &str) -> Value {
        self.specs
            .iter()
            .find(|spec| spec.name == name)
            .map_or(Value::Null, |spec| {
                json!({ "name": spec.name, "description": spec.description, "parameters": spec.parameters })
            })
    }

    fn names(&self) -> Value {
        Value::Array(
            self.specs
                .iter()
                .map(|s| Value::String(s.name.clone()))
                .collect(),
        )
    }
}

/// The values a run's scripts keep with `store()`; a script's writes count only when it succeeds.
pub(crate) type Kept = Arc<Mutex<HashMap<String, String>>>;

/// What stops a script from outside: the run's stop flag, its cancel, its deadline.
pub(crate) struct Interrupt {
    pub stop: Arc<AtomicBool>,
    pub cancelled: Box<dyn Fn() -> bool + Send + Sync>,
    /// Whether the run's time is up.
    pub up: Box<dyn Fn() -> bool + Send + Sync>,
}

impl Interrupt {
    fn over(&self) -> bool {
        self.stop.load(Ordering::SeqCst) || (self.cancelled)() || (self.up)()
    }
}

/// How a script ended: whether it succeeded, and the text for the model.
pub(crate) struct Ended {
    pub ok: bool,
    pub text: String,
}

/// The spec the model sees: how to write a script, the direct tools as declarations, and the servers whose tools are
/// reached only from a script (G3).
pub(crate) fn spec(direct: &[ToolSpec], deferred: &[ToolSpec]) -> ToolSpec {
    let mut description = String::from(
        "Run JavaScript — the body of an async function: use `await` and `return` — in a sandbox without file \
         system, network or timers. Call tools as `await tools.<name>({...args})`: each resolves to the tool's text \
         output as text — print it as it is, do not JSON.stringify it again; JSON.parse it when it is JSON — and rejects with an Error when the call fails or is refused. Only what \
         you print (`text(...)`, `console.log(...)`) and `return` comes back to you — filter and summarize large \
         results inside the script, and run independent calls together with `Promise.all`/`Promise.allSettled`. \
         `store(key, value)` / `load(key)` keep small JSON values for later scripts of this run. `searchTools(query)` \
         → [{name, description}], `describeTool(name)` → its argument schema, `ALL_TOOLS` → every name. A tool's text \
         that starts with `error: ` counts as its failure. Regular expressions are not available — use the string \
         methods. A failed call stays done; a script cannot start another \
         script or a subagent.",
    );
    let direct_declared = declarations(direct);
    if !direct_declared.is_empty() {
        description.push_str("\n\nTools:\n");
        description.push_str(&direct_declared);
    }
    if deferred.len() <= DECLARE_BEHIND_MAX {
        // A few, as a skill that declares its MCP tools has them: named exactly, no search step (measured 2026-10-20 —
        // a model guessed `tools.calendar_calendars` and spent a turn on searchTools()).
        let declared = declarations(deferred);
        if !declared.is_empty() {
            description.push_str("\n\nTools reached only from a script:\n");
            description.push_str(&declared);
        }
    } else {
        description.push_str(
            "\n\nMore tools, reached only from a script — find them with searchTools():\n",
        );
        description.push_str(&servers(deferred));
    }
    ToolSpec {
        name: NAME.into(),
        description,
        parameters: json!({
            "type": "object",
            "properties": {
                "code": { "type": "string", "description": "The JavaScript to run (raw source, no markdown fence)." }
            },
            "required": ["code"]
        }),
    }
}

/// `tools.read_file(args: {path: string, offset?: number}): Promise<string> // first sentence` per tool, within the
/// budget; past it only the names.
fn declarations(specs: &[ToolSpec]) -> String {
    let mut out = String::new();
    let mut rest = Vec::new();
    for spec in specs {
        let line = format!(
            "{}(args: {}): Promise<string> // {}\n",
            accessor(&spec.name),
            type_of(&spec.parameters),
            first_sentence(&spec.description)
        );
        if out.len() + line.len() > DECLARATION_BUDGET_CHARS {
            rest.push(spec.name.as_str());
        } else {
            out.push_str(&line);
        }
    }
    if !rest.is_empty() {
        out.push_str(&format!(
            "(also: {} — describeTool() gives their arguments)\n",
            rest.join(", ")
        ));
    }
    out
}

/// How a script names the tool `name`: `tools.read_file`, or `tools["plugin__test-summary__run"]` where the name is
/// no JavaScript identifier (a plugin's id holds `-`) and `tools.<name>` would read as a subtraction.
fn accessor(name: &str) -> String {
    let mut chars = name.chars();
    let identifier = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
    if identifier {
        format!("tools.{name}")
    } else {
        format!("tools[{}]", serde_json::Value::from(name))
    }
}

/// One line per MCP server: its name, how many tools, a few of them.
fn servers(specs: &[ToolSpec]) -> String {
    let mut by_server: Vec<(String, Vec<&str>)> = Vec::new();
    for spec in specs {
        let server = spec
            .name
            .strip_prefix("mcp__")
            .and_then(|rest| rest.split_once("__"))
            .map_or("other", |(server, _)| server)
            .to_owned();
        match by_server.iter_mut().find(|(s, _)| *s == server) {
            Some((_, names)) => names.push(&spec.name),
            None => by_server.push((server, vec![&spec.name])),
        }
    }
    by_server
        .iter()
        .map(|(server, names)| {
            let shown: Vec<&str> = names.iter().take(4).copied().collect();
            format!(
                "{server}: {} tools (e.g. {})\n",
                names.len(),
                shown.join(", ")
            )
        })
        .collect()
}

/// A JSON schema as a TypeScript-like type, one level deep.
fn type_of(schema: &Value) -> String {
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return "{}".into();
    };
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|r| r.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    // Sorted: `serde_json` keeps the schema's order or not depending on a feature another crate may switch on, and
    // the description must not change between builds (the prompt's cached head).
    let mut properties: Vec<(&String, &Value)> = properties.iter().collect();
    properties.sort_by(|a, b| a.0.cmp(b.0));
    let fields: Vec<String> = properties
        .into_iter()
        .map(|(name, prop)| {
            let optional = if required.contains(&name.as_str()) {
                ""
            } else {
                "?"
            };
            let kind = match prop.get("type").and_then(Value::as_str) {
                Some("integer") => "number",
                Some("array") => "any[]",
                Some("object") => "object",
                Some(other) => other,
                None => "any",
            };
            format!("{name}{optional}: {kind}")
        })
        .collect();
    format!("{{{}}}", fields.join(", "))
}

fn first_sentence(text: &str) -> &str {
    let end = text.find(". ").map_or(text.len(), |i| i + 1);
    text[..end].trim()
}

/// The script's source from the call's arguments.
pub(crate) fn code_of(arguments: &str) -> Result<String, String> {
    match serde_json::from_str::<Value>(arguments) {
        Ok(Value::Object(args)) => match args.get("code").and_then(Value::as_str) {
            Some(code) if !code.trim().is_empty() => Ok(strip_fence(code).to_owned()),
            _ => Err("`code` (the JavaScript to run) is required".into()),
        },
        Ok(_) => Err("the arguments must be a JSON object".into()),
        Err(err) => Err(format!("the arguments are not valid JSON: {err}")),
    }
}

/// A model that wraps the code in a markdown fence anyway is forgiven.
fn strip_fence(code: &str) -> &str {
    let trimmed = code.trim();
    let Some(rest) = trimmed.strip_prefix("```") else {
        return code;
    };
    let body = rest.split_once('\n').map_or("", |(_, body)| body);
    body.trim_end()
        .strip_suffix("```")
        .unwrap_or(body)
        .trim_end()
}

/// The JavaScript every script runs behind: the globals, built on the few Rust functions below.
const PRELUDE: &str = r#"
// Setting the first leaks its old value, and the engine aborts Glut's process over a leak when the script ends; a
// function in either is called where the interrupt gets lost.
for (const [name, value] of [["stackTraceLimit", 10], ["prepareStackTrace", undefined]])
  Object.defineProperty(Error, name, { value, writable: false, configurable: false });
// Builtins that walk an array's length natively never meet the interrupt: a long one would hold the run's thread past
// its deadline and a stop. No real array of a script comes near this length.
(() => {
  const MAX_LENGTH = 5000000;
  const guard = (owner, name, lengthOf) => {
    const original = owner[name];
    if (typeof original !== "function") return;
    Object.defineProperty(owner, name, {
      value: function (...a) {
        if (lengthOf(this, a) > MAX_LENGTH) throw new RangeError("arrays longer than 5000000 are not supported");
        return original.apply(this, a);
      },
      writable: true, configurable: true,
    });
  };
  const length = (x) => { try { return Number(x?.length) || 0; } catch (_) { return Infinity; } };
  for (const name of Object.getOwnPropertyNames(Array.prototype))
    if (name !== "constructor") guard(Array.prototype, name, (self) => length(self));
  guard(Array, "from", (_, a) => length(a[0]));
})();
globalThis.__str = (v) => typeof v === "string" ? v : (v === undefined ? "undefined" : (JSON.stringify(v, null, 2) ?? String(v)));
globalThis.text = (...a) => __emit(a.map(__str).join(" "));
globalThis.console = Object.freeze({
  log: (...a) => __emit(a.map(__str).join(" ")),
  info: (...a) => __emit(a.map(__str).join(" ")),
  warn: (...a) => __emit("warn: " + a.map(__str).join(" ")),
  error: (...a) => __emit("error: " + a.map(__str).join(" ")),
});
globalThis.tools = new Proxy({}, {
  get(_, name) {
    if (typeof name !== "string") return undefined;
    return async (args) => {
      const [ok, out] = JSON.parse(await __call(name, JSON.stringify(args ?? {})));
      if (!ok) throw new Error(out);
      return out;
    };
  },
});
globalThis.searchTools = (q) => JSON.parse(__search(String(q ?? "")));
globalThis.describeTool = (n) => JSON.parse(__describe(String(n)));
globalThis.ALL_TOOLS = Object.freeze(JSON.parse(__names()));
globalThis.store = (k, v) => { __store(String(k), JSON.stringify(v ?? null)); };
globalThis.load = (k) => { const s = __load(String(k)); return s == null ? undefined : JSON.parse(s); };
"#;

/// Runs `code`; every tool call goes out through `requests` and is answered by the caller. Returns how it ended.
pub(crate) async fn run(
    code: String,
    catalog: Arc<Catalog>,
    kept: Kept,
    store: ResultStore,
    interrupt: Interrupt,
    requests: mpsc::Sender<Request>,
) -> Ended {
    let runtime = match AsyncRuntime::new() {
        Ok(runtime) => runtime,
        Err(err) => return failed(format!("the script runtime could not start: {err}")),
    };
    runtime.set_memory_limit(MEMORY_LIMIT_BYTES).await;
    let context = match AsyncContext::custom::<Intrinsics>(&runtime).await {
        Ok(context) => context,
        Err(err) => return failed(format!("the script runtime could not start: {err}")),
    };
    let mut engine = context.with(|ctx| Engine::of(&ctx)).await;
    let interrupted = Arc::new(AtomicBool::new(false));
    let noted = Arc::clone(&interrupted);
    runtime
        .set_interrupt_handler(Some(Box::new(move || {
            let over = interrupt.over();
            if over {
                noted.store(true, Ordering::SeqCst);
                engine.end();
            }
            over
        })))
        .await;
    let output: Arc<Mutex<Vec<String>>> = Arc::default();
    let staged: Kept = Arc::new(Mutex::new(
        kept.lock().unwrap_or_else(|p| p.into_inner()).clone(),
    ));
    let result = {
        let output = Arc::clone(&output);
        let staged = Arc::clone(&staged);
        let evaluated = context
            .async_with(async move |ctx| {
                evaluate(ctx, code, catalog, output, staged, requests).await
            })
            .await;
        match evaluated {
            Ok(result) => result,
            Err(job) => Err(reason(&context, &job).await),
        }
    };
    // An interrupted script did not finish, even if it swallowed the interrupt and returned.
    let result = if interrupted.load(Ordering::SeqCst) {
        Err("interrupted: its time ran out, or it was stopped".into())
    } else {
        result
    };
    let mut text = output.lock().unwrap_or_else(|p| p.into_inner()).join("\n");
    let ok = match result {
        Ok(Some(returned)) => {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&returned);
            true
        }
        Ok(None) => true,
        Err(error) => {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&format!("Script error: {error}"));
            false
        }
    };
    if ok {
        *kept.lock().unwrap_or_else(|p| p.into_inner()) =
            staged.lock().unwrap_or_else(|p| p.into_inner()).clone();
    }
    if text.trim().is_empty() {
        text = "(the script printed and returned nothing)".into();
    }
    Ended {
        ok,
        text: bounded(text, &store),
    }
}

/// The engine a script runs in, for its interrupt handler: what ends a script the interrupt alone does not. Thrown
/// inside a `Promise`'s executor or a `then`, the engine turns the interrupt into a rejected promise and goes on, so a
/// script that keeps calling such functions would hold the run's thread forever. After Foundation's `axiomata-script`
/// (aa0c071), which code mode is to move to: a fix belongs there first.
struct Engine {
    context: NonNull<qjs::JSContext>,
    memory_bytes: usize,
    /// Whether the job that ends the script is queued.
    ending: bool,
}

// SAFETY: the pointer is used only in the runtime's own interrupt handler, which the engine calls on the thread that
// runs it, under the runtime's lock.
unsafe impl Send for Engine {}

impl Engine {
    fn of(ctx: &Ctx<'_>) -> Self {
        Self {
            context: ctx.as_raw(),
            memory_bytes: MEMORY_LIMIT_BYTES,
            ending: false,
        }
    }

    /// Ends the script as far as the engine lets a host do it, by two means. Its stack is taken, so that a function
    /// called from another fails instead of running until the next interrupt. And a job that fails is queued: the jobs
    /// stop there, however many the script queues after it.
    fn end(&mut self) {
        // SAFETY: called from the interrupt handler of this context's runtime, so both are alive and this thread has
        // the lock. The limits are numbers the engine sets; a stack of 0 would mean none, hence one byte. The job takes
        // no arguments, and the engine frees it with the runtime should it never run.
        unsafe {
            let context = self.context.as_ptr();
            let runtime = qjs::JS_GetRuntime(context);
            qjs::JS_SetMaxStackSize(runtime, 1);
            // Room for the interrupt's error, each time: without it the engine throws `null`, which a script can catch.
            self.memory_bytes =
                (self.memory_bytes + INTERRUPT_BYTES).min(MEMORY_LIMIT_BYTES + MAX_INTERRUPT_BYTES);
            qjs::JS_SetMemoryLimit(runtime, self.memory_bytes as _);
            if !self.ending {
                self.ending =
                    qjs::JS_EnqueueJob(context, Some(ending_job), 0, std::ptr::null_mut()) == 0;
            }
        }
    }
}

/// The job that ends an interrupted script: it fails, and a failed job ends the evaluation.
unsafe extern "C" fn ending_job(
    context: *mut qjs::JSContext,
    _: std::ffi::c_int,
    _: *mut qjs::JSValue,
) -> qjs::JSValue {
    // SAFETY: the engine calls a job with its live context; the text is a constant without a placeholder.
    unsafe { qjs::JS_ThrowInternalError(context, c"interrupted".as_ptr()) }
}

/// Queues [`level_job`], to run before whatever is queued from here on. Call it before each step out of which a script's
/// jobs come: its evaluation, and the answer to a tool call.
fn level(ctx: &Ctx<'_>) {
    // SAFETY: the context is alive, and the job takes no arguments. Without memory for it the script fails anyway.
    unsafe {
        qjs::JS_EnqueueJob(
            ctx.as_raw().as_ptr(),
            Some(level_job),
            0,
            std::ptr::null_mut(),
        );
    }
}

/// Tells the engine anew where its stack begins. `rquickjs` does so at each call from Rust, somewhere deep in a future;
/// the jobs queued by that call run from a shallower place, beyond the recorded start, where [`Engine::end`]'s one byte
/// refuses nothing (Linux, 2026-12-22). As a job itself this one stands where they do, and shallower than any function
/// they call.
unsafe extern "C" fn level_job(
    context: *mut qjs::JSContext,
    _: std::ffi::c_int,
    _: *mut qjs::JSValue,
) -> qjs::JSValue {
    // SAFETY: the engine calls a job with its live context.
    unsafe { qjs::JS_UpdateStackTop(qjs::JS_GetRuntime(context)) };
    qjs::JS_UNDEFINED
}

/// What a failed job threw: the interrupt, or an error where no script could catch it — in a callback of
/// `queueMicrotask` or of a `FinalizationRegistry`. Either ends the script.
async fn reason(context: &AsyncContext, job: &JobError) -> String {
    context
        .with(|ctx| match job.into_value(&ctx) {
            Ok(thrown) => said(CaughtError::from_error(&ctx, ctx.throw(thrown))),
            Err(_) => job.to_string(),
        })
        .await
}

/// An error as the model reads it. A thrown value that is no `Error` is named only if it is a string, a number or a
/// boolean: `rquickjs` would print an object's address in this process's memory.
fn said(error: CaughtError<'_>) -> String {
    let CaughtError::Value(value) = error else {
        return error.to_string();
    };
    value
        .as_string()
        .and_then(|text| text.to_string_lossy().ok())
        .or_else(|| value.as_number().map(|number| number.to_string()))
        .or_else(|| value.as_bool().map(|truth| truth.to_string()))
        .unwrap_or_else(|| "it threw a value that is no Error".into())
}

fn failed(reason: String) -> Ended {
    Ended {
        ok: false,
        text: format!("error: {reason}"),
    }
}

/// The script, run: `Ok(Some(text))` for a returned value, `Ok(None)` for none, `Err` with the error's message.
async fn evaluate<'js>(
    ctx: Ctx<'js>,
    code: String,
    catalog: Arc<Catalog>,
    output: Arc<Mutex<Vec<String>>>,
    kept: Kept,
    requests: mpsc::Sender<Request>,
) -> Result<Option<String>, String> {
    install(&ctx, catalog, output, kept, requests)
        .map_err(|err| format!("the script runtime could not start: {err}"))?;
    let source = format!("(async () => {{\n{code}\n}})()");
    level(&ctx);
    let promise: Promise = ctx.eval(source).catch(&ctx).map_err(said)?;
    let value: JsValue = promise.into_future().await.catch(&ctx).map_err(said)?;
    if value.is_undefined() {
        return Ok(None);
    }
    let shown: Function = ctx.globals().get("__str").map_err(|err| err.to_string())?;
    let text: String = shown.call((value,)).catch(&ctx).map_err(said)?;
    Ok(Some(text))
}

/// One call of a script's, sent to the loop and answered by it: whether it succeeded, and its text.
async fn answer(
    requests: &mpsc::Sender<Request>,
    name: String,
    arguments: String,
) -> (bool, String) {
    if arguments.len() > MAX_ARGUMENT_BYTES {
        let refused = format!("the arguments are larger than {MAX_ARGUMENT_BYTES} bytes");
        return (false, refused);
    }
    let ended = || (false, "the run ended".into());
    let (reply, answer) = oneshot::channel();
    let request = Request {
        name,
        arguments,
        reply,
    };
    match requests.send(request).await {
        Ok(()) => answer.await.unwrap_or_else(|_| ended()),
        Err(_) => ended(),
    }
}

/// The Rust side of the globals: emit, call, search, describe, names, store, load — then the prelude on top.
fn install<'js>(
    ctx: &Ctx<'js>,
    catalog: Arc<Catalog>,
    output: Arc<Mutex<Vec<String>>>,
    kept: Kept,
    requests: mpsc::Sender<Request>,
) -> rquickjs::Result<()> {
    let globals = ctx.globals();
    globals.set(
        "__emit",
        Function::new(ctx.clone(), move |line: String| {
            let mut lines = output.lock().unwrap_or_else(|p| p.into_inner());
            let buffered: usize = lines.iter().map(String::len).sum();
            if buffered + line.len() <= MAX_BUFFERED_CHARS {
                lines.push(line);
            } else if lines.last().is_none_or(|last| last != DROPPED) {
                lines.push(DROPPED.to_owned());
            }
        })?,
    )?;
    globals.set(
        "__call",
        Function::new(
            ctx.clone(),
            Async(move |ctx: Ctx<'js>, name: String, arguments: String| {
                let requests = requests.clone();
                async move {
                    let (ok, text) = answer(&requests, name, arguments).await;
                    level(&ctx);
                    Ok::<String, rquickjs::Error>(json!([ok, text]).to_string())
                }
            }),
        )?,
    )?;
    let search = Arc::clone(&catalog);
    globals.set(
        "__search",
        Function::new(ctx.clone(), move |query: String| {
            search.search(&query).to_string()
        })?,
    )?;
    let describe = Arc::clone(&catalog);
    globals.set(
        "__describe",
        Function::new(ctx.clone(), move |name: String| {
            describe.describe(&name).to_string()
        })?,
    )?;
    globals.set(
        "__names",
        Function::new(ctx.clone(), move || catalog.names().to_string())?,
    )?;
    let writes = Arc::clone(&kept);
    globals.set(
        "__store",
        Function::new(
            ctx.clone(),
            move |key: String, value: String| -> rquickjs::Result<()> {
                let mut map = writes.lock().unwrap_or_else(|p| p.into_inner());
                if value.chars().count() > MAX_STORED_VALUE_CHARS {
                    return Err(rquickjs::Error::new_from_js_message(
                        "value",
                        "store",
                        "the value is too large",
                    ));
                }
                let new_key = !map.contains_key(&key);
                if key.chars().count() > MAX_STORED_KEY_CHARS
                    || (new_key && map.len() >= MAX_STORED_KEYS)
                {
                    return Err(rquickjs::Error::new_from_js_message(
                        "key",
                        "store",
                        "too long a key, or too many keys",
                    ));
                }
                // Keys count too: many large keys with empty values would grow the map as well.
                let total: usize = map
                    .iter()
                    .filter(|(k, _)| **k != key)
                    .map(|(k, v)| k.chars().count() + v.chars().count())
                    .sum();
                if total + key.chars().count() + value.chars().count() > MAX_STORED_TOTAL_CHARS {
                    return Err(rquickjs::Error::new_from_js_message(
                        "value",
                        "store",
                        "the store is full",
                    ));
                }
                map.insert(key, value);
                Ok(())
            },
        )?,
    )?;
    globals.set(
        "__load",
        Function::new(ctx.clone(), move |key: String| -> Option<String> {
            kept.lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&key)
                .cloned()
        })?,
    )?;
    ctx.eval::<(), _>(PRELUDE)
}

/// The output as the model gets it: whole up to [`MAX_OUTPUT_CHARS`]; beyond, head and tail and the whole in `store`.
pub(crate) fn bounded(text: String, store: &ResultStore) -> String {
    crate::results::bounded(text, store, MAX_OUTPUT_CHARS)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn a_tool_whose_name_is_no_identifier_is_declared_in_brackets() {
        assert_eq!(accessor("read_file"), "tools.read_file");
        assert_eq!(
            accessor("plugin__test-summary__run"),
            r#"tools["plugin__test-summary__run"]"#
        );
        let declared = declarations(&[ToolSpec {
            name: "plugin__test-summary__run".into(),
            description: "Runs the tests.".into(),
            parameters: json!({"type": "object"}),
        }]);
        assert!(
            declared.starts_with(r#"tools["plugin__test-summary__run"](args"#),
            "{declared}"
        );
    }

    fn spec_of(name: &str, description: &str, parameters: Value) -> ToolSpec {
        ToolSpec {
            name: name.into(),
            description: description.into(),
            parameters,
        }
    }

    fn up_in(left: std::time::Duration) -> Box<dyn Fn() -> bool + Send + Sync> {
        let until = Instant::now() + left;
        Box::new(move || Instant::now() >= until)
    }

    fn interrupt() -> Interrupt {
        Interrupt {
            stop: Arc::default(),
            cancelled: Box::new(|| false),
            up: up_in(std::time::Duration::from_secs(30)),
        }
    }

    /// Runs `code` with the tool `echo` answered here, as the loop would answer it.
    async fn script(code: &str, kept: Kept) -> Ended {
        let (tx, mut rx) = mpsc::channel::<Request>(8);
        let catalog = Arc::new(Catalog {
            specs: vec![spec_of(
                "mcp__srv__echo",
                "Echoes text. More words.",
                json!({"type": "object"}),
            )],
        });
        let answering = tokio::spawn(async move {
            while let Some(request) = rx.recv().await {
                let args: Value = serde_json::from_str(&request.arguments).unwrap();
                let reply = match request.name.as_str() {
                    "echo" => (
                        true,
                        format!("echo:{}", args["text"].as_str().unwrap_or("")),
                    ),
                    other => (false, format!("not permitted: {other}")),
                };
                let _ = request.reply.send(reply);
            }
        });
        let ended = run(
            code.into(),
            catalog,
            kept,
            ResultStore::new("t"),
            interrupt(),
            tx,
        )
        .await;
        answering.abort();
        ended
    }

    #[tokio::test]
    async fn tools_are_awaited_in_parallel_and_only_the_output_comes_back() {
        let ended = script(
            r#"const [a, b] = await Promise.all([tools.echo({text: "x"}), tools.echo({text: "y"})]);
               console.log("got", a);
               text(b);
               return {n: 2};"#,
            Kept::default(),
        )
        .await;
        assert!(ended.ok, "{}", ended.text);
        assert_eq!(ended.text, "got echo:x\necho:y\n{\n  \"n\": 2\n}");
    }

    #[tokio::test]
    async fn a_refused_call_rejects_and_a_failed_script_keeps_its_partial_output() {
        let ended = script(
            r#"text("before");
               const settled = await Promise.allSettled([tools.nope({})]);
               text(settled[0].status, settled[0].reason.message);
               throw new Error("boom");"#,
            Kept::default(),
        )
        .await;
        assert!(!ended.ok);
        assert!(
            ended
                .text
                .starts_with("before\nrejected not permitted: nope"),
            "{}",
            ended.text
        );
        assert!(
            ended.text.contains("Script error: Error: boom"),
            "{}",
            ended.text
        );
    }

    #[tokio::test]
    async fn the_sandbox_has_no_way_out_but_the_tools() {
        let ended = script(
            "return [typeof fetch, typeof require, typeof setTimeout, typeof process, ALL_TOOLS.length].join(',')",
            Kept::default(),
        )
        .await;
        assert_eq!(ended.text, "undefined,undefined,undefined,undefined,1");
        let found = script(
            "return searchTools('ECHO text')[0].description",
            Kept::default(),
        )
        .await;
        assert_eq!(found.text, "Echoes text.");
    }

    #[tokio::test]
    async fn regular_expressions_are_not_there_but_the_string_methods_are() {
        let literal = script("return /a/.test('a')", Kept::default()).await;
        assert!(!literal.ok, "{}", literal.text);
        let constructed = script("return new RegExp('a').test('a')", Kept::default()).await;
        assert!(
            !constructed.ok && constructed.text.contains("RegExp"),
            "{}",
            constructed.text
        );
        let strings = script(
            "return ['a,b'.split(',').length, 'xay'.includes('a'), 'a-b'.replaceAll('-', '+')].join(' ')",
            Kept::default(),
        )
        .await;
        assert_eq!(strings.text, "2 true a+b");
    }

    #[tokio::test]
    async fn store_keeps_values_only_from_scripts_that_succeed() {
        let kept = Kept::default();
        assert!(
            script("store('a', {v: 1}); return load('a').v", Arc::clone(&kept))
                .await
                .ok
        );
        let failed = script("store('b', 2); throw new Error('no')", Arc::clone(&kept)).await;
        assert!(!failed.ok);
        let read = script("return [load('a').v, load('b')].join(',')", kept).await;
        assert_eq!(read.text, "1,");
    }

    #[tokio::test]
    async fn a_busy_loop_ends_at_the_deadline() {
        let (tx, _rx) = mpsc::channel(8);
        let ended = run(
            "while (true) {}".into(),
            Arc::default(),
            Kept::default(),
            ResultStore::new("t"),
            Interrupt {
                stop: Arc::default(),
                cancelled: Box::new(|| false),
                up: up_in(std::time::Duration::from_millis(200)),
            },
            tx,
        )
        .await;
        assert!(
            !ended.ok && ended.text.contains("interrupted"),
            "{}",
            ended.text
        );
    }

    #[tokio::test]
    async fn a_busy_loop_after_an_await_ends_at_the_deadline_too() {
        let (tx, _rx) = mpsc::channel(8);
        let ended = run(
            "text('before'); await null; while (true) {}".into(),
            Arc::default(),
            Kept::default(),
            ResultStore::new("t"),
            Interrupt {
                stop: Arc::default(),
                cancelled: Box::new(|| false),
                up: up_in(std::time::Duration::from_millis(200)),
            },
            tx,
        )
        .await;
        assert!(
            !ended.ok && ended.text.contains("before") && ended.text.contains("interrupted"),
            "{}",
            ended.text
        );
    }

    /// Runs `code` with 200 ms to live, on a thread of its own: a script that goes on would hold its thread, with every
    /// timer on it. `None` if it still runs long after — very long: each interrupt ends one level of a nested script, and
    /// hundreds of levels take an unoptimised build on a small busy machine 20 seconds.
    fn past_its_deadline(code: &'static str, kept: Kept) -> Option<Ended> {
        let (done, ended) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // Nobody answers: a tool call fails at once.
            let (tx, _) = mpsc::channel(8);
            let interrupt = Interrupt {
                stop: Arc::default(),
                cancelled: Box::new(|| false),
                up: up_in(std::time::Duration::from_millis(200)),
            };
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let store = ResultStore::new("t");
            let ended =
                runtime.block_on(run(code.into(), Arc::default(), kept, store, interrupt, tx));
            let _ = done.send(ended);
        });
        ended.recv_timeout(std::time::Duration::from_secs(120)).ok()
    }

    /// The engine turns an interrupt inside an executor or a `then` into a rejected promise, and a native walk over an
    /// array never meets one.
    #[test]
    fn a_script_that_swallows_the_interrupt_ends_all_the_same() {
        for code in [
            "text('a'); for (;;) new Promise(() => { for (;;) {} });",
            "text('a'); const t = { then() { for (;;) {} } }; \
             const again = () => { Promise.resolve(t).catch(again); }; again(); for (;;) await null;",
            "text('a'); for (;;) new Promise((done) => done({ get then() { for (;;) {} } }));",
            "text('a'); await null; for (;;) { try { new Promise(() => { for (;;) {} }); } catch {} }",
            "text('a'); const deep = () => { for (;;) { try { new Promise(deep); } catch {} } }; deep();",
            "text('a'); const again = async () => { for (;;) { try { await { then() { for (;;) {} } }; } catch {} } }; \
             await Promise.all([again(), again(), again()]);",
            // A chain of jobs, each queuing the next before it loops.
            "text('a'); const t = { then(done) { done(t); for (;;) {} } }; await t;",
            // The same with its memory full.
            "text('a'); const held = []; try { for (;;) held.push(new Array(1000).fill(0)); } catch {} \
             held.length -= 2; const t = { then(done) { done(t); for (;;) {} } }; await t;",
            // What the engine calls while it makes an error.
            "text('a'); try { Error.prepareStackTrace = () => { for (;;) {} }; } catch {} \
             for (;;) { try { null.x } catch {} }",
            "text('a'); try { Error.stackTraceLimit = { valueOf() { for (;;) {} } }; } catch {} \
             for (;;) { try { null.x } catch {} }",
            // The same loops in what runs after a tool call's answer, and in a job of their own.
            "text('a'); try { await tools.x({}); } catch {} \
             for (;;) { try { new Promise(() => { for (;;) {} }); } catch {} }",
            "text('a'); try { await Promise.all([tools.x({}), tools.y({})]); } catch {} await null; \
             for (;;) new Promise(() => { for (;;) {} });",
            "text('a'); queueMicrotask(() => { for (;;) new Promise(() => { for (;;) {} }); }); \
             await new Promise(() => {});",
            "text('a'); try { await tools.x({}); } catch {} \
             queueMicrotask(() => { for (;;) new Promise(() => { for (;;) {} }); }); await tools.y({});",
            "text('a'); for (;;) { try { Array.prototype.reverse.call({ length: 2 ** 53 - 1 }); } catch {} }",
        ] {
            let ended = past_its_deadline(code, Kept::default())
                .unwrap_or_else(|| panic!("runs on: {code}"));
            // The one that fills its memory may be done with it before its time is up: that ends it as well.
            let ends = ["interrupted", "Error: out of memory"]
                .map(|why| format!("a\nScript error: {why}"));
            assert!(
                !ended.ok && ends.iter().any(|end| ended.text.starts_with(end.as_str())),
                "{code}: {}",
                ended.text
            );
        }
    }

    #[test]
    fn an_interrupted_script_that_returns_did_not_finish() {
        let kept = Kept::default();
        let code = "store('k', 1); await null; new Promise(() => { for (;;) {} });";
        let ended = past_its_deadline(code, Arc::clone(&kept)).expect("runs on");
        assert!(!ended.ok, "{}", ended.text);
        assert!(kept.lock().unwrap().is_empty());
    }

    /// Setting the first twice aborted the process when the script ended.
    #[tokio::test]
    async fn how_errors_are_made_is_not_the_scripts_to_change() {
        let ended = script(
            r#"for (const value of [{}, 0]) { try { Error.stackTraceLimit = value; } catch {} }
               for (const name of ["stackTraceLimit", "prepareStackTrace"]) {
                   try { Object.defineProperty(Error, name, { value: 1 }); text("changed"); } catch {}
                   try { delete Error[name]; text("deleted"); } catch {}
               }
               return [Error.stackTraceLimit, typeof Error.prepareStackTrace].join(" ");"#,
            Kept::default(),
        )
        .await;
        assert!(
            ended.ok && ended.text.ends_with("10 undefined"),
            "{}",
            ended.text
        );
        assert!(!ended.text.contains("changed"), "{}", ended.text);
    }

    #[tokio::test]
    async fn arrays_work_up_to_a_length_no_script_needs() {
        let ended = script(
            "return [[3, 1, 2].sort().join(''), Array.from({length: 3}, (_, i) => i).length, \
             new Array(4000000).fill(1).indexOf(2)].join(' ')",
            Kept::default(),
        )
        .await;
        assert_eq!(ended.text, "123 3 -1");
        let long = script("return new Array(5000001).fill(1)", Kept::default()).await;
        assert!(
            !long.ok && long.text.contains("not supported"),
            "{}",
            long.text
        );
    }

    #[tokio::test]
    async fn a_thrown_value_shows_no_address_of_the_process() {
        for (thrown, says) in [
            ("{}", "it threw a value that is no Error"),
            ("'plain'", "plain"),
            ("42", "42"),
            ("false", "false"),
            ("new Error('why')", "Error: why"),
        ] {
            for code in [
                format!("throw {thrown};"),
                format!("queueMicrotask(() => {{ throw {thrown}; }}); await null; await null;"),
            ] {
                let ended = script(&code, Kept::default()).await;
                assert!(
                    !ended.ok
                        && ended.text.starts_with(&format!("Script error: {says}"))
                        && !ended.text.contains("0x"),
                    "{code}: {}",
                    ended.text
                );
            }
        }
    }

    /// An error thrown where nothing can catch it ends the script and is said, never lost.
    #[tokio::test]
    async fn an_error_in_a_queued_job_fails_the_script() {
        let ended = script(
            "text('before'); queueMicrotask(() => { throw new Error('boom') }); await null; await null; return 'ok'",
            Kept::default(),
        )
        .await;
        assert!(
            !ended.ok && ended.text.contains("before") && ended.text.contains("boom"),
            "{}",
            ended.text
        );
    }

    /// RUSTSEC-2026-0709, by quickjs-ng's own cases: `clear` freed a record an iterator still held, `unregister` an
    /// entry it had yet to visit.
    #[tokio::test]
    async fn clearing_what_an_iterator_or_a_registry_still_holds_is_safe() {
        let ended = script(
            r#"
            for (let round = 0; round < 50; round++) {
                const m = new Map([["a", 0], ["b", 0]]);
                let it = m.keys();
                it.next(); it.next();
                m.delete("b"); m.set("a", it);
                it = null;
                m.clear();
                const registry = new FinalizationRegistry(() => {});
                const token = {}, first = {};
                let second = {};
                registry.register(first, second, token);
                registry.register(second, 42, token);
                second = undefined;
                if (m.size !== 0 || !registry.unregister(token)) throw new Error("wrong");
            }
            return "held";
            "#,
            Kept::default(),
        )
        .await;
        assert!(ended.ok && ended.text == "held", "{}", ended.text);
    }

    #[test]
    fn long_output_keeps_head_and_tail_and_the_whole_in_the_store() {
        let store = ResultStore::new("s");
        let text = format!("{}{}", "h".repeat(MAX_OUTPUT_CHARS), "t".repeat(100));
        let shown = bounded(text.clone(), &store);
        assert!(shown.starts_with('h') && shown.ends_with('t') && shown.contains("id \"s-1\""));
        assert!(store.read("s-1", 0).unwrap().starts_with(&"h".repeat(100)));
    }

    #[test]
    fn the_description_declares_direct_tools_and_names_the_servers_behind_code() {
        let direct = [spec_of(
            "read_file",
            "Read a file. Long ones in parts.",
            json!({"type":"object","properties":{"path":{"type":"string"},"offset":{"type":"integer"}},"required":["path"]}),
        )];
        let deferred = [
            spec_of("mcp__apple_mail__search", "Search mail.", json!({})),
            spec_of("mcp__apple_mail__move", "Move mail.", json!({})),
        ];
        let spec = spec(&direct, &deferred);
        assert!(spec.description.contains("tools.read_file(args: {offset?: number, path: string}): Promise<string> // Read a file."));
        // Two tools behind code are declared in full; twelve are summed up per server.
        assert!(spec.description.contains(
            "Tools reached only from a script:\ntools.mcp__apple_mail__search(args: {}): Promise<string> // Search mail."
        ));
        let many: Vec<ToolSpec> = (0..12)
            .map(|i| spec_of(&format!("mcp__apple_mail__t{i}"), "T.", json!({})))
            .collect();
        assert!(
            super::spec(&direct, &many)
                .description
                .contains("apple_mail: 12 tools (e.g. mcp__apple_mail__t0")
        );
        assert_eq!(
            code_of(r#"{"code":"```js\nreturn 1\n```"}"#).unwrap(),
            "return 1"
        );
        assert!(code_of(r#"{"code":"  "}"#).is_err());
    }
}
