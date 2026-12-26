//! The role a session plays (T36c): one of the owner's, the project's or Glut's own agents, whose prompt speaks in
//! every turn and whose tools narrow the session's.

use glut::agents::Agent;
use glut::paths::Real as _;

use crate::session::Parts;

/// Has the session of `parts` play the role `name` from its next turn on — none: an all-rounder — and answers the
/// role's name.
///
/// # Errors
///
/// No agent of that name, or one that narrows where no gate would.
pub fn play(parts: &Parts, name: Option<&str>) -> Result<Option<String>, String> {
    let agent = name.map(|name| known(parts, name)).transpose()?;
    play_as(parts, agent)
}

/// The role `name` as the session of `parts` knows it.
///
/// # Errors
///
/// No agent of that name; which there are.
pub fn known<'a>(parts: &'a Parts, name: &str) -> Result<&'a Agent, String> {
    let agents = &parts.config.agents;
    let agent = agents.get(name);
    agent.ok_or_else(|| tr!(no_role, name = name, known = agents.known()))
}

/// As [`play`], the role as another session has it: this one may know no such role — a copy of a repository is no
/// trusted folder — or one of that name that lets it do more.
///
/// # Errors
///
/// It narrows where no gate would.
pub fn play_as(parts: &Parts, agent: Option<&Agent>) -> Result<Option<String>, String> {
    let gate = parts.tools.gate();
    let Some(agent) = agent else {
        if let Some(gate) = gate {
            gate.set_role(None);
        }
        parts.pane_link.set_role(None);
        return Ok(None);
    };
    match (gate, &agent.tools) {
        (Some(gate), tools) => gate.set_role(
            tools
                .clone()
                .map(|tools| (format!("the role {}", agent.name), tools)),
        ),
        // A role that narrows needs the gate that narrows: without one it is no role at all.
        (None, Some(_)) => return Err(tr!(role_needs_gate, name = agent.name)),
        (None, None) => {}
    }
    let played = (agent.name.clone(), agent.prompt.clone());
    parts.pane_link.set_role(Some(played));
    Ok(Some(agent.name.clone()))
}

/// Where the role `name` comes from and what it lets a session do, as the owner reads it: Glut's own, the owner's or
/// the project's file (a file of the same name wins over Glut's), and its tools — or none named, no narrowing.
pub fn said(parts: &Parts, name: &str) -> String {
    let file = format!("{name}.md");
    let of = |folder: &std::path::Path| {
        folder
            .join(".glut")
            .join("agents")
            .join(&file)
            .look()
            .is_some_and(|meta| meta.is_file())
    };
    let source = if of(&parts.config.cwd) {
        tr!(source_project)
    } else if of(&parts.home) {
        tr!(source_yours)
    } else {
        tr!(source_glut)
    };
    let agent = parts.config.agents.get(name);
    let tools = match agent.and_then(|agent| agent.tools.as_ref()) {
        Some(tools) if tools.is_empty() => tr!(no_tool).to_owned(),
        Some(tools) => {
            let named: Vec<String> = tools.iter().map(|rule| rule.text().to_owned()).collect();
            glut::permissions::printable(&named.join(", "))
        }
        None => tr!(role_all_tools).to_owned(),
    };
    tr!(role_source, source = source, tools = tools)
}
