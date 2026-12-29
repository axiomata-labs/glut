//! A session's budget (`/budget`): a limit in money or in tokens, counted from the session's start. The same
//! arithmetic the run knows (`glut::Budget`) is tightened here to what is left of the session's limit, a loop's
//! limit and the owner's settings together.

use serde::{Deserialize, Serialize};

use crate::looping::{self, Left};

/// The most a session's budget may say in USD.
pub const MOST_USD: f64 = 1000.0;
/// The most tokens a session's budget may say.
pub const MOST_TOKENS: u64 = looping::MOST_TOKENS;

/// A session's limit: money where the model's prices are known, tokens on a subscription or without them.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Budget {
    Usd(f64),
    Tokens(u64),
}

impl Budget {
    /// The limit as the owner reads it: `2 $` or `500k`.
    pub fn shown(&self) -> String {
        match self {
            Budget::Usd(usd) => money(*usd),
            Budget::Tokens(tokens) => looping::tokens_shown(*tokens),
        }
    }

    /// What of the limit is left once `spent` went: the limit of a session this one starts or goes on in, which counts
    /// from nothing.
    pub fn left(self, spent: Spent) -> Self {
        match self {
            Budget::Usd(limit) => Budget::Usd((limit - spent.usd.unwrap_or(0.0)).max(0.0)),
            Budget::Tokens(limit) => Budget::Tokens(limit.saturating_sub(spent.tokens)),
        }
    }

    /// `percent` of the limit.
    pub fn share(self, percent: u8) -> Self {
        match self {
            Budget::Usd(limit) => Budget::Usd(limit * f64::from(percent) / 100.0),
            Budget::Tokens(limit) => Budget::Tokens(limit / 100 * u64::from(percent)),
        }
    }
}

/// What `/budget` asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    /// `/budget` alone: the limit and what of it is spent.
    Show,
    /// `/budget <usd|tokens>`: a new limit for this session.
    Set(Budget),
    /// `/budget off`: no limit.
    Off,
}

/// Why `/budget` refused what was typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bad {
    /// Not a limit `/budget` takes.
    Usage,
    /// Money on a model or subscription whose use has no known price.
    NoMoney,
}

/// What the session spent so far: its cost from the start, and its tokens as a token budget counts them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Spent {
    /// The session's cost in USD, where its models' prices are known.
    pub usd: Option<f64>,
    /// Budgeted tokens from the session's start (cache reads excluded).
    pub tokens: u64,
}

impl Spent {
    /// Both together; the money where at least one of them knows it.
    pub fn plus(self, other: Spent) -> Spent {
        let usd = match (self.usd, other.usd) {
            (None, None) => None,
            (one, two) => Some(one.unwrap_or(0.0) + two.unwrap_or(0.0)),
        };
        Spent {
            usd,
            tokens: self.tokens.saturating_add(other.tokens),
        }
    }
}

