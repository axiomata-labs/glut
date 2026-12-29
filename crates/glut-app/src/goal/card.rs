//! The card a goal begins with: the command that would show it is reached, whether the critic reads too, how many
//! rounds and how much money. It is a form like a server's, filled in on every surface the same way.

use glut::mcp::elicit::{Asked, Field, Form, Kind, Reply, What};
use serde_json::Value;

use super::Seat;
use super::line::{Aim, Line, MOST_ROUNDS, ROUNDS};
use crate::budget::{self, Budget, Spent};
use crate::looping::Limits;
use crate::prefs::Prefs;
use crate::squad::Runs;
use crate::squad::words::{after_last, told_after};
use crate::text::{clean, cut, hides};

/// Who asks, as the card says it.
pub const ASKER: &str = "Glut";
/// The longest command a model may propose.
const MOST_COMMAND: usize = 300;
/// So many spaces in a row say nothing in a command.
const GAP: &str = "    ";
/// The most of the goal the card repeats.
const MOST_GOAL: usize = 2_000;
/// Tokens are asked for by the million.
const MILLION: f64 = 1_000_000.0;
/// The least that can be spent: a cent, or ten thousand tokens.
const LEAST: f64 = 0.01;

const CHECK: &str = "check";
const CRITIC: &str = "critic";
const TURNS: &str = "rounds";
const USD: &str = "usd";
const TOKENS: &str = "tokens";

/// A command a model proposes for a goal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    pub command: String,
    /// It proves the whole goal by itself, as the model sees it.
    pub alone: bool,
}

/// Whether the owner sees `c` in a command for what it is: no blank but the space, no mark that draws as nothing. A
/// name with one of them would be another file than the one they read.
fn is_seen(c: char) -> bool {
    c == ' ' || c.is_ascii_graphic() || c.is_alphanumeric() && !hides(c)
}

/// Whether `c` only picks how the character before it is drawn.
fn selects(c: char) -> bool {
    matches!(c, '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}' | '\u{180b}'..='\u{180f}')
}

impl Proposal {
    /// Reads what [`super::jobs::propose`] asks for. What the owner could not read as it is — a second line, a
    /// character that hides others, a gap that pushes the rest out of sight — is no proposal.
    pub(super) fn read(said: &str) -> Option<Self> {
        let command = told_after(said, "COMMAND:")?;
        let quoted = command
            .strip_prefix('`')
            .and_then(|rest| rest.strip_suffix('`'));
        let command = quoted
            .filter(|inner| !inner.contains('`'))
            .unwrap_or(command)
            .trim();
        let command = command.trim_matches('`').trim();
        let readable =
            command.len() <= MOST_COMMAND && !command.contains(GAP) && command.chars().all(is_seen);
        if command.is_empty() || command.eq_ignore_ascii_case("none") || !readable {
            return None;
        }
        let shows = after_last(said, "SHOWS:").unwrap_or_default();
        Some(Proposal {
            command: command.to_owned(),
            alone: shows.to_ascii_lowercase().starts_with("goal"),
        })
    }
}

/// The form for the goal `text`; `before`: the way it came already, where its command could not run and the owner filled
/// in a card once; `critic`: the model the critic runs on, where it is not the session's.
pub(super) fn of(
    text: &str,
    proposal: Option<&Proposal>,
    before: Option<&Line>,
    seat: &dyn Seat,
    critic: Option<&Runs>,
) -> Asked {
    let engine = seat.engine();
    let model = critic.map_or(&engine.endpoint.model, |critic| &critic.model);
    let message = tr!(
        goal_card,
        goal = cut(&clean(text), MOST_GOAL),
        model = clean(model)
    );
    // Without another proposal the command that failed stands there, to be put right.
    let command = proposal
        .map(|proposal| proposal.command.clone())
        .or_else(|| before?.aim().check.clone());
    let reads = before.is_some_and(|line| line.aim().critic)
        || proposal.is_none_or(|proposal| !proposal.alone);
    let rounds = before.map_or(ROUNDS, |line| line.most().saturating_sub(line.round()));
    let mut fields = vec![
        Field {
            kind: Kind::Text {
                format: None,
                min: None,
                max: None,
                default: command,
            },
            ..field(CHECK, tr!(goal_card_check), Some(tr!(goal_card_check_more)))
        },
        Field {
            kind: Kind::Bool {
                default: Some(reads),
            },
            ..field(
                CRITIC,
                tr!(goal_card_critic),
                Some(tr!(goal_card_critic_more)),
            )
        },
        Field {
            required: true,
            kind: Kind::Number {
                integer: true,
                min: Some(1.0),
                max: Some(f64::from(MOST_ROUNDS)),
                default: Some(f64::from(rounds.max(1))),
            },
            ..field(TURNS, tr!(goal_card_rounds), None)
        },
    ];
    // A session that has its own limit keeps it: the goal ends there too.
    if seat.budget().is_none() {
        fields.extend(limit(seat));
    }
    Asked {
        server: ASKER.to_owned(),
        from: None,
        what: What::Form(Form { message, fields }),
    }
}

