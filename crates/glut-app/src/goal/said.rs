//! What the owner reads of a goal: how it stands, why it waits, what came of it.

use super::line::{At, Line, Reached, Why};
use super::{Pursuit, Seat, Stage};
use crate::budget::Spent;
use crate::looping;
use crate::squad::words::noted;
use crate::text::{clean, cut};
use crate::texts::t;

/// The most of a command, of a program's or a model's words, and of files that are named.
const MOST_COMMAND: usize = 80;
const MOST_SAID: usize = 600;
const MOST_FILES: usize = 10;

fn end_of(said: &str) -> String {
    clean(&crate::squad::words::end_of(said.trim(), MOST_SAID)).to_string()
}

fn command(check: &str) -> String {
    cut(&clean(check), MOST_COMMAND).to_string()
}

/// Why the goal stands still, and what the owner can say.
pub fn held(why: &Why) -> String {
    match why {
        Why::Owner => tr!(goal_held).to_owned(),
        why => format!("{}\n\n{}", because(why), tr!(goal_held)),
    }
}

/// Why it stands still; nothing where they said so themselves.
pub fn because(why: &Why) -> String {
    match why {
        Why::Owner => String::new(),
        Why::Rounds(n) => tr!(goal_held_rounds, n = n),
        Why::Still(n) => tr!(goal_held_still, n = n),
        Why::Spent => tr!(goal_held_spent).to_owned(),
        Why::NoCheck(said) => tr!(goal_held_check, said = end_of(said)),
        Why::NoVerdict(said) => tr!(goal_held_verdict, said = end_of(said)),
        Why::Failed(why) => tr!(goal_held_failed, why = end_of(why)),
        Why::Closed => tr!(goal_held_closed).to_owned(),
    }
}

/// By what the goal is measured, the command whole: it runs by the owner's word.
pub fn measured(line: &Line) -> String {
    match &line.aim().check {
        Some(check) if line.keeps().critic => tr!(goal_by_both, check = clean(check)),
        Some(check) => tr!(goal_by_check, check = clean(check)),
        None => tr!(goal_by_critic).to_owned(),
    }
}

/// What came of a goal that is reached; `before`: what the session had spent as it began.
pub fn reached(reached: &Reached, run: Option<&str>, before: Spent, seat: &dyn Seat) -> String {
    let mut lines = vec![reached_short(reached)];
    if let Some(check) = &reached.check {
        lines.push(tr!(goal_passed, check = command(check)));
    }
    if let Some(judged) = &reached.judged {
        lines.push(tr!(goal_judged).to_owned());
        if let Some(noted) = noted(judged) {
            let name = tr!(squad_critic);
            let said = cut(&clean(noted), MOST_SAID);
            lines.push(tr!(squad_remarks, name = name, said = said));
        }
    }
    if !reached.weaker.is_empty() {
        let mut touched: Vec<String> = reached
            .weaker
            .iter()
            .take(MOST_FILES)
            .map(|touched| format!("- {}", clean(touched)))
            .collect();
        if reached.weaker.len() > MOST_FILES {
            touched.push("- …".to_owned());
        }
        lines.push(format!("{}\n{}", tr!(goal_weaker), touched.join("\n")));
    }
    if reached.blind {
        lines.push(tr!(goal_blind).to_owned());
    }
    let spent = seat.used();
    let cost = match (spent.usd, seat.engine().priced()) {
        (Some(usd), true) => crate::budget::money((usd - before.usd.unwrap_or(0.0)).max(0.0)),
        _ => tr!(
            loop_tokens_used,
            n = looping::tokens_shown(spent.tokens.saturating_sub(before.tokens))
        ),
    };
    lines.push(tr!(goal_cost, cost = cost));
    if let Some(run) = run {
        lines.push(tr!(goal_undo, run = run));
    }
    lines.join("\n\n")
}

pub fn reached_short(reached: &Reached) -> String {
    t().goal_reached.of(u64::from(reached.rounds))
}

/// How the goal stands, on one line.
pub fn line(goal: &Pursuit) -> String {
    let Stage::On(line) = &goal.stage else {
        return match &goal.stage {
            Stage::Asked(_) => tr!(goal_line_set),
            _ => tr!(goal_line_begins),
        }
        .to_owned();
    };
    let state = match line.at() {
        At::Works => None,
        At::Waits(_) => Some(tr!(goal_line_waits).to_owned()),
        At::Checks => {
            let check = line.aim().check.as_deref().unwrap_or_default();
            Some(tr!(goal_line_checks, check = command(check)))
        }
        At::Judges => Some(tr!(goal_line_judges).to_owned()),
        At::Holds(_) => Some(tr!(goal_line_held).to_owned()),
    };
    // Glut looked before the first round: there is none to name.
    let round = match line.round() {
        0 => tr!(goal_line).to_owned(),
        round => tr!(goal_line_round, round = round, most = line.most()),
    };
    match state {
        Some(state) => format!("{round} · {state}"),
        None => round,
    }
}

/// How the goal stands, whole.
pub fn stands(goal: &Pursuit, seat: &dyn Seat) -> String {
    let mut lines = vec![line(goal), clean(&goal.text).to_string()];
    if let Some(on) = goal.line() {
        lines.push(measured(on));
        match on.at() {
            At::Waits(question) => {
                lines.push(tr!(goal_asks, question = clean(question)));
            }
            At::Holds(why) => lines.push(held(why)),
            _ => lines.push(tr!(goal_words).to_owned()),
        }
    }
    let priced = seat.engine().priced();
    if let Some((used, limit)) = seat
        .budget()
        .and_then(|limit| crate::budget::now(limit, seat.used(), priced))
    {
        lines.push(tr!(goal_limit, used = used, limit = limit));
    }
    lines.join("\n\n")
}
