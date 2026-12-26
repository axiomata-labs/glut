//! `glut run --trajectory`: the run as one ATIF file (Agent Trajectory Interchange Format 1.8, Harbor's RFC 0001), which
//! benchmarks on Harbor and their viewers read.
//!
//! Made from the run's events alone, so it holds what the JSON lines hold: arguments and results as they were cut there
//! and masked. Written anew every few seconds, not only at the end — a benchmark ends a run at its time limit without a
//! word.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use crate::config::Prices;
use crate::event::{Event, EventSink};
use crate::model::Usage;

const SCHEMA: &str = "ATIF-v1.8";
/// How long the file may lie behind the run.
const EVERY: Duration = Duration::from_secs(5);

/// Passes every event on and keeps the run's trajectory at `path`.
pub(super) struct Recorded<S> {
    inner: S,
    path: PathBuf,
    run: Recording,
    written: Option<Instant>,
    /// A file that cannot be written is said once.
    failed: bool,
}

impl<S> Recorded<S> {
    /// Records the run of `prompt`; `None` for one that goes on from its journal, whose steps before are not told again.
    pub(super) fn new(inner: S, path: PathBuf, prompt: Option<&str>) -> Self {
        let mut run = Recording::default();
        match prompt {
            Some(prompt) => run.say("user", prompt),
            None => run.say(
                "system",
                "The run goes on from its journal; its steps before are not in here.",
            ),
        }
        Recorded {
            inner,
            path,
            run,
            written: None,
            failed: false,
        }
    }

    fn write(&mut self) {
        self.written = Some(Instant::now());
        if let Err(err) = write_whole(&self.path, &self.run.document(None))
            && !std::mem::replace(&mut self.failed, true)
        {
            eprintln!("glut run: --trajectory {}: {err}", self.path.display());
        }
    }
}

impl<S: EventSink> EventSink for Recorded<S> {
    fn emit(&mut self, event: Event) {
        self.run.take(&event);
        let ended = matches!(event, Event::Finished { .. });
        let step_done = matches!(event, Event::ToolResult { .. })
            && self.written.is_none_or(|at| at.elapsed() >= EVERY);
        if ended || step_done {
            self.write();
        }
        self.inner.emit(event);
    }
}

/// `document` at `path`, never half of it: beside it first, then in its place.
fn write_whole(path: &Path, document: &Value) -> std::io::Result<()> {
    let mut beside = path.as_os_str().to_owned();
    beside.push(".part");
    std::fs::write(&beside, serde_json::to_vec_pretty(document)?)?;
    std::fs::rename(&beside, path)
}

/// One run's steps, and those of the subagents it started.
#[derive(Default)]
struct Recording {
    model: Option<String>,
    prices: Option<Prices>,
    steps: Vec<Step>,
    /// The subagents by the `task` call that asked for each.
    subagents: Vec<(String, Recording)>,
    ended: Option<(String, Usage)>,
}

struct Step {
    at: String,
    source: &'static str,
    /// The model's step of this number; `None` for what no model said.
    turn: Option<u32>,
    message: String,
    reasoning: String,
    calls: Vec<Value>,
    results: Vec<Value>,
    usage: Option<Usage>,
}

impl Step {
    fn new(source: &'static str, turn: Option<u32>, message: String) -> Self {
        Step {
            at: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            source,
            turn,
            message,
            reasoning: String::new(),
            calls: Vec::new(),
            results: Vec::new(),
            usage: None,
        }
    }
}

impl Recording {
    fn say(&mut self, source: &'static str, message: impl Into<String>) {
        self.steps.push(Step::new(source, None, message.into()));
    }

    /// The model's step `turn`: the last one of that number, for what was said between belongs before it.
    fn step(&mut self, turn: u32) -> &mut Step {
        let at = self.steps.iter().rposition(|step| step.turn == Some(turn));
        let at = at.unwrap_or_else(|| {
            self.steps
                .push(Step::new("agent", Some(turn), String::new()));
            self.steps.len() - 1
        });
        &mut self.steps[at]
    }

