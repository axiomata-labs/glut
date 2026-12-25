//! The `task` tool (HS8): the spec the model sees and the check of a call's arguments.
//!
//! The tool deliberately has no [`crate::tools::Tool`] impl — starting a run needs what only the loop has (the
//! model, the sink, the hooks), so `run` intercepts a `task` call itself (`run.rs`, D2). This module is what
//! that interception shares: name, spec, argument parsing.

use serde_json::{Value, json};

use crate::model::ToolSpec;
use crate::permissions::Rule;

/// The tool's name. Reserved at depth 0 (D1): a caller's own tool of this name would be shadowed.
pub(crate) const NAME: &str = "task";

/// The spec as the model sees it; with named agents (TUI T37a) it lists them and takes an `agent`.
pub(crate) fn spec(agents: &crate::agents::Catalog) -> ToolSpec {
    let description = "Start a subagent for a self-contained piece of work. It runs in its own context — yours \
                       stays clean — with the same tools, permissions and folder, and returns only its final \
                       answer; give it everything it needs in `prompt`, it sees nothing else. Independent parts \
                       go as several `task` calls in one reply: they run at once.";
    described(description, plain_parameters(), agents)
}

/// The spec where subagents run beside the turn (#135, [`crate::background`]): the answer comes later, unless the call
/// says `wait`. `copies`: one that changes files works beside it too, in a copy of its own.
pub(crate) fn spec_beside(agents: &crate::agents::Catalog, copies: bool) -> ToolSpec {
    let writes = if copies {
        WRITES_IN_A_COPY
    } else {
        WRITES_WITHIN
    };
    let description = format!(
        "Start a subagent for a self-contained piece of work. It runs in its own context — yours stays clean — in the \
         same folder; give it everything it needs in `prompt`, it sees nothing else. It works beside you and only \
         reads: it searches, reads files and runs commands, tests and builds, but changes no file of the project and \
         calls no MCP server. The call returns at once, and the subagent's final answer comes to you by itself, in a \
         message of Glut's, when it is done. Until then go on with work that does not need it, or end your turn: \
         never guess or announce what it will find, never poll or sleep for it. {writes} Independent parts go as \
         several `task` calls in one reply: they run at once."
    );
    let flag = |description: &str| json!({"type": "boolean", "description": description});
    let mut parameters = plain_parameters();
    let properties = &mut parameters["properties"];
    properties["wait"] = flag(
        "Only when nothing is left to do without the answer: the call then returns with it. Default false.",
    );
    if copies {
        properties["edits"] = flag(
            "The subagent has to change files: it works in a copy of the repository of its own. Default false: it \
             only reads.",
        );
        properties["servers"] = flag(
            "The subagent has to call an MCP server: the call then returns with its answer once it is done. Default \
             false.",
        );
    } else {
        properties["edits"] = flag(
            "The subagent has to change files or call an MCP server: the call then returns with its answer once it \
             is done. Default false: it only reads.",
        );
    }
    described(&description, parameters, agents)
}

/// What the model reads of a subagent that changes files where it waits for it ...
const WRITES_WITHIN: &str =
    "One that has to change files or call an MCP server gets `edits`: you wait for it.";

/// ... and where that one gets a copy.
const WRITES_IN_A_COPY: &str = "\
One that has to change files gets `edits`: it works beside you too, in a copy of the repository made for it alone as \
your folder stands when it starts, without what git ignores and without files that hold secrets. Its message says which \
files it changed; none of them is in your folder before you take them over with `take_work`, so give two of them no \
file in common, and leave alone meanwhile what you gave away. One that has to call an MCP server gets `servers`: it \
works in your folder, and you wait for it.";

/// Whether a `task` call waits for its subagent's answer.
pub(crate) fn waits(arguments: &Value) -> bool {
    says_yes(arguments, "wait").unwrap_or(false)
}

/// Whether a `task` call's subagent changes files or calls what may (an MCP server), `agent` being the one it names:
/// its word, else what the agent's own file lets it do.
pub(crate) fn edits(arguments: &Value, agent: Option<&crate::agents::Agent>) -> bool {
    says_yes(arguments, "edits").unwrap_or_else(|| lets(agent, Rule::lets_change))
}