/// What the sessions of one limit (`/team`) spent beside the one that holds it.
#[derive(Debug, Clone, Default)]
pub struct Purse {
    /// What the others spent.
    pub others: Spent,
    /// All of them together reached the limit: the turns under way end after their step.
    pub spent: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Purse {
    pub fn is_spent(&self) -> bool {
        self.spent.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// Reads what follows `/budget`: `""`, a number in money (`2`, `$2`, `2.50`, `2,50`; a comma before exactly three
/// digits is refused), a count in tokens (`500k`, `5M`) or `off`. `priced`: the model's prices are known, so money
/// counts here.
pub fn parse(rest: &str, priced: bool) -> Result<Action, Bad> {
    let rest = rest.trim();
    if rest.is_empty() {
        return Ok(Action::Show);
    }
    if rest.eq_ignore_ascii_case("off") {
        return Ok(Action::Off);
    }
    let last = rest.chars().last();
    if matches!(last, Some('k' | 'K' | 'm' | 'M')) {
        return looping::count(rest)
            .map(|tokens| Action::Set(Budget::Tokens(tokens)))
            .ok_or(Bad::Usage);
    }
    let usd = usd_up_to(rest, MOST_USD).ok_or(Bad::Usage)?;
    if !priced {
        return Err(Bad::NoMoney);
    }
    Ok(Action::Set(Budget::Usd(usd)))
}

/// A money amount as written: `2`, `$2`, `2.50`, `2,50` — positive, finite and at most `most`. A comma before
/// exactly three digits (`0,500`, `1,000`) is refused: it may part thousands, and a limit too high is the worse
/// mistake.
pub(crate) fn usd_up_to(word: &str, most: f64) -> Option<f64> {
    let word = word.trim();
    let word = word.strip_prefix('$').unwrap_or(word).trim();
    if word.is_empty() {
        return None;
    }
    // A comma before exactly three digits is no decimal mark we guess, as `looping::count` reads it for tokens: read
    // as thousands, `0,500` would be five hundred dollars where the owner meant fifty cents.
    if word
        .split_once(',')
        .is_some_and(|(_, after)| after.len() == 3)
    {
        return None;
    }
    // Elsewhere a comma is the decimal mark, as half the languages write it.
    let number = match word.matches(',').count() {
        1 if !word.contains('.') => word.replacen(',', ".", 1),
        _ => word.replace(',', ""),
    };
    let usd = number.parse::<f64>().ok()?;
    (usd.is_finite() && usd > 0.0 && usd <= most).then_some(usd)
}

/// An amount in money as the owner reads it in a budget: `2 $`, `0,84 $` — trailing zeroes left out, at most two
/// decimals.
pub fn money(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let ten = rounded * 10.0;
    let places = if (rounded - rounded.round()).abs() < 1e-9 {
        0
    } else if (ten - ten.round()).abs() < 1e-9 {
        1
    } else {
        2
    };
    glut::lang::usd(rounded, places)
}

/// `/budget` with `rest` after it, on a session whose limit is `limit`: Glut's answer, and whether the limit is another
/// one now. `busy`: a turn runs, which ends at the limit it began with.
///
/// # Errors
///
/// Why the words are no limit here.
pub fn answer(
    limit: &mut Option<Budget>,
    rest: &str,
    spent: Spent,
    priced: bool,
    busy: bool,
) -> Result<(String, bool), String> {
    let asked = parse(rest, priced).map_err(|bad| {
        let said = match bad {
            Bad::Usage => tr!(budget_bad),
            Bad::NoMoney => tr!(budget_no_money),
        };
        said.to_string()
    })?;
    Ok(match asked {
        Action::Show => {
            let said = match *limit {
                None => tr!(budget_none).to_string(),
                Some(limit) => match now(limit, spent, priced) {
                    Some((used, limit)) => tr!(budget_now, used = used, limit = limit).to_string(),
                    None => tr!(budget_uncounted_limit, limit = limit.shown()).to_string(),
                },
            };
            (said, false)
        }
        Action::Set(set) => {
            *limit = Some(set);
            let mut said = tr!(budget_set, limit = set.shown()).to_string();
            if busy {
                said.push_str(&format!(" ({})", tr!(budget_next_message)));
            }
            (said, true)
        }
        Action::Off => {
            *limit = None;
            (tr!(budget_removed).to_string(), true)
        }
    })
}

/// Whether the session's `limit` is reached by `spent`. Money counts only where the model's prices are known.
pub fn reached(limit: Budget, spent: Spent, priced: bool) -> bool {
    match limit {
        Budget::Usd(limit) => priced && spent.usd.unwrap_or(0.0) >= limit,
        Budget::Tokens(limit) => spent.tokens >= limit,
    }
}

/// The session's limit as the footer and `/budget` show it: what is spent of it, then the limit; `None` where money
/// cannot be counted on this model.
pub fn shown(limit: Budget, spent: Spent, priced: bool) -> Option<String> {
    match limit {
        Budget::Usd(limit) => {
            priced.then(|| format!("{} / {}", money(spent.usd.unwrap_or(0.0)), money(limit)))
        }
        Budget::Tokens(limit) => Some(format!(
            "{} / {}",
            looping::tokens_shown(spent.tokens),
            looping::tokens_shown(limit)
        )),
    }
}

/// What is spent of the session's limit: the used amount as `/budget` says it, and the limit.
pub fn now(limit: Budget, spent: Spent, priced: bool) -> Option<(String, String)> {
    match limit {
        Budget::Usd(limit) => priced.then(|| (money(spent.usd.unwrap_or(0.0)), money(limit))),
        Budget::Tokens(limit) => Some((
            looping::tokens_shown(spent.tokens),
            looping::tokens_shown(limit),
        )),
    }
}

/// Tightens a run's budget to the smallest limit: the owner's (already in `config`), the loop's `left` and the
/// session's, whose limit counts from the session's start (`spent`). The run itself counts from zero, so the
/// session's limit goes in as what is left of it.
pub fn tighten_run(
    config: &mut glut::Budget,
    limit: Option<Budget>,
    spent: Spent,
    left: Option<Left>,
    engine_prices: Option<glut::Prices>,
) {
    // A loop's round stops at what its loop may still spend, not only once it is over.
    if let Some(left) = left {
        if let Some(tokens) = left.tokens {
            config.max_tokens = Some(config.max_tokens.map_or(tokens, |max| max.min(tokens)));
        }
        config.max_usd = Some(config.max_usd.map_or(left.usd, |max| max.min(left.usd)));
        config.prices = config.prices.or(engine_prices);
    }
    let Some(limit) = limit else {
        return;
    };
    match limit {
        Budget::Usd(limit) => {
            // Money counts only where the model's prices are known.
            let Some(prices) = engine_prices else {
                return;
            };
            config.prices = config.prices.or(Some(prices));
            let left = (limit - spent.usd.unwrap_or(0.0)).max(0.0);
            config.max_usd = Some(config.max_usd.map_or(left, |max| max.min(left)));
        }
        Budget::Tokens(limit) => {
            let left = limit.saturating_sub(spent.tokens);
            config.max_tokens = Some(config.max_tokens.map_or(left, |max| max.min(left)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glut::config::Prices;

    fn prices() -> Prices {
        Prices {
            input_per_m: 1.0,
            output_per_m: 2.0,
            cached_input_per_m: None,
        }
    }

    #[test]
    fn budget_reads_money_tokens_and_off() {
        assert_eq!(parse("", true), Ok(Action::Show));
        assert_eq!(parse("off", true), Ok(Action::Off));
        for word in ["2", "$2", " 2 ", "2.0"] {
            assert_eq!(
                parse(word, true),
                Ok(Action::Set(Budget::Usd(2.0))),
                "{word}"
            );
        }
        assert_eq!(parse("2.50", true), Ok(Action::Set(Budget::Usd(2.5))));
        assert_eq!(parse("2,50", true), Ok(Action::Set(Budget::Usd(2.5))));
        assert_eq!(parse("0,50", true), Ok(Action::Set(Budget::Usd(0.5))));
        assert_eq!(
            parse("500k", true),
            Ok(Action::Set(Budget::Tokens(500_000)))
        );
        assert_eq!(
            parse("5M", true),
            Ok(Action::Set(Budget::Tokens(5_000_000)))
        );
        assert_eq!(
            parse("1,5m", false),
            Ok(Action::Set(Budget::Tokens(1_500_000)))
        );
        for bad in [
            "0",
            "-1",
            "NaN",
            "abc",
            "2x",
            "5000000000M",
            "$",
            "0,500",
            "1,000",
            "$1,000",
        ] {
            assert_eq!(parse(bad, true), Err(Bad::Usage), "{bad}");
        }
        assert_eq!(parse("2", false), Err(Bad::NoMoney));
        assert_eq!(parse("$2.50", false), Err(Bad::NoMoney));
        assert_eq!(
            parse("500k", false),
            Ok(Action::Set(Budget::Tokens(500_000))),
            "tokens count on a model without prices"
        );
    }

    #[test]
    fn budget_amounts_show_as_the_owner_reads_them() {
        glut::lang::set_for_thread(Some(glut::lang::Lang::De));
        assert_eq!(money(0.84), "0,84\u{a0}$");
        assert_eq!(money(2.0), "2\u{a0}$");
        assert_eq!(money(2.5), "2,5\u{a0}$");
        assert_eq!(
            shown(
                Budget::Usd(2.0),
                Spent {
                    usd: Some(0.84),
                    tokens: 0
                },
                true
            )
            .unwrap(),
            "0,84\u{a0}$ / 2\u{a0}$"
        );
        glut::lang::set_for_thread(Some(glut::lang::Lang::En));
        assert_eq!(
            shown(
                Budget::Usd(2.0),
                Spent {
                    usd: Some(0.84),
                    tokens: 0
                },
                true
            )
            .unwrap(),
            "$0.84 / $2"
        );
        assert_eq!(
            shown(
                Budget::Tokens(1_000_000),
                Spent {
                    usd: None,
                    tokens: 120_000
                },
                false
            )
            .unwrap(),
            "120k / 1M"
        );
        assert_eq!(shown(Budget::Usd(2.0), Spent::default(), false), None);
        glut::lang::set_for_thread(None);
    }

    #[test]
    fn a_limit_is_reached_at_or_over_it_and_money_only_where_prices_are_known() {
        let spent = Spent {
            usd: Some(2.0),
            tokens: 500_000,
        };
        assert!(reached(Budget::Usd(2.0), spent, true));
        assert!(!reached(Budget::Usd(2.0), spent, false));
        assert!(!reached(Budget::Usd(2.01), spent, true));
        assert!(reached(Budget::Tokens(500_000), spent, false));
        assert!(!reached(Budget::Tokens(500_001), spent, false));
        let below = Spent {
            usd: Some(3.0),
            tokens: 0,
        };
        assert!(
            reached(Budget::Usd(2.0), below, true),
            "limit under what is spent"
        );
    }

    #[test]
    fn the_smallest_of_owner_loop_and_session_limit_holds() {
        let mut config = glut::Budget {
            max_usd: Some(5.0),
            max_tokens: Some(1_000_000),
            prices: Some(prices()),
            paid_usd: 0.0,
        };
        let spent = Spent {
            usd: Some(1.5),
            tokens: 200_000,
        };
        // Owner 5 $, loop 1 $, session 2 $ with 1.50 $ spent leaves 0.50 $.
        tighten_run(
            &mut config,
            Some(Budget::Usd(2.0)),
            spent,
            Some(Left {
                tokens: None,
                usd: 1.0,
            }),
            Some(prices()),
        );
        assert_eq!(config.max_usd, Some(0.5));
        // A stricter loop limit wins over the session's.
        let mut config = glut::Budget {
            max_usd: Some(5.0),
            max_tokens: Some(1_000_000),
            prices: Some(prices()),
            paid_usd: 0.0,
        };
        tighten_run(
            &mut config,
            Some(Budget::Usd(2.0)),
            spent,
            Some(Left {
                tokens: None,
                usd: 0.25,
            }),
            Some(prices()),
        );
        assert_eq!(config.max_usd, Some(0.25));
        // A stricter owner limit wins over both.
        let mut config = glut::Budget {
            max_usd: Some(0.3),
            max_tokens: Some(1_000_000),
            prices: Some(prices()),
            paid_usd: 0.0,
        };
        tighten_run(
            &mut config,
            Some(Budget::Usd(2.0)),
            Spent {
                usd: Some(0.0),
                tokens: 0,
            },
            Some(Left {
                tokens: None,
                usd: 1.0,
            }),
            Some(prices()),
        );
        assert_eq!(config.max_usd, Some(0.3));
        // Tokens: owner 1M, loop 800k, session 500k with 200k spent leaves 300k.
        let mut config = glut::Budget {
            max_usd: Some(5.0),
            max_tokens: Some(1_000_000),
            prices: Some(prices()),
            paid_usd: 0.0,
        };
        tighten_run(
            &mut config,
            Some(Budget::Tokens(500_000)),
            Spent {
                usd: None,
                tokens: 200_000,
            },
            Some(Left {
                tokens: Some(800_000),
                usd: 5.0,
            }),
            Some(prices()),
        );
        assert_eq!(config.max_tokens, Some(300_000));
        // A limit under what is spent leaves nothing before the next call.
        let mut config = glut::Budget::default();
        tighten_run(
            &mut config,
            Some(Budget::Usd(2.0)),
            Spent {
                usd: Some(3.0),
                tokens: 0,
            },
            None,
            Some(prices()),
        );
        assert_eq!(config.max_usd, Some(0.0));
        assert_eq!(
            config.cost_usd(&glut::Usage::default()),
            Some(0.0),
            "prices kept so the budget can count"
        );
        let mut config = glut::Budget::default();
        tighten_run(
            &mut config,
            Some(Budget::Tokens(500_000)),
            Spent {
                usd: None,
                tokens: 600_000,
            },
            None,
            None,
        );
        assert_eq!(config.max_tokens, Some(0));
        // Money without known prices is not tightened; the model's prices decide.
        let mut config = glut::Budget {
            max_usd: Some(5.0),
            max_tokens: None,
            prices: None,
            paid_usd: 0.0,
        };
        tighten_run(
            &mut config,
            Some(Budget::Usd(2.0)),
            Spent {
                usd: Some(1.5),
                tokens: 0,
            },
            None,
            None,
        );
        assert_eq!(config.max_usd, Some(5.0));
    }
}