    fn take(&mut self, event: &Event) {
        match event {
            Event::Started { model, prices, .. } => {
                self.model = Some(model.clone());
                self.prices = *prices;
            }
            Event::ReasoningDelta { turn, text } => self.step(*turn).reasoning.push_str(text),
            Event::AssistantText { turn, text } => {
                let step = self.step(*turn);
                if !step.message.is_empty() {
                    step.message.push_str("\n\n");
                }
                step.message.push_str(text);
            }
            Event::Usage {
                turn,
                input_tokens,
                cached_input_tokens,
                output_tokens,
            } => {
                *self.step(*turn).usage.get_or_insert_default() += Usage {
                    input_tokens: *input_tokens,
                    cached_input_tokens: *cached_input_tokens,
                    output_tokens: *output_tokens,
                };
            }
            Event::ToolCall {
                turn,
                id,
                name,
                arguments,
            } => {
                // Cut or not JSON to begin with: as it stands, under a name that says so.
                let arguments = serde_json::from_str::<Map<String, Value>>(arguments)
                    .map_or_else(|_| json!({ "raw": arguments }), Value::Object);
                self.step(*turn).calls.push(json!({
                    "tool_call_id": id,
                    "function_name": name,
                    "arguments": arguments,
                }));
            }
            Event::ToolResult {
                turn,
                id,
                ok,
                output,
                truncated,
                ..
            } => {
                let mut result = json!({
                    "content": output,
                    "extra": { "ok": ok, "truncated": truncated },
                });
                if self.subagents.iter().any(|(task, _)| task == id) {
                    result["subagent_trajectory_ref"] = json!([{ "trajectory_id": id }]);
                }
                let step = self.step(*turn);
                // A result may name only a call of its own step.
                if step.calls.iter().any(|call| call["tool_call_id"] == **id) {
                    result["source_call_id"] = json!(id);
                }
                step.results.push(result);
            }
            Event::Sub { task, event, .. } => self.take_subagents(task.as_deref(), event),
            Event::Steered { text, .. } => self.say("user", text),
            Event::Compacted { replaced, .. } => self.say(
                "system",
                format!("Glut compacted the conversation: {replaced} messages became a summary."),
            ),
            Event::Error { message } => self.say("system", format!("Error: {message}")),
            Event::Finished { reason, usage, .. } => {
                let reason = json!(reason).as_str().unwrap_or_default().to_owned();
                self.ended = Some((reason, *usage));
            }
            _ => {}
        }
    }

    fn take_subagents(&mut self, task: Option<&str>, event: &Event) {
        // A log written before calls had names has none: nothing to put it under.
        let Some(task) = task else { return };
        if !self.subagents.iter().any(|(id, _)| id == task) {
            let mut started = Recording::default();
            let calls = self.steps.iter().rev().flat_map(|step| &step.calls);
            let asked = calls
                .filter(|call| call["tool_call_id"] == *task)
                .find_map(|call| call["arguments"]["prompt"].as_str());
            started.say("user", asked.unwrap_or("(its task was not told whole)"));
            self.subagents.push((task.to_owned(), started));
        }
        if let Some((_, run)) = self.subagents.iter_mut().rfind(|(id, _)| id == task) {
            run.take(event);
        }
    }

