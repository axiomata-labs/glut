//! The gate, live (T15, "Wache"): every judgement of the session's gate as it comes — allowed by which rule or
//! mode, asked and how the owner answered, refused and why —, the hosts the network proxy was asked about, and the
//! refusals of the turn against the limits that end it (#112). The terminal's Gate tab shows it, and the window's
//! overview; `/gate` lists the rules in force and takes an "always" back.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use glut::Event;
use glut::config::RefusalLimits;
use glut::permissions::Mode;
use glut::sandbox::proxy::NETWORK_TOOL;

use crate::session::{self, Parts};

/// How many judgements the watch keeps: the newest, a long session's first ones are in its scrollback.
const KEPT: usize = 200;

/// How the gate's reason for a judgement of the owner's begins.
const ALLOWED_ASKED: &str = "allowed when asked";
const REFUSED_ASKED: &str = "refused when asked";

/// How one call fared at the gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// A rule or the mode let it through.
    Allowed,
    /// The owner was asked and allowed it.
    AskedAllowed,
    /// The owner was asked and refused it.
    AskedRefused,
    /// A rule, the mode or the missing owner refused it.
    Refused,
}

impl Verdict {
    /// The gate says "when asked" in the reason of every judgement the owner answered (`permissions::Gate::judge`).
    fn of(allowed: bool, reason: &str) -> Self {
        // At its start alone: a rule's own words may hold it (`Bash(echo when asked)`).
        let asked = reason.starts_with(ALLOWED_ASKED) || reason.starts_with(REFUSED_ASKED);
        match (allowed, asked) {
            (true, false) => Verdict::Allowed,
            (true, true) => Verdict::AskedAllowed,
            (false, true) => Verdict::AskedRefused,
            (false, false) => Verdict::Refused,
        }
    }
}

/// One judgement as the watch keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub tool: String,
    pub target: String,
    pub verdict: Verdict,
    pub reason: String,
    /// 0 for the session's own run, deeper for a subagent's.
    pub depth: u32,
}

/// How often the proxy let a host through and refused it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Host {
    pub reached: u32,
    pub refused: u32,
}

/// What the gate did this session.
#[derive(Debug, Default)]
pub struct Watch {
    /// The newest judgements, oldest first.
    pub seen: VecDeque<Seen>,
    /// The proxy's hosts, by name.
    pub hosts: BTreeMap<String, Host>,
    /// The refusals of the turn under way (or the last one), a subagent's included — what the run's ledger counts.
    pub refused: u32,
    /// Per tool and target, how often this turn refused it: the ledger ends the run when one reaches its limit.
    same: HashMap<(String, String), u32>,
    /// The refusals counted this turn, by call, tool and target: the ledger counts one per call however often the
    /// proxy refused a host during it.
    counted: HashSet<(u32, String, String, String)>,
}

/// How the session is guarded now, beside the judgements.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guard {
    /// The mode's label; "none" without a gate.
    pub mode: String,
    /// The sandbox holds commands (on in the settings and there on the system); `None`: off in the settings.
    pub sandbox: Option<bool>,
    pub limits: RefusalLimits,
    /// The rules of each "always" answer of the session.
    pub granted: Vec<Vec<String>>,
    /// The settings' rules: allow, ask, deny.
    pub rules: (usize, usize, usize),
}

impl Guard {
    /// How the session of `parts` is guarded.
    pub fn of(parts: &Parts) -> Self {
        let gate = parts.tools.gate();
        let sandbox = parts.config.sandbox.as_ref();
        let granted: Vec<Vec<String>> = gate
            .map(|gate| gate.granted())
            .unwrap_or_default()
            .into_iter()
            .map(|given| given.rules)
            .collect();
        let rules = gate.map(|gate| gate.rules()).unwrap_or_default();
        // The settings' allow rules: those an "always" answer added are counted under it.
        let given = granted.iter().flatten().count();
        Self {
            mode: gate
                .map_or("none", |gate| session::mode_label(gate.mode()))
                .to_owned(),
            sandbox: sandbox
                .filter(|sandbox| sandbox.enabled)
                .map(|_| glut::sandbox::available()),
            limits: parts.config.refusals,
            rules: (
                rules.allow.len().saturating_sub(given),
                rules.ask.len(),
                rules.deny.len(),
            ),
            granted,
        }
    }

    /// Whether `watch` counted so many refusals this turn that the next ones end it.
    pub fn is_near(&self, watch: &Watch) -> bool {
        let limits = self.limits;
        watch.refused > 0
            && (watch.refused + 3 >= limits.total || watch.most_repeated() + 1 >= limits.repeat)
    }
}