/// What the goal may spend, counted as this session's model is paid: `None` where nobody knows what it costs.
fn limit(seat: &dyn Seat) -> Option<Field> {
    let engine = seat.engine();
    let parts = seat.parts();
    let limits = Limits::of(
        &Prefs::load(&parts.home),
        parts.loops,
        engine.plan.is_some(),
    );
    let (name, title, most, default) = match limits.max_tokens {
        Some(tokens) => (
            TOKENS,
            tr!(goal_card_tokens),
            budget::MOST_USD,
            tokens as f64 / MILLION,
        ),
        None if engine.priced() => (USD, tr!(goal_card_usd), budget::MOST_USD, limits.max_usd),
        None => return None,
    };
    Some(Field {
        kind: Kind::Number {
            integer: false,
            min: Some(LEAST),
            max: Some(most),
            default: Some(default.clamp(LEAST, most)),
        },
        ..field(name, title, Some(tr!(goal_card_no_limit)))
    })
}

fn field(name: &str, title: &str, description: Option<&str>) -> Field {
    Field {
        name: name.to_owned(),
        title: Some(title.to_owned()),
        description: description.map(str::to_owned),
        required: false,
        kind: Kind::Bool { default: None },
    }
}

/// What the owner sent: the goal, and the limit the session has from now on. `None`: they set none.
pub(super) fn read(text: &str, reply: &Reply, spent: Spent) -> Option<(Aim, Option<Budget>)> {
    let Reply::Accept(values) = reply else {
        return None;
    };
    // As every surface draws it: what the owner could not see does not run.
    let check = values.get(CHECK).and_then(Value::as_str);
    let check = check.map(|check| {
        let seen = |c: char| if c.is_whitespace() { ' ' } else { c };
        let check = clean(check).chars().map(seen).collect::<String>();
        check.replace(selects, "")
    });
    let check = check
        .as_deref()
        .map(str::trim)
        .filter(|check| !check.is_empty());
    let number = |name: &str| values.get(name).and_then(Value::as_f64);
    let rounds = number(TURNS).map_or(ROUNDS, |rounds| rounds as u32);
    let aim = Aim {
        text: text.to_owned(),
        check: check.map(str::to_owned),
        critic: values.get(CRITIC).and_then(Value::as_bool).unwrap_or(false),
        rounds: rounds.clamp(1, MOST_ROUNDS),
    };
    // The session counts from its start, the goal from now.
    let limit = number(USD)
        .map(|usd| Budget::Usd(spent.usd.unwrap_or(0.0) + usd))
        .or_else(|| {
            let tokens = number(TOKENS)? * MILLION;
            Some(Budget::Tokens(spent.tokens.saturating_add(tokens as u64)))
        });
    Some((aim, limit))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_command_is_proposed_only_as_the_owner_can_read_it() {
        let proposal = |command: &str, alone| {
            Some(Proposal {
                command: command.into(),
                alone,
            })
        };
        for (said, read) in [
            (
                "COMMAND: cargo test\nSHOWS: goal, all of it",
                proposal("cargo test", true),
            ),
            (
                "COMMAND: `npm test`\nSHOWS: part",
                proposal("npm test", false),
            ),
            ("COMMAND: make", proposal("make", false)),
            ("**COMMAND:** `make`", proposal("make", false)),
            (
                "COMMAND: shellcheck scripts/*",
                proposal("shellcheck scripts/*", false),
            ),
            ("COMMAND: NONE\nSHOWS: part", None),
            ("COMMAND:", None),
            ("I would run the tests.", None),
            ("COMMAND: make \u{202e}tset", None),
            ("COMMAND: make\u{1b}[8m; rm x", None),
            ("COMMAND: true ||      make test", None),
            ("COMMAND: sh check.sh\u{fe0f}", None),
            ("COMMAND: sh check.sh\u{a0}&& make", None),
            ("COMMAND: make prüfung", proposal("make prüfung", false)),
        ] {
            assert_eq!(Proposal::read(said), read, "{said}");
        }
    }

    #[test]
    fn what_the_owner_sends_is_the_goal_and_its_limit_counts_from_now() {
        let spent = Spent {
            usd: Some(2.0),
            tokens: 1_000,
        };
        let accept = |values: Value| Reply::Accept(values.as_object().unwrap().clone());
        let (aim, limit) = read(
            "go",
            &accept(json!({"check": " make test ", "critic": true, "rounds": 7, "usd": 5.0})),
            spent,
        )
        .unwrap();
        assert_eq!(aim.check.as_deref(), Some("make test"));
        assert!(aim.critic && aim.rounds == 7);
        assert_eq!(limit, Some(Budget::Usd(7.0)));

        let (aim, limit) =
            read("go", &accept(json!({"check": "  ", "tokens": 0.5})), spent).unwrap();
        assert_eq!((aim.check, aim.critic, aim.rounds), (None, false, ROUNDS));
        assert_eq!(limit, Some(Budget::Tokens(501_000)));

        let hidden = json!({"check": "sh\u{a0}check.sh\u{fe0f}\u{200b}"});
        let (aim, _) = read("go", &accept(hidden), spent).unwrap();
        assert_eq!(aim.check.as_deref(), Some("sh check.sh"));

        let (_, limit) = read("go", &accept(json!({})), spent).unwrap();
        assert_eq!(limit, None);
        assert!(read("go", &Reply::Decline, spent).is_none());
        assert!(read("go", &Reply::Cancel, spent).is_none());
    }
}