    /// The whole as ATIF has it; `id` for a subagent's, which stands inside its parent's.
    fn document(&self, id: Option<&str>) -> Value {
        let steps: Vec<Value> = self
            .steps
            .iter()
            .enumerate()
            .map(|(at, step)| self.told(at + 1, step))
            .collect();
        let mut document = json!({
            "schema_version": SCHEMA,
            "agent": { "name": "glut", "version": env!("CARGO_PKG_VERSION") },
            "steps": steps,
        });
        if let Some(model) = &self.model {
            document["agent"]["model_name"] = json!(model);
        }
        if let Some(id) = id {
            document["trajectory_id"] = json!(id);
        }
        // Until the run says so itself, what its steps used.
        let usage = self.ended.as_ref().map_or_else(
            || {
                let mut sum = Usage::default();
                for used in self.steps.iter().filter_map(|step| step.usage) {
                    sum += used;
                }
                sum
            },
            |(_, usage)| *usage,
        );
        let mut totals = json!({
            "total_prompt_tokens": usage.input_tokens,
            "total_completion_tokens": usage.output_tokens,
            "total_cached_tokens": usage.cached_input_tokens,
            "total_steps": self.steps.len(),
        });
        // Money only where one price holds for all of it: a subagent may run on a model of its own.
        if let Some(prices) = self.prices.filter(|_| self.subagents.is_empty()) {
            totals["total_cost_usd"] = json!(prices.cost_usd(&usage));
        }
        document["final_metrics"] = totals;
        if let Some((reason, _)) = &self.ended {
            document["extra"] = json!({ "finish_reason": reason });
        }
        if !self.subagents.is_empty() {
            let inside = self.subagents.iter();
            document["subagent_trajectories"] =
                inside.map(|(task, run)| run.document(Some(task))).collect();
        }
        document
    }