impl Watch {
    /// Takes in one event of the session's runs.
    pub fn take(&mut self, event: &Event) {
        self.take_at(event, 0);
    }

    fn take_at(&mut self, event: &Event, depth: u32) {
        match event {
            // A new turn's run counts its refusals from none, as its ledger does.
            Event::Started { .. } if depth == 0 => {
                self.refused = 0;
                self.same.clear();
                self.counted.clear();
            }
            Event::Sub { depth, event, .. } => self.take_at(event, *depth),
            Event::Permission {
                id,
                tool,
                target,
                allowed,
                reason,
                ..
            } => {
                let verdict = Verdict::of(*allowed, reason);
                if tool == NETWORK_TOOL {
                    let host = self.hosts.entry(target.clone()).or_default();
                    if *allowed {
                        host.reached += 1;
                    } else {
                        host.refused += 1;
                    }
                }
                // As the ledger counts (`glut::refusals`): once per call, and a subagent's refusals only toward the
                // turn's total, never as the parent's repeated call.
                if !allowed
                    && self
                        .counted
                        .insert((depth, id.clone(), tool.clone(), target.clone()))
                {
                    self.refused += 1;
                    if depth == 0 {
                        *self.same.entry((tool.clone(), target.clone())).or_default() += 1;
                    }
                }
                if self.seen.len() == KEPT {
                    self.seen.pop_front();
                }
                self.seen.push_back(Seen {
                    tool: tool.clone(),
                    target: target.clone(),
                    verdict,
                    reason: reason.clone(),
                    depth,
                });
            }
            _ => {}
        }
    }

    /// The most often one call was refused this turn.
    pub fn most_repeated(&self) -> u32 {
        self.same.values().copied().max().unwrap_or(0)
    }
}

/// A judgement's reason as the screen words it, in the language read now where it is one of the gate's common ones:
/// the mode by its label (the gate names it as the settings write it, `accept_edits`), the rule, the owner's own word —
/// empty where the verdict says it all —, else the gate's words.
pub fn shown_reason(reason: &str) -> String {
    if let Some(name) = reason.strip_prefix("mode ")
        && Mode::parse(name).is_some()
    {
        return tr!(gate_mode, mode = session::mode_label_of(name));
    }
    let Some(asked) = reason.strip_prefix(ALLOWED_ASKED) else {
        return match reason.strip_prefix(REFUSED_ASKED) {
            Some(_) => String::new(),
            None => crate::reasons::told(reason),
        };
    };
    let asked = asked.trim_start_matches(", ");
    if let Some(what) = asked.strip_prefix("from now on: ") {
        return tr!(gate_since, what = what);
    }
    if let Some(what) = asked.strip_prefix("from now on for the plugin ") {
        return tr!(gate_since, what = format!("⬡ {what}"));
    }
    match asked.strip_prefix("this once") {
        // Why it could not be kept stands behind it.
        Some(why) => format!("{}{why}", tr!(gate_once)),
        None if asked.is_empty() => tr!(gate_once).to_owned(),
        None => asked.to_owned(),
    }
}

/// What a judgement under the call of `row` is about where it is not the call itself — that one goes on whatever is
/// said here: the host a command wanted to reach, or the language server Glut wanted to start after an edit.
pub fn beside_the_call(row: &str, tool: &str, target: &str) -> Option<Aside> {
    let word = || crate::calls::line(target);
    match tool {
        NETWORK_TOOL => Some(Aside::Host(word())),
        "bash" if row != "bash" => {
            let word = word();
            let program = word.rsplit('/').next().unwrap_or_default();
            let name = program.split(' ').next().unwrap_or_default();
            Some(Aside::Server(name.to_owned()))
        }
        _ => None,
    }
}

/// Something judged under a call that is not the call itself, by its name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Aside {
    Host(String),
    Server(String),
}

impl Aside {
    pub fn name(&self) -> &str {
        match self {
            Self::Host(name) | Self::Server(name) => name,
        }
    }
}