/// Whether a `task` call's subagent calls an MCP server, as [`edits`] reads it.
pub(crate) fn servers(arguments: &Value, agent: Option<&crate::agents::Agent>) -> bool {
    says_yes(arguments, "servers").unwrap_or_else(|| lets(agent, Rule::lets_call_a_server))
}

/// Whether one of the rules in `agent`'s own file lets it do `what`.
fn lets(agent: Option<&crate::agents::Agent>, what: fn(&Rule) -> bool) -> bool {
    let rules = agent.and_then(|agent| agent.tools.as_ref());
    rules.is_some_and(|rules| rules.iter().any(what))
}

/// A yes or no among a call's arguments; a model may send the word as text.
fn says_yes(arguments: &Value, key: &str) -> Option<bool> {
    match arguments.get(key)? {
        Value::Bool(yes) => Some(*yes),
        Value::String(yes) => Some(yes.trim().eq_ignore_ascii_case("true")),
        _ => None,
    }
}

/// `task` as `description` and `parameters` have it, with the named `agents` there are.
fn described(
    description: &str,
    mut parameters: Value,
    agents: &crate::agents::Catalog,
) -> ToolSpec {
    let mut description = description.to_owned();
    if !agents.is_empty() {
        description.push_str(
            "\n\nNamed agents — set `agent` to hand the work to one whose description fits, or when the owner \
             names it; without `agent` a general subagent runs:\n",
        );
        description.push_str(&agents.described());
        let names: Vec<&str> = agents
            .list()
            .iter()
            .map(|agent| agent.name.as_str())
            .collect();
        parameters["properties"]["agent"] = json!({
            "type": "string",
            "enum": names,
            "description": "The named agent to run; leave it out for a general subagent."
        });
    }
    ToolSpec {
        name: NAME.into(),
        description,
        parameters,
    }
}

/// The parameters every `task` call has.
fn plain_parameters() -> Value {
    json!({
            "type": "object",
            "properties": {
                "description": {
                    "type": "string",
                    "description": "A short label for what the subagent does, for the event stream."
                },
                "prompt": {
                    "type": "string",
                    "description": "The subagent's whole task: context, steps, and what to answer with. \
                                    It sees nothing else."
                }
            },
            "required": ["description", "prompt"]
    })
}

/// The named agent a `task` call asks for, if any.
///
/// # Errors
///
/// An `agent` that is no string, or names none of `agents` — the model is told which there are.
pub(crate) fn agent_of<'a>(
    arguments: &Value,
    agents: &'a crate::agents::Catalog,
) -> Result<Option<&'a crate::agents::Agent>, String> {
    match arguments.get("agent") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(name)) if name.trim().is_empty() => Ok(None),
        Some(Value::String(name)) => agents
            .get(name.trim())
            .map(Some)
            .ok_or_else(|| format!("no agent {name:?}: {}", agents.known())),
        Some(_) => Err("`agent` must be the name of an agent".into()),
    }
}