    fn told(&self, number: usize, step: &Step) -> Value {
        let mut told = json!({
            "step_id": number,
            "timestamp": step.at,
            "source": step.source,
            "message": step.message,
        });
        // The format takes the rest on a model's steps alone.
        if step.turn.is_none() {
            return told;
        }
        if !step.reasoning.is_empty() {
            told["reasoning_content"] = json!(step.reasoning);
        }
        if !step.calls.is_empty() {
            told["tool_calls"] = json!(step.calls);
        }
        if !step.results.is_empty() {
            told["observation"] = json!({ "results": step.results });
        }
        if let Some(usage) = &step.usage {
            told["metrics"] = json!({
                "prompt_tokens": usage.input_tokens,
                "completion_tokens": usage.output_tokens,
                "cached_tokens": usage.cached_input_tokens,
            });
            if let Some(prices) = self.prices {
                told["metrics"]["cost_usd"] = json!(prices.cost_usd(usage));
            }
        }
        told
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::FinishReason;

    fn call(turn: u32, id: &str, name: &str, arguments: &str) -> Event {
        Event::ToolCall {
            turn,
            id: id.into(),
            name: name.into(),
            arguments: arguments.into(),
        }
    }

    fn result(turn: u32, id: &str, output: &str) -> Event {
        Event::ToolResult {
            turn,
            id: id.into(),
            name: "bash".into(),
            ok: true,
            output: output.into(),
            truncated: false,
        }
    }

    fn usage(turn: u32, input_tokens: u64) -> Event {
        Event::Usage {
            turn,
            input_tokens,
            cached_input_tokens: 10,
            output_tokens: 5,
        }
    }

    fn started(model: &str) -> Event {
        Event::Started {
            model: model.into(),
            cwd: "/w".into(),
            tools: Vec::new(),
            prices: Some(Prices {
                input_per_m: 1.0,
                cached_input_per_m: None,
                output_per_m: 2.0,
            }),
        }
    }

    fn within(task: &str, event: Event) -> Event {
        Event::Sub {
            depth: 1,
            task: Some(task.into()),
            event: Box::new(event),
        }
    }

    /// What the format's own checker refuses: gaps in the numbers, a model's fields on another's step, a result that
    /// names a call of another step, a subagent without an id.
    fn holds(document: &Value) {
        for (at, step) in document["steps"].as_array().unwrap().iter().enumerate() {
            assert_eq!(step["step_id"], at + 1);
            let agent = step["source"] == "agent";
            for field in ["reasoning_content", "tool_calls", "metrics"] {
                assert!(agent || step.get(field).is_none(), "{field} on {step}");
            }
            let calls = step["tool_calls"].as_array().cloned().unwrap_or_default();
            for result in step["observation"]["results"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if let Some(id) = result.get("source_call_id") {
                    assert!(calls.iter().any(|call| call["tool_call_id"] == *id));
                }
            }
        }
        for inside in document["subagent_trajectories"]
            .as_array()
            .into_iter()
            .flatten()
        {
            assert!(inside["trajectory_id"].is_string());
            holds(inside);
        }
    }

    #[test]
    fn a_run_becomes_a_trajectory_the_format_takes() {
        let mut run = Recording::default();
        run.say("user", "Fix it.");
        for event in [
            started("m"),
            Event::ReasoningDelta {
                turn: 1,
                text: "Look ".into(),
            },
            Event::ReasoningDelta {
                turn: 1,
                text: "first.".into(),
            },
            Event::AssistantText {
                turn: 1,
                text: "I look.".into(),
            },
            usage(1, 100),
            call(1, "a", "bash", r#"{"command":"ls"}"#),
            call(
                1,
                "b",
                "task",
                r#"{"description":"d","prompt":"Search it."}"#,
            ),
            within("b", started("small")),
            within(
                "b",
                Event::AssistantText {
                    turn: 1,
                    text: "Found.".into(),
                },
            ),
            within("b", usage(1, 30)),
            result(1, "a", "x"),
            result(1, "b", "Found."),
            Event::Steered {
                turn: 2,
                text: "And test.".into(),
            },
            usage(2, 200),
            call(2, "c", "bash", r#"{"command":"cut of"#),
            result(2, "gone", "late"),
            Event::Finished {
                reason: FinishReason::Answered,
                turns: 2,
                usage: Usage {
                    input_tokens: 330,
                    cached_input_tokens: 30,
                    output_tokens: 15,
                },
            },
        ] {
            run.take(&event);
        }
        let document = run.document(None);
        holds(&document);
        assert_eq!(document["schema_version"], SCHEMA);
        let sources: Vec<&str> = document["steps"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|step| step["source"].as_str())
            .collect();
        assert_eq!(sources, ["user", "agent", "user", "agent"]);
        let first = &document["steps"][1];
        assert_eq!(first["reasoning_content"], "Look first.");
        assert_eq!(first["tool_calls"][0]["arguments"]["command"], "ls");
        assert_eq!(first["metrics"]["prompt_tokens"], 100);
        let handed = &first["observation"]["results"][1];
        assert_eq!(handed["subagent_trajectory_ref"][0]["trajectory_id"], "b");
        let inside = &document["subagent_trajectories"][0];
        assert_eq!(inside["steps"][0]["message"], "Search it.");
        assert_eq!(inside["agent"]["model_name"], "small");
        let second = &document["steps"][3];
        assert_eq!(
            second["tool_calls"][0]["arguments"]["raw"],
            r#"{"command":"cut of"#
        );
        assert!(
            second["observation"]["results"][0]
                .get("source_call_id")
                .is_none()
        );
        assert_eq!(document["final_metrics"]["total_prompt_tokens"], 330);
        assert!(document["final_metrics"].get("total_cost_usd").is_none());
        assert_eq!(document["extra"]["finish_reason"], "answered");
    }

    #[test]
    fn the_file_is_there_before_the_run_ends_and_whole() {
        let dir = std::env::temp_dir().join(format!("glut-trajectory-{}", std::process::id()));
        crate::own::goes_with_the_test(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("trajectory.json");
        let mut sink = Recorded::new(Vec::<Event>::new(), path.clone(), Some("Go."));
        let read = || -> Value { serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap() };
        sink.emit(call(1, "a", "bash", "{}"));
        sink.emit(result(1, "a", "x"));
        assert_eq!(read()["steps"].as_array().unwrap().len(), 2);
        sink.emit(Event::Finished {
            reason: FinishReason::Timeout,
            turns: 1,
            usage: Usage::default(),
        });
        assert_eq!(read()["extra"]["finish_reason"], "timeout");
        assert_eq!(sink.inner.len(), 3, "every event goes on");
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "nothing beside it"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