/// The gate's word beside a step, in the owner's language: that they allowed it and how far, that they refused it, or
/// what else refused it — `None` where a rule or the mode let it through, which is not worth a word there.
pub fn beside(allowed: bool, reason: &str) -> Option<String> {
    match Verdict::of(allowed, reason) {
        Verdict::Allowed => reason
            .starts_with(glut::permissions::JUDGED_READING)
            .then(|| crate::reasons::told(reason)),
        Verdict::AskedAllowed => match reason.strip_prefix(ALLOWED_ASKED) {
            Some("" | ", this once") => Some(tr!(you_allowed).to_owned()),
            _ => Some(shown_reason(reason)),
        },
        Verdict::AskedRefused => Some(tr!(you_refused).to_owned()),
        Verdict::Refused => Some(shown_reason(reason)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn judged(tool: &str, target: &str, allowed: bool, reason: &str) -> Event {
        Event::Permission {
            turn: 1,
            id: "c".into(),
            tool: tool.into(),
            target: target.into(),
            allowed,
            reason: reason.into(),
        }
    }

    #[test]
    fn a_judgements_reason_reads_as_the_screen_names_things() {
        for (reason, shown) in [
            ("mode accept_edits", "mode build"),
            ("mode default", "mode ask"),
            ("mode of its own", "mode of its own"),
            ("rule Bash(ls)", "rule Bash(ls)"),
            ("allowed when asked, this once", "this once"),
            (
                "allowed when asked, from now on: git *",
                "from now on: git *",
            ),
            ("refused when asked (mode build)", ""),
            ("Glut's own tools alone", "Glut's own tools alone"),
        ] {
            assert_eq!(shown_reason(reason), shown);
        }
    }

    #[test]
    fn a_rule_that_holds_the_words_is_no_question() {
        let rule = "rule Bash(echo when asked)";
        assert_eq!(Verdict::of(true, rule), Verdict::Allowed);
        assert_eq!(Verdict::of(false, rule), Verdict::Refused);
        let once = "allowed when asked, this once";
        assert_eq!(Verdict::of(true, once), Verdict::AskedAllowed);
        let no = "refused when asked (mode build)";
        assert_eq!(Verdict::of(false, no), Verdict::AskedRefused);
    }

    #[test]
    fn judgements_hosts_and_the_turns_refusals_are_counted() {
        let mut watch = Watch::default();
        watch.take(&judged("bash", "ls", true, "rule Bash(ls)"));
        watch.take(&judged("bash", "rm x", false, "refused when asked (mode)"));
        watch.take(&judged(
            NETWORK_TOOL,
            "crates.io",
            true,
            "rule Network(crates.io)",
        ));
        watch.take(&judged(NETWORK_TOOL, "evil.org", false, "mode build"));
        watch.take(&Event::Sub {
            depth: 1,
            task: None,
            event: Box::new(judged(NETWORK_TOOL, "evil.org", false, "mode build")),
        });
        // The proxy refused the host twice in one call: the ledger counts it once.
        watch.take(&judged(NETWORK_TOOL, "evil.org", false, "mode build"));
        watch.seen.pop_back();
        assert_eq!(watch.seen.len(), 5);
        assert_eq!(watch.seen[1].verdict, Verdict::AskedRefused);
        assert_eq!(
            watch.seen[4].depth, 1,
            "a subagent's judgement is kept as its"
        );
        assert_eq!(watch.refused, 3, "a subagent's refusals count for the turn");
        assert_eq!(
            watch.most_repeated(),
            1,
            "but never as the parent's repeated call"
        );
        // The same refused in a call of its own repeats it.
        let mut again = judged(NETWORK_TOOL, "evil.org", false, "mode build");
        if let Event::Permission { id, .. } = &mut again {
            *id = "d".into();
        }
        watch.take(&again);
        watch.seen.pop_back();
        assert_eq!((watch.refused, watch.most_repeated()), (4, 2));
        assert_eq!(
            watch.hosts["evil.org"],
            Host {
                reached: 0,
                refused: 4
            },
            "the hosts count every connection"
        );
        // A subagent's start is not a new turn; the session's own is.
        watch.take(&Event::Sub {
            depth: 1,
            task: None,
            event: Box::new(Event::Started {
                model: "m".into(),
                cwd: ".".into(),
                tools: Vec::new(),
                prices: None,
            }),
        });
        assert_eq!(watch.refused, 4);
        watch.take(&Event::Started {
            model: "m".into(),
            cwd: ".".into(),
            tools: Vec::new(),
            prices: None,
        });
        assert_eq!((watch.refused, watch.most_repeated()), (0, 0));
        assert_eq!(watch.seen.len(), 5, "the judgements stay for the session");
    }

    #[test]
    fn what_a_call_brings_along_is_not_the_call() {
        let aside = |row, tool, target| beside_the_call(row, tool, target);
        let host = Aside::Host("example.com:443".into());
        assert_eq!(aside("bash", NETWORK_TOOL, "example.com:443"), Some(host));
        let server = Aside::Server("pyright-langserver".into());
        let line = "/opt/bin/pyright-langserver --stdio";
        assert_eq!(aside("edit_file", "bash", line), Some(server));
        assert_eq!(aside("bash", "bash", "rm -r build"), None);
        assert_eq!(aside("edit_file", "edit_file", "src/a.rs"), None);
    }
}