/// The subagent's user message from a `task` call's arguments (D1).
///
/// Both arguments are required — `description` is what the stream shows beside the call — but only the prompt
/// travels on: the label already reaches every consumer through the `ToolCall` event's arguments.
///
/// # Errors
///
/// A missing or empty `description` or `prompt`: `the task needs a non-empty description and prompt` — the run
/// goes on, the model is told what to fix.
pub(crate) fn prompt_of(arguments: &Value) -> Result<String, String> {
    let text = |key: &str| {
        arguments
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default()
    };
    if text("description").is_empty() || text("prompt").is_empty() {
        return Err("the task needs a non-empty description and prompt".into());
    }
    Ok(text("prompt").to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_agents_are_listed_and_a_call_names_one_of_them() {
        let reviewer = crate::agents::Agent::parse(
            "reviewer",
            "---\nname: reviewer\ndescription: Reviews diffs.\n---\nReview.",
        )
        .unwrap();
        let agents = crate::agents::Catalog::of(vec![reviewer]);
        let spec = spec(&agents);
        assert!(spec.description.contains("- reviewer: Reviews diffs."));
        assert_eq!(
            spec.parameters["properties"]["agent"]["enum"],
            json!(["reviewer"])
        );
        let named = |agent: Value| {
            agent_of(&json!({"agent": agent}), &agents).map(|found| found.map(|a| a.name.clone()))
        };
        assert_eq!(named(json!("reviewer")), Ok(Some("reviewer".to_owned())));
        assert_eq!(named(json!("")), Ok(None));
        assert!(
            named(json!("other"))
                .unwrap_err()
                .contains("the agents are reviewer")
        );
        assert!(named(json!(3)).is_err());
        assert_eq!(
            agent_of(&json!({}), &agents).map(|found| found.is_none()),
            Ok(true)
        );
    }

    #[test]
    fn the_spec_is_a_task_with_a_description_and_a_prompt() {
        let spec = spec(&crate::agents::Catalog::default());
        assert_eq!(spec.name, NAME);
        assert!(spec.parameters["properties"].get("agent").is_none());
        assert_eq!(
            spec.parameters["required"],
            json!(["description", "prompt"])
        );
        assert!(
            spec.description
                .contains("same tools, permissions and folder")
        );
    }

    #[test]
    fn only_beside_the_turn_a_call_may_wait_and_the_answer_comes_by_itself() {
        let agents = crate::agents::Catalog::default();
        let within = spec(&agents);
        // Word for word: what a run within its turn offers stays as it was.
        assert_eq!(
            within.description,
            "Start a subagent for a self-contained piece of work. It runs in its own context — yours stays clean — \
             with the same tools, permissions and folder, and returns only its final answer; give it everything it \
             needs in `prompt`, it sees nothing else. Independent parts go as several `task` calls in one reply: they \
             run at once."
        );
        assert_eq!(within.parameters, plain_parameters());

        let beside = spec_beside(&agents, false);
        assert_eq!(beside.name, NAME);
        for word in ["wait", "edits"] {
            assert_eq!(beside.parameters["properties"][word]["type"], "boolean");
        }
        assert!(beside.description.contains("only reads"));
        assert_eq!(beside.parameters["required"], within.parameters["required"]);
        assert!(beside.description.contains("comes to you by itself"));

        // With a copy for one that writes, it is told what comes of it, and what calls a server is apart.
        let copies = spec_beside(&agents, true);
        for word in ["wait", "edits", "servers"] {
            assert_eq!(copies.parameters["properties"][word]["type"], "boolean");
        }
        assert!(
            copies.description.contains("`take_work`") && !beside.description.contains("take_work")
        );
        assert!(beside.parameters["properties"].get("servers").is_none());

        for (wait, waited) in [
            (json!(true), true),
            (json!("True"), true),
            (json!(false), false),
            (json!("no"), false),
            (json!(null), false),
        ] {
            assert_eq!(waits(&json!({"wait": wait})), waited);
        }
        assert!(!waits(&json!({})));

        // Who writes: the call's word, else the agent's own file.
        let agent = |tools: &str| {
            let text = format!("---\nname: a\ndescription: A.\n{tools}---\nDo it.");
            crate::agents::Agent::parse("a", &text).unwrap()
        };
        let writer = agent("tools: [Read, Edit]\n");
        assert!(edits(&json!({"edits": true}), None) && !edits(&json!({}), None));
        assert!(
            edits(&json!({}), Some(&writer)) && !edits(&json!({"edits": false}), Some(&writer))
        );
        assert!(!edits(&json!({}), Some(&agent("tools: [Read, Bash]\n"))));
        assert!(edits(
            &json!({}),
            Some(&agent("tools: [Read, mcp__docs]\n"))
        ));
        assert!(!edits(&json!({}), Some(&agent(""))), "one with every tool");
        assert!(servers(
            &json!({}),
            Some(&agent("tools: [Read, mcp__docs]\n"))
        ));
        assert!(servers(&json!({"servers": "true"}), None) && !servers(&json!({}), Some(&writer)));
    }

    #[test]
    fn both_arguments_are_required_and_the_prompt_travels() {
        let full = json!({"description": "look it up", "prompt": "Find the answer."});
        assert_eq!(prompt_of(&full).unwrap(), "Find the answer.");
        // An empty string counts as missing, not as a subagent with nothing to do.
        for arguments in [
            json!({}),
            json!({"description": "x"}),
            json!({"prompt": "x"}),
            json!({"description": "x", "prompt": "  "}),
        ] {
            let reason = prompt_of(&arguments).unwrap_err();
            assert!(reason.contains("description and prompt"), "{reason}");
        }
    }
}
